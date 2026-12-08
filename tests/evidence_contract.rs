//! 验证证据契约：evidence.json 必须结构完整、数值自洽，并且脚本的三道闸
//! （新鲜度 / 单调性 / 覆盖率下限）真的会拦。
//!
//! 借鉴 assay-research 的核心思想：证据不是一句「测试通过了」的口头声明，
//! 而是绑定在源码哈希上的 claim。代码一改，旧证据自动 stale；测试数下降
//! 必须显式豁免。这里在进程边界上钉住这份契约，防止脚本被改坏后没人发现。

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn run(args: &[&str]) -> Output {
    Command::new("bash")
        .arg(root().join("scripts/evidence.sh"))
        .args(args)
        .current_dir(root())
        .output()
        .expect("run evidence.sh")
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// 脚本把失败写 stderr、成功写 stdout，断言要看两边合起来。
fn combined(output: &Output) -> String {
    format!(
        "{}{}",
        stdout(output),
        String::from_utf8_lossy(&output.stderr)
    )
}

/// 在一个临时目录里搭最小证据场景，避免碰仓库里的真实 evidence.json。
struct Sandbox {
    dir: PathBuf,
}

impl Sandbox {
    fn new(name: &str, tests_passed: u64, peak_tests: u64, coverage: f64) -> Self {
        let dir =
            std::env::temp_dir().join(format!("moonpub-evidence-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("src")).expect("create src");
        fs::write(dir.join("src/lib.rs"), "pub fn probe() {}\n").expect("write source");
        fs::write(
            dir.join("evidence.json"),
            format!(
                r#"{{
  "schema": 1,
  "source_hash": "__PLACEHOLDER__",
  "tests_passed": {tests_passed},
  "peak_tests": {peak_tests},
  "line_coverage": {coverage},
  "floor": 78,
  "recorded_at": "2026-12-08T00:00:00Z",
  "commit": "test",
  "drop_reason": ""
}}
"#
            ),
        )
        .expect("write evidence");
        let sandbox = Self { dir };
        // 把 source_hash 换成真实哈希，让证据处于 fresh 状态。
        let hash = sandbox.hash();
        let path = sandbox.dir.join("evidence.json");
        let text = fs::read_to_string(&path)
            .expect("read evidence")
            .replace("__PLACEHOLDER__", &hash);
        fs::write(path, text).expect("write evidence");
        sandbox
    }

    fn hash(&self) -> String {
        // 与 scripts/evidence.sh::source_hash 同一算法：先对每个源码文件求
        // SHA-256，再对这些摘要求一次 SHA-256。sandbox 只有一个源码文件。
        let digests = Command::new("shasum")
            .args(["-a", "256", "src/lib.rs"])
            .current_dir(&self.dir)
            .output()
            .expect("shasum")
            .stdout;
        use std::io::Write;
        let mut child = Command::new("shasum")
            .arg("-a")
            .arg("256")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .expect("spawn shasum");
        child
            .stdin
            .take()
            .expect("stdin")
            .write_all(&digests)
            .expect("write digests");
        let out = child.wait_with_output().expect("wait shasum");
        String::from_utf8_lossy(&out.stdout)
            .split_whitespace()
            .next()
            .expect("hash")
            .to_owned()
    }

    fn check(&self) -> Output {
        Command::new("bash")
            .arg(root().join("scripts/evidence.sh"))
            .arg("check")
            .env("MOONPUB_EVIDENCE_ROOT", &self.dir)
            .current_dir(&self.dir)
            .output()
            .expect("check")
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn committed_evidence_is_well_formed_and_fresh() {
    let path = root().join("evidence.json");
    let text = fs::read_to_string(&path).expect("evidence.json must be committed");
    let value: serde_json::Value = serde_json::from_str(&text).expect("valid JSON");
    for key in [
        "source_hash",
        "tests_passed",
        "peak_tests",
        "line_coverage",
        "floor",
        "recorded_at",
        "commit",
    ] {
        assert!(value.get(key).is_some(), "evidence.json missing {key}");
    }
    let passed = value["tests_passed"]
        .as_u64()
        .expect("numeric tests_passed");
    let peak = value["peak_tests"].as_u64().expect("numeric peak_tests");
    assert!(passed >= peak, "tests_passed below historical peak");
    let cov = value["line_coverage"]
        .as_f64()
        .expect("numeric line_coverage");
    let floor = value["floor"].as_f64().expect("numeric floor");
    assert!(cov >= floor, "line coverage below floor");
    assert_eq!(
        value["schema"].as_u64(),
        Some(1),
        "unexpected schema version"
    );

    // 不在这里断言 fresh：录制证据之前跑测试必然 stale，那是正确的行为，
    // 强求 fresh 会造出「必须先录制才能跑测试、必须先测试才能录制」的死锁。
    // 新鲜度闸本身由 stale_source_makes_the_evidence_fail 在 sandbox 里验。
    let fresh = run(&["check"]);
    if !fresh.status.success() {
        let text = combined(&fresh);
        assert!(
            text.contains("STALE"),
            "a failed check must name staleness, not any other cause: {text}"
        );
    }
}

#[test]
fn stale_source_makes_the_evidence_fail() {
    let sandbox = Sandbox::new("stale", 100, 100, 90.0);
    assert!(sandbox.check().status.success(), "baseline should be fresh");
    fs::write(sandbox.dir.join("src/lib.rs"), "pub fn changed() {}\n").expect("mutate source");
    let out = sandbox.check();
    assert!(
        !out.status.success(),
        "source change must invalidate evidence"
    );
    assert!(
        combined(&out).contains("STALE"),
        "failure must name staleness: {}",
        combined(&out)
    );
}

#[test]
fn dropping_test_count_requires_an_explicit_allowance() {
    let sandbox = Sandbox::new("drop", 80, 100, 90.0);
    let out = sandbox.check();
    assert!(!out.status.success(), "test count drop must fail");
    assert!(
        combined(&out).contains("测试数"),
        "failure must name the test count"
    );
}

#[test]
fn coverage_below_floor_fails() {
    let sandbox = Sandbox::new("coverage", 100, 100, 70.0);
    let out = sandbox.check();
    assert!(!out.status.success(), "coverage below floor must fail");
    let text = combined(&out);
    assert!(
        (text.contains("70.0") || text.contains("70%")) && text.contains("78"),
        "failure must show both value and floor: {text}"
    );
}

#[test]
fn change_in_version_metadata_does_not_invalidate_evidence() {
    // 发版 PR 只改 Cargo.toml / CHANGELOG / ROADMAP / manifest；源码哈希不该
    // 覆盖这些文件，否则每次发版证据都会假性过期。
    let repo = root();
    let text = fs::read_to_string(repo.join("scripts/evidence.sh")).expect("script");
    assert!(
        text.contains("find src -name '*.rs' -type f -print0"),
        "source hash must be computed from src/**/*.rs only"
    );
    assert!(
        !text.contains("Cargo.toml") || text.contains("不含 Cargo.toml"),
        "version metadata must be excluded from the source hash"
    );
}

#[test]
fn record_uses_the_lines_column_not_regions() {
    let text = fs::read_to_string(root().join("scripts/evidence.sh")).expect("script");
    assert!(
        text.contains("{print $10}"),
        "coverage must be read from the Lines column (field 10), not Regions"
    );
}
