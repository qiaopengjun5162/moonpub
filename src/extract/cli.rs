use std::path::PathBuf;
use std::str::FromStr;

use crate::cli::flag_value;
use crate::error::AppError;

use super::media::CONTACT_SHEET_MAX_FRAMES;
use super::{ExtractCommand, MediaMode};

const VALUE_FLAGS: &[&str] = &[
    "--out",
    "--platform",
    "--lang",
    "--media",
    "--hooks",
    "--translate",
    "--whisper-model",
    "--whisper-bin",
    "--title",
    "--sheet-frames",
];

const BOOL_FLAGS: &[&str] = &[
    "--ai",
    "--summary",
    "--script",
    "--ocr",
    "--blueprint",
    "--check-blueprint",
    "--strict",
    "--export-cards",
    "--export-brief",
    "--declare-ai",
    "--contact-sheet",
];

const MAX_HOOKS: usize = 20;

pub(crate) fn parse_extract_command(args: &[String]) -> Result<ExtractCommand, AppError> {
    let tokens = split_tokens(args)?;
    let input = match tokens.positionals.as_slice() {
        [] => {
            return Err(AppError::MissingValue(
                "extract <url|file|dir> [--out <dir>] [--media none|cover|audio|video|all] [--ai]",
            ));
        }
        [input] => input.clone(),
        [_, extra, ..] => return Err(AppError::UnknownCommand(extra.clone())),
    };
    let media = match tokens.value("--media") {
        Some(raw) => MediaMode::parse(raw)?,
        None => MediaMode::All,
    };
    let hooks = match tokens.value("--hooks") {
        Some(raw) => Some(parse_hooks(raw)?),
        None => None,
    };
    let sheet_frames = match tokens.value("--sheet-frames") {
        Some(raw) => Some(parse_sheet_frames(raw)?),
        None => None,
    };
    let translate = tokens.value("--translate").map(str::to_owned);
    if translate
        .as_deref()
        .is_some_and(|value| value.trim().is_empty())
    {
        return Err(extract_error(
            "--translate needs a language name or code",
            "example: --translate en",
        ));
    }
    Ok(ExtractCommand {
        input,
        out: tokens.value("--out").map(PathBuf::from),
        platform: tokens.value("--platform").map(str::to_owned),
        lang: tokens.value("--lang").map(str::to_owned),
        media,
        ai: tokens.flag("--ai"),
        summary: tokens.flag("--summary"),
        hooks,
        script: tokens.flag("--script"),
        translate,
        ocr: tokens.flag("--ocr"),
        blueprint: tokens.flag("--blueprint"),
        check_blueprint: tokens.flag("--check-blueprint"),
        strict: tokens.flag("--strict"),
        export_cards: tokens.flag("--export-cards"),
        export_brief: tokens.flag("--export-brief"),
        declare_ai: tokens.flag("--declare-ai"),
        title: tokens.value("--title").map(str::to_owned),
        contact_sheet: tokens.flag("--contact-sheet"),
        sheet_frames,
        whisper_model: tokens.value("--whisper-model").map(PathBuf::from),
        whisper_bin: tokens.value("--whisper-bin").map(PathBuf::from),
    })
}

fn parse_hooks(raw: &str) -> Result<usize, AppError> {
    let value = usize::from_str(raw).map_err(|_| AppError::InvalidNumber {
        flag: "--hooks",
        value: raw.to_owned(),
    })?;
    if !(1..=MAX_HOOKS).contains(&value) {
        return Err(extract_error(
            &format!("--hooks must be between 1 and {MAX_HOOKS}, got {value}"),
            "try: --hooks 5",
        ));
    }
    Ok(value)
}

fn parse_sheet_frames(raw: &str) -> Result<usize, AppError> {
    let value = usize::from_str(raw).map_err(|_| AppError::InvalidNumber {
        flag: "--sheet-frames",
        value: raw.to_owned(),
    })?;
    if !(1..=CONTACT_SHEET_MAX_FRAMES).contains(&value) {
        return Err(extract_error(
            &format!(
                "--sheet-frames must be between 1 and {CONTACT_SHEET_MAX_FRAMES}, got {value}"
            ),
            "try: --sheet-frames 9",
        ));
    }
    Ok(value)
}

fn extract_error(message: &str, hint: &str) -> AppError {
    AppError::ExtractFailed {
        message: message.to_owned(),
        hint: hint.to_owned(),
    }
}

#[derive(Debug, Default)]
struct ExtractTokens {
    positionals: Vec<String>,
    values: Vec<(&'static str, String)>,
    flags: Vec<&'static str>,
}

impl ExtractTokens {
    fn value(&self, name: &'static str) -> Option<&str> {
        self.values
            .iter()
            .find(|(seen, _)| *seen == name)
            .map(|(_, value)| value.as_str())
    }

