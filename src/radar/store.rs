use std::fs;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::{
    error::AppError,
    json_util::{
        escape_json, extract_json_optional_string, extract_json_optional_u64, extract_json_string,
    },
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrendSample {
    pub platform: String,
    pub keyword: String,
    pub title: String,
    pub url: Option<String>,
    pub author: Option<String>,
    pub likes: Option<u64>,
    pub collects: Option<u64>,
    pub comments: Option<u64>,
    /// 播放量 / 浏览量。**不参与** `engagement_score`：它是累计曝光、不是单条内容的
    /// 互动，混进加权会让「老爆款」永远压过「正在起势的新内容」。增速计算
    /// （`radar velocity`）单独读它。
    pub views: Option<u64>,
    /// 账号粉丝数，用于 `radar lowfans` 的低粉筛选；缺失时如实计入 skipped，不当 0。
    pub followers: Option<u64>,
    /// 账号日常阅读基线（历史平均阅读量），`radar lowfans` 用它算爆发倍率。
    pub account_read_base: Option<u64>,
    pub source: String,
    /// 这条快照写进 `trends.jsonl` 的时刻（Unix epoch 秒）。
    ///
    /// `None` 只出现在 2026-12 之前写入的旧行里——那些行没有这个字段，读回来就是
    /// `None`，`radar velocity` 会把它们归到「无法计算」而不是当 0 处理。
    pub captured_at: Option<u64>,
}

/// Weights for engagement scoring: likes count 1x, collects 2x, comments 3x.
/// Comments weighted highest because they reflect deeper engagement than passive likes.
const COLLECT_WEIGHT: u64 = 2;
const COMMENT_WEIGHT: u64 = 3;

impl TrendSample {
    pub(crate) fn engagement_score(&self) -> u64 {
        self.likes.unwrap_or(0)
            + self.collects.unwrap_or(0) * COLLECT_WEIGHT
            + self.comments.unwrap_or(0) * COMMENT_WEIGHT
    }

    pub(crate) fn to_json_line(&self) -> String {
        let fields = [
            json_string_field("platform", &self.platform),
            json_string_field("keyword", &self.keyword),
            json_string_field("title", &self.title),
            json_optional_string_field("url", self.url.as_deref()),
            json_optional_string_field("author", self.author.as_deref()),
            json_optional_u64_field("likes", self.likes),
            json_optional_u64_field("collects", self.collects),
            json_optional_u64_field("comments", self.comments),
            json_optional_u64_field("views", self.views),
            json_optional_u64_field("followers", self.followers),
            json_optional_u64_field("account_read_base", self.account_read_base),
            json_string_field("source", &self.source),
            json_optional_u64_field("captured_at", self.captured_at),
        ];
        format!("{{{}}}", fields.join(","))
    }

    pub(crate) fn from_json_line(line: &str) -> Option<Self> {
        Some(Self {
            platform: extract_json_string(line, "platform")?,
            keyword: extract_json_string(line, "keyword")?,
            title: extract_json_string(line, "title")?,
            url: extract_json_optional_string(line, "url"),
            author: extract_json_optional_string(line, "author"),
            likes: extract_json_optional_u64(line, "likes"),
            collects: extract_json_optional_u64(line, "collects"),
            comments: extract_json_optional_u64(line, "comments"),
            views: extract_json_optional_u64(line, "views"),
            followers: extract_json_optional_u64(line, "followers"),
            account_read_base: extract_json_optional_u64(line, "account_read_base"),
            source: extract_json_string(line, "source")?,
            captured_at: extract_json_optional_u64(line, "captured_at"),
        })
    }
}

pub fn add_trend_sample(articles_dir: &Path, sample: &TrendSample) -> Result<String, AppError> {
    let path = trend_store_path(articles_dir);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|source| AppError::Io {
            path: parent.to_path_buf(),
            source,
        })?;
    }

    // 写入时补采集时刻：`radar add` / `radar import` / `radar scrape` 都不带时间戳
    // 参数，调用方给 None 就由这里盖上「入库时刻」。显式给了值（测试构造历史快照、
    // 将来若有回填工具）就原样保留，绝不覆盖。
    let mut stamped;
    let sample = if sample.captured_at.is_none() {
        stamped = sample.clone();
        stamped.captured_at = now_epoch_secs();
        &stamped
    } else {
        sample
    };

    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .map_err(|source| AppError::Io {
            path: path.clone(),
            source,
        })?;
    writeln!(file, "{}", sample.to_json_line()).map_err(|source| AppError::Io {
        path: path.clone(),
        source,
    })?;

    Ok(format!("added trend sample to {}", path.display()))
}

