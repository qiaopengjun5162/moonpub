//! 已发布 release 资产的对账器 —— 判定逻辑全在 Rust，下载由调用方（CI / 人）完成。
//!
//! 存在的理由：`docs/RELEASE_CHECKLIST.md` 的「发布后回归」写着「**下载资产跑一次真实
//! smoke，不要只信 CI success**」，而 `release.yml` 里的 smoke 跑的是**本次构建出来的
//! 打包产物**，不是发布后从 `releases/download/<tag>/` 取回来的那份资产。两者可以很不
//! 同：上传截断、`latest` 指向 0 资产的 draft（v0.4.14 / v0.4.23 都撞过）、`.sha256` 与
//! 文件对不上、tag 与 `--version` 输出不同步。这条人工约定一直没有机检。
//!
//! 本二进制**不联网**，只对已经下载到本地目录的资产做三件事：
//!   1. 清单对账：该有 11 个（5 平台 × `archive` + `archive.sha256`，外加 Obsidian 插件
//!      zip），少一个、多一个、名字带错 tag 都会红。
//!   2. 校验和：每个 `.sha256` 必须格式合法、指向真实存在的文件，且与该文件的实际
//!      SHA-256 一致。
//!   3. 版本串：把 `moonpub --version` 的输出交给它判，必须与本 tag 一致。
//!
//! 退出码与其余门禁二进制一致：
//!   0 = 全部对上；1 = 有不符；2 = 输入错（缺参数、目录不存在、读不动文件）。
//! 判定函数都是纯函数（`Vec<String>` 进、人话原因出），`--selftest` 用合成目录证明
//! 「少资产 / 校验和不符 / 名字写错 / 版本串不匹配」这些形状确实会红，而不是恒绿空壳。

use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process;
use std::sync::atomic::{AtomicUsize, Ordering};

use sha2::{Digest, Sha256};

/// 发布资产覆盖的平台后缀；`windows-amd64` 用 zip，其余 tar.gz。
const PLATFORMS: [&str; 5] = [
    "linux-amd64",
    "linux-arm64",
    "macos-amd64",
    "macos-arm64",
    "windows-amd64",
];

/// Obsidian 插件包名带版本号，所以按前缀识别、按 tag 校验全名。
const PLUGIN_PREFIX: &str = "moonpub-obsidian-plugin-";

/// 一个正常 release 应有的资产条数（5 平台 × 2 + 插件 zip）。
const EXPECTED_ASSET_COUNT: usize = PLATFORMS.len() * 2 + 1;

/// 平台后缀 → 归档文件名。
fn archive_name(suffix: &str) -> String {
    if suffix == "windows-amd64" {
        format!("moonpub-{suffix}.zip")
    } else {
        format!("moonpub-{suffix}.tar.gz")
    }
}

/// tag 去掉前导 `v`，用于与 `moonpub --version` 的输出对齐。
fn bare_version(tag: &str) -> &str {
    tag.strip_prefix('v').unwrap_or(tag)
}

/// 本次 tag 应有的全部资产名（顺序稳定，便于逐条报缺失）。
fn expected_assets(tag: &str) -> Vec<String> {
    let mut names = Vec::with_capacity(EXPECTED_ASSET_COUNT);
    for suffix in PLATFORMS {
        let archive = archive_name(suffix);
        names.push(archive.clone());
        names.push(format!("{archive}.sha256"));
    }
    names.push(format!("{PLUGIN_PREFIX}{tag}.zip"));
    names
}

/// 解析一行 `sha256sum` 输出：`<64 位 hex><空白>[*]<文件名>`。
///
/// `sha256sum` 写两个空格，PowerShell 侧也是两个空格，但历史资产里出现过单空格与
/// binary 模式的 `*`，所以空白按「一个或多个」收，`*` 可选，其余形状一律判坏 ——
/// 读不出哈希与文件名，等于没有校验和。
fn parse_sha256_line(line: &str) -> Option<(String, String)> {
    let code = line.trim();
    if code.is_empty() {
        return None;
    }
    let mut parts = code.split_whitespace();
    let hash = parts.next()?.to_ascii_lowercase();
    let name = parts.next()?;
    if parts.next().is_some() || !is_hex64(&hash) {
        return None;
    }
    Some((hash, name.trim_start_matches('*').to_string()))
}

