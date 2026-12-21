//! 小红书账号诊断（只读）：读自己账号「笔记管理」列表里的指标，做确定性汇总。
//!
//! 数据来源是创作者后台自己的列表接口
//! `GET /api/galaxy/v2/creator/note/user/posted?tab=0&page=N`，由页面自己发出、
//! 本模块用 CDP Network 域截获响应体。**不能自己直调**：2026-12-13 实测页内裸
//! `fetch` 同一 URL 返回 406（页面 XHR 层加了签名头），所以只能让页面发、我们截。
//!
//! 只读边界：只导航到笔记管理页、只滚动列表、只读响应体。不点任何发布 / 编辑 /
//! 删除控件，不发任何互动，不往账号里写任何东西。
//!
//! 单篇深度指标（曝光、封面点击率、小时曲线）在另一个签名接口 `note/base` 里，
//! 它的页面入口 2026-12-13 没验出来（行内操作按钮 hover 才出现），所以本命令
//! **不提供**单篇深挖——没验过的路径不登记成能力。

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chromiumoxide::Page;
use chromiumoxide::cdp::browser_protocol::network::{
    EnableParams as NetworkEnable, EventLoadingFinished, EventResponseReceived,
    GetResponseBodyParams,
};
use futures::StreamExt;
use serde::{Deserialize, Serialize};

use crate::cdp;
use crate::xhs::{MAX_TITLE_UNITS, title_len};

/// 笔记管理页：列表在这里渲染，滚动会触发下一页请求。
pub const NOTE_MANAGER_URL: &str = "https://creator.xiaohongshu.com/new/note-manager";
/// 列表接口的 URL 片段：只截获这个接口的响应体。
const POSTED_PATH: &str = "/api/galaxy/v2/creator/note/user/posted";
/// 默认抓多少篇。50 篇 = 5 次翻页，够看近期表现，又不至于把后台当爬虫刷。
pub const DEFAULT_LIMIT: usize = 50;
/// 等一页响应的上限（毫秒）。
const PAGE_WAIT_MS: u64 = 15_000;
/// 连续这么多次滚动没等到新页就收手。
const MAX_IDLE_ROUNDS: usize = 2;

pub const READ_ONLY_NOTICE: &str = "只读诊断：只打开笔记管理页、滚动列表并读取后台返回的指标；\
不点击任何发布/编辑/删除控件，不做任何互动。";

/// 标题长度分桶的标签。顺序固定，JSON 消费方可以按位置取。
const TITLE_BUCKETS: [&str; 4] = ["≤10", "11-15", "16-20", ">20（超上限）"];

/// 列表里的一篇笔记。只保留诊断用得上的字段。
///
/// 可反序列化是为了让 `feedback sync-xhs` 能读回 `--json` 报告；
/// 整份 `AccountReport` 仍只序列化（`mode` 是 `&'static str`），消费方只取 `notes`。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteRow {
    pub id: String,
    pub title: String,
    /// 后台给的本地时间文本，如 `2026-12-13 01:42`。
    pub time_text: String,
    pub view_count: u64,
    pub likes: u64,
    pub collected_count: u64,
    pub comments_count: u64,
    pub shared_count: u64,
    pub image_count: usize,
    pub note_type: String,
    pub sticky: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Bucket {
    pub label: String,
    pub count: usize,
}

