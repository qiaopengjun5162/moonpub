//! 公众号「贴图」（微信官方叫图片消息 `newspic`）的离线构造 + 草稿/预览入口。
//!
//! 与普通图文（news）的三点硬差别，写在这里防止有人照抄 `render::build_draft_json`：
//! - `article_type` 必须是 `newspic`，正文 `content` 是**纯文本**（塞 HTML 会原样显示）；
//! - 图片走 `image_info.image_list[].image_media_id`，且必须是**永久素材** media_id
//!   （`material/add_material`），不能用正文图那种 `media/uploadimg` 的临时 CDN URL；
//! - 没有 `thumb_media_id`（首张图自动当封面）、没有 `digest`、没有原文链接。
//!
//! `build_newspic_draft_json` 是纯函数，字段与转义由单测钉死；网络部分复用
//! `wechat::WechatClient` 已有实现，默认只建草稿 + 发预览到手机，群发需显式 `--publish`。

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::config::{Config, resolve_channel};
use crate::error::AppError;
use crate::json_util::escape_json;
use crate::push::{
    WechatCopyRiskFinding, list_copy_risk_findings, merge_copy_risk_findings, scan_plain_copy_risk,
};
use crate::vkh_dedup::{DedupConfig, DedupDecision, QueryKind};
use crate::wechat::WechatClient;
use crate::wechat_whitelist::Channel;

/// 微信文档硬上限：一条图片消息最多 20 张，首张即封面。
pub const MAX_IMAGES: usize = 20;
/// 微信文档：贴图正文最多 2 万字。超出按字符边界截断，不让中文/emoji 被切坏。
pub const MAX_TEXT_CHARS: usize = 20_000;

/// `wechat-image` 草稿留档目录（相对当前工作目录）；`publish-tupian` 会重扫同标题的留档。
pub(crate) const DRAFT_DIR: &str = ".moonpub/wechat-image";

/// cookie 通道在 Phase 3 落地前没有 newspic 实现：替代路径必须指向
/// 已有命令，且 `next_command` 以 `moonpub ` 开头。
const COOKIE_ALT: &str = "Phase 3 前 cookie 通道尚未覆盖贴图；请改用 `moonpub test-yulan --tupian --title <title>` 扫码预览，或 `moonpub publish-tupian --title <title>` 发布已有贴图草稿";
const COOKIE_NEXT: &str = "moonpub test-yulan --tupian --title <title>";

/// 构造 `draft/add` 的 newspic 文章 JSON（单个 article 对象，不含外层 articles 数组）。
///
/// 字段顺序固定，方便单测逐字比对；`escape_json` 与正文渲染共用同一实现，
/// 标题/正文里的引号和换行不会破坏 JSON。
pub fn build_newspic_article_json(title: &str, text: &str, image_media_ids: &[String]) -> String {
    let images: Vec<String> = image_media_ids
        .iter()
        .map(|id| {
            format!(
                "{{\n        \"image_media_id\": \"{}\"\n      }}",
                escape_json(id)
            )
        })
        .collect();
    format!(
        "{{\n    \"article_type\": \"newspic\",\n    \"title\": \"{}\",\n    \"content\": \"{}\",\n    \"image_info\": {{\n      \"image_list\": [\n        {}\n      ]\n    }},\n    \"need_open_comment\": 0,\n    \"only_fans_can_comment\": 0\n  }}",
        escape_json(title),
        escape_json(text),
        images.join(",\n        ")
    )
}

/// 包成 `draft/add` 整个请求体。单独一层是为了让单测只看 article 字段时不用剥外层。
pub fn build_newspic_draft_json(title: &str, text: &str, image_media_ids: &[String]) -> String {
    format!(
        "{{\n  \"articles\": [\n    {}\n  ]\n}}\n",
        build_newspic_article_json(title, text, image_media_ids)
    )
}

/// 上传前的本地校验：文件存在、是微信收的位图格式、张数在 1..=20。
/// 这一步只挡「注定失败的调用」，不假装判断图片内容是否适合发布。
fn check_images(images: &[PathBuf]) -> Result<(), AppError> {
    if images.is_empty() {
        return Err(AppError::MissingValue("wechat-image <图片>"));
    }
    if images.len() > MAX_IMAGES {
        return Err(AppError::ImagePrep {
            path: images[MAX_IMAGES].clone(),
            reason: format!("贴图一次最多 {MAX_IMAGES} 张图，收到 {} 张", images.len()),
            hint: "减少图片数量后重试；首张图会自动作为封面。",
        });
    }
    for path in images {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        if !matches!(ext.as_str(), "jpg" | "jpeg" | "png") {
            return Err(AppError::ImagePrep {
                path: path.clone(),
                reason: format!("贴图素材只接受 jpg/jpeg/png，收到 .{ext}"),
                hint: "先用任意工具转成 jpg 或 png 再重试。",
            });
        }
        if !path.is_file() {
            return Err(AppError::Io {
                path: path.clone(),
                source: std::io::Error::new(std::io::ErrorKind::NotFound, "图片文件不存在"),
            });
        }
    }
    Ok(())
}

fn truncate_chars(text: &str, max: usize) -> &str {
    match text.char_indices().nth(max) {
        Some((at, _)) => &text[..at],
        None => text,
    }
}

/// 贴图文案（标题 + 截断到微信上限后的正文）的广告法高危词命中；只收 `high-risk`。
fn newspic_copy_risk_high(title: &str, text: &str) -> Vec<WechatCopyRiskFinding> {
    let mut findings = scan_plain_copy_risk(title, "title");
    let body = truncate_chars(text, MAX_TEXT_CHARS);
    merge_copy_risk_findings(&mut findings, scan_plain_copy_risk(body, "text"));
    findings
}

/// `--publish` 直发前的硬闸：有 `high-risk` 命中就在换 token 之前拒；
/// 默认只建草稿/发预览的路径不拒，由报告打印 warning。
fn image_post_copy_risk_gate(
    publish: bool,
    findings: &[WechatCopyRiskFinding],
) -> Result<(), AppError> {
    if !publish || findings.is_empty() {
        return Ok(());
    }
    Err(AppError::BuildFailed {
        step: "wechat-image",
        message: format!(
            "贴图文案命中 {} 处广告法高危词（{}）：--publish 会直接群发，在换 token 之前拒；\
             请先改 --title/--text 里这些词再重试（notice 级不拦）",
            findings.len(),
            list_copy_risk_findings(findings)
        ),
    })
}

/// 贴图 `--ai`（内容含 AI 生成成分）与 `--publish`（直接群发）组合：草稿 API
/// 写不进平台「AI 生成」内容声明，自动群发会把未声明的 AI 内容发出去，所以在换
/// token 之前拒。只建草稿/发预览不拒，由报告打印 warning 并写侧车留档。
fn image_post_ai_declaration_gate(ai_generated: bool, publish: bool) -> Result<(), AppError> {
    if !ai_generated || !publish {
        return Ok(());
    }
    Err(AppError::BuildFailed {
        step: "wechat-image",
        message: "贴图 --ai 声明内容含 AI 生成成分：--publish 会直接群发，\
            而草稿 API 写不进平台「AI 生成」内容声明，在换 token 之前拒；\
            请改人工在公众号后台发表并勾选平台「AI 生成」内容声明，\
            或确认内容并非 AI 生成后去掉 --ai 再重试"
            .to_owned(),
    })
}

