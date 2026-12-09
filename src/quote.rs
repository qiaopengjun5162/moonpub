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
fn yaml_escape(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace(['\r', '\n'], " ")
}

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

/// The cover style written into every quote article. `theme: mist` is a body
/// theme with no same-named cover style, so leaving `cover_style` out makes
/// `cover`/`ship` silently fall back to `editorial` (warm beige — on the
/// forbidden-yellow list). Writing an explicit, known, non-yellow style here
/// means a quote article is a finished artifact: no manual cover fix needed.
/// `geek-black` is the project's long-standing non-yellow cover default.
const QUOTE_COVER_STYLE: &str = "geek-black";

/// Shared frontmatter for both quote modes. One template so a field added
/// later cannot drift between the quote-only and quote+photos articles.
fn quote_frontmatter(title: &str, digest: &str) -> String {
    format!(
        "---\ntitle: \"{}\"\ndigest: \"{}\"\ndate: {}\ntheme: mist\ncover_style: {}\n---\n",
        yaml_escape(title),
        yaml_escape(digest),
        date_utc(std::time::SystemTime::now()),
        QUOTE_COVER_STYLE
    )
}

/// Build the full Markdown document (frontmatter + body). `digest` is a
/// shortened copy of the quote rather than invented marketing copy.
pub(crate) fn render_quote(quote: &str, source: Option<&str>) -> String {
    let title = title_from_quote(quote);
    let digest = truncate_chars(quote.trim(), 60);
    let body = render_quote_body(quote, source);
    format!("{}\n{}", quote_frontmatter(&title, &digest), body)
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
    format!("{}\n{}", quote_frontmatter(&title, &digest), body)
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
}
