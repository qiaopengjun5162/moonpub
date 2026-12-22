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
//! 4. **追加审计链 + 锚点防删尾**：每次被接受的写入都往 `audit` 追加一条带
//!    `seq` / `prev_seal` / `seal` 的记录；`save` 同时在旁边写 `Anchor{len, head_seal}`。
//!    `verify_chain` 校验序号连续、前封签相接、封签可复算且 `entries` 与链重算一致；
//!    `verify_against` 对照锚点抓删尾/截断。旧格式台账（无 `audit`）仍可读入但会提示
//!    无链，并在下一次写入时补建链。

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
/// 审计链首条的固定创世前值（64 个 `0`）。
pub const GENESIS_SEAL: &str = "0000000000000000000000000000000000000000000000000000000000000000";
/// 审计链封签的域分隔符：与回执封签输入不混用。
const AUDIT_DOMAIN: &str = "moonpub-publish-audit/v1";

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
                "moonpub publish-all <article.md> --xhs-package <dir> --execute（或直接用 --xhs-longform 导入文章正文；也可 --material <dir> 从 package-all 清单自动推导离线包）"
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
                "moonpub publish-all <article.md> --douyin-package <dir> --execute --douyin-confirm-publish（默认只填表停在发布前；也可 --douyin-article 直接导入文章正文；点发布也仍只记 PackageReady，核验后 mark-published --platform douyin）"
            }
            Self::Kuaishou => {
                "moonpub publish-all <article.md> --kuaishou-package <dir> --execute --kuaishou-confirm-publish（默认只填表停在发布前；点发布也仍只记 PackageReady，核验后 mark-published --platform kuaishou）"
            }
            Self::Twitter => {
                "moonpub publish-all <article.md> --twitter-media <file>... --twitter-text-file <文案> --execute（或直接 moonpub twitter-publish <media...> --text-file <文案> --execute --article <article.md>；默认预演）"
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

/// 审计链中的一条追加记录：每次被台账接受的写入都追加一条。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditEntry {
    /// 从 1 开始连续自增。
    pub seq: u64,
    /// 上一条的封签；首条为 [`GENESIS_SEAL`]。
    pub prev_seal: String,
    /// 本条写入的 (slug, platform) 与终态快照。
    pub slug: String,
    pub platform: Platform,
    pub execution: Execution,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default)]
    pub detail: String,
    pub at: i64,
    /// 本条封签：`sha256(AUDIT_DOMAIN || 规范化字段)`。
    pub seal: String,
}

impl AuditEntry {
    fn as_record(&self) -> PublishRecord {
        PublishRecord {
            slug: self.slug.clone(),
            platform: self.platform,
            execution: self.execution,
            url: self.url.clone(),
            detail: self.detail.clone(),
            at: self.at,
        }
    }
}

/// 台账锚点：链长度（条数）+ 链尾封签。用于发现删尾/截断。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Anchor {
    pub len: u64,
    pub head_seal: String,
}

/// 落盘的台账文件。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ledger {
    #[serde(default)]
    pub entries: Vec<PublishRecord>,
    /// 追加审计链；为空表示旧格式（无链）台账或尚未写入的空台账。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub audit: Vec<AuditEntry>,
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

/// 审计链条目封签：序号、前封签与状态字段按固定顺序做长度前缀编码后取 SHA-256。
fn audit_seal(seq: u64, prev_seal: &str, record: &PublishRecord) -> String {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(AUDIT_DOMAIN.as_bytes());
    bytes.push(b'\n');
    let seq_text = seq.to_string();
    let at_text = record.at.to_string();
    crate::receipt::push_field(&mut bytes, "seq", Some(&seq_text));
    crate::receipt::push_field(&mut bytes, "prev_seal", Some(prev_seal));
    crate::receipt::push_field(&mut bytes, "slug", Some(&record.slug));
    crate::receipt::push_field(&mut bytes, "platform", Some(record.platform.id()));
    crate::receipt::push_field(&mut bytes, "execution", Some(state_of(record.execution)));
    crate::receipt::push_field(&mut bytes, "url", record.url.as_deref());
    crate::receipt::push_field(&mut bytes, "detail", Some(&record.detail));
    crate::receipt::push_field(&mut bytes, "at", Some(&at_text));
    crate::receipt::sha256_hex(&bytes)
}

