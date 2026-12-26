//! `extract --blueprint`：把参考文稿切成「做同款」节拍槽位（beat slots）与审核清单。
//!
//! 纯离线、零 AI 成本：只重排已有的 `Transcript` 与元数据，不做逐帧视觉分析，不调用模型，
//! 也绝不把参考原文自动填进 `new_text`。借鉴的是「参考 → 结构槽位 → 换新内容 → 分段审核」
//! 这一通用工作流思想（本文件代码与文案均为 MoonPub 独立编写），外部非 MIT/Apache 兼容许可
//! 项目的源码、模板与提示词一律不复制。

use serde::{Deserialize, Serialize};

use crate::copy_risk;

use super::pack::MetadataFile;
use super::transcript::{Cue, Transcript, format_stamp};

pub(crate) const BLUEPRINT_SCHEMA: &str = "extract-blueprint/v1";

/// 普通话口播语速的经验估计（字/秒）；仅用于估算建议字数上限，必须人工朗读核对。
const ESTIMATED_CJK_CHARS_PER_SEC: f64 = 5.0;

const RIGHTS_NOTE: &str = "参考结构与节奏不等于复制受版权保护的表达：ref_text 只用于对位，\
new_text 必须换成自己的选题、事实与有权使用的素材；参考帖的音乐、字体、画面与文案各有权利边界。";

