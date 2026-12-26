//! One-shot gate battery for a worktree that just merged origin/main.
//! Rust implementation of scripts/merge-gates.sh; the shell script only forwards.
//!
//! Usage: ./scripts/merge-gates.sh [--fast] [worktree-dir]
//!        --fast skips the heavy gates (fmt/clippy/nextest/check-actions) and
//!               runs only the cheap, high-signal checks.
//!        (default worktree-dir: current dir)
//! Exit: 0 all green, 1 at least one gate failed, 2 bad arguments.

use std::fs;
use std::io::{self, Write};
use std::path::Path;
use std::process::{Command, ExitStatus, Stdio};

#[derive(Debug, PartialEq, Eq)]
struct Options {
    fast: bool,
    dir: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StderrMode {
    /// 等价于 `2>&1`：stderr 合并进 stdout。
    Merge,
    /// 保持调用者终端可见（`git ls-files -u` 不重定向 stderr）。
    Inherit,
    /// 等价于 `2>/dev/null`。
    Null,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Tally {
    pass: usize,
    fail: usize,
    warn: usize,
}

#[derive(Debug)]
struct Captured {
    code: i32,
    output: String,
}

fn parse_args(args: &[String]) -> Result<Options, String> {
    let mut fast = false;
    let mut dir = ".".to_owned();
    let mut dir_set = false;
    for arg in args {
        if arg == "--fast" {
            fast = true;
            continue;
        }
        if dir_set {
            return Err("more than one worktree-dir given".to_owned());
        }
        dir = arg.clone();
        dir_set = true;
    }
    Ok(Options { fast, dir })
}

fn exit_code(status: ExitStatus) -> i32 {
    if let Some(code) = status.code() {
        return code;
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(sig) = status.signal() {
            return 128 + sig;
        }
    }
    1
}

#[cfg(unix)]
fn merge_stderr_into_stdout(cmd: &mut Command) {
    use std::os::unix::process::CommandExt;
    // SAFETY: dup2 是 async-signal-safe 的系统调用，pre_exec 闭包里只做这一次重定向。
    unsafe {
        cmd.pre_exec(|| {
            // SAFETY: 只调用 async-signal-safe 的 dup2。
            libc::dup2(1, 2);
            Ok(())
        });
    }
}

fn spawn_error(mode: StderrMode, err: &io::Error) -> Captured {
    match mode {
        StderrMode::Merge => Captured {
            code: 127,
            output: format!("{err}\n"),
        },
        StderrMode::Inherit => {
            eprintln!("{err}");
            Captured {
                code: 127,
                output: String::new(),
            }
        }
        StderrMode::Null => Captured {
            code: 127,
            output: String::new(),
        },
    }
}

fn capture(argv: &[&str], mode: StderrMode) -> Captured {
    let mut cmd = Command::new(argv[0]);
    cmd.args(&argv[1..])
        .stdin(Stdio::null())
        .stdout(Stdio::piped());
    match mode {
        StderrMode::Merge => {
            cmd.stderr(Stdio::piped());
            #[cfg(unix)]
            merge_stderr_into_stdout(&mut cmd);
        }
        StderrMode::Inherit => {
            cmd.stderr(Stdio::inherit());
        }
        StderrMode::Null => {
            cmd.stderr(Stdio::null());
        }
    }
    let child = match cmd.spawn() {
        Ok(child) => child,
        Err(err) => return spawn_error(mode, &err),
    };
    match child.wait_with_output() {
        Ok(out) => {
            let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
            text.push_str(&String::from_utf8_lossy(&out.stderr));
            Captured {
                code: exit_code(out.status),
                output: text,
            }
        }
        Err(err) => spawn_error(mode, &err),
    }
}

/// 等价于 `printf '%s\n' "$output" | tail -N | sed 's/^/    /'`。
fn indent_tail(output: &str, max_lines: usize) -> String {
    let trimmed = output.trim_end_matches('\n');
    let lines: Vec<&str> = if trimmed.is_empty() {
        vec![""]
    } else {
        trimmed.split('\n').collect()
    };
    let start = lines.len().saturating_sub(max_lines);
    let mut out = String::new();
    for line in &lines[start..] {
        out.push_str("    ");
        out.push_str(line);
        out.push('\n');
    }
    out
}

/// 等价于 `printf '%s\n' "$markers" | head -N`。
fn first_lines(output: &str, max_lines: usize) -> Vec<String> {
    let trimmed = output.trim_end_matches('\n');
    if trimmed.is_empty() {
        return Vec::new();
    }
    trimmed.lines().take(max_lines).map(str::to_owned).collect()
}

fn is_executable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        match fs::metadata(path) {
            Ok(meta) => meta.is_file() && meta.permissions().mode() & 0o111 != 0,
            Err(_) => false,
        }
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

fn run_gate(label: &str, argv: &[&str], tally: &mut Tally) {
    print!("{label:<30}");
    let _ = io::stdout().flush();
    let cap = capture(argv, StderrMode::Merge);
    if cap.code == 0 {
        println!("PASS");
        tally.pass += 1;
    } else {
        println!("FAIL (exit {})", cap.code);
        tally.fail += 1;
        print!("{}", indent_tail(&cap.output, 25));
        let _ = io::stdout().flush();
    }
}

fn run_script(label: &str, script: &str, tally: &mut Tally) {
    if !is_executable(Path::new(script)) {
        print!("{label:<30}");
        println!("SKIP ({script} missing — merge origin/main first)");
        tally.warn += 1;
        return;
    }
    run_gate(label, &[script], tally);
}

fn contains_in_order(lower: &str, first: &str, second: &str) -> bool {
    match lower.find(first) {
        Some(pos) => lower[pos + first.len()..].contains(second),
        None => false,
    }
}

/// 等价于 `grep -qi 'markdownlint-cli2.*not found\|...'` 的逐行、大小写不敏感匹配。
fn markdownlint_unavailable(output: &str) -> bool {
    output.lines().any(|line| {
        let lower = line.to_ascii_lowercase();
        contains_in_order(&lower, "markdownlint-cli2", "not found")
            || lower.contains("markdownlint-cli2: no such file or directory")
            || lower.contains("command not found")
            || contains_in_order(&lower, "npx", "err")
    })
}

fn check_unmerged(tally: &mut Tally) {
    println!("--- unmerged files (must be empty) ---");
    let cap = capture(&["git", "ls-files", "-u"], StderrMode::Inherit);
    let text = cap.output.trim_end_matches('\n');
    if text.is_empty() {
        println!("PASS");
        tally.pass += 1;
    } else {
        println!("{text}");
        tally.fail += 1;
    }
}

fn check_conflict_markers(tally: &mut Tally) {
    println!("--- conflict markers (must be absent) ---");
    let pattern = "^(<<<<<<<|=======|>>>>>>>)";
    let cap = capture(
        &[
            "git", "grep", "-n", "-E", pattern, "--", "*.rs", "*.toml", "*.md",
        ],
        StderrMode::Null,
    );
    let lines = first_lines(&cap.output, 20);
    if lines.is_empty() {
        println!("PASS");
        tally.pass += 1;
    } else {
        for line in lines {
            println!("{line}");
        }
        tally.fail += 1;
    }
}

fn run_gates(fast: bool, tally: &mut Tally) {
    println!("--- gates ---");
    if fast {
        print!("{:<30}", "fmt/clippy/nextest");
        println!("SKIP (--fast; run full battery before pushing)");
        tally.warn += 1;
    } else {
        run_gate("fmt", &["cargo", "fmt", "--all", "--", "--check"], tally);
        run_gate(
            "clippy",
            &[
                "cargo",
                "clippy",
                "--all-targets",
                "--all-features",
                "--tests",
                "--benches",
                "--",
                "-D",
                "warnings",
            ],
            tally,
        );
        run_gate(
            "nextest (all)",
            &["cargo", "nextest", "run", "--all-features"],
            tally,
        );
    }
    run_script("check-invariants", "./scripts/check-invariants.sh", tally);
    run_script("check-gates", "./scripts/check-gates.sh", tally);
    run_script("check-clean (CI!)", "./scripts/check-clean.sh", tally);
    if fast {
        print!("{:<30}", "check-actions");
        println!("SKIP (--fast)");
        tally.warn += 1;
    } else {
        run_script("check-actions", "./scripts/check-actions.sh", tally);
    }
    run_gate("git diff --check", &["git", "diff", "--check"], tally);
    check_lint_docs(tally);
}

fn check_lint_docs(tally: &mut Tally) {
    print!("{:<30}", "lint-docs --changed");
    let script = "./scripts/lint-docs.sh";
    if !is_executable(Path::new(script)) {
        println!("SKIP (script missing — merge origin/main first)");
        tally.warn += 1;
        return;
    }
    let cap = capture(&[script, "--changed"], StderrMode::Merge);
    if cap.code == 0 {
        println!("PASS");
        tally.pass += 1;
    } else if markdownlint_unavailable(&cap.output) {
        println!("WARN (markdownlint unavailable)");
        tally.warn += 1;
    } else {
        println!("FAIL (exit {})", cap.code);
        tally.fail += 1;
        print!("{}", indent_tail(&cap.output, 25));
    }
    let _ = io::stdout().flush();
}

fn print_summary(tally: &Tally) -> i32 {
    println!(
        "--- result: {} passed, {} failed, {} warned ---",
        tally.pass, tally.fail, tally.warn
    );
    if tally.fail > 0 {
        println!(
            "NOT READY TO PUSH. Fix the failures above; re-measure ratchets on the merge tree, never --bless."
        );
        1
    } else {
        println!(
            "All gating checks green. Remember to re-check remote head before pushing (concurrent sessions)."
        );
        0
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let opts = match parse_args(&args) {
        Ok(opts) => opts,
        Err(msg) => {
            eprintln!("error: {msg}");
            std::process::exit(2);
        }
    };
    let dir = Path::new(&opts.dir);
    if !dir.is_dir() || !dir.join("Cargo.toml").is_file() {
        eprintln!(
            "error: '{}' is not a moonpub worktree (no Cargo.toml)",
            opts.dir
        );
        std::process::exit(2);
    }
    if let Err(err) = std::env::set_current_dir(dir) {
        eprintln!("{err}");
        std::process::exit(2);
    }
    let cwd = std::env::current_dir()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| opts.dir.clone());
    let mode = if opts.fast { "fast" } else { "full" };
    println!("merge-gates: {cwd}  [{mode}]");
    let mut tally = Tally::default();
    check_unmerged(&mut tally);
    check_conflict_markers(&mut tally);
    run_gates(opts.fast, &mut tally);
    std::process::exit(print_summary(&tally));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn parse_args_accepts_fast_and_single_dir_in_any_order() {
        assert_eq!(
            parse_args(&args(&[])).unwrap(),
            Options {
                fast: false,
                dir: ".".to_owned()
            }
        );
        assert_eq!(
            parse_args(&args(&["--fast"])).unwrap(),
            Options {
                fast: true,
                dir: ".".to_owned()
            }
        );
        let opts = parse_args(&args(&["/tmp/wt", "--fast"])).unwrap();
        assert!(opts.fast);
        assert_eq!(opts.dir, "/tmp/wt");
        assert!(parse_args(&args(&["--fast", "a", "--fast"])).is_ok());
    }

    #[test]
    fn parse_args_rejects_second_dir() {
        let err = parse_args(&args(&["a", "b"])).unwrap_err();
        assert_eq!(err, "more than one worktree-dir given");
    }

    #[test]
    fn indent_tail_keeps_last_lines_with_four_spaces() {
        let long: String = (1..=30).map(|i| format!("line{i}\n")).collect();
        let tail = indent_tail(&long, 25);
        assert_eq!(tail.lines().count(), 25);
        assert!(tail.starts_with("    line6\n"));
        assert!(tail.ends_with("    line30\n"));
        assert!(!tail.contains("line5\n"));
        assert_eq!(indent_tail("", 25), "    \n");
        assert_eq!(indent_tail("a\nb\n\n", 25), "    a\n    b\n");
        assert_eq!(indent_tail("one", 25), "    one\n");
    }

    #[test]
    fn first_lines_caps_markers_like_head() {
        let text = (1..=25).map(|i| format!("m{i}\n")).collect::<String>();
        let lines = first_lines(&text, 20);
        assert_eq!(lines.len(), 20);
        assert_eq!(lines[0], "m1");
        assert_eq!(lines[19], "m20");
        assert!(first_lines("\n", 20).is_empty());
    }

    #[test]
    fn markdownlint_unavailable_matches_grep_patterns() {
        for bad in [
            "markdownlint-cli2: not found",
            "bash: markdownlint-cli2: command not found",
            "markdownlint-cli2: No such file or directory",
            "sh: command not found",
            "npm ERR! npx failed with ERR!",
            "npx something ERR",
        ] {
            assert!(markdownlint_unavailable(bad), "should warn: {bad}");
        }
        // "command not found" 是独立分支，不要求同一行出现 markdownlint。
        assert!(markdownlint_unavailable(
            "bash: markdownlint-cli2: command not found"
        ));
        for good in [
            "markdownlint-cli2 found 3 errors",
            "Error: 3 markdown issues",
            "npm ERR! something else failed",
            "all docs clean",
        ] {
            assert!(!markdownlint_unavailable(good), "should not warn: {good}");
        }
    }
}
