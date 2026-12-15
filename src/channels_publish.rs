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

use serde::{Deserialize, Serialize};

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
    "div[contenteditable='true'][role='textbox']",
    "div[contenteditable='true']",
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
            for (const r of roots) {{
              try {{
                const res = document.evaluate(sel, r, null, XPathResult.ORDERED_NODE_SNAPSHOT_TYPE, null);
                count += res.snapshotLength;
                if (!sample && res.snapshotLength) sample = describe(res.snapshotItem(0));
              }} catch (e) {{}}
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

        let status = classify_publish_page(&current_url, &menus_seen);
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
            video_upload: hits("video_upload"),
            image_upload: hits("image_upload"),
            title_fields: hits("title_fields"),
            description_fields: hits("description_fields"),
            cover_fields: hits("cover_fields"),
            publish_buttons: hits("publish_buttons"),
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
        media.push(path);
    }

    let source_fingerprint = compliance["source_fingerprint"]
        .as_str()
        .unwrap_or("")
        .to_owned();

    Ok(ChannelsPublishPlan {
        package: package.to_path_buf(),
        kind,
        short_title,
        description,
        media,
        source_fingerprint,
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
        "channels-publish (离线发布计划)\n  mode: {}\n  kind: {}\n  package: {}\n  short_title: {}\n  description: {} 字\n  media ({}): {}\n  source_fingerprint: {}\n  notice: {}\n  next: {}\n  risk: {}\n  receipt: {}\n  published: {}",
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
        "receipt": receipt,
    }))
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
}
