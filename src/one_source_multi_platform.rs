//! 一母本多平台 brief 验收校验（one-source-multi-platform/v1）。
//!
//! 规格：docs/sdd/one-source-multi-platform/spec.md §6/§9。
//! 纯校验、不执行流水线；原 validate.py 触犯仓库「禁止新增 Python」
//! 守卫（tests/python_free_repo.rs），故以 Rust 模块等价替代，
//! 语义不变：合法 brief 通过，缺字段/无授权/配乐留空硬拒。

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asset<'a> {
    pub name: &'a str,
    pub source: &'a str,
    pub license_status: &'a str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Brief<'a> {
    pub platform: &'a str,
    pub hook: &'a str,
    pub rhythm: &'a str,
    pub aspect_ratio: &'a str,
    pub safe_zone: &'a str,
    pub subtitles: &'a str,
    /// 导出检查逐项结果（名称, 是否通过）；空清单视为未检查。
    pub export_check: &'a [(&'a str, bool)],
    /// 配乐选择；无配乐时 choice 为空且必须给 none_reason。
    pub music_choice: &'a str,
    pub music_none_reason: &'a str,
    pub music_license_status: &'a str,
    pub ai_label: &'a str,
}

pub fn validate(assets: &[Asset<'_>], briefs: &[Brief<'_>]) -> Vec<String> {
    let mut errs = Vec::new();
    if briefs.is_empty() {
        errs.push("briefs empty".to_string());
    }
    for a in assets {
        if a.source.is_empty() || a.license_status.is_empty() {
            errs.push(format!("asset missing source/license: {}", a.name));
        }
    }
    let mut seen: Vec<(&str, &str)> = Vec::new();
    for b in briefs {
        for (field, value) in [
            ("platform", b.platform),
            ("hook", b.hook),
            ("rhythm", b.rhythm),
            ("aspect_ratio", b.aspect_ratio),
            ("safe_zone", b.safe_zone),
            ("subtitles", b.subtitles),
            ("ai_label", b.ai_label),
        ] {
            if value.is_empty() {
                errs.push(format!("brief missing {field}: {}", b.platform));
            }
        }
        let key = (b.platform, b.aspect_ratio);
        if seen.contains(&key) {
            errs.push(format!("duplicate platform+ratio: {key:?}"));
        }
        seen.push(key);
        if b.export_check.is_empty() {
            errs.push(format!("export_check empty: {}", b.platform));
        }
        if b.music_choice.is_empty() && b.music_none_reason.is_empty() {
            errs.push(format!("music empty without reason: {}", b.platform));
        }
        if !b.music_choice.is_empty() && b.music_license_status.is_empty() {
            errs.push(format!("music license missing: {}", b.platform));
        }
    }
    errs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn good_assets() -> Vec<Asset<'static>> {
        vec![Asset {
            name: "style-v1",
            source: "self",
            license_status: "owned",
        }]
    }

    fn good_briefs() -> Vec<Brief<'static>> {
        vec![
            Brief {
                platform: "douyin",
                hook: "先抛结论",
                rhythm: "3s/镜头",
                aspect_ratio: "9:16",
                safe_zone: "上下各留12%",
                subtitles: "中文底部",
                export_check: &[("resolution", true), ("ai_label", true)],
                music_choice: "平台热门库",
                music_none_reason: "",
                music_license_status: "platform",
                ai_label: "标",
            },
            Brief {
                platform: "wechat",
                hook: "标题即结论",
                rhythm: "短段落",
                aspect_ratio: "3:4",
                safe_zone: "四边留5%",
                subtitles: "无",
                export_check: &[("cover", true), ("ai_label", true)],
                music_choice: "",
                music_none_reason: "图文无配乐",
                music_license_status: "",
                ai_label: "标",
            },
        ]
    }

    #[test]
    fn compliant_briefs_pass() {
        assert!(validate(&good_assets(), &good_briefs()).is_empty());
    }

    #[test]
    fn missing_required_field_rejected() {
        let mut briefs = good_briefs();
        briefs[0].hook = "";
        assert!(!validate(&good_assets(), &briefs).is_empty());
        let mut briefs = good_briefs();
        briefs[1].safe_zone = "";
        assert!(!validate(&good_assets(), &briefs).is_empty());
    }

    #[test]
    fn asset_without_license_rejected() {
        let mut assets = good_assets();
        assets[0].license_status = "";
        assert!(!validate(&assets, &good_briefs()).is_empty());
    }

    #[test]
    fn music_without_choice_or_reason_rejected() {
        let mut briefs = good_briefs();
        briefs[1].music_none_reason = "";
        assert!(!validate(&good_assets(), &briefs).is_empty());
    }

    #[test]
    fn empty_export_check_rejected() {
        let mut briefs = good_briefs();
        briefs[0].export_check = &[];
        assert!(!validate(&good_assets(), &briefs).is_empty());
    }

    #[test]
    fn duplicate_platform_ratio_rejected() {
        let mut briefs = good_briefs();
        briefs[1].platform = "douyin";
        briefs[1].aspect_ratio = "9:16";
        assert!(!validate(&good_assets(), &briefs).is_empty());
    }
}
