//! 浏览器自动化车道：没有 OAuth 凭据时，把视频塞进 YouTube Studio 的上传页。
//!
//! # 为什么必须有这条
//!
//! `videos.insert` 只接受 OAuth，不接受 API key。要拿到 OAuth 就得先在 Google Cloud
//! 建项目 + 配同意屏幕，而一个只想把随笔视频推到手机上看看的人不会去做那件事。所以
//! 「有 API 用 API，没凭据就落到自动化」不是妥协，是这条链路的**主路径**——它必须真的
//! 存在，而不是报一句「请配置 YOUTUBE_CLIENT_ID」就结束。
//!
//! # 隔离：故意不走 `crate::cdp`
//!
//! 那是微信的浏览器通道。[`profile_dir`] 用自己的 profile 目录，与微信
//! （`chrome-profile`）、小红书（`xhs-chrome-profile`）、B 站（`bili-chrome-profile`）
//! 都不共用：共用一个 profile 意味着「换个平台登录把另一个顶掉」变成常态。
//! `tests/module_boundaries.rs` 把「youtube 不依赖 cdp/wechat/xhs/bili」写成结构约束。
//!
//! # 默认停在发布之前
//!
//! [`publish_gate`] 有两道：没有 `--execute` 一个按钮都不点；`--privacy public` 时即使
//! 有 `--execute` 也**不代发**。理由是「不可逆 + 页面结构未真机实测」这两个条件同时成立
//! 时，最后一次点击该由人做。这道判据是纯函数，有测试。
//!
//! # 测试边界（读这段再看下面的通过数）
//!
//! 被单测覆盖的是**判据**：候选 file input 怎么选（ [`pick_file_input`] ）、字段回读算不
//! 算写进去了（[`check_field`]）、发布能不能被确认（[`Staged::confirmed`]）、发布闸门
//! （[`publish_gate`]）、以及探针 JS 只做读取不做操作（字符串钉死）。
//!
//! **CDP 调用序列本身没有被任何测试覆盖**——真机页面结构必须在登录后的 Studio 里才看得
//! 到，CI 里造不出来。下面那些 `*_SELECTORS` 常量是**未经真机验证的猜测**，这一点与
//! [`crate::xhs`] 模块头写明的口径相同。因此「本模块有 N 条测试」绝不能被读成
//! 「自动化发布能跑通」：能跑通与否只有真机冒烟能回答。

use std::path::PathBuf;
use std::time::{Duration, Instant};

use chromiumoxide::Page;
use chromiumoxide::browser::Browser;
use chromiumoxide::cdp::browser_protocol::dom::{
    GetDocumentParams, QuerySelectorParams, SetFileInputFilesParams,
};
use futures::StreamExt;
use serde_json::Value;

use super::plan::{CheckedPlan, Privacy};

/// 上传入口。Studio 会把它重定向到当前的上传页。
const UPLOAD_URL: &str = "https://www.youtube.com/upload";

/// YouTube 专用 Chrome profile 目录名。见模块头的隔离理由。
const PROFILE_DIR_NAME: &str = "youtube-chrome-profile";

/// 探针写入的候选序号属性；与 [`probe_js`] 的输出顺序一一对应。
const INDEX_ATTR: &str = "data-moonpub-i";
/// 被选中的那个 input 的标记属性；CDP 侧就按它查 node_id。
const CHOSEN_ATTR: &str = "data-moonpub-chosen";

/// 详情表单里的标题输入框候选。
///
/// **未经真机验证。** 多条候选是刻意的：Studio 的详情面板改版过几次，只写一条选择器
/// 意味着「改版即失败」。命中数不是 1 时 [`click_or_fill`] 一侧会软失败并要求人工，
/// 而不是随便挑一个。
const TITLE_SELECTORS: &[&str] = &[
    "input#video-title-input",
    "#name-input input",
    "input[aria-label]",
];

/// 描述输入框候选。
const DESCRIPTION_SELECTORS: &[&str] = &["textarea#description", "div#description textarea"];

/// 发布按钮候选。
const PUBLISH_SELECTORS: &[&str] = &["button#publish", "#action-button-share-url button"];

/// 等页面就绪的默认时长（秒）。视频上传本身可能很久，这里只等**页面**出现可操作结构。
fn wait_secs() -> u64 {
    parse_wait_secs(std::env::var("MOONPUB_YOUTUBE_WAIT_SECS").ok().as_deref())
}

/// 纯函数：环境变量原文 → 等待秒数。
///
/// 抽出来是为了能测判据而不改进程环境——测试里 `set_var` 会污染同二进制的兄弟测试。
/// 非法值、0、负数一律回落到默认值：等待时间不该被一个手抖的 `=0` 变成「立刻失败」。
fn parse_wait_secs(raw: Option<&str>) -> u64 {
    raw.and_then(|value| value.trim().parse::<i64>().ok())
        .filter(|secs| *secs > 0)
        .unwrap_or(180)
        .try_into()
        .unwrap_or(u64::MAX)
}

/// 单次 CDP 调用的上限（毫秒）。
///
/// 真机教训见 `src/xhs.rs` 的 `cdp_with_timeout`：页面崩溃后 CDP 调用**永不返回**，
/// 没有超时整条流程挂死，表现出来是「命令卡住，Ctrl-C 才回得来」。
fn cdp_timeout_ms() -> u64 {
    parse_cdp_timeout_ms(
        std::env::var("MOONPUB_YOUTUBE_CDP_TIMEOUT_MS")
            .ok()
            .as_deref(),
    )
}

fn parse_cdp_timeout_ms(raw: Option<&str>) -> u64 {
    raw.and_then(|value| value.trim().parse::<i64>().ok())
        .filter(|ms| *ms > 0)
        .unwrap_or(15_000)
        .try_into()
        .unwrap_or(u64::MAX)
}

/// YouTube 专用 profile 目录。
pub(crate) fn profile_dir() -> PathBuf {
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .unwrap_or_else(|_| ".".to_owned());
    profile_dir_under(&home)
}

/// 纯函数：HOME → profile 路径。
///
/// 与 `bili/login.rs::profile_dir_under` 同形：路径规则要能测，不能靠改 `HOME` 测。
fn profile_dir_under(home: &str) -> PathBuf {
    PathBuf::from(format!("{home}/.config/moonpub/{PROFILE_DIR_NAME}"))
}

