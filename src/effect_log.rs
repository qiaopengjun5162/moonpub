//! 语义效果日志轻量核对（吸收 ReFlex 的 ghost log 形状）。
//!
//! 每步只记录语义效果，发布后把交错的效果序列按 seq 重组，核对顺序
//! 与完整性是否符合发布规格；正常自动过，异常才进人工审。不上完整
//! 形式化验证：不做精化证明，只核对已记录序列与规格的一致性。
//! 规格见 docs/sdd/effect-log/spec.md。

/// 效果种类固定口径与规范顺序 rank（规格 §3）。
pub const EFFECT_KINDS: &[(&str, u8)] = &[
    ("plan", 1),
    ("preflight", 2),
    ("confirm", 3),
    ("draft_created", 4),
    ("published", 5),
    ("receipt", 6),
    ("reconciled", 7),
    ("lesson", 8),
];

fn rank(kind: &str) -> Option<u8> {
    EFFECT_KINDS
        .iter()
        .find(|(name, _)| *name == kind)
        .map(|(_, rank)| *rank)
}

/// 全局效果（platform 为空串）与平台效果的划分（规格 §2）。
fn is_platform_kind(kind: &str) -> bool {
    matches!(kind, "draft_created" | "published")
}

/// 一条语义效果记录：只记语义字段，不记正文与凭据。
#[derive(Debug, Clone)]
pub struct Effect<'a> {
    /// 单调序号，同一发布任务内连续递增。
    pub seq: u64,
    /// 效果种类，取 EFFECT_KINDS 口径。
    pub kind: &'a str,
    /// 平台 id；全局效果为空串，平台效果必填。
    pub platform: &'a str,
    /// 内容哈希：十六进制或 sha256: 前缀，不带正文原文。
    pub content_hash: &'a str,
    /// 幂等键：发布类效果必填，用于识别重复发布。
    pub idempotency_key: &'a str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Anomaly {
    pub code: &'static str,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditReport {
    pub ok: bool,
    pub anomalies: Vec<Anomaly>,
    /// 有异常才进人工审；无异常自动过（规格 §5）。
    pub needs_human_review: bool,
}

fn anomaly(code: &'static str, detail: String) -> Anomaly {
    Anomaly { code, detail }
}

fn hash_looks_valid(hash: &str) -> bool {
    let hex = hash.strip_prefix("sha256:").unwrap_or(hash);
    (8..=128).contains(&hex.len()) && hex.chars().all(|c| c.is_ascii_hexdigit())
}

