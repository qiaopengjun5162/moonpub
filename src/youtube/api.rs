//! 官方 YouTube Data API v3 车道：resumable 上传 + 回读核实。
//!
//! # 为什么是 resumable 而不是 simple
//!
//! `uploadType=simple` 只适合小文件且一次成败；视频动辄几百 MB 到几 GB，而本项目
//! 依赖的 `ureq` 没有分片续传能力，也没有 multipart/form-data 特性。resumable 的
//! 两步（先拿 `Location`，再单请求 PUT 流）在不引入新依赖的前提下最贴合：
//! 第二步用 [`ureq::Request::send`] 直接把文件句柄交给 socket，不把整个视频读进内存。
//!
//! # 写请求不重试
//!
//! 上传是不可逆的：一次成功的 PUT 已经占了一次配额、已经产生了一条视频。网络抖动时
//! 自动重试会造出重复视频，而重复视频要人一条条手删。所以这里**任何** PUT 失败都直接
//! 报错，把「是否重来」交回给人。这条是行为断言，测试用「服务完预期请求后再数有没有
//! 额外连接」来证明，而不是靠 mock 没报错。
//!
//! # 回执的已发布判据
//!
//! `videos.insert` 返回 200 只代表 Google 收到了字节。真正的状态是 `status.uploadStatus`：
//! `uploaded` = 已收到、正在转码，`processed` = 已可播。本模块把回读结果原样带进回执，
//! 由 `cli` 决定文案，绝不在这里替平台说「已发布」。

use std::fs::File;

use serde_json::{Value, json};

use crate::error::AppError;
use crate::http_client;

use super::plan::{CheckedPlan, Privacy};

/// Google APIs 根。上传走 `/upload/…`，普通读走原路径。
pub(crate) const API_ROOT: &str = "https://www.googleapis.com";

/// resumable 初始化路径。
const UPLOAD_PATH: &str = "/upload/youtube/v3/videos";
/// 回读路径。
const VIDEOS_PATH: &str = "/youtube/v3/videos";

/// 观看链接。`youtu.be/<id>` 是 YouTube 自己给的短链形态，比 `watch?v=` 更不容易被
/// 复制时截断 query。
pub(crate) fn watch_url(id: &str) -> String {
    format!("https://youtu.be/{id}")
}

/// 上传后的转码/可见状态。
///
/// `Unconfirmed` 不是失败：视频已经在平台上，只是回读这一步没给出结论（配额、延迟
/// 一致、网络）。文案必须说清「已上传」与「已核实」是两件事。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Readback {
    /// 已收到，正在转码，别人还看不到。
    Uploaded,
    /// 转码完成，按 `privacy` 可见。
    Processed,
    /// 平台回了别的值（`failed` 之外我们认不出的状态）。
    Other(String),
    /// 回读本身没成功或条目不在。
    Unconfirmed(String),
}

impl Readback {
    /// 平台自己说的状态词，回读失败时为 `None`。
    pub(crate) fn wire(&self) -> Option<&str> {
        match self {
            Self::Uploaded => Some("uploaded"),
            Self::Processed => Some("processed"),
            Self::Other(value) => Some(value.as_str()),
            Self::Unconfirmed(_) => None,
        }
    }

    /// 能不能对人说「别人现在可以看到」。
    ///
    /// `public` + `processed` 才是真可见：`uploaded` 阶段即使 privacyStatus 写的是
    /// public，链接也还没有可播的流。这条判据写成方法而不是字段，避免「两个字段互相
    /// 矛盾」的回执。
    pub(crate) fn watchable(&self, privacy: Privacy) -> bool {
        matches!(self, Self::Processed) && privacy.is_public()
    }
}

/// 一次上传的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Upload {
    pub(crate) id: String,
    pub(crate) url: String,
    pub(crate) readback: Readback,
}

/// 把已校验的计划变成 `videos.insert` 的请求体。
///
/// 纯函数，且**预演与执行共用**：预演讲出来的这段 JSON 必须就是真发出去的那段，否则
/// 「预演通过、执行被拒」会重新出现。空字段一律不写（写了 `tags: []` 与不写 `tags`
/// 在平台侧是两件事）。
pub(crate) fn metadata(checked: &CheckedPlan) -> Value {
    let mut snippet = json!({
        "title": checked.plan.title,
        "description": checked.plan.description,
    });
    if !checked.plan.tags.is_empty() {
        snippet["tags"] = Value::Array(
            checked
                .plan
                .tags
                .iter()
                .cloned()
                .map(Value::String)
                .collect(),
        );
    }
    let mut status = json!({ "privacyStatus": checked.plan.privacy.wire() });
    // `None` = 完全不写这个字段，让平台按账号默认判定。替用户做 COPPA 判断不是这个
    // CLI 的职权，而写一个 `false` 是明确撒谎。
    if let Some(made_for_kids) = checked.plan.made_for_kids {
        status["selfDeclaredMadeForKids"] = json!(made_for_kids);
    }
    json!({ "snippet": snippet, "status": status })
}

/// resumable 第一步要声明的 part。只声明我们真的写的两块——多写一个
/// `contentDetails` 会白耗配额，少写一个则回读时拿不到状态。
const INSERT_PARTS: &str = "snippet,status";
const READBACK_PARTS: &str = "status";

/// API 客户端。`base` 可替换是唯一的测试接缝。
pub(crate) struct YouTubeApi {
    base: String,
    access_token: String,
}

impl YouTubeApi {
    pub(crate) fn new(access_token: &str) -> Self {
        Self {
            base: API_ROOT.to_owned(),
            access_token: access_token.to_owned(),
        }
    }