/// 汇总指标。全部是确定性算术，没有任何模型判断。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AccountSummary {
    /// 本次读到的篇数。
    pub notes: usize,
    /// 账号里的笔记总数（列表接口的标签里带），没读到就是 None。
    pub total_notes_in_account: Option<u64>,
    pub total_views: u64,
    pub total_likes: u64,
    pub total_collects: u64,
    pub total_comments: u64,
    pub total_shares: u64,
    /// 篇均观看，向下取整。
    pub avg_views: u64,
    pub zero_view_notes: usize,
    /// 互动率（万分比）：(点赞 + 收藏 + 评论) / 观看。观看为 0 时记 0。
    pub interaction_rate_bp: u64,
    /// 标题按平台尺子超过 20 的篇数。
    pub title_over_limit: usize,
    /// 发布时段分布，按篇数从多到少。
    pub publish_hours: Vec<Bucket>,
    /// 标题长度分布，四个桶恒定输出。
    pub title_length_buckets: Vec<Bucket>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AccountReport {
    pub mode: &'static str,
    pub source_url: String,
    pub pages_fetched: usize,
    pub limit: usize,
    pub summary: AccountSummary,
    pub top_by_views: Vec<NoteRow>,
    pub top_by_interaction: Vec<NoteRow>,
    pub notes: Vec<NoteRow>,
    pub notice: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnalyzeOptions {
    pub limit: usize,
    pub headed: bool,
    pub temporary_profile: bool,
}

/// 后台对这几个计数字段总是给数字；缺失时按 0 记（2026-12-13 实测 10 篇全都有值）。
fn count(value: &serde_json::Value) -> u64 {
    value.as_u64().unwrap_or(0)
}

/// 解析一页列表响应。接口失败或结构不对都算错，不把「读到 0 条」和「被拒绝」混为一谈。
pub fn parse_posted_page(raw: &str) -> Result<Vec<NoteRow>, String> {
    let value: serde_json::Value =
        serde_json::from_str(raw).map_err(|e| format!("列表响应不是合法 JSON：{e}"))?;
    if value["success"].as_bool() != Some(true) {
        return Err(format!(
            "列表接口返回失败：code={} msg={}",
            value["code"], value["msg"]
        ));
    }
    let notes = value["data"]["notes"]
        .as_array()
        .ok_or_else(|| "列表响应缺少 data.notes".to_owned())?;
    let mut rows = Vec::new();
    for note in notes {
        // 没有 id 就认不出是哪一篇，丢掉比编一个 id 诚实。
        let Some(id) = note["id"].as_str() else {
            continue;
        };
        rows.push(NoteRow {
            id: id.to_owned(),
            title: note["display_title"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
            time_text: note["time"].as_str().unwrap_or_default().to_owned(),
            view_count: count(&note["view_count"]),
            likes: count(&note["likes"]),
            collected_count: count(&note["collected_count"]),
            comments_count: count(&note["comments_count"]),
            shared_count: count(&note["shared_count"]),
            image_count: note["images_list"].as_array().map_or(0, Vec::len),
            note_type: note["type"].as_str().unwrap_or_default().to_owned(),
            sticky: note["sticky"].as_bool().unwrap_or(false),
        });
    }
    Ok(rows)
}

/// 账号笔记总数：优先取当前选中的标签（实测是「所有笔记」），否则取第一个。
pub fn parse_total_notes(raw: &str) -> Option<u64> {
    let value: serde_json::Value = serde_json::from_str(raw).ok()?;
    let tags = value["data"]["tags"].as_array()?;
    tags.iter()
        .find(|tag| tag["checked"].as_bool() == Some(true))
        .or_else(|| tags.first())
        .and_then(|tag| tag["notes_count"].as_u64())
}

/// 从 `2026-12-13 01:42` 里取小时。取不到返回 None：宁可少一个桶，也不猜。
fn publish_hour(time_text: &str) -> Option<u32> {
    let clock = time_text.split_whitespace().nth(1)?;
    let hour = clock.split(':').next()?;
    hour.parse::<u32>().ok().filter(|hour| *hour <= 23)
}

/// 标题长度落在第几个桶（按平台尺子 `title_len`，上限 20）。
fn title_bucket(title: &str) -> usize {
    let len = title_len(title);
    if len <= 10 {
        0
    } else if len <= 15 {
        1
    } else if len <= MAX_TITLE_UNITS {
        2
    } else {
        3
    }
}

/// 互动量：点赞 + 收藏 + 评论。分享单列，不进互动率——它衡量的是传播而不是反馈。
fn interaction(row: &NoteRow) -> u64 {
    row.likes + row.collected_count + row.comments_count
}

pub fn summarize(rows: &[NoteRow], total_notes_in_account: Option<u64>) -> AccountSummary {
    let notes = rows.len();
    let total_views: u64 = rows.iter().map(|row| row.view_count).sum();
    let total_likes: u64 = rows.iter().map(|row| row.likes).sum();
    let total_collects: u64 = rows.iter().map(|row| row.collected_count).sum();
    let total_comments: u64 = rows.iter().map(|row| row.comments_count).sum();
    let total_shares: u64 = rows.iter().map(|row| row.shared_count).sum();

    let mut hours: BTreeMap<u32, usize> = BTreeMap::new();
    let mut title_counts = [0usize; 4];
    let mut title_over_limit = 0usize;
    let mut zero_view_notes = 0usize;
    for row in rows {
        if row.view_count == 0 {
            zero_view_notes += 1;
        }
        if let Some(hour) = publish_hour(&row.time_text) {
            *hours.entry(hour).or_insert(0) += 1;
        }
        let bucket = title_bucket(&row.title);
        title_counts[bucket] += 1;
        if bucket == 3 {
            title_over_limit += 1;
        }
    }

    let mut publish_hours: Vec<Bucket> = hours
        .into_iter()
        .map(|(hour, count)| Bucket {
            label: format!("{hour:02}:00"),
            count,
        })
        .collect();
    publish_hours.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.label.cmp(&b.label)));

    let title_length_buckets = TITLE_BUCKETS
        .iter()
        .zip(title_counts)
        .map(|(label, count)| Bucket {
            label: (*label).to_owned(),
            count,
        })
        .collect();

    let interactions = total_likes + total_collects + total_comments;
    AccountSummary {
        notes,
        total_notes_in_account,
        total_views,
        total_likes,
        total_collects,
        total_comments,
        total_shares,
        avg_views: if notes == 0 {
            0
        } else {
            total_views / notes as u64
        },
        zero_view_notes,
        interaction_rate_bp: interactions
            .saturating_mul(10_000)
            .checked_div(total_views)
            .unwrap_or(0),
        title_over_limit,
        publish_hours,
        title_length_buckets,
    }
}

