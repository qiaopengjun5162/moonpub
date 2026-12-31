//! 小红书图文笔记自动化发布（本地、低频、只发自己的真实内容）。
//!
//! 这个模块刻意与微信自动化隔离：
//! - 独立 Chrome profile / cookie（`~/.config/moonpub/xhs-chrome-profile`），
//!   不复用、不污染 `cdp.rs` 的微信登录态；
//! - 只接受 `moonpub-photo-article` 的合规包（有 `compliance.json`、
//!   `overall_passed: true`、每篇 `checks.json` 通过），不会发布任意路径；
//! - 一次只发一篇（默认）或显式 `--all`，篇间强制冷却，不模拟任何互动；
//! - 全程本机 CDP，不上传登录态、不走第三方服务。
//!
//! 拟人化交互（降低「一眼假」的机器特征，不做反风控对抗）：
//! - 中文走 CDP `Input.insertText` 分批上屏——`type_str` 逐字查 US 键盘布局，
//!   中文字符会直接失败，这是真机发布必然踩到的硬 bug；
//! - 输入按词组分批、随机节奏，标点后停顿更久；点击前鼠标分步缓动到目标；
//! - 步骤间插入随机「思考」停顿；注入脚本隐藏 `navigator.webdriver`。
//!
//! 这些都是让事件流更接近真人，**不等于**能通过专业风控、也不改变平台规则。
//!
//! 平台风险由操作者自行承担：小红书 2026-03 治理公告把「脚本代替真人操作」
//! 列为违规。这里把自动化的攻击面压到最小（只发图文、低频、无互动），
//! 但**不能把它说成合规**，且真机页面选择器尚未实测。命令帮助与每次运行
//! 输出都会再次提示这一点。

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chromiumoxide::browser::Browser;
use chromiumoxide::cdp::browser_protocol::dom::{
    GetDocumentParams, QuerySelectorParams, SetFileInputFilesParams,
};
use chromiumoxide::cdp::browser_protocol::input::{DispatchKeyEventParams, InsertTextParams};
use chromiumoxide::cdp::browser_protocol::inspector::EventTargetCrashed;
use chromiumoxide::cdp::browser_protocol::log::{EnableParams as LogEnableParams, EventEntryAdded};
use chromiumoxide::cdp::browser_protocol::network::Cookie;
use chromiumoxide::cdp::browser_protocol::page::{EventFrameDetached, EventFrameNavigated};
use chromiumoxide::cdp::js_protocol::runtime::EventExceptionThrown;
use chromiumoxide::layout::Point;
use chromiumoxide::{Element, Page};
use futures::StreamExt;
use serde::{Deserialize, Serialize};

use crate::cdp;
use crate::xhs_ledger::{self, Ledger, LedgerEntry};

const XHS_CREATOR: &str = "https://creator.xiaohongshu.com/";
const XHS_PUBLISH: &str = "https://creator.xiaohongshu.com/publish/publish";
pub(crate) const MAX_IMAGES: usize = 18;

/// 小红书标题的计长上限。注意单位不是「字符数」，见 [`title_len`]。
pub(crate) const MAX_TITLE_UNITS: usize = 20;

/// 小红书正文字符上限。本仓自设保护阈值，平台文档未写；
/// 平台限制注册表（`src/plugin.rs`）引用这个常量，禁止另抄第二份数字。
pub(crate) const BODY_MAX_CHARS: usize = 1000;

// 发布页选择器：对齐 xpzouying/xiaohongshu-mcp 真机探测结果（2026-11），
// 按优先级排列；前端改版时只需改这里。AI 初筛 + 社区真机验证，非本仓库实测。
/// 图片上传 input：首选带 class 的隐藏输入，退回通用 file input。
const UPLOAD_SELECTORS: &[&str] = &["input.upload-input", "input[type=file]"];
/// 标题输入框：图文模式真实结构 `div.d-input input`。
const TITLE_SELECTORS: &[&str] = &[
    "div.d-input input",
    "input[placeholder*='填写标题']",
    "input.d-text",
    "input[placeholder*='标题']",
];
/// 正文编辑器：TipTap/ProseMirror（旧版 Quill 兜底）。
const CONTENT_SELECTORS: &[&str] = &[
    "div[role='textbox'][contenteditable='true']",
    "div.tiptap[contenteditable='true']",
    "div.tiptap.ProseMirror",
    "div.ProseMirror[contenteditable='true']",
    "div.ql-editor",
    "textarea[placeholder*='正文']",
];
/// 进入图文编辑态的标志：上传图片后标题框才会出现。
/// 真机 2026-12-11 诊断：/publish/publish 默认是「上传视频」tab，没有标题/正文框；
/// 必须先点「上传图文」tab 再上传图片，才进入带标题框+TipTap 正文的编辑态。
const IMAGE_TAB_LABEL: &str = "上传图文";
const EDITOR_READY_SELECTOR: &str = "div.d-input input";
/// 真机 2026-12-11：图片上传后会弹「图片可以编辑啦，快来试试吧 → 我知道了」引导弹窗，
/// 它是模态的、会遮挡发布按钮。不先关掉就点发布，点击被拦截、发布根本没发生，
/// 但按钮还在、脚本会误以为成功。发布前必须先点掉这些引导按钮。
const ONBOARDING_DISMISS_LABELS: &[&str] = &["我知道了", "知道了"];
/// 发布成功文案（真机常见），URL 发生变化时命中任一即视为明确成功。
const PUBLISH_SUCCESS_TEXTS: &[&str] = &["发布成功", "发布完成", "笔记发布成功"];
/// 发布成功页的 URL 标志（真机 2026-12-11 实测落地 `/publish/success`）。
/// 只有落在这些路径上才算成功：光「离开了发布页」不算——点中「暂存离开」
/// 同样会跳走，那只是存了草稿。
const PUBLISH_SUCCESS_URL_MARKERS: &[&str] = &["/success"];
/// 小红书风控会在点「发布」后弹「扫码验证」遮罩（真机 2026-12-15 实测：标题「扫码验证」，
/// 正文「为保护账号安全，请使用已登录该账号的「小红书 APP」扫码验证身份」）。
/// 它不是失败，是等真人用 App 扫码；旧轮询只等约 15 秒就关浏览器，二维码跟着窗口消失。
const PUBLISH_VERIFY_TEXTS: &[&str] = &["扫码验证", "扫码验证身份"];
/// 看见扫码验证遮罩后愿意等的上限（秒）。遮罩写着「二维码1分钟失效」，留出重复刷新余量。
const PUBLISH_VERIFY_WAIT_SECS: u64 = 180;
/// 发布后轮询默认轮数（约 15 秒），没看见扫码验证时到这个数就收工。
const PUBLISH_POLL_ROUNDS: u32 = 12;
/// 发布后轮询是否该收工：默认轮数用完，且当前没有正在等待的扫码验证。
pub(crate) fn publish_poll_done(polls: u32, verify_pending: bool) -> bool {
    polls >= PUBLISH_POLL_ROUNDS && !verify_pending
}
/// 新版发布按钮是自定义元素 `xhs-publish-btn`，旧版是红色按钮；
/// 文本匹配仅作最后兜底。
pub(crate) const PUBLISH_XPATH: &[&str] = &[
    "//xhs-publish-btn[not(@is-publish='false')][not(@submit-disabled='true')]",
    "//button[contains(@class,'publish-page-publish-btn') or contains(@class,'bg-red')][not(@disabled)][not(@aria-disabled='true')]",
    "//*[self::button or self::span or self::div][normalize-space(.)='发布笔记']",
    "//*[self::button or self::span or self::div][normalize-space(.)='发布']",
];

/// 发布间隔下限：即使调用方把环境变量调小，也不低于 30 秒。
const MIN_INTERVAL_SECS: u64 = 30;
const DEFAULT_INTERVAL_SECS: u64 = 90;

// ── 拟人节奏 ─────────────────────────────────────────────────────────────────
// 行为检测识别的是「机器特征」：零延迟、固定间隔、鼠标瞬移、整段文字瞬间出现。
// 下面这组参数把输入拆成真人打字节奏（词组级上屏 + 随机停顿 + 鼠标缓动），
// 目的只是让 CDP 事件流更接近真人，不改变「只发合规包、低频、无互动」的风控护栏。

/// 逐字上屏的基础延迟区间（毫秒）。真人中文输入约 80–220ms/字。
const KEY_DELAY_MIN_MS: u64 = 80;
const KEY_DELAY_MAX_MS: u64 = 220;
/// 标点后的额外思考停顿。
const PUNCT_PAUSE_MIN_MS: u64 = 260;
const PUNCT_PAUSE_MAX_MS: u64 = 620;
/// 鼠标缓动步数与每步间隔，模拟真人移动轨迹而非瞬移。
const MOUSE_STEPS: u32 = 12;
const MOUSE_STEP_MIN_MS: u64 = 12;
const MOUSE_STEP_MAX_MS: u64 = 34;

/// 极简 xorshift64* 伪随机源。不引入 `rand` 依赖（避免 Cargo.lock 漂移与
/// 覆盖率基线变化），种子来自系统时间；单测用固定种子保证可复现。
pub(crate) struct Jitter(u64);

impl Jitter {
    pub(crate) fn from_time() -> Self {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9E37_79B9_7F4A_7C15);
        Self(seed | 1)
    }

    #[cfg(test)]
    fn seeded(seed: u64) -> Self {
        Self(seed | 1)
    }

    pub(crate) fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// [lo, hi] 闭区间整数。
    pub(crate) fn between(&mut self, lo: u64, hi: u64) -> u64 {
        if hi <= lo {
            return lo;
        }
        lo + self.next_u64() % (hi - lo + 1)
    }

    fn key_delay(&mut self) -> u64 {
        self.between(KEY_DELAY_MIN_MS, KEY_DELAY_MAX_MS)
    }

    fn punct_pause(&mut self) -> u64 {
        self.between(PUNCT_PAUSE_MIN_MS, PUNCT_PAUSE_MAX_MS)
    }
}

/// 中文标点集合：命中后多停一会儿，更像真人边想边打。
fn is_pause_punct(c: char) -> bool {
    matches!(
        c,
        '。' | '！' | '？' | '，' | '、' | '；' | '：' | '…' | '—' | '“' | '”' | '\n'
    ) || matches!(c, '.' | '!' | '?' | ',' | ';' | ':')
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XhsPublishOptions {
    pub package: PathBuf,
    /// 只发指定篇目，如 `note-01`；None 且 all=false 时报错要求显式选择。
    pub note: Option<String>,
    /// 显式批量发布所有篇目（仍逐篇冷却）。
    pub all: bool,
    pub headed: bool,
    pub temporary_profile: bool,
    /// 危险开关：不带它只做预检，不碰小红书。
    pub execute: bool,
    /// 只读诊断：打开发布页读取 DOM 选择器命中情况，不填、不点、不发。
    pub probe: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct NotePlan {
    pub name: String,
    pub title: String,
    pub body: String,
    pub images: Vec<PathBuf>,
    pub image_count: usize,
    /// 视频笔记包的单视频（`note-01/video/01.mp4`，2026-12-18 新增）；图文笔记为 None。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub video: Option<PathBuf>,
    pub passed: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct PublishReceipt {
    pub note: String,
    pub url_after: String,
    pub screenshot: PathBuf,
    pub published: bool,
}

impl PublishReceipt {
    /// 抬成中立回执（`src/receipt.rs`，多平台方案落地顺序第 1 步的第一位消费者）。
    ///
    /// 为什么要抬：台账入账、`report.passed` / `report.mode`、终端状态行原本各自读
    /// 一个裸 `published` 字段——「什么算发出去了」这个判断散在三处。抬过契约之后
    /// 三处都只认 `Execution::Published`；将来接抖音那类「只能出包」的平台，它映射出
    /// `PackageReady`，这三处会一致地不算已发布，而不是依赖有人记得改第三处。
    ///
    /// xhs 只会产出两档：`published=true` → `Published`，否则 `Previewed`。不会是
    /// `PackageReady`：xhs 直发走 CDP，合规包是 `moonpub xhs package` 另一条命令的产物，
    /// 不在「单篇笔记回执」的语义里——把它当成 xhs 的第三种终态是假的通用性。
    pub(crate) fn neutral(&self) -> crate::receipt::PublishReceipt {
        crate::receipt::PublishReceipt {
            platform: "xhs",
            execution: if self.published {
                crate::receipt::Execution::Published
            } else {
                crate::receipt::Execution::Previewed
            },
            // 「页面未跳转」在 xhs 的 wire 形状里是空串，而中立回执用 None 表示没有链接：
            // 直接 clone 空串会让下游以为拿到一个可用的 url。
            url: (!self.url_after.is_empty()).then(|| self.url_after.clone()),
            // 台账拦下的篇目不产生本篇回执（它们在 report.skipped 里），所以此处恒 None。
            skipped: None,
            detail: if self.published {
                format!("{}：已发布", self.note)
            } else {
                format!(
                    "{}：未确认，请到小红书后台核实后再决定是否补发（截图 {}）",
                    self.note,
                    self.screenshot.display()
                )
            },
        }
    }
}

/// 被台账拦下的篇目。`code` 是稳定原因码（`already_published` /
/// `already_published_from_source` / `daily_cap`），供脚本分支；`reason` 是给人看的
/// 一句话，含出路。两者都留，是因为自动化与人看的东西不该共用一种格式。
#[derive(Debug, Clone, Serialize)]
pub struct SkippedNote {
    pub note: String,
    pub code: String,
    pub reason: String,
}

/// `checks.json.copy_risk.hits` 里一条 `high-risk` 命中（广告法极限词 / 承诺效果等）。
/// 打包端只提示不翻 `passed`；发布侧 `--execute` 凭它硬拒，所以要把篇目、词和位置原样带出来。
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct CopyRiskFinding {
    pub note: String,
    pub word: String,
    pub origin: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct XhsReport {
    pub package: String,
    pub mode: &'static str,
    pub notes: Vec<NotePlan>,
    pub receipts: Vec<PublishReceipt>,
    /// 台账拦下的篇目（重复内容 / 24 小时额度用尽）。空表示没有被拦。
    #[serde(default)]
    pub skipped: Vec<SkippedNote>,
    /// 预检阶段的不阻断警告（源指纹无法复核等）。空表示没有。
    #[serde(default)]
    pub warnings: Vec<String>,
    /// 合规包是否标记了 AI 生成内容（`compliance.json.ai_generated`）。
    /// 为真时 `--execute` 会被拒绝：平台治理公告禁止 AI 生成内容自动发布。
    #[serde(default)]
    pub ai_generated: bool,
    /// 发布踩坑预检（话题分隔符 / 拉新诱导措辞）里会拦住预演的硬错误。
    /// 非空时 dry-run 的 `passed` 为 false，`--execute` 在碰浏览器前硬拒。
    #[serde(default)]
    pub pitfall_errors: Vec<String>,
    /// 用户是否已显式确认承担拉新诱导措辞的平台拦截风险
    /// （来自 `compliance.json.pitfall_precheck.inducement_confirmed`）。
    #[serde(default)]
    pub inducement_confirmed: bool,
    /// 每篇 `checks.json.copy_risk.hits` 里 `high-risk` 级别的命中（广告法极限词等）。
    /// 打包端只提示不拦；非空时 `--execute` 在碰浏览器之前硬拒（见 `execute_refusal`）。
    #[serde(default)]
    pub copy_risk_high: Vec<CopyRiskFinding>,
    pub risk_notice: String,
    pub passed: bool,
}

/// 单个选择器组的探测结果：命中数量 + 首个命中元素的描述（供人工核对）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProbeHit {
    pub selector: String,
    pub count: usize,
    pub sample: Option<String>,
}

/// 发布页只读诊断报告。probe 模式专用：不填任何字段、不点任何按钮、不发布。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct XhsProbeReport {
    pub url: String,
    pub page_title: String,
    pub logged_in: bool,
    /// stealth 注入后 navigator.webdriver 是否仍为 true。
    pub webdriver: bool,
    pub upload: Vec<ProbeHit>,
    pub title_fields: Vec<ProbeHit>,
    pub content_fields: Vec<ProbeHit>,
    pub publish_buttons: Vec<ProbeHit>,
    /// 发布页 tab 候选元素（真机适配用），serde default 兼容旧报告。
    #[serde(default)]
    pub tabs: Vec<serde_json::Value>,
    /// 关键元素组是否全部命中且已登录（由 Rust 侧判定，DOM 不提供）。
    #[serde(default)]
    pub ready: bool,
    /// 未命中的关键元素组名（同上）。
    #[serde(default)]
    pub missing: Vec<String>,
    #[serde(default)]
    pub risk_notice: String,
}

pub const RISK_NOTICE: &str = "小红书 2026-03 治理公告禁止脚本代替真人操作；\
本命令会真实登录并自动点击发布，账号风险由操作者自行承担。请只发自己的真实内容、保持低频、不做任何互动。";

fn xhs_dir() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_default();
    let p = PathBuf::from(format!("{home}/.config/moonpub/xhs-chrome-profile"));
    std::fs::create_dir_all(&p).ok();
    p
}

fn xhs_session_file() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_default();
    let dir = PathBuf::from(format!("{home}/.config/moonpub"));
    std::fs::create_dir_all(&dir).ok();
    dir.join("xhs-session.json")
}

fn is_xhs_cookie(c: &Cookie) -> bool {
    c.domain.contains("xiaohongshu.com")
}

/// 发布间隔：环境变量可覆盖默认值，但永远不低于下限。
fn publish_interval_secs() -> u64 {
    let raw = std::env::var("MOONPUB_XHS_INTERVAL_SECS")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .unwrap_or(DEFAULT_INTERVAL_SECS);
    raw.max(MIN_INTERVAL_SECS)
}

/// 把 note.md 拆成（标题，正文）。图片行、话题标签行不进正文。
/// 纯字符串变换，属性测试直接钉它的输出契约。
pub(crate) fn parse_note_md(text: &str) -> (String, String) {
    let mut title = String::new();
    let mut body: Vec<String> = Vec::new();
    let mut tags: Vec<String> = Vec::new();
    for line in text.lines() {
        let s = line.trim();
        if s.is_empty() {
            continue;
        }
        if s.starts_with("# ") && title.is_empty() {
            title = s[2..].trim().to_owned();
            continue;
        }
        if s.starts_with("![") {
            continue; // 图片通过 CDP 上传，不进正文
        }
        if s.starts_with('#') {
            // 话题标签：小红书靠正文里出现的 `#话题` 建立话题入口，
            // 早期版本把它整行丢掉，导致发出去的笔记没有任何话题。
            // 这里收集起来统一追加到正文末尾（去重、保序）。
            collect_hashtags(s, &mut tags);
            continue;
        }
        // 只由 `*` 组成的行（`**`、`***`，或写空的加粗标记）清完就是空串。
        // 直接 push 会让 body.join("\n") 造出两个连续换行 —— 正是小红书编辑器
        // 弹「不支持连续空行输入」的那条。空行必须在解析阶段就断掉，不能指望
        // 输入侧（human_type）兜底。
        let cleaned = s.trim_matches('*').trim();
        if cleaned.is_empty() {
            continue;
        }
        body.push(cleaned.to_owned());
    }
    if !tags.is_empty() {
        body.push(tags.join(" "));
    }
    (title, body.join("\n"))
}

/// 话题标签行（以 `#` 开头）里的标签按出现顺序收集：去重、保留前导 `#`；
/// `trim_end_matches('#')` 后不足两字节的 token（纯 `#` / `##`）忽略。
fn collect_hashtags(line: &str, tags: &mut Vec<String>) {
    for t in line.split_whitespace() {
        if t.len() > 1 && t.starts_with('#') {
            let tag = t.trim_end_matches('#').to_owned();
            if tag.len() > 1 && !tags.contains(&tag) {
                tags.push(tag);
            }
        }
    }
}

/// 复核源指纹：源变过直接拒绝；复核不了或旧包没有指纹只记警告。
///
/// 源指纹：compliance.json 记的是打包那一刻的源内容。返工、换图、改图注之后源变了，
/// 旧包必须作废 —— 它的 overall_passed 只对打包那一刻的源成立。
/// 复核不了（源目录没了、老包没记指纹）只警告：那种情况下硬拦会把一个本来能发的包
/// 拦死，但静默跳过等于守卫悄悄失效，所以必须留下 warnings。
fn check_source_fingerprint(compliance: &serde_json::Value) -> Result<Vec<String>, String> {
    let mut warnings = Vec::new();
    match compliance["source_fingerprint"].as_str() {
        Some(expected) => {
            let archive = compliance["source_archive"].as_str().unwrap_or_default();
            // 卡片包记的是 source_cards：复核必须按打包时同一个图源重算，
            // 否则卡片包永远复核算不出来（只能落到「无法复核」的警告里）。
            let cards = compliance["source_cards"].as_str().map(PathBuf::from);
            match crate::xhs_package::source_fingerprint(
                &PathBuf::from(archive),
                compliance["source_article"].as_str(),
                cards.as_deref(),
            ) {
                Ok(actual) if actual != expected => {
                    return Err(format!(
                        "源内容在打包之后变过（{archive}）：指纹 {expected} → {actual}。\
                         这份合规包只对打包那一刻的源成立，请重新 xhs-package"
                    ));
                }
                Ok(_) => {}
                Err(e) => warnings.push(format!("无法复核源指纹（{e}），按原包继续发布")),
            }
        }
        None => warnings.push(
            "compliance.json 没有 source_fingerprint（旧版本打的包），无法复核源是否变过"
                .to_owned(),
        ),
    }
    Ok(warnings)
}

/// 读取篇目目录的媒体清单（images/*.jpg 与 video/*.mp4|mov）；缺 images 也没有 video 目录时报错。
fn load_note_media(dir: &Path, name: &str) -> Result<(Vec<PathBuf>, Vec<PathBuf>), String> {
    let img_dir = dir.join("images");
    // 视频笔记包没有 images 目录（只有 video/）；图文包缺 images 仍按原错误报。
    let mut images: Vec<PathBuf> = if img_dir.is_dir() {
        std::fs::read_dir(&img_dir)
            .map_err(|e| format!("{name} 缺少 images 目录：{e}"))?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| {
                p.is_file()
                    && p.extension()
                        .and_then(|x| x.to_str())
                        .is_some_and(|x| x.eq_ignore_ascii_case("jpg"))
            })
            .collect()
    } else if dir.join("video").is_dir() {
        Vec::new()
    } else {
        return Err(format!(
            "{name} 缺少 images 目录：No such file or directory (os error 2)"
        ));
    };
    images.sort();

    // 视频笔记包：note-*/video/ 下的 mp4/mov（最多 1 个；图文包没有这个目录）。
    let video_dir = dir.join("video");
    let mut videos: Vec<PathBuf> = if video_dir.is_dir() {
        std::fs::read_dir(&video_dir)
            .map_err(|e| format!("读取 {name} video 目录失败：{e}"))?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| {
                p.is_file()
                    && p.extension().and_then(|x| x.to_str()).is_some_and(|x| {
                        x.eq_ignore_ascii_case("mp4") || x.eq_ignore_ascii_case("mov")
                    })
            })
            .collect()
    } else {
        Vec::new()
    };
    videos.sort();
    Ok((images, videos))
}

/// 逐篇硬门禁：纯判定（note_plan_passes / video_plan_passes）+ 媒体存在（需查文件系统）。
fn note_media_passed(
    check_passed: bool,
    title: &str,
    body: &str,
    images: &[PathBuf],
    videos: &[PathBuf],
) -> bool {
    let files_ok = images.iter().chain(videos.iter()).all(|p| p.exists());
    if videos.is_empty() {
        note_plan_passes(check_passed, images.len(), title, body) && files_ok
    } else {
        // 视频笔记：必须恰好 1 个视频、无图片（不混装），标题/正文/校验项同等对待。
        files_ok
            && videos.len() == 1
            && images.is_empty()
            && video_plan_passes(check_passed, title, body)
    }
}

/// 合规包标记 AI 生成内容时预检给一条警告；非 AI 包返回 `None`（不制造噪音）。
/// 打包端写 `compliance.json.ai_generated`，发布侧 `--execute` 凭它硬拒（见 `execute_refusal`）。
fn ai_generated_warning(ai_generated: bool) -> Option<String> {
    ai_generated.then(|| {
        "合规包标记了 AI 生成内容（ai_generated=true）：平台治理公告禁止 AI 生成内容自动发布，\
         `--execute` 会拒绝；请人工在小红书 App 内发布并勾选平台 AI 声明"
            .to_owned()
    })
}

/// 从一篇 `checks.json` 与 `note.md` 里收集 `high-risk` 命中（同 `word@origin` 只记一次）。
///
/// 两份来源都要看：`checks.json` 是打包时记下的（包被手动改过也仍算数）；
/// 发布前再独立扫一遍真正要发出去的 `note.md`——旧包没有 `copy_risk` 段、
/// 或打包后正文被改过时，只信 `checks.json` 会漏掉广告法极限词。
/// 判据取 `copy_risk::Level::High.label()` 而不是手写字面量：词表或标签改名时两边不会漂。
fn copy_risk_high_findings(
    note: &str,
    check: &serde_json::Value,
    note_md: &str,
) -> Vec<CopyRiskFinding> {
    let high = crate::copy_risk::Level::High.label();
    let mut findings: Vec<CopyRiskFinding> = Vec::new();
    let recorded = check["copy_risk"]["hits"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|h| h["level"].as_str() == Some(high))
        .filter_map(|h| {
            Some((
                h["word"].as_str()?.to_owned(),
                h["origin"].as_str().unwrap_or("?").to_owned(),
            ))
        });
    for (word, origin) in recorded {
        push_copy_risk_finding(&mut findings, note, word, origin);
    }
    for hit in crate::copy_risk::scan_markdown(note_md).hits {
        if hit.level == crate::copy_risk::Level::High {
            push_copy_risk_finding(&mut findings, note, hit.word, hit.origin);
        }
    }
    findings
}

/// 同一篇里 `word@origin` 相同只记一次：`checks.json` 与重扫 `note.md` 通常给出同一条，
/// 重复计数会把「1 处」报成「2 处」。
fn push_copy_risk_finding(
    findings: &mut Vec<CopyRiskFinding>,
    note: &str,
    word: String,
    origin: String,
) {
    let finding = CopyRiskFinding {
        note: note.to_owned(),
        word,
        origin,
    };
    if !findings.contains(&finding) {
        findings.push(finding);
    }
}

/// 把高危词命中压成一行可读清单：最多列 5 条 `word@origin（note）`，超出只报总数。
fn list_copy_risk_findings(findings: &[CopyRiskFinding]) -> String {
    const MAX_LISTED: usize = 5;
    let listed: Vec<String> = findings
        .iter()
        .take(MAX_LISTED)
        .map(|f| format!("{}@{}（{}）", f.word, f.origin, f.note))
        .collect();
    if findings.len() > MAX_LISTED {
        format!("{} 等 {} 处", listed.join("、"), findings.len())
    } else {
        listed.join("、")
    }
}

