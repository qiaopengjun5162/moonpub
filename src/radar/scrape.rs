use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::error::AppError;

use super::{TrendSample, add_trend_sample, trend_store_path};

/// playwright-cli 单个子进程的上限。
///
/// curl 一直有 `--max-time 15`；playwright 的 `open` / `snapshot` / `close` 之前
/// **一个超时都没有**——headless 浏览器卡住（页面一直转圈、CDP 握手挂起）时整条
/// `radar scrape` 会永久停住，而用户看到的只是「没反应」。
const PLAYWRIGHT_TIMEOUT: Duration = Duration::from_secs(30);

/// 轮询 `try_wait` 的间隔。
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// Scrape trending articles for a platform keyword and store them in trends.jsonl.
///
/// Uses playwright-cli if found in PATH, otherwise falls back to curl.
/// Default search URL for wechat: Sogou WeChat search (public, no auth).
pub fn scrape_radar(
    articles_dir: &Path,
    platform: &str,
    keyword: &str,
    count: usize,
    custom_url: Option<&str>,
) -> Result<String, AppError> {
    // feed / JSON 平台的载荷不是 HTML，必须拿原始响应体（见 `requires_raw_body`）。
    let fetch: fn(&str) -> Result<Fetched, AppError> = if requires_raw_body(platform) {
        fetch_with_curl
    } else {
        fetch_page_with_status
    };
    scrape_radar_with_fetch(articles_dir, platform, keyword, count, custom_url, fetch)
}

/// [`scrape_radar`] with the page fetch injected.
///
/// The real fetch needs curl (or playwright-cli) and a live network, so it stays
/// outside the tested path. Everything around it is deterministic and must not
/// be left unguarded: which URL gets asked for, whether the extracted samples
/// actually land in `trends.jsonl`, and how a blocked page is reported.
fn scrape_radar_with_fetch(
    articles_dir: &Path,
    platform: &str,
    keyword: &str,
    count: usize,
    custom_url: Option<&str>,
    fetch: impl Fn(&str) -> Result<Fetched, AppError>,
) -> Result<String, AppError> {
    let url = custom_url
        .map(str::to_owned)
        .unwrap_or_else(|| default_search_url(platform, keyword));

    let fetched = fetch(&url)?;
    let samples = extract_samples(&fetched.body, platform, keyword, count);

    // 回退过才值得说：只试了一个后端且成功时，一行轨迹是噪音。
    let trail = if fetched.attempts.len() > 1 {
        format!("\n  attempts:\n{}", attempt_lines(&fetched.attempts))
    } else {
        String::new()
    };

    if samples.is_empty() {
        return Ok(format!(
            "{}{trail}",
            zero_sample_message(&url, fetched.status, fetched.backend)
        ));
    }

    for s in &samples {
        add_trend_sample(articles_dir, s)?;
    }

    let store = trend_store_path(articles_dir);
    Ok(format!(
        "scraped {} samples via {} → {}\n{}{trail}",
        samples.len(),
        fetched.backend,
        store.display(),
        samples
            .iter()
            .map(|s| format!("  · {}", s.title))
            .collect::<Vec<_>>()
            .join("\n")
    ))
}

pub(crate) fn default_search_url(platform: &str, keyword: &str) -> String {
    let encoded = url_encode(keyword);
    match platform {
        "wechat" | "微信" => {
            format!("https://weixin.sogou.com/weixin?type=2&query={encoded}")
        }
        "xiaohongshu" | "xhs" | "小红书" => {
            format!("https://www.xiaohongshu.com/search_result/?keyword={encoded}")
        }
        // 搜索结果页是客户端渲染的，真实条目在页面内嵌的 `ytInitialData` 里，
        // 由 `extract_youtube_samples` 专用解析（通用标签启发式只会抽到页脚文案）。
        p if is_youtube_platform(p) => {
            format!("https://www.youtube.com/results?search_query={encoded}")
        }
        // V2EX 首页 Atom：真实条目在 `<entry>` 里，现有 `extract_from_feed` 直接可用，
        // 不需要新解析器。热门页 `?tab=hot` 实测不接：通用 `<a>` 启发式会把节点名与
        // 用户名当成标题（实测混入 `Python` / `全球工单系统` / `创建一个新节点`）。
        p if is_v2ex_platform(p) => "https://www.v2ex.com/index.xml".to_owned(),
        // GitHub 关键词搜索走 API：搜索结果页的 HTML 实测只会抽到 `Filter by` /
        // `45.7k results` / `Sponsor open source projects you depend on` 这类 UI 文案，
        // JSON 又不是标签启发式能读的。`per_page=30` 是单页上限，`--count` 更大时
        // 拿不到更多，需要更多用 `--url`。
        p if is_github_search_platform(p) => {
            format!("https://api.github.com/search/repositories?q={encoded}&per_page=30")
        }
        // 榜单型来源没有关键词搜索页：URL 固定，`--keyword` 只作为样本标签写进
        // trends.jsonl（analyze / suggest 按它分组）。每个平台接入前都用真实二进制
        // 验过能抽出标题，验不过的不登记——见 docs/COMMANDS_ZH.md 的平台表。
        //
        // 今日热榜（tophub.today）实测不接入：首页与 /c/news 的前几十个锚点全是站点
        // 自家产品导航（「今日简报 AI」「即时写作 AI」…），真正的热榜条目在更深的
        // 结构里，要接得先写专用选择器。
        "aihot" => "https://aihot.news/".to_owned(),
        "github-trending" | "github" => "https://github.com/trending".to_owned(),
        // geo=CN 的每日热搜 RSS 返回 400，所以默认 US；换地区用 --url。
        "google-trends" | "gtrends" => "https://trends.google.com/trending/rss?geo=US".to_owned(),
        _ => format!("https://weixin.sogou.com/weixin?type=2&query={encoded}"),
    }
}

pub(crate) fn url_encode(s: &str) -> String {
    let mut out = String::new();
    for byte in s.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// A fetched page together with the HTTP status curl reported.
///
/// `status` is `None` when the page came from playwright-cli, which does not
/// expose one.
#[derive(Debug)]
pub(crate) struct Fetched {
    pub(crate) body: String,
    pub(crate) status: Option<u16>,
    /// 页面实际来自哪个后端。
    pub(crate) backend: &'static str,
    /// 回退轨迹：每个试过的后端一行，成功失败都记。
    ///
    /// 借鉴 Agent-Reach（MIT）`runtime/dispatch.py` 的 `attempts`：它把每个后端的
    /// 结论都留在 `meta.attempts` 里，理由写在注释里——「so the fallback is
    /// auditable」。moonpub 之前把 playwright 的失败原因整个吞成 `None`，用户只看到
    /// curl 的结果，无从知道页到底是哪个后端给的、另一个为什么没用上。
    pub(crate) attempts: Vec<String>,
}

/// 一次外部命令的结果。
#[derive(Debug, Default, Clone)]
pub(crate) struct CommandRun {
    /// 二进制不在 PATH 里（或无法启动）。
    pub(crate) missing: bool,
    /// 超过时限被 kill。
    pub(crate) timed_out: bool,
    /// 退出码为 0。
    pub(crate) success: bool,
    pub(crate) stdout: String,
    pub(crate) stderr: String,
}

/// 可注入的命令执行器：测试用它记录调用序列与伪造结果。
pub(crate) type CommandRunner = fn(&str, &[&str], Duration) -> CommandRun;

/// 跑一个外部命令，带超时。
///
/// 自己轮询 `try_wait` 而不是用 `output()`：后者没有时限，卡住的子进程会永久挂住
/// 调用方。管道**边跑边读**，否则输出大于管道缓冲时子进程会卡在写上，我们却以为
/// 它超时了。超时后 kill，但**不 join 读线程**——孙进程可能还持着管道，反过来把
/// 我们拖住。
fn run_command(program: &str, args: &[&str], timeout: Duration) -> CommandRun {
    use std::io::Read;
    use std::process::{Command, Stdio};

    let mut child = match Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(child) => child,
        Err(error) => {
            return CommandRun {
                missing: error.kind() == std::io::ErrorKind::NotFound,
                stderr: error.to_string(),
                ..CommandRun::default()
            };
        }
    };

    let mut stdout_pipe = child.stdout.take();
    let mut stderr_pipe = child.stderr.take();
    let stdout_reader = std::thread::spawn(move || {
        let mut buffer = Vec::new();
        if let Some(pipe) = stdout_pipe.as_mut() {
            let _ = pipe.read_to_end(&mut buffer);
        }
        buffer
    });
    let stderr_reader = std::thread::spawn(move || {
        let mut buffer = Vec::new();
        if let Some(pipe) = stderr_pipe.as_mut() {
            let _ = pipe.read_to_end(&mut buffer);
        }
        buffer
    });

    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            Ok(None) => std::thread::sleep(POLL_INTERVAL),
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };

    let Some(status) = status else {
        return CommandRun {
            timed_out: true,
            ..CommandRun::default()
        };
    };

    CommandRun {
        missing: false,
        timed_out: false,
        success: status.success(),
        stdout: String::from_utf8_lossy(&stdout_reader.join().unwrap_or_default()).into_owned(),
        stderr: String::from_utf8_lossy(&stderr_reader.join().unwrap_or_default()).into_owned(),
    }
}

/// playwright-cli 一次尝试的结论。
pub(crate) enum PlaywrightAttempt {
    /// 拿到了非空 snapshot。
    Content(String),
    /// 失败，附原因（进 attempts 轨迹）。
    Failed(String),
}

/// playwright-cli 一次完整尝试：open → snapshot → close。
///
/// 关键在 `close`：**只要 `open` 成功就无条件执行**。之前 `snapshot` 启动失败时
/// 用 `?` 早退，`close` 那一行根本执行不到，每次失败泄漏一个开着的 headless
/// 浏览器——它不是进程退出就收的，`playwright-cli` 用的是持久会话。
fn try_playwright_cli_with(url: &str, runner: CommandRunner) -> PlaywrightAttempt {
    let open = runner(
        "playwright-cli",
        &["open", url, "--headless"],
        PLAYWRIGHT_TIMEOUT,
    );
    if open.missing {
        return PlaywrightAttempt::Failed("playwright-cli 不在 PATH 里".to_owned());
    }
    if open.timed_out {
        return PlaywrightAttempt::Failed(format!(
            "open 超过 {}s 未返回",
            PLAYWRIGHT_TIMEOUT.as_secs()
        ));
    }
    if !open.success {
        return PlaywrightAttempt::Failed(format!("open 失败：{}", tail(&open.stderr)));
    }

    let snap = runner("playwright-cli", &["snapshot"], PLAYWRIGHT_TIMEOUT);
    // 会话已经开着了，无论 snapshot 成败都得关。
    let _close = runner("playwright-cli", &["close"], PLAYWRIGHT_TIMEOUT);

    if snap.timed_out {
        return PlaywrightAttempt::Failed(format!(
            "snapshot 超过 {}s 未返回",
            PLAYWRIGHT_TIMEOUT.as_secs()
        ));
    }
    if !snap.success {
        return PlaywrightAttempt::Failed(format!("snapshot 失败：{}", tail(&snap.stderr)));
    }
    if snap.stdout.trim().is_empty() {
        return PlaywrightAttempt::Failed("snapshot 是空的".to_owned());
    }
    PlaywrightAttempt::Content(snap.stdout)
}

