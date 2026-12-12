//! 照片文章生成器（Rust 版，替代用户级 skill 的 photo_article.py）。
//!
//! 把照片目录按拍摄时间分组（day=日历日；night=把 cutoff 点前的凌晨折叠到前一天），
//! 为每组写出 index.md + assets/ + index.sources.json。图注只写 EXIF/文件时间里的
//! 事实，绝不描述画面、反查地址或编故事——「实事求是」由构造保证：每个 token 都
//! 来自解析出的 EXIF 标签或明确标注的文件时间。
//!
//! 与 Python 版的能力差异（诚实说明）：
//!   - EXIF 用 `kamadak-exif`（纯 Rust）而非手写 APP1/TIFF 扫描，覆盖同一批标签；
//!   - 尺寸用 `image` crate 读，PNG/WebP 也能给出（Python 版只给了 jpg 的）；
//!   - 场景名/AI 注记仍由调用方从 JSON 文件注入（语义判断，程序不假装判断）。

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use exif::{In, Tag};
use sha2::{Digest, Sha256};

use crate::timefmt::civil_from_days;

const IMG_EXT: &[&str] = &[".jpg", ".jpeg", ".png", ".webp"];
const HEIC_EXT: &[&str] = &[".heic", ".heif"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupMode {
    Day,
    Night,
}

impl GroupMode {
    pub(crate) fn parse(raw: &str) -> Result<Self, String> {
        match raw {
            "day" => Ok(Self::Day),
            "night" => Ok(Self::Night),
            other => Err(format!("--group 只接受 day|night，收到 {other}")),
        }
    }
}

#[derive(Debug, Clone)]
pub struct PhotoArticleOptions {
    pub srcs: Vec<PathBuf>,
    pub out: PathBuf,
    pub group: GroupMode,
    pub night_cutoff: u32,
    pub gps_precision: u32,
    pub min_photos: usize,
    pub titles_file: Option<PathBuf>,
    pub photo_notes_file: Option<PathBuf>,
    pub note: Option<String>,
    pub title: Option<String>,
    pub name_time: bool,
    pub hour_headings: bool,
    pub compact_caption: bool,
    pub dry_run: bool,
}

/// 一个确定性的时刻。全部字段来自 EXIF 字符串或文件 mtime 的 localtime，
/// 不做时区归一化（归一化就是编造）。
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Moment {
    y: i32,
    mo: u32,
    d: u32,
    h: u32,
    mi: u32,
    s: u32,
}

impl Moment {
    fn iso_date(&self) -> String {
        format!("{:04}-{:02}-{:02}", self.y, self.mo, self.d)
    }

    fn clock(&self) -> String {
        format!("{:02}:{:02}:{:02}", self.h, self.mi, self.s)
    }

    fn stamp(&self) -> String {
        format!("{} {}", self.iso_date(), self.clock())
    }

    fn iso_seconds(&self) -> String {
        self.stamp().replace(' ', "T")
    }

    /// night 模式把 cutoff 点前的凌晨折叠到前一天（跨月/跨年都要对）。
    fn group_date(&self, mode: GroupMode, cutoff: u32) -> String {
        if mode == GroupMode::Night && self.h < cutoff {
            return predecessor_date(self.y, self.mo, self.d);
        }
        self.iso_date()
    }
}

/// 返回 date 的前一天（用 civil_from_days 的逆：天数 -1，避免手写闰年）。
fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = y - i32::from(m <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = m as i32 + if m > 2 { -3 } else { 9 };
    let doy = (153 * mp + 2) / 5 + d as i32 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    i64::from(era) * 146_097 + i64::from(doe) - 719_468
}

fn predecessor_date(y: i32, m: u32, d: u32) -> String {
    civil_from_days(days_from_civil(y, m, d) - 1)
}

/// 无 ET 依赖的本地时间读取：文件 mtime 是系统事实，按本机 localtime 解读。
/// 两个平台都走线程安全变体；进程级 TZ 变化不由本工具负责。
/// POSIX 的 localtime_r(src, dest) 返回 dest 指针；Windows 的 localtime_s(dest, src)
/// 参数顺序相反且返回 errno_t（0 成功）。差异只在这一处，tm -> Moment 共用。
fn local_moment(secs: i64) -> Option<Moment> {
    let t = secs as libc::time_t;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    #[cfg(not(windows))]
    let ok = !unsafe { libc::localtime_r(&t, &mut tm) }.is_null();
    #[cfg(windows)]
    let ok = unsafe { libc::localtime_s(&mut tm, &t) } == 0;
    if !ok {
        return None;
    }
    Some(Moment {
        y: tm.tm_year + 1900,
        mo: (tm.tm_mon + 1) as u32,
        d: tm.tm_mday as u32,
        h: tm.tm_hour as u32,
        mi: tm.tm_min as u32,
        s: tm.tm_sec as u32,
    })
}

/// 本地今天的日期（对齐 Python 的 date.today()）。用 localtime 而非 UTC，
/// 否则在 UTC+8 的凌晨会写成前一天。
fn local_today() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    local_moment(now)
        .map(|m| m.iso_date())
        .unwrap_or_else(crate::timefmt::today_utc)
}

