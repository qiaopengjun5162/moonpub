//! 统一发布台账：跨平台回答「这篇文章在哪些平台发了 / 哪些还没发」。
//!
//! 各平台原先各自记账：小红书有 `xhs_ledger`（按内容指纹 + 24h 配额），微信靠
//! `Articles/published` 目录和 `status.jsonl`，B 站 / YouTube 只打印输出。结果是
//! 没有任何一处能回答「这篇发到哪了、还能不能再发」——用户只能翻日志和后台。
//!
//! 本模块只做三件纯事，不碰浏览器、不发请求：
//!
//! 1. **按 (slug, platform) 记一条终态**：`Previewed` / `PackageReady` / `Published`
//!    三档直接复用 `crate::receipt::Execution`。`published()` 的判据只有一处：
//!    `matches!(execution, Execution::Published)`，绝不从 URL 或「接口没报错」猜。
//! 2. **只升不降**：`Published` 不会被后来的 `Previewed` / `PackageReady` 覆盖；
//!    `PackageReady` 不会被 `Previewed` 覆盖。同档重记会刷新时间与详情，并保留
//!    旧的 URL（新记录没有 URL 时）。
//! 3. **容错读 + 原子写**：台账文件读坏或解析失败时降级为空台账并返回警告，但
//!    调用方必须把警告打给用户——静默清空等于让「已发布拦截」悄悄失效。

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::receipt::{Execution, PublishReceipt};
use crate::timefmt;

/// 环境变量：覆盖台账文件位置（测试用，也允许多账号分台账）。
pub(crate) const PATH_ENV: &str = "MOONPUB_PUBLISH_LEDGER";
/// 环境变量：显式绕过「已发布不重发」拦截（确认要重发时才用）。
pub(crate) const IGNORE_ENV: &str = "MOONPUB_PUBLISH_IGNORE_LEDGER";
/// 台账最多保留条数：只留最近的，避免文件无限增长。
const MAX_ENTRIES: usize = 500;

/// 统一台账认识的全部平台。
///
/// 序列化名就是 `id()`（`wechat` / `xhs` / `wechat-channels` / …），与各平台中立回执的
/// `platform` 字段同一套取值；`wechat-channels` 是视频号既有回执已在用的标识，保留不改。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Platform {
    #[serde(rename = "wechat")]
    Wechat,
    #[serde(rename = "xhs")]
    Xhs,
    #[serde(rename = "wechat-channels")]
    Channels,
    #[serde(rename = "bili")]
    Bili,
    #[serde(rename = "youtube")]
    Youtube,
    #[serde(rename = "douyin")]
    Douyin,
    #[serde(rename = "kuaishou")]
    Kuaishou,
    #[serde(rename = "twitter")]
    Twitter,
}

