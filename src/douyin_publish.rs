//! 抖音图文合规包的浏览器自动填表与发布（真机链路）。
//!
//! 这是 `douyin-package` 的下游消费者：只接受 `douyin-package` 产出的合规包，
//! 用独立 Chrome profile 打开抖音创作者中心，切图文 tab、上传图片、填标题/正文，
//! **默认停在发布前**；只有显式 `--confirm-publish` 才进入点发布分支。
//!
//! ## 诚实边界（先读这段再看代码）
//!
//! - **默认 `--execute` 不点发布**：`--execute` 表示真的打开浏览器并填表，终点是投稿页
//!   的「待发布」状态；要真点发布必须再给 `--confirm-publish`。这与调研过的九个
//!   GitHub 方案纪律一致（`dsh-douyin-publish`、`douyin-upload-mcp-skill` 的
//!   `draftOnly`/`prepareOnly`、`douyin-creator-upload` 的 `--publish false`）。
//! - **选择器真机校准过**：`SELECTORS_*` 来自 Obsidian `scripts/platforms/douyin.py`
//!   2026-08-28 真机发布成功记录（上传 → 标题 → 正文 → 发布 → 内容管理页核验），
//!   用多候选兜底。运行前 `layout_selfcheck` 只读断言，缺控件报 `layout-changed`
//!   并点名缺什么，不硬点；页面改版以现场为准，改这里。
//! - **独立 profile，不碰微信/小红书登录态**：profile 落在
//!   `~/.config/moonpub/douyin-chrome-profile/`，首次需本人有头扫码登录一次
//!   （`--execute` 未登录时保持浏览器打开等待，超时用 `MOONPUB_LOGIN_TIMEOUT_SECS`）。
//! - **不导 cookie、不传登录态、不解题、不绕过验证码**：遇短信/设备验证停下来等人，
//!   超时保留现场并报错，绝不自动喂码、不绕频控。
//! - **回执永不虚报 `Published`**：点完发布按钮、URL 变化都不算平台公开证据；
//!   `neutral()` 最高只到 `PackageReady`，真机核验到内容管理页的标题也只作为
//!   detail 里的现场描述，不抬成 `Published`（与 xhs「接口回 0 不当成功」同源）。

use std::path::{Path, PathBuf};
use std::time::Duration;

use chromiumoxide::Page;
use chromiumoxide::browser::Browser;
use chromiumoxide::cdp::browser_protocol::dom::{
    GetDocumentParams, QuerySelectorParams, SetFileInputFilesParams,
};
use chromiumoxide::cdp::browser_protocol::input::{DispatchKeyEventParams, InsertTextParams};
use chromiumoxide::cdp::browser_protocol::network::Cookie;
use chromiumoxide::layout::Point;
use futures::StreamExt;
use serde::Serialize;
use serde_json::Value;

use crate::cdp;
use crate::receipt::{Execution, PublishReceipt};

/// 投稿页入口。2026-12-05 由 `alchaincyf/huashu-chrome` 真机实测，
/// 2026-08-28 由 Obsidian `douyin.py` 真机发布再次佐证；
/// 页面会改版，入口失效应以现场为准并更新此常量。
pub const CREATOR_UPLOAD_URL: &str = "https://creator.douyin.com/creator-micro/content/upload";

/// 关键控件选择器与文案。集中一处、可在真机校准后整体替换。
/// 来源：Obsidian `scripts/platforms/douyin.py`（2026-08-28 真机发布成功记录，
/// 有 01~06 调试截图佐证）、`huashu-chrome` 2026-12-05、`dsh-douyin-publish` 2026-10-16。
/// 多候选按序尝试，命中第一个可见的即停。
/// 注意：抖音控件多为自定义元素，选择器/CSS 用 querySelector，按钮用**可见文本**匹配
/// （Playwright 的 `:has-text()` 在 CDP 里不可用，故按钮只存文案）。
/// 图片上传 input 候选（真机 douyin.py::image_input）：按 accept 精确匹配优先，裸 input 兜底。
pub const IMAGE_INPUT_SELECTORS: &[&str] = &[
    "input[type=file][accept*='image']",
    "input[type=file][accept*='.png']",
    "input[type=file][accept*='.jpg']",
    "input[type=file][accept*='.jpeg']",
    "input[type=file][accept*='.webp']",
    "input[type=file]",
];
/// 视频上传 input 候选（真机 2026-12-18：视频投稿页 `accept` 是一长串视频扩展名）。
pub const VIDEO_INPUT_SELECTORS: &[&str] = &[
    "input[type=file][accept*='video']",
    "input[type=file][accept*='.mp4']",
    "input[type=file][accept*='.mov']",
    "input[type=file]",
];
/// 切「发布图文」tab 的按钮文案（真机 douyin.py::select_note_mode 的四个候选）。
pub const NOTE_MODE_LABELS: &[&str] = &["发布图文", "发图文", "图文", "图片"];
/// 标题输入框候选（真机 douyin.py::title_selectors）。
pub const TITLE_SELECTORS: &[&str] = &[
    "input[placeholder*='标题']",
    "textarea[placeholder*='标题']",
    "[contenteditable='true'][data-placeholder*='标题']",
    "[contenteditable='true'][placeholder*='标题']",
];
/// 正文输入框候选（真机 douyin.py::body_selectors）。
pub const BODY_SELECTORS: &[&str] = &[
    "textarea[placeholder*='描述']",
    "textarea[placeholder*='作品描述']",
    "[contenteditable='true'][data-placeholder*='描述']",
    "[contenteditable='true'][placeholder*='描述']",
    "div[contenteditable='true']",
    "textarea",
];
/// 视频投稿页「作品标题」输入框（占位「填写作品标题，为作品获得更多流量」，限 30 字）。
/// 2026-12-18 真机：视频页是「作品描述」区里的第一行，placeholder 不含「标题」两字以外的语义。
pub const VIDEO_TITLE_SELECTORS: &[&str] = &[
    "input[placeholder*='填写作品标题']",
    "textarea[placeholder*='填写作品标题']",
    "input[placeholder*='作品标题']",
    "textarea[placeholder*='作品标题']",
];
/// 视频投稿页「作品简介」输入框（占位「添加作品简介」，限 1000 字）。
pub const VIDEO_BODY_SELECTORS: &[&str] = &[
    "textarea[placeholder*='添加作品简介']",
    "[contenteditable='true'][data-placeholder*='添加作品简介']",
    "[contenteditable='true'][placeholder*='添加作品简介']",
    "textarea[placeholder*='作品简介']",
    "div[contenteditable='true']",
    "textarea",
];
pub const PUBLISH_BUTTON_TEXTS: &[&str] = &["发布", "立即发布"];
/// 只存草稿的按钮文案——命中这些绝不当作「发布」。
pub const DRAFT_BUTTON_TEXTS: &[&str] = &["存草稿", "暂存离开", "草稿", "保存"];
/// 发布后二次确认弹窗文案（真机 douyin.py::publish_video）。
pub const CONFIRM_BUTTON_LABELS: &[&str] = &["确认发布", "确定发布", "确认"];
/// 自主声明：用户 2026-12-15 选「内容均为个人观点或见解」（平台无字面「原创」选项）。
/// 弹窗另有「无需添加自主声明」（默认）、「内容由AI生成」等，一律不点——不替内容乱定性。
pub const SELF_DECLARATION_TARGET: &str = "内容为个人观点或见解";
/// 话题联想：输入 #话题 后弹出的候选名 span（真机 2026-12-15 探查）。
pub const TOPIC_SUGGESTION_SELECTOR: &str = "span[class*='tag-hash-view-name']";
// 音乐搜索词不再写死：按内容由包内 `manifest.music`（`douyin-package --music`）或
// 环境变量 `MOONPUB_DOUYIN_MUSIC` 提供；都没有/搜不到时从抽屉默认（热门）列表选第一首。
/// 关联热点按内容自动匹配时最多试几个候选词（与快手一致）。
/// 显式指定可用环境变量 MOONPUB_DOUYIN_HOT_TOPIC（只搜该词）。
pub const HOT_TOPIC_MAX_ATTEMPTS: usize = 3;
/// 合集下拉的默认项：账号没有已建合集时只有它，保持不选、不硬建合集。
/// 多个合集时用环境变量 MOONPUB_DOUYIN_COLLECTION 指名要选哪个。
pub const NO_COLLECTION_LABEL: &str = "不选择合集";

/// 读环境变量覆盖（空串视为未设置），便于不改代码调整音乐/热点/合集目标。
fn env_or(key: &str, default: &str) -> String {
    std::env::var(key)
        .ok()
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| default.to_owned())
}
/// 短信/设备验证关键词（真机 douyin.py::has_verification_challenge）。
pub const VERIFICATION_KEYWORDS: &[&str] = &[
    "接收短信验证码",
    "请输入验证码",
    "使用原设备扫码",
    "设备验证",
    "短信验证",
];
/// 内容管理页（真机 douyin.py::verify_published_title）。
pub const CONTENT_MANAGE_URL: &str = "https://creator.douyin.com/creator-micro/content/manage";
/// 单个 CDP 调用超时（毫秒）。
const CDP_CALL_TIMEOUT_MS: u64 = 15_000;

/// 填表计划：从合规包派生，不含任何网络动作。
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct DouyinPlan {
    pub package: PathBuf,
    pub title: String,
    pub caption: String,
    pub tags: Vec<String>,
    /// 按内容选出的音乐搜索词（`manifest.music`，可由 `MOONPUB_DOUYIN_MUSIC` 覆盖）。
    pub music: Option<String>,
    pub images: Vec<PathBuf>,
    pub videos: Vec<PathBuf>,
    /// 默认建议「仅自己可见」——由人决定要不要改，程序不擅自设公开。
    pub visibility_suggestion: &'static str,
    /// 合规包是否标记了 AI 生成内容（`checks.json.ai_declaration_required`）。
    /// 为真时 `--execute` 在开浏览器之前硬拒（见 `execute_ai_declaration_gate`）。
    pub ai_declaration_required: bool,
    /// 打包记录与发布前重扫（标题 / `caption.txt`）合并后的 `high-risk` 命中；
    /// 非空时 `--execute` 在开浏览器之前硬拒（见 `execute_copy_risk_gate`）。
    pub copy_risk_high: Vec<DouyinCopyRiskFinding>,
}

/// 广告法高危词命中（`high-risk` 级别）：打包记录与发布前重扫合并、
/// 按 `word@origin` 去重后的结果。`notice` 级不进这里（只警告不拒）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DouyinCopyRiskFinding {
    pub word: String,
    pub origin: String,
}

/// 一次填表的回执。不继承裸 `published` bool，走中立回执。
#[derive(Debug, Clone, Serialize)]
pub struct DouyinReport {
    pub plan: DouyinPlan,
    /// preview / probe / filled / published-pending-review / verifying 的本地描述
    /// （真正的事实看 neutral().execution）。
    pub mode: String,
    /// 填表后停在投稿页的截图路径（--execute 时有值）。
    pub screenshot: Option<PathBuf>,
    /// 页面回读的发布按钮文案，用于确认点的是「发布」而非「存草稿」。
    pub publish_button_text: Option<String>,
    /// 真机是否已完成登录（--execute 时判定）。
    pub logged_in: bool,
    /// 真机核验到的作品状态：published / reviewing / missing / unverified。
    /// 只写进 detail 供人判断，不抬成回执的 Published。
    pub verified_state: Option<String>,
}

impl DouyinReport {
    /// 抬成中立回执。抖音在当前可达性下只允许两档：没填 → `Previewed`；
    /// 填好停在投稿页（含人工确认后点发布但无法核实平台状态时）→ `PackageReady`。
    /// **永不输出 `Published`**：发布成功与否只能由平台真实状态举证，而脚本点完按钮、
    /// URL 变化都不能证明作品真的过审公开——这与 xhs 的"接口回 0 不当成功"同源。
    pub fn neutral(&self) -> PublishReceipt {
        let execution = if self.mode == "filled" || self.mode == "published-pending-review" {
            Execution::PackageReady
        } else {
            Execution::Previewed
        };
        let shot = self
            .screenshot
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "无".to_owned());
        let detail = if self.mode == "probe" {
            format!(
                "只读诊断「{}」：已打开投稿页截图 {}，登录态={}；未填、未点、未发布",
                self.plan.title,
                shot,
                if self.logged_in {
                    "已登录"
                } else {
                    "未登录（需本人扫码）"
                }
            )
        } else {
            match execution {
                Execution::PackageReady => match self.verified_state.as_deref() {
                    Some("published") | Some("reviewing") => format!(
                        "已在抖音投稿页填好并提交「{}」，内容管理页可见（现场判定 {}，非平台公开证据，请本人到创作者中心复核）；截图 {}",
                        self.plan.title,
                        self.verified_state.as_deref().unwrap_or("unverified"),
                        shot
                    ),
                    Some(other) => format!(
                        "已在抖音投稿页填好「{}」，发布后核验为 {other}（不确定是否成功，请本人复核）；截图 {}",
                        self.plan.title, shot
                    ),
                    None => format!(
                        "已在抖音投稿页填好「{}」，停在发布前；请本人核对可见范围与话题标签后点发布（截图 {}）",
                        self.plan.title, shot
                    ),
                },
                _ => format!(
                    "只生成填表计划「{}」，未打开浏览器、未填表、未发布",
                    self.plan.title
                ),
            }
        };
        PublishReceipt {
            platform: "douyin",
            execution,
            url: None,
            skipped: None,
            detail,
        }
    }
}

/// 收 `checks.json.copy_risk.hits` 的 `high-risk` 记录（旧包可能没有这一段），
/// 再独立重扫真正要填的标题与 `caption.txt`，按 `word@origin` 去重合并。
/// 旧记录在重新打包前保守保留：改干净正文但没重打包时仍拦，重新打包才放行。
fn collect_copy_risk_high(
    checks: &Value,
    title: &str,
    caption: &str,
) -> Vec<DouyinCopyRiskFinding> {
    let high = crate::copy_risk::Level::High.label();
    let mut findings: Vec<DouyinCopyRiskFinding> = Vec::new();
    let recorded = checks["copy_risk"]["hits"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|h| h["level"].as_str() == Some(high))
        .filter_map(|h| {
            Some((
                h["word"].as_str()?.to_owned(),
                h["origin"].as_str().unwrap_or("?").to_owned(),
            ))
        });
    for (word, origin) in recorded {
        push_copy_risk_finding(&mut findings, word, origin);
    }
    for hit in crate::copy_risk::scan_markdown(caption).hits {
        if hit.level == crate::copy_risk::Level::High {
            push_copy_risk_finding(&mut findings, hit.word, hit.origin);
        }
    }
    // caption.txt 正常以标题开头，标题已被 scan_markdown 记成 body:L1；
    // 只有首行对不上标题时才单独扫一遍标题，避免同一句算两处。
    let caption_first = caption.lines().next().map(str::trim).unwrap_or("");
    if !title.trim().is_empty() && caption_first != title.trim() {
        for hit in crate::copy_risk::scan_plain(title, "title").hits {
            if hit.level == crate::copy_risk::Level::High {
                push_copy_risk_finding(&mut findings, hit.word, hit.origin);
            }
        }
    }
    findings
}

fn push_copy_risk_finding(findings: &mut Vec<DouyinCopyRiskFinding>, word: String, origin: String) {
    let finding = DouyinCopyRiskFinding { word, origin };
    if !findings.contains(&finding) {
        findings.push(finding);
    }
}