/// 广告法高危词预检警告：打包端不翻 `passed`（照片笔记里「第一次去」「最好的季节」是常态），
/// 但 `--execute` 会凭 `copy_risk_high` 硬拒，警告里必须把词与位置点出来。
fn copy_risk_warning(findings: &[CopyRiskFinding]) -> String {
    format!(
        "合规包命中广告法高危词（high-risk）{} 处：{}；`--execute` 会拒绝，请改文案后重新打包",
        findings.len(),
        list_copy_risk_findings(findings)
    )
}

/// `--execute` 前的硬拒理由：先 AI 生成内容声明，再广告法高危词；都干净返回 `None`。
/// 两条都在碰浏览器 / 台账 / `RISK_NOTICE` 之前判，预检（不带 `--execute`）仍可跑。
fn execute_refusal(report: &XhsReport) -> Option<String> {
    if !report.pitfall_errors.is_empty() {
        return Some(format!(
            "发布踩坑预检未通过（{} 处）：{}；请改版去掉诱导措辞后重新打包，\
             或确认承担平台拦截风险后加 `xhs-package --confirm-inducement-risk` 重新打包",
            report.pitfall_errors.len(),
            report.pitfall_errors.join("；")
        ));
    }
    if report.ai_generated {
        return Some(
            "合规包标记了 AI 生成内容（ai_generated=true）：小红书治理公告禁止 AI 生成内容自动发布，\
             拒绝 --execute；请人工在小红书 App 内发布并勾选「AI 生成内容」声明"
                .to_owned(),
        );
    }
    if !report.copy_risk_high.is_empty() {
        return Some(format!(
            "合规包命中广告法高危词（high-risk）{} 处：{}；小红书对绝对化用语、承诺效果类文案有处罚先例，\
             拒绝 --execute；请改文案后重新打包，或人工确认后在小红书 App 内发布",
            report.copy_risk_high.len(),
            list_copy_risk_findings(&report.copy_risk_high)
        ));
    }
    None
}

/// 发布前重扫实际要发的 `note.md`：打包时 `checks.json.passed` 只是当时快照，
/// 打包后往 `note.md` 里加「加微信 / 外链」不能靠快照放行。
/// 豁免只认包里记录的 `allowed_terms`，且 `xhs_package::forbidden_hits` 内部仍强制 NOT_WAIVABLE 不可豁免。
fn live_forbidden_in_note(note_md: &str, check: &serde_json::Value) -> Vec<String> {
    let allowed_terms: Vec<String> = check["allowed_terms"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    let allowed_terms = crate::xhs_package::filter_waivable_terms(allowed_terms);
    crate::xhs_package::forbidden_hits(note_md, &allowed_terms)
}

fn load_selected_note_plan(
    dir: &Path,
    copy_risk_high: &mut Vec<CopyRiskFinding>,
    warnings: &mut Vec<String>,
) -> Result<NotePlan, String> {
    let name = dir
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("note")
        .to_owned();
    let check_raw = std::fs::read_to_string(dir.join("checks.json"))
        .map_err(|e| format!("{name} 缺少 checks.json：{e}"))?;
    let check: serde_json::Value = serde_json::from_str(&check_raw)
        .map_err(|e| format!("{name} checks.json 解析失败：{e}"))?;
    let check_passed = check["passed"].as_bool() == Some(true);

    let note_md = std::fs::read_to_string(dir.join("note.md"))
        .map_err(|e| format!("{name} 缺少 note.md：{e}"))?;
    copy_risk_high.extend(copy_risk_high_findings(&name, &check, &note_md));
    let live_forbidden = live_forbidden_in_note(&note_md, &check);
    if !live_forbidden.is_empty() {
        warnings.push(format!(
            "{name} 发布前重扫 note.md 命中硬禁词 {} 处（{}），passed 判为 false：\
             请修改文案后重新运行 xhs-package，不要打包后手改包内文件",
            live_forbidden.len(),
            live_forbidden
                .iter()
                .take(5)
                .cloned()
                .collect::<Vec<_>>()
                .join("、")
        ));
    }
    let (title, body) = parse_note_md(&note_md);

    let (images, videos) = load_note_media(dir, &name)?;
    let video = videos.first().cloned();
    let passed = note_media_passed(
        check_passed && live_forbidden.is_empty(),
        &title,
        &body,
        &images,
        &videos,
    );

    Ok(NotePlan {
        name,
        title,
        body,
        image_count: images.len(),
        images,
        video,
        passed,
    })
}

/// 纯预检扫描一篇笔记的标题+正文（诱导措辞按小红书的处置等级）。
fn precheck_xhs_note(
    title: &str,
    body: &str,
    inducement_confirmed: bool,
) -> crate::pitfall_precheck::PitfallPrecheckReport {
    crate::pitfall_precheck::precheck(&crate::pitfall_precheck::PitfallPrecheckInput {
        platform: crate::pitfall_precheck::PitfallPlatform::Xiaohongshu,
        tags_raw: None,
        copy: format!("{title}\n{body}"),
        inducement_confirmed,
    })
}

/// 合规包 `topic_tags` 数组还原成 `|` 分隔串，供预检统一校验；旧包缺失时返回 None。
fn compliance_tags_raw(compliance: &serde_json::Value) -> Option<String> {
    let tags: Vec<&str> = compliance["topic_tags"]
        .as_array()?
        .iter()
        .filter_map(|v| v.as_str())
        .collect();
    (!tags.is_empty()).then(|| tags.join("|"))
}

/// 读取合规包并做全部硬门禁。不联网、不登录、不发布。
pub fn plan_package(package: &Path, note: Option<&str>, all: bool) -> Result<XhsReport, String> {
    let compliance_path = package.join("compliance.json");
    let raw = std::fs::read_to_string(&compliance_path)
        .map_err(|e| format!("找不到合规包 {}：{e}", compliance_path.display()))?;
    let compliance: serde_json::Value =
        serde_json::from_str(&raw).map_err(|e| format!("compliance.json 解析失败：{e}"))?;
    if compliance["overall_passed"].as_bool() != Some(true) {
        let hint = compliance["failure_hint"]
            .as_str()
            .filter(|h| !h.trim().is_empty())
            .unwrap_or("合规门禁未过");
        return Err(format!(
            "compliance.json 的 overall_passed 不是 true，拒绝发布：{hint}"
        ));
    }
    if compliance["publish_action"].as_str() != Some("none") {
        return Err("compliance.json 的 publish_action 不是 none，拒绝重复发布".to_owned());
    }

    let mut warnings = check_source_fingerprint(&compliance)?;
    let ai_generated = compliance["ai_generated"].as_bool().unwrap_or(false);
    warnings.extend(ai_generated_warning(ai_generated));
    let inducement_confirmed = compliance["pitfall_precheck"]["inducement_confirmed"]
        .as_bool()
        .unwrap_or(false);
    let mut pitfall_errors: Vec<String> = Vec::new();
    if let Some(raw) = compliance_tags_raw(&compliance).as_deref()
        && let Err(errors) = crate::pitfall_precheck::validate_xhs_tags(Some(raw))
    {
        pitfall_errors.extend(errors);
    }
    let mut copy_risk_high: Vec<CopyRiskFinding> = Vec::new();

    let mut dirs: Vec<PathBuf> = std::fs::read_dir(package)
        .map_err(|e| format!("读取包目录失败：{e}"))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.is_dir()
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("note-"))
        })
        .collect();
    dirs.sort();
    if dirs.is_empty() {
        return Err("合规包里没有 note-* 目录".to_owned());
    }

    let selected: Vec<PathBuf> = if all {
        dirs
    } else {
        let name = note.ok_or_else(|| "必须指定 --note <note-01> 或 --all".to_owned())?;
        let p = package.join(name);
        if !p.is_dir() || !dirs.contains(&p) {
            return Err(format!("{name} 不是合规包里的有效篇目"));
        }
        vec![p]
    };

    let mut plans = Vec::new();
    for dir in selected {
        plans.push(load_selected_note_plan(
            &dir,
            &mut copy_risk_high,
            &mut warnings,
        )?);
    }

    for plan in &plans {
        let report = precheck_xhs_note(&plan.title, &plan.body, inducement_confirmed);
        warnings.extend(report.warnings);
        pitfall_errors.extend(report.errors);
    }
    if !copy_risk_high.is_empty() {
        warnings.push(copy_risk_warning(&copy_risk_high));
    }
    let all_passed = plans.iter().all(|p| p.passed);
    Ok(XhsReport {
        package: package.display().to_string(),
        mode: "preflight",
        notes: plans,
        receipts: Vec::new(),
        skipped: Vec::new(),
        warnings,
        ai_generated,
        pitfall_errors,
        inducement_confirmed,
        copy_risk_high,
        risk_notice: RISK_NOTICE.to_owned(),
        passed: all_passed,
    })
}

/// 读合规包里打包那一刻的源指纹（`compliance.json` 的 `source_fingerprint`）。
/// 缺失或为空（旧版包）返回 `None`：源级去重跳过，由 `plan_package` 的警告提示。
pub(crate) fn package_source_fingerprint(package: &Path) -> Option<String> {
    let raw = std::fs::read_to_string(package.join("compliance.json")).ok()?;
    let compliance: serde_json::Value = serde_json::from_str(&raw).ok()?;
    compliance["source_fingerprint"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

pub(crate) struct BrowserGuard {
    pub(crate) browser: Browser,
    pub(crate) page: Page,
    pub(crate) temporary: bool,
    pub(crate) temp_dir: Option<PathBuf>,
}

impl Drop for BrowserGuard {
    fn drop(&mut self) {
        if let Some(dir) = &self.temp_dir {
            std::fs::remove_dir_all(dir).ok();
        }
    }
}

/// 把 chromiumoxide 的裸 `launch: ...` 错误翻成可执行的下一步。
///
/// 2026-12-18 实测：同一个 xhs profile 已被另一个 moonpub / Chrome 进程占用时，
/// Chrome 只吐 `SingletonLock: File exists (17)` 与 `ProcessSingleton` 两行英文，
/// 用户看到的是「浏览器启动失败」，不会想到是另一个窗口占着目录。语义与
/// `cdp::browser_launch_error_message` 一致，只是这边持有的是 profile 路径。
pub(crate) fn xhs_launch_error_message(error: &str, profile: &Path) -> String {
    if error.contains("SingletonLock") || error.contains("ProcessSingleton") {
        return format!(
            "launch: 小红书浏览器 profile 已被另一个 Chrome / moonpub 进程占用（{}）。先关闭已打开的 moonpub 自动化 Chrome 窗口，或加 --temporary-profile 用一次性隔离 profile 重跑。",
            profile.display()
        );
    }
    format!("launch: {error}")
}

pub(crate) async fn open_browser(headed: bool, temporary: bool) -> Result<BrowserGuard, String> {
    let (profile, temp_dir) = if temporary {
        let dir = std::env::temp_dir().join(format!(
            "moonpub-xhs-profile-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).ok();
        (dir.clone(), Some(dir))
    } else {
        (xhs_dir(), None)
    };
    let mut config = chromiumoxide::browser::BrowserConfig::builder()
        .no_sandbox()
        .user_data_dir(profile.clone());
    if headed {
        config = config.with_head().arg("--start-maximized");
    } else {
        config = config.new_headless_mode().window_size(1920, 1080);
    }
    let (browser, mut handler) = Browser::launch(config.build().map_err(|e| e.to_string())?)
        .await
        .map_err(|e| xhs_launch_error_message(&e.to_string(), &profile))?;
    tokio::task::spawn(async move {
        while let Some(h) = handler.next().await {
            if h.is_err() {
                break;
            }
        }
    });
    let mut pages = browser.pages().await.map_err(|e| e.to_string())?;
    // 2026-12-18 实测：新起的 Chrome 偶尔第一拍拿不到任何 page target，
    // 直接判空会让 `pages.into_iter().next()` 落到新建 about:blank 分支。
    for _ in 0..50 {
        if !pages.is_empty() {
            break;
        }
        cdp::sleep_ms(100).await;
        pages = browser.pages().await.map_err(|e| e.to_string())?;
    }
    let page = match pages.into_iter().next() {
        Some(p) => p,
        None => browser
            .new_page("about:blank")
            .await
            .map_err(|e| e.to_string())?,
    };
    install_stealth(&page).await;
    Ok(BrowserGuard {
        browser,
        page,
        temporary,
        temp_dir,
    })
}

/// 在新文档注入前隐藏最常见的自动化指纹（navigator.webdriver、CDP 运行时痕迹）。
/// 这些只是降低「一眼假」的概率，不能对抗专业风控，也不改变平台规则判定。
async fn install_stealth(page: &Page) {
    let script = r#"
        Object.defineProperty(Object.getPrototypeOf(navigator), 'webdriver', {
            get: () => false, configurable: true
        });
        try { window.chrome = window.chrome || { runtime: {} }; } catch (e) {}
    "#;
    let _ = page.evaluate_on_new_document(script).await;
}

/// 登录成功的判据：URL 属于创作者域名、且不在登录页。
/// 与 probe_script 的 `!/login/i.test(location.href)` 保持同一语义——
/// 不能用「URL 含 creator.xiaohongshu.com」判成功，因为 `.../login?...` 也含该串，
/// 页面刚跳到登录页就会误判已登录（真机诊断实测踩中，probe 却报未登录）。
pub(crate) fn xhs_logged_in(url: &str) -> bool {
    url.contains("creator.xiaohongshu.com") && !url.to_ascii_lowercase().contains("/login")
}

/// 小红书标题的计长方式：**非 ASCII 记 2、ASCII 记 1，字节数折半向上取整**。
///
/// 等价于「中文 1 字、英文/数字/半角符号 0.5 字」，上限 20。直接数 `chars()` 会
/// 对中英混排偏严：`"a".repeat(30)` 数出来 30 字被拒，而平台实际只记 15 字、
/// 允许发。反过来纯中文时两者一致，所以这个偏差只有「浪费预算」一种后果，
/// 从不会误放超长标题——但既然要按平台的尺子，就按准的来。
///
/// 语义对齐 `xiaohongshu-mcp` 的 `pkg/xhsutil/title.go::CalcTitleLength`
/// （Apache-2.0，仅借鉴规则，实现为独立 Rust 版本）：先按 UTF-16 码元判
/// 「>127 记 2」，再 `(n+1)/2`。用 UTF-16 而不是 `char` 是为了让 emoji 这类
/// 非 BMP 字符也占 2 个字（每个代理对 4 字节 → 2 字），与平台一致。
pub(crate) fn title_len(text: &str) -> usize {
    let bytes: usize = text
        .encode_utf16()
        .map(|unit| if unit > 127 { 2 } else { 1 })
        .sum();
    bytes.div_ceil(2)
}

/// 合规包门禁的纯判定：与文件系统、网络、浏览器完全无关。
///
/// `plan_package` 把「读目录 → 数图片 → 解析 note」的结果喂进来，属性测试则
/// 可以喂任意构造的输入，钉死「判通过 ⇒ 各字段必在限额内」这条性质。
/// 单独抽出来是为了让不变量跑在真实代码上，而不是测试里另抄一份阈值。
pub(crate) fn note_plan_passes(
    check_passed: bool,
    image_count: usize,
    title: &str,
    body: &str,
) -> bool {
    let count_ok = image_count > 0 && image_count <= MAX_IMAGES;
    let title_ok = !title.is_empty() && title_len(title) <= MAX_TITLE_UNITS;
    let body_ok = !body.is_empty() && body.chars().count() <= BODY_MAX_CHARS;
    check_passed && count_ok && title_ok && body_ok
}

/// 视频笔记的预检门禁：媒体个数（单视频、不混图）在调用方检查，这里只判
/// 校验项与标题/正文（与图文完全同一把尺子）。
pub(crate) fn video_plan_passes(check_passed: bool, title: &str, body: &str) -> bool {
    let title_ok = !title.is_empty() && title_len(title) <= MAX_TITLE_UNITS;
    let body_ok = !body.is_empty() && body.chars().count() <= BODY_MAX_CHARS;
    check_passed && title_ok && body_ok
}

/// 连续命中几次「已登录 URL」才认为登录完成。
/// 2026-12-17 真机：扫码后页面先闪到 `https://creator.xiaohongshu.com/` 再跳 `/new/home`，
/// 单次命中就保存会话并离开，紧接着的 `/new/skill-hub` 导航会被 `redirectReason=401`
/// 踢回登录页（同一份 cookie 立刻重跑却能恢复）。多等一拍让登录落地稳定。
const LOGIN_STABLE_POLLS: u32 = 2;

/// 等到真正登录（URL 从 login 跳到创作者非登录页），返回该 URL；超时返回空串。
/// 与 cdp::wait_url（等 URL「含」某串）相反，这里等的是「不含 /login」。
pub(crate) async fn wait_logged_in(page: &Page, timeout_secs: u64) -> String {
    let deadline = std::time::Instant::now() + Duration::from_secs(timeout_secs);
    let mut streak = 0u32;
    loop {
        match page.url().await.unwrap_or(None) {
            Some(u) if xhs_logged_in(&u) => {
                streak += 1;
                if streak >= LOGIN_STABLE_POLLS {
                    return u;
                }
            }
            _ => streak = 0,
        }
        if std::time::Instant::now() >= deadline {
            return String::new();
        }
        cdp::sleep_ms(500).await;
    }
}

/// 恢复登录态时，首次导航可能停在空白/新标签页，或先弹到 `/login` 等 SPA 自己跳回。
/// 2026-12-18 多 skill 实发实测：冷启动后的第一次导航有概率不落稳，`--headed` 回落到
/// 第二次 `goto_creator` 立刻就到已登录页；`--headed` 关掉后只等不重放就会白等满预算。
fn restore_nav_needs_retry(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    lower.is_empty()
        || lower.starts_with("chrome://")
        || lower.starts_with("about:")
        || !lower.contains("creator.xiaohongshu.com")
        || lower.contains("/login")
}

/// 恢复登录态的等待循环：在 `wait_logged_in` 基础上，若页面仍停在空白或登录页，
/// 给 1.5 秒落地时间后重放一次 `goto_creator`，剩余预算继续等登录态连续命中两次。
async fn wait_restored_login(page: &Page, timeout_secs: u64) -> String {
    let deadline = std::time::Instant::now() + Duration::from_secs(timeout_secs);
    let mut streak = 0u32;
    let mut retried = false;
    let mut stalled_since: Option<std::time::Instant> = None;
    loop {
        let url = page.url().await.unwrap_or(None).unwrap_or_default();
        if xhs_logged_in(&url) {
            streak += 1;
            if streak >= LOGIN_STABLE_POLLS {
                return url;
            }
        } else {
            streak = 0;
            if !retried && restore_nav_needs_retry(&url) {
                let since = *stalled_since.get_or_insert_with(std::time::Instant::now);
                if since.elapsed() >= Duration::from_millis(1_500) {
                    retried = true;
                    stalled_since = None;
                    goto_creator(page).await;
                }
            } else {
                stalled_since = None;
            }
        }
        if std::time::Instant::now() >= deadline {
            return String::new();
        }
        cdp::sleep_ms(500).await;
    }
}

/// 恢复登录态默认等待秒数：2026-12-13 拍脑袋写的 8 秒。
/// 2026-12-14 实测 SPA 要 53.6 秒才稳定；2026-12-18 多 skill 实发又连续撞到
/// 25 秒内不落登录页——默认值必须盖过实测稳定时间，不能再卡在 25。
const DEFAULT_RESTORE_WAIT_SECS: u64 = 60;
/// 把「实测要 53.6 秒」和默认值绑死：退回 25 或 8 都会重新引入误诊。
/// 这条放在常量旁边而不是测试里：编译期就拦，删不掉也 `--skip` 不掉。
const _: () = assert!(
    DEFAULT_RESTORE_WAIT_SECS > 53,
    "默认预算低于实测 SPA 稳定时间，会重新引入误诊"
);

/// `Page::goto` 自身的等待上限。chromiumoxide 的 `goto` 要等 `load` 事件，最长
/// 卡死在它内置的 30 秒 `REQUEST_TIMEOUT`；这里自己掐一个更短的上限。
const NAV_BUDGET_SECS: u64 = 10;

/// 恢复登录态的等待预算，`MOONPUB_XHS_RESTORE_WAIT_SECS` 可覆盖。
///
/// 8 秒是 2026-12-13 拍的值，那天只验证过「页面会跳到 /new/home」；2026-12-14
/// 实测同一个创作者中心页面，手动 headless Chrome 加 `--virtual-time-budget=15000`
/// 仍要 53.6 秒才稳定下来。8 秒下明明还剩一年的 cookie 会被判成「登录态不可用」，
/// 于是人开始查 cookie —— 一条完全不同的死路。
fn restore_wait_secs() -> u64 {
    restore_wait_secs_from(
        std::env::var("MOONPUB_XHS_RESTORE_WAIT_SECS")
            .ok()
            .as_deref(),
    )
}

/// 解析等待时长。空串、非数字、0 一律回落默认值：`MOONPUB_XHS_RESTORE_WAIT_SECS=0`
/// 若被当成「立刻超时」，表现就是每次都要求重新扫码，比不设还难查。
fn restore_wait_secs_from(raw: Option<&str>) -> u64 {
    raw.map(str::trim)
        .and_then(|value| value.parse::<u64>().ok())
        .filter(|secs| *secs > 0)
        .unwrap_or(DEFAULT_RESTORE_WAIT_SECS)
}

/// 打开创作者中心，不把「`load` 事件没来」当成导航失败。
///
/// 小红书创作者中心是常驻轮询的 SPA，`load` 经常不来（2026-12-14 两次 `--headed`
/// 运行都停在 `nav: Request timed out`，而手动打开同一个 URL 页面是好的）。原代码
/// `goto(...).is_err()` 直接早退，等于把「浏览器还在加载」误报成「登录态不可用」。
/// 导航命令发出去就已生效，所以这里忽略结局，真实状态交给后续轮询判断。
async fn goto_creator(page: &Page) {
    let navigated =
        tokio::time::timeout(Duration::from_secs(NAV_BUDGET_SECS), page.goto(XHS_CREATOR)).await;
    let needs_fallback = !matches!(navigated, Ok(Ok(_)));
    if needs_fallback {
        // 2026-12-18 实测：默认 profile 下 `Page.navigate` 有时在 10s 预算内不回包，
        // 但页面实际已开始跳转；再补一次限时的 JS 跳转兜底，真实登录态仍交给
        // `wait_logged_in` 轮询 URL 判定，不在这里把「回包慢」当成失败。
        let _ = tokio::time::timeout(
            Duration::from_secs(5),
            page.evaluate("location.href='https://creator.xiaohongshu.com/'"),
        )
        .await;
    }
}

/// 打开发布页，同样不把「`load` 事件没来」当成导航失败。
///
/// 2026-12-16 实测：v0.4.55 的 `goto_creator` 已经修好了 SPA 导航误判，
/// 但发布页 1692 行与 probe 2417 行仍是裸 `goto(...).map_err()`，于是
/// 「登录态恢复成功 → 打开发布页 Request timed out」成了新的死胡同。
/// 创作者中心是常驻轮询的 SPA，`load` 经常不来；导航命令发出去就已生效，
/// 真实就绪状态交给调用方的 `wait_css(upload)` 判断——那里超时照样报错，
/// 不会点空页面。
pub(crate) async fn goto_publish(page: &Page) {
    let _ =
        tokio::time::timeout(Duration::from_secs(NAV_BUDGET_SECS), page.goto(XHS_PUBLISH)).await;
}

/// 恢复登录态失败的具体原因。
///
/// 拆成四条而不是笼统一个 `false`：这四种情况的下一步动作完全不同，合成一句
/// 「登录态不可用」会让人去查一个根本没坏的东西（2026-12-14 连错三次）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RestoreFailure {
    /// `xhs-session.json` 不存在：这台机器还没扫码登录过。
    Missing,
    /// 文件在，但读不出来或不是合法 cookie 数组：写坏了。
    Corrupt,
    /// cookie 注不进浏览器：浏览器侧问题，与登录态本身无关。
    InjectFailed,
    /// 导航后在预算内没落到已登录页：登录态过期，或预算太短。
    NotLoggedIn,
}

impl RestoreFailure {
    /// 短标签，用于「扫码前先说明为什么恢复不了」的一行提示。
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Missing => "没有登录态文件",
            Self::Corrupt => "登录态文件读不出来",
            Self::InjectFailed => "cookie 注入浏览器失败",
            Self::NotLoggedIn => "登录态未落到已登录页",
        }
    }

    /// headless 下的完整诊断文案：原因、真实路径、下一步。
    ///
    /// 每条都必须自带可核对的事实（文件名、秒数、环境变量名），否则用户只能猜，
    /// 而猜的方向往往是「cookie 过期」。
    pub(crate) fn hint(self, session_file: &Path, wait_secs: u64) -> String {
        let file = session_file.display();
        match self {
            Self::Missing => format!(
                "小红书还没有登录态：{file} 不存在。用 --headed 跑一次扫码登录即可，\
                 登录成功后会自动写入该文件。"
            ),
            Self::Corrupt => format!(
                "小红书登录态文件不可用：{file} 读不出来或不是合法的 cookie 数组。\
                 删掉它，再用 --headed 跑一次扫码登录。"
            ),
            Self::InjectFailed => format!(
                "小红书 cookie 注入浏览器失败（{file} 已读到）。\
                 这通常不是登录态问题：先确认没有别的 Chrome 占着该 profile，\
                 仍不行就用 --temporary-profile 加 --headed 重试。"
            ),
            Self::NotLoggedIn => format!(
                "小红书登录态在 {wait_secs}s 内没有落到已登录页（{file}）。\
                 两种可能：登录态确实过期了（用 --headed 重新扫码），\
                 或创作者中心加载比 {wait_secs}s 慢（调大 MOONPUB_XHS_RESTORE_WAIT_SECS \
                 或 MOONPUB_LOGIN_TIMEOUT_SECS 再试，别先删 cookie）。"
            ),
        }
    }
}

/// 恢复登录态的结局：成功时带上落点 URL，失败时带上原因。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RestoreOutcome {
    LoggedIn(String),
    Failed(RestoreFailure),
}

pub(crate) async fn restore_session(browser: &Browser, page: &Page) -> RestoreOutcome {
    let path = xhs_session_file();
    let Ok(json) = std::fs::read_to_string(&path) else {
        return RestoreOutcome::Failed(RestoreFailure::Missing);
    };
    let Ok(saved) = serde_json::from_str::<Vec<Cookie>>(&json) else {
        return RestoreOutcome::Failed(RestoreFailure::Corrupt);
    };
    if saved.is_empty() {
        return RestoreOutcome::Failed(RestoreFailure::Corrupt);
    }
    let params: Vec<_> = saved
        .into_iter()
        .filter_map(|c| {
            serde_json::to_value(&c)
                .ok()
                .and_then(|v| serde_json::from_value(v).ok())
        })
        .collect();
    if params.is_empty() || browser.set_cookies(params).await.is_err() {
        return RestoreOutcome::Failed(RestoreFailure::InjectFailed);
    }
    goto_creator(page).await;
    // 必须等「已登录」这个状态，不能等「URL 含 creator.xiaohongshu.com」：
    // 2026-12-13 实测恢复登录态时页面会先落在 /login 再跳回 /new/home
    // （URL 序列 chrome://new-tab-page/ → .../login → .../new/home）。
    // 轮询抓到那一瞬间的 /login，就会把明明有效的登录态判成不可用——
    // xhs-publish --probe 与 xhs-analyze 都因此报「登录态不可用」。
    let url = wait_restored_login(page, restore_wait_secs()).await;
    if url.is_empty() {
        return RestoreOutcome::Failed(RestoreFailure::NotLoggedIn);
    }
    RestoreOutcome::LoggedIn(url)
}

