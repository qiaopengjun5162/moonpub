//! Spec converge 对账校验（docs/sdd/converge-check/spec.md）。
//!
//! 纯校验：每条验收项声明 id/证据/状态，未完成项必须逐条
//! 补回任务表（id+缺口+下一步），无证据的已完成宣称拒绝，
//! 产出 Converged / NotConverged / Inconclusive 三态。
//! 未接自动扫描代码，证据真实性不在本校验范围。

use std::collections::HashSet;

/// 验收项状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemStatus {
    /// 已完成，须附证据（代码路径或测试名）。
    Done,
    /// 未完成，须在任务表有对应未完成条目。
    Pending,
    /// 状态未知，对账只能给 Inconclusive。
    Unknown,
}

/// 一条 spec 验收项的声明。
#[derive(Debug, Clone)]
pub struct AcceptanceItem {
    /// 验收项 id，spec 内唯一。
    pub id: String,
    /// 证据：代码路径或测试名；已完成时不得为空或口头词。
    pub evidence: String,
    /// 状态。
    pub status: ItemStatus,
    /// 未完成/未知时的缺口，供补回任务表。
    pub gap: String,
    /// 未完成/未知时的下一步，供补回任务表。
    pub next_step: String,
}

/// 任务表中的一条。
#[derive(Debug, Clone)]
pub struct TaskEntry {
    /// 对应验收项 id，必须存在于 spec。
    pub id: String,
    /// 缺口，不得为空。
    pub gap: String,
    /// 下一步，不得为空。
    pub next_step: String,
    /// 该任务是否已完成。
    pub done: bool,
}

/// 一次 converge 对账的输入声明。
#[derive(Debug, Clone)]
pub struct ConvergeInput {
    /// spec 声明的验收项总数，须与实际条数自洽。
    pub declared_item_count: usize,
    /// 验收项清单。
    pub items: Vec<AcceptanceItem>,
    /// 现有任务表。
    pub tasks: Vec<TaskEntry>,
}

/// 对账三态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// 全部验收项有证据且任务表无未完成项。
    Converged,
    /// 存在确定性未完成或不一致。
    NotConverged,
    /// 无确定性失败但状态未知，无从下结论；不得当 Converged。
    Inconclusive,
}

impl Verdict {
    /// 仅 Converged 算收敛，Inconclusive 不算。
    pub fn is_converged(self) -> bool {
        matches!(self, Verdict::Converged)
    }
}

/// 对账结果：三态、全部错误、须追加回任务表的条目。
#[derive(Debug, Clone)]
pub struct ConvergeReport {
    /// 三态结论。
    pub verdict: Verdict,
    /// 全部对账错误，逐条点名 id。
    pub errors: Vec<String>,
    /// 须逐条追加回任务表的未完成项（id+缺口+下一步）。
    pub tasks_to_append: Vec<TaskEntry>,
}

fn evidence_ok(evidence: &str) -> bool {
    let trimmed = evidence.trim();
    if trimmed.is_empty() {
        return false;
    }
    // 口头词不是证据：证据须是代码路径或测试名一类可核对引用。
    !matches!(
        trimmed.to_ascii_lowercase().as_str(),
        "done" | "ok" | "完成" | "已完成" | "口头完成"
    )
}

/// 对账 spec 验收项、证据声明与任务表，产出三态结论。
pub fn audit_converge(input: &ConvergeInput) -> ConvergeReport {
    let mut errors: Vec<String> = Vec::new();
    let mut tasks_to_append: Vec<TaskEntry> = Vec::new();
    let mut definitive_failure = false;
    let mut inconclusive = false;

    if input.items.is_empty() {
        errors.push("spec 无验收项，无从对账".into());
        inconclusive = true;
    }
    if input.declared_item_count != input.items.len() {
        errors.push(format!(
            "计数不自洽：声明验收项 {} 条，实际 {} 条",
            input.declared_item_count,
            input.items.len()
        ));
        definitive_failure = true;
    }

    let (item_ids, ids_bad) = check_item_ids(&input.items, &mut errors);
    definitive_failure |= ids_bad;
    definitive_failure |= check_task_ids(&input.tasks, &item_ids, &mut errors);

    for item in &input.items {
        let task = input.tasks.iter().find(|t| t.id == item.id);
        match item.status {
            ItemStatus::Done => {
                definitive_failure |= check_done_item(item, task, &mut errors);
            }
            ItemStatus::Pending | ItemStatus::Unknown => {
                let (bad, unknown) = check_open_item(item, task, &mut errors, &mut tasks_to_append);
                definitive_failure |= bad;
                inconclusive |= unknown;
            }
        }
    }

    // 任务表留有未完成项（哪怕对应验收项已完成）也不收敛，
    // 上面已逐条点名；这里兜住未知 id 的未完成任务。
    if input.tasks.iter().any(|t| !t.done) && !definitive_failure && !inconclusive {
        definitive_failure = true;
    }

    let verdict = if definitive_failure {
        Verdict::NotConverged
    } else if inconclusive {
        Verdict::Inconclusive
    } else {
        Verdict::Converged
    };

    ConvergeReport {
        verdict,
        errors,
        tasks_to_append,
    }
}

