use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use fs2::FileExt;

use crate::bundle::{ArticleBundle, ArticleStage, read_media_id};
use crate::error::AppError;
use crate::json_util::escape_json;

pub struct StatusFileEntry {
    pub file: String,
    pub slug: String,
    pub latest_status: Option<String>,
    pub latest_detail: Option<String>,
    /// 同目录下是否已经有 `<slug>.html`。用来判断「该渲染」还是「该检查」，
    /// 不能只看 `latest_status`——状态日志可能缺、可能过期。
    pub has_html: bool,
    /// `<slug>.media_id` 的内容：文章已经推到微信草稿箱时才有。
    ///
    /// 必须独立于 `latest_status` 读盘。状态日志是**追加**的：`push` 写一条
    /// `ready + media_id`，之后用户改错字再 `render`，又追加一条 `rendered + 空`。
    /// 只看最新一条的话，一篇已经躺在草稿箱里的文章会显示成 `[rendered]`——
    /// 用户既不知道它已经推过，也拿不到 `update-draft` / `delete-draft` 要的 id。
    pub media_id: Option<String>,
}

pub struct StatusStageReport {
    pub stage: String,
    pub files: Vec<StatusFileEntry>,
    /// 该阶段目录里被跳过的 iCloud dataless 占位符数量（内容未下载到本机，不读）。
    pub skipped_dataless: usize,
}

pub fn status(root: &Path) -> Result<String, AppError> {
    let stages = status_report(root)?;
    Ok(format_status(&stages))
}

pub fn status_report(root: &Path) -> Result<Vec<StatusStageReport>, AppError> {
    let articles_dir = root.join("Articles");
    let statuses = read_statuses(root).unwrap_or_default();
    let mut stages = Vec::new();

    for stage in ["drafts", "ready", "published"] {
        let dir = articles_dir.join(stage);
        let (files, skipped_dataless) = list_markdown_files(&dir, &statuses)?;
        stages.push(StatusStageReport {
            stage: stage.to_owned(),
            files,
            skipped_dataless,
        });
    }

    Ok(stages)
}

pub fn check_article(articles_dir: &Path, article: &Path) -> Result<String, AppError> {
    let article = crate::article::resolve_article_path(articles_dir, article);
    if article.extension().and_then(|ext| ext.to_str()) != Some("md") {
        return Err(AppError::InvalidArticlePath(article));
    }

    let bundle = ArticleBundle::from_markdown(&article)?;
    Ok(bundle.report(articles_dir))
}

pub fn check_article_bundle(
    articles_dir: &Path,
    article: &Path,
) -> Result<ArticleBundle, AppError> {
    let article = crate::article::resolve_article_path(articles_dir, article);
    if article.extension().and_then(|ext| ext.to_str()) != Some("md") {
        return Err(AppError::InvalidArticlePath(article));
    }

    ArticleBundle::from_markdown(&article)
}

fn status_store_path(articles_dir: &Path) -> PathBuf {
    articles_dir.join(".moonpub").join("status.jsonl")
}

/// 写锁挂在独立的 `.lock` 文件上，而不是 `status.jsonl` 本身：
/// 读者（`status` / `check`）从不拿锁，不会被写者卡住；写者之间靠这把
/// 跨进程独占锁串行，整行 append 不会和另一条命令交错出半行。
fn status_store_lock_path(articles_dir: &Path) -> PathBuf {
    articles_dir.join(".moonpub").join("status.jsonl.lock")
}

/// Return the stage name ("drafts" | "ready" | "published") if the dir ends with one.
pub fn dir_stage(dir: &Path) -> Option<&str> {
    ArticleStage::from_dir(dir).map(ArticleStage::as_str)
}