fn file_moment(path: &Path) -> Option<Moment> {
    let secs = fs::metadata(path)
        .ok()?
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_secs() as i64;
    local_moment(secs)
}

/// EXIF 的 'YYYY:MM:DD HH:MM:SS' → Moment。只认这个格式，不猜。
fn parse_exif_moment(text: &str) -> Option<Moment> {
    let b = text.as_bytes();
    if b.len() < 19 {
        return None;
    }
    let num =
        |a: usize, z: usize| -> Option<u32> { std::str::from_utf8(&b[a..z]).ok()?.parse().ok() };
    let mo = num(5, 7)?;
    let d = num(8, 10)?;
    let h = num(11, 13)?;
    let mi = num(14, 16)?;
    let s = num(17, 19)?;
    // YYYY:MM:DD HH:MM:SS —— 日期用冒号，日期与时刻之间是空格，时刻用冒号。
    if b.get(4) != Some(&b':')
        || b.get(7) != Some(&b':')
        || b.get(10) != Some(&b' ')
        || b.get(13) != Some(&b':')
        || b.get(16) != Some(&b':')
    {
        return None;
    }
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) || h > 23 || mi > 59 || s > 60 {
        return None;
    }
    Some(Moment {
        y: num(0, 4)? as i32,
        mo,
        d,
        h,
        mi,
        s,
    })
}

#[derive(Debug, Clone, Default)]
struct ExifFacts {
    moment: Option<Moment>,
    model: String,
    iso: Option<u32>,
    focal: Option<f64>,
    fnum: Option<f64>,
    expo: Option<f64>,
    gps: Option<(f64, f64)>,
}

fn exif_text(data: &exif::Exif, tag: Tag) -> Option<String> {
    let field = data.get_field(tag, In::PRIMARY)?;
    match &field.value {
        exif::Value::Ascii(bytes) => bytes
            .first()
            .and_then(|b| std::str::from_utf8(b).ok())
            .map(ToOwned::to_owned),
        _ => None,
    }
}

fn exif_num(data: &exif::Exif, tag: Tag) -> Option<f64> {
    use exif::Value;
    match &data.get_field(tag, In::PRIMARY)?.value {
        Value::Rational(v) => v.first().map(|r| {
            if r.denom == 0 {
                0.0
            } else {
                r.num as f64 / r.denom as f64
            }
        }),
        Value::Short(v) => v.first().map(|n| f64::from(*n)),
        Value::Long(v) => v.first().map(|n| f64::from(*n)),
        _ => None,
    }
}

fn gps_decimal(data: &exif::Exif, lat: Tag) -> Option<f64> {
    use exif::Value;
    let field = data.get_field(lat, In::PRIMARY)?;
    let Value::Rational(v) = &field.value else {
        return None;
    };
    if v.len() < 3 {
        return None;
    }
    let part = |r: &exif::Rational| -> Option<f64> {
        if r.denom == 0 {
            None
        } else {
            Some(r.num as f64 / r.denom as f64)
        }
    };
    Some(part(&v[0])? + part(&v[1])? / 60.0 + part(&v[2])? / 3600.0)
}

