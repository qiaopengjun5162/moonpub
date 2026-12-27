//! Fetch article content from WeChat, public web pages and other platforms.
//! WeChat uses headless Chrome; ordinary public pages use the shared HTTP client
//! and the offline reader in `web_reader`.

use crate::http_client::{IO_TIMEOUT, MAX_FETCH_BODY_BYTES, fetch_with_ua};
use crate::system::find_chrome;
use crate::url_util::{domain_is_or_subdomain_of, host_of, normalize_http_url};
use crate::web_reader::extract_article;

const READER_USER_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 \
     (KHTML, like Gecko) MoonPubReader/1.0 Safari/537.36";
const READER_ACCEPT_LANGUAGE: &str = "zh-CN,zh;q=0.9,en;q=0.8";

/// Result of fetching web content.
#[derive(Debug)]
pub struct ArticleContent {
    pub title: String,
    pub body: String,
    pub author: String,
}

/// 输入 URL 属于哪一类来源。
#[derive(Debug, PartialEq, Eq)]
enum SourceKind {
    WeChat,
    Twitter,
    Web,
    Unsupported,
}

/// 按 host 分类，不看整条 URL 的子串。
///
/// 分类与抓取分开：分类是纯逻辑，`fetch_wechat` 要真 Chrome 才跑得动，
/// 混在一起就没法测「哪些链接会走哪条路」。此前的实现用
/// `url.contains("x.com")`，把 `netflix.com`、`dropbox.com` 也说成 Twitter/X。
fn classify_url(url: &str) -> SourceKind {
    let Some(normalized) = normalize_http_url(url) else {
        return SourceKind::Unsupported;
    };
    let Some(host) = host_of(&normalized) else {
        return SourceKind::Unsupported;
    };
    if crate::wechat::is_wechat_domain(&host) {
        return SourceKind::WeChat;
    }
    if domain_is_or_subdomain_of(&host, "x.com") || domain_is_or_subdomain_of(&host, "twitter.com")
    {
        return SourceKind::Twitter;
    }
    SourceKind::Web
}

/// Fetch content from a URL. WeChat uses Chrome; ordinary public http/https
/// pages use a cookie-free GET plus offline HTML article extraction.
/// Twitter/X still returns a clear unsupported-JavaScript error.
pub fn fetch_article(url: &str) -> Result<ArticleContent, String> {
    let Some(normalized) = normalize_http_url(url) else {
        return Err(format!("unsupported URL: {url}"));
    };
    match classify_url(&normalized) {
        SourceKind::Twitter => Err("Twitter/X 需要浏览器执行 JavaScript 才能获取完整推文。\n\
             请手动复制推文内容，或使用以下替代方案：\n\
             - 截图后用 OCR 提取\n\
             - 使用 Twitter API (付费)\n\
             - 用浏览器打开后复制"
            .to_owned()),
        SourceKind::WeChat => fetch_wechat(&normalized),
        SourceKind::Web => fetch_web(&normalized),
        SourceKind::Unsupported => Err(format!("unsupported URL: {url}")),
    }
}

/// Fetch a public web page without cookies, login state or JS execution.
fn fetch_web(url: &str) -> Result<ArticleContent, String> {
    let response = fetch_with_ua(
        url,
        READER_USER_AGENT,
        Some(READER_ACCEPT_LANGUAGE),
        IO_TIMEOUT,
    )?;
    if response.truncated {
        let limit_mib = MAX_FETCH_BODY_BYTES / (1024 * 1024);
        return Err(format!(
            "网页响应超过 {limit_mib} MiB 上限，已截断；拒绝基于残缺 HTML 提取正文"
        ));
    }
    let html = String::from_utf8(response.body).map_err(|_| {
        "页面不是有效的 UTF-8 文本（可能是图片、PDF 或其他二进制内容）；本命令不做转码".to_owned()
    })?;
    let extracted = extract_article(&html)?;
    Ok(ArticleContent {
        title: extracted.title,
        body: extracted.body,
        author: extracted.author,
    })
}

