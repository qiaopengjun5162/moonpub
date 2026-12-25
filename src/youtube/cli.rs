//! `moonpub youtube <sub>` 的参数解析、车道选择与执行。
//!
//! # 预演讲的车道就是真走的车道
//!
//! [`choose_lane`] 是纯函数，输入「用户要求的车道」与「凭据探测结果」，输出**唯一**的
//! 选择。预演打印它，执行也用同一份返回值——不是一边打印 `auto`、另一边各自再判一次。
//! 这类分叉的老代价是「预演说会走 API，实际开了浏览器」，而开浏览器是有副作用的。
//!
//! # `--via api` 不许静默降级
//!
//! 显式要 API 却没凭据时返回 [`Chosen::Refused`]，而不是悄悄改用浏览器。理由不是洁癖：
//! 两条车道的风险形状完全不同（一条发官方 API 请求，一条操作登录态页面），静默切换等于
//! 在用户没同意的情况下换了风险等级。
//!
//! # 凭据值永不进输出
//!
//! `status` 打印的是 [`auth::Probe`]（只有布尔与键名）和令牌文件的路径与状态，不是内容。
//! `client_id` 允许露尾巴（它本来就在授权页 URL 里），secret 与 token 一律 `***`。

use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::cli::flag_value;
use crate::error::AppError;
use crate::receipt::{Execution, PublishReceipt, Skipped};

use super::Risk;
use super::api::{self, YouTubeApi};
use super::auth::{self, Credentials, Environment, OAuth};
use super::browser;
use super::plan::{CheckedPlan, Lane, Privacy, VideoPlan, parse_tags, video_copy_risk_refusal};

/// 平台标识，进回执。与 `docs/MULTIPLATFORM_PUBLISH_ARCHITECTURE_ZH.md` 的清单一致。
const PLATFORM: &str = "youtube";

/// 被拦下时的机器可读原因。`Skipped.code` 要求 `&'static str`（契约里写死了：取值必须
/// 来自代码里的常量表，不能是运行期拼的串），所以这里是常量而不是 `format!` 的结果。
const SKIP_DRY_RUN: &str = "dry_run";
const SKIP_PUBLISH_HELD: &str = "publish_held";

/// 与 `bili::cli::BiliCommand` 同一形状：`pub` 只是因为 `Command::Youtube` 是 `pub` 变体，
/// 不是对外 API 的承诺（模块在 `lib.rs` 里私有）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum YoutubeCommand {
    /// 本机凭据与车道：**一个请求都不发**。
    Status,
    /// 走一次 Google 授权，把 refresh token 存到本地。
    Auth,
    /// 上传一条视频。
    Upload(VideoPlan),
}

impl YoutubeCommand {
    pub(crate) fn risk(&self) -> Risk {
        match self {
            // `status` 只读本机环境变量与一个文件，不发请求，所以是 `Local` 而不是
            // 「只读请求」那一档：把「不联网」说成「联网只读」是对输出撒谎。
            Self::Status => Risk::Local,
            Self::Auth => Risk::Session,
            Self::Upload(_) => Risk::Mutating,
        }
    }
}

pub(crate) fn parse_youtube_command(args: &[String]) -> Result<YoutubeCommand, AppError> {
    let Some(sub) = args.first() else {
        return Err(AppError::MissingValue(
            "youtube <status|auth|upload> [--help 见 moonpub help youtube]",
        ));
    };
    match sub.as_str() {
        "status" => {
            let tokens = split(&args[1..], &[], &[])?;
            no_positionals(&tokens)?;
            Ok(YoutubeCommand::Status)
        }
        "auth" => {
            let tokens = split(&args[1..], &[], &[])?;
            no_positionals(&tokens)?;
            Ok(YoutubeCommand::Auth)
        }
        "upload" => parse_upload(&args[1..]),
        value => Err(AppError::UnknownCommand(format!("youtube {value}"))),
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

    /// 可重复开关的全部取值（`--tag a --tag b`）。
    fn all_values(&self, name: &'static str) -> Vec<String> {
        self.values
            .iter()
            .filter(|(seen, _)| *seen == name)
            .map(|(_, value)| value.clone())
            .collect()
    }
}

/// 拆参数：位置参数、带值开关、布尔开关。
///
/// 与 `bili::cli::split` 同形但**各自独立实现**：两个模块的开关规则一旦共享，改一边
/// 会悄悄改到另一边。开关后面跟另一个开关、未知开关都报错，而不是静默丢弃。
fn split(
    args: &[String],
    value_flags: &[&'static str],
    bool_flags: &[&'static str],
) -> Result<Tokens, AppError> {
    let mut tokens = Tokens::default();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        if let Some(&name) = value_flags.iter().find(|flag| **flag == arg.as_str()) {
            let value = flag_value(&mut args, name)?;
            tokens.values.push((name, value));
        } else if let Some(&name) = bool_flags.iter().find(|flag| **flag == arg.as_str()) {
            tokens.switches.push(name);
        } else if arg.starts_with('-') {
            return Err(AppError::UnknownOption(arg.clone()));
        } else {
            tokens.positionals.push(arg.clone());
        }
    }
    Ok(tokens)
}

fn no_positionals(tokens: &Tokens) -> Result<(), AppError> {
    match tokens.positionals.first() {
        Some(extra) => Err(AppError::UnknownCommand(extra.clone())),
        None => Ok(()),
    }
}

const UPLOAD_VALUE_FLAGS: &[&str] = &[
    "--file",
    "--title",
    "--desc",
    "--tag",
    "--privacy",
    "--via",
    "--kids",
    "--article",
];
const UPLOAD_BOOL_FLAGS: &[&str] = &["--execute", "--headed"];

fn parse_upload(args: &[String]) -> Result<YoutubeCommand, AppError> {
    let tokens = split(args, UPLOAD_VALUE_FLAGS, UPLOAD_BOOL_FLAGS)?;

    // 视频路径既接受位置参数也接受 `--file`：`moonpub youtube upload clip.mp4 --title …`
    // 是更顺手的手型，而 `--file` 让脚本里参数顺序统一。两者都给且不一致时必须报错——
    // 猜哪一个上传，就是在猜用户想发什么。
    let file_flag = tokens.value("--file");
    let file_positional = tokens.positionals.first();
    if let (Some(flag), Some(position)) = (file_flag, file_positional)
        && Path::new(flag) != Path::new(position)
    {
        return Err(AppError::UnknownOption(format!(
            "--file {flag} 与位置参数 {position} 指向不同文件"
        )));
    }
    let Some(file) = file_flag.or_else(|| tokens.positionals.first().map(String::as_str)) else {
        return Err(AppError::MissingValue("youtube upload <video.mp4>"));
    };
    // 位置参数只吃一个：多出来的是打错了，不该被静默当成第二个视频。
    if tokens.positionals.len() > 1 {
        return Err(AppError::UnknownCommand(tokens.positionals[1].clone()));
    }
    let title = match tokens.value("--title") {
        Some(raw) => raw.to_owned(),
        // 没给标题就用文件名去后缀：这是**便利**而不是猜内容——预演会把最终标题打印出来，
        // 而 `check()` 仍然要求它非空且不超过 100 字符。
        None => Path::new(file)
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or_default()
            .to_owned(),
    };

    let tags = merge_tags(&tokens.all_values("--tag"));
    let description = tokens.value("--desc").unwrap_or_default().to_owned();
    let privacy = parse_privacy(tokens.value("--privacy"))?;
    let lane = parse_lane(tokens.value("--via"))?;
    let kids = match tokens.value("--kids") {
        Some(raw) => Some(parse_kids(raw)?),
        None => None,
    };
    let execute = tokens.switches.contains(&"--execute");
    let headed = tokens.switches.contains(&"--headed");

    Ok(YoutubeCommand::Upload(VideoPlan {
        file: PathBuf::from(file),
        title,
        description,
        tags,
        privacy,
        lane,
        made_for_kids: kids,
        execute,
        headed,
        article: tokens.value("--article").map(PathBuf::from),
    }))
}

fn parse_privacy(raw: Option<&str>) -> Result<Privacy, AppError> {
    // 认词本身在 [`Privacy::parse`]（与报错文案同处）；这里只回答「没写时算什么」。
    //
    // 缺省是 `private`：默认值刻意取最保守的一档，一条命令打错字（`--publi`）
    // 不该把视频放到公开首页上。
    match raw {
        Some(value) => Privacy::parse(value),
        None => Ok(Privacy::Private),
    }
}

fn parse_lane(raw: Option<&str>) -> Result<Lane, AppError> {
    match raw {
        Some(value) => Lane::parse(value),
        None => Ok(Lane::Auto),
    }
}

/// `--kids yes|no`。COPPA 是法律判断，所以只接受明确措辞，不接受「1/true/on」这类
/// 顺手写法——那会让一个人在没想清楚的情况下把「儿童向」写成假。
///
/// `true` / `false` 也在拒绝之列：对外文案（`--kids yes|no`、`moonpub help youtube`）
/// 只承诺这两个词，多收一个词就是文档与解析器不一致，而调用方是按文档写的。
fn parse_kids(raw: &str) -> Result<bool, AppError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "yes" => Ok(true),
        "no" => Ok(false),
        other => Err(AppError::MissingValueString(format!(
            "--kids 只接受 yes|no，收到 `{other}`"
        ))),
    }
}

