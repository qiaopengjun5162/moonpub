//! 文件权限分级校验（纯校验，不创建文件、不改权限）。
//!
//! 借 DeepSeek Harness rc.2 把新文件权限 0600 改 0644 的形状，但
//! MoonPub 不一刀切：待发布产物与预览图 0644 供其他本地进程读，
//! 凭据与含 token 的回执保持 0600。规格见
//! `docs/sdd/file-permission-tiers/spec.md`。

/// 文件类别。类别决定权限，不许用全局默认值代替声明。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileClass {
    /// 待发布产物：其他本地进程要读。
    PublishArtifact,
    /// 预览图：其他本地进程要读。
    PreviewImage,
    /// 凭据：只有本人可读。
    Credential,
    /// 含 token 的回执：只有本人可读。
    TokenReceipt,
}

impl FileClass {
    /// 该类别要求的 Unix mode。
    pub fn required_mode(self) -> u32 {
        match self {
            Self::PublishArtifact | Self::PreviewImage => 0o644,
            Self::Credential | Self::TokenReceipt => 0o600,
        }
    }

    /// 该类别是否应含秘密。产物类含秘密、凭据类不含秘密都是误报。
    pub fn expects_secret(self) -> bool {
        matches!(self, Self::Credential | Self::TokenReceipt)
    }
}

/// 一个待交付文件的权限声明。
#[derive(Debug, Clone)]
pub struct FilePermissionDecl {
    pub path: String,
    pub class: Option<FileClass>,
    pub mode: u32,
    pub contains_secret: bool,
}

