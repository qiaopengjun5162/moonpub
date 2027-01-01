//! 图文教程质量扫描：把《图文教程制作指南》里可机检的几条下沉成程序提示。
//!
//! 这是一道**只读提醒**，不是门禁，也不代替人工判断。判据全部来自
//! 2026-12-22 用户给的离线指南《图文教程制作指南》（只取方法，未搬代码）：
//! - 劝退词：「显然」「很简单」「直接操作即可」「自行研究」；
//! - 含糊写法：「等待安装完成」「修改配置文件」「运行一下，看看有没有报错」
//!   「根据实际情况修改路径」要换成看得见的动作和结果；
//! - 验证要写成看得见的结果，不写「确认配置成功」；
//! - 图注编号连续，避免「如下图」「上图」这类会随排版漂移的指代；
//! - 模板里的【占位符】发布前要替换掉；
//! - 步骤编号从 1 连续递增，每步写清「预期 / 应该看到 / 没看到怎么办」；
//! - 有步骤的教程要有「常见问题与排错」章节。
//!
//! 只对**教程类文章**生效（标题或标签含「教程 / tutorial / howto」，正文有
//! 「步骤 N」标题或 `:::steps` 块）；普通随笔/观点文整篇跳过，避免制造噪音。
//! 和 `copy_risk` / `ai_flavor` 同一取舍：命中一律 warn，不硬拦——指南里的
//! 写法在正常行文里也可能合法，硬拦会把门禁变成噪音。输出带出处
//! （`body:L<行号>`），人能直接定位、自己判断。

use crate::article::{Frontmatter, strip_frontmatter};

/// 命中类别。八类互不重叠，便于人按类处理。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// 劝退词：把责任推给读者。
    Deterrent,
    /// 含糊写法：看起来懂、做起来卡。
    VagueInstruction,
    /// 验证没写成看得见的结果。
    VagueVerification,
    /// 会随排版漂移的图号指代。
    AmbiguousFigureRef,
    /// 模板里的【占位符】未替换。
    PlaceholderResidue,
    /// 步骤编号不连续。
    StepNumbering,
    /// 步骤段没写预期结果 / 没看到怎么办。
    StepMissingExpectation,
    /// 有步骤却缺排错/常见问题章节。
    MissingTroubleshooting,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Deterrent => "deterrent",
            Kind::VagueInstruction => "vague-instruction",
            Kind::VagueVerification => "vague-verification",
            Kind::AmbiguousFigureRef => "ambiguous-figure-ref",
            Kind::PlaceholderResidue => "placeholder-residue",
            Kind::StepNumbering => "step-numbering",
            Kind::StepMissingExpectation => "step-missing-expectation",
            Kind::MissingTroubleshooting => "missing-troubleshooting",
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
pub struct TutorialReport {
    /// 这篇文章像不像教程。`false` 时 `hits` 恒为空，preflight 记 skip。
    pub applicable: bool,
    pub hits: Vec<Hit>,
}

impl TutorialReport {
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

    /// 汇成一行给 preflight 的 message 用：`deterrent@body:L12、step-numbering@body:L20`。
    pub fn summary(&self) -> String {
        self.hits
            .iter()
            .take(5)
            .map(|h| format!("{}@{}", h.kind.label(), h.origin))
            .collect::<Vec<_>>()
            .join("、")
    }
}

/// 劝退词：指南原文「把这些词从教程里删掉」的四个词。
const DETERRENT_WORDS: &[&str] = &["显然", "很简单", "直接操作即可", "自行研究"];

/// 含糊写法：指南「把含糊的话，改成可以照做的句子」表格里的反面例子。
const VAGUE_INSTRUCTION_PHRASES: &[&str] = &[
    "等待安装完成",
    "修改配置文件",
    "运行一下",
    "看看有没有报错",
    "如果连不上",
    "根据实际情况",
    "按实际情况",
];

/// 含糊验证：指南「把验证写成看得见的结果」点名的写法。
const VAGUE_VERIFICATION_PHRASES: &[&str] = &["确认配置成功", "确认成功", "确认无误", "验证成功"];

/// 会随排版漂移的图号指代（长的排前面，报错时优先给出更具体的那条）。
const AMBIGUOUS_FIGURE_REFS: &[&str] = &[
    "如下图所示",
    "下图所示",
    "上图所示",
    "如下图",
    "如上图",
    "见下图",
    "见上图",
    "上图",
    "下图",
];

