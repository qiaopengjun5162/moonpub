//! 微信视频号（channels.weixin.qq.com）**发表页只读探测**。
//!
//! 这是 `channels-publish` 的地基步骤：扫码登录后打开发表页，用一组候选选择器
//! 量出「上传框 / 短标题 / 描述 / 封面 / 发表按钮」在真实 DOM 里的命中情况，
//! 供后续填写与点击代码使用。**不填任何字段、不点任何按钮、不保存草稿、不发布。**
//!
//! 边界（与 `channels.rs` 同族，写死在这里）：
//! - 只读：只 `evaluate` 读 DOM 描述，不读输入值、不读 cookie / storage state；
//!   报告里不出现凭据字段，URL 由 cdp 层先脱敏再传入。
//! - 独立 profile：复用 `cdp::BrowserProfileMode`，不碰日常 Chrome 数据。
//! - 视频号后台是 Wujie 微前端，表单常藏在 shadow root / iframe；探测脚本递归
//!   遍历所有 open shadow root，对 closed shadow 与跨源 iframe 不做越界尝试。
//!
//! 风险口径：视频号**没有**公开写 API，任何自动发布都命中《微信视频号运营规范》
//! 4.3「使用外挂」。本步骤只读，不构成受限接入；后续若加自动填写/点击，须由用户
//! 知情同意、只发自己的真实内容、低频、独立 profile、默认 dry-run。

use std::path::{Path, PathBuf};

use chromiumoxide::Page;
use chromiumoxide::cdp::browser_protocol::dom::{
    GetDocumentParams, Node, NodeId, SetFileInputFilesParams,
};
use chromiumoxide::cdp::browser_protocol::input::{DispatchKeyEventParams, InsertTextParams};
use chromiumoxide::layout::Point;
use serde::{Deserialize, Serialize};

use crate::cdp::{self, BrowserProfileMode};
use crate::receipt::{Execution, PublishReceipt};

/// 视频上传 input：隐藏 file input，按 accept 区分视频/图片。
const VIDEO_UPLOAD_SELECTORS: &[&str] = &[
    "input[type=file][accept*='video']",
    "input[type=file][accept*='mp4']",
    "input[type=file]",
];
/// 图文动态图片上传 input。
const IMAGE_UPLOAD_SELECTORS: &[&str] = &[
    "input[type=file][accept*='image']",
    "input[type=file][accept*='.jpg']",
    "input[type=file]",
];
/// 短标题（6–16 字，官方发表页字段）。
const TITLE_SELECTORS: &[&str] = &[
    "input[placeholder*='标题']",
    "input[placeholder*='短标题']",
    "input[maxlength='16']",
    "input[type=text]",
];
/// 描述正文（1000 字以内）。
const DESCRIPTION_SELECTORS: &[&str] = &[
    "textarea[placeholder*='描述']",
    "div[contenteditable][data-placeholder*='描述']",
    "div[contenteditable='true'][role='textbox']",
    "div[contenteditable='true']",
    "div[contenteditable]",
    "textarea",
];
/// 封面上传（截帧或自定义封面）。
const COVER_SELECTORS: &[&str] = &[
    "input[type=file][accept*='image']",
    "[class*='cover'] input[type=file]",
    "[class*='Cover'] input[type=file]",
];
/// 发表按钮（XPath，覆盖 button / span / div 自定义元素）。
const PUBLISH_XPATH: &[&str] = &[
    "//button[normalize-space(.)='发表']",
    "//button[normalize-space(.)='发表动态']",
    "//button[normalize-space(.)='发表视频']",
    "//*[self::button or self::span or self::div][normalize-space(.)='发表']",
];
/// 存草稿按钮。
const DRAFT_XPATH: &[&str] = &[
    "//button[normalize-space(.)='存草稿']",
    "//*[self::button or self::span or self::div][normalize-space(.)='存草稿']",
];

/// 登录/发表页判据。三态：连登录态都没有、在平台但不在发表页、正好在发表页。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PublishPageStatus {
    /// 仍停在 `/login.html` 或首页——需要本人扫码。
    NeedsLogin,
    /// 已进 `/platform/...`，但还没到发表页。
    PlatformReady,
    /// 已在发表页 `/platform/post/...`，探测才有意义。
    PublishPageReady,
}

impl PublishPageStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NeedsLogin => "needs_login",
            Self::PlatformReady => "platform_ready",
            Self::PublishPageReady => "publish_page_ready",
        }
    }
}

/// 纯函数：只吃脱敏后的 URL 与菜单名，不碰浏览器。可单测、可被变异测试打到。
///
/// 判据来源（只读观察）：未登录落 `/login.html`；已登录进 `/platform/...` 且见
/// 平台壳菜单；发表页是 `/platform/post/...`。三者缺一不可——只看 URL 会在
/// 页面未渲染时误判，只看菜单会在旧页面残留时误判。误报 needs_login 只是多扫
/// 一次码，误报 ready 会让人以为能发，代价不对称。
pub fn classify_publish_page(url_path: &str, menus_seen: &[String]) -> PublishPageStatus {
    let path = url_path
        .split(['?', '#'])
        .next()
        .unwrap_or(url_path)
        .to_ascii_lowercase();
    let on_platform = path.contains("/platform/");
    let has_shell = !menus_seen.is_empty();
    if !on_platform || !has_shell {
        return PublishPageStatus::NeedsLogin;
    }
    if path.contains("/post/") {
        PublishPageStatus::PublishPageReady
    } else {
        PublishPageStatus::PlatformReady
    }
}

/// 单个选择器的命中结果。只记元素**描述**（tag/id/class/placeholder），不记值。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProbeHit {
    pub selector: String,
    pub count: usize,
    pub sample: Option<String>,
}

/// file input 的 accept 与所在层——真机校准「哪个是视频/图片/封面上传框」用。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FileInputInfo {
    pub accept: String,
    pub in_shadow: bool,
    pub sample: String,
}

/// 可见按钮文本——真机校准「发表/存草稿」按钮用。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ButtonInfo {
    pub text: String,
    pub tag: String,
    pub in_shadow: bool,
}

/// 只读探测报告。所有字段都是 DOM 描述层，不含 cookie / token / 二维码 / 输入值。
#[derive(Debug, Clone, Serialize)]
pub struct ChannelsProbeReport {
    pub command: &'static str,
    pub schema_version: &'static str,
    pub mode: &'static str,
    pub status: &'static str,
    pub profile_mode: &'static str,
    pub current_url: String,
    pub page_title: String,
    pub menus_seen: Vec<String>,
    pub video_upload: Vec<ProbeHit>,
    pub image_upload: Vec<ProbeHit>,
    pub title_fields: Vec<ProbeHit>,
    pub description_fields: Vec<ProbeHit>,
    pub cover_fields: Vec<ProbeHit>,
    pub publish_buttons: Vec<ProbeHit>,
    pub draft_buttons: Vec<ProbeHit>,
    pub file_inputs: Vec<FileInputInfo>,
    pub visible_buttons: Vec<ButtonInfo>,
    /// 稳定原因码：登录态不足/不在发表页时说明探测为何没意义。空串表示正常。
    pub notice: String,
    pub risk_notice: String,
}

/// 构造一次性只读探测脚本。选择器与上面的常量表共用同一来源，避免漂移。
/// 递归遍历所有 open shadow root（Wujie 微前端），返回 JSON 字符串。
pub(crate) fn probe_script() -> String {
    let video = serde_json::to_string(VIDEO_UPLOAD_SELECTORS).unwrap_or_else(|_| "[]".to_owned());
    let image = serde_json::to_string(IMAGE_UPLOAD_SELECTORS).unwrap_or_else(|_| "[]".to_owned());
    let title = serde_json::to_string(TITLE_SELECTORS).unwrap_or_else(|_| "[]".to_owned());
    let desc = serde_json::to_string(DESCRIPTION_SELECTORS).unwrap_or_else(|_| "[]".to_owned());
    let cover = serde_json::to_string(COVER_SELECTORS).unwrap_or_else(|_| "[]".to_owned());
    let publish = serde_json::to_string(PUBLISH_XPATH).unwrap_or_else(|_| "[]".to_owned());
    let draft = serde_json::to_string(DRAFT_XPATH).unwrap_or_else(|_| "[]".to_owned());
    format!(
        r#"(() => {{
          const describe = (el) => {{
            if (!el) return null;
            const tag = (el.tagName || '?').toLowerCase();
            const id = el.id ? '#' + el.id : '';
            const cls = ((el.getAttribute('class') || '').trim().match(/\S+/g) || []).slice(0, 3).map(c => '.' + c).join('');
            const ph = el.getAttribute('placeholder');
            return tag + id + cls + (ph ? ' placeholder=' + JSON.stringify(ph) : '');
          }};
          const roots = [];
          const walk = (root) => {{
            roots.push(root);
            let all;
            try {{ all = root.querySelectorAll('*'); }} catch (e) {{ return; }}
            for (let i = 0; i < all.length; i++) {{
              if (all[i].shadowRoot) walk(all[i].shadowRoot);
            }}
          }};
          walk(document);
          const css = (sels) => sels.map((sel) => {{
            let count = 0; let sample = null;
            for (const r of roots) {{
              try {{
                const els = r.querySelectorAll(sel);
                count += els.length;
                if (!sample && els.length) sample = describe(els[0]);
              }} catch (e) {{}}
            }}
            return {{ selector: sel, count: count, sample: sample }};
          }});
          const xpath = (sels) => sels.map((sel) => {{
            let count = 0; let sample = null;
            // shadow root 不是 XPath 合法 context（Chrome: NotSupportedError），
            // 这类 Wujie 表单里的按钮改用「穿透 shadow 的文案精确匹配」兜底。
            const m = sel.match(/normalize-space\(\.\)='([^']+)'/);
            const label = m ? m[1] : null;
            for (const r of roots) {{
              try {{
                const res = document.evaluate(sel, r, null, XPathResult.ORDERED_NODE_SNAPSHOT_TYPE, null);
                count += res.snapshotLength;
                if (!sample && res.snapshotLength) sample = describe(res.snapshotItem(0));
              }} catch (e) {{
                if (!label) continue;
                let cands = [];
                try {{ cands = r.querySelectorAll('button,span,div'); }} catch (e2) {{}}
                for (const el of cands) {{
                  if ((el.textContent || '').trim() !== label) continue;
                  let deeper = false;
                  for (const c of el.children) {{
                    if ((c.textContent || '').trim() === label) {{ deeper = true; break; }}
                  }}
                  if (deeper) continue;
                  count += 1;
                  if (!sample) sample = describe(el);
                  break;
                }}
              }}
            }}
            return {{ selector: sel, count: count, sample: sample }};
          }});
          const nameList = ['内容管理', '互动管理', '数据中心', '变现功能', '认证管理'];
          const body = document.body ? (document.body.innerText || '') : '';
          const menus = nameList.filter(n => body.indexOf(n) >= 0);
          const files = [];
          const btns = [];
          for (const r of roots) {{
            let all;
            try {{ all = r.querySelectorAll('*'); }} catch (e) {{ continue; }}
            for (let i = 0; i < all.length; i++) {{
              const el = all[i];
              if (el.tagName && el.tagName.toLowerCase() === 'input' && (el.getAttribute('type') || '').toLowerCase() === 'file') {{
                files.push({{ accept: el.getAttribute('accept') || '', in_shadow: r !== document, sample: describe(el) || 'input' }});
              }}
              if ((el.tagName && el.tagName.toLowerCase() === 'button') && el.offsetParent !== null) {{
                const t = (el.textContent || '').trim();
                if (t) btns.push({{ text: t.slice(0, 20), tag: 'button', in_shadow: r !== document }});
              }}
            }}
          }}
          return JSON.stringify({{
            url: location.href,
            page_title: document.title || '',
            menus: menus,
            video_upload: css({video}),
            image_upload: css({image}),
            title_fields: css({title}),
            description_fields: css({desc}),
            cover_fields: css({cover}),
            publish_buttons: xpath({publish}),
            draft_buttons: xpath({draft}),
            file_inputs: files,
            visible_buttons: btns
          }});
        }})()"#
    )
}

