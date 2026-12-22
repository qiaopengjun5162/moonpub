//! 微信 IP 白名单 Phase 2：半自动浏览器辅助的适配层。
//!
//! 职责边界：
//! - 只认识 `wechat_whitelist`（策略 / 回执 / 保存结果枚举）与 `cdp`（复用
//!   `moonpub login` 的持久会话与只读会话检查），不依赖命令层、推送、发布、
//!   协议或平台实现；
//! - `whitelist_policy = guide`（默认）永不触碰浏览器、不写回执；
//! - `browser_assist` 只表示「允许提供辅助」，绝不自动启动浏览器，写入前必须
//!   由用户就唯一目标 IP 当场二次确认；
//! - 页面入口与 DOM 在完成登录后真机实测（9.3）之前**不猜测**：真实适配器只做
//!   只读会话检查与通用探测，已登录也返回 `PageMismatch` 软失败，不点击、不保存；
//!   所有浏览器单步等待显式 ≤15 秒且可取消；
//! - 每次辅助开始先落一行 `not_attempted` 回执，结束时按 timestamp upsert 成最终
//!   结果，保证一次流程在回执文件里有且仅有一条无敏感值回执。
//!
//! Phase 2 的显式命令入口按 D11 / 7.2 退化后置：本模块先交付适配层、可替换页面
//! 接口与契约测试，不把浏览器行为塞进 `doctor` / `wechat-health`。

use std::future::Future;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::cdp::{self, BrowserProfileMode};
use crate::wechat_whitelist::{
    BrowserAssistReceipt, SaveResult, WhitelistPolicy, WhitelistReceiptStore,
};

/// 浏览器单步等待的硬上限（秒）：超时软失败、可取消，绝不挂起。
pub const MAX_BROWSER_STEP_WAIT_SECS: u64 = 15;
/// 微信公众号后台官方入口（只写官方地址，不写带凭据 URL）。
pub const OFFICIAL_PORTAL_URL: &str = "https://mp.weixin.qq.com/";
/// 手动加入 IP 白名单的后台路径说明。
pub const WHITELIST_GUIDE_PATH: &str = "设置与开发 → 基本配置 → IP 白名单";

/// 页面探测结果：只有 `Verified` 才允许进入后续打开与写入确认。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PageProbe {
    Verified,
    LoginRequired,
    /// 页面结构与预期不符（未实测前真实适配器保守返回这一档）。
    PageMismatch {
        reason: String,
    },
    /// 探测本身不可用（浏览器启动失败、超时、会话文件不可解析等）。
    Unavailable {
        reason: String,
    },
}

/// 打开官方后台白名单入口的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PageOpen {
    Opened,
    LoginRequired,
    Failed { reason: String },
}

/// 对唯一目标 IP 执行一次添加/保存的结果（不宣称验证成功）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PageWrite {
    Saved,
    LoginRequired,
    Failed { reason: String },
}

/// 保存后刷新页面重读的复核结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PageReadback {
    TargetVisible,
    TargetMissing,
    Unreadable { reason: String },
}

/// 可替换的白名单页面适配器接口：生产实现走 `cdp`，测试用桩全分支注入。
///
/// 所有方法都必须有界且可取消；不得在内部自动重试或批量处理历史 IP。
pub trait WhitelistBrowserPage {
    fn probe(&mut self) -> PageProbe;
    fn open(&mut self) -> PageOpen;
    fn add_current_ip(&mut self, target_ip: &str) -> PageWrite;
    fn readback(&mut self, target_ip: &str) -> PageReadback;
}

/// 用户输入接口：写入前二次确认与可选的 API 验证确认。
///
/// 用户扫码/确认等待不计自动超时，但必须可取消：`confirm_write` 返回 `false`
/// 即表示取消或未确认，此时不得发生任何后台写入。
pub trait AssistInput {
    fn confirm_write(&mut self, target_ip: &str, command: &str) -> bool;
    fn confirm_api_verify(&mut self) -> bool;
}

/// 可选一次 API 验证的结果（由命令层用既有 AppSecret 客户端发起，适配层只记录）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApiVerifyOutcome {
    Success,
    StillBlocked { current_ip: Option<String> },
    Failed { reason: String },
}

/// API 验证器接口：至多调用一次，不自动重试。
pub trait ApiVerifier {
    fn verify_once(&mut self) -> ApiVerifyOutcome;
}

