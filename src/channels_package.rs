//! 微信视频号（channels.weixin.qq.com）的**离线合规包**构建器。
//!
//! 边界（写死在代码里，不靠调用方自觉）：
//!
//! - 只出一个待上传目录，**不登录、不上传、不发布、不碰浏览器**。
//!   `compliance.json.publish_action` 恒为 `"manual"`，退出码 0 只代表"包已就绪"。
//! - 规格判据是**纯函数**（`check_specs`），可单测、可被变异测试打到；
//!   `probe_video` 里调 `ffprobe` 的真机部分不假装单测覆盖。
//! - 文案导流红线用子串匹配（同 `xhs_package::FORBIDDEN` 思路）：命中即 hard block，
//!   隐私/联系方式类不可豁免；语境类词可用 `--allow-terms` 仅对本包豁免并留痕。
//!
//! ## 规格来源（2026-12-14 复核，不引用 2020–2022 旧数字）
//!
//! 视频号官方帮助中心「发表视频/图文有什么格式要求」+ 微信开放社区
//! 「社区技术运营专员-channels」2023-05-18 回复：
//!
//! - 时长：手机端 3s–60min、电脑端（视频号助手）3s–8h。本工具按电脑端上限校验。
//! - 文件：单文件最大 2GB。
//! - 宽高比：宽/高 0.33–3.0 都能传，建议 16:9 或 9:16。
//! - 分辨率：建议 1080p 及以上（低于不硬拒，给 warning）。
//! - 编码：MP4 容器 + H.264 推荐；H.265 在 Chrome 里发不出去（warning，建议转码 / Safari）。
//! - 明确不支持：GIF 图片、HDR 视频（hard block）。
//! - 运营规范：联系方式 / 二维码 / 站外链接 / 导流到其他平台均违规（文案 hard block）。
//!
//! 像素级封面尺寸官方**未公布统一值**；封面比例与视频一致、主体放中央安全区
//! （竖版中间 1080×1260 / 横版中间 1440×1080）是社区反馈推算，写进 README 供人工参考，
//! 不作为机器硬门禁——本项目不自动出封面图，封面复核留给人类守判断。

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::bare_domains::bare_domain_hits;

/// 电脑端（视频号助手）时长上限 8 小时；手机端 60 分钟另在 README 提示。
pub const MAX_DURATION_SECS: f64 = 8.0 * 3600.0;
/// 最短时长 3 秒，低于此平台直接拒收。
pub const MIN_DURATION_SECS: f64 = 3.0;
/// 单文件最大 2GB（官方当前规定；旧资料写 1GB，已弃用）。
pub const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024 * 1024;
/// 宽高比允许区间（宽/高）。
pub const MIN_ASPECT: f64 = 0.33;
pub const MAX_ASPECT: f64 = 3.0;
/// 建议最低分辨率（硬边；低于给 warning，不 block）。
pub const SUGGESTED_MIN_EDGE: u32 = 720;
/// 建议 1080p（1080 是短边目标）。
pub const RECOMMENDED_1080_EDGE: u32 = 1080;

/// 视频号文案上限（约 1000 字，超 3 行折叠）。
pub const COPY_LIMIT: usize = 1000;

/// 导流/联系方式类禁词：命中即 hard block。子串匹配、大小写不敏感。
/// 与 `xhs_package::FORBIDDEN` 刻意各写一份：视频号多"其他平台名/私信诱导"，
/// 小红书多"坐标/地名"，共用一张表会把两边都越堵越宽。
const FORBIDDEN: &[&str] = &[
    "微信",
    "weixin",
    "vx",
    "加我",
    "私聊",
    "私信",
    "二维码",
    "扫码",
    "http://",
    "https://",
    "www.",
    "电话",
    "手机号",
    "+86",
    "抖音",
    "快手",
    "小红书",
    "淘宝",
    "评论区扣",
    "收款码",
    "主页有货",
    "去搜",
];

/// 隐私 / 明确站外导流动作：任何语境都不可豁免。
const NOT_WAIVABLE: &[&str] = &[
    "加我",
    "私聊",
    "私信",
    "二维码",
    "扫码",
    "http://",
    "https://",
    "www.",
    "电话",
    "手机号",
    "+86",
    "评论区扣",
];

