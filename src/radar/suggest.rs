use std::fs;
use std::path::Path;

use crate::{
    article::{article_slug, parse_frontmatter, resolve_article_path, strip_frontmatter},
    error::AppError,
    feedback::{FeedbackRecord, FeedbackRow, feedback_path, load_latest_filtered, metrics_line},
    publish_ledger::{Platform, stamp},
};

use super::topic::{Confidence, CostGuard, Evidence, Skipped, TopicCandidate, TopicReceipt};
use super::{TrendSample, load_all_samples, trend_store_path};

/// Suggest titles whose every hook comes from the article itself.
///
/// 旧版用四个固定句式拼标题，还把「## 小节的个数」当成「读了 N 遍 / N 条真相」
/// 印进标题——那是编造，不是建议。现在四种钩子（数字 / 反差 / 场景 / 对象）
/// 都从正文里抽，并逐条标出出处，方便人工核对。
///
/// 标题的第一任务是一句话说清「什么项目出了什么事」，不是制造钩子。
/// 所以先给成品标题候选（正文里现成的、说清了事的句子），再给钩子素材做补充。
/// 一切候选都必须来自正文，不能拼装、不能编数字。
pub fn suggest_titles(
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

    let front = parse_frontmatter(&content);
    let body = strip_frontmatter(&content);
    let orig_title = front.title.as_deref().unwrap_or("");

    let store_path = trend_store_path(articles_dir);
    let samples = load_all_samples(&store_path).unwrap_or_default();
    let platform_samples: Vec<&TrendSample> =
        samples.iter().filter(|s| s.platform == platform).collect();
    let mut scored: Vec<(u64, &TrendSample)> = platform_samples
        .iter()
        .map(|s| (s.engagement_score(), *s))
        .collect();
    scored.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    let top_trends: Vec<&TrendSample> = scored.iter().take(top.min(10)).map(|(_, s)| *s).collect();

    let mut output = format!("title suggestions for [{platform}]");
    if !orig_title.is_empty() {
        output.push_str(&format!(" (current: {orig_title})"));
    }
    output.push('\n');
    output.push_str("────────────────────────────────────────\n\n");

    // ── 四类钩子逐条过证据守卫 ──
    // 每处钩子先转成带出处的 TopicCandidate，再经 TopicReceipt::from_candidates
    // 才能进入输出。守卫是唯一入口：出处为空的钩子在结构上到不了读者眼前。
    // 这与 topic.rs 的契约同源——将来新增钩子（含模型生成的）也必须走同一道门。
    let number_hook = grounded_hook("body-number", extract_real_numbers(body).into_iter().next());
    let contrast_hook = grounded_hook("body-contrast", extract_contrast_claim(body));
    let scene_hook = grounded_hook("body-scene", extract_scene_line(body));
    let h2_hook = grounded_hook("body-h2", extract_h2_topic(body));

    // ── 成品候选：一句话说清「什么项目出了什么事」──
    output.push_str("▎一句话标题候选（正文现成的话，说清了什么项目出了什么事）\n");
    let headlines = build_one_line_titles(body);
    if headlines.is_empty() {
        output.push_str("  （正文没有现成的一句话，看下面钩子自己写一句）\n\n");
    } else {
        for (title, source) in &headlines {
            output.push_str(&format!("  · {title}\n"));
            output.push_str(&format!("    出处：{source}\n"));
        }
        output.push('\n');
    }

    // ── 钩子 1：正文里真实出现的数字 ──
    push_hook_block(
        &mut output,
        "▎数字钩（只取正文里真实出现的数字）",
        "（正文没有可引用的数字，跳过这一条）",
        &number_hook,
        "正文里信息量最大的数字：",
    );

    // ── 钩子 2：正文里的反差句 ──
    push_hook_block(
        &mut output,
        "▎反差钩（正文原句，不造「这不是 X 而是 Y」的壳）",
        "（正文没有反差句，跳过这一条）",
        &contrast_hook,
        "",
    );

    // ── 钩子 3：正文里的具体场景 ──
    push_hook_block(
        &mut output,
        "▎场景钩（正文里「我」真实做过的一件事）",
        "（正文没有具体场景，跳过这一条）",
        &scene_hook,
        "",
    );

    // ── 钩子 4：小标题里的具体对象 ──
    push_hook_block(
        &mut output,
        "▎对象钩（来自小标题 + 它后面的第一句）",
        "（正文没有小标题，跳过这一条）",
        &h2_hook,
        "",
    );

    // ── 当前标题体检：把「假」和「空」当场指出来 ──
    output.push_str("────────────────────────────────────────\n");
    output.push_str("当前标题体检\n");
    let notes = audit_current_title(orig_title, body);
    if notes.is_empty() {
        output.push_str("  ✓ 没发现空壳句式或编造数字\n");
    } else {
        for note in &notes {
            output.push_str(&format!("  ! {note}\n"));
        }
    }
    output.push('\n');

    // ── 证据链自检：消费 TopicReceipt 的 detail，让守卫结论对人可见 ──
    let receipt = build_hooks_receipt(number_hook, contrast_hook, scene_hook, h2_hook);
    push_receipt_check(&mut output, &receipt);

    // ── 历史依据：把发布反馈与复盘反哺进下一轮选题建议 ──
    let slug = article_slug(&article)?;
    output.push_str("────────────────────────────────────────\n");
    let history = push_history_basis(&mut output, articles_dir, &slug, platform);
    output.push('\n');

    // ── trending references（只作参考，不参与拼标题）──
    push_trending(&mut output, &top_trends, top);
    output.push('\n');

    // ── 证据来源与风险提示：只汇总本轮已经读到的数据，不编来源、不预测平台 ──
    output.push_str(&format_evidence_and_risks(&SuggestAudit {
        platform,
        slug: &slug,
        hooks: receipt.candidates.iter().collect(),
        headline_count: headlines.len(),
        samples: &platform_samples,
        top_trends: &top_trends,
        receipt: &receipt,
        title_notes: notes.len(),
        history,
    }));

    Ok(output.trim_end().to_owned())
}

fn build_hooks_receipt(
    number_hook: Option<TopicCandidate>,
    contrast_hook: Option<TopicCandidate>,
    scene_hook: Option<TopicCandidate>,
    h2_hook: Option<TopicCandidate>,
) -> TopicReceipt {
    let all_hooks: Vec<TopicCandidate> = [number_hook, contrast_hook, scene_hook, h2_hook]
        .into_iter()
        .flatten()
        .collect();
    TopicReceipt::from_candidates(all_hooks, CostGuard::free())
}

fn push_receipt_check(output: &mut String, receipt: &TopicReceipt) {
    output.push_str("────────────────────────────────────────\n");
    output.push_str("证据链自检\n");
    let mark = if receipt.is_ok() { "✓" } else { "!" };
    output.push_str(&format!("  {mark} {}\n", receipt.detail));
    if let Some(skipped) = &receipt.skipped {
        output.push_str(&format!("  ! 跳过原因：{skipped:?}\n"));
    }
    output.push('\n');
}

/// 写出一段钩子小节：有候选就印文案、证据来源与定位，没有就印一句跳过原因。
fn push_hook_block(
    output: &mut String,
    label: &str,
    empty_note: &str,
    candidate: &Option<TopicCandidate>,
    lead: &str,
) {
    output.push_str(label);
    if let Some(c) = candidate {
        let evidence = &c.evidence[0];
        output.push_str(&format!("  {lead}{}\n", c.hook));
        output.push_str(&format!(
            "  ↳ 证据来源：{} · 定位：{}\n\n",
            evidence.source, evidence.ref_id
        ));
    } else {
        output.push_str(&format!("  {empty_note}\n\n"));
    }
}

/// 本轮建议实际用到的数据快照，供「证据来源 / 风险提示」汇总。
/// 计数全部来自已读到的本地数据或守卫结论，不为凑栏目编造出处。
struct SuggestAudit<'a> {
    platform: &'a str,
    slug: &'a str,
    hooks: Vec<&'a TopicCandidate>,
    headline_count: usize,
    samples: &'a [&'a TrendSample],
    top_trends: &'a [&'a TrendSample],
    receipt: &'a TopicReceipt,
    title_notes: usize,
    history: HistoryBasis,
}

