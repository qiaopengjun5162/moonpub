//! 回执字段词表纯校验（吸收 weaver/semantic-conventions「词表先行、防改名打挂」形状）。
//!
//! 只借形状，不引依赖、不复制上游代码；上游未逐行核验，不引入 YAML 生成链。
//! 回执类型正本是 `receipt.rs`；本模块只管字段词表与演进兼容，不接读写路径。

pub const KNOWN_TYPES: &[&str] = &["string", "enum", "url", "object", "array"];
pub const KNOWN_STABILITY: &[&str] = &["stable", "experimental", "deprecated"];
/// 回执 stable 必填字段：缺失即不是一份可对账的回执。
pub const REQUIRED_FIELDS: &[&str] = &["platform", "execution", "detail"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldDef {
    pub name: String,
    pub field_type: String,
    pub stability: String,
    pub replaced_by: Option<String>,
}

/// 内置词表：覆盖 `receipt.rs` 现有字段（PublishReceipt + Seal + Honesty）。
pub const RECEIPT_VOCABULARY: &[(&str, &str)] = &[
    ("platform", "string"),
    ("execution", "enum"),
    ("url", "url"),
    ("skipped", "object"),
    ("detail", "string"),
    ("seal", "object"),
    ("proven", "array"),
    ("assumed", "array"),
    ("not_covered", "array"),
];

pub fn builtin_vocabulary() -> Vec<FieldDef> {
    RECEIPT_VOCABULARY
        .iter()
        .map(|(name, field_type)| FieldDef {
            name: (*name).into(),
            field_type: (*field_type).into(),
            stability: "stable".into(),
            replaced_by: None,
        })
        .collect()
}

fn is_snake_case(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        && !name.starts_with('_')
        && !name.ends_with('_')
}

pub fn validate_vocabulary(fields: &[FieldDef], bypass: bool) -> Result<(), Vec<String>> {
    let mut errors: Vec<String> = Vec::new();
    if bypass {
        errors.push("bypass receipt vocabulary is never allowed".into());
    }
    if fields.is_empty() {
        errors.push("empty vocabulary".into());
    }
    for (i, field) in fields.iter().enumerate() {
        if !is_snake_case(&field.name) {
            errors.push(format!("{}: name is not snake_case", field.name));
        }
        if fields[..i].iter().any(|prior| prior.name == field.name) {
            errors.push(format!("{}: duplicate field", field.name));
        }
        if !KNOWN_TYPES.contains(&field.field_type.as_str()) {
            errors.push(format!("{}: unknown type {}", field.name, field.field_type));
        }
        if !KNOWN_STABILITY.contains(&field.stability.as_str()) {
            errors.push(format!(
                "{}: unknown stability {}",
                field.name, field.stability
            ));
        }
        if field.stability == "deprecated" {
            match &field.replaced_by {
                Some(replacement) => {
                    let target = fields.iter().find(|f| &f.name == replacement);
                    match target {
                        Some(target) if target.stability != "deprecated" => {}
                        _ => {
                            errors.push(format!(
                                "{}: replaced_by {replacement} missing or deprecated",
                                field.name
                            ));
                        }
                    }
                }
                None => {
                    errors.push(format!("{}: deprecated without replaced_by", field.name));
                }
            }
        } else if field.replaced_by.is_some() {
            errors.push(format!(
                "{}: replaced_by only allowed when deprecated",
                field.name
            ));
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// 演进兼容：stable 字段不得删除/改 type/降 experimental；
/// 降 deprecated 必须带 replaced_by（由 `validate_vocabulary` 另行机核）。
pub fn validate_evolution(old: &[FieldDef], new: &[FieldDef]) -> Result<(), Vec<String>> {
    let mut errors: Vec<String> = Vec::new();
    for prior in old {
        if prior.stability != "stable" {
            continue;
        }
        match new.iter().find(|field| field.name == prior.name) {
            None => {
                errors.push(format!("{}: stable field removed or renamed", prior.name));
            }
            Some(current) => {
                if current.field_type != prior.field_type {
                    errors.push(format!(
                        "{}: stable field type changed {} -> {}",
                        prior.name, prior.field_type, current.field_type
                    ));
                }
                if current.stability == "experimental" {
                    errors.push(format!(
                        "{}: stable field demoted to experimental",
                        prior.name
                    ));
                }
            }
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// 回执字段集对照：未知字段、缺必填、使用 deprecated 字段都拒绝。
pub fn validate_receipt_fields(
    vocabulary: &[FieldDef],
    present: &[&str],
) -> Result<(), Vec<String>> {
    let mut errors: Vec<String> = Vec::new();
    for name in present {
        match vocabulary.iter().find(|field| field.name == *name) {
            None => {
                errors.push(format!("{name}: unknown receipt field"));
            }
            Some(field) if field.stability == "deprecated" => {
                let replacement = field.replaced_by.as_deref().unwrap_or("?");
                errors.push(format!("{name}: deprecated, use {replacement}"));
            }
            Some(_) => {}
        }
    }
    for required in REQUIRED_FIELDS {
        if !present.contains(required) {
            errors.push(format!("{required}: required receipt field missing"));
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(name: &str, stability: &str) -> FieldDef {
        FieldDef {
            name: name.into(),
            field_type: "string".into(),
            stability: stability.into(),
            replaced_by: None,
        }
    }

    #[test]
    fn builtin_vocabulary_is_valid() {
        assert!(validate_vocabulary(&builtin_vocabulary(), false).is_ok());
    }

    #[test]
    fn bypass_and_empty_rejected() {
        assert!(validate_vocabulary(&builtin_vocabulary(), true).is_err());
        assert!(validate_vocabulary(&[], false).is_err());
    }

    #[test]
    fn bad_name_duplicate_and_unknown_type_rejected() {
        let mut fields = builtin_vocabulary();
        fields.push(field("PlatformName", "stable"));
        fields.push(field("platform", "stable"));
        let mut weird = field("extra", "stable");
        weird.field_type = "blob".into();
        fields.push(weird);
        let errors = validate_vocabulary(&fields, false).unwrap_err();
        assert_eq!(errors.len(), 3);
    }

    #[test]
    fn deprecated_needs_live_replacement() {
        let mut fields = builtin_vocabulary();
        let mut old = field("link", "deprecated");
        fields.push(old.clone());
        assert!(validate_vocabulary(&fields, false).is_err());
        old.replaced_by = Some("url".into());
        fields.pop();
        fields.push(old);
        assert!(validate_vocabulary(&fields, false).is_ok());
    }

    #[test]
    fn replaced_by_without_deprecated_rejected() {
        let mut fields = builtin_vocabulary();
        fields[0].replaced_by = Some("url".into());
        assert!(validate_vocabulary(&fields, false).is_err());
    }

    #[test]
    fn stable_removal_or_rename_rejected() {
        let old = builtin_vocabulary();
        let mut new = builtin_vocabulary();
        new.retain(|field| field.name != "detail");
        new.push(field("summary", "stable"));
        assert!(validate_evolution(&old, &new).is_err());
    }

    #[test]
    fn stable_type_change_and_demotion_rejected() {
        let old = builtin_vocabulary();
        let mut new = builtin_vocabulary();
        new[1].field_type = "string".into();
        new[2].stability = "experimental".into();
        let errors = validate_evolution(&old, &new).unwrap_err();
        assert_eq!(errors.len(), 2);
    }

    #[test]
    fn adding_field_and_deprecating_stable_allowed() {
        let old = builtin_vocabulary();
        let mut new = builtin_vocabulary();
        new.push(field("metrics_ref", "experimental"));
        new[2].stability = "deprecated".into();
        new[2].replaced_by = Some("detail".into());
        assert!(validate_evolution(&old, &new).is_ok());
        assert!(validate_vocabulary(&new, false).is_ok());
    }

    #[test]
    fn experimental_removal_allowed() {
        let mut old = builtin_vocabulary();
        old.push(field("draft_hint", "experimental"));
        let new = builtin_vocabulary();
        assert!(validate_evolution(&old, &new).is_ok());
    }

    #[test]
    fn receipt_fields_unknown_missing_deprecated_rejected() {
        let mut vocabulary = builtin_vocabulary();
        let mut old = field("link", "deprecated");
        old.replaced_by = Some("url".into());
        vocabulary.push(old);
        let good = ["platform", "execution", "detail", "url"];
        assert!(validate_receipt_fields(&vocabulary, &good).is_ok());
        let missing = ["platform", "execution"];
        assert!(validate_receipt_fields(&vocabulary, &missing).is_err());
        let typo = ["platform", "execution", "detail", "platfrom"];
        assert!(validate_receipt_fields(&vocabulary, &typo).is_err());
        let deprecated = ["platform", "execution", "detail", "link"];
        assert!(validate_receipt_fields(&vocabulary, &deprecated).is_err());
    }
}
