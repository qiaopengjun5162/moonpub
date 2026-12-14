//! 小红书合规包打包器（Rust 版）。
//!
//! 这是**本地打包器**，不登录、不上传、不发布。它把照片文章归档（assets/ + index.md）
//! 变成 `xhs-publish` 能消费的合规包：
//!
//!   <out>/note-01/{note.md,checks.json,upload-order.txt,images/*.jpg}
//!   <out>/compliance.json
//!   <out>/README.md
//!
//! 原先这套逻辑在用户级 Python skill 脚本 `xhs_package.py` 里。搬进 Rust 不是为了
//! 换语言，而是把「软约束」变成**编译期类型 + 运行时守卫 + 单元测试**：
//!
//!   - 正文日期只能来自 index.md 图注里的事实（`verify_copy_facts`）；
//!   - 话题标签必须合法（`normalize_tags`）；
//!   - 输入图片格式收口在打包器一处：jpg/jpeg/png/webp 进，统一 jpg 出
//!     （下游 `xhs.rs::plan_package` 只列 jpg）；
//!   - 标题计长复用 `xhs::title_len`，不在本模块另抄一把尺子。
//!
//! 语义判断（看图起名、选标签、选照片、终审）仍留给人/模型；本模块只守边界。

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, GenericImage, GenericImageView, Rgba};
use serde_json::{Value, json};

use crate::xhs::{BODY_MAX_CHARS, note_body_within_limit, parse_note_md, title_len};

/// 小红书单篇图文上限（平台硬限制）。这里的两个名字是**别名而不是副本**：
/// 真值只在 `crate::xhs` 一处定义。原先的注释说「放一份常量避免打包器反向依赖
/// 发布器的私有常量」，2026-12-14 核对后这句在本树里不成立——`xhs::MAX_IMAGES` 是
/// `pub(crate)` 而非私有，而本模块已经 `use crate::xhs::title_len`，依赖边本来就在。
/// 手抄的代价是三处各读自己的数字：`--max-images` 的范围校验、`compliance.json` 的
/// `title_limit`、发布期判据 `note_plan_passes`，改一处就出现「打包说合法、发布说超限」。
const MAX_IMAGES: usize = crate::xhs::MAX_IMAGES;
/// 标题预算，同 `xhs::MAX_TITLE_UNITS`；单位是 `title_len` 的计长单位，不是字符数。
const TITLE_LIMIT: usize = crate::xhs::MAX_TITLE_UNITS;
const FRAME_W: u32 = 1080;
const FRAME_H: u32 = 1440;
const JPEG_QUALITY: u8 = 88;
const NAMES_PER_LINE: usize = 5;

/// 正文/标签里绝不许出现的词。与 skill 脚本 `xhs_package.py::FORBIDDEN` 同表，
/// 是平台合规与隐私的硬边界；命中即 `checks.json.passed = false`。
const FORBIDDEN: &[&str] = &[
    "微信",
    "weixin",
    "vx",
    "公众号",
    "二维码",
    "扫码",
    "加我",
    "私聊",
    "http://",
    "https://",
    "www.",
    "电话",
    "手机号",
    "+86",
    "GPS",
    "坐标",
    "经纬度",
    "陈家坡",
    "鄠邑",
    "西安",
    "陕西省",
];

/// 缺省标签只保留不依赖画面的通用项。需要「看懂画面」才能判断的标签
/// （夜拍/星空/植物…）必须由调用方用 `--tags` 显式传入：那是语义判断，
/// 不能假装成程序常量。
const DEFAULT_TAGS: &[&str] = &["随手拍", "生活记录"];

/// 输入图片格式：与 `photo_article.py::IMG_EXT` 一致。
const IMG_EXT: &[&str] = &[".jpg", ".jpeg", ".png", ".webp"];

const TIME_LABEL_FILE: &str = "文件时间（非拍摄时间）";
const TIME_LABEL_SHOT: &str = "拍摄时间";
const HAN_YEAR: &[u8] = "年".as_bytes();
const HAN_MONTH: &[u8] = "月".as_bytes();
const HAN_DAY: &[u8] = "日".as_bytes();

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fit {
    /// 等比缩到 1080x1440 以内，不裁剪不加边（默认）。
    Keep,
    /// 裁切填满 1080x1440（会丢掉超出比例的画面）。
    Fill,
    /// 等比缩放后用纯色填满 1080x1440（会出现色带）。
    Pad,
}

impl Fit {
    fn parse(raw: &str) -> Result<Self, String> {
        match raw {
            "keep" => Ok(Self::Keep),
            "fill" => Ok(Self::Fill),
            "pad" => Ok(Self::Pad),
            other => Err(format!("--fit 只接受 keep|fill|pad，收到 {other}")),
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Keep => "keep",
            Self::Fill => "fill",
            Self::Pad => "pad",
        }
    }

    fn spec(self) -> &'static str {
        match self {
            Self::Keep => "等比缩放到 1080x1440 以内，不裁剪不加边（默认）",
            Self::Fill => "裁切填满 1080x1440",
            Self::Pad => "等比缩放后用纯色填满 1080x1440（会出现色带）",
        }
    }

    fn dims_ok(self, w: u32, h: u32) -> bool {
        match self {
            Self::Keep => w > 0 && h > 0 && w <= FRAME_W && h <= FRAME_H,
            Self::Fill | Self::Pad => w == FRAME_W && h == FRAME_H,
        }
    }
}

#[derive(Debug, Clone)]
pub struct XhsPackageOptions {
    pub src: PathBuf,
    pub out: PathBuf,
    pub article: Option<String>,
    pub titles: Option<String>,
    pub title_base: String,
    /// 自定义正文文件：语义文案由人/模型撰写，但仍经过日期/禁词守卫。
    /// 未指定时用 facts-only 模板正文（默认行为不变）。
    pub copy_file: Option<String>,
    pub tags: Option<String>,
    pub fit: String,
    pub max_images: usize,
    pub bg: String,
}

/// 从 index.md 图注里解析出的时间事实：来源标签、最早/最晚时间戳、允许日期集合。
#[derive(Debug, Clone, PartialEq, Eq)]
struct TimeFacts {
    label: String,
    first: String,
    last: String,
    allowed: BTreeSet<String>,
}

fn read_digits(b: &[u8], mut i: usize, min: usize, max: usize) -> Option<(u32, usize)> {
    let start = i;
    while i < b.len() && b[i].is_ascii_digit() && i - start < max {
        i += 1;
    }
    if i - start < min {
        return None;
    }
    let n = std::str::from_utf8(&b[start..i])
        .ok()?
        .parse::<u32>()
        .ok()?;
    Some((n, i))
}

fn skip_ws(b: &[u8], mut i: usize) -> usize {
    while i < b.len() && b[i].is_ascii_whitespace() {
        i += 1;
    }
    i
}

