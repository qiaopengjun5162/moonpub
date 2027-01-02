use std::io;
use std::net::IpAddr;
use std::path::PathBuf;

use crate::wechat_whitelist::FailurePhase;

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error(
        "missing command — first time? run `moonpub init --yes && moonpub doctor`\n\n{help}",
        help = help_text()
    )]
    MissingCommand,

    #[error("missing value for {0}")]
    MissingValue(&'static str),

    #[error("missing value for {0}")]
    MissingValueString(String),

    /// 破坏性动作缺少显式 `--yes` 的越权拒绝（`archive apply` / `retention apply`）。
    ///
    /// 与普通 [`AppError::MissingValue`] 的差别只在 `--json` 输出：拒绝要交给编排器
    /// `action=refused_needs_confirmation` 的拒绝外信封（`payload_json`，与成功同 schema），
    /// 不能往 `error/v1` 顶层塞字段——那份信封的键集合被 `tests/json_error_contract.rs`
    /// 冻结。退出码仍走 `protocol::error_exit_code`（归类 `missing_value` → 2），不新增
    /// 独立退出码。
    #[error("refused: {message}; nothing was written")]
    RefusedNeedsConfirmation {
        message: &'static str,
        /// `--json` 模式写给 stdout 的拒绝外信封（由 `knowledge` 构造）。
        payload_json: String,
    },

    #[error(
        "unknown option: {0}\n\nRun `moonpub help <command>` to see the options that command accepts."
    )]
    UnknownOption(String),

    #[error("unknown command: {0}{hint}", hint = unknown_command_hint(.0))]
    UnknownCommand(String),

    #[error("{}: {source}", .path.display())]
    Io { path: PathBuf, source: io::Error },

    /// 正文图片微信不收：不是 jpg/png，或超过 1 MB。
    ///
    /// 微信公众号的正文图上传接口只收 jpg/png、单张 ≤ 1 MB；SVG（Mermaid /
    /// 流程图 / 矢量图标）和超大照片在推送时才失败，而 `preflight` 只看文件
    /// 在不在、扩展名认不认识，会报「图片齐全」。用户按 preflight 的绿灯去
    /// push，收到一个和图片内容无关的 API 错误。这里把「为什么这张图传不
    /// 上去」直接写进错误，并给出可执行的下一步。
    #[error(
        "cannot prepare image for WeChat upload: {}\n  {reason}\n  {hint}",
        .path.display()
    )]
    ImagePrep {
        path: PathBuf,
        reason: String,
        hint: &'static str,
    },

    #[error("article path must point to a .md file: {}", .0.display())]
    InvalidArticlePath(PathBuf),

    /// frontmatter 的 `date` 既是 Zola 的 TOML 值，又是导出文件名的一部分。
    ///
    /// 它曾原样插值：换行能闭合 TOML 字符串注入新字段，`..` / `/` 能把导出写到
    /// 博客目录外。必须是严格的 `YYYY-MM-DD`，报错时带文件路径和原值方便定位。
    #[error(
        "invalid date in `{path}`: `{value}`\n  must be a real calendar date in YYYY-MM-DD form (e.g. 2026-01-01)\n  this value becomes both the Zola date field and the exported file name"
    )]
    InvalidDate { path: PathBuf, value: String },

    #[error("config already exists: {}", .0.display())]
    ConfigExists(PathBuf),

    /// `moonpub.toml` 里出现了未声明的键或段。
    ///
    /// 未知键以前被静默忽略：塞一个拼错的 `dry_run = true` 进配置，命令照常
    /// 启动，用户以为开关生效了——和「`--readonly` 拼错仍以可写方式启动」
    /// 是同一种事故形状（MCP filesystem 3.0.0 教训：未声明参数必须拒绝）。
    /// 错误码沿用 `invalid_config` 家族：都是本地配置不合法，不新增对外码。
    #[error(
        "unknown config key(s) in moonpub.toml: {keys}\n  undeclared keys are rejected instead of silently ignored — a misspelled key must never let a command start as if the setting applied\n  fix the name or remove the line(s), then run `moonpub doctor`",
        keys = .keys.join(", ")
    )]
    UnknownConfigKey { keys: Vec<String> },

    #[error("invalid number for {flag}: {value}")]
    InvalidNumber { flag: &'static str, value: String },

    #[error(
        "invalid theme name: {0}\n  run 'moonpub help render' or check [wechat] theme in moonpub.toml for valid names"
    )]
    InvalidThemeName(String),

    /// 显式写了封面风格名，但那个名字不存在。
    ///
    /// 以前只打一行 `⚠ 未知封面风格 …，已回退 editorial` 然后 exit 0 继续生成：
    /// 界面上一张「看起来正常」的封面，配色却是用户从没选过的暖米褐。而
    /// `render` 遇到写错的 `theme` 是直接 `invalid theme name` 硬失败——同一个
    /// 产品里两个长得一样的参数，一个报错一个不报，用户只会觉得「它没听见我」。
    #[error(
        "unknown cover style: {name}{hint}\n  run 'moonpub layout-recipes' for the {count} valid cover style names"
    )]
    UnknownCoverStyle {
        name: String,
        /// 尾随在名字后面的一行提示（可能是「这是正文主题名」或「你是不是想写 X」）。
        hint: String,
        count: usize,
    },

    /// `moonpub cards --style <name>` 写了不存在的卡片配色风格。
    ///
    /// 与封面风格一样硬失败、不静默回退：用户点名要渐变，悄悄给回默认浅色网格
    /// 等于没听见。沿用 `unknown_option` 对外码（值不合法也是用法错误），
    /// `next_step` 指向 `moonpub help cards`，不新增第 44 个错误码。
    #[error(
        "unknown card style: {name}\n  valid styles: {valid}\n  run 'moonpub help cards' to see how --style interacts with theme and accent",
        valid = crate::card_html::style_names().join(", ")
    )]
    UnknownCardStyle { name: String },

    #[error("invalid csv: {0}")]
    InvalidCsv(String),

    /// 参数本身不成立，不是通道问题。
    ///
    /// 以前 `delete-draft` 收到非数字 id 时报 `push_failed`：`first_check`
    /// 让人跑 `wechat-health`（查凭据 / IP 白名单 / 登录态），`next_step`
    /// 也是 `moonpub wechat-health`——用户只是把媒体素材 id 当成了草稿 id，
    /// 却被送去诊断一个完全健康的通道。
    #[error(
        "invalid media_id: `{media_id}`\n  delete-draft takes the numeric AppMsgId printed by `moonpub push` (media_id: …) or `moonpub list-drafts`\n  {reason}"
    )]
    InvalidMediaId {
        media_id: String,
        reason: &'static str,
    },

    #[error("missing env var: {0}{hint}", hint = missing_env_var_hint(.0))]
    MissingEnvVar(&'static str),

    #[error(
        "cookie mode does not cover `{command}`\n  cookie mode covers: {covered}\n  {alternative}",
        covered = cookie_commands_text()
    )]
    CookieAuthUnsupported {
        command: &'static str,
        alternative: String,
        /// Machine-readable next step; kept out of the human text on purpose —
        /// the human already gets a fully spelled-out command in `alternative`.
        next_command: String,
    },

    #[error("photo vision requires the OpenAI provider; set [ai] provider = \"openai\"")]
    PhotoVisionProviderUnsupported,

    #[error("photo vision input invalid: {0}")]
    PhotoVisionInput(String),

    /// `[ai]` 这段配置本身不合法：provider 的名字不认识。
    ///
    /// 单独一条是因为**这一次请求根本没发出去**：把它报成「通道失败」，人就会去
    /// 查网络和额度，而两者都是好的。判据同架构红线「错误码指向的 first_check 若
    /// 与用户实际做错的事无关，就说明码选错了」。
    #[error("invalid AI configuration: {message}")]
    AiConfigInvalid { message: String },

    /// AI provider 拒了这次请求，或者根本没连上。
    ///
    /// `reason` 装的是平台在状态体里自己写的那句话（额度用尽 / key 无效 / 限流），
    /// 不是 HTTP 状态码的复读：这三样的处置完全不同，只报「HTTP 402」等于让人猜。
    /// 与 `PushFailed` 分开是必须的——后者的 `first_check` / `next_step` / `lesson`
    /// 三个字段全压在微信通道上（凭据 / IP 白名单 / 登录态），AI 调用失败把人送去
    /// `moonpub wechat-health` 就是送到一个空房间。
    #[error(
        "AI provider request failed{status}: {reason}",
        status = ai_status_hint(*.status)
    )]
    AiRequestFailed { status: Option<u16>, reason: String },

    /// 模型输出被截断（撞上 `max_tokens`，或被内容审查切掉）。
    ///
    /// 这条必须失败，不能把半截文本当返回值交出去：`polish` / `expand` / `ship --ai`
    /// 拿到结果就直接覆盖用户原文，截断会静默吃掉文章结尾。写 `clean_model_output`
    /// 时定下的规矩是同一件事——宁可留下看得见的残缺，也不要写坏用户的文件。
    #[error(
        "AI output stopped early ({finish}): the reply is incomplete and nothing was written\n  {advice}",
        advice = ai_truncation_advice(*.cap, *.output_tokens)
    )]
    AiOutputTruncated {
        finish: String,
        /// 这次请求带上去的输出上限，来自调用处的常量，不是抄的。
        cap: u64,
        /// 平台报的实际产出 token 数；响应里没有 `usage` 时为 `None`。
        output_tokens: Option<u64>,
    },

    /// 视频来源查重依赖外部 `vkh`（视频知识库 CLI）。
    ///
    /// 「新来源」也算这条错误：它不是故障，但没有素材可用，调用方必须知道
    /// **这一次没有产出**，不能拿到退出码 0 就以为素材已经落盘。消息由调用处
    /// 拼好，这里只负责非零退出与统一的抬头。
    #[error("video source: {message}\n  {hint}")]
    VideoSource { message: String, hint: String },

    /// 链接拆解（`extract`）失败：缺外部工具、元数据解析失败、没有文稿却要求 AI 分析等。
    ///
    /// 不并进 `PushFailed`（下一步会指向微信通道）也不并进 `InvalidArticlePath`
    /// （拆的可以是一条链接或一段音频）。具体原因与可执行的下一步都写在 message 里。
    #[error("extract failed: {message}\n  {hint}")]
    ExtractFailed { message: String, hint: String },

    #[error("push failed: {message}{hint}", hint = ip_hint.as_ref().map(|ip| format!("\n  current IP: {ip} — add it to WeChat IP allowlist\n  if this IP keeps changing, disable rotating proxies or use a stable egress IP before allowlisting")).unwrap_or_default())]
    PushFailed {
        message: String,
        ip_hint: Option<String>,
    },

    /// 微信 API 返回 40164：当前公网出口 IP 不在公众号 IP 白名单内。
    ///
    /// 单独一个变体：`PushFailed` 的 next_step 是 `wechat-health`，而 40164
    /// 要查的是当前 IP 与白名单本身。`phase` 由调用流程显式标注（不按文本猜），
    /// 只有 `BeforeSideEffects` 才允许交互式一次确认重试。
    #[error(
        "wechat IP whitelist blocked (errcode {errcode}): {message}\n  current IP: {ip}\n  add it to WeChat IP allowlist (设置与开发 → 基本配置 → IP 白名单), and use a stable egress IP (disable rotating proxies)\n  or switch to cookie mode: run `moonpub login`, then set WECHAT_AUTH_METHOD=cookie",
        ip = whitelist_ip_display(.current_ip)
    )]
    WechatIpWhitelist {
        errcode: i64,
        current_ip: Option<String>,
        message: String,
        phase: FailurePhase,
    },

    /// 本地配置值非法（例如 `whitelist_policy` / `expected_egress_ip`）。
    ///
    /// 这不是通道故障，不能报成 `PushFailed`；也不回退默认值，免得用户
    /// 以为写了的配置生效了。
    #[error(
        "invalid config for `{key}`: `{value}`\n  expected: {expected}\n  check moonpub.toml [wechat] or the matching environment variable, then run `moonpub doctor`"
    )]
    InvalidConfig {
        key: &'static str,
        value: String,
        expected: &'static str,
    },

    #[error("draft.json not found: {}\n  run 'moonpub render' first", .0.display())]
    NoDraftJson(PathBuf),

    #[error("html not found: {}\n  run 'moonpub render' first", .0.display())]
    NoHtml(PathBuf),

    #[error(
        "rendered HTML is stale: {}\n  {reason}\n  re-render first: `moonpub render <article.md>` (`moonpub push` also accepts `--render`)",
        .html.display()
    )]
    StaleRender { html: PathBuf, reason: String },

    /// `<slug>.render.json` 读不出来 / 写不进去。
    ///
    /// 它是 `render` 自己写的产物记录（见 `provenance`），正常人手不会碰。
    /// 损坏只有两种来源：手动改坏了，或者写到一半断电。两种情况都只需要重渲一次。
    /// 这里必须报错而不是当成「没有记录」——把坏记录当成缺失会悄悄回落到 mtime
    /// 推断，那正是这套记录要替掉的东西。
    #[error(
        "render record cannot be used: {}\n  {detail}\n  re-render to rewrite it: `moonpub render <article.md>`",
        .path.display()
    )]
    ProvenanceRecord { path: PathBuf, detail: String },

    /// 卡片画布装不下：文字掉到 1080×1440 之外，截出来的是残卡。
    ///
    /// 这条以前挂 `AppError::Io`（把一个目录路径当成出错的文件），`--json` 的调用方
    /// 于是拿到 `io_error` + `next_step: moonpub doctor`——内容超长既不是磁盘问题也不
    /// 是配置问题，`doctor` 查不出任何东西，而真正要做的「把这一节切成两段」一个字
    /// 都没说。现在直接把浏览器实测的像素印出来：判据是布局结果，不是字符数估算。
    #[error(
        "cards do not fit the 1080x1440 canvas:\n  {details}\n  split each section above into two cards (or cut the text down), then re-run `moonpub cards <article.md> --png`"
    )]
    CardOverflow { details: String },

    #[error("browser automation failed: {message}")]
    AutomationFailed { message: String },

    /// 小红书 RedSkill 上传在浏览器阶段失败。
    ///
    /// 不复用 `AutomationFailed`：那一条的 `first_check` / `next_step` / `lesson`
    /// 全是微信公众号通道形状（`moonpub wechat-health`），拿它报 RedSkill 上传
    /// 失败会把用户送去查一个完全无关的东西（2026-12-18 多 skill 实发实测）。
    /// 比 `PlatformAutomationFailed` 更专：这条命令有自己的实发教训与 `--headed` 重扫
    /// 建议，先落这个码，跨平台通用码只接其余通道。
    #[error("xhs-skill-upload failed: {message}")]
    XhsSkillUploadFailed { message: String },

    /// 非微信平台的浏览器自动化失败（小红书 / 抖音 / 快手 / 视频号 / B 站登录 /
    /// YouTube 上传 / 多平台 `publish-all`）。
    ///
    /// 不复用 `AutomationFailed`：那条的 `first_check` 与 `next_step` 都指向
    /// `moonpub wechat-health`（微信通道的健康检查），拿它报小红书/抖音失败
    /// 等于把人送到一台无关的机器前。拆码的理由与 `BuildFailed` / `BiliApi` 同一条：
    /// 诊断路径不同，就不该共用一套建议。`xhs-skill-upload` 的浏览器臂走更专的
    /// `XhsSkillUploadFailed`。
    #[error("platform browser automation failed: {message}")]
    PlatformAutomationFailed { message: String },

    /// 本地构建环节失败：没碰浏览器，也没发任何请求。
    ///
    /// 这几处以前统一挂 `AutomationFailed`，于是「台账里的图找不到」、「--group 写了
    /// 一个不存在的值」也印成 `browser automation failed`——2026-12-14 真机排障时，
    /// 我按字面意思去查 Chrome，而真正要看的只有报错里那个路径。分成两个码不是为了
    /// 粒度，是为了 `next_step` 与退出码别再指错方向。
    ///
    /// `step` 的取值与 `ErrorCode::classify()` 是一对照表（`photo-article` /
    /// `xhs-package` / `xhs-publish`），两边同时改；没登记到的名字退回「看 help」，
    /// 不会编一个下一条命令给用户。
    #[error(
        "{step} failed: {message}\n  this is a local build step — no browser was involved, check the path / input named above"
    )]
    BuildFailed { step: &'static str, message: String },

    /// B 站 Web 接口返回了非零 `code`，或返回了「假成功」。
    ///
    /// 两种都必须在客户端拦住，否则上层会拿到一个空 `data` 然后报告「没搜到」。
    /// `code` 保留原始值：它是 B 站侧唯一的错误分类依据（-101 未登录、-412
    /// 被拦截、-403 无权限……），丢了就只能靠猜。
    #[error(
        "bilibili API failed (code {code}): {message}{hint}",
        hint = bili_hint(*.code, *.voucher)
    )]
    BiliApi {
        code: i64,
        message: String,
        /// 响应 `data.v_voucher` 非空即置 true：这是 wbi 签名被拒的标志，
        /// HTTP 200 且 `code: 0`，不发 `data` 只发一张「凭证」。
        voucher: bool,
    },

    #[error(
        "WeChat cookie session not ready: {message}\n  run 'moonpub login' to scan the QR code, then: {retry}"
    )]
    CookieSessionRequired { message: String, retry: String },

    #[error(
        "release evidence incomplete: {missing_count} required file(s) missing\n  run '{next_command}' to list missing files\n  add redacted screenshots before preparing the release"
    )]
    EvidenceMissing {
        missing_count: usize,
        next_command: &'static str,
    },

    #[error("release gate incomplete: {failed_count} check(s) failed\n  next: {next_command}")]
    ReleaseGateIncomplete {
        failed_count: usize,
        next_command: String,
    },

    #[error(
        "preflight gate failed: {count} check(s) failed{details}\n  next: {next_command}",
        count = .failed_checks.len(),
        details = preflight_failure_details(.failed_checks)
    )]
    PreflightGateFailed {
        failed_checks: Vec<String>,
        next_command: String,
    },

    #[error("AI image generation requires the OpenAI provider; set [ai] provider = \"openai\"")]
    ImageGenerationProviderUnsupported,

    #[error("AI image generation failed: {0}")]
    ImageGenerationFailed(String),

    /// 封面样张总览没渲出来。
    ///
    /// 这条链只有「本机 Chrome 截图 + 拼接」两步，失败原因就两种：没有 Chrome，
    /// 或某个模板的 HTML 让 Chrome 崩了。两种都不该被说成「渲染失败」了事——
    /// 用户下一步要么装 Chrome，要么用 `cover --style X` 单张看，都要能照做。
    #[error(
        "cannot build the cover gallery: {reason}\n  the sheet is rendered by a local Chrome/Chromium screenshot; `moonpub cover <article.md> --style <name>` still works on its own"
    )]
    CoverGalleryFailed { reason: String },

    /// YouTube 的 OAuth 凭据不完整。
    ///
    /// 必须把「缺的是哪几个键」和「下一步做哪一件事」一起交出去：`videos.insert`
    /// 不接受 API key，三个键少一个都到不了平台；而缺 id/secret 时让人去跑
    /// `moonpub youtube auth` 是死循环（那条命令正是需要这两个值才能起授权页）。
    #[error(
        "YouTube OAuth is not configured: missing {}\n  {hint}",
        .missing.join(", ")
    )]
    YoutubeCredentials {
        missing: Vec<&'static str>,
        hint: String,
    },

    /// `moonpub youtube auth` 的授权回路本身没走通（端口没监听、等不到回调、state 不符）。
    ///
    /// 不复用 `AutomationFailed`：那条的 `next_step` 是 `moonpub wechat-health`，照做等于
    /// 让人去查一个完全无关的通道（与 `BiliApi` 不并入 `PushFailed` 同一条理由）。
    #[error("YouTube authorization flow failed: {message}")]
    YoutubeAuth { message: String },

    /// YouTube Data API / OAuth 端点返回了非 2xx，或 2xx 但缺必需字段。
    ///
    /// `status` 保留原始 HTTP 码：它是 Google 侧唯一的分类依据（401 凭据失效、
    /// 403 quotaExceeded、400 参数非法……），丢了就只能靠猜。
    #[error(
        "YouTube API failed (HTTP {status}): {message}{hint}",
        hint = youtube_hint(*status, message.as_str())
    )]
    YoutubeApi { status: u16, message: String },
}