/// 把当前浏览器的 xiaohongshu cookie 写进 `xhs-session.json`。
///
/// 与 `cdp::SessionSave` 同一套纪律：三种结局必须可区分，调用方不能拿它当 `()` 用。
/// 以前它无条件返回 0（临时 profile 直接早退），界面上那句「保存了 0 条 cookie」
/// 就把「按设计没存」和「存砸了」混成一个数字。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SessionSave {
    /// 写入 N 条 cookie，路径见 `xhs_session_file()`。
    Saved(usize),
    /// 浏览器一条 xiaohongshu cookie 都没给：**不覆盖**已有文件。
    Empty,
    /// 读不到 cookie 或写不进盘。
    Failed(String),
}

impl SessionSave {
    /// 打印真实结局。临时 profile 也照写不误——`--temporary-profile` 隔离的是
    /// Chrome 的 user-data-dir，`xhs-session.json` 是登录态本身，丢掉它等于
    /// 让人白扫一次码（2026-12-14 实发就栽在这）。
    ///
    /// 进度一律写 stderr：`--json` 调用的 stdout 只能有一个结构化报告，登录过程
    /// 插进去的「已保存 N 条 cookie」会让 `| jq` 直接解析失败（2026-12-18 实测）。
    pub(crate) fn report(&self) {
        match self {
            Self::Saved(count) => eprintln!(
                "  ✅ 登录完成，已保存 {count} 条小红书 cookie → {}",
                xhs_session_file().display()
            ),
            Self::Empty => {
                eprintln!("  ⚠ 浏览器没有给出任何 xiaohongshu cookie，保留原有登录态文件不覆盖")
            }
            Self::Failed(reason) => {
                eprintln!("  ⚠ 登录态保存失败（{reason}）；本次发布可用，下次要重新扫码");
            }
        }
    }
}

async fn save_session(browser: &Browser) -> SessionSave {
    let cookies = match browser.get_cookies().await {
        Ok(c) => c,
        Err(e) => return SessionSave::Failed(format!("读取浏览器 cookie 失败: {e}")),
    };
    let xhs: Vec<&Cookie> = cookies.iter().filter(|c| is_xhs_cookie(c)).collect();
    if xhs.is_empty() {
        return SessionSave::Empty;
    }
    let Ok(json) = serde_json::to_string_pretty(&xhs) else {
        return SessionSave::Failed("序列化 cookie 失败".to_owned());
    };
    let path = xhs_session_file();
    match std::fs::write(&path, json) {
        Ok(()) => SessionSave::Saved(xhs.len()),
        Err(e) => SessionSave::Failed(format!("{}: {e}", path.display())),
    }
}

/// `--temporary-profile` 扫完码后补一句，防止下次又白扫。
///
/// 该 flag 隔离的是 Chrome 的 user-data-dir，而登录态存在 `xhs-session.json`：
/// 以前 temporary 下直接不落盘，2026-12-14 就因此扫了码、发布了、下次还得重扫。
/// 现在照落，但必须把「隔离的是什么、留下了什么」说清，不然下次没人知道。
pub(crate) fn temporary_profile_note(temporary: bool) -> Option<&'static str> {
    temporary.then_some(
        "  ℹ --temporary-profile 只隔离 Chrome profile；登录态已写入 xhs-session.json，\
         下次无需再扫码",
    )
}

pub(crate) async fn ensure_login(guard: &mut BrowserGuard, headed: bool) -> Result<(), String> {
    // 临时 profile 也先试恢复：登录态在 session 文件里，不在 profile 目录里。
    match restore_session(&guard.browser, &guard.page).await {
        RestoreOutcome::LoggedIn(url) => {
            eprintln!("  ✅ 小红书登录态已恢复（{url}）");
            return Ok(());
        }
        RestoreOutcome::Failed(failure) => {
            if !headed {
                return Err(failure.hint(&xhs_session_file(), restore_wait_secs()));
            }
            eprintln!("  ⚠ 登录态不可用（{}），转为扫码登录", failure.as_str());
        }
    }
    // 登录进度写 stderr：`--json` 的成功 stdout 只能有结构化报告（见 SessionSave::report）。
    eprintln!("▶ 请在打开的浏览器里扫码登录小红书创作者中心…");
    goto_creator(&guard.page).await;
    let url = wait_logged_in(&guard.page, cdp::login_wait_secs()).await;
    if url.is_empty() {
        return Err(cdp::login_timeout_message(cdp::login_wait_secs()));
    }
    let saved = save_session(&guard.browser).await;
    saved.report();
    if let Some(note) = temporary_profile_note(guard.temporary) {
        eprintln!("{note}");
    }
    eprintln!("  登录落点：{url}");
    Ok(())
}

/// 验证「上传图文」tab 激活的探针 JS（纯函数，便于单测）：检查是否存在
/// accept 含图片类型的 file input。视频 tab 的 input accept 只有 .mp4/.mov/...，
/// 图文 tab 才会出现 image/* 或 .jpg/.png。递归进 shadow root（小红书用 shadow DOM）。
fn image_tab_probe_js() -> &'static str {
    r#"(() => {
      const roots = [];
      const walk = (r) => { roots.push(r); let a; try { a = r.querySelectorAll('*'); } catch(e){ return; }
        for (let i=0;i<a.length;i++) if (a[i].shadowRoot) walk(a[i].shadowRoot); };
      walk(document);
      for (const r of roots) {
        const inputs = r.querySelectorAll('input[type=file]');
        for (const el of inputs) {
          const acc = (el.getAttribute('accept') || '').toLowerCase();
          if (acc.includes('image') || acc.includes('.jpg') || acc.includes('.png')) return true;
        }
      }
      return false;
    })()"#
}

/// 返回「上传图文」tab 中坐标在视口内、面积最大的元素中心点。
/// 真机诊断 2026-12-12：文本「上传图文」有 3 个 span，第一个被 translate 到
/// (-9710,-9910) 视口外（通用 cdp_click_text 会误点它导致页面异常），
/// 真正可点的是 @(385,84) 那个。按「坐标为正 + 面积最大」挑，避开屏幕外副本。
fn image_tab_click_js() -> String {
    format!(
        r#"(() => {{
          const roots = [];
          const walk = (r) => {{ roots.push(r); let a; try {{ a = r.querySelectorAll('*'); }} catch(e){{ return; }}
            for (let i=0;i<a.length;i++) if (a[i].shadowRoot) walk(a[i].shadowRoot); }};
          walk(document);
          let best = null; let bestArea = 0;
          for (const r of roots) {{
            let all; try {{ all = r.querySelectorAll('span,div,button,li'); }} catch(e){{ continue; }}
            for (const el of all) {{
              if (el.children.length !== 0) continue;
              if ((el.textContent || '').trim() !== {label}) continue;
              if (el.offsetParent === null) continue;
              const rc = el.getBoundingClientRect();
              if (rc.x <= 0 || rc.y <= 0 || rc.width <= 0 || rc.height <= 0) continue;
              const area = rc.width * rc.height;
              if (area > bestArea) {{
                bestArea = area;
                best = {{ x: rc.x + rc.width/2, y: rc.y + rc.height/2 }};
              }}
            }}
          }}
          return best ? JSON.stringify({{found:true, x:best.x, y:best.y}}) : JSON.stringify({{found:false}});
        }})()"#,
        label =
            serde_json::to_string(IMAGE_TAB_LABEL).unwrap_or_else(|_| "\"上传图文\"".to_owned()),
    )
}

/// 切到「上传图文」tab。真机诊断（2026-12-11）：/publish/publish 默认停在
/// 「上传视频」tab，那里只有上传框、没有标题/正文框；必须点图文 tab 再传图，
/// 才会进入带 `div.d-input input` 标题框和 TipTap 正文的编辑态。
///
/// 真机诊断（2026-12-12）：JS 的 tab.click() 是合成事件，小红书 tab 不响应，
/// 页面仍停在视频 tab。改用 CDP trusted 坐标点击，并验证 tab 真的切换了——
/// 「点到了元素」不等于「tab 切了」，旧版就在这里误报成功。
async fn select_image_tab(page: &Page) -> bool {
    // 真机诊断（2026-12-12）：JS 的 tab.click() 是合成事件，小红书 tab 不响应，
    // 页面停在视频 tab，file input 的 accept 仍是 .mp4/...，图片塞不进去。
    // 改用 CDP trusted 鼠标坐标点击（page.click），并验证切换真的发生——
    // 「点到了元素」不等于「tab 切了」，旧版就在这里误报「已切到图文上传」。
    for _ in 0..20 {
        let rect_json = page
            .evaluate(image_tab_click_js().as_str())
            .await
            .ok()
            .and_then(|v| v.value().and_then(|x| x.as_str().map(str::to_owned)))
            .unwrap_or_default();
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&rect_json)
            && v["found"].as_bool() == Some(true)
        {
            let point = chromiumoxide::layout::Point {
                x: v["x"].as_f64().unwrap_or(0.0),
                y: v["y"].as_f64().unwrap_or(0.0),
            };
            let _ = page.click(point).await; // trusted CDP 鼠标事件
            cdp::sleep_ms(600).await;
            if image_tab_is_active(page).await {
                return true;
            }
        }
        cdp::sleep_ms(500).await;
    }
    false
}

/// 验证「上传图文」tab 真的激活：存在一个 accept 含图片类型的 file input。
/// 视频 tab 的 input accept 只有 .mp4/.mov/...，图文 tab 才会出现 image/* 类型。
async fn image_tab_is_active(page: &Page) -> bool {
    page.evaluate(image_tab_probe_js())
        .await
        .ok()
        .and_then(|v| v.value().and_then(|x| x.as_bool()))
        .unwrap_or(false)
}

/// 给「可见的图片上传 input」打标记，便于 CDP setFileInputFiles 精确定位。
/// 真机诊断 2026-12-12：切图文 tab 后页面同时存在视频 input（class=upload-input,
/// accept=.mp4/.mov/...）与图片 input。旧代码按 UPLOAD_SELECTORS 优先选
/// input.upload-input，永远选中视频那个 → 图片塞不进去 → 标题框不出现。
/// 判据：可见 + accept 不含视频格式（.mp4/.mov/.flv/.../video/*）+ accept 含图片
/// 或为空；递归 shadow root；给命中者加 data-moonpub-upload 属性。
fn mark_image_upload_js() -> &'static str {
    r#"(() => {
      const VIDEO = /\.(mp4|mov|flv|f4v|mkv|rm|rmvb|m4v|mpg|mpeg|ts)|video\//i;
      const IMAGE = /image\/|\.(jpg|jpeg|png|webp|gif)/i;
      const roots = [];
      const walk = (r) => { roots.push(r); let a; try { a = r.querySelectorAll('*'); } catch(e){ return; }
        for (let i=0;i<a.length;i++) if (a[i].shadowRoot) walk(a[i].shadowRoot); };
      walk(document);
      let best = null;
      for (const r of roots) {
        for (const el of r.querySelectorAll('input[type=file]')) {
          if (el.offsetParent === null) continue;  // 隐藏的不算
          const acc = el.getAttribute('accept') || '';
          if (VIDEO.test(acc)) continue;           // 视频专用 input 排除
          if (acc && !IMAGE.test(acc)) continue;   // 非空且非图片，排除
          el.setAttribute('data-moonpub-upload', '1');
          if (!best) best = acc;
        }
      }
      return best === null ? '' : ('ok:' + best);
    })()"#
}

/// 上传暂存区：先把图片复制到系统临时目录，再把副本路径喂给 CDP。
///
/// 真机 2026-12-12：直接用 workspace 路径（`~/Code/.../writing/...`）上传时，
/// 页面拿 `blob:` 回读文件会报 `net::ERR_BLOB_REFERENCED_FILE_UNAVAILABLE`，
/// 紧接着渲染进程 `targetCrashed`。同一张图复制到系统临时目录后正常进编辑态
/// （对照实验：workspace 路径崩 / `~/Downloads` 与 `/tmp` 都正常）。
///
/// 生命周期必须盖过整篇发布：页面会持续通过 blob URL 回读文件，
/// 上传完就删副本会在后面某一步重新变成「文件不可用」。
struct UploadStaging {
    dir: PathBuf,
}

impl UploadStaging {
    fn new() -> Result<Self, String> {
        let dir = std::env::temp_dir().join(format!(
            "moonpub-xhs-upload-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("创建上传暂存目录失败（{}）：{e}", dir.display()))?;
        Ok(Self { dir })
    }

    /// 复制一篇的全部图片，返回暂存路径（加序号前缀防多篇同名）。
    fn stage(&self, images: &[PathBuf]) -> Result<Vec<PathBuf>, String> {
        let mut out = Vec::with_capacity(images.len());
        for (i, src) in images.iter().enumerate() {
            let name = src
                .file_name()
                .ok_or_else(|| format!("图片没有文件名：{}", src.display()))?
                .to_string_lossy()
                .into_owned();
            let dst = self.dir.join(format!("{i:02}-{name}"));
            std::fs::copy(src, &dst).map_err(|e| {
                format!(
                    "复制图片到上传暂存区失败（{} → {}）：{e}",
                    src.display(),
                    dst.display()
                )
            })?;
            out.push(dst);
        }
        Ok(out)
    }
}

impl Drop for UploadStaging {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.dir).ok();
    }
}

/// 用 CDP 把本地图片塞进发布页的 file input（走真实浏览器输入，不是 JS 伪造）。
/// 真机修正：先按 mark_image_upload_js 选出可见的图片 input 并打标记，再按标记
/// 定位 node_id——避免误塞给视频专用 input。
/// `files` 必须是 [`UploadStaging`] 的副本路径，不能是 workspace 原路径。
async fn upload_images(page: &Page, files: &[PathBuf]) -> Result<(), String> {
    // 先用 JS 挑出图片 input 并打标记（打标记本身不改文件、不触发上传）。
    let mark_raw = match cdp_with_timeout(
        page.evaluate(mark_image_upload_js()),
        CDP_CALL_TIMEOUT_MS,
    )
    .await
    {
        Some(Ok(v)) => v
            .value()
            .and_then(|x| x.as_str().map(str::to_owned))
            .unwrap_or_default(),
        Some(Err(e)) => {
            return Err(format!("标记图片上传 input 失败：{e}；未填、未发布"));
        }
        None => {
            return Err(format!(
                "标记图片上传 input 超时（{CDP_CALL_TIMEOUT_MS}ms，页面可能已崩溃）；未填、未发布"
            ));
        }
    };
    if !mark_raw.starts_with("ok:") {
        return Err(format!(
            "发布页没有可见的图片上传 input（标记结果={mark_raw}）；未填、未发布"
        ));
    }

    let doc = page
        .execute(GetDocumentParams::builder().depth(0).pierce(true).build())
        .await
        .map_err(|e| format!("DOM.getDocument: {e}"))?;
    let root = doc.result.root.node_id;
    let query = page
        .execute(QuerySelectorParams::new(
            root,
            "input[data-moonpub-upload='1']",
        ))
        .await
        .map_err(|e| format!("查询图片 file input: {e}"))?;
    let id = query.result.node_id;
    let is_null = serde_json::to_value(id).ok().and_then(|v| v.as_u64()) == Some(0);
    if is_null {
        return Err("打了标记的图片 file input 在 CDP DOM 里找不到；未填、未发布".to_owned());
    }
    let node_id = id;

    let files: Vec<String> = files
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    let params = SetFileInputFilesParams::builder()
        .files(files)
        .node_id(node_id)
        .build()
        .map_err(|e| e.to_string())?;
    match cdp_with_timeout(page.execute(params), CDP_CALL_TIMEOUT_MS).await {
        Some(Ok(_)) => Ok(()),
        Some(Err(e)) => Err(format!("上传图片: {e}")),
        None => Err(format!(
            "上传图片超时（{CDP_CALL_TIMEOUT_MS}ms，页面可能已崩溃）；未填、未发布"
        )),
    }
}

/// 给「可见的视频上传 input」打标记（视频 tab 的 accept 是 .mp4/.mov/...；
/// 递归 shadow root，与图片标记同一套 DOM 走法）。
fn mark_video_upload_js() -> &'static str {
    r#"(() => {
      const VIDEO = /\.(mp4|mov|flv|f4v|mkv|rm|rmvb|m4v|mpg|mpeg|ts)|video\//i;
      const roots = [];
      const walk = (r) => { roots.push(r); let a; try { a = r.querySelectorAll('*'); } catch(e){ return; }
        for (let i=0;i<a.length;i++) if (a[i].shadowRoot) walk(a[i].shadowRoot); };
      walk(document);
      let best = null;
      for (const r of roots) {
        for (const el of r.querySelectorAll('input[type=file]')) {
          if (el.offsetParent === null) continue;
          const acc = el.getAttribute('accept') || '';
          const cls = el.getAttribute('class') || '';
          if (!VIDEO.test(acc) && !/upload-input/.test(cls)) continue;
          el.setAttribute('data-moonpub-upload', '1');
          if (!best) best = acc || cls;
        }
      }
      return best === null ? '' : ('ok:' + best);
    })()"#
}

/// 用 CDP 把本地视频塞进发布页的视频上传 input（与图片同路径；调用前先打标记）。
async fn upload_video_file(page: &Page, files: &[PathBuf], log_dir: &Path) -> Result<(), String> {
    let mut mark_raw = String::new();
    for _ in 0..20 {
        mark_raw = match cdp_with_timeout(
            page.evaluate(mark_video_upload_js()),
            CDP_CALL_TIMEOUT_MS,
        )
        .await
        {
            Some(Ok(v)) => v
                .value()
                .and_then(|x| x.as_str().map(str::to_owned))
                .unwrap_or_default(),
            Some(Err(e)) => {
                return Err(format!("标记视频上传 input 失败：{e}；未填、未发布"));
            }
            None => {
                return Err(format!(
                    "标记视频上传 input 超时（{CDP_CALL_TIMEOUT_MS}ms）；未填、未发布"
                ));
            }
        };
        if mark_raw.starts_with("ok:") {
            break;
        }
        cdp::sleep_ms(500).await;
    }
    if !mark_raw.starts_with("ok:") {
        let _ = cdp_with_timeout(
            cdp::shot(page, &log_dir.join("00_video_no_input.png")),
            CDP_CALL_TIMEOUT_MS,
        )
        .await;
        return Err(format!(
            "发布页没有可见的视频上传 input（标记结果={mark_raw}）；未填、未发布"
        ));
    }
    let doc = page
        .execute(GetDocumentParams::builder().depth(0).pierce(true).build())
        .await
        .map_err(|e| format!("DOM.getDocument: {e}"))?;
    let query = page
        .execute(QuerySelectorParams::new(
            doc.result.root.node_id,
            "input[data-moonpub-upload='1']",
        ))
        .await
        .map_err(|e| format!("查询视频 file input: {e}"))?;
    let id = query.result.node_id;
    if serde_json::to_value(id).ok().and_then(|v| v.as_u64()) == Some(0) {
        return Err("打了标记的视频 file input 在 CDP DOM 里找不到；未填、未发布".to_owned());
    }
    let params = SetFileInputFilesParams::builder()
        .files(
            files
                .iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect::<Vec<String>>(),
        )
        .node_id(id)
        .build()
        .map_err(|e| e.to_string())?;
    match cdp_with_timeout(page.execute(params), CDP_CALL_TIMEOUT_MS).await {
        Some(Ok(_)) => Ok(()),
        Some(Err(e)) => Err(format!("上传视频: {e}")),
        None => Err(format!(
            "上传视频超时（{CDP_CALL_TIMEOUT_MS}ms，页面可能已崩溃）；未填、未发布"
        )),
    }
}

/// 发一次真实回车键（rawKeyDown → char → keyUp）。
/// 内容编辑器里只有 trusted 的按键事件才会生成干净的段落边界；
/// 用 JS 造 `KeyboardEvent` 会被 ProseMirror 忽略，用 insertText 塞 `\n` 会留字面换行。
pub(crate) async fn press_enter(page: &Page) -> Result<(), String> {
    for (kind, text) in [("rawKeyDown", None), ("char", Some("\r")), ("keyUp", None)] {
        let raw = serde_json::json!({
            "type": kind,
            "key": "Enter",
            "code": "Enter",
            "keyIdentifier": "Enter",
            "windowsVirtualKeyCode": 13,
            "nativeVirtualKeyCode": 13,
            "text": text,
            "unmodifiedText": text,
        });
        let params: DispatchKeyEventParams =
            serde_json::from_value(raw).map_err(|e| format!("构造回车键事件（{kind}）: {e}"))?;
        page.execute(params)
            .await
            .map_err(|e| format!("发送回车键（{kind}）: {e}"))?;
    }
    Ok(())
}

/// 真人式逐段输入：正文用 CDP `Input.insertText` 写入（唯一能正确输入中文的 trusted 路径），
/// 换行改用真实回车键 —— 真机 2026-12-11 踩过：把 `\n` 也塞进 `insertText`，
/// ProseMirror 当作字面换行保留下来，再叠加它自己的段落分隔，编辑器就弹
/// 「不支持连续空行输入」。真人敲回车才产生干净的段落边界。
async fn human_type(page: &Page, text: &str, jitter: &mut Jitter) -> Result<(), String> {
    let mut buf = String::new();
    for ch in text.chars() {
        if ch == '\n' {
            if !buf.is_empty() {
                page.execute(InsertTextParams::new(std::mem::take(&mut buf)))
                    .await
                    .map_err(|e| format!("输入文本: {e}"))?;
            }
            press_enter(page).await?;
            cdp::sleep_ms(jitter.punct_pause()).await;
            continue;
        }
        buf.push(ch);
        // 中文逐字上屏；标点后把累计的一段写入并额外停顿。
        if is_pause_punct(ch) {
            page.execute(InsertTextParams::new(buf.clone()))
                .await
                .map_err(|e| format!("输入文本: {e}"))?;
            buf.clear();
            cdp::sleep_ms(jitter.punct_pause()).await;
        } else if jitter.next_u64().is_multiple_of(3) {
            // 每 2~4 字分批写入，模拟输入法词组上屏，而不是每个字符一次事件。
            page.execute(InsertTextParams::new(buf.clone()))
                .await
                .map_err(|e| format!("输入文本: {e}"))?;
            buf.clear();
            cdp::sleep_ms(jitter.key_delay()).await;
        }
    }
    if !buf.is_empty() {
        page.execute(InsertTextParams::new(buf))
            .await
            .map_err(|e| format!("输入文本: {e}"))?;
    }
    Ok(())
}

/// 真人式点击：鼠标分多步缓动到目标中心，再按真实 CDP 鼠标事件点击。
/// `el.click()` 会让鼠标瞬移到中心，是行为检测常见的判据之一。
async fn human_click(page: &Page, element: &Element, jitter: &mut Jitter) -> bool {
    let center = match element.scroll_into_view().await {
        Ok(el) => match el.clickable_point().await {
            Ok(p) => p,
            Err(_) => return false,
        },
        Err(_) => return false,
    };
    human_click_point(page, center, jitter).await
}

/// 真人式缓动点击一个视图坐标。供自定义元素（clickable_point 常失败）按 JS 读到的坐标点击复用。
pub(crate) async fn human_click_point(page: &Page, center: Point, jitter: &mut Jitter) -> bool {
    // 从页面左上区域起步，分步缓动到目标；每步带轻微抖动。
    let start = Point { x: 40.0, y: 40.0 };
    for step in 1..=MOUSE_STEPS {
        let t = step as f64 / MOUSE_STEPS as f64;
        // ease-out：先快后慢，接近真人移动曲线。
        let eased = 1.0 - (1.0 - t).powi(2);
        let jx = jitter.next_u64() % 5;
        let jy = jitter.next_u64() % 5;
        let p = Point {
            x: start.x + (center.x - start.x) * eased + jx as f64,
            y: start.y + (center.y - start.y) * eased + jy as f64,
        };
        if page.move_mouse(p).await.is_err() {
            return false;
        }
        cdp::sleep_ms(jitter.between(MOUSE_STEP_MIN_MS, MOUSE_STEP_MAX_MS)).await;
    }
    // 落到精确中心后短暂停顿再点，模拟对准目标。
    let _ = page.move_mouse(center).await;
    cdp::sleep_ms(jitter.between(90, 180)).await;
    page.click(center).await.is_ok()
}

/// 按 XPath 列表找可见按钮，再用真人缓动点击。
/// `PUBLISH_XPATH` 已覆盖新版 `xhs-publish-btn`、旧版红按钮、文本兜底，
/// 且前置排除了 disabled 状态，避免「点了却没反应」。
pub(crate) async fn find_and_human_click(
    page: &Page,
    xpaths: &[&str],
    jitter: &mut Jitter,
) -> bool {
    for xpath in xpaths {
        if let Ok(els) = page.find_xpaths(*xpath).await
            && !els.is_empty()
            && human_click(page, &els[0], jitter).await
        {
            return true;
        }
    }
    false
}

/// 新版真发布按钮是自定义元素 `<xhs-publish-btn submit-text="发布" ...>`：
/// 空壳无子元素、无 shadow DOM，两个按钮（暂存离开/发布）用 CSS + 属性画在宿主上，
/// 点击靠宿主内坐标分区处理。宿主正中心 ≈ 50% 落在两按钮间空隙，点它无效；
/// 「发布」在宿主右侧约 60% 处（真机 2026-12-11 截图+rect 对照）。
///
/// 2026-12-11 起不再直接按比例盲点，而是先做**命中检测**：每个采样点用
/// `elementFromPoint` 查出真实落点元素与其文案，由 Rust 侧纯函数
/// `plan_publish_clicks` 决定点哪里。思路来自 browser-use（MIT）的 `_point()`：
/// 「点了没反应」的两个真实原因（被遮挡、点在空隙）都能在点击**之前**判出来，
/// 而不是点完靠 URL 变化猜。
fn publish_points_js() -> String {
    let ratios = PUBLISH_POINT_RATIOS
        .iter()
        .map(|r| format!("{r}"))
        .collect::<Vec<_>>()
        .join(",");
    format!(
        r#"(() => {{
      const host = [...document.querySelectorAll('xhs-publish-btn')]
        .find(e => e.getAttribute('submit-disabled') !== 'true'
          && e.getAttribute('is-publish') !== 'false'
          && e.getBoundingClientRect().width > 0);
      if (!host) return '';
      const r = host.getBoundingClientRect();
      const desc = (el) => el
        ? {{tag: (el.tagName || '?').toLowerCase(), text: (el.textContent || '').trim().slice(0, 40)}}
        : null;
      const points = [{ratios}].map(rx => {{
        const x = r.x + r.width * rx, y = r.y + r.height / 2;
        const hit = document.elementFromPoint(x, y);
        return {{
          rx, x, y,
          is_host: hit === host,
          inside: !!hit && host.contains(hit),
          hit: desc(hit),
        }};
      }});
      return JSON.stringify({{x: r.x, y: r.y, w: r.width, h: r.height, points}});
    }})()"#
    )
}

