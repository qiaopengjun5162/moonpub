//! AI 标识按制作环节拆分：文案/图片/音频/视频逐项记录，随回执留档。
//! 借 Apple Music 四项自报形状（动态转述，未核官方原文）；单个总开关
//! 不能替代逐项记录，标不标决定权在用户，但决定必须有记录。

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Segment {
    Text,
    Image,
    Audio,
    Video,
}

impl Segment {
    pub const ALL: [Self; 4] = [Self::Text, Self::Image, Self::Audio, Self::Video];
    pub fn id(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Image => "image",
            Self::Audio => "audio",
            Self::Video => "video",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Text => "文案",
            Self::Image => "图片",
            Self::Audio => "音频",
            Self::Video => "视频",
        }
    }
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "text" | "copy" | "文案" => Some(Self::Text),
            "image" | "cover" | "图片" | "封面" => Some(Self::Image),
            "audio" | "recording" | "composition" | "音频" | "录音" | "作曲" => {
                Some(Self::Audio)
            }
            "video" | "视频" => Some(Self::Video),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SegmentKind {
    Generated,
    Assisted,
    Human,
}

impl SegmentKind {
    pub fn id(self) -> &'static str {
        match self {
            Self::Generated => "ai_generated",
            Self::Assisted => "ai_assisted",
            Self::Human => "human",
        }
    }
}

/// 标识决定：已标识，或未标识并写明理由（决定权在用户，记录不可缺）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LabelDecision {
    Labeled,
    NotLabeled { reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SegmentRecord {
    pub segment: Segment,
    pub kind: SegmentKind,
    /// 生成记录：工具或模型名。AI 生成/辅助必填，纯人工不得有。
    pub generation_record: Option<String>,
    /// 标识决定。AI 生成/辅助必填，纯人工不得声称已标识。
    pub decision: Option<LabelDecision>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SegmentReport {
    /// 逐环节回执行，随发布回执留档。
    pub receipt_lines: Vec<String>,
}

/// 校验四环节记录齐全且自洽；任一问题逐项点名返回。
pub fn validate(records: &[SegmentRecord]) -> Result<SegmentReport, Vec<String>> {
    let mut errors = Vec::new();
    for seg in Segment::ALL {
        let count = records.iter().filter(|r| r.segment == seg).count();
        if count == 0 {
            errors.push(format!(
                "{}环节缺记录：总开关不能替代逐项声明，无此环节也须显式标纯人工",
                seg.label()
            ));
        } else if count > 1 {
            errors.push(format!("{}环节记录重复 {} 条", seg.label(), count));
        }
    }
    for r in records {
        let name = r.segment.label();
        match r.kind {
            SegmentKind::Generated | SegmentKind::Assisted => {
                match &r.generation_record {
                    Some(g) if !g.trim().is_empty() => {}
                    _ => errors.push(format!("{name}环节为 AI 生成/辅助但缺生成记录")),
                }
                match &r.decision {
                    None => errors.push(format!("{name}环节缺标识决定记录")),
                    Some(LabelDecision::NotLabeled { reason })
                        if reason.trim().is_empty() =>
                    {
                        errors.push(format!("{name}环节未标识但未写理由"));
                    }
                    _ => {}
                }
            }
            SegmentKind::Human => {
                let has_gen = r
                    .generation_record
                    .as_deref()
                    .is_some_and(|g| !g.trim().is_empty());
                if has_gen {
                    errors.push(format!("{name}环节标纯人工却带生成记录，矛盾"));
                }
                if matches!(r.decision, Some(LabelDecision::Labeled)) {
                    errors.push(format!("{name}环节纯人工不得声称已做 AI 标识"));
                }
            }
        }
    }
    if !errors.is_empty() {
        return Err(errors);
    }
    let receipt_lines = Segment::ALL
        .iter()
        .map(|seg| {
            let r = records.iter().find(|r| r.segment == *seg).expect("checked");
            let decision = match &r.decision {
                Some(LabelDecision::Labeled) => "已标识".to_owned(),
                Some(LabelDecision::NotLabeled { reason }) => {
                    format!("未标识（{reason}）")
                }
                None => "无需标识".to_owned(),
            };
            let gen = r.generation_record.as_deref().unwrap_or("-");
            format!(
                "{}: {} / {} / 生成记录 {}",
                seg.label(),
                r.kind.id(),
                decision,
                gen
            )
        })
        .collect();
    Ok(SegmentReport { receipt_lines })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn human(segment: Segment) -> SegmentRecord {
        SegmentRecord {
            segment,
            kind: SegmentKind::Human,
            generation_record: None,
            decision: None,
        }
    }
    fn ai(segment: Segment) -> SegmentRecord {
        SegmentRecord {
            segment,
            kind: SegmentKind::Generated,
            generation_record: Some("model-x".into()),
            decision: Some(LabelDecision::Labeled),
        }
    }
    fn full() -> Vec<SegmentRecord> {
        vec![
            ai(Segment::Text),
            ai(Segment::Image),
            human(Segment::Audio),
            human(Segment::Video),
        ]
    }

    #[test]
    fn full_records_pass_with_receipt_lines() {
        let report = validate(&full()).unwrap();
        assert_eq!(report.receipt_lines.len(), 4);
        assert!(report.receipt_lines[0].contains("文案"));
    }

    #[test]
    fn missing_segment_named() {
        let mut v = full();
        v.pop();
        let errs = validate(&v).unwrap_err();
        assert!(errs.iter().any(|e| e.contains("视频")));
    }

    #[test]
    fn duplicate_segment_rejected() {
        let mut v = full();
        v.push(human(Segment::Text));
        assert!(validate(&v).is_err());
    }

    #[test]
    fn ai_without_generation_record_rejected() {
        let mut v = full();
        v[0].generation_record = None;
        assert!(validate(&v).is_err());
    }

    #[test]
    fn ai_without_decision_rejected() {
        let mut v = full();
        v[1].decision = None;
        assert!(validate(&v).is_err());
    }

    #[test]
    fn not_labeled_needs_reason() {
        let mut v = full();
        v[0].decision = Some(LabelDecision::NotLabeled {
            reason: " ".into(),
        });
        assert!(validate(&v).is_err());
        v[0].decision = Some(LabelDecision::NotLabeled {
            reason: "平台无此入口".into(),
        });
        assert!(validate(&v).is_ok());
    }

    #[test]
    fn human_with_generation_record_contradiction() {
        let mut v = full();
        v[2].generation_record = Some("model-x".into());
        assert!(validate(&v).is_err());
    }

    #[test]
    fn human_claiming_labeled_rejected() {
        let mut v = full();
        v[3].decision = Some(LabelDecision::Labeled);
        assert!(validate(&v).is_err());
    }

    #[test]
    fn parse_apple_terms_maps_to_segments() {
        assert_eq!(Segment::parse("cover"), Some(Segment::Image));
        assert_eq!(Segment::parse("recording"), Some(Segment::Audio));
        assert_eq!(Segment::parse("作曲"), Some(Segment::Audio));
        assert_eq!(Segment::parse("unknown"), None);
    }
}
