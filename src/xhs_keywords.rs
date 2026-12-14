//! 小红书搜索下拉词（只读、**不登录**）：从一个种子词出发，读搜索框的联想词。
//!
//! 数据来源是 explore 页搜索框的联想面板（`.sug-container-wrapper .sug-item`），
//! 由页面自己在键入后异步请求并渲染，本模块只读 DOM 文本。
//!
//! **不登录是硬约束，不是默认选项**：登录后的联想词带个性化，同一个种子词在不同
//! 账号、不同时间会给出不同结果，词库不可复现；而且这条命令没有任何理由碰用户账号。
//! 所以这里强制一次性 profile（`open_browser(_, true)`）：既不读
//! `~/.config/moonpub/xhs-session.json`，也不调用 `ensure_login`。
//!
//! 只读边界：只导航到 explore 页、在搜索框里键入、读联想面板文本。不点搜索、不回车
//! 提交、不打开任何笔记、不发任何互动、不往账号里写任何东西。
//!
//! 不能自己直调联想接口：2026-12-13 实测裸 GET
//! `edith.xiaohongshu.com/api/sns/web/v1/search/recommend?keyword=<词>` 返回
//! `{"code":-1,"success":false}`，同一路径挂在 `www.xiaohongshu.com` 上返回
//! `create invoker failed, service: jarvis-gateway-default`——两条路都不通，所以只能
//! 让页面自己发请求、我们读 DOM。
//!
//! **不要把「10 条」写进任何契约**：2026-12-13 实测一级、二级都稳定给 10 条，但那是
//! 当天的观测值，不是平台承诺。本模块按实际读到的条数报告，读到几条就是几条。

//! **默认有头，不提供静默的 headless 降级**：2026-12-13 实测 headless 打开 explore 页
//! 直接拿到风控拦截页「安全限制 / 当前网络存在风险，请切换可靠网络后重试 / 300012」，
//! 一个联想词都读不到；同一个出口换成有头窗口就能读到 10 条真实一级词。`--headless`
//! 仍然保留给不同出口的用户，但失败时必须把拦截页说出来，不许把「被拦」报成
//! 「搜索框找不到」。

//! 意图分桶在 `src/xhs_intent.rs`：**纯本地句式启发式**，不联网、不调 AI、不读平台
//! 字段，判不出就留在 `unknown`（实测词库里这是大头）。标签只加在报告级 `intent` 上，
//! `nodes[].suggestions` 保持字符串数组不变。

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use chromiumoxide::Page;
use chromiumoxide::cdp::browser_protocol::input::InsertTextParams;
use chromiumoxide::layout::Point;
use serde::Serialize;

use crate::cdp;
use crate::xhs_intent;

/// 联想词面板所在的页面。未登录时这里会自动弹一个登录引导弹窗。
pub const EXPLORE_URL: &str = "https://www.xiaohongshu.com/explore";
/// 搜索框（2026-12-13 实测；未登录时 placeholder 是「登录探索更多内容」但可用）。
const SEARCH_INPUT: &str = "#search-input";
/// 联想面板里的单条联想词。命中部分在 `span.highlight`，整词取 `.sug-item` 的文本。
const SUGGESTION_ITEM: &str = ".sug-container-wrapper .sug-item";
/// 未登录时自动弹出的登录引导弹窗。
const LOGIN_MODAL: &str = ".login-modal";
/// 键入后先等这么久再开始读：前端有防抖，键入瞬间读到的多半是上一个词的面板。
const SETTLE_MS: u64 = 700;
/// 两次读取之间的间隔。
const POLL_MS: u64 = 400;
/// 等联想面板稳定的上限。
const SUGGEST_WAIT_MS: u64 = 8_000;
/// 打开页面后给首屏渲染的时间。
const PAGE_SETTLE_MS: u64 = 1_500;
/// 默认深度：只抓种子词的一级联想词。
pub const DEFAULT_DEPTH: usize = 1;
/// 深度上限。二级就是 1 + 10 + 100 的量级，再深没有实测依据。
pub const MAX_DEPTH: usize = 2;
/// 小红书风控拦截页的标题（2026-12-13 实测 headless 下 explore 页返回它）。
const BLOCK_PAGE_TITLE: &str = "安全限制";