/// 按只升不降规则把一条写入应用到状态表；被拒绝（降级）返回 `None`。
/// `record` 与审计链重算共用同一份语义，保证两边不会分叉。
fn apply_record(
    entries: &mut Vec<PublishRecord>,
    incoming: PublishRecord,
) -> Option<PublishRecord> {
    if let Some(index) = entries
        .iter()
        .position(|entry| entry.slug == incoming.slug && entry.platform == incoming.platform)
    {
        if rank(incoming.execution) < rank(entries[index].execution) {
            return None;
        }
        let url = incoming.url.or_else(|| entries[index].url.clone());
        let updated = PublishRecord { url, ..incoming };
        entries[index] = updated.clone();
        return Some(updated);
    }
    entries.push(incoming);
    let overflow = entries.len().saturating_sub(MAX_ENTRIES);
    if overflow > 0 {
        entries.drain(..overflow);
    }
    entries.last().cloned()
}

/// 原子写：先写同目录临时文件再 rename，避免中途失败留下半个 JSON。
fn write_atomic(path: &Path, raw: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    std::io::Write::write_all(&mut tmp, raw.as_bytes())?;
    tmp.persist(path).map_err(|e| e.error)?;
    Ok(())
}

/// 旧格式台账（有条目但无审计链）的显式提示：可读入，但下一次写入会迁移补链。
fn legacy_ledger_warning(path: &Path, ledger: &Ledger) -> Option<String> {
    if ledger.audit.is_empty() && !ledger.entries.is_empty() {
        return Some(format!(
            "发布台账 {} 是旧格式（无审计链）：已读入 {} 条，下一次写入会补建审计链",
            path.display(),
            ledger.entries.len()
        ));
    }
    None
}

/// 读入警告：旧格式优先报无链/迁移提示；否则链路自洽性坏了必须报出来，不能静默通过。
fn load_warning(path: &Path, ledger: &Ledger) -> Option<String> {
    if let Some(warning) = legacy_ledger_warning(path, ledger) {
        return Some(warning);
    }
    ledger.verify_chain().err().map(|message| {
        format!(
            "发布台账 {} 审计链校验失败（{message}）：台账被改动过，请先核对再发布",
            path.display()
        )
    })
}

