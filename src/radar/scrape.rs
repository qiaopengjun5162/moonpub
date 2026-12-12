use std::path::{Path, PathBuf};

use crate::error::AppError;

use super::{TrendSample, add_trend_sample, trend_store_path};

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
    scrape_radar_with_fetch(
        articles_dir,
        platform,
        keyword,
        count,
        custom_url,
        fetch_page_with_status,
    )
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

    if samples.is_empty() {
        return Ok(zero_sample_message(&url, fetched.status));
    }

    for s in &samples {
        add_trend_sample(articles_dir, s)?;
    }

    let store = trend_store_path(articles_dir);
    Ok(format!(
        "scraped {} samples → {}\n{}",
        samples.len(),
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
pub(crate) struct Fetched {
    pub(crate) body: String,
    pub(crate) status: Option<u16>,
}

/// Fetch a page using playwright-cli (if available) or curl.
pub(crate) fn fetch_page_with_status(url: &str) -> Result<Fetched, AppError> {
    if let Some(content) = try_playwright_cli(url) {
        return Ok(Fetched {
            body: content,
            status: None,
        });
    }
    fetch_with_curl(url)
}

pub(crate) fn try_playwright_cli(url: &str) -> Option<String> {
    // playwright-cli needs a persistent session; open then snapshot in sequence.
    // Requires playwright-cli binary in PATH.
    let open_ok = std::process::Command::new("playwright-cli")
        .args(["open", url, "--headless"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .is_some();

    if !open_ok {
        return None;
    }

    let snap = std::process::Command::new("playwright-cli")
        .arg("snapshot")
        .output()
        .ok()?;

    let _ = std::process::Command::new("playwright-cli")
        .arg("close")
        .output();

    let content = String::from_utf8_lossy(&snap.stdout).into_owned();
    if content.trim().is_empty() {
        None
    } else {
        Some(content)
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
    Ok(Fetched { body, status })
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
fn zero_sample_message(url: &str, status: Option<u16>) -> String {
    const TIP: &str = "  tip: try --url to specify a direct search page";
    match status {
        Some(code) if code >= 400 => format!(
            "scraped 0 samples from {url} (HTTP {code})\n  note: HTTP {code} 通常是被反爬或挑战页拦住，不等于站点没有内容\n{TIP}"
        ),
        Some(code) => format!("scraped 0 samples from {url} (HTTP {code})\n{TIP}"),
        None => format!("scraped 0 samples from {url}\n{TIP}"),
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
        let msg = zero_sample_message("https://xbangdan.com/", Some(403));
        assert!(msg.contains("(HTTP 403)"), "{msg}");
        assert!(msg.contains("反爬"), "{msg}");
        assert!(msg.contains("--url"), "{msg}");
    }

    /// 2xx / 无状态码（playwright）只给原来的 tip，不编造原因。
    #[test]
    fn zero_sample_message_keeps_the_plain_tip_without_an_error_status() {
        let ok = zero_sample_message("https://newsnow.busiyi.world/", Some(200));
        assert!(ok.contains("(HTTP 200)"), "{ok}");
        assert!(!ok.contains("反爬"), "{ok}");
        assert!(ok.contains("--url"), "{ok}");

        let none = zero_sample_message("https://example.com/", None);
        assert!(!none.contains("HTTP"), "{none}");
        assert!(none.contains("--url"), "{none}");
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
}