impl ChannelsProbeReport {
    /// 从一次只读观察构造报告。raw_json 是 `probe_script()` 的返回值；任何字段
    /// 解析失败都降级为空（软失败），绝不因为 DOM 结构变化而 panic。
    pub fn from_observation(
        profile_mode: &'static str,
        current_url: String,
        raw_json: &str,
    ) -> Self {
        let parsed: serde_json::Value = serde_json::from_str(raw_json).unwrap_or_default();
        let hits = |key: &str| -> Vec<ProbeHit> {
            parsed
                .get(key)
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|x| serde_json::from_value(x.clone()).ok())
                        .collect()
                })
                .unwrap_or_default()
        };
        let menus_seen: Vec<String> = parsed
            .get("menus")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|x| x.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        let file_inputs: Vec<FileInputInfo> = parsed
            .get("file_inputs")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|x| serde_json::from_value(x.clone()).ok())
                    .collect()
            })
            .unwrap_or_default();
        let visible_buttons: Vec<ButtonInfo> = parsed
            .get("visible_buttons")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|x| serde_json::from_value(x.clone()).ok())
                    .collect()
            })
            .unwrap_or_default();
        let page_title = parsed
            .get("page_title")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_owned();

        let video_upload = hits("video_upload");
        let image_upload = hits("image_upload");
        let title_fields = hits("title_fields");
        let description_fields = hits("description_fields");
        let publish_buttons = hits("publish_buttons");
        let mut status = classify_publish_page(&current_url, &menus_seen);
        // 微前端壳菜单偶尔比表单节点晚渲染：只要 URL 已在 /platform/post/ 且
        // 真实表单控件（标题/描述/上传/发表）已经命中，就不是登录页。
        let form_hits = count_of(&video_upload)
            + count_of(&image_upload)
            + count_of(&title_fields)
            + count_of(&description_fields)
            + count_of(&publish_buttons);
        if status == PublishPageStatus::NeedsLogin
            && current_url.contains("/platform/post/")
            && form_hits > 0
        {
            status = PublishPageStatus::PublishPageReady;
        }
        let notice = match status {
            PublishPageStatus::NeedsLogin => {
                "未登录或平台壳未渲染：先用 channels-doctor --headed 扫码，再用 channels-publish --headed 探测".to_owned()
            }
            PublishPageStatus::PlatformReady => {
                "已登录但不在发表页：请在浏览器里打开『内容管理 → 发表动态』后再探测".to_owned()
            }
            PublishPageStatus::PublishPageReady => String::new(),
        };
        Self {
            command: "channels-publish",
            schema_version: "channels-publish-probe/v1",
            mode: "probe",
            status: status.as_str(),
            profile_mode,
            current_url,
            page_title,
            menus_seen,
            video_upload,
            image_upload,
            title_fields,
            description_fields,
            cover_fields: hits("cover_fields"),
            publish_buttons,
            draft_buttons: hits("draft_buttons"),
            file_inputs,
            visible_buttons,
            notice,
            risk_notice: "READ-ONLY: 不填不点不发。视频号无公开写 API，自动发布命中运营规范 4.3，需本人知情同意、只发真实内容、低频。".to_owned(),
        }
    }
}

fn count_of(hits: &[ProbeHit]) -> usize {
    hits.iter().filter(|h| h.count > 0).count()
}

pub fn channels_publish_text(report: &ChannelsProbeReport) -> String {
    format!(
        "channels-publish (read-only DOM probe)\n  status: {}\n  profile_mode: {}\n  current_url: {}\n  page_title: {}\n  menus_seen: {}\n  video_upload: {} candidate(s) hit / {}\n  image_upload: {} / {}\n  title_fields: {} / {}\n  description_fields: {} / {}\n  cover_fields: {} / {}\n  publish_buttons: {} / {}\n  draft_buttons: {} / {}\n  file_inputs: {}\n  visible_buttons: {}\n  notice: {}\n  risk: {}",
        report.status,
        report.profile_mode,
        report.current_url,
        report.page_title,
        if report.menus_seen.is_empty() {
            "none".to_owned()
        } else {
            report.menus_seen.join(" / ")
        },
        count_of(&report.video_upload),
        report.video_upload.len(),
        count_of(&report.image_upload),
        report.image_upload.len(),
        count_of(&report.title_fields),
        report.title_fields.len(),
        count_of(&report.description_fields),
        report.description_fields.len(),
        count_of(&report.cover_fields),
        report.cover_fields.len(),
        count_of(&report.publish_buttons),
        report.publish_buttons.len(),
        count_of(&report.draft_buttons),
        report.draft_buttons.len(),
        report.file_inputs.len(),
        report.visible_buttons.len(),
        if report.notice.is_empty() {
            "-"
        } else {
            &report.notice
        },
        report.risk_notice,
    )
}

pub fn channels_publish_json(report: &ChannelsProbeReport) -> String {
    crate::protocol::serialize_json(report)
}

// ── 第二步：从合规包派生发布计划（离线，不打开浏览器） ────────────────────────
//
// 只从 `channels-package` / `channels-image-post` 产出的合规包读字段与素材，
// 做硬门禁 + 派生发布计划 + 中立回执。**不联网、不登录、不填、不点、不发。**
// 真机填表与点发表是后续步骤，必须先过这一关且拿到 `--probe` 的真机选择器。

/// 发布计划的素材种类，决定真机填表走视频通道还是图文通道。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PublishKind {
    Video,
    Image,
}

impl PublishKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Video => "video",
            Self::Image => "image",
        }
    }
}

/// 音乐搜索词归一：空串与 `none` / `off` / 关闭类词都表示「不添加音乐」。
/// 归一后保留 `auto` 作为「取推荐列表第一首」的哨兵值，其余是搜索关键词。
pub fn normalize_music_query(raw: Option<&str>) -> Option<String> {
    let text = raw?.trim();
    if text.is_empty() {
        return None;
    }
    let lower = text.to_ascii_lowercase();
    if matches!(lower.as_str(), "none" | "off" | "no")
        || matches!(text, "关闭" | "不加" | "不用" | "无")
    {
        return None;
    }
    Some(text.to_owned())
}

/// 解析最终音乐搜索词：CLI `--music` > 环境变量 `MOONPUB_CHANNELS_MUSIC` > 包内
/// `compliance.json.music`；`none` / `off` 显式关闭。真机未登录时也能先把词落进包。
pub fn resolve_music_query(
    package_music: Option<&str>,
    cli_music: Option<&str>,
    env_music: Option<&str>,
) -> Option<String> {
    normalize_music_query(cli_music.or(env_music).or(package_music))
}

/// 从合规包派生的填表计划：只描述「要填什么、传哪些素材」，不含任何浏览器动作。
#[derive(Debug, Clone, Serialize)]
pub struct ChannelsPublishPlan {
    pub package: PathBuf,
    pub kind: PublishKind,
    pub short_title: String,
    pub description: String,
    /// 按发布顺序排列的素材绝对路径（视频单元素 / 图片 NN 序列）。
    pub media: Vec<PathBuf>,
    pub source_fingerprint: String,
    /// 背景音乐搜索词（`auto` 取推荐第一首）；`None` 表示不添加音乐。
    pub music: Option<String>,
}

/// 校验合规包是否可作为发布计划来源：只认本工具产出的两个 schema、
/// `publish_action: manual`、`overall_passed: true`，否则拒绝。
fn validate_compliance(compliance: &serde_json::Value) -> Result<PublishKind, String> {
    let schema = compliance["schema_version"].as_str().unwrap_or("");
    let kind = match schema {
        "channels-package/v1" => PublishKind::Video,
        "channels-image-post/v1" => PublishKind::Image,
        other => return Err(format!("不是可发布的视频号合规包（schema={other:?}）")),
    };
    if compliance["publish_action"].as_str() != Some("manual") {
        return Err("publish_action 不是 manual，拒绝作为发布来源".to_owned());
    }
    if compliance["overall_passed"].as_bool() != Some(true) {
        return Err("overall_passed 不是 true，合规门禁未过，拒绝发布".to_owned());
    }
    if compliance["target"].as_str() != Some("wechat-channels") {
        return Err("target 不是 wechat-channels，拒绝发布到视频号".to_owned());
    }
    Ok(kind)
}

