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

/// 自测场景：`setup` 只负责把合成目录改成这个场景声称的形状，**判定与期望都不在它手里**。
///
/// 这三件事必须分开。原版本里 `case_*` 既造现场又算原因列表，`run_case` 只看「返回的列表
/// 空不空」，于是把整个函数换成 `Ok(vec![])` 或 `Ok(vec!["xyzzy".into()])` 也能让那条场景
/// 打印 OK —— 首轮 scoped 变异 30 条存活里有 20 条是这个形状。现在 `setup` 只返回
/// `Result<(), String>`，判定由 `run_case` 走真实的 `collect_problems`，期望由 `expect`
/// 逐条点名：把 `setup` 换成空操作会让目录退回「什么都没造」，红场景凑不出期望的原因，
/// 绿场景也拿不到 `synth_release` 的 11 个资产，两侧都会当场变红。
struct Case {
    name: &'static str,
    /// 本场景对账用的 tag；带 `v` 与不带 `v` 两种形状都要活（`bare_version`）。
    tag: &'static str,
    setup: fn(&Path) -> Result<(), String>,
    /// 期望的原因列表：条数必须相等，且每条片段都要被某一条原因包含。空 = 必须全绿。
    /// 只写「方向」不够 —— 那样「报了一条不相干的原因」也算通过。
    expect: &'static [&'static str],
}

/// 场景表统一用的 tag；只有 `case_version_bare_tag` 自己给一个不带 `v` 的。
const CASE_TAG: &str = "v9.9.9";

/// 版本串探针的文件名。`run_case` 只在它真的存在时才带上 `--version-file`，所以「这个
/// 场景有没有造这一件现场」本身就是场景声明的一部分，不用另外加字段。
const VERSION_PROBE: &str = "version.txt";

fn case_full_dir(dir: &Path) -> Result<(), String> {
    synth_release(dir, CASE_TAG)
}

fn case_missing_one(dir: &Path) -> Result<(), String> {
    synth_release(dir, CASE_TAG)?;
    // 归档与它的 `.sha256` 一起删：只删归档会把现场混成「校验和指向不存在的文件」，
    // 那是 `case_checksum_names_a_ghost` 负责的红，两条场景各量各的轴。
    let archive = archive_name("macos-arm64");
    fs::remove_file(dir.join(&archive)).map_err(|e| e.to_string())?;
    fs::remove_file(dir.join(format!("{archive}.sha256"))).map_err(|e| e.to_string())
}

fn case_tampered_asset(dir: &Path) -> Result<(), String> {
    synth_release(dir, CASE_TAG)?;
    let target = dir.join(archive_name("linux-amd64"));
    fs::write(&target, "silently truncated upload\n").map_err(|e| e.to_string())
}

fn case_checksum_names_a_ghost(dir: &Path) -> Result<(), String> {
    synth_release(dir, CASE_TAG)?;
    let record = dir.join(format!("{}.sha256", archive_name("linux-arm64")));
    fs::write(
        &record,
        format!(
            "{}  moonpub-nonexistent.tar.gz\n",
            sha256_of(&dir.join(archive_name("linux-arm64"))).map_err(|e| e.to_string())?
        ),
    )
    .map_err(|e| e.to_string())
}

fn case_malformed_checksum(dir: &Path) -> Result<(), String> {
    synth_release(dir, CASE_TAG)?;
    let record = dir.join(format!("{}.sha256", archive_name("macos-amd64")));
    fs::write(&record, "deadbeef  moonpub-macos-amd64.tar.gz\n").map_err(|e| e.to_string())
}

fn case_empty_checksum(dir: &Path) -> Result<(), String> {
    synth_release(dir, CASE_TAG)?;
    let record = dir.join(format!("{}.sha256", archive_name("windows-amd64")));
    fs::write(&record, "\n").map_err(|e| e.to_string())
}

