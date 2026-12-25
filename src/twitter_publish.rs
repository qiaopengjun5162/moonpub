//! X（推特）浏览器自动化发帖车道。
//!
//! 真实 Chrome + 独立 profile（`~/.config/moonpub/twitter-chrome-profile`）走 x.com 的
//! 页面发帖框：填文字 → 注入媒体（最多 4 张图或 1 个视频）→ 等上传/转码 → 点发帖。
//!
//! # 为什么走浏览器而不是官方 API
//!
//! 2026-02 起 X API 对新开发者改成按量付费、没有免费档：发一条推文 $0.015，带链接 $0.20，
//! 还要先在 console.x.com 建应用并绑卡充值。自己账号低频发帖用网页车道零费用，和 B 站 /
//! 小红书 / 抖音 / 快手 / YouTube 的浏览器车道同一形状。
//!
//! # 登录态与隔离
//!
//! profile 独立于微信 / 小红书 / B 站 / YouTube；第一次在打开的窗口里由人登录（用户名密码
//! 再加 X 要求的两步验证，程序绝不解验证码），之后 cookie 落盘复用。启动参数沿用 YouTube
//! 车道 2026-12-18 修过的坑：不带 `--enable-automation`、`--password-store=basic`（macOS
//! 上 mock-keychain 的密钥不跨进程，下一轮会解不开上一轮写下的 SID）、结束时 `Browser.close()`
//! 优雅关闭让 cookie 的 SQLite 事务落盘。
//!
//! # 回执为什么只认真实证据
//!
//! `Published` 需要三条同时成立：真的点了发帖按钮、截到 `CreateTweet` 响应里的推文 id、
//! 文字回读一致（见 [`Staged::confirmed`]）。只看到弹窗消失或页面提示「已发送」不算——
//! 没有 id 就无法核对发出去的是哪条，也不能给出去重链接。达不到时回执记 `PackageReady`
//! 并把浏览器留在原地等人核对，避免「以为没发成 → 重跑 → 发两条」。
//!
//! # 选择器来源（2026-12-18 校准，2026-12 新版 DOM 适配）
//!
//! - 发帖框同时认旧版 Draft.js `[data-testid="tweetTextarea_0"]` 与 2026-12 新版
//!   `<textarea aria-label="What's happening?">`；媒体走 `input[data-testid="fileInput"]`
//!   或按 `accept` 匹配的隐藏 file input（CDP `DOM.setFileInputFiles` 注入）。
//! - `/compose/post` 在新版是「发帖弹窗 + 背后内联发帖框」两层：`--execute` 先关弹窗
//!   （Close → 合成 Esc），关不掉就停在 `PackageReady` 保留现场，不填写、不点击。
//! - 提交按钮新旧并存：旧 `[data-testid="tweetButton"]` / `[data-testid="tweetButtonInline"]`
//!   优先，其后是 `[role="dialog"] button[data-slot="xds-button"].bg-btn-primary` 与关掉弹窗后的
//!   `button[data-slot="xds-button"].bg-btn-primary`。
//! - 附件、视频、进度条与提交按钮只在发帖 `form` / `dialog` 作用域内统计（页面其它区域的
//!   `progressbar` 不计入）；附件计数兼容旧 `[data-testid="attachments"]` 与新版
//!   `img[alt^="Preview of "]` 预览。
//! - 三类就绪判据：图片 = 按钮可用且预览数量达标（不看残留 `progressbar`）；视频 = 视频预览
//!   ≥1 + 按钮可用 + `progressbar` 归零；纯文本 = 按钮可用 + `progressbar` 归零。
//! - 文字回读用 `innerText` 归一化后比对；结果从 GraphQL `CreateTweet` 响应体里解析
//!   `rest_id` 与 `screen_name`。新版适配按 2026-12 落盘 DOM 调整，浏览器驱动序列仍只靠真机
//!   冒烟验证。
//!
//! # 边界
//!
//! - 推送文字最多 280 **加权字符**（CJK 按 2、拉丁字符按 1、链接按 t.co 23 计，见
//!   [`weighted_len`]），超限在开浏览器前就拒绝。
//! - 一条推文只能 1 个视频或最多 4 张图，图片与视频不能混放；一条命令只发一条推文，
//!   不发 thread、不自动关注/点赞/回复。
//! - 能力边界（读这段再看测试）：单测覆盖判据与解析（加权字数、计划校验、候选 file input
//!   选择、文字归一化比对、`CreateTweet` 响应解析、媒体就绪判据、回执映射），**浏览器驱动
//!   调用序列本身只靠真机冒烟验证**；X 随时可能改版或弹验证，遇错就停并保留现场，不重试。

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chromiumoxide::Page;
use chromiumoxide::browser::Browser;
use chromiumoxide::cdp::browser_protocol::dom::{
    GetDocumentParams, QuerySelectorParams, SetFileInputFilesParams,
};
use chromiumoxide::cdp::browser_protocol::input::InsertTextParams;
use chromiumoxide::cdp::browser_protocol::network::{
    EnableParams as NetworkEnable, EventResponseReceived, GetResponseBodyParams,
};
use chromiumoxide::layout::Point;
use futures::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::receipt::{Execution, PublishReceipt, Skipped};

/// 平台标识：与统一发布台账里的 `twitter` 一致。
const PLATFORM: &str = "twitter";

/// 发帖入口（登录后打开会弹出全屏发帖框；未登录会跳登录流程）。
const COMPOSE_URL: &str = "https://x.com/compose/post";

/// X 专用 Chrome profile 目录名。
const PROFILE_DIR_NAME: &str = "twitter-chrome-profile";

/// X 单条推文的加权字数上限（非 Premium 账号）。
pub(crate) const MAX_TWEET_WEIGHT: usize = 280;

/// X 一条推文最多附带的图片数。
pub(crate) const MAX_IMAGES: usize = 4;

/// 链接按 t.co 折算的固定长度。
const URL_WEIGHT: usize = 23;

/// 发帖框：2026-12 新版 X 是真实 `<textarea aria-label="What's happening?">`，
/// 旧版是 Draft.js contenteditable `[data-testid="tweetTextarea_0"]`，两者都认。
const TEXTAREA_SELECTOR: &str = "textarea[aria-label^=\"What\"], [data-testid=\"tweetTextarea_0\"]";

/// X 媒体上传 input 的 data-testid（新版 UI 没有，只按 accept 匹配）。
const FILE_INPUT_TESTID: &str = "fileInput";

/// 提交按钮选择器：旧 `data-testid` 优先兼容存量页面，2026-12 新版 `xds-button` 依次兜底。
const SUBMIT_SELECTORS: &[&str] = &[
    "[data-testid=\"tweetButton\"]",
    "[data-testid=\"tweetButtonInline\"]",
    // 2026-12 新版弹窗：主按钮是 data-slot="xds-button" 且带 bg-btn-primary（文案 Post）
    "[role=\"dialog\"] button[data-slot=\"xds-button\"].bg-btn-primary",
    // 关掉弹窗后只剩内联发帖框：同一个主按钮，不再在 dialog 里
    "button[data-slot=\"xds-button\"].bg-btn-primary",
];

/// 被跳过的机器可读原因。
const SKIP_DRY_RUN: &str = "dry_run";

/// 浏览器出站代理（可选）：`MOONPUB_TWITTER_PROXY=http://127.0.0.1:7890`。
///
/// Chrome 不读 `HTTPS_PROXY` 环境变量，必须显式传 `--proxy-server`；国内直连 x.com 不通。
fn proxy_server() -> Option<String> {
    std::env::var("MOONPUB_TWITTER_PROXY")
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

/// 等登录/发帖框的秒数（`MOONPUB_TWITTER_WAIT_SECS`，默认 180）。
fn wait_secs() -> u64 {
    env_secs("MOONPUB_TWITTER_WAIT_SECS", 180)
}

/// 等图片/视频上传与转码完成的秒数（`MOONPUB_TWITTER_MEDIA_WAIT_SECS`，默认 300）。
fn media_wait_secs() -> u64 {
    env_secs("MOONPUB_TWITTER_MEDIA_WAIT_SECS", 300)
}

/// 点发表后等待 `CreateTweet` 响应的秒数（`MOONPUB_TWITTER_POST_WAIT_SECS`，默认 20）。
///
/// 这是独立旋钮：以前复用登录等待的 180 秒，一旦响应没被截到（或上传慢）就白等三分钟，
/// 表现成「点完发布卡住不动」。
fn post_wait_secs() -> u64 {
    env_secs("MOONPUB_TWITTER_POST_WAIT_SECS", 20)
}

/// GraphQL `CreateTweet` 响应 URL 的判据（2026-12 新版仍是 `/i/api/graphql/<id>/CreateTweet`）。
fn is_create_tweet_url(url: &str) -> bool {
    url.contains("/CreateTweet")
}

/// 把流程阶段与耗时打到 stderr（不污染 `--json` 的 stdout）。
fn log_flow(message: &str) {
    eprintln!("{message}");
}

/// 单次 CDP 调用上限（`MOONPUB_TWITTER_CDP_TIMEOUT_MS`，默认 15000）。
fn cdp_timeout() -> Duration {
    Duration::from_millis(env_secs("MOONPUB_TWITTER_CDP_TIMEOUT_MS", 15_000))
}

/// 失败时浏览器额外留场秒数（`MOONPUB_TWITTER_HOLD_SECS`）；未设或 stdin 未 EOF 时由回车决定。
fn hold_secs() -> Option<u64> {
    std::env::var("MOONPUB_TWITTER_HOLD_SECS")
        .ok()
        .and_then(|value| parse_positive_u64(&value))
}

fn env_secs(name: &str, default: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|value| parse_positive_u64(&value))
        .unwrap_or(default)
}

/// 纯函数：环境变量原文 → 正整数。0、负数、非数字都是「没设」，回落到默认值。
fn parse_positive_u64(raw: &str) -> Option<u64> {
    raw.trim()
        .parse::<i64>()
        .ok()
        .filter(|value| *value > 0)
        .and_then(|value| u64::try_from(value).ok())
}

/// 探针落盘目录（`MOONPUB_TWITTER_PROBE_DIR`，默认系统临时目录下 `moonpub-twitter-probe`）。
fn probe_dir() -> PathBuf {
    std::env::var("MOONPUB_TWITTER_PROBE_DIR")
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("moonpub-twitter-probe"))
}

/// X 专用 profile 目录（`~/.config/moonpub/twitter-chrome-profile`）。
pub(crate) fn profile_dir() -> PathBuf {
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .unwrap_or_else(|_| ".".to_owned());
    profile_dir_under(&home)
}

fn profile_dir_under(home: &str) -> PathBuf {
    PathBuf::from(format!("{home}/.config/moonpub/{PROFILE_DIR_NAME}"))
}

// ── 判据：文字加权长度与推文计划 ────────────────────────────────────────────

/// 单个字符的权重：与 twitter-text configv3 一致。
///
/// 拉丁字母/数字/常用标点（码点 ≤ 4351）与少数符号区权重 1；CJK、emoji 等走默认权重 2。
fn char_weight(ch: char) -> usize {
    let cp = ch as u32;
    if cp <= 4351
        || (8192..=8205).contains(&cp)
        || (8208..=8223).contains(&cp)
        || (8242..=8247).contains(&cp)
    {
        1
    } else {
        2
    }
}