/// 观看 Top N。同分按 id 排序，保证同样输入永远同样输出。
pub fn top_by_views(rows: &[NoteRow], n: usize) -> Vec<NoteRow> {
    let mut sorted = rows.to_vec();
    sorted.sort_by(|a, b| {
        b.view_count
            .cmp(&a.view_count)
            .then_with(|| a.id.cmp(&b.id))
    });
    sorted.truncate(n);
    sorted
}

/// 互动 Top N（点赞 + 收藏 + 评论）。同分按 id 排序。
pub fn top_by_interaction(rows: &[NoteRow], n: usize) -> Vec<NoteRow> {
    let mut sorted = rows.to_vec();
    sorted.sort_by(|a, b| {
        interaction(b)
            .cmp(&interaction(a))
            .then_with(|| a.id.cmp(&b.id))
    });
    sorted.truncate(n);
    sorted
}

pub fn build_report(
    rows: Vec<NoteRow>,
    total_notes_in_account: Option<u64>,
    pages_fetched: usize,
    limit: usize,
) -> AccountReport {
    let summary = summarize(&rows, total_notes_in_account);
    AccountReport {
        mode: "account",
        source_url: NOTE_MANAGER_URL.to_owned(),
        pages_fetched,
        limit,
        top_by_views: top_by_views(&rows, 3),
        top_by_interaction: top_by_interaction(&rows, 3),
        summary,
        notes: rows,
        notice: READ_ONLY_NOTICE.to_owned(),
    }
}

