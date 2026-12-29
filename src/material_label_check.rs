//! 素材级 AI 标识核查：在逐平台声明闸门（`ai_label`）之上，逐个素材量
//! 显式标识与隐式元数据。只核查已声明 AI 生成 / AI 辅助的素材，是否标识
//! 的决定权仍归用户；纯人工与未声明素材不被强制要求标识。缺项或无法
//! 测量一律拦下并写明原因，不得默认通过。结论只覆盖可测量的尺寸、时长
//! 与元数据字段齐全与否，不宣称素材整体满足全部法规要求。

use serde_json::{Value, json};

use crate::ai_label::ContentKind;

/// 图片显式标识高度下限：最短边的 5%。
pub const IMAGE_LABEL_MIN_RATIO_DENOMINATOR: u64 = 20;
/// 视频显式标识最短持续秒数。
pub const VIDEO_LABEL_MIN_SECS: f64 = 2.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MaterialKind {
    Image,
    Video,
}

impl MaterialKind {
    pub fn id(self) -> &'static str {
        match self {
            Self::Image => "image",
            Self::Video => "video",
        }
    }
}

/// 隐式元数据三项：内容属性、提供者、内容编号。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LabelMetadata {
    pub content_attribute: Option<String>,
    pub provider: Option<String>,
    pub content_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Material {
    pub id: String,
    pub kind: MaterialKind,
    pub content: ContentKind,
    /// 图片宽高（像素）；量不到为 None。
    pub image_size: Option<(u32, u32)>,
    /// 图片显式标识高度（像素）；无标识或量不到为 None。
    pub image_label_height: Option<u32>,
    /// 视频显式标识持续秒数；无标识或量不到为 None。
    pub video_label_secs: Option<f64>,
    pub metadata: LabelMetadata,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckItem {
    pub name: &'static str,
    /// passed / blocked / not_applicable
    pub status: &'static str,
    /// 测量值或字段值；无法测量时写明。
    pub measured: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MaterialResult {
    pub material_id: String,
    pub kind: MaterialKind,
    /// passed / blocked / not_applicable
    pub status: &'static str,
    pub items: Vec<CheckItem>,
}

fn item(name: &'static str, status: &'static str, measured: String, reason: String) -> CheckItem {
    CheckItem {
        name,
        status,
        measured,
        reason,
    }
}

fn explicit_item(m: &Material) -> CheckItem {
    match m.kind {
        MaterialKind::Image => match (m.image_size, m.image_label_height) {
            (Some((w, h)), Some(label)) if w > 0 && h > 0 => {
                let shortest = u64::from(w.min(h));
                let required = shortest.div_ceil(IMAGE_LABEL_MIN_RATIO_DENOMINATOR);
                let measured = format!(
                    "标识高 {label}px / 最短边 {shortest}px（{:.2}%），要求 ≥{required}px（5%）",
                    f64::from(label) * 100.0 / shortest as f64
                );
                if u64::from(label) * IMAGE_LABEL_MIN_RATIO_DENOMINATOR >= shortest {
                    item(
                        "explicit_label",
                        "passed",
                        measured,
                        "图片标识高度达到最短边 5%".to_owned(),
                    )
                } else {
                    item(
                        "explicit_label",
                        "blocked",
                        measured,
                        "图片标识高度小于最短边 5%，拦下".to_owned(),
                    )
                }
            }
            _ => item(
                "explicit_label",
                "blocked",
                "无法测量".to_owned(),
                "图片尺寸或标识高度无法测量，拦下，不得默认通过".to_owned(),
            ),
        },
        MaterialKind::Video => match m.video_label_secs {
            Some(secs) if secs.is_finite() && secs > 0.0 => {
                let measured = format!("标识持续 {secs:.2}s，要求 ≥{VIDEO_LABEL_MIN_SECS:.2}s");
                if secs >= VIDEO_LABEL_MIN_SECS {
                    item(
                        "explicit_label",
                        "passed",
                        measured,
                        "视频标识持续达到 2 秒".to_owned(),
                    )
                } else {
                    item(
                        "explicit_label",
                        "blocked",
                        measured,
                        "视频标识持续不足 2 秒，拦下".to_owned(),
                    )
                }
            }
            _ => item(
                "explicit_label",
                "blocked",
                "无法测量".to_owned(),
                "视频标识时长无法测量，拦下，不得默认通过".to_owned(),
            ),
        },
    }
}

fn metadata_items(md: &LabelMetadata) -> Vec<CheckItem> {
    [
        (
            "metadata_content_attribute",
            "内容属性",
            &md.content_attribute,
        ),
        ("metadata_provider", "提供者", &md.provider),
        ("metadata_content_id", "内容编号", &md.content_id),
    ]
    .into_iter()
    .map(
        |(name, label, value)| match value.as_deref().map(str::trim) {
            Some(v) if !v.is_empty() => {
                item(name, "passed", v.to_owned(), format!("元数据{label}齐全"))
            }
            _ => item(
                name,
                "blocked",
                "缺失".to_owned(),
                format!("元数据{label}缺失，拦下"),
            ),
        },
    )
    .collect()
}

/// 核查单个素材。纯人工 / 未声明不强制；已声明 AI 的逐项量，任一拦下
/// 则素材整体 blocked。
pub fn check_material(m: &Material) -> MaterialResult {
    let items = match m.content {
        ContentKind::Human => vec![item(
            "explicit_label",
            "not_applicable",
            "纯人工".to_owned(),
            "纯人工素材，不强制要求 AI 标识".to_owned(),
        )],
        ContentKind::Unmarked => vec![item(
            "explicit_label",
            "not_applicable",
            "未声明".to_owned(),
            "未声明为 AI 生成/辅助，不在此核查；是否标识由用户决定".to_owned(),
        )],
        ContentKind::Generated | ContentKind::Assisted => {
            let mut items = vec![explicit_item(m)];
            items.extend(metadata_items(&m.metadata));
            items
        }
    };
    let status = if items.iter().any(|i| i.status == "blocked") {
        "blocked"
    } else if items.iter().all(|i| i.status == "not_applicable") {
        "not_applicable"
    } else {
        "passed"
    };
    MaterialResult {
        material_id: m.id.clone(),
        kind: m.kind,
        status,
        items,
    }
}

pub fn check_all(materials: &[Material]) -> Vec<MaterialResult> {
    materials.iter().map(check_material).collect()
}

/// 预演（dry-run）回执 JSON：逐素材逐项显示测量值与结论。
pub fn receipt_json(results: &[MaterialResult]) -> Value {
    json!({
        "material_label_check": {
            "scope": "只覆盖显式标识尺寸/时长与隐式元数据三项字段，不宣称整体法规合规",
            "blocked_materials": results.iter().filter(|r| r.status == "blocked").map(|r| r.material_id.clone()).collect::<Vec<_>>(),
            "materials": results.iter().map(|r| json!({
                "id": r.material_id,
                "kind": r.kind.id(),
                "status": r.status,
                "items": r.items.iter().map(|i| json!({
                    "name": i.name,
                    "status": i.status,
                    "measured": i.measured,
                    "reason": i.reason,
                })).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
        }
    })
}

/// 预演回执文本样例渲染：一行一项，缺项原因可读。
pub fn receipt_text(results: &[MaterialResult]) -> String {
    let mut out = String::from("素材标识核查（预演回执）\n");
    for r in results {
        out.push_str(&format!(
            "- {} [{}] {}\n",
            r.material_id,
            r.kind.id(),
            r.status
        ));
        for i in &r.items {
            out.push_str(&format!(
                "  - {}: {}（{}）{}\n",
                i.name, i.status, i.measured, i.reason
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn full_metadata() -> LabelMetadata {
        LabelMetadata {
            content_attribute: Some("ai_generated".to_owned()),
            provider: Some("moonpub".to_owned()),
            content_id: Some("mp-2026-001".to_owned()),
        }
    }

    fn image(label: Option<u32>) -> Material {
        Material {
            id: "cover.png".to_owned(),
            kind: MaterialKind::Image,
            content: ContentKind::Generated,
            image_size: Some((1080, 1350)),
            image_label_height: label,
            video_label_secs: None,
            metadata: full_metadata(),
        }
    }

    fn video(secs: Option<f64>) -> Material {
        Material {
            id: "clip.mp4".to_owned(),
            kind: MaterialKind::Video,
            content: ContentKind::Assisted,
            image_size: None,
            image_label_height: None,
            video_label_secs: secs,
            metadata: full_metadata(),
        }
    }

    #[test]
    fn compliant_image_and_video_pass() {
        // 最短边 1080，5% = 54px，标识 54px 恰达标。
        assert_eq!(check_material(&image(Some(54))).status, "passed");
        assert_eq!(check_material(&video(Some(2.0))).status, "passed");
    }

    #[test]
    fn small_image_label_blocked() {
        let r = check_material(&image(Some(53)));
        assert_eq!(r.status, "blocked");
        assert!(r.items[0].reason.contains("小于最短边 5%"));
    }

    #[test]
    fn short_video_label_blocked() {
        let r = check_material(&video(Some(1.99)));
        assert_eq!(r.status, "blocked");
        assert!(r.items[0].reason.contains("不足 2 秒"));
    }

    #[test]
    fn each_missing_metadata_field_blocked() {
        for clear in 0..3 {
            let mut m = image(Some(60));
            match clear {
                0 => m.metadata.content_attribute = None,
                1 => m.metadata.provider = Some("  ".to_owned()),
                _ => m.metadata.content_id = None,
            }
            let r = check_material(&m);
            assert_eq!(r.status, "blocked", "field {clear}");
            assert_eq!(r.items.iter().filter(|i| i.status == "blocked").count(), 1);
        }
    }

    #[test]
    fn unmeasurable_blocked_not_default_pass() {
        assert_eq!(check_material(&image(None)).status, "blocked");
        let mut m = image(Some(60));
        m.image_size = None;
        assert_eq!(check_material(&m).status, "blocked");
        assert_eq!(check_material(&video(None)).status, "blocked");
        assert_eq!(check_material(&video(Some(f64::NAN))).status, "blocked");
    }

    #[test]
    fn human_and_unmarked_not_forced() {
        let mut m = image(None);
        m.content = ContentKind::Human;
        m.metadata = LabelMetadata::default();
        assert_eq!(check_material(&m).status, "not_applicable");
        m.content = ContentKind::Unmarked;
        assert_eq!(check_material(&m).status, "not_applicable");
    }

    #[test]
    fn receipt_shows_measurements_and_block_reason() {
        let results = check_all(&[image(Some(60)), video(Some(1.0))]);
        let text = receipt_text(&results);
        assert!(text.contains("标识高 60px"));
        assert!(text.contains("内容属性"));
        assert!(text.contains("不足 2 秒"));
        let v = receipt_json(&results);
        assert_eq!(
            v["material_label_check"]["blocked_materials"],
            json!(["clip.mp4"])
        );
    }
}
