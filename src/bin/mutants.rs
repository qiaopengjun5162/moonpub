//! 变异测试编排器：`scripts/mutants.sh` 的 Rust 移植。
//!
//! 往源码里注入微小故障，看测试集能不能抓住。覆盖率回答「这行代码被执行过吗」，
//! 变异测试回答「这行代码改错了会有人发现吗」。判定入口 `verdict_from` 与
//! `audit_verdict_from_text` 同时被真实运行与 `--selftest` 使用，合成场景证明
//! 被打断的跑与失效的排除条目都会变红；工具版本钉死 `PINNED_MUTANTS`。
//!
//! 退出码：0 全被抓住 / 1 有存活或排除表有死条目 / 2 用法错 / 3 工具版本不符 /
//!         4 没有可测的改动 / 5 工具自身失败 / 6 跑不完整（结论数 < 计划数）。
//! `--selftest` 复用同一套码：任一合成场景不符合预期就返回 1。

use std::env;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use moonpub::bin_support::exit_code;

const PINNED_MUTANTS: &str = "27.1.0";
const MAX_JOBS: i64 = 4;
const EXRE_PENDING_MARKER: &str = "@mutants-pending";
const AUDIT_SEP: char = '\x1f';

const HELP: &str = r#"变异测试：往源码里注入微小故障，看测试集能不能抓住。

覆盖率回答「这行代码被执行过吗」，变异测试回答「这行代码改错了会有人发现吗」。
两者差得很远：一个断言写成 `assert!(true)` 也能把行覆盖率刷到 100%，但把被它
「覆盖」的那行代码取反，测试照样全绿——这就是假覆盖。变异测试专治这个：
它把 `==` 改成 `!=`、把 `+` 改成 `-`、把返回值换成 `String::new()`，然后跑一遍
测试。测试红了叫「抓住」，绿着叫「存活」，存活即意味着那段逻辑没有任何测试在管。