/// 一次辅助流程的输入事实。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AssistRequest<'a> {
    pub target_ip: &'a str,
    pub command: &'a str,
    pub policy: WhitelistPolicy,
    pub now: u64,
}

/// 辅助流程的诚实结局。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AssistOutcome {
    /// `whitelist_policy = guide`：未开始辅助、未触碰浏览器、无回执。
    PolicyBlocked,
    /// 未登录、会话过期或中途跳转登录页：停止并要求 `moonpub login`。
    LoginRequired,
    /// 用户取消或未确认写入：零写入。
    Cancelled,
    /// 探测失败/页面结构不符/超时等软失败：不点击、不保存。
    SoftFailed { reason: String },
    /// 已确认并尝试写入，但保存步骤失败。
    SaveFailed { reason: String },
    /// 写入后已刷新复核（`save_result` 不得仅凭点击宣称成功）。
    Completed { save_result: SaveResult },
}

/// 一次辅助流程的报告：结局、回执、可选 API 结论与手动引导。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssistReport {
    pub outcome: AssistOutcome,
    pub receipt: Option<BrowserAssistReceipt>,
    pub api_verdict: Option<ApiVerifyOutcome>,
    pub guidance: Vec<String>,
    pub receipt_error: Option<String>,
}

impl AssistReport {
    fn policy_blocked(target_ip: &str) -> Self {
        let normalized = normalize_target_ip(target_ip);
        let mut guidance =
            vec!["当前 whitelist_policy=guide：不启动浏览器辅助，只提供手动引导。".to_owned()];
        guidance.extend(manual_guidance(normalized.as_deref()));
        Self {
            outcome: AssistOutcome::PolicyBlocked,
            receipt: None,
            api_verdict: None,
            guidance,
            receipt_error: None,
        }
    }

    fn soft_failed(reason: String, target_ip: Option<&str>) -> Self {
        let mut guidance = manual_guidance(target_ip);
        guidance.insert(0, reason.clone());
        Self {
            outcome: AssistOutcome::SoftFailed { reason },
            receipt: None,
            api_verdict: None,
            guidance,
            receipt_error: None,
        }
    }
}

fn normalize_target_ip(raw: &str) -> Option<String> {
    raw.trim().parse::<IpAddr>().ok().map(|ip| ip.to_string())
}

/// 回退或收尾时的统一手动引导：官方入口 + 唯一目标 IP + 漂移提醒。
pub fn manual_guidance(target_ip: Option<&str>) -> Vec<String> {
    let mut lines = vec![format!(
        "手动路径：登录微信公众平台后台（{OFFICIAL_PORTAL_URL}），进入「{WHITELIST_GUIDE_PATH}」。"
    )];
    match target_ip {
        Some(ip) => lines.push(format!(
            "只添加本次 40164 观测到的当前 IP：{ip}（不要累积历史 IP）。"
        )),
        None => lines.push("只添加本次 40164 观测到的当前 IP（不要累积历史 IP）。".to_owned()),
    }
    lines.push("若出口 IP 漂移，先固定出口再添加；添加后重新运行原命令验证。".to_owned());
    lines
}

