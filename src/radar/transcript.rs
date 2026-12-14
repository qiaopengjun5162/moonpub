//! 字幕文稿 → 开场钩子（输入侧方案第 5 步的字幕源，Stanley 的「前 3 秒字幕钩子」）。
//!
//! 上游 `bili subtitle` 把视频字幕变成 `[mm:ss] 文本` 的 Markdown 文稿；本模块只做它的
//! **下游**：从文稿里挑出开场窗口内信息量最大的几句，每句挂可核对的时间戳出处，构造
//! `TopicCandidate` 经 `TopicReceipt` 守卫后才进输出。不抓平台、不转写、不调模型——
//! 纯本地解析，成本护栏恒为零。
//!
//! # 为什么只要开场窗口
//! 短视频的钩子集中在开头几秒；把整篇字幕混进来打分，长视频的中段金句会挤掉真正的
//! 开场钩子。窗口是**程序规则**，不是提示词里的一句「注意开头」。
//!
//! # 置信度从哪来
//! `Confidence` 只能由 [`Confidence::from_counts`] 从程序命中的规则数算出，模型自评的
//! 裸分数进不来。命中规则数只是排序与置信度依据，不淘汰候选——钩子素材来自正文，
//! 不靠模型编。
//!
//! # 评论源：默认关
//! 方案第 5 步明确评论源默认关：抓 X / 小红书 / 抖音的评论踩平台条款，与 YouTube 官方
//! 字幕接口不是一回事。本模块**刻意不实现评论抓取**；将来若接，须单独评估条款并默认
//! 关闭，不得借字幕源的名义绕过。

use super::topic::{Confidence, CostGuard, Evidence, TopicCandidate, TopicReceipt};

/// 开场窗口的秒数（Stanley 的「前 3 秒字幕钩子」）。
pub(crate) const OPENING_WINDOW_SECS: f64 = 3.0;

/// 默认取几条钩子。
pub(crate) const DEFAULT_TOP: usize = 3;

/// 打分规则总数——`Confidence::from_counts` 的分母。
const HOOK_RULES: usize = 4;

/// 一条带时间戳的字幕行。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TimedLine {
    pub secs: f64,
    pub text: String,
}

/// 解析 `[mm:ss] 文本` / `[h:mm:ss] 文本`，与 `bili subtitle` 的 `format_timestamp` 对齐。
/// 不匹配的行返回 `None`，不猜——正文里出现的时间戳才解析，普通句子原样略过。
fn parse_timestamped_line(line: &str) -> Option<TimedLine> {
    let line = line.trim();
    // find 的索引相对「去掉 [ 之后」的串：+1 补回 [ 的偏移，+1 跳过 ]。
    let close = line.strip_prefix('[')?.find(']')? + 2;
    let stamp = &line[1..close - 1];
    let mut secs = 0.0;
    for part in stamp.split(':') {
        if part.is_empty() {
            return None;
        }
        let value: f64 = part.parse().ok()?;
        if !value.is_finite() || value < 0.0 {
            return None;
        }
        secs = secs * 60.0 + value;
    }
    let text = line[close..].trim();
    if text.is_empty() {
        return None;
    }
    Some(TimedLine {
        secs,
        text: text.to_owned(),
    })
}

/// 开场窗口内、信息量最大的几句。排序规则全为程序判定：
/// ① 含数字 ② 含疑问词 ③ 含反差词 ④ 长度适中（8–40 字）。
/// 同分按时间升序——窗口里更早的一句更可能是钩子。
fn ranked_opening_lines(text: &str, window_secs: f64) -> Vec<(TimedLine, usize)> {
    let mut lines: Vec<(TimedLine, usize)> = text
        .lines()
        .filter_map(parse_timestamped_line)
        .filter(|l| l.secs <= window_secs && l.secs >= 0.0)
        .map(|l| {
            let hits = hook_hits(&l.text);
            (l, hits)
        })
        .collect();
    lines.sort_by(|a, b| {
        b.1.cmp(&a.1)
            .then_with(|| a.0.secs.partial_cmp(&b.0.secs).unwrap())
    });
    lines
}

fn hook_hits(text: &str) -> usize {
    let mut hits = 0;
    if text.chars().any(|c| c.is_ascii_digit()) {
        hits += 1;
    }
    if ["吗", "为什么", "怎么", "如何", "凭什么"]
        .iter()
        .any(|k| text.contains(k))
    {
        hits += 1;
    }
    if ["但", "却", "其实", "反而", "而是"]
        .iter()
        .any(|k| text.contains(k))
    {
        hits += 1;
    }
    let chars = text.chars().count();
    if (8..=40).contains(&chars) {
        hits += 1;
    }
    hits
}

fn stamp(secs: f64) -> String {
    let total = secs.max(0.0) as u64;
    format!("{:02}:{:02}", total / 60, total % 60)
}

/// 从字幕文稿里蒸馏开场钩子。纯本地分析，`CostGuard::free()`——无网络、无付费接口。
/// 守卫在 `TopicReceipt::from_candidates` 里就地执行；空出处的行进不了输出。
pub(crate) fn opening_hooks(text: &str, window_secs: f64, top: usize) -> TopicReceipt {
    let candidates: Vec<TopicCandidate> = ranked_opening_lines(text, window_secs)
        .into_iter()
        .take(top)
        .map(|(line, hits)| {
            let at = stamp(line.secs);
            TopicCandidate::new(
                format!("开场钩子 @{at}"),
                line.text.clone(),
                vec![Evidence::new("subtitle", at, line.text)],
                Confidence::from_counts(hits, HOOK_RULES),
            )
        })
        .collect();
    TopicReceipt::from_candidates(candidates, CostGuard::free())
}

