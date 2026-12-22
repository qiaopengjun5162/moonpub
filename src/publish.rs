//! Pure Rust CDP automation via chromiumoxide — dedicated profile, no re-login.
//!
//! Key design: all clicks use JS evaluate so XPath selectors work correctly.
//! chromiumoxide's find_element() only accepts CSS — XPath must go through JS.
//!
//! This module only orchestrates the workflow. CDP primitives live in `crate::cdp`,
//! and individual editor steps live in `crate::publish_steps`.

use std::path::Path;

use chromiumoxide::Page;
use chromiumoxide::cdp::js_protocol::runtime::EvaluateParams;

use crate::cdp::{
    BrowserFlags, BrowserProfileMode, SessionSave, account_name_from_nickname, ask_ok,
    check_wechat_health, local_wechat_health_now, login_timeout_message, login_wait_secs,
    open_browser, probe_channels_health, probe_channels_publish_page, promote_pending_account,
    readline, retry_click, run, save_session_and_report, setup_editor, setup_editor_for_draft,
    shot, sleep_ms, wait_backend_account_name, wait_enter, wait_url, with_retained_resource,
};
use crate::channels::{ChannelsHealthReport, channels_health_json, channels_health_text};
use crate::channels_publish::{
    ChannelsProbeReport, ChannelsPublishPlanReport, channels_publish_json,
    channels_publish_plan_json, channels_publish_plan_text, channels_publish_text,
    plan_from_package,
};
use crate::protocol::{wechat_health_json, wechat_health_text};
use crate::publish_steps::{
    StepIo, step_baocun, step_chuangzuo, step_fucha, step_heji, step_liuyan, step_mingpian,
    step_moban, step_yuanzhuang, step_yulan, step_zanshang, step_zanshang_newspic,
};

// ── Step name constants ──────────────────────────────────────────────────────
const STEP_YUANZHUANG: &str = "yuanzhuang";
const STEP_ZANSHANG: &str = "zanshang";
const STEP_HEJI: &str = "heji";
const STEP_LIUYAN: &str = "liuyan";
const STEP_CHUANGZUO: &str = "chuangzuo";
const STEP_MOBAN: &str = "moban";
const STEP_MINGPIAN: &str = "mingpian";
const STEP_YULAN: &str = "yulan";
/// 账号名片搜索名的最后兜底（与 `step_test` 一致；12-17 真机成功路径就是它）。
/// 可用 `[wechat] profile_name` 覆盖；不能借用预览接收人（那是微信号，不是名片名）。
const DEFAULT_PROFILE_NAME: &str = "寻月隐君";
/// `baocun` 与 `fucha` 每次都无条件跑，不在 `configure [<step>..]` 的可选项里
/// （见 `is_valid_configure_step`）。给它们名字只是为了让收尾报告能点名是哪一步，
/// 不是为了让人重跑它们——照这个名字跑 `moonpub configure baocun` 会被 CLI 判成
/// unknown step，所以重试命令的生成必须走 `is_valid_configure_step` 而不是直接拼。
const STEP_BAOCUN: &str = "baocun";
const STEP_FUCHA: &str = "fucha";

/// Whether a token is a `configure <step>..` name that `run_step` will match.
///
/// This is the single source of truth shared with the CLI parser: `configure`
/// validates positional tokens through here so a typo (`zanshangg`) is rejected
/// instead of being collected as a step that never runs while `configure`
/// still reports success and saves the draft. `configure_plan` and this
/// validator match on the same constants, so adding/renaming a step cannot
/// drift the two.
pub fn is_valid_configure_step(name: &str) -> bool {
    matches!(
        name,
        STEP_YUANZHUANG
            | STEP_ZANSHANG
            | STEP_HEJI
            | STEP_LIUYAN
            | STEP_CHUANGZUO
            | STEP_MOBAN
            | STEP_MINGPIAN
            | STEP_YULAN
    )
}

/// `configure` 流水线里的一步。`configure_plan()` 返回的向量顺序就是执行顺序。
///
/// 把「跑哪些步骤」从 `if` 嵌套里拎出来变成数据，是为了让这段编排能被断言：
/// 以前这段分支只有真 Chrome + 真草稿才能走一遍，「保存和复查是无条件的」
/// 「空步骤 = 全跑」这类约定因此只能靠人记。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ConfigureAction<'a> {
    Yuanzhuang,
    Zanshang,
    /// 合集：选中目标合集名（来自 `--collection` / `[wechat] collection`）。
    Heji(&'a str),
    /// 没配置合集名时的设计性跳过（不算未完成）。
    HejiSkippedNoCollection,
    Liuyan,
    Chuangzuo,
    Moban(&'a str),
    MobanSkippedNoTemplate,
    /// 正文末尾插入账号名片（必须在模板之后、保存之前：重推草稿会覆盖名片）。
    Mingpian(&'a str),
    Baocun,
    Fucha,
    Yulan,
}

/// `configure [<step>..]` 的选择语义：不给步骤名 = 全跑。
fn step_enabled(steps: &[String], name: &str) -> bool {
    steps.is_empty() || steps.iter().any(|step| step == name)
}

/// 把「用户点了哪些步骤」翻译成一条确定的执行序列。
///
/// 两条不变量写在函数体里而不是注释里：① `baocun` / `fucha` **无条件**执行，
/// 前面任何一步被跳过，草稿也得落库；② 没配合集名时合集步是设计性跳过
/// （`HejiSkippedNoCollection`），不记入报告——否则没配 `[wechat] collection`
/// 的人每次跑 configure 都会被警告一遍没请求过的步骤。
fn configure_plan<'a>(
    steps: &[String],
    template_name: Option<&'a str>,
    collection: Option<&'a str>,
    profile_name: &'a str,
) -> Vec<ConfigureAction<'a>> {
    let mut plan = Vec::new();
    if step_enabled(steps, STEP_YUANZHUANG) {
        plan.push(ConfigureAction::Yuanzhuang);
    }
    if step_enabled(steps, STEP_ZANSHANG) {
        plan.push(ConfigureAction::Zanshang);
    }
    if step_enabled(steps, STEP_HEJI) {
        match collection.map(str::trim).filter(|name| !name.is_empty()) {
            Some(name) => plan.push(ConfigureAction::Heji(name)),
            None => plan.push(ConfigureAction::HejiSkippedNoCollection),
        }
    }
    if step_enabled(steps, STEP_LIUYAN) {
        plan.push(ConfigureAction::Liuyan);
    }
    if step_enabled(steps, STEP_CHUANGZUO) {
        plan.push(ConfigureAction::Chuangzuo);
    }
    if step_enabled(steps, STEP_MOBAN) {
        match template_name {
            Some(name) => plan.push(ConfigureAction::Moban(name)),
            None => plan.push(ConfigureAction::MobanSkippedNoTemplate),
        }
    }
    if step_enabled(steps, STEP_MINGPIAN) {
        plan.push(ConfigureAction::Mingpian(profile_name));
    }
    plan.push(ConfigureAction::Baocun);
    plan.push(ConfigureAction::Fucha);
    if step_enabled(steps, STEP_YULAN) {
        plan.push(ConfigureAction::Yulan);
    }
    plan
}

/// 解析图文合集名：`--collection` > `[wechat] collection` > 未配置（跳过合集步）。
pub(crate) fn resolve_article_collection(
    flag: Option<&str>,
    configured: Option<&str>,
) -> Option<String> {
    [flag, configured]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|name| !name.is_empty())
        .map(str::to_owned)
}

/// 账号名片搜索名：`[wechat] profile_name` > 内置默认。
///
/// 不能借用预览接收人（`WECHAT_PREVIEW_TO` / `<articles>/.moonpub/preview_to`）：
/// 那是接收预览的微信号，不是要插入的账号名片名。
pub fn resolve_profile_name(configured: Option<&str>) -> &str {
    configured
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .unwrap_or(DEFAULT_PROFILE_NAME)
}

/// Truncates a browser URL for the step log at a UTF-8 character boundary.
///
/// CDP `page.url()` is not guaranteed to be ASCII-only (query strings, titles
/// in the path), so slicing at a fixed byte offset like `&url[..80]` can panic
/// with `byte index 80 is not a char boundary`. `char_indices().nth(80)` is
/// always a valid boundary. The crate's MSRV (1.88) predates the stable
/// `floor_char_boundary` API (1.91), hence the explicit iterator.
fn log_url_preview(url: &str) -> &str {
    match url.char_indices().nth(80) {
        Some((byte_idx, _)) => &url[..byte_idx],
        None => url,
    }
}

/// Escape a string for use as an XPath string literal.
/// WeChat preview recipient names rarely contain quotes; this handles the
/// common single-quote case and falls back to double quotes when needed.
fn xpath_literal(s: &str) -> String {
    if !s.contains('\'') {
        format!("'{s}'")
    } else if !s.contains('"') {
        format!("\"{s}\"")
    } else {
        // Both quote types present: build concat('a', "'", 'b"c').
        let parts: Vec<String> = s.split('\'').map(|part| format!("'{part}'")).collect();
        parts.join(", \"'\", ")
    }
}

/// 从 `cgi-bin/home?token=…` 之类的 URL 里取 token。
///
/// `step-test` 用它决定接下来打开哪个草稿列表页。取不到时返回空串而不是
/// panic：URL 里没有 `token=`、`token=` 后没有 `&`、`token=` 后面直接是空值，
/// 三种都要能安全落到「空 token」这一条路上。
fn token_from_home_url(url: &str) -> &str {
    url.split("token=")
        .nth(1)
        .and_then(|rest| rest.split('&').next())
        .unwrap_or("")
}

struct LoginOutcome {
    account_name: Option<String>,
    saved: SessionSave,
}

/// Open WeChat MP, wait for QR scan, and keep the browser open.
/// 打开浏览器等扫码（或复用已登录 profile），回到后台首页后尝试读取
/// 当前公众号名称，并把 cookie 落盘。
async fn perform_login(mode: &BrowserProfileMode) -> Result<LoginOutcome, String> {
    let session = open_browser(false, mode).await?;
    let page = session.page.clone();
    let mode = mode.clone();
    with_retained_resource(session, |session| {
        Box::pin(async move {
            page.goto("https://mp.weixin.qq.com")
                .await
                .map_err(|e| e.to_string())?;
            println!(
                "Scan QR once. Waiting up to {}s for WeChat backend login...",
                login_wait_secs()
            );
            let login_url = wait_url(&page, "cgi-bin/home").await;
            if login_url.is_empty() {
                return Err(login_timeout_message(login_wait_secs()));
            }
            let account_name = wait_backend_account_name(&page, 10_000).await;
            if let Some(name) = &account_name {
                println!("Logged in to WeChat account: {name}");
            }
            let saved = save_session_and_report(&session.browser, &mode).await;
            Ok(LoginOutcome {
                account_name,
                saved,
            })
        })
    })
    .await
}

pub fn login(flags: BrowserFlags<'_>) -> Result<String, String> {
    run(async {
        let mode = flags.mode()?;
        let outcome = perform_login(&mode).await?;
        match outcome.saved {
            SessionSave::Saved(count) => {
                let whose = outcome
                    .account_name
                    .as_deref()
                    .map(|name| format!(" for WeChat account `{name}`"))
                    .unwrap_or_default();
                Ok(format!(
                    "Login complete{whose}. {count} cookies saved for later CDP automation."
                ))
            }
            SessionSave::SkippedTemporaryProfile => {
                println!(
                    "Login complete. Temporary browser session will be discarded after this run."
                );
                Ok("done".to_owned())
            }
            // `moonpub login` 存在的唯一目的就是把登录态存下来；
            // 没存成还退出 0，等于让用户拿着一个假的「已登录」去推送。
            other => Err(other
                .warning()
                .unwrap_or_else(|| "登录态保存失败：未知原因".to_owned())),
        }
    })
}

/// `login --new-account`：不预设账号名，扫码登录后从后台读公众号名称，
/// 按名称落成 `~/.config/moonpub/accounts/<名称>/`，供后续 `--account <名称>` 切换。
pub fn login_new_account() -> Result<String, String> {
    run(async {
        let staging = BrowserProfileMode::pending_account();
        let Some(staging_name) = staging.account_name().map(str::to_owned) else {
            return Err("内部错误：新账号登录模式未生成账号目录".to_owned());
        };
        let outcome = perform_login(&staging).await?;
        if !matches!(outcome.saved, SessionSave::Saved(_)) {
            return Err(outcome
                .saved
                .warning()
                .unwrap_or_else(|| "登录态保存失败：未知原因".to_owned()));
        }
        let Some(nickname) = outcome.account_name else {
            return Err(
                "登录成功，但没能从微信后台读取到公众号名称；请改用 `moonpub login --account <公众号名称>` 重试"
                    .to_owned(),
            );
        };
        let final_name = account_name_from_nickname(&nickname)?;
        let dir = promote_pending_account(&staging_name, &final_name)?;
        println!(
            "Saved login for WeChat account `{nickname}` -> {}",
            dir.display()
        );
        Ok(format!(
            "Login complete for `{nickname}`. Use `--account {final_name}` on later WeChat browser commands."
        ))
    })
}

/// `wechat-health` 走哪条探测路径：默认只读本地（D12），只有显式 `--headed` 才开浏览器。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HealthProbe {
    LocalReadonly,
    Browser,
}

pub(crate) fn health_probe_for(headed: bool) -> HealthProbe {
    if headed {
        HealthProbe::Browser
    } else {
        HealthProbe::LocalReadonly
    }
}

pub fn health(
    headed: bool,
    flags: BrowserFlags<'_>,
    json: bool,
    whitelist: &crate::wechat_whitelist::WhitelistView,
) -> Result<String, String> {
    let mode = flags.mode()?;
    if health_probe_for(headed) == HealthProbe::LocalReadonly {
        let report = local_wechat_health_now(&mode);
        return Ok(if json {
            wechat_health_json(&report, whitelist)
        } else {
            wechat_health_text(&report, whitelist)
        });
    }
    run(async move {
        let report = check_wechat_health(headed, &mode).await?;
        Ok(if json {
            wechat_health_json(&report, whitelist)
        } else {
            wechat_health_text(&report, whitelist)
        })
    })
}

/// 视频号只读诊断。只读 URL 路径与平台壳菜单，不填、不点、不发、不重放私有接口。
/// 无头模式下不替用户扫码——检测登录页就软停并给出 `channels-doctor --headed` 下一步。
pub fn channels_health(
    headed: bool,
    temporary_profile: bool,
    json: bool,
) -> Result<String, String> {
    run(async move {
        let mode = BrowserProfileMode::from_temporary_flag(temporary_profile);
        let profile_mode = if temporary_profile {
            "temporary"
        } else {
            "persistent"
        };
        let (current_url, menus_seen) = probe_channels_health(headed, &mode).await?;
        let report = ChannelsHealthReport::from_observation(profile_mode, current_url, menus_seen);
        if json {
            Ok(channels_health_json(&report))
        } else {
            Ok(channels_health_text(&report))
        }
    })
}

