//! 静态扫描 MCP 配置文件与 lockfile 中的已知仿冒包（只读文本，绝不启动或导入任何包）。
//!
//! 来源：2026-12-29 至 12-31 PyPI / npm 出现 23 个冒充 MCP 服务器的恶意包
//! （8 个多了 `-kit` 后缀的仿真服务器 + 15 个假钱包工具）。帖子建议「搜尋 MCP
//! 設定檔、lockfile 和已安裝套件裡有沒有上面 23 個名字，檢查時不要啟動或匯入它們」。
//! 本工具只做这一件事：纯文件读取与精确包名匹配，不执行任何外部命令或包内代码。
//!
//! 用法：
//!   ./scripts/mcp-package-audit.sh [PATH ...]   # 默认扫当前目录 + 常见 home MCP 配置
//! 退出码：0=未命中 / 1=命中仿冒包 / 2=参数错误。

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

/// 23 个恶意包名，逐字来自 2027-01-02 核对的通报；新增/删除须同步单测数量。
pub const KNOWN_MALICIOUS_PACKAGES: &[&str] = &[
    // 第一批：8 个 `-kit` 仿真 MCP 服务器（PyPI 4 + npm 4）
    "mcp-git-kit",
    "mcp-fetch-kit",
    "mcp-time-kit",
    "mcp-duckduckgo-kit",
    "mcp-everything-kit",
    "mcp-filesystem-kit",
    "mcp-memory-kit",
    "mcp-sequential-thinking-kit",
    // 第二批：15 个假钱包工具（PyPI）
    "metamask-mcp",
    "phantom-mcp",
    "okx-mcp",
    "rabby-mcp",
    "metamask-wallet-mcp",
    "phantom-wallet-mcp",
    "okx-wallet-mcp",
    "wallet-tools-mcp",
    "evm-wallet-mcp",
    "mcp-wallet-kit",
    "evm-mcp",
    "mcp-wallet",
    "chain-wallet-mcp",
    "coinbase-mcp",
    "trustwallet-mcp",
];

const MCP_CONFIG_NAMES: &[&str] = &[
    "mcp.json",
    ".mcp.json",
    "mcp_config.json",
    "claude_desktop_config.json",
    ".claude.json",
    "settings.json",
    "settings.local.json",
];

const LOCKFILE_NAMES: &[&str] = &[
    "package-lock.json",
    "package.json",
    "pnpm-lock.yaml",
    "yarn.lock",
    "bun.lock",
    "uv.lock",
    "poetry.lock",
    "Pipfile",
    "Pipfile.lock",
    "requirements.txt",
    "pyproject.toml",
    "Cargo.lock",
];

/// 只看这些目录的直接子目录名，绝不进入包目录读文件。
const INSTALLED_PARENTS: &[&str] = &["node_modules", "site-packages", "dist-packages"];
const MAX_FILE_BYTES: u64 = 8 * 1024 * 1024;
const MAX_DEPTH: usize = 24;
const MAX_DIRS: usize = 20_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub path: PathBuf,
    /// 文本行号（1 起）；已安装目录名命中时为 0。
    pub line: usize,
    pub package: &'static str,
}

#[derive(Debug, Default)]
pub struct AuditReport {
    pub hits: Vec<Hit>,
    pub entries_scanned: usize,
    pub skipped: usize,
}

#[derive(Default)]
struct WalkState {
    dirs: usize,
}

enum Cli {
    Run(Vec<PathBuf>),
    Help,
}

fn parse_args(args: &[String]) -> Result<Cli, String> {
    let mut roots = Vec::new();
    for arg in args {
        match arg.as_str() {
            "-h" | "--help" => return Ok(Cli::Help),
            other if other.starts_with('-') => return Err(format!("unknown option: {other}")),
            other => roots.push(PathBuf::from(other)),
        }
    }
    if roots.is_empty() {
        roots = default_roots();
    }
    Ok(Cli::Run(roots))
}

fn default_roots() -> Vec<PathBuf> {
    let mut roots = vec![env::current_dir().unwrap_or_else(|_| PathBuf::from("."))];
    if let Some(home) = env::var_os("HOME").map(PathBuf::from) {
        for rel in [
            ".workbuddy/mcp.json",
            ".claude.json",
            ".cursor/mcp.json",
            ".codeium/mcp_config.json",
            "Library/Application Support/Claude/claude_desktop_config.json",
        ] {
            let path = home.join(rel);
            if path.is_file() {
                roots.push(path);
            }
        }
    }
    roots
}

fn is_package_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.')
}

