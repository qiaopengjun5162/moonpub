//! CDP (Chrome DevTools Protocol) helpers for browser automation.
//!
//! This module isolates all chromiumoxide usage and JS evaluation tricks.
//! Keeping it separate from `publish.rs` makes the automation steps easier to
//! read and test independently.

use std::path::{Path, PathBuf};
use std::time::Duration;
use std::{future::Future, pin::Pin};

use chromiumoxide::Page;
use chromiumoxide::browser::{Browser, BrowserConfig};
use chromiumoxide::cdp::browser_protocol::network::{Cookie, CookieParam};
use futures::StreamExt;

/// Run an async closure on a fresh Tokio runtime.
///
/// WeChat automation is not hot-path code, so creating a runtime per call keeps
/// the public API synchronous and avoids forcing async all the way up to main().
///
/// 返回类型是泛型的：大多数调用方只交回一句人类可读的字符串，但
/// `configure` 要把「复核有没有过」这个结构化结论带出来（`ConfigureReport`），
/// 硬写成 `String` 就会逼着调用方把它压成字符串再解析回来。
pub fn run<T, F>(f: F) -> Result<T, String>
where
    F: std::future::Future<Output = Result<T, String>>,
{
    tokio::runtime::Runtime::new()
        .map_err(|e| e.to_string())?
        .block_on(f)
}

/// Keep `resource` alive until the async closure completes.
///
/// Browser automation futures often depend on side effects driven by a live
/// `Browser` handle. Dropping the handle before awaiting the rest of the flow
/// can cancel the CDP session in the middle of an otherwise valid login step.
pub async fn with_retained_resource<T, R>(
    resource: T,
    f: impl for<'a> FnOnce(&'a T) -> Pin<Box<dyn Future<Output = R> + 'a>>,
) -> R {
    f(&resource).await
}

pub fn readline() {
    let mut buf = String::new();
    std::io::stdin().read_line(&mut buf).ok();
}

pub fn wait_enter() {
    print!("  → 按 Enter 继续...");
    std::io::Write::flush(&mut std::io::stdout()).ok();
    let mut buf = String::new();
    std::io::stdin().read_line(&mut buf).ok();
}

pub fn ask_ok(prompt: &str) -> bool {
    print!("  → {prompt} (y/n): ");
    std::io::Write::flush(&mut std::io::stdout()).ok();
    let mut buf = String::new();
    std::io::stdin().read_line(&mut buf).ok();
    matches!(buf.trim().to_lowercase().as_str(), "y" | "yes" | "")
}

pub async fn sleep_ms(ms: u64) {
    tokio::time::sleep(Duration::from_millis(ms)).await;
}

/// Poll the page (including shadow roots and iframes) for `needle` to appear.
/// Used to wait for lazy-rendered dialogs after a button click.
pub async fn shot(page: &Page, path: &std::path::Path) {
    let params = chromiumoxide::page::ScreenshotParams::builder()
        .full_page(true)
        .build();
    // 截图只是存证：页面 target 无响应时不能把主流程一起无限挂住（真机 2026-12-17 踩过）。
    let _ = tokio::time::timeout(Duration::from_secs(15), page.save_screenshot(params, path)).await;
}

// ── click helpers ─────────────────────────────────────────────────────────────

/// Click an element by XPath (starts with '/') or CSS selector.
/// Searches iframe[name="main"] first (WeChat editor settings sandbox),
/// then falls back to the main document.
///
/// The click is a trusted CDP mouse event at the element's coordinates, NOT a
/// synthetic JS .click(). WeChat's editor ignores untrusted events for its Vue
/// model updates: synthetic clicks change the visual state but the change
/// never reaches the saved draft (settings silently revert on reload).
/// Returns true if the element was found and clicked.
pub async fn xclick(page: &Page, selector: &str) -> bool {
    let (query_doc, query_frame) = if selector.starts_with('/') {
        let q = format!(
            "doc.evaluate({sel}, doc, null, XPathResult.FIRST_ORDERED_NODE_TYPE, null).singleNodeValue",
            sel = js_str(selector)
        );
        let qd = format!(
            "document.evaluate({sel}, document, null, XPathResult.FIRST_ORDERED_NODE_TYPE, null).singleNodeValue",
            sel = js_str(selector)
        );
        (qd, q)
    } else {
        (
            format!("document.querySelector({sel})", sel = js_str(selector)),
            format!("doc.querySelector({sel})", sel = js_str(selector)),
        )
    };

    // Search order:
    // 1. iframe[name="main"] — settings panel and its dialogs
    // 2. Main document — save/preview buttons and any top-level overlays
    // Non-main iframes (article editor) intentionally excluded to avoid false matches.
    let js = format!(
        r#"(() => {{
            try {{
                var rect = function(n) {{
                    n.scrollIntoView({{block:'center'}});
                    var r = n.getBoundingClientRect();
                    if (r.width === 0 && r.height === 0) {{
                        // Hidden inputs (e.g. weui switches) have no box; click their visible parent/label instead.
                        var p = n.closest('label') || n.parentElement;
                        if (!p) return null;
                        p.scrollIntoView({{block:'center'}});
                        r = p.getBoundingClientRect();
                    }}
                    return JSON.stringify({{found:true, x: r.x + r.width/2, y: r.y + r.height/2}});
                }};
                var mainFr = document.querySelector('iframe[name="main"]');
                if (mainFr) {{
                    try {{
                        var doc = mainFr.contentDocument;
                        if (doc) {{ var m = {qf}; if (m) return rect(m); }}
                    }} catch(e) {{}}
                }}
                var n = {qd};
                if (n) return rect(n);
                return JSON.stringify({{found:false}});
            }} catch(e) {{ return JSON.stringify({{found:false}}); }}
        }})()"#,
        qf = query_frame,
        qd = query_doc,
    );

    let rect_json = page
        .evaluate(js.as_str())
        .await
        .ok()
        .and_then(|v| v.value().and_then(|v| v.as_str().map(|s| s.to_owned())))
        .unwrap_or_default();
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&rect_json)
        && v["found"].as_bool() == Some(true)
    {
        let x = v["x"].as_f64().unwrap_or(0.0);
        let y = v["y"].as_f64().unwrap_or(0.0);
        page.click(chromiumoxide::layout::Point { x, y }).await.ok();
        return true;
    }
    false
}

/// Try each selector in sequence, retrying up to `attempts` times with `delay_ms` between rounds.
pub async fn retry_click(page: &Page, selectors: &[&str], attempts: u32, delay_ms: u64) -> bool {
    for _ in 0..attempts {
        for &sel in selectors {
            if xclick(page, sel).await {
                return true;
            }
        }
        sleep_ms(delay_ms).await;
    }
    false
}

/// CDP coordinate click a button whose textContent equals `text` exactly.
/// Searches main document + all iframes + shadow DOMs.
pub async fn cdp_click_text(page: &Page, text: &str) -> bool {
    let rect_json = page
        .evaluate(format!(
            r#"(() => {{
                var t = {0};
                var search = function(root) {{
                    var btns = root.querySelectorAll('button');
                    for (var i = 0; i < btns.length; i++) {{
                        var b = btns[i];
                        if (b.offsetParent !== null && b.textContent && b.textContent.trim() === t) {{
                            b.scrollIntoView({{block:'center'}});
                            var r = b.getBoundingClientRect();
                            return JSON.stringify({{found:true, x: r.x + r.width/2, y: r.y + r.height/2}});
                        }}
                    }}
                    var all = root.querySelectorAll('*');
                    for (var j = 0; j < all.length; j++) {{
                        if (all[j].shadowRoot) {{
                            var sr = search(all[j].shadowRoot);
                            if (sr) return sr;
                        }}
                    }}
                    return null;
                }};
                var r = search(document);
                if (r) return r;
                var frames = document.querySelectorAll('iframe');
                for (var f = 0; f < frames.length; f++) {{
                    try {{
                        var d = frames[f].contentDocument;
                        if (d) {{ r = search(d); if (r) return r; }}
                    }} catch(e) {{}}
                }}
                return JSON.stringify({{found:false}});
            }})()"#,
            js_str(text)
        ))
        .await
        .ok()
        .and_then(|v| v.value().and_then(|v| v.as_str().map(|s| s.to_owned())))
        .unwrap_or_default();
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&rect_json)
        && v["found"].as_bool() == Some(true)
    {
        let x = v["x"].as_f64().unwrap_or(0.0);
        let y = v["y"].as_f64().unwrap_or(0.0);
        page.click(chromiumoxide::layout::Point { x, y }).await.ok();
        true
    } else {
        false
    }
}

