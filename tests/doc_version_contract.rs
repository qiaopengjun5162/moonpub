//! 文档版本口径契约。
//!
//! 两类漂移会让新用户照着文档装到旧版本、或读到过期版本号：
//!
//! ① 活文档里写死 `releases/download/vX.Y.Z` 安装链接 —— 每次发版都会自动过期，
//!    新人照装必拿到旧二进制（2026-11-06 修过一次，漏了 `USER_GUIDE` / `USER_ONBOARDING`）；
//! ② 入口文档自报的「当前源码版本」与 `Cargo.toml` 脱钩（`ROADMAP.md` 曾滞后一个版本）。
//!
//! 这里把两件事变成 CI 能抓的失败，而不是靠发版时想起来。

use std::fs;
use std::path::{Path, PathBuf};

/// 扫描时跳过的目录：构建产物、依赖、VCS 元数据，以及本地记忆库
/// （`.workbuddy/memory` 与 `.qoder/repowiki` 都会摘录项目文档，历史记录里
/// 合法地引用旧版本链接；两者都是 IDE / agent 的本地产物，CI 里也不存在）。
const SKIP_DIRS: &[&str] = &["target", "node_modules", ".git", ".workbuddy", ".qoder"];

/// 历史快照文档：它们的职责就是记录**当时**的版本事实，写死版本号是正确的。
/// 新增白名单必须写清为什么这份文档不能跟着版本走。
fn is_snapshot_doc(rel: &str) -> bool {
    let name = rel.rsplit('/').next().unwrap_or(rel);
    // 发布说明 / release gate 用文件名冻结版本，例如 RELEASE_NOTES_v0.4.1.md。
    if name.starts_with("RELEASE_NOTES_v") || name.starts_with("RELEASE_GATE_v") {
        return true;
    }
    // v0.4.1 对外发布稿是按当次发布定稿的文章，链接指向那一版是内容本身。
    rel == "docs/LAUNCH_ARTICLE_ZH.md"
}

/// `docs/wiki/` 是 `moonpub wiki import` 从 `.qoder/repowiki` 逐字导入的生成物。
/// `.qoder` 本来就在 `SKIP_DIRS` 里，理由完全相同：导出内容会摘录项目文档，合法地
/// 引用旧版本链接（实测 `docs/wiki/开发者指南/测试策略/契约测试.md` 引用的是
/// `releases/download/vX.Y.Z` 这个占位写法）。它不是活文档，重跑导入会覆盖任何
/// 手改，所以在生成物上打补丁是假的修法——要修就修导出方。
fn is_generated_doc(rel: &str) -> bool {
    rel.starts_with("docs/wiki/")
}

fn collect_docs(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if path.is_dir() {
            if SKIP_DIRS.contains(&name.as_str()) {
                continue;
            }
            collect_docs(&path, out);
        } else if matches!(
            path.extension().and_then(|ext| ext.to_str()),
            Some("md") | Some("html")
        ) {
            out.push(path);
        }
    }
}

/// 只匹配真实安装链接（带仓库名），不匹配回顾历史写法的片段——
/// 例如 ENGINEERING_LESSONS 里「某文档曾写死 `releases/download/v0.4.2`」是叙述，不是可点链接。
const HARDCODED_LINK: &str = "moonpub/releases/download/v";

/// 取出 `marker` 之后紧跟的 `X.Y.Z` 形态版本号。
fn declared_version<'a>(text: &'a str, marker: &str) -> Option<&'a str> {
    let start = text.find(marker)? + marker.len();
    let rest = &text[start..];
    let end = rest
        .char_indices()
        .find(|(_, ch)| !(ch.is_ascii_digit() || *ch == '.'))
        .map(|(idx, _)| idx)
        .unwrap_or(rest.len());
    match &rest[..end] {
        "" => None,
        version => Some(version),
    }
}

#[test]
fn live_docs_never_hardcode_a_release_version_in_install_links() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    collect_docs(root, &mut files);
    assert!(
        files.len() > 20,
        "扫描到的文档太少（{}），可疑；检查 collect_docs 的跳过规则",
        files.len()
    );

    let mut violations = Vec::new();
    for path in files {
        let rel = path
            .strip_prefix(root)
            .expect("scanned file lives under the crate root")
            .to_string_lossy()
            .replace('\\', "/");
        if is_snapshot_doc(&rel) || is_generated_doc(&rel) {
            continue;
        }
        let text = fs::read_to_string(&path).unwrap_or_default();
        for (idx, line) in text.lines().enumerate() {
            if let Some(pos) = line.find(HARDCODED_LINK) {
                violations.push(format!("{rel}:{}  {}", idx + 1, line[pos..].trim()));
            }
        }
    }

    assert!(
        violations.is_empty(),
        "活文档不能写死 release 版本链接，请改用 releases/latest/download/<asset>：\n{}\n\
         若这份文档确实是历史快照，把它加进 is_snapshot_doc 并写明原因。",
        violations.join("\n")
    );
}