/// 多个 `--tag` 合并：保持首次出现顺序，丢掉空项，忽略大小写去重。
///
/// 去重是因为 YouTube 对重复标签不会报错，只会在统计里算两次；而「顺序敏感」要保留——
/// 平台按前置标签加权。
pub(crate) fn merge_tags(raws: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for raw in raws {
        for tag in parse_tags(raw) {
            let key = tag.to_lowercase();
            if !seen.contains(&key) {
                seen.push(key);
                out.push(tag);
            }
        }
    }
    out
}

/// 选好的车道。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Chosen {
    Api,
    Browser,
    /// `--via api` 但凭据不齐：失败，并说清缺哪几样。
    Refused(String),
}

impl Chosen {
    /// 对外文案（预演里的 `lane:` 行）。
    pub(crate) fn label(&self) -> &'static str {
        match self {
            Self::Api => "api",
            Self::Browser => "browser",
            Self::Refused(_) => "none",
        }
    }
}

const REFUSE_API: &str = "--via api 要求三项 OAuth 凭据齐全（YOUTUBE_CLIENT_ID / YOUTUBE_CLIENT_SECRET / 一个 refresh token）。\n  想先看一眼就走浏览器：改成 --via auto；想拿 token：跑 moonpub youtube auth";

/// 车道选择。**唯一的一份判据**，预演与执行共用。
pub(crate) fn choose_lane(lane: Lane, api_ready: bool) -> Chosen {
    match lane {
        Lane::Auto => {
            if api_ready {
                Chosen::Api
            } else {
                Chosen::Browser
            }
        }
        Lane::Api => {
            if api_ready {
                Chosen::Api
            } else {
                Chosen::Refused(REFUSE_API.to_owned())
            }
        }
        // 显式要浏览器时，有 API 凭据也不改主意：有人就是想让页面去处理封面和播放列表。
        Lane::Browser => Chosen::Browser,
    }
}

/// 会改状态的能力必须显式 `--execute`。
///
/// 与 `bili::cli::is_dry_run` 同形：判据从 [`Risk::mutates`] 取，不在调用点写 `!execute`。
fn is_dry_run(risk: Risk, execute: bool) -> bool {
    risk.mutates() && !execute
}

#[cfg(test)]
pub(crate) fn run_youtube(command: &YoutubeCommand) -> Result<String, AppError> {
    run_youtube_capture(command).map(|(text, _)| text)
}

/// 与 `run_youtube` 相同，但同时带回真实执行产生的回执（dry-run / status / auth
/// 没有回执，返回 `None`）。统一发布台据此把执行结果写进台账。
pub(crate) fn run_youtube_capture(
    command: &YoutubeCommand,
) -> Result<(String, Option<PublishReceipt>), AppError> {
    // 风险等级只在入口取一次，往下传给每一段输出：`risk:` 行与 `--execute` 护栏必须来自
    // 同一个判据，否则「印着 mutating 的输出其实已经真发了」这种话才会成立。
    let risk = command.risk();
    match command {
        YoutubeCommand::Status => run_status(risk).map(|text| (text, None)),
        YoutubeCommand::Auth => run_auth(risk).map(|text| (text, None)),
        YoutubeCommand::Upload(plan) => run_upload_capture(plan, risk),
    }
}

fn run_status(risk: Risk) -> Result<String, AppError> {
    Ok(status_report(
        &Environment::from_process(),
        &auth::token_file(),
        risk,
    ))
}

/// `status` 的正文。
///
/// 分成「报告生成」与「读进程环境」两半，是为了能让测试塞进构造好的 `Environment`
/// 与一个临时文件路径：测试里改 `HOME` 会让同二进制的兄弟测试全部拿错路径。
fn status_report(env: &Environment, token_file: &Path, risk: Risk) -> String {
    let probe = auth::probe(env);
    let chosen = choose_lane(Lane::Auto, probe.api_ready());
    let mut lines = vec![format!("risk: {}", risk.label())];
    lines.push(format!(
        "{client}: {state}",
        client = auth::CLIENT_ID_ENV,
        state = yes_no(env.client_id.is_some())
    ));
    lines.push(format!(
        "{client}: {state}",
        client = auth::CLIENT_SECRET_ENV,
        state = yes_no(env.client_secret.is_some())
    ));
    lines.push(format!(
        "{name}: {state}",
        name = auth::REFRESH_TOKEN_ENV,
        state = yes_no(env.refresh_token.is_some())
    ));
    lines.push(format!(
        "token file: {} ({})",
        token_file.display(),
        token_file_state(env, token_file)
    ));
    lines.push(format!("lane (--via auto): {}", chosen.label()));
    let missing = probe.missing();
    if missing.is_empty() {
        lines.push(
            "next: moonpub youtube upload <video.mp4> --title \"…\"  (dry-run until --execute)"
                .to_owned(),
        );
    } else {
        lines.push(format!("missing: {}", missing.join(", ")));
        lines.push(format!(
            "next: {}",
            auth::setup_hint(env.client_id.is_some() && env.client_secret.is_some())
        ));
    }
    lines.join("\n") + "\n"
}

fn yes_no(set: bool) -> &'static str {
    if set { "set" } else { "unset" }
}

/// 令牌文件的三种状态必须分开说。
///
/// 「文件在但里面没有可用的 refresh_token」是最常见也最难猜的一种（手改过一次 JSON），
/// 把它并入「没有文件」会让人去重跑 `auth`，而真正的问题是那个文件坏了。
fn token_file_state(env: &Environment, token_file: &Path) -> &'static str {
    match (token_file.exists(), env.file_refresh_token.is_some()) {
        (false, _) => "absent",
        (true, true) => "present, refresh token usable",
        (true, false) => "present but unreadable or without a usable refresh_token",
    }
}

fn run_auth(risk: Risk) -> Result<String, AppError> {
    let env = Environment::from_process();
    let consent = auth::consent_plan(&env)?;
    // 换 token 用的那对 client 凭据从同一份校验里取，不再 `unwrap_or_default()`：
    // 空 client_id 拼进 Google 只会拿到一个看不出是谁问题的 400。
    let (client_id, client_secret) = auth::client_pair(&env)?;
    eprintln!("▶ 在浏览器里完成 Google 授权（没有自动弹出就手动打开下面这条）：");
    eprintln!("{}", consent.url);
    open_in_default_browser(&consent.url);
    eprintln!(
        "▶ 回调地址 {} 已在本机监听，最多等 {} 秒…",
        consent.redirect_uri,
        auth::CALLBACK_WAIT.as_secs()
    );

    let raw = auth::wait_for_callback(auth::CALLBACK_PORT, auth::CALLBACK_WAIT)?;
    let callback = auth::parse_callback(&raw);
    // state 先于 error：回调内容是任何人能构造的，先验不匹配就连「用户点了拒绝」这句
    // 话都不该转达（那会被用来伪造一次失败看起来像真的）。
    auth::check_state(&callback, &consent.state)?;
    if let Some(error) = &callback.error {
        return Err(AppError::YoutubeAuth {
            message: auth::callback_error_message(error),
        });
    }
    let value = OAuth::new().exchange(
        &client_id,
        &client_secret,
        &callback.code,
        &consent.redirect_uri,
    )?;
    let refresh = refresh_token_from(&value)?;
    let path = auth::save_refresh_token(&refresh)?;
    Ok(format!(
        "risk: {risk}\nsaved refresh token to {path}\n  未验证的 OAuth 应用令牌 7 天过期；到期后重跑 moonpub youtube auth\n  之后 moonpub youtube upload --via auto 会走官方 API\n",
        risk = risk.label(),
        path = path.display()
    ))
}

