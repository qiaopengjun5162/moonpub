//! 归档目录映射的唯一常量表（design §2.2.3）。
//!
//! 归档写入只从这里取目标目录；缺失目录由归档动作创建，不静默丢弃。
//! vault 根默认是 articles 根，`MOONPUB_KNOWLEDGE_VAULT` 可改根；
//! `MOONPUB_KNOWLEDGE_MAP`（`key=dir;key=dir`，key 是类别的稳定英文 id）
//! 可覆盖单条，未知 key 直接报错——拼错的覆盖不能静默失效。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::error::AppError;

use super::model::ArchiveCategory;

pub(crate) const VAULT_ENV: &str = "MOONPUB_KNOWLEDGE_VAULT";
pub(crate) const MAP_ENV: &str = "MOONPUB_KNOWLEDGE_MAP";

/// 类别 → 目标目录（相对 vault 根，`/` 分隔）。`draft` 的 `{stage}` 占位由
/// `target_dir` 按源路径阶段替换为 `drafts` / `ready` / `published`。
pub(crate) const DIRECTORY_MAP: [(&str, &str); 6] = [
    ("draft", "Articles/{stage}"),
    ("operation", "30-INDEX/operations"),
    ("review", "30-INDEX/reviews"),
    ("material-index", "10-RAW"),
    ("chronicle", "30-INDEX"),
    ("lesson", "30-INDEX/lessons"),
];

/// 归档快照目录（design 表第七类：冻结副本，沿用 vault 既有命名）。
/// M1 的 plan/apply 还不会写冻结快照（归档即冻结落在 30-INDEX 等目标目录）；
/// 这里先钉住映射契约，快照写入接入时直接复用。
#[allow(dead_code)]
pub(crate) fn snapshot_dir(date: &str) -> String {
    format!("Articles/_归档-{date}")
}

/// vault 根与单条覆盖项；构造后只读。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DirectoryMap {
    pub vault_root: PathBuf,
    overrides: BTreeMap<String, String>,
}

impl DirectoryMap {
    /// 从进程环境读取覆盖项（`MOONPUB_KNOWLEDGE_VAULT` / `MOONPUB_KNOWLEDGE_MAP`）。
    pub(crate) fn from_env(articles_dir: &Path) -> Result<Self, AppError> {
        let vault = std::env::var(VAULT_ENV).ok();
        let map = std::env::var(MAP_ENV).ok().unwrap_or_default();
        Self::from_lookup(articles_dir, vault.as_deref(), &map)
    }

    /// 可单测入口：不碰进程环境（并行单测改 env 会互相污染）。
    pub(crate) fn from_lookup(
        articles_dir: &Path,
        vault: Option<&str>,
        map: &str,
    ) -> Result<Self, AppError> {
        let vault_root = vault
            .map(str::trim)
            .filter(|raw| !raw.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| articles_dir.to_path_buf());
        let overrides = parse_overrides(map)?;
        Ok(Self {
            vault_root,
            overrides,
        })
    }

    /// 目标目录（相对 vault 根，`/` 分隔，无首尾 `/`）。
    pub(crate) fn target_dir(&self, category: ArchiveCategory, source_rel: &str) -> String {
        if let Some(dir) = self.overrides.get(category.id()) {
            return dir.clone();
        }
        match category {
            ArchiveCategory::Draft => format!("Articles/{}", draft_stage(source_rel)),
            other => base_dir(other).to_owned(),
        }
    }
}

fn base_dir(category: ArchiveCategory) -> &'static str {
    let id = category.id();
    DIRECTORY_MAP
        .iter()
        .find_map(|(key, dir)| (*key == id).then_some(*dir))
        .expect("DIRECTORY_MAP 必须覆盖每个 ArchiveCategory（由单测钉住）")
}

/// 成稿按源路径里的阶段段落 `Articles/{drafts,ready,published}`；没有阶段段时
/// 默认 `drafts`（不把未分类的草稿直接当已发布）。
fn draft_stage(source_rel: &str) -> &'static str {
    for stage in ["drafts", "ready", "published"] {
        if source_rel.split('/').any(|segment| segment == stage) {
            return stage;
        }
    }
    "drafts"
}