fn read_exif(path: &Path) -> ExifFacts {
    let Ok(file) = fs::File::open(path) else {
        return ExifFacts::default();
    };
    let Ok(data) = exif::Reader::new().read_from_container(&mut BufReader::new(file)) else {
        return ExifFacts::default();
    };
    let moment = [Tag::DateTimeOriginal, Tag::DateTimeDigitized, Tag::DateTime]
        .into_iter()
        .find_map(|tag| exif_text(&data, tag))
        .and_then(|s| parse_exif_moment(&s));

    let make = exif_text(&data, Tag::Make)
        .unwrap_or_default()
        .trim()
        .to_owned();
    let model = exif_text(&data, Tag::Model)
        .unwrap_or_default()
        .trim()
        .to_owned();
    let model = format!("{make} {model}").trim().to_owned();

    let iso = exif_num(&data, Tag::PhotographicSensitivity).map(|x| x as u32);
    let focal =
        exif_num(&data, Tag::FocalLengthIn35mmFilm).or_else(|| exif_num(&data, Tag::FocalLength));
    let fnum = exif_num(&data, Tag::FNumber);
    let expo = exif_num(&data, Tag::ExposureTime);
    let gps = (|| {
        let lat = gps_decimal(&data, Tag::GPSLatitude)?;
        let lon = gps_decimal(&data, Tag::GPSLongitude)?;
        let south = exif_text(&data, Tag::GPSLatitudeRef)
            .is_some_and(|r| r.trim().to_uppercase().starts_with('S'));
        let west = exif_text(&data, Tag::GPSLongitudeRef)
            .is_some_and(|r| r.trim().to_uppercase().starts_with('W'));
        Some((
            if south { -lat } else { lat },
            if west { -lon } else { lon },
        ))
    })();

    ExifFacts {
        moment,
        model,
        iso,
        focal,
        fnum,
        expo,
        gps,
    }
}

#[derive(Debug, Clone)]
struct Record {
    path: PathBuf,
    when: Moment,
    time_source: TimeSource,
    source_root: String,
    source_path: String,
    model: String,
    dims: Option<(u32, u32)>,
    ext: String,
    gps: Option<String>,
    iso: Option<u32>,
    focal: Option<f64>,
    fnum: Option<f64>,
    expo: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TimeSource {
    Shot,
    File,
}

impl TimeSource {
    fn label(self) -> &'static str {
        match self {
            Self::Shot => "拍摄时间",
            Self::File => "文件时间（非拍摄时间）",
        }
    }
}

fn exposure(value: Option<f64>) -> Option<String> {
    let v = value?;
    if v <= 0.0 {
        return None;
    }
    if v >= 1.0 {
        Some(format!("{}s", format_g(v)))
    } else {
        Some(format!("1/{}s", (1.0 / v).round() as i64))
    }
}

/// Python 的 `{:g}`：去掉浮点尾巴上的 .0。这里只服务于 >=1s 的曝光值。
fn format_g(v: f64) -> String {
    let s = format!("{v}");
    s.strip_suffix(".0").unwrap_or(&s).to_owned()
}

fn caption(rec: &Record, compact: bool) -> String {
    let mut parts = Vec::new();
    if compact && rec.time_source == TimeSource::Shot {
        parts.push(rec.when.clock());
    } else {
        parts.push(format!("{} {}", rec.time_source.label(), rec.when.stamp()));
    }
    if !rec.model.is_empty() {
        let model = if compact {
            rec.model
                .strip_prefix("Apple ")
                .unwrap_or(&rec.model)
                .to_owned()
        } else {
            rec.model.clone()
        };
        parts.push(model);
    }
    if let Some((w, h)) = rec.dims {
        parts.push(format!("{w}×{h}"));
    }
    match (rec.focal, rec.fnum) {
        (Some(focal), Some(fnum)) if compact => {
            parts.push(format!("{:.0}mm f/{:.1}", focal, fnum));
        }
        _ => {
            if let Some(focal) = rec.focal {
                parts.push(format!("{:.0}mm", focal));
            }
            if let Some(fnum) = rec.fnum {
                parts.push(format!("f/{:.1}", fnum));
            }
        }
    }
    if let Some(expo) = exposure(rec.expo) {
        parts.push(expo);
    }
    if let Some(iso) = rec.iso {
        parts.push(format!("ISO {iso}"));
    }
    if let Some(gps) = &rec.gps {
        parts.push(format!("GPS {gps}"));
    }
    parts.join(" · ")
}

