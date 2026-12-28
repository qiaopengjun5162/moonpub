use std::path::PathBuf;
use std::str::FromStr;

use crate::cli::flag_value;
use crate::error::AppError;
use crate::publish_ledger::Platform;

use super::{FeedbackCommand, FeedbackDraft, LessonDraft, Window};

pub(crate) const SUBCOMMAND_HINT: &str = "feedback <add|list|report|brief|sync-xhs|lesson>";

/// 解析 `feedback` 的各个子命令。
///
/// 与 `radar` 同一套口径：带值 flag 可出现在任意位置，带值 flag 后面紧跟另一个
/// 开关、多余路径、未知开关、重复开关都明确报错，不静默吞掉用户给的 token。
pub(crate) fn parse_feedback_command(args: &[String]) -> Result<FeedbackCommand, AppError> {
    let Some(sub) = args.first() else {
        return Err(AppError::MissingValue(SUBCOMMAND_HINT));
    };
    match sub.as_str() {
        "add" => parse_add(&args[1..]),
        "list" => parse_list(&args[1..]),
        "report" => parse_report(&args[1..]),
        "brief" => parse_brief(&args[1..]),
        "sync-xhs" => parse_sync_xhs(&args[1..]),
        "lesson" => parse_lesson(&args[1..]),
        other => Err(AppError::UnknownCommand(format!("feedback {other}"))),
    }
}

#[derive(Debug, Default)]
struct FeedbackTokens {
    positionals: Vec<String>,
    values: Vec<(&'static str, String)>,
}

fn split_tokens(args: &[String], value_flags: &[&'static str]) -> Result<FeedbackTokens, AppError> {
    let mut tokens = FeedbackTokens::default();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let matched = value_flags
            .iter()
            .copied()
            .find(|flag| *flag == arg.as_str());
        if let Some(name) = matched {
            if tokens.values.iter().any(|(seen, _)| *seen == name) {
                return Err(AppError::UnknownOption(format!("{name} (repeated)")));
            }
            let value = flag_value(&mut args, name)?;
            tokens.values.push((name, value));
        } else if arg.starts_with('-') {
            return Err(AppError::UnknownOption(arg.clone()));
        } else {
            tokens.positionals.push(arg.clone());
        }
    }
    Ok(tokens)
}

impl FeedbackTokens {
    fn value(&self, name: &'static str) -> Option<&str> {
        self.values
            .iter()
            .find(|(seen, _)| *seen == name)
            .map(|(_, value)| value.as_str())
    }

    fn require(&self, name: &'static str) -> Result<String, AppError> {
        self.value(name)
            .map(str::to_owned)
            .ok_or(AppError::MissingValue(name))
    }

    fn parsed<T: FromStr>(&self, name: &'static str) -> Result<Option<T>, AppError> {
        match self.value(name) {
            Some(raw) => Ok(Some(raw.parse().map_err(|_| AppError::InvalidNumber {
                flag: name,
                value: raw.to_owned(),
            })?)),
            None => Ok(None),
        }
    }

    fn no_positionals(&self) -> Result<(), AppError> {
        if let Some(extra) = self.positionals.first() {
            return Err(AppError::UnknownCommand(extra.clone()));
        }
        Ok(())
    }

