//! Machine-readable failure payload (`error/v1`).
//!
//! Text-mode failures are unchanged: the human message stays on stderr, the
//! process exits non-zero, and stdout stays empty. When the caller explicitly
//! asked for `--json`, stdout additionally carries this object so an agent can
//! branch on a stable `code` instead of parsing prose from stderr.
//!
//! The process exit code is derived from the same [`ErrorCode`] (see
//! [`ErrorCode::exit_code`]) and is mirrored in `error.exit_code`, so a caller
//! that reads the envelope and a caller that only reads `$?` branch identically.

use serde::Serialize;

use crate::config::{COOKIE_AUTH_COMMANDS, Config, resolve_channel, resolve_whitelist_settings};
use crate::error::AppError;
use crate::wechat_whitelist::{
    Channel, StateLoad, SuggestedAction, WhitelistDiagnosis, WhitelistObservation, WhitelistState,
    WhitelistStateStore, safe_rebuilt_command,
};

/// Stable `error/v1` discriminator.
///
/// `as_str()` output is part of the wire contract: rename it only with a schema
/// version bump. `ALL` is the single source of truth advertised through
/// `help/v1`, so an agent can enumerate every code at runtime instead of
/// guessing from a prose list in the docs. Adding a variant forces all four
/// `match` arms below to be updated.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ErrorCode {
    MissingCommand,
    MissingValue,
    UnknownOption,
    UnknownCommand,
    IoError,
    InvalidArticlePath,
    ConfigExists,
    InvalidNumber,
    InvalidThemeName,
    InvalidCoverStyle,
    InvalidCsv,
    InvalidMediaId,
    MissingEnvVar,
    PhotoVisionProviderUnsupported,
    PhotoVisionInputInvalid,
    PushFailed,
    NoDraftJson,
    NoHtml,
    StaleRender,
    /// 卡片文字超出 1080×1440 画布（浏览器实测）。与 `IoError` 分开：它是内容问题，
    /// 下一步是改文章，不是查磁盘。
    CardOverflow,
    AutomationFailed,
    /// 非微信平台的浏览器自动化失败（小红书 / 抖音 / 快手 / 视频号 / B 站登录 /
    /// YouTube 上传 / 多平台 publish-all）。与 `AutomationFailed` 分开：后者的
    /// `first_check` 与 `next_step` 都指向 `moonpub wechat-health`，跨平台失败
    /// 照做只会查到一个无关的通道。
    PlatformAutomationFailed,
    /// 本地构建环节（打包 / 切卡 / 照片成文）失败。与 `AutomationFailed` 分开：
    /// 这些路径上根本没开浏览器，合在一起会把人支去查 Chrome。
    BuildFailed,
    CookieSessionRequired,
    EvidenceMissing,
    ReleaseGateIncomplete,
    PreflightGateFailed,
    ImageGenerationProviderUnsupported,
    ImageGenerationFailed,
    ImagePrepFailed,
    CoverGalleryFailed,
    CookieAuthUnsupported,
    /// B 站 Web 接口失败。与 `PushFailed` 分开：两个平台没有共用任何凭据或
    /// 诊断路径，合并会把人引去跑 `moonpub wechat-health` 查一个完全无关的通道。
    BiliApi,
    /// YouTube Data API / OAuth 端点失败。同理不并入 `PushFailed` / `BiliApi`。
    YoutubeApi,
    /// `moonpub youtube auth` 的本地授权回路没走通（端口 / 超时 / state）。
    ///
    /// 与 `YoutubeApi` 分开：那一段是 Google 拒了请求（该改凭据或等配额），这一段是
    /// 根本没拿到 code（该看本机端口与浏览器里的授权页）。合并会让调用方去重试一个
    /// 重试不成功的失败。
    YoutubeAuth,
    /// `[ai]` 配置本身不合法（provider 名字不认识）：请求根本没发出去。
    AiConfigInvalid,
    /// AI provider 拒了请求或连不上。理由同 `BiliApi`——`push_failed` 的三个诊断
    /// 字段全在微信通道上，AI 失败借用它就是把人送到空房间。
    AiRequestFailed,
    /// 模型输出被截断。单独一条是因为它的下一步与「通道坏了」完全相反：
    /// 不该重试、不该查额度，而该缩短输入或换一个输出上限更高的模型。
    AiOutputTruncated,
    /// 小红书 RedSkill 上传在浏览器阶段失败。与 `AutomationFailed` 分开：
    /// 后者的三个诊断字段全压在微信通道上，拿它报 RedSkill 会把人支去
    /// `moonpub wechat-health`。
    XhsSkillUploadFailed,
    /// 微信 API 返回 40164：当前出口 IP 不在公众号 IP 白名单内。
    WechatIpWhitelistBlocked,
    /// 本地配置值非法（`whitelist_policy` / `expected_egress_ip`）。
    InvalidConfig,
    /// `moonpub extract` 的输入、素材内容或本机外部工具失败。与 `InternalError`
    /// 分开：后者带 CI 编译环境的课例，会把排障引向无关方向。
    ExtractFailed,
    InternalError,
}

/// A pointer to the recorded post-mortem for a class of failures.
///
/// Kept in code (not parsed from prose at runtime) so `help errors` can advertise
/// a stable, machine-readable link. `heading` is the exact Chinese heading in
/// `docs/ENGINEERING_LESSONS_ZH.md`; a bridge test verifies it still exists so a
/// renamed lesson cannot silently leave a dangling reference.
#[derive(Clone, Copy, serde::Serialize)]
pub struct LessonRef {
    pub doc: &'static str,
    pub heading: &'static str,
}

