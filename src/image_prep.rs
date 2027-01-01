//! Prepare article images for WeChat upload.
//!
//! WeChat's in-article image endpoints (both the API path and the cookie-mode
//! web-console path) only accept **jpg/png**, one file of at most **1 MB**.
//! `preflight` only checks that referenced files exist, so an SVG diagram
//! (Mermaid, chart, vector icon) or a large photo passes preflight and then
//! fails at push time with an API error that says nothing about the image.
//!
//! This module normalizes images right before upload:
//!
//! - `svg` / `svgz` → rasterized to PNG at 2x with system fonts (4096 px cap)
//! - `gif` / `webp` → first frame re-encoded (WeChat does not animate them)
//! - oversized rasters → downscaled and re-encoded until they fit 1 MB
//!
//! The source file is never modified. Converted bytes live in a temporary file
//! that is deleted when the returned [`PreparedImage`] drops.

use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

use image::{DynamicImage, ImageFormat};

use crate::error::AppError;

/// WeChat's per-image cap for in-article images.
pub const MAX_IMAGE_BYTES: u64 = 1024 * 1024;

/// Render scale for SVG diagrams: 2x keeps chart labels legible on phones.
const SVG_SCALE: f32 = 2.0;
/// Hard cap on a rasterized SVG edge so a hostile `viewBox` cannot exhaust memory.
const MAX_SVG_EDGE: f32 = 4096.0;
/// Long-edge cap applied before re-encoding an oversized raster image.
const MAX_RASTER_EDGE: u32 = 1920;
/// Long-edge caps tried in order before re-encoding an oversized raster image.
const COMPRESSION_EDGES: [u32; 5] = [MAX_RASTER_EDGE, 1600, 1280, 1024, 800];
/// JPEG qualities tried at each edge, from best-looking to smallest.
const JPEG_QUALITIES: [u8; 3] = [86, 78, 70];

/// System fonts for SVG `<text>`; loading once keeps a 30-image push fast.
static SVG_FONTS: LazyLock<Arc<resvg::usvg::fontdb::Database>> = LazyLock::new(|| {
    let mut db = resvg::usvg::fontdb::Database::new();
    db.load_system_fonts();
    Arc::new(db)
});

/// Resolved once for the same reason: scanning the database per image is waste.
static SVG_DEFAULT_FAMILY: LazyLock<String> = LazyLock::new(|| default_font_family(&SVG_FONTS));

/// A converted image, deleted from disk when dropped.
#[derive(Debug)]
pub struct PreparedImage {
    file: tempfile::NamedTempFile,
}

impl PreparedImage {
    /// Path of the converted file, safe to hand to the upload functions.
    pub fn path(&self) -> &Path {
        self.file.path()
    }
}

fn has_extension(path: &Path, wanted: &[&str]) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| wanted.iter().any(|w| ext.eq_ignore_ascii_case(w)))
}

fn prep_err(path: &Path, reason: impl Into<String>) -> AppError {
    AppError::ImagePrep {
        path: path.to_path_buf(),
        reason: reason.into(),
        hint: "WeChat accepts jpg/png only (max 1 MB per image); \
               `moonpub push` converts SVG/large images automatically — \
               if this still fails, export the image as PNG and retry",
    }
}

/// Does this path need conversion before it can be uploaded?
///
/// Cheap pre-check used by callers that want to skip work; the real decision
/// is made on the bytes inside [`prepare_image`].
pub fn may_need_preparation(path: &Path) -> bool {
    has_extension(path, &["svg", "svgz", "gif", "webp"])
        || std::fs::metadata(path).is_ok_and(|m| m.len() > MAX_IMAGE_BYTES)
}

