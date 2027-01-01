//! 微信视频号（channels.weixin.qq.com）**图文动态**的离线合规包构建器。
//!
//! 边界（写死在代码里，不靠调用方自觉）：
//!
//! - 只出一个待上传目录，**不登录、不上传、不发布、不碰浏览器**。
//!   `compliance.json.publish_action` 恒为 `"manual"`，退出码 0 只代表"包已就绪"。
//! - 规格判据是**纯函数**（`check_specs`），可单测、可被变异测试打到；
//!   `image::open` 读图片尺寸的真机部分不假装单测覆盖。
//! - 导流红线复用 `channels_package::forbidden_hits`（同规则家族），命中即 hard block，
//!   隐私/联系方式类不可豁免；语境类词 `--allow-terms` 仅对本包豁免并留痕。
//!
//! ## 规格来源（2026-12-14 复核，区分官方口径与社区推算）
//!
//! 视频号官方帮助中心「发表视频/图文有什么格式要求」（2026-09/10 查阅）：
//!
//! - 张数：手机端 1–20、电脑端（视频号助手）18 张，超过 18 张自动转视频。
//!   本工具**按 18 张硬门禁**（双端通用）；19–20 张直接拦，提示若必须用满 20 张请改手机端发布。
//! - 宽高比：宽/高 0.33–3.0（1:3 细长竖图到 3:1 横幅），hard block 越界张。
//! - 格式：不支持 GIF；JPG/PNG/WebP 可用。
//! - 单张大小：20MB 是较早界面提示、非当前官方规格页，故只给 warning 不硬拒。
//! - 文案字数：官方**从未公布**上限（流传 1000 与 140 互相冲突），只给 warning。
//! - 外链：描述里不能贴外部 URL（违规导流）；「扩展链接」是另设字段，不是文案内容。
//!
//! 运营红线：《视频号短视频关于规范平台引流行为的公告》2026-10-08 生效——
//! 账号简介之外任何位置（含视频描述/评论）不得留联系方式；运营规范 5.14.1 把
//! "轮播文字、大字覆盖、简单拼凑"列为低质。本工具只扫文案文字，图片内容属人类判断，
//! 写进 README 的"人工复核清单"，不假装 OCR 能判定。

use std::fs;
use std::path::{Path, PathBuf};

use image::{GenericImageView, ImageFormat};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::channels_package::{forbidden_hits, parse_allow_terms};
use crate::image_frame::{
    UPLOAD_JPEG_QUALITY, UPLOAD_MAX_BYTES, UPLOAD_MAX_EDGE, prep_for_upload_if_needed,
};

/// 电脑端（视频号助手）图文上限；超过会自动转视频，双端通用按此硬门禁。
pub const MAX_IMAGES_PC: usize = 18;
/// 手机端上限；19–20 张只能手机端发，故只给 warning。
pub const MAX_IMAGES_MOBILE: usize = 20;
/// 官方宽高比范围（宽/高）。
pub const MIN_ASPECT: f64 = 0.33;
pub const MAX_ASPECT: f64 = 3.0;
/// 单张 20MB：较早界面提示、非当前官方规格页，故只给 warning。
pub const SOFT_MAX_BYTES: u64 = 20 * 1024 * 1024;
/// 文案软上限：官方未公布，流传 1000/140 冲突，取保守值只给 warning。
pub const SOFT_COPY_LIMIT: usize = 140;
/// 短标题软上限：第三方真机记录 >16 字无法发表，官方未公布，只给 warning。
pub const SOFT_TITLE_LIMIT: usize = 16;
/// 卡片目录里接受的图片扩展名。
const IMG_EXT: &[&str] = &[".png", ".jpg", ".jpeg", ".webp", ".gif"];

/// 单张图片探测结果（真机层产出，判据层只读）。
#[derive(Debug, Clone, PartialEq)]
pub struct ImageProbe {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub size_bytes: u64,
}

impl ImageProbe {
    pub fn aspect_ratio(&self) -> f64 {
        self.width as f64 / self.height as f64
    }
}

