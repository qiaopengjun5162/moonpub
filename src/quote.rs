//! Turn one sentence into a publishable, short WeChat article.
//!
//! Design contract (agreed with the user, 2026-12-09):
//! - The quote is reproduced verbatim. Nothing is expanded, polished,
//!   summarised or attributed to someone the user did not name.
//! - A source line is written **only** when the caller supplies one. Without
//!   it, no "选自 / 出自 / 《》" marker may appear anywhere in the output —
//!   inventing a book or author is the exact failure this module prevents.
//! - The title is derived from the quote itself (no "第 N 天" counter, no
//!   invented theme words), truncated on char boundaries so Chinese and emoji
//!   are never cut in half.
//! - Local generation only; pushing to WeChat stays a separate, manual step.

use std::fs;
use std::path::{Path, PathBuf};

use crate::error::AppError;
use crate::timefmt::date_utc;

/// Maximum number of characters used for the article title when no explicit
/// title is supplied. Counted in `char`s, not bytes: a 24-char Chinese title is
/// 72 bytes and byte slicing would produce invalid UTF-8 or a mangled glyph.
const TITLE_CHARS: usize = 24;

/// Escape a value for a double-quoted YAML scalar.
///
/// Backslash and double quote are the two characters that can break out of a
/// YAML double-quoted string. Newlines are folded to spaces (a literal newline
/// inside `"..."` is illegal YAML), which is safe for a one-line quote and
/// keeps the frontmatter parseable.
/// Truncate on a char boundary, appending an ellipsis only when text was cut.
/// Byte-slicing user-facing strings is forbidden by the project's string
/// boundary rule; this keeps Chinese, emoji and combining marks intact.
pub(crate) fn truncate_chars(text: &str, max: usize) -> String {
    let mut chars = text.chars();
    let head: String = chars.by_ref().take(max).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

/// Derive a title from the quote: trim whitespace, collapse internal newlines,
/// then prefer the first sentence-ending clause when it is short enough. The
/// reference account titles each entry with a short question ("心能静止不动
/// 吗？"), not a byte-sliced fragment of the paragraph. A long first clause
/// still falls back to a char-safe truncation so no glyph is cut in half.
pub(crate) fn title_from_quote(quote: &str) -> String {
    let flat = quote.trim().replace(['\r', '\n'], " ");
    let punct = |c: char| matches!(c, '。' | '！' | '？' | '；' | '!' | '?' | ';');

    // Find the first sentence-ending punctuation on a char boundary. Keeping
    // the boundary index (not a byte count guessed from a trimmed substring)
    // lets us slice safely even with Chinese and emoji before it.
    if let Some((end, mark)) = flat.char_indices().find(|(_, c)| punct(*c)) {
        let clause = flat[..end].trim();
        if !clause.is_empty() && clause.chars().count() <= TITLE_CHARS {
            return format!("{clause}{mark}");
        }
    }
    truncate_chars(&flat, TITLE_CHARS)
}

/// The Markdown body. The quote is emitted verbatim inside a blockquote; the
/// source line exists only if `source` is `Some` and non-blank.
pub(crate) fn render_quote_body(quote: &str, source: Option<&str>) -> String {
    let mut out = String::new();
    // Each physical line gets its own `> ` prefix so a multi-line quote stays
    // inside the blockquote when Markdown renders it. The characters of the
    // quote itself are never altered — only the blockquote marker is added.
    for line in quote.trim().lines() {
        out.push_str("> ");
        out.push_str(line);
        out.push('\n');
    }

    if let Some(source) = source.map(str::trim).filter(|s| !s.is_empty()) {
        out.push_str("\n> —— ");
        out.push_str(source);
        out.push('\n');
    }
    out
}

// ---------------------------------------------------------------------------
// 引文/书摘固定版式（`layout: quote`）
//
// 2026-12-13 用户拿参考号 mp.weixin.qq.com/s/kzoJJK4e-Zh0un8-ZsLfnQ 逐项比对排版，
// 要求「它用什么我们就用什么 什么字体 什么颜色 抄啊」。当时的产物是手改 HTML，
// 每次重渲都被打回 mist 主题。这里把那份手改版式固化：字体栈、字号、行高、
// 颜色、间距、墨枝装饰全部写死在常量里，渲染只填内容，不再受主题支配。
//
// 版式结构（与参考号逐项对齐）：
//   题头图 55% 宽居中（可选）
//   → 书名 24px/1.2 蓝 rgb(0,110,145) 居中
//   → 副行 20px/1.8 同色居中
//   → 墨枝小图 23% 宽居中（内置）
//   → 正文 20px/1.8 rgb(62,62,62) 两端对齐，section padding 25px 0 20px
//   → 出处 16px/1.2 #8c8c8c 居中
// ---------------------------------------------------------------------------

/// 内置墨枝装饰图（618×241，白底黑线），抄自参考号正文中间那张 23% 宽小图。
/// 渲染时落到文章目录，`push` 会像其它本地图一样自动上传微信图床。
const QUOTE_ORNAMENT_BYTES: &[u8] = include_bytes!("../assets/quote-ornament.png");

/// 内置装饰图落盘后的文件名（文章目录下的相对引用）。
pub(crate) const QUOTE_ORNAMENT_FILE: &str = "quote-ornament.png";

/// 参考号实测的字体栈与配色。改这里等于改整版排版，别再往每篇文章里手写。
const QUOTE_FONT_STACK: &str = "-apple-system,BlinkMacSystemFont,'PingFang SC','Hiragino Sans GB','Microsoft YaHei',sans-serif";
/// 书名/副行的蓝。参考号 `getComputedStyle` 实测值。
const QUOTE_BLUE: &str = "rgb(0,110,145)";
/// 正文深灰。参考号同样是 `rgb(62,62,62)` 而不是纯黑。
const QUOTE_TEXT_COLOR: &str = "rgb(62,62,62)";
/// 出处灰。
const QUOTE_SOURCE_COLOR: &str = "#8c8c8c";

/// 解析后的引文正文：段落 + 出处。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct QuoteSections {
    pub paragraphs: Vec<String>,
    pub source: Option<String>,
}

