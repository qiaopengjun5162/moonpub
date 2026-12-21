use serde_json::Value;
use std::fs;
use std::path::Path;
use std::time::Duration;

use crate::error::{AppError, extract_ip_from_message};
use crate::wechat_whitelist::FailurePhase;

/// 微信 API 临时性失败的重试策略。
///
/// 参考 tyrchen/wechat-pub-rs：微信接口会返回限流（45009/45011）、系统繁忙
/// （-1）、token 失效（40001/42001）等**可恢复**错误；直接把失败抛给用户等于
/// 让人手动重跑整条命令。这里在 HTTP 调用层统一做有界重试 + 指数退避，
/// token 失效则重新取一次 token 再重放。
///
/// 默认值只对真正的临时错误生效：参数错误、IP 白名单、media_id 无效一律
/// 立即失败——重试一百次也改不了配置。
#[derive(Debug, Clone)]
pub struct RetryPolicy {
    /// 总尝试次数（含首次）。0 等价于 1，由构造器保证 ≥ 1。
    pub max_attempts: u32,
    pub base_delay_ms: u64,
    /// 退避上限，防止 2^n 把测试或 CI 拖垮。
    pub max_delay_ms: u64,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            max_attempts: 3,
            base_delay_ms: 300,
            max_delay_ms: 3000,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RetryDecision {
    /// 配置 / 参数 / 数据错误，重试也不会变好。
    Never,
    /// 限流、系统繁忙、网络抖动：等一等，用同一个 token 重试。
    Backoff,
    /// access_token 失效：重新取 token 后重放（最多刷新一次）。
    RefreshToken,
}

/// 指数退避，饱和到 `max_delay_ms`。第 n 次（0 起）为 base * 2^n。
fn backoff_delay(policy: &RetryPolicy, attempt: u32) -> Duration {
    let factor = 1u64.checked_shl(attempt.min(31)).unwrap_or(u64::MAX);
    Duration::from_millis(
        policy
            .base_delay_ms
            .saturating_mul(factor)
            .min(policy.max_delay_ms),
    )
}

/// 从 `PushFailed.message` 解析微信 errcode。
///
/// 格式由 [`check_errcode_value`] 固定为 `{op} errcode={code}: {errmsg}`；
/// 这里只认 `errcode=` 后的整数，认不出来一律当不可重试（保守：宁可让用户
/// 手动重跑，也不要对一个可能是配置错误的请求反复重试）。
fn errcode_from_message(message: &str) -> Option<i64> {
    let rest = message.split_once("errcode=")?.1;
    let digits: String = rest
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '-')
        .collect();
    digits.parse().ok()
}

fn classify_failure(err: &AppError) -> RetryDecision {
    let AppError::PushFailed { message, .. } = err else {
        return RetryDecision::Never;
    };
    // 传输层失败由 network_err 打标；ureq 的错误串本身不稳定，靠前缀判定。
    if message.starts_with("network error:") {
        return RetryDecision::Backoff;
    }
    match errcode_from_message(message) {
        // token 失效：重新取一次（与 tyrchen TokenProvider 的自动刷新一致）。
        // 40001 在 token 接口是「AppSecret 错」——但 token 接口不走重试执行器，
        // 所以这里只会在业务接口上遇到，语义就是「token 无效」。
        Some(40001 | 40014 | 42001 | 42007) => RetryDecision::RefreshToken,
        // 限流 / 系统繁忙 / 发布频率。
        Some(-1 | 45007 | 45009 | 45011) => RetryDecision::Backoff,
        // 40164 IP 白名单、40007 media_id 等：配置或数据问题，重试无意义。
        _ => RetryDecision::Never,
    }
}

/// 网络层失败打标，让 [`classify_failure`] 能把它和「missing xxx」区分开。
///
/// `msg` 里的外部文本统一过一遍 [`http_client::scrub_url_credentials`]：报错会被
/// 贴进 issue、日志和 `--json` 输出，而这里的入参常是 ureq 的错误串。
fn network_err(op: &str, msg: &str) -> AppError {
    AppError::PushFailed {
        message: format!(
            "network error: {op}: {}",
            crate::http_client::scrub_url_credentials(msg)
        ),
        ip_hint: None,
    }
}

/// Production API origin. Every endpoint lives under this base, which is why
/// the client keeps it as data instead of baking full URLs into each call.
const DEFAULT_BASE_URL: &str = "https://api.weixin.qq.com";

const TOKEN_PATH: &str = "/cgi-bin/token";
const DRAFT_ADD_PATH: &str = "/cgi-bin/draft/add";
const DRAFT_UPDATE_PATH: &str = "/cgi-bin/draft/update";
const DRAFT_BATCHGET_PATH: &str = "/cgi-bin/draft/batchget";
const DRAFT_DELETE_PATH: &str = "/cgi-bin/draft/delete";
const MATERIAL_ADD_PATH: &str = "/cgi-bin/material/add_material";
const UPLOADIMG_PATH: &str = "/cgi-bin/media/uploadimg";
const FREE_PUBLISH_PATH: &str = "/cgi-bin/freepublish/submit";
const MASS_PREVIEW_PATH: &str = "/cgi-bin/message/mass/preview";

pub struct DraftSummary {
    pub media_id: String,
    pub title: String,
    pub update_time: i64,
}

pub struct WechatClient {
    appid: String,
    secret: String,
    base_url: String,
    retry: RetryPolicy,
    /// 测试注入：替代真实的 `std::thread::sleep`，让重试测试不用真的等。
    sleep: fn(Duration),
}

impl WechatClient {
    pub fn new(appid: impl Into<String>, secret: impl Into<String>) -> Self {
        Self::with_base_url(appid, secret, default_base_url())
    }

    /// Build a client against an explicit API origin. Used by tests to point at
    /// a local mock server, and by staging runs against a replay proxy.
    pub fn with_base_url(
        appid: impl Into<String>,
        secret: impl Into<String>,
        base_url: impl Into<String>,
    ) -> Self {
        Self {
            appid: appid.into(),
            secret: secret.into(),
            base_url: base_url.into(),
            retry: RetryPolicy::default(),
            sleep: std::thread::sleep,
        }
    }

    /// Override the retry policy. Tests use zero delay; staging can widen it.
    pub fn with_retry_policy(mut self, retry: RetryPolicy) -> Self {
        self.retry = retry;
        self
    }

    /// Replace the sleep function. Test-only seam: the mock server answers
    /// immediately, so waiting milliseconds for real would just slow the suite.
    pub fn with_sleep(mut self, sleep: fn(Duration)) -> Self {
        self.sleep = sleep;
        self
    }

    fn endpoint(&self, path: &str) -> String {
        format!("{}{path}", self.base_url.trim_end_matches('/'))
    }

    /// Run a WeChat call with bounded retries.
    ///
    /// `op` labels the call in errors; `call` performs one full attempt and
    /// returns the parsed JSON value (it must run `check_errcode_value` itself,
    /// so a transient errcode surfaces here as a retryable PushFailed).
    /// Token-expiry retries fetch a fresh token and replay exactly once.
    fn call_with_retry(
        &self,
        initial_token: &str,
        call: impl Fn(&str) -> Result<Value, AppError>,
    ) -> Result<Value, AppError> {
        let mut token = initial_token.to_owned();
        let mut refreshed = false;
        let mut attempt = 0u32;
        loop {
            match call(&token) {
                Ok(value) => return Ok(value),
                Err(err) => match classify_failure(&err) {
                    RetryDecision::Never => return Err(err),
                    RetryDecision::Backoff if attempt + 1 < self.retry.max_attempts => {
                        (self.sleep)(backoff_delay(&self.retry, attempt));
                        attempt += 1;
                    }
                    RetryDecision::Backoff => return Err(err),
                    RetryDecision::RefreshToken if !refreshed => {
                        // 刷新失败直接返回，不递归（token 接口的可恢复错误极少）。
                        token = self.access_token()?;
                        refreshed = true;
                    }
                    RetryDecision::RefreshToken => return Err(err),
                },
            }
        }
    }