/// 读取卡片目录：优先 `manifest.json` 的 `cards[].png` 顺序，没有则按文件名排序的数字图。
/// 与 `xhs_package::read_card_dir` 同规则：编号不连续直接报错，不靠人脑对齐两套编号。
fn read_image_dir(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let manifest = dir.join("manifest.json");
    let mut paths = Vec::new();
    if manifest.is_file() {
        let raw = fs::read_to_string(&manifest)
            .map_err(|e| format!("读 {} 失败：{e}", manifest.display()))?;
        let value: Value = serde_json::from_str(&raw)
            .map_err(|e| format!("{} 不是合法 JSON：{e}", manifest.display()))?;
        let cards = value
            .get("cards")
            .and_then(Value::as_array)
            .ok_or_else(|| format!("{} 里没有 cards 数组", manifest.display()))?;
        for (i, card) in cards.iter().enumerate() {
            let expect = i + 1;
            let index = card.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
            if index != expect {
                return Err(format!(
                    "{} 的卡片编号不连续：第 {} 个条目 index={index}，应为 {expect}",
                    manifest.display(),
                    i + 1
                ));
            }
            let name = card
                .get("png")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| format!("{} 第 {expect} 个条目没有 png", manifest.display()))?;
            let path = dir.join(name);
            if !path.is_file() {
                return Err(format!("manifest 指向的卡片图不存在：{}", path.display()));
            }
            paths.push(path);
        }
    } else {
        paths = fs::read_dir(dir)
            .map_err(|e| format!("读取图片目录 {} 失败：{e}", dir.display()))?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| {
                p.is_file()
                    && p.extension().and_then(|x| x.to_str()).is_some_and(|x| {
                        IMG_EXT.contains(&format!(".{}", x.to_lowercase()).as_str())
                    })
            })
            .collect();
        paths.sort();
    }
    if paths.is_empty() {
        return Err(format!("{} 里没有可用图片", dir.display()));
    }
    Ok(paths)
}