pub const READ_ONLY_NOTICE: &str = "只读：只打开 explore 页、在搜索框键入并读联想面板；\
不登录、不点搜索、不提交、不打开笔记、不发任何互动。";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeywordsOptions {
    pub seed: String,
    /// 1 = 只抓种子词的一级联想词；2 = 对每个一级词再抓一层。
    pub depth: usize,
    /// 显式走 headless。默认 false（有头）：headless 实测会被风控拦。
    pub headless: bool,
    /// `--json` 时为 true：不往 stdout 打进度，免得结构化输出被污染。
    pub quiet: bool,
}

/// 一个词和它的联想词。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct KeywordNode {
    pub keyword: String,
    /// 种子词是 1，它的一级联想词是 2。
    pub depth: usize,
    pub suggestions: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct KeywordsReport {
    pub mode: &'static str,
    pub source_url: String,
    pub seed: String,
    pub depth: usize,
    pub nodes: Vec<KeywordNode>,
    /// 种子词 + 抓到的全部词去重后的数量。
    pub unique_keywords: usize,
    /// 每个不重复词的意图标签（本地句式启发式，见 `src/xhs_intent.rs`）。
    pub intent: xhs_intent::IntentSummary,
    pub notice: String,
}

/// 折叠内部空白并去掉首尾空格；空串返回 `None`。
///
/// 联想面板的 DOM 文本常带缩进和换行（`textContent` 会把子元素的排版空白一起吐出来），
/// 不折叠的话同一个词会因为排版不同被当成两个词。
pub fn normalize_keyword(raw: &str) -> Option<String> {
    let text = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    (!text.is_empty()).then_some(text)
}

/// 解析联想面板读回来的 JSON 字符串数组：折叠空白、丢空串、按首次出现顺序去重。
pub fn parse_suggestions(raw: &str) -> Result<Vec<String>, String> {
    let items: Vec<String> =
        serde_json::from_str(raw).map_err(|e| format!("联想词读回来不是字符串数组：{e}"))?;
    let mut out: Vec<String> = Vec::new();
    for item in items {
        let Some(text) = normalize_keyword(&item) else {
            continue;
        };
        if !out.contains(&text) {
            out.push(text);
        }
    }
    Ok(out)
}

/// 命中风控拦截页时给用户的提示：headless 与有头两种情况的原因不同。
pub fn block_hint(title: &str, headless: bool) -> Option<String> {
    if !title.contains(BLOCK_PAGE_TITLE) {
        return None;
    }
    let hint = if headless {
        "headless 在 2026-12-13 实测会被这道风控拦下，去掉 --headless 用默认的有头窗口重试"
    } else {
        "当前出口 IP 被判为风险网络，换一个网络后重试"
    };
    Some(format!("小红书返回风控拦截页「{title}」：{hint}"))
}

/// 稳定态判读：这一轮读到的词非空，且与上一轮完全一致。
///
/// 空面板永远不算稳定：键入后的前几百毫秒面板可能还没渲染，读到空就收手会把
/// 「还没出来」误当成「没有联想词」。
pub fn is_stable(previous: &[String], current: &[String]) -> bool {
    !current.is_empty() && previous == current
}

/// 报告里的词全集：种子词 + 每个节点的词 + 每条联想词，排序去重。
///
/// 意图分桶和报告里的 `unique_keywords` 计数必须用同一份集合，否则「标签数」和
/// 「不重复词数」对不上，读者没法判断标签是不是覆盖了全部词。
fn all_keywords<'a>(seed: &'a str, nodes: &'a [KeywordNode]) -> Vec<&'a str> {
    let mut all: Vec<&str> = vec![seed];
    for node in nodes {
        all.push(node.keyword.as_str());
        all.extend(node.suggestions.iter().map(String::as_str));
    }
    all.sort_unstable();
    all.dedup();
    all
}