impl AppError {
    /// `--json` 模式下主动拒绝（需要显式确认）的自有外信封；其它错误返回 `None`，
    /// 继续走 `protocol::error_json` 的 `error/v1`。
    pub fn refusal_json(&self) -> Option<&str> {
        match self {
            Self::RefusedNeedsConfirmation { payload_json, .. } => Some(payload_json),
            _ => None,
        }
    }
}

/// `push` 之前的整条链（`init` / `new` / `render` / `preview`）都不碰微信后台，
/// 所以缺凭据常常是新手撞上的第一堵墙，而它过去只有一句「缺了什么」：
/// 既不说去哪拿 AppSecret，也不提还有一条不需要 AppSecret 的 cookie 通道。
/// 报错必须当场给出两条能直接照抄的路，否则人就停在这儿了。
///
/// cookie 那句必须写明覆盖范围：`list-drafts` / `update-draft` 只有 appsecret
/// 实现，把它们一起含糊过去，等于把用户送回同一个错误（历史版本在
/// cookie 模式下跑 `list-drafts` 就是「缺 WECHAT_SECRET」的无限循环）。
fn missing_env_var_hint(name: &str) -> String {
    if !matches!(name, "WECHAT_APPID" | "WECHAT_SECRET") {
        return " — set it in your shell or .env".to_owned();
    }
    // 这里不能出现具体命令名。以前写死了 `moonpub push <article.md>`，于是
    // `delete-draft` 缺凭据时也在教人跑 `push`——照着做只会多出一篇草稿。
    // 改法：cookie 通道的开关写进 `.env`（启动时会被读成环境变量），
    // 然后重跑「刚才那条命令」，任何命令都适用。
    format!(
        "\n  two ways forward:\n    \
         cookie mode (no AppSecret, covers {}): run `moonpub login` once, add `WECHAT_AUTH_METHOD=cookie` to .env, then run this command again\n    \
         app credentials: WeChat backend -> Development -> Basic Configuration, then add to .env:\n      \
         WECHAT_APPID=wx...\n      WECHAT_SECRET=...",
        cookie_commands_text()
    )
}