fn outcome_guidance(
    target_ip: &str,
    outcome: &AssistOutcome,
    verdict: Option<&ApiVerifyOutcome>,
) -> Vec<String> {
    let mut lines = manual_guidance(Some(target_ip));
    match outcome {
        AssistOutcome::PolicyBlocked | AssistOutcome::SoftFailed { .. } => {}
        AssistOutcome::LoginRequired => lines.push(
            "未检测到可复用的微信登录态：先运行 `moonpub login` 扫码登录，再重新尝试辅助或按手动路径操作。".to_owned(),
        ),
        AssistOutcome::Cancelled => {
            lines.push("已取消：未对白名单做任何写入。".to_owned());
        }
        AssistOutcome::SaveFailed { .. } => {
            lines.push(
                "保存当前 IP 失败：不要当作已加白，请按手动路径添加后重跑原命令。".to_owned(),
            );
        }
        AssistOutcome::Completed { save_result } => match save_result {
            SaveResult::ReadbackVerified => {
                lines.push("保存后复核已看到目标 IP：重新运行原命令验证实际可用性。".to_owned());
            }
            SaveResult::ReadbackMismatch => lines.push(
                "保存后刷新复核未看到目标 IP：不得当作已解决，请手动检查白名单或按手动路径添加。"
                    .to_owned(),
            ),
            SaveResult::SavedUnverified => lines.push(
                "已提交保存但刷新后无法读取复核结果：不得当作已解决，请到后台人工确认。"
                    .to_owned(),
            ),
            SaveResult::NotAttempted => {}
        },
    }
    match verdict {
        Some(ApiVerifyOutcome::Success) => {
            lines.push("可选 API 验证通过：当前出口 IP 已可用。".to_owned());
        }
        Some(ApiVerifyOutcome::StillBlocked {
            current_ip: Some(ip),
        }) => lines.push(format!(
            "可选 API 验证仍返回 40164（本次观测到的出口 IP 为 {ip}）：只发一次不自动重试，以本次错误中的当前 IP 为准处理后重跑原命令。"
        )),
        Some(ApiVerifyOutcome::StillBlocked { current_ip: None }) => lines.push(
            "可选 API 验证仍返回 40164：只发一次不自动重试，按手动路径核对当前出口 IP 后重跑原命令。"
                .to_owned(),
        ),
        Some(ApiVerifyOutcome::Failed { reason }) => lines.push(format!(
            "可选 API 验证失败（非 40164 结论）：{reason}；不要据此判断白名单状态。"
        )),
        None => {}
    }
    lines
}

/// 执行一次半自动辅助流程：策略门控 → 规范化目标 IP → 落初始回执 →
/// 探测/打开 → 用户二次确认 → 只写当前 IP 一次 → 刷新复核 → 可选一次 API 验证。
///
/// `whitelist_policy = guide` 时直接返回 `PolicyBlocked`，不触碰 `page` / `store` /
/// `input` / `verifier`；目标 IP 非法或缺少命令名时软失败且不写回执；其余任一分支
/// 结束都会把本次回执 upsert 成最终结果并附带手动引导。
pub fn run_browser_assist(
    request: &AssistRequest<'_>,
    page: &mut dyn WhitelistBrowserPage,
    store: &WhitelistReceiptStore,
    input: &mut dyn AssistInput,
    verifier: &mut dyn ApiVerifier,
) -> AssistReport {
    if request.policy != WhitelistPolicy::BrowserAssist {
        return AssistReport::policy_blocked(request.target_ip);
    }
    let Some(target_ip) = normalize_target_ip(request.target_ip) else {
        return AssistReport::soft_failed(
            format!(
                "目标 IP `{}` 不是合法 IP 字面量：不启动浏览器辅助、不写回执",
                request.target_ip.trim()
            ),
            None,
        );
    };
    let command = request.command.trim();
    if command.is_empty() {
        return AssistReport::soft_failed(
            "缺少触发 40164 的命令名：不启动浏览器辅助、不写回执".to_owned(),
            Some(&target_ip),
        );
    }
    let initial = BrowserAssistReceipt::initial(command, &target_ip, request.now);
    if let Err(err) = store.append_receipt(&initial) {
        let mut report = AssistReport::soft_failed(
            "无法写入初始回执：不启动浏览器辅助".to_owned(),
            Some(&target_ip),
        );
        report.receipt_error = Some(err.to_string());
        return report;
    }
    let session = AssistSession {
        target_ip,
        command: command.to_owned(),
        page,
        store,
        input,
        verifier,
        receipt: initial,
    };
    session.execute()
}

struct AssistSession<'a> {
    target_ip: String,
    command: String,
    page: &'a mut dyn WhitelistBrowserPage,
    store: &'a WhitelistReceiptStore,
    input: &'a mut dyn AssistInput,
    verifier: &'a mut dyn ApiVerifier,
    receipt: BrowserAssistReceipt,
}

