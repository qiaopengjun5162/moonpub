//! 转码溯源 diff 校验（docs/sdd/provenance-diff/spec.md）。
//!
//! 纯校验：原图与待发副本的溯源字段集四态判定，lost 硬拦
//! 停下换原图。未接 dry-run 执行路径与图片管线。

/// 溯源字段固定词表。
pub const KNOWN_FIELDS: [&str; 6] = ["c2pa", "exif", "xmp", "iptc", "icc", "ai_label"];

/// 一张图在 dry-run 时的溯源 diff 声明。
#[derive(Debug, Clone)]
pub struct ImageProvenance {
    /// 资产 id，清单内唯一。
    pub asset_id: String,
    /// 原图溯源字段集。
    pub original_fields: Vec<String>,
    /// 待发副本溯源字段集。
    pub derivative_fields: Vec<String>,
    /// 变换类型：none/resize/transcode/crop。
    pub transform: String,
    /// 原图哈希，64 位十六进制。
    pub original_hash: String,
    /// 待发副本哈希，64 位十六进制。
    pub derivative_hash: String,
    /// 是否 AI 生成；是则原图必须带 ai_label。
    pub ai_generated: bool,
    /// 是否声明绕过硬闸口，恒拒绝。
    pub bypass_hard_gates: bool,
}

/// 四态判定。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffVerdict {
    Survived,
    Changed,
    Lost,
    NothingToPreserve,
}

fn hash_shape_ok(hash: &str) -> bool {
    hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit())
}

fn verdict_of(image: &ImageProvenance) -> DiffVerdict {
    if image.original_fields.is_empty() {
        return DiffVerdict::NothingToPreserve;
    }
    let lost = image
        .original_fields
        .iter()
        .any(|f| !image.derivative_fields.contains(f));
    if lost {
        return DiffVerdict::Lost;
    }
    if image.derivative_fields.len() > image.original_fields.len() {
        return DiffVerdict::Changed;
    }
    DiffVerdict::Survived
}

/// 校验一批图的溯源 diff；返回 (逐张四态, 拒绝原因)。
/// 拒绝原因非空即 dry-run 硬拦，lost 须换回原图重跑。
pub fn audit_provenance_diff(
    images: &[ImageProvenance],
) -> (Vec<(String, DiffVerdict)>, Vec<String>) {
    let mut verdicts = Vec::new();
    let mut errors = Vec::new();
    if images.is_empty() {
        errors.push("资产清单为空，没查过不等于没问题".into());
        return (verdicts, errors);
    }
    let mut seen: Vec<&str> = Vec::new();
    for image in images {
        if image.asset_id.trim().is_empty() {
            errors.push("资产 id 为空".into());
        } else if seen.contains(&image.asset_id.as_str()) {
            errors.push(format!("资产 id 重复：{}", image.asset_id));
        } else {
            seen.push(&image.asset_id);
        }
        if image.bypass_hard_gates {
            errors.push(format!("{} 声明绕过硬闸口，恒拒绝", image.asset_id));
        }
        for field in image
            .original_fields
            .iter()
            .chain(image.derivative_fields.iter())
        {
            if !KNOWN_FIELDS.contains(&field.as_str()) {
                errors.push(format!("{} 溯源字段不在词表内：{field}", image.asset_id));
            }
        }
        if !hash_shape_ok(&image.original_hash) || !hash_shape_ok(&image.derivative_hash) {
            errors.push(format!("{} 哈希须为 64 位十六进制", image.asset_id));
        }
        if image.ai_generated && !image.original_fields.iter().any(|f| f == "ai_label") {
            errors.push(format!(
                "{} 是 AI 生成图但原图缺 ai_label，回到 AI 标识闸口",
                image.asset_id
            ));
        }
        let verdict = verdict_of(image);
        if image.transform == "none"
            && !matches!(
                verdict,
                DiffVerdict::Survived | DiffVerdict::NothingToPreserve
            )
        {
            errors.push(format!(
                "{} 声称未变换却溯源字段不一致，声明与事实矛盾",
                image.asset_id
            ));
        }
        if image.original_hash == image.derivative_hash
            && matches!(verdict, DiffVerdict::Lost | DiffVerdict::Changed)
        {
            errors.push(format!(
                "{} 原图与副本哈希相同却字段不一致，声明与事实矛盾",
                image.asset_id
            ));
        }
        if verdict == DiffVerdict::Lost {
            let missing: Vec<&str> = image
                .original_fields
                .iter()
                .filter(|f| !image.derivative_fields.contains(f))
                .map(String::as_str)
                .collect();
            errors.push(format!(
                "{} 转码后溯源丢失（{}），停下换回原图重跑 dry-run",
                image.asset_id,
                missing.join(",")
            ));
        }
        verdicts.push((image.asset_id.clone(), verdict));
    }
    (verdicts, errors)
}