/// 命中检测的水平采样比例：0.50 只用于「看见空隙」，不参与盲点。
/// 0.60/0.70/0.80 是真机验证过的「发布」区间（阶梯兜底），0.90 探边界。
const PUBLISH_POINT_RATIOS: &[f64] = &[0.50, 0.60, 0.70, 0.80, 0.90];
/// 文案不可读时（空壳自绘按钮）才用的盲点阶梯，顺序与真机验证一致。
const PUBLISH_CLICK_RATIOS: &[f64] = &[0.60, 0.70, 0.80];
/// 「发布」按钮文案；命中它的点才是**确定的**发布按钮。
pub(crate) const PUBLISH_LABEL: &str = "发布";
/// 同宿主内另一个按钮的文案标记：点中它只会存草稿，绝不能当发布。
pub(crate) const SAVE_LABEL_MARKERS: &[&str] = &["暂存", "草稿", "保存"];

/// 一个候选点击点。`verified` = 落点元素的文案确认是「发布」。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PublishClick {
    pub x: f64,
    pub y: f64,
    pub verified: bool,
}

/// 命中检测的单个采样点（解析自 `publish_points_js` 的 JSON）。
struct PublishHit {
    rx: f64,
    x: f64,
    y: f64,
    inside: bool,
    is_host: bool,
    text: String,
}

/// 纯判据：由命中检测结果决定「点哪个坐标 / 为什么不能点」。
///
/// 三级：
/// 1. 有落点文案是「发布」且不含「暂存/草稿/保存」→ 只点它，`verified=true`；
/// 2. 文案不可读（空壳自绘按钮，落点就是宿主）→ 按真机验证过的右侧比例阶梯；
/// 3. 所有采样点都被别的元素挡住 → 返回空计划 + 遮挡者文案，**绝不盲点**。
///
/// 第 3 条是 2026-12-11 那次「引导弹窗遮挡却报成功」的正面修复：
/// 遮挡在点击前就能看见，不必等发布后猜。
pub(crate) fn plan_publish_clicks(
    probe: &serde_json::Value,
) -> (Vec<PublishClick>, Option<String>) {
    let Some(points) = probe["points"].as_array() else {
        return (Vec::new(), None);
    };
    let hits: Vec<PublishHit> = points
        .iter()
        .filter_map(|p| {
            Some(PublishHit {
                rx: p["rx"].as_f64()?,
                x: p["x"].as_f64()?,
                y: p["y"].as_f64()?,
                inside: p["inside"].as_bool().unwrap_or(false),
                is_host: p["is_host"].as_bool().unwrap_or(false),
                text: p["hit"]["text"].as_str().unwrap_or_default().to_owned(),
            })
        })
        .collect();
    if hits.is_empty() {
        return (Vec::new(), None);
    }

    // 1) 文案可读：只认「发布」。is_host 的点排除——空壳宿主的 textContent
    //    可能是两个按钮文案的拼接，按拼接文本判断会点到空隙。
    if let Some(hit) = hits.iter().find(|h| {
        h.inside
            && !h.is_host
            && h.text.contains(PUBLISH_LABEL)
            && !SAVE_LABEL_MARKERS.iter().any(|m| h.text.contains(m))
    }) {
        return (
            vec![PublishClick {
                x: hit.x,
                y: hit.y,
                verified: true,
            }],
            None,
        );
    }

    // 2) 文案不可读——只有**落点完全无文字**才走阶梯。有文字但不是「发布」的点
    //    一律不点：那可能是同宿主的「暂存离开」，点下去是存草稿。
    //    用 `text.is_empty()` 而不是 `is_host`：宿主有子按钮时 textContent 是两个
    //    文案的拼接（「暂存离开发布」），那种落点正是 50% 处的空隙，点了没反应。
    //    属性测试（`xhs_click_plan_never_picks_save_or_covered_points`）曾在这里
    //    抓到过漏：阶梯不卡这个条件就会选中带文字的暂存按钮。
    let mut plan: Vec<PublishClick> = PUBLISH_CLICK_RATIOS
        .iter()
        .filter_map(|ratio| {
            hits.iter()
                .find(|h| h.inside && h.text.is_empty() && (h.rx - ratio).abs() < 0.02)
                .map(|h| PublishClick {
                    x: h.x,
                    y: h.y,
                    verified: false,
                })
        })
        .collect();
    if !plan.is_empty() {
        plan.truncate(PUBLISH_CLICK_RATIOS.len());
        return (plan, None);
    }

    // 3) 全被遮挡：报出遮挡者，交给调用方决定（不点击）。
    let blocker = hits.iter().find(|h| !h.inside).map(|h| {
        if h.text.is_empty() {
            format!("未知 {} 元素", h.rx)
        } else {
            h.text.clone()
        }
    });
    (Vec::new(), blocker)
}

/// 按命中检测结果点发布按钮；一旦 URL 变化立即停止，避免重复发布。
/// 返回是否至少点到过一个坐标（真正是否发布成功由外层 classify_publish 判定）。
async fn click_publish_button(page: &Page, jitter: &mut Jitter, url_before: &str) -> bool {
    let raw = page
        .evaluate(publish_points_js().as_str())
        .await
        .ok()
        .and_then(|v| v.value().and_then(|x| x.as_str().map(str::to_owned)))
        .unwrap_or_default();
    if raw.is_empty() {
        return false;
    }
    let probe: serde_json::Value = serde_json::from_str(&raw).unwrap_or_default();
    let (mut plan, mut blocker) = plan_publish_clicks(&probe);
    // 遮挡恢复：打开原创声明后的「权益」浮层/Hover 卡可能仍盖住发布按钮。
    // 移开鼠标 + Esc 后再探一次（只对文案像权益说明的遮挡做，避免对真模态乱点）。
    if plan.is_empty()
        && blocker
            .as_deref()
            .is_some_and(|b| b.contains("原创") || b.contains("权益"))
    {
        let _ = page.move_mouse(Point { x: 24.0, y: 24.0 }).await;
        let _ = page
            .evaluate(
                "document.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',code:'Escape',bubbles:true})); true",
            )
            .await;
        cdp::sleep_ms(700).await;
        if let Ok(re) = page.evaluate(publish_points_js().as_str()).await
            && let Some(text) = re.value().and_then(|x| x.as_str().map(str::to_owned))
            && let Ok(probe2) = serde_json::from_str::<serde_json::Value>(&text)
        {
            let (p2, b2) = plan_publish_clicks(&probe2);
            if !p2.is_empty() || b2.is_none() {
                plan = p2;
                blocker = b2;
            }
        }
    }
    if plan.is_empty() {
        if let Some(blocker) = blocker {
            println!("  ⚠ 发布按钮被「{blocker}」遮挡，未点击（先处理遮挡再发，避免空点报成功）");
        }
        return false;
    }
    let mut clicked_any = false;
    for candidate in &plan {
        let point = Point {
            x: candidate.x,
            y: candidate.y,
        };
        if human_click_point(page, point, jitter).await {
            clicked_any = true;
        }
        cdp::sleep_ms(jitter.between(700, 1_200)).await;
        let now = page.url().await.unwrap_or(None).unwrap_or_default();
        if !now.is_empty() && now != url_before {
            break; // URL 变了，说明点击生效（发布/跳转），不再多点。
        }
        if candidate.verified {
            break; // 已确认点中「发布」，再点第二下就是重复发布。
        }
    }
    clicked_any
}

/// 等待发布按钮从 disabled 变为可点击（真机常见：图片/正文未就绪时按钮置灰）。
/// 对齐社区实现的做法：轮询 XPath，最多 20 秒。
async fn wait_publish_ready(page: &Page, jitter: &mut Jitter) -> bool {
    for _ in 0..20 {
        for xpath in PUBLISH_XPATH {
            if let Ok(els) = page.find_xpaths(*xpath).await
                && !els.is_empty()
            {
                return true;
            }
        }
        cdp::sleep_ms(jitter.between(400, 800)).await;
    }
    false
}

/// 发布落地状态：只有拿到明确正向证据才确认成功，其余一律不报成功。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PublishOutcome {
    /// 明确成功：URL 离开发布页，或出现"发布成功"文案。
    Succeeded,
    /// 明确失败：被踢回登录页（登录态失效）。
    LoginExpired,
    /// 未确认：仍停在发布页——可能被弹窗/风控拦截，绝不报成功。
    Unconfirmed,
}

/// 纯判据：点击发布按钮后，根据落地 URL 与页面文案判断真实结果。
///
/// 成功的门槛只有「正向证据」：
/// - 页面出现发布成功文案，或
/// - URL 落在 `PUBLISH_SUCCESS_URL_MARKERS`（真机实测 `/publish/success`）。
///
/// **不再**把「离开了发布页」当成成功。2026-12-11 复盘发现：同一宿主里的
/// 「暂存离开」按钮点中后也会跳离 `/publish/publish`，旧判据会把「存成草稿」
/// 报成「已发布」——这正是最坏的一类错（用户以为发出去了，其实没有，
/// 还会因为「没看到」而再发一遍，变成重复内容）。
pub(crate) fn classify_publish(
    before_url: &str,
    after_url: &str,
    success_text: bool,
) -> PublishOutcome {
    let after = after_url.to_ascii_lowercase();
    if after.contains("/login") || after.contains("bizlogin") {
        return PublishOutcome::LoginExpired;
    }
    if success_text {
        return PublishOutcome::Succeeded;
    }
    if PUBLISH_SUCCESS_URL_MARKERS
        .iter()
        .any(|m| after.contains(m))
    {
        return PublishOutcome::Succeeded;
    }
    // 其余一律不确认（含「跳到了别的页面但没有成功标志」= 可能存成草稿）。
    let _ = before_url;
    PublishOutcome::Unconfirmed
}

/// 构造关闭引导弹窗的 JS：只点文案精确匹配「我知道了」等的可见叶子元素，
/// 不碰发布按钮本身。纯函数便于单测锁定副作用边界。
fn dismiss_onboarding_js() -> String {
    let labels =
        serde_json::to_string(ONBOARDING_DISMISS_LABELS).unwrap_or_else(|_| "[]".to_owned());
    format!(
        r#"(() => {{
          const labels = {labels};
          const els = [...document.querySelectorAll('button,span,div,a')];
          const btn = els.find(e => e.children.length === 0
            && labels.includes((e.textContent || '').trim())
            && e.getBoundingClientRect().width > 0);
          if (!btn) return '';
          btn.click();
          return (btn.textContent || '').trim();
        }})()"#
    )
}

/// 构造发布落地探测 JS：只读，返回 URL + 是否出现成功文案 + 是否弹出扫码验证。
fn publish_state_js() -> String {
    let texts = serde_json::to_string(PUBLISH_SUCCESS_TEXTS).unwrap_or_else(|_| "[]".to_owned());
    let verify_texts =
        serde_json::to_string(PUBLISH_VERIFY_TEXTS).unwrap_or_else(|_| "[]".to_owned());
    format!(
        r#"(() => {{
          const texts = {texts};
          const verifyTexts = {verify_texts};
          const body = document.body ? (document.body.innerText || '') : '';
          const success = texts.some(t => body.includes(t));
          const verify = verifyTexts.some(t => body.includes(t));
          return JSON.stringify({{ url: location.href, success: success, verify: verify }});
        }})()"#
    )
}

/// 探测「原创声明」开关：只读，返回是否已开 + 开关中心坐标。
///
/// 真机 2026-12-15 的 DOM（发布页「内容设置」）：
/// `<span class="has-tips">原创声明</span>` 旁边是 `.custom-switch-switch`，里面是
/// `.d-switch-simulator unchecked`（开后会变成 `checked`）包着 `<input type=checkbox>`。
/// 只认 `.d-switch-simulator` / `.d-switch` / checkbox / role=switch，**不能用**
/// `[class*=switch]` 模糊匹配：「custom-switch-text-content」「custom-switch-text-desc」
/// 也含该子串，第一版就命中了文案容器，点在了字上（2026-12-15 实测坐标 359,332），
/// 开关纹丝不动。找不到才退回点行右端（截图里开关贴在整行最右）。
/// 滚动必须用 `behavior: 'instant'`：页面若开了平滑滚动，量完坐标后元素还在动，
/// 点击就落到空处了。
/// 只返回坐标，点击由 Rust 侧发 CDP 可信鼠标事件，JS 不调 .click()。
fn original_switch_js() -> String {
    r#"(() => {
      const vis = (e) => e && e.getClientRects().length > 0 && e.getBoundingClientRect().width > 0;
      const cls = (e) => {
        const c = e.className;
        return typeof c === 'string' ? c : (c && c.baseVal ? c.baseVal : '');
      };
      const isOn = (e) => !!(e.checked || e.getAttribute('aria-checked') === 'true'
        || /(^|[-_ ])(checked|active|on|open)($|[-_ ])/i.test(cls(e)));
      const all = [...document.querySelectorAll('*')];
      const label = all.find(e => e.children.length === 0
        && (e.textContent || '').trim() === '原创声明' && vis(e));
      if (!label) return JSON.stringify({ found: false, reason: '页面上没有「原创声明」这行字' });
      let node = label;
      let row = null;
      for (let depth = 0; depth < 6 && node && node.parentElement; depth++) {
        node = node.parentElement;
        let sw = node.querySelector('.d-switch-simulator');
        if (!vis(sw)) sw = node.querySelector('.d-switch,input[type=checkbox],[role=switch]');
        if (!vis(sw)) sw = [...node.querySelectorAll('.d-switch')].filter(vis).pop();
        if (vis(sw)) {
          sw.scrollIntoView({ block: 'center', behavior: 'instant' });
          const r = sw.getBoundingClientRect();
          return JSON.stringify({ found: true, way: 'switch', checked: isOn(sw), x: r.left + r.width / 2, y: r.top + r.height / 2 });
        }
        if (!row) {
          const rr = node.getBoundingClientRect();
          if (rr.height < 120) row = node;
        }
      }
      if (!row) return JSON.stringify({ found: false, reason: '找不到开关或同行容器' });
      row.scrollIntoView({ block: 'center', behavior: 'instant' });
      const r2 = row.getBoundingClientRect();
      return JSON.stringify({ found: true, way: 'row-right', checked: false, x: r2.right - 24, y: r2.top + r2.height / 2 });
    })()"#.to_owned()
}

async fn probe_original_switch(page: &Page) -> Result<serde_json::Value, String> {
    let raw = page
        .evaluate(original_switch_js().as_str())
        .await
        .map_err(|e| format!("探测原创声明开关失败：{e}"))?
        .value()
        .and_then(|x| x.as_str().map(str::to_owned))
        .unwrap_or_default();
    if raw.is_empty() {
        return Err("探测原创声明开关没有返回".to_owned());
    }
    Ok(serde_json::from_str(&raw).unwrap_or_default())
}

/// 探测原创声明「权益」模态框的状态：是否打开、是否已勾选同意、按钮是否可点。
/// 真机 DOM（2026-12-17）：点开原创声明开关后弹出 `.d-modal-mask .d-modal`，
/// 标题「笔记完成原创声明后，将获得以下权益」，底部 `.d-checkbox`（同意须知）
/// 以及「声明原创」按钮（未勾选时 disabled）。注意 `unchecked` 也含 `checked`
/// 子串，判已勾必须排除 `unchecked`。
fn original_modal_js() -> String {
    r#"(() => {
      const vis = (e) => e && e.getClientRects().length > 0 && e.getBoundingClientRect().width > 0;
      const modal = [...document.querySelectorAll('.d-modal-mask .d-modal, .d-modal')].find(m => vis(m) && (m.innerText || '').indexOf('原创声明') >= 0);
      if (!modal) return JSON.stringify({open:false});
      const cb = modal.querySelector('.d-checkbox-simulator') || modal.querySelector('input[type=checkbox]') || modal.querySelector('.d-checkbox');
      const input = modal.querySelector('input[type=checkbox]');
      const agreed = !!(input && input.checked) || [...modal.querySelectorAll('.d-checkbox-simulator')].some(e => { const c = String(e.className || ''); return /checked/.test(c) && !/unchecked/.test(c); });
      const btn = [...modal.querySelectorAll('button')].find(b => (b.textContent || '').replace(/\s+/g,'').indexOf('声明原创') >= 0);
      const rectOf = (e) => { if (!e) return null; const r = e.getBoundingClientRect(); return (r.width > 0 && r.height > 0) ? {x: r.left + r.width/2, y: r.top + r.height/2} : null; };
      const btnEnabled = !!(btn && !btn.disabled && !/disabled/.test(String(btn.className)));
      return JSON.stringify({open:true, agreed:agreed, cb:rectOf(cb), btn:rectOf(btn), btnEnabled:btnEnabled});
    })()"#.to_owned()
}

/// 勾选原创声明弹窗里的同意复选框：自定义复选框用 DOM click 触发 React onChange 最稳，
/// 找不到节点才退回坐标点击。返回实际走的那条路，便于日志复核。
async fn click_original_modal_checkbox(
    page: &Page,
    v: &serde_json::Value,
    jitter: &mut Jitter,
) -> String {
    let r = page
        .evaluate(
            "(() => { const m=[...document.querySelectorAll('.d-modal-mask .d-modal, .d-modal')].find(x=>(x.innerText||'').indexOf('原创声明')>=0); if(!m) return 'no-modal'; const box=m.querySelector('.d-checkbox'); if(box){box.click(); return 'js-click';} const inp=m.querySelector('input[type=checkbox]'); if(inp){inp.click(); return 'input-click';} return 'no-box'; })()",
        )
        .await
        .ok()
        .and_then(|r| r.value().and_then(|x| x.as_str().map(str::to_owned)))
        .unwrap_or_default();
    if r != "js-click"
        && r != "input-click"
        && let (Some(x), Some(y)) = (v["cb"]["x"].as_f64(), v["cb"]["y"].as_f64())
    {
        human_click_point(page, Point { x, y }, jitter).await;
    }
    println!("  · 勾选《原创声明须知》：{r}");
    cdp::sleep_ms(jitter.between(500, 900)).await;
    r
}

/// 勾选同意《原创声明须知》并点「声明原创」完成原创声明弹窗。
/// 没有弹窗返回 Ok(false)；弹窗出现并确认成功返回 Ok(true)。
async fn confirm_original_modal(page: &Page, jitter: &mut Jitter) -> Result<bool, String> {
    let mut appeared = false;
    for _ in 0..14 {
        let raw = page
            .evaluate(original_modal_js().as_str())
            .await
            .ok()
            .and_then(|v| v.value().and_then(|x| x.as_str().map(str::to_owned)))
            .unwrap_or_default();
        // 空串解析会失败并落到 Null，`v["open"]` 读成 None，等价于原「raw 为空跳过」。
        let v: serde_json::Value = serde_json::from_str(&raw).unwrap_or_default();
        if v["open"].as_bool() == Some(true) {
            appeared = true;
            if v["agreed"].as_bool() != Some(true) {
                let _ = click_original_modal_checkbox(page, &v, jitter).await;
                continue;
            }
            if v["btnEnabled"].as_bool() == Some(true)
                && let (Some(x), Some(y)) = (v["btn"]["x"].as_f64(), v["btn"]["y"].as_f64())
            {
                human_click_point(page, Point { x, y }, jitter).await;
                cdp::sleep_ms(jitter.between(600, 1_000)).await;
                return Ok(true);
            }
        } else if appeared {
            return Ok(true);
        }
        cdp::sleep_ms(350).await;
    }
    if appeared {
        Err("原创声明弹窗确认没有完成（未勾选/按钮仍禁用）".to_owned())
    } else {
        Ok(false)
    }
}

/// 打开「原创声明」开关；已开就原样返回。失败只报原因，由调用方决定不拦发布。
async fn toggle_original_declaration(page: &Page, jitter: &mut Jitter) -> Result<String, String> {
    let state = probe_original_switch(page).await?;
    if state["found"].as_bool() != Some(true) {
        return Err(state["reason"].as_str().unwrap_or("没找到开关").to_owned());
    }
    if state["checked"].as_bool() == Some(true) {
        return Ok("已开启".to_owned());
    }
    let x = state["x"].as_f64().ok_or("开关没有坐标")?;
    let y = state["y"].as_f64().ok_or("开关没有坐标")?;
    let way = state["way"].as_str().unwrap_or("?").to_owned();
    cdp::sleep_ms(jitter.between(300, 700)).await;
    human_click_point(page, Point { x, y }, jitter).await;
    cdp::sleep_ms(jitter.between(600, 1_200)).await;
    // 点开开关会弹「原创声明」权益模态：必须勾选同意并点「声明原创」，
    // 否则弹窗一直盖着发布按钮，发布点击会被遮挡检测拦下。
    match confirm_original_modal(page, jitter).await {
        Ok(true) => println!("  · 已确认原创声明须知并提交声明"),
        Ok(false) => println!("  · 未出现原创声明确认弹窗"),
        Err(e) => println!("  ⚠ 原创声明确认弹窗未完成：{e}"),
    }
    let after = probe_original_switch(page).await?;
    if after["checked"].as_bool() == Some(true) {
        return Ok(format!("已开启（{way} @ {x:.0},{y:.0}）"));
    }
    Err(format!(
        "点了开关（{way} @ {x:.0},{y:.0}），读回来仍是关（可能弹了确认框/协议）"
    ))
}

/// SPA 容错导航不等 load 事件，页面可能仍在路由切换中：先等发布页真正渲染出
/// 上传控件（实测 session 恢复后首屏可能 10–15s），再切 tab；否则 select_image_tab
/// 会空转 10s 后放弃，后续报「没有出现上传控件」。失败重试一次并把现场打出来。
pub(crate) async fn wait_publish_page_ready(page: &Page) {
    if cdp::wait_css(page, "input[type=file]", 25_000).await {
        return;
    }
    // 一次重试：刷新发布页并再等。
    goto_publish(page).await;
    if cdp::wait_css(page, "input[type=file]", 20_000).await {
        return;
    }
    let u = page.url().await.ok().flatten().unwrap_or_default();
    let info = page.evaluate("JSON.stringify({title: document.title, url: location.href, text: (document.body ? document.body.innerText : '').slice(0, 300)})").await.ok().and_then(|v| v.value().and_then(|x| x.as_str().map(str::to_owned))).unwrap_or_default();
    println!("  · 发布页等待失败 url={u} info={info}");
}

/// 打开原创声明后页面可能弹出的「获得以下权益…」浮层会盖住发布按钮，
/// 鼠标移开 + Esc 关掉浮层再点发布，否则命中检测会报「发布按钮被…遮挡」并刻意不点。
async fn dismiss_original_overlay(page: &Page, jitter: &mut Jitter) {
    let _ = page.move_mouse(Point { x: 24.0, y: 24.0 }).await;
    let _ = page
        .evaluate(
            "document.activeElement && document.activeElement.blur && document.activeElement.blur(); \n             document.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',code:'Escape',bubbles:true})); true",
        )
        .await;
    cdp::sleep_ms(jitter.between(500, 900)).await;
}

/// 找一个输入框并填入文本：真人点击 → 真人逐段输入。
async fn fill_field(page: &Page, selectors: &[&str], text: &str, jitter: &mut Jitter) -> bool {
    for sel in selectors {
        if let Ok(el) = page.find_element(*sel).await
            && human_click(page, &el, jitter).await
            && human_type(page, text, jitter).await.is_ok()
        {
            return true;
        }
    }
    false
}

/// 发布前的收尾准备：关引导弹窗 → 开原创声明 → 收原创权益浮层 → 按需 dump DOM。
/// 纯 UI 准备，不判定发布成败；原创声明失败只提示、不拦整篇发布。
pub(crate) async fn prepare_before_publish(page: &Page, jitter: &mut Jitter) {
    // 真机 2026-12-11：上传后会弹「图片可以编辑啦 → 我知道了」模态引导弹窗，
    // 遮挡发布按钮。不先关掉，点击被拦截、发布根本没发生（但脚本旧版却报成功）。
    let dismissed = page
        .evaluate(dismiss_onboarding_js().as_str())
        .await
        .ok()
        .and_then(|v| v.value().and_then(|x| x.as_str().map(str::to_owned)))
        .unwrap_or_default();
    if !dismissed.is_empty() {
        println!("  · 关闭引导弹窗：{dismissed}");
        cdp::sleep_ms(jitter.between(400, 900)).await;
    }
    // 内容设置里的「原创声明」默认关着（真机 2026-12-15 截图）；先打开再发。
    // 它是平台附加能力，找不到/点不动只提示、不拦整篇发布。
    match toggle_original_declaration(page, jitter).await {
        Ok(note) => println!("  · 原创声明：{note}"),
        Err(e) => println!("  ⚠ 原创声明未设上（不拦发布）：{e}"),
    }
    // 打开原创声明后可能残留「获得以下权益…」浮层，盖住发布按钮（真机 2026-12-15 实测）。
    dismiss_original_overlay(page, jitter).await;
    // 排障后门：MOONPUB_XHS_DUMP_DOM=<path> 把发布前的页面 HTML 落盘，看清设置项真实 DOM。
    dump_dom_if_requested(page).await;
}