/// 视频号发表页只读探测。打开官方发表页，报告关键字段/按钮的真实 DOM 命中情况。
/// 不填、不点、不发；未登录时服务端重定向到登录页，上层纯函数判成 needs_login。
pub fn channels_publish_probe(
    headed: bool,
    temporary_profile: bool,
    json: bool,
) -> Result<String, String> {
    run(async move {
        let mode = BrowserProfileMode::from_temporary_flag(temporary_profile);
        let profile_mode = if temporary_profile {
            "temporary"
        } else {
            "persistent"
        };
        let (current_url, raw) = probe_channels_publish_page(headed, &mode).await?;
        let report = ChannelsProbeReport::from_observation(profile_mode, current_url, &raw);
        if json {
            Ok(channels_publish_json(&report))
        } else {
            Ok(channels_publish_text(&report))
        }
    })
}

/// 视频号离线发布计划：只读合规包派生「填什么、传哪些素材」，做硬门禁 + 中立回执。
/// 不打开浏览器、不登录、不填表、不点发表——真机填表是后续步骤。
pub fn channels_publish_plan_cmd(package: &Path, json: bool) -> Result<String, String> {
    let plan = plan_from_package(package)?;
    let report = ChannelsPublishPlanReport::from_plan(plan);
    if json {
        Ok(channels_publish_plan_json(&report))
    } else {
        Ok(channels_publish_plan_text(&report))
    }
}

/// `configure` 的三个可选文本配置：模板名（`[template].name`）、图文合集名
/// （`--collection` / `[wechat] collection`）与账号名片名（`[wechat] profile_name`）。
/// 任一为空时模板/合集步骤是设计性跳过，名片名则回落到内置默认。
#[derive(Debug, Clone, Copy, Default)]
pub struct ConfigureNames<'a> {
    pub template: Option<&'a str>,
    pub collection: Option<&'a str>,
    pub profile_name: Option<&'a str>,
}

/// Configure a draft after it has been pushed via the WeChat API.
///
/// Steps are soft-fail: if a button is not found, we print a warning and continue.
/// WeChat's editor is a live web app; UI changes should not break the whole flow.
#[allow(clippy::too_many_arguments)]
pub fn auto_configure(
    articles_dir: &Path,
    mid: &str,
    steps: &[String],
    headed: bool,
    flags: BrowserFlags<'_>,
    names: ConfigureNames<'_>,
    evidence_dir: Option<&Path>,
    draft_title: Option<&str>,
) -> Result<ConfigureReport, String> {
    let steps = steps.to_vec();
    let evidence_dir = evidence_dir.map(|path| path.to_path_buf());
    run(async move {
        let mode = flags.mode()?;
        let session = setup_editor_for_draft(headed, &mode, Some(mid), draft_title).await?;
        let browser = session.browser;
        let page = session.page;
        if let Some(dir) = &evidence_dir {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            shot(&page, &dir.join("wechat-draft-created.png")).await;
        }

        let report = run_configure_plan(
            articles_dir,
            &page,
            evidence_dir.as_deref(),
            &steps,
            names,
            draft_title,
        )
        .await;

        if headed {
            println!("Done! Press Enter to close...");
            readline();
        }
        drop(browser);
        Ok(report)
    })
}

/// 一次后台配置的结果。`fucha` 是复核那一步的结局，`None` 表示这次没跑复核；
/// `steps` 按执行顺序记下**每一步**的结局（含复核）。
///
/// 为什么要把结论传出来：`configure` 只负责执行，`push` / `ship` 打印的最后一行
/// 是「✓ done」。2026-11-25 实测 `push` 的复核四项全部报「⚠ 未保存到后台」，
/// 紧跟着依然打「✓ done」——同一个终端里自相矛盾，用户只会记住最后一个 ✅。
/// 复核失败的分两种：真没保存（要去后台补），或复核页没读到（跑一次
/// `moonpub configure` 就能确认）。两种都不该被一句 `✓ done` 盖掉。
///
/// `steps` 是同一条教训的下半段（2026-12-14 补）。上面那次只把复核一步的结局
/// 收了出来，其余七步的 `StepOutcome` 在 `run_configure_plan` 里被直接丢弃，于是
/// 另一条同样会打对勾的路径留着没管：`yulan` 因找不到接收人返回
/// `Skipped("yulan-no-recipient")`，收尾照样是 `✓ done`——终端给了对勾，用户手机
/// 一部都没收到。步骤函数自己在日志中段打过 ⚠，但那正是 2026-11-25 已经证明过的
/// 失效位置：中段的警告会被最后一行抵消。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConfigureReport {
    pub fucha: Option<crate::publish_steps::StepOutcome>,
    /// 执行顺序上的 `(步骤名, 结局)`。收齐全步不是为了重新判定成功，而是为了让
    /// 「这一步没落地」在收尾那一行还看得见。
    pub steps: Vec<(&'static str, crate::publish_steps::StepOutcome)>,
}

impl ConfigureReport {
    /// 复核跑过且没有「未验证」结局，才算真的确认落库。
    ///
    /// 语义保持不变：它只回答「四项设置确认了吗」，不代表整轮都跑成了。
    /// 后者是 `is_clean()`。
    pub fn is_verified(&self) -> bool {
        !matches!(
            self.fucha,
            Some(crate::publish_steps::StepOutcome::Unverified(_))
        )
    }

    /// 跑过但没落地的步骤。只挑 `Skipped`（没找到入口，什么都没改）和
    /// `Unverified`（点了但自检没过）；`AlreadyDone` / `Applied` 都是目标状态成立。
    ///
    /// 两类不在此列，都是有意为之：
    /// - `fucha` 自己：它的结局由 `is_verified()` 和 `summary()` 的开头那句单独承载，
    ///   再列一遍会把同一个故障报两次。
    /// - `configure_plan` 里的设计性跳过（没配合集名、未配置 `[template].name`）：它们压根
    ///   没调步骤函数，也就没有结局可记。把「用户没请求过的步骤」算成未完成，会让
    ///   每个没配模板的人收到一条自己没要过的警告。
    pub fn unconfirmed_steps(&self) -> Vec<(&'static str, crate::publish_steps::StepOutcome)> {
        use crate::publish_steps::StepOutcome;
        self.steps
            .iter()
            .filter(|(name, _)| *name != STEP_FUCHA)
            .filter(|(_, outcome)| {
                matches!(
                    outcome,
                    StepOutcome::Skipped(_) | StepOutcome::Unverified(_)
                )
            })
            .copied()
            .collect()
    }

    /// 收尾那个 `✓` 的真实门槛：复核通过，**且**没有任何一步被跳过或没验过。
    ///
    /// 不直接把 `is_verified()` 改严，是因为两者回答的是不同问题——一个问「后台四项
    /// 确认落库了吗」，一个问「这一轮能不能被打成成功」。合成一个就等于把复核以外的
    /// 步骤重新变回不可见，而 `skipped_fucha_counts_as_verified_because_nothing_was_claimed`
    /// 那条既有判断也会跟着被改掉。
    pub fn is_clean(&self) -> bool {
        self.is_verified() && self.unconfirmed_steps().is_empty()
    }

    /// 记下某一步的结局。`fucha` 额外填到专用字段，好让「复核」这个唯一能证明后台
    /// 落库的环节继续被单独问一遍（`is_verified`）。
    ///
    /// 整个流水线只有一处写 `steps`，是为了让「忘记收集某一步」变成不可能：以前每个
    /// arm 各自调一次步骤函数把返回值丢掉，七个步骤的结局就在七个地方被丢。
    fn record(&mut self, name: &'static str, outcome: crate::publish_steps::StepOutcome) {
        if name == STEP_FUCHA {
            self.fucha = Some(outcome);
        }
        self.steps.push((name, outcome));
    }

    /// 收尾那一行该说的话。全绿就只是 `done`；否则要说清是哪一种、下一步跑什么。
    pub fn summary(&self) -> String {
        let unconfirmed = self.unconfirmed_steps();
        if !self.is_verified() {
            // 复核没过是主因，开头那句仍以它为准；其余未落地的步骤追在下面。
            let mut out = self.review_gap_summary();
            out.push_str(&unconfirmed_lines(&unconfirmed));
            return out;
        }
        if unconfirmed.is_empty() {
            return "done".to_owned();
        }
        format!(
            "done, but some steps did not land{}",
            unconfirmed_lines(&unconfirmed)
        )
    }

    /// 复核未通过那三种情况的原有文案（真没保存 / 重载跑错篇 / 设置区没渲染）。
    fn review_gap_summary(&self) -> String {
        let reason = match self.fucha {
            Some(crate::publish_steps::StepOutcome::Unverified(code)) => code,
            _ => "fucha-some-missing",
        };
        // 「重载跑错篇」不是「没保存」：这一句要说得比通用文案更准，
        // 否则用户会跑去后台手工补四项设置，白做一遍。
        if reason == "fucha-reloaded-different-draft" {
            return format!(
                "done, but backend settings were not verified ({reason})\n  \
                 ⚠ 保存后重载的编辑器不是刚编辑的那篇（微信可能换了 appmsgid），四项无法判断\n  \
                 next: moonpub configure   # 它从草稿列表重开这篇再读，读得到就说明已经落库"
            );
        }
        // 「设置区还没渲染出来」也不是「没保存」：页面自己没画完，读到的空串没有意义。
        // 2026-11-26 实测这种读法会把已经落库的四项谎报成「未保存」。
        if reason == "fucha-settings-not-rendered" {
            return format!(
                "done, but backend settings were not verified ({reason})\n  \
                 ⚠ 复核页面没渲染出设置区（等了 14 秒），这不代表没保存，只是没法读\n  \
                 next: moonpub configure   # 重开这篇再读一次，读得到就说明已经落库"
            );
        }
        format!(
            "done, but backend settings were not verified ({reason})\n  \
             ⚠ 原创 / 赞赏 / 留言 / 创作来源 四项未能复核：可能没保存成功，也可能只是复核页没读到\n  \
             next: moonpub configure   # 重做这四步并复核，它会直接告诉你结果"
        )
    }
}

/// `push` / `push_browser` 收尾那一行该追加什么。
///
/// 把这段从两条浏览器推送路径里抽出来，是因为它本身是纯逻辑（只吃
/// `auto_configure` 的返回值），却一度只能靠真 Chrome 才测得到：变异测试
/// 把 `report.is_verified()` 的 match guard 翻成 true/false，两条路径都没红。
/// 抽出来后一处测试同时锁住两条路径的收尾语义——✓ 只在真的没有遗留时才打。
pub fn configure_closing_line(result: Result<ConfigureReport, String>) -> String {
    match result {
        Ok(report) if report.is_clean() => "\n  ✓ done".to_owned(),
        Ok(report) => format!("\n  ⚠ {}", report.summary()),
        Err(e) => format!("\n  ⚠ automation: {e}"),
    }
}

