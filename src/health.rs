//! 全量巡检：遍历文章目录逐篇跑 `preflight`，顺带找出「草稿箱里躺着没发」的稿子。
//!
//! 存在的理由有两个，都是真实痛点：
//!
//! - `preflight` 一次只看一篇。仓库里十几篇文章，想知道「现在整体有没有硬伤」
//!   得跑十几次，再把十几个输出在脑子里合并——所以实际上没人跑。
//! - `status.jsonl` 里的 `ready` 只说明「推送成功」，不说明作者记得去点发表。
//!   `<slug>.media_id` 存在但状态从未到 `published`，就是一篇搁在草稿箱里的稿子。
//!
//! 这里只读不写：不渲染、不联网、不改 `status.jsonl`。`--strict` 时有问题就非 0，
//! 供定时任务判断。

use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::error::AppError;
use crate::preflight::preflight_article;

/// 巡检时跳过的目录：都不是文章目录，进去只会浪费时间或误报。
const SKIP_DIRS: [&str; 6] = [
    ".git",
    "target",
    "node_modules",
    ".moonpub",
    ".workbuddy",
    "dist",
];

/// 一篇稿子的问题级别。`Fail` 表示 `preflight` 判定为不通过，`Warn` 只提示。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Fail,
    Warn,
}

impl Severity {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fail => "fail",
            Self::Warn => "warn",
        }
    }
}

/// 单篇文章的巡检结论。`details` 只收 fail / warn 的检查项，通过的不占篇幅。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArticleIssue {
    pub article: PathBuf,
    pub severity: Severity,
    pub details: Vec<String>,
    /// 同目录下有没有 `<slug>.media_id`。有就说明这篇至少推过一次草稿，
    /// 大概率已经在线上了——报告里标出来，能省掉「这篇还要不要修」的犹豫。
    pub has_media_id: bool,
}

/// 有 `media_id`、状态却从未到 `published` 的稿子——大概率还在草稿箱里等人点发表。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaitingDraft {
    pub slug: String,
    pub media_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HealthReport {
    pub root: PathBuf,
    pub scanned: usize,
    pub clean: usize,
    pub issues: Vec<ArticleIssue>,
    pub waiting: Vec<WaitingDraft>,
    /// 巡检时被跳过的 iCloud dataless 占位符数量（内容未下载到本机，不读）。
    pub skipped_dataless: usize,
}

impl HealthReport {
    /// 有硬伤或草稿箱待发，就是「需要人看一眼」的状态。
    pub fn needs_attention(&self) -> bool {
        self.issues.iter().any(|i| i.severity == Severity::Fail) || !self.waiting.is_empty()
    }

    /// `--strict` 用的失败清单：只收 fail 级，warn 不该让定时任务变红。
    pub fn failed_details(&self) -> Vec<String> {
        self.issues
            .iter()
            .filter(|i| i.severity == Severity::Fail)
            .map(|i| format!("{}: {}", i.article.display(), i.details.join("; ")))
            .collect()
    }
}

/// 递归收集的结果：文章清单 + 跳过的 iCloud dataless 占位符数量。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollectedArticles {
    pub articles: Vec<PathBuf>,
    pub skipped_dataless: usize,
}

/// 递归收集 `<root>` 下所有带 YAML frontmatter 的 `.md`。
///
/// 过滤条件是「首行 `---`」而不是「后缀 .md」：文章目录里躺着 `BACKLOG.md`
/// 这类索引文件，把它当文章跑 preflight 只会刷出一堆「html missing」的假硬伤。
pub fn collect_articles(root: &Path) -> Result<CollectedArticles, AppError> {
    collect_articles_skipping(root, crate::system::is_dataless_placeholder)
}

/// 同 [`collect_articles`]，dataless 判定可注入（单测用闭包模拟 iCloud 占位符）。
fn collect_articles_skipping(
    root: &Path,
    is_dataless: impl Fn(&Path) -> bool,
) -> Result<CollectedArticles, AppError> {
    let mut out = CollectedArticles {
        articles: Vec::new(),
        skipped_dataless: 0,
    };
    walk(root, &mut out, &is_dataless)?;
    out.articles.sort();
    Ok(out)
}