pub async fn cdp_click_exact_last(page: &Page, text: &str) -> bool {
    let rect_json = page
        .evaluate(format!(
            r#"(function(){{
    var target = {};
    var last = null;
    var search = function(root) {{
        var els = root.querySelectorAll('span, label, div, a, button, li');
        for (var i=0;i<els.length;i++) {{
            var e = els[i];
            if (e.offsetParent !== null) {{
                var txt = e.textContent.trim().replace(/\s+/g,' ');
                if (txt === target) last = e;
            }}
        }}
        var all = root.querySelectorAll('*');
        for (var j=0;j<all.length;j++) if(all[j].shadowRoot) search(all[j].shadowRoot);
    }};
    search(document);
    var frames = document.querySelectorAll('iframe');
    for (var f=0;f<frames.length;f++) {{
        try{{ var d=frames[f].contentDocument; if(d) search(d); }}catch(e){{}}
    }}
    if (last) {{
        var r = last.getBoundingClientRect();
        return JSON.stringify({{found:true,x:r.left+r.width/2,y:r.top+r.height/2}});
    }}
    return JSON.stringify({{found:false}});
}})()"#,
            js_str(text)
        ))
        .await
        .ok()
        .and_then(|v| v.value().and_then(|v| v.as_str().map(|s| s.to_owned())))
        .unwrap_or_default();
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&rect_json)
        && v["found"].as_bool() == Some(true)
    {
        let x = v["x"].as_f64().unwrap_or(0.0);
        let y = v["y"].as_f64().unwrap_or(0.0);
        page.click(chromiumoxide::layout::Point { x, y }).await.ok();
        true
    } else {
        false
    }
}

// ── dialog helpers ────────────────────────────────────────────────────────────

/// Close the top-most dialog by pressing Escape, then clicking cancel/close if still open.
pub async fn close_dialog(page: &Page) -> bool {
    let _ = page
        .evaluate("document.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',code:'Escape',bubbles:true}))")
        .await;
    sleep_ms(300).await;
    let ok = cdp_click_exact_last(page, "取消").await
        || cdp_click_exact_last(page, "关闭").await
        || cdp_click_text(page, "取消").await
        || cdp_click_text(page, "关闭").await;
    sleep_ms(300).await;
    ok
}

// ── wait helpers ──────────────────────────────────────────────────────────────

/// 扫码登录默认最多等 120 秒。
const DEFAULT_LOGIN_WAIT_SECS: u64 = 120;

/// 扫码登录实际等待时长：默认 120 秒，`MOONPUB_LOGIN_TIMEOUT_SECS` 可覆盖。
///
/// 窗口先打开、人再到手机旁边，两分钟经常不够；一旦超时，已经载入登录页的浏览器会被
/// 直接关掉，下次要重新开一个窗口、重新等页面加载。留一个环境变量而不是把默认值调大：
/// 没人扫码的 CI / 脚本仍然只耗两分钟，人手操作时可以拉到十几分钟。
pub fn login_wait_secs() -> u64 {
    login_wait_secs_from(std::env::var("MOONPUB_LOGIN_TIMEOUT_SECS").ok().as_deref())
}

/// 解析等待时长。空串、非数字、0 一律回落默认值——`MOONPUB_LOGIN_TIMEOUT_SECS=0`
/// 若被当成「立刻超时」，表现就是窗口一闪而过，比不设还难查。
fn login_wait_secs_from(raw: Option<&str>) -> u64 {
    raw.map(str::trim)
        .and_then(|value| value.parse::<u64>().ok())
        .filter(|secs| *secs > 0)
        .unwrap_or(DEFAULT_LOGIN_WAIT_SECS)
}

/// 超时文案必须自带真实秒数：等待时长一旦可配，还写死 120 秒就是在骗人。
pub fn login_timeout_message(secs: u64) -> String {
    format!(
        "login timeout: QR code not scanned within {secs}s \
         (set MOONPUB_LOGIN_TIMEOUT_SECS to wait longer)"
    )
}

/// Wait until the page URL contains `needle`; returns the full URL, or empty string on timeout.
///
/// 三个调用点（`login`、`setup_editor_for_draft`、`step-test` 的登录步）都是「等人扫码」，
/// 所以这里统一走 [`login_wait_secs`]。
pub async fn wait_url(page: &Page, needle: &str) -> String {
    wait_url_with(page, needle, login_wait_secs()).await
}

/// `wait_url` 的可指定时长版本。
pub async fn wait_url_with(page: &Page, needle: &str, timeout_secs: u64) -> String {
    let deadline = std::time::Instant::now() + Duration::from_secs(timeout_secs);
    loop {
        if let Some(u) = page.url().await.unwrap_or(None)
            && u.contains(needle)
        {
            return u;
        }
        if std::time::Instant::now() >= deadline {
            return String::new();
        }
        sleep_ms(500).await;
    }
}

/// Wait up to `timeout_ms` for a CSS selector to match something in the DOM.
pub async fn wait_css(page: &Page, css: &str, timeout_ms: u64) -> bool {
    let deadline = std::time::Instant::now() + Duration::from_millis(timeout_ms);
    loop {
        if page.find_element(css).await.is_ok() {
            return true;
        }
        if std::time::Instant::now() >= deadline {
            return false;
        }
        sleep_ms(300).await;
    }
}

// ── JS string quoting ─────────────────────────────────────────────────────────

/// Wrap `s` in double quotes with minimal JS-safe escaping.
pub fn js_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

// ── browser / profile ─────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BrowserProfileMode {
    Persistent,
    /// 按账号名保存的登录态：profile 与 session.json 都在
    /// `~/.config/moonpub/accounts/<name>/` 下，多个账号互不覆盖。
    Account {
        name: String,
    },
    Temporary {
        dir: PathBuf,
    },
}

impl BrowserProfileMode {
    pub fn persistent() -> Self {
        Self::Persistent
    }

    /// `--temporary-profile` / `--account <name>` 的统一解析入口。
    /// 两者互斥；都不传时沿用默认持久登录态（兼容现有账号）。
    pub fn from_flags(temporary_profile: bool, account: Option<&str>) -> Result<Self, String> {
        match account {
            Some(name) => {
                if temporary_profile {
                    return Err(
                        "--account 与 --temporary-profile 不能同时使用：前者按账号保存登录态，后者是一次性临时浏览器"
                            .to_owned(),
                    );
                }
                Ok(Self::Account {
                    name: valid_account_name(name)?,
                })
            }
            None => Ok(Self::from_temporary_flag(temporary_profile)),
        }
    }

    pub fn temporary() -> Self {
        let unique = format!(
            "moonpub-chrome-profile-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        );
        Self::Temporary {
            dir: std::env::temp_dir().join(unique),
        }
    }

    pub fn from_temporary_flag(enabled: bool) -> Self {
        if enabled {
            Self::temporary()
        } else {
            Self::persistent()
        }
    }

    /// 新账号首次扫码用的临时账号目录：登录成功后由后台读到的公众号名称
    /// 落成最终账号名。
    pub fn pending_account() -> Self {
        let unique = format!(
            "pending-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        );
        Self::Account { name: unique }
    }

    pub fn account_name(&self) -> Option<&str> {
        match self {
            Self::Account { name } => Some(name),
            _ => None,
        }
    }
}

/// 账号名会用作 `~/.config/moonpub/accounts/<name>/` 的目录名，只允许
/// 字母、数字、中文、`-` 与 `_`，拒绝空串和路径分隔符（避免写出配置目录）。
fn valid_account_name(raw: &str) -> Result<String, String> {
    let name = raw.trim();
    if name.is_empty() {
        return Err("--account 不能为空，例如 `moonpub login --account 寻月阁`".to_owned());
    }
    if name.chars().count() > 64 {
        return Err(format!("账号名「{name}」太长（最多 64 个字符）"));
    }
    if !name
        .chars()
        .all(|c| c.is_alphanumeric() || c == '-' || c == '_')
    {
        return Err(format!(
            "账号名「{name}」只能包含字母、数字、中文、`-` 和 `_`（它会用作本地配置目录名）"
        ));
    }
    Ok(name.to_owned())
}

fn moonpub_config_dir() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_default();
    PathBuf::from(format!("{home}/.config/moonpub"))
}

pub(crate) fn account_config_dir(name: &str) -> PathBuf {
    moonpub_config_dir().join("accounts").join(name)
}

/// 把微信后台读到的公众号名称清洗成合法的 `--account` 目录名：
/// 字母数字中文原样保留，空白与符号折叠成 `-`，裁剪到 64 个字符。
pub fn account_name_from_nickname(nickname: &str) -> Result<String, String> {
    let mut out = String::new();
    let mut pending_dash = false;
    for ch in nickname.trim().chars() {
        if ch.is_alphanumeric() || ch == '_' {
            if pending_dash && !out.is_empty() && ch != '_' {
                out.push('-');
            }
            pending_dash = false;
            out.push(ch);
        } else if ch == '-' {
            pending_dash = !out.is_empty();
        } else if !out.is_empty() {
            pending_dash = true;
        }
    }
    let cleaned: String = out.chars().take(64).collect();
    if cleaned.is_empty() {
        return Err(format!(
            "没能把公众号名称「{nickname}」转成合法的账号目录名"
        ));
    }
    valid_account_name(&cleaned)
}

/// 新账号扫码完成后，把 staging 账号目录落成真实账号名目录。
/// 目标账号目录已存在时只更新其 `session.json`（保留既有 profile），
/// 并移除 staging 目录，避免覆盖已有登录态或留下垃圾目录。
fn promote_account_dir(
    base: &Path,
    staging_name: &str,
    final_name: &str,
) -> Result<PathBuf, String> {
    let from = base.join(staging_name);
    let to = base.join(final_name);
    if !from.exists() {
        return Err(format!("找不到新账号的临时目录: {}", from.display()));
    }
    if to.exists() {
        let session = from.join("session.json");
        let payload = std::fs::read(&session)
            .map_err(|e| format!("读取账号登录态失败 ({}): {e}", session.display()))?;
        std::fs::write(to.join("session.json"), payload)
            .map_err(|e| format!("写入账号登录态失败: {e}"))?;
        let _ = std::fs::remove_dir_all(&from);
        return Ok(to);
    }
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建账号目录失败: {e}"))?;
    }
    std::fs::rename(&from, &to).map_err(|e| format!("保存账号目录失败: {e}"))?;
    Ok(to)
}

