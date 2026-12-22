//! 已发布 release 资产对账器的进程边界契约。
//!
//! 理由与 `tests/gates_selftest_contract.rs` 同一条：门禁二进制真正的产物是**退出码**，
//! 单元级断言只证明纯函数会红，证明不了 `--selftest` 真接到了自测、证明不了「发现不符」
//! 真的换成 1 而不是 0 或 2。CI 里那句 `release-smoke --tag ...` 拿到的就是这里断言的东西。
//!
//! 最后一条测试（`expected_asset_names_track_the_release_matrix`）管的是另一类静默：
//! 平台清单抄在 `src/bin/release-smoke.rs::PLATFORMS`，真实上传形状写在
//! `.github/workflows/release.yml`。两边各写一份时，加一个平台而忘了对账器，对账器会去
//! 要一个永远不会存在的资产；反过来删一个平台，它又再也不会检查那个真实存在的。合成
//! 场景全部与 `PLATFORMS` 自洽，无论数组怎么错都判不出问题 —— 所以期望值必须来自第三方
//! （workflow），而不是同一份数组。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

const TAG: &str = "v9.9.9";

/// 子进程允许跑多久。真跑都在几十毫秒级，这个上限只在「二进制自己挂了」时生效。
const WAIT_LIMIT: Duration = Duration::from_secs(10);

/// 起进程并等它结束，最多 `WAIT_LIMIT`。
///
/// 为什么不直接 `Command::output()`：门禁二进制里一个死循环会让它永久阻塞，整轮变异
/// 测试因此被记成 Timeout 而不是 Caught —— 实测 `269:15: replace += with -= in
/// parse_args`：`--selftest` 那条 0.022s 就红了（usize 下溢 panic → 退 101），但带值的
/// 参数让游标在 0 与 1 之间来回摆，另外 6 条契约测试各挂 215 秒才被 SIGTERM，整轮
/// `127/2677 tests were not run due to signal`，那条已到手的红被淹掉。「永不返回」是
/// 可以断言的错，前提是这个测试自己会先结束并把现场清掉。
fn run(args: &[&str]) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_release-smoke"))
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn release-smoke binary");
    let deadline = Instant::now() + WAIT_LIMIT;
    loop {
        match child.try_wait().expect("poll release-smoke exit status") {
            // 输出都是 KB 级（usage 三行、selftest 十几行），所以「先等退出再收管道」
            // 不会撞上管道满；真撞上了也只是走下面的超时。
            Some(_) => {
                return child
                    .wait_with_output()
                    .expect("collect release-smoke output");
            }
            None => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    panic!(
                        "release-smoke {args:?} 在 {}s 内没退出：参数循环或自测矩阵里出现了死循环",
                        WAIT_LIMIT.as_secs()
                    );
                }
                thread::sleep(Duration::from_millis(20));
            }
        }
    }
}

fn code(out: &Output) -> i32 {
    out.status
        .code()
        .expect("release-smoke exits with a code, not a signal")
}

fn text(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

/// 每个用例一个独立临时目录，名字带 pid，结尾自己清掉。
fn workspace(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "moonpub-release-smoke-contract-{name}-{}",
        std::process::id()
    ));
    fs::remove_dir_all(&dir).ok();
    fs::create_dir_all(&dir).expect("create workspace");
    dir
}

/// 平台后缀 → 归档名。与二进制里那份是**故意重复**的两行：这里要的正是「用测试自己的
/// 期望去造输入」，复用二进制给出的名字会让「名字算错了」这种 bug 自我确认。
fn archive_name(suffix: &str) -> String {
    if suffix == "windows-amd64" {
        format!("moonpub-{suffix}.zip")
    } else {
        format!("moonpub-{suffix}.tar.gz")
    }
}

fn sha256_of(path: &Path) -> String {
    let bytes = fs::read(path).expect("read asset");
    format!("{:x}", Sha256::digest(bytes))
}

/// 造一份「应当全部对上」的资产目录，返回它。`suffixes` 由调用方给出（来自 workflow），
/// 所以这份合成输入本身也是从真实发布矩阵推出来的。
fn synth_release(dir: &Path, suffixes: &[String], tag: &str) {
    for suffix in suffixes {
        let archive = archive_name(suffix);
        let payload = format!("fake binary for {suffix}\n");
        let path = dir.join(&archive);
        fs::write(&path, &payload).expect("write archive");
        let line = format!("{}  {archive}\n", sha256_of(&path));
        fs::write(dir.join(format!("{archive}.sha256")), line).expect("write checksum");
    }
    fs::write(
        dir.join(format!("moonpub-obsidian-plugin-{tag}.zip")),
        "fake plugin\n",
    )
    .expect("write plugin zip");
}

