//! 替代旧 `site-stats.py`：抓 12 个零样本/噪声站点的原始 HTML，报状态码、字节数、
//! 结构计数与 `<title>`。只为把「为什么抓不到」说准：不是网络问题就是结构问题。
//!
//! 用法：`cargo run --quiet --bin site-stats -- [--dump]`
//! `--dump` 把原始 HTML 写到 `target/proxy-html-<name>.html`。
//! 抓取失败输出 `http=???`，不中断其它站点，退出码 0。
//! 与旧脚本的差异：HTTP 走 `http_client`（纯 Rust），非 2xx 按抓取失败处理；
//! `title` 用 Rust `{:?}` 双引号输出（旧脚本是 Python `repr` 单引号）。

use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use moonpub::http_client::fetch_with_ua;

const UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36";
const ACCEPT_LANGUAGE: &str = "zh-CN,zh;q=0.9";
const TIMEOUT: Duration = Duration::from_secs(20);

const SITES: [(&str, &str); 12] = [
    ("aihot", "https://aihot.news/"),
    ("tophub", "https://tophub.today/"),
    ("newsnow", "https://newsnow.busiyi.world/"),
    ("bluev", "https://bluev.fun/viral"),
    ("sopilot", "https://sopilot.net/zh/rank"),
    ("xhunt", "https://trends.xhunt.ai/zh/kol"),
    ("tl1", "https://tl1.com/"),
    ("xbangdan", "https://xbangdan.com/"),
    ("xfeed", "https://xfeed.ai/"),
    ("gtrends", "https://trends.google.com/trending/rss?geo=US"),
    ("tiktok", "https://ads.tiktok.com/creative/creativeCenter"),
    ("github", "https://github.com/trending"),
];

const USAGE: &str = "用法: site-stats [--dump]\n\
\n\
抓 12 个站点的原始 HTML，报状态码、字节数、结构计数与 <title>。\n\
--dump 写 target/proxy-html-<name>.html。抓取失败输出 http=??? 并继续，退出码 0。";

#[derive(Debug, Clone, PartialEq, Eq)]
struct HtmlStats {
    title: String,
    h2: usize,
    h3: usize,
    anchors: usize,
    scripts: usize,
}

enum Cli {
    Help,
    Run { dump: bool },
    Bad(String),
}

fn parse_args(args: &[String]) -> Cli {
    let mut dump = false;
    let mut help = false;
    for arg in args {
        match arg.as_str() {
            "--help" | "-h" => help = true,
            "--dump" => dump = true,
            other => return Cli::Bad(format!("未知参数 {other}")),
        }
    }
    if help {
        return Cli::Help;
    }
    Cli::Run { dump }
}

fn usage() -> &'static str {
    USAGE
}

/// ASCII 大小写不敏感地找第一个 `needle`，返回字节下标。
fn find_ascii_ci(haystack: &str, needle: &str) -> Option<usize> {
    let hay = haystack.as_bytes();
    let nee = needle.as_bytes();
    if nee.is_empty() || nee.len() > hay.len() {
        return None;
    }
    (0..=hay.len() - nee.len()).find(|&start| {
        hay[start..start + nee.len()]
            .iter()
            .zip(nee)
            .all(|(a, b)| a.eq_ignore_ascii_case(b))
    })
}

/// 对应旧脚本 `len(re.findall(needle, raw, re.I))`：不重叠地数 `needle` 出现次数。
fn count_ascii_ci(haystack: &str, needle: &str) -> usize {
    if needle.is_empty() {
        return 0;
    }
    let mut count = 0;
    let mut offset = 0;
    while let Some(found) = find_ascii_ci(&haystack[offset..], needle) {
        count += 1;
        offset += found + needle.len();
    }
    count
}