/// 当前 Unix epoch 秒。系统时钟早于 epoch 时返回 `None` 而不是 panic。
fn now_epoch_secs() -> Option<u64> {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .map(|elapsed| elapsed.as_secs())
}

pub fn list_trend_samples(
    articles_dir: &Path,
    platform: &Option<String>,
    keyword: &Option<String>,
) -> Result<String, AppError> {
    let path = trend_store_path(articles_dir);
    if !path.exists() {
        return Ok("trend samples\n  (empty)".to_owned());
    }

    let content = fs::read_to_string(&path).map_err(|source| AppError::Io {
        path: path.clone(),
        source,
    })?;

    let mut rows = Vec::new();
    for line in content.lines().filter(|line| !line.trim().is_empty()) {
        if let Some(sample) = TrendSample::from_json_line(line) {
            if let Some(expected) = platform
                && &sample.platform != expected
            {
                continue;
            }
            if let Some(expected) = keyword
                && &sample.keyword != expected
            {
                continue;
            }
            rows.push(sample);
        }
    }

    Ok(format_trend_samples(&rows))
}

pub(crate) fn load_all_samples(path: &Path) -> Result<Vec<TrendSample>, AppError> {
    let samples = load_all_samples_raw(path)?;

    // 同一条热点会被反复抓取：定时任务重跑、手动重试、或同一标题出现在多个来源页。
    // analyze / suggest 都从这里取样本排 top-N，不去重就会让同一条占掉多个坑位，
    // 把真正不同的选题挤出榜单。抓取端 extract_from_html 只在同一页内按 title 去重，
    // 跨抓取的去重只能在读视图做——写入端去重会挡掉「互动数随时间上涨的重跑更新」，
    // 那些历史值是真实数据，不该丢。
    //
    // key 用 (platform, title)：与抓取端的 title 判据一致，同时不让不同平台互相挤压
    // （消费端虽有 platform filter，键上带上更稳妥）。重复时「位置取首次、内容取最新」：
    // 位置稳定可读，而 jsonl 是 append-only，后写的互动数更接近当前值。
    // HashMap 只用来查索引、从不迭代，所以输出顺序完全由正序扫描决定，不会随机化。
    let mut positions: std::collections::HashMap<(String, String), usize> =
        std::collections::HashMap::new();
    let mut deduped: Vec<TrendSample> = Vec::with_capacity(samples.len());
    for s in samples {
        let key = (s.platform.clone(), s.title.clone());
        if let Some(&idx) = positions.get(&key) {
            deduped[idx] = s; // 首次位置不变，内容换成最新那条
        } else {
            positions.insert(key, deduped.len());
            deduped.push(s);
        }
    }
    Ok(deduped)
}

/// 原始读：每一行都保留，**不**按 `(platform, title)` 折叠。
///
/// `load_all_samples` 的去重是为 analyze / suggest 的 top-N 榜单准备的，但增速计算
/// 恰恰要靠「同一条热点的多次快照」——折叠成最新一条就把 T0 丢了。这里只做一件事：
/// 把 JSONL 原样读成样本，解析不了的行照旧跳过。
pub(crate) fn load_all_samples_raw(path: &Path) -> Result<Vec<TrendSample>, AppError> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let content = fs::read_to_string(path).map_err(|source| AppError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    Ok(content
        .lines()
        .filter(|line| !line.trim().is_empty())
        .filter_map(TrendSample::from_json_line)
        .collect())
}

pub(crate) fn trend_store_path(articles_dir: &Path) -> PathBuf {
    articles_dir.join(".moonpub").join("trends.jsonl")
}

fn json_string_field(name: &str, value: &str) -> String {
    format!("\"{name}\":\"{}\"", escape_json(value))
}

