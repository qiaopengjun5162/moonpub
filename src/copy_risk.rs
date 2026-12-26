//! 文案风险扫描：公众号文章里的广告法极限词与违规表述。
//!
//! 这是一道**只读**的发布前提示，不是法律意见，也不代替人工判断。
//!
//! 分两级：`High` 是广告法明确禁止、公众号文章同样适用的说法；`Notice` 依赖
//! 上下文（科普文章里的「治疗」、技术文章里的「最大」），只提示不拦。preflight
//! 拿到命中一律记 warn——把叙述里的「最好的做法」硬拦下来，门禁就会变成噪音，
//! 真问题反而被淹掉（与 `cover_safe_zone` 同一取舍）。
//!
//! 分类思路参考 luobo-design（MIT）的 `copy_words.json`；词表取舍与匹配实现
//! 均为本项目自写，没有复制其代码。

use crate::article::strip_frontmatter;

/// 命中级别。`High` 建议发布前改掉，`Notice` 需要作者自己判断语境。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    High,
    Notice,
}

impl Level {
    /// preflight 的 message 全是英文，这里的标签跟着用英文，免得一条消息里中英混排。
    pub fn label(self) -> &'static str {
        match self {
            Level::High => "high-risk",
            Level::Notice => "notice",
        }
    }
}

/// 一处命中。`origin` 指向「标题 / 摘要 / 正文第几行」，用户照着能直接定位。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub rule_id: &'static str,
    pub level: Level,
    pub word: String,
    pub origin: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CopyRiskReport {
    pub hits: Vec<Hit>,
}

impl CopyRiskReport {
    pub fn is_clean(&self) -> bool {
        self.hits.is_empty()
    }

    pub fn high_hits(&self) -> Vec<&Hit> {
        self.hits
            .iter()
            .filter(|h| h.level == Level::High)
            .collect()
    }

    pub fn notice_hits(&self) -> Vec<&Hit> {
        self.hits
            .iter()
            .filter(|h| h.level == Level::Notice)
            .collect()
    }

    /// 命中的规则 id（去重，保持首次出现顺序），给 preflight 的 message 用：
    /// 读者看到 `absolute` 就知道是极限词那一类，不用逐词猜。
    pub fn rule_ids(&self) -> Vec<&'static str> {
        let mut seen: Vec<&'static str> = Vec::new();
        for hit in &self.hits {
            if !seen.contains(&hit.rule_id) {
                seen.push(hit.rule_id);
            }
        }
        seen
    }

    /// 汇成一行给 preflight 的 message 用：`high-risk 最佳@title、第一@body:L12`。
    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        for (label, group) in [
            (Level::High.label(), self.high_hits()),
            (Level::Notice.label(), self.notice_hits()),
        ] {
            if group.is_empty() {
                continue;
            }
            let listed: Vec<String> = group
                .iter()
                .take(5)
                .map(|h| format!("{}@{}", h.word, h.origin))
                .collect();
            let more = if group.len() > 5 {
                format!(" 等 {} 处", group.len())
            } else {
                String::new()
            };
            parts.push(format!("{label} {}{more}", listed.join("、")));
        }
        parts.join("；")
    }
}

/// 纯词表规则。
struct WordRule {
    id: &'static str,
    level: Level,
    words: &'static [&'static str],
}

/// 「第一」后面跟这些字时是序数或量词（第一杯、第一次、第一步、第一行），不是排名宣称。
/// 句读也算：`第一，我们先看…` 是列举，不是「行业第一」。
/// 「第一名」「第一品牌」不在表里，那两个是排名宣称。
const FIRST_SAFE_NEXT: &[char] = &[
    '杯', '份', '次', '天', '步', '期', '周', '个', '件', '单', '位', '组', '轮', '节', '课', '排',
    '行', '条', '章', '段', '点', '代', '版', '层', '届', '批', '句', '项', '款', '目', '，', '、',
    '：', ',', ':',
];

