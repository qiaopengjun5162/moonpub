//! `radar velocity` —— 同一条热点两次快照之间的真实增速。
//!
//! 总量榜会被老爆款占满：一条三年前的视频播放量永远第一，但它早就停涨了。真正在
//! 起势的是**增量**，所以这里比的是两次快照之间的变化率，而不是某一次的绝对值。
//!
//! 三个必须说清楚的边界：
//!
//! - **只做两点比较**（最早与最新的带时间戳快照）。「已减速」需要至少三次快照才能
//!   判断（后半段速率 < 前半段速率），本模块不声称能判断减速，只标 growing / flat /
//!   falling。
//! - **配对键优先 `url`**，没有才退回 `(platform, title)`。搜索结果会漂移（2026-12-13
//!   实测：同一关键词两次抓取，videoId 交集 20/22），按标题配对会把「换了链接的同
//!   标题内容」错当成同一条，也会把「这次没再出现」的条目悄悄算成零增长。
//! - **只用带 `captured_at` 的快照**。2026-12 之前写入的旧行没有这个字段，它们归入
//!   「无法计算」，绝不当 0 参与计算。

use std::path::Path;

use crate::error::AppError;

use super::{TrendSample, load_all_samples_raw, trend_store_path};

/// 参与比较的一行：一条热点的最早与最新快照算出的变化率。
struct VelocityRow {
    title: String,
    hours: f64,
    views_now: Option<u64>,
    score_now: u64,
    views_delta_per_hour: Option<f64>,
    score_delta_per_hour: f64,
}

/// 没能参与比较的条目，按原因分类计数。
#[derive(Debug, Default, PartialEq, Eq)]
struct Skipped {
    /// 只有一次带时间戳的快照：没有 T0 可比。
    single: usize,
    /// 整组快照都没有 `captured_at`（2026-12 之前写入的旧行），按条目计。
    undated: usize,
    /// 两次快照落在同一秒：间隔为 0，除不出速率。
    same_instant: usize,
}

impl Skipped {
    fn total(&self) -> usize {
        self.single + self.undated + self.same_instant
    }
}

/// 两次快照之间涨了、没动还是掉了。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Trend {
    Growing,
    Flat,
    Falling,
}

impl Trend {
    fn label(self) -> &'static str {
        match self {
            Trend::Growing => "growing",
            Trend::Flat => "flat",
            Trend::Falling => "falling",
        }
    }
}

/// 读 `trends.jsonl` 的全部快照，算出每条热点的每小时增量并排名。
///
/// `platform` / `keyword` 是精确匹配过滤（与 `radar list` 同一口径），`top` 限制输出
/// 条数。输出是纯文本，格式与 `radar analyze` / `radar suggest` 一致。
pub fn velocity_report(
    articles_dir: &Path,
    platform: Option<&str>,
    keyword: Option<&str>,
    top: usize,
) -> Result<String, AppError> {
    let path = trend_store_path(articles_dir);
    let samples = load_all_samples_raw(&path)?;

    let mut groups: Vec<Vec<&TrendSample>> = Vec::new();
    let mut index_of: std::collections::HashMap<(String, String), usize> =
        std::collections::HashMap::new();
    let mut skipped = Skipped::default();

    for sample in &samples {
        if let Some(expected) = platform
            && sample.platform != expected
        {
            continue;
        }
        if let Some(expected) = keyword
            && sample.keyword != expected
        {
            continue;
        }
        let key = pairing_key(sample);
        match index_of.get(&key) {
            Some(&idx) => groups[idx].push(sample),
            None => {
                index_of.insert(key, groups.len());
                groups.push(vec![sample]);
            }
        }
    }

    let mut rows: Vec<VelocityRow> = Vec::new();
    for group in &groups {
        let mut dated: Vec<(&TrendSample, u64)> = group
            .iter()
            .filter_map(|sample| sample.captured_at.map(|at| (*sample, at)))
            .collect();
        if dated.is_empty() {
            skipped.undated += 1;
            continue;
        }
        if dated.len() < 2 {
            skipped.single += 1;
            continue;
        }
        // 稳定排序：同一秒的多条快照保持写入顺序，最早与最新的取法才是确定的。
        dated.sort_by_key(|&(_, at)| at);
        let (first, t0) = dated[0];
        let (last, t1) = dated[dated.len() - 1];
        if t1 <= t0 {
            skipped.same_instant += 1;
            continue;
        }
        let hours = (t1 - t0) as f64 / 3600.0;
        rows.push(VelocityRow {
            title: last.title.clone(),
            hours,
            views_now: last.views,
            score_now: last.engagement_score(),
            views_delta_per_hour: delta_per_hour(first.views, last.views, hours),
            score_delta_per_hour: delta_per_hour(
                Some(first.engagement_score()),
                Some(last.engagement_score()),
                hours,
            )
            .unwrap_or(0.0),
        });
    }

    Ok(format_velocity(&mut rows, &skipped, top))
}