fn walk(
    dir: &Path,
    out: &mut CollectedArticles,
    is_dataless: &dyn Fn(&Path) -> bool,
) -> Result<(), AppError> {
    // 目录本身就是占位符时整棵子树都不进去，只计 1；内容未下载，递归只会徒劳。
    if is_dataless(dir) {
        out.skipped_dataless += 1;
        return Ok(());
    }
    // 条目级命中（文件与目录）也计数并跳过：`has_frontmatter` 只会在非占位符上调用。
    let (paths, skipped) = crate::system::read_dir_skipping(dir, is_dataless);
    out.skipped_dataless += skipped;
    for path in paths {
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_default();
        if path.is_dir() {
            if SKIP_DIRS.contains(&name.as_str()) {
                continue;
            }
            walk(&path, out, is_dataless)?;
            continue;
        }
        if path.extension().and_then(|ext| ext.to_str()) != Some("md") {
            continue;
        }
        if has_frontmatter(&path) {
            out.articles.push(path);
        }
    }
    Ok(())
}

/// 只读文件头判断有没有 frontmatter，不把整篇读进内存。
fn has_frontmatter(path: &Path) -> bool {
    let Ok(mut file) = fs::File::open(path) else {
        return false;
    };
    let mut head = [0u8; 64];
    let read = file.read(&mut head).unwrap_or(0);
    let text = String::from_utf8_lossy(&head[..read]);
    let text = text.trim_start_matches('\u{feff}').trim_start();
    text.starts_with("---")
}

/// 跑一次巡检。`root` 是要扫的目录，`articles_dir` 是配置里的文章根
/// （`preflight_article` 用它解析相对路径与找 `<slug>.media_id`）。
pub fn run_health(root: &Path, articles_dir: &Path) -> Result<HealthReport, AppError> {
    let collected = collect_articles(root)?;
    let skipped_dataless = collected.skipped_dataless;
    let articles = collected.articles;
    let statuses = crate::status::last_status_by_slug(articles_dir)?;
    let mut issues = Vec::new();
    let mut waiting = Vec::new();
    let mut clean = 0;

    for article in &articles {
        let has_media_id = article.with_extension("media_id").exists();
        // 单篇 preflight 返回 Err（文件在扫描后被删、frontmatter 坏掉）时，
        // 记成一条问题而不是让整次巡检中断。
        let report = match preflight_article(articles_dir, article) {
            Ok(report) => report,
            Err(error) => {
                issues.push(ArticleIssue {
                    article: article.clone(),
                    severity: Severity::Fail,
                    details: vec![format!("preflight 无法完成：{error}")],
                    has_media_id,
                });
                continue;
            }
        };

        let fails: Vec<String> = report
            .checks
            .iter()
            .filter(|check| check.status == "fail")
            .map(|check| format!("{}: {}", check.id, check.message))
            .collect();
        let warns: Vec<String> = report
            .checks
            .iter()
            .filter(|check| check.status == "warn")
            .map(|check| format!("{}: {}", check.id, check.message))
            .collect();

        if !fails.is_empty() {
            issues.push(ArticleIssue {
                article: article.clone(),
                severity: Severity::Fail,
                details: fails,
                has_media_id,
            });
        } else if !warns.is_empty() {
            issues.push(ArticleIssue {
                article: article.clone(),
                severity: Severity::Warn,
                details: warns,
                has_media_id,
            });
        } else {
            clean += 1;
        }

        if let Some(slug) = article.file_stem().and_then(|stem| stem.to_str()) {
            let media_path = article.with_extension("media_id");
            let media_id = if has_media_id {
                // 复用 `read_media_id_file`：dataless 占位符不读内容，按无 id 处理。
                crate::bundle::read_media_id_file(&media_path)
                    .ok()
                    .flatten()
            } else {
                None
            };
            // 判据只能是「本地记录了推送成功（`ready`），且之后再没有 `published`」。
            // 更宽松的「有 media_id 就算待发」会产生大量假报：作者通常在微信后台
            // 手动点发表，本地不会有 `published` 记录，于是每篇历史文章都会被列为
            // 「待发」。`status.jsonl` 里根本没有这个 slug 时也一样——无从判断，
            // 就不猜。
            // 状态取生效状态而非日志最后一行：推送成功后再渲染一次会追加
            // `rendered`，直接读最后一行会把 ready 目录里的待发稿抹掉。
            let effective = crate::status::effective_status_for_article(
                article,
                statuses.get(slug).map(String::as_str),
                media_id.as_deref(),
            );
            // `statuses.contains_key` 不能省：目录是 ready、有 media_id 但日志里
            // 压根没有这个 slug 的旧稿（2026-09 的 gzh-tools-roundup-2026）就是
            // 那类「无从判断」，不能靠目录名把它猜成待发。
            if has_media_id && statuses.contains_key(slug) && effective.as_deref() == Some("ready")
            {
                waiting.push(WaitingDraft {
                    slug: slug.to_owned(),
                    media_id: media_id.unwrap_or_default(),
                });
            }
        }
    }

    Ok(HealthReport {
        root: root.to_path_buf(),
        scanned: articles.len(),
        clean,
        issues,
        waiting,
        skipped_dataless,
    })
}