// ── 判据：页面上哪个 file input 是收视频的 ────────────────────────────────────

/// 探针读回来的一个 `<input type=file>`。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct InputCandidate {
    /// `accept` 属性原文（可能为空）。
    pub(crate) accept: String,
    /// `name` 属性，只用于报错时点名。
    pub(crate) label: String,
    /// 是否真的可见（`getClientRects()` 非空）。
    pub(crate) visible: bool,
}

/// `accept` 是否表示「这个 input 收视频」。
///
/// 这是本模块最容易被写错、也最容易出事的一个判据：Studio 的详情面板里**同时**存在
/// 视频上传 input 和自定义缩略图 input（后者 `accept="image/*"`）。把视频塞进缩略图
/// input 的结果不是报错，而是「上传没发生、页面看着一切正常」。所以判断顺序是
/// 「明确收视频 → 明确只收图片/音频 → 什么都不收」，而不是「不是图片就算视频」。
pub(crate) fn accepts_video(accept: &str) -> bool {
    let value = accept.trim().to_ascii_lowercase();
    // 空 accept = 不限类型。视频上传 input 常常正是这样写的。
    if value.is_empty() {
        return true;
    }
    if value.contains("video") || value.contains("*/*") {
        return true;
    }
    // 明确只列了图片或音频的一律排除，哪怕它同时带了视频扩展名也已经在上面命中了。
    if VIDEO_EXTENSIONS.iter().any(|ext| value.contains(ext)) {
        return true;
    }
    false
}

/// 常见的视频扩展名（写在 `accept` 里的形态）。
const VIDEO_EXTENSIONS: &[&str] = &[
    ".mp4", ".m4v", ".mov", ".webm", ".mkv", ".avi", ".wmv", ".flv", ".3gp", ".mpeg", ".mpg",
    ".mts",
];

/// 选出来的结果。四档都必须能被真实构造，否则「只测正向一档」的老问题会重演。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Pick {
    /// 恰好一个可见且收视频：用它的候选序号。
    Ready(usize),
    /// 多个候选。**不猜**：挑错 input 的失败是静默的，宁可让人来选。
    Ambiguous(Vec<usize>),
    /// 页面上有 file input，但没有一个收视频（典型是只有缩略图 input）。
    WrongPage,
    /// 一个 file input 都没有：页面还没到上传态。
    Empty,
}

impl Pick {
    pub(crate) fn index(&self) -> Option<usize> {
        match self {
            Self::Ready(index) => Some(*index),
            _ => None,
        }
    }
}

/// 从候选里挑要注入的那一个。
///
/// 不可见的 input 一定排除：Studio 会为「拖拽区」「按钮区」各留一个同样 accept 的
/// input，其中一个 `display:none`。按出现顺序取第一个会在改版后静默选中隐藏的那个。
pub(crate) fn pick_file_input(candidates: &[InputCandidate]) -> Pick {
    let hits: Vec<usize> = candidates
        .iter()
        .enumerate()
        .filter(|(_, candidate)| candidate.visible && accepts_video(&candidate.accept))
        .map(|(index, _)| index)
        .collect();
    match hits.len() {
        0 => {
            if candidates.is_empty() {
                Pick::Empty
            } else {
                Pick::WrongPage
            }
        }
        1 => Pick::Ready(hits[0]),
        _ => Pick::Ambiguous(hits),
    }
}

/// 探针 JS 的返回值 → 候选列表。读不懂、不是数组，都算「没有候选」。
///
/// 把「解析失败」与「页面上确实没有 input」合并成 `Empty` 是有意的：两者的处置动作
/// 完全相同（再等一轮，超时后要求人工），区分它们只会多出一条没人看的错误。
fn parse_candidates(raw: Option<&str>) -> Vec<InputCandidate> {
    let Some(raw) = raw else { return Vec::new() };
    let Ok(value) = serde_json::from_str::<Value>(raw) else {
        return Vec::new();
    };
    let Some(items) = value.as_array() else {
        return Vec::new();
    };
    items
        .iter()
        .map(|item| InputCandidate {
            accept: field_str(item, "accept"),
            label: field_str(item, "label"),
            // 缺 `visible` 键按 false 处理：宁可少选，不要把一个可能隐藏的 input 当成
            // 可见的（探针一定会写这个键，缺键说明页面返回了别的东西）。
            visible: item
                .get("visible")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        })
        .collect()
}

fn field_str(item: &Value, key: &str) -> String {
    item.get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

/// 一次遍历所有 shadow root，把每个 file input 的事实读回来，并**顺手写上序号**。
///
/// 序号是「返回的数组顺序」与「之后能用 CDP 定位到同一个元素」之间唯一的桥。写属性
/// 而不是重跑一次查询：两次遍历之间页面可能插入新 input，那会让 Rust 侧选中的序号
/// 指到另一个元素上——这类错位的失败方式是「传成了缩略图」，不是崩溃。
pub(crate) fn probe_js() -> String {
    format!(
        r#"(() => {{
  const out = [];
  const walk = (root) => {{
    for (const el of root.querySelectorAll('input[type=file]')) {{
      const i = out.length;
      el.setAttribute('{INDEX_ATTR}', String(i));
      out.push({{
        accept: el.accept || '',
        label: el.name || el.id || el.getAttribute('aria-label') || '',
        visible: el.getClientRects().length > 0,
      }});
    }}
    for (const el of root.querySelectorAll('*')) {{
      if (el.shadowRoot) walk(el.shadowRoot);
    }}
  }};
  walk(document);
  return JSON.stringify(out);
}})()"#
    )
}

/// 把 Rust 选中的那个候选标成 `data-moonpub-chosen`。
pub(crate) fn choose_js(index: usize) -> String {
    format!(
        r#"(() => {{
  const want = String({index});
  let hit = 0;
  const walk = (root) => {{
    for (const el of root.querySelectorAll(`input[type=file][{INDEX_ATTR}="${{want}}"]`)) {{
      el.setAttribute('{CHOSEN_ATTR}', '1');
      hit += 1;
    }}
    for (const el of root.querySelectorAll('*')) {{
      if (el.shadowRoot) walk(el.shadowRoot);
    }}
  }};
  walk(document);
  return String(hit);
}})()"#
    )
}