impl Ledger {
    /// 读台账。文件不存在算空台账；解析 / 读取失败降级为空但必须带警告。
    pub fn load(path: &Path) -> (Self, Option<String>) {
        match std::fs::read_to_string(path) {
            Ok(raw) => match serde_json::from_str::<Ledger>(&raw) {
                Ok(ledger) => {
                    let warning = load_warning(path, &ledger);
                    (ledger, warning)
                }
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

    /// 原子写台账，再原子写锚点。先写台账再写锚点：若在中间崩溃，锚点落后于台账，
    /// 校验仍按「仅追加」通过；反过来（锚点超前）会被判成截断。
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let raw = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        write_atomic(path, &raw)?;
        let anchor_raw =
            serde_json::to_string_pretty(&self.anchor()).map_err(std::io::Error::other)?;
        write_atomic(&anchor_path(path), &anchor_raw)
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
    /// 被接受的写入会在 `audit` 末尾追加一条链记录；旧格式台账先补建链再追加。
    pub fn record(&mut self, incoming: PublishRecord) {
        self.migrate_legacy_chain();
        if let Some(accepted) = apply_record(&mut self.entries, incoming) {
            self.append_audit(&accepted);
        }
    }

    /// 旧格式（entries 非空但 audit 为空）在首次写入时按 entries 现有状态补建审计链。
    fn migrate_legacy_chain(&mut self) {
        if !self.audit.is_empty() || self.entries.is_empty() {
            return;
        }
        for record in self.entries.clone() {
            self.append_audit(&record);
        }
    }

    fn append_audit(&mut self, record: &PublishRecord) {
        let seq = self.audit.len() as u64 + 1;
        let prev_seal = self
            .audit
            .last()
            .map(|entry| entry.seal.clone())
            .unwrap_or_else(|| GENESIS_SEAL.to_owned());
        let seal = audit_seal(seq, &prev_seal, record);
        self.audit.push(AuditEntry {
            seq,
            prev_seal,
            slug: record.slug.clone(),
            platform: record.platform,
            execution: record.execution,
            url: record.url.clone(),
            detail: record.detail.clone(),
            at: record.at,
            seal,
        });
    }

    /// 当前台账的锚点（审计链长度 + 链尾封签）。
    pub fn anchor(&self) -> Anchor {
        Anchor {
            len: self.audit.len() as u64,
            head_seal: self
                .audit
                .last()
                .map(|entry| entry.seal.clone())
                .unwrap_or_else(|| GENESIS_SEAL.to_owned()),
        }
    }

    /// 校验审计链自洽：序号从 1 连续、前封签首尾相接、每条封签可复算，
    /// 且 `entries` 与按链重算的状态一致。空台账（无 entries 无 audit）视为自洽；
    /// 有 entries 但无 audit 的旧格式台账返回错误并提示先写入迁移。
    pub fn verify_chain(&self) -> Result<(), String> {
        if self.audit.is_empty() {
            if self.entries.is_empty() {
                return Ok(());
            }
            return Err(format!(
                "发布台账是旧格式（{} 条无审计链），无法校验；请先写入一次以迁移补链",
                self.entries.len()
            ));
        }
        let mut prev = GENESIS_SEAL.to_owned();
        for (index, entry) in self.audit.iter().enumerate() {
            let position = index + 1;
            if entry.seq != position as u64 {
                return Err(format!(
                    "审计链第 {position} 条（slug={} platform={}）序号应为 {position}，实际为 {}",
                    entry.slug,
                    entry.platform.id(),
                    entry.seq
                ));
            }
            if !crate::receipt::hex_equal(&entry.prev_seal, &prev) {
                return Err(format!(
                    "审计链第 {position} 条（slug={} platform={}）前封签与上一条不接",
                    entry.slug,
                    entry.platform.id()
                ));
            }
            let expected = audit_seal(entry.seq, &entry.prev_seal, &entry.as_record());
            if !crate::receipt::hex_equal(&entry.seal, &expected) {
                return Err(format!(
                    "审计链第 {position} 条（slug={} platform={}）封签与内容不符：记录被改动或封签被篡改",
                    entry.slug,
                    entry.platform.id()
                ));
            }
            prev.clone_from(&entry.seal);
        }
        self.verify_state_matches_audit()
    }

    fn verify_state_matches_audit(&self) -> Result<(), String> {
        let mut expected: Vec<PublishRecord> = Vec::new();
        for (index, entry) in self.audit.iter().enumerate() {
            let position = index + 1;
            if apply_record(&mut expected, entry.as_record()).is_none() {
                return Err(format!(
                    "审计链第 {position} 条（slug={} platform={}）按只升不降规则本应被拒绝，链与状态不自洽",
                    entry.slug,
                    entry.platform.id()
                ));
            }
        }
        if expected.len() != self.entries.len() {
            return Err(format!(
                "台账 entries 有 {} 条，但审计链重算应有 {} 条：entries 被增删或裁剪逻辑不一致",
                self.entries.len(),
                expected.len()
            ));
        }
        for (index, (actual, expected)) in self.entries.iter().zip(&expected).enumerate() {
            if let Some(field) = record_diff(actual, expected) {
                return Err(format!(
                    "台账条目第 {} 条（slug={} platform={}）的 {field} 与审计链不一致：状态被改动",
                    index + 1,
                    expected.slug,
                    expected.platform.id()
                ));
            }
        }
        Ok(())
    }

    /// 对照锚点校验：台账只能追加。实际链长小于锚点长度即判删尾/截断；
    /// 锚点位置上的封签与锚点不一致即判该位置之前被改写。
    pub fn verify_against(&self, anchor: &Anchor) -> Result<(), String> {
        self.verify_chain()?;
        let actual_len = self.audit.len() as u64;
        if actual_len < anchor.len {
            return Err(format!(
                "台账审计链长度 {actual_len} 小于锚点长度 {}：尾部被删除或截断",
                anchor.len
            ));
        }
        let anchored_seal = if anchor.len == 0 {
            GENESIS_SEAL
        } else {
            self.audit[(anchor.len - 1) as usize].seal.as_str()
        };
        if !crate::receipt::hex_equal(anchored_seal, &anchor.head_seal) {
            return Err(format!(
                "台账审计链第 {} 条的封签与锚点封签不一致：该位置之前的记录被改写",
                anchor.len
            ));
        }
        Ok(())
    }

    /// 从磁盘读台账与锚点并校验；读取/解析/校验任一失败都返回错误（fail-closed）。
    pub fn verify_saved(path: &Path) -> Result<(), String> {
        let raw = std::fs::read_to_string(path)
            .map_err(|e| format!("发布台账 {} 读取失败：{e}", path.display()))?;
        let ledger: Ledger = serde_json::from_str(&raw)
            .map_err(|e| format!("发布台账 {} 解析失败：{e}", path.display()))?;
        ledger.verify_chain()?;
        let anchor = load_anchor(path)?;
        ledger.verify_against(&anchor)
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

/// 锚点文件位置：与台账同目录，扩展名换成 `.anchor.json`
/// （默认 `.moonpub/publish-ledger.anchor.json`）。
pub fn anchor_path(path: &Path) -> PathBuf {
    path.with_extension("anchor.json")
}

/// 读台账对应的锚点文件；缺失或解析失败都返回错误（fail-closed）。
pub fn load_anchor(path: &Path) -> Result<Anchor, String> {
    let path = anchor_path(path);
    let raw = std::fs::read_to_string(&path).map_err(|e| {
        format!(
            "台账锚点 {} 读取失败：{e}（无法证明台账未被删尾）",
            path.display()
        )
    })?;
    serde_json::from_str(&raw).map_err(|e| format!("台账锚点 {} 解析失败：{e}", path.display()))
}

/// 比较实际状态条目与审计链重算结果，返回首个不一致的字段名。
fn record_diff(actual: &PublishRecord, expected: &PublishRecord) -> Option<&'static str> {
    if actual.execution != expected.execution {
        return Some("execution");
    }
    if actual.url != expected.url {
        return Some("url");
    }
    if actual.detail != expected.detail {
        return Some("detail");
    }
    if actual.at != expected.at {
        return Some("at");
    }
    if actual.slug != expected.slug || actual.platform != expected.platform {
        return Some("slug/platform");
    }
    None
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
        Anchor, GENESIS_SEAL, IGNORE_ENV, Ledger, MAX_ENTRIES, Platform, PlatformStatus,
        PublishRecord, anchor_path, ledger_path, stamp,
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
        assert!(
            ledger.verify_chain().is_ok(),
            "裁剪 entries 后链路重算仍应一致"
        );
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

    #[test]
    fn audit_chain_links_seq_and_prev_seal_and_skips_rejected_writes() {
        let mut ledger = Ledger::default();
        ledger.record(record("a", Platform::Wechat, Execution::Previewed, None));
        ledger.record(record("a", Platform::Wechat, Execution::PackageReady, None));
        ledger.record(record(
            "b",
            Platform::Xhs,
            Execution::Published,
            Some("https://x/1"),
        ));
        assert_eq!(ledger.audit.len(), 3);
        assert_eq!(ledger.audit[0].seq, 1);
        assert_eq!(ledger.audit[0].prev_seal, GENESIS_SEAL);
        assert_eq!(ledger.audit[1].prev_seal, ledger.audit[0].seal);
        assert_eq!(ledger.audit[2].prev_seal, ledger.audit[1].seal);
        assert_ne!(ledger.audit[0].seal, ledger.audit[1].seal);
        assert!(ledger.verify_chain().is_ok());

        ledger.record(record("a", Platform::Wechat, Execution::Previewed, None));
        assert_eq!(ledger.audit.len(), 3, "被拒绝的降级写入不得追加审计链");
        assert!(ledger.verify_chain().is_ok());
    }

    #[test]
    fn anchor_detects_tail_deletion_and_allows_append_only() {
        let mut ledger = Ledger::default();
        for slug in ["a", "b", "c"] {
            ledger.record(record(slug, Platform::Xhs, Execution::Published, None));
        }
        let anchor = ledger.anchor();
        assert_eq!(anchor.len, 3);
        assert_eq!(anchor.head_seal, ledger.audit[2].seal);
        assert!(ledger.verify_against(&anchor).is_ok());

        let mut appended = ledger.clone();
        appended.record(record("d", Platform::Xhs, Execution::Published, None));
        assert!(
            appended.verify_against(&anchor).is_ok(),
            "仅追加且锚点位置未变必须通过"
        );

        let mut truncated = ledger.clone();
        truncated.entries.pop();
        truncated.audit.pop();
        let err = truncated.verify_against(&anchor).unwrap_err();
        assert!(err.contains("长度 2"), "{err}");
        assert!(err.contains("锚点长度 3"), "{err}");

        let forged = Anchor {
            len: 3,
            head_seal: "f".repeat(64),
        };
        let err = ledger.verify_against(&forged).unwrap_err();
        assert!(err.contains("第 3 条"), "{err}");
        assert!(err.contains("锚点封签不一致"), "{err}");
    }

    #[test]
    fn tampering_state_or_chain_fails_and_points_at_the_entry() {
        let mut base = Ledger::default();
        base.record(record(
            "a",
            Platform::Wechat,
            Execution::Published,
            Some("https://mp/1"),
        ));
        base.record(record(
            "b",
            Platform::Xhs,
            Execution::Published,
            Some("https://x/1"),
        ));
        assert!(base.verify_chain().is_ok());

        let mut bad_url = base.clone();
        bad_url.entries[1].url = Some("https://evil/2".to_owned());
        let err = bad_url.verify_chain().unwrap_err();
        assert!(err.contains("slug=b platform=xhs"), "{err}");
        assert!(err.contains("url"), "{err}");

        let mut bad_execution = base.clone();
        bad_execution.entries[0].execution = Execution::Previewed;
        let err = bad_execution.verify_chain().unwrap_err();
        assert!(err.contains("slug=a platform=wechat"), "{err}");
        assert!(err.contains("execution"), "{err}");

        let mut bad_seq = base.clone();
        bad_seq.audit[1].seq = 9;
        let err = bad_seq.verify_chain().unwrap_err();
        assert!(err.contains("第 2 条"), "{err}");
        assert!(err.contains("序号应为 2"), "{err}");

        let mut bad_link = base.clone();
        bad_link.audit[1].prev_seal = GENESIS_SEAL.to_owned();
        let err = bad_link.verify_chain().unwrap_err();
        assert!(err.contains("第 2 条"), "{err}");
        assert!(err.contains("前封签"), "{err}");

        let mut bad_audit_url = base.clone();
        bad_audit_url.audit[0].url = Some("https://evil/1".to_owned());
        let err = bad_audit_url.verify_chain().unwrap_err();
        assert!(err.contains("第 1 条"), "{err}");
        assert!(err.contains("封签与内容不符"), "{err}");
    }

    #[test]
    fn legacy_ledger_reads_with_no_chain_hint_and_migrates_on_write() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("legacy.json");
        let legacy = record(
            "demo",
            Platform::Xhs,
            Execution::Published,
            Some("https://x/1"),
        );
        std::fs::write(
            &path,
            serde_json::json!({ "entries": [legacy] }).to_string(),
        )
        .unwrap();

        let (mut loaded, warning) = Ledger::load(&path);
        let warning = warning.expect("旧格式台账必须给出无链/迁移提示");
        assert!(warning.contains("旧格式"), "{warning}");
        assert!(warning.contains("审计链"), "{warning}");
        assert_eq!(loaded.entries.len(), 1);
        assert!(loaded.audit.is_empty());
        assert!(loaded.verify_chain().unwrap_err().contains("旧格式"));
        assert!(Ledger::verify_saved(&path).is_err());

        loaded.record(record(
            "next",
            Platform::Bili,
            Execution::PackageReady,
            None,
        ));
        assert_eq!(loaded.audit.len(), 2);
        assert_eq!(loaded.audit[0].slug, "demo");
        assert_eq!(loaded.audit[0].prev_seal, GENESIS_SEAL);
        assert_eq!(loaded.audit[1].prev_seal, loaded.audit[0].seal);
        assert!(loaded.verify_chain().is_ok());

        loaded.save(&path).unwrap();
        let (reloaded, warning) = Ledger::load(&path);
        assert!(warning.is_none(), "{warning:?}");
        assert_eq!(reloaded, loaded);
        assert!(Ledger::verify_saved(&path).is_ok());
    }

    #[test]
    fn verify_saved_fails_closed_on_missing_anchor_tamper_and_corruption() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".moonpub").join("publish-ledger.json");
        let mut ledger = Ledger::default();
        ledger.record(record(
            "demo",
            Platform::Wechat,
            Execution::Published,
            Some("https://mp/1"),
        ));
        ledger.save(&path).unwrap();
        assert!(anchor_path(&path).exists());
        assert!(anchor_path(&path).ends_with("publish-ledger.anchor.json"));
        assert!(Ledger::verify_saved(&path).is_ok());

        let raw = std::fs::read_to_string(&path).unwrap();
        let mut value: serde_json::Value = serde_json::from_str(&raw).unwrap();
        value["entries"][0]["url"] = serde_json::json!("https://evil/1");
        std::fs::write(&path, serde_json::to_string_pretty(&value).unwrap()).unwrap();
        let (loaded, warning) = Ledger::load(&path);
        assert_eq!(loaded.entries.len(), 1, "读入阶段不得因篡改清空条目");
        let warning = warning.expect("篡改后的台账读入时必须给出校验失败警告");
        assert!(warning.contains("校验失败"), "{warning}");
        let err = Ledger::verify_saved(&path).unwrap_err();
        assert!(err.contains("slug=demo"), "{err}");
        assert!(err.contains("url"), "{err}");

        ledger.save(&path).unwrap();
        std::fs::remove_file(anchor_path(&path)).unwrap();
        let err = Ledger::verify_saved(&path).unwrap_err();
        assert!(err.contains("锚点"), "{err}");

        ledger.save(&path).unwrap();
        std::fs::write(anchor_path(&path), "{broken").unwrap();
        let err = Ledger::verify_saved(&path).unwrap_err();
        assert!(err.contains("解析失败"), "{err}");

        std::fs::write(&path, "{broken").unwrap();
        let err = Ledger::verify_saved(&path).unwrap_err();
        assert!(err.contains("解析失败"), "{err}");
    }
}
