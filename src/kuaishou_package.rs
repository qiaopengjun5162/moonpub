//! 快手合规包打包器（纯 Rust，本地操作，零网络）。
//!
//! **不登录、不上传、不发布、不发任何网络请求。** 它把一个素材目录变成人可以直接
//! 拿去快手 App 手动发布的一组文件：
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
//! 为什么做成包而不是自动化：快手官方发布接口需要企业主体，且 `user_video_publish`
//! scope 要联系运营线下人工开通；个人创作者走不通。同时中央网信办 2026-09「清朗·整治
//! AI 应用乱象」明确打击「AI 托管模拟真人运营、批量低质同质文案」。因此本模块只守
//! 确定性边界，语义判断（选图、起名、写文案、选话题、最后点发布）全部留给人。
//!
//! 程序守的边界：
//!   - 外链 / 联系方式 / 坐标类禁词命中即 `passed=false`（不可豁免）；
//!   - 图片统一重编码为 jpg，EXIF/GPS 被剥掉；
//!   - 素材数量、文案长度用本地保守阈值（不是平台一手口径，只提示不冒充事实）；
//!   - 文案里的日期只标「需人工核实」——没有事实源可比，绝不假装能判定真假；
//!   - `publish_action` 恒为 `none`，本模块没有任何网络代码。

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::bare_domains::bare_domain_hits;
use crate::image_frame::{self, Fit, Frame};

/// 单包图片数上限。这是**本地保守阈值**，不是快手一手平台口径（平台数字会漂），
/// 取与 xhs-package 相同的 18，让终审清单保持可读。真正发布前由人按平台页面核对。
pub const MAX_IMAGES: usize = 18;
/// 图片重编码目标画布（竖版 3:4）与 JPEG 质量。同样是**本地口径，不冒充平台要求**。
/// 重编码判据本身在 [`crate::image_frame`]，本模块只交平台事实——与 `xhs_package` 同形。
const FRAME: Frame = Frame {
    width: 1080,
    height: 1440,
};
const JPEG_QUALITY: u8 = 88;
/// `Fit::Keep` 不读底色，传黑只为满足 [`crate::image_frame::transcode`] 的签名。
/// 不要据此以为快手包支持 `--bg`：它不支持，也不该支持。
const BG: image::Rgba<u8> = image::Rgba([0, 0, 0, 255]);
/// 文案长度上限（含标题、正文、话题与换行）。2026-12-17 真机校准：平台实际为
/// 500 字符（526 字符被「描述超过字数限制」拒绝，488 字符通过）；超了只标提示，不判死。
const CAPTION_LOCAL_LIMIT: usize = 500;
/// 话题数量上限。2027-01-01 真机校准：3 个实测可发；文案自带话题行与 `--tags`
/// 叠加超限被平台打回「话题标签数量超过上限：4」（平台精确上限 3–4 待核实，
/// 按保守 3 卡）。`--tags` 与正文自带话题的**合计**由 [`crate::tag_budget`] 硬门，
/// 只数 `--tags` 拦不住 2027-01-01 那种「尾行 8 个 #话题 + 追加」的叠加。
const MAX_TAGS: usize = 3;

const IMG_EXT: &[&str] = &[".jpg", ".jpeg", ".png", ".webp"];
const VIDEO_EXT: &[&str] = &[".mp4", ".mov"];

/// 不可豁免的硬禁词：外链引流、联系方式、隐私坐标。
/// 与小红书包的 FORBIDDEN 同思路，但**不抄它的具体地名**——那是别人归档的特定事实，
/// 不是通用合规规则。这里只留跨平台都成立的类别。
const FORBIDDEN: &[&str] = &[
    "二维码",
    "收款码",
    "扫码",
    "加我",
    "私聊",
    "http://",
    "https://",
    "www.",
    "电话",
    "手机号",
    "联系电话",
    "+86",
    "GPS",
    "坐标",
    "经纬度",
    "经度",
    "纬度",
];