fn list_copy_risk_findings(findings: &[DouyinCopyRiskFinding]) -> String {
    findings
        .iter()
        .take(5)
        .map(|f| format!("{}@{}", f.word, f.origin))
        .collect::<Vec<_>>()
        .join("、")
}

/// 合规包标记 AI 生成内容时的预演警告；未标记返回 `None`（不制造噪音）。
/// 打包端写 `checks.json.ai_declaration_required`，发布侧 `--execute` 凭它硬拒。
pub fn ai_declaration_warning(required: bool) -> Option<String> {
    required.then(|| {
        "合规包标记了 AI 生成内容（ai_declaration_required=true）：`--execute` 会拒绝；\
         请人工在抖音创作者中心发布并勾选平台 AI 声明"
            .to_owned()
    })
}

/// `--execute` 硬闸：AI 声明排在广告法高危词之前，在开浏览器之前拒。
fn execute_ai_declaration_gate(plan: &DouyinPlan) -> Result<(), String> {
    if !plan.ai_declaration_required {
        return Ok(());
    }
    Err("合规包标记了 AI 生成内容（ai_declaration_required=true）：`douyin-publish --execute` \
         在开浏览器之前拒，本工具不替 AI 生成内容自动填表发布；\
         请人工在抖音创作者中心发布并勾选平台 AI 声明，或确认素材并非 AI 生成后重新打包（不要带 --ai）"
        .to_owned())
}

/// `--execute` 硬闸：有 `high-risk` 命中就在开浏览器之前拒（`notice` 级只警告）。
fn execute_copy_risk_gate(plan: &DouyinPlan) -> Result<(), String> {
    if plan.copy_risk_high.is_empty() {
        return Ok(());
    }
    Err(format!(
        "合规包命中 {} 处广告法高危词（{}）：`douyin-publish --execute` 在开浏览器之前拒，\
         请先改文案再重新打包（`douyin-package`），或人工在抖音创作者后台手动发表。",
        plan.copy_risk_high.len(),
        list_copy_risk_findings(&plan.copy_risk_high)
    ))
}

/// 发布前重扫真正要填进表单的字：`checks.json.passed` 只证明打包那一刻干净，
/// 打包后往 `caption.txt` 或标题里补「加微信 / 收款码 / 裸域名」不能靠旧快照放行。
fn ensure_live_copy_has_no_forbidden(title: &str, caption: &str) -> Result<(), String> {
    let mut hits = crate::douyin_package::forbidden_hits(caption);
    for hit in crate::douyin_package::forbidden_hits(title) {
        if !hits.contains(&hit) {
            hits.push(hit);
        }
    }
    if hits.is_empty() {
        return Ok(());
    }
    Err(format!(
        "发布前重扫实际文案命中 {} 处硬禁词（{}）：文案与打包时检查不一致，\
         请修改后重新运行 douyin-package，不要打包后手改包内文件",
        hits.len(),
        hits.iter().take(5).cloned().collect::<Vec<_>>().join("、")
    ))
}

/// 只从 `douyin-package` 的产物派生填表计划；读文件、做硬门禁，不联网、不登录。
pub fn plan_from_package(package: &Path) -> Result<DouyinPlan, String> {
    let manifest_path = package.join("manifest.json");
    let manifest_raw = std::fs::read_to_string(&manifest_path)
        .map_err(|e| format!("找不到合规包 {}：{e}", manifest_path.display()))?;
    let manifest: Value =
        serde_json::from_str(&manifest_raw).map_err(|e| format!("manifest.json 解析失败：{e}"))?;

    // 只接受本工具产出的包。
    if manifest["schema"].as_str() != Some("douyin-package/v1") {
        return Err("不是 douyin-package/v1 合规包，拒绝填表".to_owned());
    }
    if manifest["publish_action"].as_str() != Some("none") {
        return Err("publish_action 不是 none，拒绝重复填表".to_owned());
    }

    let checks_path = package.join("checks.json");
    let checks_raw = std::fs::read_to_string(&checks_path)
        .map_err(|e| format!("找不到 {}：{e}", checks_path.display()))?;
    let checks: Value =
        serde_json::from_str(&checks_raw).map_err(|e| format!("checks.json 解析失败：{e}"))?;
    if checks["passed"].as_bool() != Some(true) {
        return Err("checks.json passed != true（有硬禁词命中），拒绝填表".to_owned());
    }
    if checks["forbidden_is_hard_gate"].as_bool() != Some(true) {
        return Err("checks.json 缺少 forbidden_is_hard_gate=true，拒绝填表".to_owned());
    }

    let title = manifest["title"].as_str().unwrap_or("").to_owned();
    if title.trim().is_empty() || title == "请在此填写标题" {
        return Err("合规包没有真实标题（仍是占位），拒绝填表".to_owned());
    }
    let title_chars = title.trim().chars().count();
    if title_chars > crate::douyin_package::TITLE_PLATFORM_LIMIT {
        return Err(format!(
            "标题 {title_chars} 个字符，超过抖音上限 {}（平台提示「标题内容仅支持20 个字符」），拒绝填表：{title}",
            crate::douyin_package::TITLE_PLATFORM_LIMIT
        ));
    }
    let caption = std::fs::read_to_string(package.join("caption.txt"))
        .map_err(|e| format!("读取 caption.txt 失败：{e}"))?
        .trim()
        .to_owned();
    ensure_live_copy_has_no_forbidden(&title, &caption)?;
    // 话题合计硬门（2027-01-01 快手同款坑的同构防守）：caption 自带 #话题 行会与
    // tags 追加行叠加，最终填进描述框的话题合计超限在点发布时才被平台打回。
    crate::tag_budget::ensure_topic_budget(&caption, crate::douyin_package::MAX_TAGS, "抖音")?;
    let tags: Vec<String> = manifest["tags"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    let music = manifest["music"]
        .as_str()
        .map(str::trim)
        .filter(|m| !m.is_empty())
        .map(str::to_owned);
    let ai_declaration_required = checks["ai_declaration_required"].as_bool().unwrap_or(false);
    let copy_risk_high = collect_copy_risk_high(&checks, &title, &caption);

    let mut images = Vec::new();
    let mut videos = Vec::new();
    if let Some(assets) = manifest["assets"].as_array() {
        for entry in assets {
            let Some(rel) = entry["path"].as_str() else {
                continue;
            };
            let joined = package.join(rel);
            if !joined.exists() {
                return Err(format!("合规包缺少素材 {rel}，拒绝填表"));
            }
            // CDP DOM.setFileInputFiles 收到相对路径会挂死（真机 2026-12-17 踩过），
            // 这里统一转成绝对路径再交给浏览器。
            let full = std::fs::canonicalize(&joined).unwrap_or(joined);
            match entry["kind"].as_str() {
                Some("image") => images.push(full),
                Some("video") => videos.push(full),
                _ => {}
            }
        }
    }
    if images.is_empty() && videos.is_empty() {
        return Err("合规包没有任何素材，拒绝填表".to_owned());
    }

    Ok(DouyinPlan {
        package: package.to_path_buf(),
        title,
        caption,
        tags,
        music,
        images,
        videos,
        visibility_suggestion: "self",
        ai_declaration_required,
        copy_risk_high,
    })
}

/// 布局自检：只读地检查投稿页是否有上传控件（这是投稿页的可靠标志）。
/// 标题框刻意不在这里查——抖音默认停在「上传视频」tab，标题框要切图文/上传后才出现，
/// 把它当硬条件会在正确页面上误报 layout-changed（真机 2026-12-15 踩过）。
/// 纯函数（输入是 DOM 快照文本），可以在不打开浏览器的情况下测。
pub fn layout_selfcheck(dom: &str) -> Result<(), String> {
    let has_file = dom.contains("type=\"file\"") || dom.contains("type='file'");
    if has_file {
        Ok(())
    } else {
        Err(format!("layout-changed：缺少 {}", "文件上传 input"))
    }
}

/// 判定页面上的按钮文案是不是「发布」而不是「存草稿」。
/// 这是防误发的硬闸：草稿类文案命中一律返回 false。
pub fn is_publish_button(text: &str) -> bool {
    let lower = text.to_lowercase();
    if DRAFT_BUTTON_TEXTS
        .iter()
        .any(|d| lower.contains(&d.to_lowercase()))
    {
        return false;
    }
    PUBLISH_BUTTON_TEXTS
        .iter()
        .any(|p| lower.contains(&p.to_lowercase()))
}

/// 诊断模式：诊断的价值在留现场——先截图、打印 URL/登录态/正文片段，再自检。
/// 未登录时如实报未登录，不误报 layout-changed（两者处置完全不同）。
async fn run_probe(
    page: &Page,
    plan: DouyinPlan,
    log_dir: &Path,
    logged_in: bool,
) -> Result<DouyinReport, String> {
    std::fs::create_dir_all(log_dir).ok();
    cdp::shot(page, &log_dir.join("probe.png")).await;
    let url = page.url().await.ok().flatten().unwrap_or_default();
    let body = body_text(page).await;
    println!("[probe] URL={url}");
    println!("[probe] logged_in={logged_in}");
    let diag = page
        .evaluate(
            r#"(() => {
              const ins = [];
              const walk = (r) => {
                let a; try { a = r.querySelectorAll('*'); } catch (e) { return; }
                for (const e of a) {
                  if (e.tagName === 'INPUT' && e.type === 'file') {
                    ins.push({ accept: e.accept || '', vis: e.offsetParent !== null, html: e.outerHTML.slice(0, 200) });
                  }
                  if (e.shadowRoot) walk(e.shadowRoot);
                }
              };
              walk(document);
              const btns = [...document.querySelectorAll('button,div,span,a')]
                .filter(e => (e.textContent || '').trim() === '上传视频')
                .map(e => e.tagName + '|' + e.outerHTML.slice(0, 200));
              return JSON.stringify({ inputs: ins, frames: window.frames.length, btns: btns.slice(0, 3) });
            })()"#,
        )
        .await
        .ok()
        .and_then(|v| v.value().and_then(|x| x.as_str().map(str::to_owned)))
        .unwrap_or_default();
    println!("[probe] diag={diag}");
    println!(
        "[probe] body(前300字)={}",
        body.chars().take(300).collect::<String>()
    );
    if !logged_in {
        return Ok(probe_report(plan, log_dir, false));
    }
    let ready = wait_for_editor(page).await;
    let dom = dom_snapshot(page).await;
    println!(
        "[probe] editor_ready={ready}, dom_selfcheck={:?}",
        layout_selfcheck(&dom)
    );
    Ok(probe_report(plan, log_dir, true))
}

/// probe 模式的回执：不填、不发，只留下一张现场截图。
fn probe_report(plan: DouyinPlan, log_dir: &Path, logged_in: bool) -> DouyinReport {
    DouyinReport {
        plan,
        mode: "probe".to_owned(),
        screenshot: Some(log_dir.join("probe.png")),
        publish_button_text: None,
        logged_in,
        verified_state: None,
    }
}

/// 命令入口。默认只规划不打开浏览器；`execute` 打开浏览器并填表，但仍停在发布前；
/// 只有 `confirm_publish` 才允许进入"点发布"分支（且回执永远不虚报 Published）。
pub fn run_douyin_publish(
    package: &Path,
    execute: bool,
    confirm_publish: bool,
    probe: bool,
    headed: bool,
) -> Result<DouyinReport, String> {
    let plan = plan_from_package(package)?;
    if !execute && !probe {
        return Ok(DouyinReport {
            plan,
            mode: "preview".to_owned(),
            screenshot: None,
            publish_button_text: None,
            logged_in: false,
            verified_state: None,
        });
    }
    if execute {
        execute_ai_declaration_gate(&plan)?;
        execute_copy_risk_gate(&plan)?;
    }

    // 截图存证目录：跟合规包同级的 publish-log/，与小红书证据链同纪律。
    let log_dir = plan.package.join("publish-log");
    cdp::run(async move {
        let (mut browser, page) = open_page(headed).await?;
        // 整个流程包进内部 async 块：不论成功/失败/提前返回，都要走到下面的优雅关闭。
        // 直接 drop Browser 会 kill Chrome，登录 cookie 来不及刷盘，下次又变未登录、逼着重复扫码。
        let outcome: Result<DouyinReport, String> = async {
        let _ = page.goto(CREATOR_UPLOAD_URL).await;
        cdp::sleep_ms(1_500).await;

        let mut logged_in = douyin_logged_in(&page).await;
        // profile 的 cookie 偶尔会被平台/浏览器清掉（2026-12-30 实测关闭后 sessionid 消失）。
        // 扫过一次码就落盘 douyin-session.json，之后先用它恢复，不让本人重复扫码。
        if !logged_in && restore_douyin_session(&browser, &page).await {
            logged_in = true;
            println!("  ✅ 已从 douyin-session.json 恢复抖音登录态（无需扫码）");
        }
        if probe {
            if logged_in {
                let _ = save_douyin_session(&browser).await;
            }
            return run_probe(&page, plan, &log_dir, logged_in).await;
        }

        // 未登录：headless 下没有窗口可扫，直接提示加 --headed；有头则等本人扫码。
        if !logged_in {
            if !headed {
                return Err(
                    "未检测到抖音登录态：headless 模式无法扫码登录，请加 --headed 重新运行登录一次"
                        .to_owned(),
                );
            }
            println!("▶ 请在打开的浏览器里扫码登录抖音创作者中心…");
            let waited = wait_logged_in(&page, cdp::login_wait_secs()).await;
            if waited.is_empty() {
                return Err(cdp::login_timeout_message(cdp::login_wait_secs()));
            }
            println!("✓ 登录成功，继续填表。");
        }
        let saved_count = save_douyin_session(&browser).await;
        if saved_count == 0 {
            eprintln!("  ⚠ 抖音登录态未能写入 douyin-session.json，下次可能还要扫码");
        } else {
            println!("  · 已保存 {saved_count} 条抖音登录 cookie（下次无需扫码）");
        }

        // 等 SPA 上传控件就绪（DOM API 判定，不靠可能被截断的 innerHTML 字符串）。
        // 缺控件就报 layout-changed 并留现场，不硬点。
        let ready = wait_for_editor(&page).await;
        std::fs::create_dir_all(&log_dir).ok();
        cdp::shot(&page, &log_dir.join("00_before_fill.png")).await;
        println!(
            "[execute] editor_ready={ready}, url={}",
            page.url().await.ok().flatten().unwrap_or_default()
        );
        if !ready {
            return Err(format!(
                "layout-changed：投稿页 30s 内未出现文件上传 input；现场截图 {}/00_before_fill.png",
                log_dir.display()
            ));
        }

        // 切图文 tab → 上传图片 → 填标题/正文 → 自主声明/标签，全程截图存证。
        fill_form(&page, &plan, &log_dir).await?;
        apply_post_settings(&page, &plan, &log_dir).await;

        // 默认终点：停在发布前，截图 + PackageReady 回执，绝不点发布。
        if !confirm_publish {
            return Ok(DouyinReport {
                plan,
                mode: "filled".to_owned(),
                screenshot: Some(log_dir.join("02_after_body.png")),
                publish_button_text: None,
                logged_in: true,
                verified_state: None,
            });
        }

        // ---- 以下仅在显式 --confirm-publish 时执行：公开动作 ----
        let (button_text, verified) = publish_and_verify(&page, &plan, &log_dir).await?;
        Ok(DouyinReport {
            plan,
            mode: "published-pending-review".to_owned(),
            screenshot: Some(log_dir.join("05_verify_content.png")),
            publish_button_text: button_text,
            logged_in: true,
            verified_state: Some(verified),
        })
        }
        .await;
        // 先请 Chrome 自己退出（Browser.close），再等进程结束，让 Cookie 库落盘。
        let _ = browser.close().await;
        let _ = tokio::time::timeout(Duration::from_secs(10), browser.wait()).await;
        outcome
    })
}

