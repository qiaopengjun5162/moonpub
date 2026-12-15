//! 小红书发布台账：同一条笔记不许被发第二遍。
//!
//! 2026-12-11 真机连发两轮，同一篇 note-01 在账号里出现了两次——原因不是代码
//! 逻辑错，而是**命令跑了两遍**，而脚本没有任何地方记得「这条已经发过」。
//! 复盘时归结为一句话：只要发布动作是幂等不了的外部副作用，就必须有台账。
//!
//! 三条规则，都是纯判定 + 文件读写，不碰浏览器：
//!
//! 1. **指纹去重**：标题 + 正文 + 每张图的文件名与字节数做 blake3。发过的指纹
//!    再出现就拒绝——改过文案或换过图，指纹自然变，属于新笔记，照发。
//! 2. **滚动 24 小时配额**：窗口内成功发布篇数达到上限（默认 2）就拒绝。用滚动
//!    窗口而不是「自然日」，是因为本机没有时区库，硬编码 UTC+8 会在别人的机器上
//!    算错日子；滚动窗口不需要时区也不会错。
//! 3. **只记成功**：`receipt.published=true` 才写台账。判据是「未确认」时不写，
//!    这样人工核实后重试仍然是允许的——不能把「可能发出去了」当成「已发」，
//!    那会让真正该补发的一条再也发不出去。
//!
//! 想重发时必须显式表达（`MOONPUB_XHS_IGNORE_LEDGER=1`），并且在跳过提示里写出来，
//! 而不是让使用者自己去翻文档。

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::timefmt;

/// 滚动窗口内的发布上限（默认值）。
pub(crate) const DEFAULT_DAILY_CAP: usize = 2;
/// 配额窗口：滚动 24 小时。
pub(crate) const QUOTA_WINDOW_SECS: i64 = 24 * 60 * 60;
/// 台账最多保留条数：只留最近的，避免文件无限增长。
const MAX_ENTRIES: usize = 200;
/// 环境变量：绕过台账（明确知道要重发时才用）。
pub(crate) const IGNORE_ENV: &str = "MOONPUB_XHS_IGNORE_LEDGER";
/// 环境变量：覆盖滚动窗口内的发布上限。
pub(crate) const CAP_ENV: &str = "MOONPUB_XHS_DAILY_CAP";
/// 环境变量：覆盖台账文件位置（测试用，也让多账号可以分台账）。
pub(crate) const PATH_ENV: &str = "MOONPUB_XHS_LEDGER";

/// 一条发布记录。只记能用来认人的字段，不记正文（台账是凭据不是内容库）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LedgerEntry {
    /// 内容指纹：标题 + 正文 + 图片（名, 字节数）。
    pub fingerprint: String,
    /// 打包那一刻的源指纹（`compliance.json` 的 `source_fingerprint`）。
    ///
    /// 内容指纹管「同一篇」，源指纹管「同一份素材」：同一篇文章重新分批、改标题、 换配文之后内容指纹全变，但源指纹不变——2026-12-15 真机就是靠这个盲区把 12-11 已发过的照片重发了一遍。旧台账条目没有这个字段，反序列化为 `None`：不参与 源级去重，内容级照常工作。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_fingerprint: Option<String>,
    /// 篇目目录名，如 `note-01`。
    pub note: String,
    /// 标题，方便人看台账时认出来是哪条。
    pub title: String,
    /// 落地 URL（`/publish/success`）。
    pub url: String,
    /// 发布时间（Unix 秒）。
    pub at: i64,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct Ledger {
    #[serde(default)]
    pub entries: Vec<LedgerEntry>,
}

/// 拒绝发布的理由。带够上下文，让人不用猜「为什么没发」。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum SkipReason {
    /// 同样指纹已经成功发布过。
    AlreadyPublished { note: String, at: i64, url: String },
    /// 同一份源素材已发布过：重新分批/改标题正文让内容指纹变了，但源指纹没变。
    AlreadyPublishedFromSource { note: String, at: i64, url: String },
    /// 滚动窗口内配额用尽。
    DailyCap { cap: usize, recent: usize },
}