/// 从 `exchange` 的响应里取 refresh token。
///
/// 单独一个纯函数：Google 在某些情况下**只回 access_token**（用户之前已授权过、且
/// `prompt` 没生效），这时静默返回 `None` 会让「保存了空 token」变成下一次运行的
/// `invalid_grant`。所以这里把它当成明确失败并说明怎么办。
fn refresh_token_from(value: &Value) -> Result<String, AppError> {
    value
        .get("refresh_token")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|token| !token.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| AppError::YoutubeAuth {
            message: "Google 没有返回 refresh_token（只给了 access_token）。\n  授权页必须带 prompt=consent 且要在浏览器里真的点「允许」；重跑 moonpub youtube auth".to_owned(),
        })
}

/// 试一下系统默认浏览器；失败只是提示，不中断（回调监听照常，人可以自己打开）。
fn open_in_default_browser(url: &str) {
    #[cfg(target_os = "macos")]
    let opener = "open";
    #[cfg(target_os = "linux")]
    let opener = "xdg-open";
    #[cfg(windows)]
    let opener = "cmd";
    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    let opener = "";

    #[cfg(windows)]
    let spawned = std::process::Command::new(opener)
        .args(["/C", "start", "", url])
        .spawn();
    #[cfg(not(windows))]
    let spawned = if opener.is_empty() {
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "no opener",
        ))
    } else {
        std::process::Command::new(opener).arg(url).spawn()
    };
    if spawned.is_err() {
        eprintln!("  （没能自动打开浏览器，请手动复制上面那条链接）");
    }
}

#[cfg(test)]
fn run_upload(plan: &VideoPlan, risk: Risk) -> Result<String, AppError> {
    run_upload_capture(plan, risk).map(|(text, _)| text)
}

fn run_upload_capture(
    plan: &VideoPlan,
    risk: Risk,
) -> Result<(String, Option<PublishReceipt>), AppError> {
    // 校验在车道选择与预演之前：预演报同样的错，才不会让人先传完再回头改标题。
    let checked = plan.check()?;
    let probe = auth::probe(&Environment::from_process());
    let chosen = choose_lane(plan.lane, probe.api_ready());

    if let Chosen::Refused(reason) = &chosen {
        // 显式要 API 而凭据不齐：这是**参数错误**，不是「还没配好」，所以直接失败。
        // 预演也不能替它选一条别的车道，否则用户看到的 lane 与实际执行的会不一致。
        return Err(AppError::MissingValueString(reason.clone()));
    }

    if is_dry_run(risk, plan.execute) {
        return Ok((render_preview(&checked, &chosen, risk), None));
    }

    // AI 声明硬拒排在广告法高危词之前：文章 frontmatter `ai_generated: true` 时，
    // 预演已在 warnings 里给出提示，--execute 在换凭据 / 开浏览器之前拒。
    if checked.ai_declaration_required {
        return Err(AppError::BuildFailed {
            step: "youtube",
            message: crate::article::ai_declaration_refusal("YouTube"),
        });
    }

    // 广告法高危词：预演已把它写进 warnings，执行前在这里硬拒——早于读凭据换 token
    // 与开浏览器，独立命令与 publish-all 的 YouTube 车道共用这一道闸。
    if let Some(reason) = video_copy_risk_refusal(&checked.copy_risk_high) {
        return Err(AppError::BuildFailed {
            step: "youtube",
            message: reason,
        });
    }

    let (receipt, credential) = match chosen {
        Chosen::Api => {
            let (receipt, credential) = run_api_upload(&checked)?;
            (receipt, Some(credential))
        }
        Chosen::Browser => (run_browser_upload(&checked)?, None),
        Chosen::Refused(_) => unreachable!("上面已经拦掉了"),
    };
    let text = render_receipt(&checked, &chosen, &receipt, credential.as_deref(), risk);
    Ok((text, Some(receipt)))
}

/// 两条车道共用的返回类型：一个中立回执，失败则是 `AppError`。
type ReceiptResult = Result<PublishReceipt, AppError>;

/// API 车道额外带回「这次是哪份凭据在跑」：环境变量还是本地文件，一旦两个账号共存，
/// 上传到了错误的频道，这句话是唯一能回看的证据。
fn run_api_upload(checked: &CheckedPlan) -> Result<(PublishReceipt, String), AppError> {
    let credentials = Credentials::load(&Environment::from_process())?;
    let credential = format!(
        "{} via {}",
        credentials.redacted(),
        credentials.token_source().label()
    );
    let oauth = OAuth::new();
    let token = credentials.access_token(&oauth)?;
    let upload = YouTubeApi::new(&token).upload(checked)?;
    Ok((api_receipt(&upload, checked.plan.privacy), credential))
}

/// API 车道的终态映射。
///
/// `videos.insert` 回了 id **且**回读没有说 `failed` 才算 `Published`：回执里那句
/// 「已发布」只能建立在平台自己给的事实上，不能建立在「PUT 请求没报错」上。
fn api_receipt(upload: &api::Upload, privacy: Privacy) -> PublishReceipt {
    // 「别人现在能不能看到」只有一个判据：转码完成 *且* 真的 public。
    // 在调用点各自写 `privacy.is_public()` 与 `matches!(.., Processed)`，两条车道迟早会说不同的话。
    let watchable = upload.readback.watchable(privacy);
    let (execution, mut detail) = match &upload.readback {
        api::Readback::Processed if watchable => (
            Execution::Published,
            "已发布：转码完成且可见性是 public".to_owned(),
        ),
        api::Readback::Processed => (
            Execution::Published,
            format!(
                "已上传并转码完成，但可见性是 {}，别人还不能公开看到",
                privacy.wire()
            ),
        ),
        api::Readback::Uploaded => (
            Execution::Published,
            "已上传，正在转码（别人此刻还打不开）".to_owned(),
        ),
        api::Readback::Other(status) if status == "failed" => (
            Execution::PackageReady,
            "平台报告转码失败：视频记录已存在，需要重传或换容器格式".to_owned(),
        ),
        api::Readback::Other(status) => (
            Execution::PackageReady,
            format!("平台回了未识别的 uploadStatus `{status}`：请到 Studio 核对"),
        ),
        api::Readback::Unconfirmed(reason) => (
            Execution::PackageReady,
            format!("上传已收到（有 id），但回读未确认：{reason}"),
        ),
    };
    append_platform_word(&mut detail, upload);
    PublishReceipt {
        platform: PLATFORM,
        execution,
        url: Some(upload.url.clone()),
        skipped: None,
        detail,
    }
}

/// 把平台自述的状态词接在文案后面。
///
/// `wire()` 是平台原词，`detail` 是人的话：两者共存在同一行，才能看出「我们的
/// 分类是不是把平台的一个未知状态归成了已知」。
fn append_platform_word(detail: &mut String, upload: &api::Upload) {
    if let Some(word) = upload.readback.wire() {
        detail.push_str(&format!("（平台自述 uploadStatus={word}）"));
    }
}

fn run_browser_upload(checked: &CheckedPlan) -> ReceiptResult {
    let staged = browser::upload(checked)
        .map_err(|message| AppError::PlatformAutomationFailed { message })?;
    Ok(browser_receipt(&staged, checked))
}