/// 验收项 id 非空且不重复；返回 id 集合与是否确定性失败。
fn check_item_ids<'a>(
    items: &'a [AcceptanceItem],
    errors: &mut Vec<String>,
) -> (HashSet<&'a str>, bool) {
    let mut ids: HashSet<&str> = HashSet::new();
    let mut bad = false;
    for item in items {
        if item.id.trim().is_empty() {
            errors.push("验收项 id 不得为空".into());
            bad = true;
        } else if !ids.insert(item.id.as_str()) {
            errors.push(format!("验收项 id 重复：{}", item.id));
            bad = true;
        }
    }
    (ids, bad)
}

/// 任务 id 非空、不重复、且引用已知验收项；未知 id 点名。
fn check_task_ids(tasks: &[TaskEntry], item_ids: &HashSet<&str>, errors: &mut Vec<String>) -> bool {
    let mut ids: HashSet<&str> = HashSet::new();
    let mut bad = false;
    for task in tasks {
        if task.id.trim().is_empty() {
            errors.push("任务 id 不得为空".into());
            bad = true;
            continue;
        }
        if !ids.insert(task.id.as_str()) {
            errors.push(format!("任务 id 重复：{}", task.id));
            bad = true;
        }
        if !item_ids.contains(task.id.as_str()) {
            errors.push(format!("任务引用未知验收项 id：{}", task.id));
            bad = true;
        }
    }
    bad
}

/// 已完成验收项须有证据，且任务表不得留对应未完成条目。
fn check_done_item(
    item: &AcceptanceItem,
    task: Option<&TaskEntry>,
    errors: &mut Vec<String>,
) -> bool {
    let mut bad = false;
    if !evidence_ok(&item.evidence) {
        errors.push(format!("验收项 {} 宣称已完成但无证据，拒绝", item.id));
        bad = true;
    }
    if let Some(task) = task
        && !task.done
    {
        errors.push(format!("验收项 {} 已完成但任务表仍有未完成条目", item.id));
        bad = true;
    }
    bad
}

/// 未完成/未知验收项须有完整未完成任务条目覆盖，
/// 否则产出待追加任务。返回（确定性失败， 是否未知）。
fn check_open_item(
    item: &AcceptanceItem,
    task: Option<&TaskEntry>,
    errors: &mut Vec<String>,
    tasks_to_append: &mut Vec<TaskEntry>,
) -> (bool, bool) {
    let pending = item.status == ItemStatus::Pending;
    let (covered, bad) = task_covers(item, task, errors);
    if !covered {
        tasks_to_append.push(append_task_for(item));
    }
    (pending || bad, !pending)
}

/// 现有任务条目是否完整覆盖该未完成验收项。
fn task_covers(
    item: &AcceptanceItem,
    task: Option<&TaskEntry>,
    errors: &mut Vec<String>,
) -> (bool, bool) {
    let Some(task) = task else {
        errors.push(format!(
            "验收项 {} 未完成且任务表无对应条目，须补表",
            item.id
        ));
        return (false, false);
    };
    if task.done {
        errors.push(format!(
            "验收项 {} 未完成但对应任务已标完成，口头完成拒绝",
            item.id
        ));
        return (false, true);
    }
    if task.gap.trim().is_empty() || task.next_step.trim().is_empty() {
        errors.push(format!(
            "验收项 {} 的任务条目缺缺口或下一步，须补全",
            item.id
        ));
        return (false, false);
    }
    (true, false)
}