pub fn build_report(seed: &str, depth: usize, nodes: Vec<KeywordNode>) -> KeywordsReport {
    let all = all_keywords(seed, &nodes);
    let unique_keywords = all.len();
    let intent = xhs_intent::tag_keywords(all);
    KeywordsReport {
        mode: "keywords",
        source_url: EXPLORE_URL.to_owned(),
        seed: seed.to_owned(),
        depth,
        unique_keywords,
        nodes,
        intent,
        notice: READ_ONLY_NOTICE.to_owned(),
    }
}

pub fn report_text(report: &KeywordsReport) -> String {
    let mut out = format!(
        "小红书下拉词（种子「{}」，深度 {}）\n",
        report.seed, report.depth
    );
    for (index, node) in report.nodes.iter().enumerate() {
        out.push_str(&format!(
            "  {}. {} → {} 条\n",
            index + 1,
            node.keyword,
            node.suggestions.len()
        ));
        for suggestion in &node.suggestions {
            out.push_str(&format!("     · {suggestion}\n"));
        }
    }
    out.push_str(&format!("  共 {} 个不重复词\n", report.unique_keywords));
    out.push_str(&xhs_intent::summary_text(&report.intent));
    out.push_str(&format!("  {}\n", report.notice));
    out.trim_end().to_owned()
}

// ── CDP 部分 ────────────────────────────────────────────────────────────────

async fn eval_string(page: &Page, js: &str) -> Result<String, String> {
    let result = page
        .evaluate(js)
        .await
        .map_err(|e| format!("页面求值失败：{e}"))?;
    Ok(result
        .value()
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_default())
}

fn js_str(text: &str) -> String {
    serde_json::to_string(text).unwrap_or_else(|_| "\"\"".to_owned())
}

/// 读联想面板。递归进 shadow root：页面结构变了也不至于一条都读不到。
fn suggestions_js() -> String {
    format!(
        r#"(() => {{
  const out = [];
  const roots = [];
  const walk = (r) => {{
    roots.push(r);
    let all;
    try {{ all = r.querySelectorAll('*'); }} catch (e) {{ return; }}
    for (let i = 0; i < all.length; i++) if (all[i].shadowRoot) walk(all[i].shadowRoot);
  }};
  walk(document);
  for (const root of roots) {{
    for (const el of root.querySelectorAll({item})) {{
      const text = (el.textContent || '').replace(/\s+/g, ' ').trim();
      if (text) out.push(text);
    }}
  }}
  return JSON.stringify(out);
}})()"#,
        item = js_str(SUGGESTION_ITEM)
    )
}

#[derive(Debug, Clone, PartialEq)]
struct InputState {
    found: bool,
    reachable: bool,
    value: String,
    x: f64,
    y: f64,
}

/// 搜索框状态：找得到吗、中心点能不能点到自己（没被弹窗挡住）、当前值、中心坐标。
///
/// `reachable` 用 `elementFromPoint` 判：中心点最上层的元素不是搜索框自己（或它的
/// 父子），就说明有东西盖着——盲点会把点击送到登录弹窗上。
fn input_state_js() -> String {
    format!(
        r#"(() => {{
  const input = document.querySelector({sel});
  if (!input) return JSON.stringify({{ found: false, reachable: false, value: '', x: 0, y: 0 }});
  const rect = input.getBoundingClientRect();
  const x = rect.left + rect.width / 2;
  const y = rect.top + rect.height / 2;
  const top = document.elementFromPoint(x, y);
  const reachable = !!top && (top === input || input.contains(top) || top.contains(input));
  return JSON.stringify({{ found: true, reachable, value: input.value || '', x, y }});
}})()"#,
        sel = js_str(SEARCH_INPUT)
    )
}