#[derive(Debug, Clone, PartialEq)]
pub struct VideoProbe {
    pub duration_secs: f64,
    pub size_bytes: u64,
    pub width: u32,
    pub height: u32,
    /// ffprobe 报的编码名（如 h264 / hevc）。
    pub codec: String,
    /// 是否 HDR（ffprobe color_primaries / color_transfer 判定）。
    pub is_hdr: bool,
    /// 容器扩展名（用于识别 GIF 等非视频素材）。
    pub extension: String,
}

impl VideoProbe {
    pub fn aspect_ratio(&self) -> f64 {
        if self.height == 0 {
            0.0
        } else {
            self.width as f64 / self.height as f64
        }
    }
}

/// ffprobe 输出的 JSON 结构（只取需要的字段）。
#[derive(Debug, Deserialize)]
struct FfprobeJson {
    #[serde(default)]
    format: FfprobeFormat,
    #[serde(default)]
    streams: Vec<FfprobeStream>,
}

#[derive(Debug, Default, Deserialize)]
struct FfprobeFormat {
    /// 秒，ffprobe 以字符串给出。
    #[serde(default)]
    duration: Option<String>,
    #[serde(default)]
    size: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct FfprobeStream {
    #[serde(rename = "codec_type", default)]
    codec_type: Option<String>,
    #[serde(rename = "codec_name", default)]
    codec_name: Option<String>,
    #[serde(default)]
    width: Option<u32>,
    #[serde(default)]
    height: Option<u32>,
    #[serde(rename = "color_primaries", default)]
    color_primaries: Option<String>,
    #[serde(rename = "color_transfer", default)]
    color_transfer: Option<String>,
}

/// 调 `ffprobe` 读真实规格。这是**真机层**，单测不覆盖它（依赖外部二进制 + 真实视频），
/// 判据都在 `check_specs` 里单独测。
pub fn probe_video(path: &Path) -> Result<VideoProbe, String> {
    if !path.is_file() {
        return Err(format!("找不到视频文件：{}", path.display()));
    }
    let output = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration,size:stream=codec_type,codec_name,width,height,color_primaries,color_transfer",
            "-of",
            "json",
        ])
        .arg(path)
        .output()
        .map_err(|e| format!("调用 ffprobe 失败（需要本机装 ffmpeg/ffprobe）：{e}"))?;
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        return Err(format!("ffprobe 读取 {} 失败：{err}", path.display()));
    }
    let parsed: FfprobeJson = serde_json::from_slice(&output.stdout)
        .map_err(|e| format!("解析 ffprobe 输出失败：{e}"))?;

    let duration_secs = parsed
        .format
        .duration
        .as_deref()
        .and_then(|s| s.parse::<f64>().ok())
        .ok_or_else(|| "ffprobe 没有给出时长".to_owned())?;
    let size_bytes = parsed
        .format
        .size
        .as_deref()
        .and_then(|s| s.parse::<u64>().ok())
        .ok_or_else(|| "ffprobe 没有给出文件大小".to_owned())?;

    // 取第一个视频流（codec_type=video）；封面/音轨流忽略。
    let vstream = parsed
        .streams
        .iter()
        .find(|s| s.codec_type.as_deref() == Some("video"));
    let codec = vstream
        .and_then(|s| s.codec_name.clone())
        .unwrap_or_default();
    let width = vstream.and_then(|s| s.width).unwrap_or(0);
    let height = vstream.and_then(|s| s.height).unwrap_or(0);
    // BT.2020 / SMPTE ST 2084 是 HDR 常用标记；任一命中就当 HDR 处理。
    let is_hdr = vstream
        .and_then(|s| s.color_primaries.as_deref())
        .is_some_and(|v| v.contains("2020"))
        || vstream
            .and_then(|s| s.color_transfer.as_deref())
            .is_some_and(|v| v.contains("2084") || v.contains("hlg"));

    let extension = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    Ok(VideoProbe {
        duration_secs,
        size_bytes,
        width,
        height,
        codec,
        is_hdr,
        extension,
    })
}