/// 真实资产里的 Windows 形状：`Out-File -Encoding ASCII` 写的是 CRLF，`Get-FileHash`
/// 给出的是大写 hex（2026-12-17 对 v0.4.56 实测：`moonpub-windows-amd64.zip.sha256`
/// 以 `\r\n` 结尾，而 `shasum -a 256 -c` 会被那个 `\r` 噎住报「No such file or directory」）。
/// 对账器必须认这种形状，否则每次发版都在真实数据上恒红 —— 而恒红的门禁会被绕过。
fn case_crlf_uppercase_checksum(dir: &Path) -> Result<(), String> {
    synth_release(dir, CASE_TAG)?;
    let archive = archive_name("windows-amd64");
    let hash = sha256_of(&dir.join(&archive))
        .map_err(|e| e.to_string())?
        .to_uppercase();
    fs::write(
        dir.join(format!("{archive}.sha256")),
        format!("{hash}  {archive}\r\n"),
    )
    .map_err(|e| e.to_string())
}

fn case_unexpected_extra(dir: &Path) -> Result<(), String> {
    synth_release(dir, CASE_TAG)?;
    fs::write(dir.join("moonpub-plan9-amd64.tar.gz"), "nope\n").map_err(|e| e.to_string())
}

/// 「多出」判据的反面：下载目录里顺手放个非资产文件，不能也算红。没这条场景，
/// 把筛选条件误写成「任何不在名单里的文件都算资产」也能把上面那场景跑绿。
/// 文件名刻意避开 `version.txt`：那是版本探针的保留名，混用会让两条场景互相干扰。
fn case_stray_file_is_not_an_asset(dir: &Path) -> Result<(), String> {
    synth_release(dir, CASE_TAG)?;
    fs::write(dir.join("release-notes.md"), "临时笔记\n").map_err(|e| e.to_string())?;
    fs::write(dir.join("local-hashes.txt"), "顺手放的\n").map_err(|e| e.to_string())
}

fn case_plugin_zip_named_wrong(dir: &Path) -> Result<(), String> {
    synth_release(dir, CASE_TAG)?;
    fs::rename(
        dir.join(format!("{PLUGIN_PREFIX}v9.9.9.zip")),
        dir.join(format!("{PLUGIN_PREFIX}v9.9.8.zip")),
    )
    .map_err(|e| e.to_string())
}

/// 版本串那三条场景现在都走 `collect_problems`：写探针文件，让真实判据去读。原来是
/// 场景自己调 `version_output_matches` 再手工拼一条原因 —— 那样「判据被掏空」与「判据
/// 正确地判出不匹配」在场景输出上长得一样（首轮 `493:5` / `501:5` 两条 `-> Ok(vec![])`
/// 存活就是这条路）。
fn case_version_mismatch(dir: &Path) -> Result<(), String> {
    synth_release(dir, CASE_TAG)?;
    fs::write(dir.join(VERSION_PROBE), "moonpub 0.4.55\n").map_err(|e| e.to_string())
}

fn case_version_noise(dir: &Path) -> Result<(), String> {
    synth_release(dir, CASE_TAG)?;
    fs::write(
        dir.join(VERSION_PROBE),
        "warning: something\nmoonpub 9.9.9\n",
    )
    .map_err(|e| e.to_string())
}

fn case_version_bare_tag(dir: &Path) -> Result<(), String> {
    synth_release(dir, "9.9.9")?;
    fs::write(dir.join(VERSION_PROBE), "moonpub 9.9.9\n").map_err(|e| e.to_string())
}