fn parse_overrides(raw: &str) -> Result<BTreeMap<String, String>, AppError> {
    let mut overrides = BTreeMap::new();
    for entry in raw
        .split(';')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
    {
        let Some((key, dir)) = entry.split_once('=') else {
            return Err(invalid_map(entry, "expected `key=dir`"));
        };
        let key = key.trim();
        let dir = dir.trim().trim_matches('/');
        if dir.is_empty() {
            return Err(invalid_map(entry, "target dir is empty"));
        }
        if !ArchiveCategory::ALL
            .iter()
            .any(|category| category.id() == key)
        {
            return Err(invalid_map(entry, "unknown category id"));
        }
        overrides.insert(key.to_owned(), dir.to_owned());
    }
    Ok(overrides)
}

fn invalid_map(value: &str, expected: &'static str) -> AppError {
    AppError::InvalidConfig {
        key: MAP_ENV,
        value: value.to_owned(),
        expected,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map_with(override_rule: &str) -> DirectoryMap {
        DirectoryMap::from_lookup(Path::new("/base"), Some("/vault"), override_rule)
            .expect("lookup should build a map")
    }

    #[test]
    fn every_category_resolves_to_its_table_directory() {
        let map = map_with("");
        let draft_ready = map.target_dir(ArchiveCategory::Draft, "Articles/ready/a.md");
        assert_eq!(draft_ready, "Articles/ready");
        let draft_fallback = map.target_dir(ArchiveCategory::Draft, "Inbox/a.md");
        assert_eq!(draft_fallback, "Articles/drafts");
        let cases = [
            (ArchiveCategory::Operation, "30-INDEX/operations"),
            (ArchiveCategory::Review, "30-INDEX/reviews"),
            (ArchiveCategory::MaterialIndex, "10-RAW"),
            (ArchiveCategory::Chronicle, "30-INDEX"),
            (ArchiveCategory::Lesson, "30-INDEX/lessons"),
        ];
        for (category, expected) in cases {
            assert_eq!(map.target_dir(category, "Inbox/x.md"), expected);
        }
        assert_eq!(snapshot_dir("20261223"), "Articles/_归档-20261223");
    }

    #[test]
    fn directory_map_covers_every_category_without_duplicates() {
        let mut seen = std::collections::BTreeSet::new();
        for category in ArchiveCategory::ALL {
            let id = category.id();
            assert!(
                DIRECTORY_MAP.iter().any(|(key, _)| *key == id),
                "目录映射表缺类别 {id}"
            );
            assert!(seen.insert(id), "目录映射表类别重复：{id}");
        }
        assert_eq!(seen.len(), DIRECTORY_MAP.len(), "目录映射表有多余条目");
    }

    #[test]
    fn unknown_override_keys_and_malformed_entries_fail_closed() {
        let err = DirectoryMap::from_lookup(Path::new("/base"), None, "nope=Articles/x")
            .expect_err("未知类别 key 必须报错");
        assert!(
            matches!(&err, AppError::InvalidConfig { key, .. } if *key == MAP_ENV),
            "{err:?}"
        );
        let err = DirectoryMap::from_lookup(Path::new("/base"), None, "draft")
            .expect_err("缺 = 的覆盖项必须报错");
        assert!(matches!(err, AppError::InvalidConfig { .. }), "{err:?}");
        let err = DirectoryMap::from_lookup(Path::new("/base"), None, "draft=/")
            .expect_err("空目标目录必须报错");
        assert!(matches!(err, AppError::InvalidConfig { .. }), "{err:?}");
    }

    #[test]
    fn overrides_replace_a_single_mapping_and_vault_root_falls_back_to_articles() {
        let map = map_with("draft=/custom/drafts/;");
        assert_eq!(
            map.target_dir(ArchiveCategory::Draft, "Articles/ready/a.md"),
            "custom/drafts"
        );
        assert_eq!(
            map.target_dir(ArchiveCategory::Operation, "Inbox/a.md"),
            "30-INDEX/operations"
        );
        let fallback =
            DirectoryMap::from_lookup(Path::new("/base"), Some("  "), "").expect("空 vault 走默认");
        assert_eq!(fallback.vault_root, PathBuf::from("/base"));
        assert_eq!(map.vault_root, PathBuf::from("/vault"));
    }
}