/// AI 状态码那一截后缀。没拿到状态码（传输层失败）时整段为空，
/// 不能写成「HTTP 0」或「HTTP unknown」——那是凭空造一个不存在的事实。
/// 图像生成通道复用同一个，免得两条 AI 通道各自拼一次括号。
pub(crate) fn ai_status_hint(status: Option<u16>) -> String {
    match status {
        Some(code) => format!(" (HTTP {code})"),
        None => String::new(),
    }
}

/// 截断的出路。数字来自调用处的常量，所以常量一动这句话跟着动；
/// 「shorten the input」之外的两条也必须真的可行：换模型确实是 `[ai] model` 改一行。
fn ai_truncation_advice(cap: u64, output_tokens: Option<u64>) -> String {
    let produced = match output_tokens {
        Some(tokens) => format!("the model stopped after {tokens} output tokens"),
        None => "the reply came back without a token count".to_owned(),
    };
    format!(
        "{produced}, at the {cap}-token output ceiling set by moonpub; shorten the input, work through the article section by section, or pick a model with a longer output limit (`[ai] model` in moonpub.toml)"
    )
}

/// B 站错误码对应的那句人话。
///
/// 只翻译最常见的四个；其余码不猜——猜错的诊断比没有诊断更糟糕。
fn bili_hint(code: i64, voucher: bool) -> String {
    if voucher {
        return "\n  the response carried v_voucher instead of data: the wbi signature was rejected\n  keys rotate daily — retry once; if it persists, the mixin table in src/bili/wbi.rs is stale".to_owned();
    }
    match code {
        -101 => "\n  not logged in: this endpoint needs a cookie — set BILI_COOKIE".to_owned(),
        -412 => "\n  request blocked (rate limit / risk control): slow down, and stop retrying in a loop".to_owned(),
        -403 => "\n  no permission for this endpoint with the current account".to_owned(),
        -400 => "\n  bad request: a required parameter is missing or malformed".to_owned(),
        _ => String::new(),
    }
}

