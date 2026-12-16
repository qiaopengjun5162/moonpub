//! 分支落地判据：squash 之后，`ahead` 数和 patch-id 都不能回答「这活合进去没有」。
//!
//! 三层证据，逐层收紧。
//!
//! 第一层：`ahead == 0` → `CLEAN`，分支是 base 的祖先，没有悬空的东西。
//!
//! 第二层（内容层）：对分支动过的每个文件做三向 blob 比对（merge-base / 分支尖 / base 尖）。
//! 分支版本等于 base 版本 → 这部分内容已进主线。不等且 base 版本等于 merge-base 版本 →
//! 主线从没动过这个文件，分支的改动肯定不在主线 → `BACKLOG`（就是这一条堵住“只改既有文件”
//! 的假阴性）。不等且两边都动过 → 机器证明不了，记为 uncertain。
//!
//! 第三层（标题层）：只在内容层拿不准时当佐证。剥掉尾部 `(#N)` 后逐字相等，或该提交尾部的
//! PR 号已在 base 上 → `LANDED(title)`；指纹命中 → `LANDED(fuzzy)`（专门接住 squash 改标点）。
//! 内容等价时直接给 `LANDED(content)`，不经过标题层。`SUPERSEDED` 的含义是“内容判不了、标题
//! 也对不上”，删分支前人工确认一次。
//!
//! 为什么不能只看 `git cherry`：squash 合并会把 N 个提交压成一个新对象，patch-id 变了，
//! `cherry` 于是把**已经落地**的分支也报成未落地。本仓库 2026-12-14 实测：
//! `feat/publish-receipt-contract`（已合并为 #374）仍被 `git cherry` 报 3/3 未落地。
//!
//! 为什么不能只看「分支相对 base 独有的文件」：main 后来会把单文件拆成目录
//! （`src/cover.rs` → `src/cover/`、`src/export.rs` → `src/export/`），老分支里那些文件
//! 相对 base 是「独有的」，却是 **main 删掉的**，不是分支新增的。必须走 merge-base。
//!
//! 为什么不能只看「分支新增了哪些文件」：只改既有文件的未落地提交一个新增都没有，
//! 会被判成“没积压”。selftest 场景 7 钉的就是这个洞。
//!
//! 退出码：0 = 没有 BACKLOG；1 = 至少一个分支有真积压；2 = 看不懂输入（ref 不存在等）。
//! 这条工具本身**不进 `just check` 链**：它是仓库巡检，不是红线门禁，挂进去会让一次
//! 分支清理变成 CI 红灯。`gates.toml` 因此不需要为它登记。

use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

/// 只在代码类目录里判「分支新增」，避免把 `target/` 之类的噪声算进来。
const SCAN_PATHS: &[&str] = &["src", "tests", "scripts", "docs", "mcp", "obsidian-plugin"];

/// 指纹宽度：`type(scope)!: ` 之后取 12 个字母数字字符。短于它会把 `fix cli` 这类高频
/// 词组当成命中，长于它扛不住 squash 改写描述尾部。
const PREFIX_CHARS: usize = 12;

/// 指纹短于这个字符数就没有区分度（`chore: 起点` 这种），不产生命中，宁缺毋滥。
const MIN_FP: usize = 4;

#[derive(Debug)]
struct CheckFail(String);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Clean,
    /// 分支动过的文件内容全部与 base 一致（最硬的落地证据）
    LandedContent,
    /// 内容判不了，但每条提交的标题在 base 上逐字命中（或 PR 号命中）
    LandedTitle,
    /// 内容判不了，靠标题指纹命中（squash 重写过描述标点）
    LandedFuzzy,
    Superseded,
    Backlog,
}

impl State {
    fn label(self) -> &'static str {
        match self {
            State::Clean => "CLEAN",
            State::LandedContent => "LANDED(content)",
            State::LandedTitle => "LANDED(title)",
            State::LandedFuzzy => "LANDED(fuzzy)",
            State::Superseded => "SUPERSEDED",
            State::Backlog => "BACKLOG",
        }
    }

    /// 报告排序用：真积压顶到最前，祖先分支沉到最后。
    fn rank(self) -> u8 {
        match self {
            State::Backlog => 0,
            State::Superseded => 1,
            State::LandedFuzzy => 2,
            State::LandedTitle => 3,
            State::LandedContent => 4,
            State::Clean => 5,
        }
    }
}

#[derive(Debug)]
struct Row {
    branch: String,
    ahead: usize,
    unmatched: usize,
    /// 肯定没进主线的路径（带 reason 后缀）
    unlanded: Vec<String>,
    /// 两边都动过、机器判不了的路径
    uncertain: Vec<String>,
    state: State,
}

