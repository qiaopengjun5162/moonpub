//! 抖音图文合规包打包器（纯 Rust，本地操作，零网络）。
//!
//! **不登录、不上传、不发布、不发任何网络请求。** 它把一个素材目录变成人可以直接
//! 拿去抖音创作者中心手动上传的一组文件：
//!
//! ```text
//! <out>/manifest.json    publish_action 恒为 "none"；素材清单 + SHA-256
//! <out>/caption.txt      可直接复制进发布框的文案（标题 + 正文 + 话题）
//! <out>/checks.json      逐项检查，passed=false 时人必须终审
//! <out>/README.md        人工终审清单 + 发布步骤（含 AI 声明提醒）
//! <out>/assets/NN.jpg    清洗后的图片（重编码，EXIF/GPS 已剥）
//! <out>/assets/NN.mp4    视频只复制并登记哈希，绝不转码、绝不改动原片
//! ```
//!
//! 为什么做成包而不是纯 API 直发：抖音「代替用户发布内容」接口（video.create.bind）
//! 只批党政机关 / 事业单位的网站应用，限政务/媒体内部平台、不得面向 C 端；个人身份
//! 在开放平台只能建「小玩法」。官方 CLI `douyin-open-cli` 1.0.12 的 `video publish` /
//! `video upload` 已从命令面整个删除（2026-12-05 复核）。所以个人创作者在当前没有
//! 合规的纯 API 发布通道——本模块只守确定性边界，选图、起名、写文案、最后点发布
//! 全部留给人。详见 docs/MULTIPLATFORM_PUBLISH_ARCHITECTURE_ZH.md 第十一节。
//!
//! 程序守的边界（与 xhs / kuaishou 包同纪律）：
//!   - 外链 / 联系方式 / 坐标类禁词命中即 `passed=false`（不可豁免）；
//!   - 图片统一重编码为 jpg，EXIF/GPS 被剥掉；
//!   - 素材数量 / 单图大小 / 文案长度用一手平台数字或本地保守阈值，并在 checks.json
//!     里逐条标注来源是 "platform_spec" 还是 "local_conservative"（不冒充平台事实）；
//!   - 文案里的日期只标「需人工核实」，没有事实源不假装判真假；
//!   - `publish_action` 恒为 `none`，本模块没有任何网络代码。

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::bare_domains::bare_domain_hits;
use crate::image_frame::{self, Fit, Frame};

/// 抖音图文一手平台数字（2026-12-14 官方「创建图文作品」接口文档）：每次最多 30 张，
/// 单张不超过 20M。这里取平台一手值，但**本包只做本地提示，不声称已向平台校验**。
pub const MAX_IMAGES_PLATFORM: usize = 30;
pub const MAX_IMAGE_BYTES_PLATFORM: u64 = 20 * 1024 * 1024;
/// 本地默认出包张数上限，取 smaller=18 让人工终审清单保持可读；可用 --max-images 调大到平台上限。
pub const DEFAULT_MAX_IMAGES: usize = 18;
/// 标题上限 20 个字符：2026-12-16 抖音图文编辑器实际提示「标题内容仅支持20 个字符」。
/// 按 Unicode 字符数计（`chars().count()`），超限在 checks.json 里判 passed=false。
pub const TITLE_PLATFORM_LIMIT: usize = 20;
/// 正文保守阈值 1000 字（第三方发布商口径交集，非抖音官方数字）。
const CAPTION_LOCAL_LIMIT: usize = 1000;
/// 话题数本地上限：第三方发布商两页口径 5 / 9 的交集 = 5，非抖音官方数字。
/// 正文自带话题与 `--tags` 的**合计**由 [`crate::tag_budget`] 硬门。
pub const MAX_TAGS: usize = 5;

/// 竖版 3:4 画布与重编码质量。重编码判据在共享底座 `image_frame`（选项 B，人已拍板）：
/// 抖音与小红书共用一份实现，避免「同一判据抄两遍迟早会漂」。这里只留平台事实参数。
const FRAME: Frame = Frame {
    width: 1080,
    height: 1440,
};
const JPEG_QUALITY: u8 = 88;

