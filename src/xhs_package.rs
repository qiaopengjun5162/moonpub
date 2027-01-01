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
//! 图源有两种：默认的 `--src <归档>/assets`（照片），和 `--cards <目录>`
//! （`moonpub cards --png` 产出的竖版卡片）。后者没有快门时间，所以走独立的正文
//! 模板与日期事实源（卡片只能复述文章里已有的日期，不能新造）。
//!
//! 禁词表是子串匹配，分不清「微信官方编辑器」这个产品名和「加微信」这句导流。
//! 前者对本项目的内容域（公众号工具）是常态，每次误伤都要人打开 checks.json 反推，
//! 所以给出 `--allow-terms`：豁免只对本包生效、写进 checks.json 与 compliance.json
//! 留痕，且隐私/联系方式/坐标一类事实泄露词不许豁免（见 `NOT_WAIVABLE`）。
//!
//! 语义判断（看图起名、选标签、选照片、终审）仍留给人/模型；本模块只守边界。

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::article::parse_frontmatter;
use crate::bare_domains::bare_domain_hits;
use crate::image_frame::{self, Fit, Frame};
use crate::xhs::title_len;

/// 小红书单篇图文上限（平台硬限制）。与 `xhs::MAX_IMAGES` 同值，但这里是**打包期**
/// 的分篇参数，放一份常量避免打包器反向依赖发布器的私有常量。
pub const MAX_IMAGES: usize = 18;
/// 标题预算 20 字（`xhs::title_len` 的尺子）。
const TITLE_LIMIT: usize = 20;
/// 小红书图文的竖版画框与 JPEG 质量。重编码判据本身在 [`crate::image_frame`]，
/// 这里只留「小红书选的是哪个框」这一个平台事实。
const FRAME: Frame = Frame {
    width: 1080,
    height: 1440,
};
const JPEG_QUALITY: u8 = 88;
const NAMES_PER_LINE: usize = 5;

/// 正文/标签里绕不过的词。最早抄自用户级 Python skill 脚本 `xhs_package.py::FORBIDDEN`，
/// 但自 `--allow-terms` 起来 Rust 已是唯一真源（Python 脚本没有豁免层），
/// 两边不一致时以这里为准。
/// 命中即 `checks.json.passed = false`，除非被本包的 `--allow-terms` 豁免。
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

