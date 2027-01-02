//! 统一发布编排：跨平台状态矩阵、全平台发布，以及各平台命令的统一入账包装。
//!
//! 平台能力与边界各不相同，这里不假装它们一样：
//!
//! - 公众号只能推草稿，最终群发在后台人工完成，之后 `mark-published`；
//! - 小红书 / 视频号在 `--execute` 时真发，回执映射为中立 `PublishReceipt`；
//! - 抖音默认填表停在发布前，`--douyin-confirm-publish` 才点发布，但回执永远只到 `PackageReady`；
//! - B 站提交成功也只录 `PackageReady`，必须人工核实后再 `mark-published`；
//! - YouTube 走 `run_youtube_capture` 取回回执，车道自己决定是否 `Published`；
//! - 快手默认填表停在发布前（选择器来自第三方开源实现），`--kuaishou-confirm-publish` 才点发布，回执同样只到 `PackageReady`；
//!
//! 已发布拦截的唯一判据是统一台账里的 `Execution::Published`；`PackageReady`
//! 不算已发布，但批量重跑会跳过它以避免重复副作用（草稿推两遍、表单填两遍）。

use std::path::{Path, PathBuf};

use crate::app_publish_commands::{
    load_publish_ledger, package_article_slug, publish_ledger_gate, record_publish_execution,
    record_publish_receipt,
};
use crate::article::{article_slug, resolve_article_path};
use crate::bili::{BiliCommand, parse_bili_command, run_bili};
use crate::bundle::{ArticleStage, move_article_bundle};
use crate::cli::{Command, PublishAllArgs};
use crate::config::Config;
use crate::error::AppError;
use crate::protocol::flow_ledger::{self, FlowLedgerEntry, FlowState};
use crate::protocol::progress::{
    FlowKind, NdjsonSink, NullSink, ProgressCount, ProgressEvent, ProgressSink, StepPhase,
    summarize_timings,
};
use crate::publish_ledger::{self, Ledger, Platform, PlatformStatus};
use crate::publish_plan::{self, PlanAction, PlanEntry, PublishPlan};
use crate::receipt::{Execution, PublishReceipt, Skipped};
use crate::status::{add_status, status_report};
use crate::vkh_dedup::{DedupConfig, DedupDecision};
use crate::youtube::{YoutubeCommand, parse_youtube_command, run_youtube_capture};

fn platform_automation_failed(message: String) -> AppError {
    AppError::PlatformAutomationFailed { message }
}

/// 独立 `twitter-publish` 与 `publish-all` 的 X 车道共用：`--execute` 前读 `--article`
/// 的 frontmatter `ai_generated: true`，在文案高危词门禁与浏览器之前硬拒。
fn twitter_ai_declaration_gate(
    articles_dir: &Path,
    article: Option<&Path>,
) -> Result<(), AppError> {
    let Some(path) = article else {
        return Ok(());
    };
    if crate::article::article_ai_generated(&crate::article::resolve_article_path(
        articles_dir,
        path,
    )) {
        return Err(crate::app::build_failed(
            "twitter-publish",
            crate::article::ai_declaration_refusal("X（推特）"),
        ));
    }
    Ok(())
}

/// 独立 `twitter-publish` 与 `publish-all` 的 X 车道共用：`--execute` 前重扫将要发出的文字，
/// `high-risk` 命中归本地构建失败（未开浏览器），与其它平台同一口径。
fn twitter_copy_risk_gate(
    text: &Option<String>,
    text_file: &Option<PathBuf>,
) -> Result<(), AppError> {
    let Ok(resolved) = crate::twitter_publish::resolve_text(text, text_file) else {
        return Ok(());
    };
    let findings = crate::twitter_publish::scan_tweet_copy_risk(&resolved);
    match crate::twitter_publish::tweet_copy_risk_refusal(&findings) {
        Some(reason) => Err(crate::app::build_failed("twitter-publish", reason)),
        None => Ok(()),
    }
}

fn push_failed(message: String) -> AppError {
    AppError::PushFailed {
        message,
        ip_hint: None,
    }
}

/// `mark-published <article.md> [--platform <id>] [--url <url>]`。
///
/// 公众号保持历史行为：把 ready 包的剩余产物搬进 `Articles/published` 并写
/// status.jsonl，返回 `"<slug>: published"`。其它平台只记统一台账，不动 bundle。
pub(crate) fn run_mark_published(
    articles_dir: &Path,
    article: &Path,
    platform: Option<Platform>,
    url: Option<&str>,
) -> Result<String, AppError> {
    let platform = platform.unwrap_or(Platform::Wechat);
    let slug = article_slug(article)?;
    let detail = match url {
        Some(url) => format!("人工标记为已发布：{url}"),
        None => "人工标记为已发布".to_owned(),
    };
    if platform != Platform::Wechat {
        record_publish_execution(
            articles_dir,
            &slug,
            platform,
            Execution::Published,
            url.map(str::to_owned),
            detail,
        )?;
        return Ok(format!("{slug}: {} 已标记为已发布", platform.id()));
    }
    let article_path = resolve_article_path(articles_dir, article);
    if let Some(dir) = article_path.parent() {
        let _ = move_article_bundle(dir, &slug, ArticleStage::Published)?;
    }
    record_publish_execution(
        articles_dir,
        &slug,
        platform,
        Execution::Published,
        url.map(str::to_owned),
        detail,
    )?;
    add_status(articles_dir, &slug, "published", "published")
}

/// 独立 `bili submit --execute` / `bili images --execute`：带 `--article` 时过统一台账闸门并入账。
pub(crate) fn run_bili_command(
    articles_dir: &Path,
    command: &BiliCommand,
) -> Result<String, AppError> {
    let (article, execute) = match command {
        BiliCommand::Submit(plan) => (plan.article.as_deref(), plan.execute),
        BiliCommand::PostImages(plan) => (plan.article.as_deref(), plan.execute),
        _ => (None, false),
    };
    let slug = article.map(article_slug).transpose()?;
    if execute && let Some(slug) = &slug {
        publish_ledger_gate(articles_dir, slug, Platform::Bili)?;
    }
    let output = run_bili(command)?;
    if execute && let (Some(slug), Some(article)) = (&slug, article) {
        let receipt = bili_package_ready_receipt(&output, article);
        record_publish_receipt(articles_dir, slug, &receipt)?;
    }
    Ok(output)
}

/// 独立 `youtube upload --execute`：带 `--article` 时过统一台账闸门，并按回执入账。
pub(crate) fn run_youtube_command(
    articles_dir: &Path,
    command: &YoutubeCommand,
) -> Result<String, AppError> {
    let (article, execute) = match command {
        YoutubeCommand::Upload(plan) => (plan.article.as_deref(), plan.execute),
        _ => (None, false),
    };
    let slug = article.map(article_slug).transpose()?;
    if execute && let Some(slug) = &slug {
        publish_ledger_gate(articles_dir, slug, Platform::Youtube)?;
    }
    let (text, receipt) = run_youtube_capture(command)?;
    if let (Some(slug), Some(receipt)) = (&slug, &receipt) {
        record_publish_receipt(articles_dir, slug, receipt)?;
    }
    Ok(text)
}

/// 独立 `twitter-publish`：带 `--article` 时过统一台账闸门，并按回执入账。
///
/// 回执自己判断是否够 `Published`（点了按钮 + 截到推文 id + 字段回读一致），
/// 这里只负责闸门与记账，不替它抬档。
pub(crate) fn run_twitter_publish_command(
    articles_dir: &Path,
    command: &Command,
    json: bool,
) -> Result<String, AppError> {
    let Command::TwitterPublish {
        media,
        text,
        text_file,
        execute,
        probe,
        headed,
        article,
    } = command
    else {
        return Err(AppError::UnknownCommand("twitter-publish".to_owned()));
    };
    let slug = article.as_deref().map(article_slug).transpose()?;
    let ai_generated = article.as_deref().is_some_and(|path| {
        crate::article::article_ai_generated(&crate::article::resolve_article_path(
            articles_dir,
            path,
        ))
    });
    if *execute {
        twitter_ai_declaration_gate(articles_dir, article.as_deref())?;
        twitter_copy_risk_gate(text, text_file)?;
    }
    if *execute && let Some(slug) = &slug {
        publish_ledger_gate(articles_dir, slug, Platform::Twitter)?;
    }
    let opts = crate::twitter_publish::TwitterPublishOptions {
        media: media.clone(),
        text: text.clone(),
        text_file: text_file.clone(),
        execute: *execute,
        probe: *probe,
        headed: *headed,
        ai_generated,
    };
    let report =
        crate::twitter_publish::run_twitter_publish(&opts).map_err(platform_automation_failed)?;
    if let Some(slug) = &slug {
        record_publish_receipt(articles_dir, slug, &report.receipt)?;
    }
    if json {
        serde_json::to_string_pretty(&report).map_err(|e| AppError::Io {
            path: std::path::PathBuf::from("twitter-publish"),
            source: std::io::Error::other(e),
        })
    } else {
        Ok(report.render_text())
    }
}

/// 公众号 `ship`：先过已发布闸门，成功推草稿后记 `PackageReady`（不是已发布）。
pub(crate) fn ship_wechat_article(
    articles_dir: &Path,
    config_path: Option<&Path>,
    article: &Path,
    style: Option<&str>,
) -> Result<String, AppError> {
    let slug = article_slug(article)?;
    publish_ledger_gate(articles_dir, &slug, Platform::Wechat)?;
    let art_path = resolve_article_path(articles_dir, article);
    let output = crate::ship::ship_article(articles_dir, config_path, &art_path, style)?;
    record_wechat_package_ready(articles_dir, &slug, article)?;
    Ok(output)
}

/// 带 AI 润色的 `ship --ai`：入账与拦截口径与 `ship` 相同。
pub(crate) fn ship_wechat_article_ai(
    articles_dir: &Path,
    config_path: Option<&Path>,
    cfg: &Config,
    article: &Path,
    style: Option<&str>,
) -> Result<String, AppError> {
    let slug = article_slug(article)?;
    publish_ledger_gate(articles_dir, &slug, Platform::Wechat)?;
    let output =
        crate::ai_workflow::ship_ai_article(articles_dir, config_path, cfg, article, style)?;
    record_wechat_package_ready(articles_dir, &slug, article)?;
    Ok(output)
}

fn record_wechat_package_ready(
    articles_dir: &Path,
    slug: &str,
    article: &Path,
) -> Result<(), AppError> {
    record_publish_execution(
        articles_dir,
        slug,
        Platform::Wechat,
        Execution::PackageReady,
        None,
        format!(
            "微信草稿已推送/文章已 ship；去公众号后台发表后运行 moonpub mark-published {} --url <链接>",
            article.display()
        ),
    )
}

/// `publish-status`：跨平台只读矩阵，回答「这平台发了没有」。
pub(crate) fn run_publish_status(
    articles_dir: &Path,
    article: Option<&Path>,
    platforms: &[Platform],
    json: bool,
) -> Result<String, AppError> {
    let ledger = load_publish_ledger(articles_dir);
    let selected: Vec<Platform> = if platforms.is_empty() {
        Platform::ALL.to_vec()
    } else {
        platforms.to_vec()
    };
    let slugs = status_slugs(articles_dir, &ledger, article)?;
    let published_dir = articles_dir.join("Articles").join("published");
    let rows: Vec<ArticlePublishStatus> = slugs
        .iter()
        .map(|slug| status_row(&ledger, slug, &selected, &published_dir))
        .collect();
    if json {
        let path = publish_ledger::ledger_path(articles_dir);
        let payload = serde_json::json!({
            "schema": "publish-status/v1",
            "ledger": path.display().to_string(),
            "platforms": selected.iter().map(|p| p.id()).collect::<Vec<_>>(),
            "articles": rows,
        });
        return serde_json::to_string_pretty(&payload).map_err(|e| AppError::Io {
            path,
            source: std::io::Error::other(e),
        });
    }
    Ok(publish_status_text(articles_dir, &rows))
}

#[derive(Debug, Clone, serde::Serialize)]
struct ArticlePublishStatus {
    slug: String,
    platforms: Vec<PlatformStatus>,
}

fn status_slugs(
    articles_dir: &Path,
    ledger: &Ledger,
    article: Option<&Path>,
) -> Result<Vec<String>, AppError> {
    if let Some(article) = article {
        return Ok(vec![article_slug(article)?]);
    }
    let mut slugs = ledger.slugs();
    if let Ok(stages) = status_report(articles_dir) {
        for stage in stages {
            for file in stage.files {
                slugs.push(file.slug);
            }
        }
    }
    slugs.sort();
    slugs.dedup();
    Ok(slugs)
}

fn status_row(
    ledger: &Ledger,
    slug: &str,
    platforms: &[Platform],
    published_dir: &Path,
) -> ArticlePublishStatus {
    let statuses = platforms
        .iter()
        .map(|platform| {
            inferred_wechat_status(ledger, slug, *platform, published_dir)
                .unwrap_or_else(|| PlatformStatus::for_platform(ledger, slug, *platform))
        })
        .collect();
    ArticlePublishStatus {
        slug: slug.to_owned(),
        platforms: statuses,
    }
}

/// 老工作区可能只在 `Articles/published/<slug>.md` 里留下痕迹而统一台账为空：
/// 公众号的「已发布」以该目录为历史事实回退推断，并在 detail 里明说是推断。
fn inferred_wechat_status(
    ledger: &Ledger,
    slug: &str,
    platform: Platform,
    published_dir: &Path,
) -> Option<PlatformStatus> {
    if platform != Platform::Wechat || ledger.get(slug, platform).is_some() {
        return None;
    }
    if !published_dir.join(format!("{slug}.md")).exists() {
        return None;
    }
    Some(PlatformStatus {
        platform,
        label: platform.label(),
        state: "published",
        execution: Some(Execution::Published),
        url: None,
        detail: format!(
            "由 Articles/published/{slug}.md 目录推断（统一台账尚无记录；可运行 moonpub mark-published <article.md> 补录）"
        ),
        at: None,
        at_human: None,
    })
}

