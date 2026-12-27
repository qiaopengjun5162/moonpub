use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use crate::{article::resolve_article_path, error::AppError};

use super::{TrendSample, load_all_samples, trend_store_path};

pub fn analyze_article(
    articles_dir: &Path,
    article: &Path,
    platform: &str,
    top: usize,
) -> Result<String, AppError> {
    let article = resolve_article_path(articles_dir, article);
    let content = fs::read_to_string(&article).map_err(|source| AppError::Io {
        path: article.clone(),
        source,
    })?;

    let article_tokens = tokenize(&content);

    let store_path = trend_store_path(articles_dir);
    let samples = load_all_samples(&store_path)?;

    let mut scored: Vec<(u64, &TrendSample)> = samples
        .iter()
        .filter(|s| s.platform == platform)
        .map(|s| {
            let title_tokens = tokenize(&s.title);
            let keyword_tokens = tokenize(&s.keyword);
            let overlap = count_overlap(&article_tokens, &title_tokens)
                + count_overlap(&article_tokens, &keyword_tokens) * 2;
            let engagement = s.engagement_score();
            let score = engagement.saturating_add(overlap as u64 * 100);
            (score, s)
        })
        .collect();

    scored.sort_by_key(|b| std::cmp::Reverse(b.0));

    let top_n: Vec<_> = scored.into_iter().take(top).collect();

    let mut output = format_analyze_results(platform, &top_n);
    output.push('\n');
    let platform_samples: Vec<&TrendSample> =
        samples.iter().filter(|s| s.platform == platform).collect();
    output.push_str(&format_track_baselines(&platform_samples));

    // 字幕文稿是 analyze 的可选输入：正文里出现 `[mm:ss]` 行才追加开场钩子段。
    // 纯本地解析、经证据链守卫，普通文章的输出不受影响。评论源按方案默认关。
    let hooks = super::transcript::opening_hooks(
        &content,
        super::transcript::OPENING_WINDOW_SECS,
        super::transcript::DEFAULT_TOP,
    );
    if !hooks.candidates.is_empty() {
        output.push_str(&super::transcript::format_hooks(&hooks));
    }
    Ok(output)
}

/// Min token length to filter out single-char fragments and punctuation noise.
const MIN_TOKEN_LEN: usize = 2;

pub(crate) fn tokenize(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() || ch.is_alphabetic() {
            current.push(ch);
        } else {
            if current.chars().count() >= MIN_TOKEN_LEN {
                tokens.push(current.to_lowercase());
            }
            current.clear();
        }
    }
    if current.chars().count() >= MIN_TOKEN_LEN {
        tokens.push(current.to_lowercase());
    }
    tokens
}

fn count_overlap(a: &[String], b: &[String]) -> usize {
    b.iter().filter(|t| a.contains(t)).count()
}

fn format_analyze_results(platform: &str, scored: &[(u64, &TrendSample)]) -> String {
    let mut output = format!("title suggestions for [{platform}]\n");
    if scored.is_empty() {
        output.push_str("  (no trend samples for this platform)");
        return output;
    }
    for (rank, (score, sample)) in scored.iter().enumerate() {
        output.push_str(&format!("  {}. {} (score={score}", rank + 1, sample.title));
        if let Some(likes) = sample.likes {
            output.push_str(&format!(", likes={likes}"));
        }
        output.push_str(&format!(", keyword={})\n", sample.keyword));
    }
    output.trim_end().to_owned()
}

/// 一组互动值的中位数。奇数取正中；偶数取中间两数向下取整的平均。
/// 空组返回 `None`——「没有样本」不等于「水位为 0」。
pub(crate) fn median_u64(values: &[u64]) -> Option<u64> {
    if values.is_empty() {
        return None;
    }
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    let n = sorted.len();
    Some(if n % 2 == 1 {
        sorted[n / 2]
    } else {
        sorted[n / 2 - 1].saturating_add(sorted[n / 2]) / 2
    })
}

/// 按关键词（体裁 / 赛道）分组，取每组互动的中位数作为「常态水位」。
/// 中位数抗单条爆款：一条千万播放不会把整个赛道抬高——这是 Stanley 那条
/// 「对标账号按体裁算播放中位数，不看单个爆款」的落点。
/// 返回按水位降序，直接可读「哪个赛道值得做」；水位相同按名字排，输出稳定。
pub(crate) fn track_baselines(samples: &[&TrendSample]) -> Vec<(String, u64)> {
    let mut by_keyword: BTreeMap<&str, Vec<u64>> = BTreeMap::new();
    for sample in samples {
        by_keyword
            .entry(sample.keyword.as_str())
            .or_default()
            .push(sample.engagement_score());
    }
    let mut out: Vec<(String, u64)> = by_keyword
        .into_iter()
        .filter_map(|(kw, values)| median_u64(&values).map(|m| (kw.to_owned(), m)))
        .collect();
    out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    out
}