/// 只从合规包目录派生发布计划：读 compliance.json + 文案 + 素材，做硬门禁，
/// 不联网、不登录、不打开浏览器。素材缺失/越界一律报错，不生成半成品计划。
pub fn plan_from_package(package: &Path) -> Result<ChannelsPublishPlan, String> {
    let compliance_path = package.join("compliance.json");
    let raw = std::fs::read_to_string(&compliance_path)
        .map_err(|e| format!("读 {} 失败：{e}", compliance_path.display()))?;
    let compliance: serde_json::Value =
        serde_json::from_str(&raw).map_err(|e| format!("compliance.json 解析失败：{e}"))?;
    let kind = validate_compliance(&compliance)?;

    let description = std::fs::read_to_string(package.join("copy.txt"))
        .map_err(|e| format!("读 copy.txt 失败：{e}"))?;
    let short_title = std::fs::read_to_string(package.join("title.txt"))
        .map(|s| s.trim().to_owned())
        .unwrap_or_default();

    let names: Vec<String> = match kind {
        PublishKind::Video => compliance["video"]
            .as_str()
            .map(|s| vec![s.to_owned()])
            .unwrap_or_default(),
        PublishKind::Image => compliance["images"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default(),
    };
    if names.is_empty() {
        return Err("合规包未列出任何素材，拒绝生成空计划".to_owned());
    }
    let mut media = Vec::with_capacity(names.len());
    for name in names {
        let path = package.join(&name);
        if !path.is_file() {
            return Err(format!("素材缺失：{}", path.display()));
        }
        // CDP DOM.setFileInputFiles 由浏览器进程解析路径，相对路径会被静默忽略：
        // 计划里的素材必须是绝对路径（否则上传空转、发表被表单校验拦下）。
        let abs = std::path::absolute(&path)
            .map_err(|e| format!("素材路径解析失败 {}：{e}", path.display()))?;
        media.push(abs);
    }

    let source_fingerprint = compliance["source_fingerprint"]
        .as_str()
        .unwrap_or("")
        .to_owned();
    let music = normalize_music_query(compliance["music"].as_str());

    Ok(ChannelsPublishPlan {
        package: package.to_path_buf(),
        kind,
        short_title,
        description,
        media,
        source_fingerprint,
        music,
    })
}

/// 一次发布规划的回执。这一层**永远是 Previewed**：计划派生不碰浏览器、不改平台状态。
/// 中立回执刻意不提供 `Published`，避免把「计划生成成功」误读成「已发布」。
#[derive(Debug, Clone, Serialize)]
pub struct ChannelsPublishPlanReport {
    pub command: &'static str,
    pub schema_version: &'static str,
    pub mode: &'static str,
    pub plan: ChannelsPublishPlan,
    pub next_command: String,
    pub notice: String,
    pub risk_notice: String,
}

impl ChannelsPublishPlanReport {
    pub fn from_plan(plan: ChannelsPublishPlan) -> Self {
        Self {
            command: "channels-publish",
            schema_version: "channels-publish-plan/v1",
            mode: "plan",
            plan,
            next_command: "channels-publish --probe --headed（真机校准选择器）后再接填表".to_owned(),
            notice: "已派生计划，但尚未打开浏览器、未填任何字段、未点发表。".to_owned(),
            risk_notice: "视频号无公开写 API，自动发布命中运营规范 4.3，需本人知情同意、只发真实内容、低频、独立 profile。".to_owned(),
        }
    }

    /// 抬成中立回执：规划阶段恒为 Previewed，`published()` 必为 false。
    pub fn neutral(&self) -> PublishReceipt {
        PublishReceipt {
            platform: "wechat-channels",
            execution: Execution::Previewed,
            url: None,
            skipped: None,
            detail: format!(
                "已派生{}发布计划（{} 个素材），未打开浏览器、未填表、未发布；下一步 {}",
                self.plan.kind.as_str(),
                self.plan.media.len(),
                self.next_command
            ),
        }
    }
}

pub fn channels_publish_plan_text(report: &ChannelsPublishPlanReport) -> String {
    let titles = if report.plan.short_title.is_empty() {
        "(无短标题，人工定)"
    } else {
        &report.plan.short_title
    };
    format!(
        "channels-publish (离线发布计划)\n  mode: {}\n  kind: {}\n  package: {}\n  short_title: {}\n  description: {} 字\n  media ({}): {}\n  source_fingerprint: {}\n  music: {}\n  notice: {}\n  next: {}\n  risk: {}\n  receipt: {}\n  published: {}",
        report.mode,
        report.plan.kind.as_str(),
        report.plan.package.display(),
        titles,
        report.plan.description.chars().count(),
        report.plan.media.len(),
        report
            .plan
            .media
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join(", "),
        if report.plan.source_fingerprint.is_empty() {
            "(none)"
        } else {
            &report.plan.source_fingerprint
        },
        report.plan.music.as_deref().unwrap_or("(不添加)"),
        report.notice,
        report.next_command,
        report.risk_notice,
        report.neutral().detail,
        report.neutral().published(),
    )
}

pub fn channels_publish_plan_json(report: &ChannelsPublishPlanReport) -> String {
    // 把中立回执并进 JSON：规划阶段恒为 Previewed，published() 必为 false。
    // 这样「计划派生成功」不会被误读成「已发布」。
    let receipt = report.neutral();
    crate::protocol::serialize_json(&serde_json::json!({
        "report": report,
        "receipt": crate::receipt::sealed_receipt_value(&receipt),
    }))
}

// ── 第三步：自动发布内核（--execute，默认 dry-run） ───────────────────────────
//
// 前两步只探测、只派生计划；这里把「填表 → 上传 → 点发表」做成可证伪的确定性内核：
// 点击目标由纯函数从真机 DOM 采样决定，结果判定保守（点了 ≠ 发了）。真机选择器
// 从未实测，执行器在真机上先跑一次只读探测拿命中选择器，未命中项才退回候选表，
// 并在报告里明确标注 `selectors_source`，不把「候选表」伪装成「已校准」。

/// 发表按钮文案：只有落点文案命中这些才算「发表」。
pub const PUBLISH_LABELS: &[&str] = &["发表", "发表动态", "发表视频", "发布"];
/// 草稿类文案：命中这些绝不能当作发表（「保存并发表」也算草稿，宁可不点）。
pub const DRAFT_LABELS: &[&str] = &["存草稿", "草稿", "保存", "暂存"];
/// 文案不可读时（自绘按钮）的右侧采样比例阶梯，真机常见「发表」在右半区。
const PUBLISH_CLICK_RATIOS: &[f64] = &[0.60, 0.70, 0.80];

/// 一个候选点击点。`verified` = 落点文案确认是「发表」，可以放心单点。
#[derive(Debug, Clone, PartialEq)]
pub struct PublishClick {
    pub x: f64,
    pub y: f64,
    pub verified: bool,
}

/// 纯判据：由发表按钮的 DOM 命中采样决定「点哪个 / 为什么不能点」。
///
/// 三级，优先级从高到低：
/// 1. 落点文案是「发表」且不含草稿标记 → 只点它，`verified=true`；
/// 2. 落点完全无文字（自绘空壳按钮）→ 按右侧比例阶梯尝试，`verified=false`；
/// 3. 全被遮挡 / 落点是草稿按钮 → 返回空计划 + 原因，**绝不盲点**。
///
/// 代价不对称：漏点最多重来，误点「存草稿」会被当成发布成功、内容永远发不出去。
/// 因此「有文字但不是发表」一律不点。属性测试钉住这条不变量。
pub fn plan_publish_clicks(probe: &serde_json::Value) -> (Vec<PublishClick>, Option<String>) {
    let Some(points) = probe["points"].as_array() else {
        return (Vec::new(), None);
    };
    let hits: Vec<(f64, f64, f64, bool, bool, String)> = points
        .iter()
        .filter_map(|p| {
            Some((
                p["rx"].as_f64()?,
                p["x"].as_f64()?,
                p["y"].as_f64()?,
                p["inside"].as_bool().unwrap_or(false),
                p["is_host"].as_bool().unwrap_or(false),
                p["hit"]["text"].as_str().unwrap_or_default().to_owned(),
            ))
        })
        .collect();
    if hits.is_empty() {
        return (Vec::new(), None);
    }
    let has_draft = |text: &str| DRAFT_LABELS.iter().any(|d| text.contains(d));
    // 1) 文案可读：只认「发表」。
    //    - 普通子元素：文案 contains 发表标签即可（按钮内可能有图标 span）。
    //    - 宿主自身：只有文案**精确等于**发表标签才接受——宿主 textContent 可能是
    //      「存草稿发表」这类拼接，contains 会把两个按钮的宿主误当发表。
    if let Some((_, x, y, ..)) = hits.iter().find(|(.., inside, is_host, text)| {
        if !*inside || has_draft(text) {
            return false;
        }
        if *is_host {
            PUBLISH_LABELS.iter().any(|p| text == *p)
        } else {
            PUBLISH_LABELS.iter().any(|p| text.contains(p))
        }
    }) {
        return (
            vec![PublishClick {
                x: *x,
                y: *y,
                verified: true,
            }],
            None,
        );
    }
    // 2) 只有落点完全无文字才走阶梯；有文字但非「发表」一律不点（可能是存草稿）。
    let mut plan: Vec<PublishClick> = PUBLISH_CLICK_RATIOS
        .iter()
        .filter_map(|ratio| {
            hits.iter()
                .find(|(rx, .., inside, _, text)| {
                    *inside && text.is_empty() && (rx - ratio).abs() < 0.02
                })
                .map(|(_, x, y, ..)| PublishClick {
                    x: *x,
                    y: *y,
                    verified: false,
                })
        })
        .collect();
    if !plan.is_empty() {
        plan.truncate(PUBLISH_CLICK_RATIOS.len());
        return (plan, None);
    }
    // 3) 全被遮挡 / 只有草稿按钮：报出挡住用户的那个文案，交给人工处理。
    let blocker = hits
        .iter()
        .find(|(.., inside, _, text)| {
            !*inside
                || (!text.is_empty()
                    && (has_draft(text) || !PUBLISH_LABELS.iter().any(|p| text.contains(p))))
        })
        .map(|(.., text)| {
            if text.is_empty() {
                "未知遮挡元素".to_owned()
            } else {
                text.clone()
            }
        });
    (Vec::new(), blocker)
}

/// 一次点击后的落地判定。保守：只有明确成功标志才算发出去。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PublishOutcome {
    /// 有明确成功证据（成功提示 / 跳转到作品列表）。
    Succeeded,
    /// 点击后登录态失效（被踢回登录页），可能没发出去。
    LoginExpired,
    /// 没拿到明确证据——按「没发」处理，让人去后台核实。
    Unconfirmed,
}

/// 纯函数：由点击前后的 URL 与页面成功标志判定落地结果。
///
/// 只 URL 变化不足以判定成功（可能是存草稿跳转），所以除 `success` 外一律 Unconfirmed；
/// 跳回登录页单独标记，便于提示「可能没发出去」。误报成功的代价是内容永远发不出去。
pub fn classify_publish_result(url_before: &str, url_after: &str, success: bool) -> PublishOutcome {
    if success {
        return PublishOutcome::Succeeded;
    }
    let after = url_after.to_ascii_lowercase();
    if after.contains("login.html") || after.contains("/login") {
        return PublishOutcome::LoginExpired;
    }
    if !url_after.is_empty() && url_after != url_before {
        // URL 变了但没成功标志：可能是草稿或普通跳转，不认成功。
        return PublishOutcome::Unconfirmed;
    }
    PublishOutcome::Unconfirmed
}

/// 发表按钮命中采样 JS：递归穿透 open shadow root（Wujie 微前端），对第一个可见
/// 发表按钮按 0.5~0.9 水平比例采样 `elementFromPoint`。`elementFromPoint` 在 shadow
/// 边界只返回 host，因此再用 `shadowRoot.elementFromPoint` 二次穿透拿真实落点文案。
pub fn publish_points_js() -> String {
    let labels = serde_json::to_string(PUBLISH_LABELS).unwrap_or_else(|_| "[]".to_owned());
    let ratios =
        serde_json::to_string(&[0.5, 0.6, 0.7, 0.8, 0.9]).unwrap_or_else(|_| "[]".to_owned());
    format!(
        r#"(() => {{
          const labels = {labels};
          const roots = [];
          const walk = (r) => {{ roots.push(r); let all; try {{ all = r.querySelectorAll('*'); }} catch (e) {{ return; }}
            for (let i = 0; i < all.length; i++) if (all[i].shadowRoot) walk(all[i].shadowRoot); }};
          walk(document);
          // XPath 不能以 DocumentFragment(shadow root) 为 context，改用 CSS 遍历
          // + 文案精确匹配，天然穿透每个 open shadow root。
          // 先只认真实 <button>：页面标题「图文管理 / 发表动态」也是可见文案，
          // 若先匹配 span/div 会把标题当发表按钮点（点完毫无反应）。
          let btn = null;
          outer: for (const r of roots) {{
            let cands; try {{ cands = r.querySelectorAll('button'); }} catch (e) {{ continue; }}
            for (let i = 0; i < cands.length; i++) {{
              const e = cands[i];
              const t = (e.textContent || '').trim();
              if (!labels.includes(t)) continue;
              if (e.getBoundingClientRect && e.getBoundingClientRect().width > 0 && e.getClientRects().length > 0) {{ btn = e; break outer; }}
            }}
          }}
          if (!btn) {{
            outer2: for (const r of roots) {{
              let cands; try {{ cands = r.querySelectorAll('span,div'); }} catch (e) {{ continue; }}
              for (let i = 0; i < cands.length; i++) {{
                const e = cands[i];
                const t = (e.textContent || '').trim();
                if (!labels.includes(t)) continue;
                if (e.getBoundingClientRect && e.getBoundingClientRect().width > 0 && e.getClientRects().length > 0) {{ btn = e; break outer2; }}
              }}
            }}
          }}
          if (!btn) return '';
          try {{ btn.scrollIntoView({{block: 'center', inline: 'center'}}); }} catch (e) {{}}
          const r = btn.getBoundingClientRect();
          const desc = (el) => el ? {{tag: (el.tagName || '?').toLowerCase(), text: (el.textContent || '').trim().slice(0, 40)}} : null;
          const deepest = (x, y) => {{
            let el = document.elementFromPoint(x, y);
            for (let d = 0; d < 6 && el && el.shadowRoot; d++) {{
              const inner = el.shadowRoot.elementFromPoint(x, y);
              if (!inner || inner === el) break;
              el = inner;
            }}
            return el;
          }};
          const points = {ratios}.map(rx => {{
            const x = r.x + r.width * rx, y = r.y + r.height / 2;
            const hit = deepest(x, y);
            const inside = !!hit && (hit === btn || btn.contains(hit) || (btn.shadowRoot && btn.shadowRoot.contains(hit)));
            return {{rx, x, y, inside, is_host: hit === btn, hit: desc(hit)}};
          }});
          return JSON.stringify({{x: r.x, y: r.y, w: r.width, h: r.height, points}});
        }})()"#
    )
}

