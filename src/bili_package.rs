//! B 站图文动态离线包打包器（纯 Rust，本地操作，零网络）。
//!
//! **不登录、不上传、不发布、不发任何网络请求。** 它把一个素材目录变成可以交给
//! `publish-all --bili-package <dir>`（或直接 `moonpub bili images`）的一组文件：
//!
//! ```text
//! <out>/manifest.json    publish_action 恒为 "none"；素材清单 + SHA-256
//! <out>/text.txt         正文 + `#话题#` 空格连接（可直接喂给 `bili images --text`）
//! <out>/checks.json      逐项检查，passed=false 时人必须终审，执行层拒发
//! <out>/README.md        人工终审清单 + 发布步骤（含 AI 声明提醒）
//! <out>/assets/NN.<ext>  图片按 `bili images` 同款判据校验后落盘：超限/带方向的
//!                        先预压重编码（产物恒 NN.jpg，见 checks.json.prepped_images），
//!                        其余原样复制
//! ```
//!
//! 与 douyin / kuaishou 包不同：B 站图文动态有合规的 Cookie + csrf 接口车道
//! （`bili images`），所以这个包既能人工上传，也能由 `publish-all --execute` 直发。
//! 它仍然只是离线包——`publish_action` 恒为 `none`，本模块没有任何网络代码，
//! 真发只能由执行层拿 `text.txt` + `assets/` 去走 `bili images --execute`。
//!
//! 程序守的边界（与其它平台包同纪律）：
//!   - 外链 / 联系方式 / 坐标类禁词命中即 `passed=false`（不可豁免）；
//!   - 图片用 `bili::validate_for_package`——与 `bili images` 上传前同一套判据
//!     （扩展名、魔数、结构可读），不放过一张真发时会被拒绝的图；EXIF/GPS 在
//!     `bili images` 上传前统一剥离，本包只对超限/带方向的图做预压重编码
//!     （2027-01-01 B 站 413 实测，产物天然无 EXIF/GPS），其余保留原图不改一个字节；
//!   - 正文 2000 字是本地保护阈值（B 站文档未写死）、图片 9 张来自接口文档上限，
//!     两者在 checks.json 里分别标注来源，不冒充同一等级的事实；
//!   - 正文里的日期只标「需人工核实」——没有事实源不比，绝不假装能判定真假；
//!   - `publish_action` 恒为 `none`，本模块没有任何网络代码。
//!
//! 扫描器（禁词 / 数值坐标 / 日期）与 douyin / kuaishou 包各自独立一份，不互相
//! import：平台包之间的横向依赖会让一个平台的判据改动连带另一个平台一起漂。
//! 裸域名识别是五个包共同依赖的纯判据，统一走 `crate::bare_domains`，避免各包抄一份正则再漂。

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fs;
use std::path::{Component, Path, PathBuf};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::image_frame::{
    UPLOAD_JPEG_QUALITY, UPLOAD_MAX_BYTES, UPLOAD_MAX_EDGE, prep_for_upload_if_needed,
};

use crate::bare_domains::bare_domain_hits;
use crate::bili;

/// 一条图文动态最多 9 张图（`bili images` 判据同源，接口文档写死）。
pub const MAX_IMAGES: usize = bili::DYNAMIC_MAX_IMAGES;
/// 正文长度上限：与 `bili images` 同一份本地保护阈值（B 站文档未写死）。
pub const TEXT_MAX_CHARS: usize = bili::DYNAMIC_TEXT_MAX_CHARS;
/// 话题数量本地上限。正文自带话题与 `--tags` 的**合计**由 [`crate::tag_budget`] 硬门。
pub const MAX_TAGS: usize = 10;

const PUBLISH_ACTION: &str = "none";
const SCHEMA: &str = "bili-package/v1";
const PLACEHOLDER_TEXT: &str = "（请在此填写正文；本包不代写内容）";

const IMG_EXT: &[&str] = &["jpg", "jpeg", "png", "gif"];