/// 草稿路径上的 AI 声明警告行（空串表示未声明 AI）：当前只建草稿，手动发表时
/// 必须在公众号后台勾选平台「AI 生成」内容声明。
fn image_post_ai_declaration_warning_line(ai_generated: bool) -> String {
    if !ai_generated {
        return String::new();
    }
    "\n  ⚠ 贴图 --ai 声明内容含 AI 生成成分：当前只建草稿，\
     请在公众号后台发表时勾选平台「AI 生成」内容声明（--publish 自动群发会拒绝 AI 声明贴图）"
        .to_owned()
}

/// 草稿留档的 AI 声明侧车路径：`draft/add` 的请求体不能塞自定义字段，所以
/// 声明单独落盘为 `<stem>.draft.meta.json`，由 `publish-tupian` 按标题消费。
fn draft_meta_path(draft_json: &Path) -> PathBuf {
    let name = draft_json
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    let stem = name.strip_suffix(".draft.json").unwrap_or(name);
    draft_json.with_file_name(format!("{stem}.draft.meta.json"))
}

/// 落盘 AI 声明侧车：`draft/add` 的请求体不能塞自定义字段，
/// `publish-tupian` 按标题扫这份侧车。
fn write_ai_declaration_meta(draft_json: &Path, title: &str) -> Result<(), AppError> {
    let meta_json = draft_meta_path(draft_json);
    let meta_body = serde_json::json!({
        "title": title,
        "ai_declaration_required": true,
    })
    .to_string();
    std::fs::write(&meta_json, meta_body).map_err(|source| AppError::Io {
        path: meta_json,
        source,
    })
}

/// 本地留档里同标题、声明了 AI 生成的侧车记录（`wechat-image --ai` 写入）：
/// `publish-tupian` 自动点「发表」不会替用户勾选平台声明，所以在开浏览器之前拒。
pub(crate) fn local_draft_ai_declaration(dir: &Path, title: &str) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        if !name.ends_with(".draft.meta.json") {
            continue;
        }
        let Ok(body) = std::fs::read_to_string(&path) else {
            continue;
        };
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&body) else {
            continue;
        };
        if value["ai_declaration_required"].as_bool() == Some(true)
            && value["title"].as_str() == Some(title)
        {
            return true;
        }
    }
    false
}

/// 本地留档的贴图草稿（`.moonpub/wechat-image/*.draft.json`）里标题与 `title`
/// 完全一致的记录：`publish-tupian` 只拿到 `--title`，正文在后台，这里把本地
/// 留档的标题 + 正文重扫一遍，避免「标题干净、正文高危」从网页发表溜过去。
pub(crate) fn local_draft_copy_risk(dir: &Path, title: &str) -> Vec<WechatCopyRiskFinding> {
    let mut findings = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return findings;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
            continue;
        }
        let Ok(body) = std::fs::read_to_string(&path) else {
            continue;
        };
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&body) else {
            continue;
        };
        let Some(article) = value["articles"].get(0) else {
            continue;
        };
        let draft_title = article["title"].as_str().unwrap_or_default();
        if draft_title != title {
            continue;
        }
        merge_copy_risk_findings(&mut findings, scan_plain_copy_risk(draft_title, "title"));
        let content = article["content"].as_str().unwrap_or_default();
        merge_copy_risk_findings(&mut findings, scan_plain_copy_risk(content, "text"));
    }
    findings
}

fn client_from_config(cfg: &Config) -> Result<WechatClient, AppError> {
    let appid = std::env::var("WECHAT_APPID")
        .ok()
        .or_else(|| cfg.wechat_appid.clone())
        .ok_or(AppError::MissingEnvVar("WECHAT_APPID"))?;
    let secret =
        std::env::var("WECHAT_SECRET").map_err(|_| AppError::MissingEnvVar("WECHAT_SECRET"))?;
    Ok(WechatClient::new(appid, secret))
}

/// 预览接收人：`--to` > `WECHAT_PREVIEW_TO` > `.moonpub/preview_to`。
/// 和 `configure`/`ship` 的解析顺序保持一致；没配就报错，不悄悄跳过——
/// 贴图命令的整个目的就是把东西发到手机上看，没有接收人就没有意义。
fn preview_recipient(explicit: Option<&str>) -> Option<String> {
    let env = std::env::var("WECHAT_PREVIEW_TO").ok();
    let file = std::fs::read_to_string(Path::new(".moonpub").join("preview_to")).ok();
    pick_preview_recipient(explicit, env.as_deref(), file.as_deref())
}

/// `preview_recipient` 的纯判据：显式 `--to` > 环境变量 > 持久化文件，空白一律当没配。
/// 拆出来是为了不改进程环境或 cwd 也能钉住优先级与空白处理。
fn pick_preview_recipient(
    explicit: Option<&str>,
    env: Option<&str>,
    file: Option<&str>,
) -> Option<String> {
    for candidate in [explicit, env] {
        if let Some(to) = candidate.map(str::trim).filter(|v| !v.is_empty()) {
            return Some(to.to_owned());
        }
    }
    file.map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_owned)
}

fn draft_file_name(title: &str) -> String {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let safe: String = title
        .chars()
        .take(16)
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    format!("{stamp}-{safe}.draft.json")
}

pub(crate) struct ImagePostRequest<'a> {
    pub(crate) images: &'a [PathBuf],
    pub(crate) title: &'a str,
    pub(crate) text: &'a str,
    /// CLI 给的显式收件人；`run_image_post` 会按 --to > env > 文件解析。
    pub(crate) to: Option<&'a str>,
    /// 显式群发。默认只建草稿并发预览，绝不擅自群发。
    pub(crate) publish: bool,
    /// `--ai`：声明贴图内容含 AI 生成成分。
    pub(crate) ai_generated: bool,
}

#[derive(Debug)]
pub(crate) struct ImagePostOutcome {
    pub(crate) draft_media_id: String,
    pub(crate) image_media_ids: Vec<String>,
    pub(crate) preview_to: Option<String>,
    pub(crate) publish_id: Option<String>,
    pub(crate) draft_json: PathBuf,
    /// 标题/正文命中 `high-risk` 广告法词：草稿路径会继续但报告打印 warning，
    /// `--publish` 已在换 token 之前被 `image_post_copy_risk_gate` 拒掉。
    pub(crate) copy_risk_high: Vec<WechatCopyRiskFinding>,
    /// `--ai` 声明：草稿路径会继续但报告打印 warning 并写侧车，
    /// `--publish` 已在换 token 之前被 `image_post_ai_declaration_gate` 拒掉。
    pub(crate) ai_declaration_required: bool,
}

/// `--dry-run` 离线预演回执：只含本地校验结论与后续计划，
/// 不含 media_id，因为没有换 token、没有上传、没有建草稿。
#[derive(Debug)]
pub(crate) struct ImagePostDryRunOutcome {
    pub(crate) title: String,
    pub(crate) images: Vec<PathBuf>,
    pub(crate) text_chars: usize,
    pub(crate) text_truncated: bool,
    pub(crate) publish_intent: bool,
    pub(crate) ai_declaration_required: bool,
    /// vkh 查重闸门结论（规格 `docs/sdd/vkh-dedup-gate/spec.md` 阶段 2）：
    /// 以标题为查询（标题命中只警告）；无 vkh 时 `degraded`，不伪装 pass。
    pub(crate) dedup: DedupDecision,
}

