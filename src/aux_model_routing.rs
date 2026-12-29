//! 辅助模型按任务分工校验（docs/sdd/aux-model-routing/spec.md）。
//!
//! 纯校验：标题/翻译走便宜模型、合规审查留强模型、token 必记账、
//! 执行启用待发布量。规格先行，未接模型调用与配置加载。

/// 可单独选模型的任务。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuxTask {
    Title,
    Translation,
    Timeline,
    ComplianceReview,
}

/// 模型档位。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelTier {
    Cheap,
    Strong,
}

/// 一条任务到模型的分配声明。
#[derive(Debug, Clone)]
pub struct ModelAssignment {
    pub task: AuxTask,
    pub model_id: String,
    pub tier: ModelTier,
    /// 标题/翻译改配强模型时的理由，必填。
    pub strong_reason: String,
}

/// 一次模型调用的 token 记录。
#[derive(Debug, Clone)]
pub struct TokenRecord {
    pub task: AuxTask,
    pub model_id: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
}

/// 分工配置声明。
#[derive(Debug, Clone)]
pub struct AuxModelConfig {
    pub assignments: Vec<ModelAssignment>,
    /// 是否启用真实模型调用执行；规格先行阶段默认不启用。
    pub execution_enabled: bool,
    /// 当前月发布量。
    pub monthly_publish_volume: u64,
    /// 启用执行的发布量门槛。
    pub volume_threshold: u64,
    /// 是否声明绕过 AI 标识/人工确认/合规硬闸口，恒拒绝。
    pub bypass_hard_gates: bool,
}

/// 改默认模型的证据声明。
#[derive(Debug, Clone)]
pub struct DefaultChange {
    /// token 记录样本数。
    pub token_samples: usize,
    /// 样本数下限。
    pub min_samples: usize,
    /// 是否有改前改后消耗对照。
    pub has_cost_comparison: bool,
}

pub fn validate_config(config: &AuxModelConfig, records: &[TokenRecord]) -> Result<(), String> {
    if config.bypass_hard_gates {
        return Err("模型分工不管合规结论：硬闸口不因换模型豁免，绕过拒绝".into());
    }
    for (i, a) in config.assignments.iter().enumerate() {
        if a.model_id.trim().is_empty() {
            return Err("模型标识不得为空".into());
        }
        if config.assignments[..i].iter().any(|b| b.task == a.task) {
            return Err("同一任务只能有一条模型分配，重复拒绝".into());
        }
        match a.task {
            AuxTask::ComplianceReview if a.tier != ModelTier::Strong => {
                return Err("合规审查必须用强模型，不因省钱降档".into());
            }
            AuxTask::Title | AuxTask::Translation
                if a.tier == ModelTier::Strong && a.strong_reason.trim().is_empty() =>
            {
                return Err("标题/翻译默认便宜模型，改配强模型必须声明理由".into());
            }
            _ => {}
        }
    }
    for record in records {
        if record.input_tokens == 0 && record.output_tokens == 0 {
            return Err("token 记录输入输出同时为零，数据矛盾".into());
        }
        match config.assignments.iter().find(|a| a.task == record.task) {
            Some(a) if a.model_id == record.model_id => {}
            _ => return Err("token 记录模型与任务分配不一致，防配置与调用漂移".into()),
        }
    }
    if config.execution_enabled {
        if config.monthly_publish_volume < config.volume_threshold {
            return Err("发布量未达门槛不得启用执行，规格先行待量".into());
        }
        if records.is_empty() {
            return Err("无 token 记录样本不得启用执行，不许无账运行".into());
        }
        for a in &config.assignments {
            if !records.iter().any(|r| r.task == a.task) {
                return Err("启用执行后每个任务都须有 token 记录".into());
            }
        }
    }
    Ok(())
}

pub fn validate_default_change(change: &DefaultChange) -> Result<(), String> {
    if change.token_samples < change.min_samples {
        return Err("改默认模型须有足够 token 样本证据，不凭感觉".into());
    }
    if !change.has_cost_comparison {
        return Err("改默认模型须有改前改后消耗对照".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assignment(task: AuxTask, tier: ModelTier) -> ModelAssignment {
        ModelAssignment {
            task,
            model_id: format!("model-{task:?}"),
            tier,
            strong_reason: String::new(),
        }
    }

    fn config() -> AuxModelConfig {
        AuxModelConfig {
            assignments: vec![
                assignment(AuxTask::Title, ModelTier::Cheap),
                assignment(AuxTask::Translation, ModelTier::Cheap),
                assignment(AuxTask::ComplianceReview, ModelTier::Strong),
            ],
            execution_enabled: false,
            monthly_publish_volume: 10,
            volume_threshold: 100,
            bypass_hard_gates: false,
        }
    }

    fn record(task: AuxTask) -> TokenRecord {
        TokenRecord {
            task,
            model_id: format!("model-{task:?}"),
            input_tokens: 100,
            output_tokens: 20,
        }
    }

    #[test]
    fn spec_first_config_passes_without_execution() {
        assert!(validate_config(&config(), &[]).is_ok());
    }

    #[test]
    fn compliance_on_cheap_rejected() {
        let mut c = config();
        c.assignments[2].tier = ModelTier::Cheap;
        assert!(validate_config(&c, &[]).is_err());
    }

    #[test]
    fn title_strong_without_reason_rejected() {
        let mut c = config();
        c.assignments[0].tier = ModelTier::Strong;
        assert!(validate_config(&c, &[]).is_err());
        c.assignments[0].strong_reason = "标题质量复测不达标".into();
        assert!(validate_config(&c, &[]).is_ok());
    }

    #[test]
    fn duplicate_task_and_empty_model_rejected() {
        let mut c = config();
        c.assignments
            .push(assignment(AuxTask::Title, ModelTier::Cheap));
        assert!(validate_config(&c, &[]).is_err());
        let mut c = config();
        c.assignments[0].model_id = " ".into();
        assert!(validate_config(&c, &[]).is_err());
    }

    #[test]
    fn bypass_hard_gates_rejected() {
        let mut c = config();
        c.bypass_hard_gates = true;
        assert!(validate_config(&c, &[]).is_err());
    }

    #[test]
    fn token_record_mismatch_and_zero_rejected() {
        let mut r = record(AuxTask::Title);
        r.model_id = "other".into();
        assert!(validate_config(&config(), &[r]).is_err());
        let mut r = record(AuxTask::Title);
        r.input_tokens = 0;
        r.output_tokens = 0;
        assert!(validate_config(&config(), &[r]).is_err());
    }

    #[test]
    fn execution_waits_for_volume_and_records() {
        let mut c = config();
        c.execution_enabled = true;
        let records = vec![
            record(AuxTask::Title),
            record(AuxTask::Translation),
            record(AuxTask::ComplianceReview),
        ];
        assert!(validate_config(&c, &records).is_err());
        c.monthly_publish_volume = 100;
        assert!(validate_config(&c, &[]).is_err());
        assert!(validate_config(&c, &records[..1]).is_err());
        assert!(validate_config(&c, &records).is_ok());
    }

    #[test]
    fn default_change_needs_token_evidence() {
        let change = DefaultChange {
            token_samples: 5,
            min_samples: 30,
            has_cost_comparison: true,
        };
        assert!(validate_default_change(&change).is_err());
        let change = DefaultChange {
            token_samples: 30,
            min_samples: 30,
            has_cost_comparison: false,
        };
        assert!(validate_default_change(&change).is_err());
        let change = DefaultChange {
            token_samples: 30,
            min_samples: 30,
            has_cost_comparison: true,
        };
        assert!(validate_default_change(&change).is_ok());
    }
}