/// 配对键：优先 `url`，否则 `(platform, title)`。
///
/// 两种键带前缀区分，避免「标题恰好等于某个 URL」这种极端情况下互相错配。
fn pairing_key(sample: &TrendSample) -> (String, String) {
    match sample.url.as_deref().map(str::trim) {
        Some(url) if !url.is_empty() => ("url".to_owned(), url.to_owned()),
        _ => (
            "title".to_owned(),
            format!("{}\u{1}{}", sample.platform, sample.title),
        ),
    }
}

/// 每小时增量。两端只要有一端缺值就回 `None`——把「这次没拿到播放量」当成 0 会
/// 凭空造出一次暴跌。
fn delta_per_hour(before: Option<u64>, after: Option<u64>, hours: f64) -> Option<f64> {
    let (before, after) = (before?, after?);
    Some((after as i128 - before as i128) as f64 / hours)
}

/// 增速榜排序键：有播放量增量的行在前（0），只有互动分增量的行在后（1）。
fn velocity_key(row: &VelocityRow) -> (u8, f64) {
    row.views_delta_per_hour
        .map(|delta| (0u8, delta))
        .unwrap_or((1u8, row.score_delta_per_hour))
}

/// 总量榜排序键：有播放量的行在前，只有互动分的行在后。
fn total_key(row: &VelocityRow) -> (u8, f64) {
    row.views_now
        .map(|views| (0u8, views as f64))
        .unwrap_or((1u8, row.score_now as f64))
}

fn format_velocity(rows: &mut [VelocityRow], skipped: &Skipped, top: usize) -> String {
    let mut output = format!("velocity · {} entries compared\n", rows.len());
    if rows.is_empty() {
        output.push_str("  (no entry has two dated snapshots)\n");
    }

    // 先按增速排好序：输出顺序就是增速榜，名次就是下标 + 1。
    rows.sort_by(|a, b| {
        let (ka, kb) = (velocity_key(a), velocity_key(b));
        ka.0.cmp(&kb.0)
            .then_with(|| kb.1.partial_cmp(&ka.1).unwrap_or(std::cmp::Ordering::Equal))
    });
    let total_rank = rank_by(rows, total_key);

    for (idx, row) in rows.iter().enumerate().take(top) {
        let trend = trend_of(row);
        let views = match (row.views_delta_per_hour, row.views_now) {
            (Some(delta), Some(now)) => {
                format!("{:+.1} views/h | views {now}", delta)
            }
            _ => format!("views n/a | {:+.1} score/h", row.score_delta_per_hour),
        };
        output.push_str(&format!(
            "  {}. {views} | total #{} | {} | span {:.1}h | {}\n",
            idx + 1,
            total_rank[idx],
            trend.label(),
            row.hours,
            row.title
        ));
    }

    output.push_str(&format!(
        "skipped {}: {} single snapshot, {} undated, {} same-instant",
        skipped.total(),
        skipped.single,
        skipped.undated,
        skipped.same_instant
    ));
    output.push_str(
        "\nnote: 只比较每条热点的最早与最新两次带时间戳的快照；「减速」需要至少三次快照，本轮不判",
    );
    output.push_str(
        "\nnote: 间隔越短，每小时增量越容易被单次抖动放大——span 那列就是实际间隔，跨小时复扫才稳",
    );
    output.trim_end().to_owned()
}