fn publish_status_text(articles_dir: &Path, rows: &[ArticlePublishStatus]) -> String {
    let mut lines = vec![format!(
        "发布台账：{}",
        publish_ledger::ledger_path(articles_dir).display()
    )];
    if rows.is_empty() {
        lines.push(
            "（还没有任何文章或发布记录：运行 moonpub publish-all <article.md> 查看各平台计划）"
                .to_owned(),
        );
        return lines.join("\n");
    }
    for row in rows {
        lines.push(String::new());
        lines.push(format!("== {} ==", row.slug));
        for status in &row.platforms {
            lines.push(status_line(status));
        }
    }
    lines.join("\n")
}

fn status_line(status: &PlatformStatus) -> String {
    let mut line = format!(
        "  {}（{}）：{}",
        status.label,
        status.platform.id(),
        status.state_text()
    );
    if let Some(at) = &status.at_human {
        line.push_str(&format!(" · {at}"));
    }
    if let Some(url) = &status.url {
        line.push_str(&format!(" · {url}"));
    }
    if !status.detail.is_empty() {
        line.push_str(&format!("\n    {}", status.detail));
    } else if status.state == "not_published" {
        line.push_str(&format!("\n    下一步：{}", status.platform.next_step()));
    }
    line
}

/// `publish-all`：先由 `publish_plan` 算出显式平台计划，再按计划跳过或执行。
/// 默认只出计划；`--explain` 只渲染计划，即使同时带 `--execute` 也不产生副作用。
pub(crate) fn run_publish_all(
    articles_dir: &Path,
    config_path: Option<&Path>,
    args: &PublishAllArgs,
    json: bool,
) -> Result<String, AppError> {
    let slug = article_slug(&args.article)?;
    let resolved = crate::publish_material::apply_material(args, &slug).map_err(|message| {
        AppError::BuildFailed {
            step: "package-all",
            message,
        }
    })?;
    let args = &resolved;
    let selected: Vec<Platform> = if args.platforms.is_empty() {
        Platform::ALL.to_vec()
    } else {
        args.platforms.clone()
    };
    let ledger = load_publish_ledger(articles_dir);
    let ignore_ledger = publish_ledger::ignore_ledger();
    let ledger_path = publish_ledger::ledger_path(articles_dir);
    let plan = publish_plan::plan_publish_all(
        &slug,
        &selected,
        &ledger,
        &ledger_path,
        ignore_ledger,
        args,
    );
    // vkh 查重闸门（vkh-dedup-gate 阶段 2）：只在 dry-run 语义下跑——
    // 计划模式与 --explain。真发布（--execute 且非 --explain）尚未接线，
    // 属阶段 3 需真机验证；这里不跑、不拦，也不宣称闸门已在真发布生效。
    let dedup = if args.execute && !args.explain {
        None
    } else {
        Some(dedup_for_article(articles_dir, &args.article))
    };
    if args.explain {
        return render_publish_plan(
            args,
            &plan,
            ignore_ledger,
            &ledger_path,
            dedup.as_ref(),
            json,
        );
    }
    // 可选 NDJSON 进度事件：默认 NullSink（零输出），既有的计划/执行输出逐字不变。
    let ndjson = args.progress.as_deref() == Some("ndjson");
    let mut sink = CollectingSink::new(publish_progress_sink(args)?);
    let total = plan.entries.len();
    let ctx = PublishAllCtx {
        articles_dir,
        config_path,
        slug: &slug,
        args,
    };
    let mut outcome = PublishAllOutcome {
        dedup,
        ..PublishAllOutcome::default()
    };
    for (index, entry) in plan.entries.iter().enumerate() {
        let progress = ProgressCount { done: index, total };
        handle_plan_entry(articles_dir, &ctx, entry, progress, &mut sink, &mut outcome);
    }
    // 只在显式开启 NDJSON 进度时追加一行分段耗时汇总；旁路 stderr，不碰台账/审计链。
    if let Some(line) = timing_summary_line(sink.events(), ndjson) {
        eprintln!("{line}");
    }
    finish_publish_all(articles_dir, args, &slug, &selected, outcome, json)
}

/// 没有实测耗时（如 plan-only 全是 skipped）时返回 None，避免打印误导性的「0ms」。
fn timing_summary_line(events: &[ProgressEvent], ndjson: bool) -> Option<String> {
    if !ndjson {
        return None;
    }
    let summary = summarize_timings(events);
    (!summary.steps.is_empty()).then(|| summary.format_compact())
}

/// 旁路收集进度事件，供结尾汇总分段耗时；不改变底层 sink 的输出契约。
struct CollectingSink {
    inner: Box<dyn ProgressSink>,
    events: Vec<ProgressEvent>,
}

impl CollectingSink {
    fn new(inner: Box<dyn ProgressSink>) -> Self {
        Self {
            inner,
            events: Vec::new(),
        }
    }

    fn events(&self) -> &[ProgressEvent] {
        &self.events
    }
}

impl ProgressSink for CollectingSink {
    fn emit(&mut self, event: &ProgressEvent) {
        self.inner.emit(event);
        self.events.push(event.clone());
    }
}

/// 处理计划里的一个平台条目：发对应进度事件、必要时执行并写流程台账。
fn handle_plan_entry(
    articles_dir: &Path,
    ctx: &PublishAllCtx<'_>,
    entry: &PlanEntry,
    progress: ProgressCount,
    sink: &mut dyn ProgressSink,
    outcome: &mut PublishAllOutcome,
) {
    let step = entry.platform.id();
    let slug = ctx.slug;
    match entry.action {
        PlanAction::Skip => {
            sink.emit(
                &ProgressEvent::new(FlowKind::Publish, slug, step, StepPhase::Skipped, progress)
                    .rule(entry.rule)
                    .detail(entry.reason.clone()),
            );
            outcome.receipts.push(skipped_receipt(
                entry.platform,
                entry.rule,
                entry.reason.clone(),
            ));
        }
        PlanAction::Execute if !ctx.args.execute => {
            sink.emit(
                &ProgressEvent::new(FlowKind::Publish, slug, step, StepPhase::Skipped, progress)
                    .rule("dry_run"),
            );
            outcome.receipts.push(dry_run_receipt(entry.platform));
        }
        PlanAction::Execute => {
            let started = std::time::Instant::now();
            sink.emit(&ProgressEvent::new(
                FlowKind::Publish,
                slug,
                step,
                StepPhase::Start,
                progress,
            ));
            let result = execute_platform(ctx, entry.platform);
            let elapsed_ms = started.elapsed().as_millis() as u64;
            match result {
                Ok(mut receipts) => {
                    let detail = receipts
                        .iter()
                        .map(|receipt| receipt.detail.clone())
                        .collect::<Vec<_>>()
                        .join("; ");
                    sink.emit(
                        &ProgressEvent::new(
                            FlowKind::Publish,
                            slug,
                            step,
                            StepPhase::Done,
                            progress,
                        )
                        .elapsed(elapsed_ms)
                        .detail(detail),
                    );
                    record_flow_entries(articles_dir, slug, entry.platform, &receipts);
                    outcome.receipts.append(&mut receipts);
                }
                Err(err) => {
                    sink.emit(
                        &ProgressEvent::new(
                            FlowKind::Publish,
                            slug,
                            step,
                            StepPhase::Failed,
                            progress,
                        )
                        .elapsed(elapsed_ms)
                        .detail(err.to_string()),
                    );
                    record_flow_failure(articles_dir, slug, entry.platform, &err);
                    outcome.failures.push(format!(
                        "{}（{}）：{err}",
                        entry.platform.label(),
                        entry.platform.id()
                    ));
                }
            }
        }
    }
}

fn publish_progress_sink(args: &PublishAllArgs) -> Result<Box<dyn ProgressSink>, AppError> {
    match args.progress.as_deref() {
        None => Ok(Box::new(NullSink::default())),
        Some("ndjson") => Ok(Box::new(NdjsonSink::new(std::io::stderr()))),
        Some(other) => Err(AppError::UnknownOption(format!(
            "--progress {other}（仅支持 ndjson）"
        ))),
    }
}

fn flow_state_of(execution: Execution) -> FlowState {
    match execution {
        Execution::Published => FlowState::Published,
        Execution::PackageReady => FlowState::PackageReady,
        Execution::Previewed => FlowState::Previewed,
    }
}

fn record_flow_entries(dir: &Path, slug: &str, platform: Platform, receipts: &[PublishReceipt]) {
    let path = flow_ledger::path(dir);
    let at = publish_ledger::unix_now();
    for receipt in receipts {
        let mut entry = FlowLedgerEntry::new(
            slug,
            FlowKind::Publish,
            platform.id(),
            platform.id(),
            flow_state_of(receipt.execution),
            at,
        );
        entry.detail = receipt.detail.clone();
        entry.next_step = platform.next_step().to_owned();
        let _ = flow_ledger::append(&path, &entry);
    }
}

fn record_flow_failure(dir: &Path, slug: &str, platform: Platform, err: &AppError) {
    let path = flow_ledger::path(dir);
    let at = publish_ledger::unix_now();
    let mut entry = FlowLedgerEntry::new(
        slug,
        FlowKind::Publish,
        platform.id(),
        platform.id(),
        FlowState::Failed,
        at,
    );
    entry.detail = err.to_string();
    let _ = flow_ledger::append(&path, &entry);
}

struct PublishAllCtx<'a> {
    articles_dir: &'a Path,
    config_path: Option<&'a Path>,
    slug: &'a str,
    args: &'a PublishAllArgs,
}

#[derive(Default)]
struct PublishAllOutcome {
    receipts: Vec<PublishReceipt>,
    failures: Vec<String>,
    /// dry-run 查重结论；真发布路径为 `None`（阶段 3 未接线，回执写 null）。
    dedup: Option<DedupDecision>,
}

/// 读文章并跑 vkh 查重；文章读不到时降级警告而不是让计划模式失败——
/// 计划本身不依赖正文，查重没查成必须明说，不能伪装 pass。
fn dedup_for_article(articles_dir: &Path, article: &Path) -> DedupDecision {
    let config = DedupConfig::from_env();
    let path = resolve_article_path(articles_dir, article);
    match std::fs::read_to_string(&path) {
        Ok(markdown) => crate::vkh_dedup::check_article(&config, &markdown),
        Err(e) => crate::vkh_dedup::degraded(
            &config,
            format!("文章读不到（{}：{e}），查重降级警告", path.display()),
        ),
    }
}

fn dry_run_receipt(platform: Platform) -> PublishReceipt {
    let reason = format!(
        "未带 --execute：只做计划，未打开浏览器也未发请求；下一步：{}",
        platform.next_step()
    );
    skipped_receipt(platform, "dry_run", reason)
}

fn render_publish_plan(
    args: &PublishAllArgs,
    plan: &PublishPlan,
    ignore_ledger: bool,
    ledger_path: &Path,
    dedup: Option<&DedupDecision>,
    json: bool,
) -> Result<String, AppError> {
    if json {
        let payload = serde_json::json!({
            "schema": "publish-plan/v1",
            "article": args.article.display().to_string(),
            "slug": plan.slug,
            "execute_requested": args.execute,
            "ignore_ledger": ignore_ledger,
            "vkh_dedup": dedup.map(DedupDecision::receipt_json),
            "entries": plan.entries,
        });
        return serde_json::to_string_pretty(&payload).map_err(|e| AppError::Io {
            path: ledger_path.to_path_buf(),
            source: std::io::Error::other(e),
        });
    }
    let mut text = publish_plan_text(
        &plan.slug,
        args.execute,
        &plan.entries,
        plan.execute_count(),
    );
    if let Some(dedup) = dedup {
        text.push_str(&format!("\n{}", dedup.report_line()));
        if dedup.is_blocked() {
            text.push_str("\n查重拦截：同源素材已处理过，dry-run 只报告、未发布；请复用已有成果或换素材，人工确认后再决定是否继续。");
        }
    }
    Ok(text)
}

fn publish_plan_text(
    slug: &str,
    execute_requested: bool,
    entries: &[PlanEntry],
    execute_count: usize,
) -> String {
    let mode = if execute_requested {
        "EXPLAIN（仅输出计划；即使带 --execute 也不执行）"
    } else {
        "EXPLAIN（仅输出计划，未发请求）"
    };
    let mut lines = vec![
        format!("publish-all 计划 · {slug} · {mode}"),
        format!(
            "共 {} 个平台：{execute_count} 个将执行，{} 个跳过",
            entries.len(),
            entries.len() - execute_count,
        ),
    ];
    for entry in entries {
        let verb = match entry.action {
            PlanAction::Execute => "执行",
            PlanAction::Skip => "跳过",
        };
        lines.push(format!(
            "  [{verb} · {}] {}（{}）：{}",
            entry.rule,
            entry.platform.label(),
            entry.platform.id(),
            entry.reason,
        ));
    }
    lines.join("\n")
}

fn skipped_receipt(platform: Platform, code: &'static str, reason: String) -> PublishReceipt {
    PublishReceipt {
        platform: platform.id(),
        execution: Execution::Previewed,
        url: None,
        skipped: Some(Skipped { code, reason }),
        detail: String::new(),
    }
}

fn execute_platform(
    ctx: &PublishAllCtx,
    platform: Platform,
) -> Result<Vec<PublishReceipt>, AppError> {
    match platform {
        Platform::Wechat => execute_wechat(ctx),
        Platform::Xhs => execute_xhs(ctx),
        Platform::Channels => execute_channels(ctx),
        Platform::Bili => execute_bili(ctx),
        Platform::Youtube => execute_youtube(ctx),
        Platform::Douyin => execute_douyin(ctx),
        Platform::Kuaishou => execute_kuaishou(ctx),
        Platform::Twitter => execute_twitter(ctx),
    }
}

fn execute_wechat(ctx: &PublishAllCtx) -> Result<Vec<PublishReceipt>, AppError> {
    let art_path = resolve_article_path(ctx.articles_dir, &ctx.args.article);
    crate::ship::ship_article(ctx.articles_dir, ctx.config_path, &art_path, None)?;
    let detail = format!(
        "微信 ship 完成（草稿推送/封面/渲染/导出见命令输出）；去公众号后台发表后运行 moonpub mark-published {} --url <链接>",
        ctx.args.article.display()
    );
    record_publish_execution(
        ctx.articles_dir,
        ctx.slug,
        Platform::Wechat,
        Execution::PackageReady,
        None,
        detail.clone(),
    )?;
    Ok(vec![PublishReceipt {
        platform: Platform::Wechat.id(),
        execution: Execution::PackageReady,
        url: None,
        skipped: None,
        detail,
    }])
}