/// 纯函数：对照视频号规格判据，返回 (hard_block, warning)。
/// 没有 I/O、没有网络，单测与变异测试都打得到。
pub fn check_specs(probe: &VideoProbe) -> (Vec<String>, Vec<String>) {
    let mut block = Vec::new();
    let mut warn = Vec::new();

    if probe.duration_secs < MIN_DURATION_SECS {
        block.push(format!(
            "时长 {:.1}s 低于平台最短 {}s",
            probe.duration_secs, MIN_DURATION_SECS
        ));
    }
    if probe.duration_secs > MAX_DURATION_SECS {
        block.push(format!(
            "时长 {:.1}s 超过电脑端上限 {:.0}s（8 小时）",
            probe.duration_secs, MAX_DURATION_SECS
        ));
    }
    if probe.size_bytes > MAX_FILE_BYTES {
        block.push(format!(
            "文件 {} 字节超过单文件上限 {} 字节（2GB）",
            probe.size_bytes, MAX_FILE_BYTES
        ));
    }
    if probe.extension == "gif" {
        block.push("GIF 不是视频号支持的视频格式（平台明确不支持 GIF 图片）".to_owned());
    }
    if probe.is_hdr {
        block.push("HDR 视频平台明确不支持，请转为 SDR 后再打包".to_owned());
    }
    if probe.width == 0 || probe.height == 0 {
        block.push("ffprobe 没读到视频分辨率，无法确认宽高比".to_owned());
    } else {
        let ar = probe.aspect_ratio();
        if ar < MIN_ASPECT || ar > MAX_ASPECT {
            block.push(format!(
                "宽高比 {ar:.2} 超出允许区间 {MIN_ASPECT}–{MAX_ASPECT}"
            ));
        }
        if probe.width < SUGGESTED_MIN_EDGE || probe.height < SUGGESTED_MIN_EDGE {
            warn.push(format!(
                "分辨率 {}×{} 低于建议的 {}p 级别，可能被降曝光/压缩",
                probe.width, probe.height, RECOMMENDED_1080_EDGE
            ));
        }
    }

    // H.265 不是硬拒：Chrome 发不出去，但 iPhone / Mac Safari 可以。
    if probe.codec.eq_ignore_ascii_case("hevc") || probe.codec.eq_ignore_ascii_case("h265") {
        warn.push(
            "H.265/HEVC 编码在 Chrome 里无法上传视频号；请转 H.264，或改用 iPhone / Mac Safari 发表"
                .to_owned(),
        );
    }
    (block, warn)
}

fn lower_contains(haystack: &str, needle: &str) -> bool {
    haystack.to_lowercase().contains(&needle.to_lowercase())
}

/// 命中即拦的导流词。`waived` 只豁免"语境类"精确匹配；隐私/动作类永不豁免。
/// 裸域名（`incompetech.com`、`github.com/...`）同属站外导流，也在这里一并拦下。
pub fn forbidden_hits(text: &str, waived: &[String]) -> Vec<String> {
    let waived_lower: BTreeSet<String> = waived.iter().map(|s| s.to_lowercase()).collect();
    let mut hits: Vec<String> = FORBIDDEN
        .iter()
        .filter(|term| {
            let t = **term;
            if waived_lower.contains(&t.to_lowercase()) {
                return false;
            }
            lower_contains(text, t)
        })
        .map(|s| (*s).to_owned())
        .collect();
    hits.extend(bare_domain_hits(text));
    hits
}

pub fn parse_allow_terms(raw: Option<&str>) -> Result<Vec<String>, String> {
    let Some(raw) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for term in raw.split('|').map(str::trim).filter(|s| !s.is_empty()) {
        if NOT_WAIVABLE.iter().any(|n| n.eq_ignore_ascii_case(term)) {
            return Err(format!("禁词「{term}」涉及隐私或站外导流动作，不允许豁免"));
        }
        out.push(term.to_owned());
    }
    Ok(out)
}

/// 发布侧重扫从包内 JSON 读出的 `allowed_terms` 时过滤掉不可豁免词：
/// `parse_allow_terms` 只在 CLI 入口拦，磁盘上的 `compliance.json` 可能被手工改过。
pub(crate) fn filter_waivable_terms(terms: Vec<String>) -> Vec<String> {
    terms
        .into_iter()
        .filter(|t| !NOT_WAIVABLE.iter().any(|n| n.eq_ignore_ascii_case(t)))
        .collect()
}