fn scenario_cases() -> Vec<Case> {
    vec![
        Case {
            name: "资产齐全 + 校验和一致 → 全对上",
            tag: CASE_TAG,
            setup: case_full_dir,
            expect: &[],
        },
        Case {
            name: "少一个平台资产 → 点名缺哪个",
            tag: CASE_TAG,
            setup: case_missing_one,
            expect: &[
                "缺资产 moonpub-macos-arm64.tar.gz",
                "缺资产 moonpub-macos-arm64.tar.gz.sha256",
            ],
        },
        Case {
            name: "资产内容被改（上传截断的形状）→ sha256 不符",
            tag: CASE_TAG,
            setup: case_tampered_asset,
            expect: &[
                "moonpub-linux-amd64.tar.gz 的 sha256 与 moonpub-linux-amd64.tar.gz.sha256 不符",
            ],
        },
        Case {
            name: ".sha256 指向不存在的文件名 → 红",
            tag: CASE_TAG,
            setup: case_checksum_names_a_ghost,
            expect: &[
                "moonpub-linux-arm64.tar.gz.sha256 指向 moonpub-nonexistent.tar.gz，但同目录没有这个文件",
            ],
        },
        Case {
            name: ".sha256 的 hex 长度不足 → 判格式坏",
            tag: CASE_TAG,
            setup: case_malformed_checksum,
            expect: &["moonpub-macos-amd64.tar.gz.sha256 格式不合预期"],
        },
        Case {
            name: ".sha256 是空文件 → 红（不能当没有校验和）",
            tag: CASE_TAG,
            setup: case_empty_checksum,
            expect: &["moonpub-windows-amd64.zip.sha256 里没有一行内容"],
        },
        Case {
            name: "Windows 资产的真实形状（大写 hex + CRLF）→ 仍判一致",
            tag: CASE_TAG,
            setup: case_crlf_uppercase_checksum,
            expect: &[],
        },
        Case {
            name: "多出未登记的资产 → 红",
            tag: CASE_TAG,
            setup: case_unexpected_extra,
            expect: &["多出未登记的资产 moonpub-plan9-amd64.tar.gz"],
        },
        Case {
            name: "目录里放非资产文件 → 不算多出",
            tag: CASE_TAG,
            setup: case_stray_file_is_not_an_asset,
            expect: &[],
        },
        Case {
            name: "插件包名里的 tag 写错 → 红",
            tag: CASE_TAG,
            setup: case_plugin_zip_named_wrong,
            expect: &[
                "缺资产 moonpub-obsidian-plugin-v9.9.9.zip",
                "多出未登记的资产 moonpub-obsidian-plugin-v9.9.8.zip",
            ],
        },
        Case {
            name: "--version 与 tag 不符 → 红",
            tag: CASE_TAG,
            setup: case_version_mismatch,
            expect: &["里没有 `moonpub 9.9.9` 这一行"],
        },
        Case {
            name: "--version 有前后噪声行 → 仍能判对",
            tag: CASE_TAG,
            setup: case_version_noise,
            expect: &[],
        },
        Case {
            name: "tag 不带 v → 仍能判对",
            tag: "9.9.9",
            setup: case_version_bare_tag,
            expect: &[],
        },
    ]
}

/// 跑一张场景表，返回 `(没按预期反应的条数, 逐条输出行)`。
///
/// 表是入参而不是写死在这里：这样测试才能递进一条被改坏的期望，证明计数与判定真的会
/// 动。首轮 `607:5: replace run_case -> Result<bool, String> with Ok(true)` 就是这样存活
/// 的 —— 矩阵全绿时 `run_case` 的返回值根本没人在数。
fn run_matrix(cases: &[Case]) -> (usize, Vec<String>) {
    let mut failed = 0usize;
    let mut lines: Vec<String> = Vec::new();
    for case in cases {
        match run_case(case) {
            Ok(true) => lines.push(format!("  OK    {}", case.name)),
            Ok(false) => {
                lines.push(format!("  WRONG {}", case.name));
                failed += 1;
            }
            Err(err) => {
                lines.push(format!("  ERROR {}: {err}", case.name));
                failed += 1;
            }
        }
    }
    (failed, lines)
}