fn git(root: &Path, args: &[&str]) -> Result<String, CheckFail> {
    let out = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .map_err(|e| CheckFail(format!("跑不动 git {args:?}：{e}")))?;
    if !out.status.success() {
        return Err(CheckFail(format!(
            "git {args:?} 失败：{}",
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

/// squash 合并会把标题写成 `feat(x): 描述 (#123)`，比标题时先去掉尾部的 PR 号。
fn normalize_subject(raw: &str) -> String {
    let t = raw.trim();
    match t.rfind(" (#") {
        Some(i)
            if t.ends_with(')') && t[i + 3..t.len() - 1].chars().all(|c| c.is_ascii_digit()) =>
        {
            t[..i].trim().to_owned()
        }
        _ => t.to_owned(),
    }
}

/// 去掉 `type(scope)!: ` 头，只留描述部分，用于指纹比对。
/// 头必须由 ASCII 的 type/scope（可带 `!`）组成，否则整条当描述——`docs: 见 fix(x): y`
/// 这种把命令写在描述里的标题不能被剥头。
fn strip_conventional_head(s: &str) -> &str {
    let Some((idx, _)) = s.match_indices(": ").next() else {
        return s;
    };
    // 超过 40 字节的 "head" 一定不是 conventional type（type/scope 不会写这么长）
    if idx > 40 {
        return s;
    }
    let head = &s[..idx];
    let is_type = !head.is_empty()
        && head
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '(' | ')' | '-' | '_' | '!' | '.'));
    if is_type {
        s[idx + 2..].trim_start()
    } else {
        s
    }
}

/// 标题指纹：剥头后只留字母数字（**按 Unicode 判**，CJK 算字母数字；标点与空白丢掉），
/// 取前 `PREFIX_CHARS` 个。太短的指纹返回 `None`：`chore: 起点` 这种两条字的描述，谁都可能是它。
fn fingerprint_of(s: &str) -> Option<String> {
    let fp: String = strip_conventional_head(s)
        .chars()
        .filter(|c| c.is_alphanumeric())
        .take(PREFIX_CHARS)
        .collect();
    (fp.chars().count() >= MIN_FP).then_some(fp)
}

/// GitHub squash 会把 PR 号写成标题尾部的 `(#123)`。**只认尾巴**：描述中间出现的 `#168`
/// 很可能是 issue 号，拿它当落地证据会把未落地的分支洗成已落地。
fn trailing_pr(raw_subject: &str) -> Option<String> {
    let last = raw_subject.split_whitespace().next_back()?;
    let inner = last.strip_prefix('(')?.strip_suffix(')')?;
    let num = inner.strip_prefix('#')?;
    (!num.is_empty() && num.chars().all(|c| c.is_ascii_digit())).then(|| num.to_owned())
}

/// base 上的标题集合（精确）与描述前缀集合（模糊），外加 squash 落地的 PR 号。
struct BaseIndex {
    subjects: BTreeSet<String>,
    prefixes: BTreeSet<String>,
    prs: BTreeSet<String>,
}

fn index_base(root: &Path, base: &str, limit: usize) -> Result<BaseIndex, CheckFail> {
    let log = git(root, &["log", "--format=%s", &format!("-{limit}"), base])?;
    let mut subjects = BTreeSet::new();
    let mut prefixes = BTreeSet::new();
    let mut prs = BTreeSet::new();
    for line in log.lines() {
        if let Some(p) = trailing_pr(line) {
            prs.insert(p);
        }
        let norm = normalize_subject(line);
        if !norm.is_empty() {
            if let Some(fp) = fingerprint_of(&norm) {
                prefixes.insert(fp);
            }
            subjects.insert(norm);
        }
    }
    Ok(BaseIndex {
        subjects,
        prefixes,
        prs,
    })
}

/// `git cherry` 里以 `+` 开头的提交：patch-id 没在 base 上命中。
fn unmatched_commits(root: &Path, base: &str, branch: &str) -> Result<Vec<String>, CheckFail> {
    let out = git(root, &["cherry", "-v", base, branch])?;
    let mut shas = Vec::new();
    for line in out.lines() {
        if let Some(rest) = line.strip_prefix("+ ") {
            let sha: String = rest.chars().take(40).collect();
            if sha.len() == 40 {
                shas.push(sha);
            }
        }
    }
    Ok(shas)
}

/// 拿一份修订下指定路径的 blob 映射。一次 `ls-tree -r` 带 pathspec 拉完，不一个路径
/// 起一次子进程（80 个分支 × 几十个文件会慢到不用）。
fn blob_map(
    root: &Path,
    rev: &str,
    paths: &[String],
) -> Result<BTreeMap<String, String>, CheckFail> {
    let mut args: Vec<&str> = vec!["ls-tree", "-r", rev, "--"];
    for p in paths {
        args.push(p);
    }
    let out = git(root, &args)?;
    let mut map = BTreeMap::new();
    for line in out.lines() {
        // 默认格式：`<mode> <type> <object>\t<path>`
        let Some((meta, path)) = line.split_once('\t') else {
            continue;
        };
        let mut it = meta.split_whitespace();
        let _mode = it.next();
        let typ = it.next();
        let Some(oid) = it.next() else { continue };
        // 只收 blob：子模块的 commit 与目录树不参与内容比对
        if typ == Some("blob") && in_scan_paths(path) {
            map.insert(path.to_owned(), oid.to_owned());
        }
    }
    Ok(map)
}

/// 内容层：分支相对 merge-base 动过的每个文件，在 merge-base / 分支尖 / base 尖三处比 blob。
/// 返回（肯定没进主线的路径，两边都动过、机器判不了的路径）。
fn unlanded_report(
    root: &Path,
    mb: &str,
    branch: &str,
    base: &str,
) -> Result<(Vec<String>, Vec<String>), CheckFail> {
    let touched = git(root, &["diff", "--name-only", mb, branch, "--", "."])?;
    let paths: Vec<String> = touched
        .lines()
        .filter(|l| !l.is_empty() && in_scan_paths(l))
        .map(str::to_owned)
        .collect();
    if paths.is_empty() {
        return Ok((Vec::new(), Vec::new()));
    }
    let on_branch = blob_map(root, branch, &paths)?;
    let on_base = blob_map(root, base, &paths)?;
    let on_mb = blob_map(root, mb, &paths)?;

    let mut unlanded = Vec::new();
    let mut uncertain = Vec::new();
    for p in &paths {
        // 路径不存在 = None；两边都不存在算相等（分支删了、base 也删了 → 没积压）
        let b = on_branch.get(p).map(String::as_str);
        let a = on_base.get(p).map(String::as_str);
        let m = on_mb.get(p).map(String::as_str);
        if b == a {
            continue;
        }
        if a == m {
            // 主线从分叉点到现在没碰过它，而分支的版本不在上面 → 肯定没落地
            let reason = if m.is_none() {
                "分支新增，main 没有"
            } else {
                "main 未动过，分支的改动不在主线"
            };
            unlanded.push(format!("{p}（{reason}）"));
        } else {
            uncertain.push(p.clone());
        }
    }
    Ok((unlanded, uncertain))
}

fn in_scan_paths(path: &str) -> bool {
    SCAN_PATHS
        .iter()
        .any(|p| path == *p || path.starts_with(&format!("{p}/")))
}

fn classify(root: &Path, base: &str, branch: &str, idx: &BaseIndex) -> Result<Row, CheckFail> {
    let ahead_s = git(root, &["rev-list", "--count", &format!("{base}..{branch}")])?;
    let ahead: usize = ahead_s
        .parse()
        .map_err(|_| CheckFail(format!("ahead 数读不出：{ahead_s}")))?;
    if ahead == 0 {
        return Ok(Row {
            branch: branch.to_owned(),
            ahead: 0,
            unmatched: 0,
            unlanded: Vec::new(),
            uncertain: Vec::new(),
            state: State::Clean,
        });
    }

    let mb = git(root, &["merge-base", base, branch])?;
    let (unlanded, uncertain) = unlanded_report(root, &mb, branch, base)?;
    let commits = unmatched_commits(root, base, branch)?;

    let mut unmatched = 0usize;
    let mut unmatched_no_fp = 0usize;
    for sha in &commits {
        let raw = git(root, &["log", "-1", "--format=%s", sha])?;
        let subj = normalize_subject(&raw);
        // 落地证据有两个：剥掉 PR 号后标题逐字相等，或这条提交自己尾部的 PR 号已在 base 上
        if idx.subjects.contains(&subj) || trailing_pr(&raw).is_some_and(|p| idx.prs.contains(&p)) {
            continue;
        }
        unmatched += 1;
        if !fingerprint_of(&subj).is_some_and(|fp| idx.prefixes.contains(&fp)) {
            // 连指纹都对不上，说明这条标题在 main 上完全没有痕迹
            unmatched_no_fp += 1;
        }
    }

    // 证据强度递降：内容等价 > 标题逐字/PR 号 > 标题指纹 > 判不了
    let state = if !unlanded.is_empty() {
        State::Backlog
    } else if uncertain.is_empty() {
        State::LandedContent
    } else if unmatched == 0 {
        State::LandedTitle
    } else if unmatched_no_fp == 0 {
        State::LandedFuzzy
    } else {
        State::Superseded
    };

    Ok(Row {
        branch: branch.to_owned(),
        ahead,
        unmatched,
        unlanded,
        uncertain,
        state,
    })
}

fn local_branches(root: &Path) -> Result<Vec<String>, CheckFail> {
    let out = git(
        root,
        &[
            "for-each-ref",
            "--sort=-committerdate",
            "--format=%(refname:short)",
            "refs/heads",
        ],
    )?;
    Ok(out
        .lines()
        .map(str::to_owned)
        .filter(|s| !s.is_empty())
        .collect())
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// 真积压条数的唯一算法：`--json` 里的 `backlog` 和退出码必须出自同一次计数，
/// 各数一遍迟早给出两个数（场景 9 钉这一点）。
fn backlog_count(rows: &[Row]) -> usize {
    rows.iter().filter(|r| r.state == State::Backlog).count()
}

/// `--json` 的唯一形状。键名与 `state` 的取值是消费者写解析代码时唯一的依据，所以
/// 它们既写进 `HELP`，也由 `--selftest` 场景 9 钉住：键名一旦改名，按旧键读的消费者
/// 拿到的是空 `rows`，于是把「有积压」读成「0 个分支 = 没有积压」——最安静的一种假绿
/// （2026-12-16 实测踩过：按猜的 `total branches` 解析，得出 123 个分支里 0 个）。
fn json_report(base: &str, rows: &[Row], skipped: usize) -> String {
    let mut s = String::from("{\"base\":\"");
    s.push_str(&json_escape(base));
    s.push_str("\",\"backlog\":");
    s.push_str(&backlog_count(rows).to_string());
    s.push_str(",\"skipped\":");
    s.push_str(&skipped.to_string());
    s.push_str(",\"rows\":[");
    for (i, r) in rows.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        s.push_str(&format!(
            "{{\"branch\":\"{}\",\"state\":\"{}\",\"ahead\":{},\"unmatched\":{},\"unlanded\":[{}],\"uncertain\":[{}]}}",
            json_escape(&r.branch),
            r.state.label(),
            r.ahead,
            r.unmatched,
            r.unlanded
                .iter()
                .map(|f| format!("\"{}\"", json_escape(f)))
                .collect::<Vec<_>>()
                .join(","),
            r.uncertain
                .iter()
                .map(|f| format!("\"{}\"", json_escape(f)))
                .collect::<Vec<_>>()
                .join(",")
        ));
    }
    s.push_str("]}");
    s
}

fn run(root: &Path, base: &str, limit: usize, as_json: bool) -> Result<usize, CheckFail> {
    let idx = index_base(root, base, limit)?;
    let mut rows = Vec::new();
    let mut skipped = 0usize;
    for b in local_branches(root)? {
        if b == base || b == base.strip_prefix("origin/").unwrap_or(base) {
            continue;
        }
        // 单个分支判不动（孤立历史、浅克隆缺对象、没有 merge-base）只警告并点名，
        // 不让整份巡检以 2 退出；但必须说得出是哪个分支，否则漏判无声。
        match classify(root, base, &b, &idx) {
            Ok(r) => rows.push(r),
            Err(e) => {
                eprintln!("判不动 {b}，已跳过：{}", e.0);
                skipped += 1;
            }
        }
    }
    rows.sort_by_key(|r| {
        (
            r.state.rank(),
            std::cmp::Reverse(r.unlanded.len()),
            r.branch.clone(),
        )
    });

    let backlog = backlog_count(&rows);
    if as_json {
        println!("{}", json_report(base, &rows, skipped));
    } else {
        println!("base = {base}");
        println!(
            "{:<16}{:>6}{:>9}{:>9}{:>9}  branch",
            "STATE", "AHEAD", "UNCHIT", "UNLAND", "UNCERT"
        );
        for r in &rows {
            if r.state == State::Clean {
                continue;
            }
            println!(
                "{:<16}{:>6}{:>9}{:>9}{:>9}  {}",
                r.state.label(),
                r.ahead,
                r.unmatched,
                r.unlanded.len(),
                r.uncertain.len(),
                r.branch
            );
            for f in r.unlanded.iter().take(6) {
                println!("{:<50}   ! {f}", "");
            }
            if r.unlanded.len() > 6 {
                println!("{:<50}   ... 另有 {} 条", "", r.unlanded.len() - 6);
            }
        }
        let clean = rows.iter().filter(|r| r.state == State::Clean).count();
        println!(
            "\n合计 {} 个本地分支：{} CLEAN（祖先）、{} 已落地、{} 需人工确认、{} BACKLOG",
            rows.len(),
            clean,
            rows.iter()
                .filter(|r| {
                    matches!(
                        r.state,
                        State::LandedContent | State::LandedTitle | State::LandedFuzzy
                    )
                })
                .count(),
            rows.iter().filter(|r| r.state == State::Superseded).count(),
            backlog
        );
        if skipped > 0 {
            println!("另有 {skipped} 个分支判不动（见上方警告行），它们的积压情况未知。");
        }
    }
    Ok(backlog)
}

// ---------------------------------------------------------------- selftest

fn tmp_repo(tag: &str) -> Result<PathBuf, CheckFail> {
    let root = match env::var("LANDED_CHECK_TMP") {
        Ok(d) => PathBuf::from(d),
        Err(_) => env::temp_dir(),
    };
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| CheckFail(format!("时钟异常：{e}")))?
        .as_nanos();
    let dir = root.join(format!(
        "landed-selftest-{tag}-{}-{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).map_err(|e| CheckFail(format!("建不了临时目录：{e}")))?;
    Ok(dir)
}

fn commit_file(root: &Path, path: &str, content: &str, msg: &str) -> Result<(), CheckFail> {
    if let Some(parent) = Path::new(path).parent() {
        let p = root.join(parent);
        if !p.as_os_str().is_empty() {
            fs::create_dir_all(p).map_err(|e| CheckFail(format!("建目录失败：{e}")))?;
        }
    }
    fs::write(root.join(path), content).map_err(|e| CheckFail(format!("写 {path} 失败：{e}")))?;
    git(root, &["add", "-A"])?;
    git(root, &["commit", "-q", "-m", msg])?;
    Ok(())
}

fn setup(tag: &str) -> Result<PathBuf, CheckFail> {
    let root = tmp_repo(tag)?;
    git(&root, &["-c", "init.defaultBranch=main", "init", "-q"])?;
    git(&root, &["config", "user.email", "selftest@example.invalid"])?;
    git(&root, &["config", "user.name", "selftest"])?;
    git(&root, &["config", "commit.gpgsign", "false"])?;
    // 合成仓库不许跑调用方的钩子：本仓 `.git/hooks/pre-commit` 会自动改写文件，
    // 一旦全局 core.hooksPath 指向它，夹具的内容会在提交前被改动，场景结论不再可信。
    git(&root, &["config", "core.hooksPath", "no-hooks-please"])?;
    Ok(root)
}

/// 朴素判据：直接拿 `base..branch` 的新增文件当积压。场景 3 用它证明假阳性真的存在，
/// 否则那条守卫是恒真的——什么都没测。
fn naive_added(root: &Path, base: &str, branch: &str) -> Vec<String> {
    git(
        root,
        &[
            "diff",
            "--name-only",
            "--diff-filter=A",
            base,
            branch,
            "--",
            ".",
        ],
    )
    .unwrap_or_default()
    .lines()
    .map(str::to_owned)
    .collect()
}

/// 一次提交里写两个文件：squash 到主线的就是一条多文件提交，夹具得能形状对得上。
fn commit_two(root: &Path, p1: (&str, &str), p2: (&str, &str), msg: &str) -> Result<(), CheckFail> {
    for (path, content) in [p1, p2] {
        if let Some(parent) = Path::new(path).parent() {
            let d = root.join(parent);
            if !d.as_os_str().is_empty() {
                fs::create_dir_all(d).map_err(|e| CheckFail(format!("建目录失败：{e}")))?;
            }
        }
        fs::write(root.join(path), content)
            .map_err(|e| CheckFail(format!("写 {path} 失败：{e}")))?;
    }
    git(root, &["add", "-A"])?;
    git(root, &["commit", "-q", "-m", msg])?;
    Ok(())
}

/// 每条场景都必须**能被反向打红**：判据换成常量时对应场景会翻面，否则 selftest 是恒真的。
fn selftest() -> Result<(), String> {
    let mut failures: Vec<String> = Vec::new();

    // 场景 1：分支是 base 的祖先（ahead == 0）→ CLEAN
    {
        let root = match setup("clean") {
            Ok(r) => r,
            Err(e) => return Err(format!("场景 1 建仓库失败：{}", e.0)),
        };
        let _ = commit_file(&root, "src/a.rs", "fn a() {}\n", "feat: 起始提交");
        let _ = git(&root, &["branch", "ancestor"]);
        // 主线往前走，把 ancestor 发下去：它自己一条提交都不多
        let _ = commit_file(&root, "src/b.rs", "fn b() {}\n", "feat: 主线往前走");
        let idx = match index_base(&root, "main", 50) {
            Ok(i) => i,
            Err(e) => return Err(format!("场景 1 建索引失败：{}", e.0)),
        };
        let row = match classify(&root, "main", "ancestor", &idx) {
            Ok(r) => r,
            Err(e) => return Err(format!("场景 1 判定失败：{}", e.0)),
        };
        if row.state != State::Clean {
            failures.push(format!(
                "场景 1 期望 CLEAN，实得 {}（ahead {}）",
                row.state.label(),
                row.ahead
            ));
        }
    }

    // 场景 2：分支两条提交被 squash 成 main 一条 (#374 的真实形状) → LANDED(content)。
    //         先断言 `git cherry` 确实把两条都报成未命中，否则这个夹具没复现问题。
    {
        let root = match setup("squash") {
            Ok(r) => r,
            Err(e) => return Err(format!("场景 2 建仓库失败：{}", e.0)),
        };
        let _ = commit_file(&root, "src/a.rs", "fn a() {}\n", "feat: 底座");
        let _ = git(&root, &["checkout", "-q", "-b", "side"]);
        let _ = commit_file(
            &root,
            "src/one.rs",
            "fn one() {}\n",
            "feat(x): 第一部分实现",
        );
        let _ = commit_file(
            &root,
            "src/two.rs",
            "fn two() {}\n",
            "feat(x): 第二部分测试",
        );
        let _ = git(&root, &["checkout", "-q", "main"]);
        let _ = commit_two(
            &root,
            ("src/one.rs", "fn one() {}\n"),
            ("src/two.rs", "fn two() {}\n"),
            "feat(x): 完整功能，squash 了两个提交 (#374)",
        );
        let cherry = unmatched_commits(&root, "main", "side").unwrap_or_default();
        if cherry.len() != 2 {
            failures.push(format!(
                "场景 2 没复现 squash 的真实形状：git cherry 报了 {} 条未命中（应为 2），夹具失效",
                cherry.len()
            ));
        }
        let idx = match index_base(&root, "main", 50) {
            Ok(i) => i,
            Err(e) => return Err(format!("场景 2 建索引失败：{}", e.0)),
        };
        let row = match classify(&root, "main", "side", &idx) {
            Ok(r) => r,
            Err(e) => return Err(format!("场景 2 判定失败：{}", e.0)),
        };
        if row.state != State::LandedContent {
            failures.push(format!(
                "场景 2 期望 LANDED(content)，实得 {}（unlanded {:?}，uncertain {:?}）",
                row.state.label(),
                row.unlanded,
                row.uncertain
            ));
        }
    }

    // 场景 2b：内容两边都动了（机器判不了），但标题逐字命中 → LANDED(title)。
    //         这条证明标题层真的还在作证，而不是被内容层顶替后成了死代码。
    {
        let root = match setup("title") {
            Ok(r) => r,
            Err(e) => return Err(format!("场景 2b 建仓库失败：{}", e.0)),
        };
        let _ = commit_file(&root, "src/a.rs", "fn a() {}\n", "feat: 底座");
        let _ = git(&root, &["checkout", "-q", "-b", "titled"]);
        let _ = commit_file(
            &root,
            "src/a.rs",
            "fn a() {}\n// 分支那一版\n",
            "feat(t): 主线也收了这条",
        );
        let _ = git(&root, &["checkout", "-q", "main"]);
        let _ = commit_file(
            &root,
            "src/a.rs",
            "fn a() {}\n// 主线后来又改了\n",
            "feat(t): 主线也收了这条 (#7)",
        );
        let idx = match index_base(&root, "main", 50) {
            Ok(i) => i,
            Err(e) => return Err(format!("场景 2b 建索引失败：{}", e.0)),
        };
        let row = match classify(&root, "main", "titled", &idx) {
            Ok(r) => r,
            Err(e) => return Err(format!("场景 2b 判定失败：{}", e.0)),
        };
        if row.uncertain.is_empty() {
            failures.push(format!(
                "场景 2b 没造出“两边都动过”（uncertain {:?}），标题层拿不到发言权",
                row.uncertain
            ));
        }
        if row.state != State::LandedTitle {
            failures.push(format!(
                "场景 2b 期望 LANDED(title)，实得 {}（unmatched {}）",
                row.state.label(),
                row.unmatched
            ));
        }
    }

    // 场景 3：main 后来把 `src/legacy.rs` 拆成目录，老分支只在旧路径上顺手改了注释
    //        → 必须拒判 BACKLOG（这正是 2026-12-14 那批僵尸分支的成因）。
    //          同时断言朴素判据确实会误报，不然这条守卫是恒真的。
    {
        let root = match setup("moved") {
            Ok(r) => r,
            Err(e) => return Err(format!("场景 3 建仓库失败：{}", e.0)),
        };
        let _ = commit_file(
            &root,
            "src/legacy.rs",
            "fn old() {}\n",
            "chore: 起点，先有单文件",
        );
        let _ = git(&root, &["checkout", "-q", "-b", "stale"]);
        let _ = commit_file(
            &root,
            "src/legacy.rs",
            "fn old() {} // 分支上补了句注释\n",
            "docs: 分支上顺手补了注释",
        );
        let _ = git(&root, &["checkout", "-q", "main"]);
        let _ = commit_file(
            &root,
            "src/legacy/mod.rs",
            "mod x;\n",
            "refactor: 把 src/legacy.rs 拆成目录",
        );
        let _ = git(&root, &["rm", "-q", "src/legacy.rs"]);
        let _ = git(&root, &["commit", "-q", "-m", "refactor: 删掉旧的单文件"]);
        let naive = naive_added(&root, "main", "stale");
        if !naive.iter().any(|p| p == "src/legacy.rs") {
            failures.push(format!(
                "场景 3 没造出假阳性现场（朴素判据输出 {naive:?}），夹具失效"
            ));
        }
        let idx = match index_base(&root, "main", 50) {
            Ok(i) => i,
            Err(e) => return Err(format!("场景 3 建索引失败：{}", e.0)),
        };
        let row = match classify(&root, "main", "stale", &idx) {
            Ok(r) => r,
            Err(e) => return Err(format!("场景 3 判定失败：{}", e.0)),
        };
        if row.state == State::Backlog {
            failures.push(format!(
                "场景 3 把「main 删掉的文件」当成了真积压：{:?}",
                row.unlanded
            ));
        }
        // 它也不是已落地：主线和分支都动过旧路径，机器判不了，应该报成需人工确认而不是给人假安心
        if row.state != State::Superseded {
            failures.push(format!(
                "场景 3 期望 SUPERSEDED，实得 {}（ahead {}, unlanded {:?}, uncertain {:?}）",
                row.state.label(),
                row.ahead,
                row.unlanded,
                row.uncertain
            ));
        }
    }

    // 场景 4：分支新增 main 里根本没有的文件 → 必须 BACKLOG
    {
        let root = match setup("backlog") {
            Ok(r) => r,
            Err(e) => return Err(format!("场景 4 建仓库失败：{}", e.0)),
        };
        let _ = commit_file(&root, "src/a.rs", "fn a() {}\n", "feat: 底座");
        let _ = git(&root, &["checkout", "-q", "-b", "wip"]);
        let _ = commit_file(
            &root,
            "src/guard.rs",
            "fn never_landed() {}\n",
            "test: 没合进去的守卫",
        );
        let _ = git(&root, &["checkout", "-q", "main"]);
        let _ = commit_file(&root, "src/other.rs", "fn o() {}\n", "feat: main 往前走");
        let idx = match index_base(&root, "main", 50) {
            Ok(i) => i,
            Err(e) => return Err(format!("场景 4 建索引失败：{}", e.0)),
        };
        let row = match classify(&root, "main", "wip", &idx) {
            Ok(r) => r,
            Err(e) => return Err(format!("场景 4 判定失败：{}", e.0)),
        };
        if row.state != State::Backlog
            || !row.unlanded.iter().any(|f| f.starts_with("src/guard.rs"))
        {
            failures.push(format!(
                "场景 4 期望 BACKLOG + src/guard.rs，实得 {} / {:?}",
                row.state.label(),
                row.unlanded
            ));
        }
    }

    // 场景 5：主线与分支都改了同一个文件（内容判不了），且描述被 squash 改了标点
    //        → LANDED(fuzzy)，不是 SUPERSEDED
    {
        let root = match setup("prefix") {
            Ok(r) => r,
            Err(e) => return Err(format!("场景 5 建仓库失败：{}", e.0)),
        };
        let _ = commit_file(&root, "src/a.rs", "fn a() {}\n", "feat: 底座");
        let _ = git(&root, &["checkout", "-q", "-b", "side2"]);
        let _ = commit_file(
            &root,
            "src/a.rs",
            "fn a() {}\n// 分支的探测实现\n",
            "feat(p): `--links` 探测，默认零出站",
        );
        let _ = git(&root, &["checkout", "-q", "main"]);
        let _ = commit_file(
            &root,
            "src/a.rs",
            "fn a() {}\n// 主线的探测实现\n",
            "feat(p): `--links` 探测（默认零出站） (#375)",
        );
        let idx = match index_base(&root, "main", 50) {
            Ok(i) => i,
            Err(e) => return Err(format!("场景 5 建索引失败：{}", e.0)),
        };
        let row = match classify(&root, "main", "side2", &idx) {
            Ok(r) => r,
            Err(e) => return Err(format!("场景 5 判定失败：{}", e.0)),
        };
        if row.state != State::LandedFuzzy {
            failures.push(format!(
                "场景 5 期望 LANDED(fuzzy)，实得 {}（unmatched {}, uncertain {:?}）",
                row.state.label(),
                row.unmatched,
                row.uncertain
            ));
        }
    }

    // 场景 7：只改既有文件、且主线从没碰过这个文件 → 必须 BACKLOG。
    //         这条钉的是“只看新增文件”的假阴性洞：这里一个新增都没有。
    {
        let root = match setup("modonly") {
            Ok(r) => r,
            Err(e) => return Err(format!("场景 7 建仓库失败：{}", e.0)),
        };
        let _ = commit_file(&root, "src/a.rs", "fn a() {}\n", "feat: 底座");
        let _ = git(&root, &["checkout", "-q", "-b", "modonly"]);
        let _ = commit_file(
            &root,
            "src/a.rs",
            "fn a() {}\n// 这条改动谁都没收\n",
            "fix(a): 改了个已有文件，没进主线",
        );
        let _ = git(&root, &["checkout", "-q", "main"]);
        let _ = commit_file(&root, "src/b.rs", "fn b() {}\n", "feat: main 往前走");
        let idx = match index_base(&root, "main", 50) {
            Ok(i) => i,
            Err(e) => return Err(format!("场景 7 建索引失败：{}", e.0)),
        };
        let row = match classify(&root, "main", "modonly", &idx) {
            Ok(r) => r,
            Err(e) => return Err(format!("场景 7 判定失败：{}", e.0)),
        };
        if row.state != State::Backlog {
            failures.push(format!(
                "场景 7 把“只改既有文件的未落地提交”洗成了 {}，正是假阴性洞",
                row.state.label()
            ));
        }
        // 而且要说得出理由是“main 未动过”，而不是误当成新增文件
        if !row
            .unlanded
            .iter()
            .any(|f| f.starts_with("src/a.rs") && f.contains("main 未动过"))
        {
            failures.push(format!("场景 7 没给出不落地理由：{:?}", row.unlanded));
        }
    }

    // 场景 6：指纹边界——标题里没有 PR 号时不许误伤，描述太短时不许攀命中
    {
        let a = normalize_subject("fix(cli): 修一个不带编号的标题");
        if a != "fix(cli): 修一个不带编号的标题" {
            failures.push(format!("场景 6 normalize 误删了内容：{a}"));
        }
        let b = normalize_subject("feat(x): 描述 (#123)");
        if b != "feat(x): 描述" {
            failures.push(format!("场景 6 normalize 没剥掉 PR 号：{b}"));
        }
        let c = normalize_subject("docs: 见 issue (#abc) 不是数字");
        if c != "docs: 见 issue (#abc) 不是数字" {
            failures.push(format!("场景 6 把非数字括号也剥了：{c}"));
        }
        // 描述中间的 issue 号不能当成落地证据
        if trailing_pr("fix: 修 #168 的锚点查找问题").is_some() {
            failures.push("场景 6 把描述中间的 #168 当成了尾部 PR 号".to_owned());
        }
        if trailing_pr("feat(x): 描述 (#375)").as_deref() != Some("375") {
            failures.push("场景 6 认不出 squash 尾巴 (#375)".to_owned());
        }
        // 只剥第一个真头：描述里写的 `fix(x): y` 得跟着描述一起留着，不能剥两次
        if strip_conventional_head("docs: 见 fix(x): y") != "见 fix(x): y" {
            failures.push(format!(
                "场景 6 剥错了头：{:?}",
                strip_conventional_head("docs: 见 fix(x): y")
            ));
        }
        // 非 ASCII 的“头”不是 conventional type：`注意: 描述` 不许被剥成 `描述`
        if strip_conventional_head("注意: 这不是 conventional 头") != "注意: 这不是 conventional 头"
        {
            failures.push("场景 6 把中文冒号当头剥了".to_owned());
        }
        if fingerprint_of("chore: 短").is_some() {
            failures.push("场景 6 太短的描述也产指纹了，会攀命中".to_owned());
        }
    }

    // 场景 9：`--json` 的形状。这份输出没有 schema、也不挂 src/protocol，唯一的守卫
    //         就是这里；键名/顺序/取值任何一处漂了，消费者会安静地读出空集合。
    {
        let rows = vec![
            Row {
                branch: "feat/has-backlog".to_owned(),
                ahead: 3,
                unmatched: 1,
                unlanded: vec!["src/x.rs（分支新增，main 没有）".to_owned()],
                uncertain: vec![],
                state: State::Backlog,
            },
            Row {
                // 分支名里带引号和反斜杠：转义漏一个臂，后面所有键都会错位
                branch: "a\"b\\c".to_owned(),
                ahead: 0,
                unmatched: 0,
                unlanded: vec![],
                uncertain: vec!["docs/y.md".to_owned()],
                state: State::LandedContent,
            },
            Row {
                branch: "clean/one".to_owned(),
                ahead: 0,
                unmatched: 0,
                unlanded: vec![],
                uncertain: vec![],
                state: State::Clean,
            },
        ];
        let s = json_report("origin/main", &rows, 2);
        for k in [
            "{\"base\":\"",
            ",\"backlog\":",
            ",\"skipped\":",
            ",\"rows\":[",
        ] {
            if !s.contains(k) {
                failures.push(format!("场景 9 --json 少了顶层键 {k}"));
            }
        }
        // 每行六个键必须齐全：数一遍 `state` 出现次数，漏键就少一次
        if s.matches(",\"state\":\"").count() != rows.len() {
            failures.push(format!(
                "场景 9 期望 {} 行，实际出现 {} 次 state",
                rows.len(),
                s.matches(",\"state\":\"").count()
            ));
        }
        for k in [
            "{\"branch\":\"",
            ",\"ahead\":",
            ",\"unmatched\":",
            ",\"unlanded\":[",
            ",\"uncertain\":[",
        ] {
            if s.matches(k).count() != rows.len() {
                failures.push(format!(
                    "场景 9 键 {k} 出现 {} 次，应为 {} 次",
                    s.matches(k).count(),
                    rows.len()
                ));
            }
        }
        // backlog 是数出来的，不是手抄的：只有一条 BACKLOG
        if !s.contains(",\"backlog\":1,") {
            failures.push(format!("场景 9 backlog 不是数出来的：{s}"));
        }
        if !s.contains(",\"skipped\":2,") {
            failures.push(format!("场景 9 skipped 没带上：{s}"));
        }
        // 转义：期望 `a\"b\\c`，且未转义形态一次都不许出现
        if !s.contains("\"branch\":\"a\\\"b\\\\c\"") {
            failures.push(format!("场景 9 分支名里的引号/反斜杠没转义：{s}"));
        }
        if s.contains("\"branch\":\"a\"b") {
            failures.push("场景 9 出现了未转义的分支名，会击穿 JSON".to_owned());
        }
        // 零分支时的整串：让消费者能区分「没有分支」和「解析没对上」
        if json_report("origin/main", &[], 0)
            != "{\"base\":\"origin/main\",\"backlog\":0,\"skipped\":0,\"rows\":[]}"
        {
            failures.push(format!(
                "场景 9 空表形状变了：{}",
                json_report("origin/main", &[], 0)
            ));
        }
        // state 取值逐字钉住：消费者按这些串分支处理，改名等于静默失配
        for (st, want) in [
            (State::Clean, "CLEAN"),
            (State::LandedContent, "LANDED(content)"),
            (State::LandedTitle, "LANDED(title)"),
            (State::LandedFuzzy, "LANDED(fuzzy)"),
            (State::Superseded, "SUPERSEDED"),
            (State::Backlog, "BACKLOG"),
        ] {
            if st.label() != want {
                failures.push(format!(
                    "场景 9 状态标签从 {want:?} 变成了 {:?}，按旧标签匹配的消费者会静默失配",
                    st.label()
                ));
            }
        }
    }

    for f in &failures {
        eprintln!("selftest 红：{f}");
    }
    if failures.is_empty() {
        println!("selftest 通过：9 个场景全部按预期判定（含假阳性、假阴性与 --json 契约三道守卫）");
        Ok(())
    } else {
        Err(format!("{} 个场景不符", failures.len()))
    }
}

const HELP: &str = "\
landed-check —— squash 之后回答「这个分支的活到底进 main 没有」

  --base <ref>     基准分支（默认 origin/main）
  --history <N>    只对账 base 最近 N 条提交标题（默认 400）
  --json           输出机器可读结果（巡检工具的本地输出，不挂 src/protocol）
                   顶层键：base / backlog / skipped / rows
                   rows 每项：branch / state / ahead / unmatched / unlanded / uncertain
                   state 取值：CLEAN / LANDED(content) / LANDED(title) /
                         LANDED(fuzzy) / SUPERSEDED / BACKLOG
                   读不存在的键会得到空 rows，那是假的「没有积压」；形状由场景 9 钉住
  --selftest       跑合成仓库自测（9 个场景，含假阳性、假阴性与 --json 契约三道守卫）

退出码：0 = 没有 BACKLOG，1 = 至少一个分支有真积压，2 = 看不懂输入。";

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.iter().any(|a| a == "--selftest") {
        match selftest() {
            Ok(()) => std::process::exit(0),
            Err(e) => {
                eprintln!("landed-check --selftest 失败：{e}");
                std::process::exit(1);
            }
        }
    }
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("{HELP}");
        std::process::exit(0);
    }

    // 从子目录跑也要对得上仓库根，否则 base 的 tree 和 pathspec 全部错位
    let cwd = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let root = git(&cwd, &["rev-parse", "--show-toplevel"])
        .map(PathBuf::from)
        .unwrap_or(cwd);
    let mut base: &str = "origin/main";
    let mut limit = 400usize;
    let mut as_json = false;
    let mut it = args.iter().map(String::as_str);
    while let Some(a) = it.next() {
        match a {
            "--base" => match it.next() {
                Some(v) => base = v,
                None => {
                    eprintln!("--base 后面要跟一个 ref");
                    std::process::exit(2);
                }
            },
            "--history" => match it.next() {
                Some(v) => match v.parse::<usize>() {
                    Ok(n) if n > 0 => limit = n,
                    _ => {
                        eprintln!("--history 要是一个正整数：{v}");
                        std::process::exit(2);
                    }
                },
                None => {
                    eprintln!("--history 后面要跟一个数");
                    std::process::exit(2);
                }
            },
            "--json" => as_json = true,
            other => {
                eprintln!("未知参数：{other}\n\n{HELP}");
                std::process::exit(2);
            }
        }
    }

    match run(&root, base, limit, as_json) {
        Ok(0) => std::process::exit(0),
        Ok(n) => {
            if !as_json {
                eprintln!("\n{n} 个分支有 main 里不存在的源文件，先判它是不是真积压。");
            }
            std::process::exit(1);
        }
        Err(e) => {
            eprintln!("看不懂输入：{}", e.0);
            std::process::exit(2);
        }
    }
}