#[test]
fn roadmap_reports_the_crate_version() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let roadmap = fs::read_to_string(root.join("ROADMAP.md")).expect("ROADMAP.md must exist");
    let version = declared_version(&roadmap, "当前源码版本：v")
        .expect("ROADMAP.md 必须用「当前源码版本：vX.Y.Z」声明当前版本");
    assert_eq!(
        version,
        env!("CARGO_PKG_VERSION"),
        "ROADMAP.md 的当前源码版本与 Cargo.toml 不一致：发版抬版本后要同步这一行"
    );
}

#[test]
fn progress_stub_does_not_restate_version_facts() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let stub =
        fs::read_to_string(root.join("docs/PROGRESS.md")).expect("docs/PROGRESS.md must exist");
    assert!(
        !stub.contains("当前源码版本"),
        "docs/PROGRESS.md 是给旧链接用的重定向存根，不能再抄一份版本事实——它必然会过期；\
         版本统一看 Cargo.toml / `moonpub --version`，进度统一看根目录 PROGRESS.md"
    );
}

/// 根目录 PROGRESS.md 的「Status / Progress Bar」是当前状态摘要，不是编年史。
/// 写死版本号 / 测试数 / 覆盖率百分比会在下次发版或加测试后立刻过期（曾滞后 v0.4.12
/// 与 625 tests）。这些实时事实统一由 Cargo.toml、`moonpub --version`、
/// `cargo nextest` 和 `./scripts/coverage.sh` 提供；摘要只引用来源，不复述数值。
/// 数一个 Rust 字符串数组字面量里的元素个数。
/// `marker` 要精确选到「数组字面量之前」，且第一个 `&[` 必须是数组本身而不是类型标注：
/// - `Theme::names()` 的返回类型写作 `&'static [&'static str]`（没有 `&[`），第一个 `&[` 就是数组；
/// - `STYLE_NAMES` 的类型写作 `&[&str]`，所以 marker 要吃到 `= ` 之后。
fn count_string_array_after(src: &str, marker: &str) -> usize {
    let start = src
        .find(marker)
        .unwrap_or_else(|| panic!("marker `{marker}` not found in source"))
        + marker.len();
    let rest = &src[start..];
    let open = rest
        .find("&[")
        .unwrap_or_else(|| panic!("`&[` not found after marker `{marker}`"))
        + 2;
    let close = rest[open..]
        .find(']')
        .unwrap_or_else(|| panic!("array not closed after marker `{marker}`"))
        + open;
    rest[open..close]
        .lines()
        .filter(|line| {
            let trimmed = line.trim();
            trimmed.starts_with('"') && trimmed.ends_with(',')
        })
        .count()
}

/// 落地页是陌生用户判断「这产品到底是什么」的第一入口。写错的规模比不写更糟：
/// 2026-11-30 实测页面写「26 套正文主题 / 14 套封面风格」，源码注册表实际是 31 / 22。
/// 真值从源码数组数出来，不硬编码——加主题或封面时闸门自动跟着走。
#[test]
fn landing_page_catalog_numbers_match_source_registries() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let theme_src = fs::read_to_string(root.join("src/theme.rs")).expect("src/theme.rs must exist");
    let cover_src =
        fs::read_to_string(root.join("src/cover/mod.rs")).expect("src/cover/mod.rs must exist");
    let theme_count = count_string_array_after(&theme_src, "pub const fn names()");
    let cover_count = count_string_array_after(&cover_src, "pub const STYLE_NAMES: &[&str] =");

    // 自检：解析失败会返回 0，0 套主题/封面显然不对，别让它静默通过。
    assert!(theme_count > 10, "主题数组解析异常，数出 {theme_count} 个");
    assert!(cover_count > 10, "封面数组解析异常，数出 {cover_count} 个");

    let html =
        fs::read_to_string(root.join("docs/index.html")).expect("docs/index.html must exist");
    assert!(
        html.contains(&format!("{theme_count} 套正文主题")),
        "落地页正文主题数与 Theme::names() 不一致（源码 {theme_count} 套）"
    );
    assert!(
        html.contains(&format!("{cover_count} 套封面风格")),
        "落地页封面风格数与 STYLE_NAMES 不一致（源码 {cover_count} 套）"
    );
}