async fn input_state(page: &Page) -> Result<InputState, String> {
    let raw = eval_string(page, &input_state_js()).await?;
    let value: serde_json::Value =
        serde_json::from_str(&raw).map_err(|e| format!("搜索框状态不是合法 JSON：{e}"))?;
    Ok(InputState {
        found: value["found"].as_bool().unwrap_or(false),
        reachable: value["reachable"].as_bool().unwrap_or(false),
        value: value["value"].as_str().unwrap_or_default().to_owned(),
        x: value["x"].as_f64().unwrap_or(0.0),
        y: value["y"].as_f64().unwrap_or(0.0),
    })
}

async fn modal_visible(page: &Page) -> Result<bool, String> {
    let raw = eval_string(
        page,
        &format!(
            r#"(() => {{
  const modal = document.querySelector({sel});
  return JSON.stringify(!!modal && modal.getClientRects().length > 0);
}})()"#,
            sel = js_str(LOGIN_MODAL)
        ),
    )
    .await?;
    Ok(raw.trim() == "true")
}

/// 找登录弹窗里「只可能用来关闭」的控件坐标。
///
/// 三道限定，缺一不可：必须在弹窗内部（不碰页面别处的同名 class）、class 含 `close`、
/// 文字不超过 2 个字符（关闭按钮是图标；「登录」「扫码」这种大字一律排除）。
/// 点错成登录按钮就等于替用户去登录，那是这条命令绝对不能做的事。
const CLOSE_CANDIDATE_JS: &str = r#"(() => {
  const modal = document.querySelector('.login-modal');
  if (!modal) return 'none';
  for (const el of modal.querySelectorAll('[class*="close"]')) {
    if (el.getClientRects().length === 0) continue;
    const text = (el.textContent || '').trim();
    if (text.length > 2) continue;
    const rect = el.getBoundingClientRect();
    if (rect.width === 0 || rect.height === 0) continue;
    return JSON.stringify({ x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 });
  }
  return 'none';
})()"#;

/// 兜底：只把登录弹窗自身隐藏，不动任何父节点（动父节点可能把整页一起藏掉）。
const HIDE_MODAL_JS: &str = r#"(() => {
  const modal = document.querySelector('.login-modal');
  if (!modal) return 'none';
  modal.style.display = 'none';
  return 'hidden';
})()"#;

/// 关掉未登录时自动弹出的登录引导弹窗，让搜索框可点。
///
/// 依次尝试：可信点击弹窗内的关闭控件 → 可信 Escape → 隐藏弹窗自身。每步之后复核
/// 搜索框是否真的能点；都不行就报错，绝不「假装关了」然后盲点。
async fn dismiss_login_modal(page: &Page) -> Result<(), String> {
    if !modal_visible(page).await? {
        return Ok(());
    }
    let candidate = eval_string(page, CLOSE_CANDIDATE_JS).await?;
    if candidate != "none"
        && let Ok(point) = serde_json::from_str::<serde_json::Value>(&candidate)
    {
        let x = point["x"].as_f64().unwrap_or(0.0);
        let y = point["y"].as_f64().unwrap_or(0.0);
        let _ = page.click(Point::new(x, y)).await;
        cdp::sleep_ms(400).await;
    }
    if modal_visible(page).await? {
        // Escape 是可信按键；页面不认就当没发过。按键要挂在元素上：公开的
        // `chromiumoxide::Page` 没有 `press_key`，只有 `Element` 有。
        if let Ok(input) = page.find_element(SEARCH_INPUT).await {
            let _ = input.press_key("Escape").await;
        }
        cdp::sleep_ms(400).await;
    }
    if modal_visible(page).await? {
        let _ = eval_string(page, HIDE_MODAL_JS).await;
        cdp::sleep_ms(300).await;
    }
    let state = input_state(page).await?;
    if !state.found {
        return Err(format!(
            "explore 页上没有搜索框 `{SEARCH_INPUT}`（页面结构可能变了）：{EXPLORE_URL}"
        ));
    }
    if !state.reachable {
        return Err(
            "搜索框仍被遮挡（登录弹窗没关掉）：拒绝盲点，免得把点击送到登录入口上".to_owned(),
        );
    }
    Ok(())
}