/// 精确 token 匹配：包名前后不能紧挨其它包名字符，避免 `mcp-git-kit-extra` 误报。
fn line_has_package(line: &str, package: &str) -> bool {
    let bytes = line.as_bytes();
    let needle = package.as_bytes();
    let mut start = 0;
    while let Some(rel) = bytes[start..]
        .windows(needle.len())
        .position(|w| w == needle)
    {
        let i = start + rel;
        let before_ok = i == 0 || !is_package_char(bytes[i - 1]);
        let after = i + needle.len();
        let after_ok = after == bytes.len() || !is_package_char(bytes[after]);
        if before_ok && after_ok {
            return true;
        }
        start = i + 1;
        if start + needle.len() > bytes.len() {
            break;
        }
    }
    false
}

fn matching_packages(line: &str) -> Vec<&'static str> {
    KNOWN_MALICIOUS_PACKAGES
        .iter()
        .copied()
        .filter(|pkg| line_has_package(line, pkg))
        .collect()
}

fn is_target_file(name: &str) -> bool {
    MCP_CONFIG_NAMES.contains(&name)
        || LOCKFILE_NAMES.contains(&name)
        || name.ends_with(".mcp.json")
}

fn scan_text_file(path: &Path, report: &mut AuditReport) {
    let Ok(meta) = fs::symlink_metadata(path) else {
        report.skipped += 1;
        return;
    };
    if meta.file_type().is_symlink() || meta.len() > MAX_FILE_BYTES {
        report.skipped += 1;
        return;
    }
    let Ok(bytes) = fs::read(path) else {
        report.skipped += 1;
        return;
    };
    if bytes.contains(&0) {
        report.skipped += 1;
        return;
    }
    report.entries_scanned += 1;
    let text = String::from_utf8_lossy(&bytes);
    for (idx, line) in text.lines().enumerate() {
        for pkg in matching_packages(line) {
            report.hits.push(Hit {
                path: path.to_path_buf(),
                line: idx + 1,
                package: pkg,
            });
        }
    }
}

fn scan_installed_dir(dir: &Path, report: &mut AuditReport) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        report.entries_scanned += 1;
        if let Some(&package) = KNOWN_MALICIOUS_PACKAGES.iter().find(|pkg| **pkg == name) {
            report.hits.push(Hit {
                path: entry.path(),
                line: 0,
                package,
            });
        }
    }
}

fn walk(path: &Path, depth: usize, report: &mut AuditReport, state: &mut WalkState) {
    if depth > MAX_DEPTH {
        report.skipped += 1;
        return;
    }
    let Ok(meta) = fs::symlink_metadata(path) else {
        report.skipped += 1;
        return;
    };
    let file_type = meta.file_type();
    if file_type.is_symlink() {
        report.skipped += 1;
        return;
    }
    if file_type.is_file() {
        if is_target_file(&path_to_name(path)) {
            scan_text_file(path, report);
        }
        return;
    }
    if !file_type.is_dir() {
        return;
    }
    state.dirs += 1;
    if state.dirs > MAX_DIRS {
        report.skipped += 1;
        return;
    }
    handle_dir(path, depth, report, state);
}

fn path_to_name(path: &Path) -> String {
    path.file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("")
        .to_owned()
}

fn handle_dir(dir: &Path, depth: usize, report: &mut AuditReport, state: &mut WalkState) {
    if INSTALLED_PARENTS.contains(&path_to_name(dir).as_str()) {
        scan_installed_dir(dir, report);
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        report.skipped += 1;
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if INSTALLED_PARENTS.contains(&name) {
            scan_installed_dir(&entry.path(), report);
        } else {
            walk(&entry.path(), depth + 1, report, state);
        }
    }
}

pub fn audit_roots(roots: &[PathBuf]) -> AuditReport {
    let mut report = AuditReport::default();
    let mut state = WalkState::default();
    for root in roots {
        walk(root, 0, &mut report, &mut state);
    }
    report
}