impl Platform {
    /// 展示与遍历的固定顺序：公众号 → 小红书 → 视频号 → B 站 → YouTube → 抖音 → 快手 → X（推特）。
    pub const ALL: &'static [Platform] = &[
        Platform::Wechat,
        Platform::Xhs,
        Platform::Channels,
        Platform::Bili,
        Platform::Youtube,
        Platform::Douyin,
        Platform::Kuaishou,
        Platform::Twitter,
    ];

    /// 稳定机器标识，进台账、JSON 与回执。
    pub fn id(self) -> &'static str {
        match self {
            Self::Wechat => "wechat",
            Self::Xhs => "xhs",
            Self::Channels => "wechat-channels",
            Self::Bili => "bili",
            Self::Youtube => "youtube",
            Self::Douyin => "douyin",
            Self::Kuaishou => "kuaishou",
            Self::Twitter => "twitter",
        }
    }

    /// 中文显示名（终端输出与提示文案）。
    pub fn label(self) -> &'static str {
        match self {
            Self::Wechat => "微信公众号",
            Self::Xhs => "小红书",
            Self::Channels => "视频号",
            Self::Bili => "哔哩哔哩",
            Self::Youtube => "YouTube",
            Self::Douyin => "抖音",
            Self::Kuaishou => "快手",
            Self::Twitter => "X（推特）",
        }
    }

    /// 解析平台名：接受 `id()`、常见别名与中文名（大小写不敏感）。
    pub fn parse(raw: &str) -> Option<Platform> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "wechat" | "weixin" | "wx" | "公众号" | "微信公众号" | "微信" => {
                Some(Self::Wechat)
            }
            "xhs" | "xiaohongshu" | "小红书" => Some(Self::Xhs),
            "channels" | "wechat-channels" | "wechat_channels" | "视频号" => {
                Some(Self::Channels)
            }
            "bili" | "bilibili" | "b站" | "哔哩哔哩" => Some(Self::Bili),
            "youtube" | "yt" | "油管" => Some(Self::Youtube),
            "douyin" | "dy" | "抖音" => Some(Self::Douyin),
            "kuaishou" | "ks" | "快手" => Some(Self::Kuaishou),
            "twitter" | "x" | "x.com" | "推特" => Some(Self::Twitter),
            _ => None,
        }
    }

    /// 从回执的 `platform` 字段反查平台。未知标识返回 `None`（不猜）。
    pub fn from_receipt_id(id: &str) -> Option<Platform> {
        Self::parse(id)
    }

    /// 解析逗号分隔的平台清单；去重保序，未知名字或空清单报错。
    pub fn parse_list(raw: &str) -> Result<Vec<Platform>, String> {
        let mut out: Vec<Platform> = Vec::new();
        for part in raw.split(',') {
            let part = part.trim();
            if part.is_empty() {
                continue;
            }
            let platform = Platform::parse(part).ok_or_else(|| {
                let known: Vec<&str> = Platform::ALL.iter().map(|p| p.id()).collect();
                format!("未知平台 `{part}`（可选：{}）", known.join(" / "))
            })?;
            if !out.contains(&platform) {
                out.push(platform);
            }
        }
        if out.is_empty() {
            return Err("需要至少一个平台".to_owned());
        }
        Ok(out)
    }

    /// 未发布时给人看的下一步提示。
    pub fn next_step(self) -> &'static str {
        match self {
            Self::Wechat => {
                "moonpub ship <article.md> 推草稿 → 在公众号后台群发/发表 → moonpub mark-published <article.md> --url <url>"
            }
            Self::Xhs => {
                "moonpub xhs-package … 后跑 moonpub publish-all <article.md> --xhs-package <dir> --execute"
            }
            Self::Channels => {
                "moonpub publish-all <article.md> --channels-package <dir> --execute（或 channels-publish <dir> --execute）"
            }
            Self::Bili => {
                "moonpub publish-all <article.md> --bili-package <dir>（或 --bili-video <file> / --bili-image ... --bili-text ...）--execute，回执只记 PackageReady，核实后 mark-published --platform bili"
            }
            Self::Youtube => {
                "moonpub publish-all <article.md> --youtube-video <file> --youtube-privacy public --execute"
            }
            Self::Douyin => {
                "moonpub publish-all <article.md> --douyin-package <dir> --execute --douyin-confirm-publish（默认只填表停在发布前；点发布也仍只记 PackageReady，核验后 mark-published --platform douyin）"
            }
            Self::Kuaishou => {
                "moonpub publish-all <article.md> --kuaishou-package <dir> --execute --kuaishou-confirm-publish（默认只填表停在发布前；点发布也仍只记 PackageReady，核验后 mark-published --platform kuaishou）"
            }
            Self::Twitter => {
                "moonpub twitter-publish <media...> --text-file <文案> --execute --article <article.md>（默认预演；未接入 publish-all）"
            }
        }
    }
}

/// 台账里的一条记录：一篇文章在一个平台上的最近终态。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublishRecord {
    /// 文章 slug（文件名去后缀），跨平台关联键。
    pub slug: String,
    /// 平台。
    pub platform: Platform,
    /// 终态（三档）。
    pub execution: Execution,
    /// 平台链接（可能没有；草稿与包模式为 None）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// 人读的一句话：含下一步或媒体 id。
    #[serde(default)]
    pub detail: String,
    /// 记录时间（Unix 秒）。
    pub at: i64,
}