/// 对应 `<title[^>]*>(.*?)</title>`（DOTALL + IGNORECASE）：取首个匹配，trim 后截 50 字符。
fn title_of(html: &str) -> String {
    let Some(open) = find_ascii_ci(html, "<title") else {
        return "NO_TITLE".to_string();
    };
    let Some(gt) = html[open..].find('>') else {
        return "NO_TITLE".to_string();
    };
    let start = open + gt + 1;
    let Some(close) = find_ascii_ci(&html[start..], "</title>") else {
        return "NO_TITLE".to_string();
    };
    html[start..start + close].trim().chars().take(50).collect()
}

/// 对应 `<a[\s>]`（IGNORECASE）：`<a` 后面必须紧跟空白或 `>`。
fn count_anchors(html: &str) -> usize {
    let mut count = 0;
    let mut offset = 0;
    while let Some(found) = find_ascii_ci(&html[offset..], "<a") {
        let after = offset + found + 2;
        if html[after..]
            .chars()
            .next()
            .is_some_and(|ch| ch.is_whitespace() || ch == '>')
        {
            count += 1;
        }
        offset = after;
    }
    count
}

fn stats_from_html(html: &str) -> HtmlStats {
    HtmlStats {
        title: title_of(html),
        h2: count_ascii_ci(html, "<h2"),
        h3: count_ascii_ci(html, "<h3"),
        anchors: count_anchors(html),
        scripts: count_ascii_ci(html, "<script"),
    }
}

fn format_row(name: &str, code: &str, size: u64, stats: &HtmlStats) -> String {
    format!(
        "{name:<9} http={code:<4} bytes={size:<7} h2={:<3} h3={:<3} a={:<4} script={:<3} title={:?}",
        stats.h2, stats.h3, stats.anchors, stats.scripts, stats.title
    )
}

fn dump_path(name: &str) -> PathBuf {
    PathBuf::from(format!("target/proxy-html-{name}.html"))
}

fn write_dump(name: &str, raw: &str) {
    let path = dump_path(name);
    if let Some(parent) = path.parent()
        && let Err(error) = fs::create_dir_all(parent)
    {
        eprintln!("创建 {} 失败: {error}", parent.display());
        return;
    }
    if let Err(error) = fs::write(&path, raw) {
        eprintln!("写入 {} 失败: {error}", path.display());
    }
}

fn report_site(name: &str, url: &str, dump: bool) {
    match fetch_with_ua(url, UA, Some(ACCEPT_LANGUAGE), TIMEOUT) {
        Ok(result) => {
            let raw = String::from_utf8_lossy(&result.body).into_owned();
            let stats = stats_from_html(&raw);
            println!(
                "{}",
                format_row(
                    name,
                    &result.status.to_string(),
                    result.downloaded_bytes,
                    &stats
                )
            );
            if dump {
                write_dump(name, &raw);
            }
        }
        Err(error) => {
            eprintln!("{name}: {error}");
            let stats = stats_from_html("");
            println!("{}", format_row(name, "???", 0, &stats));
            if dump {
                write_dump(name, "");
            }
        }
    }
}