async fn publish_one(
    guard: &mut BrowserGuard,
    plan: &NotePlan,
    log_dir: &Path,
) -> Result<PublishReceipt, String> {
    if plan.video.is_some() {
        return publish_video_one(guard, plan, log_dir).await;
    }
    std::fs::create_dir_all(log_dir).ok();
    let page = &guard.page;
    let mut jitter = Jitter::from_time();
    goto_publish(page).await;
    wait_publish_page_ready(page).await;
    // 页面加载后先「看一眼」再操作，避免打开瞬间就点击的机器特征。
    cdp::sleep_ms(jitter.between(600, 1_400)).await;
    // 关键：/publish/publish 默认停在「上传视频」tab，那里没有标题/正文框。
    // 先切到「上传图文」tab（找不到也不致命——页面可能本就在图文态）。
    let switched = select_image_tab(page).await;
    println!(
        "  · {}",
        if switched {
            "已切到图文上传"
        } else {
            "图文 tab 未找到，按当前页面继续"
        }
    );
    cdp::sleep_ms(jitter.between(500, 1_000)).await;
    // 上传控件：切 tab 后新版是通用 input[type=file]（input.upload-input 会消失）。
    let mut upload_ready = false;
    for &sel in UPLOAD_SELECTORS {
        if cdp::wait_css(page, sel, 8_000).await {
            upload_ready = true;
            break;
        }
    }
    if !upload_ready {
        return Err("发布页没有出现上传控件，可能未登录或页面结构变化".to_owned());
    }

    // 事件订阅必须早于上传：崩溃 / 导航事件一旦发生就再也补不回来。
    let events = spawn_event_log(page);

    // 先把图片复制到系统临时目录：直接用 workspace 路径会让渲染进程读不到文件而崩溃。
    // 暂存区必须在整个 publish_one 期间存活（页面会持续回读 blob）。
    let staging = UploadStaging::new()?;
    let staged_files = staging.stage(&plan.images)?;

    upload_images(page, &staged_files).await?;
    // 即时诊断（2026-12-12）：上传刚完成时页面还活着，先抓一次存活状态，
    // 并把每个 file input 的 accept / files.length 记下来——钉死「图片塞给了谁」。
    let UploadProbe {
        url: url_now,
        alive: alive_now,
        upload_hits: upload_hits_now,
        inputs_brief,
        ..
    } = log_after_upload_probe(page, log_dir, &plan.name).await;

    // 等进入图文编辑态：标题框出现才算图片上传完成（真机：上传后才有标题/正文框）。
    // 等待期间密集采样页面存活状态，失联时立刻抓现场并把时间线写进 <note>.watch.json。
    if let Err(e) = wait_editor_ready(page, log_dir, &plan.name, &events, 30_000).await {
        return Err(format!(
            "{e}（上传后即时 url={url_now} JS存活={alive_now} 上传框命中={upload_hits_now} file input：{inputs_brief}）"
        ));
    }
    // 诊断开关：已进编辑态但只想看现场时，到此为止（不填、不发）。
    if stop_after_upload_requested(std::env::var("MOONPUB_XHS_STOP_AFTER_UPLOAD").ok()) {
        let shot = log_dir.join(format!("{}.uploaded.png", plan.name));
        let _ = cdp_with_timeout(cdp::shot(page, &shot), CDP_CALL_TIMEOUT_MS).await;
        return Err(format!(
            "已按 MOONPUB_XHS_STOP_AFTER_UPLOAD 停在图文编辑态；未填、未发布。截图：{}",
            shot.display()
        ));
    }
    cdp::sleep_ms(jitter.between(800, 1_800)).await;

    let title_ok = fill_field(page, TITLE_SELECTORS, &plan.title, &mut jitter).await;
    if !title_ok {
        return Err("找不到标题输入框（页面结构可能已变化）".to_owned());
    }
    cdp::sleep_ms(jitter.between(400, 900)).await;

    let body_ok = fill_field(page, CONTENT_SELECTORS, &plan.body, &mut jitter).await;
    if !body_ok {
        return Err("找不到正文输入框（页面结构可能已变化）".to_owned());
    }
    // 填完再「检查一遍」才点发布。
    cdp::sleep_ms(jitter.between(1_000, 2_200)).await;

    // 真机常见：图片/正文未就绪时发布按钮置灰，先等它可点再行动。
    if !wait_publish_ready(page, &mut jitter).await {
        return Err("等待发布按钮可点击超时（内容可能未就绪）；未发布".to_owned());
    }
    prepare_before_publish(page, &mut jitter).await;

    let url_before = page.url().await.unwrap_or(None).unwrap_or_default();
    // 发布按钮优先按自定义元素 <xhs-publish-btn> 的 JS 坐标点击（真机铁证：文本/XPath
    // 会误命中左上角「发布笔记」入口 tab）；旧版红按钮退回 XPath。不模拟任何互动。
    let clicked = click_publish_button(page, &mut jitter, &url_before).await
        || find_and_human_click(page, PUBLISH_XPATH, &mut jitter).await;
    if !clicked {
        return Err("找不到发布按钮；未发布，请到浏览器里确认".to_owned());
    }
    // 关键修复：点了 ≠ 发出去了。轮询落地状态，只有拿到明确证据才确认成功。
    let (outcome, url_after) = wait_for_publish_outcome(page, &url_before, &mut jitter).await;
    let screenshot = log_dir.join(format!("{}.png", plan.name));
    cdp::shot(page, &screenshot).await;
    if outcome == PublishOutcome::LoginExpired {
        return Err(format!(
            "点击发布后登录态失效（被踢回登录页），可能未发布；请到小红书后台确认。截图：{}",
            screenshot.display()
        ));
    }
    let published = outcome == PublishOutcome::Succeeded;
    if !published {
        let where_to = if url_after == url_before {
            "仍停在发布页".to_owned()
        } else {
            format!("已跳转到 {url_after}，但没有发布成功标志（可能存成了草稿）")
        };
        println!(
            "  ⚠ 已点击发布，{where_to}；按「未确认」处理，请到小红书后台核实（截图：{}）",
            screenshot.display()
        );
    }
    Ok(PublishReceipt {
        note: plan.name.clone(),
        url_after,
        screenshot,
        published,
    })
}

/// 视频笔记发布（2026-12-18 新增）：默认视频 tab → 上传 mp4 → 等标题框 → 填标题/正文
/// → 原创声明 → 点发布 → 轮询落地证据。成功判据与图文共用 `wait_for_publish_outcome`。
async fn publish_video_one(
    guard: &mut BrowserGuard,
    plan: &NotePlan,
    log_dir: &Path,
) -> Result<PublishReceipt, String> {
    std::fs::create_dir_all(log_dir).ok();
    let page = &guard.page;
    let mut jitter = Jitter::from_time();
    goto_publish(page).await;
    wait_publish_page_ready(page).await;
    cdp::sleep_ms(jitter.between(600, 1_400)).await;
    let Some(video) = &plan.video else {
        return Err("视频笔记缺少 video 路径；未发布".to_owned());
    };
    // 默认就在「上传视频」tab：不点图文 tab。
    let events = spawn_event_log(page);
    let staging = UploadStaging::new()?;
    let staged = staging.stage(std::slice::from_ref(video))?;
    upload_video_file(page, &staged, log_dir).await?;
    let UploadProbe { url: url_now, .. } = log_after_upload_probe(page, log_dir, &plan.name).await;
    // 视频上传/转码比图片慢：给 120s 等标题框出现。
    if let Err(e) = wait_editor_ready(page, log_dir, &plan.name, &events, 120_000).await {
        return Err(format!("{e}（上传后即时 url={url_now}）"));
    }
    if stop_after_upload_requested(std::env::var("MOONPUB_XHS_STOP_AFTER_UPLOAD").ok()) {
        let shot = log_dir.join(format!("{}.uploaded.png", plan.name));
        let _ = cdp_with_timeout(cdp::shot(page, &shot), CDP_CALL_TIMEOUT_MS).await;
        return Err(format!(
            "已按 MOONPUB_XHS_STOP_AFTER_UPLOAD 停在视频编辑态；未填、未发布。截图：{}",
            shot.display()
        ));
    }
    cdp::sleep_ms(jitter.between(800, 1_800)).await;

    let title_ok = fill_field(page, TITLE_SELECTORS, &plan.title, &mut jitter).await;
    if !title_ok {
        return Err("找不到标题输入框（页面结构可能已变化）".to_owned());
    }
    cdp::sleep_ms(jitter.between(400, 900)).await;
    let body_ok = fill_field(page, CONTENT_SELECTORS, &plan.body, &mut jitter).await;
    if !body_ok {
        return Err("找不到正文输入框（页面结构可能已变化）".to_owned());
    }
    cdp::sleep_ms(jitter.between(1_000, 2_200)).await;
    if !wait_publish_ready(page, &mut jitter).await {
        return Err("等待发布按钮可点击超时（内容可能未就绪）；未发布".to_owned());
    }
    prepare_before_publish(page, &mut jitter).await;

    let url_before = page.url().await.unwrap_or(None).unwrap_or_default();
    let clicked = click_publish_button(page, &mut jitter, &url_before).await
        || find_and_human_click(page, PUBLISH_XPATH, &mut jitter).await;
    if !clicked {
        return Err("找不到发布按钮；未发布，请到浏览器里确认".to_owned());
    }
    let (outcome, url_after) = wait_for_publish_outcome(page, &url_before, &mut jitter).await;
    let screenshot = log_dir.join(format!("{}.png", plan.name));
    cdp::shot(page, &screenshot).await;
    if outcome == PublishOutcome::LoginExpired {
        return Err(format!(
            "点击发布后登录态失效（被踢回登录页），可能未发布；请到小红书后台确认。截图：{}",
            screenshot.display()
        ));
    }
    let published = outcome == PublishOutcome::Succeeded;
    if !published {
        let where_to = if url_after == url_before {
            "仍停在发布页".to_owned()
        } else {
            format!("已跳转到 {url_after}，但没有发布成功标志（可能存成了草稿）")
        };
        println!(
            "  ⚠ 已点击发布，{where_to}；按「未确认」处理，请到小红书后台核实（截图：{}）",
            screenshot.display()
        );
    }
    Ok(PublishReceipt {
        note: plan.name.clone(),
        url_after,
        screenshot,
        published,
    })
}

/// 上传完成瞬间的页面快照：等待编辑态失败时把它带进错误信息。
struct UploadProbe {
    url: String,
    alive: bool,
    upload_hits: usize,
    inputs_brief: String,
}

/// 上传刚完成时抓一次页面现场并落 `<name>.immediate.json`（2026-12-12 即时诊断）。
async fn log_after_upload_probe(page: &Page, log_dir: &Path, name: &str) -> UploadProbe {
    let url_now = cdp_with_timeout(page.url(), CDP_CALL_TIMEOUT_MS)
        .await
        .and_then(Result::ok)
        .flatten()
        .unwrap_or_else(|| "?".to_owned());
    let probe_raw = cdp_with_timeout(page.evaluate(probe_script().as_str()), CDP_CALL_TIMEOUT_MS)
        .await
        .and_then(Result::ok)
        .and_then(|v| v.value().and_then(|v| v.as_str().map(str::to_owned)))
        .unwrap_or_default();
    let file_inputs_raw = cdp_with_timeout(page.evaluate(file_inputs_js()), CDP_CALL_TIMEOUT_MS)
        .await
        .and_then(Result::ok)
        .and_then(|v| v.value().and_then(|v| v.as_str().map(str::to_owned)))
        .unwrap_or_default();
    let file_inputs_v: serde_json::Value =
        serde_json::from_str(&file_inputs_raw).unwrap_or_default();
    let inputs_brief = file_inputs_v
        .as_array()
        .map(|a| {
            a.iter()
                .map(|f| {
                    format!(
                        "accept={} files={} marked={} shadow={}",
                        f["accept"].as_str().unwrap_or(""),
                        f["file_count"].as_i64().unwrap_or(-1),
                        f["marked"].as_bool().unwrap_or(false),
                        f["in_shadow"].as_bool().unwrap_or(false),
                    )
                })
                .collect::<Vec<_>>()
                .join(" | ")
        })
        .unwrap_or_default();
    let probe_v: serde_json::Value = serde_json::from_str(&probe_raw).unwrap_or_default();
    let count_hit = |key: &str| -> usize {
        probe_v
            .get(key)
            .and_then(|a| a.as_array())
            .map(|a| {
                a.iter()
                    .filter(|h| h["count"].as_u64().unwrap_or(0) > 0)
                    .count()
            })
            .unwrap_or(0)
    };
    let title_hits_now = count_hit("title_fields");
    let content_hits_now = count_hit("content_fields");
    let upload_hits_now = count_hit("upload");
    let alive_now = !probe_raw.is_empty();
    println!(
        "  · 上传后即时状态：url={url_now} JS存活={alive_now} 上传框命中={upload_hits_now} 标题框命中={title_hits_now} 正文框命中={content_hits_now}"
    );
    if !inputs_brief.is_empty() {
        println!("  · file input 现场：{inputs_brief}");
    }
    let _ = std::fs::write(
        log_dir.join(format!("{name}.immediate.json")),
        format!(
            "{}\n",
            serde_json::json!({
                "url": url_now, "js_alive": alive_now,
                "upload_hits": upload_hits_now, "title_hits": title_hits_now,
                "content_hits": content_hits_now, "probe_raw": probe_v,
                "file_inputs": file_inputs_v
            })
        ),
    );
    UploadProbe {
        url: url_now,
        alive: alive_now,
        upload_hits: upload_hits_now,
        inputs_brief,
    }
}

/// 排障后门：`MOONPUB_XHS_DUMP_DOM=<path>` 在发布前落盘页面 HTML。
async fn dump_dom_if_requested(page: &Page) {
    let Some(path) = std::env::var_os("MOONPUB_XHS_DUMP_DOM") else {
        return;
    };
    let html = page
        .evaluate("document.documentElement.outerHTML")
        .await
        .ok()
        .and_then(|v| v.value().and_then(|x| x.as_str().map(str::to_owned)))
        .unwrap_or_default();
    if !html.is_empty() {
        std::fs::write(&path, &html).ok();
        println!("  · 页面 DOM 已写到 {}", Path::new(&path).display());
    }
}

/// 点发布后轮询落地状态，直到拿到明确结果、轮询预算用完，或扫码验证超时。
///
/// 只有看见「扫码验证」遮罩才延长等待：人是此刻才知道要扫码，默认 15 秒不够掏手机。
/// 验证通过后遮罩消失，但刚才那下「发布」被验证拦掉了、并没发出去：必须再点一次发布
/// （真机 2026-12-15 截图：验完回到发布页，「暂存离开 / 发布」都在）。
pub(crate) async fn wait_for_publish_outcome(
    page: &Page,
    url_before: &str,
    jitter: &mut Jitter,
) -> (PublishOutcome, String) {
    let mut outcome = PublishOutcome::Unconfirmed;
    let mut url_after = url_before.to_owned();
    let mut polls = 0u32;
    let mut verify_deadline: Option<std::time::Instant> = None;
    let mut verify_seen = false;
    let mut verify_cleared_polls = 0u8;
    let mut reposts = 0u8;
    loop {
        let verify_pending = verify_deadline.is_some_and(|at| std::time::Instant::now() < at);
        if publish_poll_done(polls, verify_pending) {
            break;
        }
        polls += 1;
        cdp::sleep_ms(jitter.between(900, 1_600)).await;
        let raw = page
            .evaluate(publish_state_js().as_str())
            .await
            .ok()
            .and_then(|v| v.value().and_then(|x| x.as_str().map(str::to_owned)))
            .unwrap_or_default();
        if raw.is_empty() {
            continue;
        }
        let state: serde_json::Value = serde_json::from_str(&raw).unwrap_or_default();
        url_after = state["url"].as_str().unwrap_or(url_before).to_owned();
        outcome = classify_publish(
            url_before,
            &url_after,
            state["success"].as_bool() == Some(true),
        );
        if outcome != PublishOutcome::Unconfirmed {
            break;
        }
        if state["verify"].as_bool() == Some(true) {
            verify_seen = true;
            verify_cleared_polls = 0;
            if verify_deadline.is_none() {
                println!(
                    "  ⚠ 平台弹出「扫码验证」：请在浏览器窗口里用小红书 App 扫码，最多等 {PUBLISH_VERIFY_WAIT_SECS} 秒…"
                );
                verify_deadline = Some(
                    std::time::Instant::now()
                        + std::time::Duration::from_secs(PUBLISH_VERIFY_WAIT_SECS),
                );
            }
            continue;
        }
        if verify_seen && reposts < 2 {
            verify_cleared_polls += 1;
            // 遮罩消失后留一拍再点，避免点在关闭动画里的残留遮罩上。
            if verify_cleared_polls >= 2 {
                let now_url = page.url().await.unwrap_or(None).unwrap_or_default();
                let again = click_publish_button(page, jitter, &now_url).await
                    || find_and_human_click(page, PUBLISH_XPATH, jitter).await;
                println!(
                    "  · 扫码验证已通过，重新点击发布：{}",
                    if again { "已点" } else { "没点到按钮" }
                );
                reposts += 1;
                verify_deadline = None;
                verify_cleared_polls = 0;
                polls = 0; // 重新给一轮默认轮询预算
            }
        }
    }
    (outcome, url_after)
}

/// 构造一次性 DOM 探测脚本：选择器与上面的常量表共用同一来源，避免漂移。
/// 递归遍历 shadow DOM；返回 JSON 字符串（沿用项目内 evaluate 的既有模式）。
fn probe_script() -> String {
    let upload = serde_json::to_string(UPLOAD_SELECTORS).unwrap_or_else(|_| "[]".to_owned());
    let title = serde_json::to_string(TITLE_SELECTORS).unwrap_or_else(|_| "[]".to_owned());
    let content = serde_json::to_string(CONTENT_SELECTORS).unwrap_or_else(|_| "[]".to_owned());
    let publish = serde_json::to_string(PUBLISH_XPATH).unwrap_or_else(|_| "[]".to_owned());
    format!(
        r#"(() => {{
          const desc = (el) => {{
            if (!el) return null;
            const tag = (el.tagName || '?').toLowerCase();
            const id = el.id ? '#' + el.id : '';
            const cls = ((el.getAttribute('class') || '').trim().match(/\S+/g) || []).slice(0, 3).map(c => '.' + c).join('');
            const ph = el.getAttribute('placeholder');
            const ce = el.getAttribute('contenteditable');
            const dis = el.hasAttribute('disabled') || el.getAttribute('aria-disabled') === 'true';
            return tag + id + cls + (ph ? ' placeholder=' + JSON.stringify(ph) : '') + (ce ? ' editable=' + ce : '') + (dis ? ' DISABLED' : '');
          }};
          const roots = [];
          const walk = (root) => {{
            roots.push(root);
            let all;
            try {{ all = root.querySelectorAll('*'); }} catch (e) {{ return; }}
            for (let i = 0; i < all.length; i++) {{
              if (all[i].shadowRoot) walk(all[i].shadowRoot);
            }}
          }};
          walk(document);
          const css = (sels) => sels.map((sel) => {{
            let count = 0; let sample = null;
            for (const r of roots) {{
              try {{
                const els = r.querySelectorAll(sel);
                count += els.length;
                if (!sample && els.length) sample = desc(els[0]);
              }} catch (e) {{}}
            }}
            return {{ selector: sel, count: count, sample: sample }};
          }});
          const xpath = (sels) => sels.map((sel) => {{
            let count = 0; let sample = null;
            for (const r of roots) {{
              try {{
                const res = document.evaluate(sel, r, null, XPathResult.ORDERED_NODE_SNAPSHOT_TYPE, null);
                count += res.snapshotLength;
                if (!sample && res.snapshotLength) sample = desc(res.snapshotItem(0));
              }} catch (e) {{}}
            }}
            return {{ selector: sel, count: count, sample: sample }};
          }});
          // tab 候选：列出所有文本为「上传图文/上传视频」的元素真身，
          // 供真机适配判断该用哪个标签、是否在 shadow root、坐标在哪。
          const tabs = [];
          for (const r of roots) {{
            let all;
            try {{ all = r.querySelectorAll('*'); }} catch (e) {{ continue; }}
            for (let i = 0; i < all.length; i++) {{
              const e = all[i];
              const t = (e.textContent || '').trim();
              if (t !== '上传图文' && t !== '上传视频' && t !== '写长文') continue;
              if (e.children.length !== 0) continue;  // 只看叶子文本节点
              const rc = e.getBoundingClientRect();
              tabs.push({{
                text: t,
                tag: (e.tagName || '?').toLowerCase(),
                cls: ((e.getAttribute('class') || '').trim().match(/\\S+/g) || []).slice(0,3).join('.'),
                visible: e.offsetParent !== null,
                in_shadow: r !== document,
                rect: {{ x: Math.round(rc.x), y: Math.round(rc.y), w: Math.round(rc.width), h: Math.round(rc.height) }}
              }});
            }}
          }}
          let wd = false;
          try {{ wd = !!navigator.webdriver; }} catch (e) {{}}
          return JSON.stringify({{
            url: location.href,
            page_title: document.title,
            logged_in: !/login/i.test(location.href),
            webdriver: wd,
            upload: css({upload}),
            title_fields: css({title}),
            content_fields: css({content}),
            publish_buttons: xpath({publish}),
            tabs: tabs
          }});
        }})()"#,
        upload = upload,
        title = title,
        content = content,
        publish = publish,
    )
}

/// 单条 CDP 事件详情保留的字符上限：现场要能放进一个 JSON 行里读。
const EVENT_DETAIL_MAX: usize = 400;

/// 单次 CDP 调用的超时上限。
/// 真机 2026-12-12：页面崩溃后 `url()` / `evaluate()` / `find_element()` 可能**永不返回**，
/// 没有超时整条流程会挂死（当次就是这么卡住的，事件日志也没落盘）。
const CDP_CALL_TIMEOUT_MS: u64 = 5_000;

/// 诊断开关：进到图文编辑态就停，不填、不发。
/// 真机 2026-12-12：上传后渲染进程崩溃（`ERR_BLOB_REFERENCED_FILE_UNAVAILABLE`），
/// 要做路径 / 时机对照实验，而对照实验不能真的把笔记发出去。
/// 截图叫 `<note>.uploaded.png`，按 xhs-evidence 判据不算发布证据。
fn stop_after_upload_requested(raw: Option<String>) -> bool {
    matches!(raw, Some(v) if !v.is_empty() && v != "0")
}

/// 给单次 CDP 调用套超时：超时返回 `None`，由调用方按「页面失联」处理。
async fn cdp_with_timeout<T>(fut: impl std::future::Future<Output = T>, ms: u64) -> Option<T> {
    tokio::time::timeout(Duration::from_millis(ms), fut)
        .await
        .ok()
}

/// 事件日志一行：时间戳 + 事件名 + 截断后的详情（纯函数，便于单测）。
fn event_line(ts_ms: u128, label: &str, detail: &str) -> String {
    let trimmed: String = detail.chars().take(EVENT_DETAIL_MAX).collect();
    let suffix = if detail.chars().count() > EVENT_DETAIL_MAX {
        "…"
    } else {
        ""
    };
    format!("{ts_ms} {label} {trimmed}{suffix}")
}

fn now_millis() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

/// 采集页面上每个 file input 的真实状态（纯函数 JS，只读）。
/// 真机 2026-12-12：上传后页面在等待期间失联，必须先钉死「图片到底塞给了谁、
/// 挂上了没有」——accept / files.length / 是否被标记 / 是否在 shadow root。
fn file_inputs_js() -> &'static str {
    r#"(() => {
      const roots = [];
      const walk = (r) => { roots.push(r); let a; try { a = r.querySelectorAll('*'); } catch(e){ return; }
        for (let i=0;i<a.length;i++) if (a[i].shadowRoot) walk(a[i].shadowRoot); };
      walk(document);
      const out = [];
      for (const r of roots) for (const el of r.querySelectorAll('input[type=file]')) {
        const rc = el.getBoundingClientRect();
        out.push({
          accept: el.getAttribute('accept') || '',
          cls: el.getAttribute('class') || '',
          multiple: !!el.multiple,
          visible: el.offsetParent !== null,
          in_shadow: r !== document,
          marked: el.getAttribute('data-moonpub-upload') === '1',
          file_count: el.files ? el.files.length : -1,
          file_names: el.files ? Array.from(el.files).slice(0, 3).map(f => f.name) : [],
          rect: { x: Math.round(rc.x), y: Math.round(rc.y), w: Math.round(rc.width), h: Math.round(rc.height) }
        });
      }
      return JSON.stringify(out);
    })()"#
}

/// 订阅关键 CDP 事件并按时间戳记进共享缓冲（只读：不点击、不填、不发）。
/// 页面崩溃 / 导航 / 控制台报错都要留痕：2026-12-12 真机是「上传后 30 秒内
/// 页面失联」，只看最终状态分不清崩溃、跳转还是 target 被换。
fn spawn_event_log(page: &Page) -> Arc<Mutex<Vec<String>>> {
    let log: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    {
        // Log domain 默认不推送，必须先 enable；失败不影响其它事件。
        let page = page.clone();
        tokio::spawn(async move {
            let _ = page.execute(LogEnableParams::default()).await;
        });
    }
    macro_rules! watch {
        ($ty:ty, $label:literal) => {{
            let log = Arc::clone(&log);
            let page = page.clone();
            tokio::spawn(async move {
                let Ok(mut stream) = page.event_listener::<$ty>().await else {
                    return;
                };
                while let Some(ev) = stream.next().await {
                    let detail = format!("{ev:?}");
                    if let Ok(mut g) = log.lock() {
                        g.push(event_line(now_millis(), $label, &detail));
                    }
                }
            });
        }};
    }
    watch!(EventTargetCrashed, "targetCrashed");
    watch!(EventFrameNavigated, "frameNavigated");
    watch!(EventFrameDetached, "frameDetached");
    watch!(EventExceptionThrown, "exceptionThrown");
    watch!(EventEntryAdded, "log.entryAdded");
    log
}

/// 把采样时间线 + CDP 事件写进 `<note>.watch.json`（只读诊断产物）。
fn write_watch(
    log_dir: &Path,
    note: &str,
    samples: &[serde_json::Value],
    events: &Arc<Mutex<Vec<String>>>,
    lost_at_ms: Option<u64>,
) {
    let cdp_events: Vec<String> = events.lock().map(|g| g.clone()).unwrap_or_default();
    let body = serde_json::json!({
        "lost_at_ms": lost_at_ms,
        "sample_count": samples.len(),
        "samples": samples,
        "cdp_events": cdp_events,
    });
    let _ = std::fs::write(
        log_dir.join(format!("{note}.watch.json")),
        format!("{body}\n"),
    );
}

/// 等图文编辑态（标题框出现），同时密集采样页面存活状态。
/// 真机 2026-12-12：上传后页面在等待期间失联（`url()` 为空、`evaluate` 失败、
/// 截图写不出来），只看 30 秒后的最终状态无法知道「什么时候、因为什么失联」。
/// 这里每 500ms 采一次；一旦失联立刻抓现场并返回，把时间线写进 `<note>.watch.json`。
async fn wait_editor_ready(
    page: &Page,
    log_dir: &Path,
    note: &str,
    events: &Arc<Mutex<Vec<String>>>,
    timeout_ms: u64,
) -> Result<(), String> {
    let started = std::time::Instant::now();
    let mut samples: Vec<serde_json::Value> = Vec::new();
    let mut lost_at: Option<u64> = None;
    let mut last_url = "?".to_owned();
    loop {
        let t_ms = started.elapsed().as_millis() as u64;
        // 页面崩溃后这些调用可能永不返回，必须带超时，否则整条流程挂死。
        let url = match cdp_with_timeout(page.url(), CDP_CALL_TIMEOUT_MS).await {
            Some(Ok(Some(u))) => Some(u),
            _ => None,
        };
        if let Some(u) = &url {
            last_url = u.clone();
        }
        let js_alive = matches!(
            cdp_with_timeout(page.evaluate("1+1"), CDP_CALL_TIMEOUT_MS).await,
            Some(Ok(_))
        );
        let editor_hit = matches!(
            cdp_with_timeout(
                page.find_element(EDITOR_READY_SELECTOR),
                CDP_CALL_TIMEOUT_MS
            )
            .await,
            Some(Ok(_))
        );
        samples.push(serde_json::json!({
            "t_ms": t_ms,
            "url": url,
            "js_alive": js_alive,
            "editor_hit": editor_hit,
        }));
        if editor_hit && js_alive {
            write_watch(log_dir, note, &samples, events, None);
            return Ok(());
        }
        if !js_alive || url.is_none() {
            lost_at = Some(t_ms);
            break;
        }
        if t_ms >= timeout_ms {
            break;
        }
        cdp::sleep_ms(500).await;
    }
    // 先把时间线与 CDP 事件落盘，再去抓现场：抓现场本身可能挂住，
    // 事件日志丢了就再也拿不回来。
    write_watch(log_dir, note, &samples, events, lost_at);
    let diag = dump_upload_diag(page, log_dir, note).await;
    let ev_count = events.lock().map(|g| g.len()).unwrap_or(0);
    let watch_path = log_dir.join(format!("{note}.watch.json"));
    Err(match lost_at {
        Some(t) => format!(
            "上传图片后页面在 {t}ms 失联（最后 url={last_url}，JS 不再响应）；未填、未发布。采样 {} 次、CDP 事件 {ev_count} 条，见 {}。诊断现场：{diag}",
            samples.len(),
            watch_path.display()
        ),
        None => format!(
            "上传图片后 {timeout_ms}ms 内未进入图文编辑态（标题框没出现）；未填、未发布。采样 {} 次、CDP 事件 {ev_count} 条，见 {}。诊断现场：{diag}",
            samples.len(),
            watch_path.display()
        ),
    })
}