/// 步骤段里出现任意一个，就认为写了「预期结果 / 没看到怎么办」。
const EXPECTATION_MARKERS: &[&str] = &[
    "预期",
    "会看到",
    "应该看到",
    "会显示",
    "应该出现",
    "没看到",
    "如果没有",
];

/// 排错/常见问题章节标题里会出现的小写关键词（比对前把标题转小写）。
const TROUBLESHOOTING_MARKERS: &[&str] =
    &["排错", "常见问题", "故障", "排查", "faq", "troubleshooting"];

/// 行级规则表：一类命中对应一组词，每行每类最多报一次。
const PHRASE_RULES: &[(Kind, &[&str])] = &[
    (Kind::Deterrent, DETERRENT_WORDS),
    (Kind::VagueInstruction, VAGUE_INSTRUCTION_PHRASES),
    (Kind::VagueVerification, VAGUE_VERIFICATION_PHRASES),
    (Kind::AmbiguousFigureRef, AMBIGUOUS_FIGURE_REFS),
];

struct Heading {
    /// 正文里的 0 基行号。
    line: usize,
    level: usize,
    text: String,
}

/// 扫整篇 Markdown。非教程类文章返回 `applicable = false`，不做任何判定。
pub fn scan_markdown(md: &str, front: &Frontmatter) -> TutorialReport {
    let body = strip_frontmatter(md);
    if !looks_like_tutorial(front, body) {
        return TutorialReport::default();
    }
    let headings = collect_headings(body);
    let mut hits = Vec::new();
    scan_lines(body, &mut hits);
    check_steps(body, &headings, &mut hits);
    TutorialReport {
        applicable: true,
        hits,
    }
}

/// 教程类判据：标题/标签带教程关键词，或正文出现「步骤 N」标题、`:::steps` 块。
fn looks_like_tutorial(front: &Frontmatter, body: &str) -> bool {
    let titles = [front.title.as_deref(), front.wechat_title.as_deref()];
    if titles.into_iter().flatten().any(title_marks_tutorial) {
        return true;
    }
    if front.tags.iter().any(|tag| tag_marks_tutorial(tag)) {
        return true;
    }
    body.lines().any(|line| {
        let trimmed = line.trim_start();
        trimmed.starts_with(":::steps")
            || parse_heading(trimmed).is_some_and(|(_, text)| is_step_heading(&text))
    })
}

fn title_marks_tutorial(title: &str) -> bool {
    let lower = title.to_lowercase();
    ["教程", "tutorial", "how-to", "howto"]
        .iter()
        .any(|keyword| lower.contains(keyword))
}

fn tag_marks_tutorial(tag: &str) -> bool {
    matches!(
        tag.trim().to_lowercase().as_str(),
        "教程" | "tutorial" | "howto" | "how-to"
    )
}

/// 标题行解析：`## 文本` → `(2, "文本")`；不是 ATX 标题返回 `None`。
fn parse_heading(line: &str) -> Option<(usize, String)> {
    let trimmed = line.trim_start();
    let hashes = trimmed.chars().take_while(|&c| c == '#').count();
    if hashes == 0 || hashes > 6 {
        return None;
    }
    let rest = &trimmed[hashes..];
    if !rest.starts_with(' ') && !rest.starts_with('\t') {
        return None;
    }
    Some((hashes, rest.trim().to_owned()))
}

fn fence_marker(trimmed: &str) -> Option<&'static str> {
    if trimmed.starts_with("```") {
        Some("```")
    } else if trimmed.starts_with("~~~") {
        Some("~~~")
    } else {
        None
    }
}

/// 收集围栏代码块之外的标题，供步骤检查使用。
fn collect_headings(body: &str) -> Vec<Heading> {
    let mut headings = Vec::new();
    let mut fence: Option<&'static str> = None;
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
        if let Some((level, text)) = parse_heading(raw) {
            headings.push(Heading {
                line: idx,
                level,
                text,
            });
        }
    }
    headings
}

/// 行级扫描：跳过围栏代码块、行内代码、链接目标与 HTML 注释。
fn scan_lines(body: &str, hits: &mut Vec<Hit>) {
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
        let line = mask_non_prose(raw, &mut in_comment);
        let origin = format!("body:L{}", idx + 1);
        scan_phrases(&line, &origin, hits);
        if let Some(placeholder) = first_placeholder(&line) {
            hits.push(Hit {
                kind: Kind::PlaceholderResidue,
                origin,
                detail: format!(
                    "占位符 {placeholder} 还没换成真实内容：把【】里的示例替换成你自己的信息"
                ),
            });
        }
    }
}