/// 切图文 tab → 上传图片 → 填标题/正文，每步截图存证。不点发布。
async fn fill_form(page: &Page, plan: &DouyinPlan, log_dir: &Path) -> Result<(), String> {
    if !plan.videos.is_empty() {
        return fill_video_form(page, plan, log_dir).await;
    }
    let tf = std::time::Instant::now();
    let switched = click_first_visible_text(page, NOTE_MODE_LABELS).await;
    println!(
        "  · {}（click {:?}）",
        if switched {
            "已切到图文发布"
        } else {
            "图文 tab 未命中，按当前页面继续"
        },
        tf.elapsed()
    );
    // 切换图文 tab 后上传 input 是异步渲染的：偶发 1s 内还没出现（真机 2026-12-17 踩过），
    // 轮询等它真的就绪，别靠固定 sleep 抢跑。
    let ready = wait_image_input_ready(page, 20).await;
    println!("  · 图片上传控件就绪={ready}（{:?}）", tf.elapsed());

    if plan.images.is_empty() {
        return Err("抖音图文包没有图片素材，拒绝空表单投稿".to_owned());
    }
    // 等全部图片上传完：成功看正向完成标志，失败（真实机见「01.jpg 上传失败，重新上传」）
    // 会点「重新上传」重试最多 2 次。未完成就点发布会被抖音静默拒绝，所以未完成直接报错。
    let uploaded = upload_with_retry(page, &plan.images).await;
    cdp::shot(page, &log_dir.join("01_after_upload.png")).await;
    println!(
        "  · 图片上传{}（{} 张）",
        if uploaded { "完成" } else { "未完成" },
        plan.images.len()
    );
    if !uploaded {
        return Err(
            "图片上传未完成（上传失败/超时），未点发布；现场见 01_after_upload.png".to_owned(),
        );
    }

    if !fill_first(page, TITLE_SELECTORS, &plan.title).await {
        return Err("找不到标题输入框（layout-changed），未点发布".to_owned());
    }
    // 正文只填「不含话题行」的部分：话题要用联想确认成真标签，不能当纯文本贴进去。
    // 必须逐段 InsertText + 真实回车键：整段文本连 `\n` 一起塞进去时编辑器文本框看似正常，
    // 但手机预览会在段间渲染出字面 `*`（真机 2026-12-17 踩过）。
    let body = strip_leading_title(&plan.caption, &plan.title);
    let body_plain = strip_tag_line(&body, &plan.tags);
    if !fill_body_paragraphs(page, BODY_SELECTORS, &body_plain).await {
        return Err("找不到正文输入框（layout-changed），未点发布".to_owned());
    }
    // 逐个把 #话题 确认为真标签（只碰话题，不碰位置标签——避免暴露拍摄地）。
    for tag in &plan.tags {
        confirm_topic(page, tag).await;
    }
    cdp::shot(page, &log_dir.join("02_after_body.png")).await;
    Ok(())
}

/// 视频投稿（2026-12-18 真机校准）：默认「发布视频」tab 上传 mp4 → 等跳转作品发布编辑页。
async fn fill_video_form(page: &Page, plan: &DouyinPlan, log_dir: &Path) -> Result<(), String> {
    let Some(video) = plan.videos.first() else {
        return Err("视频包没有视频素材，拒绝空表单投稿".to_owned());
    };
    upload_video(page, video).await?;
    cdp::shot(page, &log_dir.join("01_after_upload.png")).await;
    // 上传后平台要做预审并切到作品发布编辑页（出现「作品描述」）；逐步打印现场便于校准。
    let mut last_url = String::new();
    for i in 0..120 {
        cdp::sleep_ms(1_000).await;
        let url = page.url().await.ok().flatten().unwrap_or_default();
        let body = body_text(page).await;
        if url != last_url || i % 5 == 0 {
            println!(
                "  · 上传等待 {i}s url={url} body={}",
                body.chars()
                    .take(100)
                    .collect::<String>()
                    .replace('\n', " ")
            );
            last_url = url;
        }
        if body.contains("上传失败") {
            return Err(format!(
                "视频上传失败，未发布；现场 {}/01_after_upload.png",
                log_dir.display()
            ));
        }
        if body.contains("作品描述") || body.contains("作品标题") {
            break;
        }
    }
    // 等上传/解析真正完成：这些是上传中的标记，消失后才可填表/发布。
    let mut uploaded = false;
    for _ in 0..180 {
        let body = body_text(page).await;
        if body.contains("上传失败") {
            return Err(format!(
                "视频上传失败，未发布；现场 {}/01_after_upload.png",
                log_dir.display()
            ));
        }
        if !body.contains("取消上传")
            && !body.contains("文件解析中")
            && !body.contains("上传过程中请不要删除")
        {
            uploaded = true;
            break;
        }
        cdp::sleep_ms(1_000).await;
    }
    if !uploaded {
        return Err("视频上传/解析 180s 未完成，未发布".to_owned());
    }
    println!("  · 视频上传/解析完成");
    cdp::sleep_ms(1_000).await;

    if !fill_first(page, VIDEO_TITLE_SELECTORS, &plan.title).await {
        return Err("找不到视频标题输入框（layout-changed），未发布".to_owned());
    }
    // 描述只填正文（去掉标题行与话题行）；话题随后逐个用联想确认成真标签。
    let body_plain = strip_tag_line(&strip_leading_title(&plan.caption, &plan.title), &plan.tags);
    if !fill_body_paragraphs(page, VIDEO_BODY_SELECTORS, &body_plain).await {
        return Err("找不到视频描述输入框（layout-changed），未发布".to_owned());
    }
    for tag in &plan.tags {
        confirm_topic(page, tag).await;
    }
    cdp::shot(page, &log_dir.join("02_after_body.png")).await;
    Ok(())
}

/// 视频上传 input 打标记（与图片同构：只标记不提交，accept 必须匹配视频）。
fn mark_video_upload_js(selectors: &[&str]) -> String {
    let sels = serde_json::to_string(selectors).unwrap_or_else(|_| "[]".to_owned());
    format!(
        r#"(() => {{
      const VIDEO = /video\/|\.(mp4|mov|m4v|avi|mkv|flv|wmv|webm)/i;
      const SELS = {sels};
      const roots = [];
      const walk = (r) => {{ roots.push(r); let a; try {{ a = r.querySelectorAll('*'); }} catch(e) {{ return; }}
        for (let i=0;i<a.length;i++) if (a[i].shadowRoot) walk(a[i].shadowRoot); }};
      walk(document);
      let best = null;
      for (const r of roots) {{
        for (const sel of SELS) {{
          for (const el of r.querySelectorAll(sel)) {{
            if (el.offsetParent === null) continue;
            const acc = el.getAttribute('accept') || '';
            if (acc && !VIDEO.test(acc)) continue;
            el.setAttribute('data-moonpub-upload', '1');
            if (!best) best = acc;
          }}
        }}
      }}
      return best === null ? '' : ('ok:' + best);
    }})()"#
    )
}

/// 上传视频：JS 标记视频 input → CDP DOM.setFileInputFiles。
async fn upload_video(page: &Page, file: &Path) -> Result<(), String> {
    let mark = tokio::time::timeout(
        Duration::from_millis(CDP_CALL_TIMEOUT_MS),
        page.evaluate(mark_video_upload_js(VIDEO_INPUT_SELECTORS)),
    )
    .await
    .ok()
    .and_then(|r| r.ok())
    .and_then(|v| v.value().and_then(|x| x.as_str().map(str::to_owned)))
    .unwrap_or_default();
    if !mark.starts_with("ok:") {
        return Err(format!(
            "发布页没有可见的视频上传 input（标记={mark}）；未填、未发布"
        ));
    }
    let doc = match tokio::time::timeout(
        Duration::from_millis(CDP_CALL_TIMEOUT_MS),
        page.execute(GetDocumentParams::builder().depth(0).pierce(true).build()),
    )
    .await
    {
        Ok(Ok(d)) => d,
        Ok(Err(e)) => return Err(format!("DOM.getDocument: {e}")),
        Err(_) => return Err("DOM.getDocument 超时".to_owned()),
    };
    let query = match tokio::time::timeout(
        Duration::from_millis(CDP_CALL_TIMEOUT_MS),
        page.execute(QuerySelectorParams::new(
            doc.result.root.node_id,
            "input[data-moonpub-upload='1']",
        )),
    )
    .await
    {
        Ok(Ok(q)) => q,
        Ok(Err(e)) => return Err(format!("查询视频 file input: {e}")),
        Err(_) => return Err("查询视频 file input 超时".to_owned()),
    };
    let params = SetFileInputFilesParams::builder()
        .files(vec![file.to_string_lossy().into_owned()])
        .node_id(query.result.node_id)
        .build()
        .map_err(|e| e.to_string())?;
    match tokio::time::timeout(
        Duration::from_millis(CDP_CALL_TIMEOUT_MS),
        page.execute(params),
    )
    .await
    {
        Ok(Ok(_)) => Ok(()),
        Ok(Err(e)) => Err(format!("上传视频: {e}")),
        Err(_) => Err("上传视频超时（页面可能已崩溃）；未填、未发布".to_owned()),
    }
}

/// 去掉正文末尾的话题行（话题改为用联想确认成真标签，不留在纯文本里）。
fn strip_tag_line(body: &str, tags: &[String]) -> String {
    if tags.is_empty() {
        return body.to_owned();
    }
    let tag_line = tags
        .iter()
        .map(|t| format!("#{}", t.trim_start_matches('#')))
        .collect::<Vec<_>>()
        .join(" ");
    body.replace(&format!("\n\n{tag_line}"), "")
        .replace(&tag_line, "")
        .trim_end()
        .to_owned()
}

/// 确认一个话题成真标签：聚焦正文编辑器 → 光标到末尾 → 输入 #话题 → 点联想候选。
/// 任一步找不到就跳过（话题留在正文里也不影响发布，只是不成标签），绝不硬点。
/// 聚焦正文编辑器并把光标移到内容末尾。编辑器可能没有 data-placeholder
/// （真机 2026-12-16 踩过：只用 `[data-placeholder*="描述"]` 匹配不到，话题静默丢失），
/// 按 `fill_first` 同样的候选优先级逐个找第一个可见元素。
fn focus_body_editor_js(selectors: &[&str]) -> String {
    let sels = serde_json::to_string(selectors).unwrap_or_else(|_| "[]".to_owned());
    format!(
        r#"(() => {{
          const SELS = {sels};
          for (const sel of SELS) {{
            const e = [...document.querySelectorAll(sel)].find(x => x.getBoundingClientRect().width > 0);
            if (!e) continue;
            e.focus();
            try {{
              const r = document.createRange();
              r.selectNodeContents(e);
              r.collapse(false);
              const s = window.getSelection();
              s.removeAllRanges();
              s.addRange(r);
            }} catch (_) {{}}
            return true;
          }}
          return false;
        }})()"#
    )
}

/// 确认一个话题成真标签：聚焦正文编辑器 → 光标到末尾 → 输入 #话题 → 点联想候选。
/// 任一步找不到就打印跳过（话题留在正文里也不影响发布，只是不成标签），绝不硬点。
async fn confirm_topic(page: &Page, tag: &str) {
    let clean = tag.trim_start_matches('#');
    if clean.is_empty() {
        return;
    }
    let focused = page
        .evaluate(focus_body_editor_js(BODY_SELECTORS).as_str())
        .await
        .ok()
        .and_then(|v| v.value().and_then(|b| b.as_bool()))
        .unwrap_or(false);
    if !focused {
        println!("    · 话题 #{clean}：未找到正文编辑器，跳过");
        return;
    }
    cdp::sleep_ms(200).await;
    // 分两步输入「#」+ 话题名（模拟逐字输入，触发抖音的话题联想下拉）。
    let _ = page.execute(InsertTextParams::new(" #".to_owned())).await;
    cdp::sleep_ms(150).await;
    let _ = page.execute(InsertTextParams::new(clean.to_owned())).await;
    // 等联想候选出现并点选（最多约 3s）；点中即转成真标签。
    let mut clicked = false;
    for _ in 0..6 {
        cdp::sleep_ms(500).await;
        if click_exact_visible_text_in(page, TOPIC_SUGGESTION_SELECTOR, clean).await {
            clicked = true;
            break;
        }
    }
    println!(
        "    · 话题 #{clean} {}",
        if clicked {
            "已成标签"
        } else {
            "未识别（留作文本）"
        }
    );
    cdp::sleep_ms(400).await;
}

/// 在指定选择器里点文案精确匹配的可见元素（话题联想候选用）。
async fn click_exact_visible_text_in(page: &Page, selector: &str, label: &str) -> bool {
    let sel_js = cdp::js_str(selector);
    let label_js = cdp::js_str(label);
    let raw = page
        .evaluate(format!(
            "(() => {{ const els=[...document.querySelectorAll({sel_js})];\
             const e=els.find(x=>x.getBoundingClientRect().width>0 && (x.textContent||'').trim()==={label_js});\
             if(!e) return ''; e.scrollIntoView({{block:'center',behavior:'instant'}}); const r=e.getBoundingClientRect();\
             return JSON.stringify({{x:r.x+r.width/2,y:r.y+r.height/2}}); }})()"
        ))
        .await
        .ok()
        .and_then(|v| v.value().and_then(|x| x.as_str().map(str::to_owned)))
        .unwrap_or_default();
    if raw.is_empty() {
        return false;
    }
    let p: serde_json::Value = serde_json::from_str(&raw).unwrap_or_default();
    let (Some(x), Some(y)) = (p["x"].as_f64(), p["y"].as_f64()) else {
        return false;
    };
    page.click(Point { x, y }).await.is_ok()
}

/// 填表后的发布设置：自主声明 → 选择音乐 → 关联热点 → 添加合集。
/// 都是发布**质量项**不是硬门禁：任一步找不到控件就打印提示并跳过，不阻断发布、不硬点。
/// 标签在 fill_form 里已随正文用联想确认，这里不碰位置标签（隐私红线）。
async fn apply_post_settings(page: &Page, plan: &DouyinPlan, log_dir: &Path) {
    set_self_declaration(page).await;
    set_music(page, plan.music.as_deref()).await;
    set_hot_topic(page, plan).await;
    set_collection(page).await;
    // 合集下拉选择后弹层可能仍开着，点一下无副作用的表单标题把它收起。
    let _ = click_exact_visible_text_in(page, "*", "基础信息").await;
    cdp::sleep_ms(300).await;
    // 封面不点「编辑封面」：那会导航到独立的 poster 页并卸载填好的表单，
    // 默认封面本来就是第一张图（本包即 01 封面卡），没必要冒丢表单的风险。
    cdp::shot(page, &log_dir.join("02b_settings.png")).await;
}