/// 把效果集合按 seq 重组后核对顺序与完整性（规格 §4）。
pub fn audit_effects(effects: &[Effect<'_>]) -> AuditReport {
    if effects.is_empty() {
        return report(vec![anomaly(
            "empty_log",
            "效果日志为空：缺证据不等于通过".to_string(),
        )]);
    }
    let mut sorted: Vec<&Effect<'_>> = effects.iter().collect();
    sorted.sort_by_key(|effect| effect.seq);
    let mut anomalies = Vec::new();
    check_fields(&sorted, &mut anomalies);
    check_completeness(&sorted, &mut anomalies);
    check_order(&sorted, &mut anomalies);
    check_duplicates(&sorted, &mut anomalies);
    report(anomalies)
}

/// 字段形态与 seq 连续性（规格 §2/§4）。
fn check_fields(sorted: &[&Effect<'_>], anomalies: &mut Vec<Anomaly>) {
    for (index, effect) in sorted.iter().enumerate() {
        if rank(effect.kind).is_none() {
            anomalies.push(anomaly(
                "unknown_kind",
                format!("seq={} kind={} 不在固定口径内", effect.seq, effect.kind),
            ));
        }
        if is_platform_kind(effect.kind) && effect.platform.is_empty() {
            anomalies.push(anomaly(
                "missing_platform",
                format!("seq={} kind={} 缺 platform", effect.seq, effect.kind),
            ));
        }
        if effect.kind == "published" && effect.idempotency_key.is_empty() {
            anomalies.push(anomaly(
                "missing_idempotency_key",
                format!("seq={} published 缺幂等键", effect.seq),
            ));
        }
        if !hash_looks_valid(effect.content_hash) {
            anomalies.push(anomaly(
                "invalid_content_hash",
                format!("seq={} content_hash 非哈希形态（回执不带正文）", effect.seq),
            ));
        }
        if index > 0 {
            let previous = sorted[index - 1].seq;
            if effect.seq == previous {
                anomalies.push(anomaly("duplicate_seq", format!("seq={} 重复", effect.seq)));
            } else if effect.seq != previous + 1 {
                anomalies.push(anomaly(
                    "seq_gap",
                    format!("seq {previous} -> {} 跳号，效果可能丢失", effect.seq),
                ));
            }
        }
    }
}

/// 完整性与跨流前置条件（规格 §4）。
fn check_completeness(sorted: &[&Effect<'_>], anomalies: &mut Vec<Anomaly>) {
    let first_seq = |kind: &str| {
        sorted
            .iter()
            .filter(|effect| effect.kind == kind)
            .map(|effect| effect.seq)
            .min()
    };
    if first_seq("plan").is_none() {
        anomalies.push(anomaly("missing_plan", "缺 plan 效果".to_string()));
    }
    if first_seq("preflight").is_none() {
        anomalies.push(anomaly(
            "missing_preflight",
            "缺 preflight 效果：未预检不得进入发布".to_string(),
        ));
    }
    let confirm_seq = first_seq("confirm");
    for effect in sorted.iter().filter(|effect| is_platform_kind(effect.kind)) {
        if !matches!(confirm_seq, Some(seq) if seq < effect.seq) {
            anomalies.push(anomaly(
                "publish_without_confirm",
                format!(
                    "seq={} kind={} platform={} 之前无人工确认",
                    effect.seq, effect.kind, effect.platform
                ),
            ));
        }
    }
    if let Some(receipt_seq) = first_seq("receipt")
        && !matches!(first_seq("published"), Some(seq) if seq < receipt_seq)
    {
        anomalies.push(anomaly(
            "receipt_before_publish",
            format!("seq={receipt_seq} receipt 早于任何 published"),
        ));
    }
    if let Some(reconciled_seq) = first_seq("reconciled")
        && !matches!(first_seq("receipt"), Some(seq) if seq < reconciled_seq)
    {
        anomalies.push(anomaly(
            "reconciled_before_receipt",
            format!("seq={reconciled_seq} reconciled 早于 receipt"),
        ));
    }
}

/// 顺序：全局流与各平台流内 rank 不得倒退（多平台交错合法）。
fn check_order(sorted: &[&Effect<'_>], anomalies: &mut Vec<Anomaly>) {
    let mut last_rank: Vec<(&str, u8)> = Vec::new();
    for effect in sorted {
        let Some(current) = rank(effect.kind) else {
            continue;
        };
        let stream = if is_platform_kind(effect.kind) {
            effect.platform
        } else {
            ""
        };
        if let Some((_, previous)) = last_rank.iter().find(|(name, _)| *name == stream)
            && current < *previous
        {
            anomalies.push(anomaly(
                "order_regression",
                format!(
                    "seq={} kind={} platform={} 顺序倒退",
                    effect.seq, effect.kind, effect.platform
                ),
            ));
        }
        match last_rank.iter_mut().find(|(name, _)| *name == stream) {
            Some(entry) => entry.1 = entry.1.max(current),
            None => last_rank.push((stream, current)),
        }
    }
}

/// 重复发布：同平台同哈希、异幂等键（同键重放不判）。
fn check_duplicates(sorted: &[&Effect<'_>], anomalies: &mut Vec<Anomaly>) {
    let published: Vec<&&Effect<'_>> = sorted
        .iter()
        .filter(|effect| effect.kind == "published")
        .collect();
    for (index, effect) in published.iter().enumerate() {
        for earlier in &published[..index] {
            if earlier.platform == effect.platform
                && earlier.content_hash == effect.content_hash
                && earlier.idempotency_key != effect.idempotency_key
            {
                anomalies.push(anomaly(
                    "duplicate_publish",
                    format!(
                        "platform={} 同哈希重复发布 seq={} 与 seq={} 幂等键不同",
                        effect.platform, earlier.seq, effect.seq
                    ),
                ));
            }
        }
    }
}

fn report(anomalies: Vec<Anomaly>) -> AuditReport {
    let ok = anomalies.is_empty();
    AuditReport {
        ok,
        needs_human_review: !ok,
        anomalies,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HASH: &str = "0123456789abcdef0123456789abcdef";

    fn effect<'a>(seq: u64, kind: &'a str, platform: &'a str, key: &'a str) -> Effect<'a> {
        Effect {
            seq,
            kind,
            platform,
            content_hash: HASH,
            idempotency_key: key,
        }
    }

    fn codes(report: &AuditReport) -> Vec<&'static str> {
        report
            .anomalies
            .iter()
            .map(|anomaly| anomaly.code)
            .collect()
    }

    #[test]
    fn interleaved_two_platforms_pass_without_human_review() {
        // 乱序到达、两平台交错：重组后合法，自动过。
        let effects = vec![
            effect(5, "published", "wechat", "k1"),
            effect(1, "plan", "", ""),
            effect(6, "draft_created", "xhs", ""),
            effect(3, "confirm", "", ""),
            effect(2, "preflight", "", ""),
            effect(4, "draft_created", "wechat", ""),
            effect(7, "published", "xhs", "k2"),
            effect(8, "receipt", "", ""),
            effect(9, "reconciled", "", ""),
            effect(10, "lesson", "", ""),
        ];
        let report = audit_effects(&effects);
        assert!(report.ok, "{:?}", report.anomalies);
        assert!(!report.needs_human_review);
    }

    #[test]
    fn publish_without_confirm_is_anomaly() {
        let effects = vec![
            effect(1, "plan", "", ""),
            effect(2, "preflight", "", ""),
            effect(3, "published", "wechat", "k1"),
            effect(4, "receipt", "", ""),
        ];
        let report = audit_effects(&effects);
        assert!(codes(&report).contains(&"publish_without_confirm"));
        assert!(report.needs_human_review);
    }

    #[test]
    fn receipt_and_reconciled_order_checked() {
        let effects = vec![
            effect(1, "plan", "", ""),
            effect(2, "preflight", "", ""),
            effect(3, "confirm", "", ""),
            effect(4, "receipt", "", ""),
            effect(5, "reconciled", "", ""),
            effect(6, "published", "wechat", "k1"),
        ];
        let report = audit_effects(&effects);
        assert!(codes(&report).contains(&"receipt_before_publish"));
    }

    #[test]
    fn duplicate_publish_different_key_flagged_same_key_replay_ok() {
        let base = vec![
            effect(1, "plan", "", ""),
            effect(2, "preflight", "", ""),
            effect(3, "confirm", "", ""),
        ];
        let mut different = base.clone();
        different.push(effect(4, "published", "wechat", "k1"));
        different.push(effect(5, "published", "wechat", "k2"));
        different.push(effect(6, "receipt", "", ""));
        assert!(codes(&audit_effects(&different)).contains(&"duplicate_publish"));

        let mut replay = base;
        replay.push(effect(4, "published", "wechat", "k1"));
        replay.push(effect(5, "published", "wechat", "k1"));
        replay.push(effect(6, "receipt", "", ""));
        assert!(audit_effects(&replay).ok);
    }

    #[test]
    fn unknown_kind_seq_gap_and_empty_log_flagged() {
        assert!(codes(&audit_effects(&[])).contains(&"empty_log"));
        let effects = vec![effect(1, "plan", "", ""), effect(3, "teleported", "", "")];
        let report = audit_effects(&effects);
        assert!(codes(&report).contains(&"unknown_kind"));
        assert!(codes(&report).contains(&"seq_gap"));
        assert!(codes(&report).contains(&"missing_preflight"));
    }

    #[test]
    fn field_shape_checked() {
        let mut bad_hash = effect(4, "published", "", "");
        bad_hash.content_hash = "这是正文原文 不是哈希";
        let effects = vec![
            effect(1, "plan", "", ""),
            effect(2, "preflight", "", ""),
            effect(3, "confirm", "", ""),
            bad_hash,
        ];
        let report = audit_effects(&effects);
        let found = codes(&report);
        assert!(found.contains(&"invalid_content_hash"), "{found:?}");
        assert!(found.contains(&"missing_platform"), "{found:?}");
        assert!(found.contains(&"missing_idempotency_key"), "{found:?}");
    }
}