fn note_line(row: &NoteRow) -> String {
    format!(
        "{}（观看 {} · 点赞 {} · 收藏 {} · 评论 {} · 分享 {} · {}）",
        row.title,
        row.view_count,
        row.likes,
        row.collected_count,
        row.comments_count,
        row.shared_count,
        row.time_text
    )
}

pub fn report_text(report: &AccountReport) -> String {
    let summary = &report.summary;
    let mut out = format!("小红书账号诊断（本次读到 {} 篇）\n", summary.notes);
    if let Some(total) = summary.total_notes_in_account {
        out.push_str(&format!(
            "  账号笔记总数 {total}，本次只读最近 {} 篇\n",
            summary.notes
        ));
    }
    out.push_str(&format!(
        "  观看 {} · 点赞 {} · 收藏 {} · 评论 {} · 分享 {}\n",
        summary.total_views,
        summary.total_likes,
        summary.total_collects,
        summary.total_comments,
        summary.total_shares
    ));
    out.push_str(&format!(
        "  篇均观看 {} · 0 观看 {} 篇 · 互动率 {}.{:02}%\n",
        summary.avg_views,
        summary.zero_view_notes,
        summary.interaction_rate_bp / 100,
        summary.interaction_rate_bp % 100
    ));
    let hours: Vec<String> = summary
        .publish_hours
        .iter()
        .map(|bucket| format!("{}×{}", bucket.label, bucket.count))
        .collect();
    out.push_str(&format!(
        "  发布时段：{}\n",
        if hours.is_empty() {
            "（没读到可解析的时间）".to_owned()
        } else {
            hours.join(" ")
        }
    ));
    let titles: Vec<String> = summary
        .title_length_buckets
        .iter()
        .map(|bucket| format!("{}×{}", bucket.label, bucket.count))
        .collect();
    out.push_str(&format!(
        "  标题长度（平台尺子，上限 {MAX_TITLE_UNITS}）：{}，超上限 {} 篇\n",
        titles.join(" "),
        summary.title_over_limit
    ));
    for (label, rows) in [
        ("观看 Top", &report.top_by_views),
        ("互动 Top", &report.top_by_interaction),
    ] {
        out.push_str(&format!("  {label}：\n"));
        for (index, row) in rows.iter().enumerate() {
            out.push_str(&format!("    {}. {}\n", index + 1, note_line(row)));
        }
    }
    out.push_str(&format!("  {}\n", report.notice));
    out.trim_end().to_owned()
}

/// 滚动列表容器到底，触发下一页请求。容器是 `div.content`（2026-12-13 实测）。
const SCROLL_JS: &str = r#"(() => {
  let best = null; let bestH = 0;
  for (const el of document.querySelectorAll('div,main,section,ul')) {
    if (el.scrollHeight > el.clientHeight + 40 && el.scrollHeight > bestH) { best = el; bestH = el.scrollHeight; }
  }
  const target = best || document.scrollingElement || document.body;
  target.scrollTop = target.scrollHeight;
  window.scrollTo(0, document.body.scrollHeight);
  return true;
})()"#;

/// 截获列表接口的响应体。`responseReceived` 时 body 可能还没到，
/// 所以先记 requestId，等 `loadingFinished` 再取。
fn spawn_posted_collector(page: &Page) -> Arc<Mutex<Vec<String>>> {
    let bodies: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let pending: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));

    let page_for_net = page.clone();
    tokio::spawn(async move {
        let _ = page_for_net.execute(NetworkEnable::default()).await;
    });

    let page_for_resp = page.clone();
    let pending_for_resp = Arc::clone(&pending);
    tokio::spawn(async move {
        let Ok(mut stream) = page_for_resp
            .event_listener::<EventResponseReceived>()
            .await
        else {
            return;
        };
        while let Some(event) = stream.next().await {
            if !event.response.url.contains(POSTED_PATH) {
                continue;
            }
            if let Ok(mut guard) = pending_for_resp.lock() {
                guard.push(event.request_id.inner().to_owned());
            }
        }
    });

    let page_for_finish = page.clone();
    let pending_for_finish = Arc::clone(&pending);
    let bodies_for_finish = Arc::clone(&bodies);
    tokio::spawn(async move {
        let Ok(mut stream) = page_for_finish
            .event_listener::<EventLoadingFinished>()
            .await
        else {
            return;
        };
        while let Some(event) = stream.next().await {
            let id = event.request_id.inner().to_owned();
            let watched = pending_for_finish
                .lock()
                .is_ok_and(|guard| guard.contains(&id));
            if !watched {
                continue;
            }
            let Ok(response) = page_for_finish
                .execute(GetResponseBodyParams::new(event.request_id.clone()))
                .await
            else {
                continue;
            };
            if let Ok(mut guard) = bodies_for_finish.lock() {
                guard.push(response.body.clone());
            }
        }
    });

    bodies
}