const WORD_RULES: &[WordRule] = &[
    WordRule {
        id: "absolute",
        level: Level::High,
        words: &[
            "最佳",
            "最优",
            "最高级",
            "最低价",
            "最便宜",
            "最先进",
            "最受欢迎",
            "最正宗",
            "史上最",
            "全网最",
            "国家级",
            "世界级",
            "全球首",
            "顶级",
            "极品",
            "独家",
            "绝无仅有",
            "史无前例",
            "万能",
            "全国领先",
            "遥遥领先",
            "至尊",
            "巅峰",
        ],
    },
    WordRule {
        // 单字「最 X」在中文里既是极限宣称也是普通形容词（最好的做法、最大的坑），
        // 硬判成违规会让技术文章天天报警；这里只提示，判不判交给作者。
        id: "absolute-soft",
        level: Level::Notice,
        words: &["最好", "最强", "最大"],
    },
    WordRule {
        id: "ranking",
        level: Level::High,
        words: &["第一", "首家"],
    },
    WordRule {
        id: "ranking-soft",
        level: Level::Notice,
        words: &["首选", "首个"],
    },
    WordRule {
        id: "guarantee",
        level: Level::High,
        words: &[
            "包过",
            "保过",
            "保证通过",
            "提分保证",
            "无效退款",
            "百分百有效",
            "100%有效",
            "稳赚",
            "零风险",
            "包就业",
            "保录取",
            "保送",
            "胜诉率",
            "包赢",
            "稳赢",
            "100%胜诉",
            "保底收益",
            "无效全额退款",
            "保本",
            "保息",
            "稳赚不赔",
            "包下证",
            "包拿证",
        ],
    },
    WordRule {
        id: "medical-claim",
        level: Level::High,
        words: &["药到病除", "根治", "包治", "壮阳"],
    },
    WordRule {
        // 科普文章写「治疗」「抗癌」是正常叙述，只有带货文案才违规。
        id: "medical-soft",
        level: Level::Notice,
        words: &[
            "治疗",
            "治愈",
            "疗效",
            "降血压",
            "降血糖",
            "降血脂",
            "降三高",
            "抗癌",
            "防癌",
            "排毒",
        ],
    },
    WordRule {
        id: "beauty-claim",
        level: Level::Notice,
        words: &[
            "美白",
            "祛斑",
            "淡斑",
            "防脱",
            "生发",
            "去皱",
            "抗衰老",
            "医美级",
            "零痛感",
            "祛痘",
            "消炎",
        ],
    },
    WordRule {
        id: "price-proof",
        level: Level::Notice,
        words: &["原价", "市场价", "专柜价", "门市价"],
    },
    WordRule {
        id: "earnings",
        level: Level::Notice,
        words: &[
            "躺赚",
            "日赚",
            "轻松月入",
            "年入百万",
            "零基础月入",
            "月入过万",
        ],
    },
    WordRule {
        id: "hiring-bias",
        level: Level::High,
        words: &[
            "限男",
            "限女",
            "男性优先",
            "女性优先",
            "仅限男",
            "仅限女",
            "已婚已育",
            "未婚",
            "本地户口",
            "本地人优先",
        ],
    },
    WordRule {
        id: "festival-wording",
        level: Level::Notice,
        words: &["清明快乐", "端午快乐"],
    },
    WordRule {
        id: "state-symbols",
        level: Level::Notice,
        words: &["国旗", "国徽", "国歌", "军旗", "军徽"],
    },
    WordRule {
        id: "travel-low-price",
        level: Level::High,
        words: &["零团费", "负团费"],
    },
    WordRule {
        id: "superlative-soft",
        level: Level::Notice,
        words: &["最美", "独一无二"],
    },
    WordRule {
        // 微信公众平台自己的红线：诱导分享 / 诱导关注。
        id: "induced-sharing",
        level: Level::Notice,
        words: &[
            "转发到朋友圈",
            "分享到朋友圈",
            "点击右上角",
            "关注后领取",
            "转发领取",
            "集赞",
        ],
    },
    WordRule {
        // 明确的「以转发/分享换解锁或查看结果」交换条件句，微信/抖音/小红书均禁。
        // 只收强指向词；语境词（如「集赞」「点击右上角」）保持上方 Notice 不硬拒。
        id: "induced-share-unlock",
        level: Level::High,
        words: &[
            "转发解锁",
            "分享解锁",
            "转发后解锁",
            "分享后解锁",
            "转发后可查看",
            "分享后可查看",
            "转发后查看答案",
            "分享后查看答案",
            "助力解锁",
            "邀请好友助力",
        ],
    },
];

