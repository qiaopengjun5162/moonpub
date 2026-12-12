//! 视频来源接入：把已归档的逐字稿复用成写作素材，不转写第二遍。
//!
//! vault 的事实归 `vkh`（视频知识库 CLI）或它的 Python 正本管；这里**不解析
//! vault**，只调 `vkh check`，并把它对外承诺的退出码当契约：
//!
//! | 码 | 含义 | 这里怎么处理 |
//! |---|---|---|
//! | 0 | 命中 | 读出逐字稿，写 Inbox |
//! | 1 | 新来源 | 不猜、不造假素材，告诉调用方先跑视频处理流程 |
//! | 2 | 参数错 | 报调用方拼错了，不重试 |
//! | 3 | 命中但缺文件 | 能读就继续，读不到就把缺什么说清楚 |
//!
//! 单开一个模块而不是塞进 `intake.rs`：Feishu 是「拿到转写就写文件」一步，
//! 视频是「先问有没有，再决定要不要跑转写」两步，失败面完全不同。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::error::AppError;
use crate::html::escape_yaml_double_quoted;
use crate::intake::{
    IntakeAction, IntakeOutput, find_existing_inbox_by_external_id, slugify_shared,
};
use crate::timefmt::today_utc;

/// 允许用环境变量换成绝对路径（Hermes 跑批时 PATH 常常是精简过的）。
const VKH_BIN_ENV: &str = "VKH_BIN";
const VKH_BIN_DEFAULT: &str = "vkh";

const SOURCE: &str = "video-knowledge-hub";
const CONTENT_TYPE: &str = "video-notes";

/// 逐字稿正文内联进 Inbox 时超过这个长度就截断。
///
/// 一个两小时的访谈逐字稿能有十几万字，整份塞进 Inbox 会让后续 `--draft`
/// 直接撞上模型上下文上限，而且报错发生在几步之后，看不出是素材的问题。
/// 截断必须在正文里写明，不能悄悄少一段。
const INLINE_LIMIT: usize = 60_000;

#[derive(Debug, serde::Deserialize)]
struct VkhEntry {
    id: String,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    files: Vec<VkhFile>,
}

#[derive(Debug, serde::Deserialize)]
struct VkhFile {
    kind: String,
    rel: String,
    abs: String,
    #[serde(default)]
    exists: bool,
    #[serde(default)]
    dataless: bool,
}

struct VkhRun {
    code: i32,
    stdout: String,
    stderr: String,
}

/// `intake video` 的两种结局都通过 `Result` 表达：命中返回写好的 Inbox，
/// 新来源返回非零退出（见 [`AppError::VideoSource`]）。
///
/// 新来源不用 `Ok`：调用方（Hermes 跑批、agent）看的是退出码，退出码 0 等于
/// 「素材已落盘」。让「没有素材」也返回 0，下一个环节就会拿着空文件继续跑。
pub fn intake_video(
    articles_dir: &Path,
    url: &str,
    vault: Option<&Path>,
) -> Result<IntakeOutput, AppError> {
    let run = run_vkh_check(url, vault)?;

    match run.code {
        1 => Err(AppError::VideoSource {
            message: format!("{} 还没有处理过（vault 里没有）", url),
            hint: "先跑视频处理流程（查重 → 转写 → 开发笔记），回来再 intake video\n  \
                   这里不会凭空生成素材，也不会为了生成草稿重新转写一遍"
                .to_owned(),
        }),
        2 => Err(AppError::VideoSource {
            message: run.stderr.trim().to_owned(),
            hint: "vkh rejected the query; check the URL shape (BV 号 / 视频链接 / 标题关键词)"
                .to_owned(),
        }),
        0 | 3 => reuse_entry(articles_dir, url, &run),
        other => Err(AppError::VideoSource {
            message: format!("vkh exited with {other}: {}", run.stderr.trim()),
            hint: "run it by hand to see the full failure: vkh check <url> --json".to_owned(),
        }),
    }
}