/// 外部命令 stderr 的最后一行，折叠空白后截断——只要一行，足够看出「为什么失败」。
fn tail(text: &str) -> String {
    let last = text.lines().last().unwrap_or_default();
    last.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(200)
        .collect()
}

fn attempt_lines(attempts: &[String]) -> String {
    attempts
        .iter()
        .map(|line| format!("    · {line}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Fetch a page using playwright-cli (if available) or curl.
pub(crate) fn fetch_page_with_status(url: &str) -> Result<Fetched, AppError> {
    fetch_page_with_status_using(url, run_command)
}

pub(crate) fn fetch_page_with_status_using(
    url: &str,
    runner: CommandRunner,
) -> Result<Fetched, AppError> {
    let mut attempts = Vec::new();
    match try_playwright_cli_with(url, runner) {
        PlaywrightAttempt::Content(body) => {
            attempts.push("playwright-cli: ok".to_owned());
            return Ok(Fetched {
                body,
                status: None,
                backend: "playwright-cli",
                attempts,
            });
        }
        PlaywrightAttempt::Failed(reason) => {
            attempts.push(format!("playwright-cli: {reason}"));
        }
    }

    match fetch_with_curl(url) {
        Ok(fetched) => {
            attempts.push("curl: ok".to_owned());
            Ok(Fetched {
                backend: "curl",
                attempts,
                ..fetched
            })
        }
        Err(error) => {
            attempts.push(format!("curl: {error}"));
            Err(match error {
                // 两个后端都失败时把**每一个**原因都摆出来：只报最后一个会把
                // playwright 的真实失败（open 挂了 / snapshot 空 / 超时）吞掉，用户
                // 只看到「curl failed」，去查错的那条路。
                AppError::PushFailed { message, ip_hint } => AppError::PushFailed {
                    message: format!("{message}\n  attempts:\n{}", attempt_lines(&attempts)),
                    ip_hint,
                },
                // 其余错误（如 curl 不在 PATH 的 `Io`）原样返回：对外错误码与
                // next_step 是协议——`Io` 指的是 `moonpub doctor`，换成
                // `PushFailed` 会把用户指向 `moonpub wechat-health`。
                other => other,
            })
        }
    }
}

pub(crate) fn fetch_with_curl(url: &str) -> Result<Fetched, AppError> {
    let out = std::process::Command::new("curl")
        .args([
            "-sL",
            "--max-time",
            "15",
            "-H",
            "User-Agent: Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36",
            "-H",
            "Accept-Language: zh-CN,zh;q=0.9",
            "--compressed",
            "-w",
            "\n%{http_code}",
            url,
        ])
        .output()
        .map_err(|source| AppError::Io {
            path: PathBuf::from("curl"),
            source,
        })?;

    if !out.status.success() {
        return Err(AppError::PushFailed {
            message: format!("curl failed for {url}"),
            ip_hint: None,
        });
    }

    let (body, status) = split_curl_status(&String::from_utf8_lossy(&out.stdout));
    // 轨迹由调用方补：这里只知道自己成功。
    Ok(Fetched {
        body,
        status,
        backend: "curl",
        attempts: Vec::new(),
    })
}

/// Split curl's `-w '\n%{http_code}'` trailer off the body.
///
/// The status must never reach the extractors: a stray `403` line would be
/// read as page text. Anything that is not a bare three-digit trailer is left
/// in the body untouched.
fn split_curl_status(raw: &str) -> (String, Option<u16>) {
    let Some((body, tail)) = raw.rsplit_once('\n') else {
        return (raw.to_owned(), None);
    };
    let tail = tail.trim();
    if tail.len() == 3 && tail.chars().all(|c| c.is_ascii_digit()) {
        (body.to_owned(), tail.parse().ok())
    } else {
        (raw.to_owned(), None)
    }
}

/// Why a scrape found nothing.
///
/// An error status means the page was blocked (403, Cloudflare challenge),
/// which is not the same as "this site has no titles" — curl exits 0 either
/// way, so without this the caller only sees "0 samples".
fn zero_sample_message(url: &str, status: Option<u16>, backend: &str) -> String {
    const TIP: &str = "  tip: try --url to specify a direct search page";
    match status {
        Some(code) if code >= 400 => format!(
            "scraped 0 samples from {url} (HTTP {code}) via {backend}\n  note: HTTP {code} 通常是被反爬或挑战页拦住，不等于站点没有内容\n{TIP}"
        ),
        Some(code) => format!("scraped 0 samples from {url} (HTTP {code}) via {backend}\n{TIP}"),
        None => format!("scraped 0 samples from {url} via {backend}\n{TIP}"),
    }
}

/// Extract TrendSample candidates from raw HTML or a playwright snapshot.
pub(crate) fn extract_samples(
    raw: &str,
    platform: &str,
    keyword: &str,
    limit: usize,
) -> Vec<TrendSample> {
    // YouTube 搜索结果不在 HTML 标签里，走专用解析。
    if is_youtube_platform(platform) {
        return extract_youtube_samples(raw, platform, keyword, limit);
    }
    // GitHub 搜索结果是 JSON，同样不能交给标签启发式。
    if is_github_search_platform(platform) {
        return extract_github_search_samples(raw, platform, keyword, limit);
    }

    let mut samples = Vec::new();

    // Heuristic 1: playwright-cli snapshot lines look like:
    //   - link "文章标题" [ref=e5]
    //   - heading "文章标题"
    // Heuristic 2: HTML <title> / <h3> / <a> text content
    // Heuristic 3: RSS / Atom feeds — titles live in `<item>` / `<entry>`
    // blocks, which none of the HTML heuristics above ever match.
    let is_snapshot = raw.contains("[ref=");

    let titles: Vec<String> = if looks_like_feed(raw) {
        extract_from_feed(raw)
    } else if is_snapshot {
        extract_from_snapshot(raw)
    } else {
        extract_from_html(raw)
    };

    for title in titles.into_iter().take(limit) {
        samples.push(TrendSample {
            platform: platform.to_owned(),
            keyword: keyword.to_owned(),
            title,
            url: None,
            author: None,
            likes: None,
            collects: None,
            comments: None,
            views: None,
            followers: None,
            account_read_base: None,
            source: "scrape".to_owned(),
            captured_at: None,
        });
    }
    samples
}

/// YouTube 平台别名。`default_search_url` 与 `extract_samples` 共用这一份判断，
/// 避免「URL 认这个平台、抽取却不认」这种漂移。
const YOUTUBE_ALIASES: [&str; 3] = ["youtube", "yt", "油管"];

fn is_youtube_platform(platform: &str) -> bool {
    YOUTUBE_ALIASES.contains(&platform)
}

/// GitHub 关键词搜索平台别名。`default_search_url` 与 `extract_samples` 共用这一份
/// 判断，避免「URL 认这个平台、抽取却不认」这种漂移。
const GITHUB_SEARCH_ALIASES: [&str; 2] = ["github-search", "gh-search"];

/// V2EX 平台别名。`default_search_url` 与 `requires_raw_body` 共用这一份判断。
const V2EX_ALIASES: [&str; 1] = ["v2ex"];

fn is_github_search_platform(platform: &str) -> bool {
    GITHUB_SEARCH_ALIASES.contains(&platform)
}

fn is_v2ex_platform(platform: &str) -> bool {
    V2EX_ALIASES.contains(&platform)
}

/// 载荷不是 HTML 的平台：必须拿原始响应体，不能走 playwright-cli 的 snapshot。
///
/// snapshot 是无障碍树：JSON 解析会直接失败，feed 标记（`<feed` / `<entry>`）也不会
/// 出现在里面，于是静默抽到 0 条——而且 snapshot 没有 HTTP 状态码，用户连「被拦住
/// 了」都看不到。`v2ex`（Atom）与 `github-search`（JSON）因此固定走 curl。
///
/// 未实测：这两条判断是按 snapshot 的形状推出来的，本机没有 playwright-cli，「装了
/// playwright-cli 却不强制 curl」的后果也没有实测过。
fn requires_raw_body(platform: &str) -> bool {
    is_v2ex_platform(platform) || is_github_search_platform(platform)
}

/// 从 YouTube 搜索页内嵌的 `ytInitialData` 里抽真实搜索结果。
///
/// 搜索结果页是客户端渲染的：HTML 里没有结果标题，通用标签启发式只会抽到
/// 页脚文案（实测抽到「YouTube 的运作方式」）。真实条目在 `videoRenderer`。
///
/// 播放量**不**写进 `likes`：搜索结果里没有点赞数，把播放量塞进点赞会污染
/// `engagement_score` 的加权。播放量与发布时间写进 `source`。
fn extract_youtube_samples(
    raw: &str,
    platform: &str,
    keyword: &str,
    limit: usize,
) -> Vec<TrendSample> {
    let Some(json) = find_embedded_json(raw, "ytInitialData") else {
        return Vec::new();
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };

    let mut renderers = Vec::new();
    collect_video_renderers(&value, &mut renderers);

    let mut samples = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for renderer in renderers {
        if samples.len() >= limit {
            break;
        }
        let Some(video_id) = renderer.get("videoId").and_then(|v| v.as_str()) else {
            continue;
        };
        if seen.iter().any(|id| id == video_id) {
            continue;
        }
        let Some(title) = renderer_text(renderer.get("title")) else {
            continue;
        };
        if !is_youtube_title(&title) {
            continue;
        }
        seen.push(video_id.to_owned());
        samples.push(TrendSample {
            platform: platform.to_owned(),
            keyword: keyword.to_owned(),
            title,
            url: Some(format!("https://www.youtube.com/watch?v={video_id}")),
            author: renderer_text(renderer.get("ownerText")),
            likes: None,
            collects: None,
            comments: None,
            views: youtube_views(renderer),
            followers: None,
            account_read_base: None,
            source: youtube_source(renderer),
            captured_at: None,
        });
    }
    samples
}

/// 取出 `marker` 之后紧跟的那段 JSON 对象文本。
///
/// YouTube 把数据写成 `var ytInitialData = {...};`，也可能写成
/// `window["ytInitialData"] = {...};`。这里从标记后的第一个 `{` 开始做括号
/// 配对，并跳过字符串字面量里的括号与转义——否则标题里一个 `}` 就会把 JSON
/// 截断成非法片段。
fn find_embedded_json<'a>(raw: &'a str, marker: &str) -> Option<&'a str> {
    let marker_at = raw.find(marker)?;
    let bytes = raw.as_bytes();
    let mut idx = marker_at + marker.len();
    while idx < bytes.len() && bytes[idx] != b'{' {
        idx += 1;
    }
    if idx >= bytes.len() {
        return None;
    }
    let start = idx;
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    while idx < bytes.len() {
        let byte = bytes[idx];
        if in_string {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                in_string = false;
            }
        } else if byte == b'"' {
            in_string = true;
        } else if byte == b'{' {
            depth += 1;
        } else if byte == b'}' {
            depth -= 1;
            if depth == 0 {
                return Some(&raw[start..=idx]);
            }
        }
        idx += 1;
    }
    None
}

