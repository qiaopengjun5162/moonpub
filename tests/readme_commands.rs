//! README 命令可解析性守卫。
//!
//! README 是陌生人第一次接触 moonpub 的全部——里面写的命令跑不通就没人继续。
//! 现有 `doc_version_contract` 只保证「注册命令名出现在 README」，不保证
//! 「README 里带那些 flag 的命令真能被解析」。加 flag、改参数规则、删选项后，
//! 名字还在、测试全绿，但用户照着 README 敲会失败。这道测试堵住这个方向。
//!
//! 借鉴 assay 的 `check-readme-commands.sh`。边界：只测「命令能被解析」，
//! 不测「命令能真跑」（那需要真实文件/微信凭证，属集成测试之外）。
//! 数据源是真实 README（`include_str!`），改文档自动纳入守卫。

use moonpub::cli::Options;

const README: &str = include_str!("../README.md");

/// 把 README 里的一行 `moonpub ...` 变成可喂给解析器的 argv。
/// 只做确定性的占位符替换，不做 shell 求值——README 命令是文档示例，不是要执行的脚本。
fn argv_from_line(line: &str) -> Option<Vec<String>> {
    let mut s = line.trim().to_owned();
    // 行尾注释：任意「空白 + #」都算（含单空格）
    if let Some(i) = s.find(" #") {
        s.truncate(i);
    }
    let body = s.strip_prefix("moonpub ")?.trim();
    if body.is_empty() {
        return None;
    }

    // 极简 shell 分词：按空白切，引号内的空格保留。
    let mut parts: Vec<String> = vec![];
    let mut cur = String::new();
    let mut quote = '\0';
    for ch in body.chars() {
        if quote != '\0' {
            if ch == quote {
                quote = '\0';
            } else {
                cur.push(ch);
            }
        } else if ch == '"' || ch == '\'' {
            quote = ch;
        } else if ch.is_whitespace() {
            if !cur.is_empty() {
                parts.push(std::mem::take(&mut cur));
            }
        } else {
            cur.push(ch);
        }
    }
    if !cur.is_empty() {
        parts.push(cur);
    }

    // 占位符替换：让文档示例能过解析器。这些是 README 里明确的可识别模式。
    for p in &mut parts {
        if (p.starts_with('<') && p.ends_with('>')) || p == "wx***" || p == "your_secret" {
            *p = "x".to_owned();
        } else if p.contains('|') {
            // `--style editorial|swiss|...` 是枚举展示，取第一个真实值。
            *p = p.split('|').next().unwrap_or("x").to_owned();
        }
    }
    Some(parts)
}

#[test]
fn readme_moonpub_commands_are_parseable() {
    let mut checked = 0usize;
    let mut failures: Vec<String> = vec![];

    for (i, line) in README.lines().enumerate() {
        let Some(argv) = argv_from_line(line) else {
            continue;
        };
        checked += 1;
        if let Err(err) = Options::parse(argv.clone()) {
            failures.push(format!("README L{}: {:?} -> {err}", i + 1, argv));
        }
    }

    assert!(
        checked >= 20,
        "只从 README 抽出 {checked} 条 moonpub 命令——抽取逻辑可能坏了（问卷符/前缀变动），守卫失效"
    );
    assert!(
        failures.is_empty(),
        "README 里有命令无法被解析（用户照抄会失败）：\n{}",
        failures.join("\n")
    );
}
