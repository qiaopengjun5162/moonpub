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
//! （[`publish_gate`]）、页面错误条判据（[`status_blocking_error`]）、以及探针/写值
//! JS 的形状（只读、转义、事件名）。
//!
//! **CDP 调用序列本身没有被任何测试覆盖**。选择器与流程（`ytcp-uploads-dialog`、
//! `#title-textarea #textbox`、`#next-button` 多步、可见性单选、`#done-button`、
//! 分享弹窗链接）取自公开的 Studio 自动化项目（creatorhub、fawazahmed0/youtube-uploader、
//! linouk23/youtube_uploader_selenium），并已用本机登录后的 Studio 上传页做过页面结构
//! 探测；改版仍可能让它们失效——所以 [`Staged::confirmed`] 坚持「按钮点了 + 视频 id
//! 读到了 + 字段回读一致 + 向导内回读到目标可见性单选已选中」四条同时成立才算发布。
//! 能跑通与否最终只有真机冒烟能回答。
//!
//! # 2026-12-22 真机校准
//!
//! 三条不能退回去的约束：① 注入前必须把视频路径 canonicalize 成绝对路径，CDP
//! `DOM.setFileInputFiles` 在 Chrome 自己的 cwd 下解析相对路径，会报「文件不可读」；
//! ② 上传向导弹窗打开后，背景编辑页也有同名的儿童向 / 可见性单选，且
//! `getClientRects()` 同样非空，向导内的查找与点击必须限定在 [`UPLOAD_DIALOG_SCOPE`]；
//! ③ 返回坐标前用 `document.elementFromPoint` 确认命中目标（否则落在
//! `tp-yt-iron-overlay-backdrop.opened` 上的可信点击会被吃掉），点完再回读
//! `aria-checked` / `checked` 才算选中。

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use chromiumoxide::Page;
use chromiumoxide::browser::Browser;
use chromiumoxide::cdp::browser_protocol::dom::{
    GetDocumentParams, QuerySelectorParams, SetFileInputFilesParams,
};
use chromiumoxide::cdp::browser_protocol::input::InsertTextParams;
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

// 选择器取自公开的 Studio 自动化项目（creatorhub、fawazahmed0/youtube-uploader、
// linouk23/youtube_uploader_selenium 等）：它们都对着 `ytcp-uploads-dialog` 这一套
// Polymer（ShadyDOM）组件操作。

/// 详情编辑区（上传完成后 Studio 自动跳到这一步）。
const STUDIO_EDITOR_SELECTORS: &[&str] = &[
    "ytcp-video-metadata-editor#details",
    "ytcp-video-metadata-editor",
    "#title-textarea #textbox[contenteditable=\"true\"]",
];

/// 标题输入框候选。
///
/// Studio 的标题是 `contenteditable` 的 `#textbox`（不是 `textarea`/`input`），
/// 所以只能走「聚焦 + 插入文本」，且必须回读 `innerText`。多候选是刻意的：
/// Studio 改版过几次，写死一条等于改版即失败。
const TITLE_SELECTORS: &[&str] = &[
    "#title-textarea #textbox[contenteditable=\"true\"]",
    "ytcp-social-suggestions-textbox#title-textarea #textbox",
    "#textbox[aria-label*=\"title\" i]",
    "#textbox[aria-label*=\"标题\"]",
    "#title-textarea #textbox",
];

/// 描述输入框候选（同样是 contenteditable）。
const DESCRIPTION_SELECTORS: &[&str] = &[
    "#description-container #child-input #textbox[contenteditable=\"true\"]",
    "#description-textarea #textbox[contenteditable=\"true\"]",
    "#description-container #textbox",
];

/// 「是否为儿童打造」的互斥单选。不显式选一项时 Studio 不允许进入下一步。
const MADE_FOR_KIDS_YES: &[&str] = &[
    "tp-yt-paper-radio-button[name=\"VIDEO_MADE_FOR_KIDS_MFK\"]",
    "[name=\"VIDEO_MADE_FOR_KIDS_MFK\"]",
];
const MADE_FOR_KIDS_NO: &[&str] = &[
    "tp-yt-paper-radio-button[name=\"VIDEO_MADE_FOR_KIDS_NOT_MFK\"]",
    "[name=\"VIDEO_MADE_FOR_KIDS_NOT_MFK\"]",
];

/// 下一步（详情 → 视频元素 → 检查 → 可见性）；每一步都是同一个 `#next-button`。
const NEXT_SELECTORS: &[&str] = &["#next-button", "ytcp-button#next-button"];

/// 最终提交按钮。Studio 是 `#done-button`（不是 `#publish`），公开/不公开/私享
/// 三档共用同一个按钮。
const DONE_SELECTORS: &[&str] = &["#done-button", "ytcp-button#done-button"];

/// 可见性三档的单选 name（与 [`Privacy::wire`] 大写对应）。
const VISIBILITY_PUBLIC: &[&str] = &[
    "tp-yt-paper-radio-button[name=\"PUBLIC\"]",
    "[name=\"PUBLIC\"]",
];
const VISIBILITY_UNLISTED: &[&str] = &[
    "tp-yt-paper-radio-button[name=\"UNLISTED\"]",
    "[name=\"UNLISTED\"]",
];
const VISIBILITY_PRIVATE: &[&str] = &[
    "tp-yt-paper-radio-button[name=\"PRIVATE\"]",
    "[name=\"PRIVATE\"]",
];

/// 视频链接元素（`youtu.be/<id>` 或 `/shorts/<id>`），分享弹窗里出现。
const VIDEO_LINK_SELECTORS: &[&str] = &[
    "a#video-link",
    "ytcp-video-share-dialog a#share-url",
    "a.ytcp-video-info[href*=\"youtu.be\"]",
    "a.ytcp-video-info[href*=\"youtube.com\"]",
    ".video-url-fadeable a[href]",
];

/// 可见性单选的选择器。
fn visibility_selectors(privacy: Privacy) -> &'static [&'static str] {
    match privacy {
        Privacy::Public => VISIBILITY_PUBLIC,
        Privacy::Unlisted => VISIBILITY_UNLISTED,
        Privacy::Private => VISIBILITY_PRIVATE,
    }
}

/// 上传向导弹窗宿主。见模块头 2026-12-22 真机校准第 ② 条：向导打开后背景编辑页
/// 也有同名单选且同样「可见」，不限定作用域就会点到被遮罩挡住的背景那一组。
const UPLOAD_DIALOG_SCOPE: &[&str] = &["ytcp-uploads-dialog"];

/// 选择器数组 → JSON 字面量，嵌入 JS 脚本用。
fn js_string_array(selectors: &[&str]) -> String {
    Value::Array(
        selectors
            .iter()
            .map(|selector| Value::String((*selector).to_owned()))
            .collect(),
    )
    .to_string()
}