/// Convert one article image so WeChat will accept it.
///
/// Returns `Ok(None)` when the file is already a jpg/png within the size cap
/// and can be uploaded as-is. Otherwise returns a temporary converted copy.
pub fn prepare_image(path: &Path) -> Result<Option<PreparedImage>, AppError> {
    let bytes = std::fs::read(path).map_err(|source| AppError::Io {
        path: path.to_path_buf(),
        source,
    })?;

    if has_extension(path, &["svg", "svgz"]) {
        let png = rasterize_svg(&bytes, path)?;
        let out = if png.len() as u64 <= MAX_IMAGE_BYTES {
            png
        } else {
            // A 2x raster can exceed the cap; fall back to a white-backed JPEG.
            // The fallback is JPEG but this branch used to name the temp file
            // `.png`; upload picks Content-Type from the filename, so WeChat
            // received JPEG bytes labelled image/png. Name it from the bytes.
            let img = decode(&png, path)?;
            compress_to_limit(img, path, true)?
        };
        return Ok(Some(write_temp(&out, path)?));
    }

    let format = image::guess_format(&bytes).ok();
    let within_cap = bytes.len() as u64 <= MAX_IMAGE_BYTES;
    let name_says_png = has_extension(path, &["png"]);
    let name_says_jpeg = has_extension(path, &["jpg", "jpeg"]);
    // Already uploadable only when the bytes and the filename agree: a PNG named
    // `.jpg` is sent with `Content-Type: image/jpeg` and WeChat rejects it.
    let name_matches_bytes = (format == Some(ImageFormat::Png) && name_says_png)
        || (format == Some(ImageFormat::Jpeg) && name_says_jpeg);
    if within_cap && name_matches_bytes {
        return Ok(None);
    }

    let img = decode(&bytes, path)?;
    // Diagrams and icons stay lossless as PNG (transparency kept); photo-like
    // or oversized images go to JPEG, which fits far more pixels under 1 MB.
    let prefer_png = matches!(format, Some(ImageFormat::Png | ImageFormat::Gif));
    let out = if prefer_png {
        let mut buf = Cursor::new(Vec::new());
        img.write_to(&mut buf, ImageFormat::Png)
            .map_err(|e| prep_err(path, format!("PNG encode failed: {e}")))?;
        let png = buf.into_inner();
        if png.len() as u64 <= MAX_IMAGE_BYTES {
            png
        } else {
            compress_to_limit(img, path, false)?
        }
    } else {
        compress_to_limit(img, path, false)?
    };
    Ok(Some(write_temp(&out, path)?))
}

/// Uploads pick `Content-Type` from the filename (see `wechat::mime_for`), so
/// the temp file's extension has to follow the bytes actually produced — not
/// the source extension and not the format we hoped to produce.
fn extension_for_bytes(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        ".png"
    } else {
        ".jpg"
    }
}

/// Families we would rather use when the SVG does not name one.
///
/// Sans-serif, because this path exists for diagrams and charts — the same
/// reason `SVG_SCALE` is 2x. CJK entries are included so a Chinese `<text>`
/// without `font-family` still picks a face that has the glyphs.
const PREFERRED_FAMILIES: &[&str] = &[
    "Helvetica",
    "Arial",
    "DejaVu Sans",
    "Liberation Sans",
    "Noto Sans",
    "PingFang SC",
    "Microsoft YaHei",
    "Noto Sans CJK SC",
];

/// Default family for `<text>` elements that do not set `font-family`.
///
/// usvg hardcodes `Options::font_family = "Times New Roman"`. macOS ships that
/// font, so everything looked fine during development; a clean Ubuntu runner
/// loads 53 faces and **none** of them is Times New Roman, so every `<text>`
/// was silently skipped — the diagram came out with boxes and no labels. The
/// rule here is simply "return a name that exists in the database we loaded",
/// preferring the sans-serif stack that diagrams use anyway.
fn default_font_family(db: &resvg::usvg::fontdb::Database) -> String {
    for want in PREFERRED_FAMILIES {
        let present = db.faces().any(|face| {
            face.families
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case(want))
        });
        if present {
            return (*want).to_owned();
        }
    }
    db.faces()
        .find_map(|face| face.families.first().map(|(name, _)| name.clone()))
        // SVG/CSS accept a generic family, so this still renders when the
        // database is empty or exposes only unusable names.
        .unwrap_or_else(|| "sans-serif".to_owned())
}

