//! 微信视频号（channels.weixin.qq.com）的**只读诊断**。
//!
//! 边界（写死在这里，不靠调用方自觉）：
//!
//! - 只读：导航到官方后台首页，读取 URL 路径与平台壳菜单的存在性。
//!   不填任何字段、不点任何按钮、不保存草稿、不发布、不重放任何私有接口。
//! - 独立 profile：复用 `cdp::BrowserProfileMode`，不碰日常 Chrome 数据；
//!   不把 cookie / 二维码 / storage state 写进报告、日志或截图。
//! - 软失败：检测到登录页就停在「需要扫码」，绝不自动登录、自动刷新或重试续期。
//!   视频号登录态官方口径是 4 小时需有操作、最多 24 小时（第三方实测约 12 小时），
//!   是短生命周期的人工扫码资源，不是程序可以维护的凭据。
//!
//! `Reachability::PackageOnly`：视频号**没有**面向普通开发者的对外发布 API
//! （开放能力目录只有直播 / 橱窗 / 留资 / 罗盘等，见架构文档）。
//! 公众号图文接口与视频号是两套账号体系，不能混用。市面「批量发视频号」工具
//! 走的都是浏览器自动化，命中《微信视频号运营规范》4.3「使用外挂」条款——
//! **只读不自动豁免**，是否构成受限接入需微信书面许可。因此本模块只做诊断，
//! 把「平台今天还让不让发、登录态是否可用」查清楚，上传与发布留给人工。

use serde::Serialize;

/// 只读诊断结论。与 `WechatHealthStatus` 同形，但语义独立：这里判的是
/// 视频号后台扫码会话，不是公众号浏览器登录态，两者不可互相代替。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelsHealthStatus {
    /// 已进入 `/platform/...` 且平台壳菜单可见——诊断确认可复用。
    Ready,
    /// 仍停在 `/login.html`（或首页未见平台壳）——需要本人扫码。
    NeedsLogin,
}

impl ChannelsHealthStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ready => "ready",
            Self::NeedsLogin => "needs_login",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelsHealthReport {
    pub status: ChannelsHealthStatus,
    pub profile_mode: &'static str,
    /// 脱敏后的当前 URL：去掉 query，绝不携带 code / token / 二维码参数。
    pub current_url: String,
    /// 只读看到的平台壳菜单名（内容管理 / 数据中心 等），用于佐证登录态；
    /// 只记名字，不记 DOM、不算 cookie。
    pub menus_seen: Vec<String>,
    pub next_command: &'static str,
    pub next_step: &'static str,
}

/// 判定登录态的**纯函数**：只吃脱敏后的 URL 路径和菜单清单，不碰浏览器。
///
/// 单独抽出来是为了让判据可单测、可被变异测试打到——真机浏览器部分不假装覆盖
/// （它需要本人扫码），但「什么算已登录」这条判断必须能在没有网络时证伪。
///
/// 判据来源（只读、无需调用私有接口）：
/// - 未登录：落到 `/login.html`，页面主体是扫码二维码；
/// - 已登录：URL 进入 `/platform/...`，并出现左侧平台壳菜单。
///
/// 二者缺一不可——只看 URL 会在「刚跳登录页」时误判，只看菜单会在旧页面残留时误判。
pub fn classify_login_state(url_path: &str, menus_seen: &[String]) -> ChannelsHealthStatus {
    // 归一：只取 path，忽略 query/hash。调用方也会先 sanitize，这里再防一层。
    let path = url_path
        .split(['?', '#'])
        .next()
        .unwrap_or(url_path)
        .to_ascii_lowercase();
    let on_platform = path.contains("/platform/");
    let has_shell = !menus_seen.is_empty();
    if on_platform && has_shell {
        ChannelsHealthStatus::Ready
    } else {
        // 含登录页、或在首页但没看到平台壳——一律当作「需要扫码」的软失败，
        // 不猜「也许已登录」。误报 needs_login 只是多扫一次码，误报 ready 会让人
        // 以为能发结果发不出去，代价不对称。
        ChannelsHealthStatus::NeedsLogin
    }
}

impl ChannelsHealthReport {
    /// 从一次只读观察构造报告。报告自身遵守同一判据，避免两处各写一套
    /// 「什么算已登录」而分叉。
    pub fn from_observation(
        profile_mode: &'static str,
        current_url: String,
        menus_seen: Vec<String>,
    ) -> Self {
        let status = classify_login_state(&current_url, &menus_seen);
        let (next_command, next_step) = match status {
            ChannelsHealthStatus::Ready => (
                "moonpub channels-doctor --headed",
                "session is reusable; this is as far as moonpub goes — upload and publish manually on the official channels.weixin.qq.com page yourself",
            ),
            ChannelsHealthStatus::NeedsLogin => (
                "moonpub channels-doctor --headed",
                "scan the WeChat QR code in the visible browser once, then rerun; upload and publish remain a manual step on the official page",
            ),
        };
        Self {
            status,
            profile_mode,
            current_url,
            menus_seen,
            next_command,
            next_step,
        }
    }
}

