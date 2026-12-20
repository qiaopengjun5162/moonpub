//! 出站 HTTP 的唯一构造点：超时策略与代理策略。
//!
//! 收口之前，五个调用点各自拼 agent：微信 API 走 `agent_for_url`（有代理、
//! 没超时），控制台 cookie 通道 `AgentBuilder::new().build()`（既没代理也没
//! 超时），封面下载与 AI 调用用全局 agent（同样没有读超时）。ureq 2.x 的默认
//! 值是 `timeout_read` / `timeout_write` 为 `None`——**读会无限等**，只有建连
//! 有 30 秒上限。也就是说服务端一旦「收下请求却不回包」，`moonpub push` 会
//! 一直挂着：用户看到的是没有进度、没有报错的界面，`Ctrl-C` 之后草稿还停在
//! 半成品状态。
//!
//! 这里把两件事各收成一份：
//!
//! 1. **超时**：读/写各 [`IO_TIMEOUT`]，建连 [`CONNECT_TIMEOUT`]；
//! 2. **代理**：`proxy_url_for` 按 scheme 选环境变量，loopback 永不代理。
//!
//! 调用点只拿 [`agent_for`]，不再各自拼 builder；`tests/http_policy.rs` 扫
//! 源码守住这条（`src/` 里除本文件外不许出现 `ureq::`）。

use std::io::Read;
use std::time::Duration;

use crate::error::AppError;

/// 建连上限。ureq 默认也是 30 秒，写在这里是为了让整套策略一眼看全。
pub(crate) const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);

/// 单次 socket 读/写的等待上限。
///
/// 用「每次读写」而不是「整个请求」：一张 1 MB 的图在慢速上行下总时长可以
/// 超过一分钟，但任何**一次**读都不该卡住 30 秒。
pub(crate) const IO_TIMEOUT: Duration = Duration::from_secs(30);

/// 一组超时策略。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Timeouts {
    pub(crate) connect: Duration,
    pub(crate) read: Duration,
    pub(crate) write: Duration,
}

/// 常规出站请求（微信 API、控制台、图片下载）用的策略。
pub(crate) const DEFAULT_TIMEOUTS: Timeouts = Timeouts {
    connect: CONNECT_TIMEOUT,
    read: IO_TIMEOUT,
    write: IO_TIMEOUT,
};

/// 建一个带全套超时的 builder，不掺任何路由决策。
fn timed_builder(timeouts: Timeouts) -> ureq::AgentBuilder {
    ureq::AgentBuilder::new()
        .timeout_connect(timeouts.connect)
        .timeout_read(timeouts.read)
        .timeout_write(timeouts.write)
}

/// 建一个带全套策略的 builder，`url` 只用来决定要不要走代理。
///
/// 代理串写错时**硬失败**：静默退回直连会让配了 IP 白名单的账号换一个出口，
/// 表现成「明明刚登录过却鉴权失败」，比报错难查得多。
pub(crate) fn builder(url: &str, timeouts: Timeouts) -> Result<ureq::AgentBuilder, AppError> {
    let builder = timed_builder(timeouts);
    let proxy_url = proxy_url_for(url);
    // 判据在 `debug_proxy_line`（纯函数、有测试）；这里只负责把它打印出来。
    if let Some(line) = debug_proxy_line(url, proxy_url.as_deref()) {
        eprintln!("{line}");
    }
    match proxy_url {
        Some(proxy_url) => {
            let proxy = ureq::Proxy::new(&proxy_url).map_err(|e| AppError::PushFailed {
                message: format!("configure_proxy: {}", error_text(&e)),
                ip_hint: None,
            })?;
            Ok(builder.proxy(proxy))
        }
        None => Ok(builder),
    }
}

/// 常规出站请求的 agent。
pub(crate) fn agent_for(url: &str) -> Result<ureq::Agent, AppError> {
    agent_for_with(url, DEFAULT_TIMEOUTS)
}

/// 需要自定义超时的 agent（AI 生成可能要等两分钟，不能套 30 秒读超时）。
pub(crate) fn agent_for_with(url: &str, timeouts: Timeouts) -> Result<ureq::Agent, AppError> {
    Ok(builder(url, timeouts)?.build())
}

/// 一次普通 GET 抓取的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchResult {
    /// 响应状态码（非 2xx 走 `Err`，只有 2xx 才会到这里）。
    pub status: u16,
    /// 响应体（最多 [`MAX_FETCH_BODY_BYTES`] 字节）。
    pub body: Vec<u8>,
    /// 实际保留的字节数（截断时等于上限）。
    pub downloaded_bytes: u64,
    /// 响应体超过上限、被截断。
    pub truncated: bool,
}

/// `src/bin/` 巡检工具读响应体的上限：一个排行榜首页不该把内存吃穿。
pub const MAX_FETCH_BODY_BYTES: u64 = 8 * 1024 * 1024;

/// 带自定义 UA / Accept-Language 的 GET，走本文件统一的超时与代理策略。
///
/// 供 `src/bin/` 的离线巡检工具用，不公开 `ureq` 类型；非 2xx 与传输失败都压成
/// 脱敏后的 `Err(String)`，调用方不需要再认识任何第三方错误形状。
pub fn fetch_with_ua(
    url: &str,
    user_agent: &str,
    accept_language: Option<&str>,
    timeout: Duration,
) -> Result<FetchResult, String> {
    let timeouts = Timeouts {
        connect: timeout,
        read: timeout,
        write: timeout,
    };
    let agent = agent_for_with(url, timeouts).map_err(|error| error.to_string())?;
    let mut request = agent.get(url).set("User-Agent", user_agent);
    if let Some(language) = accept_language {
        request = request.set("Accept-Language", language);
    }
    let response = request.call().map_err(|error| {
        let (status, body) = error_status_and_body(error);
        match status {
            Some(code) => format!("HTTP {code}: {}", body_preview(&body, 120)),
            None => body,
        }
    })?;
    let status = response.status();
    let (body, truncated) = read_body_capped(response.into_reader(), MAX_FETCH_BODY_BYTES)
        .map_err(|error| error.to_string())?;
    let downloaded_bytes = body.len() as u64;
    Ok(FetchResult {
        status,
        body,
        downloaded_bytes,
        truncated,
    })
}