fn is_hex64(s: &str) -> bool {
    s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit())
}

/// 清单对账：少哪个、多哪个、插件包里 tag 写错都各报一条独立原因。
///
/// 「多出」只报**长得像发布件**的文件（`moonpub-` 前缀），不报目录里的一切：
/// 下载目录里可能顺手放着 `version.txt`、`notes.md`、下载脚本留下的临时文件，把
/// 它们算成「未登记的资产」会让这道门禁在真实用法里恒红，而恒红的门禁等于没有
/// 门禁。真正要抓的漂移形状是“多传了一个平台 / 名字带错 tag”——那一定是
/// `moonpub-` 开头的。
fn inventory_problems(dir: &Path, tag: &str) -> Vec<String> {
    let mut problems = Vec::new();
    for name in expected_assets(tag) {
        if !dir.join(&name).is_file() {
            problems.push(format!("缺资产 {name}"));
        }
    }
    let expected: Vec<String> = expected_assets(tag);
    let Ok(entries) = fs::read_dir(dir) else {
        return problems;
    };
    for entry in entries.flatten() {
        let Some(file) = entry.file_name().to_str().map(str::to_string) else {
            continue;
        };
        if !file.starts_with("moonpub-") || expected.contains(&file) {
            continue;
        }
        problems.push(format!("多出未登记的资产 {file}"));
    }
    problems
}

/// 校验和对账：格式坏、指向不存在的文件、与实际字节不符，各报一条。
fn checksum_problems(dir: &Path) -> Vec<String> {
    let mut problems = Vec::new();
    let Ok(entries) = fs::read_dir(dir) else {
        return problems;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if !name.ends_with(".sha256") {
            continue;
        }
        match verify_one_checksum(dir, &path, name) {
            Ok(None) => {}
            Ok(Some(reason)) => problems.push(reason),
            Err(err) => problems.push(format!("{name} 读取出错：{err}")),
        }
    }
    problems
}

/// 单个 `.sha256` 的判定；`Ok(None)` 表示通过。
fn verify_one_checksum(dir: &Path, record: &Path, record_name: &str) -> io::Result<Option<String>> {
    let text = fs::read_to_string(record)?;
    let Some(line) = text.lines().find(|l| !l.trim().is_empty()) else {
        return Ok(Some(format!("{record_name} 里没有一行内容")));
    };
    let Some((claimed, target)) = parse_sha256_line(line) else {
        return Ok(Some(format!(
            "{record_name} 格式不合预期（要 `<64 位 hex>  <文件名>`）"
        )));
    };
    let target_path = dir.join(&target);
    if !target_path.is_file() {
        return Ok(Some(format!(
            "{record_name} 指向 {target}，但同目录没有这个文件"
        )));
    }
    let actual = sha256_of(&target_path)?;
    if actual != claimed {
        return Ok(Some(format!(
            "{target} 的 sha256 与 {record_name} 不符（记录 {claimed}，实际 {actual}）"
        )));
    }
    Ok(None)
}

fn sha256_of(path: &Path) -> io::Result<String> {
    let bytes = fs::read(path)?;
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(hex, "{byte:02x}");
    }
    Ok(hex)
}

/// `moonpub --version` 的输出判定：允许前后有噪声行，但必须有一行以
/// `moonpub <bare_version>` 开头。大小写与多余空白都归一化后再比。
fn version_output_matches(text: &str, tag: &str) -> bool {
    let want = format!("moonpub {}", bare_version(tag));
    text.lines().any(|line| {
        let flat = line.split_whitespace().collect::<Vec<_>>().join(" ");
        flat == want || flat.starts_with(&format!("{want} "))
    })
}