/// 数值坐标命中的统一标签，避免把用户原文（可能是隐私）写进 checks。
const COORDINATE_NUMBERS_HIT: &str = "坐标数值";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KuaishouPackageOptions {
    pub src: PathBuf,
    pub out: PathBuf,
    /// 标题；不填时 caption 首行写「请在此填写标题」，不替人编。
    pub title: Option<String>,
    /// 人/模型写好的正文文件。不填时不生成假正文，只留占位行。
    pub caption_file: Option<String>,
    /// `a|b|c` 形式的话题。缺省为空——话题是语义判断，不预设通用词。
    pub tags: Option<String>,
    pub max_images: usize,
    /// 内容是否含 AI 生成成分：为真时 README 强制提示发布时做 AI 声明。
    pub ai_generated: bool,
}

/// 话题规范化：去 `#`、去空、去重、限长限量。返回 Err 时整个包不生成。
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
/// 数值经纬度另走 `numeric_coordinates_in_copy`，命中时归一成 `COORDINATE_NUMBERS_HIT`，
/// 不把用户原文里的精确位置写进 checks.json。
pub fn forbidden_hits(text: &str) -> Vec<String> {
    let lower = text.to_lowercase();
    let mut hits: Vec<String> = FORBIDDEN
        .iter()
        .filter(|word| lower.contains(&word.to_lowercase()))
        .map(|word| (*word).to_owned())
        .collect();
    if !numeric_coordinates_in_copy(text).is_empty() {
        hits.push(COORDINATE_NUMBERS_HIT.to_owned());
    }
    hits.extend(bare_domain_hits(text));
    hits
}

/// 扫一个十进制小数：整数 1..=3 位、小数点后至少 4 位（坐标精度）。
fn scan_coordinate_number(bytes: &[u8], start: usize) -> Option<(f64, usize)> {
    if start >= bytes.len() || !bytes[start].is_ascii_digit() {
        return None;
    }
    let mut i = start;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i - start > 3 || i >= bytes.len() || bytes[i] != b'.' {
        return None;
    }
    i += 1;
    let frac_start = i;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i - frac_start < 4 {
        return None;
    }
    let raw = std::str::from_utf8(&bytes[start..i]).ok()?;
    Some((raw.parse::<f64>().ok()?, i))
}

/// 识别「纬度,经度」式的裸坐标：两者都至少 4 位小数、之间有分隔符，
/// 纬度 <=90、经度 <=180。`3.14, 2.71` 这类低精度数字不算坐标，避免误伤。
pub fn numeric_coordinates_in_copy(text: &str) -> Vec<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        // 不能从一长串数字的中间起算，否则「999.1234」会被截成「99.1234」误命中。
        if i > 0 && bytes[i - 1].is_ascii_digit() {
            i += 1;
            continue;
        }
        if let Some((lat, after_lat)) = scan_coordinate_number(bytes, i) {
            let mut j = after_lat;
            while j < bytes.len() {
                let next = match bytes[j] {
                    b' ' | b'\t' | b'\n' | b',' => j + 1,
                    // 全角逗号 U+FF0C = EF BC 8C，按字节认，避免 b'，' 非法。
                    0xEF if j + 2 < bytes.len() && bytes[j + 1] == 0xBC && bytes[j + 2] == 0x8C => {
                        j + 3
                    }
                    _ => break,
                };
                j = next;
            }
            if j > after_lat
                && let Some((lon, after_lon)) = scan_coordinate_number(bytes, j)
                && lat <= 90.0
                && lon <= 180.0
            {
                out.push(text[i..after_lon].to_owned());
                i = after_lon;
                continue;
            }
        }
        i += 1;
    }
    out.sort();
    out.dedup();
    out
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
    format!(
        ".{}",
        path.extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase()
    )
}