impl ErrorCode {
    pub const ALL: [Self; 43] = [
        Self::MissingCommand,
        Self::MissingValue,
        Self::UnknownOption,
        Self::UnknownCommand,
        Self::IoError,
        Self::InvalidArticlePath,
        Self::ConfigExists,
        Self::InvalidNumber,
        Self::InvalidThemeName,
        Self::InvalidCoverStyle,
        Self::InvalidCsv,
        Self::InvalidMediaId,
        Self::MissingEnvVar,
        Self::PhotoVisionProviderUnsupported,
        Self::PhotoVisionInputInvalid,
        Self::PushFailed,
        Self::NoDraftJson,
        Self::NoHtml,
        Self::StaleRender,
        Self::CardOverflow,
        Self::AutomationFailed,
        Self::PlatformAutomationFailed,
        Self::BuildFailed,
        Self::CookieSessionRequired,
        Self::EvidenceMissing,
        Self::ReleaseGateIncomplete,
        Self::PreflightGateFailed,
        Self::ImageGenerationProviderUnsupported,
        Self::ImageGenerationFailed,
        Self::ImagePrepFailed,
        Self::CoverGalleryFailed,
        Self::CookieAuthUnsupported,
        Self::BiliApi,
        Self::YoutubeApi,
        Self::YoutubeAuth,
        Self::AiConfigInvalid,
        Self::AiRequestFailed,
        Self::AiOutputTruncated,
        Self::XhsSkillUploadFailed,
        Self::WechatIpWhitelistBlocked,
        Self::InvalidConfig,
        Self::ExtractFailed,
        Self::InternalError,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::MissingCommand => "missing_command",
            Self::MissingValue => "missing_value",
            Self::UnknownOption => "unknown_option",
            Self::UnknownCommand => "unknown_command",
            Self::IoError => "io_error",
            Self::InvalidArticlePath => "invalid_article_path",
            Self::ConfigExists => "config_exists",
            Self::InvalidNumber => "invalid_number",
            Self::InvalidThemeName => "invalid_theme_name",
            Self::InvalidCoverStyle => "invalid_cover_style",
            Self::InvalidCsv => "invalid_csv",
            Self::InvalidMediaId => "invalid_media_id",
            Self::MissingEnvVar => "missing_env_var",
            Self::PhotoVisionProviderUnsupported => "photo_vision_provider_unsupported",
            Self::PhotoVisionInputInvalid => "photo_vision_input_invalid",
            Self::PushFailed => "push_failed",
            Self::NoDraftJson => "no_draft_json",
            Self::NoHtml => "no_html",
            Self::StaleRender => "stale_render",
            Self::CardOverflow => "card_overflow",
            Self::AutomationFailed => "automation_failed",
            Self::PlatformAutomationFailed => "platform_automation_failed",
            Self::BuildFailed => "build_failed",
            Self::CookieSessionRequired => "cookie_session_required",
            Self::EvidenceMissing => "evidence_missing",
            Self::ReleaseGateIncomplete => "release_gate_incomplete",
            Self::PreflightGateFailed => "preflight_gate_failed",
            Self::ImageGenerationProviderUnsupported => "image_generation_provider_unsupported",
            Self::ImageGenerationFailed => "image_generation_failed",
            Self::ImagePrepFailed => "image_prep_failed",
            Self::CoverGalleryFailed => "cover_gallery_failed",
            Self::CookieAuthUnsupported => "cookie_auth_unsupported",
            Self::BiliApi => "bili_api",
            Self::YoutubeApi => "youtube_api",
            Self::YoutubeAuth => "youtube_auth",
            Self::AiConfigInvalid => "ai_config_invalid",
            Self::AiRequestFailed => "ai_request_failed",
            Self::AiOutputTruncated => "ai_output_truncated",
            Self::XhsSkillUploadFailed => "xhs_skill_upload_failed",
            Self::WechatIpWhitelistBlocked => "wechat_ip_whitelist_blocked",
            Self::InvalidConfig => "invalid_config",
            Self::ExtractFailed => "extract_failed",
            Self::InternalError => "internal_error",
        }
    }

    pub fn summary(self) -> &'static str {
        match self {
            Self::MissingCommand => "No command was given.",
            Self::MissingValue => "A required argument is missing.",
            Self::UnknownOption => "An unrecognized flag was passed.",
            Self::UnknownCommand => "The command name is not in the registry.",
            Self::IoError => "A file or network I/O operation failed.",
            Self::InvalidArticlePath => "The article path does not point to a .md file.",
            Self::ConfigExists => "init would overwrite an existing config.",
            Self::InvalidNumber => "A numeric flag could not be parsed.",
            Self::InvalidThemeName => "A theme name is not in the registered theme list.",
            Self::InvalidCoverStyle => {
                "A cover style name is not in the registered cover style list."
            }
            Self::InvalidCsv => "A CSV argument could not be parsed.",
            Self::InvalidMediaId => "The media_id argument cannot address a draft.",
            Self::MissingEnvVar => "A required environment variable is unset.",
            Self::PhotoVisionProviderUnsupported => "Photo vision needs the OpenAI provider.",
            Self::PhotoVisionInputInvalid => "Photo vision input is malformed.",
            Self::PushFailed => "WeChat rejected the draft push.",
            Self::NoDraftJson => "The article bundle has no <slug>.draft.json.",
            Self::NoHtml => "The article bundle has no <slug>.html.",
            Self::StaleRender => "The rendered HTML predates the Markdown or the current renderer.",
            Self::CardOverflow => "Card text spills past the 1080x1440 canvas.",
            Self::AutomationFailed => "Browser automation did not complete.",
            Self::PlatformAutomationFailed => {
                "Browser automation on a non-WeChat platform did not complete."
            }
            Self::BuildFailed => {
                "A local build step failed; no browser was opened and nothing was uploaded."
            }
            Self::CookieSessionRequired => "A fresh WeChat login cookie is required.",
            Self::EvidenceMissing => "Required release evidence files are missing.",
            Self::ReleaseGateIncomplete => "Release checks did not all pass.",
            Self::PreflightGateFailed => "preflight --strict found failing checks.",
            Self::ImageGenerationProviderUnsupported => {
                "AI image generation needs the OpenAI provider."
            }
            Self::ImageGenerationFailed => "AI image generation did not complete.",
            Self::ImagePrepFailed => {
                "An article image could not be converted to a WeChat-accepted jpg/png."
            }
            Self::CoverGalleryFailed => {
                "The cover contact sheet could not be rendered by the local Chrome."
            }
            Self::CookieAuthUnsupported => {
                "The selected auth method has no implementation for this command."
            }
            Self::BiliApi => "A Bilibili web endpoint rejected the request.",
            Self::YoutubeApi => "A YouTube Data API or Google OAuth endpoint rejected the request.",
            Self::YoutubeAuth => "The local YouTube OAuth callback flow did not complete.",
            Self::AiConfigInvalid => "The `[ai]` config names a provider moonpub does not support.",
            Self::AiRequestFailed => {
                "The AI provider rejected the request or could not be reached."
            }
            Self::AiOutputTruncated => {
                "The model's reply was cut off before it finished; nothing was written."
            }
            Self::XhsSkillUploadFailed => "A Xiaohongshu RedSkill browser upload step failed.",
            Self::WechatIpWhitelistBlocked => {
                "WeChat rejected the call: the egress IP is not in the account IP allowlist (errcode 40164)."
            }
            Self::InvalidConfig => "A config file or environment variable holds an invalid value.",
            Self::ExtractFailed => "Content extraction failed before any publishing action.",
            Self::InternalError => "An unclassified internal failure.",
        }
    }

    /// Representative `next_step`. Gate failures compute theirs from runtime
    /// data, so this is documentation, not a guarantee for a specific failure.
    pub fn example_next_step(self) -> &'static str {
        match self {
            Self::MissingCommand | Self::UnknownCommand | Self::InternalError => "moonpub help",
            Self::MissingValue
            | Self::UnknownOption
            | Self::InvalidArticlePath
            | Self::InvalidNumber
            | Self::InvalidThemeName
            | Self::InvalidCsv
            | Self::InvalidMediaId
            | Self::PhotoVisionInputInvalid
            | Self::ImageGenerationFailed
            | Self::ImagePrepFailed
            | Self::CoverGalleryFailed
            | Self::BiliApi
            | Self::PlatformAutomationFailed
            | Self::ExtractFailed
            | Self::AiOutputTruncated => "moonpub help <command>",
            // 授权回路失败时下一步是重跑它本身（换端口 / 完成浏览器里那一步），不是去读 help；
            // API 失败时先跑 status 看清「凭据到不到位」，再决定重试还是重新授权。
            Self::YoutubeApi => "moonpub youtube status",
            Self::YoutubeAuth => "moonpub youtube auth",
            Self::XhsSkillUploadFailed => "moonpub xhs-skill-upload <skill-dir> --execute --headed",
            // 名字清单只有 `layout-recipes` 印得全（22 个正名 + 各自配哪套主题），
            // 让它当下一步比让人翻文档快。
            Self::InvalidCoverStyle => "moonpub layout-recipes",
            Self::IoError
            | Self::ConfigExists
            | Self::MissingEnvVar
            | Self::PhotoVisionProviderUnsupported
            | Self::ImageGenerationProviderUnsupported
            | Self::AiConfigInvalid
            | Self::AiRequestFailed
            | Self::WechatIpWhitelistBlocked
            | Self::InvalidConfig => "moonpub doctor",
            Self::PushFailed | Self::AutomationFailed => "moonpub wechat-health",
            Self::NoDraftJson | Self::NoHtml | Self::PreflightGateFailed => {
                "moonpub render <article.md>"
            }
            // 直接从报错的地方重来：`--render` 会先重渲再推，比让人先 render
            // 再手动重跑一遍少一次往返。这条文案与 `--render` 的实现绑死——
            // 它必须真的在 draft 已存在时也重渲，否则照做等于白做。
            Self::StaleRender => "moonpub push <article.md> --render",
            // 切段后从原地重跑：卡片是 `cards --png` 一次生成一张，没有「只重截第 N 张」。
            Self::CardOverflow => "moonpub cards <article.md> --png",
            // 具体下一步看 `classify()`：它拿得到是哪个 step 红的。这里给最常见的一条。
            Self::BuildFailed => "moonpub cards <article.md> --png",
            Self::CookieSessionRequired => "moonpub login",
            Self::CookieAuthUnsupported => "moonpub doctor",
            Self::EvidenceMissing => "moonpub evidence-status",
            Self::ReleaseGateIncomplete => "moonpub release-check",
        }
    }

    /// First thing to check, following the project's fixed diagnostic order:
    /// evaluation method → environment/config → system itself. This is advisory
    /// only; it never changes `next_step` or the failure's exit code.
    pub fn first_check(self) -> &'static str {
        match self {
            Self::MissingCommand | Self::UnknownCommand => {
                "先确认命令名在 `moonpub help` 注册表里，别先改代码。"
            }
            Self::MissingValue | Self::UnknownOption => {
                "先核对该命令的 `moonpub help <command>` 用法与 flag 顺序。"
            }
            Self::InvalidArticlePath | Self::NoDraftJson | Self::NoHtml | Self::StaleRender => {
                "先确认文章路径与 render 产物存在、且产物比源新，再怀疑渲染逻辑。"
            }
            Self::CardOverflow => {
                "先读报错里的 px：那是浏览器实测的溢出量，不是字符数估算；超 0 就是真裁字，先切段，别去调字号阶梯。"
            }
            Self::InvalidMediaId => {
                "先确认 id 的来源：`moonpub push` 输出里的 `media_id:`、或 `moonpub list-drafts` 列出的才是草稿 AppMsgId；带字母的通常是素材/封面 id，不是草稿。"
            }
            Self::InvalidNumber | Self::InvalidCsv | Self::InvalidThemeName => {
                "先看输入值的边界与字符口径，很多「非法」其实是被静默吞掉的脏值。"
            }
            Self::InvalidCoverStyle => {
                "先确认这个名字在 `moonpub layout-recipes` 的 cover styles 段里：正文主题名（notebook / paper 等）不能当封面风格用，两套清单不通用。"
            }
            Self::IoError | Self::ConfigExists | Self::MissingEnvVar => {
                "先查环境/配置：路径、权限、环境变量来源（env > .env > toml）。"
            }
            Self::CookieAuthUnsupported => {
                "先确认 auth_method / WECHAT_AUTH_METHOD 有没有把命令切到它不支持的通道，改配置比改代码快。"
            }
            Self::BiliApi => {
                "先读报错里的 code：-101 是没登录、-412 是被限流、v_voucher 是 wbi 签名被拒；不要直接重试或改代码。"
            }
            Self::YoutubeApi => {
                "先读报错里的 error 短码：invalid_grant 是 refresh token 失效（重跑 auth，不是重试请求）、accessNotConfigured 是 API 没启用、quotaExceeded 是当日配额用尽（循环重试只会烧得更快）。"
            }
            Self::YoutubeAuth => {
                "先确认 Console 登记的 redirect URI 与命令打印的端口逐字符一致，再看浏览器是否真到达了 127.0.0.1；报「没拿到 code」之前先排除「用户点了拒绝」。"
            }
            Self::AiConfigInvalid => {
                "先核对 moonpub.toml 的 `[ai] provider` 是不是 deepseek / openai 之一：这一次请求根本没发出去，查网络和额度都是白费。"
            }
            Self::AiRequestFailed => {
                "先读报错里平台自己写的那句话：额度用尽、key 无效、被限流三者的处置完全不同；别把它当微信推送失败去跑 `moonpub wechat-health`。"
            }
            Self::AiOutputTruncated => {
                "先确认这次输入有多长：截断是输出撞了上限，不是通道坏了，重试只会再烧一次额度；缩短输入或换输出上限更高的模型（`[ai] model`）。"
            }
            Self::XhsSkillUploadFailed => {
                "先读报错里的平台提示/落地 URL：登录态问题用 `--headed` 重扫；发布类拒绝先去小红书创作中心确认是否已提交，别直接重复提交同一版本。"
            }
            Self::PushFailed | Self::AutomationFailed | Self::CookieSessionRequired => {
                "先跑 `moonpub wechat-health`：区分凭证/IP 白名单/登录态，别直接重试。"
            }
            Self::PlatformAutomationFailed => {
                "先读消息里的平台与阶段（小红书 / 抖音 / 快手 / 视频号 / B 站 / YouTube）：这不是微信通道，跑 `moonpub wechat-health` 查不出任何东西；登录态失效才重新扫码，发布失败先看平台当页/截图与台账，别直接重试 --execute。"
            }
            Self::BuildFailed => {
                "先读消息里的路径与步骤名：这一类失败发生在开浏览器之前，查 Chrome 不会得到任何结果。"
            }
            Self::EvidenceMissing | Self::ReleaseGateIncomplete | Self::PreflightGateFailed => {
                "先读门禁报告里失败的具体项，按 next_step 补证据/产物，不要跳过门禁。"
            }
            Self::PhotoVisionProviderUnsupported | Self::ImageGenerationProviderUnsupported => {
                "先跑 `moonpub doctor` 确认 AI provider 配置，核心发布不依赖 AI。"
            }
            Self::PhotoVisionInputInvalid | Self::ImageGenerationFailed => {
                "先看输入素材是否合规、provider 是否可达，再判断是否要换方案。"
            }
            Self::CoverGalleryFailed => {
                "先确认本机有 Chrome/Chromium：样张总览靠它截图；没有也能用 `moonpub cover --style X` 单张出 HTML 和 PNG，只是要一次次看。"
            }
            Self::ImagePrepFailed => {
                "先打开报错里那张图：SVG 会自动光栅化，仍失败多半是 SVG 本身损坏、引用了缺失的外部资源，或图片色彩空间异常；换成 PNG 重试最快。"
            }
            Self::WechatIpWhitelistBlocked => {
                "先核对 `current_ip` 与期望出口/上次 IP 是否已经漂移，再按建议到公众平台后台（设置与开发 → 基本配置 → IP 白名单）加白；不要盲目重试。"
            }
            Self::InvalidConfig => {
                "按报错指出的 key 与合法取值修正 moonpub.toml 或对应环境变量：whitelist_policy 只认 guide | browser_assist，expected_egress_ip 必须是 IP 字面量。"
            }
            Self::ExtractFailed => {
                "先核对输入是否为公开可访问的视频/音频链接或本地支持的素材（纯文字/图片推文不是 yt-dlp 视频源），再确认本机 yt-dlp / ffmpeg 可用与字幕、whisper 模型配置。"
            }
            Self::InternalError => "先确认评估方法本身没测错东西，再归因到环境，最后才动代码。",
        }
    }

    /// A recorded post-mortem to read before fixing, where one exists.
    /// `None` means no lesson has been recorded for this failure class yet.
    pub fn lesson(self) -> Option<LessonRef> {
        let doc = "docs/ENGINEERING_LESSONS_ZH.md";
        let lesson = |heading| Some(LessonRef { doc, heading });
        match self {
            Self::InvalidThemeName => lesson(
                "`theme: blu-print` 渲染成功却换了主题：`check --json` 还谎报 `publishable: true`",
            ),
            Self::InvalidCoverStyle => {
                lesson("`--style swis` 打错一个字母，封面悄悄换成暖米褐：exit 0、没有任何报错")
            }
            Self::InvalidCsv => {
                lesson("`radar import` 把 `likes=abc` 当成空值：rc=0 报成功，互动数据全丢")
            }
            Self::InvalidNumber => {
                lesson("带值 flag 命令的路径必须固定在第 2 个参数：同一个 bug 修了第三遍")
            }
            Self::PushFailed => lesson("微信 IP 白名单失败可能来自公网出口漂移"),
            Self::WechatIpWhitelistBlocked => lesson("微信 IP 白名单失败可能来自公网出口漂移"),
            Self::AiRequestFailed => lesson(
                "AI 调用失败被报成 `push_failed`：一个 provider 拼错就把人送去 `moonpub wechat-health`",
            ),
            // 指错条目等于没指：这条错误的成因是「产物比源旧」，与行内空格无关。
            Self::StaleRender => lesson("产物存在不等于产物是新的：`push` 一直在推上一版 HTML"),
            Self::CookieSessionRequired => lesson("持久 Chrome profile 被占用不是 token 失效"),
            Self::AutomationFailed => lesson("后台配置的 ✅ 必须读落库状态，不能信点击日志"),
            Self::XhsSkillUploadFailed => lesson(
                "2026-12-18 小红书 RedSkill 批量实发：登录恢复只等不重放、场景标签晚渲染、非常规扩展名被平台过滤",
            ),
            Self::PlatformAutomationFailed => lesson(
                "非微信平台的浏览器失败顶着 `automation_failed`：小红书/抖音失败也让人去跑 `moonpub wechat-health`",
            ),
            Self::BuildFailed => {
                lesson("本地构建失败借了 `browser automation failed`：报错文案把排障支去了 Chrome")
            }
            Self::CardOverflow => {
                lesson("卡片排版模型按 0.62em 折算 CJK 字宽：386 字的一节它选 40px 说「装得下」")
            }
            Self::EvidenceMissing | Self::ReleaseGateIncomplete => {
                lesson("本地有真实凭据，测出来的是「本机能跑」，不是「CI 能跑」")
            }
            Self::PreflightGateFailed => lesson(
                "微信摘要 120 字上限被当成 120 字节：preflight 报 pass，draft.json 只剩 40 字",
            ),
            Self::MissingValue | Self::UnknownOption | Self::UnknownCommand => {
                lesson("带值 flag 命令的路径必须固定在第 2 个参数：同一个 bug 修了第三遍")
            }
            Self::InternalError => lesson(
                "CI 直接继承 `.cargo/config.toml` 的 target-cpu=native，rustc 以 SIGILL 崩溃",
            ),
            _ => None,
        }
    }

    /// 进程退出码。语义借 sysexits（`2` 用法错 / `65` 数据错 / `66` 缺输入 /
    /// `69` 环境不可用 / `77` 权限·登录态 / `78` 配置），让调用方只看 `$?` 就能
    /// 决定下一步该改参数、补产物、重新登录还是等一等，不必先解析 JSON。
    ///
    /// 只在**分类无歧义**时给专属码，剩下的留在 `1`（通用失败）：
    ///
    /// - `io_error` 下面同时压着「文件不存在」（该是 66）和「权限不足」（该是 77）；
    /// - `push_failed` / `bili_api` 下面压着 IP 白名单、限流、签名被拒好几种成因；
    /// - `automation_failed` / `image_generation_failed` / 两个 gate 失败同理。
    ///
    /// 这一层只看得到 `ErrorCode`，看不到成因，给专属码等于骗调用方去重试或改
    /// 配置。已知的不精确：`invalid_article_path` 同时承载「路径参数不是 .md」
    /// （用法错）与 frontmatter 的 date 写错（数据错），因为 `classify()` 有意
    /// 不为后者单开一个码；两者都是「改输入、别重试」，处置方向一致。同理
    /// `build_failed`：`photo-article --group` 写错值也是用法错，但现在搭在 65 上
    /// ——它至少把「开浏览器之前」这件事说对了，那才是本轮真正要修的方向。
    ///
    /// 借鉴 OpenCLI（Apache-2.0）`src/errors.ts` 的 `EXIT_CODES` 表；`75`
    /// （临时失败）与 `130`（被 Ctrl-C 打断）本项目没有能无歧义归类的失败，不启用。
    pub fn exit_code(self) -> u8 {
        match self {
            Self::MissingCommand
            | Self::MissingValue
            | Self::UnknownOption
            | Self::UnknownCommand
            | Self::InvalidNumber
            | Self::InvalidThemeName
            | Self::InvalidCoverStyle
            | Self::InvalidArticlePath => 2,
            Self::InvalidCsv
            | Self::InvalidMediaId
            | Self::PhotoVisionInputInvalid
            | Self::ImagePrepFailed
            | Self::CardOverflow
            | Self::BuildFailed
            | Self::StaleRender => 65,
            Self::NoDraftJson | Self::NoHtml | Self::EvidenceMissing => 66,
            Self::CoverGalleryFailed => 69,
            Self::CookieSessionRequired => 77,
            Self::MissingEnvVar
            | Self::ConfigExists
            | Self::CookieAuthUnsupported
            | Self::PhotoVisionProviderUnsupported
            | Self::ImageGenerationProviderUnsupported
            | Self::AiConfigInvalid
            | Self::WechatIpWhitelistBlocked
            | Self::InvalidConfig => 78,
            Self::AiOutputTruncated => 65,
            Self::IoError
            | Self::PushFailed
            | Self::AutomationFailed
            | Self::XhsSkillUploadFailed
            | Self::PlatformAutomationFailed
            | Self::ReleaseGateIncomplete
            | Self::PreflightGateFailed
            | Self::ImageGenerationFailed
            | Self::BiliApi
            | Self::YoutubeApi
            | Self::YoutubeAuth
            | Self::AiRequestFailed
            | Self::ExtractFailed
            | Self::InternalError => 1,
        }
    }
}

