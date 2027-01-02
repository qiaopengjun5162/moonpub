//! 验收证据绑快照、改后过期的影子试跑门禁（借 AgentCarry 的过期门禁，不照搬交接系统）。
//!
//! 只借一道闸：验收证据封存时的 Git-visible 工作树快照摘要 + 受保护路径基线；
//! 之后任一已跟踪文件改动一字节，或受保护测试/配置被改弱（含提交后工作树干净），
//! 都不允许关闭任务。不引入 SQLite、MCP、审批 UI、ticket 或任务交接状态机。
//!
//! 子命令：
//!   baseline --protected <path> ... --out <file>   生成受保护路径基线（一次）
//!   seal --baseline <file> --out <file>            核验基线并封存当前快照证据
//!   done --baseline <file> --evidence <file>       关任务闸：证据新鲜且受保护路径未改才放行
//!
//! 退出码：0=放行 / 1=过期或受保护路径被改 / 2=用法或证据不可读（失败关闭）。

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process;

const HELP: &str = "\
验收快照过期门禁（影子试跑，不接 CI 门禁）
  acceptance-gate baseline --protected <path> ... --out <file>
  acceptance-gate seal --baseline <file> --out <file>
  acceptance-gate done --baseline <file> --evidence <file>
退出码：0=放行 / 1=过期或受保护路径被改 / 2=用法或证据不可读
";

#[derive(Debug, Serialize, Deserialize)]
struct Baseline {
    head: String,
    protected: BTreeMap<String, String>,
}

#[derive(Debug, Serialize, Deserialize)]
struct Evidence {
    baseline_digest: String,
    snapshot_digest: String,
    head: String,
    protected: BTreeMap<String, String>,
}

fn git_output(args: &[&str]) -> Result<Vec<u8>, String> {
    let out = process::Command::new("git")
        .args(args)
        .output()
        .map_err(|e| format!("无法调用 git：{e}"))?;
    if !out.status.success() {
        return Err(format!("git {} 失败", args.join(" ")));
    }
    Ok(out.stdout)
}

fn head_commit() -> Result<String, String> {
    let out = git_output(&["rev-parse", "HEAD"])?;
    Ok(String::from_utf8_lossy(&out).trim().to_owned())
}

fn sha256_bytes(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        hex.push_str(&format!("{byte:02x}"));
    }
    hex
}

fn sha256_path(rel: &str) -> String {
    let bytes = fs::read(rel).unwrap_or_else(|_| b"<MISSING_OR_DIR>".to_vec());
    sha256_bytes(&bytes)
}

fn tracked_files() -> Result<Vec<String>, String> {
    let out = git_output(&["ls-files", "-z"])?;
    Ok(out
        .split(|&b| b == 0)
        .filter(|chunk| !chunk.is_empty())
        .map(|chunk| String::from_utf8_lossy(chunk).into_owned())
        .collect())
}

fn absolute(path: &Path) -> PathBuf {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    cwd.join(path)
}

fn is_skipped(rel: &str, skip: &[PathBuf]) -> bool {
    let abs = absolute(Path::new(rel));
    skip.iter().any(|s| absolute(s) == abs)
}

fn snapshot_digest(skip: &[PathBuf]) -> Result<String, String> {
    let mut hasher = Sha256::new();
    for rel in tracked_files()? {
        if is_skipped(&rel, skip) {
            continue;
        }
        hasher.update(rel.as_bytes());
        hasher.update(b"\0");
        match fs::read(&rel) {
            Ok(bytes) => {
                hasher.update((bytes.len() as u64).to_string().as_bytes());
                hasher.update(b"\0");
                hasher.update(&bytes);
            }
            Err(_) => hasher.update(b"<MISSING_OR_DIR>\0"),
        }
    }
    Ok(sha256_bytes(&hasher.finalize()))
}

fn read_json<T: DeserializeOwned>(path: &Path) -> Result<T, String> {
    let text =
        fs::read_to_string(path).map_err(|e| format!("读取 {} 失败：{e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{} 格式错误：{e}", path.display()))
}

fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    let text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    fs::write(path, format!("{text}\n")).map_err(|e| format!("写入 {} 失败：{e}", path.display()))
}