/// 上传后编辑态未出现时，抓取只读 DOM 诊断现场并落盘，返回给调用方拼进错误。
/// 复用 probe_script 的选择器清单，额外把上传 input 的 files 数量也记下来——
/// 这样能区分「图片没传进去」与「传进去了但编辑器没渲染」两种根因。
async fn dump_upload_diag(page: &Page, log_dir: &Path, note: &str) -> String {
    // probe_script() 返回一个 IIFE 字符串，evaluate 后得到 JSON 文本；
    // 不要把它当函数再调用一次（旧版在这里报 is not a function）。
    // 页面崩溃后 evaluate 可能永不返回，所以每一步都套超时。
    let probe_json = cdp_with_timeout(page.evaluate(probe_script().as_str()), CDP_CALL_TIMEOUT_MS)
        .await
        .and_then(Result::ok)
        .and_then(|v| v.value().and_then(|v| v.as_str().map(str::to_owned)))
        .unwrap_or_default();
    // 单独采集 file input 的图象 accept 与已挂文件数——这是本次根因的关键判据。
    let files_js = r#"(() => {
      const roots = [];
      const walk = (r) => { roots.push(r); let a; try { a = r.querySelectorAll('*'); } catch(e){ return; }
        for (let i=0;i<a.length;i++) if (a[i].shadowRoot) walk(a[i].shadowRoot); };
      walk(document);
      const out = [];
      for (const r of roots) for (const el of r.querySelectorAll('input[type=file]'))
        out.push({ cls: el.getAttribute('class'), file_count: el.files ? el.files.length : -1, accept: el.getAttribute('accept') });
      return JSON.stringify(out);
    })()"#;
    let files_raw = cdp_with_timeout(page.evaluate(files_js), CDP_CALL_TIMEOUT_MS)
        .await
        .and_then(Result::ok)
        .and_then(|v| v.value().and_then(|v| v.as_str().map(str::to_owned)))
        .unwrap_or_default();
    // 合并两份 JSON 落盘，便于人工对照完整现场。
    let mut v: serde_json::Value = serde_json::from_str(&probe_json).unwrap_or_default();
    if let Ok(files) = serde_json::from_str::<serde_json::Value>(&files_raw) {
        v["file_inputs"] = files;
    }
    let raw = serde_json::to_string(&v).unwrap_or_else(|_| "{}".to_owned());
    let json_path = log_dir.join(format!("{note}.diag.json"));
    let png_path = log_dir.join(format!("{note}.diag.png"));
    let _ = std::fs::write(&json_path, raw.as_bytes());
    let _ = cdp_with_timeout(cdp::shot(page, &png_path), CDP_CALL_TIMEOUT_MS).await;

    // 从原始 JSON 里抽几个关键命中数，直接写进错误信息，省得再打开文件。
    let v: serde_json::Value = serde_json::from_str(&raw).unwrap_or_default();
    let hit = |key: &str| -> usize {
        v.get(key)
            .and_then(|a| a.as_array())
            .map(|a| {
                a.iter()
                    .filter(|h| h["count"].as_u64().unwrap_or(0) > 0)
                    .count()
            })
            .unwrap_or(0)
    };
    let files = v["file_inputs"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|f| f["file_count"].as_i64().unwrap_or(-1).to_string())
                .collect::<Vec<_>>()
                .join(",")
        })
        .unwrap_or_default();
    format!(
        "url={} 上传框命中={} 标题框命中={} 正文框命中={} file_inputs.files=[{}]，完整现场见 {} 与 {}",
        v["url"].as_str().unwrap_or("?"),
        hit("upload"),
        hit("title_fields"),
        hit("content_fields"),
        files,
        json_path.display(),
        png_path.display()
    )
}

/// 标注诊断结论：抽成纯函数便于单测（无需浏览器）。
fn probe_verdict(report: &mut XhsProbeReport) {
    let checks = [
        ("图片上传", report.upload.iter().any(|h| h.count > 0)),
        ("标题输入", report.title_fields.iter().any(|h| h.count > 0)),
        (
            "正文编辑",
            report.content_fields.iter().any(|h| h.count > 0),
        ),
        (
            "发布按钮",
            report.publish_buttons.iter().any(|h| h.count > 0),
        ),
    ];
    let missing: Vec<String> = checks
        .iter()
        .filter(|(_, ok)| !*ok)
        .map(|(name, _)| (*name).to_owned())
        .collect();
    report.ready = missing.is_empty() && report.logged_in;
    report.missing = missing;
}

/// 只读诊断入口：登录并打开发布页，采集选择器命中情况；不填、不点、不发。
/// CLI 层保证 `--probe` 与 `--execute` 互斥，因此不存在误发风险。
pub fn run_xhs_probe(opts: &XhsPublishOptions) -> Result<XhsProbeReport, String> {
    let headed = opts.headed;
    let temporary = opts.temporary_profile;
    cdp::run(async move {
        let mut guard = open_browser(headed, temporary).await?;
        ensure_login(&mut guard, headed).await?;
        goto_publish(&guard.page).await;
        // 等发布页关键元素出现；超时也继续采集，让用户看到真实 DOM 情况。
        let _ = cdp::wait_css(&guard.page, "input[type=file]", 15_000).await;
        cdp::sleep_ms(900).await;
        let script = probe_script();
        let raw = guard
            .page
            .evaluate(script.as_str())
            .await
            .ok()
            .and_then(|v| v.value().and_then(|v| v.as_str().map(str::to_owned)))
            .unwrap_or_default();
        if raw.is_empty() {
            return Err("发布页 DOM 探测失败：页面未返回诊断数据".to_owned());
        }
        let mut report: XhsProbeReport =
            serde_json::from_str(&raw).map_err(|e| format!("解析探测结果失败: {e}"))?;
        report.risk_notice =
            "probe 只读诊断：已登录并访问发布页，但未填写、未点击、未发布任何内容。".to_owned();
        probe_verdict(&mut report);
        Ok(report)
    })
}

/// `run_xhs_publish` 的失败分两段，段名决定报错该指向哪里去修。
///
/// 混成一条 `String` 的代价在 2026-12-14 真机撞到了：台账拒绝发布（Chrome 根本没启动）
/// 被上层打印成 `browser automation failed`，于是整轮排障都花在浏览器上。这里把两段
/// 拆开：`Preflight` 只在 `cdp::run` 之前产生，`Browser` 只在之后产生——这条边界由函数
/// 体里 `cdp::run` 的调用位置保证，不靠口头约定。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum XhsPublishError {
    /// 开浏览器之前的本地阶段：包预检、合规门禁、台账指纹与拒绝。
    Preflight(String),
    /// cdp 会话里的阶段：启动 Chrome、登录态、上传、填表、点发布。
    Browser(String),
}

/// 开浏览器之前的台账预筛：把「同一份内容发过了」「24 小时额度用尽」的篇目摘掉，
/// 命中项写进 `report.skipped`，返回 `(待发篇目, 内容指纹)`。
/// 只查本次运行之前的台账：同一个包里的多篇共享同一个源指纹，不能互相拦。
fn filter_publishable_notes(
    notes: &[NotePlan],
    ledger: &Ledger,
    cap: usize,
    bypass: bool,
    source_fp: Option<&str>,
    report: &mut XhsReport,
) -> Result<Vec<(NotePlan, String)>, XhsPublishError> {
    let mut pending: Vec<(NotePlan, String)> = Vec::new();
    let mut refusals: Vec<String> = Vec::new();
    for plan in notes {
        let mut media = plan.images.clone();
        if let Some(video) = &plan.video {
            media.push(video.clone());
        }
        let fingerprint = xhs_ledger::plan_fingerprint(&plan.title, &plan.body, &media)
            .map_err(XhsPublishError::Preflight)?;
        if !bypass
            && let Some(reason) =
                ledger.decide(&fingerprint, source_fp, xhs_ledger::unix_now(), cap)
        {
            let reason_text = reason.text();
            println!("⏭ 跳过 {}：{reason_text}", plan.name);
            report.skipped.push(SkippedNote {
                note: plan.name.clone(),
                code: reason.code().to_owned(),
                reason: reason_text.clone(),
            });
            refusals.push(format!("{}：{reason_text}", plan.name));
            continue;
        }
        pending.push((plan.clone(), fingerprint));
    }
    if pending.is_empty() {
        // 一篇都没发：不是「成功」，必须让调用方拿到非零结果，否则调度器
        // 会以为发过了。原因逐条带出去，不吞掉。
        return Err(XhsPublishError::Preflight(format!(
            "台账拒绝发布，本次未打开发布页：\n  {}",
            refusals.join("\n  ")
        )));
    }
    Ok(pending)
}

/// 执行入口：先预检（纯本地、无副作用），通过后才碰浏览器。
pub fn run_xhs_publish(opts: &XhsPublishOptions) -> Result<XhsReport, XhsPublishError> {
    let mut report = plan_package(&opts.package, opts.note.as_deref(), opts.all)
        .map_err(XhsPublishError::Preflight)?;
    if !report.passed {
        return Err(XhsPublishError::Preflight(
            "合规包门禁未通过，见 notes[].passed；拒绝发布".to_owned(),
        ));
    }
    // 发布侧硬拒：AI 生成内容（平台治理公告禁止自动发布）与广告法高危词（极限词/承诺效果）
    // 都在碰浏览器之前拒绝 `--execute`；预检仍可跑，让人看得到 warnings 与 `copy_risk_high`。
    if opts.execute
        && let Some(reason) = execute_refusal(&report)
    {
        return Err(XhsPublishError::Preflight(reason));
    }
    if !opts.execute {
        // dry-run 也要如实反映踩坑预检：errors 非空即不通过，而不是只打警告放行。
        report.passed = report.pitfall_errors.is_empty();
        report.mode = "preflight-only";
        return Ok(report);
    }

    println!("⚠ {RISK_NOTICE}");
    let log_dir = opts.package.join("publish-log");
    let interval = publish_interval_secs();
    let notes = report.notes.clone();
    let headed = opts.headed;
    let temporary = opts.temporary_profile;

    // 台账：把「同一份内容发过了」「24 小时额度用尽」的篇目在开浏览器之前摘掉。
    // 真机 2026-12-11 的事故就是命令跑了两遍、同一篇在账号里出现两次——
    // 这件事没有任何代码挡得住，因为「发过没有」这个事实只存在于账号里，
    // 必须由我们自己记下来。
    let ledger_path = xhs_ledger::ledger_path();
    let (mut ledger, ledger_warning) = Ledger::load(&ledger_path);
    if let Some(warning) = ledger_warning {
        println!("  ⚠ {warning}");
    }
    let bypass = xhs_ledger::ignore_ledger();
    if bypass {
        println!(
            "  ⚠ {}=1：本次绕过台账检查，同一份内容可能被重复发布",
            xhs_ledger::IGNORE_ENV
        );
    }
    // 源级去重：同一份源素材重新分批、改标题正文后内容指纹全变，但合规包里的
    // source_fingerprint 不变。2026-12-15 真机就是在这里漏掉了 12-11 已发过的
    // 同一批照片。
    let source_fp = package_source_fingerprint(&opts.package);
    let pending = filter_publishable_notes(
        &notes,
        &ledger,
        xhs_ledger::daily_cap(),
        bypass,
        source_fp.as_deref(),
        &mut report,
    )?;

    cdp::run(async move {
        let mut guard = open_browser(headed, temporary).await?;
        ensure_login(&mut guard, headed).await?;
        for (idx, (plan, fingerprint)) in pending.iter().enumerate() {
            if idx > 0 {
                println!("▶ 冷却 {interval} 秒（低频保护）…");
                tokio::time::sleep(Duration::from_secs(interval)).await;
            }
            if plan.video.is_some() {
                println!("▶ 发布 {}（视频）…", plan.name);
            } else {
                println!("▶ 发布 {}（{} 张图）…", plan.name, plan.image_count);
            }
            let receipt = publish_one(&mut guard, plan, &log_dir).await?;
            // 只把「确认发布成功」的入账。判据是「未确认」时不记——那一篇人工核实
            // 后还需要能重试，把「可能发出去」当「已发」会让真正该补发的一条永远发不出去。
            // 这里走中立回执的 `published()` 而不是直读字段，是为了让「算不算发出去了」
            // 全仓库只有一种定义（见 `PublishReceipt::neutral`）；映射由
            // `xhs_receipt_neutral_mapping_never_inflates_published` 钉住，反向的红是
            // 重复发布（台账不记）或永远发不出（台账错记）。
            if receipt.neutral().published() {
                ledger.record(LedgerEntry {
                    fingerprint: fingerprint.clone(),
                    source_fingerprint: source_fp.clone(),
                    note: plan.name.clone(),
                    title: plan.title.clone(),
                    url: receipt.url_after.clone(),
                    at: xhs_ledger::unix_now(),
                });
                if let Err(e) = ledger.save(&ledger_path) {
                    // 已经发出去了，不能因为台账写不进去就报失败；但必须吼出来，
                    // 否则下一次会重复发。
                    println!(
                        "  ⚠ 台账写入失败（{e}）；下次运行可能重复发布这一条，请手动记一条：\
                         {} / {}",
                        plan.name, receipt.url_after
                    );
                }
            }
            report.receipts.push(receipt);
        }
        // 如实呈现：只有全部 receipt 拿到发布成功证据才报 published，
        // 否则报 unconfirmed，绝不把"点了但没确认"写成"已发布"。
        let all_published = report.receipts.iter().all(|r| r.neutral().published());
        report.passed = all_published;
        report.mode = if all_published {
            "published"
        } else {
            "unconfirmed"
        };
        Ok(report)
    })
    .map_err(XhsPublishError::Browser)
}

#[cfg(test)]
mod tests {
    use super::{
        CONTENT_SELECTORS, CopyRiskFinding, DEFAULT_RESTORE_WAIT_SECS, EDITOR_READY_SELECTOR,
        EVENT_DETAIL_MAX, IMAGE_TAB_LABEL, Jitter, KEY_DELAY_MAX_MS, KEY_DELAY_MIN_MS, MAX_IMAGES,
        MAX_TITLE_UNITS, MIN_INTERVAL_SECS, MOUSE_STEP_MAX_MS, MOUSE_STEP_MIN_MS, NotePlan,
        ONBOARDING_DISMISS_LABELS, PUBLISH_CLICK_RATIOS, PUBLISH_LABEL, PUBLISH_POINT_RATIOS,
        PUBLISH_POLL_ROUNDS, PUBLISH_SUCCESS_TEXTS, PUBLISH_SUCCESS_URL_MARKERS,
        PUBLISH_VERIFY_TEXTS, PUBLISH_XPATH, PUNCT_PAUSE_MAX_MS, PUNCT_PAUSE_MIN_MS, PathBuf,
        ProbeHit, PublishOutcome, PublishReceipt, RestoreFailure, SAVE_LABEL_MARKERS,
        TITLE_SELECTORS, UPLOAD_SELECTORS, UploadStaging, XhsProbeReport, XhsPublishError,
        XhsPublishOptions, cdp_with_timeout, classify_publish, dismiss_onboarding_js, event_line,
        execute_refusal, file_inputs_js, fill_field, find_and_human_click, image_tab_click_js,
        image_tab_probe_js, is_pause_punct, mark_image_upload_js, note_plan_passes, open_browser,
        original_modal_js, original_switch_js, package_source_fingerprint, parse_note_md,
        plan_package, plan_publish_clicks, probe_script, probe_verdict, publish_interval_secs,
        publish_points_js, publish_poll_done, publish_state_js, restore_nav_needs_retry,
        restore_wait_secs_from, run_xhs_publish, stop_after_upload_requested,
        temporary_profile_note, title_len, upload_images, xhs_launch_error_message, xhs_logged_in,
    };
    use crate::cdp;
    use std::path::Path;

    /// 四种恢复失败必须给出四种不同的下一步。
    ///
    /// 它们曾在 2026-12-14 被合写成一句「登录态不可用：请用 --headed 扫码」，
    /// 当天真正的原因是 SPA 不在 8 秒内稳定——但文案把人推向了「cookie 过期」，
    /// 于是连错三次。这条测试钉的是「原因不混」，不是具体措辞。
    #[test]
    fn every_restore_failure_names_its_own_next_step() {
        let file = Path::new("/home/u/.config/moonpub/xhs-session.json");
        let missing = RestoreFailure::Missing.hint(file, 25);
        let corrupt = RestoreFailure::Corrupt.hint(file, 25);
        let inject = RestoreFailure::InjectFailed.hint(file, 25);
        let timeout = RestoreFailure::NotLoggedIn.hint(file, 25);

        // 四条文案互不相同，且都指向真实文件（否则用户无法判断是不是自己那个）。
        let all = [
            missing.clone(),
            corrupt.clone(),
            inject.clone(),
            timeout.clone(),
        ];
        for message in &all {
            assert!(
                message.contains("xhs-session.json"),
                "文案没打出登录态文件路径: {message}"
            );
        }
        for (i, a) in all.iter().enumerate() {
            for b in all.iter().skip(i + 1) {
                assert_ne!(a, b, "两种失败原因给了同一条文案");
            }
        }

        // 没扫过码 → 指向 --headed，而不是让人去删一个不存在的文件。
        assert!(missing.contains("--headed"));
        assert!(!missing.contains("删掉"), "文件本来就不存在: {missing}");
        // 文件坏了 → 删了重来。
        assert!(corrupt.contains("删掉") && corrupt.contains("--headed"));
        // 注入失败 → 明说这不是登录态问题，并给出 profile 被占这个真实常见原因。
        assert!(inject.contains("profile") && inject.contains("--temporary-profile"));
        assert!(
            !inject.contains("重新扫码"),
            "cookie 没坏，不该先让人重扫: {inject}"
        );
        // 预算不够 / 真过期 → 两条路都给，并把秒数与环境变量名写出来。
        assert!(timeout.contains("25s"));
        assert!(timeout.contains("MOONPUB_XHS_RESTORE_WAIT_SECS"));
        assert!(timeout.contains("--headed"));
    }

    #[test]
    fn restore_failure_labels_are_distinct_and_non_empty() {
        let labels: Vec<&str> = [
            RestoreFailure::Missing,
            RestoreFailure::Corrupt,
            RestoreFailure::InjectFailed,
            RestoreFailure::NotLoggedIn,
        ]
        .iter()
        .map(|f| f.as_str())
        .collect();
        assert!(labels.iter().all(|l| !l.is_empty()));
        for (i, a) in labels.iter().enumerate() {
            for b in labels.iter().skip(i + 1) {
                assert_ne!(a, b);
            }
        }
    }

    /// 临时 profile 不再丢弃登录态，但必须把「隔离的是什么」说清。
    #[test]
    fn temporary_profile_note_only_fires_for_temporary_runs() {
        let note = temporary_profile_note(true).expect("temporary 运行要给出说明");
        assert!(
            note.contains("profile") && note.contains("xhs-session.json"),
            "{note}"
        );
        assert!(note.contains("下次"), "要说清下次要不要重扫: {note}");
        assert_eq!(temporary_profile_note(false), None, "正常运行不该多一句");
    }

    /// 同一 profile 被另一个 Chrome / moonpub 占住时，不能只丢一串裸 Chrome stderr。
    #[test]
    fn launch_error_maps_profile_lock_to_an_actionable_hint() {
        let profile = Path::new("/tmp/xhs-profile");
        for raw in [
            "SingletonLock: File exists (17)",
            "Failed to create a ProcessSingleton for your profile directory.",
        ] {
            let msg = xhs_launch_error_message(raw, profile);
            assert!(msg.contains("--temporary-profile"), "{msg}");
            assert!(msg.contains("/tmp/xhs-profile"), "{msg}");
            assert!(
                !msg.contains("SingletonLock: File exists"),
                "既有下一步就别再吐原始 stderr: {msg}"
            );
        }
        let other = xhs_launch_error_message("executable not found", profile);
        assert_eq!(other, "launch: executable not found");
    }

    #[test]
    fn restore_wait_budget_falls_back_when_env_is_unusable() {
        // 0 / 空串 / 非数字一律回到默认值：把 `=0` 当成「立刻超时」比不设更难查。
        assert_eq!(restore_wait_secs_from(None), DEFAULT_RESTORE_WAIT_SECS);
        assert_eq!(restore_wait_secs_from(Some("")), DEFAULT_RESTORE_WAIT_SECS);
        assert_eq!(
            restore_wait_secs_from(Some("  ")),
            DEFAULT_RESTORE_WAIT_SECS
        );
        assert_eq!(
            restore_wait_secs_from(Some("abc")),
            DEFAULT_RESTORE_WAIT_SECS
        );
        assert_eq!(restore_wait_secs_from(Some("0")), DEFAULT_RESTORE_WAIT_SECS);
        assert_eq!(
            restore_wait_secs_from(Some("-1")),
            DEFAULT_RESTORE_WAIT_SECS
        );
        // 默认值 >53 那条由常量旁边的 `const _: () = assert!(..)` 在编译期守住。
        assert_eq!(restore_wait_secs_from(Some("90")), 90);
        assert_eq!(restore_wait_secs_from(Some(" 42 ")), 42);
    }

    /// 2026-12-18 多 skill 实发：冷启动后恢复登录态，`goto_creator` 一次导航可能停在
    /// 空白页或先被弹到 `/login`，只等不重放会白等满预算；重放判据必须认出这些瞬时态，
    /// 又不能把已登录的创作者页拖进反复导航。
    #[test]
    fn restore_nav_needs_retry_detects_transient_navigation_states() {
        for transient in [
            "",
            "   ",
            "about:blank",
            "chrome://new-tab-page/",
            "https://creator.xiaohongshu.com/login",
            "https://creator.xiaohongshu.com/login?source=&redirectReason=401",
            "https://www.xiaohongshu.com/explore",
        ] {
            assert!(restore_nav_needs_retry(transient), "{transient:?}");
        }
        assert!(!restore_nav_needs_retry(
            "https://creator.xiaohongshu.com/new/home"
        ));
        assert!(!restore_nav_needs_retry(
            "https://creator.xiaohongshu.com/new/skill-hub"
        ));
    }

    /// 落地顺序第 1 步的验收线：引入中立回执**不许**改动 xhs 对外的字段名与顺序。
    ///
    /// 为什么单独钉这一条：方案原文写的是「先只让 xhs 的 `PublishReceipt` 别名过去，
    /// 语义不变」，但两个类型的粒度不同——xhs 的是「一篇笔记」（`note` / `screenshot`），
    /// 中立的是「一次平台发布动作」（`platform` / `execution` / `detail`）。做类型别名
    /// 必然改 wire，所以上线方式改成「转换 + wire 不变」。既然是转换，「wire 真的没变」
    /// 就不能只靠人自觉：改个字段名、加个 `skip_serializing_if`，读 `--json` 的脚本与
    /// 台账对账会静默断链。把完整 JSON 字面量钉在这，就是让这种改动当场红。
    #[test]
    fn xhs_receipt_wire_shape_is_never_renamed_by_the_contract() {
        let json = serde_json::to_string(&PublishReceipt {
            note: "note-01".to_string(),
            url_after: "https://www.xiaohongshu.com/explore/abc".to_string(),
            screenshot: PathBuf::from("publish-log/note-01.png"),
            published: true,
        })
        .unwrap();
        assert_eq!(
            json,
            r#"{"note":"note-01","url_after":"https://www.xiaohongshu.com/explore/abc","screenshot":"publish-log/note-01.png","published":true}"#,
            "xhs 回执的对外字段名/顺序变了：第 1 步的「字节级不变」不再成立"
        );
    }

    /// `neutral()` 的映射真值表，重点在「不得把 false 抬成 Published」。
    ///
    /// 这条测试不是装饰：台账入账判据从直读 `receipt.published` 改成
    /// `receipt.neutral().published()` 之后，映射反了就是「发出去了却不记」（下一轮
    /// 重复发，2026-12-11 的真机事故）或「未确认却记账」（该补发的那篇永远发不出去）。
    /// 边界：它只钉映射，不钉 `classify_publish` 怎么得出那个 bool——那是 id=10 的职责。
    #[test]
    fn xhs_receipt_neutral_mapping_never_inflates_published() {
        let receipt = |published: bool, url_after: &str| PublishReceipt {
            note: "note-01".to_string(),
            url_after: url_after.to_string(),
            screenshot: PathBuf::from("publish-log/note-01.png"),
            published,
        };

        let ok = receipt(true, "https://www.xiaohongshu.com/explore/abc").neutral();
        assert_eq!(ok.platform, "xhs");
        assert!(ok.published());
        assert_eq!(
            ok.url.as_deref(),
            Some("https://www.xiaohongshu.com/explore/abc")
        );
        // 空 url_after 是「页面未跳转」，不是可用链接；抬成 Some("") 下游会拿去展示。
        assert_eq!(receipt(true, "").neutral().url, None);

        let unverified = receipt(
            false,
            "https://creator.xiaohongshu.com/publish/publish?from=tab_switch",
        )
        .neutral();
        assert!(
            !unverified.published(),
            "未确认绝不能被抬成已发布：台账会漏记，下轮重复发"
        );
        assert_eq!(unverified.execution, crate::receipt::Execution::Previewed);

        // xhs 的两档输入都不会产出 PackageReady：它是「程序直发但需要人工核实」，
        // 不是「只能出包」。把拦下的篇目误归到这一档，会把失败洗成成功。
        for raw in [
            receipt(true, "https://www.xiaohongshu.com/explore/abc"),
            receipt(false, ""),
        ] {
            assert_ne!(
                raw.neutral().execution,
                crate::receipt::Execution::PackageReady
            );
        }
    }