    fn single_positional(&self, usage: &'static str) -> Result<PathBuf, AppError> {
        match self.positionals.as_slice() {
            [] => Err(AppError::MissingValue(usage)),
            [path] => Ok(PathBuf::from(path)),
            [_, extra, ..] => Err(AppError::UnknownCommand(extra.clone())),
        }
    }
}

fn parse_platform(raw: &str) -> Result<Platform, AppError> {
    Platform::parse(raw).ok_or_else(|| AppError::UnknownOption(format!("--platform {raw}")))
}

fn positive(value: usize, message: &'static str) -> Result<usize, AppError> {
    if value == 0 {
        return Err(AppError::MissingValue(message));
    }
    Ok(value)
}

const ADD_FLAGS: &[&str] = &[
    "--platform",
    "--views",
    "--likes",
    "--comments",
    "--collects",
    "--shares",
    "--url",
    "--note",
];

fn parse_add(args: &[String]) -> Result<FeedbackCommand, AppError> {
    let tokens = split_tokens(args, ADD_FLAGS)?;
    let article = tokens.single_positional(
        "feedback add <article.md> --platform <id> --views/--likes/--comments ...",
    )?;
    let platform = parse_platform(&tokens.require("--platform")?)?;
    let draft = FeedbackDraft {
        article,
        platform,
        url: tokens.value("--url").map(str::to_owned),
        views: tokens.parsed("--views")?,
        likes: tokens.parsed("--likes")?,
        comments: tokens.parsed("--comments")?,
        collects: tokens.parsed("--collects")?,
        shares: tokens.parsed("--shares")?,
        note: tokens.value("--note").unwrap_or_default().to_owned(),
    };
    if draft.views.is_none()
        && draft.likes.is_none()
        && draft.comments.is_none()
        && draft.collects.is_none()
        && draft.shares.is_none()
    {
        return Err(AppError::MissingValue(
            "at least one of --views / --likes / --comments / --collects / --shares",
        ));
    }
    Ok(FeedbackCommand::Add(draft))
}

const LIST_FLAGS: &[&str] = &["--platform", "--slug", "--limit"];

fn parse_list(args: &[String]) -> Result<FeedbackCommand, AppError> {
    let tokens = split_tokens(args, LIST_FLAGS)?;
    tokens.no_positionals()?;
    let platform = tokens.value("--platform").map(parse_platform).transpose()?;
    let limit = match tokens.parsed::<usize>("--limit")? {
        None => super::DEFAULT_LIST_LIMIT,
        Some(value) => positive(value, "--limit 至少为 1")?,
    };
    Ok(FeedbackCommand::List {
        platform,
        slug: tokens.value("--slug").map(str::to_owned),
        limit,
    })
}

const REPORT_FLAGS: &[&str] = &["--platform", "--top", "--window"];

fn parse_window(raw: &str) -> Result<Window, AppError> {
    match raw {
        "7d" => Ok(Window::Days7),
        "30d" => Ok(Window::Days30),
        other => Err(AppError::UnknownOption(format!(
            "--window {other}（可选 7d / 30d）"
        ))),
    }
}

fn parse_report(args: &[String]) -> Result<FeedbackCommand, AppError> {
    let tokens = split_tokens(args, REPORT_FLAGS)?;
    tokens.no_positionals()?;
    let platform = tokens.value("--platform").map(parse_platform).transpose()?;
    let top = match tokens.parsed::<usize>("--top")? {
        None => super::DEFAULT_TOP,
        Some(value) => positive(value, "--top 至少为 1")?,
    };
    let window = tokens.value("--window").map(parse_window).transpose()?;
    Ok(FeedbackCommand::Report {
        platform,
        top,
        window,
    })
}

fn parse_sync_xhs(args: &[String]) -> Result<FeedbackCommand, AppError> {
    let mut positionals: Vec<String> = Vec::new();
    let mut apply = false;
    let mut match_title = false;
    for arg in args {
        match arg.as_str() {
            "--apply" => {
                if apply {
                    return Err(AppError::UnknownOption("--apply (repeated)".to_owned()));
                }
                apply = true;
            }
            "--match-title" => {
                if match_title {
                    return Err(AppError::UnknownOption(
                        "--match-title (repeated)".to_owned(),
                    ));
                }
                match_title = true;
            }
            other if other.starts_with('-') => {
                return Err(AppError::UnknownOption(other.to_owned()));
            }
            other => positionals.push(other.to_owned()),
        }
    }
    let report = match positionals.as_slice() {
        [] => return Err(AppError::MissingValue("feedback sync-xhs <report.json>")),
        [path] => PathBuf::from(path),
        [_, extra, ..] => return Err(AppError::UnknownCommand(extra.clone())),
    };
    Ok(FeedbackCommand::SyncXhs {
        report,
        apply,
        match_title,
    })
}

const BRIEF_FLAGS: &[&str] = &["--platform"];

fn parse_brief(args: &[String]) -> Result<FeedbackCommand, AppError> {
    let tokens = split_tokens(args, BRIEF_FLAGS)?;
    let article = tokens.single_positional("feedback brief <article.md>")?;
    let platform = tokens.value("--platform").map(parse_platform).transpose()?;
    Ok(FeedbackCommand::Brief { article, platform })
}

fn parse_lesson(args: &[String]) -> Result<FeedbackCommand, AppError> {
    let Some(sub) = args.first() else {
        return Err(AppError::MissingValue("feedback lesson <add|list>"));
    };
    match sub.as_str() {
        "add" => parse_lesson_add(&args[1..]),
        "list" => parse_lesson_list(&args[1..]),
        other => Err(AppError::UnknownCommand(format!("feedback lesson {other}"))),
    }
}

const LESSON_ADD_FLAGS: &[&str] = &[
    "--platform",
    "--changed",
    "--why",
    "--why-kind",
    "--outcome",
    "--next",
];

/// 四要素必填且非空：缺一个就指名道姓报错，不落半条经验。
fn require_element(tokens: &FeedbackTokens, name: &'static str) -> Result<String, AppError> {
    let value = tokens.require(name)?;
    if value.trim().is_empty() {
        return Err(AppError::MissingValue(name));
    }
    Ok(value.trim().to_owned())
}

fn parse_why_kind(raw: &str) -> Result<String, AppError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "rule" | "规则" => Ok("rule".to_owned()),
        "data" | "数据" => Ok("data".to_owned()),
        "judgment" | "judgement" | "判断" => Ok("judgment".to_owned()),
        other => Err(AppError::UnknownOption(format!(
            "--why-kind {other}（可选 rule/规则、data/数据、judgment/判断）"
        ))),
    }
}

