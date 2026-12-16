//! AI 腔调守卫：把「AI 味」从提示词软约束变成可解释的程序提示。
//!
//! 这是**只读提醒**，不是门禁，也不代替人工判断。它和 `copy_risk` 的分工是：
//! `copy_risk` 扫广告法违规词，本模块扫「读起来像 AI 批量生成的写法」——
//! 强转折套路句式的重复、超长句密度、无支撑的精确数字。
//!
//! 三类判据分别来自两处外部参考，**只取思路，代码全部自写**：
//! - Oil 的纯 AI 视频工作流（博客，无开源代码）：他把「AI 味检查」写成程序守卫，
//!   「不是……而是……」出现超过 1 次、长句太多就打回重写。答案是把提示词里
//!   「少用长句」这种拉不住模型的软约束，下沉成可执行的检测。
//! - story-studio（CC BY-NC-SA 4.0，许可与 MIT 不兼容，**没有搬任何代码**）的
//!   `fact-and-style.md`：精确数字只有在证据支持时使用。这里做成「无支撑词则提示」，
//!   不是「有数字就报」。
//!
//! 为什么不硬拦：技术文章里「不是 A，而是 B」是澄清概念的正常写法，长段引用也可能
//! 句子偏长。和 `copy_risk` 同一取舍——硬拦会把门禁变成噪音，真问题反被淹掉。
//! 输出一律带出处（`body:L<行号>`），人能直接定位、自己判断。

use crate::article::strip_frontmatter;

/// 命中类别。三类互不重叠，便于人按类处理。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// 同一个强转折套路句式重复出现。
    Cliche,
    /// 段落里超长句占比过高。
    LongSentences,
    /// 精确数字缺少任何支撑措辞。
    UnsupportedNumber,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Cliche => "cliche",
            Kind::LongSentences => "long-sentences",
            Kind::UnsupportedNumber => "unsupported-number",
        }
    }
}

/// 一处命中。`origin` 指向「正文第几行」，人照着能直接定位。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub kind: Kind,
    pub origin: String,
    pub detail: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FlavorReport {
    pub hits: Vec<Hit>,
}

impl FlavorReport {
    pub fn is_clean(&self) -> bool {
        self.hits.is_empty()
    }

    /// 命中的类别 id（去重，保持首次出现顺序），给 preflight 的 message 用。
    pub fn kind_ids(&self) -> Vec<&'static str> {
        let mut seen: Vec<&'static str> = Vec::new();
        for hit in &self.hits {
            let id = hit.kind.label();
            if !seen.contains(&id) {
                seen.push(id);
            }
        }
        seen
    }

    /// 汇成一行给 preflight 的 message 用：`cliche@body:L12、long-sentences@body:L40`。
    pub fn summary(&self) -> String {
        self.hits
            .iter()
            .take(5)
            .map(|h| format!("{}@{}", h.kind.label(), h.origin))
            .collect::<Vec<_>>()
            .join("、")
    }
}

/// 只收「必须成对出现才算套路」的模板。
///
/// 早期版本把「真正的」「重要的不是」也收进来单次计数，那是个真缺口：
/// 「真正的答案」在正常文章里极常见，出现两次就会误报——守卫自己成了噪音源。
/// 现在只保留成对模板：「不是…而是…」天然覆盖「重要的不是…而是…」，
/// 不单独列高频正常词。
const CLICHE_PAIRS: &[(&str, &str)] = &[("不是", "而是"), ("与其说", "不如说")];

/// 「不是 X，而是 Y」这类成对模板才计数：分开数会漏，成对才算一次套路。
fn count_cliche(line: &str) -> usize {
    CLICHE_PAIRS
        .iter()
        .map(|&(a, b)| count_pair(line, a, b))
        .sum()
}

/// 数同一行里 `a` 后面（相隔不超过 40 字）跟着 `b` 的次数。
fn count_pair(line: &str, a: &str, b: &str) -> usize {
    let mut count = 0;
    let mut search_from = 0;
    while let Some(rel) = line[search_from..].find(a) {
        let a_end = search_from + rel + a.len();
        let window: String = line[a_end..].chars().take(40).collect();
        if window.contains(b) {
            count += 1;
        }
        search_from = a_end;
    }
    count
}

/// 中文语境下的「句」：按句号/问号/叹号/分号切。返回每句的可见字符长度。
fn sentence_lengths(line: &str) -> Vec<usize> {
    let mut out = Vec::new();
    let mut len = 0usize;
    for c in line.chars() {
        if matches!(c, '。' | '！' | '？' | '；' | '!' | '?' | ';') {
            if len > 0 {
                out.push(len);
                len = 0;
            }
        } else if !c.is_whitespace() {
            len += 1;
        }
    }
    if len > 0 {
        out.push(len);
    }
    out
}