fn write_version_file(dir: &Path, body: &str) -> PathBuf {
    let path = dir.join("version.txt");
    fs::write(&path, body).expect("write version file");
    path
}

/// 从 release.yml 的 matrix 里取平台后缀 —— 这是「真值」那一侧。
fn matrix_suffixes() -> Vec<String> {
    let workflow = Path::new(env!("CARGO_MANIFEST_DIR")).join(".github/workflows/release.yml");
    let text = fs::read_to_string(workflow).expect("read release.yml");
    let mut out = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(value) = trimmed.strip_prefix("suffix:") {
            let value = value.trim().trim_matches('"').to_string();
            if !value.is_empty() && !out.contains(&value) {
                out.push(value);
            }
        }
    }
    out
}

/// `--selftest` 必须真的走完自测矩阵并报 OK。不断言具体场景数：那个数字由场景表自己
/// 打印，抄进测试就等于每加一条场景都要改这里（`gates_selftest_contract.rs` 同取舍）。
#[test]
fn selftest_flag_reaches_the_matrix_and_reports_ok() {
    let out = run(&["--selftest"]);
    let body = text(&out);
    assert_eq!(code(&out), 0, "selftest 退出码非 0：{body}");
    assert!(
        body.contains("SELFTEST OK"),
        "`--selftest` 没走到自测矩阵（main 的分发或那条判据被改坏）：{body}"
    );
    assert!(
        body.contains("  OK  "),
        "自测矩阵一条场景都没跑，说明场景表被换成了空表：{body}"
    );
}

/// `--help` / `-h` 必须退 0 并打印那份 usage。它是用户与 CI 唯一能拿到的参数契约；
/// 首轮 `316:5: replace usage -> &'static str with ""` 存活了两条，就是因为既不校退码
/// 也不校内容。bin 内还有一条直接校 `usage()` 返回值的单测，两层各管各的：这里管
/// 「main 真把 usage 打出去了」，那里管「每个 flag 与退出码都在文本里」。
#[test]
fn help_flag_prints_the_usage_and_exits_zero() {
    for flag in ["--help", "-h"] {
        let out = run(&[flag]);
        let body = text(&out);
        assert_eq!(code(&out), 0, "{flag} 是查用法，不是失败：{body}");
        for must in [
            "--tag",
            "--assets-dir",
            "--version-file",
            "--selftest",
            "--list-assets",
            "0=全对上",
            "1=有不符",
            "2=输入错",
        ] {
            assert!(
                body.contains(must),
                "{flag} 打出的 usage 少了 {must}：{body}"
            );
        }
    }
}

/// 全对上的形状必须退 0，并且把「对上了什么」说出来 —— 沉默的 0 与「什么都没检查」
/// 在 CI 日志里长得一样。
#[test]
fn a_matching_release_exits_zero() {
    let dir = workspace("match");
    let suffixes = matrix_suffixes();
    assert!(
        !suffixes.is_empty(),
        "release.yml 里没解析到任何 matrix 平台"
    );
    synth_release(&dir, &suffixes, TAG);
    let version = write_version_file(&dir, "moonpub 9.9.9\n");
    let out = run(&[
        "--tag",
        TAG,
        "--assets-dir",
        &dir.display().to_string(),
        "--version-file",
        &version.display().to_string(),
    ]);
    let body = text(&out);
    assert_eq!(code(&out), 0, "齐活且校验和一致的目录应该绿：{body}");
    assert!(
        body.contains("齐全且 sha256 一致") && body.contains("一致"),
        "成功行没说清对上了哪几件事：{body}"
    );
    fs::remove_dir_all(&dir).ok();
}

/// 少一个资产：点名缺哪个，退出码 1（不是 2 —— 那是输入错）。
#[test]
fn a_missing_asset_is_red_and_names_it() {
    let dir = workspace("missing");
    let suffixes = matrix_suffixes();
    synth_release(&dir, &suffixes, TAG);
    let gone = archive_name("macos-arm64");
    fs::remove_file(dir.join(&gone)).expect("remove asset");
    let out = run(&["--tag", TAG, "--assets-dir", &dir.display().to_string()]);
    let body = text(&out);
    assert_eq!(code(&out), 1, "少资产必须红：{body}");
    assert!(
        body.contains(&format!("缺资产 {gone}")),
        "红了却没说缺哪个文件：{body}"
    );
    fs::remove_dir_all(&dir).ok();
}