async fn wait_for_new_body(bodies: &Arc<Mutex<Vec<String>>>, before: usize) -> bool {
    let deadline = std::time::Instant::now() + Duration::from_millis(PAGE_WAIT_MS);
    loop {
        let now = bodies.lock().map(|guard| guard.len()).unwrap_or(0);
        if now > before {
            return true;
        }
        if std::time::Instant::now() >= deadline {
            return false;
        }
        cdp::sleep_ms(300).await;
    }
}

/// 只读入口：登录 → 打开笔记管理页 → 滚动翻页直到够数 → 汇总。
pub fn run_xhs_analyze(opts: &AnalyzeOptions) -> Result<AccountReport, String> {
    let limit = opts.limit.max(1);
    let headed = opts.headed;
    let temporary = opts.temporary_profile;
    cdp::run(async move {
        let mut guard = crate::xhs::open_browser(headed, temporary).await?;
        crate::xhs::ensure_login(&mut guard, headed).await?;
        let bodies = spawn_posted_collector(&guard.page);
        guard
            .page
            .goto(NOTE_MANAGER_URL)
            .await
            .map_err(|e| format!("打开笔记管理页：{e}"))?;

        let mut rows: Vec<NoteRow> = Vec::new();
        let mut seen: Vec<String> = Vec::new();
        let mut total_notes = None;
        let mut pages = 0usize;
        let mut consumed = 0usize;
        let mut idle = 0usize;
        loop {
            let snapshot: Vec<String> =
                bodies.lock().map(|guard| guard.clone()).unwrap_or_default();
            for body in &snapshot[consumed..] {
                pages += 1;
                if total_notes.is_none() {
                    total_notes = parse_total_notes(body);
                }
                for row in parse_posted_page(body)? {
                    if seen.contains(&row.id) {
                        continue;
                    }
                    seen.push(row.id.clone());
                    rows.push(row);
                }
            }
            consumed = snapshot.len();
            if rows.len() >= limit || idle >= MAX_IDLE_ROUNDS {
                break;
            }
            let _ = guard.page.evaluate(SCROLL_JS).await;
            if wait_for_new_body(&bodies, consumed).await {
                idle = 0;
            } else {
                idle += 1;
            }
        }

        // 登录态失效会跳到登录页，这时列表是空的：说清楚，别报「0 篇」。
        if rows.is_empty() {
            let url = guard.page.url().await.ok().flatten().unwrap_or_default();
            return Err(format!(
                "没读到任何笔记（当前页面 {url}）：登录态可能已失效，\
                 先跑一次 `moonpub xhs-publish --probe --headed` 重新扫码"
            ));
        }
        rows.truncate(limit);
        Ok(build_report(rows, total_notes, pages, limit))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, title: &str, time_text: &str, view: u64, likes: u64) -> NoteRow {
        NoteRow {
            id: id.to_owned(),
            title: title.to_owned(),
            time_text: time_text.to_owned(),
            view_count: view,
            likes,
            collected_count: 0,
            comments_count: 0,
            shared_count: 0,
            image_count: 1,
            note_type: "normal".to_owned(),
            sticky: false,
        }
    }

    const PAGE: &str = r#"{"code":0,"success":true,"msg":"成功","data":{
        "page":1,
        "tags":[{"name":"所有笔记","notes_count":1057,"checked":true,"id":"special.note_time_desc"},
                {"name":"视频","notes_count":347,"checked":false,"id":"special.video"}],
        "notes":[
          {"id":"a1","display_title":"除夕灯下，一桌年夜饭","time":"2026-12-13 01:42",
           "view_count":14,"likes":1,"collected_count":2,"comments_count":3,"shared_count":4,
           "images_list":[{"url":"x"},{"url":"y"}],"type":"normal","sticky":false},
          {"id":"b2","display_title":"云隙银河","time":"2026-12-12 20:55",
           "view_count":0,"likes":0,"collected_count":0,"comments_count":0,"shared_count":0,
           "images_list":[],"type":"normal","sticky":true}
        ]}}"#;

    #[test]
    fn parse_posted_page_reads_every_metric() {
        let rows = parse_posted_page(PAGE).expect("合法响应");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].id, "a1");
        assert_eq!(rows[0].title, "除夕灯下，一桌年夜饭");
        assert_eq!(rows[0].time_text, "2026-12-13 01:42");
        assert_eq!(rows[0].view_count, 14);
        assert_eq!(rows[0].likes, 1);
        assert_eq!(rows[0].collected_count, 2);
        assert_eq!(rows[0].comments_count, 3);
        assert_eq!(rows[0].shared_count, 4);
        assert_eq!(rows[0].image_count, 2);
        assert!(!rows[0].sticky);
        assert!(rows[1].sticky);
        assert_eq!(rows[1].image_count, 0);
    }

    #[test]
    fn parse_posted_page_rejects_a_failed_response() {
        let err = parse_posted_page(r#"{"code":-1,"success":false,"msg":"未登录"}"#)
            .expect_err("失败响应必须报错");
        assert!(err.contains("未登录"), "{err}");
    }

    #[test]
    fn parse_posted_page_rejects_a_body_without_notes() {
        let err = parse_posted_page(r#"{"code":0,"success":true,"data":{}}"#)
            .expect_err("缺 data.notes 必须报错");
        assert!(err.contains("data.notes"), "{err}");
    }

    #[test]
    fn parse_posted_page_skips_rows_without_an_id() {
        let raw = r#"{"code":0,"success":true,"data":{"notes":[
            {"display_title":"无 id","view_count":9},
            {"id":"c3","display_title":"有 id","view_count":1}
        ]}}"#;
        let rows = parse_posted_page(raw).expect("合法响应");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "c3");
    }

    #[test]
    fn parse_posted_page_rejects_non_json() {
        assert!(parse_posted_page("<html>拦截页</html>").is_err());
    }

    #[test]
    fn parse_total_notes_prefers_the_checked_tag() {
        assert_eq!(parse_total_notes(PAGE), Some(1057));
        let unchecked = r#"{"data":{"tags":[{"name":"视频","notes_count":347,"checked":false}]}}"#;
        assert_eq!(parse_total_notes(unchecked), Some(347));
        assert_eq!(parse_total_notes(r#"{"data":{}}"#), None);
    }

    #[test]
    fn publish_hour_reads_the_clock_and_refuses_garbage() {
        assert_eq!(publish_hour("2026-12-13 01:42"), Some(1));
        assert_eq!(publish_hour("2026-12-13 23:05"), Some(23));
        assert_eq!(publish_hour("2026-12-13"), None);
        assert_eq!(publish_hour("2026-12-13 99:00"), None);
        assert_eq!(publish_hour(""), None);
    }

    #[test]
    fn summarize_adds_up_totals_and_buckets() {
        let rows = vec![
            row("a1", "短标题", "2026-12-13 01:42", 14, 1),
            row("b2", "云隙银河", "2026-12-12 20:55", 0, 0),
            row("c3", &"长".repeat(21), "2026-12-12 20:10", 6, 2),
        ];
        let summary = summarize(&rows, Some(1057));
        assert_eq!(summary.notes, 3);
        assert_eq!(summary.total_notes_in_account, Some(1057));
        assert_eq!(summary.total_views, 20);
        assert_eq!(summary.total_likes, 3);
        assert_eq!(summary.avg_views, 6);
        assert_eq!(summary.zero_view_notes, 1);
        // 互动 3 / 观看 20 = 1500 万分比 = 15.00%
        assert_eq!(summary.interaction_rate_bp, 1500);
        assert_eq!(summary.title_over_limit, 1);
        assert_eq!(
            summary.publish_hours,
            vec![
                Bucket {
                    label: "20:00".to_owned(),
                    count: 2
                },
                Bucket {
                    label: "01:00".to_owned(),
                    count: 1
                },
            ]
        );
        let labels: Vec<&str> = summary
            .title_length_buckets
            .iter()
            .map(|bucket| bucket.label.as_str())
            .collect();
        assert_eq!(labels, TITLE_BUCKETS.to_vec());
        assert_eq!(summary.title_length_buckets[3].count, 1);
    }

    #[test]
    fn summarize_of_nothing_is_all_zero_and_never_divides_by_zero() {
        let summary = summarize(&[], None);
        assert_eq!(summary.notes, 0);
        assert_eq!(summary.avg_views, 0);
        assert_eq!(summary.interaction_rate_bp, 0);
        assert!(summary.publish_hours.is_empty());
        assert_eq!(summary.title_length_buckets.len(), 4);
    }

    #[test]
    fn top_by_views_orders_desc_and_breaks_ties_by_id() {
        let rows = vec![
            row("b2", "中", "2026-12-12 20:55", 5, 0),
            row("a1", "高", "2026-12-13 01:42", 9, 0),
            row("c3", "同分", "2026-12-12 20:10", 5, 0),
        ];
        let top = top_by_views(&rows, 2);
        assert_eq!(top[0].id, "a1");
        assert_eq!(top[1].id, "b2");
        assert_eq!(top_by_views(&rows, 99).len(), 3);
    }

    #[test]
    fn top_by_interaction_sums_likes_collects_and_comments() {
        let mut quiet = row("a1", "安静", "2026-12-13 01:42", 100, 1);
        quiet.collected_count = 1;
        let mut loud = row("b2", "热闹", "2026-12-12 20:55", 10, 2);
        loud.collected_count = 3;
        loud.comments_count = 4;
        let top = top_by_interaction(&[quiet, loud.clone()], 1);
        assert_eq!(top[0].id, "b2");
        assert_eq!(interaction(&loud), 9);
    }

    #[test]
    fn report_text_carries_the_numbers_and_the_read_only_notice() {
        let rows = vec![row("a1", "除夕灯下，一桌年夜饭", "2026-12-13 01:42", 14, 1)];
        let report = build_report(rows, Some(1057), 1, 50);
        let text = report_text(&report);
        assert!(text.contains("本次读到 1 篇"), "{text}");
        assert!(text.contains("账号笔记总数 1057"), "{text}");
        assert!(text.contains("观看 14"), "{text}");
        assert!(text.contains("01:00×1"), "{text}");
        assert!(text.contains("只读诊断"), "{text}");
    }

    #[test]
    fn build_report_keeps_notes_and_limits_the_top_lists() {
        let rows: Vec<NoteRow> = (0..5)
            .map(|index| {
                row(
                    &format!("n{index}"),
                    "标题",
                    "2026-12-13 01:42",
                    index as u64,
                    0,
                )
            })
            .collect();
        let report = build_report(rows, None, 1, 50);
        assert_eq!(report.notes.len(), 5);
        assert_eq!(report.top_by_views.len(), 3);
        assert_eq!(report.top_by_views[0].id, "n4");
        assert_eq!(report.mode, "account");
    }
}