fn sha256_file(path: &Path) -> Result<String, String> {
    let mut file =
        fs::File::open(path).map_err(|e| format!("打开 {} 失败：{e}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 1 << 20];
    loop {
        let n = file.read(&mut buf).map_err(|e| format!("读取失败：{e}"))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

fn json_quote(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".to_owned())
}

type Grouped = BTreeMap<String, Vec<Record>>;

fn collect(opts: &PhotoArticleOptions) -> Result<(Grouped, Vec<String>), String> {
    let mut groups: BTreeMap<String, Vec<Record>> = BTreeMap::new();
    let mut skipped = Vec::new();
    for src in &opts.srcs {
        let root =
            fs::canonicalize(src).map_err(|e| format!("找不到来源目录 {}：{e}", src.display()))?;
        let mut paths = Vec::new();
        walk(&root, &mut paths)?;
        paths.sort();
        for path in paths {
            let Some(ext) = path
                .extension()
                .and_then(|x| x.to_str())
                .map(|x| format!(".{}", x.to_lowercase()))
            else {
                continue;
            };
            if HEIC_EXT.contains(&ext.as_str()) {
                skipped.push(format!("{}: HEIC 不支持，跳过", path.display()));
                continue;
            }
            if !IMG_EXT.contains(&ext.as_str()) {
                continue;
            }
            let is_jpeg = ext == ".jpg" || ext == ".jpeg";
            let facts = if is_jpeg {
                read_exif(&path)
            } else {
                ExifFacts::default()
            };
            let (when, time_source) = match facts.moment {
                Some(m) => (m, TimeSource::Shot),
                None => (
                    file_moment(&path)
                        .ok_or_else(|| format!("无法读取文件时间：{}", path.display()))?,
                    TimeSource::File,
                ),
            };
            let dims = image::image_dimensions(&path).ok();
            let gps = facts
                .gps
                .filter(|_| opts.gps_precision > 0)
                .map(|(lat, lon)| {
                    format!(
                        "{:.*}°{}, {:.*}°{}",
                        opts.gps_precision as usize,
                        lat.abs(),
                        if lat >= 0.0 { "N" } else { "S" },
                        opts.gps_precision as usize,
                        lon.abs(),
                        if lon >= 0.0 { "E" } else { "W" },
                    )
                });
            let key = when.group_date(opts.group, opts.night_cutoff);
            let rec = Record {
                path: path.clone(),
                when,
                time_source,
                source_root: root.display().to_string(),
                source_path: path.display().to_string(),
                model: facts.model,
                dims,
                ext,
                gps,
                iso: facts.iso,
                focal: facts.focal,
                fnum: facts.fnum,
                expo: facts.expo,
            };
            groups.entry(key).or_default().push(rec);
        }
    }
    for records in groups.values_mut() {
        records.sort_by(|a, b| a.when.cmp(&b.when));
    }
    groups.retain(|_, v| v.len() >= opts.min_photos);
    Ok((groups, skipped))
}

fn load_names(path: Option<&PathBuf>) -> Result<BTreeMap<String, Vec<String>>, String> {
    let Some(path) = path else {
        return Ok(BTreeMap::new());
    };
    let raw = fs::read_to_string(path).map_err(|e| format!("读取 {} 失败：{e}", path.display()))?;
    let value: serde_json::Value =
        serde_json::from_str(&raw).map_err(|e| format!("{} 解析失败：{e}", path.display()))?;
    let mut out = BTreeMap::new();
    if let Some(map) = value.as_object() {
        for (key, val) in map {
            let names = val
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(ToOwned::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            out.insert(key.clone(), names);
        }
    }
    Ok(out)
}

fn render_group(
    key: &str,
    records: &[Record],
    opts: &PhotoArticleOptions,
    titles: &BTreeMap<String, Vec<String>>,
    pnotes: &BTreeMap<String, Vec<String>>,
) -> Result<PathBuf, String> {
    let safe = if key.is_empty() {
        "unknown".to_owned()
    } else {
        key.replace('-', "")
    };
    let dest = opts.out.join(safe);
    if opts.dry_run {
        println!(
            "  [dry-run] {}/index.md  ({} 张)",
            dest.display(),
            records.len()
        );
        return Ok(dest);
    }
    let assets = dest.join("assets");
    fs::create_dir_all(&assets).map_err(|e| format!("创建 {} 失败：{e}", assets.display()))?;

    let roots: BTreeSet<String> = records.iter().map(|r| r.source_root.clone()).collect();
    let day = key
        .split('-')
        .next_back()
        .and_then(|s| s.parse::<u32>().ok())
        .map(|d| d.to_string())
        .unwrap_or_else(|| "未知".to_owned());
    let title_text = opts
        .title
        .as_ref()
        .map(|t| t.trim())
        .filter(|t| !t.is_empty())
        .unwrap_or(&day);
    let mut lines = vec![
        "---".to_owned(),
        format!("title: \"{}\"", title_text.replace('"', "\\\"")),
        format!("date: {}", local_today()),
        "theme: mist".to_owned(),
    ];
    if roots.len() == 1 {
        lines.push(format!(
            "source_dir: {}",
            json_quote(roots.iter().next().unwrap())
        ));
    } else if !roots.is_empty() {
        let list = serde_json::to_string(&roots.iter().collect::<Vec<_>>()).unwrap_or_default();
        lines.push(format!("source_dirs: {list}"));
    }
    lines.extend([
        "source_manifest: index.sources.json".to_owned(),
        "---".to_owned(),
        String::new(),
    ]);
    if let Some(note) = opts
        .note
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        lines.push(format!("*{note}*"));
        lines.push(String::new());
    }

    let names = titles.get(key).map(Vec::as_slice).unwrap_or(&[]);
    let notes = pnotes.get(key).map(Vec::as_slice).unwrap_or(&[]);
    let mut cur_hour: Option<u32> = None;
    for (i, rec) in records.iter().enumerate() {
        if opts.hour_headings && cur_hour != Some(rec.when.h) {
            if cur_hour.is_some() {
                lines.push("---".to_owned());
                lines.push(String::new());
            }
            lines.push(format!("### {} 时", rec.when.h));
            lines.push(String::new());
            cur_hour = Some(rec.when.h);
        }
        let name = format!("{:04}{}", i + 1, rec.ext);
        fs::copy(&rec.path, assets.join(&name))
            .map_err(|e| format!("复制 {} 失败：{e}", rec.path.display()))?;
        if let Some(label) = names.get(i).map(|s| s.trim()).filter(|s| !s.is_empty()) {
            let label = if opts.name_time {
                format!("{label} {}", rec.when.clock())
            } else {
                label.to_owned()
            };
            lines.push(format!("**{label}**"));
            lines.push(String::new());
        }
        lines.push(format!(
            "![{}](assets/{})",
            caption(rec, opts.compact_caption),
            name
        ));
        lines.push(String::new());
        if let Some(note) = notes.get(i).map(|s| s.trim()).filter(|s| !s.is_empty()) {
            lines.push(format!("*{note}*"));
            lines.push(String::new());
        }
    }
    fs::write(dest.join("index.md"), format!("{}\n", lines.join("\n")))
        .map_err(|e| format!("写 index.md 失败：{e}"))?;

    // Provenance manifest: which source file each numbered asset came from,
    // plus a SHA-256 so an archived copy can be verified byte-for-byte.
    let mut manifest = serde_json::json!({
        "group": key,
        "source_dirs": roots.iter().collect::<Vec<_>>(),
        "photo_count": records.len(),
        "photos": [],
    });
    if roots.len() == 1 {
        manifest["source_dir"] = serde_json::json!(roots.iter().next().unwrap());
    }
    let mut photos = Vec::new();
    for (i, rec) in records.iter().enumerate() {
        let name = format!("{:04}{}", i + 1, rec.ext);
        let asset = assets.join(&name);
        let source_file = Path::new(&rec.source_path)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_owned();
        photos.push(serde_json::json!({
            "asset": format!("assets/{name}"),
            "source_path": rec.source_path,
            "source_dir": rec.source_root,
            "source_file": source_file,
            "sha256": sha256_file(&asset)?,
            "capture_time": rec.when.iso_seconds(),
            "time_source": rec.time_source.label(),
        }));
    }
    manifest["photos"] = serde_json::json!(photos);
    fs::write(
        dest.join("index.sources.json"),
        format!(
            "{}\n",
            serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?
        ),
    )
    .map_err(|e| format!("写 index.sources.json 失败：{e}"))?;
    Ok(dest)
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    for entry in fs::read_dir(dir).map_err(|e| format!("读取 {} 失败：{e}", dir.display()))? {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.is_dir() {
            walk(&path, out)?;
        } else if path.is_file() {
            out.push(path);
        }
    }
    Ok(())
}

/// 返回 {group_key: 张数}，供 CLI 汇总输出。
pub fn build(opts: &PhotoArticleOptions) -> Result<BTreeMap<String, usize>, String> {
    let (groups, skipped) = collect(opts)?;
    if groups.is_empty() {
        return Err("没有可成的组（检查 --src 路径、--min-photos 设置）".to_owned());
    }
    if !skipped.is_empty() {
        eprintln!("跳过 {} 个：", skipped.len());
        for s in skipped.iter().take(10) {
            eprintln!("  - {s}");
        }
    }
    let titles = load_names(opts.titles_file.as_ref())?;
    let pnotes = load_names(opts.photo_notes_file.as_ref())?;
    fs::create_dir_all(&opts.out).map_err(|e| format!("创建 {} 失败：{e}", opts.out.display()))?;
    let mut summary = BTreeMap::new();
    for (key, records) in &groups {
        render_group(key, records, opts, &titles, &pnotes)?;
        summary.insert(key.clone(), records.len());
    }
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_moment_is_valid_on_every_platform() {
        // Regression guard for the POSIX/Windows split: localtime_r and
        // localtime_s must both yield a well-formed Moment for the same epoch.
        // Not tied to a specific timezone — only field ranges are asserted,
        // so the test passes on any runner's local TZ.
        let m = local_moment(0).expect("epoch 0 must convert on every platform");
        // UTC+/-X can place epoch 0 in 1969 or 1970; accept either.
        assert!(m.y == 1969 || m.y == 1970);
        assert!((1..=12).contains(&m.mo));
        assert!((1..=31).contains(&m.d));
        assert!(m.h < 24 && m.mi < 60 && m.s < 60);
        // Overflow/invalid time returns None rather than a bogus Moment.
        assert!(local_moment(i64::MAX).is_none());
    }

    #[test]
    fn exif_moment_parses_only_the_exact_format() {
        let m = parse_exif_moment("2025:09:06 21:01:02").unwrap();
        assert_eq!((m.y, m.mo, m.d, m.h, m.mi, m.s), (2025, 9, 6, 21, 1, 2));
        assert_eq!(m.stamp(), "2025-09-06 21:01:02");
        assert_eq!(m.iso_seconds(), "2025-09-06T21:01:02");
        assert!(parse_exif_moment("2025-09-06 21:01:02").is_none());
        assert!(parse_exif_moment("2025:13:06 21:01:02").is_none());
    }

    #[test]
    fn night_folds_predawn_into_prior_day_across_month_boundary() {
        let m = Moment {
            y: 2025,
            mo: 9,
            d: 1,
            h: 3,
            mi: 0,
            s: 0,
        };
        assert_eq!(m.group_date(GroupMode::Day, 6), "2025-09-01");
        assert_eq!(m.group_date(GroupMode::Night, 6), "2025-08-31");
        let m2 = Moment {
            y: 2025,
            mo: 1,
            d: 1,
            h: 2,
            mi: 0,
            s: 0,
        };
        assert_eq!(m2.group_date(GroupMode::Night, 6), "2024-12-31");
        let after = Moment {
            y: 2025,
            mo: 9,
            d: 1,
            h: 7,
            mi: 0,
            s: 0,
        };
        assert_eq!(after.group_date(GroupMode::Night, 6), "2025-09-01");
    }

    #[test]
    fn days_from_civil_roundtrips_through_civil_from_days() {
        for (y, m, d) in [(1970, 1, 1), (2024, 2, 29), (2025, 12, 31), (2000, 3, 1)] {
            let days = days_from_civil(y, m, d);
            assert_eq!(civil_from_days(days), format!("{y:04}-{m:02}-{d:02}"));
        }
    }

    #[test]
    fn exposure_formats_shutter_like_python() {
        assert_eq!(exposure(Some(0.2)).as_deref(), Some("1/5s"));
        assert_eq!(exposure(Some(2.0)).as_deref(), Some("2s"));
        assert_eq!(exposure(Some(0.0)), None);
        assert_eq!(exposure(None), None);
    }

    fn rec(ts: TimeSource, compactable: bool) -> Record {
        Record {
            path: PathBuf::from("a.jpg"),
            when: Moment {
                y: 2025,
                mo: 8,
                d: 7,
                h: 15,
                mi: 19,
                s: 31,
            },
            time_source: ts,
            source_root: "/src".to_owned(),
            source_path: "/src/a.jpg".to_owned(),
            model: if compactable {
                "Apple iPhone 14".to_owned()
            } else {
                "iPhone".to_owned()
            },
            dims: Some((4032, 3024)),
            ext: ".jpg".to_owned(),
            gps: Some("34.0250°N, 108.5686°E".to_owned()),
            iso: Some(400),
            focal: Some(26.0),
            fnum: Some(1.5),
            expo: Some(0.2),
        }
    }

    #[test]
    fn caption_is_facts_only_and_compact_drops_redundancy_for_exif() {
        let full = caption(&rec(TimeSource::Shot, false), false);
        assert!(full.starts_with("拍摄时间 2025-08-07 15:19:31"));
        assert!(full.contains("4032×3024"));
        assert!(full.contains("26mm"));
        assert!(full.contains("f/1.5"));
        assert!(full.contains("1/5s"));
        assert!(full.contains("ISO 400"));
        assert!(full.contains("GPS 34.0250°N"));
        let compact = caption(&rec(TimeSource::Shot, true), true);
        assert!(compact.starts_with("15:19:31"));
        assert!(compact.contains("iPhone 14")); // Apple 前缀被去掉
        assert!(!compact.contains("2025-08-07"));
        // 文件时间即使在 compact 模式也保留显式标签，防止伪装成拍摄时间。
        let file = caption(&rec(TimeSource::File, true), true);
        assert!(file.starts_with("文件时间（非拍摄时间） 2025-08-07 15:19:31"));
    }

    #[test]
    fn sha256_file_matches_known_digest() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("x.bin");
        fs::write(&p, b"abc").unwrap();
        // SHA-256("abc") 的标准值
        assert_eq!(
            sha256_file(&p).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn end_to_end_builds_grouped_article_with_provenance() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("photos");
        fs::create_dir_all(&src).unwrap();
        // 构造两张纯色 jpg（无 EXIF，走文件时间兜底）。
        for (i, color) in [(1u8, image::Rgb([255, 0, 0])), (2, image::Rgb([0, 0, 255]))] {
            let img = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(20, 10, color));
            img.write_to(
                &mut fs::File::create(src.join(format!("{i:04}.jpg"))).unwrap(),
                image::ImageFormat::Jpeg,
            )
            .unwrap();
        }
        let out = dir.path().join("out");
        let summary = build(&PhotoArticleOptions {
            srcs: vec![src.clone()],
            out: out.clone(),
            group: GroupMode::Day,
            night_cutoff: 6,
            gps_precision: 2,
            min_photos: 1,
            titles_file: None,
            photo_notes_file: None,
            note: None,
            title: Some("测试组".to_owned()),
            name_time: false,
            hour_headings: true,
            compact_caption: false,
            dry_run: false,
        })
        .unwrap();
        assert_eq!(summary.values().sum::<usize>(), 2);
        let group_dir = fs::read_dir(&out).unwrap().next().unwrap().unwrap().path();
        let md = fs::read_to_string(group_dir.join("index.md")).unwrap();
        assert!(md.contains("title: \"测试组\""));
        assert!(md.contains("文件时间（非拍摄时间）"));
        assert!(md.contains("20×10"));
        assert!(md.contains("![") && md.contains("](assets/0001.jpg)"));
        let manifest: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(group_dir.join("index.sources.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(manifest["photo_count"], 2);
        assert_eq!(manifest["photos"][0]["sha256"].as_str().unwrap().len(), 64);
        assert_eq!(manifest["photos"][0]["source_file"], "0001.jpg");
        assert_eq!(
            manifest["photos"][0]["time_source"],
            "文件时间（非拍摄时间）"
        );
    }
}