/// 不可豁免的硬禁词：外链引流、联系方式、隐私坐标。与 kuaishou 包同思路，
/// 只留跨平台都成立的类别，不抄某个平台归档的特定地名。
const FORBIDDEN: &[&str] = &[
    "二维码",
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
pub struct BiliPackageOptions {
    pub src: PathBuf,
    pub out: PathBuf,
    /// 人/模型写好的正文文件。不填时不生成假正文，只留占位行。
    pub text_file: Option<String>,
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
    path.extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default()
}

/// 只扫顶层，按文件名排序——确定性是包能被复算的前提。
fn collect_assets(src: &Path) -> Result<Vec<PathBuf>, String> {
    let entries =
        fs::read_dir(src).map_err(|e| format!("读素材目录 {} 失败：{e}", src.display()))?;
    let mut paths = Vec::new();
    for entry in entries {
        let p = entry.map_err(|e| format!("遍历素材目录失败：{e}"))?.path();
        if p.is_file() && IMG_EXT.contains(&ext_of(&p).as_str()) {
            paths.push(p);
        }
    }
    paths.sort();
    Ok(paths)
}

fn sha256_file(path: &Path) -> Result<String, String> {
    let bytes = fs::read(path).map_err(|e| format!("读取 {} 失败：{e}", path.display()))?;
    Ok(format!("{:x}", Sha256::digest(&bytes)))
}

fn write_json(path: &Path, value: &Value) -> Result<(), String> {
    let text = serde_json::to_string_pretty(value).map_err(|e| format!("序列化失败：{e}"))?;
    fs::write(path, format!("{text}\n")).map_err(|e| format!("写 {} 失败：{e}", path.display()))
}

/// 读正文：显式文件必须存在且非空（空正文到了 `bili images` 也会被拒，提前报）。
/// 没给文件时写占位行，不替人编内容。
fn read_text(opts: &BiliPackageOptions) -> Result<(String, bool), String> {
    match &opts.text_file {
        Some(path) => {
            let raw = fs::read_to_string(path)
                .map_err(|e| format!("读取 --copy-file {path} 失败：{e}"))?;
            let trimmed = raw.trim().to_owned();
            if trimmed.is_empty() {
                return Err(format!("正文文件 {path} 为空：B 站图文动态必须有正文"));
            }
            Ok((trimmed, false))
        }
        None => Ok((PLACEHOLDER_TEXT.to_owned(), true)),
    }
}

/// B 站动态的话题写法是 `#tag#`，用空格分隔；正文和话题之间空一行。
fn build_text(body: &str, tags: &[String]) -> String {
    let mut out = body.trim().to_owned();
    if !tags.is_empty() {
        if !out.is_empty() {
            out.push_str("\n\n");
        }
        out.push_str(
            &tags
                .iter()
                .map(|t| format!("#{t}#"))
                .collect::<Vec<_>>()
                .join(" "),
        );
    }
    out
}

/// 广告法高危词段落：扫 `text.txt` 整段文案（正文 + 话题），只提示不翻 `passed`。
/// 发布侧 `bili images --execute` 对 `high-risk` 命中硬拒（见 `src/bili/image_post.rs`）。
fn copy_risk_block(copy: &str) -> Value {
    crate::copy_risk::json_block(&crate::copy_risk::scan_markdown(copy).hits)
}

fn review_checklist(ai_generated: bool, has_dates: bool) -> String {
    let mut out = String::from(
        "## 人工终审清单（发布前逐项打勾）\n\n\
         - [ ] 素材是我本人拍摄，或已取得授权\n\
         - [ ] 正文无二维码、外链、电话、坐标等引流/隐私信息\n\
         - [ ] 正文与话题和内容相符，没有蹭不相关热点\n",
    );
    if has_dates {
        out.push_str("- [ ] 正文里的日期我已逐条核实（程序无法判定真假）\n");
    }
    if ai_generated {
        out.push_str("- [ ] 内容含 AI 生成成分，发布时已勾选平台的 AI 声明\n");
    }
    out.push_str("- [ ] 发布后已到 B 站核对动态链接，再运行 mark-published 入账\n");
    out
}

/// README 全文：把大段格式串挪出 `build_package`，保住它的形态预算。
/// `first_asset` 是包里第一张的实际文件名（预压后可能是 `01.jpg`），示例命令要真实名。
fn readme_text(opts: &BiliPackageOptions, first_asset: &str, has_dates: bool) -> String {
    format!(
        "# B 站图文动态离线包\n\n\
         本包由 `moonpub package-all` 生成。**程序没有登录、没有上传、没有发布。**\n\n\
         ## 怎么用\n\n\
         1. 校对 `text.txt`（正文 + `#话题#`）和 `assets/` 里的图片（顺序按文件名 `01.<ext>`，最多 {MAX_IMAGES} 张）。\n\
         2. 预演或真发（`publish-all` 走 `bili images` 车道）：\n\n\
         ```bash\n\
         moonpub publish-all <article.md> --platforms bili --bili-package {out}\n\
         moonpub publish-all <article.md> --platforms bili --bili-package {out} --execute\n\
         ```\n\n\
         也可以直接调用单命令：\n\n\
         ```bash\n\
         moonpub bili images --text \"$(cat {out}/text.txt)\" --image {out}/assets/{first} --execute\n\
         ```\n\n\
         3. 发布后到 B 站核对动态链接，再记台账：\n\n\
         ```bash\n\
         moonpub mark-published <article.md> --platform bili --url <链接>\n\
         ```\n\n\
         {}\n\
         ## 程序守的边界\n\n\
         - 禁词（外链 / 联系方式 / 坐标）命中即 `passed=false`，不可豁免；\n\
         - 广告法高危词（`checks.json.copy_risk`）只提示、不翻 `passed`；`bili images --execute` 会在传图前重扫文案，命中 `high-risk` 就硬拒（`notice` 级只警告不拒）；\n\
         - 图片按 `bili images` 上传前的同一套判据校验（扩展名 / 魔数 / 结构可读）；EXIF/GPS 在上传前由 `bili images` 剥离；\n\
         - 超限（长边 >{UPLOAD_MAX_EDGE}px 或 >4MB）或带 EXIF 方向的图会先重编码压好再进包，产物恒 `.jpg`（逐张记在 `checks.json.prepped_images`）；GIF 不预压；\n\
         - 正文 {TEXT_MAX_CHARS} 字是本地保护阈值（B 站文档未写死），图片 {MAX_IMAGES} 张来自接口文档上限；\n\
         - `publish_action` 恒为 `none`，本包不代发。\n",
        review_checklist(opts.ai_generated, has_dates),
        out = opts.out.display(),
        first = first_asset,
    )
}

/// 素材落盘：先走上传前预压（超限/带 EXIF 方向才重编码、产物恒 `{NN}.jpg`），
/// 不触发则原样复制、一个字节不动。返回 manifest 素材段、预压记录，以及第一张
/// 的实际文件名（README 示例命令要用真实名）。
fn copy_assets(
    images: &[PathBuf],
    assets: &Path,
) -> Result<(Vec<Value>, Vec<Value>, String), String> {
    let mut manifest_assets = Vec::new();
    let mut prepped_images = Vec::new();
    let mut first_asset = String::new();
    for (i, src_img) in images.iter().enumerate() {
        let idx = i + 1;
        let prepped = prep_for_upload_if_needed(
            src_img,
            &assets.join(format!("{idx:02}.jpg")),
            UPLOAD_MAX_EDGE,
            UPLOAD_MAX_BYTES,
            UPLOAD_JPEG_QUALITY,
        )?;
        let name = match &prepped {
            Some((w, h)) => {
                prepped_images.push(json!({
                    "path": format!("assets/{idx:02}.jpg"),
                    "width": w,
                    "height": h,
                }));
                format!("{idx:02}.jpg")
            }
            None => {
                let name = format!("{idx:02}.{}", ext_of(src_img));
                fs::copy(src_img, assets.join(&name))
                    .map_err(|e| format!("复制 {} 失败：{e}", src_img.display()))?;
                name
            }
        };
        if i == 0 {
            first_asset.clone_from(&name);
        }
        manifest_assets.push(json!({
            "path": format!("assets/{name}"),
            "source": src_img.file_name().and_then(|n| n.to_str()).unwrap_or(""),
            "kind": "image",
            "sha256": sha256_file(&assets.join(&name))?,
        }));
    }
    Ok((manifest_assets, prepped_images, first_asset))
}

pub fn build_package(opts: &BiliPackageOptions) -> Result<Value, String> {
    if opts.max_images == 0 || opts.max_images > MAX_IMAGES {
        return Err(format!("--max-images 必须在 1..={MAX_IMAGES} 之间"));
    }
    let tags = normalize_tags(opts.tags.as_deref())?;
    let src = fs::canonicalize(&opts.src)
        .map_err(|e| format!("找不到素材目录 {}：{e}", opts.src.display()))?;
    let images = collect_assets(&src)?;
    if images.is_empty() {
        return Err(format!("{} 里没有 jpg/jpeg/png/gif 图片", src.display()));
    }
    if images.len() > opts.max_images {
        return Err(format!(
            "图片 {} 张，超过 --max-images={}；请拆包或调大上限",
            images.len(),
            opts.max_images
        ));
    }
    // 先把每张图过一遍上传前判据：坏图不该等传到 CDN 才被发现，也不该留下半个包。
    for src_img in &images {
        bili::validate_for_package(src_img)
            .map_err(|e| format!("图片 {} 未通过 B 站上传判据：{e}", src_img.display()))?;
    }
    let (body, text_is_placeholder) = read_text(opts)?;
    // 词表先于禁词门禁：同源文案在各平台只按词表分叉（见 src/copy_wordlist.rs）。
    let (text, copy_rewrites) = crate::copy_wordlist::apply(&build_text(&body, &tags));
    // 话题合计硬门：正文自带 #话题# 行与 --tags 追加行会叠加，只守 --tags 数量拦不住
    // （2027-01-01 快手真机打回「话题标签数量超过上限」同款坑，B 站同构防守）。
    let topics = crate::tag_budget::ensure_topic_budget(&text, MAX_TAGS, "B 站")?;
    let hits = forbidden_hits(&text);
    let dates = dates_in_copy(&text);
    let text_chars = text.chars().count();
    let text_within_local_limit = text_chars <= TEXT_MAX_CHARS;
    let passed = hits.is_empty() && text_within_local_limit;
    let copy_risk = copy_risk_block(&text);

    let out = &opts.out;
    let assets = out.join("assets");
    fs::create_dir_all(&assets).map_err(|e| format!("创建 {} 失败：{e}", assets.display()))?;

    let (manifest_assets, prepped_images, first_asset) = copy_assets(&images, &assets)?;

    fs::write(out.join("text.txt"), format!("{text}\n"))
        .map_err(|e| format!("写 text.txt 失败：{e}"))?;

    let checks = json!({
        "passed": passed,
        "forbidden_hits": hits,
        "forbidden_is_hard_gate": true,
        "copy_risk": copy_risk.clone(),
        "text_chars": text_chars,
        "text_within_local_limit": text_within_local_limit,
        "text_limit": TEXT_MAX_CHARS,
        "text_limit_source": "local_guard_not_bilibili_spec",
        "image_count": images.len(),
        "image_count_limit": MAX_IMAGES,
        "image_count_limit_source": "bilibili_dynamic_docs_max_9_images",
        "dates_need_human_review": dates,
        "topics": topics,
        "ai_declaration_required": opts.ai_generated,
        "text_is_placeholder": text_is_placeholder,
        "copy_wordlist": copy_rewrites,
        "prepped_images": prepped_images,
    });
    write_json(&out.join("checks.json"), &checks)?;

    let manifest = json!({
        "schema": SCHEMA,
        "platform": "bili",
        "publish_action": PUBLISH_ACTION,
        "generated_by": "moonpub package-all",
        "source_dir": src.to_string_lossy(),
        "asset_count": manifest_assets.len(),
        "assets": manifest_assets,
        "tags": tags,
        "text": "text.txt",
        "text_chars": text_chars,
        "checks": "checks.json",
    });
    write_json(&out.join("manifest.json"), &manifest)?;

    let readme = readme_text(opts, &first_asset, !dates.is_empty());
    fs::write(out.join("README.md"), readme).map_err(|e| format!("写 README.md 失败：{e}"))?;

    Ok(json!({
        "schema": SCHEMA,
        "output": out.to_string_lossy(),
        "asset_count": manifest_assets.len(),
        "image_count": images.len(),
        "text_chars": text_chars,
        "forbidden_hits": hits,
        "dates_need_human_review": dates,
        "ai_declaration_required": opts.ai_generated,
        "copy_risk": copy_risk,
        "copy_wordlist": copy_rewrites,
        "prepped_images": prepped_images,
        "overall_passed": passed,
        "publish_action": PUBLISH_ACTION,
    }))
}

/// `publish-all --bili-package <dir>` 读回来的执行载荷。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LoadedBiliPackage {
    pub(crate) text: String,
    pub(crate) images: Vec<PathBuf>,
    /// 合规包是否标记了 AI 生成内容（`checks.json.ai_declaration_required`）。
    /// 为真时 `--execute` 在传图之前硬拒（见 `src/app_syndicate.rs::bili_argv`）。
    pub(crate) ai_declaration_required: bool,
    /// `checks.json.copy_risk` 记录与重扫 `text.txt` 合并后的 `high-risk` 命中；
    /// 非空时 `--execute` 在传图之前硬拒（见 `src/app_syndicate.rs::bili_argv`）。
    pub(crate) copy_risk_high: Vec<bili::CopyRiskFinding>,
    assets_root: PathBuf,
}