/// 把 Markdown 正文读成「段落 + 出处」。
///
/// 规则与 [`render_quote_body`] 对称：
/// - `> ` 前缀被剥掉（允许 `>` 后无空格）；
/// - 以 `——` 开头的行是出处，只保留破折号之后的内容；
/// - 空行分段；
/// - 同一段内的多行是排版折行，不是语义换行，直接拼回一段（加空格会在中文里
///   凭空多出间距，加换行会把一段话拆散）。
pub(crate) fn parse_quote_body(body: &str) -> QuoteSections {
    let mut sections = QuoteSections::default();
    let mut current = String::new();

    let flush = |current: &mut String, paragraphs: &mut Vec<String>| {
        let text = current.trim();
        if !text.is_empty() {
            paragraphs.push(text.to_owned());
        }
        current.clear();
    };

    for raw in body.lines() {
        let line = raw.trim_start();
        let line = line.strip_prefix('>').unwrap_or(line).trim();
        if line.is_empty() {
            flush(&mut current, &mut sections.paragraphs);
            continue;
        }
        if let Some(rest) = line.strip_prefix("——") {
            flush(&mut current, &mut sections.paragraphs);
            let source = rest.trim();
            if !source.is_empty() {
                sections.source = Some(source.to_owned());
            }
            continue;
        }
        current.push_str(line);
    }
    flush(&mut current, &mut sections.paragraphs);
    sections
}

/// 渲染一段居中、指定宽度、指定底边距的区块（题头图 / 饰图的共同外框）。
fn centered_block(inner: &str, width_pct: u32, padding_bottom: u32) -> String {
    format!(
        "  <section style=\"text-align:left;display:flex;flex-flow:row;width:100%;align-self:flex-start;padding:0 0 {padding_bottom}px;box-sizing:border-box;\">\n    <section style=\"text-align:center;margin-top:10px;margin-bottom:10px;line-height:0;width:100%;box-sizing:border-box;\">\n      <section style=\"max-width:100%;vertical-align:middle;display:inline-block;line-height:0;width:{width_pct}%;height:auto;box-sizing:border-box;\">\n        {inner}\n      </section>\n    </section>\n  </section>\n"
    )
}

/// 一行居中的大字/副行。
fn centered_line(text: &str, style: &str) -> String {
    format!(
        "  <section style=\"padding:0 0 30px;\">\n    <section style=\"text-align:center;{style}\">{text}</section>\n  </section>\n"
    )
}

