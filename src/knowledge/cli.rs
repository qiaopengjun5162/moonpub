//! `archive` / `retention` / `loop` 三个子命令族的参数解析。
//!
//! 与 `feedback` 同一套口径：带值 flag 可出现在子命令之后的任意位置，
//! 缺值、未知开关、未知子命令、多余位置参数与重复的单值开关都明确报错，
//! 不静默吞掉用户给的 token。`--json` 由顶层 `Options::parse` 统一剥离。

use std::path::PathBuf;

use crate::cli::flag_value;
use crate::error::AppError;

pub(crate) const ARCHIVE_SUBCOMMAND_HINT: &str = "archive <plan|apply|verify>";
pub(crate) const RETENTION_SUBCOMMAND_HINT: &str = "retention <scan|apply>";
pub(crate) const LOOP_SUBCOMMAND_HINT: &str = "loop <status|review|advice>";

/// `archive` 的三种动作：plan / verify 只读，apply 需 `--plan` + `--yes`。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArchiveCommand {
    Plan { scope: Vec<String> },
    Apply { plan: PathBuf, yes: bool },
    Verify { scope: Vec<String> },
}

/// `retention` 的两种动作：scan 只读，apply 需 `--report` + `--yes`。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RetentionCommand {
    Scan { root: Option<PathBuf> },
    Apply { report: PathBuf, yes: bool },
}

/// 复盘窗口：只做「最近 N 天」的确定性算术。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RetentionWindow {
    Days7,
    Days30,
}

impl RetentionWindow {
    pub fn days(self) -> i64 {
        match self {
            Self::Days7 => 7,
            Self::Days30 => 30,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Days7 => "7d",
            Self::Days30 => "30d",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "7d" => Some(Self::Days7),
            "30d" => Some(Self::Days30),
            _ => None,
        }
    }
}

/// `loop` 的三种动作：全部只读，`review --write` 才落盘复盘文档。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoopCommand {
    Status,
    Review {
        window: RetentionWindow,
        write: bool,
    },
    Advice,
}