/// 一条「这步没落地」的人话 + 下一步。
///
/// 状态那句话只按 `StepOutcome` 的两种未落地结局说（定义见 `publish_steps.rs`）：
/// `Skipped` = 没发起任何写操作，`Unverified` = 发起了但自检没过。具体原因码原样
/// 附在括号里，不逐个翻译成中文——逐个编文案会写出没在真机上验证过的断言，而这两
/// 句只是把变体已有的语义复述一遍。
fn unconfirmed_lines(unconfirmed: &[(&'static str, crate::publish_steps::StepOutcome)]) -> String {
    use crate::publish_steps::StepOutcome;
    let mut out = String::new();
    for (name, outcome) in unconfirmed {
        let (state, code) = match outcome {
            StepOutcome::Skipped(code) => ("没找到入口或条件不满足，这一步什么都没改", *code),
            StepOutcome::Unverified(code) => ("点了，但没能确认是否生效，也可能只是没读到", *code),
            StepOutcome::AlreadyDone(_) | StepOutcome::Applied(_) => continue,
        };
        out.push_str(&format!(
            "\n  ⚠ {name}：{state} ({code})\n    next: {}",
            unconfirmed_next_command(name, code)
        ));
    }
    out
}

/// 未落地步骤的下一步命令。
///
/// 三条要求：能直接粘贴就跑；只点名 `configure [<step>..]` 真接受的步骤名；
/// 对已知有专用补救入口的码走那条，而不是让人重跑一遍同样会跳过的步骤。
fn unconfirmed_next_command(name: &str, code: &str) -> String {
    match code {
        // 预览只缺接收人，重跑 `configure yulan` 还是会跳过；配一次就长期记住。
        "yulan-no-recipient" => {
            "moonpub test-yulan --to <你的微信号>   # 成功后自动记住，之后不再需要 --to".to_owned()
        }
        // 赞赏依赖原创先生效，单独重跑赞赏必然还是 `zanshang-needs-original`。
        "zanshang-needs-original" => {
            "moonpub configure yuanzhuang zanshang   # 先声明原创，再开赞赏".to_owned()
        }
        // 模板名在后台列表里找不到，重跑不会变；要改的是配置。
        "moban-not-found" => {
            "moonpub configure moban   # 先确认 [template].name 在后台模板列表里存在".to_owned()
        }
        // 合集弹窗没打开或选项没找到：多半是合集名写错 / 后台还没建 / 页面暂时卡住；
        // 重跑整步时带上准确的合集名。
        "heji-row-not-found" | "heji-dialog-not-found" | "heji-option-not-found" => {
            "moonpub configure heji --collection <合集名>   # 先确认后台合集列表里有这个名字"
                .to_owned()
        }
        _ if is_valid_configure_step(name) => {
            format!("moonpub configure {name}   # 单独重跑这一步")
        }
        // baocun / fucha 不是可选步骤名，写进命令里会被 CLI 判成 unknown step。
        _ => "moonpub configure   # 重跑整条流水线并复核".to_owned(),
    }
}

/// 这一步会不会产生结局，产生时该记什么名字。
///
/// 名字不在 `run_configure_plan` 的各个 arm 里手抄，是为了让「默认流水线到底收了哪几步」
/// 变成一个不需要真 Chrome 就能钉住的事实：新增一个 `ConfigureAction` 变体而忘了给名字，
/// 这里的穷尽 match 编译不过；给了名字但和实际收集对不齐，
/// `the_default_plan_names_every_step_that_reports_back` 会红。
fn recorded_step(action: &ConfigureAction<'_>) -> Option<&'static str> {
    match action {
        ConfigureAction::Yuanzhuang => Some(STEP_YUANZHUANG),
        ConfigureAction::Zanshang => Some(STEP_ZANSHANG),
        ConfigureAction::Heji(_) => Some(STEP_HEJI),
        ConfigureAction::Liuyan => Some(STEP_LIUYAN),
        ConfigureAction::Chuangzuo => Some(STEP_CHUANGZUO),
        ConfigureAction::Moban(_) => Some(STEP_MOBAN),
        ConfigureAction::Mingpian(_) => Some(STEP_MINGPIAN),
        ConfigureAction::Baocun => Some(STEP_BAOCUN),
        ConfigureAction::Fucha => Some(STEP_FUCHA),
        ConfigureAction::Yulan => Some(STEP_YULAN),
        // 两类设计性跳过压根没调步骤函数，也就没有结局可记（理由见 `ConfigureReport::
        // unconfirmed_steps` 的注释：把没请求过的步骤算成未完成，会让每个没配合集的
        // 人每次都被警告一遍）。
        ConfigureAction::HejiSkippedNoCollection | ConfigureAction::MobanSkippedNoTemplate => None,
    }
}

/// 按 `configure_plan()` 给出的顺序逐步操作编辑器。
///
/// 步骤函数本身是软失败（返回 `StepOutcome`，不中断），这里只负责顺序与
/// 证据截图：`configure-headed.png` 在保存+复查之后，`preview-sent.png` 在
/// 预览之后——截图位置跟以前一致，便于和旧日志逐张对照。
///
/// 每一步的结局都进 `ConfigureReport::steps`：调用方的收尾文案要能说出「哪一步其实
/// 没落地」，而不只是「复核有没有过」。步骤本身仍然是软失败——这里只收集结局，
/// 不改控制流，也不改退出码（微信 API 草稿已经推上去了，不能因为自动化没跑完就把
/// 整条命令报成失败）。
///
/// 每个 arm 只负责「做什么 + 在哪张图」，名字交给 `recorded_step`、写入交给循环末尾
/// 唯一一处 `record`：收集这一步不再需要每个分支各自记得。
async fn run_configure_plan(
    articles_dir: &Path,
    page: &Page,
    evidence_dir: Option<&Path>,
    steps: &[String],
    names: ConfigureNames<'_>,
    draft_title: Option<&str>,
) -> ConfigureReport {
    let mut report = ConfigureReport::default();
    let profile_name = resolve_profile_name(names.profile_name);
    for action in configure_plan(steps, names.template, names.collection, profile_name) {
        let landed = match action {
            ConfigureAction::Yuanzhuang => step_yuanzhuang(page).await,
            ConfigureAction::Zanshang => step_zanshang(page).await,
            ConfigureAction::Heji(name) => step_heji(page, name).await,
            ConfigureAction::HejiSkippedNoCollection => {
                println!("▶ 合集... (skipped: --collection / [wechat] collection not set)");
                continue;
            }
            ConfigureAction::Liuyan => step_liuyan(page).await,
            ConfigureAction::Chuangzuo => step_chuangzuo(page).await,
            ConfigureAction::Moban(name) => step_moban(page, name).await,
            ConfigureAction::MobanSkippedNoTemplate => {
                println!("▶ 模板插入... (skipped: [template].name not set)");
                continue;
            }
            ConfigureAction::Mingpian(name) => step_mingpian(page, name).await,
            ConfigureAction::Baocun => step_baocun(page).await,
            ConfigureAction::Fucha => {
                let outcome = step_fucha(page, draft_title).await;
                if let Some(dir) = evidence_dir {
                    shot(page, &dir.join("configure-headed.png")).await;
                }
                outcome
            }
            ConfigureAction::Yulan => {
                // Preview-send is part of the default configure flow. The WeChat backend
                // preview endpoint needs a preusername_list; step_yulan resolves the
                // recipient as --to > WECHAT_PREVIEW_TO > <articles>/.moonpub/preview_to > page
                // auto-detect. If nothing resolves, it prints a one-time setup hint
                // and returns without failing the whole run.
                // 「不失败」不等于「成功」：结局要进报告，否则手机一部都没收到时
                // 收尾还是会打 ✓ done。
                let outcome = step_yulan(page, articles_dir, None).await;
                if let Some(dir) = evidence_dir {
                    shot(page, &dir.join("preview-sent.png")).await;
                }
                outcome
            }
        };
        // 走到这里的一定是会产生结局的步骤，名字从同一个变体取，不在 arm 里各抄一遍。
        if let Some(name) = recorded_step(&action) {
            report.record(name, landed);
        }
    }
    report
}

/// Interactive end-to-end test of the browser automation path.
///
/// Used to verify that login, draft list, editor entry, and the account-card
/// insertion flow still work after WeChat UI changes.
pub fn step_test(
    _articles_dir: &Path,
    headed: bool,
    flags: BrowserFlags<'_>,
) -> Result<String, String> {
    run(async {
        let mode = flags.mode()?;
        let session = open_browser(!headed, &mode).await?;
        let browser = session.browser;
        let page = session.page;
        let dir = std::path::PathBuf::from("/tmp/moonpub-test");
        std::fs::create_dir_all(&dir).ok();
        let mut s = 0u32;

        // ── Step 1: 导航 ──
        s += 1;
        println!("\n══ Step {s}: 导航到 mp.weixin.qq.com ══");
        wait_enter();
        page.goto("https://mp.weixin.qq.com")
            .await
            .map_err(|e| format!("nav: {e}"))?;
        let url = page.url().await.unwrap_or(None).unwrap_or_default();
        println!("  URL: {url}");
        shot(&page, &dir.join(format!("step{s:02}.png"))).await;
        if !ask_ok("页面打开？") {
            return Err("取消".into());
        }

        // ── Step 2: 登录 ──
        s += 1;
        println!("\n══ Step {s}: 登录 ══");
        println!("  等待跳转到 cgi-bin/home...");
        let url = wait_url(&page, "cgi-bin/home").await;
        let token = token_from_home_url(&url);
        println!("  token: {token}");
        shot(&page, &dir.join(format!("step{s:02}.png"))).await;
        if !ask_ok("登录成功？") {
            return Err("取消".into());
        }

        // ── Step 3: 草稿列表 ──
        s += 1;
        println!("\n══ Step {s}: 草稿列表 ══");
        wait_enter();
        page.goto(&format!(
            "https://mp.weixin.qq.com/cgi-bin/appmsg?begin=0&count=10&type=77&action=list_card&token={token}&lang=zh_CN"
        ))
        .await
        .map_err(|e| format!("list: {e}"))?;
        let ok = crate::cdp::wait_css(&page, ".weui-desktop-card__action", 15_000).await;
        println!("  列表: {}", if ok { "✅" } else { "❌" });
        shot(&page, &dir.join(format!("step{s:02}.png"))).await;
        if !ask_ok("草稿列表？") {
            return Err("取消".into());
        }

        // ── Step 4: 进入编辑器 ──
        s += 1;
        println!("\n══ Step {s}: 进入编辑器 ══");
        wait_enter();
        if let Ok(btns) = page
            .find_elements(".weui-desktop-card__action a.weui-desktop-icon-btn")
            .await
            && btns.len() >= 2
        {
            btns[1].click().await.ok();
            println!("  点击编辑按钮");
        }
        let mut edit_page: Option<Page> = None;
        for _i in 0..30 {
            sleep_ms(800).await;
            if let Ok(all) = browser.pages().await {
                for p in all {
                    if p.url()
                        .await
                        .unwrap_or(None)
                        .unwrap_or_default()
                        .contains("appmsg_edit")
                    {
                        edit_page = Some(p);
                        break;
                    }
                }
            }
            if edit_page.is_some() {
                break;
            }
        }
        let page = edit_page.unwrap_or(page);
        let cur = page.url().await.unwrap_or(None).unwrap_or_default();
        println!("  编辑器: {}", log_url_preview(&cur));
        shot(&page, &dir.join(format!("step{s:02}.png"))).await;
        sleep_ms(3_000).await;
        if !ask_ok("编辑器打开？") {
            return Err("取消".into());
        }

        // ── Step 5: 工具栏 "..." ──
        s += 1;
        println!("\n══ Step {s}: 点击工具栏 ... ══");
        wait_enter();
        let ok = retry_click(
            &page,
            &[
                "#editor_showmore",
                "//li[@id='editor_showmore']",
                ".jsInsertIcon",
            ],
            8,
            400,
        )
        .await;
        println!("  ... 按钮: {ok}");
        shot(&page, &dir.join(format!("step{s:02}.png"))).await;
        if !ask_ok("下拉菜单打开了？") {
            return Err("取消".into());
        }

        // ── Step 6a: 选择账号名片 ──
        s += 1;
        println!("\n══ Step {s}a: 选择账号名片 ══");
        wait_enter();
        let ok = retry_click(
            &page,
            &[
                "#js_editor_insertProfile",
                "//li[@id='js_editor_insertProfile']",
            ],
            6,
            300,
        )
        .await;
        println!("  账号名片菜单: {ok}");
        sleep_ms(2_000).await;
        shot(&page, &dir.join(format!("step{s:02}a_dialog.png"))).await;
        if !ask_ok("账号名片对话框打开了？") {
            return Err("取消".into());
        }

        // ── Step 6b: 搜索 + 选中卡片 ──
        s += 1;
        let env_profile = std::env::var("WECHAT_PROFILE_NAME").ok();
        let profile_name = resolve_profile_name(env_profile.as_deref()).to_owned();
        println!("\n══ Step {s}b: 搜索并选中「{profile_name}」 ══");
        wait_enter();
        let typed = page.evaluate(format!(
            r#"(() => {{
                var name = {0};
                var dialog = document.querySelector('mp-insert-profile-dialog');
                var scope = dialog ? (dialog.shadowRoot || dialog) : document;
                var inputs = scope.querySelectorAll('input[type="text"], input:not([type])');
                for (var i = 0; i < inputs.length; i++) {{
                    var inp = inputs[i];
                    if (inp.offsetParent !== null) {{
                        inp.focus();
                        inp.value = name;
                        inp.dispatchEvent(new Event('input', {{bubbles:true}}));
                        inp.dispatchEvent(new Event('change', {{bubbles:true}}));
                        return 'typed in dialog';
                    }}
                }}
                var allInputs = document.querySelectorAll('input[type="text"], input:not([type])');
                for (var i = 0; i < allInputs.length; i++) {{
                    var inp2 = allInputs[i];
                    if (inp2.offsetParent !== null && inp2.placeholder && inp2.placeholder.includes('账号')) {{
                        inp2.focus();
                        inp2.value = name;
                        inp2.dispatchEvent(new Event('input', {{bubbles:true}}));
                        inp2.dispatchEvent(new Event('change', {{bubbles:true}}));
                        return 'typed via placeholder fallback';
                    }}
                }}
                return 'no dialog input found';
            }})()"#,
            crate::cdp::js_str(&profile_name)
        )).await.ok().and_then(|v| v.value().and_then(|v| v.as_str().map(|s| s.to_owned()))).unwrap_or_default();
        println!("    搜索: {typed}");
        sleep_ms(3_000).await;
        let ok_card = retry_click(
            &page,
            &[
                &format!(
                    "//div[contains(@class, 'wx_profile_card') and .//em[contains(text(), {})]]",
                    xpath_literal(&profile_name)
                ),
                &format!(
                    "//div[contains(@class, 'wx_profile_card') and contains(., {})]",
                    xpath_literal(&profile_name)
                ),
            ],
            8,
            400,
        )
        .await;
        println!("    选中卡片: {ok_card}");
        sleep_ms(1_000).await;
        shot(&page, &dir.join(format!("step{s:02}b.png"))).await;
        if !ask_ok(&format!("选中{profile_name}了？(应有绿色边框)")) {
            return Err("取消".into());
        }

        // ── Step 6c: 点击插入 ──
        s += 1;
        println!("\n══ Step {s}c: 点击插入 ══");
        wait_enter();
        let ok4 = retry_click(
            &page,
            &[
                "//mp-image-product-dialog//button[contains(text(), '插入')]",
                "//div[contains(@class, 'weui-desktop-dialog')]//button[contains(text(), '插入')]",
                "//button[normalize-space(text())='插入']",
            ],
            10,
            400,
        )
        .await;
        println!("    插入: {ok4}");
        sleep_ms(1_000).await;
        shot(&page, &dir.join(format!("step{s:02}c.png"))).await;
        if !ask_ok("账号名片插入成功？") {
            return Err("取消".into());
        }

        println!("\n══ 🛑 Step 6 账号名片流程结束 ══\n按 Enter 关闭浏览器...");
        readline();
        std::mem::forget(browser);
        Ok("done".into())
    })
}

pub fn test_chuangzuo(headed: bool, flags: BrowserFlags<'_>) -> Result<String, String> {
    run(async {
        let mode = flags.mode()?;
        let session = setup_editor(headed, &mode).await?;
        let browser = session.browser;
        let page = session.page;
        step_yuanzhuang(&page).await;
        step_chuangzuo(&page).await;
        if headed {
            println!("\n── 创作来源测试完成，按 Enter 关闭浏览器...");
            sleep_ms(3_000).await;
            readline();
        }
        drop(browser);
        Ok("done".to_owned())
    })
}

pub fn test_zanshang(headed: bool, flags: BrowserFlags<'_>) -> Result<String, String> {
    run(async {
        let mode = flags.mode()?;
        let session = setup_editor(headed, &mode).await?;
        let browser = session.browser;
        let page = session.page;
        step_yuanzhuang(&page).await;
        dump_zanshang_dom(&page, "before").await;
        step_zanshang(&page).await;
        dump_zanshang_dom(&page, "after").await;
        if headed {
            println!("\n── 赞赏测试完成，按 Enter 关闭浏览器...");
            sleep_ms(3_000).await;
            readline();
        }
        drop(browser);
        Ok("done".to_owned())
    })
}

/// Diagnostic: dump the 赞赏 settings row and any open dialog's switch DOM so
/// selector changes are based on the real WeChat DOM, not guesses.
async fn dump_zanshang_dom(page: &Page, tag: &str) {
    let dump = page
        .evaluate(
            r#"(function(){
        var out = {row: null, dialogs: []};
        var tips = document.querySelector('.js_reward_setting_tips');
        if (tips) {
            var row = tips.closest('div');
            out.row = row ? row.outerHTML.slice(0, 1200) : tips.outerHTML.slice(0, 1200);
        }
        var dialogs = document.querySelectorAll('.weui-desktop-dialog, [class*="dialog"], [class*="popover"]');
        for (var i = 0; i < dialogs.length; i++) {
            var d = dialogs[i];
            if (d.offsetParent === null) continue;
            var html = d.outerHTML;
            if (html.indexOf('赞赏') < 0 && html.indexOf('reward') < 0) continue;
            out.dialogs.push(html.slice(0, 2000));
        }
        return JSON.stringify(out);
    })()"#,
        )
        .await
        .ok()
        .and_then(|v| v.value().and_then(|v| v.as_str().map(|s| s.to_owned())))
        .unwrap_or_default();
    println!("── zanshang DOM ({tag}): {dump}");
}

pub fn test_yulan_for_title(
    articles_dir: &Path,
    headed: bool,
    flags: BrowserFlags<'_>,
    draft_title: Option<&str>,
    to_wxname: Option<&str>,
) -> Result<String, String> {
    test_yulan_for_draft(articles_dir, headed, flags, None, draft_title, to_wxname)
}