/// 渲染 `layout: quote` 的正文 HTML（含外层 `<main>` 与 677px 容器）。
///
/// `dir` 是文章所在目录：内置饰图不存在时写进去，返回的 HTML 用相对文件名引用，
/// 这样 `push` 的本地图上传链路能直接接管。用户用 `ornament:` 指定了自己的图时，
/// 不写内置图，也不去碰用户的文件。
pub(crate) fn render_quote_article(
    front: &crate::article::Frontmatter,
    body: &str,
    dir: &Path,
) -> Result<String, AppError> {
    let sections = parse_quote_body(body);

    let ornament_ref = match front
        .ornament
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(custom) => custom.to_owned(),
        None => {
            let path = dir.join(QUOTE_ORNAMENT_FILE);
            if !path.exists() {
                fs::write(&path, QUOTE_ORNAMENT_BYTES).map_err(|source| AppError::Io {
                    path: path.clone(),
                    source,
                })?;
            }
            QUOTE_ORNAMENT_FILE.to_owned()
        }
    };

    let mut out = String::new();
    out.push_str(
        "<main style=\"box-sizing:border-box;max-width:677px;margin:0 auto;background:#ffffff;padding:12px 12px 24px;\">\n",
    );
    out.push_str(&format!(
        "<section style=\"font-family:{QUOTE_FONT_STACK};font-size:20px;line-height:1.8;padding:0 5px;box-sizing:border-box;font-style:normal;font-weight:400;text-align:justify;color:{QUOTE_TEXT_COLOR};letter-spacing:normal;overflow-wrap:break-word;\">\n"
    ));

    if let Some(image) = front
        .header_image
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        let inner = format!(
            "<img src=\"{}\" style=\"vertical-align:middle;max-width:100%;width:100%;box-sizing:border-box;border-radius:4px;\" />",
            crate::html::escape(image)
        );
        out.push_str(&centered_block(&inner, 55, 30));
    }

    if let Some(heading) = front
        .heading
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        out.push_str(&centered_line(
            &crate::html::escape(heading),
            &format!("font-size:24px;line-height:1.2;color:{QUOTE_BLUE};"),
        ));
    }

    if let Some(subheading) = front
        .subheading
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        out.push_str(&centered_line(
            &crate::html::escape(subheading),
            &format!("font-size:20px;line-height:1.8;color:{QUOTE_BLUE};font-weight:400;"),
        ));
    }

    let ornament_inner = format!(
        "<img src=\"{}\" style=\"vertical-align:middle;max-width:100%;width:100%;box-sizing:border-box;\" />",
        crate::html::escape(&ornament_ref)
    );
    out.push_str(&centered_block(&ornament_inner, 23, 30));

    out.push_str("  <section style=\"padding:25px 0 20px;box-sizing:border-box;\">\n");
    for paragraph in &sections.paragraphs {
        out.push_str(&format!(
            "    <p style=\"margin:0;padding:0;text-align:justify;font-size:20px;line-height:1.8;color:{QUOTE_TEXT_COLOR};\">{}</p>\n",
            crate::html::escape(paragraph)
        ));
    }
    out.push_str("  </section>\n");

    if let Some(source) = &sections.source {
        out.push_str(&format!(
            "  <section style=\"padding:0 0 8px;text-align:center;\">\n    <section style=\"font-size:16px;line-height:1.2;color:{QUOTE_SOURCE_COLOR};text-align:center;\">{}</section>\n  </section>\n",
            crate::html::escape(source)
        ));
    }

    out.push_str("</section>\n</main>");
    Ok(out)
}

/// 给 `layout: quote` 的片段套上文档外壳。
///
/// 普通文章走 `render::wrap_preview_html`（灰底 + 白卡阴影）。引文版式要按公众号里
/// 的真实样子看，所以只补 doctype/head/body，不加任何预览装饰。
pub(crate) fn wrap_quote_document(fragment: &str) -> String {
    format!(
        "<!doctype html>\n<html lang=\"zh-CN\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>MoonPub Preview</title>\n</head>\n<body style=\"margin:0;background:#ffffff;padding:0;\">\n{fragment}\n</body>\n</html>\n"
    )
}