const IMG_EXT: &[&str] = &[".jpg", ".jpeg", ".png", ".webp"];
const VIDEO_EXT: &[&str] = &[".mp4", ".mov"];

/// 不可豁免的硬禁词：外链引流、联系方式、隐私坐标。跨平台成立，不抄别包的特定地名。
const FORBIDDEN: &[&str] = &[
    "二维码",
    "收款码",
    "扫码",
    "微信号",
    "加微信",
    "vx",
    "v信",
    "联系电话",
    "手机号",
    "电话号码",
    "http://",
    "https://",
    "www.",
    "淘宝",
    "拼多多",
    "京东",
    " latitude",
    "longitude",
    "经纬度",
    "定位坐标",
];

#[derive(Debug, Clone)]
pub struct DouyinPackageOptions {
    pub src: PathBuf,
    pub out: PathBuf,
    /// 标题；不填时 caption 首行写「请在此填写标题」，不替人编。
    pub title: Option<String>,
    /// 人/模型写好的正文文件。不填时不生成假正文，只留占位行。
    pub caption_file: Option<String>,
    /// `a|b|c` 形式的话题。缺省为空——话题是语义判断，不预设通用词。
    pub tags: Option<String>,
    /// 按内容选出的音乐搜索词（语义判断，由调用方/人给），写进 manifest.music。
    /// 空/缺省时发布侧不搜索固定词，而是从抽屉默认/热门列表选第一首可见歌曲。
    pub music: Option<String>,
    pub max_images: usize,
    /// 内容是否含 AI 生成成分：为真时 README 强制提示发布时做 AI 声明。
    pub ai_generated: bool,
}

/// 话题规范化：去 `#`、去空、去重、限长限量。返回 Err 时整个包不生成。
/// 抖音话题是联想式标签，代填后由页面决定是否转成真标签——这里只做本地形状校验。
pub fn normalize_tags(raw: Option<&str>) -> Result<Vec<String>, String> {
    let Some(raw) = raw else {
        return Ok(Vec::new());
    };
    let mut seen = BTreeSet::new();
    let mut tags = Vec::new();
    for part in raw.split('|') {
        let tag = part.trim().trim_start_matches('#').trim();
        if tag.is_empty() {
            continue;
        }
        if tag.chars().any(char::is_whitespace) {
            return Err(format!("话题不能含空格：{tag}"));
        }
        if tag.chars().count() > 20 {
            return Err(format!("话题超过 20 字：{tag}"));
        }
        if seen.insert(tag.to_owned()) {
            tags.push(tag.to_owned());
        }
    }
    if tags.len() > MAX_TAGS {
        return Err(format!("话题最多 {MAX_TAGS} 个，收到 {} 个", tags.len()));
    }
    Ok(tags)
}

/// 大小写不敏感的子串命中；返回命中的词（原文常量与裸域名命中项）。
pub fn forbidden_hits(text: &str) -> Vec<String> {
    let lower = text.to_lowercase();
    let mut hits: Vec<String> = FORBIDDEN
        .iter()
        .filter(|word| lower.contains(&word.to_lowercase()))
        .map(|word| (*word).to_owned())
        .collect();
    hits.extend(bare_domain_hits(text));
    hits
}

/// 只认两种写法的日期：`2026-12-14` / `2026年12月14日`。
/// 命中不拦包，只在 checks 里标「需人工核实」——本模块没有事实源，判定真假是越权。
pub fn dates_in_copy(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    for i in 0..bytes.len().saturating_sub(9) {
        if bytes[i..i + 4].iter().all(u8::is_ascii_digit)
            && bytes[i + 4] == b'-'
            && bytes[i + 5..i + 7].iter().all(u8::is_ascii_digit)
            && bytes[i + 7] == b'-'
            && bytes[i + 8..i + 10].iter().all(u8::is_ascii_digit)
        {
            out.push(text[i..i + 10].to_owned());
        }
    }
    let digit_run =
        |s: &str| !s.is_empty() && s.len() <= 4 && s.chars().all(|c| c.is_ascii_digit());
    let mut rest = text;
    while let Some(pos) = rest.find('年') {
        let year = rest[..pos]
            .rsplit(|c: char| !c.is_ascii_digit())
            .find(|s| !s.is_empty())
            .unwrap_or("");
        let after_year = &rest[pos + '年'.len_utf8()..];
        if digit_run(year)
            && let Some(mpos) = after_year.find('月')
            && digit_run(&after_year[..mpos])
        {
            let after_month = &after_year[mpos + '月'.len_utf8()..];
            if let Some(dpos) = after_month.find('日')
                && digit_run(&after_month[..dpos])
            {
                out.push(format!(
                    "{year}年{}月{}日",
                    &after_year[..mpos],
                    &after_month[..dpos]
                ));
            }
        }
        rest = &rest[pos + '年'.len_utf8()..];
    }
    out.sort();
    out.dedup();
    out
}