    #[test]
    fn login_page_url_is_never_treated_as_logged_in() {
        // 真机诊断踩过的坑：登录页 URL 也含 creator.xiaohongshu.com，
        // 用「含域名」判成功会在没扫码时就误判登录完成。
        let login_urls = [
            "https://creator.xiaohongshu.com/login?source=&redirectReason=401",
            "https://creator.xiaohongshu.com/LOGIN?x=1",
            "https://creator.xiaohongshu.com/login",
        ];
        for u in login_urls {
            assert!(!xhs_logged_in(u), "{u} 是登录页，不能判已登录");
        }
        let logged_in_urls = [
            "https://creator.xiaohongshu.com/",
            "https://creator.xiaohongshu.com/publish/publish",
            "https://creator.xiaohongshu.com/home",
        ];
        for u in logged_in_urls {
            assert!(xhs_logged_in(u), "{u} 是登录后页面，应判已登录");
        }
        // 非创作者域名一律不算登录，避免别的站 URL 误命中。
        assert!(!xhs_logged_in("https://www.xiaohongshu.com/explore"));
        assert!(!xhs_logged_in("about:blank"));
    }

    /// 记录-回放对账：把 `parse_note_md` 的完整输出逐字录成表，重构前后必须一致。
    /// 覆盖：标题只取第一行 `# `、图片行丢弃、话题跨行去重保序（保留前导 `#`）、
    /// 纯 `#` 与 `##` 忽略、纯星号行清成空后丢弃、正文行里的 `#话题` 不当作标签行。
    #[test]
    fn parse_note_md_matches_the_recorded_golden_table() {
        const CASES: &[(&str, (&str, &str))] = &[
            ("", ("", "")),
            ("# 标题\n第一段\n", ("标题", "第一段")),
            ("## 二级标题\n正文", ("", "正文")),
            ("![图](a.png)\n", ("", "")),
            (
                "# 9月6日夜（1/2）\n第一句。\n\n**月亮**\n\n![月亮](images/01.jpg)\n\n#夜拍 #生活记录\n",
                ("9月6日夜（1/2）", "第一句。\n月亮\n#夜拍 #生活记录"),
            ),
            (
                "正文\n#夜拍 #夜拍 ## #a #b1 #夜拍\n",
                ("", "正文\n#夜拍 #a #b1"),
            ),
            ("# 标题一\n# 标题二\n**\n***\n正文\n", ("标题一", "正文")),
            (
                "正文\n#话题1 #话题2\n第二段\n#话题2 #话题3\n",
                ("", "正文\n第二段\n#话题1 #话题2 #话题3"),
            ),
            ("今天聊聊 #编程 这件事\n", ("", "今天聊聊 #编程 这件事")),
        ];
        for (input, expected) in CASES {
            let (title, body) = parse_note_md(input);
            assert_eq!(
                (title.as_str(), body.as_str()),
                *expected,
                "输入 `{input:?}` 的输出与录制表不一致"
            );
        }
    }

    #[test]
    fn parse_note_extracts_title_drops_images_and_keeps_tags() {
        let md = "# 9月6日夜（1/2）\n第一句。\n\n**月亮**\n\n![月亮](images/01.jpg)\n\n#夜拍 #生活记录\n";
        let (title, body) = parse_note_md(md);
        assert_eq!(title, "9月6日夜（1/2）");
        assert!(body.contains("第一句"));
        assert!(body.contains("月亮"));
        assert!(!body.contains("**"), "加粗标记应去掉: {body}");
        assert!(!body.contains("!["), "图片行不应进正文: {body}");
        // 话题必须保留：小红书靠正文里的 #话题 建立话题入口。
        assert!(body.contains("#夜拍"), "话题被丢弃: {body}");
        assert!(body.contains("#生活记录"), "话题被丢弃: {body}");
        // 话题统一收在正文最后一行。
        assert_eq!(body.lines().last(), Some("#夜拍 #生活记录"));
    }

    #[test]
    fn parse_note_skips_lines_that_become_empty_after_stripping_bold_markers() {
        // 真机弹的那条「不支持连续空行输入」的第一现场在这里，不在输入侧：
        // 只由 `*` 组成的行通过了「非空行」检查，`trim_matches('*')` 之后变成空串，
        // body.join("\n") 于是造出 `\n\n`。随机行序列（property_tests 里的
        // xhs_body_never_has_consecutive_blank_lines）先命中了它。
        let md = "# 标题\n第一段。\n**\n***\n第二段。\n";
        let (_, body) = parse_note_md(md);
        assert_eq!(body, "第一段。\n第二段。", "纯星号行必须整行丢掉: {body:?}");
        assert!(!body.contains("\n\n"), "不得出现连续空行: {body:?}");
    }

    #[test]
    fn parse_note_title_is_first_heading_only() {
        let (title, _) = parse_note_md("# 标题一\n# 标题二\n正文");
        assert_eq!(title, "标题一");
    }

    #[test]
    fn interval_respects_lower_bound() {
        assert!(publish_interval_secs() >= MIN_INTERVAL_SECS);
    }

    #[test]
    fn image_limit_is_eighteen() {
        assert_eq!(MAX_IMAGES, 18);
    }

    #[test]
    fn title_len_weights_ascii_at_half_a_character() {
        // 纯中文：一字一字，与 chars().count() 一致。
        assert_eq!(title_len("月"), 1);
        assert_eq!(title_len(&"月".repeat(MAX_TITLE_UNITS)), MAX_TITLE_UNITS);
        // 纯 ASCII：两个字符才记 1 字，所以 2×预算 个字母正好用满。
        assert_eq!(title_len(&"a".repeat(MAX_TITLE_UNITS * 2)), MAX_TITLE_UNITS);
        assert_eq!(
            title_len(&"a".repeat(MAX_TITLE_UNITS * 2 + 1)),
            MAX_TITLE_UNITS + 1
        );
        // 中英混排：10 汉字 + 20 半角 = 10 + 10 = 20。
        assert_eq!(
            title_len(&format!("{}abcdabcdabcdabcdabcd", "月".repeat(10))),
            20
        );
        // 空串不为负、也不被当成合法标题（空由 note_plan_passes 单独拒）。
        assert_eq!(title_len(""), 0);
    }

    #[test]
    fn title_len_counts_non_bmp_as_two_characters() {
        // emoji 是代理对：2 个 UTF-16 码元、各 4 字节 → 记 2 字，与平台一致。
        assert_eq!(title_len("🌙"), 2);
        assert_eq!(title_len("🇨🇳"), 4);
    }

    #[test]
    fn gate_uses_platform_title_budget_not_char_count() {
        // 30 个字母：数 chars 会误拒（30 > 20），按平台尺子只记 15 字，应当放行。
        let ascii30 = "a".repeat(30);
        assert_eq!(ascii30.chars().count(), 30);
        assert_eq!(title_len(&ascii30), 15);
        assert!(note_plan_passes(true, 3, &ascii30, "正文"));
        // 边界仍然精确：21 个汉字必须拒。
        assert!(note_plan_passes(true, 3, &"月".repeat(20), "正文"));
        assert!(!note_plan_passes(true, 3, &"月".repeat(21), "正文"));
        // 41 个字母 = 21 字，必须拒。
        assert!(!note_plan_passes(true, 3, &"a".repeat(41), "正文"));
    }

    #[test]
    fn jitter_is_deterministic_and_within_bounds() {
        // 同一种子必须复现同一序列；否则节奏不可测、不可调。
        let mut a = Jitter::seeded(0x1234_5678);
        let mut b = Jitter::seeded(0x1234_5678);
        for _ in 0..32 {
            assert_eq!(a.next_u64(), b.next_u64());
        }
        let mut j = Jitter::seeded(42);
        for _ in 0..200 {
            let k = j.key_delay();
            assert!((KEY_DELAY_MIN_MS..=KEY_DELAY_MAX_MS).contains(&k));
            let p = j.punct_pause();
            assert!((PUNCT_PAUSE_MIN_MS..=PUNCT_PAUSE_MAX_MS).contains(&p));
            let m = j.between(MOUSE_STEP_MIN_MS, MOUSE_STEP_MAX_MS);
            assert!((MOUSE_STEP_MIN_MS..=MOUSE_STEP_MAX_MS).contains(&m));
        }
    }

    #[test]
    fn jitter_between_handles_inverted_and_equal_bounds() {
        let mut j = Jitter::seeded(7);
        assert_eq!(j.between(5, 5), 5);
        // 防御分支：区间反转时返回下界，保证不 panic、结果确定。
        assert_eq!(j.between(9, 3), 9);
    }

    #[test]
    fn pause_punct_recognizes_chinese_and_english() {
        for c in ['。', '！', '？', '，', '、', '\n', '.', '!', '?', ','] {
            assert!(is_pause_punct(c), "{c} 应触发停顿");
        }
        for c in ['月', '亮', 'a', '1', ' '] {
            assert!(!is_pause_punct(c), "{c} 不应触发停顿");
        }
    }

    #[test]
    fn selectors_match_community_probe_findings() {
        // 选择器来自 xpzouying/xiaohongshu-mcp 2026-11 真机探测；
        // 固定这些断言，防止日后「优化」时改回会失效的 Quill 选择器。
        assert_eq!(UPLOAD_SELECTORS[0], "input.upload-input");
        assert_eq!(TITLE_SELECTORS[0], "div.d-input input");
        assert!(CONTENT_SELECTORS.iter().any(|s| s.contains("tiptap")));
        assert!(CONTENT_SELECTORS.iter().any(|s| s.contains("textbox")));
        // 发布按钮必须排除 disabled 状态，且覆盖新旧两版。
        assert!(PUBLISH_XPATH[0].contains("xhs-publish-btn"));
        assert!(PUBLISH_XPATH[0].contains("submit-disabled"));
        assert!(PUBLISH_XPATH[1].contains("bg-red"));
        assert!(PUBLISH_XPATH.iter().all(|s| !s.is_empty()));
        // 真机 2026-12-11 诊断：先切图文 tab 再传图才进入编辑态。
        assert_eq!(IMAGE_TAB_LABEL, "上传图文");
        assert_eq!(EDITOR_READY_SELECTOR, "div.d-input input");
        assert!(TITLE_SELECTORS.contains(&EDITOR_READY_SELECTOR));
    }

    #[test]
    fn image_tab_probe_detects_image_accept_and_walks_shadow_roots() {
        // 真机诊断 2026-12-12：视频 tab 的 file input accept 只有 .mp4/.mov/...，
        // 图文 tab 才有 image/* 或 .jpg/.png。探针必须按 accept 判断 tab 是否激活，
        // 而不是只看「点到了 tab 元素」——后者在 JS 合成 click 不生效时会误报。
        let js = image_tab_probe_js();
        assert!(js.contains("accept"), "按图片 accept 判断图文态: {js}");
        assert!(js.contains("image"), "识别 image/*: {js}");
        assert!(js.contains(".jpg"), "识别 .jpg: {js}");
        assert!(js.contains(".png"), "识别 .png: {js}");
        assert!(
            js.contains("shadowRoot"),
            "小红书用 shadow DOM，必须递归: {js}"
        );
        assert!(js.contains("input[type=file]"), "只查 file input: {js}");
        // 探针只读：不点击、不填、不上传、不提交。
        for bad in ["click(", "insertText", "setFileInputFiles", ".submit("] {
            assert!(!js.contains(bad), "探针不应含 {bad}: {js}");
        }
    }

    #[test]
    fn mark_image_upload_js_excludes_video_and_marks_image_input() {
        // 真机诊断 2026-12-12：视频 tab 的 input.upload-input accept=.mp4/.mov/...，
        // 图片塞进去标题框永不出现。选图片 input 必须按 accept 排除视频格式。
        let js = mark_image_upload_js();
        assert!(js.contains("mp4"), "排除 .mp4 视频 input: {js}");
        assert!(js.contains("video\\/"), "排除 video/*: {js}");
        assert!(js.contains("jpg"), "识别 .jpg 图片 input: {js}");
        assert!(js.contains("image\\/"), "识别 image/*: {js}");
        assert!(js.contains("offsetParent"), "只选可见的: {js}");
        assert!(js.contains("shadowRoot"), "递归 shadow DOM: {js}");
        assert!(js.contains("data-moonpub-upload"), "给命中者打标记: {js}");
        // 只打标记，不设置 files、不派发事件、不提交。
        for bad in ["setFileInputFiles", ".files =", ".click(", ".submit("] {
            assert!(!js.contains(bad), "标记脚本不应含 {bad}: {js}");
        }
    }

    #[test]
    fn original_modal_js_targets_checkbox_and_declare_button() {
        // 原创声明权益模态：必须点复选框本体（不是整行文字/协议链接），排除
        // unchecked 误判，并在按钮解除 disabled 后点「声明原创」。
        let js = original_modal_js();
        assert!(js.contains("d-checkbox-simulator"), "应点复选框本体: {js}");
        assert!(js.contains("声明原创"), "应找声明原创按钮: {js}");
        assert!(
            js.contains("!/unchecked/.test(c)"),
            "unchecked 不能算已勾选: {js}"
        );
        assert!(js.contains("btnEnabled"), "应等按钮可用: {js}");
        assert!(js.contains("原创声明"), "应按弹窗文案定位: {js}");
    }

    #[test]
    fn image_tab_click_js_skips_offscreen_duplicate() {
        // 真机诊断 2026-12-12：「上传图文」有 3 个 span，第一个被 translate 到
        // (-9710,-9910) 视口外。通用 cdp_click_text 会误点它导致页面异常。
        // 点击目标 JS 必须只挑坐标为正、面积最大的那个，交给 Rust 发 trusted 点击。
        let js = image_tab_click_js();
        assert!(js.contains("rc.x <= 0"), "排除屏幕外 x: {js}");
        assert!(js.contains("rc.y <= 0"), "排除屏幕外 y: {js}");
        assert!(js.contains("bestArea"), "取面积最大的候选: {js}");
        assert!(js.contains("上传图文"), "只点图文 tab: {js}");
        // JS 只返回坐标，不自己做 .click()——trusted 点击由 Rust 侧 page.click 发。
        assert!(!js.contains(".click()"), "点击交给 trusted CDP: {js}");
        assert!(js.contains("found:true"), "返回坐标给调用方: {js}");
    }

    #[test]
    fn event_line_truncates_long_detail_but_keeps_label_and_stamp() {
        // 现场要能放进一个 JSON 行里读：超长详情截断并打省略号，事件名与时间戳不能丢。
        let short = event_line(7, "targetCrashed", "Inspector.targetCrashed");
        assert_eq!(short, "7 targetCrashed Inspector.targetCrashed");
        let long_detail = "x".repeat(EVENT_DETAIL_MAX + 50);
        let line = event_line(9, "frameNavigated", &long_detail);
        assert!(
            line.starts_with("9 frameNavigated "),
            "前缀必须保留: {line}"
        );
        assert!(line.ends_with('…'), "超长详情要标省略号: {line}");
        assert_eq!(
            line.chars().count(),
            "9 frameNavigated ".chars().count() + EVENT_DETAIL_MAX + 1,
            "截断后长度固定"
        );
    }

    #[test]
    fn file_inputs_js_is_read_only_and_reports_accept_and_files() {
        // 真机 2026-12-12：上传后页面失联，必须能回答「图片塞给了谁、挂上了没有」。
        let js = file_inputs_js();
        assert!(js.contains("accept"), "记录 accept: {js}");
        assert!(js.contains("file_count"), "记录 files.length: {js}");
        assert!(js.contains("marked"), "记录是否被我们标记: {js}");
        assert!(js.contains("in_shadow"), "记录是否在 shadow root: {js}");
        assert!(
            js.contains("shadowRoot"),
            "小红书用 shadow DOM，必须递归: {js}"
        );
        // 只读：不点击、不填、不上传、不提交。
        for bad in ["click(", "setFileInputFiles", ".files =", ".submit("] {
            assert!(!js.contains(bad), "采集脚本不应含 {bad}: {js}");
        }
    }

    #[tokio::test]
    async fn cdp_with_timeout_returns_none_when_the_call_never_returns() {
        // 真机 2026-12-12：页面崩溃后 CDP 调用永不返回，没有超时整条流程会挂死。
        assert!(
            cdp_with_timeout(std::future::pending::<()>(), 20)
                .await
                .is_none()
        );
        assert_eq!(cdp_with_timeout(async { 7 }, 1_000).await, Some(7));
    }

    #[test]
    fn stop_after_upload_switch_only_fires_on_an_explicit_truthy_value() {
        // 诊断开关不能被空值或 "0" 意外打开——开了就停在编辑态，笔记发不出去。
        assert!(stop_after_upload_requested(Some("1".to_owned())));
        assert!(stop_after_upload_requested(Some("true".to_owned())));
        assert!(!stop_after_upload_requested(None));
        assert!(!stop_after_upload_requested(Some(String::new())));
        assert!(!stop_after_upload_requested(Some("0".to_owned())));
    }

    #[test]
    fn upload_staging_copies_bytes_and_lives_until_drop() {
        // 真机 2026-12-12：workspace 路径会让渲染进程读不到文件而崩溃，必须给副本。
        let src_dir =
            std::env::temp_dir().join(format!("moonpub-xhs-stage-src-{}", std::process::id()));
        std::fs::create_dir_all(&src_dir).unwrap();
        let src = src_dir.join("01.jpg");
        std::fs::write(&src, b"fake-jpeg-bytes").unwrap();

        let staging = UploadStaging::new().unwrap();
        let staged = staging.stage(std::slice::from_ref(&src)).unwrap();
        assert_eq!(staged.len(), 1);
        assert_ne!(staged[0], src, "必须是副本路径，不是原路径");
        assert_eq!(std::fs::read(&staged[0]).unwrap(), b"fake-jpeg-bytes");
        assert!(
            staged[0]
                .file_name()
                .unwrap()
                .to_string_lossy()
                .ends_with("01.jpg"),
            "副本文件名要保留原名"
        );

        let dir = staging.dir.clone();
        drop(staging);
        assert!(!dir.exists(), "暂存区在 drop 后清理");
        std::fs::remove_dir_all(&src_dir).ok();
    }

    #[test]
    fn upload_staging_reports_missing_source_instead_of_falling_back() {
        // 复制失败必须报错：静默回退到原路径就是当初崩溃的那条路。
        let staging = UploadStaging::new().unwrap();
        let err = staging
            .stage(&[std::path::PathBuf::from("/definitely/not/here.jpg")])
            .unwrap_err();
        assert!(err.contains("复制图片到上传暂存区失败"), "{err}");
    }

    #[test]
    fn clicking_publish_without_navigation_is_never_confirmed() {
        // 真机 2026-12-11 踩坑：点了发布按钮，但「我知道了」弹窗遮挡，
        // URL 仍是 .../publish/publish?from=tab_switch。旧代码直接报 published=true。
        // 判据必须：URL 没跳走、又没有成功文案 = 未确认，绝不报成功。
        let edit = "https://creator.xiaohongshu.com/publish/publish?from=tab_switch";
        assert_eq!(
            classify_publish(edit, edit, false),
            PublishOutcome::Unconfirmed,
            "停在编辑页必须判未确认"
        );
        // 只有成功文案或落到成功页才算成功。
        assert_eq!(
            classify_publish(edit, edit, true),
            PublishOutcome::Succeeded
        );
        assert_eq!(
            classify_publish(
                edit,
                "https://creator.xiaohongshu.com/publish/success?id=1",
                false
            ),
            PublishOutcome::Succeeded
        );
        // 点中「暂存离开」也会跳离发布页 —— 那不是发布成功，必须判未确认。
        // 2026-12-11 复盘发现的假成功通道：旧判据只看「有没有离开 /publish/publish」。
        for landed in [
            "https://creator.xiaohongshu.com/publish/draft?from=leave",
            "https://creator.xiaohongshu.com/new/note-manage/draft",
        ] {
            assert_eq!(
                classify_publish(edit, landed, false),
                PublishOutcome::Unconfirmed,
                "离开发布页但没有成功标志，不能报成功: {landed}"
            );
        }
        // 成功页标志必须真在常量表里，否则上面的断言是空转。
        assert!(
            PUBLISH_SUCCESS_URL_MARKERS
                .iter()
                .any(|m| "/publish/success".contains(m))
        );
        // 被踢回登录页 = 明确失败，不是"未确认"。
        assert_eq!(
            classify_publish(
                edit,
                "https://creator.xiaohongshu.com/login?redirectReason=401",
                false
            ),
            PublishOutcome::LoginExpired
        );
        // 大小写不敏感（URL 里可能有大写 scheme/host）。
        assert_eq!(
            classify_publish(edit, "HTTPS://CREATOR.XIAOHONGSHU.COM/LOGIN", false),
            PublishOutcome::LoginExpired
        );
    }

    #[test]
    fn dismiss_onboarding_js_only_clicks_dismiss_labels() {
        // 关引导弹窗的 JS 只点「我知道了」类叶子节点，不碰发布按钮本身。
        let js = dismiss_onboarding_js();
        for label in ONBOARDING_DISMISS_LABELS {
            assert!(js.contains(label), "应含引导文案 {label}: {js}");
        }
        assert!(js.contains(".click()"), "需要点击关弹窗: {js}");
        for bad in ["insertText", "setFileInputFiles", ".submit("] {
            assert!(!js.contains(bad), "关弹窗脚本不应含 {bad}: {js}");
        }
    }

    #[test]
    fn publish_state_js_is_read_only_and_embeds_success_texts() {
        // 落地探测只读：返回 url + 成功文案命中，不做任何点击/写入/提交。
        let js = publish_state_js();
        assert!(js.contains("location.href"), "应读 URL: {js}");
        for text in PUBLISH_SUCCESS_TEXTS {
            assert!(js.contains(text), "应含成功文案 {text}: {js}");
        }
        for text in PUBLISH_VERIFY_TEXTS {
            assert!(js.contains(text), "应含扫码验证文案 {text}: {js}");
        }
        for bad in [".click()", "insertText", "setFileInputFiles", ".submit("] {
            assert!(!js.contains(bad), "落地探测应只读，不应含 {bad}: {js}");
        }
    }

    #[test]
    fn publish_poll_extends_only_while_verify_modal_is_pending() {
        // 默认 12 轮就该收工；看见扫码验证遮罩时轮数用完也得继续等。
        assert!(!publish_poll_done(11, false));
        assert!(publish_poll_done(PUBLISH_POLL_ROUNDS, false));
        assert!(!publish_poll_done(PUBLISH_POLL_ROUNDS, true));
        assert!(!publish_poll_done(PUBLISH_POLL_ROUNDS + 5, true));
    }

    #[test]
    fn original_switch_js_is_read_only_and_targets_the_original_label() {
        // 原创声明探测只读：按「原创声明」标签找开关，返回坐标，不自己点。
        let js = original_switch_js();
        assert!(js.contains("原创声明"), "应按标签定位: {js}");
        assert!(
            js.contains(".d-switch-simulator"),
            "应认 d-switch 开关: {js}"
        );
        assert!(js.contains("behavior: 'instant'"), "滚动要用 instant: {js}");
        assert!(
            !js.contains("[class*=switch]"),
            "不能模糊匹配带 switch 字样的文案容器: {js}"
        );
        assert!(js.contains("getBoundingClientRect"), "应取真实坐标: {js}");
        for bad in [".click()", "insertText", "setFileInputFiles", ".submit("] {
            assert!(!js.contains(bad), "开关探测应只读，不应含 {bad}: {js}");
        }
    }

    #[test]
    fn publish_points_js_hit_tests_instead_of_guessing() {
        // 真机 2026-12-11：真发布按钮是 <xhs-publish-btn>，textContent 为空；
        // 按文本/ XPath 会误点左上角「发布笔记」入口 tab。定位必须按标签+属性取坐标。
        let js = publish_points_js();
        assert!(js.contains("xhs-publish-btn"), "应按自定义元素定位: {js}");
        assert!(js.contains("submit-disabled"), "应排除置灰按钮: {js}");
        assert!(
            js.contains("getBoundingClientRect"),
            "应读坐标而非文本: {js}"
        );
        // 每个采样点都要查真实落点：遮挡与空隙都要在点击前看见。
        assert!(js.contains("elementFromPoint"), "必须做命中检测: {js}");
        assert!(
            js.contains("is_host") && js.contains("inside"),
            "应标注落点归属: {js}"
        );
        for ratio in PUBLISH_POINT_RATIOS {
            assert!(js.contains(&format!("{ratio}")), "应采样比例 {ratio}: {js}");
        }
        // 0.50 只用于「看见空隙」，绝不进盲点阶梯（真机铁证：中心点是空隙）。
        assert!(
            PUBLISH_CLICK_RATIOS.iter().all(|r| *r > 0.5 && *r < 1.0),
            "盲点阶梯必须在宿主右半、且不越界"
        );
        // 只读：不点击、不提交（点击由 Rust 侧按坐标真人缓动执行）。
        for bad in [".click()", "insertText", "setFileInputFiles", ".submit("] {
            assert!(!js.contains(bad), "定位脚本应只读，不应含 {bad}: {js}");
        }
    }

    /// 造一个命中检测采样点，模拟 `publish_points_js` 的输出。
    fn probe_point(rx: f64, text: &str, inside: bool, is_host: bool) -> serde_json::Value {
        serde_json::json!({
            "rx": rx,
            "x": 100.0 + 100.0 * rx,
            "y": 20.0,
            "inside": inside,
            "is_host": is_host,
            "hit": {"tag": "span", "text": text},
        })
    }

    fn probe_of(points: Vec<serde_json::Value>) -> serde_json::Value {
        serde_json::json!({"x": 100.0, "y": 0.0, "w": 100.0, "h": 40.0, "points": points})
    }

    #[test]
    fn labeled_publish_button_wins_and_save_button_is_never_clicked() {
        // 宿主内有两个真按钮：0.60 是「暂存离开」，0.80 是「发布」。
        // 旧逻辑按阶梯先点 0.60 —— 那一下会存草稿并跳离发布页，被判成功。
        let probe = probe_of(vec![
            probe_point(0.60, "暂存离开", true, false),
            probe_point(0.80, PUBLISH_LABEL, true, false),
        ]);
        let (plan, blocker) = plan_publish_clicks(&probe);
        assert!(blocker.is_none(), "未被遮挡不应报遮挡: {blocker:?}");
        assert_eq!(plan.len(), 1, "认准文案后只点一下: {plan:?}");
        assert!(plan[0].verified, "文案命中应为确定点: {plan:?}");
        assert!(
            (plan[0].x - 180.0).abs() < 0.01,
            "应点「发布」那个点: {plan:?}"
        );
        assert!(
            SAVE_LABEL_MARKERS.iter().any(|m| "暂存离开".contains(m)),
            "SAVE_LABEL_MARKERS 必须能识别「暂存离开」，否则会点成存草稿"
        );
    }