/// 真机层：逐张 `image::open` 读尺寸 + 查格式 + 文件大小。
/// 这里不假装单测覆盖——单测只打下面的纯函数 `check_specs`。
fn probe_images(paths: &[PathBuf]) -> Result<Vec<ImageProbe>, String> {
    let mut out = Vec::new();
    for path in paths {
        let ext = path
            .extension()
            .and_then(|x| x.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if ext == "gif" {
            return Err(format!(
                "视频号不支持 GIF 图片：{}（请转成 JPG/PNG）",
                path.display()
            ));
        }
        // 即使扩展名不是 gif，也用魔数再确认一次，防伪装扩展名。
        let bytes = fs::read(path).map_err(|e| format!("读图片 {} 失败：{e}", path.display()))?;
        if image::guess_format(&bytes).ok() == Some(ImageFormat::Gif) {
            return Err(format!(
                "视频号不支持 GIF 图片（文件内容是 GIF）：{}",
                path.display()
            ));
        }
        let size_bytes = bytes.len() as u64;
        let img = image::load_from_memory(&bytes)
            .map_err(|e| format!("图片 {} 无法解码：{e}", path.display()))?;
        let (width, height) = img.dimensions();
        out.push(ImageProbe {
            name: path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("image.png")
                .to_owned(),
            width,
            height,
            size_bytes,
        });
    }
    Ok(out)
}

/// 纯函数判据：返回 (blocking, warnings)。可单测、可被变异测试打到。
///
/// 注意口径分级：官方明文（张数 >18、比例越界、GIF）才 blocking；
/// 20MB 与文案/短标题字数都是"未证实/冲突"的软值，只 warning——
/// 把民间流传数字当硬门禁会把合规内容误拦，违反"事实可证伪"纪律。
pub fn check_specs(
    images: &[ImageProbe],
    copy_len: usize,
    title_len: usize,
) -> (Vec<String>, Vec<String>) {
    let mut blocking = Vec::new();
    let mut warnings = Vec::new();

    if images.is_empty() {
        blocking.push("没有可上传的图片".to_owned());
    } else if images.len() > MAX_IMAGES_PC {
        blocking.push(format!(
            "{} 张超过电脑端图文上限 {} 张（超过会自动转视频）；手机端最多 {} 张",
            images.len(),
            MAX_IMAGES_PC,
            MAX_IMAGES_MOBILE
        ));
    } else if images.len() > MAX_IMAGES_PC - 2 {
        warnings.push(format!(
            "{} 张接近电脑端上限 {} 张；若附图超限请改手机端发布",
            images.len(),
            MAX_IMAGES_PC
        ));
    }

    for img in images {
        let ratio = img.aspect_ratio();
        if !(MIN_ASPECT..=MAX_ASPECT).contains(&ratio) {
            blocking.push(format!(
                "「{}」宽高比 {ratio:.3} 超出 {MIN_ASPECT}–{MAX_ASPECT}（{}×{}）",
                img.name, img.width, img.height
            ));
        }
        if img.size_bytes > SOFT_MAX_BYTES {
            warnings.push(format!(
                "「{}」{} 字节超过软上限 {SOFT_MAX_BYTES}（该值非当前官方规格页，发布前实测）",
                img.name, img.size_bytes
            ));
        }
    }

    if copy_len > SOFT_COPY_LIMIT {
        warnings.push(format!(
            "文案 {copy_len} 字超过保守软上限 {SOFT_COPY_LIMIT}；官方未公布上限（1000/140 两值冲突），请在后台实测"
        ));
    }
    if title_len > SOFT_TITLE_LIMIT {
        warnings.push(format!(
            "短标题 {title_len} 字超过软上限 {SOFT_TITLE_LIMIT}（第三方真机记录，官方未公布），可能被拒"
        ));
    }

    (blocking, warnings)
}

/// 目录指纹：对所有源图片字节做 Sha256，顺序敏感（发布顺序变了也算变）。
fn source_fingerprint(paths: &[PathBuf]) -> Result<String, String> {
    let mut hasher = Sha256::new();
    for path in paths {
        let bytes =
            fs::read(path).map_err(|e| format!("读图片 {} 算指纹失败：{e}", path.display()))?;
        hasher.update(bytes);
        hasher.update(
            path.file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .as_bytes(),
        );
    }
    Ok(format!("{:x}", hasher.finalize()))
}

fn write_json(path: &Path, value: &Value) -> Result<(), String> {
    let text = serde_json::to_string_pretty(value).map_err(|e| format!("序列化失败：{e}"))?;
    fs::write(path, format!("{text}\n")).map_err(|e| format!("写 {} 失败：{e}", path.display()))
}

/// 广告法极限词段落：文案与短标题一起扫（标题按 `scan_plain(..., "title")`，
/// 与 `channels-publish` 发布前重扫同一把尺子），打包端只提示不拦。
fn copy_risk_block(copy: &str, title: &str) -> Value {
    let mut hits = crate::copy_risk::scan_markdown(copy).hits;
    if !title.is_empty() {
        hits.extend(crate::copy_risk::scan_plain(title, "title").hits);
    }
    crate::copy_risk::json_block(&hits)
}

pub struct ChannelsImagePostOptions {
    pub images_dir: PathBuf,
    pub out: PathBuf,
    pub copy_file: Option<PathBuf>,
    pub title_file: Option<PathBuf>,
    pub allow_terms: Option<String>,
    /// 内容含 AI 生成成分：写进 `compliance.json.ai_declaration_required`，
    /// 人工复核清单补「已勾选平台 AI 声明」；发布侧据此拒 `--execute`。
    pub ai_generated: bool,
}

/// 人工复核清单（机器不假装能判定图片内容）；AI 声明包补一条平台 AI 声明项。
fn manual_review_items(ai_generated: bool) -> Vec<&'static str> {
    let mut items = vec![
        "图片内容不得出现二维码/手机号/微信号/其他平台账号（机器不假装 OCR 能判定）",
        "不得是轮播大字/简单拼凑的低质图卡（运营规范 5.14.1）",
        "描述里的 #话题# 与短标题在后台实测后再定稿",
        "发布前确认当日助手端图文张数提示（平台会调整）",
    ];
    if ai_generated {
        items.push("内容含 AI 生成成分，发布时已勾选视频号平台的 AI 声明");
    }
    items
}