/// 只扫顶层，按文件名排序——确定性是包能被复算的前提。
fn collect_assets(src: &Path) -> Result<(Vec<PathBuf>, Vec<PathBuf>), String> {
    let entries =
        fs::read_dir(src).map_err(|e| format!("读素材目录 {} 失败：{e}", src.display()))?;
    let mut paths = Vec::new();
    for entry in entries {
        let p = entry.map_err(|e| format!("遍历素材目录失败：{e}"))?.path();
        if p.is_file() {
            paths.push(p);
        }
    }
    paths.sort();
    let images = paths
        .iter()
        .filter(|p| IMG_EXT.contains(&ext_of(p).as_str()))
        .cloned()
        .collect();
    let videos = paths
        .iter()
        .filter(|p| VIDEO_EXT.contains(&ext_of(p).as_str()))
        .cloned()
        .collect();
    Ok((images, videos))
}

fn sha256_file(path: &Path) -> Result<String, String> {
    let bytes = fs::read(path).map_err(|e| format!("读取 {} 失败：{e}", path.display()))?;
    Ok(format!("{:x}", Sha256::digest(&bytes)))
}

/// 重编码为 jpg：判据在 [`crate::image_frame::transcode`]，本模块不再自己持有编码器。
/// EXIF/GPS 不是「删字段」而是整段不写入，输出天然无元数据——那是「解码后重新编码」
/// 这个形状带来的，不归本模块管，但它是本模块敢称「已剥坐标」的全部依据。
///
/// 抽取前这里是一份与底座 `Fit::Keep` 逐字等价的副本（同一个 `thumbnail` + 同一个
/// `JpegEncoder::new_with_quality(_, 88)`），实测四种输入形状（1150x900 / 1080x1440 /
/// 2000x400 / 100x80）产物 blake3 全等，所以合并这一刀不改变对外字节。
///
/// 唯一有意收敛的行为差异：副本原先在解码后立刻 `w == 0 || h == 0` 硬 `Err`中断整包，
/// 现在交给下行的 [`Fit::dims_ok`] 累加——退化图变成 `checks.json` 里的一个失败项而不是
/// 打包炸掉，与 xhs 包保持一致。零尺寸仍然拦得住（`dims_ok` 里就是 `w > 0 && h > 0`），
/// 只是不再假装它有资格阻止其它素材落盘。
fn transcode_image(src: &Path, dst: &Path) -> Result<(u32, u32), String> {
    image_frame::transcode(src, dst, FRAME, JPEG_QUALITY, Fit::Keep, BG)
}

fn write_json(path: &Path, value: &Value) -> Result<(), String> {
    let text = serde_json::to_string_pretty(value).map_err(|e| format!("序列化失败：{e}"))?;
    fs::write(path, format!("{text}\n")).map_err(|e| format!("写 {} 失败：{e}", path.display()))
}

