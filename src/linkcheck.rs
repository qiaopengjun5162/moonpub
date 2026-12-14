//! 文章外链可达性探测。
//!
//! 借鉴 lychee（Apache-2.0，Rust，4.2k stars）的三点设计，**没有搬它的代码，也没有
//! 新增依赖**：
//!
//! 1. HEAD 优先，遇到「方法不被理解」那一族（400 / 405 / 501）回退 GET——很多站点
//!    对 HEAD 直接报 405，只发 HEAD 会把活链接说成死的；
//! 2. 结果分成 `ok / dead(code) / timeout / unreachable / excluded`，而不是塌成一个
//!    布尔。「服务器明确说 404」和「我这边连不上」的处置动作完全不同；
//! 3. 对脚本请求必然拿不到好结果的域名默认排除，不让门禁变噪音机。
//!
//! 为什么不接进默认路径：`preflight` 其余检查全是本地纯函数，用户在离线环境也期待
//! 它给出稳定结论。开探测走 `preflight --links`，且**只出 warn**——`passed` 的算法是
//! 「没有任何 fail」，所以探测结果永不拦发布（与 `copy_risk`、`cover_safe_zone` 同一
//! 判据：误报代价高于漏报，判不判交给作者）。
//!
//! 出站全部走 [`crate::http_client`]：那里的注释说明了裸用 ureq 为什么危险——2.x 的
//! `timeout_read` 默认 `None`，服务端收下请求却不回包时这条探测会永久挂着，而它跑在
//! 一个「检查清单」命令里，用户只会看到屏幕不动。

use std::collections::HashSet;
use std::sync::Mutex;
use std::time::Duration;

/// 探测用的建连上限。不复用 `http_client::CONNECT_TIMEOUT`（30 秒）：那是给微信 API
/// 和素材上传定的，一条已经死掉的引用链接不该占 30 秒。
pub(crate) const DEFAULT_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// 探测用的读超时，同上。
pub(crate) const DEFAULT_READ_TIMEOUT: Duration = Duration::from_secs(10);

/// 单篇最多探多少条。长文的引用链接可以上百条，不设上限等于让 `preflight` 变成
/// 一个跑不完的命令。超出的条数在报告里单列，不静默丢。
pub(crate) const DEFAULT_MAX_LINKS: usize = 50;

/// 并发探测线程数。刻意压低：探测的是别人的服务器，且其中不少有防脚本限流，
/// 高并发换来的不是准确率而是成片的 429 / 403 误报。
pub(crate) const DEFAULT_WORKERS: usize = 4;

/// HEAD 被拒绝时回退 GET 的状态码。**不含 403 / 404**：403 通常是「服务器在挡脚本」，
/// 404 是明确答复，两者再用 GET 试一次都只会浪费一次往返并给出同一个答案。
pub(crate) const HEAD_UNSUPPORTED_CODES: &[u16] = &[400, 405, 501];

/// 默认排除的主机（精确匹配主机名，含 `www.` 前缀变体）。
///
/// 选它们的唯一理由：这些站点对任何非浏览器请求都返回 JS 挑战或 4xx，探出来必然是
/// 假死链。moonpub 的文章常引用它们（选题雷达的输入就是 X 上的推文）。
pub(crate) const DEFAULT_EXCLUDED_HOSTS: &[&str] = &[
    "x.com",
    "www.x.com",
    "twitter.com",
    "www.twitter.com",
    "t.co",
];

/// 一条链接的探测结论。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LinkStatus {
    /// 2xx。
    Ok,
    /// 服务器明确返回了非 2xx。
    Dead(u16),
    /// 建连或读超时。
    Timeout,
    /// DNS / 连接 / TLS 失败，或拿不到任何响应。
    Unreachable,
    /// 命中 [`DEFAULT_EXCLUDED_HOSTS`] 或回环地址，未发请求。
    Excluded,
}