/// 自主声明：点开下拉 → 选「内容均为个人观点或见解」→ 确定。
/// 平台无字面「原创」选项；该项由本人 2026-12-15 明确选择。不认「AI生成/虚构演绎」，
/// 既不替内容乱定性，也不碰「无需添加」之外的默认。全程可见文本定位，CDP 可信点击。
async fn set_self_declaration(page: &Page) {
    // 点开「请选择自主声明」下拉。
    let opened =
        click_exact_visible_text_in(page, "div[class*='selectText']", "请选择自主声明").await;
    if !opened {
        println!("  · 自主声明：未找到下拉入口，跳过");
        return;
    }
    cdp::sleep_ms(2_000).await;
    // 弹窗里点目标项（个人观点或见解）。radio 文案在 span 里，用任意元素精确匹配。
    let picked = click_exact_visible_text_in(page, "*", SELF_DECLARATION_TARGET).await;
    if !picked {
        // 诊断：列出可见声明选项，便于真机改版后校准（不硬点）。
        let opts = page.evaluate(
            "(() => [...document.querySelectorAll('*')].filter(e=>e.children.length===0\
             && e.getBoundingClientRect().width>0 && /声明|AI生成|观点|虚构|转载|营销/.test((e.textContent||'')))\
             .map(e=>(e.textContent||'').trim()).filter(t=>t).slice(0,10).join(' | '))()",
        ).await.ok().and_then(|v| v.into_value::<String>().ok()).unwrap_or_default();
        println!("  · 自主声明：未找到「{SELF_DECLARATION_TARGET}」，跳过；可见选项=[{opts}]");
        return;
    }
    cdp::sleep_ms(500).await;
    // 点弹窗「确定」（限定 primary 按钮，避免误点别的确定）。
    let confirmed = click_exact_visible_text_in(page, "button", "确定").await;
    // 等弹窗关闭动画结束，否则紧接着的下一次点击会被残留遮罩吞掉（真机 2026-12-16 踩过）。
    cdp::sleep_ms(900).await;
    println!(
        "  · 自主声明：{SELF_DECLARATION_TARGET} {}",
        if confirmed {
            "已选"
        } else {
            "选中但未确认"
        }
    );
}

/// 解析 JS 返回的 `{x,y}` JSON 坐标。
fn parse_xy(raw: &str) -> Option<(f64, f64)> {
    let v: serde_json::Value = serde_json::from_str(raw).ok()?;
    Some((v["x"].as_f64()?, v["y"].as_f64()?))
}

/// 点当前下拉里可见的 `.semi-select-option`（exact=true 精确匹配，否则包含 needle）。
async fn click_select_option(page: &Page, needle: &str, exact: bool) -> bool {
    let n = cdp::js_str(needle);
    let raw = page
        .evaluate(format!(
            r#"(() => {{
              const n = {n};
              const exact = {exact};
              const opts = [...document.querySelectorAll('.semi-select-option')].filter(e => {{
                if (e.getBoundingClientRect().width <= 0) return false;
                const t = (e.textContent||'').trim();
                return exact ? t === n : t.includes(n);
              }});
              if (!opts.length) return '';
              const hit = opts[0];
              hit.scrollIntoView({{block:'center',behavior:'instant'}});
              const r = hit.getBoundingClientRect();
              return JSON.stringify({{x:r.x+r.width/2, y:r.y+r.height/2}});
            }})()"#
        ))
        .await
        .ok()
        .and_then(|v| v.value().and_then(|x| x.as_str().map(str::to_owned)))
        .unwrap_or_default();
    let Some((x, y)) = parse_xy(&raw) else {
        return false;
    };
    page.click(Point { x, y }).await.is_ok()
}

/// 定位音乐搜索结果里与关键词精确匹配的歌名行（否则取第一个可见项）。
/// 真机歌名是 `div[class*='song-name']`（2026-12-16 实测，不是 span）。
async fn locate_music_result(page: &Page, query: &str) -> Option<(String, f64, f64)> {
    let q = cdp::js_str(query);
    let js = format!(
        r#"(() => {{
          const q = {q};
          const names = [...document.querySelectorAll("div[class*='song-name'],span[class*='song-name']")]
            .filter(e => e.getBoundingClientRect().width > 0);
          if (!names.length) return '';
          const pick = names.find(e => (e.textContent||'').trim() === q) || names[0];
          pick.scrollIntoView({{block:'center',behavior:'instant'}});
          const r = pick.getBoundingClientRect();
          return JSON.stringify({{name:(pick.textContent||'').trim(), x:r.x+r.width/2, y:r.y+r.height/2}});
        }})()"#
    );
    let raw = page
        .evaluate(js.as_str())
        .await
        .ok()
        .and_then(|v| v.value().and_then(|x| x.as_str().map(str::to_owned)))
        .unwrap_or_default();
    if raw.is_empty() {
        return None;
    }
    let v: serde_json::Value = serde_json::from_str(&raw).ok()?;
    Some((
        v["name"].as_str().unwrap_or_default().to_owned(),
        v["x"].as_f64()?,
        v["y"].as_f64()?,
    ))
}

/// 关闭音乐侧抽屉（还开着时点右上角关闭按钮）；已经关了则 no-op。
async fn close_sidesheet(page: &Page) {
    let raw = page
        .evaluate(
            r#"(() => {
              const b = document.querySelector('.semi-sidesheet-inner button.semi-sidesheet-close');
              if (!b || b.getBoundingClientRect().width === 0) return '';
              b.scrollIntoView({block:'center',behavior:'instant'});
              const r = b.getBoundingClientRect();
              return JSON.stringify({x:r.x+r.width/2, y:r.y+r.height/2});
            })()"#,
        )
        .await
        .ok()
        .and_then(|v| v.value().and_then(|x| x.as_str().map(str::to_owned)))
        .unwrap_or_default();
    if let Some((x, y)) = parse_xy(&raw) {
        let _ = page.click(Point { x, y }).await;
        cdp::sleep_ms(600).await;
    }
}

/// 等音乐抽屉的搜索框出现并聚焦（抽屉打开后异步渲染）。最多等约 6 秒。
async fn focus_music_search_input(page: &Page) -> bool {
    for _ in 0..12 {
        cdp::sleep_ms(500).await;
        let ready = page
            .evaluate(
                "(() => { const e=[...document.querySelectorAll(\"input[placeholder*='搜索音乐']\")]\
                 .find(e=>e.getBoundingClientRect().width>0); if(!e) return false; e.focus(); return true; })()",
            )
            .await
            .ok()
            .and_then(|v| v.value().and_then(|b| b.as_bool()))
            .unwrap_or(false);
        if ready {
            return true;
        }
    }
    false
}

/// 打开音乐抽屉并等搜索框就绪（「选择音乐」入口被弹窗动画遮罩时最多重点一次）。
async fn open_music_drawer(page: &Page) -> bool {
    for attempt in 0..2 {
        if attempt > 0 {
            cdp::sleep_ms(800).await;
        }
        if !click_exact_visible_text_in(page, "span[class*='action']", "选择音乐").await {
            if attempt == 0 {
                println!("  · 音乐：未找到「选择音乐」入口，跳过");
                return false;
            }
            continue;
        }
        if focus_music_search_input(page).await {
            return true;
        }
    }
    println!("  · 音乐：抽屉搜索框未出现，跳过");
    false
}

/// 点中某首结果并点「使用」，再关闭抽屉，按真实结果打印。
async fn use_music_result(page: &Page, name: &str, x: f64, y: f64) {
    let _ = page.click(Point { x, y }).await;
    cdp::sleep_ms(1_500).await;
    let used = click_exact_visible_text_in(page, ".semi-sidesheet-inner *", "使用").await;
    cdp::sleep_ms(1_500).await;
    close_sidesheet(page).await;
    println!(
        "  · 音乐：已选「{name}」{}",
        if used {
            ""
        } else {
            "（未点中「使用」）"
        }
    );
}

/// 在抽屉里等第一首可见歌曲（不搜索时它就是默认推荐/热门列表）。
async fn first_visible_music(page: &Page) -> Option<(String, f64, f64)> {
    for _ in 0..8 {
        cdp::sleep_ms(500).await;
        if let Some(t) = locate_music_result(page, "").await {
            return Some(t);
        }
    }
    None
}

/// 选择音乐：搜索词来自 `MOONPUB_DOUYIN_MUSIC` 或包内按内容选的 `manifest.music`
/// （用户 2026-12-16：音乐应该根据内容来，或者选择热门音乐）。
/// 有搜索词就搜索匹配歌名；没有搜索词，或搜不到时，从默认/热门列表选第一首可见歌曲；
/// 列表也没有才留空关闭抽屉，不硬选。
async fn set_music(page: &Page, music: Option<&str>) {
    let query = env_or("MOONPUB_DOUYIN_MUSIC", music.unwrap_or(""))
        .trim()
        .to_owned();
    if !open_music_drawer(page).await {
        return;
    }
    if !query.is_empty() {
        let _ = page.execute(InsertTextParams::new(query.clone())).await;
        for _ in 0..20 {
            cdp::sleep_ms(1_000).await;
            if let Some((name, x, y)) = locate_music_result(page, &query).await {
                use_music_result(page, &name, x, y).await;
                return;
            }
        }
        println!("  · 音乐：搜索「{query}」无结果，改从默认/热门列表选");
        // 清空受控搜索框（原生 setter + input 事件）退回默认/热门列表。
        let _ = page
            .evaluate(
                r#"(() => {
                  const e = [...document.querySelectorAll("input[placeholder*='搜索音乐']")]
                    .find(x => x.getBoundingClientRect().width > 0);
                  if (!e) return false;
                  const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
                  set.call(e, '');
                  e.dispatchEvent(new Event('input', { bubbles: true }));
                  return true;
                })()"#,
            )
            .await;
        cdp::sleep_ms(1_500).await;
    }
    let Some((name, x, y)) = first_visible_music(page).await else {
        println!("  · 音乐：默认/热门列表也没有可选歌曲，留空");
        close_sidesheet(page).await;
        return;
    };
    use_music_result(page, &name, x, y).await;
}

/// 聚焦「关联热点」输入框：优先 placeholder 含「热点」的可见 input；
/// 未展开时输入框还没渲染——退而找「关联热点」同行里的 input。
async fn focus_hot_topic_input(page: &Page) -> bool {
    page.evaluate(
        r#"(() => {
          let inp = [...document.querySelectorAll('input')].find(e => e.getBoundingClientRect().width > 0 && /热点/.test(e.getAttribute('placeholder')||''));
          if (!inp) {
            const label = [...document.querySelectorAll('*')].find(e => e.children.length === 0 && (e.textContent||'').trim() === '关联热点');
            if (label) {
              let p = label;
              for (let i = 0; i < 6 && p; i++) {
                p = p.parentElement;
                if (!p) break;
                const c = [...p.querySelectorAll('input')].find(e => e.getBoundingClientRect().width > 0);
                if (c) { inp = c; break; }
              }
            }
          }
          if (!inp) return false;
          inp.scrollIntoView({block:'center',behavior:'instant'});
          inp.focus();
          // 必须确认焦点真的落到热点输入框：未落到时后续 InsertText 会打到
          // 仍持有焦点的标题框（真机 2026-12-17 踩过：标题被写入 Web3 再被清空）。
          return document.activeElement === inp;
        })()"#,
    )
    .await
    .ok()
    .and_then(|v| v.value().and_then(|b| b.as_bool()))
    .unwrap_or(false)
}

/// 匹配用的归一化：只保留字母数字/CJK 并转小写（去空白与标点）。
fn hot_norm(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

fn is_cjk(c: char) -> bool {
    matches!(c as u32, 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF)
}

/// 连续的 ASCII 字母数字串（长度 >= 2、非纯数字、非英文停用词）。
fn ascii_tokens(text: &str) -> Vec<String> {
    const STOP: &[&str] = &[
        "the", "and", "for", "with", "from", "this", "that", "are", "you", "how", "what", "https",
        "http", "www", "com", "html",
    ];
    let mut out = Vec::new();
    let mut cur = String::new();
    for c in text.chars().chain(std::iter::once(' ')) {
        if c.is_ascii_alphanumeric() {
            cur.push(c);
        } else if !cur.is_empty() {
            let tok = std::mem::take(&mut cur);
            let low = tok.to_lowercase();
            let numeric = tok.chars().all(|x| x.is_ascii_digit());
            if tok.chars().count() >= 2 && !numeric && !STOP.contains(&low.as_str()) {
                out.push(tok);
            }
        }
    }
    out
}

/// 标题里的连续中文片段：2-8 字直接作为候选，超长切成前 3 个 4 字滑窗。
fn title_cjk_chunks(title: &str) -> Vec<String> {
    let mut chunks = Vec::new();
    let mut cur = String::new();
    for c in title.chars().chain(std::iter::once(' ')) {
        if is_cjk(c) {
            cur.push(c);
        } else if !cur.is_empty() {
            let run = std::mem::take(&mut cur);
            let len = run.chars().count();
            if (2..=8).contains(&len) {
                chunks.push(run);
            } else if len > 8 {
                let chars: Vec<char> = run.chars().collect();
                for w in chars.windows(4).take(3) {
                    chunks.push(w.iter().collect());
                }
            }
        }
    }
    chunks
}

/// 两个已归一化字符串的最长公共连续子串（按字符）。
fn longest_common_substring(a: &str, b: &str) -> String {
    let ac: Vec<char> = a.chars().collect();
    let bc: Vec<char> = b.chars().collect();
    let mut prev = vec![0usize; bc.len() + 1];
    let mut best = (0usize, 0usize);
    for i in 1..=ac.len() {
        let mut cur = vec![0usize; bc.len() + 1];
        (1..=bc.len()).for_each(|j| {
            if ac[i - 1] == bc[j - 1] {
                cur[j] = prev[j - 1] + 1;
                if cur[j] > best.0 {
                    best = (cur[j], i);
                }
            }
        });
        prev = cur;
    }
    ac[best.1 - best.0..best.1].iter().collect()
}

fn push_hot_candidate(out: &mut Vec<String>, seen: &mut Vec<String>, kw: String, limit: usize) {
    let cleaned = kw.trim().trim_start_matches('#').trim().to_owned();
    let key = hot_norm(&cleaned);
    if key.is_empty() || out.len() >= limit || seen.contains(&key) {
        return;
    }
    seen.push(key);
    out.push(cleaned);
}

/// 按内容生成抖音热点搜索候选（最多 `limit` 个，去重、按相关度降序）：
/// 1) 与页面当前热点 `options` 有内容重合的：话题命中 / ASCII 词命中 /
///    归一化后公共连续子串 >= 4 字；
/// 2) 兜底内容关键词：话题 → ASCII 词 → 标题中文片段。
pub fn hot_topic_candidates(
    title: &str,
    tags: &[String],
    caption: &str,
    options: &[String],
    limit: usize,
) -> Vec<String> {
    let content = hot_norm(&format!("{title}{}{caption}", tags.join("")));
    let ascii = ascii_tokens(&format!("{title} {caption} {}", tags.join(" ")));
    let mut scored: Vec<(usize, String)> = Vec::new();
    for opt in options {
        let opt_norm = hot_norm(opt);
        if opt_norm.is_empty() {
            continue;
        }
        for tag in tags {
            let tag_norm = hot_norm(tag.trim().trim_start_matches('#'));
            let tag_len = tag_norm.chars().count();
            if tag_len >= 2 && opt_norm.contains(&tag_norm) {
                scored.push((tag_len + 6, tag.clone()));
            }
        }
        let opt_lower: Vec<String> = ascii_tokens(opt).iter().map(|t| t.to_lowercase()).collect();
        for tok in &ascii {
            if opt_lower.contains(&tok.to_lowercase()) {
                scored.push((tok.chars().count() + 5, tok.clone()));
            }
        }
        let shared = longest_common_substring(&opt_norm, &content);
        let shared_len = shared.chars().count();
        if shared_len >= 4 {
            scored.push((shared_len, shared));
        }
    }
    scored.sort_by_key(|a| std::cmp::Reverse(a.0));
    let mut out: Vec<String> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for (_, kw) in scored {
        push_hot_candidate(&mut out, &mut seen, kw, limit);
    }
    for tag in tags {
        push_hot_candidate(&mut out, &mut seen, tag.clone(), limit);
    }
    for tok in ascii {
        push_hot_candidate(&mut out, &mut seen, tok, limit);
    }
    for chunk in title_cjk_chunks(title) {
        push_hot_candidate(&mut out, &mut seen, chunk, limit);
    }
    out
}

/// 读当前可见的 `.semi-select-option` 文案（未输入时通常是平台热点榜）。
async fn read_hot_topic_options(page: &Page) -> Vec<String> {
    const JS: &str = r#"(() => {
      const opts = [...document.querySelectorAll('.semi-select-option')]
        .filter(e => e.getBoundingClientRect().width > 0)
        .map(e => (e.textContent||'').trim())
        .filter(Boolean);
      return JSON.stringify([...new Set(opts)]);
    })()"#;
    let raw = page
        .evaluate(JS)
        .await
        .ok()
        .and_then(|v| v.value().and_then(|x| x.as_str().map(str::to_owned)))
        .unwrap_or_default();
    serde_json::from_str(&raw).unwrap_or_default()
}

