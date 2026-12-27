//! `radar lowfans` —— 低粉爆文对标榜。
//!
//! 榜不看绝对阅读量，而看「一条内容比同账号日常水平高多少倍」：
//! `爆发倍率 = views / account_read_base`。这样小号偶然写出的大爆款不会被
//! 百万粉老号的日常阅读淹没。缺失的阅读量、基线、粉丝数都不当 0：缺数据如实
//! 计入 skipped，只有显式传 `--max-followers` 时缺粉丝才会被拦下。

use std::cmp::Ordering;
use std::path::Path;

use crate::error::AppError;

use super::{LowfansQuery, TrendSample, load_all_samples, trend_store_path};

struct LowfansRow {
    platform: String,
    keyword: String,
    title: String,
    author: Option<String>,
    views: u64,
    baseline: u64,
    followers: Option<u64>,
    ratio: f64,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Skipped {
    missing_views: usize,
    missing_baseline: usize,
    zero_baseline: usize,
    missing_followers: usize,
}

impl Skipped {
    fn total(&self) -> usize {
        self.missing_views + self.missing_baseline + self.zero_baseline + self.missing_followers
    }
}

pub fn lowfans_report(articles_dir: &Path, query: &LowfansQuery) -> Result<String, AppError> {
    let path = trend_store_path(articles_dir);
    let samples = load_all_samples(&path)?;
    let mut skipped = Skipped::default();
    let mut rows = Vec::new();
    let mut matched = 0usize;
    let mut filtered = 0usize;

    for sample in &samples {
        if !matches_query(sample, query) {
            continue;
        }
        matched += 1;
        let Some(row) = row_from_sample(sample, query, &mut skipped) else {
            continue;
        };
        if is_filtered_out(&row, query) {
            filtered += 1;
            continue;
        }
        rows.push(row);
    }

    Ok(format_lowfans(rows, matched, filtered, &skipped, query.top))
}

fn matches_query(sample: &TrendSample, query: &LowfansQuery) -> bool {
    if let Some(expected) = &query.platform
        && &sample.platform != expected
    {
        return false;
    }
    if let Some(expected) = &query.keyword
        && &sample.keyword != expected
    {
        return false;
    }
    true
}

fn row_from_sample(
    sample: &TrendSample,
    query: &LowfansQuery,
    skipped: &mut Skipped,
) -> Option<LowfansRow> {
    let Some(views) = sample.views else {
        skipped.missing_views += 1;
        return None;
    };
    let Some(baseline) = sample.account_read_base else {
        skipped.missing_baseline += 1;
        return None;
    };
    if baseline == 0 {
        skipped.zero_baseline += 1;
        return None;
    }
    if query.max_followers.is_some() && sample.followers.is_none() {
        skipped.missing_followers += 1;
        return None;
    }
    Some(LowfansRow {
        platform: sample.platform.clone(),
        keyword: sample.keyword.clone(),
        title: sample.title.clone(),
        author: sample.author.clone(),
        views,
        baseline,
        followers: sample.followers,
        ratio: views as f64 / baseline as f64,
    })
}

fn is_filtered_out(row: &LowfansRow, query: &LowfansQuery) -> bool {
    let too_few_views = query.min_views.is_some_and(|min| row.views < min);
    let too_many_followers = query
        .max_followers
        .is_some_and(|max| row.followers.is_some_and(|fans| fans > max));
    let baseline_too_high = query.max_baseline.is_some_and(|max| row.baseline > max);
    let ratio_too_low = query.min_ratio.is_some_and(|min| row.ratio < min);
    too_few_views || too_many_followers || baseline_too_high || ratio_too_low
}

fn sort_rows(rows: &mut [LowfansRow]) {
    rows.sort_by(|a, b| {
        b.ratio
            .partial_cmp(&a.ratio)
            .unwrap_or(Ordering::Equal)
            .then_with(|| b.views.cmp(&a.views))
            .then_with(|| a.title.cmp(&b.title))
            .then_with(|| a.platform.cmp(&b.platform))
            .then_with(|| a.keyword.cmp(&b.keyword))
    });
}

fn format_lowfans(
    mut rows: Vec<LowfansRow>,
    matched: usize,
    filtered: usize,
    skipped: &Skipped,
    top: usize,
) -> String {
    sort_rows(&mut rows);
    let mut output = format!(
        "lowfans · {} ranked (matched {matched}, filtered out {filtered})\n",
        rows.len()
    );
    if rows.is_empty() {
        output.push_str("  (no sample has both views and account_read_base)\n");
    }
    for (idx, row) in rows.iter().take(top).enumerate() {
        let mut line = format!(
            "  {}. {:.1}x | views {} | baseline {}",
            idx + 1,
            row.ratio,
            row.views,
            row.baseline
        );
        if let Some(fans) = row.followers {
            line.push_str(&format!(" | fans {fans}"));
        }
        if let Some(author) = &row.author {
            line.push_str(&format!(" | {author}"));
        }
        line.push_str(&format!(
            " | [{}] {} | {}",
            row.platform, row.keyword, row.title
        ));
        output.push_str(&line);
        output.push('\n');
    }
    output.push_str(&format!(
        "skipped {}: {} missing views, {} missing baseline, {} zero baseline, {} missing followers",
        skipped.total(),
        skipped.missing_views,
        skipped.missing_baseline,
        skipped.zero_baseline,
        skipped.missing_followers
    ));
    output.push_str(
        "\nnote: ratio = views / account_read_base（同账号历史阅读基线）；缺数据不当 0，单独计入 skipped",
    );
    output.push_str(
        "\nnote: 低粉筛选需显式传 --max-followers；本命令只复算本地 trends.jsonl，不抓取也不搬运外部榜单",
    );
    output.trim_end().to_owned()
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::path::Path;

    use super::*;
    use crate::radar::add_trend_sample;

    fn temp_root(tag: &str) -> std::path::PathBuf {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let seq = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "moonpub-lowfans-{tag}-{}-{seq}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    fn metric_sample(
        title: &str,
        views: Option<u64>,
        baseline: Option<u64>,
        followers: Option<u64>,
    ) -> TrendSample {
        TrendSample {
            platform: "wechat".into(),
            keyword: "AI写作".into(),
            title: title.into(),
            url: None,
            author: Some("月梁".into()),
            likes: None,
            collects: None,
            comments: None,
            views,
            followers,
            account_read_base: baseline,
            source: "test".into(),
            captured_at: None,
        }
    }

    fn seed(root: &Path, sample: TrendSample) {
        add_trend_sample(root, &sample).expect("seed sample");
    }

    fn query() -> LowfansQuery {
        LowfansQuery {
            platform: None,
            keyword: None,
            top: 10,
            max_followers: None,
            min_views: None,
            max_baseline: None,
            min_ratio: None,
        }
    }

    #[test]
    fn ranks_by_burst_ratio_and_reports_missing_data_honestly() {
        let root = temp_root("rank");
        seed(
            &root,
            metric_sample("低粉爆文甲", Some(100_001), Some(137), Some(320)),
        );
        seed(
            &root,
            metric_sample("稳健老号乙", Some(10_000), Some(1_000), Some(5_000)),
        );
        seed(
            &root,
            metric_sample("缺基线丙", Some(5_000), None, Some(800)),
        );
        seed(&root, metric_sample("缺阅读丁", None, Some(100), Some(900)));
        seed(
            &root,
            metric_sample("零基线戊", Some(100), Some(0), Some(900)),
        );

        let out = lowfans_report(&root, &query()).expect("report");

        assert!(
            out.contains("lowfans · 2 ranked (matched 5, filtered out 0)"),
            "{out}"
        );
        assert!(
            out.contains(
                "  1. 729.9x | views 100001 | baseline 137 | fans 320 | 月梁 | [wechat] AI写作 | 低粉爆文甲"
            ),
            "{out}"
        );
        let hot_pos = out.find("低粉爆文甲").expect("hot row");
        let steady_pos = out.find("稳健老号乙").expect("steady row");
        assert!(hot_pos < steady_pos, "高倍率应排在低倍率前: {out}");
        assert!(
            out.contains(
                "skipped 3: 1 missing views, 1 missing baseline, 1 zero baseline, 0 missing followers"
            ),
            "{out}"
        );
        assert!(!out.contains("fans 0"), "缺失粉丝不能伪造成 0: {out}");
        let _ = std::fs::remove_dir_all(root);
    }

    fn assert_filter(root: &Path, query: LowfansQuery, absent: &str, filtered: usize) {
        let out = lowfans_report(root, &query).expect("filtered report");
        let header = format!("filtered out {filtered}");
        assert!(out.contains(&header), "{out}");
        assert!(!out.contains(absent), "被筛掉的条目不应出现: {out}");
    }

    #[test]
    fn each_filter_is_explicit_and_counted() {
        let root = temp_root("filters");
        seed(
            &root,
            metric_sample("低粉小号", Some(50_000), Some(100), Some(200)),
        );
        seed(
            &root,
            metric_sample("大号爆文", Some(100_000), Some(100), Some(50_000)),
        );
        seed(
            &root,
            metric_sample("小号低阅读", Some(50), Some(50), Some(100)),
        );
        seed(
            &root,
            metric_sample("基线偏高", Some(10_000), Some(2_000), Some(100)),
        );

        let mut by_fans = query();
        by_fans.max_followers = Some(1_000);
        assert_filter(&root, by_fans, "大号爆文", 1);

        let mut by_views = query();
        by_views.min_views = Some(1_000);
        assert_filter(&root, by_views, "小号低阅读", 1);

        let mut by_baseline = query();
        by_baseline.max_baseline = Some(500);
        assert_filter(&root, by_baseline, "基线偏高", 1);

        let mut by_ratio = query();
        by_ratio.min_ratio = Some(100.0);
        assert_filter(&root, by_ratio, "小号低阅读", 2);

        let combined = lowfans_report(
            &root,
            &LowfansQuery {
                max_followers: Some(1_000),
                min_views: Some(1_000),
                max_baseline: Some(500),
                min_ratio: Some(100.0),
                ..query()
            },
        )
        .expect("combined filters");
        assert!(combined.contains("lowfans · 1 ranked (matched 4, filtered out 3)"));
        assert!(combined.contains("低粉小号"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn follower_filter_skips_samples_without_followers_only_when_active() {
        let root = temp_root("missing-followers");
        seed(
            &root,
            metric_sample("未知粉丝", Some(1_000), Some(100), None),
        );

        let unfiltered = lowfans_report(&root, &query()).expect("default report");
        assert!(unfiltered.contains("lowfans · 1 ranked (matched 1, filtered out 0)"));
        assert!(unfiltered.contains("skipped 0:"));
        assert!(!unfiltered.contains("| fans "), "{unfiltered}");

        let mut filtered_query = query();
        filtered_query.max_followers = Some(1_000);
        let filtered = lowfans_report(&root, &filtered_query).expect("follower report");
        assert!(
            filtered.contains("lowfans · 0 ranked (matched 1, filtered out 0)"),
            "{filtered}"
        );
        assert!(
            filtered.contains(
                "skipped 1: 0 missing views, 0 missing baseline, 0 zero baseline, 1 missing followers"
            ),
            "{filtered}"
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn sorts_ties_by_views_then_title_and_respects_top() {
        let root = temp_root("ties");
        seed(
            &root,
            metric_sample("同倍率低阅读", Some(500), Some(100), Some(10)),
        );
        seed(
            &root,
            metric_sample("同倍率高阅读", Some(5_000), Some(1_000), Some(10)),
        );
        seed(
            &root,
            metric_sample("同倍率同阅读乙", Some(1_000), Some(200), Some(10)),
        );
        seed(
            &root,
            metric_sample("同倍率同阅读甲", Some(1_000), Some(200), Some(10)),
        );

        let mut top_two = query();
        top_two.top = 2;
        let out = lowfans_report(&root, &top_two).expect("top report");

        assert!(
            out.contains("lowfans · 4 ranked (matched 4, filtered out 0)"),
            "{out}"
        );
        let high_pos = out.find("同倍率高阅读").expect("high views row");
        let tie_pos = out.find("同倍率同阅读乙").expect("tie row");
        assert!(high_pos < tie_pos, "同倍率先按阅读量降序: {out}");
        assert!(
            !out.contains("同倍率同阅读甲"),
            "同量标题按字典序取前者: {out}"
        );
        assert!(!out.contains("同倍率低阅读"), "top 2 应截断其余行: {out}");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn filters_by_platform_and_keyword() {
        let root = temp_root("platform-keyword");
        seed(
            &root,
            metric_sample("公众号甲", Some(1_000), Some(100), Some(10)),
        );
        let mut xhs = metric_sample("小红书乙", Some(1_000), Some(100), Some(10));
        xhs.platform = "xiaohongshu".into();
        seed(&root, xhs);
        let mut other_keyword = metric_sample("读书丙", Some(1_000), Some(100), Some(10));
        other_keyword.keyword = "读书".into();
        seed(&root, other_keyword);

        let mut scoped = query();
        scoped.platform = Some("wechat".into());
        scoped.keyword = Some("AI写作".into());
        let out = lowfans_report(&root, &scoped).expect("scoped report");
        assert!(out.contains("matched 1"), "{out}");
        assert!(out.contains("公众号甲"));
        assert!(!out.contains("小红书乙"));
        assert!(!out.contains("读书丙"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn empty_or_malformed_store_is_reported_honestly() {
        let root = temp_root("empty");
        let empty = lowfans_report(&root, &query()).expect("empty report");
        assert!(
            empty.contains("lowfans · 0 ranked (matched 0, filtered out 0)"),
            "{empty}"
        );
        assert!(
            empty.contains("(no sample has both views and account_read_base)"),
            "{empty}"
        );
        assert!(empty.contains("skipped 0:"), "{empty}");

        let dirty = temp_root("malformed");
        seed(
            &dirty,
            metric_sample("正常中文标题", Some(1_000), Some(100), Some(10)),
        );
        let store = dirty.join(".moonpub").join("trends.jsonl");
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(&store)
            .expect("open store");
        writeln!(file, "{{\"platform\":\"微信\",\"title\":坏掉的中文").expect("append garbage");
        writeln!(
            file,
            "{{\"platform\":\"wechat\",\"title\":\"缺必填字段的中文\"}}"
        )
        .expect("append partial");
        let out = lowfans_report(&dirty, &query()).expect("dirty report");
        assert!(out.contains("lowfans · 1 ranked"), "{out}");
        assert!(out.contains("正常中文标题"), "{out}");
        assert!(!out.contains("坏掉的中文"), "{out}");
        let _ = std::fs::remove_dir_all(root);
        let _ = std::fs::remove_dir_all(dirty);
    }
}