/// Does the SVG source contain a `<text>` element?
///
/// Without any font, resvg silently skips every `<text>`: the image still comes
/// out, the words do not. Headless Linux (CI runners, Docker images, cloud
/// hosts) ships zero fonts, which makes this a common deployment shape rather
/// than an exotic edge case — so we say something instead of letting the author
/// discover it after publishing. Matching raw bytes misses compressed `svgz`
/// input; reporting nothing is better than reporting a false alarm.
fn has_text_element(bytes: &[u8]) -> bool {
    bytes.windows(5).any(|w| w.eq_ignore_ascii_case(b"<text"))
}

/// Rasterize SVG/SVGZ bytes to PNG using system fonts.
///
/// `source` is only used for `resources_dir` (relative `<image href>`) and for
/// error messages, so a broken diagram names the real file, not `<svg>`.
fn rasterize_svg(bytes: &[u8], source: &Path) -> Result<Vec<u8>, AppError> {
    if SVG_FONTS.is_empty() && has_text_element(bytes) {
        eprintln!(
            "⚠ {} 含 SVG 文字，但本机没有可用字体，渲染出的图里文字会缺失",
            source.display()
        );
    }
    let opt = resvg::usvg::Options {
        resources_dir: source.parent().map(Path::to_path_buf),
        fontdb: Arc::clone(&SVG_FONTS),
        // usvg 默认 "Times New Roman"，干净的 Linux 上没有这个族 → 整段文字丢失。
        font_family: SVG_DEFAULT_FAMILY.clone(),
        ..Default::default()
    };
    let tree = resvg::usvg::Tree::from_data(bytes, &opt)
        .map_err(|e| prep_err(source, format!("invalid SVG: {e}")))?;
    let size = tree.size();
    let longest = size.width().max(size.height());
    if longest <= 0.0 {
        return Err(prep_err(source, "SVG has zero size"));
    }
    let scale = SVG_SCALE.min(MAX_SVG_EDGE / longest);
    let width = ((size.width() * scale).ceil() as u32).max(1);
    let height = ((size.height() * scale).ceil() as u32).max(1);
    let mut pixmap = resvg::tiny_skia::Pixmap::new(width, height)
        .ok_or_else(|| prep_err(source, "cannot allocate render buffer"))?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    pixmap
        .encode_png()
        .map_err(|e| prep_err(source, format!("PNG encode failed: {e}")))
}

fn decode(bytes: &[u8], path: &Path) -> Result<DynamicImage, AppError> {
    let img = image::load_from_memory(bytes)
        .map_err(|e| prep_err(path, format!("cannot decode image: {e}")))?;
    // 重编码不复制 container，EXIF Orientation 标签会随元数据一起丢；不把旋转
    // 烘进像素，竖拍照片出来就是横躺的（2027-01-01 发布实测）。无标签时是恒等。
    Ok(crate::image_frame::apply_orientation(
        img,
        crate::image_frame::orientation_from_bytes(bytes),
    ))
}

/// Composite any transparency onto white so JPEG has no black fringes.
fn flatten_alpha(img: DynamicImage) -> DynamicImage {
    if !img.color().has_alpha() {
        return img;
    }
    let rgba = img.to_rgba8();
    let mut canvas = image::RgbaImage::from_pixel(
        rgba.width(),
        rgba.height(),
        image::Rgba([255, 255, 255, 255]),
    );
    image::imageops::overlay(&mut canvas, &rgba, 0, 0);
    DynamicImage::ImageRgba8(canvas)
}