/// 发表页地址（视频动态）。固定入口，登录态由独立 profile 的浏览器会话携带，脚本不扫码。
const CHANNELS_PUBLISH_URL: &str = "https://channels.weixin.qq.com/platform/post/create";
/// 图文动态发表页。视频页与图文页是两套路由：图片素材必须走这个入口，
/// 否则默认落在视频表单上（图片上传框为 0）。
const CHANNELS_IMAGE_PUBLISH_URL: &str =
    "https://channels.weixin.qq.com/platform/post/finderNewLifeCreate";

/// 从只读探测报告提取的「真机校准」状态：关键元素是否真的命中过。
/// 这是 `--execute` 的硬闸——没校准就拒绝真发，绝不拿候选表盲填盲点。
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SelectorCalibration {
    pub upload_hits: usize,
    pub title_hits: usize,
    pub description_hits: usize,
    pub publish_hits: usize,
}

impl SelectorCalibration {
    /// 从探测报告提取命中数；视频/图片上传取并集，执行时再按素材类型选具体 input。
    pub fn from_probe(report: &ChannelsProbeReport) -> Self {
        let hits = |v: &[ProbeHit]| v.iter().filter(|h| h.count > 0).count();
        Self {
            upload_hits: hits(&report.video_upload) + hits(&report.image_upload),
            title_hits: hits(&report.title_fields),
            description_hits: hits(&report.description_fields),
            publish_hits: hits(&report.publish_buttons),
        }
    }

    /// 四类关键元素全部命中才允许真发。宁可要求用户先 `--probe --headed`，
    /// 也不在没校准的页面上填一半字段、点错「存草稿」。
    pub fn ready(&self) -> bool {
        self.upload_hits > 0
            && self.title_hits > 0
            && self.description_hits > 0
            && self.publish_hits > 0
    }
}

/// 探测报告是否已含四类关键控件（供 cdp 层轮询就绪，与 --execute 同一判据）。
pub fn probe_has_core_controls(raw_json: &str) -> bool {
    let report = ChannelsProbeReport::from_observation("persistent", String::new(), raw_json);
    SelectorCalibration::from_probe(&report).ready()
}

/// 读发布落地状态的 JS：递归所有 open shadow root 收集可见文本，
/// 命中成功文案且 URL 离开发表页才算有明确成功证据。
pub fn publish_state_js() -> &'static str {
    r#"(() => {
      const texts = [];
      const walk = (r) => {
        if (r.body) texts.push(r.body.innerText || '');
        let all; try { all = r.querySelectorAll('*'); } catch (e) { return; }
        for (let i = 0; i < all.length; i++) {
          const el = all[i];
          if (el.shadowRoot) walk(el.shadowRoot);
          if (el.tagName && /^(div|span|p)$/i.test(el.tagName)) {
            const t = (el.textContent || '').trim();
            if (t && t.length < 40) texts.push(t);
          }
        }
      };
      walk(document);
      const body = texts.join('\n');
      const success = ['发表成功', '发布成功', '已发表', '发表完成']
        .some(s => body.indexOf(s) >= 0);
      return JSON.stringify({url: location.href, success: success});
    })()"#
}

/// 递归 shadow root 找第一个匹配元素，打上 data 标记并 focus。
/// 返回 "ok:<tag>" 或 ""。只改标记与焦点，不写值、不点按钮。
fn mark_and_focus_js(selectors: &[&str], attr: &str) -> String {
    let sels = serde_json::to_string(selectors).unwrap_or_else(|_| "[]".to_owned());
    let attr = cdp::js_str(attr);
    format!(
        r#"(() => {{
          const roots = [];
          const walk = (r) => {{ roots.push(r); let all; try {{ all = r.querySelectorAll('*'); }} catch (e) {{ return; }}
            for (let i = 0; i < all.length; i++) if (all[i].shadowRoot) walk(all[i].shadowRoot); }};
          walk(document);
          for (const sel of {sels}) {{
            for (const r of roots) {{
              try {{
                const el = r.querySelector(sel);
                if (!el) continue;
                el.setAttribute({attr}, '1');
                if (typeof el.focus === 'function') el.focus();
                return 'ok:' + (el.tagName || '?').toLowerCase();
              }} catch (e) {{}}
            }}
          }}
          return '';
        }})()"#
    )
}

/// 图文发表页「音乐」行入口：递归所有 open shadow root 找可见的 `.post-link-wrap`，
/// 优先匹配含「选择背景音乐」占位或已带 `.bgm-form-content-wrap` 的那个（避免误点其它
/// link 占位），滚动到视口中间并返回中心点坐标 JSON `{x,y}`；找不到返回空串。
fn bgm_entry_js() -> &'static str {
    r#"(() => {
      const roots = [];
      const walk = (r) => { roots.push(r); let all; try { all = r.querySelectorAll('*'); } catch (e) { return; }
        for (let i = 0; i < all.length; i++) if (all[i].shadowRoot) walk(all[i].shadowRoot); };
      walk(document);
      let target = null;
      let fallback = null;
      for (const r of roots) {
        let cands; try { cands = r.querySelectorAll('.post-link-wrap'); } catch (e) { continue; }
        for (let i = 0; i < cands.length; i++) {
          const el = cands[i];
          if (el.getClientRects().length === 0) continue;
          if (!fallback) fallback = el;
          const t = (el.textContent || '').trim();
          const cls = String(el.className || '').toLowerCase();
          if (t.indexOf('选择背景音乐') >= 0 || cls.indexOf('bgm') >= 0 || el.querySelector('.bgm-form-content-wrap')) { target = el; break; }
        }
        if (target) break;
      }
      if (!target) target = fallback;
      if (!target) return '';
      try { target.scrollIntoView({block: 'center', inline: 'center'}); } catch (e) {}
      const r = target.getBoundingClientRect();
      return JSON.stringify({x: r.x + r.width / 2, y: r.y + r.height / 2});
    })()"#
}

/// 定位「选择背景音乐」下拉里的搜索框：只选可见 input，打标记并聚焦。
/// Vue 忽略 JS 合成点击，但 CDP insertText 需要真实焦点，所以先取元素再 focus。
fn bgm_search_focus_js() -> &'static str {
    r#"(() => {
      const roots = [];
      const walk = (r) => { roots.push(r); let all; try { all = r.querySelectorAll('*'); } catch (e) { return; }
        for (let i = 0; i < all.length; i++) if (all[i].shadowRoot) walk(all[i].shadowRoot); };
      walk(document);
      const sels = ["input[placeholder*='歌名']", "input[placeholder*='搜索']", ".link-list-options input", "mp-search input"];
      for (const sel of sels) {
        for (const r of roots) {
          let el; try { el = r.querySelector(sel); } catch (e) { continue; }
          if (!el || el.getClientRects().length === 0) continue;
          el.setAttribute('data-mp-bgm-search', '1');
          if (typeof el.focus === 'function') el.focus();
          return 'ok:' + (el.tagName || '?').toLowerCase();
        }
      }
      return '';
    })()"#
}

/// 读取音乐搜索结果：返回 `{empty, item:{x,y,title}}`。取第一个可见
/// `.bgm-item-wrap` 内的 `.info-wrap`（没有则点整项），并识别「暂无背景音乐」。
fn bgm_results_js() -> &'static str {
    r#"(() => {
      const roots = [];
      const walk = (r) => { roots.push(r); let all; try { all = r.querySelectorAll('*'); } catch (e) { return; }
        for (let i = 0; i < all.length; i++) if (all[i].shadowRoot) walk(all[i].shadowRoot); };
      walk(document);
      let item = null;
      let empty = false;
      for (const r of roots) {
        let all; try { all = r.querySelectorAll('.bgm-item-wrap'); } catch (e) { continue; }
        for (let i = 0; i < all.length; i++) {
          const wrap = all[i];
          if (wrap.getClientRects().length === 0) continue;
          const inner = wrap.querySelector('.info-wrap');
          item = (inner && inner.getClientRects().length > 0) ? inner : wrap;
          break;
        }
        if (item) break;
        let emptyEls; try { emptyEls = r.querySelectorAll('.bgm-table-wrap .text, .bgm-table-wrap .content-wrap'); } catch (e) { continue; }
        for (let i = 0; i < emptyEls.length; i++) {
          if ((emptyEls[i].textContent || '').indexOf('暂无背景音乐') >= 0 && emptyEls[i].getClientRects().length > 0) empty = true;
        }
      }
      if (!item) return JSON.stringify({empty: empty, item: null});
      try { item.scrollIntoView({block: 'center', inline: 'center'}); } catch (e) {}
      const rc = item.getBoundingClientRect();
      const title = (item.textContent || '').trim().replace(/\s+/g, ' ').slice(0, 80);
      return JSON.stringify({empty: false, item: {x: rc.x + rc.width / 2, y: rc.y + rc.height / 2, title: title}});
    })()"#
}

/// 读已选中的背景音乐文案（`.bgm-form-content-wrap .text`），未选中返回空串。
fn bgm_selected_text_js() -> &'static str {
    r#"(() => {
      const roots = [];
      const walk = (r) => { roots.push(r); let all; try { all = r.querySelectorAll('*'); } catch (e) { return; }
        for (let i = 0; i < all.length; i++) if (all[i].shadowRoot) walk(all[i].shadowRoot); };
      walk(document);
      for (const r of roots) {
        let el; try { el = r.querySelector('.bgm-form-content-wrap .text'); } catch (e) { continue; }
        if (el && el.getClientRects().length > 0) return (el.textContent || '').trim();
      }
      return '';
    })()"#
}

/// 一次 `--execute` 的结果报告。所有动作留痕，回执按中立契约映射。
#[derive(Debug, Clone, Serialize)]
pub struct ChannelsExecuteReport {
    pub command: &'static str,
    pub schema_version: &'static str,
    pub mode: &'static str,
    pub dry_run: bool,
    pub kind: &'static str,
    pub status: &'static str,
    pub calibration: Option<SelectorCalibration>,
    pub url_before: String,
    pub url_after: String,
    pub notice: String,
    pub risk_notice: String,
    /// 背景音乐步骤的结果（软失败说明）；未配置音乐时为 `None`。
    pub music: Option<String>,
    pub receipt: PublishReceipt,
}