/// Send a preview for a specific draft by appmsgid. Using the numeric id opens
/// the editor directly with a token-bearing URL instead of clicking a title in
/// the draft list, which is ambiguous when multiple drafts share one title
/// (e.g. after several pushes during iteration).
pub fn test_yulan_for_appmsgid(
    articles_dir: &Path,
    headed: bool,
    flags: BrowserFlags<'_>,
    appmsgid: &str,
    to_wxname: Option<&str>,
) -> Result<String, String> {
    test_yulan_for_draft(articles_dir, headed, flags, Some(appmsgid), None, to_wxname)
}

fn test_yulan_for_draft(
    articles_dir: &Path,
    headed: bool,
    flags: BrowserFlags<'_>,
    appmsgid: Option<&str>,
    draft_title: Option<&str>,
    to_wxname: Option<&str>,
) -> Result<String, String> {
    run(async {
        let mode = flags.mode()?;
        let session = setup_editor_for_draft(headed, &mode, appmsgid, draft_title).await?;
        let browser = session.browser;
        let page = session.page;
        step_yuanzhuang(&page).await;
        step_yulan(&page, articles_dir, to_wxname).await;
        if headed {
            println!("\n── 预览测试完成，按 Enter 关闭浏览器...");
            sleep_ms(3_000).await;
            readline();
        }
        drop(browser);
        Ok("done".to_owned())
    })
}

/// 从微信后台预览弹窗的 `<img class="preview_qrcode_img" src="data:image/png;base64,...">`
/// 里解出 PNG 字节。返回 `None` 表示还没出现二维码（调用方轮询）。
///
/// 抽成纯函数是为了单测：贴图预览是扫码制的，抓错元素或解错 base64
/// 会让用户拿到一张打不开的二维码，属于必须机器守的边界。
pub(crate) fn parse_preview_qrcode_png(js_result: &str) -> Option<Vec<u8>> {
    let v: serde_json::Value = serde_json::from_str(js_result).ok()?;
    let src = v.get("src")?.as_str()?;
    let b64 = src
        .strip_prefix("data:image/png;base64,")
        .or_else(|| src.strip_prefix("data:image/jpeg;base64,"))?;
    if b64.is_empty() {
        return None;
    }
    use base64::Engine;
    let png = base64::engine::general_purpose::STANDARD.decode(b64).ok()?;
    // PNG 魔数校验，防止 base64 解出一堆垃圾还写成 .png。
    let is_png = png.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
    let is_jpeg = png.starts_with(&[0xff, 0xd8, 0xff]);
    if png.len() < 64 || (!is_png && !is_jpeg) {
        return None;
    }
    Some(png)
}

const DEFAULT_NEWSPIC_COLLECTION: &str = "隐于流光";
const NEWSPIC_PREVIEW_RECEIPT: &str = "newspic-preview.json";
const NEWSPIC_PUBLISH_RECEIPT: &str = "newspic-published.json";
const NEWSPIC_PREVIEW_TTL_SECS: u64 = 30 * 60;
const NEWSPIC_DUPLICATE_WINDOW_SECS: u64 = 24 * 60 * 60;

/// 贴图回执按账号隔离：带 `--account <name>` 时写到
/// `<articles>/.moonpub/accounts/<name>/<file>`，否则沿用 `<articles>/.moonpub/<file>`。
/// 同一篇文章发多个贴图号时，预览回执与 24 小时重复发表守卫不会互相误匹配或误拦。
pub(crate) fn newspic_receipt_path(
    articles_dir: &Path,
    file_name: &str,
    mode: &BrowserProfileMode,
) -> std::path::PathBuf {
    let base = articles_dir.join(".moonpub");
    match mode {
        BrowserProfileMode::Account { name } => base.join("accounts").join(name).join(file_name),
        BrowserProfileMode::Persistent | BrowserProfileMode::Temporary { .. } => {
            base.join(file_name)
        }
    }
}

/// 解析贴图合集：CLI `--collection` > `[wechat] newspic_collection` > 默认「隐于流光」。
pub(crate) fn resolve_newspic_collection(flag: Option<&str>, configured: Option<&str>) -> String {
    flag.map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| configured.map(str::trim).filter(|s| !s.is_empty()))
        .unwrap_or(DEFAULT_NEWSPIC_COLLECTION)
        .to_owned()
}

fn now_unix_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// FNV-1a 64-bit，固定跨进程稳定；只用来比较同一草稿快照，不做安全用途。
pub(crate) fn fnv1a64_hex(bytes: &[u8]) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

/// 贴图草稿快照哈希：标题 + 正文摘要 + 图片数 + 各设置区文本。
/// 预览和发表各算一次，用来发现“预览之后草稿/设置被改动”。
pub(crate) fn newspic_snapshot_hash(snapshot_json: &str) -> String {
    let v: serde_json::Value = serde_json::from_str(snapshot_json).unwrap_or_default();
    let canonical = format!(
        "title={}\ncontent={}\nimages={}\nimage_srcs={}\nsettings={}",
        v["title"].as_str().unwrap_or(""),
        v["content"].as_str().unwrap_or(""),
        v["images"].as_u64().unwrap_or(0),
        v["image_srcs"].as_str().unwrap_or(""),
        v["settings"].as_str().unwrap_or(""),
    );
    fnv1a64_hex(canonical.as_bytes())
}

const NEWSPIC_SNAPSHOT_JS: &str = r#"(function(){
  var text=function(sel){
    var el=document.querySelector(sel);
    if(!el) return '';
    var raw=(el.value!==undefined && el.value!==null && String(el.value)) || el.innerText || el.textContent || '';
    return String(raw).replace(/\s+/g,' ').trim();
  };
  var titleEl=document.querySelector('#title') || document.querySelector('textarea.title') ||
    document.querySelector('input[placeholder*="标题"]') || document.querySelector('textarea[placeholder*="标题"]');
  var title=titleEl?String(titleEl.value||titleEl.innerText||'').trim():'';
  var content=text('#js_content') || text('.ProseMirror') || text('#js_article_content') || text('.js_content');
  var image_srcs=[];
  var imgs=document.querySelectorAll('img');
  for(var i=0;i<imgs.length;i++){
    var im=imgs[i];
    if(im.getClientRects().length===0) continue;
    var src=String(im.getAttribute('src')||'');
    if(src.indexOf('mmbiz')<0) continue;
    if(image_srcs.indexOf(src)<0) image_srcs.push(src);
  }
  var areas=['#js_original_box','#js_reward_setting_area','#js_comment_and_fansmsg_area','#js_article_tags_area','#js_claim_source_area','#js_insert_ad_area'];
  var settings=[];
  for(var k=0;k<areas.length;k++){
    var el=document.querySelector(areas[k]);
    settings.push(areas[k]+'='+(el?(el.innerText||'').replace(/\s+/g,' ').trim():''));
  }
  return JSON.stringify({
    title:title,
    content:content.slice(0,600),
    images:image_srcs.length,
    image_srcs:image_srcs.join('|').slice(0,1000),
    settings:settings.join(' | ').slice(0,2000)
  });
})()"#;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NewspicReceipt {
    pub title: String,
    pub snapshot: String,
    pub at: u64,
    pub output: String,
}

pub(crate) fn read_receipt(path: &Path) -> Option<NewspicReceipt> {
    let raw = std::fs::read_to_string(path).ok()?;
    let v: serde_json::Value = serde_json::from_str(&raw).ok()?;
    Some(NewspicReceipt {
        title: v["title"].as_str()?.to_owned(),
        snapshot: v["snapshot"].as_str()?.to_owned(),
        at: v["at"].as_u64()?,
        output: v["output"].as_str().unwrap_or("").to_owned(),
    })
}

pub(crate) fn write_receipt(path: &Path, receipt: &NewspicReceipt) -> Result<(), String> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("创建目录 {} 失败: {e}", parent.display()))?;
    }
    let json = serde_json::json!({
        "title": receipt.title,
        "snapshot": receipt.snapshot,
        "at": receipt.at,
        "output": receipt.output,
    });
    std::fs::write(path, format!("{json}\n"))
        .map_err(|e| format!("写回执 {} 失败: {e}", path.display()))
}

/// 发表前预览回执检查：必须同一标题、在 TTL 内；给了 `snapshot` 时还要求快照一致。
pub(crate) fn preview_receipt_error(
    preview: Option<&NewspicReceipt>,
    title: &str,
    snapshot: Option<&str>,
    now: u64,
    ttl: u64,
) -> Option<String> {
    let Some(receipt) = preview else {
        return Some(
            "没有贴图预览回执：先运行 `moonpub test-yulan --tupian --title <标题>` 并用手机扫码确认；确实要跳过请加 --force".to_owned(),
        );
    };
    if receipt.title != title {
        return Some(format!(
            "最近一次贴图预览的是「{}」，不是「{title}」：先预览这条，或加 --force",
            receipt.title
        ));
    }
    let age = now.saturating_sub(receipt.at);
    if age > ttl {
        return Some(format!(
            "贴图预览回执已过期（{age} 秒前，超过 {ttl} 秒）：重新运行 test-yulan --tupian 扫码确认，或加 --force"
        ));
    }
    if snapshot.is_some_and(|snapshot| receipt.snapshot != snapshot) {
        return Some(
            "草稿或设置相比预览时已变化（快照不一致）：重新预览确认后再发表，或加 --force"
                .to_owned(),
        );
    }
    None
}

/// 本地重复发表保护：同一标题 + 同一快照在窗口期内已提交过就拒绝，避免双击/重跑误发。
pub(crate) fn duplicate_publish_error(
    published: Option<&NewspicReceipt>,
    title: &str,
    snapshot: &str,
    now: u64,
    window: u64,
) -> Option<String> {
    let receipt = published?;
    if receipt.title != title || receipt.snapshot != snapshot {
        return None;
    }
    let age = now.saturating_sub(receipt.at);
    if age < window {
        return Some(format!(
            "「{title}」同一份草稿在 {age} 秒前已提交发表，拒绝重复发表；确需重发请加 --force"
        ));
    }
    None
}

/// 贴图（newspic）预览：走网页后台贴图编辑器自带的 `#js_preview` 按钮，
/// 弹出「使用微信扫码预览」对话框，抓 `img.preview_qrcode_img` 的 base64
/// 存成 PNG。贴图预览是扫码制，`message/mass/preview` 发微信号那条路对
/// 贴图返回 48001/400，不能复用 `test-yulan` 的 type=10 接口。
/// 发表前准备：预览与发表共用，保证手机扫码看到的就是将要发表的状态。
async fn eval_in_frame(page: &Page, url_fragment: &str, js: &str) -> Option<String> {
    for frame in page.frames().await.ok()? {
        let url = page
            .frame_url(frame.clone())
            .await
            .ok()
            .flatten()
            .unwrap_or_default();
        if !url.contains(url_fragment) {
            continue;
        }
        let ctx = page.frame_execution_context(frame).await.ok().flatten()?;
        let params = EvaluateParams::builder()
            .expression(js)
            .context_id(ctx)
            .return_by_value(true)
            .build()
            .ok()?;
        return page
            .evaluate(params)
            .await
            .ok()?
            .into_value::<String>()
            .ok();
    }
    None
}

/// 贴图广告允许操作的（tab 文案, 展示项文案）白名单。
/// 只有这两个页面标签会进入 CDP 表达式，其它文案一律拒绝。
const NEWSPIC_AD_SHOWS: [(&str, &str); 2] = [
    ("留言区广告", "展示留言区广告"),
    ("关键词广告", "展示关键词广告"),
];

/// 按标签文案点击 tab 的脚本模板；标签通过 JSON 编码后替换占位符，禁止单引号字面量拼接。
const NEWSPIC_TAB_TARGET_JS: &str = r#"(function(){
  var target=__TARGET__;
  var ts=document.querySelectorAll('[role=tab]');
  for(var i=0;i<ts.length;i++){
    if((ts[i].innerText||'').replace(/\s+/g,'')===target){ts[i].click();return 'clicked';}
  }
  return 'not-found';
})()"#;

/// 按展示项文案点击单选按钮的脚本模板；标签通过 JSON 编码后替换占位符。
const NEWSPIC_OPTION_TARGET_JS: &str = r#"(function(){
  var target=__TARGET__;
  var ls=document.querySelectorAll('.adui-radio-base');
  for(var i=0;i<ls.length;i++){
    if((ls[i].innerText||'').replace(/\s+/g,'')===target){ls[i].click();return 'clicked';}
  }
  return 'not-found';
})()"#;

/// 把标签作为 JSON 字符串字面量嵌入脚本模板（`serde_json::to_string` 负责转义，
/// 不把外部字符串拼进单引号 JS 字面量）。
fn newspic_label_target_js(template: &str, label: &str) -> Option<String> {
    let literal = serde_json::to_string(label).ok()?;
    Some(template.replace("__TARGET__", &literal))
}

/// 生成点击贴图广告 tab 的脚本；标签不在白名单内返回 `None`。
fn newspic_tab_click_js(tab: &str) -> Option<String> {
    if !NEWSPIC_AD_SHOWS.iter().any(|(t, _)| *t == tab) {
        return None;
    }
    newspic_label_target_js(NEWSPIC_TAB_TARGET_JS, tab)
}

/// 生成点击贴图广告展示项的脚本；文案不在白名单内返回 `None`。
fn newspic_option_click_js(option: &str) -> Option<String> {
    if !NEWSPIC_AD_SHOWS.iter().any(|(_, o)| *o == option) {
        return None;
    }
    newspic_label_target_js(NEWSPIC_OPTION_TARGET_JS, option)
}

/// 贴图广告设置：只点「留言区广告 / 关键词广告」两个 tab 的“展示”项并确认；
/// 「文中广告」保持“不开启”，不进入、不修改。
async fn prepare_newspic_ad_shows(page: &Page) {
    println!("▶ 广告展示项（贴图）...");
    for (tab, option) in NEWSPIC_AD_SHOWS {
        let (Some(tab_js), Some(opt_js)) =
            (newspic_tab_click_js(tab), newspic_option_click_js(option))
        else {
            println!("  ⚠ 广告标签不在白名单「{tab} / {option}」 — skipping");
            continue;
        };
        let open = page
            .eval_text(
                r#"(function(){
                  var d=document.querySelector('.weui-desktop-dialog');
                  if(d && d.getClientRects().length>0) return 'already';
                  var el=document.querySelector('#js_insert_ad_area .js_insert_ad_allow_click');
                  if(!el) return 'no-opener';
                  el.scrollIntoView({block:'center'});
                  el.click();
                  return 'clicked';
                })()"#,
            )
            .await;
        if open == "no-opener" {
            println!("  ⚠ 广告设置入口未找到 — skipping");
            return;
        }
        sleep_ms(1_500).await;
        let tab_click = eval_in_frame(page, "daihuo.qq.com", &tab_js).await;
        sleep_ms(600).await;
        let opt_click = eval_in_frame(page, "daihuo.qq.com", &opt_js).await;
        let confirm_js = r#"(function(){
          var bs=document.querySelectorAll('button');
          for(var i=0;i<bs.length;i++){
            if((bs[i].innerText||bs[i].textContent||'').replace(/\s+/g,'')==='确认'){bs[i].click();return 'clicked';}
          }
          return 'not-found';
        })()"#;
        let confirmed = eval_in_frame(page, "daihuo.qq.com", confirm_js).await;
        println!(
            "  · {tab}: tab={:?}, {option}={:?}, 确认={confirmed:?}",
            tab_click, opt_click
        );
        sleep_ms(1_000).await;
    }
    let state = page
        .eval_text(
            r#"(function(){var el=document.querySelector('#js_insert_ad_area');return el?(el.innerText||'').replace(/\s+/g,' ').trim():'';})()"#,
        )
        .await;
    if state.contains("不开启文中广告")
        && state.contains("展示关键词广告")
        && state.contains("展示留言区广告")
    {
        println!("  ✅ 文中广告保持不开启，关键词/留言区广告均为展示");
    } else {
        println!("  ⚠ 广告展示项未核实 — 当前显示「{state}」");
    }
}