impl LoadedBiliPackage {
    /// 消费侧二次校验：图片必须是包内 `assets/` 规范化后的绝对路径。
    pub(crate) fn images_contained(&self) -> bool {
        self.images
            .iter()
            .all(|path| path.is_absolute() && path.starts_with(&self.assets_root))
    }
}

/// 相对路径只认普通段，拒绝 `..` / 绝对路径——manifest 是包里的数据，不该把
/// 读取范围带出包目录。
fn is_safe_rel(rel: &str) -> bool {
    let path = Path::new(rel);
    !rel.is_empty()
        && !path.is_absolute()
        && path
            .components()
            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
}

fn load_manifest(package: &Path) -> Result<Value, String> {
    let manifest_path = package.join("manifest.json");
    let raw = fs::read_to_string(&manifest_path).map_err(|e| {
        format!(
            "找不到 B 站离线包 {}（{}）：{e}",
            package.display(),
            manifest_path.display()
        )
    })?;
    let manifest: Value = serde_json::from_str(&raw)
        .map_err(|e| format!("解析 {} 失败：{e}", manifest_path.display()))?;
    let schema = manifest.get("schema").and_then(Value::as_str).unwrap_or("");
    if schema != SCHEMA {
        return Err(format!(
            "{} 不是 B 站离线包：schema={schema:?}（期望 {SCHEMA:?}）",
            manifest_path.display()
        ));
    }
    let action = manifest
        .get("publish_action")
        .and_then(Value::as_str)
        .unwrap_or("");
    if action != PUBLISH_ACTION {
        return Err(format!(
            "{} 的 publish_action={action:?}，只接受 {PUBLISH_ACTION:?}（离线包绝不能声称已发布）",
            manifest_path.display()
        ));
    }
    Ok(manifest)
}