/// 聚焦搜索框、清空旧词、键入新词。
///
/// 中文必须走 CDP `Input.insertText`：`type_str` 逐字查 US 键盘布局，中文字符直接
/// `Key not found`（`src/xhs.rs` 真机发布踩过）。清空用逐字 Backspace（可信按键），
/// 不用 JS 改 value——受控组件可能不认外部赋值。
async fn type_keyword(page: &Page, keyword: &str) -> Result<(), String> {
    let state = input_state(page).await?;
    if !state.found {
        return Err(format!("搜索框 `{SEARCH_INPUT}` 不在页面上"));
    }
    if !state.reachable {
        return Err("搜索框被遮挡，拒绝盲点".to_owned());
    }
    page.click(Point::new(state.x, state.y))
        .await
        .map_err(|e| format!("点击搜索框：{e}"))?;
    cdp::sleep_ms(200).await;
    // 按键必须挂在元素上：公开的 `chromiumoxide::Page` 没有 `press_key`。
    let input = page
        .find_element(SEARCH_INPUT)
        .await
        .map_err(|e| format!("定位搜索框 `{SEARCH_INPUT}`：{e}"))?;
    for _ in 0..state.value.chars().count() {
        input
            .press_key("Backspace")
            .await
            .map_err(|e| format!("清空搜索框：{e}"))?;
    }
    page.execute(InsertTextParams::new(keyword.to_owned()))
        .await
        .map_err(|e| format!("键入「{keyword}」：{e}"))?;
    Ok(())
}

async fn read_suggestions(page: &Page) -> Result<Vec<String>, String> {
    let raw = eval_string(page, &suggestions_js()).await?;
    parse_suggestions(&raw)
}

/// 等联想面板稳定后返回词表；超时返回最后一次读到的（可能是空的，如实报告）。
async fn wait_for_suggestions(page: &Page) -> Result<Vec<String>, String> {
    cdp::sleep_ms(SETTLE_MS).await;
    let deadline = Instant::now() + Duration::from_millis(SUGGEST_WAIT_MS);
    let mut previous: Vec<String> = Vec::new();
    loop {
        let current = read_suggestions(page).await?;
        if is_stable(&previous, &current) {
            return Ok(current);
        }
        previous = current;
        if Instant::now() >= deadline {
            return Ok(previous);
        }
        cdp::sleep_ms(POLL_MS).await;
    }
}

