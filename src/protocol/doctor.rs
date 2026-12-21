use super::schema::{SchemaId, version};
use super::serialize_json;
use crate::cdp::{WechatHealthReport, WechatHealthStatus};
use crate::config::ChannelResolution;
use crate::wechat_whitelist::WhitelistView;
use serde::Serialize;
use std::path::PathBuf;
pub(crate) struct DoctorReport {
    pub moonpub_version: &'static str,
    pub articles_root: PathBuf,
    pub config_status: &'static str,
    pub capabilities_summary: Vec<&'static str>,
    pub wechat_auth: String,
    pub ai_status: String,
    pub warnings: Vec<String>,
    pub next_step: &'static str,
    pub next_command: String,
    pub wechat_channels: Vec<ChannelResolution>,
    pub whitelist: WhitelistView,
}

#[derive(Serialize)]
struct DoctorJsonPayload<'a> {
    command: &'static str,
    schema_version: &'static str,
    moonpub_version: &'a str,
    articles_root: String,
    config_status: &'a str,
    capabilities_summary: &'a [&'static str],
    wechat_auth: &'a str,
    ai_status: &'a str,
    warnings: &'a [String],
    next_step: &'a str,
    next_command: &'a str,
    wechat_channels: &'a [ChannelResolution],
    whitelist: &'a WhitelistView,
}

#[derive(Serialize)]
struct WechatHealthJsonPayload<'a> {
    command: &'static str,
    schema_version: &'static str,
    status: &'static str,
    profile_mode: &'a str,
    session_file: Option<String>,
    session_file_exists: bool,
    current_url: &'a str,
    next_command: &'a str,
    next_step: &'a str,
    session_source: &'static str,
    whitelist: &'a WhitelistView,
}

pub(crate) fn doctor_text(report: &DoctorReport) -> String {
    // 首次运行时 3 条警告一起出现，用 `; ` 连成一行会糊成一句读不动的长句，
    // 所以逐条成行并带条数；空列表仍压成 `warnings: none` 一行，不额外占行。
    let warnings = if report.warnings.is_empty() {
        "  warnings: none".to_owned()
    } else {
        let mut block = format!("  warnings ({}):", report.warnings.len());
        for warning in &report.warnings {
            block.push_str("\n    - ");
            block.push_str(warning);
        }
        block
    };
    let base = format!(
        "doctor\n  moonpub_version: {}\n  articles_root: {}\n  config_status: {}\n  capabilities: {}\n  wechat_auth: {}\n  ai_status: {}\n{}\n  next: {}\n  next_step: {}",
        report.moonpub_version,
        report.articles_root.display(),
        report.config_status,
        report.capabilities_summary.join(" / "),
        report.wechat_auth,
        report.ai_status,
        warnings,
        report.next_command,
        report.next_step
    );
    format!(
        "{base}\n  白名单：{}\n  通道：\n{}",
        whitelist_text(&report.whitelist),
        wechat_channels_text(&report.wechat_channels)
    )
}

/// 白名单视图的人读摘要（doctor 与 wechat-health 共用）。
pub(crate) fn whitelist_text(view: &WhitelistView) -> String {
    if !view.state_readable {
        let reason = view.unreadable_reason.as_deref().unwrap_or("未知原因");
        return format!(
            "状态不可读（{reason}）；不视为已解除；路径 {}",
            view.state_path
        );
    }
    let mut parts = vec![
        if view.whitelist_blocked {
            "阻塞"
        } else {
            "未阻塞"
        }
        .to_owned(),
    ];
    if let Some(ip) = view.current_ip.as_deref() {
        parts.push(format!("当前出口 IP {ip}"));
    }
    if let Some(ip) = view.previous_ip.as_deref() {
        parts.push(format!("上次出口 IP {ip}"));
    }
    if let Some(code) = view.last_errcode {
        parts.push(format!("最近错误码 {code}"));
    }
    if let Some(at) = view.last_observed_at {
        parts.push(format!("最近观测 {at}"));
    }
    if let Some(at) = view.last_success_at {
        parts.push(format!("最近成功 {at}"));
    }
    if let Some(command) = view.last_command.as_deref() {
        parts.push(format!("最近命令 {command}"));
    }
    if let Some(at) = view.user_marked_added_at {
        parts.push(format!("已标记加白 {at}"));
    }
    if let Some(ip) = view.expected_egress_ip.as_deref() {
        parts.push(format!("期望出口 IP {ip}"));
    }
    if let Some(drift) = view.drift_detected {
        parts.push(format!("出口漂移 {}", if drift { "是" } else { "否" }));
    }
    parts.push(format!("状态可读；路径 {}", view.state_path));
    parts.join("；")
}