impl ImagePostDryRunOutcome {
    fn plan(&self) -> Vec<&'static str> {
        let mut plan = vec![
            "upload permanent image material",
            "create newspic draft",
            "send phone preview",
        ];
        if self.ai_declaration_required {
            plan.push("publish manually in WeChat backend and tick AI declaration");
        } else if self.publish_intent {
            plan.push("mass publish after human confirmation");
        } else {
            plan.push("publish manually after human confirmation");
        }
        plan
    }

    pub(crate) fn text_report(&self) -> String {
        let verdict = if self.dedup.is_blocked() {
            "BLOCKED by vkh dedup gate (offline; no token, no draft, no network)"
        } else {
            "ok (offline; no token, no draft, no network)"
        };
        let mut out = format!(
            "wechat-image dry-run {verdict}\n  title: {}\n  images: {} (first is cover)\n  text chars: {}{}\n  ai_declaration_required: {}\n  {}\n  plan: {}",
            self.title,
            self.images.len(),
            self.text_chars,
            if self.text_truncated {
                " (truncated to limit)"
            } else {
                ""
            },
            self.ai_declaration_required,
            self.dedup.report_line(),
            self.plan().join(" -> ")
        );
        out.push_str(&image_post_ai_declaration_warning_line(
            self.ai_declaration_required,
        ));
        out
    }

    pub(crate) fn json_report(&self) -> String {
        serde_json::json!({
            "command": "wechat-image",
            "dry_run": true,
            "ok": !self.dedup.is_blocked(),
            "vkh_dedup": self.dedup.receipt_json(),
            "network": false,
            "draft_created": false,
            "title": self.title,
            "image_count": self.images.len(),
            "images": self.images,
            "text_chars": self.text_chars,
            "text_truncated": self.text_truncated,
            "publish_intent": self.publish_intent,
            "ai_declaration_required": self.ai_declaration_required,
            "copy_risk_high": [],
            "plan": self.plan(),
        })
        .to_string()
    }
}

/// 离线预演入口：侧车目录固定为 `.moonpub/wechat-image`。
pub(crate) fn run_image_post_dry_run(
    request: ImagePostRequest<'_>,
) -> Result<ImagePostDryRunOutcome, AppError> {
    run_image_post_dry_run_in(Path::new(DRAFT_DIR), request)
}

/// 同上，但查重配置可注入，单测用假 vkh 钉死 blocked / degraded 语义。
#[cfg(test)]
pub(crate) fn run_image_post_dry_run_with_dedup(
    dir: &Path,
    request: ImagePostRequest<'_>,
    dedup_config: &DedupConfig,
) -> Result<ImagePostDryRunOutcome, AppError> {
    run_image_post_dry_run_inner(dir, request, dedup_config)
}

/// `--dry-run` 校验本体（规格 `docs/sdd/wechat-image-dry-run.md`）：
/// 闸门顺序 AI 标识 -> 标题 -> 图片 -> copy_risk；高危词在预演即硬拒，
/// 比草稿路径更严，因为通过即代表可进入人工确认。不构造 client、
/// 不读凭证、不写草稿留档，结构上没有网络 seam。
pub(crate) fn run_image_post_dry_run_in(
    dir: &Path,
    request: ImagePostRequest<'_>,
) -> Result<ImagePostDryRunOutcome, AppError> {
    run_image_post_dry_run_inner(dir, request, &DedupConfig::from_env())
}

fn run_image_post_dry_run_inner(
    dir: &Path,
    request: ImagePostRequest<'_>,
    dedup_config: &DedupConfig,
) -> Result<ImagePostDryRunOutcome, AppError> {
    image_post_ai_declaration_gate(request.ai_generated, request.publish)?;
    if !request.ai_generated && local_draft_ai_declaration(dir, request.title) {
        return Err(AppError::BuildFailed {
            step: "wechat-image",
            message: "本地同标题贴图留档已声明含 AI 生成成分，但本次未给 --ai：\
                dry-run 拒绝未声明的 AI 内容；请补 --ai 重新预演，\
                或确认内容并非 AI 生成后删除同标题 .draft.meta.json 侧车"
                .to_owned(),
        });
    }
    if request.title.trim().is_empty() {
        return Err(AppError::BuildFailed {
            step: "wechat-image",
            message: "贴图标题不能为空：请给 --title 一个非空标题后重新 dry-run".to_owned(),
        });
    }
    check_images(request.images)?;
    let findings = newspic_copy_risk_high(request.title, request.text);
    if !findings.is_empty() {
        return Err(AppError::BuildFailed {
            step: "wechat-image",
            message: format!(
                "贴图文案命中 {} 处广告法高危词（{}）：dry-run 是发表前闸门，\
                 在换 token 之前拒；请先改 --title/--text 里这些词再重试（notice 级不拦）",
                findings.len(),
                list_copy_risk_findings(&findings)
            ),
        });
    }
    let text_chars = request.text.chars().count();
    // 查重闸门（阶段 2）：贴图没有来源标识，以标题为查询（只警告，
    // 除非使用者调低拦截阈值）。blocked 在 dry-run 只报告、不产生
    // 发布副作用（规格 REQ-9）；无 vkh 时 degraded 警告，不伪装 pass。
    let dedup = crate::vkh_dedup::check(dedup_config, request.title, QueryKind::Title);
    Ok(ImagePostDryRunOutcome {
        title: request.title.to_owned(),
        images: request.images.to_vec(),
        text_chars: text_chars.min(MAX_TEXT_CHARS),
        text_truncated: text_chars > MAX_TEXT_CHARS,
        publish_intent: request.publish,
        ai_declaration_required: request.ai_generated,
        dedup,
    })
}

/// 统一通道判定（`config::resolve_channel`）：选到 cookie 且 Phase 3 尚未覆盖
/// 贴图时，在构建 client / 调 `/cgi-bin/token` 之前明确失败，不静默回落 appsecret。
fn ensure_image_channel(cfg: &Config, env_auth_method: Option<&str>) -> Result<(), AppError> {
    let resolution = resolve_channel(cfg, env_auth_method, "wechat-image");
    if resolution.resolved_channel == Channel::Cookie && !resolution.cookie_supported {
        return Err(AppError::CookieAuthUnsupported {
            command: "wechat-image",
            alternative: COOKIE_ALT.to_owned(),
            next_command: COOKIE_NEXT.to_owned(),
        });
    }
    Ok(())
}

/// 上传永久素材 → 建 newspic 草稿 → 发预览到手机（可选再群发）。
///
/// 草稿 JSON 落到 `.moonpub/wechat-image/`，留档可复核；每一步的 media_id 都回传，
/// 失败时不吞错。预览失败不会回滚草稿（草稿已建成就有 media_id，可手动处理）。
pub(crate) fn run_image_post(
    cfg: &Config,
    request: ImagePostRequest<'_>,
) -> Result<ImagePostOutcome, AppError> {
    image_post_ai_declaration_gate(request.ai_generated, request.publish)?;
    let env_auth_method = std::env::var("WECHAT_AUTH_METHOD").ok();
    ensure_image_channel(cfg, env_auth_method.as_deref())?;
    let findings = newspic_copy_risk_high(request.title, request.text);
    image_post_copy_risk_gate(request.publish, &findings)?;
    let client = client_from_config(cfg)?;
    let recipient = preview_recipient(request.to);
    run_image_post_with(&client, Path::new(DRAFT_DIR), recipient.as_deref(), request)
}