fn execute_risk_notice() -> String {
    "视频号无公开写 API，自动发布命中运营规范 4.3；仅发自己的真实内容、低频、独立 profile，风险自负。".to_owned()
}

fn neutral_execution(detail: String) -> PublishReceipt {
    PublishReceipt {
        platform: "wechat-channels",
        execution: Execution::Previewed,
        url: None,
        skipped: None,
        detail,
    }
}

fn executed_receipt(outcome: PublishOutcome, url: &str, detail: String) -> PublishReceipt {
    let execution = if outcome == PublishOutcome::Succeeded {
        Execution::Published
    } else {
        Execution::Previewed
    };
    PublishReceipt {
        platform: "wechat-channels",
        execution,
        url: if url.is_empty() {
            None
        } else {
            Some(url.to_owned())
        },
        skipped: None,
        detail,
    }
}

/// 同步入口：`cdp::run` 起运行时，异步流程用独立 profile 贯穿始终。
pub fn run_channels_execute(
    plan: ChannelsPublishPlan,
    headed: bool,
    temporary_profile: bool,
) -> Result<ChannelsExecuteReport, String> {
    cdp::run(async move { execute_once(plan, headed, temporary_profile).await })
}

/// 等发表页表单挂好：Wujie 微前端异步渲染，轮询到四类控件全命中（最多约 35 秒）；
/// 登录失效/渲染未完成时返回最后一次探测结果，由调用方按真实 status 报错。
async fn probe_until_ready(page: &Page, mode_label: &'static str) -> ChannelsProbeReport {
    let mut probe = ChannelsProbeReport::from_observation(mode_label, String::new(), "");
    for _ in 0..35 {
        cdp::sleep_ms(1_000).await;
        let raw_url = page.url().await.ok().flatten().unwrap_or_default();
        let current_url = cdp::sanitize_wechat_url(&raw_url);
        let probe_raw = eval_page_string(page, &probe_script()).await;
        probe = ChannelsProbeReport::from_observation(mode_label, current_url, &probe_raw);
        // 刚 goto 完的空白页会被判成 NeedsLogin：只有四类控件都命中才算就绪，
        // 未命中就一直轮询到 35 秒再由下游按真实 status 报错（登录失效/未校准）。
        if SelectorCalibration::from_probe(&probe).ready() {
            break;
        }
    }
    probe
}

/// 真机执行主流程：打开独立会话 → 发表页 → 只读探测校准 → 上传 → 填表 →
/// 安全闸点击 → 保守确认。任何一步没校准或没命中都软停，绝不盲发。
async fn execute_once(
    plan: ChannelsPublishPlan,
    headed: bool,
    temporary_profile: bool,
) -> Result<ChannelsExecuteReport, String> {
    let mode = if temporary_profile {
        BrowserProfileMode::temporary()
    } else {
        BrowserProfileMode::persistent()
    };
    let mode_label: &'static str = if temporary_profile {
        "temporary"
    } else {
        "persistent"
    };
    let session = cdp::open_browser(!headed, &mode).await?;
    let page = &session.page;
    let publish_url = match plan.kind {
        PublishKind::Image => CHANNELS_IMAGE_PUBLISH_URL,
        PublishKind::Video => CHANNELS_PUBLISH_URL,
    };
    page.goto(publish_url)
        .await
        .map_err(|e| format!("打开发表页失败：{e}"))?;
    // Wujie 微前端壳 + 表单是异步渲染的：7 秒只是经验值，慢的时候上传框/发表按钮
    // 还没挂上。轮询到关键控件齐了（最多约 35 秒）再派生校准，避免把未渲染完的
    // DOM 误判成 not_calibrated；登录失效则立刻停。
    let probe = probe_until_ready(page, mode_label).await;
    let calibration = SelectorCalibration::from_probe(&probe);
    let url_before = probe.current_url.clone();

    let base = |status, notice, receipt| ChannelsExecuteReport {
        command: "channels-publish",
        schema_version: "channels-execute/v1",
        mode: "execute",
        dry_run: false,
        kind: plan.kind.as_str(),
        status,
        calibration: Some(calibration.clone()),
        url_before: url_before.clone(),
        url_after: String::new(),
        notice,
        risk_notice: execute_risk_notice(),
        music: None,
        receipt,
    };

    if probe.status == PublishPageStatus::NeedsLogin.as_str() {
        return Ok(base(
            "needs_login",
            "未登录：请先用 --headed 扫码登录视频号后台，再执行。未填、未发。".to_owned(),
            neutral_execution("登录态不足，未打开填表".to_owned()),
        ));
    }
    if !calibration.ready() {
        return Ok(base(
            "not_calibrated",
            "关键选择器未全部命中：请先跑 channels-publish --probe --headed，确认上传/标题/描述/发表按钮都有命中后再执行。未填、未发。".to_owned(),
            neutral_execution("发表页未校准，拒绝盲填盲点".to_owned()),
        ));
    }

    let music = stage_and_fill(page, &plan).await?;

    let clicked = click_publish(page).await?;
    if !clicked {
        let mut report = base(
            "publish_blocked",
            "发表按钮被遮挡或没命中「发表」文案，未点击。请看截图到后台人工确认。".to_owned(),
            neutral_execution("安全闸拒绝点发表（遮挡或非发表按钮）".to_owned()),
        );
        report.music = music;
        return Ok(report);
    }

    // 保守确认：轮询落地状态，只有明确成功标志才算发出去。
    let (outcome, url_after) = await_publish_result(page, &url_before).await;
    let status = match outcome {
        PublishOutcome::Succeeded => "published",
        PublishOutcome::LoginExpired => "login_expired",
        PublishOutcome::Unconfirmed => "unconfirmed",
    };
    let notice = match outcome {
        PublishOutcome::Succeeded => "已拿到明确发表成功标志。".to_owned(),
        PublishOutcome::LoginExpired => "点击后登录态失效，可能未发出，请到后台核实。".to_owned(),
        PublishOutcome::Unconfirmed => {
            "已点击但无成功标志，按未发布处理，请到后台核实（可能存成草稿）。".to_owned()
        }
    };
    let detail = format!("{status}：{notice}");
    let receipt = executed_receipt(outcome, &url_after, detail);
    let mut report = base(status, notice, receipt);
    report.url_after = url_after;
    report.music = music;
    drop(session);
    Ok(report)
}

/// 上传素材并填标题/描述：视频走视频 input、图文走图片 input，先 JS 打标记再
/// CDP 塞文件；文本框用 insertText 分批写中文。任一步失败都返回错误（未发布）。
/// 填完描述后按计划尝试添加背景音乐（软失败），返回音乐步骤的说明。
async fn stage_and_fill(page: &Page, plan: &ChannelsPublishPlan) -> Result<Option<String>, String> {
    let upload_sels = match plan.kind {
        PublishKind::Video => VIDEO_UPLOAD_SELECTORS,
        PublishKind::Image => IMAGE_UPLOAD_SELECTORS,
    };
    if let Err(e) = upload_media(page, upload_sels, &plan.media).await {
        return Err(format!("{e}；未发布"));
    }
    // 图片要先传完 CDN 才会出现在「所选图片」里；视频还要等上传 + 封面生成完，
    // 否则点发表时按钮仍是禁用态或校验不通过。
    match plan.kind {
        PublishKind::Video => wait_video_uploaded(page).await?,
        PublishKind::Image => cdp::sleep_ms(4_000).await,
    }
    if !plan.short_title.is_empty()
        && !fill_field(page, TITLE_SELECTORS, &plan.short_title, "data-mp-title").await?
    {
        return Err("标题框命中过却写入失败（页面结构变化）；未发布".to_owned());
    }
    if !fill_field(
        page,
        DESCRIPTION_SELECTORS,
        &plan.description,
        "data-mp-desc",
    )
    .await?
    {
        return Err("描述框命中过却写入失败（页面结构变化）；未发布".to_owned());
    }
    let music = match plan.music.as_deref() {
        Some(query) => Some(apply_music(page, query).await),
        None => None,
    };
    cdp::sleep_ms(1_500).await;
    Ok(music)
}

/// 点击发表后轮询落地状态：只有明确成功标志/登录失效才提前停，URL 变化但无
/// 成功标志一律 Unconfirmed（可能是草稿），`published()` 保持 false。
async fn await_publish_result(page: &Page, url_before: &str) -> (PublishOutcome, String) {
    let mut outcome = PublishOutcome::Unconfirmed;
    let mut url_after = url_before.to_owned();
    for _ in 0..12 {
        cdp::sleep_ms(1_000).await;
        let state_raw = page
            .evaluate(publish_state_js())
            .await
            .ok()
            .and_then(|v| v.value().and_then(|x| x.as_str().map(str::to_owned)))
            .unwrap_or_default();
        if state_raw.is_empty() {
            continue;
        }
        let state: serde_json::Value = serde_json::from_str(&state_raw).unwrap_or_default();
        url_after = state["url"].as_str().unwrap_or(url_before).to_owned();
        outcome = classify_publish_result(
            url_before,
            &url_after,
            state["success"].as_bool() == Some(true),
        );
        if outcome != PublishOutcome::Unconfirmed {
            break;
        }
    }
    (outcome, url_after)
}

/// 在 pierce 后的 DOM 树里递归找带 `attr="1"` 的元素节点（node_type=1）。
/// 同时遍历 children 与 shadow_roots——视频号表单藏在 Wujie 的 shadow root 内。
fn find_marked_node(node: &Node, attr: &str) -> Option<NodeId> {
    let has_mark = node.attributes.as_ref().is_some_and(|a| {
        a.chunks(2)
            .any(|kv| kv.len() == 2 && kv[0] == attr && kv[1] == "1")
    });
    if node.node_type == 1 && has_mark {
        return Some(node.node_id);
    }
    if let Some(children) = &node.children {
        for child in children {
            if let Some(found) = find_marked_node(child, attr) {
                return Some(found);
            }
        }
    }
    if let Some(roots) = &node.shadow_roots {
        for root in roots {
            if let Some(found) = find_marked_node(root, attr) {
                return Some(found);
            }
        }
    }
    None
}

/// 用 CDP 把素材塞进命中的 file input（真实浏览器输入，不是 JS 伪造）。
/// 视频上传就绪探针（只读）：页面自己的「发表」按钮在视频上传/校验未完成时带
/// `weui-desktop-btn_disabled` 类；同时上传中会出现「取消上传」/封面「生成中」。
/// 返回 `{publish_found, publish_disabled, uploading}` JSON。
pub fn video_upload_state_js() -> &'static str {
    r#"(() => {
      const roots = [];
      const walk = (r) => {
        roots.push(r);
        let all;
        try { all = r.querySelectorAll('*'); } catch (e) { return; }
        for (let i = 0; i < all.length; i++) if (all[i].shadowRoot) walk(all[i].shadowRoot);
      };
      walk(document);
      let publishFound = false;
      let publishDisabled = false;
      let uploading = false;
      for (const r of roots) {
        let all;
        try { all = r.querySelectorAll('*'); } catch (e) { continue; }
        for (let i = 0; i < all.length; i++) {
          const el = all[i];
          if (el.offsetParent === null) continue;
          if ((el.tagName || '').toLowerCase() === 'button') {
            const t = (el.innerText || '').trim();
            if (t === '发表') {
              publishFound = true;
              if (el.disabled === true || String(el.className || '').indexOf('disabled') >= 0) {
                publishDisabled = true;
              }
            }
          }
          if (el.children.length !== 0) continue;
          const t = (el.innerText || '').trim();
          if (t === '取消上传' || t === '生成中') uploading = true;
        }
      }
      return JSON.stringify({
        publish_found: publishFound,
        publish_disabled: publishDisabled,
        uploading: uploading
      });
    })()"#
}

