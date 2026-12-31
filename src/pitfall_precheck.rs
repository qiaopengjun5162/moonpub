//! 发布踩坑纯预检（云端试点子集：AC-1 话题分隔符 + AC-2 诱导措辞）。
//!
//! 来源：2026-12-30 真实发布踩坑——小红书 `--tags` 传逗号被平台以
//! 「话题内不允许包含特殊符号」拦下；「邀请码 / 双方各得」文案被判
//! 外部平台信息驳回。规格见 `docs/sdd/pitfall-precheck/spec.md`。
//!
//! 本模块是纯函数：不读配置、不碰网络、不执行发布。接线点由本地
//! Hermes 在整合时完成（见规格「接线点」），云端不碰热文件。

/// 预检目标平台。不同平台对诱导措辞的处置不同，不得共用一份结论。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PitfallPlatform {
    Xiaohongshu,
    Douyin,
    Wechat,
    Other,
}

/// 诱导措辞命中的处置等级。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InducementSeverity {
    /// 必须改版，或显式确认承担拦截风险后才放行（小红书）。
    RequireRewriteOrConfirm,
    /// 明示风险、由用户决定发原版还是干净版（抖音：政策有风险，
    /// 但实测未必判违规，不提前改）。
    WarnRisk,
    /// 只记录进确认包，不拦截。
    RecordOnly,
}

/// 一次诱导措辞扫描的命中结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InducementHit {
    pub pattern: &'static str,
    pub severity: InducementSeverity,
}

/// 拉新诱导措辞表。只收实测踩过或平台规则点名的形状，
/// 新增条目须有踩坑台账记录，不凭感觉扩表。
const INDUCEMENT_PATTERNS: &[&str] = &[
    "邀请码",
    "邀请链接",
    "双方各得",
    "各得",
    "兑现邀请",
    "填写邀请",
    "邀请好友得",
    "注册得",
    "拉新奖励",
];

fn severity_for(platform: PitfallPlatform) -> InducementSeverity {
    match platform {
        PitfallPlatform::Xiaohongshu => InducementSeverity::RequireRewriteOrConfirm,
        PitfallPlatform::Douyin => InducementSeverity::WarnRisk,
        PitfallPlatform::Wechat | PitfallPlatform::Other => InducementSeverity::RecordOnly,
    }
}

/// 校验小红书 `--tags` 原始串（`|` 分隔）。
///
/// - `None` 或全空白返回空列表，默认标签由调用方决定，本函数不冒充默认。
/// - 含中英文逗号直接点名并提示正确格式——这是 2026-12-30 原样复现的坑：
///   逗号分隔会让整串被当成一个话题，平台报特殊符号。
/// - 逐话题校验：非空、无空白、不自带 `#`、只许字母/数字/下划线
///   （含汉字），其余特殊符号逐个点名；重复话题拒绝。
/// - 成功返回解析后的话题列表，供 dry-run 回执逐个打印核对。
pub fn validate_xhs_tags(raw: Option<&str>) -> Result<Vec<String>, Vec<String>> {
    let Some(raw) = raw.filter(|s| !s.trim().is_empty()) else {
        return Ok(Vec::new());
    };
    let mut errors = Vec::new();
    if raw.contains(',') || raw.contains('，') {
        errors.push(format!(
            "--tags 含逗号会被当成一个话题触发「话题内不允许包含特殊符号」：{raw:?}；正确格式 --tags \"话题1|话题2\""
        ));
    }
    let mut tags: Vec<String> = Vec::new();
    for segment in raw.split('|') {
        let tag = segment.trim();
        if tag.is_empty() {
            errors.push(format!("--tags 含空话题段：{raw:?}"));
            continue;
        }
        if tag.chars().any(char::is_whitespace) {
            errors.push(format!("话题含空白：{tag:?}"));
        }
        if tag.contains('#') {
            errors.push(format!("话题不应自带 #（输出会加）：{tag:?}"));
        }
        let mut named_symbols: Vec<char> = Vec::new();
        for ch in tag.chars() {
            // `#`、空白、逗号已在上面逐项点名，不再以「特殊符号」重复报；
            // 同一符号出现多次只报一次，错误列表保持可读。
            if ch == '#' || ch == ',' || ch == '，' || ch.is_whitespace() {
                continue;
            }
            if !(ch.is_alphanumeric() || ch == '_') && !named_symbols.contains(&ch) {
                named_symbols.push(ch);
                errors.push(format!("话题 {tag:?} 含特殊符号 {ch:?}，平台会拦"));
            }
        }
        if tags.iter().any(|t| t == tag) {
            errors.push(format!("话题重复：{tag:?}"));
        } else {
            tags.push(tag.to_owned());
        }
    }
    if tags.is_empty() && errors.is_empty() {
        errors.push("--tags 给了但没有有效话题".to_owned());
    }
    if errors.is_empty() {
        Ok(tags)
    } else {
        Err(errors)
    }
}