fn json_optional_string_field(name: &str, value: Option<&str>) -> String {
    value.map_or_else(
        || format!("\"{name}\":null"),
        |value| json_string_field(name, value),
    )
}

fn json_optional_u64_field(name: &str, value: Option<u64>) -> String {
    value.map_or_else(
        || format!("\"{name}\":null"),
        |value| format!("\"{name}\":{value}"),
    )
}

pub(crate) fn format_trend_samples(samples: &[TrendSample]) -> String {
    let mut output = String::from("trend samples\n");
    if samples.is_empty() {
        output.push_str("  (empty)");
        return output;
    }

    for sample in samples {
        output.push_str(&format!(
            "  [{}] {} | {}",
            sample.platform, sample.keyword, sample.title
        ));
        if let Some(likes) = sample.likes {
            output.push_str(&format!(" | likes={likes}"));
        }
        if let Some(collects) = sample.collects {
            output.push_str(&format!(" | collects={collects}"));
        }
        if let Some(comments) = sample.comments {
            output.push_str(&format!(" | comments={comments}"));
        }
        if let Some(views) = sample.views {
            output.push_str(&format!(" | views={views}"));
        }
        if let Some(followers) = sample.followers {
            output.push_str(&format!(" | followers={followers}"));
        }
        if let Some(base) = sample.account_read_base {
            output.push_str(&format!(" | base={base}"));
        }
        if let Some(url) = &sample.url {
            output.push_str(&format!(" | {url}"));
        }
        output.push('\n');
    }
    output.trim_end().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> TrendSample {
        TrendSample {
            platform: "xhs".into(),
            keyword: "rust".into(),
            title: "用 Rust 重写渲染管线".into(),
            url: None,
            author: None,
            likes: None,
            collects: None,
            comments: None,
            views: None,
            followers: None,
            account_read_base: None,
            source: "scrape".into(),
            captured_at: None,
        }
    }

    // ── engagement_score：加权求和契约 ──────────────────────────────
    #[test]
    fn engagement_score_all_none_is_zero() {
        assert_eq!(sample().engagement_score(), 0);
    }

    #[test]
    fn engagement_score_applies_weights() {
        let s = TrendSample {
            likes: Some(10),
            collects: Some(5),
            comments: Some(2),
            ..sample()
        };
        // likes 1x + collects 2x + comments 3x
        assert_eq!(s.engagement_score(), 10 + 5 * 2 + 2 * 3);
    }

    #[test]
    fn engagement_score_comments_weighted_highest() {
        let s = TrendSample {
            likes: Some(1),
            collects: Some(1),
            comments: Some(1),
            ..sample()
        };
        assert_eq!(s.engagement_score(), 1 + 2 + 3);
    }

    /// `views` 是累计曝光，不是单条内容的互动：混进加权会让老爆款永远压过正在起势的
    /// 新内容，`radar analyze` / `suggest` 的排序口径也会悄悄变掉。增速（`radar velocity`）
    /// 单独读它，不走这个分数。
    #[test]
    fn views_never_enter_the_engagement_score() {
        let without = sample();
        let with = TrendSample {
            views: Some(1_000_000),
            ..sample()
        };
        assert_eq!(without.engagement_score(), with.engagement_score());
        assert_eq!(with.engagement_score(), 0);
    }

    // ── to_json_line ↔ from_json_line 往返 ─────────────────────────
    #[test]
    fn round_trip_without_optionals() {
        let s = sample();
        let back = TrendSample::from_json_line(&s.to_json_line()).expect("round-trip");
        assert_eq!(s, back);
    }

    #[test]
    fn round_trip_with_all_optionals() {
        let s = TrendSample {
            url: Some("https://example.com/a".into()),
            author: Some("月梁".into()),
            likes: Some(42),
            collects: Some(7),
            comments: Some(3),
            ..sample()
        };
        let back = TrendSample::from_json_line(&s.to_json_line()).expect("round-trip");
        assert_eq!(s, back);
    }

    #[test]
    fn round_trip_preserves_escaped_quotes() {
        let s = TrendSample {
            platform: "a\"b".into(),
            keyword: "k\"w".into(),
            title: "他说 \"hi\" 然后离开".into(),
            source: "s\"rc".into(),
            ..sample()
        };
        let back = TrendSample::from_json_line(&s.to_json_line()).expect("round-trip");
        assert_eq!(s, back);
    }

    // ── from_json_line 故障注入 ─────────────────────────────────────
    #[test]
    fn from_json_line_missing_required_field_is_none() {
        // 缺 source（必填）→ 应回退 None
        let partial = "{\"platform\":\"xhs\",\"keyword\":\"rust\",\"title\":\"t\"}";
        assert!(TrendSample::from_json_line(partial).is_none());
    }

    #[test]
    fn from_json_line_empty_string_is_none() {
        assert!(TrendSample::from_json_line("").is_none());
    }

    #[test]
    fn from_json_line_garbage_is_none() {
        assert!(TrendSample::from_json_line("not json at all").is_none());
    }

    // ── 字段构造器 ─────────────────────────────────────────────────
    #[test]
    fn json_string_field_escapes_quotes() {
        assert_eq!(
            json_string_field("name", "he\"llo"),
            "\"name\":\"he\\\"llo\""
        );
    }

    #[test]
    fn json_string_field_escapes_backslash_and_newline() {
        assert_eq!(json_string_field("k", "a\\b\nc"), "\"k\":\"a\\\\b\\nc\"");
    }

    #[test]
    fn json_optional_string_field_none_is_null() {
        assert_eq!(json_optional_string_field("url", None), "\"url\":null");
    }

    #[test]
    fn json_optional_string_field_some_reuses_string_field() {
        assert_eq!(
            json_optional_string_field("author", Some("me")),
            "\"author\":\"me\""
        );
    }

    #[test]
    fn json_optional_u64_field_none_is_null() {
        assert_eq!(json_optional_u64_field("likes", None), "\"likes\":null");
    }

    #[test]
    fn json_optional_u64_field_some_renders_number() {
        assert_eq!(json_optional_u64_field("likes", Some(99)), "\"likes\":99");
    }

    // ── format_trend_samples 边界 ──────────────────────────────────
    #[test]
    fn format_empty_is_labeled_empty() {
        assert_eq!(format_trend_samples(&[]), "trend samples\n  (empty)");
    }

    #[test]
    fn format_one_row_without_optionals() {
        let out = format_trend_samples(&[sample()]);
        assert_eq!(out, "trend samples\n  [xhs] rust | 用 Rust 重写渲染管线");
    }

    #[test]
    fn format_one_row_with_all_optionals() {
        let s = TrendSample {
            url: Some("https://x.com".into()),
            author: Some("月梁".into()),
            likes: Some(10),
            collects: Some(4),
            comments: Some(2),
            followers: Some(320),
            account_read_base: Some(137),
            ..sample()
        };
        let out = format_trend_samples(&[s]);
        assert!(out.contains("[xhs] rust | 用 Rust 重写渲染管线"));
        assert!(out.contains("likes=10"));
        assert!(out.contains("collects=4"));
        assert!(out.contains("comments=2"));
        assert!(out.contains("followers=320"));
        assert!(out.contains("base=137"));
        assert!(out.contains("https://x.com"));
    }

    // ── load_all_samples：读视图去重的契约 ──────────────────────────
    fn write_lines(lines: &[TrendSample]) -> std::path::PathBuf {
        // 测试并行跑，路径必须唯一：只按 lines.len() 命名会让两个 3 行样本的用例互踩。
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let seq = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("moonpub-radar-dedup-{}-{seq}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("trends.jsonl");
        let text = lines
            .iter()
            .map(|s| s.to_json_line())
            .collect::<Vec<_>>()
            .join("\n");
        std::fs::write(&path, format!("{text}\n")).unwrap();
        path
    }

    #[test]
    fn load_all_samples_dedupes_same_platform_title_keeping_latest() {
        let mut old = sample();
        old.likes = Some(10);
        let mut new = sample(); // 同一 (platform, title)，互动数上涨
        new.likes = Some(100);
        let path = write_lines(&[old, new]);

        let got = load_all_samples(&path).unwrap();
        assert_eq!(got.len(), 1, "同一条热点重复入库应只留一条");
        assert_eq!(got[0].likes, Some(100), "应保留最后写入（互动数最新）那条");
    }

    #[test]
    fn load_all_samples_keeps_distinct_titles_and_distinct_platforms() {
        let a = sample();
        let mut b = sample();
        b.title = "另一条完全不同的选题".into();
        let mut c = sample();
        c.platform = "wechat".into(); // 同标题不同平台
        let path = write_lines(&[a, b, c]);

        let got = load_all_samples(&path).unwrap();
        assert_eq!(got.len(), 3, "不同标题、不同平台不应被误合并");
    }

    /// 顺序守卫：去重后仍保持原始相对顺序（旧样本在前、新样本在后）。
    /// 防止将来有人用 HashSet 直接 collect 导致榜单顺序随机。
    #[test]
    fn load_all_samples_dedup_preserves_original_order() {
        let mut a = sample();
        a.title = "甲".into();
        let mut b = sample();
        b.title = "乙".into();
        let mut c = sample();
        c.title = "甲".into(); // 与 a 重复，但带着更新的 likes
        c.likes = Some(50);
        let path = write_lines(&[a, b, c]);

        let got = load_all_samples(&path).unwrap();
        let titles: Vec<_> = got.iter().map(|s| s.title.as_str()).collect();
        assert_eq!(titles, vec!["甲", "乙"]);
        assert_eq!(got[0].likes, Some(50), "保留的「甲」应是最新那条");
    }

    // ── views / captured_at：新增可选字段的兼容契约 ─────────────────

    /// 交回一个**保证从空开始**的临时目录。
    ///
    /// 名字里的 `std::process::id()` 只在「同时活着的进程」之间唯一，macOS 会重用 pid。
    /// 2026-12-13 实测：`moonpub-radar-wall-clock-10398-0/.moonpub/trends.jsonl` 里留着
    /// 相隔 5 小时的两行样本（`captured_at` 1797144249 与 1797161860）——`add_trend_sample`
    /// 是 append，于是后一次运行的 `got[0]` 读到上一轮那行，时间戳断言毫无道理地红。
    /// 并发进程之间 pid 必不相同，所以删同名目录不会踩到别人。
    fn fresh_temp_dir(dir: &std::path::Path) -> std::path::PathBuf {
        let _ = std::fs::remove_dir_all(dir);
        std::fs::create_dir_all(dir).expect("temp dir");
        dir.to_path_buf()
    }

    fn unique_dir(tag: &str) -> std::path::PathBuf {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let seq = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("moonpub-radar-{tag}-{}-{seq}", std::process::id()));
        fresh_temp_dir(&dir)
    }

    /// 同名目录再次出现时必须已经是空的——这正是 pid 重用那天栽的坑。
    #[test]
    fn fresh_temp_dir_clears_a_surviving_directory_with_the_same_name() {
        let dir = unique_dir("reuse");
        add_trend_sample(&dir, &sample()).expect("seed the leftovers");
        let seeded = load_all_samples_raw(&trend_store_path(&dir)).expect("read leftovers");
        assert_eq!(seeded.len(), 1, "先留下上一轮的样本，才有得可清");

        let again = fresh_temp_dir(&dir);
        let got = load_all_samples_raw(&trend_store_path(&again)).expect("read after reset");
        assert!(
            got.is_empty(),
            "同名目录必须从空开始，否则 append 会让 got[0] 读到上一轮运行的样本"
        );
    }

    #[test]
    fn round_trip_with_views_and_captured_at() {
        let s = TrendSample {
            views: Some(1136),
            captured_at: Some(1_796_958_359),
            ..sample()
        };
        let back = TrendSample::from_json_line(&s.to_json_line()).expect("round-trip");
        assert_eq!(s, back);
    }

    /// 旧行没有 `views` / `captured_at`：必须读成 None，而不是整行解析失败。
    /// 存量 trends.jsonl 全是这种行，解析失败等于把历史样本全丢掉。
    #[test]
    fn from_json_line_without_new_fields_reads_none() {
        let legacy = r#"{"platform":"youtube","keyword":"rust","title":"旧样本","url":null,"author":null,"likes":null,"collects":null,"comments":null,"source":"scrape"}"#;
        let s = TrendSample::from_json_line(legacy).expect("旧行必须仍能解析");
        assert_eq!(s.views, None);
        assert_eq!(s.followers, None);
        assert_eq!(s.account_read_base, None);
        assert_eq!(s.captured_at, None);
        assert_eq!(s.title, "旧样本");
    }

    #[test]
    fn round_trip_with_lowfans_fields() {
        let s = TrendSample {
            views: Some(100_001),
            followers: Some(320),
            account_read_base: Some(137),
            ..sample()
        };
        let back = TrendSample::from_json_line(&s.to_json_line()).expect("round-trip");
        assert_eq!(s, back);
    }

    #[test]
    fn add_trend_sample_stamps_captured_at_when_missing() {
        let dir = unique_dir("stamp");
        add_trend_sample(&dir, &sample()).expect("write");
        let got = load_all_samples_raw(&trend_store_path(&dir)).expect("read");
        assert_eq!(got.len(), 1);
        assert!(
            got[0].captured_at.is_some(),
            "写入时必须盖上采集时刻，否则 velocity 永远配不了对"
        );
    }

    /// 补盖的必须是**当前墙钟**，不能是任意一个 `Some(..)`。
    ///
    /// 变异测试在这里抓到过两个存活变异体：把 `now_epoch_secs` 换成 `Some(0)` / `Some(1)`，
    /// 只断言 `is_some()` 的上一条测试照样绿。后果不是「时间戳不准」这么轻——`radar velocity`
    /// 靠两次快照的时间差算每小时增量，恒定的 0 或 1 会让所有样本落进同一秒、被整批归到
    /// 「same-instant」，增速榜永远是空的。
    #[test]
    fn add_trend_sample_stamps_the_current_wall_clock() {
        let dir = unique_dir("wall-clock");
        let before = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock after epoch")
            .as_secs();
        add_trend_sample(&dir, &sample()).expect("write");
        let after = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock after epoch")
            .as_secs();

        let got = load_all_samples_raw(&trend_store_path(&dir)).expect("read");
        // 目录里只该有这一次写入的那行。多出来一行就说明它不是「时间戳算错」，
        // 而是撞上了别的运行留下的同名目录——把静默的跨运行污染变成自解释的失败。
        assert_eq!(got.len(), 1, "临时目录里只能有本次写入的一行");
        let stamped = got[0].captured_at.expect("stamped");
        assert!(
            (before..=after).contains(&stamped),
            "补盖的时间戳必须落在写入前后两次读钟之间：before={before} stamped={stamped} after={after}"
        );
    }

    #[test]
    fn add_trend_sample_keeps_an_explicit_captured_at() {
        let dir = unique_dir("explicit");
        let s = TrendSample {
            captured_at: Some(42),
            ..sample()
        };
        add_trend_sample(&dir, &s).expect("write");
        let got = load_all_samples_raw(&trend_store_path(&dir)).expect("read");
        assert_eq!(got[0].captured_at, Some(42), "显式时间戳不能被覆盖");
    }

    #[test]
    fn load_all_samples_raw_keeps_every_snapshot() {
        let mut old = sample();
        old.views = Some(100);
        old.captured_at = Some(1_000);
        let mut new = sample();
        new.views = Some(900);
        new.captured_at = Some(4_600);
        let path = write_lines(&[old, new]);

        let raw = load_all_samples_raw(&path).expect("read");
        assert_eq!(raw.len(), 2, "原始读必须保留两次快照");
        assert_eq!(raw[0].views, Some(100));
        assert_eq!(raw[1].views, Some(900));

        let deduped = load_all_samples(&path).expect("read");
        assert_eq!(deduped.len(), 1, "去重读仍只留最新一条");
        assert_eq!(deduped[0].views, Some(900));
    }

    #[test]
    fn load_all_samples_raw_on_missing_file_is_empty() {
        let path = unique_dir("missing").join("trends.jsonl");
        assert!(
            load_all_samples_raw(&path)
                .expect("missing file is empty")
                .is_empty()
        );
    }
}
