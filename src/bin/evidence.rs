//! 验证证据：把「测试数 / 覆盖率」绑定到产生它们的源码，源码一改就自动过期。
//!
//! 借鉴 assay-research 的一个思想：claim 绑定它证明的那份代码的哈希，代码变了
//! claim 自动 stale，不需要谁记得去更新。moonpub 过去把「1274 passed /
//! 86.24%」手抄进 PROGRESS.md，代码改了数字还挂在那儿，回答「现在能不能上线」
//! 只能临时重跑一遍。这里把数字变成机器生成、可校验的证据。
//!
//! 证据文件 evidence.json 提交进仓库，含：
//!   source_hash    某个提交的 src/**/*.rs 清单的 SHA-256。清单取自
//!                  `git ls-tree -r <ref> -- src` 的 blob 行（mode/type/oid/path），
//!                  不含 Cargo.toml，发版只改版本元数据时不该让证据失效。
//!                  注意它不是「源码字节的 SHA-256」：blob oid 已经是 git 的内容
//!                  指纹，对它再取一次 SHA-256 只是为了让同一提交在任何机器上
//!                  都能复算出同一个值。
//!   tests_passed   最近一次全量 nextest 通过的测试数
//!   line_coverage  最近一次 coverage.sh 的行覆盖百分比
//!   recorded_at / commit  什么时候、哪次提交上录的
//!
//! 三道闸（check 子命令，全部机械判定、不靠模型）：
//!   1. 新鲜度：被测 ref 的源码哈希 != 证据哈希 → stale，退出 1。改了代码就得重新 record。
//!      默认被测 ref 是 HEAD，此时工作区里未提交的 src 改动也算 stale（证据只对
//!      提交负责，不对尚未落库的代码负责）；`--at <ref>` 时两侧都从那个 ref 读。
//!   2. 单调性：新证据的测试数 < 历史最高 → 拒绝（除非显式 --approve-test-drop）。
//!      这是「不许悄悄删测试」的机械版，对应 assay 的 monotonicity 检查。
//!   3. 下限：行覆盖 < FLOOR（默认 78，与 coverage.sh 同口径）→ 拒绝。
//!
//! 用法：
//!   ./scripts/evidence.sh check                 # 校验现有证据，只读，不跑测试
//!   ./scripts/evidence.sh check --at <ref>      # 问「那个提交（如 PR head）的源码有没有证据」
//!   ./scripts/evidence.sh record                # 跑全量门禁并写入新证据
//!   ./scripts/evidence.sh record --approve-test-drop "删掉的是过期的 X 测试"
//!   ./scripts/evidence.sh show                  # 打印证据摘要
//!
//! 退出码：0 通过 / 1 证据过期或某闸失败 / 2 用法错
//!        / 3 前置工具缺失，或根本无法确定被测 tree（不在 git 仓库、ref 解不开、
//!          src 树里一个 .rs 都没有）——最后这档是失败关闭：没有可比的东西时，
//!          不许把「两侧都哈希了个空」当成 FRESH。

use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use sha2::{Digest, Sha256};

const EVIDENCE_FILE: &str = "evidence.json";
const DEFAULT_FLOOR: &str = "78";

const HELP: &str = "\
验证证据：把「测试数 / 覆盖率」绑定到产生它们的源码，源码一改就自动过期。

借鉴 assay-research 的一个思想：claim 绑定它证明的那份代码的哈希，代码变了
claim 自动 stale，不需要谁记得去更新。moonpub 过去把「1274 passed /
86.24%」手抄进 PROGRESS.md，代码改了数字还挂在那儿，回答「现在能不能上线」
只能临时重跑一遍。这里把数字变成机器生成、可校验的证据。