/// 扫描文案里的拉新诱导措辞，按平台给处置等级。无命中返回空 vec。
///
/// 重叠条目只报最长者：如「双方各得」命中时不再重复报其子串「各得」，
/// 否则同一处文案会在确认包/回执里出现两条警告、计数失真。
pub fn scan_inducement(platform: PitfallPlatform, copy: &str) -> Vec<InducementHit> {
    let severity = severity_for(platform);
    let matched: Vec<&&str> = INDUCEMENT_PATTERNS
        .iter()
        .filter(|pattern| copy.contains(**pattern))
        .collect();
    matched
        .iter()
        .filter(|pattern| {
            !matched
                .iter()
                .any(|other| other.len() > pattern.len() && other.contains(**pattern))
        })
        .map(|pattern| InducementHit { pattern, severity })
        .collect()
}

/// 一次发布前预检的输入。`inducement_confirmed` 只在用户已看过
/// 诱导警告并明确确认承担拦截风险时为 true，确认须写入回执。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PitfallPrecheckInput {
    pub platform: PitfallPlatform,
    pub tags_raw: Option<String>,
    pub copy: String,
    pub inducement_confirmed: bool,
}

/// 预检报告：`errors` 非空即 dry-run 不通过；`warnings` 必须进
/// 确认包与回执，不许静默吞掉。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PitfallPrecheckReport {
    pub tags: Vec<String>,
    pub inducement_hits: Vec<InducementHit>,
    pub warnings: Vec<String>,
    pub errors: Vec<String>,
}

impl PitfallPrecheckReport {
    pub fn passed(&self) -> bool {
        self.errors.is_empty()
    }
}