/// 排名：缺主指标的行整体排在有主指标的行之后，组内按值降序。
///
/// 返回每个下标的名次（从 1 开始）。稳定排序保证同值行的名次由首次出现顺序决定。
fn rank_by<F>(rows: &[VelocityRow], key: F) -> Vec<usize>
where
    F: Fn(&VelocityRow) -> (u8, f64),
{
    let mut order: Vec<usize> = (0..rows.len()).collect();
    order.sort_by(|&a, &b| {
        let (ka, kb) = (key(&rows[a]), key(&rows[b]));
        ka.0.cmp(&kb.0)
            .then_with(|| kb.1.partial_cmp(&ka.1).unwrap_or(std::cmp::Ordering::Equal))
    });
    let mut rank = vec![0usize; rows.len()];
    for (position, &idx) in order.iter().enumerate() {
        rank[idx] = position + 1;
    }
    rank
}

/// 涨 / 平 / 跌。有播放量增量看播放量，没有就看互动分增量。
fn trend_of(row: &VelocityRow) -> Trend {
    let delta = row.views_delta_per_hour.unwrap_or(row.score_delta_per_hour);
    if delta > 0.0 {
        Trend::Growing
    } else if delta < 0.0 {
        Trend::Falling
    } else {
        Trend::Flat
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::radar::add_trend_sample;

    fn temp_root(tag: &str) -> std::path::PathBuf {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let seq = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "moonpub-velocity-{tag}-{}-{seq}",
            std::process::id()
        ));
        // 同名残留必须清掉：macOS 重用 pid，而 `add_trend_sample` 是 append，旧样本会
        // 留在同一个 `trends.jsonl` 里（同 `store.rs::fresh_temp_dir` 那次 flake）。
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    struct Snapshot<'a> {
        platform: &'a str,
        title: &'a str,
        url: Option<&'a str>,
        views: Option<u64>,
        likes: Option<u64>,
        captured_at: Option<u64>,
    }

    fn write(root: &Path, snapshot: Snapshot<'_>) {
        add_trend_sample(
            root,
            &TrendSample {
                platform: snapshot.platform.to_owned(),
                keyword: "kw".to_owned(),
                title: snapshot.title.to_owned(),
                url: snapshot.url.map(str::to_owned),
                author: None,
                likes: snapshot.likes,
                collects: None,
                comments: None,
                views: snapshot.views,
                followers: None,
                account_read_base: None,
                source: "test".to_owned(),
                captured_at: snapshot.captured_at,
            },
        )
        .expect("write sample");
    }

    /// 直接往 `trends.jsonl` 追加一行，绕过 `add_trend_sample` 的入库时刻补盖。
    ///
    /// 存量文件里的旧行根本没有 `captured_at` 这个 key，`to_json_line` 写出来的是
    /// `"captured_at":null`，所以这里再把那个字段摘掉，让测试读到的是真·旧行。
    fn write_legacy(root: &Path, snapshot: Snapshot<'_>) {
        let sample = TrendSample {
            platform: snapshot.platform.to_owned(),
            keyword: "kw".to_owned(),
            title: snapshot.title.to_owned(),
            url: snapshot.url.map(str::to_owned),
            author: None,
            likes: snapshot.likes,
            collects: None,
            comments: None,
            views: snapshot.views,
            followers: None,
            account_read_base: None,
            source: "test".to_owned(),
            captured_at: snapshot.captured_at,
        };
        let path = trend_store_path(root);
        std::fs::create_dir_all(path.parent().expect("store parent")).expect("store dir");
        let line = sample.to_json_line().replace(",\"captured_at\":null", "");
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .expect("open store");
        use std::io::Write as _;
        writeln!(file, "{line}").expect("append legacy line");
    }

    fn snap<'a>(
        title: &'a str,
        url: Option<&'a str>,
        views: Option<u64>,
        captured_at: u64,
    ) -> Snapshot<'a> {
        Snapshot {
            platform: "youtube",
            title,
            url,
            views,
            likes: None,
            captured_at: Some(captured_at),
        }
    }

    #[test]
    fn computes_views_per_hour_between_two_snapshots() {
        let root = temp_root("delta");
        write(
            &root,
            snap("起势视频", Some("https://yt/a"), Some(1_000), 0),
        );
        write(
            &root,
            snap("起势视频", Some("https://yt/a"), Some(9_000), 3_600),
        );

        let out = velocity_report(&root, None, None, 10).expect("report");
        assert!(out.contains("+8000.0 views/h"), "{out}");
        assert!(out.contains("views 9000"), "{out}");
        assert!(out.contains("span 1.0h"), "{out}");
        assert!(out.contains("growing"), "{out}");
        assert!(out.contains("velocity · 1 entries compared"), "{out}");
    }

    #[test]
    fn flat_and_falling_are_labelled() {
        let root = temp_root("trend");
        write(&root, snap("停涨", Some("https://yt/a"), Some(500), 0));
        write(&root, snap("停涨", Some("https://yt/a"), Some(500), 7_200));
        write(&root, snap("掉量", Some("https://yt/b"), Some(900), 0));
        write(&root, snap("掉量", Some("https://yt/b"), Some(100), 7_200));

        let out = velocity_report(&root, None, None, 10).expect("report");
        assert!(out.contains("flat"), "{out}");
        assert!(out.contains("falling"), "{out}");
        assert!(!out.contains("growing"), "两条都不该是 growing: {out}");
    }

    #[test]
    fn skips_single_undated_and_same_instant() {
        let root = temp_root("skip");
        // 只有一次快照
        write(&root, snap("单次", Some("https://yt/a"), Some(10), 0));
        // 两次落在同一秒
        write(&root, snap("同秒", Some("https://yt/b"), Some(10), 5));
        write(&root, snap("同秒", Some("https://yt/b"), Some(20), 5));
        // 旧行：整组都没有 captured_at。必须绕过 add_trend_sample 写——它会给 None 盖上
        // 入库时刻，那样这条就不是「旧行」了。
        write_legacy(
            &root,
            Snapshot {
                platform: "youtube",
                title: "旧行",
                url: Some("https://yt/c"),
                views: Some(10),
                likes: None,
                captured_at: None,
            },
        );
        write_legacy(
            &root,
            Snapshot {
                platform: "youtube",
                title: "旧行",
                url: Some("https://yt/c"),
                views: Some(99),
                likes: None,
                captured_at: None,
            },
        );

        let out = velocity_report(&root, None, None, 10).expect("report");
        assert!(out.contains("velocity · 0 entries compared"), "{out}");
        assert!(out.contains("(no entry has two dated snapshots)"), "{out}");
        assert!(
            out.contains("skipped 3: 1 single snapshot, 1 undated, 1 same-instant"),
            "{out}"
        );
    }

    /// 配对键优先 url：同标题不同链接是两条；没有 url 才退回 (platform, title)。
    #[test]
    fn pairs_by_url_first_and_falls_back_to_title() {
        let root = temp_root("pairing");
        write(&root, snap("同名", Some("https://yt/a"), Some(100), 0));
        write(&root, snap("同名", Some("https://yt/b"), Some(200), 0));
        write(&root, snap("同名", Some("https://yt/a"), Some(300), 3_600));
        write(&root, snap("同名", Some("https://yt/b"), Some(260), 3_600));
        write(&root, snap("无链接", None, Some(10), 0));
        write(&root, snap("无链接", None, Some(30), 3_600));

        let out = velocity_report(&root, None, None, 10).expect("report");
        // 两条同名不同链接各自配对成功，加上无链接那条，共 3 条。按标题配对的话这 4 行
        // 会塌成 1 条、增量变成 100→260 的 +160。
        assert!(out.contains("velocity · 3 entries compared"), "{out}");
        assert!(out.contains("+200.0 views/h"), "url a 的增量: {out}");
        assert!(out.contains("+60.0 views/h"), "url b 的增量: {out}");
        assert!(out.contains("+20.0 views/h"), "无链接那条的增量: {out}");
    }

    #[test]
    fn filters_by_platform_and_keyword() {
        let root = temp_root("filter");
        write(&root, snap("油管", Some("https://yt/a"), Some(10), 0));
        write(&root, snap("油管", Some("https://yt/a"), Some(20), 3_600));
        write(
            &root,
            Snapshot {
                platform: "wechat",
                title: "微信",
                url: Some("https://wx/b"),
                views: Some(10),
                likes: None,
                captured_at: Some(0),
            },
        );
        write(
            &root,
            Snapshot {
                platform: "wechat",
                title: "微信",
                url: Some("https://wx/b"),
                views: Some(20),
                likes: None,
                captured_at: Some(3_600),
            },
        );

        let only_yt = velocity_report(&root, Some("youtube"), None, 10).expect("report");
        assert!(
            only_yt.contains("velocity · 1 entries compared"),
            "{only_yt}"
        );
        assert!(only_yt.contains("油管"), "{only_yt}");
        assert!(!only_yt.contains("微信"), "{only_yt}");

        let other_keyword = velocity_report(&root, None, Some("nope"), 10).expect("report");
        assert!(
            other_keyword.contains("velocity · 0 entries compared"),
            "{other_keyword}"
        );
    }

    #[test]
    fn respects_top() {
        let root = temp_root("top");
        for (idx, title) in ["甲", "乙", "丙"].iter().enumerate() {
            let url = format!("https://yt/{idx}");
            write(&root, snap(title, Some(&url), Some(10), 0));
            write(
                &root,
                snap(title, Some(&url), Some(20 + idx as u64 * 10), 3_600),
            );
        }

        let out = velocity_report(&root, None, None, 1).expect("report");
        assert!(out.contains("velocity · 3 entries compared"), "{out}");
        assert_eq!(out.matches("| span").count(), 1, "top=1 只输出一行: {out}");
    }

    /// 播放量缺失时改用互动分增量，并在输出里标 `views n/a`，不混口径。
    #[test]
    fn falls_back_to_score_delta_when_views_are_missing() {
        let root = temp_root("no-views");
        write(
            &root,
            Snapshot {
                platform: "wechat",
                title: "只有点赞",
                url: None,
                views: None,
                likes: Some(10),
                captured_at: Some(0),
            },
        );
        write(
            &root,
            Snapshot {
                platform: "wechat",
                title: "只有点赞",
                url: None,
                views: None,
                likes: Some(70),
                captured_at: Some(3_600),
            },
        );

        let out = velocity_report(&root, None, None, 10).expect("report");
        assert!(out.contains("views n/a"), "{out}");
        assert!(out.contains("+60.0 score/h"), "{out}");
        assert!(out.contains("growing"), "{out}");
    }

    /// 一端有播放量、另一端没有时不算增量：把「这次没拿到」当 0 会凭空造出暴跌。
    #[test]
    fn a_missing_view_count_on_one_side_is_not_a_drop() {
        let root = temp_root("one-side");
        write(&root, snap("半边", Some("https://yt/a"), Some(1_000), 0));
        write(&root, snap("半边", Some("https://yt/a"), None, 3_600));

        let out = velocity_report(&root, None, None, 10).expect("report");
        assert!(out.contains("views n/a"), "{out}");
        assert!(!out.contains("falling"), "缺值不该被算成暴跌: {out}");
    }

    /// 间隔是两次快照的**差**，增量是**除以**间隔。
    ///
    /// 变异测试在这里抓到过两个存活变异体：`t1 - t0` 改成 `t1 + t0`、`/ hours` 改成
    /// `* hours`。其余测试的起点都是 epoch 0、间隔恰好 1 小时——`t0 == 0` 时差与和同值、
    /// `hours == 1.0` 时除与乘同值，两个改法都能全身而退。真实的复扫既不是 0 起点、间隔
    /// 也很少正好 1 小时，所以这条必须单独钉住。
    #[test]
    fn span_is_the_gap_between_the_two_snapshots() {
        let root = temp_root("span");
        write(
            &root,
            snap("跨小时", Some("https://yt/a"), Some(1_000), 3_600),
        );
        write(
            &root,
            snap("跨小时", Some("https://yt/a"), Some(9_000), 10_800),
        );

        let out = velocity_report(&root, None, None, 10).expect("report");
        assert!(
            out.contains("span 2.0h"),
            "间隔是 10800 - 3600 = 2 小时，不是 4 小时: {out}"
        );
        assert!(
            out.contains("+4000.0 views/h"),
            "8000 / 2h = 每小时 4000，不是 16000: {out}"
        );
    }

    /// 空白 url 必须退回标题键。
    ///
    /// 把空串当成一个真实链接（变异测试抓到过：把 `!url.is_empty()` 这个 guard 换成
    /// `true`）有两个后果：同标题的两条因为 url 写法不同（`""` vs `"  "`）配不上对；更糟的
    /// 是**不同标题**的两条会被塞进同一个「空链接」组，配成一条假的增速。
    /// `moonpub radar add --url ""` 就能写出这种行（CSV 导入则会把空单元格过滤成 `None`）。
    #[test]
    fn blank_urls_fall_back_to_the_title_key() {
        let root = temp_root("blank-url");
        write(&root, snap("同名", Some(""), Some(1_000), 0));
        write(&root, snap("同名", Some("   "), Some(9_000), 3_600));
        write(&root, snap("另一条", Some(""), Some(10), 0));
        write(&root, snap("另一条", Some(""), Some(20), 3_600));

        let out = velocity_report(&root, None, None, 10).expect("report");
        assert!(
            out.contains("velocity · 2 entries compared"),
            "四条空 url 必须按标题配成两条，不能坍成一条: {out}"
        );
        assert!(out.contains("+8000.0 views/h"), "同名那条按标题配上: {out}");
        assert!(out.contains("+10.0 views/h"), "另一条按标题配上: {out}");
    }

    #[test]
    fn ranks_by_views_delta_and_reports_total_rank() {
        let root = temp_root("rank");
        // 总量第一（1000）但增量小；总量第二（500）但增量猛。
        write(&root, snap("老爆款", Some("https://yt/a"), Some(900), 0));
        write(
            &root,
            snap("老爆款", Some("https://yt/a"), Some(1_000), 3_600),
        );
        write(&root, snap("起势", Some("https://yt/b"), Some(100), 0));
        write(&root, snap("起势", Some("https://yt/b"), Some(500), 3_600));

        let out = velocity_report(&root, None, None, 10).expect("report");
        let growing = out.find("起势").expect("起势 should be listed");
        let stale = out.find("老爆款").expect("老爆款 should be listed");
        assert!(growing < stale, "增速榜应把起势排前面: {out}");

        // 总量名次必须**逐行**核对：只看「输出里同时存在 #1 和 #2」是不够的——把
        // `total_key` 整个换成常量（变异测试抓到的 6 个存活变异体）时，名次会退化成
        // 「按增速榜顺序 1、2、3」，两行照样各带一个 #1 / #2，但对应关系已经反了。
        let growing_line = out
            .lines()
            .find(|line| line.contains("起势"))
            .expect("起势 should be listed");
        let stale_line = out
            .lines()
            .find(|line| line.contains("老爆款"))
            .expect("老爆款 should be listed");
        assert!(
            growing_line.contains("total #2"),
            "起势总量 500 应排第二: {out}"
        );
        assert!(
            stale_line.contains("total #1"),
            "老爆款总量 1000 应排第一: {out}"
        );
    }

    #[test]
    fn empty_store_reports_nothing() {
        let root = temp_root("empty");
        let out = velocity_report(&root, None, None, 10).expect("report");
        assert!(out.contains("velocity · 0 entries compared"), "{out}");
        assert!(out.contains("skipped 0"), "{out}");
    }
}