/// Two docs describe the `errors` help topic as "not repeating all 40+ commands".
/// "40+" is a claim about the registry's size: it means 40-49, not any number.
/// If the registry shrinks below 40 the claim overstates; if it grows to 50 the
/// claim understates. Both are stale docs an agent would quote to callers.
/// The bound is parsed from each doc and checked against `help::COMMANDS`, so
/// neither the number nor the count is hardcoded here.
#[test]
fn documented_command_count_lower_bound_matches_registry() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let actual = moonpub::help::COMMANDS.len();

    for rel in ["docs/AGENT_PROTOCOL.md", "src/help.rs"] {
        let text = fs::read_to_string(root.join(rel))
            .unwrap_or_else(|_| panic!("{rel} must exist to guard its command-count claim"));
        let lower = text
            .lines()
            .find_map(|line| {
                let at = line.find("+ commands")?;
                // Read the number immediately before `+ commands` on that line.
                let before = &line[..at];
                let digits: String = before
                    .chars()
                    .rev()
                    .take_while(|c| c.is_ascii_digit())
                    .collect();
                if digits.is_empty() {
                    return None;
                }
                digits
                    .chars()
                    .rev()
                    .collect::<String>()
                    .parse::<usize>()
                    .ok()
            })
            .unwrap_or_else(|| panic!("{rel} lost its `N+ commands` claim — update the guard"));

        assert!(
            lower <= actual && actual < lower + 10,
            "{rel} claims `{lower}+ commands` (meaning {lower}-{}), but help::COMMANDS has {actual}",
            lower + 9
        );
    }
}

#[test]
fn progress_summary_never_hardcodes_live_facts() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let text = fs::read_to_string(root.join("PROGRESS.md")).expect("PROGRESS.md must exist");
    // 摘要区截止到「Current Milestone」标题；之后的带日期条目是历史快照，保留版本合法。
    let summary = text
        .split("## Current Milestone")
        .next()
        .expect("PROGRESS.md must have a Current Milestone section");

    let mut violations = Vec::new();
    // 只抓「当前实时事实」的断言句式。摘要区合法地会提到稳定引用（路线图
    // 「v0.5 插件化设计」、历史「v0.4.1 快照 / v0.4.2 归档」），它们不会随发版过期，
    // 不能一刀切禁止所有 vX.Y.Z。
    const LIVE_FACTS: &[&str] = &[
        "is publicly released",
        "publicly released (",
        "tests passed",
        "nextest cases",
        "总行覆盖 ",
        "行覆盖率 ",
    ];
    for (idx, line) in summary.lines().enumerate() {
        for needle in LIVE_FACTS {
            if line.contains(needle) {
                violations.push(format!(
                    "第 {} 行写死实时事实（{}）：{}",
                    idx + 1,
                    needle,
                    line.trim()
                ));
                break;
            }
        }
    }

    assert!(
        violations.is_empty(),
        "PROGRESS.md 摘要区不能写死版本号/测试数/覆盖率，它们每次发版或加测试都会过期；\
         改为引用 GitHub Releases / Cargo.toml / cargo nextest / ./scripts/coverage.sh：\n{}",
        violations.join("\n")
    );
}

/// AGENTS.md 两处手抄了架构红线的规模（索引段「共 N 条、M 字节」与
/// 「唯一真源」句「共 N 条、按模块分节」），而真源是
/// `docs/ARCHITECTURE_BOUNDARIES_ZH.md`。那个文件被高频改动，条数/字节
/// 一变 AGENTS.md 就过期——2026-12-14 实测主工作区手抄 146/108641，
/// 而 main 已到 169/118365，纯靠人肉对齐没有任何闸门。
/// 真值从红线文档现算（逐行 `- ` 计数等价 `grep -c '^- '`，String::len
/// 等价 `wc -c`），两处说法逐字符断言；自检防止解析漂移返回 0 而恒真。
#[test]
fn agents_redline_numbers_match_source_doc() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let redlines = fs::read_to_string(root.join("docs/ARCHITECTURE_BOUNDARIES_ZH.md"))
        .expect("docs/ARCHITECTURE_BOUNDARIES_ZH.md must exist");
    let count = redlines
        .lines()
        .filter(|line| line.starts_with("- "))
        .count();
    let bytes = redlines.len();

    // 自检：解析漂移让数字塌成 0/很小时不能把守卫变成恒真通过。
    assert!(count > 100, "红线条数解析异常，数出 {count} 条");
    assert!(bytes > 50_000, "红线文档字节数解析异常，数出 {bytes} 字节");

    let agents = fs::read_to_string(root.join("AGENTS.md")).expect("AGENTS.md must exist");
    assert!(
        agents.contains(&format!("共 {count} 条、{bytes} 字节")),
        "AGENTS.md 索引段的红线规模与 ARCHITECTURE_BOUNDARIES_ZH.md 不一致（真值 {count} 条 / {bytes} 字节）"
    );
    assert!(
        agents.contains(&format!("共 {count} 条、按模块分节")),
        "AGENTS.md「唯一真源」句的红线条数不一致（真值 {count} 条）"
    );
}