    /// Fetch a fresh access_token.
    pub fn access_token(&self) -> Result<String, AppError> {
        let url = format!(
            "{}?grant_type=client_credential&appid={}&secret={}",
            self.endpoint(TOKEN_PATH),
            self.appid,
            self.secret
        );
        let body = crate::http_client::agent_for(&url)?
            .get(&url)
            .call()
            .map_err(|e| {
                api_err(
                    "get_access_token",
                    &crate::http_client::error_text(&e),
                    None,
                )
            })?
            .into_string()
            .map_err(|e| api_err("get_access_token", &e.to_string(), None))?;

        let v: Value = parse_response("get_access_token", &body)?;

        check_errcode_value(&v, "get_access_token")?;
        v["access_token"]
            .as_str()
            .map(String::from)
            .ok_or_else(|| api_err("get_access_token", "missing access_token", None))
    }

    /// Create a new WeChat draft from a draft.json file.
    pub fn create_draft(&self, token: &str, draft_json_path: &Path) -> Result<String, AppError> {
        let body = fs::read_to_string(draft_json_path).map_err(|source| AppError::Io {
            path: draft_json_path.to_path_buf(),
            source,
        })?;
        let v = self.call_with_retry(token, |token| {
            let url = format!("{}?access_token={token}", self.endpoint(DRAFT_ADD_PATH));
            let resp = post_json(&url, &body)?;
            let v: Value = parse_response("create_draft", &resp)?;
            check_errcode_value(&v, "create_draft")?;
            Ok(v)
        })?;
        v["media_id"]
            .as_str()
            .map(String::from)
            .ok_or_else(|| api_err("create_draft", "missing media_id", None))
    }

    /// Update an existing draft by media_id.
    pub fn update_draft(
        &self,
        token: &str,
        media_id: &str,
        draft_json_path: &Path,
    ) -> Result<(), AppError> {
        let draft = fs::read_to_string(draft_json_path).map_err(|source| AppError::Io {
            path: draft_json_path.to_path_buf(),
            source,
        })?;
        let mut draft_val: Value = serde_json::from_str(&draft)
            .map_err(|e| api_err("update_draft", &e.to_string(), None))?;
        // `articles` 缺失 / 为空 / 不是数组时不能索引 `[0]`：serde_json 的 `IndexMut`
        // 对越界索引直接 panic，会把「草稿文件坏了」变成进程崩溃。
        let first = draft_val
            .get_mut("articles")
            .and_then(Value::as_array_mut)
            .and_then(|articles| articles.first_mut())
            .map(Value::take)
            .ok_or_else(|| api_err("update_draft", "draft json has no articles", None))?;
        let body = serde_json::json!({
            "media_id": media_id,
            "index": 0,
            "articles": first,
        })
        .to_string();
        self.call_with_retry(token, |token| {
            let url = format!("{}?access_token={token}", self.endpoint(DRAFT_UPDATE_PATH));
            let resp = post_json(&url, &body)?;
            let v: Value = parse_response("update_draft", &resp)?;
            check_errcode_value(&v, "update_draft")?;
            Ok(v)
        })
        .map(|_| ())
    }

    /// Submit draft for publishing (verified/service accounts only).
    pub fn free_publish(&self, token: &str, media_id: &str) -> Result<String, AppError> {
        let body = serde_json::json!({"media_id": media_id}).to_string();
        let v = self.call_with_retry(token, |token| {
            let url = format!("{}?access_token={token}", self.endpoint(FREE_PUBLISH_PATH));
            let resp = post_json(&url, &body)?;
            let v: Value = parse_response("free_publish", &resp)?;
            check_errcode_value(&v, "free_publish")?;
            Ok(v)
        })?;
        v["publish_id"]
            .as_str()
            .map(String::from)
            .ok_or_else(|| api_err("free_publish", "missing publish_id", None))
    }

    /// Send one permanent-media image to a wxname as a preview ("贴图消息").
    ///
    /// This is the mass-preview API with `msgtype=image`, not the browser-console
    /// preview used by `ship`: newspic drafts have no HTML for that editor path.
    /// `media_id` must be a permanent material id (`add_material`), not a CDN URL.
    pub fn preview_image(
        &self,
        token: &str,
        to_wxname: &str,
        media_id: &str,
    ) -> Result<(), AppError> {
        let body = serde_json::json!({
            "towxname": to_wxname,
            "image": { "media_id": media_id },
            "msgtype": "image",
        })
        .to_string();
        self.call_with_retry(token, |token| {
            let url = format!("{}?access_token={token}", self.endpoint(MASS_PREVIEW_PATH));
            let resp = post_json(&url, &body)?;
            let v: Value = parse_response("preview_image", &resp)?;
            check_errcode_value(&v, "preview_image")?;
            Ok(v)
        })?;
        Ok(())
    }

    /// Fetch a page of draft summaries (title + media_id). Returns (items, total_count).
    pub fn list_drafts(
        &self,
        token: &str,
        offset: u32,
        count: u32,
    ) -> Result<(Vec<DraftSummary>, u64), AppError> {
        let body = serde_json::json!({
            "offset": offset,
            "count": count,
            "no_content": 1,
        })
        .to_string();
        let v = self.call_with_retry(token, |token| {
            let url = format!(
                "{}?access_token={token}",
                self.endpoint(DRAFT_BATCHGET_PATH)
            );
            let resp = post_json(&url, &body)?;
            let v: Value = parse_response("list_drafts", &resp)?;
            check_errcode_value(&v, "list_drafts")?;
            Ok(v)
        })?;
        let total = v["total_count"].as_u64().unwrap_or(0);
        let items = v["item"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .map(|item| DraftSummary {
                        media_id: item["media_id"].as_str().unwrap_or("").to_owned(),
                        title: item["content"]["news_item"][0]["title"]
                            .as_str()
                            .unwrap_or("")
                            .to_owned(),
                        update_time: item["update_time"].as_i64().unwrap_or(0),
                    })
                    .collect()
            })
            .unwrap_or_default();
        Ok((items, total))
    }

    /// Delete a draft by media_id.
    pub fn delete_draft(&self, token: &str, media_id: &str) -> Result<(), AppError> {
        let body = serde_json::json!({"media_id": media_id}).to_string();
        self.call_with_retry(token, |token| {
            let url = format!("{}?access_token={token}", self.endpoint(DRAFT_DELETE_PATH));
            let resp = post_json(&url, &body)?;
            let v: Value = parse_response("delete_draft", &resp)?;
            check_errcode_value(&v, "delete_draft")?;
            Ok(v)
        })
        .map(|_| ())
    }

    /// Upload image to permanent material library, returning media_id.
    pub fn upload_image(&self, token: &str, image_path: &Path) -> Result<String, AppError> {
        let v = self.call_with_retry(token, |token| {
            let url = format!(
                "{}?access_token={token}&type=image",
                self.endpoint(MATERIAL_ADD_PATH)
            );
            let resp = upload_raw(&url, image_path)?;
            let v: Value = parse_response("upload_image", &resp)?;
            check_errcode_value(&v, "upload_image")?;
            Ok(v)
        })?;
        v["media_id"]
            .as_str()
            .map(String::from)
            .ok_or_else(|| api_err("upload_image", "missing media_id", None))
    }

    /// Upload article-content image via /cgi-bin/media/uploadimg (no quota cost), returning CDN URL.
    /// API constraint: jpg/png only, max 1 MB.
    pub fn upload_image_url(&self, token: &str, image_path: &Path) -> Result<String, AppError> {
        let filename = image_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("");
        if !is_uploadable_image_name(filename) {
            return Err(api_err(
                "upload_image_url",
                &format!("{filename}: /media/uploadimg only accepts jpg/png"),
                None,
            ));
        }
        let size = fs::metadata(image_path).map(|m| m.len()).unwrap_or(0);
        if size > crate::image_prep::MAX_IMAGE_BYTES {
            return Err(api_err(
                "upload_image_url",
                &format!("{filename}: {size} bytes exceeds 1 MB limit"),
                None,
            ));
        }
        let v = self.call_with_retry(token, |token| {
            let url = format!("{}?access_token={token}", self.endpoint(UPLOADIMG_PATH));
            let resp = upload_raw(&url, image_path)?;
            let v: Value = parse_response("upload_image_url", &resp)?;
            check_errcode_value(&v, "upload_image_url")?;
            Ok(v)
        })?;
        v["url"]
            .as_str()
            .map(String::from)
            .ok_or_else(|| api_err("upload_image_url", "missing url", None))
    }

    /// Upload raw image bytes (e.g. decoded from an embedded data URI) via
    /// /cgi-bin/media/uploadimg, returning a CDN URL. jpg/png only, max 1 MB.
    pub fn upload_image_url_bytes(
        &self,
        token: &str,
        filename: &str,
        data: &[u8],
    ) -> Result<String, AppError> {
        if data.len() as u64 > crate::image_prep::MAX_IMAGE_BYTES {
            return Err(api_err(
                "upload_image_url",
                &format!("{filename}: {} bytes exceeds 1 MB limit", data.len()),
                None,
            ));
        }
        let v = self.call_with_retry(token, |token| {
            let url = format!("{}?access_token={token}", self.endpoint(UPLOADIMG_PATH));
            let resp = upload_raw_bytes(&url, filename, data)?;
            let v: Value = parse_response("upload_image_url", &resp)?;
            check_errcode_value(&v, "upload_image_url")?;
            Ok(v)
        })?;
        v["url"]
            .as_str()
            .map(String::from)
            .ok_or_else(|| api_err("upload_image_url", "missing url", None))
    }
}