/// X 的加权字数：中文一个字算 2，拉丁字符算 1，`http(s)://` 起的链接整段按 23 计（t.co）。
///
/// 链接提取按「从 `http://`/`https://` 到下一个空白」近似；带标点的中文紧贴链接会被并进
/// 链接权重。这只是本地预检（宁严勿松），真正的计数以 X 服务端为准。
pub(crate) fn weighted_len(text: &str) -> usize {
    let mut total = 0usize;
    let mut rest = text;
    loop {
        let next = ["http://", "https://"]
            .iter()
            .filter_map(|scheme| rest.find(scheme))
            .min();
        let Some(at) = next else {
            total += rest.chars().map(char_weight).sum::<usize>();
            return total;
        };
        total += rest[..at].chars().map(char_weight).sum::<usize>();
        let tail = &rest[at..];
        let end = tail.find(char::is_whitespace).unwrap_or(tail.len());
        total += URL_WEIGHT;
        rest = &tail[end..];
    }
}

/// 媒体类型：X 一条推文只能全图（≤4 张）或单视频。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum MediaKind {
    Image,
    Video,
}

/// 按扩展名判定媒体类型；不认识的扩展名返回 `None`（不猜）。
pub(crate) fn media_kind(path: &Path) -> Option<MediaKind> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "jpg" | "jpeg" | "png" | "webp" | "gif" => Some(MediaKind::Image),
        "mp4" | "mov" | "m4v" | "webm" => Some(MediaKind::Video),
        _ => None,
    }
}

/// 一条推文的发布计划（只做本地校验，不碰页面也不碰网络）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct TweetPlan {
    pub media: Vec<PathBuf>,
    pub kind: Option<MediaKind>,
    pub text: String,
    pub weight: usize,
}

impl TweetPlan {
    /// `--probe` 专用：诊断不需要内容，空计划只为报告结构一致。
    pub(crate) fn probe_only() -> Self {
        Self {
            media: Vec::new(),
            kind: None,
            text: String::new(),
            weight: 0,
        }
    }
}

/// 校验并生成计划：超重、空内容、超过 4 个媒体、图片视频混放、不认识的扩展名都在开浏览器前拒绝。
pub(crate) fn build_plan(media: &[PathBuf], text: &str) -> Result<TweetPlan, String> {
    let text = text.trim_end().to_owned();
    let weight = weighted_len(&text);
    if weight > MAX_TWEET_WEIGHT {
        return Err(format!(
            "推文文字超过 X 的 {MAX_TWEET_WEIGHT} 加权上限（当前 {weight} 加权；中文按 2、拉丁字符按 1、链接按 {URL_WEIGHT} 计）：请精简 --text / --text-file 后再发"
        ));
    }
    if text.is_empty() && media.is_empty() {
        return Err("推文至少需要文字（--text / --text-file）或至少一个媒体文件".to_owned());
    }
    if media.len() > MAX_IMAGES {
        return Err(format!(
            "X 一条推文最多 {MAX_IMAGES} 个媒体（当前 {} 个）",
            media.len()
        ));
    }
    let mut kind: Option<MediaKind> = None;
    for path in media {
        let Some(this) = media_kind(path) else {
            return Err(format!(
                "不支持的媒体类型：{}（图片支持 jpg/jpeg/png/webp/gif，视频支持 mp4/mov/m4v/webm）",
                path.display()
            ));
        };
        match kind {
            None => kind = Some(this),
            Some(previous) if previous != this => {
                return Err("一条推文不能混放图片和视频：请只给 1 个视频或最多 4 张图片".to_owned());
            }
            Some(_) => {}
        }
    }
    if kind == Some(MediaKind::Video) && media.len() > 1 {
        return Err(format!(
            "X 一条推文只能放 1 个视频（当前 {} 个）",
            media.len()
        ));
    }
    Ok(TweetPlan {
        media: media.to_vec(),
        kind,
        text,
        weight,
    })
}

/// 广告法 `high-risk` 命中（与其它平台共用 `src/copy_risk.rs`），同 `word@origin` 只记一次。
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub(crate) struct TweetCopyRiskFinding {
    pub word: String,
    pub origin: String,
}

/// 重扫真正要发出去的文字（`--text` / `--text-file` 解析结果），只收 `Level::High`。
pub(crate) fn scan_tweet_copy_risk(text: &str) -> Vec<TweetCopyRiskFinding> {
    let mut findings = Vec::new();
    for hit in crate::copy_risk::scan_plain(text, "text").hits {
        if hit.level == crate::copy_risk::Level::High {
            let finding = TweetCopyRiskFinding {
                word: hit.word,
                origin: hit.origin,
            };
            if !findings.contains(&finding) {
                findings.push(finding);
            }
        }
    }
    findings
}

/// 最多列 5 条 `word@origin`，超出只报总数。
fn list_tweet_copy_risk_findings(findings: &[TweetCopyRiskFinding]) -> String {
    const MAX_LISTED: usize = 5;
    let listed: Vec<String> = findings
        .iter()
        .take(MAX_LISTED)
        .map(|f| format!("{}@{}", f.word, f.origin))
        .collect();
    if findings.len() > MAX_LISTED {
        format!("{} 等 {} 处", listed.join("、"), findings.len())
    } else {
        listed.join("、")
    }
}

/// 预演警告：不挡预演，但 `--execute` 会凭它硬拒。
pub(crate) fn tweet_copy_risk_warning(findings: &[TweetCopyRiskFinding]) -> String {
    format!(
        "推文文案命中广告法高危词（high-risk）{} 处：{}；`--execute` 会拒绝，请改文案后重试",
        findings.len(),
        list_tweet_copy_risk_findings(findings)
    )
}

/// `--execute` 前的硬拒理由；干净返回 `None`。
pub(crate) fn tweet_copy_risk_refusal(findings: &[TweetCopyRiskFinding]) -> Option<String> {
    if findings.is_empty() {
        return None;
    }
    Some(format!(
        "推文文案命中广告法高危词（high-risk）{} 处：{}；X 同样适用广告法绝对化用语限制，\
         拒绝 --execute；请改 --text / --text-file 后重试，或人工确认后在 x.com 内发布",
        findings.len(),
        list_tweet_copy_risk_findings(findings)
    ))
}

// ── 入口与回执 ───────────────────────────────────────────────────────────────

/// `twitter-publish` 的输入（CLI 解析后传进来）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct TwitterPublishOptions {
    pub media: Vec<PathBuf>,
    pub text: Option<String>,
    pub text_file: Option<PathBuf>,
    pub execute: bool,
    pub probe: bool,
    /// `--headed`：显式要可见浏览器（首次登录/人工核对）；默认无头后台运行。
    pub headed: bool,
    /// `--article` 指向的文章 frontmatter 声明 `ai_generated: true`；预演警告、`--execute` 硬拒。
    pub ai_generated: bool,
}

/// 一次运行的报告（`--json` 直接序列化它）。
#[derive(Debug, Clone, Serialize)]
pub(crate) struct TwitterReport {
    pub mode: &'static str,
    pub plan: TweetPlan,
    /// 推文文案里的 `high-risk` 命中；预演照常返回并警告，非空时 `--execute` 在开浏览器之前硬拒。
    #[serde(default)]
    pub copy_risk_high: Vec<TweetCopyRiskFinding>,
    /// 文章 frontmatter 的 AI 声明；预演警告，`--execute` 在开浏览器之前硬拒。
    #[serde(default)]
    pub ai_generated: bool,
    pub receipt: PublishReceipt,
}

impl TwitterReport {
    pub(crate) fn render_text(&self) -> String {
        let execution = match self.receipt.execution {
            Execution::Previewed => "previewed",
            Execution::PackageReady => "package_ready",
            Execution::Published => "published",
        };
        let media = if self.plan.media.is_empty() {
            "（无）".to_owned()
        } else {
            self.plan
                .media
                .iter()
                .map(|path| path.display().to_string())
                .collect::<Vec<_>>()
                .join(", ")
        };
        let text = if self.plan.text.is_empty() {
            "（无）".to_owned()
        } else {
            self.plan.text.clone()
        };
        let mut lines = vec![
            format!("X（推特）浏览器发布 · 模式：{}", self.mode),
            format!(
                "文字（{}/{MAX_TWEET_WEIGHT} 加权）：{text}",
                self.plan.weight
            ),
            format!("媒体：{media}"),
            format!("回执：{execution} · {}", self.receipt.detail),
        ];
        if let Some(url) = &self.receipt.url {
            lines.push(format!("链接：{url}"));
        }
        if let Some(skipped) = &self.receipt.skipped {
            lines.push(format!("跳过：{}（{}）", skipped.code, skipped.reason));
        }
        if !self.copy_risk_high.is_empty() {
            lines.push(format!(
                "⚠ {}",
                tweet_copy_risk_warning(&self.copy_risk_high)
            ));
        }
        if self.ai_generated {
            lines.push(format!(
                "⚠ {}",
                crate::article::ai_declaration_warning("X（推特）")
            ));
        }
        lines.join("\n")
    }
}

/// 解析文字来源：`--text` 与 `--text-file` 二选一，都不给算空文字（仅媒体推文）。
pub(crate) fn resolve_text(
    text: &Option<String>,
    text_file: &Option<PathBuf>,
) -> Result<String, String> {
    match (text, text_file) {
        (Some(_), Some(_)) => Err("--text 与 --text-file 只能给一个".to_owned()),
        (Some(value), None) => Ok(value.trim_end().to_owned()),
        (None, Some(path)) => std::fs::read_to_string(path)
            .map(|raw| raw.trim_end().to_owned())
            .map_err(|error| format!("读取 --text-file {} 失败：{error}", path.display())),
        (None, None) => Ok(String::new()),
    }
}

fn validate_media_exist(media: &[PathBuf]) -> Result<(), String> {
    for path in media {
        if !path.is_file() {
            return Err(format!("媒体文件不存在或不是普通文件：{}", path.display()));
        }
    }
    Ok(())
}

fn dry_run_receipt(plan: &TweetPlan) -> PublishReceipt {
    PublishReceipt {
        platform: PLATFORM,
        execution: Execution::Previewed,
        url: None,
        skipped: Some(Skipped {
            code: SKIP_DRY_RUN,
            reason: "没有 --execute：未打开浏览器、未发任何请求".to_owned(),
        }),
        detail: format!(
            "预演：将在 X 发帖框发一条推文（文字 {} 加权、媒体 {} 件）",
            plan.weight,
            plan.media.len()
        ),
    }
}

fn probe_receipt(dir: &Path, summary: &[String]) -> PublishReceipt {
    PublishReceipt {
        platform: PLATFORM,
        execution: Execution::Previewed,
        url: None,
        skipped: None,
        detail: format!(
            "只读诊断已落盘：{}（{}）；未填文字、未注入媒体、未点击发布",
            dir.display(),
            summary.join("; ")
        ),
    }
}

