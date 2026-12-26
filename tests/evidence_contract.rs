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

/// 直接跑 Rust 二进制，不经 `scripts/evidence.sh` 的 `cargo run` 转发：
/// record 的失败路径测试需要在 PATH 里塞假 `cargo`，wrapper 自己也走 `cargo run`，
/// 两者不能共存（假 cargo 会把 wrapper 的启动本身劫持掉）。
fn evidence_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_evidence"))
}

fn run(args: &[&str]) -> Output {
    Command::new(evidence_bin())
        .args(args)
        .current_dir(root())
        .output()
        .expect("run evidence")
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
///
/// 这个目录必须是**真 git 仓库**：`source_hash()` 读的是某个提交里的 src tree，
/// 一个提交都没有时它只能失败关闭（exit 3），三道闸一次也测不到。旧版 sandbox
/// 只是 `fs::write` 搭的裸目录，所以「证据绑定提交」这件事从来没有被任何测试
/// 证明过——它只在「哈希等于工作区内容」这个口径下自洽。
struct Sandbox {
    dir: PathBuf,
    /// 第一个只有源码、还没有 evidence.json 的提交。用来证明 `--at` 两侧都从那个
    /// ref 读，而不是拿本地证据去对远端源码。
    source_only: String,
}

impl Sandbox {
    fn git(&self, args: &[&str]) -> String {
        let out = Command::new("git")
            .args(args)
            .current_dir(&self.dir)
            // 不吃用户全局配置：core.hooksPath 会把仓库外的 commit-msg 钩子挂到
            // sandbox 的提交上，commit.gpgsign 会让它等签名。
            .env("HOME", &self.dir)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .expect("run git");
        assert!(
            out.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    }

    fn commit_all(&self, message: &str) -> String {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-qm", message]);
        self.git(&["rev-parse", "HEAD"])
    }

    /// 与 src/bin/evidence.rs::source_hash 同一算法：取该提交里 src 下的 `.rs`
    /// blob 行（mode/type/oid/path），排序后整份 SHA-256。
    fn source_hash_at(&self, rev: &str) -> String {
        let listing = self.git(&["ls-tree", "-r", rev, "--", "src"]);
        let mut rows: Vec<String> = listing
            .lines()
            .filter(|line| {
                let mut fields = line.split_whitespace();
                fields.nth(1) == Some("blob")
                    && fields.next_back().is_some_and(|path| path.ends_with(".rs"))
            })
            .map(str::to_owned)
            .collect();
        assert!(!rows.is_empty(), "sandbox 里至少得有一个 .rs 才能算哈希");
        rows.sort();
        Self::sha256(&format!("{}\n", rows.join("\n")))
    }

    fn sha256(input: &str) -> String {
        use std::io::Write;
        let mut child = Command::new("shasum")
            .args(["-a", "256"])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .expect("spawn shasum");
        child
            .stdin
            .take()
            .expect("stdin")
            .write_all(input.as_bytes())
            .expect("write input");
        let out = child.wait_with_output().expect("wait shasum");
        String::from_utf8_lossy(&out.stdout)
            .split_whitespace()
            .next()
            .expect("hash")
            .to_owned()
    }

    fn write_evidence(&self, source_hash: &str, tests_passed: u64, peak_tests: u64, coverage: f64) {
        fs::write(
            self.dir.join("evidence.json"),
            format!(
                r#"{{
  "schema": 1,
  "source_hash": "{source_hash}",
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
    }

    fn new(name: &str, tests_passed: u64, peak_tests: u64, coverage: f64) -> Self {
        let dir =
            std::env::temp_dir().join(format!("moonpub-evidence-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("src")).expect("create src");
        fs::write(dir.join("src/lib.rs"), "pub fn probe() {}\n").expect("write source");
        let mut sandbox = Self {
            dir,
            source_only: String::new(),
        };
        sandbox.git(&["init", "-q"]);
        sandbox.git(&["config", "user.email", "evidence@moonpub.test"]);
        sandbox.git(&["config", "user.name", "evidence contract"]);
        sandbox.source_only = sandbox.commit_all("feat: source under test");
        // 先按当前 HEAD 算出真实哈希再写，让基线处于 fresh；evidence.json 也进
        // 提交，否则 `--at <ref>` 读不到任何东西。
        let hash = sandbox.source_hash_at("HEAD");
        sandbox.write_evidence(&hash, tests_passed, peak_tests, coverage);
        sandbox.commit_all("chore(evidence): record the source above");
        sandbox
    }

    fn check(&self) -> Output {
        self.run(&["check"])
    }

    fn check_at(&self, rev: &str) -> Output {
        self.run(&["check", "--at", rev])
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(evidence_bin())
            .args(args)
            .env("MOONPUB_EVIDENCE_ROOT", &self.dir)
            .env("HOME", &self.dir)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .current_dir(&self.dir)
            .output()
            .expect("run evidence")
    }

    /// 把 `record` 会调的 `cargo` / `coverage.sh` 换成可控的假货，只影响这一次调用。
    ///
    /// 为什么需要 PATH 接缝：`record` 真跑起来是几分钟的 nextest + 插桩构建，而这里要验的
    /// 不是「测试能不能过」，是「测试跑挂时脚本会不会把原因丢掉」——后者必须能在
    /// 100 毫秒内确定性地重演。sandbox 本身是个 git 仓库，`fake-bin/` 不在 `src/` 下，
    /// 不影响源码哈希，也不影响 `src_dirty`（未跟踪）。
    fn record_with_fake_steps(&self, cargo_body: &str) -> Output {
        let bin = self.install_fake_cargo(cargo_body);
        self.run_record_with_fake_bin(&bin)
    }

    /// 在 sandbox 里放一个假 `cargo`；PATH 只影响这一次调用。
    fn install_fake_cargo(&self, cargo_body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let bin = self.dir.join("fake-bin");
        fs::create_dir_all(&bin).expect("fake bin");
        let cargo = bin.join("cargo");
        fs::write(&cargo, format!("#!/bin/sh\n{cargo_body}\n")).expect("fake cargo");
        fs::set_permissions(&cargo, fs::Permissions::from_mode(0o755)).expect("chmod fake cargo");
        bin
    }

    fn run_record_with_fake_bin(&self, bin: &std::path::Path) -> Output {
        Command::new(evidence_bin())
            .arg("record")
            .env(
                "PATH",
                format!(
                    "{}:{}",
                    bin.display(),
                    std::env::var("PATH").unwrap_or_default()
                ),
            )
            .env("MOONPUB_EVIDENCE_ROOT", &self.dir)
            .env("HOME", &self.dir)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .current_dir(&self.dir)
            .output()
            .expect("run evidence record")
    }

    /// 同上，但同时在 sandbox 里放一个可控的 `scripts/coverage.sh`，
    /// 用来验证 record 真的从 coverage 报告的 Lines 列（字段 10）读覆盖率。
    fn record_with_fake_coverage(&self, cargo_body: &str, coverage_body: &str) -> Output {
        use std::os::unix::fs::PermissionsExt;
        let bin = self.install_fake_cargo(cargo_body);
        let scripts = self.dir.join("scripts");
        fs::create_dir_all(&scripts).expect("fake scripts");
        let coverage = scripts.join("coverage.sh");
        fs::write(&coverage, format!("#!/bin/sh\n{coverage_body}\n")).expect("fake coverage");
        fs::set_permissions(&coverage, fs::Permissions::from_mode(0o755))
            .expect("chmod fake coverage");
        self.run_record_with_fake_bin(&bin)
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
    //
    // 旧实现断言的是「脚本文本里必须出现 `find src -name '*.rs'`」——那是条自指
    // 断言：改算法的人只要同步改掉那串字面量，测试就永远绿，证不了任何行为。
    // 这里改成跑行为：只提交版本元数据，check 必须仍然 FRESH。
    let sandbox = Sandbox::new("metadata", 100, 100, 90.0);
    assert!(sandbox.check().status.success(), "baseline should be fresh");
    for path in [
        "Cargo.toml",
        "CHANGELOG.md",
        "ROADMAP.md",
        ".release-please-manifest.json",
    ] {
        fs::write(sandbox.dir.join(path), "version bump\n").expect("write metadata");
    }
    sandbox.commit_all("chore(main): release 0.0.2");
    let out = sandbox.check();
    assert!(
        out.status.success(),
        "只改版本元数据不该让证据失效: {}",
        combined(&out)
    );
}

#[test]
fn record_uses_the_lines_column_not_regions() {
    // 行为测试：TOTAL 行里 Regions / Functions / Lines 三列放不同的百分比，
    // record 写进 evidence.json 的必须是字段 10（Lines 列的 Cover），不是字段 4/7。
    let sandbox = Sandbox::new("linescol", 100, 100, 90.0);
    let out = sandbox.record_with_fake_coverage(
        "echo 'Summary [  1.0s] 100 tests run: 100 passed, 0 failed'\nexit 0",
        "if [ \"$1\" = \"--report\" ]; then\n  echo 'TOTAL  98.00  1.00  97.00  88.00  2.00  87.00  77.00  3.00  96.25  0.00  0.00  100.00'\nelse\n  echo 'coverage ok'\nfi",
    );
    assert!(
        out.status.success(),
        "record 应当用假 nextest + 假 coverage 跑通: {}",
        combined(&out)
    );
    let text = fs::read_to_string(sandbox.dir.join("evidence.json")).expect("evidence written");
    let value: serde_json::Value = serde_json::from_str(&text).expect("valid JSON");
    assert_eq!(
        value["line_coverage"].as_f64(),
        Some(96.25),
        "覆盖率必须取自 Lines 列（字段 10），不是 Regions/Functions 列: {text}"
    );
}

#[test]
fn untracked_source_files_do_not_invalidate_evidence() {
    let sandbox = Sandbox::new("untracked", 100, 100, 90.0);
    assert!(sandbox.check().status.success(), "baseline should be fresh");
    // 一个不属于任何提交的 .rs。旧实现用 find 扫工作区，它会把哈希改掉，于是
    // check 从 FRESH 变 STALE——证据声称绑定 commit，却把没落库的东西算了进去。
    fs::write(
        sandbox.dir.join("src/scratch.rs"),
        "pub fn local_only() {}\n",
    )
    .expect("write scratch");
    let out = sandbox.check();
    assert!(
        out.status.success(),
        "未跟踪文件不该让证据失效: {}",
        combined(&out)
    );
}

#[test]
fn a_committed_source_change_invalidates_it_with_a_clean_tree() {
    let sandbox = Sandbox::new("commitbind", 100, 100, 90.0);
    assert!(sandbox.check().status.success(), "baseline should be fresh");
    fs::write(sandbox.dir.join("src/lib.rs"), "pub fn landed() {}\n").expect("write source");
    sandbox.commit_all("fix: lands a source change");
    // 工作区比 baseline 更「干净」（已提交），但 HEAD 的 src 树换了，证据必须过期。
    // 这条同时证明判据不是只看 dirty flag。
    let out = sandbox.check();
    assert!(
        !out.status.success(),
        "提交改了 src，工作区再干净也该 stale"
    );
    assert!(
        combined(&out).contains("STALE"),
        "failure must name staleness: {}",
        combined(&out)
    );
}

#[test]
fn check_at_judges_that_commit_not_the_local_tree() {
    // 这是 docs/RELEASE_CHECKLIST.md 第 3 步点名要求的那条红场景：本地树新鲜、
    // PR head 过期。同一个目录、同一批磁盘文件，两个 ref 必须给出两个结论。
    let sandbox = Sandbox::new("refbind", 100, 100, 90.0);
    let local = sandbox.git(&["rev-parse", "HEAD"]);
    assert!(sandbox.check().status.success(), "baseline should be fresh");

    sandbox.git(&["checkout", "-q", "-b", "pr-head"]);
    fs::write(
        sandbox.dir.join("src/lib.rs"),
        "pub fn in_the_release() {}\n",
    )
    .expect("write source");
    let pr_head = sandbox.commit_all("fix: the release candidate's source");

    // 切回本地那个提交（detached，工作区干净）：不带 --at 的 check 判 FRESH，
    // 而发版真正要问的 pr-head 根本没证据——旧闸口就是在这一刻说假话。
    sandbox.git(&["checkout", "-q", local.as_str()]);
    assert!(
        sandbox.check().status.success(),
        "本地树应当仍是 fresh: {}",
        combined(&sandbox.check())
    );
    let stale = sandbox.check_at(&pr_head);
    assert!(!stale.status.success(), "pr-head 的源码没有证据，必须红");
    assert!(
        combined(&stale).contains("STALE"),
        "failure must name staleness: {}",
        combined(&stale)
    );
    // 同一个 ref 再问一次仍应该是 fresh——证明两侧都从该 ref 读，与脚下树无关。
    assert!(
        sandbox.check_at(&local).status.success(),
        "--at 自己那个提交应该 fresh: {}",
        combined(&sandbox.check_at(&local))
    );
}

#[test]
fn check_at_reads_that_refs_own_evidence_file() {
    // 只证明「ref 里没有证据时会红」不够：`git show` 失败也能让同样的断言变红，
    // 于是「读的是哪一份 evidence.json」其实没被钉住（手工把 EV 换回本地文件
    // 后，旧测试集全绿——那是真的测试空洞，不是假存活）。
    // 这里让 ref 自带一份**对得上**的证据，而本地 HEAD 的证据是**错的**：
    // 只有两侧都从那个 ref 读，才可能得到 FRESH。
    let sandbox = Sandbox::new("evfromref", 100, 100, 90.0);
    let good = sandbox.git(&["rev-parse", "HEAD"]); // src v1 + 绑定 v1 的证据
    assert!(sandbox.check().status.success(), "baseline should be fresh");

    fs::write(sandbox.dir.join("src/lib.rs"), "pub fn v2() {}\n").expect("write source");
    sandbox.write_evidence(&"0".repeat(64), 100, 100, 90.0);
    sandbox.commit_all("fix: new source with a bogus evidence file");

    assert!(
        !sandbox.check().status.success(),
        "HEAD 自己那份证据是假的，本地必须 stale"
    );
    let out = sandbox.check_at(&good);
    assert!(
        out.status.success(),
        "--at 必须读那个 ref 自己的 evidence.json，不是本地那份: {}",
        combined(&out)
    );
}

#[test]
fn check_at_a_commit_without_evidence_is_not_a_pass() {
    let sandbox = Sandbox::new("noev", 100, 100, 90.0);
    // 第一个提交只有源码、没有 evidence.json。--at 到它上面必须红，而不是退回
    // 去读工作区那份证据——那就是「本地证据对远端源码」的失真。
    let out = sandbox.check_at(&sandbox.source_only);
    assert!(!out.status.success(), "那个提交里没有证据，不能算通过");
    assert!(
        combined(&out).contains("evidence.json"),
        "要说清是那个 ref 里没有证据文件: {}",
        combined(&out)
    );
}

#[test]
fn a_source_tree_without_rust_fails_closed() {
    let sandbox = Sandbox::new("norust", 100, 100, 90.0);
    sandbox.git(&["rm", "-q", "src/lib.rs"]);
    // git rm 删掉唯一的文件后 src/ 目录本身也没了，得重建才能放非 Rust 素材。
    fs::create_dir_all(sandbox.dir.join("src")).expect("recreate src");
    fs::write(sandbox.dir.join("src/notes.md"), "no rust here\n").expect("write note");
    sandbox.commit_all("chore: drop the only .rs");
    // 一个 .rs 都没扫到时，旧实现会拿到「空输入的 SHA-256」当有效哈希，两侧相同
    // 就打 FRESH。这里必须走 exit 3 失败关闭，不能假装通过。
    let out = sandbox.check();
    assert!(!out.status.success(), "扫不到源码不能当成 fresh");
    assert_eq!(
        out.status.code(),
        Some(3),
        "无法判定必须走 exit 3: {}",
        combined(&out)
    );
    assert!(
        combined(&out).contains(".rs"),
        "要说清是没找到 .rs: {}",
        combined(&out)
    );
}

#[test]
fn record_surfaces_a_failing_test_run_instead_of_exiting_silently() {
    // 2026-12-13 真实踩到：一次全量测试里的 flake 让 `record` 在 `set -e` 下直接退出
    // （rc=100），日志只剩一行 `== 1/3 全量测试 ==`，什么失败原因都没打，只能重跑
    // 一遍去猜「到底哪个测试红了」。证据绑定失败也得说人话。
    let sandbox = Sandbox::new("recordfail", 100, 100, 90.0);
    let out = sandbox.record_with_fake_steps(
        "echo 'simulated nextest failure: SENTINEL-NEXT-FAIL' >&2\nexit 100",
    );
    let text = combined(&out);
    assert!(!out.status.success(), "全量测试失败时 record 必须红");
    assert!(
        text.contains("SENTINEL-NEXT-FAIL"),
        "要把 nextest 的输出透出来，不能只剩一行标题: {text}"
    );
    assert!(text.contains("拒绝写证据"), "要给出可行动的原因: {text}");
}

#[test]
fn record_surfaces_a_broken_coverage_run_instead_of_exiting_silently() {
    // 同一个坑的第二个位置：`./scripts/coverage.sh` 不在命令替换里，它非零退出时
    // `set -e` 连那句「无法解析 Total 行」都到不了。这里让假 cargo 报成功、但不提供
    // scripts/coverage.sh，于是只能撞上覆盖率那一步。
    let sandbox = Sandbox::new("covfail", 100, 100, 90.0);
    let out = sandbox.record_with_fake_steps(
        "echo 'Summary [  1.0s] 100 tests run: 100 passed, 0 failed'\nexit 0",
    );
    let text = combined(&out);
    assert!(
        !out.status.success(),
        "覆盖率跑不成时 record 必须红: {text}"
    );
    assert!(text.contains("覆盖率"), "要指名是覆盖率这一步坏的: {text}");
    assert!(text.contains("拒绝写证据"), "要给出可行动的原因: {text}");
}

#[test]
fn record_refuses_a_dirty_source_tree_before_running_tests() {
    let sandbox = Sandbox::new("dirtyrecord", 100, 100, 90.0);
    fs::write(sandbox.dir.join("src/lib.rs"), "pub fn uncommitted() {}\n").expect("write source");
    let out = sandbox.run(&["record"]);
    let text = combined(&out);
    assert!(!out.status.success(), "脏树上的 record 必须被拒");
    assert!(text.contains("FAIL"), "拒绝要说明理由: {text}");
    // 关键的可证伪部分：拒绝得发生在跑测试之前。少了这句断言，一个「先花
    // 完几分钟算力再失败」的实现也能让本测试绿。
    assert!(
        !text.contains("1/3"),
        "record 要在跑 nextest 之前就拒绝，不能先把算力花完: {text}"
    );
}