// ── helpers ───────────────────────────────────────────────────────────────────

/// Decode a `data:image/{png,jpeg};base64,...` URI into an uploadable
/// filename + payload. Returns None for anything else. Embedded data URIs
/// (e.g. the footer QR code) are stripped by the WeChat editor, so both push
/// paths upload them to the CDN and rewrite the src.
pub(crate) fn decode_data_uri(src: &str) -> Option<(String, Vec<u8>)> {
    use base64::Engine;
    let rest = src.strip_prefix("data:image/")?;
    let (kind, b64) = rest.split_once(";base64,")?;
    let ext = match kind {
        "png" => "png",
        "jpeg" | "jpg" => "jpg",
        _ => return None,
    };
    let data = base64::engine::general_purpose::STANDARD.decode(b64).ok()?;
    Some((format!("moonpub-embed.{ext}"), data))
}

fn post_json(url: &str, body: &str) -> Result<String, AppError> {
    crate::http_client::agent_for(url)?
        .post(url)
        .set("Content-Type", "application/json; charset=utf-8")
        .send_string(body)
        .map_err(|e| network_err("http_post", &crate::http_client::error_text(&e)))?
        .into_string()
        .map_err(|e| network_err("http_post", &e.to_string()))
}

fn check_errcode_value(v: &Value, op: &str) -> Result<(), AppError> {
    if let Some(code) = v["errcode"].as_i64()
        && code != 0
    {
        let errmsg = v["errmsg"].as_str().unwrap_or_default();
        let scrubbed = crate::http_client::scrub_url_credentials(errmsg);
        let ip = extract_ip_from_message(errmsg);
        if code == 40164 {
            return Err(AppError::WechatIpWhitelist {
                errcode: code,
                current_ip: ip,
                message: format!("{op} errcode={code}: {scrubbed}"),
                phase: FailurePhase::from_operation(op),
            });
        }
        return Err(AppError::PushFailed {
            message: format!("{op} errcode={code}: {scrubbed}"),
            ip_hint: ip,
        });
    }
    Ok(())
}

/// 构造一条带操作名的 `PushFailed`。
///
/// `msg` 里的外部文本统一过一遍 [`http_client::scrub_url_credentials`]——入参可能是
/// ureq 的错误串、服务端 `errmsg` 或响应体预览，它们都不可信。
fn api_err(op: &str, msg: &str, ip_hint: Option<String>) -> AppError {
    AppError::PushFailed {
        message: format!("{op}: {}", crate::http_client::scrub_url_credentials(msg)),
        ip_hint,
    }
}

/// 解析微信 API 的 JSON 响应体。
///
/// 服务端回 HTML（登录墙 / 限流页 / WAF 挑战页）时，serde 只会说「expected value
/// at line 1 column 1」——那句话既没说是谁的问题，也没说该重新登录还是等一等。
/// 这里把形态说清楚，只报事实；成因留给操作者判断，`next_step` / `first_check`
/// 仍由 `error/v1` 的码决定。
///
/// 只用于**响应体**：本地 `draft.json` 解析失败是文件坏了，不是被拦截。
fn parse_response(op: &str, body: &str) -> Result<Value, AppError> {
    serde_json::from_str(body).map_err(|source| {
        if crate::http_client::response_body_is_markup(body) {
            api_err(
                op,
                &format!(
                    "expected JSON but got an HTML/XML page (login wall, rate limit or WAF challenge): {}",
                    crate::http_client::body_preview(body, 200)
                ),
                None,
            )
        } else {
            api_err(op, &source.to_string(), None)
        }
    })
}

fn upload_raw(url: &str, image_path: &Path) -> Result<String, AppError> {
    let data = fs::read(image_path).map_err(|source| AppError::Io {
        path: image_path.to_path_buf(),
        source,
    })?;
    let filename = image_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("image.jpg");
    upload_raw_bytes(url, filename, &data)
}

/// 转义 multipart 头部里的文件名。
///
/// `filename="..."` 是 HTTP 头上下文，不是 URL 也不是 HTML：一个双引号就能
/// 提前闭合参数，一个 CRLF 就能伪造出额外的头字段（如再塞一个 `Content-Type`）。
/// 文件名来自文章标题生成的封面名，属于用户可控输入，因此反斜杠与双引号转义、
/// 控制字符（含 CR/LF）一律替换成下划线。MIME 判断仍用原始文件名，不受影响。
pub(crate) fn escape_multipart_filename(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for character in input.chars() {
        match character {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            c if c.is_control() => out.push('_'),
            other => out.push(other),
        }
    }
    out
}

/// 单张图片的 multipart 请求体。
///
/// 官方 API 与网页控制台两处上传的差别只有表单字段名（`media` / `file`）和
/// boundary；分帧、`Content-Type` 与文件名转义完全一样。放在这里是为了让
/// 「后缀 → MIME」和「文件名转义」只有一个实现：上一版两份拷贝，改一处漏一处
/// 时不会有人发现。
pub(crate) fn multipart_image_body(
    boundary: &str,
    field: &str,
    filename: &str,
    data: &[u8],
) -> Vec<u8> {
    let mime = mime_for(filename);
    let mut form = Vec::new();
    form.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"{field}\"; filename=\"{}\"\r\nContent-Type: {mime}\r\n\r\n",
            escape_multipart_filename(filename),
        )
        .as_bytes(),
    );
    form.extend_from_slice(data);
    form.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    form
}

