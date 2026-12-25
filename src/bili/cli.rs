//! `moonpub bili <sub>` 的参数解析与执行。
//!
//! 一个命令带子命令，而不是给每个能力开一个顶层命令：命令注册表已到 60 项，
//! 对外文档口径是「60+」（上限 69），再开六个顶层命令会把那句话撑破。
//!
//! # 凭据只在需要时读
//!
//! 公开只读能力（搜索 / 热门 / 详情）**不读 `BILI_COOKIE`**：不需要，也不该
//! 把 `SESSDATA` 顺手发给一个公开接口。[`account_for`] 把这条写死成结构，
//! 而不是靠每个调用点自觉。

use std::path::PathBuf;

use serde_json::Value;

use crate::cli::flag_value;
use crate::error::AppError;

use super::article::{self, ArticlePlan};
use super::auth::{BiliAccount, COOKIE_ENV};
use super::client::BiliClient;
use super::image_post::{self, PostImagesPlan};
use super::login;
use super::publish::{self, SubmitPlan};
use super::subtitle;
use super::{Risk, upload};

/// 热门榜单页条数上限。
///
/// B 站没有公开文档写死这个值；设上限是为了别让一条命令把分页当扫描用。
const POPULAR_MAX_SIZE: u32 = 50;

/// bvid 长度上限。B 站 bvid 目前恒为 12 位（`BV` + 10 位）。
///
/// 前缀检查拦得住 aid 和完整 URL（它们不以 `BV` 开头），拦不住的是「BV 号后面
/// 还粘着东西」：`BV1mNkBzrEKM?spm_id_from=...`、`BV1mNkBzrEKM 标题` 都会一路发到
/// 上游，再换回一句读不懂的接口错误。cobalt 的 `service-patterns.js` 给每个服务
/// 都在模式匹配之外再卡一次长度上限（bilibili 那条是 `comId.length <= 12`），
/// 就是同一个道理：形状对不对和长度对不对是两件事。
///
/// 留到 16 而不是钉死 12：B 站若加长 bvid，本地不该先于平台把用户拦下。
const BVID_MAX_LEN: usize = 16;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BiliCommand {
    Search {
        keyword: String,
        page: u32,
    },
    Popular {
        page: u32,
        size: u32,
    },
    View {
        bvid: String,
    },
    /// 把平台已有的字幕变成带时间戳的 Markdown 文稿。
    ///
    /// 落在 [`Risk::PrivateRead`]：AI 字幕要登录后才会生成，不带登录态时绝大多数
    /// 知识类视频会回一个空字幕轨。
    Subtitle {
        bvid: String,
        page: u32,
    },
    Whoami,
    Stat {
        what: StatWhat,
    },
    Login,
    Submit(SubmitPlan),
    PostImages(PostImagesPlan),
    /// B 站专栏长文：先存草稿，再提交审核；默认只预演。
    Article(ArticlePlan),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatWhat {
    Up,
    Trend,
    Source,
    Article,
}

impl StatWhat {
    fn parse(raw: &str) -> Result<Self, AppError> {
        match raw {
            "up" => Ok(Self::Up),
            "trend" => Ok(Self::Trend),
            "source" => Ok(Self::Source),
            "article" => Ok(Self::Article),
            other => Err(AppError::UnknownOption(format!("--what {other}"))),
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Up => "up",
            Self::Trend => "trend",
            Self::Source => "source",
            Self::Article => "article",
        }
    }
}

impl BiliCommand {
    /// 这个子命令的风险级别。输出里的 `risk:` 行与「要不要登录」都从它取。
    pub(crate) fn risk(&self) -> Risk {
        match self {
            Self::Search { .. } | Self::Popular { .. } | Self::View { .. } => Risk::PublicRead,
            Self::Whoami | Self::Stat { .. } | Self::Subtitle { .. } => Risk::PrivateRead,
            Self::Login => Risk::Session,
            Self::Submit(_) | Self::PostImages(_) | Self::Article(_) => Risk::Mutating,
        }
    }
}

pub(crate) fn parse_bili_command(args: &[String]) -> Result<BiliCommand, AppError> {
    let Some(sub) = args.first() else {
        return Err(AppError::MissingValue(
            "bili <login|search|popular|view|subtitle|whoami|stat|submit|images|article>",
        ));
    };

    match sub.as_str() {
        "login" => parse_login(&args[1..]),
        "search" => parse_search(&args[1..]),
        "popular" => parse_popular(&args[1..]),
        "view" => parse_view(&args[1..]),
        "subtitle" => parse_subtitle(&args[1..]),
        "whoami" => parse_whoami(&args[1..]),
        "stat" => parse_stat(&args[1..]),
        "submit" => parse_submit(&args[1..]),
        "images" => parse_post_images(&args[1..]),
        "article" => parse_article(&args[1..]),
        value => Err(AppError::UnknownCommand(format!("bili {value}"))),
    }
}

#[derive(Debug, Default)]
struct Tokens {
    positionals: Vec<String>,
    values: Vec<(&'static str, String)>,
    switches: Vec<&'static str>,
}

impl Tokens {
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

    /// 同一个开关的全部取值。`--image` 可以重复出现，`--page` 不行——
    /// 区别在 [`split`] 的 `repeatable` 里，不在这里猜。
    fn all_values(&self, name: &'static str) -> Vec<String> {
        self.values
            .iter()
            .filter(|(seen, _)| *seen == name)
            .map(|(_, value)| value.clone())
            .collect()
    }

    fn number(&self, name: &'static str) -> Result<Option<u32>, AppError> {
        match self.value(name) {
            Some(raw) => raw.parse().map(Some).map_err(|_| AppError::InvalidNumber {
                flag: name,
                value: raw.to_owned(),
            }),
            None => Ok(None),
        }
    }

    fn no_positionals(&self) -> Result<(), AppError> {
        match self.positionals.first() {
            Some(extra) => Err(AppError::UnknownCommand(extra.clone())),
            None => Ok(()),
        }
    }

    fn single_positional(&self, usage: &'static str) -> Result<String, AppError> {
        match self.positionals.as_slice() {
            [] => Err(AppError::MissingValue(usage)),
            [only] => Ok(only.clone()),
            [_, extra, ..] => Err(AppError::UnknownCommand(extra.clone())),
        }
    }
}

/// 拆参数：位置参数、带值开关、布尔开关。
///
/// 与 `radar` 的拆法同形（各自独立实现，不共享代码——两个模块的规则一旦
/// 互相引用，改一边就会悄悄改到另一边）。开关后面跟另一个开关、重复开关、
/// 未知开关都报错，而不是静默丢弃：旧式手写循环正是那样把
/// `--page --size` 解析成了 `page = "--size"`。
///
/// `repeatable` 里的开关允许重复（`--image a.jpg --image b.jpg`）；不在里面的
/// 重复出现一律报错——`--page 1 --page 2` 到底听谁的，不该由解析器猜。
fn split(
    args: &[String],
    value_flags: &[&'static str],
    bool_flags: &[&'static str],
    repeatable: &[&'static str],
) -> Result<Tokens, AppError> {
    let mut tokens = Tokens::default();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        if let Some(&name) = value_flags.iter().find(|flag| **flag == arg.as_str()) {
            if !repeatable.contains(&name) && tokens.values.iter().any(|(seen, _)| *seen == name) {
                return Err(AppError::UnknownOption(format!("{name} (repeated)")));
            }
            let value = flag_value(&mut args, name)?;
            tokens.values.push((name, value));
        } else if let Some(&name) = bool_flags.iter().find(|flag| **flag == arg.as_str()) {
            if tokens.switches.contains(&name) {
                return Err(AppError::UnknownOption(format!("{name} (repeated)")));
            }
            tokens.switches.push(name);
        } else if arg.starts_with('-') {
            return Err(AppError::UnknownOption(arg.clone()));
        } else {
            tokens.positionals.push(arg.clone());
        }
    }
    Ok(tokens)
}

fn parse_search(args: &[String]) -> Result<BiliCommand, AppError> {
    let tokens = split(args, &["--page"], &[], &[])?;
    // 数字开关先验：`search --page kw` 里 `kw` 是被 `--page` 吃掉的关键词，
    // 此时「缺关键词」和「值不是数字」同时成立，先验数字才会指向真正的原因。
    let page = tokens.number("--page")?.unwrap_or(1);
    if page == 0 {
        return Err(AppError::InvalidNumber {
            flag: "--page",
            value: "0".to_owned(),
        });
    }
    let keyword = tokens.single_positional("bili search <keyword>")?;
    Ok(BiliCommand::Search { keyword, page })
}

fn parse_popular(args: &[String]) -> Result<BiliCommand, AppError> {
    let tokens = split(args, &["--page", "--size"], &[], &[])?;
    tokens.no_positionals()?;
    let page = tokens.number("--page")?.unwrap_or(1);
    if page == 0 {
        return Err(AppError::InvalidNumber {
            flag: "--page",
            value: "0".to_owned(),
        });
    }
    let size = tokens.number("--size")?.unwrap_or(20);
    if size == 0 || size > POPULAR_MAX_SIZE {
        return Err(AppError::InvalidNumber {
            flag: "--size",
            value: size.to_string(),
        });
    }
    Ok(BiliCommand::Popular { page, size })
}

fn parse_view(args: &[String]) -> Result<BiliCommand, AppError> {
    let tokens = split(args, &[], &[], &[])?;
    Ok(BiliCommand::View {
        bvid: require_bvid(&tokens, "bili view <bvid>")?,
    })
}

/// 位置参数必须是一个形状合格的 bvid。
///
/// `view` 与 `subtitle` 共用：前缀检查拦得住 aid 和完整 URL，拦不住「BV 号后面还
/// 粘着东西」，所以再卡一次长度上限（理由见 [`BVID_MAX_LEN`]）。抽出来是为了让两条
/// 命令的拒绝文案永远一字不差——两处各写一份，迟早只有一处跟着 bvid 形状一起改。
fn require_bvid(tokens: &Tokens, usage: &'static str) -> Result<String, AppError> {
    let bvid = tokens.single_positional(usage)?;
    if !bvid.starts_with("BV") {
        return Err(AppError::UnknownCommand(format!(
            "{bvid} (expected a bvid like BV1xx411c7mD; aid lookup is not supported)"
        )));
    }
    if bvid.len() > BVID_MAX_LEN {
        return Err(AppError::UnknownCommand(format!(
            "{bvid} (a bvid is 12 characters today, got {} — something is glued onto the id, e.g. a query string or a title)",
            bvid.len()
        )));
    }
    Ok(bvid)
}

fn parse_subtitle(args: &[String]) -> Result<BiliCommand, AppError> {
    let tokens = split(args, &["--page"], &[], &[])?;
    // 数字开关先验，理由同 `parse_search`：`subtitle --page BV1x` 里 `BV1x` 是被
    // `--page` 吃掉的 bvid，先验数字才会指向真正的原因。
    let page = tokens.number("--page")?.unwrap_or(1);
    if page == 0 {
        return Err(AppError::InvalidNumber {
            flag: "--page",
            value: "0".to_owned(),
        });
    }
    Ok(BiliCommand::Subtitle {
        bvid: require_bvid(&tokens, "bili subtitle <bvid>")?,
        page,
    })
}

fn parse_whoami(args: &[String]) -> Result<BiliCommand, AppError> {
    let tokens = split(args, &[], &[], &[])?;
    tokens.no_positionals()?;
    Ok(BiliCommand::Whoami)
}

/// `bili login` 不吃任何参数：它开一个浏览器等人扫码，没东西可配。
///
/// 位置参数一律报错而不是忽略——`bili login 扫码` 里那个词不会被当成账号或路径，
/// 但静默丢弃会让人以为它生效了。
fn parse_login(args: &[String]) -> Result<BiliCommand, AppError> {
    let tokens = split(args, &[], &[], &[])?;
    tokens.no_positionals()?;
    Ok(BiliCommand::Login)
}

fn parse_stat(args: &[String]) -> Result<BiliCommand, AppError> {
    let tokens = split(args, &["--what"], &[], &[])?;
    tokens.no_positionals()?;
    let what = match tokens.value("--what") {
        Some(raw) => StatWhat::parse(raw)?,
        None => StatWhat::Up,
    };
    Ok(BiliCommand::Stat { what })
}

const SUBMIT_VALUE_FLAGS: &[&str] = &[
    "--title",
    "--file",
    "--tid",
    "--desc",
    "--tag",
    "--cover",
    "--copyright",
    "--article",
];

fn parse_submit(args: &[String]) -> Result<BiliCommand, AppError> {
    let tokens = split(args, SUBMIT_VALUE_FLAGS, &["--execute"], &[])?;
    tokens.no_positionals()?;

    let tid = match tokens.value("--tid") {
        Some(raw) => raw.parse::<u16>().map_err(|_| AppError::InvalidNumber {
            flag: "--tid",
            value: raw.to_owned(),
        })?,
        None => 171,
    };
    let copyright = match tokens.value("--copyright") {
        Some(raw) => raw.parse::<u8>().map_err(|_| AppError::InvalidNumber {
            flag: "--copyright",
            value: raw.to_owned(),
        })?,
        None => 1,
    };

    Ok(BiliCommand::Submit(SubmitPlan {
        title: tokens.require("--title")?,
        file: PathBuf::from(tokens.require("--file")?),
        tid,
        desc: tokens.value("--desc").unwrap_or_default().to_owned(),
        tag: tokens.value("--tag").unwrap_or_default().to_owned(),
        copyright,
        cover: tokens.value("--cover").map(PathBuf::from),
        execute: tokens.switches.contains(&"--execute"),
        article: tokens.value("--article").map(PathBuf::from),
    }))
}

/// 子命令名是 `images` 而不是 `post-images`：usage 里的 `<a|b|c>` 变体
/// 全是单词（见 `radar`），`help::tests::usage_variants_that_punt_details_are_all_in_notes`
/// 按非字母数字分词去 notes 里找变体，带连字符的名字会被切成两个词。
/// 命名跟随惯例，不去改那道守卫。
const POST_IMAGES_VALUE_FLAGS: &[&str] = &["--text", "--image", "--article"];
const POST_IMAGES_REPEATABLE: &[&str] = &["--image"];

fn parse_post_images(args: &[String]) -> Result<BiliCommand, AppError> {
    let tokens = split(
        args,
        POST_IMAGES_VALUE_FLAGS,
        &["--execute"],
        POST_IMAGES_REPEATABLE,
    )?;
    tokens.no_positionals()?;

    let images: Vec<PathBuf> = tokens
        .all_values("--image")
        .into_iter()
        .map(PathBuf::from)
        .collect();
    // 解析阶段就拦：命令形状（至少一张图）不该等到校验阶段才说。
    if images.is_empty() {
        return Err(AppError::MissingValue("--image"));
    }

    Ok(BiliCommand::PostImages(PostImagesPlan {
        text: tokens.require("--text")?,
        images,
        execute: tokens.switches.contains(&"--execute"),
        article: tokens.value("--article").map(PathBuf::from),
    }))
}

const ARTICLE_VALUE_FLAGS: &[&str] = &["--title", "--file", "--category", "--article"];

/// 专栏分类只收常见几个名字，其余直接给数字 ID；不猜「读书笔记」属于哪一类。
fn category_id(raw: Option<&str>) -> Result<String, AppError> {
    match raw.unwrap_or("学习") {
        "学习" | "learn" => Ok("34".to_owned()),
        "人文历史" => Ok("25".to_owned()),
        "生活" | "日常" => Ok("15".to_owned()),
        "数码" | "科技" => Ok("26".to_owned()),
        value if !value.is_empty() && value.chars().all(|ch| ch.is_ascii_digit()) => {
            Ok(value.to_owned())
        }
        value => Err(AppError::UnknownOption(format!("--category {value}"))),
    }
}

fn parse_article(args: &[String]) -> Result<BiliCommand, AppError> {
    let tokens = split(
        args,
        ARTICLE_VALUE_FLAGS,
        &["--execute", "--draft-only"],
        &[],
    )?;
    tokens.no_positionals()?;
    Ok(BiliCommand::Article(ArticlePlan {
        title: tokens.require("--title")?,
        file: PathBuf::from(tokens.require("--file")?),
        category: category_id(tokens.value("--category"))?,
        draft_only: tokens.switches.contains(&"--draft-only"),
        execute: tokens.switches.contains(&"--execute"),
        article: tokens.value("--article").map(PathBuf::from),
    }))
}

/// 这个风险级别要不要读凭据。
///
/// 公开只读**不读**：`SESSDATA` 没必要、也不该出现在公开接口的请求里。
pub(crate) fn account_for(risk: Risk) -> Result<Option<BiliAccount>, AppError> {
    if !risk.requires_login() {
        return Ok(None);
    }
    Ok(Some(BiliAccount::from_env()?))
}

/// 会改状态的能力必须显式 `--execute`：不带就是预演。
///
/// `run_submit` 与 `run_post_images` 共用这一条判据。写成 `risk.mutates() && !execute`
/// 而不是直接 `!execute`：`mutates()` 是单一真源，将来多一个「不改状态但也该预演」的
/// 命令时，这里不会悄悄把它变成必须 `--execute`。两处各写一份的话，迟早只有一处跟着改。
///
/// 变异测试实测这行的两个算子都存活过（`&&`→`||` 让 `--execute` 静默失效、永远预演；
/// `!execute`→`execute` 让不带开关的预演变成真上传）——两条命令的解析测试只断言
/// `plan.execute` 的值，没有一条断言护栏自己怎么判。
fn is_dry_run(risk: Risk, execute: bool) -> bool {
    risk.mutates() && !execute
}

/// `BILI_COOKIE` 有值且不是空白，才算环境里配了凭据。
///
/// 空白串不算：`export BILI_COOKIE=' '` 之后 `whoami` 该说「没配置」，而不是拿一个空
/// cookie 去请求上游、再换回一句读不懂的接口错误。
fn env_cookie_is_usable(value: Option<&str>) -> bool {
    value.is_some_and(|value| !value.trim().is_empty())
}

/// 两个来源都没有时 `whoami` 一个请求都不发。
///
/// 没有凭据可发，发出去的只会是一次必然失败的调用，而那句失败原因（「账号未登录」）
/// 会被读成「这个账号有问题」——其实是没配。
fn has_no_credentials(from_env: bool, from_session: bool) -> bool {
    !from_env && !from_session
}

pub(crate) fn run_bili(command: &BiliCommand) -> Result<String, AppError> {
    match command {
        BiliCommand::Search { keyword, page } => {
            let mut client = BiliClient::new(account_for(command.risk())?);
            let data = client.search_video(keyword, *page)?;
            Ok(render_search(keyword, *page, &data))
        }
        BiliCommand::Popular { page, size } => {
            let mut client = BiliClient::new(account_for(command.risk())?);
            let data = client.popular(*page, *size)?;
            Ok(render_popular(*page, *size, &data))
        }
        BiliCommand::View { bvid } => {
            let mut client = BiliClient::new(account_for(command.risk())?);
            let data = client.video_view(bvid)?;
            Ok(render_view(bvid, &data))
        }
        BiliCommand::Subtitle { bvid, page } => run_subtitle(bvid, *page),
        BiliCommand::Whoami => run_whoami(),
        BiliCommand::Stat { what } => run_stat(*what),
        BiliCommand::Login => run_login(),
        BiliCommand::Submit(plan) => run_submit(plan),
        BiliCommand::PostImages(plan) => run_post_images(plan),
        BiliCommand::Article(plan) => run_article(plan),
    }
}

/// 字幕文稿本身就是产物：stdout 上不插任何诊断行。
///
/// 其余 bili 命令都以 `risk: ...` 开头，这条**故意不印**——文稿会被复制进笔记、
/// 喂给别的命令或直接重定向成文件，第一行变成一句不相干的诊断，等于把「素材」和
/// 「诊断」搅在一起。风险级别仍然由 [`BiliCommand::risk`] 决定要不要读凭据，输出里
/// 没有那行不影响分级。
fn run_subtitle(bvid: &str, page: u32) -> Result<String, AppError> {
    let account = account_for(Risk::PrivateRead)?;
    let mut client = BiliClient::new(account);
    subtitle::fetch_markdown(&mut client, bvid, page)
}

fn run_login() -> Result<String, AppError> {
    // 登录失败的原因（没 Chrome、超时、扫码没完成）都是浏览器自动化层面的，
    // 不是 B 站接口返回的错误码，所以不走 `BiliApi`——后者会把 `code 0` 印给人看。
    let message =
        login::login().map_err(|message| AppError::PlatformAutomationFailed { message })?;
    Ok(format!("risk: {}\n{message}\n", Risk::Session.label()))
}

fn run_whoami() -> Result<String, AppError> {
    let from_env = env_cookie_is_usable(std::env::var(COOKIE_ENV).ok().as_deref());
    let from_session = login::saved_session_header().is_some();
    if has_no_credentials(from_env, from_session) {
        return Ok(format!(
            "risk: {}\nnot configured: no {COOKIE_ENV} and no saved session, so nothing was sent\n  run `moonpub bili login` to scan a QR code in a dedicated Chrome profile\n  or export {COOKIE_ENV}='<the whole Cookie header from a logged-in bilibili.com tab>'\n",
            Risk::PrivateRead.label()
        ));
    }

    // 凭据存在但坏了（缺 SESSDATA / bili_jct）必须报错，不能装没事；
    // `resolve` 也不会因为「另有一份好的登录态」就静默换账号。
    let (account, source) = BiliAccount::resolve()?;
    let redacted = account.redacted();
    let mut client = BiliClient::new(Some(account));
    let logged_in = client.is_logged_in()?;

    Ok(format!(
        "risk: {}\naccount: {redacted}\nsource: {}\nlogged in: {logged_in}\n",
        Risk::PrivateRead.label(),
        source.label()
    ))
}

fn run_stat(what: StatWhat) -> Result<String, AppError> {
    let account = account_for(Risk::PrivateRead)?.ok_or(AppError::MissingEnvVar(COOKIE_ENV))?;
    let mut client = BiliClient::new(Some(account));
    let data = match what {
        StatWhat::Up => client.up_stat()?,
        StatWhat::Trend => client.video_trend()?,
        StatWhat::Source => client.play_source()?,
        StatWhat::Article => client.article_stat()?,
    };
    Ok(format!(
        "risk: {}\nwhat: {}\n\n{}\n",
        Risk::PrivateRead.label(),
        what.name(),
        pretty(&data)
    ))
}

fn run_submit(plan: &SubmitPlan) -> Result<String, AppError> {
    // 校验在预演与执行之前：预演报同样的错，才不会让人先上传再回头改参数。
    publish::validate(plan)?;
    // 会改状态的能力必须显式 --execute；判据见 [`is_dry_run`]。
    if is_dry_run(Risk::Mutating, plan.execute) {
        return Ok(publish::render_plan(plan));
    }
    // 广告法高危词硬闸：只拦执行，不拦上面的预演；放在读凭据/碰网络之前。
    publish::execute_copy_risk_gate(plan)?;

    let account = account_for(Risk::Mutating)?.ok_or(AppError::MissingEnvVar(COOKIE_ENV))?;
    let client = BiliClient::new(Some(account));

    let cover_url = match &plan.cover {
        Some(path) => publish::upload_cover(&client, client.require_account()?, path)?,
        None => String::new(),
    };

    let file_name = plan
        .file
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("video")
        .to_owned();
    let size = std::fs::metadata(&plan.file)
        .map_err(|source| AppError::BiliApi {
            code: 0,
            message: format!("cannot stat {}: {source}", plan.file.display()),
            voucher: false,
        })?
        .len();

    let bucket = upload::preupload(&client, &file_name, size)?;
    let key = upload::upload(&client, &bucket, &plan.file)?;
    let studio = publish::studio_json(plan, &key, &cover_url);
    let data = publish::submit(&client, client.require_account()?, &studio)?;

    Ok(render_submit(&data))
}

fn run_post_images(plan: &PostImagesPlan) -> Result<String, AppError> {
    // 校验在预演与执行之前：预演报同样的错，才不会让人先传图再回头改参数。
    image_post::validate(plan)?;
    // 会改状态的能力必须显式 --execute；判据见 [`is_dry_run`]。
    if is_dry_run(Risk::Mutating, plan.execute) {
        return Ok(image_post::render_plan(plan));
    }
    // 广告法高危词硬闸：只拦执行，不拦上面的预演；放在读凭据/碰网络之前。
    image_post::execute_copy_risk_gate(plan)?;

    let account = account_for(Risk::Mutating)?.ok_or(AppError::MissingEnvVar(COOKIE_ENV))?;
    let client = BiliClient::new(Some(account));
    let data = image_post::run(&client, client.require_account()?, plan)?;

    Ok(image_post::render_posted(&data))
}

fn run_article(plan: &ArticlePlan) -> Result<String, AppError> {
    let body = article::prepare(plan)?;
    if is_dry_run(Risk::Mutating, plan.execute) {
        return Ok(article::render_plan(plan, &body));
    }
    // AI 声明硬闸：只拦执行，不拦上面的预演；排在文案高危词拒绝之前，都在读凭据 / 碰网络之前。
    article::execute_ai_declaration_gate(&body)?;
    // 广告法高危词硬闸：只拦执行，不拦上面的预演；放在读凭据/碰网络之前。
    article::execute_copy_risk_gate(&body)?;
    // 站外导流与联系方式硬闸：排在文案高危词闸之后、读凭据 / 碰网络之前。
    article::execute_diversion_gate(&body)?;
    let account = account_for(Risk::Mutating)?.ok_or(AppError::MissingEnvVar(COOKIE_ENV))?;
    let client = BiliClient::new(Some(account));
    let data = article::run(&client, client.require_account()?, plan)?;
    Ok(render_article(plan, &data))
}

fn render_article(plan: &ArticlePlan, data: &Value) -> String {
    let mut out = format!("risk: {}\n", Risk::Mutating.label());
    if plan.draft_only {
        out.push_str("draft saved (not submitted):\n");
    } else {
        out.push_str("article submitted:\n");
    }
    out.push_str(&format!("draft aid: {}\n", pretty_text(data, "/draft_aid")));
    out.push_str(&format!("edit url: {}\n", pretty_text(data, "/edit_url")));
    out.push_str(&format!("category: {}\n", pretty_text(data, "/category")));
    out.push_str(&format!(
        "visible chars: {}\n",
        pretty_text(data, "/visible_chars")
    ));
    if !plan.draft_only {
        out.push_str(&format!("cvid: {}\n", pretty_text(data, "/cvid")));
        out.push_str(&format!("state: {}\n", pretty_text(data, "/state")));
        out.push_str(&format!("url: {}\n", pretty_text(data, "/url")));
        out.push_str(
            "state -2 means pending review; the URL only goes live after B 站 approves it.\n",
        );
    }
    out
}

fn pretty_text(value: &Value, path: &str) -> String {
    value
        .pointer(path)
        .map(|v| match v {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        })
        .unwrap_or_else(|| "?".to_owned())
}

// ── 输出 ────────────────────────────────────────────────────────────────────

fn pretty(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string())
}

fn strip_tags(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut inside = false;
    for ch in raw.chars() {
        match ch {
            '<' => inside = true,
            '>' => inside = false,
            _ if !inside => out.push(ch),
            _ => {}
        }
    }
    out
}

fn text(value: &Value, path: &str) -> Option<String> {
    // 空串当缺失：B 站用 `""` 表示「这个字段没有」，而不是省略它。
    value
        .pointer(path)
        .and_then(Value::as_str)
        .map(strip_tags)
        .filter(|text| !text.trim().is_empty())
}

fn number(value: &Value, path: &str) -> Option<i64> {
    value.pointer(path).and_then(Value::as_i64)
}

fn render_search(keyword: &str, page: u32, data: &Value) -> String {
    let mut out = format!(
        "risk: {}\nkeyword: {keyword}  page: {page}\n",
        Risk::PublicRead.label()
    );

    let Some(items) = data.get("result").and_then(Value::as_array) else {
        out.push_str("no `result` array in the response — the shape changed; raw data follows\n\n");
        out.push_str(&pretty(data));
        out.push('\n');
        return out;
    };
    if items.is_empty() {
        out.push_str("no results on this page\n");
        return out;
    }

    out.push_str(&format!("results: {}\n", items.len()));
    let mut not_videos = 0_usize;
    for (index, item) in items.iter().enumerate() {
        // B 站会把课堂结果（`type: "ketang"`）混进 `search_type=video`：它们有
        // 标题和播放数，但 `bvid` 是空串而不是缺失。打成空白列看着像渲染坏了，
        // 而 `bili view` 又打不开它们，所以这里标出类型并在末尾说明。
        let head = match text(item, "/bvid") {
            Some(bvid) => bvid,
            None => {
                not_videos += 1;
                let kind = text(item, "/type").unwrap_or_else(|| "unknown".to_owned());
                format!("[{kind}]")
            }
        };
        out.push_str(&format!(
            "{}. {}  {}  — {}  播放 {}\n",
            index + 1,
            head,
            text(item, "/title").unwrap_or_else(|| "(no title)".to_owned()),
            text(item, "/author").unwrap_or_else(|| "(no author)".to_owned()),
            number(item, "/play").unwrap_or(0),
        ));
    }
    if not_videos > 0 {
        out.push_str(&format!(
            "\nnote: {not_videos} of {} results are not videos (no bvid); `bili view` cannot open them\n",
            items.len()
        ));
    }
    out
}

fn render_popular(page: u32, size: u32, data: &Value) -> String {
    let mut out = format!(
        "risk: {}\npage: {page}  size: {size}\n",
        Risk::PublicRead.label()
    );

    let Some(items) = data.get("list").and_then(Value::as_array) else {
        out.push_str("no `list` array in the response — the shape changed; raw data follows\n\n");
        out.push_str(&pretty(data));
        out.push('\n');
        return out;
    };
    if items.is_empty() {
        out.push_str("no items on this page\n");
        return out;
    }

    out.push_str(&format!("items: {}\n", items.len()));
    for (index, item) in items.iter().enumerate() {
        out.push_str(&format!(
            "{}. {}  {}  — {}  播放 {}  弹幕 {}\n",
            index + 1,
            text(item, "/bvid").unwrap_or_else(|| "(no bvid)".to_owned()),
            text(item, "/title").unwrap_or_else(|| "(no title)".to_owned()),
            text(item, "/owner/name").unwrap_or_else(|| "(no owner)".to_owned()),
            number(item, "/stat/view").unwrap_or(0),
            number(item, "/stat/danmaku").unwrap_or(0),
        ));
    }
    out
}

fn render_view(bvid: &str, data: &Value) -> String {
    let mut out = format!("risk: {}\nbvid: {bvid}\n", Risk::PublicRead.label());
    if data.is_null() {
        out.push_str("the endpoint returned no data\n");
        return out;
    }

    out.push_str(&format!(
        "title: {}\nowner: {}\nviews: {}  danmaku: {}  likes: {}\nduration: {}s\n",
        text(data, "/title").unwrap_or_else(|| "(no title)".to_owned()),
        text(data, "/owner/name").unwrap_or_else(|| "(no owner)".to_owned()),
        number(data, "/stat/view").unwrap_or(0),
        number(data, "/stat/danmaku").unwrap_or(0),
        number(data, "/stat/like").unwrap_or(0),
        number(data, "/duration").unwrap_or(0),
    ));
    if let Some(desc) = text(data, "/desc") {
        out.push_str(&format!("desc: {desc}\n"));
    }
    out
}

fn render_submit(data: &Value) -> String {
    let mut out = format!("risk: {}\n", Risk::Mutating.label());
    let bvid = data.get("bvid").and_then(Value::as_str);
    let aid = data.get("aid").and_then(Value::as_i64);
    out.push_str(&format!(
        "submitted: bvid={} aid={}\n",
        bvid.unwrap_or("(not returned)"),
        aid.map(|value| value.to_string())
            .unwrap_or_else(|| "(not returned)".to_owned()),
    ));
    if let Some(bvid) = bvid {
        out.push_str(&format!("url: https://www.bilibili.com/video/{bvid}\n"));
    }
    out.push_str(
        "\nthe archive is now in bilibili's review queue; this is not proof it was published\n",
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| item.to_string()).collect()
    }

    /// 没有子命令时的提示必须列出全部子命令，否则新增一个就没人知道。
    #[test]
    fn missing_subcommand_hint_lists_every_variant() {
        let err = parse_bili_command(&[]).expect_err("no subcommand is an error");
        let AppError::MissingValue(hint) = err else {
            panic!("expected MissingValue, got {err:?}");
        };
        for sub in [
            "login", "search", "popular", "view", "subtitle", "whoami", "stat", "submit", "images",
        ] {
            assert!(hint.contains(sub), "hint omits {sub}: {hint}");
        }
    }

    /// `subtitle` 的 `--page` 与位置参数顺序无关，且页码必须是正整数。
    #[test]
    fn subtitle_parses_its_page_flag_in_any_position() {
        for argv in [
            vec!["subtitle", "BV1xx411c7mD", "--page", "3"],
            vec!["subtitle", "--page", "3", "BV1xx411c7mD"],
        ] {
            assert_eq!(
                parse_bili_command(&args(&argv)).expect("subtitle"),
                BiliCommand::Subtitle {
                    bvid: "BV1xx411c7mD".to_owned(),
                    page: 3,
                },
                "argv={argv:?}"
            );
        }
        assert_eq!(
            parse_bili_command(&args(&["subtitle", "BV1xx411c7mD"])).expect("默认第 1 P"),
            BiliCommand::Subtitle {
                bvid: "BV1xx411c7mD".to_owned(),
                page: 1,
            }
        );

        let zero = parse_bili_command(&args(&["subtitle", "BV1xx411c7mD", "--page", "0"]))
            .expect_err("第 0 P 不存在");
        assert!(
            matches!(&zero, AppError::InvalidNumber { flag, .. } if *flag == "--page"),
            "got {zero:?}"
        );
    }

    #[test]
    fn unknown_subcommand_keeps_the_bili_prefix() {
        let err = parse_bili_command(&args(&["serch"])).expect_err("unknown subcommand");
        assert!(
            matches!(&err, AppError::UnknownCommand(value) if value == "bili serch"),
            "got {err:?}"
        );
    }

    /// 开关后面跟另一个开关不能被当成值——那会让 `--page --size` 变成
    /// `page = "--size"` 然后静默跑完。
    #[test]
    fn a_switch_cannot_be_the_value_of_another_switch() {
        for (argv, expected) in [
            (vec!["popular", "--page", "--size"], "--page"),
            (vec!["popular", "--size", "--page"], "--size"),
            (vec!["submit", "--title", "--file"], "--title"),
        ] {
            let err = parse_bili_command(&args(&argv)).expect_err("switch is not a value");
            let AppError::MissingValue(flag) = err else {
                panic!("argv={argv:?}: expected MissingValue, got {err:?}");
            };
            assert_eq!(flag, expected, "argv={argv:?}");
        }
    }

    /// `search --page kw`：`kw` 不是数字，但它同时也是唯一像关键词的 token。
    /// 报错必须指向 `--page`，而不是说「缺关键词」——后者会让人去改错的地方。
    #[test]
    fn a_non_numeric_switch_value_names_the_switch() {
        let err = parse_bili_command(&args(&["search", "--page", "kw"]))
            .expect_err("a non-numeric --page is an error");

        assert!(
            matches!(&err, AppError::InvalidNumber { flag, value } if *flag == "--page" && value == "kw"),
            "got {err:?}"
        );
    }

    #[test]
    fn unknown_and_repeated_switches_are_reported() {
        let err = parse_bili_command(&args(&["popular", "--typo"])).expect_err("unknown switch");
        assert!(matches!(&err, AppError::UnknownOption(v) if v == "--typo"));

        let err = parse_bili_command(&args(&["popular", "--page", "1", "--page", "2"]))
            .expect_err("repeated switch");
        assert!(matches!(&err, AppError::UnknownOption(v) if v.contains("--page")));
    }

    #[test]
    fn stray_positionals_are_reported() {
        let err = parse_bili_command(&args(&["popular", "stray.md"])).expect_err("stray path");
        assert!(matches!(&err, AppError::UnknownCommand(v) if v == "stray.md"));

        let err = parse_bili_command(&args(&["search", "one", "two"])).expect_err("two keywords");
        assert!(matches!(&err, AppError::UnknownCommand(v) if v == "two"));
    }

    /// 位置参数与开关顺序无关。
    #[test]
    fn search_is_order_independent() {
        let command = parse_bili_command(&args(&["search", "--page", "3", "读书"]))
            .expect("switch before keyword is valid");
        assert_eq!(
            command,
            BiliCommand::Search {
                keyword: "读书".to_owned(),
                page: 3
            }
        );
    }

    #[test]
    fn numbers_are_validated_against_the_flag_that_owns_them() {
        let err = parse_bili_command(&args(&["popular", "--size", "many"])).expect_err("bad size");
        let AppError::InvalidNumber { flag, value } = err else {
            panic!("expected InvalidNumber, got {err:?}");
        };
        assert_eq!(flag, "--size");
        assert_eq!(value, "many");

        assert!(parse_bili_command(&args(&["popular", "--page", "0"])).is_err());
        assert!(parse_bili_command(&args(&["popular", "--size", "0"])).is_err());
        assert!(
            parse_bili_command(&args(&[
                "popular",
                "--size",
                &(POPULAR_MAX_SIZE + 1).to_string()
            ]))
            .is_err()
        );

        // 上限本身必须可用：卡的是「超过」而不是「达到」。
        assert!(
            parse_bili_command(&args(&["popular", "--size", &POPULAR_MAX_SIZE.to_string()]))
                .is_ok(),
            "size 恰为上限 {} 必须通过",
            POPULAR_MAX_SIZE
        );
    }

    /// 只收 bvid：aid 查不到就是查不到，别让人以为拼个数字也能用。
    #[test]
    fn view_requires_a_bvid() {
        assert!(parse_bili_command(&args(&["view", "170001"])).is_err());
        assert_eq!(
            parse_bili_command(&args(&["view", "BV1xx411c7mD"])).expect("bvid"),
            BiliCommand::View {
                bvid: "BV1xx411c7mD".to_owned()
            }
        );
    }

    /// 以 `BV` 开头但超长的输入是「BV 号后面粘了东西」，不是 id。
    ///
    /// 前缀检查拦不住这一类：粘 `BV1mNkBzrEKM?spm_id_from=...` 或 `BV1mNkBzrEKM 标题`
    /// 以前会一路发到上游，再换回一句读不懂的接口错误。上限留到 16 而不是钉死 12，
    /// 所以今天的 12 位 bvid 不会被误伤。
    #[test]
    fn view_rejects_a_bvid_with_trailing_junk() {
        for glued in [
            "BV1mNkBzrEKM?spm_id_from=333.1007",
            "BV1mNkBzrEKM 标题",
            "BV1mNkBzrEKM/BV1mNkBzrEKM",
        ] {
            let err = parse_bili_command(&args(&["view", glued])).expect_err("glued id");
            assert!(
                matches!(&err, AppError::UnknownCommand(v) if v.contains("glued onto the id")),
                "{glued} should be rejected, got {err:?}"
            );
        }
        assert!(parse_bili_command(&args(&["view", "BV1mNkBzrEKM"])).is_ok());

        // 恰好等于上限的 bvid 必须可用：上限留到 16 而不是钉死 12，就是为了不误伤将来
        // 更长的 bvid 形状。两条命令共用 `require_bvid`，所以两处都要过。
        let at_limit = format!("BV{}", "1".repeat(BVID_MAX_LEN - 2));
        assert_eq!(at_limit.len(), BVID_MAX_LEN);
        for sub in ["view", "subtitle"] {
            assert!(
                parse_bili_command(&args(&[sub, &at_limit])).is_ok(),
                "{sub} {at_limit} 恰为上限，必须通过"
            );
        }
    }

    #[test]
    fn stat_defaults_to_up_and_rejects_unknown_kinds() {
        assert_eq!(
            parse_bili_command(&args(&["stat"])).expect("default"),
            BiliCommand::Stat { what: StatWhat::Up }
        );
        assert_eq!(
            parse_bili_command(&args(&["stat", "--what", "source"])).expect("source"),
            BiliCommand::Stat {
                what: StatWhat::Source
            }
        );
        assert!(parse_bili_command(&args(&["stat", "--what", "nope"])).is_err());
    }

    /// `--execute` 是布尔开关：默认必须是 false。
    #[test]
    fn submit_is_dry_run_unless_execute_is_passed() {
        let dry = parse_bili_command(&args(&["submit", "--title", "标题", "--file", "a.mp4"]))
            .expect("dry run");
        let BiliCommand::Submit(plan) = dry else {
            panic!("expected Submit");
        };
        assert!(!plan.execute);
        assert_eq!(plan.tid, 171);
        assert_eq!(plan.copyright, 1);
        assert_eq!(plan.cover, None);

        let live = parse_bili_command(&args(&[
            "submit",
            "--execute",
            "--title",
            "标题",
            "--file",
            "a.mp4",
            "--cover",
            "c.jpg",
            "--tid",
            "21",
            "--copyright",
            "2",
            "--tag",
            "a,b",
            "--desc",
            "简介",
        ]))
        .expect("execute");
        let BiliCommand::Submit(plan) = live else {
            panic!("expected Submit");
        };
        assert!(plan.execute);
        assert_eq!(plan.cover, Some(PathBuf::from("c.jpg")));
        assert_eq!(plan.tid, 21);
        assert_eq!(plan.copyright, 2);
    }

    #[test]
    fn submit_requires_title_and_file() {
        assert!(parse_bili_command(&args(&["submit", "--file", "a.mp4"])).is_err());
        assert!(parse_bili_command(&args(&["submit", "--title", "t"])).is_err());
    }

    /// 风险分级决定「读不读凭据」。公开只读必须返回 None——即使环境里有凭据。
    #[test]
    fn public_read_never_touches_the_cookie() {
        assert!(
            account_for(Risk::PublicRead)
                .expect("public read must not need a cookie")
                .is_none()
        );
    }

    #[test]
    fn risk_levels_match_the_subcommands() {
        let public = [
            parse_bili_command(&args(&["search", "kw"])).expect("search"),
            parse_bili_command(&args(&["popular"])).expect("popular"),
            parse_bili_command(&args(&["view", "BV1xx411c7mD"])).expect("view"),
        ];
        for command in &public {
            assert_eq!(command.risk(), Risk::PublicRead);
            assert!(!command.risk().requires_login());
        }

        assert_eq!(
            parse_bili_command(&args(&["whoami"]))
                .expect("whoami")
                .risk(),
            Risk::PrivateRead
        );
        let subtitle = parse_bili_command(&args(&["subtitle", "BV1xx411c7mD"]))
            .expect("subtitle")
            .risk();
        assert_eq!(subtitle, Risk::PrivateRead);
        assert!(
            subtitle.requires_login(),
            "AI 字幕要登录才生成，不带登录态多半拿到空字幕轨"
        );
        assert_eq!(
            parse_bili_command(&args(&["submit", "--title", "t", "--file", "a.mp4"]))
                .expect("submit")
                .risk(),
            Risk::Mutating
        );
        assert_eq!(
            parse_bili_command(&args(&["images", "--text", "t", "--image", "a.jpg"]))
                .expect("images")
                .risk(),
            Risk::Mutating
        );
    }

    /// `bili login` 必须落在 `Session` 档：不要求已有登录态（那正是它要造的），
    /// 也不改平台状态。判错成 `PrivateRead` 的话，`account_for` 会先要一份
    /// `BILI_COOKIE`，而没凭据正是要跑这条命令的原因——死锁在第一步。
    #[test]
    fn login_is_a_session_risk_and_takes_no_arguments() {
        let command = parse_bili_command(&args(&["login"])).expect("login");
        assert_eq!(command, BiliCommand::Login);
        assert_eq!(command.risk(), Risk::Session);
        assert!(!command.risk().requires_login());
        assert!(!command.risk().mutates());

        assert!(parse_bili_command(&args(&["login", "扫码"])).is_err());
        assert!(parse_bili_command(&args(&["login", "--execute"])).is_err());
    }

    /// `--image` 可以重复，`--page` 不行：两者的区别必须在解析器里，
    /// 而不是在「谁调用了它」里。
    #[test]
    fn post_images_collects_every_image_and_stays_dry_run_by_default() {
        let dry = parse_bili_command(&args(&[
            "images", "--text", "正文", "--image", "a.jpg", "--image", "b.png",
        ]))
        .expect("dry run");
        let BiliCommand::PostImages(plan) = dry else {
            panic!("expected PostImages");
        };
        assert_eq!(plan.text, "正文");
        assert_eq!(
            plan.images,
            vec![PathBuf::from("a.jpg"), PathBuf::from("b.png")]
        );
        assert!(!plan.execute, "不带 --execute 必须是预演");

        let live = parse_bili_command(&args(&[
            "images",
            "--execute",
            "--image",
            "a.jpg",
            "--text",
            "正文",
        ]))
        .expect("execute");
        let BiliCommand::PostImages(plan) = live else {
            panic!("expected PostImages");
        };
        assert!(plan.execute);
        assert_eq!(plan.images, vec![PathBuf::from("a.jpg")]);
    }

    #[test]
    fn post_images_requires_text_and_at_least_one_image() {
        assert!(
            parse_bili_command(&args(&["images", "--image", "a.jpg"])).is_err(),
            "缺 --text 必须报错"
        );
        assert!(
            parse_bili_command(&args(&["images", "--text", "t"])).is_err(),
            "缺 --image 必须报错"
        );
        // `--image` 后面跟开关不能被当成路径。
        assert!(
            parse_bili_command(&args(&["images", "--text", "t", "--image", "--execute"])).is_err()
        );
    }

    /// `bili article` 的源文件 frontmatter `ai_generated: true`：预演照常出计划并打印 AI 警告，
    /// `--execute`（含 `--draft-only`）在读凭据/碰网络之前硬拒，且 AI 拒绝优先于文案高危词拒绝。
    #[test]
    fn article_execute_refuses_ai_declaration_before_copy_risk_and_credentials() {
        let dir = std::env::temp_dir().join(format!("moonpub-bili-cli-ai-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("建临时目录");
        let article = dir.join("ai.md");
        std::fs::write(
            &article,
            format!(
                "---\ntitle: 最佳方案\nai_generated: true\n---\n\n## 第一章\n\n{}行业第一的方案。\n",
                "这是一段用于凑足可见字数的正文。".repeat(20)
            ),
        )
        .expect("写临时文章");

        for extra in [vec!["--execute"], vec!["--execute", "--draft-only"]] {
            let mut argv = vec![
                "article",
                "--title",
                "最佳方案",
                "--file",
                article.to_str().unwrap(),
            ];
            argv.extend(extra);
            let command = parse_bili_command(&args(&argv)).expect("解析");
            let err = run_bili(&command).expect_err("AI 声明必须硬拒");
            assert!(err.to_string().contains("AI 生成内容"), "{argv:?} => {err}");
            assert!(
                !err.to_string().contains("广告法"),
                "{argv:?} AI 拒绝排在文案高危词拒绝之前 => {err}"
            );
        }

        let dry = parse_bili_command(&args(&[
            "article",
            "--title",
            "最佳方案",
            "--file",
            article.to_str().unwrap(),
        ]))
        .expect("解析");
        let text = run_bili(&dry).expect("预演照常出计划");
        assert!(text.contains("AI 生成内容"), "{text}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn article_execute_refuses_diversion_before_credentials_and_after_copy_risk() {
        let dir =
            std::env::temp_dir().join(format!("moonpub-bili-cli-diversion-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("建临时目录");
        let article = dir.join("diversion.md");
        std::fs::write(
            &article,
            format!(
                "## 第一章\n\n想拿模板请加微信，见 github.com/demo。{}\n",
                "这是一段用于凑足可见字数的正文。".repeat(20)
            ),
        )
        .expect("写临时文章");

        let dry = parse_bili_command(&args(&[
            "article",
            "--title",
            "资料汇总",
            "--file",
            article.to_str().unwrap(),
        ]))
        .expect("解析");
        let text = run_bili(&dry).expect("预演照常出计划");
        assert!(text.contains("站外导流"), "{text}");

        for extra in [vec!["--execute"], vec!["--execute", "--draft-only"]] {
            let mut argv = vec![
                "article",
                "--title",
                "资料汇总",
                "--file",
                article.to_str().unwrap(),
            ];
            argv.extend(extra);
            let command = parse_bili_command(&args(&argv)).expect("解析");
            let err = run_bili(&command).expect_err("站外导流必须硬拒");
            assert!(err.to_string().contains("站外导流"), "{argv:?} => {err}");
        }

        std::fs::write(
            &article,
            format!(
                "## 第一章\n\n全网第一的教程，请加微信。{}\n",
                "这是一段用于凑足可见字数的正文。".repeat(20)
            ),
        )
        .expect("改写高危文案");
        let command = parse_bili_command(&args(&[
            "article",
            "--title",
            "最佳方案",
            "--file",
            article.to_str().unwrap(),
            "--execute",
        ]))
        .expect("解析");
        let err = run_bili(&command).expect_err("高危词先拒");
        assert!(err.to_string().contains("广告法"), "{err}");
        assert!(!err.to_string().contains("站外导流"), "{err}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 广告法高危词硬闸在 `run_bili` 这一层就拦住执行——在读凭据/碰网络之前，
    /// 缺 `BILI_COOKIE` 也不该抢在合规拒绝前面；去掉 `--execute` 的预演仍然可跑并警告。
    #[test]
    fn execute_refuses_high_risk_copy_before_credentials_or_network() {
        let dir =
            std::env::temp_dir().join(format!("moonpub-bili-cli-risk-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("建临时目录");
        let video = dir.join("video.mp4");
        std::fs::write(&video, b"not really a video").expect("写临时视频");
        let image = dir.join("01.png");
        image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(2, 2, image::Rgb([1, 2, 3])))
            .save(&image)
            .expect("写临时图片");
        let article = dir.join("article.md");
        std::fs::write(
            &article,
            format!(
                "## 第一章\n\n{}行业第一的方案。\n",
                "这是一段用于凑足可见字数的正文。".repeat(20)
            ),
        )
        .expect("写临时文章");

        let commands = [
            vec![
                "submit",
                "--title",
                "行业第一的视频",
                "--file",
                video.to_str().unwrap(),
                "--execute",
            ],
            vec![
                "images",
                "--text",
                "行业第一的方案",
                "--image",
                image.to_str().unwrap(),
                "--execute",
            ],
            vec![
                "article",
                "--title",
                "行业第一的专栏",
                "--file",
                article.to_str().unwrap(),
                "--execute",
            ],
        ];
        for argv in commands {
            let command = parse_bili_command(&args(&argv)).expect("解析");
            let err = run_bili(&command).expect_err("高危词必须硬拒");
            assert!(
                err.to_string().contains("广告法高危词"),
                "{argv:?} => {err}"
            );
            assert!(err.to_string().contains("第一@"), "{argv:?} => {err}");
        }

        let dry = parse_bili_command(&args(&[
            "images",
            "--text",
            "行业第一的方案",
            "--image",
            image.to_str().unwrap(),
        ]))
        .expect("解析");
        let text = run_bili(&dry).expect("预演不拦");
        assert!(text.contains("广告法高危词"), "{text}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 不可重复的开关不受 `repeatable` 影响：给 `--image` 开口子不能顺带
    /// 把 `--page` / `--size` 的重复检查也放开。
    #[test]
    fn repeatable_does_not_leak_into_other_switches() {
        let err = parse_bili_command(&args(&["popular", "--page", "1", "--page", "2"]))
            .expect_err("重复 --page 仍必须报错");
        assert!(
            matches!(&err, AppError::UnknownOption(v) if v.contains("--page")),
            "{err:?}"
        );
    }

    /// 搜索结果里的标题带 `<em class="keyword">` 高亮，必须剥掉。
    #[test]
    fn search_output_strips_highlight_tags() {
        let data = serde_json::json!({
            "result": [
                { "bvid": "BV1x", "title": "<em class=\"keyword\">读书</em>笔记", "author": "UP", "play": 42 }
            ]
        });

        let text = render_search("读书", 1, &data);

        assert!(text.contains("读书笔记"), "{text}");
        assert!(!text.contains("<em"), "{text}");
        assert!(text.contains("BV1x"));
        assert!(text.contains("播放 42"));
        assert!(text.contains("public-read"), "{text}");
        assert!(
            !text.contains("not videos"),
            "全是视频时不该有那句说明：{text}"
        );
    }

    /// 「没搜到」和「接口形状变了」是两回事，不能都印成一句空结果。
    #[test]
    fn search_distinguishes_empty_results_from_a_changed_shape() {
        let empty = render_search("kw", 1, &serde_json::json!({ "result": [] }));
        assert!(empty.contains("no results"), "{empty}");

        let changed = render_search("kw", 1, &serde_json::json!({ "result": null }));
        assert!(changed.contains("shape changed"), "{changed}");
    }

    /// 课堂结果混进视频搜索是 B 站的真实行为（实测 2026-12：`type: "ketang"`、
    /// `bvid: ""`）。空白列会被读成渲染坏了，所以必须标出类型，并说清
    /// `bili view` 打不开它们。
    #[test]
    fn non_video_results_are_labelled_instead_of_left_blank() {
        let data = serde_json::json!({
            "result": [
                { "bvid": "BV1x", "title": "视频", "author": "UP", "play": 1 },
                { "bvid": "", "type": "ketang", "title": "课程", "author": "UP2", "play": 2 }
            ]
        });

        let text = render_search("kw", 1, &data);

        assert!(text.contains("[ketang]"), "{text}");
        assert!(text.contains("not videos"), "{text}");
        assert!(text.contains("bili view"), "{text}");
    }

    #[test]
    fn popular_and_view_render_their_known_fields() {
        let popular = render_popular(
            1,
            20,
            &serde_json::json!({
                "list": [{ "bvid": "BV1y", "title": "标题", "owner": { "name": "UP" }, "stat": { "view": 7, "danmaku": 2 } }]
            }),
        );
        assert!(popular.contains("BV1y"));
        assert!(popular.contains("播放 7"));
        assert!(popular.contains("弹幕 2"));

        let view = render_view(
            "BV1y",
            &serde_json::json!({
                "title": "标题",
                "owner": { "name": "UP" },
                "stat": { "view": 7, "danmaku": 2, "like": 3 },
                "duration": 61,
                "desc": "简介"
            }),
        );
        assert!(view.contains("title: 标题"));
        assert!(view.contains("likes: 3"));
        assert!(view.contains("duration: 61s"));
        assert!(view.contains("desc: 简介"));
    }

    /// 提交成功也不等于已发布：稿件进的是审核队列。
    #[test]
    fn submit_output_does_not_claim_the_video_is_live() {
        let text = render_submit(&serde_json::json!({ "aid": 123, "bvid": "BV1z" }));

        assert!(text.contains("BV1z"));
        assert!(text.contains("https://www.bilibili.com/video/BV1z"));
        assert!(text.contains("review queue"), "{text}");
        assert!(!text.contains("published successfully"), "{text}");
    }

    /// `--execute` 护栏的四个组合：预演与执行只差这一个布尔。
    ///
    /// 两个方向都危险：`&&`→`||` 让 `--execute` 静默失效（永远预演，人以为发出去了其实
    /// 没有），`!execute`→`execute` 让不带开关的预演变成真上传。
    #[test]
    fn the_execute_guard_only_runs_when_both_halves_agree() {
        assert!(is_dry_run(Risk::Mutating, false), "会改状态且没开关 → 预演");
        assert!(
            !is_dry_run(Risk::Mutating, true),
            "会改状态且有开关 → 真执行"
        );
        assert!(
            !is_dry_run(Risk::PublicRead, false),
            "只读命令没有预演这回事"
        );
        assert!(!is_dry_run(Risk::Session, true));
    }

    /// 空白 `BILI_COOKIE` 不算配了凭据；两个来源都没有时 `whoami` 不发请求。
    #[test]
    fn a_blank_cookie_is_not_a_configured_credential() {
        assert!(env_cookie_is_usable(Some("SESSDATA=x")));
        assert!(!env_cookie_is_usable(None));
        assert!(!env_cookie_is_usable(Some("")));
        assert!(!env_cookie_is_usable(Some("   ")), "空白串不是凭据");

        assert!(
            has_no_credentials(false, false),
            "两个来源都没有 → 不发请求"
        );
        assert!(!has_no_credentials(true, false));
        assert!(!has_no_credentials(false, true));
        assert!(!has_no_credentials(true, true));
    }

    /// `name()` 与 `parse()` 必须互为逆：输出里的 `what:` 行和用户输入的 `--what` 是同一个词。
    #[test]
    fn stat_names_round_trip_through_the_parser() {
        for what in [
            StatWhat::Up,
            StatWhat::Trend,
            StatWhat::Source,
            StatWhat::Article,
        ] {
            let name = what.name();
            assert_eq!(
                StatWhat::parse(name).expect("name must parse"),
                what,
                "{name}"
            );
        }
        assert_eq!(StatWhat::Up.name(), "up");
        assert_eq!(StatWhat::Trend.name(), "trend");
        assert_eq!(StatWhat::Source.name(), "source");
        assert_eq!(StatWhat::Article.name(), "article");
    }

    /// 形状变了时必须把原始 JSON 印出来：只说「形状变了」等于让人重新抓一次包。
    #[test]
    fn a_changed_shape_prints_the_raw_payload() {
        let raw = serde_json::json!({ "code": -400, "result": null });
        let text = render_search("kw", 1, &raw);

        assert!(text.contains("shape changed"), "{text}");
        assert!(text.contains("\"code\""), "原始字段必须在输出里：{text}");
        assert!(text.contains("-400"), "原始值必须在输出里：{text}");
        assert!(pretty(&raw).contains("\"code\""));
    }
}