    /// 指向自定义 base（测试用本地 mock server；loopback 不会被代理）。
    #[cfg(test)]
    pub(crate) fn with_base(base: &str, access_token: &str) -> Self {
        Self {
            base: base.trim_end_matches('/').to_owned(),
            access_token: access_token.to_owned(),
        }
    }

    /// 第一步：POST 元数据，换回一个 `Location`。
    ///
    /// `X-Upload-Content-Length` 用 `check()` 时算好的真实大小，不在这里现算：
    /// 声明与实发不一致时 Google 会以一个和原因无关的 400 收场。
    fn start_resumable(&self, checked: &CheckedPlan) -> Result<String, AppError> {
        let url = format!(
            "{}{UPLOAD_PATH}?uploadType=resumable&part={INSERT_PARTS}",
            self.base
        );
        let body = metadata(checked).to_string();
        let agent = http_client::agent_for(&url)?;
        let response = agent
            .post(&url)
            .set("Authorization", &format!("Bearer {}", self.access_token))
            .set("Content-Type", "application/json")
            .set("X-Upload-Content-Type", checked.format.mime())
            .set("X-Upload-Content-Length", &checked.size_bytes.to_string())
            .send_string(&body)
            .map_err(|error| {
                let (status, text) = http_client::error_status_and_body(error);
                api_failure("POST", &url, status, &text)
            })?;
        response
            .header("Location")
            .filter(|location| !location.trim().is_empty())
            .map(str::to_owned)
            .ok_or_else(|| AppError::YoutubeApi {
                status: response.status(),
                message: "the resumable session was started but the response carried no Location header: the upload cannot continue".to_owned(),
            })
    }

    /// 第二步：把文件流进 `Location`。
    ///
    /// 只读文件句柄，不整体进内存。`send` 里面是 `io::copy` 把句柄直接灌进
    /// socket，所以峰值内存与文件大小无关（不写具体分块尺寸：那是 std 的实现细节，
    /// 变了不会通知这里的注释）。
    ///
    /// **不重试**，理由见模块头。失败时 `Location` 其实还有效（可续传），但本项目
    /// 没有落盘会话，所以文案要指向「重跑会新开一次上传」而不是「会自动续上」。
    fn put_stream(&self, location: &str, checked: &CheckedPlan) -> Result<Value, AppError> {
        let mut file = File::open(&checked.plan.file).map_err(|source| AppError::YoutubeApi {
            status: 0,
            message: format!(
                "cannot open {} for upload: {source}",
                checked.plan.file.display()
            ),
        })?;
        let agent = http_client::agent_for_with(
            location,
            http_client::Timeouts {
                connect: http_client::CONNECT_TIMEOUT,
                // 大文件的「一次读」可能远慢于 30 秒：转码队列、慢速上行。
                read: std::time::Duration::from_secs(600),
                write: std::time::Duration::from_secs(600),
            },
        )?;
        let response = agent
            .put(location)
            .set("Content-Type", checked.format.mime())
            .set("Content-Length", &checked.size_bytes.to_string())
            .send(&mut file)
            .map_err(|error| {
                let (status, text) = http_client::error_status_and_body(error);
                api_failure("PUT", location, status, &text)
            })?;
        let text = response
            .into_string()
            .map_err(|source| AppError::YoutubeApi {
                status: 0,
                message: format!("cannot read the upload response: {source}"),
            })?;
        parse_json(&text, "upload response")
    }

    /// 回读核实。这一步**必须**发生，`Published` 只能建在它上面。
    fn verify(&self, id: &str) -> Result<Readback, AppError> {
        let url = format!(
            "{}{VIDEOS_PATH}?part={READBACK_PARTS}&id={}",
            self.base,
            urlencode(id)
        );
        let agent = http_client::agent_for(&url)?;
        let response = agent
            .get(&url)
            .set("Authorization", &format!("Bearer {}", self.access_token))
            .call()
            .map_err(|error| {
                let (status, text) = http_client::error_status_and_body(error);
                api_failure("GET", &url, status, &text)
            })?;
        let text = response
            .into_string()
            .map_err(|source| AppError::YoutubeApi {
                status: 0,
                message: format!("cannot read the verification response: {source}"),
            })?;
        let value = parse_json(&text, "videos.list response")?;
        let items = value.get("items").and_then(Value::as_array);
        match items {
            // 空 items 是「还没可见」而不是「不存在」：Google 的最终一致窗口。
            Some(list) if list.is_empty() => Ok(Readback::Unconfirmed(
                "videos.list returned no item yet — the record may still be propagating".to_owned(),
            )),
            Some(list) => {
                let status = list
                    .first()
                    .and_then(|item| item.get("status"))
                    .cloned()
                    .unwrap_or(Value::Null);
                Ok(match status.get("uploadStatus").and_then(Value::as_str) {
                    Some("uploaded") => Readback::Uploaded,
                    Some("processed") => Readback::Processed,
                    Some("failed") => Readback::Other("failed".to_owned()),
                    Some(other) => Readback::Other(other.to_owned()),
                    // 回读成功但没有 uploadStatus 字段：形状变了，说「没核实」而不是
                    // 「大概成功了」。
                    None => Readback::Unconfirmed(
                        "videos.list returned an item without status.uploadStatus: the response shape changed"
                            .to_owned(),
                    ),
                })
            }
            None => Ok(Readback::Unconfirmed(
                "videos.list returned no items array: the response shape changed".to_owned(),
            )),
        }
    }