/// 微信正文图只收 jpg/png；后缀判断统一大小写不敏感。
///
/// 官方 API、网页控制台和封面物料的三个入口此前各写一遍同一串
/// `ends_with`，新增一种格式时很容易只改到其中两处。
pub(crate) fn is_uploadable_image_name(filename: &str) -> bool {
    let lower = filename.to_lowercase();
    lower.ends_with(".jpg") || lower.ends_with(".jpeg") || lower.ends_with(".png")
}

/// 这个 cookie/URL 域是否属于 `weixin.qq.com`。
///
/// 统一按「域名后缀」判断，不用 `contains`：`notweixin.qq.com` 或
/// `weixin.qq.com.cn` 含同一段子串却不是微信的域，把它们的 cookie 拼进
/// `Cookie:` 头会让整次请求被拒。匹配实现只有一份，在
/// [`crate::url_util::domain_is_or_subdomain_of`]。
pub(crate) fn is_wechat_domain(domain: &str) -> bool {
    crate::url_util::domain_is_or_subdomain_of(domain, "weixin.qq.com")
}

fn upload_raw_bytes(url: &str, filename: &str, data: &[u8]) -> Result<String, AppError> {
    let boundary = "moonpub_boundary_12345";
    let form = multipart_image_body(boundary, "media", filename, data);
    crate::http_client::agent_for(url)?
        .post(url)
        .set(
            "Content-Type",
            &format!("multipart/form-data; boundary={boundary}"),
        )
        .send_bytes(&form)
        .map_err(|e| network_err("upload_image", &crate::http_client::error_text(&e)))?
        .into_string()
        .map_err(|e| network_err("upload_image", &e.to_string()))
}

/// Resolve the API origin. `WECHAT_API_BASE` lets tests and staging point the
/// client at a mock or replay server without editing production defaults.
fn default_base_url() -> String {
    std::env::var("WECHAT_API_BASE")
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| DEFAULT_BASE_URL.to_owned())
}

/// WeChat caps the article digest at 120 UTF-16 units (an emoji counts as 2).
pub const DIGEST_MAX_UNITS: usize = 120;

/// WeChat caps the article title at 64 characters (`chars()`, not bytes).
///
/// 这条此前只以字面量活在 `src/preflight.rs` 的两段提示文案里：`DIGEST_MAX_UNITS`
/// 有名字而它没有，于是「标题上限改在哪」只能靠 grep 数字，而能力注册表也取不到它。
pub const TITLE_MAX_CHARS: usize = 64;

/// UTF-16 units WeChat actually counts for this digest.
///
/// `str::chars().count()` undercounts emoji and other supplementary characters,
/// which is how a "100 char" digest can still be rejected by WeChat.
pub fn digest_units(digest: &str) -> usize {
    digest.encode_utf16().count()
}

/// Collapse to one line and bound the digest to WeChat's 120 UTF-16 units.
///
/// Longer values are cut on a character boundary and marked with `…`, so the
/// stored draft shows exactly what WeChat will show instead of relying on the
/// editor to silently truncate it.
pub fn bound_digest(digest: &str) -> String {
    let normalized = digest.split_whitespace().collect::<Vec<_>>().join(" ");
    if digest_units(&normalized) <= DIGEST_MAX_UNITS {
        return normalized;
    }
    let mut units = 0;
    let mut out: String = normalized
        .chars()
        .take_while(|ch| {
            units += ch.len_utf16();
            units < DIGEST_MAX_UNITS
        })
        .collect();
    out.push('…');
    out
}

fn mime_for(filename: &str) -> &'static str {
    let lower = filename.to_lowercase();
    if lower.ends_with(".png") {
        "image/png"
    } else if lower.ends_with(".gif") {
        "image/gif"
    } else if lower.ends_with(".webp") {
        "image/webp"
    } else {
        "image/jpeg"
    }
}

// ── tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    /// token 请求连不上时，AppSecret 不许进报错。
    ///
    /// ureq 会给连接错误挂上 URL（`src/request.rs` 的 `e.url(url)`），而 token URL
    /// 明文带 `appid` 与 `secret`——直接 `e.to_string()` 就是把 AppSecret 写进 stderr
    /// 和 `--json` 输出，操作者复制报错贴 issue 就等于把凭据送出去。
    #[test]
    fn a_failed_token_request_never_prints_the_app_secret() {
        let client = WechatClient::with_base_url("wx123", "APPSECRET", "http://127.0.0.1:1");

        let err = client.access_token().expect_err("closed port must fail");

        let message = err.to_string();
        assert!(!message.contains("APPSECRET"), "{message}");
        assert!(!message.contains("secret="), "{message}");
        assert!(message.contains("get_access_token"), "{message}");
    }

    /// 服务端 `errmsg` 是不可信文本：它要是把带凭据的 URL 回显回来，不能原样存。
    #[test]
    fn a_server_error_message_is_scrubbed_before_it_is_stored() {
        let err = api_err(
            "create_draft",
            "https://api.weixin.qq.com/cgi-bin/draft/add?access_token=TOKEN",
            None,
        );

        let message = err.to_string();
        assert!(!message.contains("TOKEN"), "{message}");
        assert!(message.contains("access_token=***"), "{message}");
    }

    /// 服务端回 HTML（登录墙 / 限流页 / WAF）时必须说成「页面」——serde 的
    /// 「expected value at line 1 column 1」读不出该重新登录还是等一等。
    #[test]
    fn an_html_response_is_reported_as_a_page_not_as_a_syntax_error() {
        let err = parse_response(
            "create_draft",
            "<!DOCTYPE html>\n<html><body>登录</body></html>",
        )
        .expect_err("HTML 不是 JSON");

        let message = err.to_string();
        assert!(message.contains("HTML/XML page"), "{message}");
        assert!(
            message.contains("<!DOCTYPE html> <html><body>登录</body></html>"),
            "预览必须折叠成一行：{message}"
        );
    }

    /// JSON 本身坏了不能被误报成登录墙——那会把人送去重新登录，而真实原因是
    /// 接口形状变了。
    #[test]
    fn a_broken_json_response_keeps_the_parser_message() {
        let err = parse_response("create_draft", "{\"errcode\":0,").expect_err("坏 JSON");

        let message = err.to_string();
        assert!(!message.contains("HTML/XML page"), "{message}");
        assert!(message.contains("create_draft:"), "{message}");
        assert!(
            message.contains("EOF while parsing a value"),
            "JSON 本身坏了时必须保留解析器的原始文本：{message}"
        );
    }

    #[test]
    fn a_normal_response_still_parses() {
        let v = parse_response("create_draft", r#"{"errcode":0,"errmsg":"ok"}"#)
            .expect("合法 JSON 必须能解析");
        assert_eq!(v["errcode"], 0);
    }

    #[test]
    fn decode_data_uri_extracts_png_payload() {
        let (filename, data) = decode_data_uri("data:image/png;base64,iVBORw0KGgo=").unwrap();
        assert_eq!(filename, "moonpub-embed.png");
        assert_eq!(data, vec![0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]);
    }

    #[test]
    fn decode_data_uri_rejects_non_image() {
        assert!(decode_data_uri("data:text/html;base64,PGI+").is_none());
        assert!(decode_data_uri("https://x.com/a.png").is_none());
    }

    #[test]
    fn multipart_filename_cannot_close_header_or_inject_lines() {
        // 引号闭合 filename 参数、CRLF 伪造新头字段，都必须失效。
        let payload = "a\"; name=\"evil\r\nContent-Type: text/html\r\n\r\nx.png";
        let escaped = escape_multipart_filename(payload);
        // 双引号保留但必须带反斜杠转义；每个引号前都要有反斜杠，否则仍能闭合参数。
        assert!(
            escaped
                .match_indices('"')
                .all(|(i, _)| i > 0 && escaped.as_bytes()[i - 1] == b'\\'),
            "存在未转义的双引号：{escaped}"
        );
        assert!(!escaped.contains('\r'), "文件名里不能有 CR");
        assert!(!escaped.contains('\n'), "文件名里不能有 LF");
        // 普通封面名保持原样，MIME 判断不受影响。
        assert_eq!(
            escape_multipart_filename("my-article.cover.png"),
            "my-article.cover.png"
        );
    }

    #[test]
    fn access_token_parses() {
        let v: Value =
            serde_json::from_str(r#"{"access_token":"abc123","expires_in":7200}"#).unwrap();
        assert_eq!(v["access_token"].as_str(), Some("abc123"));
        assert!(check_errcode_value(&v, "test").is_ok());
    }

    #[test]
    fn errcode_detected() {
        let v: Value = serde_json::from_str(
            r#"{"errcode":40164,"errmsg":"invalid ip 1.2.3.4 not in whitelist"}"#,
        )
        .unwrap();
        let err = check_errcode_value(&v, "create_draft").unwrap_err();
        let msg = format!("{err}");
        assert!(msg.contains("40164"));
        assert!(msg.contains("1.2.3.4"));
        assert!(msg.contains("stable egress IP"));
        match err {
            AppError::WechatIpWhitelist {
                errcode,
                current_ip,
                message,
                phase,
            } => {
                assert_eq!(errcode, 40164);
                assert_eq!(current_ip.as_deref(), Some("1.2.3.4"));
                assert!(message.starts_with("create_draft errcode=40164:"));
                assert_eq!(phase, FailurePhase::AfterSideEffects);
            }
            other => panic!("expected WechatIpWhitelist, got {other:?}"),
        }
    }

    #[test]
    fn non_40164_errcodes_keep_existing_retry_semantics() {
        let v: Value = serde_json::from_str(
            r#"{"errcode":40007,"errmsg":"invalid media_id; invalid ip 5.6.7.8"}"#,
        )
        .unwrap();
        let err = check_errcode_value(&v, "create_draft").unwrap_err();
        match err {
            AppError::PushFailed { message, ip_hint } => {
                assert!(message.contains("errcode=40007"));
                assert_eq!(ip_hint.as_deref(), Some("5.6.7.8"));
            }
            other => panic!("non-40164 errcode must stay PushFailed, got {other:?}"),
        }
        let busy: Value = serde_json::from_str(r#"{"errcode":45009,"errmsg":"limit"}"#).unwrap();
        let err = check_errcode_value(&busy, "create_draft").unwrap_err();
        assert!(matches!(err, AppError::PushFailed { .. }));
        assert_eq!(classify_failure(&err), RetryDecision::Backoff);
        let whitelist: Value = serde_json::from_str(
            r#"{"errcode":40164,"errmsg":"invalid ip 1.2.3.4 not in whitelist"}"#,
        )
        .unwrap();
        let err = check_errcode_value(&whitelist, "create_draft").unwrap_err();
        assert_eq!(classify_failure(&err), RetryDecision::Never);
    }

    #[test]
    fn errcode_zero_passes() {
        let v: Value =
            serde_json::from_str(r#"{"errcode":0,"errmsg":"ok","media_id":"ABC"}"#).unwrap();
        assert!(check_errcode_value(&v, "test").is_ok());
    }

    #[test]
    fn update_draft_article_extraction() {
        let draft = r#"{"articles":[{"title":"T","content":"<p>hi</p>"}]}"#;
        let mut v: Value = serde_json::from_str(draft).unwrap();
        let first = v["articles"][0].take();
        let body = serde_json::json!({"media_id":"M","index":0,"articles":first}).to_string();
        assert!(body.contains("\"media_id\":\"M\""));
        assert!(body.contains("\"title\":\"T\""));
    }

    #[test]
    fn update_draft_nested_article() {
        let draft = r#"{"articles":[{"title":"T","meta":{"a":1}}]}"#;
        let mut v: Value = serde_json::from_str(draft).unwrap();
        let first = v["articles"][0].take();
        assert!(first["meta"]["a"].as_i64() == Some(1));
    }

    /// 草稿 JSON 缺 `articles` / 空数组 / 不是数组时必须报错，而不是 panic：
    /// `serde_json` 的 `IndexMut` 对越界索引直接 panic，会把一条「草稿文件坏了」
    /// 变成进程崩溃（而且是已经换完 token 之后才崩）。
    #[test]
    fn update_draft_rejects_draft_json_without_articles() -> Result<(), Box<dyn std::error::Error>>
    {
        let root = crate::test_helpers::temp_root("wechat-update-draft-empty")?;
        let client = WechatClient::new("fake_appid", "fake_secret");
        for (name, body) in [
            ("empty", r#"{"articles":[]}"#),
            ("missing", r#"{}"#),
            ("not-an-array", r#"{"articles":{"title":"T"}}"#),
        ] {
            let path = root.join(format!("{name}.draft.json"));
            std::fs::write(&path, body)?;
            let err = client
                .update_draft("fake_token", "MEDIA_1", &path)
                .unwrap_err();
            assert!(err.to_string().contains("no articles"), "{name}: {err}");
        }
        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn mime_detection() {
        assert_eq!(mime_for("cover.png"), "image/png");
        assert_eq!(mime_for("img.JPG"), "image/jpeg");
        assert_eq!(mime_for("anim.GIF"), "image/gif");
        assert_eq!(mime_for("photo.webp"), "image/webp");
    }

    #[test]
    fn uploadable_names_accept_jpeg_spellings_only() {
        assert!(is_uploadable_image_name("a.png"));
        assert!(is_uploadable_image_name("a.JPG"));
        assert!(is_uploadable_image_name("a.JpEg"));
        assert!(!is_uploadable_image_name("a.svg"));
        assert!(!is_uploadable_image_name("a.gif"));
        assert!(!is_uploadable_image_name("a.webp"));
        assert!(!is_uploadable_image_name("png"));
    }

    #[test]
    fn multipart_body_frames_field_mime_and_filename_escaping() {
        // 两个字段名各断言一次：只测 `media` 的话，把 field 参数写死成
        // `media` 仍然全绿，而网页控制台那条路径就会悄悄用错字段名。
        for field in ["media", "file"] {
            let body = multipart_image_body("BOUND", field, "cover\"x.png", b"RAW");
            let text = String::from_utf8(body).expect("multipart body is utf-8 here");
            assert_eq!(
                text,
                format!(
                    "--BOUND\r\n\
                     Content-Disposition: form-data; name=\"{field}\"; filename=\"cover\\\"x.png\"\r\n\
                     Content-Type: image/png\r\n\
                     \r\n\
                     RAW\r\n\
                     --BOUND--\r\n"
                ),
                "field name, escaped filename, MIME and framing all come from one place"
            );
        }
    }

    #[test]
    fn short_digest_is_kept_verbatim_but_collapsed_to_one_line() {
        assert_eq!(bound_digest("短摘要"), "短摘要");
        assert_eq!(
            bound_digest("第一行\n第二行  第三行"),
            "第一行 第二行 第三行"
        );
    }

    #[test]
    fn overlong_digest_is_cut_to_the_utf16_limit_with_an_ellipsis() {
        for (text, units) in [
            ("中".repeat(121), 121),
            ("a".repeat(200), 200),
            // 61 emoji = 122 UTF-16 units: chars().count() would undercount.
            ("😀".repeat(61), 122),
        ] {
            let out = bound_digest(&text);
            assert!(digest_units(&out) <= DIGEST_MAX_UNITS, "{:?}", out);
            assert!(out.ends_with('…'));
            assert!(text.starts_with(out.trim_end_matches('…')));
            assert!(units > DIGEST_MAX_UNITS);
        }
    }

    #[test]
    fn digest_units_counts_emoji_as_two() {
        assert_eq!(digest_units("中文"), 2);
        assert_eq!(digest_units("😀"), 2);
    }

    #[test]
    fn free_publish_response() {
        let v: Value =
            serde_json::from_str(r#"{"errcode":0,"errmsg":"ok","publish_id":"pub_12345"}"#)
                .unwrap();
        assert_eq!(v["publish_id"].as_str(), Some("pub_12345"));
        assert!(check_errcode_value(&v, "free_publish").is_ok());
    }

    #[test]
    fn free_publish_unauthorized() {
        let v: Value =
            serde_json::from_str(r#"{"errcode":48001,"errmsg":"api unauthorized"}"#).unwrap();
        assert!(check_errcode_value(&v, "free_publish").is_err());
    }

    /// These tests drive the real `WechatClient` methods against a local mock
    /// server, so URL building, request bodies, multipart encoding and
    /// `errcode` handling are all exercised — not just isolated JSON parsing.
    mod client_against_mock {
        use super::*;
        use crate::mock_wechat::MockWechat;
        use crate::test_helpers::{create_file, temp_root};

        fn client(mock: &MockWechat) -> WechatClient {
            WechatClient::with_base_url("wx_app", "wx_secret", mock.base_url())
        }

        fn png_fixture(root: &std::path::Path, name: &str, size: usize) -> std::path::PathBuf {
            let path = root.join(name);
            let mut bytes = vec![0u8; size];
            bytes[..8].copy_from_slice(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]);
            create_file(&path, "").unwrap();
            std::fs::write(&path, &bytes).unwrap();
            path
        }

        #[test]
        fn access_token_sends_credentials_and_parses_token() {
            let mock = MockWechat::start([r#"{"access_token":"TOK_1","expires_in":7200}"#]);

            let token = client(&mock).access_token().expect("token");

            assert_eq!(token, "TOK_1");
            let requests = mock.wait_for(1);
            assert_eq!(requests[0].method, "GET");
            assert_eq!(requests[0].path(), "/cgi-bin/token");
            assert!(requests[0].query().contains("grant_type=client_credential"));
            assert!(requests[0].query().contains("appid=wx_app"));
            assert!(requests[0].query().contains("secret=wx_secret"));
        }

        #[test]
        fn access_token_errcode_surfaces_ip_hint() {
            let mock = MockWechat::start([
                r#"{"errcode":40164,"errmsg":"invalid ip 9.9.9.9, not in whitelist"}"#,
            ]);

            let err = client(&mock).access_token().expect_err("errcode must fail");

            let text = err.to_string();
            assert!(text.contains("40164"), "message: {text}");
            assert!(text.contains("9.9.9.9"), "message: {text}");
            match err {
                AppError::WechatIpWhitelist {
                    errcode,
                    current_ip,
                    phase,
                    ..
                } => {
                    assert_eq!(errcode, 40164);
                    assert_eq!(current_ip.as_deref(), Some("9.9.9.9"));
                    assert_eq!(phase, FailurePhase::BeforeSideEffects);
                }
                other => panic!("expected WechatIpWhitelist, got {other:?}"),
            }
            assert_eq!(mock.request_count(), 1, "40164 must be a single request");
        }

        #[test]
        fn errcode_40164_is_never_retried_and_never_refreshes_token() {
            let root = temp_root("wechat-40164-never-retry").unwrap();
            let draft = root.join("demo.draft.json");
            create_file(&draft, r#"{"articles":[{"title":"T"}]}"#).unwrap();
            let mock = MockWechat::start([
                r#"{"errcode":40164,"errmsg":"invalid ip 1.2.3.4, not in whitelist"}"#,
                r#"{"access_token":"SHOULD_NOT_BE_REQUESTED","expires_in":7200}"#,
                r#"{"errcode":0,"errmsg":"ok","media_id":"MUST_NOT_HAPPEN"}"#,
            ]);

            let err = retry_client(&mock, 5)
                .create_draft("TOK", &draft)
                .expect_err("40164 must fail immediately");

            assert!(matches!(err, AppError::WechatIpWhitelist { .. }));
            assert_eq!(classify_failure(&err), RetryDecision::Never);
            std::thread::sleep(std::time::Duration::from_millis(50));
            let requests = mock.wait_for(1);
            assert_eq!(
                mock.request_count(),
                1,
                "40164 must never be retried or refresh token"
            );
            assert_eq!(requests[0].path(), "/cgi-bin/draft/add");
            std::fs::remove_dir_all(root).unwrap();
        }

        #[test]
        fn access_token_missing_field_is_an_error() {
            let mock = MockWechat::start([r#"{"expires_in":7200}"#]);

            let err = client(&mock).access_token().expect_err("missing token");

            assert!(err.to_string().contains("missing access_token"));
        }

        #[test]
        fn create_draft_posts_article_json_and_returns_media_id() {
            let root = temp_root("wechat-create-draft").unwrap();
            let draft = root.join("demo.draft.json");
            create_file(
                &draft,
                r#"{"articles":[{"title":"标题甲","content":"<p>正文</p>","thumb_media_id":"t1"}]}"#,
            )
            .unwrap();
            let mock = MockWechat::start([r#"{"errcode":0,"errmsg":"ok","media_id":"MEDIA_1"}"#]);

            let media_id = client(&mock)
                .create_draft("TOK", &draft)
                .expect("create_draft");

            assert_eq!(media_id, "MEDIA_1");
            let requests = mock.wait_for(1);
            assert_eq!(requests[0].method, "POST");
            assert_eq!(requests[0].path(), "/cgi-bin/draft/add");
            assert!(requests[0].query().contains("access_token=TOK"));
            assert!(requests[0].body_text().contains("标题甲"));
            assert!(requests[0].body_text().contains("<p>正文</p>"));

            std::fs::remove_dir_all(root).unwrap();
        }

        #[test]
        fn create_draft_without_media_id_fails() {
            let root = temp_root("wechat-create-draft-empty").unwrap();
            let draft = root.join("demo.draft.json");
            create_file(&draft, r#"{"articles":[]}"#).unwrap();
            let mock = MockWechat::start([r#"{"errcode":0,"errmsg":"ok"}"#]);

            let err = client(&mock)
                .create_draft("TOK", &draft)
                .expect_err("missing media_id");

            assert!(err.to_string().contains("missing media_id"));

            std::fs::remove_dir_all(root).unwrap();
        }

        #[test]
        fn update_draft_sends_only_the_first_article_with_index_zero() {
            let root = temp_root("wechat-update-draft").unwrap();
            let draft = root.join("demo.draft.json");
            create_file(
                &draft,
                r#"{"articles":[{"title":"第一篇"},{"title":"第二篇"}]}"#,
            )
            .unwrap();
            let mock = MockWechat::start([r#"{"errcode":0,"errmsg":"ok"}"#]);

            client(&mock)
                .update_draft("TOK", "MEDIA_9", &draft)
                .expect("update_draft");

            let body = mock.wait_for(1)[0].body_text();
            assert!(body.contains("\"media_id\":\"MEDIA_9\""), "body: {body}");
            assert!(body.contains("\"index\":0"), "body: {body}");
            assert!(body.contains("第一篇"), "body: {body}");
            assert!(!body.contains("第二篇"), "body: {body}");

            std::fs::remove_dir_all(root).unwrap();
        }

        #[test]
        fn list_drafts_parses_titles_and_total_count() {
            let mock = MockWechat::start([r#"{"errcode":0,"total_count":7,"item_count":2,"item":[
                {"media_id":"M1","update_time":1700000000,"content":{"news_item":[{"title":"标题一"}]}},
                {"media_id":"M2","update_time":1700000100,"content":{"news_item":[{"title":"标题二"}]}}
            ]}"#]);

            let (items, total) = client(&mock).list_drafts("TOK", 0, 20).expect("list");

            assert_eq!(total, 7);
            assert_eq!(items.len(), 2);
            assert_eq!(items[0].media_id, "M1");
            assert_eq!(items[0].title, "标题一");
            assert_eq!(items[1].update_time, 1_700_000_100);
            let body = mock.wait_for(1)[0].body_text();
            assert!(body.contains("\"no_content\":1"), "body: {body}");
        }

        #[test]
        fn delete_draft_posts_media_id() {
            let mock = MockWechat::start([r#"{"errcode":0,"errmsg":"ok"}"#]);

            client(&mock)
                .delete_draft("TOK", "MEDIA_DEL")
                .expect("delete_draft");

            let request = &mock.wait_for(1)[0];
            assert_eq!(request.path(), "/cgi-bin/draft/delete");
            assert!(request.body_text().contains("MEDIA_DEL"));
        }

        #[test]
        fn delete_draft_rejects_errcode() {
            let mock = MockWechat::start([r#"{"errcode":40007,"errmsg":"invalid media_id"}"#]);

            let err = client(&mock)
                .delete_draft("TOK", "BAD")
                .expect_err("errcode 40007");

            assert!(err.to_string().contains("40007"));
        }

        #[test]
        fn free_publish_returns_publish_id() {
            let mock = MockWechat::start([r#"{"errcode":0,"publish_id":"PUB_1"}"#]);

            let publish_id = client(&mock)
                .free_publish("TOK", "MEDIA_1")
                .expect("publish");

            assert_eq!(publish_id, "PUB_1");
            let request = &mock.wait_for(1)[0];
            assert_eq!(request.path(), "/cgi-bin/freepublish/submit");
            assert!(request.body_text().contains("MEDIA_1"));
        }

        #[test]
        fn free_publish_unauthorized_is_an_error() {
            let mock = MockWechat::start([r#"{"errcode":48001,"errmsg":"api unauthorized"}"#]);

            let err = client(&mock)
                .free_publish("TOK", "MEDIA_1")
                .expect_err("48001");

            assert!(err.to_string().contains("48001"));
        }

        #[test]
        fn preview_image_sends_image_msgtype_with_wxname_and_media_id() {
            let mock = MockWechat::start([r#"{"errcode":0,"errmsg":"ok"}"#]);

            client(&mock)
                .preview_image("TOK", "wxid_123", "MEDIA_1")
                .expect("preview");

            let request = &mock.wait_for(1)[0];
            assert_eq!(request.path(), "/cgi-bin/message/mass/preview");
            assert!(request.query().contains("access_token=TOK"));
            let body: Value = serde_json::from_str(&request.body_text()).expect("json body");
            assert_eq!(body["msgtype"], "image");
            assert_eq!(body["towxname"], "wxid_123");
            assert_eq!(body["image"]["media_id"], "MEDIA_1");
        }

        #[test]
        fn preview_image_unauthorized_is_an_error() {
            let mock = MockWechat::start([r#"{"errcode":48001,"errmsg":"api unauthorized"}"#]);

            let err = client(&mock)
                .preview_image("TOK", "wxid_123", "MEDIA_1")
                .expect_err("48001");

            assert!(err.to_string().contains("48001"));
        }

        #[test]
        fn upload_image_uses_material_endpoint_with_multipart_body() {
            let root = temp_root("wechat-upload-material").unwrap();
            let image = png_fixture(&root, "cover.png", 32);
            let mock = MockWechat::start([r#"{"errcode":0,"media_id":"THUMB_1"}"#]);

            let media_id = client(&mock).upload_image("TOK", &image).expect("upload");

            assert_eq!(media_id, "THUMB_1");
            let request = &mock.wait_for(1)[0];
            assert_eq!(request.path(), "/cgi-bin/material/add_material");
            assert!(request.query().contains("type=image"));
            let raw = String::from_utf8_lossy(&request.body);
            assert!(raw.contains("name=\"media\""), "multipart field missing");
            assert!(raw.contains("filename=\"cover.png\""), "filename missing");
            assert!(raw.contains("Content-Type: image/png"), "mime missing");

            std::fs::remove_dir_all(root).unwrap();
        }

        #[test]
        fn upload_image_url_returns_cdn_url() {
            let root = temp_root("wechat-upload-imgurl").unwrap();
            let image = png_fixture(&root, "body.png", 64);
            let mock = MockWechat::start([r#"{"errcode":0,"url":"https://mmbiz.qpic.cn/x.png"}"#]);

            let url = client(&mock)
                .upload_image_url("TOK", &image)
                .expect("upload_image_url");

            assert_eq!(url, "https://mmbiz.qpic.cn/x.png");
            assert_eq!(mock.wait_for(1)[0].path(), "/cgi-bin/media/uploadimg");

            std::fs::remove_dir_all(root).unwrap();
        }

        #[test]
        fn upload_image_url_rejects_gif_before_any_request() {
            let root = temp_root("wechat-upload-gif").unwrap();
            let image = png_fixture(&root, "anim.gif", 16);
            let mock = MockWechat::start([r#"{"errcode":0,"url":"unused"}"#]);

            let err = client(&mock)
                .upload_image_url("TOK", &image)
                .expect_err("gif rejected");

            assert!(err.to_string().contains("only accepts jpg/png"));
            std::thread::sleep(std::time::Duration::from_millis(50));
            assert_eq!(mock.request_count(), 0, "must not hit the API");

            std::fs::remove_dir_all(root).unwrap();
        }

        #[test]
        fn upload_image_url_rejects_oversized_file_before_any_request() {
            let root = temp_root("wechat-upload-big").unwrap();
            let image = png_fixture(&root, "big.png", 1024 * 1024 + 1);
            let mock = MockWechat::start([r#"{"errcode":0,"url":"unused"}"#]);

            let err = client(&mock)
                .upload_image_url("TOK", &image)
                .expect_err("oversized rejected");

            assert!(err.to_string().contains("exceeds 1 MB"));
            std::thread::sleep(std::time::Duration::from_millis(50));
            assert_eq!(mock.request_count(), 0, "must not hit the API");

            std::fs::remove_dir_all(root).unwrap();
        }

        #[test]
        fn upload_image_url_bytes_sends_filename_and_payload() {
            let mock = MockWechat::start([r#"{"errcode":0,"url":"https://cdn/embed.png"}"#]);
            let payload = [0x89, 0x50, 0x4E, 0x47, 0x00, 0x01];

            let url = client(&mock)
                .upload_image_url_bytes("TOK", "moonpub-embed.png", &payload)
                .expect("upload bytes");

            assert_eq!(url, "https://cdn/embed.png");
            let request = &mock.wait_for(1)[0];
            let raw = String::from_utf8_lossy(&request.body);
            assert!(raw.contains("filename=\"moonpub-embed.png\""));
            assert!(
                request.body.windows(payload.len()).any(|w| w == payload),
                "payload bytes missing from multipart body"
            );
        }

        #[test]
        fn upload_image_url_bytes_enforces_size_limit() {
            let mock = MockWechat::start([r#"{"errcode":0,"url":"unused"}"#]);
            let payload = vec![0u8; 1024 * 1024 + 1];

            let err = client(&mock)
                .upload_image_url_bytes("TOK", "big.png", &payload)
                .expect_err("oversized");

            assert!(err.to_string().contains("exceeds 1 MB"));
            assert_eq!(mock.request_count(), 0);
        }

        #[test]
        fn http_error_status_is_reported_as_push_failure() {
            // No response queued: the client connects, gets EOF and must fail
            // rather than panic or silently return an empty value.
            let mock = MockWechat::start(Vec::<String>::new());

            let err = client(&mock)
                .access_token()
                .expect_err("no server response");

            assert!(matches!(err, AppError::PushFailed { .. }));
        }

        // ── retry：临时错误重试，永久错误立即失败 ─────────────────────────────

        fn retry_client(mock: &MockWechat, attempts: u32) -> WechatClient {
            WechatClient::with_base_url("wx_app", "wx_secret", mock.base_url())
                .with_retry_policy(RetryPolicy {
                    max_attempts: attempts,
                    base_delay_ms: 0,
                    max_delay_ms: 0,
                })
                .with_sleep(|_| {})
        }

        #[test]
        fn rate_limit_then_success_retries_with_the_same_token() {
            let root = temp_root("wechat-retry-ratelimit").unwrap();
            let draft = root.join("demo.draft.json");
            create_file(&draft, r#"{"articles":[{"title":"T"}]}"#).unwrap();
            let mock = MockWechat::start([
                r#"{"errcode":45009,"errmsg":"api freq out of limit"}"#,
                r#"{"errcode":45011,"errmsg":"api minutely freq limit"}"#,
                r#"{"errcode":0,"errmsg":"ok","media_id":"MEDIA_RETRY"}"#,
            ]);

            let media_id = retry_client(&mock, 3)
                .create_draft("TOK", &draft)
                .expect("third attempt must succeed");

            assert_eq!(media_id, "MEDIA_RETRY");
            let requests = mock.wait_for(3);
            assert_eq!(requests.len(), 3, "two retries then success");
            // 重放用的是同一个 token；URL 不能被第二次调用覆盖成空值。
            assert!(
                requests
                    .iter()
                    .all(|r| r.path() == "/cgi-bin/draft/add"
                        && r.query().contains("access_token=TOK")),
                "every replay must carry the original token"
            );
            std::fs::remove_dir_all(root).unwrap();
        }

        #[test]
        fn token_expired_refreshes_once_then_replays_with_new_token() {
            let root = temp_root("wechat-retry-token").unwrap();
            let draft = root.join("demo.draft.json");
            create_file(&draft, r#"{"articles":[{"title":"T"}]}"#).unwrap();
            let mock = MockWechat::start([
                r#"{"errcode":42001,"errmsg":"access_token expired"}"#,
                // 刷新拿到的新 token。
                r#"{"access_token":"TOK_FRESH","expires_in":7200}"#,
                r#"{"errcode":0,"errmsg":"ok","media_id":"MEDIA_FRESH"}"#,
            ]);

            let media_id = retry_client(&mock, 3)
                .create_draft("TOK_OLD", &draft)
                .expect("replay with fresh token must succeed");

            assert_eq!(media_id, "MEDIA_FRESH");
            let requests = mock.wait_for(3);
            assert_eq!(requests.len(), 3);
            assert_eq!(requests[0].path(), "/cgi-bin/draft/add");
            assert!(requests[0].query().contains("access_token=TOK_OLD"));
            assert_eq!(requests[1].path(), "/cgi-bin/token");
            assert_eq!(requests[2].path(), "/cgi-bin/draft/add");
            assert!(
                requests[2].query().contains("access_token=TOK_FRESH"),
                "replay must use the refreshed token"
            );
            std::fs::remove_dir_all(root).unwrap();
        }

        #[test]
        fn permanent_error_is_not_retried() {
            let root = temp_root("wechat-retry-permanent").unwrap();
            let draft = root.join("demo.draft.json");
            create_file(&draft, r#"{"articles":[{"title":"T"}]}"#).unwrap();
            // 40164 = IP whitelist：重试一万次也改不了配置。
            let mock = MockWechat::start([
                r#"{"errcode":40164,"errmsg":"invalid ip 1.2.3.4, not in whitelist"}"#,
                r#"{"errcode":0,"errmsg":"ok","media_id":"MUST_NOT_HAPPEN"}"#,
            ]);

            let err = retry_client(&mock, 5)
                .create_draft("TOK", &draft)
                .expect_err("whitelist error must fail immediately");

            assert!(err.to_string().contains("40164"));
            std::thread::sleep(std::time::Duration::from_millis(50));
            assert_eq!(mock.request_count(), 1, "permanent error must not retry");
            std::fs::remove_dir_all(root).unwrap();
        }

        #[test]
        fn retry_budget_is_bounded_and_last_error_surfaces() {
            let root = temp_root("wechat-retry-budget").unwrap();
            let draft = root.join("demo.draft.json");
            create_file(&draft, r#"{"articles":[{"title":"T"}]}"#).unwrap();
            let mock = MockWechat::start([
                r#"{"errcode":45009,"errmsg":"limit"}"#,
                r#"{"errcode":45009,"errmsg":"limit"}"#,
                r#"{"errcode":45009,"errmsg":"limit"}"#,
                r#"{"errcode":0,"errmsg":"ok","media_id":"SHOULD_NOT_BE_SENT"}"#,
            ]);

            let err = retry_client(&mock, 3)
                .create_draft("TOK", &draft)
                .expect_err("budget exhausted");

            assert!(
                err.to_string().contains("45009"),
                "last errcode must surface"
            );
            std::thread::sleep(std::time::Duration::from_millis(50));
            assert_eq!(mock.request_count(), 3, "at most max_attempts requests");
            std::fs::remove_dir_all(root).unwrap();
        }

        #[test]
        fn token_refresh_happens_at_most_once() {
            let root = temp_root("wechat-retry-refresh-once").unwrap();
            let draft = root.join("demo.draft.json");
            create_file(&draft, r#"{"articles":[{"title":"T"}]}"#).unwrap();
            let mock = MockWechat::start([
                r#"{"errcode":42001,"errmsg":"expired"}"#,
                r#"{"access_token":"TOK_2","expires_in":7200}"#,
                r#"{"errcode":42001,"errmsg":"still expired"}"#,
                r#"{"access_token":"TOK_3","expires_in":7200}"#,
            ]);

            let err = retry_client(&mock, 5)
                .create_draft("TOK_1", &draft)
                .expect_err("a second expiry must fail, not loop");

            assert!(err.to_string().contains("42001"));
            std::thread::sleep(std::time::Duration::from_millis(50));
            assert_eq!(mock.request_count(), 3, "one refresh + two draft calls");
            std::fs::remove_dir_all(root).unwrap();
        }

        #[test]
        fn classification_only_retries_recoverable_codes() {
            let cases = [
                (45009, RetryDecision::Backoff),
                (45011, RetryDecision::Backoff),
                (45007, RetryDecision::Backoff),
                (-1, RetryDecision::Backoff),
                (40001, RetryDecision::RefreshToken),
                (40014, RetryDecision::RefreshToken),
                (42001, RetryDecision::RefreshToken),
                (42007, RetryDecision::RefreshToken),
                (40164, RetryDecision::Never),
                (40007, RetryDecision::Never),
                (48001, RetryDecision::Never),
            ];
            for (code, expected) in cases {
                let err = api_err("op", &format!("errcode={code}: msg"), None);
                assert_eq!(classify_failure(&err), expected, "errcode {code}");
            }
            assert_eq!(
                classify_failure(&network_err("http_post", "connection reset")),
                RetryDecision::Backoff
            );
            assert_eq!(
                classify_failure(&api_err("create_draft", "missing media_id", None)),
                RetryDecision::Never
            );
        }

        #[test]
        fn backoff_grows_exponentially_and_saturates() {
            let policy = RetryPolicy {
                max_attempts: 10,
                base_delay_ms: 300,
                max_delay_ms: 1000,
            };
            assert_eq!(backoff_delay(&policy, 0).as_millis(), 300);
            assert_eq!(backoff_delay(&policy, 1).as_millis(), 600);
            assert_eq!(backoff_delay(&policy, 2).as_millis(), 1000);
            // 大 attempt 不能把 u64 移位溢出。
            assert_eq!(backoff_delay(&policy, 99).as_millis(), 1000);
        }
    }
}