/// 往一个候选框写值并回读最终值。返回 `null` 表示没找到。
///
/// 三件事一起做（写、派发 `input`/`change`、回读）是为了把「JS 没报错」与「页面真的
/// 收到了这段文字」分开：前者在本项目的既有教训里被反复证明不等于后者。
pub(crate) fn write_field_js(selectors: &[&str], value: &str) -> String {
    // `json!` 负责转义：标题里带引号、反斜杠、换行是常态，手写转义迟早漏一种。
    let list = Value::Array(
        selectors
            .iter()
            .map(|s| Value::String((*s).to_owned()))
            .collect(),
    );
    let payload = Value::String(value.to_owned());
    format!(
        r#"(() => {{
  const sels = {list};
  const want = {payload};
  const find = (root) => {{
    for (const sel of sels) {{
      const el = root.querySelector(sel);
      if (el) return el;
    }}
    for (const host of root.querySelectorAll('*')) {{
      if (!host.shadowRoot) continue;
      const el = find(host.shadowRoot);
      if (el) return el;
    }}
    return null;
  }};
  const el = find(document);
  if (!el) return null;
  el.focus();
  el.value = want;
  el.dispatchEvent(new Event('input', {{ bubbles: true }}));
  el.dispatchEvent(new Event('change', {{ bubbles: true }}));
  return el.value;
}})()"#
    )
}

// ── 判据：写进去算不算写进去了 ───────────────────────────────────────────────

/// 一次字段写入的结论。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FieldState {
    /// 页面里的值就是要写的值。
    Verified,
    /// 页面回了别的值（可能被平台改写、截断，或者根本没接住合成事件）。
    Mismatch,
    /// 一个候选选择器都没命中：选择器过期了。
    Absent,
}

/// 回读值 vs 期望值。
///
/// 期望值为空时直接算 `Verified`：本来就没东西要写，把「空描述」报成异常只会淹没真正
/// 的那条 Mismatch。比较前两侧都 `trim`：结尾空白被平台吃掉不值得报警，但任何其它
/// 差异都必须报警——那意味着「回执说有标题，页面上其实没有」。
pub(crate) fn check_field(readback: Option<&str>, want: &str) -> FieldState {
    if want.trim().is_empty() {
        return FieldState::Verified;
    }
    match readback {
        None => FieldState::Absent,
        Some(got) if got.trim() == want.trim() => FieldState::Verified,
        Some(_) => FieldState::Mismatch,
    }
}

// ── 判据：发布 ───────────────────────────────────────────────────────────────

/// 发布闸门。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PublishGate {
    /// 可以点发布按钮。
    Publish,
    /// 停在发布之前，`reason` 直接给人看。
    Hold(&'static str),
}

const HOLD_PREVIEW: &str = "预演：没有 --execute，页面里的按钮一个都不点";
const HOLD_PUBLIC: &str =
    "自动车道不代发 public 视频：上传与填写已完成，请在浏览器里核对可见性后手动点发布";

/// 拦住时的理由；可以发时为 `None`。回执要把这句带上去，否则用户只看到「没发」。
impl PublishGate {
    pub(crate) fn hold_reason(&self) -> Option<&'static str> {
        match self {
            Self::Hold(reason) => Some(reason),
            Self::Publish => None,
        }
    }
}

/// 要不要真的点发布。
///
/// `public` 单独拦一道，是因为它同时满足「不可逆」和「页面结构未真机实测」：一次错误
/// 的点击会把一条视频放到全平台，而本模块没有任何真机证据能保证那一步是对的。
/// `private` / `unlisted` 可撤，才允许 `--execute` 一路走完。
pub(crate) fn publish_gate(execute: bool, privacy: Privacy) -> PublishGate {
    if !execute {
        return PublishGate::Hold(HOLD_PREVIEW);
    }
    if privacy == Privacy::Public {
        return PublishGate::Hold(HOLD_PUBLIC);
    }
    PublishGate::Publish
}

/// 一次自动化跑完后的事实。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Staged {
    /// 从页面 URL 上读到的视频 id；`None` = 没确认。
    pub(crate) video_id: Option<String>,
    /// 回读一致的字段名。
    pub(crate) verified: Vec<&'static str>,
    /// 回读不一致或找不到的字段名。
    pub(crate) problem: Vec<&'static str>,
    /// 是否真的点了发布按钮。
    pub(crate) publish_clicked: bool,
    /// 停在半路的原因（闸门、按钮没找到、超时）。
    pub(crate) notes: Vec<String>,
}

impl Staged {
    /// 唯一可以对外说「已发布」的判据。
    ///
    /// 三个条件缺一个都不算：点了按钮但没有 id，说明页面没给出可核对的结果；字段没
    /// 回读一致就宣称发布，等于把「标题没写进去」的视频发给观众。这条是
    /// `invariants.toml` id=10 同源教训（接口回 0 不等于已发布）在自动化车道上的形态。
    pub(crate) fn confirmed(&self) -> bool {
        self.publish_clicked && self.video_id.is_some() && self.problem.is_empty()
    }
}

/// 从 Studio 的 URL 里取视频 id。
///
/// 只认四种稳定形态（`?v=`、`/shorts/`、`/embed/`、`youtu.be/`），且长度必须是 11。
/// 上传页 `/upload`、内容页 `/content` 都返回 `None`——「读不到 id」与「id 是别的
/// 什么东西」必须是不同的结论，后者会造出一条假回执链接。
pub(crate) fn video_id_from_url(url: &str) -> Option<String> {
    let is_id = |value: &str| {
        value.len() == 11
            && value
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    };
    let rest = url.split("://").nth(1).unwrap_or(url);
    let (authority, path_and_query) = rest.split_once('/').unwrap_or((rest, ""));
    // youtu.be/<id>：id 就在路径上。
    if authority.ends_with("youtu.be") {
        let head = path_and_query.split(['?', '#']).next().unwrap_or("");
        let candidate = head.trim_matches('/');
        if is_id(candidate) {
            return Some(candidate.to_owned());
        }
        return None;
    }
    let (path, query) = path_and_query
        .split_once('?')
        .unwrap_or((path_and_query, ""));
    // 只认 `v=` 那一个键：多余宽容（任何 11 位参数值都算）会让「页面上另一个 id」
    // （时间戳、列表页的相邻视频）被当成本条视频，造出一条假回执链接。
    if let Some((_, value)) = query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .find(|(key, _)| *key == "v")
    {
        let head = value.split('#').next().unwrap_or(value);
        if is_id(head) {
            return Some(head.to_owned());
        }
    }
    // authority 被 split 掉后路径不再带前导 `/`，而 `youtube.com/shorts/<id>` 是真实形状，
    // 所以补一个 `/` 再匹配：不补的话 `/shorts/`、`/embed/`、`/live/` 三条全部落空。
    let searched = format!("/{path}");
    for marker in ["/shorts/", "/embed/", "/live/"] {
        if let Some(tail) = searched.split(marker).nth(1) {
            let candidate = tail.split(['/', '?', '#']).next().unwrap_or("");
            if is_id(candidate) {
                return Some(candidate.to_owned());
            }
        }
    }
    None
}