impl LinkStatus {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Dead(_) => "dead",
            Self::Timeout => "timeout",
            Self::Unreachable => "unreachable",
            Self::Excluded => "excluded",
        }
    }

    /// 是否算「有问题」。注意 `Excluded` 不算：没探过就没有结论。
    pub(crate) fn is_problem(self) -> bool {
        matches!(self, Self::Dead(_) | Self::Timeout | Self::Unreachable)
    }
}

/// 一条链接的完整结论。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LinkFinding {
    pub(crate) url: String,
    pub(crate) status: LinkStatus,
    /// 只在「结论需要额外一句才说得清」时填，例如 HEAD 被拒后 GET 通过。
    pub(crate) note: Option<String>,
}

/// 探测的可调参数。生产路径用 [`default_options`]；测试传小值得以免去 10 秒等待。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LinkCheckOptions {
    pub(crate) connect: Duration,
    pub(crate) read: Duration,
    pub(crate) max_links: usize,
    pub(crate) workers: usize,
    /// 跳过回环地址。文章里引 `http://localhost:xxxx` 多半是本地预览，探它既没意义
    /// 又让 CLI 去拨本机端口。做成开关而不是写死：本地测试只能用回环夹具，写死
    /// 就等于「`check_links` 的探测分支从来没被执行过」。
    pub(crate) exclude_loopback: bool,
}

pub(crate) fn default_options() -> LinkCheckOptions {
    LinkCheckOptions {
        connect: DEFAULT_CONNECT_TIMEOUT,
        read: DEFAULT_READ_TIMEOUT,
        max_links: DEFAULT_MAX_LINKS,
        workers: DEFAULT_WORKERS,
        exclude_loopback: true,
    }
}

/// 一次 `preflight --links` 的汇总。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LinkReport {
    /// 按文档出现顺序排列，与线程完成顺序无关。
    pub(crate) findings: Vec<LinkFinding>,
    /// 因为不是 http(s) 而根本没进探测队列的链接数（`mailto:`、锚点、站内相对路径）。
    pub(crate) non_web: usize,
    /// 超出 `max_links` 而被跳过的链接数。
    pub(crate) capped: usize,
}

impl LinkReport {
    /// 按谓词统计。不做成 `count(status)`：`Dead(u16)` 带值，拿一个假值去比判别式
    /// 能骗过类型系统却骗不过读者。
    pub(crate) fn count(&self, pred: impl Fn(LinkStatus) -> bool) -> usize {
        self.findings.iter().filter(|f| pred(f.status)).count()
    }

    pub(crate) fn problems(&self) -> Vec<&LinkFinding> {
        self.findings
            .iter()
            .filter(|f| f.status.is_problem())
            .collect()
    }
}

/// 从渲染后的 HTML 里取 http(s) 链接。
///
/// 读 HTML 而不是 Markdown 源文：preflight 检查的是**将要推给微信的那份内容**，
/// 而块模板（`compact-links`、`meta-strip`）会在渲染时才拼出链接，源文里看不到。
///
/// 返回 `(去重后的链接, 非 http(s) 链接数)`。去重保留首次出现的顺序——报告要能
/// 对着文章读。
pub(crate) fn extract_http_links(html: &str) -> (Vec<String>, usize) {
    let mut seen = HashSet::new();
    let mut links = Vec::new();
    let mut non_web = 0usize;

    // 本项目渲染器只写双引号属性，但 `href='...'` 也接：手写的 HTML 片段会经过这里，
    // 少认一种引号的后果是那条链接永远不被检查，而且没人会知道。
    for quote in ['"', '\''] {
        let pattern = format!("href={quote}");
        let mut cursor = 0usize;
        while let Some(key_at) = html[cursor..].find(pattern.as_str()) {
            let value_start = cursor + key_at + pattern.len();
            let Some(rel_end) = html[value_start..].find(quote) else {
                // 收尾引号缺失：这个属性之后的内容不可信，停在这里比猜半个 URL 好。
                break;
            };
            cursor = value_start + rel_end + 1;
            let url = unescape_amp(&html[value_start..value_start + rel_end]);
            if !is_http_url(&url) {
                // 两种引号各扫一遍整份文档，非 web 链接只在双引号那遍计数，否则同一个
                // `href="mailto:..."` 会被报两次。
                if quote == '"' {
                    non_web += 1;
                }
                continue;
            }
            if seen.insert(url.clone()) {
                links.push(url);
            }
        }
    }

    (links, non_web)
}