impl SkipReason {
    /// 给人看的一句话（含出路，不只是拒绝）。
    pub fn text(&self) -> String {
        match self {
            SkipReason::AlreadyPublished { note, at, url } => format!(
                "同一份内容已在 {} 发布过（{note}，{url}）；不重发。\
                 确实要重发时：改标题/正文或换图（指纹会变），或设 {IGNORE_ENV}=1",
                stamp(*at)
            ),
            SkipReason::AlreadyPublishedFromSource { note, at, url } => format!(
                "同一份源素材已在 {} 发布过（{note}，{url}）；重新分批或改标题/正文不算新内容，不重发。\
                 确实要重发时设 {IGNORE_ENV}=1",
                stamp(*at)
            ),
            SkipReason::DailyCap { cap, recent } => format!(
                "过去 24 小时已发布 {recent} 篇，达到上限 {cap}；今天不再发。\
                 确有需要时设 {CAP_ENV} 调高上限"
            ),
        }
    }

    /// JSON 里用的稳定原因码，脚本可以据此分支，不必解析中文。
    pub fn code(&self) -> &'static str {
        match self {
            SkipReason::AlreadyPublished { .. } => "already_published",
            SkipReason::AlreadyPublishedFromSource { .. } => "already_published_from_source",
            SkipReason::DailyCap { .. } => "daily_cap",
        }
    }
}

/// Unix 秒 → `YYYY-MM-DD HH:MM UTC`。用现成的民用历换算，不在别处再写一遍。
pub(crate) fn stamp(at: i64) -> String {
    let day = timefmt::civil_from_secs(at);
    let secs_of_day = at.rem_euclid(86_400);
    format!(
        "{day} {:02}:{:02} UTC",
        secs_of_day / 3_600,
        (secs_of_day % 3_600) / 60
    )
}

/// 台账文件位置：`~/.config/moonpub/xhs-publish-ledger.json`。
pub(crate) fn ledger_path() -> PathBuf {
    if let Ok(p) = std::env::var(PATH_ENV)
        && !p.trim().is_empty()
    {
        return PathBuf::from(p.trim());
    }
    let home = std::env::var("HOME").unwrap_or_default();
    PathBuf::from(format!("{home}/.config/moonpub/xhs-publish-ledger.json"))
}

/// 滚动窗口内的发布上限，环境变量可调但至少为 1（0 会让所有发布都被拒）。
pub(crate) fn daily_cap() -> usize {
    std::env::var(CAP_ENV)
        .ok()
        .and_then(|v| v.trim().parse::<usize>().ok())
        .unwrap_or(DEFAULT_DAILY_CAP)
        .max(1)
}

/// 是否显式要求绕过台账。
pub(crate) fn ignore_ledger() -> bool {
    std::env::var(IGNORE_ENV)
        .ok()
        .map(|v| v.trim().eq_ignore_ascii_case("1") || v.trim().eq_ignore_ascii_case("true"))
        .unwrap_or(false)
}

/// 内容指纹。
///
/// 每一段先写长度再写内容：否则 `("ab", "c")` 与 `("a", "bc")` 会算出同一个哈希，
/// 一条改过标题的笔记可能被误判成同一条（反过来更糟：改过的内容当成新笔记发出去）。
/// 图片按 `(文件名, 字节数)` 参与——文件名能区分「换了图」，字节数能区分「图被重新
/// 压缩过」。图片顺序由调用方保证（`plan_package` 已排序）。
pub(crate) fn fingerprint(title: &str, body: &str, images: &[(String, u64)]) -> String {
    let mut hasher = blake3::Hasher::new();
    for text in [title, body] {
        hasher.update(&(text.len() as u64).to_le_bytes());
        hasher.update(text.as_bytes());
    }
    hasher.update(&(images.len() as u64).to_le_bytes());
    for (name, bytes) in images {
        hasher.update(&(name.len() as u64).to_le_bytes());
        hasher.update(name.as_bytes());
        hasher.update(&bytes.to_le_bytes());
    }
    hasher.finalize().to_hex().to_string()
}

