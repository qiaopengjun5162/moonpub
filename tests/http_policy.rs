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
const FORBIDDEN: &[&str] = &[
    "AgentBuilder::new(",
    "ureq::get(",
    "ureq::post(",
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
        "只有 {users} 个模块用了共享工厂，微信 API / 控制台 / 封面下载 / AI 至少各一处"
    );

    // 违规检测本身要能报出东西：拿一条故意的样本喂给它。
    let sample = vec![(
        PathBuf::from("src/not_a_real_module.rs"),
        "fn f() { let _ = ureq::get(url).call(); }".to_owned(),
    )];
    assert_eq!(
        violations(&sample).len(),
        1,
        "违规检测对一条明显的裸 ureq 调用毫无反应"
    );
}