/// 失败条数到进程退码的换算。单独成一个函数，是为了让「有失败却退 0」可断言 ——
/// 首轮 `594:17: replace > with < in selftest` 存活，就是因为那几行只在矩阵 already
/// 全绿时被执行过一遍，反向形状从没喂进去过。
fn selftest_code(failed: usize) -> i32 {
    i32::from(failed > 0)
}

fn selftest() -> i32 {
    let cases = scenario_cases();
    println!("[release-smoke] SELFTEST：{} 个场景", cases.len());
    let (failed, lines) = run_matrix(&cases);
    for line in &lines {
        println!("{line}");
    }
    if failed == 0 {
        println!("[release-smoke] SELFTEST OK：{} 个场景全过", cases.len());
    } else {
        eprintln!("[release-smoke] SELFTEST FAILED：{failed} 个场景未按预期反应");
    }
    selftest_code(failed)
}

/// 建现场、跑真实判据、比对期望：三段都在 harness 里，场景函数无权自己的结论。
fn run_case(case: &Case) -> Result<bool, String> {
    let dir = TempDir::new(&case_scrape_name(case.name))?;
    (case.setup)(dir.path())?;
    let version = dir.path().join(VERSION_PROBE);
    let problems = collect_problems(&Args {
        tag: case.tag.to_string(),
        assets_dir: Some(dir.path().to_path_buf()),
        version_file: version.is_file().then_some(version),
        selftest: false,
        list_assets: false,
    });
    Ok(case_matches(case, &problems))
}