/// 把 `pending-*` staging 目录落成以公众号名称命名的账号目录。
pub fn promote_pending_account(staging_name: &str, final_name: &str) -> Result<PathBuf, String> {
    let base = moonpub_config_dir().join("accounts");
    promote_account_dir(&base, staging_name, final_name)
}

const BACKEND_ACCOUNT_NAME_JS: &str = r#"(function(){
  try {
    var el = document.querySelector('.weui-desktop-account__nickname');
    var t = el ? (el.textContent || '').trim() : '';
    if (!t && window.wx && window.wx.commonData) {
      var c = window.wx.commonData;
      t = (c.nick_name || (c.data && c.data.nick_name) || '').trim();
    }
    if (!t && window.wx && window.wx.data) {
      t = (window.wx.data.nick_name || window.wx.data.nickname || '').trim();
    }
    return t || '';
  } catch (e) { return ''; }
})()"#;

fn account_name_from_eval(raw: &str) -> Option<String> {
    let name = raw.trim();
    if name.is_empty() {
        None
    } else {
        Some(name.to_owned())
    }
}

/// 从微信公众平台后台页面读取当前登录公众号的名称（账号名）。
pub async fn read_backend_account_name(page: &Page) -> Option<String> {
    let raw = page
        .evaluate(BACKEND_ACCOUNT_NAME_JS)
        .await
        .ok()
        .and_then(|v| v.value().and_then(|v| v.as_str().map(|s| s.to_owned())))
        .unwrap_or_default();
    account_name_from_eval(&raw)
}

/// 首页账号名可能是异步渲染的：在 `wait_ms` 预算内轮询直到读到。
pub async fn wait_backend_account_name(page: &Page, wait_ms: u64) -> Option<String> {
    let mut waited = 0;
    loop {
        if let Some(name) = read_backend_account_name(page).await {
            return Some(name);
        }
        if waited >= wait_ms {
            return None;
        }
        let step = 500.min(wait_ms - waited);
        sleep_ms(step).await;
        waited += step;
    }
}

pub fn profile_dir() -> PathBuf {
    let p = moonpub_config_dir().join("chrome-profile");
    std::fs::create_dir_all(&p).ok();
    p
}

fn session_file_path() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_default();
    PathBuf::from(format!("{home}/.config/moonpub")).join("session.json")
}

pub fn session_file() -> PathBuf {
    let path = session_file_path();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).ok();
    }
    path
}

pub fn profile_dir_for(mode: &BrowserProfileMode) -> PathBuf {
    match mode {
        BrowserProfileMode::Persistent => profile_dir(),
        BrowserProfileMode::Account { name } => {
            let p = account_config_dir(name).join("chrome-profile");
            std::fs::create_dir_all(&p).ok();
            p
        }
        BrowserProfileMode::Temporary { dir } => {
            std::fs::create_dir_all(dir).ok();
            dir.clone()
        }
    }
}

pub fn session_file_for(mode: &BrowserProfileMode) -> Option<PathBuf> {
    match mode {
        BrowserProfileMode::Persistent => Some(session_file()),
        BrowserProfileMode::Account { name } => Some(account_config_dir(name).join("session.json")),
        BrowserProfileMode::Temporary { .. } => None,
    }
}

/// 只读版会话文件路径：不创建 `~/.config/moonpub` 目录（诊断与白名单辅助探测不能写盘）。
pub fn readonly_session_file_for(mode: &BrowserProfileMode) -> Option<PathBuf> {
    match mode {
        BrowserProfileMode::Persistent => Some(session_file_path()),
        BrowserProfileMode::Account { name } => Some(account_config_dir(name).join("session.json")),
        BrowserProfileMode::Temporary { .. } => None,
    }
}

/// `--temporary-profile` / `--account <name>` 两个浏览器登录态开关。
///
/// 所有微信浏览器自动化命令都从这里解析登录态：`--account` 把 profile 和
/// session.json 放到 `~/.config/moonpub/accounts/<name>/`，不传则沿用默认
/// 持久登录态（兼容现有账号）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BrowserFlags<'a> {
    pub temporary_profile: bool,
    pub account: Option<&'a str>,
}

impl<'a> BrowserFlags<'a> {
    pub fn new(temporary_profile: bool, account: Option<&'a str>) -> Self {
        Self {
            temporary_profile,
            account,
        }
    }

    pub fn mode(self) -> Result<BrowserProfileMode, String> {
        BrowserProfileMode::from_flags(self.temporary_profile, self.account)
    }
}

struct TemporaryProfileGuard {
    dir: PathBuf,
}

impl Drop for TemporaryProfileGuard {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.dir).ok();
    }
}

pub struct BrowserSession {
    pub browser: Browser,
    pub page: Page,
    _temporary_profile: Option<TemporaryProfileGuard>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WechatHealthStatus {
    Ready,
    NeedsLogin,
    Unknown,
}

/// `wechat-health` 结论的来源：本地会话文件、浏览器探测，或无本地文件。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionSource {
    File,
    Browser,
    None,
}

impl SessionSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::File => "file",
            Self::Browser => "browser",
            Self::None => "none",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WechatHealthReport {
    pub status: WechatHealthStatus,
    pub profile_mode: &'static str,
    pub session_file: Option<PathBuf>,
    pub session_file_exists: bool,
    pub current_url: String,
    pub next_command: &'static str,
    pub next_step: &'static str,
    pub session_source: SessionSource,
}

/// 本地 `session.json` 的元数据判定结果（只看过期时间，不验证远端）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalSessionState {
    Missing,
    Usable,
    Expired,
    Unknown,
}

enum CookieFreshness {
    Fresh,
    Expired,
    Undetermined,
}

fn saved_cookie_freshness(cookie: &serde_json::Value, now: u64) -> CookieFreshness {
    if cookie.get("session").and_then(|value| value.as_bool()) == Some(true) {
        return CookieFreshness::Fresh;
    }
    let Some(expires) = cookie.get("expires").and_then(|value| value.as_f64()) else {
        return CookieFreshness::Undetermined;
    };
    if expires <= 0.0 || expires > now as f64 {
        CookieFreshness::Fresh
    } else {
        CookieFreshness::Expired
    }
}

/// 读本地 `session.json` 的微信 cookie 过期元数据；不联网、不启动浏览器。
pub fn inspect_saved_session(path: &Path, now: u64) -> LocalSessionState {
    if !path.exists() {
        return LocalSessionState::Missing;
    }
    let Ok(raw) = std::fs::read_to_string(path) else {
        return LocalSessionState::Unknown;
    };
    let Ok(cookies) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return LocalSessionState::Unknown;
    };
    let Some(list) = cookies.as_array() else {
        return LocalSessionState::Unknown;
    };
    let mut saw_wechat = false;
    let mut saw_expired = false;
    let mut saw_undetermined = false;
    for cookie in list {
        if !cookie
            .get("domain")
            .and_then(|value| value.as_str())
            .is_some_and(crate::wechat::is_wechat_domain)
        {
            continue;
        }
        saw_wechat = true;
        match saved_cookie_freshness(cookie, now) {
            CookieFreshness::Fresh => return LocalSessionState::Usable,
            CookieFreshness::Expired => saw_expired = true,
            CookieFreshness::Undetermined => saw_undetermined = true,
        }
    }
    if !saw_wechat || saw_undetermined {
        LocalSessionState::Unknown
    } else if saw_expired {
        LocalSessionState::Expired
    } else {
        LocalSessionState::Unknown
    }
}

