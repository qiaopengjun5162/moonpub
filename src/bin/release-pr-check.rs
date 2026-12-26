//! Gate a pending release-please PR before it is merged（`scripts/release-pr-check.sh` 的 Rust 实现）。
//!
//! 行为、CLI、输出与退出码与原 shell 脚本逐项对齐：纯版本 PR 判定（越界 exit 2）、
//! 证据新鲜度、发版内容诚实性（C1-C4）、CI run 是否真跑过（含 held run 批准）、
//! 检查计数（空列表 exit 3）、分支保护 required contexts 齐备。`--selftest` 用合成
//! 仓库证明内容判据会红，且白名单与 `.release-please-config.json` 同源。

use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

const ALLOWED_FILES: &[&str] = &[
    ".release-please-manifest.json",
    "CHANGELOG.md",
    "Cargo.toml",
    "Cargo.lock",
    "ROADMAP.md",
];

/// Conventional-commit types that release-please actually lists in the changelog,
/// i.e. the non-`hidden` entries of `.release-please-config.json` (alphabetised
/// here so the selftest can diff the two).
const RELEASE_VISIBLE_TYPES: &str = "feat|fix|perf|refactor|revert";
const VISIBLE_TYPE_NAMES: &[&str] = &["feat", "fix", "perf", "refactor", "revert"];

const DEFAULT_POLL_SECONDS: &str = "20";
const DEFAULT_TIMEOUT_SECONDS: &str = "1800";

const JQ_PR_LIST: &str =
    "[.[] | select(.headRefName | startswith(\"release-please--\"))] | first | .number // empty";
const JQ_VIEW: &str = "\"\\(.title)\\t\\(.headRefName)\\t\\(.state)\\t\\(.headRefOid)\"";
const JQ_CHECKS: &str = ".[] | \"\\(.name)\\t\\(.state)\"";

const HELP: &str = r#"Gate a pending release-please PR before it is merged.

Why this exists: release-please opens its PR with `GITHUB_TOKEN`, and GitHub
does not start the workflow runs for it until a human approves them - the run
exists but has **zero jobs**. `gh pr checks` sees nothing to report, prints
"no checks reported" and exits 1, and nothing else stopped the merge back
then: `main` had no required checks, so the green Merge button did not look
at CI either, and neither did `gh pr merge`. Nine releases (v0.4.15 through
v0.4.23) were merged with zero CI jobs executed; v0.4.24 was the first that
ran its gate (5 jobs, after approving run 45099669061).

As of 2026-12-12 `main` *does* require those 5 checks, so the merge button
is no longer a way through. This script is still required, for reasons a
branch protection rule cannot cover:
  1. is this really a release PR (only version metadata touched)? And is the
     verification evidence bound to the PR head's own tree, not to whichever
     checkout I happen to be standing on?
  2. did CI actually run - and if it is still held, what is the command?
  3. is every check green? An empty list is NOT a pass: exit 3.
  4. are all required contexts present? A missing one blocks the merge with
     an opaque "base branch policy" error, which tempts people into editing
     the protection settings instead of making CI run.
  5. does this release publish anything honest? release-please re-opens a PR
     whose bump carries no new work (2026-12-13, #349: 189 changelog bullets,
     184 distinct commits, every one already an ancestor of v0.4.50). CI cannot
     catch that - a metadata-only PR is green by definition - so it is caught here.

Usage:
  ./scripts/release-pr-check.sh            # inspect only, never approves
  ./scripts/release-pr-check.sh --approve  # approve held runs, then wait
  ./scripts/release-pr-check.sh --pr 243   # inspect a specific PR (debug)
  ./scripts/release-pr-check.sh --selftest # prove the content judgements go red

Exit codes:
  0  ready to merge: pure release PR, CI ran and passed
  1  CI failed
  2  not a pure release PR: something other than version metadata changed
  3  not verifiable by a script: runs still held, still running, never ran, the
     history needed for the content check is not available locally, or the
     CHANGELOG section the manifest announces is not in the PR head at all
  4  the release itself is empty or dishonest: nothing new on main since the
     previous tag, the PR was cut before the newest main, the new CHANGELOG
     section re-lists commits the previous release already published, or it
     lists the same piece of work twice

Requires `gh` authenticated with write access for --approve.
"#;

#[derive(Default)]
struct CliOpts {
    pr: Option<String>,
    approve: bool,
    selftest: bool,
}

struct ContentInput<'a> {
    prev_ref: &'a str,
    head_sha: &'a str,
    base_sha: &'a str,
    new_version: &'a str,
    allow_dup: bool,
}

struct ContentResult {
    code: i32,
    out: String,
    err: String,
}

impl ContentResult {
    fn new() -> Self {
        Self {
            code: 0,
            out: String::new(),
            err: String::new(),
        }
    }
}

struct Fixture {
    base0: String,
    main1: String,
    main2: String,
    hidden_tip: String,
    main3: String,
    phantom: String,
    relst: String,
    good: String,
    unknown: String,
    docs_only: String,
    merged: String,
}

// ---------------------------------------------------------------- 纯解析器

/// 只数会被 release-please 列进 changelog 的提交类型；`Revert "feat: …"` 也算。
fn is_visible_subject(subject: &str) -> bool {
    if subject.starts_with("Revert \"") {
        return true;
    }
    for ty in VISIBLE_TYPE_NAMES {
        let Some(mut rest) = subject.strip_prefix(ty) else {
            continue;
        };
        if let Some(after) = rest.strip_prefix('(') {
            let Some(close) = after.find(')') else {
                continue;
            };
            rest = &after[close + 1..];
        }
        rest = rest.strip_prefix('!').unwrap_or(rest);
        if rest.starts_with(':') {
            return true;
        }
    }
    false
}

/// 从 `.release-please-manifest.json` 文本里取第一个版本号，等价于原 sed 单行匹配。
fn manifest_version_from_text(text: &str) -> Option<String> {
    for line in text.lines() {
        if let Some(v) = version_in_manifest_line(line) {
            return Some(v);
        }
    }
    None
}

fn version_in_manifest_line(line: &str) -> Option<String> {
    let bytes = line.as_bytes();
    for colon in bytes.iter().enumerate().rev() {
        let mut j = colon.0 + 1;
        if bytes[colon.0] != b':' {
            continue;
        }
        while j < bytes.len() && bytes[j] == b' ' {
            j += 1;
        }
        if j >= bytes.len() || bytes[j] != b'"' {
            continue;
        }
        j += 1;
        let start = j;
        if j >= bytes.len() || !bytes[j].is_ascii_digit() {
            continue;
        }
        while j < bytes.len() && (bytes[j].is_ascii_digit() || bytes[j] == b'.') {
            j += 1;
        }
        if j < bytes.len() && bytes[j] == b'"' {
            return Some(line[start..j].to_owned());
        }
    }
    None
}