/// `--allow-terms` 也救不了的子集：这些命中不是「语境判断」，而是事实泄露或
/// 明确的站外导流动作，豁免等于把红线删掉。
/// 判据：能不能给出一个不含导流含义的合法主题名。「微信」「公众号」「二维码」
/// 可以是文章讲的对象；「扫码」「加我」「+86」「经纬度」在任何语境里都是动作或隐私。
const NOT_WAIVABLE: &[&str] = &[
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
/// 视频素材格式（小红书视频笔记，2026-12-18 新增）。
const VIDEO_EXT: &[&str] = &[".mp4", ".mov"];

const TIME_LABEL_FILE: &str = "文件时间（非拍摄时间）";
const TIME_LABEL_SHOT: &str = "拍摄时间";
const HAN_YEAR: &[u8] = "年".as_bytes();
const HAN_MONTH: &[u8] = "月".as_bytes();
const HAN_DAY: &[u8] = "日".as_bytes();

/// 面向用户的 `--fit` 说明文案。画框尺寸从 `FRAME` 拼出来，而不是在这里再抄一份
/// 数字：`FRAME` 改了而文案没改，用户看到的就是假承诺。文案本身归平台层，
/// 底座不知道也不该知道小红书对外承诺的是哪个尺寸。
fn fit_spec(fit: Fit) -> String {
    let frame = FRAME.label();
    match fit {
        Fit::Keep => format!("等比缩放到 {frame} 以内，不裁剪不加边（默认）"),
        Fit::Fill => format!("裁切填满 {frame}"),
        Fit::Pad => format!("等比缩放后用纯色填满 {frame}（会出现色带）"),
    }
}

#[derive(Debug, Clone)]
pub struct XhsPackageOptions {
    pub src: PathBuf,
    pub out: PathBuf,
    pub article: Option<String>,
    pub titles: Option<String>,
    /// 未指定时：照片模式用「照片」，卡片模式用 manifest.json 里的文章标题
    /// （给一篇知识卡片贴「照片」是错误的媒介名）。
    pub title_base: Option<String>,
    /// 自定义正文文件：语义文案由人/模型撰写，但仍经过日期/禁词守卫。
    /// 未指定时用 facts-only 模板正文（默认行为不变）。
    pub copy_file: Option<String>,
    pub tags: Option<String>,
    pub fit: String,
    pub max_images: usize,
    pub bg: String,
    /// `moonpub cards --png` 的卡片目录。给定时图源改从这里取，不再要求
    /// `src/assets`；`src` 仍用来读 `--article` 的正文事实。
    pub cards: Option<PathBuf>,
    /// 从禁词扫描里豁免的词（`|` 分隔）。只影响本包，且命中会原样写进
    /// `checks.json.allowed_terms` / `compliance.json.allowed_terms` 留痕。
    pub allow_terms: Option<String>,
    /// 内容是否含 AI 生成成分。为真时写进 `compliance.json.ai_generated` 与
    /// `checks.json.ai_declaration_required`，README 强制提示发布时勾选平台 AI 声明；
    /// 发布侧据此拒绝 `--execute` 自动发布（平台治理公告禁止 AI 生成内容自动发布）。
    pub ai_generated: bool,
    /// 文案命中拉新诱导措辞时，用户是否已显式确认承担平台拦截风险。
    /// 为真时 `compliance.json.pitfall_precheck.inducement_confirmed` 记 true，
    /// 对应错误转成警告保留进确认包；默认 false，小红书诱导文案按错误拦。
    pub inducement_confirmed: bool,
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

/// 命中禁词（已按 `--allow-terms` 豁免的除外）。比较一律走 lowercase，
/// 因为表里有 `weixin` / `GPS` 这种大小写混排的条目。
/// 豁免只抹掉精确命中的那一条：豁免「微信扫码」不会顺手把「扫码」也抹掉，
/// 「扫码」仍在表里独立命中，所以不存在「用一个长词盖掉多个红线」的绕过。
pub(crate) fn forbidden_hits(text: &str, waived: &[String]) -> Vec<String> {
    let lower = text.to_lowercase();
    let mut hits: Vec<String> = FORBIDDEN
        .iter()
        .filter(|t| !is_waived(t, waived))
        .filter(|t| lower.contains(&t.to_lowercase()))
        .map(|t| (*t).to_owned())
        .collect();
    // 裸域名（`incompetech.com`、`github.com/...`）与带协议头的 URL 同属站外导流，
    // 不可用 --allow-terms 豁免（与 `http://` / `www.` 同一档）。
    hits.extend(bare_domain_hits(text));
    hits
}

fn is_waived(term: &str, waived: &[String]) -> bool {
    let t = term.to_lowercase();
    waived.iter().any(|w| w.to_lowercase() == t)
}

/// 发布侧重扫从包内 JSON 读出的 `allowed_terms` 时过滤掉不可豁免词：
/// `NOT_WAIVABLE` 原本只在 CLI 入口 `parse_allow_terms` 拦，磁盘上的 `checks.json`
/// 若被手工塞入「扫码」不能信。
pub(crate) fn filter_waivable_terms(terms: Vec<String>) -> Vec<String> {
    terms
        .into_iter()
        .filter(|t| !NOT_WAIVABLE.iter().any(|n| n.eq_ignore_ascii_case(t)))
        .collect()
}

/// 解析并校验 `--allow-terms`。豁免是人的判断，但判断范围有限：隐私与
/// 联系方式类禁词不许豁免（见 `NOT_WAIVABLE`），否则一次手滑就把合规红线删了。
fn parse_allow_terms(raw: Option<&str>) -> Result<Vec<String>, String> {
    let Some(raw) = raw.filter(|s| !s.trim().is_empty()) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for term in raw.split('|').map(str::trim).filter(|t| !t.is_empty()) {
        if NOT_WAIVABLE
            .iter()
            .any(|bad| term.to_lowercase() == bad.to_lowercase())
        {
            return Err(format!(
                "--allow-terms 里的 {term:?} 属于隐私/联系方式类禁词，不能豁免：它不是语境判断，命中就是事实泄露或站外导流"
            ));
        }
        out.push(term.to_owned());
    }
    if out.is_empty() {
        return Err("--allow-terms 给了但没有有效词条".to_owned());
    }
    Ok(out)
}

fn dedup_reasons(items: impl Iterator<Item = String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for it in items {
        if !out.contains(&it) {
            out.push(it);
        }
    }
    out
}

/// 小红书文案的踩坑预检：话题校验已在 [`normalize_tags`] 做过，这里只扫
/// 标题+正文里的拉新诱导措辞；错误与警告原样回传给调用方落进确认包。
fn run_pitfall_precheck(
    title: &str,
    body: &str,
    inducement_confirmed: bool,
) -> crate::pitfall_precheck::PitfallPrecheckReport {
    crate::pitfall_precheck::precheck(&crate::pitfall_precheck::PitfallPrecheckInput {
        platform: crate::pitfall_precheck::PitfallPlatform::Xiaohongshu,
        tags_raw: None,
        copy: format!("{title}\n{body}"),
        inducement_confirmed,
    })
}

/// 每篇 `checks.json.pitfall_precheck` 的字段块（借用报告，不搬走内容）。
fn pitfall_check_field(report: &crate::pitfall_precheck::PitfallPrecheckReport) -> Value {
    json!({"warnings": &report.warnings, "errors": &report.errors})
}

/// `compliance.json.pitfall_precheck` 的字段块：确认状态写进确认包留痕。
fn pitfall_compliance_block(warnings: &[String], errors: &[String], confirmed: bool) -> Value {
    json!({
        "warnings": warnings,
        "errors": errors,
        "inducement_confirmed": confirmed,
    })
}

/// 人工终审清单随图种变：照片要防的是人脸/车牌/定位，卡片要防的是文字越界
/// 与版面裁切。照着照片清单去审卡片等于什么都没审。
fn manual_review_json(card_mode: bool) -> Value {
    if card_mode {
        json!({
            "status": "打包器只做确定性检查；发布前仍需用户逐页看卡片确认",
            "checked_for": ["卡片文字里的绝对化表述", "站外导流（微信/二维码/外链）", "真实姓名与头像", "第三方截图内容", "贴边被裁的文字"],
            "result": "程序不判断版面观感，人工终审未完成",
        })
    } else {
        json!({
            "status": "打包器只做确定性检查；发布前仍需用户逐张看图确认",
            "checked_for": ["人脸/人物", "车牌", "门牌地址", "聊天记录/截图", "证件票据", "商标广告", "二维码水印"],
            "result": "程序不判断画面内容，人工终审未完成",
        })
    }
}

/// 视频笔记的人工终审清单：看画面/配乐/字幕，与照片卡片共用同形状。
fn video_review_json() -> Value {
    json!({
        "status": "打包器只做确定性检查；发布前仍需用户完整看一遍视频确认",
        "checked_for": ["画面内容", "配乐授权/版权", "字幕与卡片文字", "站外导流（微信/二维码/外链）"],
        "result": "程序不判断画面与配乐观感，人工终审未完成",
    })
}

/// 把一篇里拦住它的门禁名拼出来。字段与 `checks.json` 一一对应，只统计参与
/// `passed` 判定的那几项（`copy_risk` 不翻 `passed`，发布侧 `--execute` 才硬拒，所以不进这里）。
fn blocking_reasons(note: &Value) -> Vec<String> {
    let mut out = Vec::new();
    if note["title_within_limit"].as_bool() == Some(false) {
        out.push(format!("标题超 {} 字", TITLE_LIMIT));
    }
    if note["image_count_within_limit"].as_bool() == Some(false) {
        out.push("单篇图片数超上限".to_owned());
    }
    if note["all_images_within_spec"].as_bool() == Some(false) {
        out.push("有图不符合目标尺寸".to_owned());
    }
    if note["all_exif_gps_stripped"].as_bool() == Some(false) {
        out.push("有图仍带 EXIF/GPS".to_owned());
    }
    if note["copy_dates_all_from_facts"].as_bool() == Some(false) {
        out.push("正文含非事实日期".to_owned());
    }
    if let Some(words) = note["copy_check"]["forbidden_hits"]
        .as_array()
        .filter(|a| !a.is_empty())
    {
        let hits: Vec<&str> = words.iter().filter_map(Value::as_str).collect();
        out.push(format!("禁词命中 {}", hits.join("/")));
    }
    if let Some(errors) = note["pitfall_precheck"]["errors"]
        .as_array()
        .filter(|a| !a.is_empty())
    {
        out.extend(
            errors
                .iter()
                .filter_map(Value::as_str)
                .map(ToOwned::to_owned),
        );
    }
    out
}

/// 把 `--tags` 的 `|` 分隔串规范成标签列表并守卫：语法（逗号分隔、空段、
/// 空白、自带 `#`、特殊符号、重复）统一走 [`crate::pitfall_precheck::validate_xhs_tags`]，
/// 这里只补上发布侧的禁词豁免表，并与正文共用同一份 `waived`，
/// 否则会出现「正文能写、标签不能写」的矛盾。返回 Err 表示非法，调用方必须拒绝生成包。
fn normalize_tags(raw: Option<&str>, waived: &[String]) -> Result<Vec<String>, String> {
    let Some(raw) = raw.filter(|s| !s.trim().is_empty()) else {
        return Ok(DEFAULT_TAGS.iter().map(|t| (*t).to_owned()).collect());
    };
    let tags = crate::pitfall_precheck::validate_xhs_tags(Some(raw))
        .map_err(|errors| errors.join("；"))?;
    let mut errors = Vec::new();
    for tag in &tags {
        for bad in forbidden_hits(tag, waived) {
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

/// 这张图带不带元数据（EXIF / XMP / IPTC / PNG 文本块）。
///
/// 判据在 [`crate::media_meta`] 一处，和 B 站图文动态用的是同一份——两份判据迟早
/// 分叉，分叉之后没人知道哪份是真的。读不到或读不懂都算「带」（故障关闭）：
/// 打包器宁可报不过，也不把一张没查清的图当成干净的。
///
/// 打包产物恒为 JPEG（[`crate::image_frame::transcode`] 用 `JpegEncoder` 重编码），所以这里不会碰到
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

/// 卡片模式的默认正文：只说「几页、第几篇」这类可核对的事实。
///
/// 不能复用 `safe_body`：那张模板会写「文件时间 / 拍摄时间」，而卡片是排版出来的
/// 文字页，没有快门时刻，给它挂一个时间来源就是假事实。
fn card_body(total: usize, idx: usize, count: usize, note_count: usize) -> String {
    if note_count > 1 {
        format!(
            "共 {total} 页卡片，分成 {note_count} 篇；这是第 {idx}/{note_count} 篇，本篇 {count} 页。"
        )
    } else {
        format!("共 {total} 页卡片。")
    }
}

/// `moonpub cards --png` 目录里读出来的图源。
#[derive(Debug, Default)]
struct CardImages {
    paths: Vec<PathBuf>,
    /// 与 `paths` 同序的卡片小标题（来自 manifest.json）；没 manifest 时为空。
    headings: Vec<String>,
    title: Option<String>,
}

/// 读卡片目录作为图源。
///
/// 优先 `manifest.json`：它同时给出发布顺序（`index`）、文件名和章节小标题，
/// 打包器就不必靠「文件名看着像 01、02」猜语义。编号不连续直接报错——
/// 2026-12-14 那次卡片覆盖事故的根子就是两套编号靠人脑对齐。
/// 真的没有 manifest 才退回按文件名排序的数字图，小标题留空由调用方兜底。
fn read_card_dir(dir: &Path) -> Result<CardImages, String> {
    let manifest = dir.join("manifest.json");
    if !manifest.is_file() {
        let mut paths: Vec<PathBuf> = fs::read_dir(dir)
            .map_err(|e| format!("读取卡片目录 {} 失败：{e}", dir.display()))?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| {
                p.is_file()
                    && p.file_stem()
                        .and_then(|s| s.to_str())
                        .is_some_and(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()))
                    && p.extension().and_then(|x| x.to_str()).is_some_and(|x| {
                        IMG_EXT.contains(&format!(".{}", x.to_lowercase()).as_str())
                    })
            })
            .collect();
        paths.sort();
        if paths.is_empty() {
            return Err(format!(
                "{} 里没有 manifest.json，也没有数字命名的卡片图（01.png 这种）",
                dir.display()
            ));
        }
        return Ok(CardImages {
            paths,
            ..CardImages::default()
        });
    }
    let raw = fs::read_to_string(&manifest)
        .map_err(|e| format!("读 {} 失败：{e}", manifest.display()))?;
    let value: Value = serde_json::from_str(&raw)
        .map_err(|e| format!("{} 不是合法 JSON：{e}", manifest.display()))?;
    let cards = value
        .get("cards")
        .and_then(Value::as_array)
        .ok_or_else(|| format!("{} 里没有 cards 数组", manifest.display()))?;
    let mut out = CardImages {
        title: value
            .get("title")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(ToOwned::to_owned),
        ..CardImages::default()
    };
    for (i, card) in cards.iter().enumerate() {
        let expect = i + 1;
        let index = card.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
        if index != expect {
            return Err(format!(
                "{} 的卡片编号不连续：第 {} 个条目的 index 是 {index}，应为 {expect}",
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
        out.paths.push(path);
        out.headings.push(
            card.get("heading")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_owned(),
        );
    }
    if out.paths.is_empty() {
        return Err(format!("{} 里 cards 是空数组", manifest.display()));
    }
    Ok(out)
}

/// 读 `--article` 指向的文章正文；没给或读不到就是空串。声明解析与日期事实
/// 共用这一份读取，不各自拼路径。
fn read_article_md(opts: &XhsPackageOptions, src: &Path) -> String {
    opts.article
        .as_ref()
        .and_then(|name| fs::read_to_string(src.join(name)).ok())
        .unwrap_or_default()
}

/// 包级 AI 声明：`--ai` 显式声明，或 `--article` 指向文章的 frontmatter
/// `ai_generated: true`。AI 写作命令会自动写这个标记，若打包侧不继承，
/// `xhs-publish --execute` 拿到 `compliance.json.ai_generated=false` 就会照常自动发布。
fn effective_ai_generated(flagged: bool, article_md: &str) -> bool {
    flagged || parse_frontmatter(article_md).ai_generated
}

/// 图文与视频两条 README 共用同一段 AI 声明提示：同一句合规要求只留一份，
/// 免得一边改了另一边的清单还在说「不用管」。返回（说明条目，人工清单第 4 条）。
fn ai_readme_lines(ai_generated: bool) -> (String, String) {
    if !ai_generated {
        return (String::new(), String::new());
    }
    (
        "- 内容含 AI 生成成分（`--ai` 或文章 frontmatter `ai_generated: true`）：平台治理公告禁止 AI 生成内容自动发布，`xhs-publish --execute` 会拒绝本包；请在小红书 App 内人工发布并勾选平台 AI 声明。\n"
            .to_owned(),
        "4. 发布时已勾选小红书「AI 生成内容」声明（内容含 AI 生成成分）。\n".to_owned(),
    )
}

/// README 的卡片目录行：卡片模式才有，非卡片模式留空不让模板多出一行。
fn cards_dir_line(cards_dir: Option<&Path>) -> String {
    cards_dir
        .map(|d| format!("- 卡片目录：`{}`\n", d.display()))
        .unwrap_or_default()
}

/// 图文包 README 全文：把大段格式串挪出 `build_package`，保住它的形态预算。
/// `counts` 是（源图数，篇数，每篇图片上限）。
fn readme_text(
    src: &Path,
    cards_dir: Option<&Path>,
    card_mode: bool,
    ai_generated: bool,
    fit: Fit,
    counts: (usize, usize, usize),
) -> String {
    let unit = if card_mode { "页卡片" } else { "张" };
    let review_step = if card_mode {
        "1. 逐页看卡片，确认文字没被裁到边缘、没有绝对化表述。\n"
    } else {
        "1. 逐张看图，确认无人脸、车牌、门牌、聊天截图、证件票据、二维码水印。\n"
    };
    let cards_line = cards_dir_line(cards_dir);
    let (ai_note, ai_step) = ai_readme_lines(ai_generated);
    let (source_count, note_count, max_images) = counts;
    format!(
        "# 小红书合规素材包（未发布）\n\n\
         - 来源归档：`{}`\n\
         {cards_line}\
         - 共 {} {unit}，拆成 {} 篇，每篇不超过 {} {unit}。\n\
         - 图片处理：{}，已剥离 EXIF/GPS。\n\
         - 标题控制在 {TITLE_LIMIT} 字内（小红书编辑器上限）。\n\
         - 话题标签保留在正文末尾，小红书据此建立话题入口。\n\
         - 文案不含二维码、微信/外链、电话、精确坐标或反查地址。\n\
         - **本包不会自动发布**；请在小红书 App 内人工上传并逐张确认后再发。\n\
         {ai_note}\
         \n\
         发布前人工清单：\n\n\
         {review_step}\
         2. 确认文案和图片均无站外导流（微信/二维码/外链/口令/联系方式）。\n\
         3. 确认标题、话题标签符合当期平台规则；发布后按平台门禁复查。\n\
         {ai_step}",
        src.display(),
        source_count,
        note_count,
        max_images,
        fit_spec(fit),
    )
}

/// 生成合规包。返回 compliance.json 的内容，便于 `--json` 输出与测试断言。
pub fn build_package(opts: &XhsPackageOptions) -> Result<Value, String> {
    // 豁免表先解析：标签和正文走同一份，不然会出「正文放行、标签被拒」这种说不清的包。
    let waived = parse_allow_terms(opts.allow_terms.as_deref())?;
    let tags = normalize_tags(opts.tags.as_deref(), &waived)?;
    let mut pitfall_warnings: Vec<String> = Vec::new();
    let mut pitfall_errors: Vec<String> = Vec::new();
    if opts.max_images == 0 || opts.max_images > MAX_IMAGES {
        return Err(format!("--max-images 必须在 1..={MAX_IMAGES} 之间"));
    }
    let fit = Fit::parse(&opts.fit)?;
    let bg = image_frame::parse_hex(&opts.bg)?;

    let src = fs::canonicalize(&opts.src)
        .map_err(|e| format!("找不到来源目录 {}：{e}", opts.src.display()))?;
    let card_mode = opts.cards.is_some();
    // 视频笔记模式：源目录没有图片、有 1 个视频（mp4/mov）时走独立视频包分支。
    if !card_mode {
        let videos = collect_video_sources(&src)?;
        if !videos.is_empty() && collect_sources(&src).is_err() {
            return build_video_package(opts, &src, &waived, &tags, &videos);
        }
    }
    let mut card_images = CardImages::default();
    let mut cards_dir: Option<PathBuf> = None;
    let sources: Vec<PathBuf> = if card_mode {
        let raw = opts.cards.clone().unwrap_or_default();
        // 允许 `--cards 01.cards` 这种相对写法：先按当前目录试，再按归档目录试。
        let cand = if raw.is_dir() {
            raw
        } else {
            let under_src = src.join(&raw);
            if under_src.is_dir() { under_src } else { raw }
        };
        let dir = fs::canonicalize(&cand)
            .map_err(|e| format!("找不到卡片目录 {}：{e}", cand.display()))?;
        card_images = read_card_dir(&dir)?;
        cards_dir = Some(dir);
        card_images.paths.clone()
    } else {
        collect_sources(&src)?
    };
    if sources.is_empty() {
        return Err(format!(
            "{} 里没有可用图片（{}）",
            if card_mode {
                "卡片目录".to_owned()
            } else {
                format!("assets（{}）", src.join("assets").display())
            },
            IMG_EXT.join(", "),
        ));
    }
    // 卡片模式下不重排：manifest 的 `index` 就是发布顺序，再按文件名排一次会把
    // 「编号 -> 顺序」的唯一真源换掉（照片模式已在 collect_sources 里排过）。
    let input_formats = input_formats(&sources);

    let md = read_article_md(opts, &src);
    let ai_generated = effective_ai_generated(opts.ai_generated, &md);
    // 名字来源随图种变：照片读 index.md 的 `**场景名 HH:MM:SS**` 行，卡片读
    // manifest.json 里每张的小标题（就是文章自己的 H2）。两者都是已存在的事实，
    // 不是程序编出来的描述。
    let names: Vec<String> = if card_mode && !card_images.headings.is_empty() {
        card_images.headings.clone()
    } else {
        parse_scene_names(&md)
    };
    let label_prefix = if card_mode { "卡片" } else { "画面" };
    let time_facts = if card_mode {
        None
    } else {
        parse_time_facts(&md)
    };
    // 「正文日期必须来自事实」这条守卫在卡片模式不能关，但要换事实源：卡片没有
    // 图注时间戳，能引用的只有文章正文里已写下的日期。卡片只能复述原文的日期，
    // 不能新造一个。
    let allowed: BTreeSet<String> = if card_mode {
        scan_dates(&md).into_iter().map(|(_, iso)| iso).collect()
    } else {
        time_facts
            .as_ref()
            .map(|f| f.allowed.clone())
            .unwrap_or_default()
    };
    let time_source: Option<String> = if card_mode {
        (!md.trim().is_empty()).then(|| "文章正文（卡片无拍摄时间）".to_owned())
    } else {
        time_facts.as_ref().map(|f| f.label.clone())
    };
    // 标题基底：`--title-base` 缺席时，卡片用 manifest 里的文章标题，照片仍用「照片」。
    let title_base: String = match (opts.title_base.as_deref(), card_mode) {
        (Some(raw), _) => raw.to_owned(),
        (None, true) => card_images
            .title
            .clone()
            .unwrap_or_else(|| "卡片".to_owned()),
        (None, false) => "照片".to_owned(),
    };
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
            let (w, h) = image_frame::transcode(src_img, &dst, FRAME, JPEG_QUALITY, fit, bg)?;
            dims_ok &= fit.dims_ok(FRAME, w, h);
            exif_ok &= !jpeg_has_exif(&dst);
            order.push(format!("images/{name}"));
        }

        // 只有多篇才加（i/n）后缀：单篇包加个「（1/1）」既浪费 20 字标题预算，
        // 也不是事实陈述。
        let title = titles.get(i).cloned().unwrap_or_else(|| {
            if note_count > 1 {
                format!("{title_base}（{idx}/{note_count}）")
            } else {
                title_base.clone()
            }
        });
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
                    .map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| format!("{label_prefix} {:02}", at + 1))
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
                if card_mode {
                    card_body(sources.len(), idx, chunk.len(), note_count)
                } else {
                    safe_body(
                        sources.len(),
                        idx,
                        chunk.len(),
                        note_count,
                        time_facts.as_ref(),
                    )
                },
                names_block(&labels),
                "你最喜欢哪一张？".to_owned(),
            ]
            .join("\n\n"),
        };
        let pitfall = run_pitfall_precheck(&title, &body_paragraph, opts.inducement_confirmed);
        pitfall_warnings.extend_from_slice(&pitfall.warnings);
        pitfall_errors.extend_from_slice(&pitfall.errors);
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
        // 词表先于日期事实/禁词门禁：同源文案在各平台只按词表分叉
        // （见 src/copy_wordlist.rs），note.md 落盘的就是替换后的文案。
        let (copy, copy_rewrites) = crate::copy_wordlist::apply(&body_lines.join("\n"));
        let bad_dates = verify_copy_facts(&copy, &allowed);
        if !bad_dates.is_empty() {
            let hint = if card_mode {
                "；卡片模式的日期事实源是 --article 指向的文章正文，要引用新日期先写进文章"
            } else {
                ""
            };
            return Err(format!(
                "note-{idx:02} 正文含非事实日期 {bad_dates:?}；允许的日期集合为 {allowed:?}{hint}。拒绝生成。"
            ));
        }
        fs::write(note_dir.join("note.md"), &copy).map_err(|e| format!("写 note.md 失败：{e}"))?;
        fs::write(
            note_dir.join("upload-order.txt"),
            format!("{}\n", order.join("\n")),
        )
        .map_err(|e| format!("写 upload-order.txt 失败：{e}"))?;

        let copy_check = forbidden_hits(&copy, &waived);
        let title_ok = title_len(&title) <= TITLE_LIMIT;
        // 广告法极限词：打包端只提示不拦（passed 不变）。照片笔记里「第一次去」「最好的季节」是常态，
        // 硬拦会让打包器变成噪音、真问题反而被淹掉（与 preflight 同一取舍，见 src/copy_risk.rs
        // 顶部注释）；发布侧 `xhs-publish --execute` 对 high-risk 命中硬拒（见 src/xhs.rs）。
        let check = json!({
            "note": idx,
            "title": title,
            "title_within_limit": title_ok,
            "image_count": chunk.len(),
            "image_count_within_limit": chunk.len() <= opts.max_images,
            "image_fit": fit.as_str(),
            "all_images_within_spec": dims_ok,
            "all_exif_gps_stripped": exif_ok,
            "copy_check": {"forbidden_hits": copy_check, "passed": copy_check.is_empty()},
            "allowed_terms": waived,
            "ai_declaration_required": ai_generated,
            "copy_risk": copy_risk_json(&copy),
            "copy_wordlist": copy_rewrites,
            "copy_dates_all_from_facts": bad_dates.is_empty(),
            "time_source": time_source.clone(),
            "pitfall_precheck": pitfall_check_field(&pitfall),
            "passed": chunk.len() <= opts.max_images && dims_ok && exif_ok
                && copy_check.is_empty() && bad_dates.is_empty() && title_ok && pitfall.errors.is_empty(),
        });
        write_json(&note_dir.join("checks.json"), &check)?;
        notes.push(check);
    }

    let overall = notes.iter().all(|n| n["passed"].as_bool() == Some(true));
    // 卡片模式下没有 assets/，源指纹必须跟着真实图源走，否则打卡片包必报错。
    let fingerprint = source_fingerprint(&src, opts.article.as_deref(), cards_dir.as_deref())?;
    // 只给一个 `overall_passed: false` 不够：以前要人打开 checks.json 逐字段反推
    // 哪道门禁拦了，那是纯耗时。这里把拦住的东西拼成人能直接行动的一句话。
    let blocking = dedup_reasons(notes.iter().flat_map(blocking_reasons));
    // 能豁免的只有语境类禁词：隐私/联系方式类命中就算想豁免也会被 parse_allow_terms 拒，
    // 所以不能把它们写进建议里诱导用户去撞一道必定报错的门。
    let waivable = dedup_reasons(
        notes
            .iter()
            .flat_map(|n| {
                n["copy_check"]["forbidden_hits"]
                    .as_array()
                    .into_iter()
                    .flatten()
            })
            .filter_map(Value::as_str)
            .filter(|w| {
                !NOT_WAIVABLE
                    .iter()
                    .any(|bad| w.to_lowercase() == bad.to_lowercase())
            })
            .map(ToOwned::to_owned),
    );
    let failure_hint = if overall {
        String::new()
    } else if !waivable.is_empty() && waived.is_empty() {
        format!(
            "禁词命中 {}；若这些是文章主题里的产品名而不是导流话术，加 `--allow-terms {}` 重打包（只对本包生效，会写进 compliance.json 留痕）",
            waivable.join("/"),
            waivable.join("|"),
        )
    } else {
        blocking.join("；")
    };
    let manual_review = manual_review_json(card_mode);
    let compliance = json!({
        "built_at": iso_now(),
        "source_kind": if card_mode { "cards" } else { "photos" },
        "source_archive": src.display().to_string(),
        "source_article": opts.article,
        "source_cards": cards_dir.as_ref().map(|p| p.display().to_string()),
        "source_fingerprint": fingerprint,
        "source_image_count": sources.len(),
        "source_input_formats": input_formats,
        "transcoded_to_jpeg": input_formats.iter()
            .filter(|f| f.as_str() != ".jpg" && f.as_str() != ".jpeg")
            .collect::<Vec<_>>(),
        "note_count": note_count,
        "max_images_per_note": opts.max_images,
        "image_spec": fit_spec(fit),
        "title_limit": TITLE_LIMIT,
        "topic_tags": tags,
        "allowed_terms": waived,
        "ai_generated": ai_generated,
        "blocking_reasons": blocking,
        "failure_hint": failure_hint,
        "pitfall_precheck": pitfall_compliance_block(&pitfall_warnings, &pitfall_errors, opts.inducement_confirmed),
        "publish_action": "none",
        "notes": notes,
        "manual_visual_review": manual_review,
        "overall_passed": overall,
    });
    write_json(&out.join("compliance.json"), &compliance)?;
    let readme = readme_text(
        &src,
        cards_dir.as_deref(),
        card_mode,
        ai_generated,
        fit,
        (sources.len(), note_count, opts.max_images),
    );
    fs::write(out.join("README.md"), readme).map_err(|e| format!("写 README.md 失败：{e}"))?;
    Ok(compliance)
}

/// 源图扩展名去重集合（小写、带点）：写进 compliance 方便回看打过哪些格式。
fn input_formats(sources: &[PathBuf]) -> Vec<String> {
    let mut set = BTreeSet::new();
    for p in sources {
        let ext = p.extension().and_then(|x| x.to_str()).unwrap_or("");
        set.insert(format!(".{}", ext.to_lowercase()));
    }
    set.into_iter().collect()
}

/// 广告法极限词段落：打包端只提示不拦，两个打包入口共用同一形状，避免各自漂移。
/// 照片笔记里「第一次去」「最好的季节」是常态，硬拦会让真问题反而被淹掉；
/// 发布侧 `xhs-publish --execute` 对 `high-risk` 命中硬拒（见 src/xhs.rs::execute_refusal）。
fn copy_risk_json(copy: &str) -> Value {
    crate::copy_risk::json_block(&crate::copy_risk::scan_markdown(copy).hits)
}

/// 视频包 README 全文：把格式串挪出 `build_video_package`，保住它的形态预算。
fn video_readme_text(
    src: &Path,
    video_name: &str,
    video_bytes: usize,
    video_sha: &str,
    ai_generated: bool,
) -> String {
    let (ai_note, ai_step) = ai_readme_lines(ai_generated);
    format!(
        "# 小红书视频笔记合规素材包（未发布）\n\n\
         - 来源归档：`{}`\n\
         - 视频 1 个：`video/{video_name}`（{} 字节，sha256 `{}`）；原样复制不转码。\n\
         - 标题控制在 {TITLE_LIMIT} 字内；话题标签保留在正文末尾。\n\
         - 文案不含二维码、微信/外链、电话、精确坐标或反查地址。\n\
         - **本包不会自动发布**；`xhs-publish --execute` 会走视频投稿 tab 上传并发布。\n\
         {ai_note}\
         \n\
         发布前人工清单：\n\n\
         1. 完整看一遍视频，确认画面/字幕/配乐可发布（配乐版权由发布账号承担）。\n\
         2. 确认文案无站外导流（微信/二维码/外链/口令/联系方式）。\n\
         3. 确认标题、话题标签符合当期平台规则。\n\
         {ai_step}",
        src.display(),
        video_bytes,
        video_sha,
    )
}

/// 小红书视频笔记合规包（2026-12-18 新增）：恰好 1 个 mp4/mov + 人工标题/正文。
/// 与图文包同一条守卫链：标题 ≤20 字、禁词、日期只能来自文章正文已写的事实。
fn build_video_package(
    opts: &XhsPackageOptions,
    src: &Path,
    waived: &[String],
    tags: &[String],
    videos: &[PathBuf],
) -> Result<Value, String> {
    if videos.len() != 1 {
        return Err(format!(
            "视频笔记包只支持恰好 1 个视频，{} 里找到 {} 个",
            src.display(),
            videos.len()
        ));
    }
    let (title, copy, allowed) = video_note_copy(opts, src, tags)?;
    // 词表先于门禁：与图文包同一条替换链（见 src/copy_wordlist.rs）。
    let (copy, copy_rewrites) = crate::copy_wordlist::apply(&copy);
    let article_md = read_article_md(opts, src);
    let ai_generated = effective_ai_generated(opts.ai_generated, &article_md);
    let bad_dates = verify_copy_facts(&copy, &allowed);
    if !bad_dates.is_empty() {
        return Err(format!(
            "note-01 正文含非事实日期 {bad_dates:?}；允许的日期集合为 {allowed:?}。拒绝生成。"
        ));
    }
    let copy_check = forbidden_hits(&copy, waived);
    let title_ok = title_len(&title) <= TITLE_LIMIT;
    let pitfall = run_pitfall_precheck(&title, &copy, opts.inducement_confirmed);

    let video = &videos[0];
    let out = &opts.out;
    fs::create_dir_all(out).map_err(|e| format!("创建输出目录失败：{e}"))?;
    let note_dir = out.join("note-01");
    let video_dir = note_dir.join("video");
    fs::create_dir_all(&video_dir)
        .map_err(|e| format!("创建 {} 失败：{e}", video_dir.display()))?;
    let ext = video
        .extension()
        .and_then(|x| x.to_str())
        .unwrap_or("mp4")
        .to_lowercase();
    let name = format!("01.{ext}");
    let dst = video_dir.join(&name);
    fs::copy(video, &dst).map_err(|e| {
        format!(
            "复制视频失败（{} → {}）：{e}",
            video.display(),
            dst.display()
        )
    })?;
    let bytes = fs::read(video).map_err(|e| format!("读视频失败：{e}"))?;
    let sha = format!("{:x}", Sha256::digest(&bytes));
    fs::write(note_dir.join("note.md"), &copy).map_err(|e| format!("写 note.md 失败：{e}"))?;
    fs::write(note_dir.join("upload-order.txt"), format!("video/{name}\n"))
        .map_err(|e| format!("写 upload-order.txt 失败：{e}"))?;

    let passed =
        title_ok && copy_check.is_empty() && bad_dates.is_empty() && pitfall.errors.is_empty();
    let check = json!({
        "note": 1,
        "title": title,
        "title_within_limit": title_ok,
        "image_count": 0,
        "video_count": 1,
        "video_file": format!("video/{name}"),
        "video_bytes": bytes.len(),
        "video_sha256": sha,
        "copy_check": {"forbidden_hits": copy_check, "passed": copy_check.is_empty()},
        "allowed_terms": waived,
        "ai_declaration_required": ai_generated,
        "copy_risk": copy_risk_json(&copy),
        "copy_wordlist": copy_rewrites,
        "copy_dates_all_from_facts": bad_dates.is_empty(),
        "pitfall_precheck": pitfall_check_field(&pitfall),
        "passed": passed,
    });
    write_json(&note_dir.join("checks.json"), &check)?;

    let fingerprint = source_fingerprint(src, opts.article.as_deref(), None)?;
    let blocking = dedup_reasons(blocking_reasons(&check).into_iter());
    let compliance = json!({
        "built_at": iso_now(),
        "source_kind": "video",
        "media_type": "video",
        "source_archive": src.display().to_string(),
        "source_article": opts.article,
        "source_video_count": videos.len(),
        "source_fingerprint": fingerprint,
        "note_count": 1,
        "max_images_per_note": opts.max_images,
        "title_limit": TITLE_LIMIT,
        "topic_tags": tags,
        "allowed_terms": waived,
        "ai_generated": ai_generated,
        "blocking_reasons": blocking,
        "pitfall_precheck": pitfall_compliance_block(&pitfall.warnings, &pitfall.errors, opts.inducement_confirmed),
        "publish_action": "none",
        "notes": [check],
        "manual_visual_review": video_review_json(),
        "overall_passed": passed,
    });
    write_json(&out.join("compliance.json"), &compliance)?;
    let readme = video_readme_text(src, &name, bytes.len(), &sha, ai_generated);
    fs::write(out.join("README.md"), readme).map_err(|e| format!("写 README.md 失败：{e}"))?;
    Ok(compliance)
}

/// 视频包的标题与正文：标题只从 --titles/--title-base 取、正文只从 --copy-file 读，
/// 两者都不替人编；日期事实源与卡片模式同尺（文章正文写过的日期才允许引用）。
fn video_note_copy(
    opts: &XhsPackageOptions,
    src: &Path,
    tags: &[String],
) -> Result<(String, String, BTreeSet<String>), String> {
    let title = opts
        .titles
        .as_deref()
        .and_then(|raw| raw.split('|').map(str::trim).find(|t| !t.is_empty()))
        .map(ToOwned::to_owned)
        .or_else(|| opts.title_base.clone())
        .ok_or_else(|| {
            "视频包需要 --titles <标题> 或 --title-base <标题>（不替人编标题）".to_owned()
        })?;
    let body_paragraph = opts
        .copy_file
        .as_ref()
        .map(|p| {
            fs::read_to_string(p)
                .map(|s| s.trim().to_owned())
                .map_err(|e| format!("读取 --copy-file {p} 失败：{e}"))
        })
        .transpose()?
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            "视频包需要 --copy-file <正文文件>（视频文案由人/模型撰写，不自动编）".to_owned()
        })?;
    let md = read_article_md(opts, src);
    let allowed: BTreeSet<String> = scan_dates(&md).into_iter().map(|(_, iso)| iso).collect();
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
    Ok((title, body_lines.join("\n"), allowed))
}

