//! 小红书下拉词的意图分桶：**纯本地句式启发式**，不联网、不调 AI、不读任何平台字段。
//!
//! 为什么只做句式：下拉词本身就是用户键入的短语，句式（疑问词、比较/推荐/确认/避坑词）
//! 是唯一不依赖外部数据就能读出来的信号。要判断一个词属于品类词还是长尾词，得有行业
//! 词典或平台后台数据，本模块没有，所以**不做**——做了就是假装分好了类。
//!
//! 标记表的来源：2026-12-03 一篇公开文章对下拉词意图的描述——找需求（「什么 XXX 可以」
//! 「XX 哪里有 XX」）、找选项（比较类、推荐类）、做决策（确认类、避坑类），以及「什么」
//! 是兴趣、「有没有」是探索、「怎么」是执行。**那是别人的经验总结，不是平台口径**；其中
//! 「如何」「怎么选」「选购」「挑选」等是本项目按同义扩展的，改标记表时在注释里说清楚
//! 哪条来自原文、哪条是扩展。
//!
//! 判不出就留在 `unknown`：2026-12-13 实测的 100 个下拉词里绝大多数是「种子词 + 后缀」
//! 的短语（`小红书运营招聘` / `小红书运营收费` / `小红书运营陪跑`），不带任何疑问句式，
//! 落进 `unknown` 是**预期结果**而不是缺陷。报告必须把四个阶段的计数一起给出来，让
//! 「判不出的比例」永远看得见——把 `unknown` 硬塞进某个阶段，读者就会以为这份词库已经
//! 分好类了，而实际上大部分词一个标记都没命中。

use serde::Serialize;

/// 用户搜这个词时所处的阶段。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum IntentStage {
    /// 找需求：知道自己有问题，还不知道有哪些选项。
    Need,
    /// 找选项：开始筛选，比参数、找推荐。
    Options,
    /// 做决策：差临门一脚，确认类、避坑类。
    Decision,
    /// 一个阶段标记都没命中。
    Unknown,
}

impl IntentStage {
    /// 计数与文本输出里的固定顺序。
    pub const ALL: [IntentStage; 4] = [Self::Need, Self::Options, Self::Decision, Self::Unknown];

    /// 文本输出用的中文标签。
    pub fn label(self) -> &'static str {
        match self {
            Self::Need => "找需求",
            Self::Options => "找选项",
            Self::Decision => "做决策",
            Self::Unknown => "判不出",
        }
    }
}

/// 疑问词线索。**独立于阶段**：一个词可以只有线索没有阶段（「有没有小红书运营」），
/// 也可以两者都有（「什么空气炸锅推荐」= 兴趣 + 找选项），也可以只有阶段没有线索
/// （「空气炸锅推荐」）。两个轴不互相推导。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum IntentCue {
    /// 「什么」——兴趣。
    Interest,
    /// 「有没有」——探索。
    Explore,
    /// 「怎么」/「如何」——执行。
    Execute,
    /// 没有疑问词线索。
    None,
}

/// 做决策（确认类、避坑类）。优先级最高：这类词最具体。
const DECISION_MARKERS: &[&str] = &[
    "值得",
    "靠谱",
    "真的",
    "假的",
    "是不是",
    "有用吗",
    "好用吗",
    "避坑",
    "踩雷",
    "缺点",
    "后悔",
    "翻车",
    "智商税",
    "骗",
];

/// 找选项（比较类、推荐类）。
const OPTIONS_MARKERS: &[&str] = &[
    "哪个",
    "哪家",
    "对比",
    "区别",
    "差异",
    "排行",
    "榜单",
    "排名",
    "测评",
    "评测",
    "横评",
    "推荐",
    "安利",
    "种草",
    "好物",
    "合集",
    "攻略",
    "清单",
    "盘点",
    "必买",
    "必入",
    // 以下是本项目按同义扩展的（原文只说「比较类、推荐类」）。
    "怎么选",
    "如何选",
    "选购",
    "挑选",
    "怎么挑",
];

/// 找需求的相邻标记。
const NEED_MARKERS: &[&str] = &["怎么找", "如何找"];

