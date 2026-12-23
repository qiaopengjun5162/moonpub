//! 归档 frontmatter 契约（spec §6.1）：必填集与可选字段的解析与校验。
//!
//! 只认归档专用 key，不改 `article::parse_frontmatter` 的通用白名单：文章
//! 渲染/发布链路继续只读它的已知字段，归档契约是「产出之后」的另一层。
//! 解析仍是轻量手写（与 `article.rs` 同口径）：`---` 块内 `key: value`，
//! `links` 复用 `article::parse_yaml_string_array`；非法枚举值不猜、只报。

use crate::article::parse_yaml_string_array;

use super::model::{ArchiveCategory, ArchiveEntry, EvidenceLevel, Lifecycle, LinkRef};

/// 必填字段，顺序即报告顺序。
pub(crate) const REQUIRED_FIELDS: [&str; 5] =
    ["category", "source", "source_ref", "created", "lifecycle"];

/// 归档条目的 frontmatter 视图：所有字段都是 `Option`，校验与构造分离。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ArchiveFrontmatter {
    pub category: Option<ArchiveCategory>,
    pub source: Option<String>,
    pub external_id: Option<String>,
    pub source_ref: Option<String>,
    pub created: Option<String>,
    pub captured_at: Option<String>,
    pub lifecycle: Option<Lifecycle>,
    pub evidence_level: Option<EvidenceLevel>,
    pub links: Vec<LinkRef>,
    /// 出现但无法解析的枚举字段（字段名, 原始值）。
    pub invalid: Vec<(&'static str, String)>,
}

impl ArchiveFrontmatter {
    /// 从 markdown 文本解析归档契约字段；无 frontmatter 时全部为空。
    pub(crate) fn parse(markdown: &str) -> Self {
        let mut fm = Self::default();
        for line in frontmatter_lines(markdown) {
            let line = line.trim();
            if line.starts_with("links:") {
                fm.links = parse_links(line);
                continue;
            }
            let Some((key, raw)) = line.split_once(':') else {
                continue;
            };
            let value = scalar(raw);
            fm.assign(key.trim(), value);
        }
        fm
    }

    fn assign(&mut self, key: &str, value: String) {
        match key {
            "category" => {
                self.category = parse_enum(
                    &mut self.invalid,
                    "category",
                    &value,
                    ArchiveCategory::parse,
                );
            }
            "source" => self.source = non_empty(value),
            "external_id" => self.external_id = non_empty(value),
            "source_ref" => self.source_ref = non_empty(value),
            "created" => self.created = non_empty(value),
            "captured_at" => self.captured_at = non_empty(value),
            "lifecycle" => {
                self.lifecycle =
                    parse_enum(&mut self.invalid, "lifecycle", &value, Lifecycle::parse);
            }
            "evidence_level" => {
                self.evidence_level = parse_enum(
                    &mut self.invalid,
                    "evidence_level",
                    &value,
                    EvidenceLevel::parse,
                );
            }
            _ => {}
        }
    }

    /// 缺项与非法值列表：缺的必填字段返回字段名本身，非法枚举值带原始取值。
    pub(crate) fn validate(&self) -> Vec<String> {
        let mut issues: Vec<String> = REQUIRED_FIELDS
            .iter()
            .filter(|field| !self.has_required(field))
            .map(|field| (*field).to_owned())
            .collect();
        issues.extend(
            self.invalid
                .iter()
                .map(|(field, raw)| format!("{field}: invalid value `{raw}`")),
        );
        issues
    }

    fn has_required(&self, field: &str) -> bool {
        match field {
            "category" => self.category.is_some(),
            "source" => self.source.is_some(),
            "source_ref" => self.source_ref.is_some(),
            "created" => self.created.is_some(),
            "lifecycle" => self.lifecycle.is_some(),
            _ => false,
        }
    }

    /// 只有校验全通过才构造严格条目；缺任何必填项或含非法值都返回 `None`。
    pub(crate) fn to_entry(&self) -> Option<ArchiveEntry> {
        if !self.invalid.is_empty() {
            return None;
        }
        Some(ArchiveEntry {
            category: self.category?,
            source: self.source.clone()?,
            external_id: self.external_id.clone(),
            source_ref: self.source_ref.clone()?,
            created: self.created.clone()?,
            captured_at: self.captured_at.clone(),
            lifecycle: self.lifecycle?,
            evidence_level: self.evidence_level,
            links: self.links.clone(),
        })
    }

    /// 幂等键：`source + (external_id 或 source_ref)`；缺来源标识时退回源路径。
    pub(crate) fn idempotency_key(&self, rel_path: &str) -> String {
        match (
            &self.source,
            self.external_id.as_deref().or(self.source_ref.as_deref()),
        ) {
            (Some(source), Some(id)) => format!("{source}:{id}"),
            _ => format!("path:{rel_path}"),
        }
    }
}

/// 只取第一个 `---` 块内的行（与 `article::parse_frontmatter` 同一边界规则）。
fn frontmatter_lines(markdown: &str) -> Vec<&str> {
    let body = markdown
        .strip_prefix('\u{feff}')
        .unwrap_or(markdown)
        .trim_start();
    let Some(rest) = body.strip_prefix("---") else {
        return Vec::new();
    };
    let end = rest.find("\n---").unwrap_or(rest.len());
    rest[..end].lines().collect()
}