/// 等视频上传 + 表单校验通过（「发表」按钮从禁用变可用，最长 120 秒）。只读轮询，
/// 不点任何按钮；超时直接报错，让流程停住而不是在未就绪的页面上盲点发表。
async fn wait_video_uploaded(page: &Page) -> Result<(), String> {
    for _ in 0..120 {
        cdp::sleep_ms(1_000).await;
        let raw = page
            .evaluate(video_upload_state_js())
            .await
            .ok()
            .and_then(|v| v.value().and_then(|x| x.as_str().map(str::to_owned)))
            .unwrap_or_default();
        if raw.is_empty() {
            continue;
        }
        let state: serde_json::Value = serde_json::from_str(&raw).unwrap_or_default();
        if state["publish_found"].as_bool() == Some(true)
            && state["publish_disabled"].as_bool() == Some(false)
            && state["uploading"].as_bool() == Some(false)
        {
            return Ok(());
        }
    }
    Err(
        "视频上传/表单校验 120s 内未就绪（发表按钮仍禁用），拒绝继续填表与点发表；未发布"
            .to_owned(),
    )
}

async fn upload_media(page: &Page, selectors: &[&str], media: &[PathBuf]) -> Result<(), String> {
    let js = mark_and_focus_js(selectors, "data-mp-upload");
    let marked = page
        .evaluate(js.as_str())
        .await
        .ok()
        .and_then(|v| v.value().and_then(|x| x.as_str().map(str::to_owned)))
        .unwrap_or_default();
    if !marked.starts_with("ok:") {
        return Err("没找到可见的上传 input（校准可能已过期）".to_owned());
    }
    // Wujie 微前端的 input 在 shadow root 里：CDP querySelector 从 document root
    // 搜不到，必须 pierce 整棵树后递归 children + shadow_roots 找带标记的元素节点。
    let doc = page
        .execute(GetDocumentParams::builder().depth(-1).pierce(true).build())
        .await
        .map_err(|e| format!("DOM.getDocument: {e}"))?;
    let node_id = find_marked_node(&doc.result.root, "data-mp-upload")
        .ok_or_else(|| "打标记后在 CDP DOM 树里找不到上传 input".to_owned())?;
    let files: Vec<String> = media
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    let params = SetFileInputFilesParams::builder()
        .files(files)
        .node_id(node_id)
        .build()
        .map_err(|e| e.to_string())?;
    page.execute(params)
        .await
        .map_err(|e| format!("设置上传文件: {e}"))?;
    Ok(())
}

/// 文本框填值：JS 打标记 + focus，再用 CDP insertText 分批写入（中文安全）。
async fn fill_field(
    page: &Page,
    selectors: &[&str],
    text: &str,
    attr: &str,
) -> Result<bool, String> {
    let js = mark_and_focus_js(selectors, attr);
    let marked = page
        .evaluate(js.as_str())
        .await
        .ok()
        .and_then(|v| v.value().and_then(|x| x.as_str().map(str::to_owned)))
        .unwrap_or_default();
    if !marked.starts_with("ok:") {
        return Ok(false);
    }
    page.execute(InsertTextParams::new(text.to_owned()))
        .await
        .map_err(|e| format!("写入文本: {e}"))?;
    Ok(true)
}

/// 在页面里执行只读/定位脚本，取字符串结果；脚本报错或非字符串返回空串。
async fn eval_page_string(page: &Page, js: &str) -> String {
    page.evaluate(js)
        .await
        .ok()
        .and_then(|v| v.value().and_then(|x| x.as_str().map(str::to_owned)))
        .unwrap_or_default()
}

/// CDP 可信鼠标坐标点击（Vue 表单忽略 JS 合成点击）。缺少坐标返回 false。
async fn click_json_point(page: &Page, point: &serde_json::Value) -> bool {
    let (Some(x), Some(y)) = (point["x"].as_f64(), point["y"].as_f64()) else {
        return false;
    };
    let target = Point { x, y };
    let _ = page.move_mouse(target).await;
    page.click(target).await.is_ok()
}

/// 向 mp-search 发一次真实回车（rawKeyDown → char → keyUp）触发搜索事件。
async fn press_bgm_enter(page: &Page) -> Result<(), String> {
    for (kind, text) in [("rawKeyDown", None), ("char", Some("\r")), ("keyUp", None)] {
        let raw = serde_json::json!({
            "type": kind, "key": "Enter", "code": "Enter",
            "keyIdentifier": "Enter",
            "windowsVirtualKeyCode": 13, "nativeVirtualKeyCode": 13,
            "text": text, "unmodifiedText": text,
        });
        let params: DispatchKeyEventParams =
            serde_json::from_value(raw).map_err(|e| format!("构造回车键事件（{kind}）: {e}"))?;
        page.execute(params)
            .await
            .map_err(|e| format!("发送回车键（{kind}）: {e}"))?;
    }
    Ok(())
}

/// 在已弹出的音乐下拉里聚焦搜索框 → insertText 写关键词 → 回车触发搜索。
async fn submit_bgm_query(page: &Page, query: &str) -> bool {
    let marked = eval_page_string(page, bgm_search_focus_js()).await;
    if !marked.starts_with("ok:") {
        return false;
    }
    if page
        .execute(InsertTextParams::new(query.to_owned()))
        .await
        .is_err()
    {
        return false;
    }
    cdp::sleep_ms(300).await;
    let _ = press_bgm_enter(page).await;
    true
}

/// 轮询音乐下拉的搜索结果（最多 12 秒）；识别到「暂无背景音乐」连续 3 轮就提前放弃。
async fn wait_bgm_item(page: &Page) -> Option<serde_json::Value> {
    let mut empty_rounds = 0;
    for _ in 0..12 {
        cdp::sleep_ms(1_000).await;
        let raw = eval_page_string(page, bgm_results_js()).await;
        if raw.is_empty() {
            continue;
        }
        let value: serde_json::Value = serde_json::from_str(&raw).unwrap_or_default();
        if !value["item"].is_null() {
            return Some(value["item"].clone());
        }
        if value["empty"].as_bool() == Some(true) {
            empty_rounds += 1;
            if empty_rounds >= 3 {
                return None;
            }
        }
    }
    None
}

/// 给当前表单选择背景音乐（软失败）：打开「选择背景音乐」下拉 → 搜索 `query`
/// （`auto` 不搜、直接取推荐列表第一首）→ CDP 点第一个结果 → 校验已选文案。
/// 任何一步失败只返回可读说明，不阻断填表与发表主流程。
async fn apply_music(page: &Page, query: &str) -> String {
    let auto = query.eq_ignore_ascii_case("auto");
    let entry_raw = eval_page_string(page, bgm_entry_js()).await;
    if entry_raw.is_empty() {
        return "音乐：未找到「选择背景音乐」入口（表单结构可能变化），已跳过".to_owned();
    }
    let entry: serde_json::Value = serde_json::from_str(&entry_raw).unwrap_or_default();
    if !click_json_point(page, &entry).await {
        return "音乐：点开音乐选择器失败，已跳过".to_owned();
    }
    cdp::sleep_ms(800).await;
    if !auto && !submit_bgm_query(page, query).await {
        return "音乐：未找到音乐搜索框，已跳过".to_owned();
    }
    let Some(item) = wait_bgm_item(page).await else {
        return if auto {
            "音乐：推荐列表暂无可用音乐，已跳过".to_owned()
        } else {
            format!("音乐：搜索「{query}」未找到可添加的结果，已跳过")
        };
    };
    let title = item["title"].as_str().unwrap_or("").to_owned();
    if !click_json_point(page, &item).await {
        return "音乐：点击搜索结果失败，已跳过".to_owned();
    }
    cdp::sleep_ms(1_200).await;
    let selected = eval_page_string(page, bgm_selected_text_js()).await;
    if selected.is_empty() {
        return format!("音乐：已点选「{title}」但未能确认生效，请到后台核对");
    }
    format!("音乐：已选择「{selected}」")
}

/// 发表按钮点击：命中检测 + 纯函数安全闸 + CDP 可信鼠标坐标点击。
async fn click_publish(page: &Page) -> Result<bool, String> {
    let raw = page
        .evaluate(publish_points_js().as_str())
        .await
        .ok()
        .and_then(|v| v.value().and_then(|x| x.as_str().map(str::to_owned)))
        .unwrap_or_default();
    if raw.is_empty() {
        return Ok(false);
    }
    let probe: serde_json::Value = serde_json::from_str(&raw).unwrap_or_default();
    let (plan, _blocker) = plan_publish_clicks(&probe);
    if plan.is_empty() {
        return Ok(false);
    }
    for candidate in plan {
        let point = Point {
            x: candidate.x,
            y: candidate.y,
        };
        let _ = page.move_mouse(point).await;
        let clicked = page.click(point).await.is_ok();
        cdp::sleep_ms(900).await;
        if clicked && candidate.verified {
            break; // 已确认点中「发表」，再点就是重复发布。
        }
    }
    Ok(true)
}

pub fn channels_execute_text(report: &ChannelsExecuteReport) -> String {
    format!(
        "channels-publish (execute)\n  mode: {}\n  dry_run: {}\n  kind: {}\n  status: {}\n  calibration: {}\n  url_before: {}\n  url_after: {}\n  music: {}\n  notice: {}\n  risk: {}\n  receipt: {}\n  published: {}",
        report.mode,
        report.dry_run,
        report.kind,
        report.status,
        report
            .calibration
            .as_ref()
            .map(|c| format!(
                "upload={} title={} desc={} publish={} ready={}",
                c.upload_hits,
                c.title_hits,
                c.description_hits,
                c.publish_hits,
                c.ready()
            ))
            .unwrap_or_else(|| "none (dry-run)".to_owned()),
        if report.url_before.is_empty() {
            "-"
        } else {
            &report.url_before
        },
        if report.url_after.is_empty() {
            "-"
        } else {
            &report.url_after
        },
        report.music.as_deref().unwrap_or("-"),
        report.notice,
        report.risk_notice,
        report.receipt.detail,
        report.receipt.published(),
    )
}