/// 列出归档里参与打包的源视频（已排序）：源目录本身与 `assets/` 子目录都看。
fn collect_video_sources(src: &Path) -> Result<Vec<PathBuf>, String> {
    let mut out = Vec::new();
    for dir in [src.to_path_buf(), src.join("assets")] {
        if !dir.is_dir() {
            continue;
        }
        let mut vids: Vec<PathBuf> = fs::read_dir(&dir)
            .map_err(|e| format!("读取视频目录 {} 失败：{e}", dir.display()))?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| {
                p.is_file()
                    && p.extension().and_then(|x| x.to_str()).is_some_and(|x| {
                        VIDEO_EXT.contains(&format!(".{}", x.to_lowercase()).as_str())
                    })
            })
            .collect();
        vids.sort();
        out.extend(vids);
    }
    Ok(out)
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

/// 源内容指纹：`--article` 指定的那份 md（没有就是空）+ 真实图源里每张图的
/// 「文件名 + 字节数 + 内容」。图源由 `cards` 决定：给了就是 `--cards` 目录（按
/// manifest 顺序），没给就是 `<src>/assets`。
///
/// 每一段都先写长度再写内容：否则 `("ab", "c")` 与 `("a", "bc")` 会算出同一个哈希，
/// 源改过却判成没改。`xhs-publish` 预检时重算它并与 `compliance.json` 里记的比对，
/// 不一致说明源在打包之后变过（返工、换图、改图注），那份包只对打包那一刻的源成立。
pub(crate) fn source_fingerprint(
    src: &Path,
    article: Option<&str>,
    cards: Option<&Path>,
) -> Result<String, String> {
    // 必须和 build_package 用同一个图源解析器。`--cards` 刚接进来时这里还写着
    // `collect_sources(src)`：卡片目录没有 assets/，于是打包自己在最后一步报错，
    // 而报错信息指向一个根本不存在的目录。
    let sources = match cards {
        Some(dir) => read_card_dir(dir)?.paths,
        None => match collect_sources(src) {
            Ok(paths) => paths,
            Err(image_err) => {
                // 视频包没有 assets 图片：改按视频源算指纹（与打包分支同一解析器）。
                let vids = collect_video_sources(src)?;
                if vids.is_empty() {
                    return Err(image_err);
                }
                vids
            }
        },
    };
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
    use image::{DynamicImage, ImageBuffer, ImageFormat, Rgba};

    /// `transcode` 搬进 [`crate::image_frame`] 后，本模块非测试代码不再直接碰 `image`
    /// 的类型；这几个只在造测试图时用，所以放在 `mod tests` 里，免得 lib 构建报未用导入。
    type RgbaBuf = ImageBuffer<Rgba<u8>, Vec<u8>>;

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

    /// 卡片包没有 `assets/`：源指纹必须按卡片目录算，不能去翻一个不存在的目录。
    ///
    /// 这条钉的是 `--cards` 接进来时的一次真实语义冲突 —— 上游把资产扫描抽成了
    /// `collect_sources`，指纹复用它，于是卡片模式打包在最后一步报「找不到 assets
    /// 目录」。文本合并看不出来，只有跑卡片路径才炸。
    #[test]
    fn card_mode_fingerprint_reads_the_card_dir_not_assets() {
        let dir = tempfile::tempdir().unwrap();
        let cards = dir.path().join("demo.cards");
        fs::create_dir_all(&cards).unwrap();
        for name in ["01.png", "02.png"] {
            fs::write(cards.join(name), b"fake-png-bytes").unwrap();
        }
        fs::write(
            cards.join("manifest.json"),
            r#"{"title":"标题","cards":[{"index":1,"png":"01.png","heading":"一"},{"index":2,"png":"02.png","heading":"二"}]}"#,
        )
        .unwrap();

        let before = source_fingerprint(dir.path(), None, Some(&cards)).unwrap();

        // 换掉一张卡的字节，指纹必须动 —— 否则「源变过」根本复核不到卡片。
        fs::write(cards.join("02.png"), b"other-png-bytes").unwrap();
        let after = source_fingerprint(dir.path(), None, Some(&cards)).unwrap();
        assert_ne!(before, after, "卡片字节变了，指纹不能不变");

        // 顺序由 manifest 决定：条目对调但编号仍连续，字节没动，指纹也不能相同。
        fs::write(
            cards.join("manifest.json"),
            r#"{"title":"标题","cards":[{"index":1,"png":"02.png","heading":"二"},{"index":2,"png":"01.png","heading":"一"}]}"#,
        )
        .unwrap();
        let reordered = source_fingerprint(dir.path(), None, Some(&cards)).unwrap();
        assert_ne!(after, reordered, "发布顺序变了，这份包就不能还算对得上源");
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
        assert_eq!(
            normalize_tags(None, &[]).unwrap(),
            vec!["随手拍", "生活记录"]
        );
        assert_eq!(
            normalize_tags(Some("   "), &[]).unwrap(),
            vec!["随手拍", "生活记录"]
        );
    }

    #[test]
    fn explicit_tags_are_normalized_and_guarded() {
        assert_eq!(
            normalize_tags(Some("夜拍| 星空 |银河"), &[]).unwrap(),
            vec!["夜拍", "星空", "银河"]
        );
        assert!(normalize_tags(Some("星空 银河"), &[]).is_err());
        assert!(normalize_tags(Some("#星空"), &[]).is_err());
        assert!(normalize_tags(Some("加我"), &[]).is_err());
        assert!(normalize_tags(Some("| |"), &[]).is_err());
        // 逗号分隔走 pitfall_precheck 的话题校验：必须报错并提示 `|` 格式。
        let comma = normalize_tags(Some("AI,个人助理"), &[]).unwrap_err();
        assert!(comma.contains("逗号") && comma.contains("|"), "{comma}");
    }

    #[test]
    fn inducement_copy_is_recorded_and_requires_explicit_confirmation() {
        let dir = tempfile::tempdir().unwrap();
        make_archive(dir.path(), "", 1);
        let copy_path = dir.path().join("copy.txt");
        fs::write(&copy_path, "邀请码：ABC").unwrap();
        let opts = |out: PathBuf, confirmed: bool| XhsPackageOptions {
            src: dir.path().to_path_buf(),
            out,
            article: None,
            titles: None,
            title_base: Some("测试".to_owned()),
            copy_file: Some(copy_path.display().to_string()),
            tags: None,
            fit: "keep".to_owned(),
            max_images: 18,
            bg: "#1e4d42".to_owned(),
            cards: None,
            allow_terms: None,
            ai_generated: false,
            inducement_confirmed: confirmed,
        };
        let blocked = build_package(&opts(dir.path().join("blocked"), false)).unwrap();
        assert_eq!(blocked["overall_passed"], serde_json::json!(false));
        assert_eq!(
            blocked["pitfall_precheck"]["inducement_confirmed"],
            serde_json::json!(false)
        );
        assert!(
            !blocked["pitfall_precheck"]["errors"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        let check: Value = serde_json::from_str(
            &fs::read_to_string(dir.path().join("blocked/note-01/checks.json")).unwrap(),
        )
        .unwrap();
        assert!(
            !check["pitfall_precheck"]["errors"]
                .as_array()
                .unwrap()
                .is_empty()
        );

        let confirmed = build_package(&opts(dir.path().join("confirmed"), true)).unwrap();
        assert_eq!(confirmed["overall_passed"], serde_json::json!(true));
        assert_eq!(
            confirmed["pitfall_precheck"]["inducement_confirmed"],
            serde_json::json!(true)
        );
        assert!(
            confirmed["pitfall_precheck"]["errors"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        assert!(
            !confirmed["pitfall_precheck"]["warnings"]
                .as_array()
                .unwrap()
                .is_empty()
        );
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
        assert!(!forbidden_hits("扫码关注", &[]).is_empty());
        assert!(!forbidden_hits("见 HTTPS://example.com", &[]).is_empty());
        assert!(forbidden_hits("云层缝隙透出银河", &[]).is_empty());
    }

    #[test]
    fn bare_domains_in_copy_are_blocked_and_never_waivable() {
        let bgm = "BGM：Bossa Antigua – Kevin MacLeod（incompetech.com），CC BY 3.0";
        let hits = forbidden_hits(bgm, &[]);
        assert!(
            hits.iter().any(|h| h == "站外域名（incompetech.com）"),
            "{hits:?}"
        );
        let repo = "仓库在 github.com/qiaopengjun5162/ferry";
        let hits = forbidden_hits(repo, &["站外域名（github.com）".to_owned()]);
        assert!(
            hits.iter().any(|h| h == "站外域名（github.com）"),
            "{hits:?}"
        );
        assert!(forbidden_hits("note.md 与 01.mp4，版本 v1.0，Node.js", &[]).is_empty());
    }

    /// 豁免只抹掉它点名的那一条：「微信」被豁免后，同一句里的「扫码」仍要拦住。
    /// 这是 `--allow-terms` 唯一的越界风险（用一个词盖掉整张表），必须钉住。
    #[test]
    fn a_waiver_only_clears_the_term_it_names() {
        let waived = vec!["微信".to_owned()];
        assert!(forbidden_hits("微信官方编辑器", &waived).is_empty());
        let hits = forbidden_hits("加微信扫码", &waived);
        assert!(hits.contains(&"扫码".to_owned()), "{hits:?}");
        assert!(!hits.contains(&"微信".to_owned()), "{hits:?}");
        // 英文条目一样可豁免，比较不看大小写。
        assert!(forbidden_hits("Weixin 号", &["weixin".to_owned()]).is_empty());
    }

    #[test]
    fn privacy_terms_cannot_be_waived() {
        assert!(parse_allow_terms(Some("微信|公众号")).is_ok());
        for bad in ["扫码", "电话", "+86", "经纬度", "西安"] {
            let err = parse_allow_terms(Some(bad)).unwrap_err();
            assert!(err.contains("不能豁免"), "{bad} -> {err}");
        }
        assert_eq!(parse_allow_terms(None).unwrap(), Vec::<String>::new());
        assert!(parse_allow_terms(Some("  ")).unwrap().is_empty());
        assert_eq!(parse_allow_terms(Some("a||b")).unwrap(), vec!["a", "b"]);
        assert!(parse_allow_terms(Some("||")).is_err());
    }

    /// 确定性输入图：坐标的多项式混色，没有随机种子，两棵树跑出来逐像素相同。
    /// 为什么不用纯色或渐变：`Fill` / `Pad` 走 `Lanczos3`，`Keep` 走 `thumbnail`，
    /// 平滑内容下换重采样算法也可能得到相同字节，hash 就抓不到「换滤波器」这个错。
    /// 高频锯齿才能让 resample 的选择真正反映到输出上。
    fn golden_fixture(w: u32, h: u32) -> DynamicImage {
        let mut buf = RgbaBuf::from_pixel(w, h, Rgba([0, 0, 0, 255]));
        for y in 0..h {
            for x in 0..w {
                let r = ((x * 7 + y * 13) % 251) as u8;
                let g = ((x * 3 + y * 5) % 256) as u8;
                let b = (((x * y) % 256) as u8) ^ ((x % 17) as u8);
                buf.put_pixel(x, y, Rgba([r, g, b, 255]));
            }
        }
        DynamicImage::ImageRgba8(buf)
    }

    /// 文案里的画框尺寸必须跟着 `FRAME` 走，不能是手抄的第二份；同时措辞是对外的，
    /// 逐字钉住。
    #[test]
    fn fit_spec_interpolates_the_frame_instead_of_a_second_copy() {
        assert_eq!(
            fit_spec(Fit::Keep),
            "等比缩放到 1080x1440 以内，不裁剪不加边（默认）"
        );
        assert_eq!(fit_spec(Fit::Fill), "裁切填满 1080x1440");
        assert_eq!(
            fit_spec(Fit::Pad),
            "等比缩放后用纯色填满 1080x1440（会出现色带）"
        );
        assert!(fit_spec(Fit::Fill).contains(&FRAME.label()));
    }

    /// 把抽走的 `transcode` 钉在重构前的字节上。
    ///
    /// 下面七枚 hash **不是在这份代码上算出来的**：它们在 `origin/main`（1a1f429 那
    /// 棵树，重编码还是本模块私有 `fn transcode` 时）对同一份输入实测得到，取自一个
    /// 用完即删的探针（证据见 PROGRESS 2026-12-14 条目）。拿改动后的输出自己算一个
    /// 值填进来，只能防未来，证不了「搬这一刀没改变行为」。
    ///
    /// 为什么钉 hash 而不是只钉尺寸：尺寸断言对「重编码参数被改错」完全无感——
    /// 把 quality 从 88 改成 90、把 Lanczos3 改成 Triangle，`(1080, 1440)` 照样成立，
    /// 而用户已经发到平台上的图悄悄变了。期望值写成字面量而不是由常量算出，
    /// 所以改 `FRAME` / `JPEG_QUALITY` 会红——那是对外产物的真实变化，本该红。
    ///
    /// 为什么六枚用小画框（240x320）、只留一枚用生产画框（1080x1440）：`scripts/mutants.sh`
    /// 会为落在改动行上的每个变异体重跑本测试，所以要把「按生产画框完整编码」的次数压到
    /// 1。成本可以直接从实现里数出来，不需要掐表：生产画框 1080x1440 = 1,555,200 像素，
    /// 小画框 240x320 = 76,800，20 倍面积差；三档里 `keep` 走 `thumbnail`（triangle 超
    /// 采样），`fill` 走 `resize_to_fill(Lanczos3)`，`pad` 还要按 `frame.width x
    /// frame.height` 逐像素 `put_pixel` 铺满画布——相对成本是结构事实，不是实测排名。
    ///
    /// 别把本注释任何历史版本里的秒数当依据，也别再往这里填秒数。写「单条 74 秒」时没有
    /// 原始输出可追溯；改成「单跑 60.04 秒」之后，同一条测试在同机器上实测 11.449 秒——
    /// 差异来自当时正有另一个会话的 cargo-mutants 在压 CPU（12 核 / load average 73.9）。
    /// 同一条 1150x900 到 `assets/01.jpg` 的端到端重编码，3.687 秒和 20.281 秒都出现过，
    /// 差的 5.5 倍。墙钟量的是争用而不是代码；要写成本就写可数的像素与循环次数。
    ///
    /// 重编码判据与画框大小无关，所以小画框足以守住「搬动没改算法」；「对外产物也没
    /// 变」那一半由 `big`/`fill` 这一枚生产画框 + 生产质量的字节守住（它是三条路径里
    /// 参数最敏感的：裁切偏移 + Lanczos + 全尺寸编码）。
    #[test]
    fn transcode_bytes_match_the_pre_refactor_build() {
        const TINY: &[(&str, &str, &str)] = &[
            (
                "big",
                "keep",
                "b7adf19dbc105088cb4d048033b11f4e67c2b0bcd4bc68d539017a12c85b8d01",
            ),
            (
                "big",
                "fill",
                "c53d751530b2bddeed7a004d427e57e70e0284615632390f9ae565534425c1d1",
            ),
            (
                "big",
                "pad",
                "edd8ad4031f92cee371171e28145bcca85d003f35d6afe1ac93b556c16623e43",
            ),
            (
                "small",
                "keep",
                "c79bbce16134aa96f35b1681d950d6b5807802b5ac2cc4b93f2ecdf68bba1ee2",
            ),
            (
                "small",
                "fill",
                "1ec2737e6eca1a2c8a49f4d20fd556d411aca64b913a181c1b30e5a000439054",
            ),
            (
                "small",
                "pad",
                "67141a7777b213d6cb0feb61356fbc42dae1b30380314ace4aaac2227dc36e06",
            ),
        ];
        /// 生产画框 + 生产质量下 `big`/`fill` 的字节，守住对外产物。
        const PRODUCTION: (&str, &str) = (
            "fill",
            "4141ae3787280bd8be501ce4f3cf442f1ee86606a8644374c7690e11bd98e305",
        );
        let dir = tempfile::tempdir().unwrap();
        let bg = Rgba([30, 77, 66, 255]);
        let sizes = [("big", 1150u32, 900u32), ("small", 300u32, 200u32)];
        for (name, w, h) in sizes {
            let src = dir.path().join(format!("{name}.png"));
            golden_fixture(w, h)
                .write_to(&mut fs::File::create(&src).unwrap(), ImageFormat::Png)
                .unwrap();
        }
        let tiny = Frame {
            width: 240,
            height: 320,
        };
        for (name, fit_name, expected) in TINY {
            let fit = Fit::parse(fit_name).unwrap();
            let dst = dir.path().join(format!("{name}-{fit_name}-tiny.jpg"));
            image_frame::transcode(
                &dir.path().join(format!("{name}.png")),
                &dst,
                tiny,
                JPEG_QUALITY,
                fit,
                bg,
            )
            .unwrap();
            let got = blake3::hash(&fs::read(&dst).unwrap()).to_hex().to_string();
            assert_eq!(&got, expected, "`{name}` 走 `{fit_name}` 的重编码字节变了");
        }
        let (fit_name, expected) = PRODUCTION;
        let dst = dir.path().join("big-production.jpg");
        image_frame::transcode(
            &dir.path().join("big.png"),
            &dst,
            FRAME,
            JPEG_QUALITY,
            Fit::parse(fit_name).unwrap(),
            bg,
        )
        .unwrap();
        let got = blake3::hash(&fs::read(&dst).unwrap()).to_hex().to_string();
        assert_eq!(
            got, expected,
            "小红书生产画框下的 `fill` 产物变了，那是用户看得见的图"
        );
    }

    #[test]
    fn transcode_png_to_jpeg_strips_metadata_and_fits_frame() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("in.png");
        let dst = dir.path().join("out.jpg");
        DynamicImage::new_rgb8(2000, 1500)
            .write_to(&mut fs::File::create(&src).unwrap(), ImageFormat::Png)
            .unwrap();
        let (w, h) = image_frame::transcode(
            &src,
            &dst,
            FRAME,
            JPEG_QUALITY,
            Fit::Keep,
            Rgba([0, 0, 0, 255]),
        )
        .unwrap();
        assert_eq!(image::image_dimensions(&dst).unwrap(), (w, h));
        assert!(w <= FRAME.width && h <= FRAME.height);
        assert_eq!(
            image::guess_format(&fs::read(&dst).unwrap()).unwrap(),
            ImageFormat::Jpeg
        );
        assert!(!jpeg_has_exif(&dst));
        // fill/pad 必须正好是 1080x1440
        let fill = dir.path().join("fill.jpg");
        image_frame::transcode(
            &src,
            &fill,
            FRAME,
            JPEG_QUALITY,
            Fit::Fill,
            Rgba([0, 0, 0, 255]),
        )
        .unwrap();
        assert_eq!(
            image::image_dimensions(&fill).unwrap(),
            (FRAME.width, FRAME.height)
        );
        let pad = dir.path().join("pad.jpg");
        image_frame::transcode(
            &src,
            &pad,
            FRAME,
            JPEG_QUALITY,
            Fit::Pad,
            Rgba([30, 77, 66, 255]),
        )
        .unwrap();
        assert_eq!(
            image::image_dimensions(&pad).unwrap(),
            (FRAME.width, FRAME.height)
        );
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
            title_base: Some("测试".to_owned()),
            copy_file: None,
            tags: Some("夜拍|星空".to_owned()),
            fit: "keep".to_owned(),
            max_images: 18,
            bg: "#1e4d42".to_owned(),
            cards: None,
            allow_terms: None,
            ai_generated: false,
            inducement_confirmed: false,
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

    /// 源指纹必须「源不变则不变、源一变就变」：发布端靠它判断旧包还能不能用。
    #[test]
    fn source_fingerprint_changes_only_when_the_source_changes() {
        let dir = tempfile::tempdir().unwrap();
        make_archive(
            dir.path(),
            "![文件时间（非拍摄时间） 2025-08-07 15:19:31](0001.png)\n",
            2,
        );
        let before = source_fingerprint(dir.path(), Some("index.md"), None).unwrap();
        assert_eq!(
            before,
            source_fingerprint(dir.path(), Some("index.md"), None).unwrap(),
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
        let after_image = source_fingerprint(dir.path(), Some("index.md"), None).unwrap();
        assert_ne!(before, after_image, "换图内容后指纹必须变");

        // 改图注：图注决定正文事实，同样是源的一部分。
        fs::write(
            dir.path().join("index.md"),
            "![文件时间（非拍摄时间） 2025-08-08 15:19:31](0001.png)\n",
        )
        .unwrap();
        let after_md = source_fingerprint(dir.path(), Some("index.md"), None).unwrap();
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
            source_fingerprint(dir.path(), Some("index.md"), None).unwrap(),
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
            title_base: Some("测试".to_owned()),
            copy_file: None,
            tags: Some("夜拍|星空".to_owned()),
            fit: "keep".to_owned(),
            max_images: 18,
            bg: "#1e4d42".to_owned(),
            cards: None,
            allow_terms: None,
            ai_generated: false,
            inducement_confirmed: false,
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
            title_base: Some("测试".to_owned()),
            copy_file: None,
            tags: Some("夜拍|星空".to_owned()),
            fit: "keep".to_owned(),
            max_images: 18,
            bg: "#1e4d42".to_owned(),
            cards: None,
            allow_terms: None,
            ai_generated: false,
            inducement_confirmed: false,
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
            title_base: Some("测试".to_owned()),
            copy_file: Some(copy_path.to_string_lossy().to_string()),
            tags: Some("夜拍|星空".to_owned()),
            fit: "keep".to_owned(),
            max_images: 18,
            bg: "#1e4d42".to_owned(),
            cards: None,
            allow_terms: None,
            ai_generated: false,
            inducement_confirmed: false,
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
        // 极限词在打包端是提示不是门禁：照片笔记里「第一次去」「最好的季节」是常态。
        fs::write(&copy_path, "这是 2025-08-07 存进来的那张，行业第一好看。\n").unwrap();
        let out = dir.path().join("out");
        let comp = build_package(&XhsPackageOptions {
            src: dir.path().to_path_buf(),
            out: out.clone(),
            article: Some("index.md".to_owned()),
            titles: Some("云隙银河".to_owned()),
            title_base: Some("测试".to_owned()),
            copy_file: Some(copy_path.to_string_lossy().to_string()),
            tags: Some("夜拍|星空".to_owned()),
            fit: "keep".to_owned(),
            max_images: 18,
            bg: "#1e4d42".to_owned(),
            cards: None,
            allow_terms: None,
            ai_generated: false,
            inducement_confirmed: false,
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

        // 关键：打包与预检都不翻 passed（改文案才是出路），硬拒只发生在 xhs-publish --execute。
        assert_eq!(comp["overall_passed"], true, "copy_risk 命中不能让包变红");
        let plan = crate::xhs::plan_package(&out, Some("note-01"), false).unwrap();
        assert!(plan.passed, "预检不因 copy_risk 翻 passed");
        assert!(
            !plan.copy_risk_high.is_empty(),
            "high-risk 命中要带进预检报告，发布侧 --execute 凭它硬拒"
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
            title_base: Some("测试".to_owned()),
            copy_file: Some(copy_path.to_string_lossy().to_string()),
            tags: None,
            fit: "keep".to_owned(),
            max_images: 18,
            bg: "#1e4d42".to_owned(),
            cards: None,
            allow_terms: None,
            ai_generated: false,
            inducement_confirmed: false,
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
            title_base: Some("测试".to_owned()),
            copy_file: None,
            tags: None,
            fit: "keep".to_owned(),
            max_images: 18,
            bg: "#1e4d42".to_owned(),
            cards: None,
            allow_terms: None,
            ai_generated: false,
            inducement_confirmed: false,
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
            title_base: Some("测试".to_owned()),
            copy_file: None,
            tags: Some("#星空".to_owned()),
            fit: "keep".to_owned(),
            max_images: 18,
            bg: "#1e4d42".to_owned(),
            cards: None,
            allow_terms: None,
            ai_generated: false,
            inducement_confirmed: false,
        };
        assert!(build_package(&base).unwrap_err().contains("话题不应自带"));
        let mut bad_fit = base;
        bad_fit.tags = None;
        bad_fit.fit = "stretch".to_owned();
        assert!(build_package(&bad_fit).unwrap_err().contains("--fit"));
    }

    /// 造一个 `moonpub cards --png` 的产物目录：manifest.json + 数字命名的 PNG。
    fn make_cards(dir: &Path, title: &str, headings: &[&str]) {
        fs::create_dir_all(dir).unwrap();
        let cards: Vec<Value> = headings
            .iter()
            .enumerate()
            .map(|(i, h)| {
                let name = format!("{:02}.png", i + 1);
                DynamicImage::new_rgb8(FRAME.width, FRAME.height)
                    .write_to(
                        &mut fs::File::create(dir.join(&name)).unwrap(),
                        ImageFormat::Png,
                    )
                    .unwrap();
                json!({
                    "index": i + 1,
                    "html": name.replace(".png", ".html"),
                    "png": name,
                    "heading": h,
                })
            })
            .collect();
        fs::write(
            dir.join("manifest.json"),
            json!({
                "article": "demo",
                "title": title,
                "canvas": [FRAME.width, FRAME.height],
                "cards": cards,
            })
            .to_string(),
        )
        .unwrap();
    }

    fn pngs(dir: &Path, names: &[&str]) {
        fs::create_dir_all(dir).unwrap();
        for n in names {
            DynamicImage::new_rgb8(40, 30)
                .write_to(
                    &mut fs::File::create(dir.join(n)).unwrap(),
                    ImageFormat::Png,
                )
                .unwrap();
        }
    }

    fn file_names(paths: &[PathBuf]) -> Vec<String> {
        paths
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn card_source_follows_manifest_order_not_file_names() {
        // manifest 的 `index` 是发布顺序的唯一真源：文件名与它不一致时听 manifest，
        // 不再让下游靠文件名字典序猜顺序。
        let dir = tempfile::tempdir().unwrap();
        let cards = dir.path().join("demo.cards");
        pngs(&cards, &["01.png", "02.png"]);
        fs::write(
            cards.join("manifest.json"),
            json!({"cards": [
                {"index": 1, "png": "02.png", "heading": "封面"},
                {"index": 2, "png": "01.png", "heading": "正文"},
            ]})
            .to_string(),
        )
        .unwrap();
        let got = read_card_dir(&cards).unwrap();
        assert_eq!(file_names(&got.paths), vec!["02.png", "01.png"]);
        assert_eq!(got.headings, vec!["封面", "正文"]);
    }

    #[test]
    fn card_source_rejects_a_gapped_or_missing_manifest_entry() {
        let dir = tempfile::tempdir().unwrap();
        let cards = dir.path().join("gapped.cards");
        pngs(&cards, &["01.png", "03.png"]);
        fs::write(
            cards.join("manifest.json"),
            json!({"cards": [
                {"index": 1, "png": "01.png", "heading": "a"},
                {"index": 3, "png": "03.png", "heading": "b"},
            ]})
            .to_string(),
        )
        .unwrap();
        let err = read_card_dir(&cards).unwrap_err();
        assert!(err.contains("编号不连续"), "{err}");

        // 指向不存在的文件也必须报错，不能悄悄少发一张。
        fs::write(
            cards.join("manifest.json"),
            json!({"cards": [{"index": 1, "png": "missing.png", "heading": "a"}]}).to_string(),
        )
        .unwrap();
        assert!(read_card_dir(&cards).unwrap_err().contains("不存在"));
    }

    #[test]
    fn card_mode_package_needs_no_assets_and_labels_by_card_headings() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path();
        let cards = src.join("demo.cards");
        make_cards(&cards, "三个工具", &["封面", "第一个工具", "第二个工具"]);
        fs::write(
            src.join("demo.md"),
            "---\ntitle: 三个工具\n---\n\n# 三个工具\n\n## 第一个工具\n\n2026-03-01 记下。\n\n## 第二个工具\n\n另一段。\n",
        )
        .unwrap();
        let out = src.join("pkg");
        let comp = build_package(&XhsPackageOptions {
            src: src.to_path_buf(),
            out: out.clone(),
            article: Some("demo.md".to_owned()),
            titles: None,
            title_base: None,
            copy_file: None,
            tags: Some("Rust|工具".to_owned()),
            fit: "keep".to_owned(),
            max_images: 18,
            bg: "#1e4d42".to_owned(),
            cards: Some(cards.clone()),
            allow_terms: None,
            ai_generated: false,
            inducement_confirmed: false,
        })
        .unwrap();
        assert_eq!(comp["source_kind"], "cards");
        assert_eq!(comp["source_image_count"], 3);
        assert_eq!(comp["overall_passed"], true);
        let note = fs::read_to_string(out.join("note-01/note.md")).unwrap();
        // 标题基底来自 manifest，不是「照片」；单篇也不再加（1/1）。
        assert!(note.starts_with("# 三个工具\n"), "{note}");
        assert!(!note.contains("（1/1）"), "{note}");
        // 卡片正文只说页数，不挂任何拍摄/文件时间。
        assert!(note.contains("共 3 页卡片。"), "{note}");
        assert!(!note.contains("拍摄时间"), "{note}");
        assert!(!note.contains("文件时间"), "{note}");
        // 小标题来自 manifest 的 heading，不再叫「画面」。
        assert!(note.contains("第一个工具"), "{note}");
        assert!(!note.contains("画面"), "{note}");
        assert_eq!(
            fs::read_to_string(out.join("note-01/upload-order.txt")).unwrap(),
            "images/01.jpg\nimages/02.jpg\nimages/03.jpg\n"
        );
        // 关键闭环：卡片包同样要过下游发布端的全部硬门禁（不联网）。
        assert!(
            crate::xhs::plan_package(&out, Some("note-01"), false)
                .unwrap()
                .passed
        );
    }

    #[test]
    fn card_mode_copy_may_only_restate_dates_from_the_article() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path();
        let cards = src.join("demo.cards");
        make_cards(&cards, "标题", &["封面"]);
        fs::write(src.join("demo.md"), "正文里只写了 2026-03-01。\n").unwrap();
        let copy_path = src.join("copy.txt");
        fs::write(&copy_path, "这篇写于 2026-09-09，比原文晚。\n").unwrap();
        let err = build_package(&XhsPackageOptions {
            src: src.to_path_buf(),
            out: src.join("pkg"),
            article: Some("demo.md".to_owned()),
            titles: None,
            title_base: None,
            copy_file: Some(copy_path.to_string_lossy().into_owned()),
            tags: None,
            fit: "keep".to_owned(),
            max_images: 18,
            bg: "#1e4d42".to_owned(),
            cards: Some(cards),
            allow_terms: None,
            ai_generated: false,
            inducement_confirmed: false,
        })
        .unwrap_err();
        assert!(err.contains("非事实日期"), "{err}");
        assert!(err.contains("卡片模式的日期事实源"), "{err}");
    }

    /// 真机 smoke 撞到的那一类：文章讲的就是公众号工具，卡片小标题里必然带「微信」，
    /// 子串匹配把它当成导流话术拦下，整个包红掉、下游 `xhs-publish` 直接拒发。
    /// 豁免必须显式、留痕，并且只影响它点名的那个词。
    #[test]
    fn card_headings_naming_wechat_block_until_waived() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path();
        let cards = src.join("demo.cards");
        make_cards(
            &cards,
            "三个查词工具",
            &["封面", "零克查词", "微信官方编辑器"],
        );
        fs::write(src.join("demo.md"), "# 三个查词工具\n\n讲工具。\n").unwrap();

        let opts = |allow: Option<&str>, out: PathBuf| XhsPackageOptions {
            src: src.to_path_buf(),
            out,
            article: Some("demo.md".to_owned()),
            titles: None,
            title_base: None,
            copy_file: None,
            tags: Some("工具".to_owned()),
            fit: "keep".to_owned(),
            max_images: 18,
            bg: "#1e4d42".to_owned(),
            cards: Some(cards.clone()),
            allow_terms: allow.map(str::to_owned),
            ai_generated: false,
            inducement_confirmed: false,
        };

        let blocked = build_package(&opts(None, src.join("pkg-blocked"))).unwrap();
        assert_eq!(blocked["overall_passed"], false);
        assert_eq!(
            blocked["notes"][0]["copy_check"]["forbidden_hits"][0],
            "微信"
        );
        // 红必须说清拦住的是什么、下一步怎么办，不能只留一个 false。
        let hint = blocked["failure_hint"].as_str().unwrap();
        assert!(hint.contains("--allow-terms 微信"), "{hint}");

        let waived_dir = src.join("pkg-waived");
        let waived = build_package(&opts(Some("微信"), waived_dir.clone())).unwrap();
        assert_eq!(waived["overall_passed"], true, "{waived}");
        // 豁免要在包本身留下证据，事后能查是谁放行了什么。
        assert_eq!(waived["allowed_terms"][0], "微信");
        assert_eq!(waived["notes"][0]["allowed_terms"][0], "微信");
        assert!(
            crate::xhs::plan_package(&waived_dir, Some("note-01"), false)
                .unwrap()
                .passed
        );
    }

    /// NOT_WAIVABLE 写错一个字，后果是那条红线既能豁免又不在扫描表里，
    /// 静默失效。用子集关系钉住它。
    #[test]
    fn not_waivable_terms_are_all_in_the_forbidden_table() {
        for bad in NOT_WAIVABLE {
            assert!(
                FORBIDDEN.contains(bad),
                "NOT_WAIVABLE 里的 {bad:?} 不在 FORBIDDEN 表里，拼错了"
            );
        }
    }

    #[test]
    fn single_note_package_does_not_append_a_fraction() {
        // 「（1/1）」既白占 20 字标题预算，也不是事实陈述。
        let dir = tempfile::tempdir().unwrap();
        make_archive(dir.path(), "![拍摄时间 2025-08-07 15:19:31](0001.png)\n", 1);
        let out = dir.path().join("out");
        build_package(&XhsPackageOptions {
            src: dir.path().to_path_buf(),
            out: out.clone(),
            article: Some("index.md".to_owned()),
            titles: None,
            title_base: Some("测试".to_owned()),
            copy_file: None,
            tags: None,
            fit: "keep".to_owned(),
            max_images: 18,
            bg: "#1e4d42".to_owned(),
            cards: None,
            allow_terms: None,
            ai_generated: false,
            inducement_confirmed: false,
        })
        .unwrap();
        let note = fs::read_to_string(out.join("note-01/note.md")).unwrap();
        assert!(note.starts_with("# 测试\n"), "{note}");
        assert!(!note.contains("（1/1）"), "{note}");
    }

    /// `--ai` 是合规声明链路：打包期必须同时写进 `compliance.json` 与每篇
    /// `checks.json`，并在 README 补上「发布时已勾选平台 AI 声明」这条人工清单；
    /// 默认（非 AI）不能出现这些字样，否则清单会变成狼来了。
    #[test]
    fn ai_generated_flag_is_recorded_in_compliance_checks_and_readme() {
        let dir = tempfile::tempdir().unwrap();
        make_archive(dir.path(), "![拍摄时间 2025-08-07 15:19:31](0001.png)\n", 1);
        let build = |out: PathBuf, ai_generated: bool| {
            build_package(&XhsPackageOptions {
                src: dir.path().to_path_buf(),
                out,
                article: Some("index.md".to_owned()),
                titles: None,
                title_base: Some("测试".to_owned()),
                copy_file: None,
                tags: None,
                fit: "keep".to_owned(),
                max_images: 18,
                bg: "#1e4d42".to_owned(),
                cards: None,
                allow_terms: None,
                ai_generated,
                inducement_confirmed: false,
            })
            .unwrap()
        };

        let plain_out = dir.path().join("plain");
        let plain = build(plain_out.clone(), false);
        assert_eq!(plain["ai_generated"], false);
        let plain_checks: Value = serde_json::from_str(
            &fs::read_to_string(plain_out.join("note-01/checks.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(plain_checks["ai_declaration_required"], false);
        let plain_readme = fs::read_to_string(plain_out.join("README.md")).unwrap();
        assert!(!plain_readme.contains("AI 生成"), "{plain_readme}");

        let ai_out = dir.path().join("ai");
        let ai = build(ai_out.clone(), true);
        assert_eq!(ai["ai_generated"], true);
        assert_eq!(ai["overall_passed"], true);
        let ai_checks: Value =
            serde_json::from_str(&fs::read_to_string(ai_out.join("note-01/checks.json")).unwrap())
                .unwrap();
        assert_eq!(ai_checks["ai_declaration_required"], true);
        assert_eq!(ai_checks["passed"], true);
        let ai_readme = fs::read_to_string(ai_out.join("README.md")).unwrap();
        assert!(ai_readme.contains("--execute` 会拒绝本包"), "{ai_readme}");
        assert!(
            ai_readme.contains("4. 发布时已勾选小红书「AI 生成内容」声明"),
            "{ai_readme}"
        );
    }

    /// 文章 frontmatter `ai_generated: true` 是 `--ai` 之外第二个声明源：AI 写作命令会
    /// 自动写这个字段，打包侧不读它，`compliance.json.ai_generated` 就还是 false，
    /// `xhs-publish --execute` 会当成人工内容照常自动发布。
    #[test]
    fn article_frontmatter_ai_declaration_marks_the_photo_package() {
        let dir = tempfile::tempdir().unwrap();
        make_archive(
            dir.path(),
            "---\ntitle: 夜拍\nai_generated: true\n---\n\n![拍摄时间 2025-08-07 15:19:31](0001.png)\n",
            1,
        );
        let out = dir.path().join("out");
        let comp = build_package(&XhsPackageOptions {
            src: dir.path().to_path_buf(),
            out: out.clone(),
            article: Some("index.md".to_owned()),
            titles: None,
            title_base: Some("测试".to_owned()),
            copy_file: None,
            tags: None,
            fit: "keep".to_owned(),
            max_images: 18,
            bg: "#1e4d42".to_owned(),
            cards: None,
            allow_terms: None,
            ai_generated: false,
            inducement_confirmed: false,
        })
        .unwrap();
        assert_eq!(comp["ai_generated"], true);
        let checks: Value =
            serde_json::from_str(&fs::read_to_string(out.join("note-01/checks.json")).unwrap())
                .unwrap();
        assert_eq!(checks["ai_declaration_required"], true);
        let readme = fs::read_to_string(out.join("README.md")).unwrap();
        assert!(readme.contains("AI 生成内容"), "{readme}");
        assert!(
            readme.contains("4. 发布时已勾选小红书「AI 生成内容」声明"),
            "{readme}"
        );
    }

    /// 视频包走的是另一条构造分支（`build_video_package`），`--ai` 不能只写在图文一半。
    #[test]
    fn ai_generated_video_package_also_records_declaration() {
        let dir = tempfile::tempdir().unwrap();
        let assets = dir.path().join("assets");
        fs::create_dir_all(&assets).unwrap();
        fs::write(assets.join("clip.mp4"), b"not-a-real-video").unwrap();
        fs::write(dir.path().join("index.md"), "正文只写 2025-08-07。\n").unwrap();
        let copy = dir.path().join("copy.txt");
        fs::write(&copy, "正文只写 2025-08-07。\n").unwrap();
        let out = dir.path().join("out");
        let comp = build_package(&XhsPackageOptions {
            src: dir.path().to_path_buf(),
            out: out.clone(),
            article: Some("index.md".to_owned()),
            titles: Some("测试视频".to_owned()),
            title_base: None,
            copy_file: Some(copy.to_string_lossy().to_string()),
            tags: Some("工具".to_owned()),
            fit: "keep".to_owned(),
            max_images: 18,
            bg: "#1e4d42".to_owned(),
            cards: None,
            allow_terms: None,
            ai_generated: true,
            inducement_confirmed: false,
        })
        .unwrap();
        assert_eq!(comp["source_kind"], "video");
        assert_eq!(comp["ai_generated"], true);
        let checks: Value =
            serde_json::from_str(&fs::read_to_string(out.join("note-01/checks.json")).unwrap())
                .unwrap();
        assert_eq!(checks["ai_declaration_required"], true);
        let readme = fs::read_to_string(out.join("README.md")).unwrap();
        assert!(readme.contains("AI 生成内容"), "{readme}");
        assert!(
            readme.contains("已勾选小红书「AI 生成内容」声明"),
            "{readme}"
        );
    }

    /// 视频包同样继承文章 frontmatter 的 AI 声明：视频笔记的 `compliance.json.ai_generated`
    /// 才是 `xhs-publish --execute` 读的那一份。
    #[test]
    fn video_package_inherits_article_frontmatter_ai_declaration() {
        let dir = tempfile::tempdir().unwrap();
        let assets = dir.path().join("assets");
        fs::create_dir_all(&assets).unwrap();
        fs::write(assets.join("clip.mp4"), b"not-a-real-video").unwrap();
        fs::write(
            dir.path().join("index.md"),
            "---\nai_generated: true\n---\n\n正文只写 2025-08-07。\n",
        )
        .unwrap();
        let copy = dir.path().join("copy.txt");
        fs::write(&copy, "正文只写 2025-08-07。\n").unwrap();
        let out = dir.path().join("out");
        let comp = build_package(&XhsPackageOptions {
            src: dir.path().to_path_buf(),
            out: out.clone(),
            article: Some("index.md".to_owned()),
            titles: Some("测试视频".to_owned()),
            title_base: None,
            copy_file: Some(copy.to_string_lossy().to_string()),
            tags: Some("工具".to_owned()),
            fit: "keep".to_owned(),
            max_images: 18,
            bg: "#1e4d42".to_owned(),
            cards: None,
            allow_terms: None,
            ai_generated: false,
            inducement_confirmed: false,
        })
        .unwrap();
        assert_eq!(comp["source_kind"], "video");
        assert_eq!(comp["ai_generated"], true);
        let checks: Value =
            serde_json::from_str(&fs::read_to_string(out.join("note-01/checks.json")).unwrap())
                .unwrap();
        assert_eq!(checks["ai_declaration_required"], true);
    }

    #[test]
    fn plan_package_rescans_note_md_and_ignores_tampered_not_waivable_terms() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path();
        let cards = src.join("demo.cards");
        make_cards(&cards, "收纳清单", &["封面", "第一格", "第二格"]);
        fs::write(src.join("demo.md"), "# 收纳清单\n\n讲收纳。\n").unwrap();
        let make_opts = |out: PathBuf, allow: Option<&str>, cards_dir: &Path| XhsPackageOptions {
            src: src.to_path_buf(),
            out,
            article: Some("demo.md".to_owned()),
            titles: None,
            title_base: None,
            copy_file: None,
            tags: Some("收纳".to_owned()),
            fit: "keep".to_owned(),
            max_images: 18,
            bg: "#1e4d42".to_owned(),
            cards: Some(cards_dir.to_path_buf()),
            allow_terms: allow.map(str::to_owned),
            ai_generated: false,
            inducement_confirmed: false,
        };

        // 1. 干净包打包后往 note.md 塞禁词，发布侧 plan_package 必须判 passed=false
        let clean_dir = src.join("pkg-clean");
        build_package(&make_opts(clean_dir.clone(), None, &cards)).unwrap();
        assert!(
            crate::xhs::plan_package(&clean_dir, Some("note-01"), false)
                .unwrap()
                .passed
        );
        let note_path = clean_dir.join("note-01/note.md");
        let mut note_md = fs::read_to_string(&note_path).unwrap();
        note_md.push_str("\n扫码领福利，见 https://example.com\n");
        fs::write(&note_path, &note_md).unwrap();
        let report = crate::xhs::plan_package(&clean_dir, Some("note-01"), false).unwrap();
        assert!(!report.passed, "打包后改 note.md 加禁词不得放行");
        assert!(report.warnings.iter().any(|w| w.contains("发布前重扫")));

        // 2. 正常记录的 allowed_terms（微信）在重扫时仍生效；但篡改 allowed_terms 加「扫码」无效
        let cards2 = src.join("wx.cards");
        make_cards(&cards2, "工具清单", &["封面", "微信官方编辑器"]);
        let wx_dir = src.join("pkg-wx");
        build_package(&make_opts(wx_dir.clone(), Some("微信"), &cards2)).unwrap();
        assert!(
            crate::xhs::plan_package(&wx_dir, Some("note-01"), false)
                .unwrap()
                .passed
        );

        let checks_path = wx_dir.join("note-01/checks.json");
        let mut checks: Value =
            serde_json::from_str(&fs::read_to_string(&checks_path).unwrap()).unwrap();
        checks["allowed_terms"] = serde_json::json!(["微信", "扫码"]);
        fs::write(&checks_path, serde_json::to_string_pretty(&checks).unwrap()).unwrap();
        let wx_note_path = wx_dir.join("note-01/note.md");
        let mut wx_note = fs::read_to_string(&wx_note_path).unwrap();
        wx_note.push_str("\n扫码咨询\n");
        fs::write(&wx_note_path, wx_note).unwrap();
        assert!(
            !crate::xhs::plan_package(&wx_dir, Some("note-01"), false)
                .unwrap()
                .passed,
            "NOT_WAIVABLE 词即便写进 allowed_terms 也不得豁免"
        );
    }
}