/// 一个子命令的 token 切分结果。
#[derive(Debug, Default)]
struct SubTokens {
    positionals: Vec<String>,
    flags: Vec<String>,
    values: Vec<(&'static str, String)>,
}

impl SubTokens {
    /// 扫描子命令参数：`value_flags` 吃掉下一个 token，`bool_flags` 记布尔开关，
    /// 其它 `-` 开头的 token 报未知开关，其余是位置参数。
    fn scan(
        args: &[String],
        value_flags: &[&'static str],
        bool_flags: &[&'static str],
    ) -> Result<Self, AppError> {
        let mut tokens = Self::default();
        let mut iter = args.iter();
        while let Some(arg) = iter.next() {
            if let Some(name) = value_flags
                .iter()
                .copied()
                .find(|flag| *flag == arg.as_str())
            {
                let value = flag_value(&mut iter, name)?;
                tokens.values.push((name, value));
            } else if let Some(name) = bool_flags
                .iter()
                .copied()
                .find(|flag| *flag == arg.as_str())
            {
                if tokens.flags.iter().any(|seen| seen == name) {
                    return Err(AppError::UnknownOption(format!("{name} (repeated)")));
                }
                tokens.flags.push(name.to_owned());
            } else if arg.starts_with('-') {
                return Err(AppError::UnknownOption(arg.clone()));
            } else {
                tokens.positionals.push(arg.clone());
            }
        }
        Ok(tokens)
    }

    fn no_positionals(&self) -> Result<(), AppError> {
        if let Some(extra) = self.positionals.first() {
            return Err(AppError::UnknownCommand(extra.clone()));
        }
        Ok(())
    }

    fn bool(&self, name: &str) -> bool {
        self.flags.iter().any(|seen| seen == name)
    }

    fn all(&self, name: &str) -> Vec<String> {
        self.values
            .iter()
            .filter(|(seen, _)| *seen == name)
            .map(|(_, value)| value.clone())
            .collect()
    }

    fn single(&self, name: &'static str) -> Result<Option<String>, AppError> {
        let mut values = self.all(name);
        if values.len() > 1 {
            return Err(AppError::UnknownOption(format!("{name} (repeated)")));
        }
        Ok(values.pop())
    }

    fn required(&self, name: &'static str) -> Result<String, AppError> {
        self.single(name)?.ok_or(AppError::MissingValue(name))
    }
}

/// 解析 `archive` 的各个子命令。
pub(crate) fn parse_archive_command(args: &[String]) -> Result<ArchiveCommand, AppError> {
    let Some(sub) = args.first() else {
        return Err(AppError::MissingValue(ARCHIVE_SUBCOMMAND_HINT));
    };
    let rest = &args[1..];
    match sub.as_str() {
        "plan" => {
            let tokens = SubTokens::scan(rest, &["--scope"], &[])?;
            tokens.no_positionals()?;
            Ok(ArchiveCommand::Plan {
                scope: tokens.all("--scope"),
            })
        }
        "apply" => {
            let tokens = SubTokens::scan(rest, &["--plan"], &["--yes"])?;
            tokens.no_positionals()?;
            Ok(ArchiveCommand::Apply {
                plan: PathBuf::from(tokens.required("--plan")?),
                yes: tokens.bool("--yes"),
            })
        }
        "verify" => {
            let tokens = SubTokens::scan(rest, &["--scope"], &[])?;
            tokens.no_positionals()?;
            Ok(ArchiveCommand::Verify {
                scope: tokens.all("--scope"),
            })
        }
        other => Err(AppError::UnknownCommand(format!("archive {other}"))),
    }
}

/// 解析 `retention` 的各个子命令。
pub(crate) fn parse_retention_command(args: &[String]) -> Result<RetentionCommand, AppError> {
    let Some(sub) = args.first() else {
        return Err(AppError::MissingValue(RETENTION_SUBCOMMAND_HINT));
    };
    let rest = &args[1..];
    match sub.as_str() {
        "scan" => {
            let tokens = SubTokens::scan(rest, &["--root"], &[])?;
            tokens.no_positionals()?;
            Ok(RetentionCommand::Scan {
                root: tokens.single("--root")?.map(PathBuf::from),
            })
        }
        "apply" => {
            let tokens = SubTokens::scan(rest, &["--report"], &["--yes"])?;
            tokens.no_positionals()?;
            Ok(RetentionCommand::Apply {
                report: PathBuf::from(tokens.required("--report")?),
                yes: tokens.bool("--yes"),
            })
        }
        other => Err(AppError::UnknownCommand(format!("retention {other}"))),
    }
}

/// 解析 `loop` 的各个子命令。`review` 的窗口缺省为 30d。
pub(crate) fn parse_loop_command(args: &[String]) -> Result<LoopCommand, AppError> {
    let Some(sub) = args.first() else {
        return Err(AppError::MissingValue(LOOP_SUBCOMMAND_HINT));
    };
    let rest = &args[1..];
    match sub.as_str() {
        "status" => {
            let tokens = SubTokens::scan(rest, &[], &[])?;
            tokens.no_positionals()?;
            Ok(LoopCommand::Status)
        }
        "review" => {
            let tokens = SubTokens::scan(rest, &["--window"], &["--write"])?;
            tokens.no_positionals()?;
            let window = match tokens.single("--window")? {
                Some(raw) => RetentionWindow::parse(&raw)
                    .ok_or_else(|| AppError::UnknownOption(format!("--window {raw}")))?,
                None => RetentionWindow::Days30,
            };
            Ok(LoopCommand::Review {
                window,
                write: tokens.bool("--write"),
            })
        }
        "advice" => {
            let tokens = SubTokens::scan(rest, &[], &[])?;
            tokens.no_positionals()?;
            Ok(LoopCommand::Advice)
        }
        other => Err(AppError::UnknownCommand(format!("loop {other}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_archive(args: &[&str]) -> Result<ArchiveCommand, AppError> {
        let owned: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
        parse_archive_command(&owned)
    }

    fn parse_retention(args: &[&str]) -> Result<RetentionCommand, AppError> {
        let owned: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
        parse_retention_command(&owned)
    }

    fn parse_loop(args: &[&str]) -> Result<LoopCommand, AppError> {
        let owned: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
        parse_loop_command(&owned)
    }

    fn expect_err<T: std::fmt::Debug>(result: Result<T, AppError>) -> AppError {
        match result {
            Ok(value) => panic!("expected an error, got {value:?}"),
            Err(err) => err,
        }
    }

    fn expect_ok<T>(result: Result<T, AppError>) -> T {
        match result {
            Ok(value) => value,
            Err(err) => panic!("expected Ok, got {err:?}"),
        }
    }

    #[test]
    fn parses_every_archive_subcommand() {
        assert_eq!(
            expect_ok(parse_archive(&[
                "plan",
                "--scope",
                "writing/operations",
                "--scope",
                "成稿"
            ])),
            ArchiveCommand::Plan {
                scope: vec!["writing/operations".to_owned(), "成稿".to_owned()]
            }
        );
        assert_eq!(
            expect_ok(parse_archive(&[
                "apply",
                "--plan",
                ".moonpub/plan.json",
                "--yes"
            ])),
            ArchiveCommand::Apply {
                plan: PathBuf::from(".moonpub/plan.json"),
                yes: true
            }
        );
        assert_eq!(
            expect_ok(parse_archive(&["verify"])),
            ArchiveCommand::Verify { scope: vec![] }
        );
    }

    #[test]
    fn parses_every_retention_and_loop_subcommand() {
        assert_eq!(
            expect_ok(parse_retention(&["scan", "--root", "output"])),
            RetentionCommand::Scan {
                root: Some(PathBuf::from("output"))
            }
        );
        assert_eq!(
            expect_ok(parse_retention(&["scan"])),
            RetentionCommand::Scan { root: None }
        );
        assert_eq!(
            expect_ok(parse_retention(&["apply", "--report", "r.json", "--yes"])),
            RetentionCommand::Apply {
                report: PathBuf::from("r.json"),
                yes: true
            }
        );
        assert_eq!(expect_ok(parse_loop(&["status"])), LoopCommand::Status);
        assert_eq!(
            expect_ok(parse_loop(&["review", "--window", "7d", "--write"])),
            LoopCommand::Review {
                window: RetentionWindow::Days7,
                write: true
            }
        );
        assert_eq!(
            expect_ok(parse_loop(&["review"])),
            LoopCommand::Review {
                window: RetentionWindow::Days30,
                write: false
            }
        );
        assert_eq!(expect_ok(parse_loop(&["advice"])), LoopCommand::Advice);
    }

    #[test]
    fn missing_subcommand_names_the_synopsis() {
        let err = expect_err(parse_archive(&[]));
        assert!(
            matches!(err, AppError::MissingValue(ARCHIVE_SUBCOMMAND_HINT)),
            "{err:?}"
        );
        let err = expect_err(parse_retention(&[]));
        assert!(
            matches!(err, AppError::MissingValue(RETENTION_SUBCOMMAND_HINT)),
            "{err:?}"
        );
        let err = expect_err(parse_loop(&[]));
        assert!(
            matches!(err, AppError::MissingValue(LOOP_SUBCOMMAND_HINT)),
            "{err:?}"
        );
    }

    #[test]
    fn unknown_subcommands_and_flags_are_reported() {
        let err = expect_err(parse_archive(&["nope"]));
        assert!(
            matches!(&err, AppError::UnknownCommand(value) if value == "archive nope"),
            "{err:?}"
        );
        let err = expect_err(parse_retention(&["nope"]));
        assert!(
            matches!(&err, AppError::UnknownCommand(value) if value == "retention nope"),
            "{err:?}"
        );
        let err = expect_err(parse_loop(&["nope"]));
        assert!(
            matches!(&err, AppError::UnknownCommand(value) if value == "loop nope"),
            "{err:?}"
        );
        let err = expect_err(parse_archive(&["plan", "--bogus"]));
        assert!(
            matches!(&err, AppError::UnknownOption(value) if value == "--bogus"),
            "{err:?}"
        );
        let err = expect_err(parse_loop(&["status", "extra"]));
        assert!(
            matches!(&err, AppError::UnknownCommand(value) if value == "extra"),
            "{err:?}"
        );
    }

    #[test]
    fn missing_values_repeated_flags_and_bad_windows_are_rejected() {
        let err = expect_err(parse_archive(&["apply", "--plan"]));
        assert!(matches!(err, AppError::MissingValue("--plan")), "{err:?}");
        let err = expect_err(parse_retention(&[
            "apply", "--report", "a.json", "--report", "b.json",
        ]));
        assert!(
            matches!(&err, AppError::UnknownOption(value) if value == "--report (repeated)"),
            "{err:?}"
        );
        let err = expect_err(parse_loop(&["review", "--window", "90d"]));
        assert!(
            matches!(&err, AppError::UnknownOption(value) if value == "--window 90d"),
            "{err:?}"
        );
        let err = expect_err(parse_loop(&["review", "--write", "--write"]));
        assert!(
            matches!(&err, AppError::UnknownOption(value) if value == "--write (repeated)"),
            "{err:?}"
        );
    }
}