const LONG_SENTENCE_CHARS: usize = 40;
const LONG_SENTENCE_RATIO: f64 = 0.5;
const MIN_SENTENCES_FOR_RATIO: usize = 3;

/// 版本号前缀：紧跟其后的 `2.1` / `3.11` 是版本，不是统计数字。
/// 靠 split_whitespace 会漏掉中文里没空格的写法（`Python3.11`、`v2.1`），
/// 所以逐个数字串扫，并按紧邻前缀判断。
const VERSION_PREFIXES: &[&str] = &[
    "python", "rust", "go", "java", "node", "v", "version", "版本", "第",
];

/// 精确数字：小数点数字（如 37.6）或四位以上整数，且不是年份、不是版本号。
fn has_precise_number(line: &str) -> bool {
    let chars: Vec<char> = line.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if !chars[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let start = i;
        while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
            i += 1;
        }
        let token: String = chars[start..i].iter().collect();
        let digits: String = token.chars().filter(|c| c.is_ascii_digit()).collect();

        // 年份：19xx / 20xx，无小数点。
        let is_year = digits.len() == 4
            && !token.contains('.')
            && (digits.starts_with("19") || digits.starts_with("20"));
        // 版本号：紧邻前缀（v2.1 / Python3.11 / 版本2.1）。
        let before: String = chars[..start]
            .iter()
            .rev()
            .take(12)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        let before_lower = before.to_lowercase();
        let is_version = VERSION_PREFIXES.iter().any(|p| before_lower.ends_with(p));

        let precise = (token.contains('.') && digits.len() >= 2) || digits.len() >= 4;
        if precise && !is_year && !is_version {
            return true;
        }
    }
    false
}

/// 全文层面的支撑词：出现任意一个就认为数字可能有出处，不报。
const SUPPORT_WORDS: &[&str] = &[
    "据", "来源", "统计", "报告", "研究", "数据", "参考", "引自", "见《", "出自",
];

/// 扫整篇 Markdown。跳过 frontmatter、围栏代码块、行内代码、链接目标与 HTML 注释——
/// 与 `copy_risk` 同一套文本清洗规则，代码块里的伪代码不该被当成 AI 腔调。
pub fn scan_markdown(md: &str) -> FlavorReport {
    let body = strip_frontmatter(md);
    let supported = SUPPORT_WORDS.iter().any(|w| body.contains(w));

    let mut hits = Vec::new();
    let mut fence: Option<&'static str> = None;
    let mut in_comment = false;
    let mut cliche_total = 0usize;

    for (idx, raw) in body.lines().enumerate() {
        let trimmed = raw.trim_start();
        if let Some(marker) = fence {
            if trimmed.starts_with(marker) {
                fence = None;
            }
            continue;
        }
        if trimmed.starts_with("```") {
            fence = Some("```");
            continue;
        }
        if trimmed.starts_with("~~~") {
            fence = Some("~~~");
            continue;
        }
        let line = mask_non_prose(raw, &mut in_comment);
        let origin = format!("body:L{}", idx + 1);

        let n = count_cliche(&line);
        if n > 0 {
            cliche_total += n;
            if cliche_total == 2 {
                hits.push(Hit {
                    kind: Kind::Cliche,
                    origin: origin.clone(),
                    detail: "强转折套路句式重复出现（≥2 次）：换一种不靠「不是…而是…」的写法"
                        .to_owned(),
                });
            }
        }

        let lengths = sentence_lengths(&line);
        if lengths.len() >= MIN_SENTENCES_FOR_RATIO {
            let long = lengths
                .iter()
                .filter(|&&l| l >= LONG_SENTENCE_CHARS)
                .count();
            if long as f64 / lengths.len() as f64 > LONG_SENTENCE_RATIO {
                hits.push(Hit {
                    kind: Kind::LongSentences,
                    origin: origin.clone(),
                    detail: format!(
                        "本行 {}/{} 句超过 {} 字：拆成短句",
                        long,
                        lengths.len(),
                        LONG_SENTENCE_CHARS
                    ),
                });
            }
        }

        if !supported && has_precise_number(&line) {
            hits.push(Hit {
                kind: Kind::UnsupportedNumber,
                origin,
                detail: "出现精确数字但全文没有「据/来源/统计」等支撑措辞：核对或标出处".to_owned(),
            });
        }
    }

    FlavorReport { hits }
}

