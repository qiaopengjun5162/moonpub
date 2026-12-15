//! 出站 HTTP 必须经过 `http_client`：超时与代理策略只在那里实现。
//!
//! 这条规则的由来：`ureq` 2.x 的 `timeout_read` / `timeout_write` 默认是
//! **`None`**（读会无限等），只有建连有 30 秒上限。所以「顺手 `ureq::get(...)`
//! 一下」就是在写一条会永久挂起的调用路径——而它在本地、在 mock 服务器上、
//! 在网络正常时全都能跑通，只有服务端「收下请求却不回包」时才暴露。之前的
//! 五处调用点各拼各的 agent，就是这样长出来的。
//!
//! 这里只在源码文本上找**代码形状**的模式（带括号的调用/构造），不找裸的
//! `ureq` 三个字母：后者在注释与文档串里到处都是，扫它只会逼人写绕口令。

use std::fs;
use std::path::{Path, PathBuf};

/// 唯一允许自己拼 agent 的文件：它就是策略本身。
const FACTORY: &str = "src/http_client.rs";

/// 绕开策略的写法。带括号是刻意的——这些形状不会出现在散文里。
///
/// 覆盖面必须是 `ureq` 2.x 全部「顶层便捷函数 + 默认 agent 构造」，少一个就是一个
/// 绕过口：`ureq::head(url).call()` 跟当年的 `ureq::get` 一样会无限等读。方法名清单
/// 对照 ureq 2.12.1 的 `lib.rs`：`get/head/put/patch/delete/post/request/request_url/agent`，
/// 加上 `Agent::new`（默认配置同样 `timeout_read: None`）。
const FORBIDDEN: &[&str] = &[
    "AgentBuilder::new(",
    "Agent::new(",
    "ureq::get(",
    "ureq::head(",
    "ureq::put(",
    "ureq::patch(",
    "ureq::delete(",
    "ureq::post(",
    "ureq::request(",
    "ureq::request_url(",
    "ureq::agent(",
    "ureq::Proxy::new(",
];