/// 双保险：当前焦点是否落在 placeholder 含「热点」的 INPUT 上。
async fn hot_input_focused(page: &Page) -> bool {
    page.evaluate(
        r#"(() => { const e = document.activeElement; return !!(e && e.tagName === 'INPUT' && /热点/.test(e.getAttribute('placeholder')||'')); })()"#,
    )
    .await
    .ok()
    .and_then(|v| v.value().and_then(|b| b.as_bool()))
    .unwrap_or(false)
}

/// 清空热点输入框（原生 setter + input 事件），`blur` 为真时一并失焦收起下拉。
async fn clear_hot_topic_input(page: &Page, blur: bool) -> bool {
    let blur_js = if blur { "e.blur();" } else { "" };
    let js = format!(
        r#"(() => {{
          let e = document.activeElement;
          if (!e || e.tagName !== 'INPUT' || !/热点/.test(e.getAttribute('placeholder')||'')) {{
            e = [...document.querySelectorAll('input')].find(x => x.getBoundingClientRect().width > 0 && /热点/.test(x.getAttribute('placeholder')||''));
          }}
          if (!e) return false;
          const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
          set.call(e, '');
          e.dispatchEvent(new Event('input', {{ bubbles: true }}));
          {blur_js}
          return true;
        }})()"#
    );
    page.evaluate(js)
        .await
        .ok()
        .and_then(|v| v.value().and_then(|b| b.as_bool()))
        .unwrap_or(false)
}

/// 确保焦点在热点框后输入查询词；焦点不在热点框就绝不 InsertText（避免写进标题框）。
async fn type_hot_query(page: &Page, query: &str) -> bool {
    if !focus_hot_topic_input(page).await || !hot_input_focused(page).await {
        return false;
    }
    page.execute(InsertTextParams::new(query.to_owned()))
        .await
        .is_ok()
}

/// 热点查询词：环境变量显式指定只搜该词；否则按内容生成候选（最多 3 个）。
fn hot_topic_queries(plan: &DouyinPlan, options: &[String]) -> Vec<String> {
    let override_query = std::env::var("MOONPUB_DOUYIN_HOT_TOPIC")
        .ok()
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty());
    match override_query {
        Some(q) => vec![q],
        None => hot_topic_candidates(
            &plan.title,
            &plan.tags,
            &plan.caption,
            options,
            HOT_TOPIC_MAX_ATTEMPTS,
        ),
    }
}

/// 关联热点：按内容生成候选（或 MOONPUB_DOUYIN_HOT_TOPIC 指定词），逐个输入搜索，
/// 命中就点选；都没匹配就清空留空，不硬编与内容无关的热点（用户 2026-12-20）。
async fn set_hot_topic(page: &Page, plan: &DouyinPlan) {
    if !focus_hot_topic_input(page).await {
        // 未展开的热点下拉：输入框可能还没渲染，先点占位文案展开再找。
        let _ = click_exact_visible_text_in(page, "*", "点击输入热点词").await;
        cdp::sleep_ms(800).await;
    }
    if !focus_hot_topic_input(page).await {
        println!("  · 热点：未找到可聚焦的「关联热点」输入框，跳过");
        return;
    }
    // 焦点不在热点输入框就绝不 InsertText，避免写进标题等其它输入框。
    if !hot_input_focused(page).await {
        println!("  · 热点：输入框未获得焦点，跳过（不改动其它输入框）");
        return;
    }
    let options = read_hot_topic_options(page).await;
    let queries = hot_topic_queries(plan, &options);
    if queries.is_empty() {
        println!("  · 热点：内容里提不出可用的热点关键词，留空");
        return;
    }
    let total = queries.len();
    for (idx, query) in queries.iter().enumerate() {
        if idx > 0 {
            clear_hot_topic_input(page, false).await;
            cdp::sleep_ms(500).await;
        }
        if !type_hot_query(page, query).await {
            println!(
                "  · 热点：第 {}/{total} 次无法向热点框输入「{query}」，跳过",
                idx + 1
            );
            continue;
        }
        cdp::sleep_ms(2_000).await;
        if click_select_option(page, query, false).await {
            println!(
                "  · 热点：按内容第 {}/{total} 次搜「{query}」已关联",
                idx + 1
            );
            return;
        }
        println!("  · 热点：第 {}/{total} 次搜「{query}」无匹配", idx + 1);
    }
    let cleared = clear_hot_topic_input(page, true).await;
    cdp::sleep_ms(400).await;
    // 点一下无副作用的表单标题「基础信息」让下拉收起。
    let _ = click_exact_visible_text_in(page, "*", "基础信息").await;
    println!(
        "  · 热点：热点库无与内容匹配的候选（试过：{}），{}",
        queries.join("、"),
        if cleared {
            "已清空留空"
        } else {
            "输入框已非热点框，未改动"
        }
    );
}

/// 合集选择：只有显式 `MOONPUB_DOUYIN_COLLECTION` 指名才选；否则一律保持「不选择合集」。
/// 曾经「账号只有 1 个合集就自动选它」，2026-12-30 把 Muse 图文挂进了「跑步」合集第 2 集——
/// 发布质量项不该替用户做归属决定。
fn pick_collection<'a>(candidates: &'a [&'a String], wanted: &str) -> Option<&'a String> {
    if wanted.is_empty() {
        return None;
    }
    candidates
        .iter()
        .copied()
        .find(|o| o.as_str() == wanted || o.contains(wanted))
}

/// 添加合集：合集区有两个下拉（类型「合集」+ 实际合集选择，默认「不选择合集」）。
/// 只有 `MOONPUB_DOUYIN_COLLECTION` 显式指名才选；未指定/没有合集都保持默认。
async fn set_collection(page: &Page) {
    let raw = page
        .evaluate(
            r#"(() => {
              const area = document.querySelector("div[class*='sel-area']");
              if (!area) return '';
              const sels = [...area.querySelectorAll('.semi-select')].filter(e => e.getBoundingClientRect().width > 0);
              if (sels.length < 2) return '';
              const sel = sels[1];
              sel.scrollIntoView({block:'center',behavior:'instant'});
              const r = sel.getBoundingClientRect();
              return JSON.stringify({x:r.x+r.width/2, y:r.y+r.height/2});
            })()"#,
        )
        .await
        .ok()
        .and_then(|v| v.value().and_then(|x| x.as_str().map(str::to_owned)))
        .unwrap_or_default();
    let Some((x, y)) = parse_xy(&raw) else {
        println!("  · 合集：未找到合集下拉，跳过");
        return;
    };
    let _ = page.click(Point { x, y }).await;
    cdp::sleep_ms(1_200).await;
    let opts_raw = page
        .evaluate(
            r#"(() => JSON.stringify([...document.querySelectorAll('.semi-select-option')].filter(e => e.getBoundingClientRect().width > 0).map(e => (e.textContent||'').trim())))()"#,
        )
        .await
        .ok()
        .and_then(|v| v.value().and_then(|x| x.as_str().map(str::to_owned)))
        .unwrap_or_default();
    let opts: Vec<String> = serde_json::from_str(&opts_raw).unwrap_or_default();
    let candidates: Vec<&String> = opts
        .iter()
        .filter(|o| !o.is_empty() && o.as_str() != NO_COLLECTION_LABEL)
        .collect();
    let wanted = env_or("MOONPUB_DOUYIN_COLLECTION", "");
    let picked = pick_collection(&candidates, &wanted);
    match picked {
        Some(name) => {
            let clicked = click_select_option(page, name, true).await;
            println!(
                "  · 合集：{}「{name}」",
                if clicked { "已选" } else { "未点中" }
            );
        }
        None if candidates.is_empty() => {
            // 没有已建合集：保持默认并收起下拉（点默认项，不硬建合集）。
            let _ = click_select_option(page, NO_COLLECTION_LABEL, true).await;
            println!("  · 合集：账号暂无已建合集，保持「{NO_COLLECTION_LABEL}」");
        }
        None => {
            let names = candidates
                .iter()
                .map(|s| s.as_str())
                .collect::<Vec<_>>()
                .join(" / ");
            let _ = click_select_option(page, NO_COLLECTION_LABEL, true).await;
            println!(
                "  · 合集：有已建合集（{names}），未指定 MOONPUB_DOUYIN_COLLECTION，保持「{NO_COLLECTION_LABEL}」"
            );
        }
    }
}

/// 公开动作：文案硬闸 → 点发布 → 等人完成验证 → 内容管理页核验。
/// 返回（发布按钮文案，现场核验状态）。回执是否 Published 由 neutral() 决定，这里永不虚报。
async fn publish_and_verify(
    page: &Page,
    plan: &DouyinPlan,
    log_dir: &Path,
) -> Result<(Option<String>, String), String> {
    let button_text = read_publish_button_text(page).await;
    if let Some(text) = button_text.as_deref()
        && !is_publish_button(text)
    {
        return Err(format!("投稿页按钮文案 {text} 不是「发布」，拒绝点击"));
    }
    let url = page.url().await.ok().flatten().unwrap_or_default();
    let expected_seg = if plan.videos.is_empty() {
        "content/post/image"
    } else {
        "content/post/video"
    };
    if !url.contains(expected_seg) {
        return Err(format!(
            "发布前校验失败：当前不在作品发布页（{url}），拒绝点发布"
        ));
    }
    match read_title_value(page).await {
        Some(t) if t.trim() == plan.title.trim() => {}
        Some(t) => {
            return Err(format!(
                "发布前校验失败：页面标题「{t}」与计划标题「{}」不一致，拒绝点发布",
                plan.title
            ));
        }
        None => return Err("发布前校验失败：找不到可见标题输入框，拒绝点发布".to_owned()),
    }
    // 逐段校验正文确实在页面上：编辑器段尾带零宽空格 `\u200b`，不能跨段比对，
    // 只取每段开头不含换行的短前缀做包含检查。
    let expected_body =
        strip_tag_line(&strip_leading_title(&plan.caption, &plan.title), &plan.tags);
    let page_text = body_text(page).await;
    for para in body_paragraphs(&expected_body) {
        let needle: String = para.chars().take(12).collect();
        if !page_text.contains(&needle) {
            return Err(format!(
                "发布前校验失败：正文段落未出现在页面（期望包含「{needle}」），拒绝点发布"
            ));
        }
    }
    if !click_publish(page).await {
        return Err("找不到可点的发布按钮（layout-changed），未发布；现场见截图".to_owned());
    }
    cdp::shot(page, &log_dir.join("03_after_publish_click.png")).await;

    if let Err(e) = wait_for_manual_verification(page).await {
        cdp::shot(page, &log_dir.join("04_after_verify.png")).await;
        return Err(format!("{e}；现场截图已保留，未确认发布"));
    }
    cdp::shot(page, &log_dir.join("04_after_verify.png")).await;

    // 二次确认弹窗（真机 douyin.py::publish_video）。
    let _ = click_first_visible_text(page, CONFIRM_BUTTON_LABELS).await;
    cdp::sleep_ms(3_000).await;

    let verified = verify_published(page, &plan.title).await;
    cdp::shot(page, &log_dir.join("05_verify_content.png")).await;
    Ok((button_text, verified))
}

/// 抖音登录态落盘文件（独立于 Chrome profile，参考 `xhs-session.json` 约定）。
pub(crate) fn douyin_session_file() -> Option<PathBuf> {
    // 多账号（MOONPUB_DOUYIN_PROFILE_DIR）各存各的会话文件，绝不把账号 A 的
    // cookie 注进账号 B 的 profile。
    if std::env::var("MOONPUB_DOUYIN_PROFILE_DIR")
        .map(|v| !v.trim().is_empty())
        .unwrap_or(false)
    {
        return Some(profile_dir().join("moonpub-douyin-session.json"));
    }
    std::env::var("HOME")
        .ok()
        .map(|h| PathBuf::from(h).join(".config/moonpub/douyin-session.json"))
}

/// 抖音专用 Chrome profile 目录；`MOONPUB_DOUYIN_PROFILE_DIR` 可指向第二个账号的目录
/// （支持 `~/` 展开，与 help 文案一致）。
pub(crate) fn profile_dir() -> PathBuf {
    if let Ok(raw) = std::env::var("MOONPUB_DOUYIN_PROFILE_DIR") {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            if let (Some(rest), Ok(home)) = (trimmed.strip_prefix("~/"), std::env::var("HOME")) {
                return PathBuf::from(home).join(rest);
            }
            return PathBuf::from(trimmed);
        }
    }
    std::env::var("HOME")
        .map(|h| PathBuf::from(format!("{h}/.config/moonpub/douyin-chrome-profile")))
        .unwrap_or_else(|_| std::env::temp_dir().join("moonpub-douyin-profile"))
}

fn is_douyin_cookie(c: &Cookie) -> bool {
    c.domain.contains("douyin.com")
}

