//! 卡片排版对账探针：往卡片 HTML 注入测量脚本，用 headless Chrome `--dump-dom`
//! 回传每个元素的实测行数与 `.card` 溢出像素。
//!
//! 脚本与测量口径从 `writing/assets/2026-12-14-card-fit/lines.py` 原样迁移；
//! 两个 `src/bin/card-fit-*.rs` 共用本模块，`compare` 的预测直接调
//! [`crate::card_html::wrapped_lines`]，不再维护第二套折行模型。

use std::fs;
use std::path::Path;
use std::process::Command;

use base64::Engine;
use serde::Deserialize;

use crate::card_html::{LIST_WIDTH, TEXT_WIDTH, wrapped_lines};
use crate::system::find_chrome;

/// 注入到 `</body>` 前的探针脚本，与旧 `lines.py` 的 `SCRIPT` 逐字一致。
pub const PROBE_SCRIPT: &str = r#"<script>
addEventListener('load', function () {
  function probe(el) {
    var cs = getComputedStyle(el);
    var lh = parseFloat(cs.lineHeight);
    var h = el.getBoundingClientRect().height;
    return {
      tag: el.tagName.toLowerCase(),
      text: el.textContent,
      font: parseFloat(cs.fontSize),
      lineHeight: lh,
      height: Math.round(h * 100) / 100,
      lines: Math.round(h / lh),
      rects: (function () {
        var r = document.createRange();
        r.selectNodeContents(el);
        return r.getClientRects().length;
      })()
    };
  }
  var out = [];
  var h1 = document.querySelector('h1');
  if (h1) out.push(probe(h1));
  [].forEach.call(document.querySelectorAll('main p, main li, main pre'), function (el) {
    out.push(probe(el));
  });
  var card = document.querySelector('.card');
  var main = document.querySelector('main');
  var blob = {
    over: Math.max(0, card.scrollHeight - card.clientHeight),
    main: Math.round(main.getBoundingClientRect().height * 100) / 100,
    els: out
  };
  var b64 = btoa(unescape(encodeURIComponent(JSON.stringify(blob))));
  card.setAttribute('data-moonpub', b64);
});
</script>"#;

/// 一个被探针量到的元素（`h1` 或 `main` 里的 `p` / `li` / `pre`）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ProbeElement {
    pub tag: String,
    pub text: String,
    pub font: f64,
    #[serde(rename = "lineHeight")]
    pub line_height: f64,
    pub height: f64,
    pub lines: usize,
    pub rects: usize,
}

/// 一次探针回传的整份结果。探针缺失时只有 `error` 非空。
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct ProbeData {
    #[serde(default)]
    pub over: Option<u32>,
    #[serde(default)]
    pub main: Option<f64>,
    #[serde(default)]
    pub els: Vec<ProbeElement>,
    #[serde(default)]
    pub error: Option<String>,
}

/// 把探针脚本插到最后一个 `</body>` 之前；没有 `</body>` 的 HTML 拒绝测量。
pub fn inject_probe(html: &str) -> Result<String, String> {
    let Some(index) = html.rfind("</body>") else {
        return Err("HTML 里没有 </body>，无法注入探针".to_string());
    };
    Ok(format!(
        "{}{}{}",
        &html[..index],
        PROBE_SCRIPT,
        &html[index..]
    ))
}