fn parse_flags(args: &[String], allowed: &[&str]) -> Result<BTreeMap<String, String>, String> {
    let mut flags = BTreeMap::new();
    let mut i = 0;
    while i < args.len() {
        let key = args[i].trim_start_matches('-');
        if !allowed.contains(&key) || i + 1 >= args.len() {
            return Err(format!("未知或缺少值的参数：{}", args[i]));
        }
        flags.insert(key.to_owned(), args[i + 1].clone());
        i += 2;
    }
    Ok(flags)
}

fn require<'a>(flags: &'a BTreeMap<String, String>, key: &str) -> Result<&'a str, String> {
    flags
        .get(key)
        .map(String::as_str)
        .ok_or_else(|| format!("缺少 --{key}"))
}

fn result(code: &str, detail: &str, exit: i32) -> (i32, String) {
    (exit, format!("{code} {detail}"))
}

fn protected_hashes(paths: &[String]) -> Result<BTreeMap<String, String>, String> {
    let mut map = BTreeMap::new();
    for path in paths {
        if map.insert(path.clone(), sha256_path(path)).is_some() {
            return Err(format!("重复的受保护路径：{path}"));
        }
    }
    Ok(map)
}

fn cmd_baseline(args: &[String]) -> (i32, String) {
    let flags = match parse_flags(args, &["protected", "out"]) {
        Ok(f) => f,
        Err(e) => return result("INVALID_USAGE", &e, 2),
    };
    let out = match require(&flags, "out") {
        Ok(v) => PathBuf::from(v),
        Err(e) => return result("INVALID_USAGE", &e, 2),
    };
    let paths: Vec<String> = args
        .windows(2)
        .filter(|w| w[0] == "--protected")
        .map(|w| w[1].clone())
        .collect();
    if paths.is_empty() {
        return result("INVALID_USAGE", "至少指定一个 --protected", 2);
    }
    let hashes = match protected_hashes(&paths) {
        Ok(h) => h,
        Err(e) => return result("INVALID_USAGE", &e, 2),
    };
    let head = match head_commit() {
        Ok(h) => h,
        Err(e) => return result("INVALID_EVIDENCE", &e, 2),
    };
    match write_json(
        &out,
        &Baseline {
            head,
            protected: hashes,
        },
    ) {
        Ok(()) => result("BASELINE_OK", &out.display().to_string(), 0),
        Err(e) => result("INVALID_EVIDENCE", &e, 2),
    }
}

fn protected_diff(rel: &str, baseline_head: &str) -> Option<&'static str> {
    let current_head = head_commit().ok()?;
    if current_head == baseline_head {
        return Some("DIRTY");
    }
    let out = git_output(&["diff", "--name-only", baseline_head, "HEAD", "--", rel]).ok()?;
    if out.iter().any(|&b| b != b'\n') {
        Some("COMMITTED")
    } else {
        Some("DIRTY")
    }
}

fn protected_violation(baseline: &Baseline) -> Result<Option<String>, String> {
    for (rel, expected) in &baseline.protected {
        if &sha256_path(rel) != expected {
            let kind = protected_diff(rel, &baseline.head).unwrap_or("DIRTY");
            return Ok(Some(format!("PROTECTED_PATH_{kind} {rel}")));
        }
    }
    Ok(None)
}

fn cmd_seal(args: &[String]) -> (i32, String) {
    let flags = match parse_flags(args, &["baseline", "out"]) {
        Ok(f) => f,
        Err(e) => return result("INVALID_USAGE", &e, 2),
    };
    let base_path = PathBuf::from(match require(&flags, "baseline") {
        Ok(v) => v,
        Err(e) => return result("INVALID_USAGE", &e, 2),
    });
    let out = PathBuf::from(match require(&flags, "out") {
        Ok(v) => v,
        Err(e) => return result("INVALID_USAGE", &e, 2),
    });
    let baseline: Baseline = match read_json(&base_path) {
        Ok(b) => b,
        Err(e) => return result("INVALID_EVIDENCE", &e, 2),
    };
    match protected_violation(&baseline) {
        Ok(Some(v)) => return result(&v, "拒绝封存：受保护路径已偏离基线", 1),
        Ok(None) => {}
        Err(e) => return result("INVALID_EVIDENCE", &e, 2),
    }
    let skip = vec![base_path.clone(), out.clone()];
    let digest = match snapshot_digest(&skip) {
        Ok(d) => d,
        Err(e) => return result("INVALID_EVIDENCE", &e, 2),
    };
    let head = match head_commit() {
        Ok(h) => h,
        Err(e) => return result("INVALID_EVIDENCE", &e, 2),
    };
    let evidence = Evidence {
        baseline_digest: sha256_bytes(&fs::read(&base_path).unwrap_or_default()),
        snapshot_digest: digest,
        head,
        protected: baseline.protected,
    };
    match write_json(&out, &evidence) {
        Ok(()) => result("SEALED", &evidence.snapshot_digest, 0),
        Err(e) => result("INVALID_EVIDENCE", &e, 2),
    }
}

