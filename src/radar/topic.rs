//! 输入侧统一契约：证据链 / 置信度 / 成本护栏 / 回执。
//!
//! 这是 `docs/INPUT_PIPELINE_ARCHITECTURE_ZH.md` 第五、六节契约的 Rust 落地。
//! 把「每条选题建议都必须挂可核对出处」「成本先算再跑」「置信度来自程序统计」
//! 从文档约定下沉成类型——确定性归程序，不靠调用点自觉。
//!
//! 外部参考只取思路（Stanley 的证据链 / Oil 的照规范填空），Rust 独立实现，
//!
//! 本轮落地范围：证据链 + 成本护栏（方案第七节第 1、2、4 步）。
//! 反馈闭环 `FeedbackRecord` 依赖发布侧 `PublishReceipt`，留到发布侧契约落地后接——
// 见方案第六节与收编顺序第 6 步。不提前造没有生产调用点的类型。

/// 一条可核对的证据。source / ref_id / quote 三者都不能是空白——出处可核对是硬约束。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Evidence {
    pub source: &'static str,
    pub ref_id: String,
    pub quote: String,
}

impl Evidence {
    pub fn new(source: &'static str, ref_id: impl Into<String>, quote: impl Into<String>) -> Self {
        Self {
            source,
            ref_id: ref_id.into(),
            quote: quote.into(),
        }
    }

    /// 出处可核对：三个字段都不能是空白。`source` 是 &'static str，
    /// 仍 trim 一次防调用点传 `"  "`。
    pub fn is_grounded(&self) -> bool {
        !self.source.trim().is_empty()
            && !self.ref_id.trim().is_empty()
            && !self.quote.trim().is_empty()
    }
}

/// 统计置信度。字段私有——无法从裸 `f32` 构造，模型自评的分数进不来。
/// 只能由 [`Confidence::from_counts`] 从程序的命中/样本计数算出。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Confidence(f32);

impl Confidence {
    /// 从程序的命中数 / 样本数算出，不暴露裸 f32 构造器。
    /// `samples == 0` 时置信度为 0，`hits > samples` 截断到 1。
    pub fn from_counts(hits: usize, samples: usize) -> Self {
        if samples == 0 {
            return Self(0.0);
        }
        let ratio = hits.min(samples) as f32 / samples as f32;
        Self(ratio.clamp(0.0, 1.0))
    }

    pub fn value(self) -> f32 {
        self.0
    }
}

/// 一条选题建议。evidence 非空且逐条 grounded 才算成立。
#[derive(Debug, Clone, PartialEq)]
pub struct TopicCandidate {
    pub angle: String,
    pub hook: String,
    pub evidence: Vec<Evidence>,
    pub confidence: Confidence,
}

impl TopicCandidate {
    pub fn new(
        angle: impl Into<String>,
        hook: impl Into<String>,
        evidence: Vec<Evidence>,
        confidence: Confidence,
    ) -> Self {
        Self {
            angle: angle.into(),
            hook: hook.into(),
            evidence,
            confidence,
        }
    }

    pub fn is_grounded(&self) -> bool {
        !self.angle.trim().is_empty()
            && !self.hook.trim().is_empty()
            && !self.evidence.is_empty()
            && self.evidence.iter().all(Evidence::is_grounded)
    }
}

/// 成本护栏：执行前先算，超预算在结构上不产出任何建议。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CostGuard {
    pub estimated_calls: usize,
    pub estimated_units: f64,
    pub budget: f64,
}

impl CostGuard {
    pub fn new(estimated_calls: usize, estimated_units: f64, budget: f64) -> Self {
        Self {
            estimated_calls,
            estimated_units,
            budget,
        }
    }

    /// 纯本地分析（无网络、无付费接口）的零成本护栏。
    pub fn free() -> Self {
        Self::new(0, 0.0, 0.0)
    }

    /// 预算有限、预估有限且预估不超预算才放行。
    /// NaN / 无穷一律不放行——成本未知时宁可不跑。
    pub fn within_budget(&self) -> bool {
        self.budget.is_finite()
            && self.estimated_units.is_finite()
            && self.estimated_units <= self.budget
    }
}