/// 一条场景算不算「按预期反应」：条数相等，且每条期望片段都被点名。
///
/// 两个条件缺一不可：只校条数，「报了一条不相干的原因」也算过；只校片段，
/// 「顺带多报一条」也算过。首轮存活的那 20 条就是这两面各自失守的形状。
fn case_matches(case: &Case, problems: &[String]) -> bool {
    problems.len() == case.expect.len()
        && case
            .expect
            .iter()
            .all(|want| problems.iter().any(|p| p.contains(want)))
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

    /// 场景表完备性：每条都按预期反应，且红/绿两侧的数量钉死。
    /// 条数不是下限：「整表被删一条」与「一条场景的方向被翻掉」在 `>= 12` 这种写法
    /// 上都能照绿（13 条删一条还剩 12）。名字去重守的是第三种伤：两条同名场景，
    /// 临时目录与日志都会看起来只跑了一条。最后一段校期望片段不重复：两条场景共用
    /// 同一个片段，其中一条必然是空壳。
    #[test]
    fn selftest_scenarios_all_react_as_expected() {
        let cases = scenario_cases();
        let mut names: Vec<&str> = cases.iter().map(|c| c.name).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), cases.len(), "场景名重复，有一条不会被单独跑到");
        let (failed, lines) = run_matrix(&cases);
        assert_eq!(failed, 0, "有场景未按预期反应：{lines:?}");
        assert_eq!(lines.len(), cases.len(), "输出行数与场景数不等");
        assert_eq!(
            cases.len(),
            13,
            "场景表条数漂移：增删场景要同时写明它守的是哪种输入"
        );
        let red = cases.iter().filter(|c| !c.expect.is_empty()).count();
        let green = cases.len() - red;
        assert_eq!(red, 8, "红场景条数漂移：有一条的方向被翻掉了");
        assert_eq!(
            green, 5,
            "绿场景条数漂移（全删好形态，一把恒红的尺也能跑绿）"
        );
        // 每条红场景的期望片段都不得与另一条完全相同：否则「同一条原因把两条场景
        // 都点亮」这种搭便车形状永远查不出来。
        let mut frags: Vec<&str> = cases
            .iter()
            .flat_map(|c| c.expect.iter().copied())
            .collect();
        frags.sort();
        let before = frags.len();
        frags.dedup();
        assert_eq!(
            frags.len(),
            before,
            "两条场景复用了同一个期望片段，其中一条是空壳"
        );
    }

    /// 「场景被掏空」必须当场可见：把 `setup` 换成空操作（正是首轮那 20 条存活的共同
    /// 形状 —— `replace case_* -> ... with Ok(常量)`），矩阵得报 WRONG。
    /// 这条测试不依赖具体场景内容，守的是「判定在 harness 手里」这个结构：一旦哪天
    /// 又把判定交回 `setup` 自己（返回原因列表），这条会先红。
    #[test]
    fn a_gutted_setup_is_reported_as_wrong() {
        let gutted_red = || Case {
            name: "红场景被掏空",
            tag: CASE_TAG,
            setup: |_| Ok(()),
            expect: &["缺资产 moonpub-macos-arm64.tar.gz"],
        };
        let gutted_green = || Case {
            name: "绿场景被掏空",
            tag: CASE_TAG,
            setup: |_| Ok(()),
            expect: &[],
        };
        let (failed, lines) = run_matrix(&[gutted_red(), gutted_green()]);
        assert_eq!(
            failed, 2,
            "setup 被换成空操作仍然全绿：判定没走真实判据：{lines:?}"
        );
        assert!(lines.iter().all(|l| l.contains("WRONG")), "{lines:?}");
    }

    /// 判定本体的四种「不算过」形状，逐个反向钉。只递正向输入的话，条数比较
    /// 被放宽成 `>=` / `<=` 与合取被放宽成析取都能照绿。
    #[test]
    fn case_matches_rejects_each_way_of_being_wrong() {
        let case = Case {
            name: "两条红场景",
            tag: CASE_TAG,
            setup: case_full_dir,
            expect: &["点名 A", "点名 B"],
        };
        let named = vec!["点名 A 的话".to_string(), "点名 B 的话".to_string()];
        assert!(case_matches(&case, &named), "两条都对上反而判不过");
        // 1) 少一条：某个轴被漏掉了。
        assert!(!case_matches(&case, &["点名 A 的话".to_string()]));
        // 2) 多一条不相干的原因：条数比较被放宽成 `>=` 就会放过。
        let mut extra = named.clone();
        extra.push("顺手多报的一条".to_string());
        assert!(!case_matches(&case, &extra), "多报一条不相干原因仍判通过");
        // 3) 条数对但话不对：期望片段的 any() 被掏空就放过。
        assert!(
            !case_matches(
                &case,
                &["点名 A 的话".to_string(), "完全不相干".to_string()]
            ),
            "条数对上就算过：期望片段根本没被校"
        );
        // 4) 一条原因同时命中两个片段、剩下的不相干：条数放宽成 <= 就放过。
        assert!(
            !case_matches(&case, &["点名 A 与点名 B 都在这一条".to_string()]),
            "一条原因顶两个期望片段，就把少报的那条盖住了"
        );
        // 5) 绿场景（期望为空）收到任何原因都该红；合取被改成析取则不会。
        let green = Case {
            name: "绿场景",
            tag: CASE_TAG,
            setup: case_full_dir,
            expect: &[],
        };
        assert!(case_matches(&green, &[]));
        assert!(
            !case_matches(&green, &["任何一条".to_string()]),
            "绿场景收到原因仍判通过：长度比较或合取被改坏了"
        );
    }

    /// 矩阵 runner 自己必须能发现「期望被翻掉」。首轮 `607:5: replace run_case ->
    /// Result<bool, String> with Ok(true)` 存活，就是因为真矩阵全绿时计数根本不动。
    #[test]
    fn run_matrix_notices_a_flipped_expectation() {
        let good = || Case {
            name: "好场景",
            tag: CASE_TAG,
            setup: case_full_dir,
            expect: &[],
        };
        let flipped = || Case {
            name: "期望被翻掉",
            tag: CASE_TAG,
            setup: case_full_dir,
            expect: &["绝不会出现的片段"],
        };
        let (failed, lines) = run_matrix(&[good(), flipped()]);
        assert_eq!(failed, 1, "计数器不动：run_case 或 failed += 1 被掏空了");
        assert_eq!(lines.len(), 2, "有一条场景没被打印：{lines:?}");
        assert!(lines[0].contains("  OK  "), "第一条本该过：{}", lines[0]);
        assert!(
            lines[1].contains("WRONG"),
            "第二条该被点名 WRONG：{}",
            lines[1]
        );
        let (clean, clean_lines) = run_matrix(&[good()]);
        assert_eq!(clean, 0, "全过的表被报成有失败");
        assert_eq!(clean_lines.len(), 1);
    }

    /// `Err` 分支的计数器同样得有人执行。改造后第二轮 123 个变异体只剩这一处存活：
    /// `638:24` 的 `failed += 1` 换成 `*=`（0 × 1 还是 0）或 `-=`（debug 下减到负数
    /// panic）都不让任何测试变红 —— 因为真矩阵里每条 `setup` 都建得出现场，那行代码
    /// 在整个测试集中从未跑过。而「矩阵把建现场的错误静默算成通过」正是最坏的失效形状：
    /// `--selftest` 会打印一堆 ERROR 却退 0，CI 拿到绿灯。
    ///
    /// 这条同时钉住输出行必须带上原因文本：`lines.push` 漏掉 `{err}` 时，红了也查不出是
    /// 哪一步坏了，那与静默通过只差一条日志。
    #[test]
    fn a_failing_setup_is_counted_and_named() {
        let broken = || Case {
            name: "建现场失败",
            tag: CASE_TAG,
            setup: |_| Err("注入的建现场失败".to_string()),
            expect: &[],
        };
        let (failed, lines) = run_matrix(&[broken()]);
        assert_eq!(failed, 1, "ERROR 分支没被计数：有场景根本没跑却报全绿");
        assert_eq!(lines.len(), 1, "一条场景都没打印：{lines:?}");
        assert!(
            lines[0].contains("ERROR") && lines[0].contains("注入的建现场失败"),
            "错误分支既没点名也没带出原因：{}",
            lines[0]
        );
    }

    /// 失败条数到退码的换算：`0 → 0`、`任意正数 → 1`。没有这层，“有场景失败却退 0”
    /// 与「退码永远 0」在 stdout 上长得一样。
    #[test]
    fn selftest_code_maps_any_failure_to_one() {
        assert_eq!(selftest_code(0), 0);
        assert_eq!(selftest_code(1), 1);
        assert_eq!(selftest_code(7), 1);
    }

    /// `usage()` 里必须把每个 flag 与三个退出码都说清：它是用户唯一能拿到的
    /// 契约，也是首轮 `316:5` 两条存活的直接目标。
    #[test]
    fn usage_names_every_flag_and_the_exit_codes() {
        let text = usage();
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
            assert!(text.contains(must), "usage 里少了 {must}：{text}");
        }
    }

    /// 临时目录名的抽取规则：只留 ASCII 字母数字，全非 ASCII 时退回 `case`。
    /// 首轮 `615:5` 两条存活（整函数换成 `String::new()` / `"xyzzy".into()`）就是
    /// 因为没有任何测试看过这个函数的返回值。
    #[test]
    fn case_scrape_name_keeps_only_ascii_alnum() {
        assert_eq!(case_scrape_name("资产齐全 abc-1 目录"), "abc1");
        assert_eq!(case_scrape_name("ASCII only 123"), "ASCIIonly123");
        assert_eq!(case_scrape_name("全是中文"), "case");
        // 真表里每条场景名都能抽出非空片段，否则临时目录会退化成同一个前缀。
        for case in scenario_cases() {
            assert!(
                !case_scrape_name(case.name).is_empty(),
                "场景名「{}」抽不出任何 ASCII 片段",
                case.name
            );
        }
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