fn execute_xhs(ctx: &PublishAllCtx) -> Result<Vec<PublishReceipt>, AppError> {
    if ctx.args.xhs_longform {
        return execute_xhs_longform(ctx);
    }
    let Some(package) = &ctx.args.xhs_package else {
        return Err(AppError::MissingValue("--xhs-package"));
    };
    let opts = crate::xhs::XhsPublishOptions {
        package: package.clone(),
        note: None,
        all: true,
        headed: ctx.args.headed,
        temporary_profile: ctx.args.temporary_profile,
        execute: true,
        probe: false,
    };
    let report = crate::xhs::run_xhs_publish(&opts).map_err(crate::app::map_xhs_publish_error)?;
    let mut receipts = Vec::new();
    for receipt in &report.receipts {
        let neutral = receipt.neutral();
        record_publish_receipt(ctx.articles_dir, ctx.slug, &neutral)?;
        receipts.push(neutral);
    }
    for skipped in &report.skipped {
        receipts.push(PublishReceipt {
            platform: Platform::Xhs.id(),
            execution: Execution::Previewed,
            url: None,
            skipped: Some(Skipped {
                code: skipped_code(&skipped.code),
                reason: format!("{}：{}", skipped.note, skipped.reason),
            }),
            detail: String::new(),
        });
    }
    if receipts.is_empty() {
        receipts.push(skipped_receipt(
            Platform::Xhs,
            "no_notes",
            "合规包里没有可发布的篇目".to_owned(),
        ));
    }
    Ok(receipts)
}

fn execute_xhs_longform(ctx: &PublishAllCtx) -> Result<Vec<PublishReceipt>, AppError> {
    let opts = crate::xhs_longform::XhsLongformOptions {
        article: resolve_article_path(ctx.articles_dir, &ctx.args.article),
        title: None,
        desc: None,
        tags: None,
        // publish-all 没有独立的 --ai：AI 声明由文章 frontmatter `ai_generated: true` 提供。
        ai_generated: false,
        execute: true,
        headed: ctx.args.headed,
        temporary_profile: ctx.args.temporary_profile,
    };
    let report =
        crate::xhs_longform::run_xhs_longform(&opts).map_err(crate::app::map_xhs_longform_error)?;
    match record_xhs_longform_report(ctx.articles_dir, &report)? {
        Some(receipt) => Ok(vec![receipt]),
        None => Ok(vec![skipped_receipt(
            Platform::Xhs,
            "no_receipt",
            "小红书长文没有返回回执".to_owned(),
        )]),
    }
}

fn skipped_code(code: &str) -> &'static str {
    match code {
        "already_published" => "already_published",
        "already_published_from_source" => "already_published_from_source",
        "daily_cap" => "daily_cap",
        "no_notes" => "no_notes",
        _ => "skipped",
    }
}

fn execute_channels_report(
    package: &Path,
    headed: bool,
    temporary_profile: bool,
) -> Result<crate::channels_publish::ChannelsExecuteReport, AppError> {
    let plan = crate::channels_publish::plan_from_package(package).map_err(push_failed)?;
    crate::channels_publish::run_channels_execute(plan, headed, temporary_profile)
        .map_err(push_failed)
}

fn execute_channels(ctx: &PublishAllCtx) -> Result<Vec<PublishReceipt>, AppError> {
    let Some(package) = &ctx.args.channels_package else {
        return Err(AppError::MissingValue("--channels-package"));
    };
    let report = execute_channels_report(package, ctx.args.headed, ctx.args.temporary_profile)?;
    record_publish_receipt(ctx.articles_dir, ctx.slug, &report.receipt)?;
    Ok(vec![report.receipt])
}

fn execute_douyin(ctx: &PublishAllCtx) -> Result<Vec<PublishReceipt>, AppError> {
    if ctx.args.douyin_article {
        return execute_douyin_article(ctx);
    }
    let Some(package) = &ctx.args.douyin_package else {
        return Err(AppError::MissingValue("--douyin-package"));
    };
    let report = crate::douyin_publish::run_douyin_publish(
        package,
        true,
        ctx.args.douyin_confirm_publish,
        false,
        ctx.args.headed,
    )
    .map_err(platform_automation_failed)?;
    let neutral = report.neutral();
    record_publish_receipt(ctx.articles_dir, ctx.slug, &neutral)?;
    Ok(vec![neutral])
}

fn execute_douyin_article(ctx: &PublishAllCtx) -> Result<Vec<PublishReceipt>, AppError> {
    let opts = crate::douyin_article::DouyinArticleOptions {
        article: resolve_article_path(ctx.articles_dir, &ctx.args.article),
        title: None,
        summary: None,
        tags: None,
        cover: None,
        head_image: None,
        music: None,
        execute: true,
        confirm_publish: ctx.args.douyin_confirm_publish,
        headed: ctx.args.headed,
    };
    let report = crate::douyin_article::run_douyin_article(&opts)
        .map_err(crate::app::map_douyin_article_error)?;
    let Some(receipt) = &report.receipt else {
        return Ok(vec![skipped_receipt(
            Platform::Douyin,
            "no_receipt",
            "抖音文章没有返回回执".to_owned(),
        )]);
    };
    let neutral = receipt.neutral();
    record_publish_receipt(ctx.articles_dir, &report.plan.slug, &neutral)?;
    Ok(vec![neutral])
}

fn execute_twitter(ctx: &PublishAllCtx) -> Result<Vec<PublishReceipt>, AppError> {
    if ctx.args.twitter_text.is_none() && ctx.args.twitter_text_file.is_none() {
        return Err(AppError::MissingValue(
            "--twitter-text / --twitter-text-file",
        ));
    }
    twitter_ai_declaration_gate(ctx.articles_dir, Some(&ctx.args.article))?;
    twitter_copy_risk_gate(&ctx.args.twitter_text, &ctx.args.twitter_text_file)?;
    let ai_generated = crate::article::article_ai_generated(&crate::article::resolve_article_path(
        ctx.articles_dir,
        &ctx.args.article,
    ));
    let opts = crate::twitter_publish::TwitterPublishOptions {
        media: ctx.args.twitter_media.clone(),
        text: ctx.args.twitter_text.clone(),
        text_file: ctx.args.twitter_text_file.clone(),
        execute: true,
        probe: false,
        headed: ctx.args.headed,
        ai_generated,
    };
    let report =
        crate::twitter_publish::run_twitter_publish(&opts).map_err(platform_automation_failed)?;
    record_publish_receipt(ctx.articles_dir, ctx.slug, &report.receipt)?;
    Ok(vec![report.receipt])
}

fn execute_kuaishou(ctx: &PublishAllCtx) -> Result<Vec<PublishReceipt>, AppError> {
    let Some(package) = &ctx.args.kuaishou_package else {
        return Err(AppError::MissingValue("--kuaishou-package"));
    };
    let report = crate::kuaishou_publish::run_kuaishou_publish(
        package,
        true,
        ctx.args.kuaishou_confirm_publish,
        false,
        ctx.args.headed,
        crate::kuaishou_publish::KuaishouSettings::default(),
    )
    .map_err(platform_automation_failed)?;
    let neutral = report.neutral();
    record_publish_receipt(ctx.articles_dir, ctx.slug, &neutral)?;
    Ok(vec![neutral])
}

fn bili_argv(ctx: &PublishAllCtx) -> Result<Vec<String>, String> {
    let args = ctx.args;
    if let Some(video) = &args.bili_video {
        let title = args
            .bili_title
            .clone()
            .unwrap_or_else(|| ctx.slug.to_owned());
        let mut argv = vec![
            "submit".to_owned(),
            "--file".to_owned(),
            video.display().to_string(),
            "--title".to_owned(),
            title,
        ];
        push_opt(&mut argv, "--desc", args.bili_desc.as_deref());
        push_opt(&mut argv, "--tag", args.bili_tag.as_deref());
        push_opt(&mut argv, "--tid", args.bili_tid.as_deref());
        if let Some(cover) = &args.bili_cover {
            argv.push("--cover".to_owned());
            argv.push(cover.display().to_string());
        }
        if args.execute {
            argv.push("--execute".to_owned());
        }
        return Ok(argv);
    }
    if let Some(package) = &args.bili_package {
        let loaded = crate::bili_package::load_package(package)?;
        if !loaded.images_contained() {
            return Err(format!(
                "B 站离线包 {} 的图片路径越出 assets/ 目录",
                package.display()
            ));
        }
        // AI 声明硬闸：只在真跑（`--execute`）时拒，排在广告法高危词之前。
        if args.execute && loaded.ai_declaration_required {
            return Err(
                "B 站离线包标记了 AI 生成内容（ai_declaration_required=true）：`bili images --execute` \
                 在传图之前拒，本工具不替 AI 生成内容自动传图发布；请人工在 B 站发布并勾选平台 AI 声明，\
                 或确认素材并非 AI 生成后重新打包（不要带 --ai）"
                    .to_owned(),
            );
        }
        // 广告法高危词硬闸：只在真跑（`--execute`）时拒，预演仍能看计划；
        // checks.json 记录与重扫 text.txt 的 high-risk 命中都在 loaded.copy_risk_high 里。
        if args.execute && !loaded.copy_risk_high.is_empty() {
            return Err(format!(
                "B 站离线包命中 {} 处广告法高危词（{}）：`bili images --execute` 在传图之前拒，\
                 请先改文案再重新打包（`package-all`）后重试。",
                loaded.copy_risk_high.len(),
                crate::bili::list_copy_risk_findings(&loaded.copy_risk_high)
            ));
        }
        let mut argv = vec!["images".to_owned(), "--text".to_owned(), loaded.text];
        for image in &loaded.images {
            argv.push("--image".to_owned());
            argv.push(image.display().to_string());
        }
        if args.execute {
            argv.push("--execute".to_owned());
        }
        return Ok(argv);
    }
    let Some(text) = &args.bili_text else {
        return Err("缺少 --bili-text（B 站图文动态必填正文）".to_owned());
    };
    if args.bili_images.is_empty() {
        return Err("缺少 --bili-image <file>...".to_owned());
    }
    let mut argv = vec!["images".to_owned(), "--text".to_owned(), text.clone()];
    for image in &args.bili_images {
        argv.push("--image".to_owned());
        argv.push(image.display().to_string());
    }
    if args.execute {
        argv.push("--execute".to_owned());
    }
    Ok(argv)
}

fn push_opt(argv: &mut Vec<String>, flag: &str, value: Option<&str>) {
    if let Some(value) = value {
        argv.push(flag.to_owned());
        argv.push(value.to_owned());
    }
}

fn bili_package_ready_receipt(output: &str, article: &Path) -> PublishReceipt {
    let url = output
        .lines()
        .find_map(|line| line.trim().strip_prefix("url: "))
        .map(str::to_owned);
    PublishReceipt {
        platform: Platform::Bili.id(),
        execution: Execution::PackageReady,
        url,
        skipped: None,
        detail: format!(
            "B 站提交完成（核实前不记为已发布）；请人工核实后运行 moonpub mark-published {} --platform bili --url <链接>",
            article.display()
        ),
    }
}

fn execute_bili(ctx: &PublishAllCtx) -> Result<Vec<PublishReceipt>, AppError> {
    let argv = bili_argv(ctx).map_err(AppError::MissingValueString)?;
    let command = parse_bili_command(&argv)?;
    let output = run_bili(&command)?;
    let receipt = bili_package_ready_receipt(&output, &ctx.args.article);
    record_publish_receipt(ctx.articles_dir, ctx.slug, &receipt)?;
    Ok(vec![receipt])
}

fn youtube_argv(ctx: &PublishAllCtx) -> Vec<String> {
    let args = ctx.args;
    let mut argv = vec!["upload".to_owned()];
    if let Some(video) = &args.youtube_video {
        argv.push(video.display().to_string());
    }
    push_opt(&mut argv, "--title", args.youtube_title.as_deref());
    push_opt(&mut argv, "--desc", args.youtube_desc.as_deref());
    push_opt(&mut argv, "--privacy", args.youtube_privacy.as_deref());
    let article = crate::article::resolve_article_path(ctx.articles_dir, &ctx.args.article);
    push_opt(&mut argv, "--article", Some(&article.display().to_string()));
    if args.execute {
        argv.push("--execute".to_owned());
    }
    argv
}

fn execute_youtube(ctx: &PublishAllCtx) -> Result<Vec<PublishReceipt>, AppError> {
    let command = parse_youtube_command(&youtube_argv(ctx))?;
    let (text, receipt) = run_youtube_capture(&command)?;
    let Some(receipt) = receipt else {
        return Ok(vec![skipped_receipt(
            Platform::Youtube,
            "dry_run",
            format!(
                "youtube 未产生发布回执（未真正上传）{}",
                text.lines()
                    .next()
                    .map(|line| format!("：{line}"))
                    .unwrap_or_default()
            ),
        )]);
    };
    record_publish_receipt(ctx.articles_dir, ctx.slug, &receipt)?;
    Ok(vec![receipt])
}