fn ensure_checks_passed(package: &Path) -> Result<Value, String> {
    let checks_path = package.join("checks.json");
    let checks_raw = fs::read_to_string(&checks_path)
        .map_err(|e| format!("读取 {} 失败：{e}", checks_path.display()))?;
    let checks: Value = serde_json::from_str(&checks_raw)
        .map_err(|e| format!("解析 {} 失败：{e}", checks_path.display()))?;
    if checks.get("passed").and_then(Value::as_bool) != Some(true) {
        return Err(format!(
            "{} 未通过检查（checks.passed != true），拒绝发布；请按 README.md 人工终审并重新打包",
            checks_path.display()
        ));
    }
    Ok(checks)
}

/// 收 `checks.json.copy_risk.hits` 的 `high-risk` 记录（旧包可能没有这一段），
/// 再独立重扫真正要发出的 `text.txt`，按 `word@origin` 去重合并。
/// 旧记录在重新打包前保守保留：改干净正文但没重打包时仍拦，重新打包才放行。
fn collect_copy_risk_high(checks: &Value, text: &str) -> Vec<bili::CopyRiskFinding> {
    let high = crate::copy_risk::Level::High.label();
    let mut findings: Vec<bili::CopyRiskFinding> = Vec::new();
    let recorded = checks["copy_risk"]["hits"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|h| h["level"].as_str() == Some(high))
        .filter_map(|h| {
            Some(bili::CopyRiskFinding {
                word: h["word"].as_str()?.to_owned(),
                origin: h["origin"].as_str().unwrap_or("?").to_owned(),
            })
        });
    for finding in recorded {
        if !findings.contains(&finding) {
            findings.push(finding);
        }
    }
    bili::collect_high_copy_risk(&mut findings, &crate::copy_risk::scan_markdown(text).hits);
    findings
}

fn load_package_text(
    package: &Path,
    manifest: &Value,
    package_root: &Path,
) -> Result<String, String> {
    let text_name = manifest
        .get("text")
        .and_then(Value::as_str)
        .unwrap_or("text.txt");
    if !is_safe_rel(text_name) {
        return Err(format!("B 站离线包正文路径不合法：{text_name:?}"));
    }
    let text_path = package.join(text_name);
    let text_canonical = fs::canonicalize(&text_path)
        .map_err(|e| format!("读取 {} 失败：{e}", text_path.display()))?;
    if !text_canonical.starts_with(package_root) {
        return Err(format!(
            "B 站离线包正文路径不合法：{text_name:?}（越出包目录）"
        ));
    }
    let text = fs::read_to_string(&text_canonical)
        .map_err(|e| format!("读取 {} 失败：{e}", text_path.display()))?
        .trim()
        .to_owned();
    if text.is_empty() {
        return Err(format!(
            "{} 为空：B 站图文动态必须有正文",
            text_path.display()
        ));
    }
    Ok(text)
}

fn collect_image_candidates(
    package: &Path,
    manifest: &Value,
) -> Result<Vec<(String, PathBuf)>, String> {
    let mut candidates = Vec::new();
    let assets = manifest
        .get("assets")
        .and_then(Value::as_array)
        .into_iter()
        .flatten();
    for asset in assets {
        if asset.get("kind").and_then(Value::as_str) != Some("image") {
            continue;
        }
        let Some(rel) = asset.get("path").and_then(Value::as_str) else {
            continue;
        };
        if !is_safe_rel(rel) {
            return Err(format!("B 站离线包图片路径不合法：{rel:?}"));
        }
        let mut components = Path::new(rel).components();
        let under_assets = matches!(
            components.next(),
            Some(Component::Normal(first)) if first == OsStr::new("assets")
        ) && components.next().is_some();
        if !under_assets {
            return Err(format!(
                "B 站离线包图片路径不合法：{rel:?}（必须位于 assets/ 下）"
            ));
        }
        let path = package.join(rel);
        if !path.is_file() {
            return Err(format!("B 站离线包缺图片 {}，请重新打包", path.display()));
        }
        candidates.push((rel.to_owned(), path));
    }
    if candidates.is_empty() {
        return Err(format!("B 站离线包 {} 没有登记任何图片", package.display()));
    }
    if candidates.len() > MAX_IMAGES {
        return Err(format!(
            "B 站离线包登记了 {} 张图，超过上限 {MAX_IMAGES}；请重新打包",
            candidates.len()
        ));
    }
    Ok(candidates)
}

fn resolve_contained_images(
    package: &Path,
    package_root: &Path,
    candidates: Vec<(String, PathBuf)>,
) -> Result<(Vec<PathBuf>, PathBuf), String> {
    let assets_dir = package.join("assets");
    let assets_root = fs::canonicalize(&assets_dir)
        .map_err(|e| format!("读取 B 站离线包素材目录 {} 失败：{e}", assets_dir.display()))?;
    if !assets_root.starts_with(package_root) {
        return Err(format!(
            "B 站离线包素材目录不合法：{}（越出包目录）",
            assets_dir.display()
        ));
    }
    let mut images = Vec::with_capacity(candidates.len());
    for (rel, path) in candidates {
        let canonical = fs::canonicalize(&path)
            .map_err(|e| format!("读取 B 站离线包图片 {} 失败：{e}", path.display()))?;
        if !canonical.starts_with(&assets_root) {
            return Err(format!(
                "B 站离线包图片路径不合法：{rel:?}（越出 assets/ 目录）"
            ));
        }
        images.push(canonical);
    }
    Ok((images, assets_root))
}