/// Edges to try, in order; `None` means "keep the current size".
///
/// `resize` is a no-op when the image already fits an edge. The old loop still
/// encoded at 1920/1600/1280 for a 1100 px image — three identical JPEG×3 +
/// PNG rounds over the same pixels. Only the first no-op edge is worth trying;
/// every later one would produce byte-identical candidates.
fn compression_steps(width: u32, height: u32) -> Vec<Option<u32>> {
    let mut steps = Vec::new();
    let mut long = width.max(height);
    let mut tried_current = false;
    for edge in COMPRESSION_EDGES {
        if long > edge {
            steps.push(Some(edge));
            // `resize(edge, edge)` keeps the aspect ratio, so the long edge
            // lands exactly on `edge` (pinned by a test below).
            long = edge;
            tried_current = false;
        } else if !tried_current {
            steps.push(None);
            tried_current = true;
        }
    }
    steps
}

/// Downscale + re-encode until the bytes fit [`MAX_IMAGE_BYTES`].
///
/// Steps down through a few (edge, quality) pairs instead of binary-searching:
/// the loop is deterministic, cheap, and easy to assert in tests.
fn compress_to_limit(
    img: DynamicImage,
    path: &Path,
    force_jpeg: bool,
) -> Result<Vec<u8>, AppError> {
    let mut current = flatten_alpha(img);
    for step in compression_steps(current.width(), current.height()) {
        if let Some(edge) = step {
            current = current.resize(edge, edge, image::imageops::FilterType::Lanczos3);
        }
        for quality in JPEG_QUALITIES {
            let jpeg = encode_jpeg(&current, quality)
                .map_err(|e| prep_err(path, format!("JPEG encode failed: {e}")))?;
            if jpeg.len() as u64 <= MAX_IMAGE_BYTES {
                return Ok(jpeg);
            }
        }
        if !force_jpeg {
            // Try lossless PNG at this size before shrinking further; diagrams
            // with flat colours compress much better as PNG than as JPEG.
            let mut png = Cursor::new(Vec::new());
            current
                .write_to(&mut png, ImageFormat::Png)
                .map_err(|e| prep_err(path, format!("PNG encode failed: {e}")))?;
            let png = png.into_inner();
            if png.len() as u64 <= MAX_IMAGE_BYTES {
                return Ok(png);
            }
        }
    }
    Err(prep_err(
        path,
        "image is still over 1 MB after downscaling to 800 px",
    ))
}

fn encode_jpeg(img: &DynamicImage, quality: u8) -> Result<Vec<u8>, image::ImageError> {
    let rgb = img.to_rgb8();
    let mut buf = Vec::new();
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, quality);
    encoder.encode_image(&DynamicImage::ImageRgb8(rgb))?;
    Ok(buf)
}