/// Fetch WeChat article via Chrome headless.
fn fetch_wechat(url: &str) -> Result<ArticleContent, String> {
    let chrome = find_chrome().ok_or("Chrome/Chromium not found")?;

    let output = std::process::Command::new(&chrome)
        .args([
            "--headless",
            "--disable-gpu",
            "--no-sandbox",
            "--dump-dom",
            "--virtual-time-budget=10000",
            url,
        ])
        .output()
        .map_err(|e| format!("failed to run Chrome: {e}"))?;

    if !output.status.success() {
        return Err(format!(
            "Chrome exited with {}",
            output.status.code().unwrap_or(-1)
        ));
    }

    let html = String::from_utf8_lossy(&output.stdout);
    parse_wechat(&html)
}

/// Extract WeChat article content from page HTML.
fn parse_wechat(html: &str) -> Result<ArticleContent, String> {
    let title = extract_between(html, "<title>", "</title>")
        .map(|t| t.trim().to_owned())
        .unwrap_or_default();

    let body_html = extract_between(html, r#"id="js_content""#, "</div>")
        .or_else(|| extract_between(html, r#"class="rich_media_content"#, "</div>"))
        .unwrap_or_default();

    let body = strip_tags(body_html);

    let author = extract_between(html, r#"id="js_name""#, "</span>")
        .or_else(|| extract_between(html, r#"class="rich_media_meta_text""#, "</span>"))
        .map(|a| strip_tags(a).trim().to_owned())
        .unwrap_or_default();

    if body.is_empty() {
        return Err("未找到文章正文 — 页面可能需要验证或登录".to_owned());
    }

    Ok(ArticleContent {
        title,
        body,
        author,
    })
}

/// Extract text between two markers.
fn extract_between<'a>(haystack: &'a str, prefix: &str, suffix: &str) -> Option<&'a str> {
    let start = haystack.find(prefix)? + prefix.len();
    let content = &haystack[start..];
    let real_start = if prefix.ends_with('>') {
        0
    } else {
        content.find('>').map(|i| i + 1).unwrap_or(0)
    };
    let end = content[real_start..].find(suffix)?;
    Some(&content[real_start..][..end])
}

/// Remove HTML tags, decode entities, collapse whitespace.
fn strip_tags(html: &str) -> String {
    let mut result = String::new();
    let mut in_tag = false;

    for ch in html.chars() {
        if ch == '<' {
            in_tag = true;
        } else if ch == '>' {
            in_tag = false;
        } else if !in_tag {
            result.push(ch);
        }
    }

    result = result.replace("&nbsp;", " ");
    result = result.replace("&lt;", "<");
    result = result.replace("&gt;", ">");
    result = result.replace("&amp;", "&");
    result = result.replace("&quot;", "\"");
    result = result.replace("&#39;", "'");

    let mut out = String::new();
    let mut last_was_ws = false;
    for ch in result.chars() {
        if ch.is_whitespace() {
            if !last_was_ws {
                out.push(' ');
                last_was_ws = true;
            }
        } else {
            out.push(ch);
            last_was_ws = false;
        }
    }
    out.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_tags_basic() {
        assert_eq!(strip_tags("<p>hello</p>"), "hello");
    }

    #[test]
    fn strip_tags_with_entities() {
        assert_eq!(strip_tags("<p>a&nbsp;b&nbsp;c</p>"), "a b c");
    }

    #[test]
    fn extract_between_basic() {
        assert_eq!(
            extract_between("aa<prefix>hello</suffix>bb", "<prefix>", "</suffix>"),
            Some("hello")
        );
    }

    #[test]
    fn twitter_returns_clear_error() {
        let result = fetch_article("https://x.com/user/status/123");
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("Twitter/X"));
    }

    /// 分类只看 host，不看子串。`netflix.com` / `dropbox.com` 含 `x.com`
    /// 这段子串，但它们是普通网站——旧实现会把它们说成 Twitter/X。
    #[test]
    fn classify_url_matches_hosts_not_substrings() {
        let cases = [
            ("https://mp.weixin.qq.com/s/abc", SourceKind::WeChat),
            ("mp.weixin.qq.com/s/abc", SourceKind::WeChat),
            ("https://MP.WEIXIN.QQ.COM/s/abc", SourceKind::WeChat),
            ("https://x.com/user/status/1", SourceKind::Twitter),
            ("https://twitter.com/user/status/1", SourceKind::Twitter),
            ("https://mobile.twitter.com/user", SourceKind::Twitter),
            ("https://netflix.com/title/1", SourceKind::Web),
            ("https://dropbox.com/s/abc", SourceKind::Web),
            ("https://mp.weixin.qq.com.evil.com/s/abc", SourceKind::Web),
            ("https://x.com.evil.com/status/1", SourceKind::Web),
            ("https://notweixin.qq.com/s/abc", SourceKind::Web),
            ("", SourceKind::Unsupported),
            ("mailto:a@b.com", SourceKind::Unsupported),
            ("ftp://example.com/x", SourceKind::Unsupported),
            ("javascript:alert(1)", SourceKind::Unsupported),
        ];
        for (url, expected) in cases {
            assert_eq!(classify_url(url), expected, "URL: {url}");
        }
    }

    /// 普通 host 不再被误判成 Twitter/X；非 HTTP scheme 在联网前就拒绝。
    #[test]
    fn unsupported_schemes_fail_without_network() {
        for url in [
            "ftp://netflix.com/title/1",
            "mailto:a@b.com",
            "javascript:alert(1)",
        ] {
            let err = fetch_article(url).unwrap_err();
            assert!(err.contains("unsupported URL"), "{url}: {err}");
            assert!(!err.contains("Twitter/X"), "{url}: {err}");
        }
    }

    fn serve_once(
        status: &'static str,
        content_type: &'static str,
        body: Vec<u8>,
    ) -> (String, std::thread::JoinHandle<String>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = std::thread::spawn(move || {
            use std::io::{Read, Write};
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(std::time::Duration::from_secs(5)))
                .unwrap();
            let mut request = Vec::new();
            let mut buf = [0u8; 1024];
            while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                let n = stream.read(&mut buf).unwrap();
                if n == 0 {
                    break;
                }
                request.extend_from_slice(&buf[..n]);
            }
            let head = format!(
                "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            stream.write_all(head.as_bytes()).unwrap();
            stream.write_all(&body).unwrap();
            stream.flush().unwrap();
            String::from_utf8_lossy(&request).into_owned()
        });
        (format!("http://{addr}/article"), handle)
    }

    #[test]
    fn fetch_web_extracts_public_html_without_cookies() {
        let html = r#"<html><head>
            <title>公开文章 - 示例站</title>
            <meta name="author" content="作者乙">
        </head><body>
            <nav>导航菜单</nav>
            <article><p>正文第一段。</p><p>正文第二段。</p></article>
            <aside>侧栏</aside>
        </body></html>"#;
        let (url, handle) = serve_once(
            "200 OK",
            "text/html; charset=utf-8",
            html.as_bytes().to_vec(),
        );
        let article = fetch_article(&url).unwrap();
        assert_eq!(article.title, "公开文章 - 示例站");
        assert_eq!(article.author, "作者乙");
        assert!(article.body.contains("正文第一段。"), "{}", article.body);
        assert!(article.body.contains("正文第二段。"), "{}", article.body);
        assert!(!article.body.contains("导航菜单"));
        assert!(!article.body.contains("侧栏"));
        let request = handle.join().unwrap();
        assert!(request.starts_with("GET /article HTTP/1.1"), "{request}");
        assert!(
            !request.to_ascii_lowercase().contains("cookie"),
            "reader must not send cookies: {request}"
        );
    }

    #[test]
    fn fetch_web_rejects_binary_non_utf8_and_non_html() {
        let (url, handle) =
            serve_once("200 OK", "application/octet-stream", vec![0xff, 0xfe, 0xfd]);
        let err = fetch_article(&url).unwrap_err();
        assert!(err.contains("UTF-8"), "{err}");
        handle.join().unwrap();

        let (url, handle) = serve_once("200 OK", "application/json", b"{\"ok\":true}".to_vec());
        let err = fetch_article(&url).unwrap_err();
        assert!(err.contains("HTML"), "{err}");
        handle.join().unwrap();
    }

    #[test]
    fn fetch_web_surfaces_http_errors() {
        let (url, handle) = serve_once("404 Not Found", "text/html", b"missing".to_vec());
        let err = fetch_article(&url).unwrap_err();
        assert!(err.contains("404"), "{err}");
        handle.join().unwrap();
    }

    #[test]
    fn parse_wechat_empty_body_is_error() {
        let result = parse_wechat("<html></html>");
        assert!(result.is_err());
    }
}