/// 「历史依据」段的统计结果，只供证据来源与风险提示引用，不改候选标题。
#[derive(Debug, Default, Clone, Copy)]
struct HistoryBasis {
    linked: bool,
    read_failed: bool,
    feedback_count: usize,
    review_count: usize,
}

fn format_evidence_and_risks(audit: &SuggestAudit<'_>) -> String {
    let mut output = String::from("────────────────────────────────────────\n证据来源与风险提示\n");
    output.push_str("▎证据来源（只列本轮实际用到的数据，不编来源）\n");
    output.push_str(&format_source_lines(audit));
    output.push_str("\n▎风险提示（按当前本地数据计算，不预测平台表现）\n");
    output.push_str(&format_risk_lines(audit));
    output
}

fn format_source_lines(audit: &SuggestAudit<'_>) -> String {
    let mut out = String::new();
    let mut sources: Vec<&str> = audit.hooks.iter().map(|c| c.evidence[0].source).collect();
    sources.sort_unstable();
    sources.dedup();
    if !sources.is_empty() {
        out.push_str(&format!(
            "  · 正文钩子：{} 条（来源 {}，逐条定位见上文）\n",
            audit.hooks.len(),
            sources.join(" / ")
        ));
    }
    if audit.headline_count > 0 {
        out.push_str(&format!(
            "  · 一句话标题候选：{} 条（正文原句，出处见上文）\n",
            audit.headline_count
        ));
    }
    if !audit.samples.is_empty() {
        out.push_str(&format!(
            "  · 平台趋势样本：{} 条（trends.jsonl，platform={}，展示 {} 条）\n",
            audit.samples.len(),
            audit.platform,
            audit.top_trends.len()
        ));
    }
    if audit.history.feedback_count > 0 {
        out.push_str(&format!(
            "  · 历史反馈：{} 条（.moonpub/feedback.jsonl，slug={}）\n",
            audit.history.feedback_count, audit.slug
        ));
    }
    if audit.history.review_count > 0 {
        out.push_str(&format!(
            "  · 复盘：{} 份（30-INDEX/reviews/，提及 {}）\n",
            audit.history.review_count, audit.slug
        ));
    }
    if out.is_empty() {
        out.push_str("  · 本轮没有可核对的本地样本或历史记录；候选仅来自正文现成句子\n");
    }
    out
}

fn format_risk_lines(audit: &SuggestAudit<'_>) -> String {
    let mut out = String::new();
    match audit.samples.len() {
        0 => out.push_str(&format!(
            "  ! 平台 {} 没有趋势样本（trends.jsonl）：热度与赛道判断不可用\n",
            audit.platform
        )),
        1..=4 => out.push_str(&format!(
            "  ! 平台 {} 趋势样本仅 {} 条（少于 5 条）：热度排序波动大，仅供人工核对\n",
            audit.platform,
            audit.samples.len()
        )),
        _ => {}
    }
    let missing_url = audit
        .top_trends
        .iter()
        .filter(|s| s.url.as_deref().is_none_or(|url| url.trim().is_empty()))
        .count();
    if missing_url > 0 {
        out.push_str(&format!(
            "  ! 展示的趋势样本里有 {missing_url} 条缺少 url，无法回到原帖核对互动数字\n"
        ));
    }
    let missing_metrics = audit
        .top_trends
        .iter()
        .filter(|s| s.likes.is_none() && s.collects.is_none() && s.comments.is_none())
        .count();
    if missing_metrics > 0 {
        out.push_str(&format!(
            "  ! 展示的趋势样本里有 {missing_metrics} 条缺少互动字段，engagement_score 按 0 计，不代表真实零互动\n"
        ));
    }
    if let Some(Skipped::Ungrounded { count }) = &audit.receipt.skipped {
        out.push_str(&format!(
            "  ! 有 {count} 条钩子因无出处被剔除（见证据链自检）\n"
        ));
    }
    if audit.title_notes > 0 {
        out.push_str(&format!(
            "  ! 当前标题体检有 {} 项提示，定稿前先核对事实与数字\n",
            audit.title_notes
        ));
    }
    if audit.history.read_failed {
        out.push_str("  ! 历史反馈读取失败，不能据此判断有无历史记录\n");
    } else if !audit.history.linked {
        out.push_str(&format!(
            "  ! 未找到 `{slug}` 的本地反馈或复盘：历史依据为空，不据此推断效果\n",
            slug = audit.slug
        ));
    }
    out.push_str(
        "  ! 候选只抽取正文现成句子，不代表平台审核通过；发布前仍需人工核对事实、合规门禁与手机预览\n",
    );
    out
}

/// 复盘目录（相对 articles 根，与 `knowledge::directory_map` 的「复盘」映射同源）。
const REVIEWS_REL_DIR: &str = "30-INDEX/reviews";
/// 复盘依据最多列几份，避免把整个复盘目录灌进建议。
const MAX_REVIEW_REFS: usize = 3;

/// 把历史发布反馈与复盘作为「经验反哺选题」的依据写进建议。
///
/// 依据只取自本地事实：`.moonpub/feedback.jsonl` 里与该文章 slug 关联的最新
/// 快照（按平台各取一条），以及 `30-INDEX/reviews/` 下提到该 slug 的复盘文件。
/// 找不到关联时明确写「无历史依据」，不猜测；记录读不出来时明示失败原因，
/// 不把损坏的记录说成「无历史依据」。本段只做引用，不改候选标题与置信度。
fn push_history_basis(
    output: &mut String,
    articles_dir: &Path,
    slug: &str,
    platform: &str,
) -> HistoryBasis {
    output.push_str("▎历史依据（经验反哺选题：引用本地发布反馈与复盘，不据此改动候选）\n");
    let mut basis = HistoryBasis::default();
    match load_latest_filtered(articles_dir, None) {
        Ok(records) => {
            basis.feedback_count =
                push_feedback_basis(output, articles_dir, slug, platform, &records);
        }
        Err(err) => {
            output.push_str(&format!(
                "  ! 历史反馈读取失败：{err}（不据此认定有无历史记录）\n"
            ));
            basis.read_failed = true;
        }
    }
    let reviews = review_refs(articles_dir, slug);
    for review in &reviews {
        output.push_str(&format!("  · 基于复盘：{review}（提及 {slug}）\n"));
    }
    basis.review_count = reviews.len();
    basis.linked = basis.feedback_count > 0 || basis.review_count > 0 || basis.read_failed;
    if !basis.linked {
        output.push_str(&format!(
            "  · 无历史依据（未找到 `{slug}` 的发布反馈，也没有提及它的复盘）\n"
        ));
    }
    basis
}

/// 写出与该文章 slug 关联的每条最新反馈（目标平台排最前）；返回引用条数。
fn push_feedback_basis(
    output: &mut String,
    articles_dir: &Path,
    slug: &str,
    platform: &str,
    records: &[FeedbackRecord],
) -> usize {
    let target = Platform::parse(platform);
    let mut matched: Vec<&FeedbackRecord> = records.iter().filter(|r| r.slug == slug).collect();
    matched.sort_by_key(|record| feedback_sort_key(record, target));
    for record in &matched {
        push_feedback_entry(output, articles_dir, record);
    }
    matched.len()
}

/// 目标平台排最前，其余按 `Platform::ALL` 的固定展示顺序。
fn feedback_sort_key(record: &FeedbackRecord, target: Option<Platform>) -> (u8, usize) {
    let target_rank = u8::from(Some(record.platform) != target);
    let platform_rank = Platform::ALL
        .iter()
        .position(|candidate| *candidate == record.platform)
        .unwrap_or(usize::MAX);
    (target_rank, platform_rank)
}

