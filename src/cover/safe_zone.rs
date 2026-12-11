//! 封面裁切安全区检查：把「900×500 原图看着完整」和「公众号裁切后能不能用」分开。
//!
//! 真实事故（ENGINEERING_LESSONS_ZH.md 2026-07-15）：工作流封面原图里手机确认按钮、
//! 左侧素材卡都在，但公众号列表按 900×383 横版居中裁、分享按 500×500 方形裁之后
//! 底部和两侧内容被切掉。仅凭原图截图做视觉验收拦不住这类问题。
//!
//! 这里做两件事，都不联网、不 OCR、不依赖 Chrome：
//! 1. `views_for` 算出三种微信裁切视图的居中裁切框与它们的交集（安全区）——纯几何。
//! 2. `analyze` 用「背景众数色 + 与背景差异」估出内容包围盒，再看它有多少落在
//!    每个裁切框外——这是**像素启发式**，不是文字识别。渐变背景或整幅铺图的封面
//!    会误判，所以只在 preflight 报 warn，不硬拦发布。
//!
//! 图片解码、截图、写盘都在调用方；本模块只收 `RgbaImage`，测试用合成图即可，
//! 本机没装 Chrome 也能跑。唯一的例外是 `decode_cover`：它把「按内容而不是按
//! 扩展名解码」收在一处，见该函数的注释。
//!
//! 2026-12-12 用 31 张真实封面量过之后，**故意不做**「上下空白带超阈值就 warn」：
//! 默认模板的标题块本来就居中，swiss-emotion 是 top 19% / bottom 21%，
//! noir-think 是 top 45% / bottom 0%。把「空白多」当缺陷会点到绝大多数文章，
//! 真问题被淹——和方图裁切那条过度报警（preflight 里已容忍）同源。

use crate::error::AppError;
use image::RgbaImage;

/// 公众号文章列表的横版裁切高度（约 2.35:1）。
pub const WIDE_H: u32 = 383;
/// 分享到聊天/朋友圈的方形裁切边长。
pub const SQUARE: u32 = 500;

const DIFF_THRESHOLD: u32 = 45;
const SAMPLE_STEP: u32 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