/// 落盘的台账文件。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ledger {
    #[serde(default)]
    pub entries: Vec<PublishRecord>,
}

fn rank(execution: Execution) -> u8 {
    match execution {
        Execution::Previewed => 0,
        Execution::PackageReady => 1,
        Execution::Published => 2,
    }
}

fn state_of(execution: Execution) -> &'static str {
    match execution {
        Execution::Published => "published",
        Execution::PackageReady => "package_ready",
        Execution::Previewed => "previewed",
    }
}

impl Ledger {
    /// 读台账。文件不存在算空台账；解析 / 读取失败降级为空但必须带警告。
    pub fn load(path: &Path) -> (Self, Option<String>) {
        match std::fs::read_to_string(path) {
            Ok(raw) => match serde_json::from_str::<Ledger>(&raw) {
                Ok(ledger) => (ledger, None),
                Err(e) => (
                    Self::default(),
                    Some(format!(
                        "发布台账 {} 解析失败（{e}），按空台账继续：本次已发布拦截失效",
                        path.display()
                    )),
                ),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (Self::default(), None),
            Err(e) => (
                Self::default(),
                Some(format!(
                    "发布台账 {} 读取失败（{e}），按空台账继续：本次已发布拦截失效",
                    path.display()
                )),
            ),
        }
    }

    /// 原子写：先写同目录临时文件再 rename，避免中途失败留下半个 JSON。
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let raw = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        let dir = path.parent().unwrap_or_else(|| Path::new("."));
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        std::io::Write::write_all(&mut tmp, raw.as_bytes())?;
        tmp.persist(path).map_err(|e| e.error)?;
        Ok(())
    }

    /// 查某篇文章在某平台的记录。
    pub fn get(&self, slug: &str, platform: Platform) -> Option<&PublishRecord> {
        self.entries
            .iter()
            .rev()
            .find(|entry| entry.slug == slug && entry.platform == platform)
    }

    /// 是否已发布到该平台：只认 `Execution::Published`，不认包就绪或预演。
    pub fn is_published(&self, slug: &str, platform: Platform) -> bool {
        matches!(
            self.get(slug, platform).map(|record| record.execution),
            Some(Execution::Published)
        )
    }

    /// 记一条状态。只升不降：低档不会覆盖高档；同档刷新时间与详情，并保留旧 URL。
    pub fn record(&mut self, incoming: PublishRecord) {
        if let Some(existing) = self
            .entries
            .iter_mut()
            .find(|entry| entry.slug == incoming.slug && entry.platform == incoming.platform)
        {
            if rank(incoming.execution) < rank(existing.execution) {
                return;
            }
            let url = incoming.url.or_else(|| existing.url.clone());
            *existing = PublishRecord { url, ..incoming };
            return;
        }
        self.entries.push(incoming);
        let overflow = self.entries.len().saturating_sub(MAX_ENTRIES);
        if overflow > 0 {
            self.entries.drain(..overflow);
        }
    }

    /// 把一条中立回执记进台账。被拦下的回执（`skipped`）不改状态，返回 false。
    pub fn record_receipt(&mut self, slug: &str, receipt: &PublishReceipt, now: i64) -> bool {
        if receipt.skipped.is_some() {
            return false;
        }
        let Some(platform) = Platform::from_receipt_id(receipt.platform) else {
            return false;
        };
        self.record(PublishRecord {
            slug: slug.to_owned(),
            platform,
            execution: receipt.execution,
            url: receipt.url.clone(),
            detail: receipt.detail.clone(),
            at: now,
        });
        true
    }

    /// 台账里出现过的全部 slug（排序去重）。
    pub fn slugs(&self) -> Vec<String> {
        let mut slugs: Vec<String> = self
            .entries
            .iter()
            .map(|entry| entry.slug.clone())
            .collect();
        slugs.sort();
        slugs.dedup();
        slugs
    }
}