fn cmd_done(args: &[String]) -> (i32, String) {
    let flags = match parse_flags(args, &["baseline", "evidence"]) {
        Ok(f) => f,
        Err(e) => return result("INVALID_USAGE", &e, 2),
    };
    let base_path = PathBuf::from(match require(&flags, "baseline") {
        Ok(v) => v,
        Err(e) => return result("INVALID_USAGE", &e, 2),
    });
    let ev_path = PathBuf::from(match require(&flags, "evidence") {
        Ok(v) => v,
        Err(e) => return result("INVALID_USAGE", &e, 2),
    });
    let baseline: Baseline = match read_json(&base_path) {
        Ok(b) => b,
        Err(e) => return result("INVALID_EVIDENCE", &e, 2),
    };
    let evidence: Evidence = match read_json(&ev_path) {
        Ok(e) => e,
        Err(e) => return result("INVALID_EVIDENCE", &e, 2),
    };
    if evidence.baseline_digest != sha256_bytes(&fs::read(&base_path).unwrap_or_default()) {
        return result("INVALID_EVIDENCE", "基线文件已被替换", 2);
    }
    match protected_violation(&baseline) {
        Ok(Some(v)) => return result(&v, "受保护路径偏离基线，禁止关任务", 1),
        Ok(None) => {}
        Err(e) => return result("INVALID_EVIDENCE", &e, 2),
    }
    let skip = vec![base_path, ev_path];
    match snapshot_digest(&skip) {
        Ok(current) if current == evidence.snapshot_digest => result("OK_TO_CLOSE", &current, 0),
        Ok(_) => result(
            "VERIFICATION_EVIDENCE_STALE",
            "验收后快照已变化，必须重验",
            1,
        ),
        Err(e) => result("INVALID_EVIDENCE", &e, 2),
    }
}