/// 只还原 `&amp;`：HTML 属性里会转义的就是它，`&lt;` / `&gt;` 出现在 URL 里通常
/// 是文章真意，自动还原会把不该改的东西改掉。
fn unescape_amp(raw: &str) -> String {
    raw.replace("&amp;", "&")
}

pub(crate) fn is_http_url(url: &str) -> bool {
    let trimmed = url.trim().to_ascii_lowercase();
    trimmed.starts_with("http://") || trimmed.starts_with("https://")
}

/// 该 URL 是否被默认排除（不探）。公开给测试与 preflight 复用。
pub(crate) fn is_excluded(url: &str, options: &LinkCheckOptions) -> bool {
    if options.exclude_loopback && crate::http_client::is_loopback_url(url) {
        return true;
    }
    let Some(host) = host_of(url) else {
        return false;
    };
    DEFAULT_EXCLUDED_HOSTS
        .iter()
        .any(|excluded| excluded.eq_ignore_ascii_case(host))
}

/// 取小写主机名（去掉端口与 userinfo）。不引 url crate，形状够用即可。
fn host_of(url: &str) -> Option<&str> {
    let (_scheme, rest) = url.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    let host = authority.rsplit('@').next().unwrap_or(authority);
    let host = host.split(':').next().unwrap_or(host);
    if host.is_empty() { None } else { Some(host) }
}

/// 探测一条链接：HEAD，必要时回退 GET。
///
/// 这里只有**机制**，没有策略：谁该被排除由 [`check_links`] 决定。反过来做（在 probe
/// 里查排除表）会让「回环不探」这条策略把本地 HTTP 夹具一起短路掉，探测逻辑等于
/// 从没被测过。
pub(crate) fn probe_url(url: &str, options: &LinkCheckOptions) -> LinkFinding {
    let head = request_once(url, true, options);
    if let LinkStatus::Dead(code) = head.status
        && HEAD_UNSUPPORTED_CODES.contains(&code)
    {
        let get = request_once(url, false, options);
        let note = Some(format!(
            "HEAD 返回 {code}，改用 GET 得到 {}",
            status_label(&get.status)
        ));
        return LinkFinding {
            url: url.to_owned(),
            status: get.status,
            note,
        };
    }

    LinkFinding {
        url: url.to_owned(),
        status: head.status,
        note: head.note,
    }
}

fn status_label(status: &LinkStatus) -> String {
    match status {
        LinkStatus::Dead(code) => code.to_string(),
        other => other.as_str().to_owned(),
    }
}

/// 发一次请求并把结果归入 [`LinkStatus`]。
///
/// 错误只经 [`crate::http_client::error_status_and_body`] 拆，一是源码扫描守卫不许本
/// 文件出现 `ureq::`，二是这个 helper 会顺手 `into_string()` 读完响应体——对错误路径
/// 来说代价可接受（404 页很小），对成功路径则完全不读。
fn request_once(url: &str, head: bool, options: &LinkCheckOptions) -> LinkFinding {
    let timeouts = crate::http_client::Timeouts {
        connect: options.connect,
        read: options.read,
        write: options.read,
    };
    let agent = match crate::http_client::agent_for_with(url, timeouts) {
        Ok(agent) => agent,
        // 代理串写错这类配置问题：说清楚是「没发出去」，别伪装成服务器有响应。
        Err(_) => {
            return LinkFinding {
                url: url.to_owned(),
                status: LinkStatus::Unreachable,
                note: Some("出站请求未能构造（检查 HTTP_PROXY / HTTPS_PROXY）".to_owned()),
            };
        }
    };

    let request = if head {
        agent.head(url)
    } else {
        agent.get(url)
    };

    match request.set("user-agent", user_agent()).call() {
        Ok(response) => LinkFinding {
            url: url.to_owned(),
            status: ok_status(response.status()),
            note: None,
        },
        Err(error) => {
            // 走安全出口拆错误，顺带满足 `tests/http_policy.rs` 的窗口判据。
            let (status_code, raw) = crate::http_client::error_status_and_body(error);
            LinkFinding {
                url: url.to_owned(),
                status: classify(status_code, &raw),
                note: None,
            }
        }
    }
}