/// 运行一次：预演（默认）→ 只读诊断（`--probe`）→ 真发（`--execute`）。
pub(crate) fn run_twitter_publish(opts: &TwitterPublishOptions) -> Result<TwitterReport, String> {
    let text = resolve_text(&opts.text, &opts.text_file)?;
    let plan = match build_plan(&opts.media, &text) {
        Ok(plan) => plan,
        Err(_) if opts.probe => TweetPlan::probe_only(),
        Err(error) => return Err(error),
    };
    let copy_risk_high = scan_tweet_copy_risk(&plan.text);
    // AI 声明硬拒排在文案高危词之前；app_syndicate 的入口也有一道同口径闸，
    // 这里兜住直接调用 `run_twitter_publish` 的路径。
    if opts.ai_generated && opts.execute && !opts.probe {
        return Err(crate::article::ai_declaration_refusal("X（推特）"));
    }
    if !opts.probe {
        validate_media_exist(&plan.media)?;
        if !opts.execute {
            return Ok(TwitterReport {
                mode: "dry-run",
                plan: plan.clone(),
                copy_risk_high,
                ai_generated: opts.ai_generated,
                receipt: dry_run_receipt(&plan),
            });
        }
        if let Some(reason) = tweet_copy_risk_refusal(&copy_risk_high) {
            return Err(reason);
        }
    }
    let runtime = tokio::runtime::Runtime::new()
        .map_err(|error| format!("cannot start tokio runtime: {error}"))?;
    let outcome = runtime.block_on(run_session(opts, &plan))?;
    match outcome {
        SessionOutcome::Probed { dir, summary } => Ok(TwitterReport {
            mode: "probe",
            plan,
            copy_risk_high: copy_risk_high.clone(),
            ai_generated: opts.ai_generated,
            receipt: probe_receipt(&dir, &summary),
        }),
        SessionOutcome::Uploaded(staged) => Ok(TwitterReport {
            mode: "execute",
            plan: plan.clone(),
            copy_risk_high: copy_risk_high.clone(),
            ai_generated: opts.ai_generated,
            receipt: receipt_from(&staged),
        }),
    }
}

// ── 回执与发布确认判据 ───────────────────────────────────────────────────────

/// 一次自动化跑完后的事实。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Staged {
    /// 从 `CreateTweet` 响应里读到的推文 id；`None` = 没确认。
    tweet_id: Option<String>,
    /// 发推账号的 screen_name（用于拼规范链接）。
    handle: Option<String>,
    /// 回读一致的项（`text` / `media`）。
    verified: Vec<&'static str>,
    /// 回读不一致或没能确认的项。
    problems: Vec<&'static str>,
    /// 是否真的点了发帖按钮。
    publish_clicked: bool,
    /// 中途停下的原因（给人看的下一步）。
    notes: Vec<String>,
}

impl Staged {
    /// 唯一可以对外说「已发布」的判据。
    ///
    /// 三个条件缺一不可：点了按钮但没有推文 id，说明没截到服务端回执；字段回读不一致就
    /// 宣称发布，等于把写坏的推文发给了别人。
    fn confirmed(&self) -> bool {
        self.publish_clicked && self.tweet_id.is_some() && self.problems.is_empty()
    }

    fn url(&self) -> Option<String> {
        self.tweet_id
            .as_ref()
            .map(|id| match self.handle.as_deref() {
                Some(handle) if !handle.is_empty() => format!("https://x.com/{handle}/status/{id}"),
                _ => format!("https://x.com/i/status/{id}"),
            })
    }
}

/// 页面事实 → 中立回执。
fn receipt_from(staged: &Staged) -> PublishReceipt {
    if staged.confirmed() {
        let id = staged.tweet_id.as_deref().unwrap_or("");
        let verified = if staged.verified.is_empty() {
            "内容".to_owned()
        } else {
            staged.verified.join("/")
        };
        return PublishReceipt {
            platform: PLATFORM,
            execution: Execution::Published,
            url: staged.url(),
            skipped: None,
            detail: format!("已通过 X 页面发布：推文 id {id}（{verified} 回读一致）"),
        };
    }
    let mut detail =
        staged.notes.last().cloned().unwrap_or_else(|| {
            "已注入内容但未能确认发布：请到 x.com 主页核对，勿盲目重跑".to_owned()
        });
    if !staged.problems.is_empty() {
        detail.push_str(&format!("；未确认项：{}", staged.problems.join(", ")));
    }
    PublishReceipt {
        platform: PLATFORM,
        execution: Execution::PackageReady,
        url: staged.url(),
        skipped: None,
        detail,
    }
}

// ── 驱动器：启动浏览器 → 等登录 → 探针或发帖 ────────────────────────────────

enum SessionOutcome {
    Probed { dir: PathBuf, summary: Vec<String> },
    Uploaded(Staged),
}

/// 构造独立 profile 的 Chrome 启动配置（代理可选）。
///
/// 默认无头：平时发帖不需要弹出窗口；`headed` 只在首次登录或人工核对现场时打开。
fn browser_config(headed: bool) -> Result<chromiumoxide::BrowserConfig, String> {
    let mut builder = chromiumoxide::BrowserConfig::builder()
        .no_sandbox()
        .user_data_dir(profile_dir())
        .disable_default_args();
    builder = if headed {
        builder.with_head().hide()
    } else {
        builder.new_headless_mode().window_size(1440, 900)
    };
    // chromiumoxide 的 `args()` 会自动补 `--` 前缀，这里不能再自带 `--`。
    // 不要加 `use-mock-keychain` / `enable-automation`：前者让 macOS 上的 cookie
    // 跨进程解不开，后者会被 X / Google 直接标记为自动化浏览器。
    let mut builder = builder.args([
        "no-first-run",
        "no-default-browser-check",
        "disable-background-networking",
        "disable-background-timer-throttling",
        "disable-backgrounding-occluded-windows",
        "disable-breakpad",
        "disable-client-side-phishing-detection",
        "disable-component-extensions-with-background-pages",
        "disable-default-apps",
        "disable-dev-shm-usage",
        // 无 GPU 的沙盒/容器里 GPU 进程会反复崩溃并拖垮 network service，
        // 导致页面恒停在 chrome-error://chromewebdata/；禁用 GPU 走软件渲染。
        "disable-gpu",
        "disable-features=TranslateUI",
        "disable-hang-monitor",
        "disable-ipc-flooding-protection",
        "disable-popup-blocking",
        "disable-prompt-on-repost",
        "disable-renderer-backgrounding",
        "disable-quic",
        "force-color-profile=srgb",
        "metrics-recording-only",
        "password-store=basic",
        "lang=zh-CN",
        "start-maximized",
    ]);
    if let Some(proxy) = proxy_server() {
        eprintln!("ℹ X 浏览器代理：{proxy}");
        builder = builder.arg(format!("proxy-server={proxy}"));
    }
    builder
        .build()
        .map_err(|error| format!("browser config: {error}"))
}

async fn run_session(
    opts: &TwitterPublishOptions,
    plan: &TweetPlan,
) -> Result<SessionOutcome, String> {
    let flow_start = Instant::now();
    log_flow(&format!(
        "▶ X 发布：启动 Chrome（profile: {}）…",
        profile_dir().display()
    ));
    let config = browser_config(opts.headed)?;
    let (mut browser, mut handler) = Browser::launch(config)
        .await
        .map_err(|error| format!("launch: {error}"))?;
    log_flow(&format!(
        "  ✓ Chrome 已启动（{:.1}s）",
        flow_start.elapsed().as_secs_f64()
    ));
    tokio::task::spawn(async move {
        while let Some(event) = handler.next().await {
            if event.is_err() {
                break;
            }
        }
    });

    let result: Result<SessionOutcome, String> = async {
        log_flow(&format!("  → 打开发帖入口 {COMPOSE_URL} …"));
        let page = browser
            .new_page(COMPOSE_URL)
            .await
            .map_err(|error| format!("open {COMPOSE_URL}: {error}"))?;
        log_flow(&format!(
            "  ✓ 页面已加载（{:.1}s），等待发帖框…",
            flow_start.elapsed().as_secs_f64()
        ));
        let timeout = cdp_timeout();
        // 探针即使等不到发帖框也要抓现场：登录墙、报错页、改版后的 DOM 都在磁盘上可查，
        // 否则「超时」只是一个没有证据的结论，下一轮还是靠猜。
        if let Err(error) = wait_for_composer(&page, timeout, opts.headed).await {
            if !opts.probe {
                return Err(error);
            }
            let dir = probe_dir();
            let mut summary = vec![format!("等待发帖框失败：{error}")];
            summary.extend(dump_debug(&page, timeout, &dir).await);
            let _ = std::fs::write(dir.join("summary.txt"), summary.join("\n"));
            return Ok(SessionOutcome::Probed { dir, summary });
        }
        log_flow(&format!(
            "  ✓ 发帖框已就绪（{:.1}s）",
            flow_start.elapsed().as_secs_f64()
        ));
        if opts.probe {
            let dir = probe_dir();
            let summary = dump_debug(&page, timeout, &dir).await;
            return Ok(SessionOutcome::Probed { dir, summary });
        }
        // 2026-12 新版 X：/compose/post 是「弹窗 + 背后内联发帖框」两层，程序填的是内联那个，
        // 弹窗却是空的（它自己的 Post 一直禁用）。先关掉弹窗，只留内联发帖框，
        // 后面的 textarea / file input / Post 按钮才都指向同一个框；关不掉就停下保留现场。
        log_flow("  → 关闭自动弹出的发帖弹窗…");
        let staged = if dismiss_compose_dialog(&page, timeout).await {
            let bodies = spawn_create_tweet_collector(&page).await;
            upload_in_page(&page, plan, timeout, &bodies).await
        } else {
            dialog_stuck_staged()
        };
        if !staged.confirmed() {
            hold_open(&staged, opts.headed);
        }
        Ok(SessionOutcome::Uploaded(staged))
    }
    .await;

    // 优雅关闭：Browser.close 让 Chrome 把 cookie/偏好写盘，再等进程退出。
    if tokio::time::timeout(Duration::from_secs(10), browser.close())
        .await
        .is_ok()
    {
        let _ = tokio::time::timeout(Duration::from_secs(5), browser.wait()).await;
        log_flow(&format!(
            "  ✓ 浏览器已关闭（总耗时 {:.1}s）",
            flow_start.elapsed().as_secs_f64()
        ));
    } else {
        log_flow(&format!(
            "  ⚠ 关闭浏览器超时（总耗时 {:.1}s）",
            flow_start.elapsed().as_secs_f64()
        ));
    }
    result
}

/// 没有确认发布时把窗口留给人核对（不等的话 drop 浏览器会掐掉正在传的视频）。
///
/// headless 下没有窗口可留，直接关闭并提示用 `--headed` 重跑核对现场。
fn hold_open(staged: &Staged, headed: bool) {
    for note in &staged.notes {
        eprintln!("ℹ {note}");
    }
    if !headed {
        eprintln!("ℹ 浏览器为 headless 模式，已关闭；可用 --headed 重跑核对页面状态。");
        return;
    }
    eprintln!("▶ 浏览器保持打开：请核对页面上的状态，按回车退出（回车会关掉浏览器）。");
    let mut line = String::new();
    let _ = std::io::stdin().read_line(&mut line);
    if line.is_empty()
        && let Some(secs) = hold_secs()
    {
        std::thread::sleep(Duration::from_secs(secs));
    }
}

// ── 页面状态与登录等待 ───────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
struct PageState {
    url: String,
    editor: bool,
    login: bool,
}

fn parse_page_state(raw: &str) -> Option<PageState> {
    serde_json::from_str::<PageState>(raw).ok()
}

fn page_state_js() -> &'static str {
    r#"(() => {
  const visible = (el) => !!el && el.getClientRects().length > 0;
  const editor = document.querySelector('textarea[aria-label^="What"]') || document.querySelector('[data-testid="tweetTextarea_0"]');
  const loginBox = document.querySelector('input[autocomplete="username"], input[name="username_or_email"], input[name="text"], input[type="password"], [data-testid="loginButton"], [data-testid="LoginForm_Login_Button"]');
  return JSON.stringify({ url: location.href, editor: visible(editor), login: visible(loginBox) });
})()"#
}