证据文件 evidence.json 提交进仓库，含：
  source_hash    某个提交的 src/**/*.rs 清单的 SHA-256。清单取自
                 `git ls-tree -r <ref> -- src` 的 blob 行（mode/type/oid/path），
                 不含 Cargo.toml，发版只改版本元数据时不该让证据失效。
                 注意它不是「源码字节的 SHA-256」：blob oid 已经是 git 的内容
                 指纹，对它再取一次 SHA-256 只是为了让同一提交在任何机器上
                 都能复算出同一个值。
  tests_passed   最近一次全量 nextest 通过的测试数
  line_coverage  最近一次 coverage.sh 的行覆盖百分比
  recorded_at / commit  什么时候、哪次提交上录的

三道闸（check 子命令，全部机械判定、不靠模型）：
  1. 新鲜度：被测 ref 的源码哈希 != 证据哈希 → stale，退出 1。改了代码就得重新 record。
     默认被测 ref 是 HEAD，此时工作区里未提交的 src 改动也算 stale（证据只对
     提交负责，不对尚未落库的代码负责）；`--at <ref>` 时两侧都从那个 ref 读。
  2. 单调性：新证据的测试数 < 历史最高 → 拒绝（除非显式 --approve-test-drop）。
     这是「不许悄悄删测试」的机械版，对应 assay 的 monotonicity 检查。
  3. 下限：行覆盖 < FLOOR（默认 78，与 coverage.sh 同口径）→ 拒绝。

用法：
  ./scripts/evidence.sh check                 # 校验现有证据，只读，不跑测试
  ./scripts/evidence.sh check --at <ref>      # 问「那个提交（如 PR head）的源码有没有证据」
  ./scripts/evidence.sh record                # 跑全量门禁并写入新证据
  ./scripts/evidence.sh record --approve-test-drop \"删掉的是过期的 X 测试\"
  ./scripts/evidence.sh show                  # 打印证据摘要

退出码：0 通过 / 1 证据过期或某闸失败 / 2 用法错
       / 3 前置工具缺失，或根本无法确定被测 tree（不在 git 仓库、ref 解不开、
         src 树里一个 .rs 都没有）——最后这档是失败关闭：没有可比的东西时，
         不许把「两侧都哈希了个空」当成 FRESH。
";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Check,
    Record,
    Show,
}

struct Cli {
    mode: Mode,
    at: String,
    approve_drop: bool,
    drop_reason: String,
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let cli = match parse_args(&args) {
        Ok(cli) => cli,
        Err(code) => std::process::exit(code),
    };
    let root = resolve_root();
    std::process::exit(run_cli(&cli, &root));
}

fn parse_args(args: &[String]) -> Result<Cli, i32> {
    let mut mode: Option<Mode> = None;
    let mut at = String::new();
    let mut approve_drop = false;
    let mut drop_reason = String::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "check" | "record" | "show" => {
                if mode.is_some() {
                    eprintln!("只能给一个子命令");
                    return Err(2);
                }
                mode = Some(match args[i].as_str() {
                    "record" => Mode::Record,
                    "show" => Mode::Show,
                    _ => Mode::Check,
                });
            }
            "--at" => {
                i += 1;
                let Some(value) = args.get(i) else {
                    eprintln!("--at 需要一个 ref（如 PR head 的 sha）");
                    return Err(2);
                };
                if value.is_empty() {
                    eprintln!("--at 需要一个 ref（如 PR head 的 sha）");
                    return Err(2);
                }
                at = value.clone();
            }
            "--approve-test-drop" => {
                i += 1;
                let Some(value) = args.get(i) else {
                    eprintln!("--approve-test-drop 必须写明理由");
                    return Err(2);
                };
                if value.is_empty() {
                    eprintln!("--approve-test-drop 必须写明理由");
                    return Err(2);
                }
                approve_drop = true;
                drop_reason = value.clone();
            }
            "-h" | "--help" => {
                print!("{HELP}");
                return Err(0);
            }
            other => {
                eprintln!("unknown option: {other}");
                return Err(2);
            }
        }
        i += 1;
    }
    Ok(Cli {
        mode: mode.unwrap_or(Mode::Check),
        at,
        approve_drop,
        drop_reason,
    })
}