/// 数字型规则：`prefix + 数字 + suffix`（`prefix` 为空表示任意数字开头）。
struct NumericRule {
    id: &'static str,
    level: Level,
    prefix: &'static str,
    suffix: &'static str,
}

const NUMERIC_RULES: &[NumericRule] = &[
    NumericRule {
        id: "effect-promise",
        level: Level::Notice,
        prefix: "瘦",
        suffix: "斤",
    },
    NumericRule {
        id: "effect-promise",
        level: Level::Notice,
        prefix: "提分",
        suffix: "",
    },
    NumericRule {
        id: "effect-promise",
        level: Level::Notice,
        prefix: "提高",
        suffix: "分",
    },
    NumericRule {
        id: "effect-promise",
        level: Level::Notice,
        prefix: "",
        suffix: "天见效",
    },
    NumericRule {
        id: "scarcity",
        level: Level::Notice,
        prefix: "仅剩",
        suffix: "",
    },
    NumericRule {
        id: "hiring-bias",
        level: Level::High,
        prefix: "",
        suffix: "岁以下",
    },
    // 「转发3个群 / 转发 3 个群 / 转发到3个群」门槛式诱导分享。
    // scan_numeric 要求 prefix 紧贴数字，故空格写进 prefix；各条起点/后缀互斥不会重复命中。
    NumericRule {
        id: "induced-share-unlock",
        level: Level::High,
        prefix: "转发",
        suffix: "个群",
    },
    NumericRule {
        id: "induced-share-unlock",
        level: Level::High,
        prefix: "转发 ",
        suffix: "个群",
    },
    NumericRule {
        id: "induced-share-unlock",
        level: Level::High,
        prefix: "转发 ",
        suffix: " 个群",
    },
    NumericRule {
        id: "induced-share-unlock",
        level: Level::High,
        prefix: "转发到",
        suffix: "个群",
    },
    NumericRule {
        id: "induced-share-unlock",
        level: Level::High,
        prefix: "转发到 ",
        suffix: "个群",
    },
    NumericRule {
        id: "induced-share-unlock",
        level: Level::High,
        prefix: "转发到 ",
        suffix: " 个群",
    },
];

/// 扫一段纯文本（标题、摘要）。`origin` 原样写进命中里。
///
/// 不带行号：标题和摘要本身就是定位，写成 `最佳@title` 比 `最佳@title:L1` 好读。
pub fn scan_plain(text: &str, origin: &str) -> CopyRiskReport {
    let mut hits = Vec::new();
    for line in text.lines() {
        scan_line(&mask_non_prose(line), origin, &mut hits);
    }
    CopyRiskReport { hits }
}

/// 扫整篇 Markdown：跳过 frontmatter、围栏代码块、行内代码、链接目标与 HTML 注释。
///
/// 跳过是必须的——代码块里的 `// 第一个版本` 和 URL 里的 `?sort=best` 都不是文案。
pub fn scan_markdown(md: &str) -> CopyRiskReport {
    let body = strip_frontmatter(md);
    let mut hits = Vec::new();
    let mut fence: Option<&'static str> = None;
    let mut in_comment = false;

    for (idx, raw) in body.lines().enumerate() {
        let trimmed = raw.trim_start();
        if let Some(marker) = fence {
            if trimmed.starts_with(marker) {
                fence = None;
            }
            continue;
        }
        if let Some(marker) = fence_marker(trimmed) {
            fence = Some(marker);
            continue;
        }

        let line = mask_html_comment(raw, &mut in_comment);
        scan_line(
            &mask_non_prose(&line),
            &format!("body:L{}", idx + 1),
            &mut hits,
        );
    }

    CopyRiskReport { hits }
}