fn local_health_next(state: LocalSessionState) -> (WechatHealthStatus, &'static str, &'static str) {
    match state {
        LocalSessionState::Usable => (
            WechatHealthStatus::Ready,
            "moonpub configure --headed",
            "saved WeChat session cookies look unexpired; run `moonpub wechat-health --headed` to verify the browser session",
        ),
        LocalSessionState::Expired => (
            WechatHealthStatus::NeedsLogin,
            "moonpub login",
            "saved WeChat session cookies are expired; run `moonpub login` to refresh the session",
        ),
        LocalSessionState::Missing => (
            WechatHealthStatus::NeedsLogin,
            "moonpub login",
            "no saved WeChat session file; scan the WeChat QR code once with `moonpub login`, then rerun wechat-health or configure",
        ),
        LocalSessionState::Unknown => (
            WechatHealthStatus::Unknown,
            "moonpub login",
            "could not determine the WeChat session state from the local session file; run `moonpub login`, or `moonpub wechat-health --headed` to check the browser",
        ),
    }
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

/// 默认 `wechat-health` 的本地只读报告：只读会话文件与过期元数据，不开浏览器、不联网。
pub fn local_wechat_health_report(mode: &BrowserProfileMode, now: u64) -> WechatHealthReport {
    let profile_mode = match mode {
        BrowserProfileMode::Persistent => "persistent",
        BrowserProfileMode::Account { .. } => "account",
        BrowserProfileMode::Temporary { .. } => "temporary",
    };
    let session_file = readonly_session_file_for(mode);
    let session_file_exists = session_file.as_ref().is_some_and(|path| path.exists());
    let state = session_file
        .as_deref()
        .map(|path| inspect_saved_session(path, now))
        .unwrap_or(LocalSessionState::Missing);
    let session_source = if state == LocalSessionState::Missing {
        SessionSource::None
    } else {
        SessionSource::File
    };
    let (status, next_command, next_step) = local_health_next(state);
    WechatHealthReport {
        status,
        profile_mode,
        session_file,
        session_file_exists,
        current_url: "about:blank".to_owned(),
        next_command,
        next_step,
        session_source,
    }
}

pub fn local_wechat_health_now(mode: &BrowserProfileMode) -> WechatHealthReport {
    local_wechat_health_report(mode, unix_now())
}

/// `moonpub login` 把登录态落盘的结局。
///
/// 单独一个枚举是为了让调用方**没法**无条件宣布成功：这个函数以前返回 `()`，
/// 于是「读 cookie 失败」「写盘失败」都被 `.ok()` 吃掉，界面上照样打印
/// 「✅ 登录成功」——用户以为存好了，下次推送才发现 session.json 是空的/旧的，
/// 又回到扫码那一步，往复循环。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SessionSave {
    /// 成功写入 N 条微信 cookie。
    Saved(usize),
    /// 临时 profile 不落盘，本来如此。
    SkippedTemporaryProfile,
    /// 浏览器没给出任何微信 cookie：**不覆盖**已有文件。
    SkippedEmpty,
    /// 有 cookie 但写不进去（只读目录、磁盘满等）。
    Failed(String),
}

impl SessionSave {
    /// 没存下时给用户的一句话（说明后果 + 下一步）；存下了返回 `None`。
    ///
    /// 「存下」包括临时 profile——那种模式本来就不该落盘。`None` 等价于
    /// 「下次不用再扫码」，所以调用方只要转述这个结果就不会说假话。
    pub(crate) fn warning(&self) -> Option<String> {
        match self {
            Self::Saved(_) | Self::SkippedTemporaryProfile => None,
            Self::SkippedEmpty => Some(
                "浏览器没有给出任何 weixin.qq.com cookie，已保留原有 session.json —— \
                 下次推送前可能仍需要重新扫码"
                    .to_owned(),
            ),
            Self::Failed(reason) => Some(format!(
                "session.json 写入失败（{reason}）——下次推送前需要重新执行 `moonpub login`"
            )),
        }
    }
}

/// `session.json` 的内容与其中 cookie 的条数。
#[derive(Debug, Clone, PartialEq, Eq)]
struct SessionPayload {
    json: String,
    count: usize,
}

/// 从浏览器 cookie 列表挑出微信域的，序列化成 `session.json` 的内容。
///
/// 返回 `None`（而不是 `"[]"`）是刻意的：写空数组会把上一次**可用**的
/// session.json 直接抹掉。微信若换了后台域名，或 cookie 尚未 flush，一次
/// 「看起来成功」的登录就能把好好的登录态清成空文件。
fn session_payload(cookies: &[Cookie]) -> Option<SessionPayload> {
    let wx: Vec<&Cookie> = cookies
        .iter()
        .filter(|c| crate::wechat::is_wechat_domain(&c.domain))
        .collect();
    if wx.is_empty() {
        return None;
    }
    let json = serde_json::to_string_pretty(&wx).ok()?;
    Some(SessionPayload {
        json,
        count: wx.len(),
    })
}

/// 把 payload 写进 `path`；`payload` 是 `None` 时**一个字节都不动**。
///
/// 单独抽出来是为了让「空列表不覆盖可用登录态」这条保证能被测试钉住——
/// 它以前藏在 `.ok()` 后面，既没法测也没人看得见。
fn persist_session(path: &Path, payload: Option<SessionPayload>) -> SessionSave {
    let Some(payload) = payload else {
        return SessionSave::SkippedEmpty;
    };
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty())
        && let Err(e) = std::fs::create_dir_all(parent)
    {
        return SessionSave::Failed(format!("{}: {e}", parent.display()));
    }
    match std::fs::write(path, &payload.json) {
        Ok(()) => SessionSave::Saved(payload.count),
        Err(e) => SessionSave::Failed(format!("{}: {e}", path.display())),
    }
}

/// 把当前浏览器的微信 cookie 写进 `session.json`，返回真实结局。
///
/// 调用方必须转述 [`SessionSave`]：拿它当 `()` 用就是在撒谎。
pub async fn save_session(browser: &Browser, mode: &BrowserProfileMode) -> SessionSave {
    let Some(path) = session_file_for(mode) else {
        return SessionSave::SkippedTemporaryProfile;
    };
    let cookies = match browser.get_cookies().await {
        Ok(cookies) => cookies,
        Err(e) => return SessionSave::Failed(format!("读取浏览器 cookie 失败: {e}")),
    };
    persist_session(&path, session_payload(&cookies))
}

/// 落盘并把这句实话打到终端（`[session: ...]`），返回结局供调用方决定是否报错。
pub async fn save_session_and_report(browser: &Browser, mode: &BrowserProfileMode) -> SessionSave {
    let outcome = save_session(browser, mode).await;
    match &outcome {
        SessionSave::Saved(count) => println!("  [session: {count} cookies saved]"),
        SessionSave::SkippedTemporaryProfile => {
            println!("  [session: temporary profile, skip save]")
        }
        SessionSave::SkippedEmpty => {
            println!("  [session: 0 wechat cookies, kept the previous file]")
        }
        SessionSave::Failed(reason) => println!("  [session: write failed: {reason}]"),
    }
    outcome
}

/// Inject saved cookies, navigate to WeChat MP, return true if already logged in.
pub async fn try_restore_session(
    browser: &Browser,
    page: &Page,
    mode: &BrowserProfileMode,
) -> bool {
    let Some(path) = session_file_for(mode) else {
        return false;
    };
    if !path.exists() {
        return false;
    }
    let Ok(json) = std::fs::read_to_string(&path) else {
        return false;
    };
    let Ok(saved) = serde_json::from_str::<Vec<Cookie>>(&json) else {
        return false;
    };
    let params: Vec<CookieParam> = saved
        .into_iter()
        .filter_map(|c| {
            serde_json::to_value(&c)
                .ok()
                .and_then(|v| serde_json::from_value(v).ok())
        })
        .collect();
    if browser.set_cookies(params).await.is_err() {
        return false;
    }
    if page.goto("https://mp.weixin.qq.com").await.is_err() {
        return false;
    }
    for _ in 0..10 {
        sleep_ms(500).await;
        let url = page.url().await.unwrap_or(None).unwrap_or_default();
        if url.contains("cgi-bin/home") {
            return true;
        }
        if url.contains("login") {
            return false;
        }
    }
    false
}

pub async fn check_wechat_health(
    headed: bool,
    mode: &BrowserProfileMode,
) -> Result<WechatHealthReport, String> {
    let session_file = session_file_for(mode);
    let session_file_exists = session_file.as_ref().is_some_and(|path| path.exists());
    let profile_mode = match mode {
        BrowserProfileMode::Persistent => "persistent",
        BrowserProfileMode::Account { .. } => "account",
        BrowserProfileMode::Temporary { .. } => "temporary",
    };
    let BrowserSession {
        browser,
        page,
        _temporary_profile,
    } = open_browser(!headed, mode).await?;
    let restored = try_restore_session(&browser, &page, mode).await;
    if !restored {
        page.goto("https://mp.weixin.qq.com")
            .await
            .map_err(|e| format!("nav: {e}"))?;
    }
    sleep_ms(500).await;
    let current_url = sanitize_wechat_url(&page.url().await.unwrap_or(None).unwrap_or_default());
    let (status, next_command, next_step) = if restored || current_url.contains("cgi-bin/home") {
        (
            WechatHealthStatus::Ready,
            "moonpub configure --headed",
            "browser automation login is reusable; continue with WeChat backend preview/configure",
        )
    } else {
        (
            WechatHealthStatus::NeedsLogin,
            "moonpub login",
            "scan the WeChat QR code once, then rerun wechat-health or configure",
        )
    };
    drop(browser);
    Ok(WechatHealthReport {
        status,
        profile_mode,
        session_file,
        session_file_exists,
        current_url,
        next_command,
        next_step,
        session_source: SessionSource::Browser,
    })
}

pub fn headless_login_required_message(mode: &BrowserProfileMode) -> String {
    match mode {
        BrowserProfileMode::Persistent => "saved WeChat browser session is not reusable in headless mode. Run `moonpub login` once to refresh the saved session, or rerun `moonpub configure --headed` if you want to scan the QR code in the visible browser.".to_owned(),
        BrowserProfileMode::Account { name } => format!(
            "saved WeChat browser session for account `{name}` is not reusable in headless mode. Run `moonpub login --account {name}` once to refresh the saved session, or rerun with --headed to scan the QR code in the visible browser."
        ),
        BrowserProfileMode::Temporary { .. } => "temporary profile cannot reuse the saved WeChat browser session in headless mode. Rerun with --headed to scan the QR code for this one-off browser session, or remove --temporary-profile to use the persistent saved session.".to_owned(),
    }
}