/// 某个 (slug, platform) 的展示状态：没记录也算一条，值为 `not_published`。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PlatformStatus {
    pub platform: Platform,
    pub label: &'static str,
    /// `published` / `package_ready` / `previewed` / `not_published`。
    pub state: &'static str,
    pub execution: Option<Execution>,
    pub url: Option<String>,
    pub detail: String,
    pub at: Option<i64>,
    pub at_human: Option<String>,
}

impl PlatformStatus {
    /// 从台账派生展示状态。
    pub fn for_platform(ledger: &Ledger, slug: &str, platform: Platform) -> Self {
        match ledger.get(slug, platform) {
            Some(record) => Self {
                platform,
                label: platform.label(),
                state: state_of(record.execution),
                execution: Some(record.execution),
                url: record.url.clone(),
                detail: record.detail.clone(),
                at: Some(record.at),
                at_human: Some(stamp(record.at)),
            },
            None => Self {
                platform,
                label: platform.label(),
                state: "not_published",
                execution: None,
                url: None,
                detail: String::new(),
                at: None,
                at_human: None,
            },
        }
    }

    /// 终端里用的中文状态词。
    pub fn state_text(&self) -> &'static str {
        match self.state {
            "published" => "已发布",
            "package_ready" => "待人工/待核实",
            "previewed" => "仅预演",
            _ => "未发布",
        }
    }
}

/// 台账文件位置：默认 `<articles>/.moonpub/publish-ledger.json`，
/// `MOONPUB_PUBLISH_LEDGER` 可覆盖。
pub(crate) fn ledger_path(articles_dir: &Path) -> PathBuf {
    if let Ok(p) = std::env::var(PATH_ENV)
        && !p.trim().is_empty()
    {
        return PathBuf::from(p.trim());
    }
    articles_dir.join(".moonpub").join("publish-ledger.json")
}

/// 是否显式要求绕过已发布拦截。
pub(crate) fn ignore_ledger() -> bool {
    std::env::var(IGNORE_ENV)
        .ok()
        .map(|v| v.trim().eq_ignore_ascii_case("1") || v.trim().eq_ignore_ascii_case("true"))
        .unwrap_or(false)
}

/// Unix 秒 → `YYYY-MM-DD HH:MM UTC`。复用民用历换算，不在别处再写一遍。
pub(crate) fn stamp(at: i64) -> String {
    let day = timefmt::civil_from_secs(at);
    let secs_of_day = at.rem_euclid(86_400);
    format!(
        "{day} {:02}:{:02} UTC",
        secs_of_day / 3_600,
        (secs_of_day % 3_600) / 60
    )
}

