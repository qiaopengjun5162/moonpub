//! Journal skeleton generator / lister: Rust implementation of `scripts/journal.sh`.
//!
//! Usage:
//!   journal "短标题"   # create today's operation record skeleton
//!   journal --list     # also accepts -l
//!
//! It only writes the skeleton; date, slug, git branch, today's commits and the
//! dirty-file count are filled in automatically. Existing files are never
//! overwritten.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

const OPS_DIR: &str = "writing/operations";

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    std::process::exit(run(&args));
}

fn run(args: &[String]) -> i32 {
    if let Some(root) = repo_root() {
        let _ = env::set_current_dir(root);
    }
    if let Err(err) = fs::create_dir_all(OPS_DIR) {
        eprintln!("无法创建目录 {OPS_DIR}: {err}");
        return 1;
    }
    match args.first().map(String::as_str) {
        Some("--list") | Some("-l") => {
            list_journals();
            0
        }
        Some(title) if !title.is_empty() => create_journal(title),
        _ => {
            usage();
            1
        }
    }
}

fn usage() {
    eprintln!("用法: ./scripts/journal.sh \"短标题\"");
    eprintln!("      ./scripts/journal.sh --list");
}

fn list_journals() {
    println!("已有记录（{OPS_DIR}）：");
    let entries = journal_entries(Path::new(OPS_DIR));
    if entries.is_empty() {
        println!("  （还没有，用 ./scripts/journal.sh \"标题\" 建一个）");
        return;
    }
    for (name, lines) in entries {
        println!("  {name}  ({lines} 行)");
    }
}

fn journal_entries(dir: &Path) -> Vec<(String, u64)> {
    let Ok(reader) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut items: Vec<(String, u64)> = reader
        .filter_map(Result::ok)
        .filter(|entry| entry.path().is_file())
        .filter_map(|entry| {
            let name = entry.file_name().to_str()?.to_owned();
            if !name.ends_with(".md") || name == "TEMPLATE.md" {
                return None;
            }
            let lines = fs::read(entry.path())
                .map(|bytes| bytes.iter().filter(|&&byte| byte == b'\n').count() as u64)
                .unwrap_or(0);
            Some((name, lines))
        })
        .collect();
    items.sort_by(|left, right| left.0.cmp(&right.0));
    items
}

fn create_journal(title: &str) -> i32 {
    let date = local_date();
    let slug = slugify(title);
    let out = format!("{OPS_DIR}/{date}-{slug}.md");
    if Path::new(&out).exists() {
        println!("已存在：{out}");
        println!("（不会覆盖已有记录，换个标题，或直接编辑它）");
        return 0;
    }
    let branch = current_branch();
    let today_log = today_commits(&date);
    let dirty = dirty_count();
    let content = render_template(&date, title, &branch, &dirty, &today_log);
    if let Err(err) = fs::write(&out, content) {
        eprintln!("无法写入 {out}: {err}");
        return 1;
    }
    println!("已生成：{out}");
    println!();
    println!("接着做三件事：");
    println!("  1. 填「意图」和「问题」两栏（写不动就先只填这两栏）");
    println!("  2. 命令和输出原样贴，不要复述");
    println!("  3. 有截图的，按 writing/PROTOCOL.md 的命名规范放进 writing/assets/");
    0
}

fn slugify(title: &str) -> String {
    title
        .chars()
        .map(|ch| if ch == ' ' || ch == '/' { '-' } else { ch })
        .collect()
}

fn current_branch() -> String {
    match git_stdout(&["rev-parse", "--abbrev-ref", "HEAD"]) {
        Some(branch) if !branch.is_empty() => branch,
        _ => "unknown".to_owned(),
    }
}

fn today_commits(date: &str) -> String {
    let since = format!("--since={date} 00:00");
    let output = Command::new("git")
        .args(["log", &since, "--format=- `%h` %s"])
        .output();
    let text = output
        .ok()
        .filter(|out| out.status.success())
        .map(|out| String::from_utf8_lossy(&out.stdout).into_owned())
        .unwrap_or_default();
    let joined = text.lines().take(20).collect::<Vec<_>>().join("\n");
    if joined.is_empty() {
        "（今天还没有提交）".to_owned()
    } else {
        joined
    }
}