pub fn sanitize_wechat_url(url: &str) -> String {
    url.split('?').next().unwrap_or(url).to_owned()
}

pub fn browser_launch_error_message(error: &str, mode: &BrowserProfileMode) -> String {
    if !matches!(mode, BrowserProfileMode::Temporary { .. })
        && (error.contains("SingletonLock") || error.contains("ProcessSingleton"))
    {
        return "launch: MoonPub persistent Chrome profile is already in use. Close the existing MoonPub automation Chrome window, or rerun with --temporary-profile for a one-off isolated browser session.".to_owned();
    }
    format!("launch: {error}")
}

pub async fn open_browser(
    headless: bool,
    mode: &BrowserProfileMode,
) -> Result<BrowserSession, String> {
    let profile_dir = profile_dir_for(mode);
    let mut config = BrowserConfig::builder()
        .no_sandbox()
        .user_data_dir(profile_dir);
    if headless {
        config = config.new_headless_mode();
        config = config.window_size(1920, 1080);
    } else {
        config = config.with_head();
        config = config.arg("--start-maximized");
    }
    let (browser, mut handler) = Browser::launch(config.build().map_err(|e| e.to_string())?)
        .await
        .map_err(|e| browser_launch_error_message(&e.to_string(), mode))?;
    tokio::task::spawn(async move {
        while let Some(h) = handler.next().await {
            if h.is_err() {
                break;
            }
        }
    });
    let pages = browser.pages().await.map_err(|e| e.to_string())?;
    let page = if let Some(first) = pages.into_iter().next() {
        first
    } else {
        browser
            .new_page("about:blank")
            .await
            .map_err(|e| e.to_string())?
    };
    let temporary_profile = match mode {
        BrowserProfileMode::Persistent | BrowserProfileMode::Account { .. } => None,
        BrowserProfileMode::Temporary { dir } => Some(TemporaryProfileGuard { dir: dir.clone() }),
    };
    Ok(BrowserSession {
        browser,
        page,
        _temporary_profile: temporary_profile,
    })
}

/// Login → draft list → enter editor → scroll to settings area.
///
/// This is the main entry point for all WeChat editor automation. It restores
/// the saved session if possible, navigates to the draft list, and opens the
/// requested draft editor when a title is supplied.
pub async fn setup_editor(
    headed: bool,
    mode: &BrowserProfileMode,
) -> Result<BrowserSession, String> {
    setup_editor_for_title(headed, mode, None).await
}

/// Open the editor for a named draft, or retain the legacy first-draft behavior.
pub async fn setup_editor_for_title(
    headed: bool,
    mode: &BrowserProfileMode,
    draft_title: Option<&str>,
) -> Result<BrowserSession, String> {
    setup_editor_for_draft(headed, mode, None, draft_title).await
}

/// Open a newspic (贴图) editor. The draft box URL is `type=77`, but WeChat
/// defaults the visible tab to 文章; without clicking 贴图 the title selector
/// below searches article cards and silently picks the wrong draft.
pub async fn setup_newspic_editor_for_title(
    headed: bool,
    mode: &BrowserProfileMode,
    draft_title: Option<&str>,
) -> Result<BrowserSession, String> {
    setup_editor_for_draft_impl(headed, mode, None, draft_title, true).await
}

/// Open the editor by appmsgid when available, falling back to title selection.
pub async fn setup_editor_for_draft(
    headed: bool,
    mode: &BrowserProfileMode,
    appmsgid: Option<&str>,
    draft_title: Option<&str>,
) -> Result<BrowserSession, String> {
    setup_editor_for_draft_impl(headed, mode, appmsgid, draft_title, false).await
}

async fn setup_editor_for_draft_impl(
    headed: bool,
    mode: &BrowserProfileMode,
    appmsgid: Option<&str>,
    draft_title: Option<&str>,
    newspic: bool,
) -> Result<BrowserSession, String> {
    let BrowserSession {
        browser,
        page,
        _temporary_profile,
    } = open_browser(!headed, mode).await?;

    if try_restore_session(&browser, &page, mode).await {
        println!("  ✅ Session 已恢复，无需扫码");
    } else {
        if !headed {
            return Err(headless_login_required_message(mode));
        }
        println!("▶ 请扫描二维码登录...");
        page.goto("https://mp.weixin.qq.com")
            .await
            .map_err(|e| format!("nav: {e}"))?;
        let login_url = wait_url(&page, "cgi-bin/home").await;
        if login_url.is_empty() {
            return Err(login_timeout_message(login_wait_secs()));
        }
        // 登录本身已经成功（页面已到 home），所以这里不因落盘失败而中止本次运行；
        // 但必须说清「下次还得扫码」，否则用户会以为存好了。
        let saved = save_session_and_report(&browser, mode).await;
        println!("  ✅ 登录成功");
        if let Some(warning) = saved.warning() {
            println!("  ⚠ {warning}");
        }
    }

    let token = resolve_wechat_token(&page).await;
    let token = token.as_str();

    if let Some(appmsgid) =
        appmsgid.filter(|id| !id.is_empty() && id.chars().all(|c| c.is_ascii_digit()))
    {
        println!("▶ Opening editor by appmsgid...");
        let edit_url = editor_url(token, appmsgid);
        page.goto(&edit_url)
            .await
            .map_err(|e| format!("editor: {e}"))?;
        let current = page.url().await.unwrap_or(None).unwrap_or_default();
        if !current.contains("appmsg_edit") || !current.contains(&format!("appmsgid={appmsgid}")) {
            return Err("editor page did not open for the requested appmsgid".into());
        }
        println!("  ✅ In editor");
        settle_editor_page(&page).await;
        return Ok(BrowserSession {
            browser,
            page,
            _temporary_profile,
        });
    }

    println!("▶ Draft list...");
    let list_url = format!(
        "https://mp.weixin.qq.com/cgi-bin/appmsg?begin=0&count=10&type=77&action=list_card&token={token}&lang=zh_CN"
    );
    page.goto(&list_url)
        .await
        .map_err(|e| format!("list: {e}"))?;
    if !wait_css(&page, ".weui-desktop-card__action", 15_000).await {
        return Err("draft list did not render".into());
    }
    if newspic {
        use crate::publish_steps::StepIo;
        let tab = page.eval_text(r#"(function(){
          var ns=Array.from(document.querySelectorAll('.header_button'));
          for(var i=0;i<ns.length;i++){
            var el=ns[i], t=(el.innerText||'').replace(/\s+/g,' ').trim();
            if(t.indexOf('贴图')!==0) continue;
            var r=el.getBoundingClientRect();
            return JSON.stringify({found:true,x:Math.round(r.x+r.width/2),y:Math.round(r.y+r.height/2),text:t});
          }
          return JSON.stringify({found:false});
        })()"#).await;
        let v: serde_json::Value = serde_json::from_str(&tab).unwrap_or_default();
        let x = v["x"].as_f64().unwrap_or(0.0);
        let y = v["y"].as_f64().unwrap_or(0.0);
        if v["found"].as_bool() != Some(true) || x <= 0.0 || y <= 0.0 {
            return Err("newspic tab (贴图) not found in draft box".to_owned());
        }
        println!("  ✅ 已切换到草稿箱「贴图」tab");
        page.click(chromiumoxide::layout::Point { x, y }).await.ok();
        sleep_ms(2_000).await;
        if !wait_css(&page, ".weui-desktop-card__action", 15_000).await {
            return Err("newspic draft list did not render after tab switch".into());
        }
    }
    println!("▶ Entering editor...");
    // WeChat draft cards open the editor in a new tab via window.open().
    // CDP mouse click (page.click) is treated as a real user gesture by Chromium,
    // so window.open() is allowed. Extracting appmsgid from static DOM doesn't work
    // because WeChat uses Vue.js — the attribute is not in the static markup.
    let target_title = draft_title.map(js_str).unwrap_or_else(|| "null".to_owned());
    // Whitespace must be normalized on both sides before matching: WeChat renders
    // card titles with non-breaking/multiple spaces (e.g. "ship 自动化验证" shows
    // up with   in innerText), so a raw includes() misses drafts whose titles
    // contain ASCII spaces.
    let selection_script = r#"(() => {
                var norm = function(s) { return (s || '').replace(/\s+/g, ' ').trim(); };
                var targetTitle = __MOONPUB_DRAFT_TITLE__;
                var normTitle = norm(targetTitle);
                var targetDate = targetTitle && targetTitle.match(/\d{4}-\d{2}-\d{2}/);
                var btns = document.querySelectorAll('.weui-desktop-card__action a.weui-desktop-icon-btn');
                if (targetTitle) {
                    var cards = document.querySelectorAll('.weui-desktop-card');
                    for (var c = 0; c < cards.length; c++) {
                        var card = cards[c];
                        var cardText = norm(card.innerText);
                        if (!cardText.includes(normTitle) && !(targetDate && cardText.includes(targetDate[0]))) continue;
                        var cardBtns = card.querySelectorAll('.weui-desktop-card__action a.weui-desktop-icon-btn');
                        if (cardBtns.length === 0) return JSON.stringify({found: false, reason: 'matching draft has no edit button'});
                        var cardBtn = cardBtns.length >= 2 ? cardBtns[1] : cardBtns[0];
                        cardBtn.scrollIntoView({block: 'center'});
                        var cardRect = cardBtn.getBoundingClientRect();
                        return JSON.stringify({found: true, x: cardRect.x + cardRect.width/2, y: cardRect.y + cardRect.height/2, idx: c, count: cards.length, title: targetTitle});
                    }
                    return JSON.stringify({found: false, reason: 'draft title not found', title: targetTitle, count: cards.length, cards: Array.from(cards).map(function(card) { return card.innerText.trim().replace(/\s+/g, ' ').slice(0, 160); })});
                }
                var idx = btns.length >= 2 ? 1 : 0;
                if (btns.length === 0) return JSON.stringify({found: false, count: 0});
                var btn = btns[idx];
                btn.scrollIntoView({block: 'center'});
                var r = btn.getBoundingClientRect();
                return JSON.stringify({found: true, x: r.x + r.width/2, y: r.y + r.height/2, idx: idx, count: btns.length});
            })()"#
        .replace("__MOONPUB_DRAFT_TITLE__", &target_title);
    let rect_json: String = page
        .evaluate(selection_script)
        .await
        .ok()
        .and_then(|v| v.value().and_then(|v| v.as_str().map(|s| s.to_owned())))
        .unwrap_or_default();
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&rect_json)
        && v["found"].as_bool() == Some(true)
    {
        let x = v["x"].as_f64().unwrap_or(0.0);
        let y = v["y"].as_f64().unwrap_or(0.0);
        let idx = v["idx"].as_u64().unwrap_or(0);
        let count = v["count"].as_u64().unwrap_or(0);
        let selected_title = v["title"].as_str().unwrap_or("first draft");
        println!("  click {selected_title} btn[{idx}] of {count} at ({x:.0},{y:.0})");
        page.click(chromiumoxide::layout::Point { x, y }).await.ok();
    } else {
        return Err(format!("draft list edit button not found: {rect_json}"));
    }

    // Poll browser tabs for the new editor page opened by WeChat's window.open()
    let mut edit_page: Option<Page> = None;
    for _ in 0..60 {
        sleep_ms(1_000).await;
        if let Ok(all) = browser.pages().await {
            for p in all {
                let u = p.url().await.unwrap_or(None).unwrap_or_default();
                if u.contains("appmsg_edit") {
                    edit_page = Some(p);
                    break;
                }
            }
        }
        if edit_page.is_some() {
            break;
        }
    }
    let page = match edit_page {
        Some(p) => {
            println!("  ✅ In editor");
            p
        }
        None => return Err("editor page did not open within 60s — WeChat may have blocked popup or wrong button clicked".into()),
    };
    settle_editor_page(&page).await;
    Ok(BrowserSession {
        browser,
        page,
        _temporary_profile,
    })
}