/// 一行内每类规则最多报一次，避免同一行重复刷屏。
fn scan_phrases(line: &str, origin: &str, hits: &mut Vec<Hit>) {
    for (kind, phrases) in PHRASE_RULES {
        let Some(phrase) = phrases.iter().copied().find(|phrase| line.contains(phrase)) else {
            continue;
        };
        hits.push(Hit {
            kind: *kind,
            origin: origin.to_owned(),
            detail: phrase_detail(*kind, phrase),
        });
    }
}

fn phrase_detail(kind: Kind, phrase: &str) -> String {
    match kind {
        Kind::Deterrent => format!("出现劝退词「{phrase}」：换成读者照着做的具体动作"),
        Kind::VagueInstruction => format!(
            "含糊写法「{phrase}」：换成看得见的动作和结果，例如「等进度条走完并出现 Finish 按钮」"
        ),
        Kind::VagueVerification => format!(
            "验证写成「{phrase}」：改成眼睛能确认的结果，例如「刷新后右上角出现绿色「已连接」标记」"
        ),
        Kind::AmbiguousFigureRef => {
            format!("图号指代「{phrase}」会随排版漂移：改成「见图 N」并让图注编号连续")
        }
        _ => format!("「{phrase}」"),
    }
}

/// 找出第一个成对的【占位符】；没有闭合的【 不算，避免把正常行文误报。
fn first_placeholder(line: &str) -> Option<String> {
    let start = line.find('【')?;
    let rest = &line[start + '【'.len_utf8()..];
    let end = rest.find('】')?;
    Some(format!("【{}】", &rest[..end]))
}

/// 步骤标题：`步骤…` 或 ASCII 的 `Step N` / `Step ·`（大小写不敏感）。
fn is_step_heading(text: &str) -> bool {
    let trimmed = text.trim_start();
    if trimmed.starts_with("步骤") {
        return true;
    }
    let Some(head) = trimmed.get(..4) else {
        return false;
    };
    if !head.eq_ignore_ascii_case("step") {
        return false;
    }
    matches!(trimmed[4..].chars().next(), None | Some(' ') | Some('\t'))
        || trimmed[4..]
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_digit())
}

/// 从步骤标题里取编号：`步骤 3 · 验证` → `Some(3)`，`Step 2` → `Some(2)`。
fn step_number(text: &str) -> Option<u32> {
    let trimmed = text.trim_start();
    let rest = if let Some(rest) = trimmed.strip_prefix("步骤") {
        rest
    } else {
        let head = trimmed.get(..4)?;
        if !head.eq_ignore_ascii_case("step") {
            return None;
        }
        let after = &trimmed[4..];
        if !after.is_empty()
            && !after.starts_with(char::is_whitespace)
            && !after.chars().next().is_some_and(|c| c.is_ascii_digit())
        {
            return None;
        }
        after
    };
    let digits: String = rest
        .trim_start()
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits.parse().ok()
}

/// 结构检查：步骤预期、步骤编号、排错章节。
fn check_steps(body: &str, headings: &[Heading], hits: &mut Vec<Hit>) {
    check_step_expectations(body, headings, hits);
    check_step_numbering(headings, hits);
    check_troubleshooting(headings, hits);
}

fn has_any(text: &str, markers: &[&str]) -> bool {
    markers.iter().any(|marker| text.contains(marker))
}

/// 某个标题的章节结束行（下一个同级或更高级标题的行号；没有则 usize::MAX）。
fn section_end(headings: &[Heading], index: usize) -> usize {
    let level = headings[index].level;
    headings[index + 1..]
        .iter()
        .find(|heading| heading.level <= level)
        .map_or(usize::MAX, |heading| heading.line)
}

fn check_step_expectations(body: &str, headings: &[Heading], hits: &mut Vec<Hit>) {
    let lines: Vec<&str> = body.lines().collect();
    for (index, heading) in headings.iter().enumerate() {
        if !is_step_heading(&heading.text) {
            continue;
        }
        let end = section_end(headings, index).min(lines.len());
        let start = (heading.line + 1).min(end);
        let content = lines[start..end].join("\n");
        if has_any(&content, EXPECTATION_MARKERS) {
            continue;
        }
        hits.push(Hit {
            kind: Kind::StepMissingExpectation,
            origin: format!("body:L{}", heading.line + 1),
            detail: format!(
                "步骤「{}」没写预期结果：补「预期结果：做完会看到什么」和「如果没看到：见排错表第 N 条」",
                heading.text
            ),
        });
    }
}

