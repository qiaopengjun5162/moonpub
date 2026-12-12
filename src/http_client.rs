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
    match proxy_url_for(url) {
        Some(proxy_url) => {
            debug_proxy(url, Some(&proxy_url));
            let proxy = ureq::Proxy::new(&proxy_url).map_err(|e| AppError::PushFailed {
                message: format!("configure_proxy: {e}"),
                ip_hint: None,
            })?;
            Ok(builder.proxy(proxy))
        }
        None => {
            debug_proxy(url, None);
            Ok(builder)
        }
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
        other => (None, other.to_string()),
    }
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

fn debug_proxy(url: &str, proxy_url: Option<&str>) {
    if std::env::var("MOONPUB_DEBUG_PROXY").ok().as_deref() != Some("1") {
        return;
    }
    let proxy = proxy_url.unwrap_or("<none>");
    eprintln!(
        "moonpub debug proxy: url={} proxy={proxy}",
        redact_url_query(url)
    );
}

fn redact_url_query(url: &str) -> &str {
    url.split('?').next().unwrap_or(url)
}

#[cfg(test)]
mod tests {
    use super::{
        CONNECT_TIMEOUT, DEFAULT_TIMEOUTS, IO_TIMEOUT, Timeouts, agent_for_with, proxy_url_for,
        redact_url_query,
    };
    use std::io::Read;
    use std::net::TcpListener;
    use std::time::{Duration, Instant};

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
    /// 没有读超时的 agent 会一直挂在这里，所以这条测试同时钉住两件事——
    /// 超时必须真的被设进 agent，且必须在等待上限附近触发。
    #[test]
    fn a_stalled_server_trips_the_read_timeout() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");

        // 读光请求但永不回包；客户端超时断开后 read 返回 0，线程自然结束。
        let handle = std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut sink = [0u8; 1024];
                loop {
                    match stream.read(&mut sink) {
                        Ok(0) | Err(_) => break,
                        Ok(_) => continue,
                    }
                }
            }
        });

        let timeouts = Timeouts {
            connect: Duration::from_secs(5),
            read: Duration::from_millis(200),
            write: Duration::from_millis(200),
        };
        let url = format!("http://{addr}/cgi-bin/nothing");
        let started = Instant::now();
        let err = agent_for_with(&url, timeouts)
            .expect("agent")
            .get(&url)
            .call()
            .expect_err("stalled server must not hang forever");
        let elapsed = started.elapsed();

        assert!(
            matches!(err, ureq::Error::Transport(_)),
            "expected a transport timeout, got {err:?}"
        );
        assert!(
            elapsed < Duration::from_secs(3),
            "read timeout did not fire: waited {elapsed:?}"
        );

        handle.join().expect("server thread");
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
}