/// 写出一条「基于发布」的依据：平台、指标、录入时间、出处、链接与备注。
fn push_feedback_entry(output: &mut String, articles_dir: &Path, record: &FeedbackRecord) {
    let row = FeedbackRow::from_record(record.clone());
    output.push_str(&format!(
        "  · 基于发布：{} @ {}（{}）\n",
        record.slug,
        record.platform.label(),
        record.display_title()
    ));
    output.push_str(&format!("    指标：{}\n", metrics_line(&row)));
    let mut origin = format!(
        "录入 {} · 出处 {}",
        stamp(record.recorded_at),
        feedback_path(articles_dir).display()
    );
    if let Some(url) = record.url.as_deref().filter(|u| !u.trim().is_empty()) {
        origin.push_str(&format!(" · 链接 {}", url.trim()));
    }
    output.push_str(&format!("    {origin}\n"));
    if !record.note.trim().is_empty() {
        output.push_str(&format!("    备注：{}\n", record.note.trim()));
    }
}

/// 在复盘目录下找提到该文章 slug 的 Markdown 复盘，返回相对 articles 根的路径。
fn review_refs(articles_dir: &Path, slug: &str) -> Vec<String> {
    let Ok(entries) = fs::read_dir(articles_dir.join(REVIEWS_REL_DIR)) else {
        return Vec::new();
    };
    let mut refs: Vec<String> = entries
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "md"))
        .filter(|path| fs::read_to_string(path).is_ok_and(|text| text.contains(slug)))
        .map(|path| {
            path.strip_prefix(articles_dir)
                .unwrap_or(&path)
                .display()
                .to_string()
        })
        .collect();
    refs.sort();
    refs.truncate(MAX_REVIEW_REFS);
    refs
}

/// 写出现平台热度参考列表（只作参考，不参与拼标题）。
fn push_trending(output: &mut String, top_trends: &[&TrendSample], top: usize) {
    if top_trends.is_empty() {
        return;
    }
    output.push_str("trending on this platform (for reference only):\n");
    for (i, t) in top_trends.iter().take(top).enumerate() {
        output.push_str(&format!(
            "  {}. {} (score={})\n",
            i + 1,
            t.title,
            t.engagement_score()
        ));
    }
}

/// 把一处钩子（文案 + 出处）转成带证据的候选，经守卫后才允许进入输出。
///
/// 这是输入侧契约接入现有 `suggest` 链路的接缝：`Evidence` 的 `quote` 是原文片段、
/// `ref_id` 是人能照着定位的出处；出处为空的钩子在这里被 `TopicReceipt` 剔除。
/// `confidence` 由 `from_counts` 从程序计数构造——这里每处钩子取 1/1（找到即计 1），
/// 不是模型自评。将来若换成模型生成的钩子，同样走这道门，无法绕过。
fn grounded_hook(source: &'static str, raw: Option<(String, String)>) -> Option<TopicCandidate> {
    let (claim, origin) = raw?;
    let candidate = TopicCandidate::new(
        claim.clone(),
        claim.clone(),
        vec![Evidence::new(source, origin, claim)],
        Confidence::from_counts(1, 1),
    );
    let receipt = TopicReceipt::from_candidates(vec![candidate], CostGuard::free());
    receipt.candidates.into_iter().next()
}

/// 从正文里挑「一句话就说清了什么项目出了什么事」的现成句子，当成品标题候选。
///
/// 判据：一句话里同时有【具体对象】（软件/按钮/磁盘…）和【发生了什么】
/// （却/其实/成了/伪装成…引出的反差结果），并且本身是普通人能读的。
/// 只做剥离章节号、markdown 记号，不改写、不拼装、不补数字——
/// 每条都标出处，读者能回到正文逐字核对。
fn build_one_line_titles(body: &str) -> Vec<(String, String)> {
    // 引出了「出了什么事」的词：反差或结果
    const TURN: [&str; 9] = [
        "却",
        "但",
        "其实",
        "成了",
        "变成",
        "伪装成",
        "被当成",
        "读出",
        "漏",
    ];
    // 能想象出来的具体对象
    const OBJECT: [&str; 16] = [
        "按钮", "页面", "软件", "磁盘", "报告", "索引", "文件", "日志", "分数", "测试", "账单",
        "简历", "体检", "用户", "代码", "数据",
    ];
    let mut out: Vec<(String, String)> = Vec::new();
    for (i, line) in body.lines().enumerate() {
        let t = line.trim();
        // 各级 markdown 标题（# / ## / ###）都剥掉记号，候选不能带 # 或「8.」
        let hashes = t.chars().take_while(|c| *c == '#').count();
        let is_heading = hashes > 0 && t.as_bytes().get(hashes) == Some(&b' ');
        let text = if is_heading { t[hashes..].trim() } else { t };
        if text.is_empty() || text.starts_with('>') || text.starts_with('-') {
            continue;
        }
        let text = strip_section_no(text);
        let len = text.chars().count();
        if !(10..=38).contains(&len) {
            continue;
        }
        if !TURN.iter().any(|w| text.contains(w)) || !OBJECT.iter().any(|w| text.contains(w)) {
            continue;
        }
        // 这句本身要能当标题：有具体锚点、没有空壳和情绪词
        if !title_has_concrete_anchor(text) {
            continue;
        }
        let clean: String = text
            .chars()
            .filter(|c| *c != '*' && *c != '`' && *c != '：')
            .collect();
        if audit_shell_and_emotion(&clean) {
            continue;
        }
        // 候选也要过「看得懂」这关：带圈内词又没配普通人场景的，不推荐给大众看
        if title_is_jargony(&clean) {
            continue;
        }
        if out.iter().any(|(title, _)| title == &clean) {
            continue;
        }
        let source = if is_heading {
            format!("小标题「{text}」")
        } else {
            format!("正文第 {} 行：{text}", i + 1)
        };
        out.push((clean, source));
        if out.len() == 3 {
            break;
        }
    }
    out
}

/// 标题是否含空壳或情绪先行词（供生成与体检共用）。
fn audit_shell_and_emotion(title: &str) -> bool {
    const BAD: [&str; 12] = [
        "总是",
        "致所有",
        "致每一个",
        "的真相",
        "这里有答案",
        "你一定",
        "骗你",
        "惊呆",
        "震惊",
        "竟然",
        "居然",
        "吓一跳",
    ];
    BAD.iter().any(|w| title.contains(w))
}

/// 圈内词列表——生成候选和体检共用，避免两套标准打架。
const JARGON: [&str; 19] = [
    "CI",
    "DSL",
    "AST",
    "IR",
    "GC",
    "API",
    "SDK",
    "PR",
    "RPC",
    "PID",
    "绿勾",
    "红勾",
    "全绿",
    "全红",
    "灰度",
    "埋点",
    "占位符",
    "镜像",
    "闭包",
];

/// 标题是否"圈内词自己撑着"：有圈内词、又没配普通人能代入的场景。
/// 配了场景（如「CI 全绿，按钮却按不动」）就不算——读者能想象出后果。
fn title_is_jargony(title: &str) -> bool {
    let hit = JARGON.iter().any(|w| title.contains(w));
    hit && !title_has_plain_scene(title)
}