fn reuse_entry(articles_dir: &Path, url: &str, run: &VkhRun) -> Result<IntakeOutput, AppError> {
    let entries = parse_entries(&run.stdout)?;
    let entry = entries.first().ok_or_else(|| AppError::VideoSource {
        message: "vkh reported a hit but returned no entry".to_owned(),
        hint: "run it by hand: vkh check <url> --json".to_owned(),
    })?;

    let transcript = pick_files(entry, &["transcript", "av_transcript"]);
    let notes = pick_files(entry, &["structured_notes"]);
    if transcript.is_empty() {
        return Err(blocked_by_missing(entry, "逐字稿"));
    }
    let transcript = first_ready(&transcript).ok_or_else(|| AppError::VideoSource {
        message: format!("逐字稿在 vault 里但本机还没落地: {}", transcript[0].rel),
        hint: "在本机打开 Obsidian 等它下载完，再重跑这条命令；不要重新转写".to_owned(),
    })?;

    let raw = fs::read_to_string(&transcript.abs).map_err(|source| AppError::Io {
        path: PathBuf::from(&transcript.abs),
        source,
    })?;
    let body = strip_frontmatter(&raw);

    let title = clean_title(
        entry
            .title
            .as_deref()
            .filter(|t| !t.trim().is_empty())
            .unwrap_or(&entry.id),
    );
    let date = today_utc();
    let inbox_dir = articles_dir.join("Inbox/Video");
    fs::create_dir_all(&inbox_dir).map_err(|source| AppError::Io {
        path: inbox_dir.clone(),
        source,
    })?;

    let output_path = find_existing_inbox_by_external_id(&inbox_dir, &entry.id)?
        .unwrap_or_else(|| inbox_dir.join(format!("{date}-{}.md", slugify_shared(&title))));
    let action = if output_path.exists() {
        IntakeAction::Updated
    } else {
        IntakeAction::Created
    };

    let notes_rel = notes.first().map(|f| f.rel.clone());
    let content = build_inbox(
        &title,
        entry,
        url,
        &date,
        &transcript.rel,
        notes_rel.as_deref(),
        &body,
    );
    fs::write(&output_path, content).map_err(|source| AppError::Io {
        path: output_path.clone(),
        source,
    })?;

    let mut message = format!(
        "intake video {}\n  {}\n  逐字稿已存在，不要重跑转写\n  来源: {}",
        action.as_str(),
        output_path.display(),
        entry.url.as_deref().unwrap_or(url)
    );
    if let Some(rel) = notes_rel {
        message.push_str(&format!("\n  开发笔记: {rel}"));
    }
    if run.code == 3 {
        message.push_str("\n  注意: vault 里还有文件没落地（iCloud），本次只用了逐字稿");
    }

    Ok(IntakeOutput {
        path: output_path,
        action,
        message,
    })
}

/// vkh 返回的是单个对象；接受数组是为了不因对方的输出形状微调而整条链断掉。
fn parse_entries(stdout: &str) -> Result<Vec<VkhEntry>, AppError> {
    let value: serde_json::Value =
        serde_json::from_str(stdout).map_err(|e| AppError::VideoSource {
            message: format!("cannot parse vkh JSON: {e}"),
            hint: "run it by hand: vkh check <url> --json".to_owned(),
        })?;
    let items = match value {
        serde_json::Value::Array(items) => items,
        other => vec![other],
    };
    items
        .into_iter()
        .map(|item| {
            serde_json::from_value(item).map_err(|e| AppError::VideoSource {
                message: format!("unexpected vkh entry shape: {e}"),
                hint: "the entry contract changed; check vkh README or update both sides"
                    .to_owned(),
            })
        })
        .collect()
}

/// 按 `kinds` 的先后取文件，**不过滤落地状态**。
///
/// iCloud 占位（`dataless`）也要留着：调用方靠它说清「vault 里有、只是没下载完」，
/// 过滤掉就变成了「查无素材」，那是两件完全不同的事。
fn pick_files<'a>(entry: &'a VkhEntry, kinds: &[&str]) -> Vec<&'a VkhFile> {
    kinds
        .iter()
        .flat_map(|want| entry.files.iter().filter(move |f| f.kind == *want))
        .collect()
}