// ── 驱动器（不被单测覆盖，见模块头）──────────────────────────────────────────

/// 跑一次浏览器自动化上传。
///
/// 返回 `Ok(Staged)` 表示「至少走完了能走的那一段」；页面打不开、浏览器起不来才是
/// `Err`。所有中途失败都降级成 `Staged.notes`，因为**已经注入的视频不会自己退回去**，
/// 报错丢掉这些事实反而更危险（用户会重跑，于是有两条重复视频）。
pub(crate) fn upload(checked: &CheckedPlan) -> Result<Staged, String> {
    let runtime = tokio::runtime::Runtime::new()
        .map_err(|error| format!("cannot start tokio runtime: {error}"))?;
    runtime.block_on(upload_async(checked))
}

async fn upload_async(checked: &CheckedPlan) -> Result<Staged, String> {
    // 永远 headed：这条车道随时可能要求人来收尾，headless 下「软失败」等于「静默失败」。
    let config = Browser::launch(
        chromiumoxide::BrowserConfig::builder()
            .no_sandbox()
            .user_data_dir(profile_dir())
            .with_head()
            .arg("--start-maximized")
            .build()
            .map_err(|error| format!("browser config: {error}"))?,
    )
    .await;
    let (browser, mut handler) = config.map_err(|error| format!("launch: {error}"))?;
    // handler 不驱动的话 CDP 消息会堵住；失败就退出循环，不 panic。
    tokio::task::spawn(async move {
        while let Some(event) = handler.next().await {
            if event.is_err() {
                break;
            }
        }
    });

    let page = browser
        .new_page(UPLOAD_URL)
        .await
        .map_err(|e| format!("open {UPLOAD_URL}: {e}"))?;
    let timeout = Duration::from_millis(cdp_timeout_ms());

    let candidates = wait_for_candidates(&page, timeout).await;
    let pick = pick_file_input(&candidates);
    let Some(index) = pick.index() else {
        let reason = match pick {
            Pick::Empty => "上传页里等不到 file input：十有八九是没登录，或页面已改版".to_owned(),
            Pick::WrongPage => "页面上的 file input 没有一个接受视频：停在原样，未注入".to_owned(),
            Pick::Ambiguous(list) => format!(
                "有 {} 个候选 file input（{list:?}），无法确定哪个是视频上传口：停在原样，未注入",
                list.len()
            ),
            Pick::Ready(_) => unreachable!("上面已经取到过 index"),
        };
        // 页面不可操作也要把窗口留给人：直接在那个窗口里登录/手动上传，比重开一个
        // 浏览器有用。抛错前先收一次回车。
        let staged = Staged {
            video_id: None,
            verified: Vec::new(),
            problem: Vec::new(),
            publish_clicked: false,
            notes: vec![reason.clone()],
        };
        hold_open(&staged);
        return Err(reason);
    };

    let mut staged = Staged {
        video_id: None,
        verified: Vec::new(),
        problem: Vec::new(),
        publish_clicked: false,
        notes: Vec::new(),
    };

    // 标记 + CDP 定位 + 注入。注入用 setFileInputFiles，绝不点按钮——那会弹系统文件框。
    let marked = evaluate(&page, &choose_js(index), timeout).await;
    if rejects_marked(marked.as_ref()) {
        staged.notes.push(format!(
            "标记阶段命中的 file input 数不是 1（实际 {marked:?}），注入未执行"
        ));
        return Ok(finish(staged));
    }
    if let Err(error) = set_files(&page, checked).await {
        staged.notes.push(format!("注入失败：{error}"));
        return Ok(finish(staged));
    }

    // 填标题与描述，逐个回读。
    let title = write_field(&page, TITLE_SELECTORS, &checked.plan.title, timeout).await;
    classify(&mut staged, "title", title);
    let description = write_field(
        &page,
        DESCRIPTION_SELECTORS,
        &checked.plan.description,
        timeout,
    )
    .await;
    classify(&mut staged, "description", description);

    match publish_gate(checked.plan.execute, checked.plan.privacy) {
        PublishGate::Hold(reason) => {
            staged.notes.push(reason.to_owned());
            return Ok(finish(staged));
        }
        PublishGate::Publish => {}
    }

    // 发布按钮：坐标点击（trusted），沿用本项目对 picker 类弹窗的既有结论——
    // JS 合成点击在这类框架里点了没反应。
    if !click_first_visible(&page, PUBLISH_SELECTORS, timeout).await {
        staged
            .notes
            .push("没找到唯一的发布按钮：视频已上传，请在浏览器里手动发布".to_owned());
        return Ok(finish(staged));
    }
    staged.publish_clicked = true;
    staged.video_id = wait_for_video_id(&page, timeout).await;
    if staged.video_id.is_none() {
        staged
            .notes
            .push("已点发布但没能从页面 URL 读到视频 id：需人工核对".to_owned());
    }
    Ok(finish(staged))
}

/// 标记阶段返回的值是不是「不是恰好 1 个命中」。
///
/// JS 侧把命中数当字符串返回：只有字符串 `"1"` 才继续注入，`null`、其它计数、读错一律停。
fn rejects_marked(value: Option<&Value>) -> bool {
    value.and_then(Value::as_str) != Some("1")
}