/// Pull out numbers that actually appear in the body, together with the unit
/// right after them and a short context. A unit is required: bare years in a
/// date line or numbers in a code fence are not title material.
fn extract_real_numbers(body: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut in_fence = false;
    for (i, line) in body.lines().enumerate() {
        let t = line.trim();
        if t.starts_with("```") || t.starts_with("~~~") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence
            || t.is_empty()
            || t.starts_with('#')
            || t.starts_with(':')
            || t.starts_with("---")
        {
            continue;
        }
        let chars: Vec<char> = t.chars().collect();
        out.extend(extract_numbers_in_line(&chars, i));
    }
    // 大数比小数更像钩子：120 行 > 第 1 个，77.99% > 3 遍。
    out.sort_by(|a, b| {
        let val = |s: &str| -> f64 {
            s.trim_end_matches(|c: char| !c.is_ascii_digit() && c != '.')
                .parse()
                .unwrap_or(0.0)
        };
        val(&b.0)
            .partial_cmp(&val(&a.0))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    out
}

/// 一行正文（已 trim）里所有带量词的数字钩子，`line_no` 是 0 基行号。
fn extract_numbers_in_line(chars: &[char], line_no: usize) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut j = 0;
    while j < chars.len() {
        if !chars[j].is_ascii_digit() {
            j += 1;
            continue;
        }
        let start = j;
        while j < chars.len() && (chars[j].is_ascii_digit() || chars[j] == '.') {
            j += 1;
        }
        let Some(unit_idx) = unit_index_after(chars, j) else {
            continue;
        };
        // 「第 1 个问题」里的 1 是序数，不是钩子，跳过。
        if !is_ordinal(chars, start) {
            out.push(number_hook(chars, start, j, unit_idx, line_no));
        }
        j = unit_idx + 1;
    }
    out
}

/// 数字后紧跟（或隔一个空格）的量词位置；量词不在白名单里则 `None`。
fn unit_index_after(chars: &[char], j: usize) -> Option<usize> {
    const UNITS: &[char] = &[
        '行', '条', '次', '个', '份', '天', '秒', '关', '遍', '页', '%',
    ];
    // 中文正文里「120 行」「45 条」常带一个空格，量词要隔空格找。
    let unit_idx = if j < chars.len() && chars[j] == ' ' {
        j + 1
    } else {
        j
    };
    (unit_idx < chars.len() && UNITS.contains(&chars[unit_idx])).then_some(unit_idx)
}

/// 数字前（允许隔一个空格）是不是「第」——是的话它是序数而非钩子。
fn is_ordinal(chars: &[char], start: usize) -> bool {
    let prev = if start > 1 && chars[start - 1] == ' ' {
        chars[start - 2]
    } else if start > 0 {
        chars[start - 1]
    } else {
        ' '
    };
    prev == '第'
}

/// 把一处数字构造成 `(120行, 正文第 N 行：…上下文…)` 钩子。
fn number_hook(
    chars: &[char],
    start: usize,
    end: usize,
    unit_idx: usize,
    line_no: usize,
) -> (String, String) {
    let num: String = chars[start..end].iter().collect();
    let with_unit = format!("{}{}", num, chars[unit_idx]);
    let ctx_start = start.saturating_sub(10);
    let ctx_end = (unit_idx + 8).min(chars.len());
    let ctx: String = chars[ctx_start..ctx_end].iter().collect();
    (
        with_unit,
        format!("正文第 {} 行：…{}…", line_no + 1, ctx.trim()),
    )
}

/// Find a sentence that already contains a contrast in the author's own words.
fn extract_contrast_claim(body: &str) -> Option<(String, String)> {
    for line in body_text_only(body) {
        let t = line.trim();
        let has_contrast = (t.contains("不是") && t.contains("而是"))
            || (t.contains("不是") && t.contains("，是"));
        if !has_contrast {
            continue;
        }
        // 从「不是」开始截，否则 30 字里全是铺垫，真正的反差被截掉
        let start = t.find("不是").unwrap_or(0);
        let claim = short_phrase(&t[start..], 30);
        if claim.chars().count() >= 8 {
            let source = format!("正文原句：{claim}");
            return Some((claim, source));
        }
    }
    None
}

/// A concrete thing the author says they did — better than a fabricated
/// "总是……？" hook because it actually happened in the article.
fn extract_scene_line(body: &str) -> Option<(String, String)> {
    for line in body_text_only(body) {
        let t = line.trim();
        let len = t.chars().count();
        if (t.starts_with("我") || t.contains("我")) && (10..=45).contains(&len) {
            let scene = short_phrase(t, 34);
            return Some((scene.clone(), format!("正文首段：{scene}")));
        }
    }
    None
}

/// Strip a leading section number: 「一、」「2.」「10、」.
/// Chinese numerals count too — ASCII-only trimming misses most Chinese articles.
fn strip_section_no(raw: &str) -> &str {
    for (i, c) in raw.char_indices() {
        if c == '、' || c == '.' {
            let head = &raw[..i];
            let is_number = !head.is_empty()
                && head
                    .chars()
                    .all(|x| x.is_ascii_digit() || "一二三四五六七八九十百".contains(x));
            if is_number {
                return raw[i + c.len_utf8()..].trim_start();
            }
            break;
        }
    }
    raw
}

/// Take the first `##` heading plus the first real sentence under it.
fn extract_h2_topic(body: &str) -> Option<(String, String)> {
    let mut lines = body.lines();
    while let Some(line) = lines.by_ref().find(|l| l.trim().starts_with("## ")) {
        let raw = line.trim().trim_start_matches("## ").trim();
        let topic = strip_section_no(raw);
        if topic.is_empty() {
            continue;
        }
        let is_body = |l: &&str| {
            let t = l.trim();
            !t.is_empty() && !t.starts_with('#') && !t.starts_with(':')
        };
        if let Some(next) = lines.find(is_body) {
            let mut claim = short_phrase(next.trim(), 24);
            // 第一句如果只是复述小标题，往后找一句不一样的
            if claim.contains(topic)
                && let Some(next2) = lines.find(is_body)
            {
                claim = short_phrase(next2.trim(), 24);
            }
            if !claim.is_empty() {
                return Some((
                    format!("{topic}：{claim}"),
                    format!("## {topic} + 它后面的句子"),
                ));
            }
        }
    }
    None
}

/// Pull ASCII digit runs out of a title so we can verify them against the body.
fn title_numbers(s: &str) -> Vec<String> {
    let chars: Vec<char> = s.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_ascii_digit() {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                i += 1;
            }
            out.push(chars[start..i].iter().collect());
        } else {
            i += 1;
        }
    }
    out
}

/// Flag empty cliches and numbers that cannot be found in the article.
/// This is the part the old generator never did — it invented numbers freely.
/// 标题里有没有普通人能代入的场景词。
/// 只看标题——读者在信息流里不会点进正文再去理解标题。
/// 有这些词就说明技术词配了具体场景（如「CI 全绿，用户却打不开页面」），不误伤。
fn title_has_plain_scene(title: &str) -> bool {
    const SCENE: [&str; 10] = [
        "用户",
        "页面",
        "按钮",
        "点击",
        "软件",
        "网页",
        "打开",
        "看到",
        "打不开",
        "按不动",
    ];
    SCENE.iter().any(|w| title.contains(w))
}

/// 标题是否把具体的人或具体动作摆进去了。
/// 「为什么/怎么/吗/？」都不算——「检查都显示通过，为什么问题还是漏了？」是问句，
/// 但没有具体对象，读者照样看不出讲什么。疑问句救不了一个泛标题。
fn is_reader_facing(title: &str) -> bool {
    const MARKERS: [&str; 6] = ["你", "我", "能不能", "该不该", "别再", "还在"];
    MARKERS.iter().any(|m| title.contains(m))
}

/// 标题里有没有一个具体对象或具体数字（读者一眼能看出「讲的是哪件事」）。
fn title_has_concrete_anchor(title: &str) -> bool {
    if !title_numbers(title).is_empty() {
        return true;
    }
    // 这些词本身指向一件可想象的事，而非抽象判断
    // 注意：「检查」「问题」「结果」这类泛词不算锚点——
    // 「检查都显示通过，为什么问题还是漏了？」正因为全是这种词才看不出讲什么。
    const CONCRETE: [&str; 15] = [
        "按钮", "页面", "报告", "软件", "测试", "磁盘", "日志", "分数", "论文", "仓库", "文件",
        "命令", "简历", "体检", "账单",
    ];
    CONCRETE.iter().any(|w| title.contains(w))
}