/// The cover style written into every quote article. `theme: mist` is a body
/// theme with no same-named cover style, so leaving `cover_style` out makes
/// `cover`/`ship` silently fall back to `editorial` (warm beige — on the
/// forbidden-yellow list). Writing an explicit, known, non-yellow style here
/// means a quote article is a finished artifact: no manual cover fix needed.
/// `geek-black` is the project's long-standing non-yellow cover default.
const QUOTE_COVER_STYLE: &str = "geek-black";

/// Shared frontmatter for both quote modes. One template so a field added
/// later cannot drift between the quote-only and quote+photos articles.
///
/// `layout: quote` only goes into the quote-only document: it selects the fixed
/// 引文 layout (20px/1.8 body, blue book line, 23% ornament, grey source) which
/// has no representation for the photo sections the combined mode appends.
fn quote_frontmatter(title: &str, digest: &str, quote_layout: bool) -> String {
    let layout = if quote_layout { "layout: quote\n" } else { "" };
    format!(
        "---\ntitle: \"{}\"\ndigest: \"{}\"\ndate: {}\ntheme: mist\ncover_style: {}\n{}---\n",
        crate::html::escape_yaml_double_quoted(title),
        crate::html::escape_yaml_double_quoted(digest),
        date_utc(std::time::SystemTime::now()),
        QUOTE_COVER_STYLE,
        layout
    )
}

/// Build the full Markdown document (frontmatter + body). `digest` is a
/// shortened copy of the quote rather than invented marketing copy.
pub(crate) fn render_quote(quote: &str, source: Option<&str>) -> String {
    let title = title_from_quote(quote);
    let digest = truncate_chars(quote.trim(), 60);
    let body = render_quote_body(quote, source);
    format!("{}\n{}", quote_frontmatter(&title, &digest, true), body)
}

/// Body for the combined mode: the quote first (verbatim blockquote + the
/// caller-supplied source only), then the fact-only photo sections.
///
/// The photo half is deliberately the memoir renderer unchanged — captions
/// keep their EXIF / file-mtime / unknown labels. Reusing it here is what
/// keeps "文件时间（非拍摄时间）" from silently becoming a capture claim when
/// a quote is wrapped around the same photos.
pub(crate) fn render_quote_with_photos_body(
    quote: &str,
    source: Option<&str>,
    photos: &[(crate::memoir::PhotoMeta, String)],
) -> String {
    let mut out = render_quote_body(quote, source);
    out.push('\n');
    out.push_str(&crate::memoir::render_memoir_body(photos));
    out
}

/// Full document for quote + photos. Title and digest come from the quote
/// alone: the photos are illustration, not something to invent a theme for.
pub(crate) fn render_quote_with_photos(
    quote: &str,
    source: Option<&str>,
    photos: &[(crate::memoir::PhotoMeta, String)],
) -> String {
    let title = title_from_quote(quote);
    let digest = truncate_chars(quote.trim(), 60);
    let body = render_quote_with_photos_body(quote, source, photos);
    format!("{}\n{}", quote_frontmatter(&title, &digest, false), body)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct QuoteOutput {
    pub path: PathBuf,
    pub title: String,
    pub has_source: bool,
    /// Number of photos included in combined mode; zero for quote-only.
    pub photos: usize,
    /// Files skipped by the memoir scanner (e.g. HEIC), surfaced to the user.
    pub skipped: Vec<crate::memoir::SkippedPhoto>,
}

/// Generate a quote article into `<articles_root>/Articles/drafts/`.
///
/// The filename slug comes from [`crate::intake::slugify_shared`], which keeps
/// Chinese characters but drops path separators and other unsafe characters —
/// reusing `draft_article_path` here would let punctuation in the quote become
/// part of a path. An existing file is refused rather than overwritten.
pub(crate) fn generate_quote(
    articles_root: &Path,
    quote: &str,
    source: Option<&str>,
) -> Result<QuoteOutput, AppError> {
    let quote = quote.trim();
    if quote.is_empty() {
        return Err(AppError::MissingValue("quote <一句话>"));
    }

    let title = title_from_quote(quote);
    let slug = crate::intake::slugify_shared(&title);
    let drafts = articles_root.join("Articles").join("drafts");
    fs::create_dir_all(&drafts).map_err(|error| AppError::Io {
        path: drafts.clone(),
        source: error,
    })?;
    let path = drafts.join(format!("{slug}.md"));
    if path.exists() {
        return Err(AppError::Io {
            path,
            source: std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                "quote article already exists",
            ),
        });
    }

    let document = render_quote(quote, source);
    fs::write(&path, document).map_err(|error| AppError::Io {
        path: path.clone(),
        source: error,
    })?;

    Ok(QuoteOutput {
        path,
        title,
        has_source: source.map(str::trim).is_some_and(|s| !s.is_empty()),
        photos: 0,
        skipped: Vec::new(),
    })
}

