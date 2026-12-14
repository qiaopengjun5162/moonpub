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

/// AGENTS.md 对架构红线真源文件的索引摘要（「共 N 条、M 字节」）是纯手抄数字：本轮改
/// 了四次边界文档就得回头同步四次，漏一次它就变成一个说谎的目录——而人恰恰是靠这句
/// 判断「该不该翻这份文档」的。真值从文件本身取：条数 = 顶层 `- ` 开头的行（每条红线一行），
/// 字节 = 文件长度（与 `wc -c` 同口径）。数字从文档里解出来、真值从文件里数出来，
/// 两边都不硬编码。
#[test]
fn agents_md_boundary_index_matches_the_file_it_points_at() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let boundaries = fs::read(root.join("docs/ARCHITECTURE_BOUNDARIES_ZH.md"))
        .expect("docs/ARCHITECTURE_BOUNDARIES_ZH.md must exist");
    let text = String::from_utf8_lossy(&boundaries);
    let rules = text.lines().filter(|line| line.starts_with("- ")).count();
    let bytes = boundaries.len();
    // 自检：扫到 0 条红线只会让「两边都不写」也通过，那不是门禁。
    assert!(rules > 100, "红线条数只数出 {rules}，判据本身失效了");

    let agents = fs::read_to_string(root.join("AGENTS.md")).expect("AGENTS.md must exist");
    // 索引句式是「共 N 条、M 字节（`wc -c`）」：取「条、」后紧跟数字的那一处作为字节行
    // （AGENTS.md 另有一处「共 182 条、按模块分节」不带字节，不能误命中）。两边都要求
    // 恰好一处命中：命中 0 处说明索引被人删了或改了句式，命中多处说明抄了两份，都不是好事。
    let digit_runs: Vec<(usize, usize)> = agents
        .match_indices("条、")
        .filter(|(at, sep)| {
            agents[*at + sep.len()..]
                .trim_start()
                .starts_with(|c: char| c.is_ascii_digit())
        })
        .map(|(at, sep)| (at, at + sep.len()))
        .collect();
    assert_eq!(
        digit_runs.len(),
        1,
        "AGENTS.md 里「条、+ 字节数」的索引句式命中 {} 处（期望恰好 1）：句式改了就要同步闸门",
        digit_runs.len()
    );
    let (rules_at, bytes_at) = digit_runs[0];
    let digits_before = |head: &str| -> String {
        head.chars()
            .rev()
            .take_while(|c| c.is_ascii_digit())
            .collect::<String>()
            .chars()
            .rev()
            .collect()
    };
    let claimed_rules: usize = digits_before(agents[..rules_at].trim_end())
        .parse()
        .unwrap_or_else(|_| {
            let tail: String = agents[..rules_at]
                .chars()
                .rev()
                .take(40)
                .collect::<String>()
                .chars()
                .rev()
                .collect();
            panic!("`条、` 前面解不出条数：…{tail}")
        });
    let tail: String = agents[bytes_at..]
        .trim_start()
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    let claimed_bytes: usize = digits_before(&tail)
        .parse()
        .unwrap_or_else(|_| panic!("`条、` 后面解不出字节数：{tail}"));

    assert_eq!(
        claimed_rules, rules,
        "AGENTS.md 写的红线条数与边界文档不一致（实际 {rules} 条）"
    );
    assert_eq!(
        claimed_bytes, bytes,
        "AGENTS.md 写的字节数与边界文档不一致（实际 {bytes}，`wc -c` 可复算）"
    );

    // 分节计数也同样是手抄的：本轮新增 youtube 一节时要同时改「总数」与「16 个分节标题」，
    // 漏改任何一处都会把人引到一个不存在的节名上。真值：边界文档每个 `## 标题` 下 `- ` 开头的行数。
    let mut sections: Vec<(String, usize)> = Vec::new();
    for line in text.lines() {
        if let Some(title) = line.strip_prefix("## ") {
            sections.push((title.trim().to_string(), 0));
        } else if line.starts_with("- ")
            && let Some(last) = sections.last_mut()
        {
            last.1 += 1;
        }
    }
    assert!(
        sections.len() > 10,
        "边界文档只分出 {} 节，分节解析本身失效了",
        sections.len()
    );

    let index: Vec<&str> = agents
        .lines()
        .filter(|line| line.starts_with("- ") && line.ends_with(" 条）"))
        .collect();
    assert_eq!(
        index.len(),
        sections.len(),
        "AGENTS.md 的分节索引有 {} 条，边界文档却有 {} 节：新增/改名分节后两边要一起动",
        index.len(),
        sections.len()
    );
    for entry in &index {
        let body = entry[2..].trim_end_matches('）'); // 去掉行首的 "- " 与末尾的「）」
        let open = body
            .rfind('（')
            .unwrap_or_else(|| panic!("索引行缺少全角括号：{entry}"));
        let title = body[..open].trim();
        let claimed: usize = body[open + '（'.len_utf8()..]
            .trim_end_matches(" 条")
            .trim()
            .parse()
            .unwrap_or_else(|_| panic!("索引行里解不出条数：{entry}"));
        let (_, actual) = sections
            .iter()
            .find(|(name, _)| name == title)
            .unwrap_or_else(|| panic!("AGENTS.md 索引的节「{title}」在边界文档里不存在"));
        assert_eq!(
            claimed, *actual,
            "AGENTS.md 索引说「{title}」有 {claimed} 条，实际 {actual} 条"
        );
    }
}