/// 递归收集所有 `videoRenderer` 对象。
fn collect_video_renderers<'a>(value: &'a serde_json::Value, out: &mut Vec<&'a serde_json::Value>) {
    match value {
        serde_json::Value::Object(map) => {
            for (key, child) in map {
                if key == "videoRenderer" && child.is_object() {
                    out.push(child);
                }
                collect_video_renderers(child, out);
            }
        }
        serde_json::Value::Array(items) => {
            for item in items {
                collect_video_renderers(item, out);
            }
        }
        _ => {}
    }
}

/// YouTube 的文本节点有两种形状：`{"simpleText": "..."}` 与
/// `{"runs": [{"text": "..."}, ...]}`。
fn renderer_text(value: Option<&serde_json::Value>) -> Option<String> {
    let value = value?;
    if let Some(text) = value.get("simpleText").and_then(|v| v.as_str()) {
        let text = normalize_whitespace(text);
        return (!text.is_empty()).then_some(text);
    }
    let runs = value.get("runs")?.as_array()?;
    let joined: String = runs
        .iter()
        .filter_map(|run| run.get("text").and_then(|t| t.as_str()))
        .collect();
    let joined = normalize_whitespace(&joined);
    (!joined.is_empty()).then_some(joined)
}

/// 播放量与发布时间的**原文**放进 `source`。
///
/// 结构化的播放量走 `views`（见 [`youtube_views`]）。原文仍要留：`views` 只认实测到
/// 的形状，解析不了时用户还能从 `source` 看到 YouTube 实际显示的是什么。
fn youtube_source(renderer: &serde_json::Value) -> String {
    let mut parts = vec!["youtube".to_owned()];
    if let Some(views) = renderer_text(renderer.get("viewCountText")) {
        parts.push(views);
    }
    if let Some(age) = renderer_text(renderer.get("publishedTimeText")) {
        parts.push(age);
    }
    parts.join(" · ")
}

/// 把 `viewCountText` 解析成结构化播放量。
///
/// 实测形状（2026-12-13，`Accept-Language: zh-CN`，18 条 `videoRenderer` 无一例外）：
/// `"1,136次观看"` —— 千分位数字 + 中文「次观看」，全是 `simpleText`，没有 `runs`。
///
/// **其它形状一律回 `None`，不猜**：
/// - `"1.2万次观看"` 这类缩写：把舍入后的值当精确值算增速会失真（两次快照各自舍入，
///   Δ 可能是 0 也可能虚高）。这个形状本轮**没有实测到**，所以解析器不认它。
/// - `"12K views"` 等英文 locale 形状：同样未实测。
///
/// 回 `None` 的代价只是这一条算不出增速（`radar velocity` 会把它归到「无法计算」并说明
/// 原因），比给一个错的数字好。
fn youtube_views(renderer: &serde_json::Value) -> Option<u64> {
    let text = renderer_text(renderer.get("viewCountText"))?;
    let digits = text.strip_suffix("次观看")?;
    if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit() || c == ',') {
        return None;
    }
    // 千分位逗号只能出现在数字之间：`1,,136` / `,136` / `136,` 静默 strip 掉逗号
    // 会得到一个看起来合法的错值。
    if digits.starts_with(',') || digits.ends_with(',') || digits.contains(",,") {
        return None;
    }
    digits.replace(',', "").parse().ok()
}

/// 视频标题不套用 `is_good_title`：那份过滤是为网页导航文案写的，会误杀
/// 含 `function` / `javascript` 这类词的真实编程视频标题。
fn is_youtube_title(text: &str) -> bool {
    let visible = text.chars().filter(|c| !c.is_whitespace()).count();
    visible >= 2 && !text.chars().any(is_private_use)
}

/// 从 GitHub 搜索 API 的 JSON 里抽仓库条目。
///
/// 搜索结果页的 HTML 实测只会抽到 `Filter by` / `45.7k results` 这类 UI 文案，JSON
/// 又不是标签启发式能读的，所以这一路必须专用解析。解析失败一律回空：**不**回落
/// 通用启发式，否则限流错误体里的文案会被当成标题写进 `trends.jsonl`。
///
/// star 数**不**写进 `likes`：它是仓库累计星标、不是单条内容的互动，混进
/// `engagement_score` 会让 `analyze` / `suggest` 的排序整体失真（与 YouTube 播放量
/// 同一处理）。星标与语言写进 `source`。
fn extract_github_search_samples(
    raw: &str,
    platform: &str,
    keyword: &str,
    limit: usize,
) -> Vec<TrendSample> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(raw) else {
        return Vec::new();
    };
    let Some(items) = value.get("items").and_then(|v| v.as_array()) else {
        return Vec::new();
    };

    let mut samples = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for item in items {
        if samples.len() >= limit {
            break;
        }
        let Some(full_name) = item.get("full_name").and_then(|v| v.as_str()) else {
            continue;
        };
        let title = normalize_whitespace(full_name);
        if !is_github_repo_title(&title) || seen.contains(&title) {
            continue;
        }
        seen.push(title.clone());
        samples.push(TrendSample {
            platform: platform.to_owned(),
            keyword: keyword.to_owned(),
            title,
            url: item
                .get("html_url")
                .and_then(|v| v.as_str())
                .map(str::to_owned),
            author: item
                .get("owner")
                .and_then(|owner| owner.get("login"))
                .and_then(|v| v.as_str())
                .map(str::to_owned),
            likes: None,
            collects: None,
            comments: None,
            views: None,
            followers: None,
            account_read_base: None,
            source: github_search_source(item),
            captured_at: None,
        });
    }
    samples
}

/// 星标与语言没有对应字段，放进 `source` 而不是 `likes`。
fn github_search_source(item: &serde_json::Value) -> String {
    let mut parts = vec!["github-search".to_owned()];
    if let Some(stars) = item.get("stargazers_count").and_then(|v| v.as_u64()) {
        parts.push(format!("★ {stars}"));
    }
    if let Some(language) = item.get("language").and_then(|v| v.as_str()) {
        let language = normalize_whitespace(language);
        if !language.is_empty() {
            parts.push(language);
        }
    }
    parts.join(" · ")
}

/// 仓库全名不套用 `is_good_title`：那份过滤是为网页导航文案写的，6 字符下限会误杀
/// `go/go` 这类短仓库名。API 返回的 `full_name` 里不会有导航文案，只需要挡空值与
/// 图标字体私有区码点。
fn is_github_repo_title(text: &str) -> bool {
    !text.is_empty() && !text.chars().any(is_private_use)
}

pub(crate) fn extract_from_snapshot(snapshot: &str) -> Vec<String> {
    let mut titles = Vec::new();
    for line in snapshot.lines() {
        let trimmed = line.trim();
        for prefix in &["- link \"", "- heading \"", "  - link \"", "  - heading \""] {
            if let Some(rest) = trimmed.strip_prefix(prefix)
                && let Some(end) = rest.find('"')
            {
                let text = normalize_whitespace(&rest[..end]);
                if is_good_title(&text) {
                    titles.push(text);
                }
            }
        }
    }
    titles
}

pub(crate) fn extract_from_html(html: &str) -> Vec<String> {
    let mut titles = Vec::new();

    let text = {
        let mut s = html.to_owned();
        while let (Some(a), Some(b)) = (s.find("<script"), s.find("</script>")) {
            if a < b {
                s = format!("{}{}", &s[..a], &s[b + 9..]);
            } else {
                break;
            }
        }
        s
    };

    let tag_re_patterns = ["<h2", "<h3", "<a "];
    for &tag in &tag_re_patterns {
        // 交给 `match_indices` 保证前进，不要自己算游标：三个 needle 都是 3 字节，同一个
        // needle 不可能在前一次命中的 +1 / +2 处再次开始，所以「跳过整个 needle」与原来
        // 的「只前进 1 字节」取到完全相同的下标集合。手算游标那版在变异测试里留下两类死
        // 循环（`pos + start` 乘回去、`abs_start + 1` 减回去都会让扫描回退振荡），那种变异
        // 体只会记成 Timeout，看不出是哪一行没前进。
        for (abs_start, _) in text.match_indices(tag) {
            let Some(gt) = text[abs_start..].find('>') else {
                break;
            };
            let content_start = abs_start + gt + 1;
            let close_tag = format!("</{}", tag[1..].trim_end_matches(' '));
            let content_end = text[content_start..]
                .find(close_tag.as_str())
                .map(|i| content_start + i)
                .unwrap_or_else(|| {
                    // No closing tag anywhere after the opening one (truncated
                    // page, uppercase `</H2>`, sloppy markup). Fall back to a
                    // bounded window, but snap it down to a char boundary: the
                    // raw `+200` used to land inside a CJK glyph (3 bytes) and
                    // panic on slicing.
                    floor_char_boundary(
                        &text,
                        content_start,
                        content_start + 200.min(text.len() - content_start),
                    )
                });

            if content_end > content_start {
                let inner = &text[content_start..content_end];
                let plain = normalize_whitespace(&strip_html_tags(inner));
                if is_good_title(&plain) {
                    titles.push(plain);
                }
            }
        }
    }

    let mut seen = std::collections::HashSet::new();
    titles.retain(|t| seen.insert(t.clone()));
    titles
}