/// 最多读 `limit` 字节；多读 1 字节用来判定「后面还有」，不把整个响应读进内存。
fn read_body_capped(reader: impl Read, limit: u64) -> Result<(Vec<u8>, bool), std::io::Error> {
    let mut raw = Vec::new();
    reader.take(limit.saturating_add(1)).read_to_end(&mut raw)?;
    let truncated = raw.len() as u64 > limit;
    if truncated {
        raw.truncate(limit as usize);
    }
    Ok((raw, truncated))
}

/// 把一次调用错误拆成「HTTP 状态码 + 响应体」。
///
/// 只有本文件认识 `ureq` 的错误形状；调用点要的是**错误体里的业务码**——
/// B 站上传链路的限流（`code: 601`）只出现在体里，只看状态码就只能报一句
/// 「400 Bad Request」，操作者无从判断该等一等还是该改参数。
pub(crate) fn error_status_and_body(error: ureq::Error) -> (Option<u16>, String) {
    match error {
        ureq::Error::Status(code, response) => {
            let body = response.into_string().unwrap_or_default();
            (Some(code), body)
        }
        // 传输层失败没有响应体，body 位放的是**不含 URL** 的错误文本（见
        // `error_text`）：调用点会把它原样拼进报错，而 ureq 的 `Display` 带 query。
        other => (None, error_text(&other)),
    }
}

/// ureq 错误的安全文本：**只有种类、消息与底层原因，不含 URL**。
///
/// ureq 2.x 的 `Display` 会把 URL 写进错误串——`Error::Status` 写
/// `response.get_url()`，`Transport` 在 `self.url` 存在时先写 URL，而
/// `src/request.rs` 会给每一个连接错误挂上 URL（`e.url(url)`）。微信 token URL
/// 明文带 `appid` 与 `secret`，其余端点带 `access_token`，B 站投稿 URL 带 `csrf`；
/// 所以「把 `e.to_string()` 拼进报错」等于把凭据写进 stderr 和 `--json` 输出。
///
/// 调用点自己已经标了操作名（`create_draft` / `GET <path>`），丢掉 URL 不损失
/// 可诊断性；需要 URL 时用调用点自己那份脱敏过的（`bili::client::redact`）。
pub(crate) fn error_text(error: &ureq::Error) -> String {
    match error {
        ureq::Error::Status(code, _) => format!("HTTP status {code}"),
        ureq::Error::Transport(transport) => {
            let mut out = transport.kind().to_string();
            if let Some(message) = transport.message() {
                out.push_str(": ");
                out.push_str(message);
            }
            if let Some(source) = std::error::Error::source(transport) {
                out.push_str(": ");
                out.push_str(&source.to_string());
            }
            scrub_url_credentials(&out)
        }
    }
}

/// 敏感 query / fragment 键名，比较前会去掉 `-` / `_`、空白并转小写。
///
/// 前 15 个来自 Agent-Reach（MIT）`agent_reach/utils/text.py` 的
/// `_URL_QUERY_SECRET_RE`；`csrf` 与 `auth` 是 moonpub 自己的凭据——B 站投稿 URL 带
/// `csrf=<bili_jct>`、upos 带 `auth`，`src/bili/client.rs` 的 `redact` 注释早就点名过
/// 它们，通用清单里没有就得自己补。
///
/// `refreshtoken` / `clientsecret` 同理，是加 YouTube OAuth 通道时补的：清单里原本只有
/// `accesstoken`（短效、5 分钟自愈），而 Google 那条长期有效的刷新令牌与客户端密钥的键名
/// 归一化后是 `refreshtoken` / `clientsecret`——**匹配是整键相等，不是子串**，所以
/// `secret` 覆盖不到 `client_secret`。这两值泄露的后果与 `access_token` 不是一个量级。
///
/// `idtoken` / `code` / `authorization` / `pwd` / `sid` 与三个 `xamz*` 对齐
/// craft-anything（MIT OR Apache-2.0）`crates/analysis/src/web_har.rs::CREDENTIAL_PARAMS`
/// 里 moonpub 原本缺的键：OIDC 的 `id_token`、OAuth 授权码 `code`（YouTube OAuth 回调
/// 第一行就带它）、`Authorization` 风格的 query 参数、旧式 `pwd` / `sid`，以及 S3 / GCS
/// 预签名 URL 的 `X-Amz-Signature` / `X-Amz-Credential` / `X-Amz-Security-Token`。
/// 这些键归一化后都不等于表里已有的 `token` / `signature` / `credential`——整键相等
/// 的判据下，少一个就漏一类。
const SECRET_QUERY_KEYS: &[&str] = &[
    "accesstoken",
    // 长期有效的凭据，与 accesstoken 不是一回事，见上。
    "refreshtoken",
    "clientsecret",
    "authtoken",
    "token",
    // OIDC 的 id_token 与 OAuth 授权码：短效，但都能换到长期会话。
    "idtoken",
    "code",
    "bearer",
    "authorization",
    "apikey",
    "key",
    "password",
    "passwd",
    // 旧式表单里的密码与会话 id。
    "pwd",
    "sid",
    "secret",
    "signature",
    "sig",
    "session",
    "sessionid",
    "cookie",
    "credential",
    // S3 / GCS 预签名 URL 的三件套，见上。
    "xamzsignature",
    "xamzcredential",
    "xamzsecuritytoken",
    // moonpub 自己的凭据，见上。
    "csrf",
    "auth",
];

