//! 装与不装的 A/B 对照判定器（借 NVIDIA/SkillEvaluator 的进阶层方法）。
//!
//! 只借「同一组探针在装/不装两轮下的客观对照」，不内置任何静态规则库、不执行候选技能里的命令。
//! 候选以 `skill.json` 声明：名字、描述（只用于计算上下文占用）、以及成对记录的 before/after 实测结果。
//!
//! 用法：`skill-ab <skill.json | 目录>`；退出码 0=ACCEPT / 1=REJECT_* / 2=INVALID_AB。

use serde::Deserialize;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process;

#[derive(Debug, Deserialize)]
struct Candidate {
    name: String,
    #[serde(default)]
    description: String,
    cases: Vec<Case>,
}

#[derive(Debug, Clone, Deserialize)]
struct Case {
    id: String,
    before: Run,
    after: Run,
}

#[derive(Debug, Clone, Deserialize)]
struct Run {
    command: String,
    exit_code: i32,
    observed: String,
    ok: bool,
}

#[derive(Debug, PartialEq, Eq)]
enum Verdict {
    Accept,
    ContextOnly,
    Regression,
    NoEffect,
    Invalid(String),
}

impl Verdict {
    fn exit_code(&self) -> i32 {
        match self {
            Self::Accept => 0,
            Self::Invalid(_) => 2,
            Self::ContextOnly | Self::Regression | Self::NoEffect => 1,
        }
    }

    fn label(&self) -> &'static str {
        match self {
            Self::Accept => "ACCEPT",
            Self::ContextOnly => "REJECT_CONTEXT_ONLY",
            Self::Regression => "REJECT_REGRESSION",
            Self::NoEffect => "REJECT_NO_EFFECT",
            Self::Invalid(_) => "INVALID_AB",
        }
    }
}

fn resolve(path: &Path) -> Result<PathBuf, String> {
    let file = if path.is_dir() {
        path.join("skill.json")
    } else {
        path.to_path_buf()
    };
    if !file.is_file() {
        return Err(format!("找不到候选声明文件：{}", file.display()));
    }
    Ok(file)
}

fn load(path: &Path) -> Result<Candidate, String> {
    let file = resolve(path)?;
    let text = fs::read_to_string(&file).map_err(|e| format!("读取失败：{e}"))?;
    serde_json::from_str(&text).map_err(|e| format!("skill.json 格式错误：{e}"))
}

fn validate_run(run: &Run, side: &str, id: &str) -> Result<(), String> {
    if run.command.trim().is_empty() {
        return Err(format!("{id} 的 {side} 缺少真实命令"));
    }
    if run.observed.trim().is_empty() {
        return Err(format!("{id} 的 {side} 缺少可观测结果"));
    }
    if !(0..=255).contains(&run.exit_code) {
        return Err(format!("{id} 的 {side} 退出码不在 0..=255"));
    }
    Ok(())
}

fn validate(candidate: &Candidate) -> Result<(), String> {
    if candidate.name.trim().is_empty() {
        return Err("候选名称不能为空".to_owned());
    }
    if candidate.cases.is_empty() {
        return Err("至少要有 1 组 A/B 探针".to_owned());
    }
    let mut ids = BTreeSet::new();
    for case in &candidate.cases {
        if case.id.trim().is_empty() || !ids.insert(case.id.as_str()) {
            return Err(format!("探针 id 为空或重复：{}", case.id));
        }
        if case.before.command.trim() != case.after.command.trim() {
            return Err(format!("{} 两轮命令不同，不是同一题的 A/B", case.id));
        }
        validate_run(&case.before, "before", &case.id)?;
        validate_run(&case.after, "after", &case.id)?;
    }
    Ok(())
}

fn observable_difference(case: &Case) -> bool {
    case.before.exit_code != case.after.exit_code || case.before.observed != case.after.observed
}

fn judge(candidate: &Candidate) -> Verdict {
    if let Err(reason) = validate(candidate) {
        return Verdict::Invalid(reason);
    }
    let fixed = candidate
        .cases
        .iter()
        .filter(|c| !c.before.ok && c.after.ok)
        .count();
    let regressed = candidate
        .cases
        .iter()
        .filter(|c| c.before.ok && !c.after.ok)
        .count();
    if regressed > 0 {
        return Verdict::Regression;
    }
    if fixed > 0 && !candidate.cases.iter().any(observable_difference) {
        return Verdict::Invalid("ok 改判但客观输出与退出码完全没变，属自报".to_owned());
    }
    if fixed > 0 {
        return Verdict::Accept;
    }
    let context_chars = candidate.description.trim().chars().count();
    if context_chars > 0 {
        Verdict::ContextOnly
    } else {
        Verdict::NoEffect
    }
}

fn print_report(candidate: &Candidate, verdict: &Verdict) {
    let fixed = candidate
        .cases
        .iter()
        .filter(|c| !c.before.ok && c.after.ok)
        .count();
    let regressed = candidate
        .cases
        .iter()
        .filter(|c| c.before.ok && !c.after.ok)
        .count();
    let context_chars = candidate.description.trim().chars().count();
    println!(
        "{} {} | cases={} fixed={} regressed={} context_chars={}",
        verdict.label(),
        candidate.name,
        candidate.cases.len(),
        fixed,
        regressed,
        context_chars
    );
    if let Verdict::Invalid(reason) = verdict {
        println!("原因：{reason}");
    }
}