/// 一次对账的全部原因（清单 + 校验和 + 可选版本串）。
fn collect_problems(args: &Args) -> Vec<String> {
    let mut problems = Vec::new();
    if let Some(dir) = &args.assets_dir {
        problems.extend(inventory_problems(dir, &args.tag));
        problems.extend(checksum_problems(dir));
    }
    if let Some(file) = &args.version_file {
        match fs::read_to_string(file) {
            Ok(text) if version_output_matches(&text, &args.tag) => {}
            Ok(text) => problems.push(format!(
                "{} 里没有 `moonpub {}` 这一行（实际输出：{}）",
                file.display(),
                bare_version(&args.tag),
                text.trim()
            )),
            Err(err) => problems.push(format!("{} 读取出错：{err}", file.display())),
        }
    }
    problems
}

/// 命令行形状；`parse_args` 只做形状检查，不做存在性检查（那是 `run` 的事）。
struct Args {
    tag: String,
    assets_dir: Option<PathBuf>,
    version_file: Option<PathBuf>,
    selftest: bool,
    list_assets: bool,
}

/// 把「这个 tag 该有哪些资产」打到 stdout，一行一个。
///
/// 存在的理由不是给人看，而是让 `tests/release_smoke_contract.rs` 能拿它和
/// `.github/workflows/release.yml` 的 matrix 对账：平台清单写在这个二进制里，
/// 上传形状写在那份 workflow 里，两边漂移必须当场红 —— 否则加一个平台而忘了这里，
/// 对账器会去要一个永远不会存在的资产（或者漏掉新平台），而下面那些合成场景与
/// `PLATFORMS` 自洽，无论数组怎么错都不会报。**这就是“期望值与真值必须分别来自
/// 两处”的那条老规则**。
fn print_assets(tag: &str) {
    for name in expected_assets(tag) {
        println!("{name}");
    }
}

/// 返回 `Ok(None)` 表示只给了 `--help`。
fn parse_args(argv: &[String]) -> Result<Option<Args>, String> {
    let mut tag: Option<String> = None;
    let mut assets_dir: Option<PathBuf> = None;
    let mut version_file: Option<PathBuf> = None;
    let mut selftest = false;
    let mut list_assets = false;
    let mut help = false;
    let mut index = 0;
    while index < argv.len() {
        let flag = argv[index].as_str();
        let mut take = |name: &str| -> Result<String, String> {
            let value = argv
                .get(index + 1)
                .cloned()
                .ok_or_else(|| format!("{name} 缺值"))?;
            index += 1;
            Ok(value)
        };
        match flag {
            "--tag" => tag = Some(take("--tag")?),
            "--assets-dir" => assets_dir = Some(PathBuf::from(take("--assets-dir")?)),
            "--version-file" => version_file = Some(PathBuf::from(take("--version-file")?)),
            "--selftest" => selftest = true,
            "--list-assets" => list_assets = true,
            "--help" | "-h" => help = true,
            other => return Err(format!("未知参数 {other}")),
        }
        index += 1;
    }
    if help {
        return Ok(None);
    }
    if selftest {
        return Ok(Some(Args {
            tag: String::new(),
            assets_dir: None,
            version_file: None,
            selftest: true,
            list_assets: false,
        }));
    }
    let tag = tag.ok_or_else(|| "必须给 --tag vX.Y.Z".to_string())?;
    if list_assets {
        return Ok(Some(Args {
            tag,
            assets_dir: None,
            version_file: None,
            selftest: false,
            list_assets: true,
        }));
    }
    if assets_dir.is_none() && version_file.is_none() {
        return Err("至少要给 --assets-dir 或 --version-file 之一".to_string());
    }
    if let Some(dir) = &assets_dir
        && !dir.is_dir()
    {
        return Err(format!("--assets-dir {} 不是目录", dir.display()));
    }
    if let Some(file) = &version_file
        && !file.is_file()
    {
        return Err(format!("--version-file {} 不是文件", file.display()));
    }
    Ok(Some(Args {
        tag,
        assets_dir,
        version_file,
        selftest: false,
        list_assets: false,
    }))
}

