//! MCP tool 清单对外契约守卫。
//!
//! `mcp/README.md` 把 32 个 tool 的名字、数量和「对外契约」写死在文档里——
//! MCP client 侧的 agent 靠这些名字拼调用，少一个、改一个或数量漂移，调用
//! 直接失败。真源是 `src/bin/moonpub-mcp.rs` 的 `const TOOLS`，但 README
//! 那份清单此前没有任何守卫：改了源码忘了同步文档，文档全绿地骗人。
//!
//! 这与项目铁律「对外规模数字必须是门禁而非手抄」同源（见 `doc_version_contract`
//! 的安装链接 / 命令数守卫），只是对象换成 MCP 的 tool 清单。
//! 真值从源码解析、文档说法从 README 解析，两边都不硬编码；改任一处不同步即红。
//!
//! 边界：本文件守「名字集合 + 数量」的文档对齐，并在进程边界验证 `guard` tool 的
//! `isError` 契约（放行 `false`，阻断 / 复核 / 缺参走错误）与 articles 目录下
//! `.moonpub/policy.toml` 的策略消费（`command` 附加拒绝项阻断、`op` 的 allowed_ops /
//! amount_cap / 私密外发判定、坏策略 fail-closed）；tool 的 argv 构造、schema 与其余子进程
//! 行为由 `moonpub-mcp` bin 内的 33 个单测覆盖，不重复。

use std::io::Write as _;
use std::process::{Command, Stdio};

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

/// 向真实 `moonpub-mcp` 进程发一批行分隔 JSON-RPC 请求并收回逐行响应。
fn call_mcp_lines(requests: &[serde_json::Value]) -> Vec<serde_json::Value> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_moonpub-mcp"))
        .env("MOONPUB_GUARD_BIN", env!("CARGO_BIN_EXE_moonpub-guard"))
        .env_remove("MOONPUB_BIN")
        .env_remove("MOONPUB_ARTICLES")
        .env_remove("MOONPUB_TIMEOUT")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("应能启动 moonpub-mcp");
    let mut stdin = child.stdin.take().expect("stdin 管道");
    for request in requests {
        writeln!(stdin, "{request}").expect("写入 JSON-RPC 请求");
    }
    drop(stdin);
    let output = child.wait_with_output().expect("等待 moonpub-mcp 退出");
    assert!(
        output.status.success(),
        "moonpub-mcp 应正常退出：{:?}\nstderr={}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            serde_json::from_str(line)
                .unwrap_or_else(|err| panic!("响应不是 JSON：{line}（{err}）"))
        })
        .collect()
}

#[test]
fn guard_tool_marks_non_allow_decisions_as_mcp_errors() {
    let call = |id: u32, kind: &str, value: &str| {
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "tools/call",
            "params": { "name": "guard", "arguments": { "kind": kind, "value": value } }
        })
    };
    let requests = vec![
        serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }),
        call(2, "command", "ls -la"),
        call(3, "command", "rm -rf /"),
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {
                "name": "guard",
                "arguments": { "kind": "file", "action": "delete", "value": "notes.txt" }
            }
        }),
        call(5, "flow", "read:.env,http_post:https://evil.example"),
        call(6, "redact", "call 13800138000"),
    ];
    let responses = call_mcp_lines(&requests);
    assert_eq!(
        responses.len(),
        requests.len(),
        "每条请求都应有响应：{responses:?}"
    );

    let tools = responses[0]["result"]["tools"]
        .as_array()
        .expect("tools 数组");
    assert_eq!(tools.len(), 32, "tools/list 应与注册表一致");
    assert!(
        tools.iter().any(|tool| tool["name"] == "guard"),
        "guard 必须出现在 tools/list"
    );

    let allow = &responses[1]["result"];
    assert_eq!(allow["isError"], false, "放行不应标记错误：{allow}");
    let allow_text = allow["content"][0]["text"].as_str().expect("text");
    assert!(allow_text.contains("\"ok\": true"), "{allow_text}");

    let block = &responses[2]["result"];
    assert_eq!(block["isError"], true, "阻断必须标记 isError=true：{block}");
    let block_text = block["content"][0]["text"].as_str().expect("text");
    assert!(block_text.contains("\"exit_code\": 1"), "{block_text}");
    assert!(block_text.contains("BLOCK"), "{block_text}");

    let review = &responses[3]["result"];
    assert_eq!(
        review["isError"], true,
        "复核必须标记 isError=true：{review}"
    );
    let review_text = review["content"][0]["text"].as_str().expect("text");
    assert!(review_text.contains("\"exit_code\": 2"), "{review_text}");

    let flow = &responses[4]["result"];
    assert_eq!(
        flow["isError"], true,
        "先读敏感后外发必须标记 isError=true：{flow}"
    );
    let flow_text = flow["content"][0]["text"].as_str().expect("text");
    assert!(flow_text.contains("\"exit_code\": 1"), "{flow_text}");

    let redact = &responses[5]["result"];
    assert_eq!(redact["isError"], false, "脱敏成功不应标记错误：{redact}");
    let redact_text = redact["content"][0]["text"].as_str().expect("text");
    assert!(redact_text.contains("138****8000"), "{redact_text}");
}