fn source_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            source_files(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

/// 返回 `file:line: pattern` 形式的违规清单。
fn violations(sources: &[(PathBuf, String)]) -> Vec<String> {
    let mut found = Vec::new();
    for (path, text) in sources {
        if path.to_string_lossy().ends_with(FACTORY) {
            continue;
        }
        for (index, line) in text.lines().enumerate() {
            for pattern in FORBIDDEN {
                if line.contains(pattern) {
                    found.push(format!("{}:{}: {pattern}", path.display(), index + 1));
                }
            }
        }
    }
    found
}

fn read_sources() -> Vec<(PathBuf, String)> {
    let mut files = Vec::new();
    source_files(Path::new("src"), &mut files);
    files
        .into_iter()
        .filter_map(|path| {
            let text = fs::read_to_string(&path).ok()?;
            Some((path, text))
        })
        .collect()
}

#[test]
fn outbound_http_only_goes_through_the_shared_factory() {
    let found = violations(&read_sources());
    assert!(
        found.is_empty(),
        "这些地方绕开了 http_client 的超时/代理策略，请改用 http_client::agent_for：\n{}",
        found.join("\n")
    );
}

/// 发起请求的那一行：只有这些形状会产生带 URL 的 `ureq::Error`。
const REQUEST_CALLS: &[&str] = &[
    ".call()",
    ".send_string(",
    ".send_json(",
    ".send_bytes(",
    ".send_form(",
];

/// 需要看上下文才算数的请求形状：裸 `.send(` 同时是 ureq 的通用发送和
/// `mpsc::Sender::send`（`media_meta.rs` 与 `http_client.rs` 里的 `tx.send(..)` 就是后者），
/// 直接收进 `REQUEST_CALLS` 会让通道发送也被要求「10 行内出现 error_text」，
/// 那只会逼人给守卫让路。ureq 的 `Request::send` 只存在于以 HTTP 方法开头的
/// 链式调用里，所以往上看几行找链头就能区分。
///
/// 不这么做的代价是真实的：`youtube/api.rs` 的 resumable 上传就是 `.send(&mut file)`，
/// 不收它等于「视频上传那一行的凭据泄露」没人管——而它恰恰是整条链里 URL 最长的一处。
const CONTEXT_REQUEST_CALLS: &[&str] = &[".send("];

/// 往回找链头时算作「这是一次 HTTP 请求」的形状。
const CHAIN_OPENERS: &[&str] = &[
    ".get(",
    ".post(",
    ".put(",
    ".patch(",
    ".delete(",
    ".head(",
    "agent_for",
    "http_client::",
];

/// 往回看这么多行找链头。rustfmt 会把长链拆行，但 `agent.put(url)?` 到
/// `.send(reader)` 之间一般不会超过三行，留一点余量。
const CHAIN_WINDOW: usize = 6;

/// 这一行的 `.send(` 是不是 ureq 的发送。
fn is_http_send(lines: &[&str], index: usize) -> bool {
    let start = index.saturating_sub(CHAIN_WINDOW);
    lines[start..index]
        .iter()
        .any(|earlier| CHAIN_OPENERS.iter().any(|opener| earlier.contains(opener)))
}

/// 请求行往后看这么多行，必须出现一个安全出口。
const ERROR_WINDOW: usize = 10;

/// 两个安全出口：前者只产文本，后者拆状态码 + 体（体的部分由调用点自己 scrub）。
const SAFE_EXITS: &[&str] = &["error_text(", "error_status_and_body("];

/// 返回 `file:line: pattern` 形式的违规清单：发起请求之后没有把 `ureq::Error`
/// 交给安全出口的调用点。
///
/// 存在的理由：ureq 2.x 的 `Display` 会把完整 URL 写进错误串（`Error::Status`
/// 写 `response.get_url()`，`Transport` 在 `self.url` 存在时先写 URL，而
/// `request.rs` 给每个连接错误挂上 URL）。微信 token URL 明文带 `appid` 与
/// `secret`、cookie 通道带 `token`、B 站投稿带 `csrf`、远程封面与 AI 图片下载
/// 可能是预签名地址——`format!("...: {e}")` 就是把凭据写进 stderr 和 `--json`
/// 输出，而报错正是用户会复制贴进 issue 的东西。
///
/// **边界（务必先读）：** 这是源码文本上的启发式，只看「请求行之后 10 行内
/// 有没有安全出口」。它抓不到「调了 `error_text` 却把结果丢掉的写法」，也分不
/// 清窗口内那个 `error_text` 是不是在管另一个错误；新增调用点时仍要人看一遍。
fn unscrubbed_error_sites(sources: &[(PathBuf, String)]) -> Vec<String> {
    let mut found = Vec::new();
    for (path, text) in sources {
        if path.to_string_lossy().ends_with(FACTORY) {
            continue;
        }
        let lines: Vec<&str> = text.lines().collect();
        for (index, line) in lines.iter().enumerate() {
            let pattern = if REQUEST_CALLS.iter().any(|p| line.contains(*p)) {
                REQUEST_CALLS.iter().find(|p| line.contains(*p)).copied()
            } else if CONTEXT_REQUEST_CALLS.iter().any(|p| line.contains(*p))
                && is_http_send(&lines, index)
            {
                CONTEXT_REQUEST_CALLS
                    .iter()
                    .find(|p| line.contains(*p))
                    .copied()
            } else {
                None
            };
            let Some(pattern) = pattern else {
                continue;
            };
            let end = (index + ERROR_WINDOW).min(lines.len());
            let window = lines[index..end].join("\n");
            if !SAFE_EXITS.iter().any(|exit| window.contains(exit)) {
                found.push(format!(
                    "{}:{}: {pattern} 之后 {} 行内没有 {}",
                    path.display(),
                    index + 1,
                    ERROR_WINDOW,
                    SAFE_EXITS.join(" / "),
                ));
            }
        }
    }
    found
}

#[test]
fn ureq_errors_never_reach_a_message_unscrubbed() {
    let found = unscrubbed_error_sites(&read_sources());
    assert!(
        found.is_empty(),
        "这些调用点会把带 URL（可能带凭据）的 ureq 错误直接拼进报错，\
         请改用 http_client::error_text / error_status_and_body：\n{}",
        found.join("\n")
    );
}

/// 上面那条守卫的扫描器自检。
///
/// 两个方向都要钉：扫不到树（恒绿）与对明显违规毫无反应（同样是恒绿）。
#[test]
fn the_error_scanner_catches_an_unscrubbed_call_site() {
    let sources = read_sources();
    let sites = sources
        .iter()
        .filter(|(path, _)| !path.to_string_lossy().ends_with(FACTORY))
        .flat_map(|(_, text)| {
            let lines: Vec<&str> = text.lines().collect();
            (0..lines.len()).filter_map(move |index| {
                let line = lines[index];
                if REQUEST_CALLS.iter().any(|p| line.contains(*p))
                    || (CONTEXT_REQUEST_CALLS.iter().any(|p| line.contains(*p))
                        && is_http_send(&lines, index))
                {
                    Some(())
                } else {
                    None
                }
            })
        })
        .count();
    assert!(
        sites >= 15,
        "只找到 {sites} 个发起请求的调用点，REQUEST_CALLS 可能已经过时"
    );

    let sample = vec![(
        PathBuf::from("src/not_a_real_module.rs"),
        "fn f() {\n    let _ = agent.get(url).call()\n        .map_err(|e| AppError::X(format!(\"boom: {e}\")))?;\n}".to_owned(),
    )];
    assert_eq!(
        unscrubbed_error_sites(&sample).len(),
        1,
        "违规检测对一条直接把 ureq 错误拼进消息的调用点毫无反应"
    );

    let safe = vec![(
        PathBuf::from("src/not_a_real_module.rs"),
        "fn f() {\n    let _ = agent.get(url).call()\n        .map_err(|e| X(error_text(&e)))?;\n}"
            .to_owned(),
    )];
    assert!(
        unscrubbed_error_sites(&safe).is_empty(),
        "接了 error_text 的调用点被误报成违规"
    );

    // `.send(` 靠上下文区分，两个方向都要钉：它必须能抓到 HTTP 链式发送（否则
    // youtube 的上传行就是守卫盲区），也必须对通道发送保持静音（否则守卫只会
    // 逼人把 `tx.send` 改名来绕它）。
    let unscrubbed_send = vec![(
        PathBuf::from("src/not_a_real_module.rs"),
        "fn f() {\n    let agent = http_client::agent_for(url)?;\n    let _ = agent.put(upload_url)\n        .send(&mut file)\n        .map_err(|e| AppError::X(format!(\"boom: {e}\")))?;\n}"
            .to_owned(),
    )];
    assert!(
        unscrubbed_error_sites(&unscrubbed_send)
            .iter()
            .any(|violation| violation.contains(".send(")),
        "违规检测对 ureq 的 .send(reader) 毫无反应：上传那一行没人守"
    );

    let channel_send = vec![(
        PathBuf::from("src/not_a_real_module.rs"),
        "fn f() {\n    let (tx, rx) = mpsc::channel();\n    for item in items {\n        let _ = tx.send(scan(item));\n    }\n    drop(rx);\n}"
            .to_owned(),
    )];
    assert!(
        unscrubbed_error_sites(&channel_send).is_empty(),
        "mpsc 的 tx.send(..) 被误报成 HTTP 调用点：{}",
        unscrubbed_error_sites(&channel_send).join(" / ")
    );

    let scrubbed_send = vec![(
        PathBuf::from("src/not_a_real_module.rs"),
        "fn f() {\n    let agent = http_client::agent_for(url)?;\n    let _ = agent.put(upload_url)\n        .send(&mut file)\n        .map_err(|e| X(error_text(&e)))?;\n}"
            .to_owned(),
    )];
    assert!(
        unscrubbed_error_sites(&scrubbed_send).is_empty(),
        "接了 error_text 的 .send(reader) 被误报成违规"
    );
}

/// 扫描器自检：上面那条测试只有在**真的读到了源码**时才有意义。
///
/// 两种失效方式都见过：路径写错（`src` 变成不存在 → 零违规 → 恒绿），以及
/// 工厂被改名/挪走（`FACTORY` 指向不存在的文件 → 连它自己都进不了排除名单）。
#[test]
fn the_scanner_actually_reads_the_tree() {
    let sources = read_sources();
    assert!(
        sources.len() >= 70,
        "只读到 {} 个源文件，路径或扩展名判断出问题了",
        sources.len()
    );

    let factory = sources
        .iter()
        .find(|(path, _)| path.to_string_lossy().ends_with(FACTORY))
        .unwrap_or_else(|| panic!("{FACTORY} 不在扫描结果里，策略文件被改名或挪走了"));
    assert!(
        factory.1.contains("AgentBuilder::new("),
        "{FACTORY} 里没有 agent 构造调用，扫描模式可能已经过时"
    );

    // 工厂确实被业务模块使用；只删调用点不算通过，这个函数得有人用。
    let users = sources
        .iter()
        .filter(|(path, text)| {
            !path.to_string_lossy().ends_with(FACTORY) && text.contains("http_client::agent_")
        })
        .count();
    assert!(
        users >= 4,
        "只有 {users} 个模块用了共享工厂，微信 API / 控制台 / 封面下载 / AI / 外链探测至少各一处"
    );

    // 违规检测本身要能报出东西：逐条喂样本，证明清单里没有「写了名字但检不出来」
    // 的模式。只喂一条 `ureq::get(` 样本的自检，对其它 11 条一样盲。
    let samples = FORBIDDEN
        .iter()
        .map(|pattern| format!("    let _ = {pattern}url);"))
        .collect::<Vec<_>>()
        .join("\n");
    let sample = vec![(
        PathBuf::from("src/not_a_real_module.rs"),
        format!("fn f() {{\n{samples}\n}}\n"),
    )];
    let found = violations(&sample);
    for pattern in FORBIDDEN {
        assert!(
            found.iter().any(|violation| violation.ends_with(pattern)),
            "违规检测对 {pattern} 毫无反应：FORBIDDEN 里有一条检不出的模式"
        );
    }
    assert_eq!(
        found.len(),
        FORBIDDEN.len(),
        "样本里每行只该命中一条模式，多了说明模式互相重叠：{}",
        found.join(" / ")
    );
}