fn ext_of(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| format!(".{}", e.to_lowercase()))
        .unwrap_or_default()
}

fn collect_assets(src: &Path) -> Result<(Vec<PathBuf>, Vec<PathBuf>), String> {
    let mut images = Vec::new();
    let mut videos = Vec::new();
    let entries =
        fs::read_dir(src).map_err(|e| format!("读取素材目录 {} 失败：{e}", src.display()))?;
    for entry in entries {
        let path = entry.map_err(|e| format!("读取目录项失败：{e}"))?.path();
        if !path.is_file() {
            continue;
        }
        let ext = ext_of(&path);
        if IMG_EXT.contains(&ext.as_str()) {
            images.push(path);
        } else if VIDEO_EXT.contains(&ext.as_str()) {
            videos.push(path);
        }
    }
    images.sort();
    videos.sort();
    Ok((images, videos))
}

fn sha256_file(path: &Path) -> Result<String, String> {
    let bytes = fs::read(path).map_err(|e| format!("读取 {} 失败：{e}", path.display()))?;
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    Ok(format!("{:x}", hasher.finalize()))
}

fn write_json(path: &Path, value: &Value) -> Result<(), String> {
    let text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    fs::write(path, format!("{text}\n")).map_err(|e| format!("写 {} 失败：{e}", path.display()))
}

fn normalize_music(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .filter(|m| !m.is_empty())
        .map(str::to_owned)
}

fn read_caption(opts: &DouyinPackageOptions) -> Result<String, String> {
    match &opts.caption_file {
        Some(path) => fs::read_to_string(path)
            .map(|s| s.trim().to_owned())
            .map_err(|e| format!("读取 --caption-file {path} 失败：{e}")),
        None => Ok("（请在此填写正文；本包不代写内容）".to_owned()),
    }
}

fn build_caption(title: &str, body: &str, tags: &[String]) -> String {
    let mut lines = vec![title.to_owned(), String::new(), body.to_owned()];
    if !tags.is_empty() {
        lines.push(String::new());
        lines.push(
            tags.iter()
                .map(|t| format!("#{t}"))
                .collect::<Vec<_>>()
                .join(" "),
        );
    }
    lines.join("\n")
}

/// 广告法极限词段落：扫 `caption.txt` 整段文案（标题 + 正文 + 话题），只提示不翻 `passed`。
/// 发布侧 `douyin-publish --execute` 对 `high-risk` 命中硬拒（见 `src/douyin_publish.rs`）。
fn copy_risk_block(copy: &str) -> Value {
    crate::copy_risk::json_block(&crate::copy_risk::scan_markdown(copy).hits)
}

fn review_checklist(ai_generated: bool, has_dates: bool) -> String {
    let mut out = String::from(
        "## 人工终审清单（发布前逐项打勾）\n\n\
         - [ ] 素材是我本人拍摄，或已取得授权\n\
         - [ ] 文案无二维码、外链、电话、坐标等引流/隐私信息\n\
         - [ ] 标题不超过 20 个字符（平台提示「标题内容仅支持20 个字符」）\n\
         - [ ] 图片顺序就是我想要的顺序（按文件名 NN.jpg）\n",
    );
    if has_dates {
        out.push_str("- [ ] 文案里的日期我已逐条核实（程序无法判定真假）\n");
    }
    if ai_generated {
        out.push_str("- [ ] 内容含 AI 生成成分，发布时已勾选平台的 AI 声明\n");
    }
    out.push_str(
        "- [ ] 可见范围是我想要的（默认「仅自己可见」更稳妥）\n\
         - [ ] 话题是页面真正识别出的标签，不是纯文本（抖音话题是联想式的，代填不保证成标签）\n\
         - [ ] 最后一下「发布」是我本人点的，不是脚本代点\n",
    );
    out
}