fn resolve_root() -> PathBuf {
    match env::var_os("MOONPUB_EVIDENCE_ROOT") {
        Some(value) if !value.is_empty() => PathBuf::from(value),
        _ => PathBuf::from(env!("CARGO_MANIFEST_DIR")),
    }
}

fn resolve_floor() -> String {
    match env::var("COVERAGE_FLOOR") {
        Ok(value) if !value.is_empty() => value,
        _ => DEFAULT_FLOOR.to_owned(),
    }
}

fn run_cli(cli: &Cli, root: &Path) -> i32 {
    if !cli.at.is_empty() {
        if cli.mode != Mode::Check {
            eprintln!("--at 只能配 check（record 必须针对脚下这次提交）");
            return 2;
        }
        if !git_commit_exists(root, &cli.at) {
            eprintln!("--at {} 不是一个可解析的提交", cli.at);
            return 2;
        }
    }

    let evidence = if !cli.at.is_empty() {
        match git_show_evidence(root, &cli.at) {
            Some(text) => Some(text),
            None => {
                eprintln!(
                    "FAIL: {} 里没有 {EVIDENCE_FILE}，那个提交的源码没有证据",
                    cli.at
                );
                return 1;
            }
        }
    } else {
        read_evidence_optional(root)
    };

    if cli.mode != Mode::Record && evidence.is_none() {
        eprintln!("没有 {EVIDENCE_FILE}。先跑 ./scripts/evidence.sh record");
        return 1;
    }

    let floor = resolve_floor();
    let text = evidence.as_deref().unwrap_or("");
    match cli.mode {
        Mode::Show => {
            print_show(EVIDENCE_FILE, text);
            0
        }
        Mode::Check => cmd_check(root, &cli.at, text, &floor),
        Mode::Record => cmd_record(root, cli, text, &floor),
    }
}

fn cmd_check(root: &Path, at: &str, evidence: &str, floor: &str) -> i32 {
    if src_dirty(root, at) {
        eprintln!("STALE: 工作区的 src/**.rs 与 HEAD 不匹配，未提交的改动没有任何证据覆盖它。");
        eprintln!("  先提交再 check；只想核对已提交状态用 --at <ref>。");
        return 1;
    }
    let ref_name = if at.is_empty() { "HEAD" } else { at };
    let current = match source_hash(root, ref_name) {
        Ok(hash) => hash,
        Err(message) => {
            eprintln!("{message}");
            return 3;
        }
    };
    let recorded = field(evidence, "source_hash");
    if current != recorded {
        eprintln!("STALE: {ref_name} 的源码已变，证据是针对旧代码的。");
        eprintln!("  当前:   {current}");
        eprintln!("  证据:   {recorded}");
        eprintln!("  跑 ./scripts/evidence.sh record 重录证据。");
        return 1;
    }

    let peak = field(evidence, "peak_tests");
    let passed = field(evidence, "tests_passed");
    let cov = field(evidence, "line_coverage");

    if test_count_dropped(&passed, &peak) {
        eprintln!("FAIL: 测试数从 {peak} 掉到 {passed}，且没有豁免记录。");
        eprintln!("  删测试要用 record --approve-test-drop 写明理由。");
        return 1;
    }
    if below_floor(&cov, floor) {
        eprintln!("FAIL: 行覆盖 {cov}% 低于下限 {floor}%。");
        return 1;
    }

    println!(
        "FRESH: 证据对应 {ref_name} 的源码，{passed} 测试通过，行覆盖 {cov}%（下限 {floor}%）。"
    );
    0
}