/// Same flow with an injected client, draft directory and recipient, so tests
/// can drive the full request sequence against `MockWechat` without credentials
/// or cwd/env side effects. Those three are the only environment-coupled seams.
pub(crate) fn run_image_post_with(
    client: &WechatClient,
    dir: &Path,
    recipient: Option<&str>,
    request: ImagePostRequest<'_>,
) -> Result<ImagePostOutcome, AppError> {
    image_post_ai_declaration_gate(request.ai_generated, request.publish)?;
    check_images(request.images)?;
    let copy_risk_high = newspic_copy_risk_high(request.title, request.text);
    image_post_copy_risk_gate(request.publish, &copy_risk_high)?;

    let token = client.access_token()?;

    let mut image_media_ids = Vec::with_capacity(request.images.len());
    for path in request.images {
        image_media_ids.push(client.upload_image(&token, path)?);
    }

    let text = truncate_chars(request.text, MAX_TEXT_CHARS);
    let body = build_newspic_draft_json(request.title, text, &image_media_ids);

    std::fs::create_dir_all(dir).map_err(|source| AppError::Io {
        path: dir.to_path_buf(),
        source,
    })?;
    let draft_json = dir.join(draft_file_name(request.title));
    std::fs::write(&draft_json, body).map_err(|source| AppError::Io {
        path: draft_json.clone(),
        source,
    })?;
    if request.ai_generated {
        write_ai_declaration_meta(&draft_json, request.title)?;
    }

    let draft_media_id = client.create_draft(&token, &draft_json)?;

    let preview_to = recipient.map(str::to_owned);
    if let Some(to) = preview_to.as_deref() {
        client.preview_image(&token, to, &image_media_ids[0])?;
    }

    let publish_id = if request.publish {
        Some(client.free_publish(&token, &draft_media_id)?)
    } else {
        None
    };

    Ok(ImagePostOutcome {
        draft_media_id,
        image_media_ids,
        preview_to,
        publish_id,
        draft_json,
        copy_risk_high,
        ai_declaration_required: request.ai_generated,
    })
}

impl ImagePostOutcome {
    pub(crate) fn text_report(&self) -> String {
        let mut out = format!(
            "posted image message (newspic)\n  draft media_id: {}\n  images uploaded: {}\n  draft json: {}",
            self.draft_media_id,
            self.image_media_ids.len(),
            self.draft_json.display()
        );
        match self.preview_to.as_deref() {
            Some(to) => out.push_str(&format!("\n  preview sent to: {to}")),
            None => {
                out.push_str("\n  preview skipped: no recipient (use --to or .moonpub/preview_to)")
            }
        }
        if let Some(id) = &self.publish_id {
            out.push_str(&format!("\n  published: {id}"));
        } else {
            out.push_str(
                "\n  not published; check the preview then publish manually or use --publish",
            );
        }
        out.push_str(&image_post_ai_declaration_warning_line(
            self.ai_declaration_required,
        ));
        if let Some(warning) = crate::push::copy_risk_warning_line(&self.copy_risk_high) {
            out.push_str(&warning);
        }
        out
    }

