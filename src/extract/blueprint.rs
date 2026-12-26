//! `extract --blueprint`：把参考文稿切成「做同款」节拍槽位（beat slots）与审核清单。
//!
//! 纯离线、零 AI 成本：只重排已有的 `Transcript` 与元数据，不做逐帧视觉分析，不调用模型，
//! 也绝不把参考原文自动填进 `new_text`。借鉴的是「参考 → 结构槽位 → 换新内容 → 分段审核」
//! 这一通用工作流思想（本文件代码与文案均为 MoonPub 独立编写），外部非 MIT/Apache 兼容许可
//! 项目的源码、模板与提示词一律不复制。

use serde::Serialize;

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
}