impl Rect {
    fn intersection(self, other: Rect) -> Option<Rect> {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let right = (self.x + self.w).min(other.x + other.w);
        let bottom = (self.y + self.h).min(other.y + other.h);
        if right > x && bottom > y {
            Some(Rect {
                x,
                y,
                w: right - x,
                h: bottom - y,
            })
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewKind {
    Wide,
    Square,
    Thumb,
}

impl ViewKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Wide => "横版 900×383",
            Self::Square => "方图 500×500",
            Self::Thumb => "缩略图（横版缩小）",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct View {
    pub kind: ViewKind,
    pub rect: Rect,
}

/// 三种裁切框都按画布中心居中裁。宽高可能是任意值（用户换过画布尺寸也能算），
/// 但裁切目标固定：横版按 WIDE_H、方图按 SQUARE。
///
/// 缩略视图**不是第三种裁切**：微信小图是横版图整体缩到 360px 展示，不额外裁切。
/// 所以它的 rect 与横版相同，只是 label 提醒作者「缩小后标题还认不认得出」。
pub fn views_for(width: u32, height: u32) -> Vec<View> {
    let wide_h = if height >= WIDE_H { WIDE_H } else { height };
    let square = width.min(height).min(SQUARE);
    let wide_rect = centered(width, height, width, wide_h);

    [
        View {
            kind: ViewKind::Wide,
            rect: wide_rect,
        },
        View {
            kind: ViewKind::Square,
            rect: centered(width, height, square, square),
        },
        View {
            kind: ViewKind::Thumb,
            rect: wide_rect,
        },
    ]
    .to_vec()
}

fn centered(canvas_w: u32, canvas_h: u32, w: u32, h: u32) -> Rect {
    Rect {
        x: canvas_w.saturating_sub(w) / 2,
        y: canvas_h.saturating_sub(h) / 2,
        w: w.min(canvas_w),
        h: h.min(canvas_h),
    }
}

/// 三种视图共有的区域：内容落在这里才算「每种裁切都安全」。
pub fn common_safe_zone(views: &[View]) -> Option<Rect> {
    let mut iter = views.iter();
    let first = iter.next()?.rect;
    iter.try_fold(first, |acc, view| acc.intersection(view.rect))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContentBox {
    pub rect: Rect,
    /// 被判定为「内容」的采样点占全部采样点的比例（0..=100）。
    pub density: u32,
}

/// 估背景色：把颜色量化到 16 级后取出现最多的桶，再还原桶内平均色。
///
/// 不用四角取样——真实封面左上角常有竖条装饰、右上角常是渐变（比如第 10 篇），
/// 四角中位数会被带偏，把整片深色背景误判成内容（实测 bbox 覆盖 724×454、
/// 越界 30%，全是假警）。纯色背景占据绝大多数像素，众数天然抗小面积装饰。
pub fn detect_background(image: &RgbaImage) -> [u8; 3] {
    let (w, h) = image.dimensions();
    if w == 0 || h == 0 {
        return [255, 255, 255];
    }
    // 16×16×16 = 4096 个桶，够把「深底 + 白字 + 一点绿装饰」分开。
    let mut buckets = [0u32; 4096];
    let mut sums = [[0u64; 3]; 4096];
    for y in (0..h).step_by(SAMPLE_STEP as usize) {
        for x in (0..w).step_by(SAMPLE_STEP as usize) {
            let p = image.get_pixel(x, y);
            if p[3] < 16 {
                continue;
            }
            let key =
                ((p[0] >> 4) as usize) << 8 | ((p[1] >> 4) as usize) << 4 | (p[2] >> 4) as usize;
            buckets[key] += 1;
            sums[key][0] += p[0] as u64;
            sums[key][1] += p[1] as u64;
            sums[key][2] += p[2] as u64;
        }
    }
    let winner = buckets
        .iter()
        .enumerate()
        .max_by_key(|(_, count)| *count)
        .map(|(key, _)| key)
        .unwrap_or(0);
    let count = buckets[winner].max(1) as u64;
    std::array::from_fn(|c| (sums[winner][c] / count) as u8)
}

fn differs_from(p: &image::Rgba<u8>, bg: [u8; 3], threshold: u32) -> bool {
    if p[3] < 16 {
        return false;
    }
    let d = (p[0] as i32 - bg[0] as i32).unsigned_abs()
        + (p[1] as i32 - bg[1] as i32).unsigned_abs()
        + (p[2] as i32 - bg[2] as i32).unsigned_abs();
    d > threshold
}

/// 找出与背景显著不同的像素包围盒。采样步长 3 足够定位标题块，又不会让单张封面
/// 跑几十万次像素比较——preflight 每次 push 都会跑，速度要可忽略。
pub fn analyze(image: &RgbaImage, bg: [u8; 3]) -> Option<ContentBox> {
    let (w, h) = image.dimensions();
    if w == 0 || h == 0 {
        return None;
    }
    let cols = (w as usize).div_ceil(SAMPLE_STEP as usize);
    let rows = (h as usize).div_ceil(SAMPLE_STEP as usize);
    let mut col_hits = vec![0u32; cols];
    let mut row_hits = vec![0u32; rows];
    let mut hits = 0u32;

    for (ry, y) in (0..h).step_by(SAMPLE_STEP as usize).enumerate() {
        for (rx, x) in (0..w).step_by(SAMPLE_STEP as usize).enumerate() {
            if differs_from(image.get_pixel(x, y), bg, DIFF_THRESHOLD) {
                hits += 1;
                col_hits[rx] += 1;
                row_hits[ry] += 1;
            }
        }
    }
    if hits == 0 {
        return None;
    }

    // 只有「一列里有足够多差异像素」才算内容边界。左侧装饰竖条只占 1 列，
    // 不该把 bbox 从 x=75 拉到 x=0——那会把本来安全的标题误报成被方图裁切。
    let col_min = ((rows as u32) * 8 / 100).max(1);
    let row_min = ((cols as u32) * 8 / 100).max(1);
    let min_x = col_hits
        .iter()
        .position(|n| *n >= col_min)
        .map(|i| (i as u32) * SAMPLE_STEP)?;
    let max_x = col_hits
        .iter()
        .rposition(|n| *n >= col_min)
        .map(|i| (i as u32) * SAMPLE_STEP)?;
    let min_y = row_hits
        .iter()
        .position(|n| *n >= row_min)
        .map(|i| (i as u32) * SAMPLE_STEP)?;
    let max_y = row_hits
        .iter()
        .rposition(|n| *n >= row_min)
        .map(|i| (i as u32) * SAMPLE_STEP)?;

    Some(ContentBox {
        rect: Rect {
            x: min_x,
            y: min_y,
            w: max_x - min_x + 1,
            h: max_y - min_y + 1,
        },
        density: hits * 100 / (cols * rows) as u32,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViewVerdict {
    pub kind: ViewKind,
    /// 内容包围盒里落在裁切框外的面积占比（0..=100）。0 表示内容全在框内。
    pub clipped_percent: u32,
    pub clipped: bool,
}

impl ViewVerdict {
    /// 值得报警的裁切：横版或缩略图切到了内容。
    ///
    /// 方图（500×500）不在其中——它从 900 宽里切掉左右各 200px，任何把标题
    /// 放中间的横版封面都会「损失」三成以上像素，这是设计预期不是缺陷。
    /// 把方图也算进警告，19 篇文章里会有 8 篇天天响，真正的问题反而被淹没。
    pub fn is_severe(&self) -> bool {
        self.clipped && self.kind != ViewKind::Square
    }

    /// 方图切了，但按上面的理由不算问题。preflight 用它补一句说明。
    pub fn is_square_only_clip(&self) -> bool {
        self.clipped && self.kind == ViewKind::Square
    }
}

/// 用「重叠面积 / 内容面积」算越界比例。比只看 bbox 四角更宽容：
/// 内容只贴出去一点点不会报，真的切掉一大块才会。
pub fn verdicts(content: &ContentBox, views: &[View]) -> Vec<ViewVerdict> {
    let area = (content.rect.w as u64) * (content.rect.h as u64);
    views
        .iter()
        .map(|view| {
            let overlap = content
                .rect
                .intersection(view.rect)
                .map(|r| (r.w as u64) * (r.h as u64))
                .unwrap_or(0);
            let clipped_percent = (area.saturating_sub(overlap))
                .checked_mul(100)
                .and_then(|numerator| numerator.checked_div(area))
                .unwrap_or(0) as u32;
            ViewVerdict {
                kind: view.kind,
                clipped_percent,
                // 内容贴边本身不是错；只有真被切掉可见的一块才 warn。
                clipped: clipped_percent >= 8,
            }
        })
        .collect()
}

/// 把三种裁切框叠到原图上的可视化预览：白/黄/青三色虚线框 + 图例。
/// 只画框，不改原图内容——让作者自己一眼看到「标题会不会被切」。
pub fn overlay_previews(source: &RgbaImage, views: &[View]) -> RgbaImage {
    let mut out = source.clone();
    let colors: [[u8; 4]; 3] = [
        [255, 214, 64, 255],  // 横版：黄
        [64, 214, 255, 255],  // 方图：青
        [124, 255, 145, 255], // 缩略：绿
    ];
    for (view, color) in views.iter().zip(colors.iter()) {
        draw_dashed_border(&mut out, view.rect, *color);
    }
    out
}

/// 一次检查的完整结论，供文本与 `--json` 两种输出共用。
#[derive(Debug, Clone)]
pub struct SafeZoneReport {
    pub preview: std::path::PathBuf,
    pub width: u32,
    pub height: u32,
    pub safe: Rect,
    pub content: Option<ContentBox>,
    pub verdicts: Vec<ViewVerdict>,
}

impl SafeZoneReport {
    pub fn all_clear(&self) -> bool {
        self.content.is_none() || self.verdicts.iter().all(|v| !v.clipped)
    }
}

/// 人读的文本输出：先给结论，再逐视图列越界比例，最后指向预览图。
pub fn report_text(report: &SafeZoneReport, display_path: &str) -> String {
    let mut out = String::new();
    if report.all_clear() {
        out.push_str("cover safe zone: PASS — 内容都在三种裁切视图内\n");
    } else {
        out.push_str("cover safe zone: WARN — 部分内容会被公众号裁切\n");
    }
    out.push_str(&format!(
        "  canvas: {}×{}, common safe zone: ({},{}) {}×{}\n",
        report.width, report.height, report.safe.x, report.safe.y, report.safe.w, report.safe.h
    ));
    match &report.content {
        Some(c) => out.push_str(&format!(
            "  content bbox: ({},{}) {}×{} (density {}%)\n",
            c.rect.x, c.rect.y, c.rect.w, c.rect.h, c.density
        )),
        None => out.push_str("  content: 未检出明显内容（封面可能与背景同色，肉眼复核）\n"),
    }
    for verdict in &report.verdicts {
        out.push_str(&format!(
            "  {:<18} {:<5} clipped {}%\n",
            verdict.kind.label(),
            if verdict.clipped { "WARN" } else { "ok" },
            verdict.clipped_percent
        ));
    }
    out.push_str(&format!("  preview: {display_path}\n"));
    out.push_str("  注：基于像素启发式，非文字识别；渐变背景封面请肉眼核对预览图。");
    out
}

/// `--json` 输出，给 agent 或脚本判断是否需要换封面风格。
pub fn report_json(report: &SafeZoneReport, display_path: &str) -> String {
    let cells: Vec<serde_json::Value> = report
        .verdicts
        .iter()
        .map(|v| {
            serde_json::json!({
                "view": v.kind.label(),
                "clipped_percent": v.clipped_percent,
                "clipped": v.clipped,
            })
        })
        .collect();
    let payload = serde_json::json!({
        "command": "cover-safe-zone",
        "pass": report.all_clear(),
        "preview": display_path,
        "canvas": {"width": report.width, "height": report.height},
        "safe_zone": {"x": report.safe.x, "y": report.safe.y, "w": report.safe.w, "h": report.safe.h},
        "views": cells,
    });
    serde_json::to_string_pretty(&payload)
        .unwrap_or_else(|error| format!("{{\"serialization_error\":\"{error}\"}}"))
}

/// 从封面 PNG 路径做完整检查并写出可视化预览。截图/IO 在这一层，分析逻辑在上面，
/// 所以测试可以用合成 RgbaImage 直接走纯函数，不必造真 PNG 文件。
/// 纯分析入口：不写盘、不截图，preflight 与命令共用同一套判定口径。
pub fn inspect_image(image: &RgbaImage) -> (Rect, Option<ContentBox>, Vec<ViewVerdict>) {
    let (width, height) = image.dimensions();
    let views = views_for(width, height);
    let safe = common_safe_zone(&views).unwrap_or_else(|| views[0].rect);
    let bg = detect_background(image);
    let content = analyze(image, bg);
    let verdicts = content
        .as_ref()
        .map(|c| verdicts(c, &views))
        .unwrap_or_default();
    (safe, content, verdicts)
}

/// 按**内容**猜格式解码，而不是按扩展名。
///
/// 真实事故（2026-12-11）：照片文章把 iPhone 拍的 JPEG 存成了 `index.cover.png`。
/// `image::open` 按扩展名选 PNG 解码器，直接报 `InvalidSignature`，再被包装成
/// 「封面无法解码」——文件本身完全正常，看提示的人会去怀疑封面生成流程，而真正
/// 要改的是那个写错扩展名的环节。项目里另外五个模块都用 `image::open`，这里单独
/// 收一处 sniffing，是因为封面路径上文件名是人手给的、最容易不配套。
pub fn decode_cover(path: &std::path::Path) -> Result<RgbaImage, AppError> {
    let fail = |reason: String| AppError::ImagePrep {
        path: path.to_path_buf(),
        reason,
        hint: "封面需是能解码的 jpg/png/webp；先跑 moonpub cover <article> --screenshot 生成 900×500 封面",
    };
    image::ImageReader::open(path)
        .map_err(|source| fail(format!("封面无法读取：{source}")))?
        .with_guessed_format()
        .map_err(|source| fail(format!("封面格式无法识别：{source}")))?
        .decode()
        .map_err(|source| fail(format!("封面无法解码：{source}")))
        .map(|image| image.to_rgba8())
}

pub fn check_file(
    cover_path: &std::path::Path,
    preview_path: &std::path::Path,
) -> Result<SafeZoneReport, AppError> {
    let image = decode_cover(cover_path)?;
    let (width, height) = image.dimensions();
    let views = views_for(width, height);
    let (safe, content, verdicts) = inspect_image(&image);

    let preview = overlay_previews(&image, &views);
    if let Some(parent) = preview_path.parent() {
        std::fs::create_dir_all(parent).map_err(|source| AppError::Io {
            path: parent.to_path_buf(),
            source,
        })?;
    }
    image::save_buffer_with_format(
        preview_path,
        preview.as_raw(),
        preview.width(),
        preview.height(),
        image::ExtendedColorType::Rgba8,
        image::ImageFormat::Png,
    )
    .map_err(|source| AppError::ImagePrep {
        path: preview_path.to_path_buf(),
        reason: format!("预览图无法写出：{source}"),
        hint: "确认 --out 路径可写，或改用默认路径（文章旁的 .cover-safe-zone.png）",
    })?;

    Ok(SafeZoneReport {
        preview: preview_path.to_path_buf(),
        width,
        height,
        safe,
        content,
        verdicts,
    })
}

/// 产物路径：与 `<slug>.cover.png` 同目录，一眼能找到。
pub fn preview_path(article_path: &std::path::Path) -> std::path::PathBuf {
    let slug = article_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("cover");
    let dir = article_path.parent().unwrap_or(article_path);
    dir.join(format!("{slug}.cover-safe-zone.png"))
}

fn draw_dashed_border(image: &mut RgbaImage, rect: Rect, color: [u8; 4]) {
    let (w, h) = image.dimensions();
    for x in (rect.x..(rect.x + rect.w).min(w)).step_by(10) {
        put(image, x, rect.y, color);
        put(
            image,
            x,
            (rect.y + rect.h).saturating_sub(1).min(h - 1),
            color,
        );
    }
    for y in (rect.y..(rect.y + rect.h).min(h)).step_by(10) {
        put(image, rect.x, y, color);
        put(
            image,
            (rect.x + rect.w).saturating_sub(1).min(w - 1),
            y,
            color,
        );
    }
}

fn put(image: &mut RgbaImage, x: u32, y: u32, color: [u8; 4]) {
    let (w, h) = image.dimensions();
    if x < w && y < h {
        image.put_pixel(x, y, image::Rgba(color));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};

    const CANVAS_W: u32 = 900;
    const CANVAS_H: u32 = 500;

    fn solid(w: u32, h: u32, rgb: [u8; 3]) -> RgbaImage {
        RgbaImage::from_pixel(w, h, Rgba([rgb[0], rgb[1], rgb[2], 255]))
    }

    #[test]
    fn three_views_are_centered_on_the_canvas() {
        let views = views_for(CANVAS_W, CANVAS_H);
        assert_eq!(views.len(), 3);
        let wide = views[0].rect;
        assert_eq!(
            wide,
            Rect {
                x: 0,
                y: (500 - 383) / 2,
                w: 900,
                h: 383
            }
        );
        let square = views[1].rect;
        assert_eq!(
            square,
            Rect {
                x: 200,
                y: 0,
                w: 500,
                h: 500
            }
        );
        // 三者交集必须存在且居中：内容放这里才「哪种裁切都不切」。
        let safe = common_safe_zone(&views).expect("three views must overlap");
        assert_eq!(
            safe,
            Rect {
                x: 200,
                y: (500 - 383) / 2,
                w: 500,
                h: 383
            }
        );
    }

    #[test]
    fn centered_clamps_target_larger_than_canvas() {
        // 用户把画布缩小到 300×200 时也不能算出越界的框。
        let views = views_for(300, 200);
        assert!(
            views
                .iter()
                .all(|v| v.rect.x + v.rect.w <= 300 && v.rect.y + v.rect.h <= 200)
        );
    }

    #[test]
    fn background_is_dominant_color_not_a_corner_noise() {
        let mut img = solid(100, 100, [240, 240, 240]);
        img.put_pixel(0, 0, Rgba([0, 0, 0, 255])); // 一个角有噪点
        assert_eq!(detect_background(&img), [240, 240, 240]);
    }

    #[test]
    fn gradient_corner_and_side_bar_do_not_poison_background() {
        // 第 10 篇真实封面：深底 + 左上绿竖条 + 右上角深绿渐变。
        // 四角取样会把背景带偏成绿色，导致整片深色背景被误判成内容。
        let mut img = solid(CANVAS_W, CANVAS_H, [9, 9, 9]);
        for y in 0..CANVAS_H {
            img.put_pixel(0, y, Rgba([20, 200, 80, 255])); // 左侧竖条
        }
        for y in 0..120 {
            for x in 700..CANVAS_W {
                img.put_pixel(x, y, Rgba([8, 28, 20, 255])); // 右上渐变区
            }
        }
        let bg = detect_background(&img);
        assert!(
            bg[0] <= 16 && bg[1] <= 16,
            "background must stay near-black: {bg:?}"
        );
        assert!(
            analyze(&img, bg).is_none(),
            "decorations alone must not count as content"
        );
    }

    #[test]
    fn detect_content_at_the_left_edge() {
        // 标题贴左边（swiss-tech 那种），分析应把 bbox 的左边界定位到 0。
        let mut img = solid(CANVAS_W, CANVAS_H, [245, 242, 235]);
        for x in 10..300 {
            for y in 320..390 {
                img.put_pixel(x, y, Rgba([20, 20, 20, 255]));
            }
        }
        let content = analyze(&img, detect_background(&img)).expect("dark title detected");
        // SAMPLE_STEP=3，10 不是 3 的倍数，第一个采样点是 12。
        assert_eq!(content.rect.x, 12);
        assert_eq!(content.rect.y, 321);

        let views = views_for(CANVAS_W, CANVAS_H);
        let square = verdicts(&content, &views)
            .into_iter()
            .find(|v| v.kind == ViewKind::Square)
            .expect("square verdict");
        // 方图左裁 200px，标题从 x=10 开始到 300，切掉 190/290 ≈ 65%。
        assert!(
            square.clipped,
            "left-aligned title must be flagged: {square:?}"
        );
        assert!(
            square.clipped_percent > 50,
            "got {}",
            square.clipped_percent
        );
    }

    #[test]
    fn centered_content_passes_all_three_views() {
        let mut img = solid(CANVAS_W, CANVAS_H, [245, 242, 235]);
        for x in 250..650 {
            for y in 200..280 {
                img.put_pixel(x, y, Rgba([20, 20, 20, 255]));
            }
        }
        let content = analyze(&img, detect_background(&img)).expect("title");
        let verdicts = verdicts(&content, &views_for(CANVAS_W, CANVAS_H));
        assert!(
            verdicts.iter().all(|v| !v.clipped),
            "centered content must pass: {verdicts:?}"
        );
    }

    #[test]
    fn bottom_content_is_flagged_for_wide_crop() {
        let mut img = solid(CANVAS_W, CANVAS_H, [245, 242, 235]);
        // 底部确认按钮（工作流封面事故里的手机确认位置）。
        for x in 650..820 {
            for y in 420..470 {
                img.put_pixel(x, y, Rgba([220, 100, 60, 255]));
            }
        }
        let content = analyze(&img, detect_background(&img)).expect("button");
        let wide = verdicts(&content, &views_for(CANVAS_W, CANVAS_H))
            .into_iter()
            .find(|v| v.kind == ViewKind::Wide)
            .expect("wide verdict");
        assert!(
            wide.clipped,
            "bottom button must be flagged for wide crop: {wide:?}"
        );
    }

    #[test]
    fn uniform_image_has_no_content() {
        let img = solid(100, 100, [10, 10, 10]);
        assert!(analyze(&img, detect_background(&img)).is_none());
    }

    #[test]
    fn overlay_draws_borders_without_touching_center() {
        let img = solid(CANVAS_W, CANVAS_H, [245, 242, 235]);
        let views = views_for(CANVAS_W, CANVAS_H);
        let out = overlay_previews(&img, &views);
        assert_ne!(
            out.get_pixel(0, 58).0,
            img.get_pixel(0, 58).0,
            "wide top border"
        );
        assert_eq!(
            out.get_pixel(450, 250).0,
            img.get_pixel(450, 250).0,
            "center untouched"
        );
    }

    #[test]
    fn check_file_writes_a_preview_png_and_reports_verdicts()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let cover = dir.path().join("demo.cover.png");
        let preview = dir.path().join("demo.cover-safe-zone.png");
        let mut img = solid(CANVAS_W, CANVAS_H, [240, 240, 240]);
        for x in 250..650 {
            for y in 200..280 {
                img.put_pixel(x, y, Rgba([10, 10, 10, 255]));
            }
        }
        image::save_buffer_with_format(
            &cover,
            img.as_raw(),
            img.width(),
            img.height(),
            image::ExtendedColorType::Rgba8,
            image::ImageFormat::Png,
        )?;

        let report = check_file(&cover, &preview)?;
        assert_eq!(report.width, CANVAS_W);
        assert_eq!(report.height, CANVAS_H);
        assert!(
            report.all_clear(),
            "centered title must pass: {:?}",
            report.verdicts
        );
        assert_eq!(report.verdicts.len(), 3);
        assert!(preview.exists(), "preview PNG must be written");

        let text = report_text(&report, "demo.cover-safe-zone.png");
        assert!(text.contains("PASS"));
        assert!(text.contains("横版 900×383"));
        let json = report_json(&report, "demo.cover-safe-zone.png");
        let value: serde_json::Value = serde_json::from_str(&json)?;
        assert_eq!(value["command"], "cover-safe-zone");
        assert_eq!(value["pass"], true);
        assert_eq!(value["views"].as_array().map(|a| a.len()), Some(3));
        Ok(())
    }

    #[test]
    fn report_text_and_json_flag_a_clipped_cover() {
        let dir = tempfile::tempdir().expect("tempdir");
        let report = SafeZoneReport {
            preview: dir.path().join("p.png"),
            width: CANVAS_W,
            height: CANVAS_H,
            safe: Rect {
                x: 200,
                y: 58,
                w: 500,
                h: 383,
            },
            content: Some(ContentBox {
                rect: Rect {
                    x: 12,
                    y: 320,
                    w: 288,
                    h: 70,
                },
                density: 4,
            }),
            verdicts: vec![ViewVerdict {
                kind: ViewKind::Square,
                clipped_percent: 65,
                clipped: true,
            }],
        };
        assert!(!report.all_clear());
        let text = report_text(&report, "p.png");
        assert!(text.contains("WARN"));
        assert!(text.contains("65%"));
        let json: serde_json::Value =
            serde_json::from_str(&report_json(&report, "p.png")).expect("valid json");
        assert_eq!(json["pass"], false);
        assert_eq!(json["views"][0]["clipped_percent"], 65);
    }

    #[test]
    fn check_file_rejects_a_non_image_without_panicking() -> Result<(), Box<dyn std::error::Error>>
    {
        let dir = tempfile::tempdir()?;
        let bad = dir.path().join("broken.cover.png");
        std::fs::write(&bad, "not a png")?;
        let err = check_file(&bad, &dir.path().join("preview.png"))
            .expect_err("a broken PNG must be reported, not panicked on");
        assert!(matches!(err, AppError::ImagePrep { .. }), "got {err:?}");
        Ok(())
    }

    /// 扩展名说谎时按内容解码。
    ///
    /// 真实事故（2026-12-11）：照片文章把 iPhone 拍的 JPEG 存成 `index.cover.png`，
    /// `image::open` 按扩展名挑 PNG 解码器，报 `InvalidSignature`，被包装成
    /// 「封面无法解码」。文件本身好好的，错的是名字。
    #[test]
    fn check_file_decodes_a_cover_whose_extension_lies() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let cover = dir.path().join("index.cover.png");
        let preview = dir.path().join("index.cover-safe-zone.png");
        let img = solid(CANVAS_W, CANVAS_H, [240, 240, 240]);
        // JPEG 没有 alpha 通道，按 Rgb8 写。
        let rgb: Vec<u8> = img.pixels().flat_map(|p| [p[0], p[1], p[2]]).collect();
        image::save_buffer_with_format(
            &cover,
            &rgb,
            CANVAS_W,
            CANVAS_H,
            image::ExtendedColorType::Rgb8,
            image::ImageFormat::Jpeg,
        )?;
        assert_eq!(
            image::ImageFormat::from_path(&cover).ok(),
            Some(image::ImageFormat::Png),
            "文件必须仍按名字声称是 PNG，否则这个测试证明不了什么"
        );

        let report = check_file(&cover, &preview)?;
        assert_eq!((report.width, report.height), (CANVAS_W, CANVAS_H));
        assert!(preview.exists(), "预览图仍然要能写出来");
        Ok(())
    }

    #[test]
    fn preview_path_is_suffixed_next_to_the_cover() {
        let path = preview_path(std::path::Path::new("/vault/Articles/demo.md"));
        assert_eq!(
            path,
            std::path::PathBuf::from("/vault/Articles/demo.cover-safe-zone.png")
        );
    }
}