fn audit_current_title(title: &str, body: &str) -> Vec<String> {
    let mut notes = Vec::new();
    if title.is_empty() {
        return vec!["标题为空".to_owned()];
    }
    for shell in [
        "总是",
        "致所有",
        "致每一个",
        "的真相",
        "这里有答案",
        "你一定",
    ] {
        if title.contains(shell) {
            notes.push(format!(
                "空壳句式「{shell}」：读者看不出文章讲什么，换成正文里具体的事"
            ));
        }
    }
    for word in ["骗你", "惊呆", "震惊", "竟然", "居然", "吓一跳"] {
        if title.contains(word) {
            notes.push(format!(
                "情绪先行「{word}」：钩子靠情绪撑，不靠正文里的事；换成具体的场景或数字"
            ));
        }
    }
    // 一句话说清：问句式把问题抛给读者，没把「出了什么事」写出来。
    // 「为什么 / 怎么 / 吗 / ？」都不算——读者要的是陈述，不是谜题。
    let is_question = title.contains('？')
        || title.contains('?')
        || ["为什么", "怎么", "吗", "呢"]
            .iter()
            .any(|w| title.contains(w));
    if is_question {
        notes.push(
            "问句式标题没把事说清：读者要点进去才知道答案；\
             改成陈述句，直接写出「什么项目出了什么事」"
                .to_owned(),
        );
    }
    // 看得懂：标题里的行话要在正文里能被还原成普通人认识的事。
    // 不一律禁止技术词——技术号的读者本来就懂；只报「正文也没给出可理解场景」的那些。
    let hit: Vec<&str> = JARGON
        .iter()
        .copied()
        .filter(|w| title.contains(w))
        .collect();
    // 豁免只看标题本身：读者在信息流里只看到标题，不会点进正文再看解释。
    if title_is_jargony(title) {
        notes.push(format!(
            "看不懂：「{}」是圈内说法，标题本身也没给出普通人能代入的场景；\
             换成它解决的那件事（例：「检查全过了，软件却是坏的」）",
            hit.join("、")
        ));
    }
    // 读者视角：一眼看不出「讲的是什么事 / 跟我有什么关系」。
    if !is_reader_facing(title) && !title_has_concrete_anchor(title) {
        notes.push(
            "看不出讲什么：标题没有具体对象，也没落到读者的处境；\
             把正文里那件具体的事摆进标题（参见「场景钩」「对象钩」）"
                .to_owned(),
        );
    }
    for num in title_numbers(title) {
        if !body.contains(&num) {
            notes.push(format!("标题里的「{num}」在正文里找不到：疑似编造"));
        }
    }
    if title.chars().count() < 8 {
        notes.push("标题太短（不足 8 字）：公众号信息流里容易被划走".to_owned());
    }
    notes
}

/// Truncate a string at the nearest Chinese char boundary, adding "…" if cut.
fn truncate_cn(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s.to_owned();
    }
    let truncated: String = s.chars().take(max_chars).collect();
    format!("{truncated}…")
}

/// Extract first meaningful short phrase from text (not just a letter/number fragment).
fn short_phrase(s: &str, max_chars: usize) -> String {
    let clean: String = s
        .chars()
        .take_while(|c| *c != '.' && *c != ',' && *c != ';' && *c != '\n')
        .collect();
    if clean.chars().count() <= max_chars {
        return clean;
    }
    truncate_cn(&clean, max_chars)
}

/// Strip block syntax and headings, return only plain paragraph text lines.
fn body_text_only(body: &str) -> Vec<&str> {
    let mut in_block = false;
    body.lines()
        .filter(|l| {
            let t = l.trim();
            if t.starts_with(":::") {
                in_block = !in_block;
                return false;
            }
            if in_block {
                return false;
            }
            if t.starts_with('#') || t.starts_with('>') || t.is_empty() {
                return false;
            }
            if t.starts_with("---") || t.starts_with("***") {
                return false;
            }
            true
        })
        .collect()
}

#[cfg(test)]
fn extract_pain_point(body: &str) -> Option<&str> {
    let keywords = [
        "很难",
        "不容易",
        "崩溃",
        "放弃",
        "痛苦",
        "没有",
        "不知道",
        "怎么办",
    ];
    for line in body.lines() {
        let t = line.trim();
        if t.starts_with(':') || t.starts_with('#') || t.starts_with('>') || t.is_empty() {
            continue;
        }
        for kw in &keywords {
            if t.contains(kw) {
                return Some(t);
            }
        }
    }
    body.lines()
        .find(|l| {
            let t = l.trim();
            !t.is_empty()
                && !t.starts_with(':')
                && !t.starts_with('#')
                && !t.starts_with('>')
                && t.chars().count() > 10
        })
        .map(|l| l.trim())
}

#[cfg(test)]
fn extract_contrast(body: &str) -> Option<&str> {
    let paragraphs = body_text_only(body);
    for line in &paragraphs {
        if line.contains("不是") && line.contains("而是") {
            return Some(line);
        }
    }
    paragraphs
        .iter()
        .filter(|l| l.chars().count() > 10)
        .nth(2)
        .copied()
}

#[cfg(test)]
fn extract_reader_label(body: &str) -> Option<&str> {
    let labels = [
        "读书", "写作", "坚持", "努力", "成长", "挣扎", "孤独", "选择", "热爱", "艺术",
    ];
    for label in &labels {
        if body.contains(label) {
            return Some(label);
        }
    }
    let paragraphs = body_text_only(body);
    paragraphs.first().copied()
}

#[cfg(test)]
fn first_paragraph_hook(body: &str) -> Option<&str> {
    let paragraphs = body_text_only(body);
    paragraphs.first().copied()
}

// ── tests ─────────────────────────────────────────────────────────────────────
#[cfg(test)]
mod tests {
    use super::*;

    /// 记录-回放对账：把 `extract_real_numbers` 的完整输出逐字录成表，重构前后必须一致。
    /// 覆盖：空串、单位前空格与小数、代码围栏与标题跳过、序数（`第 1 个` / `第1个`）跳过、
    /// 全角 `：` 行不被跳过而 `---` / 空行跳过、`~~~` 围栏开合、其余量词、数值降序、
    /// 上下文截断。
    #[test]
    fn extract_real_numbers_matches_the_recorded_golden_table() {
        const CASES: &[(&str, &[(&str, &str)])] = &[
            ("", &[]),
            (
                "2026 年写了 45 条笔记，其中 120 行是代码，占 77.99%",
                &[
                    ("120行", "正文第 1 行：…45 条笔记，其中 120 行是代码，占 7…"),
                    ("77.99%", "正文第 1 行：…20 行是代码，占 77.99%…"),
                    ("45条", "正文第 1 行：…2026 年写了 45 条笔记，其中 1…"),
                ],
            ),
            (
                "## 第 9 章\n```\nlet x = 42 行;\n```\n正文有 5 条结论",
                &[("5条", "正文第 5 行：…正文有 5 条结论…")],
            ),
            (
                "多数假绿不是栽在第 1 个问题上。\n其中 120 行点进去缺段，77.99% 覆盖率全绿。",
                &[
                    ("120行", "正文第 2 行：…其中 120 行点进去缺段，7…"),
                    (
                        "77.99%",
                        "正文第 2 行：…20 行点进去缺段，77.99% 覆盖率全绿。…",
                    ),
                ],
            ),
            (
                "第1个问题\n：3 条\n---\n4 条\n   \n5 次",
                &[
                    ("5次", "正文第 6 行：…5 次…"),
                    ("4条", "正文第 4 行：…4 条…"),
                    ("3条", "正文第 2 行：…：3 条…"),
                ],
            ),
            (
                "~~~\n7 关\n~~~\n8 遍\n```\n9 页\n",
                &[("8遍", "正文第 4 行：…8 遍…")],
            ),
            (
                "10个 20份 30天 40秒 50遍 60页 70关 80次 90条 100行 110%",
                &[
                    ("110%", "正文第 1 行：…90条 100行 110%…"),
                    ("100行", "正文第 1 行：…关 80次 90条 100行 110%…"),
                    ("90条", "正文第 1 行：…页 70关 80次 90条 100行 1…"),
                    ("80次", "正文第 1 行：…遍 60页 70关 80次 90条 10…"),
                    ("70关", "正文第 1 行：…秒 50遍 60页 70关 80次 90…"),
                    ("60页", "正文第 1 行：…天 40秒 50遍 60页 70关 80…"),
                    ("50遍", "正文第 1 行：…份 30天 40秒 50遍 60页 70…"),
                    ("40秒", "正文第 1 行：…个 20份 30天 40秒 50遍 60…"),
                    ("30天", "正文第 1 行：…10个 20份 30天 40秒 50…"),
                    ("20份", "正文第 1 行：…10个 20份 30天 40…"),
                    ("10个", "正文第 1 行：…10个 20份 30…"),
                ],
            ),
            ("3.14 个", &[("3.14个", "正文第 1 行：…3.14 个…")]),
            (
                "一段很长很长很长很长的前缀文字然后 42 条尾巴",
                &[("42条", "正文第 1 行：…很长的前缀文字然后 42 条尾巴…")],
            ),
        ];
        for (input, expected) in CASES {
            let got = extract_real_numbers(input);
            let got_refs: Vec<(&str, &str)> = got
                .iter()
                .map(|(n, src)| (n.as_str(), src.as_str()))
                .collect();
            assert_eq!(got_refs, *expected, "输入 `{input:?}` 的输出与录制表不一致");
        }
    }