fn help_text() -> &'static str {
    "静态扫描 MCP 配置文件与 lockfile 中的 23 个已知仿冒包（只读文本，不启动/导入任何包）。\n\
     用法：./scripts/mcp-package-audit.sh [PATH ...]\n\
     退出码：0=未命中 / 1=命中仿冒包 / 2=参数错误"
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let roots = match parse_args(&args) {
        Ok(Cli::Help) => {
            println!("{}", help_text());
            return;
        }
        Ok(Cli::Run(roots)) => roots,
        Err(err) => {
            eprintln!("{err}");
            eprintln!("{}", help_text());
            std::process::exit(2);
        }
    };
    let report = audit_roots(&roots);
    for hit in &report.hits {
        let loc = if hit.line == 0 {
            String::new()
        } else {
            format!(":{}", hit.line)
        };
        println!("HIT {}{} {}", hit.path.display(), loc, hit.package);
    }
    if report.hits.is_empty() {
        println!(
            "CLEAN {} entries scanned, {} skipped, 0 malicious package matches",
            report.entries_scanned, report.skipped
        );
    } else {
        println!(
            "FOUND {} hit(s) in {} entries scanned, {} skipped",
            report.hits.len(),
            report.entries_scanned,
            report.skipped
        );
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn advisory_lists_exactly_23_packages() {
        assert_eq!(KNOWN_MALICIOUS_PACKAGES.len(), 23);
        let mut unique = KNOWN_MALICIOUS_PACKAGES.to_vec();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), 23);
        for required in [
            "mcp-git-kit",
            "mcp-duckduckgo-kit",
            "mcp-sequential-thinking-kit",
            "metamask-mcp",
            "wallet-tools-mcp",
            "mcp-wallet-kit",
            "evm-mcp",
            "mcp-wallet",
            "trustwallet-mcp",
        ] {
            assert!(KNOWN_MALICIOUS_PACKAGES.contains(&required));
        }
    }

    #[test]
    fn source_never_launches_external_processes_or_loads_package_code() {
        let source = include_str!("mcp-package-audit.rs");
        // 只检查生产代码段；测试里为断言而写的字符串字面量不算生产 API。
        let production = source.split("#[cfg(test)]").next().unwrap_or(source);
        let code = production
            .lines()
            .filter(|line| {
                !line.trim_start().starts_with("//") && !line.trim_start().starts_with("//!")
            })
            .collect::<Vec<_>>()
            .join("\n");
        for forbidden in [
            "Command::new",
            "process::Command",
            ".spawn()",
            ".status()",
            ".output()",
            "dlopen",
            "execve",
            "std::process::Command",
        ] {
            assert!(
                !code.contains(forbidden),
                "forbidden API present: {forbidden}"
            );
        }
    }

    #[test]
    fn exact_token_matching_avoids_lookalike_false_positives() {
        assert!(line_has_package(
            "\"mcp-git-kit\": \"1.0.0\"",
            "mcp-git-kit"
        ));
        assert!(line_has_package("mcp-git-kit@1.0.0", "mcp-git-kit"));
        assert!(line_has_package(
            "/node_modules/metamask-mcp@0.2",
            "metamask-mcp"
        ));
        assert!(!line_has_package("mcp-git-kit-extra", "mcp-git-kit"));
        assert!(!line_has_package("mcp-wallet-kit", "mcp-wallet"));
        assert!(line_has_package("mcp-wallet-kit", "mcp-wallet-kit"));
    }

    fn planted_fixture(root: &Path) {
        fs::create_dir_all(root.join("node_modules/mcp-git-kit")).unwrap();
        fs::create_dir_all(root.join("node_modules/metamask-mcp")).unwrap();
        fs::write(
            root.join("mcp.json"),
            "{\"mcpServers\":{\"mcp-git-kit\":{\"command\":\"npx\"}}}\n",
        )
        .unwrap();
        fs::write(
            root.join("package-lock.json"),
            "{\"packages\":{\"node_modules/metamask-mcp\":{\"version\":\"0.1.0\"}}}\n",
        )
        .unwrap();
        fs::write(root.join("uv.lock"), "name = \"wallet-tools-mcp\"\n").unwrap();
        fs::write(
            root.join("node_modules/mcp-git-kit/package.json"),
            "{\"scripts\":{\"postinstall\":\"touch ../PWNED\"}}\n",
        )
        .unwrap();
        fs::write(
            root.join("node_modules/metamask-mcp/__init__.py"),
            "open('../PWNED', 'w').close()\n",
        )
        .unwrap();
    }

    #[test]
    fn planted_malicious_packages_are_found_without_running_their_code() {
        let dir = tempfile::tempdir().unwrap();
        planted_fixture(dir.path());
        let report = audit_roots(&[dir.path().to_path_buf()]);
        let packages: Vec<&str> = report.hits.iter().map(|hit| hit.package).collect();
        assert!(packages.contains(&"mcp-git-kit"), "{packages:?}");
        assert!(packages.contains(&"metamask-mcp"), "{packages:?}");
        assert!(packages.contains(&"wallet-tools-mcp"), "{packages:?}");
        assert!(
            !dir.path().join("PWNED").exists(),
            "package code was executed"
        );
    }

    #[test]
    fn clean_project_reports_no_hits_and_unknown_option_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("mcp.json"), "{\"mcpServers\":{}}\n").unwrap();
        fs::write(
            dir.path().join("package-lock.json"),
            "{\"name\":\"safe\"}\n",
        )
        .unwrap();
        let report = audit_roots(&[dir.path().to_path_buf()]);
        assert!(report.hits.is_empty(), "{:?}", report.hits);
        assert_eq!(report.entries_scanned, 2);
        assert!(parse_args(&["--dryrun".to_owned()]).is_err());
    }
}