/// 赛道水位段：中位数是判断依据，单条爆款只作参考、不改变结论。
pub(crate) fn format_track_baselines(samples: &[&TrendSample]) -> String {
    let baselines = track_baselines(samples);
    let mut output = String::from(
        "────────────────────────────────────────\n赛道水位（按体裁算中位数，不看单条爆款）\n",
    );
    if baselines.is_empty() {
        output.push_str("  (没有可用于分组的样本)\n");
        return output;
    }
    for (rank, (keyword, median)) in baselines.iter().enumerate() {
        output.push_str(&format!("  {}. {keyword}  median={median}\n", rank + 1));
    }
    let (top_keyword, top_median) = &baselines[0];
    output.push_str(&format!(
        "  ✓ 常态水位最高的赛道：{top_keyword}（中位数 {top_median}）；单条爆款不改变这个判断\n"
    ));
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_with(title: &str, keyword: &str, likes: Option<u64>) -> TrendSample {
        TrendSample {
            platform: "xhs".into(),
            keyword: keyword.into(),
            title: title.into(),
            url: None,
            author: None,
            likes,
            collects: None,
            comments: None,
            views: None,
            followers: None,
            account_read_base: None,
            source: "s".into(),
            captured_at: None,
        }
    }

    // ── tokenize ───────────────────────────────────────────────────
    #[test]
    fn tokenize_empty_is_empty() {
        assert!(tokenize("").is_empty());
    }

    #[test]
    fn tokenize_lowercases_ascii_words() {
        assert_eq!(tokenize("Hello WORLD"), vec!["hello", "world"]);
    }

    #[test]
    fn tokenize_drops_single_char_tokens() {
        // 长度 < 2 的片段被丢弃
        assert!(tokenize("a b c").is_empty());
    }

    #[test]
    fn tokenize_splits_on_punctuation() {
        assert_eq!(tokenize("hello,world.test"), vec!["hello", "world", "test"]);
    }

    #[test]
    fn tokenize_keeps_cjk_phrase_as_one_token() {
        // 中文无空格时整串视为一个 token（每个汉字 is_alphabetic）
        assert_eq!(tokenize("渲染管线"), vec!["渲染管线"]);
    }

    #[test]
    fn tokenize_mixed_ascii_cjk_number() {
        assert_eq!(
            tokenize("Rust 渲染管线 2024"),
            vec!["rust", "渲染管线", "2024"]
        );
    }

    #[test]
    fn tokenize_truncates_trailing_single_char() {
        // "v2.0" → "v2" 保留，"0" 单字丢弃
        assert_eq!(tokenize("v2.0"), vec!["v2"]);
    }

    // ── count_overlap ──────────────────────────────────────────────
    #[test]
    fn count_overlap_counts_shared_tokens() {
        let a = vec!["rust".to_string(), "go".to_string()];
        let b = vec!["rust".to_string(), "python".to_string()];
        assert_eq!(count_overlap(&a, &b), 1);
    }

    #[test]
    fn count_overlap_empty_b_is_zero() {
        let a = vec!["rust".to_string()];
        assert_eq!(count_overlap(&a, &[]), 0);
    }

    #[test]
    fn count_overlap_empty_a_is_zero() {
        let b = vec!["rust".to_string()];
        assert_eq!(count_overlap(&[], &b), 0);
    }

    // ── format_analyze_results ─────────────────────────────────────
    #[test]
    fn format_empty_shows_no_samples() {
        let out = format_analyze_results("xhs", &[]);
        assert!(out.contains("title suggestions for [xhs]"));
        assert!(out.contains("no trend samples for this platform"));
    }

    #[test]
    fn format_ranks_scores_keyword_and_optional_likes() {
        let a = sample_with("标题一", "kw1", Some(10));
        let b = sample_with("标题二", "kw2", None);
        let scored = vec![(150u64, &a), (80u64, &b)];
        let out = format_analyze_results("xhs", &scored);
        assert!(out.contains("1. 标题一 (score=150, likes=10, keyword=kw1)"));
        assert!(out.contains("2. 标题二 (score=80, keyword=kw2)"));
    }

    // ── median_u64 / track_baselines ──────────────────────────────
    #[test]
    fn median_odd_count_takes_middle() {
        assert_eq!(median_u64(&[3, 1, 2]), Some(2));
    }

    #[test]
    fn median_even_count_floors_middle_average() {
        assert_eq!(median_u64(&[1, 2, 3, 4]), Some(2)); // (2+3)/2 向下取整
    }

    #[test]
    fn median_of_empty_is_none_not_zero() {
        // 「没有样本」和「水位为 0」必须分开：后者会被误读成赛道很冷
        assert_eq!(median_u64(&[]), None);
    }

    #[test]
    fn median_is_not_dragged_by_one_hit_wonder() {
        let values = [10u64, 10, 10, 1000];
        let mean = values.iter().sum::<u64>() / values.len() as u64; // 257
        assert_eq!(mean, 257);
        assert_eq!(median_u64(&values), Some(10));
        assert_ne!(median_u64(&values), Some(mean));
    }

    #[test]
    fn track_baseline_contradicts_mean_when_one_outlier_exists() {
        // 方案第 3 步的可证伪用例：A 有一条爆款，B 水位稳定。
        // 均值 A=257 > B=100（说 A 好），中位数 A=10 < B=100（说 B 好）。
        // 结论必须取中位数，否则「不看单个爆款」就是空话。
        let a1 = sample_with("a1", "kwA", Some(10));
        let a2 = sample_with("a2", "kwA", Some(10));
        let a3 = sample_with("a3", "kwA", Some(10));
        let a4 = sample_with("a4", "kwA", Some(1000));
        let b1 = sample_with("b1", "kwB", Some(100));
        let b2 = sample_with("b2", "kwB", Some(100));
        let b3 = sample_with("b3", "kwB", Some(100));
        let b4 = sample_with("b4", "kwB", Some(100));
        let all = vec![&a1, &a2, &a3, &a4, &b1, &b2, &b3, &b4];

        let mean_a = (10 + 10 + 10 + 1000) / 4;
        let mean_b = (100 + 100 + 100 + 100) / 4;
        assert!(mean_a > mean_b, "按均值会得出相反结论");

        let baselines = track_baselines(&all);
        assert_eq!(baselines[0], ("kwB".to_string(), 100));
        assert_eq!(baselines[1], ("kwA".to_string(), 10));

        let out = format_track_baselines(&all);
        assert!(out.contains("常态水位最高的赛道：kwB（中位数 100）"));
    }

    #[test]
    fn track_baselines_empty_is_clean() {
        let out = format_track_baselines(&[]);
        assert!(out.contains("没有可用于分组的样本"));
        assert!(!out.contains("常态水位最高"));
    }

    #[test]
    fn analyze_output_includes_baseline_section() {
        // 中位数段必须真的出现在 analyze 的输出里，不然只是个没人用的函数
        let dir = std::env::temp_dir().join("moonpub-analyze-baseline-test");
        let store_dir = dir.join(".moonpub");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&store_dir).unwrap();
        let article = dir.join("a.md");
        fs::write(&article, "# 测试\n\n赛道 Rust 渲染管线 数字。\n").unwrap();
        let samples = [
            sample_with("a1", "kwA", Some(10)),
            sample_with("a2", "kwA", Some(10)),
            sample_with("a3", "kwA", Some(10)),
            sample_with("a4", "kwA", Some(1000)),
            sample_with("b1", "kwB", Some(100)),
            sample_with("b2", "kwB", Some(100)),
        ];
        let lines: Vec<String> = samples.iter().map(|s| s.to_json_line()).collect();
        fs::write(store_dir.join("trends.jsonl"), lines.join("\n") + "\n").unwrap();
        let out = analyze_article(&dir, &article, "xhs", 2).unwrap();
        assert!(
            out.contains("赛道水位（按体裁算中位数，不看单条爆款）"),
            "{out}"
        );
        assert!(out.contains("常态水位最高的赛道：kwB"), "{out}");
        // 正文没有字幕行 → 钩子段不出现，输出对普通文章保持兼容
        assert!(!out.contains("字幕开场钩子"), "{out}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn analyze_output_includes_transcript_hooks_when_body_has_timestamps() {
        let dir = std::env::temp_dir().join("moonpub-analyze-hooks-test");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join(".moonpub")).unwrap();
        let article = dir.join("b.md");
        fs::write(
            &article,
            "# 字幕稿\n\n[00:01] 你知道为什么 90% 的人第一步就错了吗\n[00:45] 中段金句不该进钩子\n",
        )
        .unwrap();
        let out = analyze_article(&dir, &article, "xhs", 2).unwrap();
        assert!(out.contains("字幕开场钩子"), "{out}");
        assert!(out.contains("90%"), "{out}");
        assert!(out.contains("↳ 出处：subtitle @ 00:01"), "{out}");
        assert!(!out.contains("中段金句"), "{out}");
        let _ = fs::remove_dir_all(&dir);
    }
}