/// 把行内代码、链接目标、HTML 注释换成空格（保留长度与位置，不粘词）。
/// 逻辑与 `copy_risk::mask_non_prose` 同构，此处独立实现避免跨模块耦合。
fn mask_non_prose(line: &str, in_comment: &mut bool) -> String {
    let mut out = String::with_capacity(line.len());
    let mut in_code = false;
    let mut chars = line.chars().peekable();

    while let Some(c) = chars.next() {
        if *in_comment {
            push_comment_char(c, &mut chars, in_comment, &mut out);
        } else if starts_html_comment(c, &mut chars) {
            *in_comment = true;
            chars.next();
            chars.next();
            chars.next();
            out.push_str("    ");
        } else if c == '`' {
            in_code = !in_code;
            out.push(' ');
        } else if in_code {
            out.push(' ');
        } else if c == ']' && chars.peek() == Some(&'(') {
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

/// 注释内部：遇到 `-->` 吃掉 `>` 并结束注释（补两个空格），其余字符换空格。
fn push_comment_char(
    c: char,
    chars: &mut std::iter::Peekable<std::str::Chars<'_>>,
    in_comment: &mut bool,
    out: &mut String,
) {
    if c == '-' && chars.peek() == Some(&'>') {
        chars.next();
        *in_comment = false;
        out.push(' ');
        out.push(' ');
    } else {
        out.push(' ');
    }
}

/// 当前字符是否是 HTML 注释起始 `<!--`；不消费字符，由调用方吃掉后续三个字符。
fn starts_html_comment(c: char, chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> bool {
    if c != '<' || chars.peek() != Some(&'!') {
        return false;
    }
    let mut look = chars.clone();
    look.next();
    look.next() == Some('-') && look.next() == Some('-')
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_prose_has_no_hits() {
        let md = "# 标题\n\n今天去公园散步，看到一只猫。它趴在长椅上晒太阳。天气很好。\n";
        assert!(scan_markdown(md).is_clean());
    }

    #[test]
    fn single_cliche_is_allowed_but_repeat_is_flagged() {
        let once = "这不是运气，而是长期积累。别的事也做了不少。\n";
        assert!(scan_markdown(once).is_clean());

        let twice = "这不是运气，而是长期积累。\n那也不是偶然，而是必然。\n";
        let report = scan_markdown(twice);
        assert_eq!(report.hits.len(), 1, "{:?}", report.hits);
        assert_eq!(report.hits[0].kind, Kind::Cliche);
        assert_eq!(report.hits[0].origin, "body:L2");
    }

    #[test]
    fn only_first_repeat_is_reported_not_every_occurrence() {
        let three = "不是 A，而是 B。\n不是 C，而是 D。\n不是 E，而是 F。\n";
        let report = scan_markdown(three);
        assert_eq!(
            report
                .hits
                .iter()
                .filter(|h| h.kind == Kind::Cliche)
                .count(),
            1
        );
    }

    #[test]
    fn common_words_are_not_mistaken_for_cliches() {
        // 「真正的」在正常文章里高频；它单独出现两次不该被判成 AI 套路。
        let md = "真正的答案在这里。\n真正的问题在别处。\n";
        assert!(scan_markdown(md).is_clean(), "{:?}", scan_markdown(md).hits);
    }

    #[test]
    fn long_sentence_density_is_flagged() {
        let long_a = "一".repeat(45);
        let long_b = "二".repeat(45);
        let md = format!("{}。{}。{}。\n", long_a, long_b, "三".repeat(45));
        let report = scan_markdown(&md);
        assert!(report.hits.iter().any(|h| h.kind == Kind::LongSentences));
    }

    #[test]
    fn short_sentences_do_not_trigger_long_rule() {
        let md = "短句。也短。再短。还有一句。\n";
        assert!(scan_markdown(md).is_clean());
    }

    #[test]
    fn fewer_than_three_sentences_never_triggers_long_rule() {
        let md = format!("{}。{}。\n", "一".repeat(80), "二".repeat(80));
        assert!(
            !scan_markdown(&md)
                .hits
                .iter()
                .any(|h| h.kind == Kind::LongSentences)
        );
    }

    #[test]
    fn precise_number_without_support_is_flagged() {
        let md = "这个方案提升了 37.6% 的效率。\n";
        let report = scan_markdown(md);
        assert!(
            report
                .hits
                .iter()
                .any(|h| h.kind == Kind::UnsupportedNumber)
        );
    }

    #[test]
    fn precise_number_without_whitespace_is_flagged() {
        // 中文实测写法多数不带空格：「提升了37.6%」，不能靠 split_whitespace 漏掉。
        let md = "这个方案提升了37.6%的效率。\n";
        let report = scan_markdown(md);
        assert!(
            report
                .hits
                .iter()
                .any(|h| h.kind == Kind::UnsupportedNumber),
            "{:?}",
            report.hits
        );
    }

    #[test]
    fn support_word_anywhere_suppresses_number_hits() {
        let md = "据我们的统计，效率提升了 37.6%。\n";
        assert!(scan_markdown(md).is_clean());
    }

    #[test]
    fn years_are_not_precise_numbers() {
        let md = "这件事发生在 2024 年，后来在 2025 年结束。\n";
        assert!(scan_markdown(md).is_clean());
    }

    #[test]
    fn version_numbers_are_not_precise_numbers() {
        // v2.1 / Python 3.11 是版本号不是统计数字；误报会让守卫变噪音。
        let md = "这个工具要装 Python3.11，新版是 v2.1。\n";
        assert!(scan_markdown(md).is_clean(), "{:?}", scan_markdown(md).hits);
    }

    #[test]
    fn code_fences_inline_code_and_links_are_skipped() {
        let md = "正文里 `不是 A，而是 B` 是代码。\n\n```\n不是 A，而是 B\n不是 C，而是 D\n37.6%\n```\n\n[链接](https://x.com/a?n=37.6) 之后正常。\n";
        let report = scan_markdown(md);
        assert!(report.is_clean(), "{:?}", report.hits);
    }

    #[test]
    fn html_comments_are_skipped() {
        let md = "<!-- 不是 A，而是 B\n不是 C，而是 D\n37.6% -->\n正文正常。\n";
        assert!(scan_markdown(md).is_clean());
    }

    #[test]
    fn frontmatter_is_not_scanned() {
        let md = "---\ntitle: 不是 A，而是 B 37.6%\n---\n正文正常。\n";
        assert!(scan_markdown(md).is_clean());
    }

    #[test]
    fn summary_and_kind_ids_are_stable() {
        let md = "不是 A，而是 B。\n不是 C，而是 D。\n据报告提升了 12.3%。\n";
        let report = scan_markdown(md);
        assert!(!report.is_clean());
        assert!(report.kind_ids().contains(&"cliche"));
        assert!(report.summary().contains("cliche@body:L2"));
    }

    #[test]
    fn mask_non_prose_matches_the_recorded_golden_table() {
        // 重构前录制的行为表：(输入, 进入时的 in_comment) -> (遮罩输出, 离开时的 in_comment)。
        let cases: &[(&str, bool, &str, bool)] = &[
            ("", false, "", false),
            ("普通正文", false, "普通正文", false),
            ("<!-- x --> 后", false, "           后", false),
            ("<!-- 跨行", false, "       ", true),
            ("继续 comment --> 正文", true, "               正文", false),
            ("-->", true, "   ", false),
            ("a --> b --> c", true, "      b --> c", false),
            (
                "<!-- <!- --> <!-- x -->",
                false,
                "                       ",
                false,
            ),
            ("<!---->", false, "       ", false),
            ("<!---", false, "     ", true),
            ("<!- ->", false, "<!- ->", false),
            ("`code` 正文", false, "       正文", false),
            ("`a](x)b` 后", false, "         后", false),
            (
                "见[文档](https://x.com/a(b)不)后",
                false,
                "见[文档]                    后",
                false,
            ),
            ("见[1]正文", false, "见[1]正文", false),
            ("](", false, "] ", false),
            ("]()后", false, "] 后", false),
            ("](a(b)c)后", false, "]      后", false),
            ("<!-- `x --> y", false, "            y", false),
            ("a <!-- b --> `c` d", false, "a                d", false),
        ];
        for (input, initial, expected, expected_final) in cases {
            let mut in_comment = *initial;
            let masked = mask_non_prose(input, &mut in_comment);
            assert_eq!(
                masked, *expected,
                "mask_non_prose({input:?}, init={initial})"
            );
            assert_eq!(
                in_comment, *expected_final,
                "in_comment({input:?}, init={initial})"
            );
        }
    }

    #[test]
    fn count_pair_counts_each_pair_once() {
        assert_eq!(count_pair("不是", "不是", "而是"), 0);
        assert_eq!(count_pair("不是 A，而是 B", "不是", "而是"), 1);
        assert_eq!(
            count_pair("不是 A，而是 B，不是 C，而是 D", "不是", "而是"),
            2
        );
    }
}