fn parse_enum<T>(
    invalid: &mut Vec<(&'static str, String)>,
    field: &'static str,
    raw: &str,
    parse: impl Fn(&str) -> Option<T>,
) -> Option<T> {
    if raw.is_empty() {
        return None;
    }
    match parse(raw) {
        Some(value) => Some(value),
        None => {
            invalid.push((field, raw.to_owned()));
            None
        }
    }
}

fn non_empty(value: String) -> Option<String> {
    (!value.is_empty()).then_some(value)
}

fn parse_links(line: &str) -> Vec<LinkRef> {
    parse_yaml_string_array(line)
        .into_iter()
        .filter_map(|raw| {
            let (to_id, relation) = match raw.split_once("=>") {
                Some((id, rel)) => (id.trim(), rel.trim()),
                None => (raw.trim(), ""),
            };
            if to_id.is_empty() {
                return None;
            }
            let relation = if relation.is_empty() {
                "related"
            } else {
                relation
            };
            Some(LinkRef {
                to_id: to_id.to_owned(),
                relation: relation.to_owned(),
            })
        })
        .collect()
}

fn scalar(raw: &str) -> String {
    let value = raw.trim();
    if let Some(inner) = value.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
        return unescape_double_quoted(inner);
    }
    if let Some(inner) = value.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')) {
        return inner.replace("''", "'");
    }
    value.to_owned()
}

fn unescape_double_quoted(value: &str) -> String {
    let mut out = String::new();
    let mut chars = value.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('"') => out.push('"'),
            Some('\\') => out.push('\\'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn complete_markdown(body: &str) -> String {
        format!(
            "---\n\
             category: 操作记录\n\
             source: operation-record\n\
             external_id: op-2026-12-22\n\
             source_ref: writing/operations/2026-12-22.md\n\
             created: 2026-12-22\n\
             captured_at: 2026-12-22T09:30:00Z\n\
             lifecycle: 工作\n\
             evidence_level: B\n\
             links: [\"draft-1\", \"folder/x.md => sourced-from\"]\n\
             ---\n\n{body}"
        )
    }

    #[test]
    fn complete_entry_passes_validation_and_builds_strict_entry() {
        let fm = ArchiveFrontmatter::parse(&complete_markdown("# 操作\n正文\n"));
        assert!(
            fm.validate().is_empty(),
            "齐全条目不应有缺项：{:?}",
            fm.validate()
        );
        let entry = fm.to_entry().expect("齐全条目应能构造严格条目");
        assert_eq!(entry.category, ArchiveCategory::Operation);
        assert_eq!(entry.source, "operation-record");
        assert_eq!(entry.external_id.as_deref(), Some("op-2026-12-22"));
        assert_eq!(entry.source_ref, "writing/operations/2026-12-22.md");
        assert_eq!(entry.created, "2026-12-22");
        assert_eq!(entry.captured_at.as_deref(), Some("2026-12-22T09:30:00Z"));
        assert_eq!(entry.lifecycle, Lifecycle::Working);
        assert_eq!(entry.evidence_level, Some(EvidenceLevel::B));
        assert_eq!(entry.links.len(), 2);
        assert_eq!(
            fm.idempotency_key("ignored.md"),
            "operation-record:op-2026-12-22"
        );
    }

    #[test]
    fn missing_each_required_field_is_named() {
        let full = complete_markdown("正文\n");
        for field in REQUIRED_FIELDS {
            let stripped: String = full
                .lines()
                .filter(|line| !line.trim_start().starts_with(&format!("{field}:")))
                .collect::<Vec<_>>()
                .join("\n");
            let fm = ArchiveFrontmatter::parse(&stripped);
            let issues = fm.validate();
            assert!(
                issues.iter().any(|issue| issue == field),
                "去掉 {field} 后应报缺该字段，实际 {issues:?}"
            );
            assert!(fm.to_entry().is_none(), "缺 {field} 不应构造严格条目");
            // 幂等键退回源路径，缺来源标识时不拼半截键
            let key = fm.idempotency_key("Inbox/x.md");
            let expected = if field == "source" {
                "path:Inbox/x.md"
            } else {
                "operation-record:op-2026-12-22"
            };
            assert_eq!(key, expected, "缺 {field} 的幂等键不符合预期");
        }
    }

    #[test]
    fn links_parse_plain_and_relation_with_default() {
        let md = "---\ncategory: 成稿\nlinks: [draft-1, \"mat-2 => cites\", \"\"]\n---\n正文\n";
        let fm = ArchiveFrontmatter::parse(md);
        assert_eq!(
            fm.links,
            vec![
                LinkRef {
                    to_id: "draft-1".to_owned(),
                    relation: "related".to_owned(),
                },
                LinkRef {
                    to_id: "mat-2".to_owned(),
                    relation: "cites".to_owned(),
                },
            ]
        );
    }

    #[test]
    fn invalid_enum_values_are_reported_not_guessed() {
        let md = "---\ncategory: 不存在的类\nsource: manual\nsource_ref: a.md\ncreated: 2026-12-22\nlifecycle: 工作\nevidence_level: Z\n---\n正文\n";
        let fm = ArchiveFrontmatter::parse(md);
        let issues = fm.validate();
        assert!(issues.iter().any(|issue| issue == "category"), "{issues:?}");
        assert!(
            issues
                .iter()
                .any(|issue| issue.starts_with("evidence_level")),
            "{issues:?}"
        );
        assert!(
            issues
                .iter()
                .any(|issue| issue.starts_with("category: invalid")),
            "{issues:?}"
        );
        assert!(fm.to_entry().is_none());
    }

    #[test]
    fn markdown_without_frontmatter_reports_every_required_field() {
        let fm = ArchiveFrontmatter::parse("# 没有 frontmatter\n正文\n");
        assert_eq!(fm.validate(), REQUIRED_FIELDS.map(str::to_owned).to_vec());
    }
}