/// 自动化车道的终态映射。
///
/// `Published` 的门槛比 API 车道更高：不只要点了发布，还要能从页面 URL 读回 id、
/// 填写的字段回读一致、且向导内回读到目标可见性单选选中（见
/// [`browser::Staged::confirmed`]）。达不到就报 `PackageReady` ——「视频已经在你的
/// 浏览器里传好了，最后一步请人来做」，这是事实而不是委婉。
fn browser_receipt(staged: &browser::Staged, checked: &CheckedPlan) -> PublishReceipt {
    let held = browser::publish_gate(checked.plan.execute, checked.plan.privacy).hold_reason();
    if staged.confirmed() {
        let id = staged.video_id.clone().unwrap_or_default();
        return PublishReceipt {
            platform: PLATFORM,
            execution: Execution::Published,
            url: Some(api::watch_url(&id)),
            skipped: None,
            detail: format!("已通过页面发布，视频 id {id}（字段与可见性回读一致）"),
        };
    }
    let mut detail = match staged.notes.last() {
        Some(note) => note.clone(),
        None => "上传已注入，但未能确认发布：请到 Studio 核对，勿盲目重跑".to_owned(),
    };
    if !staged.problem.is_empty() {
        detail.push_str(&format!("；字段未确认：{}", staged.problem.join(", ")));
    }
    if staged.video_id.is_some() && !staged.visibility_confirmed {
        detail.push_str("；可见性未确认（可能是私享草稿）");
    }
    PublishReceipt {
        platform: PLATFORM,
        execution: Execution::PackageReady,
        url: staged.video_id.as_ref().map(|id| api::watch_url(id)),
        skipped: held.map(|reason| Skipped {
            code: SKIP_PUBLISH_HELD,
            reason: reason.to_owned(),
        }),
        detail,
    }
}

fn render_preview(checked: &CheckedPlan, chosen: &Chosen, risk: Risk) -> String {
    let receipt = PublishReceipt {
        platform: PLATFORM,
        execution: Execution::Previewed,
        url: None,
        skipped: Some(Skipped {
            code: SKIP_DRY_RUN,
            reason: "没有 --execute：一个请求都没发".to_owned(),
        }),
        detail: format!("预演：将通过 {} 车道上传", chosen.label()),
    };
    let mut lines = vec![
        format!("risk: {}", risk.label()),
        format!("lane: {}", chosen.label()),
        format!(
            "file: {} ({}, {})",
            checked.plan.file.display(),
            checked.format.label(),
            human_size(checked.size_bytes)
        ),
        format!("title: {}", checked.plan.title),
        format!("privacy: {}", checked.plan.privacy.wire()),
        format!(
            "tags: {}",
            if checked.plan.tags.is_empty() {
                "(none)".to_owned()
            } else {
                checked.plan.tags.join(", ")
            }
        ),
        String::new(),
        "metadata (videos.insert 的请求体):".to_owned(),
        serde_json::to_string_pretty(&api::metadata(checked)).unwrap_or_default(),
    ];
    if !checked.warnings.is_empty() {
        lines.push(String::new());
        lines.push("warnings:".to_owned());
        for warning in &checked.warnings {
            lines.push(format!("  - {warning}"));
        }
    }
    if chosen == &Chosen::Browser {
        lines.push(String::new());
        lines.push(
            "  自动化车道：会打开一个带独立 profile 的浏览器；即使 --execute，public 也停在发布前。"
                .to_owned(),
        );
    }
    lines.extend(receipt_lines(&receipt));
    lines.join("\n") + "\n"
}

fn render_receipt(
    checked: &CheckedPlan,
    chosen: &Chosen,
    receipt: &PublishReceipt,
    credential: Option<&str>,
    risk: Risk,
) -> String {
    let mut lines = vec![
        format!("risk: {}", risk.label()),
        format!("lane: {}", chosen.label()),
        format!("file: {}", checked.plan.file.display()),
    ];
    if let Some(credential) = credential {
        lines.push(format!("credential: {credential}"));
    }
    lines.extend(receipt_lines(receipt));
    lines.join("\n") + "\n"
}

/// 回执的标准两行：给人看的一行状态 + 给机器的一行 JSON。
///
/// 状态行的措辞**从 [`PublishReceipt::published()`] 派生**，不另设判据：终端说「已发布」
/// 与调用方读 `execution` 得出不同结论，是最难查的一类分歧（`invariants.toml` id=10 的
/// 同源教训）。
fn receipt_lines(receipt: &PublishReceipt) -> Vec<String> {
    let status = match receipt.execution {
        Execution::Published => "已发布",
        Execution::PackageReady => "已就绪待人工确认（未核实发布）",
        Execution::Previewed => "未执行（预演）",
    };
    let mut lines = vec![
        format!("status: {status}"),
        format!("detail: {}", receipt.detail),
    ];
    if let Some(url) = &receipt.url {
        lines.push(format!("url: {url}"));
    }
    if let Some(skipped) = &receipt.skipped {
        lines.push(format!("skipped: {} ({})", skipped.code, skipped.reason));
    }
    lines.push(format!(
        "receipt: {}",
        crate::receipt::sealed_receipt_json(receipt)
    ));
    lines
}