/// 作用域 + 可见元素查找的公共 JS 片段。
///
/// `scopeRoots` 把查找限定在指定宿主（空 `scope` 返回整个 document，供详情编辑页用）；
/// `pickVisible` 按候选顺序取第一个可见且未禁用的元素，并穿透 shadow DOM。
const SCOPE_SNIPPET: &str = r#"
  const scopeRoots = (root, scope) => {
    if (!scope.length) return [root];
    const out = [];
    for (const sel of scope) {
      for (const el of root.querySelectorAll(sel)) out.push(el);
    }
    return out;
  };
  const pickVisible = (root, sels) => {
    if (!root) return null;
    const disabled = (el) => el.disabled === true || el.hasAttribute('disabled') || el.getAttribute('aria-disabled') === 'true';
    for (const sel of sels) {
      for (const el of root.querySelectorAll(sel)) {
        if (el.getClientRects().length === 0) continue;
        if (disabled(el)) continue;
        return el;
      }
    }
    for (const host of root.querySelectorAll('*')) {
      if (!host.shadowRoot) continue;
      const el = pickVisible(host.shadowRoot, sels);
      if (el) return el;
    }
    return null;
  };
  const pickScoped = (scope, sels) => {
    for (const root of scopeRoots(document, scope)) {
      const el = pickVisible(root, sels);
      if (el) return el;
    }
    return null;
  };"#;

/// 在 `scope` 内找第一个可见目标并返回可信点击坐标。
///
/// 返回空串表示没找到、被禁用、尺寸为 0，或视口中心点被别的元素挡住
/// （典型是 `tp-yt-iron-overlay-backdrop.opened`）。挡住时宁可不点，也不发一次
/// 必然被吃掉的可信点击。脚本只算坐标，不在页内 `element.click()`。
pub(crate) fn click_target_js(scope: &[&str], selectors: &[&str]) -> String {
    format!(
        r#"(() => {{{SCOPE_SNIPPET}
  const el = pickScoped({scope}, {selectors});
  if (!el) return '';
  try {{ el.scrollIntoView({{ block: 'center', inline: 'center' }}); }} catch (e) {{}}
  const r = el.getBoundingClientRect();
  if (r.width === 0 || r.height === 0) return '';
  const x = r.x + r.width / 2;
  const y = r.y + r.height / 2;
  const hit = document.elementFromPoint(x, y);
  if (!hit) return '';
  if (!(hit === el || el.contains(hit) || hit.contains(el))) return '';
  return JSON.stringify({{ x: x, y: y }});
}})()"#,
        scope = js_string_array(scope),
        selectors = js_string_array(selectors),
    )
}

/// 在 `scope` 内回读目标单选是否真的选中。
///
/// 返回 `"1"` 选中、`"0"` 未选中、空串未找到。判据同时认 `aria-checked="true"`、
/// 原生 `checked` 属性与内部 `<input>` 的 `checked`：Polymer 单选与普通单选都覆盖。
pub(crate) fn option_checked_js(scope: &[&str], selectors: &[&str]) -> String {
    format!(
        r#"(() => {{{SCOPE_SNIPPET}
  const el = pickScoped({scope}, {selectors});
  if (!el) return '';
  if (el.getAttribute('aria-checked') === 'true') return '1';
  if (el.checked === true) return '1';
  const inner = typeof el.querySelector === 'function' ? el.querySelector('input[type=radio], input[type=checkbox]') : null;
  if (inner && inner.checked === true) return '1';
  return '0';
}})()"#,
        scope = js_string_array(scope),
        selectors = js_string_array(selectors),
    )
}

/// 统计 `scope` 内可见命中数（供等待步骤出现）。
pub(crate) fn visible_count_js(scope: &[&str], selectors: &[&str]) -> String {
    format!(
        r#"(() => {{{SCOPE_SNIPPET}
  const roots = scopeRoots(document, {scope});
  const sels = {selectors};
  let hit = 0;
  const walk = (root) => {{
    for (const sel of sels) {{
      for (const el of root.querySelectorAll(sel)) {{
        if (el.getClientRects().length > 0) hit += 1;
      }}
    }}
    for (const host of root.querySelectorAll('*')) {{
      if (host.shadowRoot) walk(host.shadowRoot);
    }}
  }};
  for (const root of roots) walk(root);
  return String(hit);
}})()"#,
        scope = js_string_array(scope),
        selectors = js_string_array(selectors),
    )
}

/// JS 返回的选中标记：只有字符串 `"1"` 算选中；`"0"`、空串、null 都不算。
fn checked_flag_is_on(raw: Option<&str>) -> bool {
    raw == Some("1")
}

/// 把待上传视频解析成绝对路径。
///
/// CDP `DOM.setFileInputFiles` 由 Chrome 进程按自己的 cwd 解析相对路径；用户在仓库里
/// 传 `out/demo.mp4` 会被解析到 Chrome 找不到的位置，页面只报「找不到或无法读取你的
/// 文件」。必须先 canonicalize，并把缺失文件变成一句能看懂的错。
fn absolute_video_path(file: &Path) -> Result<String, String> {
    let canonical = std::fs::canonicalize(file)
        .map_err(|error| format!("视频文件不可读（{}）：{error}", file.display()))?;
    canonical
        .to_str()
        .map(str::to_owned)
        .ok_or_else(|| format!("视频路径不是合法 UTF-8：{}", canonical.display()))
}

/// 读 Studio 页面状态（错误条、上传进度、检查状态、分享弹窗是否出现）。
///
/// 只读，不写。错误的判据([`status_blocking_error`])是纯函数、有测试：上传失败时
/// Studio 会在 `.error-area` 里写「Daily upload limit reached / 上传上限」之类，
/// 不先读它就会一路等到超时，报出一句看不出原因的「没能确认发布」。
pub(crate) fn page_status_js() -> String {
    r#"(() => {
  const q = (sel) => document.querySelector(sel);
  const err = q('.error-area.style-scope.ytcp-uploads-dialog, .error-area');
  const errText = err ? String(err.innerText || '').trim().slice(0, 200) : '';
  const prog = q('ytcp-video-upload-progress .progress-label, ytcp-video-upload-progress span');
  const progText = prog ? String(prog.innerText || '').trim().slice(0, 80) : '';
  const checksEl = q('ytcp-video-upload-progress[checks-summary-status-v2]');
  const checksStatus = checksEl ? String(checksEl.getAttribute('checks-summary-status-v2') || '') : '';
  const share = !!q('ytcp-video-share-dialog');
  const dialog = !!q('ytcp-uploads-dialog');
  return JSON.stringify({ err: errText, progress: progText, checks: checksStatus, share: share, dialog: dialog });
})()"#
        .to_owned()
}

/// [`page_status_js`] 读回来的页面状态。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct PageStatus {
    pub(crate) err: String,
    pub(crate) progress: String,
    pub(crate) checks: String,
    pub(crate) share: bool,
    pub(crate) dialog: bool,
}

/// 解析页面状态 JSON；读不懂返回 `None`（当成「这一轮没读到」，继续轮询）。
fn parse_page_status(raw: &str) -> Option<PageStatus> {
    let value: Value = serde_json::from_str(raw).ok()?;
    if !value.is_object() {
        return None;
    }
    Some(PageStatus {
        err: field_str(&value, "err"),
        progress: field_str(&value, "progress"),
        checks: field_str(&value, "checks"),
        share: value.get("share").and_then(Value::as_bool).unwrap_or(false),
        dialog: value
            .get("dialog")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    })
}

/// 页面错误条里有没有「立即停手」的硬错。软提示（例如需要人工确认的弹窗）不算。
pub(crate) fn status_blocking_error(status: &PageStatus) -> Option<String> {
    let text = status.err.trim();
    if text.is_empty() {
        return None;
    }
    Some(text.chars().take(120).collect())
}