/// 2xx 才算活，其余一律 `dead(code)`。
///
/// ureq 2.x 只在 2xx 返回 `Ok`，但这里仍按状态码自己判一次：把「库的当前默认配置」
/// 当成前提，等于把正确性寄在别人家的默认值上。
fn ok_status(code: u16) -> LinkStatus {
    if (200..300).contains(&code) {
        LinkStatus::Ok
    } else {
        LinkStatus::Dead(code)
    }
}

/// 把一次失败拆成 `dead / timeout / unreachable`。
///
/// 超时没有独立的错误类别（ureq 2.12 的 `ErrorKind` 只有 `Io`，显示成 `Network Error`），
/// 真正带上「timed out」字样的是底层 `io::Error` 的 source 链，所以按关键字判。
/// 原始错误文本**不进报告**：它自带完整 URL，而 URL 已经单列了。
fn classify(status_code: Option<u16>, raw: &str) -> LinkStatus {
    if let Some(code) = status_code {
        return LinkStatus::Dead(code);
    }
    let lowered = raw.to_ascii_lowercase();
    if lowered.contains("timed out") || lowered.contains("timeout") {
        LinkStatus::Timeout
    } else {
        LinkStatus::Unreachable
    }
}

fn user_agent() -> &'static str {
    concat!("moonpub/", env!("CARGO_PKG_VERSION"), " (link check)")
}

