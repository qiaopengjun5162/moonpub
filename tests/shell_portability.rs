//! Shell 脚本可移植性契约。
//!
//! 本仓库每个脚本的 shebang 都是 `#!/usr/bin/env bash`。在一台没装 Homebrew bash
//! 的 macOS 上，`bash` 会解析到系统自带的 `/bin/bash`，那是 **3.2.57**（Apple 因为
//! GPL v3 的授权问题停在 2007 年的 3.2）。它和 bash 5.x 有一处专门咬门禁的差异：
//! 双引号里 `$name` 紧贴多字节字符时，3.2 会把那个字符的首字节算进变量名。
//!
//! 实测（本机 macOS，`/bin/bash` 3.2.57 对 `bash` 5.3.20）：
//!
//! ```text
//! /bin/bash -c 'set -u; n=x; echo "$n：ok"'    → unbound variable（名字尾部带 0xEF），rc=127
//! /bin/bash -c 'set -u; n=x; echo "${n}：ok"'  → n：ok，rc=0
//! bash      -c 'set -u; n=x; echo "$n：ok"'    → n：ok，rc=0（5.x 无此问题）
//! /bin/bash -c 'set -u; set -- a; echo "$1："' → a：ok（数字名在第一个非数字处终止，不受影响）
//! ```
//!
//! 为什么值得一条门禁：中招的行几乎全在**报错路径**上（`echo "FAIL: $x，…"`），于是
//! 脚本恰好在「需要解释自己为什么红」的那一行先崩掉，把设计好的退出码换成 127，一行
//! 人话都不留。2026-12-14 给 `mutants.sh` 写 `--selftest` 时用 stripped PATH 撞出来，
//! 完整现场见 [docs/ENGINEERING_LESSONS_ZH.md](../docs/ENGINEERING_LESSONS_ZH.md)。
//!
//! 边界（别把这两条测试当成什么）：
//! - 字节扫描只覆盖「变量紧贴非 ASCII」这一种 3.2 陷阱，不是完整的 bash 版本兼容
//!   检查（`local -n`、关联数组、`&>` 之类都能绕过它）；它也不追踪引号状态，
//!   所以单引号里的 `$n：` 会被误报（过近似，往安全方向偏）；
//! - `/bin/bash -n` 那条在 Linux runner 上跑的是 bash 5.x，只证明语法能过，
//!   **证明不了 3.2 兼容**——3.2 的真实覆盖只有 macOS 本地。所以两条都要留：
//!   扫描是平台无关的那一半，`-n` 是顺手能跑的那一半。

use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// 被检查的脚本：全仓维护用 `.sh` 与 `.githooks/` 下的 hook（hook 同样是 env bash）；
/// 历史取证快照 `writing/assets/` 与构建/缓存目录不在维护脚本范围内。
fn is_excluded_dir(name: &str) -> bool {
    matches!(
        name,
        ".git" | "target" | "node_modules" | ".agents" | ".moonpub" | ".workbuddy-ai" | ".qoder"
    )
}

fn collect_shell_scripts(root: &Path, dir: &Path, out: &mut Vec<PathBuf>) {
    let rel = dir.strip_prefix(root).unwrap_or(dir);
    if rel.starts_with(Path::new("writing").join("assets")) {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            let name = entry.file_name();
            if name.to_str().is_some_and(is_excluded_dir) {
                continue;
            }
            collect_shell_scripts(root, &path, out);
            continue;
        }
        if !file_type.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let is_sh = path.extension().and_then(|ext| ext.to_str()) == Some("sh");
        let is_hook = rel.starts_with(".githooks") && !name.ends_with(".sample");
        if is_sh || is_hook {
            out.push(path);
        }
    }
}

fn shell_scripts() -> Vec<PathBuf> {
    let root = root();
    let mut out = Vec::new();
    collect_shell_scripts(&root, &root, &mut out);
    out.sort();
    out
}

fn is_name_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_'
}

fn is_name_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// 这行里有没有 `$name` 直接贴着非 ASCII 字节（应写成 `${name}`）。
///
/// 按字节判定而不是按 `char`：要匹配的是「3.2 在单字节假设下会把哪个字节算进名字」，
/// 与当前 locale 无关；用 `char` 反而会让同一段代码在不同 locale 下给出不同结论。
fn has_bare_variable_before_multibyte(line: &[u8]) -> bool {
    let mut i = 0;
    while i + 1 < line.len() {
        if line[i] == b'$' && is_name_start(line[i + 1]) {
            let mut j = i + 1;
            while j < line.len() && is_name_char(line[j]) {
                j += 1;
            }
            if j < line.len() && line[j] >= 0x80 {
                return true;
            }
            i = j;
        } else {
            i += 1;
        }
    }
    false
}

/// 注释行跳过：注释不会被执行，把它算成违例只会逼人把真话从注释里删掉。
/// 缩进注释也算，所以取「首个非空白字节」而不是「首字节」。
fn is_comment(line: &[u8]) -> bool {
    let first = line
        .iter()
        .find(|&b| !matches!(b, b' ' | b'\t' | b'\r'))
        .copied();
    first == Some(b'#')
}

fn scan(path: &Path) -> Vec<(usize, String)> {
    let Ok(bytes) = std::fs::read(path) else {
        return Vec::new();
    };
    bytes
        .split(|b| *b == b'\n')
        .enumerate()
        .filter(|(_, line)| !is_comment(line) && has_bare_variable_before_multibyte(line))
        .map(|(idx, line)| (idx + 1, String::from_utf8_lossy(line).trim().to_owned()))
        .collect()
}