#[derive(Serialize)]
struct ErrorPayload<'a> {
    schema_version: &'static str,
    ok: bool,
    command: Option<&'a str>,
    error: ErrorDetail,
    cause_chain: Vec<String>,
    next_step: String,
}

#[derive(Serialize)]
struct ErrorDetail {
    code: &'static str,
    message: String,
    /// 进程退出码，与 `src/main.rs` 实际 `exit` 的那个数同源（`ErrorCode::exit_code`）。
    ///
    /// 放在失败对象里，是为了让只读 stdout 的调用方不必再 fork 一次去问 `$?`。
    /// 新增字段不升 schema 版本；重命名或删除才升。
    exit_code: u8,
    /// 诊断首查：拿到失败后先核什么，按「评估方法 → 环境/配置 → 系统本身」的顺序。
    ///
    /// 和 `next_step` 的分工：`next_step` 是"下一步该跑哪条命令"，
    /// `first_check` 是"在改代码之前先排除什么"。两者都必填，缺一个调用方就会
    /// 直接跳到改实现（历史上反复发生的正是这种跳步）。
    first_check: &'static str,
    /// 这个错误码对应的历史踩坑记录；没登记过的码省略该字段，而不是给 `null`。
    #[serde(skip_serializing_if = "Option::is_none")]
    lesson: Option<LessonRef>,
    /// 以下可选字段只在 40164 时出现；其他错误全部 `None` 并在 JSON 里省略。
    #[serde(skip_serializing_if = "Option::is_none")]
    errcode: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    current_ip: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    channel: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    configured_auth_method: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    retryable: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    drift_detected: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    suggested_actions: Option<Vec<SuggestedAction>>,
}

/// Serialize a failure for `--json` callers.
///
/// `argv` is the raw argument list without the binary name; it is used only to
/// infer the attempted command, because parsing may have failed before an
/// [`crate::cli::Options`] value existed.
pub fn error_json(argv: &[String], error: &anyhow::Error) -> String {
    let command = infer_command(argv);
    let (code, next_step) = classify(error, command);
    let (detail, next_step) = build_error_detail(code, error, argv, next_step);
    let payload = ErrorPayload {
        schema_version: super::schema::version(super::schema::SchemaId::Error),
        ok: false,
        command,
        error: detail,
        cause_chain: error
            .chain()
            .skip(1)
            .map(|cause| cause.to_string())
            .collect(),
        next_step,
    };
    super::serialize_json(&payload)
}

/// 构造 `error/v1.error` 与顶层 `next_step`。
///
/// 40164 专用字段从同一个 `WhitelistDiagnosis` 派生；其余错误的新字 段保持 `None`，
/// JSON 输出与基线逐字一致。
fn build_error_detail(
    code: ErrorCode,
    error: &anyhow::Error,
    argv: &[String],
    classified_next_step: String,
) -> (ErrorDetail, String) {
    if let Some(AppError::WechatIpWhitelist {
        errcode,
        current_ip,
        ..
    }) = error.downcast_ref::<AppError>()
    {
        let rebuilt = rebuild_command(argv);
        let (diagnosis, configured) =
            diagnose_whitelist(*errcode, current_ip.as_deref(), argv, rebuilt.as_deref());
        let next_step = executable_next_step(code, diagnosis.next_step(rebuilt.as_deref()));
        let detail = ErrorDetail {
            code: code.as_str(),
            message: error.to_string(),
            exit_code: code.exit_code(),
            first_check: code.first_check(),
            lesson: code.lesson(),
            errcode: Some(*errcode),
            current_ip: diagnosis.current_ip.clone(),
            channel: Some(Channel::Appsecret.as_str()),
            configured_auth_method: Some(configured),
            retryable: Some(diagnosis.retryable),
            drift_detected: Some(diagnosis.drift_detected),
            suggested_actions: Some(sanitize_suggested_actions(diagnosis.suggested_actions)),
        };
        return (detail, next_step);
    }
    let next_step = executable_next_step(code, classified_next_step);
    let detail = ErrorDetail {
        code: code.as_str(),
        message: error.to_string(),
        exit_code: code.exit_code(),
        first_check: code.first_check(),
        lesson: code.lesson(),
        errcode: None,
        current_ip: None,
        channel: None,
        configured_auth_method: None,
        retryable: None,
        drift_detected: None,
        suggested_actions: None,
    };
    (detail, next_step)
}