    fn flag(&self, name: &'static str) -> bool {
        self.flags.contains(&name)
    }
}

fn split_tokens(args: &[String]) -> Result<ExtractTokens, AppError> {
    let mut tokens = ExtractTokens::default();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        if let Some(&name) = VALUE_FLAGS.iter().find(|&&flag| flag == arg.as_str()) {
            if tokens.values.iter().any(|(seen, _)| *seen == name) {
                return Err(AppError::UnknownOption(format!("{name} (repeated)")));
            }
            let value = flag_value(&mut args, name)?;
            tokens.values.push((name, value));
        } else if let Some(&name) = BOOL_FLAGS.iter().find(|&&flag| flag == arg.as_str()) {
            if tokens.flags.contains(&name) {
                return Err(AppError::UnknownOption(format!("{name} (repeated)")));
            }
            tokens.flags.push(name);
        } else if arg.starts_with('-') {
            return Err(AppError::UnknownOption(arg.clone()));
        } else {
            tokens.positionals.push(arg.clone());
        }
    }
    Ok(tokens)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<ExtractCommand, AppError> {
        let owned: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
        parse_extract_command(&owned)
    }

    #[test]
    fn parses_defaults_and_flags() -> Result<(), Box<dyn std::error::Error>> {
        let command = parse(&[
            "https://v.douyin.com/abc",
            "--out",
            "tmp/out",
            "--media",
            "cover",
            "--ai",
            "--hooks",
            "7",
            "--translate",
            "en",
            "--lang",
            "zh",
        ])?;
        assert_eq!(command.input, "https://v.douyin.com/abc");
        assert_eq!(command.out, Some(PathBuf::from("tmp/out")));
        assert_eq!(command.media, MediaMode::Cover);
        assert!(command.ai);
        assert_eq!(command.hooks, Some(7));
        assert_eq!(command.translate.as_deref(), Some("en"));
        assert_eq!(command.lang.as_deref(), Some("zh"));
        Ok(())
    }

    #[test]
    fn flags_are_order_independent() -> Result<(), Box<dyn std::error::Error>> {
        let command = parse(&["--ocr", "note.png", "--summary", "--blueprint"])?;
        assert_eq!(command.input, "note.png");
        assert!(command.ocr);
        assert!(command.summary);
        assert!(command.blueprint);
        let default_off = parse(&["note.png"])?;
        assert!(!default_off.blueprint);
        let check = parse(&["--strict", "blueprint.json", "--check-blueprint"])?;
        assert!(check.check_blueprint && check.strict);
        assert!(!check.blueprint && !check.ai);
        let cards = parse(&[
            "blueprint.json",
            "--export-cards",
            "--declare-ai",
            "--title",
            "我的卡片标题",
        ])?;
        assert!(cards.export_cards && cards.declare_ai);
        assert_eq!(cards.title.as_deref(), Some("我的卡片标题"));
        assert!(!cards.contact_sheet && cards.sheet_frames.is_none());
        let brief = parse(&["blueprint.json", "--export-brief", "--title", "写作简报"])?;
        assert!(brief.export_brief && !brief.export_cards && !brief.declare_ai);
        assert_eq!(brief.title.as_deref(), Some("写作简报"));
        let sheet = parse(&["demo.mp4", "--contact-sheet", "--sheet-frames", "12"])?;
        assert!(sheet.contact_sheet);
        assert_eq!(sheet.sheet_frames, Some(12));
        Ok(())
    }

    #[test]
    fn rejects_invalid_sheet_frame_counts() {
        assert!(matches!(
            parse(&["demo.mp4", "--contact-sheet", "--sheet-frames", "0"]),
            Err(AppError::ExtractFailed { .. })
        ));
        assert!(matches!(
            parse(&["demo.mp4", "--contact-sheet", "--sheet-frames", "17"]),
            Err(AppError::ExtractFailed { .. })
        ));
        assert!(matches!(
            parse(&["demo.mp4", "--contact-sheet", "--sheet-frames", "many"]),
            Err(AppError::InvalidNumber { .. })
        ));
        assert!(matches!(
            parse(&["demo.mp4", "--contact-sheet", "--sheet-frames"]),
            Err(AppError::MissingValue("--sheet-frames"))
        ));
    }

    #[test]
    fn rejects_missing_input() {
        assert!(matches!(parse(&[]), Err(AppError::MissingValue(_))));
    }

    #[test]
    fn rejects_repeated_and_unknown_flags() {
        assert!(matches!(
            parse(&["a.png", "--out", "x", "--out", "y"]),
            Err(AppError::UnknownOption(_))
        ));
        assert!(matches!(
            parse(&["a.png", "--ai", "--ai"]),
            Err(AppError::UnknownOption(_))
        ));
        assert!(matches!(
            parse(&["a.png", "--nope"]),
            Err(AppError::UnknownOption(_))
        ));
    }

    #[test]
    fn rejects_invalid_media_and_hook_counts() {
        assert!(matches!(
            parse(&["a.png", "--media", "gif"]),
            Err(AppError::ExtractFailed { .. })
        ));
        assert!(matches!(
            parse(&["a.png", "--hooks", "0"]),
            Err(AppError::ExtractFailed { .. })
        ));
        assert!(matches!(
            parse(&["a.png", "--hooks", "many"]),
            Err(AppError::InvalidNumber { .. })
        ));
        assert!(matches!(
            parse(&["a.png", "--hooks"]),
            Err(AppError::MissingValue("--hooks"))
        ));
    }
}