fn cmd_record(root: &Path, cli: &Cli, existing_evidence: &str, floor: &str) -> i32 {
    if let Err(code) = check_tools() {
        return code;
    }
    if src_dirty(root, &cli.at) {
        eprintln!("FAIL: 工作区的 src/**.rs 与 HEAD 不匹配，证据只能绑定已提交的源码。");
        eprintln!("  先提交本轮 src 改动再 record（未跟踪的 .rs 不影响，它不进任何提交）。");
        return 1;
    }

    let passed = match run_nextest(root) {
        Ok(value) => value,
        Err(code) => return code,
    };
    let cov = match run_coverage(root) {
        Ok(value) => value,
        Err(code) => return code,
    };

    let old_peak = field(existing_evidence, "peak_tests");
    let peak = match resolve_peak(&old_peak, &passed, cli.approve_drop) {
        Ok(value) => value,
        Err(()) => return 1,
    };
    if below_floor(&cov, floor) {
        eprintln!("FAIL: 行覆盖 {cov}% 低于下限 {floor}%，拒绝写证据。");
        return 1;
    }

    let hash = match source_hash(root, "HEAD") {
        Ok(value) => value,
        Err(message) => {
            eprintln!("{message}");
            return 3;
        }
    };
    let Some(commit) = git_short_head(root) else {
        eprintln!("FAIL: 无法读取 HEAD 提交，拒绝写证据。");
        return 3;
    };
    let now = now_utc_iso();
    let record = EvidenceRecord {
        source_hash: &hash,
        tests_passed: &passed,
        peak_tests: &peak,
        line_coverage: &cov,
        floor,
        recorded_at: &now,
        commit: &commit,
        drop_reason: &cli.drop_reason,
    };
    let content = render_evidence(&record);
    if let Err(error) = write_atomic(root, &content) {
        eprintln!("FAIL: 写入 {EVIDENCE_FILE} 失败: {error}");
        return 1;
    }

    println!("== 3/3 已写入 {EVIDENCE_FILE} ==");
    println!("  源码哈希: {hash}");
    println!("  测试通过: {passed}（峰值 {peak}）");
    println!("  行覆盖:   {cov}%");
    print_show(EVIDENCE_FILE, &content);
    0
}

fn check_tools() -> Result<(), i32> {
    for tool in ["cargo", "cargo-nextest", "git"] {
        if !command_exists(tool) {
            eprintln!("{tool} 缺失");
            return Err(3);
        }
    }
    Ok(())
}

fn command_exists(tool: &str) -> bool {
    let Some(path_var) = env::var_os("PATH") else {
        return false;
    };
    env::split_paths(&path_var).any(|dir| is_executable(&dir.join(tool)))
}

fn is_executable(path: &Path) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

fn combined_output(output: &Output) -> String {
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    let err = String::from_utf8_lossy(&output.stderr);
    if !text.is_empty() && !err.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(&err);
    text
}

fn tail_lines(text: &str, count: usize) -> Vec<&str> {
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.len().saturating_sub(count);
    lines[start..].to_vec()
}

fn print_tail(text: &str, count: usize) {
    for line in tail_lines(text, count) {
        println!("{line}");
    }
}

fn run_nextest(root: &Path) -> Result<String, i32> {
    println!("== 1/3 全量测试 ==");
    let output = Command::new("cargo")
        .args(["nextest", "run", "--all-features"])
        .current_dir(root)
        .output();
    let text = match output {
        Ok(out) => {
            let combined = combined_output(&out);
            if !out.status.success() {
                print_tail(&combined, 40);
                eprintln!("FAIL: 全量测试没通过，拒绝写证据（上面是 nextest 的结尾输出）。");
                return Err(1);
            }
            combined
        }
        Err(error) => {
            eprintln!("{error}");
            eprintln!("FAIL: 全量测试没通过，拒绝写证据（上面是 nextest 的结尾输出）。");
            return Err(1);
        }
    };
    print_tail(&text, 4);
    let Some(passed) = parse_last_passed(&text) else {
        eprintln!("无法从 nextest 输出解析通过数，拒绝写证据。");
        return Err(3);
    };
    Ok(passed)
}