fn run(dump: bool) -> i32 {
    for (name, url) in SITES {
        report_site(name, url, dump);
    }
    0
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match parse_args(&args) {
        Cli::Help => {
            println!("{}", usage());
            ExitCode::SUCCESS
        }
        Cli::Bad(message) => {
            eprintln!("{message}\n{}", usage());
            ExitCode::from(2)
        }
        Cli::Run { dump } => ExitCode::from(run(dump) as u8),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn site_stats_usage_names_the_flags_and_exit_code() {
        let text = usage();
        assert!(text.contains("site-stats [--dump]"));
        assert!(text.contains("抓取失败输出 http=??? 并继续，退出码 0"));
    }

    #[test]
    fn site_stats_parse_args_handles_dump_help_and_rejects_unknown() {
        assert!(matches!(parse_args(&[]), Cli::Run { dump: false }));
        assert!(matches!(
            parse_args(&["--dump".to_string()]),
            Cli::Run { dump: true }
        ));
        assert!(matches!(parse_args(&["--help".to_string()]), Cli::Help));
        assert!(
            matches!(parse_args(&["--bogus".to_string()]), Cli::Bad(message) if message.contains("未知参数 --bogus"))
        );
        assert!(
            matches!(parse_args(&["extra".to_string()]), Cli::Bad(message) if message.contains("未知参数 extra"))
        );
    }

    #[test]
    fn site_stats_sites_are_the_fixed_twelve() {
        assert_eq!(SITES.len(), 12);
        let mut names: Vec<&str> = SITES.iter().map(|(name, _)| *name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), 12);
        for (name, url) in SITES {
            assert!(!name.is_empty());
            assert!(url.starts_with("https://"), "{name}: {url}");
        }
        assert!(SITES.contains(&("gtrends", "https://trends.google.com/trending/rss?geo=US")));
        assert!(SITES.contains(&("github", "https://github.com/trending")));
    }

    #[test]
    fn site_stats_dump_path_is_pure() {
        assert_eq!(
            dump_path("github"),
            PathBuf::from("target/proxy-html-github.html")
        );
        assert_eq!(
            dump_path("gtrends"),
            PathBuf::from("target/proxy-html-gtrends.html")
        );
    }

    #[test]
    fn site_stats_stats_from_html_handles_empty_input() {
        let stats = stats_from_html("");
        assert_eq!(
            stats,
            HtmlStats {
                title: "NO_TITLE".to_string(),
                h2: 0,
                h3: 0,
                anchors: 0,
                scripts: 0,
            }
        );
    }

    #[test]
    fn site_stats_stats_from_html_counts_case_insensitively() {
        let html = "<HTML><HEAD><TITLE>示例</TITLE></HEAD>\
            <BODY><H2>a</H2><h2>b</h2><H3>c</H3>\
            <A href=\"x\">1</A><a>2</a><a\n>3</a><ab>no</ab><a\
            <SCRIPT>1</SCRIPT><script src=\"x\"></script></BODY></HTML>";
        let stats = stats_from_html(html);
        assert_eq!(stats.title, "示例");
        assert_eq!(stats.h2, 2);
        assert_eq!(stats.h3, 1);
        // `<A `、`<a>`、`<a\n>` 三个；`<ab>` 与结尾裸 `<a` 不算。
        assert_eq!(stats.anchors, 3);
        assert_eq!(stats.scripts, 2);
    }

    #[test]
    fn site_stats_stats_from_html_trims_and_truncates_multiline_title() {
        let html = "<html><head><TiTlE lang=\"zh\">\n  第一行\n第二行  \n</title></head></html>";
        assert_eq!(stats_from_html(html).title, "第一行\n第二行");

        let long = "字".repeat(60);
        let html = format!("<title>{long}</title>");
        let title = stats_from_html(&html).title;
        assert_eq!(title.chars().count(), 50);
        assert_eq!(title, "字".repeat(50));
    }

    #[test]
    fn site_stats_stats_from_html_reports_no_title_when_missing_or_unclosed() {
        for html in [
            "<html><body>无标题</body></html>",
            "<title>没有结束标签",
            "<title 没有尖括号</title>",
            "<title>有开无闭",
        ] {
            assert_eq!(stats_from_html(html).title, "NO_TITLE", "{html}");
        }
    }

    #[test]
    fn site_stats_format_row_matches_the_old_script_layout() {
        let stats = HtmlStats {
            title: "示例".to_string(),
            h2: 2,
            h3: 1,
            anchors: 5,
            scripts: 3,
        };
        assert_eq!(
            format_row("aihot", "200", 12345, &stats),
            "aihot     http=200  bytes=12345   h2=2   h3=1   a=5    script=3   title=\"示例\""
        );
        let failed = stats_from_html("");
        assert_eq!(
            format_row("tophub", "???", 0, &failed),
            "tophub    http=???  bytes=0       h2=0   h3=0   a=0    script=0   title=\"NO_TITLE\""
        );
    }
}