/// 给人看的报告。问题按「硬伤在前」排，草稿箱待发单独一节。
pub fn report_text(report: &HealthReport) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "health  {}  {} articles · {} clean · {} with issues\n",
        report.root.display(),
        report.scanned,
        report.clean,
        report.issues.len()
    ));
    if report.skipped_dataless > 0 {
        out.push_str(&format!(
            "⚠ skipped {} iCloud dataless files (not downloaded)\n",
            report.skipped_dataless
        ));
    }

    let mut ordered: Vec<&ArticleIssue> = report.issues.iter().collect();
    ordered.sort_by_key(|issue| (issue.severity != Severity::Fail, issue.article.clone()));
    for issue in ordered {
        match issue.severity {
            // 硬伤展开：这是要动手修的，得看见具体哪一项、为什么。
            Severity::Fail => {
                out.push_str(&format!(
                    "\n  ✗ {}{}\n",
                    issue.article.display(),
                    if issue.has_media_id {
                        "  [有 media_id，多半已发布]"
                    } else {
                        ""
                    }
                ));
                for detail in &issue.details {
                    out.push_str(&format!("      {detail}\n"));
                }
            }
            // 警告只点名：`layout_audit` 和 `cover_safe_zone` 的 message 都长，
            // 十几篇一起展开会把真正的硬伤挤出屏幕。看详情走 `preflight <article>`。
            Severity::Warn => {
                let ids: Vec<&str> = issue
                    .details
                    .iter()
                    .filter_map(|detail| detail.split(':').next())
                    .collect();
                out.push_str(&format!(
                    "\n  ⚠ {}  ({})\n",
                    issue.article.display(),
                    ids.join(", ")
                ));
            }
        }
    }

    // 全体共有的问题单独说一句：`layout_audit` 对每篇的完整 HTML 都会提一句
    // 「微信通常只需 body 片段」，11 篇里 11 篇命中时，逐篇看是没有信息量的。
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for issue in &report.issues {
        for detail in &issue.details {
            let id = detail.split(':').next().unwrap_or_default();
            *counts.entry(id).or_default() += 1;
        }
    }
    if !counts.is_empty() {
        let mut tally: Vec<(&str, usize)> = counts.into_iter().collect();
        tally.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
        let line: Vec<String> = tally
            .iter()
            .map(|(id, count)| format!("{id} ×{count}"))
            .collect();
        out.push_str(&format!("\n问题分布  {}\n", line.join(" · ")));
    }

    if !report.waiting.is_empty() {
        out.push_str(&format!(
            "\n本地记录为「已推送、未发表」{} 篇（若其实已发表，跑 moonpub mark-published <article> 补记）\n",
            report.waiting.len()
        ));
        for draft in &report.waiting {
            out.push_str(&format!(
                "  {}  media_id={}\n",
                draft.slug,
                if draft.media_id.is_empty() {
                    "(空)"
                } else {
                    draft.media_id.as_str()
                }
            ));
        }
    }

    if report.scanned == 0 {
        out.push_str("\n没有找到带 frontmatter 的文章；检查一下目录是否指对了\n");
        out.push_str("next: moonpub health <文章目录>");
        return out;
    }

    if report.issues.is_empty() && report.waiting.is_empty() {
        out.push_str("\nnext: 无需处理；要发下一批就跑 moonpub status 看阶段分布");
        return out;
    }

    out.push_str("\nnext: moonpub preflight <article.md> 看单篇完整清单");
    out.push_str("\nstep: 先修 ✗ 的硬伤，再决定草稿箱里那几篇要不要发");
    out
}

