//! 小红书运行手册「已验证」一节的证据契约。
//!
//! `docs/XHS_PUBLISH_ZH.md` 写着「本节每一行都必须能指到证据」，但这句话曾经
//! 只是口号：同一行还写着「由 `runbook_rows_point_at_evidence` 测试守着」，
//! 而仓库里根本没有这个测试（2026-12-12 查证：`tests/`、`src/`、`scripts/`
//! 全无此符号）。**声称有门禁比没有门禁更糟** —— 它让人以为那条纪律已经被
//! 机器守住了，于是放心地把没验证过的东西搬进「已验证」。
//!
//! 这里把它变成真的：§1 里凡是表头含「证据」的表格，每一行数据都必须指得到
//! 东西（截图 / 日志 / 源码路径 / `模块::符号`），或者明写「无截图」。
//!
//! 边界：只证明「每行都写了证据引用」，**证明不了那个证据真的支持这一行** ——
//! 那是 `./scripts/xhs-evidence.sh check` 的事（它比每篇截图 mtime 与最后一次
//! 改动 `src/xhs*.rs` 的提交）。两者正交：这条管「有没有指」，那条管「指的东西
//! 新不新」。

use std::fs;
use std::path::Path;

const RUNBOOK: &str = "docs/XHS_PUBLISH_ZH.md";

/// 「证据引用」长什么样：反引号里的文件名、路径或 `模块::符号`。
/// 刻意不收「任意反引号」——`cdp_events=[]` 这种状态值不是证据，写了等于没写。
const EVIDENCE_MARKERS: &[&str] = &[".png", ".jpg", ".jpeg", ".json", ".md", "::", "/"];

/// 取出 `## 1. 已验证` 到下一个二级标题之间的原文。
fn verified_section(text: &str) -> &str {
    let start = text
        .find("## 1. 已验证")
        .expect("运行手册必须有「## 1. 已验证」一节；改名了就同步这条守卫");
    let rest = &text[start..];
    // `\n## ` 不会误伤 `### 1.1`（那里是 `\n###`，第四个字符不是空格）。
    let end = rest.find("\n## ").unwrap_or(rest.len());
    &rest[..end]
}

/// 表格分隔行：`| --- | :---: |`。
fn is_separator_row(line: &str) -> bool {
    let t = line.trim();
    t.starts_with('|') && t.chars().all(|c| matches!(c, '|' | '-' | ':' | ' '))
}

/// 反引号片段。`a `b` c `d`` 的片段是 `b` 和 `d`。
fn code_spans(row: &str) -> impl Iterator<Item = &str> {
    let mut parts = row.split('`');
    parts.next(); // 丢掉第一个反引号之前的内容
    parts
        .enumerate()
        .filter(|(i, _)| i % 2 == 0)
        .map(|(_, span)| span)
}

/// 这一行指得到证据吗？明写「无截图」也算 —— 那是有意声明，不是漏写。
fn row_points_at_evidence(row: &str) -> bool {
    row.contains("无截图")
        || code_spans(row).any(|span| EVIDENCE_MARKERS.iter().any(|m| span.contains(m)))
}

/// §1 里表头含「证据」的表格的数据行。
///
/// 只认表头含「证据」的表：§1 开头那张「两个问题」的表（问题 / 判据命令 /
/// 依赖 git / 结果）讲的是判据怎么用，不是验证结论，不该被要求指证据。
fn evidence_table_rows(section: &str) -> Vec<String> {
    let lines: Vec<&str> = section.lines().collect();
    let mut rows = Vec::new();
    let mut in_evidence_table = false;
    for (i, line) in lines.iter().enumerate() {
        let t = line.trim();
        if !t.starts_with('|') {
            in_evidence_table = false;
            continue;
        }
        if is_separator_row(t) {
            continue;
        }
        let next_is_separator = lines.get(i + 1).is_some_and(|n| is_separator_row(n));
        if next_is_separator {
            // 下一行是分隔行 ⇒ 这一行是表头。
            in_evidence_table = t.contains("证据");
            continue;
        }
        if in_evidence_table {
            rows.push(t.to_owned());
        }
    }
    rows
}

#[test]
fn runbook_rows_point_at_evidence() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let text = fs::read_to_string(root.join(RUNBOOK)).expect("docs/XHS_PUBLISH_ZH.md must exist");
    let rows = evidence_table_rows(verified_section(&text));

    // 解析退化会让整条守卫变成恒真：扫不到行就等于「没有违规」。
    assert!(
        rows.len() >= 10,
        "只扫到 {} 行带「证据」表头的数据行，可疑 —— 检查 verified_section / \
         evidence_table_rows 是否还能定位到 §1 的表格（现在应有 1.1–1.5 五张表）",
        rows.len()
    );

    let bad: Vec<&String> = rows
        .iter()
        .filter(|row| !row_points_at_evidence(row))
        .collect();
    assert!(
        bad.is_empty(),
        "「已验证」一节的每一行都必须指得到证据（截图 / 日志 / 源码路径 / `模块::符号`），\
         没有证据就写「无截图」，还没有证据就搬去「未验证」：\n{}\n\
         反引号里只有状态值（如 `cdp_events=[]`）不算证据 —— 要写产生它的那份产物。",
        bad.iter()
            .map(|row| format!("  {row}"))
            .collect::<Vec<_>>()
            .join("\n")
    );
}

/// 守卫自带的可视自检：证明它**会红**，而不是恒真空壳。
/// 删掉这个测试，整条规则就退化成「永远通过」——`invariants.toml` 抓不到那种退化。
#[test]
fn the_evidence_scan_rejects_rows_that_point_at_nothing() {
    assert!(
        !row_points_at_evidence("| 话题是真话题 | 通过 | 平台会自动识别 |"),
        "什么都没指的行必须被拒"
    );
    assert!(
        !row_points_at_evidence("| 段落有空行 | 已实现 | 参照 xiaohongshu-mcp 的做法 |"),
        "只有散文、没有证据引用的行必须被拒"
    );
    assert!(
        !row_points_at_evidence("| 上传后不崩 | 通过 | 同一次运行 `cdp_events=[]` |"),
        "反引号里只有状态值不算证据 —— 必须指向产生它的那份产物"
    );
    assert!(row_points_at_evidence(
        "| 发布成功 | 通过 | `publish-log/note-01.png` |"
    ));
    assert!(row_points_at_evidence(
        "| 切 tab | 真机观察，**无截图** | 不切时两个框都不存在 |"
    ));
    assert!(row_points_at_evidence(
        "| 发布判据 | 通过 | `src/xhs.rs::classify_publish` |"
    ));
}

/// 表头没有「证据」的表不该被检查：§1 开头那张「两个问题」的表讲的是判据怎么用。
#[test]
fn only_tables_with_an_evidence_column_are_checked() {
    let section = "## 1. 已验证\n\n\
| 问题 | 判据命令 | 依赖 git | 结果 |\n\
| --- | --- | --- | --- |\n\
| 哪几篇发过 | `xhs-evidence published` | 否 | exit 0 / 4 |\n\
\n\
### 1.1\n\n\
| 事实 | 证据 | 图上看得到什么 |\n\
| --- | --- | --- |\n\
| 两个按钮 | `publish-log/note-01.diag.png` | 底部并排 |\n\
\n\
## 2. 未验证\n";
    let rows = evidence_table_rows(verified_section(section));
    assert_eq!(rows.len(), 1, "应只扫到 1.1 那张表的一行：{rows:?}");
    assert!(rows[0].contains("两个按钮"));
}