/// 纯函数：这个 URL 是不是 X 的登录/注册/验证流程页。
///
/// X 2026-12 实测的入口是 `x.com/i/jf/onboarding/web?...&mode=login`，后续密码 / 验证码
/// 也都是 `x.com/i/flow/...` 下的 SPA 步骤：这些 URL 一律算「还在登录」，绝不能导航走。
fn is_login_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    lower.contains("x.com/login")
        || lower.contains("x.com/i/flow/")
        || lower.contains("x.com/i/jf/")
        || lower.contains("x.com/account/")
        || lower.contains("twitter.com/login")
        || lower.contains("twitter.com/i/flow/")
        || lower.contains("accounts.google.com")
        || lower.contains("mode=login")
}

/// 纯函数：这个 URL 是不是 X 本站（登录完成后通常落到 /home）。
fn is_x_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    for host in [
        "https://x.com",
        "https://twitter.com",
        "https://mobile.twitter.com",
    ] {
        if lower == host
            || lower
                .strip_prefix(host)
                .is_some_and(|rest| rest.starts_with(['/', '?', '#']))
        {
            return true;
        }
    }
    false
}

/// 纯函数：明确「已经登录完、落在首页」的 URL。
///
/// 只有首页才允许程序主动重新打开发帖入口；登录流程里的任何中间页（邮箱→密码→验证码）
/// 都不导航，否则会把人正在输入的验证码步骤打回第一步，表现成「一直往回跳」。
fn is_home_url(url: &str) -> bool {
    if !is_x_url(url) {
        return false;
    }
    let lower = url.to_ascii_lowercase();
    for host in [
        "https://x.com",
        "https://twitter.com",
        "https://mobile.twitter.com",
    ] {
        if let Some(rest) = lower.strip_prefix(host) {
            let path = rest.split(['?', '#']).next().unwrap_or("");
            return path.is_empty() || path == "/" || path == "/home" || path.starts_with("/home/");
        }
    }
    false
}

/// 弹窗未能关闭时的早退事实：没填写、没点击、没发布，回执停在 `PackageReady`。
fn dialog_stuck_staged() -> Staged {
    Staged {
        problems: vec!["dialog"],
        notes: vec![
            "新版 X 发帖弹窗未能关闭（Close 与合成 Esc 都无效）：未填写、未点击、未发布；请用 --probe 重新定位或人工关闭弹窗后重跑".to_owned(),
        ],
        ..Staged::default()
    }
}

/// 关掉新版 X 在 `/compose/post` 自动弹出的发帖弹窗（只留背后的内联发帖框）。
///
/// 先点弹窗自带的 Close 按钮并等待；仍存在再派发合成 Esc 并等待。返回 `true` 表示当前没有
/// 弹窗（从未出现、已关闭，或检测调用本身 CDP 软失败按未检测到处理）；两轮后弹窗仍在返回
/// `false`，调用方据此停下并保留现场。
async fn dismiss_compose_dialog(page: &Page, timeout: Duration) -> bool {
    async fn has_dialog(page: &Page, timeout: Duration) -> bool {
        evaluate(
            page,
            "!!document.querySelector('[role=\"dialog\"]')",
            timeout,
        )
        .await
        .and_then(|value| value.as_bool())
        .unwrap_or(false)
    }
    async fn wait_gone(page: &Page, timeout: Duration) -> bool {
        for _ in 0..15 {
            tokio::time::sleep(Duration::from_millis(200)).await;
            if !has_dialog(page, timeout).await {
                return true;
            }
        }
        false
    }
    // 弹窗可能比发帖框晚一点挂出来：先给最多 2 秒等它出现。
    let mut seen = false;
    for _ in 0..10 {
        if has_dialog(page, timeout).await {
            seen = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    if !seen {
        return true;
    }
    let _ = evaluate(
        page,
        r#"(() => {
  const dialog = document.querySelector('[role="dialog"]');
  if (!dialog) return true;
  const close = dialog.querySelector('[aria-label="Close"], [aria-label*="Close" i], [data-testid="app-bar-close"]');
  if (close) close.click();
  return true;
})()"#,
        timeout,
    )
    .await;
    if wait_gone(page, timeout).await {
        return true;
    }
    // 兜底：合成 Esc。
    let _ = evaluate(
        page,
        r#"(() => {
  const fire = (target) => target.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', code: 'Escape', keyCode: 27, which: 27, bubbles: true }));
  fire(document.activeElement || document.body);
  fire(document);
  return true;
})()"#,
        timeout,
    )
    .await;
    wait_gone(page, timeout).await
}

/// 等发帖框可见；若停在登录页就提示人登录并一直等（默认 180 秒，可调）。
///
/// headless 下没有窗口可给人登录：检测到登录页立即失败并提示加 `--headed`，不白等。
async fn wait_for_composer(page: &Page, timeout: Duration, headed: bool) -> Result<(), String> {
    let started = Instant::now();
    let deadline = started + Duration::from_secs(wait_secs().max(5));
    let mut last_report = Instant::now();
    let mut prompted = false;
    let mut returned_from_login = false;
    loop {
        if let Some(raw) = eval_text_as_string(evaluate(page, page_state_js(), timeout).await)
            && let Some(state) = parse_page_state(&raw)
        {
            if state.editor {
                return Ok(());
            }
            if (is_login_url(&state.url) || state.login) && !headed {
                return Err(
                    "检测到 X 登录页：headless 模式无法人工登录，请加 --headed 重新运行完成登录"
                        .to_owned(),
                );
            }
            if is_login_url(&state.url) || state.login {
                if !prompted {
                    eprintln!(
                        "▶ 检测到 X 登录页：请在打开的浏览器窗口里登录 X 账号（登录后自动继续，超时 {} 秒）",
                        wait_secs()
                    );
                    prompted = true;
                }
                returned_from_login = false;
            } else if prompted && !returned_from_login && is_home_url(&state.url) {
                // 只有明确落到 /home 才重开入口；登录/验证码中间页一律不导航。
                eprintln!("ℹ 已离开登录页，重新打开发帖入口 {COMPOSE_URL}");
                let _ = tokio::time::timeout(timeout, page.goto(COMPOSE_URL)).await;
                returned_from_login = true;
                prompted = false;
                tokio::time::sleep(Duration::from_millis(1200)).await;
                continue;
            }
            if last_report.elapsed() >= Duration::from_secs(5) {
                eprintln!(
                    "    … 等待发帖框（已 {:.0}s，url={}，editor={}，login={}）",
                    started.elapsed().as_secs_f64(),
                    state.url,
                    state.editor,
                    state.login
                );
                last_report = Instant::now();
            }
        }
        if Instant::now() >= deadline {
            return Err(format!(
                "等待 X 发帖框超时（{} 秒）：可能未登录、登录未完成或页面改版；可加 --probe 抓页面现状",
                wait_secs()
            ));
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
}

// ── 文字填写 ─────────────────────────────────────────────────────────────────

/// 一次字段写入的结论。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FieldState {
    Verified,
    Mismatch,
    Absent,
}

/// 归一化文字：统一换行、去掉零宽字符/不换行空格、去掉每行行尾空白。
///
/// Draft.js 的 `innerText` 会在块之间插换行、偶尔带零宽空格；逐字节相等会把正常写入
/// 误判成不一致。除了这些排版差异，任何其它字符差异都必须保留。
fn normalize_text(raw: &str) -> String {
    let cleaned = raw
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace(['\u{200b}', '\u{feff}'], "")
        .replace('\u{00a0}', " ");
    cleaned
        .split('\n')
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_owned()
}

/// 回读值 vs 期望值（空期望直接算通过）。
fn check_text(readback: Option<&str>, want: &str) -> FieldState {
    if want.trim().is_empty() {
        return FieldState::Verified;
    }
    match readback {
        None => FieldState::Absent,
        Some(got) if normalize_text(got) == normalize_text(want) => FieldState::Verified,
        Some(_) => FieldState::Mismatch,
    }
}

fn focus_and_select_js(selector: &str) -> String {
    format!(
        r#"(() => {{
  const el = document.querySelector({sel});
  if (!el) return 'absent';
  el.focus();
  const editable = el.isContentEditable || el.getAttribute('contenteditable') === 'true';
  try {{
    if (editable) {{
      const range = document.createRange();
      range.selectNodeContents(el);
      const sel = window.getSelection();
      sel.removeAllRanges();
      sel.addRange(range);
      return 'contenteditable';
    }}
    if (typeof el.select === 'function') el.select();
    return 'input';
  }} catch (e) {{
    return 'absent';
  }}
}})()"#,
        sel = Value::String(selector.to_owned())
    )
}

fn read_text_js(selector: &str) -> String {
    format!(
        r#"(() => {{
  const el = document.querySelector({sel});
  if (!el) return null;
  if (el.tagName === 'TEXTAREA' || el.tagName === 'INPUT') return String(el.value || '');
  return String(el.innerText || el.textContent || '');
}})()"#,
        sel = Value::String(selector.to_owned())
    )
}

fn fallback_insert_js(selector: &str, value: &str) -> String {
    format!(
        r#"(() => {{
  const el = document.querySelector({sel});
  if (!el) return '';
  const want = {payload};
  el.focus();
  if (el.tagName === 'TEXTAREA' || el.tagName === 'INPUT') {{
    el.value = want;
    el.dispatchEvent(new InputEvent('input', {{ bubbles: true, inputType: 'insertText', data: want }}));
    return String(el.value || '');
  }}
  let ok = false;
  try {{ ok = document.execCommand('insertText', false, want); }} catch (e) {{}}
  if (!ok) {{
    el.textContent = want;
    el.dispatchEvent(new InputEvent('input', {{ bubbles: true, inputType: 'insertText', data: want }}));
  }}
  return String(el.innerText || el.textContent || '');
}})()"#,
        sel = Value::String(selector.to_owned()),
        payload = Value::String(value.to_owned())
    )
}

async fn read_text(page: &Page, timeout: Duration) -> Option<String> {
    eval_text_as_string(evaluate(page, &read_text_js(TEXTAREA_SELECTOR), timeout).await)
}

/// 写文字并回读：CDP `Input.insertText`（可信输入事件）→ 读回；不一致再试
/// `execCommand('insertText')` 兜底并回读；仍不一致算 `Mismatch`。
async fn write_text(page: &Page, want: &str, timeout: Duration) -> FieldState {
    let focused =
        eval_text_as_string(evaluate(page, &focus_and_select_js(TEXTAREA_SELECTOR), timeout).await);
    if focused
        .as_deref()
        .is_none_or(|mode| mode.is_empty() || mode == "absent")
    {
        return FieldState::Absent;
    }
    let _ = tokio::time::timeout(
        timeout,
        page.execute(InsertTextParams::new(want.to_owned())),
    )
    .await;
    let first = read_text(page, timeout).await;
    if check_text(first.as_deref(), want) == FieldState::Verified {
        return FieldState::Verified;
    }
    // 兜底：重新全选 → execCommand('insertText') → 回读
    evaluate(page, &focus_and_select_js(TEXTAREA_SELECTOR), timeout).await;
    evaluate(page, &fallback_insert_js(TEXTAREA_SELECTOR, want), timeout).await;
    let second = read_text(page, timeout).await;
    check_text(second.as_deref(), want)
}

// ── 媒体注入与就绪 ───────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
struct FileInput {
    index: usize,
    testid: String,
    accept: String,
    #[serde(default)]
    multiple: bool,
    visible: bool,
}

fn parse_file_inputs(raw: &str) -> Vec<FileInput> {
    serde_json::from_str::<Vec<FileInput>>(raw).unwrap_or_default()
}