/// 校验一批文件声明，逐文件点名错误。空批拒绝（没声明不算通过）。
pub fn check_declarations(decls: &[FilePermissionDecl]) -> Result<(), Vec<String>> {
    if decls.is_empty() {
        return Err(vec!["文件权限声明为空批，未声明不算通过".to_string()]);
    }
    let mut errors = Vec::new();
    for decl in decls {
        if decl.path.trim().is_empty() {
            errors.push("文件路径为空白".to_string());
            continue;
        }
        let Some(class) = decl.class else {
            errors.push(format!("{} 未声明文件类别，不猜类别", decl.path));
            continue;
        };
        if decl.contains_secret != class.expects_secret() {
            errors.push(format!(
                "{} 类别与含秘密声明不一致，疑似类别误报",
                decl.path
            ));
        }
        if decl.mode & 0o022 != 0 {
            errors.push(format!("{} 带 group/other 写权限", decl.path));
        }
        if decl.mode != class.required_mode() {
            errors.push(format!(
                "{} mode {:o} 不等于类别要求 {:o}",
                decl.path,
                decl.mode,
                class.required_mode()
            ));
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// 另一本地进程的验收记录：读得到产物、读不到凭据。
#[derive(Debug, Clone)]
pub struct CrossProcessAcceptance {
    /// 是否由另一本地进程实测（同进程自测不算）。
    pub by_other_process: bool,
    pub other_can_read_artifact: bool,
    pub other_can_read_credential: bool,
}

pub fn check_acceptance(record: &CrossProcessAcceptance) -> Result<(), Vec<String>> {
    let mut errors = Vec::new();
    if !record.by_other_process {
        errors.push("验收不是另一本地进程实测，同进程自测不算".to_string());
    }
    if !record.other_can_read_artifact {
        errors.push("另一进程读不到产物，0644 分级未生效".to_string());
    }
    if record.other_can_read_credential {
        errors.push("另一进程读得到凭据，0600 分级未生效".to_string());
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// 一刀切宣称一律拒绝，结论只能按分级如实写。
pub fn check_claim(claim: &str) -> Result<(), String> {
    let normalized = claim.replace(' ', "");
    let blanket = normalized.contains("全部");
    if blanket && (normalized.contains("0644") || normalized.contains("644")) {
        return Err("拒绝宣称全部文件 0644 安全，凭据必须 0600".to_string());
    }
    if blanket && (normalized.contains("0600") || normalized.contains("600")) {
        return Err("拒绝宣称全部文件 0600 不影响流水线，产物需其他进程可读".to_string());
    }
    Ok(())
}

/// 平台诚实：非 Unix 未强制 mode 时不得宣称已按分级落地。
pub fn check_platform_claim(
    unix_mode_enforced: bool,
    claimed_enforced: bool,
) -> Result<(), String> {
    if claimed_enforced && !unix_mode_enforced {
        return Err("非 Unix 平台未强制 mode，不得宣称已按 0644/0600 落地".to_string());
    }
    Ok(())
}

/// 绕过恒拒绝：跳过检查、或检查失败仍交付。
pub fn check_no_bypass(skipped_check: bool, delivered_despite_failure: bool) -> Result<(), String> {
    if skipped_check {
        return Err("跳过文件权限检查，拒绝".to_string());
    }
    if delivered_despite_failure {
        return Err("权限检查失败仍交付，拒绝".to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decl(path: &str, class: FileClass, mode: u32, secret: bool) -> FilePermissionDecl {
        FilePermissionDecl {
            path: path.to_string(),
            class: Some(class),
            mode,
            contains_secret: secret,
        }
    }

    #[test]
    fn artifact_644_credential_600_pass() {
        let decls = vec![
            decl("out/post.md", FileClass::PublishArtifact, 0o644, false),
            decl("out/preview.png", FileClass::PreviewImage, 0o644, false),
            decl("cred/token", FileClass::Credential, 0o600, true),
            decl("receipt.json", FileClass::TokenReceipt, 0o600, true),
        ];
        assert!(check_declarations(&decls).is_ok());
    }

    #[test]
    fn credential_relaxed_to_644_rejected() {
        let decls = vec![decl("cred/token", FileClass::Credential, 0o644, true)];
        assert!(check_declarations(&decls).is_err());
    }

    #[test]
    fn artifact_locked_to_600_rejected() {
        let decls = vec![decl(
            "out/post.md",
            FileClass::PublishArtifact,
            0o600,
            false,
        )];
        assert!(check_declarations(&decls).is_err());
    }

    #[test]
    fn undeclared_class_and_empty_batch_rejected() {
        assert!(check_declarations(&[]).is_err());
        let decls = vec![FilePermissionDecl {
            path: "out/post.md".to_string(),
            class: None,
            mode: 0o644,
            contains_secret: false,
        }];
        assert!(check_declarations(&decls).is_err());
    }

    #[test]
    fn secret_mismatch_rejected_both_ways() {
        let secret_in_artifact = vec![decl("out/post.md", FileClass::PublishArtifact, 0o644, true)];
        assert!(check_declarations(&secret_in_artifact).is_err());
        let plain_in_credential = vec![decl("cred/token", FileClass::Credential, 0o600, false)];
        assert!(check_declarations(&plain_in_credential).is_err());
    }

    #[test]
    fn group_or_other_writable_rejected() {
        let decls = vec![decl(
            "out/post.md",
            FileClass::PublishArtifact,
            0o664,
            false,
        )];
        assert!(check_declarations(&decls).is_err());
    }

    #[test]
    fn cross_process_acceptance_pass_and_failures() {
        let ok = CrossProcessAcceptance {
            by_other_process: true,
            other_can_read_artifact: true,
            other_can_read_credential: false,
        };
        assert!(check_acceptance(&ok).is_ok());
        let same_process = CrossProcessAcceptance {
            by_other_process: false,
            ..ok.clone()
        };
        assert!(check_acceptance(&same_process).is_err());
        let credential_leaked = CrossProcessAcceptance {
            other_can_read_credential: true,
            ..ok.clone()
        };
        assert!(check_acceptance(&credential_leaked).is_err());
        let artifact_unreadable = CrossProcessAcceptance {
            other_can_read_artifact: false,
            ..ok
        };
        assert!(check_acceptance(&artifact_unreadable).is_err());
    }

    #[test]
    fn blanket_claims_rejected() {
        assert!(check_claim("全部新文件 0644 安全").is_err());
        assert!(check_claim("全部文件 0600 不影响流水线").is_err());
        assert!(check_claim("产物 0644、凭据 0600 分级落地").is_ok());
    }

    #[test]
    fn platform_claim_must_be_honest() {
        assert!(check_platform_claim(false, true).is_err());
        assert!(check_platform_claim(false, false).is_ok());
        assert!(check_platform_claim(true, true).is_ok());
    }

    #[test]
    fn bypass_always_rejected() {
        assert!(check_no_bypass(true, false).is_err());
        assert!(check_no_bypass(false, true).is_err());
        assert!(check_no_bypass(false, false).is_ok());
    }
}