    // ── grounded_hook：出处空白的钩子进不了输出 ──
    #[test]
    fn grounded_hook_keeps_hook_with_real_origin() {
        let c = grounded_hook(
            "body-number",
            Some(("45 条结论".to_owned(), "正文第 3 行".to_owned())),
        )
        .expect("有真实出处的钩子应保留");
        assert_eq!(c.hook, "45 条结论");
        assert_eq!(c.evidence[0].ref_id, "正文第 3 行");
    }

    #[test]
    fn grounded_hook_drops_hook_with_blank_origin() {
        // 出处是空白：Evidence 不 grounded → TopicReceipt 剔除 → 无候选
        let c = grounded_hook(
            "body-number",
            Some(("编造的钩子".to_owned(), "   ".to_owned())),
        );
        assert!(c.is_none(), "空白出处的钩子不得进入输出");
    }

    #[test]
    fn grounded_hook_drops_absent_hook() {
        assert!(grounded_hook("body-scene", None).is_none());
    }

    // ── 新标题规则：钩子必须来自正文，不许编数字、不许套空壳 ──

    #[test]
    fn real_numbers_require_a_unit_and_skip_bare_years() {
        let nums = extract_real_numbers("2026 年写了 45 条笔记，其中 120 行是代码，占 77.99%");
        assert!(nums.iter().any(|(n, _)| n == "45条"));
        assert!(nums.iter().any(|(n, _)| n == "120行"));
        assert!(nums.iter().any(|(n, _)| n == "77.99%"));
        assert!(
            !nums.iter().any(|(n, _)| n.contains("2026")),
            "裸年份不是标题钩子"
        );
        assert!(nums.iter().all(|(_, src)| src.contains("正文第")));
    }

    #[test]
    fn real_numbers_skip_code_fences_and_headings() {
        let nums = extract_real_numbers("## 第 9 章\n```\nlet x = 42 行;\n```\n正文有 5 条结论");
        assert!(nums.iter().all(|(n, _)| *n == "5条"));
    }

    #[test]
    fn section_numbers_in_chinese_are_stripped() {
        assert_eq!(
            strip_section_no("一、先把「绿」拆成三个问题"),
            "先把「绿」拆成三个问题"
        );
        assert_eq!(strip_section_no("2. 数字钩"), "数字钩");
        assert_eq!(
            strip_section_no("一个对象钩"),
            "一个对象钩",
            "没有分隔符时不能误删"
        );
    }

    #[test]
    fn ordinals_are_not_hooks_and_big_numbers_win() {
        let nums = extract_real_numbers(
            "多数假绿不是栽在第 1 个问题上。\n其中 120 行点进去缺段，77.99% 覆盖率全绿。",
        );
        assert!(
            !nums
                .iter()
                .any(|(n, _)| n.starts_with('1') && !n.starts_with("120"))
        );
        assert_eq!(nums.first().map(|(n, _)| n.as_str()), Some("120行"));
    }

    #[test]
    fn audit_flags_invented_numbers() {
        let notes = audit_current_title("我读了3遍才懂的5个真相", "正文里只有一个数字：12 行代码");
        assert!(
            notes.iter().any(|n| n.contains("疑似编造")),
            "标题里的 3 和 5 都不在正文"
        );
    }

    #[test]
    fn audit_accepts_numbers_found_in_body() {
        let notes = audit_current_title(
            "满屏绿勾的 CI，为什么还有 120 行点不开",
            "其中有 120 行点进去缺段",
        );
        assert!(!notes.iter().any(|n| n.contains("疑似编造")));
    }

    #[test]
    fn audit_flags_empty_cliches_but_not_real_hooks() {
        let empty = audit_current_title("总是写不好？这里有答案", "一段足够长的正文文字");
        assert!(empty.iter().any(|n| n.contains("空壳句式")));
        let emotional = audit_current_title("你的门禁在骗你：八种全绿", "一段足够长的正文文字");
        assert!(
            emotional.iter().any(|n| n.contains("情绪先行")),
            "骗你是靠情绪撑的钩子"
        );
        let real = audit_current_title(
            "我盯了那个 ok 几秒，差点放过一道门禁",
            "我盯着那个 ok 看了几秒",
        );
        assert!(!real.iter().any(|n| n.contains("空壳句式")));
    }

    #[test]
    fn build_one_line_titles_picks_sentences_with_object_and_outcome() {
        let body = "## 三、一种「假红」：磁盘满，伪装成编译失败\n\
                    ## 八、单测、CI、无障碍全绿，按钮却按不动\n\
                    磁盘只剩 1.5G，编译器却报成代码写错了\n";
        let titles = build_one_line_titles(body);
        assert!(
            titles
                .iter()
                .any(|(t, _)| t.contains("磁盘") && t.contains("伪装成")),
            "小标题里「磁盘 + 伪装成编译失败」是一句话标题：什么出了什么事"
        );
        assert!(
            titles
                .iter()
                .any(|(t, _)| t.contains("按钮") && t.contains("按不动")),
            "「按钮 + 按不动」有具体对象和后果"
        );
        assert!(
            titles
                .iter()
                .all(|(_, src)| src.contains("小标题") || src.contains("正文第")),
            "每条候选都要能回到正文核对"
        );
    }

    #[test]
    fn build_one_line_titles_rejects_vague_and_emotional_lines() {
        let body = "## 一、致每一个还在坚持的人\n\
                    ## 二、你的门禁在骗你\n\
                    检查全过了，问题却漏了\n";
        let titles = build_one_line_titles(body);
        assert!(
            titles.is_empty(),
            "空壳、情绪、没具体对象的句子不能当成品标题"
        );
    }

    #[test]
    fn build_one_line_titles_strips_marks_and_rejects_bare_jargon() {
        let body = "### 8. 单测、CI、无障碍全绿，按钮却按不动\n\
                    一种「假红」：磁盘满，伪装成编译失败\n";
        let titles = build_one_line_titles(body);
        assert!(
            titles
                .iter()
                .all(|(t, _)| !t.contains('#') && !t.contains("8.") && !t.contains('：')),
            "候选不能带 markdown 记号或章节号"
        );
        assert!(
            titles
                .iter()
                .any(|(t, _)| t.contains("磁盘") && t.contains("编译失败")),
            "「磁盘满伪装成编译失败」是看得懂的一句话说清"
        );
        // 配了普通人场景（按钮按不动）的，圈内词不误伤；
        // 裸圈内词（只有 CI/全绿/一致）则不能当大众标题候选。
        assert!(
            title_is_jargony("CI 全绿，380/380 一致"),
            "纯圈内词该被判为看不懂"
        );
        assert!(
            !title_is_jargony("CI 全绿，按钮却按不动"),
            "配了「按钮按不动」场景就不算看不懂"
        );
    }