pub fn add_status(
    articles_dir: &Path,
    slug: &str,
    status: &str,
    detail: &str,
) -> Result<String, AppError> {
    let path = status_store_path(articles_dir);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|source| AppError::Io {
            path: parent.to_path_buf(),
            source,
        })?;
    }
    let line = format!(
        "{{\"slug\":\"{}\",\"status\":\"{}\",\"detail\":\"{}\"}}",
        escape_json(slug),
        status,
        detail
    );

    // 拿锁 → 追加 → 释放（guard drop）。锁文件常驻，永远是同一个 inode，
    // 否则「删了再建」会让两个进程各锁一把、同时写。
    let lock_path = status_store_lock_path(articles_dir);
    // 用一个内部作用域：guard 离开作用域时 fs2 的锁随 fd 关闭自动释放，
    // 成功/失败路径都一样，不需要显式 unlock（std 的 File::unlock 要 1.89，
    // 本项目 MSRV 是 1.88）。
    let result = {
        let guard = OpenOptions::new()
            .create(true)
            .write(true)
            // 锁文件必须常驻同一个 inode：truncate 会清内容（虽然我们不写它，
            // 但明确声明不截断），删了重建会让两个进程各锁一把、同时写。
            .truncate(false)
            .open(&lock_path)
            .map_err(|source| AppError::Io {
                path: lock_path.clone(),
                source,
            })?;
        // 阻塞等待而不是 try_lock：两条命令撞车时，让后到的排一下队，而不是
        // 直接失败——用户手动 push 和定时 push 同时发生是正常的。
        guard.lock_exclusive().map_err(|source| AppError::Io {
            path: lock_path.clone(),
            source,
        })?;

        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .map_err(|source| AppError::Io {
                path: path.clone(),
                source,
            })?;
        writeln!(file, "{line}").map_err(|source| AppError::Io {
            path: path.clone(),
            source,
        })?;
        // append 已在内核层保证每次 write 落在文件末尾；这里再 flush 一次，
        // 确保别的进程在锁释放后立刻读能看到完整一行。
        file.flush().map_err(|source| AppError::Io {
            path: path.clone(),
            source,
        })?;
        Ok::<(), AppError>(())
    };
    result?;

    Ok(format!("{slug}: {status}"))
}

/// 记一条状态，失败时返回一行可直接拼进结果的提示；成功返回空串。
///
/// 状态写失败不该让「已经推到草稿箱」的这轮运行失败——但也不该完全没声音。
/// 四个调用点以前都是 `let _ = add_status(...)`，结果是 `moonpub status`
/// 少一条、用户以为命令没执行到那一步。同一处收尾里的 `provenance::write`
/// 失败是硬错误，状态却一声不吭，这个不对称本身就是信号。
pub fn add_status_note(articles_dir: &Path, slug: &str, status: &str, detail: &str) -> String {
    match add_status(articles_dir, slug, status, detail) {
        Ok(_) => String::new(),
        Err(e) => format!("\n  ⚠ 状态未记录（{e}）——`moonpub status` 不会显示 {slug} 的这一步"),
    }
}

fn read_statuses(articles_dir: &Path) -> Result<Vec<(String, String, String)>, AppError> {
    read_statuses_skipping(articles_dir, crate::system::is_dataless_placeholder)
}

/// 同 [`read_statuses`]，dataless 判定可注入。
///
/// 状态日志是 iCloud 占位符时与文件缺失同语义：不读内容（避免触发下载），
/// 按「还没有状态记录」返回空列表。
fn read_statuses_skipping(
    articles_dir: &Path,
    is_dataless: impl Fn(&Path) -> bool,
) -> Result<Vec<(String, String, String)>, AppError> {
    let path = status_store_path(articles_dir);
    if is_dataless(&path) || !path.exists() {
        return Ok(Vec::new());
    }
    let content = fs::read_to_string(&path).map_err(|source| AppError::Io {
        path: path.clone(),
        source,
    })?;
    let mut statuses = Vec::new();
    for line in content.lines().filter(|l| {
        let trimmed = l.trim();
        // 写者用独占锁保证整行落盘，读者不拿锁也不会阻塞；但读者可能恰好
        // 撞上写入的瞬间，读到只有半行的内容。完整的 JSONL 行一定以 `}` 结尾，
        // 跳过半行比把它当成「slug 为空」的状态更诚实。
        !trimmed.is_empty() && trimmed.ends_with('}')
    }) {
        let slug = crate::json_util::extract_json_string(line, "slug").unwrap_or_default();
        let status = crate::json_util::extract_json_string(line, "status").unwrap_or_default();
        let detail = crate::json_util::extract_json_string(line, "detail").unwrap_or_default();
        if !slug.is_empty() {
            statuses.push((slug, status, detail));
        }
    }
    Ok(statuses)
}