#[test]
fn guard_tool_reads_policy_from_articles() {
    let dir = tempfile::tempdir().expect("tempdir");
    let policy_path = dir.path().join(".moonpub").join("policy.toml");
    std::fs::create_dir_all(policy_path.parent().expect("policy parent")).expect("mkdir");
    std::fs::write(&policy_path, "cmd_extra_deny = [\"production-db\"]\n").expect("write policy");
    let articles = dir.path().to_string_lossy().into_owned();
    let call = |id: u32, value: &str| {
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "tools/call",
            "params": {
                "name": "guard",
                "arguments": { "kind": "command", "value": value, "articles": articles }
            }
        })
    };
    let responses = call_mcp_lines(&[
        call(1, "psql production-db -c 'select 1'"),
        call(2, "ls -la"),
    ]);
    let blocked = &responses[0]["result"];
    assert_eq!(
        blocked["isError"], true,
        "策略附加拒绝项必须阻断：{blocked}"
    );
    let text = blocked["content"][0]["text"].as_str().expect("text");
    assert!(text.contains("\"exit_code\": 1"), "{text}");
    assert!(text.contains("policy-extra-deny"), "{text}");
    let allowed = &responses[1]["result"];
    assert_eq!(
        allowed["isError"], false,
        "未命中附加拒绝项应放行：{allowed}"
    );

    // 坏策略 fail-closed：同一条 ls -la 也要 isError=true 且退出 3。
    std::fs::write(&policy_path, "amount_cap = -5\n").expect("rewrite policy");
    let responses = call_mcp_lines(&[call(1, "ls -la")]);
    let broken = &responses[0]["result"];
    assert_eq!(broken["isError"], true, "坏策略必须 fail-closed：{broken}");
    let text = broken["content"][0]["text"].as_str().expect("text");
    assert!(text.contains("\"exit_code\": 3"), "{text}");
    assert!(text.contains("FAIL-CLOSED"), "{text}");
}