/// 只有没有确认发布时才需要把浏览器留给人。
fn needs_hold(staged: &Staged) -> bool {
    !staged.confirmed()
}

/// 把浏览器留在原地，直到人按下回车。
///
/// 这一步不是礼貌，是事实需要：`Browser` 在本函数返回时被 drop，Chrome 退出，
/// **一个正在传的视频会被掩掉**。所以凡是「没有确认发布」的结局，都必须先把窗口
/// 交回给人。stdin 不是终端时 `read_line` 直接返回 EOF，不阻断管道里的批量调用。
fn finish(staged: Staged) -> Staged {
    if needs_hold(&staged) {
        hold_open(&staged);
    }
    staged
}

fn hold_open(staged: &Staged) {
    for note in &staged.notes {
        eprintln!("ℹ {note}");
    }
    eprintln!(
        "▶ 浏览器保持打开：请先确认页面上的上传进度条走完，再按回车退出（回车会关掉浏览器）。",
    );
    let mut line = String::new();
    let _ = std::io::stdin().read_line(&mut line);
}

fn classify(staged: &mut Staged, name: &'static str, state: FieldState) {
    match state {
        FieldState::Verified => staged.verified.push(name),
        FieldState::Mismatch | FieldState::Absent => staged.problem.push(name),
    }
}

/// 带超时的 evaluate：页面崩溃时 CDP 调用永不返回，没有这层包裹整条流程挂死。
///
/// 返回的是 JS 的原始值（本模块的脚本只会返回字符串或 null），不在这里提前压成
/// `String`：`choose_js` 要的是计数，提前丢类型会让调用点无法区分「null」与「"null"」。
async fn evaluate(page: &Page, script: &str, within: Duration) -> Option<Value> {
    let result = tokio::time::timeout(within, page.evaluate(script))
        .await
        .ok()?;
    result.ok()?.value().cloned()
}

/// 轮询探针直到出现可判定的候选集，或超时。
async fn wait_for_candidates(page: &Page, timeout: Duration) -> Vec<InputCandidate> {
    let deadline = Instant::now() + Duration::from_secs(wait_secs());
    loop {
        if let Some(raw) = eval_text_as_string(evaluate(page, &probe_js(), timeout).await)
            && !raw.is_empty()
        {
            let candidates = parse_candidates(Some(raw.as_str()));
            // 拿到候选就返回，哪怕结论是 WrongPage：把「页面确实没有视频口」一路等成
            // 超时，只会让人以为还在加载。
            if !candidates.is_empty() {
                return candidates;
            }
        }
        if Instant::now() >= deadline {
            return Vec::new();
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

/// JS 返回的 `Value` → 字符串。非字符串（包括 `null`）都算 `None` = 没读到。
fn eval_text_as_string(value: Option<Value>) -> Option<String> {
    value.and_then(|v| v.as_str().map(str::to_owned))
}

async fn set_files(page: &Page, checked: &CheckedPlan) -> Result<(), String> {
    let doc = page
        .execute(GetDocumentParams::builder().depth(0).pierce(true).build())
        .await
        .map_err(|error| format!("DOM.getDocument: {error}"))?;
    let root = doc.result.root.node_id;
    let query = page
        .execute(QuerySelectorParams::new(
            root,
            format!("input[{CHOSEN_ATTR}='1']"),
        ))
        .await
        .map_err(|error| format!("查询选中的 file input: {error}"))?;
    let node_id = query.result.node_id;
    // CDP 对「查不到」返回 0，而不是报错；0 必须当成失败。
    if serde_json::to_value(node_id)
        .ok()
        .and_then(|value| value.as_u64())
        == Some(0)
    {
        return Err("打了标记的 file input 在 CDP DOM 里找不到".to_owned());
    }
    let params = SetFileInputFilesParams::builder()
        .files(vec![checked.plan.file.to_string_lossy().into_owned()])
        .node_id(node_id)
        .build()
        .map_err(|error| error.to_string())?;
    page.execute(params)
        .await
        .map_err(|error| format!("setFileInputFiles: {error}"))?;
    Ok(())
}

async fn write_field(page: &Page, selectors: &[&str], want: &str, timeout: Duration) -> FieldState {
    let readback = evaluate(page, &write_field_js(selectors, want), timeout).await;
    check_field(eval_text_as_string(readback).as_deref(), want)
}

/// 结构优先的 trusted 点击：恰好一个可见命中才点。
async fn click_first_visible(page: &Page, selectors: &[&str], timeout: Duration) -> bool {
    let script = format!(
        r#"(() => {{
  const sels = {selectors};
  const hits = [];
  const walk = (root) => {{
    for (const sel of sels) {{
      for (const el of root.querySelectorAll(sel)) {{
        if (el.getClientRects().length > 0) hits.push(el);
      }}
    }}
    for (const host of root.querySelectorAll('*')) {{
      if (host.shadowRoot) walk(host.shadowRoot);
    }}
  }};
  walk(document);
  if (hits.length !== 1) return String(hits.length);
  const box = hits[0].getBoundingClientRect();
  hits[0].scrollIntoView({{ block: 'center', inline: 'center' }});
  const after = hits[0].getBoundingClientRect();
  return JSON.stringify({{ x: after.x + after.width / 2, y: after.y + after.height / 2, n: hits.length }});
}})()"#,
        selectors = Value::Array(
            selectors
                .iter()
                .map(|selector| Value::String((*selector).to_owned()))
                .collect()
        )
    );
    let Some(value) = evaluate(page, &script, timeout).await else {
        return false;
    };
    let Some(point) = value
        .as_str()
        .and_then(|text| serde_json::from_str::<Value>(text).ok())
    else {
        return false;
    };
    let (Some(x), Some(y)) = (
        point.get("x").and_then(Value::as_f64),
        point.get("y").and_then(Value::as_f64),
    ) else {
        return false;
    };
    page.click(chromiumoxide::layout::Point::new(x, y))
        .await
        .is_ok()
}