/// Largest char boundary of `text` within `start..=end`.
///
/// Scraped pages are arbitrary UTF-8, so a byte offset computed as
/// `content_start + N` is not guaranteed to be a char boundary: CJK glyphs are
/// 3 bytes and emoji are 4. `str::floor_char_boundary` would express this
/// directly, but it only stabilized in Rust 1.91 while this crate's MSRV is
/// 1.88, so the boundary is walked back explicitly (at most 3 steps).
fn floor_char_boundary(text: &str, start: usize, end: usize) -> usize {
    let mut end = end.min(text.len());
    // UTF-8 一个码点最多 4 字节，往回走最多 3 步必定落到边界，所以循环上界写死成 3。
    // 不用 `while end > start && !is_char_boundary(end)`：那个形状下「把 `end -= 1` 改成
    // `end /= 1`」是一个不动 end 的死循环，只能被记成 Timeout。有界之后，不前进的改法
    // 会返回非边界下标，调用方切片立刻 panic —— 看得见、也定位得到。
    for _ in 0..3 {
        if end <= start || text.is_char_boundary(end) {
            break;
        }
        end -= 1;
    }
    end
}

pub(crate) fn strip_html_tags(html: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for ch in html.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            c if !in_tag => out.push(c),
            _ => {}
        }
    }
    decode_entities(&out)
}

/// Longest entity body worth decoding (`&#1114111;` is 8 chars after `&`).
const MAX_ENTITY_LEN: usize = 10;

/// Decode the HTML entities a scraped page realistically contains, in one pass.
///
/// The previous chained `replace` calls decoded twice (`&amp;lt;` collapsed to
/// `<`) and ignored numeric references entirely, so icon-font codepoints such as
/// `&#xe9c0;` survived as literal text and were stored as "titles".
pub(crate) fn decode_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let tail = &rest[amp..];
        if let Some(semi) = tail.find(';').filter(|semi| *semi <= MAX_ENTITY_LEN)
            && let Some(ch) = decode_one_entity(&tail[1..semi])
        {
            out.push(ch);
            rest = &tail[semi + 1..];
        } else {
            out.push('&');
            rest = &tail[1..];
        }
    }
    out.push_str(rest);
    out
}

fn decode_one_entity(body: &str) -> Option<char> {
    match body {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "nbsp" => Some(' '),
        "quot" => Some('"'),
        "apos" => Some('\''),
        _ => {
            let digits = body.strip_prefix('#')?;
            let code = match digits
                .strip_prefix('x')
                .or_else(|| digits.strip_prefix('X'))
            {
                Some(hex) if !hex.is_empty() && hex.chars().all(|c| c.is_ascii_hexdigit()) => {
                    u32::from_str_radix(hex, 16).ok()?
                }
                None if !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) => {
                    digits.parse::<u32>().ok()?
                }
                _ => return None,
            };
            // Surrogates and out-of-range code points stay literal instead of panicking.
            char::from_u32(code)
        }
    }
}

/// Collapse every whitespace run into a single space and trim the ends.
///
/// List pages put markup between the halves of one title (GitHub Trending's
/// `<h2>` is `owner /` + newline + `repo`), so the raw inner text carries
/// newlines that would otherwise be stored verbatim in `trends.jsonl`.
pub(crate) fn normalize_whitespace(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut pending_space = false;
    for ch in s.chars() {
        if ch.is_whitespace() {
            pending_space = !out.is_empty();
        } else {
            if pending_space {
                out.push(' ');
                pending_space = false;
            }
            out.push(ch);
        }
    }
    out
}

/// RSS / Atom feeds keep their entries in `<item>` / `<entry>` blocks.
pub(crate) fn looks_like_feed(raw: &str) -> bool {
    let lower = raw.to_ascii_lowercase();
    lower.contains("<rss")
        || lower.contains("<feed")
        || lower.contains("<item>")
        || lower.contains("<entry>")
}

/// Titles of every `<item>` / `<entry>` in an RSS or Atom document.
///
/// The channel-level `<title>` is deliberately not collected: it names the feed
/// ("Google Trends"), not a topic.
pub(crate) fn extract_from_feed(raw: &str) -> Vec<String> {
    let mut titles = Vec::new();
    for (name, close) in [("item", "</item>"), ("entry", "</entry>")] {
        let mut from = 0;
        while let Some(start) = find_open_tag(raw, name, from) {
            let block_end = raw[start..]
                .find(close)
                .map(|i| start + i)
                .unwrap_or(raw.len());
            if let Some(title) = first_tag_text(&raw[start..block_end], "title") {
                let title = normalize_whitespace(&title);
                if is_good_title(&title) {
                    titles.push(title);
                }
            }
            // 扫描必须保证前进：正常路径上 block_end >= start >= from，所以
            // `block_end + close.len()` 恒大于 from，max 是空转。写出来是为了让
            // 「前进量算错」（find_open_tag 不再尊重 from 时会发生）表现成可断言的
            // 错误结果，而不是原地打转的死循环——死循环在变异测试里只能记成 Timeout。
            from = (block_end + close.len()).max(from + 1).min(raw.len());
            if from >= raw.len() {
                break;
            }
        }
    }
    titles
}

/// Byte offset of the next `<name` opening tag at or after `from`.
///
/// `<item` must be followed by `>`, `/` or whitespace, so `itemprop="name"` in
/// an ordinary HTML page is never mistaken for an RSS entry.
fn find_open_tag(haystack: &str, name: &str, from: usize) -> Option<usize> {
    let needle = format!("<{name}");
    let mut pos = from.min(haystack.len());
    while pos < haystack.len() {
        let idx = haystack[pos..].find(&needle)? + pos;
        let boundary = match haystack[idx + needle.len()..].chars().next() {
            Some('>') | Some('/') => true,
            Some(c) => c.is_whitespace(),
            None => false,
        };
        if boundary {
            return Some(idx);
        }
        pos = idx + needle.len();
    }
    None
}

/// Inner text of the first `<name>…</name>` in `block`, CDATA and tags
/// resolved; `None` when the tag is absent or never closed.
fn first_tag_text(block: &str, name: &str) -> Option<String> {
    let start = find_open_tag(block, name, 0)?;
    let gt = block[start..].find('>')? + start;
    let content_start = gt + 1;
    let close = format!("</{name}>");
    let content_end = block[content_start..].find(&close)? + content_start;
    let inner = block[content_start..content_end].trim();
    let inner = inner
        .strip_prefix("<![CDATA[")
        .and_then(|rest| rest.strip_suffix("]]>"))
        .unwrap_or(inner);
    Some(strip_html_tags(inner))
}

/// Valid title char count range — shorter is likely nav text, longer is likely body copy.
const TITLE_MIN_CHARS: usize = 6;
const TITLE_MAX_CHARS: usize = 80;
const TITLE_MIN_VISIBLE_CHARS: usize = 4;

pub(crate) fn is_good_title(text: &str) -> bool {
    let char_count = text.chars().count();
    if !(TITLE_MIN_CHARS..=TITLE_MAX_CHARS).contains(&char_count) {
        return false;
    }
    if text.chars().filter(|c| !c.is_whitespace()).count() < TITLE_MIN_VISIBLE_CHARS {
        return false;
    }
    // 图标字体（私有区码点）在解码前是 `&#xe9c0;`，解码后仍不是文字。
    if text.chars().any(is_private_use) {
        return false;
    }
    // 榜单页用日期做分组标题（「12月12日」），它不是选题。
    if looks_like_date(text) {
        return false;
    }
    if is_nav_label(text) {
        return false;
    }
    let lower = text.to_lowercase();
    let nav_words = [
        "javascript",
        "function",
        "var ",
        "onclick",
        "copyright",
        "©",
    ];
    !nav_words.iter().any(|w| lower.contains(w))
}

fn is_private_use(c: char) -> bool {
    matches!(c as u32, 0xE000..=0xF8FF | 0xF0000..=0xFFFFD | 0x100000..=0x10FFFD)
}

/// True for date-shaped group headings: only digits and date separators.
fn looks_like_date(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.chars().count() > 12 {
        return false;
    }
    let mut has_digit = false;
    for ch in trimmed.chars() {
        match ch {
            '0'..='9' => has_digit = true,
            '年' | '月' | '日' | '-' | '/' | '.' | ':' | ' ' => {}
            _ => return false,
        }
    }
    has_digit
}