    #[test]
    fn audit_flags_question_title_that_hides_the_outcome() {
        let notes = audit_current_title(
            "检查全过了，为什么问题还是漏了？",
            "九次检查全说通过，软件其实全是坏的",
        );
        assert!(
            notes.iter().any(|n| n.contains("问句式")),
            "问句把答案藏进正文，标题没说清出了什么事"
        );
    }

    #[test]
    fn audit_accepts_plain_statement_title() {
        let notes = audit_current_title(
            "九次检查全说通过，软件其实全是坏的",
            "九次检查全说通过，软件其实全是坏的",
        );
        assert!(
            !notes.iter().any(|n| n.contains("问句式")),
            "陈述句把事说清了，不该被当成问句"
        );
        assert!(
            !notes.iter().any(|n| n.contains("看不懂")),
            "只用大白话，不该报看不懂"
        );
    }

    #[test]
    fn audit_flags_jargon_when_body_gives_no_plain_scene() {
        // 标题是行话，正文也全是行话 → 普通人看不懂
        let notes = audit_current_title(
            "满屏绿勾的 CI，为什么还有 120 行点不开",
            "第一行 ok deny，第二行 380/380 一致，第三行 verdict() 返回 fail",
        );
        assert!(
            notes.iter().any(|n| n.contains("看不懂")),
            "标题靠 CI/绿勾这些圈内词，正文没还原成日常场景"
        );
    }

    #[test]
    fn audit_does_not_flag_jargon_when_title_has_scene() {
        // 技术号：标题本身就配了用户能懂的场景 → 不误伤
        let notes = audit_current_title("CI 全绿，用户却打不开页面", "正文任意");
        assert!(
            !notes.iter().any(|n| n.contains("看不懂")),
            "标题里有「用户/页面」场景，技术词不该被当成看不懂"
        );
        // 反过来：正文解释得再清楚，标题没场景也照样报
        let body = "用户打开页面，点击按钮没反应，检查报告看到错误";
        let notes = audit_current_title("满屏绿勾的 CI", body);
        assert!(
            notes.iter().any(|n| n.contains("看不懂")),
            "读者只看标题，正文解释不能替标题免罚"
        );
    }

    #[test]
    fn audit_flags_vague_titles_without_concrete_anchor() {
        // 上一版我给的标题：抽象到看不出讲哪件事
        let notes = audit_current_title(
            "检查都显示通过，为什么问题还是漏了？",
            "第一行 ok deny，第二行 380/380 一致",
        );
        assert!(
            notes.iter().any(|n| n.contains("看不出讲什么")),
            "「检查/问题/漏了」太泛，读者不知道具体是哪件事"
        );
    }

    #[test]
    fn audit_accepts_concrete_scene_title() {
        let notes = audit_current_title(
            "检查全过了，软件却是坏的：九个真实事故",
            "一行日志写着 ok，其实它说的是没超时",
        );
        assert!(
            !notes.iter().any(|n| n.contains("看不出讲什么")),
            "有具体对象+具体数字，读者一眼知道讲什么"
        );
    }

    #[test]
    fn contrast_claim_uses_the_authors_own_sentence() {
        let body = "前面一段文字。\n逃掉的缺陷不是「测试没抓住」，是没人再问。\n后面一段文字。";
        let (claim, src) = extract_contrast_claim(body).unwrap();
        assert!(claim.contains("不是"));
        assert!(src.starts_with("正文原句"));
    }

    // truncate_cn ── 中文边界截断 + 省略号
    #[test]
    fn truncate_cn_under_limit_returns_unchanged() {
        assert_eq!(truncate_cn("短", 10), "短");
        assert_eq!(truncate_cn("正好十个字啊啊啊啊", 10), "正好十个字啊啊啊啊");
        assert_eq!(truncate_cn("", 5), "");
    }

    #[test]
    fn truncate_cn_over_limit_adds_ellipsis() {
        assert_eq!(
            truncate_cn("一二三四五六七八九十一二", 10),
            "一二三四五六七八九十…"
        );
    }

    // short_phrase ── 英文标点前截断，超长走 truncate_cn
    #[test]
    fn short_phrase_stops_at_english_punctuation() {
        assert_eq!(short_phrase("Hello, world", 20), "Hello");
        assert_eq!(short_phrase("first; second", 20), "first");
        assert_eq!(short_phrase("line1. line2", 20), "line1");
    }

    #[test]
    fn short_phrase_no_punct_returns_full_when_short() {
        // 中文标点不触发截断；整串 ≤ max 时原样返回
        assert_eq!(short_phrase("坚持写作", 6), "坚持写作");
    }

    #[test]
    fn short_phrase_over_limit_truncates_at_char_boundary() {
        // 无英文标点、超 max=6 → 走 truncate_cn，取前 6 字加 …
        assert_eq!(short_phrase("坚持写作每天进步一点点", 6), "坚持写作每天…");
    }

    // body_text_only ── 过滤标题/引用/块/分割线/空行
    #[test]
    fn body_text_only_filters_non_paragraph_lines() {
        let body = "# 标题\n> 引用\n普通段落\n\n:::\nnote\n块内文字\n:::\n另一段";
        let out = body_text_only(body);
        assert_eq!(out, vec!["普通段落", "另一段"]);
    }

    #[test]
    fn body_text_only_toggles_fence_state() {
        // 块结束后恢复正常段落
        let body = "前段\n:::info\n隐藏\n:::\n后段";
        let out = body_text_only(body);
        assert_eq!(out, vec!["前段", "后段"]);
    }

    // extract_pain_point ── 关键词命中优先，否则兜底
    #[test]
    fn extract_pain_point_hits_keyword() {
        assert_eq!(
            extract_pain_point("今天学习很难坚持下来"),
            Some("今天学习很难坚持下来")
        );
        assert_eq!(
            extract_pain_point("我真的没有动力了"),
            Some("我真的没有动力了")
        );
    }

    #[test]
    fn extract_pain_point_falls_back_to_long_line() {
        let body = "短\n阳光明媚的午后我们结伴去公园散步享受微风";
        assert_eq!(
            extract_pain_point(body),
            Some("阳光明媚的午后我们结伴去公园散步享受微风")
        );
    }

    #[test]
    fn extract_pain_point_none_when_empty() {
        assert_eq!(extract_pain_point("\n\n"), None);
    }

    // extract_contrast ── "不是…而是" 命中，否则兜底第 3 段
    #[test]
    fn extract_contrast_hits_pattern() {
        assert_eq!(
            extract_contrast("这根本不是结束而是新开始"),
            Some("这根本不是结束而是新开始")
        );
    }

    #[test]
    fn extract_contrast_falls_back_to_third_paragraph() {
        // 无 "不是…而是" 时，取 chars>10 过滤后的第 3 个段落
        let body = "短\n短\n第一段足够长的文字内容啊\n第二段足够长的文字内容啊\n第三段足够长的文字内容啊\n短";
        assert_eq!(extract_contrast(body), Some("第三段足够长的文字内容啊"));
    }

    #[test]
    fn extract_contrast_none_when_too_few_paragraphs() {
        assert_eq!(extract_contrast("只有一段"), None);
    }

    // extract_reader_label ── 标签命中优先，否则兜底首段
    #[test]
    fn extract_reader_label_hits_known_label() {
        assert_eq!(extract_reader_label("我热爱读书和写作"), Some("读书"));
        assert_eq!(extract_reader_label("坚持是一种力量"), Some("坚持"));
    }

    #[test]
    fn extract_reader_label_falls_back_to_first_paragraph() {
        let body = "今天天气真好我们去爬山了\n第二段";
        assert_eq!(extract_reader_label(body), Some("今天天气真好我们去爬山了"));
    }

    // first_paragraph_hook
    #[test]
    fn first_paragraph_hook_returns_first() {
        assert_eq!(first_paragraph_hook("首段\n次段"), Some("首段"));
    }

    #[test]
    fn first_paragraph_hook_none_when_empty() {
        assert_eq!(first_paragraph_hook("\n\n# 标题\n"), None);
    }

    // ── 历史依据（经验反哺选题）──

