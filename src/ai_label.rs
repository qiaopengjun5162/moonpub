//! 逐平台 AI 标识闸门：内容标记（AI 生成 / AI 辅助 / 纯人工）来自用户在
//! frontmatter 的显式声明，逐平台声明来自 `ai_declared` 清单；一个平台的
//! 声明不能替代另一个，缺声明只拦对应平台。系统不臆测、不自动冒充已声明。

use serde_json::{Value, json};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LabelPlatform {
    Wechat,
    Douyin,
    Kuaishou,
    Xhs,
}

impl LabelPlatform {
    pub const ALL: [Self; 4] = [Self::Wechat, Self::Douyin, Self::Kuaishou, Self::Xhs];
    pub fn id(self) -> &'static str {
        match self {
            Self::Wechat => "wechat",
            Self::Douyin => "douyin",
            Self::Kuaishou => "kuaishou",
            Self::Xhs => "xhs",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Wechat => "公众号",
            Self::Douyin => "抖音",
            Self::Kuaishou => "快手",
            Self::Xhs => "小红书",
        }
    }
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "wechat" | "公众号" | "微信公众号" => Some(Self::Wechat),
            "douyin" | "dy" | "抖音" => Some(Self::Douyin),
            "kuaishou" | "ks" | "快手" => Some(Self::Kuaishou),
            "xhs" | "xiaohongshu" | "小红书" => Some(Self::Xhs),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContentKind {
    Generated,
    Assisted,
    Human,
    Unmarked,
}

impl ContentKind {
    pub fn id(self) -> &'static str {
        match self {
            Self::Generated => "ai_generated",
            Self::Assisted => "ai_assisted",
            Self::Human => "human",
            Self::Unmarked => "unmarked",
        }
    }
    /// frontmatter `ai_content` 优先；旧 `ai_generated: true` / `--ai` 等价 AI 生成。
    pub fn resolve(ai_content: Option<&str>, legacy_ai_generated: bool) -> Self {
        match ai_content
            .map(str::trim)
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("generated" | "ai_generated" | "ai-generated" | "生成") => Self::Generated,
            Some("assisted" | "ai_assisted" | "ai-assisted" | "辅助") => Self::Assisted,
            Some("human" | "manual" | "纯人工" | "人工") => {
                if legacy_ai_generated {
                    Self::Generated
                } else {
                    Self::Human
                }
            }
            _ if legacy_ai_generated => Self::Generated,
            _ => Self::Unmarked,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GateResult {
    pub platform: LabelPlatform,
    /// passed / blocked / not_applicable
    pub status: &'static str,
    pub reason: String,
}

pub fn check(kind: ContentKind, declared: &[String], targets: &[LabelPlatform]) -> Vec<GateResult> {
    let declared: Vec<LabelPlatform> = declared
        .iter()
        .filter_map(|d| LabelPlatform::parse(d))
        .collect();
    targets.iter().map(|&platform| {
        let (status, reason) = match kind {
            ContentKind::Human => ("not_applicable", "纯人工内容，无需 AI 声明".to_owned()),
            ContentKind::Unmarked => ("unmarked", format!("{}：内容未标记 ai_content（generated/assisted/human），请标记后核查声明", platform.label())),
            ContentKind::Generated | ContentKind::Assisted => {
                if declared.contains(&platform) {
                    ("passed", format!("{} 已在 ai_declared 清单中声明", platform.label()))
                } else {
                    ("blocked", format!("{} 缺 AI 声明（ai_declared 未包含 {}），该平台发布被拦下；其他平台声明不能替代", platform.label(), platform.id()))
                }
            }
        };
        GateResult { platform, status, reason }
    }).collect()
}

pub fn gate_json(kind: ContentKind, results: &[GateResult]) -> Value {
    json!({
        "content_kind": kind.id(),
        "platforms": results.iter().map(|r| json!({
            "platform": r.platform.id(),
            "label": r.platform.label(),
            "status": r.status,
            "reason": r.reason,
        })).collect::<Vec<_>>(),
        "blocked_platforms": results.iter().filter(|r| r.status == "blocked").map(|r| r.platform.id()).collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn declared(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn missing_declaration_blocks_only_that_platform() {
        let r = check(
            ContentKind::Generated,
            &declared(&["douyin"]),
            &[LabelPlatform::Douyin, LabelPlatform::Xhs],
        );
        assert_eq!(r[0].status, "passed");
        assert_eq!(r[1].status, "blocked");
        assert!(r[1].reason.contains("小红书"));
    }
    #[test]
    fn all_declared_passes_and_declaration_does_not_substitute() {
        let r = check(
            ContentKind::Assisted,
            &declared(&["wechat", "douyin", "kuaishou", "xhs"]),
            &LabelPlatform::ALL,
        );
        assert!(r.iter().all(|x| x.status == "passed"));
        let r = check(
            ContentKind::Generated,
            &declared(&["wechat"]),
            &LabelPlatform::ALL,
        );
        assert_eq!(r.iter().filter(|x| x.status == "blocked").count(), 3);
    }
    #[test]
    fn human_not_applicable_unmarked_flagged() {
        assert!(
            check(ContentKind::Human, &[], &LabelPlatform::ALL)
                .iter()
                .all(|x| x.status == "not_applicable")
        );
        assert!(
            check(
                ContentKind::Unmarked,
                &declared(&["douyin"]),
                &LabelPlatform::ALL
            )
            .iter()
            .all(|x| x.status == "unmarked")
        );
    }
    #[test]
    fn resolve_kinds_and_legacy() {
        assert_eq!(
            ContentKind::resolve(Some("assisted"), false),
            ContentKind::Assisted
        );
        assert_eq!(
            ContentKind::resolve(Some("human"), true),
            ContentKind::Generated
        );
        assert_eq!(ContentKind::resolve(None, true), ContentKind::Generated);
        assert_eq!(ContentKind::resolve(None, false), ContentKind::Unmarked);
    }
}