/// 贴图合集设置：打开合集弹窗，选中指定合集（默认「隐于流光」）并确认。
async fn prepare_newspic_collection(page: &Page, collection: &str) {
    println!("▶ 合集（贴图）：选择「{collection}」...");
    let opened = page
        .eval_text(
            r#"(function(){
              var root=document.getElementById('js_article_tags_area');
              if(!root) return 'no-root';
              var el=root.querySelector('.allow_click_opr') || root.querySelector('label');
              if(!el) return 'no-opener';
              el.scrollIntoView({block:'center'});
              el.click();
              return 'clicked';
            })()"#,
        )
        .await;
    sleep_ms(1_200).await;
    let value_js = r#"(function(){
      var d=document.querySelector('.album-setting-dialog');
      if(!d || d.getClientRects().length===0) return JSON.stringify({visible:false});
      var i=d.querySelector('input[placeholder="请选择合集"]');
      return JSON.stringify({visible:true,value:i?i.value:''});
    })()"#;
    let mut state: serde_json::Value =
        serde_json::from_str(&page.eval_text(value_js).await).unwrap_or_default();
    if !state["visible"].as_bool().unwrap_or(false) {
        println!("  ⚠ 合集弹窗未打开 (opened={opened:?}) — skipping");
        return;
    }
    let current = state["value"].as_str().unwrap_or("").to_owned();
    if current != collection {
        // 打开下拉。微信编辑器忽略 JS 合成焦点事件，用可信 CDP 坐标点击输入框。
        let rect = page
            .eval_text(
                r#"(function(){
                  var i=document.querySelector('.album-setting-dialog input[placeholder="请选择合集"]');
                  if(!i) return '';
                  i.scrollIntoView({block:'center'});
                  var r=i.getBoundingClientRect();
                  return JSON.stringify({x:Math.round(r.x+r.width/2),y:Math.round(r.y+r.height/2)});
                })()"#,
            )
            .await;
        let v: serde_json::Value = serde_json::from_str(&rect).unwrap_or_default();
        let click_x = v["x"].as_f64().unwrap_or(0.0);
        let click_y = v["y"].as_f64().unwrap_or(0.0);
        if click_x > 0.0 && click_y > 0.0 {
            page.click(chromiumoxide::layout::Point {
                x: click_x,
                y: click_y,
            })
            .await
            .ok();
        }
        sleep_ms(900).await;
        let target_js = serde_json::to_string(collection).unwrap_or_else(|_| "\"\"".to_owned());
        let option_js = r#"(function(){
          var vis=function(el){return !!el && el.getClientRects().length>0;};
          var target=__TARGET__;
          var d=document.querySelector('.album-setting-dialog');
          if(!d) return 'no-dialog';
          var all=d.querySelectorAll('*');
          for(var i=0;i<all.length;i++){
            var el=all[i];
            if(el.children.length!==0 || !vis(el)) continue;
            var t=(el.textContent||'').replace(/\s+/g,'').trim();
            if(t===target){ el.scrollIntoView({block:'center'}); el.click(); return 'clicked'; }
          }
          for(var j=0;j<all.length;j++){
            var e2=all[j];
            if(e2.children.length!==0 || !vis(e2)) continue;
            var t2=(e2.textContent||'').replace(/\s+/g,'').trim();
            if(t2.indexOf(target)>=0){ e2.scrollIntoView({block:'center'}); e2.click(); return 'clicked-partial'; }
          }
          var box=d.querySelector('.select-opts-con');
          return 'option-not-found:'+(box?box.innerText.replace(/\s+/g,' ').slice(0,200):'no-box');
        })()"#
            .replace("__TARGET__", &target_js);
        let picked = page.eval_text(&option_js).await;
        sleep_ms(700).await;
        state = serde_json::from_str(&page.eval_text(value_js).await).unwrap_or_default();
        if state["value"].as_str().unwrap_or("") != collection {
            // JS click 未生效时，再对目标选项发一次可信坐标点击。
            let opt_rect_js = r#"(function(){
              var vis=function(el){return !!el && el.getClientRects().length>0;};
              var target=__TARGET__;
              var d=document.querySelector('.album-setting-dialog');
              if(!d) return '';
              var all=d.querySelectorAll('*');
              for(var i=0;i<all.length;i++){
                var el=all[i];
                if(el.children.length!==0 || !vis(el)) continue;
                var t=(el.textContent||'').replace(/\s+/g,'').trim();
                if(t!==target) continue;
                var r=el.getBoundingClientRect();
                return JSON.stringify({x:Math.round(r.x+r.width/2),y:Math.round(r.y+r.height/2)});
              }
              return '';
            })()"#
                .replace("__TARGET__", &target_js);
            let opt_rect = page.eval_text(&opt_rect_js).await;
            let ov: serde_json::Value = serde_json::from_str(&opt_rect).unwrap_or_default();
            let ox = ov["x"].as_f64().unwrap_or(0.0);
            let oy = ov["y"].as_f64().unwrap_or(0.0);
            if ox > 0.0 && oy > 0.0 {
                page.click(chromiumoxide::layout::Point { x: ox, y: oy })
                    .await
                    .ok();
                sleep_ms(700).await;
            }
        }
        println!("  · 合集下拉: {picked:?}");
    } else {
        println!("  · 合集已是「{collection}」，无需重选");
    }
    let confirm = page
        .eval_text(
            r#"(function(){
              var d=document.querySelector('.album-setting-dialog');
              if(!d || d.getClientRects().length===0) return 'no-dialog';
              var b=d.querySelector('.weui-desktop-btn_primary');
              if(!b) return 'no-confirm';
              b.click();
              return 'clicked';
            })()"#,
        )
        .await;
    sleep_ms(1_000).await;
    let after = page
        .eval_text(
            r#"(function(){var el=document.getElementById('js_article_tags_area');return el?(el.innerText||'').replace(/\s+/g,' ').trim():'';})()"#,
        )
        .await;
    if after.contains(collection) {
        println!("  ✅ 合集已选择「{collection}」 (确认={confirm:?})");
    } else {
        println!("  ⚠ 合集未核实 — 当前显示「{after}」 (确认={confirm:?})");
    }
}

async fn prepare_newspic_before_publish(page: &Page, collection: &str) {
    // 顺序按后台真实发表前流程：赞赏 → 留言 → 合集 → 创作来源 → 广告展示项 → 保存。
    // 文章现成的步骤直接借用，不另造一套；原创入口在贴图编辑器中隐藏，不强行改 DOM。
    let _ = step_zanshang_newspic(page).await;
    let _ = step_liuyan(page).await;
    prepare_newspic_collection(page, collection).await;
    let _ = step_chuangzuo(page).await;
    prepare_newspic_ad_shows(page).await;
    let _ = step_baocun(page).await;
}

pub fn test_yulan_tupian(
    headed: bool,
    flags: BrowserFlags<'_>,
    articles_dir: &Path,
    draft_title: Option<&str>,
    output: Option<&str>,
    collection: Option<&str>,
) -> Result<String, String> {
    let Some(title) = draft_title.filter(|t| !t.trim().is_empty()) else {
        return Err("test-yulan --tupian 需要 --title <贴图草稿标题>".to_owned());
    };
    let collection = resolve_newspic_collection(collection, None);
    let mode = flags.mode()?;
    let preview_receipt = newspic_receipt_path(articles_dir, NEWSPIC_PREVIEW_RECEIPT, &mode);
    run(async {
        let session =
            crate::cdp::setup_newspic_editor_for_title(headed, &mode, Some(title)).await?;
        let browser = session.browser;
        let page = session.page;
        // 编辑器是 Vue SPA，进页面后按钮事件还没绑定好，立刻点会落空。
        sleep_ms(3000).await;

        // 发表前准备在这里一次做完并保存：赞赏/留言/合集/创作来源/广告/保存。
        // 确认后的 publish-tupian 只校验快照再点发表，不再重跑这些步骤。
        prepare_newspic_before_publish(&page, &collection).await;
        let snapshot_json = page.eval_text(NEWSPIC_SNAPSHOT_JS).await;
        let snapshot = newspic_snapshot_hash(&snapshot_json);

        // 触发原生预览按钮。微信编辑器忽略 JS 合成点击(isTrusted=false)，
        // 所以这里用坐标发可信 CDP 点击（和项目其它弹窗按钮一致）。
        let rect = page
            .eval_text(
                r#"(function(){
                    var b=document.querySelector('#js_preview');
                    if(!b) return '';
                    b.scrollIntoView({block:'center'});
                    var r=b.getBoundingClientRect();
                    return JSON.stringify({x:Math.round(r.x+r.width/2),y:Math.round(r.y+r.height/2)});
                })()"#,
            )
            .await;
        let rect: serde_json::Value = serde_json::from_str(&rect).unwrap_or_default();
        let x = rect["x"].as_f64().unwrap_or(0.0);
        let y = rect["y"].as_f64().unwrap_or(0.0);
        if x <= 0.0 || y <= 0.0 {
            drop(browser);
            return Err(
                "找不到贴图编辑器预览按钮 (#js_preview)，确认 --title 命中的是贴图草稿".to_owned(),
            );
        }
        println!("▶ 贴图预览：点击原生预览按钮，等待二维码...");
        page.click(chromiumoxide::layout::Point { x, y }).await.ok();

        // 轮询二维码。微信编辑器首次点预览可能先触发自动保存(sub=update)，
        // 草稿落库后才弹扫码框——所以每隔几秒补点一次，直到二维码出现。
        let read_js = r#"(function(){
            var img=document.querySelector('img.preview_qrcode_img');
            if(!img || !img.src) return JSON.stringify({src:''});
            return JSON.stringify({src:img.src.substring(0,200000)});
        })()"#;
        let mut png: Option<Vec<u8>> = None;
        for _attempt in 0..8 {
            sleep_ms(2000).await;
            let js_result = page.eval_text(read_js).await;
            if let Some(bytes) = parse_preview_qrcode_png(&js_result) {
                png = Some(bytes);
                break;
            }
            // 首次点击已在循环前做过；这里只补点，防止 SPA 首次事件没绑定上。
            page.click(chromiumoxide::layout::Point { x, y }).await.ok();
        }
        let png = match png {
            Some(p) => p,
            None => {
                drop(browser);
                return Err(
                    "等待二维码超时：贴图编辑器未弹出扫码预览，可能内容未保存或草稿类型不对"
                        .to_owned(),
                );
            }
        };
        let out = output.unwrap_or("tupian-preview-qrcode.png");
        if let Some(parent) = Path::new(out)
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
        {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("创建二维码目录 {} 失败: {e}", parent.display()))?;
        }
        std::fs::write(out, &png).map_err(|e| format!("写二维码文件失败 {out}: {e}"))?;
        println!("  ✅ 贴图预览二维码已保存: {out} ({} bytes)", png.len());
        let receipt = NewspicReceipt {
            title: title.to_owned(),
            snapshot,
            at: now_unix_secs(),
            output: out.to_owned(),
        };
        write_receipt(&preview_receipt, &receipt)?;
        println!(
            "    已记录预览回执: {}（30 分钟内可带校验发表）",
            preview_receipt.display()
        );
        println!("    用手机微信扫码即可在手机上看到这条贴图的真实效果。");
        println!("    二维码有时效，请尽快扫；扫开后可转发给朋友。");
        drop(browser);
        Ok(out.to_owned())
    })
}

/// `inspect-tupian`：只读打开贴图编辑器，输出当前类型、图片数、设置区文本、快照
/// 及与最近预览回执的匹配情况；不修改、不保存、不预览、不发表。
/// 默认无头（headless）运行，`--headed` 才显示窗口。
pub fn inspect_tupian(
    headed: bool,
    flags: BrowserFlags<'_>,
    articles_dir: &Path,
    draft_title: Option<&str>,
) -> Result<String, String> {
    let Some(title) = draft_title.filter(|t| !t.trim().is_empty()) else {
        return Err("inspect-tupian 需要 --title <贴图草稿标题>".to_owned());
    };
    let mode = flags.mode()?;
    let preview_receipt = newspic_receipt_path(articles_dir, NEWSPIC_PREVIEW_RECEIPT, &mode);
    run(async {
        let session =
            crate::cdp::setup_newspic_editor_for_title(headed, &mode, Some(title)).await?;
        let browser = session.browser;
        let page = session.page;
        sleep_ms(3000).await;
        let url = page.url().await.unwrap_or(None).unwrap_or_default();
        let type_ok = url.contains("appmsg_edit") && url.contains("type=77");
        let body = page
            .eval_text("(function(){return (document.body&&document.body.innerText||'').slice(0,4000);})()")
            .await;
        let title_found = body.contains(title);
        let snapshot_json = page.eval_text(NEWSPIC_SNAPSHOT_JS).await;
        let snapshot = newspic_snapshot_hash(&snapshot_json);
        let snap: serde_json::Value = serde_json::from_str(&snapshot_json).unwrap_or_default();
        let now = now_unix_secs();
        let preview = read_receipt(&preview_receipt);
        let preview_error = preview_receipt_error(
            preview.as_ref(),
            title,
            Some(&snapshot),
            now,
            NEWSPIC_PREVIEW_TTL_SECS,
        );
        let report = serde_json::json!({
            "url": url,
            "type_ok": type_ok,
            "title_found": title_found,
            "title": snap["title"],
            "images": snap["images"],
            "content_excerpt": snap["content"],
            "settings": snap["settings"],
            "snapshot": snapshot,
            "preview_receipt": {
                "present": preview.is_some(),
                "matches_current": preview_error.is_none(),
                "error": preview_error,
            }
        });
        drop(browser);
        if !type_ok || !title_found {
            return Err(format!(
                "没有命中贴图草稿「{title}」(type_ok={type_ok}, title_found={title_found}): {report}"
            ));
        }
        Ok(serde_json::to_string_pretty(&report).unwrap_or_else(|_| report.to_string()))
    })
}