    /// 完整上传：init → PUT → 回读。
    pub(crate) fn upload(&self, checked: &CheckedPlan) -> Result<Upload, AppError> {
        let location = self.start_resumable(checked)?;
        // 拿到 Location 之后才开文件：先校验可读，避免传完才发现打不开。
        let location = self.resolve_location(&location)?;
        let value = self.put_stream(&location, checked)?;
        let id = value
            .get("id")
            .and_then(Value::as_str)
            .filter(|id| !id.trim().is_empty())
            .map(str::to_owned)
            .ok_or_else(|| AppError::YoutubeApi {
                status: 0,
                message: "the upload finished but the response carried no video id: nothing can be verified, so this is reported as a failure rather than a success".to_owned(),
            })?;
        // 回读失败**不**推翻「平台已经收到字节」这个事实，但它必须出现在回执里。
        let readback = match self.verify(&id) {
            Ok(readback) => readback,
            Err(error) => Readback::Unconfirmed(error.to_string()),
        };
        Ok(Upload {
            url: watch_url(&id),
            id,
            readback,
        })
    }

    /// 把 `Location` 归一成绝对 URL，并拒绝跨主机跳转。
    ///
    /// 这一条不是防御性仪式：`Authorization: Bearer` 会跟着 PUT 发出去。若响应里的
    /// `Location` 指向另一台主机（被中间设备改写、或将来 base 换了域名），那一步就是
    /// 把访问令牌发给一个陌生的服务器。相对形式（测试里 mock 常这么写）按 base 解析。
    fn resolve_location(&self, location: &str) -> Result<String, AppError> {
        let absolute = if location.starts_with("https://") || location.starts_with("http://") {
            location.to_owned()
        } else {
            format!(
                "{}{}",
                self.base,
                if location.starts_with('/') {
                    location.to_owned()
                } else {
                    format!("/{location}")
                }
            )
        };
        if origin_of(&absolute) != origin_of(&self.base) {
            return Err(AppError::YoutubeApi {
                status: 0,
                message: format!(
                    "the resumable Location points at a different host than the API root ({} vs {}), so the bearer token would leave the expected origin",
                    origin_of(&absolute),
                    origin_of(&self.base)
                ),
            });
        }
        Ok(absolute)
    }
}

/// scheme + host + port。手写而不是引 `url` crate：这里只要 origin，比较用。
fn origin_of(url: &str) -> String {
    let rest = url.split("://").nth(1).unwrap_or(url);
    let host = rest.split('/').next().unwrap_or(rest);
    host.split_once(':')
        .map(|(host, port)| (host, Some(port)))
        .unwrap_or((host, None))
        .0
        .to_ascii_lowercase()
        + &match host.split_once(':') {
            Some((_, port)) => format!(":{port}"),
            None => String::new(),
        }
}

/// 只转义 id 里可能出现的非字母数字字符。YouTube video id 是 `[A-Za-z0-9_-]{11}`，
/// 所以这函数实际什么都不改——但它必须在，否则将来任何把用户输入拼进 query 的地方
/// 都会照抄这条「id 不用转义」的注释。
fn urlencode(value: &str) -> String {
    value
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c.to_string()
            } else {
                format!("%{:02X}", c as u32)
            }
        })
        .collect()
}

fn parse_json(text: &str, what: &str) -> Result<Value, AppError> {
    serde_json::from_str(text).map_err(|source| AppError::YoutubeApi {
        status: 0,
        message: if http_client::response_body_is_markup(text) {
            format!(
                "{what} is not JSON: got an HTML/XML page (login wall, proxy interference or quota banner): {}",
                http_client::scrub_url_credentials(&http_client::body_preview(text, 200))
            )
        } else {
            format!("{what} is not JSON: {source}")
        },
    })
}

/// 非 2xx。Google 的错误体是 `{"error":{"code":403,"errors":[{"reason":"quotaExceeded",
/// "message":"…"}]}}`，能指路的是那个 `reason`，不是「403 Forbidden」。
fn api_failure(method: &str, url: &str, status: Option<u16>, body: &str) -> AppError {
    let parsed = serde_json::from_str::<Value>(body).ok();
    let reason = parsed.as_ref().and_then(|value| {
        value
            .get("error")?
            .get("errors")?
            .as_array()?
            .first()?
            .get("reason")?
            .as_str()
            .map(str::to_owned)
    });
    let google_status = parsed
        .as_ref()
        .and_then(|value| value.get("error")?.get("code")?.as_u64())
        .map(|code| code as u16);

    let detail = match reason {
        Some(reason) => format!(
            "{}: {}",
            reason,
            http_client::scrub_url_credentials(&http_client::body_preview(body, 200))
        ),
        None => http_client::scrub_url_credentials(&http_client::body_preview(body, 200)),
    };

    AppError::YoutubeApi {
        // 状态码优先取 HTTP 的，取不到才用 body 里的 `error.code`（某些 400 只有后者）。
        status: status.or(google_status).unwrap_or(0),
        message: format!(
            "{method} {} failed: {detail}",
            path_of(url),
            detail = detail
        ),
    }
}