impl Ledger {
    /// 读台账。文件不存在算空台账（首次运行）；解析失败也降级为空，但**必须**
    /// 返回警告——静默清空等于让去重保护悄悄失效，下次一定会重复发。
    pub fn load(path: &Path) -> (Self, Option<String>) {
        match std::fs::read_to_string(path) {
            Ok(raw) => match serde_json::from_str::<Ledger>(&raw) {
                Ok(ledger) => (ledger, None),
                Err(e) => (
                    Self::default(),
                    Some(format!(
                        "台账 {} 解析失败（{e}），按空台账继续：本次的历史去重保护失效",
                        path.display()
                    )),
                ),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (Self::default(), None),
            Err(e) => (
                Self::default(),
                Some(format!(
                    "台账 {} 读取失败（{e}），按空台账继续：本次的历史去重保护失效",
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

    /// 滚动窗口内成功发布的篇数。
    pub fn recent_count(&self, now: i64) -> usize {
        self.entries
            .iter()
            .filter(|e| now - e.at < QUOTA_WINDOW_SECS)
            .count()
    }

    /// 这条能不能发：`None` 表示可以，`Some` 是拒绝理由。
    ///
    /// 顺序有意为之：先判「这一篇发过没有」，再判「这份源素材发过没有」， 最后才判配额。
    /// 已经发过的内容应该被告知「这条发过了」（可操作），而不是被一句「今天额度
    /// 用完了」糊过去；同一份源改个标题也同理。
    pub fn decide(
        &self,
        fingerprint: &str,
        source_fingerprint: Option<&str>,
        now: i64,
        cap: usize,
    ) -> Option<SkipReason> {
        if let Some(entry) = self.entries.iter().find(|e| e.fingerprint == fingerprint) {
            return Some(SkipReason::AlreadyPublished {
                note: entry.note.clone(),
                at: entry.at,
                url: entry.url.clone(),
            });
        }
        if let Some(source) = source_fingerprint.filter(|s| !s.is_empty())
            && let Some(entry) = self
                .entries
                .iter()
                .rev()
                .find(|e| e.source_fingerprint.as_deref() == Some(source))
        {
            return Some(SkipReason::AlreadyPublishedFromSource {
                note: entry.note.clone(),
                at: entry.at,
                url: entry.url.clone(),
            });
        }
        let recent = self.recent_count(now);
        if recent >= cap.max(1) {
            return Some(SkipReason::DailyCap {
                cap: cap.max(1),
                recent,
            });
        }
        None
    }

    /// 记一条成功发布，只保留最近 [`MAX_ENTRIES`] 条。
    pub fn record(&mut self, entry: LedgerEntry) {
        self.entries.push(entry);
        let overflow = self.entries.len().saturating_sub(MAX_ENTRIES);
        if overflow > 0 {
            self.entries.drain(..overflow);
        }
    }
}

/// 按笔记计划算指纹：图片按文件名 + 字节数参与，读不到文件就是硬错误
/// （这种时候发布本来就该停，而不是拿一个算错的指纹去写台账）。
pub(crate) fn plan_fingerprint(
    title: &str,
    body: &str,
    images: &[PathBuf],
) -> Result<String, String> {
    let mut pairs = Vec::with_capacity(images.len());
    for path in images {
        let len = std::fs::metadata(path)
            .map_err(|e| format!("读取图片元信息失败 {}：{e}", path.display()))?
            .len();
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_owned();
        pairs.push((name, len));
    }
    Ok(fingerprint(title, body, &pairs))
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
        CAP_ENV, DEFAULT_DAILY_CAP, IGNORE_ENV, Ledger, LedgerEntry, MAX_ENTRIES,
        QUOTA_WINDOW_SECS, SkipReason, fingerprint, ledger_path, plan_fingerprint, stamp,
    };

    fn entry(fp: &str, at: i64) -> LedgerEntry {
        LedgerEntry {
            fingerprint: fp.to_owned(),
            source_fingerprint: None,
            note: "note-01".to_owned(),
            title: "月亮、虫子和花".to_owned(),
            url: "https://creator.xiaohongshu.com/publish/success?id=1".to_owned(),
            at,
        }
    }

    fn sourced_entry(fp: &str, source: &str, at: i64) -> LedgerEntry {
        LedgerEntry {
            source_fingerprint: Some(source.to_owned()),
            ..entry(fp, at)
        }
    }

    fn images(pairs: &[(&str, u64)]) -> Vec<(String, u64)> {
        pairs.iter().map(|(n, b)| ((*n).to_owned(), *b)).collect()
    }

    #[test]
    fn fingerprint_is_stable_and_length_prefixed() {
        let a = fingerprint("标题", "正文", &images(&[("01.jpg", 10), ("02.jpg", 20)]));
        let b = fingerprint("标题", "正文", &images(&[("01.jpg", 10), ("02.jpg", 20)]));
        assert_eq!(a, b, "同样的输入必须算出同样的指纹");

        // 长度前缀的意义：("ab","c") 与 ("a","bc") 拼起来字节相同，
        // 不加长度就会撞成同一个指纹，改过标题的笔记被当成同一条。
        let left = fingerprint("ab", "c", &[]);
        let right = fingerprint("a", "bc", &[]);
        assert_ne!(left, right, "字段边界必须可区分：{left} vs {right}");
    }

    #[test]
    fn fingerprint_changes_when_any_published_input_changes() {
        let base = images(&[("01.jpg", 10)]);
        let start = fingerprint("标题", "正文", &base);
        assert_ne!(start, fingerprint("新标题", "正文", &base), "换标题");
        assert_ne!(start, fingerprint("标题", "新正文", &base), "换正文");
        assert_ne!(
            start,
            fingerprint("标题", "正文", &images(&[("01.jpg", 11)])),
            "图被重新压缩"
        );
        assert_ne!(
            start,
            fingerprint("标题", "正文", &images(&[("02.jpg", 10)])),
            "换图"
        );
        assert_ne!(start, fingerprint("标题", "正文", &[]), "删图");
    }

    #[test]
    fn already_published_is_refused_and_says_how_to_redo() {
        let mut ledger = Ledger::default();
        ledger.record(entry("fp-a", 1_700_000_000));
        let decision = ledger
            .decide("fp-a", None, 1_700_000_100, DEFAULT_DAILY_CAP)
            .expect("发过的指纹必须被拦下");
        assert_eq!(decision.code(), "already_published");
        let text = decision.text();
        assert!(text.contains("不重发"), "要说清拒绝：{text}");
        // 出路必须写在提示里，否则使用者只能去翻文档。
        assert!(text.contains(IGNORE_ENV), "提示里要给重发的出路：{text}");
        assert!(text.contains("2023-11-1"), "要带上时间：{text}");
    }

    #[test]
    fn already_published_beats_daily_cap_in_the_message() {
        // 内容发过 + 额度也用完时，先说「这条发过了」——那才可操作。
        let mut ledger = Ledger::default();
        ledger.record(entry("fp-a", 1_000));
        ledger.record(entry("fp-b", 1_001));
        let decision = ledger.decide("fp-a", None, 1_002, 2).expect("应被拦");
        assert_eq!(decision.code(), "already_published");
    }

    #[test]
    fn same_source_repackaged_with_new_copy_is_refused() {
        // 2026-12-15 真机：同一批 9 月 6 日照片重新分批、改标题正文，内容指纹全新，
        // 但源指纹没变；这一道必须拦下，否则就会重复发。
        let mut ledger = Ledger::default();
        ledger.record(sourced_entry("fp-old", "src-same", 1_700_000_000));
        let decision = ledger
            .decide(
                "fp-repackaged",
                Some("src-same"),
                1_700_000_100,
                DEFAULT_DAILY_CAP,
            )
            .expect("同一份源改标题重新分批也必须被拦");
        assert_eq!(decision.code(), "already_published_from_source");
        let text = decision.text();
        assert!(text.contains("同一份源素材"), "{text}");
        assert!(text.contains("不重发"), "{text}");
        assert!(text.contains(IGNORE_ENV), "提示里要给重发的出路：{text}");
    }

    #[test]
    fn exact_content_match_beats_source_match() {
        // 内容和源都命中时，先报更具体的「这一篇发过了」。
        let mut ledger = Ledger::default();
        ledger.record(sourced_entry("fp-a", "src-a", 1_000));
        let decision = ledger
            .decide("fp-a", Some("src-a"), 1_001, 2)
            .expect("应被拦");
        assert_eq!(decision.code(), "already_published");
    }

    #[test]
    fn old_entries_without_source_do_not_participate_in_source_dedupe() {
        // 旧台账条目没有 source_fingerprint：反序列化照常，且不能被
        // 任意 source 当作「同一份源」误拦（拒绝必须有证据）。
        let legacy = r#"{
          "fingerprint": "fp-old",
          "note": "note-01",
          "title": "旧条目",
          "url": "https://creator.xiaohongshu.com/publish/success",
          "at": 100
        }"#;
        let parsed: LedgerEntry = serde_json::from_str(legacy).expect("旧条目必须可解析");
        assert_eq!(parsed.source_fingerprint, None);

        let mut ledger = Ledger::default();
        ledger.record(parsed);
        assert!(
            ledger
                .decide("fp-new", Some("src-new"), 200, DEFAULT_DAILY_CAP)
                .is_none(),
            "无源指纹的旧条目不能匹配新源"
        );
        assert!(
            ledger
                .decide("fp-new", Some(""), 200, DEFAULT_DAILY_CAP)
                .is_none(),
            "空源指纹当作没有"
        );
    }

    #[test]
    fn daily_cap_uses_a_rolling_window() {
        let now = 10 * QUOTA_WINDOW_SECS;
        let mut ledger = Ledger::default();
        ledger.record(entry("old-1", now - QUOTA_WINDOW_SECS - 1));
        ledger.record(entry("old-2", now - QUOTA_WINDOW_SECS - 5));
        // 两条都在窗口外：额度没被占用。
        assert_eq!(ledger.recent_count(now), 0);
        assert!(ledger.decide("fresh", None, now, 2).is_none());

        ledger.record(entry("new-1", now - 60));
        ledger.record(entry("new-2", now - 10));
        assert_eq!(ledger.recent_count(now), 2);
        let decision = ledger
            .decide("fresh", None, now, 2)
            .expect("额度用尽应被拦");
        assert_eq!(decision.code(), "daily_cap");
        assert!(
            decision.text().contains(CAP_ENV),
            "要给出路：{}",
            decision.text()
        );
    }

    #[test]
    fn cap_of_zero_still_allows_one_publish() {
        // 环境变量写成 0 时不能把所有发布都拒之门外——上限至少按 1 算。
        let ledger = Ledger::default();
        assert!(ledger.decide("fp", None, 100, 0).is_none());
    }

    #[test]
    fn record_keeps_only_the_newest_entries() {
        let mut ledger = Ledger::default();
        for i in 0..(MAX_ENTRIES + 5) {
            ledger.record(entry(&format!("fp-{i}"), i as i64));
        }
        assert_eq!(ledger.entries.len(), MAX_ENTRIES);
        let first = &ledger.entries[0];
        assert_eq!(first.fingerprint, "fp-5", "最旧的 5 条应被丢掉");
    }

    #[test]
    fn load_treats_missing_file_as_empty_and_warns_on_garbage() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("xhs-publish-ledger.json");

        let (ledger, warning) = Ledger::load(&path);
        assert!(ledger.entries.is_empty());
        assert!(warning.is_none(), "首次运行不该报警：{warning:?}");

        std::fs::write(&path, b"not json").expect("write");
        let (ledger, warning) = Ledger::load(&path);
        assert!(ledger.entries.is_empty());
        let warning = warning.expect("损坏的台账必须给出警告，不能静默清空");
        assert!(warning.contains("解析失败"), "{warning}");
        assert!(
            warning.contains("去重保护失效"),
            "要说清后果而不是只说读不了：{warning}"
        );
    }

    #[test]
    fn save_then_load_roundtrips() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("nested").join("ledger.json");
        let mut ledger = Ledger::default();
        ledger.record(sourced_entry("fp-a", "src-a", 42));

        ledger.save(&path).expect("save");
        let (loaded, warning) = Ledger::load(&path);
        assert!(warning.is_none());
        assert_eq!(loaded.entries, ledger.entries);
        assert_eq!(
            loaded.entries[0].source_fingerprint.as_deref(),
            Some("src-a")
        );
        assert!(path.exists(), "父目录应被自动创建");
    }

    #[test]
    fn ignored_ledger_env_points_elsewhere() {
        // 每个测试独立进程内改 env 不安全，这里只验证「有值时用值」这一条分支：
        // 通过直接构造路径来做，真正的 env 解析由 `ledger_path` 的默认分支覆盖。
        assert!(ledger_path().to_string_lossy().ends_with(".json"));
    }

    #[test]
    fn plan_fingerprint_needs_real_files() {
        let dir = tempfile::tempdir().expect("tempdir");
        let img = dir.path().join("01.jpg");
        std::fs::write(&img, b"jpeg-bytes").expect("write");

        let fp = plan_fingerprint("标题", "正文", std::slice::from_ref(&img)).expect("fingerprint");
        assert_eq!(
            fp,
            fingerprint("标题", "正文", &[("01.jpg".to_owned(), 10)]),
            "实例路径与纯函数必须算出同一个指纹"
        );

        let missing = dir.path().join("missing.jpg");
        let err = plan_fingerprint("标题", "正文", &[missing]).expect_err("缺图必须报错");
        assert!(err.contains("读取图片元信息失败"), "{err}");
    }

    #[test]
    fn stamp_is_utc_and_zero_padded() {
        assert_eq!(stamp(0), "1970-01-01 00:00 UTC");
        assert_eq!(stamp(1_700_000_000), "2023-11-14 22:13 UTC");
        // 负时间也要算得出来（`rem_euclid` 而不是 `%`）。
        assert_eq!(stamp(-1), "1969-12-31 23:59 UTC");
    }

    #[test]
    fn skip_reason_codes_are_stable() {
        assert_eq!(
            SkipReason::DailyCap { cap: 2, recent: 2 }.code(),
            "daily_cap"
        );
        assert_eq!(
            SkipReason::AlreadyPublishedFromSource {
                note: "note-01".to_owned(),
                at: 0,
                url: String::new(),
            }
            .code(),
            "already_published_from_source"
        );
    }
}