fn editor_url(token: &str, appmsgid: &str) -> String {
    format!(
        "https://mp.weixin.qq.com/cgi-bin/appmsg?t=media/appmsg_edit&action=edit&type=77&appmsgid={appmsgid}&isMul=1&replaceScene=0&isSend=0&isFreePublish=0&token={token}&lang=zh_CN"
    )
}

/// Extract the WeChat backend `token` query parameter from any backend URL.
/// Kept pure so the token-recovery retry is testable without a browser.
fn wechat_token_from_url(url: &str) -> String {
    url.split("token=")
        .nth(1)
        .and_then(|s| s.split('&').next())
        .unwrap_or("")
        .to_owned()
}

/// Resolve the WeChat backend token: prefer the current URL, but session restore
/// can land on a tokenless page (draft list / editor), so fall back to a fresh
/// navigation to the backend home, which always redirects to `cgi-bin/home?token=…`.
async fn resolve_wechat_token(page: &Page) -> String {
    let current = page.url().await.unwrap_or(None).unwrap_or_default();
    let token = wechat_token_from_url(&current);
    if !token.is_empty() {
        return token;
    }
    println!("  ▶ 当前页无 token，回后台首页重新获取...");
    let _ = page.goto("https://mp.weixin.qq.com").await;
    let home = wait_url_with(page, "cgi-bin/home", 15).await;
    wechat_token_from_url(&home)
}

async fn settle_editor_page(page: &Page) {
    sleep_ms(3_000).await;
    let _ = page
        .evaluate("window.scrollTo(0, document.body.scrollHeight)")
        .await;
    sleep_ms(2_000).await;
    let _ = page
        .evaluate("window.scrollTo(0, document.body.scrollHeight - 500)")
        .await;
    sleep_ms(1_000).await;
}

// ── 视频号只读诊断 ───────────────────────────────────────────────────────────
//
// 与 `check_wechat_health` 的区别：这里是 channels.weixin.qq.com 的扫码会话，
// 不读也不用我们保存的 session.json。检测登录页就停，不自动登录、不重放私有接口。
// 判据在 `crate::channels::classify_login_state`，本函数只负责只读地取观察值。

/// 平台壳菜单探针。只读 DOM 文本，不点、不改、不取 cookie。
/// 只返回菜单名白名单里命中的项，避免把页面任意文本或二维码内容带进报告。
fn channels_menu_probe_js() -> &'static str {
    r#"(() => {
        const names = ['内容管理', '互动管理', '数据中心', '变现功能', '认证管理'];
        const body = document.body ? (document.body.innerText || '') : '';
        const hits = names.filter(n => body.indexOf(n) >= 0);
        return JSON.stringify({ menus: hits });
    })()"#
}

/// 视频号只读诊断：开独立 profile → 打开官方后台首页 → 读脱敏 URL + 平台壳菜单。
///
/// 不保存会话、不重放私有接口、检测到登录页就软停。返回的是一份可由
/// `channels::ChannelsHealthReport::from_observation` 判定的观察结构。
pub async fn probe_channels_health(
    headed: bool,
    mode: &BrowserProfileMode,
) -> Result<(String, Vec<String>), String> {
    let BrowserSession {
        browser,
        page,
        _temporary_profile,
    } = open_browser(!headed, mode).await?;

    // 只导航到官方首页，让服务端的登录态自己决定落在 /login.html 还是 /platform/...。
    page.goto("https://channels.weixin.qq.com/")
        .await
        .map_err(|e| format!("channels nav: {e}"))?;
    // 给页面一点渲染时间；登录页的二维码 iframe 与平台壳菜单都是异步出现的。
    sleep_ms(2_000).await;

    let raw_url = page.url().await.unwrap_or(None).unwrap_or_default();
    // 脱敏：只留 scheme://host/path，query 里可能有 code / token / 二维码参数。
    let current_url = sanitize_wechat_url(&raw_url);

    let raw: String = page
        .evaluate(channels_menu_probe_js())
        .await
        .ok()
        .and_then(|v| v.value().and_then(|v| v.as_str().map(|s| s.to_owned())))
        .unwrap_or_default();
    let mut menus: Vec<String> = serde_json::from_str::<serde_json::Value>(&raw)
        .ok()
        .and_then(|v| v.get("menus")?.as_array().cloned())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    menus.sort();
    menus.dedup();

    // 明确 drop，确保临时 profile 的守卫在返回前清理，不残留浏览器进程。
    drop(browser);
    Ok((current_url, menus))
}

/// 视频号发表页**只读探测**：独立 profile → 打开官方发表页 → 执行只读 DOM 描述脚本。
///
/// 只 `evaluate` 读 DOM 描述（tag/id/class/placeholder、file input 的 accept、可见按钮文本），
/// 不读输入值、不读 cookie / storage state。返回 `(脱敏 URL, 原始 probe JSON 字符串)`，
/// 由 `channels_publish` 层解析成报告并做登录态判定。
///
/// 未登录时服务端会把发表页重定向到 `/login.html`，判据交给上层纯函数，不在浏览器层猜。
pub async fn probe_channels_publish_page(
    headed: bool,
    mode: &BrowserProfileMode,
) -> Result<(String, String), String> {
    let BrowserSession {
        browser,
        page,
        _temporary_profile,
    } = open_browser(!headed, mode).await?;

    page.goto("https://channels.weixin.qq.com/platform/post/create")
        .await
        .map_err(|e| format!("channels publish nav: {e}"))?;
    // 发表页是异步渲染的 SPA：Wujie 子应用挂载慢时，2.5 秒只有标题/描述框，
    // 上传框和发表按钮还没出现。轮询到关键控件齐（与 --execute 同一判据）或最多
    // 25 秒，避免把还没渲染完的页面报成「选择器不命中」。
    let mut current_url = String::new();
    let mut raw = String::new();
    for _ in 0..25 {
        sleep_ms(1_000).await;
        let raw_url = page.url().await.unwrap_or(None).unwrap_or_default();
        // 脱敏：只留 scheme://host/path，query 里可能有 code / token / 二维码参数。
        current_url = sanitize_wechat_url(&raw_url);
        raw = page
            .evaluate(crate::channels_publish::probe_script().as_str())
            .await
            .ok()
            .and_then(|v| v.value().and_then(|v| v.as_str().map(|s| s.to_owned())))
            .unwrap_or_default();
        if crate::channels_publish::probe_has_core_controls(&raw) {
            break;
        }
    }

    drop(browser);
    Ok((current_url, raw))
}