/// 人可读输出段。只有当文稿真的含开场行时才追加，普通文章不受影响。
pub(crate) fn format_hooks(receipt: &TopicReceipt) -> String {
    if receipt.candidates.is_empty() {
        return String::new();
    }
    let mut out = String::from("────────────────────────────────────────\n");
    out.push_str(&format!(
        "字幕开场钩子（前 {:.0} 秒，出处为时间戳）\n",
        OPENING_WINDOW_SECS
    ));
    for candidate in &receipt.candidates {
        out.push_str(&format!("  {} {}\n", candidate.angle, candidate.hook));
        if let Some(evidence) = candidate.evidence.first() {
            out.push_str(&format!(
                "    ↳ 出处：{} @ {}\n",
                evidence.source, evidence.ref_id
            ));
        }
    }
    out.push_str(&format!("  ✓ {}\n", receipt.detail));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn transcript() -> &'static str {
        "# 视频标题\n\n> 来源：测试\n\n\
         [00:00] 大家好今天聊聊一个话题\n\
         [00:01] 你知道为什么 90% 的人第一步就错了吗\n\
         [00:02] 其实答案不是努力而是方法\n\
         [00:45] 这条中段金句信息量最大但已经在 45 秒\n"
    }

    #[test]
    fn parses_mm_ss_timestamp() {
        let line = parse_timestamped_line("[00:03] 一句字幕").unwrap();
        assert_eq!(line.secs, 3.0);
        assert_eq!(line.text, "一句字幕");
    }

    #[test]
    fn parses_hour_timestamp() {
        let line = parse_timestamped_line("[1:02:03] 一句字幕").unwrap();
        assert_eq!(line.secs, 3723.0);
    }

    #[test]
    fn plain_sentence_is_not_a_timestamp() {
        assert!(parse_timestamped_line("这是一句普通正文").is_none());
        assert!(parse_timestamped_line("[00:xx] 坏时间戳").is_none());
        assert!(parse_timestamped_line("[00:03]   ").is_none());
    }

    #[test]
    fn opening_window_excludes_mid_video_gold() {
        // 可证伪用例：45 秒那条信息量最大，但不在开场窗口里，不许进候选。
        let receipt = opening_hooks(transcript(), OPENING_WINDOW_SECS, DEFAULT_TOP);
        assert_eq!(receipt.candidates.len(), 3);
        assert!(
            receipt.candidates.iter().all(|c| !c.hook.contains("45 秒")),
            "开场窗口外的金句不得挤掉开场钩子"
        );
    }

    #[test]
    fn higher_signal_line_ranks_first() {
        // 00:01 同时命中数字+疑问+长度，00:02 命中反差+长度，00:00 只命中长度。
        let receipt = opening_hooks(transcript(), OPENING_WINDOW_SECS, DEFAULT_TOP);
        assert!(receipt.candidates[0].hook.contains("90%"));
    }

    #[test]
    fn every_hook_carries_timestamp_evidence() {
        let receipt = opening_hooks(transcript(), OPENING_WINDOW_SECS, DEFAULT_TOP);
        for candidate in &receipt.candidates {
            let evidence = candidate.evidence.first().expect("钩子必须挂证据");
            assert_eq!(evidence.source, "subtitle");
            assert!(evidence.ref_id.contains(':'));
            assert_eq!(evidence.quote, candidate.hook);
            assert!(candidate.is_grounded());
        }
    }

    #[test]
    fn confidence_comes_from_rule_counts() {
        let receipt = opening_hooks(transcript(), OPENING_WINDOW_SECS, DEFAULT_TOP);
        // 命中 3/4 的那条置信度应当高于只命中 1/4 的那条。
        let scored = receipt
            .candidates
            .iter()
            .map(|c| (c.hook.clone(), c.confidence.value()))
            .collect::<Vec<_>>();
        let top = scored.iter().find(|(h, _)| h.contains("90%")).unwrap().1;
        let low = scored.iter().find(|(h, _)| h.contains("大家好")).unwrap().1;
        assert!(top > low, "置信度必须来自程序命中数，不是模型自评");
    }

    #[test]
    fn no_timestamp_lines_yields_no_hooks() {
        let receipt = opening_hooks(
            "# 标题\n\n普通正文，没有时间戳。\n",
            OPENING_WINDOW_SECS,
            DEFAULT_TOP,
        );
        assert!(receipt.candidates.is_empty());
        assert!(!receipt.is_ok());
        assert!(format_hooks(&receipt).is_empty());
    }

    #[test]
    fn top_limits_hook_count() {
        let receipt = opening_hooks(transcript(), OPENING_WINDOW_SECS, 1);
        assert_eq!(receipt.candidates.len(), 1);
    }

    #[test]
    fn free_cost_guard_allows_local_parsing() {
        let receipt = opening_hooks(transcript(), OPENING_WINDOW_SECS, DEFAULT_TOP);
        assert!(receipt.cost.within_budget());
        assert!(receipt.detail.contains("可核对出处"));
    }
}