fn run_coverage(root: &Path) -> Result<String, i32> {
    println!("== 2/3 覆盖率 ==");
    let output = Command::new("./scripts/coverage.sh")
        .current_dir(root)
        .output();
    match output {
        Ok(out) if out.status.success() => {}
        Ok(out) => {
            let combined = combined_output(&out);
            print_tail(&combined, 40);
            eprintln!("FAIL: 覆盖率脚本没跑成，拒绝写证据（上面是它的结尾输出）。");
            return Err(1);
        }
        Err(error) => {
            println!("{error}");
            eprintln!("FAIL: 覆盖率脚本没跑成，拒绝写证据（上面是它的结尾输出）。");
            return Err(1);
        }
    }
    report_coverage(root)
}

fn report_coverage(root: &Path) -> Result<String, i32> {
    let text = Command::new("./scripts/coverage.sh")
        .arg("--report")
        .current_dir(root)
        .output()
        .map(|out| combined_output(&out))
        .unwrap_or_default();
    match parse_total_coverage(&text) {
        Some(cov) if !cov.is_empty() => Ok(cov),
        _ => {
            eprintln!("无法从覆盖率报告解析 Total 行，拒绝写证据。");
            Err(3)
        }
    }
}

fn resolve_peak(old_peak: &str, passed: &str, approve_drop: bool) -> Result<String, ()> {
    let (Some(old_value), Some(new_value)) = (parse_int(old_peak), parse_int(passed)) else {
        return Ok(passed.to_owned());
    };
    if old_value <= new_value {
        return Ok(passed.to_owned());
    }
    if !approve_drop {
        eprintln!("FAIL: 测试数从 {old_peak} 掉到 {passed}。");
        eprintln!("  若确属清理过期测试，用 --approve-test-drop 写明理由重跑。");
        return Err(());
    }
    Ok(old_peak.to_owned())
}

struct EvidenceRecord<'a> {
    source_hash: &'a str,
    tests_passed: &'a str,
    peak_tests: &'a str,
    line_coverage: &'a str,
    floor: &'a str,
    recorded_at: &'a str,
    commit: &'a str,
    drop_reason: &'a str,
}

fn render_evidence(record: &EvidenceRecord<'_>) -> String {
    let EvidenceRecord {
        source_hash: hash,
        tests_passed: passed,
        peak_tests: peak,
        line_coverage: cov,
        floor,
        recorded_at: now,
        commit,
        drop_reason,
    } = record;
    format!(
        r#"{{
  "schema": 1,
  "source_hash": "{hash}",
  "tests_passed": {passed},
  "peak_tests": {peak},
  "line_coverage": {cov},
  "floor": {floor},
  "recorded_at": "{now}",
  "commit": "{commit}",
  "drop_reason": "{drop_reason}"
}}
"#
    )
}

fn write_atomic(root: &Path, content: &str) -> io::Result<()> {
    let target = root.join(EVIDENCE_FILE);
    let tmp = root.join(format!("{EVIDENCE_FILE}.tmp.{}", std::process::id()));
    fs::write(&tmp, content)?;
    if let Err(error) = fs::rename(&tmp, &target) {
        let _ = fs::remove_file(&tmp);
        return Err(error);
    }
    Ok(())
}

fn print_show(display: &str, evidence: &str) {
    println!("证据记录：{display}");
    println!("  源码哈希:   {}", field(evidence, "source_hash"));
    println!("  测试通过:   {}", field(evidence, "tests_passed"));
    println!("  行覆盖:     {}%", field(evidence, "line_coverage"));
    println!("  历史峰值:   {}", field(evidence, "peak_tests"));
    println!("  提交:       {}", field(evidence, "commit"));
    println!("  录制时间:   {}", field(evidence, "recorded_at"));
    let reason = field(evidence, "drop_reason");
    if !reason.is_empty() {
        println!("  降测试豁免: {reason}");
    }
}

fn read_evidence_optional(root: &Path) -> Option<String> {
    let path = root.join(EVIDENCE_FILE);
    if !path.is_file() {
        return None;
    }
    Some(fs::read_to_string(&path).unwrap_or_default())
}