fn file_inputs_js() -> &'static str {
    r#"(() => {
  const out = [];
  Array.from(document.querySelectorAll('input[type="file"]')).forEach((el, index) => out.push({
    index: index,
    testid: el.getAttribute('data-testid') || '',
    accept: el.getAttribute('accept') || '',
    multiple: !!el.multiple,
    visible: el.getClientRects().length > 0,
  }));
  return JSON.stringify(out);
})()"#
}

fn accepts_media(input: &FileInput, kind: Option<MediaKind>) -> bool {
    let accept = input.accept.to_ascii_lowercase();
    if accept.is_empty() {
        return true;
    }
    match kind {
        Some(MediaKind::Video) => accept.contains("video"),
        Some(MediaKind::Image) => accept.contains("image"),
        None => true,
    }
}

/// 选要注入的 file input：优先 `data-testid=fileInput`，其次可见/多选，最后任意兼容项。
fn pick_file_input(inputs: &[FileInput], kind: Option<MediaKind>) -> Option<usize> {
    let testid = inputs
        .iter()
        .find(|input| input.testid == FILE_INPUT_TESTID && accepts_media(input, kind));
    let visible = inputs
        .iter()
        .find(|input| accepts_media(input, kind) && (input.visible || input.multiple));
    testid
        .or(visible)
        .or_else(|| inputs.iter().find(|input| accepts_media(input, kind)))
        .map(|input| input.index)
}

fn mark_file_input_js(index: usize) -> String {
    format!(
        r#"(() => {{
  const list = Array.from(document.querySelectorAll('input[type="file"]'));
  const el = list[{index}];
  if (!el) return '';
  el.setAttribute('data-moonpub-chosen', '1');
  return '1';
}})()"#
    )
}

async fn inject_media(page: &Page, plan: &TweetPlan, timeout: Duration) -> Result<(), String> {
    let raw = eval_text_as_string(evaluate(page, file_inputs_js(), timeout).await)
        .ok_or_else(|| "读不到页面上的 file input 候选".to_owned())?;
    let inputs = parse_file_inputs(&raw);
    let Some(index) = pick_file_input(&inputs, plan.kind) else {
        return Err(format!(
            "页面里没找到接受该媒体的 file input（候选 {} 个）；先用 --probe 看页面结构",
            inputs.len()
        ));
    };
    let marked = eval_text_as_string(evaluate(page, &mark_file_input_js(index), timeout).await);
    if marked.as_deref() != Some("1") {
        return Err("标记 file input 失败（页面可能刚重渲染）".to_owned());
    }
    set_files(page, &plan.media).await
}

async fn set_files(page: &Page, files: &[PathBuf]) -> Result<(), String> {
    let doc = page
        .execute(GetDocumentParams::builder().depth(0).pierce(true).build())
        .await
        .map_err(|error| format!("DOM.getDocument: {error}"))?;
    let root = doc.result.root.node_id;
    let query = page
        .execute(QuerySelectorParams::new(
            root,
            "input[data-moonpub-chosen='1']".to_owned(),
        ))
        .await
        .map_err(|error| format!("查询选中的 file input: {error}"))?;
    let node_id = query.result.node_id;
    if serde_json::to_value(node_id)
        .ok()
        .and_then(|value| value.as_u64())
        == Some(0)
    {
        return Err("打了标记的 file input 在 CDP DOM 里找不到".to_owned());
    }
    let absolute: Vec<String> = files
        .iter()
        .map(|path| {
            std::fs::canonicalize(path)
                .unwrap_or_else(|_| path.clone())
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    let params = SetFileInputFilesParams::builder()
        .files(absolute)
        .node_id(node_id)
        .build()
        .map_err(|error| error.to_string())?;
    page.execute(params)
        .await
        .map_err(|error| format!("setFileInputFiles: {error}"))?;
    Ok(())
}

fn media_state_js() -> &'static str {
    r#"(() => {
  const visible = (el) => !!el && el.getClientRects().length > 0;
  const scope = document.querySelector('[role="dialog"]') || document;
  // 2026-12 新版：发帖框在 <form> 里；进度条/发布按钮都限定在这个表单内找，
  // 否则会把首页轮播、订阅区的 progressbar 误当成上传进度。
  const textarea = document.querySelector('textarea[aria-label^="What"], [data-testid="tweetTextarea_0"]');
  const root = (textarea && textarea.closest('form')) || scope || document;
  const attachments = root.querySelector('[data-testid="attachments"]');
  // 新版弹窗不再有 [data-testid="attachments"]：附件预览是 <img alt="Preview of 文件名">
  const images = attachments
    ? attachments.querySelectorAll('img').length
    : root.querySelectorAll('img[alt^="Preview of "]').length;
  const videos = attachments
    ? attachments.querySelectorAll('video').length
    : root.querySelectorAll('video').length;
  const progress = root.querySelectorAll('[role="progressbar"]').length;
  const legacyButton = root.querySelector('[data-testid="tweetButton"], [data-testid="tweetButtonInline"]');
  const modernButton = root.querySelector('button[data-slot="xds-button"].bg-btn-primary');
  const button = legacyButton || modernButton;
  const disabled = !button || button.disabled === true || button.getAttribute('aria-disabled') === 'true' || !visible(button);
  const toast = Array.from(document.querySelectorAll('[data-testid="toast"], [role="alert"]')).map((el) => (el.innerText || '').trim()).filter(Boolean).join(' | ');
  return JSON.stringify({ images: images, videos: videos, progress: progress, buttonEnabled: !disabled, toast: toast });
})()"#
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
struct MediaState {
    images: usize,
    videos: usize,
    progress: usize,
    button_enabled: bool,
    #[serde(default)]
    toast: String,
}

impl MediaState {
    fn parse(raw: &str) -> Option<Self> {
        serde_json::from_str::<Self>(raw).ok()
    }

    /// 媒体上传/转码就绪：按钮可用、预览数量够；视频还要等进度条归零。
    fn media_ready(&self, expected: usize, kind: Option<MediaKind>) -> bool {
        if !self.button_enabled {
            return false;
        }
        match kind {
            None => self.progress == 0,
            // 2026-12 新版 X：图片预览齐了、按钮已可用时，表单里仍可能挂着一个无关的 progressbar
            // （与上传无关），不再拿进度条当图片就绪的门；预览数量 + 按钮可用已够判断。
            Some(MediaKind::Image) => self.images >= expected,
            Some(MediaKind::Video) => self.videos >= 1 && self.progress == 0,
        }
    }
}

async fn read_media_state(page: &Page, timeout: Duration) -> Option<MediaState> {
    let raw = eval_text_as_string(evaluate(page, media_state_js(), timeout).await)?;
    MediaState::parse(&raw)
}

const ERROR_KEYWORDS: &[&str] = &[
    "上传失败",
    "无法上传",
    "出错",
    "发生错误",
    "遇到错误",
    "错误",
    "超过",
    "过大",
    "something went wrong",
    "failed",
    "couldn't",
    "could not",
    "too large",
    "exceed",
    "limit reached",
    "daily limit",
    "not allowed",
    "duplicate",
];

/// 从 toast / alert 文本里识别报错；返回截短后的现场文本。
fn error_snippet(text: &str) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    if ERROR_KEYWORDS.iter().any(|keyword| lower.contains(keyword)) {
        Some(trimmed.chars().take(120).collect())
    } else {
        None
    }
}

async fn wait_for_media(page: &Page, plan: &TweetPlan, timeout: Duration) -> Result<(), String> {
    let started = Instant::now();
    let deadline = started + Duration::from_secs(media_wait_secs().max(5));
    let expected = plan.media.len();
    let mut last: Option<MediaState> = None;
    let mut last_status: Option<String> = None;
    let mut last_report = Instant::now() - Duration::from_secs(5);
    loop {
        if let Some(state) = read_media_state(page, timeout).await {
            if let Some(error) = error_snippet(&state.toast) {
                return Err(format!("页面报上传错误：{error}；未发布"));
            }
            if state.media_ready(expected, plan.kind) {
                return Ok(());
            }
            let status = format!(
                "图片 {}/{}，视频 {}/{}，进度条 {}，按钮{}可用",
                state.images,
                expected,
                state.videos,
                expected,
                state.progress,
                if state.button_enabled { "" } else { "不" }
            );
            if last_status.as_deref() != Some(status.as_str())
                || last_report.elapsed() >= Duration::from_secs(2)
            {
                eprintln!(
                    "    … 等待媒体上传/转码（{:.0}s）：{status}",
                    started.elapsed().as_secs_f64()
                );
                last_status = Some(status);
                last_report = Instant::now();
            }
            last = Some(state);
        }
        if Instant::now() >= deadline {
            let detail = match last {
                Some(state) => format!(
                    "progress={}, images={}, videos={}, buttonEnabled={}",
                    state.progress, state.images, state.videos, state.button_enabled
                ),
                None => "读不到页面状态".to_owned(),
            };
            return Err(format!(
                "等待媒体上传/转码超时（{} 秒）：{detail}；未发布，请到浏览器或 x.com 核对",
                media_wait_secs()
            ));
        }
        tokio::time::sleep(Duration::from_millis(350)).await;
    }
}