/// 从 argv 安全重建原命令：单个参数用 shell 单引号转义，含控制字符或空参时拒绝重建。
///
/// 调用方拿 `None` 时 `next_step` 回退 `moonpub doctor`。
fn rebuild_command(argv: &[String]) -> Option<String> {
    if argv.is_empty() || infer_command(argv) == Some("wechat-health") {
        return None;
    }
    let mut parts = Vec::with_capacity(argv.len() + 1);
    parts.push("moonpub".to_owned());
    for arg in argv {
        if arg.is_empty() || arg.chars().any(|c| c.is_control()) {
            return None;
        }
        parts.push(shell_quote(arg));
    }
    let rebuilt = parts.join(" ");
    safe_rebuilt_command(Some(&rebuilt)).map(str::to_owned)
}

/// 只需要时加单引号：包涵安全字符的参数原样输出，其余用 `'...'` 包起来。
fn shell_quote(arg: &str) -> String {
    let all_safe = arg
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "_./:@%+=,-".contains(c));
    if all_safe {
        arg.to_owned()
    } else {
        format!("'{}'", arg.replace('\'', "'\\''"))
    }
}

/// 40164 的结构化字段全部从 `WhitelistDiagnosis` 同源派生。
///
/// 读取配置/状态失败时安全降级（不掩盖原始 40164）：配置非法则用默认配置，
/// 状态不可读则当作无历史观测，不编造 IP。
fn diagnose_whitelist(
    errcode: i64,
    current_ip: Option<&str>,
    argv: &[String],
    rebuilt: Option<&str>,
) -> (WhitelistDiagnosis, &'static str) {
    let cfg = load_config_from_argv(argv);
    let configured = resolve_channel(&cfg, None, "push").configured_auth_method;
    let command_name = infer_command(argv).map(str::to_owned);
    let cookie_supported = command_name
        .as_deref()
        .is_some_and(|name| COOKIE_AUTH_COMMANDS.contains(&name));
    let env_policy = std::env::var("WECHAT_WHITELIST_POLICY").ok();
    let env_ip = std::env::var("WECHAT_EXPECTED_EGRESS_IP").ok();
    let settings = resolve_whitelist_settings(&cfg, env_policy.as_deref(), env_ip.as_deref())
        .unwrap_or_default();
    let state = match WhitelistStateStore::new("").load() {
        StateLoad::Loaded(state) => state,
        _ => WhitelistState::default(),
    };
    let observation = WhitelistObservation {
        errcode,
        current_ip: current_ip.map(str::to_owned),
        command: command_name,
        cookie_supported,
    };
    let diagnosis = WhitelistDiagnosis::from_state_and_error(
        &state,
        &observation,
        &settings,
        Channel::Appsecret,
        epoch_secs(),
        rebuilt,
    );
    (diagnosis, configured)
}

/// 只读 config：优先 argv 里的 `--config <path>`，否则 cwd 的 `moonpub.toml`；
/// 读不到或解析失败都回退默认配置，不让诊断掩盖原始 40164。
fn load_config_from_argv(argv: &[String]) -> Config {
    let mut path = None;
    let mut iter = argv.iter();
    while let Some(arg) = iter.next() {
        if arg == "--config" {
            path = iter.next().map(std::path::PathBuf::from);
            break;
        }
        if let Some(rest) = arg.strip_prefix("--config=") {
            path = Some(std::path::PathBuf::from(rest));
            break;
        }
    }
    let path = path.unwrap_or_else(|| std::path::PathBuf::from("moonpub.toml"));
    Config::load(&path).unwrap_or_default()
}

fn epoch_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// 动作里的 `command` 必须过 `executable_next_step` 且不得只指向 `wechat-health`；
/// 不安全的直接省略 `command` 字段。
fn sanitize_suggested_actions(actions: Vec<SuggestedAction>) -> Vec<SuggestedAction> {
    actions
        .into_iter()
        .map(|mut action| {
            action.command = action.command.take().and_then(|candidate| {
                let checked = executable_next_step(ErrorCode::WechatIpWhitelistBlocked, candidate);
                safe_rebuilt_command(Some(&checked)).map(str::to_owned)
            });
            action
        })
        .collect()
}

/// The exit code `src/main.rs` uses for this failure.
///
/// Deliberately routed through [`classify`] so the process and the `error/v1`
/// envelope cannot drift: `error.exit_code` and `$?` are the same number by
/// construction, not by two parallel tables.
pub fn error_exit_code(error: &anyhow::Error) -> u8 {
    classify(error, None).0.exit_code()
}

/// `error/v1.next_step` is a command the caller is expected to run. Some
/// upstream reports keep human checklist prose or shell snippets in their
/// advisory `next_command` (`release-check` does this on purpose). That is fine
/// in a successful report, but leaking it into a failure object breaks the
/// contract: agents would try to execute "review README.md ..." as a command.
/// Fall back to the code's registered example instead; the original hint stays
/// in `error.message`, so no diagnostic information is lost.
fn executable_next_step(code: ErrorCode, candidate: String) -> String {
    if candidate.starts_with("moonpub ") {
        candidate
    } else {
        code.example_next_step().to_owned()
    }
}

/// First non-flag token, skipping the values of global options that take one.
/// This is deliberately best-effort: on a parse failure it still tells the
/// caller which command it tried to run.
pub fn infer_command(argv: &[String]) -> Option<&str> {
    let mut skip_value = false;
    for arg in argv {
        if skip_value {
            skip_value = false;
            continue;
        }
        match arg.as_str() {
            "--articles" | "--config" => skip_value = true,
            value if value.starts_with('-') => {}
            value => return Some(value),
        }
    }
    None
}

/// Map an error to a stable machine-readable code and an actionable command.
/// Codes are part of the `error/v1` contract: rename them only with a version
/// bump, never as a side effect of refactoring an error message.
fn classify(error: &anyhow::Error, command: Option<&str>) -> (ErrorCode, String) {
    let help_step = || match command {
        Some(name) if crate::help::for_command(name).is_some() => format!("moonpub help {name}"),
        _ => "moonpub help".to_owned(),
    };
    let Some(app_error) = error.downcast_ref::<AppError>() else {
        if error.downcast_ref::<std::io::Error>().is_some() {
            return (ErrorCode::IoError, "moonpub doctor".to_owned());
        }
        return (ErrorCode::InternalError, "moonpub help".to_owned());
    };
    let (code, next_step) = match app_error {
        AppError::MissingCommand => (ErrorCode::MissingCommand, "moonpub help".to_owned()),
        AppError::MissingValue(_) | AppError::MissingValueString(_) => {
            (ErrorCode::MissingValue, help_step())
        }
        // 越权拒绝与缺参同码同退出码（2）：`--json` 下的拒绝外信封由 main 直接输出，
        // 不走 error_json；这里只保证 `error_exit_code` 仍归到 2。
        AppError::RefusedNeedsConfirmation { .. } => (ErrorCode::MissingValue, help_step()),
        AppError::UnknownOption(_) => (ErrorCode::UnknownOption, help_step()),
        AppError::UnknownCommand(_) => (ErrorCode::UnknownCommand, "moonpub help".to_owned()),
        AppError::Io { .. } => (ErrorCode::IoError, "moonpub doctor".to_owned()),
        AppError::InvalidArticlePath(_) => (ErrorCode::InvalidArticlePath, help_step()),
        // frontmatter 的 date 写错也是「文章输入本身不合法」，沿用同一个对外码：
        // 它是机器读取的协议，为一个内部字段再开一个码要逼所有消费者升级。
        AppError::InvalidDate { .. } => (ErrorCode::InvalidArticlePath, help_step()),
        AppError::ConfigExists(_) => (ErrorCode::ConfigExists, "moonpub doctor".to_owned()),
        AppError::InvalidNumber { .. } => (ErrorCode::InvalidNumber, help_step()),
        AppError::InvalidThemeName(_) => (ErrorCode::InvalidThemeName, help_step()),
        // 下一步是印全 22 个名字的那条命令，不是 `help cover`——名字清单在
        // `layout-recipes` 的输出里，help 里没有。
        AppError::UnknownCoverStyle { .. } => (
            ErrorCode::InvalidCoverStyle,
            "moonpub layout-recipes".to_owned(),
        ),
        // 卡片 `--style` 的值写错是用法问题，沿用 `unknown_option`（不新增第 44 码），
        // 下一步是 cards 自己的帮助而不是 `layout-recipes`。
        AppError::UnknownCardStyle { .. } => (ErrorCode::UnknownOption, help_step()),
        AppError::InvalidCsv(_) => (ErrorCode::InvalidCsv, help_step()),
        AppError::InvalidMediaId { .. } => (ErrorCode::InvalidMediaId, help_step()),
        AppError::MissingEnvVar(_) => (ErrorCode::MissingEnvVar, "moonpub doctor".to_owned()),
        // 缺 YouTube 凭据本质仍是「必需的环境变量没设」，不另开对外码：调用方已经能
        // 从 `missing_env_var` 分支出「去配环境」；具体缺哪几个键与补齐顺序在 message 里。
        AppError::YoutubeCredentials { .. } => (
            ErrorCode::MissingEnvVar,
            "moonpub youtube status".to_owned(),
        ),
        AppError::PhotoVisionProviderUnsupported => (
            ErrorCode::PhotoVisionProviderUnsupported,
            "moonpub doctor".to_owned(),
        ),
        AppError::PhotoVisionInput(_) => (ErrorCode::PhotoVisionInputInvalid, help_step()),
        // `vkh` 的失败面（没装 / 参数错 / 自己崩）靠人读 message 才能分辨，
        // 塞不进稳定的 error/v1 码表。新增一个码要改 ALL 与文档契约，收益不值：
        // 调用方拿到 internal_error 就知道「不是 moonpub 的用法问题」，
        // 具体下一步在 message 里。
        AppError::VideoSource { .. } => (ErrorCode::InternalError, help_step()),
        AppError::ExtractFailed { .. } => (ErrorCode::ExtractFailed, help_step()),
        // AI 通道自己一组码：`push_failed` 的 first_check / next_step / lesson 全是
        // 微信通道形状，拿它报 AI 失败等于让用户去查一个没问题的东西
        // （见 docs/ENGINEERING_LESSONS_ZH.md 同名条目）。
        AppError::AiConfigInvalid { .. }
        | AppError::AiRequestFailed { .. }
        | AppError::AiOutputTruncated { .. } => {
            classify_ai_error(app_error).expect("all three AI channel variants are classified")
        }
        AppError::PushFailed { .. } => (ErrorCode::PushFailed, "moonpub wechat-health".to_owned()),
        AppError::WechatIpWhitelist { .. } => (
            ErrorCode::WechatIpWhitelistBlocked,
            "moonpub doctor".to_owned(),
        ),
        // 未知配置键与非法配置值同一族：都是本地配置问题，next_step 都是 doctor，
        // 不为内部细分新增对外码（与 `InvalidDate` → `invalid_article_path` 同理）。
        AppError::InvalidConfig { .. } | AppError::UnknownConfigKey { .. } => {
            (ErrorCode::InvalidConfig, "moonpub doctor".to_owned())
        }
        AppError::NoDraftJson(_)
        | AppError::NoHtml(_)
        | AppError::StaleRender { .. }
        | AppError::CardOverflow { .. }
        | AppError::ProvenanceRecord { .. } => {
            classify_artifact_error(app_error).expect("artifact variants are classified")
        }
        AppError::AutomationFailed { .. } | AppError::XhsSkillUploadFailed { .. } => {
            classify_automation_error(app_error).expect("both automation variants are classified")
        }
        AppError::PlatformAutomationFailed { .. } => platform_automation_class(command),
        AppError::BuildFailed { step, .. } => (
            ErrorCode::BuildFailed,
            build_failed_next_step(step).to_owned(),
        ),
        AppError::CookieSessionRequired { .. } => {
            (ErrorCode::CookieSessionRequired, "moonpub login".to_owned())
        }
        AppError::EvidenceMissing { next_command, .. } => {
            (ErrorCode::EvidenceMissing, (*next_command).to_owned())
        }
        AppError::ReleaseGateIncomplete { next_command, .. } => {
            (ErrorCode::ReleaseGateIncomplete, next_command.clone())
        }
        AppError::PreflightGateFailed { next_command, .. } => {
            (ErrorCode::PreflightGateFailed, next_command.clone())
        }
        AppError::ImageGenerationProviderUnsupported => (
            ErrorCode::ImageGenerationProviderUnsupported,
            "moonpub doctor".to_owned(),
        ),
        AppError::ImageGenerationFailed(_) => (ErrorCode::ImageGenerationFailed, help_step()),
        AppError::ImagePrep { .. } => (ErrorCode::ImagePrepFailed, help_step()),
        AppError::CoverGalleryFailed { .. } => (ErrorCode::CoverGalleryFailed, help_step()),
        AppError::CookieAuthUnsupported { next_command, .. } => {
            (ErrorCode::CookieAuthUnsupported, next_command.clone())
        }
        // B 站没有专属诊断命令，下一步给 help；具体 code 含义在 message 里。
        AppError::BiliApi { .. } => (ErrorCode::BiliApi, help_step()),
        // YouTube 的两个新码与 BiliApi 同一条理由：不并入 `push_failed`，否则 next_step
        // 会把人送去 `moonpub wechat-health` 查一个完全无关的通道。
        AppError::YoutubeApi { .. } => (ErrorCode::YoutubeApi, "moonpub youtube status".to_owned()),
        AppError::YoutubeAuth { .. } => (ErrorCode::YoutubeAuth, "moonpub youtube auth".to_owned()),
    };
    (code, next_step)
}