/// 只读入口：打开 explore 页 → 关登录弹窗 → 逐词键入并读联想面板。
pub fn run_xhs_keywords(opts: &KeywordsOptions) -> Result<KeywordsReport, String> {
    let seed = normalize_keyword(&opts.seed).ok_or("种子词不能为空")?;
    let depth = opts.depth.clamp(1, MAX_DEPTH);
    let headless = opts.headless;
    let quiet = opts.quiet;
    cdp::run(async move {
        // 第二个参数恒为 true：一次性 profile，不读也不写用户的登录态（见模块文档）。
        let guard = crate::xhs::open_browser(!headless, true).await?;
        let page = &guard.page;
        page.goto(EXPLORE_URL)
            .await
            .map_err(|e| format!("打开 explore 页：{e}"))?;
        cdp::sleep_ms(PAGE_SETTLE_MS).await;
        // 先认拦截页再谈选择器：被风控拦下时页面上根本没有搜索框，
        // 报「搜索框找不到」会把人引到改选择器这条死路上。
        let title = page.get_title().await.ok().flatten().unwrap_or_default();
        if let Some(message) = block_hint(&title, headless) {
            return Err(message);
        }
        dismiss_login_modal(page).await?;

        let mut nodes: Vec<KeywordNode> = Vec::new();
        let mut seen: Vec<String> = vec![seed.clone()];
        let mut queue: VecDeque<(String, usize)> = VecDeque::new();
        queue.push_back((seed.clone(), 1));
        while let Some((keyword, level)) = queue.pop_front() {
            type_keyword(page, &keyword).await?;
            let suggestions = wait_for_suggestions(page).await?;
            if !quiet {
                println!("  · {keyword} → {} 条", suggestions.len());
            }
            if level < depth {
                for suggestion in &suggestions {
                    if !seen.contains(suggestion) {
                        seen.push(suggestion.clone());
                        queue.push_back((suggestion.clone(), level + 1));
                    }
                }
            }
            nodes.push(KeywordNode {
                keyword,
                depth: level,
                suggestions,
            });
        }
        Ok(build_report(&seed, depth, nodes))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_keyword_folds_dom_whitespace_and_drops_empty() {
        assert_eq!(
            normalize_keyword("  小红书\n  运营  "),
            Some("小红书 运营".to_owned())
        );
        assert_eq!(
            normalize_keyword("小红书运营"),
            Some("小红书运营".to_owned())
        );
        assert_eq!(normalize_keyword("   \n\t "), None);
        assert_eq!(normalize_keyword(""), None);
    }

    #[test]
    fn parse_suggestions_keeps_first_occurrence_and_drops_blanks() {
        let raw =
            r#"["小红书运营小白入门攻略"," 小红书运营团队 ","","小红书运营团队","小红书运营技巧"]"#;
        let items = parse_suggestions(raw).expect("合法数组");
        assert_eq!(
            items,
            vec![
                "小红书运营小白入门攻略".to_owned(),
                "小红书运营团队".to_owned(),
                "小红书运营技巧".to_owned(),
            ]
        );
    }

    #[test]
    fn parse_suggestions_rejects_a_body_that_is_not_an_array() {
        assert!(parse_suggestions("<html>拦截页</html>").is_err());
        assert!(parse_suggestions(r#"{"a":1}"#).is_err());
    }

    #[test]
    fn parse_suggestions_of_an_empty_panel_is_empty_not_an_error() {
        assert_eq!(
            parse_suggestions("[]").expect("空数组"),
            Vec::<String>::new()
        );
    }

    #[test]
    fn an_empty_panel_is_never_stable() {
        let words = vec!["a".to_owned()];
        assert!(!is_stable(&[], &[]));
        assert!(!is_stable(&words, &[]));
        assert!(!is_stable(&[], &words));
        assert!(is_stable(&words, &words));
        assert!(!is_stable(&words, &["b".to_owned()]));
    }

    #[test]
    fn all_keywords_counts_the_seed_and_every_suggestion_once() {
        let nodes = vec![
            KeywordNode {
                keyword: "小红书运营".to_owned(),
                depth: 1,
                suggestions: vec!["小红书运营技巧".to_owned(), "小红书运营招聘".to_owned()],
            },
            KeywordNode {
                keyword: "小红书运营技巧".to_owned(),
                depth: 2,
                suggestions: vec!["小红书运营技巧课程".to_owned()],
            },
        ];
        // 种子 + 2 条一级 + 1 条二级，其中「小红书运营技巧」既是节点又是联想词，只算一次。
        assert_eq!(all_keywords("小红书运营", &nodes).len(), 4);
        assert_eq!(all_keywords("小红书运营", &[]).len(), 1);
    }

    #[test]
    fn report_text_carries_the_counts_and_the_read_only_notice() {
        let nodes = vec![KeywordNode {
            keyword: "小红书运营".to_owned(),
            depth: 1,
            suggestions: vec!["小红书运营技巧".to_owned()],
        }];
        let report = build_report("小红书运营", 1, nodes);
        let text = report_text(&report);
        assert!(text.contains("种子「小红书运营」"), "{text}");
        assert!(text.contains("小红书运营 → 1 条"), "{text}");
        assert!(text.contains("共 2 个不重复词"), "{text}");
        assert!(text.contains("只读"), "{text}");
        assert!(text.contains("不登录"), "{text}");
        assert_eq!(report.mode, "keywords");
        assert_eq!(report.source_url, EXPLORE_URL);
    }

    #[test]
    fn a_node_with_no_suggestions_is_reported_as_zero_not_hidden() {
        let nodes = vec![KeywordNode {
            keyword: "冷门词".to_owned(),
            depth: 1,
            suggestions: Vec::new(),
        }];
        let text = report_text(&build_report("冷门词", 1, nodes));
        assert!(text.contains("冷门词 → 0 条"), "{text}");
        assert!(text.contains("共 1 个不重复词"), "{text}");
    }

    #[test]
    fn suggestions_js_looks_inside_the_measured_container() {
        let js = suggestions_js();
        assert!(js.contains(SUGGESTION_ITEM), "{js}");
        assert!(js.contains("shadowRoot"), "{js}");
        assert!(js.contains("JSON.stringify"), "{js}");
    }

    #[test]
    fn block_hint_only_fires_on_the_measured_interception_page() {
        assert!(block_hint("安全限制", true).is_some());
        assert!(block_hint("安全限制", false).is_some());
        assert!(block_hint("小红书", true).is_none());
        assert!(block_hint("", false).is_none());
        let headless = block_hint("安全限制", true).expect("拦截页");
        assert!(headless.contains("--headless"), "{headless}");
        let headed = block_hint("安全限制", false).expect("拦截页");
        assert!(headed.contains("出口 IP"), "{headed}");
    }

    #[test]
    fn close_candidate_never_reaches_for_a_login_button() {
        // 关闭候选的限定条件是「弹窗内 + class 含 close + 文字不超过 2 个字符」，
        // 少一条就可能点到「登录」。这三条是安全边界，改 JS 时一起改这条测试。
        assert!(CLOSE_CANDIDATE_JS.contains(".login-modal"));
        assert!(CLOSE_CANDIDATE_JS.contains("[class*=\"close\"]"));
        assert!(CLOSE_CANDIDATE_JS.contains("text.length > 2"));
    }

    #[test]
    fn hide_modal_touches_the_modal_itself_only() {
        // 兜底只允许隐藏弹窗自身：动父节点可能把整页一起藏掉。
        assert!(HIDE_MODAL_JS.contains(".login-modal"));
        assert!(!HIDE_MODAL_JS.contains("parentElement"));
        assert!(!HIDE_MODAL_JS.contains("body"));
    }

    #[test]
    fn intent_keywords_cover_exactly_the_unique_set() {
        let nodes = vec![
            KeywordNode {
                keyword: "小红书运营".to_owned(),
                depth: 1,
                suggestions: vec!["小红书运营技巧".to_owned(), "小红书运营招聘".to_owned()],
            },
            KeywordNode {
                keyword: "小红书运营技巧".to_owned(),
                depth: 2,
                suggestions: vec!["小红书运营技巧课程推荐".to_owned()],
            },
        ];
        let report = build_report("小红书运营", 2, nodes);
        assert_eq!(report.intent.keywords.len(), report.unique_keywords);
        let mut tagged: Vec<&str> = report
            .intent
            .keywords
            .iter()
            .map(|tagged| tagged.keyword.as_str())
            .collect();
        tagged.sort_unstable();
        assert_eq!(
            tagged,
            vec![
                "小红书运营",
                "小红书运营技巧",
                "小红书运营技巧课程推荐",
                "小红书运营招聘"
            ]
        );
        // 真实词库里绝大多数是「种子词 + 后缀」，分不出来就是分不出来。
        assert_eq!(report.intent.counts.unknown, 3);
        assert_eq!(report.intent.counts.options, 1);
    }

    #[test]
    fn suggestions_stay_a_string_array_in_the_json() {
        let nodes = vec![KeywordNode {
            keyword: "小红书运营".to_owned(),
            depth: 1,
            suggestions: vec!["小红书运营技巧".to_owned()],
        }];
        let json = serde_json::to_value(build_report("小红书运营", 1, nodes)).expect("serialize");
        // 标签是只加不改：`suggestions` 仍然是字符串数组，标签在报告级 `intent`。
        assert_eq!(json["nodes"][0]["suggestions"][0], "小红书运营技巧");
        assert_eq!(json["intent"]["counts"]["unknown"], 2);
        assert_eq!(json["intent"]["method"], xhs_intent::INTENT_METHOD);
    }
}