/// 浏览器出站代理（可选）。设置 `MOONPUB_YOUTUBE_PROXY=http://127.0.0.1:7890` 时
/// Chrome 走该代理；留空则按系统网络。YouTube 需要能直连外网（或本机代理），
/// Chrome 不读 `HTTPS_PROXY` 环境变量，所以必须显式传 `--proxy-server`。
fn proxy_server() -> Option<String> {
    std::env::var("MOONPUB_YOUTUBE_PROXY")
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

/// 纯函数：这个 URL 是不是 Google 登录页。用来在轮询等待期间提示人去扫码/登录。
fn is_login_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    lower.contains("accounts.google.com")
        || lower.contains("accounts.youtube.com")
        || lower.contains("/signin")
        || lower.contains("servicelogin")
}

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
    /// 是否位于 Studio 的上传弹窗内（`ytcp-uploads-dialog` / `ytcp-uploads-file-picker`）。
    ///
    /// Studio 的视频 file input 是隐藏的：点「选择文件」/拖拽才是给用户的入口，
    /// 背后那个 `input[name=Filedata]` 永远 `display:none`。所以「隐藏」在这里不是
    /// 排除理由，`studio=true` 的隐藏 input 恰恰是唯一正确的目标。
    pub(crate) studio: bool,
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
/// 优先「可见且收视频」的候选；一个可见命中都没有时，才允许落到**藏在 Studio 上传
/// 弹窗里的隐藏 input**（`studio=true`）。理由见 [`InputCandidate::studio`]：
/// Studio 视频口本来就不渲染，按「必须可见」筛会把唯一的正确答案排除掉——这正是
/// 「上传页里等不到 file input」的根因。
pub(crate) fn pick_file_input(candidates: &[InputCandidate]) -> Pick {
    if candidates.is_empty() {
        return Pick::Empty;
    }
    let video_hits: Vec<usize> = candidates
        .iter()
        .enumerate()
        .filter(|(_, candidate)| accepts_video(&candidate.accept))
        .map(|(index, _)| index)
        .collect();
    let visible: Vec<usize> = video_hits
        .iter()
        .copied()
        .filter(|index| candidates[*index].visible)
        .collect();
    match visible.len() {
        1 => return Pick::Ready(visible[0]),
        2.. => return Pick::Ambiguous(visible),
        _ => {}
    }
    // 没有可见命中：只放宽到 Studio 上传弹窗里的隐藏 input（缩略图 input 是
    // image/*，已被 accepts_video 排除）。
    let studio: Vec<usize> = video_hits
        .iter()
        .copied()
        .filter(|index| candidates[*index].studio)
        .collect();
    match studio.len() {
        1 => Pick::Ready(studio[0]),
        2.. => Pick::Ambiguous(studio),
        _ => Pick::WrongPage,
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
            studio: item.get("studio").and_then(Value::as_bool).unwrap_or(false),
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
        studio: !!el.closest('ytcp-uploads-dialog, ytcp-uploads-file-picker'),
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

/// 页内查找一段 JS（穿透 shadow DOM）：在 document 与所有 shadow root 里按候选顺序找。
///
/// Studio（Polymer + ShadyDOM）绝大部分节点在 light DOM，但旧组件把 `#textbox`
/// 放进 shadow root 的版本也出现过，所以递归兜一层。写成 JS 片段供两个脚本共用。
const FIND_SNIPPET: &str = r#"
  const find = (root, sels) => {
    for (const sel of sels) {
      const el = root.querySelector(sel);
      if (el) return el;
    }
    for (const host of root.querySelectorAll('*')) {
      if (!host.shadowRoot) continue;
      const el = find(host.shadowRoot, sels);
      if (el) return el;
    }
    return null;
  };"#;

/// 聚焦 + 全选候选框内容（输入前必须把旧内容选掉，否则 `insertText` 会追加）。
///
/// 返回 `"contenteditable"` / `"input"` / `"absent"`。为什么用「先全选 + CDP
/// `Input.insertText`」而不是 JS 直接赋 `.value`：Studio 的标题与描述是 Polymer 的
/// `contenteditable` 节点（根本没有 `.value`），且框架只认真实编辑事件——公开的
/// Playwright/Puppeteer 上传器（creatorhub、youtube-uploader）都是「点开 → Ctrl+A →
/// Backspace → insertText」，合成 `input` 事件在某些版本上不被接受。
pub(crate) fn focus_and_select_js(selectors: &[&str]) -> String {
    let list = Value::Array(
        selectors
            .iter()
            .map(|s| Value::String((*s).to_owned()))
            .collect(),
    );
    format!(
        r#"(() => {{{FIND_SNIPPET}
  const el = find(document, {list});
  if (!el) return 'absent';
  el.focus();
  const editable = el.isContentEditable || el.getAttribute('contenteditable') === 'true';
  try {{
    if (editable) {{
      const range = document.createRange();
      range.selectNodeContents(el);
      const sel = window.getSelection();
      sel.removeAllRanges();
      sel.addRange(range);
      return 'contenteditable';
    }}
    if (typeof el.select === 'function') el.select();
    else el.value = '';
    return 'input';
  }} catch (e) {{
    return 'absent';
  }}
}})()"#
    )
}

/// 回读候选框当前内容：contenteditable 读 `innerText`，input/textarea 读 `value`。
pub(crate) fn read_field_js(selectors: &[&str]) -> String {
    let list = Value::Array(
        selectors
            .iter()
            .map(|s| Value::String((*s).to_owned()))
            .collect(),
    );
    format!(
        r#"(() => {{{FIND_SNIPPET}
  const el = find(document, {list});
  if (!el) return null;
  const editable = el.isContentEditable || el.getAttribute('contenteditable') === 'true';
  return editable ? String(el.innerText || '') : String(el.value || '');
}})()"#
    )
}