/// 读并校验一个 B 站离线包：schema、`publish_action == "none"`、`checks.passed`
/// 必须为 true、正文非空、至少 1 张且不超过 9 张图片。任一不成立都拒绝，不猜。
pub(crate) fn load_package(package: &Path) -> Result<LoadedBiliPackage, String> {
    let manifest = load_manifest(package)?;
    let checks = ensure_checks_passed(package)?;
    let package_root = fs::canonicalize(package)
        .map_err(|e| format!("读取 B 站离线包目录 {} 失败：{e}", package.display()))?;
    let text = load_package_text(package, &manifest, &package_root)?;
    let ai_declaration_required = checks["ai_declaration_required"].as_bool().unwrap_or(false);
    let copy_risk_high = collect_copy_risk_high(&checks, &text);
    let candidates = collect_image_candidates(package, &manifest)?;
    let (images, assets_root) = resolve_contained_images(package, &package_root, candidates)?;
    Ok(LoadedBiliPackage {
        text,
        images,
        ai_declaration_required,
        copy_risk_high,
        assets_root,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_helpers::temp_root;

    fn opts(src: &Path, out: &Path) -> BiliPackageOptions {
        BiliPackageOptions {
            src: src.to_owned(),
            out: out.to_owned(),
            text_file: None,
            tags: None,
            max_images: MAX_IMAGES,
            ai_generated: false,
        }
    }

    fn write_png(path: &Path) {
        let img = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
            2,
            2,
            image::Rgb([10, 20, 30]),
        ));
        img.save(path).unwrap();
    }

    #[test]
    fn normalize_tags_strips_hash_dedups_and_rejects_junk() {
        assert_eq!(
            normalize_tags(Some("  #读书笔记 | 毛姆|读书笔记 |  ")).unwrap(),
            vec!["读书笔记".to_owned(), "毛姆".to_owned()]
        );
        assert!(normalize_tags(Some("有 空格")).is_err());
        assert!(normalize_tags(Some(&"长".repeat(21))).is_err());
        let many = (1..=MAX_TAGS + 1)
            .map(|i| format!("t{i}"))
            .collect::<Vec<_>>()
            .join("|");
        assert!(normalize_tags(Some(&many)).is_err());
        assert!(normalize_tags(None).unwrap().is_empty());
    }

    #[test]
    fn forbidden_hits_are_case_insensitive_and_never_waived() {
        let hits = forbidden_hits("看主页 HTTPS://example.com 或扫二维码，电话 13800000000");
        assert!(hits.iter().any(|h| h == "https://"));
        assert!(hits.iter().any(|h| h == "二维码"));
        assert!(hits.iter().any(|h| h == "电话"));
        assert!(forbidden_hits("今天读完一本书，记录三点想法。").is_empty());
    }

    #[test]
    fn bare_domains_are_blocked_in_copy() {
        let hits = forbidden_hits("源码与 Release：github.com/qiaopengjun5162/ferry");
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
        assert!(forbidden_hits("版本 3.14, 2.71").is_empty());
        assert!(forbidden_hits("编号 999.1234,116.4074").is_empty());
        assert!(forbidden_hits("编号 91.1234,116.4074").is_empty());
        assert!(forbidden_hits("编号 39.9042,181.4074").is_empty());
        assert!(forbidden_hits("坐标 39.9042").iter().any(|h| h == "坐标"));
        assert!(forbidden_hits("纬度 39.9042").iter().any(|h| h == "纬度"));
        assert!(forbidden_hits("经度 116.4074").iter().any(|h| h == "经度"));
    }

    #[test]
    fn dates_are_flagged_not_judged() {
        let found = dates_in_copy("2026-12-14 和 2025年3月2日 都出现了");
        assert!(found.contains(&"2026-12-14".to_owned()));
        assert!(found.iter().any(|d| d.contains("2025年3月2日")));
        assert!(dates_in_copy("没有日期").is_empty());
    }

    #[test]
    fn package_is_offline_and_never_claims_published() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("bili-pkg")?;
        let src = root.join("src");
        let out = root.join("out");
        fs::create_dir_all(&src)?;
        write_png(&src.join("01.png"));
        fs::write(src.join("note.txt"), "随便写点东西")?;
        let body = root.join("body.txt");
        fs::write(&body, " 今天读完一本书，记录三点想法。\n")?;

        let mut o = opts(&src, &out);
        o.text_file = Some(body.to_string_lossy().into_owned());
        o.tags = Some("读书笔记|毛姆".to_owned());
        o.ai_generated = true;
        let result = build_package(&o)?;

        assert_eq!(result["publish_action"], "none");
        assert_eq!(result["overall_passed"], true);
        assert_eq!(result["asset_count"], 1);
        assert_eq!(result["image_count"], 1);
        let manifest: Value =
            serde_json::from_str(&fs::read_to_string(out.join("manifest.json"))?)?;
        assert_eq!(manifest["schema"], "bili-package/v1");
        assert_eq!(manifest["publish_action"], "none");
        assert_eq!(manifest["assets"][0]["kind"], "image");
        assert_eq!(manifest["assets"][0]["path"], "assets/01.png");
        assert!(out.join("assets/01.png").exists());
        let checks: Value = serde_json::from_str(&fs::read_to_string(out.join("checks.json"))?)?;
        assert_eq!(checks["passed"], true);
        assert_eq!(checks["text_limit"], TEXT_MAX_CHARS);
        assert_eq!(checks["text_limit_source"], "local_guard_not_bilibili_spec");
        assert_eq!(checks["image_count_limit"], MAX_IMAGES);
        assert_eq!(
            checks["image_count_limit_source"],
            "bilibili_dynamic_docs_max_9_images"
        );
        assert_eq!(checks["ai_declaration_required"], true);
        assert_eq!(checks["text_is_placeholder"], false);
        let text = fs::read_to_string(out.join("text.txt"))?;
        assert!(text.contains("今天读完一本书，记录三点想法。"));
        assert!(text.contains("#读书笔记# #毛姆#"), "{text}");
        let readme = fs::read_to_string(out.join("README.md"))?;
        assert!(readme.contains("AI 声明"));
        assert!(readme.contains("--bili-package"));
        assert!(readme.contains("mark-published"));
        fs::remove_dir_all(root)?;
        Ok(())
    }

    /// 2027-01-01 B 站 413 教训的包内侧：超限图进包前先预压，产物恒 `01.jpg`，
    /// `checks.json.prepped_images` 留痕，README 示例命令用真实文件名。
    #[test]
    fn oversized_image_is_prepped_at_package_time_and_recorded()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("bili-prep")?;
        let src = root.join("src");
        let out = root.join("out");
        fs::create_dir_all(&src)?;
        image::DynamicImage::new_rgb8(2200, 1000)
            .save_with_format(src.join("big.png"), image::ImageFormat::Png)?;
        build_package(&opts(&src, &out))?;
        assert!(out.join("assets/01.jpg").exists(), "预压产物恒 jpg");
        assert!(!out.join("assets/01.png").exists());
        let checks: Value = serde_json::from_str(&fs::read_to_string(out.join("checks.json"))?)?;
        let prepped = checks["prepped_images"].as_array().expect("数组");
        assert_eq!(prepped.len(), 1, "{checks}");
        assert_eq!(prepped[0]["path"], "assets/01.jpg");
        assert_eq!(prepped[0]["width"], 2000, "长边压到预算内");
        let manifest: Value =
            serde_json::from_str(&fs::read_to_string(out.join("manifest.json"))?)?;
        assert_eq!(manifest["assets"][0]["path"], "assets/01.jpg");
        let readme = fs::read_to_string(out.join("README.md"))?;
        assert!(
            readme.contains("assets/01.jpg"),
            "示例命令要真实名：{readme}"
        );
        fs::remove_dir_all(root)?;
        Ok(())
    }

    /// 干净小图不预压：一个字节不动、原扩展名保留，`prepped_images` 为空。
    #[test]
    fn clean_small_image_is_copied_without_prep() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("bili-no-prep")?;
        let src = root.join("src");
        let out = root.join("out");
        fs::create_dir_all(&src)?;
        write_png(&src.join("01.png"));
        build_package(&opts(&src, &out))?;
        assert!(out.join("assets/01.png").exists());
        assert!(!out.join("assets/01.jpg").exists());
        let checks: Value = serde_json::from_str(&fs::read_to_string(out.join("checks.json"))?)?;
        assert!(
            checks["prepped_images"]
                .as_array()
                .is_some_and(|v| v.is_empty()),
            "{checks}"
        );
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn missing_text_file_leaves_placeholder_flagged_in_checks()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("bili-placeholder")?;
        let src = root.join("src");
        let out = root.join("out");
        fs::create_dir_all(&src)?;
        write_png(&src.join("01.png"));
        let result = build_package(&opts(&src, &out))?;
        assert_eq!(result["overall_passed"], true);
        let checks: Value = serde_json::from_str(&fs::read_to_string(out.join("checks.json"))?)?;
        assert_eq!(checks["text_is_placeholder"], true);
        let text = fs::read_to_string(out.join("text.txt"))?;
        assert!(text.contains(PLACEHOLDER_TEXT), "{text}");
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn empty_text_file_is_rejected() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("bili-empty-text")?;
        let src = root.join("src");
        fs::create_dir_all(&src)?;
        write_png(&src.join("01.png"));
        let body = root.join("body.txt");
        fs::write(&body, "  \n ")?;
        let mut o = opts(&src, &root.join("out"));
        o.text_file = Some(body.to_string_lossy().into_owned());
        let err = build_package(&o).unwrap_err();
        assert!(err.contains("为空"), "{err}");
        assert!(!root.join("out").exists(), "拒绝时不该留下半个包");
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn rejects_empty_oversized_and_bad_inputs() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("bili-limits")?;
        let src = root.join("src");
        fs::create_dir_all(&src)?;
        let out = root.join("out");
        let mut o = opts(&src, &out);
        assert!(build_package(&o).is_err(), "空目录必须拒绝");
        o.max_images = 0;
        assert!(build_package(&o).is_err());
        o.max_images = MAX_IMAGES + 1;
        assert!(build_package(&o).is_err());

        // 超过 max_images：造 2 张图、上限 1。
        write_png(&src.join("01.png"));
        write_png(&src.join("02.png"));
        let mut o = opts(&src, &out);
        o.max_images = 1;
        let err = build_package(&o).unwrap_err();
        assert!(err.contains("超过 --max-images=1"), "{err}");

        // 假图片（字节不是图片）按 bili images 同款判据拒掉，且不留下包。
        let bad_src = root.join("bad");
        fs::create_dir_all(&bad_src)?;
        fs::write(bad_src.join("01.png"), "not an image")?;
        let err = build_package(&opts(&bad_src, &root.join("bad-out"))).unwrap_err();
        assert!(err.contains("未通过 B 站上传判据"), "{err}");
        assert!(!root.join("bad-out").exists());
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn copy_risk_warns_without_blocking_the_package() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("bili-risk")?;
        let src = root.join("src");
        let out = root.join("out");
        fs::create_dir_all(&src)?;
        write_png(&src.join("01.png"));
        let body = root.join("body.txt");
        fs::write(&body, "行业第一的方案，最佳推荐")?;
        let mut o = opts(&src, &out);
        o.text_file = Some(body.to_string_lossy().into_owned());
        let report = build_package(&o)?;
        assert_eq!(report["overall_passed"], true, "copy_risk 命中不能让包变红");
        assert_eq!(report["copy_risk"]["blocking"], false);
        let checks: Value = serde_json::from_str(&fs::read_to_string(out.join("checks.json"))?)?;
        assert_eq!(checks["passed"], true, "checks.passed 不因 copy_risk 翻转");
        let risk = &checks["copy_risk"];
        assert_eq!(risk["blocking"], false, "{risk}");
        let hits = risk["hits"].as_array().expect("hits 必须是数组");
        let words: Vec<&str> = hits.iter().filter_map(|h| h["word"].as_str()).collect();
        assert!(
            words.contains(&"第一") && words.contains(&"最佳"),
            "{words:?}"
        );
        assert!(hits.iter().all(|h| h["level"] == "high-risk"), "{risk}");
        let readme = fs::read_to_string(out.join("README.md"))?;
        assert!(readme.contains("广告法高危词"), "{readme}");
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn load_package_merges_recorded_and_rescanned_copy_risk()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("bili-load-risk")?;
        let src = root.join("src");
        let out = root.join("out");
        fs::create_dir_all(&src)?;
        write_png(&src.join("01.png"));
        let body = root.join("body.txt");
        fs::write(&body, "正文一段。\n")?;
        let mut o = opts(&src, &out);
        o.text_file = Some(body.to_string_lossy().into_owned());
        build_package(&o)?;

        // 打包后改写 text.txt：重扫当场抓出来。
        fs::write(out.join("text.txt"), "行业第一的方案。\n")?;
        let loaded = load_package(&out)?;
        assert_eq!(
            loaded.copy_risk_high,
            vec![bili::CopyRiskFinding {
                word: "第一".to_owned(),
                origin: "body:L1".to_owned(),
            }]
        );

        // 旧包（checks.json 没有 copy_risk 段）也能靠重扫拦得住。
        let mut checks: Value =
            serde_json::from_str(&fs::read_to_string(out.join("checks.json"))?)?;
        checks.as_object_mut().unwrap().remove("copy_risk");
        fs::write(out.join("checks.json"), checks.to_string())?;
        let loaded = load_package(&out)?;
        assert_eq!(
            loaded.copy_risk_high.len(),
            1,
            "缺 copy_risk 段的旧包也要重扫"
        );

        // 打包记录有 high-risk、正文已改干净：重新打包前保守保留；notice 不进硬拒名单。
        checks["copy_risk"] = json!({
            "blocking": false,
            "hits": [
                {"rule_id": "ranking", "level": "high-risk", "word": "第一", "origin": "body:L1"},
                {"rule_id": "absolute-soft", "level": "notice", "word": "最好", "origin": "body:L1"},
            ],
        });
        fs::write(out.join("checks.json"), checks.to_string())?;
        fs::write(out.join("text.txt"), "干净的正文。\n")?;
        let loaded = load_package(&out)?;
        assert_eq!(
            loaded.copy_risk_high.len(),
            1,
            "旧记录在重新打包前保守保留：{:?}",
            loaded.copy_risk_high
        );
        assert!(loaded.copy_risk_high.iter().all(|f| f.word != "最好"));

        // 重新打包清掉旧记录、正文也干净 → 放行。
        checks["copy_risk"] = json!({"blocking": false, "hits": []});
        fs::write(out.join("checks.json"), checks.to_string())?;
        let loaded = load_package(&out)?;
        assert!(
            loaded.copy_risk_high.is_empty(),
            "重新打包后放行：{:?}",
            loaded.copy_risk_high
        );
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn load_package_reads_ai_declaration_required_from_checks()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("bili-load-ai")?;
        let src = root.join("src");
        let out = root.join("out");
        fs::create_dir_all(&src)?;
        write_png(&src.join("01.png"));
        let body = root.join("body.txt");
        fs::write(&body, "正文一段。\n")?;
        let mut o = opts(&src, &out);
        o.text_file = Some(body.to_string_lossy().into_owned());
        o.ai_generated = true;
        build_package(&o)?;
        let checks_value: Value =
            serde_json::from_str(&fs::read_to_string(out.join("checks.json"))?)?;
        assert_eq!(checks_value["ai_declaration_required"], true);
        assert!(load_package(&out)?.ai_declaration_required);

        // 旧包（checks.json 没有该字段）按未声明处理，不误拒。
        let mut checks = checks_value;
        checks
            .as_object_mut()
            .unwrap()
            .remove("ai_declaration_required");
        fs::write(out.join("checks.json"), checks.to_string())?;
        assert!(!load_package(&out)?.ai_declaration_required);

        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn forbidden_copy_fails_checks_but_still_writes_reviewable_package()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("bili-forbidden")?;
        let src = root.join("src");
        let out = root.join("out");
        fs::create_dir_all(&src)?;
        write_png(&src.join("01.png"));
        let body = root.join("body.txt");
        fs::write(&body, "扫码加我")?;
        let mut o = opts(&src, &out);
        o.text_file = Some(body.to_string_lossy().into_owned());
        let result = build_package(&o)?;
        assert_eq!(result["overall_passed"], false);
        let checks: Value = serde_json::from_str(&fs::read_to_string(out.join("checks.json"))?)?;
        assert_eq!(checks["passed"], false);
        assert_eq!(checks["forbidden_is_hard_gate"], true);
        let manifest = fs::read_to_string(out.join("manifest.json"))?;
        assert!(manifest.contains(r#""publish_action": "none""#));
        assert!(!manifest.contains("published"));
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn coordinate_numbers_fail_checks_without_leaking_the_numbers()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("bili-coordinate")?;
        let src = root.join("src");
        let out = root.join("out");
        fs::create_dir_all(&src)?;
        write_png(&src.join("01.png"));
        let body = root.join("body.txt");
        fs::write(&body, "位置 39.9042,116.4074")?;
        let mut o = opts(&src, &out);
        o.text_file = Some(body.to_string_lossy().into_owned());
        let result = build_package(&o)?;
        assert_eq!(result["overall_passed"], false);
        let raw = fs::read_to_string(out.join("checks.json"))?;
        let checks: Value = serde_json::from_str(&raw)?;
        let hits = checks["forbidden_hits"].as_array().unwrap();
        assert!(hits.iter().any(|h| h == COORDINATE_NUMBERS_HIT), "{hits:?}");
        assert!(!raw.contains("39.9042"), "精确坐标不许写进 checks");
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn overlong_text_fails_checks_but_writes_package() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("bili-overlong")?;
        let src = root.join("src");
        let out = root.join("out");
        fs::create_dir_all(&src)?;
        write_png(&src.join("01.png"));
        let body = root.join("body.txt");
        fs::write(&body, "字".repeat(TEXT_MAX_CHARS + 1))?;
        let mut o = opts(&src, &out);
        o.text_file = Some(body.to_string_lossy().into_owned());
        let result = build_package(&o)?;
        assert_eq!(result["overall_passed"], false);
        let checks: Value = serde_json::from_str(&fs::read_to_string(out.join("checks.json"))?)?;
        assert_eq!(checks["text_within_local_limit"], false);
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn load_package_accepts_a_built_package_and_rejects_tampering()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("bili-load")?;
        let src = root.join("src");
        let out = root.join("out");
        fs::create_dir_all(&src)?;
        write_png(&src.join("01.png"));
        write_png(&src.join("02.png"));
        let body = root.join("body.txt");
        fs::write(&body, "正文一段。\n")?;
        let mut o = opts(&src, &out);
        o.text_file = Some(body.to_string_lossy().into_owned());
        o.tags = Some("工具".to_owned());
        build_package(&o)?;

        let loaded = load_package(&out)?;
        assert!(loaded.images_contained());
        assert_eq!(loaded.text, "正文一段。\n\n#工具#");
        assert_eq!(loaded.images.len(), 2);
        assert!(loaded.images[0].is_absolute());
        assert!(loaded.images[0].ends_with("assets/01.png"));
        assert!(loaded.images[1].ends_with("assets/02.png"));

        // 缺 manifest
        assert!(
            load_package(&root.join("missing"))
                .unwrap_err()
                .contains("找不到 B 站离线包")
        );

        // 错 schema
        let bad_schema = root.join("bad-schema");
        copy_dir(&out, &bad_schema)?;
        let mut manifest: Value =
            serde_json::from_str(&fs::read_to_string(bad_schema.join("manifest.json"))?)?;
        manifest["schema"] = json!("douyin-package/v1");
        fs::write(bad_schema.join("manifest.json"), manifest.to_string())?;
        assert!(
            load_package(&bad_schema)
                .unwrap_err()
                .contains("不是 B 站离线包")
        );

        // publish_action 被改
        let bad_action = root.join("bad-action");
        copy_dir(&out, &bad_action)?;
        let mut manifest: Value =
            serde_json::from_str(&fs::read_to_string(bad_action.join("manifest.json"))?)?;
        manifest["publish_action"] = json!("published");
        fs::write(bad_action.join("manifest.json"), manifest.to_string())?;
        assert!(
            load_package(&bad_action)
                .unwrap_err()
                .contains("publish_action")
        );

        // checks 未通过
        let failed_checks = root.join("failed-checks");
        copy_dir(&out, &failed_checks)?;
        let mut checks: Value =
            serde_json::from_str(&fs::read_to_string(failed_checks.join("checks.json"))?)?;
        checks["passed"] = json!(false);
        fs::write(failed_checks.join("checks.json"), checks.to_string())?;
        assert!(
            load_package(&failed_checks)
                .unwrap_err()
                .contains("未通过检查")
        );

        // 缺 checks
        let no_checks = root.join("no-checks");
        copy_dir(&out, &no_checks)?;
        fs::remove_file(no_checks.join("checks.json"))?;
        assert!(load_package(&no_checks).unwrap_err().contains("读取"));

        // 空正文
        let empty_text = root.join("empty-text");
        copy_dir(&out, &empty_text)?;
        fs::write(empty_text.join("text.txt"), "  \n")?;
        assert!(load_package(&empty_text).unwrap_err().contains("为空"));

        // 缺图片
        let missing_img = root.join("missing-img");
        copy_dir(&out, &missing_img)?;
        fs::remove_file(missing_img.join("assets/01.png"))?;
        assert!(load_package(&missing_img).unwrap_err().contains("缺图片"));

        // 无图片
        let no_img = root.join("no-img");
        copy_dir(&out, &no_img)?;
        let mut manifest: Value =
            serde_json::from_str(&fs::read_to_string(no_img.join("manifest.json"))?)?;
        manifest["assets"] = json!([]);
        fs::write(no_img.join("manifest.json"), manifest.to_string())?;
        assert!(
            load_package(&no_img)
                .unwrap_err()
                .contains("没有登记任何图片")
        );

        // 路径穿越
        let traversal = root.join("traversal");
        copy_dir(&out, &traversal)?;
        let mut manifest: Value =
            serde_json::from_str(&fs::read_to_string(traversal.join("manifest.json"))?)?;
        manifest["text"] = json!("../text.txt");
        fs::write(traversal.join("manifest.json"), manifest.to_string())?;
        assert!(load_package(&traversal).unwrap_err().contains("不合法"));

        // 图片必须位于 assets/ 下，绝对路径与 assets/ 外的相对路径都拒绝。
        let bad_rel = root.join("bad-img-rel");
        copy_dir(&out, &bad_rel)?;
        let mut manifest: Value =
            serde_json::from_str(&fs::read_to_string(bad_rel.join("manifest.json"))?)?;
        manifest["assets"][0]["path"] = json!("text.txt");
        fs::write(bad_rel.join("manifest.json"), manifest.to_string())?;
        let err = load_package(&bad_rel).unwrap_err();
        assert!(err.contains("不合法") && err.contains("assets"), "{err}");
        manifest["assets"][0]["path"] = json!("/etc/passwd");
        fs::write(bad_rel.join("manifest.json"), manifest.to_string())?;
        assert!(load_package(&bad_rel).unwrap_err().contains("不合法"));

        #[cfg(unix)]
        {
            let outside = root.join("outside.png");
            write_png(&outside);
            let escaped_img = root.join("escaped-img");
            copy_dir(&out, &escaped_img)?;
            fs::remove_file(escaped_img.join("assets/01.png"))?;
            std::os::unix::fs::symlink(&outside, escaped_img.join("assets/01.png"))?;
            let err = load_package(&escaped_img).unwrap_err();
            assert!(err.contains("越出 assets/"), "{err}");

            let escaped_text = root.join("escaped-text");
            copy_dir(&out, &escaped_text)?;
            fs::remove_file(escaped_text.join("text.txt"))?;
            std::os::unix::fs::symlink(&outside, escaped_text.join("text.txt"))?;
            let err = load_package(&escaped_text).unwrap_err();
            assert!(err.contains("越出包目录"), "{err}");
        }

        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn load_package_rejects_more_than_the_image_cap() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("bili-load-cap")?;
        let out = root.join("out");
        fs::create_dir_all(out.join("assets"))?;
        write_png(&out.join("assets/01.png"));
        fs::write(out.join("text.txt"), "正文")?;
        fs::write(out.join("checks.json"), r#"{"passed": true}"#)?;
        let many: Vec<Value> = (1..=MAX_IMAGES + 1)
            .map(|i| json!({"path": format!("assets/{i:02}.png"), "kind": "image"}))
            .collect();
        fs::write(
            out.join("manifest.json"),
            json!({
                "schema": SCHEMA,
                "publish_action": "none",
                "text": "text.txt",
                "assets": many,
            })
            .to_string(),
        )?;
        let err = load_package(&out).unwrap_err();
        // 缺文件先被拦（只有 01.png 存在），把文件补齐后才会走到张数上限。
        assert!(err.contains("缺图片") || err.contains("超过上限"), "{err}");
        for i in 2..=MAX_IMAGES + 1 {
            fs::copy(
                out.join("assets/01.png"),
                out.join(format!("assets/{i:02}.png")),
            )?;
        }
        let err = load_package(&out).unwrap_err();
        assert!(err.contains("超过上限"), "{err}");
        fs::remove_dir_all(root)?;
        Ok(())
    }

    fn copy_dir(src: &Path, dst: &Path) -> Result<(), Box<dyn std::error::Error>> {
        for entry in fs::read_dir(src)? {
            let entry = entry?;
            let path = entry.path();
            let target = dst.join(entry.file_name());
            if path.is_dir() {
                fs::create_dir_all(&target)?;
                copy_dir(&path, &target)?;
            } else {
                fs::create_dir_all(dst)?;
                fs::copy(&path, &target)?;
            }
        }
        Ok(())
    }
}