fn usage() -> &'static str {
    "用法：release-smoke --tag vX.Y.Z [--assets-dir DIR] [--version-file FILE]\n\
       其它：release-smoke --selftest | release-smoke --tag vX.Y.Z --list-assets\n\
       \n\
       目录里没有的东西它不去下载：先自行把资产与 .sha256 放进 DIR，把\n\
       `moonpub --version` 的输出写进 FILE，再来对账。退出码 0=全对上 / 1=有不符 / 2=输入错。"
}

/// 跑一次对账，返回进程退出码：0 = 全部对上，1 = 有不符。输入错在 `parse_args`
/// 里就挡掉了（退 2），所以这里不再有「读不到」那一类错误分支 —— 留一个永远走不到
/// 的 `Err` 只会让变异测试多一个抓不住的存活体。
fn run(args: &Args) -> i32 {
    let problems = collect_problems(args);
    if problems.is_empty() {
        let mut done = Vec::new();
        if args.assets_dir.is_some() {
            done.push(format!("{} 个资产齐全且 sha256 一致", EXPECTED_ASSET_COUNT));
        }
        if args.version_file.is_some() {
            done.push(format!("--version 输出与 tag {} 一致", args.tag));
        }
        println!("[release-smoke] OK：{}", done.join("、"));
        return 0;
    }
    eprintln!("[release-smoke] 发现 {} 处不符：", problems.len());
    for problem in &problems {
        eprintln!("  - {problem}");
    }
    1
}

/// 自测用的临时目录，Drop 时删除；跑不完整也会尽力清掉。
struct TempDir(PathBuf);

/// 进程内自增序号：保证同一进程里两次 `TempDir::new(同名)` 拿到不同目录。
static SEQ: AtomicUsize = AtomicUsize::new(0);