/// 打包产物（`compliance.json` / `checks.json`）里的非阻断 `copy_risk` 段。
///
/// 打包端一律 `blocking: false`：只提示不翻 `passed`。发布侧要不要对 `high-risk`
/// 硬拒由各平台发布命令自己决定（如 `xhs-publish --execute`、`channels-publish --execute`）。
pub fn json_block(hits: &[Hit]) -> serde_json::Value {
    let report = CopyRiskReport {
        hits: hits.to_vec(),
    };
    serde_json::json!({
        "blocking": false,
        "hits": hits.iter().map(|h| serde_json::json!({
            "rule_id": h.rule_id,
            "level": h.level.label(),
            "word": h.word,
            "origin": h.origin,
        })).collect::<Vec<_>>(),
        "summary": report.summary(),
    })
}

/// 围栏标记：```` ``` ```` 或 `~~~`，取前三个字符当状态。
fn fence_marker(trimmed: &str) -> Option<&'static str> {
    if trimmed.starts_with("```") {
        Some("```")
    } else if trimmed.starts_with("~~~") {
        Some("~~~")
    } else {
        None
    }
}

/// 把行内代码和链接目标换成空格，保留其余文字。
///
/// 换空格而不是删掉：删掉会把 `见`code`最佳` 粘成 `见最佳`，凭空造出一个命中。
fn mask_non_prose(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut in_code = false;
    let mut chars = line.chars().peekable();

    while let Some(c) = chars.next() {
        if c == '`' {
            in_code = !in_code;
            out.push(' ');
        } else if in_code {
            out.push(' ');
        } else if c == ']' && chars.peek() == Some(&'(') {
            // 链接目标 `](...)`：括号里的 URL 不进正文，不该参与匹配。
            out.push(']');
            out.push(' ');
            chars.next();
            push_masked_link_target(&mut out, &mut chars);
        } else {
            out.push(c);
        }
    }
    out
}

/// 吞掉 `](` 之后的链接目标，按括号深度配对，逐字符补空格；最后的 `)` 不补空格。
fn push_masked_link_target(out: &mut String, chars: &mut std::iter::Peekable<std::str::Chars<'_>>) {
    let mut depth = 1;
    for next in chars.by_ref() {
        if next == '(' {
            depth += 1;
        } else if next == ')' {
            depth -= 1;
            if depth == 0 {
                break;
            }
        }
        out.push(' ');
    }
}

/// 跨行的 HTML 注释整段跳过。`in_comment` 由调用方在行之间带着走。
fn mask_html_comment(line: &str, in_comment: &mut bool) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;

    loop {
        if *in_comment {
            match rest.find("-->") {
                Some(end) => {
                    push_spaces(&mut out, end + 3);
                    rest = &rest[end + 3..];
                    *in_comment = false;
                }
                None => return out,
            }
        } else {
            match rest.find("<!--") {
                Some(start) => {
                    out.push_str(&rest[..start]);
                    push_spaces(&mut out, 3);
                    rest = &rest[start + 4..];
                    *in_comment = true;
                }
                None => {
                    out.push_str(rest);
                    return out;
                }
            }
        }
    }
}

fn push_spaces(out: &mut String, n: usize) {
    for _ in 0..n {
        out.push(' ');
    }
}

fn scan_line(line: &str, origin: &str, hits: &mut Vec<Hit>) {
    for rule in WORD_RULES {
        for word in rule.words {
            // 用 `match_indices` 而不是手推 `from`：`from + rel` 与 `idx + word.len()`
            // 都是循环的**推进量**，换成 `*` / `-` 之后索引不再单调前进，函数永不返回——
            // 实测这四个变异体全部记成 Timeout（第三类：变异后永不返回，不是等价变异）。
            // 声明式写法没有可变的推进量，这族噪音随之消失；语义逐字节相同
            // （`match_indices` 同样是不重叠匹配、按字节位置给出）。
            for (idx, _) in line.match_indices(word) {
                if is_exempt(line, word, idx) {
                    continue;
                }
                hits.push(Hit {
                    rule_id: rule.id,
                    level: rule.level,
                    word: (*word).to_owned(),
                    origin: origin.to_owned(),
                });
            }
        }
    }

    for rule in NUMERIC_RULES {
        scan_numeric(line, rule, origin, hits);
    }
}