fn separator(b: &[u8], i: usize, dash: u8, han: &[u8]) -> Option<usize> {
    if b.get(i) == Some(&dash) {
        return Some(i + 1);
    }
    if b.get(i..)?.starts_with(han) {
        return Some(i + han.len());
    }
    None
}

/// 手写日期扫描，等价于 Python 脚本的
/// `(?<!\d)(\d{4})\s*[-年]\s*(\d{1,2})\s*[-月]\s*(\d{1,2})\s*日?`。
/// 不引 regex 依赖；项目一贯做法是能用小函数就别拉库。
/// 返回 (原文命中, 规范化 ISO 日期)。
fn scan_dates(text: &str) -> Vec<(String, String)> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if (i > 0 && b[i - 1].is_ascii_digit()) || !b[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let start = i;
        let Some((year, p)) = read_digits(b, i, 4, 4) else {
            i += 1;
            continue;
        };
        let Some(p) = separator(b, skip_ws(b, p), b'-', HAN_YEAR) else {
            i += 1;
            continue;
        };
        let Some((month, p)) = read_digits(b, skip_ws(b, p), 1, 2) else {
            i += 1;
            continue;
        };
        let Some(p) = separator(b, skip_ws(b, p), b'-', HAN_MONTH) else {
            i += 1;
            continue;
        };
        let Some((day, p)) = read_digits(b, skip_ws(b, p), 1, 2) else {
            i += 1;
            continue;
        };
        // 中文写法允许「1 日」这种数字与「日」之间带空格（Python 正则 `日?` 前的 `\s*`）。
        let after_day = skip_ws(b, p);
        let end = if b.get(after_day..).is_some_and(|s| s.starts_with(HAN_DAY)) {
            after_day + HAN_DAY.len()
        } else {
            p
        };
        out.push((
            text[start..end].to_owned(),
            format!("{year:04}-{month:02}-{day:02}"),
        ));
        i = end;
    }
    out
}

/// 运行时守卫：正文里出现的任何日期都必须在 `allowed`（图注事实集合）里。
/// 「不许编日期」由代码保证，不是写在 SKILL.md 里给模型看的提示词。
fn verify_copy_facts(copy: &str, allowed: &BTreeSet<String>) -> Vec<String> {
    scan_dates(copy)
        .into_iter()
        .filter(|(_, iso)| !allowed.contains(iso))
        .map(|(raw, _)| raw)
        .collect()
}

fn find_timestamp(after: &str) -> Option<String> {
    let b = after.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if !b[i].is_ascii_digit() || (i > 0 && b[i - 1].is_ascii_digit()) {
            i += 1;
            continue;
        }
        if i + 10 > b.len()
            || b[i + 4] != b'-'
            || b[i + 7] != b'-'
            || !b[i..i + 4].iter().all(u8::is_ascii_digit)
            || !b[i + 5..i + 7].iter().all(u8::is_ascii_digit)
            || !b[i + 8..i + 10].iter().all(u8::is_ascii_digit)
        {
            i += 1;
            continue;
        }
        let j = skip_ws(b, i + 10);
        if j == i + 10 || j + 8 > b.len() {
            i += 1;
            continue;
        }
        let clock_ok = b[j..j + 2].iter().all(u8::is_ascii_digit)
            && b[j + 2] == b':'
            && b[j + 3..j + 5].iter().all(u8::is_ascii_digit)
            && b[j + 5] == b':'
            && b[j + 6..j + 8].iter().all(u8::is_ascii_digit);
        if clock_ok {
            return Some(after[i..j + 8].to_owned());
        }
        i += 1;
    }
    None
}

/// 只认「拍摄时间」或「文件时间（非拍摄时间）」后紧跟的时间戳——这是
/// `photo_article.py` 写入的确定性事实。没有任何时间戳则正文不写时间句，
/// 宁可少写也不编造。
fn parse_time_facts(md: &str) -> Option<TimeFacts> {
    let mut stamps: Vec<String> = Vec::new();
    let mut has_shot_label = false;
    for line in md.lines() {
        // 长标签优先：它本身包含「拍摄时间」子串，顺序反了会把来源标错。
        for label in [TIME_LABEL_FILE, TIME_LABEL_SHOT] {
            let Some(pos) = line.find(label) else {
                continue;
            };
            let after = &line[pos + label.len()..];
            if let Some(stamp) = find_timestamp(after) {
                if label == TIME_LABEL_SHOT {
                    has_shot_label = true;
                }
                stamps.push(stamp);
                break;
            }
        }
    }
    if stamps.is_empty() {
        return None;
    }
    stamps.sort();
    let allowed = stamps
        .iter()
        .filter_map(|s| s.get(0..10))
        .map(ToOwned::to_owned)
        .collect::<BTreeSet<_>>();
    Some(TimeFacts {
        label: if has_shot_label {
            TIME_LABEL_SHOT
        } else {
            TIME_LABEL_FILE
        }
        .to_owned(),
        first: stamps[0].clone(),
        last: stamps[stamps.len() - 1].clone(),
        allowed,
    })
}

/// 读 `photo_article.py --name-time` 写出的 `**场景名 HH:MM:SS**` 行。
fn parse_scene_names(md: &str) -> Vec<String> {
    let mut names = Vec::new();
    for line in md.lines() {
        let Some(inner) = line
            .trim()
            .strip_prefix("**")
            .and_then(|s| s.strip_suffix("**"))
        else {
            continue;
        };
        let b = inner.as_bytes();
        if b.len() < 10 || b[b.len() - 9] != b' ' {
            continue;
        }
        let clock = &b[b.len() - 8..];
        let clock_ok = clock[0].is_ascii_digit()
            && clock[1].is_ascii_digit()
            && clock[2] == b':'
            && clock[3].is_ascii_digit()
            && clock[4].is_ascii_digit()
            && clock[5] == b':'
            && clock[6].is_ascii_digit()
            && clock[7].is_ascii_digit();
        if clock_ok {
            names.push(inner[..inner.len() - 9].trim().to_owned());
        }
    }
    names
}

fn forbidden_hits(text: &str) -> Vec<String> {
    let lower = text.to_lowercase();
    FORBIDDEN
        .iter()
        .filter(|t| lower.contains(&t.to_lowercase()))
        .map(|t| (*t).to_owned())
        .collect()
}

/// 把 `--tags` 的 `|` 分隔串规范成标签列表并守卫：非空、无空白、无自带 `#`、
/// 无禁词。返回 Err 表示非法，调用方必须拒绝生成包。
fn normalize_tags(raw: Option<&str>) -> Result<Vec<String>, String> {
    let Some(raw) = raw.filter(|s| !s.trim().is_empty()) else {
        return Ok(DEFAULT_TAGS.iter().map(|t| (*t).to_owned()).collect());
    };
    let tags: Vec<String> = raw
        .split('|')
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(ToOwned::to_owned)
        .collect();
    if tags.is_empty() {
        return Err("--tags 给了但没有有效标签".to_owned());
    }
    let mut errors = Vec::new();
    for tag in &tags {
        if tag.chars().any(char::is_whitespace) {
            errors.push(format!("标签含空白：{tag:?}"));
        }
        if tag.contains('#') {
            errors.push(format!("标签不应自带 #（输出会加）：{tag:?}"));
        }
        for bad in forbidden_hits(tag) {
            errors.push(format!("标签含禁词 {bad:?}：{tag:?}"));
        }
    }
    if errors.is_empty() {
        Ok(tags)
    } else {
        Err(errors.join("；"))
    }
}