/// 等发帖按钮从禁用变可用（文字输入后 X 有防抖）。
async fn wait_for_button(page: &Page, timeout: Duration) -> bool {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        if let Some(state) = read_media_state(page, timeout).await
            && state.button_enabled
        {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}

// ── CreateTweet 响应截获与解析 ───────────────────────────────────────────────

/// 截获 GraphQL `CreateTweet` 的响应体。
///
/// 旧实现把 `responseReceived` 与 `loadingFinished` 放在两个独立任务里靠共享列表对账，
/// 两个事件到达间隔很短时 `loadingFinished` 先看到空列表就把响应静默漏掉，调用方只能
/// 等满 180 秒再落到 `PackageReady`。现在收到 `responseReceived` 后直接按 requestId
/// 轮询 `Network.getResponseBody`（响应未完成会报错，短间隔重试即可），不依赖事件顺序。
async fn spawn_create_tweet_collector(page: &Page) -> Arc<Mutex<Vec<String>>> {
    let bodies: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let _ = page.execute(NetworkEnable::default()).await;
    let Ok(mut stream) = page.event_listener::<EventResponseReceived>().await else {
        return bodies;
    };
    let page_for_resp = page.clone();
    let bodies_for_resp = Arc::clone(&bodies);
    tokio::spawn(async move {
        let mut seen: Vec<String> = Vec::new();
        while let Some(event) = stream.next().await {
            if !is_create_tweet_url(&event.response.url) {
                continue;
            }
            let id = event.request_id.inner().to_owned();
            if seen.contains(&id) {
                continue;
            }
            seen.push(id);
            let page = page_for_resp.clone();
            let bodies = Arc::clone(&bodies_for_resp);
            let request_id = event.request_id.clone();
            tokio::spawn(async move {
                // 响应体在 loadingFinished 之前取会失败；每 120ms 重试，最多 15 秒。
                for _ in 0..125 {
                    match page
                        .execute(GetResponseBodyParams::new(request_id.clone()))
                        .await
                    {
                        Ok(response) => {
                            if let Ok(mut guard) = bodies.lock() {
                                guard.push(response.body.clone());
                            }
                            return;
                        }
                        Err(_) => tokio::time::sleep(Duration::from_millis(120)).await,
                    }
                }
            });
        }
    });
    bodies
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PostedTweet {
    id: String,
    handle: Option<String>,
}

/// 从 `CreateTweet` 响应体解析推文 id 与 screen_name；结构不对或 id 非法返回 `None`。
fn parse_posted_tweet(body: &str) -> Option<PostedTweet> {
    let value: Value = serde_json::from_str(body).ok()?;
    let result = value.pointer("/data/create_tweet/tweet_results/result")?;
    let leaf = if result.get("rest_id").is_some() {
        result
    } else {
        result.get("tweet")?
    };
    let id = leaf.get("rest_id")?.as_str()?.trim();
    if id.is_empty() || !id.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
        return None;
    }
    let handle = leaf
        .pointer("/core/user_results/result/core/screen_name")
        .or_else(|| leaf.pointer("/core/user_results/result/legacy/screen_name"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_owned);
    Some(PostedTweet {
        id: id.to_owned(),
        handle,
    })
}

/// 从 `CreateTweet` 的错误响应里读出第一条 message（403 重复内容 / 频率限制等）。
fn parse_create_tweet_error(body: &str) -> Option<String> {
    let value: Value = serde_json::from_str(body).ok()?;
    let message = value
        .pointer("/errors/0/message")
        .and_then(Value::as_str)?
        .trim();
    if message.is_empty() {
        return None;
    }
    Some(message.chars().take(200).collect())
}

// ── 点击与发帖主流程 ─────────────────────────────────────────────────────────

async fn upload_in_page(
    page: &Page,
    plan: &TweetPlan,
    timeout: Duration,
    bodies: &Arc<Mutex<Vec<String>>>,
) -> Staged {
    let mut staged = Staged::default();

    if !plan.text.trim().is_empty() {
        eprintln!("  → 填写文字（{} 加权）…", plan.weight);
        match write_text(page, &plan.text, timeout).await {
            FieldState::Verified => {
                staged.verified.push("text");
                eprintln!("  ✓ 文字写入并回读一致");
            }
            FieldState::Absent => {
                staged.problems.push("text");
                staged.notes.push(
                    "找不到 X 发帖框（[data-testid=\"tweetTextarea_0\"]）：未填写、未发布"
                        .to_owned(),
                );
                return staged;
            }
            FieldState::Mismatch => {
                staged.problems.push("text");
                staged
                    .notes
                    .push("文字写入后回读不一致：停在发布前，未发布".to_owned());
                return staged;
            }
        }
    }

    if !plan.media.is_empty() {
        eprintln!("  → 注入 {} 个媒体文件并等待上传/转码…", plan.media.len());
        if let Err(reason) = inject_media(page, plan, timeout).await {
            staged.problems.push("media");
            staged.notes.push(format!("媒体注入失败：{reason}；未发布"));
            return staged;
        }
        match wait_for_media(page, plan, timeout).await {
            Ok(()) => {
                staged.verified.push("media");
                eprintln!("  ✓ 媒体已就绪");
            }
            Err(reason) => {
                staged.problems.push("media");
                staged.notes.push(reason);
                return staged;
            }
        }
    }

    if !wait_for_button(page, timeout).await {
        staged.problems.push("button");
        staged
            .notes
            .push("发帖按钮一直不可用（aria-disabled）：未点击、未发布".to_owned());
        return staged;
    }
    eprintln!("  ✓ 发帖按钮可用");

    let before = bodies.lock().map(|guard| guard.len()).unwrap_or(0);
    eprintln!("  → 点击发布…");
    if !click_first_visible(page, SUBMIT_SELECTORS, timeout).await {
        staged
            .notes
            .push("没找到可点击的发帖按钮：未发布".to_owned());
        return staged;
    }
    staged.publish_clicked = true;
    eprintln!(
        "  ✓ 已点击发布，等待 CreateTweet 响应（最多 {}s）…",
        post_wait_secs()
    );

    match wait_for_post_result(page, timeout, bodies, before, &mut staged).await {
        PostOutcome::Posted => eprintln!(
            "  ✓ 已收到 CreateTweet 响应：推文 id {}",
            staged.tweet_id.as_deref().unwrap_or("?")
        ),
        PostOutcome::Rejected => eprintln!("  ✗ X 拒绝了这条推文（详见回执）"),
        PostOutcome::Timeout => staged.notes.push(
            "已点发帖按钮，但没等到 CreateTweet 成功响应：请到 x.com 主页核对，勿盲目重跑"
                .to_owned(),
        ),
    }
    staged
}

enum PostOutcome {
    Posted,
    Rejected,
    Timeout,
}

async fn wait_for_post_result(
    page: &Page,
    timeout: Duration,
    bodies: &Arc<Mutex<Vec<String>>>,
    before: usize,
    staged: &mut Staged,
) -> PostOutcome {
    let started = Instant::now();
    let deadline = started + Duration::from_secs(post_wait_secs().max(5));
    let mut next_toast_check = Instant::now();
    let mut last_report = Instant::now();
    loop {
        let snapshot = bodies.lock().map(|guard| guard.clone()).unwrap_or_default();
        for body in snapshot.iter().skip(before) {
            if let Some(posted) = parse_posted_tweet(body) {
                staged.tweet_id = Some(posted.id);
                staged.handle = posted.handle;
                return PostOutcome::Posted;
            }
            if let Some(error) = parse_create_tweet_error(body) {
                staged.notes.push(format!("X 拒绝了这条推文：{error}"));
                return PostOutcome::Rejected;
            }
        }
        if Instant::now() >= next_toast_check {
            next_toast_check = Instant::now() + Duration::from_millis(500);
            if let Some(state) = read_media_state(page, timeout).await
                && let Some(error) = error_snippet(&state.toast)
            {
                staged.notes.push(format!("X 页面报错：{error}"));
                return PostOutcome::Rejected;
            }
        }
        if Instant::now() >= deadline {
            return PostOutcome::Timeout;
        }
        if last_report.elapsed() >= Duration::from_secs(5) {
            eprintln!(
                "    … 等待 CreateTweet 响应（已 {:.0}s）…",
                started.elapsed().as_secs_f64()
            );
            last_report = Instant::now();
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
}

/// 结构优先的 trusted 点击：取第一个可见且未禁用的命中，按视口坐标点（CDP 鼠标事件）。
async fn click_first_visible(page: &Page, selectors: &[&str], timeout: Duration) -> bool {
    let script = format!(
        r#"(() => {{
  const sels = {selectors};
  const disabled = (el) => el.disabled === true || el.hasAttribute('disabled') || el.getAttribute('aria-disabled') === 'true';
  for (const sel of sels) {{
    for (const el of document.querySelectorAll(sel)) {{
      if (el.getClientRects().length === 0) continue;
      if (disabled(el)) continue;
      try {{ el.scrollIntoView({{ block: 'center', inline: 'center' }}); }} catch (e) {{}}
      const r = el.getBoundingClientRect();
      if (r.width === 0 || r.height === 0) continue;
      return JSON.stringify({{ x: r.x + r.width / 2, y: r.y + r.height / 2 }});
    }}
  }}
  return '';
}})()"#,
        selectors = Value::Array(
            selectors
                .iter()
                .map(|selector| Value::String((*selector).to_owned()))
                .collect()
        )
    );
    let Some(value) = evaluate(page, &script, timeout).await else {
        return false;
    };
    let Some(point) = value
        .as_str()
        .and_then(|text| serde_json::from_str::<Value>(text).ok())
    else {
        return false;
    };
    let (Some(x), Some(y)) = (
        point.get("x").and_then(Value::as_f64),
        point.get("y").and_then(Value::as_f64),
    ) else {
        return false;
    };
    page.click(Point::new(x, y)).await.is_ok()
}

// ── 探针与通用小工具 ─────────────────────────────────────────────────────────

async fn evaluate(page: &Page, script: &str, within: Duration) -> Option<Value> {
    let result = tokio::time::timeout(within, page.evaluate(script))
        .await
        .ok()?;
    result.ok()?.value().cloned()
}

fn eval_text_as_string(value: Option<Value>) -> Option<String> {
    value.and_then(|value| value.as_str().map(str::to_owned))
}

async fn page_url(page: &Page, timeout: Duration) -> Option<String> {
    match tokio::time::timeout(timeout, page.url()).await {
        Ok(Ok(url)) => url,
        _ => None,
    }
}

fn probe_dump_js() -> &'static str {
    r#"(() => {
  const out = [];
  const sel = 'input,textarea,button,a,[contenteditable="true"],[role="button"],[role="textbox"],[role="progressbar"],[role="alert"]';
  for (const el of document.querySelectorAll(sel)) {
    const rect = el.getBoundingClientRect();
    if (rect.width === 0 && rect.height === 0) continue;
    out.push({
      tag: el.tagName.toLowerCase(),
      testid: el.getAttribute('data-testid') || '',
      id: el.id || '',
      type: el.getAttribute('type') || '',
      accept: el.getAttribute('accept') || '',
      aria: el.getAttribute('aria-label') || '',
      label: (el.innerText || '').trim().replace(/\s+/g, ' ').slice(0, 80),
      ce: el.getAttribute('contenteditable') || '',
      disabled: el.disabled === true || el.getAttribute('aria-disabled') === 'true',
    });
  }
  return JSON.stringify({ url: location.href, count: out.length, items: out });
})()"#
}