/// 用 headless Chrome 量一份卡片 HTML；探针缺失时返回 `error = "NONE"` 而不是失败。
pub fn measure_html(path: &Path, work_dir: &Path) -> Result<ProbeData, String> {
    let raw = fs::read(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let html = String::from_utf8_lossy(&raw);
    let probed = inject_probe(&html)?;
    fs::create_dir_all(work_dir).map_err(|error| format!("{}: {error}", work_dir.display()))?;
    let file_name = path
        .file_name()
        .unwrap_or_else(|| std::ffi::OsStr::new("card.html"));
    let dest = work_dir.join(file_name);
    fs::write(&dest, probed).map_err(|error| format!("{}: {error}", dest.display()))?;
    let dest = fs::canonicalize(&dest).unwrap_or(dest);
    let chrome = find_chrome().ok_or_else(|| "未找到 Chrome/Chromium".to_string())?;
    let output = Command::new(&chrome)
        .args([
            "--headless",
            "--disable-gpu",
            "--no-sandbox",
            "--window-size=1080,1440",
            "--virtual-time-budget=2000",
            "--dump-dom",
        ])
        .arg(format!("file://{}", dest.display()))
        .output()
        .map_err(|error| format!("运行 {chrome} 失败: {error}"))?;
    let dom = String::from_utf8_lossy(&output.stdout);
    Ok(parse_probe_dom(&dom))
}

/// 从 `--dump-dom` 输出里解出 `data-moonpub` 的 base64 JSON；缺失或损坏都按 `NONE` 处理。
pub fn parse_probe_dom(dom: &str) -> ProbeData {
    let Some(encoded) = extract_moonpub(dom) else {
        return ProbeData::none();
    };
    let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(encoded) else {
        return ProbeData::none();
    };
    serde_json::from_slice(&bytes).unwrap_or_else(|_| ProbeData::none())
}

impl ProbeData {
    fn none() -> Self {
        Self {
            error: Some("NONE".to_string()),
            ..Self::default()
        }
    }
}

fn extract_moonpub(dom: &str) -> Option<&str> {
    const MARKER: &str = "data-moonpub=\"";
    let start = dom.find(MARKER)? + MARKER.len();
    let end = dom[start..].find('"')? + start;
    Some(&dom[start..end])
}

/// `lines` 报告的抬头：`## {label}  over=... main=...`。
fn header_line(label: &str, data: &ProbeData) -> String {
    let over = match data.over {
        Some(value) => value.to_string(),
        None => data.error.clone().unwrap_or_else(|| "NONE".to_string()),
    };
    let main = match data.main {
        Some(value) => value.to_string(),
        None => "None".to_string(),
    };
    format!("## {label}  over={over} main={main}")
}

/// 逐元素实测报告（替代旧 `lines.py` 的输出）。
pub fn format_lines_report(label: &str, data: &ProbeData) -> String {
    let mut out = header_line(label, data);
    for element in &data.els {
        out.push('\n');
        out.push_str(&format!(
            "  {:>2} lines={} font={} lh={} h={} rects={}",
            element.tag,
            element.lines,
            element.font,
            element.line_height,
            element.height,
            element.rects
        ));
        out.push('\n');
        out.push_str(&format!("     text = {}", rust_str(&element.text)));
    }
    out
}

/// 单个文件的模型 ↔ 实测对账段落（不带汇总行），供 `card-fit-compare` 跨文件拼接。
/// 返回 `(段落全文, 不一致元素数)`。
pub fn compare_section(label: &str, data: &ProbeData) -> (String, usize) {
    let mut out = format!("\n{}", header_line(label, data));
    let mut bad = 0usize;
    for element in &data.els {
        let width = if element.tag == "li" {
            LIST_WIDTH
        } else {
            TEXT_WIDTH
        };
        let predicted = wrapped_lines(&element.text, width, element.font);
        let mark = if predicted == element.lines {
            "OK "
        } else {
            "DIFF"
        };
        if predicted != element.lines {
            bad += 1;
        }
        out.push('\n');
        out.push_str(&format!(
            "  {mark} {:>2} real={} pred={predicted} font={:.0} len={} h={}",
            element.tag,
            element.lines,
            element.font,
            element.text.chars().count(),
            element.height
        ));
        out.push('\n');
        out.push_str(&format!(
            "      ({}, {:.0}.0, {}),",
            rust_str(&element.text),
            element.font,
            element.lines
        ));
    }
    (out, bad)
}

/// 模型预测 ↔ 实测对账报告（替代旧 `compare.py`，模型来自 `card_html::wrapped_lines`）。
/// 返回 `(报告全文, 不一致元素数)`；单文件使用，多文件由 bin 汇总末行。
pub fn compare_predictions(label: &str, data: &ProbeData) -> (String, usize) {
    let (mut out, bad) = compare_section(label, data);
    out.push_str(&format!("\n\n# 不一致元素数: {bad}\n"));
    (out, bad)
}

/// 与旧脚本同口径的 Rust 字符串字面量：转义 `\`、`"`、换行。
pub fn rust_str(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn element(tag: &str, text: &str, font: f64, lines: usize) -> ProbeElement {
        ProbeElement {
            tag: tag.to_string(),
            text: text.to_string(),
            font,
            line_height: (font * 1.6 * 10.0).round() / 10.0,
            height: 112.23,
            lines,
            rects: lines,
        }
    }

    #[test]
    fn inject_probe_inserts_before_the_last_body_close() {
        let probed = inject_probe("<html><body><p>甲</p></body></html>").expect("注入");
        assert!(probed.contains(&format!("{PROBE_SCRIPT}</body>")));
        assert!(probed.starts_with("<html><body><p>甲</p>"));

        let twice = inject_probe("<body>a</body><body>b</body>").expect("注入");
        assert!(twice.contains(&format!("b{PROBE_SCRIPT}</body>")));
        assert!(twice.contains("a</body><body>b"));
    }

    #[test]
    fn inject_probe_rejects_html_without_a_body_close() {
        let error = inject_probe("<html><body>没有结束标签").expect_err("必须拒绝");
        assert!(error.contains("</body>"), "{error}");
    }

    #[test]
    fn parse_probe_dom_reads_the_base64_json_payload() {
        let payload = serde_json::json!({
            "over": 0,
            "main": 791.77,
            "els": [{
                "tag": "h1",
                "text": "批评最无效",
                "font": 92,
                "lineHeight": 112.24,
                "height": 112.23,
                "lines": 1,
                "rects": 1
            }]
        });
        let encoded = base64::engine::general_purpose::STANDARD.encode(payload.to_string());
        let dom = format!(r#"<div class="card" data-moonpub="{encoded}"></div>"#);
        let data = parse_probe_dom(&dom);
        assert_eq!(data.over, Some(0));
        assert_eq!(data.main, Some(791.77));
        assert_eq!(data.els.len(), 1);
        assert_eq!(data.els[0].tag, "h1");
        assert_eq!(data.els[0].line_height, 112.24);
        assert_eq!(data.els[0].text, "批评最无效");
        assert_eq!(data.error, None);
    }

    #[test]
    fn parse_probe_dom_reports_none_when_the_probe_is_missing_or_broken() {
        let missing = parse_probe_dom("<div class=\"card\"></div>");
        assert_eq!(missing.error.as_deref(), Some("NONE"));
        assert!(missing.els.is_empty());
        assert_eq!(missing.over, None);

        let broken = parse_probe_dom(r#"<div data-moonpub="!!!not-base64!!!"></div>"#);
        assert_eq!(broken.error.as_deref(), Some("NONE"));

        let not_json = base64::engine::general_purpose::STANDARD.encode("not json");
        let invalid = parse_probe_dom(&format!(r#"<div data-moonpub="{not_json}"></div>"#));
        assert_eq!(invalid.error.as_deref(), Some("NONE"));
    }

    #[test]
    fn format_lines_report_matches_the_evidence_shape() {
        let data = ProbeData {
            over: Some(0),
            main: Some(791.77),
            els: vec![element("h1", "批评最无效", 92.0, 1)],
            error: None,
        };
        let report = format_lines_report("renxing-cards.cards/02.html", &data);
        let lines: Vec<&str> = report.lines().collect();
        assert_eq!(
            lines[0],
            "## renxing-cards.cards/02.html  over=0 main=791.77"
        );
        assert_eq!(lines[1], "  h1 lines=1 font=92 lh=147.2 h=112.23 rects=1");
        assert_eq!(lines[2], "     text = \"批评最无效\"");

        let none = ProbeData {
            error: Some("NONE".to_string()),
            ..ProbeData::default()
        };
        assert_eq!(
            format_lines_report("x/01.html", &none),
            "## x/01.html  over=NONE main=None"
        );
    }

    #[test]
    fn compare_predictions_reports_zero_diffs_on_matching_elements() {
        let data = ProbeData {
            over: Some(0),
            main: Some(791.77),
            els: vec![
                element("h1", "批评最无效", 92.0, 1),
                element(
                    "li",
                    "第一步：合上书，用一句自己的话复述这一节，说不清就是没读懂",
                    44.0,
                    3,
                ),
            ],
            error: None,
        };
        let (report, bad) = compare_predictions("renxing-cards.cards/02.html", &data);
        assert_eq!(bad, 0, "{report}");
        assert!(report.starts_with("\n## renxing-cards.cards/02.html  over=0 main=791.77\n"));
        assert!(report.contains("  OK  h1 real=1 pred=1 font=92 len=5 h=112.23"));
        assert!(report.contains("      (\"批评最无效\", 92.0, 1),"));
        assert!(report.contains("  OK  li real=3 pred=3 font=44"));
        assert!(report.ends_with("\n# 不一致元素数: 0\n"), "{report}");
    }

    #[test]
    fn compare_predictions_uses_the_current_model_and_counts_diffs() {
        // 20 个 `→` @44px/840px：现行模型 2 行（旧 fit.py 口径会算 1 行）。
        let data = ProbeData {
            over: Some(0),
            main: Some(791.77),
            els: vec![element("p", &"→".repeat(20), 44.0, 1)],
            error: None,
        };
        let (report, bad) = compare_predictions("x/01.html", &data);
        assert_eq!(bad, 1, "{report}");
        assert!(
            report.contains("  DIFF  p real=1 pred=2 font=44 len=20"),
            "{report}"
        );
        assert!(report.ends_with("# 不一致元素数: 1\n"), "{report}");
    }

    #[test]
    fn compare_predictions_handles_probe_failure_without_panicking() {
        let data = ProbeData::none();
        let (report, bad) = compare_predictions("x/01.html", &data);
        assert_eq!(bad, 0);
        assert_eq!(
            report,
            "\n## x/01.html  over=NONE main=None\n\n# 不一致元素数: 0\n"
        );
    }

    #[test]
    fn rust_str_escapes_backslash_quote_and_newline() {
        assert_eq!(rust_str("plain"), "\"plain\"");
        assert_eq!(rust_str("a\"b\\c\nd"), "\"a\\\"b\\\\c\\nd\"");
        assert_eq!(rust_str(""), "\"\"");
    }
}