/// YouTube / Google OAuth 的常见错误码对应处置。
///
/// 只看 `status` 不够：401 既可能是「refresh token 被吊销」也可能是「access token 拼错了
/// 请求头」，而 Google 把区分信息放在 body 的 `error` 里，所以 `message` 已经带上了那个
/// 短码。这里只补「人下一步该做什么」，不猜成因。
fn youtube_hint(status: u16, message: &str) -> String {
    if message.contains("invalid_grant") {
        return "\n  the refresh token is expired, revoked, or was issued to a different OAuth client\n  re-run `moonpub youtube auth` to mint a new one; if you rotated the client secret, re-enter YOUTUBE_CLIENT_SECRET too".to_owned();
    }
    if message.contains("accessNotConfigured") {
        return "\n  the YouTube Data API v3 is not enabled for this Google Cloud project\n  enable it in Google Cloud Console > APIs & Services, then retry".to_owned();
    }
    if message.contains("quotaExceeded") {
        return "\n  daily upload quota exhausted: uploads get their own quota bucket (100/day by default)\n  do not retry in a loop — it burns the bucket further; wait for the reset (Pacific midnight) or raise the quota in Console".to_owned();
    }
    match status {
        401 => "\n  the access token was rejected: check the OAuth consent screen publishing status (an unverified app's tokens expire in 7 days)".to_owned(),
        403 => "\n  forbidden: the consenting Google account may not upload to this project, or the scope requested is missing".to_owned(),
        _ => String::new(),
    }
}