impl TempDir {
    fn new(name: &str) -> Result<Self, String> {
        // 只带 pid 不够：`cargo test`（覆盖率那一路）把同一个 binary 的多个测试丢进
        // 一个进程的多个线程里跑，同一场景名会算出同一个目录，于是下面那句开工前清理
        // 会删掉另一个线程正在用的目录 —— 坏在一个根本不存在的产品缺陷上，却足以把
        // 矩阵跑成随机红。加一个进程内序号，每次拿到的才一定是自己的。
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = env::temp_dir().join(format!(
            "moonpub-release-smoke-{name}-{}-{seq}",
            process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).map_err(|err| format!("建临时目录失败：{err}"))?;
        Ok(Self(dir))
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// 写出一份「形状正确」的资产目录：内容随意，但每个 `.sha256` 都算过真实哈希。
fn synth_release(dir: &Path, tag: &str) -> Result<(), String> {
    for suffix in PLATFORMS {
        let archive = archive_name(suffix);
        let payload = format!("fake binary for {suffix}\n");
        fs::write(dir.join(&archive), &payload).map_err(|e| e.to_string())?;
        let line = format!(
            "{}  {archive}\n",
            sha256_of(&dir.join(&archive)).map_err(|e| e.to_string())?
        );
        fs::write(dir.join(format!("{archive}.sha256")), line).map_err(|e| e.to_string())?;
    }
    let plugin = format!("{PLUGIN_PREFIX}{tag}.zip");
    fs::write(dir.join(&plugin), "fake plugin\n").map_err(|e| e.to_string())?;
    Ok(())
}

/// 自测场景：每条给出对 `Vec<String>`（原因列表）或布尔判据的期望。
struct Case {
    name: &'static str,
    run: fn(&Path) -> Result<Vec<String>, String>,
    expect_red: bool,
}

fn case_full_dir(dir: &Path) -> Result<Vec<String>, String> {
    let mut problems = inventory_problems(dir, "v9.9.9");
    problems.extend(checksum_problems(dir));
    Ok(problems)
}

fn case_missing_one(dir: &Path) -> Result<Vec<String>, String> {
    fs::remove_file(dir.join(archive_name("macos-arm64"))).map_err(|e| e.to_string())?;
    Ok(inventory_problems(dir, "v9.9.9"))
}

fn case_tampered_asset(dir: &Path) -> Result<Vec<String>, String> {
    let target = dir.join(archive_name("linux-amd64"));
    fs::write(&target, "silently truncated upload\n").map_err(|e| e.to_string())?;
    Ok(checksum_problems(dir))
}

fn case_checksum_names_a_ghost(dir: &Path) -> Result<Vec<String>, String> {
    let record = dir.join(format!("{}.sha256", archive_name("linux-arm64")));
    fs::write(
        &record,
        format!(
            "{}  moonpub-nonexistent.tar.gz\n",
            sha256_of(&dir.join(archive_name("linux-arm64"))).map_err(|e| e.to_string())?
        ),
    )
    .map_err(|e| e.to_string())?;
    Ok(checksum_problems(dir))
}

fn case_malformed_checksum(dir: &Path) -> Result<Vec<String>, String> {
    let record = dir.join(format!("{}.sha256", archive_name("macos-amd64")));
    fs::write(&record, "deadbeef  moonpub-macos-amd64.tar.gz\n").map_err(|e| e.to_string())?;
    Ok(checksum_problems(dir))
}

fn case_empty_checksum(dir: &Path) -> Result<Vec<String>, String> {
    let record = dir.join(format!("{}.sha256", archive_name("windows-amd64")));
    fs::write(&record, "\n").map_err(|e| e.to_string())?;
    Ok(checksum_problems(dir))
}

/// 真实资产里的 Windows 形状：`Out-File -Encoding ASCII` 写的是 CRLF，`Get-FileHash`
/// 给出的是大写 hex（2026-12-17 对 v0.4.56 实测：`moonpub-windows-amd64.zip.sha256`
/// 以 `\r\n` 结尾，而 `shasum -a 256 -c` 会被那个 `\r` 噎住报「No such file or directory」）。
/// 对账器必须认这种形状，否则每次发版都在真实数据上恒红 —— 而恒红的门禁会被绕过。
fn case_crlf_uppercase_checksum(dir: &Path) -> Result<Vec<String>, String> {
    let archive = archive_name("windows-amd64");
    let hash = sha256_of(&dir.join(&archive))
        .map_err(|e| e.to_string())?
        .to_uppercase();
    fs::write(
        dir.join(format!("{archive}.sha256")),
        format!("{hash}  {archive}\r\n"),
    )
    .map_err(|e| e.to_string())?;
    Ok(checksum_problems(dir))
}

fn case_unexpected_extra(dir: &Path) -> Result<Vec<String>, String> {
    fs::write(dir.join("moonpub-plan9-amd64.tar.gz"), "nope\n").map_err(|e| e.to_string())?;
    Ok(inventory_problems(dir, "v9.9.9"))
}

/// 「多出」判据的反面：下载目录里顺手放个非资产文件，不能也算红。没这条场景，
/// 把筛选条件误写成「任何不在名单里的文件都算资产」也能把上面那场景跑绿。
fn case_stray_file_is_not_an_asset(dir: &Path) -> Result<Vec<String>, String> {
    fs::write(dir.join("version.txt"), "moonpub 9.9.9\n").map_err(|e| e.to_string())?;
    fs::write(dir.join("download-notes.md"), "临时笔记\n").map_err(|e| e.to_string())?;
    Ok(inventory_problems(dir, "v9.9.9"))
}

fn case_plugin_zip_named_wrong(dir: &Path) -> Result<Vec<String>, String> {
    fs::rename(
        dir.join(format!("{PLUGIN_PREFIX}v9.9.9.zip")),
        dir.join(format!("{PLUGIN_PREFIX}v9.9.8.zip")),
    )
    .map_err(|e| e.to_string())?;
    Ok(inventory_problems(dir, "v9.9.9"))
}

fn case_version_mismatch(_dir: &Path) -> Result<Vec<String>, String> {
    let text = "moonpub 0.4.55\n";
    if version_output_matches(text, "v9.9.9") {
        return Err("版本串判据把 moonpub 0.4.55 当成了 v9.9.9".to_string());
    }
    Ok(vec!["预期红：版本串不匹配".to_string()])
}

fn case_version_noise(_dir: &Path) -> Result<Vec<String>, String> {
    let text = "warning: something\nmoonpub 9.9.9\n";
    if !version_output_matches(text, "v9.9.9") {
        return Err("版本串判据不容忍前后噪声行".to_string());
    }
    Ok(vec![])
}

fn case_version_bare_tag(_dir: &Path) -> Result<Vec<String>, String> {
    if !version_output_matches("moonpub 9.9.9\n", "9.9.9") {
        return Err("tag 不带 v 时版本串判据失效".to_string());
    }
    Ok(vec![])
}

fn scenario_cases() -> Vec<Case> {
    vec![
        Case {
            name: "资产齐全 + 校验和一致 → 全对上",
            run: case_full_dir,
            expect_red: false,
        },
        Case {
            name: "少一个平台资产 → 点名缺哪个",
            run: case_missing_one,
            expect_red: true,
        },
        Case {
            name: "资产内容被改（上传截断的形状）→ sha256 不符",
            run: case_tampered_asset,
            expect_red: true,
        },
        Case {
            name: ".sha256 指向不存在的文件名 → 红",
            run: case_checksum_names_a_ghost,
            expect_red: true,
        },
        Case {
            name: ".sha256 的 hex 长度不足 → 判格式坏",
            run: case_malformed_checksum,
            expect_red: true,
        },
        Case {
            name: ".sha256 是空文件 → 红（不能当没有校验和）",
            run: case_empty_checksum,
            expect_red: true,
        },
        Case {
            name: "Windows 资产的真实形状（大写 hex + CRLF）→ 仍判一致",
            run: case_crlf_uppercase_checksum,
            expect_red: false,
        },
        Case {
            name: "多出未登记的资产 → 红",
            run: case_unexpected_extra,
            expect_red: true,
        },
        Case {
            name: "目录里放非资产文件 → 不算多出",
            run: case_stray_file_is_not_an_asset,
            expect_red: false,
        },
        Case {
            name: "插件包名里的 tag 写错 → 红",
            run: case_plugin_zip_named_wrong,
            expect_red: true,
        },
        Case {
            name: "--version 与 tag 不符 → 红",
            run: case_version_mismatch,
            expect_red: true,
        },
        Case {
            name: "--version 有前后噪声行 → 仍能判对",
            run: case_version_noise,
            expect_red: false,
        },
        Case {
            name: "tag 不带 v → 仍能判对",
            run: case_version_bare_tag,
            expect_red: false,
        },
    ]
}

fn selftest() -> i32 {
    let cases = scenario_cases();
    let mut failures = 0usize;
    println!("[release-smoke] SELFTEST：{} 个场景", cases.len());
    for case in &cases {
        match run_case(case) {
            Ok(true) => println!("  OK    {}", case.name),
            Ok(false) => {
                println!("  WRONG {}", case.name,);
                failures += 1;
            }
            Err(err) => {
                println!("  ERROR {}: {err}", case.name);
                failures += 1;
            }
        }
    }
    if failures > 0 {
        eprintln!(
            "[release-smoke] SELFTEST FAILED：{} 个场景未按预期反应",
            failures
        );
        return 1;
    }
    println!("[release-smoke] SELFTEST OK：{} 个场景全通过", cases.len());
    0
}

/// 建一份合成资产目录，跑场景，返回「是否按预期反应」。
fn run_case(case: &Case) -> Result<bool, String> {
    let dir = TempDir::new(&case_scrape_name(case.name))?;
    synth_release(dir.path(), "v9.9.9")?;
    let problems = (case.run)(dir.path())?;
    Ok(problems.is_empty() != case.expect_red)
}

/// 场景名里有中文与空格，临时目录名只取 ASCII 片段。
fn case_scrape_name(name: &str) -> String {
    let kept: String = name.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    if kept.is_empty() {
        "case".to_string()
    } else {
        kept
    }
}

fn main() {
    let argv: Vec<String> = env::args().skip(1).collect();
    match parse_args(&argv) {
        Ok(None) => {
            println!("{}", usage());
            process::exit(0);
        }
        Ok(Some(args)) if args.selftest => process::exit(selftest()),
        Ok(Some(args)) if args.list_assets => {
            print_assets(&args.tag);
            process::exit(0);
        }
        Ok(Some(args)) => process::exit(run(&args)),
        Err(err) => {
            eprintln!("[release-smoke] 输入错：{err}");
            eprintln!("{}", usage());
            process::exit(2);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expected_asset_list_is_the_eleven_shipped_names() {
        let names = expected_assets("v0.4.56");
        assert_eq!(names.len(), EXPECTED_ASSET_COUNT);
        assert!(names.contains(&"moonpub-linux-amd64.tar.gz".to_string()));
        assert!(names.contains(&"moonpub-linux-amd64.tar.gz.sha256".to_string()));
        assert!(names.contains(&"moonpub-windows-amd64.zip".to_string()));
        assert!(names.contains(&"moonpub-obsidian-plugin-v0.4.56.zip".to_string()));
        // Windows 是 zip，其余 tar.gz；不要把 zip 名写成 tar.gz。
        assert!(!names.contains(&"moonpub-windows-amd64.tar.gz".to_string()));
    }

    #[test]
    fn sha256_lines_accept_the_two_written_shapes() {
        let hex = "a".repeat(64);
        let (hash, name) =
            parse_sha256_line(&format!("{hex}  moonpub.tar.gz")).expect("two spaces");
        assert_eq!(hash, hex);
        assert_eq!(name, "moonpub.tar.gz");
        let (_, name) =
            parse_sha256_line(&format!("{hex} *moonpub.tar.gz")).expect("binary marker");
        assert_eq!(name, "moonpub.tar.gz");
        // 真实 Windows 资产的两个特征：大写 hex，行尾 CRLF（`lines()` 剔掉 `\r`）。
        let (hash, name) = parse_sha256_line(&format!("{}  moonpub.zip\r", hex.to_uppercase()))
            .expect("uppercase + CR");
        assert_eq!(hash, hex, "大写 hex 必须归一化，否则每次发版都假红");
        assert_eq!(name, "moonpub.zip");
        assert!(parse_sha256_line("deadbeef  moonpub.tar.gz").is_none());
        assert!(parse_sha256_line(&format!("{hex}  a b")).is_none());
        assert!(parse_sha256_line("").is_none());
    }

    #[test]
    fn version_output_needs_the_exact_minor_line_not_a_substring() {
        assert!(version_output_matches("moonpub 0.4.56\n", "v0.4.56"));
        assert!(version_output_matches("noise\nmoonpub 0.4.56\n", "0.4.56"));
        assert!(!version_output_matches("moonpub 0.4.5\n", "v0.4.56"));
        assert!(!version_output_matches("moonpub 0.4.560\n", "v0.4.56"));
        assert!(!version_output_matches("MoonPub 0.4.56\n", "v0.4.56"));
    }

    #[test]
    fn bare_version_only_strips_one_leading_v() {
        assert_eq!(bare_version("v0.4.56"), "0.4.56");
        assert_eq!(bare_version("0.4.56"), "0.4.56");
    }

    #[test]
    fn missing_args_are_input_errors_not_failures() {
        assert!(parse_args(&[]).is_err());
        assert!(parse_args(&["--tag".to_string(), "v1.0.0".to_string()]).is_err());
        assert!(parse_args(&["--tag".to_string()]).is_err());
        assert!(
            parse_args(&["--selftest".to_string()])
                .unwrap()
                .is_some_and(|a| a.selftest)
        );
        assert!(parse_args(&["--help".to_string()]).unwrap().is_none());
        // `--list-assets` 是查表不是对账，但表本身按 tag 命名，所以缺 tag 仍是输入错。
        assert!(parse_args(&["--list-assets".to_string()]).is_err());
        assert!(
            parse_args(&[
                "--tag".to_string(),
                "v1.0.0".to_string(),
                "--list-assets".to_string(),
            ])
            .unwrap()
            .is_some_and(|a| a.list_assets)
        );
    }

    /// 场景表完备性：每条都按预期反应，且红/绿两侧都有足够数量。
    /// 两个下限不是为了数字好看：表驱动最容易受的两伤是「整表被换成空表」与
    /// 「一半场景的方向被改掉」，前者被总数下限挡，后者要么当场「未按预期反应」，
    /// 要么把某一侧压到下限以下。名字去重那行守的是第三种伤：两条同名场景，
    /// 临时目录与日志都会看起来只跑了一条。
    #[test]
    fn selftest_scenarios_all_react_as_expected() {
        let cases = scenario_cases();
        assert!(
            cases.len() >= 12,
            "场景太少等于没有负向覆盖：{}",
            cases.len()
        );
        let mut names: Vec<&str> = cases.iter().map(|c| c.name).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), cases.len(), "场景名重复，有一条不会被单独跑到");
        let mut red = 0usize;
        for case in &cases {
            let ok = run_case(case).expect("scenario ran");
            assert!(ok, "{} 未按预期反应", case.name);
            if case.expect_red {
                red += 1;
            }
        }
        let green = cases.len() - red;
        assert!(red >= 7, "红场景太少：{red}");
        assert!(
            green >= 5,
            "绿场景太少：{green}（全删好形态，一把恒红的尺也能跑绿）"
        );
    }

    /// 临时目录不泄漏 —— 直接量「自己那一个」，不去数全局计数。
    /// 数全局会被并行跑的其它测试干扰（同一进程的另一个线程正在建/删自己的目录，
    /// before/after 就会不等）——那是一条随机红的测试，守不住任何东西。真正要守的是
    /// 两件具体的事：离开作用域真删了，同名两次不共用一个目录。
    #[test]
    fn temp_dir_is_removed_on_drop_and_is_never_shared() {
        let dir = TempDir::new("drop-probe").expect("temp dir");
        let path = dir.path().to_path_buf();
        fs::write(path.join("f"), "x").expect("write inside");
        assert!(path.is_dir(), "TempDir::new 没真的建出目录");
        drop(dir);
        assert!(!path.exists(), "离开作用域没删掉目录：{}", path.display());

        // 只带 pid 不够：`cargo test` 里同一个进程的多个线程跳同一条场景会算出
        // 同一个目录，于是开工前那句清理会删掉另一个线程正在用的现场。
        let a = TempDir::new("same-name").expect("a");
        let b = TempDir::new("same-name").expect("b");
        assert_ne!(a.path(), b.path(), "同名场景共用了同一个临时目录");
        let pa = a.path().to_path_buf();
        let pb = b.path().to_path_buf();
        drop(a);
        assert!(!pa.exists() && pb.is_dir(), "删一个不能连带删另一个的现场");
        drop(b);
        assert!(!pb.exists(), "第二个目录没清掉：{}", pb.display());
    }
}