/// 探一篇文档的全部外链。策略（谁不探）在这一层，机制（怎么探）在 [`probe_url`]。
///
/// 分开不只是为了可测：排除的链接一次请求都不发，所以它不该占用 `max_links` 的往返
/// 名额——名额限的是网络往返次数，不是链接条数。
pub(crate) fn check_links(html: &str, options: &LinkCheckOptions) -> LinkReport {
    let (links, non_web) = extract_http_links(html);

    // 槽位与 links 同下标，先把排除项填进去，探测结果稍后写回各自原下标。
    let slots: Vec<Option<LinkFinding>> = links
        .iter()
        .map(|url| {
            is_excluded(url, options).then(|| LinkFinding {
                url: url.clone(),
                status: LinkStatus::Excluded,
                note: Some("默认排除：对脚本请求必然返回挑战页，或指向本机".to_owned()),
            })
        })
        .collect();

    let mut targets: Vec<(usize, &str)> = links
        .iter()
        .enumerate()
        .filter(|(index, _)| slots[*index].is_none())
        .map(|(index, url)| (index, url.as_str()))
        .collect();
    let capped = targets.len().saturating_sub(options.max_links);
    targets.truncate(options.max_links);

    let slots = Mutex::new(slots);
    let cursor = std::sync::atomic::AtomicUsize::new(0);

    let worker_count = options.workers.max(1).min(targets.len().max(1));
    std::thread::scope(|scope| {
        for _ in 0..worker_count {
            scope.spawn(|| {
                loop {
                    let index = cursor.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some((slot, url)) = targets.get(index) else {
                        break;
                    };
                    let finding = probe_url(url, options);
                    if let Ok(mut guard) = slots.lock() {
                        guard[*slot] = Some(finding);
                    }
                }
            });
        }
    });

    let mut slots = slots
        .into_inner()
        .unwrap_or_else(|poisoned| poisoned.into_inner());

    for &(slot, url) in &targets {
        if slots[slot].is_none() {
            // 只有 worker panic 或锁中毒能走到这里。补成 unreachable 而不是丢弃：报告
            // 少一条链接，没人会发现自己看到的「全部正常」是假的。
            slots[slot] = Some(LinkFinding {
                url: url.to_owned(),
                status: LinkStatus::Unreachable,
                note: Some("探测线程未返回结果".to_owned()),
            });
        }
    }

    // 剩下的 None 只有超出 max_links 的链接，它们由 `capped` 计数交代，不能在这里
    // 混成一条假 unreachable（那会让「跳过」在报告里长得像「这链接死了」）。
    let findings = slots.into_iter().flatten().collect();

    LinkReport {
        findings,
        non_web,
        capped,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_helpers::{HttpFixture as Fixture, HttpReply as Reply};
    use std::net::TcpListener;

    fn fast_options() -> LinkCheckOptions {
        LinkCheckOptions {
            connect: Duration::from_millis(1500),
            read: Duration::from_millis(700),
            max_links: DEFAULT_MAX_LINKS,
            workers: 2,
            // 夹具只能监听回环；关掉这条才有得可测。回环排除本身另有专测。
            exclude_loopback: false,
        }
    }

    #[test]
    fn extract_dedupes_unescapes_and_counts_non_web() {
        let html = concat!(
            r#"<a href="https://a.example/?x=1&amp;y=2">A</a>"#,
            r#"<a href="https://a.example/?x=1&y=2">A again, already decoded</a>"#,
            r#"<a href="mailto:me@example.com">mail</a>"#,
            r##"<a href="#top">anchor</a>"##,
            r#"<a href="/guide/a(1)">relative</a>"#,
            r#"<a href='https://b.example/q'>single quoted</a>"#,
        );
        let (links, non_web) = extract_http_links(html);

        assert_eq!(
            links,
            vec![
                "https://a.example/?x=1&y=2".to_owned(),
                "https://b.example/q".to_owned(),
            ],
            "&amp; 要还原成 & 才能与真 URL 同一身份去重，且单引号属性不能漏"
        );
        assert_eq!(non_web, 3, "mailto / 锚点 / 相对路径各一条");
    }

    #[test]
    fn extract_tolerates_malformed_attribute() {
        // 收尾引号缺失（渲染器不会产出这种形状，手写片段会）。
        let (links, non_web) = extract_http_links(r#"<a href="https://a.example"#);
        assert!(links.is_empty(), "截断的属性不该吐出半个 URL");
        assert_eq!(non_web, 0);
    }

    #[test]
    fn adjacent_attributes_do_not_reuse_the_closing_quote() {
        // 这条是 `.cargo/mutants.toml` 里排掉 `linkcheck.rs:169:44` 两个 `+` 的前提。
        // 那个游标早退一格之所以无害，是因为搜索模式 `href=<引号>` 的最后一个字符就是
        // 那个引号，而值在第一个引号处结束——下一次匹配不可能落在引号本身或它前一格。
        // 紧贴写法（`href="a"href="b"`）是这个前提唯一会被推翻的输入：一旦游标算少到
        // 能重命中同一个属性，这里就会出现重复条目或死循环。
        let (links, non_web) = extract_http_links(concat!(
            r#"<a href="https://a.example/"href="https://b.example/">x</a>"#,
            r#"<a href='https://c.example/'href='https://d.example/'>y</a>"#,
        ));

        assert_eq!(
            links,
            vec![
                "https://a.example/".to_owned(),
                "https://b.example/".to_owned(),
                "https://c.example/".to_owned(),
                "https://d.example/".to_owned(),
            ],
            "每个紧贴的属性各取一次，不重复也不漏"
        );
        assert_eq!(non_web, 0);
    }

    #[test]
    fn head_success_is_enough() {
        let mut fixture = Fixture::start(|_method, _path| Reply::code(200)).unwrap();
        let finding = probe_url(&fixture.url("/doc"), &fast_options());

        assert_eq!(finding.status, LinkStatus::Ok);
        assert!(finding.note.is_none());
        assert_eq!(fixture.hits(), vec!["HEAD /doc".to_owned()]);
        fixture.shutdown();
    }

    #[test]
    fn head_rejected_falls_back_to_get() {
        let mut fixture = Fixture::start(|method, _path| match method {
            "HEAD" => Reply::code(405),
            _ => Reply::code(200),
        })
        .unwrap();
        let finding = probe_url(&fixture.url("/fallback"), &fast_options());

        assert_eq!(
            finding.status,
            LinkStatus::Ok,
            "只认 HEAD 会把支持 GET 的活链接报成死的"
        );
        assert!(
            finding.note.as_deref() == Some("HEAD 返回 405，改用 GET 得到 ok"),
            "回退过程要写进报告，否则读者不知道这个 ok 是二跳换来的：{:?}",
            finding.note
        );
        assert_eq!(
            fixture.hits(),
            vec!["HEAD /fallback".to_owned(), "GET /fallback".to_owned()]
        );
        fixture.shutdown();
    }

    #[test]
    fn probe_sends_an_identifiable_user_agent() {
        // UA 换成 `""` 或 `"xyzzy"` 在夹具上照样返回 200，但真实站点普遍直接给脚本
        // 客户端 403，那时整篇的外链结论会塌成一片假死链。这是一个有行为后果的常量，
        // 不是装饰，所以要断言它真进了请求头。
        let mut fixture = Fixture::start(|_method, _path| Reply::code(200)).unwrap();
        let finding = probe_url(&fixture.url("/doc"), &fast_options());

        assert_eq!(finding.status, LinkStatus::Ok);
        let agents = fixture.user_agents();
        assert_eq!(agents.len(), 1, "一次请求一条记录：{agents:?}");
        assert!(
            agents[0].starts_with("moonpub/") && agents[0].contains("link check"),
            "UA 要能让对端认出是谁、来干什么：{agents:?}"
        );
        fixture.shutdown();
    }

    #[test]
    fn every_declined_head_code_falls_back() {
        // 表里少一个码，那条链路就直接把 HEAD 的拒绝写成死链，而 GET 明明是活的。
        // 变异工具不会去改常量数组，所以逐码各打一次真请求，而不是断言数组内容。
        for code in [400u16, 405, 501] {
            let mut fixture = Fixture::start(move |method, _path| {
                if method == "HEAD" {
                    Reply::code(code)
                } else {
                    Reply::code(200)
                }
            })
            .unwrap();
            let finding = probe_url(&fixture.url("/declined"), &fast_options());

            assert_eq!(
                finding.status,
                LinkStatus::Ok,
                "HEAD {code} 之后 GET 是活的：{finding:?}"
            );
            assert_eq!(
                fixture.hits(),
                vec!["HEAD /declined".to_owned(), "GET /declined".to_owned()],
                "HEAD {code} 没有回退 GET"
            );
            fixture.shutdown();
        }
    }

    #[test]
    fn documented_defaults_are_the_published_ones() {
        // `docs/KNOWN_LIMITS*.md` 对外写着「单篇最多探 50 条」，红线写着「不复用给微信
        // API 的 30 秒」。常量本身不产生变异体，只能这样绑住：改默认值必须同时改文档。
        assert_eq!(DEFAULT_MAX_LINKS, 50, "KNOWN_LIMITS 对外承诺了这个数");
        assert_eq!(
            DEFAULT_WORKERS, 4,
            "并发是刻意压低的：提高它换来的不是准确率而是成片的 429 / 403 误报"
        );
        assert!(
            DEFAULT_CONNECT_TIMEOUT < crate::http_client::CONNECT_TIMEOUT,
            "一条已经死掉的引用不该占满微信 API 那 30 秒"
        );
        assert!(
            DEFAULT_READ_TIMEOUT < crate::http_client::IO_TIMEOUT,
            "读超时同上，必须比素材上传那条更紧"
        );
    }

    #[test]
    fn explicit_404_is_not_retried_with_get() {
        let mut fixture = Fixture::start(|_method, _path| Reply::code(404)).unwrap();
        let finding = probe_url(&fixture.url("/gone"), &fast_options());

        assert_eq!(finding.status, LinkStatus::Dead(404));
        assert_eq!(
            fixture.hits(),
            vec!["HEAD /gone".to_owned()],
            "404 是明确答复，再发一次 GET 只是多打人家服务器一下"
        );
        fixture.shutdown();
    }

    #[test]
    fn silence_becomes_timeout_not_unreachable() {
        let mut fixture = Fixture::start(|_method, _path| Reply::hang()).unwrap();
        let finding = probe_url(&fixture.url("/silence"), &fast_options());

        assert_eq!(
            finding.status,
            LinkStatus::Timeout,
            "「连上了但服务端不回包」和「根本连不上」的处置动作不同，不能合并"
        );
        fixture.shutdown();
    }

    #[test]
    fn refused_connection_is_unreachable() {
        // 占一个端口再立刻放开，得到「本机无人监听」，与超时区分开。
        let port = {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            listener.local_addr().unwrap().port()
        };
        let finding = probe_url(&format!("http://127.0.0.1:{port}/nobody"), &fast_options());

        assert_eq!(finding.status, LinkStatus::Unreachable);
    }

    #[test]
    fn excluded_hosts_are_not_probed_at_all() {
        let options = default_options();
        for url in [
            "https://x.com/i/status/1",
            "https://www.x.com/i/status/1",
            "https://twitter.com/anyone",
            "https://www.twitter.com/anyone",
            "https://t.co/abc",
            "http://localhost:3000/draft",
            "http://127.0.0.1:8080/preview",
            "http://[::1]:2/preview",
        ] {
            assert!(is_excluded(url, &options), "{url} 应被默认排除");
        }
        for url in [
            "https://example.com/docs",
            "https://mp.weixin.qq.com/s/abc",
            "https://excluded-lookalike.org/x.com",
        ] {
            assert!(!is_excluded(url, &options), "{url} 不该被误排除");
        }
    }

    #[test]
    fn loopback_exclusion_skips_the_fixture_entirely() {
        // 只测谓词等于没测「不探」。把开关打回生产默认值跑一遍 check_links：夹具真的在
        // 听，一旦策略漏了 hits() 就不是空。
        let mut fixture = Fixture::start(|_method, _path| Reply::code(200)).unwrap();
        let html = format!(
            r#"<a href="{}/a">a</a><a href="{}/b">b</a>"#,
            fixture.base(),
            fixture.base()
        );
        let options = LinkCheckOptions {
            exclude_loopback: true,
            ..fast_options()
        };
        let report = check_links(&html, &options);

        assert_eq!(report.findings.len(), 2);
        assert_eq!(report.count(|status| status == LinkStatus::Excluded), 2);
        assert!(
            report.problems().is_empty(),
            "没探过就不该有结论，更不该把「没探」算成作者的错"
        );
        assert!(
            fixture.hits().is_empty(),
            "排除必须是「不发请求」，而不是发了再说跳过：{:?}",
            fixture.hits()
        );
        fixture.shutdown();
    }

    #[test]
    fn excluded_links_do_not_consume_the_cap() {
        // 名额限的是网络往返次数。2 条名单内外链 + 2 条真链，cap=2 应该刚好探完那 2 条。
        // 这里故意不开回环排除（夹具就在回环上），所以排除项全部来自主机名单。
        let mut fixture = Fixture::start(|_method, _path| Reply::code(200)).unwrap();
        let html = concat!(
            r#"<a href="https://x.com/anyone">x</a>"#,
            r#"<a href="https://t.co/abc">t</a>"#,
        );
        let html = format!(
            "{html}<a href=\"{base}/a\">a</a><a href=\"{base}/b\">b</a>",
            base = fixture.base()
        );
        let options = LinkCheckOptions {
            max_links: 2,
            ..fast_options()
        };
        let report = check_links(&html, &options);

        assert_eq!(
            report.count(|status| status == LinkStatus::Excluded),
            2,
            "x.com / t.co 各一条"
        );
        assert_eq!(
            report.count(|status| status == LinkStatus::Ok),
            2,
            "cap 该只数真请求，排除项不占名额"
        );
        assert_eq!(report.capped, 0, "2 条真链都在 cap 内，不该报跳过");
        assert!(report.problems().is_empty());

        let mut paths: Vec<String> = fixture.hits();
        paths.sort();
        assert_eq!(
            paths,
            vec!["HEAD /a".to_owned(), "HEAD /b".to_owned()],
            "只该对真目标发请求"
        );
        fixture.shutdown();
    }

    #[test]
    fn capped_links_are_reported_not_dropped() {
        let mut fixture = Fixture::start(|_method, _path| Reply::code(200)).unwrap();
        let html = (0..5)
            .map(|index| format!(r#"<a href="{}/doc{index}">L{index}</a>"#, fixture.base()))
            .collect::<Vec<_>>()
            .join("");
        let options = LinkCheckOptions {
            max_links: 2,
            ..fast_options()
        };
        let report = check_links(&html, &options);

        assert_eq!(report.findings.len(), 2);
        assert_eq!(
            report.capped, 3,
            "跳过的条数必须可见，否则「全部正常」是假的"
        );
        assert!(report.problems().is_empty());
        assert_eq!(
            fixture.hits().len(),
            2,
            "cap 必须真的只发 2 次；这里为空意味着整个探测被悄悄短路了"
        );
        fixture.shutdown();
    }

    #[test]
    fn findings_keep_document_order_under_concurrency() {
        // 越靠后的链接回得越快，若按完成顺序排就会倒过来。
        let mut fixture = Fixture::start(|_method, path| {
            if path.ends_with("slow") {
                std::thread::sleep(Duration::from_millis(400));
            }
            Reply::code(if path.ends_with("dead") { 404 } else { 200 })
        })
        .unwrap();
        let html = format!(
            r#"<a href="{}">1</a><a href="{}">2</a><a href="{}">3</a>"#,
            fixture.url("/slow"),
            fixture.url("/dead"),
            fixture.url("/fast"),
        );
        let report = check_links(
            &html,
            &LinkCheckOptions {
                workers: 3,
                ..fast_options()
            },
        );
        let urls: Vec<&str> = report.findings.iter().map(|f| f.url.as_str()).collect();

        assert_eq!(
            urls,
            vec![
                fixture.url("/slow").as_str(),
                fixture.url("/dead").as_str(),
                fixture.url("/fast").as_str(),
            ],
            "报告顺序必须对得上文章，不然读者要拿三条命令去反查"
        );
        assert_eq!(report.findings[1].status, LinkStatus::Dead(404));
        fixture.shutdown();
    }

    #[test]
    fn counts_separate_dead_from_unreachable() {
        let report = LinkReport {
            findings: vec![
                LinkFinding {
                    url: "a".to_owned(),
                    status: LinkStatus::Ok,
                    note: None,
                },
                LinkFinding {
                    url: "b".to_owned(),
                    status: LinkStatus::Dead(404),
                    note: None,
                },
                LinkFinding {
                    url: "c".to_owned(),
                    status: LinkStatus::Excluded,
                    note: None,
                },
            ],
            non_web: 1,
            capped: 0,
        };

        assert_eq!(report.count(|status| status == LinkStatus::Ok), 1);
        assert_eq!(
            report.count(|status| matches!(status, LinkStatus::Dead(_))),
            1
        );
        assert_eq!(report.problems().len(), 1, "excluded 没探过，不构成问题");
    }

    #[test]
    fn host_parsing_ignores_port_and_userinfo() {
        assert_eq!(host_of("https://user:pw@x.com/a?b=1"), Some("x.com"));
        assert_eq!(host_of("http://127.0.0.1:8080"), Some("127.0.0.1"));
        assert_eq!(host_of("https://example.com"), Some("example.com"));
        assert_eq!(host_of("mailto:me@example.com"), None);
        assert_eq!(host_of("https:///nohost"), None);
    }
}