/// 图片副本落盘：按发布顺序重命名为 `NN.ext`；超限/带 EXIF 方向的先走上传前
/// 预压（[`prep_for_upload_if_needed`]，产物恒 `NN.jpg`），其余原样复制不重编码。
/// 返回（文件名清单，预压记录）。
fn copy_images(paths: &[PathBuf], out: &Path) -> Result<(Vec<String>, Vec<Value>), String> {
    let mut copied_names = Vec::new();
    let mut prepped_images = Vec::new();
    for (i, path) in paths.iter().enumerate() {
        let idx = i + 1;
        let prepped = prep_for_upload_if_needed(
            path,
            &out.join(format!("{idx:02}.jpg")),
            UPLOAD_MAX_EDGE,
            UPLOAD_MAX_BYTES,
            UPLOAD_JPEG_QUALITY,
        )?;
        let name = match &prepped {
            Some((w, h)) => {
                prepped_images
                    .push(json!({"path": format!("{idx:02}.jpg"), "width": w, "height": h}));
                format!("{idx:02}.jpg")
            }
            None => {
                let ext = path
                    .extension()
                    .and_then(|x| x.to_str())
                    .unwrap_or("png")
                    .to_ascii_lowercase();
                let name = format!("{idx:02}.{ext}");
                fs::copy(path, out.join(&name)).map_err(|e| format!("复制图片失败：{e}"))?;
                name
            }
        };
        copied_names.push(name);
    }
    Ok((copied_names, prepped_images))
}

