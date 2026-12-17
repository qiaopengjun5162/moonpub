//! 文档版本口径契约。
//!
//! 两类漂移会让新用户照着文档装到旧版本、或读到过期版本号：
//!
//! ① 活文档里写死 `releases/download/vX.Y.Z` 安装链接 —— 每次发版都会自动过期，
//!    新人照装必拿到旧二进制（2026-11-06 修过一次，漏了 `USER_GUIDE` / `USER_ONBOARDING`）；
//! ② 入口文档自报的「当前源码版本」与 `Cargo.toml` 脱钩（`ROADMAP.md` 曾滞后一个版本）。
//!
//! ③ `AGENTS.md` 给红线总账抄了一份索引（「共 N 条、M 字节」+ 每节「（K 条）」），
//!    手抄必漂：2026-12-14 实测真值 169 条 / 15 节，索引却写着 141 条并整节漏了三个。
//!
//! 这里把这三件事变成 CI 能抓的失败，而不是靠发版时想起来。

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

/// `AGENTS.md` 的架构边界索引必须等于 `docs/ARCHITECTURE_BOUNDARIES_ZH.md` 的真值。
///
/// 数字从文档里解析、真值从红线文件里数，两边都不硬编码：新增/删除一条红线、
/// 新开一节、或只改了其中一份，这里就红。索引存在的意义是「我知道还有几节没看」，
/// 一旦数字是抄的，它就退化成一个会误导人的装饰。
///
/// 它同时收编了 `origin/main` 上 #390 落的 `agents_redline_numbers_match_source_doc`：
/// 那条不比数字，而是钉住 `AGENTS.md` 里两个**精确短语**。两种口径互相补位——
/// 按解析比对管的是「节名 / 逐节条数 / 副本」，但措辞一改就解析不到而整段静默失效；
/// 精确短语正好补这个洞。合成一条而不是并存两条，因为它们钉的是同一份账，
/// 两份迟早分叉（见本仓 `AGENTS.md`「唯一真源」那条）。
#[test]
fn agents_boundary_index_matches_the_boundaries_file() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let rel = "docs/ARCHITECTURE_BOUNDARIES_ZH.md";
    let doc = fs::read_to_string(root.join(rel))
        .unwrap_or_else(|_| panic!("{rel} must exist to guard its index"));
    let agents = fs::read_to_string(root.join("AGENTS.md"))
        .expect("AGENTS.md must exist to guard its index");

    // 真源：每个 `## 标题` 下顶层 `- ` 的条数，按出现顺序。
    let mut real: Vec<(String, usize)> = Vec::new();
    for line in doc.lines() {
        if let Some(title) = line.strip_prefix("## ") {
            real.push((title.trim().to_owned(), 0));
        } else if line.starts_with("- ")
            && let Some(last) = real.last_mut()
        {
            last.1 += 1;
        }
    }
    let total: usize = real.iter().map(|(_, count)| count).sum();
    let bytes = fs::metadata(root.join(rel))
        .expect("boundaries file must be measurable")
        .len();

    // 塌成 0 的自检：解析条件漂了、真值算成很小的数时，不能让守卫变成「两边都空所
    // 以一致」的恒真。下界取自实测口径（红线文件量级 10 万字节 / 170 条）。
    assert!(total > 100, "红线条数解析异常，数出 {total} 条");
    assert!(bytes > 50_000, "红线文档字节数解析异常，数出 {bytes} 字节");

    // 索引只在 `## 架构边界` 那一节里，别处的「（N 条）」不算。
    let index = agents
        .split("\n## 架构边界")
        .nth(1)
        .and_then(|rest| rest.split("\n## ").next())
        .expect("AGENTS.md must keep a `## 架构边界` section");
    let mut claimed: Vec<(String, usize)> = Vec::new();
    for line in index.lines() {
        let Some(body) = line
            .strip_prefix("- ")
            .and_then(|l| l.strip_suffix(" 条）"))
        else {
            continue;
        };
        let Some(open) = body.rfind('（') else {
            continue;
        };
        if let Ok(count) = body[open + '（'.len_utf8()..].parse::<usize>() {
            claimed.push((body[..open].trim().to_owned(), count));
        }
    }

    assert!(
        !claimed.is_empty(),
        "AGENTS.md 的架构边界索引解析不到任何条目"
    );
    let mut drift = Vec::new();
    if claimed.len() != real.len() {
        drift.push(format!(
            "节数不符：索引列了 {} 节，红线文件有 {} 节（索引 {} / 真值 {}）",
            claimed.len(),
            real.len(),
            claimed
                .iter()
                .map(|(t, _)| t.as_str())
                .collect::<Vec<_>>()
                .join("、"),
            real.iter()
                .map(|(t, _)| t.as_str())
                .collect::<Vec<_>>()
                .join("、"),
        ));
    }
    for (title, want) in &real {
        match claimed.iter().find(|(named, _)| named == title) {
            None => drift.push(format!("索引漏了「{title}」这一节（真值 {want} 条）")),
            Some((_, got)) if got != want => {
                drift.push(format!("「{title}」索引写 {got} 条，实测 {want} 条"));
            }
            Some(_) => {}
        }
    }
    for (title, got) in &claimed {
        if !real.iter().any(|(named, _)| named == title) {
            drift.push(format!("索引里的「{title}」（{got} 条）在红线文件里不存在"));
        }
    }

    let header = index
        .lines()
        .find(|line| line.contains(" 条、") && line.contains(" 字节"))
        .expect("AGENTS.md 必须保留「共 N 条、M 字节」的索引行");
    let mut parts = header.split(" 条、");
    let claimed_total = parts
        .next()
        .and_then(|head| head.rsplit(' ').next()?.parse::<usize>().ok())
        .expect("索引行的「共 N 条」解析失败");
    let claimed_bytes = parts
        .next()
        .and_then(|tail| tail.split(' ').next()?.parse::<usize>().ok())
        .expect("索引行的「M 字节」解析失败");
    if claimed_total != total {
        drift.push(format!("索引写共 {claimed_total} 条，实测 {total} 条"));
    }

    // 表头不是唯一抄这个数的地方：`## 文档同步点` 里还有一句「共 N 条、按模块分节」。
    // 只比对索引那一行，等于给同一份账留下两个可以各抄各的副本 —— 2026-12-14 加一条
    // 红线时改了索引（169→170）就漏了它，旧版守卫是绿的。所以全文扫「共 <digits> 条」，
    // 但把表头那一行摘出去 —— 它已经由上面的 `claimed_total` 报过一次，别重复刷屏。
    let outside_header = agents
        .lines()
        .filter(|line| *line != header)
        .collect::<Vec<_>>()
        .join("\n");
    // 注意 `match_indices` 交出的是**匹配到的那一段本身**（std 文档里 `"o"` 那个例子），
    // 不是从匹配处到结尾的余文。想读后面的数字必须用返回的位置去切原串 —— 第一版按
    // 「余文」写，`strip_prefix` 拿到空串，整段检查恒真，是扰动 D 当场把它照出来的。
    let sep = "共 ";
    let mut stray = Vec::new();
    for (pos, _) in outside_header.match_indices(sep) {
        let rest = &outside_header[pos + sep.len()..];
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        if digits.is_empty() || !rest[digits.len()..].starts_with(" 条") {
            continue;
        }
        let value = digits.parse::<usize>().expect("已确认全是 ASCII 数字");
        if value != total && !stray.contains(&value) {
            stray.push(value);
        }
    }
    for value in stray {
        drift.push(format!(
            "AGENTS.md 里还有一处写共 {value} 条，红线文件实测 {total} 条"
        ));
    }

    if claimed_bytes != bytes as usize {
        drift.push(format!(
            "索引写 {claimed_bytes} 字节，`wc -c` 实测 {bytes} 字节"
        ));
    }

    // 精确短语兼顾：上面的表头行是按 ` 条、` 切词解析的，措辞一改就整段解析不到；
    // 这两句直接要求两个固定说法真的存在于 AGENTS.md。
    if !agents.contains(&format!("共 {total} 条、{bytes} 字节")) {
        drift.push(format!(
            "AGENTS.md 里没有「共 {total} 条、{bytes} 字节」这个短语"
        ));
    }
    if !agents.contains(&format!("共 {total} 条、按模块分节")) {
        drift.push(format!(
            "AGENTS.md 里没有「共 {total} 条、按模块分节」这个短语（`## 文档同步点` 里那句）"
        ));
    }

    assert!(
        drift.is_empty(),
        "AGENTS.md 的架构边界索引与 docs/ARCHITECTURE_BOUNDARIES_ZH.md 不一致：\n{}",
        drift.join("\n")
    );
}

