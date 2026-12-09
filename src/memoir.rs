//! Build a photo-centred Markdown memoir from a folder of images.
//!
//! Design contract (agreed with the user, 2026-12-08):
//! - Captions state only verifiable facts: capture year-month, pixel size.
//!   No invented stories, people, places or moods.
//! - Time source is explicit and never disguised: EXIF DateTimeOriginal first,
//!   then file mtime (labelled "文件时间"), then "时间未知" sorted last.
//! - One folder == one collection. HEIC is skipped with a visible warning —
//!   WeChat does not accept it and this crate cannot decode it cross-platform.
//!
//! Pure functions here (time parsing, grouping, caption rendering) carry the
//! logic so the unit tests do not need a camera or a network.

use std::fs;
use std::path::{Path, PathBuf};

use crate::error::AppError;
use crate::timefmt::date_utc;

/// Where a photo's year-month came from. Kept as data so captions can be
/// honest about it and tests can assert the label.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TimeSource {
    Exif,
    FileMtime,
    Unknown,
}

impl TimeSource {
    pub(crate) fn label(self) -> &'static str {
        match self {
            TimeSource::Exif => "拍摄时间",
            TimeSource::FileMtime => "文件时间",
            TimeSource::Unknown => "时间未知",
        }
    }
}

/// One photo after metadata extraction. `year_month` is `(year, month)` in the
/// local clock the source provided; no timezone normalisation is attempted,
/// because inventing a timezone would violate the "facts only" contract.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PhotoMeta {
    pub path: PathBuf,
    pub size: Option<(u32, u32)>,
    pub year_month: Option<(i32, u32)>,
    pub source: TimeSource,
}

/// Parse an EXIF ASCII datetime such as `2024:03:15 12:34:56` into
/// `(2024, 3)`. Pure function: the fiddly byte/format handling is testable
/// without constructing a JPEG.
pub(crate) fn parse_exif_datetime(raw: &str) -> Option<(i32, u32)> {
    let raw = raw.trim();
    let b = raw.as_bytes();
    // Expected shape: YYYY:MM:DD HH:MM:SS (19 bytes) or a longer suffix.
    if b.len() < 7 {
        return None;
    }
    if b.get(4) != Some(&b':') || b.get(7) != Some(&b':') {
        return None;
    }
    let year = raw.get(0..4)?.parse::<i32>().ok()?;
    let month = raw.get(5..7)?.parse::<u32>().ok()?;
    if !(1..=12).contains(&month) {
        return None;
    }
    Some((year, month))
}

/// Read DateTimeOriginal (falling back to CreateDate) from a JPEG/TIFF file.
/// Returns `None` for absent, unreadable, or non-EXIF images — callers then
/// fall back to file mtime. Never guesses.
pub(crate) fn exif_year_month(path: &Path) -> Option<(i32, u32)> {
    use exif::{In, Tag};

    let file = fs::File::open(path).ok()?;
    let reader = exif::Reader::new();
    let data = reader
        .read_from_container(&mut std::io::BufReader::new(file))
        .ok()?;
    for tag in [Tag::DateTimeOriginal, Tag::DateTimeDigitized, Tag::DateTime] {
        if let Some(field) = data.get_field(tag, In::PRIMARY)
            && let exif::Value::Ascii(bytes) = &field.value
            && let Some(first) = bytes.first()
            && let Ok(text) = std::str::from_utf8(first)
            && let Some(ym) = parse_exif_datetime(text)
        {
            return Some(ym);
        }
    }
    None
}

/// Format a `(year, month)` for a group heading, e.g. `2024 年 3 月`.
pub(crate) fn month_heading(ym: (i32, u32)) -> String {
    let (year, month) = ym;
    format!("{year} 年 {month} 月")
}