/// 判断后台首页文本里是否出现「这条标题已经提交发表/发表成功」的证据。
///
/// 不能只看整页是否出现「已发表」：首页会列出很多历史文章，任何一条都
/// 能让恒真的 `body.contains("已发表")` 误报。这里要求标题附近（前后 160
/// 字符）出现 `审核中` / `已发表` / `发表成功`，把「近期草稿」里的同名项
/// 和「近期发表」里的其它文章区分开。
pub(crate) fn newspic_publish_evidence(body: &str, title: &str) -> bool {
    let target: Vec<char> = title.chars().collect();
    let chars: Vec<char> = body.chars().collect();
    if target.is_empty() || target.len() > chars.len() {
        return false;
    }
    for i in 0..=(chars.len() - target.len()) {
        if chars[i..i + target.len()] != target[..] {
            continue;
        }
        // 后台首页把状态放在标题前面（「审核中 标题」），历史记录也可能
        // 放在标题后面（「标题 已发表」）；窗口必须小，不能把相邻文章的
        // 状态误算作这条的证据。
        let before: String = chars[i.saturating_sub(24)..i].iter().collect();
        let after_start = i + target.len();
        let after_end = (after_start + 12).min(chars.len());
        let after: String = chars[after_start..after_end].iter().collect();
        if ["审核中", "已发表", "发表成功"]
            .iter()
            .any(|s| before.contains(s) || after.contains(s))
        {
            return true;
        }
    }
    false
}

/// 贴图（newspic）发表：网页后台「草稿箱 → 贴图」里打开指定草稿，
/// 点原生发表按钮，再点确认弹窗主按钮。API `freepublish/submit` 对当前
/// 个人订阅号返回 48001，所以只能走后台；贴图发表也不需要群发通知。
async fn find_newspic_editor_page(
    browser: &chromiumoxide::Browser,
    fallback: Page,
    title: &str,
) -> Result<Page, String> {
    let mut page = fallback;
    // WeChat 打开草稿可能落在草稿列表旧页 / new-tab-page；按 URL + 标题选编辑器页。
    if let Ok(pages) = browser.pages().await {
        for p in pages {
            let url = p.url().await.unwrap_or(None).unwrap_or_default();
            if !url.contains("appmsg_edit") || !url.contains("type=77") {
                continue;
            }
            let body = p
                .eval_text(
                    "(function(){return (document.body&&document.body.innerText||'').slice(0,4000);})()",
                )
                .await;
            if body.contains(title) {
                page = p;
                break;
            }
        }
    }
    let url = page.url().await.unwrap_or(None).unwrap_or_default();
    if !url.contains("appmsg_edit") || !url.contains("type=77") {
        return Err("没有打开 type=77 贴图编辑器，拒绝发表".to_owned());
    }
    let body = page
        .eval_text(
            "(function(){return (document.body&&document.body.innerText||'').slice(0,4000);})()",
        )
        .await;
    if !body.contains(title) {
        return Err(format!("贴图编辑器标题不含 {title}，拒绝发表"));
    }
    Ok(page)
}

/// 发表前回执校验：预览必须同标题、未过期、快照一致；且 24 小时内不能重发同一草稿。
fn check_newspic_publish_guards(
    preview_path: &Path,
    publish_path: &Path,
    title: &str,
    snapshot: &str,
) -> Result<(), String> {
    let now = now_unix_secs();
    let preview = read_receipt(preview_path);
    if let Some(error) = preview_receipt_error(
        preview.as_ref(),
        title,
        Some(snapshot),
        now,
        NEWSPIC_PREVIEW_TTL_SECS,
    ) {
        return Err(error);
    }
    let published = read_receipt(publish_path);
    if let Some(error) = duplicate_publish_error(
        published.as_ref(),
        title,
        snapshot,
        now,
        NEWSPIC_DUPLICATE_WINDOW_SECS,
    ) {
        return Err(error);
    }
    Ok(())
}

async fn submit_newspic_publish(page: &Page, title: &str) -> Result<String, String> {
    // 第一次点可能只是自动保存；若确认弹窗未出现，再点一次后立即停。
    let send_js = r#"(function(){
        var b=document.querySelector('#js_send');
        if(!b) return '';
        b.scrollIntoView({block:'center'});
        var r=b.getBoundingClientRect();
        return JSON.stringify({x:Math.round(r.x+r.width/2),y:Math.round(r.y+r.height/2)});
    })()"#;
    let send: serde_json::Value =
        serde_json::from_str(&page.eval_text(send_js).await).unwrap_or_default();
    let sx = send["x"].as_f64().unwrap_or(0.0);
    let sy = send["y"].as_f64().unwrap_or(0.0);
    if sx <= 0.0 || sy <= 0.0 {
        return Err("找不到贴图编辑器发表按钮 #js_send".to_owned());
    }
    println!("▶ 贴图发表：点击原生发表按钮，等待确认弹窗...");
    page.click(chromiumoxide::layout::Point { x: sx, y: sy })
        .await
        .ok();
    sleep_ms(4_000).await;
    let confirm_js = r#"(function(){
        var b=document.querySelector('.new_mass_send_dialog .weui-desktop-btn_primary');
        if(!b) return '';
        var r=b.getBoundingClientRect();
        return JSON.stringify({x:Math.round(r.x+r.width/2),y:Math.round(r.y+r.height/2),text:(b.innerText||'').trim()});
    })()"#;
    let mut confirm: serde_json::Value =
        serde_json::from_str(&page.eval_text(confirm_js).await).unwrap_or_default();
    if confirm["x"].as_f64().unwrap_or(0.0) <= 0.0 {
        page.click(chromiumoxide::layout::Point { x: sx, y: sy })
            .await
            .ok();
        sleep_ms(4_000).await;
        confirm = serde_json::from_str(&page.eval_text(confirm_js).await).unwrap_or_default();
    }
    let cx = confirm["x"].as_f64().unwrap_or(0.0);
    let cy = confirm["y"].as_f64().unwrap_or(0.0);
    if confirm["text"].as_str() != Some("发表") || cx <= 0.0 || cy <= 0.0 {
        return Err(format!("确认按钮未就绪，未发表: {confirm}"));
    }
    println!("  → 只点一次确认按钮「发表」，不会补点");
    page.click(chromiumoxide::layout::Point { x: cx, y: cy })
        .await
        .ok();
    let mut result = String::new();
    let mut evidence = false;
    for _ in 0..20 {
        sleep_ms(2_000).await;
        result = page.eval_text(r#"(function(){return JSON.stringify({url:location.href,body:(document.body&&document.body.innerText||'').replace(/\s+/g,' ').slice(-2400)});})()"#).await;
        let v: serde_json::Value = serde_json::from_str(&result).unwrap_or_default();
        evidence = newspic_publish_evidence(v["body"].as_str().unwrap_or(""), title);
        if evidence {
            break;
        }
    }
    if evidence {
        Ok(result)
    } else {
        Err(format!(
            "贴图发表结果未确认，请到公众号后台核实: {title}; last={result}"
        ))
    }
}