/// 把当前浏览器的抖音 cookie 写进 `douyin-session.json`；返回写入条数（0 = 未保存）。
pub(crate) async fn save_douyin_session(browser: &Browser) -> usize {
    let Some(path) = douyin_session_file() else {
        return 0;
    };
    let Ok(cookies) = browser.get_cookies().await else {
        return 0;
    };
    let list: Vec<&Cookie> = cookies.iter().filter(|c| is_douyin_cookie(c)).collect();
    if list.is_empty() {
        return 0;
    }
    let Ok(json) = serde_json::to_string_pretty(&list) else {
        return 0;
    };
    if let Err(e) = std::fs::write(&path, json) {
        eprintln!("  ⚠ 写不了 {}: {e}", path.display());
        return 0;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
    list.len()
}

/// 用 `douyin-session.json` 里的 cookie 恢复登录态；成功返回 true。
pub(crate) async fn restore_douyin_session(browser: &Browser, page: &Page) -> bool {
    let Some(path) = douyin_session_file() else {
        return false;
    };
    let Ok(json) = std::fs::read_to_string(&path) else {
        return false;
    };
    let Ok(saved) = serde_json::from_str::<Vec<Cookie>>(&json) else {
        return false;
    };
    if saved.is_empty() {
        return false;
    }
    let params: Vec<_> = saved
        .into_iter()
        .filter_map(|c| {
            serde_json::to_value(&c)
                .ok()
                .and_then(|v| serde_json::from_value(v).ok())
        })
        .collect();
    if params.is_empty() || browser.set_cookies(params).await.is_err() {
        return false;
    }
    let _ = page.goto(CREATOR_UPLOAD_URL).await;
    cdp::sleep_ms(1_500).await;
    douyin_logged_in(page).await
}

/// 与 xhs 同构：独立 profile 启动浏览器，不碰微信/小红书登录态。
///
/// 默认无头；`headed`（`--headed`）只在首次扫码登录或人工核对现场时显示窗口。
pub(crate) async fn open_page(
    headed: bool,
) -> Result<(chromiumoxide::Browser, chromiumoxide::Page), String> {
    let profile = profile_dir();
    std::fs::create_dir_all(&profile).map_err(|e| e.to_string())?;
    // 窗口必须 1440×900：真机 douyin.py 用这个 viewport，窄屏下投稿区不渲染。
    let mut config = chromiumoxide::browser::BrowserConfig::builder()
        .no_sandbox()
        .window_size(1440, 900)
        .user_data_dir(profile);
    config = if headed {
        config.with_head()
    } else {
        config.new_headless_mode()
    };
    let (browser, mut handler) =
        chromiumoxide::Browser::launch(config.build().map_err(|e| e.to_string())?)
            .await
            .map_err(|e| format!("launch: {e}"))?;
    tokio::task::spawn(async move {
        while let Some(h) = handler.next().await {
            if h.is_err() {
                break;
            }
        }
    });
    let page = browser
        .new_page("about:blank")
        .await
        .map_err(|e| e.to_string())?;
    Ok((browser, page))
}

/// 登录态判定：URL 不含 login/passport/sso，且完整正文无登录表单字样。
/// 注意登录框可能排在宣传文案后面——必须看整段 body，不能只看前 300 字（真机踩过）。
pub(crate) async fn douyin_logged_in(page: &Page) -> bool {
    let url = page.url().await.ok().flatten().unwrap_or_default();
    if ["login", "passport", "sso"].iter().any(|k| url.contains(k)) {
        return false;
    }
    let body = body_text(page).await;
    ![
        "扫码登录",
        "登录/注册",
        "验证码登录",
        "密码登录",
        "获取验证码",
    ]
    .iter()
    .any(|k| body.contains(k))
}

/// 等待本人扫码登录：连续 3 次（间隔 2s）都判定已登录才算成功，避免弹窗消失瞬间的误判
/// （真机 douyin.py::run_login 同款 stable>=3）；成功后重新导航回投稿页。超时返回空串。
pub(crate) async fn wait_logged_in(page: &Page, timeout_secs: u64) -> String {
    let deadline = std::time::Instant::now() + Duration::from_secs(timeout_secs);
    let mut stable = 0;
    loop {
        if douyin_logged_in(page).await {
            stable += 1;
            if stable >= 3 {
                // 登录后通常停在首页，重新导航到投稿页。
                let _ = page.goto(CREATOR_UPLOAD_URL).await;
                cdp::sleep_ms(2_000).await;
                return page.url().await.ok().flatten().unwrap_or_default();
            }
        } else {
            stable = 0;
        }
        if std::time::Instant::now() >= deadline {
            return String::new();
        }
        cdp::sleep_ms(2_000).await;
    }
}

/// DOM 快照（只读，截断到 200KB）。
async fn dom_snapshot(page: &Page) -> String {
    page.evaluate("document.body ? document.body.innerHTML.slice(0,200000) : ''")
        .await
        .ok()
        .and_then(|v| v.into_value::<String>().ok())
        .unwrap_or_default()
}

/// 等投稿页上传控件就绪（SPA 加载慢，真机 douyin.py 等 60s）。最多 30s。
/// 只等 file input：抖音默认停在「上传视频」tab，标题框要切图文/上传后才出现，
/// 不能在这里要求标题框（那是 xhs 踩过的坑）。
async fn wait_for_editor(page: &Page) -> bool {
    for _ in 0..30 {
        let has_file = page
            .evaluate("(() => document.querySelectorAll('input[type=file]').length>0)()")
            .await
            .ok()
            .and_then(|v| v.value().and_then(|b| b.as_bool()))
            .unwrap_or(false);
        if has_file {
            return true;
        }
        cdp::sleep_ms(1_000).await;
    }
    false
}

/// 图片上传完成判据：必须有正向完成标志（「已添加N张图片」或「继续添加」），
/// 且当前没有「上传失败」提示（真机 2026-12-15 见「01.jpg 上传失败，重新上传」）。
fn upload_progress_done(body: &str, expected: usize) -> bool {
    if body.contains("上传失败") {
        return false;
    }
    body.contains(&format!("已添加{expected}张图片")) || body.contains("继续添加")
}

/// 上传图片并等完成：检测到失败就点「重新上传」（最多 2 次），最多等 120s。
/// 成功态以正向完成标志为准（真机 18 图远超 5s；只看「取消上传」消失会误判）。
async fn upload_with_retry(page: &Page, images: &[PathBuf]) -> bool {
    if upload_images(page, images).await.is_err() {
        return false;
    }
    let mut retried = 0u32;
    for _ in 0..120 {
        cdp::sleep_ms(1_000).await;
        let body = body_text(page).await;
        if upload_progress_done(&body, images.len()) {
            return true;
        }
        if body.contains("上传失败") && retried < 2 {
            retried += 1;
            println!("  · 检测到图片上传失败，第 {retried} 次点「重新上传」");
            let _ = click_exact_visible_text_in(page, "*", "重新上传").await;
            cdp::sleep_ms(2_000).await;
        }
    }
    false
}

/// 可见正文文本（只读）。
pub(crate) async fn body_text(page: &Page) -> String {
    match tokio::time::timeout(
        Duration::from_millis(CDP_CALL_TIMEOUT_MS),
        page.evaluate("document.body ? (document.body.innerText||'') : ''"),
    )
    .await
    {
        Ok(Ok(v)) => v.into_value::<String>().unwrap_or_default(),
        _ => String::new(),
    }
}

/// 递归可见元素、按文案精确命中点击（CDP 可信事件）。用于图文 tab / 弹窗确认。
async fn click_first_visible_text(page: &Page, labels: &[&str]) -> bool {
    let labels_js = serde_json::to_string(labels).unwrap_or_else(|_| "[]".to_owned());
    let js = format!(
        r#"(() => {{
          const labels = {labels_js};
          const els = [...document.querySelectorAll('button,span,div,a')];
          for (const label of labels) {{
            // 文本精确匹配 + 可见 + 面积合理。不强制 children.length===0：
            // 发布图文 tab 含子元素，强过滤会漏（真机 2026-12-16 踩过）。
            // 取面积最小的命中元素，避免点到包住整块的大容器。
            const hits = els.filter(e => (e.textContent||'').trim() === label
              && e.getBoundingClientRect().width > 0
              && e.getBoundingClientRect().height > 0
              && e.getBoundingClientRect().width < 400);
            hits.sort((a,b) => {{
              const ra=a.getBoundingClientRect(), rb=b.getBoundingClientRect();
              return (ra.width*ra.height)-(rb.width*rb.height);
            }});
            if (hits.length) {{ const el=hits[0];
              el.scrollIntoView({{block:'center',behavior:'instant'}}); // 元素可能在视口外——先滚动再取坐标
              const r=el.getBoundingClientRect();
              return JSON.stringify({{x:r.x+r.width/2, y:r.y+r.height/2}}); }}
          }}
          return '';
        }})()"#
    );
    let raw = page
        .evaluate(js.as_str())
        .await
        .ok()
        .and_then(|v| v.value().and_then(|x| x.as_str().map(str::to_owned)))
        .unwrap_or_default();
    if raw.is_empty() {
        return false;
    }
    let point: serde_json::Value = serde_json::from_str(&raw).unwrap_or_default();
    let (Some(x), Some(y)) = (point["x"].as_f64(), point["y"].as_f64()) else {
        return false;
    };
    page.click(Point { x, y }).await.is_ok()
}

/// 给可见的图片 input 打标记（只读标记，不设置 files、不提交），返回是否命中。
/// 候选选择器由 `IMAGE_INPUT_SELECTORS` 注入——真机校准只改那一处常量。
fn mark_image_upload_js(selectors: &[&str]) -> String {
    let sels = serde_json::to_string(selectors).unwrap_or_else(|_| "[]".to_owned());
    format!(
        r#"(() => {{
      const IMAGE = /image\/|\.(jpg|jpeg|png|webp|gif)/i;
      const SELS = {sels};
      const roots = [];
      const walk = (r) => {{ roots.push(r); let a; try {{ a = r.querySelectorAll('*'); }} catch(e){{ return; }}
        for (let i=0;i<a.length;i++) if (a[i].shadowRoot) walk(a[i].shadowRoot); }};
      walk(document);
      let best = null;
      for (const r of roots) {{
        for (const sel of SELS) {{
          for (const el of r.querySelectorAll(sel)) {{
            if (el.offsetParent === null) continue;
            const acc = el.getAttribute('accept') || '';
            if (acc && !IMAGE.test(acc)) continue;
            el.setAttribute('data-moonpub-upload', '1');
            if (!best) best = acc;
          }}
        }}
      }}
      return best === null ? '' : ('ok:' + best);
    }})()"#
    )
}

/// 等图片上传 input 渲染就绪：反复尝试标记可见图片 input，最多 `attempts` 次（每次 500ms）。
async fn wait_image_input_ready(page: &Page, attempts: u32) -> bool {
    for _ in 0..attempts {
        let marked = tokio::time::timeout(
            Duration::from_millis(CDP_CALL_TIMEOUT_MS),
            page.evaluate(mark_image_upload_js(IMAGE_INPUT_SELECTORS)),
        )
        .await
        .ok()
        .and_then(|r| r.ok())
        .and_then(|v| {
            v.value()
                .and_then(|x| x.as_str().map(|s| s.starts_with("ok:")))
        })
        .unwrap_or(false);
        if marked {
            return true;
        }
        cdp::sleep_ms(500).await;
    }
    false
}

/// 上传图片：JS 标记图片 input → CDP DOM.setFileInputFiles（与 xhs 同构）。
async fn upload_images(page: &Page, files: &[PathBuf]) -> Result<(), String> {
    let mark = tokio::time::timeout(
        Duration::from_millis(CDP_CALL_TIMEOUT_MS),
        page.evaluate(mark_image_upload_js(IMAGE_INPUT_SELECTORS)),
    )
    .await
    .ok()
    .and_then(|r| r.ok())
    .and_then(|v| v.value().and_then(|x| x.as_str().map(str::to_owned)))
    .unwrap_or_default();
    if !mark.starts_with("ok:") {
        return Err(format!(
            "发布页没有可见的图片上传 input（标记={mark}）；未填、未发布"
        ));
    }
    let doc = match tokio::time::timeout(
        Duration::from_millis(CDP_CALL_TIMEOUT_MS),
        page.execute(GetDocumentParams::builder().depth(0).pierce(true).build()),
    )
    .await
    {
        Ok(Ok(d)) => d,
        Ok(Err(e)) => return Err(format!("DOM.getDocument: {e}")),
        Err(_) => return Err("DOM.getDocument 超时".to_owned()),
    };
    let query = match tokio::time::timeout(
        Duration::from_millis(CDP_CALL_TIMEOUT_MS),
        page.execute(QuerySelectorParams::new(
            doc.result.root.node_id,
            "input[data-moonpub-upload='1']",
        )),
    )
    .await
    {
        Ok(Ok(q)) => q,
        Ok(Err(e)) => return Err(format!("查询图片 file input: {e}")),
        Err(_) => return Err("查询图片 file input 超时".to_owned()),
    };
    let files: Vec<String> = files
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    let params = SetFileInputFilesParams::builder()
        .files(files)
        .node_id(query.result.node_id)
        .build()
        .map_err(|e| e.to_string())?;
    match tokio::time::timeout(
        Duration::from_millis(CDP_CALL_TIMEOUT_MS),
        page.execute(params),
    )
    .await
    {
        Ok(Ok(_)) => Ok(()),
        Ok(Err(e)) => Err(format!("上传图片: {e}")),
        Err(_) => Err("上传图片超时（页面可能已崩溃）；未填、未发布".to_owned()),
    }
}

/// 找到第一个可见输入框并聚焦：多候选按序，取第一个可见的（隐藏的同名 input 不算）。
async fn focus_first_visible(page: &Page, selectors: &[&str]) -> bool {
    for sel in selectors {
        let focused = page
            .evaluate(format!(
                "(() => {{ const els=[...document.querySelectorAll({})];\
                 const e=els.find(x=>x.getBoundingClientRect().width>0);\
                 if(!e) return false; e.focus(); return true; }})()",
                cdp::js_str(sel)
            ))
            .await
            .ok()
            .and_then(|v| v.value().and_then(|b| b.as_bool()))
            .unwrap_or(false);
        if focused {
            return true;
        }
    }
    false
}

/// 找到第一个可见输入框并填入文本：JS focus 命中框 → CDP InsertText 上屏。
/// 与真机 douyin.py::fill_first 同构：多候选按序，取第一个可见的。
async fn fill_first(page: &Page, selectors: &[&str], text: &str) -> bool {
    if !focus_first_visible(page, selectors).await {
        return false;
    }
    cdp::sleep_ms(150).await;
    if page
        .execute(InsertTextParams::new(text.to_owned()))
        .await
        .is_ok()
    {
        cdp::sleep_ms(300).await;
        return true;
    }
    false
}

/// 发一次真实回车键（rawKeyDown → char → keyUp）。
/// 内容编辑器只有 trusted 的按键事件才会生成干净的段落边界；
/// 用 insertText 一次塞 `\n` 会留字面换行/异常预览（xhs 2026-12-11、douyin 2026-12-17 均踩过）。
fn enter_key_event(kind: &str, text: Option<&str>) -> Result<DispatchKeyEventParams, String> {
    let raw = serde_json::json!({
        "type": kind,
        "key": "Enter",
        "code": "Enter",
        "keyIdentifier": "Enter",
        "windowsVirtualKeyCode": 13,
        "nativeVirtualKeyCode": 13,
        "text": text,
        "unmodifiedText": text,
    });
    serde_json::from_value(raw).map_err(|e| format!("构造回车键事件（{kind}）: {e}"))
}

async fn press_enter(page: &Page) -> Result<(), String> {
    for (kind, text) in [("rawKeyDown", None), ("char", Some("\r")), ("keyUp", None)] {
        let params = enter_key_event(kind, text)?;
        page.execute(params)
            .await
            .map_err(|e| format!("发送回车键（{kind}）: {e}"))?;
    }
    Ok(())
}

/// 正文段落切分：按行拆、丢弃空行——空行改由段间单次回车承担，
/// 避免把标题和正文之间的空行也塞成额外空段。
fn body_paragraphs(text: &str) -> Vec<&str> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect()
}