#[derive(Debug, Clone, PartialEq, Serialize)]
pub(crate) struct BeatSlot {
    pub index: usize,
    pub role: &'static str,
    pub start_secs: Option<f64>,
    pub end_secs: Option<f64>,
    pub duration_secs: Option<f64>,
    pub ref_text: String,
    pub ref_chars: usize,
    pub suggested_max_chars: usize,
    pub new_text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct ReviewGroup {
    pub area: &'static str,
    pub checks: Vec<&'static str>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub(crate) struct Blueprint {
    pub schema_version: &'static str,
    pub method: &'static str,
    pub title: String,
    pub platform: String,
    pub source_url: Option<String>,
    pub duration_secs: Option<f64>,
    pub reference_rights_note: &'static str,
    pub beats: Vec<BeatSlot>,
    pub not_recovered: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub visual_preview: Option<super::pack::ContactSheetSummary>,
    pub review_checklist: Vec<ReviewGroup>,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct BlueprintSummary {
    pub schema_version: &'static str,
    pub json_path: &'static str,
    pub markdown_path: &'static str,
    pub beats: usize,
    pub not_recovered_count: usize,
}

impl Blueprint {
    pub(crate) fn summary(&self) -> BlueprintSummary {
        BlueprintSummary {
            schema_version: BLUEPRINT_SCHEMA,
            json_path: "blueprint.json",
            markdown_path: "blueprint.md",
            beats: self.beats.len(),
            not_recovered_count: self.not_recovered.len(),
        }
    }
}

pub(crate) fn build_blueprint(
    metadata: &MetadataFile,
    transcript: Option<&Transcript>,
) -> Blueprint {
    let cues: &[Cue] = transcript.map(|t| t.cues.as_slice()).unwrap_or(&[]);
    let beats = build_beats(cues, metadata.duration_secs);
    let not_recovered = collect_not_recovered(cues, &beats);
    Blueprint {
        schema_version: BLUEPRINT_SCHEMA,
        method: "rule-based-offline",
        title: metadata.title.clone(),
        platform: metadata.platform.clone(),
        source_url: metadata.source_url.clone(),
        duration_secs: metadata.duration_secs,
        reference_rights_note: RIGHTS_NOTE,
        beats,
        not_recovered,
        visual_preview: None,
        review_checklist: review_checklist(),
    }
}

fn build_beats(cues: &[Cue], video_duration: Option<f64>) -> Vec<BeatSlot> {
    let total = cues.len();
    cues.iter()
        .enumerate()
        .map(|(i, cue)| {
            let start = cue.secs.filter(|s| s.is_finite() && *s >= 0.0);
            // 优先用字幕/whisper 自带结束标签；没有则退到下一拍起点，末拍再退参考总时长。
            let cue_end = cue
                .end_secs
                .filter(|e| start.is_some_and(|s| e.is_finite() && *e > s));
            let next = cues
                .get(i + 1)
                .and_then(|next| next.secs)
                .filter(|next_s| start.is_some_and(|s| *next_s > s));
            let end = cue_end.or(next).or_else(|| {
                if i + 1 == total {
                    video_duration.filter(|d| start.is_some_and(|s| *d > s))
                } else {
                    None
                }
            });
            let duration = match (start, end) {
                (Some(s), Some(e)) if e > s => Some(e - s),
                _ => None,
            };
            let ref_chars = cue.text.trim().chars().count();
            let suggested_max_chars = match duration {
                Some(d) => (d * ESTIMATED_CJK_CHARS_PER_SEC).round().max(1.0) as usize,
                None => ref_chars.max(1),
            };
            BeatSlot {
                index: i + 1,
                role: beat_role(i, total),
                start_secs: start,
                end_secs: end,
                duration_secs: duration,
                ref_text: cue.text.trim().to_owned(),
                ref_chars,
                suggested_max_chars,
                // 槽位恒留空：绝不把参考原文复制成「新文案」。
                new_text: String::new(),
            }
        })
        .collect()
}

fn beat_role(index: usize, total: usize) -> &'static str {
    if index == 0 {
        "opening"
    } else if index + 1 == total && total >= 2 {
        "closing"
    } else {
        "body"
    }
}

fn collect_not_recovered(cues: &[Cue], beats: &[BeatSlot]) -> Vec<String> {
    let mut gaps = Vec::new();
    if cues.is_empty() {
        gaps.push(
            "原片口播/台词未恢复：没有可用字幕或转写文稿（未转写不等于原片无人声）；\
             填新文案前须人工观看原片，或用 --whisper-model 做本地转写"
                .to_owned(),
        );
    } else {
        if cues.iter().any(|c| c.secs.is_none()) {
            gaps.push(
                "部分文稿缺少时间戳：对应节拍的时长未恢复，建议字数上限退化为参考句字数，须人工对齐时间轴"
                    .to_owned(),
            );
        } else if cues.iter().any(|c| c.end_secs.is_none()) {
            gaps.push(
                "部分文稿只有起始时间、无字幕结束标签：对应拍结束时间用下一拍起点估算（非精确字幕结束点），须人工核对"
                    .to_owned(),
            );
        }
        if beats.last().is_none_or(|beat| beat.end_secs.is_none()) {
            gaps.push(
                "末拍结束时间未恢复（无字幕结束标签、无有效下一拍起点且无原片总时长兜底）：末拍时长须人工核对"
                    .to_owned(),
            );
        }
    }
    gaps.push(
        "画面分镜切换、转场与镜头内动效未自动恢复（本命令不做逐帧视觉分析，--ocr 也只覆盖封面或提供图片）：\
         画面构图、屏幕内文字位置与镜头衔接须人工观看原片确认"
            .to_owned(),
    );
    gaps
}

fn review_checklist() -> Vec<ReviewGroup> {
    vec![
        ReviewGroup {
            area: "结构与节奏",
            checks: vec![
                "首拍 3–5 秒内是否给出清晰、可信且不夸大的钩子承诺？",
                "开头承诺是否在正文兑现，而不是标题党后另起话题？",
                "相邻节拍是否有推进或新增信息，而不是同一句话反复换说法？",
                "结尾是否自然收束（行动引导可选，不强塞 CTA）？",
            ],
        },
        ReviewGroup {
            area: "原创与事实",
            checks: vec![
                "每个槽位的 new_text 是否换成自己的选题、观点与素材，而不是整段照抄 ref_text？",
                "数字、功效、名人言论与案例是否有可核对的来源，未核实的不写？",
                "是否避免同一张图/同一素材冒充不同款式或不同场景，主体比例与原素材一致不拉伸？",
            ],
        },
        ReviewGroup {
            area: "合规与发布门禁",
            checks: vec![
                "是否只使用自己有权使用的音乐、画面、字体与参考素材（模板/第三方素材许可证已核对）？",
                "文案过 MoonPub copy_risk（无极限词/承诺效果、无强制诱导分享解锁）与站外导流检查？",
                "含 AI 生成成分时按平台要求声明 AI 生成（或带 --ai 生成包）；小红书等禁止 AI 自动发布平台一律人工发布并先手机预览？",
            ],
        },
    ]
}

pub(crate) fn render_markdown(blueprint: &Blueprint) -> String {
    let mut out = format!("# 做同款结构蓝图：{}\n\n", blueprint.title);
    out.push_str(&format!(
        "> schema：`{}` · 方式：`{}`（离线规则，未调用 AI）\n\n",
        blueprint.schema_version, blueprint.method
    ));
    out.push_str(&format!("- 平台：{}\n", blueprint.platform));
    if let Some(link) = &blueprint.source_url {
        out.push_str(&format!("- 来源链接：{link}\n"));
    }
    if let Some(duration) = blueprint.duration_secs {
        out.push_str(&format!("- 参考总时长：{duration:.1} 秒\n"));
    }
    out.push_str(&format!(
        "- 权利边界：{}\n\n",
        blueprint.reference_rights_note
    ));

    out.push_str("## 节拍槽位\n\n");
    out.push_str("说明：一拍对应一条参考 cue；结束时间优先取字幕/转写自带结束标签，缺失时退到下一拍起点（末拍再退参考总时长），后两种是估算值；表格时间戳按整秒显示（与 transcript.md 同口径），建议字数上限按未取整的小数秒时长 × 5 字/秒四舍五入估算，须人工朗读核对。\n\n");
    out.push_str("| # | 角色 | 时间槽 | 建议字数上限 | 参考句（仅对位，勿照抄） | 新文案 new_text（待填） |\n");
    out.push_str("| --- | --- | --- | ---: | --- | --- |\n");
    for beat in &blueprint.beats {
        out.push_str(&format!(
            "| {} | {} | {} | {} | {} |  |\n",
            beat.index,
            beat.role,
            slot_range(beat),
            beat.suggested_max_chars,
            escape_cell(&beat.ref_text)
        ));
    }
    if blueprint.beats.is_empty() {
        out.push_str("| - | - | 未恢复 | - | 无可用文稿（未转写不等于无人声） |  |\n");
    }

    out.push_str("\n## 未恢复信息 not_recovered（先补齐再改稿）\n\n");
    for gap in &blueprint.not_recovered {
        out.push_str(&format!("- {gap}\n"));
    }
    if let Some(preview) = &blueprint.visual_preview {
        out.push_str("\n## 画面抽样预览（人工核对辅助）\n\n");
        out.push_str(&format!(
            "已生成 `{}`（{}×{} 共 {} 帧，约每 {:.2} 秒 1 帧，时间点见 `{}`）。\n抽样帧只帮助定位画面变化与节奏，不等于逐帧分镜/转场识别；未去水印、未绕过访问控制，画面构图与版权仍须人工核对原片。\n",
            preview.path,
            preview.columns,
            preview.rows,
            preview.frames,
            preview.interval_secs,
            preview.index_path
        ));
    }
    out.push_str("\n## 交付前审核清单\n\n");
    for group in &blueprint.review_checklist {
        out.push_str(&format!("### {}\n\n", group.area));
        for check in &group.checks {
            out.push_str(&format!("- [ ] {check}\n"));
        }
        out.push('\n');
    }
    out.trim_end().to_owned() + "\n"
}

fn slot_range(beat: &BeatSlot) -> String {
    match (beat.start_secs, beat.end_secs) {
        (Some(s), Some(e)) => format!("[{} → {}]", format_stamp(s), format_stamp(e)),
        (Some(s), None) => format!("[{} → ?]", format_stamp(s)),
        _ => "无时间戳".to_owned(),
    }
}

fn escape_cell(text: &str) -> String {
    text.replace('|', "\\|").replace('\n', " ")
}

// ---------------------------------------------------------------------------
// `extract --check-blueprint`：对用户/Agent 填完 new_text 的蓝图做离线回填校验。
// ---------------------------------------------------------------------------

pub(crate) const CHECK_SCHEMA: &str = "blueprint-check/v1";

/// 单拍新文案与参考句最长连续重合达到该字符数即提示疑似照搬。
const MIN_FLAGGED_LCS_CHARS: usize = 12;
/// 重合检测 DP 的输入上限（按 Unicode 字符计），避免超长粘贴拖慢校验。
const MAX_COMPARE_CHARS: usize = 400;

const CHECK_BOUNDARIES: &[&str] = &[
    "offline text rules only: no semantic review, no fact checking and no copyright review of images, fonts or music",
    "suggested_max_chars is a 5 CJK chars/sec heuristic; read the new text aloud against the actual slot",
    "reference overlap compares each beat's new_text only against its own ref_text (longest common substring >= 12 chars), not a web-wide similarity check",
    "copy_risk and diversion findings are pre-production gates, not legal advice; platform AI-declaration and human phone-preview rules still apply",
];

#[derive(Debug, Deserialize)]
pub(crate) struct FilledBlueprintInput {
    pub schema_version: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub beats: Vec<FilledBeatInput>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct FilledBeatInput {
    #[serde(default)]
    pub index: usize,
    #[serde(default)]
    pub ref_text: String,
    #[serde(default)]
    pub suggested_max_chars: usize,
    #[serde(default)]
    pub new_text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct BlueprintIssue {
    pub severity: &'static str,
    pub code: &'static str,
    pub beat_index: Option<usize>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct BlueprintCheckReport {
    pub schema_version: &'static str,
    pub blueprint_schema: String,
    pub input_path: String,
    pub title: String,
    pub status: &'static str,
    pub strict: bool,
    pub beats_total: usize,
    pub beats_filled: usize,
    pub error_count: usize,
    pub warning_count: usize,
    pub issues: Vec<BlueprintIssue>,
    pub boundaries: Vec<&'static str>,
}

pub(crate) fn check_filled_blueprint(
    input: &FilledBlueprintInput,
    input_path: &str,
    strict: bool,
) -> BlueprintCheckReport {
    let mut issues = Vec::new();
    let mut filled = 0usize;
    if input.beats.is_empty() {
        push_issue(
            &mut issues,
            "error",
            "no_beats",
            None,
            "蓝图没有任何节拍槽位：请先运行 moonpub extract <素材> --blueprint 生成".to_owned(),
        );
    }
    for (pos, beat) in input.beats.iter().enumerate() {
        let index = if beat.index == 0 { pos + 1 } else { beat.index };
        check_beat(beat, index, &mut filled, &mut issues);
    }
    let error_count = issues.iter().filter(|i| i.severity == "error").count();
    let warning_count = issues.len() - error_count;
    let status = if error_count > 0 {
        "fail"
    } else if warning_count > 0 {
        "warn"
    } else {
        "pass"
    };
    BlueprintCheckReport {
        schema_version: CHECK_SCHEMA,
        blueprint_schema: input.schema_version.clone(),
        input_path: input_path.to_owned(),
        title: input.title.clone(),
        status,
        strict,
        beats_total: input.beats.len(),
        beats_filled: filled,
        error_count,
        warning_count,
        issues,
        boundaries: CHECK_BOUNDARIES.to_vec(),
    }
}

fn check_beat(
    beat: &FilledBeatInput,
    index: usize,
    filled: &mut usize,
    issues: &mut Vec<BlueprintIssue>,
) {
    let new_text = beat.new_text.trim();
    if new_text.is_empty() {
        push_issue(
            issues,
            "error",
            "unfilled",
            Some(index),
            "new_text 仍为空，需换成自己的文案".to_owned(),
        );
        return;
    }
    *filled += 1;
    let chars = new_text.chars().count();
    if beat.suggested_max_chars > 0 && chars > beat.suggested_max_chars {
        push_issue(
            issues,
            "warning",
            "over_budget",
            Some(index),
            format!(
                "{chars} 字超过建议上限 {} 字（超 {} 字），口播可能超时，须朗读核对",
                beat.suggested_max_chars,
                chars - beat.suggested_max_chars
            ),
        );
    }
    let origin = format!("beat {index} new_text");
    let risk = copy_risk::scan_plain(new_text, &origin);
    let mut high_words: Vec<String> = risk
        .high_hits()
        .iter()
        .map(|hit| hit.word.clone())
        .collect();
    high_words.sort();
    high_words.dedup();
    if !high_words.is_empty() {
        push_issue(
            issues,
            "error",
            "copy_risk_high",
            Some(index),
            format!(
                "命中广告法高危词：{}（发布侧会硬拒）",
                join_words(&high_words)
            ),
        );
    }
    let mut notice_words: Vec<String> = risk
        .notice_hits()
        .iter()
        .map(|hit| hit.word.clone())
        .collect();
    notice_words.sort();
    notice_words.dedup();
    if !notice_words.is_empty() {
        push_issue(
            issues,
            "warning",
            "copy_risk_notice",
            Some(index),
            format!(
                "命中语境提示词：{}（按语境人工核对）",
                join_words(&notice_words)
            ),
        );
    }
    let mut diversion = Vec::new();
    crate::diversion::scan_field(&mut diversion, new_text, &origin);
    if !diversion.is_empty() {
        push_issue(
            issues,
            "error",
            "diversion",
            Some(index),
            format!(
                "命中站外导流/联系方式：{}（发布侧会硬拒，请删去联系方式与外链）",
                crate::diversion::list_findings(&diversion)
            ),
        );
    }
    let overlap = longest_common_substring_chars(new_text, &beat.ref_text);
    if overlap >= MIN_FLAGGED_LCS_CHARS {
        push_issue(
            issues,
            "warning",
            "ref_overlap",
            Some(index),
            format!(
                "与参考原文最长连续重合 {overlap} 字（≥{MIN_FLAGGED_LCS_CHARS}），疑似整段照搬，建议换成自己的表达"
            ),
        );
    }
}

fn push_issue(
    issues: &mut Vec<BlueprintIssue>,
    severity: &'static str,
    code: &'static str,
    beat_index: Option<usize>,
    message: String,
) {
    issues.push(BlueprintIssue {
        severity,
        code,
        beat_index,
        message,
    });
}

fn join_words(words: &[String]) -> String {
    let listed = words.iter().take(5).cloned().collect::<Vec<_>>().join("、");
    if words.len() > 5 {
        format!("{listed} 等 {} 处", words.len())
    } else {
        listed
    }
}

/// 单排 DP 求最长连续公共子串长度（按 Unicode 字符），输入各截断到 400 字。
pub(crate) fn longest_common_substring_chars(a: &str, b: &str) -> usize {
    let a_chars: Vec<char> = a.chars().take(MAX_COMPARE_CHARS).collect();
    let b_chars: Vec<char> = b.chars().take(MAX_COMPARE_CHARS).collect();
    let mut dp = vec![0usize; b_chars.len() + 1];
    let mut best = 0usize;
    for ca in &a_chars {
        let mut prev = 0usize;
        for (j, cb) in b_chars.iter().enumerate() {
            let saved = dp[j + 1];
            dp[j + 1] = if ca == cb { prev + 1 } else { 0 };
            best = best.max(dp[j + 1]);
            prev = saved;
        }
    }
    best
}

pub(crate) fn render_check_report(report: &BlueprintCheckReport) -> String {
    let mut out = String::from("blueprint-check\n");
    out.push_str(&format!(
        "  status: {} (strict={})\n",
        report.status, report.strict
    ));
    out.push_str(&format!("  input: {}\n", report.input_path));
    out.push_str(&format!(
        "  beats: {}/{} filled\n",
        report.beats_filled, report.beats_total
    ));
    out.push_str(&format!(
        "  errors: {}, warnings: {}\n",
        report.error_count, report.warning_count
    ));
    if !report.issues.is_empty() {
        out.push_str("  issues:\n");
        for issue in &report.issues {
            out.push_str(&format!(
                "    - [{}] {} ({}): {}\n",
                issue.severity,
                issue
                    .beat_index
                    .map_or("-".to_owned(), |i| format!("beat {i}")),
                issue.code,
                issue.message
            ));
        }
    }
    out.push_str("  files: blueprint-check.json / blueprint-check.md\n");
    out
}

pub(crate) fn render_check_markdown(report: &BlueprintCheckReport) -> String {
    let mut out = format!("# 蓝图回填校验报告：{}\n\n", report.title);
    out.push_str(&format!("- 输入：`{}`\n", report.input_path));
    out.push_str(&format!(
        "- 状态：**{}** · 严格模式：{} · 已填 {}/{} 拍 · 阻断 {} 项 / 提示 {} 项\n\n",
        report.status,
        if report.strict { "开" } else { "关" },
        report.beats_filled,
        report.beats_total,
        report.error_count,
        report.warning_count
    ));
    out.push_str("## 问题清单\n\n");
    if report.issues.is_empty() {
        out.push_str("- 未发现问题。\n");
    } else {
        for issue in &report.issues {
            out.push_str(&format!(
                "- [{} / `{}`] {}：{}\n",
                issue.severity,
                issue.code,
                issue
                    .beat_index
                    .map_or("全局".to_owned(), |i| format!("第 {i} 拍")),
                escape_cell(&issue.message)
            ));
        }
    }
    out.push_str("\n## 边界\n\n");
    for boundary in &report.boundaries {
        out.push_str(&format!("- {boundary}\n"));
    }
    out
}

// ---------------------------------------------------------------------------
// `extract --export-cards`：把校验通过的蓝图槽位导出为 moonpub cards 输入稿。
// 一拍对一卡：首拍进 :::intro / 封面，其余拍按 beat_index 顺序成为内页。
// ---------------------------------------------------------------------------

pub(crate) const CARDS_EXPORT_SCHEMA: &str = "blueprint-cards-export/v1";
pub(crate) const DEFAULT_CARDS_TITLE: &str = "做同款卡片稿";
pub(crate) const BRIEF_EXPORT_SCHEMA: &str = "blueprint-brief-export/v1";
pub(crate) const DEFAULT_BRIEF_TITLE: &str = "做同款写作简报";

#[derive(Debug, Clone, Serialize)]
pub(crate) struct CardsExportSummary {
    pub schema_version: &'static str,
    pub input_path: String,
    pub output_path: String,
    pub title: String,
    pub beats_total: usize,
    pub cards_expected: usize,
    pub declare_ai: bool,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct BriefExportSummary {
    pub schema_version: &'static str,
    pub input_path: String,
    pub output_path: String,
    pub title: String,
    pub beats_total: usize,
    pub beats_filled: usize,
    pub warnings: Vec<String>,
}

pub(crate) fn resolve_export_title(
    input: &FilledBlueprintInput,
    title_override: Option<&str>,
    default_title: &str,
) -> String {
    title_override
        .map(str::trim)
        .filter(|title| !title.is_empty())
        .or_else(|| {
            let title = input.title.trim();
            (!title.is_empty()).then_some(title)
        })
        .unwrap_or(default_title)
        .to_owned()
}

pub(crate) fn render_cards_source(
    input: &FilledBlueprintInput,
    title_override: Option<&str>,
    declare_ai: bool,
) -> String {
    let title = resolve_export_title(input, title_override, DEFAULT_CARDS_TITLE);
    let mut out = String::from("---\n");
    out.push_str(&format!("title: {}\n", escape_yaml_scalar(&title)));
    if declare_ai {
        out.push_str("ai_generated: true\n");
    }
    out.push_str("---\n\n");
    out.push_str(&format!("# {title}\n\n"));
    for (pos, beat) in input.beats.iter().enumerate() {
        let index = if beat.index == 0 { pos + 1 } else { beat.index };
        let body = escape_card_body(beat.new_text.trim());
        if pos == 0 {
            out.push_str(":::intro\n");
            out.push_str(&body);
            out.push_str("\n:::\n\n");
        } else {
            out.push_str(&format!("## 第 {index} 拍\n"));
            out.push_str(&body);
            out.push_str("\n\n");
        }
    }
    out.trim_end().to_owned() + "\n"
}

/// 把校验通过的槽位导出成一份离线写作简报：只收录用户自己填的 `new_text`
/// 与字数预算，不回显 `ref_text`，避免把参考原句直接喂给写作步骤。
pub(crate) fn render_write_brief(
    input: &FilledBlueprintInput,
    title_override: Option<&str>,
) -> String {
    let title = resolve_export_title(input, title_override, DEFAULT_BRIEF_TITLE);
    let mut out = format!("# {title}\n\n");
    out.push_str("> 写作简报：按下面每拍文案与字数上限写成文章；只借结构节奏，不照搬参考原句、画面、音乐或字体。\n\n");
    out.push_str("## 每拍文案\n\n");
    for (pos, beat) in input.beats.iter().enumerate() {
        let index = if beat.index == 0 { pos + 1 } else { beat.index };
        let budget = if beat.suggested_max_chars > 0 {
            format!("（建议 ≤ {} 字）", beat.suggested_max_chars)
        } else {
            String::new()
        };
        let text = brief_beat_text(beat.new_text.trim());
        out.push_str(&format!("{}. 第 {index} 拍{budget}：{text}\n", pos + 1));
    }
    out.push_str("\n## 写作提醒\n\n");
    out.push_str("- 字数上限是上限不是配额，素材撑不起就写短，不要为凑长度编内容。\n");
    out.push_str("- 只借参考的节奏与结构，不照搬参考原句、画面、音乐或字体；画面分镜/转场未自动恢复，须对照原片人工核对。\n");
    out.push_str("- 本简报由离线规则导出，不调用 AI、不生成文章；交给 `moonpub draft-from-inbox` 或 `moonpub write` 生成的文章会自动写入 `ai_generated: true`。\n");
    out.push_str(
        "- 发布前仍须通过平台 AI 声明、合规/导流检查与手机预览人工确认；本工具不会自动发布。\n",
    );
    out
}

fn brief_beat_text(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

pub(crate) fn render_brief_export_text(summary: &BriefExportSummary) -> String {
    let mut out = format!("brief-export: {}\n", summary.output_path);
    out.push_str(&format!("  title: {}\n", summary.title));
    out.push_str(&format!(
        "  beats: {} filled / {} total\n",
        summary.beats_filled, summary.beats_total
    ));
    out.push_str(&format!(
        "  warnings: {} (see blueprint-check.md)\n",
        summary.warnings.len()
    ));
    out.push_str(&format!(
        "  next: moonpub draft-from-inbox {}\n",
        summary.output_path
    ));
    out
}

fn escape_yaml_scalar(text: &str) -> String {
    let clean = text
        .replace(['\r', '\n'], " ")
        .replace('\\', "\\\\")
        .replace('"', "\\\"");
    format!("\"{clean}\"")
}

/// 防止单拍文案里的 `:::` 提前闭合 intro 围栏，或 `## ` 被 `cards` 误拆成多张内页。
fn escape_card_body(text: &str) -> String {
    text.lines()
        .map(|line| {
            let trimmed = line.trim();
            if trimmed == ":::" {
                "···".to_owned()
            } else if trimmed.starts_with("## ") {
                format!("\\{line}")
            } else {
                line.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub(crate) fn render_cards_export_text(summary: &CardsExportSummary) -> String {
    let mut out = format!("cards-export: {}\n", summary.output_path);
    out.push_str(&format!("  title: {}\n", summary.title));
    out.push_str(&format!(
        "  beats: {} -> cards: {} (cover 01 + inner 02..)\n",
        summary.beats_total, summary.cards_expected
    ));
    out.push_str(&format!("  declare_ai: {}\n", summary.declare_ai));
    out.push_str(&format!(
        "  warnings: {} (see blueprint-check.md)\n",
        summary.warnings.len()
    ));
    out.push_str(&format!("  next: moonpub cards {}\n", summary.output_path));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta(duration: Option<f64>) -> MetadataFile {
        MetadataFile {
            input: "local.srt".to_owned(),
            kind: "local-transcript".to_owned(),
            platform: "local".to_owned(),
            title: "参考片".to_owned(),
            author: None,
            description: None,
            duration_secs: duration,
            source_url: None,
            extractor: None,
            video_id: None,
            tags: Vec::new(),
            upload_date: None,
            thumbnail: None,
            subtitle_langs: Default::default(),
            extracted_at: String::new(),
        }
    }

    fn cue(secs: Option<f64>, text: &str) -> Cue {
        Cue {
            secs,
            end_secs: None,
            text: text.to_owned(),
        }
    }

    #[test]
    fn timestamped_cues_build_one_beat_per_cue_with_budget_and_empty_new_text() {
        let transcript = Transcript {
            cues: vec![
                cue(Some(0.0), "你还在熬夜剪片吗"),
                cue(Some(2.0), "先把结构拆出来"),
                cue(Some(6.0), "换成你的故事"),
            ],
            source: "local-subtitle".to_owned(),
            lang: None,
        };
        let bp = build_blueprint(&meta(Some(10.0)), Some(&transcript));
        assert_eq!(bp.schema_version, "extract-blueprint/v1");
        assert_eq!(bp.beats.len(), 3);
        assert_eq!(bp.beats[0].role, "opening");
        assert_eq!(bp.beats[0].duration_secs, Some(2.0));
        assert_eq!(bp.beats[0].suggested_max_chars, 10);
        assert_eq!(bp.beats[1].role, "body");
        assert_eq!(bp.beats[1].suggested_max_chars, 20);
        assert_eq!(bp.beats[2].role, "closing");
        assert_eq!(bp.beats[2].end_secs, Some(10.0));
        assert!(bp.beats.iter().all(|b| b.new_text.is_empty()));
        assert_eq!(bp.not_recovered.len(), 2);
        assert!(bp.not_recovered[0].contains("无字幕结束标签"));
        assert_eq!(bp.review_checklist.len(), 3);
    }

    #[test]
    fn missing_transcript_is_unrecovered_speech_not_assumed_silent() {
        let bp = build_blueprint(&meta(None), None);
        assert!(bp.beats.is_empty());
        assert_eq!(bp.not_recovered.len(), 2);
        assert!(bp.not_recovered[0].contains("未转写不等于原片无人声"));
        let md = render_markdown(&bp);
        assert!(md.contains("未恢复信息 not_recovered"));
        assert!(md.contains("无可用文稿（未转写不等于无人声）"));
    }

    #[test]
    fn non_monotonic_or_partial_timestamps_never_yield_zero_or_negative_budget() {
        let transcript = Transcript {
            cues: vec![
                cue(Some(5.0), "第一句"),
                cue(Some(5.0), "同秒第二句"),
                cue(Some(2.0), "乱序第三句"),
                cue(None, "无时间戳第四句"),
            ],
            source: "local-transcript".to_owned(),
            lang: None,
        };
        let bp = build_blueprint(&meta(Some(1.0)), Some(&transcript));
        assert!(
            bp.beats
                .iter()
                .all(|b| b.duration_secs.is_none_or(|d| d > 0.0))
        );
        assert!(bp.beats.iter().all(|b| b.suggested_max_chars >= 1));
        assert_eq!(bp.beats[0].end_secs, None);
        assert_eq!(bp.beats[0].suggested_max_chars, bp.beats[0].ref_chars);
        assert!(
            bp.not_recovered
                .iter()
                .any(|g| g.contains("部分文稿缺少时间戳"))
        );
        assert!(
            bp.not_recovered
                .iter()
                .any(|g| g.contains("末拍结束时间未恢复"))
        );
    }

    #[test]
    fn subtitle_end_tag_wins_over_next_start_and_marks_estimated_fallback_only() {
        let mut c1 = cue(Some(0.5), "第一句");
        c1.end_secs = Some(1.8);
        let c2 = cue(Some(2.0), "第二句");
        let bp = build_blueprint(
            &meta(None),
            Some(&Transcript {
                cues: vec![c1, c2],
                source: "local-subtitle".to_owned(),
                lang: None,
            }),
        );
        assert_eq!(bp.beats[0].end_secs, Some(1.8));
        assert_eq!(bp.beats[0].duration_secs, Some(1.3));
        assert_eq!(bp.beats[0].suggested_max_chars, 7); // 1.3 * 5 = 6.5 -> round = 7
        assert!(
            bp.not_recovered
                .iter()
                .any(|g| g.contains("无字幕结束标签"))
        );
        assert!(
            bp.not_recovered
                .iter()
                .any(|g| g.contains("末拍结束时间未恢复"))
        );
    }

    #[test]
    fn markdown_escapes_table_pipes_and_lists_three_review_areas() {
        let transcript = Transcript {
            cues: vec![cue(Some(3661.0), "用 | 分隔的一句话")],
            source: "local-subtitle".to_owned(),
            lang: None,
        };
        let bp = build_blueprint(&meta(Some(3663.0)), Some(&transcript));
        let md = render_markdown(&bp);
        assert!(md.contains("[1:01:01 → 1:01:03]"));
        assert!(md.contains("用 \\| 分隔的一句话"));
        assert!(md.contains("### 结构与节奏"));
        assert!(md.contains("### 原创与事实"));
        assert!(md.contains("### 合规与发布门禁"));
        assert!(!md.contains("照抄 ref_text |"));
    }

    fn filled_input(beats: Vec<FilledBeatInput>) -> FilledBlueprintInput {
        FilledBlueprintInput {
            schema_version: BLUEPRINT_SCHEMA.to_owned(),
            title: "测试蓝图".to_owned(),
            beats,
        }
    }

    fn filled_beat(ref_text: &str, budget: usize, new_text: &str) -> FilledBeatInput {
        FilledBeatInput {
            index: 0,
            ref_text: ref_text.to_owned(),
            suggested_max_chars: budget,
            new_text: new_text.to_owned(),
        }
    }

    #[test]
    fn check_flags_unfilled_budget_copy_risk_diversion_and_reference_overlap() {
        let input = filled_input(vec![
            filled_beat("大部分人做视频顺序反了", 12, "   "),
            filled_beat(
                "先拆结构再填自己的素材然后再录口播",
                8,
                "全网第一最好用教程加微信咨询先拆结构再填自己的素材然后再录口播",
            ),
        ]);
        let report = check_filled_blueprint(&input, "blueprint.json", true);
        assert_eq!(report.schema_version, CHECK_SCHEMA);
        assert_eq!(report.status, "fail");
        assert_eq!(report.beats_filled, 1);
        assert_eq!(report.error_count, 3);
        assert_eq!(report.warning_count, 3);
        let codes: Vec<&str> = report.issues.iter().map(|i| i.code).collect();
        assert_eq!(
            codes,
            vec![
                "unfilled",
                "over_budget",
                "copy_risk_high",
                "copy_risk_notice",
                "diversion",
                "ref_overlap"
            ]
        );
        assert!(render_check_report(&report).contains("status: fail (strict=true)"));
        assert!(render_check_markdown(&report).contains("阻断 3 项 / 提示 3 项"));
    }

    #[test]
    fn clean_filled_blueprint_passes_with_zero_issues() {
        let input = filled_input(vec![
            filled_beat("大部分人做视频顺序反了", 12, "先拆结构，再换内容"),
            filled_beat("先拆结构再填自己的素材", 20, "用自己的案例重讲一遍"),
        ]);
        let report = check_filled_blueprint(&input, "blueprint.json", false);
        assert_eq!(report.status, "pass");
        assert_eq!(report.beats_filled, 2);
        assert!(report.issues.is_empty());
        assert!(render_check_markdown(&report).contains("未发现问题"));
    }

    #[test]
    fn longest_common_substring_counts_unicode_chars_and_caps_input() {
        assert_eq!(
            longest_common_substring_chars("abc你好世界def", "xx你好世界yy"),
            4
        );
        assert_eq!(longest_common_substring_chars("甲😀乙", "乙😀甲"), 1);
        let long = "字".repeat(MAX_COMPARE_CHARS + 50);
        assert_eq!(
            longest_common_substring_chars(&long, &long),
            MAX_COMPARE_CHARS
        );
    }

    fn export_input(beats: Vec<(&str, &str)>) -> FilledBlueprintInput {
        FilledBlueprintInput {
            schema_version: BLUEPRINT_SCHEMA.to_owned(),
            title: "参考：\"怎么拍\"".to_owned(),
            beats: beats
                .into_iter()
                .enumerate()
                .map(|(pos, (ref_text, new_text))| FilledBeatInput {
                    index: pos + 1,
                    ref_text: ref_text.to_owned(),
                    suggested_max_chars: 40,
                    new_text: new_text.to_owned(),
                })
                .collect(),
        }
    }

    #[test]
    fn cards_source_maps_first_beat_to_intro_and_rest_to_sections() {
        let input = export_input(vec![
            ("原句1", "首拍文案"),
            ("原句2", "第二拍文案"),
            ("原句3", "第三拍文案"),
        ]);
        let md = render_cards_source(&input, None, false);
        assert!(
            md.starts_with("---\ntitle: \"参考：\\\"怎么拍\\\"\"\n---\n\n# 参考：\"怎么拍\"\n\n")
        );
        assert!(md.contains(":::intro\n首拍文案\n:::\n\n"));
        assert!(md.contains("## 第 2 拍\n第二拍文案\n\n"));
        assert!(md.contains("## 第 3 拍\n第三拍文案\n"));
        assert!(!md.contains("ai_generated"));
        let declared = render_cards_source(&input, Some("自定义标题"), true);
        assert!(declared.contains("title: \"自定义标题\"\nai_generated: true\n"));
        assert!(declared.contains("# 自定义标题\n"));
    }

    #[test]
    fn cards_source_neutralizes_intro_fence_and_heading_lines() {
        let input = export_input(vec![("原句", ":::\n## 伪标题\n正文"), ("原句2", "正常")]);
        let md = render_cards_source(&input, None, false);
        assert_eq!(md.matches(":::").count(), 2);
        assert!(md.contains("···\n\\## 伪标题\n正文"));
        assert!(md.contains("## 第 2 拍\n正常"));
    }

    #[test]
    fn write_brief_renders_filled_beats_without_echoing_reference_text() {
        let input = export_input(vec![
            ("参考原句不要出现", "首拍文案\n\n第二行"),
            ("另一句参考", "第二拍文案"),
        ]);
        let md = render_write_brief(&input, None);
        assert!(md.starts_with("# 参考：\"怎么拍\"\n\n"));
        assert!(md.contains("1. 第 1 拍（建议 ≤ 40 字）：首拍文案 第二行\n"));
        assert!(md.contains("2. 第 2 拍（建议 ≤ 40 字）：第二拍文案\n"));
        assert!(md.contains("## 写作提醒\n"));
        assert!(md.contains("不调用 AI、不生成文章"));
        assert!(md.contains("手机预览人工确认"));
        assert!(!md.contains("参考原句不要出现"));
        assert!(!md.contains("另一句参考"));
        let overridden = render_write_brief(&input, Some("我的简报"));
        assert!(overridden.starts_with("# 我的简报\n\n"));
        let untitled = FilledBlueprintInput {
            title: "  ".to_owned(),
            beats: Vec::new(),
            schema_version: BLUEPRINT_SCHEMA.to_owned(),
        };
        assert!(render_write_brief(&untitled, None).starts_with("# 做同款写作简报\n\n"));
    }

    #[test]
    fn brief_export_text_points_to_draft_from_inbox() {
        let summary = BriefExportSummary {
            schema_version: BRIEF_EXPORT_SCHEMA,
            input_path: "bp.json".to_owned(),
            output_path: "bp.brief.md".to_owned(),
            title: "标题".to_owned(),
            beats_total: 2,
            beats_filled: 2,
            warnings: Vec::new(),
        };
        let text = render_brief_export_text(&summary);
        assert!(text.contains("brief-export: bp.brief.md"));
        assert!(text.contains("beats: 2 filled / 2 total"));
        assert!(text.contains("next: moonpub draft-from-inbox bp.brief.md"));
    }
}