fn run_git(root: &Path, args: &[&str]) -> Option<Output> {
    let output = Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .ok()?;
    if output.status.success() {
        Some(output)
    } else {
        None
    }
}

fn git_commit_exists(root: &Path, at: &str) -> bool {
    let spec = format!("{at}^{{commit}}");
    run_git(root, &["cat-file", "-e", &spec]).is_some()
}

fn git_show_evidence(root: &Path, at: &str) -> Option<String> {
    let spec = format!("{at}:{EVIDENCE_FILE}");
    run_git(root, &["show", &spec]).map(|out| String::from_utf8_lossy(&out.stdout).into_owned())
}

fn git_short_head(root: &Path) -> Option<String> {
    run_git(root, &["rev-parse", "--short", "HEAD"])
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

fn src_dirty(root: &Path, at: &str) -> bool {
    if !at.is_empty() {
        return false;
    }
    match Command::new("git")
        .args(["diff", "--quiet", "HEAD", "--", "src"])
        .current_dir(root)
        .output()
    {
        Ok(out) => !out.status.success(),
        Err(_) => true,
    }
}

fn source_hash(root: &Path, ref_name: &str) -> Result<String, String> {
    let output = Command::new("git")
        .args(["ls-tree", "-r", ref_name, "--", "src"])
        .current_dir(root)
        .output();
    let output = match output {
        Ok(out) if out.status.success() => out,
        _ => {
            return Err(format!(
                "无法读取 {ref_name} 的 src 树（不在 git 仓库里，或该 ref 解不开）"
            ));
        }
    };
    let listing = String::from_utf8_lossy(&output.stdout);
    let rows: Vec<&str> = listing
        .lines()
        .filter(|line| is_rs_blob_row(line))
        .collect();
    hash_rows(rows)
        .ok_or_else(|| format!("{ref_name} 的 src 树里没找到任何 .rs 文件，无法据此判定新鲜度"))
}

fn is_rs_blob_row(line: &str) -> bool {
    let fields: Vec<&str> = line.split_whitespace().collect();
    fields.len() >= 4 && fields[1] == "blob" && fields[3].ends_with(".rs")
}

fn hash_rows(mut rows: Vec<&str>) -> Option<String> {
    if rows.is_empty() {
        return None;
    }
    rows.sort();
    let mut payload = rows.join("\n");
    payload.push('\n');
    Some(sha256_hex(payload.as_bytes()))
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

fn field(evidence: &str, key: &str) -> String {
    let needle = format!("\"{key}\"");
    let mut search_from = 0;
    while let Some(relative) = evidence[search_from..].find(&needle) {
        let after_key = search_from + relative + needle.len();
        if let Some(value) = parse_after_key(&evidence[after_key..]) {
            return value.chars().filter(|ch| *ch != '"').collect();
        }
        search_from = after_key;
    }
    String::new()
}

fn parse_after_key(rest: &str) -> Option<String> {
    let bytes = rest.as_bytes();
    let mut i = skip_spaces(bytes, 0);
    if bytes.get(i) != Some(&b':') {
        return None;
    }
    i = skip_spaces(bytes, i + 1);
    if bytes.get(i) == Some(&b'"') {
        i += 1;
    }
    let start = i;
    while i < bytes.len() {
        let byte = bytes[i];
        if byte == b'"' || byte == b',' || byte == b'}' || byte == b'\n' {
            break;
        }
        i += 1;
    }
    Some(rest[start..i].trim_end_matches('\r').to_owned())
}

fn skip_spaces(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() && (bytes[i] == b' ' || bytes[i] == b'\t') {
        i += 1;
    }
    i
}

fn parse_last_passed(output: &str) -> Option<String> {
    let bytes = output.as_bytes();
    let mut best: Option<String> = None;
    let mut i = 0;
    while i < bytes.len() {
        if !bytes[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if output[i..].starts_with(" passed") {
            best = Some(output[start..i].to_owned());
        }
    }
    best
}

fn parse_total_coverage(output: &str) -> Option<String> {
    for line in output.lines() {
        let Some(rest) = line.strip_prefix("TOTAL") else {
            continue;
        };
        if !rest.starts_with([' ', '\t']) {
            continue;
        }
        let fields: Vec<&str> = line.split_whitespace().collect();
        let Some(field) = fields.get(9) else {
            continue;
        };
        let value: String = field.chars().filter(|ch| *ch != '%').collect();
        if !value.is_empty() {
            return Some(value);
        }
    }
    None
}

fn parse_int(value: &str) -> Option<i64> {
    value.trim().parse::<i64>().ok()
}

fn parse_f64(value: &str) -> Option<f64> {
    value.trim().parse::<f64>().ok()
}

fn test_count_dropped(passed: &str, peak: &str) -> bool {
    if passed.is_empty() || peak.is_empty() {
        return false;
    }
    let (Some(passed), Some(peak)) = (parse_int(passed), parse_int(peak)) else {
        return false;
    };
    passed < peak
}

fn below_floor(cov: &str, floor: &str) -> bool {
    if cov.is_empty() {
        return false;
    }
    let (Some(cov), Some(floor)) = (parse_f64(cov), parse_f64(floor)) else {
        return false;
    };
    cov < floor
}

fn now_utc_iso() -> String {
    let time = unsafe { libc::time(std::ptr::null_mut()) };
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    #[cfg(not(windows))]
    let ok = !unsafe { libc::gmtime_r(&time, &mut tm) }.is_null();
    #[cfg(windows)]
    let ok = unsafe { libc::gmtime_s(&mut tm, &time) } == 0;
    if !ok {
        return "1970-01-01T00:00:00Z".to_owned();
    }
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min,
        tm.tm_sec
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn field_reads_strings_with_colons_and_numbers() {
        let evidence = "{\n  \"source_hash\": \"abc123\",\n  \"tests_passed\": 3518,\n  \"line_coverage\": 83.11,\n  \"recorded_at\": \"2026-12-08T00:00:00Z\",\n  \"drop_reason\": \"\"\n}";
        assert_eq!(field(evidence, "source_hash"), "abc123");
        assert_eq!(field(evidence, "tests_passed"), "3518");
        assert_eq!(field(evidence, "line_coverage"), "83.11");
        assert_eq!(field(evidence, "recorded_at"), "2026-12-08T00:00:00Z");
        assert_eq!(field(evidence, "drop_reason"), "");
        assert_eq!(field(evidence, "missing"), "");
    }

    #[test]
    fn field_ignores_keys_not_followed_by_colon() {
        let evidence = "\"notes\": \"drop_reason\" and then \"drop_reason\": \"cleanup\"";
        assert_eq!(field(evidence, "drop_reason"), "cleanup");
    }

    #[test]
    fn rs_blob_row_filter_matches_git_ls_tree() {
        assert!(is_rs_blob_row("100644 blob 0123456789abcdef\t src/lib.rs"));
        assert!(!is_rs_blob_row("040000 tree 0123456789abcdef\t src/bin"));
        assert!(!is_rs_blob_row(
            "100644 blob 0123456789abcdef\t src/notes.md"
        ));
        assert!(!is_rs_blob_row("100644 blob only-three"));
    }

    #[test]
    fn hash_rows_sorts_and_appends_trailing_newline() {
        let a = hash_rows(vec!["b row", "a row"]).expect("rows");
        let b = hash_rows(vec!["a row", "b row"]).expect("rows");
        assert_eq!(a, b);
        assert_eq!(
            hash_rows(Vec::new()),
            None,
            "empty row set must fail closed, not hash empty input"
        );
        let payload_hash = sha256_hex(b"a row\nb row\n");
        assert_eq!(a, payload_hash);
    }

    #[test]
    fn sha256_known_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn parse_last_passed_takes_the_last_summary_number() {
        let out = "Summary [ 22.7s] 1280 tests run: 1280 passed, 0 failed\n";
        assert_eq!(parse_last_passed(out).as_deref(), Some("1280"));
        let multi = "100 passed\n200 passed\n";
        assert_eq!(parse_last_passed(multi).as_deref(), Some("200"));
        assert_eq!(parse_last_passed("no summary here\n"), None);
        assert_eq!(parse_last_passed("12 passed"), Some("12".to_owned()));
    }

    #[test]
    fn parse_total_coverage_reads_field_ten_and_strips_percent() {
        let report = "Filename Regions Missed Regions Cover Functions Missed Functions Executed Lines Missed Lines Cover Branches Missed Branches Cover\n\
TOTAL 98.00 1.00 97.00 88.00 2.00 87.00 77.00 3.00 96.25 0.00 0.00 100.00\n";
        assert_eq!(parse_total_coverage(report).as_deref(), Some("96.25"));
        assert_eq!(
            parse_total_coverage(
                "TOTAL 98.00 1.00 97.00 88.00 2.00 87.00 77.00 3.00 85.50% 0.00 0.00 100.00\n"
            )
            .as_deref(),
            Some("85.50")
        );
        assert_eq!(parse_total_coverage("TOTALED 1 2 3 4 5 6 7 8 9\n"), None);
        assert_eq!(parse_total_coverage("no total line\n"), None);
    }

    #[test]
    fn gates_compare_numeric_values() {
        assert!(test_count_dropped("80", "100"));
        assert!(!test_count_dropped("100", "100"));
        assert!(!test_count_dropped("", "100"));
        assert!(below_floor("70.0", "78"));
        assert!(!below_floor("78", "78"));
        assert!(!below_floor("", "78"));
    }

    #[test]
    fn resolve_peak_requires_allowance_for_drops() {
        assert_eq!(resolve_peak("100", "100", false), Ok("100".to_owned()));
        assert_eq!(resolve_peak("100", "120", false), Ok("120".to_owned()));
        assert_eq!(resolve_peak("100", "80", true), Ok("100".to_owned()));
        assert!(resolve_peak("100", "80", false).is_err());
    }

    #[test]
    fn render_evidence_is_valid_json_with_expected_fields() {
        let record = EvidenceRecord {
            source_hash: "hash",
            tests_passed: "100",
            peak_tests: "100",
            line_coverage: "90.5",
            floor: "78",
            recorded_at: "2026-12-08T00:00:00Z",
            commit: "abc1234",
            drop_reason: "",
        };
        let text = render_evidence(&record);
        let value: serde_json::Value = serde_json::from_str(&text).expect("valid JSON");
        assert_eq!(value["schema"], 1);
        assert_eq!(value["source_hash"], "hash");
        assert_eq!(value["tests_passed"], 100);
        assert_eq!(value["peak_tests"], 100);
        assert_eq!(value["line_coverage"], 90.5);
        assert_eq!(value["floor"], 78);
        assert_eq!(value["recorded_at"], "2026-12-08T00:00:00Z");
        assert_eq!(value["commit"], "abc1234");
        assert_eq!(value["drop_reason"], "");
        assert!(text.ends_with("}\n"));
    }

    #[test]
    fn tail_lines_returns_the_last_n_lines() {
        let text = "1\n2\n3\n4\n5\n";
        assert_eq!(tail_lines(text, 2), vec!["4", "5"]);
        assert_eq!(tail_lines(text, 40), vec!["1", "2", "3", "4", "5"]);
        assert!(tail_lines("", 40).is_empty());
    }

    #[test]
    fn now_utc_iso_has_expected_shape() {
        let stamp = now_utc_iso();
        assert_eq!(stamp.len(), 20);
        assert!(stamp.ends_with('Z'));
        assert_eq!(&stamp[4..5], "-");
        assert_eq!(&stamp[7..8], "-");
        assert_eq!(&stamp[10..11], "T");
        assert_eq!(&stamp[13..14], ":");
        assert_eq!(&stamp[16..17], ":");
        let year: i32 = stamp[0..4].parse().expect("year");
        assert!(year >= 2020);
    }
}