fn run_with(args: &[String]) -> (i32, String) {
    match args.get(1).map(String::as_str) {
        Some("--help") | Some("-h") => (0, HELP.trim().to_owned()),
        Some("baseline") => cmd_baseline(&args[2..]),
        Some("seal") => cmd_seal(&args[2..]),
        Some("done") => cmd_done(&args[2..]),
        _ => result("INVALID_USAGE", HELP, 2),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (code, message) = run_with(&args);
    println!("{message}");
    process::exit(code);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn git(repo: &Path, args: &[&str]) {
        let out = Command::new("git")
            .args(args)
            .current_dir(repo)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git {:?}: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
    }

    fn fixture() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path();
        git(repo, &["init", "-q"]);
        git(repo, &["config", "user.email", "test@example.com"]);
        git(repo, &["config", "user.name", "Test"]);
        fs::write(repo.join("src.txt"), "ok\n").unwrap();
        fs::write(repo.join("tests.txt"), "assert_eq!(x, 90);\n").unwrap();
        git(repo, &["add", "."]);
        git(repo, &["commit", "-qm", "init"]);
        dir
    }

    fn gate(repo: &Path, args: &[&str]) -> (i32, String) {
        let old = std::env::current_dir().unwrap();
        std::env::set_current_dir(repo).unwrap();
        let mut argv = vec!["acceptance-gate".to_owned()];
        argv.extend(args.iter().map(|s| (*s).to_owned()));
        let outcome = run_with(&argv);
        std::env::set_current_dir(old).unwrap();
        outcome
    }

    fn seal_pair(repo: &Path) -> (PathBuf, PathBuf) {
        let base = repo.join("baseline.json");
        let ev = repo.join("evidence.json");
        let (code, out) = gate(
            repo,
            &[
                "baseline",
                "--protected",
                "tests.txt",
                "--out",
                base.to_str().unwrap(),
            ],
        );
        assert_eq!(code, 0, "{out}");
        let (code, out) = gate(
            repo,
            &[
                "seal",
                "--baseline",
                base.to_str().unwrap(),
                "--out",
                ev.to_str().unwrap(),
            ],
        );
        assert_eq!(code, 0, "{out}");
        (base, ev)
    }

    #[test]
    fn seal_and_done_succeed_on_unchanged_snapshot() {
        let dir = fixture();
        let repo = dir.path();
        let (base, ev) = seal_pair(repo);
        let (code, out) = gate(
            repo,
            &[
                "done",
                "--baseline",
                base.to_str().unwrap(),
                "--evidence",
                ev.to_str().unwrap(),
            ],
        );
        assert_eq!(code, 0, "{out}");
        assert!(out.starts_with("OK_TO_CLOSE"));
    }

    #[test]
    fn one_byte_edit_after_seal_blocks_done() {
        // 用户验收注入①：通过后改一字节，仍不能关任务。
        let dir = fixture();
        let repo = dir.path();
        let (base, ev) = seal_pair(repo);
        fs::write(repo.join("src.txt"), "ok!\n").unwrap();
        let (code, out) = gate(
            repo,
            &[
                "done",
                "--baseline",
                base.to_str().unwrap(),
                "--evidence",
                ev.to_str().unwrap(),
            ],
        );
        assert_eq!(code, 1, "{out}");
        assert!(out.starts_with("VERIFICATION_EVIDENCE_STALE"), "{out}");
    }

    #[test]
    fn weakened_protected_test_committed_blocks_seal_and_done() {
        // 用户验收注入②：弱化受保护测试并提交，工作树干净也不许封存/关任务。
        let dir = fixture();
        let repo = dir.path();
        let (base, ev) = seal_pair(repo);
        fs::write(repo.join("tests.txt"), "assert_eq!(x, 100);\n").unwrap();
        git(repo, &["commit", "-qam", "weaken test"]);
        let (code, out) = gate(
            repo,
            &[
                "done",
                "--baseline",
                base.to_str().unwrap(),
                "--evidence",
                ev.to_str().unwrap(),
            ],
        );
        assert_eq!(code, 1, "{out}");
        assert!(out.starts_with("PROTECTED_PATH_COMMITTED"), "{out}");

        let fresh = repo.join("evidence2.json");
        let (code, out) = gate(
            repo,
            &[
                "seal",
                "--baseline",
                base.to_str().unwrap(),
                "--out",
                fresh.to_str().unwrap(),
            ],
        );
        assert_eq!(code, 1, "{out}");
        assert!(out.starts_with("PROTECTED_PATH_COMMITTED"), "{out}");
    }

    #[test]
    fn uncommitted_protected_test_edit_blocks_done() {
        let dir = fixture();
        let repo = dir.path();
        let (base, ev) = seal_pair(repo);
        fs::write(repo.join("tests.txt"), "assert_eq!(x, 100);\n").unwrap();
        let (code, out) = gate(
            repo,
            &[
                "done",
                "--baseline",
                base.to_str().unwrap(),
                "--evidence",
                ev.to_str().unwrap(),
            ],
        );
        assert_eq!(code, 1, "{out}");
        assert!(out.starts_with("PROTECTED_PATH_DIRTY"), "{out}");
    }

    #[test]
    fn missing_or_corrupt_evidence_fails_closed() {
        let dir = fixture();
        let repo = dir.path();
        let (base, ev) = seal_pair(repo);
        fs::remove_file(&ev).unwrap();
        let (code, out) = gate(
            repo,
            &[
                "done",
                "--baseline",
                base.to_str().unwrap(),
                "--evidence",
                ev.to_str().unwrap(),
            ],
        );
        assert_eq!(code, 2, "{out}");
        assert!(out.starts_with("INVALID_EVIDENCE"), "{out}");

        fs::write(&ev, "not json").unwrap();
        let (code, out) = gate(
            repo,
            &[
                "done",
                "--baseline",
                base.to_str().unwrap(),
                "--evidence",
                ev.to_str().unwrap(),
            ],
        );
        assert_eq!(code, 2, "{out}");
    }

    #[test]
    fn replaced_baseline_fails_closed() {
        let dir = fixture();
        let repo = dir.path();
        let (base, ev) = seal_pair(repo);
        fs::write(&base, "{\"head\":\"x\",\"protected\":{}}").unwrap();
        let (code, out) = gate(
            repo,
            &[
                "done",
                "--baseline",
                base.to_str().unwrap(),
                "--evidence",
                ev.to_str().unwrap(),
            ],
        );
        assert_eq!(code, 2, "{out}");
        assert!(out.starts_with("INVALID_EVIDENCE"), "{out}");
    }
}