/// 正文只由结构化事实拼装：张数（文件数）+ 时间（图注解析），不写景物/地点/故事。
fn safe_body(
    total: usize,
    idx: usize,
    count: usize,
    note_count: usize,
    facts: Option<&TimeFacts>,
) -> String {
    let mut lines = Vec::new();
    if note_count > 1 {
        lines.push(format!(
            "共 {total} 张，分成 {note_count} 篇；这是第 {idx}/{note_count} 篇，本篇 {count} 张。"
        ));
    } else {
        lines.push(format!("共 {total} 张。"));
    }
    if let Some(f) = facts {
        if f.first == f.last {
            lines.push(format!("{} {}。", f.label, f.first));
        } else {
            lines.push(format!(
                "{} {} 至 {}（按时间先后排列）。",
                f.label, f.first, f.last
            ));
        }
    }
    lines.join("\n\n")
}

fn names_block(labels: &[String]) -> String {
    labels
        .chunks(NAMES_PER_LINE)
        .map(|row| row.join("｜"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn parse_hex(rgb: &str) -> Result<Rgba<u8>, String> {
    let hex = rgb.strip_prefix('#').unwrap_or(rgb);
    if hex.len() != 6 {
        return Err(format!("--bg 要 #rrggbb，收到 {rgb}"));
    }
    let channel = |a: usize, b: usize| -> Result<u8, String> {
        u8::from_str_radix(&hex[a..b], 16).map_err(|_| format!("--bg 不是十六进制：{rgb}"))
    };
    Ok(Rgba([channel(0, 2)?, channel(2, 4)?, channel(4, 6)?, 255]))
}

/// 输入 jpg/jpeg/png/webp → 输出 jpg。重新编码天然剥离 EXIF/GPS（不复制 container），
/// 这正是下游 `xhs.rs` 要求的「进包即 jpg、无定位」。
fn transcode(src: &Path, dst: &Path, fit: Fit, bg: Rgba<u8>) -> Result<(u32, u32), String> {
    let img = image::open(src).map_err(|e| format!("解码 {} 失败：{e}", src.display()))?;
    let out = match fit {
        Fit::Keep => img.thumbnail(FRAME_W, FRAME_H),
        Fit::Fill => img.resize_to_fill(FRAME_W, FRAME_H, FilterType::Lanczos3),
        Fit::Pad => {
            let inner = img.resize(FRAME_W, FRAME_H, FilterType::Lanczos3);
            let mut canvas = DynamicImage::new_rgba8(FRAME_W, FRAME_H);
            for y in 0..FRAME_H {
                for x in 0..FRAME_W {
                    canvas.put_pixel(x, y, bg);
                }
            }
            let (iw, ih) = inner.dimensions();
            image::imageops::overlay(
                &mut canvas,
                &inner,
                i64::from(FRAME_W.saturating_sub(iw) / 2),
                i64::from(FRAME_H.saturating_sub(ih) / 2),
            );
            canvas
        }
    };
    let (w, h) = out.dimensions();
    let mut file = fs::File::create(dst).map_err(|e| format!("写 {} 失败：{e}", dst.display()))?;
    let mut encoder = JpegEncoder::new_with_quality(&mut file, JPEG_QUALITY);
    encoder
        .encode_image(&DynamicImage::ImageRgb8(out.to_rgb8()))
        .map_err(|e| format!("编码 {} 失败：{e}", dst.display()))?;
    Ok((w, h))
}

/// 这张图带不带元数据（EXIF / XMP / IPTC / PNG 文本块）。
///
/// 判据在 [`crate::media_meta`] 一处，和 B 站图文动态用的是同一份——两份判据迟早
/// 分叉，分叉之后没人知道哪份是真的。读不到或读不懂都算「带」（故障关闭）：
/// 打包器宁可报不过，也不把一张没查清的图当成干净的。
///
/// 打包产物恒为 JPEG（[`transcode`] 用 `JpegEncoder` 重编码），所以这里不会碰到
/// [`crate::media_meta`] 明确标记为「没查过」的格式。换输出格式时回来复核这句。
fn jpeg_has_exif(path: &Path) -> bool {
    let Ok(bytes) = fs::read(path) else {
        return true;
    };
    crate::media_meta::has_metadata(&bytes)
}

fn iso_now() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let date = crate::timefmt::civil_from_secs(secs);
    let tod = secs.rem_euclid(86_400);
    format!(
        "{}T{:02}:{:02}:{:02}+00:00",
        date,
        tod / 3600,
        (tod % 3600) / 60,
        tod % 60
    )
}

fn write_json(path: &Path, value: &Value) -> Result<(), String> {
    let text = format!(
        "{}\n",
        serde_json::to_string_pretty(value).map_err(|e| e.to_string())?
    );
    fs::write(path, text).map_err(|e| format!("写 {} 失败：{e}", path.display()))
}

/// 生成合规包。返回 compliance.json 的内容，便于 `--json` 输出与测试断言。
pub fn build_package(opts: &XhsPackageOptions) -> Result<Value, String> {
    let tags = normalize_tags(opts.tags.as_deref())?;
    if opts.max_images == 0 || opts.max_images > MAX_IMAGES {
        return Err(format!("--max-images 必须在 1..={MAX_IMAGES} 之间"));
    }
    let fit = Fit::parse(&opts.fit)?;
    let bg = parse_hex(&opts.bg)?;

    let src = fs::canonicalize(&opts.src)
        .map_err(|e| format!("找不到来源目录 {}：{e}", opts.src.display()))?;
    let sources = collect_sources(&src)?;
    let input_formats: Vec<String> = {
        let mut set = BTreeSet::new();
        for p in &sources {
            set.insert(format!(
                ".{}",
                p.extension()
                    .and_then(|x| x.to_str())
                    .unwrap_or("")
                    .to_lowercase()
            ));
        }
        set.into_iter().collect()
    };

    let md = opts
        .article
        .as_ref()
        .and_then(|name| fs::read_to_string(src.join(name)).ok())
        .unwrap_or_default();
    let names = parse_scene_names(&md);
    let time_facts = parse_time_facts(&md);
    let allowed = time_facts
        .as_ref()
        .map(|f| f.allowed.clone())
        .unwrap_or_default();
    let titles: Vec<String> = opts
        .titles
        .as_ref()
        .map(|raw| {
            raw.split('|')
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .map(ToOwned::to_owned)
                .collect()
        })
        .unwrap_or_default();

    let note_count = sources.len().div_ceil(opts.max_images);
    let out = &opts.out;
    fs::create_dir_all(out).map_err(|e| format!("创建输出目录失败：{e}"))?;

    let mut notes = Vec::new();
    for (i, chunk) in sources.chunks(opts.max_images).enumerate() {
        let idx = i + 1;
        let note_dir = out.join(format!("note-{idx:02}"));
        let images = note_dir.join("images");
        fs::create_dir_all(&images).map_err(|e| format!("创建 {} 失败：{e}", images.display()))?;

        let mut dims_ok = true;
        let mut exif_ok = true;
        let mut order = Vec::new();
        for (j, src_img) in chunk.iter().enumerate() {
            let name = format!("{:02}.jpg", j + 1);
            let dst = images.join(&name);
            let (w, h) = transcode(src_img, &dst, fit, bg)?;
            dims_ok &= fit.dims_ok(w, h);
            exif_ok &= !jpeg_has_exif(&dst);
            order.push(format!("images/{name}"));
        }

        let title = titles
            .get(i)
            .cloned()
            .unwrap_or_else(|| format!("{}（{}/{}）", opts.title_base, idx, note_count));
        if title_len(&title) > TITLE_LIMIT {
            eprintln!(
                "⚠️ note-{idx:02} 标题 {} 字，超过小红书 {TITLE_LIMIT} 字上限，发布时会被截断：{title}",
                title_len(&title)
            );
        }

        let offset = i * opts.max_images;
        let labels: Vec<String> = (1..=chunk.len())
            .map(|j| {
                let at = offset + j - 1;
                names
                    .get(at)
                    .cloned()
                    .unwrap_or_else(|| format!("画面 {:02}", at + 1))
            })
            .collect();

        // 语义文案可以来自 --copy-file（人/模型撰写），但排版骨架由程序拼：
        // 标题行取自已过 title_len 守卫的 title，话题标签取自已过 normalize_tags
        // 守卫的 tags——自由文本不能绕过这两道，也不能自己塞 `#话题`。
        // 只有正文段落可替换，且随后与默认正文走同一条 verify_copy_facts /
        // forbidden_hits 守卫链，不存在「自定义文案免检」的后门。
        let body_paragraph = match &opts.copy_file {
            Some(path) => fs::read_to_string(path)
                .map_err(|e| format!("读取 --copy-file {path} 失败：{e}"))?
                .trim()
                .to_owned(),
            None => [
                safe_body(
                    sources.len(),
                    idx,
                    chunk.len(),
                    note_count,
                    time_facts.as_ref(),
                ),
                names_block(&labels),
                "你最喜欢哪一张？".to_owned(),
            ]
            .join("\n\n"),
        };
        let body_lines = [
            format!("# {title}"),
            String::new(),
            body_paragraph,
            String::new(),
            tags.iter()
                .map(|t| format!("#{t}"))
                .collect::<Vec<_>>()
                .join(" "),
            String::new(),
        ];
        let copy = body_lines.join("\n");
        let bad_dates = verify_copy_facts(&copy, &allowed);
        if !bad_dates.is_empty() {
            return Err(format!(
                "note-{idx:02} 正文含非事实日期 {bad_dates:?}；允许的日期集合为 {:?}。拒绝生成。",
                allowed
            ));
        }
        fs::write(note_dir.join("note.md"), &copy).map_err(|e| format!("写 note.md 失败：{e}"))?;
        fs::write(
            note_dir.join("upload-order.txt"),
            format!("{}\n", order.join("\n")),
        )
        .map_err(|e| format!("写 upload-order.txt 失败：{e}"))?;

        let copy_check = forbidden_hits(&copy);
        let title_ok = title_len(&title) <= TITLE_LIMIT;
        // 正文长度用发布期同一个解析器、同一个判据：先 `parse_note_md(&copy)` 取出发布
        // 期真正会送上去的那段正文，再问 `note_body_within_limit`。自己在打包器里重算
        // 一遍「正文 = 段落 + 标签行」就是第二套口径，两套迟早分叉。
        let (_parsed_title, parsed_body) = parse_note_md(&copy);
        let body_chars = parsed_body.chars().count();
        let body_ok = note_body_within_limit(&parsed_body);
        if !body_ok {
            eprintln!(
                "⚠️ note-{idx:02} 正文 {body_chars} 字，超过 {BODY_MAX_CHARS} 字上限（本仓的本地保护阈值，非平台一手口径），发布预检会判不通过",
            );
        }
        // 广告法极限词：只提示不拦。照片笔记里「第一次去」「最好的季节」是常态，
        // 硬拦会让打包器变成噪音、真问题反而被淹掉（与 preflight 同一取舍，
        // 见 src/copy_risk.rs 顶部注释）。所以 copy_risk 不参与 passed 判定。
        let copy_risk = crate::copy_risk::scan_markdown(&copy);
        let check = json!({
            "note": idx,
            "title": title,
            "title_within_limit": title_ok,
            "body_chars": body_chars,
            "body_within_limit": body_ok,
            "image_count": chunk.len(),
            "image_count_within_limit": chunk.len() <= opts.max_images,
            "image_fit": fit.as_str(),
            "all_images_within_spec": dims_ok,
            "all_exif_gps_stripped": exif_ok,
            "copy_check": {"forbidden_hits": copy_check, "passed": copy_check.is_empty()},
            "copy_risk": {
                "blocking": false,
                "hits": copy_risk.hits.iter().map(|h| json!({
                    "rule_id": h.rule_id,
                    "level": h.level.label(),
                    "word": h.word,
                    "origin": h.origin,
                })).collect::<Vec<_>>(),
                "summary": copy_risk.summary(),
            },
            "copy_dates_all_from_facts": bad_dates.is_empty(),
            "time_source": time_facts.as_ref().map(|f| f.label.clone()),
            "passed": chunk.len() <= opts.max_images && dims_ok && exif_ok
                && copy_check.is_empty() && bad_dates.is_empty() && title_ok && body_ok,
        });
        write_json(&note_dir.join("checks.json"), &check)?;
        notes.push(check);
    }

    let overall = notes.iter().all(|n| n["passed"].as_bool() == Some(true));
    let fingerprint = source_fingerprint(&src, opts.article.as_deref())?;
    let compliance = json!({
        "built_at": iso_now(),
        "source_archive": src.display().to_string(),
        "source_article": opts.article,
        "source_fingerprint": fingerprint,
        "source_image_count": sources.len(),
        "source_input_formats": input_formats,
        "transcoded_to_jpeg": input_formats.iter()
            .filter(|f| f.as_str() != ".jpg" && f.as_str() != ".jpeg")
            .collect::<Vec<_>>(),
        "note_count": note_count,
        "max_images_per_note": opts.max_images,
        "image_spec": fit.spec(),
        "title_limit": TITLE_LIMIT,
        "body_limit": BODY_MAX_CHARS,
        "topic_tags": tags,
        "publish_action": "none",
        "notes": notes,
        "manual_visual_review": {
            "status": "打包器只做确定性检查；发布前仍需用户逐张看图确认",
            "checked_for": ["人脸/人物", "车牌", "门牌地址", "聊天记录/截图", "证件票据", "商标广告", "二维码水印"],
            "result": "程序不判断画面内容，人工终审未完成",
        },
        "overall_passed": overall,
    });
    write_json(&out.join("compliance.json"), &compliance)?;
    let readme = format!(
        "# 小红书合规素材包（未发布）\n\n\
         - 来源归档：`{}`\n\
         - 共 {} 张，拆成 {} 篇，每篇不超过 {} 张。\n\
         - 图片处理：{}，已剥离 EXIF/GPS。\n\
         - 标题控制在 {TITLE_LIMIT} 字内（小红书编辑器上限）。\n\
         - 正文控制在 {BODY_MAX_CHARS} 字内（本仓的本地保护阈值，平台文档未写；超过则发布预检判不通过）。\n\
         - 话题标签保留在正文末尾，小红书据此建立话题入口。\n\
         - 文案不含二维码、微信/外链、电话、精确坐标或反查地址。\n\
         - **本包不会自动发布**；请在小红书 App 内人工上传并逐张确认后再发。\n\n\
         发布前人工清单：\n\n\
         1. 逐张看图，确认无人脸、车牌、门牌、聊天截图、证件票据、二维码水印。\n\
         2. 确认文案和图片均无站外导流（微信/二维码/外链/口令/联系方式）。\n\
         3. 确认标题、话题标签符合当期平台规则；发布后按平台门禁复查。\n",
        src.display(),
        sources.len(),
        note_count,
        opts.max_images,
        fit.spec(),
    );
    fs::write(out.join("README.md"), readme).map_err(|e| format!("写 README.md 失败：{e}"))?;
    Ok(compliance)
}

/// 列出归档里参与打包的源图片（已排序）。
///
/// 打包与指纹复核共用这一份枚举：两处各写一遍过滤规则，迟早会在「加一种输入格式」
/// 时只改一处，指纹就会对一个根本没变的源报「变过」。
fn collect_sources(src: &Path) -> Result<Vec<PathBuf>, String> {
    let assets = src.join("assets");
    if !assets.is_dir() {
        return Err(format!("找不到 assets 目录：{}", assets.display()));
    }
    let mut sources: Vec<PathBuf> = fs::read_dir(&assets)
        .map_err(|e| format!("读取 assets 失败：{e}"))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .and_then(|x| x.to_str())
                    .is_some_and(|x| IMG_EXT.contains(&format!(".{}", x.to_lowercase()).as_str()))
        })
        .collect();
    sources.sort(); // 与 Python 按文件名排序一致，分篇与命名确定
    if sources.is_empty() {
        return Err(format!(
            "assets 里没有可用图片（{}）：{}",
            IMG_EXT.join(", "),
            assets.display()
        ));
    }
    Ok(sources)
}