/// CDP `Input.insertText` 没成时的 JS 兜底：`execCommand('insertText')` + 合成 `input`。
pub(crate) fn fallback_insert_js(selectors: &[&str], value: &str) -> String {
    let list = Value::Array(
        selectors
            .iter()
            .map(|s| Value::String((*s).to_owned()))
            .collect(),
    );
    let payload = Value::String(value.to_owned());
    format!(
        r#"(() => {{{FIND_SNIPPET}
  const el = find(document, {list});
  if (!el) return null;
  const want = {payload};
  el.focus();
  const editable = el.isContentEditable || el.getAttribute('contenteditable') === 'true';
  let ok = false;
  try {{ ok = document.execCommand('insertText', false, want); }} catch (e) {{}}
  if (!ok) {{
    if (editable) el.textContent = want;
    else el.value = want;
    el.dispatchEvent(new Event('input', {{ bubbles: true }}));
    el.dispatchEvent(new Event('change', {{ bubbles: true }}));
  }}
  return editable ? String(el.innerText || '') : String(el.value || '');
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
///
/// 显式设置 `MOONPUB_YOUTUBE_ALLOW_PUBLIC=1` 时放行 public：页面流程已按 Studio 真实
/// 结构校准（见 `upload_async` 的步骤），闸门从「结构没验证」降级成人**主动同意**。
pub(crate) fn publish_gate(execute: bool, privacy: Privacy) -> PublishGate {
    publish_gate_with(execute, privacy, allow_public_from_env())
}

/// 纯判据：`allow_public` 由调用方给，测试不碰环境变量。
pub(crate) fn publish_gate_with(
    execute: bool,
    privacy: Privacy,
    allow_public: bool,
) -> PublishGate {
    if !execute {
        return PublishGate::Hold(HOLD_PREVIEW);
    }
    if privacy == Privacy::Public && !allow_public {
        return PublishGate::Hold(HOLD_PUBLIC);
    }
    PublishGate::Publish
}

/// `MOONPUB_YOUTUBE_ALLOW_PUBLIC` 是否被显式打开（`1`/`true`/`yes`）。
fn allow_public_from_env() -> bool {
    std::env::var("MOONPUB_YOUTUBE_ALLOW_PUBLIC")
        .map(|value| {
            matches!(
                value.trim().to_ascii_lowercase().as_str(),
                "1" | "true" | "yes"
            )
        })
        .unwrap_or(false)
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
    /// 是否在向导内回读到目标可见性单选真的被选中。
    ///
    /// 2026-12-22 真机：`#done-button` 点下去后页面可以给出视频 id，但视频停在私享
    /// 草稿（受众未回答 / 可见性未选）。没有这一条，`publish_clicked + video_id` 会把
    /// 私享草稿记成「已公开」。
    pub(crate) visibility_confirmed: bool,
    /// 停在半路的原因（闸门、按钮没找到、超时）。
    pub(crate) notes: Vec<String>,
}

impl Staged {
    /// 唯一可以对外说「已发布」的判据。
    ///
    /// 四个条件缺一个都不算：点了按钮但没有 id，说明页面没给出可核对的结果；字段没
    /// 回读一致就宣称发布，等于把「标题没写进去」的视频发给观众；没回读到目标可见性
    /// 单选选中，视频可能只是私享草稿。这条是 `invariants.toml` id=10 同源教训（接口
    /// 回 0 不等于已发布）在自动化车道上的形态。
    pub(crate) fn confirmed(&self) -> bool {
        self.publish_clicked
            && self.video_id.is_some()
            && self.problem.is_empty()
            && self.visibility_confirmed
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

/// 选注入目标：返回候选 file input 的下标。
///
/// probe 校准模式与「选不出来」两种情况都在这里收口：前者只落盘页面事实，后者把窗口
/// 留给人手动登录/上传——直接在那个窗口里操作，比重开一个浏览器有用。
async fn pick_upload_target(page: &Page, timeout: Duration, headed: bool) -> Result<usize, String> {
    let candidates = wait_for_candidates(page, timeout, headed).await;
    let pick = pick_file_input(&candidates);
    if let Some(dir) = probe_dir() {
        // 校准模式：只把页面事实落盘，不注入、不点击。
        let summary = dump_debug(page, timeout, &dir).await;
        return Err(format!(
            "probe 已落盘：{}（{}）",
            dir.display(),
            summary.join("; ")
        ));
    }
    let Some(index) = pick.index() else {
        let reason = match pick {
            Pick::Empty if !headed => {
                "上传页里等不到 file input：可能未登录（headless 模式无法人工登录，请加 --headed 重跑），或页面已改版".to_owned()
            }
            Pick::Empty => "上传页里等不到 file input：十有八九是没登录，或页面已改版".to_owned(),
            Pick::WrongPage => "页面上的 file input 没有一个接受视频：停在原样，未注入".to_owned(),
            Pick::Ambiguous(list) => format!(
                "有 {} 个候选 file input（{list:?}），无法确定哪个是视频上传口：停在原样，未注入",
                list.len()
            ),
            Pick::Ready(_) => unreachable!("上面已经取到过 index"),
        };
        let staged = Staged {
            video_id: None,
            verified: Vec::new(),
            problem: Vec::new(),
            publish_clicked: false,
            visibility_confirmed: false,
            notes: vec![reason.clone()],
        };
        hold_open(&staged, headed);
        return Err(reason);
    };
    Ok(index)
}

/// 起一个带本机登录态的 Studio 浏览器，并把 CDP 事件流挂到后台任务。
///
/// 默认无头；`headed`（`--headed`）只在首次登录或人工核对现场时显示窗口。
async fn launch_browser(headed: bool) -> Result<Browser, String> {
    // 手工列默认参数而不用 chromiumoxide 的 DEFAULT_ARGS：后者带 `--enable-automation`，
    // Google 登录页会据此直接拒绝（「此浏览器或应用可能不安全」）。
    // 注意：chromiumoxide 的 `args()` 会给每一项自动补 `--`，所以这里**不能**再自带 `--`，
    // 否则会变成 `----no-first-run` 这种非法参数被 Chrome 忽略。
    let mut builder = chromiumoxide::BrowserConfig::builder()
        .no_sandbox()
        .user_data_dir(profile_dir())
        .disable_default_args();
    builder = if headed {
        builder.with_head().hide()
    } else {
        builder.new_headless_mode().window_size(1440, 900)
    };
    let mut builder = builder.args([
        "no-first-run",
        "no-default-browser-check",
        "disable-background-networking",
        "disable-background-timer-throttling",
        "disable-backgrounding-occluded-windows",
        "disable-breakpad",
        "disable-client-side-phishing-detection",
        "disable-component-extensions-with-background-pages",
        "disable-default-apps",
        "disable-dev-shm-usage",
        // 无 GPU 的沙盒/容器里 GPU 进程会反复崩溃并拖垮 network service，
        // 页面恒停在 chrome-error://chromewebdata/；禁 GPU 走软件渲染。
        "disable-gpu",
        "disable-features=TranslateUI",
        "disable-hang-monitor",
        "disable-ipc-flooding-protection",
        "disable-popup-blocking",
        "disable-prompt-on-repost",
        "disable-renderer-backgrounding",
        "disable-sync",
        "disable-quic",
        "force-color-profile=srgb",
        "metrics-recording-only",
        // 不要加 `use-mock-keychain`：macOS 上 Chrome 的 cookie 是用 v11 应用绑定密钥
        // 加密的，mock keychain 的密钥不跨进程持久；下一次启动就解不开上一 轮登录写入的
        // cookie，Chrome 会直接把 SID 之类的会话 cookie 当坏数据清掉 → 每次启动都要求
        // 重新登录。用系统真实 Keychain（默认行为）登录态才能留存。
        "password-store=basic",
        "lang=zh-CN",
        "start-maximized",
    ]);
    if let Some(proxy) = proxy_server() {
        eprintln!("ℹ YouTube 浏览器代理：{proxy}");
        builder = builder.arg(format!("proxy-server={proxy}"));
    }
    let config = Browser::launch(
        builder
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
    Ok(browser)
}

/// 填完标题/描述后走完上传向导：闸门 → 儿童向 → 可见性 → `#done-button`。
///
/// 每一步都限定向导弹窗作用域并回读选中状态；任何一步失败返回一句给用户看的
/// note，调用方只记进 `Staged.notes` 并收尾——视频已经注入，不能丢掉已发生的事实。
async fn advance_wizard(
    page: &Page,
    checked: &CheckedPlan,
    timeout: Duration,
    staged: &mut Staged,
) -> Result<(), String> {
    if let PublishGate::Hold(reason) = publish_gate(checked.plan.execute, checked.plan.privacy) {
        return Err(reason.to_owned());
    }

    // 儿童向声明：必须显式选一项才能点 Next。没给 --kids 时选「不是为儿童打造」
    // （Studio 默认口径），--kids yes 才选 MFK。写不进就停，带着「未回答受众」
    // 继续点 Next 只会一路空等。
    let kids = if checked.plan.made_for_kids == Some(true) {
        MADE_FOR_KIDS_YES
    } else {
        MADE_FOR_KIDS_NO
    };
    select_option(page, UPLOAD_DIALOG_SCOPE, kids, timeout)
        .await
        .map_err(|reason| format!("没能选中「是否为儿童打造」单选：{reason}"))?;

    // 详情 → 视频元素 → 检查 → 可见性：逐步点 Next，直到可见性单选出现。
    advance_to_visibility(page, timeout).await?;
    let privacy = visibility_selectors(checked.plan.privacy);
    select_option(page, UPLOAD_DIALOG_SCOPE, privacy, timeout)
        .await
        .map_err(|reason| {
            format!(
                "没能选中可见性单选（{}）：{reason}；停在发布前",
                checked.plan.privacy.wire()
            )
        })?;
    staged.visibility_confirmed = true;
    // 最终提交：Studio 的 `#done-button`（三档可见性共用）。
    if !click_first_visible(page, UPLOAD_DIALOG_SCOPE, DONE_SELECTORS, timeout).await {
        return Err("没找到或点不到 #done-button：视频已填好，请在浏览器里手动点发布".to_owned());
    }
    Ok(())
}

async fn upload_async(checked: &CheckedPlan) -> Result<Staged, String> {
    let headed = checked.plan.headed;
    let mut browser = launch_browser(headed).await?;

    // 整段流程包在 async 块里，结束后统一优雅关浏览器：
    // 直接 drop 会 kill Chrome，登录 cookie 的 SQLite 事务来不及提交 → 下次启动又回到未登录。
    let result: Result<Staged, String> = async {
        let page = browser
            .new_page(UPLOAD_URL)
            .await
            .map_err(|e| format!("open {UPLOAD_URL}: {e}"))?;
        let timeout = Duration::from_millis(cdp_timeout_ms());

        let index = pick_upload_target(&page, timeout, headed).await?;

        let mut staged = Staged {
            video_id: None,
            verified: Vec::new(),
            problem: Vec::new(),
            publish_clicked: false,
            visibility_confirmed: false,
            notes: Vec::new(),
        };

        // 标记 + CDP 定位 + 注入。注入用 setFileInputFiles，绝不点按钮——那会弹系统文件框。
        let marked = evaluate(&page, &choose_js(index), timeout).await;
        if rejects_marked(marked.as_ref()) {
            staged.notes.push(format!(
                "标记阶段命中的 file input 数不是 1（实际 {marked:?}），注入未执行"
            ));
            return Ok(finish(staged, headed));
        }
        if let Err(error) = set_files(&page, checked).await {
            staged.notes.push(format!("注入失败：{error}"));
            return Ok(finish(staged, headed));
        }

        // Studio 收下文件后会跳到详情编辑页（标题 / 简介这一步）。等不到就别往下走。
        if !wait_for_any_visible(&page, &[], STUDIO_EDITOR_SELECTORS, timeout, wait_secs()).await {
            staged
                .notes
                .push("注入后没等到 Studio 详情编辑页：请检查浏览器里上传是否开始".to_owned());
            return Ok(finish(staged, headed));
        }

        // 填标题与描述，逐个回读（contenteditable：聚焦 → 全选 → CDP insertText）。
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

        // 儿童向 → 闸门 → 可见性 → #done-button 全段收进 advance_wizard：每一步都
        // 限定向导弹窗、点击后回读选中状态；任何一步失败只记 note 并收尾。
        if let Err(reason) = advance_wizard(&page, checked, timeout, &mut staged).await {
            staged.notes.push(reason);
            return Ok(finish(staged, headed));
        }
        staged.publish_clicked = true;
        staged.video_id = wait_for_publish_result(&page, timeout, &mut staged).await;
        if staged.video_id.is_none() {
            staged.notes.push(
                "已点 #done-button 但没读到视频链接/id：请到 Studio 内容页核对，勿重跑".to_owned(),
            );
        }
        Ok(finish(staged, headed))
    }
    .await;
    // 优雅关闭：先 Browser.close（让 Chrome 把 cookie/偏好写盘），再等进程退出。
    // 超时也不阻塞主流程；退出失败才回落到 drop 的 kill。
    if tokio::time::timeout(Duration::from_secs(10), browser.close())
        .await
        .is_ok()
    {
        let _ = tokio::time::timeout(Duration::from_secs(5), browser.wait()).await;
    }
    result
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
/// headless 下没有窗口可留，直接关闭并提示用 `--headed` 重跑核对现场。
fn finish(staged: Staged, headed: bool) -> Staged {
    if needs_hold(&staged) {
        hold_open(&staged, headed);
    }
    staged
}

fn hold_open(staged: &Staged, headed: bool) {
    for note in &staged.notes {
        eprintln!("ℹ {note}");
    }
    if !headed {
        eprintln!("ℹ 浏览器为 headless 模式，已关闭；可用 --headed 重跑核对页面状态。");
        return;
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

/// 校准模式的目标目录（`MOONPUB_YOUTUBE_PROBE_DIR`）；不设 = 正常上传。
fn probe_dir() -> Option<PathBuf> {
    std::env::var("MOONPUB_YOUTUBE_PROBE_DIR")
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

/// 读取当前 URL；页面无响应时不阻塞主循环。
async fn page_url(page: &Page, timeout: Duration) -> Option<String> {
    match tokio::time::timeout(timeout, page.url()).await {
        Ok(Ok(url)) => url,
        _ => None,
    }
}

/// 把页面当前状态落盘（截图 + URL/正文 + 可交互元素清单）。失败也只是少一份证据，不抛错。
async fn dump_debug(page: &Page, timeout: Duration, dir: &std::path::Path) -> Vec<String> {
    let _ = std::fs::create_dir_all(dir);
    let mut summary = Vec::new();
    if let Some(url) = page_url(page, timeout).await {
        summary.push(format!("url={url}"));
    }
    let params = chromiumoxide::page::ScreenshotParams::builder()
        .full_page(false)
        .build();
    let shot = tokio::time::timeout(
        Duration::from_secs(15),
        page.save_screenshot(params, dir.join("probe.png")),
    )
    .await;
    summary.push(format!(
        "shot={}",
        if shot.map(|result| result.is_ok()).unwrap_or(false) {
            "probe.png"
        } else {
            "failed"
        }
    ));
    if let Some(raw) = eval_text_as_string(evaluate(page, &probe_js(), timeout).await) {
        let _ = std::fs::write(dir.join("candidates.json"), &raw);
        summary.push(format!("candidates={} bytes", raw.len()));
    }
    if let Some(raw) = eval_text_as_string(evaluate(page, &probe_dump_js(), timeout).await) {
        let _ = std::fs::write(dir.join("dom.json"), &raw);
        summary.push(format!("dom={} bytes", raw.len()));
    }
    if let Some(text) =
        eval_text_as_string(evaluate(page, "document.body.innerText.slice(0, 6000)", timeout).await)
    {
        let _ = std::fs::write(dir.join("body.txt"), &text);
        summary.push(format!("body={} chars", text.chars().count()));
    }
    let _ = std::fs::write(dir.join("summary.txt"), summary.join("\n"));
    summary
}

/// 把页面上可见的交互元素读回来（含 shadow DOM），供校准选择器。
pub(crate) fn probe_dump_js() -> String {
    r#"(() => {
  const out = [];
  const sel = 'input,textarea,button,a,[contenteditable="true"],[role="button"],[role="textbox"],[role="radio"],[role="checkbox"],[role="combobox"],ytcp-button,ytcp-textarea,ytcp-textbox,ytcp-social-suggestions-textbox,tp-yt-paper-radio-button,tp-yt-paper-toggle-button';
  const walk = (root) => {
    for (const el of root.querySelectorAll(sel)) {
      const rect = el.getBoundingClientRect();
      if (rect.width === 0 && rect.height === 0) continue;
      out.push({
        tag: el.tagName.toLowerCase(),
        id: el.id || '',
        cls: String(el.className || '').slice(0, 80),
        name: el.getAttribute('name') || '',
        role: el.getAttribute('role') || '',
        type: el.getAttribute('type') || '',
        accept: el.getAttribute('accept') || '',
        ph: el.getAttribute('placeholder') || el.getAttribute('aria-placeholder') || '',
        aria: el.getAttribute('aria-label') || '',
        label: (el.innerText || '').trim().replace(/\s+/g, ' ').slice(0, 80),
        ce: el.getAttribute('contenteditable') || '',
        value: (el.value || '').slice(0, 60),
      });
    }
    for (const el of root.querySelectorAll('*')) {
      if (el.shadowRoot) walk(el.shadowRoot);
    }
  };
  walk(document);
  return JSON.stringify({ url: location.href, count: out.length, items: out });
})()"#
        .to_owned()
}

/// 轮询探针直到出现可判定的候选集，或超时。
///
/// 等待期间若停在 Google 登录页，只提示一次并继续等：登录是人工动作，窗口一直开着，
/// 直到上传口出现或 `MOONPUB_YOUTUBE_WAIT_SECS` 用尽。
/// headless 下没有窗口可登录，检测到登录页立即返回空（调用方提示加 `--headed`）。
async fn wait_for_candidates(page: &Page, timeout: Duration, headed: bool) -> Vec<InputCandidate> {
    let deadline = Instant::now() + Duration::from_secs(wait_secs());
    let mut prompted = false;
    loop {
        if let Some(url) = page_url(page, timeout).await
            && is_login_url(&url)
        {
            if !headed {
                return Vec::new();
            }
            if !prompted {
                eprintln!(
                    "▶ 检测到 Google 登录页：请在打开的浏览器窗口里登录 YouTube 账号（登录后自动继续，超时 {0} 秒）",
                    wait_secs()
                );
                prompted = true;
            }
        }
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
    let video = absolute_video_path(&checked.plan.file)?;
    let params = SetFileInputFilesParams::builder()
        .files(vec![video])
        .node_id(node_id)
        .build()
        .map_err(|error| error.to_string())?;
    page.execute(params)
        .await
        .map_err(|error| format!("setFileInputFiles: {error}"))?;
    Ok(())
}

/// 写一个字段并回读。
///
/// 步骤：JS 聚焦 + 全选旧内容 → CDP `Input.insertText`（trusted，产生原生编辑事件，
/// Polymer 才认）→ JS 兜底 `execCommand('insertText')` → JS 回读比对。
async fn write_field(page: &Page, selectors: &[&str], want: &str, timeout: Duration) -> FieldState {
    if want.trim().is_empty() {
        return FieldState::Verified;
    }
    let focused =
        eval_text_as_string(evaluate(page, &focus_and_select_js(selectors), timeout).await);
    if focused
        .as_deref()
        .is_none_or(|mode| mode.is_empty() || mode == "absent")
    {
        return FieldState::Absent;
    }
    let inserted = tokio::time::timeout(
        timeout,
        page.execute(InsertTextParams::new(want.to_owned())),
    )
    .await
    .map(|result| result.is_ok())
    .unwrap_or(false);
    if !inserted {
        evaluate(page, &fallback_insert_js(selectors, want), timeout).await;
    }
    let readback = eval_text_as_string(evaluate(page, &read_field_js(selectors), timeout).await);
    check_field(readback.as_deref(), want)
}

/// 结构优先的 trusted 点击：取第一个可见且未禁用的命中，按视口坐标点（CDP 鼠标事件）。
///
/// 与旧版「必须恰好 1 个命中」的差别：Studio 的同一段结构里常有隐藏的同 id 节点，
/// 而多候选列表里先命中的那条就是更具体的（例如 `tp-yt-paper-radio-button` 优先于
/// 宽松的 `[name=...]`）。要求唯一命中会把「其实能点」误报成「找不到」。
///
/// `scope` 决定在哪里找：详情编辑页在弹窗外传空（整个 document），上传向导里的
/// 单选 / 按钮必须传 [`UPLOAD_DIALOG_SCOPE`]。脚本先用 `elementFromPoint` 确认目标点
/// 没被遮罩挡住，挡住时返回空串，不发一次必然被吃掉的点击。
async fn click_first_visible(
    page: &Page,
    scope: &[&str],
    selectors: &[&str],
    timeout: Duration,
) -> bool {
    let script = click_target_js(scope, selectors);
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

/// 读一次目标单选在作用域内是否真的选中。
async fn option_is_checked(
    page: &Page,
    scope: &[&str],
    selectors: &[&str],
    timeout: Duration,
) -> bool {
    let raw =
        eval_text_as_string(evaluate(page, &option_checked_js(scope, selectors), timeout).await);
    checked_flag_is_on(raw.as_deref())
}

/// 点击后轮询回读，给 Polymer 的属性/渲染留一点时间。
async fn wait_until_checked(
    page: &Page,
    scope: &[&str],
    selectors: &[&str],
    timeout: Duration,
) -> bool {
    for _ in 0..5 {
        tokio::time::sleep(Duration::from_millis(300)).await;
        if option_is_checked(page, scope, selectors, timeout).await {
            return true;
        }
    }
    false
}

/// 选中一个单选并回读确认；点不中、被遮罩吃掉或回读仍为未选中都返回原因。
///
/// 只发 `click_first_visible` 然后假设成功，是 2026-12-22 真机「后台账写了已发布、
/// 实际是私享草稿」的入口：可信点击落在 backdrop 上不报错，流程照样往下走。
async fn select_option(
    page: &Page,
    scope: &[&str],
    selectors: &[&str],
    timeout: Duration,
) -> Result<(), String> {
    if option_is_checked(page, scope, selectors, timeout).await {
        return Ok(());
    }
    for _ in 0..3 {
        if click_first_visible(page, scope, selectors, timeout).await
            && wait_until_checked(page, scope, selectors, timeout).await
        {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(600)).await;
    }
    Err("点了单选但回读仍未选中（可能没点到或被弹窗遮罩吃掉）".to_owned())
}

/// 轮询直到 `scope` 内任一候选选择器「可见」，返回是否等到。
///
/// `scope` 为空 = 整个 document（详情编辑页）；向导里的步骤必须传
/// [`UPLOAD_DIALOG_SCOPE`]，否则背景编辑页的同名单选会让等待立刻假成功。
async fn wait_for_any_visible(
    page: &Page,
    scope: &[&str],
    selectors: &[&str],
    timeout: Duration,
    secs: u64,
) -> bool {
    let script = visible_count_js(scope, selectors);
    let deadline = Instant::now() + Duration::from_secs(secs.max(1));
    loop {
        if let Some(raw) = eval_text_as_string(evaluate(page, &script, timeout).await)
            && raw != "0"
            && !raw.is_empty()
        {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

/// 读一次页面状态（错误条/进度/检查/分享弹窗）。
async fn read_status(page: &Page, timeout: Duration) -> Option<PageStatus> {
    let raw = eval_text_as_string(evaluate(page, &page_status_js(), timeout).await)?;
    parse_page_status(&raw)
}

/// 读 Studio 弹窗里出现的视频链接（`<a href=...>`）。
async fn read_video_href(page: &Page, timeout: Duration) -> Option<String> {
    let list = Value::Array(
        VIDEO_LINK_SELECTORS
            .iter()
            .map(|s| Value::String((*s).to_owned()))
            .collect(),
    );
    let script = format!(
        r#"(() => {{
  const sels = {list};
  const pick = (root) => {{
    for (const sel of sels) {{
      for (const el of root.querySelectorAll(sel)) {{
        const href = el.getAttribute('href') || '';
        if (href) return href;
      }}
    }}
    for (const host of root.querySelectorAll('*')) {{
      if (!host.shadowRoot) continue;
      const href = pick(host.shadowRoot);
      if (href) return href;
    }}
    return '';
  }};
  return pick(document);
}})()"#
    );
    let href = eval_text_as_string(evaluate(page, &script, timeout).await)?;
    (!href.is_empty()).then_some(href)
}

/// 从详情页一路点 `#next-button` 到可见性步骤，直到三档单选之一可见。
///
/// 途中先看错误条：Studio 的「Daily upload limit reached / 上传上限」之类只显示在
/// `.error-area`，不看它就会一路空等到超时，报一句没有信息量的「超时」。
async fn advance_to_visibility(page: &Page, timeout: Duration) -> Result<(), String> {
    let all_visibility: &[&str] = &[
        "tp-yt-paper-radio-button[name=\"PUBLIC\"]",
        "tp-yt-paper-radio-button[name=\"UNLISTED\"]",
        "tp-yt-paper-radio-button[name=\"PRIVATE\"]",
        "[name=\"PUBLIC\"]",
        "[name=\"UNLISTED\"]",
        "[name=\"PRIVATE\"]",
    ];
    let deadline = Instant::now() + Duration::from_secs(wait_secs().max(60));
    let mut clicks = 0u32;
    loop {
        if wait_for_any_visible(page, UPLOAD_DIALOG_SCOPE, all_visibility, timeout, 1).await {
            return Ok(());
        }
        if let Some(status) = read_status(page, timeout).await
            && let Some(err) = status_blocking_error(&status)
        {
            return Err(format!("Studio 报错：{err}"));
        }
        if Instant::now() >= deadline {
            let progress = read_status(page, timeout)
                .await
                .map(|s| s.progress)
                .unwrap_or_default();
            return Err(if progress.is_empty() {
                "等待可见性步骤超时：上传/检查可能尚未完成".to_owned()
            } else {
                format!("等待可见性步骤超时（页面进度：{progress}）")
            });
        }
        if clicks < 8
            && click_first_visible(page, UPLOAD_DIALOG_SCOPE, NEXT_SELECTORS, timeout).await
        {
            clicks += 1;
            tokio::time::sleep(Duration::from_millis(1200)).await;
        } else {
            tokio::time::sleep(Duration::from_millis(800)).await;
        }
    }
}

/// 点完 `#done-button` 后等结果：视频链接 / 视频 id，或页面错误条。
async fn wait_for_publish_result(
    page: &Page,
    timeout: Duration,
    staged: &mut Staged,
) -> Option<String> {
    let deadline = Instant::now() + Duration::from_secs(wait_secs().max(60));
    loop {
        // 1) 页面已跳到带 id 的成品页/编辑页 URL。
        if let Some(url) = page_url(page, timeout).await
            && let Some(id) = video_id_from_url(&url)
        {
            return Some(id);
        }
        // 2) 分享弹窗/弹窗里的视频链接。
        if let Some(href) = read_video_href(page, timeout).await
            && let Some(id) = video_id_from_url(&href)
        {
            return Some(id);
        }
        // 3) 错误条。
        if let Some(status) = read_status(page, timeout).await
            && let Some(err) = status_blocking_error(&status)
        {
            staged.notes.push(format!("Studio 报错：{err}"));
            return None;
        }
        if Instant::now() >= deadline {
            return None;
        }
        tokio::time::sleep(Duration::from_millis(600)).await;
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
            studio: false,
        }
    }

    fn studio_candidate(accept: &str, visible: bool) -> InputCandidate {
        InputCandidate {
            studio: true,
            label: "Filedata".to_owned(),
            ..candidate(accept, visible)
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

        // Studio 的实际形状：视频 file input 藏在 `ytcp-uploads-file-picker` 里且
        // display:none（studio=true）；缩略图 input 则可见但只收 image/*。必须选中
        // 那个隐藏的上传口——旧判据「必须可见」会在这里报「等不到 file input」。
        assert_eq!(
            pick_file_input(&[studio_candidate("", false), candidate("image/*", true),]),
            Pick::Ready(0)
        );
        // Studio 弹窗里有多个收视频的隐藏 input：不猜。
        assert_eq!(
            pick_file_input(&[
                studio_candidate("", false),
                studio_candidate("video/*", false),
            ]),
            Pick::Ambiguous(vec![0, 1])
        );
        // 可见且收视频的候选仍优先于隐藏的 Studio input。
        assert_eq!(
            pick_file_input(&[
                studio_candidate("video/*", false),
                candidate("video/*", true),
            ]),
            Pick::Ready(1)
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

    /// 写字段的三段脚本：聚焦全选只碰选区、回读用 innerText/value、兜底才派发 input。
    #[test]
    fn field_scripts_match_studio_shapes() {
        // 聚焦脚本：contenteditable 走 Range 全选，返回模式字符串。
        let focus = focus_and_select_js(&["#title-textarea #textbox"]);
        assert!(focus.contains("isContentEditable"), "{focus}");
        assert!(focus.contains("selectNodeContents"), "{focus}");
        assert!(
            focus.contains("shadowRoot"),
            "候选要能穿透 shadow DOM: {focus}"
        );
        assert!(!focus.contains(".submit("), "{focus}");
        assert!(!focus.contains("setFileInputFiles"), "{focus}");

        // 回读脚本：contenteditable 读 innerText，普通输入框读 value。
        let read = read_field_js(&["#title-textarea #textbox"]);
        assert!(read.contains("innerText"), "{read}");
        assert!(read.contains("el.value"), "{read}");

        // 兜底插入：execCommand('insertText') + 合成 input 事件（Polymer 才收）。
        let insert = fallback_insert_js(&["input#title"], "带\"引号\"和\\反斜杠的标题");
        assert!(insert.contains("execCommand('insertText'"), "{insert}");
        assert!(
            insert.contains("dispatchEvent"),
            "兜底也要派发事件: {insert}"
        );
        assert!(insert.contains("'input'"), "{insert}");
        // 引号由 serde_json 转义，不能裸进字符串字面量。
        assert!(insert.contains(r#"\""#), "引号要转义: {insert}");
        assert!(!insert.contains(".submit("), "{insert}");
    }

    /// 页面状态 JSON 解析：坏输入算没读到；错误条非空才算硬错。
    #[test]
    fn page_status_parses_and_flags_errors() {
        assert!(parse_page_status("not json").is_none());
        assert!(parse_page_status("[]").is_none());
        let clean = parse_page_status(
            r#"{"err":"","progress":"Uploading 50%","checks":"","share":false,"dialog":true}"#,
        )
        .expect("合法 JSON");
        assert_eq!(clean.progress, "Uploading 50%");
        assert!(clean.dialog && !clean.share);
        assert_eq!(status_blocking_error(&clean), None);
        assert_eq!(status_blocking_error(&PageStatus::default()), None);

        let failed = parse_page_status(
            r#"{"err":"Daily upload limit reached","progress":"","checks":"","share":false,"dialog":true}"#,
        )
        .expect("合法 JSON");
        assert_eq!(
            status_blocking_error(&failed).as_deref(),
            Some("Daily upload limit reached")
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
            publish_gate_with(false, Privacy::Private, false),
            PublishGate::Hold(HOLD_PREVIEW)
        );
        assert_eq!(
            publish_gate_with(false, Privacy::Public, true),
            PublishGate::Hold(HOLD_PREVIEW),
            "闸门顺序反了会让预演变成真发布 public"
        );
        // 有 --execute：可撤的两档放行，public 默认拦住。
        assert_eq!(
            publish_gate_with(true, Privacy::Private, false),
            PublishGate::Publish
        );
        assert_eq!(
            publish_gate_with(true, Privacy::Unlisted, false),
            PublishGate::Publish
        );
        assert_eq!(
            publish_gate_with(true, Privacy::Public, false),
            PublishGate::Hold(HOLD_PUBLIC)
        );
        // 显式同意（MOONPUB_YOUTUBE_ALLOW_PUBLIC=1）后 public 才放行。
        assert_eq!(
            publish_gate_with(true, Privacy::Public, true),
            PublishGate::Publish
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

    /// `confirmed()` 的四个条件逐个拆掉都会让结论翻转——只测「全真」等于没测。
    #[test]
    fn published_needs_id_clean_fields_and_a_click() {
        let staged = |id: Option<&str>, problem: &[&'static str], clicked: bool| Staged {
            video_id: id.map(str::to_owned),
            verified: Vec::new(),
            problem: problem.to_vec(),
            publish_clicked: clicked,
            visibility_confirmed: true,
            notes: Vec::new(),
        };
        assert!(staged(Some("abc123DEF-_"), &[], true).confirmed());
        // 没点按钮，却有 id（比如上一轮的残留 URL）→ 不算发布。
        assert!(!staged(Some("abc123DEF-_"), &[], false).confirmed());
        // 点了但没 id → 不能替平台说「已发布」。
        assert!(!staged(None, &[], true).confirmed());
        // 点了、有 id，但标题没写进去 → 不能对观众说这条视频是好的。
        assert!(!staged(Some("abc123DEF-_"), &["title"], true).confirmed());
        // 点了、有 id、字段也干净，但没回读到目标可见性选中 → 可能是私享草稿。
        let mut unverified = staged(Some("abc123DEF-_"), &[], true);
        unverified.visibility_confirmed = false;
        assert!(!unverified.confirmed());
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
            visibility_confirmed: false,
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

    /// 只有 confirmed() 的四个条件全满足才不拦；任何一项缺失都得留窗口给人。
    #[test]
    fn needs_hold_covers_every_unconfirmed_shape() {
        let confirmed = Staged {
            video_id: Some("abc123DEF-_".to_owned()),
            verified: Vec::new(),
            problem: Vec::new(),
            publish_clicked: true,
            visibility_confirmed: true,
            notes: Vec::new(),
        };
        assert!(!needs_hold(&confirmed));
        let mut missing_id = confirmed.clone();
        missing_id.video_id = None;
        assert!(needs_hold(&missing_id));
        let mut missing_click = confirmed.clone();
        missing_click.publish_clicked = false;
        assert!(needs_hold(&missing_click));
        let mut missing_visibility = confirmed.clone();
        missing_visibility.visibility_confirmed = false;
        assert!(needs_hold(&missing_visibility));
        let mut problem = confirmed;
        problem.problem.push("title");
        assert!(needs_hold(&problem));
    }

    /// 注入前的绝对路径：相对路径必须变成绝对路径，不存在的文件要报「不可读」。
    #[test]
    fn absolute_video_path_resolves_relative_and_missing_files() {
        let relative = PathBuf::from("src/youtube/browser.rs");
        let resolved = absolute_video_path(&relative).expect("仓库里的文件必须能解析");
        let canonical = std::fs::canonicalize(&relative).expect("canonicalize");
        assert_eq!(PathBuf::from(&resolved), canonical);
        assert!(PathBuf::from(&resolved).is_absolute());

        let missing = absolute_video_path(Path::new("src/youtube/definitely-missing-video.mp4"));
        assert!(
            missing.unwrap_err().contains("不可读"),
            "缺失文件要报成一句看得懂的错"
        );
    }

    /// 点击脚本：限定在向导弹窗内、滚动后再量坐标、`elementFromPoint` 防遮罩，
    /// 且不在页内合成 `.click()`（只能是 Rust 侧可信鼠标事件）。
    #[test]
    fn click_script_is_scoped_and_checks_the_hit_point() {
        let script = click_target_js(UPLOAD_DIALOG_SCOPE, MADE_FOR_KIDS_NO);
        assert!(script.contains("ytcp-uploads-dialog"), "{script}");
        assert!(script.contains("VIDEO_MADE_FOR_KIDS_NOT_MFK"), "{script}");
        assert!(script.contains("scrollIntoView"), "{script}");
        assert!(script.contains("getBoundingClientRect"), "{script}");
        assert!(script.contains("elementFromPoint"), "{script}");
        assert!(script.contains("shadowRoot"), "{script}");
        for bad in [".click(", "dispatchEvent", "setFileInputFiles"] {
            assert!(!script.contains(bad), "点击脚本不该含 {bad}: {script}");
        }
        // 空 scope 表示整个 document（详情编辑页）。
        let page_wide = click_target_js(&[], NEXT_SELECTORS);
        assert!(page_wide.contains("return [root]"), "{page_wide}");
    }

    /// 选中回读脚本：在弹窗作用域内读 `aria-checked` / `checked`。
    #[test]
    fn checked_script_reads_the_scope_and_aria_state() {
        let js = option_checked_js(UPLOAD_DIALOG_SCOPE, VISIBILITY_PUBLIC);
        assert!(js.contains("ytcp-uploads-dialog"), "{js}");
        assert!(js.contains("PUBLIC"), "{js}");
        assert!(js.contains("aria-checked"), "{js}");
        assert!(js.contains("getClientRects"), "{js}");
    }

    /// 可选步骤等待脚本也受作用域约束（否则背景同名 radio 会让等待假成功）。
    #[test]
    fn visible_count_script_honours_the_scope() {
        let js = visible_count_js(UPLOAD_DIALOG_SCOPE, VISIBILITY_PRIVATE);
        assert!(js.contains("ytcp-uploads-dialog"), "{js}");
        assert!(js.contains("PRIVATE"), "{js}");
        assert!(js.contains("getClientRects"), "{js}");
    }

    /// 选中标记只认字符串 "1"；其它任何返回都不算选中。
    #[test]
    fn checked_flag_only_accepts_one() {
        assert!(checked_flag_is_on(Some("1")));
        assert!(!checked_flag_is_on(Some("0")));
        assert!(!checked_flag_is_on(Some("")));
        assert!(!checked_flag_is_on(None));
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