fn cookie_commands_text() -> String {
    crate::config::COOKIE_AUTH_COMMANDS.join(" / ")
}

/// 40164 文本里的当前 IP：解析到就显示，解析不到必须明确写未知，不能编一个。
fn whitelist_ip_display(current_ip: &Option<String>) -> String {
    match current_ip.as_deref() {
        Some(ip) => ip.to_owned(),
        None => "unknown (the WeChat error did not include a parseable IP)".to_owned(),
    }
}

/// 把 `invalid ip ` 后的候选串清洗成合法 `IpAddr` canonical 文本。
fn clean_ip_candidate(raw: &str) -> Option<String> {
    let trimmed = raw.trim_end_matches(['.', '。']);
    let unbracketed = match trimmed.strip_prefix('[') {
        Some(rest) => &rest[..rest.find(']')?],
        None => trimmed,
    };
    if let Ok(ip) = unbracketed.parse::<IpAddr>() {
        return Some(ip.to_string());
    }
    let (host, port) = unbracketed.rsplit_once(':')?;
    if !port.is_empty()
        && port.chars().all(|c| c.is_ascii_digit())
        && let Ok(ip) = host.parse::<IpAddr>()
    {
        return Some(ip.to_string());
    }
    None
}

/// Try to pull the current IP from a WeChat error message like "invalid ip 1.2.3.4".
///
/// 只返回合法 IPv4/IPv6 字面量（canonical 形式）；端口、方括号与尾部标点会被
/// 忽略，非法或缺失返回 `None`，绝不把半截字符串当 IP 交出去。
pub fn extract_ip_from_message(msg: &str) -> Option<String> {
    let marker = "invalid ip ";
    let start = msg.find(marker)? + marker.len();
    let rest = msg[start..].trim_start();
    let token: String = rest
        .chars()
        .take_while(|c| {
            !c.is_whitespace()
                && !matches!(
                    c,
                    ',' | ';' | ')' | '}' | '>' | '"' | '\'' | '，' | '。' | '、'
                )
        })
        .collect();
    if token.is_empty() {
        return None;
    }
    clean_ip_candidate(&token)
}