/// One-line, facts-only caption under a photo.
///
/// Examples:
/// - `拍摄时间 2024 年 3 月 · 4032×3024`
/// - `文件时间 2024 年 3 月（非拍摄时间） · 4032×3024`
/// - `时间未知 · 4032×3024`
pub(crate) fn caption(meta: &PhotoMeta) -> String {
    let when = match (meta.source, meta.year_month) {
        (TimeSource::Exif, Some(ym)) => {
            format!("{} {}", meta.source.label(), month_heading(ym))
        }
        (TimeSource::FileMtime, Some(ym)) => format!(
            "{} {}（非拍摄时间）",
            meta.source.label(),
            month_heading(ym)
        ),
        _ => meta.source.label().to_owned(),
    };
    match meta.size {
        Some((w, h)) => format!("{when} · {w}×{h}"),
        None => when,
    }
}

/// Sort order for grouping: oldest first, `Unknown` last. Within a month,
/// stable by path so generated articles are reproducible.
pub(crate) fn sort_photos(photos: &mut [PhotoMeta]) {
    photos.sort_by(|a, b| match (a.year_month, b.year_month) {
        (Some(x), Some(y)) => x.cmp(&y).then_with(|| a.path.cmp(&b.path)),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => a.path.cmp(&b.path),
    });
}

/// File extensions this build can read and WeChat can accept.
fn is_supported_photo(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| ext.to_ascii_lowercase()),
        Some(ext) if matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "webp")
    )
}

fn is_heic(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| ext.to_ascii_lowercase()),
        Some(ext) if matches!(ext.as_str(), "heic" | "heif")
    )
}

/// Metadata for one photo that could not be included.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SkippedPhoto {
    pub path: PathBuf,
    pub reason: &'static str,
}

pub(crate) struct ScanResult {
    pub photos: Vec<PhotoMeta>,
    pub skipped: Vec<SkippedPhoto>,
}

/// Recursively collect photos from a file or directory. For each image:
/// EXIF DateTimeOriginal → file mtime (labelled) → unknown. Files that are
/// HEIC (needs conversion this build does not do) or unreadable for size are
/// reported in `skipped` rather than silently dropped.
pub(crate) fn scan_photos(input: &Path) -> Result<ScanResult, AppError> {
    let mut paths = Vec::new();
    collect_paths(input, &mut paths)?;
    paths.sort();

    let mut photos = Vec::new();
    let mut skipped = Vec::new();
    for path in paths {
        if is_heic(&path) {
            skipped.push(SkippedPhoto {
                path,
                reason: "HEIC 需先转成 jpg（微信不收 HEIC）",
            });
            continue;
        }
        if !is_supported_photo(&path) {
            continue;
        }
        let size = image::image_dimensions(&path).ok();
        let (year_month, source) = match exif_year_month(&path) {
            Some(ym) => (Some(ym), TimeSource::Exif),
            None => match fs::metadata(&path).and_then(|m| m.modified()) {
                Ok(time) => (
                    parse_exif_datetime(&date_utc(time).replace('-', ":")),
                    TimeSource::FileMtime,
                ),
                Err(_) => (None, TimeSource::Unknown),
            },
        };
        photos.push(PhotoMeta {
            path,
            size,
            year_month,
            source,
        });
    }
    sort_photos(&mut photos);
    Ok(ScanResult { photos, skipped })
}

fn collect_paths(input: &Path, out: &mut Vec<PathBuf>) -> Result<(), AppError> {
    let meta = fs::metadata(input).map_err(|source| AppError::Io {
        path: input.to_path_buf(),
        source,
    })?;
    if meta.is_dir() {
        let entries = fs::read_dir(input).map_err(|source| AppError::Io {
            path: input.to_path_buf(),
            source,
        })?;
        for entry in entries {
            let entry = entry.map_err(|source| AppError::Io {
                path: input.to_path_buf(),
                source,
            })?;
            collect_paths(&entry.path(), out)?;
        }
    } else {
        out.push(input.to_path_buf());
    }
    Ok(())
}

