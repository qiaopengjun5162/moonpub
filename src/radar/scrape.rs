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
    let url = custom_url
        .map(str::to_owned)
        .unwrap_or_else(|| default_search_url(platform, keyword));

    let fetched = fetch_page_with_status(&url)?;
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
            source: "scrape".to_owned(),
        });
    }
    samples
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
        let mut pos = 0;
        while let Some(start) = text[pos..].find(tag) {
            let abs_start = pos + start;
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

            pos = abs_start + 1;
            if pos >= text.len() {
                break;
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
    while end > start && !text.is_char_boundary(end) {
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
            from = (block_end + close.len()).min(raw.len());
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

        assert_eq!(titles.len(), 1, "{titles:?}");
        assert!(titles[0].chars().count() > 6, "{titles:?}");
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
}