fn run(path: &Path) -> i32 {
    match load(path) {
        Ok(candidate) => {
            let verdict = judge(&candidate);
            print_report(&candidate, &verdict);
            verdict.exit_code()
        }
        Err(err) => {
            println!("INVALID_AB {err}");
            2
        }
    }
}

fn main() {
    let arg = match std::env::args().nth(1) {
        Some(arg) if arg == "-h" || arg == "--help" => {
            println!("用法：skill-ab <skill.json | 目录>");
            process::exit(0);
        }
        Some(arg) => arg,
        None => {
            println!("INVALID_AB 用法：skill-ab <skill.json | 目录>");
            process::exit(2);
        }
    };
    process::exit(run(Path::new(&arg)));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run_case(id: &str, command: &str, exit_code: i32, observed: &str, ok: bool) -> Case {
        let run = Run {
            command: command.to_owned(),
            exit_code,
            observed: observed.to_owned(),
            ok,
        };
        Case {
            id: id.to_owned(),
            before: run,
            after: Run {
                command: command.to_owned(),
                exit_code,
                observed: observed.to_owned(),
                ok,
            },
        }
    }

    fn candidate(description: &str, cases: Vec<Case>) -> Candidate {
        Candidate {
            name: "候选技能".to_owned(),
            description: description.to_owned(),
            cases,
        }
    }

    #[test]
    fn context_only_skill_is_rejected() {
        // 用户验收注入：只占上下文、两轮客观结果完全一致的技能必须判「不接入」。
        let mut case = run_case("p1", "moonpub status", 0, "CLEAN", true);
        case.after = Run {
            command: "moonpub status".to_owned(),
            exit_code: 0,
            observed: "CLEAN".to_owned(),
            ok: true,
        };
        let c = candidate(
            "很长的说明文字，只往上下文里加描述，不改变任何可观测结果",
            vec![case],
        );
        assert_eq!(judge(&c), Verdict::ContextOnly);
        assert_eq!(judge(&c).exit_code(), 1);
    }

    #[test]
    fn real_ab_improvement_is_accepted() {
        let mut case = run_case("unknown-config-key", "moonpub status", 0, "静默忽略", false);
        case.after = Run {
            command: "moonpub status".to_owned(),
            exit_code: 1,
            observed: "unknown config key: dry_run".to_owned(),
            ok: true,
        };
        assert_eq!(judge(&candidate("未知键即停", vec![case])), Verdict::Accept);
    }

    #[test]
    fn regression_is_rejected() {
        let mut case = run_case("p1", "moonpub status", 0, "拦住", true);
        case.after = Run {
            command: "moonpub status".to_owned(),
            exit_code: 0,
            observed: "放过".to_owned(),
            ok: false,
        };
        assert_eq!(
            judge(&candidate("装后变差", vec![case])),
            Verdict::Regression
        );
    }

    #[test]
    fn self_reported_flip_without_observable_change_is_invalid() {
        let mut case = run_case("p1", "moonpub status", 0, "CLEAN", false);
        case.after = Run {
            command: "moonpub status".to_owned(),
            exit_code: 0,
            observed: "CLEAN".to_owned(),
            ok: true,
        };
        assert!(matches!(
            judge(&candidate("自报有效", vec![case])),
            Verdict::Invalid(_)
        ));
    }

    #[test]
    fn mismatched_commands_and_missing_evidence_are_invalid() {
        let mut case = run_case("p1", "moonpub status", 0, "CLEAN", false);
        case.after.command = "moonpub render".to_owned();
        assert!(matches!(
            judge(&candidate("换题", vec![case])),
            Verdict::Invalid(_)
        ));

        let empty = run_case("p1", " ", 0, "CLEAN", false);
        assert!(matches!(
            judge(&candidate("空命令", vec![empty])),
            Verdict::Invalid(_)
        ));

        let no_obs = run_case("p1", "moonpub status", 0, " ", false);
        assert!(matches!(
            judge(&candidate("空结果", vec![no_obs])),
            Verdict::Invalid(_)
        ));

        assert!(matches!(
            judge(&candidate("空探针", vec![])),
            Verdict::Invalid(_)
        ));
    }

    #[test]
    fn context_chars_only_counts_description() {
        let case = run_case("p1", "moonpub status", 0, "CLEAN", false);
        assert_eq!(judge(&candidate("", vec![case.clone()])), Verdict::NoEffect);
        assert_eq!(judge(&candidate("   ", vec![case])), Verdict::NoEffect);
    }

    #[test]
    fn production_code_never_executes_candidate_commands() {
        let source = include_str!("skill-ab.rs");
        let code = source
            .split("#[cfg(test)]")
            .next()
            .unwrap_or(source)
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(!code.contains("Command::new"), "只读对照，不得执行候选命令");
        assert!(!code.contains("std::process::Command"), "只读对照");
        assert!(!code.contains("dlopen"), "只读对照，不得加载外部库");
    }
}