/// 源内容指纹：`--article` 指定的那份 md（没有就是空）+ `assets/` 里每张图的
/// 「文件名 + 字节数 + 内容」。
///
/// 每一段都先写长度再写内容：否则 `("ab", "c")` 与 `("a", "bc")` 会算出同一个哈希，
/// 源改过却判成没改。`xhs-publish` 预检时重算它并与 `compliance.json` 里记的比对，
/// 不一致说明源在打包之后变过（返工、换图、改图注），那份包只对打包那一刻的源成立。
pub(crate) fn source_fingerprint(src: &Path, article: Option<&str>) -> Result<String, String> {
    let sources = collect_sources(src)?;
    let mut hasher = blake3::Hasher::new();
    let article_name = article.unwrap_or("");
    let article_bytes = match article {
        Some(name) => fs::read(src.join(name)).unwrap_or_default(),
        None => Vec::new(),
    };
    hasher.update(&(article_name.len() as u64).to_le_bytes());
    hasher.update(article_name.as_bytes());
    hasher.update(&(article_bytes.len() as u64).to_le_bytes());
    hasher.update(&article_bytes);
    hasher.update(&(sources.len() as u64).to_le_bytes());
    for path in &sources {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let bytes = fs::read(path).map_err(|e| format!("读 {} 失败：{e}", path.display()))?;
        hasher.update(&(name.len() as u64).to_le_bytes());
        hasher.update(name.as_bytes());
        hasher.update(&(bytes.len() as u64).to_le_bytes());
        hasher.update(&bytes);
    }
    Ok(hasher.finalize().to_hex().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::ImageFormat;

    fn allowed(dates: &[&str]) -> BTreeSet<String> {
        dates.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn scan_dates_matches_iso_and_spaced_chinese_forms() {
        let got = scan_dates("2025-09-06 和 2025 年 10 月 1 日，还有 2026-1-2");
        assert_eq!(
            got.iter()
                .map(|(raw, iso)| (raw.as_str(), iso.as_str()))
                .collect::<Vec<_>>(),
            vec![
                ("2025-09-06", "2025-09-06"),
                ("2025 年 10 月 1 日", "2025-10-01"),
                ("2026-1-2", "2026-01-02"),
            ]
        );
    }

    #[test]
    fn scan_dates_does_not_start_inside_a_longer_number() {
        assert!(scan_dates("20255-01-01").is_empty());
        assert!(scan_dates("编号12025-01-01").is_empty());
        assert_eq!(scan_dates("编号 2025-01-01").len(), 1);
    }

    #[test]
    fn copy_facts_guard_rejects_dates_outside_caption_facts() {
        let ok = allowed(&["2025-09-06"]);
        assert!(verify_copy_facts("拍摄时间 2025-09-06 21:01:02。", &ok).is_empty());
        // 中文写法的同一天必须按等价日期放行，不能因格式不同误杀。
        assert!(verify_copy_facts("2025 年 9 月 6 日夜里。", &ok).is_empty());
        let evil = verify_copy_facts("2025 年 10 月 1 日到次日 0 点。", &ok);
        assert_eq!(evil, vec!["2025 年 10 月 1 日"]);
    }

    #[test]
    fn copy_facts_guard_with_empty_facts_rejects_every_date() {
        assert!(!verify_copy_facts("2025-09-06", &BTreeSet::new()).is_empty());
    }

    #[test]
    fn time_facts_prefers_file_time_label_over_its_shot_time_substring() {
        // 「文件时间（非拍摄时间）」本身含「拍摄时间」子串：顺序反了会把来源
        // 错标成 EXIF 拍摄时间，这是历史上真实发生过的误标形态。
        let md = "![文件时间（非拍摄时间） 2025-08-07 15:19:31](a.jpg)\n\
                  ![文件时间（非拍摄时间） 2025-08-08 15:19:31](b.jpg)\n";
        let facts = parse_time_facts(md).expect("should parse");
        assert_eq!(facts.label, TIME_LABEL_FILE);
        assert_eq!(facts.first, "2025-08-07 15:19:31");
        assert_eq!(facts.last, "2025-08-08 15:19:31");
        assert_eq!(facts.allowed, allowed(&["2025-08-07", "2025-08-08"]));
    }

    #[test]
    fn time_facts_handles_shot_label_and_no_timestamp() {
        let md = "![拍摄时间 2025-09-06 21:01:02](a.jpg)\n";
        let facts = parse_time_facts(md).expect("should parse");
        assert_eq!(facts.label, TIME_LABEL_SHOT);
        assert_eq!(facts.first, facts.last);
        assert!(parse_time_facts("纯文字，没有时间戳").is_none());
    }

    #[test]
    fn scene_names_follow_the_bold_clock_format() {
        let md = "**云隙银河 15:19:31**\n普通一行\n**另一处 08:00:00**\n";
        assert_eq!(parse_scene_names(md), vec!["云隙银河", "另一处"]);
    }

    #[test]
    fn default_tags_are_content_independent() {
        assert_eq!(normalize_tags(None).unwrap(), vec!["随手拍", "生活记录"]);
        assert_eq!(
            normalize_tags(Some("   ")).unwrap(),
            vec!["随手拍", "生活记录"]
        );
    }

    #[test]
    fn explicit_tags_are_normalized_and_guarded() {
        assert_eq!(
            normalize_tags(Some("夜拍| 星空 |银河")).unwrap(),
            vec!["夜拍", "星空", "银河"]
        );
        assert!(normalize_tags(Some("星空 银河")).is_err());
        assert!(normalize_tags(Some("#星空")).is_err());
        assert!(normalize_tags(Some("加我")).is_err());
        assert!(normalize_tags(Some("| |")).is_err());
    }

    #[test]
    fn body_is_built_only_from_counts_and_facts() {
        let facts = parse_time_facts("![文件时间（非拍摄时间） 2025-08-07 15:19:31](a.jpg)\n");
        let body = safe_body(23, 2, 18, 2, facts.as_ref());
        assert!(body.contains("共 23 张，分成 2 篇"));
        assert!(body.contains("文件时间（非拍摄时间） 2025-08-07 15:19:31"));
        assert!(!body.contains("夜")); // 不写景物/地点/故事
        assert_eq!(safe_body(1, 1, 1, 1, None), "共 1 张。");
    }

    #[test]
    fn forbidden_hits_are_case_insensitive() {
        assert!(!forbidden_hits("扫码关注").is_empty());
        assert!(!forbidden_hits("见 HTTPS://example.com").is_empty());
        assert!(forbidden_hits("云层缝隙透出银河").is_empty());
    }

    #[test]
    fn transcode_png_to_jpeg_strips_metadata_and_fits_frame() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("in.png");
        let dst = dir.path().join("out.jpg");
        DynamicImage::new_rgb8(2000, 1500)
            .write_to(&mut fs::File::create(&src).unwrap(), ImageFormat::Png)
            .unwrap();
        let (w, h) = transcode(&src, &dst, Fit::Keep, Rgba([0, 0, 0, 255])).unwrap();
        assert_eq!(image::image_dimensions(&dst).unwrap(), (w, h));
        assert!(w <= FRAME_W && h <= FRAME_H);
        assert_eq!(
            image::guess_format(&fs::read(&dst).unwrap()).unwrap(),
            ImageFormat::Jpeg
        );
        assert!(!jpeg_has_exif(&dst));
        // fill/pad 必须正好是 1080x1440
        let fill = dir.path().join("fill.jpg");
        transcode(&src, &fill, Fit::Fill, Rgba([0, 0, 0, 255])).unwrap();
        assert_eq!(image::image_dimensions(&fill).unwrap(), (FRAME_W, FRAME_H));
        let pad = dir.path().join("pad.jpg");
        transcode(&src, &pad, Fit::Pad, Rgba([30, 77, 66, 255])).unwrap();
        assert_eq!(image::image_dimensions(&pad).unwrap(), (FRAME_W, FRAME_H));
    }

    fn make_archive(dir: &Path, md: &str, n: usize) {
        let assets = dir.join("assets");
        fs::create_dir_all(&assets).unwrap();
        for i in 0..n {
            let path = assets.join(format!("{:04}.png", i + 1));
            DynamicImage::new_rgb8(40 + i as u32, 30)
                .write_to(&mut fs::File::create(&path).unwrap(), ImageFormat::Png)
                .unwrap();
        }
        fs::write(dir.join("index.md"), md).unwrap();
    }

    #[test]
    fn end_to_end_package_is_consumable_by_xhs_publish_preflight() {
        let dir = tempfile::tempdir().unwrap();
        make_archive(
            dir.path(),
            "![文件时间（非拍摄时间） 2025-08-07 15:19:31](0001.png)\n**云隙银河 15:19:31**\n",
            2,
        );
        let out = dir.path().join("out");
        let comp = build_package(&XhsPackageOptions {
            src: dir.path().to_path_buf(),
            out: out.clone(),
            article: Some("index.md".to_owned()),
            titles: Some("云隙银河".to_owned()),
            title_base: "测试".to_owned(),
            copy_file: None,
            tags: Some("夜拍|星空".to_owned()),
            fit: "keep".to_owned(),
            max_images: 18,
            bg: "#1e4d42".to_owned(),
        })
        .unwrap();
        assert_eq!(comp["overall_passed"], true);
        assert_eq!(comp["source_input_formats"], json!([".png"]));
        assert_eq!(comp["transcoded_to_jpeg"], json!([".png"]));
        assert_eq!(comp["topic_tags"], json!(["夜拍", "星空"]));
        let note = fs::read_to_string(out.join("note-01/note.md")).unwrap();
        assert!(note.contains("# 云隙银河"));
        assert!(note.contains("文件时间（非拍摄时间） 2025-08-07 15:19:31"));
        assert!(note.contains("#夜拍 #星空"));
        assert_eq!(
            fs::read_to_string(out.join("note-01/upload-order.txt")).unwrap(),
            "images/01.jpg\nimages/02.jpg\n"
        );
        // 关键闭环：产物必须过下游发布端的全部硬门禁（不联网）。
        let report = crate::xhs::plan_package(&out, Some("note-01"), false).unwrap();
        assert!(report.passed, "preflight 应放行 Rust 打的包");
        assert_eq!(report.notes[0].image_count, 2);
    }

    /// 超长的正文必须写进产物，而不是只在 stderr 喊一声。这条测试钉的是
    /// `body_ok` → `checks.json` → `passed` → `overall_passed` 这条链：环上任一处断掉，
    /// 超长的包就会以 `overall_passed=true` 出门，而下游 `xhs publish` 只看这个
    /// 字段决定是否放行。
    #[test]
    fn overlong_body_is_reported_in_the_package_not_just_stderr() {
        let dir = tempfile::tempdir().unwrap();
        make_archive(
            dir.path(),
            "![文件时间（非拍摄时间） 2025-08-07 15:19:31](0001.png)\n**云隙银河 15:19:31**\n",
            2,
        );
        // 用 `--copy-file` 灌一段确定性超长正文：不带数字、日期、外链，绕开另外
        // 两道守卫，让失败原因只剩「长度」这一个变量。
        let copy = dir.path().join("copy.md");
        fs::write(&copy, "夜".repeat(BODY_MAX_CHARS + 50)).unwrap();
        let out = dir.path().join("out");
        let comp = build_package(&XhsPackageOptions {
            src: dir.path().to_path_buf(),
            out: out.clone(),
            article: Some("index.md".to_owned()),
            titles: Some("云隙银河".to_owned()),
            title_base: "测试".to_owned(),
            copy_file: Some(copy.display().to_string()),
            tags: Some("夜拍|星空".to_owned()),
            fit: "keep".to_owned(),
            max_images: 18,
            bg: "#1e4d42".to_owned(),
        })
        .unwrap();

        assert_eq!(comp["notes"][0]["body_within_limit"], false);
        assert!(
            comp["notes"][0]["body_chars"].as_u64().unwrap() > BODY_MAX_CHARS as u64,
            "body_chars 必须与判据同源，不能各算一遍"
        );
        assert_eq!(comp["notes"][0]["passed"], false);
        assert_eq!(comp["overall_passed"], false);
    }

    /// 源指纹必须「源不变则不变、源一变就变」：发布端靠它判断旧包还能不能用。
    #[test]
    fn source_fingerprint_changes_only_when_the_source_changes() {
        let dir = tempfile::tempdir().unwrap();
        make_archive(
            dir.path(),
            "![文件时间（非拍摄时间） 2025-08-07 15:19:31](0001.png)\n",
            2,
        );
        let before = source_fingerprint(dir.path(), Some("index.md")).unwrap();
        assert_eq!(
            before,
            source_fingerprint(dir.path(), Some("index.md")).unwrap(),
            "同一个源重算必须一致，指纹里不能有时间戳之类的噪声"
        );

        // 换图内容（文件名不变）：只按「文件名 + 字节数」的指纹在重新压缩后可能漏掉，
        // 内容哈希不会。
        DynamicImage::new_rgb8(99, 30)
            .write_to(
                &mut fs::File::create(dir.path().join("assets/0001.png")).unwrap(),
                ImageFormat::Png,
            )
            .unwrap();
        let after_image = source_fingerprint(dir.path(), Some("index.md")).unwrap();
        assert_ne!(before, after_image, "换图内容后指纹必须变");

        // 改图注：图注决定正文事实，同样是源的一部分。
        fs::write(
            dir.path().join("index.md"),
            "![文件时间（非拍摄时间） 2025-08-08 15:19:31](0001.png)\n",
        )
        .unwrap();
        let after_md = source_fingerprint(dir.path(), Some("index.md")).unwrap();
        assert_ne!(after_image, after_md, "改图注后指纹必须变");

        // 增一张图也要变。
        DynamicImage::new_rgb8(50, 30)
            .write_to(
                &mut fs::File::create(dir.path().join("assets/0003.png")).unwrap(),
                ImageFormat::Png,
            )
            .unwrap();
        assert_ne!(
            after_md,
            source_fingerprint(dir.path(), Some("index.md")).unwrap(),
            "增图后指纹必须变"
        );
    }

    /// 返工之后旧包必须作废：`overall_passed` 只对打包那一刻的源成立。
    #[test]
    fn plan_package_rejects_a_package_whose_source_changed_after_packaging() {
        let dir = tempfile::tempdir().unwrap();
        make_archive(
            dir.path(),
            "![文件时间（非拍摄时间） 2025-08-07 15:19:31](0001.png)\n",
            2,
        );
        let out = dir.path().join("out");
        build_package(&XhsPackageOptions {
            src: dir.path().to_path_buf(),
            out: out.clone(),
            article: Some("index.md".to_owned()),
            titles: Some("云隙银河".to_owned()),
            title_base: "测试".to_owned(),
            copy_file: None,
            tags: Some("夜拍|星空".to_owned()),
            fit: "keep".to_owned(),
            max_images: 18,
            bg: "#1e4d42".to_owned(),
        })
        .unwrap();

        // 源没变：放行，且不留警告。
        let fresh = crate::xhs::plan_package(&out, Some("note-01"), false).unwrap();
        assert!(fresh.passed);
        assert!(fresh.warnings.is_empty(), "{:?}", fresh.warnings);

        // 返工：换掉一张源图。
        DynamicImage::new_rgb8(99, 30)
            .write_to(
                &mut fs::File::create(dir.path().join("assets/0001.png")).unwrap(),
                ImageFormat::Png,
            )
            .unwrap();
        let err = crate::xhs::plan_package(&out, Some("note-01"), false)
            .expect_err("源变了，旧包必须被拒");
        assert!(err.contains("源内容在打包之后变过"), "{err}");
    }

    /// 复核不了（源目录没了 / 老包没记指纹）不能变成硬拦：按原包继续，但必须留警告
    /// —— 静默跳过等于守卫悄悄失效。
    #[test]
    fn plan_package_warns_when_the_source_cannot_be_rechecked() {
        let dir = tempfile::tempdir().unwrap();
        make_archive(
            dir.path(),
            "![文件时间（非拍摄时间） 2025-08-07 15:19:31](0001.png)\n",
            1,
        );
        let out = dir.path().join("out");
        build_package(&XhsPackageOptions {
            src: dir.path().to_path_buf(),
            out: out.clone(),
            article: Some("index.md".to_owned()),
            titles: Some("云隙银河".to_owned()),
            title_base: "测试".to_owned(),
            copy_file: None,
            tags: Some("夜拍|星空".to_owned()),
            fit: "keep".to_owned(),
            max_images: 18,
            bg: "#1e4d42".to_owned(),
        })
        .unwrap();

        // 源目录里的 assets 没了：复核不了 → 警告 + 放行。
        fs::remove_dir_all(dir.path().join("assets")).unwrap();
        let report = crate::xhs::plan_package(&out, Some("note-01"), false).unwrap();
        assert!(report.passed);
        assert!(
            report.warnings.iter().any(|w| w.contains("无法复核源指纹")),
            "{:?}",
            report.warnings
        );

        // 老包没有 source_fingerprint：同样只警告。
        let compliance_path = out.join("compliance.json");
        let mut comp: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&compliance_path).unwrap()).unwrap();
        comp.as_object_mut().unwrap().remove("source_fingerprint");
        fs::write(&compliance_path, comp.to_string()).unwrap();
        let report = crate::xhs::plan_package(&out, Some("note-01"), false).unwrap();
        assert!(
            report
                .warnings
                .iter()
                .any(|w| w.contains("没有 source_fingerprint")),
            "{:?}",
            report.warnings
        );
    }

    #[test]
    fn copy_file_replaces_body_but_keeps_title_tags_and_guards() {
        let dir = tempfile::tempdir().unwrap();
        make_archive(
            dir.path(),
            "![文件时间（非拍摄时间） 2025-08-07 15:19:31](0001.png)\n",
            1,
        );
        let copy_path = dir.path().join("custom.txt");
        // 语义文案由人写；只含事实日期，不含话题标签（标签必须由 --tags 生成）。
        fs::write(
            &copy_path,
            "云缝里漏下月光，是 2025-08-07 存进来的那张旧图。\n",
        )
        .unwrap();
        let out = dir.path().join("out");
        let comp = build_package(&XhsPackageOptions {
            src: dir.path().to_path_buf(),
            out: out.clone(),
            article: Some("index.md".to_owned()),
            titles: Some("云隙银河".to_owned()),
            title_base: "测试".to_owned(),
            copy_file: Some(copy_path.to_string_lossy().to_string()),
            tags: Some("夜拍|星空".to_owned()),
            fit: "keep".to_owned(),
            max_images: 18,
            bg: "#1e4d42".to_owned(),
        })
        .unwrap();
        let note = fs::read_to_string(out.join("note-01/note.md")).unwrap();
        // 自定义正文进来了。
        assert!(note.contains("云缝里漏下月光"));
        // 默认模板的机器说明行不再出现。
        assert!(!note.contains("共 1 张"));
        assert!(!note.contains("你最喜欢"));
        // 标题与标签仍由程序骨架拼装，没被自由文本替换掉。
        assert!(note.contains("# 云隙银河"));
        assert!(note.contains("#夜拍 #星空"));
        // 下游门禁仍放行。
        assert_eq!(comp["overall_passed"], true);
        assert!(
            crate::xhs::plan_package(&out, Some("note-01"), false)
                .unwrap()
                .passed
        );
    }

    #[test]
    fn copy_risk_warns_without_blocking_the_package() {
        let dir = tempfile::tempdir().unwrap();
        make_archive(
            dir.path(),
            "![文件时间（非拍摄时间） 2025-08-07 15:19:31](0001.png)\n",
            1,
        );
        let copy_path = dir.path().join("hype.txt");
        // 极限词是提示不是门禁：照片笔记里「第一次去」「最好的季节」是常态。
        fs::write(&copy_path, "这是 2025-08-07 存进来的那张，行业第一好看。\n").unwrap();
        let out = dir.path().join("out");
        let comp = build_package(&XhsPackageOptions {
            src: dir.path().to_path_buf(),
            out: out.clone(),
            article: Some("index.md".to_owned()),
            titles: Some("云隙银河".to_owned()),
            title_base: "测试".to_owned(),
            copy_file: Some(copy_path.to_string_lossy().to_string()),
            tags: Some("夜拍|星空".to_owned()),
            fit: "keep".to_owned(),
            max_images: 18,
            bg: "#1e4d42".to_owned(),
        })
        .unwrap();

        let risk = &comp["notes"][0]["copy_risk"];
        assert_eq!(risk["blocking"], false, "copy_risk 不参与门禁：{risk}");
        let hits = risk["hits"].as_array().expect("hits 必须是数组");
        assert!(!hits.is_empty(), "「行业第一」应该命中：{risk}");
        assert!(
            hits.iter().any(|h| h["word"] == "第一"),
            "命中里要有「第一」：{hits:?}"
        );
        assert!(
            hits.iter().any(|h| h["level"] == "high-risk"),
            "排名宣称是 high-risk：{hits:?}"
        );

        // 关键：命中了但包仍然放行，下游发布门禁也不拦。
        assert_eq!(comp["overall_passed"], true, "copy_risk 命中不能让包变红");
        assert!(
            crate::xhs::plan_package(&out, Some("note-01"), false)
                .unwrap()
                .passed,
            "下游门禁也不该因为 copy_risk 拦下"
        );
    }

    #[test]
    fn copy_file_with_unfactored_date_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        make_archive(
            dir.path(),
            "![文件时间（非拍摄时间） 2025-08-07 15:19:31](0001.png)\n",
            1,
        );
        let copy_path = dir.path().join("evil.txt");
        // 语义文案如果编造了非事实日期，守卫必须在写盘前拒绝——
        // --copy-file 不是免检后门。
        fs::write(&copy_path, "那是 2025-10-01 拍的。\n").unwrap();
        let err = build_package(&XhsPackageOptions {
            src: dir.path().to_path_buf(),
            out: dir.path().join("out"),
            article: Some("index.md".to_owned()),
            titles: Some("云隙银河".to_owned()),
            title_base: "测试".to_owned(),
            copy_file: Some(copy_path.to_string_lossy().to_string()),
            tags: None,
            fit: "keep".to_owned(),
            max_images: 18,
            bg: "#1e4d42".to_owned(),
        })
        .unwrap_err();
        assert!(err.contains("非事实日期"), "err={err}");
        assert!(err.contains("2025-10-01"), "err={err}");
    }

    #[test]
    fn build_refuses_copy_with_unfactored_date() {
        let dir = tempfile::tempdir().unwrap();
        // 图注事实是 8-07，但标题塞了 10-01：守卫必须在写盘前拒绝。
        make_archive(
            dir.path(),
            "![文件时间（非拍摄时间） 2025-08-07 15:19:31](0001.png)\n",
            1,
        );
        let err = build_package(&XhsPackageOptions {
            src: dir.path().to_path_buf(),
            out: dir.path().join("out"),
            article: Some("index.md".to_owned()),
            titles: Some("2025 年 10 月 1 日".to_owned()),
            title_base: "测试".to_owned(),
            copy_file: None,
            tags: None,
            fit: "keep".to_owned(),
            max_images: 18,
            bg: "#1e4d42".to_owned(),
        })
        .unwrap_err();
        assert!(err.contains("非事实日期"), "{err}");
    }

    #[test]
    fn build_rejects_illegal_tags_and_bad_fit() {
        let dir = tempfile::tempdir().unwrap();
        make_archive(dir.path(), "", 1);
        let base = XhsPackageOptions {
            src: dir.path().to_path_buf(),
            out: dir.path().join("out"),
            article: None,
            titles: None,
            title_base: "测试".to_owned(),
            copy_file: None,
            tags: Some("#星空".to_owned()),
            fit: "keep".to_owned(),
            max_images: 18,
            bg: "#1e4d42".to_owned(),
        };
        assert!(build_package(&base).unwrap_err().contains("标签不应自带"));
        let mut bad_fit = base;
        bad_fit.tags = None;
        bad_fit.fit = "stretch".to_owned();
        assert!(build_package(&bad_fit).unwrap_err().contains("--fit"));
    }
}