为什么要挑范围（实测数字，2026-11-29 本机）：
  每个变异体 = 一次重编译 + 一次全量测试，约 100 秒（构建占大头，链接 8 个测试
  二进制）。全项目约 4200 个变异体 → 100 小时以上。而且并行会把这台机器打满，
  wall time 基本等于串行，加 -j 不会变快；并行度上限 4，超过会警告并封顶。
  所以默认只测「这次改动的行」（--in-diff），一次几十个、一小时量级；
  要更快就用 --lib（只跑 lib 单测，测试阶段从 30 秒降到 4 秒；src/bin/*.rs 的单测
  不会跑，改门禁二进制时绝不能用它，否则全表 MISSED 是范围假象）。
  全量用 --all，那是季度盘点级别的投入，绝不要放进日常流程。

用法：
  ./scripts/mutants.sh                     # 只测相对 origin/main 改动的行（差量按 merge-base 取）
  ./scripts/mutants.sh --base HEAD~3       # 指定比较基点
  ./scripts/mutants.sh --module cover      # 只测某个模块（src/cover*）
  ./scripts/mutants.sh --list --module theme   # 只列出变异体，不跑
  ./scripts/mutants.sh --all               # 全量（100 小时以上，别轻易按）
  ./scripts/mutants.sh --lib --module cover    # 快速档：只跑单元测试
  ./scripts/mutants.sh --shard 0/4         # 只跑第 0 片（编号从 0 开始！）
  ./scripts/mutants.sh --max-mutants 20    # 超过 20 个就按周号自动分片
  ./scripts/mutants.sh --install           # 版本不符时先装（CI 用）
  ./scripts/mutants.sh --selftest          # 只验证判读逻辑本身会红（不跑 cargo-mutants）
  ./scripts/mutants.sh --audit-exclusions  # 只审计 .cargo/mutants.toml 的 exclude_re 还有没有命中

真实跑之前会自动先做一次 --audit-exclusions（「条目数 + 1」轮 `--list`，不编译）：一条 exclude_re 谁都没匹配上时
cargo-mutants 一个字都不说，那批本该被排掉的变异体只是静默回到「待跑」，要等小时级
跑完才看得见。理由与实测经过见 docs/TEST_COVERAGE_ZH.md「钉死坐标在这份表里已经漂过五次」。

退出码：0 全被抓住 / 1 有存活（要看），或排除表里有死条目 / 2 用法错 / 3 工具版本不符 /
        4 没有可测的改动 / 5 工具自身失败 / 6 跑不完整（结论数 < 计划数）
--selftest 复用同一套码：任一合成场景没按预期变红（或在该绿的时候红了）就返回 1。
"#;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Changed,
    All,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TestScope {
    Full,
    Lib,
}

#[derive(Clone, Debug)]
struct Options {
    mode: Mode,
    base: String,
    module: String,
    install: bool,
    list_only: bool,
    selftest: bool,
    audit_only: bool,
    test_scope: TestScope,
    shard: String,
    max_mutants: i64,
    jobs: String,
    jobs_explicit: bool,
    timeout_multiplier: String,
}

enum Cli {
    Help,
    Run(Options),
    Error { code: i32, message: String },
}

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

fn base_tmp_dir() -> PathBuf {
    match env::var_os("TMPDIR") {
        Some(v) if !v.is_empty() => PathBuf::from(v),
        _ => PathBuf::from("/tmp"),
    }
}

fn unique_suffix() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{}.{:x}.{:x}", std::process::id(), nanos, seq)
}

fn make_temp_dir(prefix: &str) -> io::Result<PathBuf> {
    let base = base_tmp_dir();
    for _ in 0..100 {
        let candidate = base.join(format!("{}.{}", prefix, unique_suffix()));
        match fs::create_dir(&candidate) {
            Ok(()) => return Ok(candidate),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "无法创建唯一临时目录",
    ))
}

fn make_temp_file(prefix: &str) -> io::Result<PathBuf> {
    let base = base_tmp_dir();
    for _ in 0..100 {
        let candidate = base.join(format!("{}.{}", prefix, unique_suffix()));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(_) => return Ok(candidate),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "无法创建唯一临时文件",
    ))
}

struct TempDir {
    path: Option<PathBuf>,
}

impl TempDir {
    fn new(prefix: &str) -> io::Result<Self> {
        Ok(Self {
            path: Some(make_temp_dir(prefix)?),
        })
    }

    fn path(&self) -> &Path {
        self.path.as_deref().unwrap_or_else(|| Path::new(""))
    }

    fn cleanup(&mut self) {
        if let Some(p) = self.path.take() {
            let _ = fs::remove_dir_all(p);
        }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        self.cleanup();
    }
}

struct TempFileGuard {
    path: PathBuf,
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

fn resolve_jobs(raw: &str, explicit: bool) -> (String, Option<String>) {
    match raw.parse::<i64>() {
        Ok(n) if n > MAX_JOBS => {
            let warning = explicit.then(|| {
                format!(
                    "JOBS={raw} 超过并行度上限 {MAX_JOBS}：并行度超过 {MAX_JOBS} 会把慢测试拖长，让已抓住的变异体被 SIGTERM 误判成超时，已封顶到 {MAX_JOBS}"
                )
            });
            (MAX_JOBS.to_string(), warning)
        }
        _ => (raw.to_string(), None),
    }
}

fn default_jobs() -> String {
    let sysctl = Command::new("sysctl")
        .args(["-n", "hw.ncpu"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    if let Some(v) = sysctl {
        return resolve_jobs(&v, false).0;
    }
    let nproc = Command::new("nproc")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    resolve_jobs(&nproc.unwrap_or_else(|| MAX_JOBS.to_string()), false).0
}

fn next_value(args: &[String], idx: &mut usize, message: &str) -> Result<String, (i32, String)> {
    *idx += 1;
    args.get(*idx)
        .cloned()
        .ok_or_else(|| (1, message.to_string()))
}

fn strip_module_arg(raw: &str) -> String {
    let mut m = raw.strip_prefix("src/").unwrap_or(raw);
    if let Some(inner) = m.strip_suffix(".rs") {
        m = inner;
    }
    m.to_string()
}

fn parse_args(args: &[String]) -> Cli {
    let mut opts = Options {
        mode: Mode::Changed,
        base: "origin/main".to_string(),
        module: String::new(),
        install: false,
        list_only: false,
        selftest: false,
        audit_only: false,
        test_scope: TestScope::Full,
        shard: String::new(),
        max_mutants: 0,
        jobs: default_jobs(),
        jobs_explicit: false,
        timeout_multiplier: String::new(),
    };
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "--changed" => opts.mode = Mode::Changed,
            "--all" => opts.mode = Mode::All,
            "--base" => match next_value(args, &mut i, "--base 需要参数") {
                Ok(v) => opts.base = v,
                Err((code, message)) => return Cli::Error { code, message },
            },
            "--module" => match next_value(args, &mut i, "--module 需要参数") {
                Ok(v) => opts.module = strip_module_arg(&v),
                Err((code, message)) => return Cli::Error { code, message },
            },
            "--list" => opts.list_only = true,
            "--selftest" => opts.selftest = true,
            "--audit-exclusions" => opts.audit_only = true,
            "--lib" => opts.test_scope = TestScope::Lib,
            "--shard" => match next_value(args, &mut i, "--shard 需要 K/N") {
                Ok(v) => opts.shard = v,
                Err((code, message)) => return Cli::Error { code, message },
            },
            "--max-mutants" => match next_value(args, &mut i, "--max-mutants 需要数字") {
                Ok(v) => opts.max_mutants = v.parse().unwrap_or(0),
                Err((code, message)) => return Cli::Error { code, message },
            },
            "--jobs" | "-j" => match next_value(args, &mut i, "--jobs 需要参数") {
                Ok(v) => {
                    opts.jobs = v;
                    opts.jobs_explicit = true;
                }
                Err((code, message)) => return Cli::Error { code, message },
            },
            "--timeout-multiplier" => match next_value(args, &mut i, "需要参数") {
                Ok(v) => opts.timeout_multiplier = v,
                Err((code, message)) => return Cli::Error { code, message },
            },
            "--install" => opts.install = true,
            "-h" | "--help" => return Cli::Help,
            other => {
                return Cli::Error {
                    code: 2,
                    message: format!("unknown argument: {other}"),
                };
            }
        }
        i += 1;
    }
    Cli::Run(opts)
}

fn count_lines(path: &Path) -> usize {
    fs::read(path)
        .map(|bytes| bytes.iter().filter(|&&b| b == b'\n').count())
        .unwrap_or(0)
}

/// 计划条数：优先数 `mutants.json` 里带 `"file":` 的行，拿不到才退回 --list 条数。
fn planned_count_from_json(json: Option<&str>, fallback: usize) -> usize {
    let n = json
        .map(|text| {
            text.lines()
                .filter(|line| line.contains("\"file\":"))
                .count()
        })
        .unwrap_or(0);
    if n > 0 { n } else { fallback }
}

fn planned_count(dir: &Path, fallback: usize) -> usize {
    let text = fs::read_to_string(dir.join("mutants.json")).ok();
    planned_count_from_json(text.as_deref(), fallback)
}

fn verdict_from(dir: &Path, listed: usize, status: i32) -> (i32, String) {
    let caught = count_lines(&dir.join("caught.txt"));
    let missed = count_lines(&dir.join("missed.txt"));
    let timed_out = count_lines(&dir.join("timeout.txt"));
    let unviable = count_lines(&dir.join("unviable.txt"));
    let accounted = caught + missed + timed_out + unviable;
    let planned = planned_count(dir, listed);
    let mut out = String::new();
    let outcomes = dir.join("outcomes.json");
    if !outcomes.is_file() || accounted < planned {
        out.push('\n');
        out.push_str(&format!(
            "跑不完整：计划 {planned} 个变异体，四个结论文件加起来只有 {accounted} 条\n"
        ));
        if !outcomes.is_file() {
            out.push_str(
                "而且 outcomes.json 不存在——它只在跑完时写出，所以这一轮是被打断或工具自己失败了\n",
            );
        }
        out.push_str(&format!("（cargo-mutants 退出码 {status}）\n"));
        out.push_str("这种情况旧脚本会报「全部被抓住」：零结论不等于零缺口。\n");
        out.push_str(&format!(
            "明细：{}/debug.log、{}/log/\n",
            dir.display(),
            dir.display()
        ));
        return (6, out);
    }
    if status != 0 && missed == 0 && timed_out == 0 {
        out.push('\n');
        out.push_str(&format!(
            "cargo-mutants 退出码 {status}，却没写出任何存活或超时——这不是「全被抓住」，\n"
        ));
        out.push_str(&format!(
            "是工具自己出错了。看 {}/debug.log 里的 ERROR 行。\n",
            dir.display()
        ));
        return (5, out);
    }
    out.push('\n');
    out.push_str(&format!(
        "抓住 {caught} / 存活 {missed} / 超时 {timed_out} / 无法变异 {unviable}\n"
    ));
    let missed_path = dir.join("missed.txt");
    if missed_path.is_file()
        && let Ok(text) = fs::read_to_string(&missed_path)
    {
        for line in text.lines() {
            out.push_str("  存活: ");
            out.push_str(line);
            out.push('\n');
        }
    }
    if missed > 0 || timed_out > 0 {
        out.push('\n');
        out.push_str("存活 = 这行代码改错了没有任何测试会红。补测试，或在 .cargo/mutants.toml\n");
        out.push_str("的 exclude_re 里写明为什么这个变异体不值得测（等价变异 / 只是日志文案）。\n");
        out.push_str(&format!(
            "明细：{}/missed.txt、{}/log/\n",
            dir.display(),
            dir.display()
        ));
        return (1, out);
    }
    out.push_str("全部被抓住。\n");
    (0, out)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ExcludeEntry {
    pending: bool,
    regex: String,
}

fn strip_quoted(trimmed: &str, quote: char) -> String {
    let rest = trimmed.strip_prefix(quote).unwrap_or(trimmed);
    let mut cand = rest.trim_end();
    if let Some(no_comma) = cand.strip_suffix(',') {
        cand = no_comma.trim_end();
    }
    match cand.strip_suffix(quote) {
        Some(inner) => inner.to_string(),
        None => rest.to_string(),
    }
}

fn parse_exclude_re_text(text: &str) -> Vec<ExcludeEntry> {
    let mut out = Vec::new();
    let mut in_array = false;
    let mut pending = false;
    for raw in text.lines() {
        if raw.starts_with("exclude_re = [") {
            in_array = true;
            pending = false;
            continue;
        }
        if !in_array {
            continue;
        }
        if raw.starts_with(']') {
            in_array = false;
            continue;
        }
        let trimmed = raw.trim_start();
        if trimmed.starts_with('#') {
            if raw.contains(EXRE_PENDING_MARKER) {
                pending = true;
            }
            continue;
        }
        let quote = if trimmed.starts_with('"') {
            Some('"')
        } else if trimmed.starts_with('\'') {
            Some('\'')
        } else {
            None
        };
        if let Some(q) = quote {
            let regex = strip_quoted(trimmed, q);
            out.push(ExcludeEntry { pending, regex });
            pending = false;
        }
    }
    out
}

fn parse_exclude_re_file(path: &Path) -> Vec<ExcludeEntry> {
    fs::read_to_string(path)
        .map(|text| parse_exclude_re_text(&text))
        .unwrap_or_default()
}

fn entries_to_tsv(entries: &[ExcludeEntry]) -> String {
    let mut out = String::new();
    for entry in entries {
        out.push_str(&format!(
            "{}{AUDIT_SEP}{}\n",
            if entry.pending { 1 } else { 0 },
            entry.regex
        ));
    }
    out
}

struct AuditOutcome {
    code: i32,
    stdout: String,
    stderr: String,
}

fn audit_baseline(baseline: &str) -> Result<i64, String> {
    if baseline.is_empty() || !baseline.bytes().all(|b| b.is_ascii_digit()) {
        let shown = if baseline.is_empty() { "空" } else { baseline };
        return Err(format!(
            "基线计数不是数字（`{shown}`）——探测命令自己失败了，不能拿它下结论。\n"
        ));
    }
    let base: i64 = baseline.parse().map_err(|_| {
        format!("基线计数不是数字（`{baseline}`）——探测命令自己失败了，不能拿它下结论。\n")
    })?;
    if base <= 0 {
        return Err(
            "基线变异体数为 0：`cargo mutants --list` 什么都没列出来。\n这不等于「所有排除都失效」，而是工具或构建本身坏了；空集不是通过。\n"
                .to_string(),
        );
    }
    Ok(base)
}

fn audit_verdict_from_text(counts: &str, baseline: &str) -> AuditOutcome {
    let base = match audit_baseline(baseline) {
        Ok(v) => v,
        Err(message) => {
            return AuditOutcome {
                code: 5,
                stdout: String::new(),
                stderr: message,
            };
        }
    };
    let (mut total, mut dead, mut stale, mut alive, mut inflight) = (0, 0, 0, 0, 0);
    let mut out = String::new();
    let mut err = String::new();
    let mut rc = 0;
    for line in counts.lines() {
        let mut parts = line.splitn(3, AUDIT_SEP);
        let hits = parts.next().unwrap_or("");
        let pending = parts.next().unwrap_or("");
        let re = parts.next().unwrap_or("");
        if re.is_empty() {
            err.push_str(&format!(
                "counts 有一行残缺（hits=[{hits}] pending=[{pending}] re=[{re}]）——分隔符或探测输出坏了。\n"
            ));
            rc = 5;
            continue;
        }
        if hits.is_empty() || !hits.bytes().all(|b| b.is_ascii_digit()) {
            let shown = if hits.is_empty() { "空" } else { hits };
            err.push_str(&format!(
                "条目 「{re}」 的命中数不是数字（`{shown}`）——那一次探测没跑成。\n"
            ));
            rc = 5;
            continue;
        }
        let hit_n: u64 = hits.parse().unwrap_or(u64::MAX);
        let is_pending = pending.parse::<i64>().map(|n| n == 1).unwrap_or(false);
        total += 1;
        if hit_n == 0 && is_pending {
            inflight += 1;
            out.push_str(&format!(
                "  在途  hits=0  {re}（已标 {EXRE_PENDING_MARKER}）\n"
            ));
        } else if hit_n == 0 {
            dead += 1;
            out.push_str(&format!("  死条目  hits=0  {re}\n"));
        } else if is_pending {
            stale += 1;
            out.push_str(&format!(
                "  过期声明  hits={hits}  {re}（代码已在本树，{EXRE_PENDING_MARKER} 该删了）\n"
            ));
        } else {
            alive += 1;
        }
    }
    if rc != 0 {
        return AuditOutcome {
            code: 5,
            stdout: out,
            stderr: err,
        };
    }
    if total == 0 {
        return AuditOutcome {
            code: 5,
            stdout: out,
            stderr: error_or_default(
                err,
                "审计一条都没数到（counts 为空或全部残缺），不是「所有排除都命中」。\n",
            ),
        };
    }
    out.push_str(&format!(
        "exclude_re 审计：{total} 条（基线 {base} 个变异体）——命中 {alive} / 死条目 {dead} / 在途 {inflight} / 过期声明 {stale}\n"
    ));
    if dead > 0 || stale > 0 {
        out.push('\n');
        out.push_str(
            "死条目 = 坐标漂了，排除静静失效：按 `cargo mutants --list --no-config --file src/<f>.rs` 的真实\n",
        );
        out.push_str(&format!(
            "输出重钉。过期声明 = 代码已经落地但还挂着 {EXRE_PENDING_MARKER}：删掉那个标记。\n"
        ));
        out.push_str("两者都不许用「删了这条排除」交差——那等于把别人写下的理由一起删掉。\n");
        return AuditOutcome {
            code: 1,
            stdout: out,
            stderr: err,
        };
    }
    out.push_str("每一条都还在匹配东西。\n");
    AuditOutcome {
        code: 0,
        stdout: out,
        stderr: err,
    }
}

fn error_or_default(existing: String, extra: &str) -> String {
    if existing.is_empty() {
        extra.to_string()
    } else {
        format!("{existing}{extra}")
    }
}

fn audit_probe_to(tmp: &Path) -> i32 {
    if !Path::new(".cargo/mutants.toml").is_file() {
        eprintln!("找不到 .cargo/mutants.toml（本脚本必须在仓库根目录跑）");
        return 5;
    }
    let text = match fs::read_to_string(".cargo/mutants.toml") {
        Ok(t) => t,
        Err(_) => {
            eprintln!("找不到 .cargo/mutants.toml（本脚本必须在仓库根目录跑）");
            return 5;
        }
    };
    let entries = parse_exclude_re_text(&text);
    let _ = fs::write(tmp.join("entries.tsv"), entries_to_tsv(&entries));
    let total = entries.len();
    if total == 0 {
        eprintln!("从 .cargo/mutants.toml 解析出 0 条 exclude_re。");
        eprintln!("要么表真是空的，要么解析器跟不上文件格式（两种引号都要覆盖）——后者是假绿。");
        return 5;
    }
    let baseline = match Command::new("cargo")
        .args(["mutants", "--list", "--no-config"])
        .output()
    {
        Ok(o) => o,
        Err(e) => {
            eprintln!("基线 `cargo mutants --list --no-config` 自己失败了（退出码非 0）：");
            eprintln!("  | {e}");
            return 5;
        }
    };
    let _ = fs::write(tmp.join("base.txt"), &baseline.stdout);
    if !baseline.status.success() {
        eprintln!("基线 `cargo mutants --list --no-config` 自己失败了（退出码非 0）：");
        for line in String::from_utf8_lossy(&baseline.stderr).lines() {
            eprintln!("  | {line}");
        }
        return 5;
    }
    let base_text = String::from_utf8_lossy(&baseline.stdout);
    let base_count = base_text.lines().filter(|l| l.starts_with("src/")).count();
    let mut counts_data = String::new();
    for (idx, entry) in entries.iter().enumerate() {
        let n = idx + 1;
        let probe = Command::new("cargo")
            .args(["mutants", "--list", "--no-config", "-E"])
            .arg(&entry.regex)
            .output();
        let probe = match probe {
            Ok(o) => o,
            Err(e) => {
                eprintln!(
                    "第 {n}/{total} 条探测失败（正则本身可能不合法）：{}",
                    entry.regex
                );
                eprintln!("  | {e}");
                return 5;
            }
        };
        if !probe.status.success() {
            eprintln!(
                "第 {n}/{total} 条探测失败（正则本身可能不合法）：{}",
                entry.regex
            );
            for line in String::from_utf8_lossy(&probe.stderr).lines() {
                eprintln!("  | {line}");
            }
            return 5;
        }
        let matching = String::from_utf8_lossy(&probe.stdout)
            .lines()
            .filter(|l| l.starts_with("src/"))
            .count();
        let hits = base_count as i64 - matching as i64;
        counts_data.push_str(&format!(
            "{hits}{AUDIT_SEP}{}{AUDIT_SEP}{}\n",
            if entry.pending { 1 } else { 0 },
            entry.regex
        ));
        print!(".");
        let _ = io::stdout().flush();
    }
    println!();
    let _ = fs::write(tmp.join("counts.tsv"), &counts_data);
    let outcome = audit_verdict_from_text(&counts_data, &base_count.to_string());
    print!("{}", outcome.stdout);
    eprint!("{}", outcome.stderr);
    outcome.code
}

fn audit_main_init() -> i32 {
    let tmp = match TempDir::new("moonpub-exre-audit") {
        Ok(t) => t,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    audit_probe_to(tmp.path())
}

fn st_lines(path: &Path, n: usize) {
    let mut text = String::new();
    for i in 1..=n {
        text.push_str(&format!("src/x.rs:{i}:5: replace f -> () with ()\n"));
    }
    let _ = fs::write(path, text);
}

fn st_json(path: &Path, n: usize) {
    let mut text = String::from("[\n");
    for i in 1..=n {
        if i > 1 {
            text.push_str(",\n");
        }
        text.push_str(&format!(
            "  {{\"file\":\"src/x.rs\",\"line\":{i},\"function\":\"f\",\"mutation\":\"replace f -> () with ()\"}}"
        ));
    }
    text.push_str("\n]\n");
    let _ = fs::write(path, text);
}

#[derive(Clone, Copy)]
enum EntriesMode {
    Count(usize),
    Missing,
    Empty,
}

struct VerdictCase {
    name: &'static str,
    want: i32,
    listed: usize,
    status: i32,
    outcomes: bool,
    entries: EntriesMode,
    counts: [usize; 4],
}

struct SelftestStats {
    fails: usize,
    cases: usize,
}

fn run_verdict_case(tmp: &Path, case: &VerdictCase, stats: &mut SelftestStats) {
    let dir = tmp.join(case.name);
    let _ = fs::create_dir_all(&dir);
    let names = ["caught.txt", "missed.txt", "timeout.txt", "unviable.txt"];
    for (idx, n) in case.counts.iter().enumerate() {
        st_lines(&dir.join(names[idx]), *n);
    }
    match case.entries {
        EntriesMode::Missing => {}
        EntriesMode::Empty => {
            let _ = fs::write(dir.join("mutants.json"), "[]\n");
        }
        EntriesMode::Count(n) => st_json(&dir.join("mutants.json"), n),
    }
    if case.outcomes {
        let total: usize = case.counts.iter().sum();
        let _ = fs::write(
            dir.join("outcomes.json"),
            format!("{{\"total_mutants\": {total}}}\n"),
        );
    }
    let (got, out) = verdict_from(&dir, case.listed, case.status);
    stats.cases += 1;
    if got == case.want {
        println!("  ok    {} → {got}", case.name);
    } else {
        println!("  FAIL  {}：期望 {}，实得 {got}", case.name, case.want);
        for line in out.lines() {
            println!("        | {line}");
        }
        stats.fails += 1;
    }
}

struct AuditCase {
    name: &'static str,
    want: i32,
    baseline: &'static str,
    rows: &'static [&'static str],
}

fn audit_rows_to_counts(rows: &[&str]) -> String {
    let mut out = String::new();
    for row in rows {
        let mut parts = row.splitn(3, '|');
        let hits = parts.next().unwrap_or("");
        let pending = parts.next().unwrap_or("");
        let re = parts.next().unwrap_or("");
        out.push_str(&format!("{hits}{AUDIT_SEP}{pending}{AUDIT_SEP}{re}\n"));
    }
    out
}

fn run_audit_case(case: &AuditCase, stats: &mut SelftestStats) {
    let counts = audit_rows_to_counts(case.rows);
    let outcome = audit_verdict_from_text(&counts, case.baseline);
    stats.cases += 1;
    if outcome.code == case.want {
        println!("  ok    {} → {}", case.name, outcome.code);
    } else {
        println!(
            "  FAIL  {}：期望 {}，实得 {}",
            case.name, case.want, outcome.code
        );
        for line in format!("{}{}", outcome.stdout, outcome.stderr).lines() {
            println!("        | {line}");
        }
        stats.fails += 1;
    }
}

const PARSE_FIXTURE: &str = "exclude_globs = [\"src/property_tests.rs\"]\nexclude_re = [\n  # 双引号一条\n  \"a.rs:1:1: replace [+] with [-] in f\",\n  # 单引号一条，上方声明了在途\n  # @mutants-pending 那条代码还没进本树\n  'b\\.rs:2:2: delete ! in g',\n]\nminimum_test_timeout = 120.0\n";

fn run_parse_case(tmp: &Path, name: &str, want: &str, stats: &mut SelftestStats) {
    let dir = tmp.join(name);
    let _ = fs::create_dir_all(&dir);
    let fixture = dir.join("mutants.toml");
    let _ = fs::write(&fixture, PARSE_FIXTURE);
    let entries = parse_exclude_re_file(&fixture);
    let got = entries
        .iter()
        .map(|e| format!("{}|{}", if e.pending { 1 } else { 0 }, e.regex))
        .collect::<Vec<_>>()
        .join("\n");
    stats.cases += 1;
    if got == want {
        println!("  ok    {name}");
    } else {
        println!("  FAIL  {name}：解析结果不符预期");
        println!("        期望 | {want}");
        println!("        实得 | {got}");
        stats.fails += 1;
    }
}

fn selftest_cases() -> Vec<VerdictCase> {
    vec![
        VerdictCase {
            name: "complete_all_caught",
            want: 0,
            listed: 3,
            status: 0,
            outcomes: true,
            entries: EntriesMode::Count(3),
            counts: [3, 0, 0, 0],
        },
        VerdictCase {
            name: "missed_blocks",
            want: 1,
            listed: 2,
            status: 1,
            outcomes: true,
            entries: EntriesMode::Count(2),
            counts: [1, 1, 0, 0],
        },
        VerdictCase {
            name: "timeout_blocks",
            want: 1,
            listed: 2,
            status: 1,
            outcomes: true,
            entries: EntriesMode::Count(2),
            counts: [1, 0, 1, 0],
        },
        VerdictCase {
            name: "tool_failed_without_verdict",
            want: 5,
            listed: 2,
            status: 3,
            outcomes: true,
            entries: EntriesMode::Count(2),
            counts: [2, 0, 0, 0],
        },
        VerdictCase {
            name: "partial_accounting",
            want: 6,
            listed: 7,
            status: 130,
            outcomes: true,
            entries: EntriesMode::Count(7),
            counts: [1, 0, 0, 1],
        },
        VerdictCase {
            name: "missing_outcomes_json",
            want: 6,
            listed: 1,
            status: 0,
            outcomes: false,
            entries: EntriesMode::Count(1),
            counts: [1, 0, 0, 0],
        },
        VerdictCase {
            name: "zero_conclusions",
            want: 6,
            listed: 7,
            status: 2,
            outcomes: false,
            entries: EntriesMode::Count(7),
            counts: [0, 0, 0, 0],
        },
        VerdictCase {
            name: "planned_falls_back_to_list",
            want: 6,
            listed: 5,
            status: 0,
            outcomes: true,
            entries: EntriesMode::Missing,
            counts: [1, 0, 0, 0],
        },
        VerdictCase {
            name: "empty_plan_json_uses_fallback",
            want: 6,
            listed: 4,
            status: 0,
            outcomes: true,
            entries: EntriesMode::Empty,
            counts: [2, 0, 0, 0],
        },
    ]
}

fn selftest_audit_cases() -> Vec<AuditCase> {
    vec![
        AuditCase {
            name: "audit_all_alive",
            want: 0,
            baseline: "100",
            rows: &["3|0|x.rs:1:1: a", "1|0|y\\.rs:2:2: b"],
        },
        AuditCase {
            name: "audit_dead_entry_blocks",
            want: 1,
            baseline: "100",
            rows: &["3|0|x.rs:1:1: a", "0|0|y\\.rs:2:2: b"],
        },
        AuditCase {
            name: "audit_declared_pending_passes",
            want: 0,
            baseline: "100",
            rows: &["3|0|x.rs:1:1: a", "0|1|y\\.rs:2:2: b"],
        },
        AuditCase {
            name: "audit_stale_pending_blocks",
            want: 1,
            baseline: "100",
            rows: &["2|1|y\\.rs:2:2: b"],
        },
        AuditCase {
            name: "audit_zero_baseline_is_tool_failure",
            want: 5,
            baseline: "0",
            rows: &["0|0|x.rs:1:1: a"],
        },
        AuditCase {
            name: "audit_nonnumeric_hits_is_tool_failure",
            want: 5,
            baseline: "100",
            rows: &["|0|x.rs:1:1: a"],
        },
        AuditCase {
            name: "audit_empty_counts_is_not_pass",
            want: 5,
            baseline: "100",
            rows: &[],
        },
        AuditCase {
            name: "audit_truncated_row_is_tool_failure",
            want: 5,
            baseline: "100",
            rows: &["3|0|x.rs:1:1: a", "2|0|"],
        },
    ]
}

fn selftest_main() -> i32 {
    let mut tmp = match TempDir::new("moonpub-mutants-selftest") {
        Ok(t) => t,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    let mut stats = SelftestStats { fails: 0, cases: 0 };
    for case in selftest_cases() {
        run_verdict_case(tmp.path(), &case, &mut stats);
    }
    for case in selftest_audit_cases() {
        run_audit_case(&case, &mut stats);
    }
    let want_parse = "0|a.rs:1:1: replace [+] with [-] in f\n1|b\\.rs:2:2: delete ! in g";
    run_parse_case(
        tmp.path(),
        "audit_parses_both_quote_styles",
        want_parse,
        &mut stats,
    );
    if stats.fails > 0 {
        let kept = tmp.path().display().to_string();
        println!();
        println!("--selftest 失败：{} 个场景不符合预期。", stats.fails);
        println!(
            "verdict_from 与 audit_verdict_from 是 just check 里 mutants-selftest 那道门禁的全部内容，"
        );
        println!("它们悄悄失效比没有这道门禁更坏。合成场景留在 {kept} 供复查。");
        return 1;
    }
    tmp.cleanup();
    println!(
        "--selftest：{} 个场景全部符合预期（跑不完整与零命中排除都会变红，完整跑与在途声明不误报）。",
        stats.cases
    );
    0
}

fn command_exists(name: &str) -> bool {
    let Some(paths) = env::var_os("PATH") else {
        return false;
    };
    for dir in env::split_paths(&paths) {
        let candidate = dir.join(name);
        let Ok(meta) = fs::metadata(&candidate) else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if meta.permissions().mode() & 0o111 == 0 {
                continue;
            }
        }
        return true;
    }
    false
}

fn parse_version_token(output: &std::process::Output) -> String {
    String::from_utf8_lossy(&output.stdout)
        .split_whitespace()
        .nth(1)
        .unwrap_or("")
        .to_string()
}

fn cargo_mutants_version() -> String {
    match Command::new("cargo")
        .args(["mutants", "--version"])
        .output()
    {
        Ok(o) => parse_version_token(&o),
        Err(_) => String::new(),
    }
}

fn cargo_mutants_version_strict() -> Result<String, i32> {
    match Command::new("cargo")
        .args(["mutants", "--version"])
        .output()
    {
        Ok(o) if o.status.success() => Ok(parse_version_token(&o)),
        Ok(o) => Err(exit_code(&o.status)),
        Err(_) => Err(127),
    }
}

fn ensure_tool(opts: &Options) -> Result<String, i32> {
    let mut current = if command_exists("cargo-mutants") {
        cargo_mutants_version()
    } else {
        String::new()
    };
    if current != PINNED_MUTANTS {
        let shown = if current.is_empty() {
            "未安装".to_string()
        } else {
            current.clone()
        };
        eprintln!("cargo-mutants 版本不符：期望 {PINNED_MUTANTS}，当前 {shown}");
        if opts.install {
            eprintln!("正在安装 cargo-mutants {PINNED_MUTANTS}（需编译，约 3-6 分钟）…");
            let status = Command::new("cargo")
                .args([
                    "install",
                    "cargo-mutants",
                    "--locked",
                    "--version",
                    PINNED_MUTANTS,
                    "--force",
                ])
                .status();
            match status {
                Ok(s) if s.success() => {}
                Ok(s) => return Err(exit_code(&s)),
                Err(e) => {
                    eprintln!("{e}");
                    return Err(127);
                }
            }
            current = cargo_mutants_version_strict()?;
        } else {
            eprintln!("请先运行：");
            eprintln!("  cargo install cargo-mutants --locked --version {PINNED_MUTANTS} --force");
            eprintln!("或者加 --install 让本脚本代劳。");
            return Err(3);
        }
    }
    let has_nextest = command_exists("cargo-nextest")
        || Command::new("cargo")
            .args(["nextest", "--version"])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
    if !has_nextest {
        eprintln!("缺 cargo-nextest：cargo install cargo-nextest --locked");
        return Err(3);
    }
    println!("cargo-mutants {current}");
    Ok(current)
}

fn run_inherit(mut cmd: Command) -> i32 {
    match cmd.status() {
        Ok(s) if s.success() => 0,
        Ok(s) => exit_code(&s),
        Err(e) => {
            eprintln!("{e}");
            127
        }
    }
}

fn append_module_args(opts: &Options, args: &mut Vec<String>) -> Result<(), i32> {
    if opts.module.is_empty() {
        return Ok(());
    }
    let file = format!("src/{}.rs", opts.module);
    let dir = format!("src/{}", opts.module);
    if !Path::new(&file).exists() && !Path::new(&dir).is_dir() {
        eprintln!("找不到模块 {file} 或 {dir}/");
        return Err(2);
    }
    println!("范围：src/{}", opts.module);
    args.push("--file".to_string());
    args.push(file);
    if Path::new(&dir).is_dir() {
        args.push("--file".to_string());
        args.push(format!("src/{}/**/*.rs", opts.module));
    }
    Ok(())
}

