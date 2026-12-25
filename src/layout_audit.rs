use std::fs;
use std::path::{Path, PathBuf};

use crate::error::AppError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayoutAuditReport {
    pub html_path: PathBuf,
    pub passed: bool,
    pub warnings: Vec<String>,
    pub errors: Vec<String>,
}

/// 失败时的下一步文案，文本输出与 JSON builder 共用，避免两份漂移。
pub const NEXT_STEP_ON_FAILURE: &str =
    "remove forbidden tags / attributes / blank inline text nodes before publishing";

pub fn audit_html_file(path: &Path) -> Result<LayoutAuditReport, AppError> {
    let html = fs::read_to_string(path).map_err(|source| AppError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    Ok(audit_html(path, &html))
}

/// 根 `<section>` 本身或它之前的祖先元素有没有声明 `text-align`。
///
/// 返回 `None` 表示文档里没有 `<section>`（另有一条 warning 管这种情况）。
/// 只看根 section 的开标签为止：更深层的 section 靠继承就够了，而它们中间
/// 也常有正当的 `text-align: center`（图注、封面），不该被这条规则误伤。
fn root_section_declares_text_align(html: &str) -> Option<bool> {
    let start = html.find("<section")?;
    let tag_end = start + html[start..].find('>')?;
    Some(html[..tag_end].to_ascii_lowercase().contains("text-align"))
}

/// 行内元素之间夹了「只含空白的文本节点」。
///
/// 2026-11-18 线上事故：微信后台会把这种节点整段删掉，于是 `**a** `code``
/// 成品里的 `</strong> <code>` 变成 `acode` 粘成一个词。源码侧由
/// `tests/escape_contract.rs` 守模板，这里守**最终产物**——两份互补：
/// 旧二进制渲染出的 HTML 即使模板后来修好，也会被这道门拦下来。
fn blank_between_inline_tags(html: &str) -> Vec<String> {
    const INLINE: [&str; 7] = ["span", "strong", "em", "code", "del", "a", "img"];
    let mut hits = Vec::new();
    for close in ["</span>", "</strong>", "</em>", "</code>", "</del>", "</a>"] {
        let mut from = 0;
        while let Some(rel) = html[from..].find(close) {
            let idx = from + rel + close.len();
            from = idx;
            let rest = &html[idx..];
            let skipped = rest.len() - rest.trim_start_matches([' ', '\t', '\n', '\r']).len();
            if skipped == 0 {
                continue;
            }
            let after = &rest[skipped..];
            if !after.starts_with('<') {
                continue;
            }
            let tail = &after[1..];
            let opens_inline = INLINE.iter().any(|tag| {
                tail.starts_with(tag)
                    && matches!(
                        tail.as_bytes().get(tag.len()),
                        Some(b'>') | Some(b' ') | Some(b'/')
                    )
            });
            if opens_inline {
                // 正文是中文（3 字节/字），向回数 24 字节很容易落进某个字中间；
                // 直接切就是 panic，把「要报的错」变成「报错前先崩」。
                let mut start = idx.saturating_sub(24);
                while start < idx && !html.is_char_boundary(start) {
                    start += 1;
                }
                let snippet: String = html[start..].chars().take(80).collect();
                hits.push(format!("`{snippet}`"));
            }
        }
    }
    hits
}

pub fn audit_html(path: &Path, html: &str) -> LayoutAuditReport {
    let mut errors = Vec::new();
    let mut warnings = Vec::new();
    let lower = html.to_ascii_lowercase();

    for tag in ["<script", "<style", "<iframe", "<div"] {
        if lower.contains(tag) {
            errors.push(format!("contains forbidden tag `{tag}`"));
        }
    }

    // 属性检查必须带引号。裸的 ` class=` 会命中正文里转义过的代码块文本
    // （`&lt;main class=&quot;cover&quot;` → 仍含 `class=`），把自己文章里的
    // 示例代码误判成真属性，2026-10-30 写第 05 篇时实测踩到。
    for attr in [" class=\"", " class='", " id=\"", " id='"] {
        if lower.contains(attr) {
            let name = attr.trim().trim_end_matches(['"', '\'']);
            errors.push(format!("contains forbidden attribute `{name}=`"));
        }
    }

    for css in [
        "position:absolute",
        "position: absolute",
        "position:fixed",
        "position: fixed",
        "position:sticky",
        "position: sticky",
        "display:grid",
        "display: grid",
        "@media",
        "@keyframes",
        "float:",
    ] {
        if lower.contains(css) {
            errors.push(format!("contains risky CSS `{css}`"));
        }
    }

    // `white-space` 取 `pre` 系列值时，HTML 源码里的每个换行都会变成真实断行，
    // 而公众号后台会把我们贴进去的 HTML 重新序列化一遍（在每个元素之间插换行）。
    // 两者相遇，代码块就"一个 token 一行"竖着倒下来——2026-11-18 的线上事故
    // 正是这个签名：`<p>` 自带 `white-space:pre-wrap`，后台插的换行全变成断行。
    //
    // 这条检查只认「值以 pre 开头」：`pre` / `pre-wrap` / `pre-line` 全都要拦，
    // `normal` / `nowrap` 放行。以前这里只看有没有 `<pre>` 标签，于是一份旧版
    // 二进制渲染出来的 HTML 能悄悄通过预检、被推进后台，再复现一次同样的排版。
    for css in ["white-space:pre", "white-space: pre"] {
        if lower.contains(css) {
            errors.push(
                "contains `white-space:pre*`; code blocks will topple one token per line in the \
                 WeChat editor — re-render with the current binary instead of reusing old HTML"
                    .to_owned(),
            );
            break;
        }
    }

    // 公众号正文容器默认 `text-align: justify`。渲染出的根 `<section>` 不写
    // `text-align` 就继承 justify：`**仓库**：<长 URL>` 折行后，「仓库：」成为
    // 非末行，被两端对齐撑满整行（2026-11-30 第 18 篇线上第一屏
    // `仓        库        ：`）。本地 preview 有自己的外壳，看不出这个差异，
    // 所以只能在这里拦。
    //
    // 祖先元素上声明也算数（`<main style="text-align:left">` 会被子元素继承），
    // 所以只扫到根 section 的开标签为止。
    //
    // 整篇文档（带 `<html>` / `<body>` 外壳，也就是 `moonpub render` 的产物）里
    // 根 section 缺这一条是硬失败；只有正文片段时降级为警告——片段里第一块内容
    // 往往是 `:::` 内容块，它本来就不该负责整篇的对齐，真正贴进微信时是否被撑开
    // 取决于外层容器，这里判不了。
    let has_shell =
        lower.contains("<html") || lower.contains("<body") || lower.contains("<!doctype");
    if root_section_declares_text_align(html) == Some(false) {
        if has_shell {
            errors.push(
                "root <section> does not declare `text-align`; the WeChat body defaults to \
                 `justify` and stretches short lines (e.g. `仓库：` before a long URL) across \
                 the full width — re-render with the current binary instead of reusing old \
                 HTML"
                    .to_owned(),
            );
        } else {
            warnings.push(
                "body fragment does not declare `text-align`; pasted into WeChat as-is it \
                 inherits the justified default"
                    .to_owned(),
            );
        }
    }
    for css in ["text-align:justify", "text-align: justify"] {
        if lower.contains(css) {
            errors.push(
                "contains `text-align: justify`; short lines after a wrap get stretched across the \
                 full width in WeChat"
                    .to_owned(),
            );
            break;
        }
    }

    if has_shell {
        warnings.push(
            "contains full HTML document shell; WeChat usually needs body fragment only".to_owned(),
        );
    }
    if !lower.contains("<section") {
        warnings.push(
            "contains no <section>; MoonPub WeChat output should usually use section wrappers"
                .to_owned(),
        );
    }
    if lower.contains("<pre") {
        warnings
            .push("contains <pre>; verify code blocks paste correctly in WeChat editor".to_owned());
    }

    // 空白文本节点：微信后台会删掉「整个节点只有空白」的文本，把相邻行内元素
    // 粘成一个词（2026-11-18 线上：`npx tsx` → `npxtsx`）。`&nbsp;` 是字符引用、
    // 不是空白字符，不会命中，这正是我们期望的写法。
    let blank_nodes = blank_between_inline_tags(html);
    if !blank_nodes.is_empty() {
        errors.push(format!(
            "contains {} whitespace-only text node(s) between inline tags; the WeChat editor \
             deletes them and glues adjacent words together (e.g. `npx tsx` -> `npxtsx`): {}",
            blank_nodes.len(),
            blank_nodes
                .iter()
                .take(3)
                .cloned()
                .collect::<Vec<_>>()
                .join(" | ")
        ));
    }

    LayoutAuditReport {
        html_path: path.to_path_buf(),
        passed: errors.is_empty(),
        warnings,
        errors,
    }
}

pub fn layout_audit_text(report: &LayoutAuditReport) -> String {
    let mut output = format!(
        "layout audit {}\n  html: {}\n  status: {}",
        if report.passed { "passed" } else { "failed" },
        report.html_path.display(),
        if report.passed { "passed" } else { "failed" }
    );
    if !report.errors.is_empty() {
        output.push_str("\n  errors:");
        for error in &report.errors {
            output.push_str(&format!("\n    - {error}"));
        }
    }
    if !report.warnings.is_empty() {
        output.push_str("\n  warnings:");
        for warning in &report.warnings {
            output.push_str(&format!("\n    - {warning}"));
        }
    }
    if report.passed {
        output.push_str("\n  next: local preview or WeChat draft push");
    } else {
        output.push_str(&format!("\n  next: {NEXT_STEP_ON_FAILURE}"));
    }
    output
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{audit_html, layout_audit_text};

    #[test]
    fn layout_audit_passes_wechat_section_fragment() {
        let report = audit_html(
            Path::new("demo.html"),
            r#"<section style="margin:0;text-align:left;"><p style="color:#333;">正文</p></section>"#,
        );

        assert!(report.passed, "errors: {:?}", report.errors);
        assert!(report.errors.is_empty());
    }

    #[test]
    fn layout_audit_rejects_forbidden_tags_and_attributes() {
        let report = audit_html(
            Path::new("bad.html"),
            r#"<div class="card" style="display:grid;position:absolute"><script>x</script></div>"#,
        );

        assert!(!report.passed);
        assert!(report.errors.iter().any(|error| error.contains("<div")));
        assert!(report.errors.iter().any(|error| error.contains("class=")));
        assert!(
            report
                .errors
                .iter()
                .any(|error| error.contains("display:grid"))
        );
        assert!(
            report
                .errors
                .iter()
                .any(|error| error.contains("position:absolute"))
        );
    }

    #[test]
    fn layout_audit_ignores_escaped_code_samples() {
        // 2026-10-30：正文代码块渲染成 `&lt;main class=&quot;cover&quot;`，
        // 转义后仍含 `class=`，裸子串匹配会把示例代码判成真属性。
        let report = audit_html(
            Path::new("escaped.html"),
            r#"<section style="margin:0;text-align:left;"><p>&lt;main class=&quot;cover&quot; data-cover-style=&quot;geek-black&quot;&gt;</p></section>"#,
        );

        assert!(report.passed, "errors: {:?}", report.errors);
        assert!(report.errors.is_empty());
    }

    #[test]
    fn layout_audit_rejects_single_quoted_class() {
        let report = audit_html(Path::new("sq.html"), "<section class='card'>x</section>");

        assert!(!report.passed);
        assert!(report.errors.iter().any(|error| error.contains("class=")));
    }

    #[test]
    fn layout_audit_rejects_white_space_pre_variants() {
        // 2026-11-18 线上事故的签名：旧版二进制把 `white-space:pre-wrap` 写进
        // 代码行的 `<p>`，后台重序列化插的换行全变成可见断行，代码竖着倒下来。
        // 预检必须拦住这种产物，否则「修好了渲染」也会被一份旧 HTML 抵消。
        for html in [
            r#"<section><p style="margin:0;white-space:pre-wrap;">let x = 1;</p></section>"#,
            r#"<section><p style="margin:0;white-space: pre-wrap;">let x = 1;</p></section>"#,
            r#"<section><p style="white-space:pre;">a</p></section>"#,
            r#"<section><p style="white-space:pre-line;">a</p></section>"#,
        ] {
            let report = audit_html(Path::new("old.html"), html);
            assert!(!report.passed, "应当拦住这段 HTML：{html}");
            assert!(
                report
                    .errors
                    .iter()
                    .any(|error| error.contains("white-space:pre")),
                "报错要说清是 white-space，errors: {:?}",
                report.errors
            );
        }
    }

    #[test]
    fn layout_audit_allows_normal_and_nowrap_white_space() {
        let report = audit_html(
            Path::new("ok.html"),
            r#"<section style="white-space:normal;text-align:left;"><p style="white-space:nowrap;">a b</p></section>"#,
        );

        assert!(report.passed, "errors: {:?}", report.errors);
    }

    #[test]
    fn layout_audit_rejects_root_section_without_text_align() {
        // 2026-11-30 第 18 篇线上首屏：根 section 没写 text-align，公众号正文容器
        // 默认 justify 把「仓库：」拉成「仓        库        ：」，URL 被劈成两行。
        // 整篇文档（带外壳）缺这一条是硬失败，否则一份旧产物能照样推进后台。
        let report = audit_html(
            Path::new("eighteen.html"),
            concat!(
                r#"<html><body><section style="font-size: 15px; line-height: 1.9;">"#,
                r#"<section style="border-left: 4px solid #ccc;">"#,
                r#"<p><strong>仓库</strong>：github.com/qiaopengjun5162/moonpub</p>"#,
                r#"</section></section></body></html>"#,
            ),
        );

        assert!(!report.passed);
        assert!(
            report
                .errors
                .iter()
                .any(|error| error.contains("text-align")),
            "报错要说清是 text-align，errors: {:?}",
            report.errors
        );
    }

    #[test]
    fn layout_audit_warns_when_body_fragment_lacks_text_align() {
        // 正文片段（`:::` 内容块）的第一块不是文章根，归属判不了，只警告不拦。
        let report = audit_html(
            Path::new("fragment.html"),
            r#"<section style="margin: 2em 0;"><p>正文</p></section>"#,
        );

        assert!(report.passed, "errors: {:?}", report.errors);
        assert!(
            report
                .warnings
                .iter()
                .any(|warning| warning.contains("text-align")),
            "warnings: {:?}",
            report.warnings
        );
    }

    #[test]
    fn layout_audit_accepts_text_align_inherited_from_ancestor() {
        // `<body style="text-align:left">` 会被根 section 继承，不算漏写。
        // 用整篇文档：片段会降级成警告，那样这条用例就分不清「算上了祖先」
        // 和「压根没查」——受控变异里正是这样漏掉过一个变异体。
        let report = audit_html(
            Path::new("wrapped.html"),
            concat!(
                r#"<html><body style="text-align:left;"><section style="margin:0;">"#,
                r#"正文</section></body></html>"#,
            ),
        );

        assert!(report.passed, "errors: {:?}", report.errors);
    }

    #[test]
    fn layout_audit_rejects_text_align_justify() {
        let report = audit_html(
            Path::new("justify.html"),
            concat!(
                r#"<main style="text-align:left;"><section style="margin:0;">"#,
                r#"<p style="text-align: justify;">仓库：x</p></section></main>"#,
            ),
        );

        assert!(!report.passed);
        assert!(
            report
                .errors
                .iter()
                .any(|error| error.contains("text-align: justify")),
            "errors: {:?}",
            report.errors
        );
    }

    #[test]
    fn layout_audit_catches_blank_text_node_between_inline_tags() {
        // 2026-11-18 线上吞字事故的产物签名：后台删掉 `</strong> <code>` 之间的
        // 空白节点，读者看到两个词粘在一起。产物级审计必须能抓住旧二进制的 HTML。
        let report = audit_html(
            Path::new("glued.html"),
            r#"<section style="text-align:left;"><p><strong>npx</strong> <code>tsx</code></p></section>"#,
        );

        assert!(!report.passed);
        assert!(
            report
                .errors
                .iter()
                .any(|e| e.contains("whitespace-only text node")),
            "errors: {:?}",
            report.errors
        );
    }

    #[test]
    fn layout_audit_catches_blank_text_node_with_cjk_before_it() {
        // 2026-12-24 实测：`moonpub health` 扫到旧文章 gzh-tools-roundup-2026.html
        // 时在 `blank_between_inline_tags` 里 panic——向回 24 字节取摘要落进
        // 中文字符中间。中文 3 字节/字、`</strong>` 恰好 9 字节，(L - 15) 总在
        // 边界上，所以混一个 2 字节字符（α）才复现得出来。
        let report = audit_html(
            Path::new("cjk.html"),
            r#"<section style="text-align:left;"><p><strong>中文α中中中中</strong> <code>tsx</code></p></section>"#,
        );

        assert!(!report.passed);
        assert!(
            report
                .errors
                .iter()
                .any(|e| e.contains("whitespace-only text node")),
            "errors: {:?}",
            report.errors
        );
    }

    #[test]
    fn layout_audit_allows_nbsp_between_inline_tags() {
        // `&nbsp;` 是字符引用、不是空白字符节点，后台会保留——这是正确写法。
        let report = audit_html(
            Path::new("nbsp.html"),
            r#"<section style="text-align:left;"><p><strong>npx</strong>&nbsp;<code>tsx</code></p></section>"#,
        );

        assert!(report.passed, "errors: {:?}", report.errors);
    }

    #[test]
    fn layout_audit_ignores_blank_node_before_block_tag() {
        // 空白后跟块级标签（p），后台删掉也不粘词——不该误报。
        let report = audit_html(
            Path::new("block.html"),
            r#"<section style="text-align:left;"><p>a</p> <p>b</p></section>"#,
        );

        assert!(report.passed, "errors: {:?}", report.errors);
    }

    #[test]
    fn layout_audit_outputs_text_and_json() {
        let report = audit_html(
            Path::new("page.html"),
            "<html><body><p>正文</p></body></html>",
        );

        let text = layout_audit_text(&report);

        assert!(text.contains("layout audit passed"));
        assert!(text.contains("warnings:"));
    }
}