fn validate_max_images(max_images: usize) -> Result<(), String> {
    if max_images == 0 || max_images > MAX_IMAGES_PLATFORM {
        return Err(format!(
            "--max-images 必须在 1..={MAX_IMAGES_PLATFORM} 之间"
        ));
    }
    Ok(())
}

/// README 全文：把大段格式串挪出 `build_package`，保住它的形态预算。
fn readme_text(ai_generated: bool, has_dates: bool) -> String {
    format!(
        "# 抖音图文合规包\n\n\
         本包由 `moonpub douyin-package` 生成。**程序没有登录、没有上传、没有发布，也不会替你点发布。**\n\n\
         ## 怎么用\n\n\
         1. 打开抖音创作者中心 `creator.douyin.com` → 发布 → 上传图文，从 `assets/` 选素材（顺序按文件名 `01.jpg`、`02.jpg`…）。\n\
         2. 把 `caption.txt` 的内容复制进标题/简介框。抖音话题是联想式的：输入 `#话题` 后需在页面上确认它真的变成了标签。\n\
         3. 可见范围建议先设「仅自己可见」自检，再改回想要的范围。\n\
         4. 按下面清单逐项确认，最后一下由你自己点。\n\n\
         {}\
         \n## 为什么只出包不代发\n\n\
         抖音「代替用户发布」接口只批党政机关/事业单位网站应用、不得对 C 端；个人身份在开放平台只能建「小玩法」。\
         官方 CLI 1.0.12 已删除 `video publish` / `video upload`。\
         行业里资质最全的第三方发布商，抖音写侧也走浏览器插件复用登录态、终态仍需人在 App 内确认。\
         所以本工具只做确定性的检查与整理，发布决定和最后一步都留给人。\n",
        review_checklist(ai_generated, has_dates)
    )
}