/// 外部平台的数字是本轮真实翻车过的手抄点：初稿把 `videos.insert` 的配额写成「一次上传吃
/// 100 单位 / 默认每天 1000 单位」，`src/help.rs` 与两份 `docs/COMMANDS*` 三处一起跟着错；
/// 2026-12-14 对官方 `determine_quota_cost` 页复核后改成「默认每天 100 次调用、每次 1 点，
/// 其余端点共用每天 10,000 单位」。闸门只做两件机器能判的事：
///
/// ① 已被推翻的写法不许在任何对外表面复活；
/// ② 谁写了配额数字，谁必须在同一份文件里给出来源页名——没有来源的数字，下一个人无法
///    区分「查过的」和「抄的」，而抄的那份会一直被抄下去。
///
/// 历史叙述文档（`ARCHITECTURE_BOUNDARIES_ZH.md` / `ENGINEERING_LESSONS_ZH.md`）故意不在
/// 扫描范围：它们的职责是记录「当时写错过什么」，禁掉那些字符串等于删掉证据本身。
#[test]
fn youtube_quota_facts_are_sourced_and_never_hand_copied() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    const SURFACES: &[&str] = &[
        "src/help.rs",
        "docs/COMMANDS.md",
        "docs/COMMANDS_ZH.md",
        "README.md",
        "README_zh.md",
    ];
    // ① 被官方页推翻的口径，任何形态都不许复活。
    const DEBUNKED: &[&str] = &[
        "1000/day",
        "1000 单位",
        "100 units of",
        "100-unit",
        "1000-unit",
    ];
    // ② 「说了配额数字」的判据：这些形态出现时，来源页名必须同文件出现。
    const QUOTA_CLAIMS: &[&str] = &["10,000", "100 calls per day", "每天 100 次调用"];
    const SOURCE: &str = "determine_quota_cost";

    let mut violations = Vec::new();
    let mut sourced_claims = 0usize;
    for rel in SURFACES {
        let text = fs::read_to_string(root.join(rel))
            .unwrap_or_else(|_| panic!("{rel} must exist to guard its quota claims"));
        for needle in DEBUNKED {
            if text.contains(needle) {
                violations.push(format!("{rel} 复活了被推翻的配额口径 `{needle}`"));
            }
        }
        if QUOTA_CLAIMS.iter().any(|claim| text.contains(claim)) {
            sourced_claims += 1;
            if !text.contains(SOURCE) {
                violations.push(format!(
                    "{rel} 写了配额数字却没写来源页 `{SOURCE}`：要么把数字删掉只留行为结论，\
                     要么去官方页复核后带上来源与复核日期"
                ));
            }
        }
    }

    // 自检：一条 needle 都没命中说明判据失效（文件被改名/重写），空循环会让闸门恒真。
    assert!(
        sourced_claims >= 2,
        "至少该有两份 COMMANDS 文档带配额数字，实测 {sourced_claims}——判据本身失效了"
    );
    assert!(violations.is_empty(), "{}", violations.join("\n"));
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