/// 每个 slug 的最后一条状态。
///
/// `status.jsonl` 是追加日志，同一篇会写多行（渲染一次、推送一次、发表一次）；
/// 巡检只关心「现在停在哪一步」，所以后来的覆盖先前的。这里复用 `read_statuses`
/// 而不是重新解析：半行跳过、字段提取这些坑只能有一份实现。
pub fn last_status_by_slug(
    articles_dir: &Path,
) -> Result<std::collections::BTreeMap<String, String>, AppError> {
    let mut map = std::collections::BTreeMap::new();
    for (slug, status, _detail) in read_statuses(articles_dir)? {
        map.insert(slug, status);
    }
    Ok(map)
}

fn list_markdown_files(
    dir: &Path,
    statuses: &[(String, String, String)],
) -> Result<(Vec<StatusFileEntry>, usize), AppError> {
    list_markdown_files_skipping(dir, statuses, crate::system::is_dataless_placeholder)
}

/// 同 [`list_markdown_files`]，dataless 判定可注入（单测用闭包模拟 iCloud 占位符）。
///
/// 只统计被跳过的 `.md` 占位符；目录本身是占位符时按空目录 + 计数 1 处理。
/// 目录读不了时沿用 `system::read_dir_skipping` 的软失败口径：空列表、计数 0。
fn list_markdown_files_skipping(
    dir: &Path,
    statuses: &[(String, String, String)],
    is_dataless: impl Fn(&Path) -> bool,
) -> Result<(Vec<StatusFileEntry>, usize), AppError> {
    if is_dataless(dir) {
        return Ok((Vec::new(), 1));
    }
    if !dir.exists() {
        return Ok((Vec::new(), 0));
    }

    let (paths, skipped_dataless) = crate::system::read_dir_skipping(dir, |path| {
        is_dataless(path) && path.extension().and_then(|ext| ext.to_str()) == Some("md")
    });
    let mut files = Vec::new();
    for path in paths {
        if path.extension().and_then(|ext| ext.to_str()) != Some("md") {
            continue;
        }
        let Some(file) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let file = file.to_owned();
        let slug = file.trim_end_matches(".md").to_owned();
        let media_id = read_media_id(dir, &slug)?;
        let latest = statuses
            .iter()
            .rev()
            .find(|(entry_slug, _, _)| entry_slug == &slug);
        let (latest_status, latest_detail) =
            effective_status_for_stage(dir, latest.cloned(), media_id.as_deref());
        let has_html = path.with_extension("html").exists();
        files.push(StatusFileEntry {
            file,
            slug,
            latest_status,
            latest_detail,
            has_html,
            media_id,
        });
    }

    files.sort_by(|left, right| left.file.cmp(&right.file));
    Ok((files, skipped_dataless))
}

/// 单篇文章的生效状态：日志最后一条，叠加所在目录与 `media_id` 的文件事实。
///
/// 供巡检（`health`）判「草稿箱待发」复用，口径与 `moonpub status` 展示一致：
/// 推送成功（`ready`）之后重新渲染会往日志追加 `rendered`，只看日志最后一行，
/// 这篇躺在 ready 目录、has media_id 的待发稿就会从待发清单里消失。
pub fn effective_status_for_article(
    article: &Path,
    latest_status: Option<&str>,
    media_id: Option<&str>,
) -> Option<String> {
    let dir = article.parent().unwrap_or_else(|| Path::new(""));
    let latest = latest_status.map(|status| (String::new(), status.to_owned(), String::new()));
    effective_status_for_stage(dir, latest, media_id).0
}

/// ready / published 阶段的真实状态，比状态日志更可信。
///
/// 状态日志只是「最近一次命令写了什么」，而一个包在不在 ready / published 目录、
/// 有没有 media_id，是文件系统说了算——日志缺了、搬过目录、`.moonpub` 被删，
/// 都不该让文章看起来像没推进过。drafts 阶段没有隐含状态，只有日志可依，
/// 所以那里的 media_id 单独挂在 `StatusFileEntry::media_id` 上，不冒充状态。
fn effective_status_for_stage(
    dir: &Path,
    latest: Option<(String, String, String)>,
    media_id: Option<&str>,
) -> (Option<String>, Option<String>) {
    let Some(stage) = dir_stage(dir) else {
        return match latest {
            Some((_, status, detail)) => (Some(status), empty_string_as_none(detail)),
            None => (None, None),
        };
    };

    let fallback = match stage {
        "ready" => Some(("ready".to_owned(), media_id.map(str::to_owned))),
        "published" => Some(("published".to_owned(), media_id.map(str::to_owned))),
        _ => None,
    };

    let Some((_, status, detail)) = latest else {
        return split_status_detail(fallback);
    };

    let status_matches_stage = matches!(
        (stage, status.as_str()),
        ("ready", "ready" | "published") | ("published", "published")
    );
    if status_matches_stage {
        return (Some(status), empty_string_as_none(detail));
    }

    split_status_detail(fallback.or(Some((status, empty_string_as_none(detail)))))
}