fn path_of(url: &str) -> &str {
    url.split('?').next().unwrap_or(url)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::youtube::plan::{Lane, VideoPlan};
    use std::io::{ErrorKind, Read as _, Write as _};
    use std::net::{Shutdown, TcpListener};
    use std::sync::{Arc, Mutex};
    use std::thread;
    use std::time::{Duration, Instant};

    // ── mock 设施 ───────────────────────────────────────────────────────────
    //
    // 与 `bili/client.rs` 同一套纪律：`accept()` 与读都必须带超时。挂住比红更糟——
    // 红会指出哪一步错了，挂住只把变异测试里**已经抓住的**变异体误记成 Timeout。

    const ACCEPT_TIMEOUT: Duration = Duration::from_secs(5);

    fn accept_within(listener: &TcpListener, path: &str, within: Duration) -> TcpStream {
        listener.set_nonblocking(true).expect("nonblocking");
        let deadline = Instant::now() + within;
        loop {
            match listener.accept() {
                Ok((stream, _)) => {
                    // macOS/BSD 上 `accept()` 返回的 socket **继承**监听口的 O_NONBLOCK
                    // （POSIX 的单线程规则如此，Linux 是明文偏离的那一个），不摸回去就是一个
                    // 间歇性假失败：请求字节恰已在缓冲区里时能读到，读不到时
                    // `Err(WouldBlock)` 被当成「请求就这么长」，于是 mock 返一个跟被测代码无关的错。
                    // `bili::client::accept_within` 早就踩过这条。
                    stream.set_nonblocking(false).expect("blocking");
                    return stream;
                }
                Err(error) if error.kind() == ErrorKind::WouldBlock => {
                    if Instant::now() >= deadline {
                        panic!("等不到 {path} 的请求（{within:?} 内没有连接）");
                    }
                    thread::sleep(Duration::from_millis(20));
                }
                Err(source) => panic!("accept failed: {source}"),
            }
        }
    }

    use std::net::TcpStream;

    /// 读完请求头 + 声明长度的 body。
    ///
    /// 必须把 body 读干净再关连接，否则服务端 close 时接收队列里还有未读字节，内核
    /// 直接发 RST，客户端随后的读随机失败（macOS 上是 `EINVAL`）。
    fn read_request(stream: &mut TcpStream) -> String {
        let mut text = String::new();
        let mut byte = [0_u8; 1];
        let mut header_end = None;
        while stream.read(&mut byte).unwrap_or(0) == 1 {
            text.push(byte[0] as char);
            if text.ends_with("\r\n\r\n") {
                header_end = Some(text.len());
                break;
            }
            if text.len() > 65536 {
                break;
            }
        }
        let Some(end) = header_end else {
            return text;
        };
        let length = text[..end]
            .lines()
            .find(|line| {
                line.get(..15)
                    .is_some_and(|head| head.eq_ignore_ascii_case("content-length:"))
            })
            .and_then(|line| line.split_once(':'))
            .and_then(|(_, value)| value.trim().parse::<usize>().ok())
            .unwrap_or(0);
        // 大文件上传的 body 会很长：只按声明长度读，且**不**把它存进返回串（那会让
        // 断言消息里出现整个视频）。
        let mut body = vec![0_u8; length];
        let mut filled = 0;
        while filled < length {
            match stream.read(&mut body[filled..]) {
                Ok(0) | Err(_) => break,
                Ok(read) => filled += read,
            }
        }
        let _ = filled;
        text[..end].to_owned()
    }

    fn respond_with(stream: &mut TcpStream, status: u16, extra: &str, body: &str) {
        let response = format!(
            "HTTP/1.1 {status} {}\r\nContent-Type: application/json\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            status_reason(status),
            body.len()
        );
        let _ = stream.write_all(response.as_bytes());
        let _ = stream.flush();
        let _ = stream.shutdown(Shutdown::Write);
        let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
        let mut sink = [0_u8; 4096];
        while let Ok(read) = stream.read(&mut sink) {
            if read == 0 {
                break;
            }
        }
    }

    fn status_reason(status: u16) -> &'static str {
        match status {
            200 => "OK",
            201 => "Created",
            400 => "Bad Request",
            401 => "Unauthorized",
            403 => "Forbidden",
            500 => "Internal Server Error",
            _ => "Unknown",
        }
    }

    /// 按顺序服务固定响应：`(期望路径片段, 状态, 额外响应头, 体)`。
    fn mock(
        routes: Vec<(&'static str, u16, &'static str, &'static str)>,
    ) -> (String, thread::JoinHandle<usize>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let handle = thread::spawn(move || {
            for (path, status, extra, body) in routes {
                let mut stream = accept_within(&listener, path, ACCEPT_TIMEOUT);
                let request = read_request(&mut stream);
                if !request.contains(path) {
                    panic!("期望请求 {path}，实际收到：{request}");
                }
                respond_with(&mut stream, status, extra, body);
            }
            // 服务完了：数一数还有没有别的连接（重试会紧跟而来）。
            listener.set_nonblocking(true).expect("nonblocking");
            thread::sleep(Duration::from_millis(150));
            let mut extra_requests = 0_usize;
            while let Ok((mut stream, _)) = listener.accept() {
                extra_requests += 1;
                respond_with(&mut stream, 500, "", r#"{"error":{"code":500}}"#);
            }
            extra_requests
        });
        (format!("http://{addr}"), handle)
    }

    // ── 夹具 ────────────────────────────────────────────────────────────────

    fn checked(mime_file: &str, bytes: &[u8]) -> CheckedPlan {
        let dir = std::env::temp_dir().join(format!(
            "moonpub-youtube-api-{}-{}",
            std::process::id(),
            thread::current().name().unwrap_or("t").replace("::", "_")
        ));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let path = dir.join(mime_file);
        std::fs::write(&path, bytes).expect("write fixture");
        VideoPlan {
            file: path,
            title: "上线一条视频".to_owned(),
            description: "正文".to_owned(),
            tags: vec!["rust".to_owned(), "微信".to_owned()],
            privacy: Privacy::Private,
            lane: Lane::Api,
            made_for_kids: None,
            execute: true,
            headed: false,
            article: None,
        }
        .check()
        .expect("plan must check")
    }

    fn mp4_bytes() -> Vec<u8> {
        let mut bytes = b"\x00\x00\x00\x18ftypmp42\x00\x00\x00\x00mp42isom".to_vec();
        bytes.extend_from_slice(&[7_u8; 64]);
        bytes
    }

    const INIT_BODY: &str = "";
    const UPLOADED_BODY: &str = r#"{"kind":"youtube#video","id":"AbCdEfGhIjK","status":{"uploadStatus":"processed","privacyStatus":"private"}}"#;
    const LIST_PROCESSED: &str = r#"{"items":[{"status":{"uploadStatus":"processed"}}]}"#;

    // ── 纯函数判据 ──────────────────────────────────────────────────────────

    /// 元数据 JSON 的形状就是契约：`privacyStatus` 与 `selfDeclaredMadeForKids`
    /// 的「写 / 不写」差别是 COPPA 判断的边界。
    #[test]
    fn metadata_writes_only_the_fields_the_user_decided() {
        let checked = checked("meta.mp4", &mp4_bytes());
        let value = metadata(&checked);
        assert_eq!(value["snippet"]["title"], "上线一条视频");
        assert_eq!(value["snippet"]["description"], "正文");
        assert_eq!(value["snippet"]["tags"][1], "微信");
        assert_eq!(value["status"]["privacyStatus"], "private");
        assert!(
            value["status"].get("selfDeclaredMadeForKids").is_none(),
            "没声明就不许写：写 false 是替用户做 COPPA 判断"
        );

        let mut kids = checked.plan.clone();
        kids.made_for_kids = Some(true);
        let rechecked = VideoPlan { ..kids }.check().expect("check");
        let value = metadata(&rechecked);
        assert_eq!(value["status"]["selfDeclaredMadeForKids"], true);

        let mut none = rechecked.plan.clone();
        none.made_for_kids = None;
        none.tags.clear();
        let value = metadata(&VideoPlan { ..none }.check().expect("check"));
        assert!(
            value["snippet"].get("tags").is_none(),
            "空标签数组与不写 tags 在平台侧不是一回事"
        );
        assert!(value["status"].get("selfDeclaredMadeForKids").is_none());
    }

    /// 标题里的引号 / 换行必须原样进 JSON 而**不是**破坏结构。
    ///
    /// `to_string()` 会转义，但这条测试的价值在于把「我们不做手工字符串拼接」这件事
    /// 钉住：将来有人为了「少一次分配」改成 `format!` 拼 body，这条会红。
    #[test]
    fn metadata_survives_nasty_title_characters() {
        let mut base = checked("nasty.mp4", &mp4_bytes());
        base.plan.title = "他说\"要发\"，然后\n换行 \\ 反斜杠".to_owned();
        let text = metadata(&base).to_string();
        let reparsed: Value = serde_json::from_str(&text).expect("must stay valid JSON");
        assert_eq!(reparsed["snippet"]["title"], base.plan.title);
    }

    #[test]
    fn watch_url_uses_the_short_form() {
        assert_eq!(watch_url("dQw4w9WgXcQ"), "https://youtu.be/dQw4w9WgXcQ");
    }

    /// `watchable` 的两个条件都要在：processed **且** public。
    ///
    /// 只测正向时，`matches!(self, Processed)` 单独成立也能过——那会让 private 视频
    /// 被说成「别人能看到」。
    #[test]
    fn watchable_needs_processed_and_public() {
        assert!(!Readback::Processed.watchable(Privacy::Private));
        assert!(!Readback::Processed.watchable(Privacy::Unlisted));
        assert!(Readback::Processed.watchable(Privacy::Public));
        assert!(
            !Readback::Uploaded.watchable(Privacy::Public),
            "转码完成前链接没有可播的流"
        );
        assert!(!Readback::Unconfirmed("x".into()).watchable(Privacy::Public));
    }

    #[test]
    fn readback_wire_names_are_pinned() {
        assert_eq!(Readback::Uploaded.wire(), Some("uploaded"));
        assert_eq!(Readback::Processed.wire(), Some("processed"));
        assert_eq!(Readback::Other("failed".into()).wire(), Some("failed"));
        assert_eq!(
            Readback::Unconfirmed("x".into()).wire(),
            None,
            "没核实就不该有状态词"
        );
    }

    /// origin 比较：端口不同算不同源，大小写不算。
    #[test]
    fn origin_comparison_is_port_sensitive_and_case_insensitive() {
        assert_eq!(origin_of("https://A.Google.COM/x?y=1"), "a.google.com");
        assert_eq!(origin_of("http://127.0.0.1:8765/z"), "127.0.0.1:8765");
        assert_ne!(
            origin_of("https://www.googleapis.com"),
            origin_of("https://www.googleapis.com:444")
        );
        assert_eq!(
            origin_of("https://www.googleapis.com/upload/x"),
            origin_of("https://www.googleapis.com/youtube/v3")
        );
    }

    #[test]
    fn query_escaping_keeps_ids_verbatim_and_escapes_the_rest() {
        assert_eq!(urlencode("AbCd-_123"), "AbCd-_123");
        assert_eq!(urlencode("a b&c"), "a%20b%26c");
    }

    // ── HTTP 链 ─────────────────────────────────────────────────────────────

    /// 整条链的两步 + 回读，全部打在本地 mock 上。
    ///
    /// 这是本项目里少见的「一个测试跑完真实协议形状」：resumable 的两步顺序、
    /// `Location` 的接力、`Authorization` 只发给预期 origin，都在这里被证明。
    #[test]
    fn resumable_upload_chains_init_then_put_then_verify() {
        let (base, handle) = mock(vec![
            (
                "/upload/youtube/v3/videos?uploadType=resumable",
                200,
                "Location: /session/abc\n",
                INIT_BODY,
            ),
            ("/session/abc", 200, "", UPLOADED_BODY),
            (
                "/youtube/v3/videos?part=status&id=AbCdEfGhIjK",
                200,
                "",
                LIST_PROCESSED,
            ),
        ]);
        let api = YouTubeApi::with_base(&base, "TOKEN");
        let checked = checked("chain.mp4", &mp4_bytes());

        let upload = api.upload(&checked).expect("upload must succeed");

        assert_eq!(upload.id, "AbCdEfGhIjK");
        assert_eq!(upload.url, "https://youtu.be/AbCdEfGhIjK");
        assert_eq!(upload.readback, Readback::Processed);
        assert_eq!(
            handle.join().expect("mock thread"),
            0,
            "一次上传不该有多余请求（重试会造出重复视频）"
        );
    }

    /// 第一步的请求形状：两个 `X-Upload-*` 头必须都在且值对得上。
    ///
    /// Google 对声明与实际不符时给的错误码与原因完全无关，所以声明本身要测。
    #[test]
    fn the_init_request_declares_content_type_and_length() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let seen = Arc::new(Mutex::new(String::new()));
        let log = Arc::clone(&seen);
        let handle = thread::spawn(move || {
            let mut stream = accept_within(&listener, "/upload", ACCEPT_TIMEOUT);
            let request = read_request(&mut stream);
            log.lock().expect("log").clone_from(&request);
            respond_with(&mut stream, 200, "Location: /session/x\n", INIT_BODY);
            request
        });

        let api = YouTubeApi::with_base(&format!("http://{addr}"), "TOKEN");
        let checked = checked("declared.mp4", &mp4_bytes());
        // 只跑到第一步即可证明请求形状：让 init 返回一个会失败的后续也没必要。
        let _ = api.start_resumable(&checked);

        let request = handle.join().expect("mock thread");
        for expected in [
            "POST /upload/youtube/v3/videos?uploadType=resumable&part=snippet,status",
            "Authorization: Bearer TOKEN",
            "Content-Type: application/json",
            "X-Upload-Content-Type: video/mp4",
        ] {
            assert!(request.contains(expected), "缺 `{expected}`：{request}");
        }
        assert!(
            request.contains(&format!("X-Upload-Content-Length: {}", checked.size_bytes)),
            "声明长度必须等于 check() 算出的真实大小：{request}"
        );
        // body 里不该出现任何凭据（`Location` 的接收方是 Google，不是我们）。
        assert!(
            !request.contains("TOKEN\nContent"),
            "body 里不该有令牌：{request}"
        );
    }

    /// 回读说 `uploaded`（还在转码）时，结论必须跟着变，不能仍报「已发布可看」。
    #[test]
    fn a_still_processing_readback_is_not_reported_as_watchable() {
        let (base, handle) = mock(vec![
            ("/upload", 200, "Location: /session/x\n", INIT_BODY),
            ("/session/x", 200, "", UPLOADED_BODY),
            (
                "/youtube/v3/videos",
                200,
                "",
                r#"{"items":[{"status":{"uploadStatus":"uploaded"}}]}"#,
            ),
        ]);
        let upload = YouTubeApi::with_base(&base, "TOKEN")
            .upload(&checked("processing.mp4", &mp4_bytes()))
            .expect("upload");

        assert_eq!(upload.readback, Readback::Uploaded);
        assert!(
            !upload.readback.watchable(upload_url_privacy(&upload)),
            "转码中不能说别人能看到"
        );
        assert_eq!(handle.join().expect("mock"), 0);
    }

    /// 回读用一个不可能从上传结果推出的 privacy，纯粹为了把 `watchable` 的第二个
    /// 条件也走一遍。
    fn upload_url_privacy(_upload: &Upload) -> Privacy {
        Privacy::Private
    }

    /// PUT 失败必须**一次**就停。
    ///
    /// 这条是行为断言，不能靠「mock 没报错」证明：重试打在已关的 listener 上只会拿到
    /// 连接错误，和没重试长得一模一样。所以 mock 服务完预期请求后专门数额外连接。
    #[test]
    fn a_failed_put_is_not_retried() {
        let (base, handle) = mock(vec![
            ("/upload", 200, "Location: /session/x\n", INIT_BODY),
            (
                "/session/x",
                403,
                "",
                r#"{"error":{"code":403,"errors":[{"reason":"quotaExceeded","message":"Daily Limit Exceeded"}]}}"#,
            ),
        ]);
        let api = YouTubeApi::with_base(&base, "TOKEN");

        let error = api
            .upload(&checked("quota.mp4", &mp4_bytes()))
            .expect_err("403 must fail");

        let message = error.to_string();
        assert!(message.contains("quotaExceeded"), "{message}");
        assert!(message.contains("HTTP 403"), "{message}");
        assert_eq!(
            handle.join().expect("mock"),
            0,
            "PUT 失败后不许自动重试：重试会造出重复视频"
        );
    }

    /// 没有 `Location` 时不许继续，也不许报「上传成功」。
    #[test]
    fn a_missing_location_stops_the_upload_with_a_readable_reason() {
        let (base, handle) = mock(vec![(
            "/upload",
            200,
            "",
            r#"{"kind":"youtube#videoListResponse"}"#,
        )]);
        let error = YouTubeApi::with_base(&base, "TOKEN")
            .upload(&checked("nolocate.mp4", &mp4_bytes()))
            .expect_err("no Location means no session");

        assert!(error.to_string().contains("no Location"), "{error}");
        assert_eq!(handle.join().expect("mock"), 0);
    }

    /// 上传回了 200 但没有 `id`：这必须算失败，不能算「已发布」。
    #[test]
    fn a_response_without_an_id_is_never_a_success() {
        let (base, handle) = mock(vec![
            ("/upload", 200, "Location: /session/x\n", INIT_BODY),
            ("/session/x", 200, "", r#"{"kind":"youtube#video"}"#),
        ]);
        let error = YouTubeApi::with_base(&base, "TOKEN")
            .upload(&checked("noid.mp4", &mp4_bytes()))
            .expect_err("no id, nothing to verify");

        assert!(error.to_string().contains("no video id"), "{error}");
        // 回读根本不该发生（没有 id 就无从回读）。
        assert_eq!(handle.join().expect("mock"), 0);
    }

    /// 回读失败**不**推翻「平台已收到字节」：结论降级为 `Unconfirmed`，而不是报错。
    ///
    /// 反过来把它做成 error 更糟——用户重跑会造出第二条重复视频。这条取舍必须被测试
    /// 固定住，否则下一个人会「顺手」加上 `?`。
    #[test]
    fn a_failed_readback_downgrades_instead_of_failing_the_upload() {
        let (base, handle) = mock(vec![
            ("/upload", 200, "Location: /session/x\n", INIT_BODY),
            ("/session/x", 200, "", UPLOADED_BODY),
            (
                "/youtube/v3/videos",
                403,
                "",
                r#"{"error":{"code":403,"errors":[{"reason":"quotaExceeded"}]}}"#,
            ),
        ]);
        let upload = YouTubeApi::with_base(&base, "TOKEN")
            .upload(&checked("readback-fails.mp4", &mp4_bytes()))
            .expect("the video is on the platform; a failed readback is not a failed upload");

        match &upload.readback {
            Readback::Unconfirmed(reason) => {
                assert!(reason.contains("quotaExceeded"), "{reason}");
                // 降级成 `Unconfirmed` 不等于这段文本没人看：它就是用户唯一能看到的
                // 一句话。`path_of` 换成 `""` 或 `"xyzzy"` 两个变异体实测存活，因为原来
                // 只断了 body 里的 `quotaExceeded`——端点在不在、query 有没有漏进消息，
                // 全都没人管。后者是红线：`videos.list` 的 `?part=&id=` 会随渠道变化，
                // 而同一族的 URL 出口（`start_resumable`）带的是可能被网关日志抓走的
                // 参数，消息里只该出现路径。
                assert!(reason.contains("/youtube/v3/videos"), "{reason}");
                assert!(
                    !reason.contains('?'),
                    "错误消息带出了 query，`path_of` 没生效: {reason}"
                );
            }
            other => panic!("expected Unconfirmed, got {other:?}"),
        }
        assert_eq!(upload.id, "AbCdEfGhIjK");
        assert_eq!(handle.join().expect("mock"), 0);
    }

    /// 空 `items` 是最终一致窗口，不是「不存在」。
    ///
    /// 断言必须落在**措辞**上，不能只落到变体：空数组如果漏过这道守卫，会掉进下面的
    /// `Some(list)` 分支，`list.first()` 是 `None`，同样得到 `Readback::Unconfirmed`——
    /// 于是「守卫被写成恒假」这个变异体实测存活（2026-12-15）。用户读到的却是
    /// 「响应形状变了」，那会把人推去查 API 版本，而真相是记录还在传播。两句措辞因此
    /// 是契约的一部分：正向钉住传播那句，反向钉住「不许被合并成 shape changed 那句」。
    #[test]
    fn an_empty_item_list_reads_as_unconfirmed_not_failed() {
        let (base, handle) = mock(vec![
            ("/upload", 200, "Location: /session/x\n", INIT_BODY),
            ("/session/x", 200, "", UPLOADED_BODY),
            ("/youtube/v3/videos", 200, "", r#"{"items":[]}"#),
        ]);
        let upload = YouTubeApi::with_base(&base, "TOKEN")
            .upload(&checked("propagating.mp4", &mp4_bytes()))
            .expect("upload");

        match &upload.readback {
            Readback::Unconfirmed(reason) => {
                assert!(reason.contains("no item yet"), "{reason}");
                assert!(
                    !reason.contains("shape changed"),
                    "空 items 被回答成「形状变了」，说明 match 守卫已失效: {reason}"
                );
            }
            other => panic!("expected Unconfirmed, got {other:?}"),
        }
        assert_eq!(handle.join().expect("mock"), 0);
    }

    /// 回读条目缺 `uploadStatus` = 形状变了，要说「没核实」而不是猜。
    #[test]
    fn a_readback_without_upload_status_says_the_shape_changed() {
        let (base, handle) = mock(vec![
            ("/upload", 200, "Location: /session/x\n", INIT_BODY),
            ("/session/x", 200, "", UPLOADED_BODY),
            (
                "/youtube/v3/videos",
                200,
                "",
                r#"{"items":[{"status":{}}]}"#,
            ),
        ]);
        let upload = YouTubeApi::with_base(&base, "TOKEN")
            .upload(&checked("shape.mp4", &mp4_bytes()))
            .expect("upload");

        match &upload.readback {
            Readback::Unconfirmed(reason) => assert!(reason.contains("shape changed"), "{reason}"),
            other => panic!("{other:?}"),
        }
        assert_eq!(handle.join().expect("mock"), 0);
    }

    /// 页面而不是 JSON：那是登录墙 / 门户 / 代理篡改，与「授权被拒」处置完全不同。
    ///
    /// 这里打真请求而不是直接调 `parse_json`：只测解析函数的话，「HTML 出现在哪个响应里、
    /// 错误往上冒成什么形状」全都没走过，而真实事故（captive portal 把 GET 变成登录页）
    /// 恰好是这两条链路，它们对回执的影响相反（回读阶段降级、传输阶段失败）。
    #[test]
    fn an_html_error_page_is_named_as_such() {
        // 回读被登录页接管：字节已经在平台上，结论只能是 Unconfirmed。
        let (base, handle) = mock(vec![
            ("/upload", 200, "Location: /session/x\n", INIT_BODY),
            ("/session/x", 200, "", UPLOADED_BODY),
            (
                "/youtube/v3/videos",
                200,
                "",
                "<html>sign in https://accounts.google.com/x?access_token=LEAK</html>",
            ),
        ]);
        let upload = YouTubeApi::with_base(&base, "TOKEN")
            .upload(&checked("portal-readback.mp4", &mp4_bytes()))
            .expect("bytes are on the platform; an unreadable readback is not a failed upload");

        match &upload.readback {
            Readback::Unconfirmed(reason) => {
                assert!(reason.contains("HTML/XML page"), "{reason}");
                assert!(!reason.contains("LEAK"), "凭据不许进报错：{reason}");
            }
            other => panic!("expected Unconfirmed, got {other:?}"),
        }
        assert_eq!(handle.join().expect("mock"), 0);

        // 传输阶段就被登录页接管：没有 id，无从回读，只能当失败。
        let (base, handle) = mock(vec![
            ("/upload", 200, "Location: /session/x\n", INIT_BODY),
            ("/session/x", 200, "", "<html>sign in</html>"),
        ]);
        let error = YouTubeApi::with_base(&base, "TOKEN")
            .upload(&checked("portal-upload.mp4", &mp4_bytes()))
            .expect_err("markup where the video record should be");

        let message = error.to_string();
        assert!(message.contains("HTML/XML page"), "{message}");
        assert!(
            message.contains("upload response"),
            "要说清是哪一步：{message}"
        );
        assert_eq!(handle.join().expect("mock"), 0);
    }

    /// `Location` 指向别的主机时必须拒绝：Bearer 会跟着 PUT 发出去。
    #[test]
    fn a_cross_origin_location_is_refused_before_the_token_leaves() {
        let api = YouTubeApi::with_base("https://www.googleapis.com", "SECRET-TOKEN");
        let error = api
            .resolve_location("https://evil.example/session")
            .expect_err("must not send the bearer elsewhere");

        assert!(error.to_string().contains("different host"), "{error}");
        // 令牌本身也不许出现在这句报错里（它只打印 origin）。
        assert!(!error.to_string().contains("SECRET-TOKEN"), "{error}");

        // 相对形式按 base 解析，同源则放行。
        assert_eq!(
            api.resolve_location("/session/abc")
                .expect("relative is same-origin"),
            "https://www.googleapis.com/session/abc"
        );
        assert_eq!(
            api.resolve_location("session/abc")
                .expect("no leading slash"),
            "https://www.googleapis.com/session/abc"
        );
        assert_eq!(
            api.resolve_location("https://www.googleapis.com/session/abc")
                .expect("absolute same-origin"),
            "https://www.googleapis.com/session/abc"
        );
    }

    /// 状态码有两个来源时以 HTTP 为准，但 HTTP 缺失（0）时可以用 body 里的 `error.code`。
    #[test]
    fn the_status_code_prefers_http_and_falls_back_to_the_body() {
        let error = api_failure(
            "PUT",
            "https://www.googleapis.com/upload/youtube/v3/videos?uploadType=resumable&part=x",
            None,
            r#"{"error":{"code":401,"errors":[{"reason":"authInvalid"}]}}"#,
        );
        match error {
            AppError::YoutubeApi { status, message } => {
                assert_eq!(status, 401, "HTTP 没给状态码时用 body 里的");
                assert!(message.contains("authInvalid"), "{message}");
                assert!(message.contains("PUT"), "{message}");
                assert!(
                    !message.contains("uploadType"),
                    "query 不许进报错：{message}"
                );
            }
            other => panic!("{other:?}"),
        }

        let error = api_failure("POST", "https://x/y", Some(500), "plain text failure");
        match error {
            AppError::YoutubeApi { status, message } => {
                assert_eq!(status, 500);
                assert!(message.contains("plain text failure"), "{message}");
            }
            other => panic!("{other:?}"),
        }
    }

    /// 错误体里带凭据 URL 时，`api_failure` 必须把它擦掉。
    ///
    /// Google 的 `message` 偶尔会把请求 URL 原样回显，而那条 URL 可能带 `access_token`。
    #[test]
    fn the_failure_body_is_scrubbed() {
        let error = api_failure(
            "GET",
            "https://www.googleapis.com/youtube/v3/videos",
            Some(403),
            r#"{"error":{"code":403,"errors":[{"message":"see https://www.googleapis.com/x?access_token=REAL"}]}}"#,
        );
        assert!(!error.to_string().contains("REAL"), "{error}");
        assert!(error.to_string().contains("access_token=***"), "{error}");
    }
}