/// 找需求的搭配句式：两个词都要出现、且**前一个在前**，中间允许隔着用户自己填的词。
///
/// 原文写的句式是「什么 XXX 可以」「XX 哪里有 XX」，写成相邻标记会漏掉中间有词的情况；
/// 「可以…哪些」「能…哪些」是 2026-12-13 实测词「空气炸锅可以做哪些美食」补的，
/// **不是原文的句式**。顺序反过来（「哪些…可以」）不匹配，宁可留在 `unknown` 也不硬塞。
const NEED_PAIRS: &[(&str, &str, &str)] = &[
    ("什么", "可以", "什么…可以"),
    ("什么", "能", "什么…能"),
    ("哪里", "有", "哪里…有"),
    ("哪里", "买", "哪里…买"),
    ("哪里", "能", "哪里…能"),
    ("哪儿", "有", "哪儿…有"),
    ("哪儿", "买", "哪儿…买"),
    ("哪儿", "能", "哪儿…能"),
    ("可以", "哪些", "可以…哪些"),
    ("能", "哪些", "能…哪些"),
];

/// 「什么」是兴趣。
const INTEREST_MARKERS: &[&str] = &["什么"];
/// 「有没有」是探索。
const EXPLORE_MARKERS: &[&str] = &["有没有"];
/// 「怎么」是执行；「如何」是本项目按同义补的。
const EXECUTE_MARKERS: &[&str] = &["怎么", "如何"];

/// 随报告一起出去的方法说明：下游读到标签时必须同时读到「这是本地启发式」。
pub const INTENT_METHOD: &str = "本地句式启发式：只看词面标记（确认/避坑 → 做决策，比较/推荐 \
→ 找选项，「什么…可以」「哪里有」→ 找需求；「什么」兴趣、「有没有」探索、「怎么/如何」执行），\
不联网、不调 AI、不读平台字段；一个标记都没命中就是 unknown。";

/// 一个词的意图标签。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct IntentTag {
    pub stage: IntentStage,
    pub cue: IntentCue,
    /// 命中的**全部**阶段标记，顺序固定为 decision → options → need。
    ///
    /// 空表示一个都没命中（此时 `stage` 必然是 `Unknown`）。只留赢家就看不出标记表
    /// 有多重叠，所以全记。
    pub signals: Vec<&'static str>,
}

/// 一个词和它的意图标签（JSON 里是扁平对象：`keyword` / `stage` / `cue` / `signals`）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TaggedKeyword {
    pub keyword: String,
    #[serde(flatten)]
    pub tag: IntentTag,
}

/// 四个阶段的计数。`unknown` 必须一直看得见——它通常是大头。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct IntentCounts {
    pub need: usize,
    pub options: usize,
    pub decision: usize,
    pub unknown: usize,
}

impl IntentCounts {
    pub fn count(&self, stage: IntentStage) -> usize {
        match stage {
            IntentStage::Need => self.need,
            IntentStage::Options => self.options,
            IntentStage::Decision => self.decision,
            IntentStage::Unknown => self.unknown,
        }
    }

    fn bump(&mut self, stage: IntentStage) {
        match stage {
            IntentStage::Need => self.need += 1,
            IntentStage::Options => self.options += 1,
            IntentStage::Decision => self.decision += 1,
            IntentStage::Unknown => self.unknown += 1,
        }
    }
}

/// 一批词的意图分桶结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct IntentSummary {
    /// 方法说明（[`INTENT_METHOD`]）：标签是本地启发式，不是平台口径。
    pub method: &'static str,
    pub counts: IntentCounts,
    /// 去重后的全部词，按 UTF-8 字节序排序。
    pub keywords: Vec<TaggedKeyword>,
}