/// 正文逐段填写：每段 CDP InsertText，段间发真实回车键。
async fn fill_body_paragraphs(page: &Page, selectors: &[&str], text: &str) -> bool {
    if !focus_first_visible(page, selectors).await {
        return false;
    }
    cdp::sleep_ms(150).await;
    let paragraphs = body_paragraphs(text);
    for (i, para) in paragraphs.iter().enumerate() {
        if page
            .execute(InsertTextParams::new((*para).to_owned()))
            .await
            .is_err()
        {
            return false;
        }
        if i + 1 < paragraphs.len() {
            if let Err(e) = press_enter(page).await {
                println!("  · 正文分段回车失败：{e}");
                return false;
            }
            cdp::sleep_ms(150).await;
        }
    }
    cdp::sleep_ms(300).await;
    true
}

/// caption.txt 首行是标题（build_caption 写入），正文框要剥掉它，避免标题重复两遍。
/// 只在首行精确等于标题时剥，不匹配就原样返回（不猜、不乱删用户正文）。
fn strip_leading_title(caption: &str, title: &str) -> String {
    let mut lines = caption.lines();
    if lines
        .next()
        .is_some_and(|first| first.trim() == title.trim())
    {
        lines.collect::<Vec<_>>().join("\n").trim().to_owned()
    } else {
        caption.to_owned()
    }
}

/// 找真正的「发布」按钮：文案必须**精确**等于「发布」/「立即发布」——
/// 页面上有「发布视频」「发布图文」tab 和「作品发布」侧栏，用 `/发布/` 模糊匹配会
/// 命中第一个 tab（真机 2026-12-15 踩过：点成了侧栏，根本没发布）。取匹配里 y 最大的
/// （页面底部的发布按钮），返回 {text,x,y}。
const FIND_PUBLISH_BUTTON_JS: &str = r#"(() => {
  const exact = ['发布', '立即发布'];
  const all = [...document.querySelectorAll('button')]
    .filter(e => e.getBoundingClientRect().width > 0)
    .map(e => ({ e, text: (e.textContent||'').trim(), r: e.getBoundingClientRect() }))
    .filter(o => exact.includes(o.text));
  if (!all.length) return '';
  all.sort((a,b) => b.r.y - a.r.y);
  const o = all[0];
  o.e.scrollIntoView({block:'center',behavior:'instant'});
  const r = o.e.getBoundingClientRect();
  return JSON.stringify({text:o.text, x:r.x+r.width/2, y:r.y+r.height/2});
})()"#;

/// 只读定位发布按钮，返回 {text,x,y}（不点击）。
async fn locate_publish_button(page: &Page) -> Option<serde_json::Value> {
    let raw = page
        .evaluate(FIND_PUBLISH_BUTTON_JS)
        .await
        .ok()
        .and_then(|v| v.value().and_then(|x| x.as_str().map(str::to_owned)))
        .unwrap_or_default();
    if raw.is_empty() {
        None
    } else {
        serde_json::from_str(&raw).ok()
    }
}

/// 读投稿页标题输入框当前值（只读）：发布前确认标题没被其它步骤改动/清空。
/// 视频页标题框占位「填写作品标题」，排在图文候选之前（互不命中，靠顺序即可）。
async fn read_title_value(page: &Page) -> Option<String> {
    let mut sels: Vec<&str> = VIDEO_TITLE_SELECTORS.to_vec();
    sels.extend_from_slice(TITLE_SELECTORS);
    let sels = serde_json::to_string(&sels).unwrap_or_else(|_| "[]".to_owned());
    let js = format!(
        r#"(() => {{
          const SELS = {sels};
          for (const sel of SELS) {{
            const e = [...document.querySelectorAll(sel)].find(x => x.getBoundingClientRect().width > 0);
            if (e) return (e.value !== undefined ? e.value : e.textContent) || '';
          }}
          return null;
        }})()"#
    );
    page.evaluate(js)
        .await
        .ok()
        .and_then(|v| v.value().and_then(|x| x.as_str().map(str::to_owned)))
}

/// 读发布按钮文案（只读）：精确匹配「发布」/「立即发布」，不认「发布视频」等 tab。
async fn read_publish_button_text(page: &Page) -> Option<String> {
    locate_publish_button(page)
        .await
        .and_then(|v| v["text"].as_str().map(str::to_owned))
}

/// 点真正的发布按钮：文案硬闸已在外层做过；CDP 可信坐标点击底部发布按钮。
async fn click_publish(page: &Page) -> bool {
    let Some(v) = locate_publish_button(page).await else {
        return false;
    };
    let (Some(x), Some(y)) = (v["x"].as_f64(), v["y"].as_f64()) else {
        return false;
    };
    let ok = page.click(Point { x, y }).await.is_ok();
    cdp::sleep_ms(3_000).await;
    ok
}

/// 短信/设备验证：检测关键词，停等人完成，最多 5 分钟。绝不自动喂码。
pub(crate) async fn wait_for_manual_verification(page: &Page) -> Result<(), String> {
    let body = body_text(page).await;
    if !VERIFICATION_KEYWORDS.iter().any(|k| body.contains(k)) {
        return Ok(());
    }
    println!("▶ 抖音要求短信/设备验证，请在浏览器完成后等待（最多 5 分钟）…");
    let deadline = std::time::Instant::now() + Duration::from_secs(300);
    loop {
        cdp::sleep_ms(2_000).await;
        let now = body_text(page).await;
        if !VERIFICATION_KEYWORDS.iter().any(|k| now.contains(k)) {
            cdp::sleep_ms(3_000).await;
            return Ok(());
        }
        if std::time::Instant::now() >= deadline {
            return Err("短信/设备验证 5 分钟内未完成".to_owned());
        }
    }
}

/// 发布后核验：必须确认真的跳到内容管理页，再按标题与状态词判现场状态。
/// 若仍停在投稿编辑页（导航失败/被拦），正文里本来就有标题——绝不能据此判成功。
/// 只返回现场描述（published/reviewing/unverified），绝不作为 Published 回执证据。
async fn verify_published(page: &Page, title: &str) -> String {
    let _ = page.goto(CONTENT_MANAGE_URL).await;
    cdp::sleep_ms(5_000).await;
    let url = page.url().await.ok().flatten().unwrap_or_default();
    if !url.contains("content/manage") {
        return "unverified".to_owned(); // 没到管理页，编辑页的标题不算证据
    }
    let body = body_text(page).await;
    classify_verification(title, &body)
}