fn finish_publish_all(
    articles_dir: &Path,
    args: &PublishAllArgs,
    slug: &str,
    selected: &[Platform],
    outcome: PublishAllOutcome,
    json: bool,
) -> Result<String, AppError> {
    if !outcome.failures.is_empty() {
        return Err(AppError::PlatformAutomationFailed {
            message: format!(
                "publish-all 有 {} 个平台失败（成功项已写入台账）：\n  - {}",
                outcome.failures.len(),
                outcome.failures.join("\n  - ")
            ),
        });
    }
    let ledger = load_publish_ledger(articles_dir);
    let states: Vec<PlatformStatus> = selected
        .iter()
        .map(|platform| PlatformStatus::for_platform(&ledger, slug, *platform))
        .collect();
    if json {
        let path = publish_ledger::ledger_path(articles_dir);
        let results: Vec<serde_json::Value> = outcome
            .receipts
            .iter()
            .map(crate::receipt::sealed_receipt_value)
            .collect();
        let payload = serde_json::json!({
            "schema": "publish-all/v1",
            "article": args.article.display().to_string(),
            "slug": slug,
            "execute": args.execute,
            "vkh_dedup": outcome.dedup.as_ref().map(DedupDecision::receipt_json),
            "results": results,
            "states": states,
        });
        return serde_json::to_string_pretty(&payload).map_err(|e| AppError::Io {
            path,
            source: std::io::Error::other(e),
        });
    }
    Ok(publish_all_text(
        slug,
        args.execute,
        &outcome.receipts,
        &states,
        outcome.dedup.as_ref(),
    ))
}

fn publish_all_text(
    slug: &str,
    execute: bool,
    receipts: &[PublishReceipt],
    states: &[PlatformStatus],
    dedup: Option<&DedupDecision>,
) -> String {
    let mode = if execute {
        "EXECUTE（真发）"
    } else {
        "PLAN（仅计划，未发请求）"
    };
    let mut lines = vec![format!("publish-all · {slug} · {mode}")];
    if let Some(dedup) = dedup {
        lines.push(dedup.report_line());
        if dedup.is_blocked() {
            lines.push(
                "查重拦截：同源素材已处理过，dry-run 只报告、未发布；请复用已有成果或换素材，人工确认后再决定是否继续。"
                    .to_owned(),
            );
        }
    }
    for receipt in receipts {
        lines.push(receipt_line(receipt));
    }
    lines.push(String::new());
    lines.push("当前台账状态：".to_owned());
    for status in states {
        lines.push(format!(
            "  {}（{}）：{}",
            status.label,
            status.platform.id(),
            status.state_text()
        ));
    }
    lines.join("\n")
}

fn receipt_line(receipt: &PublishReceipt) -> String {
    let label = Platform::from_receipt_id(receipt.platform)
        .map(Platform::label)
        .unwrap_or(receipt.platform);
    match &receipt.skipped {
        Some(skipped) => format!("  [跳过 · {}] {label}：{}", skipped.code, skipped.reason),
        None => {
            let state = match receipt.execution {
                Execution::Published => "已发布",
                Execution::PackageReady => "待人工/待核实",
                Execution::Previewed => "仅预演",
            };
            let url = receipt
                .url
                .as_deref()
                .map(|url| format!(" {url}"))
                .unwrap_or_default();
            format!("  [{state}] {label}：{}{url}", receipt.detail)
        }
    }
}

fn run_xhs_probe_output(
    package: &Path,
    opts: &crate::xhs::XhsPublishOptions,
    json: bool,
) -> Result<String, AppError> {
    let report = crate::xhs::run_xhs_probe(opts).map_err(platform_automation_failed)?;
    if json {
        serde_json::to_string_pretty(&report).map_err(|e| AppError::Io {
            path: package.to_path_buf(),
            source: std::io::Error::other(e),
        })
    } else {
        Ok(crate::app::xhs_probe_text(&report))
    }
}

/// 独立 `xhs-publish` 命令：包模式执行完把每篇中立回执记进统一台账；
/// `--execute` 且 slug 已知时先过已发布闸门。
pub(crate) fn run_xhs_publish_command(
    articles_dir: &Path,
    command: &Command,
    json: bool,
) -> Result<String, AppError> {
    let Command::XhsPublish {
        package,
        article,
        note,
        all,
        headed,
        temporary_profile,
        execute,
        probe,
    } = command
    else {
        return Err(AppError::UnknownCommand("xhs-publish".to_owned()));
    };
    let opts = crate::xhs::XhsPublishOptions {
        package: package.clone(),
        note: note.clone(),
        all: *all,
        headed: *headed,
        temporary_profile: *temporary_profile,
        execute: *execute,
        probe: *probe,
    };
    if *probe {
        return run_xhs_probe_output(package, &opts, json);
    }
    let slug = package_article_slug(package, article.as_deref())?;
    if *execute && let Some(slug) = &slug {
        publish_ledger_gate(articles_dir, slug, Platform::Xhs)?;
    }
    let report = crate::xhs::run_xhs_publish(&opts).map_err(crate::app::map_xhs_publish_error)?;
    if let Some(slug) = &slug {
        for receipt in &report.receipts {
            record_publish_receipt(articles_dir, slug, &receipt.neutral())?;
        }
    }
    if json {
        serde_json::to_string_pretty(&report).map_err(|e| AppError::Io {
            path: package.clone(),
            source: std::io::Error::other(e),
        })
    } else {
        Ok(crate::app::xhs_report_text(&report))
    }
}

/// 独立 `channels-publish <dir> --execute`：统一台账入账 + 闸门。
pub(crate) fn run_channels_publish_execute_command(
    articles_dir: &Path,
    command: &Command,
    json: bool,
) -> Result<String, AppError> {
    let Command::ChannelsPublishExecute {
        package,
        article,
        headed,
        temporary_profile,
    } = command
    else {
        return Err(AppError::UnknownCommand(
            "channels-publish --execute".to_owned(),
        ));
    };
    let slug = package_article_slug(package, article.as_deref())?;
    if let Some(slug) = &slug {
        publish_ledger_gate(articles_dir, slug, Platform::Channels)?;
    }
    let report = execute_channels_report(package, *headed, *temporary_profile)?;
    if let Some(slug) = &slug {
        record_publish_receipt(articles_dir, slug, &report.receipt)?;
    }
    Ok(if json {
        crate::channels_publish::channels_execute_json(&report)
    } else {
        crate::channels_publish::channels_execute_text(&report)
    })
}

/// 独立 `douyin-publish`：统一台账入账 + `--execute` 前闸门。
pub(crate) fn run_douyin_publish_command(
    articles_dir: &Path,
    command: &Command,
    json: bool,
) -> Result<String, AppError> {
    let Command::DouyinPublish {
        package,
        article,
        execute,
        confirm_publish,
        probe,
        headed,
    } = command
    else {
        return Err(AppError::UnknownCommand("douyin-publish".to_owned()));
    };
    let slug = package_article_slug(package, article.as_deref())?;
    if *execute && let Some(slug) = &slug {
        publish_ledger_gate(articles_dir, slug, Platform::Douyin)?;
    }
    let report = crate::douyin_publish::run_douyin_publish(
        package,
        *execute,
        *confirm_publish,
        *probe,
        *headed,
    )
    .map_err(platform_automation_failed)?;
    let neutral = report.neutral();
    if let Some(slug) = &slug {
        record_publish_receipt(articles_dir, slug, &neutral)?;
    }
    if json {
        serde_json::to_string_pretty(&neutral).map_err(|e| AppError::Io {
            path: package.clone(),
            source: std::io::Error::other(e),
        })
    } else {
        let mut out = format!(
            "抖音填表：{}\n模式：{}\n{}\n",
            report.plan.title, report.mode, neutral.detail,
        );
        if let Some(warning) =
            crate::douyin_publish::ai_declaration_warning(report.plan.ai_declaration_required)
        {
            out.push_str(&format!("警告：{warning}\n"));
        }
        out.push_str(
            "\n提示：本命令默认停在发布前。真机首次使用先加 --probe 做只读诊断；最后一下「发布」由你本人点。",
        );
        Ok(out)
    }
}

/// 独立 `kuaishou-publish`：统一台账入账 + `--execute` 前闸门。
pub(crate) fn run_kuaishou_publish_command(
    articles_dir: &Path,
    command: &Command,
    json: bool,
) -> Result<String, AppError> {
    let Command::KuaishouPublish {
        package,
        article,
        execute,
        confirm_publish,
        probe,
        headed,
        music,
        hotspot,
        declare,
    } = command
    else {
        return Err(AppError::UnknownCommand("kuaishou-publish".to_owned()));
    };
    let slug = package_article_slug(package, article.as_deref())?;
    if *execute && let Some(slug) = &slug {
        publish_ledger_gate(articles_dir, slug, Platform::Kuaishou)?;
    }
    let settings = crate::kuaishou_publish::KuaishouSettings {
        music: music.clone(),
        hotspot: hotspot.clone(),
        declare: declare.clone(),
    };
    let report = crate::kuaishou_publish::run_kuaishou_publish(
        package,
        *execute,
        *confirm_publish,
        *probe,
        *headed,
        settings,
    )
    .map_err(platform_automation_failed)?;
    let neutral = report.neutral();
    if let Some(slug) = &slug {
        record_publish_receipt(articles_dir, slug, &neutral)?;
    }
    if json {
        serde_json::to_string_pretty(&neutral).map_err(|e| AppError::Io {
            path: package.clone(),
            source: std::io::Error::other(e),
        })
    } else {
        let tip = if *confirm_publish {
            "提示：已带 --confirm-publish，填表核对后会由程序点一次「发布」；首次使用建议先加 --probe 做只读诊断（选择器来自第三方开源实现，首次请先核对）。"
        } else {
            "提示：本命令默认停在发布前。真机首次使用先加 --probe 做只读诊断（选择器来自第三方开源实现，首次请先核对）；最后一下「发布」由你本人点。"
        };
        let mut out = format!(
            "快手填表：{}\n模式：{}\n{}\n",
            report.plan.title, report.mode, neutral.detail,
        );
        if let Some(warning) =
            crate::kuaishou_publish::ai_declaration_warning(report.plan.ai_declaration_required)
        {
            out.push_str(&format!("警告：{warning}\n"));
        }
        if let Some(summary) = report.plan.settings.summary() {
            out.push_str(&format!("设置：{summary}\n"));
        }
        out.push_str(&format!("\n{tip}"));
        Ok(out)
    }
}

/// 独立 `xhs-analyze`：只读账号诊断，输出 JSON 或人类可读报告。
pub(crate) fn run_xhs_analyze_command(command: &Command, json: bool) -> Result<String, AppError> {
    let Command::XhsAnalyze {
        limit,
        headed,
        temporary_profile,
    } = command
    else {
        return Err(AppError::UnknownCommand("xhs-analyze".to_owned()));
    };
    let opts = crate::xhs_analyze::AnalyzeOptions {
        limit: *limit,
        headed: *headed,
        temporary_profile: *temporary_profile,
    };
    let report = crate::xhs_analyze::run_xhs_analyze(&opts).map_err(platform_automation_failed)?;
    if json {
        serde_json::to_string_pretty(&report).map_err(|e| AppError::Io {
            path: std::path::PathBuf::from(crate::xhs_analyze::NOTE_MANAGER_URL),
            source: std::io::Error::other(e),
        })
    } else {
        Ok(crate::xhs_analyze::report_text(&report))
    }
}

/// 独立 `xhs-keywords`：读公开搜索下拉词，输出 JSON 或人类可读报告。
pub(crate) fn run_xhs_keywords_command(command: &Command, json: bool) -> Result<String, AppError> {
    let Command::XhsKeywords {
        seed,
        depth,
        headless,
    } = command
    else {
        return Err(AppError::UnknownCommand("xhs-keywords".to_owned()));
    };
    let opts = crate::xhs_keywords::KeywordsOptions {
        seed: seed.clone(),
        depth: *depth,
        headless: *headless,
        // --json 时不往 stdout 打进度，否则结构化输出会被污染。
        quiet: json,
    };
    let report =
        crate::xhs_keywords::run_xhs_keywords(&opts).map_err(platform_automation_failed)?;
    if json {
        serde_json::to_string_pretty(&report).map_err(|e| AppError::Io {
            path: std::path::PathBuf::from(crate::xhs_keywords::EXPLORE_URL),
            source: std::io::Error::other(e),
        })
    } else {
        Ok(crate::xhs_keywords::report_text(&report))
    }
}

/// 独立 `xhs-skill-upload`：本地校验/打包 + 可选浏览器上传发布。
///
/// 不接统一发布台账：台账按文章 slug 记账，Skill 上传没有文章概念（同
/// `xhs-analyze` / `xhs-keywords` 的先例）；写操作默认预演，`--execute` 才碰平台。
pub(crate) fn run_xhs_skill_upload_command(
    command: &Command,
    json: bool,
) -> Result<String, AppError> {
    let Command::XhsSkillUpload {
        source,
        name,
        skill_id,
        intro,
        details,
        details_file,
        version,
        tags,
        execute,
        headed,
        temporary_profile,
    } = command
    else {
        return Err(AppError::UnknownCommand("xhs-skill-upload".to_owned()));
    };
    let opts = crate::xhs_skill::SkillUploadOptions {
        source: source.clone(),
        name: name.clone(),
        skill_id: skill_id.clone(),
        intro: intro.clone(),
        details: details.clone(),
        details_file: details_file.clone(),
        version: version.clone(),
        tags: tags.clone(),
        execute: *execute,
        headed: *headed,
        temporary_profile: *temporary_profile,
        quiet: json,
    };
    let report =
        crate::xhs_skill::run_xhs_skill_upload(&opts).map_err(map_xhs_skill_upload_error)?;
    if json {
        serde_json::to_string_pretty(&report).map_err(|e| AppError::Io {
            path: source.clone(),
            source: std::io::Error::other(e),
        })
    } else {
        Ok(crate::xhs_skill::report_text(&report))
    }
}

/// RedSkill 上传失败按阶段归因：打开浏览器之前的校验/打包失败是本地构建问题，
/// 浏览器阶段才是自动化失败（与 `xhs-publish` 同一口径）。
fn map_xhs_skill_upload_error(stage: crate::xhs_skill::SkillUploadError) -> AppError {
    match stage {
        crate::xhs_skill::SkillUploadError::Browser(message) => {
            AppError::XhsSkillUploadFailed { message }
        }
        crate::xhs_skill::SkillUploadError::Preflight(message) => AppError::BuildFailed {
            step: "xhs-skill-upload",
            message,
        },
    }
}