/// 默认无头（headless）运行：登录态复用持久 Chrome profile；没有可复用会话时
/// 快速失败并提示 `moonpub login` 或加 `--headed` 扫码。
pub fn publish_tupian(
    headed: bool,
    flags: BrowserFlags<'_>,
    articles_dir: &Path,
    draft_title: Option<&str>,
    collection: Option<&str>,
    force: bool,
) -> Result<String, String> {
    let Some(title) = draft_title.filter(|t| !t.trim().is_empty()) else {
        return Err("publish-tupian 需要 --title <贴图草稿标题>".to_owned());
    };
    let collection = resolve_newspic_collection(collection, None);
    let mode = flags.mode()?;
    let preview_path = newspic_receipt_path(articles_dir, NEWSPIC_PREVIEW_RECEIPT, &mode);
    let publish_path = newspic_receipt_path(articles_dir, NEWSPIC_PUBLISH_RECEIPT, &mode);
    if !force {
        let preview = read_receipt(&preview_path);
        if let Some(error) = preview_receipt_error(
            preview.as_ref(),
            title,
            None,
            now_unix_secs(),
            NEWSPIC_PREVIEW_TTL_SECS,
        ) {
            return Err(error);
        }
    }
    run(async {
        let session =
            crate::cdp::setup_newspic_editor_for_title(headed, &mode, Some(title)).await?;
        let browser = session.browser;
        sleep_ms(3_000).await;
        let page = find_newspic_editor_page(&browser, session.page, title).await?;

        // 预览（test-yulan --tupian）已经设置并保存草稿，确认无误后直接校验快照
        // 再点发表，不重跑设置流程；只有 --force 跳过预览回执时才先补齐设置。
        if force {
            prepare_newspic_before_publish(&page, &collection).await;
        }
        let snapshot_json = page.eval_text(NEWSPIC_SNAPSHOT_JS).await;
        let snapshot = newspic_snapshot_hash(&snapshot_json);
        if !force
            && let Err(error) =
                check_newspic_publish_guards(&preview_path, &publish_path, title, &snapshot)
        {
            drop(browser);
            return Err(error);
        }

        let result = submit_newspic_publish(&page, title).await;
        drop(browser);
        if let Ok(result) = result {
            let receipt = NewspicReceipt {
                title: title.to_owned(),
                snapshot,
                at: now_unix_secs(),
                output: "published".to_owned(),
            };
            if let Err(error) = write_receipt(&publish_path, &receipt) {
                println!("  ⚠ 已提交发表，但写回执失败: {error}");
            }
            println!("  ✅ 贴图发表已提交: {title}");
            Ok(result)
        } else {
            result
        }
    })
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use crate::cdp::{BrowserFlags, BrowserProfileMode};

    use crate::publish_steps::StepOutcome;

    use super::{
        ConfigureAction, ConfigureReport, DEFAULT_NEWSPIC_COLLECTION, NEWSPIC_PREVIEW_RECEIPT,
        NEWSPIC_PUBLISH_RECEIPT, NEWSPIC_TAB_TARGET_JS, NewspicReceipt, configure_closing_line,
        configure_plan, duplicate_publish_error, fnv1a64_hex, is_valid_configure_step,
        log_url_preview, newspic_label_target_js, newspic_option_click_js,
        newspic_publish_evidence, newspic_receipt_path, newspic_snapshot_hash,
        newspic_tab_click_js, now_unix_secs, parse_preview_qrcode_png, preview_receipt_error,
        read_receipt, recorded_step, resolve_article_collection, resolve_newspic_collection,
        resolve_profile_name, step_enabled, token_from_home_url, unconfirmed_next_command,
        write_receipt, xpath_literal,
    };

    fn steps(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    // ── 贴图发表成功判据 ────────────────────────────────────────────────────
    #[test]
    fn newspic_evidence_requires_status_near_the_title() {
        let title = "贴图验证-日落-1216";
        assert!(newspic_publish_evidence(
            &format!("近期发表 今天 01:06 审核中 {title} 0 0"),
            title
        ));
        assert!(newspic_publish_evidence(
            &format!("近期发表 {title} 已发表 今天 01:06"),
            title
        ));
        // 只有别的历史文章已发表，不能证明这条贴图发表成功。
        assert!(!newspic_publish_evidence(
            &format!("近期草稿 {title} 更新于 01:05 近期发表 别的文章 已发表 昨天"),
            title
        ));
        assert!(!newspic_publish_evidence("近期发表 别的文章 已发表", title));
        assert!(!newspic_publish_evidence("审核中 别的文章", ""));
    }

    // ── 贴图广告 JS 标签编码与白名单 ───────────────────────────────────────
    #[test]
    fn newspic_ad_click_js_json_encodes_allowlisted_labels() {
        let tab_js = newspic_tab_click_js("留言区广告").expect("白名单 tab 应生成脚本");
        assert!(tab_js.contains(r#"var target="留言区广告";"#), "{tab_js}");
        assert!(
            !tab_js.contains("==='留言区广告'"),
            "禁止单引号拼接标签：{tab_js}"
        );

        let opt_js = newspic_option_click_js("展示关键词广告").expect("白名单展示项应生成脚本");
        assert!(
            opt_js.contains(r#"var target="展示关键词广告";"#),
            "{opt_js}"
        );
        assert!(!opt_js.contains("==='展示关键词广告'"), "{opt_js}");
    }

    #[test]
    fn newspic_ad_click_js_rejects_labels_outside_the_allowlist() {
        for bad in ["", "任意标签", "');alert(1);//", "展示留言区广告'"] {
            assert!(newspic_tab_click_js(bad).is_none(), "tab 应拒绝 {bad:?}");
            assert!(
                newspic_option_click_js(bad).is_none(),
                "option 应拒绝 {bad:?}"
            );
        }
    }

    #[test]
    fn newspic_label_target_js_escapes_json_literal_not_single_quotes() {
        let js = newspic_label_target_js(NEWSPIC_TAB_TARGET_JS, "a'b\"c\\d").expect("应生成脚本");
        assert!(js.contains(r#"var target="a'b\"c\\d";"#), "{js}");
        assert!(!js.contains("__TARGET__"), "{js}");
    }

    // ── 贴图预览二维码解析 ──────────────────────────────────────────────────
    #[test]
    fn preview_qrcode_decodes_png_data_url() {
        // PNG 魔数 + 至少 64 字节，尾随任意内容。
        let mut raw = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
        raw.extend(vec![0u8; 80]);
        use base64::Engine;
        let b64 = base64::engine::general_purpose::STANDARD.encode(&raw);
        let js = format!(r#"{{"src":"data:image/png;base64,{b64}"}}"#);
        let out = parse_preview_qrcode_png(&js).expect("应解出 PNG 字节");
        assert_eq!(out, raw);
    }

    #[test]
    fn preview_qrcode_rejects_empty_not_ready_and_garbage() {
        assert!(parse_preview_qrcode_png(r#"{"src":""}"#).is_none());
        assert!(parse_preview_qrcode_png(r#"{"src":"data:image/png;base64,"}"#).is_none());
        assert!(parse_preview_qrcode_png("not json").is_none());
        assert!(parse_preview_qrcode_png(r#"{}"#).is_none());
        // base64 解出的不是 PNG/JPEG 魔数 → 拒绝，避免写出打不开的二维码。
        use base64::Engine;
        let junk = base64::engine::general_purpose::STANDARD.encode(b"hello world not an image");
        let js = format!(r#"{{"src":"data:image/png;base64,{junk}"}}"#);
        assert!(parse_preview_qrcode_png(&js).is_none());
    }

    fn sample_receipt(title: &str, snapshot: &str, at: u64) -> NewspicReceipt {
        NewspicReceipt {
            title: title.to_owned(),
            snapshot: snapshot.to_owned(),
            at,
            output: "qr.png".to_owned(),
        }
    }

    #[test]
    fn resolve_newspic_collection_prefers_flag_then_config_then_default() {
        assert_eq!(
            resolve_newspic_collection(Some("合集A"), Some("合集B")),
            "合集A"
        );
        assert_eq!(resolve_newspic_collection(None, Some("合集B")), "合集B");
        assert_eq!(
            resolve_newspic_collection(Some("  "), None),
            DEFAULT_NEWSPIC_COLLECTION
        );
        assert_eq!(
            resolve_newspic_collection(None, Some("")),
            DEFAULT_NEWSPIC_COLLECTION
        );
    }

    #[test]
    fn fnv1a64_hex_is_stable() {
        assert_eq!(fnv1a64_hex(b""), "cbf29ce484222325");
        assert_eq!(fnv1a64_hex(b"a"), "af63dc4c8601ec8c");
        assert_ne!(fnv1a64_hex(b"a"), fnv1a64_hex(b"b"));
    }

    #[test]
    fn snapshot_hash_changes_when_title_content_images_or_settings_change() {
        let base = r#"{"title":"T","content":"C","images":1,"image_srcs":"u","settings":"a"}"#;
        let h = newspic_snapshot_hash(base);
        assert_eq!(h.len(), 16);
        assert_eq!(h, newspic_snapshot_hash(base));
        for changed in [
            r#"{"title":"T2","content":"C","images":1,"image_srcs":"u","settings":"a"}"#,
            r#"{"title":"T","content":"C2","images":1,"image_srcs":"u","settings":"a"}"#,
            r#"{"title":"T","content":"C","images":2,"image_srcs":"u|v","settings":"a"}"#,
            r#"{"title":"T","content":"C","images":1,"image_srcs":"v","settings":"a"}"#,
            r#"{"title":"T","content":"C","images":1,"image_srcs":"u","settings":"b"}"#,
        ] {
            assert_ne!(h, newspic_snapshot_hash(changed), "{changed}");
        }
        // 字段顺序不同不应改变哈希。
        let reordered = r#"{"settings":"a","image_srcs":"u","images":1,"content":"C","title":"T"}"#;
        assert_eq!(h, newspic_snapshot_hash(reordered));
    }

    #[test]
    fn preview_receipt_gate_checks_presence_title_ttl_and_snapshot() {
        let now = 10_000;
        let title = "贴图A";
        let snap = "abc";
        let fresh = sample_receipt(title, snap, now - 10);
        assert!(preview_receipt_error(Some(&fresh), title, Some(snap), now, 100).is_none());
        // 没预览回执 / 标题不同 / 过期 / 快照变化都必须拒绝。
        assert!(preview_receipt_error(None, title, Some(snap), now, 100).is_some());
        let other = sample_receipt("贴图B", snap, now - 10);
        assert!(preview_receipt_error(Some(&other), title, Some(snap), now, 100).is_some());
        let stale = sample_receipt(title, snap, now - 101);
        assert!(preview_receipt_error(Some(&stale), title, Some(snap), now, 100).is_some());
        assert!(preview_receipt_error(Some(&fresh), title, Some("changed"), now, 100).is_some());
        // 预检阶段（还没算快照）只检查存在/标题/TTL。
        assert!(preview_receipt_error(Some(&fresh), title, None, now, 100).is_none());
    }

    #[test]
    fn duplicate_guard_blocks_same_draft_within_window_only() {
        let now = 50_000;
        let published = sample_receipt("贴图A", "abc", now - 100);
        assert!(duplicate_publish_error(Some(&published), "贴图A", "abc", now, 1000).is_some());
        assert!(duplicate_publish_error(Some(&published), "贴图A", "abc", now, 50).is_none());
        assert!(duplicate_publish_error(Some(&published), "贴图B", "abc", now, 1000).is_none());
        assert!(duplicate_publish_error(Some(&published), "贴图A", "xyz", now, 1000).is_none());
        assert!(duplicate_publish_error(None, "贴图A", "abc", now, 1000).is_none());
    }

    #[test]
    fn receipt_round_trips_through_disk() {
        let dir = std::env::temp_dir().join(format!(
            "moonpub-receipt-test-{}-{}",
            std::process::id(),
            now_unix_secs()
        ));
        let path = dir.join("nested/preview.json");
        let receipt = sample_receipt("贴图A", "deadbeef", 1234);
        write_receipt(&path, &receipt).expect("写回执");
        assert_eq!(read_receipt(&path), Some(receipt));
        assert!(read_receipt(&dir.join("missing.json")).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn step_test_uses_temporary_profile_mode_when_requested() {
        assert!(matches!(
            BrowserFlags::new(true, None).mode(),
            Ok(BrowserProfileMode::Temporary { .. })
        ));
        assert_eq!(
            BrowserFlags::new(false, Some("寻月阁")).mode(),
            Ok(BrowserProfileMode::Account {
                name: "寻月阁".to_owned()
            })
        );
        assert!(BrowserFlags::new(true, Some("寻月阁")).mode().is_err());
    }

    #[test]
    fn newspic_receipts_are_isolated_per_account_and_default_keeps_legacy_path() {
        let articles = Path::new("/tmp/articles");
        let default_mode = BrowserProfileMode::Persistent;
        assert_eq!(
            newspic_receipt_path(articles, NEWSPIC_PREVIEW_RECEIPT, &default_mode),
            Path::new("/tmp/articles/.moonpub/newspic-preview.json")
        );
        assert_eq!(
            newspic_receipt_path(articles, NEWSPIC_PUBLISH_RECEIPT, &default_mode),
            Path::new("/tmp/articles/.moonpub/newspic-published.json")
        );
        let account = BrowserProfileMode::Account {
            name: "寻月阁".to_owned(),
        };
        assert_eq!(
            newspic_receipt_path(articles, NEWSPIC_PREVIEW_RECEIPT, &account),
            Path::new("/tmp/articles/.moonpub/accounts/寻月阁/newspic-preview.json")
        );
        assert_eq!(
            newspic_receipt_path(articles, NEWSPIC_PUBLISH_RECEIPT, &account),
            Path::new("/tmp/articles/.moonpub/accounts/寻月阁/newspic-published.json")
        );
    }

    // ── configure 执行序列 ──────────────────────────────────────────────────

    #[test]
    fn an_empty_step_list_means_run_everything() {
        // 裸跑 `moonpub configure` 是默认路径：不点名 = 全跑，含合集、名片与预览。
        assert_eq!(
            configure_plan(&[], Some("模板A"), Some("AI"), "寻月隐君"),
            vec![
                ConfigureAction::Yuanzhuang,
                ConfigureAction::Zanshang,
                ConfigureAction::Heji("AI"),
                ConfigureAction::Liuyan,
                ConfigureAction::Chuangzuo,
                ConfigureAction::Moban("模板A"),
                ConfigureAction::Mingpian("寻月隐君"),
                ConfigureAction::Baocun,
                ConfigureAction::Fucha,
                ConfigureAction::Yulan,
            ]
        );
        assert!(step_enabled(&[], "anything"));
    }

    #[test]
    fn naming_one_step_keeps_saves_and_verify_unconditional() {
        // 保存和复查不是「步骤」，它们无条件执行：否则 `configure zanshang`
        // 会把改动留在 DOM 里不落库，用户看到的却是命令成功。
        assert_eq!(
            configure_plan(&steps(&["zanshang"]), Some("模板A"), Some("AI"), "寻月隐君"),
            vec![
                ConfigureAction::Zanshang,
                ConfigureAction::Baocun,
                ConfigureAction::Fucha,
            ]
        );
    }

    #[test]
    fn template_step_without_a_template_name_says_so_instead_of_vanishing() {
        // `[template].name` 没配时以前会静默跳过，日志里看不出「模板没插」。
        assert_eq!(
            configure_plan(&steps(&["moban"]), None, None, "寻月隐君"),
            vec![
                ConfigureAction::MobanSkippedNoTemplate,
                ConfigureAction::Baocun,
                ConfigureAction::Fucha,
            ]
        );
    }

    #[test]
    fn preview_runs_last_when_it_is_asked_for() {
        assert_eq!(
            configure_plan(&steps(&["yulan"]), None, None, "寻月隐君"),
            vec![
                ConfigureAction::Baocun,
                ConfigureAction::Fucha,
                ConfigureAction::Yulan,
            ]
        );
    }

    #[test]
    fn collection_step_runs_when_configured_and_skips_when_unset() {
        // 有合集名时在计划里出现 Heji(名)，没有时降级为设计性跳过（不记入报告）。
        let with_name = configure_plan(&[], None, Some("AI"), "寻月隐君");
        assert_eq!(
            with_name
                .iter()
                .filter(|action| **action == ConfigureAction::Heji("AI"))
                .count(),
            1
        );
        assert!(!with_name.contains(&ConfigureAction::HejiSkippedNoCollection));
        let without_name = configure_plan(&[], None, None, "寻月隐君");
        assert!(without_name.contains(&ConfigureAction::HejiSkippedNoCollection));
        assert!(
            !without_name
                .iter()
                .any(|action| matches!(action, ConfigureAction::Heji(_)))
        );
    }

    #[test]
    fn a_misspelled_step_name_runs_nothing_extra() {
        // CLI 已经拦掉拼错的步骤名；这一层再锁一次，防止将来有人放宽校验后
        // 「拼错 = 什么都不做，但命令照样报成功」重新出现。
        assert!(!is_valid_configure_step("zanshangg"));
        assert_eq!(
            configure_plan(&steps(&["zanshangg"]), None, None, "寻月隐君"),
            vec![ConfigureAction::Baocun, ConfigureAction::Fucha]
        );
    }

    #[test]
    fn every_name_the_cli_accepts_actually_reaches_a_step() {
        // `is_valid_configure_step` 与 `configure_plan` 共用同一组 STEP_* 常量。
        // 只改一处时这条会红：校验器放行的名字，计划里必须真有一个动作。
        const ALWAYS_ON: [ConfigureAction<'static>; 3] = [
            ConfigureAction::HejiSkippedNoCollection,
            ConfigureAction::Baocun,
            ConfigureAction::Fucha,
        ];
        for name in [
            "yuanzhuang",
            "zanshang",
            "heji",
            "liuyan",
            "chuangzuo",
            "moban",
            "mingpian",
            "yulan",
        ] {
            assert!(is_valid_configure_step(name), "{name} should be valid");
            let plan = configure_plan(&steps(&[name]), Some("模板A"), Some("AI"), "寻月隐君");
            assert!(
                plan.iter().any(|action| !ALWAYS_ON.contains(action)),
                "{name} produced no step: {plan:?}"
            );
        }
    }

    #[test]
    fn resolve_article_collection_prefers_flag_then_config() {
        assert_eq!(
            resolve_article_collection(Some("CLI"), Some("配置")),
            Some("CLI".to_owned())
        );
        assert_eq!(
            resolve_article_collection(None, Some(" 配置 ")),
            Some("配置".to_owned())
        );
        // 空串 / 空白 / 都没有 = 未配置（合集步跳过），不是空名字合集。
        assert_eq!(resolve_article_collection(Some("  "), None), None);
        assert_eq!(resolve_article_collection(None, Some("")), None);
        assert_eq!(resolve_article_collection(None, None), None);
    }

    #[test]
    fn resolve_profile_name_trims_and_falls_back_to_default() {
        assert_eq!(resolve_profile_name(Some(" 寻月隐君 ")), "寻月隐君");
        // 空串 / 空白 / 未配置都回落到内置默认，不能把空名传给搜索框。
        assert_eq!(resolve_profile_name(None), "寻月隐君");
        assert_eq!(resolve_profile_name(Some("")), "寻月隐君");
        assert_eq!(resolve_profile_name(Some("  ")), "寻月隐君");
    }

    // ── 首页 URL 里的 token ────────────────────────────────────────────────

    #[test]
    fn token_is_taken_from_the_middle_of_a_home_url() {
        assert_eq!(
            token_from_home_url(
                "https://mp.weixin.qq.com/cgi-bin/home?t=home/index&token=123456&lang=zh_CN"
            ),
            "123456"
        );
    }

    #[test]
    fn token_at_the_end_of_the_url_still_works() {
        assert_eq!(
            token_from_home_url("https://mp.weixin.qq.com/cgi-bin/home?token=123456"),
            "123456"
        );
    }

    #[test]
    fn a_url_without_a_token_yields_an_empty_string_instead_of_panicking() {
        assert_eq!(token_from_home_url("https://mp.weixin.qq.com/"), "");
        assert_eq!(token_from_home_url(""), "");
    }

    #[test]
    fn an_empty_token_value_stays_empty() {
        assert_eq!(
            token_from_home_url("https://mp.weixin.qq.com/cgi-bin/home?token=&lang=zh_CN"),
            ""
        );
    }

    #[test]
    fn xpath_literal_uses_single_quotes_for_plain_names() {
        assert_eq!(xpath_literal("寻月隐君"), "'寻月隐君'");
    }

    #[test]
    fn xpath_literal_switches_to_double_quotes_when_name_has_apostrophe() {
        assert_eq!(xpath_literal("O'Neil"), "\"O'Neil\"");
    }

    #[test]
    fn xpath_literal_concatenates_names_with_both_quote_types() {
        // XPath has no escape character: `a'b"c` must become
        // concat-style `'a', "'", 'b"c'`.
        assert_eq!(xpath_literal("a'b\"c"), "'a', \"'\", 'b\"c'");
    }

    #[test]
    fn xpath_literal_handles_lone_quote_characters() {
        assert_eq!(xpath_literal("'"), "\"'\"");
        assert_eq!(xpath_literal("\""), "'\"'");
    }

    #[test]
    fn xpath_literal_keeps_empty_name_quotable() {
        assert_eq!(xpath_literal(""), "''");
    }

    #[test]
    fn log_url_preview_truncates_long_ascii_urls() {
        let url = format!("https://mp.weixin.qq.com/{}", "a".repeat(120));
        let preview = log_url_preview(&url);
        assert_eq!(preview.chars().count(), 80);
        assert!(url.starts_with(preview));
    }

    #[test]
    fn log_url_preview_never_splits_a_multibyte_character() {
        // 27 Chinese chars = 81 bytes; the old `&url[..80]` would panic
        // because byte 80 lands inside the last 3-byte character.
        let url = "一二三四五六七八九".repeat(3);
        let preview = log_url_preview(&url);
        assert!(url.starts_with(preview));
        assert!(preview.chars().count() <= 80);
        // Every returned slice is a valid &str, i.e. ends on a char boundary.
        assert!(preview.is_char_boundary(preview.len()));
    }

    #[test]
    fn closing_line_only_checkmarks_when_the_review_passed() {
        // push 与 push_browser 两条路径共用这一行。变异测试曾把
        // `report.is_verified()` 的 match guard 翻成 true / false 都没红，
        // 因为那段逻辑埋在要真 Chrome 的函数里。抽出来后这里一次锁住三条分支。
        let verified = ConfigureReport {
            fucha: Some(StepOutcome::Applied("fucha-ok")),
            ..Default::default()
        };
        assert_eq!(
            configure_closing_line(Ok(verified)),
            "\n  ✓ done",
            "复核通过且没有其余遗留才打对勾"
        );

        let unverified = ConfigureReport {
            fucha: Some(StepOutcome::Unverified("fucha-some-missing")),
            ..Default::default()
        };
        let line = configure_closing_line(Ok(unverified));
        assert!(!line.contains("✓"), "复核没过绝不能打对勾: {line}");
        assert!(line.contains("⚠"), "复核没过要说清: {line}");
        assert!(line.contains("moonpub configure"), "{line}");

        let failed = configure_closing_line(Err("chrome crashed".to_owned()));
        assert!(failed.contains("⚠ automation: chrome crashed"), "{failed}");
        assert!(!failed.contains("✓"), "{failed}");
    }

    #[test]
    fn verified_configure_report_says_plain_done() {
        for fucha in [
            None,
            Some(StepOutcome::Applied("fucha-all-persisted")),
            Some(StepOutcome::AlreadyDone("fucha-all-persisted")),
        ] {
            let report = ConfigureReport {
                fucha,
                ..Default::default()
            };
            assert!(report.is_verified(), "{fucha:?}");
            assert_eq!(report.summary(), "done");
        }
    }

    /// 2026-11-25 实测：`push` 的复核四项全部报「⚠ 未保存到后台」，紧跟着照样打
    /// `✓ done`——同一个终端里自相矛盾，用户只会记住最后那个对勾。复核没过时
    /// 收尾那一行必须说清「有两种可能」并给出唯一确定的下一步。
    #[test]
    fn unverified_configure_report_never_reads_as_plain_success() {
        let report = ConfigureReport {
            fucha: Some(StepOutcome::Unverified("fucha-some-missing")),
            ..Default::default()
        };
        assert!(!report.is_verified());

        let summary = report.summary();
        assert!(summary.starts_with("done, but"), "{summary}");
        // 四项要一件件数出来，用户才知道该去后台看什么。
        for setting in ["原创", "赞赏", "留言", "创作来源"] {
            assert!(summary.contains(setting), "缺 `{setting}`：{summary}");
        }
        // 两种可能都要说：可能是真没保存，也可能只是复核页没读到。
        assert!(summary.contains("可能没保存成功"), "{summary}");
        assert!(summary.contains("复核页没读到"), "{summary}");
        // 并且必须给一条能直接跑的命令，而不是「请人工核对」。
        assert!(summary.contains("moonpub configure"), "{summary}");
    }

    /// 页面没画完 ≠ 没保存。2026-11-26 实测：`push` 报四项 ⚠，同一篇草稿紧接着
    /// `configure` 四项全绿——后台早存上了，是复核读得太早。文案必须把这件事说破，
    /// 否则用户会跑去后台手工补一遍设置。
    #[test]
    fn unrendered_settings_panel_is_not_reported_as_unpersisted() {
        let report = ConfigureReport {
            fucha: Some(StepOutcome::Unverified("fucha-settings-not-rendered")),
            ..Default::default()
        };
        let summary = report.summary();
        assert!(summary.starts_with("done, but"), "{summary}");
        assert!(summary.contains("fucha-settings-not-rendered"), "{summary}");
        assert!(summary.contains("不代表没保存"), "{summary}");
        // 不许复用「可能没保存成功」那句——它会把读者推去做无用的返工。
        assert!(!summary.contains("可能没保存成功"), "{summary}");
        assert!(summary.contains("moonpub configure"), "{summary}");
    }

    /// 「重载跑错篇」是另一类未验证：四项不是「没存上」，而是根本没读到。
    /// 收尾文案不能让人去后台白补一遍设置。
    #[test]
    fn wrong_draft_diagnosis_points_at_configure_not_at_redoing_the_settings() {
        let report = ConfigureReport {
            fucha: Some(StepOutcome::Unverified("fucha-reloaded-different-draft")),
            ..Default::default()
        };
        assert!(!report.is_verified());
        let summary = report.summary();
        assert!(summary.starts_with("done, but"), "{summary}");
        assert!(summary.contains("不是刚编辑的那篇"), "{summary}");
        assert!(summary.contains("moonpub configure"), "{summary}");
        // 不能沿用通用那句「可能没保存成功」，否则用户会跑去后台重设四项。
        assert!(!summary.contains("可能没保存成功"), "{summary}");
    }

    #[test]
    fn skipped_fucha_counts_as_verified_because_nothing_was_claimed() {
        // 没跑复核（`fucha: None`）等于没有「未验证」的断言，不该报警。
        // 但 Skipped / 其它结局也不该被当成 Unverified——那是另一类语义。
        let report = ConfigureReport {
            fucha: Some(StepOutcome::Skipped("fucha-skipped")),
            steps: vec![("fucha", StepOutcome::Skipped("fucha-skipped"))],
        };
        assert!(report.is_verified());
        // `fucha` 被排除在「未落地步骤」之外，所以这条既有判断不会被新门槛顺手改掉。
        assert!(report.is_clean());
    }

    #[test]
    fn log_url_preview_keeps_short_and_multibyte_urls_intact() {
        let short = "https://mp.weixin.qq.com/cgi-bin/appmsg?t=media/appmsg_edit";
        assert_eq!(log_url_preview(short), short);
        let chinese = "https://example.com/搜索?q=微信公众号标题";
        assert_eq!(log_url_preview(chinese), chinese);
    }

    // ── 未落地步骤的可见性（2026-12-14）──────────────────────────────────────

    /// `run_configure_plan` 以前只把复核一步的结局收进报告，`yulan` 因没有接收人
    /// 返回 `Skipped` 时，收尾照样打 `✓ done`——手机一部都没收到。
    /// 复核语义不动（`is_verified` 仍为真），要修的是「跳过在最后一行还看不见」。
    #[test]
    fn a_skipped_preview_send_is_not_reported_as_a_clean_run() {
        let report = ConfigureReport {
            fucha: Some(StepOutcome::Applied("fucha-all-persisted")),
            steps: vec![
                (
                    "yuanzhuang",
                    StepOutcome::AlreadyDone("yuanzhuang-already-declared"),
                ),
                ("baocun", StepOutcome::Applied("baocun-saved")),
                ("fucha", StepOutcome::Applied("fucha-all-persisted")),
                ("yulan", StepOutcome::Skipped("yulan-no-recipient")),
            ],
        };
        assert!(report.is_verified(), "四项确认落库了，这条语义不该被改动");
        assert!(!report.is_clean(), "预览没发出去，整轮不能算成干净");

        let line = configure_closing_line(Ok(report));
        assert!(!line.contains("✓"), "任何一步没落地都绝不能打对勾: {line}");
        assert!(line.contains("yulan"), "{line}");
        assert!(
            line.contains("yulan-no-recipient"),
            "原因码要原样可见: {line}"
        );
        // 必须给一条能直接跑、且真的能补救的命令，而不是「请人工核对」。
        assert!(line.contains("moonpub test-yulan --to"), "{line}");
        assert!(
            !line.contains("moonpub configure yulan"),
            "重跑这一步照样会跳过，是假动作: {line}"
        );
    }

    /// `AlreadyDone` 是「目标状态本来就成立」，不是没做成。把它算成未落地，会让每个
    /// 后台已经设好的用户每次都被警告一遍。
    #[test]
    fn already_done_steps_are_not_unlanded() {
        let report = ConfigureReport {
            fucha: Some(StepOutcome::AlreadyDone("fucha-all-persisted")),
            steps: vec![
                (
                    "yuanzhuang",
                    StepOutcome::AlreadyDone("yuanzhuang-already-declared"),
                ),
                ("zanshang", StepOutcome::AlreadyDone("zanshang-already-on")),
                ("liuyan", StepOutcome::AlreadyDone("liuyan-already-on")),
                ("yulan", StepOutcome::Applied("yulan-sent")),
            ],
        };
        assert!(report.is_clean(), "{:?}", report.unconfirmed_steps());
        assert_eq!(configure_closing_line(Ok(report)), "\n  ✓ done");
    }

    /// 复核自己的结局由 `is_verified()` 和开头那句承载，不该在下面再列一遍。
    #[test]
    fn the_review_step_is_not_listed_twice() {
        let report = ConfigureReport {
            fucha: Some(StepOutcome::Unverified("fucha-some-missing")),
            steps: vec![("fucha", StepOutcome::Unverified("fucha-some-missing"))],
        };
        assert!(
            report.unconfirmed_steps().is_empty(),
            "{:?}",
            report.unconfirmed_steps()
        );
        let summary = report.summary();
        assert_eq!(
            summary.matches("fucha-some-missing").count(),
            1,
            "{summary}"
        );
        assert!(summary.contains("moonpub configure"), "{summary}");
    }

    /// `moonpub configure baocun` 会被 CLI 判成 unknown step（`is_valid_configure_step`
    /// 只认六个名）。给人一条跑不通的命令，比不给命令更糟。
    #[test]
    fn the_retry_command_never_names_an_unselectable_step() {
        for name in ["baocun", "fucha"] {
            let cmd = unconfirmed_next_command(name, "whatever");
            assert!(cmd.contains("moonpub configure"), "{cmd}");
            assert!(!cmd.contains(name), "{name} 不是可选步骤名: {cmd}");
        }
        // 可选步骤则要点名到具体那一步，别让人重跑整条流水线。
        assert!(
            unconfirmed_next_command("liuyan", "liuyan-still-off").contains("configure liuyan")
        );
    }

    /// Skipped 与 Unverified 是两种不同的事：前者什么都没改（重跑就行），后者改了但不
    /// 确定生效（也可能只是没读到）。文案不许把两者混成一句，否则用户不知道该不该返工。
    #[test]
    fn a_skip_and_an_unverified_step_get_different_words() {
        let skipped = ConfigureReport {
            steps: vec![(
                "yuanzhuang",
                StepOutcome::Skipped("yuanzhuang-entry-not-found"),
            )],
            ..Default::default()
        };
        let s = skipped.summary();
        assert!(s.contains("什么都没改"), "{s}");
        assert!(
            !s.contains("可能只是没读到"),
            "没发起写操作，谈不上读不到: {s}"
        );
        assert!(s.contains("configure yuanzhuang"), "{s}");

        let unverified = ConfigureReport {
            steps: vec![("liuyan", StepOutcome::Unverified("liuyan-still-off"))],
            ..Default::default()
        };
        let u = unverified.summary();
        assert!(u.contains("没能确认是否生效"), "{u}");
        assert!(u.contains("configure liuyan"), "{u}");
        assert!(u.contains("liuyan-still-off"), "原因码要原样带上: {u}");
    }

    /// 多个步骤同时没落地时要一条条列出来，各自给各自的下一步——只报第一条会把
    /// 「赞赏要先生效原创」这条最关键的补救藏掉。
    #[test]
    fn every_unlanded_step_gets_its_own_line_and_its_own_fix() {
        let report = ConfigureReport {
            steps: vec![
                ("zanshang", StepOutcome::Skipped("zanshang-needs-original")),
                ("baocun", StepOutcome::Unverified("baocun-no-confirmation")),
                ("yulan", StepOutcome::Skipped("yulan-no-recipient")),
            ],
            ..Default::default()
        };
        let line = configure_closing_line(Ok(report));
        assert!(!line.contains("✓"), "{line}");
        for name in ["zanshang", "baocun", "yulan"] {
            assert!(line.contains(name), "少了 {name}: {line}");
        }
        assert!(
            line.contains("moonpub configure yuanzhuang zanshang"),
            "{line}"
        );
        // baocun 不是可选步骤名，只能退回整条流水线。
        assert!(line.contains("moonpub configure   #"), "{line}");
        assert_eq!(line.matches("next:").count(), 3, "{line}");
    }

    /// `record` 是 `steps` 唯一的写入点，也是编排里 `fucha` 字段的唯一来源。
    /// 两者必须一致：`is_verified()` 读 `fucha`，`is_clean()` 读 `steps`，一旦分叉，
    /// 「复核没过但收尾说没有遗留」就是新一句假 ✓。
    #[test]
    fn recording_the_review_keeps_the_dedicated_field_and_the_log_in_sync() {
        let mut report = ConfigureReport::default();
        report.record("fucha", StepOutcome::Unverified("fucha-some-missing"));
        assert_eq!(
            report.fucha,
            Some(StepOutcome::Unverified("fucha-some-missing"))
        );
        assert_eq!(report.steps.len(), 1);
        assert!(!report.is_verified());
        assert!(!report.is_clean());

        let mut other = ConfigureReport::default();
        other.record("liuyan", StepOutcome::Skipped("liuyan-switch-not-found"));
        assert_eq!(other.fucha, None, "非复核步骤不该冒充复核结论");
        assert!(other.is_verified());
        assert!(!other.is_clean());
    }

    /// 「七步结局都收进报告」以前只能靠真 Chrome 才看得到。把命名抽成纯函数后，至少
    /// 「默认流水线该收哪几步、按什么顺序」不需要浏览器就能钉住：漏收任何一步、把设计性
    /// 跳过也算成一步，这条都会红。
    #[test]
    fn the_default_plan_names_every_step_that_reports_back() {
        let named: Vec<&str> = configure_plan(&[], Some("模板A"), Some("AI"), "寻月隐君")
            .iter()
            .filter_map(recorded_step)
            .collect();
        assert_eq!(
            named,
            vec![
                "yuanzhuang",
                "zanshang",
                "heji",
                "liuyan",
                "chuangzuo",
                "moban",
                "mingpian",
                "baocun",
                "fucha",
                "yulan",
            ],
            "收尾名单与实际执行序列分叉: {named:?}"
        );

        // 没配模板时那一步压根没跑，不该出现在名单里——否则每个没配 `[template].name`
        // 的人都会被告知一个自己没请求过的步骤「未落地」。
        let no_tpl: Vec<&str> = configure_plan(&[], None, Some("AI"), "寻月隐君")
            .iter()
            .filter_map(recorded_step)
            .collect();
        assert!(!no_tpl.contains(&"moban"), "{no_tpl:?}");
        assert_eq!(no_tpl.len(), 9, "{no_tpl:?}");

        assert_eq!(
            recorded_step(&ConfigureAction::HejiSkippedNoCollection),
            None,
            "没配合集名，合集步没跑，没有结局可记"
        );
        assert_eq!(
            recorded_step(&ConfigureAction::MobanSkippedNoTemplate),
            None,
            "模板名没配，不能冒充跑过"
        );
    }

    /// 模板名在后台列表里找不到时，重跑 `configure moban` 本身不会变——要改的是配置。
    /// 这条专用补救以前只有 yulan / zanshang 各配了一条断言，变异测试把 `moban-not-found`
    /// 整个 match arm 删掉后没有一条测试变红（2026-12-14）。
    #[test]
    fn a_missing_template_points_at_the_config_not_at_a_rerun() {
        let cmd = unconfirmed_next_command("moban", "moban-not-found");
        assert!(cmd.contains("[template].name"), "{cmd}");

        let line = configure_closing_line(Ok(ConfigureReport {
            steps: vec![("moban", StepOutcome::Skipped("moban-not-found"))],
            ..Default::default()
        }));
        assert!(!line.contains("✓"), "{line}");
        assert!(line.contains("moban-not-found"), "{line}");
        assert!(line.contains("[template].name"), "{line}");
    }
}