/// 发布后等 URL 变成带 id 的形态。
async fn wait_for_video_id(page: &Page, timeout: Duration) -> Option<String> {
    let deadline = Instant::now() + Duration::from_secs(wait_secs());
    loop {
        // `page.url()` 同样是一次 CDP 往返，页面崩了它也会永不返回；不能因为「只是个 getter」
        // 就略过超时。单次卡住不致命，当成「这一轮没读到」继续轮询，由 deadline 兜底。
        let url = match tokio::time::timeout(timeout, page.url()).await {
            Ok(Ok(url)) => url,
            _ => None,
        };
        if let Some(url) = url
            && let Some(id) = video_id_from_url(&url)
        {
            return Some(id);
        }
        if Instant::now() >= deadline {
            return None;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(accept: &str, visible: bool) -> InputCandidate {
        InputCandidate {
            accept: accept.to_owned(),
            label: String::new(),
            visible,
        }
    }

    #[test]
    fn profile_is_its_own_directory_under_config_moonpub() {
        assert_eq!(
            profile_dir_under("/h"),
            PathBuf::from("/h/.config/moonpub/youtube-chrome-profile")
        );
        // HOME 缺失时退回 "."，不 panic（`profile_dir` 只在真实进程里读环境）。
        assert!(!profile_dir().as_os_str().is_empty());
    }

    /// 四个平台的 profile 必须互不相同，而且这条不能靠 import 别的模块来证明
    /// （`tests/module_boundaries.rs` 禁止 youtube 依赖它们），所以扫源码。
    #[test]
    fn the_four_browser_profiles_do_not_collide() {
        let mine = PROFILE_DIR_NAME;
        assert_ne!(mine, "chrome-profile");
        assert_ne!(mine, "xhs-chrome-profile");
        assert_ne!(mine, "bili-chrome-profile");

        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
        let others = ["cdp.rs", "xhs.rs", "bili/login.rs"];
        for file in others {
            let text = std::fs::read_to_string(root.join(file))
                .unwrap_or_else(|error| panic!("读 {file}: {error}"));
            for line in text
                .lines()
                .filter(|line| line.contains(".config/moonpub/"))
            {
                let name = line
                    .split(".config/moonpub/")
                    .nth(1)
                    .unwrap_or_default()
                    .split(['"', ')', '{'])
                    .next()
                    .unwrap_or_default()
                    .to_owned();
                // `moonpub-chrome-profile-{}-{}` 那类临时目录带 `{`，已被切掉。
                assert!(
                    name.is_empty() || name != mine,
                    "{file} 用了同一个 profile 目录名 {mine}"
                );
            }
        }
    }

    #[test]
    fn wait_time_falls_back_on_anything_unusable() {
        assert_eq!(parse_wait_secs(None), 180);
        assert_eq!(parse_wait_secs(Some("")), 180);
        assert_eq!(parse_wait_secs(Some("abc")), 180);
        assert_eq!(parse_wait_secs(Some("0")), 180, "0 秒等于「立刻失败」");
        assert_eq!(parse_wait_secs(Some("-5")), 180);
        assert_eq!(parse_wait_secs(Some(" 45 ")), 45, "两侧空白不该让配置失效");
    }

    #[test]
    fn cdp_timeout_falls_back_on_anything_unusable() {
        assert_eq!(parse_cdp_timeout_ms(None), 15_000);
        assert_eq!(parse_cdp_timeout_ms(Some("0")), 15_000);
        assert_eq!(parse_cdp_timeout_ms(Some("-1")), 15_000);
        assert_eq!(parse_cdp_timeout_ms(Some("garbage")), 15_000);
        assert_eq!(parse_cdp_timeout_ms(Some("2000")), 2_000);
    }

    /// `accept` 判据的四种真实形态。顺序不能反：把「不是图片就算视频」写成默认
    /// 通过，缩略图 input（`accept="image/*"`）会被选中，失败方式是静默的。
    #[test]
    fn accept_matching_prefers_an_explicit_video_signal() {
        assert!(accepts_video(""), "空 accept = 不限类型");
        assert!(accepts_video("video/*"));
        assert!(accepts_video("Video/MP4"), "大小写不该改变结论");
        assert!(accepts_video("*/*"));
        assert!(accepts_video(".mp4,.mov"));
        assert!(!accepts_video("image/*"), "缩略图 input");
        assert!(!accepts_video("image/png,image/jpeg"));
        assert!(!accepts_video("audio/*"));
        assert!(!accepts_video("application/pdf"));
        // 同时声明图片和视频：算收视频（视频口排第一是常见写法）。
        assert!(accepts_video("video/*,image/*"));
    }

    /// 四档结论都要能被真实构造，且**隐藏的候选一律出局**。
    #[test]
    fn picking_requires_exactly_one_visible_video_input() {
        assert_eq!(pick_file_input(&[]), Pick::Empty);

        // 只有缩略图 input：页面不对，不是「再等等」。
        assert_eq!(
            pick_file_input(&[candidate("image/*", true)]),
            Pick::WrongPage
        );

        // 可见的视频口，另有一个隐藏的同类（拖拽区/按钮区各一个，这是 Studio 的实际形状）。
        assert_eq!(
            pick_file_input(&[candidate("video/*", true), candidate("video/*", false)]),
            Pick::Ready(0)
        );

        // 两个都可见且都收视频：不猜。
        assert_eq!(
            pick_file_input(&[candidate("video/*", true), candidate("", true)]),
            Pick::Ambiguous(vec![0, 1])
        );

        // 可见但只收图片 → WrongPage，哪怕另有隐藏的收视频 input 也不选隐藏的。
        assert_eq!(
            pick_file_input(&[candidate("image/*", true), candidate("video/*", false)]),
            Pick::WrongPage
        );
    }

    #[test]
    fn pick_index_only_exists_when_ready() {
        assert_eq!(Pick::Ready(3).index(), Some(3));
        assert_eq!(Pick::Empty.index(), None);
        assert_eq!(Pick::WrongPage.index(), None);
        assert_eq!(Pick::Ambiguous(vec![0, 1]).index(), None);
    }

    /// 探针解析：坏 JSON、非数组、缺 `visible` 都算「没有候选」。
    #[test]
    fn a_probe_that_returns_garbage_is_no_candidates() {
        assert!(parse_candidates(None).is_empty());
        assert!(parse_candidates(Some("")).is_empty());
        assert!(parse_candidates(Some("not json")).is_empty());
        assert!(parse_candidates(Some("{}")).is_empty());
        assert!(parse_candidates(Some("null")).is_empty());
        assert!(parse_candidates(Some("[]")).is_empty());
        // 缺 visible 键：按不可见处理，宁可少选。
        let only = parse_candidates(Some(r#"[{"accept":"video/*"}]"#));
        assert_eq!(only.len(), 1);
        assert!(!only[0].visible);
        assert_eq!(pick_file_input(&only), Pick::WrongPage);
        // label 缺失不影响判断，只影响报错文案。
        let named = parse_candidates(Some(
            r#"[{"accept":"video/*","label":"视频文件","visible":true}]"#,
        ));
        assert_eq!(named[0].label, "视频文件");
        assert_eq!(pick_file_input(&named), Pick::Ready(0));
    }

    #[test]
    fn probe_reads_the_facts_the_judgment_needs() {
        let js = probe_js();
        assert!(js.contains("input[type=file]"), "只查 file input: {js}");
        assert!(js.contains("shadowRoot"), "Studio 用 shadow DOM: {js}");
        assert!(
            js.contains("getClientRects"),
            "position:fixed 下 offsetParent 为 null，可见性只能按 getClientRects 判"
        );
        assert!(js.contains("accept"), "accept 是唯一的类型信号: {js}");
        assert!(
            js.contains(INDEX_ATTR),
            "必须写序号，否则之后定位不到同一个元素"
        );
        // 探针只读：不点、不写 value、不注入文件、不提交。
        for bad in [
            ".click(",
            "setFileInputFiles",
            ".files =",
            ".value =",
            ".submit(",
        ] {
            assert!(!js.contains(bad), "探针不该含 {bad}: {js}");
        }
    }

    #[test]
    fn choose_and_write_scripts_agree_on_the_marker_names() {
        // 属性名一旦在 JS 里写错，Rust 侧的查询就永远查不到东西，而失败方式是一句
        // 「找不到节点」。所以两处拼串都必须用同一对常量，这里正向钉死。
        assert!(choose_js(2).contains(INDEX_ATTR));
        assert!(choose_js(2).contains(CHOSEN_ATTR));
        assert!(choose_js(2).contains("String(2)"), "序号要写进脚本");
        assert!(probe_js().contains(INDEX_ATTR));
        // choose 只打标记，不注入文件。
        for bad in ["setFileInputFiles", ".files =", ".click("] {
            assert!(!choose_js(0).contains(bad), "标记脚本不该含 {bad}");
        }
    }

    /// 写值脚本必须自己回读，且把事件派发出去（Polymer 绑的是原生 input 事件）。
    #[test]
    fn write_field_scripts_do_their_own_readback() {
        let js = write_field_js(&["input#title"], "带\"引号\"和\\反斜杠的标题");
        assert!(
            js.contains("dispatchEvent"),
            "不派发 input 事件框架收不到: {js}"
        );
        assert!(js.contains("'input'"), "事件名必须是 input");
        assert!(js.contains("return el.value"), "写完必须回读: {js}");
        assert!(js.contains("shadowRoot"), "候选要能穿透 shadow DOM: {js}");
        // 转义由 serde_json 负责，原文里的引号必须被转义而不是裸进去。
        assert!(js.contains(r#"\""#), "引号要转义: {js}");
        assert!(!js.contains(".submit("), "写值脚本不许提交: {js}");
        assert!(
            !js.contains("setFileInputFiles"),
            "写值脚本不许注入文件: {js}"
        );
    }

    /// 空描述不是异常；差一个字符就是异常。
    #[test]
    fn field_readback_must_match_or_say_so() {
        assert_eq!(check_field(Some("标题"), "标题"), FieldState::Verified);
        assert_eq!(
            check_field(Some(""), ""),
            FieldState::Verified,
            "没东西要写"
        );
        assert_eq!(
            check_field(None, ""),
            FieldState::Verified,
            "空字段没找到也不算问题"
        );
        assert_eq!(check_field(None, "标题"), FieldState::Absent, "选择器过期");
        assert_eq!(
            check_field(Some("另一个标题"), "标题"),
            FieldState::Mismatch,
            "平台改写或合成事件被忽略"
        );
        // 尾部空白被吃掉不值得报警，正文里少一个字必须报警。
        assert_eq!(check_field(Some("标题  "), "标题"), FieldState::Verified);
        assert_eq!(
            check_field(Some("标"), "标题"),
            FieldState::Mismatch,
            "截断必须被发现"
        );
    }

    #[test]
    fn public_videos_are_never_published_by_automation() {
        // 没 --execute：任何隐私档都停。
        assert_eq!(
            publish_gate(false, Privacy::Private),
            PublishGate::Hold(HOLD_PREVIEW)
        );
        assert_eq!(
            publish_gate(false, Privacy::Public),
            PublishGate::Hold(HOLD_PREVIEW),
            "闸门顺序反了会让预演变成真发布 public"
        );
        // 有 --execute：可撤的两档放行，public 拦住。
        assert_eq!(publish_gate(true, Privacy::Private), PublishGate::Publish);
        assert_eq!(publish_gate(true, Privacy::Unlisted), PublishGate::Publish);
        assert_eq!(
            publish_gate(true, Privacy::Public),
            PublishGate::Hold(HOLD_PUBLIC)
        );
    }

    /// 闸门的两条理由都必须真的给人看，不能是空串（空串会变成「不知道为什么没发」）。
    #[test]
    fn hold_reasons_are_actionable_sentences() {
        for reason in [HOLD_PREVIEW, HOLD_PUBLIC] {
            assert!(reason.chars().count() >= 12, "理由太短：{reason}");
            assert!(
                reason.contains("发布") || reason.contains("--execute"),
                "理由要点名下一步：{reason}"
            );
        }
        assert!(
            HOLD_PUBLIC.contains("浏览器"),
            "public 的拦截必须告诉人去浏览器里自己做，而不是只说不发"
        );
    }

    /// `confirmed()` 的三个条件逐个拆掉都会让结论翻转——只测「全真」等于没测。
    #[test]
    fn published_needs_id_clean_fields_and_a_click() {
        let staged = |id: Option<&str>, problem: &[&'static str], clicked: bool| Staged {
            video_id: id.map(str::to_owned),
            verified: Vec::new(),
            problem: problem.to_vec(),
            publish_clicked: clicked,
            notes: Vec::new(),
        };
        assert!(staged(Some("abc123DEF-_"), &[], true).confirmed());
        // 没点按钮，却有 id（比如上一轮的残留 URL）→ 不算发布。
        assert!(!staged(Some("abc123DEF-_"), &[], false).confirmed());
        // 点了但没 id → 不能替平台说「已发布」。
        assert!(!staged(None, &[], true).confirmed());
        // 点了、有 id，但标题没写进去 → 不能对观众说这条视频是好的。
        assert!(!staged(Some("abc123DEF-_"), &["title"], true).confirmed());
    }

    #[test]
    fn only_an_11_character_id_counts_as_a_video_id() {
        assert_eq!(
            video_id_from_url("https://www.youtube.com/watch?v=abc123DEF-_"),
            Some("abc123DEF-_".to_owned())
        );
        assert_eq!(
            video_id_from_url("https://youtu.be/abc123DEF-_"),
            Some("abc123DEF-_".to_owned())
        );
        assert_eq!(
            video_id_from_url("https://www.youtube.com/shorts/abc123DEF-_"),
            Some("abc123DEF-_".to_owned())
        );
        assert_eq!(
            video_id_from_url("https://www.youtube.com/embed/abc123DEF-_?start=1"),
            Some("abc123DEF-_".to_owned())
        );
        // 上传页与内容页都没有 id：必须回 None，不能编一条回执链接。
        assert_eq!(video_id_from_url("https://www.youtube.com/upload"), None);
        assert_eq!(
            video_id_from_url("https://studio.youtube.com/channel/UCxxxxx/videos"),
            None
        );
        // 长度不对的 `v=` 值（10 位、12 位）不算。
        assert_eq!(video_id_from_url("https://youtu.be/tooshort"), None);
        assert_eq!(
            video_id_from_url("https://www.youtube.com/watch?v=abcdefghijkl"),
            None
        );
        // 非法字符。
        assert_eq!(
            video_id_from_url("https://www.youtube.com/watch?v=abc!23DEF-_"),
            None
        );
        // 只认 `v=`：别的键里躺着的 11 位数字不该被当成本条视频。
        assert_eq!(
            video_id_from_url("https://www.youtube.com/watch?app=abc123DEF-_"),
            None,
            "app 参数的值不是视频 id"
        );
    }

    /// 带 fragment、带端口、大小写混排的 URL 也要能处理（真实页面 URL 从不干净）。
    #[test]
    fn urls_arrive_with_junk_attached() {
        assert_eq!(
            video_id_from_url("https://www.youtube.com/watch?v=abc123DEF-_&t=1s#frag"),
            Some("abc123DEF-_".to_owned())
        );
        assert_eq!(
            video_id_from_url("http://localhost:9000/watch?v=abc123DEF-_"),
            Some("abc123DEF-_".to_owned())
        );
        assert_eq!(
            video_id_from_url("www.youtube.com/watch?v=abc123DEF-_"),
            Some("abc123DEF-_".to_owned()),
            "没有 scheme 的相对形态也要认"
        );
        assert_eq!(video_id_from_url(""), None);
        assert_eq!(video_id_from_url("https://youtu.be/"), None);
    }

    /// CDP 调用的超时值必须真的被用上（模块头承诺过不挂死）。
    #[test]
    fn the_driver_passes_a_timeout_into_every_cdp_call() {
        let source = std::fs::read_to_string(
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/youtube/browser.rs"),
        )
        .expect("读本文件");
        // `evaluate` 只接受带 within 的形式，别在驱动器里新写一处裸 page.evaluate。
        let bare = source
            .lines()
            .filter(|line| line.contains("page.evaluate(") && !line.contains("within"))
            .count();
        assert_eq!(bare, 0, "page.evaluate 必须走带超时的 evaluate() 包装");
    }

    /// `classify` 把三种字段结论分流：Verified 进 verified，Mismatch 与 Absent 都进 problem。
    #[test]
    fn classify_splits_verified_from_problem_fields() {
        let mut staged = Staged {
            video_id: None,
            verified: Vec::new(),
            problem: Vec::new(),
            publish_clicked: false,
            notes: Vec::new(),
        };
        classify(&mut staged, "title", FieldState::Verified);
        classify(&mut staged, "description", FieldState::Mismatch);
        classify(&mut staged, "tags", FieldState::Absent);
        assert_eq!(staged.verified, vec!["title"]);
        assert_eq!(staged.problem, vec!["description", "tags"]);
    }

    /// JS 返回值只有 JSON 字符串算文本；null / 数字 / 缺失都算读不到。
    #[test]
    fn eval_text_as_string_only_accepts_json_strings() {
        assert_eq!(
            eval_text_as_string(Some(Value::String("input[type=file]".to_owned()))),
            Some("input[type=file]".to_owned())
        );
        assert_eq!(eval_text_as_string(Some(Value::Null)), None);
        assert_eq!(eval_text_as_string(Some(Value::from(1))), None);
        assert_eq!(eval_text_as_string(None), None);
    }

    /// 只有 confirmed() 的三种条件全满足才不拦；任何一项缺失都得留窗口给人。
    #[test]
    fn needs_hold_covers_every_unconfirmed_shape() {
        let confirmed = Staged {
            video_id: Some("abc123DEF-_".to_owned()),
            verified: Vec::new(),
            problem: Vec::new(),
            publish_clicked: true,
            notes: Vec::new(),
        };
        assert!(!needs_hold(&confirmed));
        let mut missing_id = confirmed.clone();
        missing_id.video_id = None;
        assert!(needs_hold(&missing_id));
        let mut missing_click = confirmed.clone();
        missing_click.publish_clicked = false;
        assert!(needs_hold(&missing_click));
        let mut problem = confirmed;
        problem.problem.push("title");
        assert!(needs_hold(&problem));
    }

    /// 标记阶段的 JS 返回值：只有字符串 "1" 放行，null / 其它计数 / 读错都拒绝注入。
    #[test]
    fn rejects_marked_only_accepts_a_single_hit() {
        assert!(!rejects_marked(Some(&Value::String("1".to_owned()))));
        assert!(rejects_marked(Some(&Value::String("2".to_owned()))));
        assert!(rejects_marked(Some(&Value::Null)));
        assert!(rejects_marked(None));
    }
}