/// Write converted bytes to a temp file whose extension matches the bytes.
///
/// Both upload clients pick `Content-Type` from the filename, so this is the
/// one choke point that guarantees the labels never disagree with the payload
/// — including the SVG → JPEG fallback, which used to be named `.png`.
fn write_temp(bytes: &[u8], source: &Path) -> Result<PreparedImage, AppError> {
    let mut file = tempfile::Builder::new()
        .prefix("moonpub-img-")
        .suffix(extension_for_bytes(bytes))
        .tempfile()
        .map_err(|source_err| AppError::Io {
            path: PathBuf::from("<temp>"),
            source: source_err,
        })?;
    file.write_all(bytes).map_err(|source_err| AppError::Io {
        path: file.path().to_path_buf(),
        source: source_err,
    })?;
    file.flush().map_err(|source_err| AppError::Io {
        path: file.path().to_path_buf(),
        source: source_err,
    })?;
    let _ = source;
    Ok(PreparedImage { file })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="60" height="40"><rect width="60" height="40" fill="#ff0000"/></svg>"##;

    fn temp_dir() -> tempfile::TempDir {
        tempfile::tempdir().expect("tempdir")
    }

    #[test]
    fn compression_steps_do_not_reencode_the_same_pixels() {
        // A 1100 px image fits the first three caps, so those rounds used to
        // encode identical bytes three times over (Lanczos3 + JPEG×3 + PNG).
        assert_eq!(
            compression_steps(1100, 1100),
            vec![None, Some(1024), Some(800)],
            "only one no-op step and the two edges that really shrink"
        );
    }

    #[test]
    fn compression_steps_keep_every_edge_that_actually_shrinks() {
        // Large photos must keep the original ladder: there is no duplicate
        // work to remove here, and dropping an edge would change output.
        assert_eq!(
            compression_steps(4000, 3000),
            vec![Some(1920), Some(1600), Some(1280), Some(1024), Some(800)]
        );
    }

    #[test]
    fn compression_steps_try_a_small_image_only_once() {
        assert_eq!(compression_steps(800, 600), vec![None]);
    }

    #[test]
    fn resize_long_edge_lands_exactly_on_the_requested_edge() {
        // `compression_steps` advances its tracked long edge to `edge` after
        // each resize; pin that assumption against the `image` crate's
        // aspect-ratio rounding, or a future version could silently skip a
        // shrinking step.
        let square = DynamicImage::new_rgb8(300, 300).resize(
            256,
            256,
            image::imageops::FilterType::Lanczos3,
        );
        assert_eq!((square.width(), square.height()), (256, 256));
        let wide = DynamicImage::new_rgb8(400, 200).resize(
            320,
            320,
            image::imageops::FilterType::Lanczos3,
        );
        assert_eq!((wide.width(), wide.height()), (320, 160));
    }

    #[test]
    fn temp_extension_follows_the_bytes_not_the_source_name() {
        let jpeg = encode_jpeg(&DynamicImage::new_rgb8(2, 2), 80).expect("jpeg bytes");
        assert_eq!(image::guess_format(&jpeg).unwrap(), ImageFormat::Jpeg);
        // "chart.svg" is the source name of the SVG → JPEG fallback: the
        // bytes are JPEG, so the temp file must be .jpg or upload will label
        // them image/png.
        let prepared = write_temp(&jpeg, Path::new("chart.svg")).expect("temp jpeg");
        assert_eq!(
            prepared.path().extension().and_then(|e| e.to_str()),
            Some("jpg")
        );
        assert_eq!(std::fs::read(prepared.path()).unwrap(), jpeg);
        drop(prepared);

        let mut png = Cursor::new(Vec::new());
        DynamicImage::new_rgb8(2, 2)
            .write_to(&mut png, ImageFormat::Png)
            .expect("png bytes");
        let png = png.into_inner();
        // The reverse mismatch is just as wrong: PNG bytes named .jpeg.
        let prepared = write_temp(&png, Path::new("photo.jpeg")).expect("temp png");
        assert_eq!(
            prepared.path().extension().and_then(|e| e.to_str()),
            Some("png")
        );
        assert_eq!(std::fs::read(prepared.path()).unwrap(), png);
    }

    #[test]
    fn svg_is_rasterized_to_png() {
        let dir = temp_dir();
        let path = dir.path().join("chart.svg");
        std::fs::write(&path, SVG).unwrap();
        let prepared = prepare_image(&path)
            .expect("svg should convert")
            .expect("needs conversion");
        let bytes = std::fs::read(prepared.path()).unwrap();
        assert_eq!(image::guess_format(&bytes).unwrap(), ImageFormat::Png);
        // 2x scale: 60x40 -> 120x80.
        assert_eq!(image::image_dimensions(prepared.path()).unwrap(), (120, 80));
        // The source SVG must never be rewritten.
        assert_eq!(std::fs::read_to_string(&path).unwrap(), SVG);
    }

    #[test]
    fn svg_text_is_drawn_when_fonts_are_available() {
        // resvg 0.45 → 0.50 把字体栈整个换掉了（rustybuzz/ttf-parser →
        // harfrust/skrifa）。上面那条测试只画了一个矩形，字体后端挂了也全绿，
        // 故障只会在「push 之后发现正文图里的文字没了」时暴露。这里真的画字形。
        //
        // GitHub 的 ubuntu runner 默认一个字体都没装（`load_system_fonts()`
        // 返回 0 个 face），所以「有字体才断言像素」不是给测试开后门，而是
        // 承认两种真实环境：有字体时必须真的画出字，没字体时至少要产出一张
        // 尺寸正确的合法 PNG（此时 `rasterize_svg` 已往 stderr 打过一条提示）。
        //
        // 断言只用拉丁字母：中文是否出字取决于系统装了哪些字体，拿它当断言会
        // 在干净的 Linux 上假红。
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="40"><text x="4" y="28" font-size="24" fill="#000000">Aa</text></svg>"##;
        let dir = temp_dir();
        let path = dir.path().join("text.svg");
        std::fs::write(&path, svg).unwrap();

        let prepared = prepare_image(&path)
            .expect("svg with text should convert")
            .expect("needs conversion");
        // 2x scale: 120x40 -> 240x80.
        assert_eq!(image::image_dimensions(prepared.path()).unwrap(), (240, 80));

        if SVG_FONTS.is_empty() {
            return;
        }
        let img = image::open(prepared.path())
            .expect("rasterized PNG should decode")
            .to_rgba8();
        let painted = img.pixels().filter(|p| p[3] > 0).count();
        assert!(
            painted > 0,
            "SVG <text> produced no pixels: {} fonts loaded, default family {:?}",
            SVG_FONTS.len(),
            *SVG_DEFAULT_FAMILY
        );
    }

    #[test]
    fn default_family_is_one_the_database_actually_has() {
        // 这条守的是 2026-11-29 那个只在 Linux 现形的 bug：usvg 默认
        // "Times New Roman"，干净的 Linux 上没有 → 文字全丢。断言返回的
        // 名字必须真的在库里，否则等于把 bug 换个写法留着。
        let family = default_font_family(&SVG_FONTS);
        assert!(!family.is_empty());
        if SVG_FONTS.is_empty() {
            assert_eq!(
                family, "sans-serif",
                "no fonts loaded should fall back to a generic family"
            );
            return;
        }
        if family == "sans-serif" {
            // 库里只有不可用的名字时会走到这里，属于合法兜底。
            return;
        }
        assert!(
            SVG_FONTS
                .faces()
                .any(|face| face.families.iter().any(|(name, _)| name == &family)),
            "default_font_family returned {family}, which is not in the loaded database"
        );
    }

    #[test]
    fn text_element_detection_ignores_other_tags() {
        assert!(has_text_element(b"<svg><text x='1'>hi</text></svg>"));
        assert!(has_text_element(b"<textPath href='#p'/>"));
        assert!(has_text_element(b"<SVG><TEXT>hi</TEXT></SVG>"));
        assert!(!has_text_element(b"<svg><rect width='1'/><tspan/></svg>"));
        assert!(!has_text_element(b"<svg></svg>"));
    }

    #[test]
    fn small_png_is_left_alone() {
        let dir = temp_dir();
        let path = dir.path().join("ok.png");
        DynamicImage::new_rgb8(16, 16)
            .save_with_format(&path, ImageFormat::Png)
            .unwrap();
        assert!(prepare_image(&path).unwrap().is_none());
    }

    #[test]
    fn png_named_jpeg_is_normalized() {
        let dir = temp_dir();
        let path = dir.path().join("mismatch.jpg");
        DynamicImage::new_rgb8(16, 16)
            .save_with_format(&path, ImageFormat::Png)
            .unwrap();
        let prepared = prepare_image(&path).unwrap().expect("mismatch converts");
        let bytes = std::fs::read(prepared.path()).unwrap();
        assert_eq!(image::guess_format(&bytes).unwrap(), ImageFormat::Png);
    }

    /// 竖图（2x3）带 `orientation=8`、故意叫 `.png` 强制走转换路径：不烘方向的话
    /// 出来的还是 2x3 的横躺像素；烘了必须是 3x2。2027-01-01 发布实测踩过这坑
    /// （0002.jpg 水杉林横躺），钉在测试里防回退。
    #[test]
    fn rotated_jpeg_bakes_orientation_when_converting() {
        let dir = temp_dir();
        let mut corners = image::RgbaImage::from_pixel(2, 3, image::Rgba([0, 0, 0, 255]));
        corners.put_pixel(0, 0, image::Rgba([255, 0, 0, 255]));
        let mut raw = std::io::Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(corners)
            .write_to(&mut raw, ImageFormat::Jpeg)
            .unwrap();
        let raw = raw.into_inner();

        // APP1/Exif：TIFF 大端、IFD0 单条 Orientation(SHORT)=8。
        let mut tiff = Vec::new();
        tiff.extend_from_slice(b"Exif\0\0");
        tiff.extend_from_slice(b"MM\x00\x2a");
        tiff.extend_from_slice(&8u32.to_be_bytes());
        tiff.extend_from_slice(&1u16.to_be_bytes());
        tiff.extend_from_slice(&0x0112u16.to_be_bytes());
        tiff.extend_from_slice(&3u16.to_be_bytes());
        tiff.extend_from_slice(&1u32.to_be_bytes());
        tiff.extend_from_slice(&8u16.to_be_bytes());
        tiff.extend_from_slice(&0u16.to_be_bytes());
        tiff.extend_from_slice(&0u32.to_be_bytes());
        let mut jpeg = Vec::from(&raw[..2]);
        jpeg.extend_from_slice(&[0xFF, 0xE1]);
        jpeg.extend_from_slice(&((tiff.len() + 2) as u16).to_be_bytes());
        jpeg.extend_from_slice(&tiff);
        jpeg.extend_from_slice(&raw[2..]);

        let path = dir.path().join("mismatch.png");
        std::fs::write(&path, &jpeg).unwrap();
        let prepared = prepare_image(&path).unwrap().expect("mismatch converts");
        let out = image::open(prepared.path()).unwrap().to_rgb8();
        assert_eq!(
            (out.width(), out.height()),
            (3, 2),
            "orientation=8 必须烘成 3x2 正图"
        );
    }

    #[test]
    fn gif_without_animation_becomes_png() {
        let dir = temp_dir();
        let path = dir.path().join("icon.gif");
        DynamicImage::new_rgb8(8, 8)
            .save_with_format(&path, ImageFormat::Gif)
            .unwrap();
        let prepared = prepare_image(&path).unwrap().expect("gif converts");
        assert_eq!(
            std::fs::read(prepared.path()).unwrap()[..4],
            [0x89, b'P', b'N', b'G']
        );
    }

    #[test]
    fn invalid_svg_reports_the_real_path() {
        let dir = temp_dir();
        let path = dir.path().join("broken.svg");
        std::fs::write(&path, "not an svg").unwrap();
        let err = prepare_image(&path).unwrap_err().to_string();
        assert!(err.contains("broken.svg"), "{err}");
    }

    #[test]
    fn huge_photo_is_shrunk_under_the_limit() {
        let dir = temp_dir();
        let path = dir.path().join("big.png");
        // Random noise defeats PNG compression, so the file starts over 1 MB
        // without needing a 2000 px canvas (which made this test take 30s).
        let mut img = image::RgbaImage::new(1100, 1100);
        let mut state = 0x1234_5678u32;
        for pixel in img.pixels_mut() {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            *pixel = image::Rgba([
                (state >> 24) as u8,
                (state >> 16) as u8,
                (state >> 8) as u8,
                255,
            ]);
        }
        DynamicImage::ImageRgba8(img)
            .save_with_format(&path, ImageFormat::Png)
            .unwrap();
        assert!(std::fs::metadata(&path).unwrap().len() > MAX_IMAGE_BYTES);
        let prepared = prepare_image(&path).unwrap().expect("oversized converts");
        let size = std::fs::metadata(prepared.path()).unwrap().len();
        assert!(size <= MAX_IMAGE_BYTES, "converted image is {size} bytes");
    }
}