/// 从候选里挑第一个**本机已落地**的文件。
///
/// `vkh` 可能同时给出 `transcript` 与 `av_transcript`：前者是 iCloud 占位时读不到内容，
/// 而后者已经落地。只认「第一个候选」会白白拒绝一份可用的逐字稿，所以按 `kinds`
/// 的顺序找第一个真能读的。
fn first_ready<'a>(candidates: &[&'a VkhFile]) -> Option<&'a VkhFile> {
    candidates
        .iter()
        .copied()
        .find(|file| file.exists && !file.dataless)
}

fn blocked_by_missing(entry: &VkhEntry, what: &str) -> AppError {
    let have = if entry.files.is_empty() {
        "条目里没有任何文件".to_owned()
    } else {
        entry
            .files
            .iter()
            .map(|f| format!("{} ({})", f.rel, f.kind))
            .collect::<Vec<_>>()
            .join("\n    ")
    };
    AppError::VideoSource {
        message: format!("命中 {} 但没有可用的{what}", entry.id),
        hint: format!("vault 里这个条目有:\n    {have}\n  先补齐{what}，不要重新下载视频"),
    }
}

/// 去掉逐字稿自带的 frontmatter。
///
/// Inbox 文件顶部已经有自己的一份；再嵌一份，中间的 `---` 在 Obsidian 里会成为
/// 分隔线，传给 `--draft` 时也会被当成元数据读进去。保留正文，元数据由 Inbox
/// 自己的 frontmatter 承载。
fn strip_frontmatter(raw: &str) -> String {
    let text = raw.trim_start_matches('\u{feff}');
    let mut lines = text.lines();
    if lines.next().map(str::trim) != Some("---") {
        return text.to_owned();
    }
    let mut closed = false;
    let mut body = String::new();
    for line in lines {
        if !closed {
            if line.trim() == "---" {
                closed = true;
            }
            continue;
        }
        body.push_str(line);
        body.push('\n');
    }
    if closed { body } else { text.to_owned() }
}

/// 归档条目的标题常带上产物后缀（`… · 开发笔记`、`… · 逐字稿`）。
///
/// 那是产物名，不是这条来源的名字。照搬会让 Inbox 文件名和正文一级标题都读成
/// 「开发笔记」，写文章的人第一眼就分不清这是素材还是成品。
fn clean_title(raw: &str) -> String {
    const SUFFIXES: [&str; 6] = [
        "· 开发笔记",
        "· 逐字稿",
        "· 口述稿",
        "- 开发笔记",
        "-开发笔记",
        "-逐字稿",
    ];
    let trimmed = raw.trim();
    for suffix in SUFFIXES {
        if let Some(head) = trimmed.strip_suffix(suffix) {
            let head = head.trim_end_matches(['·', '-', ' ', '　']).trim();
            if !head.is_empty() {
                return head.to_owned();
            }
        }
    }
    trimmed.to_owned()
}

fn build_inbox(
    title: &str,
    entry: &VkhEntry,
    url: &str,
    date: &str,
    transcript_rel: &str,
    notes_rel: Option<&str>,
    raw: &str,
) -> String {
    // 标题同时进 frontmatter 和正文一级标题，换行会把两边都劈开（正文里还能伪造出一个
    // 新键），所以先折成空格，再各自转义。
    let title = title.replace(['\r', '\n'], " ");
    // 每个值都加引号并转义。这个文件是给 Obsidian 读的：标题里的半角冒号
    // （`Rust: 所有权详解`）写成裸标量会让整段 frontmatter 变成非法 YAML，
    // Obsidian 会把这篇笔记的属性整块丢掉。moonpub 自己的读取器能忍，
    // 所以只有真在 Obsidian 里打开才看得见。
    let mut front = vec![
        "---".to_owned(),
        format!("source: {SOURCE}"),
        "status: inbox".to_owned(),
        format!("created: {date}"),
        format!("type: {CONTENT_TYPE}"),
        format!("external_id: \"{}\"", escape_yaml_double_quoted(&entry.id)),
        format!(
            "source_url: \"{}\"",
            escape_yaml_double_quoted(entry.url.as_deref().unwrap_or(url))
        ),
        format!(
            "original_file: \"{}\"",
            escape_yaml_double_quoted(transcript_rel)
        ),
        format!("source_title: \"{}\"", escape_yaml_double_quoted(&title)),
    ];
    if let Some(rel) = notes_rel {
        front.push(format!(
            "vault_notes: \"{}\"",
            escape_yaml_double_quoted(rel)
        ));
    }
    front.push("---".to_owned());

    let (body, truncation) = truncate(raw);
    let mut out = format!(
        "{}\n\n# {title}\n\n## 已有材料（来自 Obsidian vault）\n\n\
         - 逐字稿: `{transcript_rel}`\n",
        front.join("\n")
    );
    if let Some(rel) = notes_rel {
        out.push_str(&format!("- 开发笔记: `{rel}`\n"));
    }
    out.push_str(
        "\n> 这条来源已经处理过。不要重新下载视频或重新转写；\n> 缺什么就补什么，别把整条流程再跑一遍。\n",
    );
    out.push_str("\n## 原始转写\n\n");
    out.push_str(body.trim());
    if let Some(note) = truncation {
        out.push_str(&format!("\n\n{note}"));
    }
    out.push('\n');
    out
}