impl AssistSession<'_> {
    fn execute(mut self) -> AssistReport {
        if let Some(outcome) = self.verify_page() {
            return self.finish(outcome, None);
        }
        if let Some(outcome) = self.confirm_and_write() {
            return self.finish(outcome, None);
        }
        let save_result = self.readback_and_record();
        let verdict = self.maybe_verify_api();
        self.finish(AssistOutcome::Completed { save_result }, verdict)
    }

    fn verify_page(&mut self) -> Option<AssistOutcome> {
        match self.page.probe() {
            PageProbe::Verified => self.receipt.page_verified = true,
            PageProbe::LoginRequired => return Some(AssistOutcome::LoginRequired),
            PageProbe::PageMismatch { reason } => {
                return Some(AssistOutcome::SoftFailed {
                    reason: format!("页面结构未匹配（不猜 DOM、不点击、不保存）：{reason}"),
                });
            }
            PageProbe::Unavailable { reason } => {
                return Some(AssistOutcome::SoftFailed {
                    reason: format!("页面探测不可用（不点击、不保存）：{reason}"),
                });
            }
        }
        match self.page.open() {
            PageOpen::Opened => None,
            PageOpen::LoginRequired => Some(AssistOutcome::LoginRequired),
            PageOpen::Failed { reason } => Some(AssistOutcome::SoftFailed {
                reason: format!("打开白名单官方入口失败（不点击、不保存）：{reason}"),
            }),
        }
    }

    fn confirm_and_write(&mut self) -> Option<AssistOutcome> {
        if !self.input.confirm_write(&self.target_ip, &self.command) {
            return Some(AssistOutcome::Cancelled);
        }
        self.receipt.user_confirmed_write = true;
        match self.page.add_current_ip(&self.target_ip) {
            PageWrite::Saved => None,
            PageWrite::LoginRequired => Some(AssistOutcome::LoginRequired),
            PageWrite::Failed { reason } => Some(AssistOutcome::SaveFailed {
                reason: format!("保存当前 IP 失败：{reason}"),
            }),
        }
    }

    fn readback_and_record(&mut self) -> SaveResult {
        let result = match self.page.readback(&self.target_ip) {
            PageReadback::TargetVisible => SaveResult::ReadbackVerified,
            PageReadback::TargetMissing => SaveResult::ReadbackMismatch,
            PageReadback::Unreadable { .. } => SaveResult::SavedUnverified,
        };
        self.receipt.save_result = result;
        result
    }

    fn maybe_verify_api(&mut self) -> Option<ApiVerifyOutcome> {
        if !self.input.confirm_api_verify() {
            return None;
        }
        let verdict = self.verifier.verify_once();
        self.receipt.api_verified = matches!(verdict, ApiVerifyOutcome::Success);
        Some(verdict)
    }

    fn finish(self, outcome: AssistOutcome, verdict: Option<ApiVerifyOutcome>) -> AssistReport {
        let receipt_error = self
            .store
            .replace_receipt_at(self.receipt.timestamp, &self.receipt)
            .err()
            .map(|err| err.to_string());
        let guidance = outcome_guidance(&self.target_ip, &outcome, verdict.as_ref());
        AssistReport {
            outcome,
            receipt: Some(self.receipt),
            api_verdict: verdict,
            guidance,
            receipt_error,
        }
    }
}

/// 本地持久登录会话的就绪状态（只读 `session.json`，不联网、不启动浏览器）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionReadiness {
    Usable,
    Missing,
    Expired,
    Unknown,
}

/// 只读判定本地会话文件；`None` 表示没有会话文件来源（如临时 profile）。
pub fn local_session_readiness_at(session_file: Option<&Path>, now: u64) -> SessionReadiness {
    let Some(path) = session_file else {
        return SessionReadiness::Missing;
    };
    match cdp::inspect_saved_session(path, now) {
        cdp::LocalSessionState::Usable => SessionReadiness::Usable,
        cdp::LocalSessionState::Missing => SessionReadiness::Missing,
        cdp::LocalSessionState::Expired => SessionReadiness::Expired,
        cdp::LocalSessionState::Unknown => SessionReadiness::Unknown,
    }
}

fn current_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

/// `headed` 面向用户/调用方（是否显示浏览器窗口），`cdp::open_browser` 的入参语义相反（是否 headless）。
fn headless_flag(headed: bool) -> bool {
    !headed
}

/// 在独立 Tokio 运行时里执行单个浏览器异步步骤，并施加
/// `MAX_BROWSER_STEP_WAIT_SECS` 的显式上限；超时返回可读原因（软失败），不挂起。
pub fn run_bounded_step<T, F>(future: F) -> Result<T, String>
where
    F: Future<Output = Result<T, String>>,
{
    cdp::run(await_bounded_step_with(MAX_BROWSER_STEP_WAIT_SECS, future))
}