fn hits(markers: &[&'static str], keyword: &str) -> Vec<&'static str> {
    markers
        .iter()
        .copied()
        .filter(|marker| keyword.contains(marker))
        .collect()
}

/// 搭配句式命中：两个词都出现、且前一个在前（中间可以隔着别的词）。
fn pair_hits(
    pairs: &[(&'static str, &'static str, &'static str)],
    keyword: &str,
) -> Vec<&'static str> {
    pairs
        .iter()
        .filter(|(first, second, _)| {
            keyword
                .find(first)
                .is_some_and(|at| keyword[at + first.len()..].contains(second))
        })
        .map(|(_, _, label)| *label)
        .collect()
}

fn contains_any(markers: &[&str], keyword: &str) -> bool {
    markers.iter().any(|marker| keyword.contains(marker))
}

fn cue_of(keyword: &str) -> IntentCue {
    if contains_any(INTEREST_MARKERS, keyword) {
        IntentCue::Interest
    } else if contains_any(EXPLORE_MARKERS, keyword) {
        IntentCue::Explore
    } else if contains_any(EXECUTE_MARKERS, keyword) {
        IntentCue::Execute
    } else {
        IntentCue::None
    }
}

/// 给一个词打标签。
///
/// 阶段优先级固定为 **做决策 > 找选项 > 找需求**：一个词同时命中多类时取最具体的那个，
/// 但 `signals` 记下全部命中。一个都没命中就是 `Unknown`，不许硬塞。
pub fn classify(keyword: &str) -> IntentTag {
    let decision = hits(DECISION_MARKERS, keyword);
    let options = hits(OPTIONS_MARKERS, keyword);
    let mut need = hits(NEED_MARKERS, keyword);
    need.extend(pair_hits(NEED_PAIRS, keyword));
    let stage = if !decision.is_empty() {
        IntentStage::Decision
    } else if !options.is_empty() {
        IntentStage::Options
    } else if !need.is_empty() {
        IntentStage::Need
    } else {
        IntentStage::Unknown
    };
    let mut signals = decision;
    signals.extend(options);
    signals.extend(need);
    IntentTag {
        stage,
        cue: cue_of(keyword),
        signals,
    }
}

/// 给一批词打标签：内部排序 + 去重，所以 `keywords.len()` 永远等于这批词的不重复数量
/// （`xhs_keywords::all_keywords` 用的是同一套排序去重，两者长度必须相等）。
pub fn tag_keywords<'a, I>(keywords: I) -> IntentSummary
where
    I: IntoIterator<Item = &'a str>,
{
    let mut all: Vec<&str> = keywords.into_iter().collect();
    all.sort_unstable();
    all.dedup();
    let mut counts = IntentCounts::default();
    let keywords = all
        .into_iter()
        .map(|keyword| {
            let tag = classify(keyword);
            counts.bump(tag.stage);
            TaggedKeyword {
                keyword: keyword.to_owned(),
                tag,
            }
        })
        .collect();
    IntentSummary {
        method: INTENT_METHOD,
        counts,
        keywords,
    }
}

/// 文本输出：先给四个阶段的计数，再逐条列出**非 `unknown`** 的词。
///
/// `unknown` 的词只给数字、不逐条重复——它们在上面的节点列表里已经列过了，重复一遍
/// 只会把「判不出的比例」淹掉。
pub fn summary_text(summary: &IntentSummary) -> String {
    let mut out = String::from("  意图分桶（本地句式启发式，判不出就留在 unknown）\n");
    let counts = IntentStage::ALL
        .iter()
        .map(|stage| format!("{} {}", stage.label(), summary.counts.count(*stage)))
        .collect::<Vec<_>>()
        .join(" · ");
    out.push_str(&format!("    {counts}\n"));
    for tagged in &summary.keywords {
        if tagged.tag.stage == IntentStage::Unknown {
            continue;
        }
        out.push_str(&format!(
            "    · [{}] {}（{}）\n",
            tagged.tag.stage.label(),
            tagged.keyword,
            tagged.tag.signals.join("、")
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_is_never_forced_into_a_bucket() {
        // 2026-12-13 实测的真实下拉词：种子词 + 后缀，不带任何疑问句式。
        for word in [
            "小红书运营招聘",
            "小红书运营收费",
            "小红书运营陪跑",
            "小红书运营获客",
            "",
        ] {
            let tag = classify(word);
            assert_eq!(tag.stage, IntentStage::Unknown, "{word}");
            assert_eq!(tag.cue, IntentCue::None, "{word}");
            assert!(tag.signals.is_empty(), "{word}");
        }
    }

    #[test]
    fn priority_is_decision_then_options_then_need() {
        assert_eq!(classify("空气炸锅避坑推荐").stage, IntentStage::Decision);
        assert_eq!(classify("空气炸锅推荐哪里有").stage, IntentStage::Options);
        assert_eq!(classify("哪里有空气炸锅可以买").stage, IntentStage::Need);
    }

    #[test]
    fn every_matched_marker_is_recorded_not_just_the_winner() {
        let tag = classify("空气炸锅避坑推荐哪里有");
        // 顺序固定为 decision → options → need；只留赢家就看不出标记表有多重叠。
        assert_eq!(tag.signals, vec!["避坑", "推荐", "哪里…有"]);
        assert_eq!(tag.stage, IntentStage::Decision);
    }

    #[test]
    fn a_measured_need_word_is_not_lost_to_adjacency() {
        // 2026-12-13 实测的真实下拉词：原文句式是「什么 XXX 可以」，写成相邻标记会把它
        // 漏成 unknown。
        let tag = classify("空气炸锅可以做哪些美食");
        assert_eq!(tag.stage, IntentStage::Need);
        assert_eq!(tag.signals, vec!["可以…哪些"]);
        // 顺序反过来不算：句式是「疑问词在前」，宁可留在 unknown 也不硬塞。
        assert_eq!(classify("哪些空气炸锅可以买").stage, IntentStage::Unknown);
    }

    #[test]
    fn the_cue_axis_is_independent_of_the_stage() {
        // 只有线索没有阶段。
        let bare = classify("有没有小红书运营");
        assert_eq!(bare.stage, IntentStage::Unknown);
        assert_eq!(bare.cue, IntentCue::Explore);
        // 两者都有。
        let both = classify("什么空气炸锅推荐");
        assert_eq!(both.stage, IntentStage::Options);
        assert_eq!(both.cue, IntentCue::Interest);
        // 只有阶段没有线索。
        let stage_only = classify("空气炸锅推荐");
        assert_eq!(stage_only.stage, IntentStage::Options);
        assert_eq!(stage_only.cue, IntentCue::None);
    }

    #[test]
    fn counts_add_up_to_the_tagged_keywords() {
        let summary = tag_keywords([
            "小红书运营招聘",
            "空气炸锅推荐",
            "空气炸锅避坑",
            "空气炸锅避坑",
        ]);
        // 重复词只算一次。
        assert_eq!(summary.keywords.len(), 3);
        let total: usize = IntentStage::ALL
            .iter()
            .map(|stage| summary.counts.count(*stage))
            .sum();
        assert_eq!(total, summary.keywords.len());
        assert_eq!(summary.counts.need, 0);
        assert_eq!(summary.counts.options, 1);
        assert_eq!(summary.counts.decision, 1);
        assert_eq!(summary.counts.unknown, 1);
    }

    #[test]
    fn the_serialized_stage_and_cue_names_are_stable() {
        // 报告里出去的机读名就是这些字符串：改 `serde` 命名策略或改枚举名都会改掉它们，
        // 下游脚本按名字读，所以在这里钉死。
        for (stage, name) in [
            (IntentStage::Need, "need"),
            (IntentStage::Options, "options"),
            (IntentStage::Decision, "decision"),
            (IntentStage::Unknown, "unknown"),
        ] {
            let json = serde_json::to_value(stage).expect("serialize");
            assert_eq!(json.as_str(), Some(name), "{stage:?}");
        }
        for (cue, name) in [
            (IntentCue::Interest, "interest"),
            (IntentCue::Explore, "explore"),
            (IntentCue::Execute, "execute"),
            (IntentCue::None, "none"),
        ] {
            let json = serde_json::to_value(cue).expect("serialize");
            assert_eq!(json.as_str(), Some(name), "{cue:?}");
        }
    }

    #[test]
    fn the_serialized_tag_is_flat_and_machine_readable() {
        let summary = tag_keywords(["空气炸锅推荐"]);
        let json = serde_json::to_value(&summary.keywords[0]).expect("serialize");
        assert_eq!(json["keyword"], "空气炸锅推荐");
        assert_eq!(json["stage"], "options");
        assert_eq!(json["cue"], "none");
        assert_eq!(json["signals"][0], "推荐");
        assert_eq!(json["signals"].as_array().map(Vec::len), Some(1));
    }

    #[test]
    fn summary_text_never_hides_the_unknown_share() {
        let summary = tag_keywords(["小红书运营招聘", "空气炸锅推荐"]);
        let text = summary_text(&summary);
        assert!(text.contains("本地句式启发式"), "{text}");
        assert!(text.contains("找选项 1"), "{text}");
        assert!(text.contains("判不出 1"), "{text}");
        assert!(text.contains("[找选项] 空气炸锅推荐（推荐）"), "{text}");
        // unknown 的词不逐条重复（节点列表里已经列过），只给数字。
        assert!(!text.contains("[判不出]"), "{text}");
    }
}