/// 把页面当前状态落盘（截图 + 候选 file input + 可见控件 + 正文）。失败只是少一份证据。
async fn dump_debug(page: &Page, timeout: Duration, dir: &Path) -> Vec<String> {
    let _ = std::fs::create_dir_all(dir);
    let mut summary = Vec::new();
    if let Some(url) = page_url(page, timeout).await {
        summary.push(format!("url={url}"));
    }
    let params = chromiumoxide::page::ScreenshotParams::builder()
        .full_page(false)
        .build();
    let shot = tokio::time::timeout(
        Duration::from_secs(15),
        page.save_screenshot(params, dir.join("probe.png")),
    )
    .await;
    summary.push(format!(
        "shot={}",
        if shot.map(|result| result.is_ok()).unwrap_or(false) {
            "probe.png"
        } else {
            "failed"
        }
    ));
    if let Some(raw) = eval_text_as_string(evaluate(page, file_inputs_js(), timeout).await) {
        let _ = std::fs::write(dir.join("candidates.json"), &raw);
        summary.push(format!("candidates={} bytes", raw.len()));
    }
    if let Some(raw) = eval_text_as_string(evaluate(page, probe_dump_js(), timeout).await) {
        let _ = std::fs::write(dir.join("dom.json"), &raw);
        summary.push(format!("dom={} bytes", raw.len()));
    }
    if let Some(text) =
        eval_text_as_string(evaluate(page, "document.body.innerText.slice(0, 8000)", timeout).await)
    {
        let _ = std::fs::write(dir.join("body.txt"), &text);
        summary.push(format!("body={} chars", text.chars().count()));
    }
    let _ = std::fs::write(dir.join("summary.txt"), summary.join("\n"));
    summary
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(list: &[&str]) -> Vec<PathBuf> {
        list.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn weighted_len_counts_cjk_as_two_and_latin_as_one() {
        assert_eq!(weighted_len("hello"), 5);
        assert_eq!(weighted_len("你好"), 4);
        assert_eq!(weighted_len("AI编程"), 6);
        assert_eq!(weighted_len(""), 0);
        // emoji 走默认权重 2
        assert_eq!(weighted_len("😀"), 2);
    }

    #[test]
    fn weighted_len_collapses_urls_to_tco_length() {
        let url = "https://example.com/a/very/long/path?with=query";
        assert_eq!(weighted_len(url), URL_WEIGHT);
        assert_eq!(weighted_len("见 "), 3);
        assert_eq!(
            weighted_len(&format!("看 {url} 好")),
            1 + 1 + 1 + URL_WEIGHT + 1 + 1 + 1
        );
        // 两个链接各自按 23 计
        assert_eq!(
            weighted_len("https://a.example https://b.example"),
            URL_WEIGHT * 2 + 1
        );
    }

    #[test]
    fn char_weight_keeps_symbol_ranges_at_one_and_default_two() {
        assert_eq!(char_weight('a'), 1);
        assert_eq!(char_weight('é'), 1);
        assert_eq!(char_weight('\u{2000}'), 1);
        assert_eq!(char_weight('中'), 2);
        assert_eq!(char_weight('あ'), 2);
        assert_eq!(char_weight('😀'), 2);
    }

    #[test]
    fn build_plan_rejects_empty_overweight_and_bad_media() {
        assert!(build_plan(&[], "").is_err());
        let long = "字".repeat(MAX_TWEET_WEIGHT / 2 + 1);
        let err = build_plan(&[], &long).unwrap_err();
        assert!(err.contains("加权上限"), "{err}");
        let ok = "字".repeat(MAX_TWEET_WEIGHT / 2);
        assert_eq!(
            build_plan(&[], &ok).unwrap().weight,
            MAX_TWEET_WEIGHT,
            "恰好 280 加权应通过"
        );

        let err = build_plan(&paths(&["a.txt"]), "hi").unwrap_err();
        assert!(err.contains("不支持的媒体类型"), "{err}");

        let err = build_plan(&paths(&["a.mp4", "b.png"]), "hi").unwrap_err();
        assert!(err.contains("混放"), "{err}");

        let err = build_plan(&paths(&["a.mp4", "b.mp4"]), "hi").unwrap_err();
        assert!(err.contains("只能放 1 个视频"), "{err}");

        let five = paths(&["1.png", "2.png", "3.png", "4.png", "5.png"]);
        let err = build_plan(&five, "hi").unwrap_err();
        assert!(err.contains("最多 4 个媒体"), "{err}");
    }

    #[test]
    fn build_plan_accepts_images_and_single_video_with_kind() {
        let plan = build_plan(&paths(&["a.png", "b.JPG", "c.webp"]), "你好 \n").unwrap();
        assert_eq!(plan.kind, Some(MediaKind::Image));
        assert_eq!(plan.media.len(), 3);
        assert_eq!(plan.text, "你好");
        assert_eq!(plan.weight, 4);

        let video = build_plan(&paths(&["clip.MOV"]), "hi").unwrap();
        assert_eq!(video.kind, Some(MediaKind::Video));
        assert_eq!(video.weight, 2);

        // 纯媒体（无文字）合法
        let media_only = build_plan(&paths(&["a.gif"]), "").unwrap();
        assert_eq!(media_only.kind, Some(MediaKind::Image));
        assert!(media_only.text.is_empty());
    }

    #[test]
    fn media_kind_maps_supported_extensions_and_rejects_others() {
        assert_eq!(media_kind(Path::new("x.jpg")), Some(MediaKind::Image));
        assert_eq!(media_kind(Path::new("x.JPEG")), Some(MediaKind::Image));
        assert_eq!(media_kind(Path::new("x.png")), Some(MediaKind::Image));
        assert_eq!(media_kind(Path::new("x.webp")), Some(MediaKind::Image));
        assert_eq!(media_kind(Path::new("x.gif")), Some(MediaKind::Image));
        assert_eq!(media_kind(Path::new("x.mp4")), Some(MediaKind::Video));
        assert_eq!(media_kind(Path::new("x.mov")), Some(MediaKind::Video));
        assert_eq!(media_kind(Path::new("x.m4v")), Some(MediaKind::Video));
        assert_eq!(media_kind(Path::new("x.webm")), Some(MediaKind::Video));
        assert_eq!(media_kind(Path::new("x.txt")), None);
        assert_eq!(media_kind(Path::new("noext")), None);
    }

    #[test]
    fn parse_positive_u64_treats_zero_negative_and_garbage_as_unset() {
        assert_eq!(parse_positive_u64(" 15 "), Some(15));
        assert_eq!(parse_positive_u64("0"), None);
        assert_eq!(parse_positive_u64("-3"), None);
        assert_eq!(parse_positive_u64("abc"), None);
        assert_eq!(parse_positive_u64(""), None);
    }

    #[test]
    fn profile_dir_is_a_dedicated_twitter_profile() {
        let dir = profile_dir_under("/Users/x");
        assert_eq!(
            dir,
            PathBuf::from("/Users/x/.config/moonpub/twitter-chrome-profile")
        );
        assert_ne!(PROFILE_DIR_NAME, "chrome-profile");
        assert_ne!(PROFILE_DIR_NAME, "youtube-chrome-profile");
    }

    #[test]
    fn login_urls_are_recognized_and_home_is_not() {
        for url in [
            "https://x.com/login",
            "https://x.com/i/flow/login?redirect_after_login=%2Fcompose%2Fpost",
            "https://x.com/i/flow/single_sign_in",
            "https://x.com/i/jf/onboarding/web?redirect_after_login=%2Fcompose%2Fpost&mode=login",
            "https://x.com/i/flow/password",
            "https://x.com/i/flow/login?variant=2fa",
            "https://twitter.com/login",
            "https://accounts.google.com/o/oauth2/v2/auth",
        ] {
            assert!(is_login_url(url), "{url}");
        }
        for url in [
            "https://x.com/home",
            "https://x.com/compose/post",
            "https://x.com/example/status/1",
        ] {
            assert!(!is_login_url(url), "{url}");
        }
        assert!(is_x_url("https://x.com/home"));
        assert!(!is_x_url("https://example.com/x.com/home"));
        for url in [
            "https://x.com/",
            "https://x.com",
            "https://x.com/home",
            "https://x.com/home?lang=zh",
            "https://twitter.com/home",
        ] {
            assert!(is_home_url(url), "{url}");
        }
        for url in [
            "https://x.com/i/jf/onboarding/web?mode=login",
            "https://x.com/i/flow/password",
            "https://x.com/compose/post",
            "https://x.com/i/flow/login?variant=2fa",
            "https://example.com/home",
        ] {
            assert!(!is_home_url(url), "{url}");
        }
    }

    #[test]
    fn parse_page_state_reads_editor_login_and_url() {
        let state =
            parse_page_state(r#"{"url":"https://x.com/compose/post","editor":true,"login":false}"#)
                .unwrap();
        assert_eq!(
            state,
            PageState {
                url: "https://x.com/compose/post".to_owned(),
                editor: true,
                login: false
            }
        );
        assert!(parse_page_state("not json").is_none());
    }

    #[test]
    fn pick_file_input_prefers_twitter_file_input_testid_and_kind_match() {
        let inputs = vec![
            FileInput {
                index: 0,
                testid: "other".to_owned(),
                accept: "image/*".to_owned(),
                multiple: false,
                visible: true,
            },
            FileInput {
                index: 1,
                testid: FILE_INPUT_TESTID.to_owned(),
                accept: "image/jpeg,image/png,video/mp4".to_owned(),
                multiple: true,
                visible: false,
            },
        ];
        assert_eq!(pick_file_input(&inputs, Some(MediaKind::Video)), Some(1));
        assert_eq!(pick_file_input(&inputs, Some(MediaKind::Image)), Some(1));

        // 没有 testid 时退到可见候选；accept 不兼容的一律不选
        let only_image = vec![FileInput {
            index: 3,
            testid: String::new(),
            accept: "image/*".to_owned(),
            multiple: false,
            visible: true,
        }];
        assert_eq!(pick_file_input(&only_image, Some(MediaKind::Video)), None);
        assert_eq!(
            pick_file_input(&only_image, Some(MediaKind::Image)),
            Some(3)
        );
        // accept 为空视为不限类型
        let bare = vec![FileInput {
            index: 4,
            testid: String::new(),
            accept: String::new(),
            multiple: false,
            visible: false,
        }];
        assert_eq!(pick_file_input(&bare, Some(MediaKind::Video)), Some(4));
    }

    #[test]
    fn normalize_text_hides_layout_noise_but_keeps_real_differences() {
        assert_eq!(normalize_text("ab\r\ncd"), "ab\ncd");
        assert_eq!(normalize_text("ab \ncd\t\n"), "ab\ncd");
        assert_eq!(normalize_text("\u{200b}你好\u{feff}"), "你好");
        assert_eq!(normalize_text("a\u{00a0}b"), "a b");
        assert_ne!(normalize_text("你好"), normalize_text("你 好"));
    }

    #[test]
    fn check_text_treats_only_normalized_equality_as_verified() {
        assert_eq!(
            check_text(Some("你好\n世界"), "你好\n世界"),
            FieldState::Verified
        );
        assert_eq!(
            check_text(Some("你好\n世界\n"), "你好\n世界 \n"),
            FieldState::Verified
        );
        assert_eq!(check_text(Some("你好"), "你 好"), FieldState::Mismatch);
        assert_eq!(check_text(None, "你好"), FieldState::Absent);
        assert_eq!(check_text(None, "  "), FieldState::Verified);
    }

    #[test]
    fn parse_posted_tweet_reads_rest_id_and_handle() {
        let body = r#"{
          "data": {
            "create_tweet": {
              "tweet_results": {
                "result": {
                  "rest_id": "1869999999999999999",
                  "core": { "user_results": { "result": { "core": { "screen_name": "example" } } } }
                }
              }
            }
          }
        }"#;
        assert_eq!(
            parse_posted_tweet(body),
            Some(PostedTweet {
                id: "1869999999999999999".to_owned(),
                handle: Some("example".to_owned())
            })
        );

        // legacy.screen_name 也行；没有 screen_name 时 handle 为 None
        let legacy = r#"{"data":{"create_tweet":{"tweet_results":{"result":{"rest_id":"123","core":{"user_results":{"result":{"legacy":{"screen_name":"old"}}}}}}}}}"#;
        assert_eq!(
            parse_posted_tweet(legacy).and_then(|tweet| tweet.handle),
            Some("old".to_owned())
        );
        let no_handle =
            r#"{"data":{"create_tweet":{"tweet_results":{"result":{"rest_id":"456"}}}}}"#;
        assert_eq!(
            parse_posted_tweet(no_handle),
            Some(PostedTweet {
                id: "456".to_owned(),
                handle: None
            })
        );

        // 结构不对 / id 非法 / 非 JSON 都返回 None
        assert!(
            parse_posted_tweet(r#"{"data":{"create_tweet":{"tweet_results":{"result":{}}}}}"#)
                .is_none()
        );
        assert!(
            parse_posted_tweet(
                r#"{"data":{"create_tweet":{"tweet_results":{"result":{"rest_id":"a/b"}}}}}"#
            )
            .is_none()
        );
        assert!(parse_posted_tweet("oops").is_none());
    }

    #[test]
    fn parse_posted_tweet_accepts_nested_tweet_wrapper() {
        let body = r#"{"data":{"create_tweet":{"tweet_results":{"result":{"tweet":{"rest_id":"789","core":{"user_results":{"result":{"core":{"screen_name":"wrapped"}}}}}}}}}}"#;
        assert_eq!(
            parse_posted_tweet(body),
            Some(PostedTweet {
                id: "789".to_owned(),
                handle: Some("wrapped".to_owned())
            })
        );
    }

    #[test]
    fn parse_create_tweet_error_reads_first_message() {
        let body = r#"{"errors":[{"message":"You are not allowed to create a Tweet with duplicate content.","code":187}]}"#;
        assert_eq!(
            parse_create_tweet_error(body),
            Some("You are not allowed to create a Tweet with duplicate content.".to_owned())
        );
        assert!(parse_create_tweet_error(r#"{"data":{"create_tweet":{}}}"#).is_none());
        assert!(parse_create_tweet_error(r#"{"errors":[{"message":"  "}]}"#).is_none());
        assert!(parse_create_tweet_error("not json").is_none());
    }

    #[test]
    fn create_tweet_url_is_recognized() {
        assert!(is_create_tweet_url(
            "https://x.com/i/api/graphql/abc123/CreateTweet?variables=%7B%7D"
        ));
        assert!(is_create_tweet_url(
            "https://twitter.com/i/api/graphql/abc123/CreateTweet"
        ));
        assert!(!is_create_tweet_url(
            "https://x.com/i/api/graphql/abc123/GetHomeTimeline"
        ));
        assert!(!is_create_tweet_url("https://x.com/compose/post"));
    }

    #[test]
    fn media_state_ready_gates_each_media_kind() {
        let parse = |raw: &str| MediaState::parse(raw).unwrap();
        let state = |images: usize, videos: usize, progress: usize, button_enabled: bool| {
            parse(&format!(
                r#"{{"images":{images},"videos":{videos},"progress":{progress},"buttonEnabled":{button_enabled},"toast":""}}"#
            ))
        };

        // 图片：按钮可用 + 预览数量达标即就绪，残留 progressbar 不挡（2026-12 新版关键改动）
        assert!(state(2, 0, 0, true).media_ready(2, Some(MediaKind::Image)));
        assert!(state(2, 0, 1, true).media_ready(2, Some(MediaKind::Image)));
        assert!(!state(2, 0, 1, true).media_ready(3, Some(MediaKind::Image)));
        assert!(!state(2, 0, 0, false).media_ready(2, Some(MediaKind::Image)));

        // 视频：视频预览 ≥1 + 按钮可用 + progressbar 归零，缺一不可
        assert!(state(0, 1, 0, true).media_ready(1, Some(MediaKind::Video)));
        assert!(!state(0, 1, 1, true).media_ready(1, Some(MediaKind::Video)));
        assert!(!state(0, 0, 0, true).media_ready(1, Some(MediaKind::Video)));

        // 纯文本：按钮可用 + progressbar 归零
        assert!(!state(0, 0, 1, true).media_ready(0, None));
        assert!(state(0, 0, 0, true).media_ready(0, None));

        // toast 缺省字段容错
        assert!(
            MediaState::parse(r#"{"images":0,"videos":0,"progress":0,"buttonEnabled":true}"#)
                .is_some()
        );
        assert!(MediaState::parse("nope").is_none());
    }

    #[test]
    fn error_snippet_only_flags_error_like_toast_text() {
        assert_eq!(
            error_snippet(" 上传失败：文件过大 "),
            Some("上传失败：文件过大".to_owned())
        );
        assert!(error_snippet("Something went wrong. Try again").is_some());
        assert!(error_snippet("你的推文已发送").is_none());
        assert!(error_snippet("   ").is_none());
        let long = "错误".repeat(200);
        assert_eq!(error_snippet(&long).unwrap().chars().count(), 120);
    }

    #[test]
    fn staged_confirmed_requires_click_id_and_no_problems() {
        let mut staged = Staged::default();
        assert!(!staged.confirmed());
        staged.publish_clicked = true;
        assert!(!staged.confirmed(), "没 id 不算");
        staged.tweet_id = Some("123".to_owned());
        assert!(staged.confirmed());
        staged.problems.push("text");
        assert!(!staged.confirmed(), "字段有问题不算");
    }

    #[test]
    fn staged_url_uses_handle_when_known_and_i_status_otherwise() {
        let mut staged = Staged {
            tweet_id: Some("123".to_owned()),
            handle: Some("example".to_owned()),
            ..Staged::default()
        };
        assert_eq!(
            staged.url().as_deref(),
            Some("https://x.com/example/status/123")
        );
        staged.handle = None;
        assert_eq!(staged.url().as_deref(), Some("https://x.com/i/status/123"));
        staged.tweet_id = None;
        assert_eq!(staged.url(), None);
    }

    #[test]
    fn receipt_maps_confirmed_to_published_and_unconfirmed_to_package_ready() {
        let done = Staged {
            tweet_id: Some("123".to_owned()),
            handle: Some("example".to_owned()),
            verified: vec!["text", "media"],
            publish_clicked: true,
            ..Staged::default()
        };
        let receipt = receipt_from(&done);
        assert_eq!(receipt.execution, Execution::Published);
        assert!(receipt.published());
        assert_eq!(
            receipt.url.as_deref(),
            Some("https://x.com/example/status/123")
        );
        assert!(receipt.detail.contains("text/media"), "{}", receipt.detail);

        let held = Staged {
            problems: vec!["text"],
            notes: vec!["文字写入后回读不一致：停在发布前，未发布".to_owned()],
            ..Staged::default()
        };
        let receipt = receipt_from(&held);
        assert_eq!(receipt.execution, Execution::PackageReady);
        assert!(!receipt.published());
        assert!(receipt.detail.contains("回读不一致"), "{}", receipt.detail);
        assert!(receipt.detail.contains("text"), "{}", receipt.detail);
    }

    #[test]
    fn dry_run_builds_previewed_receipt_without_launching_browser() {
        let dir = tempfile::tempdir().unwrap();
        let media = dir.path().join("clip.mp4");
        std::fs::write(&media, b"fake").unwrap();
        let opts = TwitterPublishOptions {
            media: vec![media],
            text: Some("短文案".to_owned()),
            text_file: None,
            execute: false,
            probe: false,
            headed: false,
            ai_generated: false,
        };
        let report = run_twitter_publish(&opts).unwrap();
        assert_eq!(report.mode, "dry-run");
        assert_eq!(report.receipt.execution, Execution::Previewed);
        assert_eq!(
            report.receipt.skipped.as_ref().map(|skipped| skipped.code),
            Some(SKIP_DRY_RUN)
        );
        assert_eq!(report.plan.kind, Some(MediaKind::Video));
        let text = report.render_text();
        assert!(text.contains("模式：dry-run"), "{text}");
        assert!(text.contains("短文案"), "{text}");
    }

    #[test]
    fn dry_run_refuses_missing_media_and_resolve_text_rejects_both_sources() {
        let opts = TwitterPublishOptions {
            media: vec![PathBuf::from("/no/such/clip.mp4")],
            text: Some("hi".to_owned()),
            text_file: None,
            execute: false,
            probe: false,
            headed: false,
            ai_generated: false,
        };
        let err = run_twitter_publish(&opts).unwrap_err();
        assert!(err.contains("媒体文件不存在"), "{err}");

        let err = run_twitter_publish(&TwitterPublishOptions {
            text: Some("hi".to_owned()),
            text_file: Some(PathBuf::from("/tmp/x.txt")),
            ..TwitterPublishOptions::default()
        })
        .unwrap_err();
        assert!(err.contains("只能给一个"), "{err}");

        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("tweet.txt");
        std::fs::write(&file, "行一\n行二\n").unwrap();
        let text = resolve_text(&None, &Some(file)).unwrap();
        assert_eq!(text, "行一\n行二");
        let err = resolve_text(&None, &Some(dir.path().join("missing.txt"))).unwrap_err();
        assert!(err.contains("读取 --text-file"), "{err}");
    }

    #[test]
    fn report_render_lists_url_and_skipped_reason() {
        let report = TwitterReport {
            mode: "execute",
            plan: build_plan(&[], "你好").unwrap(),
            copy_risk_high: Vec::new(),
            ai_generated: false,
            receipt: PublishReceipt {
                platform: PLATFORM,
                execution: Execution::Published,
                url: Some("https://x.com/example/status/9".to_owned()),
                skipped: None,
                detail: "已通过 X 页面发布".to_owned(),
            },
        };
        let text = report.render_text();
        assert!(text.contains("模式：execute"), "{text}");
        assert!(text.contains("published"), "{text}");
        assert!(text.contains("https://x.com/example/status/9"), "{text}");
        assert!(text.contains("（无）"), "{text}");
    }

    #[test]
    fn scan_tweet_copy_risk_keeps_only_high_levels_and_dedupes() {
        let findings = scan_tweet_copy_risk("行业第一品牌，最好的季节，行业第一品牌");
        assert_eq!(
            findings,
            vec![TweetCopyRiskFinding {
                word: "第一".to_owned(),
                origin: "text".to_owned(),
            }]
        );
        assert!(tweet_copy_risk_refusal(&findings).is_some());
        assert!(tweet_copy_risk_warning(&findings).contains("第一@text"));

        let notice_only = scan_tweet_copy_risk("最好的季节，最大的收获");
        assert!(notice_only.is_empty(), "{notice_only:?}");
        assert!(tweet_copy_risk_refusal(&notice_only).is_none());
    }

    #[test]
    fn dry_run_reports_copy_risk_high_and_warns_without_refusing() {
        let opts = TwitterPublishOptions {
            text: Some("行业第一的选择".to_owned()),
            ..TwitterPublishOptions::default()
        };
        let report = run_twitter_publish(&opts).unwrap();
        assert_eq!(report.mode, "dry-run");
        assert_eq!(
            report.copy_risk_high,
            vec![TweetCopyRiskFinding {
                word: "第一".to_owned(),
                origin: "text".to_owned(),
            }]
        );
        let text = report.render_text();
        assert!(text.contains("广告法高危词"), "{text}");
        assert!(text.contains("第一@text"), "{text}");
        let json = serde_json::to_value(&report).unwrap();
        assert_eq!(json["copy_risk_high"][0]["word"], "第一");
        assert_eq!(json["copy_risk_high"][0]["origin"], "text");
    }

    #[test]
    fn execute_refuses_high_risk_text_before_opening_browser() {
        let opts = TwitterPublishOptions {
            text: Some("行业第一的选择".to_owned()),
            execute: true,
            ..TwitterPublishOptions::default()
        };
        let err = run_twitter_publish(&opts).unwrap_err();
        assert!(err.contains("广告法高危词"), "{err}");
        assert!(err.contains("第一@text"), "{err}");
    }

    #[test]
    fn dry_run_ai_declaration_warns_and_carries_field() {
        let opts = TwitterPublishOptions {
            text: Some("简短文案".to_owned()),
            ai_generated: true,
            ..TwitterPublishOptions::default()
        };
        let report = run_twitter_publish(&opts).unwrap();
        assert_eq!(report.mode, "dry-run");
        assert!(report.ai_generated);
        let text = report.render_text();
        assert!(text.contains("ai_generated: true"), "{text}");
        assert!(text.contains("AI 生成"), "{text}");
        let json = serde_json::to_value(&report).unwrap();
        assert_eq!(json["ai_generated"], true);
    }

    #[test]
    fn execute_refuses_ai_declaration_before_high_risk_copy_risk() {
        let opts = TwitterPublishOptions {
            text: Some("行业第一的选择".to_owned()),
            execute: true,
            ai_generated: true,
            ..TwitterPublishOptions::default()
        };
        let err = run_twitter_publish(&opts).unwrap_err();
        assert!(err.contains("ai_generated: true"), "{err}");
        assert!(err.contains("AI 生成"), "{err}");
        assert!(
            !err.contains("广告法高危词"),
            "AI refusal must precede the copy-risk refusal: {err}"
        );
    }
}