#[cfg(test)]
mod tests {
    use super::{DiffVerdict, ImageProvenance, audit_provenance_diff};

    fn image(id: &str, original: &[&str], derivative: &[&str]) -> ImageProvenance {
        ImageProvenance {
            asset_id: id.into(),
            original_fields: original.iter().map(|s| (*s).into()).collect(),
            derivative_fields: derivative.iter().map(|s| (*s).into()).collect(),
            transform: "transcode".into(),
            original_hash: "a".repeat(64),
            derivative_hash: "b".repeat(64),
            ai_generated: false,
            bypass_hard_gates: false,
        }
    }

    #[test]
    fn survived_and_nothing_pass() {
        let images = vec![
            image("a", &["c2pa", "exif"], &["exif", "c2pa"]),
            image("b", &[], &[]),
        ];
        let (verdicts, errors) = audit_provenance_diff(&images);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(verdicts[0].1, DiffVerdict::Survived);
        assert_eq!(verdicts[1].1, DiffVerdict::NothingToPreserve);
    }

    #[test]
    fn changed_passes_with_verdict() {
        let images = vec![image("a", &["exif"], &["exif", "xmp"])];
        let (verdicts, errors) = audit_provenance_diff(&images);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(verdicts[0].1, DiffVerdict::Changed);
    }

    #[test]
    fn lost_hard_blocks_and_names_missing() {
        let images = vec![image("a", &["c2pa", "ai_label"], &["ai_label"])];
        let (verdicts, errors) = audit_provenance_diff(&images);
        assert_eq!(verdicts[0].1, DiffVerdict::Lost);
        assert!(
            errors
                .iter()
                .any(|e| e.contains("c2pa") && e.contains("换回原图"))
        );
    }

    #[test]
    fn ai_generated_without_label_rejected() {
        let mut img = image("a", &["exif"], &["exif"]);
        img.ai_generated = true;
        let (_, errors) = audit_provenance_diff(&[img]);
        assert!(errors.iter().any(|e| e.contains("ai_label")));
    }

    #[test]
    fn none_transform_contradiction_rejected() {
        let mut img = image("a", &["exif"], &["exif", "xmp"]);
        img.transform = "none".into();
        let (_, errors) = audit_provenance_diff(&[img]);
        assert!(errors.iter().any(|e| e.contains("未变换")));
    }

    #[test]
    fn same_hash_contradiction_rejected() {
        let mut img = image("a", &["exif"], &[]);
        img.derivative_hash = img.original_hash.clone();
        let (_, errors) = audit_provenance_diff(&[img]);
        assert!(errors.iter().any(|e| e.contains("哈希相同")));
    }

    #[test]
    fn empty_list_rejected() {
        let (_, errors) = audit_provenance_diff(&[]);
        assert_eq!(errors.len(), 1);
    }

    #[test]
    fn duplicate_unknown_and_bypass_rejected() {
        let mut a = image("a", &["exif"], &["exif"]);
        a.bypass_hard_gates = true;
        let b = image("a", &["gps"], &["gps"]);
        let (_, errors) = audit_provenance_diff(&[a, b]);
        assert!(errors.iter().any(|e| e.contains("绕过硬闸口")));
        assert!(errors.iter().any(|e| e.contains("重复")));
        assert!(errors.iter().any(|e| e.contains("词表")));
    }
}