fn split_status_detail(
    status: Option<(String, Option<String>)>,
) -> (Option<String>, Option<String>) {
    match status {
        Some((status, detail)) => (Some(status), detail),
        None => (None, None),
    }
}

fn empty_string_as_none(value: String) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

/// 建议的下一步：`(command, 一句话说明)`。
///
/// 文本输出（`status` / `workspace`）和 JSON（`next_command` / `next_step`）
/// 共用这一份判断，避免两处各长出一个口径、慢慢漂移。
pub(crate) fn next_action(stages: &[StatusStageReport]) -> (String, &'static str) {
    let first_draft = stages
        .iter()
        .find(|stage| stage.stage == "drafts")
        .and_then(|stage| stage.files.first());
    let first_ready = stages
        .iter()
        .find(|stage| stage.stage == "ready")
        .and_then(|stage| stage.files.first());
    let first_published = stages
        .iter()
        .find(|stage| stage.stage == "published")
        .and_then(|stage| stage.files.first());

    if let Some(file) = first_draft {
        // 四段阶梯，与 `ArticleBundle::next_step()` 逐段对齐：
        // 缺 html → render；没 media_id → check；有 media_id → preview。
        // 少一段就会指错路——只看 `has_html` 的话，一篇已经躺在草稿箱里的文章
        // 永远停在 `check`，而 `check` 自己会说「下一步 preview」。
        if !file.has_html {
            (
                format!("moonpub render Articles/drafts/{}", file.file),
                "render the article to generate html and draft.json",
            )
        } else if file.media_id.is_some() {
            (
                format!("moonpub preview Articles/drafts/{}", file.file),
                "the article is already in the WeChat draft box; review the preview or update it with its media_id",
            )
        } else {
            (
                format!("moonpub check Articles/drafts/{}", file.file),
                "inspect the first draft article and continue preview or push",
            )
        }
    } else if let Some(file) = first_ready {
        (
            format!("moonpub check Articles/ready/{}", file.file),
            "inspect the first ready article and continue preview or publish",
        )
    } else if let Some(file) = first_published {
        (
            format!("moonpub check Articles/published/{}", file.file),
            "inspect the latest published bundle or start a new article",
        )
    } else {
        (
            "moonpub new \"你的第一篇文章\"".to_owned(),
            "create your first article draft to start the workflow",
        )
    }
}

