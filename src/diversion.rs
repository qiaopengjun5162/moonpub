//! 直发车道的站外导流 / 联系方式共享红线。
//!
//! 背景（2026-12-25）：`xhs-longform` 先落地了导流词表 + 裸域名检测，
//! 随后 `xhs-skill-upload`、`douyin-article`、`bili article` 也要重扫真正
//! 要发出的文字。把词表与 `word@origin` 命中口径收在一处，避免各车道各自
//! 加词、改文案时漂移；平台理由与修改提示由调用方按场景传入。
//! 与 `xhs_package::FORBIDDEN` 刻意不共用：包级词表还含地域隐私词与
//! 「公众号」这类主题词，整篇文章或 Skill 介绍里容易误伤。

use serde::Serialize;

/// 站外导流 / 联系方式命中，同 `word@origin` 只记一次；预演警告，`--execute` 硬拒。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DiversionFinding {
    pub word: String,
    pub origin: String,
}

/// 在任何语境下都属导流或联系方式的词，外加共享的裸域名检测
/// （`crate::bare_domains`）。
pub const DIVERSION_TERMS: &[&str] = &[
    "扫码",
    "加我",
    "加微信",
    "微信号",
    "私聊",
    "私信",
    "二维码",
    "vx",
    "http://",
    "https://",
    "www.",
    "电话",
    "手机号",
    "+86",
];

fn push_finding(findings: &mut Vec<DiversionFinding>, word: String, origin: String) {
    let finding = DiversionFinding { word, origin };
    if !findings.contains(&finding) {
        findings.push(finding);
    }
}

/// 扫一个字段：导流词大小写不敏感 + 裸域名（`github.com` 也算，与 `xhs-package` 同尺）。
pub fn scan_field(findings: &mut Vec<DiversionFinding>, text: &str, origin: &str) {
    let lower = text.to_lowercase();
    for term in DIVERSION_TERMS {
        if lower.contains(&term.to_lowercase()) {
            push_finding(findings, (*term).to_owned(), origin.to_owned());
        }
    }
    for hit in crate::bare_domains::bare_domain_hits(text) {
        push_finding(findings, hit, origin.to_owned());
    }
}

/// 最多列 5 条 `word@origin`，超出只报总数。
pub fn list_findings(findings: &[DiversionFinding]) -> String {
    const MAX_LISTED: usize = 5;
    let listed: Vec<String> = findings
        .iter()
        .take(MAX_LISTED)
        .map(|f| format!("{}@{}", f.word, f.origin))
        .collect();
    if findings.len() > MAX_LISTED {
        format!("{} 等 {} 处", listed.join("、"), findings.len())
    } else {
        listed.join("、")
    }
}

/// 小红书的平台理由（沿用已落地的措辞）。
pub const XHS_PLATFORM_REASON: &str = "小红书对站外导流（微信/二维码/外链/电话）有违规判定先例";
/// 其它直发车道的保守理由：不臆造具体平台判例，只声明风控风险。
pub const DIRECT_LANE_PLATFORM_REASON: &str =
    "站外导流与联系方式属平台违规风险，自动发布前须人工确认";

/// 预演警告：不翻 `passed`，但 `--execute` 会凭它硬拒。
pub fn warning(
    platform_reason: &str,
    subject: &str,
    findings: &[DiversionFinding],
    fix_hint: &str,
) -> String {
    format!(
        "{subject}命中站外导流或联系方式 {} 处：{}；{platform_reason}，\
         `--execute` 会拒绝，{fix_hint}",
        findings.len(),
        list_findings(findings)
    )
}

/// `--execute` 前的硬拒理由；干净返回 `None`。在过台账与碰浏览器之前判。
pub fn refusal(
    platform_reason: &str,
    subject: &str,
    findings: &[DiversionFinding],
    fix_hint: &str,
) -> Option<String> {
    if findings.is_empty() {
        return None;
    }
    Some(format!(
        "{subject}命中站外导流或联系方式 {} 处：{}；{platform_reason}，\
         拒绝 --execute；{fix_hint}",
        findings.len(),
        list_findings(findings)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diversion_terms_are_case_insensitive_and_bare_domains_are_caught() {
        let mut findings = Vec::new();
        scan_field(&mut findings, "VX: demo, 看 github.com", "intro");
        scan_field(&mut findings, "vx: demo, 看 github.com", "intro");
        assert_eq!(
            findings,
            vec![
                DiversionFinding {
                    word: "vx".to_owned(),
                    origin: "intro".to_owned(),
                },
                DiversionFinding {
                    word: "站外域名（github.com）".to_owned(),
                    origin: "intro".to_owned(),
                },
            ]
        );
        let mut clean = Vec::new();
        scan_field(&mut clean, "整理笔记，步骤清晰", "name");
        assert!(clean.is_empty());
    }

    #[test]
    fn listing_truncates_after_five_and_warning_refusal_keep_subject_and_hint() {
        let findings: Vec<DiversionFinding> = (0..7)
            .map(|i| DiversionFinding {
                word: format!("词{i}"),
                origin: "details".to_owned(),
            })
            .collect();
        let listed = list_findings(&findings);
        assert_eq!(
            listed,
            "词0@details、词1@details、词2@details、词3@details、词4@details 等 7 处"
        );
        let warn = warning(
            XHS_PLATFORM_REASON,
            "Skill 名称/简介/介绍",
            &findings,
            "请改文案",
        );
        assert!(warn.contains("7 处") && warn.contains(&listed) && warn.contains("请改文案"));
        let err = refusal(
            DIRECT_LANE_PLATFORM_REASON,
            "Skill 名称/简介/介绍",
            &findings,
            "请改文案",
        )
        .unwrap();
        assert!(err.contains("拒绝 --execute") && err.contains("请改文案"));
        assert!(refusal(XHS_PLATFORM_REASON, "文章", &[], "请改文案").is_none());
    }
}
