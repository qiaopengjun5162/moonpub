//! 平台 doctor：只报缺项，永不打印已有凭据。
use std::collections::BTreeSet;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DoctorOutcome {
    Ready,
    MissingSettings(Vec<String>),
    DestinationNotRegistered,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DoctorError {
    UnknownPlatform,
    DuplicateSetting(String),
    EmptySettingName,
    ReportLeaksValue(String),
    BypassRefused,
}

pub struct Destination {
    pub platform: &'static str,
    pub registered: bool,
    pub required: &'static [&'static str],
    pub present: BTreeSet<String>,
}

pub fn diagnose(dest: &Destination, known: &[&str]) -> Result<DoctorOutcome, DoctorError> {
    if !known.contains(&dest.platform) {
        return Err(DoctorError::UnknownPlatform);
    }
    let mut seen = BTreeSet::new();
    for name in dest.required {
        if name.trim().is_empty() {
            return Err(DoctorError::EmptySettingName);
        }
        if !seen.insert(*name) {
            return Err(DoctorError::DuplicateSetting((*name).to_string()));
        }
    }
    if !dest.registered {
        return Ok(DoctorOutcome::DestinationNotRegistered);
    }
    let missing: Vec<String> = dest
        .required
        .iter()
        .filter(|name| !dest.present.contains(**name))
        .map(|name| (*name).to_string())
        .collect();
    if missing.is_empty() {
        Ok(DoctorOutcome::Ready)
    } else {
        Ok(DoctorOutcome::MissingSettings(missing))
    }
}

/// 报告文本不得包含任何已有凭据值。
pub fn check_report(report: &str, present_values: &[&str]) -> Result<(), DoctorError> {
    for value in present_values {
        if !value.is_empty() && report.contains(value) {
            return Err(DoctorError::ReportLeaksValue(
                "report contains a present credential value".to_string(),
            ));
        }
    }
    Ok(())
}

pub fn publish_gate(outcome: &DoctorOutcome, bypass: bool) -> Result<(), DoctorError> {
    if bypass {
        return Err(DoctorError::BypassRefused);
    }
    match outcome {
        DoctorOutcome::Ready => Ok(()),
        _ => Err(DoctorError::BypassRefused),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dest(present: &[&str]) -> Destination {
        Destination {
            platform: "wechat",
            registered: true,
            required: &["app_id", "app_secret"],
            present: present.iter().map(|s| s.to_string()).collect(),
        }
    }

    #[test]
    fn ready_when_all_present() {
        assert_eq!(
            diagnose(&dest(&["app_id", "app_secret"]), &["wechat"]),
            Ok(DoctorOutcome::Ready)
        );
    }

    #[test]
    fn missing_named_only() {
        assert_eq!(
            diagnose(&dest(&["app_id"]), &["wechat"]),
            Ok(DoctorOutcome::MissingSettings(vec!["app_secret".into()]))
        );
    }

    #[test]
    fn unregistered_is_distinct() {
        let mut d = dest(&[]);
        d.registered = false;
        assert_eq!(
            diagnose(&d, &["wechat"]),
            Ok(DoctorOutcome::DestinationNotRegistered)
        );
    }

    #[test]
    fn report_leak_refused() {
        assert!(check_report("app_secret=sekret", &["sekret"]).is_err());
        assert!(check_report("missing: app_secret", &["sekret"]).is_ok());
    }

    #[test]
    fn unknown_platform_refused() {
        assert_eq!(
            diagnose(&dest(&[]), &["douyin"]),
            Err(DoctorError::UnknownPlatform)
        );
    }

    #[test]
    fn duplicate_and_empty_refused() {
        let mut d = dest(&[]);
        d.required = &["app_id", "app_id"];
        assert!(matches!(
            diagnose(&d, &["wechat"]),
            Err(DoctorError::DuplicateSetting(_))
        ));
        d.required = &[""];
        assert_eq!(
            diagnose(&d, &["wechat"]),
            Err(DoctorError::EmptySettingName)
        );
    }

    #[test]
    fn bypass_and_not_ready_refused() {
        assert!(publish_gate(&DoctorOutcome::Ready, true).is_err());
        assert!(
            publish_gate(&DoctorOutcome::MissingSettings(vec!["x".into()]), false).is_err()
        );
        assert!(publish_gate(&DoctorOutcome::Ready, false).is_ok());
    }
}