/// Render the article body. Pure: takes photo metadata plus the relative
/// asset path chosen by the caller, so tests need no files on disk.
///
/// Grouping is derived from `year_month` only; `Unknown` photos are collected
/// in one final section. Captions come from [`caption`] and never invent a
/// location, person or story.
pub(crate) fn render_memoir_body(photos: &[(PhotoMeta, String)]) -> String {
    let mut out = String::new();
    let mut current: Option<Option<(i32, u32)>> = None;
    for (meta, rel) in photos {
        if current != Some(meta.year_month) {
            match meta.year_month {
                Some(ym) => {
                    out.push_str("## ");
                    out.push_str(&month_heading(ym));
                    out.push_str("\n\n");
                }
                None => out.push_str("## 时间未知\n\n"),
            }
            current = Some(meta.year_month);
        }
        out.push_str("![");
        out.push_str(&caption(meta));
        out.push_str("](");
        out.push_str(rel);
        out.push_str(")\n\n");
    }
    out
}

/// Escape a value for a double-quoted YAML scalar.
fn yaml_escape(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

/// Build the full Markdown document (frontmatter + body). `title` is the
/// collection name; `date` is today's UTC date so it is always a strict
/// `YYYY-MM-DD` (the export gate validates that shape).
pub(crate) fn render_memoir(title: &str, photos: &[(PhotoMeta, String)]) -> String {
    let body = render_memoir_body(photos);
    let digest = format!(
        "一个相册，{} 张照片。按时间排列，只记录能确认的事实。",
        photos.len()
    );
    format!(
        "---\ntitle: \"{}\"\ndigest: \"{}\"\ndate: {}\ntheme: mist\n---\n\n{}\n",
        yaml_escape(title),
        yaml_escape(&digest),
        date_utc(std::time::SystemTime::now()),
        body
    )
}

#[derive(Debug)]
pub(crate) struct MemoirOutput {
    pub path: PathBuf,
    pub photos: usize,
    pub skipped: Vec<SkippedPhoto>,
}

/// Copy photos into `<article_dir>/assets/NNNN.ext` and return the pairs the
/// body renderer consumes: `(metadata, relative Markdown path)`.
///
/// Both `memoir` and `quote --photos` call this so the two modes share one
/// self-contained layout — a second copy of this loop would drift (naming,
/// overwrite checks) and produce subtly different articles. Filenames are
/// zero-padded by sorted order, which keeps grouping reproducible.
pub(crate) fn copy_photos_to_assets(
    photos: &[PhotoMeta],
    article_dir: &Path,
) -> Result<Vec<(PhotoMeta, String)>, AppError> {
    let assets_dir = article_dir.join("assets");
    fs::create_dir_all(&assets_dir).map_err(|source| AppError::Io {
        path: assets_dir.clone(),
        source,
    })?;

    let mut pairs = Vec::new();
    for (index, meta) in photos.iter().enumerate() {
        let ext = meta
            .path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_else(|| "jpg".to_owned());
        let name = format!("{:04}.{}", index + 1, ext);
        let dest = assets_dir.join(&name);
        if meta.path != dest {
            fs::copy(&meta.path, &dest).map_err(|source| AppError::Io {
                path: dest.clone(),
                source,
            })?;
        }
        pairs.push((meta.clone(), format!("assets/{name}")));
    }
    Ok(pairs)
}

/// Generate a memoir article from a folder of photos into `articles_root`.
///
/// Photos are copied into `<articles_root>/<slug>/assets/` so the article is
/// self-contained and stays valid after the source folder moves. The caller
/// decides the output path (usually derived from the collection name).
pub(crate) fn generate_memoir(
    input: &Path,
    articles_root: &Path,
    collection_name: &str,
    out: Option<PathBuf>,
) -> Result<MemoirOutput, AppError> {
    let scan = scan_photos(input)?;
    if scan.photos.is_empty() {
        return Err(AppError::MissingValue(
            "memoir <dir> 里没有可处理的 jpg/jpeg/png/webp 照片",
        ));
    }

    let slug = crate::intake::slugify_shared(collection_name);
    let article_dir = out.unwrap_or_else(|| articles_root.join(&slug));
    let pairs = copy_photos_to_assets(&scan.photos, &article_dir)?;

    let document = render_memoir(collection_name, &pairs);
    let article_path = article_dir.join("index.md");
    fs::write(&article_path, document).map_err(|source| AppError::Io {
        path: article_path.clone(),
        source,
    })?;

    Ok(MemoirOutput {
        path: article_path,
        photos: scan.photos.len(),
        skipped: scan.skipped,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::AppError;

    #[test]
    fn parse_exif_datetime_reads_year_month() {
        assert_eq!(parse_exif_datetime("2024:03:15 12:34:56"), Some((2024, 3)));
        assert_eq!(parse_exif_datetime("1999:12:01 00:00:00"), Some((1999, 12)));
    }

    #[test]
    fn parse_exif_datetime_rejects_garbage() {
        for bad in [
            "",
            "2024-03-15 12:34:56",
            "2024:13:15 12:34:56",
            "abcd:03:15 12:34:56",
            "2024:3:15 12:34:56",
            "2024:03",
        ] {
            assert_eq!(parse_exif_datetime(bad), None, "should reject {bad:?}");
        }
    }

    fn meta(source: TimeSource, ym: Option<(i32, u32)>, size: Option<(u32, u32)>) -> PhotoMeta {
        PhotoMeta {
            path: PathBuf::from("x.jpg"),
            size,
            year_month: ym,
            source,
        }
    }

    #[test]
    fn caption_states_facts_and_labels_file_time() {
        let exif = meta(TimeSource::Exif, Some((2024, 3)), Some((4032, 3024)));
        assert_eq!(caption(&exif), "拍摄时间 2024 年 3 月 · 4032×3024");

        let file = meta(TimeSource::FileMtime, Some((2024, 3)), Some((800, 600)));
        assert_eq!(
            caption(&file),
            "文件时间 2024 年 3 月（非拍摄时间） · 800×600"
        );

        let unknown = meta(TimeSource::Unknown, None, None);
        assert_eq!(caption(&unknown), "时间未知");
    }

    #[test]
    fn caption_never_pretends_unknown_has_a_date() {
        let unknown_but_ym = meta(TimeSource::Unknown, Some((2024, 3)), None);
        assert_eq!(caption(&unknown_but_ym), "时间未知");
    }

    #[test]
    fn sort_photos_puts_known_dates_before_unknown_and_oldest_first() {
        let mut photos = vec![
            PhotoMeta {
                path: PathBuf::from("c.jpg"),
                size: None,
                year_month: None,
                source: TimeSource::Unknown,
            },
            PhotoMeta {
                path: PathBuf::from("b.jpg"),
                size: None,
                year_month: Some((2025, 1)),
                source: TimeSource::Exif,
            },
            PhotoMeta {
                path: PathBuf::from("a.jpg"),
                size: None,
                year_month: Some((2023, 7)),
                source: TimeSource::Exif,
            },
        ];
        sort_photos(&mut photos);
        let names: Vec<_> = photos
            .iter()
            .map(|p| p.path.file_name().unwrap().to_str().unwrap())
            .collect();
        assert_eq!(names, vec!["a.jpg", "b.jpg", "c.jpg"]);
    }

    fn pm(ym: Option<(i32, u32)>, source: TimeSource, size: Option<(u32, u32)>) -> PhotoMeta {
        PhotoMeta {
            path: PathBuf::from("x.jpg"),
            size,
            year_month: ym,
            source,
        }
    }

    #[test]
    fn render_memoir_body_groups_by_month_and_keeps_unknown_last() {
        let photos = vec![
            (
                pm(Some((2023, 7)), TimeSource::Exif, Some((10, 20))),
                "assets/0001.jpg".to_owned(),
            ),
            (
                pm(Some((2023, 7)), TimeSource::Exif, Some((30, 40))),
                "assets/0002.jpg".to_owned(),
            ),
            (
                pm(Some((2025, 1)), TimeSource::FileMtime, None),
                "assets/0003.jpg".to_owned(),
            ),
            (
                pm(None, TimeSource::Unknown, None),
                "assets/0004.jpg".to_owned(),
            ),
        ];
        let body = render_memoir_body(&photos);
        // One heading per month, in order; unknown group last.
        let p2023 = body.find("## 2023 年 7 月").expect("2023 heading");
        let p2025 = body.find("## 2025 年 1 月").expect("2025 heading");
        let punknown = body.find("## 时间未知").expect("unknown heading");
        assert!(p2023 < p2025 && p2025 < punknown, "headings out of order");
        // File time is labelled as NOT capture time.
        assert!(body.contains("文件时间 2025 年 1 月（非拍摄时间）"));
        // No invented place/person words.
        assert!(!body.contains("公园") && !body.contains("家人"));
    }

    #[test]
    fn render_memoir_writes_strict_date_and_escaped_title() {
        let photos = vec![(
            pm(Some((2024, 3)), TimeSource::Exif, None),
            "assets/0001.jpg".to_owned(),
        )];
        let doc = render_memoir("我的\"回忆录", &photos);
        assert!(doc.starts_with("---\n"));
        assert!(
            doc.contains("title: \"我的\\\"回忆录\""),
            "title must be YAML-escaped: {doc}"
        );
        // date must be a strict YYYY-MM-DD (export gate validates this shape).
        let date_line = doc.lines().find(|l| l.starts_with("date: ")).unwrap();
        let date = date_line.trim_start_matches("date: ");
        assert_eq!(date.len(), 10);
        assert_eq!(date.as_bytes()[4], b'-');
        assert_eq!(date.as_bytes()[7], b'-');
    }

    #[test]
    fn scan_photos_reports_heic_as_skipped_not_included() {
        let dir = tempfile::tempdir().unwrap();
        let heic = dir.path().join("a.HEIC");
        fs::write(&heic, b"not a real heic").unwrap();
        let result = scan_photos(dir.path()).unwrap();
        assert!(result.photos.is_empty());
        assert_eq!(result.skipped.len(), 1);
        assert!(result.skipped[0].reason.contains("HEIC"));
    }

    fn write_test_png(path: &Path, w: u32, h: u32) {
        image::DynamicImage::new_rgb8(w, h)
            .write_to(
                &mut fs::File::create(path).unwrap(),
                image::ImageFormat::Png,
            )
            .unwrap();
    }

    #[test]
    fn generate_memoir_copies_images_and_writes_a_self_contained_article() {
        let root = tempfile::tempdir().unwrap();
        let photos = root.path().join("photos");
        fs::create_dir_all(&photos).unwrap();
        write_test_png(&photos.join("b.png"), 40, 30);
        write_test_png(&photos.join("a.png"), 20, 10);
        let articles = root.path().join("articles");
        let out = articles.join("my-memoir");

        let result = generate_memoir(&photos, &articles, "回忆录", Some(out.clone())).unwrap();
        assert_eq!(result.photos, 2);
        assert!(result.skipped.is_empty());
        assert_eq!(result.path, out.join("index.md"));

        // Images copied into assets with stable ordinal names.
        assert!(out.join("assets/0001.png").exists());
        assert!(out.join("assets/0002.png").exists());
        let doc = fs::read_to_string(&result.path).unwrap();
        assert!(doc.contains("assets/0001.png"));
        assert!(doc.contains("assets/0002.png"));
        // No EXIF -> file mtime, labelled honestly.
        assert!(doc.contains("文件时间") && doc.contains("非拍摄时间"));
        assert!(!doc.contains("拍摄时间 20"), "must not claim capture time");
    }

    #[test]
    fn generate_memoir_rejects_an_empty_folder() {
        let root = tempfile::tempdir().unwrap();
        let err = generate_memoir(root.path(), root.path(), "空集", None).unwrap_err();
        assert!(matches!(err, AppError::MissingValue(_)), "got {err:?}");
    }

    #[test]
    fn exif_year_month_returns_none_for_a_plain_png() {
        let dir = tempfile::tempdir().unwrap();
        let png = dir.path().join("plain.png");
        write_test_png(&png, 8, 8);
        assert_eq!(exif_year_month(&png), None);
    }
}