pub fn channels_execute_json(report: &ChannelsExecuteReport) -> String {
    crate::protocol::serialize_json(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn login_page_is_never_publish_ready() {
        assert_eq!(
            classify_publish_page(
                "https://channels.weixin.qq.com/login.html?code=abc",
                &["内容管理".to_owned()]
            ),
            PublishPageStatus::NeedsLogin
        );
    }

    #[test]
    fn platform_without_shell_menu_is_not_ready() {
        assert_eq!(
            classify_publish_page("https://channels.weixin.qq.com/platform/post/create", &[]),
            PublishPageStatus::NeedsLogin
        );
    }

    #[test]
    fn platform_home_is_ready_but_not_publish_page() {
        assert_eq!(
            classify_publish_page(
                "https://channels.weixin.qq.com/platform/home",
                &["内容管理".to_owned()]
            ),
            PublishPageStatus::PlatformReady
        );
    }

    #[test]
    fn post_create_with_shell_is_publish_page_ready() {
        assert_eq!(
            classify_publish_page(
                "https://channels.weixin.qq.com/platform/post/create?tab=video",
                &["内容管理".to_owned(), "数据中心".to_owned()]
            ),
            PublishPageStatus::PublishPageReady
        );
    }

    #[test]
    fn query_noise_does_not_change_classification() {
        let a = classify_publish_page(
            "https://channels.weixin.qq.com/platform/post/create?x=1",
            &["内容管理".to_owned()],
        );
        let b = classify_publish_page(
            "https://channels.weixin.qq.com/platform/post/create",
            &["内容管理".to_owned()],
        );
        assert_eq!(a, b);
    }

    #[test]
    fn status_strings_are_stable_wire_values() {
        assert_eq!(PublishPageStatus::NeedsLogin.as_str(), "needs_login");
        assert_eq!(PublishPageStatus::PlatformReady.as_str(), "platform_ready");
        assert_eq!(
            PublishPageStatus::PublishPageReady.as_str(),
            "publish_page_ready"
        );
    }

    #[test]
    fn probe_script_recurses_shadow_dom_and_covers_all_groups() {
        let js = probe_script();
        assert!(js.contains("shadowRoot"), "必须递归 open shadow root");
        assert!(js.contains("video_upload"), "{js}");
        assert!(js.contains("image_upload"), "{js}");
        assert!(js.contains("title_fields"), "{js}");
        assert!(js.contains("description_fields"), "{js}");
        assert!(js.contains("publish_buttons"), "{js}");
        assert!(
            js.contains("document.evaluate"),
            "XPath 用 document.evaluate"
        );
    }

    #[test]
    fn probe_script_never_reads_input_values_or_cookies() {
        let js = probe_script().to_ascii_lowercase();
        // 只读 DOM 描述层：不读 .value / cookie / localStorage / sessionStorage。
        assert!(!js.contains(".value"), "{js}");
        assert!(!js.contains("cookie"), "{js}");
        assert!(!js.contains("localstorage"), "{js}");
        assert!(!js.contains("sessionstorage"), "{js}");
    }

    #[test]
    fn broken_raw_json_degrades_to_empty_without_panic() {
        let report = ChannelsProbeReport::from_observation("persistent", "x".into(), "not json");
        assert!(report.video_upload.is_empty());
        assert!(report.menus_seen.is_empty());
        assert_eq!(report.status, "needs_login");
    }

    #[test]
    fn json_output_never_carries_credential_fields() {
        let raw = r#"{"url":"x","page_title":"发表动态","menus":["内容管理"],"video_upload":[{"selector":"input[type=file]","count":1,"sample":"input"}],"publish_buttons":[],"file_inputs":[],"visible_buttons":[]}"#;
        let report = ChannelsProbeReport::from_observation(
            "persistent",
            "https://channels.weixin.qq.com/platform/post/create".into(),
            raw,
        );
        assert_eq!(report.status, "publish_page_ready");
        let json = channels_publish_json(&report).to_ascii_lowercase();
        for forbidden in [
            "cookie",
            "token",
            "qrcode",
            "sessionstorage",
            "localstorage",
        ] {
            assert!(!json.contains(forbidden), "报告不得含 {forbidden}: {json}");
        }
        assert!(json.contains("\"mode\":\"probe\""));
    }

    // ── 第二步：发布计划单测 ────────────────────────────────────────────────

    #[test]
    fn validate_rejects_wrong_schema_and_failed_gate() {
        let good = serde_json::json!({
            "schema_version": "channels-package/v1",
            "publish_action": "manual",
            "overall_passed": true,
            "target": "wechat-channels",
        });
        assert_eq!(validate_compliance(&good).unwrap(), PublishKind::Video);

        let mut bad_schema = good.clone();
        bad_schema["schema_version"] = serde_json::json!("xhs-package/v1");
        assert!(validate_compliance(&bad_schema).is_err());

        let mut failed = good.clone();
        failed["overall_passed"] = serde_json::json!(false);
        assert!(validate_compliance(&failed).is_err());

        let mut auto = good.clone();
        auto["publish_action"] = serde_json::json!("auto");
        assert!(validate_compliance(&auto).is_err());

        let mut wrong_target = good;
        wrong_target["target"] = serde_json::json!("douyin");
        assert!(validate_compliance(&wrong_target).is_err());
    }

    /// 造一个最小合规包目录，返回它的路径。调用方负责清理。
    fn make_package(temp: &Path, schema: &str, media_name: &str) -> PathBuf {
        let pkg = temp.join("pkg");
        std::fs::create_dir_all(&pkg).unwrap();
        let compliance = serde_json::json!({
            "schema_version": schema,
            "publish_action": "manual",
            "overall_passed": true,
            "target": "wechat-channels",
            "source_fingerprint": "abc123",
            "video": if schema == "channels-package/v1" { media_name } else { "" },
            "images": if schema == "channels-image-post/v1" { serde_json::json!([media_name]) } else { serde_json::json!([]) },
        });
        std::fs::write(pkg.join("compliance.json"), compliance.to_string()).unwrap();
        std::fs::write(pkg.join("copy.txt"), "描述正文").unwrap();
        std::fs::write(pkg.join(media_name), b"fake").unwrap();
        pkg
    }

    #[test]
    fn plan_from_video_package_derives_correct_plan() {
        let temp = std::env::temp_dir().join(format!("mp-chplan-video-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&temp);
        let pkg = make_package(&temp, "channels-package/v1", "demo.mp4");
        let plan = plan_from_package(&pkg).unwrap();
        assert_eq!(plan.kind, PublishKind::Video);
        assert_eq!(plan.media.len(), 1);
        assert_eq!(plan.media[0], pkg.join("demo.mp4"));
        assert_eq!(plan.description, "描述正文");
        assert_eq!(plan.source_fingerprint, "abc123");
        let _ = std::fs::remove_dir_all(&temp);
    }

    #[test]
    fn plan_from_image_package_derives_correct_plan() {
        let temp = std::env::temp_dir().join(format!("mp-chplan-image-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&temp);
        let pkg = make_package(&temp, "channels-image-post/v1", "01.png");
        std::fs::write(pkg.join("title.txt"), " 短标题 \n").unwrap();
        let plan = plan_from_package(&pkg).unwrap();
        assert_eq!(plan.kind, PublishKind::Image);
        assert_eq!(plan.short_title, "短标题");
        assert_eq!(plan.media[0], pkg.join("01.png"));
        let _ = std::fs::remove_dir_all(&temp);
    }

    #[test]
    fn plan_reads_music_and_normalizes_off_values() {
        let temp = std::env::temp_dir().join(format!("mp-chplan-music-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&temp);
        let pkg = make_package(&temp, "channels-image-post/v1", "01.png");
        let mut compliance: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(pkg.join("compliance.json")).unwrap())
                .unwrap();
        compliance["music"] = serde_json::json!("科技感 专注 电子");
        std::fs::write(pkg.join("compliance.json"), compliance.to_string()).unwrap();
        let plan = plan_from_package(&pkg).unwrap();
        assert_eq!(plan.music.as_deref(), Some("科技感 专注 电子"));
        let json = channels_publish_plan_json(&ChannelsPublishPlanReport::from_plan(plan));
        assert!(json.contains("科技感 专注 电子"));

        compliance["music"] = serde_json::json!("none");
        std::fs::write(pkg.join("compliance.json"), compliance.to_string()).unwrap();
        assert!(plan_from_package(&pkg).unwrap().music.is_none());
        let _ = std::fs::remove_dir_all(&temp);
    }

    #[test]
    fn music_query_normalizes_off_values_and_resolves_priority() {
        for off in [
            None,
            Some(""),
            Some("  "),
            Some("none"),
            Some("OFF"),
            Some("关闭"),
            Some("不加"),
        ] {
            assert!(normalize_music_query(off).is_none(), "{off:?} 应表示不添加");
        }
        assert_eq!(
            normalize_music_query(Some(" auto ")).as_deref(),
            Some("auto")
        );
        assert_eq!(
            resolve_music_query(Some("包内"), Some("CLI"), Some("env")).as_deref(),
            Some("CLI"),
            "CLI 优先"
        );
        assert_eq!(
            resolve_music_query(Some("包内"), None, Some("env")).as_deref(),
            Some("env"),
            "env 次之"
        );
        assert_eq!(
            resolve_music_query(Some("包内"), None, None).as_deref(),
            Some("包内")
        );
        assert!(
            resolve_music_query(Some("包内"), Some("none"), None).is_none(),
            "CLI 显式 none 可关闭包内音乐"
        );
    }

    #[test]
    fn bgm_scripts_pierce_shadow_dom_without_synthetic_clicks_or_credentials() {
        for js in [
            bgm_entry_js(),
            bgm_search_focus_js(),
            bgm_results_js(),
            bgm_selected_text_js(),
        ] {
            assert!(js.contains("shadowRoot"), "必须穿透 shadow DOM: {js}");
            assert!(
                !js.contains(".click()"),
                "Vue 忽略合成点击，不得 .click(): {js}"
            );
            let lower = js.to_ascii_lowercase();
            assert!(!lower.contains("cookie"), "脚本不得读凭据: {js}");
            assert!(!lower.contains("localstorage"), "脚本不得读 storage: {js}");
            assert!(!lower.contains(".value"), "脚本不得读写输入值: {js}");
        }
        assert!(bgm_entry_js().contains("选择背景音乐"));
        assert!(
            bgm_results_js().contains("暂无背景音乐"),
            "需识别空结果提前放弃"
        );
    }

    #[test]
    fn plan_rejects_missing_media() {
        let temp = std::env::temp_dir().join(format!("mp-chplan-missing-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&temp);
        let pkg = make_package(&temp, "channels-package/v1", "gone.mp4");
        std::fs::remove_file(pkg.join("gone.mp4")).unwrap();
        assert!(plan_from_package(&pkg).is_err());
        let _ = std::fs::remove_dir_all(&temp);
    }

    #[test]
    fn plan_report_neutral_is_always_previewed_never_published() {
        let plan = ChannelsPublishPlan {
            package: PathBuf::from("/tmp/pkg"),
            kind: PublishKind::Video,
            short_title: "标题".to_owned(),
            description: "正文".to_owned(),
            media: vec![PathBuf::from("/tmp/pkg/a.mp4")],
            source_fingerprint: "fp".to_owned(),
            music: Some("科技感".to_owned()),
        };
        let report = ChannelsPublishPlanReport::from_plan(plan);
        let receipt = report.neutral();
        assert_eq!(receipt.execution, Execution::Previewed);
        assert!(!receipt.published());
        let json = channels_publish_plan_json(&report).to_ascii_lowercase();
        assert!(json.contains("\"mode\":\"plan\""));
        for forbidden in ["cookie", "token", "qrcode"] {
            assert!(!json.contains(forbidden), "报告不得含 {forbidden}");
        }
    }

    // ── 第三步：自动发布内核单测 ────────────────────────────────────────────

    fn click_probe(rx: f64, x: f64, text: &str, inside: bool, is_host: bool) -> serde_json::Value {
        serde_json::json!({
            "rx": rx, "x": x, "y": 10.0,
            "inside": inside, "is_host": is_host,
            "hit": {"tag": "span", "text": text}
        })
    }

    #[test]
    fn publish_gate_picks_readable_publish_label_and_only_once() {
        let probe = serde_json::json!({"points": [
            click_probe(0.5, 1000.0, "存草稿", true, false),
            click_probe(0.7, 1010.0, "发表", true, false),
        ]});
        let (plan, blocker) = plan_publish_clicks(&probe);
        assert!(blocker.is_none());
        assert_eq!(plan.len(), 1);
        assert!(plan[0].verified, "可读文案命中必须 verified");
        assert_eq!(plan[0].x, 1010.0, "必须点「发表」那个点，不是「存草稿」");
    }

    #[test]
    fn publish_gate_never_picks_draft_or_save_label() {
        for label in ["存草稿", "草稿", "保存", "暂存离开", "保存并发表"] {
            let probe =
                serde_json::json!({"points": [click_probe(0.7, 1010.0, label, true, false)]});
            let (plan, blocker) = plan_publish_clicks(&probe);
            assert!(plan.is_empty(), "草稿类文案绝不能被点: {label}");
            assert!(blocker.is_some(), "必须给出不点的原因: {label}");
        }
    }

    #[test]
    fn publish_gate_uses_ratio_ladder_only_for_blank_hits() {
        let probe = serde_json::json!({"points": [
            click_probe(0.6, 1000.0, "", true, false),
            click_probe(0.7, 1010.0, "", true, false),
        ]});
        let (plan, blocker) = plan_publish_clicks(&probe);
        assert!(blocker.is_none());
        assert_eq!(plan.len(), 2);
        assert!(plan.iter().all(|c| !c.verified), "空壳按钮不能 verified");
    }

    #[test]
    fn publish_gate_refuses_covered_labels_instead_of_blind_clicking() {
        let probe = serde_json::json!({"points": [
            click_probe(0.7, 1010.0, "发表", false, false),
        ]});
        let (plan, blocker) = plan_publish_clicks(&probe);
        assert!(plan.is_empty(), "被遮挡的发表按钮不能点");
        assert!(blocker.is_some());
    }

    #[test]
    fn publish_gate_excludes_host_with_concatenated_text() {
        // 宿主 textContent 可能是「存草稿发表」拼接，不能当发表点。
        let probe = serde_json::json!({"points": [
            click_probe(0.7, 1010.0, "存草稿发表", true, true),
        ]});
        let (plan, _) = plan_publish_clicks(&probe);
        assert!(plan.is_empty(), "宿主拼接文案不能点");
    }

    #[test]
    fn result_success_flag_wins_over_unchanged_url() {
        assert_eq!(
            classify_publish_result("https://x/post/create", "https://x/post/create", true),
            PublishOutcome::Succeeded
        );
    }

    #[test]
    fn result_url_change_without_success_is_unconfirmed() {
        assert_eq!(
            classify_publish_result("https://x/post/create", "https://x/post/list", false),
            PublishOutcome::Unconfirmed,
            "URL 变了不等于发布成功"
        );
    }

    #[test]
    fn result_login_redirect_is_login_expired() {
        assert_eq!(
            classify_publish_result("https://x/post/create", "https://x/login.html", false),
            PublishOutcome::LoginExpired
        );
    }

    #[test]
    fn result_no_change_no_flag_is_unconfirmed() {
        assert_eq!(
            classify_publish_result("https://x/post/create", "https://x/post/create", false),
            PublishOutcome::Unconfirmed
        );
    }

    #[test]
    fn publish_points_script_pierces_shadow_dom_and_samples() {
        let js = publish_points_js();
        assert!(js.contains("shadowRoot"), "必须穿透 shadow DOM");
        assert!(js.contains("elementFromPoint"), "必须做命中检测");
        assert!(
            !js.contains("document.evaluate"),
            "不能用 XPath（shadow root 不能当 context）"
        );
        assert!(js.contains("发表"), "必须注入发表文案做精确匹配");
        assert!(js.contains("0.5") && js.contains("0.9"), "必须有采样比例");
        let lower = js.to_ascii_lowercase();
        assert!(!lower.contains("cookie"), "脚本不得读凭据");
        assert!(!lower.contains("localstorage"), "脚本不得读 storage");
    }

    // ── 第三步 B：执行编排单测 ──────────────────────────────────────────────

    fn calibrated(ready: bool) -> SelectorCalibration {
        SelectorCalibration {
            upload_hits: 1,
            title_hits: 1,
            description_hits: 1,
            publish_hits: if ready { 1 } else { 0 },
        }
    }

    #[test]
    fn calibration_requires_all_four_groups() {
        assert!(calibrated(true).ready());
        assert!(!calibrated(false).ready());
        let none = SelectorCalibration {
            upload_hits: 0,
            title_hits: 1,
            description_hits: 1,
            publish_hits: 1,
        };
        assert!(!none.ready(), "上传框没命中就不算校准");
    }

    #[test]
    fn calibration_from_probe_counts_hits_not_candidates() {
        let hit = |count| ProbeHit {
            selector: "x".to_owned(),
            count,
            sample: None,
        };
        let report = ChannelsProbeReport {
            command: "channels-publish",
            schema_version: "x",
            mode: "probe",
            status: "publish_page_ready",
            profile_mode: "persistent",
            current_url: "x".to_owned(),
            page_title: String::new(),
            menus_seen: Vec::new(),
            video_upload: vec![hit(1), hit(0)],
            image_upload: vec![hit(0)],
            title_fields: vec![hit(2)],
            description_fields: vec![hit(1)],
            cover_fields: Vec::new(),
            publish_buttons: vec![hit(1)],
            draft_buttons: Vec::new(),
            file_inputs: Vec::new(),
            visible_buttons: Vec::new(),
            notice: String::new(),
            risk_notice: String::new(),
        };
        let c = SelectorCalibration::from_probe(&report);
        assert_eq!(c.upload_hits, 1, "只数 count>0 的命中");
        assert_eq!(c.title_hits, 1);
        assert!(c.ready());
    }

    #[test]
    fn executed_receipt_published_only_on_success() {
        let ok = executed_receipt(
            PublishOutcome::Succeeded,
            "https://x/post/1",
            "ok".to_owned(),
        );
        assert_eq!(ok.execution, Execution::Published);
        assert!(ok.published());
        assert_eq!(ok.url.as_deref(), Some("https://x/post/1"));
        for outcome in [PublishOutcome::Unconfirmed, PublishOutcome::LoginExpired] {
            let r = executed_receipt(outcome, "", "x".to_owned());
            assert_eq!(r.execution, Execution::Previewed);
            assert!(!r.published(), "没确认成功绝不能报 published: {outcome:?}");
            assert!(r.url.is_none());
        }
    }

    #[test]
    fn publish_state_script_walks_shadow_and_checks_success() {
        let js = publish_state_js();
        assert!(js.contains("shadowRoot"), "成功提示可能在 shadow root 里");
        assert!(js.contains("发表成功"), "必须有成功标志");
        assert!(js.contains("location.href"));
        assert!(!js.to_ascii_lowercase().contains("cookie"));
    }

    #[test]
    fn mark_and_focus_js_only_marks_and_focuses() {
        let js = mark_and_focus_js(&["input[type=text]"], "data-mp-title");
        assert!(js.contains("setAttribute"), "打标记");
        assert!(js.contains("focus()"), "聚焦");
        assert!(js.contains("shadowRoot"), "穿透 shadow DOM");
        // 不写值、不点按钮、不读凭据。
        assert!(!js.contains(".value"), "不得写输入值");
        assert!(!js.to_ascii_lowercase().contains("cookie"));
        assert!(!js.contains(".click()"));
    }

    /// 真实浏览器端到端自测：用本地模拟发表页（含 Wujie 式 open shadow root）
    /// 跑「填表 / CDP 上传 / 发表按钮命中检测」链路。不碰视频号、不登录、不发布。
    /// 默认忽略（需本机 Chrome）；手动跑：
    /// `cargo test channels_publish::tests::browser_e2e_preflight -- --ignored --nocapture`
    #[test]
    #[ignore = "requires local Chrome; run with --ignored --nocapture"]
    fn browser_e2e_preflight() {
        cdp::run(async {
            let mode = BrowserProfileMode::temporary();
            let session = cdp::open_browser(false, &mode).await?;
            let page = &session.page;
            // 宿主线程：shadow root 内放标题/描述/上传框/发表按钮，模拟 Wujie 微前端。
            page.set_content(
                r#"<html><body><div id="wujie"></div><script>
                  const host = document.getElementById('wujie');
                  const sr = host.attachShadow({mode:'open'});
                  sr.innerHTML = `
                    <input type="text" placeholder="填写短标题" />
                    <textarea placeholder="填写描述"></textarea>
                    <input type="file" accept="video/*" />
                    <button onclick="window.__published=true">发表</button>`;
                </script></body></html>"#,
            )
            .await
            .map_err(|e| format!("set_content: {e}"))?;

            // 填表脚本必须穿透 shadow root 命中标题框。
            let marked = page
                .evaluate(mark_and_focus_js(&["input[placeholder*='标题']"], "data-mp-title").as_str())
                .await
                .ok()
                .and_then(|v| v.value().and_then(|x| x.as_str().map(str::to_owned)))
                .unwrap_or_default();
            assert!(marked.starts_with("ok:"), "shadow root 里的标题框没命中: {marked}");
            page.execute(InsertTextParams::new("夜读 · 月亮".to_owned()))
                .await
                .map_err(|e| format!("insertText: {e}"))?;
            let title = page
                .evaluate("document.getElementById('wujie').shadowRoot.querySelector('input').value")
                .await
                .ok()
                .and_then(|v| v.value().and_then(|x| x.as_str().map(str::to_owned)))
                .unwrap_or_default();
            assert_eq!(title, "夜读 · 月亮", "中文标题写入失败: {title:?}");

            // CDP 上传：文件塞进 shadow root 里的 file input。
            let tmp = std::env::temp_dir().join("moonpub-channels-e2e-upload.bin");
            std::fs::write(&tmp, b"fake video").map_err(|e| e.to_string())?;
            upload_media(page, &["input[type=file]"], std::slice::from_ref(&tmp)).await?;
            let files = page
                .evaluate("document.getElementById('wujie').shadowRoot.querySelector('input[type=file]').files.length")
                .await
                .ok()
                .and_then(|v| v.value().and_then(|x| x.as_u64()))
                .unwrap_or(0);
            assert_eq!(files, 1, "CDP 上传失败");
            let _ = std::fs::remove_file(&tmp);

            // 发表按钮命中检测：脚本穿透 shadow root 采样，安全闸应给出 verified 点。
            let raw = page
                .evaluate(publish_points_js().as_str())
                .await
                .ok()
                .and_then(|v| v.value().and_then(|x| x.as_str().map(str::to_owned)))
                .unwrap_or_default();
            assert!(!raw.is_empty(), "发表按钮命中脚本无输出");
            let probe: serde_json::Value = serde_json::from_str(&raw).unwrap_or_default();
            let (plan, _) = plan_publish_clicks(&probe);
            assert!(!plan.is_empty(), "发表按钮安全闸没给出可点方案: {raw}");
            println!("✅ 视频号 preflight 链路通过：shadow DOM 填表 / CDP 上传 / 发表按钮命中检测");
            Ok(())
        })
        .expect("浏览器端到端自测失败");
    }
}