fn check_step_numbering(headings: &[Heading], hits: &mut Vec<Hit>) {
    let mut expected = 1_u32;
    for heading in headings {
        let Some(number) = step_number(&heading.text) else {
            continue;
        };
        if number != expected {
            hits.push(Hit {
                kind: Kind::StepNumbering,
                origin: format!("body:L{}", heading.line + 1),
                detail: format!(
                    "步骤编号是 {number}，这里应为 {expected}：按 1、2、3 连续编号，正文引用同一编号"
                ),
            });
        }
        expected = number + 1;
    }
}

fn check_troubleshooting(headings: &[Heading], hits: &mut Vec<Hit>) {
    if !headings
        .iter()
        .any(|heading| is_step_heading(&heading.text))
    {
        return;
    }
    let has_section = headings.iter().any(|heading| {
        let lower = heading.text.to_lowercase();
        TROUBLESHOOTING_MARKERS
            .iter()
            .any(|marker| lower.contains(marker))
    });
    if !has_section {
        hits.push(Hit {
            kind: Kind::MissingTroubleshooting,
            origin: "body:headings".to_owned(),
            detail: "有步骤但缺「常见问题与排错」章节：补一张「现象 / 可能原因 / 解决办法」三列表，只写你真遇到过的问题"
                .to_owned(),
        });
    }
}

/// 把行内代码、链接目标、HTML 注释换成空格（保留长度与位置，不粘词）。
/// 逻辑与 `copy_risk::mask_non_prose` / `ai_flavor::mask_non_prose` 同构，
/// 此处独立实现避免跨模块耦合。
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

    fn front(title: &str, tags: &[&str]) -> Frontmatter {
        Frontmatter {
            title: Some(title.to_owned()),
            tags: tags.iter().map(|tag| (*tag).to_owned()).collect(),
            ..Frontmatter::default()
        }
    }

    const CLEAN_TUTORIAL: &str = "\
---
title: 在 Windows 上完成 Node.js 首跑
tags: [教程]
---

## 步骤 1 · 安装 LTS

点击「Next」直到出现「Finish」。

预期结果：进度条走完并出现「Finish」按钮。

## 步骤 2 · 验证版本

在终端执行 `node -v`。

预期结果：看到以 v 开头的版本号；如果没看到，见排错表第 1 条。

## 常见问题与排错