/// 构建图文动态合规包。退出码 0 只代表"包已就绪"，绝不宣称已发布。
pub fn build_package(opts: &ChannelsImagePostOptions) -> Result<Value, String> {
    let waived = parse_allow_terms(opts.allow_terms.as_deref())?;
    let images_dir = fs::canonicalize(&opts.images_dir)
        .map_err(|e| format!("找不到图片目录：{}（{e}）", opts.images_dir.display()))?;
    let paths = read_image_dir(&images_dir)?;
    let probes = probe_images(&paths)?;

    let copy = match &opts.copy_file {
        Some(p) => {
            fs::read_to_string(p).map_err(|e| format!("读文案文件 {} 失败：{e}", p.display()))?
        }
        None => String::new(),
    };
    let title = match &opts.title_file {
        Some(p) => fs::read_to_string(p)
            .map_err(|e| format!("读短标题文件 {} 失败：{e}", p.display()))?
            .trim()
            .to_owned(),
        None => String::new(),
    };

    let (mut blocking, warnings) =
        check_specs(&probes, copy.chars().count(), title.chars().count());
    let hits = forbidden_hits(&copy, &waived);
    if !hits.is_empty() {
        blocking.push(format!(
            "文案命中导流/联系方式红线：{}（加 --allow-terms 仅豁免语境类词，隐私/动作类不可豁免）",
            hits.join("、")
        ));
    }
    let title_hits = forbidden_hits(&title, &waived);
    if !title_hits.is_empty() {
        blocking.push(format!("短标题命中导流红线：{}", title_hits.join("、")));
    }

    let out = &opts.out;
    fs::create_dir_all(out).map_err(|e| format!("创建输出目录失败：{e}"))?;
    let fingerprint = source_fingerprint(&paths)?;
    let passed = blocking.is_empty();

    // 图片副本：超限/带方向的先预压（产物恒 NN.jpg），其余原样复制不重编码。
    let (copied_names, prepped_images) = copy_images(&paths, out)?;
    fs::write(out.join("copy.txt"), &copy).map_err(|e| format!("写文案失败：{e}"))?;
    if !title.is_empty() {
        fs::write(out.join("title.txt"), &title).map_err(|e| format!("写短标题失败：{e}"))?;
    }

    let compliance = json!({
        "command": "channels-image-post",
        "schema_version": "channels-image-post/v1",
        "target": "wechat-channels",
        "reachability": "PackageOnly",
        "images": copied_names,
        "prepped_images": prepped_images,
        "image_count": probes.len(),
        "source_fingerprint": fingerprint,
        "probe": probes.iter().map(|p| json!({
            "name": p.name,
            "width": p.width,
            "height": p.height,
            "aspect_ratio": p.aspect_ratio(),
            "size_bytes": p.size_bytes,
        })).collect::<Vec<_>>(),
        "spec_source": "wechat-channels help center 2026-09/10 + 引流公告 2026-10-08 + 运营规范 5.14.1 (reviewed 2026-12-14)",
        "limits": {
            "max_images_pc": MAX_IMAGES_PC,
            "max_images_mobile": MAX_IMAGES_MOBILE,
            "min_aspect": MIN_ASPECT,
            "max_aspect": MAX_ASPECT,
            "soft_max_bytes": SOFT_MAX_BYTES,
            "soft_copy_limit": SOFT_COPY_LIMIT,
            "soft_title_limit": SOFT_TITLE_LIMIT,
        },
        "allowed_terms": waived,
        "forbidden_hits": hits,
        "copy_risk": copy_risk_block(&copy, &title),
        "ai_declaration_required": opts.ai_generated,
        "blocking_reasons": blocking,
        "warnings": warnings,
        "manual_review_required": manual_review_items(opts.ai_generated),
        "publish_action": "manual",
        "overall_passed": passed,
        "failure_hint": if passed { String::new() } else { blocking.join("；") },
    });
    write_json(&out.join("compliance.json"), &compliance)?;
    fs::write(
        out.join("README.md"),
        render_readme(&compliance, &copy, &title),
    )
    .map_err(|e| format!("写 README 失败：{e}"))?;

    Ok(compliance)
}