#[derive(Debug, Clone)]
pub struct ChannelsPackageOptions {
    pub video: PathBuf,
    pub out: PathBuf,
    /// 文案文件（可选）。没有就只生成一份空 copy.txt 让人工填。
    pub copy_file: Option<PathBuf>,
    pub allow_terms: Option<String>,
    /// 内容含 AI 生成成分：写进 `compliance.json.ai_declaration_required`，
    /// README 人工清单补「已勾选平台 AI 声明」；发布侧据此拒 `--execute`。
    pub ai_generated: bool,
}

/// 视频内容指纹（字节数 + 内容 blake3），返工后旧包作废用同一把尺子。
fn video_fingerprint(path: &Path) -> Result<String, String> {
    let bytes = fs::read(path).map_err(|e| format!("读 {} 失败：{e}", path.display()))?;
    let mut hasher = blake3::Hasher::new();
    hasher.update(&(bytes.len() as u64).to_le_bytes());
    hasher.update(&bytes);
    Ok(hasher.finalize().to_hex().to_string())
}

fn write_json(path: &Path, value: &Value) -> Result<(), String> {
    let text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    fs::write(path, format!("{text}\n")).map_err(|e| e.to_string())
}

/// 广告法极限词段落：打包端只提示不拦（与 xhs-package 同形状）。
/// 发布侧 `channels-publish --execute` 对 `high-risk` 命中硬拒
/// （见 src/channels_publish.rs::execute_copy_risk_gate）。
fn copy_risk_block(copy: &str) -> Value {
    crate::copy_risk::json_block(&crate::copy_risk::scan_markdown(copy).hits)
}

/// 构建合规包。返回 compliance.json 的 Value，便于 `--json` 输出与测试断言。
pub fn build_package(opts: &ChannelsPackageOptions) -> Result<Value, String> {
    let waived = parse_allow_terms(opts.allow_terms.as_deref())?;
    let video = fs::canonicalize(&opts.video)
        .map_err(|e| format!("找不到视频：{}（{e}）", opts.video.display()))?;

    let probe = probe_video(&video)?;
    let (mut blocking, warnings) = check_specs(&probe);

    let copy = match &opts.copy_file {
        Some(p) => {
            fs::read_to_string(p).map_err(|e| format!("读文案文件 {} 失败：{e}", p.display()))?
        }
        None => String::new(),
    };
    if copy.chars().count() > COPY_LIMIT {
        blocking.push(format!(
            "文案 {} 字，超过视频号约 {} 字上限",
            copy.chars().count(),
            COPY_LIMIT
        ));
    }
    let hits = forbidden_hits(&copy, &waived);
    if !hits.is_empty() {
        blocking.push(format!(
            "文案命中导流/联系方式红线：{}（加 --allow-terms 仅豁免语境类词，隐私/动作类不可豁免）",
            hits.join("、")
        ));
    }

    let out = &opts.out;
    fs::create_dir_all(out).map_err(|e| format!("创建输出目录失败：{e}"))?;
    let fingerprint = video_fingerprint(&video)?;
    let passed = blocking.is_empty();
    let failure_hint = if passed {
        String::new()
    } else {
        blocking.join("；")
    };

    // 视频副本：只复制，不转码不改名，原样交给人上传。
    let video_name = video
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("video.mp4");
    let copied = out.join(video_name);
    fs::copy(&video, &copied).map_err(|e| format!("复制视频失败：{e}"))?;
    fs::write(out.join("copy.txt"), &copy).map_err(|e| format!("写文案失败：{e}"))?;

    let compliance = json!({
        "command": "channels-package",
        "schema_version": "channels-package/v1",
        "target": "wechat-channels",
        "reachability": "PackageOnly",
        "video": video_name,
        "source_fingerprint": fingerprint,
        "probe": {
            "duration_secs": probe.duration_secs,
            "size_bytes": probe.size_bytes,
            "width": probe.width,
            "height": probe.height,
            "aspect_ratio": probe.aspect_ratio(),
            "codec": probe.codec,
            "is_hdr": probe.is_hdr,
        },
        "spec_source": "wechat-channels help center + developers community 2023-05-18 (reviewed 2026-12-14)",
        "limits": {
            "min_duration_secs": MIN_DURATION_SECS,
            "max_duration_secs": MAX_DURATION_SECS,
            "max_file_bytes": MAX_FILE_BYTES,
            "min_aspect": MIN_ASPECT,
            "max_aspect": MAX_ASPECT,
        },
        "copy_limit": COPY_LIMIT,
        "allowed_terms": waived,
        "forbidden_hits": hits,
        "copy_risk": copy_risk_block(&copy),
        "ai_declaration_required": opts.ai_generated,
        "blocking_reasons": blocking,
        "warnings": warnings,
        "publish_action": "manual",
        "overall_passed": passed,
        "failure_hint": failure_hint,
    });
    write_json(&out.join("compliance.json"), &compliance)?;
    let readme = render_readme(&compliance, video_name, &copy);
    fs::write(out.join("README.md"), readme).map_err(|e| format!("写 README 失败：{e}"))?;

    Ok(compliance)
}