/// 跳过原因。与发布侧 `skipped` 语义对齐，但类型独立，避免跨模块耦合。
#[derive(Debug, Clone, PartialEq)]
pub enum Skipped {
    /// 有 N 条建议因无出处被剔除。
    Ungrounded { count: usize },
    /// 超预算：预估成本超过上限，本轮零候选。
    OverBudget { estimated: f64, budget: f64 },
}

/// 一次蒸馏的回执。与发布侧 `PublishReceipt` 同一套语义。
#[derive(Debug, Clone, PartialEq)]
pub struct TopicReceipt {
    pub candidates: Vec<TopicCandidate>,
    pub cost: CostGuard,
    pub skipped: Option<Skipped>,
    pub detail: String,
}

impl TopicReceipt {
    /// 构造回执时**就地执行两道守卫**，都不是可跳过的调用点约定：
    /// ① 超预算 → 零候选、`OverBudget`；② 无出处 → 剔除并记 `Ungrounded`。
    /// `detail` 报出保留条数与平均证据置信度，让人看得见守卫结论。
    pub fn from_candidates(candidates: Vec<TopicCandidate>, cost: CostGuard) -> Self {
        if !cost.within_budget() {
            return Self {
                candidates: Vec::new(),
                cost,
                skipped: Some(Skipped::OverBudget {
                    estimated: cost.estimated_units,
                    budget: cost.budget,
                }),
                detail: format!(
                    "预估 {:.2} 超出预算 {:.2}，本轮不产出建议",
                    cost.estimated_units, cost.budget
                ),
            };
        }
        let total = candidates.len();
        let kept: Vec<TopicCandidate> = candidates
            .into_iter()
            .filter(TopicCandidate::is_grounded)
            .collect();
        let dropped = total - kept.len();
        let skipped = (dropped > 0).then_some(Skipped::Ungrounded { count: dropped });
        let avg_conf = if kept.is_empty() {
            0.0
        } else {
            kept.iter().map(|c| c.confidence.value()).sum::<f32>() / kept.len() as f32
        };
        let detail = if dropped > 0 {
            format!(
                "{} 条建议有出处，{dropped} 条无出处被剔除，平均证据置信度 {:.0}%",
                kept.len(),
                avg_conf * 100.0
            )
        } else {
            format!(
                "{} 条建议均有可核对出处，平均证据置信度 {:.0}%",
                kept.len(),
                avg_conf * 100.0
            )
        };
        Self {
            candidates: kept,
            cost,
            skipped,
            detail,
        }
    }