#[test]
fn variable_next_to_multibyte_punctuation_is_braced() {
    let mut bad = Vec::new();
    for path in shell_scripts() {
        for (line, text) in scan(&path) {
            let rel = path.strip_prefix(root()).unwrap_or(path.as_path());
            bad.push(format!("{}:{line}: {text}", rel.display()));
        }
    }
    assert!(
        bad.is_empty(),
        "变量紧贴全角标点却没写大括号，/bin/bash 3.2 会把首字节算进变量名：\n{}",
        bad.join("\n")
    );
}

/// 判据的判据：上面那条测试用的模式必须真的能分辨对错。
///
/// 一个恒真的扫描器和没有扫描器一样，只是它在 CI 里看起来像一道门禁。这里把
/// 「该报的报了、不该报的没报」钉死，包括两个容易被写错的方向：`${n}`（正确写法）
/// 与 `$1：`（数字位置参数，3.2 下不受影响）。
#[test]
fn the_pattern_distinguishes_right_from_wrong() {
    for must_flag in [
        "echo \"  FAIL  $name：期望 $want\" >&2",
        "echo \"退出码 $status，却没写出存活\"",
        "echo \"（退出码 ${tool_status}）与 $tool_status）等价吗\"",
        "echo \"已有记录（$OPS_DIR）：\"",
        "printf '%s\\n' \"$_x，\"",
        // 单引号里的变量不会被展开，严格说这一行不该报。扫描器**故意不管引号状态**：
        // 它是过近似，多报的代价是让人在无副作用的地方加个大括号（无害），而引号状态机
        // 要处理嵌套、`\"`、`$( )` 里的重开——那一层复杂度本身没法用同样强度自证。
        // 把它放进 must_flag 是为了钉住这个取舍：谁将来加了半套引号追踪，这里会红。
        "echo '单引号里 $n：不会被展开，但仍会被报（已过近似）'",
    ] {
        assert!(
            has_bare_variable_before_multibyte(must_flag.as_bytes()),
            "这一行本该报违例却没报，扫描器已经瞎了：{must_flag}"
        );
    }
    for must_pass in [
        "echo \"  FAIL  ${name}：期望 ${want}\" >&2",
        "echo \"（退出码 ${tool_status}）\"",
        "echo \"$1：位置参数在 3.2 下不受影响\"",
        "echo \"$n 后面是空格\"",
        "echo \"$n\"",
    ] {
        assert!(
            !has_bare_variable_before_multibyte(must_pass.as_bytes()),
            "这一行不该报违例，否则大家会开始往 # 里藏真话：{must_pass}"
        );
    }
    // 注释跳过必须按「首个非空白字节」，不能只认顶格的 `#`：缩进注释里的例子
    // 被当成代码报错后，唯一能让测试变绿的做法就是把注释删掉。
    assert!(is_comment("    # echo \"$n：\"".as_bytes()));
    assert!(is_comment("# echo \"$n：\"".as_bytes()));
    assert!(!is_comment("\techo \"$n：\"".as_bytes()));
}

/// 扫描器自检：它必须真的读到了东西，否则 `bad.is_empty()` 只是路径写错的同义词。
#[test]
fn the_scanner_actually_reads_shell_scripts() {
    let files = shell_scripts();
    let lines: usize = files
        .iter()
        .map(|p| {
            std::fs::read(p)
                .map(|b| b.iter().filter(|&&c| c == b'\n').count())
                .unwrap_or(0)
        })
        .sum();
    assert!(
        files.len() >= 13,
        "只扫到 {} 个 shell 脚本，scripts/ 或 .githooks/ 的筛选条件出问题了",
        files.len()
    );
    // 判定逻辑迁进 src/bin/*.rs 后，每个脚本只剩几行薄转发壳，不能再拿旧的
    // 全量行数下界当自检；改成按文件数的相对下界，路径漂了或文件读空都会红。
    assert!(
        lines >= files.len() * 3,
        "只扫到 {lines} 行脚本内容（{} 个文件），扫描器可能读错了路径",
        files.len()
    );
    // mutants.sh 一定在清单里：这条分支的由来就是它，清单里没有它说明 glob 漂了。
    assert!(
        files.iter().any(|p| p.ends_with("mutants.sh")),
        "扫描清单里没有 scripts/mutants.sh"
    );
}

/// 系统 bash 必须能解析每个脚本。
///
/// macOS 上这一步就是 3.2 的语法检查；Linux / CI 上 `/bin/bash` 是 5.x，只证明
/// 语法能过（3.2 独有的写法它抓不到，那由上面的字节扫描负责）。
#[test]
fn system_bash_can_parse_every_script() {
    let system = Path::new("/bin/bash");
    if !system.exists() {
        // 没有 /bin/bash 的平台（如纯 msys 环境）：这条检查无对象，跳过但不假装通过过。
        eprintln!("跳过：本平台没有 /bin/bash");
        return;
    }
    for path in shell_scripts() {
        let out = Command::new(system)
            .arg("-n")
            .arg(&path)
            .output()
            .unwrap_or_else(|e| panic!("无法执行 {} -n: {e}", system.display()));
        assert!(
            out.status.success(),
            "/bin/bash -n 解析失败（{}）：{}",
            path.file_name().and_then(|n| n.to_str()).unwrap_or("?"),
            String::from_utf8_lossy(&out.stderr)
        );
    }
}