/// 发布前纯预检：话题校验（仅小红书）+ 诱导措辞逐平台处置。
pub fn precheck(input: &PitfallPrecheckInput) -> PitfallPrecheckReport {
    let mut errors = Vec::new();
    let mut warnings = Vec::new();
    let tags = if input.platform == PitfallPlatform::Xiaohongshu {
        match validate_xhs_tags(input.tags_raw.as_deref()) {
            Ok(tags) => tags,
            Err(tag_errors) => {
                errors.extend(tag_errors);
                Vec::new()
            }
        }
    } else {
        Vec::new()
    };
    let inducement_hits = scan_inducement(input.platform, &input.copy);
    for hit in &inducement_hits {
        match hit.severity {
            InducementSeverity::RequireRewriteOrConfirm => {
                if input.inducement_confirmed {
                    warnings.push(format!(
                        "诱导措辞「{}」已显式确认承担拦截风险，确认须写入回执",
                        hit.pattern
                    ));
                } else {
                    errors.push(format!(
                        "文案含拉新诱导措辞「{}」，小红书默认要求改版去掉，或显式确认承担拦截风险",
                        hit.pattern
                    ));
                }
            }
            InducementSeverity::WarnRisk => warnings.push(format!(
                "文案含诱导措辞「{}」，该平台政策有站外引流风险，由用户决定发原版还是干净版",
                hit.pattern
            )),
            InducementSeverity::RecordOnly => {
                warnings.push(format!("文案含诱导措辞「{}」，已记录进确认包", hit.pattern))
            }
        }
    }
    PitfallPrecheckReport {
        tags,
        inducement_hits,
        warnings,
        errors,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(platform: PitfallPlatform, tags: Option<&str>, copy: &str) -> PitfallPrecheckInput {
        PitfallPrecheckInput {
            platform,
            tags_raw: tags.map(ToOwned::to_owned),
            copy: copy.to_owned(),
            inducement_confirmed: false,
        }
    }

    #[test]
    fn comma_tags_are_blocked_and_named() {
        // 植入负例：2026-12-30 原样复现，逗号分隔必须被拦。
        let errors = validate_xhs_tags(Some("AI,个人助理")).unwrap_err();
        assert!(errors.iter().any(|e| e.contains("逗号")), "{errors:?}");
        let errors = validate_xhs_tags(Some("AI，个人助理")).unwrap_err();
        assert!(errors.iter().any(|e| e.contains("逗号")), "{errors:?}");
    }

    #[test]
    fn pipe_tags_pass_and_are_listed() {
        assert_eq!(
            validate_xhs_tags(Some("AI|个人助理")).unwrap(),
            vec!["AI".to_owned(), "个人助理".to_owned()]
        );
        assert_eq!(validate_xhs_tags(None).unwrap(), Vec::<String>::new());
    }

    #[test]
    fn special_symbols_hash_space_and_duplicates_are_blocked() {
        assert!(validate_xhs_tags(Some("#星空")).is_err());
        assert!(validate_xhs_tags(Some("星空 银河")).is_err());
        assert!(validate_xhs_tags(Some("星空!|银河")).is_err());
        assert!(validate_xhs_tags(Some("星空|星空")).is_err());
        assert!(validate_xhs_tags(Some("| |")).is_err());
        assert!(validate_xhs_tags(Some("AI编程|Rust_2026")).is_ok());
    }

    #[test]
    fn xhs_inducement_blocks_without_confirmation() {
        // 植入负例：含邀请码与双方各得的小红书文案必须被拦。
        let report = precheck(&input(
            PitfallPlatform::Xiaohongshu,
            Some("AI|个人助理"),
            "加入后兑现邀请码：XXXX，双方各得奖励",
        ));
        assert!(!report.passed());
        assert!(!report.inducement_hits.is_empty());
    }

    #[test]
    fn xhs_inducement_passes_with_recorded_confirmation() {
        let mut check = input(
            PitfallPlatform::Xiaohongshu,
            Some("AI|个人助理"),
            "邀请码：XXXX",
        );
        check.inducement_confirmed = true;
        let report = precheck(&check);
        assert!(report.passed(), "{:?}", report.errors);
        assert!(!report.warnings.is_empty(), "确认后警告仍须进回执");
    }

    #[test]
    fn clean_copy_has_no_inducement_warning() {
        let report = precheck(&input(
            PitfallPlatform::Xiaohongshu,
            Some("AI|个人助理"),
            "最近在用的个人 AI 助理，好用但先看清数据风险",
        ));
        assert!(report.passed());
        assert!(report.inducement_hits.is_empty());
        assert!(report.warnings.is_empty());
        assert_eq!(report.tags.len(), 2);
    }

    #[test]
    fn douyin_inducement_warns_but_does_not_block() {
        // 抖音政策有风险但实测未必判违规：明示风险，不提前改版拦截。
        let report = precheck(&input(PitfallPlatform::Douyin, None, "邀请码：XXXX"));
        assert!(report.passed());
        assert_eq!(report.warnings.len(), 1);
    }

    #[test]
    fn overlapping_inducement_patterns_are_not_double_counted() {
        // 负例：2026-12-30 原文案「双方各得」不得同时报「双方各得」与「各得」。
        let hits = scan_inducement(PitfallPlatform::Xiaohongshu, "双方各得10亿词元");
        assert_eq!(hits.len(), 1, "{hits:?}");
        assert_eq!(hits[0].pattern, "双方各得");
        // 非重叠命中仍逐个报，不因去重漏报。
        let hits = scan_inducement(PitfallPlatform::Xiaohongshu, "填写邀请码，双方各得奖励");
        assert_eq!(hits.len(), 3, "{hits:?}");
    }

    #[test]
    fn tag_errors_name_each_problem_once() {
        // `#` 已单独点名，不再叠加「特殊符号」；同一符号多次只报一次。
        let errors = validate_xhs_tags(Some("#星空")).unwrap_err();
        assert_eq!(errors.len(), 1, "{errors:?}");
        let errors = validate_xhs_tags(Some("星空!!")).unwrap_err();
        assert_eq!(errors.len(), 1, "{errors:?}");
        let errors = validate_xhs_tags(Some("AI,个人助理")).unwrap_err();
        assert_eq!(errors.len(), 1, "{errors:?}");
    }

    #[test]
    fn wechat_inducement_is_recorded_only() {
        let report = precheck(&input(PitfallPlatform::Wechat, None, "邀请码：XXXX"));
        assert!(report.passed());
        assert_eq!(report.warnings.len(), 1);
    }
}