/// 把任意文本里的 URL 凭据抹掉：userinfo 与敏感 query / fragment 的**值**。
///
/// 借鉴 Agent-Reach（MIT）`utils/text.py::scrub_url_credentials`——它对每一条错误
/// 消息都过一遍，理由是错误消息会被贴进 issue 和日志。moonpub 此前只有两处零散
/// 脱敏：[`redact_url_query`] 只服务 debug-proxy 日志、`bili::client::redact` 只服务
/// bili 自己拼的 URL，而 ureq 的 `Display` 那条通道两边都没覆盖（见 [`error_text`]）。
///
/// 只脱敏**值**，键名与 path 原样保留：报错里「哪个参数」比「参数值」有用得多。
///
/// 键名匹配前先按 form 规则解码一次（`%XX` 大小写均可、`+` 视作空格），再忽略
/// `_` / `-` / 空白并转小写——`?%74oken=…` 与 `?access+token=…` 同样是 `token` /
/// `access_token`。这一步借鉴 craft-anything（MIT OR Apache-2.0）
/// `crates/analysis/src/web_har.rs::decode_query_name`；畸形的 `%` 转义保留字面，
/// 输出仍保留键名原始拼写。
///
/// userinfo 以 authority 段里**最后一个** `@` 为界：`https://a@b@host/p` 抹成
/// `https://***@host/p`，取第一个 `@` 会把 `b@` 当 host 留在输出里。
///
/// 只认 URL 上下文（`?` / `&` / `#` 之后的键值对）：裸写在句子里的 `csrf=xxx` 不动，
/// 因为同一套规则放宽到「任意 `key=value`」就会把 `errcode=40164` 这类诊断文本
/// 抹掉。真实的凭据在 moonpub 里都是 URL 参数，这条边界目前没有已知漏网。
///
/// 不实现 Agent-Reach 的「裸 userinfo」（`user:pass@host`，无 scheme）：moonpub 的
/// 错误文本里只出现自己拼的完整 URL，少一条规则少一分误伤——那条正则会把
/// `mailto:someone@example.com` 这类文本打掉。
pub(crate) fn scrub_url_credentials(text: &str) -> String {
    scrub_secret_query_values(&scrub_url_userinfo(text))
}

/// `scheme://user:pass@host` → `scheme://***@host`。
fn scrub_url_userinfo(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(scheme_end) = rest.find("://") {
        let split = scheme_end + 3;
        out.push_str(&rest[..split]);
        let tail = &rest[split..];
        // authority 段到第一个 `/`、`?`、`#` 或空白为止。
        let authority_end = tail
            .find(|c: char| matches!(c, '/' | '?' | '#') || c.is_whitespace())
            .unwrap_or(tail.len());
        let (authority, remainder) = tail.split_at(authority_end);
        match authority.rsplit_once('@') {
            Some((_, host)) => {
                out.push_str("***@");
                out.push_str(host);
            }
            None => out.push_str(authority),
        }
        rest = remainder;
    }
    out.push_str(rest);
    out
}

/// `?access_token=…` / `&secret=…` / `#token=…` 的值换成 `***`。
///
/// 只认 `?` / `&` / `#` 之后的键值对：普通文本里的 `errcode=40164` 前面是空格，
/// 不能被当成 URL 参数抹掉。
fn scrub_secret_query_values(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(pos) = rest.find(['?', '&', '#']) {
        // 用 split_at 推进，而不是 `&rest[pos + 1..]`：推进长度不再依赖一个算术
        // 表达式——写成 `pos` / `pos - 1` 时 tail 就不比 rest 短，循环永不退出并
        // 持续吃内存（实测 `+` 换成 `*` / `-` 会让 9 条 scrub 测试挂到 SIGTERM）。
        // `?` / `&` / `#` 都是单字节 ASCII，所以 `split_at(1)` 安全。
        let (head, from_sep) = rest.split_at(pos);
        let (sep, tail) = from_sep.split_at(1);
        out.push_str(head);
        out.push_str(sep);
        let key_end = tail.find(['=', '&', '#']).unwrap_or(tail.len());
        let key = &tail[..key_end];
        let after_key = &tail[key_end..];
        if !after_key.starts_with('=') || !is_secret_query_key(key) {
            // tail 严格短于 rest，循环必然推进。
            rest = tail;
            continue;
        }
        out.push_str(key);
        out.push_str("=***");
        let value = &after_key[1..];
        let value_end = value
            .find(|c: char| matches!(c, '&' | '#' | '"' | '\'' | '<' | '>') || c.is_whitespace())
            .unwrap_or(value.len());
        rest = &value[value_end..];
    }
    out.push_str(rest);
    out
}

fn is_secret_query_key(key: &str) -> bool {
    let decoded = decode_query_key(key);
    let mut normalized = String::with_capacity(decoded.len());
    for ch in decoded.chars() {
        if ch != '_' && ch != '-' && !ch.is_ascii_whitespace() {
            normalized.push(ch.to_ascii_lowercase());
        }
    }
    SECRET_QUERY_KEYS.contains(&normalized.as_str())
}