fn read_caption(opts: &KuaishouPackageOptions) -> Result<String, String> {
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
/// 发布侧 `kuaishou-publish --execute` 对 `high-risk` 命中硬拒（见 `src/kuaishou_publish.rs`）。
fn copy_risk_block(copy: &str) -> Value {
    crate::copy_risk::json_block(&crate::copy_risk::scan_markdown(copy).hits)
}

fn review_checklist(ai_generated: bool, has_dates: bool) -> String {
    let mut out = String::from(
        "## 人工终审清单（发布前逐项打勾）\n\n\
         - [ ] 素材是我本人拍摄，或已取得授权\n\
         - [ ] 文案无二维码、外链、电话、坐标等引流/隐私信息\n",
    );
    if has_dates {
        out.push_str("- [ ] 文案里的日期我已逐条核实（程序无法判定真假）\n");
    }
    if ai_generated {
        out.push_str("- [ ] 内容含 AI 生成成分，发布时已勾选平台的 AI 声明\n");
    }
    out.push_str(
        "- [ ] 话题与内容相符，没有蹭不相关热点\n\
         - [ ] 最后一下「发布」是我本人点的，不是脚本代点\n",
    );
    out
}

/// README 全文：把大段格式串挪出 `build_package`，保住它的形态预算。
fn readme_text(ai_generated: bool, has_dates: bool) -> String {
    format!(
        "# 快手合规包\n\n\
         本包由 `moonpub kuaishou-package` 生成。**程序没有登录、没有上传、没有发布，也不会替你点发布。**\n\n\
         ## 怎么用\n\n\
         1. 在快手 App 里新建作品，从 `assets/` 选素材（顺序按文件名 `01.jpg`、`02.jpg`…）。\n\
         2. 把 `caption.txt` 的内容复制进描述框。\n\
         3. 按下面清单逐项确认，最后一下由你自己点。\n\n\
         {}\
         \n## 为什么只出包不代发\n\n\
         快手官方发布接口需要企业主体，且发布权限要联系运营线下开通；个人创作者走不通。\
         同时「AI 托管模拟真人运营、批量低质同质文案」是明确治理对象。\
         所以本工具只做确定性的检查与整理，发布决定和最后一步都留给人。\n",
        review_checklist(ai_generated, has_dates)
    )
}

pub fn build_package(opts: &KuaishouPackageOptions) -> Result<Value, String> {
    if opts.max_images == 0 || opts.max_images > MAX_IMAGES {
        return Err(format!("--max-images 必须在 1..={MAX_IMAGES} 之间"));
    }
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
            "图片 {} 张，超过 --max-images={}；请拆包或调大上限",
            images.len(),
            opts.max_images
        ));
    }

    let title = opts
        .title
        .as_deref()
        .filter(|t| !t.trim().is_empty())
        .unwrap_or("请在此填写标题")
        .to_owned();
    let body = read_caption(opts)?;
    // 词表先于禁词门禁：同源文案在各平台只按词表分叉，不再靠人工临场改词
    // （2027-01-01 快手硬闸门实测「GPS」→「未标注地点」固化于此）。
    let (copy, copy_rewrites) = crate::copy_wordlist::apply(&build_caption(&title, &body, &tags));
    // 话题合计硬门（2027-01-01 快手真机教训）：正文自带 #话题 行与 --tags 追加行
    // 会叠加，只守 --tags 数量拦不住；超上限直接拒绝打包，别等平台打回。
    let topics = crate::tag_budget::ensure_topic_budget(&copy, MAX_TAGS, "快手")?;
    let hits = forbidden_hits(&copy);
    let dates = dates_in_copy(&copy);
    let passed = hits.is_empty();
    let copy_risk = copy_risk_block(&copy);

    let out = &opts.out;
    let assets = out.join("assets");
    fs::create_dir_all(&assets).map_err(|e| format!("创建 {} 失败：{e}", assets.display()))?;

    let mut manifest_assets = Vec::new();
    let mut dims_ok = true;
    for (i, src_img) in images.iter().enumerate() {
        let name = format!("{:02}.jpg", i + 1);
        let dst = assets.join(&name);
        let (w, h) = transcode_image(src_img, &dst)?;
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
        "caption_chars": copy.chars().count(),
        "caption_within_local_limit": copy.chars().count() <= CAPTION_LOCAL_LIMIT,
        "caption_local_limit_is_not_platform_spec": false,
        "caption_limit_source": "platform_measured_2026_12_17",
        "dates_need_human_review": dates,
        "topics": topics,
        "images_within_local_frame": dims_ok,
        "image_count": images.len(),
        "video_count": videos.len(),
        "ai_declaration_required": opts.ai_generated,
        "copy_wordlist": copy_rewrites,
    });
    write_json(&out.join("checks.json"), &checks)?;

    let manifest = json!({
        "schema": "kuaishou-package/v1",
        "platform": "kuaishou",
        "publish_action": "none",
        "generated_by": "moonpub kuaishou-package",
        "source_dir": src.to_string_lossy(),
        "asset_count": manifest_assets.len(),
        "assets": manifest_assets,
        "title": title,
        "tags": tags,
        "checks": "checks.json",
        "caption": "caption.txt",
    });
    write_json(&out.join("manifest.json"), &manifest)?;

    let readme = readme_text(opts.ai_generated, !dates.is_empty());
    fs::write(out.join("README.md"), readme).map_err(|e| format!("写 README.md 失败：{e}"))?;

    Ok(json!({
        "schema": "kuaishou-package/v1",
        "output": out.to_string_lossy(),
        "asset_count": manifest_assets.len(),
        "image_count": images.len(),
        "video_count": videos.len(),
        "forbidden_hits": hits,
        "dates_need_human_review": dates,
        "ai_declaration_required": opts.ai_generated,
        "copy_risk": copy_risk,
        "copy_wordlist": copy_rewrites,
        "topics": topics,
        "overall_passed": passed,
        "publish_action": "none",
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_helpers::temp_root;

    fn opts(src: &Path, out: &Path) -> KuaishouPackageOptions {
        KuaishouPackageOptions {
            src: src.to_owned(),
            out: out.to_owned(),
            title: Some("测试标题".to_owned()),
            caption_file: None,
            tags: None,
            max_images: MAX_IMAGES,
            ai_generated: false,
        }
    }

    #[test]
    fn normalize_tags_strips_hash_dedups_and_rejects_junk() {
        assert_eq!(
            normalize_tags(Some("  #夜拍 | 星空|夜拍 |  ")).unwrap(),
            vec!["夜拍".to_owned(), "星空".to_owned()]
        );
        assert!(normalize_tags(Some("有 空格")).is_err());
        assert!(normalize_tags(Some(&"长".repeat(21))).is_err());
        let many = (1..=MAX_TAGS + 1)
            .map(|i| format!("t{i}"))
            .collect::<Vec<_>>()
            .join("|");
        assert!(normalize_tags(Some(&many)).is_err());
    }

    #[test]
    fn forbidden_hits_are_case_insensitive_and_never_waived() {
        let hits = forbidden_hits("看主页 HTTPS://example.com 或扫二维码，电话 13800000000");
        assert!(hits.iter().any(|h| h == "https://"));
        assert!(hits.iter().any(|h| h == "二维码"));
        assert!(hits.iter().any(|h| h == "电话"));
        assert!(forbidden_hits("今天天气不错").is_empty());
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
    fn bare_coordinate_numbers_are_hard_gate_without_leaking_the_numbers() {
        let hits = forbidden_hits("位置 39.9042,116.4074，欢迎来跑");
        assert!(hits.iter().any(|h| h == COORDINATE_NUMBERS_HIT), "{hits:?}");
        // 命中标签必须是归一常量，不能把精确坐标回写进机器可读产物。
        assert!(!hits.iter().any(|h| h.contains("39.9042")), "{hits:?}");
        assert!(
            forbidden_hits("位置 39.9042，116.4074")
                .iter()
                .any(|h| h == COORDINATE_NUMBERS_HIT)
        );
        assert_eq!(
            numeric_coordinates_in_copy("39.9042,116.4074 和 39.9042,116.4074"),
            vec!["39.9042,116.4074".to_owned()]
        );
    }

    #[test]
    fn low_precision_and_out_of_range_numbers_are_not_coordinates() {
        // 版本 / 比分这类两位小数极易误伤，必须放过。
        assert!(forbidden_hits("版本 3.14, 2.71").is_empty());
        // 整数三位但超出纬度/经度范围，不是坐标。
        assert!(forbidden_hits("编号 999.1234,116.4074").is_empty());
        assert!(forbidden_hits("编号 91.1234,116.4074").is_empty());
        assert!(forbidden_hits("编号 39.9042,181.4074").is_empty());
        // 只有一个小数，不构成坐标对；但「纬度/经度」这类位置词仍单独命中。
        assert!(forbidden_hits("坐标 39.9042").iter().any(|h| h == "坐标"));
        assert!(forbidden_hits("纬度 39.9042").iter().any(|h| h == "纬度"));
        assert!(forbidden_hits("经度 116.4074").iter().any(|h| h == "经度"));
    }

    #[test]
    fn coordinate_numbers_fail_package_checks_but_keep_reviewable_package()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("kuaishou-coordinate")?;
        let src = root.join("src");
        let out = root.join("out");
        fs::create_dir_all(&src)?;
        let img = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
            2,
            2,
            image::Rgb([10, 20, 30]),
        ));
        img.save(src.join("01.png"))?;
        let note = root.join("note.txt");
        fs::write(&note, "位置 39.9042,116.4074")?;
        let mut o = opts(&src, &out);
        o.caption_file = Some(note.to_string_lossy().into_owned());
        let result = build_package(&o)?;
        assert_eq!(result["overall_passed"], false);
        let checks: Value = serde_json::from_str(&fs::read_to_string(out.join("checks.json"))?)?;
        assert_eq!(checks["passed"], false);
        let hits = checks["forbidden_hits"].as_array().unwrap();
        assert!(hits.iter().any(|h| h == COORDINATE_NUMBERS_HIT), "{hits:?}");
        let raw = fs::read_to_string(out.join("checks.json"))?;
        assert!(!raw.contains("39.9042"), "精确坐标不许写进 checks");
        Ok(())
    }

    #[test]
    fn dates_are_flagged_not_judged() {
        let found = dates_in_copy("2026-12-14 和 2025年3月2日 都出现了");
        assert!(found.contains(&"2026-12-14".to_owned()));
        assert!(found.iter().any(|d| d.contains("2025年3月2日")));
        assert!(dates_in_copy("没有日期").is_empty());
    }

    /// 2027-01-01 实测：快手硬闸门拒「GPS」，人工改成「未标注地点」才过。
    /// 现在词表在门禁前自动改写——caption.txt 落盘的就是改写后的文案，
    /// checks.json 逐条留痕，同源文案不再靠人工改词在各平台分叉。
    #[test]
    fn gps_term_is_rewritten_by_the_wordlist_before_the_gate()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("kuaishou-wordlist")?;
        let src = root.join("src");
        let out = root.join("out");
        fs::create_dir_all(&src)?;
        let img = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
            2,
            2,
            image::Rgb([10, 20, 30]),
        ));
        img.save(src.join("01.png"))?;
        let note = root.join("note.txt");
        fs::write(&note, "照片无 GPS 信息，只有树影。")?;
        let mut o = opts(&src, &out);
        o.caption_file = Some(note.to_string_lossy().into_owned());
        let result = build_package(&o)?;
        assert_eq!(result["overall_passed"], true, "词表改写后不该再撞禁词门禁");
        let caption = fs::read_to_string(out.join("caption.txt"))?;
        assert!(caption.contains("未标注地点"), "{caption}");
        assert!(!caption.contains("GPS"), "{caption}");
        let checks: Value = serde_json::from_str(&fs::read_to_string(out.join("checks.json"))?)?;
        assert_eq!(checks["forbidden_hits"], json!([]));
        assert_eq!(checks["copy_wordlist"], json!(["GPS→未标注地点（1 处）"]));
        Ok(())
    }

    /// 2027-01-01 真机教训的回归：正文尾行自带话题 + `--tags` 追加行叠加超上限时，
    /// 必须在打包时就拒绝——当时只守 `--tags` 数量，8 个自带话题一路走到平台才被打回。
    #[test]
    fn stacked_body_topics_over_budget_reject_the_package() -> Result<(), Box<dyn std::error::Error>>
    {
        let root = temp_root("kuaishou-topics")?;
        let src = root.join("src");
        let out = root.join("out");
        fs::create_dir_all(&src)?;
        let img = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
            2,
            2,
            image::Rgb([4, 5, 6]),
        ));
        img.save(src.join("01.png"))?;
        let note = root.join("note.txt");
        // 正文尾行自带 4 个话题，--tags 再加 2 个，合计 6 个 > MAX_TAGS=3。
        fs::write(&note, "元旦夜跑。\n\n#a #b #c #d")?;
        let mut o = opts(&src, &out);
        o.caption_file = Some(note.to_string_lossy().into_owned());
        o.tags = Some("e|f".to_owned());
        let err = build_package(&o).unwrap_err();
        assert!(err.contains("超过上限 3"), "{err}");
        assert!(err.contains("#a") && err.contains("#e"), "{err}");
        // 合计不超过上限时正常出包（自带 2 + tags 1 = 3，去重后 3）。
        fs::write(&note, "元旦夜跑。\n\n#a #b")?;
        let mut o2 = opts(&src, &root.join("out2"));
        o2.caption_file = Some(note.to_string_lossy().into_owned());
        o2.tags = Some("c".to_owned());
        let result = build_package(&o2)?;
        assert_eq!(result["overall_passed"], true);
        assert_eq!(result["topics"], json!(["a", "b", "c"]));
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn package_is_offline_and_never_claims_published() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("kuaishou-pkg")?;
        let src = root.join("src");
        let out = root.join("out");
        fs::create_dir_all(&src)?;
        // 2x2 的 PNG，重编码后必须是合法 jpg。
        let img = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
            2,
            2,
            image::Rgb([10, 20, 30]),
        ));
        img.save(src.join("01.png"))?;
        fs::write(src.join("note.txt"), "随便写点东西")?;

        let mut o = opts(&src, &out);
        o.caption_file = Some(src.join("note.txt").to_string_lossy().into_owned());
        o.tags = Some("生活记录|随手拍".to_owned());
        o.ai_generated = true;
        let result = build_package(&o)?;

        assert_eq!(result["publish_action"], "none");
        assert_eq!(result["overall_passed"], true);
        assert_eq!(result["asset_count"], 1);
        let manifest: Value =
            serde_json::from_str(&fs::read_to_string(out.join("manifest.json"))?)?;
        assert_eq!(manifest["publish_action"], "none");
        assert_eq!(manifest["assets"][0]["kind"], "image");
        assert!(out.join("assets/01.jpg").exists());
        let readme = fs::read_to_string(out.join("README.md"))?;
        assert!(readme.contains("AI 声明"));
        assert!(readme.contains("最后一下"));
        // caption 由程序拼，话题只能来自已过守卫的 tags。
        let caption = fs::read_to_string(out.join("caption.txt"))?;
        assert!(caption.contains("#生活记录"));
        assert!(caption.contains("#随手拍"));
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn copy_risk_warns_without_blocking_the_package() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("kuaishou-risk")?;
        let src = root.join("src");
        let out = root.join("out");
        fs::create_dir_all(&src)?;
        let img = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
            2,
            2,
            image::Rgb([9, 9, 9]),
        ));
        img.save(src.join("01.png"))?;
        let copy = root.join("copy.txt");
        fs::write(&copy, "行业第一的方案，最佳推荐")?;

        let mut o = opts(&src, &out);
        o.caption_file = Some(copy.to_string_lossy().into_owned());
        let result = build_package(&o)?;
        assert_eq!(result["overall_passed"], true, "copy_risk 命中不能让包变红");
        assert_eq!(result["copy_risk"]["blocking"], false);
        let checks: Value = serde_json::from_str(&fs::read_to_string(out.join("checks.json"))?)?;
        assert_eq!(checks["passed"], true, "checks.passed 不因 copy_risk 翻转");
        let words: Vec<&str> = checks["copy_risk"]["hits"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|h| h["word"].as_str())
            .collect();
        assert!(
            words.contains(&"第一") && words.contains(&"最佳"),
            "{words:?}"
        );
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn forbidden_copy_fails_checks_but_still_writes_reviewable_package()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("kuaishou-forbidden")?;
        let src = root.join("src");
        let out = root.join("out");
        fs::create_dir_all(&src)?;
        let img = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
            2,
            2,
            image::Rgb([1, 2, 3]),
        ));
        img.save(src.join("01.png"))?;
        let copy = root.join("copy.txt");
        fs::write(&copy, "扫码加我")?;

        let mut o = opts(&src, &out);
        o.caption_file = Some(copy.to_string_lossy().into_owned());
        let result = build_package(&o)?;
        assert_eq!(result["overall_passed"], false);
        let checks: Value = serde_json::from_str(&fs::read_to_string(out.join("checks.json"))?)?;
        assert_eq!(checks["passed"], false);
        assert!(checks["forbidden_is_hard_gate"] == true);
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn rejects_empty_and_oversized_inputs() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("kuaishou-limits")?;
        let src = root.join("src");
        fs::create_dir_all(&src)?;
        let out = root.join("out");
        let mut o = opts(&src, &out);
        assert!(build_package(&o).is_err(), "空目录必须拒绝");
        o.max_images = 0;
        assert!(build_package(&o).is_err());
        o.max_images = MAX_IMAGES + 1;
        assert!(build_package(&o).is_err());
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn publish_action_constant_is_not_accidentally_flipped()
    -> Result<(), Box<dyn std::error::Error>> {
        // 反恒真：真跑一次包，从落盘的 manifest 读回。把常量改成任何
        // 「已发布」措辞，这条和上面那条都会红——不能靠自造 json 假装证明。
        let root = temp_root("kuaishou-action")?;
        let src = root.join("src");
        let out = root.join("out");
        fs::create_dir_all(&src)?;
        let img = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
            2,
            2,
            image::Rgb([0, 0, 0]),
        ));
        img.save(src.join("01.png"))?;
        let result = build_package(&opts(&src, &out))?;
        assert_eq!(result["publish_action"], "none");
        let manifest = fs::read_to_string(out.join("manifest.json"))?;
        assert!(manifest.contains(r#""publish_action": "none""#));
        assert!(!manifest.contains("published"));
        fs::remove_dir_all(root)?;
        Ok(())
    }

    /// 字节基准：期望值取自**改动前**那棵树（`transcode_image` 还是自带 `thumbnail` +
    /// `JpegEncoder` 副本时）的实测输出：1150x900 确定性噪声图经 `build_package` 产出的
    /// `assets/01.jpg` = (1080, 845)、1174242 字节、blake3 `aca3aad7…de114`。改成消费
    /// [`crate::image_frame`] 后必须逐字节不变——尺寸断言对「重编码参数被改错」完全无感：
    /// quality 从 88 改 90、`thumbnail` 改 `resize(Lanczos3)`，`(1080, 845)` 照样成立。
    #[test]
    fn packaged_jpeg_matches_the_pre_reuse_build() -> Result<(), Box<dyn std::error::Error>> {
        const WANT: &str = "aca3aad7bd05c91091650c1faf2bc172458d575ddf9387570ba91da3dc1de114";
        let root = temp_root("kuaishou-golden")?;
        let src = root.join("src");
        let out = root.join("out");
        fs::create_dir_all(&src)?;
        // 确定性噪声图：纯色会让重采样差异完全隐形，拿不到「字节没变」这个结论。
        let img = image::DynamicImage::ImageRgb8(image::RgbImage::from_fn(1150, 900, |x, y| {
            let n = (x * 7 + y * 13 + x * y) % 256;
            image::Rgb([n as u8, (n as u8) / 2, (255 - n as u8) / 3])
        }));
        img.save(src.join("01.png"))?;
        build_package(&opts(&src, &out))?;
        let asset = out.join("assets/01.jpg");
        let bytes = fs::read(&asset)?;
        assert_eq!(bytes.len(), 1174242, "产物字节数变了");
        assert_eq!(blake3::hash(&bytes).to_hex().to_string(), WANT);
        fs::remove_dir_all(root)?;
        Ok(())
    }
}