/// 把 `xhs-longform` 的浏览器回执写入统一台账；已发布时保留旧链接并把长文链接写进 detail。
///
/// 独立 `xhs-longform` 与 `publish-all --xhs-longform` 共用这一份入账逻辑；
/// 返回 `None` 表示报告里没有回执（调用方自行决定如何提示）。
fn record_xhs_longform_report(
    articles_dir: &Path,
    report: &crate::xhs_longform::XhsLongformReport,
) -> Result<Option<PublishReceipt>, AppError> {
    let Some(receipt) = &report.receipt else {
        return Ok(None);
    };
    if !receipt.published {
        let neutral = receipt.neutral();
        record_publish_receipt(articles_dir, &report.plan.slug, &neutral)?;
        return Ok(Some(neutral));
    }
    let slug = &report.plan.slug;
    let old = load_publish_ledger(articles_dir)
        .get(slug, Platform::Xhs)
        .and_then(|record| record.url.clone());
    let new_url = (!receipt.url_after.is_empty()).then(|| receipt.url_after.clone());
    let kept_old = old.is_some() && new_url.is_some() && old != new_url;
    let url = old.or(new_url);
    let mut detail = format!("长文《{}》已发布", receipt.title);
    if !receipt.url_after.is_empty() {
        detail.push_str(&format!("：{}", receipt.url_after));
    }
    if kept_old {
        detail.push_str("（统一台账保留此前的小红书链接，长文链接见本行）");
    }
    record_publish_execution(
        articles_dir,
        slug,
        Platform::Xhs,
        Execution::Published,
        url.clone(),
        detail.clone(),
    )?;
    Ok(Some(PublishReceipt {
        platform: Platform::Xhs.id(),
        execution: Execution::Published,
        url,
        skipped: None,
        detail,
    }))
}

/// 独立 `xhs-longform`：把一篇 Markdown 文章导入小红书「写长文 → 从文件导入」并发布。
///
/// 统一发布台账只记 `Published`：成功后保留该文章在小红书已有的旧链接（例如先发过
/// 的短图文），新长文链接写进 detail；未确认时按中立回执记低档，不覆盖已发布记录。
pub(crate) fn run_xhs_longform_command(
    articles_dir: &Path,
    command: &Command,
    json: bool,
) -> Result<String, AppError> {
    let Command::XhsLongform {
        article,
        title,
        desc,
        tags,
        ai_generated,
        execute,
        headed,
        temporary_profile,
    } = command
    else {
        return Err(AppError::UnknownCommand("xhs-longform".to_owned()));
    };
    let opts = crate::xhs_longform::XhsLongformOptions {
        article: resolve_article_path(articles_dir, article),
        title: title.clone(),
        desc: desc.clone(),
        tags: tags.clone(),
        ai_generated: *ai_generated,
        execute: *execute,
        headed: *headed,
        temporary_profile: *temporary_profile,
    };
    let report =
        crate::xhs_longform::run_xhs_longform(&opts).map_err(crate::app::map_xhs_longform_error)?;
    let _ = record_xhs_longform_report(articles_dir, &report)?;
    if json {
        serde_json::to_string_pretty(&report).map_err(|e| AppError::Io {
            path: opts.article,
            source: std::io::Error::other(e),
        })
    } else {
        Ok(crate::xhs_longform::report_text(&report))
    }
}