    pub(crate) fn json_report(&self) -> String {
        serde_json::json!({
            "command": "wechat-image",
            "draft_media_id": self.draft_media_id,
            "image_media_ids": self.image_media_ids,
            "preview_to": self.preview_to,
            "publish_id": self.publish_id,
            "draft_json": self.draft_json,
            "copy_risk_high": self.copy_risk_high,
            "ai_declaration_required": self.ai_declaration_required,
        })
        .to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids() -> Vec<String> {
        vec!["MEDIA_1".to_owned(), "MEDIA_2".to_owned()]
    }

    #[test]
    fn newspic_has_no_thumb_digest_or_source_url() {
        let body = build_newspic_draft_json("标题", "正文", &ids());
        assert!(body.contains("\"article_type\": \"newspic\""));
        assert!(body.contains("\"image_media_id\": \"MEDIA_1\""));
        assert!(body.contains("\"image_media_id\": \"MEDIA_2\""));
        for forbidden in ["thumb_media_id", "digest", "content_source_url", "author"] {
            assert!(!body.contains(forbidden), "{forbidden} must not appear");
        }
    }

    #[test]
    fn newspic_body_is_plain_text_with_json_escaping() {
        let body = build_newspic_draft_json("A \"quote\"", "line1\nline2", &ids());
        assert!(body.contains("A \\\"quote\\\""));
        assert!(body.contains("line1\\nline2"));
    }

    #[test]
    fn empty_image_list_still_emits_valid_shape() {
        let body = build_newspic_draft_json("t", "c", &[]);
        assert!(body.contains("\"image_list\": [\n        \n      ]"));
    }

    #[test]
    fn truncate_chars_keeps_emoji_whole() {
        let text = "一二三🙂四五";
        assert_eq!(truncate_chars(text, 4), "一二三🙂");
        assert_eq!(truncate_chars(text, 6), text);
    }

    #[test]
    fn draft_file_name_is_dated_sanitised_and_bounded() {
        let name = draft_file_name("周末/随手 拍:photo");
        assert!(name.ends_with(".draft.json"), "name: {name}");
        let stamp: String = name.chars().take_while(|c| c.is_ascii_digit()).collect();
        assert!(!stamp.is_empty(), "name: {name}");
        assert!(!name.contains('/'), "name: {name}");
        assert!(!name.contains(' '), "name: {name}");
        assert!(!name.contains(':'), "name: {name}");
        // 文件名 stem 最多 16 个来自标题的字符，时间戳另算。
        let stem = name
            .trim_end_matches(".draft.json")
            .split_once('-')
            .map(|(_, s)| s)
            .unwrap_or_default();
        assert!(stem.chars().count() <= 16, "stem: {stem}");
        // 别名不同的标题不能指向同一个草稿文件（同名会互相覆盖）。
        assert_ne!(draft_file_name("A"), draft_file_name("B"));
    }

    #[test]
    fn json_report_carries_every_media_id_and_decision() {
        let outcome = ImagePostOutcome {
            draft_media_id: "DRAFT_1".to_owned(),
            image_media_ids: vec!["IMG_1".to_owned(), "IMG_2".to_owned()],
            preview_to: Some("wxid_1".to_owned()),
            publish_id: None,
            draft_json: PathBuf::from("drafts/x.draft.json"),
            copy_risk_high: Vec::new(),
            ai_declaration_required: false,
        };
        let value: serde_json::Value =
            serde_json::from_str(&outcome.json_report()).expect("json_report must be valid JSON");
        assert_eq!(value["command"], "wechat-image");
        assert_eq!(value["draft_media_id"], "DRAFT_1");
        assert_eq!(value["image_media_ids"][0], "IMG_1");
        assert_eq!(value["image_media_ids"][1], "IMG_2");
        assert_eq!(value["preview_to"], "wxid_1");
        assert!(value["publish_id"].is_null());
        assert_eq!(value["draft_json"], "drafts/x.draft.json");
        assert_eq!(value["copy_risk_high"], serde_json::json!([]));
        assert_eq!(value["ai_declaration_required"], false);
    }

    #[test]
    fn check_images_rejects_too_many_and_bad_extension() {
        let many: Vec<PathBuf> = (0..=MAX_IMAGES)
            .map(|i| PathBuf::from(format!("{i}.png")))
            .collect();
        assert!(check_images(&many).is_err());
        assert!(check_images(&[PathBuf::from("x.gif")]).is_err());
    }

    #[test]
    fn full_flow_uploads_drafts_previews_and_publishes_in_order_against_mock() {
        use crate::mock_wechat::MockWechat;
        use crate::test_helpers::{create_file, temp_root};

        let root = temp_root("wechat-image-post").unwrap();
        let img = root.join("photo.png");
        create_file(&img, "").unwrap();
        let drafts = root.join("drafts");

        let mock = MockWechat::start([
            r#"{"access_token":"TOK","expires_in":7200}"#,
            r#"{"errcode":0,"media_id":"IMG_1"}"#,
            r#"{"errcode":0,"media_id":"DRAFT_1"}"#,
            r#"{"errcode":0,"errmsg":"ok"}"#,
            r#"{"errcode":0,"publish_id":"PUB_1"}"#,
        ]);
        let client = WechatClient::with_base_url("app", "secret", mock.base_url());
        let outcome = run_image_post_with(
            &client,
            &drafts,
            Some("wxid_1"),
            ImagePostRequest {
                images: std::slice::from_ref(&img),
                title: "周末",
                text: "正文",
                to: None,
                publish: true,
                ai_generated: false,
            },
        )
        .unwrap();

        assert_eq!(outcome.draft_media_id, "DRAFT_1");
        assert_eq!(outcome.image_media_ids, vec!["IMG_1".to_owned()]);
        assert_eq!(outcome.preview_to.as_deref(), Some("wxid_1"));
        assert_eq!(outcome.publish_id.as_deref(), Some("PUB_1"));

        let requests = mock.wait_for(5);
        let paths: Vec<&str> = requests.iter().map(|r| r.path()).collect();
        assert_eq!(
            paths,
            vec![
                "/cgi-bin/token",
                "/cgi-bin/material/add_material",
                "/cgi-bin/draft/add",
                "/cgi-bin/message/mass/preview",
                "/cgi-bin/freepublish/submit",
            ]
        );
        let draft_body = requests[2].body_text();
        assert!(draft_body.contains("\"article_type\": \"newspic\""));
        assert!(draft_body.contains("IMG_1"));
        assert!(!draft_body.contains("thumb_media_id"));
        let preview_body: serde_json::Value =
            serde_json::from_str(&requests[3].body_text()).unwrap();
        assert_eq!(preview_body["image"]["media_id"], "IMG_1");
        assert_eq!(preview_body["towxname"], "wxid_1");

        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn full_flow_default_skips_publish_and_preview_without_recipient() {
        use crate::mock_wechat::MockWechat;
        use crate::test_helpers::{create_file, temp_root};

        let root = temp_root("wechat-image-draft-only").unwrap();
        let img = root.join("photo.jpg");
        create_file(&img, "").unwrap();
        let drafts = root.join("drafts");

        let mock = MockWechat::start([
            r#"{"access_token":"TOK","expires_in":7200}"#,
            r#"{"errcode":0,"media_id":"IMG_1"}"#,
            r#"{"errcode":0,"media_id":"DRAFT_1"}"#,
        ]);
        let client = WechatClient::with_base_url("app", "secret", mock.base_url());
        let outcome = run_image_post_with(
            &client,
            &drafts,
            None,
            ImagePostRequest {
                images: std::slice::from_ref(&img),
                title: "T",
                text: "",
                to: None,
                publish: false,
                ai_generated: false,
            },
        )
        .unwrap();

        assert_eq!(outcome.preview_to, None);
        assert_eq!(outcome.publish_id, None);
        assert_eq!(mock.wait_for(3).len(), 3);
        let report = outcome.text_report();
        assert!(report.contains("preview skipped"));
        assert!(report.contains("not published"));

        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn preview_recipient_trims_an_explicit_recipient() {
        assert_eq!(
            preview_recipient(Some("  wxid_1  ")),
            Some("wxid_1".to_owned())
        );
    }

    #[test]
    fn preview_recipient_priority_is_explicit_then_env_then_file() {
        assert_eq!(
            pick_preview_recipient(Some(" explicit "), Some("env"), Some("file")),
            Some("explicit".to_owned())
        );
        assert_eq!(
            pick_preview_recipient(Some("   "), Some(" env "), Some("file")),
            Some("env".to_owned())
        );
        assert_eq!(
            pick_preview_recipient(None, Some(" \t "), Some(" file\n")),
            Some("file".to_owned())
        );
        assert_eq!(pick_preview_recipient(None, None, Some(" \n")), None);
        assert_eq!(pick_preview_recipient(None, None, None), None);
    }

    #[test]
    fn check_images_allows_exactly_the_maximum_and_reports_the_overflow() {
        use crate::test_helpers::{create_file, temp_root};

        let root = temp_root("wechat-image-limit").unwrap();
        let paths: Vec<PathBuf> = (0..=MAX_IMAGES)
            .map(|i| {
                let path = root.join(format!("{i}.png"));
                create_file(&path, "").unwrap();
                path
            })
            .collect();

        assert!(check_images(&paths[..MAX_IMAGES]).is_ok());

        let error = check_images(&paths).unwrap_err();
        match error {
            AppError::ImagePrep { path, reason, .. } => {
                assert_eq!(path, paths[MAX_IMAGES]);
                assert!(
                    reason.contains(&format!("最多 {MAX_IMAGES} 张")),
                    "reason: {reason}"
                );
            }
            other => panic!("expected ImagePrep overflow error, got {other:?}"),
        }

        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn draft_file_name_keeps_safe_characters_and_replaces_the_rest() {
        let name = draft_file_name("a-b_c d/e:f");
        assert!(name.ends_with("-a-b_c_d_e_f.draft.json"), "name: {name}");
    }

    #[test]
    fn cookie_channel_fails_before_token_with_alternatives() {
        let cookie_cfg = Config {
            wechat_auth_method: Some("cookie".to_owned()),
            ..Config::default()
        };
        let err = ensure_image_channel(&cookie_cfg, None).unwrap_err();
        match &err {
            AppError::CookieAuthUnsupported {
                command,
                alternative,
                next_command,
            } => {
                assert_eq!(*command, "wechat-image");
                assert!(
                    alternative.contains("moonpub test-yulan --tupian"),
                    "{alternative}"
                );
                assert!(
                    alternative.contains("moonpub publish-tupian"),
                    "{alternative}"
                );
                assert!(next_command.starts_with("moonpub "), "{next_command}");
                assert!(
                    next_command.contains("test-yulan --tupian"),
                    "{next_command}"
                );
            }
            other => panic!("expected CookieAuthUnsupported, got {other:?}"),
        }
        let message = err.to_string();
        assert!(
            message.contains("cookie mode does not cover `wechat-image`"),
            "{message}"
        );
        assert!(message.contains("moonpub test-yulan --tupian"), "{message}");
        assert!(message.contains("moonpub publish-tupian"), "{message}");

        let err = ensure_image_channel(&Config::default(), Some(" COOKIE ")).unwrap_err();
        assert!(matches!(err, AppError::CookieAuthUnsupported { .. }));
    }

    #[test]
    fn default_appsecret_flow_is_unchanged() {
        assert!(ensure_image_channel(&Config::default(), None).is_ok());
        assert!(ensure_image_channel(&Config::default(), Some("appsecret")).is_ok());
        let appsecret_cfg = Config {
            wechat_auth_method: Some("appsecret".to_owned()),
            ..Config::default()
        };
        assert!(ensure_image_channel(&appsecret_cfg, Some("")).is_ok());
        // toml 写 cookie 但 env 显式覆盖为 appsecret：按解析结果走 appsecret。
        let cookie_cfg = Config {
            wechat_auth_method: Some("cookie".to_owned()),
            ..Config::default()
        };
        assert!(ensure_image_channel(&cookie_cfg, Some("appsecret")).is_ok());

        use crate::mock_wechat::MockWechat;
        use crate::test_helpers::{create_file, temp_root};

        let root = temp_root("wechat-image-default-appsecret").unwrap();
        let img = root.join("photo.png");
        create_file(&img, "").unwrap();
        let drafts = root.join("drafts");
        let mock = MockWechat::start([
            r#"{"access_token":"TOK","expires_in":7200}"#,
            r#"{"errcode":0,"media_id":"IMG_1"}"#,
            r#"{"errcode":0,"media_id":"DRAFT_1"}"#,
            r#"{"errcode":0,"errmsg":"ok"}"#,
        ]);
        let client = WechatClient::with_base_url("app", "secret", mock.base_url());
        let outcome = run_image_post_with(
            &client,
            &drafts,
            Some("wxid_1"),
            ImagePostRequest {
                images: std::slice::from_ref(&img),
                title: "周末",
                text: "正文",
                to: None,
                publish: false,
                ai_generated: false,
            },
        )
        .unwrap();

        let requests = mock.wait_for(4);
        let paths: Vec<&str> = requests.iter().map(|request| request.path()).collect();
        assert_eq!(
            paths,
            vec![
                "/cgi-bin/token",
                "/cgi-bin/material/add_material",
                "/cgi-bin/draft/add",
                "/cgi-bin/message/mass/preview",
            ]
        );
        let value: serde_json::Value =
            serde_json::from_str(&outcome.json_report()).expect("json_report");
        let mut keys: Vec<&str> = value
            .as_object()
            .expect("object")
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            vec![
                "ai_declaration_required",
                "command",
                "copy_risk_high",
                "draft_json",
                "draft_media_id",
                "image_media_ids",
                "preview_to",
                "publish_id",
            ]
        );
        assert_eq!(value["command"], "wechat-image");
        assert_eq!(value["draft_media_id"], "DRAFT_1");
        assert_eq!(value["preview_to"], "wxid_1");
        assert!(value["publish_id"].is_null());

        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn cookie_failure_never_falls_back_to_appsecret() {
        // 即使配置里写着 appid，cookie 通道也不得悄悄回落 appsecret。
        let cfg = Config {
            wechat_appid: Some("wx123".to_owned()),
            wechat_auth_method: Some("cookie".to_owned()),
            ..Config::default()
        };
        let err = ensure_image_channel(&cfg, Some("cookie")).unwrap_err();
        assert!(
            matches!(err, AppError::CookieAuthUnsupported { .. }),
            "must fail as CookieAuthUnsupported, got {err:?}"
        );
        assert!(
            ensure_image_channel(&cfg, Some("appsecret")).is_ok(),
            "explicit appsecret must still work"
        );
        assert!(!crate::config::COOKIE_AUTH_COMMANDS.contains(&"wechat-image"));
        let resolution = resolve_channel(&cfg, Some("cookie"), "wechat-image");
        assert_eq!(resolution.resolved_channel, Channel::Cookie);
        assert!(!resolution.cookie_supported);
    }

    /// `--publish` 会直接群发：标题命中广告法高危词必须在换 token / 碰网络之前拒。
    /// mock 一个响应都不给，`request_count() == 0` 同时钉死「拒绝发生在 token 之前」。
    #[test]
    fn publish_refuses_high_risk_title_before_any_request() {
        use crate::mock_wechat::MockWechat;
        use crate::test_helpers::{create_file, temp_root};

        let root = temp_root("wechat-image-copy-risk-publish").unwrap();
        let img = root.join("photo.png");
        create_file(&img, "").unwrap();
        let mock = MockWechat::start([] as [&str; 0]);
        let client = WechatClient::with_base_url("app", "secret", mock.base_url());

        let err = run_image_post_with(
            &client,
            &root.join("drafts"),
            None,
            ImagePostRequest {
                images: std::slice::from_ref(&img),
                title: "全网第一的周末",
                text: "正文",
                to: None,
                publish: true,
                ai_generated: false,
            },
        )
        .expect_err("high-risk title must block --publish");

        assert!(
            matches!(
                &err,
                AppError::BuildFailed {
                    step: "wechat-image",
                    ..
                }
            ),
            "got: {err:?}"
        );
        let message = err.to_string();
        assert!(message.contains("广告法高危词"), "{message}");
        assert!(message.contains("第一@title"), "{message}");
        assert_eq!(mock.request_count(), 0, "must refuse before any token call");
        assert!(
            !root.join("drafts").exists(),
            "no draft json may be written"
        );

        std::fs::remove_dir_all(root).ok();
    }

    /// 草稿 + 预览路径不拒：正文里的高危词写进 warning 与 JSON `copy_risk_high`，
    /// 让人在手动发表前改掉。
    #[test]
    fn draft_only_warns_on_high_risk_body_and_json_lists_it() {
        use crate::mock_wechat::MockWechat;
        use crate::test_helpers::{create_file, temp_root};

        let root = temp_root("wechat-image-copy-risk-draft").unwrap();
        let img = root.join("photo.png");
        create_file(&img, "").unwrap();
        let drafts = root.join("drafts");
        let mock = MockWechat::start([
            r#"{"access_token":"TOK","expires_in":7200}"#,
            r#"{"errcode":0,"media_id":"IMG_1"}"#,
            r#"{"errcode":0,"media_id":"DRAFT_1"}"#,
        ]);
        let client = WechatClient::with_base_url("app", "secret", mock.base_url());

        let outcome = run_image_post_with(
            &client,
            &drafts,
            None,
            ImagePostRequest {
                images: std::slice::from_ref(&img),
                title: "周末",
                text: "这是最佳路线",
                to: None,
                publish: false,
                ai_generated: false,
            },
        )
        .unwrap();

        assert_eq!(mock.wait_for(3).len(), 3);
        assert_eq!(
            outcome.copy_risk_high,
            vec![WechatCopyRiskFinding {
                word: "最佳".to_owned(),
                origin: "text".to_owned(),
            }]
        );
        let report = outcome.text_report();
        assert!(report.contains("广告法高危词"), "{report}");
        assert!(report.contains("最佳@text"), "{report}");
        let value: serde_json::Value = serde_json::from_str(&outcome.json_report()).unwrap();
        assert_eq!(value["copy_risk_high"][0]["word"], "最佳");
        assert_eq!(value["copy_risk_high"][0]["origin"], "text");

        std::fs::remove_dir_all(root).ok();
    }

    /// `notice` 级（「最好」）不进硬闸：`--publish` 照常群发。
    #[test]
    fn notice_level_words_do_not_block_publish() {
        use crate::mock_wechat::MockWechat;
        use crate::test_helpers::{create_file, temp_root};

        let root = temp_root("wechat-image-copy-risk-notice").unwrap();
        let img = root.join("photo.png");
        create_file(&img, "").unwrap();
        let drafts = root.join("drafts");
        let mock = MockWechat::start([
            r#"{"access_token":"TOK","expires_in":7200}"#,
            r#"{"errcode":0,"media_id":"IMG_1"}"#,
            r#"{"errcode":0,"media_id":"DRAFT_1"}"#,
            r#"{"errcode":0,"publish_id":"PUB_1"}"#,
        ]);
        let client = WechatClient::with_base_url("app", "secret", mock.base_url());

        let outcome = run_image_post_with(
            &client,
            &drafts,
            None,
            ImagePostRequest {
                images: std::slice::from_ref(&img),
                title: "最好的周末",
                text: "正文",
                to: None,
                publish: true,
                ai_generated: false,
            },
        )
        .unwrap();

        assert_eq!(outcome.publish_id.as_deref(), Some("PUB_1"));
        assert!(outcome.copy_risk_high.is_empty());
        assert_eq!(mock.wait_for(4).len(), 4);

        std::fs::remove_dir_all(root).ok();
    }

    /// `run_image_post` 的硬闸在 `client_from_config` 之前：没配凭据时高危险文案要报
    /// 广告法拒绝，而不是 MissingEnvVar。
    #[test]
    fn run_image_post_refuses_publish_before_credentials() {
        let err = run_image_post(
            &Config::default(),
            ImagePostRequest {
                images: &[],
                title: "全网第一",
                text: "",
                to: None,
                publish: true,
                ai_generated: false,
            },
        )
        .expect_err("high-risk publish must fail before credentials");
        assert!(
            matches!(
                &err,
                AppError::BuildFailed {
                    step: "wechat-image",
                    ..
                }
            ),
            "got: {err:?}"
        );
        assert!(err.to_string().contains("广告法高危词"), "{err}");
    }

    /// `publish-tupian` 重扫的本地留档：只有标题完全一致的草稿才并进来，正文高危词
    /// 以 `text` 记录；标题不匹配的草稿不参与。
    #[test]
    fn local_draft_copy_risk_matches_title_and_rescans_content() {
        use crate::test_helpers::{create_file, temp_root};

        let root = temp_root("wechat-image-local-draft-risk").unwrap();
        let body = build_newspic_draft_json("周末", "这是最佳路线", &ids());
        create_file(&root.join("1--.draft.json"), &body).unwrap();
        create_file(
            &root.join("2-other.draft.json"),
            &build_newspic_draft_json("别的", "全网第一", &ids()),
        )
        .unwrap();
        create_file(&root.join("broken.draft.json"), "not json").unwrap();

        let findings = local_draft_copy_risk(&root, "周末");
        assert_eq!(
            findings,
            vec![WechatCopyRiskFinding {
                word: "最佳".to_owned(),
                origin: "text".to_owned(),
            }]
        );
        assert!(local_draft_copy_risk(&root, "不存在").is_empty());
        assert!(local_draft_copy_risk(&root.join("missing"), "周末").is_empty());

        std::fs::remove_dir_all(root).ok();
    }

    /// `--publish` + `--ai`：草稿 API 写不进平台 AI 声明，必须在换 token / 碰网络
    /// 之前拒；同时命中广告法高危词时先报 AI 声明（AI 拒绝排在文案高危词之前）。
    #[test]
    fn publish_refuses_ai_declaration_before_any_request_and_before_copy_risk() {
        use crate::mock_wechat::MockWechat;
        use crate::test_helpers::{create_file, temp_root};

        let root = temp_root("wechat-image-ai-publish").unwrap();
        let img = root.join("photo.png");
        create_file(&img, "").unwrap();
        let mock = MockWechat::start([] as [&str; 0]);
        let client = WechatClient::with_base_url("app", "secret", mock.base_url());

        let err = run_image_post_with(
            &client,
            &root.join("drafts"),
            None,
            ImagePostRequest {
                images: std::slice::from_ref(&img),
                title: "全网第一的周末",
                text: "这是最佳路线",
                to: None,
                publish: true,
                ai_generated: true,
            },
        )
        .expect_err("--ai must block --publish");

        assert!(
            matches!(
                &err,
                AppError::BuildFailed {
                    step: "wechat-image",
                    ..
                }
            ),
            "got: {err:?}"
        );
        let message = err.to_string();
        assert!(message.contains("AI 生成"), "{message}");
        assert!(message.contains("--ai"), "{message}");
        assert!(!message.contains("广告法高危词"), "{message}");
        assert_eq!(mock.request_count(), 0, "must refuse before any token call");
        assert!(
            !root.join("drafts").exists(),
            "no draft or sidecar may be written"
        );

        std::fs::remove_dir_all(root).ok();
    }

    /// `run_image_post` 的 AI 闸在 `client_from_config` 之前：没配凭据时
    /// `--publish --ai` 要报 AI 拒绝，而不是 MissingEnvVar。
    #[test]
    fn run_image_post_refuses_publish_ai_before_credentials() {
        let err = run_image_post(
            &Config::default(),
            ImagePostRequest {
                images: &[],
                title: "周末",
                text: "",
                to: None,
                publish: true,
                ai_generated: true,
            },
        )
        .expect_err("--ai publish must fail before credentials");
        assert!(
            matches!(
                &err,
                AppError::BuildFailed {
                    step: "wechat-image",
                    ..
                }
            ),
            "got: {err:?}"
        );
        assert!(err.to_string().contains("AI 生成"), "{err}");
    }

    /// 草稿路径不拒 `--ai`：照常建草稿，打印 warning、JSON 标
    /// `ai_declaration_required`，并写同标题侧车供 `publish-tupian` 消费；
    /// `draft/add` 的请求体本身不能加自定义字段。
    #[test]
    fn draft_only_warns_on_ai_declaration_and_writes_sidecar() {
        use crate::mock_wechat::MockWechat;
        use crate::test_helpers::{create_file, temp_root};

        let root = temp_root("wechat-image-ai-draft").unwrap();
        let img = root.join("photo.png");
        create_file(&img, "").unwrap();
        let drafts = root.join("drafts");
        let mock = MockWechat::start([
            r#"{"access_token":"TOK","expires_in":7200}"#,
            r#"{"errcode":0,"media_id":"IMG_1"}"#,
            r#"{"errcode":0,"media_id":"DRAFT_1"}"#,
        ]);
        let client = WechatClient::with_base_url("app", "secret", mock.base_url());

        let outcome = run_image_post_with(
            &client,
            &drafts,
            None,
            ImagePostRequest {
                images: std::slice::from_ref(&img),
                title: "周末",
                text: "走走",
                to: None,
                publish: false,
                ai_generated: true,
            },
        )
        .unwrap();

        assert_eq!(mock.wait_for(3).len(), 3);
        assert!(outcome.ai_declaration_required);
        let report = outcome.text_report();
        assert!(report.contains("AI 生成"), "{report}");
        assert!(report.contains("--ai"), "{report}");
        let value: serde_json::Value = serde_json::from_str(&outcome.json_report()).unwrap();
        assert_eq!(value["ai_declaration_required"], true);

        let meta = draft_meta_path(&outcome.draft_json);
        assert!(
            meta.exists(),
            "ai sidecar must be written: {}",
            meta.display()
        );
        let meta_body = std::fs::read_to_string(&meta).unwrap();
        let meta_value: serde_json::Value = serde_json::from_str(&meta_body).unwrap();
        assert_eq!(meta_value["title"], "周末");
        assert_eq!(meta_value["ai_declaration_required"], true);
        assert!(local_draft_ai_declaration(&drafts, "周末"));
        assert!(!local_draft_ai_declaration(&drafts, "别的"));

        let draft_body = std::fs::read_to_string(&outcome.draft_json).unwrap();
        assert!(
            !draft_body.contains("ai_declaration_required"),
            "draft/add body must stay API-shaped: {draft_body}"
        );

        std::fs::remove_dir_all(root).ok();
    }

    /// 本地 AI 侧车只认同标题且 `ai_declaration_required == true` 的
    /// `*.draft.meta.json`；普通草稿 JSON、别的标题、坏文件、缺目录都不算。
    #[test]
    fn local_draft_ai_declaration_only_matches_same_title_meta_records() {
        use crate::test_helpers::{create_file, temp_root};

        let root = temp_root("wechat-image-ai-sidecar").unwrap();
        create_file(
            &root.join("1-weekend.draft.meta.json"),
            r#"{"title":"周末","ai_declaration_required":true}"#,
        )
        .unwrap();
        create_file(
            &root.join("2-draft.draft.json"),
            &build_newspic_draft_json("周末", "正文", &ids()),
        )
        .unwrap();
        create_file(
            &root.join("3-false.draft.meta.json"),
            r#"{"title":"别的","ai_declaration_required":false}"#,
        )
        .unwrap();
        create_file(&root.join("4-broken.draft.meta.json"), "not json").unwrap();

        assert!(local_draft_ai_declaration(&root, "周末"));
        assert!(!local_draft_ai_declaration(&root, "别的"));
        assert!(!local_draft_ai_declaration(&root, "不存在"));
        assert!(!local_draft_ai_declaration(&root.join("missing"), "周末"));

        std::fs::remove_dir_all(root).ok();
    }

    fn dry_run_request<'a>(
        images: &'a [PathBuf],
        title: &'a str,
        publish: bool,
        ai_generated: bool,
    ) -> ImagePostRequest<'a> {
        ImagePostRequest {
            images,
            title,
            text: "正文",
            to: None,
            publish,
            ai_generated,
        }
    }

    /// AC-1：正常 AI 贴图 dry-run 通过，回执标明离线、未建草稿与后续计划。
    #[test]
    fn dry_run_passes_normal_ai_image_and_reports_plan() {
        use crate::test_helpers::{create_file, temp_root};

        let root = temp_root("wechat-image-dry-run-ok").unwrap();
        let img = root.join("arch.png");
        create_file(&img, "").unwrap();
        let images = vec![img];
        let outcome = run_image_post_dry_run_in(
            &root.join("drafts"),
            dry_run_request(&images, "我做了一个本地优先的发布工具", false, true),
        )
        .unwrap();
        let value: serde_json::Value = serde_json::from_str(&outcome.json_report()).unwrap();
        assert_eq!(value["dry_run"], true);
        assert_eq!(value["network"], false);
        assert_eq!(value["draft_created"], false);
        assert_eq!(value["image_count"], 1);
        assert_eq!(value["ai_declaration_required"], true);
        assert_eq!(value["copy_risk_high"], serde_json::json!([]));
        assert!(outcome.text_report().contains("dry-run ok"));
        assert!(
            !root.join("drafts").exists(),
            "dry-run must not write draft archive"
        );
        std::fs::remove_dir_all(root).ok();
    }

    /// vkh 查重接线（vkh-dedup-gate 阶段 2 / AC-9）：无 vkh 时回执是
    /// degraded 警告、不伪装 pass；标题命中且阈值调低时 blocked，
    /// dry-run 只报告（ok=false）且不写草稿留档。
    #[cfg(unix)]
    #[test]
    fn dry_run_reports_vkh_dedup_degraded_and_blocked() {
        use std::os::unix::fs::PermissionsExt;

        use crate::test_helpers::{create_file, temp_root};

        let root = temp_root("wechat-image-dry-run-dedup").unwrap();
        let img = root.join("arch.png");
        create_file(&img, "").unwrap();
        let images = vec![img];
        let drafts = root.join("drafts");

        let missing = DedupConfig {
            bin: Some("/nonexistent/vkh-for-test".to_owned()),
            ..DedupConfig::default()
        };
        let outcome = run_image_post_dry_run_with_dedup(
            &drafts,
            dry_run_request(&images, "周末随手拍", false, false),
            &missing,
        )
        .unwrap();
        let value: serde_json::Value = serde_json::from_str(&outcome.json_report()).unwrap();
        assert_eq!(value["vkh_dedup"]["status"], "degraded");
        assert_eq!(value["vkh_dedup"]["schema"], "vkh-dedup-gate/v1");
        assert_eq!(value["ok"], true, "degraded 不硬拦 dry-run");
        assert!(outcome.text_report().contains("[degraded]"));

        let fake = root.join("vkh-fake");
        create_file(
            &fake,
            "#!/bin/sh\necho '{\"id\":\"BV1mNkBzrEKM\",\"title\":\"周末随手拍\",\"url\":\"https://www.bilibili.com/video/BV1mNkBzrEKM\",\"url_norm\":\"\",\"source_kind\":\"bili\",\"kinds\":[\"结构化笔记\"]}'\n",
        )
        .unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        let strict = DedupConfig {
            bin: Some(fake.display().to_string()),
            block_threshold: 0.5,
            ..DedupConfig::default()
        };
        let outcome = run_image_post_dry_run_with_dedup(
            &drafts,
            dry_run_request(&images, "周末随手拍", false, false),
            &strict,
        )
        .unwrap();
        let value: serde_json::Value = serde_json::from_str(&outcome.json_report()).unwrap();
        assert_eq!(value["vkh_dedup"]["status"], "blocked");
        assert_eq!(value["ok"], false, "blocked 必须在回执里明确拦截");
        assert!(outcome.text_report().contains("BLOCKED"));
        assert!(outcome.text_report().contains("BV1mNkBzrEKM"));
        assert!(!drafts.exists(), "blocked 的 dry-run 不许写草稿留档");

        std::fs::remove_dir_all(root).ok();
    }

    /// AC-2/3/5：dry-run 能失败——高危词、AI+publish、空标题、坏图都硬拒，
    /// 且 AI 闸排在 copy_risk 之前。
    #[test]
    fn dry_run_refuses_violations_before_any_network() {
        use crate::test_helpers::{create_file, temp_root};

        let root = temp_root("wechat-image-dry-run-refuse").unwrap();
        let img = root.join("photo.png");
        create_file(&img, "").unwrap();
        let images = vec![img];
        let drafts = root.join("drafts");

        let err = run_image_post_dry_run_in(
            &drafts,
            dry_run_request(&images, "全网第一的周末", false, false),
        )
        .expect_err("high-risk title must fail dry-run");
        assert!(err.to_string().contains("广告法高危词"), "{err}");

        let err = run_image_post_dry_run_in(
            &drafts,
            dry_run_request(&images, "全网第一的周末", true, true),
        )
        .expect_err("ai + publish must fail dry-run");
        let message = err.to_string();
        assert!(message.contains("AI 生成"), "{message}");
        assert!(!message.contains("广告法高危词"), "{message}");

        assert!(
            run_image_post_dry_run_in(&drafts, dry_run_request(&images, "  ", false, false))
                .is_err()
        );
        let bad = vec![root.join("photo.gif")];
        assert!(
            run_image_post_dry_run_in(&drafts, dry_run_request(&bad, "周末", false, false))
                .is_err()
        );
        let missing = vec![root.join("missing.png")];
        assert!(
            run_image_post_dry_run_in(&drafts, dry_run_request(&missing, "周末", false, false))
                .is_err()
        );
        std::fs::remove_dir_all(root).ok();
    }

    /// AC-4：本地同标题侧车已声明 AI、本次未给 `--ai` 时 dry-run 拒绝未声明。
    #[test]
    fn dry_run_refuses_undeclared_ai_from_local_sidecar() {
        use crate::test_helpers::{create_file, temp_root};

        let root = temp_root("wechat-image-dry-run-sidecar").unwrap();
        let img = root.join("arch.png");
        create_file(&img, "").unwrap();
        let drafts = root.join("drafts");
        create_file(
            &drafts.join("1-arch.draft.meta.json"),
            r#"{"title":"架构图","ai_declaration_required":true}"#,
        )
        .unwrap();
        let images = vec![img];
        let err =
            run_image_post_dry_run_in(&drafts, dry_run_request(&images, "架构图", false, false))
                .expect_err("undeclared AI must fail dry-run");
        assert!(err.to_string().contains("--ai"), "{err}");
        assert!(
            run_image_post_dry_run_in(&drafts, dry_run_request(&images, "架构图", false, true))
                .is_ok()
        );
        std::fs::remove_dir_all(root).ok();
    }
}