/// `.draft.json` / `.html` / `.render.json` 与卡片产物相关失败：处理方式都是
/// 「重渲 / 重出卡片」，`next_step` 与当前命令无关。单拆成函数也是为了让
/// `classify()` 留在 `clean.toml` 的函数行数上限内。
fn classify_artifact_error(app_error: &AppError) -> Option<(ErrorCode, String)> {
    let pair = match app_error {
        AppError::NoDraftJson(_) => (
            ErrorCode::NoDraftJson,
            "moonpub render <article.md>".to_owned(),
        ),
        AppError::NoHtml(_) => (ErrorCode::NoHtml, "moonpub render <article.md>".to_owned()),
        AppError::StaleRender { .. } => (
            ErrorCode::StaleRender,
            "moonpub render <article.md>".to_owned(),
        ),
        // 内容超长不是磁盘故障：挂 `io_error` 会把人送去 `moonpub doctor`，而那里什么
        // 也查不出。这里确实要新增对外码：它换掉的是 `next_step` 与 `exit_code`
        // （1 → 65），不只是「分得更细」。
        AppError::CardOverflow { .. } => (
            ErrorCode::CardOverflow,
            "moonpub cards <article.md> --png".to_owned(),
        ),
        // `.render.json` 坏了 = 产物状态不可验证，处理方式与 stale 完全一样：重渲。
        // 不新增 `ErrorCode`：那是给调用方机器读的对外协议，为一个内部产物记录
        // 加一个码会逼所有消费者跟着升级，收益只有「分得更细」。
        AppError::ProvenanceRecord { .. } => (
            ErrorCode::StaleRender,
            "moonpub render <article.md>".to_owned(),
        ),
        _ => return None,
    };
    Some(pair)
}

/// AI 通道自己一组码：`push_failed` 的 first_check / next_step / lesson 全是
/// 微信通道形状，拿它报 AI 失败等于让用户去查一个没问题的东西
/// （见 docs/ENGINEERING_LESSONS_ZH.md 同名条目）。单拆成函数也是为了让
/// `classify()` 留在 `clean.toml` 的函数行数上限内。
fn classify_ai_error(error: &AppError) -> Option<(ErrorCode, String)> {
    match error {
        AppError::AiConfigInvalid { .. } => {
            Some((ErrorCode::AiConfigInvalid, "moonpub doctor".to_owned()))
        }
        AppError::AiRequestFailed { .. } => {
            Some((ErrorCode::AiRequestFailed, "moonpub doctor".to_owned()))
        }
        AppError::AiOutputTruncated { .. } => Some((
            ErrorCode::AiOutputTruncated,
            "moonpub help <command>".to_owned(),
        )),
        _ => None,
    }
}

/// 浏览器自动化失败按平台区分下一步：微信与 RedSkill 的排障入口完全不同，
/// 不能把 RedSkill 上传失败送去看 `moonpub wechat-health`。
fn classify_automation_error(error: &AppError) -> Option<(ErrorCode, String)> {
    match error {
        AppError::AutomationFailed { .. } => Some((
            ErrorCode::AutomationFailed,
            "moonpub wechat-health".to_owned(),
        )),
        AppError::XhsSkillUploadFailed { .. } => Some((
            ErrorCode::XhsSkillUploadFailed,
            "moonpub xhs-skill-upload <skill-dir> --execute --headed".to_owned(),
        )),
        _ => None,
    }
}

/// 非微信浏览器失败：码固定，下一步按命令给——这些通道没有共同的诊断入口，
/// 编一个「下一步」不如把用户送回他刚才那条命令的 help / 预检。
/// `xhs-skill-upload` 的浏览器臂有更专的 `XhsSkillUploadFailed`，不走这里。
fn platform_automation_class(command: Option<&str>) -> (ErrorCode, String) {
    let next = match command {
        Some("xhs-publish") => "moonpub xhs-publish <package> --all".to_owned(),
        Some("xhs-skill-upload") => "moonpub xhs-skill-upload <skill-dir>".to_owned(),
        Some("publish-all") => "moonpub publish-status".to_owned(),
        Some("bili") => "moonpub bili login".to_owned(),
        Some("youtube") => "moonpub youtube status".to_owned(),
        Some(name) if crate::help::for_command(name).is_some() => {
            format!("moonpub help {name}")
        }
        _ => "moonpub help".to_owned(),
    };
    (ErrorCode::PlatformAutomationFailed, next)
}