/// 独立 `douyin-article`：把一篇 Markdown 文章填进抖音创作中心「文章」编辑器。
///
/// 回执按抖音通道红线最高只记 `PackageReady`（永不声称 `Published`）；
/// 该 slug 的抖音台账若已是 `published`，`record_publish_receipt` 只升不降，不会降级。
pub(crate) fn run_douyin_article_command(
    articles_dir: &Path,
    command: &Command,
    json: bool,
) -> Result<String, AppError> {
    let Command::DouyinArticle {
        article,
        title,
        summary,
        tags,
        cover,
        head_image,
        music,
        execute,
        confirm_publish,
        headed,
    } = command
    else {
        return Err(AppError::UnknownCommand("douyin-article".to_owned()));
    };
    let opts = crate::douyin_article::DouyinArticleOptions {
        article: resolve_article_path(articles_dir, article),
        title: title.clone(),
        summary: summary.clone(),
        tags: tags.clone(),
        cover: cover
            .as_deref()
            .map(|p| resolve_article_path(articles_dir, p)),
        head_image: head_image
            .as_deref()
            .map(|p| resolve_article_path(articles_dir, p)),
        music: music.clone(),
        execute: *execute,
        confirm_publish: *confirm_publish,
        headed: *headed,
    };
    let report = crate::douyin_article::run_douyin_article(&opts)
        .map_err(crate::app::map_douyin_article_error)?;
    if let Some(receipt) = &report.receipt {
        record_publish_receipt(articles_dir, &report.plan.slug, &receipt.neutral())?;
    }
    if json {
        serde_json::to_string_pretty(&report).map_err(|e| AppError::Io {
            path: opts.article,
            source: std::io::Error::other(e),
        })
    } else {
        Ok(crate::douyin_article::report_text(&report))
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{
        PublishAllCtx, execute_platform, parse_bili_command, parse_youtube_command,
        publish_ledger_gate, record_wechat_package_ready, run_bili_command,
        run_douyin_publish_command, run_kuaishou_publish_command, run_mark_published,
        run_publish_all, run_publish_status, run_twitter_publish_command, run_xhs_longform_command,
        run_xhs_skill_upload_command, run_youtube_command, ship_wechat_article,
        ship_wechat_article_ai, timing_summary_line,
    };
    use crate::app_publish_commands::record_publish_execution;
    use crate::cli::{Command, PublishAllArgs};
    use crate::error::AppError;
    use crate::protocol::progress::{FlowKind, ProgressCount, ProgressEvent, StepPhase};
    use crate::publish_ledger::{Ledger, Platform, ledger_path};
    use crate::receipt::Execution;

    fn record(
        articles: &Path,
        slug: &str,
        platform: Platform,
        execution: Execution,
        url: Option<&str>,
    ) {
        record_publish_execution(
            articles,
            slug,
            platform,
            execution,
            url.map(str::to_owned),
            "test".to_owned(),
        )
        .unwrap();
    }

    fn publish_args(article: &str) -> PublishAllArgs {
        PublishAllArgs {
            article: PathBuf::from(article),
            platforms: Vec::new(),
            execute: false,
            explain: false,
            progress: None,
            headed: false,
            temporary_profile: false,
            material: None,
            xhs_package: None,
            xhs_longform: false,
            channels_package: None,
            douyin_package: None,
            douyin_article: false,
            douyin_confirm_publish: false,
            kuaishou_package: None,
            kuaishou_confirm_publish: false,
            bili_package: None,
            bili_video: None,
            bili_images: Vec::new(),
            bili_text: None,
            bili_title: None,
            bili_desc: None,
            bili_tag: None,
            bili_tid: None,
            bili_cover: None,
            youtube_video: None,
            youtube_title: None,
            youtube_desc: None,
            youtube_privacy: None,
            twitter_media: Vec::new(),
            twitter_text: None,
            twitter_text_file: None,
        }
    }

    #[test]
    fn publish_status_matrix_reports_ledger_states_and_inferred_wechat_directory() {
        let dir = tempfile::tempdir().unwrap();
        let articles = dir.path();
        record(
            articles,
            "demo",
            Platform::Xhs,
            Execution::Published,
            Some("https://x/1"),
        );
        record(
            articles,
            "demo",
            Platform::Wechat,
            Execution::PackageReady,
            None,
        );
        let published_dir = articles.join("Articles").join("published");
        std::fs::create_dir_all(&published_dir).unwrap();
        std::fs::write(published_dir.join("legacy.md"), "# legacy\n").unwrap();

        let json = run_publish_status(
            articles,
            Some(Path::new("demo.md")),
            &[Platform::Xhs, Platform::Wechat, Platform::Bili],
            true,
        )
        .unwrap();
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["schema"], "publish-status/v1");
        assert!(
            value["ledger"]
                .as_str()
                .unwrap()
                .ends_with("publish-ledger.json")
        );
        assert_eq!(
            value["platforms"],
            serde_json::json!(["xhs", "wechat", "bili"])
        );
        let rows = value["articles"].as_array().unwrap();
        assert_eq!(rows.len(), 1);
        let statuses = rows[0]["platforms"].as_array().unwrap();
        assert_eq!(statuses[0]["state"], "published");
        assert_eq!(statuses[0]["url"], "https://x/1");
        assert_eq!(statuses[1]["state"], "package_ready");
        assert_eq!(statuses[2]["state"], "not_published");

        let legacy = run_publish_status(
            articles,
            Some(Path::new("legacy.md")),
            &[Platform::Wechat, Platform::Xhs],
            false,
        )
        .unwrap();
        assert!(legacy.contains("Articles/published/legacy.md"), "{legacy}");
        assert!(legacy.contains("公众号（wechat）：已发布"), "{legacy}");
        assert!(legacy.contains("小红书（xhs）：未发布"), "{legacy}");
        assert!(legacy.contains("下一步："), "{legacy}");
    }

    #[test]
    fn publish_all_explain_json_reports_rules_and_never_executes() {
        let dir = tempfile::tempdir().unwrap();
        let articles = dir.path();
        record(
            articles,
            "demo",
            Platform::Wechat,
            Execution::Published,
            Some("https://mp/1"),
        );
        record(
            articles,
            "demo",
            Platform::Douyin,
            Execution::PackageReady,
            None,
        );
        let mut args = publish_args("demo.md");
        args.explain = true;
        args.execute = true;
        args.platforms = vec![Platform::Wechat, Platform::Douyin, Platform::Xhs];
        args.xhs_package = Some(PathBuf::from("missing-dir-never-touched"));
        let before = std::fs::read_to_string(ledger_path(articles)).unwrap();

        let json = run_publish_all(articles, None, &args, true).unwrap();
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["schema"], "publish-plan/v1");
        assert_eq!(value["article"], "demo.md");
        assert_eq!(value["slug"], "demo");
        assert_eq!(value["execute_requested"], true);
        assert_eq!(value["ignore_ledger"], false);
        // vkh 查重闸门进 dry-run 回执（阶段 2）；文章文件不存在时
        // 必须 degraded 警告，不许伪装 pass。
        assert_eq!(value["vkh_dedup"]["schema"], "vkh-dedup-gate/v1");
        assert_eq!(value["vkh_dedup"]["status"], "degraded");
        let entries = value["entries"].as_array().unwrap();
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0]["platform"], "wechat");
        assert_eq!(entries[0]["action"], "skip");
        assert_eq!(entries[0]["rule"], "already_published");
        assert_eq!(entries[1]["platform"], "douyin");
        assert_eq!(entries[1]["action"], "skip");
        assert_eq!(entries[1]["rule"], "already_package_ready");
        assert_eq!(entries[2]["platform"], "xhs");
        assert_eq!(entries[2]["action"], "execute");
        assert_eq!(entries[2]["rule"], "inputs_ready");
        assert!(
            entries[2]["reason"]
                .as_str()
                .unwrap()
                .contains("missing-dir-never-touched")
        );

        // --explain 即使带 --execute 也不能碰包目录（真执行会因包不存在报错）或改台账。
        assert_eq!(
            std::fs::read_to_string(ledger_path(articles)).unwrap(),
            before
        );
    }

    #[test]
    fn publish_all_explain_text_lists_actions_rules_and_counts() {
        let dir = tempfile::tempdir().unwrap();
        let mut args = publish_args("fresh.md");
        args.explain = true;
        args.platforms = vec![Platform::Wechat, Platform::Xhs];
        args.xhs_package = Some(PathBuf::from("pkg"));
        let text = run_publish_all(dir.path(), None, &args, false).unwrap();
        assert!(text.contains("publish-all 计划 · fresh"), "{text}");
        assert!(text.contains("EXPLAIN（仅输出计划，未发请求）"), "{text}");
        assert!(text.contains("共 2 个平台：2 个将执行，0 个跳过"), "{text}");
        assert!(
            text.contains("[执行 · inputs_ready] 微信公众号（wechat）"),
            "{text}"
        );
        assert!(
            text.contains("[执行 · inputs_ready] 小红书（xhs）"),
            "{text}"
        );

        args.execute = true;
        let text = run_publish_all(dir.path(), None, &args, false).unwrap();
        assert!(
            text.contains("EXPLAIN（仅输出计划；即使带 --execute 也不执行）"),
            "{text}"
        );
    }

    #[test]
    fn publish_all_plan_skips_published_package_ready_manual_and_missing_input() {
        let dir = tempfile::tempdir().unwrap();
        let articles = dir.path();
        record(
            articles,
            "demo",
            Platform::Wechat,
            Execution::Published,
            Some("https://mp/1"),
        );
        record(
            articles,
            "demo",
            Platform::Douyin,
            Execution::PackageReady,
            None,
        );

        let json = run_publish_all(articles, None, &publish_args("demo.md"), true).unwrap();
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["schema"], "publish-all/v1");
        assert_eq!(value["execute"], false);
        let results = value["results"].as_array().unwrap();
        let code = |platform: &str| {
            results
                .iter()
                .find(|row| row["platform"] == platform)
                .unwrap()["skipped"]["code"]
                .as_str()
                .unwrap()
                .to_owned()
        };
        assert_eq!(code("wechat"), "already_published");
        assert_eq!(code("douyin"), "already_package_ready");
        assert_eq!(code("xhs"), "missing_input");
        assert_eq!(code("wechat-channels"), "missing_input");
        assert_eq!(code("bili"), "missing_input");
        assert_eq!(code("youtube"), "missing_input");
        assert_eq!(code("kuaishou"), "missing_input");
        // 每条结果都带封签与诚实三栏（旧字段名与值不变，只追加）。
        for row in results {
            assert_eq!(row["seal"]["algo"], "v1", "{row}");
            for column in ["proven", "assumed", "not_covered"] {
                assert!(
                    row[column]
                        .as_array()
                        .is_some_and(|items| !items.is_empty()),
                    "回执缺 {column}：{row}"
                );
            }
        }

        let mut with_xhs = publish_args("demo.md");
        with_xhs.xhs_package = Some(PathBuf::from("pkg"));
        let json = run_publish_all(articles, None, &with_xhs, true).unwrap();
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        let xhs = value["results"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["platform"] == "xhs")
            .unwrap();
        assert_eq!(xhs["skipped"]["code"], "dry_run");
        assert!(
            xhs["skipped"]["reason"]
                .as_str()
                .unwrap()
                .contains("--execute")
        );
    }

    #[test]
    fn publish_all_douyin_confirm_publish_without_execute_is_still_dry_run() {
        let dir = tempfile::tempdir().unwrap();
        let mut args = publish_args("fresh.md");
        args.platforms = vec![Platform::Douyin];
        args.douyin_package = Some(PathBuf::from("pkg"));
        args.douyin_confirm_publish = true;
        let json = run_publish_all(dir.path(), None, &args, true).unwrap();
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        let row = &value["results"].as_array().unwrap()[0];
        assert_eq!(row["platform"], "douyin");
        assert_eq!(row["skipped"]["code"], "dry_run");
    }

    #[test]
    fn publish_all_execute_reaches_platform_instead_of_dry_run() {
        let dir = tempfile::tempdir().unwrap();
        let mut args = publish_args("fresh.md");
        args.platforms = vec![Platform::Douyin];
        args.douyin_package = Some(PathBuf::from("missing-douyin-package"));
        args.execute = true;
        let err = run_publish_all(dir.path(), None, &args, false).unwrap_err();
        let AppError::PlatformAutomationFailed { message } = err else {
            panic!("expected PlatformAutomationFailed, got {err:?}");
        };
        assert!(message.contains("publish-all 有 1 个平台失败"), "{message}");
        assert!(message.contains("抖音（douyin）"), "{message}");
    }

    #[test]
    fn execute_douyin_requires_package_before_touching_browser() {
        let dir = tempfile::tempdir().unwrap();
        let args = publish_args("fresh.md");
        let ctx = PublishAllCtx {
            articles_dir: dir.path(),
            config_path: None,
            slug: "fresh",
            args: &args,
        };
        let err = execute_platform(&ctx, Platform::Douyin).unwrap_err();
        assert!(
            matches!(err, AppError::MissingValue("--douyin-package")),
            "{err:?}"
        );
    }

    #[test]
    fn douyin_next_step_points_at_confirm_publish_flag() {
        let step = Platform::Douyin.next_step();
        assert!(step.contains("--douyin-confirm-publish"), "{step}");
        assert!(step.contains("PackageReady"), "{step}");
    }

    #[test]
    fn publish_all_kuaishou_confirm_publish_without_execute_is_still_dry_run() {
        let dir = tempfile::tempdir().unwrap();
        let mut args = publish_args("fresh.md");
        args.platforms = vec![Platform::Kuaishou];
        args.kuaishou_package = Some(PathBuf::from("pkg"));
        args.kuaishou_confirm_publish = true;
        let json = run_publish_all(dir.path(), None, &args, true).unwrap();
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        let row = &value["results"].as_array().unwrap()[0];
        assert_eq!(row["platform"], "kuaishou");
        assert_eq!(row["skipped"]["code"], "dry_run");
    }

    #[test]
    fn execute_kuaishou_requires_package_before_touching_browser() {
        let dir = tempfile::tempdir().unwrap();
        let args = publish_args("fresh.md");
        let ctx = PublishAllCtx {
            articles_dir: dir.path(),
            config_path: None,
            slug: "fresh",
            args: &args,
        };
        let err = execute_platform(&ctx, Platform::Kuaishou).unwrap_err();
        assert!(
            matches!(err, AppError::MissingValue("--kuaishou-package")),
            "{err:?}"
        );
    }

    #[test]
    fn kuaishou_next_step_points_at_confirm_publish_flag() {
        let step = Platform::Kuaishou.next_step();
        assert!(step.contains("--kuaishou-confirm-publish"), "{step}");
        assert!(step.contains("PackageReady"), "{step}");
    }

    fn write_ai_douyin_package(dir: &Path) -> PathBuf {
        let pkg = dir.join("douyin-pkg");
        std::fs::create_dir_all(pkg.join("assets")).unwrap();
        std::fs::write(pkg.join("assets/01.jpg"), b"fake-jpeg").unwrap();
        std::fs::write(pkg.join("caption.txt"), "测试标题\n\n正文\n").unwrap();
        std::fs::write(
            pkg.join("manifest.json"),
            r#"{"schema":"douyin-package/v1","platform":"douyin","publish_action":"none","title":"测试标题","tags":[],"assets":[{"path":"assets/01.jpg","kind":"image"}]}"#,
        )
        .unwrap();
        std::fs::write(
            pkg.join("checks.json"),
            r#"{"passed":true,"forbidden_is_hard_gate":true,"ai_declaration_required":true}"#,
        )
        .unwrap();
        pkg
    }

    fn write_ai_kuaishou_package(dir: &Path) -> PathBuf {
        let pkg = dir.join("kuaishou-pkg");
        std::fs::create_dir_all(pkg.join("assets")).unwrap();
        std::fs::write(pkg.join("assets/01.jpg"), b"fake-jpeg").unwrap();
        std::fs::write(pkg.join("caption.txt"), "测试标题\n\n正文\n").unwrap();
        std::fs::write(
            pkg.join("manifest.json"),
            r#"{"schema":"kuaishou-package/v1","platform":"kuaishou","publish_action":"none","title":"测试标题","tags":[],"assets":[{"path":"assets/01.jpg","kind":"image"}]}"#,
        )
        .unwrap();
        std::fs::write(
            pkg.join("checks.json"),
            r#"{"passed":true,"forbidden_is_hard_gate":true,"ai_declaration_required":true}"#,
        )
        .unwrap();
        pkg
    }

    #[test]
    fn douyin_and_kuaishou_publish_commands_warn_ai_preview_and_refuse_execute() {
        let dir = tempfile::tempdir().unwrap();

        let douyin_pkg = write_ai_douyin_package(dir.path());
        let douyin_command = |execute: bool| Command::DouyinPublish {
            package: douyin_pkg.clone(),
            article: None,
            execute,
            confirm_publish: false,
            probe: false,
            headed: false,
        };
        let text = run_douyin_publish_command(dir.path(), &douyin_command(false), false).unwrap();
        assert!(
            text.contains("模式：preview") && text.contains("警告：") && text.contains("AI 生成"),
            "{text}"
        );
        let err = run_douyin_publish_command(dir.path(), &douyin_command(true), false)
            .expect_err("AI 声明在 --execute 下必须拒");
        assert!(
            matches!(&err, AppError::PlatformAutomationFailed { message }
                if message.contains("AI 生成") && message.contains("--execute")),
            "{err:?}"
        );

        let kuaishou_pkg = write_ai_kuaishou_package(dir.path());
        let kuaishou_command = |execute: bool| Command::KuaishouPublish {
            package: kuaishou_pkg.clone(),
            article: None,
            execute,
            confirm_publish: false,
            probe: false,
            headed: false,
            music: None,
            hotspot: None,
            declare: None,
        };
        let text =
            run_kuaishou_publish_command(dir.path(), &kuaishou_command(false), false).unwrap();
        assert!(
            text.contains("模式：preview") && text.contains("警告：") && text.contains("AI 生成"),
            "{text}"
        );
        let err = run_kuaishou_publish_command(dir.path(), &kuaishou_command(true), false)
            .expect_err("AI 声明在 --execute 下必须拒");
        assert!(
            matches!(&err, AppError::PlatformAutomationFailed { message }
                if message.contains("AI 生成") && message.contains("--execute")),
            "{err:?}"
        );
    }

    #[test]
    fn bili_next_step_mentions_package_ready_and_mark_published() {
        let step = Platform::Bili.next_step();
        assert!(step.contains("PackageReady"), "{step}");
        assert!(step.contains("mark-published"), "{step}");
    }

    #[test]
    fn bili_package_argv_reads_text_and_images_into_images_command() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("cards");
        std::fs::create_dir_all(&src).unwrap();
        let img = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
            2,
            2,
            image::Rgb([1, 2, 3]),
        ));
        img.save(src.join("01.png")).unwrap();
        img.save(src.join("02.png")).unwrap();
        let body = dir.path().join("body.txt");
        std::fs::write(&body, "正文一段。\n").unwrap();
        let pkg = dir.path().join("bili-pkg");
        crate::bili_package::build_package(&crate::bili_package::BiliPackageOptions {
            src,
            out: pkg.clone(),
            text_file: Some(body.to_string_lossy().into_owned()),
            tags: Some("工具".to_owned()),
            max_images: crate::bili_package::MAX_IMAGES,
            ai_generated: false,
        })
        .unwrap();

        let mut args = publish_args("fresh.md");
        args.bili_package = Some(pkg.clone());
        {
            let ctx = PublishAllCtx {
                articles_dir: dir.path(),
                config_path: None,
                slug: "fresh",
                args: &args,
            };
            let plan_argv = super::bili_argv(&ctx).unwrap();
            assert!(
                !plan_argv.iter().any(|arg| arg == "--execute"),
                "计划模式不能带 --execute：{plan_argv:?}"
            );
            match parse_bili_command(&plan_argv).unwrap() {
                crate::bili::BiliCommand::PostImages(plan) => assert!(!plan.execute),
                other => panic!("expected PostImages, got {other:?}"),
            }
        }
        args.execute = true;
        let ctx = PublishAllCtx {
            articles_dir: dir.path(),
            config_path: None,
            slug: "fresh",
            args: &args,
        };
        let argv = super::bili_argv(&ctx).unwrap();
        assert_eq!(argv[0], "images");
        assert_eq!(argv[1], "--text");
        assert_eq!(argv[2], "正文一段。\n\n#工具#");
        assert_eq!(argv[3], "--image");
        assert!(argv[4].ends_with("assets/01.png"), "{}", argv[4]);
        assert_eq!(argv[5], "--image");
        assert!(argv[6].ends_with("assets/02.png"), "{}", argv[6]);
        assert_eq!(argv[7], "--execute");
        assert_eq!(argv.len(), 8);
        // 拼出来的 argv 必须能被真正的 bili 解析器接住。
        assert!(parse_bili_command(&argv).is_ok());

        // checks.passed=false 的包执行层拒绝，且在碰网络前就失败。
        let mut checks: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(pkg.join("checks.json")).unwrap())
                .unwrap();
        checks["passed"] = serde_json::json!(false);
        std::fs::write(pkg.join("checks.json"), checks.to_string()).unwrap();
        let err = execute_platform(&ctx, Platform::Bili).unwrap_err();
        assert!(matches!(err, AppError::MissingValueString(_)), "{err:?}");
    }

    #[test]
    fn bili_package_refuses_high_risk_copy_only_when_executing() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("cards");
        std::fs::create_dir_all(&src).unwrap();
        let img = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
            2,
            2,
            image::Rgb([1, 2, 3]),
        ));
        img.save(src.join("01.png")).unwrap();
        let body = dir.path().join("body.txt");
        std::fs::write(&body, "行业第一的方案。\n").unwrap();
        let pkg = dir.path().join("bili-pkg");
        crate::bili_package::build_package(&crate::bili_package::BiliPackageOptions {
            src,
            out: pkg.clone(),
            text_file: Some(body.to_string_lossy().into_owned()),
            tags: Some("工具".to_owned()),
            max_images: crate::bili_package::MAX_IMAGES,
            ai_generated: false,
        })
        .unwrap();

        let mut args = publish_args("fresh.md");
        args.bili_package = Some(pkg);
        {
            let ctx = PublishAllCtx {
                articles_dir: dir.path(),
                config_path: None,
                slug: "fresh",
                args: &args,
            };
            let plan_argv = super::bili_argv(&ctx).expect("预演不因文案高危词拒绝");
            assert!(
                !plan_argv.iter().any(|arg| arg == "--execute"),
                "计划模式不能带 --execute：{plan_argv:?}"
            );
        }
        args.execute = true;
        let ctx = PublishAllCtx {
            articles_dir: dir.path(),
            config_path: None,
            slug: "fresh",
            args: &args,
        };
        let err = super::bili_argv(&ctx).expect_err("高危词在 --execute 下必须拒");
        assert!(err.contains("广告法高危词"), "{err}");
        assert!(err.contains("第一@body:L1"), "{err}");
        let err = execute_platform(&ctx, Platform::Bili).unwrap_err();
        assert!(
            matches!(&err, AppError::MissingValueString(message) if message.contains("广告法高危词")),
            "{err:?}"
        );
    }

    #[test]
    fn bili_package_refuses_ai_declaration_only_when_executing() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("cards");
        std::fs::create_dir_all(&src).unwrap();
        let img = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
            2,
            2,
            image::Rgb([1, 2, 3]),
        ));
        img.save(src.join("01.png")).unwrap();
        let body = dir.path().join("body.txt");
        // 同时命中广告法高危词：AI 拒绝必须排在它之前。
        std::fs::write(&body, "行业第一的方案。\n").unwrap();
        let pkg = dir.path().join("bili-pkg");
        crate::bili_package::build_package(&crate::bili_package::BiliPackageOptions {
            src,
            out: pkg.clone(),
            text_file: Some(body.to_string_lossy().into_owned()),
            tags: Some("工具".to_owned()),
            max_images: crate::bili_package::MAX_IMAGES,
            ai_generated: true,
        })
        .unwrap();

        let mut args = publish_args("fresh.md");
        args.bili_package = Some(pkg.clone());
        {
            let ctx = PublishAllCtx {
                articles_dir: dir.path(),
                config_path: None,
                slug: "fresh",
                args: &args,
            };
            let plan_argv = super::bili_argv(&ctx).expect("预演不因 AI 声明拒绝");
            assert!(
                !plan_argv.iter().any(|arg| arg == "--execute"),
                "计划模式不能带 --execute：{plan_argv:?}"
            );
        }
        args.execute = true;
        let ctx = PublishAllCtx {
            articles_dir: dir.path(),
            config_path: None,
            slug: "fresh",
            args: &args,
        };
        let err = super::bili_argv(&ctx).expect_err("AI 声明在 --execute 下必须拒");
        assert!(
            err.contains("AI 生成") && err.contains("bili images --execute"),
            "{err}"
        );
        assert!(!err.contains("广告法"), "AI 拒绝要优先于高危词拒绝：{err}");
        let err = execute_platform(&ctx, Platform::Bili).unwrap_err();
        assert!(
            matches!(&err, AppError::MissingValueString(message) if message.contains("AI 生成")),
            "{err:?}"
        );

        // 把 AI 标记改回 false 后回到高危词拒绝，两道闸门各自生效。
        let checks_path = pkg.join("checks.json");
        let mut checks: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&checks_path).unwrap()).unwrap();
        checks["ai_declaration_required"] = serde_json::json!(false);
        std::fs::write(&checks_path, checks.to_string()).unwrap();
        let err = super::bili_argv(&ctx).expect_err("高危词在 --execute 下必须拒");
        assert!(
            err.contains("广告法高危词") && err.contains("第一@body:L1"),
            "{err}"
        );
    }

    #[test]
    fn publish_all_bili_package_without_execute_is_dry_run_and_records_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let mut args = publish_args("fresh.md");
        args.platforms = vec![Platform::Bili];
        args.bili_package = Some(PathBuf::from("bili-pkg"));
        let json = run_publish_all(dir.path(), None, &args, true).unwrap();
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        let row = &value["results"].as_array().unwrap()[0];
        assert_eq!(row["platform"], "bili");
        assert_eq!(row["skipped"]["code"], "dry_run");
        let (ledger, warning) = Ledger::load(&ledger_path(dir.path()));
        assert!(warning.is_none());
        assert!(ledger.get("fresh", Platform::Bili).is_none());
    }

    #[test]
    fn mark_published_non_wechat_records_ledger_without_moving_bundle() {
        let dir = tempfile::tempdir().unwrap();
        let articles = dir.path();
        let message = run_mark_published(
            articles,
            Path::new("demo.md"),
            Some(Platform::Xhs),
            Some("https://x/1"),
        )
        .unwrap();
        assert_eq!(message, "demo: xhs 已标记为已发布");
        let (ledger, warning) = Ledger::load(&ledger_path(articles));
        assert!(warning.is_none());
        let stored = ledger.get("demo", Platform::Xhs).unwrap();
        assert_eq!(stored.execution, Execution::Published);
        assert_eq!(stored.url.as_deref(), Some("https://x/1"));
        assert!(!articles.join("Articles").join("published").exists());
    }

    #[test]
    fn record_wechat_package_ready_writes_package_ready_state() {
        let dir = tempfile::tempdir().unwrap();
        record_wechat_package_ready(dir.path(), "demo", Path::new("demo.md")).unwrap();
        let (ledger, warning) = Ledger::load(&ledger_path(dir.path()));
        assert!(warning.is_none(), "{warning:?}");
        let stored = ledger.get("demo", Platform::Wechat).unwrap();
        assert_eq!(stored.execution, Execution::PackageReady);
    }

    #[test]
    fn published_platform_gate_precedes_side_effects_for_syndicate_commands() {
        let dir = tempfile::tempdir().unwrap();
        let articles = dir.path();
        record(
            articles,
            "demo",
            Platform::Xhs,
            Execution::Published,
            Some("https://x/1"),
        );
        record(
            articles,
            "demo",
            Platform::Bili,
            Execution::Published,
            Some("https://b/1"),
        );
        record(
            articles,
            "demo",
            Platform::Youtube,
            Execution::Published,
            None,
        );

        let err = publish_ledger_gate(articles, "demo", Platform::Xhs).unwrap_err();
        match err {
            AppError::BuildFailed { step, message } => {
                assert_eq!(step, "publish-ledger");
                assert!(message.contains("小红书"), "{message}");
                assert!(message.contains("https://x/1"), "{message}");
                assert!(
                    message.contains("MOONPUB_PUBLISH_IGNORE_LEDGER"),
                    "{message}"
                );
            }
            other => panic!("expected BuildFailed, got {other:?}"),
        }

        let argv: Vec<String> = [
            "submit",
            "--title",
            "t",
            "--file",
            "video.mp4",
            "--execute",
            "--article",
            "demo.md",
        ]
        .iter()
        .map(|item| (*item).to_owned())
        .collect();
        let bili = parse_bili_command(&argv).unwrap();
        let err = run_bili_command(articles, &bili).unwrap_err();
        assert!(
            matches!(
                err,
                AppError::BuildFailed {
                    step: "publish-ledger",
                    ..
                }
            ),
            "{err:?}"
        );

        let argv: Vec<String> = ["upload", "clip.mp4", "--execute", "--article", "demo.md"]
            .iter()
            .map(|item| (*item).to_owned())
            .collect();
        let youtube = parse_youtube_command(&argv).unwrap();
        let err = run_youtube_command(articles, &youtube).unwrap_err();
        assert!(
            matches!(
                err,
                AppError::BuildFailed {
                    step: "publish-ledger",
                    ..
                }
            ),
            "{err:?}"
        );

        // B 站图文动态也走同一道闸门，不能从 match 里漏掉。
        let argv: Vec<String> = [
            "images",
            "--text",
            "正文",
            "--image",
            "a.png",
            "--execute",
            "--article",
            "demo.md",
        ]
        .iter()
        .map(|item| (*item).to_owned())
        .collect();
        let images = parse_bili_command(&argv).unwrap();
        let err = run_bili_command(articles, &images).unwrap_err();
        assert!(
            matches!(
                err,
                AppError::BuildFailed {
                    step: "publish-ledger",
                    ..
                }
            ),
            "{err:?}"
        );

        // 公众号 ship 两个入口都在碰外部服务前先看台账。
        record(
            articles,
            "demo",
            Platform::Wechat,
            Execution::Published,
            Some("https://mp/1"),
        );
        let err = ship_wechat_article(articles, None, Path::new("demo.md"), None).unwrap_err();
        assert!(
            matches!(
                err,
                AppError::BuildFailed {
                    step: "publish-ledger",
                    ..
                }
            ),
            "{err:?}"
        );
        let cfg = crate::config::Config::default();
        let err =
            ship_wechat_article_ai(articles, None, &cfg, Path::new("demo.md"), None).unwrap_err();
        assert!(
            matches!(
                err,
                AppError::BuildFailed {
                    step: "publish-ledger",
                    ..
                }
            ),
            "{err:?}"
        );

        // PackageReady 不算已发布：同平台的闸门必须保持放行。
        record(
            articles,
            "demo",
            Platform::Douyin,
            Execution::PackageReady,
            None,
        );
        publish_ledger_gate(articles, "demo", Platform::Douyin).unwrap();
    }

    #[test]
    fn publish_all_material_derives_packages_and_explain_stays_read_only() {
        let dir = tempfile::tempdir().unwrap();
        let articles = dir.path();
        record(
            articles,
            "demo",
            Platform::Wechat,
            Execution::PackageReady,
            None,
        );
        let material = articles.join("material");
        std::fs::create_dir_all(material.join("xhs")).unwrap();
        std::fs::create_dir_all(material.join("douyin")).unwrap();
        let manifest = serde_json::json!({
            "command": "package-all",
            "schema_version": "package-all/v1",
            "inputs": { "slug": "demo" },
            "platforms": {
                "xhs": {
                    "status": "built",
                    "out": material.join("xhs").display().to_string(),
                    "overall_passed": true
                },
                "douyin": {
                    "status": "built",
                    "out": material.join("douyin").display().to_string(),
                    "overall_passed": true
                },
                "channels": { "status": "skipped" }
            }
        });
        std::fs::write(material.join("manifest.json"), manifest.to_string()).unwrap();

        let mut args = publish_args("demo.md");
        args.explain = true;
        args.platforms = vec![Platform::Xhs, Platform::Douyin, Platform::Kuaishou];
        args.material = Some(material.clone());
        let before = std::fs::read_to_string(ledger_path(articles)).unwrap();
        let json = run_publish_all(articles, None, &args, true).unwrap();
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        let entries = value["entries"].as_array().unwrap();
        assert_eq!(entries[0]["platform"], "xhs");
        assert_eq!(entries[0]["action"], "execute");
        assert!(
            entries[0]["reason"]
                .as_str()
                .unwrap()
                .contains(&material.join("xhs").display().to_string())
        );
        assert_eq!(entries[1]["platform"], "douyin");
        assert_eq!(entries[1]["action"], "execute");
        assert_eq!(entries[2]["platform"], "kuaishou");
        assert_eq!(entries[2]["rule"], "missing_input");
        assert_eq!(
            std::fs::read_to_string(ledger_path(articles)).unwrap(),
            before
        );

        // 显式 --xhs-package 与长文车道都不被物料清单覆盖。
        let mut explicit = args.clone();
        explicit.xhs_package = Some(PathBuf::from("explicit-xhs"));
        let json = run_publish_all(articles, None, &explicit, true).unwrap();
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        let reason = value["entries"][0]["reason"].as_str().unwrap();
        assert!(reason.contains("explicit-xhs"), "{reason}");
        assert!(
            !reason.contains(&material.join("xhs").display().to_string()),
            "{reason}"
        );

        let mut longform = args.clone();
        longform.xhs_longform = true;
        let json = run_publish_all(articles, None, &longform, true).unwrap();
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        let reason = value["entries"][0]["reason"].as_str().unwrap();
        assert!(reason.contains("--xhs-longform"), "{reason}");

        // 清单 slug 与当前文章不一致时先报错，不把别的文章的包拿去发。
        let mut mismatch = publish_args("other.md");
        mismatch.material = Some(material.clone());
        let err = run_publish_all(articles, None, &mismatch, true).unwrap_err();
        assert!(
            matches!(
                err,
                AppError::BuildFailed {
                    step: "package-all",
                    ..
                }
            ),
            "{err:?}"
        );

        // 不带 --execute 时只出 dry_run 回执，不碰浏览器也不改台账。
        let mut dry = publish_args("demo.md");
        dry.platforms = vec![Platform::Xhs];
        dry.material = Some(material);
        let json = run_publish_all(articles, None, &dry, true).unwrap();
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["results"][0]["skipped"]["code"], "dry_run");
        assert_eq!(
            std::fs::read_to_string(ledger_path(articles)).unwrap(),
            before
        );
    }

    #[test]
    fn publish_all_explain_marks_longform_article_and_twitter_lanes_ready() {
        let dir = tempfile::tempdir().unwrap();
        let mut args = publish_args("demo.md");
        args.explain = true;
        args.platforms = vec![Platform::Xhs, Platform::Douyin, Platform::Twitter];
        args.xhs_longform = true;
        args.douyin_article = true;
        args.twitter_media = vec![PathBuf::from("a.png")];
        args.twitter_text = Some("hi".to_owned());
        let json = run_publish_all(dir.path(), None, &args, true).unwrap();
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        let entries = value["entries"].as_array().unwrap();
        assert_eq!(entries[0]["action"], "execute");
        assert!(
            entries[0]["reason"]
                .as_str()
                .unwrap()
                .contains("--xhs-longform")
        );
        assert_eq!(entries[1]["action"], "execute");
        assert!(
            entries[1]["reason"]
                .as_str()
                .unwrap()
                .contains("--douyin-article")
        );
        assert_eq!(entries[2]["action"], "execute");
        assert!(
            entries[2]["reason"]
                .as_str()
                .unwrap()
                .contains("--twitter-media ×1")
        );
    }

    #[test]
    fn execute_xhs_longform_reports_missing_article_as_build_failed() {
        let dir = tempfile::tempdir().unwrap();
        let mut args = publish_args("missing.md");
        args.xhs_longform = true;
        args.execute = true;
        let ctx = PublishAllCtx {
            articles_dir: dir.path(),
            config_path: None,
            slug: "missing",
            args: &args,
        };
        let err = execute_platform(&ctx, Platform::Xhs).unwrap_err();
        assert!(
            matches!(&err, AppError::BuildFailed { step: "xhs-longform", message } if message.contains("读取文章失败")),
            "{err:?}"
        );
    }

    #[test]
    fn execute_douyin_article_reports_missing_cover_as_build_failed() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("demo.md"),
            "---\ntitle: \"短标题\"\ndigest: \"二十字以内摘要\"\ntags: [AI, Rust]\n---\n正文一段。\n",
        )
        .unwrap();
        let mut args = publish_args("demo.md");
        args.douyin_article = true;
        args.execute = true;
        let ctx = PublishAllCtx {
            articles_dir: dir.path(),
            config_path: None,
            slug: "demo",
            args: &args,
        };
        let err = execute_platform(&ctx, Platform::Douyin).unwrap_err();
        assert!(
            matches!(&err, AppError::BuildFailed { step: "douyin-article", message } if message.contains("缺少封面图")),
            "{err:?}"
        );
    }

    #[test]
    fn publish_all_douyin_article_refuses_frontmatter_ai_declaration_before_browser() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("demo.md"),
            "---\ntitle: \"短标题\"\ndigest: \"二十字以内摘要\"\ntags: [AI, Rust]\nai_generated: true\n---\n正文一段。\n",
        )
        .unwrap();
        std::fs::write(dir.path().join("demo.cover.png"), b"png").unwrap();
        let mut args = publish_args("demo.md");
        args.douyin_article = true;
        args.execute = true;
        let ctx = PublishAllCtx {
            articles_dir: dir.path(),
            config_path: None,
            slug: "demo",
            args: &args,
        };
        let err = execute_platform(&ctx, Platform::Douyin).unwrap_err();
        assert!(
            matches!(&err, AppError::BuildFailed { step: "douyin-article", message } if message.contains("AI 生成内容") && message.contains("frontmatter")),
            "{err:?}"
        );
    }

    #[test]
    fn execute_twitter_requires_copy_and_existing_media() {
        let dir = tempfile::tempdir().unwrap();
        let mut args = publish_args("demo.md");
        args.execute = true;
        {
            let ctx = PublishAllCtx {
                articles_dir: dir.path(),
                config_path: None,
                slug: "demo",
                args: &args,
            };
            let err = execute_platform(&ctx, Platform::Twitter).unwrap_err();
            assert!(
                matches!(
                    err,
                    AppError::MissingValue("--twitter-text / --twitter-text-file")
                ),
                "{err:?}"
            );
        }
        args.twitter_text = Some("hello".to_owned());
        args.twitter_media = vec![PathBuf::from("missing.png")];
        let ctx = PublishAllCtx {
            articles_dir: dir.path(),
            config_path: None,
            slug: "demo",
            args: &args,
        };
        let err = execute_platform(&ctx, Platform::Twitter).unwrap_err();
        assert!(
            matches!(&err, AppError::PlatformAutomationFailed { message } if message.contains("媒体文件不存在")),
            "{err:?}"
        );
    }

    #[test]
    fn execute_twitter_refuses_high_risk_copy_as_build_failed() {
        let dir = tempfile::tempdir().unwrap();
        let mut args = publish_args("demo.md");
        args.execute = true;
        args.twitter_text = Some("行业第一的选择".to_owned());
        let ctx = PublishAllCtx {
            articles_dir: dir.path(),
            config_path: None,
            slug: "demo",
            args: &args,
        };
        let err = execute_platform(&ctx, Platform::Twitter).unwrap_err();
        assert!(
            matches!(&err, AppError::BuildFailed { step: "twitter-publish", message } if message.contains("广告法高危词")),
            "{err:?}"
        );
    }

    #[test]
    fn twitter_publish_command_refuses_high_risk_copy_before_ledger_or_browser() {
        let dir = tempfile::tempdir().unwrap();
        let command = Command::TwitterPublish {
            media: Vec::new(),
            text: Some("国家级的选择".to_owned()),
            text_file: None,
            execute: true,
            probe: false,
            headed: false,
            article: None,
        };
        let err = run_twitter_publish_command(dir.path(), &command, false).unwrap_err();
        assert!(
            matches!(&err, AppError::BuildFailed { step: "twitter-publish", message } if message.contains("国家级@text")),
            "{err:?}"
        );
    }

    /// 一个最小可被 `VideoPlan::check()` 认出的 mp4 夹具。
    fn video_fixture(dir: &std::path::Path) -> PathBuf {
        let path = dir.join("clip.mp4");
        let mut bytes = vec![0u8; 32];
        bytes[4..8].copy_from_slice(b"ftyp");
        bytes[8..12].copy_from_slice(b"isom");
        std::fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn execute_youtube_refuses_high_risk_copy_as_build_failed() {
        let dir = tempfile::tempdir().unwrap();
        let mut args = publish_args("demo.md");
        args.execute = true;
        args.youtube_video = Some(video_fixture(dir.path()));
        args.youtube_title = Some("行业第一的教程".to_owned());
        let ctx = PublishAllCtx {
            articles_dir: dir.path(),
            config_path: None,
            slug: "demo",
            args: &args,
        };
        let err = execute_platform(&ctx, Platform::Youtube).unwrap_err();
        assert!(
            matches!(&err, AppError::BuildFailed { step: "youtube", message } if message.contains("广告法高危词") && message.contains("第一@title")),
            "{err:?}"
        );
    }

    #[test]
    fn youtube_upload_command_refuses_high_risk_copy_before_upload() {
        let dir = tempfile::tempdir().unwrap();
        let video = video_fixture(dir.path()).display().to_string();
        let argv: Vec<String> = [
            "upload",
            video.as_str(),
            "--title",
            "国家级的选择",
            "--execute",
        ]
        .iter()
        .map(|item| (*item).to_owned())
        .collect();
        let youtube = parse_youtube_command(&argv).unwrap();
        let err = run_youtube_command(dir.path(), &youtube).unwrap_err();
        assert!(
            matches!(&err, AppError::BuildFailed { step: "youtube", message } if message.contains("国家级@title")),
            "{err:?}"
        );
    }

    fn write_ai_article(dir: &std::path::Path) -> PathBuf {
        let path = dir.join("demo.md");
        std::fs::write(
            &path,
            "---\ntitle: 普通标题\nai_generated: true\n---\n\n正文。\n",
        )
        .unwrap();
        path
    }

    #[test]
    fn twitter_publish_command_refuses_frontmatter_ai_declaration_before_copy_risk() {
        let dir = tempfile::tempdir().unwrap();
        write_ai_article(dir.path());
        let command = Command::TwitterPublish {
            media: Vec::new(),
            text: Some("行业第一的选择".to_owned()),
            text_file: None,
            execute: true,
            probe: false,
            headed: false,
            article: Some(PathBuf::from("demo.md")),
        };
        let err = run_twitter_publish_command(dir.path(), &command, false).unwrap_err();
        assert!(
            matches!(&err, AppError::BuildFailed { step: "twitter-publish", message } if message.contains("ai_generated: true") && message.contains("AI 生成")),
            "{err:?}"
        );
        assert!(
            !err.to_string().contains("广告法高危词"),
            "AI refusal must precede the copy-risk refusal: {err}"
        );
    }

    #[test]
    fn publish_all_twitter_refuses_frontmatter_ai_declaration() {
        let dir = tempfile::tempdir().unwrap();
        write_ai_article(dir.path());
        let mut args = publish_args("demo.md");
        args.execute = true;
        args.twitter_text = Some("行业第一的选择".to_owned());
        let ctx = PublishAllCtx {
            articles_dir: dir.path(),
            config_path: None,
            slug: "demo",
            args: &args,
        };
        let err = execute_platform(&ctx, Platform::Twitter).unwrap_err();
        assert!(
            matches!(&err, AppError::BuildFailed { step: "twitter-publish", message } if message.contains("ai_generated: true") && !message.contains("广告法高危词")),
            "{err:?}"
        );
    }

    #[test]
    fn youtube_upload_dry_run_warns_on_frontmatter_ai_declaration() {
        let dir = tempfile::tempdir().unwrap();
        write_ai_article(dir.path());
        let video = video_fixture(dir.path()).display().to_string();
        let article = dir.path().join("demo.md").display().to_string();
        let argv: Vec<String> = [
            "upload",
            video.as_str(),
            "--title",
            "普通标题",
            "--article",
            article.as_str(),
        ]
        .iter()
        .map(|item| (*item).to_owned())
        .collect();
        let youtube = parse_youtube_command(&argv).unwrap();
        let text = run_youtube_command(dir.path(), &youtube).unwrap();
        assert!(text.contains("ai_generated: true"), "{text}");
        assert!(text.contains("AI 生成"), "{text}");
    }

    #[test]
    fn youtube_upload_command_refuses_frontmatter_ai_declaration_before_copy_risk() {
        let dir = tempfile::tempdir().unwrap();
        write_ai_article(dir.path());
        let video = video_fixture(dir.path()).display().to_string();
        let article = dir.path().join("demo.md").display().to_string();
        let argv: Vec<String> = [
            "upload",
            video.as_str(),
            "--title",
            "行业第一的教程",
            "--article",
            article.as_str(),
            "--execute",
        ]
        .iter()
        .map(|item| (*item).to_owned())
        .collect();
        let youtube = parse_youtube_command(&argv).unwrap();
        let err = run_youtube_command(dir.path(), &youtube).unwrap_err();
        assert!(
            matches!(&err, AppError::BuildFailed { step: "youtube", message } if message.contains("ai_generated: true") && message.contains("AI 生成")),
            "{err:?}"
        );
        assert!(
            !err.to_string().contains("广告法高危词"),
            "AI refusal must precede the copy-risk refusal: {err}"
        );
    }

    #[test]
    fn publish_all_youtube_refuses_frontmatter_ai_declaration() {
        let dir = tempfile::tempdir().unwrap();
        write_ai_article(dir.path());
        let mut args = publish_args("demo.md");
        args.execute = true;
        args.youtube_video = Some(video_fixture(dir.path()));
        args.youtube_title = Some("行业第一的教程".to_owned());
        let ctx = PublishAllCtx {
            articles_dir: dir.path(),
            config_path: None,
            slug: "demo",
            args: &args,
        };
        let err = execute_platform(&ctx, Platform::Youtube).unwrap_err();
        assert!(
            matches!(&err, AppError::BuildFailed { step: "youtube", message } if message.contains("ai_generated: true") && !message.contains("广告法高危词")),
            "{err:?}"
        );
    }

    #[test]
    fn xhs_skill_upload_command_warns_on_dry_run_and_refuses_high_risk_before_browser() {
        let dir = tempfile::tempdir().unwrap();
        let skill = dir.path().join("demo-skill");
        std::fs::create_dir_all(&skill).unwrap();
        std::fs::write(
            skill.join("SKILL.md"),
            "---\nname: demo-skill\ndescription: demo\nversion: 1.0.0\n---\nbody\n",
        )
        .unwrap();
        let command = |execute: bool| Command::XhsSkillUpload {
            source: skill.clone(),
            name: Some("国家级工具".to_owned()),
            skill_id: Some("demo-skill".to_owned()),
            intro: Some("行业第一的教程".to_owned()),
            details: Some("整理笔记的步骤".to_owned()),
            details_file: None,
            version: Some("1.0.0".to_owned()),
            tags: vec!["效率工具".to_owned()],
            execute,
            headed: false,
            temporary_profile: false,
        };

        let json = run_xhs_skill_upload_command(&command(false), true).unwrap();
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["copy_risk_high"][0]["word"], "国家级");
        assert_eq!(value["copy_risk_high"][0]["origin"], "name");
        assert_eq!(value["copy_risk_high"][1]["word"], "第一");
        assert_eq!(value["copy_risk_high"][1]["origin"], "intro");

        let err = run_xhs_skill_upload_command(&command(true), true).unwrap_err();
        assert!(
            matches!(&err, AppError::BuildFailed { step: "xhs-skill-upload", message } if message.contains("广告法高危词") && message.contains("国家级@name") && message.contains("第一@intro")),
            "{err:?}"
        );
    }

    fn write_longform_article(dir: &Path, frontmatter: &str) -> PathBuf {
        let path = dir.join("longform.md");
        std::fs::write(
            &path,
            format!(
                "---\ntitle: \"长文标题\"\ndigest: \"长文摘要\"\n{frontmatter}---\n\n正文段落。\n"
            ),
        )
        .unwrap();
        path
    }

    #[test]
    fn xhs_longform_command_warns_dry_run_and_refuses_ai_declared_execute_before_browser() {
        let dir = tempfile::tempdir().unwrap();
        write_longform_article(dir.path(), "");
        let command = |execute: bool| Command::XhsLongform {
            article: PathBuf::from("longform.md"),
            title: None,
            desc: None,
            tags: None,
            ai_generated: true,
            execute,
            headed: false,
            temporary_profile: false,
        };

        let json = run_xhs_longform_command(dir.path(), &command(false), true).unwrap();
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["ai_generated"], true);
        assert_eq!(value["passed"], true);
        assert!(
            value["warnings"]
                .as_array()
                .unwrap()
                .iter()
                .any(|w| w.as_str().unwrap().contains("AI 生成内容")),
            "{value}"
        );

        let err = run_xhs_longform_command(dir.path(), &command(true), true).unwrap_err();
        assert!(
            matches!(&err, AppError::BuildFailed { step: "xhs-longform", message } if message.contains("AI 生成内容") && message.contains("--execute")),
            "{err:?}"
        );
    }

    #[test]
    fn publish_all_xhs_longform_refuses_frontmatter_ai_declaration_before_browser() {
        let dir = tempfile::tempdir().unwrap();
        write_longform_article(dir.path(), "ai_generated: true\n");
        let mut args = publish_args("longform.md");
        args.execute = true;
        args.xhs_longform = true;
        let ctx = PublishAllCtx {
            articles_dir: dir.path(),
            config_path: None,
            slug: "longform",
            args: &args,
        };
        let err = execute_platform(&ctx, Platform::Xhs).unwrap_err();
        assert!(
            matches!(&err, AppError::BuildFailed { step: "xhs-longform", message } if message.contains("AI 生成内容") && message.contains("frontmatter")),
            "{err:?}"
        );
    }

    #[test]
    fn publish_all_xhs_longform_refuses_body_diversion_links_before_browser() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("longform.md");
        std::fs::write(
            &path,
            "---\ntitle: \"长文标题\"\ndigest: \"长文摘要\"\n---\n\n正文。\n\n仓库：github.com/qiaopengjun5162/ferry\n",
        )
        .unwrap();
        let mut args = publish_args("longform.md");
        args.execute = true;
        args.xhs_longform = true;
        let ctx = PublishAllCtx {
            articles_dir: dir.path(),
            config_path: None,
            slug: "longform",
            args: &args,
        };
        let err = execute_platform(&ctx, Platform::Xhs).unwrap_err();
        assert!(
            matches!(&err, AppError::BuildFailed { step: "xhs-longform", message }
                if message.contains("站外导流") && message.contains("站外域名（github.com）")),
            "{err:?}"
        );
    }

    #[test]
    fn next_step_mentions_material_longform_article_and_twitter_lanes() {
        let xhs = Platform::Xhs.next_step();
        assert!(xhs.contains("--material"), "{xhs}");
        assert!(xhs.contains("--xhs-longform"), "{xhs}");

        let douyin = Platform::Douyin.next_step();
        assert!(douyin.contains("--douyin-article"), "{douyin}");
        assert!(douyin.contains("--douyin-confirm-publish"), "{douyin}");

        let twitter = Platform::Twitter.next_step();
        assert!(twitter.contains("publish-all"), "{twitter}");
        assert!(twitter.contains("twitter-publish"), "{twitter}");
        assert!(twitter.contains("--twitter-text-file"), "{twitter}");
    }

    #[test]
    fn timing_summary_line_requires_ndjson_and_real_elapsed() {
        let mk = |phase: StepPhase, ms: Option<u64>| {
            let mut event = ProgressEvent::new(
                FlowKind::Publish,
                "demo",
                "wechat",
                phase,
                ProgressCount { done: 0, total: 1 },
            );
            if let Some(ms) = ms {
                event = event.elapsed(ms);
            }
            event
        };
        let skipped = vec![mk(StepPhase::Skipped, None)];
        let executed = vec![skipped[0].clone(), mk(StepPhase::Done, Some(321))];

        // 默认 NullSink 模式与 plan-only 都不输出汇总行。
        assert_eq!(timing_summary_line(&executed, false), None);
        assert_eq!(timing_summary_line(&skipped, true), None);
        assert_eq!(
            timing_summary_line(&executed, true).as_deref(),
            Some("分段耗时：wechat 321ms | 最慢：wechat 321ms | 合计 321ms")
        );
    }
}