    #[test]
    fn shell_host_without_readable_text_falls_back_to_ratio_ladder() {
        // 空壳自绘按钮：落点就是宿主本身、文案读不出来。此时才允许盲点阶梯，
        // 且必须如实标记 verified=false（后续靠落地判据兜）。
        let probe = probe_of(vec![
            probe_point(0.50, "", true, true),
            probe_point(0.60, "", true, true),
            probe_point(0.70, "", true, true),
            probe_point(0.80, "", true, true),
            probe_point(0.90, "", true, true),
        ]);
        let (plan, blocker) = plan_publish_clicks(&probe);
        assert!(blocker.is_none());
        assert_eq!(plan.len(), PUBLISH_CLICK_RATIOS.len(), "{plan:?}");
        assert!(plan.iter().all(|c| !c.verified), "空壳不能标确定: {plan:?}");
        // 0.50 空隙不得出现在计划里。
        assert!(
            plan.iter().all(|c| c.x > 150.0),
            "不得点宿主正中心: {plan:?}"
        );
    }

    #[test]
    fn covered_publish_button_is_reported_not_blind_clicked() {
        // 真机 2026-12-11：「图片可以编辑啦 → 我知道了」模态弹窗遮挡发布按钮，
        // 点击全落在弹窗上，发布根本没发生（旧版却报成功）。
        // 命中检测能看见遮挡者：必须不点、且把遮挡者名字报出来。
        let probe = probe_of(vec![
            probe_point(0.60, "我知道了", false, false),
            probe_point(0.80, "我知道了", false, false),
        ]);
        let (plan, blocker) = plan_publish_clicks(&probe);
        assert!(plan.is_empty(), "被遮挡时绝不盲点: {plan:?}");
        assert_eq!(blocker.as_deref(), Some("我知道了"));
    }

    #[test]
    fn publish_plan_is_empty_for_missing_host() {
        // 没找到宿主（返回空 JSON）时不能 panic，也不能给出点。
        let (plan, blocker) = plan_publish_clicks(&serde_json::json!({}));
        assert!(plan.is_empty());
        assert!(blocker.is_none());
    }

    #[test]
    fn probe_script_embeds_all_selector_groups_and_is_read_only() {
        let js = probe_script();
        for sel in UPLOAD_SELECTORS
            .iter()
            .chain(TITLE_SELECTORS)
            .chain(CONTENT_SELECTORS)
            .chain(PUBLISH_XPATH)
        {
            assert!(js.contains(sel), "探测脚本应包含选择器 {sel}");
        }
        // 只读诊断：脚本里不能出现任何写入/点击行为。
        for bad in [".click()", "insertText", "setFileInputFiles", ".submit("] {
            assert!(!js.contains(bad), "probe 脚本不应含写入/点击 {bad}");
        }
        assert!(js.contains("XPathResult"), "应能统计 XPath 命中");
        assert!(js.contains("shadowRoot"), "应递归 shadow DOM");
    }

    /// 真实浏览器端到端自测：用本地模拟发布页跑完整交互链路，不碰小红书、不登录。
    /// 默认忽略（需要本机 Chrome）；手动跑：
    /// `cargo test xhs::tests::browser_e2e_interaction_chain -- --ignored --nocapture`
    #[test]
    #[ignore = "requires local Chrome; run with --ignored --nocapture"]
    fn browser_e2e_interaction_chain() {
        cdp::run(async {
            let guard = open_browser(false, true).await?;
            let page = &guard.page;

            // 先导航一次触发 install_stealth 的新文档脚本。
            page.goto("data:text/html,%3Chtml%3E%3Cbody%3Eseed%3C/body%3E%3C/html%3E")
                .await
                .map_err(|e| format!("goto seed: {e}"))?;
            let wd = page
                .evaluate("navigator.webdriver")
                .await
                .ok()
                .and_then(|v| v.value().and_then(|v| v.as_bool()))
                .unwrap_or(true);
            assert!(!wd, "stealth 未生效：navigator.webdriver 仍为 true");

            // 模拟发布页：结构与社区真机探测的选择器一致。
            page.set_content(
                r#"<html><body>
                    <div class="d-input"><input type="text" placeholder="填写标题" /></div>
                    <div class="tiptap ProseMirror" role="textbox" contenteditable="true"></div>
                    <input class="upload-input" type="file" multiple />
                    <xhs-publish-btn is-publish="true" onclick="window.__clicked=true">发布笔记</xhs-publish-btn>
                </body></html>"#,
            )
            .await
            .map_err(|e| format!("set_content: {e}"))?;
            let mut jitter = Jitter::seeded(42);

            // 中文标题：验证 insertText 路径（旧 type_str 会 Key not found）。
            assert!(
                fill_field(page, TITLE_SELECTORS, "9月6日夜 · 月亮", &mut jitter).await,
                "标题填充失败"
            );
            let title = page
                .evaluate("document.querySelector('div.d-input input').value")
                .await
                .ok()
                .and_then(|v| v.value().and_then(|v| v.as_str().map(str::to_owned)))
                .unwrap_or_default();
            assert_eq!(title, "9月6日夜 · 月亮", "中文标题写入错误");

            // 中文正文（含标点，触发 punct_pause）。
            assert!(
                fill_field(page, CONTENT_SELECTORS, "那一夜，月亮很圆。", &mut jitter).await,
                "正文填充失败"
            );
            let body = page
                .evaluate("document.querySelector('div.tiptap').innerText")
                .await
                .ok()
                .and_then(|v| v.value().and_then(|v| v.as_str().map(str::to_owned)))
                .unwrap_or_default();
            assert_eq!(body.trim(), "那一夜，月亮很圆。", "中文正文写入错误");

            // CDP 图片上传：只要文件存在即可，不校验图片内容。
            let tmp = std::env::temp_dir().join("moonpub-xhs-e2e-upload.bin");
            std::fs::write(&tmp, b"fake image bytes").map_err(|e| e.to_string())?;
            let plan = NotePlan {
                name: "e2e".to_owned(),
                title: String::new(),
                body: String::new(),
                images: vec![tmp.clone()],
                image_count: 1,
                video: None,
                passed: true,
            };
            upload_images(page, &plan.images).await?;
            let files = page
                .evaluate("document.querySelector('input.upload-input').files.length")
                .await
                .ok()
                .and_then(|v| v.value().and_then(|v| v.as_u64()))
                .unwrap_or(0);
            assert_eq!(files, 1, "CDP 图片上传失败");
            let _ = std::fs::remove_file(&tmp);

            // 真人缓动点击：验证 XPath 能找到自定义元素并触发点击。
            assert!(
                find_and_human_click(page, PUBLISH_XPATH, &mut jitter).await,
                "发布按钮点击失败"
            );
            let clicked = page
                .evaluate("window.__clicked === true")
                .await
                .ok()
                .and_then(|v| v.value().and_then(|v| v.as_bool()))
                .unwrap_or(false);
            assert!(clicked, "发布按钮点击未生效");

            println!("✅ 真实浏览器交互链路全部通过：stealth / 中文标题 / 中文正文 / 图片上传 / 缓动点击");
            Ok(())
        })
        .expect("浏览器端到端自测失败");
    }

    #[test]
    fn probe_verdict_flags_missing_and_readiness() {
        let hit = |sel: &str, count: usize| ProbeHit {
            selector: sel.to_owned(),
            count,
            sample: None,
        };
        let mut r = XhsProbeReport {
            url: "https://creator.xiaohongshu.com/publish/publish".to_owned(),
            page_title: "发布笔记".to_owned(),
            logged_in: true,
            webdriver: false,
            upload: vec![hit("input.upload-input", 1)],
            title_fields: vec![hit("div.d-input input", 1)],
            content_fields: vec![hit("div.tiptap", 1)],
            publish_buttons: vec![hit("//xhs-publish-btn", 1)],
            tabs: Vec::new(),
            ready: false,
            missing: Vec::new(),
            risk_notice: String::new(),
        };
        probe_verdict(&mut r);
        assert!(r.ready);
        assert!(r.missing.is_empty());

        r.content_fields = vec![hit("div.tiptap", 0)];
        r.logged_in = false;
        probe_verdict(&mut r);
        assert!(!r.ready);
        assert_eq!(r.missing, vec!["正文编辑"]);
    }

    /// The runbook is the only place that states what has actually been proven on a
    /// real account. It earns its keep by keeping「已验证」and「未验证」apart — if
    /// those two sections ever merge (or the real-posting flag stops being named),
    /// the next session will read a guess as a fact and repeat the 2026-12-11
    /// mistake of quoting a pre-fix screenshot as post-fix proof.
    /// 发布页导航必须走 SPA 容错（`goto_publish`），不能再退回裸 `goto().map_err()`。
    ///
    /// 2026-12-16：创作者中心的 `goto_creator` 早已容错，但发布页两处
    /// （`publish_one` 与 probe）仍是裸 goto，`load` 事件不来就
    /// `Request timed out` 早退——登录态明明恢复成功却发不出去。这个守卫
    /// 钉的是「两处都调用 goto_publish」，防止其中一处被改回去。
    #[test]
    fn publish_page_navigation_uses_spa_tolerant_goto() {
        const SRC: &str = include_str!("../src/xhs.rs");
        assert!(
            SRC.contains("async fn goto_publish"),
            "goto_publish helper must exist"
        );
        // 拼出来，避免这段判据文本本身被 include_str! 读进去计数。
        assert!(
            SRC.contains("goto_publish(page).await"),
            "publish_one must use the SPA-tolerant goto"
        );
        assert!(
            SRC.contains("goto_publish(&guard.page).await"),
            "probe must use the SPA-tolerant goto"
        );
        // 旧写法的错误文案必须从一个真实导航点都不剩（helper 里的注释提及不算：
        // 它不含 map_err 调用）。这里只数「.map_err」紧跟发布页错误的次数。
        let old_err = format!("\"{}: {{e}}\"", "打开发布页");
        assert!(
            !SRC.contains(&old_err),
            "bare publish-page goto with map_err must be gone"
        );
    }

    #[test]
    fn runbook_keeps_verified_and_unverified_apart() {
        const RUNBOOK: &str = include_str!("../docs/XHS_PUBLISH_ZH.md");
        assert!(
            RUNBOOK.contains("## 1. 已验证"),
            "runbook lost its verified-evidence section"
        );
        assert!(
            RUNBOOK.contains("## 2. 未验证"),
            "runbook lost its unverified section — guesses would read as facts"
        );
        for needle in ["--execute", "--probe", "classify_publish"] {
            assert!(
                RUNBOOK.contains(needle),
                "runbook never mentions `{needle}`"
            );
        }
        // The one verified end-to-end run was note-01; note-02 was later found to
        // have a screenshot too, but the asymmetry that matters stays: "全部跑通"
        // must not creep into the doc.
        assert!(
            RUNBOOK.contains("note-02") && RUNBOOK.contains("未验证"),
            "runbook must keep the unverified items marked unverified"
        );
    }

    /// Section 1 declares that every verified row must point at evidence. Nothing
    /// checked that, and the table duly carried rows that pointed nowhere: the
    /// evidence note sat once at the top of the section while eight rows made
    /// their own claims. A row can be wrong on its own while that one note still
    /// reads fine — which is exactly how a pre-fix screenshot passed as post-fix
    /// proof on 2026-12-11.
    ///
    /// Three rules, all checkable without the evidence directory (it lives in the
    /// Obsidian archive, outside this repo, so the test must not require it):
    ///   1. each table keeps one column count — a row added without evidence shows
    ///      up as a short row;
    ///   2. every screenshot named in a table row sits under `publish-log/` — a bare
    ///      file name is how "wrong directory" hides;
    ///   3. section 1 names `scripts/xhs-evidence.sh` and states a verdict, because
    ///      the freshness rule must not live only in someone's head.
    #[test]
    fn verified_rows_point_at_evidence_and_state_freshness() {
        const RUNBOOK: &str = include_str!("../docs/XHS_PUBLISH_ZH.md");
        let start = RUNBOOK
            .find("## 1. 已验证")
            .expect("section 1 heading gone");
        let rest = &RUNBOOK[start..];
        let end = rest.find("## 2. ").expect("section 2 heading gone");
        let section = &rest[..end];

        assert!(
            section.contains("scripts/xhs-evidence.sh"),
            "section 1 must name the freshness check, or \"is this still true?\" is back to memory"
        );
        assert!(
            section.contains("STALE") || section.contains("FRESH"),
            "section 1 must state a freshness verdict instead of implying one"
        );

        let mut header_pipes: Option<usize> = None;
        for line in section.lines() {
            let row = line.trim();
            if !row.starts_with('|') {
                header_pipes = None;
                continue;
            }
            // `\|` is a legal escaped pipe inside a cell (e.g. `ls … \| wc -l`);
            // counting it as a separator would fail a correct table.
            let pipes = row.matches('|').count() - row.matches("\\|").count();
            match header_pipes {
                None => header_pipes = Some(pipes),
                Some(expected) => assert_eq!(
                    pipes, expected,
                    "table row has {pipes} column separators, header has {expected}: {row}"
                ),
            }
        }

        for line in section.lines() {
            let row = line.trim();
            if row.starts_with('|') && row.contains(".png") {
                assert!(
                    row.contains("publish-log/"),
                    "table row names a screenshot without publish-log/: {row}"
                );
            }
        }
    }

    /// 包不存在这种失败必须归到 `Preflight`：它发生在 `cdp::run` 之前，Chrome 根本没
    /// 启动。归错臂的后果就是把「路径写错」印成 `browser automation failed`（见
    /// `docs/ENGINEERING_LESSONS_ZH.md` 同名条目）。这条测试不需要浏览器，也正是因为它
    /// 必须永远走不到浏览器那一段。
    #[test]
    fn a_missing_package_is_a_preflight_failure_not_a_browser_one() {
        let opts = XhsPublishOptions {
            package: PathBuf::from("/definitely/not/a/package"),
            note: None,
            all: true,
            headed: false,
            temporary_profile: false,
            execute: true,
            probe: false,
        };
        let err = run_xhs_publish(&opts).expect_err("包不存在必须失败");
        let XhsPublishError::Preflight(message) = err else {
            panic!("预检阶段的失败被归成了浏览器失败：{err:?}");
        };
        assert!(
            message.contains("找不到合规包"),
            "预检失败没把路径说出来：{message}"
        );
    }

    #[test]
    fn package_source_fingerprint_reads_compliance_and_tolerates_old_packages() {
        let dir = tempfile::tempdir().expect("tempdir");
        assert_eq!(
            package_source_fingerprint(dir.path()),
            None,
            "没有 compliance.json 时没有源指纹"
        );

        let path = dir.path().join("compliance.json");
        std::fs::write(&path, r#"{"source_fingerprint":"  src-a  "}"#).expect("write");
        assert_eq!(
            package_source_fingerprint(dir.path()).as_deref(),
            Some("src-a"),
            "两边空白要去掉"
        );

        std::fs::write(&path, r#"{"source_fingerprint":"   "}"#).expect("write");
        assert_eq!(package_source_fingerprint(dir.path()), None, "空串等于没有");

        std::fs::write(&path, r#"{"overall_passed":true}"#).expect("write");
        assert_eq!(
            package_source_fingerprint(dir.path()),
            None,
            "旧包没这个字段也不能报错"
        );

        std::fs::write(&path, "not json").expect("write");
        assert_eq!(
            package_source_fingerprint(dir.path()),
            None,
            "坏 JSON 在预检阶段已经报错，这里不应 panic"
        );
    }

    /// 造一个最小可过预检的合规包：`meta` 是额外写进 compliance.json 的字段，
    /// 让每条门禁只看到自己想测的那一个输入。缺 source_fingerprint 或源目录不存在时
    /// 只会多一条「无法复核」警告，不影响 `passed`。
    fn write_minimal_package(root: &Path, meta: &str) {
        let pkg = root.join("pkg");
        let note = pkg.join("note-01");
        std::fs::create_dir_all(note.join("images")).unwrap();
        std::fs::write(note.join("images/01.jpg"), b"\xff\xd8\xff").unwrap();
        std::fs::write(note.join("note.md"), "# 测试\n\n正文。\n").unwrap();
        std::fs::write(note.join("checks.json"), r#"{"passed":true}"#).unwrap();
        std::fs::write(
            pkg.join("compliance.json"),
            format!(r#"{{"overall_passed":true,"publish_action":"none"{meta}}}"#),
        )
        .unwrap();
    }

    /// 平台治理公告禁止「AI 生成内容自动发布」：预检必须把警告露出来，
    /// `--execute` 必须在碰浏览器之前硬拒（归 Preflight），而不是让 AI 标记
    /// 变成 compliance.json 里一个没人看的字段。
    #[test]
    fn ai_generated_package_warns_in_preflight_and_refuses_execute() {
        let dir = tempfile::tempdir().expect("tempdir");
        write_minimal_package(dir.path(), r#","ai_generated":true"#);
        let pkg = dir.path().join("pkg");

        let report = plan_package(&pkg, Some("note-01"), false).unwrap();
        assert!(report.passed, "{report:?}");
        assert!(report.ai_generated);
        assert!(
            report.warnings.iter().any(|w| w.contains("AI 生成")),
            "warnings 没有提到 AI 声明：{:?}",
            report.warnings
        );

        let opts = XhsPublishOptions {
            package: pkg,
            note: Some("note-01".to_owned()),
            all: false,
            headed: false,
            temporary_profile: false,
            execute: true,
            probe: false,
        };
        let err = run_xhs_publish(&opts).expect_err("AI 生成内容不得自动发布");
        let XhsPublishError::Preflight(message) = err else {
            panic!("AI 门禁该归预检失败而不是浏览器失败：{err:?}");
        };
        assert!(message.contains("AI 生成内容"), "{message}");
        assert!(message.contains("--execute"), "{message}");

        // 预检仍可跑，只是不进浏览器——人要能看到那份警告。
        let preflight = XhsPublishOptions {
            execute: false,
            ..opts
        };
        let report = run_xhs_publish(&preflight).expect("预检仍可跑");
        assert_eq!(report.mode, "preflight-only");
        assert!(report.ai_generated);
    }

    #[test]
    fn non_ai_package_has_no_ai_warning() {
        let dir = tempfile::tempdir().expect("tempdir");
        write_minimal_package(dir.path(), "");
        let report = plan_package(&dir.path().join("pkg"), Some("note-01"), false).unwrap();
        assert!(report.passed, "{report:?}");
        assert!(!report.ai_generated);
        assert!(
            !report.warnings.iter().any(|w| w.contains("AI 生成")),
            "非 AI 包不该出现 AI 警告：{:?}",
            report.warnings
        );
    }

    /// 广告法极限词：打包端只提示（`checks.json.passed` 不变），预检把 `high-risk`
    /// 带进 `copy_risk_high` 并给警告；`--execute` 在碰浏览器之前按 `Preflight` 硬拒。
    /// `notice` 级（最好/最强/最大）不拒，保留「照片笔记里的常态措词」这条路。
    #[test]
    fn high_risk_copy_blocks_execute_and_notice_only_warns() {
        let dir = tempfile::tempdir().expect("tempdir");
        write_minimal_package(dir.path(), "");
        let pkg = dir.path().join("pkg");
        let note_checks = pkg.join("note-01/checks.json");
        std::fs::write(
            &note_checks,
            r#"{"passed":true,"copy_risk":{"blocking":false,"hits":[
                {"rule_id":"absolute","level":"high-risk","word":"最佳","origin":"title"},
                {"rule_id":"absolute-soft","level":"notice","word":"最好","origin":"body:L1"}
            ],"summary":"high-risk 最佳@title、notice 最好@body:L1"}}"#,
        )
        .unwrap();

        let report = plan_package(&pkg, Some("note-01"), false).unwrap();
        assert!(report.passed, "打包端不因 copy_risk 翻 passed：{report:?}");
        assert_eq!(
            report.copy_risk_high,
            vec![CopyRiskFinding {
                note: "note-01".to_owned(),
                word: "最佳".to_owned(),
                origin: "title".to_owned(),
            }],
            "只收 high-risk，不收 notice"
        );
        assert!(
            report
                .warnings
                .iter()
                .any(|w| w.contains("广告法高危词") && w.contains("最佳@title")),
            "warnings 要列出高危词与位置：{:?}",
            report.warnings
        );

        let opts = XhsPublishOptions {
            package: pkg.clone(),
            note: Some("note-01".to_owned()),
            all: false,
            headed: false,
            temporary_profile: false,
            execute: true,
            probe: false,
        };
        let err = run_xhs_publish(&opts).expect_err("广告法高危词不得自动发布");
        let XhsPublishError::Preflight(message) = err else {
            panic!("copy_risk 门禁该归预检失败而不是浏览器失败：{err:?}");
        };
        assert!(message.contains("广告法高危词"), "{message}");
        assert!(message.contains("最佳@title"), "{message}");
        assert!(message.contains("--execute"), "{message}");

        // 预检仍可跑：人能拿到 copy_risk_high 与 warnings。
        let preflight = XhsPublishOptions {
            execute: false,
            ..opts
        };
        let report = run_xhs_publish(&preflight).expect("预检仍可跑");
        assert_eq!(report.mode, "preflight-only");
        assert_eq!(report.copy_risk_high.len(), 1);

        // 只有 notice 级时只警告不拒：照片笔记里「最好的季节」不该被硬拦。
        std::fs::write(
            &note_checks,
            r#"{"passed":true,"copy_risk":{"blocking":false,"hits":[
                {"rule_id":"absolute-soft","level":"notice","word":"最好","origin":"body:L1"}
            ],"summary":"notice 最好@body:L1"}}"#,
        )
        .unwrap();
        let notice_only = plan_package(&pkg, Some("note-01"), false).unwrap();
        assert!(notice_only.copy_risk_high.is_empty(), "{notice_only:?}");
        assert!(execute_refusal(&notice_only).is_none(), "notice 级不该硬拒");
    }

    /// 发布侧不能只信 `checks.json`：旧包没有 `copy_risk` 段、或打包后正文被改过时，
    /// 预检必须独立重扫真正要发出去的 `note.md`，否则高危词换条路就绕过了门禁。
    #[test]
    fn publish_rescans_note_md_and_dedupes_recorded_copy_risk() {
        let dir = tempfile::tempdir().expect("tempdir");
        write_minimal_package(dir.path(), "");
        let pkg = dir.path().join("pkg");
        let note_md = pkg.join("note-01/note.md");
        let note_checks = pkg.join("note-01/checks.json");

        // 旧版包：checks.json 没有 copy_risk 段，note.md 里却有「行业第一」。
        std::fs::write(&note_md, "# 测试\n\n行业第一的方案。\n").unwrap();
        let report = plan_package(&pkg, Some("note-01"), false).unwrap();
        assert_eq!(
            report.copy_risk_high,
            vec![CopyRiskFinding {
                note: "note-01".to_owned(),
                word: "第一".to_owned(),
                origin: "body:L3".to_owned(),
            }],
            "缺 copy_risk 段也要从 note.md 重新扫出来"
        );
        assert!(execute_refusal(&report).is_some(), "重扫命中也必须硬拒");

        // 正常打包：checks.json 与 note.md 同一条命中只算一次。
        std::fs::write(
            &note_checks,
            r#"{"passed":true,"copy_risk":{"blocking":false,"hits":[
                {"rule_id":"ranking","level":"high-risk","word":"第一","origin":"body:L3"}
            ],"summary":"high-risk 第一@body:L3"}}"#,
        )
        .unwrap();
        let report = plan_package(&pkg, Some("note-01"), false).unwrap();
        assert_eq!(
            report.copy_risk_high.len(),
            1,
            "同一条命中不该重复计数：{:?}",
            report.copy_risk_high
        );

        // 正文改干净但 checks.json 还留着旧命中：仍按高危拒（宁可多拦一次）。
        std::fs::write(&note_md, "# 测试\n\n正文。\n").unwrap();
        let stale = plan_package(&pkg, Some("note-01"), false).unwrap();
        assert_eq!(
            stale.copy_risk_high.len(),
            1,
            "打包时记下的命中不会因为改正文就自动消失"
        );

        // 重新打包（checks.json 清掉旧命中）后放行。
        std::fs::write(&note_checks, r#"{"passed":true}"#).unwrap();
        let clean = plan_package(&pkg, Some("note-01"), false).unwrap();
        assert!(clean.copy_risk_high.is_empty(), "{clean:?}");
        assert!(execute_refusal(&clean).is_none());
    }

    fn xhs_opts(pkg: PathBuf, execute: bool) -> XhsPublishOptions {
        XhsPublishOptions {
            package: pkg,
            note: Some("note-01".to_owned()),
            all: false,
            headed: false,
            temporary_profile: false,
            execute,
            probe: false,
        }
    }

    #[test]
    fn inducement_precheck_fails_dry_run_and_refuses_execute_until_confirmed() {
        let dir = tempfile::tempdir().expect("tempdir");
        write_minimal_package(dir.path(), "");
        let pkg = dir.path().join("pkg");
        std::fs::write(
            pkg.join("note-01/note.md"),
            "# 测试\n\n邀请码：ABC，双方各得奖励\n",
        )
        .unwrap();

        // 未确认：dry-run 返回报告但 passed=false，错误逐条带出；execute 硬拒。
        let dry = run_xhs_publish(&xhs_opts(pkg.clone(), false)).expect("dry-run 仍可看报告");
        assert_eq!(dry.mode, "preflight-only");
        assert!(!dry.passed, "诱导措辞未确认时 dry-run 必须不通过");
        assert!(!dry.pitfall_errors.is_empty(), "{dry:?}");
        assert!(!dry.inducement_confirmed);

        let err = run_xhs_publish(&xhs_opts(pkg.clone(), true)).expect_err("未确认不得发布");
        let XhsPublishError::Preflight(message) = err else {
            panic!("踩坑预检该归预检失败：{err:?}");
        };
        assert!(message.contains("confirm-inducement-risk"), "{message}");

        // 确认后：错误转警告保留，回执带 inducement_confirmed=true，dry-run 通过。
        let comp_path = pkg.join("compliance.json");
        let mut comp: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&comp_path).unwrap()).unwrap();
        comp["pitfall_precheck"] = serde_json::json!({
            "warnings": [],
            "errors": [],
            "inducement_confirmed": true
        });
        std::fs::write(&comp_path, comp.to_string()).unwrap();
        let confirmed = run_xhs_publish(&xhs_opts(pkg, false)).unwrap();
        assert!(confirmed.passed, "{confirmed:?}");
        assert!(confirmed.pitfall_errors.is_empty());
        assert!(confirmed.inducement_confirmed);
        assert!(
            confirmed.warnings.iter().any(|w| w.contains("已显式确认")),
            "{:?}",
            confirmed.warnings
        );
    }

    #[test]
    fn invalid_topic_tags_fail_package_preflight() {
        let dir = tempfile::tempdir().expect("tempdir");
        write_minimal_package(dir.path(), r#","topic_tags":["AI,个人助理"]"#);
        let pkg = dir.path().join("pkg");
        let report = run_xhs_publish(&xhs_opts(pkg, false)).unwrap();
        assert!(!report.passed);
        assert!(
            report.pitfall_errors.iter().any(|e| e.contains("逗号")),
            "{:?}",
            report.pitfall_errors
        );
    }
}