    fn history_article_root() -> Result<std::path::PathBuf, Box<dyn std::error::Error>> {
        let root = crate::test_helpers::temp_root("suggest-history")?;
        crate::test_helpers::create_file(
            &root.join("demo.md"),
            "---\ntitle: 一篇测试文章\n---\n\n正文第一句写得足够具体。\n",
        )?;
        Ok(root)
    }

    fn add_history_feedback(
        root: &std::path::Path,
        slug: &str,
        platform: crate::publish_ledger::Platform,
        views: u64,
        likes: u64,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let record = crate::feedback::FeedbackRecord {
            slug: slug.to_owned(),
            title: "一篇测试文章".to_owned(),
            platform,
            url: Some("https://example.com/post".to_owned()),
            views: Some(views),
            likes: Some(likes),
            comments: Some(0),
            collects: None,
            shares: None,
            note: "手工录入".to_owned(),
            recorded_at: 1_700_000_000,
        };
        crate::feedback::append_record(&feedback_path(root), &record)?;
        Ok(())
    }

    #[test]
    fn suggest_titles_quotes_feedback_and_review_as_history_basis()
    -> Result<(), Box<dyn std::error::Error>> {
        use crate::publish_ledger::Platform;

        let root = history_article_root()?;
        add_history_feedback(&root, "demo", Platform::Wechat, 200, 20)?;
        add_history_feedback(&root, "demo", Platform::Xhs, 500, 100)?;
        add_history_feedback(&root, "other", Platform::Wechat, 999, 99)?;
        crate::test_helpers::create_file(
            &root.join("30-INDEX/reviews/loop-review-7d.md"),
            "| slug | platform | observed_at | missing |\n\
             | --- | --- | --- | --- |\n\
             | demo | wechat | 2023-11-14 22:13 UTC | — |\n",
        )?;
        crate::test_helpers::create_file(
            &root.join("30-INDEX/reviews/loop-review-30d.md"),
            "| slug | platform | observed_at | missing |\n| --- | --- | --- | --- |\n| other | wechat | 2023-11-14 22:13 UTC | — |\n",
        )?;

        let output = suggest_titles(&root, &root.join("demo.md"), "xhs", 3)?;

        assert!(output.contains("▎历史依据"), "{output}");
        assert!(output.contains("基于发布：demo @ 小红书"), "{output}");
        assert!(output.contains("基于发布：demo @ 微信公众号"), "{output}");
        assert!(
            output.find("demo @ 小红书") < output.find("demo @ 微信公众号"),
            "目标平台排最前：{output}"
        );
        assert!(output.contains("互动率=20.00%"), "{output}");
        assert!(output.contains("互动率=10.00%"), "{output}");
        assert!(output.contains("链接 https://example.com/post"), "{output}");
        assert!(output.contains("备注：手工录入"), "{output}");
        assert!(
            output.contains("基于复盘：30-INDEX/reviews/loop-review-7d.md"),
            "{output}"
        );
        assert!(
            !output.contains("loop-review-30d.md"),
            "未提及该文章的复盘不应被引用：{output}"
        );
        assert!(!output.contains("基于发布：other"), "{output}");
        assert!(!output.contains("无历史依据"), "{output}");

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn suggest_titles_states_no_historical_basis_when_nothing_links()
    -> Result<(), Box<dyn std::error::Error>> {
        use crate::publish_ledger::Platform;

        let root = history_article_root()?;
        add_history_feedback(&root, "other", Platform::Wechat, 999, 99)?;

        let output = suggest_titles(&root, &root.join("demo.md"), "wechat", 3)?;

        assert!(output.contains("▎历史依据"), "{output}");
        assert!(output.contains("无历史依据"), "{output}");
        assert!(!output.contains("基于发布："), "{output}");
        assert!(!output.contains("基于复盘："), "{output}");

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn suggest_titles_reports_unreadable_feedback_without_claiming_no_history()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = history_article_root()?;
        crate::test_helpers::create_file(&root.join(".moonpub/feedback.jsonl"), "{not json\n")?;

        let output = suggest_titles(&root, &root.join("demo.md"), "wechat", 3)?;

        assert!(output.contains("历史反馈读取失败"), "{output}");
        assert!(!output.contains("无历史依据"), "{output}");
        assert!(output.contains("不能据此判断有无历史记录"), "{output}");

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    // ── 证据来源与风险提示 ──

    fn sample(platform: &str, url: Option<&str>, likes: Option<u64>) -> TrendSample {
        TrendSample {
            platform: platform.to_owned(),
            keyword: "工具".to_owned(),
            title: "一个示例标题".to_owned(),
            url: url.map(str::to_owned),
            author: None,
            likes,
            collects: None,
            comments: None,
            views: None,
            followers: None,
            account_read_base: None,
            source: "测试快照".to_owned(),
            captured_at: None,
        }
    }

    fn audit_with_samples<'a>(
        samples: &'a [&'a TrendSample],
        top_trends: &'a [&'a TrendSample],
        receipt: &'a TopicReceipt,
    ) -> SuggestAudit<'a> {
        SuggestAudit {
            platform: "wechat",
            slug: "demo",
            hooks: vec![],
            headline_count: 0,
            samples,
            top_trends,
            receipt,
            title_notes: 0,
            history: HistoryBasis::default(),
        }
    }

    #[test]
    fn suggest_titles_prints_grounded_sources_and_risks_without_samples()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = history_article_root()?;
        let output = suggest_titles(&root, &root.join("demo.md"), "wechat", 3)?;

        assert!(output.contains("证据来源与风险提示"), "{output}");
        assert!(output.contains("▎证据来源"), "{output}");
        assert!(output.contains("▎风险提示"), "{output}");
        assert!(
            output.contains("平台 wechat 没有趋势样本（trends.jsonl）：热度与赛道判断不可用"),
            "{output}"
        );
        assert!(
            output.contains("未找到 `demo` 的本地反馈或复盘：历史依据为空"),
            "{output}"
        );
        assert!(!output.contains("平台趋势样本："), "{output}");
        assert!(!output.contains("历史反馈："), "{output}");

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn risk_lines_flag_sparse_samples_and_unverifiable_metrics() {
        let a = sample("wechat", None, None);
        let b = sample("wechat", Some("https://example.com/post"), Some(10));
        let samples = [&a, &b];
        let receipt = TopicReceipt::from_candidates(vec![], CostGuard::free());
        let audit = audit_with_samples(&samples, &samples, &receipt);

        let risks = format_risk_lines(&audit);
        assert!(risks.contains("趋势样本仅 2 条（少于 5 条）"), "{risks}");
        assert!(risks.contains("1 条缺少 url"), "{risks}");
        assert!(risks.contains("1 条缺少互动字段"), "{risks}");
        assert!(risks.contains("发布前仍需人工核对事实"), "{risks}");
        assert!(!risks.contains("没有趋势样本"), "{risks}");
    }

    #[test]
    fn source_lines_list_only_observed_data() {
        let a = sample("wechat", Some("https://example.com/post"), Some(10));
        let samples = [&a];
        let candidate = TopicCandidate::new(
            "标题",
            "标题",
            vec![Evidence::new("body-number", "第 3 行", "标题")],
            Confidence::from_counts(1, 1),
        );
        let receipt = TopicReceipt::from_candidates(vec![candidate], CostGuard::free());
        let mut audit = audit_with_samples(&samples, &samples, &receipt);
        audit.hooks = receipt.candidates.iter().collect();
        audit.headline_count = 1;
        audit.history.feedback_count = 2;

        let sources = format_source_lines(&audit);
        assert!(
            sources.contains("正文钩子：1 条（来源 body-number"),
            "{sources}"
        );
        assert!(sources.contains("一句话标题候选：1 条"), "{sources}");
        assert!(sources.contains("平台趋势样本：1 条"), "{sources}");
        assert!(sources.contains("历史反馈：2 条"), "{sources}");
        assert!(!sources.contains("复盘："), "{sources}");
        assert!(!sources.contains("本轮没有可核对"), "{sources}");
    }
}