/// 资产内容被改（上传截断、传错文件）：`.sha256` 仍在、仍指向真实文件，只有字节对不上。
/// 这正是「发布页写着校验和但没人核」的形状。
#[test]
fn a_tampered_asset_is_red_through_the_binary() {
    let dir = workspace("tamper");
    let suffixes = matrix_suffixes();
    synth_release(&dir, &suffixes, TAG);
    let target = dir.join(archive_name("linux-amd64"));
    fs::write(&target, "silently truncated upload\n").expect("tamper archive");
    let out = run(&["--tag", TAG, "--assets-dir", &dir.display().to_string()]);
    let body = text(&out);
    assert_eq!(code(&out), 1, "校验和不符必须红：{body}");
    assert!(
        body.contains("sha256 与") && body.contains("不符"),
        "红了却没说是校验和问题：{body}"
    );
    fs::remove_dir_all(&dir).ok();
}

/// 版本串对不上 tag：安装脚本写 `releases/latest/download/...`，`latest` 指错版本时
/// 只有这一条能发现「资产在、内容却是旧的」。
#[test]
fn a_wrong_version_output_is_red() {
    let dir = workspace("version");
    let version = write_version_file(&dir, "moonpub 0.4.55\n");
    let out = run(&[
        "--tag",
        TAG,
        "--version-file",
        &version.display().to_string(),
    ]);
    let body = text(&out);
    assert_eq!(code(&out), 1, "--version 与 tag 不符必须红：{body}");
    assert!(
        body.contains("moonpub 9.9.9"),
        "红了却没说期望的版本串：{body}"
    );
    fs::remove_dir_all(&dir).ok();
}

/// 输入问题一律 2，不能与「发现不符」的 1 混：CI 里 1 意味着这个 release 有问题，
/// 2 意味着这条 job 自己没跑起来，两者的处置人完全不同。
#[test]
fn bad_input_exits_two_not_one() {
    let dir = workspace("bad-input");
    let missing_dir =
        std::env::temp_dir().join(format!("moonpub-release-smoke-nope-{}", std::process::id()));
    fs::remove_dir_all(&missing_dir).ok();
    let missing = missing_dir.display().to_string();
    let ghost_version = dir.join("nope.txt").display().to_string();
    let cases: Vec<(&str, Vec<&str>)> = vec![
        ("一个参数都不给", vec![]),
        ("--tag 缺值", vec!["--tag"]),
        ("有 tag 却没给任何可查的东西", vec!["--tag", TAG]),
        ("--list-assets 缺 tag", vec!["--list-assets"]),
        ("未知参数", vec!["--tag", TAG, "--wat", "x"]),
        (
            "--assets-dir 指向不存在的目录",
            vec!["--tag", TAG, "--assets-dir", &missing],
        ),
        (
            "--version-file 指向不存在的路径",
            vec!["--tag", TAG, "--version-file", &ghost_version],
        ),
    ];
    for (label, args) in cases {
        let out = run(&args);
        let body = text(&out);
        assert_eq!(code(&out), 2, "{label} 应是输入问题（退 2）：{body}");
        assert!(
            body.contains("[release-smoke] 输入错"),
            "{label} 没打印人话的输入错原因：{body}"
        );
    }
    fs::remove_dir_all(&dir).ok();
}

/// 对账器该有哪些资产，必须等于 release 流水线真的会上传的那些。
///
/// 三个方向都要校：平台集合（matrix 加减）、校验和文件（两种归档都得有 `.sha256`）、
/// 插件包名（前缀 + tag）。任一漂移都会让真实对账静默退化 —— 要么永远等一个不存在的
/// 文件，要么再也不看一个新平台。
#[test]
fn expected_asset_names_track_the_release_matrix() {
    let out = run(&["--tag", TAG, "--list-assets"]);
    let body = text(&out);
    assert_eq!(code(&out), 0, "--list-assets 应正常退出：{body}");
    let listed: Vec<String> = body
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect();
    assert!(
        listed.len() >= 3,
        "`--list-assets` 几乎没输出，清单被换成空表了：{body}"
    );

    // 1) 平台集合：列出来的归档后缀 == release.yml matrix 里的 suffix。
    let mut from_list: Vec<String> = listed
        .iter()
        .filter(|n| n.starts_with("moonpub-") && !n.ends_with(".sha256") && !n.contains("obsidian"))
        .map(|n| {
            n.trim_start_matches("moonpub-")
                .trim_end_matches(".tar.gz")
                .trim_end_matches(".zip")
                .to_string()
        })
        .collect();
    let mut from_workflow = matrix_suffixes();
    from_list.sort();
    from_workflow.sort();
    assert_eq!(
        from_list, from_workflow,
        "`PLATFORMS` 与 release.yml 的 matrix 漂移了（左边对账器，右边真实流水线）"
    );

    // 2) 每个归档都要有 `.sha256`，数量正好是平台数。
    for suffix in &from_workflow {
        let archive = archive_name(suffix);
        assert!(
            listed.contains(&archive),
            "清单里没有 {archive}，却有它的 matrix 行"
        );
        assert!(
            listed.contains(&format!("{archive}.sha256")),
            "清单里没有 {archive}.sha256：matrix 加了平台而忘了校验和"
        );
    }

    // 3) 真实上传形状（workflow 侧的文本证据）与插件命名口径。
    let workflow = fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join(".github/workflows/release.yml"),
    )
    .expect("read release.yml");
    for must_contain in [
        "moonpub-${{ matrix.suffix }}.tar.gz.sha256",
        "moonpub-${{ matrix.suffix }}.zip.sha256",
        "moonpub-obsidian-plugin-${{ github.ref_name }}.zip",
    ] {
        assert!(
            workflow.contains(must_contain),
            "release.yml 里再也找不到「{must_contain}」这个上传形状，\
             对账器的期望名单需要跟着改（或删除对应断言并写明理由）"
        );
    }
    assert!(
        listed.contains(&format!("moonpub-obsidian-plugin-{TAG}.zip")),
        "插件包名不是 `<前缀><tag>.zip`：{body}"
    );
}