/// 字节数 → 人读的容量。
fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KiB", "MiB", "GiB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} {}", UNITS[0])
    } else {
        format!("{:.1} {}", value, UNITS[unit])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::youtube::plan::VideoFormat;

    fn args(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }

    fn plan(lane: Lane, execute: bool) -> VideoPlan {
        VideoPlan {
            file: PathBuf::from("clip.mp4"),
            title: "标题".to_owned(),
            description: String::new(),
            tags: Vec::new(),
            privacy: Privacy::Private,
            lane,
            made_for_kids: None,
            execute,
            headed: false,
            article: None,
        }
    }

    /// 车道矩阵：3 个车道 × 2 种凭据状态，6 个格子逐个点名。
    ///
    /// 这条表是「有 API 就用 API，没有就自动化」这句话的唯一可证伪形式。特别是
    /// `(Api, false) => Refused`：一旦有人把它改成静默降级到浏览器，预演讲的风险等级
    /// 就和实际执行的不是一回事了。
    #[test]
    fn the_lane_matrix_is_exhaustive() {
        assert_eq!(choose_lane(Lane::Auto, true), Chosen::Api);
        assert_eq!(choose_lane(Lane::Auto, false), Chosen::Browser);
        assert_eq!(choose_lane(Lane::Api, true), Chosen::Api);
        assert!(matches!(choose_lane(Lane::Api, false), Chosen::Refused(_)));
        assert_eq!(choose_lane(Lane::Browser, true), Chosen::Browser);
        assert_eq!(choose_lane(Lane::Browser, false), Chosen::Browser);
    }

    /// `Refused` 的文案必须自带两条出路：换 `--via auto`，或去跑 `auth`。只说「缺凭据」
    /// 会让人去翻文档猜键名。
    #[test]
    fn refusal_names_the_way_out() {
        let Chosen::Refused(reason) = choose_lane(Lane::Api, false) else {
            panic!("api 无凭据必须是 Refused");
        };
        for needle in ["--via auto", "moonpub youtube auth", auth::CLIENT_ID_ENV] {
            assert!(reason.contains(needle), "拒绝理由少了 {needle}：{reason}");
        }
        assert!(!reason.contains("请设置环境变量就完事"), "不能只把球踢回去");
    }

    #[test]
    fn chosen_labels_are_wired_to_the_matrix() {
        assert_eq!(Chosen::Api.label(), "api");
        assert_eq!(Chosen::Browser.label(), "browser");
        // `Refused` 不是车道，label 不能长得像一条真车道（预演文案会被误读成「会走这条」）。
        assert_eq!(Chosen::Refused("x".to_owned()).label(), "none");
    }

    /// 护栏自己怎么判：`mutates()` 与 `execute` 两个算子都变异过（见 bili 的同名注释）。
    #[test]
    fn the_execute_guard_only_runs_when_both_halves_agree() {
        assert!(is_dry_run(Risk::Mutating, false), "会改状态且没开关 → 预演");
        assert!(!is_dry_run(Risk::Mutating, true));
        // status 是 Local：它没有「执行」可言，不该被要求带 --execute。
        assert!(!is_dry_run(Risk::Local, false));
        assert!(!is_dry_run(Risk::Session, true));
        assert!(
            !is_dry_run(Risk::Session, false),
            "授权步骤本身不该被当成预演"
        );
    }

    #[test]
    fn risk_levels_match_the_subcommands() {
        assert_eq!(YoutubeCommand::Status.risk(), Risk::Local);
        assert_eq!(YoutubeCommand::Auth.risk(), Risk::Session);
        assert_eq!(
            YoutubeCommand::Upload(plan(Lane::Auto, false)).risk(),
            Risk::Mutating
        );
        // 带了 --execute 仍然是 Mutating：风险级别描述能力，不描述这次是否真发。
        assert_eq!(
            YoutubeCommand::Upload(plan(Lane::Auto, true)).risk(),
            Risk::Mutating
        );
    }

    #[test]
    fn missing_subcommand_lists_every_variant() {
        let error = parse_youtube_command(&[]).unwrap_err().to_string();
        for variant in ["status", "auth", "upload"] {
            assert!(error.contains(variant), "usage 少了 {variant}：{error}");
        }
    }

    #[test]
    fn unknown_subcommand_keeps_the_youtube_prefix() {
        let error = parse_youtube_command(&args(&["pusblish"]))
            .unwrap_err()
            .to_string();
        assert!(error.contains("youtube pusblish"), "{error}");
    }

    #[test]
    fn status_and_auth_take_no_arguments() {
        assert_eq!(
            parse_youtube_command(&args(&["status"])).unwrap(),
            YoutubeCommand::Status
        );
        // 多余的位置参数说明用户以为它在接收别的东西，报错比忽略有用。
        assert!(parse_youtube_command(&args(&["status", "clip.mp4"])).is_err());
        assert!(parse_youtube_command(&args(&["auth", "--execute"])).is_err());
        assert!(parse_youtube_command(&args(&["status", "--nope"])).is_err());
    }

    #[test]
    fn upload_takes_the_file_as_a_positional_or_a_flag() {
        let YoutubeCommand::Upload(one) =
            parse_youtube_command(&args(&["upload", "clip.mp4", "--title", "T"])).unwrap()
        else {
            panic!("应为 upload");
        };
        assert_eq!(one.file, PathBuf::from("clip.mp4"));
        assert_eq!(one.title, "T");

        let YoutubeCommand::Upload(two) =
            parse_youtube_command(&args(&["upload", "--file", "clip.mp4", "--title", "T"]))
                .unwrap()
        else {
            panic!("应为 upload");
        };
        assert_eq!(two.file, PathBuf::from("clip.mp4"));

        // 两处都给且不一致：报错，不猜。
        assert!(
            parse_youtube_command(&args(&[
                "upload", "a.mp4", "--file", "b.mp4", "--title", "T"
            ]))
            .is_err()
        );
        // 给得一致就放过（脚本里两种写法混用是常态）。
        assert!(
            parse_youtube_command(&args(&[
                "upload", "a.mp4", "--file", "a.mp4", "--title", "T"
            ]))
            .is_ok()
        );
        // 一个都没有：连位置参数都没有时标题也无从兜底。
        assert!(parse_youtube_command(&args(&["upload", "--title", "T"])).is_err());
        // 多出来的位置参数是打错了。
        assert!(
            parse_youtube_command(&args(&["upload", "a.mp4", "b.mp4", "--title", "T"])).is_err()
        );
    }

    /// 参数顺序不该改变结果：`src/cli.rs` 那条 #168/#171 的教训（flag 前置后
    /// 「第一个非 flag token 是文章路径」就不成立了）在子命令里同样成立。
    #[test]
    fn upload_is_order_independent() {
        let a = parse_youtube_command(&args(&[
            "upload",
            "clip.mp4",
            "--title",
            "标题",
            "--privacy",
            "unlisted",
            "--execute",
        ]))
        .unwrap();
        let b = parse_youtube_command(&args(&[
            "upload",
            "--execute",
            "--privacy",
            "unlisted",
            "--title",
            "标题",
            "clip.mp4",
        ]))
        .unwrap();
        assert_eq!(a, b);
    }

    #[test]
    fn defaults_are_the_conservative_ones() {
        let YoutubeCommand::Upload(only) =
            parse_youtube_command(&args(&["upload", "clip.mp4"])).unwrap()
        else {
            panic!("应为 upload");
        };
        assert_eq!(only.privacy, Privacy::Private, "默认必须是不可见");
        assert_eq!(only.lane, Lane::Auto);
        assert!(!only.execute, "不带开关就是预演");
        assert_eq!(only.made_for_kids, None, "不替用户做 COPPA 判断");
        // 没给标题时用文件名兜底。
        assert_eq!(only.title, "clip");
    }

    #[test]
    fn privacy_and_via_reject_anything_else() {
        assert!(
            parse_privacy(Some("pubic")).is_err(),
            "打错的 public 不能放行"
        );
        assert!(
            parse_privacy(Some("PUBLIC")).is_ok(),
            "隐私档位大小写不敏感（见 `Privacy::parse`）"
        );
        assert!(
            parse_privacy(Some("Publicc")).is_err(),
            "多一个字母不是大小写问题，是打错了"
        );
        assert_eq!(parse_privacy(None).unwrap(), Privacy::Private);
        assert_eq!(parse_privacy(Some("public")).unwrap(), Privacy::Public);
        assert!(parse_lane(Some("apia")).is_err());
        assert_eq!(parse_lane(Some("cdp")).unwrap(), Lane::Browser);
        assert!(
            parse_youtube_command(&args(&["upload", "clip.mp4", "--privacy", "pubic"])).is_err()
        );
    }

    #[test]
    fn kids_only_accepts_the_documented_words() {
        assert!(parse_kids("yes").unwrap());
        assert!(!parse_kids("no").unwrap());
        assert!(parse_kids(" YES ").unwrap(), "两侧空白不该让有效值失效");
        assert!(!parse_kids("NO").unwrap(), "大小写不该让有效值失效");
        // 法律判断不接受「1/on/true」这类顺手写法：对外只写了 yes|no，多收一个词
        // 就是让脚本作者按文档写却撞上一个没人承诺过的隐式值。
        for bad in ["1", "0", "on", "true", "false", "true-ish", "", "maybe"] {
            assert!(parse_kids(bad).is_err(), "`{bad}` 不该被当成 COPPA 声明");
        }
    }

    /// 重复 `--tag` 合并、去重、保序。
    #[test]
    fn repeated_tags_merge_in_first_seen_order() {
        let merged = merge_tags(&args(&["a,b", "b, c", "", "  , d"]));
        assert_eq!(merged, vec!["a", "b", "c", "d"]);
        // 去重忽略大小写，但保留首次出现的写法（平台按前置标签加权，顺序是信息）。
        assert_eq!(merge_tags(&args(&["Rust", "rust"])), vec!["Rust"]);
        assert!(merge_tags(&[]).is_empty());
        assert_eq!(
            parse_youtube_command(&args(&["upload", "c.mp4", "--tag", "a,b", "--tag", "b"]))
                .map(|c| match c {
                    YoutubeCommand::Upload(p) => p.tags,
                    _ => unreachable!(),
                })
                .unwrap(),
            vec!["a", "b"]
        );
    }

    #[test]
    fn unknown_and_switch_value_errors_name_the_flag() {
        let error = parse_youtube_command(&args(&["upload", "c.mp4", "--tilte", "x"]))
            .unwrap_err()
            .to_string();
        assert!(error.contains("--tilte"), "{error}");
        // 开关后面跟的是另一个开关时，不能把它当成值吞掉。
        let error = parse_youtube_command(&args(&["upload", "c.mp4", "--title", "--privacy"]))
            .unwrap_err()
            .to_string();
        assert!(error.contains("--title"), "{error}");
    }

    #[test]
    fn status_report_prints_names_never_values() {
        let dir = std::env::temp_dir().join(format!("moonpub-yt-status-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let token = dir.join("youtube-oauth.json");
        std::fs::write(&token, r#"{"refresh_token":"super-secret-value"}"#).unwrap();

        let env = Environment {
            client_id: Some("abcdef1234567890.apps.googleusercontent.com".to_owned()),
            client_secret: Some("Gs3cr3t-not-printed".to_owned()),
            refresh_token: None,
            file_refresh_token: Some("super-secret-value".to_owned()),
        };
        let report = status_report(&env, &token, Risk::Local);
        // 值一个都不能出现。
        for secret in ["super-secret-value", "Gs3cr3t-not-printed"] {
            assert!(!report.contains(secret), "status 泄漏了凭据值：{report}");
        }
        for name in [
            auth::CLIENT_ID_ENV,
            auth::CLIENT_SECRET_ENV,
            auth::REFRESH_TOKEN_ENV,
        ] {
            assert!(report.contains(name), "少了 {name}：{report}");
        }
        assert!(report.contains("lane (--via auto): api"), "{report}");
        // `set` / `unset` 两个词必须逐字对得上：它们是用户判断「我到底配了没有」的
        // 唯一依据，换成任何占位串（变异测试试出 `xyzzy` / 空串都能绿）等于 status 白跑。
        assert!(
            report.contains(&format!("{}: set", auth::CLIENT_ID_ENV)),
            "{report}"
        );
        assert!(
            report.contains(&format!("{}: set", auth::CLIENT_SECRET_ENV)),
            "{report}"
        );
        assert!(
            report.contains(&format!("{}: unset", auth::REFRESH_TOKEN_ENV)),
            "{report}"
        );
        assert!(report.contains("next: moonpub youtube upload"), "{report}");
        assert!(
            report.contains(Risk::Local.label()),
            "risk 行必须来自 label()"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 缺哪几样就只列哪几样，并且 next 必须指向**能补齐它**的那一步。
    #[test]
    fn status_next_step_matches_what_is_actually_missing() {
        let dir = std::env::temp_dir().join(format!("moonpub-yt-missing-{}", std::process::id()));
        let absent = dir.join("nope.json");

        // 全空：不能指向 `moonpub youtube auth`（那条命令正需要这两个值 = 死循环）。
        let empty = Environment {
            client_id: None,
            client_secret: None,
            refresh_token: None,
            file_refresh_token: None,
        };
        let report = status_report(&empty, &absent, Risk::Local);
        assert!(
            report.contains(
                "missing: YOUTUBE_CLIENT_ID, YOUTUBE_CLIENT_SECRET, YOUTUBE_REFRESH_TOKEN"
            ),
            "{report}"
        );
        assert!(report.contains("Google Cloud Console"), "{report}");
        assert!(report.contains("lane (--via auto): browser"), "{report}");
        assert!(report.contains("absent"), "{report}");
        // 全空时三个变量都必须写 `unset`，一个都不能被 `yes_no` 的改动糊过去。
        for name in [
            auth::CLIENT_ID_ENV,
            auth::CLIENT_SECRET_ENV,
            auth::REFRESH_TOKEN_ENV,
        ] {
            assert!(
                report.contains(&format!("{name}: unset")),
                "{name} 没被说成 unset：{report}"
            );
        }

        // 只有 client 对：next 才该是 `auth`。
        let pair = Environment {
            client_id: Some("id".to_owned()),
            client_secret: Some("secret".to_owned()),
            refresh_token: None,
            file_refresh_token: None,
        };
        let report = status_report(&pair, &absent, Risk::Local);
        assert_eq!(
            report
                .lines()
                .find(|line| line.starts_with("missing:"))
                .unwrap(),
            "missing: YOUTUBE_REFRESH_TOKEN"
        );
        assert!(report.contains("moonpub youtube auth"), "{report}");
        assert!(!report.contains("Google Cloud Console"), "{report}");
    }

    /// 文件在、内容坏了：必须说「present but …」，不能并入 absent。
    #[test]
    fn a_broken_token_file_is_not_reported_as_absent() {
        let dir = std::env::temp_dir().join(format!("moonpub-yt-broken-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let token = dir.join("youtube-oauth.json");
        std::fs::write(&token, "{ not json").unwrap();
        let env = Environment {
            client_id: Some("id".to_owned()),
            client_secret: Some("secret".to_owned()),
            refresh_token: None,
            file_refresh_token: auth::file_token_at(&token),
        };
        let report = status_report(&env, &token, Risk::Local);
        assert!(
            report.contains("present but unreadable"),
            "坏文件被并成了 absent，用户会去重跑 auth：{report}"
        );
        assert!(
            report.contains("missing: YOUTUBE_REFRESH_TOKEN"),
            "{report}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_blank_environment_value_is_not_a_credential() {
        let env = Environment {
            client_id: Some("   ".to_owned()),
            client_secret: Some("s".to_owned()),
            refresh_token: Some("".to_owned()),
            file_refresh_token: None,
        };
        // `status_report` 直接读字段，所以空白串会显示 set —— 这里断言的是**探测**的结论，
        // 而探测才是车道判据的来源。
        let report_probe = auth::probe(&env);
        assert!(!report_probe.client_id, "全空白不算配置了");
        assert!(!report_probe.refresh_token);
        assert!(!report_probe.api_ready());
    }

    #[test]
    fn human_size_reads_like_a_person_would() {
        assert_eq!(human_size(0), "0 B");
        assert_eq!(human_size(999), "999 B");
        assert_eq!(human_size(1024), "1.0 KiB");
        assert_eq!(human_size(1536), "1.5 KiB");
        assert_eq!(human_size(5 * 1024 * 1024), "5.0 MiB");
        assert_eq!(human_size(3 * 1024 * 1024 * 1024), "3.0 GiB");
        // 上限单位之后不再除，不能溢出成负数或 `inf`。
        assert!(human_size(u64::MAX).ends_with("GiB"));
    }

    #[test]
    fn preview_is_the_same_lane_the_run_would_take() {
        let checked = checked_plan(Lane::Browser, false);
        let chosen = choose_lane(checked.plan.lane, true);
        let text = render_preview(&checked, &chosen, Risk::Mutating);
        assert!(text.contains("lane: browser"), "{text}");
        assert!(text.contains(Risk::Mutating.label()), "{text}");
        assert!(text.contains("\"title\""), "必须打印真发出去的请求体");
        assert!(text.contains("privacy: private"), "{text}");
        assert!(text.contains("status: 未执行（预演）"), "{text}");
        assert!(text.contains(SKIP_DRY_RUN), "{text}");
        // 浏览器车道的额外提示。
        assert!(text.contains("独立 profile"), "{text}");
    }

    #[test]
    fn preview_names_missing_credentials_without_hiding_the_lane() {
        let checked = checked_plan(Lane::Auto, false);
        let text = render_preview(&checked, &choose_lane(Lane::Auto, false), Risk::Mutating);
        assert!(text.contains("lane: browser"), "{text}");
        // API 车道就绪时不能还写着 browser（预演与执行说两套话）。
        let api = render_preview(&checked, &choose_lane(Lane::Auto, true), Risk::Mutating);
        assert!(api.contains("lane: api"), "{api}");
        assert!(!api.contains("独立 profile"), "{api}");
    }

    #[test]
    fn warnings_reach_the_preview() {
        let mut checked = checked_plan(Lane::Api, false);
        checked.warnings.push("标签总长度可能超平台口径".to_owned());
        let text = render_preview(&checked, &Chosen::Api, Risk::Mutating);
        assert!(text.contains("warnings:"), "{text}");
        assert!(text.contains("标签总长度可能超平台口径"), "{text}");
        // 没有 warning 时不该印空段。
        let clean = render_preview(
            &checked_plan(Lane::Api, false),
            &Chosen::Api,
            Risk::Mutating,
        );
        assert!(!clean.contains("warnings:"), "{clean}");
    }

    /// 广告法高危词：预演只警告不拒（warnings 段带上命中），`--execute` 在开浏览器 /
    /// 读凭据之前以 BuildFailed(step=youtube) 拒绝。
    #[test]
    fn copy_risk_warns_on_dry_run_and_refuses_execute_before_any_upload() {
        let mut dry = plan(Lane::Browser, false);
        dry.file = video_fixture();
        dry.title = "行业第一的教程".to_owned();
        let (text, receipt) =
            run_upload_capture(&dry, Risk::Mutating).expect("预演不该被高危词打断");
        assert!(receipt.is_none(), "预演不产生发布回执");
        assert!(text.contains("warnings:"), "{text}");
        assert!(
            text.contains("广告法高危词") && text.contains("第一@title"),
            "预演要把命中写进 warnings 段：{text}"
        );

        let mut run = dry.clone();
        run.execute = true;
        run.lane = Lane::Browser;
        let err =
            run_upload_capture(&run, Risk::Mutating).expect_err("--execute 必须在高危词上硬拒");
        assert!(
            matches!(&err, AppError::BuildFailed { step: "youtube", message } if message.contains("第一@title")),
            "{err:?}"
        );
    }

    #[test]
    fn explicit_api_without_credentials_fails_before_any_request() {
        let command = YoutubeCommand::Upload(plan(Lane::Api, true));
        // `run_upload` 会去读真实进程环境；这里断言的是判据本身，不跑真链路。
        let Chosen::Refused(_) = choose_lane(
            Lane::Api,
            auth::probe(&Environment {
                client_id: None,
                client_secret: None,
                refresh_token: None,
                file_refresh_token: None,
            })
            .api_ready(),
        ) else {
            panic!("--via api 无凭据必须是 Refused");
        };
        assert_eq!(command.risk(), Risk::Mutating);
    }

    #[test]
    fn receipt_lines_derive_the_status_from_the_execution_tier() {
        let lines = |execution| {
            receipt_lines(&PublishReceipt {
                platform: PLATFORM,
                execution,
                url: Some("https://youtu.be/abc123DEF-_".to_owned()),
                skipped: None,
                detail: "d".to_owned(),
            })
        };
        assert!(
            lines(Execution::Published)
                .iter()
                .any(|line| line == "status: 已发布")
        );
        assert!(
            !lines(Execution::PackageReady)
                .iter()
                .any(|line| line.contains("已发布"))
        );
        assert!(
            lines(Execution::PackageReady)
                .iter()
                .any(|line| line.contains("未核实"))
        );
        assert!(
            lines(Execution::Previewed)
                .iter()
                .any(|line| line.contains("未执行"))
        );
        // JSON 行必须在，且 `execution` 用的是契约值而不是中文。
        let json = lines(Execution::Published)
            .iter()
            .find(|line| line.starts_with("receipt: "))
            .unwrap()
            .trim_start_matches("receipt: ")
            .to_owned();
        let value: Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["execution"], "published");
        assert_eq!(value["platform"], PLATFORM);
        assert_eq!(value["url"], "https://youtu.be/abc123DEF-_");
        assert_eq!(value["seal"]["algo"], "v1");
        for column in ["proven", "assumed", "not_covered"] {
            assert!(
                value[column]
                    .as_array()
                    .is_some_and(|items| !items.is_empty()),
                "receipt 缺 {column}：{json}"
            );
        }
    }

    /// API 车道：`Published` 只能建立在平台自己的 `uploadStatus` 上。
    #[test]
    fn api_receipt_only_claims_published_on_a_readback() {
        let upload = |readback| api::Upload {
            id: "abc123DEF-_".to_owned(),
            url: "https://youtu.be/abc123DEF-_".to_owned(),
            readback,
        };
        let receipt = |readback, privacy| api_receipt(&upload(readback), privacy);

        let public = receipt(api::Readback::Processed, Privacy::Public);
        assert!(public.published());
        // `watchable` 这个 guard 的两个翻转都只改文案不改 execution，所以必须按**分支
        // 文字**断言：只断 `published()` 的话，「private 也说成别人能看到」照样绿。
        assert!(
            public.detail.contains("转码完成且可见性是 public"),
            "{}",
            public.detail
        );
        assert!(
            public.detail.contains("平台自述 uploadStatus=processed"),
            "平台原词必须与人的话同行：{}",
            public.detail
        );
        // 转码完成但可见性不是 public：状态是已发布（平台状态确实变了），但文案不能说
        // 「别人能看到」。
        let unlisted = receipt(api::Readback::Processed, Privacy::Unlisted);
        assert!(unlisted.published());
        assert!(
            unlisted.detail.contains("不能公开看到"),
            "{}",
            unlisted.detail
        );
        assert!(
            !unlisted.detail.contains("转码完成且可见性是 public"),
            "guard 被改成恒真就会落到 public 那一条 arm：{}",
            unlisted.detail
        );
        // 还在转码：已发布（视频记录已在平台），但要说清此刻打不开。
        let processing = receipt(api::Readback::Uploaded, Privacy::Public);
        assert!(processing.published());
        assert!(processing.detail.contains("转码"), "{}", processing.detail);
        // 平台说转码失败 → 不算已发布。`status == "failed"` 的 guard 被改成恒真/恒假
        // 都仍返 `PackageReady`，所以要把「哪条 arm」写进断言，而不是只看终态。
        let failed = receipt(api::Readback::Other("failed".to_owned()), Privacy::Public);
        assert!(!failed.published());
        assert_eq!(failed.execution, Execution::PackageReady);
        assert!(failed.detail.contains("转码失败"), "{}", failed.detail);
        assert!(
            failed.detail.contains("平台自述 uploadStatus=failed"),
            "{}",
            failed.detail
        );
        // 回读没结论 → 也不能算已核实。
        let unknown = receipt(
            api::Readback::Unconfirmed("still propagating".to_owned()),
            Privacy::Public,
        );
        assert!(!unknown.published());
        assert!(unknown.detail.contains("回读未确认"), "{}", unknown.detail);
        // 认不出的状态值原样带出来，不翻译成成功（也不能被归成「转码失败」）。
        let odd = receipt(api::Readback::Other("zesty".to_owned()), Privacy::Public);
        assert!(!odd.published());
        assert!(odd.detail.contains("zesty"), "{}", odd.detail);
        assert!(
            !odd.detail.contains("转码失败"),
            "未知状态被 `==`→`!=` 归成了失败：{}",
            odd.detail
        );
        assert!(
            odd.detail.contains("平台自述 uploadStatus=zesty"),
            "{}",
            odd.detail
        );
        // 回读没结论时**没有**平台原词可带（`Readback::Unconfirmed::wire()` 是 None），
        // 所以不能凭空写一个——那是把「没读到」洗成「平台说了话」。
        assert!(!unknown.detail.contains("平台自述"), "{}", unknown.detail);
        // 三条路径都必须带 url：有 id 就有可核对的链接。
        assert!(
            receipt(api::Readback::Uploaded, Privacy::Private)
                .url
                .is_some()
        );
    }

    /// 入口函数本身也要有人测：只测纯函数的话，「路由接错」「入口返个空串」这两类
    /// 恰好在用户实际敲的那条路径上，而它们在全是纯函数测试的套件里不会变红。
    /// 这里只走**不发请求也不开浏览器**的两条：`status` 全程离线，`upload` 不带
    /// `--execute` 停在预演（车道显式写定 browser，所以结果与本机是否配了凭据无关）。
    #[test]
    fn the_cli_entry_points_reach_their_offline_reports() {
        let status = run_youtube(&YoutubeCommand::Status).unwrap();
        // 只断「与环境无关」的行：本机配没配凭据会换掉 `lane:` 的值与 next/missing 那一段，
        // 把环境写进断言只会得到一台机器上能过的测试。
        for needle in [
            &format!("risk: {}", Risk::Local.label()),
            "lane (--via auto):",
            "token file:",
            "next:",
        ] {
            assert!(
                status.contains(needle),
                "status 入口少了 {needle}：{status}"
            );
        }
        // 入口返空串 / 返固定串是整函数替换的两个算子，形状断言能同时拦住它们。
        assert_ne!(status.trim(), "");
        assert!(
            status.lines().count() >= 6,
            "status 只该有一行占位：{status}"
        );

        let mut only = plan(Lane::Browser, false);
        only.file = video_fixture();
        let preview = run_upload(&only, Risk::Mutating).unwrap();
        assert!(preview.contains("lane: browser"), "{preview}");
        assert!(preview.contains("status: 未执行（预演）"), "{preview}");
        assert!(preview.contains(SKIP_DRY_RUN), "{preview}");
        assert!(
            preview.contains(&format!("risk: {}", Risk::Mutating.label())),
            "{preview}"
        );
        // 预演路径绝不碰浏览器：真跑了自动化车道就会留下一个 Chrome profile。
        assert!(!preview.contains("已发布"), "{preview}");
    }

    /// 真跑完那条路的收尾。`credential:` 那一行是「传到哪个频道」的唯一回看证据
    /// （API 车道才给），所以它的有无必须被断言，不是只断「输出了点什么」。
    #[test]
    fn render_receipt_keeps_the_credential_evidence_line() {
        let checked = checked_plan(Lane::Api, true);
        let receipt = api_receipt(
            &api::Upload {
                id: "abc123DEF-_".to_owned(),
                url: "https://youtu.be/abc123DEF-_".to_owned(),
                readback: api::Readback::Uploaded,
            },
            Privacy::Private,
        );
        let with_credential = render_receipt(
            &checked,
            &Chosen::Api,
            &receipt,
            Some("abcdef12… via env"),
            Risk::Mutating,
        );
        for needle in [
            &format!("risk: {}", Risk::Mutating.label()),
            "lane: api",
            "file:",
            "credential: abcdef12… via env",
            "status: ",
            "receipt: ",
        ] {
            assert!(
                with_credential.contains(needle),
                "收尾输出少了 {needle}：{with_credential}"
            );
        }
        // 自动化车道没有 OAuth 身份，不能凭空多出一行 credential:。
        let without = render_receipt(&checked, &Chosen::Browser, &receipt, None, Risk::Mutating);
        assert!(!without.contains("credential:"), "{without}");
    }

    /// 自动化车道：三个条件缺一不可（判据本身在 `browser::Staged::confirmed`）。
    #[test]
    fn browser_receipt_needs_id_and_clean_fields() {
        let staged = |id: Option<&str>, problem: &[&'static str], clicked: bool| browser::Staged {
            video_id: id.map(str::to_owned),
            verified: Vec::new(),
            problem: problem.to_vec(),
            publish_clicked: clicked,
            visibility_confirmed: true,
            notes: Vec::new(),
        };
        let checked = checked_plan(Lane::Browser, true);

        let done = browser_receipt(&staged(Some("abc123DEF-_"), &[], true), &checked);
        assert!(done.published());
        assert_eq!(done.url.as_deref(), Some("https://youtu.be/abc123DEF-_"));
        assert!(done.skipped.is_none());

        // 点了但没 id：不能替平台说已发布。
        let no_id = browser_receipt(&staged(None, &[], true), &checked);
        assert!(!no_id.published());
        assert_eq!(no_id.execution, Execution::PackageReady);

        // 字段没回读一致：即便发布了也不能说这条视频是好的。
        let bad_field = browser_receipt(&staged(Some("abc123DEF-_"), &["title"], true), &checked);
        assert!(!bad_field.published());
        assert!(bad_field.detail.contains("title"), "{}", bad_field.detail);

        // 没回读到目标可见性选中：可能只是私享草稿，不能记成已发布。
        let mut unverified = staged(Some("abc123DEF-_"), &[], true);
        unverified.visibility_confirmed = false;
        let not_public = browser_receipt(&unverified, &checked);
        assert!(!not_public.published());
        assert_eq!(not_public.execution, Execution::PackageReady);
        assert!(
            not_public.detail.contains("可见性未确认"),
            "{}",
            not_public.detail
        );

        // 停在发布前：`skipped.code` 要能被人拿去分支。
        let mut held = staged(None, &[], false);
        held.notes.push(
            browser::publish_gate(false, Privacy::Private)
                .hold_reason()
                .expect("没 --execute 必须是 Hold")
                .to_owned(),
        );
        let receipt = browser_receipt(&held, &checked_plan(Lane::Browser, false));
        assert!(!receipt.published());
        assert_eq!(
            receipt.skipped.as_ref().map(|s| s.code),
            Some(SKIP_PUBLISH_HELD)
        );
        assert!(receipt.detail.contains("--execute"), "{}", receipt.detail);
    }

    /// 闸门理由必须真的进回执，否则用户只看到「没发」而不知道为什么。
    #[test]
    fn held_receipt_carries_the_reason() {
        let mut staged = browser::Staged {
            video_id: None,
            verified: Vec::new(),
            problem: Vec::new(),
            publish_clicked: false,
            visibility_confirmed: false,
            notes: vec!["public 需要人点最后一步".to_owned()],
        };
        let receipt = browser_receipt(&staged, &checked_plan(Lane::Browser, true));
        assert!(
            receipt.detail.contains("public 需要人点最后一步"),
            "{:?}",
            receipt
        );
        staged.notes.clear();
        let bare = browser_receipt(&staged, &checked_plan(Lane::Browser, true));
        assert!(
            bare.detail.contains("勿盲目重跑"),
            "没 note 时也要劝住重跑：{}",
            bare.detail
        );
    }

    fn checked_plan(lane: Lane, execute: bool) -> CheckedPlan {
        let mut only = plan(lane, execute);
        only.file = video_fixture();
        only.title = "一条带\"引号\"的标题".to_owned();
        CheckedPlan {
            plan: only,
            format: VideoFormat::Mp4,
            size_bytes: 1024,
            warnings: Vec::new(),
            copy_risk_high: Vec::new(),
            ai_declaration_required: false,
        }
    }

    /// 一个真实的最小 mp4：`check()` 会 stat 它、读它的魔数，所以不能是假路径。
    fn video_fixture() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("moonpub-yt-cli-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("clip.mp4");
        let mut bytes = vec![0u8; 32];
        bytes[4..8].copy_from_slice(b"ftyp");
        bytes[8..12].copy_from_slice(b"isom");
        std::fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn refresh_token_must_be_present_or_say_so() {
        let good = serde_json::json!({"refresh_token": "1//xyz", "access_token": "ya29"});
        assert_eq!(refresh_token_from(&good).unwrap(), "1//xyz");
        assert_eq!(
            refresh_token_from(&serde_json::json!({"refresh_token": "  spaced  "})).unwrap(),
            "spaced",
            "两侧空白不该让 token 带着空格落盘"
        );
        // Google 只回 access_token 的情况：必须失败并指出 `prompt=consent`。
        for shape in [
            serde_json::json!({"access_token": "ya29"}),
            serde_json::json!({"refresh_token": ""}),
            serde_json::json!({"refresh_token": "   "}),
            serde_json::json!({"refresh_token": null}),
            serde_json::json!([]),
        ] {
            let error = refresh_token_from(&shape).unwrap_err().to_string();
            assert!(error.contains("refresh_token"), "{error}");
            assert!(
                error.contains("prompt=consent") || error.contains("moonpub youtube auth"),
                "必须给出下一步：{error}"
            );
        }
    }

    /// 授权计划：没有 client 对时必须失败，且**不能**指向 `moonpub youtube auth`。
    #[test]
    fn consent_plan_refuses_to_send_you_in_a_loop() {
        let empty = Environment {
            client_id: None,
            client_secret: None,
            refresh_token: None,
            file_refresh_token: None,
        };
        let error = auth::consent_plan(&empty).unwrap_err().to_string();
        assert!(error.contains("Google Cloud Console"), "{error}");
        // 不是「不能提 auth」，而是「auth 必须排在 Console 之后」：全空时的正确食谱
        // 正是「先去 Console 建客户端 → 配 env → 再跑 auth」，按子串一刀切会误杀它。
        let console = error.find("Google Cloud Console").expect("Console 步骤");
        if let Some(at) = error.find("moonpub youtube auth") {
            assert!(console < at, "把 auth 排在 Console 前面是死循环：{error}");
        }

        let pair = Environment {
            client_id: Some("cid".to_owned()),
            client_secret: Some("secret".to_owned()),
            refresh_token: None,
            file_refresh_token: None,
        };
        let consent = auth::consent_plan(&pair).unwrap();
        assert!(consent.url.contains("cid"), "{}", consent.url);
        assert!(
            consent.url.contains(&consent.state),
            "state 必须嵌在 URL 里"
        );
        assert!(
            consent.url.contains("prompt=consent"),
            "离线授权必须带 prompt=consent"
        );
        assert!(
            consent.url.contains("youtube.upload"),
            "scope 必须出现在授权页"
        );
        assert_eq!(
            consent.redirect_uri,
            format!("http://localhost:{}", auth::CALLBACK_PORT)
        );
    }

    /// `Consent::state` 每次都不同：两个并发运行的回调不能互相认领。
    #[test]
    fn consent_states_are_not_reused() {
        let pair = Environment {
            client_id: Some("cid".to_owned()),
            client_secret: Some("secret".to_owned()),
            refresh_token: None,
            file_refresh_token: None,
        };
        assert_ne!(
            auth::consent_plan(&pair).unwrap().state,
            auth::consent_plan(&pair).unwrap().state
        );
    }
}