/// 按 form 规则解码 query 键名一次，只用于匹配；输出仍保留键名原拼写。
///
/// 借鉴 craft-anything `web_har.rs::decode_query_name`：`%XX`（大小写 hex 均可）
/// 解码成一个字节，`+` 视作空格；畸形的 `%` 转义（后面不足两位 hex）原样保留。
/// 只用标准库字节扫描——键名是 UTF-8，多字节序列里不会出现 ASCII `%` / `+`，
/// 其余字节原样交给 `from_utf8_lossy`。
fn decode_query_key(key: &str) -> String {
    let bytes = key.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && bytes[i + 1].is_ascii_hexdigit()
            && bytes[i + 2].is_ascii_hexdigit()
        {
            let hi = hex_nibble(bytes[i + 1]);
            let lo = hex_nibble(bytes[i + 2]);
            decoded.push((hi << 4) | lo);
            i += 3;
        } else if bytes[i] == b'+' {
            decoded.push(b' ');
            i += 1;
        } else {
            decoded.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

fn hex_nibble(b: u8) -> u8 {
    match b {
        b'0'..=b'9' => b - b'0',
        b'a'..=b'f' => b - b'a' + 10,
        _ => b - b'A' + 10,
    }
}

/// 一个本该是 JSON 的响应体，开头是不是一段标记（HTML / XML 页面）。
///
/// JSON 的第一个非空白字符只能是 `{`、`[`、`"`、数字或 `t`/`f`/`n`——**不可能是
/// `<`**。所以「JSON 解析失败 + 开头是 `<`」就足以判定服务端回的是页面而不是
/// 数据：登录墙、限流页、WAF 挑战页都是这个形态。只判形态，不猜成因——是登录
/// 态过期还是被限流，得由操作者看着预览自己判断。
///
/// 借鉴 OpenCLI（Apache-2.0）`src/errors.ts` 的 `LoginWallError`：它存在的理由
/// 写在注释里——naive `JSON.parse` 对 HTML 体只会给出 cryptic 的
/// `SyntaxError: Unexpected token '<'`，调用方无从判断该重新登录还是等一等。
pub(crate) fn response_body_is_markup(body: &str) -> bool {
    body.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
        .starts_with('<')
}

/// 报错里带一小段响应体，让操作者能自己判断是登录墙还是限流页。
///
/// 折叠空白再截断：HTML 页面开头常常是一串换行和缩进，原样拼进一行报错里什么
/// 都看不出来。按**字符**（不是字节）截断，避免切在 UTF-8 序列中间；超长补
/// `…`，与 `bili::client::clip` 同一套口径。
pub(crate) fn body_preview(body: &str, max_chars: usize) -> String {
    let head = body.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    let collapsed = head.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out: String = collapsed.chars().take(max_chars).collect();
    if collapsed.chars().count() > max_chars {
        out.push('…');
    }
    out
}

/// 恒定直连的 agent，只补超时、不碰路由。
///
/// 控制台 cookie 通道模拟的是「本机浏览器」，它此前一直是 `AgentBuilder::new()`
/// 直连。本轮只修「没有读超时」这个缺陷，不改出口：把一条正在工作的发布路径
/// 换成走代理，收益只是一致性，代价是「代理环境变量还在、代理进程已经退出」
/// 这种很常见的状态下会从可用变成连不上。要改出口得单独评估回退语义。
pub(crate) fn agent_direct(timeouts: Timeouts) -> ureq::Agent {
    timed_builder(timeouts).build()
}

/// True for `localhost`, `127.0.0.0/8` and `[::1]`.
///
/// Loopback traffic must never be sent through `HTTPS_PROXY`: developers (and
/// CI) run with a proxy exported in the environment, and routing a local mock
/// server through it turns a local request into a 502.
pub(crate) fn is_loopback_url(url: &str) -> bool {
    let Some((_scheme, rest)) = url.split_once("://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    let host = authority.rsplit('@').next().unwrap_or(authority);
    let host = match host.strip_prefix('[') {
        Some(inner) => inner.split(']').next().unwrap_or(inner),
        None => host.split(':').next().unwrap_or(host),
    };
    host.eq_ignore_ascii_case("localhost") || host == "::1" || host.starts_with("127.")
}

pub(crate) fn proxy_url_for(url: &str) -> Option<String> {
    if is_loopback_url(url) {
        return None;
    }

    let candidates = if url.starts_with("https://") {
        ["HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy"]
    } else {
        ["HTTP_PROXY", "http_proxy", "ALL_PROXY", "all_proxy"]
    };

    candidates
        .into_iter()
        .filter_map(|key| std::env::var(key).ok())
        .map(|value| value.trim().to_string())
        .find(|value| !value.is_empty())
}

/// `MOONPUB_DEBUG_PROXY=1` 时那一行日志的内容；没开就 `None`。
///
/// 判据抽成纯函数是因为 `eprintln!` 在单测里抓不住——没有这个接缝的话，「顺手把
/// 日志关掉」或把 `!=` 写成 `==` 都没有任何测试会红，而这一行是操作者排查「请求
/// 到底走没走代理」的唯一线索。URL 必须脱敏：微信 token URL 明文带 `appid` 与
/// `secret`，其余端点带 `access_token`。
fn debug_proxy_line(url: &str, proxy_url: Option<&str>) -> Option<String> {
    if std::env::var("MOONPUB_DEBUG_PROXY").ok().as_deref() != Some("1") {
        return None;
    }
    let proxy = proxy_url.unwrap_or("<none>");
    Some(format!(
        "moonpub debug proxy: url={} proxy={proxy}",
        redact_url_query(url)
    ))
}

fn redact_url_query(url: &str) -> &str {
    url.split('?').next().unwrap_or(url)
}

#[cfg(test)]
mod tests {
    use super::{
        CONNECT_TIMEOUT, DEFAULT_TIMEOUTS, IO_TIMEOUT, MAX_FETCH_BODY_BYTES, Timeouts,
        agent_direct, agent_for_with, body_preview, debug_proxy_line, error_status_and_body,
        error_text, fetch_with_ua, proxy_url_for, read_body_capped, redact_url_query,
        response_body_is_markup, scrub_url_credentials,
    };
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::time::{Duration, Instant};

    /// 子线程里那一次请求的结局。主线程只拿结论、不拿 `ureq::Error`——结论自己就
    /// 能判类型，跨线程传一个第三方错误类型只会多一层 `Send` 约束。
    enum Outcome {
        /// 拿到了响应——被测的 server 永不回包，出现这个就是夹具坏了。
        Responded,
        /// 传输层失败：读超时就在这一类里。
        Transport(String),
        /// 别的错误（HTTP 状态码等）。
        Other(String),
    }

    // 代理环境变量是进程全局的：多个测试并行 set/remove 会互相踩踏，
    // 导致「单跑绿、全量红」的 flaky。这里用一把锁把所有相关测试串行化，
    // 并用 RAII 守卫在测试结束（含 panic）时恢复原值，不污染操作者的环境。
    const PROXY_ENV_KEYS: &[&str] = &[
        "HTTPS_PROXY",
        "https_proxy",
        "HTTP_PROXY",
        "http_proxy",
        "ALL_PROXY",
        "all_proxy",
        // `debug_proxy_line` 的开关同样在进程环境里，必须一起串行化 + 恢复。
        "MOONPUB_DEBUG_PROXY",
    ];
    static PROXY_ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    struct ProxyEnvGuard {
        saved: Vec<(&'static str, Option<std::ffi::OsString>)>,
        _lock: std::sync::MutexGuard<'static, ()>,
    }

    impl ProxyEnvGuard {
        fn set(values: &[(&'static str, &str)]) -> Self {
            let lock = PROXY_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            let saved: Vec<_> = PROXY_ENV_KEYS
                .iter()
                .map(|&key| (key, std::env::var_os(key)))
                .collect();
            unsafe {
                for &key in PROXY_ENV_KEYS {
                    std::env::remove_var(key);
                }
                for &(key, value) in values {
                    std::env::set_var(key, value);
                }
            }
            Self { saved, _lock: lock }
        }
    }

    impl Drop for ProxyEnvGuard {
        fn drop(&mut self) {
            unsafe {
                for (key, value) in &self.saved {
                    match value {
                        Some(v) => std::env::set_var(key, v),
                        None => std::env::remove_var(key),
                    }
                }
            }
        }
    }

    /// 「连上了却不回包」是最难自查的形态：连接能建、握手能成，然后就静默。
    /// 没有读超时的 agent 会一直挂在这里，所以这条断言同时钉住两件事——超时必须
    /// 真的被设进 agent，且必须在等待上限附近触发。
    ///
    /// 夹具纪律：请求跑在子线程里，主线程只等一个有上限的结果。读超时被去掉之后
    /// `call()` 永不返回，测试必须**红**（「读超时没置位」），而不是挂住整个进程——
    /// 挂住会被变异测试记成 Timeout，而 Timeout 分不清「真缺口」和「测试自己写坏了」。
    ///
    /// `build` 决定用哪个 agent：`agent_for_with` 带路由决策、`agent_direct` 恒定
    /// 直连，两条路都得带超时。
    fn assert_stalled_server_trips(build: impl Fn(&str) -> ureq::Agent + Send + 'static) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");

        // 读光请求但永不回包；客户端超时断开后 read 返回 0 或 Err，线程自然结束。
        // 服务端自己也设读超时：客户端若永不超时，server 线程不能跟着一起挂到
        // 天荒地老——该挂住的是断言，不是进程。
        let handle = std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                stream.set_read_timeout(Some(Duration::from_secs(5))).ok();
                let mut sink = [0u8; 1024];
                loop {
                    match stream.read(&mut sink) {
                        Ok(0) | Err(_) => break,
                        Ok(_) => continue,
                    }
                }
            }
        });

        let request_url = format!("http://{addr}/cgi-bin/nothing");
        let started = Instant::now();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let outcome = match build(&request_url).get(&request_url).call() {
                Ok(_) => Outcome::Responded,
                Err(error @ ureq::Error::Transport(_)) => Outcome::Transport(error_text(&error)),
                Err(error) => Outcome::Other(format!("{error:?}")),
            };
            // 接收端已经 panic 时 send 失败是正常的，不能再 panic 一次。
            let _ = tx.send(outcome);
        });
        let received = rx.recv_timeout(Duration::from_secs(3));
        let elapsed = started.elapsed();

        match received {
            Err(_) => panic!("read timeout did not fire: 3s 内既没有响应也没有错误"),
            Ok(Outcome::Responded) => panic!("stalled server must not return a response"),
            Ok(Outcome::Other(detail)) => panic!("expected a transport timeout, got {detail}"),
            Ok(Outcome::Transport(detail)) => {
                assert!(!detail.is_empty(), "传输层错误要留下种类与原因");
            }
        }
        assert!(
            elapsed < Duration::from_secs(3),
            "read timeout did not fire: waited {elapsed:?}"
        );

        // 正常路径下客户端已经断开，server 线程会自己结束；给一个上限等它，超时就
        // 放弃（线程随进程退出被带走），绝不让 join 把测试挂住。
        let deadline = Instant::now() + Duration::from_secs(2);
        while !handle.is_finished() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        if handle.is_finished() {
            handle.join().expect("server thread");
        }
    }

    /// 读超时压到 200ms：真超时必须在这附近触发，等 3 秒还不出结果就是没置位。
    fn short_timeouts() -> Timeouts {
        Timeouts {
            connect: Duration::from_secs(5),
            read: Duration::from_millis(200),
            write: Duration::from_millis(200),
        }
    }

    #[test]
    fn a_stalled_server_trips_the_read_timeout() {
        assert_stalled_server_trips(|url| agent_for_with(url, short_timeouts()).expect("agent"));
    }

    /// `agent_direct` 是控制台 cookie 通道的恒定直连 agent，它同样必须带超时——注释
    /// 里那句「本轮只修没有读超时这个缺陷」就是它存在的理由。没有测试钉住的话，
    /// 一句 `Agent::new()` 就能把修复悄悄撤掉，而控制台通道会退回「挂到 Ctrl-C」。
    #[test]
    fn agent_direct_also_trips_the_read_timeout() {
        assert_stalled_server_trips(|_url| agent_direct(short_timeouts()));
    }

    /// `agent_direct` 模拟的是「本机浏览器」，必须恒定直连：代理环境变量还在、代理
    /// 进程已经退出这种很常见的状态下，走代理会从可用变成连不上。
    #[test]
    fn agent_direct_ignores_the_proxy_environment() {
        let _env = ProxyEnvGuard::set(&[
            ("HTTP_PROXY", "http://127.0.0.1:1"),
            ("HTTPS_PROXY", "http://127.0.0.1:1"),
        ]);
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let handle = std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut sink = [0u8; 1024];
                let _ = stream.read(&mut sink);
                let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok");
            }
        });

        let url = format!("http://{addr}/cgi-bin/ping");
        let timeouts = Timeouts {
            connect: Duration::from_secs(5),
            read: Duration::from_secs(2),
            write: Duration::from_secs(2),
        };
        let response = agent_direct(timeouts)
            .get(&url)
            .call()
            .expect("agent_direct 必须直连成功：走代理就会连到已关闭的 127.0.0.1:1");
        assert_eq!(response.status(), 200);
        handle.join().expect("server thread");
    }

    /// 调用点要的是「HTTP 状态码 + 响应体」：B 站上传链路的限流（`code: 601`）只
    /// 出现在体里，只看状态码就只能报一句「400 Bad Request」，操作者无从判断该
    /// 等一等还是该改参数。传输层失败没有响应体，body 位放的是脱敏后的错误文本。
    #[test]
    fn error_status_and_body_keeps_the_status_and_the_body() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let handle = std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut sink = [0u8; 1024];
                let _ = stream.read(&mut sink);
                let body = r#"{"code":601,"msg":"rate limited"}"#;
                let response = format!(
                    "HTTP/1.1 400 Bad Request\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(response.as_bytes());
            }
        });
        let url = format!("http://{addr}/x/vu/web/add");
        let error = agent_for_with(&url, short_timeouts())
            .expect("agent")
            .get(&url)
            .call()
            .expect_err("400 必须报错");
        let (status, body) = error_status_and_body(error);
        assert_eq!(status, Some(400));
        assert!(body.contains("601"), "业务码只能在体里：{body}");
        handle.join().expect("server thread");

        // 传输层分支：没有状态码，body 位是脱敏后的错误文本。
        let closed = "http://127.0.0.1:1/cgi-bin/token?appid=wx123&secret=APPSECRET";
        let error = agent_for_with(closed, short_timeouts())
            .expect("agent")
            .get(closed)
            .call()
            .expect_err("closed port must fail");
        let (status, body) = error_status_and_body(error);
        assert_eq!(status, None, "传输层失败没有状态码");
        assert!(!body.contains("APPSECRET"), "{body}");
        assert!(!body.is_empty(), "错误种类与原因要留下来");
    }

    /// 日志只在开关精确等于 `1` 时出现，且 URL 必须脱敏——`access_token` 这类 query
    /// 值不能进 stderr。
    #[test]
    fn debug_proxy_line_only_fires_when_asked_and_never_leaks_the_query() {
        let _env = ProxyEnvGuard::set(&[("MOONPUB_DEBUG_PROXY", "1")]);
        let url = "https://api.weixin.qq.com/cgi-bin/token?access_token=SECRET";

        let line = debug_proxy_line(url, Some("http://127.0.0.1:7890")).expect("开关已开");
        assert_eq!(
            line,
            "moonpub debug proxy: url=https://api.weixin.qq.com/cgi-bin/token proxy=http://127.0.0.1:7890"
        );
        assert!(!line.contains("SECRET"), "{line}");

        let none = debug_proxy_line(url, None).expect("开关已开");
        assert_eq!(
            none,
            "moonpub debug proxy: url=https://api.weixin.qq.com/cgi-bin/token proxy=<none>"
        );
    }

    /// 开关写成 `0` 不算开：`!=` 换成 `==` 之后这条会反过来打印。
    #[test]
    fn debug_proxy_line_stays_quiet_unless_the_switch_is_exactly_one() {
        let _env = ProxyEnvGuard::set(&[("MOONPUB_DEBUG_PROXY", "0")]);
        assert_eq!(debug_proxy_line("https://h/p", None), None);
    }

    /// 生产策略必须是有界的。`None`（ureq 的默认）在编译期看不出来，
    /// 但一条断言就能拦住「顺手把超时去掉」。
    #[test]
    fn production_timeouts_are_bounded() {
        let upper = Duration::from_secs(60);
        assert_eq!(DEFAULT_TIMEOUTS.connect, CONNECT_TIMEOUT);
        assert_eq!(DEFAULT_TIMEOUTS.read, IO_TIMEOUT);
        assert_eq!(DEFAULT_TIMEOUTS.write, IO_TIMEOUT);
        for (label, value) in [
            ("connect", DEFAULT_TIMEOUTS.connect),
            ("read", DEFAULT_TIMEOUTS.read),
            ("write", DEFAULT_TIMEOUTS.write),
        ] {
            assert!(
                value > Duration::ZERO && value <= upper,
                "{label} timeout out of range: {value:?}"
            );
        }
    }

    #[test]
    fn read_body_capped_marks_truncation_and_keeps_the_limit() {
        let (body, truncated) = read_body_capped(&b"abcdef"[..], 4).expect("read");
        assert_eq!(body, b"abcd");
        assert!(truncated);
        let (body, truncated) = read_body_capped(&b"abcdef"[..], 6).expect("read");
        assert_eq!(body, b"abcdef");
        assert!(!truncated);
    }

    /// `fetch_with_ua` 必须把自定义 UA / Accept-Language 真正发给对方，并把状态码、
    /// 体与字节数原样交回——`site-stats` 的整张表都建立在这三个字段上。
    #[test]
    fn fetch_with_ua_returns_status_body_and_sends_the_headers() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let handle = std::thread::spawn(move || {
            let Ok((mut stream, _)) = listener.accept() else {
                return Vec::new();
            };
            let mut request = Vec::new();
            let mut buf = [0u8; 512];
            while !String::from_utf8_lossy(&request).contains("\r\n\r\n") {
                match stream.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => request.extend_from_slice(&buf[..n]),
                }
            }
            let body = "hello-card";
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes());
            request
        });
        let url = format!("http://{addr}/site");
        let result = fetch_with_ua(
            &url,
            "MoonPubTest/1.0",
            Some("zh-CN"),
            Duration::from_secs(5),
        )
        .expect("fetch");
        assert_eq!(result.status, 200);
        assert_eq!(result.body, b"hello-card");
        assert_eq!(result.downloaded_bytes, 10);
        assert!(!result.truncated);
        assert!(result.downloaded_bytes <= MAX_FETCH_BODY_BYTES);
        let request = String::from_utf8_lossy(&handle.join().expect("server")).to_ascii_lowercase();
        assert!(request.contains("user-agent: moonpubtest/1.0"), "{request}");
        assert!(request.contains("accept-language: zh-cn"), "{request}");
    }

    /// 非 2xx 与传输失败都压成 `Err(String)`，且错误里不许出现 URL 上的凭据。
    #[test]
    fn fetch_with_ua_reports_errors_without_leaking_credentials() {
        let closed = "http://127.0.0.1:1/site?token=APPSECRET";
        let error = fetch_with_ua(closed, "MoonPubTest/1.0", None, Duration::from_secs(2))
            .expect_err("closed port must fail");
        assert!(!error.contains("APPSECRET"), "{error}");
        assert!(!error.is_empty(), "错误原因要留下来");

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let handle = std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut sink = [0u8; 512];
                let _ = stream.read(&mut sink);
                let body = "not found";
                let response = format!(
                    "HTTP/1.1 404 Not Found\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(response.as_bytes());
            }
        });
        let url = format!("http://{addr}/missing");
        let error = fetch_with_ua(&url, "MoonPubTest/1.0", None, Duration::from_secs(5))
            .expect_err("404 must be an error");
        assert!(error.contains("404"), "{error}");
        handle.join().expect("server thread");
    }

    #[test]
    fn loopback_is_never_proxied() {
        let _env = ProxyEnvGuard::set(&[
            ("HTTPS_PROXY", "http://127.0.0.1:7890"),
            ("HTTP_PROXY", "http://127.0.0.1:7890"),
        ]);

        assert_eq!(proxy_url_for("http://127.0.0.1:9/cgi-bin/x"), None);
        assert_eq!(proxy_url_for("http://localhost:9/x"), None);
        assert_eq!(proxy_url_for("http://[::1]:9/x"), None);
    }

    #[test]
    fn proxy_url_prefers_https_proxy_for_https_requests() {
        let _env = ProxyEnvGuard::set(&[
            ("HTTPS_PROXY", "http://127.0.0.1:7890"),
            ("HTTP_PROXY", "http://127.0.0.1:8888"),
        ]);

        let proxy = proxy_url_for("https://api.weixin.qq.com").unwrap();

        assert_eq!(proxy, "http://127.0.0.1:7890");
    }

    #[test]
    fn proxy_url_falls_back_to_http_proxy_for_http_requests() {
        let _env = ProxyEnvGuard::set(&[("HTTP_PROXY", "http://127.0.0.1:7897")]);

        let proxy = proxy_url_for("http://example.com").unwrap();

        assert_eq!(proxy, "http://127.0.0.1:7897");
    }

    #[test]
    fn redact_url_query_removes_token_from_debug_url() {
        let url = "https://api.weixin.qq.com/cgi-bin/draft/add?access_token=secret";

        assert_eq!(
            redact_url_query(url),
            "https://api.weixin.qq.com/cgi-bin/draft/add"
        );
        assert_eq!(
            redact_url_query("https://example.com/a"),
            "https://example.com/a"
        );
    }

    /// 判定只看开头：JSON 字符串里合法地包含 `<html` 时不能误判。
    #[test]
    fn markup_detection_only_looks_at_the_first_non_blank_character() {
        assert!(response_body_is_markup("<!DOCTYPE html>\n<html>"));
        assert!(response_body_is_markup(
            "  \n\t<html><body>429</body></html>"
        ));
        assert!(response_body_is_markup("\u{feff}<html>"));
        assert!(response_body_is_markup("<?xml version=\"1.0\"?><error/>"));

        assert!(!response_body_is_markup(""));
        assert!(!response_body_is_markup("   "));
        assert!(!response_body_is_markup(r#"{"code":0,"html":"<html>"}"#));
        assert!(!response_body_is_markup(r#"["<html>"]"#));
        assert!(!response_body_is_markup("429 Too Many Requests"));
    }

    /// 预览要能在**一行**里读：HTML 开头那串换行和缩进必须折叠掉。
    #[test]
    fn body_preview_collapses_whitespace_and_truncates_by_characters() {
        assert_eq!(
            body_preview("<!DOCTYPE html>\n\n   <html>\n  <body>429</body>", 200),
            "<!DOCTYPE html> <html> <body>429</body>"
        );
        // 按字符截断：多字节字符被切在中间会变成乱码，字节截断就会这样。
        assert_eq!(body_preview("登录墙页面请重新登录", 4), "登录墙页…");
        assert_eq!(body_preview("abc", 4), "abc");
        // BOM 与空白一样要被裁掉：`is_whitespace() || == '\u{feff}'` 换成 `&&`
        // 之后 BOM 不再被跳过，输出会带着它。
        assert_eq!(body_preview("\u{feff}<html>", 200), "<html>");
        // 恰好等于上限时不加省略号：`>` 换成 `>=` 就会多补一个。
        assert_eq!(body_preview("abcd", 4), "abcd");
        assert_eq!(body_preview("", 200), "");
    }

    /// 微信 token URL 明文带 `appid` 与 `secret`，其余端点带 `access_token`；
    /// B 站投稿 URL 带 `csrf`。这些值一个都不许留在报错里。
    #[test]
    fn scrub_masks_the_credentials_moonpub_actually_sends() {
        assert_eq!(
            scrub_url_credentials(
                "https://api.weixin.qq.com/cgi-bin/token?grant_type=client_credential&appid=wx123&secret=APPSECRET"
            ),
            "https://api.weixin.qq.com/cgi-bin/token?grant_type=client_credential&appid=wx123&secret=***"
        );
        assert_eq!(
            scrub_url_credentials(
                "https://api.weixin.qq.com/cgi-bin/media/uploadimg?access_token=TOKEN&type=image"
            ),
            "https://api.weixin.qq.com/cgi-bin/media/uploadimg?access_token=***&type=image"
        );
        assert_eq!(
            scrub_url_credentials("https://member.bilibili.com/x/vu/web/add/v3?t=1&csrf=BILI_JCT"),
            "https://member.bilibili.com/x/vu/web/add/v3?t=1&csrf=***"
        );
    }

    /// 键名大小写与 `-` / `_` 写法不同也得命中；fragment 里的值同样算。
    #[test]
    fn scrub_normalizes_key_spelling_and_covers_fragments() {
        assert_eq!(
            scrub_url_credentials("https://h/p?Access-Token=a&API_KEY=b&SessionID=c#token=d"),
            "https://h/p?Access-Token=***&API_KEY=***&SessionID=***#token=***"
        );
    }

    /// 键名先按 form 规则解码再匹配：`%74oken` / `ACCESS%5fTOKEN` / `access+token`
    /// 与明文写法同样被抹值；畸形转义与普通参数不动，输出保留键名原拼写。
    #[test]
    fn scrub_decodes_encoded_query_keys_before_matching() {
        assert_eq!(
            scrub_url_credentials(
                "https://example.test/?%74oken=TOP_SECRET&a%70i_key=KEY_SECRET&ACCESS%5fTOKEN=OTHER_SECRET&name=public&broken%7=ok&description=safe"
            ),
            "https://example.test/?%74oken=***&a%70i_key=***&ACCESS%5fTOKEN=***&name=public&broken%7=ok&description=safe"
        );
        assert_eq!(
            scrub_url_credentials(
                "https://h/p?access+token=FORM_SECRET&access%20token=ENC_SECRET&%74ype=image"
            ),
            "https://h/p?access+token=***&access%20token=***&%74ype=image"
        );
    }

    /// 长期有效的凭据必须与短效的一起被抹掉。
    ///
    /// 这条同时钉住「匹配是整键相等，不是子串」：若有人以为 `secret` 能覆盖
    /// `client_secret` 而删掉后者，下面两句会红——一句正钉、一句反钉，缺任何一句
    /// 都可以被「把匹配改成 contains」糊过去。
    #[test]
    fn long_lived_credentials_are_scrubbed_too() {
        assert_eq!(
            scrub_url_credentials(
                "https://oauth2.googleapis.com/token?refresh_token=1//a-b&client_secret=GOCSPX-c"
            ),
            "https://oauth2.googleapis.com/token?refresh_token=***&client_secret=***"
        );
        assert_eq!(
            scrub_url_credentials("https://h/p?refresh=1&secretless=1"),
            "https://h/p?refresh=1&secretless=1"
        );
    }

    /// craft-anything `CREDENTIAL_PARAMS` 里 moonpub 原本缺的一批：OIDC `id_token`、
    /// OAuth 授权码 `code`、`authorization` / `pwd` / `sid`，以及 S3 预签名 URL 上的
    /// 三个 `X-Amz-*`。反例同时钉住**整键相等**：`refcode` / `status_code` / `pwd_hint` /
    /// `sideline` / `author` 都不许被误抹——把匹配放宽成子串或 `contains` 会立刻红。
    #[test]
    fn craft_credential_query_keys_are_scrubbed_without_substring_matching() {
        assert_eq!(
            scrub_url_credentials(
                "https://h/p?id_token=OIDC_SECRET&authorization=Bearer%20AUTH&pwd=PW&sid=SID&code=AUTH_CODE"
            ),
            "https://h/p?id_token=***&authorization=***&pwd=***&sid=***&code=***"
        );
        assert_eq!(
            scrub_url_credentials(
                "https://bucket.s3.example.test/cover.png?X-Amz-Algorithm=AWS4-HMAC-SHA256&X-Amz-Credential=AKID%2F20261216&X-Amz-Security-Token=STS_TOKEN&X-Amz-Signature=DEADBEEF"
            ),
            "https://bucket.s3.example.test/cover.png?X-Amz-Algorithm=AWS4-HMAC-SHA256&X-Amz-Credential=***&X-Amz-Security-Token=***&X-Amz-Signature=***"
        );
        assert_eq!(
            scrub_url_credentials(
                "https://h/p?refcode=ok&status_code=0&pwd_hint=1&sideline=2&author=me"
            ),
            "https://h/p?refcode=ok&status_code=0&pwd_hint=1&sideline=2&author=me"
        );
    }

    /// 值在引号 / 空白 / 尖括号处结束，不能把后面的报错文本一起吃掉。
    #[test]
    fn scrub_stops_the_value_at_the_next_delimiter() {
        assert_eq!(
            scrub_url_credentials("GET https://h/p?token=abc failed: Network Error"),
            "GET https://h/p?token=*** failed: Network Error"
        );
        assert_eq!(
            scrub_url_credentials(r#"<a href="https://h/p?secret=abc">"#),
            r#"<a href="https://h/p?secret=***">"#
        );
    }

    /// 误伤边界：普通文本里的 `key=value` 前面不是 `?` / `&` / `#`，不能动；
    /// 无凭据的 URL 与无 query 的文本原样返回。
    #[test]
    fn scrub_leaves_ordinary_text_and_innocent_query_alone() {
        assert_eq!(
            scrub_url_credentials("create_draft errcode=40164: invalid ip"),
            "create_draft errcode=40164: invalid ip"
        );
        assert_eq!(
            scrub_url_credentials("https://h/p?type=image&offset=0"),
            "https://h/p?type=image&offset=0"
        );
        assert_eq!(scrub_url_credentials(""), "");
        assert_eq!(
            scrub_url_credentials("没有 URL 的纯文本"),
            "没有 URL 的纯文本"
        );
    }

    /// userinfo 只在带 scheme 时处理；`mailto:` 这类不该被打掉。
    #[test]
    fn scrub_masks_url_userinfo_but_not_bare_addresses() {
        assert_eq!(
            scrub_url_credentials("proxy http://alice:hunter2@127.0.0.1:7890 refused"),
            "proxy http://***@127.0.0.1:7890 refused"
        );
        assert_eq!(
            scrub_url_credentials("mailto:someone@example.com"),
            "mailto:someone@example.com"
        );
        // authority 段之后的 `@` 不是 userinfo：path 里的邮箱样地址不能被打掉。
        // （`matches!(c, '/' | '?' | '#') || c.is_whitespace()` 换成 `&&` 之后，
        // authority 段会一路吃到字符串末尾，这个 `@` 就被误判成 userinfo。）
        assert_eq!(
            scrub_url_credentials("GET http://127.0.0.1:7890/path@host refused"),
            "GET http://127.0.0.1:7890/path@host refused"
        );
    }

    /// authority 段以最后一个 `@` 分隔 userinfo 与 host：未转义密码里带 `@` 时，
    /// 取第一个会把自己的后半段密码留在输出里。
    #[test]
    fn scrub_userinfo_uses_the_last_at_sign() {
        assert_eq!(
            scrub_url_credentials("https://a@b@EXAMPLE.test/p"),
            "https://***@EXAMPLE.test/p"
        );
        assert_eq!(
            scrub_url_credentials("https://user:p@ss@host/p?token=x"),
            "https://***@host/p?token=***"
        );
    }

    /// 这条钉住的是**真泄漏**：ureq 会给连接错误挂上 URL（`src/request.rs` 的
    /// `e.url(url)`），所以 `to_string()` 里就有 `secret`；`error_text` 不许有。
    #[test]
    fn error_text_never_carries_the_request_url() {
        let url = "http://127.0.0.1:1/cgi-bin/token?appid=wx123&secret=APPSECRET";
        let error = agent_for_with(url, DEFAULT_TIMEOUTS)
            .expect("agent")
            .get(url)
            .call()
            .expect_err("closed port must fail");

        assert!(
            error.to_string().contains("secret=APPSECRET"),
            "前提不成立：ureq 没把 URL 写进 Display，这条测试就恒绿了：{error}"
        );

        let text = error_text(&error);
        assert!(!text.contains("APPSECRET"), "{text}");
        assert!(!text.contains("secret="), "{text}");
        assert!(!text.contains("127.0.0.1"), "{text}");
        assert!(!text.is_empty(), "错误种类与原因要留下来");
        // 只钉「不含凭据」不够：换成任意一个非空常量（实测 "xyzzy"）测试照样绿。
        // 正向钉住种类与底层原因——它们是操作者判断「该重试还是该改参数」的依据。
        let ureq::Error::Transport(transport) = &error else {
            panic!("前提不成立：关闭端口应该给传输层错误");
        };
        assert!(
            text.contains(&transport.kind().to_string()),
            "错误种类要留下来：{text}"
        );
        if let Some(source) = std::error::Error::source(transport) {
            assert!(
                text.contains(&source.to_string()),
                "底层原因要留下来：{text}"
            );
        }
    }
}