async fn await_bounded_step_with<T, F>(limit_secs: u64, future: F) -> Result<T, String>
where
    F: Future<Output = Result<T, String>>,
{
    match tokio::time::timeout(Duration::from_secs(limit_secs), future).await {
        Ok(result) => result,
        Err(_) => Err(format!(
            "浏览器单步等待超过 {limit_secs} 秒，已取消并软失败"
        )),
    }
}

async fn probe_persistent_portal(headed: bool) -> Result<PageProbe, String> {
    let mode = BrowserProfileMode::persistent();
    let session = cdp::open_browser(headless_flag(headed), &mode).await?;
    let restored = cdp::try_restore_session(&session.browser, &session.page, &mode).await;
    let url = session.page.url().await.unwrap_or(None).unwrap_or_default();
    if restored {
        return Ok(PageProbe::PageMismatch {
            reason: "已登录微信公众平台，但 IP 白名单页面入口与结构尚未经登录后真机实测（9.3），不猜测 DOM、不点击、不保存".to_owned(),
        });
    }
    if url.contains("login") {
        return Ok(PageProbe::LoginRequired);
    }
    Ok(PageProbe::Unavailable {
        reason:
            "未能确认微信公众平台登录态（页面未进入 cgi-bin/home），先运行 `moonpub login` 重新登录"
                .to_owned(),
    })
}

/// 真实 CDP 页面适配器脚手架：复用 `moonpub login` 的持久会话。
///
/// 9.3 登录后真机实测完成前不写任何猜测的入口/选择器：
/// - 本地会话缺失/过期：直接 `LoginRequired`，不启动浏览器；
/// - 本地会话文件不可解析：`Unavailable` 软失败；
/// - 本地会话可用：用可见 Chrome 复用持久 profile，只做登录态通用探测；
///   已登录也返回 `PageMismatch` 软失败，不猜 DOM、不点击、不保存。
#[derive(Debug, Clone)]
pub struct CdpWhitelistPage {
    session_file: Option<PathBuf>,
    headed: bool,
}

impl CdpWhitelistPage {
    /// 用持久 profile（与 `moonpub login` 同一份会话）；`headed=true` 时显示浏览器窗口。
    /// 只取只读会话路径，不创建 `~/.config/moonpub` 目录。
    pub fn persistent(headed: bool) -> Self {
        let session_file = cdp::readonly_session_file_for(&BrowserProfileMode::persistent());
        Self {
            session_file,
            headed,
        }
    }

    /// 注入自定义会话文件路径（测试用：缺失/过期会话时不得启动浏览器）。
    pub fn with_session_file(session_file: Option<PathBuf>, headed: bool) -> Self {
        Self {
            session_file,
            headed,
        }
    }

    pub fn session_file(&self) -> Option<&Path> {
        self.session_file.as_deref()
    }
}

impl WhitelistBrowserPage for CdpWhitelistPage {
    fn probe(&mut self) -> PageProbe {
        match local_session_readiness_at(self.session_file.as_deref(), current_epoch_secs()) {
            SessionReadiness::Usable => {
                match run_bounded_step(probe_persistent_portal(self.headed)) {
                    Ok(probe) => probe,
                    Err(reason) => PageProbe::Unavailable { reason },
                }
            }
            SessionReadiness::Missing | SessionReadiness::Expired => PageProbe::LoginRequired,
            SessionReadiness::Unknown => PageProbe::Unavailable {
                reason: "本地微信登录态文件无法解析：先运行 `moonpub login` 重新扫码登录"
                    .to_owned(),
            },
        }
    }

    fn open(&mut self) -> PageOpen {
        PageOpen::Failed {
            reason: "IP 白名单入口尚未经登录后真机实测（9.3），不猜测入口、不点击".to_owned(),
        }
    }

    fn add_current_ip(&mut self, _target_ip: &str) -> PageWrite {
        PageWrite::Failed {
            reason: "白名单写入还没有经过真机实测的页面适配器（9.3），不猜 DOM、不保存".to_owned(),
        }
    }