fn wechat_channels_text(channels: &[ChannelResolution]) -> String {
    if channels.is_empty() {
        return "    （无）".to_owned();
    }
    channels
        .iter()
        .map(|res| {
            let env = res
                .env_override
                .as_deref()
                .map(|value| format!("；env 覆盖 {value}"))
                .unwrap_or_default();
            let cookie = if res.cookie_supported {
                "支持"
            } else {
                "不支持"
            };
            format!(
                "    {}: {}（配置 {}；cookie {cookie}{env}）",
                res.command,
                res.resolved_channel.as_str(),
                res.configured_auth_method
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub(crate) fn doctor_json(report: &DoctorReport) -> String {
    serialize_json(&DoctorJsonPayload {
        command: "doctor",
        schema_version: version(SchemaId::Doctor),
        moonpub_version: report.moonpub_version,
        articles_root: report.articles_root.display().to_string(),
        config_status: report.config_status,
        capabilities_summary: &report.capabilities_summary,
        wechat_auth: &report.wechat_auth,
        ai_status: &report.ai_status,
        warnings: &report.warnings,
        next_step: report.next_step,
        next_command: &report.next_command,
        wechat_channels: &report.wechat_channels,
        whitelist: &report.whitelist,
    })
}

fn wechat_health_status_label(status: &WechatHealthStatus) -> &'static str {
    match status {
        WechatHealthStatus::Ready => "ready",
        WechatHealthStatus::NeedsLogin => "needs_login",
        WechatHealthStatus::Unknown => "unknown",
    }
}

pub(crate) fn wechat_health_text(report: &WechatHealthReport, whitelist: &WhitelistView) -> String {
    let status = wechat_health_status_label(&report.status);
    let session_file = report
        .session_file
        .as_ref()
        .map(|path| path.display().to_string())
        .unwrap_or_else(|| "<temporary profile>".to_owned());
    format!(
        "wechat browser automation health\n  status: {status}\n  profile_mode: {}\n  session_file: {session_file}\n  session_file_exists: {}\n  current_url: {}\n  next: {}\n  next_step: {}\n  白名单：{}\n  session_source: {}",
        report.profile_mode,
        report.session_file_exists,
        report.current_url,
        report.next_command,
        report.next_step,
        whitelist_text(whitelist),
        report.session_source.as_str()
    )
}

pub(crate) fn wechat_health_json(report: &WechatHealthReport, whitelist: &WhitelistView) -> String {
    let status = wechat_health_status_label(&report.status);
    serialize_json(&WechatHealthJsonPayload {
        command: "wechat-health",
        schema_version: version(SchemaId::WechatHealth),
        status,
        profile_mode: report.profile_mode,
        session_file: report
            .session_file
            .as_ref()
            .map(|path| path.display().to_string()),
        session_file_exists: report.session_file_exists,
        current_url: &report.current_url,
        next_command: report.next_command,
        next_step: report.next_step,
        session_source: report.session_source.as_str(),
        whitelist,
    })
}

#[cfg(test)]
mod tests {

    use super::*;
    use crate::cdp::{WechatHealthReport, WechatHealthStatus};

    fn whitelist_fixture() -> WhitelistView {
        WhitelistView {
            whitelist_blocked: true,
            current_ip: Some("1.2.3.4".to_owned()),
            last_errcode: Some(40164),
            last_command: Some("wechat-image".to_owned()),
            expected_egress_ip: Some("5.6.7.8".to_owned()),
            drift_detected: Some(true),
            ..WhitelistView::default()
        }
    }

    fn report_with_warnings(warnings: Vec<String>) -> DoctorReport {
        DoctorReport {
            moonpub_version: "0.4.12",
            articles_root: PathBuf::from("/tmp/ws"),
            config_status: "found",
            capabilities_summary: vec!["local preview"],
            wechat_auth: "appsecret (WECHAT_APPID + WECHAT_SECRET ready)".to_owned(),
            ai_status: "deepseek + deepseek-chat (key from DEEPSEEK_API_KEY)".to_owned(),
            warnings,
            next_step: "next step",
            next_command: "moonpub workspace --json".to_owned(),
            wechat_channels: Vec::new(),
            whitelist: WhitelistView::default(),
        }
    }

    #[test]
    fn doctor_text_lists_each_warning_on_its_own_line() {
        let report = report_with_warnings(vec![
            "moonpub.toml not found at /tmp/ws/moonpub.toml".to_owned(),
            "Articles/ directory not found; no articles yet".to_owned(),
        ]);

        let output = super::doctor_text(&report);

        assert!(output.contains("warnings (2):"), "{output}");
        assert!(
            output.contains("\n    - moonpub.toml not found at /tmp/ws/moonpub.toml"),
            "{output}"
        );
        assert!(
            output.contains("\n    - Articles/ directory not found; no articles yet"),
            "{output}"
        );
        // 逐条成行的意义就在于不再把多条警告糊成一行分号长句。
        assert_eq!(output.matches("\n    - ").count(), 2, "{output}");
        assert!(!output.contains("; Articles/"), "{output}");
    }

    #[test]
    fn doctor_text_collapses_empty_warnings_to_none() {
        let output = super::doctor_text(&report_with_warnings(Vec::new()));

        assert!(output.contains("  warnings: none"), "{output}");
        assert!(!output.contains("warnings ("), "{output}");
    }

    #[test]
    fn doctor_text_reports_the_wechat_credential_path() {
        // `push` 失败时错误对象的 next_step 就是 `moonpub doctor`；这一行是
        // 用户被送到 doctor 之后唯一能回答「我到底缺什么」的地方。
        let output = super::doctor_text(&report_with_warnings(Vec::new()));

        assert!(
            output.contains("  wechat_auth: appsecret (WECHAT_APPID + WECHAT_SECRET ready)"),
            "{output}"
        );
    }

    #[test]
    fn doctor_json_carries_wechat_auth_as_a_plain_string() -> Result<(), Box<dyn std::error::Error>>
    {
        let payload: serde_json::Value =
            serde_json::from_str(&super::doctor_json(&report_with_warnings(Vec::new())))?;

        assert_eq!(
            payload["wechat_auth"],
            "appsecret (WECHAT_APPID + WECHAT_SECRET ready)"
        );

        Ok(())
    }

    /// 两个「provider 不支持」错误码的 `next_step` 都是 `moonpub doctor`，这一行
    /// 就是被送到这儿之后唯一能看清「当前 provider 是谁、key 从哪来」的地方。
    #[test]
    fn doctor_text_reports_the_ai_channel() {
        let output = super::doctor_text(&report_with_warnings(Vec::new()));

        assert!(
            output.contains("  ai_status: deepseek + deepseek-chat (key from DEEPSEEK_API_KEY)"),
            "{output}"
        );
    }

    #[test]
    fn doctor_json_carries_ai_status_as_a_plain_string() -> Result<(), Box<dyn std::error::Error>> {
        let payload: serde_json::Value =
            serde_json::from_str(&super::doctor_json(&report_with_warnings(Vec::new())))?;

        assert_eq!(
            payload["ai_status"],
            "deepseek + deepseek-chat (key from DEEPSEEK_API_KEY)"
        );

        Ok(())
    }

    #[test]
    fn wechat_health_text_reports_next_command() {
        let report = WechatHealthReport {
            status: WechatHealthStatus::NeedsLogin,
            profile_mode: "persistent",
            session_file: Some(PathBuf::from("/tmp/session.json")),
            session_file_exists: false,
            current_url: "https://mp.weixin.qq.com/".to_owned(),
            next_command: "moonpub login",
            next_step: "scan the WeChat QR code once, then rerun wechat-health or configure",
            session_source: crate::cdp::SessionSource::Browser,
        };

        let output = super::wechat_health_text(&report, &WhitelistView::default());

        assert!(output.contains("status: needs_login"));
        assert!(output.contains("session_file: /tmp/session.json"));
        assert!(output.contains("next: moonpub login"));
    }

    #[test]
    fn wechat_health_json_reports_ready_status() {
        let report = WechatHealthReport {
            status: WechatHealthStatus::Ready,
            profile_mode: "persistent",
            session_file: Some(PathBuf::from("/tmp/session.json")),
            session_file_exists: true,
            current_url: "https://mp.weixin.qq.com/cgi-bin/home".to_owned(),
            next_command: "moonpub configure --headed",
            next_step: "browser automation login is reusable",
            session_source: crate::cdp::SessionSource::Browser,
        };

        let output = super::wechat_health_json(&report, &WhitelistView::default());

        assert!(output.contains(r#""command":"wechat-health""#));
        assert!(output.contains(r#""schema_version":"wechat-health/v1""#));
        assert!(output.contains(r#""status":"ready""#));
        assert!(output.contains(r#""session_file":"/tmp/session.json""#));
        assert!(output.contains(r#""next_command":"moonpub configure --headed""#));
    }

    #[test]
    fn doctor_json_declares_its_schema_version() {
        let report = report_with_warnings(vec![
            "moonpub.toml not found at /tmp/ws/moonpub.toml".to_owned(),
        ]);

        let output = super::doctor_json(&report);

        assert!(output.contains(r#""command":"doctor""#));
        assert!(output.contains(r#""schema_version":"doctor/v1""#));
        assert!(output.contains(r#""moonpub_version":"0.4.12""#));
    }

    #[test]
    fn wechat_health_json_keeps_missing_session_as_null() -> Result<(), Box<dyn std::error::Error>>
    {
        let report = WechatHealthReport {
            status: WechatHealthStatus::NeedsLogin,
            profile_mode: "temporary",
            session_file: None,
            session_file_exists: false,
            current_url: "about:blank".to_owned(),
            next_command: "moonpub login",
            next_step: "scan once",
            session_source: crate::cdp::SessionSource::Browser,
        };

        let payload: serde_json::Value = serde_json::from_str(&super::wechat_health_json(
            &report,
            &WhitelistView::default(),
        ))?;

        assert_eq!(payload["command"], "wechat-health");
        assert_eq!(payload["status"], "needs_login");
        assert!(payload["session_file"].is_null());
        assert_eq!(payload["session_source"], "browser");
        assert_eq!(payload["whitelist"]["state_readable"], true);

        Ok(())
    }

    #[test]
    fn doctor_json_adds_channels_and_whitelist_without_changing_existing_fields()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut report = report_with_warnings(Vec::new());
        report.wechat_channels = vec![
            crate::config::resolve_channel(&crate::config::Config::default(), None, "push"),
            crate::config::resolve_channel(
                &crate::config::Config {
                    wechat_auth_method: Some("cookie".to_owned()),
                    ..crate::config::Config::default()
                },
                Some("appsecret"),
                "wechat-image",
            ),
        ];
        report.whitelist = whitelist_fixture();

        let payload: serde_json::Value = serde_json::from_str(&super::doctor_json(&report))?;

        assert_eq!(payload["command"], "doctor");
        assert_eq!(payload["schema_version"], "doctor/v1");
        assert_eq!(payload["wechat_auth"], report.wechat_auth);
        assert_eq!(payload["ai_status"], report.ai_status);
        assert_eq!(payload["warnings"], serde_json::json!([]));
        assert_eq!(payload["next_command"], "moonpub workspace --json");

        let channels = payload["wechat_channels"]
            .as_array()
            .expect("channels array");
        assert_eq!(channels.len(), 2);
        assert_eq!(channels[0]["command"], "push");
        assert_eq!(channels[0]["configured_auth_method"], "appsecret");
        assert_eq!(channels[0]["resolved_channel"], "appsecret");
        assert_eq!(channels[0]["cookie_supported"], true);
        assert!(channels[0].get("env_override").is_none());
        assert_eq!(channels[1]["command"], "wechat-image");
        assert_eq!(channels[1]["configured_auth_method"], "cookie");
        assert_eq!(channels[1]["env_override"], "appsecret");
        assert_eq!(channels[1]["resolved_channel"], "appsecret");
        assert_eq!(channels[1]["cookie_supported"], false);

        let whitelist = &payload["whitelist"];
        assert_eq!(whitelist["schema_version"], "wechat-whitelist-state/v1");
        assert_eq!(whitelist["state_readable"], true);
        assert_eq!(whitelist["whitelist_blocked"], true);
        assert_eq!(whitelist["current_ip"], "1.2.3.4");
        assert_eq!(whitelist["last_errcode"], 40164);
        assert_eq!(whitelist["last_command"], "wechat-image");
        assert_eq!(whitelist["expected_egress_ip"], "5.6.7.8");
        assert_eq!(whitelist["drift_detected"], true);

        Ok(())
    }

    #[test]
    fn doctor_reports_unreadable_state_without_fabricating_ip()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut report = report_with_warnings(Vec::new());
        report.whitelist = WhitelistView {
            state_readable: false,
            whitelist_blocked: true,
            unreadable_reason: Some("JSON 解析失败".to_owned()),
            ..WhitelistView::default()
        };

        let payload: serde_json::Value = serde_json::from_str(&super::doctor_json(&report))?;
        let whitelist = &payload["whitelist"];
        assert_eq!(whitelist["state_readable"], false);
        assert_eq!(whitelist["whitelist_blocked"], true);
        assert_eq!(whitelist["unreadable_reason"], "JSON 解析失败");
        assert!(
            whitelist.get("current_ip").is_none(),
            "unreadable state must not fabricate an IP: {whitelist}"
        );

        let text = super::doctor_text(&report);
        assert!(
            text.contains("白名单：状态不可读（JSON 解析失败）；不视为已解除"),
            "{text}"
        );
        Ok(())
    }
}