/// 返回正文和（可选的）截断说明。截断说明必须写进正文，不能只留在日志里。
fn truncate(raw: &str) -> (String, Option<String>) {
    if raw.chars().count() <= INLINE_LIMIT {
        return (raw.to_owned(), None);
    }
    let head: String = raw.chars().take(INLINE_LIMIT).collect();
    (
        head,
        Some(format!(
            "（正文过长，Inbox 内联的是前 {INLINE_LIMIT} 字；完整逐字稿见上方 `original_file` 路径）"
        )),
    )
}

fn run_vkh_check(url: &str, vault: Option<&Path>) -> Result<VkhRun, AppError> {
    let bin = std::env::var(VKH_BIN_ENV).unwrap_or_else(|_| VKH_BIN_DEFAULT.to_owned());
    let mut cmd = Command::new(&bin);
    cmd.arg("check").arg(url).arg("--json");
    if let Some(vault) = vault {
        cmd.arg("--vault").arg(vault);
    }
    let out = cmd.output().map_err(|source| match source.kind() {
        std::io::ErrorKind::NotFound => AppError::VideoSource {
            message: format!("`{bin}` not found"),
            hint: "install it: `cd ~/Code/Rust/vkh && cargo build --release && \
                   cp target/release/vkh ~/.local/bin/` (or set VKH_BIN to its absolute path)"
                .to_owned(),
        },
        _ => AppError::VideoSource {
            message: format!("cannot run `{bin}`: {source}"),
            hint: "run it by hand to see the real failure: vkh check <url> --json".to_owned(),
        },
    })?;
    Ok(VkhRun {
        code: out.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(files: &[(&str, &str)]) -> VkhEntry {
        VkhEntry {
            id: "BV1mNkBzrEKM".to_owned(),
            title: Some("AI-Native 版本管理引擎".to_owned()),
            url: Some("https://www.bilibili.com/video/BV1mNkBzrEKM".to_owned()),
            files: files
                .iter()
                .map(|(kind, rel)| VkhFile {
                    kind: (*kind).to_owned(),
                    rel: (*rel).to_owned(),
                    abs: format!("/vault/{rel}"),
                    exists: true,
                    dataless: false,
                })
                .collect(),
        }
    }

    /// 给「第一个候选没落地、第二个已落地」这类场景用：`(kind, rel, exists, dataless)`。
    fn entry_states(files: &[(&str, &str, bool, bool)]) -> VkhEntry {
        VkhEntry {
            id: "BV1mNkBzrEKM".to_owned(),
            title: None,
            url: None,
            files: files
                .iter()
                .map(|(kind, rel, exists, dataless)| VkhFile {
                    kind: (*kind).to_owned(),
                    rel: (*rel).to_owned(),
                    abs: format!("/vault/{rel}"),
                    exists: *exists,
                    dataless: *dataless,
                })
                .collect(),
        }
    }

    #[test]
    fn parses_single_object_and_array() {
        let one = parse_entries(r#"{"id":"BV1mNkBzrEKM","files":[]}"#).expect("single object");
        assert_eq!(one.len(), 1);
        let many = parse_entries(r#"[{"id":"a","files":[]},{"id":"b","files":[]}]"#)
            .expect("array of entries");
        assert_eq!(many.len(), 2);
    }

    #[test]
    fn rejects_json_that_is_not_an_entry() {
        let err = parse_entries(r#"{"unexpected":1}"#).expect_err("missing id must fail");
        assert!(
            err.to_string().contains("unexpected vkh entry shape"),
            "报错要说清是形状不对，不是查无结果: {err}"
        );
    }

    #[test]
    fn picks_transcript_before_av_transcript() {
        let e = entry(&[
            ("av_transcript", "10-RAW/音视频转写/x/transcript.txt"),
            ("transcript", "10-RAW/视频逐字稿/x.md"),
        ]);
        let picked = pick_files(&e, &["transcript", "av_transcript"]);
        assert_eq!(picked[0].rel, "10-RAW/视频逐字稿/x.md");
    }

    #[test]
    fn notes_are_separate_from_transcript() {
        let e = entry(&[
            ("structured_notes", "20-WIKI/视频笔记/x.md"),
            ("transcript", "10-RAW/视频逐字稿/x.md"),
        ]);
        assert_eq!(
            pick_files(&e, &["structured_notes"])
                .iter()
                .map(|f| f.kind.as_str())
                .collect::<Vec<_>>(),
            vec!["structured_notes"]
        );
        assert_eq!(pick_files(&e, &["transcript"]).len(), 1);
    }

    #[test]
    fn falls_back_to_a_materialized_candidate() {
        let e = entry_states(&[
            ("transcript", "10-RAW/视频逐字稿/x.md", true, true),
            ("av_transcript", "10-RAW/音视频转写/x.txt", true, false),
        ]);
        let candidates = pick_files(&e, &["transcript", "av_transcript"]);
        let picked = first_ready(&candidates).expect("第二候选已落地，就不能说没有逐字稿");
        assert_eq!(picked.rel, "10-RAW/音视频转写/x.txt");
    }

    #[test]
    fn no_ready_candidate_means_dataless_not_absent() {
        let e = entry_states(&[
            ("transcript", "10-RAW/视频逐字稿/x.md", true, true),
            ("av_transcript", "10-RAW/音视频转写/x.txt", false, false),
        ]);
        let candidates = pick_files(&e, &["transcript", "av_transcript"]);
        assert!(first_ready(&candidates).is_none());
        assert_eq!(
            candidates.len(),
            2,
            "候选都要留着，才能说清是「没落地」而不是「没有」"
        );
    }

    #[test]
    fn inbox_records_both_paths_and_the_do_not_redo_rule() {
        let e = entry(&[
            ("structured_notes", "20-WIKI/视频笔记/x.md"),
            ("transcript", "10-RAW/视频逐字稿/x.md"),
        ]);
        let text = build_inbox(
            "AI-Native 版本管理引擎",
            &e,
            "https://www.bilibili.com/video/BV1mNkBzrEKM",
            "2026-12-09",
            "10-RAW/视频逐字稿/x.md",
            Some("20-WIKI/视频笔记/x.md"),
            "正文内容",
        );
        assert!(text.contains("source: video-knowledge-hub"));
        assert!(text.contains("external_id: \"BV1mNkBzrEKM\""));
        assert!(text.contains("vault_notes: \"20-WIKI/视频笔记/x.md\""));
        assert!(text.contains("不要重新下载视频或重新转写"));
        assert!(text.contains("正文内容"));
    }

    /// 取 frontmatter 里的行（不含两条 `---`）。
    fn frontmatter_lines(text: &str) -> Vec<&str> {
        text.lines()
            .skip(1)
            .take_while(|line| line.trim() != "---")
            .collect()
    }

    #[test]
    fn a_title_with_a_colon_stays_a_single_yaml_scalar() {
        // `Rust: 所有权详解` 这类标题在中文技术视频里很常见。裸标量写下去
        // 就是非法 YAML，Obsidian 会把整段属性丢掉。
        let e = entry(&[("transcript", "10-RAW/视频逐字稿/x.md")]);
        let text = build_inbox(
            "Rust: 所有权详解",
            &e,
            "https://www.bilibili.com/video/BV1mNkBzrEKM",
            "2026-12-09",
            "10-RAW/视频逐字稿/x.md",
            None,
            "正文内容",
        );
        assert!(
            frontmatter_lines(&text).contains(&"source_title: \"Rust: 所有权详解\""),
            "标题必须被引号包住，否则 Obsidian 读不了: {text}"
        );
    }

    #[test]
    fn a_newline_in_the_title_cannot_inject_a_key() {
        let e = entry(&[("transcript", "10-RAW/视频逐字稿/x.md")]);
        let text = build_inbox(
            "坏标题\nstatus: published",
            &e,
            "https://www.bilibili.com/video/BV1mNkBzrEKM",
            "2026-12-09",
            "10-RAW/视频逐字稿/x.md",
            None,
            "正文内容",
        );
        let statuses = frontmatter_lines(&text)
            .iter()
            .filter(|line| line.starts_with("status:"))
            .count();
        assert_eq!(statuses, 1, "标题里的换行不能凭空多出一个 status 键");
        assert!(
            frontmatter_lines(&text).contains(&"source_title: \"坏标题 status: published\""),
            "换行必须折成空格并留在同一个标量里: {text}"
        );
    }

    #[test]
    fn long_transcript_is_truncated_with_a_visible_note() {
        let raw = "字".repeat(INLINE_LIMIT + 500);
        let (body, note) = truncate(&raw);
        assert_eq!(body.chars().count(), INLINE_LIMIT);
        let note = note.expect("over the limit must be announced");
        assert!(note.contains("完整逐字稿见上方"));
    }

    #[test]
    fn short_transcript_is_untouched() {
        let (body, note) = truncate("短正文");
        assert_eq!(body, "短正文");
        assert!(note.is_none());
    }

    #[test]
    fn transcript_frontmatter_is_dropped_not_nested() {
        let raw = "---\ntitle: 某视频 · 逐字稿\ndate: 2026-12-08\n---\n\n正文第一段\n正文第二段\n";
        let body = strip_frontmatter(raw);
        assert!(
            !body.contains("title: 某视频"),
            "不能在 Inbox 里再嵌一份元数据"
        );
        assert!(!body.starts_with("---"), "顶部不能再出现第二个 ---");
        assert!(body.contains("正文第一段"));
        assert!(body.contains("正文第二段"));
    }

    #[test]
    fn transcript_without_frontmatter_is_kept_as_is() {
        assert_eq!(
            strip_frontmatter("只有正文\n第二行\n"),
            "只有正文\n第二行\n"
        );
    }

    #[test]
    fn unterminated_frontmatter_is_not_silently_eaten() {
        let raw = "---\ntitle: 没闭合\n正文\n";
        assert_eq!(
            strip_frontmatter(raw),
            raw,
            "没闭合时宁可不处理，也不能吞正文"
        );
    }

    #[test]
    fn product_suffixes_are_not_part_of_the_source_title() {
        assert_eq!(
            clean_title("AI Native 版本管理引擎 · 开发笔记"),
            "AI Native 版本管理引擎"
        );
        assert_eq!(clean_title("MicroTS · 逐字稿"), "MicroTS");
        assert_eq!(clean_title("某项目-开发笔记"), "某项目");
        assert_eq!(
            clean_title("这个标题本身就这样"),
            "这个标题本身就这样",
            "没有后缀时一个字都不能改"
        );
    }

    #[test]
    fn missing_transcript_names_what_the_entry_actually_has() {
        let e = entry(&[("structured_notes", "20-WIKI/视频笔记/x.md")]);
        let err = blocked_by_missing(&e, "逐字稿");
        let text = err.to_string();
        assert!(text.contains("没有可用的逐字稿"));
        assert!(text.contains("20-WIKI/视频笔记/x.md"));
        assert!(text.contains("不要重新下载视频"));
    }
}