fn git_stdout(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn prepare_changed_diff(
    opts: &Options,
    args: &mut Vec<String>,
) -> Result<Option<TempFileGuard>, i32> {
    if !opts.module.is_empty() {
        println!("模式：模块");
        return Ok(None);
    }
    let base = opts.base.as_str();
    let verified = Command::new("git")
        .args(["rev-parse", "--verify", "--quiet", base])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    if !verified {
        eprintln!("基点 `{base}` 不存在；先 git fetch，或用 --base <ref> 指定。");
        return Err(2);
    }
    let merge_base = git_stdout(&["merge-base", base, "HEAD"]).unwrap_or_default();
    if merge_base.is_empty() {
        eprintln!("`{base}` 与 HEAD 没有共同祖先，取不出差量；用 --base 指定真正的分支基点。");
        return Err(2);
    }
    let is_ancestor = Command::new("git")
        .args(["merge-base", "--is-ancestor", base, "HEAD"])
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if !is_ancestor {
        let short = git_stdout(&["rev-parse", "--short", &merge_base]).unwrap_or_default();
        println!(
            "提示：`{base}` 不是 HEAD 的祖先（分支落后，或本分支已被 squash 合并）；差量按共同祖先 {short} 取。"
        );
    }
    let diff_path = make_temp_file("moonpub-mutants-diff").map_err(|e| {
        eprintln!("{e}");
        1
    })?;
    let guard = TempFileGuard {
        path: diff_path.clone(),
    };
    let file = fs::File::create(&diff_path).map_err(|e| {
        eprintln!("{e}");
        1
    })?;
    let status = Command::new("git")
        .args([
            "diff",
            "--no-color",
            "--unified=0",
            &merge_base,
            "HEAD",
            "--",
            "src/*.rs",
            "src/**/*.rs",
        ])
        .stdout(Stdio::from(file))
        .status();
    match status {
        Ok(s) if s.success() => {}
        Ok(s) => return Err(exit_code(&s)),
        Err(e) => {
            eprintln!("{e}");
            return Err(127);
        }
    }
    let size = fs::metadata(&diff_path).map(|m| m.len()).unwrap_or(0);
    if size == 0 {
        let short = git_stdout(&["rev-parse", "--short", &merge_base]).unwrap_or_default();
        eprintln!("相对 {short} 没有 src 代码改动，没有可测的变异体。");
        return Err(4);
    }
    let diff_text = fs::read_to_string(&diff_path).unwrap_or_default();
    let changed_lines = diff_text
        .lines()
        .filter(|line| line.starts_with("@@"))
        .count();
    let short = git_stdout(&["rev-parse", "--short", &merge_base]).unwrap_or_default();
    println!("模式：改动行（{short}..HEAD，{changed_lines} 个改动块）");
    args.push("--in-diff".to_string());
    args.push(diff_path.to_string_lossy().into_owned());
    Ok(Some(guard))
}

fn current_week_number() -> i64 {
    let out = Command::new("date").arg("+%V").output().ok();
    let raw = out
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    let trimmed = raw.trim_start_matches('0');
    if trimmed.is_empty() {
        0
    } else {
        trimmed.parse().unwrap_or(0)
    }
}

fn list_mutant_count(args: &[String]) -> usize {
    let out = Command::new("cargo")
        .arg("mutants")
        .args(args)
        .arg("--list")
        .stderr(Stdio::null())
        .output();
    match out {
        Ok(o) => String::from_utf8_lossy(&o.stdout)
            .lines()
            .filter(|line| line.starts_with("src/"))
            .count(),
        Err(_) => 0,
    }
}

fn run_well_formed(args: &[String], opts: &Options) -> i32 {
    let mut args = args.to_vec();
    let count = list_mutant_count(&args);
    if count == 0 {
        eprintln!("这个范围里没有可测的变异体。");
        return 4;
    }
    let seconds_each: i64 = if opts.test_scope == TestScope::Lib {
        80
    } else {
        100
    };
    let mut shard = opts.shard.clone();
    let mut mutant_count = count;
    if shard.is_empty() && opts.max_mutants > 0 && count as i64 > opts.max_mutants {
        let shards = (count as i64 + opts.max_mutants - 1) / opts.max_mutants;
        let shard_idx = current_week_number() % shards;
        shard = format!("{shard_idx}/{shards}");
        println!(
            "变异体 {count} 个 > 单片上限 {}，本次只跑分片 {shard}（按周号轮换）",
            opts.max_mutants
        );
        mutant_count = ((count as i64 + shards - 1) / shards) as usize;
    }
    if !shard.is_empty() {
        args.push("--shard".to_string());
        args.push(shard);
    }
    let per_minute = (mutant_count as i64 * seconds_each + 59) / 60;
    println!(
        "变异体 {mutant_count} 个，预计 {per_minute} 分钟左右（首次跑要额外几分钟构建依赖；要中途停：Ctrl-C）"
    );
    if opts.test_scope == TestScope::Lib {
        args.push("--".to_string());
        args.push("--lib".to_string());
    }
    let _ = fs::remove_dir_all("mutants.out");
    let tool_status = {
        let mut cmd = Command::new("cargo");
        cmd.arg("mutants").args(&args);
        match cmd.status() {
            Ok(s) => exit_code(&s),
            Err(e) => {
                eprintln!("{e}");
                127
            }
        }
    };
    if !Path::new("mutants.out").is_dir() {
        eprintln!("cargo-mutants 没有产出报告（退出码 {tool_status}），先看它自己的报错。");
        return 5;
    }
    let (rc, out) = verdict_from(Path::new("mutants.out"), mutant_count, tool_status);
    print!("{out}");
    rc
}

fn run() -> i32 {
    let raw: Vec<String> = env::args().skip(1).collect();
    let opts = match parse_args(&raw) {
        Cli::Help => {
            print!("{HELP}");
            return 0;
        }
        Cli::Error { code, message } => {
            eprintln!("{message}");
            return code;
        }
        Cli::Run(o) => o,
    };
    let _ = env::set_current_dir(env!("CARGO_MANIFEST_DIR"));

    let (mut jobs, jobs_warning) = resolve_jobs(&opts.jobs, opts.jobs_explicit);
    if let Some(message) = jobs_warning {
        eprintln!("{message}");
    }
    let external_target = env::var_os("CARGO_TARGET_DIR").is_some_and(|v| !v.is_empty());
    if external_target
        && let Ok(n) = jobs.parse::<i64>()
        && n > 1
    {
        eprintln!(
            "检测到外部 CARGO_TARGET_DIR：并行 job 共享同一份产物会让变异体跳过重编译（假阴性），JOBS 由 {jobs} 降到 1"
        );
        jobs = "1".to_string();
    }
    let mut opts = opts;
    opts.jobs = jobs;

    if opts.selftest {
        return selftest_main();
    }

    if let Err(code) = ensure_tool(&opts) {
        return code;
    }

    if opts.audit_only {
        return audit_main_init();
    }

    let mut args: Vec<String> = vec![
        "--test-tool".to_string(),
        "nextest".to_string(),
        "--jobs".to_string(),
        opts.jobs.clone(),
    ];
    if !opts.timeout_multiplier.is_empty() {
        args.push("--timeout-multiplier".to_string());
        args.push(opts.timeout_multiplier.clone());
    }
    if let Err(code) = append_module_args(&opts, &mut args) {
        return code;
    }
    let mut _diff_guard: Option<TempFileGuard> = None;
    match opts.mode {
        Mode::All => {
            println!("模式：全量（约 4200 个变异体，实测每个约 100 秒 → 100 小时以上）");
        }
        Mode::Changed => match prepare_changed_diff(&opts, &mut args) {
            Ok(guard) => _diff_guard = guard,
            Err(code) => return code,
        },
    }
    if opts.test_scope == TestScope::Lib {
        println!("测试范围：只跑单元测试（--lib，快但漏集成测试）");
    }
    if opts.list_only {
        let mut cmd = Command::new("cargo");
        cmd.arg("mutants").args(&args).arg("--list");
        return run_inherit(cmd);
    }
    let audit_rc = audit_main_init();
    if audit_rc != 0 {
        return audit_rc;
    }
    run_well_formed(&args, &opts)
}

fn main() {
    std::process::exit(run());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_exclude_re_handles_both_quote_styles_and_pending() {
        let entries = parse_exclude_re_text(PARSE_FIXTURE);
        assert_eq!(
            entries,
            vec![
                ExcludeEntry {
                    pending: false,
                    regex: "a.rs:1:1: replace [+] with [-] in f".to_string(),
                },
                ExcludeEntry {
                    pending: true,
                    regex: "b\\.rs:2:2: delete ! in g".to_string(),
                },
            ]
        );
    }

    #[test]
    fn parse_exclude_re_stops_at_array_end() {
        let text = "exclude_re = [\n  \"a\",\n]\nexclude_globs = [\n  \"b\",\n]\n";
        let entries = parse_exclude_re_text(text);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].regex, "a");
    }

    #[test]
    fn planned_count_prefers_file_entries_then_fallback() {
        let json = "[\n  {\"file\":\"src/a.rs\"},\n  {\"file\":\"src/b.rs\"}\n]\n";
        assert_eq!(planned_count_from_json(Some(json), 99), 2);
        assert_eq!(planned_count_from_json(Some("[]\n"), 7), 7);
        assert_eq!(planned_count_from_json(None, 5), 5);
    }

    #[test]
    fn audit_verdict_distinguishes_pending_from_dead_and_stale() {
        let ok = audit_verdict_from_text(
            &format!("3{AUDIT_SEP}0{AUDIT_SEP}a\n0{AUDIT_SEP}1{AUDIT_SEP}b\n"),
            "100",
        );
        assert_eq!(ok.code, 0);
        assert!(
            ok.stdout
                .contains("命中 1 / 死条目 0 / 在途 1 / 过期声明 0")
        );
        let stale = audit_verdict_from_text(&format!("3{AUDIT_SEP}1{AUDIT_SEP}b\n"), "100");
        assert_eq!(stale.code, 1);
        let dead = audit_verdict_from_text(&format!("0{AUDIT_SEP}0{AUDIT_SEP}b\n"), "100");
        assert_eq!(dead.code, 1);
    }

    #[test]
    fn audit_verdict_rejects_empty_or_bad_inputs() {
        assert_eq!(audit_verdict_from_text("", "100").code, 5);
        assert_eq!(audit_verdict_from_text("", "0").code, 5);
        assert_eq!(audit_verdict_from_text("", "abc").code, 5);
        let bad = audit_verdict_from_text(&format!("{AUDIT_SEP}0{AUDIT_SEP}x\n"), "100");
        assert_eq!(bad.code, 5);
        let truncated = audit_verdict_from_text(&format!("3{AUDIT_SEP}0{AUDIT_SEP}\n"), "100");
        assert_eq!(truncated.code, 5);
    }

    #[test]
    fn verdict_from_catches_interrupted_runs() {
        let tmp = TempDir::new("moonpub-mutants-test").expect("tmp");
        let dir = tmp.path().join("case");
        fs::create_dir_all(&dir).expect("dir");
        st_lines(&dir.join("caught.txt"), 1);
        st_lines(&dir.join("missed.txt"), 0);
        st_lines(&dir.join("timeout.txt"), 0);
        st_lines(&dir.join("unviable.txt"), 0);
        st_json(&dir.join("mutants.json"), 2);
        let (code, out) = verdict_from(&dir, 2, 130);
        assert_eq!(code, 6);
        assert!(out.contains("跑不完整"));
        assert!(out.contains("outcomes.json 不存在"));
    }

    #[test]
    fn resolve_jobs_caps_and_warns_only_for_explicit_overflow() {
        assert_eq!(MAX_JOBS, 4);
        let (jobs, warning) = resolve_jobs("8", true);
        assert_eq!(jobs, "4");
        let warning = warning.expect("向用户发出封顶警告");
        assert!(warning.contains("JOBS=8"));
        assert!(warning.contains("封顶到 4"));
        assert_eq!(resolve_jobs("8", false), ("4".to_string(), None));
        assert_eq!(resolve_jobs("4", true), ("4".to_string(), None));
        assert_eq!(resolve_jobs("2", true), ("2".to_string(), None));
        assert_eq!(resolve_jobs("auto", true), ("auto".to_string(), None));
    }

    #[test]
    fn parse_args_marks_only_explicit_jobs() {
        let args = vec!["-j".to_string(), "8".to_string()];
        let Cli::Run(opts) = parse_args(&args) else {
            panic!("应解析为运行选项");
        };
        assert!(opts.jobs_explicit);
        assert_eq!(opts.jobs, "8");
        let Cli::Run(defaults) = parse_args(&[]) else {
            panic!("空参数应解析为运行选项");
        };
        assert!(!defaults.jobs_explicit);
        assert!(defaults.jobs.parse::<i64>().is_ok_and(|n| n <= MAX_JOBS));
    }

    #[test]
    fn strip_module_arg_removes_prefix_and_suffix() {
        assert_eq!(strip_module_arg("src/cover.rs"), "cover");
        assert_eq!(strip_module_arg("cover.rs"), "cover");
        assert_eq!(strip_module_arg("src/cover"), "cover");
        assert_eq!(
            strip_module_arg("src/bin/check-clean.rs"),
            "bin/check-clean"
        );
    }
}