/// Windows 的 `.sha256` 必须和 Unix `sha256sum` 同一形状。
///
/// 历史资产用 `Out-File -Encoding ASCII` 写出来是大写 hex + CRLF，`\r` 被算进文件名，
/// 导致 `shasum -a 256 -c` 直接失败（2026-12-17 v0.4.56 实测）。这里用 workflow 文本
/// 证据钉住修好的形状，防止以后改打包步骤时退回去。
#[test]
fn windows_checksum_is_written_canonical_lowercase_lf() {
    let workflow = fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join(".github/workflows/release.yml"),
    )
    .expect("read release.yml");
    // 注释是 YAML 的 `#` 行、PowerShell 的 `#` 行；说明历史坑的注释本身会提到旧的
    // `Out-File -Encoding ASCII`，不剥掉就会把「解释为什么要修」误判成「又退回去了」。
    let code: String = workflow
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        !code.contains("Out-File -Encoding ASCII"),
        "Windows .sha256 又回到 Out-File：会写大写 hex + CRLF，shasum -c 会把 \\r 算进文件名"
    );
    assert!(
        code.contains("ToLowerInvariant()"),
        "Windows .sha256 必须把 hex 转成小写，与 Unix sha256sum 口径一致"
    );
    assert!(
        code.contains("[System.IO.File]::WriteAllText"),
        "Windows .sha256 必须用 WriteAllText 写单行 LF，避免 Out-File 的 CRLF"
    );
}

/// release 归档不只装主二进制：`moonpub-guard` 与 `moonpub-mcp` 必须随包一起分发。
///
/// `mcp/README.md` 曾长期写着「release 资产只打包 `moonpub` 主二进制」，于是下载归档的
/// 人拿到 `moonpub-mcp` 后，`guard` tool 找不到 `moonpub-guard`，MCP server 本身也得另装。
/// 这里钉住打包命令与打包 smoke 的断言文本，防止改打包步骤时把两个辅助二进制又漏回本地构建。
#[test]
fn release_archives_bundle_auxiliary_binaries() {
    let workflow = fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join(".github/workflows/release.yml"),
    )
    .expect("read release.yml");
    // 只对可执行文本断言：注释可以解释历史取舍，不算真被打包。
    let code: String = workflow
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n");
    for must_contain in [
        "tar czf moonpub-${{ matrix.suffix }}.tar.gz moonpub moonpub-guard moonpub-mcp",
        "Compress-Archive -Path moonpub.exe,moonpub-guard.exe,moonpub-mcp.exe",
        "guard=\"$extract_dir/moonpub-guard\"",
        "mcp=\"$extract_dir/moonpub-mcp\"",
        "[ \"$(\"$guard\" command \"ls -la\")\" = \"ALLOW\" ]",
        "[ \"$(\"$guard\" redact \"13800138000\")\" = \"138****8000\" ]",
        "*'\"serverInfo\"'*",
        "$guard = Join-Path $extractDir \"moonpub-guard.exe\"",
        "$mcp = Join-Path $extractDir \"moonpub-mcp.exe\"",
        "(& $guard command \"ls -la\") -ne \"ALLOW\"",
        "(& $guard redact \"13800138000\") -ne \"138****8000\"",
    ] {
        assert!(
            code.contains(must_contain),
            "release.yml 里找不到「{must_contain}」：归档或打包 smoke 不再覆盖两个辅助二进制，\
             下载归档的人会拿到缺 moonpub-guard / moonpub-mcp 的包"
        );
    }
}