/// Full command list shown by `moonpub help` and by `moonpub` with no args.
///
/// The content lives in [`crate::help`] so the overview, per-command pages and
/// the typo hint all come from one command registry.
pub fn help_text() -> String {
    crate::help::overview()
}

/// `--strict` turns preflight into a process-level gate, so the failure has to
/// carry the same per-check detail as the report that would have gone to stdout.
/// Without this, a CI job only sees "1 check failed" and must re-run the command
/// to learn which check broke.
fn preflight_failure_details(checks: &[String]) -> String {
    checks.iter().fold(String::new(), |mut out, check| {
        out.push_str("\n  - ");
        out.push_str(check);
        out
    })
}

/// Appended to "unknown command" so a typo points at the intended command
/// instead of dumping the whole command list.
fn unknown_command_hint(name: &str) -> String {
    match crate::help::suggest(name) {
        Some(candidate) => format!(
            "\n\nDid you mean `{candidate}`? Run `moonpub help {candidate}` for details."
        ),
        None => "\n\nRun `moonpub help` for the command list, or `moonpub help <command>` for one command."
            .to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io;

    #[test]
    fn extract_ip_from_message_basic() {
        assert_eq!(
            extract_ip_from_message("push failed: invalid ip 1.2.3.4 blocked"),
            Some("1.2.3.4".to_string())
        );
    }

    #[test]
    fn extract_ip_from_message_none_when_absent() {
        assert_eq!(extract_ip_from_message("push failed: unknown error"), None);
        assert_eq!(extract_ip_from_message("invalid ip "), None);
    }

    #[test]
    fn extract_ip_from_message_handles_ipv4_ipv6_ports_and_none() {
        assert_eq!(
            extract_ip_from_message(
                "invalid ip 60.186.109.96 ipv6 ::ffff:60.186.109.96, not in whitelist"
            ),
            Some("60.186.109.96".to_owned())
        );
        assert_eq!(
            extract_ip_from_message("invalid ip 60.186.109.96, not in whitelist"),
            Some("60.186.109.96".to_owned())
        );
        assert_eq!(
            extract_ip_from_message("invalid ip 60.186.109.96."),
            Some("60.186.109.96".to_owned())
        );
        assert_eq!(
            extract_ip_from_message("invalid ip 60.186.109.96:443 rejected"),
            Some("60.186.109.96".to_owned())
        );
        assert_eq!(
            extract_ip_from_message("invalid ip [2001:db8::1]:443 rejected"),
            Some("2001:db8::1".to_owned())
        );
        assert_eq!(
            extract_ip_from_message("invalid ip 2001:db8::1 rejected"),
            Some("2001:db8::1".to_owned())
        );
        assert_eq!(extract_ip_from_message("invalid ip 999.1.1.1"), None);
        assert_eq!(extract_ip_from_message("invalid ip not-an-ip"), None);
        assert_eq!(extract_ip_from_message("errcode=40164"), None);
    }

    #[test]
    fn wechat_ip_whitelist_error_text_never_contains_credentials() {
        let err = AppError::WechatIpWhitelist {
            errcode: 40164,
            current_ip: Some("1.2.3.4".to_owned()),
            message: "get_access_token errcode=40164: invalid ip 1.2.3.4".to_owned(),
            phase: FailurePhase::BeforeSideEffects,
        };
        let msg = err.to_string();
        assert!(msg.contains("40164"), "{msg}");
        assert!(msg.contains("current IP: 1.2.3.4"), "{msg}");
        assert!(msg.contains("stable egress IP"), "{msg}");
        assert!(msg.contains("WECHAT_AUTH_METHOD=cookie"), "{msg}");
        // `get_access_token` itself is an operation name, not a credential; the
        // guard is about secret values or key=value pairs leaking into errors.
        for forbidden in [
            "WECHAT_SECRET",
            "WECHAT_SECRET=",
            "access_token=",
            "session_cookie=SAMPLE",
        ] {
            assert!(!msg.contains(forbidden), "{msg}");
        }
        let unknown = AppError::WechatIpWhitelist {
            errcode: 40164,
            current_ip: None,
            message: "get_access_token errcode=40164".to_owned(),
            phase: FailurePhase::BeforeSideEffects,
        }
        .to_string();
        assert!(unknown.contains("current IP: unknown"), "{unknown}");
    }

    #[test]
    fn invalid_config_error_names_key_value_and_expected() {
        let msg = AppError::InvalidConfig {
            key: "whitelist_policy",
            value: "auto".to_owned(),
            expected: "guide | browser_assist",
        }
        .to_string();
        assert!(msg.contains("whitelist_policy"), "{msg}");
        assert!(msg.contains("auto"), "{msg}");
        assert!(msg.contains("guide | browser_assist"), "{msg}");
        assert!(msg.contains("moonpub doctor"), "{msg}");
    }

    #[test]
    fn missing_command_error_includes_help() {
        let msg = AppError::MissingCommand.to_string();
        assert!(msg.to_lowercase().contains("missing command"));
        assert!(msg.contains("Usage:"));
        // 小白敲 `moonpub`（不带参数）看到的第一行不能只是一句报错，
        // 必须当场给一条能跑的命令。
        let first_line = msg.lines().next().unwrap_or_default();
        assert!(first_line.contains("moonpub init --yes"), "{first_line}");
    }

    #[test]
    fn unknown_command_suggests_the_closest_command() {
        let msg = AppError::UnknownCommand("rendr".to_string()).to_string();
        assert!(msg.contains("unknown command: rendr"));
        assert!(msg.contains("Did you mean `render`?"));
    }

    /// A typo used to dump the whole ~90 line command list into the error.
    #[test]
    fn unknown_command_does_not_dump_the_full_list() {
        let msg = AppError::UnknownCommand("banana".to_string()).to_string();
        assert!(!msg.contains("Publish & platform backends"));
        assert!(msg.contains("moonpub help"));
        assert!(msg.lines().count() <= 4, "error grew to:\n{msg}");
    }

    #[test]
    fn missing_env_var_names_the_var_and_both_ways_forward() {
        let msg = AppError::MissingEnvVar("WECHAT_SECRET").to_string();
        // 第一行仍是事实（缺哪个变量），但紧跟其后必须是可照抄的两条路。
        assert_eq!(
            msg.lines().next().unwrap_or_default(),
            "missing env var: WECHAT_SECRET"
        );
        assert!(msg.contains("`moonpub login`"), "{msg}");
        assert!(msg.contains("WECHAT_AUTH_METHOD=cookie"), "{msg}");
        assert!(msg.contains("WECHAT_APPID=wx..."), "{msg}");
        assert!(msg.contains("WECHAT_SECRET=..."), "{msg}");
    }

    /// 提示不能点名某个具体命令：`delete-draft` 缺凭据时若还在教人跑
    /// `push`，照着做只会多出一篇草稿，草稿并没有被删掉。
    #[test]
    fn missing_env_var_hint_names_no_specific_command() {
        let msg = AppError::MissingEnvVar("WECHAT_SECRET").to_string();
        for command in ["moonpub push", "moonpub ship", "moonpub delete-draft"] {
            assert!(
                !msg.contains(command),
                "the hint must stay command-agnostic, but names `{command}`:\n{msg}"
            );
        }
        assert!(msg.contains("run this command again"), "{msg}");
    }

    /// 提示说 cookie 覆盖哪些命令，而这个范围必须只有一个来源：
    /// 写死在文案里就会与 `COOKIE_AUTH_COMMANDS` 漂移，然后重新把人引到
    /// 一条走不通的路上（`list-drafts` 就是这么暴露出来的）。
    #[test]
    fn missing_env_var_hint_states_the_cookie_coverage() {
        let msg = AppError::MissingEnvVar("WECHAT_SECRET").to_string();
        let covered = crate::config::COOKIE_AUTH_COMMANDS.join(" / ");
        assert!(msg.contains(&format!("covers {covered}")), "{msg}");
    }

    /// 参数不成立时不能报成通道失败：`push_failed` 的 first_check 让人去查
    /// 凭据 / IP 白名单 / 登录态，而这里的问题只是「你给的不是草稿 id」。
    #[test]
    fn invalid_media_id_names_the_bad_id_and_the_real_source() {
        let err = AppError::InvalidMediaId {
            media_id: "R1LkThumb".to_owned(),
            reason: "cookie sessions only delete numeric AppMsgIds",
        };
        let msg = err.to_string();
        assert_eq!(msg.lines().next().unwrap(), "invalid media_id: `R1LkThumb`");
        assert!(!msg.starts_with("push failed"), "{msg}");
        assert!(msg.contains("`moonpub list-drafts`"), "{msg}");
        assert!(msg.contains("media_id:"), "{msg}");
        assert!(
            msg.lines().count() <= 3,
            "a bad argument needs a short message:\n{msg}"
        );
    }

    /// cookie 会话没就绪时，重试的必须是**刚才那条命令**。模板里曾经写死
    /// 「retry push」，于是 `delete-draft` / `ship` 的报错都在教人跑 `push`。
    #[test]
    fn cookie_session_error_retries_the_command_that_failed() {
        let err = AppError::CookieSessionRequired {
            message: "session.json 不存在，cookie 模式无法删除草稿".to_owned(),
            retry: "moonpub delete-draft 2247483648".to_owned(),
        };
        let msg = err.to_string();
        assert!(
            msg.contains("then: moonpub delete-draft 2247483648"),
            "{msg}"
        );
        assert!(!msg.contains("retry push"), "{msg}");
        assert!(!msg.contains("moonpub push"), "{msg}");
    }

    #[test]
    fn cookie_auth_unsupported_names_the_command_and_the_way_out() {
        let err = AppError::CookieAuthUnsupported {
            command: "update-draft",
            alternative: "re-push instead: moonpub push a.md --render".to_owned(),
            next_command: "moonpub push a.md --render".to_owned(),
        };
        let msg = err.to_string();
        assert!(
            msg.starts_with("cookie mode does not cover `update-draft`"),
            "{msg}"
        );
        assert!(
            msg.contains("cookie mode covers: push / ship / delete-draft"),
            "{msg}"
        );
        assert!(msg.contains("moonpub push a.md --render"), "{msg}");
    }

    #[test]
    fn other_missing_env_vars_do_not_get_wechat_instructions() {
        let msg = AppError::MissingEnvVar("SOME_OTHER_TOKEN").to_string();
        assert!(msg.contains("SOME_OTHER_TOKEN"));
        assert!(!msg.contains("WECHAT"), "{msg}");
        assert_eq!(msg.lines().count(), 1, "{msg}");
    }

    #[test]
    fn push_failed_includes_ip_hint_when_present() {
        let err = AppError::PushFailed {
            message: "boom".to_string(),
            ip_hint: Some("1.2.3.4".to_string()),
        };
        let msg = err.to_string();
        assert!(msg.contains("push failed: boom"));
        assert!(msg.contains("current IP: 1.2.3.4"));
    }

    #[test]
    fn push_failed_omits_ip_hint_when_absent() {
        let err = AppError::PushFailed {
            message: "boom".to_string(),
            ip_hint: None,
        };
        let msg = err.to_string();
        assert!(msg.contains("push failed: boom"));
        assert!(!msg.contains("current IP"));
    }

    #[test]
    fn draft_and_article_path_errors_reference_paths() {
        assert!(
            AppError::NoDraftJson(PathBuf::from("/a/b.md"))
                .to_string()
                .contains("/a/b.md")
        );
        let p = AppError::InvalidArticlePath(PathBuf::from("note.txt"));
        let msg = p.to_string();
        assert!(msg.contains("note.txt"));
        assert!(msg.contains(".md file"));
    }

    #[test]
    fn io_error_surfaces_path_and_source() {
        let err = AppError::Io {
            path: PathBuf::from("/x/y.md"),
            source: io::Error::new(io::ErrorKind::NotFound, "no such file"),
        };
        let msg = err.to_string();
        assert!(msg.contains("/x/y.md"));
    }
}