| 现象 | 可能原因 | 解决办法 |
| --- | --- | --- |
| 找不到 node | 没写入 PATH | 重开终端 |
";

    #[test]
    fn clean_tutorial_is_applicable_and_clean() {
        let report = scan_markdown(
            CLEAN_TUTORIAL,
            &front("在 Windows 上完成 Node.js 首跑", &["教程"]),
        );
        assert!(report.applicable);
        assert!(report.is_clean(), "{:?}", report.hits);
    }

    #[test]
    fn plain_essay_is_skipped_entirely() {
        // 随笔里出现「显然」和「如下图」不该被教程规则打扰。
        let md = "---\ntitle: 周末随笔\ntags: [生活]\n---\n\n显然天气很好，如下图的花。\n";
        let report = scan_markdown(md, &front("周末随笔", &["生活"]));
        assert!(!report.applicable);
        assert!(report.is_clean());
    }

    #[test]
    fn step_heading_alone_marks_tutorial() {
        let md = "## 步骤 1 · 装依赖\n\n预期结果：终端出现 Done。\n";
        let report = scan_markdown(md, &front("随手记", &[]));
        assert!(report.applicable);
        // 有步骤但没有排错章节与预期之外的问题会命中：
        // 这里步骤写了预期，但缺常见问题/排错章节。
        assert!(report.kind_ids().contains(&"missing-troubleshooting"));
    }

    #[test]
    fn steps_block_marks_tutorial() {
        let md = ":::steps\n\n:::x\n内容\n:::\n\n:::\n";
        assert!(scan_markdown(md, &front("标题", &[])).applicable);
    }

    #[test]
    fn deterrent_words_are_flagged_per_line() {
        let md = "---\ntitle: 部署教程\n---\n\n## 步骤 1 · 部署\n\n显然很简单，直接操作即可，其余自行研究。\n\n预期结果：服务启动。\n\n## 排错\n\n表。\n";
        let report = scan_markdown(md, &front("部署教程", &[]));
        let deterrent: Vec<_> = report
            .hits
            .iter()
            .filter(|hit| hit.kind == Kind::Deterrent)
            .collect();
        assert_eq!(deterrent.len(), 1, "{:?}", report.hits);
        // origin 是去掉 frontmatter 之后的正文行号（body 第 1 行是 `## 步骤 1 · 部署`）。
        assert_eq!(deterrent[0].origin, "body:L3");
        assert!(
            deterrent[0].detail.contains("显然"),
            "{}",
            deterrent[0].detail
        );
    }

    #[test]
    fn vague_instructions_are_flagged() {
        let phrases = [
            "等待安装完成。",
            "修改配置文件。",
            "运行一下，看看有没有报错。",
            "如果连不上就检查网络。",
            "根据实际情况修改路径。",
        ];
        for phrase in phrases {
            let md = format!("---\ntitle: 安装教程\n---\n\n{phrase}\n");
            let report = scan_markdown(&md, &front("安装教程", &[]));
            assert!(
                report
                    .hits
                    .iter()
                    .any(|hit| hit.kind == Kind::VagueInstruction),
                "{phrase} 应命中断言：{:?}",
                report.hits
            );
        }
    }

    #[test]
    fn vague_verification_is_flagged() {
        let md = "---\ntitle: 配置教程\n---\n\n完成后确认配置成功。\n";
        let report = scan_markdown(md, &front("配置教程", &[]));
        let hit = report
            .hits
            .iter()
            .find(|hit| hit.kind == Kind::VagueVerification)
            .expect("should flag vague verification");
        assert!(hit.detail.contains("确认配置成功"), "{}", hit.detail);
    }

    #[test]
    fn ambiguous_figure_refs_are_flagged() {
        for phrase in ["如下图", "从上图可以看出", "见下图", "如下图所示"] {
            let md = format!("---\ntitle: 设置教程\n---\n\n{phrase}点击保存。\n");
            let report = scan_markdown(&md, &front("设置教程", &[]));
            assert!(
                report
                    .hits
                    .iter()
                    .any(|hit| hit.kind == Kind::AmbiguousFigureRef),
                "{phrase}: {:?}",
                report.hits
            );
        }
    }

    #[test]
    fn numbered_figure_reference_is_allowed() {
        let md = "---\ntitle: 设置教程\n---\n\n见图 1，点击保存。\n";
        let report = scan_markdown(md, &front("设置教程", &[]));
        assert!(
            !report
                .hits
                .iter()
                .any(|hit| hit.kind == Kind::AmbiguousFigureRef),
            "{:?}",
            report.hits
        );
    }

    #[test]
    fn placeholder_residue_is_flagged() {
        let md = "---\ntitle: 安装教程\n---\n\n把【YOUR_API_KEY】换成真实密钥。\n";
        let report = scan_markdown(md, &front("安装教程", &[]));
        let hit = report
            .hits
            .iter()
            .find(|hit| hit.kind == Kind::PlaceholderResidue)
            .expect("should flag placeholder");
        assert!(hit.detail.contains("【YOUR_API_KEY】"), "{}", hit.detail);
    }

    #[test]
    fn unmatched_bracket_is_not_a_placeholder() {
        let md = "---\ntitle: 安装教程\n---\n\n这里只有一个【没有闭合。\n";
        let report = scan_markdown(md, &front("安装教程", &[]));
        assert!(
            !report
                .hits
                .iter()
                .any(|hit| hit.kind == Kind::PlaceholderResidue)
        );
    }

    #[test]
    fn step_numbering_gap_is_flagged() {
        let md = "---\ntitle: 安装教程\n---\n\n## 步骤 1 · 下载\n\n预期结果：开始下载。\n\n## 步骤 3 · 验证\n\n预期结果：看到版本号。\n\n## 常见问题与排错\n\n表。\n";
        let report = scan_markdown(md, &front("安装教程", &[]));
        let hit = report
            .hits
            .iter()
            .find(|hit| hit.kind == Kind::StepNumbering)
            .expect("should flag numbering gap");
        assert_eq!(hit.origin, "body:L5");
        assert!(hit.detail.contains("应为 2"), "{}", hit.detail);
    }

    #[test]
    fn step_without_expectation_is_flagged() {
        let md = "---\ntitle: 安装教程\n---\n\n## 步骤 1 · 下载\n\n打开官网点击下载。\n\n## 常见问题与排错\n\n表。\n";
        let report = scan_markdown(md, &front("安装教程", &[]));
        let hit = report
            .hits
            .iter()
            .find(|hit| hit.kind == Kind::StepMissingExpectation)
            .expect("should flag missing expectation");
        // 报在步骤标题那一行，人往下看一眼就看到缺了什么。
        assert_eq!(hit.origin, "body:L1");
    }

    #[test]
    fn expectation_in_step_content_suppresses_hit() {
        let md = "---\ntitle: 安装教程\n---\n\n## 步骤 1 · 下载\n\n你应该看到进度条走完。\n\n## 常见问题与排错\n\n表。\n";
        let report = scan_markdown(md, &front("安装教程", &[]));
        assert!(
            !report
                .hits
                .iter()
                .any(|hit| hit.kind == Kind::StepMissingExpectation),
            "{:?}",
            report.hits
        );
    }

    #[test]
    fn steps_without_troubleshooting_section_are_flagged() {
        let md = "---\ntitle: 安装教程\n---\n\n## 步骤 1 · 下载\n\n预期结果：开始下载。\n";
        let report = scan_markdown(md, &front("安装教程", &[]));
        assert!(
            report
                .hits
                .iter()
                .any(|hit| hit.kind == Kind::MissingTroubleshooting),
            "{:?}",
            report.hits
        );
    }

    #[test]
    fn faq_section_counts_as_troubleshooting() {
        let md = "---\ntitle: 安装教程\n---\n\n## 步骤 1 · 下载\n\n预期结果：开始下载。\n\n## FAQ\n\n- 问：为什么？答：因为。\n";
        let report = scan_markdown(md, &front("安装教程", &[]));
        assert!(
            !report
                .hits
                .iter()
                .any(|hit| hit.kind == Kind::MissingTroubleshooting),
            "{:?}",
            report.hits
        );
    }

    #[test]
    fn headings_inside_code_fences_are_ignored() {
        let md = "---\ntitle: 安装教程\n---\n\n```md\n## 步骤 3 · 只是示例\n显然这样写\n```\n";
        let report = scan_markdown(md, &front("安装教程", &[]));
        assert!(report.is_clean(), "{:?}", report.hits);
    }

    #[test]
    fn inline_code_links_and_comments_are_skipped() {
        let md = "---\ntitle: 安装教程\n---\n\n正文里 `显然` 是代码，[链接](https://x.com/如下图) 是链接，<!-- 【残留】 --> 是注释。\n";
        let report = scan_markdown(md, &front("安装教程", &[]));
        assert!(report.is_clean(), "{:?}", report.hits);
    }

    #[test]
    fn frontmatter_is_not_scanned() {
        let md = "---\ntitle: 安装教程\ndigest: 【这里不算】显然\n---\n\n正文正常。\n";
        let report = scan_markdown(md, &front("安装教程", &[]));
        assert!(report.is_clean(), "{:?}", report.hits);
    }

    #[test]
    fn summary_and_kind_ids_are_stable() {
        let md = "---\ntitle: 安装教程\n---\n\n显然很简单。\n";
        let report = scan_markdown(md, &front("安装教程", &[]));
        assert!(!report.is_clean());
        assert!(report.kind_ids().contains(&"deterrent"));
        assert!(report.summary().contains("deterrent@body:L1"));
    }

    #[test]
    fn mask_non_prose_matches_the_recorded_golden_table() {
        // 与 `ai_flavor::tests::mask_non_prose_matches_the_recorded_golden_table`
        // 同一张行为表，防止独立实现与既有清洗规则分叉。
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
    fn step_number_parses_chinese_and_ascii_headings() {
        assert_eq!(step_number("步骤 3 · 验证"), Some(3));
        assert_eq!(step_number("步骤2"), Some(2));
        assert_eq!(step_number("Step 4: run"), Some(4));
        assert_eq!(step_number("STEP 1"), Some(1));
        assert_eq!(step_number("步骤 · 没有编号"), None);
        assert_eq!(step_number("Step-by-step"), None);
        assert_eq!(step_number("外部步骤"), None);
    }
}