/// 为未完成验收项生成待追加回任务表的条目。
fn append_task_for(item: &AcceptanceItem) -> TaskEntry {
    let gap = if item.gap.trim().is_empty() {
        format!("验收项 {} 尚未完成", item.id)
    } else {
        item.gap.clone()
    };
    let next_step = if item.next_step.trim().is_empty() {
        "补齐实现与证据后复跑 converge 对账".to_string()
    } else {
        item.next_step.clone()
    };
    TaskEntry {
        id: item.id.clone(),
        gap,
        next_step,
        done: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn done_item(id: &str) -> AcceptanceItem {
        AcceptanceItem {
            id: id.into(),
            evidence: "src/converge_check.rs::audit_converge".into(),
            status: ItemStatus::Done,
            gap: String::new(),
            next_step: String::new(),
        }
    }

    fn pending_item(id: &str) -> AcceptanceItem {
        AcceptanceItem {
            id: id.into(),
            evidence: String::new(),
            status: ItemStatus::Pending,
            gap: "尚未实现".into(),
            next_step: "实现后补证据".into(),
        }
    }

    fn open_task(id: &str) -> TaskEntry {
        TaskEntry {
            id: id.into(),
            gap: "尚未实现".into(),
            next_step: "实现后补证据".into(),
            done: false,
        }
    }

    fn input(items: Vec<AcceptanceItem>, tasks: Vec<TaskEntry>) -> ConvergeInput {
        ConvergeInput {
            declared_item_count: items.len(),
            items,
            tasks,
        }
    }

    #[test]
    fn all_done_with_evidence_converges() {
        let report = audit_converge(&input(vec![done_item("A1"), done_item("A2")], vec![]));
        assert_eq!(report.verdict, Verdict::Converged);
        assert!(report.verdict.is_converged());
        assert!(report.errors.is_empty());
        assert!(report.tasks_to_append.is_empty());
    }

    #[test]
    fn pending_without_task_must_be_appended() {
        let report = audit_converge(&input(vec![done_item("A1"), pending_item("A2")], vec![]));
        assert_eq!(report.verdict, Verdict::NotConverged);
        assert_eq!(report.tasks_to_append.len(), 1);
        assert_eq!(report.tasks_to_append[0].id, "A2");
        assert!(!report.tasks_to_append[0].gap.is_empty());
        assert!(!report.tasks_to_append[0].next_step.is_empty());
        assert!(!report.tasks_to_append[0].done);
    }

    #[test]
    fn pending_with_complete_task_not_reappended_but_not_converged() {
        let report = audit_converge(&input(vec![pending_item("A1")], vec![open_task("A1")]));
        assert_eq!(report.verdict, Verdict::NotConverged);
        assert!(report.tasks_to_append.is_empty());
        assert!(report.errors.is_empty());
    }

    #[test]
    fn done_without_evidence_rejected() {
        let mut item = done_item("A1");
        item.evidence = String::new();
        let report = audit_converge(&input(vec![item], vec![]));
        assert_eq!(report.verdict, Verdict::NotConverged);
        assert!(report.errors.iter().any(|e| e.contains("A1")));

        let mut verbal = done_item("A2");
        verbal.evidence = "已完成".into();
        let report = audit_converge(&input(vec![verbal], vec![]));
        assert_eq!(report.verdict, Verdict::NotConverged);
    }

    #[test]
    fn count_mismatch_and_unknown_task_id_named() {
        let mut bad = input(vec![done_item("A1")], vec![open_task("ZZ")]);
        bad.declared_item_count = 2;
        let report = audit_converge(&bad);
        assert_eq!(report.verdict, Verdict::NotConverged);
        assert!(report.errors.iter().any(|e| e.contains("计数不自洽")));
        assert!(report.errors.iter().any(|e| e.contains("ZZ")));
    }

    #[test]
    fn unknown_status_is_inconclusive_not_converged() {
        let mut item = pending_item("A1");
        item.status = ItemStatus::Unknown;
        let report = audit_converge(&input(vec![item], vec![open_task("A1")]));
        assert_eq!(report.verdict, Verdict::Inconclusive);
        assert!(!report.verdict.is_converged());
    }

    #[test]
    fn open_task_blocks_convergence_and_verbal_completion_rejected() {
        let report = audit_converge(&input(vec![done_item("A1")], vec![open_task("A1")]));
        assert_eq!(report.verdict, Verdict::NotConverged);

        let mut task = open_task("A1");
        task.done = true;
        let report = audit_converge(&input(vec![pending_item("A1")], vec![task]));
        assert_eq!(report.verdict, Verdict::NotConverged);
        assert_eq!(report.tasks_to_append.len(), 1);
    }

    #[test]
    fn duplicate_ids_and_empty_spec_rejected() {
        let report = audit_converge(&input(vec![done_item("A1"), done_item("A1")], vec![]));
        assert_eq!(report.verdict, Verdict::NotConverged);

        let report = audit_converge(&input(vec![], vec![]));
        assert_eq!(report.verdict, Verdict::Inconclusive);
        assert!(!report.verdict.is_converged());
    }
}
