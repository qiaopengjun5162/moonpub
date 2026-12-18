use super::schema::{SchemaId, version};
use super::serialize_json;
use crate::cdp::{WechatHealthReport, WechatHealthStatus};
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
    format!(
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
    )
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
    })
}

pub(crate) fn wechat_health_text(report: &WechatHealthReport) -> String {
    let status = match report.status {
        WechatHealthStatus::Ready => "ready",
        WechatHealthStatus::NeedsLogin => "needs_login",
    };
    let session_file = report
        .session_file
        .as_ref()
        .map(|path| path.display().to_string())
        .unwrap_or_else(|| "<temporary profile>".to_owned());
    format!(
        "wechat browser automation health\n  status: {status}\n  profile_mode: {}\n  session_file: {session_file}\n  session_file_exists: {}\n  current_url: {}\n  next: {}\n  next_step: {}",
        report.profile_mode,
        report.session_file_exists,
        report.current_url,
        report.next_command,
        report.next_step
    )
}

pub(crate) fn wechat_health_json(report: &WechatHealthReport) -> String {
    let status = match report.status {
        WechatHealthStatus::Ready => "ready",
        WechatHealthStatus::NeedsLogin => "needs_login",
    };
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
    })
}

#[cfg(test)]
mod tests {

    use super::*;
    use crate::cdp::{WechatHealthReport, WechatHealthStatus};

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
        };

        let output = super::wechat_health_text(&report);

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
        };

        let output = super::wechat_health_json(&report);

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
        };

        let payload: serde_json::Value = serde_json::from_str(&super::wechat_health_json(&report))?;

        assert_eq!(payload["command"], "wechat-health");
        assert_eq!(payload["status"], "needs_login");
        assert!(payload["session_file"].is_null());

        Ok(())
    }
}