/// 纯函数：按标题是否出现 + 状态词判现场状态，便于单测。
pub(crate) fn classify_verification(title: &str, body: &str) -> String {
    if title.is_empty() || !body.contains(title) {
        return "unverified".to_owned();
    }
    if body.contains("审核中") || body.contains("审核") {
        "reviewing".to_owned()
    } else if body.contains("未通过") || body.contains("违规") {
        "rejected".to_owned()
    } else {
        "published".to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn default_report_never_claims_published() {
        let plan = DouyinPlan {
            package: PathBuf::from("/tmp/pkg"),
            title: "测试".to_owned(),
            caption: "正文".to_owned(),
            tags: vec![],
            music: None,
            images: vec![PathBuf::from("/tmp/pkg/assets/01.jpg")],
            videos: vec![],
            visibility_suggestion: "self",
            ai_declaration_required: false,
            copy_risk_high: vec![],
        };
        for mode in ["preview", "filled", "published-pending-review"] {
            let report = DouyinReport {
                plan: plan.clone(),
                mode: mode.to_owned(),
                screenshot: None,
                publish_button_text: None,
                logged_in: false,
                verified_state: None,
            };
            // 抖音在当前可达性下永远不会输出 Published。
            assert_ne!(report.neutral().execution, Execution::Published);
        }
    }

    #[test]
    fn publish_button_detection_never_accepts_draft_labels() {
        assert!(is_publish_button("发布"));
        assert!(is_publish_button("立即发布"));
        assert!(!is_publish_button("存草稿"));
        assert!(!is_publish_button("暂存离开"));
        assert!(!is_publish_button("发布到草稿箱"));
        assert!(!is_publish_button("保存并发布草稿"));
    }

    #[test]
    fn layout_selfcheck_names_missing_controls() {
        // 上传控件是投稿页可靠标志；标题框刻意不查（视频 tab 没有，会误报）。
        assert!(layout_selfcheck("<input type='file'> 上传视频").is_ok());
        assert!(layout_selfcheck("input[type=\"file\"]").is_ok());
        let err = layout_selfcheck("<div>改版了</div>").unwrap_err();
        assert!(err.contains("layout-changed") && err.contains("文件上传"));
        // 视频 tab 正文无「标题」也算通过——这是真机默认页。
        assert!(layout_selfcheck("<input type='file'> 上传视频 点击上传").is_ok());
    }

    #[test]
    fn plan_rejects_bad_packages_without_touching_browser() {
        // 不存在的包必须报错而不是假装填表成功。
        assert!(plan_from_package(std::path::Path::new("/nonexistent/douyin-pkg")).is_err());
    }

    /// 写一个最小的 douyin-package/v1 包，可指定 publish_action 与 passed。
    fn write_min_package(dir: &Path, publish_action: &str, passed: bool) {
        write_min_package_with_title(dir, publish_action, passed, "测试标题");
    }

    /// 同上，但可指定标题（测 20 字符上限的边界）。
    fn write_min_package_with_title(dir: &Path, publish_action: &str, passed: bool, title: &str) {
        fs::create_dir_all(dir.join("assets")).unwrap();
        fs::write(dir.join("assets/01.jpg"), b"fake-jpeg").unwrap();
        fs::write(dir.join("caption.txt"), format!("{title}\n\n正文\n")).unwrap();
        let manifest = format!(
            r#"{{"schema":"douyin-package/v1","platform":"douyin","publish_action":"{publish_action}","title":"{title}","tags":[],"assets":[{{"path":"assets/01.jpg","kind":"image"}}]}}"#
        );
        fs::write(dir.join("manifest.json"), manifest).unwrap();
        let checks = format!(r#"{{"passed":{passed},"forbidden_is_hard_gate":true}}"#);
        fs::write(dir.join("checks.json"), checks).unwrap();
    }

    #[test]
    fn plan_gate_rejects_non_none_action_and_failed_checks() {
        let root = std::env::temp_dir().join(format!("douyin-pub-gate-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);

        // publish_action != none 必须拒绝（防重复填表/发布）。
        let a = root.join("a");
        write_min_package(&a, "published", true);
        assert!(plan_from_package(&a).is_err());

        // checks.passed=false 必须拒绝（有硬禁词命中）。
        let b = root.join("b");
        write_min_package(&b, "none", false);
        assert!(plan_from_package(&b).is_err());

        // 合规包必须能派生计划。
        let c = root.join("c");
        write_min_package(&c, "none", true);
        let plan = plan_from_package(&c).unwrap();
        assert_eq!(plan.title, "测试标题");
        assert_eq!(plan.images.len(), 1);
        assert_eq!(plan.visibility_suggestion, "self");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn plan_gate_rejects_title_over_20_chars_and_allows_exactly_20() {
        let root = std::env::temp_dir().join(format!("douyin-pub-title-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);

        let ok = root.join("ok");
        write_min_package_with_title(&ok, "none", true, &"月".repeat(20));
        let plan = plan_from_package(&ok).unwrap();
        assert_eq!(plan.title.chars().count(), 20);

        let bad = root.join("bad");
        write_min_package_with_title(&bad, "none", true, &"月".repeat(21));
        let err = plan_from_package(&bad).unwrap_err();
        assert!(err.contains("21") && err.contains("20"), "{err}");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn plan_rescans_title_and_caption_and_dedupes_recorded_copy_risk() {
        let root = std::env::temp_dir().join(format!("douyin-pub-risk-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);

        // 旧包：checks.json 没有 copy_risk 段，只能靠发布前重扫标题与 caption.txt。
        let pkg = root.join("old");
        write_min_package_with_title(&pkg, "none", true, "最佳方案");
        fs::write(pkg.join("caption.txt"), "行业第一的推荐。\n").unwrap();
        let plan = plan_from_package(&pkg).unwrap();
        assert_eq!(
            plan.copy_risk_high,
            vec![
                DouyinCopyRiskFinding {
                    word: "第一".to_owned(),
                    origin: "body:L1".to_owned(),
                },
                DouyinCopyRiskFinding {
                    word: "最佳".to_owned(),
                    origin: "title".to_owned(),
                },
            ],
            "缺 copy_risk 段的旧包也要从标题与 caption.txt 扫出来"
        );
        let err = execute_copy_risk_gate(&plan).unwrap_err();
        assert!(
            err.contains("第一@body:L1") && err.contains("最佳@title"),
            "拒绝信息要列出命中：{err}"
        );

        // 标准包：caption 首行就是标题时只记 body:L1，不再单算一份 title；
        // 打包记录与重扫同一条去重，notice 级不进硬拒名单。
        let std_pkg = root.join("std");
        write_min_package_with_title(&std_pkg, "none", true, "最佳方案");
        let mut checks: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(std_pkg.join("checks.json")).unwrap())
                .unwrap();
        checks["copy_risk"] = serde_json::json!({
            "blocking": false,
            "hits": [
                {"rule_id": "absolute", "level": "high-risk", "word": "最佳", "origin": "body:L1"},
                {"rule_id": "absolute-soft", "level": "notice", "word": "最好", "origin": "body:L1"},
            ],
        });
        fs::write(std_pkg.join("checks.json"), checks.to_string()).unwrap();
        let plan = plan_from_package(&std_pkg).unwrap();
        assert_eq!(
            plan.copy_risk_high,
            vec![DouyinCopyRiskFinding {
                word: "最佳".to_owned(),
                origin: "body:L1".to_owned(),
            }],
            "首行标题只记 body:L1；打包记录与重扫同一条只算 1 处；notice 级不进硬拒名单：{:?}",
            plan.copy_risk_high
        );

        // 改干净标题与正文但没重新打包：旧记录保守保留，仍拒；清掉旧记录后放行。
        let mut manifest: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(std_pkg.join("manifest.json")).unwrap())
                .unwrap();
        manifest["title"] = serde_json::json!("干净标题");
        fs::write(std_pkg.join("manifest.json"), manifest.to_string()).unwrap();
        fs::write(std_pkg.join("caption.txt"), "干净标题\n\n干净正文。\n").unwrap();
        let plan = plan_from_package(&std_pkg).unwrap();
        assert_eq!(plan.copy_risk_high.len(), 1, "旧记录在重新打包前保守保留");
        assert!(execute_copy_risk_gate(&plan).is_err());
        checks["copy_risk"] = serde_json::json!({"blocking": false, "hits": []});
        fs::write(std_pkg.join("checks.json"), checks.to_string()).unwrap();
        let plan = plan_from_package(&std_pkg).unwrap();
        assert!(
            plan.copy_risk_high.is_empty() && execute_copy_risk_gate(&plan).is_ok(),
            "清掉旧记录且正文干净后放行：{:?}",
            plan.copy_risk_high
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn ai_declaration_required_warns_on_preview_and_refuses_execute_before_copy_risk() {
        let root = crate::test_helpers::temp_root("douyin-pub-ai").unwrap();

        // 未标 AI 的包不制造噪音：plan=false、无警告。
        let plain = root.join("plain");
        write_min_package(&plain, "none", true);
        let plan = plan_from_package(&plain).unwrap();
        assert!(!plan.ai_declaration_required);
        assert_eq!(ai_declaration_warning(plan.ai_declaration_required), None);

        // 打包标记 AI 生成：预演照常派生计划并带 ai_declaration_required=true。
        let pkg = root.join("ai");
        write_min_package_with_title(&pkg, "none", true, "最佳方案");
        fs::write(pkg.join("caption.txt"), "行业第一的推荐。\n").unwrap();
        let mut checks: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(pkg.join("checks.json")).unwrap()).unwrap();
        checks["ai_declaration_required"] = serde_json::json!(true);
        fs::write(pkg.join("checks.json"), checks.to_string()).unwrap();
        let plan = plan_from_package(&pkg).unwrap();
        assert!(plan.ai_declaration_required);
        let warning = ai_declaration_warning(true).unwrap();
        assert!(warning.contains("AI 生成"), "{warning}");
        let preview = run_douyin_publish(&pkg, false, false, false, false).unwrap();
        assert_eq!(preview.mode, "preview");
        assert!(preview.plan.ai_declaration_required);

        // --execute 在开浏览器之前拒，且 AI 声明拒绝排在广告法高危词之前。
        let err = run_douyin_publish(&pkg, true, false, false, false).unwrap_err();
        assert!(
            err.contains("AI 生成") && err.contains("在开浏览器之前拒"),
            "{err}"
        );
        assert!(!err.contains("广告法"), "AI 拒绝要优先于高危词拒绝：{err}");

        // 把 AI 标记改回 false 后回到高危词拒绝，两道闸门各自生效。
        checks["ai_declaration_required"] = serde_json::json!(false);
        fs::write(pkg.join("checks.json"), checks.to_string()).unwrap();
        let err = run_douyin_publish(&pkg, true, false, false, false).unwrap_err();
        assert!(err.contains("广告法高危词"), "{err}");

        let _ = fs::remove_dir_all(&root);
    }

    // ---- 真机链路纯函数守卫 ----

    #[test]
    fn plan_carries_content_music_from_manifest() {
        let root = std::env::temp_dir().join(format!("douyin-pub-music-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let a = root.join("a");
        write_min_package(&a, "none", true);
        assert_eq!(plan_from_package(&a).unwrap().music, None);

        let b = root.join("b");
        write_min_package(&b, "none", true);
        let p = b.join("manifest.json");
        let mut v: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&p).unwrap()).unwrap();
        v["music"] = serde_json::json!("春节");
        fs::write(&p, serde_json::to_string(&v).unwrap()).unwrap();
        assert_eq!(
            plan_from_package(&b).unwrap().music.as_deref(),
            Some("春节")
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn strip_leading_title_only_removes_exact_match() {
        assert_eq!(strip_leading_title("标题\n\n正文", "标题"), "正文");
        assert_eq!(strip_leading_title(" 标题 \n正文", "标题"), "正文");
        // 首行不是标题就原样保留，绝不猜着删用户正文。
        assert_eq!(
            strip_leading_title("正文首行\n标题", "标题"),
            "正文首行\n标题"
        );
    }

    #[test]
    fn strip_tag_line_removes_topic_line_for_label_confirmation() {
        let tags = vec!["#Aleo".to_owned(), "Rust".to_owned()];
        // 话题行整行剥掉，正文保留——话题改用联想确认成真标签。
        assert_eq!(strip_tag_line("正文段落\n\n#Aleo #Rust", &tags), "正文段落");
        // 没有话题就原样返回。
        assert_eq!(strip_tag_line("正文段落", &[]), "正文段落");
        // 话题嵌在正文中间也去掉（保守：可能有副作用，但话题本就该是标签）。
        assert_eq!(
            strip_tag_line("正文 #Aleo #Rust 末尾", &tags),
            "正文  末尾".trim()
        );
    }

    #[test]
    fn declaration_and_topic_constants_are_real_device_values() {
        // 自主声明：平台无字面「原创」，选个人观点。
        assert_eq!(SELF_DECLARATION_TARGET, "内容为个人观点或见解");
        assert_eq!(
            TOPIC_SUGGESTION_SELECTOR,
            "span[class*='tag-hash-view-name']"
        );
    }

    #[test]
    fn classify_verification_needs_title_presence() {
        // 标题没出现一律 unverified——杜绝"点完按钮就报成功"。
        assert_eq!(
            classify_verification("目标标题", "别的作品 已发布"),
            "unverified"
        );
        assert_eq!(classify_verification("", "任意"), "unverified");
        let with = |extra: &str| format!("我的列表 目标标题 {extra} 其它");
        assert_eq!(
            classify_verification("目标标题", &with("审核中")),
            "reviewing"
        );
        assert_eq!(
            classify_verification("目标标题", &with("未通过")),
            "rejected"
        );
        assert_eq!(
            classify_verification("目标标题", &with("已发布")),
            "published"
        );
    }

    #[test]
    fn neutral_never_claims_published_even_when_verified() {
        // 即便现场核验到 published，回执也只到 PackageReady——平台公开证据才配 Published。
        let plan = DouyinPlan {
            package: PathBuf::from("/tmp/pkg"),
            title: "测试".to_owned(),
            caption: "正文".to_owned(),
            tags: vec![],
            music: None,
            images: vec![PathBuf::from("/tmp/pkg/assets/01.jpg")],
            videos: vec![],
            visibility_suggestion: "self",
            ai_declaration_required: false,
            copy_risk_high: vec![],
        };
        for state in ["published", "reviewing", "unverified", "missing"] {
            let report = DouyinReport {
                plan: plan.clone(),
                mode: "published-pending-review".to_owned(),
                screenshot: None,
                publish_button_text: None,
                logged_in: true,
                verified_state: Some(state.to_owned()),
            };
            let neutral = report.neutral();
            assert_ne!(neutral.execution, Execution::Published, "state={state}");
            assert!(neutral.detail.contains(state));
        }
    }

    #[test]
    fn mark_image_upload_js_only_marks_visible_image_inputs() {
        let js = mark_image_upload_js(IMAGE_INPUT_SELECTORS);
        assert!(
            js.contains("image\\/") && js.contains("jpg"),
            "识别图片 input"
        );
        assert!(js.contains("offsetParent"), "只看可见 input");
        assert!(js.contains("shadowRoot"), "递归 shadow DOM");
        assert!(js.contains("data-moonpub-upload"), "打标记给后续 CDP 定位");
        assert!(
            js.contains("input[type=file][accept*='image']"),
            "注入真机候选"
        );
        // 绝不设置 files / 触发点击 / 提交——上传只走 CDP SetFileInputFiles。
        for bad in ["setFileInputFiles", ".files =", ".click(", ".submit("] {
            assert!(!js.contains(bad), "标记脚本不应含 {bad}");
        }
    }

    #[test]
    fn publish_button_js_uses_exact_label_and_bottom_most() {
        // 真机 2026-12-15：模糊 /发布/ 会命中「发布视频」tab，点下去只是切 tab，没发布。
        let js = FIND_PUBLISH_BUTTON_JS;
        assert!(js.contains("exact.includes"), "必须精确匹配文案");
        assert!(js.contains("'发布'") && js.contains("'立即发布'"));
        assert!(!js.contains("/发布/"), "绝不能用模糊正则");
        assert!(js.contains("b.r.y - a.r.y"), "取最靠底部的发布按钮");
        assert!(js.contains("querySelectorAll('button')"));
    }

    #[test]
    fn selector_candidates_cover_real_device_variants() {
        // 真机 douyin.py 的多候选：标题含 textarea/contenteditable，正文含描述占位。
        assert!(TITLE_SELECTORS.iter().any(|s| s.contains("textarea")));
        assert!(
            TITLE_SELECTORS
                .iter()
                .any(|s| s.contains("contenteditable"))
        );
        assert!(BODY_SELECTORS.iter().any(|s| s.contains("描述")));
        assert!(IMAGE_INPUT_SELECTORS.iter().any(|s| s.contains("image")));
        assert!(
            IMAGE_INPUT_SELECTORS
                .last()
                .is_some_and(|s| *s == "input[type=file]")
        );
        assert!(VERIFICATION_KEYWORDS.iter().any(|k| k.contains("短信")));
    }

    #[test]
    fn upload_done_requires_positive_marker_and_no_failure() {
        // 真机完成态：出现「已添加N张图片 / 继续添加」。
        assert!(upload_progress_done("已添加18张图片 继续添加", 18));
        assert!(upload_progress_done("继续添加", 18));
        // 失败态即便有「继续添加」也不算完成（真机见「01.jpg 上传失败，重新上传」）。
        assert!(!upload_progress_done(
            "01.jpg 上传失败，重新上传 继续添加",
            18
        ));
        // 上传中（只有进度文案）和数量不符都不算完成。
        assert!(!upload_progress_done("0/18 取消上传", 18));
        assert!(!upload_progress_done("已添加17张图片", 18));
    }

    #[test]
    fn pick_collection_never_auto_selects_without_explicit_env() {
        let a = "跑步".to_owned();
        let b = "出差".to_owned();
        assert_eq!(pick_collection(&[&a, &b], ""), None);
        assert_eq!(pick_collection(&[&a], ""), None);
        assert_eq!(
            pick_collection(&[&a, &b], "跑步").map(String::as_str),
            Some("跑步")
        );
        assert_eq!(
            pick_collection(&[&a, &b], "出").map(String::as_str),
            Some("出差")
        );
        assert_eq!(pick_collection(&[&a, &b], "不存在"), None);
        assert_eq!(pick_collection(&[], "跑步"), None);
    }

    #[test]
    fn music_hot_topic_and_collection_constants_are_real_device_values() {
        // 音乐不再有全局写死词（改由 manifest.music / 环境变量按内容给，缺省选热门）；
        // 热点不再写死「Web3」，改为按内容匹配平台热点榜；合集默认项仍是真机文案。
        assert_eq!(HOT_TOPIC_MAX_ATTEMPTS, 3);
        assert_eq!(NO_COLLECTION_LABEL, "不选择合集");
        // 未设置环境变量时回落到默认值（唯一测试键，避免污染其它测试）。
        assert_eq!(
            env_or("MOONPUB_TEST_ENV_OR_UNSET_KEY_9F3A", "fallback"),
            "fallback"
        );
    }

    #[test]
    fn hot_topic_candidates_prefer_board_matches_then_content_fallbacks() {
        let options = vec![
            "车船税政策迎15年来首次重大调整".to_owned(),
            "辞职老师拒绝资助自己看世界".to_owned(),
        ];
        // 与热榜整句重合：优先按公共子串（整句）搜。
        let board = hot_topic_candidates(
            "辞职老师拒绝资助自己看世界",
            &["辞职老师".to_owned()],
            "",
            &options,
            3,
        );
        assert_eq!(board[0], "辞职老师拒绝资助自己看世界");
        assert!(board.len() <= 3);
        // ASCII 词命中热榜：优先按该词搜。
        let ascii = hot_topic_candidates(
            "AI 工具实测",
            &[],
            "讲 AI 提效",
            &["AI也有逃不掉的原生家庭".to_owned(), "无关热点".to_owned()],
            3,
        );
        assert_eq!(ascii[0], "AI");
        // 没有热榜时退到内容关键词：话题 → ASCII 词 → 标题中文片段。
        let fallback =
            hot_topic_candidates("AI 写作工具实测", &["效率工具".to_owned()], "", &[], 3);
        assert_eq!(fallback, vec!["效率工具", "AI", "写作工具实测"]);
        // 只有 2 字偶然重合（人生 ⊂ 普通人生活）不算命中，阈值是 4 字。
        let short = hot_topic_candidates(
            "人生感悟",
            &[],
            "",
            &["消费税调整如何影响普通人生活".to_owned()],
            3,
        );
        assert_eq!(short, vec!["人生感悟"]);
        // 去重且不超过 limit。
        let dup = hot_topic_candidates("AI 工具", &["AI".to_owned()], "AI", &[], 2);
        assert_eq!(dup, vec!["AI", "工具"]);
        assert!(hot_topic_candidates("", &[], "", &[], 3).is_empty());
    }

    #[test]
    fn focus_body_editor_js_tries_candidates_in_priority_order() {
        // 真机 2026-12-16：只认 [data-placeholder*="描述"] 匹配不到正文编辑器，
        // 话题被剥掉后静默丢失；改为按 BODY_SELECTORS 候选优先序找可见编辑器。
        let js = focus_body_editor_js(BODY_SELECTORS);
        assert!(js.contains("textarea[placeholder*='描述']"));
        assert!(js.contains("div[contenteditable='true']"));
        assert!(js.contains("for (const sel of SELS)"), "按候选优先级逐个找");
        assert!(js.contains("collapse(false)"), "光标移到内容末尾");
    }

    #[test]
    fn enter_key_event_payloads_deserialize_for_all_three_phases() {
        for (kind, text) in [("rawKeyDown", None), ("char", Some("\r")), ("keyUp", None)] {
            let params = enter_key_event(kind, text).unwrap_or_else(|e| {
                panic!("{kind} 事件应能反序列化为 DispatchKeyEventParams: {e}")
            });
            let round = serde_json::to_value(&params).expect("serialize");
            assert_eq!(round["type"], kind);
            assert_eq!(round["key"], "Enter");
            assert_eq!(round["windowsVirtualKeyCode"], 13);
        }
    }

    #[test]
    fn body_paragraphs_drops_blank_lines_between_paragraphs() {
        let body =
            "读不下去的书，就别读了\n\n「如果小说读起来很费力。」\n\n第一次读到毛姆这句话。\n";
        assert_eq!(
            body_paragraphs(body),
            vec![
                "读不下去的书，就别读了",
                "「如果小说读起来很费力。」",
                "第一次读到毛姆这句话。",
            ]
        );
        assert!(body_paragraphs("\n \n").is_empty());
    }

    #[test]
    fn plan_rescans_live_caption_for_forbidden_words_after_packaging() {
        let root = std::env::temp_dir().join(format!("douyin-pub-forbid-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let pkg = root.join("pkg");
        write_min_package(&pkg, "none", true);
        assert!(plan_from_package(&pkg).is_ok());

        // checks.json 仍是 passed=true，但打包后往 caption.txt 加了禁词
        for bad in ["加微信咨询", "详情见 github.com/foo/bar", "贴收款码领券"] {
            fs::write(
                pkg.join("caption.txt"),
                format!("测试标题\n\n正文\n{bad}\n"),
            )
            .unwrap();
            let err = plan_from_package(&pkg).unwrap_err();
            assert!(
                err.contains("发布前重扫"),
                "{bad} 应被重扫拦，实际 err: {err}"
            );
        }

        // 强制诱导分享新规则走 copy_risk High 闸（plan_from_package 重扫进 copy_risk_high）
        fs::write(
            pkg.join("caption.txt"),
            "测试标题\n\n正文\n转发 3 个群解锁答案\n",
        )
        .unwrap();
        let plan = plan_from_package(&pkg).unwrap();
        assert!(!plan.copy_risk_high.is_empty());
        assert!(execute_copy_risk_gate(&plan).is_err());

        // 改回干净文案重新写 caption 后可恢复
        fs::write(pkg.join("caption.txt"), "测试标题\n\n正文\n").unwrap();
        assert!(plan_from_package(&pkg).is_ok());
        let _ = fs::remove_dir_all(&root);
    }
}