/// 文本版清单。
///
/// 每条都打印 **工作区相对路径**（`Articles/drafts/x.md`），不是裸文件名：
/// 此前打印的是 `x.md`，用户照着敲 `moonpub render x.md` 会得到
/// `No such file or directory`——工具自己印出的名字不是自己的合法参数。
/// 同一个工作区里 `--json` 早就有可执行的 `next_command`，文本版却没有，
/// 于是「机器拿到的信息比人拿到的更有用」，这里把两端对齐。
///
/// 已推送的文章在状态标注后面再跟一段 `media_id: <id>`：`update-draft` /
/// `delete-draft` 都要这个 id，而它是工具自己生成的、用户没法凭记忆敲出来。
/// 位置排在第一条状态标注之后，仍然满足「作者可照抄的第一个 token 是路径」。
fn format_status(stages: &[StatusStageReport]) -> String {
    let mut output = String::new();
    for stage in stages {
        output.push_str(&format!("-- {} --\n", stage.stage));
        if stage.files.is_empty() {
            output.push_str("  (empty)\n");
        } else {
            for file in &stage.files {
                let latest = match (&file.latest_status, &file.latest_detail) {
                    (Some(status), Some(detail)) => format!(" [{status}] {detail}"),
                    (Some(status), None) => format!(" [{status}]"),
                    _ => String::new(),
                };
                let media = match &file.media_id {
                    Some(id) => format!(" media_id: {id}"),
                    None => String::new(),
                };
                output.push_str(&format!(
                    "  Articles/{}/{}{}{}\n",
                    stage.stage, file.file, latest, media
                ));
            }
        }
        if stage.skipped_dataless > 0 {
            output.push_str(&format!(
                "  ⚠ skipped {} iCloud dataless files (not downloaded)\n",
                stage.skipped_dataless
            ));
        }
    }
    let (next_command, next_step) = next_action(stages);
    output.push_str(&format!("next: {next_command}\n"));
    output.push_str(&format!("step: {next_step}"));
    output.trim_end().to_owned()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use crate::status::{check_article, dir_stage, status, status_report};
    use crate::test_helpers::{create_file, temp_root};

    #[test]
    fn status_note_is_silent_when_the_record_lands() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("status-note-ok")?;

        let note = super::add_status_note(&root, "a", "rendered", "");

        assert_eq!(note, "", "写成功时不能往正常输出里塞噪音");
        Ok(())
    }

    #[test]
    fn status_note_speaks_up_when_the_record_cannot_be_written()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("status-note-fail")?;
        // `.moonpub` 要建在这上面：把一个普通文件当目录用，create_dir_all 必然失败。
        let not_a_dir = root.join("blocker");
        create_file(&not_a_dir, "x")?;

        let note = super::add_status_note(&not_a_dir, "a", "rendered", "");

        // 以前这里是 `let _ = add_status(...)`：状态没记下，输出里一个字都没有，
        // 用户只会觉得 `moonpub status` 莫名其妙少了这一步。
        assert!(note.contains("状态未记录"), "{note}");
        assert!(note.contains('a'), "要说清是哪一篇: {note}");
        Ok(())
    }

    #[test]
    fn status_lists_markdown_files_by_stage() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("status")?;
        create_file(&root.join("Articles/drafts/a.md"), "")?;
        create_file(&root.join("Articles/drafts/a.html"), "")?;
        create_file(&root.join("Articles/published/z.md"), "")?;

        let output = status(&root)?;

        assert!(output.contains("-- drafts --"));
        assert!(output.contains("  Articles/drafts/a.md"));
        assert!(output.contains("-- ready --"));
        assert!(output.contains("  (empty)"));
        assert!(output.contains("-- published --"));
        assert!(output.contains("  Articles/published/z.md"));

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    /// 清单里打印出来的那一行，必须是它自己下一条命令的合法参数。
    ///
    /// 此前打印的是裸文件名 `a.md`，用户照着敲 `moonpub render a.md` 会得到
    /// `No such file or directory`——工具印出的名字在工具自己的解析里不成立。
    #[test]
    fn status_text_prints_paths_that_are_valid_arguments() -> Result<(), Box<dyn std::error::Error>>
    {
        let root = temp_root("status-usable")?;
        create_file(&root.join("Articles/drafts/带标注.md"), "# 标题\n\n正文\n")?;
        create_file(&root.join("Articles/drafts/无标注.md"), "# 标题\n\n正文\n")?;
        create_file(
            &root.join(".moonpub/status.jsonl"),
            "{\"slug\":\"带标注\",\"status\":\"rendered\",\"detail\":\"ok\"}\n",
        )?;

        let output = status(&root)?;
        let mut checked = 0;
        for line in output
            .lines()
            .map(str::trim_start)
            .filter(|line| line.starts_with("Articles/"))
        {
            // 状态标注（`[rendered] ok`）排在路径之后，取第一个空白前的部分。
            let printed = line.split_whitespace().next().expect("清单行不可能为空");
            check_article(&root, Path::new(printed))?;
            checked += 1;
        }
        assert_eq!(checked, 2, "清单里应有两条文章路径：{output}");

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    /// 未渲染的草稿，推荐的下一步必须是 `render`。
    ///
    /// 此前一律推 `check`，而 `check` 对空包只会回 `publishable: no` ——
    /// 工具把人送到一个不能推进任何东西的地方，等于让人再猜一次。
    #[test]
    fn status_text_recommends_render_before_check() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("status-next-render")?;
        create_file(&root.join("Articles/drafts/未渲染.md"), "# 标题\n")?;

        let output = status(&root)?;
        assert!(
            output.contains("next: moonpub render Articles/drafts/未渲染.md"),
            "{output}"
        );

        // 渲染之后才轮到检查。
        create_file(&root.join("Articles/drafts/未渲染.html"), "<p>x</p>")?;
        let output = status(&root)?;
        assert!(
            output.contains("next: moonpub check Articles/drafts/未渲染.md"),
            "{output}"
        );

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    /// 空工作区不能只回三行 `(empty)` 就把人晾在那儿。
    #[test]
    fn status_text_gives_next_step_when_workspace_is_empty()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("status-empty-next")?;

        let output = status(&root)?;

        assert!(output.contains("next: moonpub new"), "缺少下一步：{output}");
        assert!(!output.contains("next: moonpub check"), "{output}");
        assert!(output.contains("step: "), "缺少说明：{output}");

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn status_report_includes_latest_status_metadata() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("status-report")?;
        create_file(&root.join("Articles/drafts/a.md"), "")?;
        create_file(
            &root.join(".moonpub/status.jsonl"),
            "{\"slug\":\"a\",\"status\":\"ready\",\"detail\":\"confirmed\"}\n",
        )?;

        let report = status_report(&root)?;
        let drafts = report
            .iter()
            .find(|stage| stage.stage == "drafts")
            .expect("drafts stage");
        let entry = drafts
            .files
            .iter()
            .find(|file| file.slug == "a")
            .expect("draft entry");

        assert_eq!(entry.file, "a.md");
        assert_eq!(entry.latest_status.as_deref(), Some("ready"));
        assert_eq!(entry.latest_detail.as_deref(), Some("confirmed"));

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn status_report_prefers_ready_stage_over_stale_rendered_status()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("status-stage-fallback")?;
        create_file(&root.join("Articles/ready/a.md"), "")?;
        create_file(&root.join("Articles/ready/a.media_id"), "media-123")?;
        create_file(
            &root.join(".moonpub/status.jsonl"),
            "{\"slug\":\"a\",\"status\":\"rendered\",\"detail\":\"\"}\n",
        )?;

        let report = status_report(&root)?;
        let ready = report
            .iter()
            .find(|stage| stage.stage == "ready")
            .expect("ready stage");
        let entry = ready
            .files
            .iter()
            .find(|file| file.slug == "a")
            .expect("ready entry");

        assert_eq!(entry.latest_status.as_deref(), Some("ready"));
        assert_eq!(entry.latest_detail.as_deref(), Some("media-123"));

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    /// 已经推到微信草稿箱的草稿，清单里必须把 id 摆出来，下一步必须往前走。
    ///
    /// 此前 `drafts` 阶段根本不读 `.media_id`，一篇推过的文章显示成 `[rendered]`，
    /// 和「只渲染过、还没推」长得一模一样；`update-draft` / `delete-draft` 要的
    /// 那个 id 是工具自己生成的，用户没法凭记忆敲出来。
    #[test]
    fn status_text_shows_the_media_id_of_a_pushed_draft() -> Result<(), Box<dyn std::error::Error>>
    {
        let root = temp_root("status-pushed")?;
        create_file(&root.join("Articles/drafts/已推.md"), "# 标题\n")?;
        create_file(&root.join("Articles/drafts/已推.html"), "<p>x</p>")?;
        create_file(&root.join("Articles/drafts/已推.media_id"), "R1LkThumb\n")?;
        // 真实顺序：push 写 ready + id，用户改错字再 render，追加一条空 detail。
        create_file(
            &root.join(".moonpub/status.jsonl"),
            "{\"slug\":\"已推\",\"status\":\"ready\",\"detail\":\"R1LkThumb\"}\n\
             {\"slug\":\"已推\",\"status\":\"rendered\",\"detail\":\"\"}\n",
        )?;

        let output = status(&root)?;

        assert!(
            output.contains("media_id: R1LkThumb"),
            "清单没给出 media_id，用户没法 update-draft：{output}"
        );
        assert!(
            output.contains("next: moonpub preview Articles/drafts/已推.md"),
            "已推送的文章下一步不该还是 check：{output}"
        );
        assert!(
            !output.contains("next: moonpub push"),
            "已经推送过又推 push，会把 media_id 换掉：{output}"
        );

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    /// 空文件不算「已推送」。
    ///
    /// `fs::write` 中途失败会留下空文件。把它当 id 用，`delete-draft ""` 报的错
    /// 跟真实原因毫无关系；当成「已推送」又会让下一步建议跳到 `preview`——
    /// 而那条路其实还没走完。
    #[test]
    fn an_empty_media_id_file_is_not_a_pushed_article() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("status-empty-media-id")?;
        create_file(&root.join("Articles/drafts/半截.md"), "# 标题\n")?;
        create_file(&root.join("Articles/drafts/半截.html"), "<p>x</p>")?;
        create_file(&root.join("Articles/drafts/半截.media_id"), "  \n")?;

        let output = status(&root)?;

        assert!(
            !output.contains("media_id:"),
            "空文件不该被当成 id：{output}"
        );
        assert!(
            output.contains("next: moonpub check Articles/drafts/半截.md"),
            "没推成还是该走 check：{output}"
        );

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn check_reports_missing_bundle_parts() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("check")?;
        create_file(&root.join("Articles/drafts/demo.md"), "")?;
        create_file(&root.join("Articles/drafts/demo.html"), "")?;

        let output = check_article(&root, Path::new("Articles/drafts/demo.md"))?;

        assert!(output.contains("markdown: ok"));
        assert!(output.contains("html: ok"));
        assert!(output.contains("draft_json: missing"));
        assert!(output.contains("publishable: no"));

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn check_reports_publishable_bundle() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("publishable")?;
        create_file(&root.join("Articles/ready/demo.md"), "")?;
        create_file(&root.join("Articles/ready/demo.html"), "")?;
        create_file(&root.join("Articles/ready/demo.draft.json"), "{}")?;

        let output = check_article(&root, Path::new("Articles/ready/demo.md"))?;

        assert!(output.contains("publishable: yes"));

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn dir_stage_identifies_stages() {
        assert_eq!(
            dir_stage(Path::new("/vault/Articles/drafts")),
            Some("drafts")
        );
        assert_eq!(dir_stage(Path::new("/vault/Articles/ready")), Some("ready"));
        assert_eq!(
            dir_stage(Path::new("/vault/Articles/published")),
            Some("published")
        );
        assert_eq!(dir_stage(Path::new("/vault/Articles")), None);
    }

    /// 真并发：8 个线程同时追加，全部写完后日志必须恰好 8 行、每行完整 JSON。
    /// 没锁时 `O_APPEND` 在部分平台会把两行交错成半行，这条测试能抓到。
    #[test]
    fn concurrent_appends_leave_every_line_intact() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("status-concurrent")?;
        let threads = 8;
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(threads));
        let mut handles = Vec::new();

        for index in 0..threads {
            let root = root.clone();
            let barrier = std::sync::Arc::clone(&barrier);
            handles.push(std::thread::spawn(move || {
                barrier.wait();
                crate::status::add_status(
                    &root,
                    &format!("article-{index}"),
                    "rendered",
                    &format!("detail-{index}"),
                )
            }));
        }
        for handle in handles {
            handle.join().expect("writer thread panicked")?;
        }

        let content = std::fs::read_to_string(root.join(".moonpub/status.jsonl"))?;
        let lines: Vec<&str> = content.lines().filter(|l| !l.trim().is_empty()).collect();
        assert_eq!(
            lines.len(),
            threads,
            "every append must land as its own line"
        );
        let mut seen = Vec::new();
        for (index, line) in lines.iter().enumerate() {
            assert!(
                line.starts_with('{') && line.ends_with('}'),
                "line {index} is half-written: {line}"
            );
            // 线程调度顺序不确定：只要求 8 个 slug 各出现一次、detail 与 slug 配对。
            let slug = crate::json_util::extract_json_string(line, "slug").unwrap_or_default();
            let detail = crate::json_util::extract_json_string(line, "detail").unwrap_or_default();
            seen.push(slug.clone());
            assert_eq!(
                detail,
                slug.replace("article", "detail"),
                "line {index} mismatched: {line}"
            );
        }
        seen.sort();
        let mut expected: Vec<String> = (0..threads).map(|i| format!("article-{i}")).collect();
        expected.sort();
        assert_eq!(seen, expected, "every slug must appear exactly once");
        // 读侧也要能全读回来，不能因为并发写坏而漏状态。
        let statuses = crate::status::status_report(&root)?;
        assert_eq!(statuses.len(), 3, "three stages");
        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn lock_file_persists_so_writers_never_lock_different_inodes()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("status-lock-inode")?;
        crate::status::add_status(&root, "a", "rendered", "")?;
        let before = std::fs::metadata(root.join(".moonpub/status.jsonl.lock"))?;
        crate::status::add_status(&root, "b", "rendered", "")?;
        let after = std::fs::metadata(root.join(".moonpub/status.jsonl.lock"))?;
        assert_eq!(
            before.len(),
            after.len(),
            "lock file is reused, not recreated"
        );
        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn partial_line_is_ignored_by_the_reader() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("status-partial")?;
        create_file(&root.join("Articles/drafts/good.md"), "# 标题\n\n正文")?;
        crate::status::add_status(&root, "good", "rendered", "")?;
        // 模拟读者撞上写入瞬间：末尾多出半行。
        let path = root.join(".moonpub/status.jsonl");
        let mut content = std::fs::read_to_string(&path)?;
        content.push_str("{\"slug\":\"half\"");
        std::fs::write(&path, content)?;

        let report = crate::status::status_report(&root)?;
        let rendered = report
            .iter()
            .find(|s| s.stage == "drafts")
            .expect("drafts stage")
            .files
            .iter()
            .find(|f| f.slug == "good")
            .expect("good article");
        assert_eq!(rendered.latest_status.as_deref(), Some("rendered"));
        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    /// dataless 的 `.md` 不生成条目、只计数；普通文件照常列出。
    #[test]
    fn dataless_markdown_is_skipped_and_counted() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("status-dataless")?;
        let drafts = root.join("Articles/drafts");
        create_file(&drafts.join("a.md"), "# a")?;
        create_file(&drafts.join("b.md"), "# b")?;
        create_file(&drafts.join("c.md"), "# c")?;
        create_file(&drafts.join("c.html"), "<p>c</p>")?;

        let (files, skipped) = super::list_markdown_files_skipping(&drafts, &[], |path| {
            path.file_name().and_then(|name| name.to_str()) == Some("c.md")
        })?;

        let names: Vec<&str> = files.iter().map(|entry| entry.file.as_str()).collect();
        assert_eq!(names, vec!["a.md", "b.md"]);
        assert_eq!(skipped, 1);

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    /// 目录本身就是占位符：当空目录 + 计数 1；不存在目录：空 + 0。
    #[test]
    fn a_dataless_stage_directory_is_empty_with_one_skipped()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("status-dataless-dir")?;
        let drafts = root.join("Articles/drafts");
        create_file(&drafts.join("a.md"), "# a")?;

        let (files, skipped) =
            super::list_markdown_files_skipping(&drafts, &[], |path| path == drafts.as_path())?;
        assert!(files.is_empty());
        assert_eq!(skipped, 1);

        let missing = root.join("Articles/missing");
        let (files, skipped) = super::list_markdown_files_skipping(
            &missing,
            &[],
            crate::system::is_dataless_placeholder,
        )?;
        assert!(files.is_empty());
        assert_eq!(skipped, 0);

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    /// dataless 的状态日志与文件缺失同语义：返回空，不去读内容。
    #[test]
    fn a_dataless_status_log_is_treated_as_empty() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("status-dataless-log")?;
        let log = root.join(".moonpub/status.jsonl");
        create_file(
            &log,
            "{\"slug\":\"a\",\"status\":\"rendered\",\"detail\":\"\"}\n",
        )?;

        let statuses = super::read_statuses_skipping(&root, |path| path == log.as_path())?;
        assert!(statuses.is_empty());
        assert_eq!(super::read_statuses(&root)?.len(), 1, "普通文件照常读取");

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    /// 跳过了占位符时，文本清单要给出警告而不是默不作声。
    #[test]
    fn status_text_warns_about_skipped_dataless_files() {
        let stages = vec![super::StatusStageReport {
            stage: "drafts".to_owned(),
            files: Vec::new(),
            skipped_dataless: 2,
        }];

        let text = super::format_status(&stages);

        assert!(
            text.contains("⚠ skipped 2 iCloud dataless files (not downloaded)"),
            "{text}"
        );
    }
}