/// 生成抖音图文合规包。返回的 JSON 直接作为 CLI 的 --json 输出。
pub fn build_package(opts: &DouyinPackageOptions) -> Result<Value, String> {
    validate_max_images(opts.max_images)?;
    let tags = normalize_tags(opts.tags.as_deref())?;
    let src = fs::canonicalize(&opts.src)
        .map_err(|e| format!("找不到素材目录 {}：{e}", opts.src.display()))?;
    let (images, videos) = collect_assets(&src)?;
    if images.is_empty() && videos.is_empty() {
        return Err(format!(
            "{} 里没有 jpg/jpeg/png/webp 图片或 mp4/mov 视频",
            src.display()
        ));
    }
    if images.len() > opts.max_images {
        return Err(format!(
            "图片 {} 张，超过 --max-images={}；请拆包或调大上限（平台一手上限 {MAX_IMAGES_PLATFORM}）",
            images.len(),
            opts.max_images
        ));
    }

    // 单图原始大小检查：平台一手数字 20M，超了只 warn（本地重编码会压缩，不拦包）。
    let mut oversized_images = Vec::new();
    for img in &images {
        if let Ok(meta) = fs::metadata(img)
            && meta.len() > MAX_IMAGE_BYTES_PLATFORM
        {
            oversized_images.push(
                img.file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("")
                    .to_owned(),
            );
        }
    }

    let title = opts
        .title
        .as_deref()
        .filter(|t| !t.trim().is_empty())
        .unwrap_or("请在此填写标题")
        .to_owned();
    let music = normalize_music(opts.music.as_deref());
    let body = read_caption(opts)?;
    // 词表先于禁词门禁：同源文案在各平台只按词表分叉（见 src/copy_wordlist.rs）。
    let (copy, copy_rewrites) = crate::copy_wordlist::apply(&build_caption(&title, &body, &tags));
    // 话题合计硬门：正文自带 #话题 行与 --tags 追加行会叠加，只守 --tags 数量拦不住
    // （2027-01-01 快手真机打回「话题标签数量超过上限」同款坑，抖音同构防守）。
    let topics = crate::tag_budget::ensure_topic_budget(&copy, MAX_TAGS, "抖音")?;
    let hits = forbidden_hits(&copy);
    let dates = dates_in_copy(&copy);
    let title_chars = title.chars().count();
    let passed = hits.is_empty() && title_chars <= TITLE_PLATFORM_LIMIT;
    let copy_risk = copy_risk_block(&copy);

    let out = &opts.out;
    let assets = out.join("assets");
    fs::create_dir_all(&assets).map_err(|e| format!("创建 {} 失败：{e}", assets.display()))?;

    let mut manifest_assets = Vec::new();
    let mut dims_ok = true;
    for (i, src_img) in images.iter().enumerate() {
        let name = format!("{:02}.jpg", i + 1);
        let dst = assets.join(&name);
        let (w, h) = image_frame::transcode(
            src_img,
            &dst,
            FRAME,
            JPEG_QUALITY,
            Fit::Keep,
            image::Rgba([255, 255, 255, 255]),
        )?;
        dims_ok &= Fit::Keep.dims_ok(FRAME, w, h);
        manifest_assets.push(json!({
            "path": format!("assets/{name}"),
            "source": src_img.file_name().and_then(|n| n.to_str()).unwrap_or(""),
            "kind": "image",
            "width": w,
            "height": h,
            "sha256": sha256_file(&dst)?,
        }));
    }
    for (i, src_video) in videos.iter().enumerate() {
        let ext = ext_of(src_video);
        let name = format!("v{:02}{ext}", i + 1);
        let dst = assets.join(&name);
        fs::copy(src_video, &dst).map_err(|e| format!("复制 {} 失败：{e}", src_video.display()))?;
        manifest_assets.push(json!({
            "path": format!("assets/{name}"),
            "source": src_video.file_name().and_then(|n| n.to_str()).unwrap_or(""),
            "kind": "video",
            "sha256": sha256_file(&dst)?,
        }));
    }

    fs::write(out.join("caption.txt"), format!("{copy}\n"))
        .map_err(|e| format!("写 caption.txt 失败：{e}"))?;

    let checks = json!({
        "passed": passed,
        "forbidden_hits": hits,
        "forbidden_is_hard_gate": true,
        "copy_risk": copy_risk.clone(),
        "title_chars": title_chars,
        "title_within_local_limit": title_chars <= TITLE_PLATFORM_LIMIT,
        "title_limit": TITLE_PLATFORM_LIMIT,
        "title_limit_source": "douyin_editor_prompt_2026_12_16_title_content_only_supports_20_chars",
        "caption_chars": copy.chars().count(),
        "caption_within_local_limit": copy.chars().count() <= CAPTION_LOCAL_LIMIT,
        "caption_limit_source": "third_party_intersection_not_douyin_official",
        "tag_count": tags.len(),
        "topics": topics,
        "tag_limit_source": "third_party_intersection_not_douyin_official",
        "image_count": images.len(),
        "image_count_platform_spec": MAX_IMAGES_PLATFORM,
        "images_over_20mb_source": oversized_images,
        "image_size_platform_spec_bytes": MAX_IMAGE_BYTES_PLATFORM,
        "images_within_local_frame": dims_ok,
        "video_count": videos.len(),
        "dates_need_human_review": dates,
        "ai_declaration_required": opts.ai_generated,
        "copy_wordlist": copy_rewrites,
    });
    write_json(&out.join("checks.json"), &checks)?;

    let manifest = json!({
        "schema": "douyin-package/v1",
        "platform": "douyin",
        "publish_action": "none",
        "generated_by": "moonpub douyin-package",
        "source_dir": src.to_string_lossy(),
        "asset_count": manifest_assets.len(),
        "assets": manifest_assets,
        "title": title,
        "tags": tags,
        "music": music,
        "checks": "checks.json",
        "caption": "caption.txt",
    });
    write_json(&out.join("manifest.json"), &manifest)?;

    let readme = readme_text(opts.ai_generated, !dates.is_empty());
    fs::write(out.join("README.md"), readme).map_err(|e| format!("写 README.md 失败：{e}"))?;

    Ok(json!({
        "schema": "douyin-package/v1",
        "output": out.to_string_lossy(),
        "asset_count": manifest_assets.len(),
        "image_count": images.len(),
        "video_count": videos.len(),
        "title_chars": title_chars,
        "forbidden_hits": hits,
        "dates_need_human_review": dates,
        "oversized_images": oversized_images,
        "ai_declaration_required": opts.ai_generated,
        "copy_risk": copy_risk,
        "copy_wordlist": copy_rewrites,
        "overall_passed": passed,
        "publish_action": "none",
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opts(src: &Path, out: &Path) -> DouyinPackageOptions {
        DouyinPackageOptions {
            src: src.to_path_buf(),
            out: out.to_path_buf(),
            title: Some("测试标题".to_owned()),
            caption_file: None,
            tags: None,
            music: None,
            max_images: DEFAULT_MAX_IMAGES,
            ai_generated: false,
        }
    }

    fn write_tiny_png(path: &Path) {
        use image::codecs::png::PngEncoder;
        use image::{ExtendedColorType, ImageEncoder};
        let img = image::RgbImage::from_pixel(8, 8, image::Rgb([255, 0, 0]));
        let file = fs::File::create(path).unwrap();
        PngEncoder::new(file)
            .write_image(img.as_raw(), 8, 8, ExtendedColorType::Rgb8)
            .unwrap();
    }

    #[test]
    fn normalize_tags_strips_hash_dedups_and_enforces_limits() {
        let tags = normalize_tags(Some("#跑步|跑步|#城市马拉松|")).unwrap();
        assert_eq!(tags, vec!["跑步", "城市马拉松"]);
        assert!(normalize_tags(Some("带 空格")).is_err());
        assert!(
            normalize_tags(Some(
                &(1..=6)
                    .map(|i| format!("t{i}"))
                    .collect::<Vec<_>>()
                    .join("|")
            ))
            .is_err()
        );
    }

    #[test]
    fn forbidden_and_dates_are_detected() {
        let hits = forbidden_hits("详情见 https://example.com 或加微信 abc");
        assert!(hits.iter().any(|h| h == "https://") && hits.iter().any(|h| h == "加微信"));
        let dates = dates_in_copy("活动 2026-12-14 与 2026年12月15日 两天");
        assert_eq!(dates, vec!["2026-12-14", "2026年12月15日"]);
    }

    #[test]
    fn bare_domains_are_blocked_in_captions() {
        let hits = forbidden_hits("仓库在 github.com/qiaopengjun5162/ferry");
        assert!(
            hits.iter().any(|h| h == "站外域名（github.com）"),
            "{hits:?}"
        );
        assert!(forbidden_hits("note.md 与 01.mp4，版本 v1.0").is_empty());
    }

    #[test]
    fn build_package_is_offline_and_gates_forbidden_copy() {
        let root = std::env::temp_dir().join(format!("douyin-pkg-test-{}", std::process::id()));
        let src = root.join("src");
        let out = root.join("out");
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&src).unwrap();
        write_tiny_png(&src.join("01.png"));

        let mut o = opts(&src, &out);
        o.title = Some("含外链 https://x.co".to_owned());
        let report = build_package(&o).unwrap();
        assert_eq!(report["publish_action"], "none");
        assert_eq!(report["overall_passed"], false);
        assert!(
            report["forbidden_hits"]
                .as_array()
                .unwrap()
                .contains(&json!("https://"))
        );

        let manifest: Value =
            serde_json::from_str(&fs::read_to_string(out.join("manifest.json")).unwrap()).unwrap();
        assert_eq!(manifest["platform"], "douyin");
        assert_eq!(manifest["publish_action"], "none");
        let checks: Value =
            serde_json::from_str(&fs::read_to_string(out.join("checks.json")).unwrap()).unwrap();
        assert_eq!(
            checks["title_limit_source"],
            "douyin_editor_prompt_2026_12_16_title_content_only_supports_20_chars"
        );
        assert_eq!(checks["title_limit"], 20);
        // 该例标题在 20 字符内，passed=false 只因禁词，不被标题长度混淆。
        assert_eq!(checks["title_within_local_limit"], true);
        assert!(out.join("assets/01.jpg").exists());
        assert!(out.join("caption.txt").exists());
        assert!(out.join("README.md").exists());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn title_over_20_chars_fails_the_package_gate_and_20_is_allowed() {
        let root = std::env::temp_dir().join(format!("douyin-pkg-title-{}", std::process::id()));
        let src = root.join("src");
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&src).unwrap();
        write_tiny_png(&src.join("01.png"));

        let ok_title = "月".repeat(20);
        let ok_out = root.join("ok");
        let mut o = opts(&src, &ok_out);
        o.title = Some(ok_title);
        let report = build_package(&o).unwrap();
        assert_eq!(report["overall_passed"], true);
        let checks: Value =
            serde_json::from_str(&fs::read_to_string(ok_out.join("checks.json")).unwrap()).unwrap();
        assert_eq!(checks["title_chars"], 20);
        assert_eq!(checks["title_within_local_limit"], true);

        let bad_out = root.join("bad");
        let mut o = opts(&src, &bad_out);
        o.title = Some("月".repeat(21));
        let report = build_package(&o).unwrap();
        assert_eq!(report["overall_passed"], false);
        assert_eq!(report["title_chars"], 21);
        let checks: Value =
            serde_json::from_str(&fs::read_to_string(bad_out.join("checks.json")).unwrap())
                .unwrap();
        assert_eq!(checks["passed"], false);
        assert_eq!(checks["title_within_local_limit"], false);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn copy_risk_warns_without_blocking_the_package() {
        let root = std::env::temp_dir().join(format!("douyin-pkg-risk-{}", std::process::id()));
        let src = root.join("src");
        let out = root.join("out");
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&src).unwrap();
        write_tiny_png(&src.join("01.png"));
        let copy = root.join("copy.txt");
        fs::write(&copy, "行业第一的方案，最佳推荐").unwrap();

        let mut o = opts(&src, &out);
        o.caption_file = Some(copy.to_string_lossy().into_owned());
        let report = build_package(&o).unwrap();
        assert_eq!(report["overall_passed"], true, "copy_risk 命中不能让包变红");
        assert_eq!(report["copy_risk"]["blocking"], false);
        let checks: Value =
            serde_json::from_str(&fs::read_to_string(out.join("checks.json")).unwrap()).unwrap();
        assert_eq!(checks["passed"], true, "checks.passed 不因 copy_risk 翻转");
        let risk = &checks["copy_risk"];
        assert_eq!(risk["blocking"], false, "{risk}");
        let words: Vec<&str> = risk["hits"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|h| h["word"].as_str())
            .collect();
        assert!(
            words.contains(&"第一") && words.contains(&"最佳"),
            "{words:?}"
        );
        assert!(
            risk["hits"]
                .as_array()
                .unwrap()
                .iter()
                .all(|h| h["level"] == "high-risk"),
            "{risk}"
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn content_music_query_is_carried_in_manifest() {
        let root = std::env::temp_dir().join(format!("douyin-pkg-music-{}", std::process::id()));
        let src = root.join("src");
        let out = root.join("out");
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&src).unwrap();
        write_tiny_png(&src.join("01.png"));

        let mut o = opts(&src, &out);
        o.music = Some("  春节  ".to_owned());
        build_package(&o).unwrap();
        let manifest: Value =
            serde_json::from_str(&fs::read_to_string(out.join("manifest.json")).unwrap()).unwrap();
        assert_eq!(manifest["music"], "春节");

        let out2 = root.join("out2");
        let mut o = opts(&src, &out2);
        o.music = Some("   ".to_owned());
        build_package(&o).unwrap();
        let manifest: Value =
            serde_json::from_str(&fs::read_to_string(out2.join("manifest.json")).unwrap()).unwrap();
        assert!(manifest["music"].is_null());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn max_images_is_capped_at_platform_spec() {
        assert!(
            build_package(&DouyinPackageOptions {
                src: PathBuf::from("."),
                out: PathBuf::from("."),
                title: None,
                caption_file: None,
                tags: None,
                music: None,
                max_images: MAX_IMAGES_PLATFORM + 1,
                ai_generated: false,
            })
            .is_err()
        );
    }
}