/// 「第一」后接序数/量词时不是排名宣称。
fn is_exempt(line: &str, word: &str, idx: usize) -> bool {
    if word != "第一" {
        return false;
    }
    let after = &line[idx + word.len()..];
    match after.chars().next() {
        Some(next) => FIRST_SAFE_NEXT.contains(&next),
        // 行尾的「第一」没有后文可判，按命中处理。
        None => false,
    }
}

fn scan_numeric(line: &str, rule: &NumericRule, origin: &str, hits: &mut Vec<Hit>) {
    let starts: Vec<usize> = if rule.prefix.is_empty() {
        line.char_indices()
            .filter(|(_, c)| c.is_ascii_digit())
            .map(|(i, _)| i)
            .collect()
    } else {
        // 同上：手推 `from` 同样会养出死循环变异体。留下的 `idx + matched.len()`
        // 不再是推进量——换成 `*` / `-` 只会算出错误的起始位置（可被测试抓住），不会挂住。
        line.match_indices(rule.prefix)
            .map(|(idx, matched)| idx + matched.len())
            .collect()
    };

    for start in starts {
        let rest = &line[start..];
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if digits.is_empty() {
            continue;
        }
        let after = &rest[digits.len()..];
        if !rule.suffix.is_empty() && !after.starts_with(rule.suffix) {
            continue;
        }
        hits.push(Hit {
            rule_id: rule.id,
            level: rule.level,
            word: format!("{}{digits}{}", rule.prefix, rule.suffix),
            origin: origin.to_owned(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{Level, mask_non_prose, scan_markdown, scan_plain};

    fn words(report: &super::CopyRiskReport) -> Vec<String> {
        report.hits.iter().map(|h| h.word.clone()).collect()
    }

    #[test]
    fn flags_absolute_superlatives() {
        let report = scan_plain("这是全网最好的方案", "title");
        assert!(
            report
                .hits
                .iter()
                .any(|h| h.word == "最好" && h.level == Level::Notice),
            "{:?}",
            report.hits
        );
        let report = scan_plain("全网第一的方案", "title");
        assert!(
            report.hits.iter().any(|h| h.word == "第一"),
            "{:?}",
            report.hits
        );
    }

    #[test]
    fn ordinal_first_is_not_a_ranking_claim() {
        for text in [
            "第一步先装依赖",
            "第一次运行会慢",
            "第一杯半价",
            "第一行是标题",
            "第一，我们看日志",
        ] {
            let report = scan_plain(text, "body");
            assert!(
                !report.hits.iter().any(|h| h.word == "第一"),
                "序数「第一」不该命中：{text} -> {:?}",
                report.hits
            );
        }
    }

    #[test]
    fn ranking_claims_are_still_flagged() {
        for text in ["行业第一", "第一名", "第一品牌"] {
            let report = scan_plain(text, "title");
            assert!(
                report.hits.iter().any(|h| h.word == "第一"),
                "排名宣称该命中：{text} -> {:?}",
                report.hits
            );
        }
    }

    #[test]
    fn skips_frontmatter_code_fences_and_inline_code() {
        let md = "---\ntitle: 史上最好的标题\n---\n\n正文。\n\n```bash\n# 第一个版本\necho 最强\n```\n\n行内 `最强` 不算。\n";
        let report = scan_markdown(md);
        assert!(
            report.is_clean(),
            "frontmatter、围栏代码块、行内代码里的词都不该命中：{:?}",
            report.hits
        );
    }

    #[test]
    fn skips_link_targets() {
        let report = scan_markdown("见[文档](https://example.com/?q=最好)即可。\n");
        assert!(
            report.is_clean(),
            "链接目标里的词不该命中：{:?}",
            report.hits
        );
    }

    #[test]
    fn masking_does_not_glue_words_into_a_hit() {
        // 删掉行内代码会把「见」和「最佳」粘成「见最佳」，凭空造出命中；换空格不会。
        let report = scan_markdown("见 `x` 最佳实践\n");
        assert!(
            report.hits.iter().any(|h| h.word == "最佳"),
            "真实存在的「最佳」不该被遮罩吞掉：{:?}",
            report.hits
        );
    }

    #[test]
    fn skips_html_comments() {
        let report = scan_markdown("正文。\n<!-- 史上最好 -->\n<!-- 跨行\n最好 -->\n");
        assert!(report.is_clean(), "注释里的词不该命中：{:?}", report.hits);
    }

    #[test]
    fn numeric_rules_need_digits() {
        let report = scan_plain("月瘦10斤", "body");
        assert!(
            report.hits.iter().any(|h| h.word == "瘦10斤"),
            "{:?}",
            report.hits
        );
        let report = scan_plain("瘦了", "body");
        assert!(report.is_clean(), "没有数字不该命中：{:?}", report.hits);
    }

    #[test]
    fn age_limit_is_high_risk() {
        let report = scan_plain("限35岁以下", "body");
        assert!(
            report
                .hits
                .iter()
                .any(|h| h.level == Level::High && h.word == "35岁以下"),
            "{:?}",
            report.hits
        );
    }

    #[test]
    fn origin_points_at_the_line() {
        let report = scan_markdown("第一行\n\n行业第一在这里\n");
        let hit = report
            .hits
            .iter()
            .find(|h| h.word == "第一")
            .expect("应命中「第一」");
        assert_eq!(hit.origin, "body:L3", "{hit:?}");
    }

    #[test]
    fn summary_groups_by_level() {
        let report = scan_plain("行业第一品牌，最好", "title");
        let summary = report.summary();
        assert!(summary.contains("high-risk"), "{summary}");
        assert!(summary.contains("notice"), "{summary}");
        assert!(summary.contains("第一@title"), "{summary}");
    }

    #[test]
    fn json_block_is_non_blocking_and_lists_hits() {
        let hits = scan_plain("行业第一品牌，最好", "title").hits;
        let block = super::json_block(&hits);
        assert_eq!(block["blocking"], false, "打包端只提示不拦：{block}");
        let listed = block["hits"].as_array().expect("hits 必须是数组");
        assert!(
            listed
                .iter()
                .any(|h| h["word"] == "第一" && h["level"] == "high-risk"),
            "high-risk 命中要带级别与词：{listed:?}"
        );
        assert!(
            listed
                .iter()
                .any(|h| h["word"] == "最好" && h["level"] == "notice"),
            "notice 命中也要保留：{listed:?}"
        );
        assert!(
            block["summary"]
                .as_str()
                .unwrap_or("")
                .contains("第一@title"),
            "summary 沿用报告口径：{block}"
        );
    }

    #[test]
    fn rule_ids_are_deduplicated_in_first_seen_order() {
        let report = scan_plain("最好最强最大，行业第一品牌", "title");
        assert_eq!(report.rule_ids(), vec!["absolute-soft", "ranking"]);
    }

    #[test]
    fn clean_text_reports_nothing() {
        assert!(scan_plain("这是一篇讲 Rust 的技术文章", "title").is_clean());
        assert!(words(&scan_markdown("# 标题\n\n正文一段。\n")).is_empty());
    }

    #[test]
    fn level_groups_do_not_mix() {
        let report = scan_plain("行业第一品牌，最好", "title");
        let high: Vec<&str> = report.high_hits().iter().map(|h| h.word.as_str()).collect();
        let notice: Vec<&str> = report
            .notice_hits()
            .iter()
            .map(|h| h.word.as_str())
            .collect();
        assert_eq!(high, vec!["第一"], "high 只该有排名宣称：{high:?}");
        assert_eq!(notice, vec!["最好"], "notice 只该有软性极限词：{notice:?}");
        assert!(
            report.high_hits().iter().all(|h| h.level == Level::High),
            "high_hits 混进了别的级别：{:?}",
            report.high_hits()
        );
        assert!(
            report
                .notice_hits()
                .iter()
                .all(|h| h.level == Level::Notice),
            "notice_hits 混进了别的级别：{:?}",
            report.notice_hits()
        );
    }

    #[test]
    fn summary_truncates_long_groups_with_a_count() {
        // 超过 5 个同类命中要带「等 N 处」；不超过就不能带（否则 `> 5` 改成
        // `< 5` / `>= 5` 都没人发现）。
        let many = scan_plain("最好最好最好最好最好最好", "body");
        let notice = many.notice_hits();
        assert!(notice.len() > 5, "用例要造出超过 5 个同类命中：{notice:?}");
        let summary = many.summary();
        assert!(
            summary.contains(&format!("等 {} 处", notice.len())),
            "超过 5 个要带总数：{summary}"
        );

        let one = scan_plain("最好", "body");
        assert!(
            !one.summary().contains("等"),
            "没超过 5 个不该带「等 N 处」：{}",
            one.summary()
        );
    }

    #[test]
    fn link_target_with_nested_parens_is_fully_masked() {
        // 目标里有嵌套括号时 depth 必须真的累加，否则遇到第一个 `)` 就 break，
        // 剩下的 URL 会漏进正文参与匹配。
        let report = scan_markdown("见[文档](https://example.com/a(b)最好)即可。\n");
        assert!(
            report.is_clean(),
            "嵌套括号里的词不该命中：{:?}",
            report.hits
        );
    }

    #[test]
    fn text_after_a_link_is_still_scanned() {
        let report = scan_markdown("见[文档](https://example.com)这是行业第一。\n");
        assert!(
            report.hits.iter().any(|h| h.word == "第一"),
            "链接后面的正文仍要参与匹配：{:?}",
            report.hits
        );
    }

    #[test]
    fn comment_masking_keeps_spaces_so_words_cannot_glue() {
        // push_spaces 在被遮罩的位置补等长空格；换成空实现会把两侧文字粘在一起，
        // 「最<!--x-->好」就能凭空粘出命中。
        let report = scan_markdown("最<!--x-->好\n");
        assert!(
            report.is_clean(),
            "注释遮罩必须留空格，否则两侧会粘成命中：{:?}",
            report.hits
        );
    }

    #[test]
    fn summary_lists_exactly_five_hits_without_a_count() {
        // 边界正好卡在 5：`take(5)` 已经把它们全列出来了，再带「等 5 处」自相矛盾。
        // 上一版只测了 6 个和 1 个，`> 5` 改成 `>= 5` 就溜了过去。
        let report = scan_plain("最好最好最好最好最好", "body");
        let notice = report.notice_hits();
        assert_eq!(notice.len(), 5, "用例要恰好造出 5 个同类命中：{notice:?}");
        let summary = report.summary();
        assert!(
            !summary.contains("等"),
            "恰好 5 个已全部列出，不该带「等 N 处」：{summary}"
        );
    }

    #[test]
    fn a_bracket_without_a_paren_is_not_a_link_target() {
        // `&&` 换成 `||` 后，裸 `]` 也会误入链接目标分支：凭空吃掉下一个字符，
        // 再把后面的正文整段吞成空格（没有 `)` 配对，循环跑到行尾）。
        let report = scan_markdown("见[1]行业第一\n");
        assert!(
            report.hits.iter().any(|h| h.word == "第一"),
            "裸 `]` 后面不是 `(`，不该进入链接目标分支：{:?}",
            report.hits
        );
    }

    #[test]
    fn text_after_a_nested_paren_link_is_still_scanned() {
        // depth 的 `+=` 换成 `-=` 后，嵌套括号会把 depth 减到 0 以下，永远等不到
        // `depth == 0`，于是链接之后的整行正文都被吞成空格。
        let report = scan_markdown("见[文档](https://example.com/a(b)c)这是行业第一。\n");
        assert!(
            report.hits.iter().any(|h| h.word == "第一"),
            "嵌套括号必须正确配对，链接之后的正文仍要扫描：{:?}",
            report.hits
        );
    }

    #[test]
    fn mask_non_prose_matches_the_recorded_golden_table() {
        // 重构前录制的行为表：行内代码与链接目标逐字符换成空格，其余原样保留。
        let cases: &[(&str, &str)] = &[
            ("", ""),
            ("普通正文", "普通正文"),
            ("a `code` b", "a        b"),
            ("`unclosed code 最好", "                 "),
            ("``", "  "),
            ("`", " "),
            ("`](x)` 后文", "       后文"),
            (
                "见[文档](https://example.com/?q=最好)即可",
                "见[文档]                          即可",
            ),
            (
                "见[文档](https://example.com/a(b)最好)即可",
                "见[文档]                           即可",
            ),
            ("见[1]行业第一", "见[1]行业第一"),
            ("](", "] "),
            ("]()后文", "] 后文"),
            ("x](a)(b)y", "x]  (b)y"),
            ("]](x)y", "]]  y"),
            ("](a", "]  "),
            ("](a(b)c)d后", "]      d后"),
        ];
        for (input, expected) in cases {
            assert_eq!(
                mask_non_prose(input),
                *expected,
                "mask_non_prose({input:?}) 与录制表不一致"
            );
        }
    }

    #[test]
    fn numeric_rules_need_their_suffix() {
        // `!rule.suffix.is_empty() &&` 的 `!` 被删掉后，suffix 非空的规则永不 continue，
        // 「瘦5公斤」「25岁以上」这类后缀对不上的数字也全部命中。
        const NUMERIC_IDS: [&str; 3] = ["effect-promise", "scarcity", "hiring-bias"];
        for text in ["瘦5公斤", "提高10名", "30天有效", "25岁以上"] {
            let report = scan_plain(text, "body");
            let numeric: Vec<&str> = report
                .hits
                .iter()
                .map(|h| h.rule_id)
                .filter(|id| NUMERIC_IDS.contains(id))
                .collect();
            assert!(
                numeric.is_empty(),
                "{text} 的后缀不匹配，不该出数字规则命中：{numeric:?}"
            );
        }
        // 对照组：后缀对上时照常命中，证明不是把数字规则整体关掉。
        for text in ["瘦5斤", "提高10分", "30天见效", "25岁以下"] {
            let report = scan_plain(text, "body");
            assert!(
                report.hits.iter().any(|h| NUMERIC_IDS.contains(&h.rule_id)),
                "{text} 后缀匹配，应该命中：{:?}",
                report.hits
            );
        }
    }

    #[test]
    fn forced_share_unlock_phrases_are_high_risk() {
        for text in [
            "转发解锁完整答案",
            "把本文分享解锁后截图",
            "转发后解锁隐藏章节",
            "分享后查看答案",
            "邀请好友助力领取资料",
        ] {
            let report = scan_plain(text, "body");
            assert!(
                report
                    .high_hits()
                    .iter()
                    .any(|h| h.rule_id == "induced-share-unlock"),
                "{text} 应命中高危强制分享：{:?}",
                report.hits
            );
        }
    }

    #[test]
    fn numeric_group_share_thresholds_are_high_risk() {
        for text in [
            "转发3个群解锁答案",
            "转发 5 个群领取资料",
            "转发到3个群",
            "转发到 2 个群",
        ] {
            let report = scan_plain(text, "body");
            let matches: Vec<_> = report
                .hits
                .iter()
                .filter(|h| h.rule_id == "induced-share-unlock")
                .collect();
            assert_eq!(
                matches.len(),
                1,
                "{text} 应只命中一次数字规则：{:?}",
                report.hits
            );
            assert_eq!(matches[0].level, Level::High);
        }
        for clean in [
            "欢迎转发给需要的朋友",
            "转发到朋友圈",
            "集赞活动为什么有效",
            "点击右上角分享",
        ] {
            let report = scan_plain(clean, "body");
            assert!(
                report.high_hits().is_empty(),
                "{clean} 是语境词或普通表达，不应进入 High：{:?}",
                report.hits
            );
        }
        // 原有 Notice 词不与新规则重复计次
        let legacy = scan_plain("转发领取资料", "body");
        assert_eq!(legacy.hits.len(), 1);
        assert_eq!(legacy.hits[0].level, Level::Notice);
    }
}