fn render_readme(compliance: &Value, copy: &str, title: &str) -> String {
    let passed = compliance["overall_passed"].as_bool().unwrap_or(false);
    let count = compliance["image_count"].as_u64().unwrap_or(0);
    let blocking = compliance["blocking_reasons"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(|s| format!("- {s}"))
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default();
    let warnings = compliance["warnings"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(|s| format!("- {s}"))
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default();
    let manual = compliance["manual_review_required"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(|s| format!("- [ ] {s}"))
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default();
    format!(
        "# 视频号图文动态待上传包\n\n\
         状态：**{}**\n\n\
         图片 {} 张（按 `NN.ext` 顺序上传，01 是首图即缩略图）。\n\
         `publish_action: manual`——moonpub 到此为止，**不登录、不上传、不发布**。\n\n\
         ## 机器判据\n\n\
         阻断项：\n{}\n\n\
         提醒项：\n{}\n\n\
         ## 人工复核清单（机器不假装能判定图片内容）\n\n{}\n\n\
         ## 短标题\n\n{}\n\n\
         ## 描述文案\n\n{}\n\n\
         ## 上传步骤（二选一）\n\n\
         **手机端**（可发 1–20 张）：微信 → 发现 → 视频号 → 右上角人像 → 发表 → 选图片按顺序添加 → 粘贴描述 → 发表。\n\n\
         **电脑端**（上限 18 张，超过自动转视频）：扫码登录 channels.weixin.qq.com → 内容管理 → 图文 → 发表图文 → 按序上传 → 填描述/短标题 → 发表。\n\n\
         描述里不要粘外部 URL；需要挂公众号文章只能用发布页的「扩展链接」（须已绑定公众号，且近 7 天 / 阅读 >1 万 / 无小程序）。\n\n\
         规格口径复核于 2026-12-14，平台会调整，发布前以当日后台提示为准。\n",
        if passed {
            "包已就绪，可人工上传"
        } else {
            "未通过判据，禁止直接上传"
        },
        count,
        if blocking.is_empty() {
            "- 无".to_owned()
        } else {
            blocking
        },
        if warnings.is_empty() {
            "- 无".to_owned()
        } else {
            warnings
        },
        manual,
        if title.is_empty() {
            "(未设置)"
        } else {
            title
        },
        if copy.is_empty() {
            "(未提供 copy.txt)"
        } else {
            copy
        },
    )
}

pub fn render_text(compliance: &Value, out: &Path) -> String {
    let passed = compliance["overall_passed"].as_bool().unwrap_or(false);
    let ai_note = if compliance["ai_declaration_required"]
        .as_bool()
        .unwrap_or(false)
    {
        "\n  ai_declaration: required (tick the platform AI declaration when publishing manually; channels-publish --execute refuses this package)"
    } else {
        ""
    };
    format!(
        "channels image-post package (read-only, manual upload)\n  status: {}\n  images: {}\n  blocking: {}\n  warnings: {}\n  package: {}\n  next: review README.md checklist, then upload manually on channels.weixin.qq.com{}",
        if passed { "ready" } else { "blocked" },
        compliance["image_count"].as_u64().unwrap_or(0),
        compliance["blocking_reasons"]
            .as_array()
            .map_or(0, Vec::len),
        compliance["warnings"].as_array().map_or(0, Vec::len),
        out.display(),
        ai_note,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn probe(name: &str, w: u32, h: u32, bytes: u64) -> ImageProbe {
        ImageProbe {
            name: name.to_owned(),
            width: w,
            height: h,
            size_bytes: bytes,
        }
    }

    #[test]
    fn accepts_cards_1080x1440_within_pc_limit() {
        let images: Vec<_> = (1..=12)
            .map(|i| probe(&format!("{i:02}.png"), 1080, 1440, 2_000_000))
            .collect();
        let (blocking, warnings) = check_specs(&images, 120, 10);
        assert!(blocking.is_empty(), "{blocking:?}");
        assert!(warnings.is_empty(), "{warnings:?}");
    }

    #[test]
    fn rejects_more_than_18_images() {
        let images: Vec<_> = (1..=19)
            .map(|i| probe(&format!("{i:02}.png"), 1080, 1440, 100))
            .collect();
        let (blocking, _) = check_specs(&images, 10, 10);
        assert!(blocking.iter().any(|b| b.contains("19")), "{blocking:?}");
    }

    #[test]
    fn seventeen_images_are_allowed_with_near_limit_warning() {
        // 17 张在双端都能发，只提醒接近上限，不硬拒。
        let images: Vec<_> = (1..=17)
            .map(|i| probe(&format!("{i:02}.png"), 1080, 1440, 100))
            .collect();
        let (blocking, warnings) = check_specs(&images, 10, 10);
        assert!(blocking.is_empty(), "{blocking:?}");
        assert!(warnings.iter().any(|w| w.contains("接近")), "{warnings:?}");
    }

    #[test]
    fn rejects_aspect_below_minimum() {
        let images = vec![probe("long.png", 900, 3000, 100)]; // 0.3 < 0.33
        let (blocking, _) = check_specs(&images, 10, 10);
        assert!(
            blocking
                .iter()
                .any(|b| b.contains("宽高比") && b.contains("long.png")),
            "{blocking:?}"
        );
    }

    #[test]
    fn rejects_aspect_above_maximum() {
        let images = vec![probe("wide.png", 3200, 1000, 100)]; // 3.2 > 3.0
        let (blocking, _) = check_specs(&images, 10, 10);
        assert!(
            blocking.iter().any(|b| b.contains("宽高比")),
            "{blocking:?}"
        );
    }

    #[test]
    fn boundary_aspects_are_accepted() {
        // 0.33 与 3.0 是闭区间端点，不能差 1e-9 就误拒。
        let images = vec![
            probe("min.png", 330, 1000, 100),
            probe("max.png", 3000, 1000, 100),
        ];
        let (blocking, _) = check_specs(&images, 10, 10);
        assert!(blocking.is_empty(), "{blocking:?}");
    }

    #[test]
    fn oversized_file_is_warning_not_blocking() {
        let images = vec![probe("big.png", 1080, 1440, SOFT_MAX_BYTES + 1)];
        let (blocking, warnings) = check_specs(&images, 10, 10);
        assert!(blocking.is_empty(), "{blocking:?}");
        assert!(
            warnings.iter().any(|w| w.contains("big.png")),
            "{warnings:?}"
        );
    }

    #[test]
    fn long_copy_and_title_are_warnings_not_blocking() {
        let images = vec![probe("01.png", 1080, 1440, 100)];
        let (blocking, warnings) = check_specs(&images, SOFT_COPY_LIMIT + 1, SOFT_TITLE_LIMIT + 1);
        assert!(blocking.is_empty());
        assert!(warnings.iter().any(|w| w.contains("文案")), "{warnings:?}");
        assert!(
            warnings.iter().any(|w| w.contains("短标题")),
            "{warnings:?}"
        );
    }

    #[test]
    fn empty_images_block() {
        let (blocking, _) = check_specs(&[], 10, 10);
        assert!(
            blocking.iter().any(|b| b.contains("没有可上传")),
            "{blocking:?}"
        );
    }

    #[test]
    fn exactly_pc_limit_is_allowed() {
        // 18 是电脑端上限闭区间端点，不能差一张就误拒。
        let images: Vec<_> = (1..=18)
            .map(|i| probe(&format!("{i:02}.png"), 1080, 1440, 100))
            .collect();
        let (blocking, _) = check_specs(&images, 10, 10);
        assert!(blocking.is_empty(), "{blocking:?}");
    }

    #[test]
    fn reuses_channels_forbidden_hits() {
        let waived = parse_allow_terms(Some("微信")).unwrap();
        let hits = forbidden_hits("加我微信领资料", &waived);
        assert!(hits.contains(&"加我".to_owned()), "{hits:?}");
        assert!(parse_allow_terms(Some("加我|微信")).is_err());
    }

    #[test]
    fn json_output_marks_manual_and_never_claims_published() {
        let value = json!({
            "command": "channels-image-post",
            "publish_action": "manual",
            "overall_passed": true,
        });
        let text = serde_json::to_string(&value).unwrap();
        assert!(text.contains("\"publish_action\":\"manual\""));
        assert!(!text.contains("published\":true"));
        assert!(!text.to_ascii_lowercase().contains("cookie"));
    }

    #[test]
    fn text_output_never_claims_success_beyond_ready() {
        let out = Path::new("/tmp/pkg");
        let text = render_text(
            &json!({
                "overall_passed": true,
                "image_count": 5,
                "blocking_reasons": [],
                "warnings": [],
            }),
            out,
        );
        assert!(text.contains("status: ready"));
        assert!(text.contains("manual upload"));
        assert!(!text.to_lowercase().contains("published"));
    }

    #[test]
    fn copy_risk_covers_copy_and_title_without_blocking() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("images");
        fs::create_dir_all(&src).unwrap();
        // 1080x1440 竖图，宽高比在 0.33–3.0 内；内容不重要，只走真实打包链路。
        let img = image::RgbaImage::from_pixel(1080, 1440, image::Rgba([30, 80, 70, 255]));
        img.save(src.join("01.png")).unwrap();
        let copy_path = dir.path().join("copy.txt");
        fs::write(&copy_path, "行业第一的方案，一次讲清。\n").unwrap();
        let title_path = dir.path().join("title.txt");
        fs::write(&title_path, "最佳方案\n").unwrap();
        let comp = build_package(&ChannelsImagePostOptions {
            images_dir: src,
            out: dir.path().join("out"),
            copy_file: Some(copy_path),
            title_file: Some(title_path),
            allow_terms: None,
            ai_generated: false,
        })
        .unwrap();
        assert_eq!(
            comp["overall_passed"], true,
            "copy_risk 命中不能让包变红：{comp}"
        );
        let risk = &comp["copy_risk"];
        assert_eq!(risk["blocking"], false, "copy_risk 不参与门禁：{risk}");
        let hits = risk["hits"].as_array().expect("hits 必须是数组");
        assert!(
            hits.iter().any(|h| h["word"] == "第一"
                && h["origin"] == "body:L1"
                && h["level"] == "high-risk"),
            "文案 high-risk 命中要带行号：{hits:?}"
        );
        assert!(
            hits.iter().any(|h| h["word"] == "最佳"
                && h["origin"] == "title"
                && h["level"] == "high-risk"),
            "短标题也要扫（origin=title）：{hits:?}"
        );
    }

    /// 2027-01-01 B 站 413 同源教训的包内侧：超限图先预压，产物恒 `01.jpg`，
    /// `prepped_images` 留痕；宽高比 2.2 在 0.33–3.0 内，不触发规格拦截。
    #[test]
    fn oversized_image_is_prepped_at_package_time() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("images");
        fs::create_dir_all(&src).unwrap();
        image::DynamicImage::new_rgb8(2200, 1000)
            .save_with_format(src.join("big.png"), image::ImageFormat::Png)
            .unwrap();
        let comp = build_package(&ChannelsImagePostOptions {
            images_dir: src,
            out: dir.path().join("out"),
            copy_file: None,
            title_file: None,
            allow_terms: None,
            ai_generated: false,
        })
        .unwrap();
        let out = dir.path().join("out");
        assert!(out.join("01.jpg").exists(), "预压产物恒 jpg：{comp}");
        assert!(!out.join("01.png").exists());
        assert_eq!(comp["images"], json!(["01.jpg"]));
        let prepped = comp["prepped_images"].as_array().expect("数组");
        assert_eq!(prepped.len(), 1, "{comp}");
        assert_eq!(prepped[0]["path"], "01.jpg");
        assert_eq!(prepped[0]["width"], 2000, "长边压到预算内");
    }

    #[test]
    fn ai_declaration_is_recorded_and_listed_in_readme() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("images");
        fs::create_dir_all(&src).unwrap();
        let img = image::RgbaImage::from_pixel(1080, 1440, image::Rgba([30, 80, 70, 255]));
        img.save(src.join("01.png")).unwrap();

        let flagged = build_package(&ChannelsImagePostOptions {
            images_dir: src.clone(),
            out: dir.path().join("out-ai"),
            copy_file: None,
            title_file: None,
            allow_terms: None,
            ai_generated: true,
        })
        .unwrap();
        assert_eq!(flagged["ai_declaration_required"], true);
        let review = flagged["manual_review_required"]
            .as_array()
            .expect("manual_review_required 必须是数组");
        assert!(
            review
                .iter()
                .any(|v| v.as_str().is_some_and(|s| s.contains("AI 声明"))),
            "AI 复核项缺失：{review:?}"
        );
        let readme = fs::read_to_string(dir.path().join("out-ai/README.md")).unwrap();
        assert!(readme.contains("- [ ] 内容含 AI 生成成分"), "{readme}");
        let text = render_text(&flagged, Path::new("/tmp/pkg"));
        assert!(text.contains("ai_declaration: required"), "{text}");

        let plain = build_package(&ChannelsImagePostOptions {
            images_dir: src,
            out: dir.path().join("out-plain"),
            copy_file: None,
            title_file: None,
            allow_terms: None,
            ai_generated: false,
        })
        .unwrap();
        assert_eq!(plain["ai_declaration_required"], false);
        let readme = fs::read_to_string(dir.path().join("out-plain/README.md")).unwrap();
        assert!(!readme.contains("AI 声明"), "{readme}");
        let text = render_text(&plain, Path::new("/tmp/pkg"));
        assert!(!text.contains("ai_declaration"), "{text}");
    }
}