    /// 是否成功产出建议：有任何跳过原因、或零候选都不算成功。
    /// 避免把「源不可用 / 超预算 / 全被守卫剔除」误读成一次成功的蒸馏。
    pub fn is_ok(&self) -> bool {
        self.skipped.is_none() && !self.candidates.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn good_candidate() -> TopicCandidate {
        TopicCandidate::new(
            "程序守卫比提示词拉得住模型",
            "把约束写进类型，比写在提示词里可靠",
            vec![Evidence::new(
                "trends.jsonl",
                "sample-42",
                "规则写成脚本 + 守卫，别交给模型自觉",
            )],
            Confidence::from_counts(3, 4),
        )
    }

    // ── Evidence：出处可核对 ──
    #[test]
    fn evidence_with_all_fields_is_grounded() {
        assert!(good_candidate().evidence[0].is_grounded());
    }

    #[test]
    fn evidence_rejects_blank_ref_id() {
        let e = Evidence::new("subtitle", "   ", "原文片段");
        assert!(!e.is_grounded(), "空白 ref_id 等于无法核对出处");
    }

    #[test]
    fn evidence_rejects_blank_quote() {
        let e = Evidence::new("comments", "c-1", "\t\n ");
        assert!(!e.is_grounded(), "空白引文撑不住任何建议");
    }

    #[test]
    fn evidence_rejects_blank_source() {
        assert!(!Evidence::new("  ", "r-1", "原文").is_grounded());
    }

    // ── Confidence：只能来自程序统计 ──
    #[test]
    fn confidence_from_counts_is_bounded() {
        assert!(Confidence::from_counts(3, 4).value() > 0.7);
        assert!(Confidence::from_counts(4, 4).value() <= 1.0);
        assert!(
            Confidence::from_counts(0, 0).value() == 0.0,
            "无样本即无置信"
        );
    }

    #[test]
    fn confidence_clamps_hits_above_samples() {
        assert_eq!(Confidence::from_counts(999, 10).value(), 1.0);
    }

    // ── TopicCandidate：证据非空 ──
    #[test]
    fn candidate_with_evidence_is_grounded() {
        assert!(good_candidate().is_grounded());
    }

    #[test]
    fn candidate_without_evidence_is_rejected() {
        let mut c = good_candidate();
        c.evidence.clear();
        assert!(!c.is_grounded(), "无出处的建议在结构上不成立");
    }

    #[test]
    fn candidate_with_one_blank_evidence_is_rejected() {
        let mut c = good_candidate();
        c.evidence.push(Evidence::new("subtitle", "", "某句台词"));
        assert!(!c.is_grounded(), "一条证据不合格，整条建议就不合格");
    }

    #[test]
    fn candidate_with_blank_hook_is_rejected() {
        let mut c = good_candidate();
        c.hook = "  ".to_owned();
        assert!(!c.is_grounded());
    }

    // ── CostGuard：超预算不放行 ──
    #[test]
    fn cost_guard_allows_within_budget() {
        assert!(CostGuard::new(3, 0.45, 0.5).within_budget());
        assert!(
            CostGuard::new(3, 0.5, 0.5).within_budget(),
            "等于预算算放行"
        );
    }

    #[test]
    fn cost_guard_rejects_over_budget() {
        assert!(!CostGuard::new(3, 0.51, 0.5).within_budget());
    }

    #[test]
    fn cost_guard_rejects_non_finite_budget() {
        assert!(!CostGuard::new(1, 0.0, f64::NAN).within_budget());
        assert!(!CostGuard::new(1, f64::INFINITY, 10.0).within_budget());
    }

    #[test]
    fn free_analysis_is_within_budget() {
        assert!(CostGuard::free().within_budget());
    }

    // ── TopicReceipt：两道守卫都在构造时就地执行 ──
    #[test]
    fn receipt_keeps_only_grounded_candidates() {
        let mut bad = good_candidate();
        bad.evidence.clear();
        let receipt = TopicReceipt::from_candidates(vec![good_candidate(), bad], CostGuard::free());
        assert_eq!(receipt.candidates.len(), 1);
        assert_eq!(receipt.skipped, Some(Skipped::Ungrounded { count: 1 }));
        assert!(receipt.detail.contains("1 条无出处被剔除"));
        assert!(
            !receipt.is_ok(),
            "有条目被剔除就留下跳过记录，不算一次干净的蒸馏"
        );
    }

    #[test]
    fn receipt_with_all_grounded_has_no_skip() {
        let receipt = TopicReceipt::from_candidates(vec![good_candidate()], CostGuard::free());
        assert!(receipt.skipped.is_none());
        assert_eq!(receipt.candidates.len(), 1);
        assert!(receipt.is_ok());
    }

    #[test]
    fn receipt_from_empty_candidates_is_not_ok() {
        let receipt = TopicReceipt::from_candidates(vec![], CostGuard::free());
        assert!(receipt.candidates.is_empty());
        assert!(receipt.skipped.is_none());
        assert!(!receipt.is_ok(), "零候选不算一次成功蒸馏");
    }

    #[test]
    fn over_budget_blocks_all_candidates() {
        // 红线：within_budget 为假时零候选，无论候选本身有没有出处。
        let receipt =
            TopicReceipt::from_candidates(vec![good_candidate()], CostGuard::new(3, 10.0, 0.5));
        assert!(receipt.candidates.is_empty(), "超预算必须零候选");
        assert!(matches!(receipt.skipped, Some(Skipped::OverBudget { .. })));
        assert!(!receipt.is_ok());
        assert!(receipt.detail.contains("超出预算"));
    }
}