/// 从 `git show <head>:CHANGELOG.md` 里抽出 `## [<new_version>]` 到下一个 `## [` 之前。
fn extract_section(text: &str, new_version: &str) -> String {
    let want = format!("## [{new_version}]");
    let mut collected: Vec<&str> = Vec::new();
    let mut in_section = false;
    for line in text.lines() {
        if !in_section {
            if line.starts_with(&want) {
                in_section = true;
            }
            continue;
        }
        if line.starts_with("## [") {
            break;
        }
        collected.push(line);
    }
    collected.join("\n").trim_end_matches('\n').to_owned()
}

/// 抽 `/commit/<40 hex>` 并去重排序（等价 `grep -oE ... | sort -u`）。
fn extract_commit_shas(section: &str) -> Vec<String> {
    let bytes = section.as_bytes();
    let needle = b"/commit/";
    let mut set = BTreeSet::new();
    let mut i = 0usize;
    while i + needle.len() + 40 <= bytes.len() {
        if &bytes[i..i + needle.len()] == needle {
            let start = i + needle.len();
            let sha = &bytes[start..start + 40];
            if sha.iter().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
                if let Ok(s) = std::str::from_utf8(sha) {
                    set.insert(s.to_owned());
                }
                i = start + 40;
                continue;
            }
        }
        i += 1;
    }
    set.into_iter().collect()
}

/// 去掉行尾一个或多个 ` ([label](url))`；返回是否发生替换。
fn strip_trailing_link(s: &mut String) -> bool {
    let bytes = s.as_bytes();
    let len = bytes.len();
    if len < 7 || !s.ends_with("))") {
        return false;
    }
    for i in 0..len {
        if i + 6 > len || &bytes[i..i + 3] != b" ([" {
            continue;
        }
        let Some(rel) = bytes[i + 3..].iter().position(|&b| b == b']') else {
            return false;
        };
        let close = i + 3 + rel;
        if close + 1 >= len || bytes[close + 1] != b'(' {
            continue;
        }
        let url_start = close + 2;
        if url_start > len - 2 || bytes[url_start..len - 2].contains(&b')') {
            continue;
        }
        s.truncate(i);
        return true;
    }
    false
}

/// 新版本段里的重复 bullet（剥掉尾部链接与行首标记后的文本），按字典序返回。
fn duplicate_bullets(section: &str) -> Vec<String> {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for line in section.split('\n') {
        if !(line.starts_with("* ") || line.starts_with("+ ") || line.starts_with("- ")) {
            continue;
        }
        let mut s = line.to_owned();
        while strip_trailing_link(&mut s) {}
        let trimmed = s.trim_start_matches(['*', '+', ' ', '-']);
        if !trimmed.is_empty() {
            *counts.entry(trimmed.to_owned()).or_insert(0) += 1;
        }
    }
    counts
        .into_iter()
        .filter(|(_, n)| *n > 1)
        .map(|(s, _)| s)
        .collect()
}

/// `.release-please-config.json` 里带 `section` 且非 `hidden` 的 type 列表，等价原 awk。
fn visible_types_from_config(text: &str) -> String {
    let mut order: Vec<String> = Vec::new();
    let mut hidden: BTreeSet<String> = BTreeSet::new();
    for line in text.lines() {
        if !has_key_colon(line, "type") || !has_key_colon(line, "section") {
            continue;
        }
        let Some(ty) = extract_type_value(line) else {
            continue;
        };
        order.push(ty.clone());
        if line_has_hidden_true(line) {
            hidden.insert(ty);
        }
    }
    let mut set: BTreeSet<String> = BTreeSet::new();
    for ty in order {
        if !hidden.contains(&ty) {
            set.insert(ty);
        }
    }
    set.into_iter().collect::<Vec<_>>().join("|")
}

fn has_key_colon(line: &str, key: &str) -> bool {
    let pat = format!("\"{key}\"");
    let mut rest = line;
    while let Some(pos) = rest.find(&pat) {
        let after = rest[pos + pat.len()..].trim_start();
        if after.starts_with(':') {
            return true;
        }
        rest = &rest[pos + pat.len()..];
    }
    false
}

fn extract_type_value(line: &str) -> Option<String> {
    let bytes = line.as_bytes();
    let mut found = None;
    let mut pos = 0usize;
    while let Some(rel) = line[pos..].find("\"type\"") {
        let key_pos = pos + rel;
        let mut j = key_pos + 6;
        while j < bytes.len() && bytes[j].is_ascii_whitespace() {
            j += 1;
        }
        if j < bytes.len() && bytes[j] == b':' {
            j += 1;
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b'"' {
                let start = j + 1;
                if let Some(end) = line[start..].find('"') {
                    found = Some(line[start..start + end].to_owned());
                }
            }
        }
        pos = key_pos + 1;
    }
    found
}

fn line_has_hidden_true(line: &str) -> bool {
    let bytes = line.as_bytes();
    let mut pos = 0usize;
    while let Some(rel) = line[pos..].find("\"hidden\"") {
        let start = pos + rel + 8;
        let mut j = start;
        while j < bytes.len() && bytes[j].is_ascii_whitespace() {
            j += 1;
        }
        if j < bytes.len() && bytes[j] == b':' {
            j += 1;
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if line[j..].starts_with("true") {
                return true;
            }
        }
        pos = start;
    }
    false
}

// ---------------------------------------------------------------- git / gh 外部命令

fn capture_cmd(
    program: &str,
    args: &[&str],
    root: &Path,
    suppress_stderr: bool,
) -> io::Result<Output> {
    let mut cmd = Command::new(program);
    cmd.current_dir(root)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped());
    if suppress_stderr {
        cmd.stderr(Stdio::null());
    }
    let out = cmd.output()?;
    if !suppress_stderr && !out.stderr.is_empty() {
        let _ = io::stderr().write_all(&out.stderr);
    }
    Ok(out)
}

fn run_strict(program: &str, args: &[&str], root: &Path) -> Result<String, i32> {
    match capture_cmd(program, args, root, false) {
        Ok(out) if out.status.success() => Ok(String::from_utf8_lossy(&out.stdout).into_owned()),
        Ok(out) => Err(out.status.code().unwrap_or(1)),
        Err(e) => {
            eprintln!("{program}: {e}");
            Err(127)
        }
    }
}