fn parse_lesson_add(args: &[String]) -> Result<FeedbackCommand, AppError> {
    let tokens = split_tokens(args, LESSON_ADD_FLAGS)?;
    let article = match tokens.positionals.as_slice() {
        [] => None,
        [path] => Some(PathBuf::from(path)),
        [_, extra, ..] => return Err(AppError::UnknownCommand(extra.clone())),
    };
    let platform = tokens.value("--platform").map(parse_platform).transpose()?;
    let why_kind = tokens.value("--why-kind").map(parse_why_kind).transpose()?;
    Ok(FeedbackCommand::LessonAdd(LessonDraft {
        article,
        platform,
        changed: require_element(&tokens, "--changed")?,
        why: require_element(&tokens, "--why")?,
        why_kind,
        outcome: require_element(&tokens, "--outcome")?,
        next_rule: require_element(&tokens, "--next")?,
    }))
}

fn parse_lesson_list(args: &[String]) -> Result<FeedbackCommand, AppError> {
    let tokens = split_tokens(args, LIST_FLAGS)?;
    tokens.no_positionals()?;
    let platform = tokens.value("--platform").map(parse_platform).transpose()?;
    let limit = match tokens.parsed::<usize>("--limit")? {
        None => super::DEFAULT_LIST_LIMIT,
        Some(value) => positive(value, "--limit 至少为 1")?,
    };
    Ok(FeedbackCommand::LessonList {
        platform,
        slug: tokens.value("--slug").map(str::to_owned),
        limit,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| item.to_string()).collect()
    }

    #[test]
    fn missing_subcommand_hint_lists_every_variant() {
        let err = parse_feedback_command(&[]).expect_err("no subcommand is an error");
        let AppError::MissingValue(hint) = err else {
            panic!("expected MissingValue, got {err:?}");
        };
        for sub in ["add", "list", "report", "brief", "sync-xhs", "lesson"] {
            assert!(hint.contains(sub), "hint omits {sub}: {hint}");
        }
    }

    #[test]
    fn add_parses_every_metric_in_any_order() {
        let command = parse_feedback_command(&args(&[
            "add",
            "--platform",
            "小红书",
            "--views",
            "1200",
            "a.md",
            "--likes",
            "30",
            "--comments",
            "5",
            "--collects",
            "8",
            "--shares",
            "2",
            "--url",
            "https://example.com/p",
            "--note",
            "评论在问教程",
        ]))
        .expect("valid add args");
        let FeedbackCommand::Add(draft) = command else {
            panic!("expected Add");
        };
        assert_eq!(draft.article, PathBuf::from("a.md"));
        assert_eq!(draft.platform, Platform::Xhs);
        assert_eq!(draft.views, Some(1200));
        assert_eq!(draft.likes, Some(30));
        assert_eq!(draft.comments, Some(5));
        assert_eq!(draft.collects, Some(8));
        assert_eq!(draft.shares, Some(2));
        assert_eq!(draft.url.as_deref(), Some("https://example.com/p"));
        assert_eq!(draft.note, "评论在问教程");
    }

    #[test]
    fn add_requires_platform_and_at_least_one_metric() {
        let err = parse_feedback_command(&args(&["add", "a.md", "--views", "10"]))
            .expect_err("platform is required");
        assert!(
            matches!(&err, AppError::MissingValue("--platform")),
            "{err:?}"
        );

        let err = parse_feedback_command(&args(&["add", "a.md", "--platform", "xhs"]))
            .expect_err("at least one metric is required");
        let AppError::MissingValue(hint) = err else {
            panic!("expected MissingValue");
        };
        assert!(hint.contains("--views"), "{hint}");

        let err = parse_feedback_command(&args(&["add", "--platform", "xhs", "--views", "3"]))
            .expect_err("article path is required");
        assert!(
            matches!(&err, AppError::MissingValue(hint) if hint.starts_with("feedback add")),
            "{err:?}"
        );
    }

    #[test]
    fn add_rejects_unknown_platform_and_invalid_numbers() {
        let err = parse_feedback_command(&args(&[
            "add",
            "a.md",
            "--platform",
            "myspace",
            "--views",
            "1",
        ]))
        .expect_err("unknown platform");
        assert!(
            matches!(&err, AppError::UnknownOption(value) if value.contains("myspace")),
            "{err:?}"
        );

        let err = parse_feedback_command(&args(&[
            "add",
            "a.md",
            "--platform",
            "xhs",
            "--views",
            "-3",
        ]))
        .expect_err("negative is not u64");
        assert!(
            matches!(
                &err,
                AppError::MissingValue("--views") | AppError::InvalidNumber { .. }
            ),
            "a value starting with '-' must not be swallowed as a number: {err:?}"
        );
    }

    #[test]
    fn list_and_report_use_defaults_and_apply_filters() {
        let list = parse_feedback_command(&args(&["list"])).expect("bare list");
        assert_eq!(
            list,
            FeedbackCommand::List {
                platform: None,
                slug: None,
                limit: super::super::DEFAULT_LIST_LIMIT,
            }
        );
        let list = parse_feedback_command(&args(&[
            "list",
            "--platform",
            "bili",
            "--slug",
            "demo",
            "--limit",
            "5",
        ]))
        .expect("filtered list");
        assert_eq!(
            list,
            FeedbackCommand::List {
                platform: Some(Platform::Bili),
                slug: Some("demo".to_owned()),
                limit: 5,
            }
        );
        let report =
            parse_feedback_command(&args(&["report", "--platform", "wechat", "--top", "3"]))
                .expect("filtered report");
        assert_eq!(
            report,
            FeedbackCommand::Report {
                platform: Some(Platform::Wechat),
                top: 3,
                window: None,
            }
        );
        let window = parse_feedback_command(&args(&[
            "report",
            "--window",
            "7d",
            "--platform",
            "wechat",
            "--top",
            "3",
        ]))
        .expect("window parses before other switches");
        assert_eq!(
            window,
            FeedbackCommand::Report {
                platform: Some(Platform::Wechat),
                top: 3,
                window: Some(Window::Days7),
            }
        );
        let bad_window =
            parse_feedback_command(&args(&["report", "--window", "12h"])).expect_err("bad window");
        assert!(matches!(bad_window, AppError::UnknownOption(v) if v.contains("--window 12h")));
        let brief = parse_feedback_command(&args(&["brief", "--platform", "xhs", "a.md"]))
            .expect("brief parses switch before path");
        assert_eq!(
            brief,
            FeedbackCommand::Brief {
                article: PathBuf::from("a.md"),
                platform: Some(Platform::Xhs),
            }
        );
    }

    #[test]
    fn rejects_stray_paths_unknown_switches_repeats_and_zero_limits() {
        let err = parse_feedback_command(&args(&["report", "stray.md"])).expect_err("stray path");
        assert!(matches!(&err, AppError::UnknownCommand(v) if v == "stray.md"));

        let err = parse_feedback_command(&args(&["list", "--typo"])).expect_err("unknown switch");
        assert!(matches!(&err, AppError::UnknownOption(v) if v == "--typo"));

        let err =
            parse_feedback_command(&args(&["list", "--platform", "xhs", "--platform", "bili"]))
                .expect_err("repeated switch");
        assert!(
            matches!(&err, AppError::UnknownOption(v) if v.contains("--platform")),
            "{err:?}"
        );

        let err = parse_feedback_command(&args(&["list", "--limit", "0"])).expect_err("zero limit");
        assert!(matches!(&err, AppError::MissingValue("--limit 至少为 1")));

        let err = parse_feedback_command(&args(&["report", "--top", "0"])).expect_err("zero top");
        assert!(matches!(&err, AppError::MissingValue("--top 至少为 1")));

        let err = parse_feedback_command(&args(&["list", "--platform", "--slug", "a"]))
            .expect_err("a switch is not a value");
        assert!(matches!(&err, AppError::MissingValue("--platform")));

        let synced = parse_feedback_command(&args(&[
            "sync-xhs",
            "report.json",
            "--apply",
            "--match-title",
        ]))
        .expect("boolean switches parse after the path");
        assert_eq!(
            synced,
            FeedbackCommand::SyncXhs {
                report: PathBuf::from("report.json"),
                apply: true,
                match_title: true,
            }
        );
        let err = parse_feedback_command(&args(&["sync-xhs", "--apply"]))
            .expect_err("boolean switches are not the report path");
        assert!(matches!(&err, AppError::MissingValue(v) if v.contains("<report.json>")));
        let err = parse_feedback_command(&args(&["sync-xhs", "a.json", "--apply", "--apply"]))
            .expect_err("repeated boolean switch");
        assert!(matches!(&err, AppError::UnknownOption(v) if v.contains("repeated")));
    }

    #[test]
    fn lesson_add_parses_four_elements_without_metrics() {
        let command = parse_feedback_command(&args(&[
            "lesson",
            "add",
            "--platform",
            "抖音",
            "--changed",
            "漏配音乐删掉重发",
            "--why",
            "抖音图文必须配热门音乐",
            "--why-kind",
            "规则",
            "--outcome",
            "重发后正常",
            "--next",
            "抖音图文发布前必须配热门音乐",
        ]))
        .expect("valid lesson add without article or metrics");
        let FeedbackCommand::LessonAdd(draft) = command else {
            panic!("expected LessonAdd");
        };
        assert_eq!(draft.article, None);
        assert_eq!(draft.platform, Some(Platform::Douyin));
        assert_eq!(draft.why_kind.as_deref(), Some("rule"));
        assert_eq!(draft.next_rule, "抖音图文发布前必须配热门音乐");

        // 文章路径可选、位置不限；不给平台 = 通用规范。
        let command = parse_feedback_command(&args(&[
            "lesson",
            "add",
            "--changed",
            "a",
            "demo.md",
            "--why",
            "b",
            "--outcome",
            "待观察",
            "--next",
            "c",
        ]))
        .expect("lesson add with article, no platform");
        let FeedbackCommand::LessonAdd(draft) = command else {
            panic!("expected LessonAdd");
        };
        assert_eq!(draft.article, Some(PathBuf::from("demo.md")));
        assert_eq!(draft.platform, None);

        let list = parse_feedback_command(&args(&[
            "lesson",
            "list",
            "--platform",
            "douyin",
            "--limit",
            "3",
        ]))
        .expect("lesson list");
        assert_eq!(
            list,
            FeedbackCommand::LessonList {
                platform: Some(Platform::Douyin),
                slug: None,
                limit: 3,
            }
        );
    }

    #[test]
    fn lesson_add_requires_each_of_the_four_elements() {
        for missing in ["--changed", "--why", "--outcome", "--next"] {
            let mut argv = vec!["lesson", "add"];
            for flag in ["--changed", "--why", "--outcome", "--next"] {
                if flag != missing {
                    argv.push(flag);
                    argv.push("x");
                }
            }
            let err = parse_feedback_command(&args(&argv)).expect_err("element is required");
            assert!(
                matches!(&err, AppError::MissingValue(name) if *name == missing),
                "missing {missing}: {err:?}"
            );
        }
        let err = parse_feedback_command(&args(&[
            "lesson",
            "add",
            "--changed",
            " ",
            "--why",
            "b",
            "--outcome",
            "待观察",
            "--next",
            "c",
        ]))
        .expect_err("blank element is missing");
        assert!(matches!(&err, AppError::MissingValue("--changed")));

        let err = parse_feedback_command(&args(&["lesson"])).expect_err("bare lesson");
        assert!(matches!(&err, AppError::MissingValue(v) if v.contains("<add|list>")));
        let err = parse_feedback_command(&args(&["lesson", "bogus"])).expect_err("unknown");
        assert!(matches!(&err, AppError::UnknownCommand(v) if v == "feedback lesson bogus"));
        let err = parse_feedback_command(&args(&[
            "lesson",
            "add",
            "--changed",
            "a",
            "--why",
            "b",
            "--why-kind",
            "guess",
            "--outcome",
            "待观察",
            "--next",
            "c",
        ]))
        .expect_err("unknown why-kind");
        assert!(matches!(&err, AppError::UnknownOption(v) if v.contains("--why-kind guess")));
    }
}
