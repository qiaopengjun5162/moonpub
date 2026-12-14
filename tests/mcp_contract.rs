//! MCP tool 清单对外契约守卫。
//!
//! `mcp/README.md` 把 21 个 tool 的名字、数量和「对外契约」写死在文档里——
//! MCP client 侧的 agent 靠这些名字拼调用，少一个、改一个或数量漂移，调用
//! 直接失败。真源是 `src/bin/moonpub-mcp.rs` 的 `const TOOLS`，但 README
//! 那份清单此前没有任何守卫：改了源码忘了同步文档，文档全绿地骗人。
//!
//! 这与项目铁律「对外规模数字必须是门禁而非手抄」同源（见 `doc_version_contract`
//! 的安装链接 / 命令数守卫），只是对象换成 MCP 的 tool 清单。
//! 真值从源码解析、文档说法从 README 解析，两边都不硬编码；改任一处不同步即红。
//!
//! 边界：只守「名字集合 + 数量」的对齐，不测 tool 的 argv 构造 / schema /
//! 子进程行为——那些由 `moonpub-mcp` bin 内的 23 个单测覆盖，不重复。

const MCP_SRC: &str = include_str!("../src/bin/moonpub-mcp.rs");
const MCP_README: &str = include_str!("../mcp/README.md");

/// 从 `const TOOLS: &[Tool] = &[...];` 里按 `Tool {` 块解析顶层 tool 名。
/// 每块只取第一个 `name: "..."`，避开 params 里的参数名。
fn source_tool_names() -> Vec<&'static str> {
    let start = MCP_SRC
        .find("const TOOLS: &[Tool] = &[")
        .expect("moonpub-mcp.rs 必须保留 const TOOLS 声明");
    let after = &MCP_SRC[start..];
    let end_rel = after.find("\n];").expect("const TOOLS 必须以 \\n]; 结束");
    let block = &after[..end_rel];

    let mut names = Vec::new();
    for chunk in block.split("\n    Tool {").skip(1) {
        // 取该 Tool 块的第一个 `name: "..."`
        if let Some(rest) = chunk.find("name: \"") {
            let tail = &chunk[rest + "name: \"".len()..];
            if let Some(close) = tail.find('"') {
                names.push(&tail[..close]);
            }
        }
    }
    names
}

/// 从 README 的「## 可用 tools」段里取所有反引号包裹的 tool 名。
/// 限定在该段内，避开「注意事项」段的 `--screenshot` / `40007` 等干扰。
fn documented_tool_names() -> Vec<&'static str> {
    let seg = MCP_README
        .split("## 可用 tools")
        .nth(1)
        .expect("README 必须保留「## 可用 tools」段")
        .split("## 注意事项")
        .next()
        .expect("「## 可用 tools」段必须以「## 注意事项」结束");

    let mut names = Vec::new();
    let mut rest = seg;
    while let Some(open) = rest.find('`') {
        let after_open = &rest[open + 1..];
        if let Some(close) = after_open.find('`') {
            let token = &after_open[..close];
            // tool 名是 snake_case；跳过形如 `moonpub ...` 的整命令示例
            if !token.is_empty()
                && token
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c == '_' || c.is_ascii_digit())
            {
                names.push(token);
            }
            rest = &after_open[close + 1..];
        } else {
            break;
        }
    }
    names
}

#[test]
fn mcp_readme_tool_list_matches_source_registry() {
    let source = source_tool_names();
    let documented = documented_tool_names();

    // 反恒真：解析漂移把任一侧读成空/极少时报错，不让守卫恒真通过。
    assert!(
        source.len() >= 20,
        "从 moonpub-mcp.rs 解析到的 tool 数异常：{}（期望 >=20）",
        source.len()
    );
    assert!(
        documented.len() >= 20,
        "从 README 解析到的 tool 数异常：{}（期望 >=20）",
        documented.len()
    );

    let source_set: std::collections::BTreeSet<_> = source.iter().copied().collect();
    let documented_set: std::collections::BTreeSet<_> = documented.iter().copied().collect();

    let missing: Vec<_> = source_set.difference(&documented_set).copied().collect();
    assert!(
        missing.is_empty(),
        "源码有但 README「可用 tools」段缺失的 tool：{missing:?}（MCP client 照文档拼调用会失败）"
    );
    let extra: Vec<_> = documented_set.difference(&source_set).copied().collect();
    assert!(
        extra.is_empty(),
        "README 写了但源码未注册的 tool：{extra:?}（照文档调用会得到未知方法）"
    );

    // README 的「共 N 个」说法必须等于源码注册数。
    let seg = MCP_README
        .split("## 可用 tools")
        .nth(1)
        .expect("README 必须保留「## 可用 tools」段")
        .split("## 注意事项")
        .next()
        .expect("段尾锚点缺失");
    let claim = seg
        .find("共 ")
        .and_then(|i| {
            let tail = &seg[i + "共 ".len()..];
            let digits: String = tail.chars().take_while(|c| c.is_ascii_digit()).collect();
            digits.parse::<usize>().ok()
        })
        .expect("README「可用 tools」段必须保留「共 N 个」的说法");
    assert_eq!(
        claim,
        source.len(),
        "README「共 {claim} 个」与源码注册的 {} 个 tool 不一致",
        source.len()
    );
}