pub(crate) fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::{
        IGNORE_ENV, Ledger, MAX_ENTRIES, Platform, PlatformStatus, PublishRecord, ledger_path,
        stamp,
    };
    use crate::receipt::{Execution, PublishReceipt, Skipped};

    fn record(
        slug: &str,
        platform: Platform,
        execution: Execution,
        url: Option<&str>,
    ) -> PublishRecord {
        PublishRecord {
            slug: slug.to_owned(),
            platform,
            execution,
            url: url.map(str::to_owned),
            detail: String::new(),
            at: 1_700_000_000,
        }
    }

    fn receipt(platform: &'static str, execution: Execution) -> PublishReceipt {
        PublishReceipt {
            platform,
            execution,
            url: Some("https://example.com/p/1".to_owned()),
            skipped: None,
            detail: "ok".to_owned(),
        }
    }

    #[test]
    fn platform_ids_aliases_and_receipt_ids_roundtrip() {
        for platform in Platform::ALL {
            assert_eq!(
                Platform::parse(platform.id()),
                Some(*platform),
                "{} 的 id 必须能被 parse 回来",
                platform.id()
            );
            assert_eq!(Platform::from_receipt_id(platform.id()), Some(*platform));
            assert!(!platform.label().is_empty());
            assert!(!platform.next_step().is_empty());
        }
        assert_eq!(Platform::parse("小红书"), Some(Platform::Xhs));
        assert_eq!(Platform::parse("Bilibili"), Some(Platform::Bili));
        assert_eq!(Platform::parse("视频号"), Some(Platform::Channels));
        assert_eq!(Platform::parse("wechat-channels"), Some(Platform::Channels));
        assert_eq!(Platform::parse(" 微信公众号 "), Some(Platform::Wechat));
        assert_eq!(Platform::parse("myspace"), None);
    }

    #[test]
    fn parse_list_dedups_and_rejects_unknown_or_empty() {
        let list = Platform::parse_list("xhs, wechat ,xhs").unwrap();
        assert_eq!(list, vec![Platform::Xhs, Platform::Wechat]);
        assert!(
            Platform::parse_list("")
                .unwrap_err()
                .contains("至少一个平台")
        );
        assert!(
            Platform::parse_list(" , ")
                .unwrap_err()
                .contains("至少一个平台")
        );
        let err = Platform::parse_list("wechat,ghost").unwrap_err();
        assert!(err.contains("ghost"), "{err}");
        assert!(err.contains("wechat"), "错误里要列出可选平台：{err}");
    }

    #[test]
    fn serialize_uses_wire_ids_and_roundtrips() {
        let mut ledger = Ledger::default();
        ledger.record(record(
            "demo",
            Platform::Channels,
            Execution::Published,
            Some("u"),
        ));
        let raw = serde_json::to_string(&ledger).unwrap();
        assert!(raw.contains("\"platform\":\"wechat-channels\""), "{raw}");
        assert!(raw.contains("\"execution\":\"published\""), "{raw}");
        let back: Ledger = serde_json::from_str(&raw).unwrap();
        assert_eq!(back, ledger);
    }

    #[test]
    fn record_receipt_maps_platform_and_skips_blocked_receipts() {
        let mut ledger = Ledger::default();
        assert!(ledger.record_receipt("demo", &receipt("xhs", Execution::Published), 10));
        let stored = ledger.get("demo", Platform::Xhs).unwrap();
        assert_eq!(stored.execution, Execution::Published);
        assert_eq!(stored.url.as_deref(), Some("https://example.com/p/1"));
        assert_eq!(stored.at, 10);

        let blocked = PublishReceipt {
            platform: "xhs",
            execution: Execution::Previewed,
            url: None,
            skipped: Some(Skipped {
                code: "already_published",
                reason: "重复".to_owned(),
            }),
            detail: String::new(),
        };
        assert!(!ledger.record_receipt("demo", &blocked, 20));
        assert_eq!(ledger.get("demo", Platform::Xhs).unwrap().at, 10);

        let unknown = PublishReceipt {
            platform: "myspace",
            execution: Execution::Published,
            url: None,
            skipped: None,
            detail: String::new(),
        };
        assert!(!ledger.record_receipt("demo", &unknown, 30));
    }

    #[test]
    fn published_is_never_downgraded_and_url_is_preserved() {
        let mut ledger = Ledger::default();
        ledger.record(record(
            "demo",
            Platform::Xhs,
            Execution::Published,
            Some("https://x/1"),
        ));
        // 后来一次预演/包就绪不能把已发布降级。
        ledger.record(record("demo", Platform::Xhs, Execution::PackageReady, None));
        ledger.record(record("demo", Platform::Xhs, Execution::Previewed, None));
        let stored = ledger.get("demo", Platform::Xhs).unwrap();
        assert_eq!(stored.execution, Execution::Published);
        assert_eq!(stored.url.as_deref(), Some("https://x/1"));

        // 同档重记刷新时间与 URL；新记录没 URL 时保留旧 URL。
        ledger.record(PublishRecord {
            at: 2_000_000_000,
            detail: "重新确认".to_owned(),
            ..record("demo", Platform::Xhs, Execution::Published, None)
        });
        let stored = ledger.get("demo", Platform::Xhs).unwrap();
        assert_eq!(stored.at, 2_000_000_000);
        assert_eq!(stored.detail, "重新确认");
        assert_eq!(stored.url.as_deref(), Some("https://x/1"));
        assert_eq!(ledger.entries.len(), 1, "同 (slug, platform) 只留一条");
    }

    #[test]
    fn package_ready_supersedes_previewed_but_is_not_published() {
        let mut ledger = Ledger::default();
        ledger.record(record("demo", Platform::Douyin, Execution::Previewed, None));
        ledger.record(record(
            "demo",
            Platform::Douyin,
            Execution::PackageReady,
            None,
        ));
        assert_eq!(
            ledger.get("demo", Platform::Douyin).unwrap().execution,
            Execution::PackageReady
        );
        assert!(!ledger.is_published("demo", Platform::Douyin));
        ledger.record(record("demo", Platform::Douyin, Execution::Previewed, None));
        assert_eq!(
            ledger.get("demo", Platform::Douyin).unwrap().execution,
            Execution::PackageReady,
            "PackageReady 不能被 Previewed 降级"
        );
    }

    #[test]
    fn platform_status_reports_absent_and_present() {
        let mut ledger = Ledger::default();
        ledger.record(record(
            "demo",
            Platform::Wechat,
            Execution::Published,
            Some("https://mp/1"),
        ));
        let published = PlatformStatus::for_platform(&ledger, "demo", Platform::Wechat);
        assert_eq!(published.state, "published");
        assert_eq!(published.state_text(), "已发布");
        assert_eq!(published.url.as_deref(), Some("https://mp/1"));
        assert!(published.at_human.is_some());

        let absent = PlatformStatus::for_platform(&ledger, "demo", Platform::Xhs);
        assert_eq!(absent.state, "not_published");
        assert_eq!(absent.state_text(), "未发布");
        assert!(absent.execution.is_none());
        assert!(absent.at.is_none());
    }

    #[test]
    fn unknown_slug_is_not_published_and_slugs_are_sorted_unique() {
        let mut ledger = Ledger::default();
        assert!(!ledger.is_published("demo", Platform::Wechat));
        ledger.record(record("b", Platform::Wechat, Execution::Previewed, None));
        ledger.record(record("a", Platform::Xhs, Execution::Published, None));
        ledger.record(record("a", Platform::Wechat, Execution::Published, None));
        assert_eq!(ledger.slugs(), vec!["a".to_owned(), "b".to_owned()]);
        assert!(ledger.is_published("a", Platform::Xhs));
        assert!(!ledger.is_published("a", Platform::Douyin));
    }

    #[test]
    fn record_trims_to_max_entries() {
        let mut ledger = Ledger::default();
        for index in 0..=MAX_ENTRIES {
            ledger.record(record(
                &format!("post-{index}"),
                Platform::Xhs,
                Execution::Published,
                None,
            ));
        }
        assert_eq!(ledger.entries.len(), MAX_ENTRIES);
        assert!(ledger.get("post-0", Platform::Xhs).is_none());
        assert!(ledger.get("post-500", Platform::Xhs).is_some());
    }

    #[test]
    fn corrupt_file_degrades_with_warning_and_save_roundtrips() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("ledger.json");
        let (empty, warning) = Ledger::load(&path);
        assert!(empty.entries.is_empty());
        assert!(warning.is_none(), "文件不存在是首次运行，不该警告");

        let mut ledger = Ledger::default();
        ledger.record(record(
            "demo",
            Platform::Bili,
            Execution::PackageReady,
            None,
        ));
        ledger.save(&path).unwrap();
        let (loaded, warning) = Ledger::load(&path);
        assert!(warning.is_none());
        assert_eq!(loaded, ledger);

        std::fs::write(&path, "{not json").unwrap();
        let (broken, warning) = Ledger::load(&path);
        assert!(broken.entries.is_empty());
        let warning = warning.expect("坏台账必须给出警告，否则拦截会静默失效");
        assert!(warning.contains("解析失败"), "{warning}");
    }

    #[test]
    fn stamp_formats_utc_and_ignore_env_name_is_stable() {
        assert_eq!(stamp(0), "1970-01-01 00:00 UTC");
        assert_eq!(IGNORE_ENV, "MOONPUB_PUBLISH_IGNORE_LEDGER");
        assert!(
            ledger_path(std::path::Path::new("/vault")).ends_with(".moonpub/publish-ledger.json")
        );
    }
}