/// GitHub Pages 用 Jekyll 3.10 构建 `docs/`：`Jekyll::Utils.has_liquid_construct?`
/// 只做子串判断（正文含 `{{` 或 `{%` 就整篇交给 Liquid 渲染），未闭合的 `{{`
/// 直接抛 `Liquid SyntaxError` 让整站构建失败（2026-12-17 实测 #475 起 Pages
/// 连续 10 次 failure，根因在 `docs/ENGINEERING_LESSONS_ZH.md` 的 `${{` 与
/// `docs/ARCHITECTURE_BOUNDARIES_ZH.md` 的 `${{ }}`）。Jekyll 3.10 的
/// `render_with_liquid` 不读 front matter，`_config.yml` 的 defaults 关不掉它；
/// 文档里展示这类写法要写成 HTML 实体（`&#123;&#123;`），渲染结果一致而
/// Jekyll 不再解析。`_config.yml` 的 `exclude` 目录不参与构建，按配置跳过——
/// 把 exclude 删了，本测试会因 `docs/superpowers/` 里的原样定界符而红。
#[test]
fn docs_never_feed_raw_liquid_delimiters_to_jekyll() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("docs");
    let config = fs::read_to_string(root.join("_config.yml")).expect("docs/_config.yml 应可读");
    let excluded: Vec<&str> = config
        .lines()
        .skip_while(|line| line.trim() != "exclude:")
        .skip(1)
        .take_while(|line| line.starts_with("  - "))
        .filter_map(|line| line.strip_prefix("  - ").map(str::trim))
        .collect();
    let mut files = Vec::new();
    collect_docs(&root, &mut files);
    let mut offenders = Vec::new();
    for path in files {
        let rel = path
            .strip_prefix(&root)
            .expect("路径在 docs 下")
            .to_string_lossy()
            .replace('\\', "/");
        if excluded.iter().any(|dir| rel.starts_with(dir)) {
            continue;
        }
        let text = fs::read_to_string(&path).expect("文档应为 UTF-8");
        for (idx, line) in text.lines().enumerate() {
            if line.contains("{{") || line.contains("{%") {
                offenders.push(format!("docs/{rel}:{}", idx + 1));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "docs 下出现原样 Liquid 定界符，GitHub Pages 的 Jekyll 会整篇按 Liquid 渲染，未闭合时整站构建失败；请改写为 HTML 实体（如 `&#123;&#123;`）：\n{}",
        offenders.join("\n")
    );
}