fn render_readme(compliance: &Value, video_name: &str, copy: &str) -> String {
    let passed = compliance["overall_passed"].as_bool().unwrap_or(false);
    let blocking = compliance["blocking_reasons"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(|s| format!("- [ ] {s}"))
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
    let verdict = if passed {
        "机器校验通过（仍需人工终审）"
    } else {
        "机器校验未通过——先解决下面的 blocking 项再上传"
    };
    let ai_generated = compliance["ai_declaration_required"]
        .as_bool()
        .unwrap_or(false);
    let (ai_note, ai_step) = if ai_generated {
        (
            "- 内容含 AI 生成成分（`--ai`）：平台要求发布时声明 AI 生成内容，`channels-publish --execute` 会拒绝本包；请在视频号助手人工发布并勾选平台 AI 声明。\n",
            "7. 发布时已勾选视频号平台的 AI 生成内容声明（内容含 AI 生成成分）。\n",
        )
    } else {
        ("", "")
    };
    format!(
        "# 视频号发布包\n\n\
         结论：**{verdict}**\n\n\
         本包由 `moonpub channels-package` 离线生成，**不登录、不上传、不发布**。\n\
         视频号没有对外发布 API，只能人工在视频号助手（channels.weixin.qq.com）上传。\n\
         退出码 0 只代表「包已就绪」，不代表已发布。\n\
         {ai_note}\n\
         ## 包内容\n\n\
         - `{video_name}` —— 原样视频副本（未转码、未改名）\n\
         - `copy.txt` —— 配文草稿（需要人确认后才能用）\n\
         - `compliance.json` —— 机器校验结果（`publish_action: manual`）\n\
         - `README.md` —— 本文件\n\n\
         ## 配文草稿（copy.txt 内容）\n\n\
         ```text\n{copy}\n```\n\n\
         ## 待解决的 blocking 项\n\n\
         {blocking}\n\n\
         ## 非阻断提醒\n\n\
         {warnings}\n\n\
         ## 人工上传 SOP（电脑端视频号助手）\n\n\
         1. 打开 channels.weixin.qq.com，扫码登录（登录态约 4 小时需操作、最多 24 小时）。\n\
         2. 上传 `{video_name}`，等预览里出现时长再点发表——按钮在传完前就会亮。\n\
         3. 核对画幅：竖版 1080×1920、横版 1920×1080；宽高比 0.33–3.0。\n\
         4. 封面按视频同比例制作，主体放中间安全区（竖版中间 1080×1260 / 横版中间 1440×1080）；\
         上传选框选 3:4 / 4:3 / 16:9 并拖动确认。封面发布后 180 天内只能改一次。\n\
         5. 配文逐字复核：无手机号 / 微信号 / 二维码 / 外链 / 其他平台名 / 私信诱导话术。\n\
         6. 手机端主页 + 测试分享卡片各看一眼再定稿。\n\
         {ai_step}\n\
         ## 规格依据（2026-12-14 复核）\n\n\
         - 时长：手机端 3s–60min、电脑端 3s–8h；文件 ≤2GB；宽高比 0.33–3.0。\n\
         - 不支持 GIF 图片、HDR 视频；H.265 在 Chrome 发不出去（用 H.264 或 Safari / iPhone）。\n\
         - 导流红线：《微信视频号运营规范》4.3 /《视频号常见违规内容概览》13.2、13.3。\n\
         - 像素级封面尺寸官方未公布，安全区数值为社区反馈推算，仅供人工参考。\n"
    )
}

/// text 输出：一句话结论 + 路径 + 下一步，红了要把原因和改法说清楚。
pub fn render_text(compliance: &Value, out: &Path) -> String {
    let passed = compliance["overall_passed"].as_bool().unwrap_or(false);
    let why = compliance["failure_hint"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(|s| format!("\n原因：{s}"))
        .unwrap_or_default();
    let warn_count = compliance["warnings"].as_array().map_or(0, Vec::len);
    let ai_note = if compliance["ai_declaration_required"]
        .as_bool()
        .unwrap_or(false)
    {
        "\nAI 声明：内容标记为含 AI 生成成分，发布时请勾选平台 AI 声明（channels-publish --execute 会拒绝本包）。"
    } else {
        ""
    };
    format!(
        "视频号合规包已生成：{}\n机器校验：{}{}\n提醒 {} 条（见 README.md / compliance.json）\n\n本包不会自动发布。请在电脑端视频号助手人工上传，逐字复核配文、确认封面后再发。{ai_note}",
        out.display(),
        if passed { "通过" } else { "未通过" },
        why,
        warn_count
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn probe() -> VideoProbe {
        VideoProbe {
            duration_secs: 60.0,
            size_bytes: 10 * 1024 * 1024,
            width: 1080,
            height: 1920,
            codec: "h264".to_owned(),
            is_hdr: false,
            extension: "mp4".to_owned(),
        }
    }

    #[test]
    fn normal_h264_vertical_video_passes() {
        let (block, warn) = check_specs(&probe());
        assert!(block.is_empty(), "{block:?}");
        assert!(warn.is_empty(), "{warn:?}");
    }

    #[test]
    fn too_short_and_too_long_duration_are_blocked() {
        let mut p = probe();
        p.duration_secs = 2.0;
        assert!(check_specs(&p).0.iter().any(|r| r.contains("低于平台最短")));
        p.duration_secs = MAX_DURATION_SECS + 1.0;
        assert!(check_specs(&p).0.iter().any(|r| r.contains("电脑端上限")));
    }

    #[test]
    fn file_over_2gb_is_blocked() {
        let mut p = probe();
        p.size_bytes = MAX_FILE_BYTES + 1;
        assert!(check_specs(&p).0.iter().any(|r| r.contains("2GB")));
    }

    #[test]
    fn gif_and_hdr_are_blocked() {
        let mut p = probe();
        p.extension = "gif".to_owned();
        assert!(check_specs(&p).0.iter().any(|r| r.contains("GIF")));
        p.extension = "mp4".to_owned();
        p.is_hdr = true;
        assert!(check_specs(&p).0.iter().any(|r| r.contains("HDR")));
    }

    #[test]
    fn extreme_aspect_ratio_is_blocked() {
        let mut p = probe();
        p.height = 1;
        assert!(check_specs(&p).0.iter().any(|r| r.contains("宽高比")));
    }

    #[test]
    fn hevc_is_warning_not_block() {
        let mut p = probe();
        p.codec = "hevc".to_owned();
        let (block, warn) = check_specs(&p);
        assert!(block.is_empty(), "{block:?}");
        assert!(warn.iter().any(|w| w.contains("H.265")));
    }

    #[test]
    fn low_resolution_is_warning_not_block() {
        let mut p = probe();
        p.width = 480;
        p.height = 854;
        let (block, warn) = check_specs(&p);
        assert!(block.is_empty(), "{block:?}");
        assert!(warn.iter().any(|w| w.contains("分辨率")));
    }

    #[test]
    fn aspect_ratio_uses_width_over_height() {
        let p = probe();
        assert!((p.aspect_ratio() - 1080.0 / 1920.0).abs() < 1e-9);
        let mut zero = probe();
        zero.height = 0;
        assert_eq!(zero.aspect_ratio(), 0.0);
    }

    #[test]
    fn forbidden_hits_are_case_insensitive() {
        let hits = forbidden_hits("加我 VX 看更多", &[]);
        assert!(hits.iter().any(|h| h == "加我"), "{hits:?}");
        assert!(hits.iter().any(|h| h == "vx"), "{hits:?}");
    }

    #[test]
    fn waiver_only_removes_exact_term() {
        let hits = forbidden_hits("私信我加我", &["私信".to_owned()]);
        assert!(!hits.iter().any(|h| h == "私信"), "{hits:?}");
        assert!(hits.iter().any(|h| h == "加我"), "{hits:?}");
    }

    #[test]
    fn filter_waivable_terms_strips_not_waivable_from_disk_json() {
        let raw = vec![
            "微信".to_owned(),
            "扫码".to_owned(),
            "收款码".to_owned(),
            "+86".to_owned(),
        ];
        assert_eq!(
            filter_waivable_terms(raw),
            vec!["微信".to_owned(), "收款码".to_owned()]
        );
    }

    #[test]
    fn privacy_terms_cannot_be_waived() {
        for term in ["扫码", "加我", "https://", "手机号"] {
            assert!(
                parse_allow_terms(Some(term)).is_err(),
                "{term} should not be waivable"
            );
        }
    }

    #[test]
    fn contextual_terms_can_be_waived() {
        let waived = parse_allow_terms(Some("微信|抖音")).unwrap();
        assert_eq!(waived, vec!["微信", "抖音"]);
        let hits = forbidden_hits("聊聊微信和抖音", &waived);
        assert!(hits.is_empty(), "{hits:?}");
    }

    #[test]
    fn bare_domains_are_blocked_and_never_waived() {
        let hits = forbidden_hits(
            "BGM：Bossa Antigua – Kevin MacLeod（incompetech.com），CC BY 3.0",
            &[],
        );
        assert!(
            hits.iter().any(|h| h == "站外域名（incompetech.com）"),
            "{hits:?}"
        );
        let waived = parse_allow_terms(Some("站外域名（incompetech.com）")).unwrap();
        let hits = forbidden_hits("见 incompetech.com 与 github.com/x", &waived);
        assert!(
            hits.iter().any(|h| h == "站外域名（incompetech.com）"),
            "{hits:?}"
        );
        assert!(
            hits.iter().any(|h| h == "站外域名（github.com）"),
            "{hits:?}"
        );
        assert!(forbidden_hits("note.md 与 01.mp4，版本 v1.0", &[]).is_empty());
    }

    #[test]
    fn text_output_names_manual_boundary() {
        let compliance = json!({
            "overall_passed": true,
            "failure_hint": "",
            "warnings": [],
        });
        let text = render_text(&compliance, Path::new("/tmp/pkg"));
        assert!(text.contains("不会自动发布"), "{text}");
        assert!(text.contains("人工上传"), "{text}");
    }

    #[test]
    fn ai_declaration_is_written_into_readme_and_text() {
        let flagged = json!({
            "overall_passed": true,
            "failure_hint": "",
            "warnings": [],
            "blocking_reasons": [],
            "ai_declaration_required": true,
        });
        let readme = render_readme(&flagged, "v.mp4", "正文");
        assert!(
            readme.contains("AI 生成") && readme.contains("7. 发布时已勾选"),
            "{readme}"
        );
        let text = render_text(&flagged, Path::new("/tmp/pkg"));
        assert!(text.contains("AI 声明"), "{text}");

        // 未标记 AI 的包不制造噪音：README 与 text 都不出现 AI 提示。
        let plain = json!({
            "overall_passed": true,
            "failure_hint": "",
            "warnings": [],
            "blocking_reasons": [],
            "ai_declaration_required": false,
        });
        let readme = render_readme(&plain, "v.mp4", "正文");
        assert!(!readme.contains("AI 生成"), "{readme}");
        assert!(
            !readme.contains("已勾选视频号平台的 AI 生成内容声明"),
            "{readme}"
        );
        let text = render_text(&plain, Path::new("/tmp/pkg"));
        assert!(!text.contains("AI 声明"), "{text}");
    }

    #[test]
    fn copy_risk_block_warns_without_blocking() {
        // 极限词在打包端是提示不是门禁；硬拒只在 channels-publish --execute。
        let block = copy_risk_block("行业第一的方案，带你避坑");
        assert_eq!(block["blocking"], false, "copy_risk 不参与门禁：{block}");
        let hits = block["hits"].as_array().expect("hits 必须是数组");
        assert!(
            hits.iter()
                .any(|h| h["word"] == "第一" && h["level"] == "high-risk"),
            "「行业第一」应命中 high-risk：{hits:?}"
        );
    }
}