/// 本地构建失败按失败的 step 给出下一步：`classify()` 看得到 step，
/// `example_next_step()` 看不到，所以单独收在这里。
fn build_failed_next_step(step: &str) -> &'static str {
    match step {
        "photo-article" => "moonpub photo-article <photo-dir> --dry-run",
        "xhs-package" | "cards" => "moonpub cards <article.md> --png",
        // 不带 --execute 的 xhs-publish 是纯本地预检，重跑它零副作用，
        // 能把「合规门禁 / 台账」两条拒绝理由再打印一遍。
        "xhs-publish" => "moonpub xhs-publish <package> --all",
        // 不带 --execute 的 xhs-longform 同样是纯本地预演，重跑零副作用。
        "xhs-longform" => "moonpub xhs-longform <article.md>",
        // 不带 --execute（也不带 --probe）的 twitter-publish 是纯本地预演，重跑零副作用。
        "twitter-publish" => "moonpub twitter-publish --text <text>",
        // 不带 --execute 的 youtube upload 同样是纯本地预演，重跑零副作用。
        "youtube" => "moonpub youtube upload <video.mp4> --title <title>",
        // 不带 --execute 的 xhs-skill-upload 同样是纯本地预演，重跑零副作用。
        "xhs-skill-upload" => "moonpub xhs-skill-upload <skill-dir>",
        "douyin-package" => "moonpub help douyin-package",
        "channels-package" => "moonpub help channels-package",
        "channels-image-post" => "moonpub help channels-image-post",
        "kuaishou-package" => "moonpub help kuaishou-package",
        "publish-ledger" => "moonpub publish-status",
        "push" => "moonpub help push",
        "ship" => "moonpub help ship",
        "wechat-image" => "moonpub help wechat-image",
        "publish-tupian" => "moonpub help publish-tupian",
        _ => "moonpub help <command>",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use std::io;
    use std::path::PathBuf;

    fn payload(args: &[&str], error: AppError) -> serde_json::Value {
        let argv: Vec<String> = args.iter().map(|arg| arg.to_string()).collect();
        let error: anyhow::Error = error.into();
        serde_json::from_str(&error_json(&argv, &error)).expect("payload must be valid JSON")
    }

    #[test]
    fn invalid_theme_name_has_the_stable_error_v1_envelope() {
        let value = payload(
            &["--json", "render", "a.md"],
            AppError::InvalidThemeName("blu-print".into()),
        );
        assert_eq!(value["schema_version"], "error/v1");
        assert_eq!(value["ok"], false);
        assert_eq!(value["command"], "render");
        assert_eq!(value["error"]["code"], "invalid_theme_name");
        assert!(
            value["error"]["message"]
                .as_str()
                .unwrap()
                .contains("blu-print")
        );
        assert!(
            value["next_step"].as_str().unwrap().starts_with("moonpub "),
            "next_step must be an executable command"
        );
    }

    #[test]
    fn unknown_command_has_the_stable_error_v1_envelope() {
        let value = payload(
            &["--json", "badcmd"],
            AppError::UnknownCommand("badcmd".into()),
        );
        assert_eq!(value["schema_version"], "error/v1");
        assert_eq!(value["ok"], false);
        assert_eq!(value["command"], "badcmd");
        assert_eq!(value["error"]["code"], "unknown_command");
        assert!(
            value["error"]["message"]
                .as_str()
                .unwrap()
                .contains("badcmd")
        );
        assert_eq!(value["next_step"], "moonpub help");
        assert_eq!(value["cause_chain"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn command_inference_skips_global_option_values() {
        let argv = vec![
            "--articles".to_owned(),
            "/tmp/vault".to_owned(),
            "--config".to_owned(),
            "/tmp/moonpub.toml".to_owned(),
            "--json".to_owned(),
            "cover".to_owned(),
            "a.md".to_owned(),
        ];
        let error: anyhow::Error = AppError::MissingValue("cover <article.md>").into();
        let value: serde_json::Value = serde_json::from_str(&error_json(&argv, &error)).unwrap();
        assert_eq!(value["command"], "cover");
        assert_eq!(value["next_step"], "moonpub help cover");
    }

    #[test]
    fn unknown_command_does_not_point_the_caller_at_itself() {
        let value = payload(
            &["--json", "rendr"],
            AppError::UnknownCommand("rendr".into()),
        );
        assert_eq!(value["next_step"], "moonpub help");
    }

    #[test]
    fn gate_failures_reuse_the_reports_next_command() {
        let value = payload(
            &["--json", "preflight", "a.md", "--strict"],
            AppError::PreflightGateFailed {
                failed_checks: vec!["markdown: missing".to_owned()],
                next_command: "moonpub render a.md".to_owned(),
            },
        );
        assert_eq!(value["error"]["code"], "preflight_gate_failed");
        assert_eq!(value["next_step"], "moonpub render a.md");
        assert!(
            value["error"]["message"]
                .as_str()
                .unwrap()
                .contains("markdown: missing")
        );
    }

    #[test]
    fn io_errors_expose_the_underlying_cause() {
        let value = payload(
            &["--json", "render", "a.md"],
            AppError::Io {
                path: PathBuf::from("a.md"),
                source: io::Error::new(io::ErrorKind::NotFound, "no such file"),
            },
        );
        assert_eq!(value["error"]["code"], "io_error");
        let causes = value["cause_chain"].as_array().unwrap();
        assert_eq!(causes.len(), 1);
        assert!(causes[0].as_str().unwrap().contains("no such file"));
    }

    #[test]
    fn messages_with_quotes_and_newlines_stay_valid_json() {
        let value = payload(
            &["--json", "push", "a.md"],
            AppError::AutomationFailed {
                message: "line \"one\"\nline two".to_owned(),
            },
        );
        assert_eq!(
            value["error"]["message"],
            "browser automation failed: line \"one\"\nline two"
        );
        assert_eq!(value["next_step"], "moonpub wechat-health");
    }

    #[test]
    fn non_app_errors_are_classified_without_panicking() {
        let argv = vec!["--json".to_owned(), "doctor".to_owned()];
        let error = anyhow::anyhow!("unexpected failure");
        let value: serde_json::Value = serde_json::from_str(&error_json(&argv, &error)).unwrap();
        assert_eq!(value["error"]["code"], "internal_error");
        assert_eq!(value["ok"], false);
        assert_eq!(value["next_step"], "moonpub help");
    }

    #[test]
    fn registered_codes_are_unique_well_formed_and_documented() {
        let mut seen = BTreeSet::new();
        for code in ErrorCode::ALL {
            let name = code.as_str();
            assert!(seen.insert(name), "duplicate error code: {name}");
            assert!(
                name.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'),
                "error code must be snake_case: {name}"
            );
            assert!(!code.summary().is_empty(), "{name} needs a summary");
            assert!(
                code.example_next_step().starts_with("moonpub "),
                "{name} needs an executable example_next_step"
            );
            assert!(
                !code.first_check().is_empty(),
                "{name} needs a first_check hint"
            );
        }
    }

    /// `lesson()` points at a real heading in the lessons library. The doc is
    /// embedded at compile time (`include_str!`) so the test never depends on
    /// the process cwd; renaming a heading without updating the code — or
    /// inventing a heading that was never written — turns this red.
    #[test]
    fn every_lesson_reference_points_at_a_real_heading() {
        const LESSONS_ZH: &str = include_str!("../../docs/ENGINEERING_LESSONS_ZH.md");
        let with_lesson: Vec<_> = ErrorCode::ALL
            .iter()
            .filter(|code| code.lesson().is_some())
            .collect();
        assert!(
            with_lesson.len() >= 8,
            "error/v1 should advertise several recorded lessons, got {}",
            with_lesson.len()
        );
        for code in with_lesson {
            let lesson = code.lesson().expect("filtered to codes with lessons");
            assert_eq!(
                lesson.doc,
                "docs/ENGINEERING_LESSONS_ZH.md",
                "{} points at an unexpected lesson doc",
                code.as_str()
            );
            let heading = format!("### {}", lesson.heading);
            assert!(
                LESSONS_ZH.lines().any(|line| line == heading),
                "{} advertises a lesson heading that no longer exists: {heading}",
                code.as_str()
            );
        }
    }

    /// One instance of every failure path that can reach `error_json`, plus the
    /// non-`AppError` fallbacks. The exhaustive `match` in `classify()` is the
    /// compile-time guard for new variants; keeping this list in sync gives the
    /// runtime contract tests something real to walk.
    fn all_failures() -> Vec<anyhow::Error> {
        let path = || PathBuf::from("a.md");
        vec![
            AppError::MissingCommand.into(),
            AppError::MissingValue("cover <article.md>").into(),
            AppError::MissingValueString("cover".into()).into(),
            AppError::RefusedNeedsConfirmation {
                message: "retention apply requires --yes",
                payload_json: r#"{"schema":"retention-result/v1","action":"refused_needs_confirmation"}"#
                    .into(),
            }
            .into(),
            AppError::UnknownOption("--nope".into()).into(),
            AppError::UnknownCommand("badcmd".into()).into(),
            AppError::Io {
                path: path(),
                source: io::Error::other("disk"),
            }
            .into(),
            AppError::InvalidArticlePath(path()).into(),
            AppError::ConfigExists(path()).into(),
            AppError::InvalidNumber {
                flag: "--top",
                value: "many".into(),
            }
            .into(),
            AppError::InvalidThemeName("blu-print".into()).into(),
            AppError::UnknownCoverStyle {
                name: "swis".into(),
                hint: "\n  did you mean `swiss`?".into(),
                count: 22,
            }
            .into(),
            AppError::UnknownCardStyle {
                name: "neon".into(),
            }
            .into(),
            AppError::InvalidCsv("a,,b".into()).into(),
            AppError::InvalidMediaId {
                media_id: "R1LkThumb".into(),
                reason: "cookie sessions only delete numeric AppMsgIds",
            }
            .into(),
            AppError::MissingEnvVar("WECHAT_APPID").into(),
            AppError::PhotoVisionProviderUnsupported.into(),
            AppError::PhotoVisionInput("bad".into()).into(),
            AppError::AiConfigInvalid {
                message: "Unknown AI provider: deepseekk".into(),
            }
            .into(),
            AppError::AiRequestFailed {
                status: Some(402),
                reason: "Insufficient Balance".into(),
            }
            .into(),
            AppError::AiOutputTruncated {
                finish: "length".into(),
                cap: 4096,
                output_tokens: Some(4096),
            }
            .into(),
            AppError::PushFailed {
                message: "401".into(),
                ip_hint: None,
            }
            .into(),
            AppError::NoDraftJson(path()).into(),
            AppError::NoHtml(path()).into(),
            AppError::StaleRender {
                html: path(),
                reason: "the Markdown is newer than the rendered HTML".into(),
            }
            .into(),
            AppError::CardOverflow {
                details: "card 05 spills 313px past the canvas (text is cut off)".into(),
            }
            .into(),
            AppError::BuildFailed {
                step: "xhs-package",
                message: "manifest 指向的卡片图不存在：a.cards/03.png".into(),
            }
            .into(),
            AppError::AutomationFailed {
                message: "timeout".into(),
            }
            .into(),
            AppError::XhsSkillUploadFailed {
                message: "平台返回发布失败提示：已过滤不支持的文件格式".into(),
            }
            .into(),
            AppError::PlatformAutomationFailed {
                message: "小红书发布页没等到 input[type=file]".into(),
            }
            .into(),
            AppError::CookieSessionRequired {
                message: "expired".into(),
                retry: "moonpub delete-draft 2247483648".into(),
            }
            .into(),
            AppError::EvidenceMissing {
                missing_count: 1,
                next_command: "moonpub evidence-status",
            }
            .into(),
            AppError::ReleaseGateIncomplete {
                failed_count: 1,
                // Real `release-check` reports put human checklist prose here.
                next_command: "open docs/RELEASE_GATE_v0.4.13_ZH.md".into(),
            }
            .into(),
            AppError::PreflightGateFailed {
                failed_checks: vec!["markdown: missing".into()],
                next_command: "moonpub render a.md".into(),
            }
            .into(),
            AppError::ImageGenerationProviderUnsupported.into(),
            AppError::ImageGenerationFailed("timeout".into()).into(),
            AppError::ImagePrep {
                path: std::path::PathBuf::from("chart.svg"),
                reason: "invalid SVG: unknown token at 1:1".into(),
                hint: "WeChat accepts jpg/png only (max 1 MB per image)",
            }
            .into(),
            AppError::CoverGalleryFailed {
                reason: "21 个样张全部渲染失败（第一条：editorial: screenshot skipped: Chrome/Chromium not found）".into(),
            }
            .into(),
            AppError::CookieAuthUnsupported {
                command: "list-drafts",
                alternative: "set the credentials".into(),
                next_command: "moonpub status".into(),
            }
            .into(),
            AppError::WechatIpWhitelist {
                errcode: 40164,
                current_ip: Some("60.186.109.96".into()),
                message: "get_access_token errcode=40164: invalid ip 60.186.109.96".into(),
                phase: crate::wechat_whitelist::FailurePhase::BeforeSideEffects,
            }
            .into(),
            AppError::InvalidConfig {
                key: "whitelist_policy",
                value: "manual".into(),
                expected: "guide | browser_assist",
            }
            .into(),
            // wbi 签名被拒时 B 站回 HTTP 200 + code 0 + 一张 v_voucher，
            // 客户端必须把它当失败；这里两种形态都要能被分类到 bili_api。
            AppError::BiliApi {
                code: -412,
                message: "request was intercepted".into(),
                voucher: false,
            }
            .into(),
            AppError::BiliApi {
                code: 0,
                message: "wbi signature rejected".into(),
                voucher: true,
            }
            .into(),
            // YouTube 两个码必须各自被构造一次：一个是「Google 拒了请求」（改凭据 /
            // 等配额），一个是「本地授权回路没走通」（重跑 auth），处置不同所以码不同；
            // 只登记不构造，注册表里就是一段谁也给不出的死码。
            AppError::YoutubeApi {
                status: 403,
                message: "quotaExceeded: daily upload quota exhausted".into(),
            }
            .into(),
            AppError::YoutubeAuth {
                message: "no callback arrived on localhost:8765 within 120s".into(),
            }
            .into(),
            AppError::ExtractFailed {
                message: "yt-dlp 读取链接元数据失败：No video could be found in this tweet"
                    .into(),
                hint: "该链接没有可提取的公开视频".into(),
            }
            .into(),
            io::Error::other("raw io").into(),
            anyhow::anyhow!("unexpected failure"),
        ]
    }

    /// The registry is only useful if it cannot drift from `classify()`. Adding
    /// an `AppError` variant already breaks the exhaustive match above; this
    /// test also catches a new code that was added to `classify` but not to
    /// `ALL`, and a registry entry that no failure can ever produce.
    #[test]
    fn every_classified_code_is_in_the_registry_and_vice_versa() {
        let errors = all_failures();
        let produced: BTreeSet<&str> = errors
            .iter()
            .map(|error| classify(error, None).0.as_str())
            .collect();
        let registered: BTreeSet<&str> = ErrorCode::ALL.iter().map(|code| code.as_str()).collect();
        let unregistered: Vec<_> = produced.difference(&registered).collect();
        let unreachable: Vec<_> = registered.difference(&produced).collect();
        assert!(
            unregistered.is_empty(),
            "classify() emits codes missing from ErrorCode::ALL: {unregistered:?}"
        );
        assert!(
            unreachable.is_empty(),
            "ErrorCode::ALL lists codes no failure can produce: {unreachable:?}"
        );
    }

    /// The failure contract promises an executable command, not prose. Walk
    /// every failure path through the real payload builder so a future report
    /// cannot smuggle a human checklist line into `next_step` again.
    #[test]
    fn every_failure_next_step_is_an_executable_moonpub_command() {
        let argv = vec!["--json".to_owned(), "doctor".to_owned()];
        for error in all_failures() {
            let value: serde_json::Value =
                serde_json::from_str(&error_json(&argv, &error)).unwrap();
            let step = value["next_step"].as_str().expect("next_step is a string");
            assert!(
                step.starts_with("moonpub "),
                "{} produced a non-executable next_step: {step:?}",
                value["error"]["code"]
            );
        }
    }

    /// 退出码必须落在文档化的白名单里，且不能是 0——`0` 在 Unix 语义里是成功。
    #[test]
    fn every_registered_code_maps_to_a_known_non_zero_exit_code() {
        const ALLOWED: [u8; 7] = [1, 2, 65, 66, 69, 77, 78];
        for code in ErrorCode::ALL {
            let exit = code.exit_code();
            assert!(
                ALLOWED.contains(&exit),
                "{} maps to exit code {exit}, which is not in the documented table",
                code.as_str()
            );
        }
    }

    /// 四类「处置方向不同」的失败必须真的分开：把它们合并回 1，调用方就失去了
    /// 「改参数 / 补产物 / 改配置 / 重新登录」的分支能力，只看 `$?` 的人白拿。
    #[test]
    fn the_actionable_classes_keep_distinct_exit_codes() {
        assert_eq!(ErrorCode::UnknownCommand.exit_code(), 2);
        assert_eq!(ErrorCode::NoDraftJson.exit_code(), 66);
        assert_eq!(ErrorCode::MissingEnvVar.exit_code(), 78);
        assert_eq!(ErrorCode::CookieSessionRequired.exit_code(), 77);
        // AI 通道与微信通道分开才有诊断价值：三个码里只有「配置错了」和
        // 「输出被截断」是单一成因，失败本身仍压在限流/额度/网络三种处置上。
        assert_eq!(ErrorCode::AiConfigInvalid.exit_code(), 78);
        assert_eq!(ErrorCode::AiOutputTruncated.exit_code(), 65);
        assert_eq!(ErrorCode::AiRequestFailed.exit_code(), 1);
        // 分不清成因的必须留在通用码，不能乱给。
        assert_eq!(ErrorCode::PushFailed.exit_code(), 1);
        assert_eq!(ErrorCode::IoError.exit_code(), 1);
    }

    /// 「本地构建失败」不许借用浏览器的排障剧本。
    ///
    /// 2026-12-14 的原始症状就是这个：一个纯本地的台账拒绝，`first_check` 与
    /// `next_step` 都让人去跑 `wechat-health`（查凭证 / IP 白名单 / 登录态），而
    /// Chrome 从头到尾没启动。拆两个码不是为了粒度，是为了这两行不再指错方向；
    /// 这条测试钉的就是「真的分开了」，不是「消息写得长」。
    #[test]
    fn a_local_build_failure_never_borrows_the_browser_playbook() {
        let build = ErrorCode::BuildFailed;
        let auto = ErrorCode::AutomationFailed;
        assert_ne!(build.summary(), auto.summary());
        assert_ne!(build.first_check(), auto.first_check());
        assert_ne!(build.example_next_step(), auto.example_next_step());

        for step in [
            "photo-article",
            "xhs-package",
            "xhs-publish",
            "xhs-skill-upload",
            "youtube",
            "publish-ledger",
            "brand-new",
        ] {
            let error: anyhow::Error = AppError::BuildFailed {
                step,
                message: "boom".into(),
            }
            .into();
            let (code, next) = classify(&error, None);
            assert_eq!(code.as_str(), "build_failed", "{step} 不该被归成别的码");
            assert!(
                !next.contains("wechat-health") && !next.contains("doctor"),
                "{step} 的本地失败被支去查通道/配置：{next}"
            );
        }

        // 已登记的 step 各有专属下一步；没登记的名字退回「看 help」，而不是编一条。
        let next_of = |step| {
            let error: anyhow::Error = AppError::BuildFailed {
                step,
                message: "boom".into(),
            }
            .into();
            classify(&error, None).1
        };
        assert_eq!(
            next_of("photo-article"),
            "moonpub photo-article <photo-dir> --dry-run"
        );
        assert_eq!(next_of("xhs-package"), "moonpub cards <article.md> --png");
        assert_eq!(
            next_of("xhs-publish"),
            "moonpub xhs-publish <package> --all"
        );
        assert_eq!(next_of("xhs-longform"), "moonpub xhs-longform <article.md>");
        assert_eq!(
            next_of("twitter-publish"),
            "moonpub twitter-publish --text <text>"
        );
        assert_eq!(
            next_of("youtube"),
            "moonpub youtube upload <video.mp4> --title <title>"
        );
        assert_eq!(
            next_of("xhs-skill-upload"),
            "moonpub xhs-skill-upload <skill-dir>"
        );
        assert_eq!(next_of("publish-ledger"), "moonpub publish-status");
        assert_eq!(next_of("douyin-package"), "moonpub help douyin-package");
        assert_eq!(next_of("channels-package"), "moonpub help channels-package");
        assert_eq!(
            next_of("channels-image-post"),
            "moonpub help channels-image-post"
        );
        assert_eq!(next_of("kuaishou-package"), "moonpub help kuaishou-package");
        assert_eq!(next_of("push"), "moonpub help push");
        assert_eq!(next_of("ship"), "moonpub help ship");
        assert_eq!(next_of("wechat-image"), "moonpub help wechat-image");
        assert_eq!(next_of("publish-tupian"), "moonpub help publish-tupian");
        assert_eq!(next_of("brand-new"), "moonpub help <command>");
    }

    /// 非微信浏览器失败不许再共享 `automation_failed` 的微信体检套装。
    /// 每个命令的 `next_step` 必须落在自己那条命令上，不再出现 `wechat-health`。
    #[test]
    fn platform_automation_failure_never_borrows_the_wechat_playbook() {
        let platform = ErrorCode::PlatformAutomationFailed;
        let wechat = ErrorCode::AutomationFailed;
        assert_eq!(platform.as_str(), "platform_automation_failed");
        assert_ne!(platform.summary(), wechat.summary());
        assert_ne!(platform.first_check(), wechat.first_check());
        assert_ne!(platform.example_next_step(), wechat.example_next_step());
        // summary 必须说清是「非微信」，first_check 必须把「别跑 wechat-health」说破。
        assert!(
            platform.summary().contains("non-WeChat"),
            "{}",
            platform.summary()
        );
        let check = platform.first_check();
        assert!(check.contains("wechat-health"), "{check}");
        assert!(check.contains("这不是微信通道"), "{check}");

        // 同一个码，下一步按命令给；未知命令退回 help，不编造命令。
        let next_of = |command: Option<&str>| {
            let error: anyhow::Error = AppError::PlatformAutomationFailed {
                message: "boom".into(),
            }
            .into();
            classify(&error, command).1
        };
        assert_eq!(
            next_of(Some("xhs-publish")),
            "moonpub xhs-publish <package> --all"
        );
        assert_eq!(
            next_of(Some("xhs-skill-upload")),
            "moonpub xhs-skill-upload <skill-dir>"
        );
        assert_eq!(next_of(Some("publish-all")), "moonpub publish-status");
        assert_eq!(next_of(Some("bili")), "moonpub bili login");
        assert_eq!(next_of(Some("youtube")), "moonpub youtube status");
        assert_eq!(next_of(Some("xhs-keywords")), "moonpub help xhs-keywords");
        assert_eq!(next_of(None), "moonpub help");
        for command in [
            Some("xhs-publish"),
            Some("xhs-skill-upload"),
            Some("publish-all"),
            Some("bili"),
            Some("youtube"),
            None,
        ] {
            assert!(
                !next_of(command).contains("wechat-health"),
                "{command:?} still points at the WeChat health check"
            );
        }

        let lesson = platform
            .lesson()
            .expect("platform_automation_failed must point at its recorded post-mortem");
        assert_eq!(
            lesson.heading,
            "非微信平台的浏览器失败顶着 `automation_failed`：小红书/抖音失败也让人去跑 `moonpub wechat-health`"
        );
        assert_eq!(lesson.doc, "docs/ENGINEERING_LESSONS_ZH.md");
    }

    /// 三个 AI 码的文案是对外契约的一部分：`moonpub help errors` 和 `error/v1` 都直接
    /// 印它，用户照它决定是去改配置、查额度还是缩输入。上面那条遍历断言
    /// （`!code.summary().is_empty()`）和 `help.rs` 里的 `entry["summary"] == code.summary()`
    /// 都是自我引用——把整个 `summary` / `first_check` 换成任意非空常量它们照样绿，
    /// 所以逐码锚点得写死在测试里。锚点取「这条码独有的处置方向」而不是整句复述：
    /// 抄全句等于让人不敢改文案。
    #[test]
    fn the_ai_codes_keep_their_own_diagnosis_direction() {
        // 配置错：一个请求都没发出去，所以首查必须拦住「查网络 / 查额度」。
        let invalid = ErrorCode::AiConfigInvalid;
        assert!(invalid.summary().contains("[ai]"), "{}", invalid.summary());
        assert!(
            invalid.summary().contains("provider"),
            "{}",
            invalid.summary()
        );
        let check = invalid.first_check();
        assert!(check.contains("[ai] provider"), "{check}");
        assert!(check.contains("没发出去"), "{check}");

        // 请求失败：额度用尽 / key 无效 / 被限流三者的处置完全不同，且不许把人送去
        // 微信通道的健康检查（本轮那个缺陷的原始形状就是被报成 `push_failed`）。
        let failed = ErrorCode::AiRequestFailed;
        assert!(failed.summary().contains("AI"), "{}", failed.summary());
        assert!(
            failed.summary().contains("rejected"),
            "{}",
            failed.summary()
        );
        let check = failed.first_check();
        assert!(check.contains("额度"), "{check}");
        assert!(check.contains("wechat-health"), "{check}");

        // 截断：必须说破「什么都没写」，否则用户以为文章已生成、转头去找文件。
        let truncated = ErrorCode::AiOutputTruncated;
        assert!(
            truncated.summary().contains("cut off"),
            "{}",
            truncated.summary()
        );
        assert!(
            truncated.summary().contains("nothing was written"),
            "{}",
            truncated.summary()
        );
        let check = truncated.first_check();
        assert!(check.contains("截断"), "{check}");
        assert!(check.contains("上限"), "{check}");

        // lesson 指针单独锚死整条：删掉 `lesson()` 里那个分支会静默落到 `_ => None`，
        // 而那条遍历 heading 的测试只看「有 lesson 的码」，删了就等于把它从射程里摘出去。
        let lesson = failed
            .lesson()
            .expect("ai_request_failed must point at its recorded post-mortem");
        assert_eq!(
            lesson.heading,
            "AI 调用失败被报成 `push_failed`：一个 provider 拼错就把人送去 `moonpub wechat-health`"
        );
        assert_eq!(lesson.doc, "docs/ENGINEERING_LESSONS_ZH.md");
    }

    /// 失败对象里的 `exit_code` 必须与进程实际退出的那个数同源（同一个
    /// `classify()`），否则读 stdout 的人与读 `$?` 的人会做出不同分支。
    #[test]
    fn envelope_exit_code_is_the_same_number_the_process_exits_with() {
        let argv = vec!["--json".to_owned(), "doctor".to_owned()];
        for error in all_failures() {
            let value: serde_json::Value =
                serde_json::from_str(&error_json(&argv, &error)).unwrap();
            let reported = value["error"]["exit_code"]
                .as_u64()
                .expect("failure must carry error.exit_code") as u8;
            assert_eq!(
                reported,
                error_exit_code(&error),
                "{} reported a different exit code than the process uses",
                value["error"]["code"]
            );
        }
    }

    #[test]
    fn release_gate_prose_and_shell_snippets_never_leak_into_next_step() {
        for candidate in [
            "open docs/RELEASE_GATE_v0.4.13_ZH.md",
            "review README.md README_zh.md docs/USER_GUIDE.md PROGRESS.md",
            "prepare release notes",
            "git status --short",
            "",
        ] {
            let value = payload(
                &["--json", "release-check", "--strict"],
                AppError::ReleaseGateIncomplete {
                    failed_count: 1,
                    next_command: candidate.into(),
                },
            );
            assert_eq!(value["error"]["code"], "release_gate_incomplete");
            assert_eq!(value["next_step"], "moonpub release-check");
            assert!(
                value["error"]["message"]
                    .as_str()
                    .unwrap()
                    .contains(candidate),
                "the original hint must stay in error.message: {candidate:?}"
            );
        }

        // A concrete moonpub command from a report is still worth keeping.
        let dynamic = payload(
            &["--json", "preflight", "a.md", "--strict"],
            AppError::PreflightGateFailed {
                failed_checks: vec!["markdown: missing".into()],
                next_command: "moonpub render a.md".into(),
            },
        );
        assert_eq!(dynamic["next_step"], "moonpub render a.md");
    }

    fn whitelist_error(ip: Option<&str>) -> AppError {
        AppError::WechatIpWhitelist {
            errcode: 40164,
            current_ip: ip.map(str::to_owned),
            message: "get_access_token errcode=40164: invalid ip".into(),
            phase: crate::wechat_whitelist::FailurePhase::BeforeSideEffects,
        }
    }

    #[test]
    fn error_detail_omits_new_fields_for_non_whitelist_errors() {
        let value = payload(
            &["--json", "push", "a.md"],
            AppError::PushFailed {
                message: "get_access_token errcode=40001: invalid credential".into(),
                ip_hint: None,
            },
        );
        assert_eq!(value["error"]["code"], "push_failed");
        assert_eq!(value["next_step"], "moonpub wechat-health");
        for field in [
            "errcode",
            "current_ip",
            "channel",
            "configured_auth_method",
            "retryable",
            "drift_detected",
            "suggested_actions",
        ] {
            assert!(
                value["error"].get(field).is_none(),
                "non-whitelist errors must omit `{field}`"
            );
        }
    }

    #[test]
    fn error_detail_40164_carries_structured_fields() {
        let value = payload(
            &["--json", "push", "a.md"],
            whitelist_error(Some("60.186.109.96")),
        );
        assert_eq!(value["error"]["code"], "wechat_ip_whitelist_blocked");
        assert_eq!(value["error"]["exit_code"], 78);
        assert_eq!(value["error"]["errcode"], 40164);
        assert_eq!(value["error"]["current_ip"], "60.186.109.96");
        assert_eq!(value["error"]["channel"], "appsecret");
        let configured = value["error"]["configured_auth_method"]
            .as_str()
            .expect("configured_auth_method is required for 40164");
        assert!(matches!(configured, "appsecret" | "cookie"));
        assert_eq!(value["error"]["retryable"], false);
        assert_eq!(value["error"]["drift_detected"], false);
        let actions = value["error"]["suggested_actions"]
            .as_array()
            .expect("suggested_actions must be an array");
        assert!(!actions.is_empty());
        let kinds: Vec<&str> = actions
            .iter()
            .filter_map(|action| action["kind"].as_str())
            .collect();
        assert!(kinds.contains(&"add_to_whitelist"));
        assert!(kinds.contains(&"rerun_command"));
        assert!(kinds.contains(&"switch_channel"));
        for action in actions {
            assert!(
                action["description"]
                    .as_str()
                    .is_some_and(|d| !d.is_empty())
            );
            if let Some(command) = action.get("command").and_then(|c| c.as_str()) {
                assert!(command.starts_with("moonpub "));
                assert!(command != "moonpub wechat-health");
            }
        }
        assert_eq!(value["next_step"], "moonpub --json push a.md");
        let text = value["error"]["message"].as_str().unwrap();
        assert!(!text.contains("WECHAT_SECRET"));
        // 无 IP 时省略 current_ip，其余字段仍在。
        let no_ip = payload(&["--json", "push", "a.md"], whitelist_error(None));
        assert!(no_ip["error"].get("current_ip").is_none());
        assert_eq!(no_ip["error"]["retryable"], false);
        assert_eq!(no_ip["error"]["channel"], "appsecret");
        assert!(
            no_ip["error"]["suggested_actions"]
                .as_array()
                .unwrap()
                .len()
                >= 2
        );
    }

    #[test]
    fn next_step_rebuild_quotes_arguments_and_falls_back_to_doctor() {
        let quoted = rebuild_command(&[
            "push".to_owned(),
            "Articles/my article.md".to_owned(),
            "--title".to_owned(),
            "it's fine".to_owned(),
        ])
        .expect("command with spaces/quotes must be rebuildable via shell quoting");
        assert_eq!(
            quoted,
            "moonpub push 'Articles/my article.md' --title 'it'\\''s fine'"
        );
        assert!(rebuild_command(&[]).is_none());
        assert!(rebuild_command(&["push".to_owned(), "".to_owned()]).is_none());
        assert!(rebuild_command(&["push".to_owned(), "a\nb.md".to_owned()]).is_none());
        assert!(rebuild_command(&["wechat-health".to_owned()]).is_none());

        let fallback = payload(&["push", "a\nb.md"], whitelist_error(None));
        assert_eq!(fallback["next_step"], "moonpub doctor");
        let actions = fallback["error"]["suggested_actions"].as_array().unwrap();
        assert!(actions.iter().all(|action| action.get("command").is_none()
            || action["command"] != "moonpub wechat-health"));
    }

    #[test]
    fn built_command_never_points_only_to_wechat_health() {
        let value = payload(&["--json", "wechat-health"], whitelist_error(None));
        assert_eq!(value["error"]["code"], "wechat_ip_whitelist_blocked");
        assert_eq!(value["next_step"], "moonpub doctor");
        assert_ne!(value["next_step"], "moonpub wechat-health");
        for action in value["error"]["suggested_actions"].as_array().unwrap() {
            let command = action["command"].as_str().unwrap_or_default();
            assert!(!command.starts_with("moonpub wechat-health"));
        }
    }

    #[test]
    fn whitelist_codes_are_registered_with_their_documented_properties() {
        let blocked = ErrorCode::WechatIpWhitelistBlocked;
        assert_eq!(blocked.as_str(), "wechat_ip_whitelist_blocked");
        assert_eq!(blocked.exit_code(), 78);
        assert_eq!(blocked.example_next_step(), "moonpub doctor");
        assert_eq!(
            blocked.lesson().map(|l| l.heading),
            Some("微信 IP 白名单失败可能来自公网出口漂移")
        );
        assert!(blocked.first_check().contains("current_ip"));
        let invalid = ErrorCode::InvalidConfig;
        assert_eq!(invalid.as_str(), "invalid_config");
        assert_eq!(invalid.exit_code(), 78);
        assert_eq!(invalid.example_next_step(), "moonpub doctor");
        assert!(invalid.lesson().is_none());
        assert!(invalid.first_check().contains("whitelist_policy"));
    }
}