#[cfg(test)]
mod tests {
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };

    use chromiumoxide::cdp::browser_protocol::network::{
        Cookie, CookiePriority, CookieSourceScheme,
    };

    use super::{
        BrowserProfileMode, LocalSessionState, SessionSave, SessionSource, WechatHealthStatus,
        account_name_from_eval, account_name_from_nickname, browser_launch_error_message,
        editor_url, inspect_saved_session, js_str, local_health_next, local_wechat_health_report,
        login_timeout_message, login_wait_secs, login_wait_secs_from, persist_session,
        profile_dir_for, promote_account_dir, sanitize_wechat_url, session_file_for,
        session_payload, wechat_token_from_url, with_retained_resource,
    };

    #[test]
    fn login_wait_defaults_to_two_minutes_without_configuration() {
        assert_eq!(login_wait_secs_from(None), 120);
    }

    #[test]
    fn login_wait_honours_a_configured_duration() {
        assert_eq!(login_wait_secs_from(Some("900")), 900);
    }

    #[test]
    fn login_wait_trims_surrounding_whitespace() {
        assert_eq!(login_wait_secs_from(Some("  600\n")), 600);
    }

    #[test]
    fn login_wait_falls_back_when_the_value_is_unusable() {
        // 0 若被当成「立刻超时」，窗口会一闪而过，比不设变量还难查。
        for raw in [Some(""), Some("0"), Some("-5"), Some("abc"), Some("12s")] {
            assert_eq!(login_wait_secs_from(raw), 120, "raw = {raw:?}");
        }
    }

    #[test]
    fn login_timeout_message_reports_the_real_duration() {
        let message = login_timeout_message(900);

        assert!(message.contains("900s"), "{message}");
        assert!(message.contains("MOONPUB_LOGIN_TIMEOUT_SECS"), "{message}");
        assert!(!message.contains("120"), "stale default leaked: {message}");
    }

    #[test]
    fn login_wait_secs_reads_the_environment_when_set() {
        // 本仓库没有别的测试读这个变量，所以这里不需要串行化；用完立刻清掉，
        // 免得同一个进程里后续的登录路径读到测试值。
        // SAFETY: 单线程设置环境变量，且仅本测试读写该键。
        unsafe { std::env::set_var("MOONPUB_LOGIN_TIMEOUT_SECS", "777") };
        let configured = login_wait_secs();
        unsafe { std::env::remove_var("MOONPUB_LOGIN_TIMEOUT_SECS") };

        assert_eq!(configured, 777);
    }

    struct DropSpy {
        dropped: Arc<AtomicBool>,
    }

    impl Drop for DropSpy {
        fn drop(&mut self) {
            self.dropped.store(true, Ordering::SeqCst);
        }
    }

    #[test]
    fn js_str_wraps_plain_text() {
        assert_eq!(js_str("hello"), "\"hello\"");
    }

    #[test]
    fn js_str_escapes_double_quotes() {
        assert_eq!(js_str("a\"b"), "\"a\\\"b\"");
    }

    #[test]
    fn js_str_escapes_backslashes() {
        assert_eq!(js_str("a\\b"), "\"a\\\\b\"");
    }

    #[test]
    fn js_str_escapes_control_chars() {
        assert_eq!(js_str("a\nb\tc\r"), "\"a\\nb\\tc\\r\"");
    }

    #[test]
    fn js_str_empty_string() {
        assert_eq!(js_str(""), "\"\"");
    }

    #[test]
    fn editor_url_targets_numeric_appmsgid_directly() {
        let url = editor_url("token123", "100011067");

        assert!(url.contains("t=media/appmsg_edit"));
        assert!(url.contains("appmsgid=100011067"));
        assert!(url.contains("token=token123"));
    }

    #[test]
    fn retained_resource_stays_alive_until_async_work_finishes() {
        let dropped = Arc::new(AtomicBool::new(false));
        let inside = Arc::clone(&dropped);
        let outside = Arc::clone(&dropped);

        let spy = DropSpy {
            dropped: Arc::clone(&dropped),
        };

        let result = tokio::runtime::Runtime::new()
            .unwrap()
            .block_on(with_retained_resource(spy, |_| {
                Box::pin(async move {
                    assert!(
                        !inside.load(Ordering::SeqCst),
                        "resource was dropped before async work finished"
                    );
                    "done"
                })
            }));

        assert_eq!(result, "done");
        assert!(
            outside.load(Ordering::SeqCst),
            "resource should be dropped after async work completes"
        );
    }

    #[test]
    fn persistent_profile_uses_config_directory() {
        let mode = BrowserProfileMode::persistent();
        let profile = profile_dir_for(&mode);
        let session = session_file_for(&mode);

        assert!(profile.to_string_lossy().contains(".config/moonpub"));
        assert_eq!(session, Some(super::session_file()));
    }

    #[test]
    fn temporary_profile_uses_temp_directory_and_no_session_file() {
        let mode = BrowserProfileMode::temporary();
        let profile = profile_dir_for(&mode);

        assert!(profile.starts_with(std::env::temp_dir()));
        assert_eq!(session_file_for(&mode), None);
    }

    #[test]
    fn account_profile_isolated_per_account_name() {
        let mode = BrowserProfileMode::from_flags(false, Some(" 寻月阁 ")).expect("valid account");
        assert_eq!(
            mode,
            BrowserProfileMode::Account {
                name: "寻月阁".to_owned()
            }
        );
        let dir = super::account_config_dir("寻月阁");
        assert!(dir.ends_with(".config/moonpub/accounts/寻月阁"));
        assert_eq!(session_file_for(&mode), Some(dir.join("session.json")));
        assert_ne!(dir, super::account_config_dir("寻月隐君"));
    }

    #[test]
    fn account_name_rejects_empty_path_like_and_temporary_combo() {
        for bad in ["", "  ", "../escape", "a/b", "a b", "账号.1"] {
            let err = BrowserProfileMode::from_flags(false, Some(bad))
                .expect_err("must reject bad account name");
            assert!(
                !err.is_empty(),
                "bad account {bad:?} should produce a message"
            );
        }
        let err = BrowserProfileMode::from_flags(true, Some("寻月阁"))
            .expect_err("temporary profile and account are mutually exclusive");
        assert!(err.contains("--account"), "{err}");
        assert!(err.contains("--temporary-profile"), "{err}");
        assert_eq!(
            BrowserProfileMode::from_flags(false, None).expect("default flags"),
            BrowserProfileMode::persistent()
        );
        assert!(matches!(
            BrowserProfileMode::from_flags(true, None).expect("temporary flags"),
            BrowserProfileMode::Temporary { .. }
        ));
    }

    #[test]
    fn pending_account_names_are_unique_and_account_mode() {
        let a = BrowserProfileMode::pending_account();
        let b = BrowserProfileMode::pending_account();
        assert!(a.account_name().is_some_and(|n| n.starts_with("pending-")));
        assert_ne!(a.account_name(), b.account_name());
        assert!(BrowserProfileMode::persistent().account_name().is_none());
    }

    #[test]
    fn account_name_from_nickname_keeps_unicode_and_folds_separators() {
        assert_eq!(
            account_name_from_nickname(" 寻月阁 ").expect("valid"),
            "寻月阁"
        );
        assert_eq!(
            account_name_from_nickname("MoonPub 实验室!!").expect("valid"),
            "MoonPub-实验室"
        );
        assert_eq!(
            account_name_from_nickname("a / b\t_c").expect("valid"),
            "a-b_c"
        );
        let long = "号".repeat(80);
        assert_eq!(
            account_name_from_nickname(&long)
                .expect("valid")
                .chars()
                .count(),
            64
        );
        assert!(account_name_from_nickname("!!!").is_err());
    }

    #[test]
    fn account_name_from_eval_trims_and_rejects_blank() {
        assert_eq!(
            account_name_from_eval(" \n寻月阁\t "),
            Some("寻月阁".to_owned())
        );
        assert_eq!(account_name_from_eval("   "), None);
    }

    #[test]
    fn promote_account_dir_renames_staging_and_keeps_existing_profile() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let base = tmp.path().join("accounts");
        let staging = base.join("pending-1");
        std::fs::create_dir_all(staging.join("chrome-profile")).expect("mkdir");
        std::fs::write(staging.join("session.json"), "first").expect("seed session");
        std::fs::write(staging.join("chrome-profile/Cookies"), "profile-1").expect("seed profile");

        let first = promote_account_dir(&base, "pending-1", "寻月阁").expect("promote");
        assert_eq!(first, base.join("寻月阁"));
        assert!(!staging.exists());
        assert_eq!(
            std::fs::read_to_string(first.join("session.json")).expect("read"),
            "first"
        );
        assert!(first.join("chrome-profile/Cookies").exists());

        let staging2 = base.join("pending-2");
        std::fs::create_dir_all(staging2.join("chrome-profile")).expect("mkdir2");
        std::fs::write(staging2.join("session.json"), "second").expect("seed session2");
        let second = promote_account_dir(&base, "pending-2", "寻月阁").expect("promote2");
        assert_eq!(second, first);
        assert!(!staging2.exists());
        assert_eq!(
            std::fs::read_to_string(second.join("session.json")).expect("read2"),
            "second"
        );
        assert_eq!(
            std::fs::read_to_string(second.join("chrome-profile/Cookies")).expect("kept"),
            "profile-1"
        );
        assert!(promote_account_dir(&base, "missing", "X").is_err());
    }

    #[test]
    fn sanitize_wechat_url_removes_query_token() {
        let url = "https://mp.weixin.qq.com/cgi-bin/home?t=home/index&token=secret";

        assert_eq!(
            sanitize_wechat_url(url),
            "https://mp.weixin.qq.com/cgi-bin/home"
        );
    }

    #[test]
    fn browser_launch_error_explains_persistent_profile_lock() {
        let message = browser_launch_error_message(
            "Failed to create chrome-profile/SingletonLock: File exists. Failed to create a ProcessSingleton",
            &BrowserProfileMode::persistent(),
        );

        assert!(message.contains("persistent Chrome profile is already in use"));
        assert!(message.contains("--temporary-profile"));
    }

    #[test]
    fn browser_launch_error_keeps_generic_temporary_profile_error() {
        let mode = BrowserProfileMode::temporary();
        let message = browser_launch_error_message("Failed to create SingletonLock", &mode);

        assert_eq!(message, "launch: Failed to create SingletonLock");
    }

    #[test]
    fn headless_login_required_message_points_persistent_users_to_saved_session_refresh() {
        let message = super::headless_login_required_message(&BrowserProfileMode::persistent());

        assert!(message.contains("headless mode"));
        assert!(message.contains("moonpub login"));
        assert!(message.contains("configure --headed"));
    }

    #[test]
    fn headless_login_required_message_names_the_account() {
        let mode = BrowserProfileMode::from_flags(false, Some("寻月阁")).expect("valid account");
        let message = super::headless_login_required_message(&mode);

        assert!(
            message.contains("moonpub login --account 寻月阁"),
            "{message}"
        );
        assert!(message.contains("--headed"), "{message}");
    }

    #[test]
    fn headless_login_required_message_explains_temporary_profile_tradeoff() {
        let mode = BrowserProfileMode::temporary();
        let message = super::headless_login_required_message(&mode);

        assert!(message.contains("temporary profile"));
        assert!(message.contains("--headed"));
        assert!(message.contains("remove --temporary-profile"));
    }

    // ── session.json 落盘 ────────────────────────────────────────────────────

    fn cookie(domain: &str, name: &str) -> Cookie {
        Cookie::builder()
            .name(name)
            .value("v")
            .domain(domain)
            .path("/")
            .expires(-1f64)
            .size(4i64)
            .http_only(true)
            .secure(true)
            .session(false)
            .priority(CookiePriority::Medium)
            .source_scheme(CookieSourceScheme::Secure)
            .source_port(-1i64)
            .build()
            .expect("cookie builds")
    }

    #[test]
    fn wechat_token_from_url_reads_token_parameter() {
        assert_eq!(
            wechat_token_from_url(
                "https://mp.weixin.qq.com/cgi-bin/home?t=home/index&token=abc123&lang=zh_CN"
            ),
            "abc123"
        );
    }

    #[test]
    fn wechat_token_from_url_empty_when_absent_or_blank() {
        assert_eq!(
            wechat_token_from_url("https://mp.weixin.qq.com/cgi-bin/home?t=index"),
            ""
        );
        assert_eq!(
            wechat_token_from_url("https://mp.weixin.qq.com/cgi-bin/home?token=&lang=zh"),
            ""
        );
    }

    #[test]
    fn session_payload_keeps_only_wechat_cookies() {
        let cookies = vec![
            cookie(".weixin.qq.com", "slave_sid"),
            cookie("example.com", "tracker"),
            cookie("notweixin.qq.com", "impostor"),
        ];

        let payload = session_payload(&cookies).expect("wechat cookie present");

        assert_eq!(payload.count, 1, "只有 weixin.qq.com 那条算登录态");
        assert!(payload.json.contains("slave_sid"), "{}", payload.json);
        assert!(!payload.json.contains("tracker"), "{}", payload.json);
        assert!(!payload.json.contains("impostor"), "{}", payload.json);
    }

    #[test]
    fn session_payload_refuses_to_serialize_an_empty_wechat_list() {
        // 返回 `None` 而不是 `"[]"`：空数组会抹掉上一次可用的登录态，
        // 用户却在终端看到「登录成功」。
        let only_others = vec![cookie("example.com", "tracker")];

        assert_eq!(session_payload(&only_others), None);
        assert_eq!(session_payload(&[]), None);
    }

    #[test]
    fn persist_session_leaves_the_previous_file_untouched_when_there_is_nothing_to_save() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("session.json");
        std::fs::write(&path, "PREVIOUS-GOOD-SESSION").expect("seed");

        let outcome = persist_session(&path, None);

        assert_eq!(outcome, SessionSave::SkippedEmpty);
        assert_eq!(
            std::fs::read_to_string(&path).expect("still there"),
            "PREVIOUS-GOOD-SESSION",
            "没有微信 cookie 时不能动已有文件"
        );
    }

    #[test]
    fn persist_session_writes_exactly_what_it_reports() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("session.json");
        let payload = session_payload(&[cookie(".weixin.qq.com", "slave_sid")]).expect("payload");

        let outcome = persist_session(&path, Some(payload.clone()));

        assert_eq!(outcome, SessionSave::Saved(1));
        assert_eq!(
            std::fs::read_to_string(&path).expect("written"),
            payload.json
        );
    }

    #[test]
    fn session_save_only_warns_when_the_login_will_not_survive() {
        // 存下来 / 临时 profile 都属于「下次不用扫码」，不该打扰用户。
        for quiet in [SessionSave::Saved(5), SessionSave::SkippedTemporaryProfile] {
            assert_eq!(quiet.warning(), None, "{quiet:?}");
        }

        let empty = SessionSave::SkippedEmpty.warning().expect("warns");
        assert!(empty.contains("session.json"), "{empty}");

        let failed = SessionSave::Failed("Read-only file system".to_owned())
            .warning()
            .expect("warns");
        assert!(failed.contains("Read-only file system"), "{failed}");
        // 失败文案必须给出下一步，否则用户只知道坏了、不知道怎么修。
        assert!(failed.contains("moonpub login"), "{failed}");
    }

    // ── 本地只读 health（D12） ─────────────────────────────────────────────

    #[test]
    fn inspect_saved_session_reads_cookie_expiry_metadata() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("session.json");
        assert_eq!(
            inspect_saved_session(&path, 1_000),
            LocalSessionState::Missing
        );

        std::fs::write(
            &path,
            r#"[{"domain":".weixin.qq.com","name":"slave_sid","value":"v","expires":2000,"session":false}]"#,
        )
        .expect("seed usable");
        assert_eq!(
            inspect_saved_session(&path, 1_000),
            LocalSessionState::Usable
        );
        assert_eq!(
            inspect_saved_session(&path, 3_000),
            LocalSessionState::Expired
        );

        std::fs::write(
            &path,
            r#"[{"domain":".weixin.qq.com","name":"slave_sid","value":"v","expires":-1,"session":true}]"#,
        )
        .expect("seed session cookie");
        assert_eq!(
            inspect_saved_session(&path, 3_000),
            LocalSessionState::Usable,
            "session cookies have no expiry and must stay usable"
        );

        std::fs::write(&path, "not-json").expect("seed corrupt");
        assert_eq!(
            inspect_saved_session(&path, 1_000),
            LocalSessionState::Unknown
        );

        std::fs::write(
            &path,
            r#"[{"domain":"example.com","name":"tracker","value":"v","expires":-1}]"#,
        )
        .expect("seed foreign");
        assert_eq!(
            inspect_saved_session(&path, 1_000),
            LocalSessionState::Unknown
        );

        std::fs::write(
            &path,
            r#"[{"domain":".weixin.qq.com","name":"slave_sid","value":"v"}]"#,
        )
        .expect("seed missing expires");
        assert_eq!(
            inspect_saved_session(&path, 1_000),
            LocalSessionState::Unknown
        );
    }

    #[test]
    fn wechat_health_default_is_local_readonly() {
        let mode = BrowserProfileMode::temporary();
        let report = local_wechat_health_report(&mode, 1_000);

        assert_eq!(report.status, WechatHealthStatus::NeedsLogin);
        assert_eq!(report.session_source, SessionSource::None);
        assert_eq!(report.profile_mode, "temporary");
        assert!(report.session_file.is_none());
        assert!(!report.session_file_exists);
        assert_eq!(report.next_command, "moonpub login");

        for (state, status, source) in [
            (
                LocalSessionState::Usable,
                WechatHealthStatus::Ready,
                "moonpub configure --headed",
            ),
            (
                LocalSessionState::Expired,
                WechatHealthStatus::NeedsLogin,
                "moonpub login",
            ),
            (
                LocalSessionState::Missing,
                WechatHealthStatus::NeedsLogin,
                "moonpub login",
            ),
            (
                LocalSessionState::Unknown,
                WechatHealthStatus::Unknown,
                "moonpub login",
            ),
        ] {
            let (mapped, command, _) = local_health_next(state);
            assert_eq!(mapped, status, "state {state:?}");
            assert_eq!(command, source, "state {state:?}");
        }
        assert_eq!(SessionSource::File.as_str(), "file");
        assert_eq!(SessionSource::Browser.as_str(), "browser");
        assert_eq!(SessionSource::None.as_str(), "none");
    }
}