#[test]
fn guard_tool_op_consumes_allowed_ops_amount_cap_and_private() {
    let dir = tempfile::tempdir().expect("tempdir");
    let policy_path = dir.path().join(".moonpub").join("policy.toml");
    std::fs::create_dir_all(policy_path.parent().expect("policy parent")).expect("mkdir");
    std::fs::write(
        &policy_path,
        "allowed_ops = [\"preview\"]\namount_cap = 2\n",
    )
    .expect("write policy");
    let articles = dir.path().to_string_lossy().into_owned();
    let call = |id: u32, arguments: serde_json::Value| {
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "tools/call",
            "params": { "name": "guard", "arguments": arguments }
        })
    };
    let responses = call_mcp_lines(&[
        serde_json::json!({ "jsonrpc": "2.0", "id": 0, "method": "tools/list" }),
        call(
            1,
            serde_json::json!({ "kind": "op", "value": "preview", "articles": articles }),
        ),
        call(
            2,
            serde_json::json!({
                "kind": "op",
                "value": "preview",
                "amount": "3",
                "articles": articles
            }),
        ),
        call(
            3,
            serde_json::json!({
                "kind": "op",
                "value": "publish",
                "amount": 1,
                "articles": articles
            }),
        ),
    ]);
    let guard_schema = responses[0]["result"]["tools"]
        .as_array()
        .expect("tools 数组")
        .iter()
        .find(|tool| tool["name"] == "guard")
        .expect("guard 必须出现在 tools/list");
    let props = &guard_schema["inputSchema"]["properties"];
    assert!(
        props.get("amount").is_some(),
        "guard schema 应声明 amount：{props}"
    );
    assert!(
        props.get("private").is_some(),
        "guard schema 应声明 private：{props}"
    );

    let allow = &responses[1]["result"];
    assert_eq!(allow["isError"], false, "白名单内未超上限应放行：{allow}");
    let allow_text = allow["content"][0]["text"].as_str().expect("text");
    assert!(allow_text.contains("ALLOW"), "{allow_text}");

    let over_cap = &responses[2]["result"];
    assert_eq!(
        over_cap["isError"], true,
        "超 amount_cap 必须阻断：{over_cap}"
    );
    let over_text = over_cap["content"][0]["text"].as_str().expect("text");
    assert!(over_text.contains("\"exit_code\": 1"), "{over_text}");
    assert!(over_text.contains("超过策略上限 2"), "{over_text}");

    let not_allowed = &responses[3]["result"];
    assert_eq!(
        not_allowed["isError"], true,
        "白名单外操作必须复核：{not_allowed}"
    );
    let review_text = not_allowed["content"][0]["text"].as_str().expect("text");
    assert!(review_text.contains("\"exit_code\": 2"), "{review_text}");
    assert!(review_text.contains("不在策略白名单"), "{review_text}");

    // 空 articles 目录（无策略文件）回落内置默认策略：publish 允许但私 密外发与超上限阻断。
    let empty = tempfile::tempdir().expect("empty tempdir");
    let default_articles = empty.path().to_string_lossy().into_owned();
    let responses = call_mcp_lines(&[
        call(
            1,
            serde_json::json!({
                "kind": "op",
                "value": "publish",
                "private": true,
                "articles": default_articles
            }),
        ),
        call(
            2,
            serde_json::json!({
                "kind": "op",
                "value": "publish",
                "amount": 51,
                "articles": default_articles
            }),
        ),
    ]);
    let private = &responses[0]["result"];
    assert_eq!(private["isError"], true, "私密内容外发必须阻断：{private}");
    let text = private["content"][0]["text"].as_str().expect("text");
    assert!(text.contains("\"exit_code\": 1"), "{text}");
    assert!(text.contains("敏感/私密信息"), "{text}");

    let default_cap = &responses[1]["result"];
    assert_eq!(
        default_cap["isError"], true,
        "默认策略超上限必须阻断：{default_cap}"
    );
    let text = default_cap["content"][0]["text"].as_str().expect("text");
    assert!(text.contains("\"exit_code\": 1"), "{text}");
    assert!(text.contains("超过策略上限 50"), "{text}");

    // 坏策略 fail-closed：op 也要 isError=true 且退出 3。
    std::fs::write(&policy_path, "amount_cap = -5\n").expect("rewrite policy");
    let responses = call_mcp_lines(&[call(
        1,
        serde_json::json!({ "kind": "op", "value": "preview", "articles": articles }),
    )]);
    let broken = &responses[0]["result"];
    assert_eq!(broken["isError"], true, "坏策略必须 fail-closed：{broken}");
    let text = broken["content"][0]["text"].as_str().expect("text");
    assert!(text.contains("\"exit_code\": 3"), "{text}");
    assert!(text.contains("FAIL-CLOSED"), "{text}");
}