    fn readback(&mut self, _target_ip: &str) -> PageReadback {
        PageReadback::Unreadable {
            reason: "白名单页面复核还没有经过真机实测的页面适配器（9.3）".to_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    type Calls = Rc<RefCell<Vec<String>>>;

    fn new_calls() -> Calls {
        Rc::new(RefCell::new(Vec::new()))
    }

    fn temp_store(name: &str) -> (tempfile::TempDir, WhitelistReceiptStore) {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = WhitelistReceiptStore::new(dir.path().join(name));
        (dir, store)
    }

    struct FullPage {
        calls: Calls,
        seen_ips: Calls,
    }

    impl WhitelistBrowserPage for FullPage {
        fn probe(&mut self) -> PageProbe {
            self.calls.borrow_mut().push("probe".to_owned());
            PageProbe::Verified
        }

        fn open(&mut self) -> PageOpen {
            self.calls.borrow_mut().push("open".to_owned());
            PageOpen::Opened
        }

        fn add_current_ip(&mut self, target_ip: &str) -> PageWrite {
            self.calls.borrow_mut().push("add".to_owned());
            self.seen_ips.borrow_mut().push(target_ip.to_owned());
            PageWrite::Saved
        }

        fn readback(&mut self, target_ip: &str) -> PageReadback {
            self.calls.borrow_mut().push("readback".to_owned());
            self.seen_ips.borrow_mut().push(target_ip.to_owned());
            PageReadback::TargetVisible
        }
    }

    struct RecordingInput {
        calls: Calls,
        confirm_write: bool,
        confirm_api: bool,
    }

    impl AssistInput for RecordingInput {
        fn confirm_write(&mut self, target_ip: &str, command: &str) -> bool {
            self.calls
                .borrow_mut()
                .push(format!("confirm_write:{target_ip}:{command}"));
            self.confirm_write
        }

        fn confirm_api_verify(&mut self) -> bool {
            self.calls.borrow_mut().push("confirm_api".to_owned());
            self.confirm_api
        }
    }

    struct CountingVerifier {
        calls: Calls,
        outcome: ApiVerifyOutcome,
    }

    impl ApiVerifier for CountingVerifier {
        fn verify_once(&mut self) -> ApiVerifyOutcome {
            let mut calls = self.calls.borrow_mut();
            calls.push("verify".to_owned());
            if calls.iter().filter(|entry| *entry == "verify").count() > 1 {
                return ApiVerifyOutcome::Failed {
                    reason: "verify_once 被调用超过一次".to_owned(),
                };
            }
            drop(calls);
            self.outcome.clone()
        }
    }

    struct PanicPage;

    impl WhitelistBrowserPage for PanicPage {
        fn probe(&mut self) -> PageProbe {
            panic!("guide 策略不得调用 browser probe");
        }

        fn open(&mut self) -> PageOpen {
            panic!("guide 策略不得调用 browser open");
        }

        fn add_current_ip(&mut self, _target_ip: &str) -> PageWrite {
            panic!("guide 策略不得调用 browser add_current_ip");
        }

        fn readback(&mut self, _target_ip: &str) -> PageReadback {
            panic!("guide 策略不得调用 browser readback");
        }
    }

    struct PanicInput;

    impl AssistInput for PanicInput {
        fn confirm_write(&mut self, _target_ip: &str, _command: &str) -> bool {
            panic!("guide 策略不得请求用户确认");
        }

        fn confirm_api_verify(&mut self) -> bool {
            panic!("guide 策略不得请求 API 验证确认");
        }
    }

    struct PanicVerifier;

    impl ApiVerifier for PanicVerifier {
        fn verify_once(&mut self) -> ApiVerifyOutcome {
            panic!("guide 策略不得调用 API 验证");
        }
    }

    #[test]
    fn assist_always_writes_receipt_without_sensitive_values() {
        let calls = new_calls();
        let seen_ips = new_calls();
        let mut page = FullPage {
            calls: Rc::clone(&calls),
            seen_ips: Rc::clone(&seen_ips),
        };
        let mut input = RecordingInput {
            calls: Rc::clone(&calls),
            confirm_write: true,
            confirm_api: true,
        };
        let mut verifier = CountingVerifier {
            calls: Rc::clone(&calls),
            outcome: ApiVerifyOutcome::Success,
        };
        let (_dir, store) = temp_store("assist-receipt");
        let request = AssistRequest {
            target_ip: " 1.2.3.4 ",
            command: "push",
            policy: WhitelistPolicy::BrowserAssist,
            now: 1_700_000_000,
        };
        let report = run_browser_assist(&request, &mut page, &store, &mut input, &mut verifier);
        assert_eq!(
            report.outcome,
            AssistOutcome::Completed {
                save_result: SaveResult::ReadbackVerified
            }
        );
        assert_eq!(report.api_verdict, Some(ApiVerifyOutcome::Success));
        assert_eq!(report.receipt_error, None);
        let receipt = report.receipt.as_ref().expect("receipt");
        assert_eq!(receipt.command, "push");
        assert_eq!(receipt.target_ip, "1.2.3.4");
        assert!(receipt.page_verified);
        assert!(receipt.user_confirmed_write);
        assert_eq!(receipt.save_result, SaveResult::ReadbackVerified);
        assert!(receipt.api_verified);
        assert_eq!(receipt.timestamp, 1_700_000_000);
        assert_eq!(store.load_receipts(), vec![receipt.clone()]);
        assert_eq!(*seen_ips.borrow(), vec!["1.2.3.4", "1.2.3.4"]);

        let raw = std::fs::read_to_string(store.receipts_path()).expect("receipts file");
        assert_eq!(raw.lines().count(), 1);
        assert!(raw.ends_with('\n'));
        let guidance = report.guidance.join("\n");
        for sample in [
            "WECHAT_SECRET",
            "access_token",
            "cookie",
            "password",
            "secret=",
            "token=",
        ] {
            assert!(!raw.contains(sample), "receipt leaked {sample}");
            assert!(!guidance.contains(sample), "guidance leaked {sample}");
        }
        assert!(guidance.contains(OFFICIAL_PORTAL_URL));
        assert!(guidance.contains(WHITELIST_GUIDE_PATH));
        assert!(guidance.contains("1.2.3.4"));
    }

    #[test]
    fn guide_policy_never_touches_browser() {
        let (_dir, store) = temp_store("assist-guide");
        let mut page = PanicPage;
        let mut input = PanicInput;
        let mut verifier = PanicVerifier;
        let request = AssistRequest {
            target_ip: "1.2.3.4",
            command: "push",
            policy: WhitelistPolicy::Guide,
            now: 42,
        };
        let report = run_browser_assist(&request, &mut page, &store, &mut input, &mut verifier);
        assert_eq!(report.outcome, AssistOutcome::PolicyBlocked);
        assert!(report.receipt.is_none());
        assert!(report.api_verdict.is_none());
        assert!(!store.receipts_path().exists());
        let guidance = report.guidance.join("\n");
        assert!(guidance.contains("whitelist_policy=guide"));
        assert!(guidance.contains(OFFICIAL_PORTAL_URL));
        assert!(guidance.contains(WHITELIST_GUIDE_PATH));
        assert!(guidance.contains("1.2.3.4"));
    }

    struct StubPage {
        readback: PageReadback,
    }

    impl WhitelistBrowserPage for StubPage {
        fn probe(&mut self) -> PageProbe {
            PageProbe::Verified
        }

        fn open(&mut self) -> PageOpen {
            PageOpen::Opened
        }

        fn add_current_ip(&mut self, _target_ip: &str) -> PageWrite {
            PageWrite::Saved
        }

        fn readback(&mut self, _target_ip: &str) -> PageReadback {
            self.readback.clone()
        }
    }

    #[test]
    fn page_trait_stub_is_fully_injectable() {
        let (_dir, store) = temp_store("assist-inject");
        let calls = new_calls();
        let outcomes = [
            (
                PageReadback::TargetVisible,
                SaveResult::ReadbackVerified,
                10u64,
            ),
            (
                PageReadback::TargetMissing,
                SaveResult::ReadbackMismatch,
                11,
            ),
            (
                PageReadback::Unreadable {
                    reason: "页面刷新失败".to_owned(),
                },
                SaveResult::SavedUnverified,
                12,
            ),
        ];
        for (readback, expected, now) in outcomes {
            let mut page: Box<dyn WhitelistBrowserPage> = Box::new(StubPage {
                readback: readback.clone(),
            });
            let mut input = RecordingInput {
                calls: Rc::clone(&calls),
                confirm_write: true,
                confirm_api: false,
            };
            let mut verifier = CountingVerifier {
                calls: Rc::clone(&calls),
                outcome: ApiVerifyOutcome::Success,
            };
            let request = AssistRequest {
                target_ip: "1.2.3.4",
                command: "push",
                policy: WhitelistPolicy::BrowserAssist,
                now,
            };
            let report =
                run_browser_assist(&request, page.as_mut(), &store, &mut input, &mut verifier);
            assert_eq!(
                report.outcome,
                AssistOutcome::Completed {
                    save_result: expected
                }
            );
            assert_eq!(report.receipt.expect("receipt").save_result, expected);
        }
        assert_eq!(store.load_receipts().len(), 3);
    }

    #[test]
    fn bounded_step_passes_ready_result_and_times_out_without_hanging() {
        let ready = cdp::run(await_bounded_step_with(MAX_BROWSER_STEP_WAIT_SECS, async {
            Ok::<u8, String>(7)
        }))
        .expect("runtime");
        assert_eq!(ready, 7);
        let reason = cdp::run(await_bounded_step_with(
            0,
            std::future::pending::<Result<(), String>>(),
        ))
        .expect_err("timeout must soft fail");
        assert!(reason.contains("已取消并软失败"), "{reason}");
        assert_eq!(MAX_BROWSER_STEP_WAIT_SECS, 15);
    }

    #[test]
    fn local_session_readiness_maps_session_file_states() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("session.json");
        assert_eq!(
            local_session_readiness_at(None, 1_000),
            SessionReadiness::Missing
        );
        assert_eq!(
            local_session_readiness_at(Some(&path), 1_000),
            SessionReadiness::Missing
        );
        std::fs::write(
            &path,
            r#"[{"domain":".weixin.qq.com","name":"slave_sid","value":"v","expires":2000,"session":false}]"#,
        )
        .expect("seed usable");
        assert_eq!(
            local_session_readiness_at(Some(&path), 1_000),
            SessionReadiness::Usable
        );
        assert_eq!(
            local_session_readiness_at(Some(&path), 3_000),
            SessionReadiness::Expired
        );
        std::fs::write(&path, "not json").expect("seed corrupt");
        assert_eq!(
            local_session_readiness_at(Some(&path), 1_000),
            SessionReadiness::Unknown
        );
    }

    #[test]
    fn cdp_page_missing_or_expired_session_never_launches_browser() {
        let dir = tempfile::tempdir().expect("tempdir");
        let missing = dir.path().join("missing-session.json");
        let mut page = CdpWhitelistPage::with_session_file(Some(missing), false);
        assert_eq!(page.probe(), PageProbe::LoginRequired);
        assert_eq!(
            page.session_file(),
            Some(dir.path().join("missing-session.json").as_path())
        );

        let expired = dir.path().join("expired-session.json");
        std::fs::write(
            &expired,
            r#"[{"domain":".weixin.qq.com","name":"slave_sid","value":"v","expires":1,"session":false}]"#,
        )
        .expect("seed expired");
        let mut expired_page = CdpWhitelistPage::with_session_file(Some(expired), false);
        assert_eq!(expired_page.probe(), PageProbe::LoginRequired);

        let mut no_file = CdpWhitelistPage::with_session_file(None, true);
        assert_eq!(no_file.probe(), PageProbe::LoginRequired);
        assert_eq!(
            no_file.open(),
            PageOpen::Failed {
                reason: "IP 白名单入口尚未经登录后真机实测（9.3），不猜测入口、不点击".to_owned()
            }
        );
        assert!(matches!(
            no_file.add_current_ip("1.2.3.4"),
            PageWrite::Failed { .. }
        ));
        assert!(matches!(
            no_file.readback("1.2.3.4"),
            PageReadback::Unreadable { .. }
        ));
    }

    #[test]
    fn current_epoch_secs_is_a_recent_unix_timestamp() {
        let now = current_epoch_secs();
        assert!(now > 1_700_000_000, "unexpected epoch seconds: {now}");
    }

    #[test]
    fn run_bounded_step_returns_step_output_and_propagates_errors() {
        let value = run_bounded_step(async { Ok::<u8, String>(9) }).expect("step result");
        assert_eq!(value, 9);
        let reason = run_bounded_step(async { Err::<u8, String>("步骤失败".to_owned()) })
            .expect_err("step error");
        assert_eq!(reason, "步骤失败");
    }

    #[test]
    fn headed_flag_is_inverted_into_headless_launch_argument() {
        assert!(headless_flag(false));
        assert!(!headless_flag(true));
    }
}