fn dirty_count() -> String {
    let output = Command::new("git").args(["status", "--porcelain"]).output();
    match output {
        Ok(out) if out.status.success() => out
            .stdout
            .iter()
            .filter(|&&byte| byte == b'\n')
            .count()
            .to_string(),
        _ => "0".to_owned(),
    }
}

fn git_stdout(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    Some(text.trim_end_matches(['\n', '\r']).to_owned())
}

fn local_date() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    let stamp = secs as libc::time_t;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    #[cfg(not(windows))]
    let ok = !unsafe { libc::localtime_r(&stamp, &mut tm) }.is_null();
    #[cfg(windows)]
    let ok = unsafe { libc::localtime_s(&mut tm, &stamp) } == 0;
    if !ok {
        return "1970-01-01".to_owned();
    }
    format!(
        "{:04}-{:02}-{:02}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday
    )
}

fn render_template(date: &str, title: &str, branch: &str, dirty: &str, today_log: &str) -> String {
    format!(
        "# {date} {title}

**上下文**：一句话说明当时在做什么、为什么现在做这件事。

## 意图

想达成什么。

## 输入

涉及文件、命令、前提条件。

```bash
# 实际跑的命令
```

## 输出

实际发生了什么，原样贴关键输出。

```text

```

## 解释

为什么会有这个输出。

## 问题

> 现象：

## 怎么解决的

1.
2.
3.

## 证据

- 提交：
- CI run：
- 截图：
- 复算命令：

## 能写成什么

一句话：这段经历可以支撑哪篇文章的哪个部分。

## 还有没解决的

无

---

<details>
<summary>当天提交（自动抓取，供参考，可删）</summary>

当前分支：`{branch}`　未提交改动：{dirty} 个文件

{today_log}

</details>
"
    )
}

fn repo_root() -> Option<PathBuf> {
    let out = Command::new("git")
        .args(["rev-parse", "--show-toplevel"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let root = PathBuf::from(text.trim_end_matches(['\n', '\r']));
    root.is_dir().then_some(root)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slug_replaces_spaces_and_slashes_one_for_one() {
        assert_eq!(slugify("覆盖率实证"), "覆盖率实证");
        assert_eq!(slugify("a b/c d"), "a-b-c-d");
        assert_eq!(slugify("a  b"), "a--b");
    }

    #[test]
    fn template_matches_historical_skeleton() {
        let body = render_template(
            "2026-12-26",
            "覆盖率实证",
            "main",
            "3",
            "（今天还没有提交）",
        );
        assert!(body.starts_with("# 2026-12-26 覆盖率实证\n"));
        assert!(body.contains("**上下文**：一句话说明当时在做什么、为什么现在做这件事。"));
        assert!(body.contains("当前分支：`main`　未提交改动：3 个文件"));
        assert!(body.contains("（今天还没有提交）"));
        assert!(body.ends_with("</details>\n"));
        assert_eq!(body.lines().count(), 63);
    }

    #[test]
    fn template_embeds_multiline_today_log() {
        let body = render_template("2026-12-26", "t", "main", "0", "- `abc` one\n- `def` two");
        assert!(body.contains("\n- `abc` one\n- `def` two\n"));
    }

    #[test]
    fn list_entries_skip_template_and_count_newlines() {
        let tmp = tempfile::tempdir().expect("tempdir");
        fs::write(tmp.path().join("TEMPLATE.md"), "x\n").unwrap();
        fs::write(tmp.path().join("b.md"), "1\n2\n").unwrap();
        fs::write(tmp.path().join("a.md"), "no newline").unwrap();
        fs::write(tmp.path().join("c.txt"), "x\n").unwrap();
        assert_eq!(
            journal_entries(tmp.path()),
            vec![("a.md".to_owned(), 0), ("b.md".to_owned(), 2)]
        );
    }

    #[test]
    fn local_date_has_iso_shape() {
        let date = local_date();
        assert_eq!(date.len(), 10);
        let bytes = date.as_bytes();
        assert_eq!(bytes[4], b'-');
        assert_eq!(bytes[7], b'-');
        assert!(date.chars().filter(|ch| ch.is_ascii_digit()).count() == 8);
    }
}