/// Generate a combined article: the quote at the top, then a photo collection
/// from `photos_dir` grouped by year-month with facts-only captions.
///
/// Unlike quote-only (a single file under `Articles/drafts/`), combined mode
/// writes a self-contained directory `<articles_root>/<slug>/{index.md,assets/}`
/// — the same layout `memoir` uses — because the images must travel with the
/// article. An existing `index.md` is refused rather than overwritten.
pub(crate) fn generate_quote_with_photos(
    articles_root: &Path,
    quote: &str,
    source: Option<&str>,
    photos_dir: &Path,
) -> Result<QuoteOutput, AppError> {
    let quote = quote.trim();
    if quote.is_empty() {
        return Err(AppError::MissingValue("quote <一句话>"));
    }

    let scan = crate::memoir::scan_photos(photos_dir)?;
    if scan.photos.is_empty() {
        return Err(AppError::MissingValue(
            "quote --photos <dir> 里没有可处理的 jpg/jpeg/png/webp 照片",
        ));
    }

    let title = title_from_quote(quote);
    let slug = crate::intake::slugify_shared(&title);
    let article_dir = articles_root.join(&slug);
    let article_path = article_dir.join("index.md");
    if article_path.exists() {
        return Err(AppError::Io {
            path: article_path,
            source: std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                "quote article already exists",
            ),
        });
    }

    let pairs = crate::memoir::copy_photos_to_assets(&scan.photos, &article_dir)?;
    let document = render_quote_with_photos(quote, source, &pairs);
    fs::write(&article_path, document).map_err(|error| AppError::Io {
        path: article_path.clone(),
        source: error,
    })?;

    Ok(QuoteOutput {
        path: article_path,
        title,
        has_source: source.map(str::trim).is_some_and(|s| !s.is_empty()),
        photos: scan.photos.len(),
        skipped: scan.skipped,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_helpers::temp_root;

    #[test]
    fn truncate_chars_never_cuts_a_multibyte_character() {
        assert_eq!(truncate_chars("一二三四五", 3), "一二三…");
        assert_eq!(truncate_chars("一二三", 3), "一二三");
        assert_eq!(truncate_chars("🎲🎲🎲🎲", 2), "🎲🎲…");
        assert_eq!(truncate_chars("", 3), "");
    }

    #[test]
    fn title_from_quote_flattens_newlines_and_trims() {
        assert_eq!(title_from_quote("  第一行\n第二行  "), "第一行 第二行");
        assert_eq!(title_from_quote("心能静止不动吗？"), "心能静止不动吗？");
    }

    #[test]
    fn title_prefers_the_first_short_sentence_over_a_byte_sliced_fragment() {
        let quote = "心能静止不动吗？当你看到这个问题，看到必须拥有这种精微、敏锐、完全安静的心。";
        assert_eq!(title_from_quote(quote), "心能静止不动吗？");
        // A first clause longer than the cap falls back to char-safe truncation.
        let long =
            "这是一个非常非常非常非常非常非常非常非常长的开场没有句号就一直说下去然后才结束。";
        let title = title_from_quote(long);
        assert!(title.ends_with('…'), "{title}");
        assert!(title.chars().count() <= TITLE_CHARS + 1, "{title}");
    }

    #[test]
    fn quote_is_reproduced_verbatim_in_body() {
        let quote = "知之为知之，不知为不知，是知也。";
        let body = render_quote_body(quote, None);
        assert!(body.contains(quote), "body: {body}");
    }

    #[test]
    fn no_source_means_no_invented_attribution() {
        let document = render_quote("一句话，没有出处。", None);
        for marker in ["选自", "出自", "《", "》", "——"] {
            assert!(
                !document.contains(marker),
                "without --source the output must not contain {marker:?}: {document}"
            );
        }
    }

    #[test]
    fn quote_articles_ship_with_a_known_non_yellow_cover_style() {
        // A quote article must be a finished artifact: `theme: mist` has no
        // same-named cover style, so without an explicit cover_style the
        // cover/ship chain silently falls back to `editorial` (warm beige).
        for document in [
            render_quote("一句话。", None),
            render_quote_with_photos("一句话。", None, &[]),
        ] {
            assert!(
                document.contains("cover_style: geek-black"),
                "both quote modes must carry an explicit cover style: {document}"
            );
        }
        // The written name must be a real cover style and not on the
        // forbidden-yellow list — otherwise we'd swap one broken default for
        // another. cover's own tests guard the resolution chain from here.
        let style = crate::cover::style_from_name(Some(QUOTE_COVER_STYLE));
        assert!(
            !crate::cover::style_is_yellowish(style),
            "quote cover must not resolve to a forbidden-yellow style"
        );
        assert_ne!(style, crate::cover::CoverStyle::Editorial);
    }

    #[test]
    fn source_is_written_only_when_supplied() {
        let with_source = render_quote("心能静止不动吗？", Some("《智慧的觉醒》"));
        assert!(with_source.contains("—— 《智慧的觉醒》"), "{with_source}");

        let blank_source = render_quote("心能静止不动吗？", Some("   "));
        assert!(!blank_source.contains("——"), "{blank_source}");
    }

    #[test]
    fn yaml_special_characters_do_not_break_frontmatter() {
        let quote = "他说：\"这就是\\全部\"。";
        let document = render_quote(quote, None);
        assert!(document.contains("\\\"这就是\\\\全部\\\""), "{document}");
        // A literal newline inside a quoted YAML scalar would break parsing;
        // it must be folded before it reaches the frontmatter.
        let multiline = render_quote("第一行\n第二行", None);
        // If the newline survived into the YAML scalar, the title value would
        // be split across two lines and this exact single-line field would be
        // absent. Folding it to a space keeps the frontmatter parseable.
        assert!(
            multiline.contains("title: \"第一行 第二行\""),
            "{multiline}"
        );
        assert!(!multiline.contains("第一行\n第二行"));
    }

    #[test]
    fn generate_quote_writes_local_article_with_safe_slug() -> Result<(), Box<dyn std::error::Error>>
    {
        let root = temp_root("quote-generate")?;
        let quote = "心能静止不动吗？/ 这是一段带斜杠的话";
        let output = generate_quote(&root, quote, Some("《智慧的觉醒》"))?;

        assert!(output.path.exists());
        assert!(output.has_source);
        assert!(
            output
                .path
                .file_name()
                .is_some_and(|n| !n.to_string_lossy().contains('/'))
        );
        let written = fs::read_to_string(&output.path)?;
        assert!(written.contains(quote.trim()), "{written}");
        Ok(())
    }

    #[test]
    fn generate_quote_refuses_empty_quote() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("quote-empty")?;
        assert!(matches!(
            generate_quote(&root, "   ", None),
            Err(AppError::MissingValue(_))
        ));
        Ok(())
    }

    #[test]
    fn generate_quote_refuses_to_overwrite_existing_article()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("quote-existing")?;
        let quote = "同一句话";
        generate_quote(&root, quote, None)?;
        assert!(generate_quote(&root, quote, None).is_err());
        Ok(())
    }

    fn photo(year: i32, month: u32) -> (crate::memoir::PhotoMeta, String) {
        (
            crate::memoir::PhotoMeta {
                path: PathBuf::from(format!("/tmp/{year}-{month}.jpg")),
                size: Some((100, 200)),
                year_month: Some((year, month)),
                source: crate::memoir::TimeSource::Exif,
            },
            format!("assets/{year}-{month}.jpg"),
        )
    }

    #[test]
    fn combined_body_keeps_quote_first_then_fact_only_photos() {
        let pairs = vec![photo(2019, 5), photo(2024, 3)];
        let body = render_quote_with_photos_body("知之为知之，不知为不知。", None, &pairs);
        let quote_at = body.find("知之为知之").expect("quote present");
        let first_photo_at = body.find("2019 年 5 月").expect("first group present");
        let last_photo_at = body.find("2024 年 3 月").expect("second group present");
        assert!(quote_at < first_photo_at && first_photo_at < last_photo_at);
        // Photo captions keep the memoir facts-only labels, not invented prose.
        assert!(body.contains("拍摄时间 2019 年 5 月 · 100×200"));
        assert!(!body.contains("选自") && !body.contains("——"));
    }

    #[test]
    fn combined_body_still_honours_source_and_no_source_rules() {
        let pairs = vec![photo(2020, 1)];
        let with = render_quote_with_photos("一句话。", Some("《论语》"), &pairs);
        assert!(with.contains("—— 《论语》"));

        let without = render_quote_with_photos("一句话。", None, &pairs);
        for marker in ["选自", "出自", "《", "》", "——"] {
            assert!(
                !without.contains(marker),
                "combined mode without --source must not contain {marker:?}: {without}"
            );
        }
    }

    #[test]
    fn combined_body_file_time_photo_is_labelled_not_a_capture_claim() {
        let mut meta = photo(2022, 7).0;
        meta.source = crate::memoir::TimeSource::FileMtime;
        let body =
            render_quote_with_photos_body("一句话。", None, &[(meta, "assets/a.jpg".into())]);
        assert!(
            body.contains("文件时间 2022 年 7 月（非拍摄时间）"),
            "{body}"
        );
        assert!(!body.contains("拍摄时间 2022"), "{body}");
    }

    #[test]
    fn generate_quote_with_photos_writes_self_contained_article()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("quote-photos")?;
        let photos = root.join("photos");
        fs::create_dir_all(&photos)?;
        let image = photos.join("a.jpg");
        // The scanner only needs the extension and readable bytes; the
        // existing EXIF fixture tests cover time extraction separately.
        fs::write(&image, b"not-a-real-jpeg")?;

        let output =
            generate_quote_with_photos(&root, "心能静止下来吗？", Some("《智慧的觉醒》"), &photos)?;
        assert_eq!(output.photos, 1);
        assert!(output.has_source);
        assert!(output.path.exists());
        let article = fs::read_to_string(&output.path)?;
        assert!(article.contains("> 心能静止下来吗？"));
        assert!(article.contains("—— 《智慧的觉醒》"));
        assert!(article.contains("![文件时间"));
        // The asset was copied next to index.md, so the article is portable.
        assert!(
            output
                .path
                .parent()
                .unwrap()
                .join("assets")
                .join("0001.jpg")
                .exists()
        );
        Ok(())
    }

    #[test]
    fn generate_quote_with_photos_refuses_empty_folder_and_overwrite()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("quote-photos-empty")?;
        let photos = root.join("photos");
        fs::create_dir_all(&photos)?;
        assert!(matches!(
            generate_quote_with_photos(&root, "一句话", None, &photos),
            Err(AppError::MissingValue(_))
        ));

        let image = photos.join("a.png");
        fs::write(&image, b"bytes")?;
        generate_quote_with_photos(&root, "同一句话", None, &photos)?;
        assert!(generate_quote_with_photos(&root, "同一句话", None, &photos).is_err());
        Ok(())
    }

    // -- 引文固定版式（layout: quote） --------------------------------------

    fn quote_front() -> crate::article::Frontmatter {
        crate::article::Frontmatter {
            layout: Some("quote".into()),
            heading: Some("人生智慧录".into()),
            subheading: Some("［德］叔本华　著　胡百华　译".into()),
            header_image: Some("head-book.png".into()),
            ..Default::default()
        }
    }

    #[test]
    fn quote_layout_is_opt_in_by_exact_name() {
        let mut front = crate::article::Frontmatter::default();
        assert!(!front.is_quote_layout());
        front.layout = Some("  quote  ".into());
        assert!(front.is_quote_layout());
        // 拼错或大小写混写不能悄悄改掉整篇排版。
        for wrong in ["quotes", "Quote", "layuot", ""] {
            front.layout = Some(wrong.into());
            assert!(
                !front.is_quote_layout(),
                "{wrong:?} must not enable the layout"
            );
        }
    }

    #[test]
    fn parse_quote_body_splits_source_and_paragraphs() {
        let body = "> 第一段\n> 折行的后半句。\n>\n> 第二段。\n\n> —— 选自　叔本华《人生智慧录》\n";
        let parsed = parse_quote_body(body);
        assert_eq!(
            parsed.paragraphs,
            vec!["第一段折行的后半句。".to_owned(), "第二段。".to_owned()]
        );
        assert_eq!(parsed.source.as_deref(), Some("选自　叔本华《人生智慧录》"));
    }

    #[test]
    fn parse_quote_body_without_source_leaves_source_empty() {
        let parsed = parse_quote_body("> 一句话。");
        assert_eq!(parsed.paragraphs, vec!["一句话。".to_owned()]);
        assert!(parsed.source.is_none());
    }

    #[test]
    fn quote_layout_html_carries_the_reference_metrics() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("quote-layout-metrics")?;
        let dir = root.join("Articles").join("ready");
        fs::create_dir_all(&dir)?;

        let html = render_quote_article(
            &quote_front(),
            "> 所谓人生的幸福和艰辛。\n\n> —— 选自　叔本华《人生智慧录》",
            &dir,
        )?;

        // 外层容器与正文段落的实测参数（参考号 getComputedStyle 取值）。
        assert!(html.contains("max-width:677px"), "{html}");
        assert!(html.contains("font-size:20px;line-height:1.8"), "{html}");
        assert!(html.contains("rgb(62,62,62)"), "{html}");
        assert!(html.contains("letter-spacing:normal"), "{html}");
        assert!(html.contains("text-align:justify"), "{html}");
        // 书名蓝、24px；饰图 23%；出处 16px 灰。
        assert!(
            html.contains("font-size:24px;line-height:1.2;color:rgb(0,110,145)"),
            "{html}"
        );
        assert!(html.contains("width:23%"), "{html}");
        assert!(
            html.contains("font-size:16px;line-height:1.2;color:#8c8c8c"),
            "{html}"
        );
        // 题头图 55%。
        assert!(html.contains("width:55%"), "{html}");
        assert!(html.contains("head-book.png"), "{html}");
        // 内置饰图落盘，HTML 用相对文件名引用，push 才能接管上传。
        assert!(html.contains(QUOTE_ORNAMENT_FILE), "{html}");
        assert!(dir.join(QUOTE_ORNAMENT_FILE).is_file());
        // 正文原样出现，没有被改写。
        assert!(html.contains("所谓人生的幸福和艰辛。"), "{html}");
        assert!(html.contains("选自　叔本华《人生智慧录》"), "{html}");
        Ok(())
    }

    #[test]
    fn quote_layout_omits_blocks_the_caller_did_not_supply()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("quote-layout-minimal")?;
        let dir = root.join("a");
        fs::create_dir_all(&dir)?;
        let front = crate::article::Frontmatter {
            layout: Some("quote".into()),
            ..Default::default()
        };

        let html = render_quote_article(&front, "> 一句话。", &dir)?;
        assert!(!html.contains("width:55%"), "{html}");
        assert!(!html.contains("rgb(0,110,145)"), "{html}");
        assert!(!html.contains("#8c8c8c"), "{html}");
        // 饰图仍在内置默认上：这是版式的固定部分，不是可选内容。
        assert!(html.contains("width:23%"), "{html}");
        Ok(())
    }

    #[test]
    fn quote_layout_escapes_content_and_keeps_custom_ornament()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("quote-layout-escape")?;
        let dir = root.join("b");
        fs::create_dir_all(&dir)?;
        let front = crate::article::Frontmatter {
            layout: Some("quote".into()),
            heading: Some("A < B".into()),
            ornament: Some("my-branch.png".into()),
            ..Default::default()
        };

        let html = render_quote_article(&front, "> 5 < 7 且 8 > 3。", &dir)?;
        assert!(html.contains("A &lt; B"), "{html}");
        assert!(html.contains("5 &lt; 7 且 8 &gt; 3。"), "{html}");
        // 用户指定了饰图就不再写内置图，避免覆盖用户文件。
        assert!(html.contains("my-branch.png"), "{html}");
        assert!(!dir.join(QUOTE_ORNAMENT_FILE).exists());
        Ok(())
    }
}