fn gh_best_effort(args: &[&str], root: &Path) -> String {
    capture_cmd("gh", args, root, true)
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default()
}

fn git_ok(root: &Path, args: &[&str]) -> bool {
    capture_cmd("git", args, root, true)
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn git_out(root: &Path, args: &[&str]) -> String {
    capture_cmd("git", args, root, true)
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default()
}

fn git_inherit_ok(root: &Path, args: &[&str]) -> bool {
    Command::new("git")
        .current_dir(root)
        .args(args)
        .stdin(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn manifest_version(root: &Path, rev: &str) -> String {
    let out = git_out(
        root,
        &["show", &format!("{rev}:.release-please-manifest.json")],
    );
    manifest_version_from_text(&out).unwrap_or_default()
}

fn count_visible_commits(root: &Path, range: &str) -> usize {
    git_out(root, &["log", "--no-merges", "--format=%s", range])
        .lines()
        .filter(|line| is_visible_subject(line))
        .count()
}

// ---------------------------------------------------------------- 1c 内容判据

fn out_line(res: &mut ContentResult, msg: &str) {
    res.out.push_str(msg);
    res.out.push('\n');
}

fn err_line(res: &mut ContentResult, msg: &str) {
    res.err.push_str(msg);
    res.err.push('\n');
}

/// Returns 0 ok / 3 unverifiable / 4 empty or dishonest release.
fn release_content_check(root: &Path, input: &ContentInput) -> ContentResult {
    let mut res = ContentResult::new();
    let new_work = count_visible_commits(root, &format!("{}..{}", input.prev_ref, input.base_sha));
    if new_work == 0 {
        err_line(
            &mut res,
            &format!(
                "  content: {} 之后 main 上没有会进 changelog 的提交——这个版本没有新东西",
                input.prev_ref
            ),
        );
        res.code = 4;
        return res;
    }
    if let Some(code) = check_lag(root, input, &mut res) {
        res.code = code;
        return res;
    }
    let changelog = git_out(root, &["show", &format!("{}:CHANGELOG.md", input.head_sha)]);
    let section = extract_section(&changelog, input.new_version);
    if section.is_empty() {
        err_line(
            &mut res,
            &format!(
                "  content: PR head {} 的 CHANGELOG 里没有 {} 段，无内容可核（manifest 与 changelog 对不上？）",
                input.head_sha, input.new_version
            ),
        );
        res.code = 3;
        return res;
    }
    if let Some(code) = check_relisted(root, input, &section, &mut res) {
        res.code = code;
        return res;
    }
    let dup_allowed = match check_duplicates(input, &section, &mut res) {
        Ok(allowed) => allowed,
        Err(code) => {
            res.code = code;
            return res;
        }
    };
    if dup_allowed {
        out_line(
            &mut res,
            &format!("  content: {new_work} 个新提交，段内无重列（重复 bullet 已显式放行）✓"),
        );
    } else {
        out_line(
            &mut res,
            &format!("  content: {new_work} 个新提交，段内无重列、无重复 bullet ✓"),
        );
    }
    res
}

fn check_lag(root: &Path, input: &ContentInput, res: &mut ContentResult) -> Option<i32> {
    if git_ok(
        root,
        &[
            "merge-base",
            "--is-ancestor",
            input.base_sha,
            input.head_sha,
        ],
    ) {
        return None;
    }
    let head_obj = format!("{}^{{commit}}", input.head_sha);
    if !git_ok(root, &["cat-file", "-e", &head_obj]) {
        err_line(
            res,
            &format!(
                "  content: PR head {} 本地取不到，无法判断它落后了 main 多少（先 git fetch origin）",
                input.head_sha
            ),
        );
        return Some(3);
    }
    let missed = count_visible_commits(root, &format!("{}..{}", input.head_sha, input.base_sha));
    if missed > 0 {
        err_line(
            res,
            &format!(
                "  content: 发版 PR 落后于 main，且漏了 {missed} 个 user-facing 提交（{} 不是 {} 的祖先）",
                input.base_sha, input.head_sha
            ),
        );
        return Some(4);
    }
    out_line(
        res,
        "  content: PR head 落后 main，但差集全是不进 changelog 的 hidden 提交，不阻塞",
    );
    None
}

fn check_relisted(
    root: &Path,
    input: &ContentInput,
    section: &str,
    res: &mut ContentResult,
) -> Option<i32> {
    let mut n = 0usize;
    let mut relisted: Vec<String> = Vec::new();
    for sha in extract_commit_shas(section) {
        let obj = format!("{sha}^{{commit}}");
        if !git_ok(root, &["cat-file", "-e", &obj]) {
            err_line(
                res,
                &format!(
                    "  content: changelog 引用的 {sha} 本地取不到，无法判断它是否已发布（先 git fetch --tags origin）"
                ),
            );
            return Some(3);
        }
        if git_ok(root, &["merge-base", "--is-ancestor", &sha, input.prev_ref]) {
            n += 1;
            relisted.push(sha.chars().take(7).collect());
        }
    }
    if n > 0 {
        err_line(
            res,
            &format!(
                "  content: {} 段里有 {n} 条提交（{} …）在 {} 之前就发过，changelog 在重列历史",
                input.new_version,
                relisted.join(" "),
                input.prev_ref
            ),
        );
        return Some(4);
    }
    None
}

fn check_duplicates(
    input: &ContentInput,
    section: &str,
    res: &mut ContentResult,
) -> Result<bool, i32> {
    let dups = duplicate_bullets(section);
    if dups.is_empty() {
        return Ok(false);
    }
    if input.allow_dup {
        out_line(
            res,
            "  content: 段内有重复 bullet，已按 RELEASE_ALLOW_DUP_BULLETS=1 放行（把原因写进 PR）",
        );
        return Ok(true);
    }
    let first: String = dups[0].chars().take(72).collect();
    err_line(
        res,
        &format!(
            "  content: {} 段里同一条工作被列了两遍：{first}",
            input.new_version
        ),
    );
    err_line(
        res,
        "  content: 成因通常是 PR 用 merge 合并且标题等于某条分支提交的 subject（单提交 PR 改用 squash 即消除）",
    );
    err_line(
        res,
        "  content: 确实要发这一版就显式带 RELEASE_ALLOW_DUP_BULLETS=1 复跑，别改判据、别手改发版 PR 的 CHANGELOG",
    );
    Err(4)
}

// ---------------------------------------------------------------- selftest

fn g_capture(repo: &Path, args: &[&str]) -> Result<String, ()> {
    match capture_cmd("git", args, repo, false) {
        Ok(out) if out.status.success() => Ok(String::from_utf8_lossy(&out.stdout).into_owned()),
        _ => Err(()),
    }
}

fn g_ok(repo: &Path, args: &[&str]) -> Result<(), ()> {
    g_capture(repo, args).map(|_| ())
}

fn append_text(path: &Path, text: &str) -> Result<(), ()> {
    let mut cur = fs::read_to_string(path).map_err(|_| ())?;
    cur.push_str(text);
    fs::write(path, cur).map_err(|_| ())
}

fn init_repo(repo: &Path) -> Result<String, ()> {
    fs::create_dir_all(repo).map_err(|_| ())?;
    g_ok(repo, &["init", "-q", "."])?;
    g_ok(repo, &["config", "user.email", "selftest@example.invalid"])?;
    g_ok(repo, &["config", "user.name", "selftest"])?;
    g_ok(repo, &["config", "commit.gpgsign", "false"])?;
    g_ok(repo, &["checkout", "-qb", "main"])?;
    fs::write(repo.join("README.md"), "hi\n").map_err(|_| ())?;
    g_ok(repo, &["add", "-A"])?;
    g_ok(repo, &["commit", "-qm", "feat: one"])?;
    let sha1 = g_capture(repo, &["rev-parse", "HEAD"])?.trim().to_owned();
    let short = &sha1[..7];
    let changelog = format!(
        "# Changelog\n\n## [0.1.0](https://github.com/o/r/compare) (x)\n\n### Features\n\n* one ([{short}](https://github.com/o/r/commit/{sha1}))\n"
    );
    fs::write(repo.join("CHANGELOG.md"), changelog).map_err(|_| ())?;
    fs::write(
        repo.join(".release-please-manifest.json"),
        "{\n  \".\": \"0.1.0\"\n}\n",
    )
    .map_err(|_| ())?;
    g_ok(repo, &["add", "-A"])?;
    g_ok(repo, &["commit", "-qm", "chore(main): release 0.1.0"])?;
    g_ok(repo, &["tag", "v0.1.0"])?;
    Ok(sha1)
}

fn mk_release(repo: &Path, v: &str, shas: &[&str], sha1: &str) -> Result<String, ()> {
    let mut changelog = String::from("# Changelog\n\n");
    changelog.push_str(&format!(
        "## [{v}](https://github.com/o/r/compare) (x)\n\n### Features\n\n"
    ));
    for s in shas {
        let short: String = s.chars().take(7).collect();
        changelog.push_str(&format!(
            "* entry ([{short}](https://github.com/o/r/commit/{s}))\n"
        ));
    }
    changelog.push_str("\n## [0.1.0](https://github.com/o/r/compare) (x)\n\n### Features\n\n");
    let short1: String = sha1.chars().take(7).collect();
    changelog.push_str(&format!(
        "* one ([{short1}](https://github.com/o/r/commit/{sha1}))\n"
    ));
    fs::write(repo.join("CHANGELOG.md"), changelog).map_err(|_| ())?;
    fs::write(
        repo.join(".release-please-manifest.json"),
        format!("{{\n  \".\": \"{v}\"\n}}\n"),
    )
    .map_err(|_| ())?;
    g_ok(repo, &["add", "-A"])?;
    g_ok(
        repo,
        &["commit", "-qm", &format!("chore(main): release {v}")],
    )?;
    Ok(g_capture(repo, &["rev-parse", "HEAD"])?.trim().to_owned())
}

fn setup_fixture(repo: &Path) -> Result<Fixture, ()> {
    let sha1 = init_repo(repo)?;
    let base0 = g_capture(repo, &["rev-parse", "HEAD"])?.trim().to_owned();
    g_ok(repo, &["checkout", "-q", "--detach", &base0])?;
    let phantom = mk_release(repo, "0.1.1", &[&sha1], &sha1)?;
    g_ok(repo, &["checkout", "-q", "main"])?;
    append_text(&repo.join("README.md"), "fix\n")?;
    g_ok(repo, &["add", "-A"])?;
    g_ok(repo, &["commit", "-qm", "fix: two"])?;
    let main1 = g_capture(repo, &["rev-parse", "HEAD"])?.trim().to_owned();
    g_ok(repo, &["checkout", "-q", "--detach", &main1])?;
    let relst = mk_release(repo, "0.1.1", &[&sha1, &main1], &sha1)?;
    g_ok(repo, &["checkout", "-q", "--detach", &main1])?;
    let good = mk_release(repo, "0.1.1", &[&main1], &sha1)?;
    let bogus = "dead".repeat(10);
    g_ok(repo, &["checkout", "-q", "--detach", &main1])?;
    let unknown = mk_release(repo, "0.1.1", &[&bogus], &sha1)?;
    g_ok(repo, &["checkout", "-q", "main"])?;
    append_text(&repo.join("README.md"), "note\n")?;
    g_ok(repo, &["add", "-A"])?;
    g_ok(repo, &["commit", "-qm", "docs: note"])?;
    let main2 = g_capture(repo, &["rev-parse", "HEAD"])?.trim().to_owned();
    g_ok(repo, &["checkout", "-q", "--detach", &base0])?;
    fs::write(repo.join("NOTES.md"), "note\n").map_err(|_| ())?;
    g_ok(repo, &["add", "-A"])?;
    g_ok(repo, &["commit", "-qm", "docs: silent"])?;
    let hidden_tip = g_capture(repo, &["rev-parse", "HEAD"])?.trim().to_owned();
    g_ok(repo, &["checkout", "-q", "--detach", &base0])?;
    let docs_only = mk_release(repo, "0.1.1", &[], &sha1)?;
    g_ok(repo, &["checkout", "-q", "main"])?;
    g_ok(repo, &["checkout", "-qb", "single-feat"])?;
    fs::write(repo.join("TWICE.md"), "twice\n").map_err(|_| ())?;
    g_ok(repo, &["add", "-A"])?;
    g_ok(repo, &["commit", "-qm", "feat: landed twice"])?;
    let branch_commit = g_capture(repo, &["rev-parse", "HEAD"])?.trim().to_owned();
    g_ok(repo, &["checkout", "-q", "main"])?;
    g_ok(
        repo,
        &[
            "merge",
            "--no-ff",
            "-q",
            "-m",
            "Merge pull request #999 from o/single-feat",
            &branch_commit,
        ],
    )?;
    let main3 = g_capture(repo, &["rev-parse", "HEAD"])?.trim().to_owned();
    g_ok(repo, &["checkout", "-q", "--detach", &main3])?;
    let merged = mk_release(repo, "0.1.2", &[&main3, &branch_commit], &sha1)?;
    Ok(Fixture {
        base0,
        main1,
        main2,
        hidden_tip,
        main3,
        phantom,
        relst,
        good,
        unknown,
        docs_only,
        merged,
    })
}

fn env_allow_dup() -> bool {
    env::var("RELEASE_ALLOW_DUP_BULLETS").ok().as_deref() == Some("1")
}

fn expect(root: &Path, want: i32, desc: &str, input: &ContentInput, failures: &mut usize) {
    let res = release_content_check(root, input);
    if res.code == want {
        println!("  ✓ {desc} → exit {}", res.code);
    } else {
        eprintln!("  ✗ {desc}：期望 {want}，实际 {}", res.code);
        *failures += 1;
    }
}

fn make_input<'a>(
    head: &'a str,
    base: &'a str,
    version: &'a str,
    allow_dup: bool,
) -> ContentInput<'a> {
    ContentInput {
        prev_ref: "v0.1.0",
        head_sha: head,
        base_sha: base,
        new_version: version,
        allow_dup,
    }
}

fn run_expects(root: &Path, fx: &Fixture, failures: &mut usize) {
    let env_allow = env_allow_dup();
    let cases = [
        (
            4,
            "幻影：v0.1.0 之后 main 上没有新提交",
            fx.phantom.as_str(),
            fx.base0.as_str(),
            "0.1.1",
            env_allow,
        ),
        (
            4,
            "落后：PR head 漏了最新 main 上的 fix",
            fx.phantom.as_str(),
            fx.main1.as_str(),
            "0.1.1",
            env_allow,
        ),
        (
            4,
            "重列：段里混入已发布提交",
            fx.relst.as_str(),
            fx.main1.as_str(),
            "0.1.1",
            env_allow,
        ),
        (
            0,
            "正常：段里只有新提交",
            fx.good.as_str(),
            fx.main1.as_str(),
            "0.1.1",
            env_allow,
        ),
        (
            3,
            "不可判：段里引用本地取不到的 sha",
            fx.unknown.as_str(),
            fx.main1.as_str(),
            "0.1.1",
            env_allow,
        ),
        (
            0,
            "落后但差集全为 hidden：不阻塞",
            fx.good.as_str(),
            fx.main2.as_str(),
            "0.1.1",
            env_allow,
        ),
        (
            4,
            "幻影：tag 后只多 docs 且段里没 bullet",
            fx.docs_only.as_str(),
            fx.hidden_tip.as_str(),
            "0.1.1",
            env_allow,
        ),
        (
            4,
            "重复 bullet：merge 提交与分支提交同 subject",
            fx.merged.as_str(),
            fx.main3.as_str(),
            "0.1.2",
            env_allow,
        ),
        (
            3,
            "不可判：head 里没有 manifest 宣称的那个版本段",
            fx.good.as_str(),
            fx.main1.as_str(),
            "0.9.9",
            env_allow,
        ),
        (
            0,
            "重复但显式放行：RELEASE_ALLOW_DUP_BULLETS=1",
            fx.merged.as_str(),
            fx.main3.as_str(),
            "0.1.2",
            true,
        ),
    ];
    for (want, desc, head, base, version, allow) in cases {
        let input = make_input(head, base, version, allow);
        expect(root, want, desc, &input, failures);
    }
}

fn check_config_whitelist(root: &Path, failures: &mut usize) {
    let cfg = root.join(".release-please-config.json");
    let text = fs::read_to_string(&cfg).unwrap_or_default();
    let visible = visible_types_from_config(&text);
    if visible != RELEASE_VISIBLE_TYPES {
        let shown = if visible.is_empty() {
            "未解析出任何类型".to_owned()
        } else {
            visible
        };
        eprintln!(
            "  ✗ 白名单与 {} 漂移：脚本 '{RELEASE_VISIBLE_TYPES}' / config '{shown}'",
            cfg.display()
        );
        *failures += 1;
    } else {
        println!("  ✓ 白名单与 config 的非 hidden 类型一致（{RELEASE_VISIBLE_TYPES}）");
    }
}

fn run_selftest(root: &Path) -> i32 {
    let tmp = match tempfile::Builder::new()
        .prefix("release-pr-selftest.")
        .tempdir()
    {
        Ok(t) => t,
        Err(_) => {
            eprintln!("FAIL: selftest 的子进程异常退出（合成仓库没建起来？）");
            return 1;
        }
    };
    let repo = tmp.path().join("repo");
    let fixture = match setup_fixture(&repo) {
        Ok(f) => f,
        Err(()) => {
            eprintln!("FAIL: selftest 的子进程异常退出（合成仓库没建起来？）");
            return 1;
        }
    };
    let mut failures = 0usize;
    run_expects(&repo, &fixture, &mut failures);
    check_config_whitelist(root, &mut failures);
    if failures != 0 {
        eprintln!("FAIL: 内容判据 selftest 有 {failures} 个场景不符合预期");
        return 1;
    }
    println!("OK: selftest 10 个场景全部按预期（4/4/4/0/3/0/4/4/3/0），白名单与 config 同源。");
    0
}

// ---------------------------------------------------------------- 主流程

fn find_in_path(name: &str) -> bool {
    let Some(paths) = env::var_os("PATH") else {
        return false;
    };
    env::split_paths(&paths).any(|dir| {
        let p = dir.join(name);
        p.is_file() && is_executable(&p)
    })
}

fn is_executable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(path)
            .map(|m| m.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

fn env_or(name: &str, default: &str) -> String {
    match env::var(name) {
        Ok(v) if !v.is_empty() => v,
        _ => default.to_owned(),
    }
}

fn resolve_root() -> PathBuf {
    if let Ok(cwd) = env::current_dir() {
        for dir in cwd.ancestors() {
            if dir.join(".release-please-config.json").is_file() {
                return dir.to_path_buf();
            }
        }
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn parse_args(args: &[String]) -> Result<CliOpts, i32> {
    let mut opts = CliOpts::default();
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--approve" => opts.approve = true,
            "--selftest" => opts.selftest = true,
            "--pr" => {
                i += 1;
                let Some(v) = args.get(i) else {
                    eprintln!("--pr needs a PR number");
                    return Err(64);
                };
                if v.is_empty() {
                    eprintln!("--pr needs a PR number");
                    return Err(64);
                }
                opts.pr = Some(v.clone());
            }
            "-h" | "--help" => {
                print!("{HELP}");
                let _ = io::stdout().flush();
                return Err(0);
            }
            other => {
                eprintln!("unknown option: {other}");
                return Err(64);
            }
        }
        i += 1;
    }
    Ok(opts)
}

fn resolve_pr(root: &Path, opts: &CliOpts) -> Result<Option<String>, i32> {
    if let Some(pr) = &opts.pr {
        return Ok(Some(pr.clone()));
    }
    let out = run_strict(
        "gh",
        &[
            "pr",
            "list",
            "--state",
            "open",
            "--limit",
            "50",
            "--json",
            "number,headRefName",
            "--jq",
            JQ_PR_LIST,
        ],
        root,
    )?;
    let found = out.trim().to_owned();
    if found.is_empty() {
        Ok(None)
    } else {
        Ok(Some(found))
    }
}

fn parse_pr_view(text: &str) -> (String, String, String, String) {
    let line = text.lines().next().unwrap_or("");
    let mut parts = line.splitn(4, '\t');
    let title = parts.next().unwrap_or("").to_owned();
    let head = parts.next().unwrap_or("").to_owned();
    let state = parts.next().unwrap_or("").to_owned();
    let sha = parts.next().unwrap_or("").to_owned();
    (title, head, state, sha)
}

fn check_pure_release(root: &Path, pr: &str) -> Result<(), i32> {
    let diff = run_strict("gh", &["pr", "diff", pr, "--name-only"], root)?;
    let mut extra = String::new();
    for path in diff.lines() {
        if path.is_empty() {
            continue;
        }
        if !ALLOWED_FILES.contains(&path) {
            extra.push(' ');
            extra.push_str(path);
        }
    }
    if !extra.is_empty() {
        eprintln!("FAIL: 这不是纯版本 PR，除版本元数据外还改了:{extra}");
        eprintln!("      发版 PR 只应动 {}", ALLOWED_FILES.join(" "));
        return Err(2);
    }
    println!("  files: 只改版本元数据 ✓");
    Ok(())
}

fn check_evidence(root: &Path, head_sha: &str) -> Result<(), i32> {
    let script = root.join("scripts/evidence.sh");
    if !script.is_file() {
        return Ok(());
    }
    let head_obj = format!("{head_sha}^{{commit}}");
    if !git_ok(root, &["cat-file", "-e", &head_obj]) {
        eprintln!(
            "FAIL: 本地解不开 PR head {head_sha}，因而无法判断它的源码有没有证据（先 git fetch origin）。"
        );
        eprintln!(
            "      这里不能退回“看本地工作区的哈希”——那正是本地树新鲜而 PR head 过期的失真源头。"
        );
        return Err(3);
    }
    let status = Command::new(&script)
        .current_dir(root)
        .args(["check", "--at", head_sha])
        .status();
    if !matches!(status, Ok(s) if s.success()) {
        eprintln!(
            "FAIL: PR head {head_sha} 的源码没有对应的验证证据。先跑 ./scripts/evidence.sh record 重录，再发版。"
        );
        return Err(1);
    }
    Ok(())
}

fn print_content_fail_hint(code: i32) {
    let visible_hint = RELEASE_VISIBLE_TYPES.replace('|', "/");
    eprintln!("FAIL: 发版内容判据不过（exit {code}，见上一行）。");
    eprintln!("      自愈路径：往 main 合一个 user-facing 提交（{visible_hint}），");
    eprintln!(
        "      release-please 才会以已存在的 tag 为锚点重算这个 PR（#342 就是这么变成干净的 0.4.49 的）。"
    );
    eprintln!(
        "      docs / chore 不算 user-facing：推上去只会看到「No user facing commits found … - skipping」，"
    );
    eprintln!(
        "      PR 原样不动（2026-12-13 在 run 49078338749 上实测）。不要手改发版 PR 的 CHANGELOG。"
    );
    eprintln!("      但只差这类 hidden 提交的落后已经不判红（selftest 场景 6）：那种漂移不丢任何");
    eprintln!("      会进 changelog 的工作，发版 PR 本来也追不上它。");
}

fn check_content_honesty(
    root: &Path,
    pr: &str,
    head_branch: &str,
    head_sha: &str,
) -> Result<(), i32> {
    let base_branch = run_strict(
        "gh",
        &[
            "pr",
            "view",
            pr,
            "--json",
            "baseRefName",
            "--jq",
            ".baseRefName",
        ],
        root,
    )?
    .trim()
    .to_owned();
    let mut fetch_ok = true;
    let base_refspec = format!("refs/heads/{base_branch}:refs/remotes/origin/{base_branch}");
    if !git_inherit_ok(root, &["fetch", "-q", "origin", "--tags", &base_refspec]) {
        fetch_ok = false;
    }
    let head_refspec = format!("+refs/heads/{head_branch}:refs/remotes/origin/{head_branch}");
    if !git_inherit_ok(root, &["fetch", "-q", "origin", &head_refspec]) {
        fetch_ok = false;
    }
    if !fetch_ok {
        eprintln!(
            "FAIL: 抓不到 origin/{base_branch} 或 origin/{head_branch}，内容判据无法进行。不猜，当人工处理。"
        );
        return Err(3);
    }
    let live_base = run_strict(
        "git",
        &["rev-parse", &format!("refs/remotes/origin/{base_branch}")],
        root,
    )?
    .trim()
    .to_owned();
    let live_head = run_strict(
        "git",
        &["rev-parse", &format!("refs/remotes/origin/{head_branch}")],
        root,
    )?
    .trim()
    .to_owned();
    if live_head != head_sha {
        eprintln!(
            "FAIL: {head_branch} 的 tip 是 {live_head}，已经不是这个 PR 记录的 head {head_sha}。"
        );
        eprintln!("      说明分支刚被推过，结论对不上产物；重跑一次本脚本。");
        return Err(3);
    }
    let prev_version = manifest_version(root, &live_base);
    let new_version = manifest_version(root, &live_head);
    let prev_ref = format!("refs/tags/v{prev_version}");
    if prev_version.is_empty() || new_version.is_empty() {
        eprintln!(
            "FAIL: 读不出上一个/新版本号（.release-please-manifest.json），无法定位比较基准。"
        );
        return Err(3);
    }
    let prev_obj = format!("{prev_ref}^{{commit}}");
    if !git_ok(root, &["rev-parse", "-q", "--verify", &prev_obj]) {
        eprintln!("FAIL: 本地没有 tag v{prev_version}（main 上 manifest 写的当前版本）。");
        eprintln!(
            "      先 git fetch --tags origin；仍缺就是上一个版本没打 tag，那是发版事故，不是这个 PR 的问题。"
        );
        return Err(3);
    }
    let input = ContentInput {
        prev_ref: &prev_ref,
        head_sha: &live_head,
        base_sha: &live_base,
        new_version: &new_version,
        allow_dup: env_allow_dup(),
    };
    let res = release_content_check(root, &input);
    print!("{}", res.out);
    let _ = io::stdout().flush();
    eprint!("{}", res.err);
    if res.code != 0 {
        print_content_fail_hint(res.code);
        return Err(res.code);
    }
    Ok(())
}

fn runs_jq(head_sha: &str) -> String {
    format!(
        ".workflow_runs[] | select(.head_sha == \"{head_sha}\")\n        | \"\\(.id)\\t\\(.name)\\t\\(.status)\\t\\(.conclusion)\""
    )
}

fn approve_held_runs(root: &Path, repo_slug: &str, held_ids: &[String]) -> Result<(), i32> {
    for id in held_ids {
        println!("  approving run {id} ...");
        let ok = capture_cmd(
            "gh",
            &[
                "api",
                "-X",
                "POST",
                &format!("repos/{repo_slug}/actions/runs/{id}/approve"),
            ],
            root,
            true,
        )
        .map(|o| o.status.success())
        .unwrap_or(false);
        if !ok {
            eprintln!("  ✗ 批准 run {id} 失败：token 需要仓库 write 权限（Actions: write）。");
            return Err(3);
        }
    }
    println!(
        "  已批准，等待完成（超时 {}s）...",
        env_or("RELEASE_PR_TIMEOUT_SECONDS", DEFAULT_TIMEOUT_SECONDS)
    );
    let poll = env_or("RELEASE_PR_POLL_SECONDS", DEFAULT_POLL_SECONDS);
    for id in held_ids {
        let _ = Command::new("gh")
            .current_dir(root)
            .args(["run", "watch", id, "--interval", &poll, "--exit-status"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .status();
    }
    Ok(())
}

fn check_ci_runs(root: &Path, approve: bool, head_sha: &str, repo_slug: &str) -> Result<(), i32> {
    let jq = runs_jq(head_sha);
    let runs = gh_best_effort(
        &[
            "api",
            &format!("repos/{repo_slug}/actions/runs?per_page=100"),
            "--jq",
            &jq,
        ],
        root,
    );
    let mut held_ids: Vec<String> = Vec::new();
    let mut held_lines = String::new();
    for line in runs.lines() {
        let mut parts = line.splitn(4, '\t');
        let run_id = parts.next().unwrap_or("");
        let workflow = parts.next().unwrap_or("");
        let status = parts.next().unwrap_or("");
        let conclusion = parts.next().unwrap_or("");
        if run_id.is_empty() {
            continue;
        }
        if conclusion == "action_required" || status == "waiting" {
            held_lines.push_str(&format!("\n  - {workflow}  (run {run_id})"));
            held_ids.push(run_id.to_owned());
        }
    }
    if held_ids.is_empty() {
        return Ok(());
    }
    println!(
        "  runs: {} 个被 GitHub 扣住（action_required），CI 从未执行：{held_lines}",
        held_ids.len()
    );
    if approve {
        return approve_held_runs(root, repo_slug, &held_ids);
    }
    println!();
    eprintln!("需要人工批准（GitHub 对 bot 创建的 PR 默认要求批准）。任选其一：");
    eprintln!("  ./scripts/release-pr-check.sh --approve");
    for id in &held_ids {
        eprintln!("  gh api -X POST repos/{repo_slug}/actions/runs/{id}/approve");
    }
    println!();
    eprintln!(
        "注意：这些 run 不会出现在 `gh pr checks` 里，那里只给一行 no checks reported（退出码 1）。"
    );
    Err(3)
}

fn wait_for_checks(root: &Path, pr: &str) {
    let timeout = env_or("RELEASE_PR_TIMEOUT_SECONDS", DEFAULT_TIMEOUT_SECONDS)
        .parse::<u64>()
        .unwrap_or(1800);
    let poll = env_or("RELEASE_PR_POLL_SECONDS", DEFAULT_POLL_SECONDS)
        .parse::<f64>()
        .unwrap_or(20.0);
    let deadline = Instant::now() + Duration::from_secs(timeout);
    loop {
        let text = gh_best_effort(
            &[
                "pr",
                "checks",
                pr,
                "--json",
                "name,state",
                "--jq",
                JQ_CHECKS,
            ],
            root,
        );
        let mut pending = 0usize;
        for line in text.lines() {
            let Some((_name, state)) = line.split_once('\t') else {
                continue;
            };
            if matches!(state, "PENDING" | "QUEUED" | "IN_PROGRESS") {
                pending += 1;
            }
        }
        if pending == 0 || Instant::now() >= deadline {
            return;
        }
        std::thread::sleep(Duration::from_secs_f64(poll));
    }
}

fn tally_checks(root: &Path, pr: &str) -> Result<usize, i32> {
    wait_for_checks(root, pr);
    let text = gh_best_effort(
        &[
            "pr",
            "checks",
            pr,
            "--json",
            "name,state",
            "--jq",
            JQ_CHECKS,
        ],
        root,
    );
    let mut passed = 0usize;
    let mut failed = 0usize;
    let mut pending = 0usize;
    let mut failed_lines = String::new();
    for line in text.lines() {
        let Some((name, state)) = line.split_once('\t') else {
            continue;
        };
        if state.is_empty() {
            continue;
        }
        match state {
            "SUCCESS" | "SKIPPED" | "NEUTRAL" => passed += 1,
            "PENDING" | "QUEUED" | "IN_PROGRESS" => pending += 1,
            _ => {
                failed += 1;
                failed_lines.push_str(&format!("\n  ✗ {name}  {state}"));
            }
        }
    }
    if failed > 0 {
        eprintln!("FAIL: {failed} 个检查失败{failed_lines}");
        return Err(1);
    }
    if pending > 0 {
        eprintln!("WAIT: 还有 {pending} 个检查在跑，等完再看。");
        return Err(3);
    }
    if passed == 0 {
        eprintln!("FAIL: 这个 PR 一个检查都没有——CI 从未跑过，不能当成通过。");
        eprintln!("      先确认 build.yml 是否被触发；必要时重新 push 一次让 workflow 起来。");
        return Err(3);
    }
    Ok(passed)
}

fn check_required_contexts(root: &Path, pr: &str, repo_slug: &str) -> Result<(), i32> {
    let required_raw = gh_best_effort(
        &[
            "api",
            &format!("repos/{repo_slug}/branches/main/protection"),
            "--jq",
            ".required_status_checks.contexts[]?",
        ],
        root,
    );
    let required = required_raw.trim_end_matches('\n').to_owned();
    if required.is_empty() {
        return Ok(());
    }
    let present_raw = gh_best_effort(
        &["pr", "checks", pr, "--json", "name", "--jq", ".[].name"],
        root,
    );
    let present: BTreeSet<&str> = present_raw.lines().collect();
    let mut missing = String::new();
    for need in required.lines() {
        if need.is_empty() {
            continue;
        }
        if !present.contains(need) {
            missing.push(' ');
            missing.push_str(need);
        }
    }
    if !missing.is_empty() {
        eprintln!("FAIL: main 的必绿检查没齐，缺:{missing}");
        eprintln!("      保护已开启，缺任一项 GitHub 都会拒绝合并，报 base branch policy。");
        eprintln!("      先让 build.yml 在这条 PR 上跑完；不要为了合进去去改分支保护设置。");
        return Err(3);
    }
    println!("  required: {} 个必绿检查都在 ✓", required.lines().count());
    Ok(())
}

fn run_live_steps(root: &Path, opts: &CliOpts) -> Result<i32, i32> {
    let Some(pr) = resolve_pr(root, opts)? else {
        println!("OK: 没有待合并的发版 PR（head 分支前缀 release-please--），无需检查。");
        return Ok(0);
    };
    let info = run_strict(
        "gh",
        &[
            "pr",
            "view",
            &pr,
            "--json",
            "title,headRefName,state,headRefOid",
            "--jq",
            JQ_VIEW,
        ],
        root,
    )?;
    let (title, head_branch, pr_state, head_sha) = parse_pr_view(&info);
    println!("PR #{pr}  {title}");
    println!("  branch: {head_branch}   state: {pr_state}");
    println!("  head:   {head_sha}");
    check_pure_release(root, &pr)?;
    check_evidence(root, &head_sha)?;
    check_content_honesty(root, &pr, &head_branch, &head_sha)?;
    let repo_slug = run_strict(
        "gh",
        &[
            "repo",
            "view",
            "--json",
            "nameWithOwner",
            "--jq",
            ".nameWithOwner",
        ],
        root,
    )?
    .trim()
    .to_owned();
    check_ci_runs(root, opts.approve, &head_sha, &repo_slug)?;
    let passed = tally_checks(root, &pr)?;
    println!("  checks: {passed} 个全部通过 ✓");
    check_required_contexts(root, &pr, &repo_slug)?;
    println!("OK: 可以合并（gh pr merge {pr} --squash）。");
    Ok(0)
}

fn run_live(root: &Path, opts: &CliOpts) -> i32 {
    if !find_in_path("gh") {
        eprintln!("gh is required: https://cli.github.com");
        return 1;
    }
    match run_live_steps(root, opts) {
        Ok(code) | Err(code) => code,
    }
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let opts = match parse_args(&args) {
        Ok(opts) => opts,
        Err(code) => std::process::exit(code),
    };
    let root = resolve_root();
    let code = if opts.selftest {
        run_selftest(&root)
    } else {
        run_live(&root, &opts)
    };
    std::process::exit(code);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visible_subject_matches_config_types() {
        for s in [
            "feat: x",
            "fix(cli): x",
            "perf!: x",
            "refactor(a-b)!: x",
            "revert: x",
            "Revert \"feat: x\"",
            "feat(): x",
        ] {
            assert!(is_visible_subject(s), "{s}");
        }
        for s in [
            "docs: x",
            "chore(main): release 1.0.0",
            "test: x",
            "Merge pull request #1 from a/b",
            "feature: x",
            " feat: x",
            "feat(abc: x",
            "revert-x: y",
        ] {
            assert!(!is_visible_subject(s), "{s}");
        }
    }

    #[test]
    fn manifest_version_parses_release_please_shape() {
        let text = "{\n  \".\": \"0.4.77\"\n}\n";
        assert_eq!(manifest_version_from_text(text).as_deref(), Some("0.4.77"));
        assert_eq!(
            manifest_version_from_text("{\".\":\"1.2.3.4\"}").as_deref(),
            Some("1.2.3.4")
        );
        assert_eq!(manifest_version_from_text("{\n  \".\": \"\"\n}"), None);
        assert_eq!(manifest_version_from_text("no version here"), None);
    }

    #[test]
    fn section_extraction_stops_at_next_heading() {
        let text = "# Changelog\n\n## [0.2.0](u) (x)\n\n### Features\n\n* a\n\n## [0.1.0](u) (x)\n\n* old\n";
        let sec = extract_section(text, "0.2.0");
        assert_eq!(sec, "\n### Features\n\n* a");
        assert_eq!(extract_section(text, "0.9.9"), "");
    }

    #[test]
    fn commit_shas_are_unique_sorted_and_full_length() {
        let a = "a".repeat(40);
        let b = "b".repeat(40);
        let sec = format!(
            "* x ([1](https://github.com/o/r/commit/{b}))\n* y ([2](https://github.com/o/r/commit/{a}))\n* z ([3](https://github.com/o/r/commit/{a}))\n"
        );
        assert_eq!(extract_commit_shas(&sec), vec![a, b]);
        assert!(extract_commit_shas("/commit/xyz").is_empty());
    }

    #[test]
    fn trailing_links_strip_repeatedly() {
        let mut s = "* a ([x](https://u)) ([y](https://v))".to_owned();
        while strip_trailing_link(&mut s) {}
        assert_eq!(s, "* a");
        let mut keep = "* a ([x](https://u) tail)".to_owned();
        assert!(!strip_trailing_link(&mut keep));
        assert_eq!(keep, "* a ([x](https://u) tail)");
    }

    #[test]
    fn duplicate_bullets_ignore_leading_marker_and_links() {
        let sec = "* work ([a](https://x/commit/1))\n- work ([b](https://x/commit/2))\n+ other ([c](https://x/commit/3))\n";
        assert_eq!(duplicate_bullets(sec), vec!["work".to_owned()]);
    }

    #[test]
    fn visible_types_parse_config_lines() {
        let cfg = r#"      "changelog-sections": [
        { "type": "feat", "section": "Features" },
        { "type": "fix", "section": "Bug Fixes" },
        { "type": "docs", "section": "Documentation", "hidden": true },
        { "type": "generic", "path": "ROADMAP.md" }
      ]"#;
        assert_eq!(visible_types_from_config(cfg), "feat|fix");
        assert_eq!(visible_types_from_config("one key per line\n"), "");
    }
}