/// Whole-label matches only: a real title may well contain 「更多」 or 「首页」.
fn is_nav_label(text: &str) -> bool {
    const NAV_LABELS: &[&str] = &[
        "navigation menu",
        "footer navigation",
        "更多",
        "更多作品推荐",
        "首页",
        "登录",
        "注册",
    ];
    let lower = text.trim().to_lowercase();
    NAV_LABELS.iter().any(|label| lower == *label)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_helpers::temp_root;

    /// Baseline: well-formed Chinese headings keep being extracted.
    #[test]
    fn extract_from_html_parses_closed_chinese_headings() {
        let html = "<html><body><h2>中文标题测试样例</h2><h3>第二个中文标题样例</h3></body></html>";

        let titles = extract_from_html(html);

        assert!(
            titles.contains(&"中文标题测试样例".to_owned()),
            "{titles:?}"
        );
        assert!(
            titles.contains(&"第二个中文标题样例".to_owned()),
            "{titles:?}"
        );
    }

    /// Regression: a heading with no closing tag used to slice the page at a
    /// fixed `content_start + 200` byte offset and panic inside a CJK glyph
    /// (`end byte index 204 is not a char boundary`).
    #[test]
    fn extract_from_html_does_not_panic_when_close_tag_is_missing() {
        // 4 + 12 * 18 = 220 bytes, so the 200-byte window lands at byte 204,
        // in the middle of the 3-byte glyph starting at 202.
        let html = format!("<h2>{}", "中文标题内容".repeat(12));

        let titles = extract_from_html(&html);

        // 断言精确内容而不是「够长」：窗口宽度写成 `text.len() + content_start` 与
        // `text.len() - content_start` 等价（min 取 200），但写成 `text.len() / content_start`
        // 只有 55 字节 → 截成 3 组。只断言 `chars().count() > 6` 的话，3 组也能过关。
        assert_eq!(titles, vec!["中文标题内容".repeat(11)]);
    }

    /// Same fallback, different trigger: the closing tag exists but is
    /// uppercase while the search is case-sensitive.
    #[test]
    fn extract_from_html_handles_uppercase_close_tag_without_panicking() {
        let html = format!("<h2>{}</H2>", "中文标题内容".repeat(12));

        let titles = extract_from_html(&html);

        assert_eq!(titles.len(), 1, "{titles:?}");
    }

    /// 4-byte emoji must not break the same window.
    #[test]
    fn extract_from_html_does_not_panic_with_emoji_fallback() {
        let html = format!("<h2>{}", "🎉表情测试".repeat(20));

        let titles = extract_from_html(&html);

        assert_eq!(titles.len(), 1, "{titles:?}");
        assert!(titles[0].contains('🎉'), "{titles:?}");
    }

    /// Text inside `<script>` is removed before tag scanning, so fake headings
    /// there must never reach the sample list.
    #[test]
    fn extract_from_html_skips_script_contents() {
        let html = concat!(
            r#"<script>var s = "<a href='/x'>脚本里的假中文标题内容</a>";</script>"#,
            "<h3>这是真正的中文标题内容</h3>"
        );

        let titles = extract_from_html(html);

        assert_eq!(titles, vec!["这是真正的中文标题内容".to_owned()]);
    }

    /// The same title matched twice is stored once.
    #[test]
    fn extract_from_html_dedupes_repeated_titles() {
        let html = "<h3>重复出现的中文标题</h3><h3>重复出现的中文标题</h3>";

        let titles = extract_from_html(html);

        assert_eq!(titles, vec!["重复出现的中文标题".to_owned()]);
    }

    /// Plain text has no headings and must not panic.
    #[test]
    fn extract_from_html_returns_empty_without_tags() {
        assert!(extract_from_html("纯文本没有标签也没有标题").is_empty());
    }

    /// 榜单页的 `<h2>` 常把一个标题拆成两半（GitHub Trending 是 `owner /` + 换行
    /// + `repo`），不折叠就会把换行原样存进 trends.jsonl。
    #[test]
    fn extract_from_html_collapses_whitespace_inside_a_heading() {
        let html = "<h2>mksglu /\n\n      context-mode</h2>";

        assert_eq!(
            extract_from_html(html),
            vec!["mksglu / context-mode".to_owned()]
        );
    }

    /// 数字实体此前完全不解码：图标字体的 `&#xe9c0;` 会原样存成「标题」。
    #[test]
    fn decode_entities_handles_numeric_refs_without_double_decoding() {
        assert_eq!(decode_entities("更多&#xe9c0;"), "更多\u{e9c0}");
        assert_eq!(decode_entities("&#x1F600; 表情"), "😀 表情");
        assert_eq!(decode_entities("&quot;a&quot; &#39;b&#39;"), "\"a\" 'b'");
        // 单趟解码：`&amp;lt;` 只解一层，不能变成 `<`。
        assert_eq!(decode_entities("&amp;lt;"), "&lt;");
        // 非法码点与未闭合实体保持原样，不能 panic。
        assert_eq!(
            decode_entities("&#xD800; &notanentity; &"),
            "&#xD800; &notanentity; &"
        );
    }

    #[test]
    fn normalize_whitespace_trims_and_collapses_runs() {
        assert_eq!(normalize_whitespace("  a \n\t b  "), "a b");
        assert_eq!(normalize_whitespace("   "), "");
        assert_eq!(normalize_whitespace("中文 标题"), "中文 标题");
    }

    /// YouTube 搜索页是客户端渲染的：真实条目在 `ytInitialData` 的
    /// `videoRenderer` 里，通用标签启发式只会抽到页脚文案。
    #[test]
    fn extract_samples_reads_youtube_results_from_embedded_json() {
        let raw = r#"<html><body><div>YouTube 的运作方式</div>
<script>var ytInitialData = {"contents":{"sectionListRenderer":{"contents":[{"itemSectionRenderer":{"contents":[
{"videoRenderer":{"videoId":"aaaaaaaaaaa","title":{"runs":[{"text":"Rust CLI 入门教程"}]},"ownerText":{"runs":[{"text":"某频道"}]},"viewCountText":{"simpleText":"1.2万次观看"},"publishedTimeText":{"simpleText":"3 天前"}}},
{"videoRenderer":{"videoId":"bbbbbbbbbbb","title":{"runs":[{"text":"标题里有 } 和 \" 的视频"}]},"ownerText":{"runs":[{"text":"另一个频道"}]}}},
{"videoRenderer":{"videoId":"aaaaaaaaaaa","title":{"runs":[{"text":"重复条目"}]}}}
]}}]}}}};
</script></body></html>"#;

        let samples = extract_samples(raw, "youtube", "rust cli", 5);

        assert_eq!(samples.len(), 2, "同 videoId 只留一条: {samples:?}");
        assert_eq!(samples[0].title, "Rust CLI 入门教程");
        assert_eq!(
            samples[0].url.as_deref(),
            Some("https://www.youtube.com/watch?v=aaaaaaaaaaa")
        );
        assert_eq!(samples[0].author.as_deref(), Some("某频道"));
        assert_eq!(samples[0].source, "youtube · 1.2万次观看 · 3 天前");
        assert_eq!(samples[0].likes, None, "播放量不是点赞，不能污染加权");
        assert_eq!(
            samples[0].views, None,
            "缩写形状本轮未实测，解析器不认，不能当精确值用"
        );
        assert_eq!(samples[1].title, "标题里有 } 和 \" 的视频");
        assert_eq!(samples[1].source, "youtube");
        assert_eq!(samples[1].views, None, "没有 viewCountText 就是 None");
    }

    /// 实测形状（2026-12-13 zh-CN）：全数字 + 千分位 + 「次观看」。
    #[test]
    fn youtube_views_parses_the_measured_shape() {
        for (text, expected) in [
            ("1,136次观看", 1136u64),
            ("121次观看", 121),
            ("170,933次观看", 170_933),
            ("0次观看", 0),
        ] {
            let renderer = serde_json::json!({"viewCountText": {"simpleText": text}});
            assert_eq!(youtube_views(&renderer), Some(expected), "{text}");
        }
    }

    /// 认不出的形状一律 None：缩写、英文 locale、畸形千分位、空值。
    ///
    /// `+12次观看` 这两条不是凑数：`u64::from_str` 接受前导 `+`（实测 `"+12".parse::<u64>()`
    /// == `Ok(12)`），所以「只由数字和逗号组成」这道前置判断是唯一的闸门——把它放宽成
    /// 「空串**且**含非法字符才拒」（变异测试抓到过这个改法），带符号的文本就会被当成
    /// 精确播放量写进 `views`，增速随之失真。
    #[test]
    fn youtube_views_rejects_shapes_it_was_not_measured_on() {
        for text in [
            "1.2万次观看",
            "3.5亿次观看",
            "12K views",
            "1.2K次观看",
            "次观看",
            "1,,136次观看",
            ",136次观看",
            "136,次观看",
            "1,136 次观看",
            "观看",
            "+12次观看",
            "+1,136次观看",
        ] {
            let renderer = serde_json::json!({"viewCountText": {"simpleText": text}});
            assert_eq!(youtube_views(&renderer), None, "{text} 不该被当成精确值");
        }
        // 缺字段、runs 里拼不出后缀也一样。
        assert_eq!(youtube_views(&serde_json::json!({})), None);
        assert_eq!(
            youtube_views(&serde_json::json!({"viewCountText": {"runs": [{"text": "1,136"}]}})),
            None,
            "runs 形式本轮未实测"
        );
    }

    /// 找不到内嵌 JSON 时必须回空，不能回落到通用启发式去抽页脚文案。
    #[test]
    fn extract_samples_returns_nothing_without_youtube_json() {
        let raw = "<html><body>YouTube 的运作方式</body></html>";

        assert!(extract_samples(raw, "youtube", "rust", 5).is_empty());
        assert!(extract_samples(raw, "yt", "rust", 5).is_empty());
        assert!(extract_samples(raw, "油管", "rust", 5).is_empty());
    }

    #[test]
    fn default_search_url_maps_youtube_aliases() {
        for alias in ["youtube", "yt", "油管"] {
            assert_eq!(
                default_search_url(alias, "rust cli"),
                "https://www.youtube.com/results?search_query=rust%20cli"
            );
        }
    }

    /// `--count` 对专用解析同样生效；缺 videoId 或标题为空的条目直接跳过。
    #[test]
    fn extract_samples_respects_limit_and_skips_incomplete_youtube_entries() {
        let raw = r#"var ytInitialData = {"contents":[
{"videoRenderer":{"videoId":"ccccccccccc","title":{"simpleText":"第一条"}}},
{"videoRenderer":{"title":{"simpleText":"没有 videoId"}}},
{"videoRenderer":{"videoId":"ddddddddddd","title":{"simpleText":"  "}}},
{"videoRenderer":{"videoId":"eeeeeeeeeee","title":{"simpleText":"第二条"}}}
]};"#;

        let samples = extract_samples(raw, "youtube", "rust", 1);
        assert_eq!(samples.len(), 1, "limit=1 只留一条");
        assert_eq!(samples[0].title, "第一条");

        let all = extract_samples(raw, "youtube", "rust", 10);
        assert_eq!(all.len(), 2, "缺 videoId 与空标题被跳过: {all:?}");
        assert_eq!(all[1].title, "第二条");
    }

    #[test]
    fn is_good_title_rejects_icon_font_dates_and_nav_labels() {
        assert!(!is_good_title("更多作品推荐\u{e9c0}"), "图标字体不是标题");
        assert!(!is_good_title("12月12日"), "纯日期是分组标题");
        assert!(!is_good_title("2026-12-12"), "纯日期");
        assert!(!is_good_title("Navigation Menu"), "导航");
        assert!(!is_good_title("更多作品推荐"), "导航");
        assert!(
            is_good_title("2026 年度总结：三个复盘"),
            "含数字的真标题要保留"
        );
    }

    /// RSS / Atom：`<item>` / `<entry>` 里的 `<title>`，CDATA 与实体都要解开。
    #[test]
    fn extract_from_feed_reads_rss_items_and_atom_entries() {
        let rss = r#"<rss><channel><title>Google Trends</title>
            <item><title>某地突发新闻标题</title></item>
            <item><title><![CDATA[带 CDATA 的条目标题]]></title></item>
            <item><title>短</title></item>
            </channel></rss>"#;

        assert_eq!(
            extract_from_feed(rss),
            vec![
                "某地突发新闻标题".to_owned(),
                "带 CDATA 的条目标题".to_owned()
            ]
        );

        let atom = "<feed><entry><title>Atom 条目标题</title></entry></feed>";
        assert_eq!(extract_from_feed(atom), vec!["Atom 条目标题".to_owned()]);
    }

    /// 频道级 `<title>` 不是选题；普通 HTML 里的 `itemprop` 也不能当成条目。
    #[test]
    fn extract_from_feed_skips_channel_title_and_itemprop() {
        let rss = "<rss><channel><title>频道名</title>\
                   <item><title>真正的条目标题</title></item></channel></rss>";
        assert_eq!(extract_from_feed(rss), vec!["真正的条目标题".to_owned()]);

        let html = r#"<div itemprop="name">页面标题</div>"#;
        assert!(!looks_like_feed(html));
        assert!(extract_from_feed(html).is_empty());
    }

    #[test]
    fn looks_like_feed_detects_rss_and_atom_but_not_html() {
        assert!(looks_like_feed(
            "<rss version=\"2.0\"><channel></channel></rss>"
        ));
        assert!(looks_like_feed(
            "<feed xmlns=\"http://www.w3.org/2005/Atom\"></feed>"
        ));
        assert!(!looks_like_feed("<html><body><h2>标题</h2></body></html>"));
    }

    /// 榜单型平台没有关键词搜索页，URL 固定；`--keyword` 只作为样本标签。
    #[test]
    fn default_search_url_maps_list_platforms() {
        assert_eq!(default_search_url("aihot", "AI"), "https://aihot.news/");
        assert_eq!(
            default_search_url("github-trending", "AI"),
            "https://github.com/trending"
        );
        assert_eq!(
            default_search_url("google-trends", "AI"),
            "https://trends.google.com/trending/rss?geo=US"
        );
        // 关键词搜索型平台不受影响。
        assert!(default_search_url("wechat", "AI 写作").contains("weixin.sogou.com"));
    }

    /// feed 优先于 HTML 启发式：`extract_samples` 要把 RSS 条目存成样本。
    #[test]
    fn extract_samples_prefers_feed_titles() {
        let rss = "<rss><channel><item><title>RSS 里的条目标题</title></item></channel></rss>";

        let samples = extract_samples(rss, "google-trends", "AI", 5);

        assert_eq!(samples.len(), 1);
        assert_eq!(samples[0].title, "RSS 里的条目标题");
        assert_eq!(samples[0].platform, "google-trends");
    }

    /// curl 的 `-w '\n%{http_code}'` 尾行必须被剥掉，否则 `403` 会被当成页面文本。
    #[test]
    fn split_curl_status_separates_the_trailing_status_line() {
        let (body, status) = split_curl_status("<html><body>标题</body></html>\n403");
        assert_eq!(body, "<html><body>标题</body></html>");
        assert_eq!(status, Some(403));

        let (body, status) = split_curl_status("<rss></rss>\n200");
        assert_eq!(body, "<rss></rss>");
        assert_eq!(status, Some(200));
    }

    /// 尾行不是裸三位数字时不能乱拆：playwright snapshot / 无 `-w` 的输出都是这样。
    #[test]
    fn split_curl_status_keeps_the_body_when_there_is_no_status_line() {
        let (body, status) = split_curl_status("- heading \"标题\" [ref=e1]");
        assert_eq!(body, "- heading \"标题\" [ref=e1]");
        assert_eq!(status, None);

        let (body, status) = split_curl_status("<p>正文</p>\n不是状态码");
        assert_eq!(body, "<p>正文</p>\n不是状态码");
        assert_eq!(status, None);
    }

    /// 0 样本 + 4xx 必须说清是「被拦住」，否则用户会以为站点没内容。
    #[test]
    fn zero_sample_message_names_a_blocking_status() {
        let msg = zero_sample_message("https://xbangdan.com/", Some(403), "curl");
        assert!(msg.contains("(HTTP 403)"), "{msg}");
        assert!(msg.contains("反爬"), "{msg}");
        assert!(msg.contains("--url"), "{msg}");
        assert!(msg.contains("via curl"), "{msg}");
    }

    /// 2xx / 无状态码（playwright）只给原来的 tip，不编造原因。
    #[test]
    fn zero_sample_message_keeps_the_plain_tip_without_an_error_status() {
        let ok = zero_sample_message("https://newsnow.busiyi.world/", Some(200), "curl");
        assert!(ok.contains("(HTTP 200)"), "{ok}");
        assert!(!ok.contains("反爬"), "{ok}");
        assert!(ok.contains("--url"), "{ok}");

        let none = zero_sample_message("https://example.com/", None, "playwright-cli");
        assert!(!none.contains("HTTP"), "{none}");
        assert!(none.contains("--url"), "{none}");
        // 没有状态码时，「哪个后端」是唯一能告诉用户页面怎么来的信息。
        assert!(none.contains("via playwright-cli"), "{none}");
    }

    // ── 回退：会话、超时与 attempts 轨迹 ──────────────────────────────────────
    //
    // 借鉴 Agent-Reach（MIT）`runtime/dispatch.py`：每个后端的结论都留在
    // `attempts` 里，「so the fallback is auditable」；多个后端都失败时
    // `_pick_error` 选「a real error beats 'not installed'」而不是 `errors[0]`。

    static SNAPSHOT_FAIL_CALLS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

    fn record(calls: &std::sync::Mutex<Vec<String>>, program: &str, args: &[&str]) {
        calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(format!("{program} {}", args.join(" ")));
    }

    /// open 成功、snapshot 启动失败（对应旧代码的 `output().ok()?` 早退）。
    fn runner_snapshot_fails(program: &str, args: &[&str], _timeout: Duration) -> CommandRun {
        record(&SNAPSHOT_FAIL_CALLS, program, args);
        match args.first().copied() {
            Some("open") => CommandRun {
                success: true,
                ..CommandRun::default()
            },
            Some("snapshot") => CommandRun {
                missing: true,
                ..CommandRun::default()
            },
            _ => CommandRun {
                success: true,
                ..CommandRun::default()
            },
        }
    }

    /// 回归：`snapshot` 失败时旧代码用 `?` 早退，`close` 那一行根本执行不到——
    /// 每次失败泄漏一个开着的 headless 会话（`playwright-cli` 用的是持久会话，
    /// 不靠进程退出回收）。
    #[test]
    fn playwright_session_is_closed_even_when_the_snapshot_fails() {
        SNAPSHOT_FAIL_CALLS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();

        let attempt = try_playwright_cli_with("https://example.com/", runner_snapshot_fails);

        assert!(matches!(attempt, PlaywrightAttempt::Failed(_)));
        let calls = SNAPSHOT_FAIL_CALLS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        assert!(
            calls.iter().any(|call| call.contains("close")),
            "会话泄漏，close 没执行：{calls:?}"
        );
    }

    static OPEN_FAIL_CALLS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

    fn runner_open_fails(program: &str, args: &[&str], _timeout: Duration) -> CommandRun {
        record(&OPEN_FAIL_CALLS, program, args);
        CommandRun {
            success: false,
            stderr: "boom".to_owned(),
            ..CommandRun::default()
        }
    }

    /// open 都没成功就没有会话可关；反过来对不存在的会话发 `close` 是噪声。
    #[test]
    fn playwright_is_not_closed_when_open_never_succeeded() {
        OPEN_FAIL_CALLS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();

        let attempt = try_playwright_cli_with("https://example.com/", runner_open_fails);

        let PlaywrightAttempt::Failed(reason) = attempt else {
            panic!("open 失败必须报失败");
        };
        assert!(reason.contains("open"), "{reason}");
        let calls = OPEN_FAIL_CALLS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        assert!(
            !calls.iter().any(|call| call.contains("close")),
            "没有会话却发了 close：{calls:?}"
        );
    }

    static MISSING_CALLS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

    fn runner_missing(program: &str, args: &[&str], _timeout: Duration) -> CommandRun {
        record(&MISSING_CALLS, program, args);
        CommandRun {
            missing: true,
            ..CommandRun::default()
        }
    }

    /// 「没装」和「真失败」必须在轨迹里分得开：Agent-Reach 的 `_pick_error` 就是
    /// 「a real error beats 'not installed'」，两者塌成同一个 `None` 就没得选了。
    #[test]
    fn a_missing_binary_and_a_real_failure_read_differently() {
        MISSING_CALLS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        let PlaywrightAttempt::Failed(missing) =
            try_playwright_cli_with("https://example.com/", runner_missing)
        else {
            panic!("没装也要报失败");
        };
        assert!(missing.contains("PATH"), "{missing}");

        let PlaywrightAttempt::Failed(real) =
            try_playwright_cli_with("https://example.com/", runner_open_fails)
        else {
            panic!("open 失败要报失败");
        };
        assert_ne!(missing, real, "两种失败不能塌成同一句");
    }

    /// 找不到二进制要说成「没装」，不能说成「超时」或「执行失败」。
    #[test]
    fn a_missing_binary_is_reported_as_missing() {
        let run = run_command("moonpub-no-such-binary-xyz", &[], Duration::from_secs(2));

        assert!(run.missing, "{run:?}");
        assert!(!run.timed_out, "{run:?}");
        assert!(!run.success, "{run:?}");
    }

    /// 卡住的子进程必须在时限处被 kill，而不是把整条 `radar scrape` 永久挂住。
    #[cfg(unix)]
    #[test]
    fn a_hung_command_is_killed_at_the_deadline() {
        let started = Instant::now();

        let run = run_command("sleep", &["5"], Duration::from_millis(300));

        assert!(run.timed_out, "{run:?}");
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "超时没生效，等了 {:?}",
            started.elapsed()
        );
    }

    /// 输出远大于管道缓冲时不边跑边读就会死锁：子进程卡在写上，我们以为它超时。
    #[cfg(unix)]
    #[test]
    fn a_chatty_command_does_not_deadlock_on_a_full_pipe() {
        let run = run_command(
            "sh",
            &["-c", "yes abcdefghij | head -c 300000"],
            Duration::from_secs(10),
        );

        assert!(!run.timed_out, "管道被写满后子进程卡住了：{run:?}");
        assert!(run.success, "{run:?}");
        assert!(
            run.stdout.len() >= 300_000,
            "只读到 {} 字节",
            run.stdout.len()
        );
    }

    /// 两个后端都失败时，每一个原因都要摆出来——只报最后一个会把 playwright 的
    /// 真实失败吞掉，用户只会看到「curl failed」，去查错的那条路。
    #[cfg(unix)]
    #[test]
    fn a_total_failure_reports_every_backend_it_tried() {
        let error = fetch_page_with_status_using("http://127.0.0.1:1/", runner_missing)
            .expect_err("两个后端都得失败");

        let message = error.to_string();
        assert!(message.contains("attempts"), "{message}");
        assert!(message.contains("playwright-cli"), "{message}");
        assert!(message.contains("curl"), "{message}");
    }

    /// 成功时也要能说出来自哪个后端——不然用户不知道页面是浏览器渲染的还是
    /// curl 拉的，两者对 SPA 的结果差得很远。
    #[test]
    fn a_successful_attempt_names_the_backend_that_served_the_page() {
        static CALLS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

        fn runner_ok(program: &str, args: &[&str], _timeout: Duration) -> CommandRun {
            record(&CALLS, program, args);
            match args.first().copied() {
                Some("snapshot") => CommandRun {
                    success: true,
                    stdout: "- heading \"标题\" [ref=e1]".to_owned(),
                    ..CommandRun::default()
                },
                _ => CommandRun {
                    success: true,
                    ..CommandRun::default()
                },
            }
        }

        let attempt = try_playwright_cli_with("https://example.com/", runner_ok);

        let PlaywrightAttempt::Content(body) = attempt else {
            panic!("snapshot 有内容就要成功");
        };
        assert!(body.contains("[ref="), "{body}");
    }

    /// 抓取链路的接线是可测的：「问哪个 URL」「样本有没有真的落盘」「被拦住时说什么」
    /// 都不需要网络。此前这一段整函数替换成 `Ok("".into())` 都能存活，所以把 fetch
    /// 抽成注入点，只测接线，不假装覆盖了真实抓取。
    #[test]
    fn scrape_radar_asks_the_platform_default_url() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("scrape-default-url")?;
        let asked = std::cell::RefCell::new(Vec::new());

        let msg = scrape_radar_with_fetch(&root, "wechat", "AI 写作", 3, None, |url| {
            asked.borrow_mut().push(url.to_owned());
            Ok(Fetched {
                body: "<p>没有标题的页面</p>".to_owned(),
                status: Some(200),
                backend: "curl",
                attempts: Vec::new(),
            })
        })?;
        let asked = asked.into_inner();

        assert_eq!(asked.len(), 1, "{asked:?}");
        assert!(
            asked[0].starts_with("https://weixin.sogou.com/"),
            "{asked:?}"
        );
        assert!(asked[0].contains("AI%20%E5%86%99%E4%BD%9C"), "{asked:?}");
        assert!(msg.contains("(HTTP 200)"), "{msg}");
        assert!(
            !trend_store_path(&root).exists(),
            "0 样本不该建 store：{}",
            trend_store_path(&root).display()
        );

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    /// `--url` 必须原样生效，不能被平台默认值盖掉；playwright 路径没有状态码，
    /// 所以 0 样本的消息里不能凭空出现 `(HTTP …)`。
    #[test]
    fn scrape_radar_prefers_the_custom_url() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("scrape-custom-url")?;

        let msg = scrape_radar_with_fetch(
            &root,
            "wechat",
            "AI",
            3,
            Some("https://example.com/board"),
            |_| {
                Ok(Fetched {
                    body: "<p>没有标题的页面</p>".to_owned(),
                    status: None,
                    // 没有状态码是 playwright 路径的形状（子进程不回 HTTP 码），
                    // 这里要的就是那条「0 样本的消息里不许凭空出现 (HTTP …)」。
                    backend: "playwright-cli",
                    attempts: Vec::new(),
                })
            },
        )?;

        assert!(msg.contains("https://example.com/board"), "{msg}");
        assert!(!msg.contains("sogou"), "{msg}");
        assert!(!msg.contains("HTTP"), "{msg}");

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    /// 报出去的样本必须真的写进 trends.jsonl，否则「scraped N samples」是假话。
    #[test]
    fn scrape_radar_stores_the_samples_it_reports() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("scrape-store")?;
        let html = "<h2>第一个抓到的中文标题</h2><h2>第二个抓到的中文标题</h2>";

        let msg = scrape_radar_with_fetch(
            &root,
            "wechat",
            "AI",
            3,
            Some("https://example.com/board"),
            |_| {
                Ok(Fetched {
                    body: html.to_owned(),
                    status: Some(200),
                    backend: "curl",
                    attempts: Vec::new(),
                })
            },
        )?;

        assert!(msg.contains("scraped 2 samples"), "{msg}");
        assert!(msg.contains("第一个抓到的中文标题"), "{msg}");
        assert!(
            msg.contains(&trend_store_path(&root).display().to_string()),
            "{msg}"
        );

        let stored = std::fs::read_to_string(trend_store_path(&root))?;
        assert_eq!(stored.lines().count(), 2, "{stored}");
        assert!(stored.contains(r#""platform":"wechat""#), "{stored}");
        assert!(stored.contains(r#""source":"scrape""#), "{stored}");

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    /// 抓取失败要原样上抛，不能退化成「0 样本」这句成功文案。
    #[test]
    fn scrape_radar_propagates_a_fetch_failure() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("scrape-fetch-err")?;

        let err = scrape_radar_with_fetch(
            &root,
            "wechat",
            "AI",
            3,
            Some("https://example.com/board"),
            |_| {
                Err(AppError::PushFailed {
                    message: "curl failed for https://example.com/board".to_owned(),
                    ip_hint: None,
                })
            },
        )
        .unwrap_err();

        assert!(err.to_string().contains("curl failed"), "{err}");
        assert!(!trend_store_path(&root).exists(), "{err}");

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    /// 真实入口这一层唯一确定的失败路径：curl 在发出任何请求之前就拒绝畸形 URL
    /// （exit 3）。它守住 `scrape_radar` 这层薄封装本身，也守住「playwright 缺失时
    /// 回退 curl」的接线；不断言错误文案，因为缺 curl 的机器走的是另一条 AppError。
    #[test]
    fn scrape_radar_fails_before_the_network_on_a_malformed_url()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("scrape-malformed")?;

        assert!(scrape_radar(&root, "wechat", "AI", 1, Some("://")).is_err());
        assert!(!trend_store_path(&root).exists());

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    /// 命名字体实体要逐个真的换掉：少解任意一条，标题里就会留下裸 `&lt;` 这类文本。
    #[test]
    fn decode_entities_resolves_every_named_entity() {
        assert_eq!(decode_entities("&lt;tag&gt;"), "<tag>");
        assert_eq!(decode_entities("&amp;&quot;&apos;"), "&\"'");
        assert_eq!(decode_entities("a&nbsp;b"), "a b");
        // nbsp 归一成单个普通空格：既不能留原样，也不能变成别的字符。
        assert_eq!(decode_entities("a&nbsp;b").chars().count(), 3);
    }

    /// 数值实体守卫的两个合取项都得真的生效：Rust 的 `from_str_radix` / `parse`
    /// 接受 `+12`、`1_2` 这类写法，守卫一旦被放宽（`→ true` 或 `&&`→`||`），
    /// `&#+12;` 就会被解成控制字符，标题里多出看不见的内容，而「这不是合法实体」
    /// 的判断也没人守了。
    #[test]
    fn decode_entities_leaves_malformed_numeric_refs_literal() {
        for s in [
            "&#x+1;", "&#x1_0;", "&#x-1;", "&#xg;", "&#x;", "&#+12;", "&#1_2;", "&#-12;", "&#;",
            "&#٣;",
        ] {
            assert_eq!(decode_entities(s), s, "{s} 不该被解码");
        }
    }

    /// `len() == 3` 与 `all(is_ascii_digit)` 是独立条件：放宽成 `||` 之后，
    /// 正文里的 `1234` 行会被当成状态码剥走，`abc` 行会被剥走但状态码是 None，
    /// 两种都静默改变正文。
    #[test]
    fn split_curl_status_needs_a_bare_three_digit_tail() {
        let (body, status) = split_curl_status("页面\n1234");
        assert_eq!(body, "页面\n1234");
        assert_eq!(status, None);

        let (body, status) = split_curl_status("页面\nabc");
        assert_eq!(body, "页面\nabc");
        assert_eq!(status, None);

        let (body, status) = split_curl_status("页面\n43");
        assert_eq!(body, "页面\n43");
        assert_eq!(status, None);
    }

    /// 四个标记是「任一命中即算 feed」。收紧成 `&&` 后，只有 `<item>` 或只有
    /// `<entry>` 的片段会被当成 HTML，feed 抽取整条路径失效。
    #[test]
    fn looks_like_feed_accepts_each_marker_on_its_own() {
        assert!(looks_like_feed(
            "<item><title>只有 item 标签的片段</title></item>"
        ));
        assert!(looks_like_feed(
            "<entry><title>只有 entry 标签的片段</title></entry>"
        ));
        assert!(looks_like_feed("<FEED><title>大写标签</title></FEED>"));
    }

    /// 没有 `<title>` 的空 item 要跳过，而不是把下一块的起点算负：
    /// `from = block_end - close.len()` 在 `</item>` 落在下标 6 时直接下溢 panic。
    #[test]
    fn extract_from_feed_survives_an_item_without_a_title() {
        let feed = "<item></item><item><title>有标题的条目</title></item>";

        assert_eq!(extract_from_feed(feed), vec!["有标题的条目".to_owned()]);
    }

    /// 名字只是以 `item` 开头的标签（`<itemz>`）不是条目：首候选的边界字符不合格时，
    /// 必须前进到下一个候选。退回去（`pos = idx - needle.len()`）在 idx < needle.len()
    /// 时直接下溢 panic；乘回去（`pos = idx * needle.len()`）会跳过紧随其后的真条目。
    /// 两个变异体都要在**下标非 0** 的候选上才区分得开：idx = 0 时乘法让 pos 归零，
    /// 表现成死循环而不是一错结果。
    #[test]
    fn extract_from_feed_skips_a_tag_prefix_that_is_not_an_item() {
        let feed = "<x><itemz><item><title>真正的条目标题</title></item>";

        assert_eq!(extract_from_feed(feed), vec!["真正的条目标题".to_owned()]);
    }

    /// 12 个字符是「日期分组标题」的上限，这个边界两侧都得测：恰好 12 个仍算日期，
    /// 13 个就不算（带完整时间戳的长标题不能被当成日期丢掉）。
    /// `>` 被换成 `==` / `>=` 后两侧各错一侧，只测一边抓不到。
    #[test]
    fn looks_like_date_stops_at_twelve_chars() {
        assert_eq!("2026/12/13 1".chars().count(), 12);
        assert!(looks_like_date("2026/12/13 1"), "12 个字符仍是日期形状");
        assert!(!looks_like_date("2026/12/13 12"), "13 个字符已经太长");
    }

    /// 不传 `--url` 时，`default_search_url` 就是「问的是哪个站点」的唯一入口。每条
    /// 登记都要钉精确值：`contains` 挡不住「整条 arm 被删后落进 `_` 兜底」——兜底本身就是
    /// 搜狗 URL，删掉 `xiaohongshu` 那条只会静默换站点，一条 `contains("sogou")` 照样绿。
    #[test]
    fn default_search_url_pins_every_registered_platform() {
        let sogou = "https://weixin.sogou.com/weixin?type=2&query=AI";
        assert_eq!(default_search_url("wechat", "AI"), sogou);
        assert_eq!(default_search_url("微信", "AI"), sogou);
        for name in ["xiaohongshu", "xhs", "小红书"] {
            assert_eq!(
                default_search_url(name, "AI"),
                "https://www.xiaohongshu.com/search_result/?keyword=AI",
                "platform = {name}"
            );
        }
        assert_eq!(default_search_url("aihot", "AI"), "https://aihot.news/");
        assert_eq!(
            default_search_url("github", "AI"),
            "https://github.com/trending"
        );
        assert_eq!(
            default_search_url("gtrends", "AI"),
            "https://trends.google.com/trending/rss?geo=US"
        );
        assert_eq!(
            default_search_url("v2ex", "AI"),
            "https://www.v2ex.com/index.xml"
        );
        assert_eq!(
            default_search_url("github-search", "AI"),
            "https://api.github.com/search/repositories?q=AI&per_page=30"
        );
    }

    /// `github` 仍是 trending 榜单：新增的搜索别名不能把它挤掉，关键词也要真的编码。
    #[test]
    fn default_search_url_maps_github_search_aliases_without_hijacking_trending() {
        for alias in ["github-search", "gh-search"] {
            assert_eq!(
                default_search_url(alias, "rust cli"),
                "https://api.github.com/search/repositories?q=rust%20cli&per_page=30",
                "platform = {alias}"
            );
        }
        assert_eq!(
            default_search_url("github", "rust cli"),
            "https://github.com/trending"
        );
        assert_eq!(
            default_search_url("v2ex", "rust cli"),
            "https://www.v2ex.com/index.xml"
        );
    }

    /// 载荷不是 HTML 的平台必须拿原始响应体；HTML 平台继续走 playwright-cli 优先。
    /// `google-trends` 是既有 feed 平台，本轮没动它，所以两边都不列。
    #[test]
    fn requires_raw_body_covers_only_the_feed_and_json_platforms() {
        for platform in ["v2ex", "github-search", "gh-search"] {
            assert!(requires_raw_body(platform), "{platform}");
        }
        for platform in [
            "wechat",
            "xiaohongshu",
            "youtube",
            "aihot",
            "github-trending",
        ] {
            assert!(!requires_raw_body(platform), "{platform}");
        }
    }

    /// V2EX 首页 Atom 走现有 feed 解析：真实条目在 `<entry>` 里，频道级 `<title>`
    /// 不是选题，过短的条目照样被 `is_good_title` 挡掉。
    #[test]
    fn extract_samples_reads_v2ex_atom_entries() {
        let atom = r#"<?xml version="1.0" encoding="utf-8"?>
<feed xmlns="http://www.w3.org/2005/Atom">
<title>V2EX</title>
<entry><title>[分享创造] 厌倦了大型手势软件的厚重与误触</title></entry>
<entry><title>[程序员] 有人试过用 Rust 写浏览器扩展吗</title></entry>
<entry><title>短</title></entry>
</feed>"#;

        let samples = extract_samples(atom, "v2ex", "v2ex", 5);

        assert_eq!(samples.len(), 2, "{samples:?}");
        assert_eq!(
            samples[0].title,
            "[分享创造] 厌倦了大型手势软件的厚重与误触"
        );
        assert_eq!(samples[1].title, "[程序员] 有人试过用 Rust 写浏览器扩展吗");
        assert!(
            !samples.iter().any(|s| s.title == "V2EX"),
            "频道级 title 不是选题: {samples:?}"
        );
        assert_eq!(samples[0].platform, "v2ex");
        assert_eq!(samples[0].source, "scrape");
    }

    /// GitHub 搜索走 API：仓库全名、链接、作者各归各位，星标与语言进 `source`，
    /// 重复与空全名跳过。
    #[test]
    fn extract_samples_reads_github_search_results_from_json() {
        let raw = r#"{"total_count":6,"items":[
{"full_name":"rust-lang/rust","html_url":"https://github.com/rust-lang/rust","owner":{"login":"rust-lang"},"stargazers_count":105000,"language":"Rust"},
{"full_name":"  空白仓库名  ","html_url":"https://github.com/a/b","owner":{"login":"a"}},
{"full_name":"rust-lang/rust","html_url":"https://github.com/rust-lang/rust"},
{"full_name":"","html_url":"https://github.com/empty/empty"},
{"full_name":"图标\ue9c0仓库","html_url":"https://github.com/icon/icon"},
{"name":"没有 full_name 的条目"}
]}"#;

        let samples = extract_samples(raw, "github-search", "rust cli", 10);

        assert_eq!(
            samples.len(),
            2,
            "重复、空全名、图标字体都要跳过: {samples:?}"
        );
        assert_eq!(samples[0].title, "rust-lang/rust");
        assert_eq!(
            samples[0].url.as_deref(),
            Some("https://github.com/rust-lang/rust")
        );
        assert_eq!(samples[0].author.as_deref(), Some("rust-lang"));
        assert_eq!(samples[0].source, "github-search · ★ 105000 · Rust");
        assert_eq!(samples[0].likes, None, "星标不是点赞，不能污染加权");
        assert_eq!(samples[0].collects, None);
        assert_eq!(samples[0].comments, None);
        assert_eq!(samples[1].title, "空白仓库名");
        assert_eq!(
            samples[1].source, "github-search",
            "缺星标与语言时只剩来源名"
        );
    }

    /// `--count` 对专用解析同样生效；`gh-search` 别名与 `github-search` 走同一条路。
    #[test]
    fn extract_samples_respects_limit_for_github_search() {
        let raw = r#"{"items":[
{"full_name":"owner/one"},
{"full_name":"owner/two"},
{"full_name":"owner/three"}
]}"#;

        let one = extract_samples(raw, "github-search", "rust", 1);
        assert_eq!(one.len(), 1, "limit=1 只留一条");
        assert_eq!(one[0].title, "owner/one");

        let all = extract_samples(raw, "gh-search", "rust", 10);
        assert_eq!(all.len(), 3, "{all:?}");
        assert_eq!(all[2].title, "owner/three");
    }

    /// 限流 / 错误体必须回空，不能回落到通用启发式把错误文案当成标题。
    #[test]
    fn extract_samples_returns_nothing_for_a_github_error_body() {
        let rate_limited = r#"{"message":"API rate limit exceeded for 1.2.3.4.","documentation_url":"https://docs.github.com/rest/overview/rate-limits"}"#;
        assert!(extract_samples(rate_limited, "github-search", "rust", 5).is_empty());
        assert!(extract_samples(r#"{"items":"不是数组"}"#, "gh-search", "rust", 5).is_empty());
        assert!(
            extract_samples(
                "<html><h2>不是 JSON 的页面标题</h2></html>",
                "github-search",
                "rust",
                5
            )
            .is_empty(),
            "HTML 不能回落通用启发式"
        );
    }

    /// `TITLE_MIN_VISIBLE_CHARS` 的两侧都要测：非空白字符数恰好等于下限时仍算好标题，
    /// 少一个就不算（整页空白只留下分隔符的伪标题要拒掉）。`<` 换成 `<=` 错前一侧，
    /// 换成 `==` 错后一侧（`3 == 4` 为假，反而把 3 个可见字符放进来）。
    /// 总长要落在 6..=80 里，否则先被长度门禁挡住，根本走不到这一行。
    #[test]
    fn is_good_title_counts_visible_chars_on_both_sides_of_the_minimum() {
        assert_eq!("a b c d".chars().count(), 7);
        assert_eq!("a b c d".chars().filter(|c| !c.is_whitespace()).count(), 4);
        assert!(is_good_title("a b c d"), "可见字符恰好 4 个仍算标题");
        assert!(!is_good_title("a b c   "), "只剩 3 个可见字符就不算");
    }

    /// 尖括号里的内容整段丢掉、括号外的文本保留。删 `'<'` arm 会让 in_tag 永远关不上
    /// （标签本身混进正文），删 `'>'` arm 会让 in_tag 再也开不了（后面的正文全被吞掉），
    /// 把守卫 `!in_tag` 放宽成 `true` 则把标签内的属性文本当正文。三种改法都要红。
    #[test]
    fn strip_html_tags_drops_tags_and_keeps_the_text_between_them() {
        assert_eq!(strip_html_tags("<b>粗体</b>与正文"), "粗体与正文");
        assert_eq!(
            strip_html_tags("<a href='x'>链接文字内容</a>"),
            "链接文字内容"
        );
        assert_eq!(strip_html_tags("无标签的纯文本内容"), "无标签的纯文本内容");
    }

    /// 往回退必须真的退到字符边界，且不能越过 `start`：4 字节 emoji 内最多要退 3 步（循环
    /// 上界收成 2 就返回非边界）；`end == start` 且 start 本身非边界时必须原样返回（比较符
    /// 放宽成 `>=` 会一路减到 0）；方向写反（`-=` → `+=`）返回的是进位边界。
    #[test]
    fn floor_char_boundary_walks_back_without_overshooting_start() {
        assert_eq!(floor_char_boundary("🎉abc", 0, 3), 0, "退 3 步才到边界");
        assert_eq!(
            floor_char_boundary("中文标题", 1, 1),
            1,
            "end == start 时原样返回"
        );
        assert_eq!(floor_char_boundary("中文标题", 0, 2), 0, "只退不回进");
        assert_eq!(
            floor_char_boundary("中文标题", 0, 7),
            6,
            "退到上一个汉字起点"
        );
    }

    /// `.cargo/mutants.toml` 里每条 exclude_re 都主张「这个变异体改不出行为差异」，而那个
    /// 差异取决于别处的代码事实。事实一旦被改动（换 URL、改 strip 规则、动 is_good_title
    /// 的下限），排除就从「合理」变成「静默漏洞」。这里把前提逐条钉住：前提变了这条就红，
    /// 逼着改代码的人回去重看那条排除。
    #[test]
    fn excluded_equivalent_mutants_keep_their_premises() {
        // wechat arm 与 `_` 兜底逐字节同值 → 「删掉 wechat arm」不可观测。
        assert_eq!(
            default_search_url("wechat", "AI"),
            default_search_url("platform-nobody-registered", "AI")
        );
        // `<script` 与 `</script>` 的第 2 个字节不同，同一位置不可能同时是两者起点，
        // 所以 `a < b` 里的 `a == b` 是不可达分支 → 改成 `<=` 不可观测。
        assert_ne!(&"<script"[1..2], &"</script>"[1..2]);
        // 内容窗口多带一个前导 '>' 时 strip_html_tags 会吃掉它（且不改变 in_tag），
        // 这是 `abs_start + gt + 1` 少进一位不可观测的原因。
        assert_eq!(strip_html_tags(">标题内容示例"), "标题内容示例");
        // content_end == content_start 时 inner 是空串，而 is_good_title 不收空标题，
        // 这是 `content_end > content_start` 改成 `>=` 不可观测的原因。
        assert!(!is_good_title(""));
        // floor_char_boundary 先把 end 收到 len 以内，所以上界算成 `len + start` 与
        // `len - start` 在超过 200 时给出同样的截断点。
        assert_eq!(floor_char_boundary("abc", 0, 99), 3);
    }
}
