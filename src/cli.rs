use std::path::{Path, PathBuf};

use crate::bili::{BiliCommand, parse_bili_command};
use crate::config::Config;
use crate::draft::NewTemplate;
use crate::error::AppError;
use crate::extract::{ExtractCommand, parse_extract_command};
use crate::feedback::{FeedbackCommand, parse_feedback_command};
use crate::knowledge::{
    ArchiveCommand, LoopCommand, RetentionCommand, parse_archive_command, parse_loop_command,
    parse_retention_command,
};
use crate::mcp_config::McpClient;
use crate::package_all::{PackageAllArgs, PackagePlatform};
use crate::publish_ledger::Platform;
use crate::radar::{RadarCommand, parse_radar_command};
use crate::wiki::{WikiCommand, parse_wiki_command};
use crate::youtube::{YoutubeCommand, parse_youtube_command};

const DEFAULT_CONFIG: &str = "moonpub.toml";

/// A token beginning with `-` is a switch, never a path or a flag value.
///
/// One shared shape check keeps positional parsing, flag-value consumption and
/// the global option scanner from disagreeing on whether `-x` is a value.
fn looks_like_switch(token: &str) -> bool {
    token.starts_with('-')
}

/// Consume the next argument as a value for a named flag (e.g., "--style dark").
///
/// Accepts both borrowed (`&String`) and owned (`String`) iterator items, so the
/// global option scanner and the subcommand scanners share the same guard.
/// A value that itself looks like a switch means the caller forgot the value;
/// reporting `MissingValue` beats silently swallowing the next switch.
pub fn flag_value<I, T>(extra: &mut I, name: &'static str) -> Result<String, AppError>
where
    I: Iterator<Item = T>,
    T: AsRef<str>,
{
    let value = extra.next().ok_or(AppError::MissingValue(name))?;
    let text = value.as_ref();
    if looks_like_switch(text) {
        return Err(AppError::MissingValue(name));
    }
    Ok(text.to_owned())
}

/// Returns the positional argument at `index`, reporting `usage` when absent.
///
/// Most subcommands take exactly one path argument; without this every arm
/// repeated `rest.get(1).ok_or(...)` plus its own usage string. A token shaped
/// like a switch is rejected instead of being recorded as a path or a slug.
fn positional(rest: &[String], index: usize, usage: &'static str) -> Result<String, AppError> {
    let value = rest.get(index).ok_or(AppError::MissingValue(usage))?;
    if looks_like_switch(value) {
        return Err(AppError::UnknownOption(value.clone()));
    }
    Ok(value.clone())
}

/// Returns the path argument at `index`.
fn path_arg(rest: &[String], index: usize, usage: &'static str) -> Result<PathBuf, AppError> {
    Ok(PathBuf::from(positional(rest, index, usage)?))
}

/// Rejects any token past the fixed number of positionals a command accepts.
///
/// `status`, `list-drafts`, `version`, `workspace`, `layout-recipes`, `fetch`
/// and `delete-draft` take a fixed arity and no options beyond the global
/// `--json`, but they used to ignore everything after their positional. That
/// is merely untidy for the read-only ones, and dangerous for `delete-draft`:
/// it has no dry-run mode, so `delete-draft <id> --dry-run` deleted the draft
/// the caller thought it was previewing.
///
/// `--json` stays allowed because the trailing spelling is documented for
/// machine-readable commands; `supports_subcommand_json` only strips it for
/// some of them, so the rest must tolerate it here.
fn reject_extra_args(rest: &[String], consumed: usize) -> Result<(), AppError> {
    let extra = rest.get(consumed..).unwrap_or(&[]);
    reject_unexpected(extra, &["--json"])
}

/// Joins free-form text arguments such as `new <title>` / `write <idea>`.
///
/// Titles with spaces are the normal case for Chinese and English prose, and
/// `draft.rs` already stores them verbatim (`我的 第一篇 文章`). Taking only
/// `rest[1]` silently truncated the title to its first word while still
/// reporting success. Unknown flags must not become part of the title; a
/// trailing `--json` stays tolerated because `new` / `write` are not in
/// `supports_subcommand_json`, so that spelling still reaches this arm.
fn join_free_text(rest: &[String], usage: &'static str) -> Result<String, AppError> {
    let mut words = Vec::new();
    for arg in &rest[1..] {
        if arg == "--json" {
            continue;
        }
        if arg.starts_with('-') {
            return Err(AppError::UnknownOption(arg.clone()));
        }
        words.push(arg.as_str());
    }
    let text = words.join(" ");
    if text.trim().is_empty() {
        return Err(AppError::MissingValue(usage));
    }
    Ok(text)
}

/// Parses `new <title> [--template tutorial]`.
///
/// Mirrors `quote_text_flags`: free-form title words may appear before or after
/// `--template`, unknown flags are rejected, repeating the flag is an error, and
/// a trailing `--json` stays tolerated (the spelling `join_free_text` kept).
fn parse_new_command(rest: &[String]) -> Result<Command, AppError> {
    let mut words: Vec<&str> = Vec::new();
    let mut template: Option<NewTemplate> = None;
    let mut index = 1;
    while index < rest.len() {
        let arg = rest[index].as_str();
        if arg == "--template" {
            if template.is_some() {
                return Err(AppError::UnknownOption(arg.to_owned()));
            }
            index += 1;
            let value = flag_value(&mut rest[index..].iter(), "--template")?;
            let Some(parsed) = NewTemplate::parse(&value) else {
                return Err(AppError::UnknownOption(format!("--template {value}")));
            };
            template = Some(parsed);
            index += 1;
            continue;
        }
        if arg == "--json" {
            index += 1;
            continue;
        }
        if looks_like_switch(arg) {
            return Err(AppError::UnknownOption(arg.to_owned()));
        }
        words.push(arg);
        index += 1;
    }
    let title = words.join(" ");
    if title.trim().is_empty() {
        return Err(AppError::MissingValue("new <title> [--template tutorial]"));
    }
    Ok(Command::New { title, template })
}

/// `quote` 的全部输入：一句原文 + 四个可选件。
///
/// 抽成结构体而不是继续加长元组：用户 2026-12-14 定的日常形态是「只给文字和封面」，
/// 这条流水线的入口每加一个字段都改一次返回类型，迟早有一个调用点漏改。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct QuoteArgs {
    pub text: String,
    /// 显式标题；不给就从原文第一句里取（可能被截断成 24 字加省略号）。
    pub title: Option<String>,
    pub source: Option<String>,
    pub photos: Option<PathBuf>,
    /// 封面图：同一张图派生封面缩略图和文内题头图，见 `quote::prepare_cover_assets`。
    pub cover: Option<PathBuf>,
    /// 文内大字（通常是书名）。绝不由 title 顶替。
    pub heading: Option<String>,
    /// 文内副行（作者/译者）。
    pub subheading: Option<String>,
}

/// Split free-form text (the quote) from the optional `--source <出处>` flags
/// for `quote <一句话> [--source <出处>] [--cover <图>] [--heading <书名>]
/// [--subheading <作者>]`.
///
/// The flags may appear before or after the prose. Every token is accounted
/// for: a value that looks like a switch is a `MissingValue`, an unknown flag
/// is an `UnknownOption`, a repeated flag is an error, and a non-flag token
/// joins the quote verbatim. This mirrors `path_and_flags_with_values` so the
/// free-text-plus-flags shape cannot silently swallow arguments the way the
/// old scanners did.
fn quote_text_flags(rest: &[String], usage: &'static str) -> Result<QuoteArgs, AppError> {
    let mut words: Vec<&str> = Vec::new();
    let mut args = QuoteArgs::default();
    let mut index = 1;
    while index < rest.len() {
        let arg = rest[index].as_str();
        // 取成 `&'static str` 再交给 `flag_value`：它的签名要求静态字面量，
        // 直接传 `arg`（借用自 `rest`）会把 `rest` 的生命周期泄漏进错误类型。
        let flag: Option<&'static str> = match arg {
            "--title" => Some("--title"),
            "--source" => Some("--source"),
            "--photos" => Some("--photos"),
            "--cover" => Some("--cover"),
            "--heading" => Some("--heading"),
            "--subheading" => Some("--subheading"),
            _ => None,
        };
        if let Some(flag) = flag {
            let already_taken = match flag {
                "--title" => args.title.is_some(),
                "--source" => args.source.is_some(),
                "--photos" => args.photos.is_some(),
                "--cover" => args.cover.is_some(),
                "--heading" => args.heading.is_some(),
                _ => args.subheading.is_some(),
            };
            if already_taken {
                return Err(AppError::UnknownOption(arg.to_owned()));
            }
            index += 1;
            let value = flag_value(&mut rest[index..].iter(), flag)?;
            match flag {
                "--title" => args.title = Some(value),
                "--source" => args.source = Some(value),
                "--photos" => args.photos = Some(PathBuf::from(value)),
                "--cover" => args.cover = Some(PathBuf::from(value)),
                "--heading" => args.heading = Some(value),
                _ => args.subheading = Some(value),
            }
            index += 1;
            continue;
        }
        if looks_like_switch(arg) {
            return Err(AppError::UnknownOption(arg.to_owned()));
        }
        words.push(arg);
        index += 1;
    }
    let text = words.join(" ");
    if text.trim().is_empty() {
        return Err(AppError::MissingValue(usage));
    }
    args.text = text;
    Ok(args)
}

/// Rejects any argument outside `allowed`.
///
/// Keeps the CLI's two error shapes: a leading dash is an unknown option,
/// anything else an unknown command.
fn reject_unexpected(args: &[String], allowed: &[&str]) -> Result<(), AppError> {
    for arg in args {
        if allowed.contains(&arg.as_str()) {
            continue;
        }
        return Err(if arg.starts_with('-') {
            AppError::UnknownOption(arg.clone())
        } else {
            AppError::UnknownCommand(arg.clone())
        });
    }
    Ok(())
}

/// Zero-flag positional commands accept exactly `<path>`; everything after it
/// used to be silently dropped, so a typo like `--stric` or a second path went
/// unnoticed. A trailing `--json` stays allowed: `supports_subcommand_json`
/// only strips it for machine-readable commands, and these arms must not turn
/// the long-standing `cmd <path> --json` spelling into an error.
fn reject_stray_args_after_path(rest: &[String]) -> Result<(), AppError> {
    reject_unexpected(&rest[2..], &["--json"])
}

/// 只有一个位置路径、除尾随 `--json` 外不接受任何 token 的命令。
///
/// 原本每条分支都是「取路径 → 拒绝多余 token → 构造」三行，漏掉第二行就等于
/// `moonpub check a.md b.md` 静默只读第一个路径，而这条铁律在 7 个分支里各抄
/// 一遍。收成一个返回路径的函数后，分支只剩声明用途和构造。
fn one_path(rest: &[String], usage: &'static str) -> Result<PathBuf, AppError> {
    let article = path_arg(rest, 1, usage)?;
    reject_stray_args_after_path(rest)?;
    Ok(article)
}

/// `polish` / `expand` 的单路径 + 可选 `--suggest` 形状；保留原「未知开关优先于缺路径」
/// 的错误优先级，同时允许 `--suggest` 出现在路径前后。
fn path_and_suggest_flag(
    rest: &[String],
    usage: &'static str,
) -> Result<(PathBuf, bool), AppError> {
    if let Some(first) = rest.get(1)
        && first.starts_with('-')
        && first != "--suggest"
    {
        return Err(AppError::UnknownOption(first.clone()));
    }
    let (article, flags) = path_and_flags(rest, usage)?;
    for flag in &flags {
        if *flag != "--suggest" && *flag != "--json" {
            return Err(if flag.starts_with('-') {
                AppError::UnknownOption((*flag).clone())
            } else {
                AppError::UnknownCommand((*flag).clone())
            });
        }
    }
    Ok((article, flags.iter().any(|flag| *flag == "--suggest")))
}

fn parse_polish_or_expand(command: &str, rest: &[String]) -> Result<Command, AppError> {
    let usage = if command == "polish" {
        "polish <article.md>"
    } else {
        "expand <article.md>"
    };
    let (article, suggest) = path_and_suggest_flag(rest, usage)?;
    Ok(if command == "polish" {
        Command::Polish { article, suggest }
    } else {
        Command::Expand { article, suggest }
    })
}

fn parse_apply_suggestion(rest: &[String]) -> Result<Command, AppError> {
    let suggestion = path_arg(rest, 1, "apply-suggestion <suggestion.md>")?;
    reject_unexpected(&rest[2..], &["--confirm"])?;
    Ok(Command::ApplySuggestion {
        suggestion,
        confirm: rest[2..].iter().any(|arg| arg == "--confirm"),
    })
}

/// 零位置参数的只读命令：`command` 是它唯一可能的结果。
///
/// `reject_extra_args(rest, 1)` 和 `reject_unexpected(&rest[1..], &["--json"])`
/// 是同一件事的两种写法，散在 9 条分支里。收拢后「哪些命令容忍尾随 `--json`」
/// 一处就能 grep 到答案，新增只读命令也不必再抄一遍判断。
fn bare(rest: &[String], command: Command) -> Result<Command, AppError> {
    reject_extra_args(rest, 1)?;
    Ok(command)
}

/// 只读命令的单开关公共形状：先按允许集校验，再回答该开关是否出现。
fn flag_in(rest: &[String], allowed: &[&str], name: &str) -> Result<bool, AppError> {
    reject_unexpected(&rest[1..], allowed)?;
    Ok(rest[1..].iter().any(|arg| arg == name))
}

/// Parses the `--headed` / `--temporary-profile` pair shared by the
/// browser-driven subcommands.
fn browser_flags(args: &[String]) -> Result<(bool, bool), AppError> {
    let mut headed = false;
    let mut temporary_profile = false;
    Tokens::args(args)
        .flag("--headed", &mut headed)
        .flag("--temporary-profile", &mut temporary_profile)
        .run()?;
    Ok((headed, temporary_profile))
}

/// Splits `rest[1..]` into the single positional path and the remaining flag
/// tokens for commands whose flags are all boolean (e.g. `preview`, `push`,
/// `preflight`, `draft-from-inbox`).
///
/// Thin wrapper over [`path_and_flags_with_values`] so every single-path
/// command shares one scanner.
fn path_and_flags<'a>(
    rest: &'a [String],
    usage: &'static str,
) -> Result<(PathBuf, Vec<&'a String>), AppError> {
    path_and_flags_with_values(rest, usage, &[])
}

/// Splits `rest[1..]` into the single positional path and the remaining flag
/// tokens, tolerating flags before or after the positional.
///
/// `value_flags` names the flags that consume the next token as their value
/// (`--style <name>`, `--target <target>`, …). Pairing values with their flags
/// removes the ambiguity that used to keep these commands on the old "path must
/// be `rest[1]`" contract: the first leftover non-flag token is the path.
///
/// Flag/value pairs and stray tokens are returned **in their original order**,
/// leaving the caller's `match` to decide between `UnknownOption` and
/// `UnknownCommand`. That preserves the long-standing "unknown flag wins over
/// extra positional" error priority.
fn path_and_flags_with_values<'a>(
    rest: &'a [String],
    usage: &'static str,
    value_flags: &[&'static str],
) -> Result<(PathBuf, Vec<&'a String>), AppError> {
    let mut positional: Option<PathBuf> = None;
    let mut tokens: Vec<&'a String> = Vec::new();
    let mut index = 1;
    while index < rest.len() {
        let arg = &rest[index];
        if let Some(name) = value_flags
            .iter()
            .copied()
            .find(|flag| *flag == arg.as_str())
        {
            tokens.push(arg);
            let value = rest.get(index + 1).ok_or(AppError::MissingValue(name))?;
            if looks_like_switch(value) {
                return Err(AppError::MissingValue(name));
            }
            tokens.push(value);
            index += 2;
        } else if arg.starts_with('-') {
            tokens.push(arg);
            index += 1;
        } else if positional.is_none() {
            positional = Some(PathBuf::from(arg));
            index += 1;
        } else {
            tokens.push(arg);
            index += 1;
        }
    }
    let positional = positional.ok_or(AppError::MissingValue(usage))?;
    Ok((positional, tokens))
}

/// Resolves the articles root together with the config file that applies.
///
/// An explicit `--config` always wins. Otherwise `moonpub.toml` is looked up in
/// the articles root, then upwards from the path-like arguments, because users
/// run `moonpub render Articles/drafts/x.md` from outside the articles root
/// and the old silent fallback to default config produced the wrong author
/// and theme.
///
/// Every non-flag token is a candidate, not just the first one: once flags were
/// allowed before the path (#168/#171), that first token is often a flag value
/// (`render --author Alice a.md`) or a subcommand name (`intake photos --draft
/// a.jpg`). Searching upward from either silently missed the real config or,
/// worse, adopted an unrelated project's `moonpub.toml`. Candidates that
/// resolve to an existing path are tried first.
fn resolve_config(
    mut articles_dir: PathBuf,
    mut config: Option<PathBuf>,
    rest: &[String],
) -> Result<(PathBuf, Option<PathBuf>), AppError> {
    if let Some(cfg_path) = &config {
        let cfg = Config::load(cfg_path)?;
        if let Some(root) = cfg.articles_root {
            articles_dir = root;
        }
        return Ok((articles_dir, config));
    }

    let auto = articles_dir.join(DEFAULT_CONFIG);
    if auto.exists() {
        let cfg = Config::load(&auto)?;
        config = Some(auto);
        if let Some(root) = cfg.articles_root {
            articles_dir = root;
        }
        return Ok((articles_dir, config));
    }

    for anchor in config_anchor_candidates(rest, &articles_dir) {
        let mut cur = anchor.parent().map(|p| p.to_path_buf());
        while let Some(dir) = cur {
            let candidate = dir.join(DEFAULT_CONFIG);
            if candidate.exists() {
                let cfg = Config::load(&candidate)?;
                config = Some(candidate);
                if let Some(root) = cfg.articles_root {
                    articles_dir = root;
                } else {
                    articles_dir = dir;
                }
                return Ok((articles_dir, config));
            }
            cur = dir.parent().map(|p| p.to_path_buf());
        }
    }
    Ok((articles_dir, config))
}

/// Builds the ordered list of paths whose ancestors may hold `moonpub.toml`.
///
/// A token is not necessarily a path: it can be a value for `--author` /
/// `--style`, a subcommand name (`intake photos`), or free text (`new 我的 文章`).
/// Rather than maintaining a global list of every value-taking flag, prefer
/// tokens that actually resolve to a file and keep the original argv order
/// otherwise. `sort_by_key` is stable, so this never reshuffles equally
/// plausible candidates.
fn config_anchor_candidates(rest: &[String], articles_dir: &Path) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = rest
        .iter()
        .skip(1)
        .filter(|token| !token.starts_with('-'))
        .map(|token| {
            let path = PathBuf::from(token);
            if path.is_absolute() {
                path
            } else {
                articles_dir.join(path)
            }
        })
        .collect();
    paths.sort_by_key(|path| !path.exists());
    paths
}

/// `publish-all <article.md> ...` 的全部输入：统一发布台按台账决定每个平台跳过/计划/执行。
///
/// 各平台的输入包与视频都从命令行一次给全；缺哪个平台就跳过哪个平台，不会静默用错路径。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishAllArgs {
    pub article: PathBuf,
    pub platforms: Vec<Platform>,
    pub execute: bool,
    /// 只输出计划（动作 + 规则码 + 原因），即使同时带 `--execute` 也不产生副作用。
    pub explain: bool,
    /// 进度事件输出模式：`Some("ndjson")` 时把每步进度以 NDJSON 写到 stderr（默认不输出）。
    pub progress: Option<String>,
    pub headed: bool,
    pub temporary_profile: bool,
    /// `package-all --out <dir>` 的物料目录：读 `<dir>/manifest.json` 自动推导各平台包输入；显式 `--<platform>-package` 优先。
    pub material: Option<PathBuf>,
    pub xhs_package: Option<PathBuf>,
    /// 小红书长文车道：直接从文章导入并发布，不走离线包。
    pub xhs_longform: bool,
    pub channels_package: Option<PathBuf>,
    pub douyin_package: Option<PathBuf>,
    /// 抖音文章车道：直接把文章填进抖音创作中心「文章」编辑器，不走离线包。
    pub douyin_article: bool,
    /// 仅配合 `--execute` 生效：让 `publish-all` 也替抖音点发布；缺省仍停在发布前。
    pub douyin_confirm_publish: bool,
    pub kuaishou_package: Option<PathBuf>,
    /// 仅配合 `--execute` 生效：让 `publish-all` 也替快手点发布；缺省仍停在发布前。
    pub kuaishou_confirm_publish: bool,
    /// B 站图文离线包（`package-all` 输出）；走 `bili images` 车道。
    pub bili_package: Option<PathBuf>,
    pub bili_video: Option<PathBuf>,
    pub bili_images: Vec<PathBuf>,
    pub bili_text: Option<String>,
    pub bili_title: Option<String>,
    pub bili_desc: Option<String>,
    pub bili_tag: Option<String>,
    pub bili_tid: Option<String>,
    pub bili_cover: Option<PathBuf>,
    pub youtube_video: Option<PathBuf>,
    pub youtube_title: Option<String>,
    pub youtube_desc: Option<String>,
    pub youtube_privacy: Option<String>,
    /// X（推特）媒体文件（最多 4 图或 1 视频）。
    pub twitter_media: Vec<PathBuf>,
    pub twitter_text: Option<String>,
    pub twitter_text_file: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Options {
    pub articles: PathBuf,
    pub command: Command,
    pub json: bool,
    pub config: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
// `publish-all` 的输入参数本就很多，`PublishAll(PublishAllArgs)` 让枚举偏大；拆它会牵动
// 全部构造与匹配点，风险不抵收益，故在此容忍（不为一个字段把整条命令 Box 化）。
#[allow(clippy::large_enum_variant)]
pub enum Command {
    Init {
        path: PathBuf,
        yes: bool,
    },
    Doctor,
    Workspace,
    Status,
    Check {
        article: PathBuf,
    },
    /// Read-only draft audit: source provenance, unconfirmed AI rewrites and pre-publish bundle.
    DraftAudit {
        article: PathBuf,
    },
    Preflight {
        article: PathBuf,
        /// Fail the process (non-zero exit) when any preflight check fails.
        /// Without it the gate is advisory: the report always exits 0 so
        /// plugins can read `passed` without treating a failed check as a crash.
        strict: bool,
        /// Probe outbound links. Off by default because every other preflight
        /// check is a local pure function; this one needs the network.
        links: bool,
    },
    /// Sweep every article under `dir` through `preflight` and list drafts
    /// sitting in the WeChat draft box. Read-only: never renders or calls the API.
    Health {
        /// Directory to sweep. `None` means the configured articles root.
        dir: Option<PathBuf>,
        /// Non-zero exit when an article has a hard failure or a draft is waiting.
        strict: bool,
    },
    Render {
        article: PathBuf,
        author: Option<String>,
        thumb_media_id: Option<String>,
        humanize: bool,
    },
    Push {
        article: PathBuf,
        auto_render: bool,
        temporary_profile: bool,
    },
    Publish {
        article: PathBuf,
        target: String,
        auto_render: bool,
        temporary_profile: bool,
    },
    /// Post one or more local images as a WeChat image message (newspic).
    /// Draft + phone preview by default; mass publish needs explicit --publish.
    WechatImage {
        images: Vec<PathBuf>,
        title: String,
        text: String,
        to: Option<String>,
        publish: bool,
        /// 声明贴图内容含 AI 生成成分（`--ai`）：`--publish` 在换 token 前硬拒。
        ai_generated: bool,
        /// 离线预演（`--dry-run`）：只跑本地校验并输出回执，不换 token、不建草稿。
        dry_run: bool,
    },
    UpdateDraft {
        article: PathBuf,
        media_id: Option<String>,
    },
    Export {
        article: PathBuf,
        target: Option<String>,
    },
    Preview {
        article: PathBuf,
        open: bool,
    },
    MarkReady {
        article: PathBuf,
    },
    MarkPublished {
        article: PathBuf,
        /// 发布平台，默认公众号；其它平台只记统一台账、不搬 bundle。
        platform: Option<Platform>,
        /// 发布后的链接（可选）。
        url: Option<String>,
    },
    /// 跨平台发布矩阵：只读台账与工作区，回答「哪个平台发了、哪个没发」。
    PublishStatus {
        article: Option<PathBuf>,
        platforms: Vec<Platform>,
    },
    /// 全平台统一发布：已发布的跳过，未发布的按输入包/视频执行；默认只出计划。
    PublishAll(PublishAllArgs),
    /// 一份素材离线生成四平台合规包：只出包与 manifest，不登录、不上传、不发布。
    PackageAll(PackageAllArgs),
    Cover {
        article: PathBuf,
        style: Option<String>,
        screenshot: bool,
        square: bool,
    },
    CoverGallery {
        article: PathBuf,
        out: Option<PathBuf>,
        styles: Option<String>,
        cols: Option<u32>,
    },
    CoverSafeZone {
        article: PathBuf,
        out: Option<PathBuf>,
    },
    Humanize {
        article: PathBuf,
    },
    Cards {
        article: PathBuf,
        png: bool,
        style: Option<String>,
    },
    Fetch {
        url: String,
    },
    Login {
        temporary_profile: bool,
    },
    WechatHealth {
        headed: bool,
        temporary_profile: bool,
    },
    /// 视频号只读诊断：只读后台 URL 路径与平台壳菜单，不登录自动化、不发布。
    ChannelsHealth {
        headed: bool,
        temporary_profile: bool,
    },
    /// 视频号发表页只读探测：量出上传框/标题/描述/封面/按钮的 DOM 命中，不填不点不发。
    ChannelsPublishProbe {
        headed: bool,
        temporary_profile: bool,
    },
    /// 视频号：从合规包派生离线发布计划（门禁+安全闸+中立回执），不打开浏览器。
    ChannelsPublish {
        package: PathBuf,
    },
    /// 视频号：真机自动发布（--execute 才真填真点，默认 dry-run 只自检）。
    ChannelsPublishExecute {
        package: PathBuf,
        article: Option<PathBuf>,
        headed: bool,
        temporary_profile: bool,
    },
    Configure {
        steps: Vec<String>,
        headed: bool,
        temporary_profile: bool,
        evidence_dir: Option<PathBuf>,
        title: Option<String>,
    },
    StepTest {
        headed: bool,
        temporary_profile: bool,
    },
    TestZanshang {
        headed: bool,
        temporary_profile: bool,
    },
    TestChuangzuo {
        headed: bool,
        temporary_profile: bool,
    },
    TestYulan {
        headed: bool,
        temporary_profile: bool,
        title: Option<String>,
        to_wxname: Option<String>,
        /// 贴图（newspic）预览：走后台贴图编辑器的扫码预览，抓二维码 PNG。
        tupian: bool,
        /// 贴图合集覆盖；未给时用 `[wechat] newspic_collection` / 「隐于流光」。
        collection: Option<String>,
        /// 贴图预览二维码输出路径（相对当前目录）。
        output: Option<String>,
        /// 按草稿 appmsgid 精确打开后台编辑器（迭代期绕开同名草稿堆）。
        appmsgid: Option<String>,
    },
    /// Publish one newspic draft from the backend 贴图 tab (headed browser only).
    PublishTupian {
        title: Option<String>,
        temporary_profile: bool,
        /// 贴图合集覆盖；未给时用 `[wechat] newspic_collection` / 「隐于流光」。
        collection: Option<String>,
        /// Skip the preview-receipt and duplicate-publish guards.
        force: bool,
    },
    /// Read-only inspection of one newspic draft: settings, image count, preview state.
    InspectTupian {
        title: Option<String>,
        temporary_profile: bool,
    },
    ListDrafts,
    DeleteDraft {
        media_id: String,
    },
    Ship {
        article: PathBuf,
        style: Option<String>,
    },
    /// Build a photo-centred Markdown memoir from one folder of images.
    /// Local only: never touches WeChat (wire the draft step in separately).
    Memoir {
        dir: PathBuf,
        name: String,
        out: Option<PathBuf>,
    },
    New {
        title: String,
        template: Option<NewTemplate>,
    },
    Write {
        idea: String,
    },
    Quote {
        text: String,
        /// 显式标题；`None` 时由原文推导。
        title: Option<String>,
        source: Option<String>,
        photos: Option<PathBuf>,
        /// 一张封面图；文内题头图从它派生（只用于 `layout: quote`）。
        cover: Option<PathBuf>,
        /// 文内大字（书名）；`None` 表示这块不渲染，绝不由 title 顶替。
        heading: Option<String>,
        /// 文内副行（作者/译者）。
        subheading: Option<String>,
    },
    DraftFromInbox {
        input: PathBuf,
        preview: PreviewOptions,
        auto_push: bool,
    },
    Polish {
        article: PathBuf,
        suggest: bool,
    },
    Expand {
        article: PathBuf,
        suggest: bool,
    },
    ApplySuggestion {
        suggestion: PathBuf,
        confirm: bool,
    },
    ShipAi {
        article: PathBuf,
        style: Option<String>,
    },
    IntakeFeishu {
        source: FeishuIntakeSource,
        draft: bool,
        preview: PreviewOptions,
        auto_push: bool,
    },
    IntakePhotos {
        inputs: Vec<PathBuf>,
        analyze_images: bool,
        draft: bool,
        preview: PreviewOptions,
        auto_push: bool,
    },
    IntakeVideo {
        url: String,
        vault: Option<PathBuf>,
        draft: bool,
    },
    /// 把照片目录按拍摄时间分组生成 Markdown 文章：本地操作，图注只写 EXIF/文件时间事实。
    PhotoArticle {
        srcs: Vec<PathBuf>,
        out: PathBuf,
        group: String,
        night_cutoff: u32,
        gps_precision: u32,
        min_photos: usize,
        titles_file: Option<PathBuf>,
        photo_notes_file: Option<PathBuf>,
        note: Option<String>,
        title: Option<String>,
        name_time: bool,
        no_hour_headings: bool,
        compact_caption: bool,
        dry_run: bool,
    },
    /// 把照片文章归档打成小红书合规包：本地操作，不登录不发布。
    /// 输出格式与 xhs-publish 配套；日期事实/标签/格式守卫在打包期强制。
    /// `--cards <目录>` 把图源换成 `moonpub cards --png` 的卡片目录。
    XhsPackage {
        src: PathBuf,
        out: PathBuf,
        article: Option<String>,
        titles: Option<String>,
        title_base: Option<String>,
        copy_file: Option<String>,
        tags: Option<String>,
        fit: String,
        max_images: usize,
        bg: String,
        cards: Option<PathBuf>,
        /// 语境类禁词的豁免表（`|` 分隔）。只影响本包，命中会写进
        /// `compliance.json.allowed_terms`；隐私/联系方式类词会被打包器直接拒。
        allow_terms: Option<String>,
        /// 内容含 AI 生成成分：写进 `compliance.json.ai_generated` 与
        /// `checks.json.ai_declaration_required`；发布侧据此拒 `--execute`。
        ai_generated: bool,
        /// 文案含拉新诱导措辞时显式确认承担平台拦截风险：写进
        /// `compliance.json.pitfall_precheck.inducement_confirmed`，错误转警告保留。
        inducement_confirmed: bool,
    },
    /// 视频号离线合规包：只出待上传目录，不登录不上传不发布。
    ChannelsPackage {
        video: PathBuf,
        out: PathBuf,
        copy_file: Option<PathBuf>,
        allow_terms: Option<String>,
        /// 内容含 AI 生成成分：写进 `compliance.json.ai_declaration_required`；
        /// 发布侧 `channels-publish --execute` 据此硬拒。
        ai_generated: bool,
    },
    /// 视频号图文动态离线合规包：复用 cards --png 卡片，只出不上传不发布。
    ChannelsImagePost {
        images_dir: PathBuf,
        out: PathBuf,
        copy_file: Option<PathBuf>,
        title_file: Option<PathBuf>,
        allow_terms: Option<String>,
        /// 内容含 AI 生成成分：写进 `compliance.json.ai_declaration_required`；
        /// 发布侧 `channels-publish --execute` 据此硬拒。
        ai_generated: bool,
    },
    /// 快手合规包打包：纯本地，不登录不上传不发布，只出素材+文案+终审清单。
    KuaishouPackage {
        src: PathBuf,
        out: PathBuf,
        title: Option<String>,
        caption_file: Option<String>,
        tags: Option<String>,
        max_images: usize,
        ai_generated: bool,
    },
    /// 抖音图文合规包：从素材目录生成可人工上传的图文包（离线，不登录不上传不发布）。
    DouyinPackage {
        src: PathBuf,
        out: PathBuf,
        title: Option<String>,
        caption_file: Option<String>,
        tags: Option<String>,
        music: Option<String>,
        max_images: usize,
        ai_generated: bool,
    },
    /// 抖音图文合规包浏览器自动填表：只接受合规包，默认只规划，--execute 打开浏览器填表并停在发布前，--confirm-publish 才允许点发布。
    DouyinPublish {
        package: PathBuf,
        article: Option<PathBuf>,
        execute: bool,
        confirm_publish: bool,
        probe: bool,
        headed: bool,
    },
    /// 快手合规包浏览器自动填表：只接受合规包，默认只规划，--execute 打开浏览器上传并填描述停在发布前，--confirm-publish 才允许点发布。
    KuaishouPublish {
        package: PathBuf,
        article: Option<PathBuf>,
        execute: bool,
        confirm_publish: bool,
        probe: bool,
        headed: bool,
        music: Option<String>,
        hotspot: Option<String>,
        declare: Option<String>,
    },
    /// 小红书图文笔记自动化发布：只接受合规包，默认预检，--execute 才真发。
    /// --probe 为只读 DOM 诊断：不填、不点、不发。
    XhsPublish {
        package: PathBuf,
        article: Option<PathBuf>,
        note: Option<String>,
        all: bool,
        headed: bool,
        temporary_profile: bool,
        execute: bool,
        probe: bool,
    },
    /// 小红书账号诊断：只读自己账号的笔记列表指标，不点任何发布控件。
    XhsAnalyze {
        limit: usize,
        headed: bool,
        temporary_profile: bool,
    },
    /// 小红书搜索下拉词：只读、不登录，从种子词读搜索框的联想词。
    XhsKeywords {
        seed: String,
        depth: usize,
        headless: bool,
    },
    /// 小红书 RedSkill 上传：把本地 Agent Skill（目录或 zip）提交到创作中心；
    /// 默认预演，`--execute` 才打开浏览器上传并点击「发布Skill」。
    XhsSkillUpload {
        source: PathBuf,
        name: Option<String>,
        skill_id: Option<String>,
        intro: Option<String>,
        details: Option<String>,
        details_file: Option<PathBuf>,
        version: Option<String>,
        tags: Vec<String>,
        execute: bool,
        headed: bool,
        temporary_profile: bool,
    },
    /// 小红书写长文：把一篇 Markdown 文章导入创作中心的「写长文 → 从文件导入」
    /// 编辑器，进入发布设置页填标题/描述/话题并点「发布」；默认预演，`--execute` 才真发。
    XhsLongform {
        article: PathBuf,
        title: Option<String>,
        desc: Option<String>,
        tags: Option<String>,
        /// 声明文章含 AI 生成内容（`--ai`）；frontmatter `ai_generated: true` 同一门禁。
        ai_generated: bool,
        execute: bool,
        headed: bool,
        temporary_profile: bool,
    },
    /// 抖音文章（长图文）：把一篇 Markdown 文章填进创作中心的文章编辑器；
    /// 默认预演，`--execute` 只填表停在发布前，`--confirm-publish` 才点「发布」。
    DouyinArticle {
        article: PathBuf,
        title: Option<String>,
        summary: Option<String>,
        tags: Option<String>,
        cover: Option<PathBuf>,
        head_image: Option<PathBuf>,
        music: Option<String>,
        execute: bool,
        confirm_publish: bool,
        headed: bool,
    },
    WorkflowRegistry,
    EvidenceStatus {
        strict: bool,
    },
    ReleaseCheck {
        strict: bool,
    },
    WechatChecklist,
    LayoutRecipes,
    LayoutAudit {
        html: PathBuf,
    },
    Radar(RadarCommand),
    /// 拆解公开链接或本地素材：元数据、文稿、媒体与可选 AI 摘要 / 钩子 / 脚本 / 翻译 / OCR。
    Extract(ExtractCommand),
    /// 发布后反馈回收与复盘：录入各平台指标、复盘报告、发布前数据体检。
    Feedback(FeedbackCommand),
    /// B 站对接：只读能力直接跑，投稿默认预演，`--execute` 才真发。
    Bili(BiliCommand),
    /// 仓库 wiki：把 IDE 的 repowiki 导出导入 `docs/wiki/`，可提交、可重跑。
    Wiki(WikiCommand),
    /// YouTube：有 OAuth 凭据走官方 Data API，没有就落到浏览器自动化；一律默认预演。
    Youtube(YoutubeCommand),
    /// 归档衔接：把过程记录/知识资产按契约接进 Obsidian；只读预演，apply 需 --yes。
    Archive(ArchiveCommand),
    /// 存档分级：源/派生判定与四档归属；只读预演，apply 需 --yes。
    Retention(RetentionCommand),
    /// 全生命周期闭环：状态、复盘与优化建议；只读。
    Loop(LoopCommand),
    /// X（推特）浏览器自动化发帖：默认预演，--probe 只读诊断，--execute 才真发。
    TwitterPublish {
        media: Vec<PathBuf>,
        text: Option<String>,
        text_file: Option<PathBuf>,
        execute: bool,
        probe: bool,
        headed: bool,
        article: Option<PathBuf>,
    },
    Capabilities,
    /// 打印本机 MCP 客户端配置与给 AI 助手的接入提示词（只读、离线）。
    McpConfig {
        client: McpClient,
        bin: Option<PathBuf>,
    },
    Version,
    /// `moonpub help` lists commands; `moonpub help <command>` explains one;
    /// `moonpub help errors` lists the `error/v1` codes.
    Help {
        topic: Option<String>,
    },
}

impl Command {
    pub(crate) fn has_structured_json_output(&self) -> bool {
        matches!(
            self,
            Self::Capabilities
                | Self::McpConfig { .. }
                | Self::Help { .. }
                | Self::Doctor
                | Self::Workspace
                | Self::WorkflowRegistry
                | Self::EvidenceStatus { .. }
                | Self::ReleaseCheck { .. }
                | Self::WechatChecklist
                | Self::LayoutRecipes
                | Self::LayoutAudit { .. }
                | Self::WechatHealth { .. }
                | Self::ChannelsHealth { .. }
                | Self::ChannelsPublishProbe { .. }
                | Self::ChannelsPublish { .. }
                | Self::ChannelsPublishExecute { .. }
                | Self::Status
                | Self::Check { .. }
                | Self::DraftAudit { .. }
                | Self::Polish { suggest: true, .. }
                | Self::Expand { suggest: true, .. }
                | Self::ApplySuggestion { .. }
                | Self::Preflight { .. }
                | Self::Health { .. }
                | Self::Preview { .. }
                | Self::Push { .. }
                | Self::WechatImage { .. }
                | Self::DraftFromInbox { .. }
                | Self::IntakeFeishu { draft: true, .. }
                | Self::IntakePhotos { draft: true, .. }
                | Self::IntakeVideo { draft: true, .. }
                | Self::Cards { .. }
                | Self::CoverGallery { .. }
                | Self::CoverSafeZone { .. }
                | Self::XhsPublish { .. }
                | Self::XhsAnalyze { .. }
                | Self::XhsKeywords { .. }
                | Self::XhsSkillUpload { .. }
                | Self::XhsLongform { .. }
                | Self::DouyinArticle { .. }
                | Self::XhsPackage { .. }
                | Self::ChannelsPackage { .. }
                | Self::ChannelsImagePost { .. }
                | Self::KuaishouPackage { .. }
                | Self::DouyinPackage { .. }
                | Self::DouyinPublish { .. }
                | Self::KuaishouPublish { .. }
                | Self::PublishStatus { .. }
                | Self::Feedback(..)
                | Self::Archive(..)
                | Self::Retention(..)
                | Self::Loop(..)
                | Self::PublishAll(..)
                | Self::PackageAll(..)
                | Self::PhotoArticle { .. }
                | Self::TwitterPublish { .. }
                | Self::Extract(..)
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FeishuIntakeSource {
    File(PathBuf),
    MinuteToken(String),
    Latest,
    Query(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PreviewOptions {
    pub enabled: bool,
    pub open: bool,
}

/// Parsed `wechat-image` arguments. A struct instead of a five-tuple keeps the
/// clippy `type_complexity` gate happy and makes each field self-describing.
pub(crate) struct WechatImageArgs {
    pub(crate) images: Vec<PathBuf>,
    pub(crate) title: String,
    pub(crate) text: String,
    pub(crate) to: Option<String>,
    pub(crate) publish: bool,
    pub(crate) ai_generated: bool,
    pub(crate) dry_run: bool,
}

/// Parse `wechat-image <img>... --title <t> [--text <body>] [--to <wxid>] [--publish] [--ai] [--dry-run]`.
///
/// Images are all positionals before the first flag; a value flag without a
/// value is rejected instead of swallowing the next image. Flags may not be
/// repeated — a second --title is almost always a typo, and silently taking
/// the last one would post the wrong caption.
fn parse_wechat_image(rest: &[String]) -> Result<Command, AppError> {
    let args = parse_wechat_image_args(rest)?;
    Ok(Command::WechatImage {
        images: args.images,
        title: args.title,
        text: args.text,
        to: args.to,
        publish: args.publish,
        ai_generated: args.ai_generated,
        dry_run: args.dry_run,
    })
}

fn parse_wechat_image_args(rest: &[String]) -> Result<WechatImageArgs, AppError> {
    const USAGE: &str = "wechat-image <image>... --title <title> [--text <body>] [--to <wxid>] [--publish] [--ai] [--dry-run]";
    let mut images = Vec::new();
    let mut title: Option<String> = None;
    let mut text = String::new();
    let mut to: Option<String> = None;
    let mut publish = false;
    let mut ai_generated = false;
    let mut dry_run = false;
    let mut index = 1;
    while index < rest.len() {
        let arg = &rest[index];
        match arg.as_str() {
            "--title" | "--text" | "--to" => {
                let name: &'static str = match arg.as_str() {
                    "--title" => "--title",
                    "--text" => "--text",
                    _ => "--to",
                };
                let value = flag_value(&mut rest[index + 1..].iter(), name)?;
                index += 2;
                match name {
                    "--title" => {
                        if title.is_some() {
                            return Err(AppError::UnknownOption("--title (repeated)".to_owned()));
                        }
                        title = Some(value);
                    }
                    "--text" => {
                        if !text.is_empty() {
                            return Err(AppError::UnknownOption("--text (repeated)".to_owned()));
                        }
                        text = value;
                    }
                    _ => {
                        if to.is_some() {
                            return Err(AppError::UnknownOption("--to (repeated)".to_owned()));
                        }
                        to = Some(value);
                    }
                }
            }
            "--publish" => {
                publish = true;
                index += 1;
            }
            "--ai" => {
                ai_generated = true;
                index += 1;
            }
            "--dry-run" => {
                dry_run = true;
                index += 1;
            }
            v if v.starts_with('-') => return Err(AppError::UnknownOption(v.to_owned())),
            v => {
                images.push(PathBuf::from(v));
                index += 1;
            }
        }
    }
    let title = title.ok_or(AppError::MissingValue("--title"))?;
    if images.is_empty() {
        return Err(AppError::MissingValue(USAGE));
    }
    Ok(WechatImageArgs {
        images,
        title,
        text,
        to,
        publish,
        ai_generated,
        dry_run,
    })
}

impl Options {
    pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Self, AppError> {
        let mut articles_dir = std::env::current_dir().map_err(|source| AppError::Io {
            path: PathBuf::from("."),
            source,
        })?;
        let mut rest = Vec::new();
        let mut json = false;
        let mut config: Option<PathBuf> = None;
        let mut args = args.into_iter();

        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--articles" => articles_dir = PathBuf::from(flag_value(&mut args, "--articles")?),
                "--config" => config = Some(PathBuf::from(flag_value(&mut args, "--config")?)),
                "--json" => json = true,
                "-h" | "--help" => {
                    return Ok(Self {
                        articles: articles_dir,
                        command: Command::Help { topic: None },
                        json,
                        config,
                    });
                }
                "-V" | "--version" => {
                    return Ok(Self {
                        articles: articles_dir,
                        command: Command::Version,
                        json,
                        config,
                    });
                }
                value if value.starts_with('-') => {
                    return Err(AppError::UnknownOption(value.to_owned()));
                }
                value => {
                    rest.push(value.to_owned());
                    rest.extend(args);
                    break;
                }
            }
        }

        let (articles_dir, config) = resolve_config(articles_dir, config, &rest)?;

        let Some(command_name) = rest.first().cloned() else {
            return Err(AppError::MissingCommand);
        };

        // subcommand --help → help for that command, not the whole list.
        // `--help`/`-h` may appear after other flags (`init --yes --help`), so
        // scan every trailing arg instead of only the one at index 1; otherwise
        // `init --yes --help` fell through to the subcommand parser and errored
        // with "unknown option: --help".
        if rest.iter().skip(1).any(|s| s == "--help" || s == "-h") {
            return Ok(Self {
                articles: articles_dir,
                command: Command::Help {
                    topic: rest.first().cloned(),
                },
                json,
                config,
            });
        }

        if supports_subcommand_json(&command_name) {
            let mut filtered = Vec::with_capacity(rest.len());
            filtered.push(command_name.clone());
            for arg in &rest[1..] {
                if arg == "--json" {
                    json = true;
                } else {
                    filtered.push(arg.clone());
                }
            }
            rest = filtered;
        }

        let command = parse_command(&command_name, &rest, &articles_dir)?;

        Ok(Self {
            articles: articles_dir,
            command,
            json,
            config,
        })
    }
}

/// flag 命中时的回调。三处 `Box<dyn FnMut ...>` 长得很像，但语义不同，分开命名
/// 比让读者在字段类型里逐次数括号清楚（也让 `Tokens::free` 字段不至于撞上 clippy 的
/// `type_complexity`，那种告警的正确解法是起名，不是 `#[allow]`）。
type SwitchHook<'a> = Box<dyn FnMut() -> Result<(), AppError> + 'a>;
type ValueHook<'a> = Box<dyn FnMut(String) -> Result<(), AppError> + 'a>;
type FreeHook<'a> = Box<dyn FnMut(&str) -> Result<(), AppError> + 'a>;

/// CLI 统一的未知 token 契约：带 `-` 的是未知选项，裸词是未知子命令。
///
/// 这条判断原本写在 49 个命令分支的 `match` 尾巴上（25 份 `UnknownOption` 加 24 份
/// `UnknownCommand`）。新增命令最容易漏的就是「裸词也得报错」，即 AGENTS.md 里那条
/// 「任何命令都不得静默丢掉用户给的 token」——抄二十多遍迟早有一份漏掉。
fn unknown_token(token: &str) -> AppError {
    if looks_like_switch(token) {
        AppError::UnknownOption(token.to_owned())
    } else {
        AppError::UnknownCommand(token.to_owned())
    }
}

/// 一个命令分支的 flag 声明式扫描器。
///
/// `parse_command` 里每个带 flag 的命令原本都要手写同一套骨架：
///
/// ```text
/// let mut extra = tokens.into_iter();
/// while let Some(flag) = extra.next() {
///     match flag.as_str() {
///         "--style" => style = Some(flag_value(&mut extra, "--style")?),
///         "--square" => square = true,
///         v if v.starts_with('-') => return Err(AppError::UnknownOption(v.to_owned())),
///         v => return Err(AppError::UnknownCommand(v.to_owned())),
///     }
/// }
/// ```
///
/// 二十多份抄下来，真正因命令而异的只有中间那几行。这里把「按原顺序推进 token、
/// 带值 flag 取配对值、未知 token 按契约报错」收进 [`Tokens::run`]，分支只声明形状：
///
/// ```text
/// Tokens::from_tokens(&tokens)
///     .text("--style", &mut style)
///     .flag("--square", &mut square)
///     .run()?;
/// ```
///
/// 语义与原来逐 token `match` 完全一致：token 仍按原顺序消费，所以「未知 flag 优先于
/// 多余位置参数」这类现有错误优先级不变；带值 flag 缺值仍由 [`flag_value`] 报
/// `MissingValue(label)`，`label` 保留各命令原有的描述性写法（如
/// `test-yulan --title <title>`）。
struct Tokens<'a> {
    /// 待消费的 token，保持原顺序。
    rest: Vec<&'a str>,
    /// 下一个要读的 token 下标。
    pos: usize,
    rules: Vec<Rule<'a>>,
    /// 只许出现一次的 flag；第二次在**取值之前**报 `--x (repeated)`。
    once: Vec<&'static str>,
    /// 已经命中的 flag 名。
    seen: Vec<&'static str>,
    /// 裸词的处理。不声明就走统一的 `UnknownCommand`；`configure` 靠它接住步骤名。
    free: Option<FreeHook<'a>>,
}

/// 已声明的单条 flag 形状。
enum Rule<'a> {
    /// 布尔开关：出现就调用 `fire`（重复出现再调一次，等价于原来的 `x = true`）。
    Switch {
        name: &'static str,
        fire: SwitchHook<'a>,
    },
    /// 带值 flag：`label` 是取不到值时的报错文案。
    Value {
        name: &'static str,
        label: &'static str,
        set: ValueHook<'a>,
    },
}

impl Rule<'_> {
    fn name(&self) -> &'static str {
        match self {
            Rule::Switch { name, .. } | Rule::Value { name, .. } => name,
        }
    }
}

impl<'a> Tokens<'a> {
    fn from_rest(rest: Vec<&'a str>) -> Self {
        Tokens {
            rest,
            pos: 0,
            rules: Vec::new(),
            once: Vec::new(),
            seen: Vec::new(),
            free: None,
        }
    }

    /// 从一段原始 argv 起建：适用于没有位置路径的命令（`configure` / `photo-article`）。
    fn args(args: &'a [String]) -> Self {
        Self::from_rest(args.iter().map(String::as_str).collect())
    }

    /// 从 `path_and_flags*` 已挑出的 token 序列起建（路径已被剔走，不会再撞上裸词判定）。
    fn from_tokens(tokens: &'a [&'a String]) -> Self {
        Self::from_rest(tokens.iter().copied().map(String::as_str).collect())
    }

    /// 声明一个只置位的布尔开关。
    fn flag(self, name: &'static str, slot: &'a mut bool) -> Self {
        self.on(name, move || {
            *slot = true;
            Ok(())
        })
    }

    /// 声明一个开关，但置位动作本身可能报错（命令内互斥检查走这里）。
    fn on(mut self, name: &'static str, fire: impl FnMut() -> Result<(), AppError> + 'a) -> Self {
        self.rules.push(Rule::Switch {
            name,
            fire: Box::new(fire),
        });
        self
    }

    /// 声明一个带值 flag，值直接写进 `Option<String>` 槽。
    fn text(self, name: &'static str, slot: &'a mut Option<String>) -> Self {
        self.val(name, name, move |value| {
            *slot = Some(value);
            Ok(())
        })
    }

    /// 声明一个带值 flag，值写进 `Option<PathBuf>` 槽。
    fn path(self, name: &'static str, slot: &'a mut Option<PathBuf>) -> Self {
        self.val(name, name, move |value| {
            *slot = Some(PathBuf::from(value));
            Ok(())
        })
    }

    /// 声明一个带值 flag，值交给自定义处理（数字解析、范围都在这里）。
    fn val(
        mut self,
        name: &'static str,
        label: &'static str,
        set: impl FnMut(String) -> Result<(), AppError> + 'a,
    ) -> Self {
        self.rules.push(Rule::Value {
            name,
            label,
            set: Box::new(set),
        });
        self
    }

    /// 声明一个带值 flag，值覆盖一个已有默认值的 `String` 槽（`--group day` 这类）。
    fn string(self, name: &'static str, slot: &'a mut String) -> Self {
        self.val(name, name, move |value| {
            *slot = value;
            Ok(())
        })
    }

    /// 同 [`Tokens::path`]，但同名 flag 第二次出现时在取值前报 `--x (repeated)`。
    fn path_once(self, name: &'static str, slot: &'a mut Option<PathBuf>) -> Self {
        self.path(name, slot).with_once(name)
    }

    /// 同 [`Tokens::text`]，但只允许出现一次。
    fn text_once(self, name: &'static str, slot: &'a mut Option<String>) -> Self {
        self.text(name, slot).with_once(name)
    }

    fn with_once(mut self, name: &'static str) -> Self {
        self.once.push(name);
        self
    }

    /// 接住裸词；不声明则裸词按契约报 `UnknownCommand`。
    fn free(mut self, handle: impl FnMut(&str) -> Result<(), AppError> + 'a) -> Self {
        self.free = Some(Box::new(handle));
        self
    }

    /// 按原顺序扫完所有 token，任何一个都必须被已知形状接住。
    fn run(self) -> Result<(), AppError> {
        let Tokens {
            rest,
            mut pos,
            mut rules,
            once,
            mut seen,
            mut free,
        } = self;
        while pos < rest.len() {
            let token = rest[pos];
            pos += 1;
            let hit = rules.iter().position(|rule| rule.name() == token);
            let Some(index) = hit else {
                match free {
                    Some(ref mut handle) if !looks_like_switch(token) => handle(token)?,
                    _ => return Err(unknown_token(token)),
                }
                continue;
            };
            let name = rules[index].name();
            // 先查重再取值：`xhs-package --out a --out` 报的是 `(repeated)`，不是缺值。
            if once.contains(&name) && seen.contains(&name) {
                return Err(AppError::UnknownOption(format!("{name} (repeated)")));
            }
            match &mut rules[index] {
                Rule::Switch { fire, .. } => fire()?,
                Rule::Value { label, set, .. } => {
                    // `flag_value` 是唯一的取值守门人：缺值或下一个 token 是开关都报
                    // `MissingValue(label)`，不会把 `--style --headed` 当成值吞掉。
                    let raw = flag_value(&mut rest[pos..].iter(), label)?;
                    pos += 1;
                    set(raw)?;
                }
            }
            seen.push(name);
        }
        Ok(())
    }
}

/// `intake`：三个素材来源共用「第一个位置参数是来源名」的形状。
fn parse_intake(rest: &[String]) -> Result<Command, AppError> {
    let source = rest
        .get(1)
        .ok_or(AppError::MissingValue("intake <source> <file>"))?;
    match source.as_str() {
        "feishu" => parse_intake_feishu(&rest[2..]),
        "photos" => parse_intake_photos(&rest[2..]),
        "video" => parse_intake_video(&rest[2..]),
        other => Err(AppError::UnknownCommand(format!("intake {other}"))),
    }
}

/// Parses the subcommand name and its trailing flags.
///
/// `--json` has already been stripped by the caller for subcommands that
/// support structured output, so no arm has to handle it.
fn parse_command(
    command_name: &str,
    rest: &[String],
    articles_dir: &Path,
) -> Result<Command, AppError> {
    let command = match command_name {
        "init" => parse_init(rest, articles_dir)?,
        "new" => parse_new_command(rest)?,
        "write" => Command::Write {
            idea: join_free_text(rest, "write <idea>")?,
        },
        "quote" => {
            let args = quote_text_flags(
                rest,
                "quote <一句话> [--source <出处>] [--photos <文件夹>] [--cover <图片>] [--title <标题>] [--heading <书名>] [--subheading <作者>]",
            )?;
            Command::Quote {
                text: args.text,
                title: args.title,
                source: args.source,
                photos: args.photos,
                cover: args.cover,
                heading: args.heading,
                subheading: args.subheading,
            }
        }
        "draft-from-inbox" => parse_draft_from_inbox(rest)?,
        "polish" | "expand" => parse_polish_or_expand(command_name, rest)?,
        "apply-suggestion" => parse_apply_suggestion(rest)?,
        "workspace" => bare(rest, Command::Workspace)?,
        "doctor" => bare(rest, Command::Doctor)?,
        "workflow-registry" => bare(rest, Command::WorkflowRegistry)?,
        "evidence-status" => Command::EvidenceStatus {
            strict: flag_in(rest, &["--json", "--strict"], "--strict")?,
        },
        "release-check" => Command::ReleaseCheck {
            strict: flag_in(rest, &["--json", "--strict"], "--strict")?,
        },
        "wechat-checklist" => bare(rest, Command::WechatChecklist)?,
        "layout-recipes" => bare(rest, Command::LayoutRecipes)?,
        "layout-audit" => Command::LayoutAudit {
            html: one_path(rest, "layout-audit <html>")?,
        },
        "status" => bare(rest, Command::Status)?,
        "check" => Command::Check {
            article: one_path(rest, "check <article.md>")?,
        },
        "draft-audit" => Command::DraftAudit {
            article: one_path(rest, "draft-audit <article.md>")?,
        },
        "preflight" => {
            let (article, flags) = path_and_flags(rest, "preflight <article.md>")?;
            let mut strict = false;
            let mut links = false;
            Tokens::from_tokens(&flags)
                .flag("--strict", &mut strict)
                .flag("--links", &mut links)
                .run()?;
            Command::Preflight {
                article,
                strict,
                links,
            }
        }
        // `health` 的目录是可选的（省略就走配置里的文章根），所以不能用
        // `path_and_flags`——它要求必须有一个位置参数。这里手写扫描，但
        // 仍然遵守同一条铁律：第二个位置参数报错，绝不静默覆盖第一个。
        "health" => {
            let mut dir = None;
            let mut strict = false;
            Tokens::args(&rest[1..])
                .flag("--strict", &mut strict)
                .free(|token| {
                    if dir.is_some() {
                        return Err(AppError::UnknownCommand(token.to_owned()));
                    }
                    dir = Some(PathBuf::from(token));
                    Ok(())
                })
                .run()?;
            Command::Health { dir, strict }
        }
        "push" => {
            let (article, flags) = path_and_flags(rest, "push <article.md>")?;
            let mut auto_render = false;
            let mut temporary_profile = false;
            Tokens::from_tokens(&flags)
                .flag("--render", &mut auto_render)
                .flag("--temporary-profile", &mut temporary_profile)
                .run()?;
            Command::Push {
                article,
                auto_render,
                temporary_profile,
            }
        }
        "publish" => parse_publish(rest)?,
        "wechat-image" => parse_wechat_image(rest)?,
        "update-draft" => parse_update_draft(rest)?,
        "ship" => {
            let (article, tokens) =
                path_and_flags_with_values(rest, "ship <article.md>", &["--style"])?;
            let mut style = None;
            let mut with_ai = false;
            Tokens::from_tokens(&tokens)
                .text("--style", &mut style)
                .flag("--ai", &mut with_ai)
                .run()?;
            if with_ai {
                Command::ShipAi { article, style }
            } else {
                Command::Ship { article, style }
            }
        }
        "mark-ready" => Command::MarkReady {
            article: one_path(rest, "mark-ready <article.md>")?,
        },
        "cover" => parse_cover(rest)?,
        "cover-gallery" => parse_cover_gallery(rest)?,
        "cover-safe-zone" => parse_cover_safe_zone(rest)?,
        "humanize" => Command::Humanize {
            article: one_path(rest, "humanize <article.md>")?,
        },
        "cards" => parse_cards(rest)?,
        "login" => Command::Login {
            temporary_profile: flag_in(rest, &["--temporary-profile"], "--temporary-profile")?,
        },
        "wechat-health" => {
            let (headed, temporary_profile) = browser_flags(&rest[1..])?;
            Command::WechatHealth {
                headed,
                temporary_profile,
            }
        }
        "channels-doctor" => {
            let (headed, temporary_profile) = browser_flags(&rest[1..])?;
            Command::ChannelsHealth {
                headed,
                temporary_profile,
            }
        }
        "channels-publish" => parse_channels_publish(rest)?,
        "configure" => parse_configure(rest)?,
        "step-test" => {
            let (headed, temporary_profile) = browser_flags(&rest[1..])?;
            Command::StepTest {
                headed,
                temporary_profile,
            }
        }
        "test-zanshang" => {
            let (headed, temporary_profile) = browser_flags(&rest[1..])?;
            Command::TestZanshang {
                headed,
                temporary_profile,
            }
        }
        "test-chuangzuo" => {
            let (headed, temporary_profile) = browser_flags(&rest[1..])?;
            Command::TestChuangzuo {
                headed,
                temporary_profile,
            }
        }
        "test-yulan" => parse_test_yulan(rest)?,
        "publish-tupian" => parse_publish_tupian(rest)?,
        "inspect-tupian" => parse_inspect_tupian(rest)?,
        "list-drafts" => bare(rest, Command::ListDrafts)?,
        "delete-draft" => parse_delete_draft(rest)?,
        "fetch" => {
            let url = positional(rest, 1, "fetch <url>")?;
            reject_extra_args(rest, 2)?;
            Command::Fetch { url }
        }
        "mark-published" => parse_mark_published(rest)?,
        "export" => {
            let (article, tokens) =
                path_and_flags_with_values(rest, "export <article.md>", &["--target"])?;
            let mut target = None;
            Tokens::from_tokens(&tokens)
                .text("--target", &mut target)
                .run()?;
            Command::Export { article, target }
        }
        "preview" => {
            let (article, flags) = path_and_flags(rest, "preview <article.md>")?;
            let mut open = true;
            Tokens::from_tokens(&flags)
                .on("--no-open", || {
                    open = false;
                    Ok(())
                })
                .run()?;
            Command::Preview { article, open }
        }
        "render" => parse_render(rest)?,
        "memoir" => parse_memoir(rest)?,

        "photo-article" => parse_photo_article(rest)?,
        "xhs-package" => parse_xhs_package(rest)?,
        "channels-package" => parse_channels_package(rest)?,
        "channels-image-post" => parse_channels_image_post(rest)?,
        "xhs-publish" => parse_xhs_publish(rest)?,
        "publish-status" => parse_publish_status(rest)?,
        "publish-all" => parse_publish_all(rest)?,
        "package-all" => parse_package_all(rest)?,
        "kuaishou-package" => parse_kuaishou_package(rest)?,
        "kuaishou-publish" => parse_kuaishou_publish(rest)?,
        "douyin-package" => parse_douyin_package(rest)?,
        "douyin-publish" => parse_douyin_publish(rest)?,
        "douyin-article" => parse_douyin_article(rest)?,
        "xhs-longform" => parse_xhs_longform(rest)?,
        "xhs-analyze" => parse_xhs_analyze(rest)?,
        "xhs-keywords" => parse_xhs_keywords(rest)?,
        "xhs-skill-upload" => parse_xhs_skill_upload(rest)?,
        "radar" => Command::Radar(parse_radar_command(&rest[1..])?),
        "extract" => Command::Extract(parse_extract_command(&rest[1..])?),
        "feedback" => Command::Feedback(parse_feedback_command(&rest[1..])?),
        "archive" => Command::Archive(parse_archive_command(&rest[1..])?),
        "retention" => Command::Retention(parse_retention_command(&rest[1..])?),
        "loop" => Command::Loop(parse_loop_command(&rest[1..])?),
        "wiki" => Command::Wiki(parse_wiki_command(&rest[1..])?),
        "bili" => Command::Bili(parse_bili_command(&rest[1..])?),
        "youtube" => Command::Youtube(parse_youtube_command(&rest[1..])?),
        "twitter-publish" => parse_twitter_publish(&rest[1..])?,
        "intake" => parse_intake(rest)?,
        "capabilities" => bare(rest, Command::Capabilities)?,
        "mcp-config" => parse_mcp_config(rest)?,
        "version" => bare(rest, Command::Version)?,
        "help" => {
            reject_extra_args(rest, 2)?;
            Command::Help {
                topic: rest.get(1).cloned(),
            }
        }
        value => return Err(AppError::UnknownCommand(value.to_owned())),
    };
    Ok(command)
}

/// `mcp-config`：打印 MCP 客户端配置与提示词。
///
/// 只读、离线，没有位置参数；`--client` 缺省为 `generic`，拼错的值直接报错而不是
/// 静默回落到 generic——照错配置接进客户端会得到「服务起不来」，比报错更难查。
fn parse_mcp_config(rest: &[String]) -> Result<Command, AppError> {
    let mut client = McpClient::Generic;
    let mut bin: Option<PathBuf> = None;
    Tokens::args(&rest[1..])
        .val("--client", "--client", |value| {
            client = McpClient::parse(&value)
                .ok_or_else(|| AppError::UnknownOption(format!("--client {value}")))?;
            Ok(())
        })
        .with_once("--client")
        .path_once("--bin", &mut bin)
        .run()?;
    Ok(Command::McpConfig { client, bin })
}

/// `cards`：拆分小红书卡片。`--style` 带值，所以先由
/// `path_and_flags_with_values` 把路径与 flag 分开，再交给 `Tokens` 扫。
fn parse_cards(rest: &[String]) -> Result<Command, AppError> {
    let (article, flags) = path_and_flags_with_values(
        rest,
        "cards <article.md> [--png] [--style <name>]",
        &["--style"],
    )?;
    let mut png = false;
    let mut style = None;
    Tokens::from_tokens(&flags)
        .flag("--png", &mut png)
        .text("--style", &mut style)
        .run()?;
    Ok(Command::Cards {
        article,
        png,
        style,
    })
}

/// `cover`：生成封面。先由 `path_and_flags_with_values` 挑出位置里的 `<article.md>`
/// 并声明哪些 flag 带值（这里只有 `--style`），剩下的 token 才交给 `Tokens` 扫。
/// 两步不能合并：`Tokens` 不知道哪个未知 token 该当成路径。
fn parse_cover(rest: &[String]) -> Result<Command, AppError> {
    let (article, tokens) = path_and_flags_with_values(rest, "cover <article.md>", &["--style"])?;
    let mut style = None;
    let mut screenshot = false;
    let mut square = false;
    Tokens::from_tokens(&tokens)
        .text("--style", &mut style)
        .flag("--screenshot", &mut screenshot)
        .flag("--square", &mut square)
        .run()?;
    Ok(Command::Cover {
        article,
        style,
        screenshot,
        square,
    })
}

/// `cover-gallery`：一次出多种风格的封面对照。
///
/// `--cols` 走 `.val` 而不是 `.text` 后统一转，是为了保住两种不同的报错形状：
/// 值不是数字报 `InvalidNumber { flag, value }`，缺值报 `MissingValue("--cols")`，
/// 两者由 GOLDEN 表里那两行分别钉着，拢成一个就会悄悄改掉其中一种。
fn parse_cover_gallery(rest: &[String]) -> Result<Command, AppError> {
    let (article, tokens) = path_and_flags_with_values(
        rest,
        "cover-gallery <article.md>",
        &["--out", "--styles", "--cols"],
    )?;
    let mut out = None;
    let mut styles = None;
    let mut cols = None;
    Tokens::from_tokens(&tokens)
        .path("--out", &mut out)
        .text("--styles", &mut styles)
        .val("--cols", "--cols", |value| {
            cols = Some(value.parse::<u32>().map_err(|_| AppError::InvalidNumber {
                flag: "--cols",
                value: value.clone(),
            })?);
            Ok(())
        })
        .run()?;
    Ok(Command::CoverGallery {
        article,
        out,
        styles,
        cols,
    })
}

/// `cover-safe-zone`：把三种裁切框叠到已有封面上。只吃一个 `--out`，
/// 剩下多出的位置参数仍由 `path_and_flags_with_values` 判 `UnknownCommand`。
fn parse_cover_safe_zone(rest: &[String]) -> Result<Command, AppError> {
    let (article, tokens) =
        path_and_flags_with_values(rest, "cover-safe-zone <article.md>", &["--out"])?;
    let mut out = None;
    Tokens::from_tokens(&tokens).path("--out", &mut out).run()?;
    Ok(Command::CoverSafeZone { article, out })
}

/// `photo-article`：把若干相册目录合成一篇贴图文章。
///
/// 数字参数（`--night-cutoff` 等）先按字符串收下、扫完再转，是为了保留
/// 「缺值报 `MissingValue(--flag)`、值不是数字报 `MissingValue(<中文说明>)`」这两种
/// 已经用在文档里的报错形状；在 `val` 闭包里直接转换会把前者挤掉。
fn parse_photo_article(rest: &[String]) -> Result<Command, AppError> {
    let mut srcs: Vec<PathBuf> = Vec::new();
    let mut out = None;
    let mut group = "day".to_owned();
    let mut night_cutoff = "6".to_owned();
    let mut gps_precision = "4".to_owned();
    let mut min_photos = "1".to_owned();
    let mut titles_file = None;
    let mut photo_notes_file = None;
    let mut note = None;
    let mut title = None;
    let mut name_time = false;
    let mut no_hour_headings = false;
    let mut compact_caption = false;
    let mut dry_run = false;
    // `--src` 可重复（多个相册合成一篇），其余带值 flag 都是覆盖式，
    // 所以这里没有 once 声明；photo-article 也没有位置路径，直接扫原始 argv。
    Tokens::args(&rest[1..])
        .val("--src", "--src", |value| {
            srcs.push(PathBuf::from(value));
            Ok(())
        })
        .path("--out", &mut out)
        .string("--group", &mut group)
        .string("--night-cutoff", &mut night_cutoff)
        .string("--gps-precision", &mut gps_precision)
        .string("--min-photos", &mut min_photos)
        .path("--titles-file", &mut titles_file)
        .path("--photo-notes-file", &mut photo_notes_file)
        .text("--note", &mut note)
        .text("--title", &mut title)
        .flag("--name-time", &mut name_time)
        .flag("--no-hour-headings", &mut no_hour_headings)
        .flag("--compact-caption", &mut compact_caption)
        .flag("--dry-run", &mut dry_run)
        .run()?;
    if srcs.is_empty() {
        return Err(AppError::MissingValue("photo-article 至少需要 --src <dir>"));
    }
    let out = out.ok_or(AppError::MissingValue("photo-article 需要 --out <dir>"))?;
    let parse_num = |raw: &str, name: &'static str| -> Result<u32, AppError> {
        raw.parse::<u32>().map_err(|_| AppError::MissingValue(name))
    };
    Ok(Command::PhotoArticle {
        srcs,
        out,
        group,
        night_cutoff: parse_num(&night_cutoff, "--night-cutoff 必须是整数")?,
        gps_precision: parse_num(&gps_precision, "--gps-precision 必须是整数")?,
        min_photos: parse_num(&min_photos, "--min-photos 必须是整数")? as usize,
        titles_file,
        photo_notes_file,
        note,
        title,
        name_time,
        no_hour_headings,
        compact_caption,
        dry_run,
    })
}

/// `draft-from-inbox`：把收件箱里的 Markdown 转成草稿。
///
/// 两条互斥校验是 parse 层的活：`--no-open` 只在真有 `--preview` 时才有意义，
/// `--push` 与 `--preview` 是两条不同的出口。报错文案各不合并，各由 GOLDEN 表里
/// `draft-from-inbox a.md --no-open` 与 `... --preview --push` 两行钉着。
fn parse_draft_from_inbox(rest: &[String]) -> Result<Command, AppError> {
    let (article, flags) = path_and_flags(rest, "draft-from-inbox <inbox.md>")?;
    let mut enabled = false;
    let mut no_open = false;
    let mut auto_push = false;
    Tokens::from_tokens(&flags)
        .flag("--preview", &mut enabled)
        .flag("--no-open", &mut no_open)
        .flag("--push", &mut auto_push)
        .run()?;
    if no_open && !enabled {
        return Err(AppError::MissingValue(
            "draft-from-inbox --no-open requires --preview",
        ));
    }
    if auto_push && enabled {
        return Err(AppError::MissingValue(
            "draft-from-inbox --push conflicts with --preview",
        ));
    }
    let preview = PreviewOptions {
        enabled,
        open: enabled && !no_open,
    };
    Ok(Command::DraftFromInbox {
        input: article,
        preview,
        auto_push,
    })
}

/// `update-draft`：更新已有草稿。`--media-id` 是可选值（不给就是 `None`，
/// 怎么解释在执行侧），多余的 flag 由 `Tokens` 报 `UnknownOption`。
fn parse_update_draft(rest: &[String]) -> Result<Command, AppError> {
    let (article, tokens) =
        path_and_flags_with_values(rest, "update-draft <article.md>", &["--media-id"])?;
    let mut media_id = None;
    Tokens::from_tokens(&tokens)
        .text("--media-id", &mut media_id)
        .run()?;
    Ok(Command::UpdateDraft { article, media_id })
}

/// `delete-draft`：删草稿。只吃一个位置参数，多余的东西一律硬失败——
/// 这条命令没有 dry-run，一个静默失效的 `--dry-run` 比报错危险得多。
fn parse_delete_draft(rest: &[String]) -> Result<Command, AppError> {
    let media_id = positional(rest, 1, "delete-draft <media_id>")?;
    // Destructive command with no dry-run mode: a stray `--dry-run`
    // must fail loudly instead of deleting the draft.
    reject_extra_args(rest, 2)?;
    Ok(Command::DeleteDraft { media_id })
}

/// `configure`：微信后台一次性配置。步骤名走 `free`，但当场用
/// `is_valid_configure_step` 校验——非法步骤报 `UnknownCommand("configure <step>")`，
/// 不是 `UnknownOption`，由 GOLDEN 表 `configure bogus-step` 一行钉着。
fn parse_configure(rest: &[String]) -> Result<Command, AppError> {
    let mut headed = false;
    let mut temporary_profile = false;
    let mut evidence_dir = None;
    let mut title = None;
    let mut steps = Vec::new();
    Tokens::args(&rest[1..])
        .flag("--headed", &mut headed)
        .flag("--temporary-profile", &mut temporary_profile)
        .path("--evidence-dir", &mut evidence_dir)
        .text("--title", &mut title)
        .free(|step| {
            if !crate::publish::is_valid_configure_step(step) {
                return Err(AppError::UnknownCommand(format!("configure {step}")));
            }
            steps.push(step.to_owned());
            Ok(())
        })
        .run()?;
    Ok(Command::Configure {
        steps,
        headed,
        temporary_profile,
        evidence_dir,
        title,
    })
}

/// `test-yulan`：往指定微信号发一条后台预览。`--title` / `--to` 用 `val`
/// 而不是手写索引循环，保住 PR #171 的「下一个 token 像 flag 就拒绝」守卫
/// （`--title --headed` 必须报缺值，不能把 `--headed` 吃成标题）。
fn parse_test_yulan(rest: &[String]) -> Result<Command, AppError> {
    let mut headed = false;
    let mut temporary_profile = false;
    let mut tupian = false;
    let mut title = None;
    let mut to_wxname = None;
    let mut collection = None;
    let mut output = None;
    let mut appmsgid = None;
    // `flag_value` owns the "next token looks like a flag" guard that
    // PR #171 added; a hand-rolled index loop bypassed it and silently
    // turned `--title --headed` into a title of "--headed".
    Tokens::args(&rest[1..])
        .flag("--headed", &mut headed)
        .flag("--temporary-profile", &mut temporary_profile)
        .flag("--tupian", &mut tupian)
        .val("--title", "test-yulan --title <title>", |value| {
            title = Some(value);
            Ok(())
        })
        .val("--to", "test-yulan --to <wxid>", |value| {
            to_wxname = Some(value);
            Ok(())
        })
        .val("--appmsgid", "test-yulan --appmsgid <id>", |value| {
            appmsgid = Some(value);
            Ok(())
        })
        .val("--collection", "test-yulan --collection <name>", |value| {
            collection = Some(value);
            Ok(())
        })
        .val("--output", "test-yulan --output <path>", |value| {
            output = Some(value);
            Ok(())
        })
        .run()?;
    Ok(Command::TestYulan {
        headed,
        temporary_profile,
        title,
        to_wxname,
        tupian,
        collection,
        output,
        appmsgid,
    })
}

/// `publish-tupian`：发表后台「贴图」tab 里的一条 newspic 草稿。
/// 必须给 `--title`，避免落到第一条草稿造成误发；mode 固定 headed。
fn parse_publish_tupian(rest: &[String]) -> Result<Command, AppError> {
    let mut temporary_profile = false;
    let mut title = None;
    let mut collection = None;
    let mut force = false;
    Tokens::args(&rest[1..])
        .flag("--temporary-profile", &mut temporary_profile)
        .flag("--force", &mut force)
        .val("--title", "publish-tupian --title <title>", |value| {
            title = Some(value);
            Ok(())
        })
        .val(
            "--collection",
            "publish-tupian --collection <name>",
            |value| {
                collection = Some(value);
                Ok(())
            },
        )
        .run()?;
    Ok(Command::PublishTupian {
        title,
        temporary_profile,
        collection,
        force,
    })
}

/// `inspect-tupian`：只读打开贴图编辑器，汇报当前设置/图片数/预览快照，不保存不发。
fn parse_inspect_tupian(rest: &[String]) -> Result<Command, AppError> {
    let mut temporary_profile = false;
    let mut title = None;
    Tokens::args(&rest[1..])
        .flag("--temporary-profile", &mut temporary_profile)
        .val("--title", "inspect-tupian --title <title>", |value| {
            title = Some(value);
            Ok(())
        })
        .run()?;
    Ok(Command::InspectTupian {
        title,
        temporary_profile,
    })
}

/// `init`：非交互生成当前目录配置。最多接受一个定位路径，第二个位置参数
/// 报 `UnknownCommand(<第二个路径>)`，由 GOLDEN 表 `init a.toml b.toml` 一行钉着。
fn parse_init(rest: &[String], articles_dir: &Path) -> Result<Command, AppError> {
    let mut yes = false;
    let mut path_arg: Option<String> = None;
    Tokens::args(&rest[1..])
        .flag("--yes", &mut yes)
        .free(|token| {
            if path_arg.is_some() {
                // `init` takes at most one positional path; a second
                // one used to silently overwrite the first while the
                // command still reported success, so `init a.toml b.toml`
                // wrote `b.toml` and dropped `a.toml`.
                return Err(AppError::UnknownCommand(token.to_owned()));
            }
            path_arg = Some(token.to_owned());
            Ok(())
        })
        .run()?;
    let path = path_arg
        .map(PathBuf::from)
        .unwrap_or_else(|| articles_dir.join(DEFAULT_CONFIG));
    Ok(Command::Init { path, yes })
}

/// `render`：渲染文章 HTML。`--author` / `--thumb` 带值，`--humanize` 开关；
/// 其余参数交给 `path_and_flags_with_values` 报错。
fn parse_memoir(rest: &[String]) -> Result<Command, AppError> {
    let (dir, tokens) = path_and_flags_with_values(
        rest,
        "memoir <dir> --name <合集名> [--out <目录>]",
        &["--name", "--out"],
    )?;
    let mut name = None;
    let mut out = None;
    Tokens::from_tokens(&tokens)
        .text("--name", &mut name)
        .path("--out", &mut out)
        .run()?;
    let name = name.ok_or(AppError::MissingValue("memoir --name <合集名>"))?;
    Ok(Command::Memoir { dir, name, out })
}

fn parse_render(rest: &[String]) -> Result<Command, AppError> {
    let (article, tokens) =
        path_and_flags_with_values(rest, "render <article.md>", &["--author", "--thumb"])?;
    let mut author = None;
    let mut thumb_media_id = None;
    let mut humanize = false;
    Tokens::from_tokens(&tokens)
        .text("--author", &mut author)
        .text("--thumb", &mut thumb_media_id)
        .flag("--humanize", &mut humanize)
        .run()?;
    Ok(Command::Render {
        article,
        author,
        thumb_media_id,
        humanize,
    })
}

/// `publish`：按 `--target` 发布文章；`--render` / `--temporary-profile` 开关，
/// 缺 `--target` 时报错。其余参数交给 `path_and_flags_with_values` 报错。
fn parse_publish(rest: &[String]) -> Result<Command, AppError> {
    let (article, tokens) =
        path_and_flags_with_values(rest, "publish <article.md>", &["--target"])?;
    let mut target = None;
    let mut auto_render = false;
    let mut temporary_profile = false;
    Tokens::from_tokens(&tokens)
        .text("--target", &mut target)
        .flag("--render", &mut auto_render)
        .flag("--temporary-profile", &mut temporary_profile)
        .run()?;
    Ok(Command::Publish {
        article,
        target: target.ok_or(AppError::MissingValue("--target"))?,
        auto_render,
        temporary_profile,
    })
}

/// `xhs-analyze`：抓自己的小红书笔记做数据分析（不往账号写任何东西）。
///
/// `--limit` 的两个校验分开写：「不是正整数」与「是 0」的报错文案不同，各由
/// GOLDEN 表里 `xhs-analyze --limit x` / `--limit 0` 两行钉着，合成一条会把其中一种文案泛化掉。
fn parse_xhs_analyze(rest: &[String]) -> Result<Command, AppError> {
    let mut limit = crate::xhs_analyze::DEFAULT_LIMIT;
    let mut headed = false;
    let mut temporary_profile = false;
    Tokens::args(&rest[1..])
        .val("--limit", "--limit", |value| {
            limit = value
                .parse::<usize>()
                .map_err(|_| AppError::MissingValue("--limit 必须是正整数（默认 50）"))?;
            if limit == 0 {
                return Err(AppError::MissingValue("--limit 至少为 1"));
            }
            Ok(())
        })
        .flag("--headed", &mut headed)
        .flag("--temporary-profile", &mut temporary_profile)
        .run()?;
    Ok(Command::XhsAnalyze {
        limit,
        headed,
        temporary_profile,
    })
}

/// `xhs-keywords`：由种子词展开关键词矩阵。
///
/// 位置参数只有一个（种子词），所以取 `rest[2..]` 扫 flag；`depth` 的上限
/// 取 `crate::xhs_keywords::MAX_DEPTH` 而不是字面量 2，改了常量时这里不会说谎。
fn parse_xhs_keywords(rest: &[String]) -> Result<Command, AppError> {
    let seed = positional(rest, 1, "xhs-keywords <种子词> [--depth 1|2] [--headless]")?;
    let mut depth = crate::xhs_keywords::DEFAULT_DEPTH;
    let mut headless = false;
    Tokens::args(&rest[2..])
        .val("--depth", "--depth", |value| {
            depth = value
                .parse::<usize>()
                .map_err(|_| AppError::MissingValue("--depth 必须是 1 或 2（默认 1）"))?;
            if depth == 0 || depth > crate::xhs_keywords::MAX_DEPTH {
                return Err(AppError::MissingValue("--depth 只能是 1 或 2"));
            }
            Ok(())
        })
        .flag("--headless", &mut headless)
        .run()?;
    Ok(Command::XhsKeywords {
        seed,
        depth,
        headless,
    })
}

const XHS_SKILL_UPLOAD_USAGE: &str = "xhs-skill-upload <skill-dir-or-zip> [--name <name>] [--skill-id <id>] [--intro <text>] [--details <text>|--details-file <file>] [--version <ver>] [--tag <tag> ...] [--execute] [--headed] [--temporary-profile]";

/// `xhs-skill-upload`：把本地 Agent Skill（目录或 zip）提交到小红书 RedSkill。
///
/// `--tag` 是唯一可重复的带值 flag（页面 8 个场景标签多选）；`--details` 与
/// `--details-file` 互斥，校验在 `Tokens` 之后显式做，报 `UnknownOption` 与其它
/// 互斥 flag 同形。
fn parse_xhs_skill_upload(rest: &[String]) -> Result<Command, AppError> {
    let (source, tokens) = path_and_flags_with_values(
        rest,
        XHS_SKILL_UPLOAD_USAGE,
        &[
            "--name",
            "--skill-id",
            "--intro",
            "--details",
            "--details-file",
            "--version",
            "--tag",
        ],
    )?;
    let mut name = None;
    let mut skill_id = None;
    let mut intro = None;
    let mut details = None;
    let mut details_file = None;
    let mut version = None;
    let mut tags = Vec::new();
    let mut execute = false;
    let mut headed = false;
    let mut temporary_profile = false;
    Tokens::from_tokens(&tokens)
        .text_once("--name", &mut name)
        .text_once("--skill-id", &mut skill_id)
        .text_once("--intro", &mut intro)
        .text_once("--details", &mut details)
        .path_once("--details-file", &mut details_file)
        .text_once("--version", &mut version)
        .val("--tag", "--tag", |value| {
            tags.push(value);
            Ok(())
        })
        .flag("--execute", &mut execute)
        .flag("--headed", &mut headed)
        .flag("--temporary-profile", &mut temporary_profile)
        .run()?;
    if details.is_some() && details_file.is_some() {
        return Err(AppError::UnknownOption(
            "--details conflicts with --details-file".to_owned(),
        ));
    }
    Ok(Command::XhsSkillUpload {
        source,
        name,
        skill_id,
        intro,
        details,
        details_file,
        version,
        tags,
        execute,
        headed,
        temporary_profile,
    })
}

/// `xhs-longform`：把一篇 Markdown 文章导入小红书「写长文 → 从文件导入」并发布。
///
/// `--title` / `--desc` / `--tags` 分别覆盖 frontmatter 的 title / digest / tags；
/// 写操作默认预演，`--execute` 才过台账、打开浏览器并点「发布」。
fn parse_xhs_longform(rest: &[String]) -> Result<Command, AppError> {
    let (article, tokens) = path_and_flags_with_values(
        rest,
        crate::xhs_longform::XHS_LONGFORM_USAGE,
        &["--title", "--desc", "--tags"],
    )?;
    let mut title = None;
    let mut desc = None;
    let mut tags = None;
    let mut ai_generated = false;
    let mut execute = false;
    let mut headed = false;
    let mut temporary_profile = false;
    Tokens::from_tokens(&tokens)
        .text_once("--title", &mut title)
        .text_once("--desc", &mut desc)
        .text_once("--tags", &mut tags)
        .flag("--ai", &mut ai_generated)
        .flag("--execute", &mut execute)
        .flag("--headed", &mut headed)
        .flag("--temporary-profile", &mut temporary_profile)
        .run()?;
    Ok(Command::XhsLongform {
        article,
        title,
        desc,
        tags,
        ai_generated,
        execute,
        headed,
        temporary_profile,
    })
}

/// `douyin-article`：把一篇 Markdown 文章填进抖音创作中心的文章编辑器。
///
/// `--title` / `--summary` / `--tags` 覆盖 frontmatter 的 title / digest / tags；
/// `--music` 控制配乐（缺省 auto：内容相符 + 热门 + 适合阅读；none 关闭；也可给搜索关键词）；
/// 默认预演，`--execute` 打开浏览器填表并停在发布前，再加 `--confirm-publish` 才点「发布」。
fn parse_douyin_article(rest: &[String]) -> Result<Command, AppError> {
    let (article, tokens) = path_and_flags_with_values(
        rest,
        crate::douyin_article::DOUYIN_ARTICLE_USAGE,
        &[
            "--title",
            "--summary",
            "--tags",
            "--cover",
            "--head-image",
            "--music",
        ],
    )?;
    let mut title = None;
    let mut summary = None;
    let mut tags = None;
    let mut cover: Option<String> = None;
    let mut head_image: Option<String> = None;
    let mut music: Option<String> = None;
    let mut execute = false;
    let mut confirm_publish = false;
    let mut headed = false;
    Tokens::from_tokens(&tokens)
        .text_once("--title", &mut title)
        .text_once("--summary", &mut summary)
        .text_once("--tags", &mut tags)
        .text_once("--cover", &mut cover)
        .text_once("--head-image", &mut head_image)
        .text_once("--music", &mut music)
        .flag("--execute", &mut execute)
        .flag("--confirm-publish", &mut confirm_publish)
        .flag("--headed", &mut headed)
        .run()?;
    if confirm_publish && !execute {
        return Err(AppError::MissingValue(
            "--confirm-publish 需要同时给 --execute",
        ));
    }
    Ok(Command::DouyinArticle {
        article,
        title,
        summary,
        tags,
        cover: cover.map(PathBuf::from),
        head_image: head_image.map(PathBuf::from),
        music,
        execute,
        confirm_publish,
        headed,
    })
}

/// `xhs-package`：把归档目录打成小红书发布包。
fn parse_xhs_package(rest: &[String]) -> Result<Command, AppError> {
    let (src, tokens) = path_and_flags_with_values(
        rest,
        "xhs-package <archive-dir> --out <dir> [--article index.md] [--titles a|b] [--title-base 标题] [--copy-file note.txt] [--tags 夜拍|星空] [--fit keep|fill|pad] [--max-images N] [--bg #rrggbb] [--cards <slug>.cards] [--allow-terms 微信|公众号] [--ai] [--confirm-inducement-risk]",
        &[
            "--out",
            "--article",
            "--titles",
            "--title-base",
            "--copy-file",
            "--tags",
            "--fit",
            "--max-images",
            "--bg",
            "--cards",
            "--allow-terms",
        ],
    )?;
    let mut out = None;
    let mut article = None;
    let mut titles = None;
    let mut title_base = None;
    let mut copy_file = None;
    let mut tags = None;
    let mut fit = "keep".to_owned();
    let mut max_images = "18".to_owned();
    let mut bg = "#1e4d42".to_owned();
    let mut cards = None;
    let mut allow_terms = None;
    let mut ai_generated = false;
    let mut inducement_confirmed = false;
    // 三个「只许给一次」的 flag 在取值前查重，与原先先 `is_some()` 再
    // `flag_value` 的顺序一致：`--out o --out` 报的是 `(repeated)`，不是缺值。
    Tokens::from_tokens(&tokens)
        .path_once("--out", &mut out)
        .text("--article", &mut article)
        .text("--titles", &mut titles)
        .text("--title-base", &mut title_base)
        .text("--copy-file", &mut copy_file)
        .text("--tags", &mut tags)
        .string("--fit", &mut fit)
        .string("--max-images", &mut max_images)
        .string("--bg", &mut bg)
        .path_once("--cards", &mut cards)
        .text_once("--allow-terms", &mut allow_terms)
        .flag("--ai", &mut ai_generated)
        .flag("--confirm-inducement-risk", &mut inducement_confirmed)
        .run()?;
    let out = out.ok_or(AppError::MissingValue("xhs-package 需要 --out <dir>"))?;
    let max_images = max_images
        .parse::<usize>()
        .map_err(|_| AppError::MissingValue("--max-images 必须是 1..=18 的整数"))?;
    Ok(Command::XhsPackage {
        src,
        out,
        article,
        titles,
        title_base,
        copy_file,
        tags,
        fit,
        max_images,
        bg,
        cards,
        allow_terms,
        ai_generated,
        inducement_confirmed,
    })
}

/// `channels-publish`：第一步只支持 `--probe`（只读探测），自动填写/点击尚未实现，
/// 不接受 `--execute` 等参数，避免误以为能真发。
///
/// 上游原本是 arm 里的 27 行（一条 `for flag in &rest[1..]` 内联循环），收进 `Tokens` 时两处形状保留原样：
/// 一是它**没有位置路径**（不像 `channels-package` 要先挑出 `<video.mp4>`），所以直接
/// `Tokens::args(&rest[1..])`，命令名靠下标跳过；二是 `--probe` 不是循环里就地报错的必填
/// flag，而是扫完全部 token 后统一检查的门槛 —— 于是 `channels-publish --execute` 报
/// `UnknownOption`，`channels-publish --temporary-profile` 报 `MissingValue`，基准表里这两条
/// 钉的就是这个优先级。
fn parse_channels_publish(rest: &[String]) -> Result<Command, AppError> {
    let mut headed = false;
    let mut temporary_profile = false;
    let mut probe = false;
    let mut execute = false;
    let mut article: Option<PathBuf> = None;
    let mut positional: Option<PathBuf> = None;
    let mut extra_positional = false;
    Tokens::args(&rest[1..])
        .flag("--headed", &mut headed)
        .flag("--temporary-profile", &mut temporary_profile)
        .flag("--probe", &mut probe)
        .flag("--execute", &mut execute)
        .path_once("--article", &mut article)
        .free(|tok| {
            if positional.is_none() {
                positional = Some(PathBuf::from(tok));
            } else {
                extra_positional = true;
            }
            Ok(())
        })
        .run()?;
    if extra_positional {
        return Err(AppError::UnknownCommand(
            "channels-publish 只接受一个包目录".to_owned(),
        ));
    }
    // 三种模式互斥：`--probe` 只读探测；`<package-dir>` 派生离线计划（默认 dry-run）；
    // `<package-dir> --execute` 才真机填表点发表。
    if probe {
        if article.is_some() {
            return Err(AppError::UnknownCommand(
                "channels-publish --probe 不接受 --article".to_owned(),
            ));
        }
        if positional.is_some() || execute {
            return Err(AppError::UnknownCommand(
                "channels-publish --probe 不接受包目录或 --execute".to_owned(),
            ));
        }
        return Ok(Command::ChannelsPublishProbe {
            headed,
            temporary_profile,
        });
    }
    let Some(package) = positional else {
        if execute {
            return Err(AppError::MissingValue(
                "channels-publish --execute 需要 <package-dir>",
            ));
        }
        if headed || temporary_profile {
            return Err(AppError::MissingValue(
                "channels-publish 的 --headed/--temporary-profile 只用于 --probe 或 --execute",
            ));
        }
        return Err(AppError::MissingValue(
            "channels-publish 需要 --probe 或 <package-dir>（可加 --execute 真发）",
        ));
    };
    if execute {
        // 真发才接受浏览器 flag：--headed 供本人扫码，--temporary-profile 隔离 profile。
        return Ok(Command::ChannelsPublishExecute {
            package,
            article,
            headed,
            temporary_profile,
        });
    }
    if headed || temporary_profile {
        return Err(AppError::UnknownCommand(
            "channels-publish <package-dir> 的浏览器 flag 只用于 --execute".to_owned(),
        ));
    }
    if article.is_some() {
        return Err(AppError::UnknownCommand(
            "channels-publish <package-dir> 的 --article 只用于 --execute".to_owned(),
        ));
    }
    Ok(Command::ChannelsPublish { package })
}

/// `channels-package`：把视频号合规包的素材与文案收进一个离线目录。
fn parse_channels_package(rest: &[String]) -> Result<Command, AppError> {
    let (video, tokens) = path_and_flags_with_values(
        rest,
        "channels-package <video.mp4> --out <dir> [--copy-file note.txt] [--allow-terms a|b] [--ai]",
        &["--out", "--copy-file", "--allow-terms"],
    )?;
    let mut out = None;
    let mut copy_file = None;
    let mut allow_terms = None;
    let mut ai_generated = false;
    // 只有 `--out` 只许给一次，`--allow-terms` 重复是后值覆盖 —— 这个不对称是上游原样，
    // 基准表里 `--allow-terms a --allow-terms b` 那条钉的就是它，别顺手改成 `_once`。
    Tokens::from_tokens(&tokens)
        .path_once("--out", &mut out)
        .path("--copy-file", &mut copy_file)
        .text("--allow-terms", &mut allow_terms)
        .flag("--ai", &mut ai_generated)
        .run()?;
    let out = out.ok_or(AppError::MissingValue("channels-package 需要 --out <dir>"))?;
    Ok(Command::ChannelsPackage {
        video,
        out,
        copy_file,
        allow_terms,
        ai_generated,
    })
}

/// `channels-image-post`：把视频号图文动态的离线合规包收进一个目录。
fn parse_channels_image_post(rest: &[String]) -> Result<Command, AppError> {
    let (images_dir, tokens) = path_and_flags_with_values(
        rest,
        "channels-image-post <images-dir> --out <dir> [--copy-file note.txt] [--title-file title.txt] [--allow-terms a|b] [--ai]",
        &["--out", "--copy-file", "--title-file", "--allow-terms"],
    )?;
    let mut out = None;
    let mut copy_file = None;
    let mut title_file = None;
    let mut allow_terms = None;
    let mut ai_generated = false;
    // 与 `channels-package` 同一条不对称：只有 `--out` 只许给一次，`--title-file` 和
    // `--allow-terms` 重复都是后值覆盖。这是上游原样，基准表里那两条 `--title-file a --title-file b`
    // / `--allow-terms a --allow-terms b` 钉的就是它，别顺手改成 `_once`。
    Tokens::from_tokens(&tokens)
        .path_once("--out", &mut out)
        .path("--copy-file", &mut copy_file)
        .path("--title-file", &mut title_file)
        .text("--allow-terms", &mut allow_terms)
        .flag("--ai", &mut ai_generated)
        .run()?;
    let out = out.ok_or(AppError::MissingValue(
        "channels-image-post 需要 --out <dir>",
    ))?;
    Ok(Command::ChannelsImagePost {
        images_dir,
        out,
        copy_file,
        title_file,
        allow_terms,
        ai_generated,
    })
}

/// `kuaishou-package`：把快手图文合规包的素材与文案收进一个离线目录。
fn parse_kuaishou_package(rest: &[String]) -> Result<Command, AppError> {
    let (src, tokens) = path_and_flags_with_values(
        rest,
        "kuaishou-package <assets-dir> --out <dir> [--title 标题] [--caption-file note.txt] [--tags a|b] [--max-images N] [--ai]",
        &[
            "--out",
            "--title",
            "--caption-file",
            "--tags",
            "--max-images",
        ],
    )?;
    let mut out = None;
    let mut title = None;
    let mut caption_file = None;
    let mut tags = None;
    let mut max_images = "18".to_owned();
    let mut ai_generated = false;
    // 三条上游原样，基准表逐条钉住，别顺手「统一」掉：① 只有 `--out` 只许给一次，
    // `--title` / `--tags` 重复都是后值覆盖；② `--caption-file` 收的是 `String` 而不是
    // `PathBuf`（与 `channels-package` 的同名 flag 不同），改成 `.path` 会换掉 `Debug` 形状；
    // ③ `--max-images` 先按字符串收下、扫完再转，所以缺值报 `MissingValue("--max-images")`、
    // 值不是数字报 `MissingValue("--max-images 必须是 1..=18 的整数")`，两种报错都在表里。
    Tokens::from_tokens(&tokens)
        .path_once("--out", &mut out)
        .text("--title", &mut title)
        .text("--caption-file", &mut caption_file)
        .text("--tags", &mut tags)
        .string("--max-images", &mut max_images)
        .flag("--ai", &mut ai_generated)
        .run()?;
    let out = out.ok_or(AppError::MissingValue("kuaishou-package 需要 --out <dir>"))?;
    let max_images = max_images
        .parse::<usize>()
        .map_err(|_| AppError::MissingValue("--max-images 必须是 1..=18 的整数"))?;
    Ok(Command::KuaishouPackage {
        src,
        out,
        title,
        caption_file,
        tags,
        max_images,
        ai_generated,
    })
}

fn parse_douyin_package(rest: &[String]) -> Result<Command, AppError> {
    let (src, tokens) = path_and_flags_with_values(
        rest,
        "douyin-package <assets-dir> --out <dir> [--title 标题] [--caption-file note.txt] [--tags a|b] [--music 关键词] [--max-images N] [--ai]",
        &[
            "--out",
            "--title",
            "--caption-file",
            "--tags",
            "--music",
            "--max-images",
        ],
    )?;
    let mut out = None;
    let mut title = None;
    let mut caption_file = None;
    let mut tags = None;
    let mut music = None;
    let mut max_images = crate::douyin_package::DEFAULT_MAX_IMAGES.to_string();
    let mut ai_generated = false;
    let mut extra = tokens.into_iter();
    while let Some(flag) = extra.next() {
        match flag.as_str() {
            "--out" => {
                if out.is_some() {
                    return Err(AppError::UnknownOption("--out (repeated)".to_owned()));
                }
                out = Some(PathBuf::from(flag_value(&mut extra, "--out")?));
            }
            "--title" => title = Some(flag_value(&mut extra, "--title")?),
            "--caption-file" => caption_file = Some(flag_value(&mut extra, "--caption-file")?),
            "--tags" => tags = Some(flag_value(&mut extra, "--tags")?),
            "--music" => music = Some(flag_value(&mut extra, "--music")?),
            "--max-images" => max_images = flag_value(&mut extra, "--max-images")?,
            "--ai" => ai_generated = true,
            v if v.starts_with('-') => return Err(AppError::UnknownOption(v.to_owned())),
            v => return Err(AppError::UnknownCommand(v.to_owned())),
        }
    }
    let out = out.ok_or(AppError::MissingValue("douyin-package 需要 --out <dir>"))?;
    let max_images = max_images
        .parse::<usize>()
        .map_err(|_| AppError::MissingValue("--max-images 必须是 1..=30 的整数"))?;
    Ok(Command::DouyinPackage {
        src,
        out,
        title,
        caption_file,
        tags,
        music,
        max_images,
        ai_generated,
    })
}

fn parse_douyin_publish(rest: &[String]) -> Result<Command, AppError> {
    let (package, tokens) = path_and_flags_with_values(
        rest,
        "douyin-publish <package-dir> [--execute] [--confirm-publish] [--probe] [--headed] [--article <article.md>]",
        &["--article"],
    )?;
    let mut execute = false;
    let mut confirm_publish = false;
    let mut probe = false;
    let mut headed = false;
    let mut article: Option<PathBuf> = None;
    let mut extra = tokens.into_iter();
    while let Some(flag) = extra.next() {
        match flag.as_str() {
            "--execute" => execute = true,
            "--confirm-publish" => confirm_publish = true,
            "--probe" => probe = true,
            "--headed" => headed = true,
            "--article" => {
                if article.is_some() {
                    return Err(AppError::UnknownOption("--article (repeated)".to_owned()));
                }
                article = Some(PathBuf::from(flag_value(&mut extra, "--article")?));
            }
            v if v.starts_with('-') => return Err(AppError::UnknownOption(v.to_owned())),
            v => return Err(AppError::UnknownCommand(v.to_owned())),
        }
    }
    if confirm_publish && !execute {
        return Err(AppError::MissingValue(
            "--confirm-publish 需要同时给 --execute",
        ));
    }
    Ok(Command::DouyinPublish {
        package,
        article,
        execute,
        confirm_publish,
        probe,
        headed,
    })
}

fn parse_twitter_publish(rest: &[String]) -> Result<Command, AppError> {
    const USAGE: &str = "twitter-publish [<media>...] [--text <text> | --text-file <file>] [--execute] [--probe] [--headed] [--article <article.md>]";
    let mut media: Vec<PathBuf> = Vec::new();
    let mut text: Option<String> = None;
    let mut text_file: Option<PathBuf> = None;
    let mut article: Option<PathBuf> = None;
    let mut execute = false;
    let mut probe = false;
    let mut headed = false;
    let mut index = 0;
    while index < rest.len() {
        let arg = &rest[index];
        match arg.as_str() {
            "--execute" => {
                execute = true;
                index += 1;
            }
            "--probe" => {
                probe = true;
                index += 1;
            }
            "--headed" => {
                headed = true;
                index += 1;
            }
            "--text" => {
                if text.is_some() {
                    return Err(AppError::UnknownOption("--text (repeated)".to_owned()));
                }
                let value = rest
                    .get(index + 1)
                    .ok_or(AppError::MissingValue("--text"))?;
                if looks_like_switch(value) {
                    return Err(AppError::MissingValue("--text"));
                }
                text = Some(value.clone());
                index += 2;
            }
            "--text-file" => {
                if text_file.is_some() {
                    return Err(AppError::UnknownOption("--text-file (repeated)".to_owned()));
                }
                let value = rest
                    .get(index + 1)
                    .ok_or(AppError::MissingValue("--text-file"))?;
                if looks_like_switch(value) {
                    return Err(AppError::MissingValue("--text-file"));
                }
                text_file = Some(PathBuf::from(value));
                index += 2;
            }
            "--article" => {
                if article.is_some() {
                    return Err(AppError::UnknownOption("--article (repeated)".to_owned()));
                }
                let value = rest
                    .get(index + 1)
                    .ok_or(AppError::MissingValue("--article"))?;
                if looks_like_switch(value) {
                    return Err(AppError::MissingValue("--article"));
                }
                article = Some(PathBuf::from(value));
                index += 2;
            }
            v if v.starts_with('-') => return Err(AppError::UnknownOption(v.to_owned())),
            v => {
                media.push(PathBuf::from(v));
                index += 1;
            }
        }
    }
    if text.is_some() && text_file.is_some() {
        return Err(AppError::MissingValue("--text 与 --text-file 只能给一个"));
    }
    if probe && execute {
        return Err(AppError::MissingValue(
            "--probe 只读诊断不能与 --execute 同时使用",
        ));
    }
    if !probe && media.is_empty() && text.is_none() && text_file.is_none() {
        return Err(AppError::MissingValue(USAGE));
    }
    Ok(Command::TwitterPublish {
        media,
        text,
        text_file,
        execute,
        probe,
        headed,
        article,
    })
}

fn parse_kuaishou_publish(rest: &[String]) -> Result<Command, AppError> {
    let (package, tokens) = path_and_flags_with_values(
        rest,
        "kuaishou-publish <package-dir> [--execute] [--confirm-publish] [--probe] [--headed] [--article <article.md>] [--music <关键词|auto|none>] [--hotspot <关键词|auto|none>] [--declare <声明>]",
        &["--article", "--music", "--hotspot", "--declare"],
    )?;
    let mut execute = false;
    let mut confirm_publish = false;
    let mut probe = false;
    let mut headed = false;
    let mut article: Option<PathBuf> = None;
    let mut music: Option<String> = None;
    let mut hotspot: Option<String> = None;
    let mut declare: Option<String> = None;
    Tokens::from_tokens(&tokens)
        .flag("--execute", &mut execute)
        .flag("--confirm-publish", &mut confirm_publish)
        .flag("--probe", &mut probe)
        .flag("--headed", &mut headed)
        .path_once("--article", &mut article)
        .text_once("--music", &mut music)
        .text_once("--hotspot", &mut hotspot)
        .text_once("--declare", &mut declare)
        .run()?;
    if confirm_publish && !execute {
        return Err(AppError::MissingValue(
            "--confirm-publish 需要同时给 --execute",
        ));
    }
    Ok(Command::KuaishouPublish {
        package,
        article,
        execute,
        confirm_publish,
        probe,
        headed,
        music,
        hotspot,
        declare,
    })
}

/// `mark-published <article.md> [--platform <id>] [--url <url>]`。
fn parse_mark_published(rest: &[String]) -> Result<Command, AppError> {
    let (article, tokens) = path_and_flags_with_values(
        rest,
        "mark-published <article.md> [--platform <id>] [--url <url>]",
        &["--platform", "--url"],
    )?;
    let mut platform: Option<Platform> = None;
    let mut url: Option<String> = None;
    Tokens::from_tokens(&tokens)
        .val("--platform", "--platform", |value| {
            if platform.is_some() {
                return Err(AppError::UnknownOption("--platform (repeated)".to_owned()));
            }
            let parsed = Platform::parse(&value)
                .ok_or_else(|| AppError::UnknownOption(format!("--platform {value}")))?;
            platform = Some(parsed);
            Ok(())
        })
        .text_once("--url", &mut url)
        .run()?;
    Ok(Command::MarkPublished {
        article,
        platform,
        url,
    })
}

/// `publish-status [article.md] [--platforms wechat,xhs,...]`：只读矩阵，可为空。
fn parse_publish_status(rest: &[String]) -> Result<Command, AppError> {
    let mut article: Option<PathBuf> = None;
    let mut platforms: Option<Vec<Platform>> = None;
    Tokens::args(&rest[1..])
        .val("--platforms", "--platforms", |value| {
            if platforms.is_some() {
                return Err(AppError::UnknownOption("--platforms (repeated)".to_owned()));
            }
            platforms = Some(parse_platform_list(&value)?);
            Ok(())
        })
        .free(|token| {
            if article.is_some() {
                return Err(AppError::UnknownCommand(token.to_owned()));
            }
            article = Some(PathBuf::from(token));
            Ok(())
        })
        .run()?;
    Ok(Command::PublishStatus {
        article,
        platforms: platforms.unwrap_or_default(),
    })
}

fn parse_platform_list(value: &str) -> Result<Vec<Platform>, AppError> {
    Platform::parse_list(value).map_err(AppError::UnknownOption)
}

const PUBLISH_ALL_USAGE: &str = "publish-all <article.md> [--platforms wechat,xhs,...] [--execute] [--explain] [--headed] [--temporary-profile] [--material <dir>] [--xhs-package <dir>] [--xhs-longform] [--channels-package <dir>] [--douyin-package <dir>] [--douyin-article] [--douyin-confirm-publish] [--kuaishou-package <dir>] [--kuaishou-confirm-publish] [--bili-package <dir>] [--bili-video <file>] [--bili-image <file>]... [--bili-text <text>] [--bili-title <title>] [--bili-desc <desc>] [--bili-tag <tag>] [--bili-tid <tid>] [--bili-cover <file>] [--youtube-video <file>] [--youtube-title <title>] [--youtube-desc <desc>] [--youtube-privacy <public|unlisted|private>] [--twitter-media <file>]... [--twitter-text <text>] [--twitter-text-file <file>] [--progress ndjson]";

/// `publish-all`：全平台统一发布。默认只出计划（每个平台一次 skipped/dry_run），
/// `--execute` 才按输入逐平台真发；已发布的平台会在执行前被台账拦下。
/// `publish-all` 的空参数骨架（先填 article，其余由解析器逐个赋值）。
fn default_publish_all_args(article: PathBuf) -> PublishAllArgs {
    PublishAllArgs {
        article,
        platforms: Vec::new(),
        execute: false,
        explain: false,
        progress: None,
        headed: false,
        temporary_profile: false,
        material: None,
        xhs_package: None,
        xhs_longform: false,
        channels_package: None,
        douyin_package: None,
        douyin_article: false,
        douyin_confirm_publish: false,
        kuaishou_package: None,
        kuaishou_confirm_publish: false,
        bili_package: None,
        bili_video: None,
        bili_images: Vec::new(),
        bili_text: None,
        bili_title: None,
        bili_desc: None,
        bili_tag: None,
        bili_tid: None,
        bili_cover: None,
        youtube_video: None,
        youtube_title: None,
        youtube_desc: None,
        youtube_privacy: None,
        twitter_media: Vec::new(),
        twitter_text: None,
        twitter_text_file: None,
    }
}

const PUBLISH_ALL_VALUE_FLAGS: &[&str] = &[
    "--platforms",
    "--xhs-package",
    "--channels-package",
    "--douyin-package",
    "--kuaishou-package",
    "--bili-package",
    "--bili-video",
    "--bili-image",
    "--bili-text",
    "--bili-title",
    "--bili-desc",
    "--bili-tag",
    "--bili-tid",
    "--bili-cover",
    "--youtube-video",
    "--youtube-title",
    "--youtube-desc",
    "--youtube-privacy",
    "--material",
    "--twitter-media",
    "--twitter-text",
    "--twitter-text-file",
    "--progress",
];

fn validate_publish_all_flags(args: &PublishAllArgs) -> Result<(), AppError> {
    if args.xhs_longform && args.xhs_package.is_some() {
        return Err(AppError::UnknownOption(
            "--xhs-longform 与 --xhs-package 只能给一个（长文车道不走离线包）".to_owned(),
        ));
    }
    if args.douyin_article && args.douyin_package.is_some() {
        return Err(AppError::UnknownOption(
            "--douyin-article 与 --douyin-package 只能给一个（文章车道不走离线包）".to_owned(),
        ));
    }
    if args.twitter_text.is_some() && args.twitter_text_file.is_some() {
        return Err(AppError::MissingValue(
            "--twitter-text 与 --twitter-text-file 只能给一个",
        ));
    }
    Ok(())
}

fn parse_publish_all(rest: &[String]) -> Result<Command, AppError> {
    let (article, tokens) =
        path_and_flags_with_values(rest, PUBLISH_ALL_USAGE, PUBLISH_ALL_VALUE_FLAGS)?;
    let mut args = default_publish_all_args(article);
    let mut platforms_set = false;
    let mut bili_images = Vec::new();
    let mut twitter_media = Vec::new();
    Tokens::from_tokens(&tokens)
        .flag("--execute", &mut args.execute)
        .flag("--explain", &mut args.explain)
        .val("--progress", "--progress", |value| {
            args.progress = Some(value);
            Ok(())
        })
        .flag("--headed", &mut args.headed)
        .flag("--temporary-profile", &mut args.temporary_profile)
        .flag("--xhs-longform", &mut args.xhs_longform)
        .flag("--douyin-article", &mut args.douyin_article)
        .flag("--douyin-confirm-publish", &mut args.douyin_confirm_publish)
        .flag(
            "--kuaishou-confirm-publish",
            &mut args.kuaishou_confirm_publish,
        )
        .val("--platforms", "--platforms", |value| {
            if platforms_set {
                return Err(AppError::UnknownOption("--platforms (repeated)".to_owned()));
            }
            args.platforms = parse_platform_list(&value)?;
            platforms_set = true;
            Ok(())
        })
        .path_once("--material", &mut args.material)
        .path_once("--xhs-package", &mut args.xhs_package)
        .path_once("--channels-package", &mut args.channels_package)
        .path_once("--douyin-package", &mut args.douyin_package)
        .path_once("--kuaishou-package", &mut args.kuaishou_package)
        .path_once("--bili-package", &mut args.bili_package)
        .path_once("--bili-video", &mut args.bili_video)
        .val("--bili-image", "--bili-image", |value| {
            bili_images.push(PathBuf::from(value));
            Ok(())
        })
        .text_once("--bili-text", &mut args.bili_text)
        .text_once("--bili-title", &mut args.bili_title)
        .text_once("--bili-desc", &mut args.bili_desc)
        .text_once("--bili-tag", &mut args.bili_tag)
        .text_once("--bili-tid", &mut args.bili_tid)
        .path_once("--bili-cover", &mut args.bili_cover)
        .path_once("--youtube-video", &mut args.youtube_video)
        .text_once("--youtube-title", &mut args.youtube_title)
        .text_once("--youtube-desc", &mut args.youtube_desc)
        .text_once("--youtube-privacy", &mut args.youtube_privacy)
        .val("--twitter-media", "--twitter-media", |value| {
            twitter_media.push(PathBuf::from(value));
            Ok(())
        })
        .text_once("--twitter-text", &mut args.twitter_text)
        .path_once("--twitter-text-file", &mut args.twitter_text_file)
        .run()?;
    validate_publish_all_flags(&args)?;
    args.bili_images = bili_images;
    args.twitter_media = twitter_media;
    Ok(Command::PublishAll(args))
}

const PACKAGE_ALL_USAGE: &str = "package-all <article.md> --out <dir> [--cards <slug>.cards] [--publish-copy <slug>.publish-copy.md] [--title <title>] [--douyin-title <title>] [--copy-file <file>] [--tags a|b] [--platforms xhs,douyin,kuaishou,channels,bili] [--allow-terms a|b] [--ai] [--max-images N] [--music <keyword>]";

/// `package-all`：一份素材（文章 + 卡片目录 + 可选发布文案）离线出五个平台的合规包，
/// 写 `<out>/manifest.json` 并给出 `publish-all` 预演命令；不登录、不上传、不发布。
fn parse_package_all(rest: &[String]) -> Result<Command, AppError> {
    let (article, tokens) = path_and_flags_with_values(
        rest,
        PACKAGE_ALL_USAGE,
        &[
            "--out",
            "--cards",
            "--publish-copy",
            "--title",
            "--douyin-title",
            "--copy-file",
            "--tags",
            "--platforms",
            "--allow-terms",
            "--max-images",
            "--music",
        ],
    )?;
    let mut out = None;
    let mut cards = None;
    let mut publish_copy = None;
    let mut title = None;
    let mut douyin_title = None;
    let mut copy_file = None;
    let mut tags = None;
    let mut platforms_raw = None;
    let mut allow_terms = None;
    let mut max_images_raw = crate::douyin_package::DEFAULT_MAX_IMAGES.to_string();
    let mut music = None;
    let mut ai_generated = false;
    Tokens::from_tokens(&tokens)
        .path_once("--out", &mut out)
        .path_once("--cards", &mut cards)
        .path_once("--publish-copy", &mut publish_copy)
        .text_once("--title", &mut title)
        .text_once("--douyin-title", &mut douyin_title)
        .path_once("--copy-file", &mut copy_file)
        .text_once("--tags", &mut tags)
        .text_once("--platforms", &mut platforms_raw)
        .text_once("--allow-terms", &mut allow_terms)
        .string("--max-images", &mut max_images_raw)
        .text_once("--music", &mut music)
        .flag("--ai", &mut ai_generated)
        .run()?;
    let out = out.ok_or(AppError::MissingValue("package-all 需要 --out <dir>"))?;
    let max_images = max_images_raw
        .parse::<usize>()
        .ok()
        .filter(|n| (1..=crate::douyin_package::MAX_IMAGES_PLATFORM).contains(n))
        .ok_or(AppError::MissingValue("--max-images 必须是 1..=30 的整数"))?;
    let platforms = match platforms_raw {
        Some(raw) => PackagePlatform::parse_list(&raw).map_err(AppError::UnknownOption)?,
        None => Vec::new(),
    };
    Ok(Command::PackageAll(PackageAllArgs {
        article,
        out,
        cards,
        publish_copy,
        title,
        douyin_title,
        copy_file,
        tags,
        platforms,
        allow_terms,
        ai_generated,
        max_images,
        music,
    }))
}

/// `xhs-publish`：把发布包推到小红书后台（默认 probe/预检，`--execute` 才真发）。
fn parse_xhs_publish(rest: &[String]) -> Result<Command, AppError> {
    let (package, tokens) = path_and_flags_with_values(
        rest,
        "xhs-publish <package-dir> --note <note-01> | --all [--execute] [--probe] [--headed] [--temporary-profile] [--article <article.md>]",
        &["--note", "--article"],
    )?;
    let mut note = None;
    let mut article: Option<PathBuf> = None;
    let mut all = false;
    let mut headed = false;
    let mut temporary_profile = false;
    let mut execute = false;
    let mut probe = false;
    let mut extra = tokens.into_iter();
    while let Some(flag) = extra.next() {
        match flag.as_str() {
            "--note" => {
                if note.is_some() {
                    return Err(AppError::UnknownOption("--note (repeated)".to_owned()));
                }
                note = Some(flag_value(&mut extra, "--note")?);
            }
            "--article" => {
                if article.is_some() {
                    return Err(AppError::UnknownOption("--article (repeated)".to_owned()));
                }
                article = Some(PathBuf::from(flag_value(&mut extra, "--article")?));
            }
            "--all" => {
                if note.is_some() {
                    return Err(AppError::MissingValue("--all conflicts with --note"));
                }
                all = true;
            }
            "--headed" => headed = true,
            "--temporary-profile" => temporary_profile = true,
            "--execute" => {
                if probe {
                    return Err(AppError::UnknownOption(
                        "--execute conflicts with --probe (probe is read-only)".to_owned(),
                    ));
                }
                execute = true;
            }
            "--probe" => {
                if execute {
                    return Err(AppError::UnknownOption(
                        "--probe conflicts with --execute".to_owned(),
                    ));
                }
                probe = true;
            }
            // 这里没有改用 `Tokens`：`--note`/`--all`、`--execute`/`--probe`
            // 是两条方向不同的顺序依赖（`--note n --all` 报冲突，
            // `--all --note n` 放行），共享同一个槽位的读写塞不进「每个闭包
            // 只碰自己那个槽」的声明式模型。为一条命令引入跨 flag 冲突机制
            // 属于投机通用性，不如把这 30 行写直白。
            v => return Err(unknown_token(v)),
        }
    }
    if probe && (note.is_some() || all) {
        return Err(AppError::UnknownOption(
            "--probe cannot be combined with --note/--all".to_owned(),
        ));
    }
    if note.is_none() && !all && !probe {
        return Err(AppError::MissingValue(
            "xhs-publish 需要 --note <note-01>、--all 或 --probe",
        ));
    }
    Ok(Command::XhsPublish {
        package,
        article,
        note,
        all,
        headed,
        temporary_profile,
        execute,
        probe,
    })
}

/// Command names whose trailing `--json` the parser must recognise.
///
/// Kept as data rather than a `matches!` arm list so the parser and the tests
/// read one list. A hand-mirrored copy in the test module is exactly how
/// `cover-gallery` / `cover-safe-zone` ended up declaring structured JSON
/// output while rejecting the trailing spelling their help notes advertise
/// (`cover-safe-zone <article> --json` → `unknown option: --json`).
pub(crate) const SUBCOMMAND_JSON_COMMANDS: &[&str] = &[
    // `help` has a structured `help/v1` payload and `version` has the
    // fallback `{"output":...}`; both are documented with a trailing
    // `--json`. Leaving either out makes the flag silently do nothing
    // (or, for `help --json`, become a bogus command name).
    "help",
    "version",
    "doctor",
    "workspace",
    "workflow-registry",
    "evidence-status",
    "release-check",
    "wechat-checklist",
    "layout-recipes",
    "layout-audit",
    "wechat-health",
    "channels-doctor",
    "channels-publish",
    "channels-package",
    "channels-image-post",
    "capabilities",
    "status",
    "check",
    "preflight",
    "health",
    "preview",
    "push",
    "draft-from-inbox",
    "intake",
    "cards",
    "photo-article",
    "xhs-package",
    "kuaishou-package",
    "douyin-package",
    "douyin-publish",
    "douyin-article",
    "kuaishou-publish",
    "xhs-publish",
    "xhs-longform",
    "mark-published",
    "publish-status",
    "publish-all",
    "package-all",
    "extract",
    "feedback",
    "archive",
    "retention",
    "loop",
    // Added on main while this branch was introducing the shared list: both are
    // registered commands whose trailing `--json` the parser has to swallow.
    "xhs-analyze",
    "xhs-keywords",
    "xhs-skill-upload",
    "twitter-publish",
    // Both declare `has_structured_json_output()`, and `cover-safe-zone`'s
    // notes advertise `--json` for a structured verdict; neither was listed.
    "cover-gallery",
    "cover-safe-zone",
    "wechat-image",
    // Prints MCP client config and the setup prompt; structured `mcp-config/v1`.
    "mcp-config",
    // Read-only draft audit; structured `draft-audit/v1` with a trailing `--json`.
    "draft-audit",
    // Reviewable --suggest output (`suggestion/v1`) and apply preview/result
    // (`suggestion-apply/v1`) both accept the trailing `--json` spelling.
    "polish",
    "expand",
    "apply-suggestion",
];

fn supports_subcommand_json(command: &str) -> bool {
    SUBCOMMAND_JSON_COMMANDS.contains(&command)
}

/// `intake` tokens split without assuming where a switch may appear.
///
/// `feishu` takes exactly one source selector (a file, `--latest`,
/// `--query <kw>` or `--minute-token <t>`) while `photos` takes any number
/// of paths. Both arms used to read the positional from a fixed index and
/// scan everything after it as flags, so a leading flag was reported as a
/// missing file and `--query --draft` silently made `--draft` the keyword.
/// One scanner makes position irrelevant for both shapes.
#[derive(Debug, Default)]
struct IntakeTokens {
    positionals: Vec<String>,
    flags: Vec<String>,
    values: Vec<(&'static str, String)>,
}

/// Separates positionals, boolean switches and value-taking switches.
///
/// Values carry the same guard as [`flag_value`]: a following switch means
/// the value is missing, never that the switch *is* the value. Unknown
/// switches stay in `flags` so the existing validator keeps reporting
/// `UnknownOption` instead of silently adopting them.
fn split_intake_tokens(
    tokens: &[String],
    value_flags: &[(&'static str, &'static str)],
) -> Result<IntakeTokens, AppError> {
    let mut parsed = IntakeTokens::default();
    let mut index = 0;
    while index < tokens.len() {
        let token = &tokens[index];
        let valued = value_flags
            .iter()
            .find(|(flag, _)| *flag == token.as_str())
            .copied();
        if let Some((flag, usage)) = valued {
            let value = tokens
                .get(index + 1)
                .filter(|next| !next.starts_with('-'))
                .ok_or(AppError::MissingValue(usage))?;
            parsed.values.push((flag, value.clone()));
            index += 2;
        } else if token.starts_with('-') {
            parsed.flags.push(token.clone());
            index += 1;
        } else {
            parsed.positionals.push(token.clone());
            index += 1;
        }
    }
    Ok(parsed)
}

const INTAKE_FEISHU_USAGE: &str =
    "intake feishu <file> | --latest | --query <kw> | --minute-token <t>";
const INTAKE_PHOTOS_USAGE: &str = "intake photos <file-or-dir> [more files or dirs]";
const INTAKE_VIDEO_USAGE: &str = "intake video <url> [--vault <dir>] [--draft]";

/// `intake video` 只做一件事：问 `vkh` 这条来源处理过没有，处理过就把逐字稿
/// 变成 Inbox 素材。查重依赖外部的 `vkh`，所以这里只解析「一个 URL、可选 vault、
/// 可选 draft」；多给的 URL 或重复的 `--vault` 必须报错，静默取第一个会让调用方
/// 以为两条都登记了。
fn parse_intake_video(tokens: &[String]) -> Result<Command, AppError> {
    let parsed = split_intake_tokens(tokens, &[("--vault", INTAKE_VIDEO_USAGE)])?;
    let mut draft = false;
    for flag in &parsed.flags {
        match flag.as_str() {
            "--draft" => draft = true,
            other => return Err(AppError::UnknownOption(other.to_string())),
        }
    }
    if parsed.positionals.len() > 1 || parsed.values.len() > 1 {
        return Err(AppError::MissingValue(INTAKE_VIDEO_USAGE));
    }
    let url = parsed
        .positionals
        .first()
        .cloned()
        .ok_or(AppError::MissingValue(INTAKE_VIDEO_USAGE))?;
    let vault = parsed.values.first().map(|(_, value)| PathBuf::from(value));
    Ok(Command::IntakeVideo { url, vault, draft })
}

fn parse_intake_feishu(tokens: &[String]) -> Result<Command, AppError> {
    let parsed = split_intake_tokens(
        tokens,
        &[
            ("--minute-token", "intake feishu --minute-token <token>"),
            ("--query", "intake feishu --query <keyword>"),
        ],
    )?;
    let mut flags = Vec::new();
    let mut latest = false;
    for flag in &parsed.flags {
        if flag == "--latest" {
            latest = true;
        } else {
            flags.push(flag.clone());
        }
    }

    // A source selector is exclusive: mixing `--latest`, a valued selector
    // and a file used to pick whichever appeared first and then report the
    // rest as an unrelated unknown command (or, worse, silently drop it).
    // Report the documented usage instead so the caller can fix the shape.
    let ambiguous = || AppError::MissingValue(INTAKE_FEISHU_USAGE);
    let source = if parsed.values.len() > 1 || parsed.positionals.len() > 1 {
        return Err(ambiguous());
    } else if let Some((flag, value)) = parsed.values.first() {
        if latest || !parsed.positionals.is_empty() {
            return Err(ambiguous());
        }
        match *flag {
            "--minute-token" => FeishuIntakeSource::MinuteToken(value.clone()),
            "--query" => FeishuIntakeSource::Query(value.clone()),
            _ => return Err(ambiguous()),
        }
    } else if latest {
        if !parsed.positionals.is_empty() {
            return Err(ambiguous());
        }
        FeishuIntakeSource::Latest
    } else if let Some(file) = parsed.positionals.first() {
        FeishuIntakeSource::File(PathBuf::from(file))
    } else {
        return Err(ambiguous());
    };
    let (draft, preview, auto_push) = parse_intake_feishu_flags(&flags)?;
    Ok(Command::IntakeFeishu {
        source,
        draft,
        preview,
        auto_push,
    })
}

fn parse_intake_photos(tokens: &[String]) -> Result<Command, AppError> {
    let parsed = split_intake_tokens(tokens, &[])?;
    if parsed.positionals.is_empty() {
        return Err(AppError::MissingValue(INTAKE_PHOTOS_USAGE));
    }
    let (draft, preview, auto_push, analyze_images) = parse_intake_photo_flags(&parsed.flags)?;
    Ok(Command::IntakePhotos {
        inputs: parsed.positionals.into_iter().map(PathBuf::from).collect(),
        analyze_images,
        draft,
        preview,
        auto_push,
    })
}

fn parse_intake_feishu_flags(flags: &[String]) -> Result<(bool, PreviewOptions, bool), AppError> {
    let mut draft = false;
    let mut preview_enabled = false;
    let mut no_open = false;
    let mut auto_push = false;
    Tokens::args(flags)
        .flag("--draft", &mut draft)
        .flag("--preview", &mut preview_enabled)
        .flag("--no-open", &mut no_open)
        .flag("--push", &mut auto_push)
        .run()?;
    if preview_enabled && !draft {
        return Err(AppError::MissingValue(
            "intake feishu --preview requires --draft",
        ));
    }
    if no_open && !preview_enabled {
        return Err(AppError::MissingValue(
            "intake feishu --no-open requires --preview",
        ));
    }
    if auto_push && !draft {
        return Err(AppError::MissingValue(
            "intake feishu --push requires --draft",
        ));
    }
    if auto_push && preview_enabled {
        return Err(AppError::MissingValue(
            "intake feishu --push conflicts with --preview",
        ));
    }
    let preview = PreviewOptions {
        enabled: preview_enabled,
        open: preview_enabled && !no_open,
    };
    Ok((draft, preview, auto_push))
}

fn parse_intake_photo_flags(
    flags: &[String],
) -> Result<(bool, PreviewOptions, bool, bool), AppError> {
    let mut analyze_images = false;
    let mut remaining = Vec::new();
    for flag in flags {
        if flag == "--analyze-images" {
            analyze_images = true;
        } else {
            remaining.push(flag.clone());
        }
    }
    let (draft, preview, auto_push) = parse_intake_feishu_flags(&remaining)?;
    Ok((draft, preview, auto_push, analyze_images))
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use crate::cli::{
        Command, FeishuIntakeSource, INTAKE_FEISHU_USAGE, INTAKE_PHOTOS_USAGE, Options,
        PreviewOptions, parse_command, path_and_flags_with_values,
    };
    use crate::draft::NewTemplate;
    use crate::error::AppError;
    use crate::package_all::PackagePlatform;

    /// `parse_command` 的行为基准：argv -> 当前实现的 Debug 结果。
    ///
    /// 锁 Debug 字符串而不是 `Command` 值，是因为要保住的是**用户可观察的全部行为**，
    /// 其中一半是错误形状：`UnknownOption` 与 `UnknownCommand` 的分工、
    /// `--note n --all` 报冲突而 `--all --note n` 放行这种顺序依赖、
    /// `test-yulan --title <title>` 一类描述性 label。一张表同时钉住 Ok 和 Err 两侧。
    ///
    /// 期望值不是手写的，是用 `MOONPUB_CLI_GOLDEN=bless` 从当时的实现 dump 出来后粘进来的
    /// （见 `parse_command_golden_shapes`）。所以重构时这张表一个字节都不该动：跑绿即证明
    /// 行为不变。确实要改用户可见行为时，在 commit message 里写明为什么该变，再重 bless。
    ///
    /// 表里特意钉住三类容易写坏又没人测的形状：重复 flag 到底是「后值覆盖」还是
    /// `(repeated)`、开关重复出现、以及未知 token 与多余位置参数谁先报错。
    /// 重构时把 `cover-safe-zone` 误写成只许一次就是这个形状，补完用例才长期守住。
    const GOLDEN: &[(&str, &str)] = &[
        (
            "init",
            "Ok(Init { path: \"/tmp/articles/moonpub.toml\", yes: false })",
        ),
        (
            "init --yes",
            "Ok(Init { path: \"/tmp/articles/moonpub.toml\", yes: true })",
        ),
        ("init a.toml", "Ok(Init { path: \"a.toml\", yes: false })"),
        ("init a.toml b.toml", "Err(UnknownCommand(\"b.toml\"))"),
        (
            "init --yes a.toml",
            "Ok(Init { path: \"a.toml\", yes: true })",
        ),
        ("init --bogus", "Err(UnknownOption(\"--bogus\"))"),
        (
            "new",
            "Err(MissingValue(\"new <title> [--template tutorial]\"))",
        ),
        (
            "new 我的 第一篇 文章",
            "Ok(New { title: \"我的 第一篇 文章\", template: None })",
        ),
        (
            "new 我的 教程 --template tutorial",
            "Ok(New { title: \"我的 教程\", template: Some(Tutorial) })",
        ),
        (
            "new --template tutorial 写教程",
            "Ok(New { title: \"写教程\", template: Some(Tutorial) })",
        ),
        (
            "new --template default 标题",
            "Ok(New { title: \"标题\", template: Some(Default) })",
        ),
        (
            "new --template bogus 标题",
            "Err(UnknownOption(\"--template bogus\"))",
        ),
        ("new --template", "Err(MissingValue(\"--template\"))"),
        (
            "new --template tutorial --template default 标题",
            "Err(UnknownOption(\"--template\"))",
        ),
        (
            "new --json 标题",
            "Ok(New { title: \"标题\", template: None })",
        ),
        ("new --bogus x", "Err(UnknownOption(\"--bogus\"))"),
        ("write", "Err(MissingValue(\"write <idea>\"))"),
        ("write 一个点子", "Ok(Write { idea: \"一个点子\" })"),
        (
            "quote",
            "Err(MissingValue(\"quote <一句话> [--source <出处>] [--photos <文件夹>] [--cover <图片>] [--title <标题>] [--heading <书名>] [--subheading <作者>]\"))",
        ),
        (
            "quote 一句话",
            "Ok(Quote { text: \"一句话\", title: None, source: None, photos: None, cover: None, heading: None, subheading: None })",
        ),
        (
            "quote 一句话 --source 出处",
            "Ok(Quote { text: \"一句话\", title: None, source: Some(\"出处\"), photos: None, cover: None, heading: None, subheading: None })",
        ),
        (
            "quote --source 出处",
            "Err(MissingValue(\"quote <一句话> [--source <出处>] [--photos <文件夹>] [--cover <图片>] [--title <标题>] [--heading <书名>] [--subheading <作者>]\"))",
        ),
        ("quote 一句话 --source", "Err(MissingValue(\"--source\"))"),
        (
            "quote 一句话 --source a --source b",
            "Err(UnknownOption(\"--source\"))",
        ),
        ("quote 一句话 --bogus", "Err(UnknownOption(\"--bogus\"))"),
        (
            "draft-from-inbox",
            "Err(MissingValue(\"draft-from-inbox <inbox.md>\"))",
        ),
        (
            "draft-from-inbox a.md",
            "Ok(DraftFromInbox { input: \"a.md\", preview: PreviewOptions { enabled: false, open: false }, auto_push: false })",
        ),
        (
            "draft-from-inbox a.md --preview",
            "Ok(DraftFromInbox { input: \"a.md\", preview: PreviewOptions { enabled: true, open: true }, auto_push: false })",
        ),
        (
            "draft-from-inbox a.md --no-open",
            "Err(MissingValue(\"draft-from-inbox --no-open requires --preview\"))",
        ),
        (
            "draft-from-inbox a.md --preview --no-open",
            "Ok(DraftFromInbox { input: \"a.md\", preview: PreviewOptions { enabled: true, open: false }, auto_push: false })",
        ),
        (
            "draft-from-inbox a.md --push",
            "Ok(DraftFromInbox { input: \"a.md\", preview: PreviewOptions { enabled: false, open: false }, auto_push: true })",
        ),
        (
            "draft-from-inbox a.md --preview --push",
            "Err(MissingValue(\"draft-from-inbox --push conflicts with --preview\"))",
        ),
        (
            "draft-from-inbox a.md extra",
            "Err(UnknownCommand(\"extra\"))",
        ),
        (
            "draft-from-inbox a.md --bogus",
            "Err(UnknownOption(\"--bogus\"))",
        ),
        (
            "draft-from-inbox --preview a.md",
            "Ok(DraftFromInbox { input: \"a.md\", preview: PreviewOptions { enabled: true, open: true }, auto_push: false })",
        ),
        ("polish", "Err(MissingValue(\"polish <article.md>\"))"),
        (
            "polish a.md",
            "Ok(Polish { article: \"a.md\", suggest: false })",
        ),
        (
            "polish --suggest a.md",
            "Ok(Polish { article: \"a.md\", suggest: true })",
        ),
        (
            "polish a.md --suggest",
            "Ok(Polish { article: \"a.md\", suggest: true })",
        ),
        ("polish a.md extra", "Err(UnknownCommand(\"extra\"))"),
        ("polish --bogus", "Err(UnknownOption(\"--bogus\"))"),
        ("expand", "Err(MissingValue(\"expand <article.md>\"))"),
        (
            "expand a.md",
            "Ok(Expand { article: \"a.md\", suggest: false })",
        ),
        (
            "expand a.md --json",
            "Ok(Expand { article: \"a.md\", suggest: false })",
        ),
        (
            "expand a.md --suggest",
            "Ok(Expand { article: \"a.md\", suggest: true })",
        ),
        (
            "apply-suggestion",
            "Err(MissingValue(\"apply-suggestion <suggestion.md>\"))",
        ),
        (
            "apply-suggestion a.suggestion.md",
            "Ok(ApplySuggestion { suggestion: \"a.suggestion.md\", confirm: false })",
        ),
        (
            "apply-suggestion a.suggestion.md --confirm",
            "Ok(ApplySuggestion { suggestion: \"a.suggestion.md\", confirm: true })",
        ),
        (
            "apply-suggestion a.suggestion.md extra",
            "Err(UnknownCommand(\"extra\"))",
        ),
        ("workspace", "Ok(Workspace)"),
        ("workspace x", "Err(UnknownCommand(\"x\"))"),
        ("doctor", "Ok(Doctor)"),
        ("doctor x", "Err(UnknownCommand(\"x\"))"),
        ("doctor --bogus", "Err(UnknownOption(\"--bogus\"))"),
        ("workflow-registry", "Ok(WorkflowRegistry)"),
        ("workflow-registry x", "Err(UnknownCommand(\"x\"))"),
        ("evidence-status", "Ok(EvidenceStatus { strict: false })"),
        (
            "evidence-status --strict",
            "Ok(EvidenceStatus { strict: true })",
        ),
        ("evidence-status x", "Err(UnknownCommand(\"x\"))"),
        ("release-check", "Ok(ReleaseCheck { strict: false })"),
        (
            "release-check --strict",
            "Ok(ReleaseCheck { strict: true })",
        ),
        ("release-check --bogus", "Err(UnknownOption(\"--bogus\"))"),
        ("wechat-checklist", "Ok(WechatChecklist)"),
        ("wechat-checklist x", "Err(UnknownCommand(\"x\"))"),
        ("layout-recipes", "Ok(LayoutRecipes)"),
        ("layout-recipes x", "Err(UnknownCommand(\"x\"))"),
        ("layout-audit", "Err(MissingValue(\"layout-audit <html>\"))"),
        (
            "layout-audit a.html",
            "Ok(LayoutAudit { html: \"a.html\" })",
        ),
        ("layout-audit a.html x", "Err(UnknownCommand(\"x\"))"),
        ("status", "Ok(Status)"),
        ("status x", "Err(UnknownCommand(\"x\"))"),
        ("check", "Err(MissingValue(\"check <article.md>\"))"),
        ("check a.md", "Ok(Check { article: \"a.md\" })"),
        ("check a.md x", "Err(UnknownCommand(\"x\"))"),
        (
            "draft-audit",
            "Err(MissingValue(\"draft-audit <article.md>\"))",
        ),
        ("draft-audit a.md", "Ok(DraftAudit { article: \"a.md\" })"),
        ("draft-audit a.md x", "Err(UnknownCommand(\"x\"))"),
        ("preflight", "Err(MissingValue(\"preflight <article.md>\"))"),
        (
            "preflight a.md",
            "Ok(Preflight { article: \"a.md\", strict: false, links: false })",
        ),
        (
            "preflight a.md --strict --links",
            "Ok(Preflight { article: \"a.md\", strict: true, links: true })",
        ),
        ("preflight a.md --bogus", "Err(UnknownOption(\"--bogus\"))"),
        ("preflight a.md extra", "Err(UnknownCommand(\"extra\"))"),
        (
            "preflight --strict a.md",
            "Ok(Preflight { article: \"a.md\", strict: true, links: false })",
        ),
        ("health", "Ok(Health { dir: None, strict: false })"),
        ("health --strict", "Ok(Health { dir: None, strict: true })"),
        (
            "health some/dir",
            "Ok(Health { dir: Some(\"some/dir\"), strict: false })",
        ),
        ("health a b", "Err(UnknownCommand(\"b\"))"),
        ("health --bogus", "Err(UnknownOption(\"--bogus\"))"),
        ("push", "Err(MissingValue(\"push <article.md>\"))"),
        (
            "push a.md",
            "Ok(Push { article: \"a.md\", auto_render: false, temporary_profile: false })",
        ),
        (
            "push a.md --render --temporary-profile",
            "Ok(Push { article: \"a.md\", auto_render: true, temporary_profile: true })",
        ),
        ("push a.md --bogus", "Err(UnknownOption(\"--bogus\"))"),
        ("push a.md extra", "Err(UnknownCommand(\"extra\"))"),
        ("publish", "Err(MissingValue(\"publish <article.md>\"))"),
        ("publish a.md", "Err(MissingValue(\"--target\"))"),
        ("publish a.md --target", "Err(MissingValue(\"--target\"))"),
        (
            "publish a.md --target wx",
            "Ok(Publish { article: \"a.md\", target: \"wx\", auto_render: false, temporary_profile: false })",
        ),
        (
            "publish a.md --target wx --render --temporary-profile",
            "Ok(Publish { article: \"a.md\", target: \"wx\", auto_render: true, temporary_profile: true })",
        ),
        (
            "publish --target wx a.md --render",
            "Ok(Publish { article: \"a.md\", target: \"wx\", auto_render: true, temporary_profile: false })",
        ),
        (
            "publish a.md --target wx --bogus",
            "Err(UnknownOption(\"--bogus\"))",
        ),
        (
            "publish a.md --target wx extra",
            "Err(UnknownCommand(\"extra\"))",
        ),
        (
            "update-draft",
            "Err(MissingValue(\"update-draft <article.md>\"))",
        ),
        (
            "update-draft a.md",
            "Ok(UpdateDraft { article: \"a.md\", media_id: None })",
        ),
        (
            "update-draft a.md --media-id",
            "Err(MissingValue(\"--media-id\"))",
        ),
        (
            "update-draft a.md --media-id m1",
            "Ok(UpdateDraft { article: \"a.md\", media_id: Some(\"m1\") })",
        ),
        (
            "update-draft a.md --bogus",
            "Err(UnknownOption(\"--bogus\"))",
        ),
        ("ship", "Err(MissingValue(\"ship <article.md>\"))"),
        ("ship a.md", "Ok(Ship { article: \"a.md\", style: None })"),
        (
            "ship a.md --ai",
            "Ok(ShipAi { article: \"a.md\", style: None })",
        ),
        (
            "ship a.md --style warm --ai",
            "Ok(ShipAi { article: \"a.md\", style: Some(\"warm\") })",
        ),
        (
            "ship --style warm a.md",
            "Ok(Ship { article: \"a.md\", style: Some(\"warm\") })",
        ),
        ("ship a.md --style", "Err(MissingValue(\"--style\"))"),
        ("ship a.md --bogus", "Err(UnknownOption(\"--bogus\"))"),
        (
            "mark-ready",
            "Err(MissingValue(\"mark-ready <article.md>\"))",
        ),
        ("mark-ready a.md", "Ok(MarkReady { article: \"a.md\" })"),
        ("mark-ready a.md x", "Err(UnknownCommand(\"x\"))"),
        ("cover", "Err(MissingValue(\"cover <article.md>\"))"),
        (
            "cover a.md",
            "Ok(Cover { article: \"a.md\", style: None, screenshot: false, square: false })",
        ),
        (
            "cover a.md --style dark",
            "Ok(Cover { article: \"a.md\", style: Some(\"dark\"), screenshot: false, square: false })",
        ),
        ("cover a.md --style", "Err(MissingValue(\"--style\"))"),
        (
            "cover a.md --screenshot --square",
            "Ok(Cover { article: \"a.md\", style: None, screenshot: true, square: true })",
        ),
        (
            "cover --style dark --screenshot a.md",
            "Ok(Cover { article: \"a.md\", style: Some(\"dark\"), screenshot: true, square: false })",
        ),
        (
            "cover a.md --screenshot extra",
            "Err(UnknownCommand(\"extra\"))",
        ),
        ("cover a.md --bogus", "Err(UnknownOption(\"--bogus\"))"),
        (
            "cover-gallery",
            "Err(MissingValue(\"cover-gallery <article.md>\"))",
        ),
        (
            "cover-gallery a.md",
            "Ok(CoverGallery { article: \"a.md\", out: None, styles: None, cols: None })",
        ),
        (
            "cover-gallery a.md --out o --styles a|b --cols 3",
            "Ok(CoverGallery { article: \"a.md\", out: Some(\"o\"), styles: Some(\"a|b\"), cols: Some(3) })",
        ),
        (
            "cover-gallery a.md --cols x",
            "Err(InvalidNumber { flag: \"--cols\", value: \"x\" })",
        ),
        ("cover-gallery a.md --cols", "Err(MissingValue(\"--cols\"))"),
        ("cover-gallery a.md --out", "Err(MissingValue(\"--out\"))"),
        (
            "cover-gallery a.md --bogus",
            "Err(UnknownOption(\"--bogus\"))",
        ),
        (
            "cover-safe-zone",
            "Err(MissingValue(\"cover-safe-zone <article.md>\"))",
        ),
        (
            "cover-safe-zone a.md",
            "Ok(CoverSafeZone { article: \"a.md\", out: None })",
        ),
        (
            "cover-safe-zone a.md --out o",
            "Ok(CoverSafeZone { article: \"a.md\", out: Some(\"o\") })",
        ),
        ("cover-safe-zone a.md --out", "Err(MissingValue(\"--out\"))"),
        (
            "cover-safe-zone a.md --bogus",
            "Err(UnknownOption(\"--bogus\"))",
        ),
        ("humanize", "Err(MissingValue(\"humanize <article.md>\"))"),
        ("humanize a.md", "Ok(Humanize { article: \"a.md\" })"),
        ("humanize a.md x", "Err(UnknownCommand(\"x\"))"),
        (
            "cards",
            "Err(MissingValue(\"cards <article.md> [--png] [--style <name>]\"))",
        ),
        (
            "cards a.md",
            "Ok(Cards { article: \"a.md\", png: false, style: None })",
        ),
        (
            "cards a.md --png",
            "Ok(Cards { article: \"a.md\", png: true, style: None })",
        ),
        (
            "cards --png a.md",
            "Ok(Cards { article: \"a.md\", png: true, style: None })",
        ),
        (
            "cards a.md --style sunset",
            "Ok(Cards { article: \"a.md\", png: false, style: Some(\"sunset\") })",
        ),
        (
            "cards --style ocean a.md --png",
            "Ok(Cards { article: \"a.md\", png: true, style: Some(\"ocean\") })",
        ),
        ("cards a.md --style", "Err(MissingValue(\"--style\"))"),
        ("cards a.md x", "Err(UnknownCommand(\"x\"))"),
        ("cards a.md --bogus", "Err(UnknownOption(\"--bogus\"))"),
        ("login", "Ok(Login { temporary_profile: false })"),
        (
            "login --temporary-profile",
            "Ok(Login { temporary_profile: true })",
        ),
        ("login x", "Err(UnknownCommand(\"x\"))"),
        ("login --bogus", "Err(UnknownOption(\"--bogus\"))"),
        (
            "wechat-health",
            "Ok(WechatHealth { headed: false, temporary_profile: false })",
        ),
        (
            "wechat-health --headed --temporary-profile",
            "Ok(WechatHealth { headed: true, temporary_profile: true })",
        ),
        ("wechat-health x", "Err(UnknownCommand(\"x\"))"),
        ("wechat-health --bogus", "Err(UnknownOption(\"--bogus\"))"),
        (
            "configure",
            "Ok(Configure { steps: [], headed: false, temporary_profile: false, evidence_dir: None, title: None })",
        ),
        (
            "configure yuanzhuang",
            "Ok(Configure { steps: [\"yuanzhuang\"], headed: false, temporary_profile: false, evidence_dir: None, title: None })",
        ),
        (
            "configure yuanzhuang zanshang liuyan",
            "Ok(Configure { steps: [\"yuanzhuang\", \"zanshang\", \"liuyan\"], headed: false, temporary_profile: false, evidence_dir: None, title: None })",
        ),
        (
            "configure bogus-step",
            "Err(UnknownCommand(\"configure bogus-step\"))",
        ),
        (
            "configure --headed --temporary-profile --evidence-dir d --title t yulan",
            "Ok(Configure { steps: [\"yulan\"], headed: true, temporary_profile: true, evidence_dir: Some(\"d\"), title: Some(\"t\") })",
        ),
        (
            "configure --evidence-dir",
            "Err(MissingValue(\"--evidence-dir\"))",
        ),
        ("configure --title", "Err(MissingValue(\"--title\"))"),
        ("configure --bogus", "Err(UnknownOption(\"--bogus\"))"),
        (
            "step-test",
            "Ok(StepTest { headed: false, temporary_profile: false })",
        ),
        (
            "step-test --headed",
            "Ok(StepTest { headed: true, temporary_profile: false })",
        ),
        ("step-test x", "Err(UnknownCommand(\"x\"))"),
        (
            "test-zanshang",
            "Ok(TestZanshang { headed: false, temporary_profile: false })",
        ),
        (
            "test-zanshang --temporary-profile",
            "Ok(TestZanshang { headed: false, temporary_profile: true })",
        ),
        ("test-zanshang x", "Err(UnknownCommand(\"x\"))"),
        (
            "test-chuangzuo",
            "Ok(TestChuangzuo { headed: false, temporary_profile: false })",
        ),
        ("test-chuangzuo --bogus", "Err(UnknownOption(\"--bogus\"))"),
        (
            "test-yulan",
            "Ok(TestYulan { headed: false, temporary_profile: false, title: None, to_wxname: None, tupian: false, collection: None, output: None, appmsgid: None })",
        ),
        (
            "test-yulan --headed --temporary-profile",
            "Ok(TestYulan { headed: true, temporary_profile: true, title: None, to_wxname: None, tupian: false, collection: None, output: None, appmsgid: None })",
        ),
        (
            "test-yulan --title t --to wx",
            "Ok(TestYulan { headed: false, temporary_profile: false, title: Some(\"t\"), to_wxname: Some(\"wx\"), tupian: false, collection: None, output: None, appmsgid: None })",
        ),
        (
            "test-yulan --appmsgid 100020536",
            "Ok(TestYulan { headed: false, temporary_profile: false, title: None, to_wxname: None, tupian: false, collection: None, output: None, appmsgid: Some(\"100020536\") })",
        ),
        (
            "test-yulan --appmsgid",
            "Err(MissingValue(\"test-yulan --appmsgid <id>\"))",
        ),
        (
            "test-yulan --appmsgid --headed",
            "Err(MissingValue(\"test-yulan --appmsgid <id>\"))",
        ),
        (
            "test-yulan --title",
            "Err(MissingValue(\"test-yulan --title <title>\"))",
        ),
        (
            "test-yulan --title --headed",
            "Err(MissingValue(\"test-yulan --title <title>\"))",
        ),
        (
            "test-yulan --to",
            "Err(MissingValue(\"test-yulan --to <wxid>\"))",
        ),
        (
            "test-yulan --to --headed",
            "Err(MissingValue(\"test-yulan --to <wxid>\"))",
        ),
        ("test-yulan x", "Err(UnknownCommand(\"x\"))"),
        ("test-yulan --bogus", "Err(UnknownOption(\"--bogus\"))"),
        ("list-drafts", "Ok(ListDrafts)"),
        ("list-drafts x", "Err(UnknownCommand(\"x\"))"),
        (
            "delete-draft",
            "Err(MissingValue(\"delete-draft <media_id>\"))",
        ),
        ("delete-draft mid", "Ok(DeleteDraft { media_id: \"mid\" })"),
        (
            "delete-draft mid --dry-run",
            "Err(UnknownOption(\"--dry-run\"))",
        ),
        ("fetch", "Err(MissingValue(\"fetch <url>\"))"),
        (
            "fetch https://x.test",
            "Ok(Fetch { url: \"https://x.test\" })",
        ),
        (
            "fetch https://x.test extra",
            "Err(UnknownCommand(\"extra\"))",
        ),
        (
            "mark-published",
            "Err(MissingValue(\"mark-published <article.md> [--platform <id>] [--url <url>]\"))",
        ),
        (
            "mark-published a.md",
            "Ok(MarkPublished { article: \"a.md\", platform: None, url: None })",
        ),
        ("mark-published a.md x", "Err(UnknownCommand(\"x\"))"),
        ("export", "Err(MissingValue(\"export <article.md>\"))"),
        (
            "export a.md",
            "Ok(Export { article: \"a.md\", target: None })",
        ),
        ("export a.md --target", "Err(MissingValue(\"--target\"))"),
        (
            "export a.md --target zola",
            "Ok(Export { article: \"a.md\", target: Some(\"zola\") })",
        ),
        ("export a.md --bogus", "Err(UnknownOption(\"--bogus\"))"),
        ("preview", "Err(MissingValue(\"preview <article.md>\"))"),
        (
            "preview a.md",
            "Ok(Preview { article: \"a.md\", open: true })",
        ),
        (
            "preview a.md --no-open",
            "Ok(Preview { article: \"a.md\", open: false })",
        ),
        (
            "preview --no-open a.md",
            "Ok(Preview { article: \"a.md\", open: false })",
        ),
        ("preview a.md x", "Err(UnknownCommand(\"x\"))"),
        ("preview a.md --bogus", "Err(UnknownOption(\"--bogus\"))"),
        ("render", "Err(MissingValue(\"render <article.md>\"))"),
        (
            "render a.md",
            "Ok(Render { article: \"a.md\", author: None, thumb_media_id: None, humanize: false })",
        ),
        (
            "render a.md --author A --thumb t1 --humanize",
            "Ok(Render { article: \"a.md\", author: Some(\"A\"), thumb_media_id: Some(\"t1\"), humanize: true })",
        ),
        (
            "render --author A a.md",
            "Ok(Render { article: \"a.md\", author: Some(\"A\"), thumb_media_id: None, humanize: false })",
        ),
        ("render a.md --author", "Err(MissingValue(\"--author\"))"),
        ("render a.md --bogus", "Err(UnknownOption(\"--bogus\"))"),
        ("render a.md extra", "Err(UnknownCommand(\"extra\"))"),
        (
            "memoir",
            "Err(MissingValue(\"memoir <dir> --name <合集名> [--out <目录>]\"))",
        ),
        (
            "memoir some/dir",
            "Err(MissingValue(\"memoir --name <合集名>\"))",
        ),
        ("memoir some/dir --name", "Err(MissingValue(\"--name\"))"),
        (
            "memoir some/dir --name 合集",
            "Ok(Memoir { dir: \"some/dir\", name: \"合集\", out: None })",
        ),
        (
            "memoir some/dir --name 合集 --out o",
            "Ok(Memoir { dir: \"some/dir\", name: \"合集\", out: Some(\"o\") })",
        ),
        ("memoir some/dir --bogus", "Err(UnknownOption(\"--bogus\"))"),
        (
            "memoir some/dir --name 合集 extra",
            "Err(UnknownCommand(\"extra\"))",
        ),
        (
            "photo-article",
            "Err(MissingValue(\"photo-article 至少需要 --src <dir>\"))",
        ),
        (
            "photo-article --src a",
            "Err(MissingValue(\"photo-article 需要 --out <dir>\"))",
        ),
        (
            "photo-article --src a --out o",
            "Ok(PhotoArticle { srcs: [\"a\"], out: \"o\", group: \"day\", night_cutoff: 6, gps_precision: 4, min_photos: 1, titles_file: None, photo_notes_file: None, note: None, title: None, name_time: false, no_hour_headings: false, compact_caption: false, dry_run: false })",
        ),
        (
            "photo-article --src a --src b --out o --group month --night-cutoff 5 --gps-precision 3 --min-photos 2 --titles-file t.json --photo-notes-file p.json --note n --title T --name-time --no-hour-headings --compact-caption --dry-run",
            "Ok(PhotoArticle { srcs: [\"a\", \"b\"], out: \"o\", group: \"month\", night_cutoff: 5, gps_precision: 3, min_photos: 2, titles_file: Some(\"t.json\"), photo_notes_file: Some(\"p.json\"), note: Some(\"n\"), title: Some(\"T\"), name_time: true, no_hour_headings: true, compact_caption: true, dry_run: true })",
        ),
        (
            "photo-article --src a --out o --night-cutoff x",
            "Err(MissingValue(\"--night-cutoff 必须是整数\"))",
        ),
        (
            "photo-article --src a --out o --min-phones 0",
            "Err(UnknownOption(\"--min-phones\"))",
        ),
        (
            "photo-article --src a --out o --night-cutoff",
            "Err(MissingValue(\"--night-cutoff\"))",
        ),
        (
            "photo-article --src a --out o --bogus",
            "Err(UnknownOption(\"--bogus\"))",
        ),
        (
            "photo-article --src a --out o extra",
            "Err(UnknownCommand(\"extra\"))",
        ),
        (
            "xhs-package",
            "Err(MissingValue(\"xhs-package <archive-dir> --out <dir> [--article index.md] [--titles a|b] [--title-base 标题] [--copy-file note.txt] [--tags 夜拍|星空] [--fit keep|fill|pad] [--max-images N] [--bg #rrggbb] [--cards <slug>.cards] [--allow-terms 微信|公众号] [--ai] [--confirm-inducement-risk]\"))",
        ),
        (
            "xhs-package src --out o",
            "Ok(XhsPackage { src: \"src\", out: \"o\", article: None, titles: None, title_base: None, copy_file: None, tags: None, fit: \"keep\", max_images: 18, bg: \"#1e4d42\", cards: None, allow_terms: None, ai_generated: false, inducement_confirmed: false })",
        ),
        (
            "xhs-package src --out o --article a.md --titles t.txt --title-base 夜拍 --copy-file c.txt --tags 夜拍|星空 --fit fill --max-images 9 --bg #000000 --cards s.cards --allow-terms 微信|公众号 --ai",
            "Ok(XhsPackage { src: \"src\", out: \"o\", article: Some(\"a.md\"), titles: Some(\"t.txt\"), title_base: Some(\"夜拍\"), copy_file: Some(\"c.txt\"), tags: Some(\"夜拍|星空\"), fit: \"fill\", max_images: 9, bg: \"#000000\", cards: Some(\"s.cards\"), allow_terms: Some(\"微信|公众号\"), ai_generated: true, inducement_confirmed: false })",
        ),
        (
            "xhs-package src --out o --out p",
            "Err(UnknownOption(\"--out (repeated)\"))",
        ),
        (
            "xhs-package src --out o --cards a --cards b",
            "Err(UnknownOption(\"--cards (repeated)\"))",
        ),
        (
            "xhs-package src --out o --allow-terms a --allow-terms b",
            "Err(UnknownOption(\"--allow-terms (repeated)\"))",
        ),
        ("xhs-package src --out", "Err(MissingValue(\"--out\"))"),
        (
            "xhs-package src --out o --max-images x",
            "Err(MissingValue(\"--max-images 必须是 1..=18 的整数\"))",
        ),
        (
            "xhs-package src --out o --max-images",
            "Err(MissingValue(\"--max-images\"))",
        ),
        (
            "xhs-package src --out o --fit",
            "Err(MissingValue(\"--fit\"))",
        ),
        (
            "xhs-package src --out o --bogus",
            "Err(UnknownOption(\"--bogus\"))",
        ),
        (
            "xhs-package src --out o extra",
            "Err(UnknownCommand(\"extra\"))",
        ),
        (
            "xhs-publish",
            "Err(MissingValue(\"xhs-publish <package-dir> --note <note-01> | --all [--execute] [--probe] [--headed] [--temporary-profile] [--article <article.md>]\"))",
        ),
        (
            "xhs-publish pkg --note n01",
            "Ok(XhsPublish { package: \"pkg\", article: None, note: Some(\"n01\"), all: false, headed: false, temporary_profile: false, execute: false, probe: false })",
        ),
        (
            "xhs-publish pkg --all",
            "Ok(XhsPublish { package: \"pkg\", article: None, note: None, all: true, headed: false, temporary_profile: false, execute: false, probe: false })",
        ),
        (
            "xhs-publish pkg --probe",
            "Ok(XhsPublish { package: \"pkg\", article: None, note: None, all: false, headed: false, temporary_profile: false, execute: false, probe: true })",
        ),
        (
            "xhs-publish pkg --note n01 --all",
            "Err(MissingValue(\"--all conflicts with --note\"))",
        ),
        (
            "xhs-publish pkg --all --note n01",
            "Ok(XhsPublish { package: \"pkg\", article: None, note: Some(\"n01\"), all: true, headed: false, temporary_profile: false, execute: false, probe: false })",
        ),
        (
            "xhs-publish pkg --note n01 --probe",
            "Err(UnknownOption(\"--probe cannot be combined with --note/--all\"))",
        ),
        (
            "xhs-publish pkg --probe --note n01",
            "Err(UnknownOption(\"--probe cannot be combined with --note/--all\"))",
        ),
        (
            "xhs-publish pkg --all --probe",
            "Err(UnknownOption(\"--probe cannot be combined with --note/--all\"))",
        ),
        (
            "xhs-publish pkg --note a --note b",
            "Err(UnknownOption(\"--note (repeated)\"))",
        ),
        ("xhs-publish pkg --note", "Err(MissingValue(\"--note\"))"),
        (
            "xhs-publish pkg --execute --probe",
            "Err(UnknownOption(\"--probe conflicts with --execute\"))",
        ),
        (
            "xhs-publish pkg --probe --execute",
            "Err(UnknownOption(\"--execute conflicts with --probe (probe is read-only)\"))",
        ),
        (
            "xhs-publish pkg --note n01 --execute --headed --temporary-profile",
            "Ok(XhsPublish { package: \"pkg\", article: None, note: Some(\"n01\"), all: false, headed: true, temporary_profile: true, execute: true, probe: false })",
        ),
        ("xhs-publish pkg --bogus", "Err(UnknownOption(\"--bogus\"))"),
        ("xhs-publish pkg extra", "Err(UnknownCommand(\"extra\"))"),
        (
            "xhs-analyze",
            "Ok(XhsAnalyze { limit: 50, headed: false, temporary_profile: false })",
        ),
        (
            "xhs-analyze --limit 10",
            "Ok(XhsAnalyze { limit: 10, headed: false, temporary_profile: false })",
        ),
        (
            "xhs-analyze --limit 0",
            "Err(MissingValue(\"--limit 至少为 1\"))",
        ),
        (
            "xhs-analyze --limit x",
            "Err(MissingValue(\"--limit 必须是正整数（默认 50）\"))",
        ),
        ("xhs-analyze --limit", "Err(MissingValue(\"--limit\"))"),
        (
            "xhs-analyze --headed --temporary-profile",
            "Ok(XhsAnalyze { limit: 50, headed: true, temporary_profile: true })",
        ),
        ("xhs-analyze extra", "Err(UnknownCommand(\"extra\"))"),
        ("xhs-analyze --bogus", "Err(UnknownOption(\"--bogus\"))"),
        (
            "xhs-keywords",
            "Err(MissingValue(\"xhs-keywords <种子词> [--depth 1|2] [--headless]\"))",
        ),
        (
            "xhs-keywords 种子",
            "Ok(XhsKeywords { seed: \"种子\", depth: 1, headless: false })",
        ),
        (
            "xhs-keywords 种子 --depth 2 --headless",
            "Ok(XhsKeywords { seed: \"种子\", depth: 2, headless: true })",
        ),
        (
            "xhs-keywords 种子 --depth 0",
            "Err(MissingValue(\"--depth 只能是 1 或 2\"))",
        ),
        (
            "xhs-keywords 种子 --depth 3",
            "Err(MissingValue(\"--depth 只能是 1 或 2\"))",
        ),
        (
            "xhs-keywords 种子 --depth x",
            "Err(MissingValue(\"--depth 必须是 1 或 2（默认 1）\"))",
        ),
        (
            "xhs-keywords 种子 --depth",
            "Err(MissingValue(\"--depth\"))",
        ),
        ("xhs-keywords 种子 extra", "Err(UnknownCommand(\"extra\"))"),
        (
            "xhs-keywords 种子 --bogus",
            "Err(UnknownOption(\"--bogus\"))",
        ),
        (
            "xhs-longform",
            "Err(MissingValue(\"xhs-longform <article.md> [--title <text>] [--desc <text>] [--tags <a,b>] [--ai] [--execute] [--headed] [--temporary-profile]\"))",
        ),
        (
            "xhs-longform a.md",
            "Ok(XhsLongform { article: \"a.md\", title: None, desc: None, tags: None, ai_generated: false, execute: false, headed: false, temporary_profile: false })",
        ),
        (
            "xhs-longform a.md --title 标题 --desc 描述 --tags #AI,#Rust --ai --execute --headed --temporary-profile",
            "Ok(XhsLongform { article: \"a.md\", title: Some(\"标题\"), desc: Some(\"描述\"), tags: Some(\"#AI,#Rust\"), ai_generated: true, execute: true, headed: true, temporary_profile: true })",
        ),
        (
            "douyin-article",
            "Err(MissingValue(\"douyin-article <article.md> [--title <text>] [--summary <text>] [--tags <a,b>] [--cover <img>] [--head-image <img>] [--music <keywords|auto|none>] [--execute] [--confirm-publish] [--headed]\"))",
        ),
        (
            "douyin-article a.md",
            "Ok(DouyinArticle { article: \"a.md\", title: None, summary: None, tags: None, cover: None, head_image: None, music: None, execute: false, confirm_publish: false, headed: false })",
        ),
        (
            "douyin-article a.md --title 标题 --summary 摘要 --tags #AI,#Rust --cover c.png --head-image h.jpg --music 钢琴曲 --execute --confirm-publish --headed",
            "Ok(DouyinArticle { article: \"a.md\", title: Some(\"标题\"), summary: Some(\"摘要\"), tags: Some(\"#AI,#Rust\"), cover: Some(\"c.png\"), head_image: Some(\"h.jpg\"), music: Some(\"钢琴曲\"), execute: true, confirm_publish: true, headed: true })",
        ),
        (
            "xhs-skill-upload",
            "Err(MissingValue(\"xhs-skill-upload <skill-dir-or-zip> [--name <name>] [--skill-id <id>] [--intro <text>] [--details <text>|--details-file <file>] [--version <ver>] [--tag <tag> ...] [--execute] [--headed] [--temporary-profile]\"))",
        ),
        (
            "xhs-skill-upload ./my-skill",
            "Ok(XhsSkillUpload { source: \"./my-skill\", name: None, skill_id: None, intro: None, details: None, details_file: None, version: None, tags: [], execute: false, headed: false, temporary_profile: false })",
        ),
        (
            "xhs-skill-upload ./my-skill --tag 编程开发 --tag 效率工具 --execute --headed --temporary-profile",
            "Ok(XhsSkillUpload { source: \"./my-skill\", name: None, skill_id: None, intro: None, details: None, details_file: None, version: None, tags: [\"编程开发\", \"效率工具\"], execute: true, headed: true, temporary_profile: true })",
        ),
        (
            "xhs-skill-upload --name 测试 --skill-id my-skill --version 1.0.0 --intro 简介 --details 介绍 ./my-skill.zip",
            "Ok(XhsSkillUpload { source: \"./my-skill.zip\", name: Some(\"测试\"), skill_id: Some(\"my-skill\"), intro: Some(\"简介\"), details: Some(\"介绍\"), details_file: None, version: Some(\"1.0.0\"), tags: [], execute: false, headed: false, temporary_profile: false })",
        ),
        (
            "xhs-skill-upload ./my-skill --details-file notes.md",
            "Ok(XhsSkillUpload { source: \"./my-skill\", name: None, skill_id: None, intro: None, details: None, details_file: Some(\"notes.md\"), version: None, tags: [], execute: false, headed: false, temporary_profile: false })",
        ),
        (
            "xhs-skill-upload ./my-skill --details a --details-file b.md",
            "Err(UnknownOption(\"--details conflicts with --details-file\"))",
        ),
        (
            "xhs-skill-upload ./my-skill --name a --name b",
            "Err(UnknownOption(\"--name (repeated)\"))",
        ),
        (
            "xhs-skill-upload ./my-skill --tag",
            "Err(MissingValue(\"--tag\"))",
        ),
        (
            "xhs-skill-upload ./my-skill --bogus",
            "Err(UnknownOption(\"--bogus\"))",
        ),
        (
            "xhs-skill-upload ./my-skill extra",
            "Err(UnknownCommand(\"extra\"))",
        ),
        (
            "radar",
            "Err(MissingValue(\"radar <add|list|import|analyze|suggest|scrape|velocity|lowfans|digest>\"))",
        ),
        ("radar bogus", "Err(UnknownCommand(\"radar bogus\"))"),
        (
            "feedback",
            "Err(MissingValue(\"feedback <add|list|report|brief|sync-xhs|lesson>\"))",
        ),
        ("feedback bogus", "Err(UnknownCommand(\"feedback bogus\"))"),
        (
            "feedback add",
            "Err(MissingValue(\"feedback add <article.md> --platform <id> --views/--likes/--comments ...\"))",
        ),
        (
            "feedback add a.md --platform xhs --views 1200 --likes 30",
            "Ok(Feedback(Add(FeedbackDraft { article: \"a.md\", platform: Xhs, url: None, views: Some(1200), likes: Some(30), comments: None, collects: None, shares: None, note: \"\" })))",
        ),
        (
            "feedback add a.md --platform xhs",
            "Err(MissingValue(\"at least one of --views / --likes / --comments / --collects / --shares\"))",
        ),
        (
            "feedback add a.md --platform myspace --views 1",
            "Err(UnknownOption(\"--platform myspace\"))",
        ),
        (
            "feedback add a.md --platform xhs --views abc",
            "Err(InvalidNumber { flag: \"--views\", value: \"abc\" })",
        ),
        (
            "feedback list",
            "Ok(Feedback(List { platform: None, slug: None, limit: 20 }))",
        ),
        (
            "feedback list --platform bili --slug demo --limit 5",
            "Ok(Feedback(List { platform: Some(Bili), slug: Some(\"demo\"), limit: 5 }))",
        ),
        (
            "feedback list --limit 0",
            "Err(MissingValue(\"--limit 至少为 1\"))",
        ),
        ("feedback list --typo", "Err(UnknownOption(\"--typo\"))"),
        (
            "feedback list --platform xhs --platform bili",
            "Err(UnknownOption(\"--platform (repeated)\"))",
        ),
        (
            "feedback list --platform --slug a",
            "Err(MissingValue(\"--platform\"))",
        ),
        (
            "feedback report --platform wechat --top 3",
            "Ok(Feedback(Report { platform: Some(Wechat), top: 3, window: None }))",
        ),
        (
            "feedback report --platform wechat --top 3 --window 7d",
            "Ok(Feedback(Report { platform: Some(Wechat), top: 3, window: Some(Days7) }))",
        ),
        (
            "feedback report stray.md",
            "Err(UnknownCommand(\"stray.md\"))",
        ),
        (
            "feedback brief a.md --platform xhs",
            "Ok(Feedback(Brief { article: \"a.md\", platform: Some(Xhs) }))",
        ),
        (
            "feedback sync-xhs report.json",
            "Ok(Feedback(SyncXhs { report: \"report.json\", apply: false, match_title: false }))",
        ),
        (
            "feedback sync-xhs report.json --apply --match-title",
            "Ok(Feedback(SyncXhs { report: \"report.json\", apply: true, match_title: true }))",
        ),
        (
            "feedback sync-xhs",
            "Err(MissingValue(\"feedback sync-xhs <report.json>\"))",
        ),
        (
            "feedback lesson",
            "Err(MissingValue(\"feedback lesson <add|list>\"))",
        ),
        (
            "feedback lesson add --platform douyin --changed a --why b --outcome c --next d",
            "Ok(Feedback(LessonAdd(LessonDraft { article: None, platform: Some(Douyin), changed: \"a\", why: \"b\", why_kind: None, outcome: \"c\", next_rule: \"d\" })))",
        ),
        (
            "feedback lesson add --changed a --why b --outcome c",
            "Err(MissingValue(\"--next\"))",
        ),
        (
            "feedback lesson list --platform douyin --limit 3",
            "Ok(Feedback(LessonList { platform: Some(Douyin), slug: None, limit: 3 }))",
        ),
        ("wiki", "Err(MissingValue(\"wiki <import>\"))"),
        ("wiki bogus", "Err(UnknownCommand(\"wiki bogus\"))"),
        (
            "bili",
            "Err(MissingValue(\"bili <login|search|popular|view|subtitle|whoami|stat|submit|images|article>\"))",
        ),
        ("bili bogus", "Err(UnknownCommand(\"bili bogus\"))"),
        ("intake", "Err(MissingValue(\"intake <source> <file>\"))"),
        ("intake bogus", "Err(UnknownCommand(\"intake bogus\"))"),
        (
            "intake video",
            "Err(MissingValue(\"intake video <url> [--vault <dir>] [--draft]\"))",
        ),
        (
            "intake photos",
            "Err(MissingValue(\"intake photos <file-or-dir> [more files or dirs]\"))",
        ),
        (
            "intake feishu",
            "Err(MissingValue(\"intake feishu <file> | --latest | --query <kw> | --minute-token <t>\"))",
        ),
        ("capabilities", "Ok(Capabilities)"),
        ("capabilities x", "Err(UnknownCommand(\"x\"))"),
        ("mcp-config", "Ok(McpConfig { client: Generic, bin: None })"),
        (
            "mcp-config --client claude",
            "Ok(McpConfig { client: Claude, bin: None })",
        ),
        (
            "mcp-config --client cursor --bin /tmp/moonpub-mcp",
            "Ok(McpConfig { client: Cursor, bin: Some(\"/tmp/moonpub-mcp\") })",
        ),
        (
            "mcp-config --client vscode",
            "Err(UnknownOption(\"--client vscode\"))",
        ),
        (
            "mcp-config --client claude --client cursor",
            "Err(UnknownOption(\"--client (repeated)\"))",
        ),
        ("mcp-config x", "Err(UnknownCommand(\"x\"))"),
        ("version", "Ok(Version)"),
        ("version x", "Err(UnknownCommand(\"x\"))"),
        ("help", "Ok(Help { topic: None })"),
        ("help cover", "Ok(Help { topic: Some(\"cover\") })"),
        ("help cover extra", "Err(UnknownCommand(\"extra\"))"),
        (
            "cover a.md --style a --style b",
            "Ok(Cover { article: \"a.md\", style: Some(\"b\"), screenshot: false, square: false })",
        ),
        (
            "cover-gallery a.md --out o1 --out o2",
            "Ok(CoverGallery { article: \"a.md\", out: Some(\"o2\"), styles: None, cols: None })",
        ),
        (
            "cover-safe-zone a.md --out o1 --out o2",
            "Ok(CoverSafeZone { article: \"a.md\", out: Some(\"o2\") })",
        ),
        (
            "render a.md --author A --author B",
            "Ok(Render { article: \"a.md\", author: Some(\"B\"), thumb_media_id: None, humanize: false })",
        ),
        (
            "publish a.md --target x --target y",
            "Ok(Publish { article: \"a.md\", target: \"y\", auto_render: false, temporary_profile: false })",
        ),
        (
            "publish --target wx",
            "Err(MissingValue(\"publish <article.md>\"))",
        ),
        (
            "memoir dir --name a --name b",
            "Ok(Memoir { dir: \"dir\", name: \"b\", out: None })",
        ),
        (
            "update-draft a.md --media-id m1 --media-id m2",
            "Ok(UpdateDraft { article: \"a.md\", media_id: Some(\"m2\") })",
        ),
        (
            "export a.md --target a --target b",
            "Ok(Export { article: \"a.md\", target: Some(\"b\") })",
        ),
        (
            "ship a.md --style a --style b",
            "Ok(Ship { article: \"a.md\", style: Some(\"b\") })",
        ),
        (
            "configure --title a --title b",
            "Ok(Configure { steps: [], headed: false, temporary_profile: false, evidence_dir: None, title: Some(\"b\") })",
        ),
        (
            "test-yulan --title a --title b",
            "Ok(TestYulan { headed: false, temporary_profile: false, title: Some(\"b\"), to_wxname: None, tupian: false, collection: None, output: None, appmsgid: None })",
        ),
        (
            "preflight a.md --strict --strict",
            "Ok(Preflight { article: \"a.md\", strict: true, links: false })",
        ),
        (
            "cards a.md --png --png",
            "Ok(Cards { article: \"a.md\", png: true, style: None })",
        ),
        ("cover extra --bogus", "Err(UnknownOption(\"--bogus\"))"),
        ("cover extra1 extra2", "Err(UnknownCommand(\"extra2\"))"),
        ("health --strict a b", "Err(UnknownCommand(\"b\"))"),
        (
            "configure yuanzhuang --bogus yuanzhuang",
            "Err(UnknownOption(\"--bogus\"))",
        ),
        (
            "xhs-package src --out o --out",
            "Err(MissingValue(\"--out\"))",
        ),
        (
            "xhs-package src --cards a --cards",
            "Err(MissingValue(\"--cards\"))",
        ),
        (
            "xhs-package src --out o --allow-terms a --allow-terms",
            "Err(MissingValue(\"--allow-terms\"))",
        ),
        (
            "intake feishu doc.md --draft --preview --push",
            "Err(MissingValue(\"intake feishu --push conflicts with --preview\"))",
        ),
        (
            "intake feishu --latest --draft",
            "Ok(IntakeFeishu { source: Latest, draft: true, preview: PreviewOptions { enabled: false, open: false }, auto_push: false })",
        ),
        (
            "intake feishu doc.md --preview",
            "Err(MissingValue(\"intake feishu --preview requires --draft\"))",
        ),
        (
            "intake feishu doc.md --draft --no-open",
            "Err(MissingValue(\"intake feishu --no-open requires --preview\"))",
        ),
        (
            "intake feishu doc.md --draft --preview --no-open --push",
            "Err(MissingValue(\"intake feishu --push conflicts with --preview\"))",
        ),
        (
            "intake feishu doc.md --bogus",
            "Err(UnknownOption(\"--bogus\"))",
        ),
        (
            "intake feishu doc.md extra",
            "Err(MissingValue(\"intake feishu <file> | --latest | --query <kw> | --minute-token <t>\"))",
        ),
        (
            "intake photos a.jpg --analyze-images --draft",
            "Ok(IntakePhotos { inputs: [\"a.jpg\"], analyze_images: true, draft: true, preview: PreviewOptions { enabled: false, open: false }, auto_push: false })",
        ),
        (
            "intake photos a.jpg --draft --preview",
            "Ok(IntakePhotos { inputs: [\"a.jpg\"], analyze_images: false, draft: true, preview: PreviewOptions { enabled: true, open: true }, auto_push: false })",
        ),
        (
            "intake photos a.jpg --bogus",
            "Err(UnknownOption(\"--bogus\"))",
        ),
        (
            "intake video https://x.test --draft --vault /tmp/v",
            "Ok(IntakeVideo { url: \"https://x.test\", vault: Some(\"/tmp/v\"), draft: true })",
        ),
        (
            "xhs-publish pkg --note n01 --note n01 --all",
            "Err(UnknownOption(\"--note (repeated)\"))",
        ),
        ("bogus", "Err(UnknownCommand(\"bogus\"))"),
        (
            "channels-package",
            "Err(MissingValue(\"channels-package <video.mp4> --out <dir> [--copy-file note.txt] [--allow-terms a|b] [--ai]\"))",
        ),
        (
            "channels-package v.mp4",
            "Err(MissingValue(\"channels-package 需要 --out <dir>\"))",
        ),
        (
            "channels-package v.mp4 --out d",
            "Ok(ChannelsPackage { video: \"v.mp4\", out: \"d\", copy_file: None, allow_terms: None, ai_generated: false })",
        ),
        (
            "channels-package v.mp4 --out d --copy-file c.txt --allow-terms a|b",
            "Ok(ChannelsPackage { video: \"v.mp4\", out: \"d\", copy_file: Some(\"c.txt\"), allow_terms: Some(\"a|b\"), ai_generated: false })",
        ),
        (
            "channels-package v.mp4 --out d --ai",
            "Ok(ChannelsPackage { video: \"v.mp4\", out: \"d\", copy_file: None, allow_terms: None, ai_generated: true })",
        ),
        (
            "channels-package v.mp4 --out d1 --out d2",
            "Err(UnknownOption(\"--out (repeated)\"))",
        ),
        (
            "channels-package v.mp4 --out d --copy-file",
            "Err(MissingValue(\"--copy-file\"))",
        ),
        (
            "channels-package v.mp4 --out d --bogus",
            "Err(UnknownOption(\"--bogus\"))",
        ),
        (
            "channels-package v.mp4 --out d extra",
            "Err(UnknownCommand(\"extra\"))",
        ),
        (
            "channels-package --out d v.mp4",
            "Ok(ChannelsPackage { video: \"v.mp4\", out: \"d\", copy_file: None, allow_terms: None, ai_generated: false })",
        ),
        (
            "channels-package v.mp4 --allow-terms a --allow-terms b",
            "Err(MissingValue(\"channels-package 需要 --out <dir>\"))",
        ),
        (
            "channels-package v.mp4 --out",
            "Err(MissingValue(\"--out\"))",
        ),
        (
            "channels-image-post",
            "Err(MissingValue(\"channels-image-post <images-dir> --out <dir> [--copy-file note.txt] [--title-file title.txt] [--allow-terms a|b] [--ai]\"))",
        ),
        (
            "channels-image-post imgs --out d",
            "Ok(ChannelsImagePost { images_dir: \"imgs\", out: \"d\", copy_file: None, title_file: None, allow_terms: None, ai_generated: false })",
        ),
        (
            "channels-image-post imgs --out d --copy-file c.txt --title-file t.txt --allow-terms a|b",
            "Ok(ChannelsImagePost { images_dir: \"imgs\", out: \"d\", copy_file: Some(\"c.txt\"), title_file: Some(\"t.txt\"), allow_terms: Some(\"a|b\"), ai_generated: false })",
        ),
        (
            "channels-image-post imgs --out d --ai",
            "Ok(ChannelsImagePost { images_dir: \"imgs\", out: \"d\", copy_file: None, title_file: None, allow_terms: None, ai_generated: true })",
        ),
        (
            "channels-image-post imgs --out d1 --out d2",
            "Err(UnknownOption(\"--out (repeated)\"))",
        ),
        (
            "channels-image-post imgs --title-file a.txt --title-file b.txt",
            "Err(MissingValue(\"channels-image-post 需要 --out <dir>\"))",
        ),
        (
            "channels-image-post imgs --allow-terms a --allow-terms b",
            "Err(MissingValue(\"channels-image-post 需要 --out <dir>\"))",
        ),
        (
            "channels-image-post imgs --out d --copy-file",
            "Err(MissingValue(\"--copy-file\"))",
        ),
        (
            "channels-image-post imgs --out d --bogus",
            "Err(UnknownOption(\"--bogus\"))",
        ),
        (
            "channels-image-post imgs --out d extra",
            "Err(UnknownCommand(\"extra\"))",
        ),
        (
            "channels-image-post --out d imgs",
            "Ok(ChannelsImagePost { images_dir: \"imgs\", out: \"d\", copy_file: None, title_file: None, allow_terms: None, ai_generated: false })",
        ),
        (
            "channels-image-post imgs --out",
            "Err(MissingValue(\"--out\"))",
        ),
        (
            "channels-doctor",
            "Ok(ChannelsHealth { headed: false, temporary_profile: false })",
        ),
        (
            "channels-doctor --headed",
            "Ok(ChannelsHealth { headed: true, temporary_profile: false })",
        ),
        (
            "channels-doctor --temporary-profile",
            "Ok(ChannelsHealth { headed: false, temporary_profile: true })",
        ),
        (
            "channels-doctor --headed --temporary-profile",
            "Ok(ChannelsHealth { headed: true, temporary_profile: true })",
        ),
        ("channels-doctor --bogus", "Err(UnknownOption(\"--bogus\"))"),
        ("channels-doctor x", "Err(UnknownCommand(\"x\"))"),
        (
            "kuaishou-package",
            "Err(MissingValue(\"kuaishou-package <assets-dir> --out <dir> [--title 标题] [--caption-file note.txt] [--tags a|b] [--max-images N] [--ai]\"))",
        ),
        (
            "kuaishou-package a --out d",
            "Ok(KuaishouPackage { src: \"a\", out: \"d\", title: None, caption_file: None, tags: None, max_images: 18, ai_generated: false })",
        ),
        (
            "kuaishou-package a --out d --title 标题 --caption-file n.txt --tags x|y --max-images 9 --ai",
            "Ok(KuaishouPackage { src: \"a\", out: \"d\", title: Some(\"标题\"), caption_file: Some(\"n.txt\"), tags: Some(\"x|y\"), max_images: 9, ai_generated: true })",
        ),
        (
            "kuaishou-package a --out d1 --out d2",
            "Err(UnknownOption(\"--out (repeated)\"))",
        ),
        (
            "kuaishou-package a --out d --title x --title y",
            "Ok(KuaishouPackage { src: \"a\", out: \"d\", title: Some(\"y\"), caption_file: None, tags: None, max_images: 18, ai_generated: false })",
        ),
        (
            "kuaishou-package a --out d --tags a --tags b",
            "Ok(KuaishouPackage { src: \"a\", out: \"d\", title: None, caption_file: None, tags: Some(\"b\"), max_images: 18, ai_generated: false })",
        ),
        (
            "kuaishou-package a --out d --max-images abc",
            "Err(MissingValue(\"--max-images 必须是 1..=18 的整数\"))",
        ),
        (
            "kuaishou-package a --out d --max-images",
            "Err(MissingValue(\"--max-images\"))",
        ),
        (
            "kuaishou-package a --out d --ai --ai",
            "Ok(KuaishouPackage { src: \"a\", out: \"d\", title: None, caption_file: None, tags: None, max_images: 18, ai_generated: true })",
        ),
        (
            "kuaishou-package a --out d --bogus",
            "Err(UnknownOption(\"--bogus\"))",
        ),
        (
            "kuaishou-package a --out d extra",
            "Err(UnknownCommand(\"extra\"))",
        ),
        (
            "kuaishou-package --out d a",
            "Ok(KuaishouPackage { src: \"a\", out: \"d\", title: None, caption_file: None, tags: None, max_images: 18, ai_generated: false })",
        ),
        (
            "kuaishou-package a --ai --out d",
            "Ok(KuaishouPackage { src: \"a\", out: \"d\", title: None, caption_file: None, tags: None, max_images: 18, ai_generated: true })",
        ),
        (
            "kuaishou-publish",
            "Err(MissingValue(\"kuaishou-publish <package-dir> [--execute] [--confirm-publish] [--probe] [--headed] [--article <article.md>] [--music <关键词|auto|none>] [--hotspot <关键词|auto|none>] [--declare <声明>]\"))",
        ),
        (
            "kuaishou-publish pkg",
            "Ok(KuaishouPublish { package: \"pkg\", article: None, execute: false, confirm_publish: false, probe: false, headed: false, music: None, hotspot: None, declare: None })",
        ),
        (
            "kuaishou-publish pkg --execute",
            "Ok(KuaishouPublish { package: \"pkg\", article: None, execute: true, confirm_publish: false, probe: false, headed: false, music: None, hotspot: None, declare: None })",
        ),
        (
            "kuaishou-publish pkg --execute --headed",
            "Ok(KuaishouPublish { package: \"pkg\", article: None, execute: true, confirm_publish: false, probe: false, headed: true, music: None, hotspot: None, declare: None })",
        ),
        (
            "kuaishou-publish pkg --probe",
            "Ok(KuaishouPublish { package: \"pkg\", article: None, execute: false, confirm_publish: false, probe: true, headed: false, music: None, hotspot: None, declare: None })",
        ),
        (
            "kuaishou-publish pkg --execute --confirm-publish",
            "Ok(KuaishouPublish { package: \"pkg\", article: None, execute: true, confirm_publish: true, probe: false, headed: false, music: None, hotspot: None, declare: None })",
        ),
        (
            "kuaishou-publish pkg --confirm-publish",
            "Err(MissingValue(\"--confirm-publish 需要同时给 --execute\"))",
        ),
        (
            "kuaishou-publish pkg --execute --article a.md",
            "Ok(KuaishouPublish { package: \"pkg\", article: Some(\"a.md\"), execute: true, confirm_publish: false, probe: false, headed: false, music: None, hotspot: None, declare: None })",
        ),
        (
            "kuaishou-publish pkg --music 轻快 --hotspot 读书 --declare 个人观点",
            "Ok(KuaishouPublish { package: \"pkg\", article: None, execute: false, confirm_publish: false, probe: false, headed: false, music: Some(\"轻快\"), hotspot: Some(\"读书\"), declare: Some(\"个人观点\") })",
        ),
        (
            "kuaishou-publish pkg --music none --hotspot off",
            "Ok(KuaishouPublish { package: \"pkg\", article: None, execute: false, confirm_publish: false, probe: false, headed: false, music: Some(\"none\"), hotspot: Some(\"off\"), declare: None })",
        ),
        (
            "kuaishou-publish deps/pkg --article a --article b",
            "Err(UnknownOption(\"--article (repeated)\"))",
        ),
        (
            "kuaishou-publish pkg --music a --music b",
            "Err(UnknownOption(\"--music (repeated)\"))",
        ),
        (
            "kuaishou-publish pkg --hotspot a --hotspot b",
            "Err(UnknownOption(\"--hotspot (repeated)\"))",
        ),
        (
            "kuaishou-publish pkg --declare a --declare b",
            "Err(UnknownOption(\"--declare (repeated)\"))",
        ),
        (
            "kuaishou-publish pkg --article",
            "Err(MissingValue(\"--article\"))",
        ),
        (
            "kuaishou-publish pkg --music",
            "Err(MissingValue(\"--music\"))",
        ),
        (
            "kuaishou-publish pkg --hotspot",
            "Err(MissingValue(\"--hotspot\"))",
        ),
        (
            "kuaishou-publish pkg --declare",
            "Err(MissingValue(\"--declare\"))",
        ),
        (
            "kuaishou-publish pkg --bogus",
            "Err(UnknownOption(\"--bogus\"))",
        ),
        (
            "kuaishou-publish pkg extra",
            "Err(UnknownCommand(\"extra\"))",
        ),
        (
            "kuaishou-publish --probe pkg",
            "Ok(KuaishouPublish { package: \"pkg\", article: None, execute: false, confirm_publish: false, probe: true, headed: false, music: None, hotspot: None, declare: None })",
        ),
        (
            "kuaishou-publish --article a.md pkg --execute",
            "Ok(KuaishouPublish { package: \"pkg\", article: Some(\"a.md\"), execute: true, confirm_publish: false, probe: false, headed: false, music: None, hotspot: None, declare: None })",
        ),
        (
            "kuaishou-publish --declare 个人观点 pkg --execute",
            "Ok(KuaishouPublish { package: \"pkg\", article: None, execute: true, confirm_publish: false, probe: false, headed: false, music: None, hotspot: None, declare: Some(\"个人观点\") })",
        ),
        (
            "channels-publish",
            "Err(MissingValue(\"channels-publish 需要 --probe 或 <package-dir>（可加 --execute 真发）\"))",
        ),
        (
            "channels-publish --probe",
            "Ok(ChannelsPublishProbe { headed: false, temporary_profile: false })",
        ),
        (
            "channels-publish --probe --headed --temporary-profile",
            "Ok(ChannelsPublishProbe { headed: true, temporary_profile: true })",
        ),
        (
            "channels-publish --headed --probe",
            "Ok(ChannelsPublishProbe { headed: true, temporary_profile: false })",
        ),
        (
            "channels-publish --probe --probe",
            "Ok(ChannelsPublishProbe { headed: false, temporary_profile: false })",
        ),
        (
            "channels-publish --probe --bogus",
            "Err(UnknownOption(\"--bogus\"))",
        ),
        (
            "channels-publish extra",
            "Ok(ChannelsPublish { package: \"extra\" })",
        ),
        (
            "channels-publish --execute",
            "Err(MissingValue(\"channels-publish --execute 需要 <package-dir>\"))",
        ),
        (
            "channels-publish pkg --execute",
            "Ok(ChannelsPublishExecute { package: \"pkg\", article: None, headed: false, temporary_profile: false })",
        ),
        (
            "channels-publish pkg --execute --headed --temporary-profile",
            "Ok(ChannelsPublishExecute { package: \"pkg\", article: None, headed: true, temporary_profile: true })",
        ),
        (
            "channels-publish --probe --execute",
            "Err(UnknownCommand(\"channels-publish --probe 不接受包目录或 --execute\"))",
        ),
        (
            "channels-publish --temporary-profile",
            "Err(MissingValue(\"channels-publish 的 --headed/--temporary-profile 只用于 --probe 或 --execute\"))",
        ),
        (
            "channels-publish pkg --headed",
            "Err(UnknownCommand(\"channels-publish <package-dir> 的浏览器 flag 只用于 --execute\"))",
        ),
        (
            "channels-publish --probe pkg",
            "Err(UnknownCommand(\"channels-publish --probe 不接受包目录或 --execute\"))",
        ),
        (
            "channels-publish p1 p2",
            "Err(UnknownCommand(\"channels-publish 只接受一个包目录\"))",
        ),
        (
            "twitter-publish",
            "Err(MissingValue(\"twitter-publish [<media>...] [--text <text> | --text-file <file>] [--execute] [--probe] [--headed] [--article <article.md>]\"))",
        ),
        (
            "twitter-publish --execute",
            "Err(MissingValue(\"twitter-publish [<media>...] [--text <text> | --text-file <file>] [--execute] [--probe] [--headed] [--article <article.md>]\"))",
        ),
        (
            "twitter-publish --article a.md",
            "Err(MissingValue(\"twitter-publish [<media>...] [--text <text> | --text-file <file>] [--execute] [--probe] [--headed] [--article <article.md>]\"))",
        ),
        (
            "twitter-publish --text hi",
            "Ok(TwitterPublish { media: [], text: Some(\"hi\"), text_file: None, execute: false, probe: false, headed: false, article: None })",
        ),
        (
            "twitter-publish --text hi a.png",
            "Ok(TwitterPublish { media: [\"a.png\"], text: Some(\"hi\"), text_file: None, execute: false, probe: false, headed: false, article: None })",
        ),
        (
            "twitter-publish a.png b.png --text hi",
            "Ok(TwitterPublish { media: [\"a.png\", \"b.png\"], text: Some(\"hi\"), text_file: None, execute: false, probe: false, headed: false, article: None })",
        ),
        (
            "twitter-publish clip.mp4 --text-file t.txt --execute --article a.md",
            "Ok(TwitterPublish { media: [\"clip.mp4\"], text: None, text_file: Some(\"t.txt\"), execute: true, probe: false, headed: false, article: Some(\"a.md\") })",
        ),
        (
            "twitter-publish a.png --probe",
            "Ok(TwitterPublish { media: [\"a.png\"], text: None, text_file: None, execute: false, probe: true, headed: false, article: None })",
        ),
        (
            "twitter-publish a.png --probe --headed",
            "Ok(TwitterPublish { media: [\"a.png\"], text: None, text_file: None, execute: false, probe: true, headed: true, article: None })",
        ),
        (
            "twitter-publish --text a --text-file b",
            "Err(MissingValue(\"--text 与 --text-file 只能给一个\"))",
        ),
        (
            "twitter-publish --probe --execute",
            "Err(MissingValue(\"--probe 只读诊断不能与 --execute 同时使用\"))",
        ),
        ("twitter-publish --text", "Err(MissingValue(\"--text\"))"),
        (
            "twitter-publish --text --probe",
            "Err(MissingValue(\"--text\"))",
        ),
        (
            "twitter-publish --text-file",
            "Err(MissingValue(\"--text-file\"))",
        ),
        (
            "twitter-publish --article",
            "Err(MissingValue(\"--article\"))",
        ),
        ("twitter-publish --bogus", "Err(UnknownOption(\"--bogus\"))"),
        (
            "twitter-publish --text a --text b",
            "Err(UnknownOption(\"--text (repeated)\"))",
        ),
        (
            "twitter-publish --text-file a --text-file b",
            "Err(UnknownOption(\"--text-file (repeated)\"))",
        ),
        (
            "twitter-publish --article a.md --article b.md",
            "Err(UnknownOption(\"--article (repeated)\"))",
        ),
    ];

    /// 把一行 argv 交给 `parse_command`，连错误一起返回成可比较的字符串。
    ///
    /// 直接调 `parse_command` 而不是 `Options::parse`：后者会去解析配置文件和环境变量，
    /// 结果依赖当前工作目录，基准表就成了本机快照。
    fn golden_line(line: &str) -> String {
        let owned: Vec<String> = line.split(' ').map(str::to_owned).collect();
        match parse_command(&owned[0], &owned, Path::new("/tmp/articles")) {
            Ok(command) => format!("Ok({command:?})"),
            Err(err) => format!("Err({err:?})"),
        }
    }

    #[test]
    fn publish_all_explain_defaults_false_and_flag_turns_it_on() {
        let base = ["publish-all", "demo.md", "--execute"];
        let owned: Vec<String> = base.iter().map(|s| (*s).to_owned()).collect();
        let Command::PublishAll(args) =
            parse_command(&owned[0], &owned, Path::new("/tmp/articles")).unwrap()
        else {
            panic!("expected PublishAll");
        };
        assert!(!args.explain);
        assert!(args.execute);

        let mut with_flag = owned.clone();
        with_flag.push("--explain".to_owned());
        let Command::PublishAll(args) =
            parse_command(&with_flag[0], &with_flag, Path::new("/tmp/articles")).unwrap()
        else {
            panic!("expected PublishAll");
        };
        assert!(args.explain);
        assert!(args.execute);
    }

    #[test]
    fn publish_all_douyin_confirm_publish_defaults_false_and_flag_turns_it_on() {
        let base = [
            "publish-all",
            "demo.md",
            "--execute",
            "--douyin-package",
            "/tmp/pkg",
        ];
        let owned: Vec<String> = base.iter().map(|s| (*s).to_owned()).collect();
        let Command::PublishAll(args) =
            parse_command(&owned[0], &owned, Path::new("/tmp/articles")).unwrap()
        else {
            panic!("expected PublishAll");
        };
        assert!(!args.douyin_confirm_publish);
        assert!(args.execute);

        let mut with_flag = owned.clone();
        with_flag.push("--douyin-confirm-publish".to_owned());
        let Command::PublishAll(args) =
            parse_command(&with_flag[0], &with_flag, Path::new("/tmp/articles")).unwrap()
        else {
            panic!("expected PublishAll");
        };
        assert!(args.douyin_confirm_publish);
        assert_eq!(args.douyin_package, Some(PathBuf::from("/tmp/pkg")));
    }

    #[test]
    fn publish_all_kuaishou_confirm_publish_defaults_false_and_flag_turns_it_on() {
        let base = [
            "publish-all",
            "demo.md",
            "--execute",
            "--kuaishou-package",
            "/tmp/pkg",
        ];
        let owned: Vec<String> = base.iter().map(|s| (*s).to_owned()).collect();
        let Command::PublishAll(args) =
            parse_command(&owned[0], &owned, Path::new("/tmp/articles")).unwrap()
        else {
            panic!("expected PublishAll");
        };
        assert!(!args.kuaishou_confirm_publish);
        assert!(args.execute);

        let mut with_flag = owned.clone();
        with_flag.push("--kuaishou-confirm-publish".to_owned());
        let Command::PublishAll(args) =
            parse_command(&with_flag[0], &with_flag, Path::new("/tmp/articles")).unwrap()
        else {
            panic!("expected PublishAll");
        };
        assert!(args.kuaishou_confirm_publish);
        assert!(!args.douyin_confirm_publish);
        assert_eq!(args.kuaishou_package, Some(PathBuf::from("/tmp/pkg")));
    }

    #[test]
    fn publish_all_material_longform_article_and_twitter_flags_parse() {
        let owned = argv(
            "publish-all",
            &[
                "demo.md",
                "--material",
                "/tmp/pkg",
                "--xhs-longform",
                "--douyin-article",
                "--twitter-media",
                "/tmp/a.png",
                "--twitter-media",
                "/tmp/b.png",
                "--twitter-text",
                "hello",
            ],
        );
        let Command::PublishAll(args) =
            parse_command(&owned[0], &owned, Path::new("/tmp/articles")).unwrap()
        else {
            panic!("expected PublishAll");
        };
        assert_eq!(args.material, Some(PathBuf::from("/tmp/pkg")));
        assert!(args.xhs_longform);
        assert!(args.douyin_article);
        assert_eq!(
            args.twitter_media,
            vec![PathBuf::from("/tmp/a.png"), PathBuf::from("/tmp/b.png")]
        );
        assert_eq!(args.twitter_text.as_deref(), Some("hello"));
        assert!(args.twitter_text_file.is_none());

        let file = argv(
            "publish-all",
            &["demo.md", "--twitter-text-file", "/tmp/copy.txt"],
        );
        let Command::PublishAll(args) =
            parse_command(&file[0], &file, Path::new("/tmp/articles")).unwrap()
        else {
            panic!("expected PublishAll");
        };
        assert_eq!(args.twitter_text_file, Some(PathBuf::from("/tmp/copy.txt")));
        assert!(args.twitter_text.is_none());

        let defaults = argv("publish-all", &["demo.md"]);
        let Command::PublishAll(args) =
            parse_command(&defaults[0], &defaults, Path::new("/tmp/articles")).unwrap()
        else {
            panic!("expected PublishAll");
        };
        assert!(args.material.is_none());
        assert!(!args.xhs_longform);
        assert!(!args.douyin_article);
        assert!(args.twitter_media.is_empty());
        assert!(args.twitter_text.is_none());
        assert!(args.twitter_text_file.is_none());
    }

    #[test]
    fn publish_all_rejects_conflicting_lane_and_text_flags() {
        let parse = |parts: &[&str]| {
            let owned = argv("publish-all", parts);
            parse_command(&owned[0], &owned, Path::new("/tmp/articles"))
        };
        let err = parse(&["demo.md", "--xhs-longform", "--xhs-package", "/tmp/pkg"]).unwrap_err();
        assert!(
            matches!(&err, AppError::UnknownOption(message) if message.contains("--xhs-longform") && message.contains("--xhs-package")),
            "{err:?}"
        );
        let err = parse(&[
            "demo.md",
            "--douyin-article",
            "--douyin-package",
            "/tmp/pkg",
        ])
        .unwrap_err();
        assert!(
            matches!(&err, AppError::UnknownOption(message) if message.contains("--douyin-article") && message.contains("--douyin-package")),
            "{err:?}"
        );
        let err = parse(&[
            "demo.md",
            "--twitter-text",
            "hi",
            "--twitter-text-file",
            "/tmp/copy.txt",
        ])
        .unwrap_err();
        assert!(
            matches!(&err, AppError::MissingValue(message) if message.contains("--twitter-text") && message.contains("--twitter-text-file")),
            "{err:?}"
        );
    }

    #[test]
    fn package_all_defaults_and_flags_parse() {
        let base = ["package-all", "demo.md", "--out", "/tmp/pkg"];
        let owned: Vec<String> = base.iter().map(|s| (*s).to_owned()).collect();
        let Command::PackageAll(args) =
            parse_command(&owned[0], &owned, Path::new("/tmp/articles")).unwrap()
        else {
            panic!("expected PackageAll");
        };
        assert_eq!(args.article, PathBuf::from("demo.md"));
        assert_eq!(args.out, PathBuf::from("/tmp/pkg"));
        assert_eq!(args.max_images, 18);
        assert!(!args.ai_generated);
        assert!(args.platforms.is_empty());
        assert!(args.cards.is_none());
        assert!(args.publish_copy.is_none());
        assert!(args.title.is_none());
        assert!(args.douyin_title.is_none());
        assert!(args.copy_file.is_none());
        assert!(args.tags.is_none());
        assert!(args.allow_terms.is_none());
        assert!(args.music.is_none());

        let full = [
            "package-all",
            "demo.md",
            "--out",
            "/tmp/pkg",
            "--cards",
            "/tmp/demo.cards",
            "--publish-copy",
            "/tmp/demo.publish-copy.md",
            "--title",
            "总标题",
            "--douyin-title",
            "抖音标题",
            "--copy-file",
            "/tmp/copy.txt",
            "--tags",
            "工具|效率",
            "--platforms",
            "xhs, douyin, 小红书",
            "--allow-terms",
            "公众号",
            "--max-images",
            "24",
            "--music",
            "春节",
            "--ai",
        ];
        let owned: Vec<String> = full.iter().map(|s| (*s).to_owned()).collect();
        let Command::PackageAll(args) =
            parse_command(&owned[0], &owned, Path::new("/tmp/articles")).unwrap()
        else {
            panic!("expected PackageAll");
        };
        assert_eq!(args.cards, Some(PathBuf::from("/tmp/demo.cards")));
        assert_eq!(
            args.publish_copy,
            Some(PathBuf::from("/tmp/demo.publish-copy.md"))
        );
        assert_eq!(args.title.as_deref(), Some("总标题"));
        assert_eq!(args.douyin_title.as_deref(), Some("抖音标题"));
        assert_eq!(args.copy_file, Some(PathBuf::from("/tmp/copy.txt")));
        assert_eq!(args.tags.as_deref(), Some("工具|效率"));
        assert_eq!(
            args.platforms,
            vec![PackagePlatform::Xhs, PackagePlatform::Douyin]
        );
        assert_eq!(args.allow_terms.as_deref(), Some("公众号"));
        assert_eq!(args.max_images, 24);
        assert_eq!(args.music.as_deref(), Some("春节"));
        assert!(args.ai_generated);
    }

    #[test]
    fn package_all_flags_may_precede_the_article_and_json_is_stripped() {
        let owned = argv(
            "package-all",
            &["--out", "/tmp/pkg", "--tags", "a|b", "demo.md"],
        );
        let Command::PackageAll(args) =
            parse_command(&owned[0], &owned, Path::new("/tmp/articles")).unwrap()
        else {
            panic!("expected PackageAll");
        };
        assert_eq!(args.article, PathBuf::from("demo.md"));
        assert_eq!(args.out, PathBuf::from("/tmp/pkg"));
        assert_eq!(args.tags.as_deref(), Some("a|b"));

        let parsed = Options::parse(
            ["package-all", "demo.md", "--out", "/tmp/pkg", "--json"]
                .into_iter()
                .map(str::to_owned),
        )
        .unwrap();
        assert!(parsed.json);
        assert!(parsed.command.has_structured_json_output());
        assert!(matches!(parsed.command, Command::PackageAll(_)));
    }

    #[test]
    fn package_all_rejects_missing_out_bad_limits_and_unknown_platforms() {
        let parse = |parts: &[&str]| {
            let owned = argv("package-all", parts);
            parse_command(&owned[0], &owned, Path::new("/tmp/articles"))
        };
        let err = parse(&["demo.md"]).unwrap_err();
        assert!(
            matches!(&err, AppError::MissingValue(message) if *message == "package-all 需要 --out <dir>"),
            "{err:?}"
        );
        let err = parse(&["--out"]).unwrap_err();
        assert!(matches!(err, AppError::MissingValue("--out")), "{err:?}");
        for bad in ["0", "abc", "31"] {
            let err = parse(&["demo.md", "--out", "/tmp/pkg", "--max-images", bad]).unwrap_err();
            assert!(
                matches!(&err, AppError::MissingValue(message) if *message == "--max-images 必须是 1..=30 的整数"),
                "{bad}: {err:?}"
            );
        }
        for bad in ["wechat", "youtube", "tiktok", " , "] {
            let err = parse(&["demo.md", "--out", "/tmp/pkg", "--platforms", bad]).unwrap_err();
            assert!(matches!(err, AppError::UnknownOption(_)), "{bad}: {err:?}");
        }
        let err = parse(&["demo.md", "--out", "/tmp/pkg", "--out", "/tmp/other"]).unwrap_err();
        assert!(
            matches!(&err, AppError::UnknownOption(message) if message == "--out (repeated)"),
            "{err:?}"
        );
    }

    #[test]
    fn parse_command_golden_shapes() {
        // 基准条数和重复 argv 一起钉住：前者防止有人靠删行让门禁变绿，
        // 后者防止同一条 argv 出现两次却各自期望不同的结果（那等于没钉）。
        assert!(
            GOLDEN.len() >= 300,
            "基准表只剩 {} 条，低于 300 的下限：要缩小这张表必须先说明理由",
            GOLDEN.len()
        );
        let mut seen = std::collections::HashSet::new();
        for (line, _) in GOLDEN {
            assert!(seen.insert(line), "基准表里 argv 重复：{line}");
        }
        let bless = std::env::var("MOONPUB_CLI_GOLDEN").is_ok();
        let mut drift = Vec::new();
        for (line, want) in GOLDEN {
            let got = golden_line(line);
            if bless {
                println!("            ({line:?}, {got:?}),");
                continue;
            }
            if got != *want {
                drift.push(format!("{line}\n  期望: {want}\n  实际: {got}"));
            }
        }
        if bless {
            return;
        }
        assert!(
            drift.is_empty(),
            "{} 条 argv 的行为发生漂移：\n{}",
            drift.len(),
            drift.join("\n")
        );
    }

    #[test]
    fn parses_status_with_articles() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse([
            "--articles".to_owned(),
            "/tmp/articles".to_owned(),
            "status".to_owned(),
        ])?;

        assert_eq!(options.articles, PathBuf::from("/tmp/articles"));
        assert_eq!(options.command, Command::Status);
        Ok(())
    }

    #[test]
    fn parses_workspace_with_articles() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse([
            "--articles".to_owned(),
            "/tmp/articles".to_owned(),
            "workspace".to_owned(),
        ])?;

        assert_eq!(options.articles, PathBuf::from("/tmp/articles"));
        assert_eq!(options.command, Command::Workspace);
        Ok(())
    }

    #[test]
    fn parses_doctor_with_articles_and_json() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse([
            "--articles".to_owned(),
            "/tmp/articles".to_owned(),
            "--json".to_owned(),
            "doctor".to_owned(),
        ])?;

        assert_eq!(options.articles, PathBuf::from("/tmp/articles"));
        assert_eq!(options.command, Command::Doctor);
        assert!(options.json);
        Ok(())
    }

    #[test]
    fn parses_json_flag() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse([
            "--articles".to_owned(),
            "/tmp/articles".to_owned(),
            "--json".to_owned(),
            "status".to_owned(),
        ])?;

        assert!(options.json);
        Ok(())
    }

    /// Every listed name must really swallow a trailing `--json` instead of
    /// handing it to the subcommand arm as `unknown option`. `help` used to be
    /// missing from the list: `help render --json` silently returned prose and
    /// `help --json` reported "unknown command". A command that needs a
    /// positional still fails with `MissingValue` — that is the arm's business,
    /// not the flag's, so only `UnknownOption("--json")` is a failure here.
    #[test]
    fn trailing_json_is_stripped_for_every_machine_readable_command() {
        for name in crate::cli::SUBCOMMAND_JSON_COMMANDS {
            if let Err(err) = Options::parse([(*name).to_owned(), "--json".to_owned()]) {
                assert!(
                    !matches!(err, AppError::UnknownOption(ref flag) if flag == "--json"),
                    "`{name}` is listed as accepting a trailing --json but the parser rejected it: {err:?}"
                );
            }
        }
    }

    /// A help note that advertises `--json` must be answered by the parser,
    /// not by `unknown option: --json`. `cover-safe-zone`'s note promised "a
    /// structured verdict for agents" while the command rejected the trailing
    /// spelling, so the note was true only for the leading global form
    /// `moonpub --json <command>`.
    #[test]
    fn notes_that_advertise_json_accept_the_trailing_spelling() {
        for spec in crate::help::COMMANDS {
            if !spec.notes.iter().any(|note| note.contains("--json")) {
                continue;
            }
            assert!(
                crate::cli::supports_subcommand_json(spec.name),
                "`{}` advertises --json in its help notes but rejects the trailing spelling",
                spec.name
            );
        }
    }

    /// The notes-based guard cannot see a command whose notes never mention
    /// `--json`, so the pair that drifted is pinned here: both declare
    /// structured JSON output, so both must accept the trailing spelling.
    #[test]
    fn cover_commands_accept_the_trailing_json_spelling() -> Result<(), Box<dyn std::error::Error>>
    {
        for (name, args) in [
            ("cover-safe-zone", vec!["a.md", "--json"]),
            ("cover-gallery", vec!["a.md", "--json"]),
        ] {
            let options = Options::parse(argv(name, &args))?;
            assert!(options.json, "{name} dropped the trailing --json");
            assert!(
                options.command.has_structured_json_output(),
                "{name} must declare structured JSON output"
            );
        }
        Ok(())
    }

    /// `draft-audit` advertises `draft-audit/v1` via `--json`; the trailing
    /// spelling must work as well as `moonpub --json draft-audit`.
    #[test]
    fn draft_audit_accepts_trailing_json_spelling() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse(argv("draft-audit", &["a.md", "--json"]))?;
        assert!(options.json, "draft-audit dropped the trailing --json");
        assert_eq!(
            options.command,
            Command::DraftAudit {
                article: std::path::PathBuf::from("a.md")
            }
        );
        Ok(())
    }

    /// Bridge between the help registry and the parser: a command advertised by
    /// `moonpub help` must never be answered with "unknown command". Four fix
    /// PRs (#150/#155/#160/#177) patched one-off drift here; this test derives
    /// from the registry so the next rename/addition fails at once.
    #[test]
    fn every_registered_command_is_recognized_by_parser() {
        for spec in crate::help::COMMANDS {
            let args = [spec.name.to_owned()];
            let result = parse_command(spec.name, &args, std::path::Path::new("/tmp"));
            assert!(
                !matches!(result, Err(AppError::UnknownCommand(_))),
                "`{}` is in the help registry but the parser calls it unknown",
                spec.name
            );
        }
    }

    /// Reverse bridge: a name the parser strips `--json` for must itself be a
    /// registered command. A typo in the list would silently disable `--json`
    /// for a real command while the strip test above stayed green.
    #[test]
    fn every_json_capable_name_is_a_registered_command() {
        for name in crate::cli::SUBCOMMAND_JSON_COMMANDS {
            assert!(
                crate::help::for_command(name).is_some(),
                "`{name}` accepts trailing --json but has no help entry"
            );
        }
    }

    #[test]
    fn parses_help_topic_with_trailing_json() -> Result<(), Box<dyn std::error::Error>> {
        let options =
            Options::parse(["help".to_owned(), "render".to_owned(), "--json".to_owned()])?;

        assert!(options.json);
        assert_eq!(
            options.command,
            Command::Help {
                topic: Some("render".to_owned())
            }
        );
        Ok(())
    }

    #[test]
    fn parses_help_overview_with_trailing_json() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse(["help".to_owned(), "--json".to_owned()])?;

        assert!(options.json);
        assert_eq!(options.command, Command::Help { topic: None });
        Ok(())
    }

    #[test]
    fn parses_version_with_trailing_json() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse(["version".to_owned(), "--json".to_owned()])?;

        assert!(options.json);
        assert_eq!(options.command, Command::Version);
        Ok(())
    }

    #[test]
    fn parses_subcommand_json_suffix_for_workspace() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse(["workspace".to_owned(), "--json".to_owned()])?;

        assert_eq!(options.command, Command::Workspace);
        assert!(options.json);
        Ok(())
    }

    #[test]
    fn parses_subcommand_json_suffix_for_check() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse([
            "check".to_owned(),
            "demo.md".to_owned(),
            "--json".to_owned(),
        ])?;

        assert_eq!(
            options.command,
            Command::Check {
                article: PathBuf::from("demo.md")
            }
        );
        assert!(options.json);
        Ok(())
    }

    #[test]
    fn parses_subcommand_json_suffix_for_push_with_flags() -> Result<(), Box<dyn std::error::Error>>
    {
        let options = Options::parse([
            "push".to_owned(),
            "demo.md".to_owned(),
            "--render".to_owned(),
            "--json".to_owned(),
        ])?;

        assert_eq!(
            options.command,
            Command::Push {
                article: PathBuf::from("demo.md"),
                auto_render: true,
                temporary_profile: false,
            }
        );
        assert!(options.json);
        Ok(())
    }

    #[test]
    fn parses_subcommand_json_suffix_for_intake_feishu_draft_preview()
    -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse([
            "intake".to_owned(),
            "feishu".to_owned(),
            "--latest".to_owned(),
            "--draft".to_owned(),
            "--preview".to_owned(),
            "--json".to_owned(),
        ])?;

        assert_eq!(
            options.command,
            Command::IntakeFeishu {
                source: FeishuIntakeSource::Latest,
                draft: true,
                preview: PreviewOptions {
                    enabled: true,
                    open: true,
                },
                auto_push: false,
            }
        );
        assert!(options.json);
        Ok(())
    }

    #[test]
    fn parses_capabilities_command() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse(["capabilities".to_owned()])?;

        assert_eq!(options.command, Command::Capabilities);
        assert!(!options.json);
        Ok(())
    }

    #[test]
    fn parses_capabilities_command_json_flag() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse(["capabilities".to_owned(), "--json".to_owned()])?;

        assert_eq!(options.command, Command::Capabilities);
        assert!(options.json);
        Ok(())
    }

    #[test]
    fn parses_layout_recipes_command() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse(["layout-recipes".to_owned()])?;

        assert_eq!(options.command, Command::LayoutRecipes);
        assert!(!options.json);
        Ok(())
    }

    #[test]
    fn parses_workflow_registry_command() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse(["workflow-registry".to_owned()])?;

        assert_eq!(options.command, Command::WorkflowRegistry);
        assert!(!options.json);
        Ok(())
    }

    #[test]
    fn parses_workflow_registry_command_json_flag() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse(["workflow-registry".to_owned(), "--json".to_owned()])?;

        assert_eq!(options.command, Command::WorkflowRegistry);
        assert!(options.json);
        Ok(())
    }

    #[test]
    fn parses_wechat_checklist_command_json_flag() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse(["wechat-checklist".to_owned(), "--json".to_owned()])?;

        assert_eq!(options.command, Command::WechatChecklist);
        assert!(options.json);
        Ok(())
    }

    #[test]
    fn parses_evidence_status_command_json_flag() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse(["evidence-status".to_owned(), "--json".to_owned()])?;

        assert_eq!(options.command, Command::EvidenceStatus { strict: false });
        assert!(options.json);
        Ok(())
    }

    #[test]
    fn parses_evidence_status_strict_flag() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse(["evidence-status".to_owned(), "--strict".to_owned()])?;

        assert_eq!(options.command, Command::EvidenceStatus { strict: true });
        assert!(!options.json);
        Ok(())
    }

    #[test]
    fn parses_evidence_status_json_strict_suffix() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse([
            "evidence-status".to_owned(),
            "--json".to_owned(),
            "--strict".to_owned(),
        ])?;

        assert_eq!(options.command, Command::EvidenceStatus { strict: true });
        assert!(options.json);
        Ok(())
    }

    #[test]
    fn parses_release_check_json_strict_suffix() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse([
            "release-check".to_owned(),
            "--json".to_owned(),
            "--strict".to_owned(),
        ])?;

        assert_eq!(options.command, Command::ReleaseCheck { strict: true });
        assert!(options.json);
        Ok(())
    }

    #[test]
    fn parses_layout_audit_command() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse(["layout-audit".to_owned(), "demo.html".to_owned()])?;

        assert_eq!(
            options.command,
            Command::LayoutAudit {
                html: PathBuf::from("demo.html")
            }
        );
        Ok(())
    }

    #[test]
    fn parses_help_with_a_topic() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse(["help".to_owned(), "render".to_owned()])?;

        assert_eq!(
            options.command,
            Command::Help {
                topic: Some("render".to_owned())
            }
        );
        Ok(())
    }

    #[test]
    fn parses_bare_help_without_a_topic() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse(["help".to_owned()])?;

        assert_eq!(options.command, Command::Help { topic: None });
        Ok(())
    }

    /// `moonpub push --help` used to print the whole command list.
    #[test]
    fn subcommand_help_targets_that_subcommand() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse(["push".to_owned(), "--help".to_owned()])?;

        assert_eq!(
            options.command,
            Command::Help {
                topic: Some("push".to_owned())
            }
        );
        Ok(())
    }

    /// `--help` after another flag must still resolve to help for the
    /// subcommand, not error with "unknown option: --help".
    #[test]
    fn subcommand_help_after_flag_is_recognized() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse(["init".to_owned(), "--yes".to_owned(), "--help".to_owned()])?;

        assert_eq!(
            options.command,
            Command::Help {
                topic: Some("init".to_owned())
            }
        );
        Ok(())
    }

    /// `init a.toml b.toml` used to silently write `b.toml` and drop `a.toml`
    /// while reporting success.
    #[test]
    fn init_rejects_extra_positional() {
        let err = Options::parse(["init".to_owned(), "a.toml".to_owned(), "b.toml".to_owned()])
            .unwrap_err();
        assert!(
            matches!(err, AppError::UnknownCommand(_)),
            "expected UnknownCommand, got {err:?}"
        );
    }

    /// `init` with a single positional still resolves to that path.
    #[test]
    fn init_accepts_single_positional() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse(["init".to_owned(), "config.toml".to_owned()])?;

        assert_eq!(
            options.command,
            Command::Init {
                path: PathBuf::from("config.toml"),
                yes: false,
            }
        );
        Ok(())
    }

    #[test]
    fn parses_preflight_command() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse(["preflight".to_owned(), "demo.md".to_owned()])?;

        assert_eq!(
            options.command,
            Command::Preflight {
                article: PathBuf::from("demo.md"),
                strict: false,
                links: false,
            }
        );
        Ok(())
    }

    #[test]
    fn parses_photo_article_with_defaults() -> Result<(), Box<dyn std::error::Error>> {
        let opts = Options::parse([
            "photo-article".to_owned(),
            "--src".to_owned(),
            "a".to_owned(),
            "--out".to_owned(),
            "out".to_owned(),
        ])?;
        assert_eq!(
            opts.command,
            Command::PhotoArticle {
                srcs: vec![PathBuf::from("a")],
                out: PathBuf::from("out"),
                group: "day".to_owned(),
                night_cutoff: 6,
                gps_precision: 4,
                min_photos: 1,
                titles_file: None,
                photo_notes_file: None,
                note: None,
                title: None,
                name_time: false,
                no_hour_headings: false,
                compact_caption: false,
                dry_run: false,
            }
        );
        Ok(())
    }

    #[test]
    fn parses_photo_article_repeatable_src_and_flags() -> Result<(), Box<dyn std::error::Error>> {
        let opts = Options::parse([
            "photo-article".to_owned(),
            "--src".to_owned(),
            "a".to_owned(),
            "--src".to_owned(),
            "b".to_owned(),
            "--out".to_owned(),
            "out".to_owned(),
            "--group".to_owned(),
            "night".to_owned(),
            "--night-cutoff".to_owned(),
            "5".to_owned(),
            "--gps-precision".to_owned(),
            "0".to_owned(),
            "--min-photos".to_owned(),
            "3".to_owned(),
            "--title".to_owned(),
            "夜记".to_owned(),
            "--name-time".to_owned(),
            "--compact-caption".to_owned(),
            "--dry-run".to_owned(),
        ])?;
        let Command::PhotoArticle {
            srcs,
            group,
            night_cutoff,
            gps_precision,
            min_photos,
            title,
            name_time,
            compact_caption,
            dry_run,
            ..
        } = opts.command
        else {
            panic!("expected PhotoArticle");
        };
        assert_eq!(srcs, vec![PathBuf::from("a"), PathBuf::from("b")]);
        assert_eq!(group, "night");
        assert_eq!((night_cutoff, gps_precision, min_photos), (5, 0, 3));
        assert_eq!(title.as_deref(), Some("夜记"));
        assert!(name_time && compact_caption && dry_run);
        Ok(())
    }

    #[test]
    fn photo_article_requires_src_and_out() {
        let err = Options::parse([
            "photo-article".to_owned(),
            "--out".to_owned(),
            "x".to_owned(),
        ])
        .unwrap_err();
        assert!(format!("{err:?}").contains("src"), "{err:?}");
        let err = Options::parse([
            "photo-article".to_owned(),
            "--src".to_owned(),
            "a".to_owned(),
        ])
        .unwrap_err();
        assert!(format!("{err:?}").contains("out"), "{err:?}");
    }

    #[test]
    fn parses_channels_package_all_flags() -> Result<(), Box<dyn std::error::Error>> {
        let opts = Options::parse([
            "channels-package".to_owned(),
            "clip.mp4".to_owned(),
            "--out".to_owned(),
            "pkg".to_owned(),
            "--copy-file".to_owned(),
            "note.txt".to_owned(),
            "--allow-terms".to_owned(),
            "微信|抖音".to_owned(),
            "--ai".to_owned(),
        ])?;
        assert_eq!(
            opts.command,
            Command::ChannelsPackage {
                video: PathBuf::from("clip.mp4"),
                out: PathBuf::from("pkg"),
                copy_file: Some(PathBuf::from("note.txt")),
                allow_terms: Some("微信|抖音".to_owned()),
                ai_generated: true,
            }
        );
        Ok(())
    }

    #[test]
    fn channels_package_requires_out() {
        let err =
            Options::parse(["channels-package".to_owned(), "clip.mp4".to_owned()]).unwrap_err();
        assert!(format!("{err:?}").contains("out"), "{err:?}");
    }

    #[test]
    fn parses_channels_image_post_all_flags() -> Result<(), Box<dyn std::error::Error>> {
        let opts = Options::parse([
            "channels-image-post".to_owned(),
            "article.cards".to_owned(),
            "--out".to_owned(),
            "pkg".to_owned(),
            "--copy-file".to_owned(),
            "note.txt".to_owned(),
            "--title-file".to_owned(),
            "title.txt".to_owned(),
            "--allow-terms".to_owned(),
            "微信".to_owned(),
            "--ai".to_owned(),
        ])?;
        assert_eq!(
            opts.command,
            Command::ChannelsImagePost {
                images_dir: PathBuf::from("article.cards"),
                out: PathBuf::from("pkg"),
                copy_file: Some(PathBuf::from("note.txt")),
                title_file: Some(PathBuf::from("title.txt")),
                allow_terms: Some("微信".to_owned()),
                ai_generated: true,
            }
        );
        Ok(())
    }

    #[test]
    fn parses_kuaishou_package_all_flags() -> Result<(), Box<dyn std::error::Error>> {
        let opts = Options::parse([
            "kuaishou-package".to_owned(),
            "assets".to_owned(),
            "--out".to_owned(),
            "pkg".to_owned(),
            "--title".to_owned(),
            "标题".to_owned(),
            "--caption-file".to_owned(),
            "note.txt".to_owned(),
            "--tags".to_owned(),
            "跑步|日常".to_owned(),
            "--max-images".to_owned(),
            "9".to_owned(),
            "--ai".to_owned(),
        ])?;
        assert_eq!(
            opts.command,
            Command::KuaishouPackage {
                src: PathBuf::from("assets"),
                out: PathBuf::from("pkg"),
                title: Some("标题".to_owned()),
                caption_file: Some("note.txt".to_owned()),
                tags: Some("跑步|日常".to_owned()),
                max_images: 9,
                ai_generated: true,
            }
        );
        Ok(())
    }

    #[test]
    fn channels_image_post_requires_out() {
        let err = Options::parse(["channels-image-post".to_owned(), "article.cards".to_owned()])
            .unwrap_err();
        assert!(format!("{err:?}").contains("out"), "{err:?}");
    }

    #[test]
    fn kuaishou_package_requires_out_and_numeric_max_images() {
        let err = Options::parse(["kuaishou-package".to_owned(), "assets".to_owned()]).unwrap_err();
        assert!(format!("{err:?}").contains("out"), "{err:?}");

        let err = Options::parse([
            "kuaishou-package".to_owned(),
            "assets".to_owned(),
            "--out".to_owned(),
            "pkg".to_owned(),
            "--max-images".to_owned(),
            "abc".to_owned(),
        ])
        .unwrap_err();
        assert!(format!("{err:?}").contains("max-images"), "{err:?}");
    }

    #[test]
    fn parses_xhs_package_with_defaults() -> Result<(), Box<dyn std::error::Error>> {
        let opts = Options::parse([
            "xhs-package".to_owned(),
            "archive".to_owned(),
            "--out".to_owned(),
            "pkg".to_owned(),
        ])?;
        assert_eq!(
            opts.command,
            Command::XhsPackage {
                src: PathBuf::from("archive"),
                out: PathBuf::from("pkg"),
                article: None,
                titles: None,
                title_base: None,
                copy_file: None,
                tags: None,
                fit: "keep".to_owned(),
                max_images: 18,
                bg: "#1e4d42".to_owned(),
                cards: None,
                allow_terms: None,
                ai_generated: false,
                inducement_confirmed: false,
            }
        );
        Ok(())
    }

    #[test]
    fn parses_xhs_package_all_flags() -> Result<(), Box<dyn std::error::Error>> {
        let opts = Options::parse([
            "xhs-package".to_owned(),
            "archive".to_owned(),
            "--out".to_owned(),
            "pkg".to_owned(),
            "--article".to_owned(),
            "index.md".to_owned(),
            "--titles".to_owned(),
            "云隙银河|第二篇".to_owned(),
            "--title-base".to_owned(),
            "夜记".to_owned(),
            "--tags".to_owned(),
            "夜拍|星空".to_owned(),
            "--fit".to_owned(),
            "pad".to_owned(),
            "--max-images".to_owned(),
            "9".to_owned(),
            "--bg".to_owned(),
            "#ffffff".to_owned(),
            "--cards".to_owned(),
            "demo.cards".to_owned(),
            "--allow-terms".to_owned(),
            "微信|公众号".to_owned(),
            "--ai".to_owned(),
            "--confirm-inducement-risk".to_owned(),
        ])?;
        let Command::XhsPackage {
            fit,
            max_images,
            tags,
            titles,
            cards,
            allow_terms,
            ai_generated,
            inducement_confirmed,
            ..
        } = opts.command
        else {
            panic!("expected XhsPackage");
        };
        assert_eq!(fit, "pad");
        assert_eq!(max_images, 9);
        assert_eq!(tags.as_deref(), Some("夜拍|星空"));
        assert_eq!(titles.as_deref(), Some("云隙银河|第二篇"));
        assert_eq!(cards, Some(PathBuf::from("demo.cards")));
        assert_eq!(allow_terms.as_deref(), Some("微信|公众号"));
        assert!(ai_generated);
        assert!(inducement_confirmed);
        Ok(())
    }

    #[test]
    fn xhs_package_cards_flag_works_before_and_after_the_path() {
        // `--cards` 是带值 flag：位置参数前后都必须能读，而且不能吃掉文章路径。
        for (argv, want_cards) in [
            (
                vec![
                    "xhs-package".to_owned(),
                    "ready".to_owned(),
                    "--out".to_owned(),
                    "pkg".to_owned(),
                    "--cards".to_owned(),
                    "ready/demo.cards".to_owned(),
                ],
                "ready/demo.cards",
            ),
            (
                vec![
                    "xhs-package".to_owned(),
                    "--cards".to_owned(),
                    "demo.cards".to_owned(),
                    "--out".to_owned(),
                    "pkg".to_owned(),
                    "ready".to_owned(),
                ],
                "demo.cards",
            ),
        ] {
            let opts = Options::parse(argv.clone()).unwrap();
            let Command::XhsPackage { src, cards, .. } = opts.command else {
                panic!("expected XhsPackage");
            };
            assert_eq!(src, PathBuf::from("ready"), "{argv:?}");
            assert_eq!(cards, Some(PathBuf::from(want_cards)), "{argv:?}");
        }
        let err = Options::parse([
            "xhs-package".to_owned(),
            "ready".to_owned(),
            "--out".to_owned(),
            "pkg".to_owned(),
            "--cards".to_owned(),
        ])
        .unwrap_err();
        assert!(format!("{err:?}").contains("cards"), "{err:?}");
    }

    #[test]
    fn xhs_package_requires_out_and_valid_max_images() {
        let err = Options::parse(["xhs-package".to_owned(), "archive".to_owned()]).unwrap_err();
        assert!(format!("{err:?}").contains("out"), "{err:?}");
        let err = Options::parse([
            "xhs-package".to_owned(),
            "archive".to_owned(),
            "--out".to_owned(),
            "pkg".to_owned(),
            "--max-images".to_owned(),
            "abc".to_owned(),
        ])
        .unwrap_err();
        assert!(format!("{err:?}").contains("max-images"), "{err:?}");
    }

    #[test]
    fn parses_xhs_publish_dry_run_by_default() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse([
            "xhs-publish".to_owned(),
            "pkg".to_owned(),
            "--note".to_owned(),
            "note-01".to_owned(),
            "--headed".to_owned(),
        ])?;
        assert_eq!(
            options.command,
            Command::XhsPublish {
                package: PathBuf::from("pkg"),
                article: None,
                note: Some("note-01".to_owned()),
                all: false,
                headed: true,
                temporary_profile: false,
                execute: false, // 不带 --execute 绝不发布
                probe: false,
            }
        );
        Ok(())
    }

    #[test]
    fn parses_xhs_probe_without_note_or_all() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse([
            "xhs-publish".to_owned(),
            "pkg".to_owned(),
            "--probe".to_owned(),
            "--headed".to_owned(),
        ])?;
        assert_eq!(
            options.command,
            Command::XhsPublish {
                package: PathBuf::from("pkg"),
                article: None,
                note: None,
                all: false,
                headed: true,
                temporary_profile: false,
                execute: false,
                probe: true,
            }
        );
        Ok(())
    }

    #[test]
    fn xhs_probe_rejects_execute() {
        let err = Options::parse([
            "xhs-publish".to_owned(),
            "pkg".to_owned(),
            "--probe".to_owned(),
            "--execute".to_owned(),
        ])
        .unwrap_err();
        assert!(matches!(err, AppError::UnknownOption(_)), "{err:?}");
    }

    #[test]
    fn xhs_probe_rejects_note_or_all() {
        for extra in [
            ("--note".to_owned(), "note-01".to_owned()),
            ("--all".to_owned(), String::new()),
        ] {
            let mut args = vec![
                "xhs-publish".to_owned(),
                "pkg".to_owned(),
                "--probe".to_owned(),
                extra.0,
            ];
            if !extra.1.is_empty() {
                args.push(extra.1);
            }
            let err = Options::parse(args).unwrap_err();
            assert!(matches!(err, AppError::UnknownOption(_)), "{err:?}");
        }
    }

    #[test]
    fn xhs_publish_requires_note_or_all() {
        let err = Options::parse(["xhs-publish".to_owned(), "pkg".to_owned()]).unwrap_err();
        assert!(matches!(err, AppError::MissingValue(_)), "{err:?}");
    }

    #[test]
    fn xhs_publish_rejects_note_and_all_together() {
        let err = Options::parse([
            "xhs-publish".to_owned(),
            "pkg".to_owned(),
            "--note".to_owned(),
            "note-01".to_owned(),
            "--all".to_owned(),
        ])
        .unwrap_err();
        assert!(matches!(err, AppError::MissingValue(_)), "{err:?}");
    }

    #[test]
    fn parses_xhs_publish_all_execute() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse([
            "xhs-publish".to_owned(),
            "pkg".to_owned(),
            "--all".to_owned(),
            "--execute".to_owned(),
            "--temporary-profile".to_owned(),
        ])?;
        assert!(matches!(
            options.command,
            Command::XhsPublish {
                all: true,
                execute: true,
                temporary_profile: true,
                ..
            }
        ));
        Ok(())
    }

    #[test]
    fn parses_preflight_strict_flag() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse([
            "preflight".to_owned(),
            "demo.md".to_owned(),
            "--strict".to_owned(),
        ])?;

        assert_eq!(
            options.command,
            Command::Preflight {
                article: PathBuf::from("demo.md"),
                strict: true,
                links: false,
            }
        );
        Ok(())
    }

    #[test]
    fn parses_preflight_json_and_strict_suffix() -> Result<(), Box<dyn std::error::Error>> {
        // --json in the trailing position is stripped for structured commands;
        // --strict must survive that filter instead of being swallowed.
        let options = Options::parse([
            "preflight".to_owned(),
            "demo.md".to_owned(),
            "--json".to_owned(),
            "--strict".to_owned(),
        ])?;

        assert!(options.json);
        assert_eq!(
            options.command,
            Command::Preflight {
                article: PathBuf::from("demo.md"),
                strict: true,
                links: false,
            }
        );
        Ok(())
    }

    #[test]
    fn parses_preflight_links_flag() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse([
            "preflight".to_owned(),
            "demo.md".to_owned(),
            "--links".to_owned(),
        ])?;

        assert_eq!(
            options.command,
            Command::Preflight {
                article: PathBuf::from("demo.md"),
                strict: false,
                links: true,
            }
        );
        Ok(())
    }

    #[test]
    fn preflight_links_and_strict_are_order_independent() -> Result<(), Box<dyn std::error::Error>>
    {
        // #168/#171 之后的口径：flag 前置与后置必须得到同一个命令，否则「换个顺序
        // 产物就不一样」只能靠人肉发现。
        let before = Options::parse([
            "preflight".to_owned(),
            "--links".to_owned(),
            "--strict".to_owned(),
            "demo.md".to_owned(),
        ])?;
        let after = Options::parse([
            "preflight".to_owned(),
            "demo.md".to_owned(),
            "--strict".to_owned(),
            "--links".to_owned(),
        ])?;

        assert_eq!(before.command, after.command);
        let Command::Preflight { links, strict, .. } = before.command else {
            panic!("expected Preflight");
        };
        assert!(links && strict);
        Ok(())
    }

    #[test]
    fn preflight_rejects_unknown_flag() {
        let err = Options::parse([
            "preflight".to_owned(),
            "demo.md".to_owned(),
            "--stric".to_owned(),
        ])
        .expect_err("misspelled --strict must not be silently ignored");
        assert!(matches!(err, AppError::UnknownOption(ref flag) if flag == "--stric"));
    }

    /// Commands whose documented usage is exactly `<path>` — no options at all.
    /// Their `rest[2..]` used to be silently dropped, so a stray flag or a
    /// second path was accepted as if the invocation were valid.
    const ZERO_FLAG_POSITIONAL_COMMANDS: &[&str] = &[
        "polish",
        "expand",
        "layout-audit",
        "check",
        "mark-ready",
        "humanize",
    ];

    /// `cards` 带一个 `--png`，不再属于上面的零 flag 名单，但它必须守住同一条底线：
    /// 前导开关绝不能被当成文章路径（`mark-ready --bogus` 曾经退 0 并写脏 status.jsonl）。
    #[test]
    fn cards_keeps_a_leading_switch_from_becoming_the_article_path() {
        let err = Options::parse(["cards".to_owned(), "--bogus".to_owned()])
            .expect_err("a leading switch must not become the article path");
        // 没有位置参数时先报用法缺失，usage 串里带着 `[--png]`，比 unknown option 更可行动。
        assert!(matches!(err, AppError::MissingValue(_)), "{err:?}");

        let err = Options::parse([
            "cards".to_owned(),
            "--bogus".to_owned(),
            "demo.md".to_owned(),
        ])
        .expect_err("stray flag must not be silently ignored");
        assert!(
            matches!(err, AppError::UnknownOption(ref flag) if flag == "--bogus"),
            "{err:?}"
        );

        let err = Options::parse([
            "cards".to_owned(),
            "demo.md".to_owned(),
            "extra.md".to_owned(),
        ])
        .expect_err("a second positional must not be silently ignored");
        assert!(
            matches!(err, AppError::UnknownCommand(ref v) if v == "extra.md"),
            "{err:?}"
        );

        // --png 前后放置都要等价。
        for argv in [
            vec!["cards".to_owned(), "demo.md".to_owned(), "--png".to_owned()],
            vec!["cards".to_owned(), "--png".to_owned(), "demo.md".to_owned()],
        ] {
            let opts = Options::parse(argv.clone()).unwrap();
            let Command::Cards { article, png, .. } = opts.command else {
                panic!("expected Cards");
            };
            assert_eq!(article, PathBuf::from("demo.md"), "{argv:?}");
            assert!(png, "{argv:?}");
        }
        let opts = Options::parse(["cards".to_owned(), "demo.md".to_owned()]).unwrap();
        let Command::Cards { png, .. } = opts.command else {
            panic!("expected Cards");
        };
        assert!(!png, "--png must default off");
    }

    #[test]
    fn zero_flag_positional_commands_reject_stray_flags() {
        for command in ZERO_FLAG_POSITIONAL_COMMANDS {
            let err = Options::parse([
                (*command).to_owned(),
                "demo.md".to_owned(),
                "--bogus".to_owned(),
            ])
            .expect_err("stray flag must not be silently ignored");
            assert!(
                matches!(err, AppError::UnknownOption(ref flag) if flag == "--bogus"),
                "{command}: expected UnknownOption(--bogus), got {err:?}"
            );
        }
    }

    #[test]
    fn zero_flag_positional_commands_reject_a_leading_switch() {
        // A leading switch used to become the path. `mark-ready --bogus`
        // exited 0 and wrote {"slug":"--bogus",...} into status.jsonl.
        for command in ZERO_FLAG_POSITIONAL_COMMANDS {
            let err = Options::parse([(*command).to_owned(), "--bogus".to_owned()])
                .expect_err("a leading switch must not become the path");
            assert!(
                matches!(err, AppError::UnknownOption(ref flag) if flag == "--bogus"),
                "{command}: expected UnknownOption(--bogus), got {err:?}"
            );
        }
    }

    #[test]
    fn zero_flag_positional_commands_reject_extra_positional() {
        for command in ZERO_FLAG_POSITIONAL_COMMANDS {
            let err = Options::parse([
                (*command).to_owned(),
                "demo.md".to_owned(),
                "extra.md".to_owned(),
            ])
            .expect_err("a second positional must not be silently ignored");
            assert!(
                matches!(err, AppError::UnknownCommand(ref value) if value == "extra.md"),
                "{command}: expected UnknownCommand(extra.md), got {err:?}"
            );
        }
    }

    #[test]
    fn zero_flag_positional_commands_keep_trailing_json_spelling() {
        // `supports_subcommand_json` only strips a trailing `--json` for
        // machine-readable commands. For the rest it stays in `rest[2..]`, so
        // the stray-arg guard must allow it or the long-standing
        // `cmd <path> --json` spelling turns into a spurious unknown option.
        for command in ZERO_FLAG_POSITIONAL_COMMANDS {
            Options::parse([
                (*command).to_owned(),
                "demo.md".to_owned(),
                "--json".to_owned(),
            ])
            .unwrap_or_else(|err| panic!("{command} <path> --json must still parse: {err:?}"));
        }
    }

    /// Commands that take no positional at all, only the global `--json`.
    /// Their `rest[1..]` used to be dropped wholesale, so `status junk` looked
    /// like a successful invocation.
    const ZERO_ARG_COMMANDS: &[&str] = &[
        "status",
        "version",
        "workspace",
        "layout-recipes",
        "list-drafts",
    ];

    #[test]
    fn zero_arg_commands_reject_stray_flags() {
        for command in ZERO_ARG_COMMANDS {
            let err = Options::parse([(*command).to_owned(), "--bogus".to_owned()])
                .expect_err("stray flag must not be silently ignored");
            assert!(
                matches!(err, AppError::UnknownOption(ref flag) if flag == "--bogus"),
                "{command}: expected UnknownOption(--bogus), got {err:?}"
            );
        }
    }

    #[test]
    fn zero_arg_commands_reject_extra_positional() {
        for command in ZERO_ARG_COMMANDS {
            let err = Options::parse([(*command).to_owned(), "junk".to_owned()])
                .expect_err("stray positional must not be silently ignored");
            assert!(
                matches!(err, AppError::UnknownCommand(ref value) if value == "junk"),
                "{command}: expected UnknownCommand(junk), got {err:?}"
            );
        }
    }

    #[test]
    fn zero_arg_commands_keep_trailing_json_spelling() {
        for command in ZERO_ARG_COMMANDS {
            Options::parse([(*command).to_owned(), "--json".to_owned()])
                .unwrap_or_else(|err| panic!("{command} --json must still parse: {err:?}"));
        }
    }

    /// `delete-draft` and `fetch` take exactly one positional and no options.
    /// `delete-draft` is destructive and has no dry-run mode, so a caller (or
    /// an agent) appending `--dry-run` used to delete the draft for real.
    #[test]
    fn delete_draft_rejects_dry_run_instead_of_deleting() {
        let err = Options::parse(argv("delete-draft", &["1234567890", "--dry-run"]))
            .expect_err("delete-draft has no dry-run mode; the flag must not be ignored");
        assert!(
            matches!(err, AppError::UnknownOption(ref flag) if flag == "--dry-run"),
            "expected UnknownOption(--dry-run), got {err:?}"
        );
    }

    #[test]
    fn fixed_arity_commands_reject_extra_positional() {
        for (command, args) in [
            ("delete-draft", &["1234567890", "extra"][..]),
            ("fetch", &["https://example.com/a", "extra"][..]),
        ] {
            let err = Options::parse(argv(command, args))
                .expect_err("a second positional must not be silently ignored");
            assert!(
                matches!(err, AppError::UnknownCommand(ref value) if value == "extra"),
                "{command}: expected UnknownCommand(extra), got {err:?}"
            );
        }
    }

    #[test]
    fn fixed_arity_commands_reject_a_leading_switch() {
        // `fetch --json` used to be reported as "unsupported URL: --json"
        // with exit code 0; `delete-draft --json` pointed at the wrong id.
        for command in ["delete-draft", "fetch"] {
            for switch in ["--json", "-x"] {
                let err = Options::parse(argv(command, &[switch]))
                    .expect_err("a leading switch must not become the positional");
                assert!(
                    matches!(err, AppError::UnknownOption(ref flag) if flag == switch),
                    "{command} {switch}: expected UnknownOption({switch}), got {err:?}"
                );
            }
        }
    }

    #[test]
    fn fixed_arity_commands_keep_trailing_json_spelling() {
        for (command, args) in [
            ("delete-draft", &["1234567890", "--json"][..]),
            ("fetch", &["https://example.com/a", "--json"][..]),
        ] {
            Options::parse(argv(command, args))
                .unwrap_or_else(|err| panic!("{command} <arg> --json must still parse: {err:?}"));
        }
    }

    #[test]
    fn fixed_arity_commands_still_parse_their_documented_form() {
        let parsed = Options::parse(argv("delete-draft", &["1234567890"]))
            .expect("delete-draft <media_id> is the documented form");
        assert_eq!(
            parsed.command,
            Command::DeleteDraft {
                media_id: "1234567890".to_owned()
            }
        );

        let parsed = Options::parse(argv("fetch", &["https://example.com/a"]))
            .expect("fetch <url> is the documented form");
        assert_eq!(
            parsed.command,
            Command::Fetch {
                url: "https://example.com/a".to_owned()
            }
        );
    }

    /// `new <title>` / `write <idea>` take free-form prose. `draft.rs` stores
    /// spaced titles verbatim, but the parser used to keep only `rest[1]` and
    /// silently drop every following word while still reporting success.
    const FREE_TEXT_COMMANDS: &[&str] = &["new", "write"];

    fn free_text_of(command: &str, args: &[&str]) -> String {
        match Options::parse(argv(command, args))
            .unwrap_or_else(|err| panic!("{command} {args:?} must parse: {err:?}"))
            .command
        {
            Command::New { title, .. } => title,
            Command::Write { idea } => idea,
            other => panic!("{command}: expected a free-text command, got {other:?}"),
        }
    }

    #[test]
    fn free_text_commands_keep_every_word_of_a_spaced_title() {
        // The exact argv from a real terminal: no quotes around a Chinese title.
        for command in FREE_TEXT_COMMANDS {
            assert_eq!(
                free_text_of(command, &["我的", "第一篇", "文章"]),
                "我的 第一篇 文章",
                "{command} truncated the title"
            );
            assert_eq!(
                free_text_of(command, &["My", "First", "Post"]),
                "My First Post",
                "{command} truncated an English title"
            );
        }
    }

    #[test]
    fn free_text_commands_keep_the_documented_single_word_form() {
        for command in FREE_TEXT_COMMANDS {
            assert_eq!(free_text_of(command, &["我的文章标题"]), "我的文章标题");
            assert_eq!(
                free_text_of(command, &["写一篇关于读书的文章"]),
                "写一篇关于读书的文章"
            );
        }
    }

    /// `quote <一句话> [--source <出处>]` is a free-text command with one
    /// value flag. The flag may come before or after the prose, and no token
    /// may be silently swallowed — the same contract as the path commands.
    #[test]
    fn quote_keeps_every_word_and_accepts_source_on_either_side() {
        let parsed = Options::parse(argv("quote", &["心能", "静止", "不动", "吗？"]))
            .expect("bare quote must parse");
        match parsed.command {
            Command::Quote {
                text,
                source,
                photos,
                ..
            } => {
                assert_eq!(text, "心能 静止 不动 吗？");
                assert!(source.is_none());
                assert!(photos.is_none());
            }
            other => panic!("expected Quote, got {other:?}"),
        }

        let parsed = Options::parse(argv(
            "quote",
            &["--source", "《智慧的觉醒》", "心能", "静止不动吗？"],
        ))
        .expect("leading --source must parse");
        match parsed.command {
            Command::Quote {
                text,
                source,
                photos,
                ..
            } => {
                assert_eq!(text, "心能 静止不动吗？");
                assert_eq!(source.as_deref(), Some("《智慧的觉醒》"));
                assert!(photos.is_none());
            }
            other => panic!("expected Quote, got {other:?}"),
        }

        let parsed = Options::parse(argv("quote", &["心能静止吗？", "--source", "克里希那穆提"]))
            .expect("trailing --source must parse");
        match parsed.command {
            Command::Quote {
                text,
                source,
                photos,
                ..
            } => {
                assert_eq!(text, "心能静止吗？");
                assert_eq!(source.as_deref(), Some("克里希那穆提"));
                assert!(photos.is_none());
            }
            other => panic!("expected Quote, got {other:?}"),
        }
    }

    #[test]
    fn quote_accepts_photos_flag_on_either_side_of_prose() {
        let parsed = Options::parse(argv(
            "quote",
            &["--photos", "/pics", "一句话", "--source", "《书》"],
        ))
        .expect("leading --photos must parse");
        match parsed.command {
            Command::Quote {
                text,
                source,
                photos,
                ..
            } => {
                assert_eq!(text, "一句话");
                assert_eq!(source.as_deref(), Some("《书》"));
                assert_eq!(photos.as_deref(), Some(PathBuf::from("/pics").as_path()));
            }
            other => panic!("expected Quote, got {other:?}"),
        }

        let parsed = Options::parse(argv("quote", &["一句话", "--photos", "/second"]))
            .expect("trailing --photos must parse");
        match parsed.command {
            Command::Quote { photos, .. } => {
                assert_eq!(photos.as_deref(), Some(PathBuf::from("/second").as_path()));
            }
            other => panic!("expected Quote, got {other:?}"),
        }
    }

    #[test]
    fn quote_rejects_missing_or_duplicate_photos_value() {
        assert!(matches!(
            Options::parse(argv("quote", &["一句话", "--photos"])),
            Err(AppError::MissingValue("--photos"))
        ));
        assert!(matches!(
            Options::parse(argv("quote", &["一句话", "--photos", "--source"])),
            Err(AppError::MissingValue("--photos"))
        ));
        assert!(matches!(
            Options::parse(argv(
                "quote",
                &["一句话", "--photos", "/a", "--photos", "/b"]
            )),
            Err(AppError::UnknownOption(_))
        ));
    }

    #[test]
    fn quote_accepts_cover_and_the_two_book_lines_on_either_side() {
        let parsed = Options::parse(argv(
            "quote",
            &[
                "--cover",
                "/pics/book.jpg",
                "一句话",
                "--heading",
                "人生智慧录",
                "--subheading",
                "［德］叔本华　著",
                "--source",
                "《人生智慧录》",
            ],
        ))
        .expect("cover flags must parse");
        match parsed.command {
            Command::Quote {
                text,
                source,
                cover,
                heading,
                subheading,
                ..
            } => {
                // 只有非选项的裸词进正文：五个 flag 的值都不许混进引文。
                assert_eq!(text, "一句话");
                assert_eq!(source.as_deref(), Some("《人生智慧录》"));
                assert_eq!(
                    cover.as_deref(),
                    Some(PathBuf::from("/pics/book.jpg").as_path())
                );
                assert_eq!(heading.as_deref(), Some("人生智慧录"));
                assert_eq!(subheading.as_deref(), Some("［德］叔本华　著"));
            }
            other => panic!("expected Quote, got {other:?}"),
        }

        // 每个新 flag 都要有自己的缺失值与重复值报错，而不是静默吞掉。
        assert!(matches!(
            Options::parse(argv("quote", &["一句话", "--cover"])),
            Err(AppError::MissingValue("--cover"))
        ));
        assert!(matches!(
            Options::parse(argv("quote", &["一句话", "--heading"])),
            Err(AppError::MissingValue("--heading"))
        ));
        assert!(matches!(
            Options::parse(argv(
                "quote",
                &["一句话", "--heading", "甲", "--heading", "乙"]
            )),
            Err(AppError::UnknownOption(_))
        ));
    }

    #[test]
    fn quote_reports_missing_and_unknown_options_instead_of_swallowing_them() {
        assert!(matches!(
            Options::parse(argv("quote", &["一句话", "--source"])),
            Err(AppError::MissingValue("--source"))
        ));
        assert!(matches!(
            Options::parse(argv("quote", &["一句话", "--source", "--bogus"])),
            Err(AppError::MissingValue("--source"))
        ));
        assert!(matches!(
            Options::parse(argv("quote", &["一句话", "--bogus"])),
            Err(AppError::UnknownOption(_))
        ));
        assert!(matches!(
            Options::parse(argv("quote", &[])),
            Err(AppError::MissingValue(_))
        ));
    }

    #[test]
    fn free_text_commands_keep_trailing_json_out_of_the_title() {
        // `new` / `write` are not machine-readable commands, so a trailing
        // `--json` is not stripped by `supports_subcommand_json` and reaches
        // the arm. It must stay tolerated without becoming part of the title.
        for command in FREE_TEXT_COMMANDS {
            assert_eq!(free_text_of(command, &["demo", "--json"]), "demo");
            assert_eq!(
                free_text_of(command, &["我的", "文章", "--json"]),
                "我的 文章"
            );
        }
    }

    #[test]
    fn free_text_commands_reject_unknown_flags() {
        for command in FREE_TEXT_COMMANDS {
            let err = Options::parse(argv(command, &["demo", "--bogus"]))
                .expect_err("an unknown flag must not become part of the title");
            assert!(
                matches!(err, AppError::UnknownOption(ref flag) if flag == "--bogus"),
                "{command}: expected UnknownOption(--bogus), got {err:?}"
            );
        }
    }

    #[test]
    fn free_text_commands_require_actual_text() {
        for command in FREE_TEXT_COMMANDS {
            for args in [&[][..], &["--json"][..]] {
                let err = Options::parse(argv(command, args))
                    .expect_err("an empty title must not create an empty draft");
                assert!(
                    matches!(err, AppError::MissingValue(_)),
                    "{command} {args:?}: expected MissingValue, got {err:?}"
                );
            }
        }
    }

    #[test]
    fn help_rejects_extra_arguments() {
        for (args, expected) in [
            (&["preflight", "extra"][..], "extra"),
            (&["errors", "junk"][..], "junk"),
        ] {
            let err = Options::parse(argv("help", args))
                .expect_err("help used to silently drop everything after the topic");
            assert!(
                matches!(err, AppError::UnknownCommand(ref value) if value == expected),
                "help {args:?}: expected UnknownCommand({expected}), got {err:?}"
            );
        }
        let err = Options::parse(argv("help", &["preflight", "--bogus"]))
            .expect_err("help must not swallow an unknown flag either");
        assert!(matches!(err, AppError::UnknownOption(ref flag) if flag == "--bogus"));
    }

    #[test]
    fn help_keeps_documented_forms() {
        assert_eq!(
            Options::parse(argv("help", &[]))
                .expect("bare help")
                .command,
            Command::Help { topic: None }
        );
        assert_eq!(
            Options::parse(argv("help", &["preflight"]))
                .expect("help <command>")
                .command,
            Command::Help {
                topic: Some("preflight".to_owned())
            }
        );
        // `help` is in `supports_subcommand_json`, so every trailing `--json`
        // is stripped before the guard runs.
        for args in [
            &["--json"][..],
            &["preflight", "--json"][..],
            &["errors", "--json"][..],
        ] {
            Options::parse(argv("help", args))
                .unwrap_or_else(|err| panic!("help {args:?} must still parse: {err:?}"));
        }
    }

    #[test]
    fn test_yulan_flag_values_reject_a_following_flag() {
        // PR #171 added the guard inside `flag_value`; `test-yulan` kept its
        // own index loop and bypassed it, turning `--title --headed` into a
        // title of "--headed".
        for flag in ["--title", "--to"] {
            let err = Options::parse(argv("test-yulan", &[flag, "--headed"]))
                .expect_err("a flag is not a value");
            assert!(
                matches!(err, AppError::MissingValue(_)),
                "test-yulan {flag} --headed: expected MissingValue, got {err:?}"
            );
        }
    }

    #[test]
    fn test_yulan_missing_value_at_end_reports_flag_name() {
        for flag in ["--title", "--to"] {
            let err =
                Options::parse(argv("test-yulan", &[flag])).expect_err("missing value at end");
            assert!(
                matches!(err, AppError::MissingValue(_)),
                "test-yulan {flag}: expected MissingValue, got {err:?}"
            );
        }
    }

    #[test]
    fn test_yulan_still_parses_its_documented_form() {
        let parsed = Options::parse(argv(
            "test-yulan",
            &["--to", "wxid_demo", "--title", "AI 日报", "--headed"],
        ))
        .expect("documented test-yulan form");
        assert_eq!(
            parsed.command,
            Command::TestYulan {
                headed: true,
                temporary_profile: false,
                title: Some("AI 日报".to_owned()),
                to_wxname: Some("wxid_demo".to_owned()),
                tupian: false,
                collection: None,
                output: None,
                appmsgid: None,
            }
        );
    }

    /// Commands whose usage is `<article.md>` plus flags that may take a value.
    /// Each entry is `(command, flags in their canonical after-the-path form)`.
    const VALUE_FLAG_POSITIONAL_COMMANDS: &[(&str, &[&str])] = &[
        (
            "render",
            &["--author", "qiao", "--thumb", "m1", "--humanize"],
        ),
        ("cover", &["--style", "ai-lab", "--screenshot"]),
        (
            "cover-gallery",
            &["--out", "g.png", "--styles", "swiss,noir", "--cols", "3"],
        ),
        ("cover-safe-zone", &["--out", "safe.png"]),
        (
            "publish",
            &[
                "--target",
                "wechat-draft",
                "--render",
                "--temporary-profile",
            ],
        ),
        ("ship", &["--style", "ai-lab", "--ai"]),
        ("update-draft", &["--media-id", "42"]),
        ("export", &["--target", "zola"]),
        ("memoir", &["--name", "回忆录"]),
    ];

    #[test]
    fn wechat_image_parses_multiple_images_and_flags() {
        let options = Options::parse(argv(
            "wechat-image",
            &[
                "a.jpg",
                "b.png",
                "--title",
                "周末",
                "--text",
                "正文",
                "--to",
                "wxid_1",
                "--publish",
                "--ai",
                "--dry-run",
            ],
        ))
        .unwrap();
        let Command::WechatImage {
            images,
            title,
            text,
            to,
            publish,
            ai_generated,
            dry_run,
        } = options.command
        else {
            panic!("expected WechatImage");
        };
        assert_eq!(images, vec![PathBuf::from("a.jpg"), PathBuf::from("b.png")]);
        assert_eq!(title, "周末");
        assert_eq!(text, "正文");
        assert_eq!(to.as_deref(), Some("wxid_1"));
        assert!(publish);
        assert!(ai_generated);
        assert!(dry_run);
    }

    #[test]
    fn wechat_image_defaults_to_draft_and_preview_only() {
        let options = Options::parse(argv("wechat-image", &["a.jpg", "--title", "T"])).unwrap();
        let Command::WechatImage {
            text,
            to,
            publish,
            ai_generated,
            dry_run,
            ..
        } = options.command
        else {
            panic!("expected WechatImage");
        };
        assert_eq!(text, "");
        assert_eq!(to, None);
        assert!(!publish);
        assert!(!ai_generated);
        assert!(!dry_run);
    }

    #[test]
    fn wechat_image_requires_title_and_rejects_missing_flag_values() {
        assert!(Options::parse(argv("wechat-image", &["a.jpg"])).is_err());
        assert!(Options::parse(argv("wechat-image", &["a.jpg", "--title"])).is_err());
        assert!(
            Options::parse(argv("wechat-image", &["a.jpg", "--title", "T", "--text"])).is_err()
        );
        assert!(
            Options::parse(argv("wechat-image", &["a.jpg", "--title", "T", "--bogus"])).is_err()
        );
    }

    #[test]
    fn wechat_image_rejects_repeated_value_flags() {
        assert!(
            Options::parse(argv(
                "wechat-image",
                &["a.jpg", "--title", "A", "--title", "B"]
            ))
            .is_err()
        );
    }

    fn argv(command: &str, args: &[&str]) -> Vec<String> {
        std::iter::once(command.to_owned())
            .chain(args.iter().map(|arg| (*arg).to_owned()))
            .collect()
    }

    #[test]
    fn twitter_publish_command_name_never_lands_in_media() -> Result<(), Box<dyn std::error::Error>>
    {
        let parse = |args: &[&str]| {
            let mut owned: Vec<String> = vec!["--articles".to_owned(), "/tmp/articles".to_owned()];
            owned.push("twitter-publish".to_owned());
            owned.extend(args.iter().map(|arg| (*arg).to_owned()));
            Options::parse(owned)
        };

        let options = parse(&["--text", "hi"])?;
        let Command::TwitterPublish {
            media,
            text,
            text_file,
            execute,
            probe,
            headed,
            article,
        } = options.command
        else {
            panic!("expected TwitterPublish");
        };
        assert!(
            !media.iter().any(|p| p == Path::new("twitter-publish")),
            "命令名 twitter-publish 落入 media：{media:?}"
        );
        assert!(media.is_empty(), "media 应为空，实际：{media:?}");
        assert_eq!(text.as_deref(), Some("hi"));
        assert_eq!(text_file, None);
        assert!(!execute);
        assert!(!probe);
        assert!(!headed);
        assert_eq!(article, None);

        let options = parse(&["a.png", "b.png", "--text", "hi"])?;
        let Command::TwitterPublish { media, text, .. } = options.command else {
            panic!("expected TwitterPublish");
        };
        assert!(
            !media.iter().any(|p| p == Path::new("twitter-publish")),
            "命令名 twitter-publish 落入 media：{media:?}"
        );
        assert_eq!(media, vec![PathBuf::from("a.png"), PathBuf::from("b.png")]);
        assert_eq!(text.as_deref(), Some("hi"));
        Ok(())
    }

    #[test]
    fn memoir_parses_dir_name_and_out_in_any_order() {
        let parsed = Options::parse(argv(
            "memoir",
            &["--out", "out", "photos", "--name", "回忆录"],
        ))
        .expect("memoir must parse with flags before and after the path");
        match parsed.command {
            Command::Memoir { dir, name, out } => {
                assert_eq!(dir, PathBuf::from("photos"));
                assert_eq!(name, "回忆录");
                assert_eq!(out, Some(PathBuf::from("out")));
            }
            other => panic!("expected Memoir, got {other:?}"),
        }
    }

    #[test]
    fn memoir_requires_a_collection_name() {
        let err = Options::parse(argv("memoir", &["photos"]))
            .expect_err("memoir without --name must fail");
        assert!(
            matches!(err, AppError::MissingValue("memoir --name <合集名>")),
            "expected missing --name, got {err:?}"
        );
    }

    #[test]
    fn memoir_rejects_underspecified_flags_and_unknown_switches() {
        for args in [
            vec!["photos", "--name"],
            vec!["photos", "--name", "--out", "x"],
            vec!["photos", "--name", "回忆录", "--bogus"],
            vec!["photos", "--name", "回忆录", "--out"],
        ] {
            let err = match Options::parse(argv("memoir", &args)) {
                Ok(_) => panic!("memoir {args:?} must fail"),
                Err(err) => err,
            };
            let _ = err;
        }
    }

    #[test]
    fn value_flag_commands_accept_flags_before_path() {
        for (command, flags) in VALUE_FLAG_POSITIONAL_COMMANDS {
            let mut after = vec![(*command).to_owned(), "demo.md".to_owned()];
            after.extend(flags.iter().map(|flag| (*flag).to_owned()));
            let mut before = vec![(*command).to_owned()];
            before.extend(flags.iter().map(|flag| (*flag).to_owned()));
            before.push("demo.md".to_owned());

            let after = Options::parse(after)
                .unwrap_or_else(|err| panic!("{command} <path> <flags> must parse: {err:?}"));
            let before = Options::parse(before)
                .unwrap_or_else(|err| panic!("{command} <flags> <path> must parse: {err:?}"));
            assert_eq!(
                before.command, after.command,
                "{command}: moving flags before the path changed the parsed command"
            );
        }
    }

    #[test]
    fn value_flag_commands_reject_extra_positional() {
        for (command, _) in VALUE_FLAG_POSITIONAL_COMMANDS {
            let err = Options::parse(argv(command, &["demo.md", "extra.md"]))
                .expect_err("a second positional must not be silently ignored");
            assert!(
                matches!(err, AppError::UnknownCommand(ref value) if value == "extra.md"),
                "{command}: expected UnknownCommand(extra.md), got {err:?}"
            );
        }
    }

    #[test]
    fn value_flag_commands_reject_unknown_flag_on_either_side() {
        for (command, _) in VALUE_FLAG_POSITIONAL_COMMANDS {
            for args in [
                argv(command, &["demo.md", "--bogus"]),
                argv(command, &["--bogus", "demo.md"]),
            ] {
                let err = Options::parse(args).expect_err("unknown flag must be rejected");
                assert!(
                    matches!(err, AppError::UnknownOption(ref flag) if flag == "--bogus"),
                    "{command}: expected UnknownOption(--bogus), got {err:?}"
                );
            }
        }
    }

    #[test]
    fn value_flag_commands_reject_flag_as_value() {
        let cases: &[(&str, &[&str], &str)] = &[
            ("cover", &["--style", "--screenshot", "demo.md"], "--style"),
            ("ship", &["--style", "--ai", "demo.md"], "--style"),
            ("render", &["--author", "--humanize", "demo.md"], "--author"),
            ("publish", &["--target", "--render", "demo.md"], "--target"),
            (
                "update-draft",
                &["--media-id", "--bogus", "demo.md"],
                "--media-id",
            ),
            ("export", &["--target", "--bogus", "demo.md"], "--target"),
        ];
        for (command, args, flag) in cases {
            let err = Options::parse(argv(command, args))
                .expect_err("a flag must not be consumed as a value");
            assert!(
                matches!(err, AppError::MissingValue(name) if name == *flag),
                "{command}: expected MissingValue({flag}), got {err:?}"
            );
        }
    }

    #[test]
    fn value_flag_commands_reject_a_short_switch_as_value() {
        // `flag_value` used to reject only `--`, so `export a.md --target -x`
        // parsed and pushed a bogus target into the application layer.
        let cases: &[(&str, &[&str], &str)] = &[
            ("export", &["demo.md", "--target", "-x"], "--target"),
            ("render", &["--author", "-x", "demo.md"], "--author"),
            ("cover", &["--style", "-x", "demo.md"], "--style"),
            (
                "update-draft",
                &["--media-id", "-x", "demo.md"],
                "--media-id",
            ),
        ];
        for (command, args, flag) in cases {
            let err = Options::parse(argv(command, args))
                .expect_err("a short switch must not be consumed as a value");
            assert!(
                matches!(err, AppError::MissingValue(name) if name == *flag),
                "{command}: expected MissingValue({flag}), got {err:?}"
            );
        }
    }

    #[test]
    fn global_value_flags_do_not_swallow_the_next_switch() {
        // `--articles -h status` used to print status instead of help, and
        // `--config --json status` failed as a missing file rather than a
        // missing value. Both are now guarded by the same `flag_value`.
        for (flag, args) in [
            ("--articles", &["--articles", "--json", "status"][..]),
            ("--config", &["--config", "--json", "status"][..]),
            ("--articles", &["--articles", "-h", "status"][..]),
            ("--config", &["--config", "--version", "status"][..]),
        ] {
            let err = Options::parse(args.iter().map(|s| (*s).to_owned()))
                .expect_err("a switch must not be consumed as a value");
            assert!(
                matches!(err, AppError::MissingValue(name) if name == flag),
                "{args:?}: expected MissingValue({flag}), got {err:?}"
            );
        }
    }

    #[test]
    fn value_flag_commands_require_a_path() {
        for (command, _) in VALUE_FLAG_POSITIONAL_COMMANDS {
            let err = Options::parse([(*command).to_owned()]).expect_err("path is required");
            assert!(
                matches!(err, AppError::MissingValue(usage) if usage.contains(*command)),
                "{command}: expected MissingValue(usage), got {err:?}"
            );
        }

        let err = Options::parse(argv("cover", &["--style", "ai-lab"]))
            .expect_err("flags without a path must fail");
        assert!(
            matches!(err, AppError::MissingValue(usage) if usage.contains("cover")),
            "cover: expected MissingValue(usage), got {err:?}"
        );
    }

    #[test]
    fn value_flag_missing_value_at_end_reports_flag_name() {
        let cases: &[(&str, &[&str], &str)] = &[
            ("cover", &["demo.md", "--style"], "--style"),
            ("cover-gallery", &["demo.md", "--cols"], "--cols"),
            ("render", &["demo.md", "--thumb"], "--thumb"),
            ("export", &["demo.md", "--target"], "--target"),
        ];
        for (command, args, flag) in cases {
            let err =
                Options::parse(argv(command, args)).expect_err("missing value must be rejected");
            assert!(
                matches!(err, AppError::MissingValue(name) if name == *flag),
                "{command}: expected MissingValue({flag}), got {err:?}"
            );
        }
    }

    #[test]
    fn cover_gallery_parses_its_flags_and_leaves_the_rest_to_defaults()
    -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse(argv(
            "cover-gallery",
            &[
                "a.md",
                "--out",
                "sheet.png",
                "--styles",
                "swiss,noir",
                "--cols",
                "2",
            ],
        ))?;
        let Command::CoverGallery {
            article,
            out,
            styles,
            cols,
        } = options.command
        else {
            panic!("expected CoverGallery");
        };
        assert_eq!(article, PathBuf::from("a.md"));
        assert_eq!(out, Some(PathBuf::from("sheet.png")));
        assert_eq!(styles.as_deref(), Some("swiss,noir"));
        assert_eq!(cols, Some(2));

        // 全部省略是合法用法：默认全风格、默认四列、默认落在文章旁边。
        let Command::CoverGallery {
            out, styles, cols, ..
        } = Options::parse(argv("cover-gallery", &["a.md"]))?.command
        else {
            panic!("expected CoverGallery");
        };
        assert_eq!((out, styles, cols), (None, None, None));
        Ok(())
    }

    #[test]
    fn cover_gallery_rejects_a_column_count_that_is_not_a_number() {
        let err = Options::parse(argv("cover-gallery", &["a.md", "--cols", "many"]))
            .expect_err("--cols must be numeric");
        assert!(
            matches!(err, AppError::InvalidNumber { flag: "--cols", ref value } if value == "many"),
            "expected InvalidNumber(--cols), got {err:?}"
        );
    }

    #[test]
    fn cover_gallery_rejects_a_second_positional_argument() {
        let err = Options::parse(argv("cover-gallery", &["a.md", "b.md"]))
            .expect_err("only one article path is accepted");
        assert!(
            matches!(err, AppError::UnknownCommand(ref name) if name == "b.md"),
            "expected UnknownCommand(b.md), got {err:?}"
        );
    }

    #[test]
    fn cover_safe_zone_parses_its_out_flag_and_defaults_to_none()
    -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse(argv("cover-safe-zone", &["a.md", "--out", "safe.png"]))?;
        let Command::CoverSafeZone { article, out } = options.command else {
            panic!("expected CoverSafeZone");
        };
        assert_eq!(article, PathBuf::from("a.md"));
        assert_eq!(out, Some(PathBuf::from("safe.png")));

        // flag 前置也要认；省略 --out 落默认路径。
        let options = Options::parse(argv("cover-safe-zone", &["--out", "safe.png", "a.md"]))?;
        assert_eq!(
            options.command,
            Command::CoverSafeZone {
                article: PathBuf::from("a.md"),
                out: Some(PathBuf::from("safe.png")),
            }
        );
        let Command::CoverSafeZone { out, .. } =
            Options::parse(argv("cover-safe-zone", &["a.md"]))?.command
        else {
            panic!("expected CoverSafeZone");
        };
        assert_eq!(out, None);
        Ok(())
    }

    #[test]
    fn cover_safe_zone_rejects_a_missing_out_value_and_extra_path() {
        let err = Options::parse(argv("cover-safe-zone", &["a.md", "--out"]))
            .expect_err("--out needs a value");
        assert!(
            matches!(err, AppError::MissingValue(flag) if flag == "--out"),
            "expected MissingValue(--out), got {err:?}"
        );
        let err = Options::parse(argv("cover-safe-zone", &["a.md", "b.md"]))
            .expect_err("only one article path is accepted");
        assert!(
            matches!(err, AppError::UnknownCommand(ref name) if name == "b.md"),
            "expected UnknownCommand(b.md), got {err:?}"
        );
    }

    #[test]
    fn health_takes_an_optional_directory_and_a_strict_flag()
    -> Result<(), Box<dyn std::error::Error>> {
        // 省略目录 = 用配置里的文章根，这是日常用法。
        let Command::Health { dir, strict } = Options::parse(argv("health", &[]))?.command else {
            panic!("expected Health");
        };
        assert_eq!((dir, strict), (None, false));

        let Command::Health { dir, strict } =
            Options::parse(argv("health", &["writing/articles", "--strict"]))?.command
        else {
            panic!("expected Health");
        };
        assert_eq!(dir, Some(PathBuf::from("writing/articles")));
        assert!(strict);

        // flag 前置也一样。
        let Command::Health { dir, strict } =
            Options::parse(argv("health", &["--strict", "writing/articles"]))?.command
        else {
            panic!("expected Health");
        };
        assert_eq!(dir, Some(PathBuf::from("writing/articles")));
        assert!(strict);
        Ok(())
    }

    #[test]
    fn health_rejects_a_second_directory_and_an_unknown_flag() {
        // 第二个位置参数绝不能静默覆盖第一个——那条铁律对所有命令一样。
        let err = Options::parse(argv("health", &["a", "b"])).expect_err("only one directory");
        assert!(
            matches!(err, AppError::UnknownCommand(ref name) if name == "b"),
            "expected UnknownCommand(b), got {err:?}"
        );
        let err = Options::parse(argv("health", &["--frobnicate"])).expect_err("unknown flag");
        assert!(
            matches!(err, AppError::UnknownOption(ref name) if name == "--frobnicate"),
            "expected UnknownOption(--frobnicate), got {err:?}"
        );
    }

    #[test]
    fn ship_ai_before_path_matches_obsidian_plugin_argv() -> Result<(), Box<dyn std::error::Error>>
    {
        // obsidian-plugin/main.ts builds `args.push(...subArgs, filePath)` with
        // subArgs = "ship --ai", so the flag sits before the path. This argv
        // used to parse the path as "--ai".
        let options = Options::parse([
            "--articles".to_owned(),
            "/art".to_owned(),
            "ship".to_owned(),
            "--ai".to_owned(),
            "drafts/post.md".to_owned(),
        ])?;
        let Command::ShipAi { article, style } = options.command else {
            panic!("expected ShipAi");
        };
        assert_eq!(article, PathBuf::from("drafts/post.md"));
        assert_eq!(style, None);
        Ok(())
    }

    #[test]
    fn path_and_flags_with_values_preserves_token_order() {
        let rest = argv(
            "render",
            &["--author", "qiao", "--bogus", "demo.md", "extra.md"],
        );
        let (path, tokens) =
            path_and_flags_with_values(&rest, "render <article.md>", &["--author"]).unwrap();

        assert_eq!(path, PathBuf::from("demo.md"));
        assert_eq!(
            tokens
                .iter()
                .map(|token| token.as_str())
                .collect::<Vec<_>>(),
            vec!["--author", "qiao", "--bogus", "extra.md"]
        );
    }

    #[test]
    fn parses_intake_feishu_command() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse([
            "intake".to_owned(),
            "feishu".to_owned(),
            "minutes.txt".to_owned(),
        ])?;

        assert_eq!(
            options.command,
            Command::IntakeFeishu {
                source: FeishuIntakeSource::File(PathBuf::from("minutes.txt")),
                draft: false,
                preview: PreviewOptions::default(),
                auto_push: false,
            }
        );
        Ok(())
    }

    #[test]
    fn parses_intake_feishu_file_with_draft_command() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse([
            "intake".to_owned(),
            "feishu".to_owned(),
            "minutes.txt".to_owned(),
            "--draft".to_owned(),
        ])?;

        assert_eq!(
            options.command,
            Command::IntakeFeishu {
                source: FeishuIntakeSource::File(PathBuf::from("minutes.txt")),
                draft: true,
                preview: PreviewOptions::default(),
                auto_push: false,
            }
        );
        Ok(())
    }

    #[test]
    fn parses_intake_feishu_file_with_draft_preview_command()
    -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse([
            "intake".to_owned(),
            "feishu".to_owned(),
            "minutes.txt".to_owned(),
            "--draft".to_owned(),
            "--preview".to_owned(),
        ])?;

        assert_eq!(
            options.command,
            Command::IntakeFeishu {
                source: FeishuIntakeSource::File(PathBuf::from("minutes.txt")),
                draft: true,
                preview: PreviewOptions {
                    enabled: true,
                    open: true,
                },
                auto_push: false,
            }
        );
        Ok(())
    }

    #[test]
    fn parses_intake_feishu_file_with_draft_preview_no_open_command()
    -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse([
            "intake".to_owned(),
            "feishu".to_owned(),
            "minutes.txt".to_owned(),
            "--draft".to_owned(),
            "--preview".to_owned(),
            "--no-open".to_owned(),
        ])?;

        assert_eq!(
            options.command,
            Command::IntakeFeishu {
                source: FeishuIntakeSource::File(PathBuf::from("minutes.txt")),
                draft: true,
                preview: PreviewOptions {
                    enabled: true,
                    open: false,
                },
                auto_push: false,
            }
        );
        Ok(())
    }

    #[test]
    fn parses_intake_feishu_file_with_draft_push_command() -> Result<(), Box<dyn std::error::Error>>
    {
        let options = Options::parse([
            "intake".to_owned(),
            "feishu".to_owned(),
            "minutes.txt".to_owned(),
            "--draft".to_owned(),
            "--push".to_owned(),
        ])?;

        assert_eq!(
            options.command,
            Command::IntakeFeishu {
                source: FeishuIntakeSource::File(PathBuf::from("minutes.txt")),
                draft: true,
                preview: PreviewOptions::default(),
                auto_push: true,
            }
        );
        Ok(())
    }

    #[test]
    fn intake_feishu_preview_requires_draft() {
        let err = Options::parse([
            "intake".to_owned(),
            "feishu".to_owned(),
            "minutes.txt".to_owned(),
            "--preview".to_owned(),
        ]);

        assert!(err.is_err());
    }

    #[test]
    fn intake_feishu_no_open_requires_preview() {
        let err = Options::parse([
            "intake".to_owned(),
            "feishu".to_owned(),
            "minutes.txt".to_owned(),
            "--draft".to_owned(),
            "--no-open".to_owned(),
        ]);

        assert!(err.is_err());
    }

    #[test]
    fn intake_feishu_push_requires_draft() {
        let err = Options::parse([
            "intake".to_owned(),
            "feishu".to_owned(),
            "minutes.txt".to_owned(),
            "--push".to_owned(),
        ]);

        assert!(err.is_err());
    }

    #[test]
    fn intake_feishu_push_conflicts_with_preview() {
        let err = Options::parse([
            "intake".to_owned(),
            "feishu".to_owned(),
            "minutes.txt".to_owned(),
            "--draft".to_owned(),
            "--preview".to_owned(),
            "--push".to_owned(),
        ]);

        assert!(err.is_err());
    }

    #[test]
    fn parses_intake_feishu_minute_token_command() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse([
            "intake".to_owned(),
            "feishu".to_owned(),
            "--minute-token".to_owned(),
            "obcn123".to_owned(),
        ])?;

        assert_eq!(
            options.command,
            Command::IntakeFeishu {
                source: FeishuIntakeSource::MinuteToken("obcn123".to_owned()),
                draft: false,
                preview: PreviewOptions::default(),
                auto_push: false,
            }
        );
        Ok(())
    }

    #[test]
    fn parses_intake_feishu_latest_command() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse([
            "intake".to_owned(),
            "feishu".to_owned(),
            "--latest".to_owned(),
        ])?;

        assert_eq!(
            options.command,
            Command::IntakeFeishu {
                source: FeishuIntakeSource::Latest,
                draft: false,
                preview: PreviewOptions::default(),
                auto_push: false,
            }
        );
        Ok(())
    }

    #[test]
    fn parses_intake_feishu_latest_with_draft_command() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse([
            "intake".to_owned(),
            "feishu".to_owned(),
            "--latest".to_owned(),
            "--draft".to_owned(),
        ])?;

        assert_eq!(
            options.command,
            Command::IntakeFeishu {
                source: FeishuIntakeSource::Latest,
                draft: true,
                preview: PreviewOptions::default(),
                auto_push: false,
            }
        );
        Ok(())
    }

    #[test]
    fn parses_intake_feishu_query_command() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse([
            "intake".to_owned(),
            "feishu".to_owned(),
            "--query".to_owned(),
            "散步".to_owned(),
        ])?;

        assert_eq!(
            options.command,
            Command::IntakeFeishu {
                source: FeishuIntakeSource::Query("散步".to_owned()),
                draft: false,
                preview: PreviewOptions::default(),
                auto_push: false,
            }
        );
        Ok(())
    }

    #[test]
    fn parses_intake_feishu_query_with_draft_command() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse([
            "intake".to_owned(),
            "feishu".to_owned(),
            "--query".to_owned(),
            "散步".to_owned(),
            "--draft".to_owned(),
        ])?;

        assert_eq!(
            options.command,
            Command::IntakeFeishu {
                source: FeishuIntakeSource::Query("散步".to_owned()),
                draft: true,
                preview: PreviewOptions::default(),
                auto_push: false,
            }
        );
        Ok(())
    }

    #[test]
    fn parses_intake_photos_command() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse([
            "intake".to_owned(),
            "photos".to_owned(),
            "photos/day1".to_owned(),
            "photos/day2/a.jpg".to_owned(),
        ])?;

        assert_eq!(
            options.command,
            Command::IntakePhotos {
                inputs: vec![
                    PathBuf::from("photos/day1"),
                    PathBuf::from("photos/day2/a.jpg"),
                ],
                analyze_images: false,
                draft: false,
                preview: PreviewOptions::default(),
                auto_push: false,
            }
        );
        Ok(())
    }

    #[test]
    fn parses_intake_photos_with_draft_preview_no_open_command()
    -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse([
            "intake".to_owned(),
            "photos".to_owned(),
            "photos/day1".to_owned(),
            "--draft".to_owned(),
            "--preview".to_owned(),
            "--no-open".to_owned(),
        ])?;

        assert_eq!(
            options.command,
            Command::IntakePhotos {
                inputs: vec![PathBuf::from("photos/day1")],
                analyze_images: false,
                draft: true,
                preview: PreviewOptions {
                    enabled: true,
                    open: false,
                },
                auto_push: false,
            }
        );
        Ok(())
    }

    #[test]
    fn parses_intake_photos_with_visual_analysis() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse([
            "intake".to_owned(),
            "photos".to_owned(),
            "photos/day1".to_owned(),
            "--analyze-images".to_owned(),
            "--draft".to_owned(),
            "--preview".to_owned(),
            "--no-open".to_owned(),
        ])?;

        assert_eq!(
            options.command,
            Command::IntakePhotos {
                inputs: vec![PathBuf::from("photos/day1")],
                analyze_images: true,
                draft: true,
                preview: PreviewOptions {
                    enabled: true,
                    open: false,
                },
                auto_push: false,
            }
        );
        Ok(())
    }

    /// `intake video` 只接受一个 URL。给出两个却只取第一个，会让调用方以为两条
    /// 来源都登记了——查重工具最不该有的就是这种静默丢参数。
    #[test]
    fn intake_video_takes_one_url_with_optional_vault_and_draft()
    -> Result<(), Box<dyn std::error::Error>> {
        let url = "https://www.bilibili.com/video/BV1mNkBzrEKM";
        for args in [
            vec!["video", url],
            vec!["video", "--draft", url],
            vec!["video", url, "--draft", "--vault", "/tmp/vault"],
            vec!["video", "--vault", "/tmp/vault", url],
        ] {
            let expect_vault = args.contains(&"--vault");
            let expect_draft = args.contains(&"--draft");
            let mut argv = vec!["intake".to_owned()];
            argv.extend(args.into_iter().map(str::to_owned));
            let options = Options::parse(argv)?;
            let Command::IntakeVideo {
                url: got,
                vault,
                draft,
            } = options.command
            else {
                panic!("expected IntakeVideo");
            };
            assert_eq!(got, url);
            assert_eq!(vault, expect_vault.then(|| PathBuf::from("/tmp/vault")));
            assert_eq!(draft, expect_draft);
        }
        Ok(())
    }

    #[test]
    fn intake_video_rejects_a_second_url() {
        let argv = ["intake", "video", "BV1mNkBzrEKM", "BV12NkBzrEmo"]
            .map(str::to_owned)
            .to_vec();
        let err = Options::parse(argv).expect_err("two urls must not silently pick one");
        assert!(
            err.to_string().contains("intake video <url>"),
            "报错要给出正确用法: {err}"
        );
    }

    #[test]
    fn intake_video_requires_a_url() {
        let argv = ["intake", "video", "--draft"].map(str::to_owned).to_vec();
        let err = Options::parse(argv).expect_err("no url must fail");
        assert!(err.to_string().contains("intake video <url>"), "{err}");
    }

    #[test]
    fn intake_video_rejects_unknown_flag() {
        let argv = ["intake", "video", "BV1mNkBzrEKM", "--preview"]
            .map(str::to_owned)
            .to_vec();
        let err = Options::parse(argv).expect_err("--preview is not part of video intake");
        assert!(err.to_string().contains("unknown option"), "{err}");
    }

    /// Both intake sources used to assume the positional came first. A flag in
    /// front of it was reported as a missing file, and a second path after a
    /// flag became an unrelated unknown command.
    #[test]
    fn intake_photos_accepts_flags_in_any_position() -> Result<(), Box<dyn std::error::Error>> {
        let cases = [
            (
                vec!["--draft", "photos/day1"],
                vec!["photos/day1"],
                true,
                false,
            ),
            (
                vec!["--analyze-images", "a.jpg", "b.jpg"],
                vec!["a.jpg", "b.jpg"],
                false,
                true,
            ),
            (
                vec!["a.jpg", "--draft", "b.jpg", "--analyze-images"],
                vec!["a.jpg", "b.jpg"],
                true,
                true,
            ),
        ];
        for (args, inputs, draft, analyze_images) in cases {
            let mut argv = vec!["intake".to_owned(), "photos".to_owned()];
            argv.extend(args.into_iter().map(str::to_owned));
            let options = Options::parse(argv)?;
            let Command::IntakePhotos {
                inputs: got,
                analyze_images: got_analyze,
                draft: got_draft,
                ..
            } = options.command
            else {
                panic!("expected IntakePhotos");
            };
            assert_eq!(
                got,
                inputs.into_iter().map(PathBuf::from).collect::<Vec<_>>()
            );
            assert_eq!(got_draft, draft);
            assert_eq!(got_analyze, analyze_images);
        }
        Ok(())
    }

    #[test]
    fn intake_feishu_all_source_shapes_accept_flags_first() -> Result<(), Box<dyn std::error::Error>>
    {
        let cases = [
            (
                vec!["--draft", "minutes.txt"],
                FeishuIntakeSource::File(PathBuf::from("minutes.txt")),
            ),
            (vec!["--draft", "--latest"], FeishuIntakeSource::Latest),
            (
                vec!["--draft", "--query", "散步"],
                FeishuIntakeSource::Query("散步".to_owned()),
            ),
            (
                vec!["--draft", "--minute-token", "obcn123"],
                FeishuIntakeSource::MinuteToken("obcn123".to_owned()),
            ),
        ];
        for (args, source) in cases {
            let mut argv = vec!["intake".to_owned(), "feishu".to_owned()];
            argv.extend(args.into_iter().map(str::to_owned));
            let options = Options::parse(argv)?;
            assert_eq!(
                options.command,
                Command::IntakeFeishu {
                    source,
                    draft: true,
                    preview: PreviewOptions::default(),
                    auto_push: false,
                }
            );
        }
        Ok(())
    }

    #[test]
    fn intake_feishu_valued_flags_work_with_flags_on_both_sides()
    -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse(
            [
                "intake",
                "feishu",
                "--draft",
                "--query",
                "散步",
                "--preview",
                "--no-open",
            ]
            .map(str::to_owned),
        )?;
        assert_eq!(
            options.command,
            Command::IntakeFeishu {
                source: FeishuIntakeSource::Query("散步".to_owned()),
                draft: true,
                preview: PreviewOptions {
                    enabled: true,
                    open: false,
                },
                auto_push: false,
            }
        );
        Ok(())
    }

    /// `--query --draft --push` used to make `--draft` the keyword and then
    /// complain that `--push` needs `--draft`: the switch the caller did pass
    /// vanished into a value.
    #[test]
    fn intake_feishu_valued_flags_reject_a_following_switch() {
        let cases = [
            (
                vec!["--query", "--draft", "--push"],
                "intake feishu --query <keyword>",
            ),
            (
                vec!["--minute-token", "--draft"],
                "intake feishu --minute-token <token>",
            ),
            (vec!["--query"], "intake feishu --query <keyword>"),
            (
                vec!["--minute-token"],
                "intake feishu --minute-token <token>",
            ),
        ];
        for (args, usage) in cases {
            let mut argv = vec!["intake".to_owned(), "feishu".to_owned()];
            argv.extend(args.into_iter().map(str::to_owned));
            let err = Options::parse(argv).unwrap_err();
            assert_eq!(
                err.to_string(),
                format!("missing value for {usage}"),
                "{err}"
            );
        }
    }

    #[test]
    fn intake_feishu_rejects_conflicting_or_missing_sources() {
        let cases = [
            vec!["--latest", "minutes.txt"],
            vec!["--query", "散步", "minutes.txt"],
            vec!["--query", "a", "--minute-token", "b"],
            vec!["--latest", "--query", "散步"],
            vec!["minutes.txt", "other.txt"],
            vec!["--draft"],
        ];
        for args in cases {
            let mut argv = vec!["intake".to_owned(), "feishu".to_owned()];
            argv.extend(args.into_iter().map(str::to_owned));
            let err = Options::parse(argv).unwrap_err();
            assert_eq!(
                err.to_string(),
                format!("missing value for {INTAKE_FEISHU_USAGE}"),
                "{err}"
            );
        }
    }

    #[test]
    fn intake_rejects_unknown_flags_in_any_position() {
        let cases = [
            vec!["intake", "photos", "--bogus", "a.jpg"],
            vec!["intake", "photos", "a.jpg", "--bogus"],
            vec!["intake", "feishu", "--bogus", "minutes.txt"],
            vec!["intake", "feishu", "minutes.txt", "--bogus"],
        ];
        for args in cases {
            let err = Options::parse(args.into_iter().map(str::to_owned)).unwrap_err();
            assert!(err.to_string().contains("unknown option: --bogus"), "{err}");
        }
    }

    #[test]
    fn intake_photos_requires_a_path_even_when_flags_are_present() {
        let cases = [
            vec!["intake", "photos"],
            vec!["intake", "photos", "--draft"],
            vec!["intake", "photos", "--analyze-images"],
        ];
        for args in cases {
            let err = Options::parse(args.into_iter().map(str::to_owned)).unwrap_err();
            assert_eq!(
                err.to_string(),
                format!("missing value for {INTAKE_PHOTOS_USAGE}"),
                "{err}"
            );
        }
    }

    #[test]
    fn intake_flag_order_does_not_change_the_command() -> Result<(), Box<dyn std::error::Error>> {
        let trailing = Options::parse(
            [
                "intake",
                "photos",
                "a.jpg",
                "b.jpg",
                "--draft",
                "--preview",
                "--no-open",
                "--json",
            ]
            .map(str::to_owned),
        )?;
        let interleaved = Options::parse(
            [
                "intake",
                "photos",
                "--draft",
                "a.jpg",
                "--preview",
                "b.jpg",
                "--no-open",
                "--json",
            ]
            .map(str::to_owned),
        )?;
        assert_eq!(trailing.command, interleaved.command);
        assert!(trailing.json && interleaved.json);

        let trailing_feishu = Options::parse(
            ["intake", "feishu", "minutes.txt", "--draft", "--push"].map(str::to_owned),
        )?;
        let leading_feishu = Options::parse(
            ["intake", "feishu", "--draft", "--push", "minutes.txt"].map(str::to_owned),
        )?;
        assert_eq!(trailing_feishu.command, leading_feishu.command);
        Ok(())
    }

    /// Mirrors the real-binary probe: `work/moonpub.toml` (blueprint) belongs
    /// to the article, `decoy/moonpub.toml` (ai-lab) belongs to an unrelated
    /// directory that happens to be an ancestor of `--articles`.
    fn config_probe_root(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "moonpub-config-anchor-{}-{name}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("work/Articles/drafts")).unwrap();
        std::fs::create_dir_all(root.join("empty")).unwrap();
        std::fs::create_dir_all(root.join("decoy/sub")).unwrap();
        std::fs::write(
            root.join("work/moonpub.toml"),
            "[wechat]\ntheme = \"blueprint\"\n",
        )
        .unwrap();
        std::fs::write(
            root.join("decoy/moonpub.toml"),
            "[wechat]\ntheme = \"ai-lab\"\n",
        )
        .unwrap();
        std::fs::write(
            root.join("work/Articles/drafts/demo.md"),
            "---\ntitle: Demo\n---\n\n正文\n",
        )
        .unwrap();
        root
    }

    /// `render --author Alice <article>` used to pick `Alice` as the config
    /// anchor, silently producing a different theme than the same command
    /// with the article first. The same applied to `--style` and to the
    /// `intake photos` subcommand name.
    #[test]
    fn config_discovery_does_not_depend_on_flag_position() {
        let root = config_probe_root("flag-position");
        let article = root
            .join("work/Articles/drafts/demo.md")
            .display()
            .to_string();
        let empty = root.join("empty").display().to_string();
        let expected = root.join("work/moonpub.toml");
        let cases = [
            vec!["render", article.as_str(), "--author", "FLAG_AUTHOR"],
            vec!["render", "--author", "FLAG_AUTHOR", article.as_str()],
            vec!["cover", "--style", "dark", article.as_str()],
            vec!["cover", article.as_str(), "--style", "dark"],
            vec!["intake", "photos", "--draft", article.as_str()],
            vec!["intake", "photos", article.as_str(), "--draft"],
            vec!["preview", "--no-open", article.as_str()],
            vec!["check", article.as_str()],
        ];
        for args in cases {
            let mut argv = vec!["--articles".to_owned(), empty.clone(), "--json".to_owned()];
            argv.extend(args.iter().map(|s| (*s).to_owned()));
            let options = Options::parse(argv).unwrap();
            assert_eq!(options.config, Some(expected.clone()), "argv={args:?}");
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A stray token must not make the parser adopt a config from a completely
    /// different project (the `--articles` ancestor), even when that config
    /// exists and the real article's config is further away.
    #[test]
    fn config_discovery_does_not_adopt_an_unrelated_ancestor_config() {
        let root = config_probe_root("decoy");
        let article = root
            .join("work/Articles/drafts/demo.md")
            .display()
            .to_string();
        let decoy_sub = root.join("decoy/sub").display().to_string();
        let expected = root.join("work/moonpub.toml");
        for args in [
            vec!["render", article.as_str(), "--author", "FLAG_AUTHOR"],
            vec!["render", "--author", "FLAG_AUTHOR", article.as_str()],
        ] {
            let mut argv = vec![
                "--articles".to_owned(),
                decoy_sub.clone(),
                "--json".to_owned(),
            ];
            argv.extend(args.iter().map(|s| (*s).to_owned()));
            let options = Options::parse(argv).unwrap();
            assert_eq!(options.config, Some(expected.clone()), "argv={args:?}");
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn config_discovery_keeps_explicit_config_and_no_path_commands() {
        let root = config_probe_root("explicit");
        let empty = root.join("empty").display().to_string();
        let explicit = root.join("decoy/moonpub.toml");
        let options = Options::parse([
            "--articles".to_owned(),
            empty.clone(),
            "--config".to_owned(),
            explicit.display().to_string(),
            "--json".to_owned(),
            "render".to_owned(),
            "--author".to_owned(),
            "FLAG_AUTHOR".to_owned(),
            root.join("work/Articles/drafts/demo.md")
                .display()
                .to_string(),
        ])
        .unwrap();
        assert_eq!(options.config, Some(explicit));

        let status = Options::parse(["--articles".to_owned(), empty, "status".to_owned()]).unwrap();
        assert_eq!(status.config, None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn config_anchor_candidates_prefer_existing_paths() {
        let root = config_probe_root("candidates");
        let article = root
            .join("work/Articles/drafts/demo.md")
            .display()
            .to_string();
        let rest = vec![
            "render".to_owned(),
            "--author".to_owned(),
            "FLAG_AUTHOR".to_owned(),
            article.clone(),
        ];
        let candidates = super::config_anchor_candidates(&rest, &root.join("empty"));
        assert_eq!(candidates.first(), Some(&PathBuf::from(article)));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn parses_version_flag() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse(["--version".to_owned()])?;

        assert_eq!(options.command, Command::Version);
        Ok(())
    }

    #[test]
    fn parses_push_command() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse([
            "--articles".to_owned(),
            "/tmp/articles".to_owned(),
            "push".to_owned(),
            "Articles/ready/demo.md".to_owned(),
            "--render".to_owned(),
            "--temporary-profile".to_owned(),
        ])?;
        let Command::Push {
            article,
            auto_render,
            temporary_profile,
        } = options.command
        else {
            panic!("expected Push");
        };
        assert_eq!(article, PathBuf::from("Articles/ready/demo.md"));
        assert!(auto_render);
        assert!(temporary_profile);
        Ok(())
    }

    #[test]
    fn parses_preview_no_open_command() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse([
            "preview".to_owned(),
            "Articles/drafts/demo.md".to_owned(),
            "--no-open".to_owned(),
        ])?;
        let Command::Preview { article, open } = options.command else {
            panic!("expected Preview");
        };
        assert_eq!(article, PathBuf::from("Articles/drafts/demo.md"));
        assert!(!open);
        Ok(())
    }

    /// Boolean flags may appear before the positional argument, not only after.
    /// Regression guard for the fixed-index parsing that used to read the flag
    /// as the article path and report the real path as an unknown command.
    #[test]
    fn parses_preview_no_open_before_article() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse([
            "preview".to_owned(),
            "--no-open".to_owned(),
            "Articles/drafts/demo.md".to_owned(),
        ])?;
        let Command::Preview { article, open } = options.command else {
            panic!("expected Preview");
        };
        assert_eq!(article, PathBuf::from("Articles/drafts/demo.md"));
        assert!(!open);
        Ok(())
    }

    #[test]
    fn parses_push_flags_before_article() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse([
            "push".to_owned(),
            "--render".to_owned(),
            "--temporary-profile".to_owned(),
            "Articles/ready/demo.md".to_owned(),
        ])?;
        let Command::Push {
            article,
            auto_render,
            temporary_profile,
        } = options.command
        else {
            panic!("expected Push");
        };
        assert_eq!(article, PathBuf::from("Articles/ready/demo.md"));
        assert!(auto_render);
        assert!(temporary_profile);
        Ok(())
    }

    #[test]
    fn parses_preflight_strict_before_article() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse([
            "preflight".to_owned(),
            "--strict".to_owned(),
            "Articles/ready/demo.md".to_owned(),
        ])?;
        let Command::Preflight {
            article,
            strict,
            links,
        } = options.command
        else {
            panic!("expected Preflight");
        };
        assert_eq!(article, PathBuf::from("Articles/ready/demo.md"));
        assert!(strict);
        assert!(!links, "--strict 不该顺手把联网探测打开");
        Ok(())
    }

    #[test]
    fn parses_draft_from_inbox_flags_before_article() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse([
            "draft-from-inbox".to_owned(),
            "--preview".to_owned(),
            "--no-open".to_owned(),
            "Articles/Inbox/demo.md".to_owned(),
        ])?;
        let Command::DraftFromInbox {
            input,
            preview,
            auto_push,
        } = options.command
        else {
            panic!("expected DraftFromInbox");
        };
        assert_eq!(input, PathBuf::from("Articles/Inbox/demo.md"));
        assert!(preview.enabled);
        assert!(!preview.open);
        assert!(!auto_push);
        Ok(())
    }

    #[test]
    fn preview_rejects_unknown_flag_regardless_of_position() {
        let result = Options::parse([
            "preview".to_owned(),
            "Articles/drafts/demo.md".to_owned(),
            "--bogus".to_owned(),
        ]);
        assert!(result.is_err());
    }

    #[test]
    fn preview_rejects_extra_positional_regardless_of_position() {
        let result = Options::parse([
            "preview".to_owned(),
            "Articles/drafts/demo.md".to_owned(),
            "extra.md".to_owned(),
        ]);
        assert!(result.is_err());
    }

    #[test]
    fn parses_publish_target_command() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse([
            "publish".to_owned(),
            "Articles/ready/demo.md".to_owned(),
            "--target".to_owned(),
            "wechat-draft".to_owned(),
            "--render".to_owned(),
            "--temporary-profile".to_owned(),
        ])?;
        let Command::Publish {
            article,
            target,
            auto_render,
            temporary_profile,
        } = options.command
        else {
            panic!("expected Publish");
        };
        assert_eq!(article, PathBuf::from("Articles/ready/demo.md"));
        assert_eq!(target, "wechat-draft");
        assert!(auto_render);
        assert!(temporary_profile);
        Ok(())
    }

    #[test]
    fn parses_export_command() -> Result<(), Box<dyn std::error::Error>> {
        let options =
            Options::parse(["export".to_owned(), "Articles/published/demo.md".to_owned()])?;
        let Command::Export { article, target } = options.command else {
            panic!("expected Export");
        };
        assert_eq!(article, PathBuf::from("Articles/published/demo.md"));
        assert_eq!(target, None);
        Ok(())
    }

    #[test]
    fn parses_export_target_command() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse([
            "export".to_owned(),
            "Articles/published/demo.md".to_owned(),
            "--target".to_owned(),
            "zola".to_owned(),
        ])?;
        let Command::Export { article, target } = options.command else {
            panic!("expected Export");
        };
        assert_eq!(article, PathBuf::from("Articles/published/demo.md"));
        assert_eq!(target, Some("zola".to_owned()));
        Ok(())
    }

    #[test]
    fn parses_new_command() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse(["new".to_owned(), "我的文章标题".to_owned()])?;
        let Command::New { title, .. } = options.command else {
            panic!("expected New");
        };
        assert_eq!(title, "我的文章标题");
        Ok(())
    }

    #[test]
    fn parses_new_with_tutorial_template() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse([
            "new".to_owned(),
            "写一篇".to_owned(),
            "教程".to_owned(),
            "--template".to_owned(),
            "tutorial".to_owned(),
        ])?;
        let Command::New { title, template } = options.command else {
            panic!("expected New with tutorial template");
        };
        assert_eq!(title, "写一篇 教程");
        assert_eq!(template, Some(NewTemplate::Tutorial));
        Ok(())
    }

    #[test]
    fn parses_write_command() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse(["write".to_owned(), "写一篇关于读书的文章".to_owned()])?;
        let Command::Write { idea } = options.command else {
            panic!("expected Write");
        };
        assert_eq!(idea, "写一篇关于读书的文章");
        Ok(())
    }

    #[test]
    fn parses_draft_from_inbox_command() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse([
            "draft-from-inbox".to_owned(),
            "Inbox/Feishu/demo.md".to_owned(),
        ])?;
        let Command::DraftFromInbox {
            input,
            preview,
            auto_push,
        } = options.command
        else {
            panic!("expected DraftFromInbox");
        };
        assert_eq!(input, PathBuf::from("Inbox/Feishu/demo.md"));
        assert_eq!(preview, PreviewOptions::default());
        assert!(!auto_push);
        Ok(())
    }

    #[test]
    fn parses_draft_from_inbox_with_preview_command() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse([
            "draft-from-inbox".to_owned(),
            "Inbox/Feishu/demo.md".to_owned(),
            "--preview".to_owned(),
        ])?;
        let Command::DraftFromInbox {
            input,
            preview,
            auto_push,
        } = options.command
        else {
            panic!("expected DraftFromInbox");
        };
        assert_eq!(input, PathBuf::from("Inbox/Feishu/demo.md"));
        assert_eq!(
            preview,
            PreviewOptions {
                enabled: true,
                open: true,
            }
        );
        assert!(!auto_push);
        Ok(())
    }

    #[test]
    fn parses_draft_from_inbox_with_preview_no_open_command()
    -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse([
            "draft-from-inbox".to_owned(),
            "Inbox/Feishu/demo.md".to_owned(),
            "--preview".to_owned(),
            "--no-open".to_owned(),
        ])?;
        let Command::DraftFromInbox {
            input,
            preview,
            auto_push,
        } = options.command
        else {
            panic!("expected DraftFromInbox");
        };
        assert_eq!(input, PathBuf::from("Inbox/Feishu/demo.md"));
        assert_eq!(
            preview,
            PreviewOptions {
                enabled: true,
                open: false,
            }
        );
        assert!(!auto_push);
        Ok(())
    }

    #[test]
    fn draft_from_inbox_no_open_requires_preview() {
        let err = Options::parse([
            "draft-from-inbox".to_owned(),
            "Inbox/Feishu/demo.md".to_owned(),
            "--no-open".to_owned(),
        ]);

        assert!(err.is_err());
    }

    #[test]
    fn parses_draft_from_inbox_with_push_command() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse([
            "draft-from-inbox".to_owned(),
            "Inbox/Feishu/demo.md".to_owned(),
            "--push".to_owned(),
        ])?;
        let Command::DraftFromInbox {
            input,
            preview,
            auto_push,
        } = options.command
        else {
            panic!("expected DraftFromInbox");
        };
        assert_eq!(input, PathBuf::from("Inbox/Feishu/demo.md"));
        assert_eq!(preview, PreviewOptions::default());
        assert!(auto_push);
        Ok(())
    }

    #[test]
    fn draft_from_inbox_push_conflicts_with_preview() {
        let err = Options::parse([
            "draft-from-inbox".to_owned(),
            "Inbox/Feishu/demo.md".to_owned(),
            "--preview".to_owned(),
            "--push".to_owned(),
        ]);

        assert!(err.is_err());
    }

    #[test]
    fn parses_expand_command() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse(["expand".to_owned(), "drafts/notes.md".to_owned()])?;
        let Command::Expand { article, suggest } = options.command else {
            panic!("expected Expand");
        };
        assert_eq!(article, PathBuf::from("drafts/notes.md"));
        assert!(!suggest);
        Ok(())
    }

    #[test]
    fn parses_polish_command() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse(["polish".to_owned(), "drafts/draft.md".to_owned()])?;
        let Command::Polish { article, suggest } = options.command else {
            panic!("expected Polish");
        };
        assert_eq!(article, PathBuf::from("drafts/draft.md"));
        assert!(!suggest);
        Ok(())
    }

    #[test]
    fn suggest_and_apply_suggestion_accept_trailing_json() -> Result<(), Box<dyn std::error::Error>>
    {
        let options = Options::parse([
            "polish".to_owned(),
            "--suggest".to_owned(),
            "a.md".to_owned(),
            "--json".to_owned(),
        ])?;
        assert!(options.json);
        assert_eq!(
            options.command,
            Command::Polish {
                article: PathBuf::from("a.md"),
                suggest: true
            }
        );
        assert!(options.command.has_structured_json_output());

        let options = Options::parse([
            "apply-suggestion".to_owned(),
            "a.suggestion.md".to_owned(),
            "--confirm".to_owned(),
            "--json".to_owned(),
        ])?;
        assert!(options.json);
        assert_eq!(
            options.command,
            Command::ApplySuggestion {
                suggestion: PathBuf::from("a.suggestion.md"),
                confirm: true
            }
        );
        Ok(())
    }

    #[test]
    fn parses_cards_command() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse(["cards".to_owned(), "ready/post.md".to_owned()])?;
        let Command::Cards { article, png, .. } = options.command else {
            panic!("expected Cards");
        };
        assert_eq!(article, PathBuf::from("ready/post.md"));
        assert!(!png, "默认只出计划，不截图");
        Ok(())
    }

    /// `--png` 在路径前还是后都必须生效：项目已统一允许 flag 前置，
    /// 只认后缀位置的写法会让 `cards --png a.md` 报「unknown command」。
    #[test]
    fn cards_png_flag_works_before_and_after_the_path() -> Result<(), Box<dyn std::error::Error>> {
        for argv in [
            [
                "cards".to_owned(),
                "ready/post.md".to_owned(),
                "--png".to_owned(),
            ],
            [
                "cards".to_owned(),
                "--png".to_owned(),
                "ready/post.md".to_owned(),
            ],
        ] {
            let options = Options::parse(argv.clone())?;
            let Command::Cards { article, png, .. } = options.command else {
                panic!("expected Cards: {argv:?}");
            };
            assert_eq!(article, PathBuf::from("ready/post.md"), "{argv:?}");
            assert!(png, "--png 必须被认出来: {argv:?}");
        }
        Ok(())
    }

    #[test]
    fn cards_rejects_an_unknown_flag() {
        // 拼错的 flag 不能当路径吞掉。
        let err = Options::parse([
            "cards".to_owned(),
            "ready/post.md".to_owned(),
            "--pngg".to_owned(),
        ])
        .expect_err("--pngg 应该报错");
        assert!(format!("{err}").contains("--pngg"), "{err}");
    }

    #[test]
    fn cards_command_supports_subcommand_json_suffix() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse([
            "cards".to_owned(),
            "ready/post.md".to_owned(),
            "--json".to_owned(),
        ])?;
        let Command::Cards { article, png, .. } = options.command else {
            panic!("expected Cards");
        };
        assert_eq!(article, PathBuf::from("ready/post.md"));
        assert!(!png);
        assert!(options.json);
        Ok(())
    }

    #[test]
    fn parses_ship_command() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse(["ship".to_owned(), "drafts/post.md".to_owned()])?;
        let Command::Ship { article, .. } = options.command else {
            panic!("expected Ship");
        };
        assert_eq!(article, PathBuf::from("drafts/post.md"));
        Ok(())
    }

    #[test]
    fn parses_ship_with_ai_flag() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse([
            "ship".to_owned(),
            "drafts/post.md".to_owned(),
            "--ai".to_owned(),
        ])?;
        let Command::ShipAi { article, .. } = options.command else {
            panic!("expected ShipAi");
        };
        assert_eq!(article, PathBuf::from("drafts/post.md"));
        Ok(())
    }

    #[test]
    fn parses_ship_with_style() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse([
            "ship".to_owned(),
            "drafts/post.md".to_owned(),
            "--style".to_owned(),
            "dark".to_owned(),
        ])?;
        let Command::Ship { style, .. } = options.command else {
            panic!("expected Ship");
        };
        assert_eq!(style, Some("dark".to_owned()));
        Ok(())
    }

    #[test]
    fn parses_ship_style_and_ai() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse([
            "ship".to_owned(),
            "drafts/post.md".to_owned(),
            "--style".to_owned(),
            "warm".to_owned(),
            "--ai".to_owned(),
        ])?;
        let Command::ShipAi { style, .. } = options.command else {
            panic!("expected ShipAi with style");
        };
        assert_eq!(style, Some("warm".to_owned()));
        Ok(())
    }

    #[test]
    fn new_requires_title() {
        let err = Options::parse(["new".to_owned()]);
        assert!(err.is_err());
    }

    #[test]
    fn write_requires_idea() {
        let err = Options::parse(["write".to_owned()]);
        assert!(err.is_err());
    }

    #[test]
    fn parses_login_with_temporary_profile() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse(["login".to_owned(), "--temporary-profile".to_owned()])?;

        assert_eq!(
            options.command,
            Command::Login {
                temporary_profile: true,
            }
        );
        Ok(())
    }

    #[test]
    fn channels_publish_requires_mode() {
        // 必须二选一：--probe 只读探测，或 <package-dir>（可加 --execute 真发）。
        assert!(Options::parse(["channels-publish".to_owned()]).is_err());
        // --execute 单独给（无包目录）必须拒绝，避免误以为能直接发。
        assert!(Options::parse(["channels-publish".to_owned(), "--execute".to_owned()]).is_err());
        // --probe 与 --execute 互斥。
        assert!(
            Options::parse([
                "channels-publish".to_owned(),
                "--probe".to_owned(),
                "--execute".to_owned(),
            ])
            .is_err()
        );
    }

    #[test]
    fn parses_channels_publish_execute_with_browser_flags() -> Result<(), Box<dyn std::error::Error>>
    {
        let options = Options::parse([
            "channels-publish".to_owned(),
            "/tmp/channels-pkg".to_owned(),
            "--execute".to_owned(),
            "--headed".to_owned(),
            "--temporary-profile".to_owned(),
        ])?;
        assert_eq!(
            options.command,
            Command::ChannelsPublishExecute {
                package: PathBuf::from("/tmp/channels-pkg"),
                article: None,
                headed: true,
                temporary_profile: true,
            }
        );
        assert!(options.command.has_structured_json_output());
        Ok(())
    }

    #[test]
    fn parses_twitter_publish_without_swallowing_the_command_name()
    -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse([
            "twitter-publish".to_owned(),
            "/tmp/card-1.png".to_owned(),
            "/tmp/card-2.png".to_owned(),
            "--text-file".to_owned(),
            "/tmp/tweet.txt".to_owned(),
            "--execute".to_owned(),
        ])?;
        assert_eq!(
            options.command,
            Command::TwitterPublish {
                media: vec![
                    PathBuf::from("/tmp/card-1.png"),
                    PathBuf::from("/tmp/card-2.png")
                ],
                text: None,
                text_file: Some(PathBuf::from("/tmp/tweet.txt")),
                execute: true,
                probe: false,
                headed: false,
                article: None,
            }
        );
        Ok(())
    }

    #[test]
    fn parses_channels_publish_plan_from_package_dir() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse([
            "channels-publish".to_owned(),
            "/tmp/channels-pkg".to_owned(),
        ])?;
        assert_eq!(
            options.command,
            Command::ChannelsPublish {
                package: PathBuf::from("/tmp/channels-pkg"),
            }
        );
        assert!(options.command.has_structured_json_output());
        Ok(())
    }

    #[test]
    fn parses_channels_publish_probe_with_browser_flags() -> Result<(), Box<dyn std::error::Error>>
    {
        let options = Options::parse([
            "channels-publish".to_owned(),
            "--probe".to_owned(),
            "--headed".to_owned(),
            "--temporary-profile".to_owned(),
        ])?;
        assert_eq!(
            options.command,
            Command::ChannelsPublishProbe {
                headed: true,
                temporary_profile: true,
            }
        );
        assert!(options.command.has_structured_json_output());
        Ok(())
    }

    #[test]
    fn parses_wechat_health_with_browser_flags() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse([
            "wechat-health".to_owned(),
            "--headed".to_owned(),
            "--temporary-profile".to_owned(),
        ])?;

        assert_eq!(
            options.command,
            Command::WechatHealth {
                headed: true,
                temporary_profile: true,
            }
        );
        Ok(())
    }

    #[test]
    fn parses_channels_doctor_with_browser_flags() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse([
            "channels-doctor".to_owned(),
            "--headed".to_owned(),
            "--temporary-profile".to_owned(),
        ])?;
        assert_eq!(
            options.command,
            Command::ChannelsHealth {
                headed: true,
                temporary_profile: true,
            }
        );
        Ok(())
    }

    #[test]
    fn parses_configure_with_temporary_profile() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse([
            "configure".to_owned(),
            "--temporary-profile".to_owned(),
            "--headed".to_owned(),
        ])?;

        assert_eq!(
            options.command,
            Command::Configure {
                steps: vec![],
                headed: true,
                temporary_profile: true,
                evidence_dir: None,
                title: None,
            }
        );
        Ok(())
    }

    #[test]
    fn parses_configure_with_evidence_dir() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse([
            "configure".to_owned(),
            "--headed".to_owned(),
            "--evidence-dir".to_owned(),
            "docs/first-run-evidence/wechat".to_owned(),
            "yulan".to_owned(),
        ])?;

        assert_eq!(
            options.command,
            Command::Configure {
                steps: vec!["yulan".to_owned()],
                headed: true,
                temporary_profile: false,
                evidence_dir: Some(PathBuf::from("docs/first-run-evidence/wechat")),
                title: None,
            }
        );
        Ok(())
    }

    /// `configure <step>..` accepts a fixed set of step names; a typo used to
    /// be collected as a step that never matches any `run_step` guard, so the
    /// step silently did not run while `configure` still reported success.
    #[test]
    fn configure_rejects_unknown_step() {
        for bogus in ["zanshangg", "YUANZHUANG", "clips", "原创"] {
            let err = Options::parse(vec!["configure".to_owned(), bogus.to_owned()]).unwrap_err();
            assert!(
                matches!(err, AppError::UnknownCommand(_)),
                "step {bogus:?} should be rejected, got {err:?}"
            );
        }
    }

    #[test]
    fn configure_accepts_every_known_step() -> Result<(), Box<dyn std::error::Error>> {
        let steps = [
            "yuanzhuang",
            "zanshang",
            "liuyan",
            "chuangzuo",
            "moban",
            "yulan",
        ];
        let args: Vec<String> = std::iter::once("configure".to_owned())
            .chain(steps.iter().map(|s| (*s).to_owned()))
            .collect();
        let options = Options::parse(args)?;
        match options.command {
            Command::Configure { steps: parsed, .. } => assert_eq!(parsed, steps),
            other => panic!("expected Configure, got {other:?}"),
        }
        Ok(())
    }

    #[test]
    fn parses_test_yulan_with_appmsgid() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse([
            "test-yulan".to_owned(),
            "--appmsgid".to_owned(),
            "100020536".to_owned(),
        ])?;
        match options.command {
            Command::TestYulan { appmsgid, .. } => {
                assert_eq!(appmsgid.as_deref(), Some("100020536"))
            }
            other => panic!("expected TestYulan, got {other:?}"),
        }
        Ok(())
    }

    #[test]
    fn parses_test_yulan_with_temporary_profile() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse(["test-yulan".to_owned(), "--temporary-profile".to_owned()])?;

        assert_eq!(
            options.command,
            Command::TestYulan {
                headed: false,
                temporary_profile: true,
                title: None,
                to_wxname: None,
                tupian: false,
                collection: None,
                output: None,
                appmsgid: None,
            }
        );
        Ok(())
    }

    #[test]
    fn parses_test_yulan_with_title() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse([
            "test-yulan".to_owned(),
            "--title".to_owned(),
            "AI · Web3 最新日报｜2026-07-14".to_owned(),
        ])?;

        assert_eq!(
            options.command,
            Command::TestYulan {
                headed: false,
                temporary_profile: false,
                title: Some("AI · Web3 最新日报｜2026-07-14".to_owned()),
                to_wxname: None,
                tupian: false,
                collection: None,
                output: None,
                appmsgid: None,
            }
        );
        Ok(())
    }

    #[test]
    fn parses_tupian_commands_with_collection_and_guards() -> Result<(), Box<dyn std::error::Error>>
    {
        let options = Options::parse([
            "test-yulan".to_owned(),
            "--tupian".to_owned(),
            "--title".to_owned(),
            "贴图A".to_owned(),
            "--collection".to_owned(),
            "合集A".to_owned(),
            "--output".to_owned(),
            "qr.png".to_owned(),
        ])?;
        assert_eq!(
            options.command,
            Command::TestYulan {
                headed: false,
                temporary_profile: false,
                title: Some("贴图A".to_owned()),
                to_wxname: None,
                tupian: true,
                collection: Some("合集A".to_owned()),
                output: Some("qr.png".to_owned()),
                appmsgid: None,
            }
        );

        let options = Options::parse([
            "publish-tupian".to_owned(),
            "--title".to_owned(),
            "贴图A".to_owned(),
            "--collection".to_owned(),
            "合集A".to_owned(),
            "--force".to_owned(),
        ])?;
        assert_eq!(
            options.command,
            Command::PublishTupian {
                title: Some("贴图A".to_owned()),
                temporary_profile: false,
                collection: Some("合集A".to_owned()),
                force: true,
            }
        );

        let options = Options::parse([
            "inspect-tupian".to_owned(),
            "--title".to_owned(),
            "贴图A".to_owned(),
        ])?;
        assert_eq!(
            options.command,
            Command::InspectTupian {
                title: Some("贴图A".to_owned()),
                temporary_profile: false,
            }
        );
        Ok(())
    }

    #[test]
    fn parses_step_test_with_temporary_profile() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse([
            "step-test".to_owned(),
            "--temporary-profile".to_owned(),
            "--headed".to_owned(),
        ])?;

        assert_eq!(
            options.command,
            Command::StepTest {
                headed: true,
                temporary_profile: true,
            }
        );
        Ok(())
    }

    #[test]
    fn structured_json_output_is_declared_by_command() {
        assert!(Command::Doctor.has_structured_json_output());
        assert!(
            Command::IntakeFeishu {
                source: FeishuIntakeSource::Latest,
                draft: true,
                preview: PreviewOptions::default(),
                auto_push: false,
            }
            .has_structured_json_output()
        );
        assert!(
            Command::IntakePhotos {
                inputs: vec![PathBuf::from("photos")],
                analyze_images: false,
                draft: true,
                preview: PreviewOptions::default(),
                auto_push: false,
            }
            .has_structured_json_output()
        );
        assert!(
            !Command::IntakeFeishu {
                source: FeishuIntakeSource::Latest,
                draft: false,
                preview: PreviewOptions::default(),
                auto_push: false,
            }
            .has_structured_json_output()
        );
        assert!(
            !Command::Init {
                path: PathBuf::from("moonpub.toml"),
                yes: false,
            }
            .has_structured_json_output()
        );
    }
}