#[derive(Serialize)]
pub(crate) struct ChannelsHealthJsonPayload<'a> {
    pub command: &'static str,
    pub schema_version: &'static str,
    pub status: &'static str,
    pub profile_mode: &'a str,
    pub current_url: &'a str,
    pub menus_seen: &'a [String],
    pub next_command: &'static str,
    pub next_step: &'static str,
}

pub fn channels_health_text(report: &ChannelsHealthReport) -> String {
    let menus = if report.menus_seen.is_empty() {
        "none".to_owned()
    } else {
        report.menus_seen.join(" / ")
    };
    format!(
        "channels-doctor (read-only diagnostics)\n  status: {}\n  profile_mode: {}\n  current_url: {}\n  menus_seen: {menus}\n  next: {}\n  next_step: {}",
        report.status.as_str(),
        report.profile_mode,
        report.current_url,
        report.next_command,
        report.next_step
    )
}

pub fn channels_health_json(report: &ChannelsHealthReport) -> String {
    crate::protocol::serialize_json(&ChannelsHealthJsonPayload {
        command: "channels-doctor",
        schema_version: "channels-doctor/v1",
        status: report.status.as_str(),
        profile_mode: report.profile_mode,
        current_url: &report.current_url,
        menus_seen: &report.menus_seen,
        next_command: report.next_command,
        next_step: report.next_step,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn menus(names: &[&str]) -> Vec<String> {
        names.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn login_page_is_never_reported_ready_even_with_query_noise() {
        // URL 带 code/token 之类的 query 也必须先被判成 needs_login，
        // 且判据对 query 不敏感——这正是脱敏后仍能正确判定要守的。
        assert_eq!(
            classify_login_state(
                "https://channels.weixin.qq.com/login.html?code=abc",
                &menus(&[])
            ),
            ChannelsHealthStatus::NeedsLogin
        );
    }

    #[test]
    fn platform_path_without_shell_menu_is_not_ready() {
        // 只看 URL 会在「页面还没渲染出菜单」时误判已登录。
        assert_eq!(
            classify_login_state("https://channels.weixin.qq.com/platform/home", &menus(&[])),
            ChannelsHealthStatus::NeedsLogin
        );
    }

    #[test]
    fn platform_path_with_shell_menu_is_ready() {
        assert_eq!(
            classify_login_state(
                "https://channels.weixin.qq.com/platform/post/list?tab=all",
                &menus(&["内容管理", "数据中心"])
            ),
            ChannelsHealthStatus::Ready
        );
    }

    #[test]
    fn root_without_platform_path_is_not_ready() {
        // 落在首页但还没跳进 /platform/：不当成已登录，宁可多扫一次码。
        assert_eq!(
            classify_login_state("https://channels.weixin.qq.com/", &menus(&["内容管理"])),
            ChannelsHealthStatus::NeedsLogin
        );
    }

    #[test]
    fn status_strings_are_stable_wire_values() {
        assert_eq!(ChannelsHealthStatus::Ready.as_str(), "ready");
        assert_eq!(ChannelsHealthStatus::NeedsLogin.as_str(), "needs_login");
    }

    #[test]
    fn json_output_never_carries_credential_fields() {
        // URL 的 query 由 cdp 层 sanitize 后再传进来；这里守住 payload 形状
        // 本身没有 cookie / token / 二维码字段——形状上没有，就不会被误加进去。
        let report = ChannelsHealthReport::from_observation(
            "persistent",
            "https://channels.weixin.qq.com/login.html".into(),
            menus(&[]),
        );
        let json = channels_health_json(&report);
        assert!(json.contains("\"command\":\"channels-doctor\""), "{json}");
        assert!(json.contains("\"status\":\"needs_login\""), "{json}");
        let lower = json.to_ascii_lowercase();
        assert!(!lower.contains("cookie"), "{json}");
        assert!(!lower.contains("token"), "{json}");
        assert!(!lower.contains("qrcode"), "{json}");
    }

    #[test]
    fn text_output_names_the_status_and_manual_boundary() {
        let report = ChannelsHealthReport::from_observation(
            "persistent",
            "https://channels.weixin.qq.com/platform/home".into(),
            menus(&["内容管理"]),
        );
        let text = channels_health_text(&report);
        assert!(text.contains("status: ready"), "{text}");
        assert!(text.contains("read-only"), "{text}");
        assert!(text.contains("manual"), "{text}");
    }

    #[test]
    fn report_inherits_the_same_login_rule() {
        let ready = ChannelsHealthReport::from_observation(
            "persistent",
            "https://channels.weixin.qq.com/platform/home".into(),
            menus(&["内容管理"]),
        );
        assert_eq!(ready.status, ChannelsHealthStatus::Ready);
        assert!(ready.next_step.contains("manual"));

        let needs = ChannelsHealthReport::from_observation(
            "persistent",
            "https://channels.weixin.qq.com/login.html".into(),
            menus(&[]),
        );
        assert_eq!(needs.status, ChannelsHealthStatus::NeedsLogin);
        assert!(needs.next_step.contains("scan"));
    }
}