/// `--json` 版：给定时任务 / agent 读。
pub fn report_json(report: &HealthReport) -> String {
    let issues: Vec<serde_json::Value> = report
        .issues
        .iter()
        .map(|issue| {
            serde_json::json!({
                "article": issue.article.display().to_string(),
                "severity": issue.severity.as_str(),
                "details": issue.details,
            })
        })
        .collect();
    let waiting: Vec<serde_json::Value> = report
        .waiting
        .iter()
        .map(|draft| {
            serde_json::json!({
                "slug": draft.slug,
                "media_id": draft.media_id,
            })
        })
        .collect();
    let payload = serde_json::json!({
        "command": "health",
        "root": report.root.display().to_string(),
        "scanned": report.scanned,
        "clean": report.clean,
        "failed": report.issues.iter().filter(|i| i.severity == Severity::Fail).count(),
        "warned": report.issues.iter().filter(|i| i.severity == Severity::Warn).count(),
        "issues": issues,
        "waiting": waiting,
        "skipped_dataless": report.skipped_dataless,
    });
    serde_json::to_string_pretty(&payload)
        .unwrap_or_else(|error| format!("{{\"serialization_error\":\"{error}\"}}"))
}

/// 状态表里每个 slug 的最新一条记录。抽成独立函数是为了让测试能直接喂数据。
pub fn statuses_by_slug(pairs: Vec<(String, String)>) -> BTreeMap<String, String> {
    pairs.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("moonpub-health-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(path: &Path, content: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, content).unwrap();
    }

    fn article(title: &str) -> String {
        format!("---\ntitle: \"{title}\"\ndigest: 摘要\n---\n\n# {title}\n\n正文\n")
    }

    #[test]
    fn collects_only_markdown_with_frontmatter() {
        let root = temp_root("collect");
        write(&root.join("a.md"), &article("A"));
        write(&root.join("BACKLOG.md"), "# 只是索引\n\n没有 frontmatter\n");
        write(&root.join("sub/b.md"), &article("B"));
        write(&root.join("sub/c.png"), "png");

        let found = collect_articles(&root).unwrap();
        let names: Vec<String> = found
            .articles
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().to_string())
            .collect();
        assert_eq!(names, vec!["a.md", "b.md"]);
        assert_eq!(found.skipped_dataless, 0);

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn skips_the_noise_directories() {
        let root = temp_root("skip");
        write(&root.join("target/x.md"), &article("X"));
        write(&root.join("node_modules/y.md"), &article("Y"));
        write(&root.join(".git/z.md"), &article("Z"));
        write(&root.join("real.md"), &article("Real"));

        let found = collect_articles(&root).unwrap();
        assert_eq!(
            found.articles.len(),
            1,
            "只有 real.md 该被收：{:?}",
            found.articles
        );

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn frontmatter_detection_tolerates_bom_and_leading_blank_lines() {
        let root = temp_root("bom");
        write(&root.join("bom.md"), "\u{feff}---\ntitle: t\n---\n正文\n");
        write(&root.join("blank.md"), "\n\n---\ntitle: t\n---\n正文\n");
        write(&root.join("plain.md"), "正文开头没有 frontmatter\n");

        let found = collect_articles(&root).unwrap();
        assert_eq!(
            found.articles.len(),
            2,
            "BOM 和空行开头都该认：{:?}",
            found.articles
        );

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn an_unrendered_article_shows_up_as_a_hard_failure() {
        let root = temp_root("fail");
        write(&root.join("demo.md"), &article("Demo"));

        let report = run_health(&root, &root).unwrap();

        assert_eq!(report.scanned, 1);
        assert_eq!(report.clean, 0);
        assert_eq!(report.issues.len(), 1);
        assert_eq!(report.issues[0].severity, Severity::Fail);
        assert!(
            report.issues[0]
                .details
                .iter()
                .any(|d| d.starts_with("html:")),
            "缺 HTML 必须被点名：{:?}",
            report.issues[0].details
        );
        assert!(report.needs_attention());

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn an_empty_directory_reports_zero_instead_of_failing() {
        let root = temp_root("empty");
        let report = run_health(&root, &root).unwrap();

        assert_eq!(report.scanned, 0);
        assert!(!report.needs_attention());
        assert!(report_text(&report).contains("没有找到带 frontmatter 的文章"));

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_draft_recorded_as_ready_and_never_published_is_waiting() {
        let root = temp_root("waiting");
        write(&root.join("demo.md"), &article("Demo"));
        write(&root.join("demo.media_id"), "100019525\n");
        let store = root.join(".moonpub");
        fs::create_dir_all(&store).unwrap();
        fs::write(
            store.join("status.jsonl"),
            "{\"slug\":\"demo\",\"status\":\"ready\",\"detail\":\"100019525\"}\n",
        )
        .unwrap();

        let report = run_health(&root, &root).unwrap();

        assert_eq!(report.waiting.len(), 1);
        assert_eq!(report.waiting[0].slug, "demo");
        assert_eq!(report.waiting[0].media_id, "100019525");

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_ready_draft_rerendered_is_still_waiting() {
        // 2026-12-24 factseal-intro：推送成功（ready）后又渲染一次，日志追加
        // `rendered`。最后一行不是 ready，但包还在 ready 目录、有 media_id——
        // 它仍是待发稿，不能从清单里消失。
        let root = temp_root("rerendered");
        write(&root.join("Articles/ready/demo.md"), &article("Demo"));
        write(&root.join("Articles/ready/demo.media_id"), "100020904\n");
        let store = root.join(".moonpub");
        fs::create_dir_all(&store).unwrap();
        fs::write(
            store.join("status.jsonl"),
            "{\"slug\":\"demo\",\"status\":\"ready\",\"detail\":\"100020904\"}\n\
             {\"slug\":\"demo\",\"status\":\"rendered\",\"detail\":\"\"}\n",
        )
        .unwrap();

        let report = run_health(&root, &root).unwrap();

        assert_eq!(report.waiting.len(), 1, "waiting: {:?}", report.waiting);
        assert_eq!(report.waiting[0].slug, "demo");
        assert_eq!(report.waiting[0].media_id, "100020904");

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_media_id_alone_does_not_make_a_draft_waiting() {
        // 曾经的假报：作者在微信后台手动点发表，本地永远没有 `published` 记录，
        // 于是 18 篇文章里 12 篇被列成「待发」。没有 `ready` 记录就是无从判断。
        let root = temp_root("no-record");
        write(&root.join("demo.md"), &article("Demo"));
        write(&root.join("demo.media_id"), "100019525\n");

        let report = run_health(&root, &root).unwrap();

        assert!(
            report.waiting.is_empty(),
            "没有 ready 记录就不该猜「待发」：{:?}",
            report.waiting
        );

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_ready_dir_file_without_a_status_record_is_not_guessed_as_waiting() {
        // 目录名是 ready、media_id 也在，但 status.jsonl 里没这个 slug：
        // 历史遗留稿无从判断，不能靠目录名猜「待发」。
        let root = temp_root("ready-no-record");
        write(&root.join("Articles/ready/demo.md"), &article("Demo"));
        write(&root.join("Articles/ready/demo.media_id"), "100019525\n");

        let report = run_health(&root, &root).unwrap();

        assert!(
            report.waiting.is_empty(),
            "没有日志记录就不该猜「待发」：{:?}",
            report.waiting
        );

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_published_article_is_not_waiting() {
        let root = temp_root("published");
        write(&root.join("demo.md"), &article("Demo"));
        write(&root.join("demo.media_id"), "100019525\n");
        let store = root.join(".moonpub");
        fs::create_dir_all(&store).unwrap();
        fs::write(
            store.join("status.jsonl"),
            "{\"slug\":\"demo\",\"status\":\"ready\",\"detail\":\"100019525\"}\n\
             {\"slug\":\"demo\",\"status\":\"published\",\"detail\":\"pub-1\"}\n",
        )
        .unwrap();

        let report = run_health(&root, &root).unwrap();

        assert!(
            report.waiting.is_empty(),
            "已标记 published 的不该再进待发清单：{:?}",
            report.waiting
        );

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn earlier_ready_status_does_not_override_a_later_published_one() {
        // 追加日志里同一篇会写多行，只有最后一条算数。顺序写反了就是假警。
        let statuses = statuses_by_slug(vec![
            ("demo".to_owned(), "ready".to_owned()),
            ("demo".to_owned(), "published".to_owned()),
        ]);
        assert_eq!(statuses.get("demo").map(String::as_str), Some("published"));
    }

    #[test]
    fn strict_failures_ignore_warnings() {
        let report = HealthReport {
            root: PathBuf::from("writing/articles"),
            scanned: 2,
            clean: 1,
            issues: vec![ArticleIssue {
                article: PathBuf::from("a.md"),
                severity: Severity::Warn,
                details: vec!["layout_audit: 只是警告".to_owned()],
                has_media_id: false,
            }],
            waiting: Vec::new(),
            skipped_dataless: 0,
        };

        assert!(
            report.failed_details().is_empty(),
            "warn 不该让 --strict 失败"
        );
        assert!(!report.needs_attention());
    }

    #[test]
    fn json_payload_carries_counts_and_both_sections() {
        let report = HealthReport {
            root: PathBuf::from("writing/articles"),
            scanned: 3,
            clean: 1,
            issues: vec![
                ArticleIssue {
                    article: PathBuf::from("a.md"),
                    severity: Severity::Fail,
                    details: vec!["html: rendered HTML missing".to_owned()],
                    has_media_id: false,
                },
                ArticleIssue {
                    article: PathBuf::from("b.md"),
                    severity: Severity::Warn,
                    details: vec!["cover: 缺封面".to_owned()],
                    has_media_id: false,
                },
            ],
            waiting: vec![WaitingDraft {
                slug: "c".to_owned(),
                media_id: "100019525".to_owned(),
            }],
            skipped_dataless: 2,
        };

        let json = report_json(&report);
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed["command"], "health");
        assert_eq!(parsed["scanned"], 3);
        assert_eq!(parsed["clean"], 1);
        assert_eq!(parsed["failed"], 1);
        assert_eq!(parsed["warned"], 1);
        assert_eq!(parsed["skipped_dataless"], 2);
        assert_eq!(parsed["issues"].as_array().unwrap().len(), 2);
        assert_eq!(parsed["waiting"][0]["slug"], "c");
    }

    #[test]
    fn text_report_lists_hard_failures_before_warnings() {
        let report = HealthReport {
            root: PathBuf::from("writing/articles"),
            scanned: 2,
            clean: 0,
            issues: vec![
                ArticleIssue {
                    article: PathBuf::from("warn.md"),
                    severity: Severity::Warn,
                    details: vec!["cover: 缺封面".to_owned()],
                    has_media_id: false,
                },
                ArticleIssue {
                    article: PathBuf::from("fail.md"),
                    severity: Severity::Fail,
                    details: vec!["html: missing".to_owned()],
                    has_media_id: false,
                },
            ],
            waiting: Vec::new(),
            skipped_dataless: 0,
        };

        let text = report_text(&report);
        let fail_at = text.find("fail.md").expect("fail article listed");
        let warn_at = text.find("warn.md").expect("warn article listed");
        assert!(fail_at < warn_at, "硬伤必须排在警告前面：\n{text}");
        assert!(text.contains("moonpub preflight"));
        assert!(
            !text.contains("skipped"),
            "没跳过时不该多出警告行：\n{text}"
        );
    }

    /// 闭包标记的 dataless 文件/目录不计入文章，只进 skipped_dataless。
    #[test]
    fn walk_skips_dataless_files_and_directories_and_counts_them() {
        let root = temp_root("dataless-walk");
        write(&root.join("a.md"), &article("A"));
        write(&root.join("b.md"), &article("B"));
        write(&root.join("sub/c.md"), &article("C"));
        write(&root.join("skipdir/d.md"), &article("D"));

        let found = collect_articles_skipping(&root, |path| {
            matches!(
                path.file_name().and_then(|name| name.to_str()),
                Some("b.md" | "skipdir")
            )
        })
        .unwrap();

        let names: Vec<String> = found
            .articles
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().to_string())
            .collect();
        assert_eq!(names, vec!["a.md", "c.md"]);
        assert_eq!(found.skipped_dataless, 2);

        // 根目录本身是占位符：整次扫描空结果 + 计数 1（不递归）。
        let whole = collect_articles_skipping(&root, |_| true).unwrap();
        assert!(whole.articles.is_empty());
        assert_eq!(whole.skipped_dataless, 1);
        // 普通临时文件不是 dataless：默认入口计数恒为 0。
        assert_eq!(collect_articles(&root).unwrap().skipped_dataless, 0);

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn text_report_warns_about_skipped_dataless_files() {
        let report = HealthReport {
            root: PathBuf::from("writing/articles"),
            scanned: 0,
            clean: 0,
            issues: Vec::new(),
            waiting: Vec::new(),
            skipped_dataless: 5,
        };

        let text = report_text(&report);

        assert!(
            text.contains("⚠ skipped 5 iCloud dataless files (not downloaded)"),
            "{text}"
        );
    }
}
