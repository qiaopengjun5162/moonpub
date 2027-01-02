//! 快手合规包的浏览器自动填表与发布（实验链路）。
//!
//! 这是 `kuaishou-package` 的下游消费者：只接受 `kuaishou-package` 产出的合规包，
//! 用独立 Chrome profile 打开快手创作者中心，按包内素材类型（图文 / 视频）上传、
//! 填描述与最多 3 个话题，**默认停在发布前**；只有显式 `--confirm-publish` 才进入
//! 点发布分支。
//!
//! ## 诚实边界（先读这段再看代码）
//!
//! - **选择器来自第三方开源实现 + 2026-12-16 真机校准（图文链路）**：主要参考
//!   `dreammis/social-auto-upload` 的 `uploader/ks_uploader/main.py` 与
//!   `huiguyy/kuaishou-fill`。图文上传 / 填描述 / 点发布 / 管理页核验已用真实账号
//!   跑通（视频链路尚未真机校准）。快手页面改版以现场为准；首次使用先跑 `--probe`
//!   只读诊断，页面改版后改本文件的集中常量，不要到处改散落的字符串。
//! - **默认 `--execute` 不点发布**：`--execute` 打开浏览器、上传素材、填描述，
//!   停在发布前；要真点发布必须再给 `--confirm-publish`（先硬闸按钮文案，再等人完成
//!   短信/设备验证，最后到作品管理页按标题核对）。
//! - **独立 profile，不碰其它平台登录态**：profile 落在
//!   `~/.config/moonpub/kuaishou-chrome-profile/`，首次需本人有头扫码登录一次
//!   （未登录时保持浏览器打开等待，超时用 `MOONPUB_LOGIN_TIMEOUT_SECS`）。
//! - **登录态只留本机、不交给第三方**：扫过的快手会话写进
//!   `~/.config/moonpub/kuaishou-session.json`（0600），下次启动先恢复以免重复扫码；
//!   不解题、不绕过验证码：遇短信/设备验证停下来等人，
//!   超时保留现场并报错，绝不自动喂码、不绕频控。
//! - **不自动改封面 / 合集 / 定时发布**：这些是人的决定，留给本人；描述里的日期、
//!   AI 声明等也由发布前的人工终审清单兜底。
//! - **回执永不虚报 `Published`**：点完发布按钮、URL 变化都不算平台公开证据；
//!   `neutral()` 最高只到 `PackageReady`，真机核验到作品管理页的标题也只作为
//!   detail 里的现场描述，不抬成 `Published`。

use std::path::{Path, PathBuf};
use std::time::Duration;

use chromiumoxide::Page;
use chromiumoxide::browser::Browser;
use chromiumoxide::cdp::browser_protocol::dom::{
    GetDocumentParams, QuerySelectorParams, SetFileInputFilesParams,
};
use chromiumoxide::cdp::browser_protocol::input::InsertTextParams;
use chromiumoxide::cdp::browser_protocol::network::Cookie;
use chromiumoxide::cdp::browser_protocol::page::{
    EnableParams as PageEnableParams, EventFileChooserOpened, SetInterceptFileChooserDialogParams,
};
use chromiumoxide::layout::Point;
use futures::StreamExt;
use serde::Serialize;
use serde_json::Value;

use crate::cdp;
use crate::receipt::{Execution, PublishReceipt};

/// 投稿页入口（第三方开源实现记录；页面改版以现场为准）。
pub const KUAISHOU_UPLOAD_URL: &str = "https://cp.kuaishou.com/article/publish/video";

/// 作品管理页（发布后核验标题是否出现；第三方开源实现记录）。
pub const KUAISHOU_MANAGE_URL: &str =
    "https://cp.kuaishou.com/article/manage/video?status=2&from=publish";

/// 图文入口的 tab 文案（快手默认停在视频发布页，图文需先切 tab）。
/// 2026-12-16 真机：tab 实际文案是「上传图文」（精确匹配「图文」命不中）。
pub const IMAGE_TAB_LABELS: &[&str] = &["上传图文", "图文"];

/// 上传 input 候选选择器（AntD 上传控件常见形态：外层按钮 + 隐藏 file input）。
/// 第三方实现里图文重试直接对 `div.progress-div [class^="upload-btn-input"]` 设文件，
/// 因此隐藏 input 也要能标记；优先选可见的。
pub const UPLOAD_INPUT_SELECTORS: &[&str] = &[
    "div.progress-div [class^='upload-btn-input']",
    "input[class^='upload-btn-input']",
    "div.progress-div input[type='file']",
    "input[type='file']",
];

/// 发布按钮文案（第三方实现按精确文案「发布」/「发布作品」定位）。
pub const PUBLISH_BUTTON_TEXTS: &[&str] = &["发布", "发布作品"];
/// 非发布按钮文案——命中这些一律不当作「发布」。
pub const DRAFT_BUTTON_TEXTS: &[&str] = &["存草稿", "草稿", "暂存", "保存", "定时发布"];
/// 发布后二次确认弹窗主按钮文案（AntD 居中确认弹窗）。
pub const CONFIRM_BUTTON_LABELS: &[&str] = &["确认发布", "确认", "确定"];
/// 登录页/未登录提示里的文案。
pub const LOGIN_MARKERS: &[&str] = &[
    "扫码登录",
    "验证码登录",
    "密码登录",
    "手机号登录",
    "创作者登录",
    "立即登录",
];
/// 短信/设备验证关键词（遇这些停下来等人，绝不自动喂码）。
pub const VERIFICATION_KEYWORDS: &[&str] = &[
    "接收短信验证码",
    "为确保是本人操作",
    "输入验证码",
    "安全验证",
    "身份验证",
    "拖动滑块",
    "请完成验证",
];
/// 上传失败提示词。
pub const UPLOAD_FAIL_KEYWORDS: &[&str] = &["上传失败", "上传错误"];
/// 上传进行中的提示词。
pub const UPLOAD_IN_PROGRESS_KEYWORDS: &[&str] = &["上传中", "正在上传", "转码中"];
/// 上传完成的正向标记（第三方实现用「上传完成 / 上传成功 / 重新上传 / 更换视频」）。
pub const UPLOAD_DONE_KEYWORDS: &[&str] = &["上传完成", "上传成功", "重新上传", "更换视频"];

/// 快手编辑器只认前 3 个话题（第三方开源实现口径 + 2027-01-01 真机：3 个实测可发，
/// 叠加超限被平台打回「话题标签数量超过上限：4」）。正因只填前 3 个，正文自带话题行
/// 会与它们叠加，最终 description 的话题合计由 [`crate::tag_budget`] 硬门。
const MAX_TAGS: usize = 3;
/// 描述总长上限（含标题、正文、话题与换行；2026-12-17 真机校准：526 字符被平台
/// 「描述超过字数限制」拒绝，删掉重复话题行后 488 字符通过，平台实际口径为 500）。
const CAPTION_LIMIT: usize = 500;
/// 单个 CDP 调用超时（毫秒）。
const CDP_CALL_TIMEOUT_MS: u64 = 15_000;
/// `kuaishou-package` 缺省标题占位（与打包器一致）。
const PLACEHOLDER_TITLE: &str = "请在此填写标题";
/// `kuaishou-package` 缺省正文占位（与打包器一致）。
const PLACEHOLDER_BODY: &str = "（请在此填写正文；本包不代写内容）";
/// 作者声明下拉的四个选项（2026-12-16 真机实测）。
pub const AUTHOR_DECLARATION_OPTIONS: &[&str] = &[
    "内容为AI生成",
    "演绎情节，仅供娱乐",
    "个人观点，仅供参考",
    "素材来源于网络",
];
/// 热点搜索无结果时的页面文案（2026-12-16 真机实测）。
const HOTSPOT_EMPTY_TEXT: &str = "未找到相关热点";
/// `--hotspot auto`（或「根据内容」）：从文章标题 / 话题 / 正文提取候选关键词，
/// 最多在平台热点搜索里试 [`HOTSPOT_MAX_ATTEMPTS`] 次，全无匹配就不关联。
pub const HOTSPOT_AUTO: &str = "auto";
/// 按内容自动找热点的最大搜索次数（用户口径：找 3 次，找不到可以不关联）。
pub const HOTSPOT_MAX_ATTEMPTS: usize = 3;
/// `--music auto`（或「根据内容」）：按内容最多试 [`HOTSPOT_MAX_ATTEMPTS`] 个关键词，
/// 都找不到可添加结果就回退到音乐抽屉默认列表（热门音乐）第一首。
pub const MUSIC_AUTO: &str = "auto";

/// 填表计划：从合规包派生，不含任何网络动作。
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct KuaishouPlan {
    pub package: PathBuf,
    pub title: String,
    /// 真正填进描述框的文本：标题 + 正文 + 最多前 3 个话题。
    pub description: String,
    /// 会填进描述的话题（最多前 3 个）。
    pub tags: Vec<String>,
    /// 超出前 3 个上限、不会填进表单的话题（只记录，不静默丢）。
    pub tags_skipped: Vec<String>,
    pub images: Vec<PathBuf>,
    pub videos: Vec<PathBuf>,
    /// `image-text`（有图片）或 `video`（单条视频）。
    pub media_mode: String,
    /// 填表末尾的可选设置项；归一化后默认打开音乐与关联热点（都按内容自动匹配）。
    pub settings: KuaishouSettings,
    /// 合规包是否标记了 AI 生成内容（`checks.json.ai_declaration_required`）。
    /// 为真时 `--execute` 在开浏览器之前硬拒（见 `execute_ai_declaration_gate`）。
    pub ai_declaration_required: bool,
    /// 打包记录与发布前重扫（`description`）合并后的 `high-risk` 命中；
    /// 非空时 `--execute` 在开浏览器之前硬拒（见 `execute_copy_risk_gate`）。
    pub copy_risk_high: Vec<KuaishouCopyRiskFinding>,
}

/// 广告法高危词命中（`high-risk` 级别）：打包记录与发布前重扫合并、
/// 按 `word@origin` 去重后的结果。`notice` 级不进这里（只警告不拒）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct KuaishouCopyRiskFinding {
    pub word: String,
    pub origin: String,
}

/// 填表末尾的可选设置项：音乐、关联热点、作者声明。
/// 音乐与热点没显式传时默认 `auto`（按内容匹配，找不到分别退到热门音乐 / 如实跳过）；
/// 传 `none` / `off` / `关闭` 才显式关闭对应项。
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct KuaishouSettings {
    /// 音乐搜索词（如「轻快」「治愈」），按内容选词，取搜索结果第一条。
    pub music: Option<String>,
    /// 关联热点搜索词；`auto` 表示按内容提取关键词最多试 3 次。
    /// 平台搜不到时软跳过并打印当前热榜，不硬编一个不相关热点。
    pub hotspot: Option<String>,
    /// 作者声明：必须是 [`AUTHOR_DECLARATION_OPTIONS`] 之一的唯一子串，
    /// 归一化成完整选项文案（如「个人观点」→「个人观点，仅供参考」）。
    pub declare: Option<String>,
}

impl KuaishouSettings {
    /// 校验并归一化：去首尾空白；空串报错；作者声明解析成页面完整选项文案。
    /// 音乐 / 热点没传默认 `auto`，显式传关闭别名才置空。
    pub fn normalized(self) -> Result<Self, String> {
        Ok(Self {
            music: resolve_auto("--music", self.music)?,
            hotspot: resolve_auto("--hotspot", self.hotspot)?,
            declare: match self.declare {
                Some(raw) => Some(resolve_declaration(&raw)?),
                None => None,
            },
        })
    }

    /// 所有设置项都没给时为 true（此时整套设置步骤直接跳过）。
    pub fn is_empty(&self) -> bool {
        self.music.is_none() && self.hotspot.is_none() && self.declare.is_none()
    }

    /// 终端回显的一行摘要；全空返回 None。
    pub fn summary(&self) -> Option<String> {
        let mut parts = Vec::new();
        if let Some(v) = &self.music {
            if v == MUSIC_AUTO {
                parts.push("音乐「根据内容自动匹配（找不到用热门音乐）」".to_owned());
            } else {
                parts.push(format!("音乐「{v}」"));
            }
        }
        if let Some(v) = &self.hotspot {
            if v == HOTSPOT_AUTO {
                parts.push(format!(
                    "热点「根据内容自动匹配（最多 {HOTSPOT_MAX_ATTEMPTS} 次）」"
                ));
            } else {
                parts.push(format!("热点「{v}」"));
            }
        }
        if let Some(v) = &self.declare {
            parts.push(format!("作者声明「{v}」"));
        }
        (!parts.is_empty()).then(|| parts.join(" / "))
    }
}

/// 归一化 `--music` / `--hotspot`：没传默认 `auto`（能加就按内容加）；
/// 自动别名（`auto` / `根据内容` / `自动`，ASCII 大小写不敏感）→ `auto`；
/// 关闭别名（`none` / `off` / `关闭` / `不加` / `不用` / `无`）→ `None`；
/// 其它值去首尾空白后原样保留为具体搜索词，空串报错。
fn resolve_auto(flag: &str, value: Option<String>) -> Result<Option<String>, String> {
    let Some(raw) = value else {
        return Ok(Some("auto".to_owned()));
    };
    let t = raw.trim();
    if t.is_empty() {
        return Err(format!("{flag} 不能为空（不想启用请传 none）"));
    }
    let lower = t.to_lowercase();
    if lower == "auto" || t == "根据内容" || t == "自动" {
        return Ok(Some("auto".to_owned()));
    }
    if matches!(lower.as_str(), "none" | "off" | "no")
        || matches!(t, "关闭" | "不加" | "不用" | "无")
    {
        return Ok(None);
    }
    Ok(Some(t.to_owned()))
}

/// 把作者声明输入解析成页面上的完整选项文案：唯一子串匹配，ASCII 大小写不敏感
/// （`ai` 能命中「内容为AI生成」）；零匹配或多匹配都报错，不猜。
pub fn resolve_declaration(input: &str) -> Result<String, String> {
    let needle = input.trim().to_lowercase();
    if needle.is_empty() {
        return Err(format!(
            "作者声明不能为空；可选：{}",
            AUTHOR_DECLARATION_OPTIONS.join(" / ")
        ));
    }
    let hits: Vec<&str> = AUTHOR_DECLARATION_OPTIONS
        .iter()
        .copied()
        .filter(|opt| opt.to_lowercase().contains(&needle))
        .collect();
    match hits.as_slice() {
        [only] => Ok((*only).to_owned()),
        [] => Err(format!(
            "未知作者声明「{}」；可选：{}",
            input.trim(),
            AUTHOR_DECLARATION_OPTIONS.join(" / ")
        )),
        _ => Err(format!(
            "作者声明「{}」匹配到多项，请写具体一点；可选：{}",
            input.trim(),
            AUTHOR_DECLARATION_OPTIONS.join(" / ")
        )),
    }
}

/// 匹配用的归一化：只保留字母数字/CJK 并转小写（去空白与标点）。
fn normalize_match(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

fn is_cjk(c: char) -> bool {
    matches!(c as u32, 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF)
}

/// 连续的 ASCII 字母数字串（长度 >= 2、非纯数字、非英文停用词）；
/// 保留原文大小写（页面搜索词用原文），匹配时再转小写比较。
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

/// 标题里的连续中文片段（去数字/英文/标点）；2-8 字直接作为候选，
/// 超长片段切成前 3 个 4 字滑窗。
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

fn push_candidate(out: &mut Vec<String>, seen: &mut Vec<String>, kw: String, limit: usize) {
    let cleaned = kw.trim().trim_start_matches('#').trim().to_owned();
    let key = normalize_match(&cleaned);
    if key.is_empty() || out.len() >= limit || seen.contains(&key) {
        return;
    }
    seen.push(key);
    out.push(cleaned);
}

/// 按内容生成热点搜索候选（最多 `limit` 个，去重、按相关度降序）：
/// 1) 与 `hot_titles`（平台当前热榜）有内容重合的：话题命中 / ASCII 词命中 /
///    归一化后公共连续子串 >= 4 字；
/// 2) 兜底内容关键词：话题 → ASCII 词 → 标题中文片段。
pub fn hotspot_candidates(
    title: &str,
    tags: &[String],
    body: &str,
    hot_titles: &[String],
    limit: usize,
) -> Vec<String> {
    let content_norm = normalize_match(&format!("{title}{}{body}", tags.join("")));
    let ascii = ascii_tokens(&format!("{title} {body} {}", tags.join(" ")));
    let mut scored: Vec<(usize, String)> = Vec::new();
    for hot in hot_titles {
        let hot_norm = normalize_match(hot);
        if hot_norm.is_empty() {
            continue;
        }
        for tag in tags {
            let tag_norm = normalize_match(tag.trim().trim_start_matches('#'));
            let tag_len = tag_norm.chars().count();
            if tag_len >= 2 && hot_norm.contains(&tag_norm) {
                scored.push((tag_len + 6, tag.clone()));
            }
        }
        let hot_lower: Vec<String> = ascii_tokens(hot).iter().map(|t| t.to_lowercase()).collect();
        for tok in &ascii {
            if hot_lower.contains(&tok.to_lowercase()) {
                scored.push((tok.chars().count() + 5, tok.clone()));
            }
        }
        let shared = longest_common_substring(&hot_norm, &content_norm);
        let shared_len = shared.chars().count();
        if shared_len >= 4 {
            scored.push((shared_len, shared));
        }
    }
    scored.sort_by_key(|a| std::cmp::Reverse(a.0));
    let mut out: Vec<String> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for (_, kw) in scored {
        push_candidate(&mut out, &mut seen, kw, limit);
    }
    for tag in tags {
        push_candidate(&mut out, &mut seen, tag.clone(), limit);
    }
    for tok in ascii {
        push_candidate(&mut out, &mut seen, tok, limit);
    }
    for chunk in title_cjk_chunks(title) {
        push_candidate(&mut out, &mut seen, chunk, limit);
    }
    out
}

/// 一次填表的回执。不继承裸 `published` bool，走中立回执。
#[derive(Debug, Clone, Serialize)]
pub struct KuaishouReport {
    pub plan: KuaishouPlan,
    /// preview / probe / filled / published-pending-review 的本地描述
    /// （真正的事实看 neutral().execution）。
    pub mode: String,
    /// 填表后停在投稿页的截图路径（--execute / --probe 时有值）。
    pub screenshot: Option<PathBuf>,
    /// 页面回读的发布按钮文案，用于确认点的是「发布」而非「存草稿」。
    pub publish_button_text: Option<String>,
    /// 真机是否已完成登录。
    pub logged_in: bool,
    /// 真机核验到的作品状态：published / reviewing / rejected / unverified。
    /// 只写进 detail 供人判断，不抬成回执的 Published。
    pub verified_state: Option<String>,
}

impl KuaishouReport {
    /// 抬成中立回执。快手在当前可达性下只允许两档：没填 → `Previewed`；
    /// 填好停在投稿页（含人工确认后点发布但无法核实平台状态时）→ `PackageReady`。
    /// **永不输出 `Published`**：脚本点完按钮、URL 变化都不能证明作品真的过审公开。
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
                "只读诊断「{}」：已打开快手投稿页截图 {}，登录态={}；未填、未点、未发布",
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
                        "已在快手投稿页填好并提交「{}」，作品管理页可见（现场判定 {}，非平台公开证据，请本人到快手创作者中心复核）；截图 {}",
                        self.plan.title,
                        self.verified_state.as_deref().unwrap_or("unverified"),
                        shot
                    ),
                    Some(other) => format!(
                        "已在快手投稿页填好「{}」，发布后核验为 {other}（不确定是否成功，请本人复核）；截图 {}",
                        self.plan.title, shot
                    ),
                    None => format!(
                        "已在快手投稿页填好「{}」，停在发布前；请本人核对描述与话题后点发布（截图 {}）",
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
            platform: "kuaishou",
            execution,
            url: None,
            skipped: None,
            detail,
        }
    }
}

/// 收 `checks.json.copy_risk.hits` 的 `high-risk` 记录（旧包可能没有这一段），
/// 再独立重扫真正要填的 `description`（标题 + 正文 + 话题），按 `word@origin`
/// 去重合并。旧记录在重新打包前保守保留：改干净正文但没重打包时仍拦，重新打包才放行。
fn collect_copy_risk_high(checks: &Value, description: &str) -> Vec<KuaishouCopyRiskFinding> {
    let high = crate::copy_risk::Level::High.label();
    let mut findings: Vec<KuaishouCopyRiskFinding> = Vec::new();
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
    for hit in crate::copy_risk::scan_markdown(description).hits {
        if hit.level == crate::copy_risk::Level::High {
            push_copy_risk_finding(&mut findings, hit.word, hit.origin);
        }
    }
    findings
}

fn push_copy_risk_finding(
    findings: &mut Vec<KuaishouCopyRiskFinding>,
    word: String,
    origin: String,
) {
    let finding = KuaishouCopyRiskFinding { word, origin };
    if !findings.contains(&finding) {
        findings.push(finding);
    }
}

fn list_copy_risk_findings(findings: &[KuaishouCopyRiskFinding]) -> String {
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
         请人工在快手创作者中心发布并勾选平台 AI 声明"
            .to_owned()
    })
}

/// `--execute` 硬闸：AI 声明排在广告法高危词之前，在开浏览器之前拒。
fn execute_ai_declaration_gate(plan: &KuaishouPlan) -> Result<(), String> {
    if !plan.ai_declaration_required {
        return Ok(());
    }
    Err("合规包标记了 AI 生成内容（ai_declaration_required=true）：`kuaishou-publish --execute` \
         在开浏览器之前拒，本工具不替 AI 生成内容自动填表发布；\
         请人工在快手创作者中心发布并勾选平台 AI 声明，或确认素材并非 AI 生成后重新打包（不要带 --ai）"
        .to_owned())
}

/// `--execute` 硬闸：有 `high-risk` 命中就在开浏览器之前拒（`notice` 级只警告）。
fn execute_copy_risk_gate(plan: &KuaishouPlan) -> Result<(), String> {
    if plan.copy_risk_high.is_empty() {
        return Ok(());
    }
    Err(format!(
        "合规包命中 {} 处广告法高危词（{}）：`kuaishou-publish --execute` 在开浏览器之前拒，\
         请先改文案再重新打包（`kuaishou-package`），或人工在快手创作者后台手动发表。",
        plan.copy_risk_high.len(),
        list_copy_risk_findings(&plan.copy_risk_high)
    ))
}

/// 发布前重扫最终拼出的 `description`（将填进浏览器的那串字）：`checks.json.passed`
/// 只是打包快照，打包后改 `caption.txt` 或 `tags` 加入禁词/裸域名必须在这里拦下。
fn ensure_live_copy_has_no_forbidden(description: &str) -> Result<(), String> {
    let hits = crate::kuaishou_package::forbidden_hits(description);
    if hits.is_empty() {
        return Ok(());
    }
    Err(format!(
        "发布前重扫实际文案命中 {} 处硬禁词（{}）：文案与打包时检查不一致，\
         请修改后重新运行 kuaishou-package，不要打包后手改包内文件",
        hits.len(),
        hits.iter().take(5).cloned().collect::<Vec<_>>().join("、")
    ))
}

/// 只从 `kuaishou-package` 的产物派生填表计划；读文件、做硬门禁，不联网、不登录。
pub fn plan_from_package(package: &Path) -> Result<KuaishouPlan, String> {
    let (manifest, checks) = validate_package(package)?;
    let (title, description, tags, tags_skipped) = copy_from_package(package, &manifest)?;
    ensure_live_copy_has_no_forbidden(&description)?;
    let ai_declaration_required = checks["ai_declaration_required"].as_bool().unwrap_or(false);
    let copy_risk_high = collect_copy_risk_high(&checks, &description);
    let (images, videos) = collect_media(package, &manifest)?;
    let media_mode = if images.is_empty() {
        "video"
    } else {
        "image-text"
    }
    .to_owned();
    Ok(KuaishouPlan {
        package: package.to_path_buf(),
        title,
        description,
        tags,
        tags_skipped,
        images,
        videos,
        media_mode,
        settings: KuaishouSettings::default(),
        ai_declaration_required,
        copy_risk_high,
    })
}

/// 读 manifest/checks 并做硬门禁：只接受本工具产出的、通过检查的 `kuaishou-package/v1`。
fn validate_package(package: &Path) -> Result<(Value, Value), String> {
    let manifest_path = package.join("manifest.json");
    let manifest_raw = std::fs::read_to_string(&manifest_path)
        .map_err(|e| format!("找不到合规包 {}：{e}", manifest_path.display()))?;
    let manifest: Value =
        serde_json::from_str(&manifest_raw).map_err(|e| format!("manifest.json 解析失败：{e}"))?;
    if manifest["schema"].as_str() != Some("kuaishou-package/v1") {
        return Err("不是 kuaishou-package/v1 合规包，拒绝填表".to_owned());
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
    Ok((manifest, checks))
}

/// 从 manifest + caption 派生标题、描述与话题（话题超出前 3 个只记录不填）。
fn copy_from_package(
    package: &Path,
    manifest: &Value,
) -> Result<(String, String, Vec<String>, Vec<String>), String> {
    let title = manifest["title"].as_str().unwrap_or("").trim().to_owned();
    if title.is_empty() || title == PLACEHOLDER_TITLE {
        return Err("合规包没有真实标题（仍是占位），拒绝填表".to_owned());
    }
    let caption = std::fs::read_to_string(package.join("caption.txt"))
        .map_err(|e| format!("读取 caption.txt 失败：{e}"))?
        .trim()
        .to_owned();
    if caption.is_empty() {
        return Err("合规包 caption.txt 为空，拒绝填表".to_owned());
    }
    let all_tags: Vec<String> = manifest["tags"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str())
                .map(|s| s.trim_start_matches('#').trim().to_owned())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let tags: Vec<String> = all_tags.iter().take(MAX_TAGS).cloned().collect();
    let tags_skipped: Vec<String> = all_tags.iter().skip(MAX_TAGS).cloned().collect();
    let body = strip_leading_title(&caption, &title);
    let body_plain = strip_tag_line(&body, &all_tags);
    let body_trimmed = body_plain.trim();
    if body_trimmed.is_empty() || body_trimmed == PLACEHOLDER_BODY {
        return Err("合规包没有真实正文（仍是占位），拒绝填表".to_owned());
    }
    let description = build_description(&title, body_trimmed, &tags);
    // 话题合计硬门（2027-01-01 真机教训）：strip_tag_line 只剥掉与 tags 相同的追加行，
    // 正文自带的 #话题 行会留下来与前 MAX_TAGS 个话题叠加，平台照样全部计入并在点发布
    // 时打回「话题标签数量超过上限」。这里对最终 description 数话题，超限拒绝填表。
    crate::tag_budget::ensure_topic_budget(&description, MAX_TAGS, "快手")?;
    let desc_chars = description.chars().count();
    if desc_chars > CAPTION_LIMIT {
        return Err(format!(
            "描述共 {desc_chars} 个字符，超过描述上限 {CAPTION_LIMIT}（含标题、正文与话题；2026-12-17 真机校准：526 字符被平台拒绝、488 字符通过），拒绝填表"
        ));
    }
    Ok((title, description, tags, tags_skipped))
}

/// 拼描述：标题空一行 + 正文空一行 + `#话题` 行。话题只拼前 3 个。
fn build_description(title: &str, body: &str, tags: &[String]) -> String {
    let mut out = format!("{title}\n\n{body}");
    if !tags.is_empty() {
        out.push_str("\n\n");
        out.push_str(
            &tags
                .iter()
                .map(|t| format!("#{t}"))
                .collect::<Vec<_>>()
                .join(" "),
        );
    }
    out
}

/// 校验素材：文件必须存在；图片与视频不能混包（快手图文/视频是两个入口）；
/// 一次只允许一条视频。
fn collect_media(package: &Path, manifest: &Value) -> Result<(Vec<PathBuf>, Vec<PathBuf>), String> {
    let mut images = Vec::new();
    let mut videos = Vec::new();
    if let Some(assets) = manifest["assets"].as_array() {
        for entry in assets {
            let Some(rel) = entry["path"].as_str() else {
                continue;
            };
            let full = package.join(rel);
            if !full.exists() {
                return Err(format!("合规包缺少素材 {rel}，拒绝填表"));
            }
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
    if !images.is_empty() && !videos.is_empty() {
        return Err(
            "合规包同时含图片和视频：快手图文与视频是两个入口，请拆包后分别发布".to_owned(),
        );
    }
    if videos.len() > 1 {
        return Err(format!(
            "合规包含 {} 条视频：快手一次只能发一条视频，请拆包后分别发布",
            videos.len()
        ));
    }
    Ok((images, videos))
}

/// caption.txt 首行是标题（打包器写入），描述框已单独拼标题，正文要剥掉它。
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

/// 去掉正文末尾的话题行（话题单独作为 `#话题` 拼在描述末尾，不重复留在正文里）。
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

/// 布局自检：只读地检查投稿页是否有上传控件（file input 或上传按钮）。
/// 纯函数（输入是 DOM 快照文本），可以在不打开浏览器的情况下测。
pub fn layout_selfcheck(dom: &str) -> Result<(), String> {
    let has_file = dom.contains("type=\"file\"") || dom.contains("type='file'");
    let has_upload =
        dom.contains("_upload-btn") || dom.contains("上传视频") || dom.contains("上传图片");
    if has_file || has_upload {
        Ok(())
    } else {
        Err("layout-changed：缺少文件上传 input 或上传按钮".to_owned())
    }
}

/// 判定页面上的按钮文案是不是「发布」而不是草稿/定时发布。
/// 这是防误发的硬闸：草稿类或定时类文案命中一律返回 false；发布词要求精确相等。
pub fn is_publish_button(text: &str) -> bool {
    let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    let lower = compact.to_lowercase();
    if DRAFT_BUTTON_TEXTS
        .iter()
        .any(|d| lower.contains(&d.to_lowercase()))
    {
        return false;
    }
    PUBLISH_BUTTON_TEXTS
        .iter()
        .any(|p| lower == p.to_lowercase())
}

/// 是否只做本地规划：既没要 `--execute` 也没要 `--probe` 时不打开浏览器。
fn is_preview_run(execute: bool, probe: bool) -> bool {
    !execute && !probe
}

/// 命令入口。默认只规划不打开浏览器；`execute` 打开浏览器并填表，但仍停在发布前；
/// 只有 `confirm_publish` 才允许进入"点发布"分支（且回执永远不虚报 Published）。
pub fn run_kuaishou_publish(
    package: &Path,
    execute: bool,
    confirm_publish: bool,
    probe: bool,
    headed: bool,
    settings: KuaishouSettings,
) -> Result<KuaishouReport, String> {
    let mut plan = plan_from_package(package)?;
    plan.settings = settings.normalized()?;
    if is_preview_run(execute, probe) {
        return Ok(KuaishouReport {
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

    // 截图存证目录：跟合规包同级的 publish-log/，与抖音/小红书证据链同纪律。
    let log_dir = plan.package.join("publish-log");
    cdp::run(async move {
        let (mut browser, page) = open_page(headed).await?;
        // 整个流程包进内部 async 块：不论成功/失败/提前返回，都走到下面的优雅关闭，
        // 让 Chrome 把 cookie 刷盘。直接 drop 会 kill Chrome，登录态来不及落盘。
        let outcome: Result<KuaishouReport, String> = async {
        // 导航发出去即生效；创作者中心是 SPA，load 事件常不来，不把导航结局当成功/失败。
        let _ = page.goto(KUAISHOU_UPLOAD_URL).await;
        cdp::sleep_ms(1_500).await;

        let mut logged_in = kuaishou_logged_in(&page).await;
        // 快手登录态只活在 Chrome profile 里，浏览器被强杀或 profile 被清就丢；
        // 扫过一次码就落盘 kuaishou-session.json，下次先用它恢复，不再让人重复扫码。
        if !logged_in && restore_kuaishou_session(&browser, &page).await {
            logged_in = true;
            println!("  ✅ 已从 kuaishou-session.json 恢复快手登录态（无需扫码）");
        }
        if probe {
            if logged_in {
                let _ = save_kuaishou_session(&browser).await;
            }
            return run_probe(&page, plan, &log_dir, logged_in).await;
        }

        // 未登录：headless 下没有窗口可扫，直接提示加 --headed；有头则等本人扫码。
        if !logged_in {
            if !headed {
                return Err(
                    "未检测到快手登录态：headless 模式无法扫码登录，请加 --headed 重新运行登录一次"
                        .to_owned(),
                );
            }
            println!("▶ 请在打开的浏览器里扫码登录快手创作者中心…");
            let waited = wait_logged_in(&page, cdp::login_wait_secs()).await;
            if waited.is_empty() {
                return Err(cdp::login_timeout_message(cdp::login_wait_secs()));
            }
            println!("✓ 登录成功，继续填表。");
        }
        let saved_count = save_kuaishou_session(&browser).await;
        if saved_count == 0 {
            eprintln!("  ⚠ 快手登录态未能写入 kuaishou-session.json，下次可能还要扫码");
        } else {
            println!("  · 已保存 {saved_count} 条快手登录 cookie（下次无需扫码）");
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
                "layout-changed：投稿页 30s 内未出现文件上传 input 或上传按钮；现场截图 {}/00_before_fill.png",
                log_dir.display()
            ));
        }

        // 切图文 tab（仅图文包）→ 上传素材 → 填描述，全程截图存证。
        fill_form(&page, &plan, &log_dir).await?;

        // 默认终点：停在发布前，截图 + PackageReady 回执，绝不点发布。
        if !confirm_publish {
            return Ok(KuaishouReport {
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
        Ok(KuaishouReport {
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

/// `--probe` 只读诊断：截图、打印 URL/登录态/正文片段；已登录时再做布局自检。
/// 不填、不点、不发布。
async fn run_probe(
    page: &Page,
    plan: KuaishouPlan,
    log_dir: &Path,
    logged_in: bool,
) -> Result<KuaishouReport, String> {
    std::fs::create_dir_all(log_dir).ok();
    cdp::shot(page, &log_dir.join("probe.png")).await;
    let url = page.url().await.ok().flatten().unwrap_or_default();
    let body = body_text(page).await;
    println!("[probe] URL={url}");
    println!("[probe] logged_in={logged_in}");
    println!(
        "[probe] body(前300字)={}",
        body.chars().take(300).collect::<String>()
    );
    // 未登录时如实报未登录，不要误报成 layout-changed（那是两种完全不同的处置）。
    if !logged_in {
        return Ok(KuaishouReport {
            plan,
            mode: "probe".to_owned(),
            screenshot: Some(log_dir.join("probe.png")),
            publish_button_text: None,
            logged_in: false,
            verified_state: None,
        });
    }
    let ready = wait_for_editor(page).await;
    let dom = dom_snapshot(page).await;
    println!(
        "[probe] editor_ready={ready}, dom_selfcheck={:?}",
        layout_selfcheck(&dom)
    );
    Ok(KuaishouReport {
        plan,
        mode: "probe".to_owned(),
        screenshot: Some(log_dir.join("probe.png")),
        publish_button_text: None,
        logged_in: true,
        verified_state: None,
    })
}

/// 切图文 tab（仅图文包）→ 上传素材 → 关闭引导遮罩 → 填描述，每步截图存证。不点发布。
async fn fill_form(page: &Page, plan: &KuaishouPlan, log_dir: &Path) -> Result<(), String> {
    if plan.media_mode == "image-text" {
        let switched = click_first_visible_text(page, IMAGE_TAB_LABELS).await;
        println!(
            "  · {}",
            if switched {
                "已切到图文发布"
            } else {
                "图文 tab 未命中，按当前页面继续"
            }
        );
        cdp::sleep_ms(1_000).await;
    }
    let (files, kind): (&[PathBuf], &str) = if plan.media_mode == "image-text" {
        if plan.images.is_empty() {
            return Err("快手图文包没有图片素材，拒绝空表单投稿".to_owned());
        }
        (&plan.images, "image")
    } else {
        if plan.videos.is_empty() {
            return Err("快手视频包没有视频素材，拒绝空表单投稿".to_owned());
        }
        (&plan.videos, "video")
    };
    let uploaded = upload_with_retry(page, files, kind).await;
    cdp::shot(page, &log_dir.join("01_after_upload.png")).await;
    println!(
        "  · {}上传{}（{} 个）",
        if kind == "image" { "图片" } else { "视频" },
        if uploaded { "完成" } else { "未完成" },
        files.len()
    );
    if !uploaded {
        return Err(
            "素材上传未完成（上传失败/超时），未点发布；现场见 01_after_upload.png".to_owned(),
        );
    }
    dismiss_guide_overlay(page).await;
    if !focus_desc_editor(page).await {
        return Err("找不到描述编辑框（layout-changed），未点发布".to_owned());
    }
    cdp::sleep_ms(300).await;
    page.execute(InsertTextParams::new(plan.description.clone()))
        .await
        .map_err(|e| format!("填写描述失败：{e}"))?;
    cdp::sleep_ms(300).await;
    if plan.tags_skipped.is_empty() {
        println!("  · 描述已填：话题 {} 个", plan.tags.len());
    } else {
        println!(
            "  · 描述已填：话题 {} 个（另 {} 个超出前 {MAX_TAGS} 个上限未填：{}）",
            plan.tags.len(),
            plan.tags_skipped.len(),
            plan.tags_skipped.join("、")
        );
    }
    if !plan.settings.is_empty() {
        apply_settings(page, plan).await;
    }
    cdp::shot(page, &log_dir.join("02_after_body.png")).await;
    Ok(())
}

// ── 填表后的可选设置项：音乐 / 关联热点 / 作者声明（2026-12-16 真机校准） ──

/// 「添加音乐」入口定位：页面用 DIV（不是 button），按文本精确匹配后取最小可见元素。
const MUSIC_ENTRY_JS: &str = r#"(() => {
  const vis = e => e && e.getClientRects().length > 0;
  const hits = [...document.querySelectorAll('*')].filter(e => vis(e) && (e.textContent||'').trim() === '添加音乐')
    .map(e => ({e, r:e.getBoundingClientRect()})).filter(o => o.r.width > 0 && o.r.width < 200)
    .sort((a,b) => (a.r.width*a.r.height) - (b.r.width*b.r.height));
  if (!hits.length) return '';
  const el = hits[0].e; el.scrollIntoView({block:'center',behavior:'instant'});
  const r = el.getBoundingClientRect();
  return JSON.stringify({x:r.x+r.width/2, y:r.y+r.height/2});
})()"#;

/// 音乐抽屉（antd Drawer，覆盖页面右侧）里的搜索 input。
const MUSIC_SEARCH_INPUT_JS: &str = r#"(() => {
  const vis = e => e && e.getClientRects().length > 0;
  const scope = [...document.querySelectorAll('.ant-drawer')].find(vis);
  const e = scope && [...scope.querySelectorAll('input')].find(vis);
  if (!e) return '';
  const r = e.getBoundingClientRect();
  return JSON.stringify({x:r.x+r.width/2, y:r.y+r.height/2});
})()"#;

/// 搜索结果第一行的「添加」按钮：真机是 `_button_*` 的 DIV，不是 `<button>`。
const MUSIC_ADD_BUTTON_JS: &str = r#"(() => {
  const vis = e => e && e.getClientRects().length > 0;
  const scope = [...document.querySelectorAll('.ant-drawer')].find(vis);
  if (!scope) return '';
  const btn = [...scope.querySelectorAll('[class*="_button"], [class*="btn"], button')]
    .filter(e => vis(e) && (e.textContent||'').trim() === '添加')
    .map(e => e.getBoundingClientRect()).filter(r => r.width > 0 && r.height > 0)
    .sort((a,b) => a.y - b.y)[0];
  if (!btn) return '';
  return JSON.stringify({x:btn.x+btn.width/2, y:btn.y+btn.height/2});
})()"#;

/// 音乐是否真的落进表单：添加成功后「添加音乐」行变成歌名 +「更换音乐 / 删除」，
/// 发布助手显示「作品已添加音乐」。
const MUSIC_ADDED_JS: &str = r#"(() => {
  const text = document.body.innerText || '';
  return text.includes('作品已添加音乐') || text.includes('更换音乐');
})()"#;

/// 抽屉还开着吗（只认有真实尺寸的 `.ant-drawer`，避开动画/隐藏兜底节点）。
const DRAWER_OPEN_JS: &str = r#"(() => {
  const open = [...document.querySelectorAll('.ant-drawer')]
    .some(e => { const r = e.getBoundingClientRect(); return r.width > 0 && r.height > 0; });
  return open;
})()"#;

/// 点抽屉自带的关闭按钮（X）。
const DRAWER_CLOSE_JS: &str = r#"(() => {
  const vis = e => e && e.getClientRects().length > 0;
  const scope = [...document.querySelectorAll('.ant-drawer')].find(vis);
  if (!scope) return true;
  const x = [...scope.querySelectorAll('.ant-drawer-close, button[aria-label="Close"]')].find(vis);
  if (!x) return false;
  x.click();
  return true;
})()"#;

/// 「关联热点」输入框定位：从 placeholder 文案向上找可见 input。
const HOTSPOT_INPUT_JS: &str = r#"(() => {
  const vis = e => e && e.getClientRects().length > 0;
  const ph = [...document.querySelectorAll('*')].find(e => vis(e) && (e.textContent||'').trim() === '输入你想关联的热点');
  let box = ph;
  for (let i = 0; i < 5 && box; i++) {
    const inp = box.querySelector && [...box.querySelectorAll('input')].find(vis);
    if (inp) { inp.scrollIntoView({block:'center',behavior:'instant'}); const r = inp.getBoundingClientRect(); return JSON.stringify({x:r.x+r.width/2, y:r.y+r.height/2}); }
    box = box.parentElement;
  }
  return '';
})()"#;

/// 可见的 ant-select 下拉文本（热点搜索无结果时显示「未找到相关热点」）。
const HOTSPOT_DROPDOWN_TEXT_JS: &str = r#"(() => {
  const vis = e => e && e.getClientRects().length > 0;
  const dd = [...document.querySelectorAll('.ant-select-dropdown')].find(vis);
  return dd ? (dd.innerText || '') : '';
})()"#;

/// 热点下拉第一条可选项的中心坐标。
const HOTSPOT_OPTION_JS: &str = r#"(() => {
  const vis = e => e && e.getClientRects().length > 0;
  const dd = [...document.querySelectorAll('.ant-select-dropdown')].find(vis);
  if (!dd) return '';
  const opt = [...dd.querySelectorAll('.ant-select-item-option')].find(vis);
  if (!opt) return '';
  const r = opt.getBoundingClientRect();
  return JSON.stringify({x:r.x+r.width/2, y:r.y+r.height/2});
})()"#;

/// 热点是否已选中：placeholder 文案不再可见。
const HOTSPOT_PLACEHOLDER_GONE_JS: &str = r#"(() => {
  const vis = e => e && e.getClientRects().length > 0;
  return ![...document.querySelectorAll('*')].some(e => vis(e) && (e.textContent||'').trim() === '输入你想关联的热点');
})()"#;

/// 当前下拉里的热点条目标题列表（JSON 数组）；优先取 option 的 label 属性。
const HOTSPOT_OPTIONS_JS: &str = r#"(() => {
  const vis = e => e && e.getClientRects().length > 0;
  const dd = [...document.querySelectorAll('.ant-select-dropdown')].find(vis);
  if (!dd) return '';
  const opts = [...dd.querySelectorAll('.ant-select-item-option')].filter(vis)
    .map(o => (o.getAttribute('label') || o.innerText || '').replace(/\s+/g, ' ').trim())
    .filter(Boolean);
  return JSON.stringify(opts);
})()"#;

/// 全选当前聚焦输入框内容（换搜索词前用）。
const SELECT_ALL_ACTIVE_JS: &str = r#"(() => {
  const a = document.activeElement;
  if (a && a.select) a.select();
  return true;
})()"#;

/// 关掉残留热点下拉：发 Escape 并 blur，避免盖住下面的「作者声明」。
const HOTSPOT_DISMISS_JS: &str = r#"(() => {
  const active = document.activeElement;
  const target = active || document.body;
  if (target && target.dispatchEvent) {
    target.dispatchEvent(new KeyboardEvent('keydown', {key:'Escape', code:'Escape', keyCode:27, which:27, bubbles:true}));
  }
  if (active && active.blur) active.blur();
  return true;
})()"#;

/// 「作者声明」下拉框：placeholder「为作品添加补充说明」所在的 ant-select 盒子。
const AUTHOR_SELECT_BOX_JS: &str = r#"(() => {
  const vis = e => e && e.getClientRects().length > 0;
  const ph = [...document.querySelectorAll('*')].find(e => vis(e) && (e.textContent||'').trim() === '为作品添加补充说明');
  if (!ph) return '';
  const box = ph.closest('.ant-select') || ph.parentElement;
  box.scrollIntoView({block:'center',behavior:'instant'});
  const r = box.getBoundingClientRect();
  return JSON.stringify({x:r.x+r.width/2, y:r.y+r.height/2});
})()"#;

/// 作者声明下拉里精确匹配目标选项文案的中心坐标（文案来自 `resolve_declaration`）。
fn author_option_js(label: &str) -> String {
    let label_js = cdp::js_str(label);
    format!(
        r#"(() => {{
  const vis = e => e && e.getClientRects().length > 0;
  const opts = [...document.querySelectorAll('.ant-select-item-option-content')].filter(vis);
  const hit = opts.find(e => (e.textContent||'').trim() === {label_js});
  if (!hit) return '';
  const r = hit.getBoundingClientRect();
  return JSON.stringify({{x:r.x+r.width/2, y:r.y+r.height/2}});
}})()"#
    )
}

/// 作者声明是否真的选中：页面可见目标文案且 placeholder 不再可见（下拉里藏着的不算）。
fn declaration_applied_js(label: &str) -> String {
    let label_js = cdp::js_str(label);
    format!(
        r#"(() => {{
  const vis = e => e && e.getClientRects().length > 0;
  const shown = [...document.querySelectorAll('*')].some(e =>
    vis(e) && (e.textContent||'').trim() === {label_js} && !e.closest('.ant-select-dropdown'));
  const placeholder = [...document.querySelectorAll('*')].some(e => vis(e) && (e.textContent||'').trim() === '为作品添加补充说明');
  return shown && !placeholder;
}})()"#
    )
}

async fn eval_text(page: &Page, js: &str) -> String {
    page.evaluate(js)
        .await
        .ok()
        .and_then(|v| v.value().and_then(|x| x.as_str().map(str::to_owned)))
        .unwrap_or_default()
}

async fn eval_bool(page: &Page, js: &str) -> bool {
    page.evaluate(js)
        .await
        .ok()
        .and_then(|v| v.value().and_then(|x| x.as_bool()))
        .unwrap_or(false)
}

async fn js_point(page: &Page, js: &str) -> Option<(f64, f64)> {
    parse_xy(&eval_text(page, js).await)
}

async fn click_point(page: &Page, point: Option<(f64, f64)>) -> bool {
    match point {
        Some((x, y)) => page.click(Point { x, y }).await.is_ok(),
        None => false,
    }
}

/// 关闭残留的音乐抽屉（点 X，仍开着就点左侧遮罩），避免挡住下方设置项。
async fn close_music_drawer(page: &Page) {
    let _ = eval_bool(page, DRAWER_CLOSE_JS).await;
    cdp::sleep_ms(400).await;
    if eval_bool(page, DRAWER_OPEN_JS).await {
        let _ = page.click(Point { x: 460.0, y: 420.0 }).await;
        cdp::sleep_ms(400).await;
    }
}

enum MusicSearch {
    Added,
    NoResult,
    Unverified,
}

/// 在已打开的音乐抽屉里搜一个词并点第一条「添加」；返回是否真正落进表单。
async fn search_music(page: &Page, keyword: &str) -> MusicSearch {
    if !click_point(page, js_point(page, MUSIC_SEARCH_INPUT_JS).await).await {
        return MusicSearch::NoResult;
    }
    cdp::sleep_ms(300).await;
    let _ = page.evaluate(SELECT_ALL_ACTIVE_JS).await;
    if page
        .execute(InsertTextParams::new(keyword.to_owned()))
        .await
        .is_err()
    {
        return MusicSearch::NoResult;
    }
    cdp::sleep_ms(2_000).await;
    if !click_point(page, js_point(page, MUSIC_ADD_BUTTON_JS).await).await {
        return MusicSearch::NoResult;
    }
    cdp::sleep_ms(2_000).await;
    if eval_bool(page, MUSIC_ADDED_JS).await {
        MusicSearch::Added
    } else {
        MusicSearch::Unverified
    }
}

/// 兜底热门音乐：重开抽屉（清掉搜索词），点默认列表第一首的「添加」。
async fn add_popular_music(page: &Page) {
    close_music_drawer(page).await;
    cdp::sleep_ms(500).await;
    if !click_point(page, js_point(page, MUSIC_ENTRY_JS).await).await {
        println!("  · 音乐：未找到「添加音乐」入口，跳过");
        return;
    }
    cdp::sleep_ms(1_500).await;
    if !click_point(page, js_point(page, MUSIC_ADD_BUTTON_JS).await).await {
        println!("  · 音乐：默认列表没有可添加的热门音乐，未设置");
        close_music_drawer(page).await;
        return;
    }
    cdp::sleep_ms(2_000).await;
    if eval_bool(page, MUSIC_ADDED_JS).await {
        println!("  · 音乐：内容关键词未匹配，已添加默认热门音乐（列表第一首）");
    } else {
        println!("  · 音乐：已点默认热门音乐的「添加」，但页面未确认生效，请人工核对");
    }
}

/// 按内容自动选音乐：候选词最多试 3 次，全无结果回退默认热门音乐。
async fn add_music_auto(page: &Page, plan: &KuaishouPlan) {
    if !click_point(page, js_point(page, MUSIC_ENTRY_JS).await).await {
        println!("  · 音乐：未找到「添加音乐」入口，跳过");
        return;
    }
    cdp::sleep_ms(1_500).await;
    let keywords = hotspot_candidates(
        &plan.title,
        &plan.tags,
        &plan.description,
        &[],
        HOTSPOT_MAX_ATTEMPTS,
    );
    let total = keywords.len();
    for (idx, kw) in keywords.iter().enumerate() {
        match search_music(page, kw).await {
            MusicSearch::Added => {
                println!("  · 音乐：按内容第 {}/{total} 次搜「{kw}」已添加", idx + 1);
                return;
            }
            MusicSearch::Unverified => {
                println!("  · 音乐：已点「{kw}」结果的添加，但页面未确认生效，请人工核对");
                return;
            }
            MusicSearch::NoResult => {
                println!(
                    "  · 音乐：按内容第 {}/{total} 次搜「{kw}」没有可添加的结果",
                    idx + 1
                );
            }
        }
    }
    if keywords.is_empty() {
        println!("  · 音乐：文章内容里提不出可用的音乐搜索词，改用热门音乐");
    }
    add_popular_music(page).await;
}

/// 音乐：打开「添加音乐」抽屉 → 输关键词 → 点第一条结果的「添加」按钮。
/// 全程软失败：找不到入口/搜索框/结果都只打印原因，不阻断填表与发布。
async fn add_music(page: &Page, keyword: &str, plan: &KuaishouPlan) {
    if keyword == MUSIC_AUTO {
        add_music_auto(page, plan).await;
        return;
    }
    if !click_point(page, js_point(page, MUSIC_ENTRY_JS).await).await {
        println!("  · 音乐：未找到「添加音乐」入口，跳过");
        return;
    }
    cdp::sleep_ms(1_500).await;
    match search_music(page, keyword).await {
        MusicSearch::Added => {
            println!("  · 音乐：已添加搜索结果第一首（搜索词「{keyword}」）");
        }
        MusicSearch::Unverified => {
            println!("  · 音乐：已点结果「添加」，但页面未确认生效，请人工核对");
        }
        MusicSearch::NoResult => {
            println!("  · 音乐：搜索「{keyword}」没有可添加的结果，未设置");
            close_music_drawer(page).await;
        }
    }
}

async fn dismiss_hotspot_dropdown(page: &Page) {
    let _ = page.evaluate(HOTSPOT_DISMISS_JS).await;
    cdp::sleep_ms(300).await;
}

async fn read_hotspot_titles(page: &Page) -> Vec<String> {
    let raw = eval_text(page, HOTSPOT_OPTIONS_JS).await;
    serde_json::from_str::<Vec<String>>(&raw).unwrap_or_default()
}

/// 点开热点输入框等下拉出现并返回当前热榜条目；最多试 3 次防首点未展开。
async fn open_hotspot_dropdown(page: &Page) -> Vec<String> {
    for _ in 0..3 {
        if !click_point(page, js_point(page, HOTSPOT_INPUT_JS).await).await {
            return Vec::new();
        }
        cdp::sleep_ms(900).await;
        let titles = read_hotspot_titles(page).await;
        if !titles.is_empty() {
            return titles;
        }
    }
    Vec::new()
}

/// 输入搜索词后轮询下拉结果：等到「未找到相关热点」或条目与初始热榜不同
/// （证明平台已按关键词筛过），避免把还没刷新的旧热榜当命中。
async fn wait_hotspot_result(page: &Page, initial: &[String]) -> String {
    cdp::sleep_ms(1_200).await;
    for _ in 0..6 {
        let txt = eval_text(page, HOTSPOT_DROPDOWN_TEXT_JS).await;
        if txt.contains(HOTSPOT_EMPTY_TEXT) {
            return txt;
        }
        let titles = read_hotspot_titles(page).await;
        if !titles.is_empty() && titles != initial {
            return txt;
        }
        cdp::sleep_ms(400).await;
    }
    String::new()
}

async fn type_hotspot_keyword(page: &Page, keyword: &str) -> bool {
    let _ = page.evaluate(SELECT_ALL_ACTIVE_JS).await;
    page.execute(InsertTextParams::new(keyword.to_owned()))
        .await
        .is_ok()
}

enum HotspotSearch {
    Linked(String),
    Empty,
    Unverified,
    InputFailed,
    NoOption,
}

/// 在当前已展开的热点下拉里搜一个词：命中就点第一条并回读校验，无结果返回 Empty。
async fn search_hotspot(page: &Page, keyword: &str, initial: &[String]) -> HotspotSearch {
    if !type_hotspot_keyword(page, keyword).await {
        return HotspotSearch::InputFailed;
    }
    let txt = wait_hotspot_result(page, initial).await;
    if txt.trim().is_empty() || txt.contains(HOTSPOT_EMPTY_TEXT) {
        return HotspotSearch::Empty;
    }
    let matched = read_hotspot_titles(page)
        .await
        .first()
        .cloned()
        .unwrap_or_default();
    if !click_point(page, js_point(page, HOTSPOT_OPTION_JS).await).await {
        return HotspotSearch::NoOption;
    }
    cdp::sleep_ms(800).await;
    if eval_bool(page, HOTSPOT_PLACEHOLDER_GONE_JS).await {
        HotspotSearch::Linked(matched)
    } else {
        HotspotSearch::Unverified
    }
}

fn print_hotspot_board(initial: &[String]) {
    if !initial.is_empty() {
        println!("  · 热点：平台当前热榜：{}", initial.join(" / "));
    }
}

/// 关联热点入口：显式关键词搜一次；`auto` 按文章内容最多搜 3 次，全无匹配不关联。
async fn link_hotspot(page: &Page, keyword: &str, plan: &KuaishouPlan) {
    let initial = open_hotspot_dropdown(page).await;
    if initial.is_empty() {
        println!("  · 热点：未找到「关联热点」输入框或下拉未展开，跳过");
        dismiss_hotspot_dropdown(page).await;
        return;
    }
    if keyword == HOTSPOT_AUTO {
        link_hotspot_auto(page, plan, &initial).await;
        return;
    }
    match search_hotspot(page, keyword, &initial).await {
        HotspotSearch::Linked(title) => {
            println!("  · 热点：已关联搜索结果第一条（搜索词「{keyword}」）：{title}");
        }
        HotspotSearch::Unverified => {
            println!("  · 热点：已点选搜索结果「{keyword}」，但页面未确认生效，请人工核对");
        }
        HotspotSearch::Empty | HotspotSearch::NoOption | HotspotSearch::InputFailed => {
            println!("  · 热点：搜索「{keyword}」没有平台匹配的热点，未关联");
            dismiss_hotspot_dropdown(page).await;
            print_hotspot_board(&initial);
        }
    }
}

/// 按内容自动找热点：候选词来自 `hotspot_candidates`，最多试 3 次；
/// 平台有匹配就关联第一条，3 次都没匹配就如实跳过并列出当前热榜。
async fn link_hotspot_auto(page: &Page, plan: &KuaishouPlan, initial: &[String]) {
    let keywords = hotspot_candidates(
        &plan.title,
        &plan.tags,
        &plan.description,
        initial,
        HOTSPOT_MAX_ATTEMPTS,
    );
    if keywords.is_empty() {
        println!("  · 热点：文章内容里提不出可用热点关键词，未关联");
        dismiss_hotspot_dropdown(page).await;
        return;
    }
    let total = keywords.len();
    for (idx, kw) in keywords.iter().enumerate() {
        if idx > 0 {
            dismiss_hotspot_dropdown(page).await;
            if open_hotspot_dropdown(page).await.is_empty() {
                break;
            }
        }
        match search_hotspot(page, kw, initial).await {
            HotspotSearch::Linked(title) => {
                println!(
                    "  · 热点：按内容第 {}/{total} 次搜「{kw}」命中，已关联「{title}」",
                    idx + 1
                );
                return;
            }
            HotspotSearch::Unverified => {
                println!("  · 热点：已点选「{kw}」匹配的热点，但页面未确认生效，请人工核对");
                return;
            }
            HotspotSearch::Empty => {
                println!(
                    "  · 热点：按内容第 {}/{total} 次搜「{kw}」没有平台匹配",
                    idx + 1
                );
                dismiss_hotspot_dropdown(page).await;
            }
            HotspotSearch::NoOption | HotspotSearch::InputFailed => {
                println!("  · 热点：搜「{kw}」时输入或选项定位失败，跳过该词");
                dismiss_hotspot_dropdown(page).await;
            }
        }
    }
    println!(
        "  · 热点：按内容试了 {total} 次（{}）均未匹配，未关联",
        keywords.join("、")
    );
    print_hotspot_board(initial);
}

/// 作者声明：打开下拉 → 点与完整选项文案精确匹配的那一项 → 回读确认。
async fn pick_declaration(page: &Page, declare: &str) {
    if !click_point(page, js_point(page, AUTHOR_SELECT_BOX_JS).await).await {
        println!("  · 作者声明：未找到声明下拉框，跳过");
        return;
    }
    cdp::sleep_ms(1_500).await;
    let option = js_point(page, &author_option_js(declare)).await;
    if !click_point(page, option).await {
        println!("  · 作者声明：下拉里没找到「{declare}」，跳过");
        return;
    }
    cdp::sleep_ms(800).await;
    if eval_bool(page, &declaration_applied_js(declare)).await {
        println!("  · 作者声明：已选「{declare}」");
    } else {
        println!("  · 作者声明：已点选「{declare}」，但页面未确认生效，请人工核对");
    }
}

/// 按计划顺序应用可选设置：音乐 → 关联热点 → 作者声明。每项独立软失败。
async fn apply_settings(page: &Page, plan: &KuaishouPlan) {
    if let Some(keyword) = &plan.settings.music {
        add_music(page, keyword, plan).await;
    }
    if let Some(keyword) = &plan.settings.hotspot {
        link_hotspot(page, keyword, plan).await;
    }
    if let Some(declare) = &plan.settings.declare {
        pick_declaration(page, declare).await;
    }
}

/// 关闭新手引导/遮罩（软失败：没找到就继续，不阻断）。
async fn dismiss_guide_overlay(page: &Page) {
    for label in ["我知道了", "跳过", "关闭"] {
        if click_exact_visible_text_in(page, "button,span", label).await {
            cdp::sleep_ms(500).await;
            return;
        }
    }
}

/// 定位描述编辑器的 JS：优先找「描述」标签后紧跟的可见 contenteditable/textarea，
/// 回退到第一个可见编辑器；聚焦并全选已有内容，让后续 CDP InsertText 覆盖旧文本。
const FOCUS_DESC_EDITOR_JS: &str = r#"(() => {
  const EDITOR = `div[contenteditable='true'], [contenteditable='true'], textarea`;
  const visible = (e) => e && e.getClientRects().length > 0;
  const pick = () => {
    const labels = [...document.querySelectorAll('*')].filter(e =>
      e.children.length === 0 && (e.textContent||'').trim() === '描述' && visible(e));
    for (const label of labels) {
      let p = label;
      for (let i = 0; i < 6 && p; i++) {
        p = p.parentElement;
        if (!p) break;
        const c = [...p.querySelectorAll(EDITOR)].find(visible);
        if (c) return c;
        const sib = p.nextElementSibling;
        if (sib) {
          const inside = [...sib.querySelectorAll(EDITOR)].find(visible);
          if (inside) return inside;
          if (sib.matches && sib.matches(EDITOR) && visible(sib)) return sib;
        }
      }
    }
    const all = [...document.querySelectorAll(EDITOR)].filter(visible);
    return all.find(e => e.tagName === 'TEXTAREA') || all[0] || null;
  };
  const e = pick();
  if (!e) return false;
  e.scrollIntoView({block:'center',behavior:'instant'});
  e.focus();
  try {
    if (e.tagName === 'TEXTAREA') {
      e.select();
    } else {
      const r = document.createRange();
      r.selectNodeContents(e);
      const s = window.getSelection();
      s.removeAllRanges();
      s.addRange(r);
    }
  } catch (_) {}
  return true;
})()"#;

/// 聚焦并全选描述编辑器（只读定位 + focus，不提交）。失败返回 false。
async fn focus_desc_editor(page: &Page) -> bool {
    page.evaluate(FOCUS_DESC_EDITOR_JS)
        .await
        .ok()
        .and_then(|v| v.value().and_then(|b| b.as_bool()))
        .unwrap_or(false)
}

/// 上传完成判据（纯函数）：没有失败词、没有进行中文案，且（已有媒体预览或出现完成标记）。
fn upload_progress_done(body: &str, media_present: bool) -> bool {
    if UPLOAD_FAIL_KEYWORDS.iter().any(|k| body.contains(k)) {
        return false;
    }
    if UPLOAD_IN_PROGRESS_KEYWORDS.iter().any(|k| body.contains(k)) {
        return false;
    }
    media_present || UPLOAD_DONE_KEYWORDS.iter().any(|k| body.contains(k))
}

/// 上传失败后是否还允许重试：失败且已重试次数小于上限（最多 2 次）。
fn should_retry_upload(failed: bool, retried: u32) -> bool {
    failed && retried < 2
}

/// 素材上传并等完成：检测到失败就重设 files 重试（最多 2 次），最多等 120s。
/// 成功态以「无失败/无进行中 + 预览或完成标记」为准。
async fn upload_with_retry(page: &Page, files: &[PathBuf], kind: &str) -> bool {
    if let Err(e) = upload_files(page, files, kind).await {
        println!("  · 上传设置失败：{e}");
        return false;
    }
    cdp::sleep_ms(2_000).await;
    let mut retried = 0u32;
    for _ in 0..120 {
        cdp::sleep_ms(1_000).await;
        let body = body_text(page).await;
        let failed = UPLOAD_FAIL_KEYWORDS.iter().any(|k| body.contains(k));
        if should_retry_upload(failed, retried) {
            retried += 1;
            println!("  · 检测到上传失败，第 {retried} 次重试上传");
            if upload_files(page, files, kind).await.is_err() {
                return false;
            }
            cdp::sleep_ms(2_000).await;
            continue;
        }
        if failed {
            return false;
        }
        if upload_progress_done(&body, has_upload_preview(page, kind).await) {
            return true;
        }
    }
    false
}

/// 页面是否已出现上传预览（视频预览 / 图片缩略图）。
async fn has_upload_preview(page: &Page, kind: &str) -> bool {
    let js = if kind == "video" {
        "(() => document.querySelectorAll('.progress-div video, video').length > 0)()"
    } else {
        "(() => document.querySelectorAll('.progress-div img, .progress-div canvas').length > 0)()"
    };
    page.evaluate(js)
        .await
        .ok()
        .and_then(|v| v.value().and_then(|b| b.as_bool()))
        .unwrap_or(false)
}

/// 标记匹配 accept 的上传 input（只打标记，不设 files、不点击、不提交）。
/// 优先可见 input；隐藏的 AntD 上传 input 也要标记（图文失败重试靠它）。
fn mark_upload_input_js(selectors: &[&str], kind: &str) -> String {
    let sels = serde_json::to_string(selectors).unwrap_or_else(|_| "[]".to_owned());
    let accept_re = if kind == "video" {
        r"/video\/|\.(mp4|mov)/i"
    } else {
        r"/image\/|\.(jpg|jpeg|png|webp|gif)/i"
    };
    format!(
        r#"(() => {{
      const KIND = {accept_re};
      const SELS = {sels};
      const roots = [];
      const walk = (r) => {{ roots.push(r); let a; try {{ a = r.querySelectorAll('*'); }} catch(e){{ return; }}
        for (let i=0;i<a.length;i++) if (a[i].shadowRoot) walk(a[i].shadowRoot); }};
      walk(document);
      for (const old of document.querySelectorAll('[data-moonpub-upload]')) old.removeAttribute('data-moonpub-upload');
      const pick = [];
      for (const r of roots) {{
        for (const sel of SELS) {{
          for (const el of r.querySelectorAll(sel)) {{
            const acc = el.getAttribute('accept') || '';
            if (acc && !KIND.test(acc)) continue;
            pick.push(el);
          }}
        }}
      }}
      pick.sort((a,b) => (b.getClientRects().length > 0 ? 1 : 0) - (a.getClientRects().length > 0 ? 1 : 0));
      if (!pick.length) return '';
      const best = pick[0];
      best.setAttribute('data-moonpub-upload', '1');
      return 'ok:' + (best.getAttribute('accept') || '');
    }})()"#
    )
}

/// 把素材文件路径转成 CDP 可用的绝对路径：Chrome 进程的 cwd 与 CLI 不同，
/// 传相对路径（如 `pkg/assets/01.jpg`）会让 File 对象 size=0、FileReader 报
/// NotReadableError（真机 2026-12-16 实测）。canonicalize 失败时原样保留。
fn upload_path_strings(files: &[PathBuf]) -> Vec<String> {
    files
        .iter()
        .map(|p| {
            std::fs::canonicalize(p)
                .unwrap_or_else(|_| p.clone())
                .to_string_lossy()
                .into_owned()
        })
        .collect()
}

/// 上传素材：优先走真实用户路径——开启 fileChooser 拦截 → CDP 可信点击「上传图片 / 上传视频」
/// 按钮 → 用 `Page.fileChooserOpened` 的 backendNodeId 调 `DOM.setFileInputFiles`。
/// 真机 2026-12-16：页面上的隐藏 input 在未点击按钮前直接设 files 不触发上传
/// （`files` 立刻回到 0、页面无任何变化）；参考实现同样走 file chooser 流程。
/// file chooser 拿不到时回退到「JS 标记 input → DOM.setFileInputFiles」。
async fn upload_files(page: &Page, files: &[PathBuf], kind: &str) -> Result<(), String> {
    let paths = upload_path_strings(files);
    if let Some(backend_node_id) = open_file_chooser(page, kind).await {
        let params = SetFileInputFilesParams::builder()
            .files(paths.clone())
            .backend_node_id(backend_node_id)
            .build()
            .map_err(|e| e.to_string())?;
        let res = tokio::time::timeout(
            Duration::from_millis(CDP_CALL_TIMEOUT_MS),
            page.execute(params),
        )
        .await;
        let _ = page
            .execute(SetInterceptFileChooserDialogParams::new(false))
            .await;
        match res {
            Ok(Ok(_)) => return Ok(()),
            Ok(Err(e)) => return Err(format!("上传素材（file chooser）: {e}")),
            Err(_) => return Err("上传素材（file chooser）超时；未填、未发布".to_owned()),
        }
    }
    let _ = page
        .execute(SetInterceptFileChooserDialogParams::new(false))
        .await;
    upload_via_marked_input(page, paths, kind).await
}

/// 开启 file chooser 拦截并点击上传按钮，返回 `fileChooserOpened` 事件里的 backendNodeId。
/// 拿不到（按钮没找到 / 事件超时）返回 None，由外层回退。
async fn open_file_chooser(
    page: &Page,
    kind: &str,
) -> Option<chromiumoxide::cdp::browser_protocol::dom::BackendNodeId> {
    let label = if kind == "image" {
        "上传图片"
    } else {
        "上传视频"
    };
    let _ = page
        .execute(
            PageEnableParams::builder()
                .enable_file_chooser_opened_event(true)
                .build(),
        )
        .await;
    page.execute(SetInterceptFileChooserDialogParams::new(true))
        .await
        .ok()?;
    let mut events = page.event_listener::<EventFileChooserOpened>().await.ok()?;
    let clicked = click_upload_button(page, label).await;
    if !clicked {
        return None;
    }
    let ev = tokio::time::timeout(Duration::from_secs(5), events.next())
        .await
        .ok()??;
    ev.backend_node_id
}

/// 点击可见的「上传图片 / 上传视频」按钮（CDP 可信坐标点击）。
async fn click_upload_button(page: &Page, label: &str) -> bool {
    let label_js = cdp::js_str(label);
    let raw = page
        .evaluate(format!(
            "(() => {{ const btns=[...document.querySelectorAll('button[class*=\"upload-btn\"]')];\
             const e=btns.find(b => b.getClientRects().length>0 && (b.textContent||'').trim().includes({label_js}));\
             if(!e) return ''; e.scrollIntoView({{block:'center',behavior:'instant'}});\
             const r=e.getBoundingClientRect(); return JSON.stringify({{x:r.x+r.width/2,y:r.y+r.height/2}}); }})()"
        ))
        .await
        .ok()
        .and_then(|v| v.value().and_then(|x| x.as_str().map(str::to_owned)))
        .unwrap_or_default();
    if let Some((x, y)) = parse_xy(&raw)
        && page.click(Point { x, y }).await.is_ok()
    {
        return true;
    }
    click_first_visible_text(page, &[label]).await
}

/// 回退路径：JS 标记 input → CDP DOM.setFileInputFiles（nodeId）。
async fn upload_via_marked_input(
    page: &Page,
    paths: Vec<String>,
    kind: &str,
) -> Result<(), String> {
    let mark = page
        .evaluate(mark_upload_input_js(UPLOAD_INPUT_SELECTORS, kind))
        .await
        .ok()
        .and_then(|v| v.value().and_then(|x| x.as_str().map(str::to_owned)))
        .unwrap_or_default();
    if !mark.starts_with("ok:") {
        return Err(format!(
            "发布页没有匹配的 {kind} 上传 input（标记={mark}）；未填、未发布"
        ));
    }
    let doc = page
        .execute(GetDocumentParams::builder().depth(0).pierce(true).build())
        .await
        .map_err(|e| format!("DOM.getDocument: {e}"))?;
    let query = page
        .execute(QuerySelectorParams::new(
            doc.result.root.node_id,
            "input[data-moonpub-upload='1']",
        ))
        .await
        .map_err(|e| format!("查询上传 input: {e}"))?;
    let params = SetFileInputFilesParams::builder()
        .files(paths)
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
        Ok(Err(e)) => Err(format!("上传素材: {e}")),
        Err(_) => Err("上传素材超时（页面可能已崩溃）；未填、未发布".to_owned()),
    }
}

/// 发布确认弹窗主按钮 JS：只在 AntD 居中确认弹窗内找 primary 按钮，不全局盲点。
/// 「作品信息（1/4）」引导弹窗：新版上传视频并填完描述后自动弹出，带遮罩挡住
/// 发布按钮。只认弹窗本体（文案很短且含「作品信息」「下一步」），点它的关闭 X。
const WORK_INFO_MODAL_CLOSE_JS: &str = r#"(() => {
  const els = [...document.querySelectorAll('div,section')];
  for (const m of els) {
    const t = m.innerText || '';
    if (!t.includes('作品信息') || !t.includes('下一步')) continue;
    if (t.length > 120) continue;
    const close = m.querySelector('.ant-modal-close, [aria-label="Close"], [class*="modal-close"]');
    if (!close) continue;
    const r = close.getBoundingClientRect();
    if (r.width > 0 && r.height > 0) {
      return JSON.stringify({ x: r.x + r.width / 2, y: r.y + r.height / 2 });
    }
  }
  return '';
})()"#;

/// 关掉「作品信息」引导弹窗（软失败：没有就继续）。关掉后遮罩同步消失，发布按钮可点。
async fn close_work_info_modal(page: &Page) -> bool {
    let raw = page
        .evaluate(WORK_INFO_MODAL_CLOSE_JS)
        .await
        .ok()
        .and_then(|v| v.value().and_then(|x| x.as_str().map(str::to_owned)))
        .unwrap_or_default();
    let Some((x, y)) = parse_xy(&raw) else {
        return false;
    };
    let ok = page.click(Point { x, y }).await.is_ok();
    if ok {
        cdp::sleep_ms(1_000).await;
    }
    println!(
        "  · 作品信息引导弹窗：{}",
        if ok { "已关闭" } else { "关闭失败" }
    );
    ok
}

const CONFIRM_MODAL_JS: &str = r#"(() => {
  const labels = ['确认发布', '确认', '确定'];
  const modals = [...document.querySelectorAll('div.ant-modal-confirm-centered')]
    .filter(e => e.getClientRects().length > 0);
  for (const m of modals) {
    const btns = [...m.querySelectorAll('button.ant-btn-primary')]
      .filter(b => b.getClientRects().length > 0);
    const hit = btns.find(b => labels.includes((b.textContent||'').trim())) || btns[0];
    if (!hit) continue;
    hit.scrollIntoView({block:'center',behavior:'instant'});
    const r = hit.getBoundingClientRect();
    return JSON.stringify({text:(hit.textContent||'').trim(), x:r.x+r.width/2, y:r.y+r.height/2});
  }
  return '';
})()"#;

/// 点发布确认弹窗的主按钮（可信坐标点击）。没找到弹窗返回 false 让外层软兜底。
async fn click_confirm_modal(page: &Page) -> bool {
    let raw = page
        .evaluate(CONFIRM_MODAL_JS)
        .await
        .ok()
        .and_then(|v| v.value().and_then(|x| x.as_str().map(str::to_owned)))
        .unwrap_or_default();
    let Some((x, y)) = parse_xy(&raw) else {
        return false;
    };
    let ok = page.click(Point { x, y }).await.is_ok();
    let label = serde_json::from_str::<Value>(&raw)
        .ok()
        .and_then(|v| v["text"].as_str().map(str::to_owned))
        .unwrap_or_default();
    println!(
        "  · 发布确认弹窗：{}「{label}」",
        if ok { "已点" } else { "点击失败" }
    );
    ok
}

/// 解析 JS 返回的 `{x,y}` JSON 坐标。
fn parse_xy(raw: &str) -> Option<(f64, f64)> {
    let v: Value = serde_json::from_str(raw).ok()?;
    Some((v["x"].as_f64()?, v["y"].as_f64()?))
}

/// 发布前按钮文案硬闸（纯函数）：读到的文案不是「发布」/「发布作品」就拒绝点击；
/// 读不到文案时交给 click_publish 的定位再判（不在这里放行点击）。
fn check_publish_button_text(button_text: Option<&str>) -> Result<(), String> {
    if let Some(text) = button_text
        && !is_publish_button(text)
    {
        return Err(format!("投稿页按钮文案 {text} 不是「发布」，拒绝点击"));
    }
    Ok(())
}

/// 公开动作：文案硬闸 → 点发布 → 等人完成验证 → 点确认弹窗 → 作品管理页核验。
/// 返回（发布按钮文案，现场核验状态）。回执是否 Published 由 neutral() 决定，这里永不虚报。
async fn publish_and_verify(
    page: &Page,
    plan: &KuaishouPlan,
    log_dir: &Path,
) -> Result<(Option<String>, String), String> {
    // 新版「作品信息 1/4」引导弹窗会盖住发布按钮：先关掉再读按钮/点发布。
    close_work_info_modal(page).await;
    let button_text = read_publish_button_text(page).await;
    check_publish_button_text(button_text.as_deref())?;
    cdp::shot(page, &log_dir.join("02b_before_publish_click.png")).await;
    if !click_publish(page).await {
        return Err("找不到可点的发布按钮（layout-changed），未发布；现场见截图".to_owned());
    }
    cdp::shot(page, &log_dir.join("03_after_publish_click.png")).await;

    if let Err(e) = wait_for_manual_verification(page).await {
        cdp::shot(page, &log_dir.join("04_after_verify.png")).await;
        return Err(format!("{e}；现场截图已保留，未确认发布"));
    }
    cdp::shot(page, &log_dir.join("04_after_verify.png")).await;

    // 二次确认弹窗（第三方实现：div.ant-modal-confirm-centered 内 primary 按钮）。
    // 2026-12-16 真机：新版点「发布」后直接跳作品管理页、没有弹窗；已到管理页绝不再盲点「确认/确定」。
    let url_now = page.url().await.ok().flatten().unwrap_or_default();
    if !url_now.contains("article/manage") {
        if !click_confirm_modal(page).await {
            let _ = click_first_visible_text(page, CONFIRM_BUTTON_LABELS).await;
        }
        cdp::sleep_ms(3_000).await;
    }

    let verified = verify_published(page, &plan.title).await;
    cdp::shot(page, &log_dir.join("05_verify_content.png")).await;
    Ok((button_text, verified))
}

/// 快手登录态落盘文件：快手 sessionid 只在 Chrome profile 里，关窗/强杀/清 profile 就丢。
fn kuaishou_session_file() -> Option<PathBuf> {
    std::env::var("HOME")
        .ok()
        .map(|h| PathBuf::from(h).join(".config/moonpub/kuaishou-session.json"))
}

/// 只收快手域的 cookie（不把无关站点的会话写进文件）；按域名边界匹配，
/// 防止 `evil-kuaishou.com` / `kuaishou.com.evil.cn` 这类拼接域名误命中。
fn is_kuaishou_domain(domain: &str) -> bool {
    let d = domain.trim_start_matches('.');
    d == "kuaishou.com" || d.ends_with(".kuaishou.com")
}

fn is_kuaishou_cookie(c: &Cookie) -> bool {
    is_kuaishou_domain(&c.domain)
}

/// 把当前浏览器的快手 cookie 写进 `kuaishou-session.json`；返回写入条数（0 = 未保存）。
async fn save_kuaishou_session(browser: &Browser) -> usize {
    let Some(path) = kuaishou_session_file() else {
        return 0;
    };
    let Ok(cookies) = browser.get_cookies().await else {
        return 0;
    };
    let list: Vec<&Cookie> = cookies.iter().filter(|c| is_kuaishou_cookie(c)).collect();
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

/// 用 `kuaishou-session.json` 里的 cookie 恢复登录态；注入后重新打开投稿页再判登录。
async fn restore_kuaishou_session(browser: &Browser, page: &Page) -> bool {
    let Some(path) = kuaishou_session_file() else {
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
    let _ = page.goto(KUAISHOU_UPLOAD_URL).await;
    cdp::sleep_ms(1_500).await;
    kuaishou_logged_in(page).await
}

/// 独立 profile 启动浏览器，不碰微信/其它平台登录态。
///
/// 默认无头；`headed`（`--headed`）只在首次扫码登录或人工核对现场时显示窗口。
async fn open_page(headed: bool) -> Result<(chromiumoxide::Browser, chromiumoxide::Page), String> {
    let profile = std::env::var("HOME")
        .map(|h| PathBuf::from(format!("{h}/.config/moonpub/kuaishou-chrome-profile")))
        .unwrap_or_else(|_| std::env::temp_dir().join("moonpub-kuaishou-profile"));
    std::fs::create_dir_all(&profile).map_err(|e| e.to_string())?;
    // 窄屏下投稿区可能不渲染，用 1440×900。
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

/// 登录态判据（纯函数）：URL 含 passport./login，或正文含登录文案，都判未登录。
fn login_state(url: &str, body: &str) -> bool {
    if url.contains("passport.") || url.contains("/login") {
        return false;
    }
    !LOGIN_MARKERS.iter().any(|k| body.contains(k))
}

/// 登录态判定：读页面 URL 与正文后交给 `login_state`。
async fn kuaishou_logged_in(page: &Page) -> bool {
    let url = page.url().await.ok().flatten().unwrap_or_default();
    let body = body_text(page).await;
    login_state(&url, &body)
}

/// 等待本人扫码登录：连续 3 次（间隔 2s）都判定已登录才算成功；
/// 成功后重新导航回投稿页。超时返回空串。
async fn wait_logged_in(page: &Page, timeout_secs: u64) -> String {
    let deadline = std::time::Instant::now() + Duration::from_secs(timeout_secs);
    let mut stable = 0;
    loop {
        if kuaishou_logged_in(page).await {
            stable += 1;
            if stable >= 3 {
                let _ = page.goto(KUAISHOU_UPLOAD_URL).await;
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

/// 等投稿页上传控件就绪（SPA 加载慢）。最多 30s：
/// 出现 file input 或可见的 `class*='_upload-btn'` 上传按钮都算就绪。
async fn wait_for_editor(page: &Page) -> bool {
    for _ in 0..30 {
        let ready = page
            .evaluate(
                "(() => document.querySelectorAll('input[type=file]').length>0 || \
                 [...document.querySelectorAll('button')].some(b => (b.className||'').includes('_upload-btn') && b.getClientRects().length>0))()",
            )
            .await
            .ok()
            .and_then(|v| v.value().and_then(|b| b.as_bool()))
            .unwrap_or(false);
        if ready {
            return true;
        }
        cdp::sleep_ms(1_000).await;
    }
    false
}

/// 可见正文文本（只读）。
async fn body_text(page: &Page) -> String {
    page.evaluate("document.body ? (document.body.innerText||'') : ''")
        .await
        .ok()
        .and_then(|v| v.into_value::<String>().ok())
        .unwrap_or_default()
}

/// 递归可见元素、按文案精确命中点击（CDP 可信事件）。用于图文 tab / 弹窗确认。
async fn click_first_visible_text(page: &Page, labels: &[&str]) -> bool {
    let labels_js = serde_json::to_string(labels).unwrap_or_else(|_| "[]".to_owned());
    let js = format!(
        r#"(() => {{
          const labels = {labels_js};
          const els = [...document.querySelectorAll('button,span,div,a')];
          for (const label of labels) {{
            const hits = els.filter(e => (e.textContent||'').trim() === label
              && e.getBoundingClientRect().width > 0
              && e.getBoundingClientRect().height > 0
              && e.getBoundingClientRect().width < 400);
            hits.sort((a,b) => {{
              const ra=a.getBoundingClientRect(), rb=b.getBoundingClientRect();
              return (ra.width*ra.height)-(rb.width*rb.height);
            }});
            if (hits.length) {{ const el=hits[0];
              el.scrollIntoView({{block:'center',behavior:'instant'}});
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
    let Some((x, y)) = parse_xy(&raw) else {
        return false;
    };
    page.click(Point { x, y }).await.is_ok()
}

/// 在指定选择器里点文案精确匹配的可见元素（引导遮罩按钮用）。
async fn click_exact_visible_text_in(page: &Page, selector: &str, label: &str) -> bool {
    let sel_js = cdp::js_str(selector);
    let label_js = cdp::js_str(label);
    let raw = page
        .evaluate(format!(
            "(() => {{ const els=[...document.querySelectorAll({sel_js})];\
             const e=els.find(x=>x.getClientRects().length>0 && (x.textContent||'').trim()==={label_js});\
             if(!e) return ''; e.scrollIntoView({{block:'center',behavior:'instant'}}); const r=e.getBoundingClientRect();\
             return JSON.stringify({{x:r.x+r.width/2,y:r.y+r.height/2}}); }})()"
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

/// 找真正的「发布」按钮：文案必须**精确**等于「发布」/「发布作品」，
/// 在 `button` / `[role="button"]` 里取 y 最大的（页面底部的发布按钮）。
/// 2026-12-16 真机：底部发布按钮是 `DIV._button_3a3lq_1._button-primary...`，
/// 且 textContent 是「发 布」（带空格）；单靠 button 标签和精确匹配会漏。
/// 窄选择器（button / role=button）优先；只有它一个都找不到时才放宽到
/// 类名候选，并且只接受可见、可用、且不包含其它候选的最内层元素。
/// 返回 `{text,x,y}`；不点击。
const FIND_PUBLISH_BUTTON_JS: &str = r#"(() => {
  const exact = ['发布', '发布作品'];
  const norm = (s) => (s||'').replace(/\s+/g, '');
  const find = (sel) => {
    const matched = [...document.querySelectorAll(sel)]
      .filter(e => e.getClientRects().length > 0)
      .filter(e => !e.disabled && e.getAttribute('aria-disabled') !== 'true')
      .filter(e => exact.includes(norm(e.textContent)));
    return matched
      .filter(e => !matched.some(o => o !== e && e.contains(o)))
      .map(e => ({ e, text: norm(e.textContent), r: e.getBoundingClientRect() }));
  };
  let all = find('button, [role="button"]');
  if (!all.length) {
    all = find('[class*="_button"], [class*="ant-btn"], [class*="publish"]');
  }
  if (!all.length) return '';
  all.sort((a,b) => b.r.y - a.r.y);
  const o = all[0];
  o.e.scrollIntoView({block:'center',behavior:'instant'});
  const r = o.e.getBoundingClientRect();
  return JSON.stringify({text:o.text, x:r.x+r.width/2, y:r.y+r.height/2});
})()"#;

/// 只读定位发布按钮，返回 `{text,x,y}`（不点击）。
async fn locate_publish_button(page: &Page) -> Option<Value> {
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

/// 读发布按钮文案（只读）：精确匹配「发布」/「发布作品」。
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

/// 正文是否提示短信/设备验证（纯函数）。
fn needs_manual_verification(body: &str) -> bool {
    VERIFICATION_KEYWORDS.iter().any(|k| body.contains(k))
}

/// 短信/设备验证：检测关键词，停等人完成，最多 5 分钟。绝不自动喂码。
async fn wait_for_manual_verification(page: &Page) -> Result<(), String> {
    let body = body_text(page).await;
    if !needs_manual_verification(&body) {
        return Ok(());
    }
    println!("▶ 快手要求短信/设备验证，请在浏览器完成后等待（最多 5 分钟）…");
    let deadline = std::time::Instant::now() + Duration::from_secs(300);
    loop {
        cdp::sleep_ms(2_000).await;
        let now = body_text(page).await;
        if !needs_manual_verification(&now) {
            cdp::sleep_ms(3_000).await;
            return Ok(());
        }
        if std::time::Instant::now() >= deadline {
            return Err("短信/设备验证 5 分钟内未完成".to_owned());
        }
    }
}

/// 发布后核验判据（纯函数）：没到作品管理页一律 unverified——
/// 编辑页本来就有标题，不能据此判成功；到了管理页再按标题与状态词判。
fn classify_manage_verification(url: &str, title: &str, body: &str) -> String {
    if !url.contains("article/manage") {
        return "unverified".to_owned();
    }
    classify_verification(title, body)
}

/// 发布后核验：必须确认真的跳到作品管理页，再按标题与状态词判现场状态。
/// 若仍停在投稿编辑页，正文里本来就有标题——绝不能据此判成功。
/// 只返回现场描述（published/reviewing/rejected/unverified），绝不作为 Published 回执证据。
async fn verify_published(page: &Page, title: &str) -> String {
    let _ = page.goto(KUAISHOU_MANAGE_URL).await;
    cdp::sleep_ms(5_000).await;
    let url = page.url().await.ok().flatten().unwrap_or_default();
    let body = body_text(page).await;
    classify_manage_verification(&url, title, &body)
}

/// 纯函数：按标题是否出现 + 状态词判现场状态，便于单测。
fn classify_verification(title: &str, body: &str) -> String {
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

    fn write_json(path: &Path, value: &Value) {
        fs::write(path, serde_json::to_string_pretty(value).unwrap()).unwrap();
    }

    fn read_json(path: &Path) -> Value {
        serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
    }

    /// 写一个最小的 kuaishou-package/v1 包；测试再用 read_json/修改写回做负向变体。
    fn write_package(dir: &Path, title: &str, body: &str, tags: &[&str], assets: &[(&str, &str)]) {
        fs::create_dir_all(dir.join("assets")).unwrap();
        let mut asset_json = Vec::new();
        for (name, kind) in assets {
            fs::write(dir.join("assets").join(name), b"fake").unwrap();
            asset_json.push(serde_json::json!({
                "path": format!("assets/{name}"),
                "kind": kind,
            }));
        }
        let tags_owned: Vec<String> = tags.iter().map(|t| (*t).to_owned()).collect();
        let mut caption = format!("{title}\n\n{body}\n");
        if !tags_owned.is_empty() {
            let tag_line = tags_owned
                .iter()
                .map(|t| format!("#{t}"))
                .collect::<Vec<_>>()
                .join(" ");
            caption.push_str(&format!("\n{tag_line}\n"));
        }
        fs::write(dir.join("caption.txt"), caption).unwrap();
        write_json(
            &dir.join("manifest.json"),
            &serde_json::json!({
                "schema": "kuaishou-package/v1",
                "platform": "kuaishou",
                "publish_action": "none",
                "title": title,
                "tags": tags_owned,
                "assets": asset_json,
            }),
        );
        write_json(
            &dir.join("checks.json"),
            &serde_json::json!({"passed": true, "forbidden_is_hard_gate": true}),
        );
    }

    fn temp_dir(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("kuaishou-pub-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        root
    }

    fn sample_plan() -> KuaishouPlan {
        KuaishouPlan {
            package: PathBuf::from("/tmp/pkg"),
            title: "测试".to_owned(),
            description: "测试\n\n正文".to_owned(),
            tags: vec![],
            tags_skipped: vec![],
            images: vec![PathBuf::from("/tmp/pkg/assets/01.jpg")],
            videos: vec![],
            media_mode: "image-text".to_owned(),
            settings: KuaishouSettings::default(),
            ai_declaration_required: false,
            copy_risk_high: vec![],
        }
    }

    #[test]
    fn plan_rescans_description_and_dedupes_recorded_copy_risk() {
        let root = temp_dir("risk");
        // 旧包：checks.json 没有 copy_risk 段，只能靠发布前重扫 description。
        let pkg = root.join("old");
        write_package(
            &pkg,
            "最佳方案",
            "行业第一的推荐",
            &[],
            &[("01.jpg", "image")],
        );
        let plan = plan_from_package(&pkg).unwrap();
        assert_eq!(
            plan.copy_risk_high,
            vec![
                KuaishouCopyRiskFinding {
                    word: "最佳".to_owned(),
                    origin: "body:L1".to_owned(),
                },
                KuaishouCopyRiskFinding {
                    word: "第一".to_owned(),
                    origin: "body:L3".to_owned(),
                },
            ],
            "缺 copy_risk 段的旧包也要从 description 扫出来"
        );
        let err = execute_copy_risk_gate(&plan).unwrap_err();
        assert!(
            err.contains("最佳@body:L1") && err.contains("第一@body:L3"),
            "拒绝信息要列出命中：{err}"
        );

        // 打包记录与重扫同一条去重，notice 级不进硬拒名单。
        let checks_path = pkg.join("checks.json");
        let mut checks = read_json(&checks_path);
        checks["copy_risk"] = serde_json::json!({
            "blocking": false,
            "hits": [
                {"rule_id": "absolute", "level": "high-risk", "word": "最佳", "origin": "body:L1"},
                {"rule_id": "absolute-soft", "level": "notice", "word": "最好", "origin": "body:L1"},
            ],
        });
        write_json(&checks_path, &checks);
        let plan = plan_from_package(&pkg).unwrap();
        assert_eq!(
            plan.copy_risk_high
                .iter()
                .filter(|f| f.word == "最佳")
                .count(),
            1,
            "打包记录与重扫同一条只算 1 处：{:?}",
            plan.copy_risk_high
        );
        assert!(
            plan.copy_risk_high.iter().all(|f| f.word != "最好"),
            "notice 级只警告不拒：{:?}",
            plan.copy_risk_high
        );

        // 改干净正文但没重新打包：旧记录保守保留，仍拒；清掉旧记录后放行。
        fs::write(pkg.join("caption.txt"), "干净标题\n\n干净正文\n").unwrap();
        let manifest_path = pkg.join("manifest.json");
        let mut manifest = read_json(&manifest_path);
        manifest["title"] = serde_json::json!("干净标题");
        write_json(&manifest_path, &manifest);
        let plan = plan_from_package(&pkg).unwrap();
        assert_eq!(
            plan.copy_risk_high,
            vec![KuaishouCopyRiskFinding {
                word: "最佳".to_owned(),
                origin: "body:L1".to_owned(),
            }],
            "旧记录在重新打包前保守保留"
        );
        checks["copy_risk"] = serde_json::json!({"blocking": false, "hits": []});
        write_json(&checks_path, &checks);
        let plan = plan_from_package(&pkg).unwrap();
        assert!(
            plan.copy_risk_high.is_empty() && execute_copy_risk_gate(&plan).is_ok(),
            "清掉旧记录且正文干净后放行：{:?}",
            plan.copy_risk_high
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn ai_declaration_required_warns_on_preview_and_refuses_execute_before_copy_risk() {
        let root = crate::test_helpers::temp_root("kuaishou-pub-ai").unwrap();

        // 未标 AI 的包不制造噪音：plan=false、无警告。
        let plain = root.join("plain");
        write_package(&plain, "测试标题", "正文", &[], &[("01.jpg", "image")]);
        let plan = plan_from_package(&plain).unwrap();
        assert!(!plan.ai_declaration_required);
        assert_eq!(ai_declaration_warning(plan.ai_declaration_required), None);

        // 打包标记 AI 生成：预演照常派生计划并带 ai_declaration_required=true。
        let pkg = root.join("ai");
        write_package(
            &pkg,
            "最佳方案",
            "行业第一的推荐",
            &[],
            &[("01.jpg", "image")],
        );
        let checks_path = pkg.join("checks.json");
        let mut checks = read_json(&checks_path);
        checks["ai_declaration_required"] = serde_json::json!(true);
        write_json(&checks_path, &checks);
        let plan = plan_from_package(&pkg).unwrap();
        assert!(plan.ai_declaration_required);
        let warning = ai_declaration_warning(true).unwrap();
        assert!(warning.contains("AI 生成"), "{warning}");
        let preview = run_kuaishou_publish(
            &pkg,
            false,
            false,
            false,
            false,
            KuaishouSettings::default(),
        )
        .unwrap();
        assert_eq!(preview.mode, "preview");
        assert!(preview.plan.ai_declaration_required);

        // --execute 在开浏览器之前拒，且 AI 声明拒绝排在广告法高危词之前。
        let err =
            run_kuaishou_publish(&pkg, true, false, false, false, KuaishouSettings::default())
                .unwrap_err();
        assert!(
            err.contains("AI 生成") && err.contains("在开浏览器之前拒"),
            "{err}"
        );
        assert!(!err.contains("广告法"), "AI 拒绝要优先于高危词拒绝：{err}");

        // 把 AI 标记改回 false 后回到高危词拒绝，两道闸门各自生效。
        checks["ai_declaration_required"] = serde_json::json!(false);
        write_json(&checks_path, &checks);
        let err =
            run_kuaishou_publish(&pkg, true, false, false, false, KuaishouSettings::default())
                .unwrap_err();
        assert!(err.contains("广告法高危词"), "{err}");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn default_report_never_claims_published() {
        let plan = sample_plan();
        for mode in ["preview", "probe", "filled", "published-pending-review"] {
            let report = KuaishouReport {
                plan: plan.clone(),
                mode: mode.to_owned(),
                screenshot: None,
                publish_button_text: None,
                logged_in: false,
                verified_state: None,
            };
            // 快手在当前可达性下永远不会输出 Published。
            assert_ne!(report.neutral().execution, Execution::Published);
            let detail = &report.neutral().detail;
            match mode {
                "preview" => assert!(detail.contains("未打开浏览器"), "{detail}"),
                "probe" => assert!(detail.contains("只读诊断"), "{detail}"),
                _ => assert!(detail.contains("停在发布前"), "{detail}"),
            }
        }
    }

    #[test]
    fn neutral_never_claims_published_even_when_verified() {
        let plan = sample_plan();
        for state in ["published", "reviewing", "rejected", "unverified"] {
            let report = KuaishouReport {
                plan: plan.clone(),
                mode: "published-pending-review".to_owned(),
                screenshot: None,
                publish_button_text: None,
                logged_in: true,
                verified_state: Some(state.to_owned()),
            };
            let neutral = report.neutral();
            assert_ne!(neutral.execution, Execution::Published, "state={state}");
            assert!(neutral.detail.contains(state), "state={state} {neutral:?}");
        }
    }

    #[test]
    fn upload_paths_are_canonicalized_for_cdp() {
        let dir = temp_dir("paths");
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("01.jpg");
        fs::write(&file, b"x").unwrap();
        let out = upload_path_strings(std::slice::from_ref(&file));
        assert_eq!(out.len(), 1);
        assert_eq!(
            out[0],
            fs::canonicalize(&file).unwrap().to_string_lossy(),
            "存在的文件必须转成 canonical 绝对路径"
        );
        assert!(Path::new(&out[0]).is_absolute());
        let missing = dir.join("missing.jpg");
        assert_eq!(
            upload_path_strings(std::slice::from_ref(&missing))[0],
            missing.to_string_lossy(),
            "canonicalize 失败时原样保留，由上层报错"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn publish_button_detection_never_accepts_draft_labels() {
        assert!(is_publish_button("发布"));
        assert!(is_publish_button("发布作品"));
        assert!(is_publish_button(" 发布 "));
        // 2026-12-16 真机：按钮 textContent 是「发 布」（中间有空格）。
        assert!(is_publish_button("发 布"));
        assert!(!is_publish_button("存草稿"));
        assert!(!is_publish_button("草稿"));
        assert!(!is_publish_button("暂存"));
        assert!(!is_publish_button("保存"));
        assert!(!is_publish_button("定时发布"));
        assert!(!is_publish_button("发布视频"));
        assert!(!is_publish_button("发布图文"));
        assert!(!is_publish_button("立即发布"));
    }

    #[test]
    fn layout_selfcheck_names_missing_controls() {
        assert!(layout_selfcheck("<input type='file'> 上传视频").is_ok());
        assert!(layout_selfcheck("input[type=\"file\"]").is_ok());
        assert!(layout_selfcheck("<button class=\"_upload-btn_abc\">").is_ok());
        assert!(layout_selfcheck("<div>上传图片</div>").is_ok());
        let err = layout_selfcheck("<div>改版了</div>").unwrap_err();
        assert!(
            err.contains("layout-changed") && err.contains("文件上传"),
            "{err}"
        );
    }

    #[test]
    fn plan_rejects_bad_packages_without_touching_browser() {
        assert!(plan_from_package(Path::new("/nonexistent/kuaishou-pkg")).is_err());
    }

    #[test]
    fn plan_gate_rejects_non_none_action_schema_and_failed_checks() {
        let root = temp_dir("gate");

        // 合规包必须能派生计划。
        let ok = root.join("ok");
        write_package(&ok, "测试标题", "正文段落", &[], &[("01.jpg", "image")]);
        let plan = plan_from_package(&ok).unwrap();
        assert_eq!(plan.title, "测试标题");
        assert_eq!(plan.description, "测试标题\n\n正文段落");
        assert_eq!(plan.media_mode, "image-text");
        assert_eq!(plan.images.len(), 1);

        // publish_action != none 必须拒绝（防重复填表/发布）。
        let action = root.join("action");
        write_package(&action, "测试标题", "正文段落", &[], &[("01.jpg", "image")]);
        let p = action.join("manifest.json");
        let mut v = read_json(&p);
        v["publish_action"] = serde_json::json!("published");
        write_json(&p, &v);
        let err = plan_from_package(&action).unwrap_err();
        assert!(err.contains("publish_action"), "{err}");

        // schema 不对必须拒绝。
        let schema = root.join("schema");
        write_package(&schema, "测试标题", "正文段落", &[], &[("01.jpg", "image")]);
        let p = schema.join("manifest.json");
        let mut v = read_json(&p);
        v["schema"] = serde_json::json!("douyin-package/v1");
        write_json(&p, &v);
        let err = plan_from_package(&schema).unwrap_err();
        assert!(err.contains("kuaishou-package/v1"), "{err}");

        // checks.passed=false 必须拒绝（有硬禁词命中）。
        let failed = root.join("failed");
        write_package(&failed, "测试标题", "正文段落", &[], &[("01.jpg", "image")]);
        let p = failed.join("checks.json");
        let mut c = read_json(&p);
        c["passed"] = serde_json::json!(false);
        write_json(&p, &c);
        let err = plan_from_package(&failed).unwrap_err();
        assert!(err.contains("passed"), "{err}");

        // 缺 forbidden_is_hard_gate=true 必须拒绝。
        let no_gate = root.join("no-gate");
        write_package(
            &no_gate,
            "测试标题",
            "正文段落",
            &[],
            &[("01.jpg", "image")],
        );
        let p = no_gate.join("checks.json");
        let c = serde_json::json!({"passed": true});
        write_json(&p, &c);
        let err = plan_from_package(&no_gate).unwrap_err();
        assert!(err.contains("forbidden_is_hard_gate"), "{err}");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn plan_rejects_placeholder_title_and_placeholder_body() {
        let root = temp_dir("placeholder");
        let title = root.join("title");
        write_package(
            &title,
            PLACEHOLDER_TITLE,
            "正文段落",
            &[],
            &[("01.jpg", "image")],
        );
        let err = plan_from_package(&title).unwrap_err();
        assert!(err.contains("标题"), "{err}");

        let body = root.join("body");
        write_package(
            &body,
            "测试标题",
            PLACEHOLDER_BODY,
            &[],
            &[("01.jpg", "image")],
        );
        let err = plan_from_package(&body).unwrap_err();
        assert!(err.contains("正文"), "{err}");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn plan_limits_tags_to_three_and_records_skipped() {
        let root = temp_dir("tags");
        write_package(
            &root,
            "标题",
            "正文",
            &["a", "b", "c", "d", "e"],
            &[("01.jpg", "image")],
        );
        let plan = plan_from_package(&root).unwrap();
        assert_eq!(plan.tags, vec!["a", "b", "c"]);
        assert_eq!(plan.tags_skipped, vec!["d", "e"]);
        // 正文里原来的 5 个话题行被剥掉，末尾只拼前 3 个，不会出现两遍。
        assert_eq!(plan.description, "标题\n\n正文\n\n#a #b #c");
        let _ = fs::remove_dir_all(&root);
    }

    /// 2027-01-01 真机教训的回归：正文自带 `#话题` 行剥不掉（strip_tag_line 只认
    /// manifest tags 那一行），与前 3 个话题叠加后照样超限，平台在点发布时打回。
    /// 发布侧必须对最终 description 数话题并拒绝填表，不能只信打包时的 --tags 数。
    #[test]
    fn plan_rejects_body_topics_stacked_over_limit() {
        let root = temp_dir("topic-stack");
        write_package(
            &root,
            "标题",
            "正文\n\n#x #y #z #w",
            &["a"],
            &[("01.jpg", "image")],
        );
        let err = plan_from_package(&root).unwrap_err();
        assert!(err.contains("超过上限 3"), "{err}");
        assert!(err.contains("#x") && err.contains("#a"), "{err}");
        // 合计去重后恰好 3 个时放行：自带 2 + tags 1。
        let ok = temp_dir("topic-ok");
        write_package(&ok, "标题", "正文\n\n#x #y", &["z"], &[("01.jpg", "image")]);
        let plan = plan_from_package(&ok).unwrap();
        assert_eq!(plan.description, "标题\n\n正文\n\n#x #y\n\n#z");
        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&ok);
    }

    #[test]
    fn plan_rejects_mixed_media_and_multiple_videos() {
        let root = temp_dir("media");
        let mixed = root.join("mixed");
        write_package(
            &mixed,
            "标题",
            "正文",
            &[],
            &[("01.jpg", "image"), ("v01.mp4", "video")],
        );
        let err = plan_from_package(&mixed).unwrap_err();
        assert!(err.contains("拆包") && err.contains("图文"), "{err}");

        let two = root.join("two");
        write_package(
            &two,
            "标题",
            "正文",
            &[],
            &[("v01.mp4", "video"), ("v02.mp4", "video")],
        );
        let err = plan_from_package(&two).unwrap_err();
        assert!(err.contains("一条视频"), "{err}");

        let video = root.join("video");
        write_package(&video, "标题", "正文", &[], &[("v01.mp4", "video")]);
        let plan = plan_from_package(&video).unwrap();
        assert_eq!(plan.media_mode, "video");
        assert!(plan.images.is_empty());
        assert_eq!(plan.videos.len(), 1);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn plan_rejects_description_over_limit_and_allows_exact_limit() {
        let root = temp_dir("limit");
        // description = "T\n\n" + body（1 + 2 + 497 = 500）。
        let ok = root.join("ok");
        write_package(&ok, "T", &"文".repeat(497), &[], &[("01.jpg", "image")]);
        let plan = plan_from_package(&ok).unwrap();
        assert_eq!(plan.description.chars().count(), CAPTION_LIMIT);

        let over = root.join("over");
        write_package(&over, "T", &"文".repeat(498), &[], &[("01.jpg", "image")]);
        let err = plan_from_package(&over).unwrap_err();
        assert!(err.contains("501") && err.contains("500"), "{err}");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn strip_leading_title_only_removes_exact_match() {
        assert_eq!(strip_leading_title("标题\n\n正文", "标题"), "正文");
        assert_eq!(strip_leading_title(" 标题 \n正文", "标题"), "正文");
        assert_eq!(
            strip_leading_title("正文首行\n标题", "标题"),
            "正文首行\n标题"
        );
    }

    #[test]
    fn strip_tag_line_removes_topic_line_from_description() {
        let tags = vec!["#Aleo".to_owned(), "Rust".to_owned()];
        assert_eq!(strip_tag_line("正文段落\n\n#Aleo #Rust", &tags), "正文段落");
        assert_eq!(strip_tag_line("正文段落", &[]), "正文段落");
    }

    #[test]
    fn build_description_formats_title_body_and_tags() {
        assert_eq!(
            build_description("标题", "正文", &["a".to_owned(), "b".to_owned()]),
            "标题\n\n正文\n\n#a #b"
        );
        assert_eq!(build_description("标题", "正文", &[]), "标题\n\n正文");
    }

    #[test]
    fn preview_run_never_opens_browser_and_never_claims_published() {
        let root = temp_dir("preview");
        write_package(&root, "标题", "正文", &["a"], &[("01.jpg", "image")]);
        let report = run_kuaishou_publish(
            &root,
            false,
            false,
            false,
            false,
            KuaishouSettings::default(),
        )
        .unwrap();
        assert_eq!(report.mode, "preview");
        assert!(!report.logged_in);
        let neutral = report.neutral();
        assert_eq!(neutral.execution, Execution::Previewed);
        assert_ne!(neutral.execution, Execution::Published);
        assert!(
            neutral.detail.contains("未打开浏览器"),
            "{}",
            neutral.detail
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn upload_progress_done_requires_no_failure_no_progress() {
        // 完成标记且无进行中/失败文案。
        assert!(upload_progress_done("上传完成", false));
        assert!(upload_progress_done("重新上传", false));
        // 页面已出现媒体预览也可判完成。
        assert!(upload_progress_done("", true));
        // 失败态即便带「重新上传 / 更换视频」也不算完成。
        assert!(!upload_progress_done("上传失败 重新上传 更换视频", true));
        assert!(!upload_progress_done("上传错误", false));
        // 进行中文案优先级高于完成标记与预览。
        assert!(!upload_progress_done("上传中 上传完成", true));
        assert!(!upload_progress_done("转码中 更换视频", false));
        // 既无完成标记也无预览不算完成。
        assert!(!upload_progress_done("随便什么", false));
    }

    #[test]
    fn mark_upload_input_js_is_safe_and_filters_accept() {
        let image = mark_upload_input_js(UPLOAD_INPUT_SELECTORS, "image");
        assert!(image.contains("image\\/") && image.contains("jpg"));
        assert!(image.contains("shadowRoot"), "递归 shadow DOM");
        assert!(image.contains("data-moonpub-upload"), "打标记给 CDP 定位");
        assert!(image.contains("getClientRects"), "优先可见 input");
        assert!(image.contains("upload-btn-input"), "注入候选");
        assert!(image.contains("input[type='file']"), "兜底裸 input");
        let video = mark_upload_input_js(UPLOAD_INPUT_SELECTORS, "video");
        assert!(video.contains("video\\/") && video.contains("mp4"));
        // 绝不设置 files / 触发点击 / 提交——上传只走 CDP SetFileInputFiles。
        for js in [&image, &video] {
            for bad in ["setFileInputFiles", ".files =", ".click(", ".submit("] {
                assert!(!js.contains(bad), "标记脚本不应含 {bad}");
            }
        }
    }

    #[test]
    fn publish_button_js_uses_exact_label_and_bottom_most() {
        let js = FIND_PUBLISH_BUTTON_JS;
        assert!(js.contains("exact.includes"), "必须精确匹配文案");
        assert!(js.contains("'发布'") && js.contains("'发布作品'"));
        assert!(!js.contains("/发布/"), "绝不能用模糊正则");
        assert!(js.contains("b.r.y - a.r.y"), "取最靠底部的发布按钮");
        assert!(js.contains("role=\"button\""), "覆盖 role=button 按钮");
        // 窄选择器优先，宽类名只在窄选择器无结果时兜底。
        assert!(js.contains("let all = find('button, [role=\"button\"]')"));
        assert!(js.contains("if (!all.length)"));
        // 拒绝包含其它候选的容器与禁用按钮，只保留最内层可用候选。
        assert!(js.contains("e.contains(o)"));
        assert!(js.contains("!e.disabled"));
    }

    #[test]
    fn confirm_modal_js_targets_ant_modal_primary() {
        assert!(CONFIRM_MODAL_JS.contains("ant-modal-confirm-centered"));
        assert!(CONFIRM_MODAL_JS.contains("ant-btn-primary"));
        assert!(CONFIRM_MODAL_JS.contains("'确认发布'"));
        assert!(CONFIRM_MODAL_JS.contains("JSON.stringify"));
    }

    #[test]
    fn focus_desc_editor_js_prefers_label_and_selects_existing() {
        assert!(FOCUS_DESC_EDITOR_JS.contains("'描述'"), "先锚定描述标签");
        assert!(FOCUS_DESC_EDITOR_JS.contains("contenteditable"));
        assert!(FOCUS_DESC_EDITOR_JS.contains("selectNodeContents"));
        assert!(FOCUS_DESC_EDITOR_JS.contains("e.select()"), "textarea 全选");
        assert!(FOCUS_DESC_EDITOR_JS.contains("getClientRects"));
    }

    #[test]
    fn selector_candidates_cover_third_party_variants() {
        assert!(KUAISHOU_UPLOAD_URL.contains("cp.kuaishou.com/article/publish/video"));
        assert!(KUAISHOU_MANAGE_URL.contains("cp.kuaishou.com/article/manage/video"));
        assert!(IMAGE_TAB_LABELS.contains(&"上传图文"));
        assert!(IMAGE_TAB_LABELS.contains(&"图文"));
        assert!(
            UPLOAD_INPUT_SELECTORS
                .iter()
                .any(|s| s.contains("upload-btn-input"))
        );
        assert_eq!(UPLOAD_INPUT_SELECTORS.last(), Some(&"input[type='file']"));
        assert!(PUBLISH_BUTTON_TEXTS.contains(&"发布"));
        assert!(PUBLISH_BUTTON_TEXTS.contains(&"发布作品"));
        assert!(CONFIRM_BUTTON_LABELS.contains(&"确认发布"));
        assert!(LOGIN_MARKERS.contains(&"立即登录"));
        assert!(VERIFICATION_KEYWORDS.contains(&"拖动滑块"));
        assert!(UPLOAD_DONE_KEYWORDS.contains(&"上传成功"));
        assert!(UPLOAD_IN_PROGRESS_KEYWORDS.contains(&"转码中"));
        assert!(UPLOAD_FAIL_KEYWORDS.contains(&"上传失败"));
    }

    #[test]
    fn classify_verification_needs_title_presence() {
        // 标题没出现一律 unverified——杜绝"点完按钮就报成功"。
        assert_eq!(
            classify_verification("目标标题", "别的作品 已发布"),
            "unverified"
        );
        assert_eq!(classify_verification("", "任意"), "unverified");
        let with = |extra: &str| format!("我的作品 目标标题 {extra} 其它");
        assert_eq!(
            classify_verification("目标标题", &with("审核中")),
            "reviewing"
        );
        // 「待审核」只含「审核」不含「审核中」，钉住关键词是 OR 而不是 AND。
        assert_eq!(
            classify_verification("目标标题", &with("待审核")),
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
    fn parse_xy_requires_both_numeric_coordinates() {
        assert_eq!(
            parse_xy(r#"{"text":"发布","x":12.5,"y":-3.0}"#),
            Some((12.5, -3.0))
        );
        assert_eq!(parse_xy(""), None);
        assert_eq!(parse_xy("not json"), None);
        assert_eq!(parse_xy(r#"{"x":1}"#), None);
        assert_eq!(parse_xy(r#"{"y":1}"#), None);
        assert_eq!(parse_xy(r#"{"x":"1","y":2}"#), None);
    }

    #[test]
    fn preview_guard_skips_browser_only_when_neither_execute_nor_probe() {
        assert!(is_preview_run(false, false));
        assert!(!is_preview_run(true, false));
        assert!(!is_preview_run(false, true));
        assert!(!is_preview_run(true, true));
    }

    #[test]
    fn login_state_rejects_login_url_and_login_markers() {
        assert!(!login_state(
            "https://passport.kuaishou.com/pc/account/verify",
            ""
        ));
        assert!(!login_state("https://cp.kuaishou.com/login", ""));
        for marker in LOGIN_MARKERS {
            assert!(!login_state(
                "https://cp.kuaishou.com/article/publish/video",
                &format!("页面提示 {marker}")
            ));
        }
        assert!(login_state(
            "https://cp.kuaishou.com/article/publish/video",
            "发布视频 上传中"
        ));
    }

    #[test]
    fn kuaishou_cookie_domain_filter_only_accepts_kuaishou_hosts() {
        assert!(is_kuaishou_domain("kuaishou.com"));
        assert!(is_kuaishou_domain(".kuaishou.com"));
        assert!(is_kuaishou_domain("cp.kuaishou.com"));
        assert!(is_kuaishou_domain("creator.kuaishou.com"));
        assert!(!is_kuaishou_domain("evil-kuaishou.com"));
        assert!(!is_kuaishou_domain("kuaishou.com.evil.cn"));
        assert!(!is_kuaishou_domain("douyin.com"));
    }

    #[test]
    fn upload_retry_policy_stops_at_two_retries() {
        assert!(should_retry_upload(true, 0));
        assert!(should_retry_upload(true, 1));
        assert!(!should_retry_upload(true, 2));
        assert!(!should_retry_upload(false, 0));
    }

    #[test]
    fn publish_button_text_gate_refuses_non_publish_labels() {
        assert!(check_publish_button_text(None).is_ok());
        assert!(check_publish_button_text(Some("发布")).is_ok());
        assert!(check_publish_button_text(Some("发布作品")).is_ok());
        for bad in ["存草稿", "草稿", "保存", "定时发布", "发布视频"] {
            let err = check_publish_button_text(Some(bad)).unwrap_err();
            assert!(err.contains("拒绝点击"), "{bad}: {err}");
        }
    }

    #[test]
    fn manual_verification_keywords_are_detected() {
        for keyword in VERIFICATION_KEYWORDS {
            assert!(
                needs_manual_verification(&format!("页面出现 {keyword} 提示")),
                "{keyword}"
            );
        }
        assert!(!needs_manual_verification("发布成功 已提交"));
    }

    #[test]
    fn manage_verification_requires_manage_url_even_with_title_in_body() {
        assert_eq!(
            classify_manage_verification(
                "https://cp.kuaishou.com/article/publish/video",
                "目标标题",
                "我的作品 目标标题 已发布"
            ),
            "unverified"
        );
        assert_eq!(
            classify_manage_verification(
                "https://cp.kuaishou.com/article/manage/video?status=2",
                "目标标题",
                "我的作品 目标标题 已发布"
            ),
            "published"
        );
    }

    #[test]
    fn author_declaration_options_match_live_dropdown() {
        // 2026-12-16 真机：作者声明下拉固定 4 项。
        assert_eq!(AUTHOR_DECLARATION_OPTIONS.len(), 4);
        assert!(AUTHOR_DECLARATION_OPTIONS.contains(&"个人观点，仅供参考"));
        assert!(AUTHOR_DECLARATION_OPTIONS.contains(&"内容为AI生成"));
        assert!(AUTHOR_DECLARATION_OPTIONS.contains(&"演绎情节，仅供娱乐"));
        assert!(AUTHOR_DECLARATION_OPTIONS.contains(&"素材来源于网络"));
    }

    #[test]
    fn resolve_declaration_matches_unique_substring_and_rejects_unknown() {
        assert_eq!(
            resolve_declaration("个人观点").unwrap(),
            "个人观点，仅供参考"
        );
        assert_eq!(
            resolve_declaration(" 个人观点，仅供参考 ").unwrap(),
            "个人观点，仅供参考"
        );
        assert_eq!(resolve_declaration("演绎").unwrap(), "演绎情节，仅供娱乐");
        assert_eq!(resolve_declaration("素材").unwrap(), "素材来源于网络");
        // ASCII 大小写不敏感：小写 ai 也能命中「内容为AI生成」。
        assert_eq!(resolve_declaration("ai").unwrap(), "内容为AI生成");
        let empty = resolve_declaration("   ").unwrap_err();
        assert!(empty.contains("不能为空"), "{empty}");
        let unknown = resolve_declaration("乱写的声明").unwrap_err();
        assert!(unknown.contains("未知作者声明"), "{unknown}");
        assert!(unknown.contains("个人观点，仅供参考"), "{unknown}");
    }

    #[test]
    fn settings_normalized_trims_and_rejects_empty_flags() {
        let ok = KuaishouSettings {
            music: Some(" 轻快 ".to_owned()),
            hotspot: Some(" 读书 ".to_owned()),
            declare: Some("个人观点".to_owned()),
        }
        .normalized()
        .unwrap();
        assert_eq!(ok.music.as_deref(), Some("轻快"));
        assert_eq!(ok.hotspot.as_deref(), Some("读书"));
        assert_eq!(ok.declare.as_deref(), Some("个人观点，仅供参考"));
        assert!(!ok.is_empty());

        let empty_music = KuaishouSettings {
            music: Some("   ".to_owned()),
            ..KuaishouSettings::default()
        }
        .normalized()
        .unwrap_err();
        assert!(empty_music.contains("--music"), "{empty_music}");
        let empty_hotspot = KuaishouSettings {
            hotspot: Some(String::new()),
            ..KuaishouSettings::default()
        }
        .normalized()
        .unwrap_err();
        assert!(empty_hotspot.contains("--hotspot"), "{empty_hotspot}");
        assert!(KuaishouSettings::default().is_empty());

        // 不传默认按内容自动加音乐与热点；显式关闭别名才置空。
        let defaults = KuaishouSettings::default().normalized().unwrap();
        assert_eq!(defaults.music.as_deref(), Some(MUSIC_AUTO));
        assert_eq!(defaults.hotspot.as_deref(), Some(HOTSPOT_AUTO));
        assert!(defaults.declare.is_none());
        assert!(!defaults.is_empty());
        let off = KuaishouSettings {
            music: Some("none".to_owned()),
            hotspot: Some("关闭".to_owned()),
            declare: None,
        }
        .normalized()
        .unwrap();
        assert!(off.music.is_none());
        assert!(off.hotspot.is_none());
        assert!(off.is_empty());
    }

    #[test]
    fn settings_summary_lists_only_given_items() {
        assert_eq!(KuaishouSettings::default().summary(), None);
        let s = KuaishouSettings {
            music: Some("治愈".to_owned()),
            hotspot: None,
            declare: Some("个人观点，仅供参考".to_owned()),
        };
        assert_eq!(
            s.summary().as_deref(),
            Some("音乐「治愈」 / 作者声明「个人观点，仅供参考」")
        );
    }

    #[test]
    fn preview_run_validates_settings_without_opening_browser() {
        let root = temp_dir("settings-preview");
        write_package(&root, "标题", "正文", &[], &[("01.jpg", "image")]);
        let bad = run_kuaishou_publish(
            &root,
            false,
            false,
            false,
            false,
            KuaishouSettings {
                declare: Some("不存在的声明".to_owned()),
                ..KuaishouSettings::default()
            },
        )
        .unwrap_err();
        assert!(bad.contains("未知作者声明"), "{bad}");
        let ok = run_kuaishou_publish(
            &root,
            false,
            false,
            false,
            false,
            KuaishouSettings {
                music: Some("轻快".to_owned()),
                hotspot: Some("读书".to_owned()),
                declare: Some("个人观点".to_owned()),
            },
        )
        .unwrap();
        assert_eq!(ok.mode, "preview");
        assert_eq!(ok.plan.settings.music.as_deref(), Some("轻快"));
        assert_eq!(ok.plan.settings.hotspot.as_deref(), Some("读书"));
        assert_eq!(
            ok.plan.settings.declare.as_deref(),
            Some("个人观点，仅供参考")
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn settings_scripts_use_live_calibrated_selectors() {
        // 音乐「添加」按钮真机是 `_button_*` 的 DIV，不是 <button>。
        assert!(MUSIC_ADD_BUTTON_JS.contains("[class*=\"_button\"]"));
        assert!(MUSIC_ADD_BUTTON_JS.contains("'添加'"));
        assert!(
            MUSIC_ADD_BUTTON_JS.contains("a.y - b.y"),
            "取最上面一条结果"
        );
        // 作者声明下拉必须用 ant-select 选项，不能用全局文本盲点。
        let js = author_option_js("个人观点，仅供参考");
        assert!(js.contains(".ant-select-item-option-content"));
        assert!(js.contains("个人观点，仅供参考"));
        assert!(AUTHOR_SELECT_BOX_JS.contains(".ant-select"));
        assert!(declaration_applied_js("个人观点，仅供参考").contains(".ant-select-dropdown"));
        // 热点无结果时页面文案是「未找到相关热点」，下拉靠 Escape 关掉。
        assert!(HOTSPOT_DROPDOWN_TEXT_JS.contains(".ant-select-dropdown"));
        assert!(HOTSPOT_DISMISS_JS.contains("Escape"));
        assert_eq!(HOTSPOT_EMPTY_TEXT, "未找到相关热点");
        // 音乐生效靠页面可见文案确认，不靠抽屉 DOM 残留。
        assert!(MUSIC_ADDED_JS.contains("作品已添加音乐"));
        assert!(MUSIC_ADDED_JS.contains("更换音乐"));
        // 热点下拉读题、换搜索词全选、自动模式上限 3 次。
        assert!(HOTSPOT_OPTIONS_JS.contains(".ant-select-item-option"));
        assert!(HOTSPOT_OPTIONS_JS.contains("getAttribute('label')"));
        assert!(SELECT_ALL_ACTIVE_JS.contains(".select"));
        assert_eq!(MUSIC_AUTO, HOTSPOT_AUTO);
        assert_eq!(HOTSPOT_MAX_ATTEMPTS, 3);
    }

    #[test]
    fn auto_mode_normalizes_aliases_and_summarizes() {
        let defaults = KuaishouSettings::default().normalized().unwrap();
        let summary = defaults.summary().unwrap();
        assert!(summary.contains("音乐「根据内容自动匹配"), "{summary}");
        assert!(summary.contains("热点「根据内容自动匹配"), "{summary}");
        for raw in ["auto", "AUTO", "根据内容", "自动"] {
            let s = KuaishouSettings {
                music: Some(raw.to_owned()),
                hotspot: Some(raw.to_owned()),
                declare: None,
            }
            .normalized()
            .unwrap();
            assert_eq!(s.music.as_deref(), Some(MUSIC_AUTO), "{raw}");
            assert_eq!(s.hotspot.as_deref(), Some(HOTSPOT_AUTO), "{raw}");
            let summary = s.summary().unwrap();
            assert!(
                summary.contains("音乐「根据内容自动匹配（找不到用热门音乐）」"),
                "{summary}"
            );
            assert!(
                summary.contains("热点「根据内容自动匹配（最多 3 次）」"),
                "{summary}"
            );
        }
        let explicit = KuaishouSettings {
            music: Some("轻快".to_owned()),
            hotspot: Some("读书".to_owned()),
            declare: None,
        }
        .normalized()
        .unwrap();
        assert_eq!(explicit.music.as_deref(), Some("轻快"));
        assert_eq!(explicit.hotspot.as_deref(), Some("读书"));
    }

    #[test]
    fn hotspot_candidates_rank_board_matches_then_content_fallbacks() {
        let hot = vec![
            "辞职老师拒绝资助自己看世界".to_owned(),
            "车船税政策迎15年来首次重大调整".to_owned(),
        ];
        // 与热榜有 12 字公共子串：按公共子串搜，排第一。
        let cands = hotspot_candidates(
            "辞职老师拒绝资助自己看世界",
            &["辞职老师".to_owned(), "看世界".to_owned()],
            "",
            &hot,
            3,
        );
        assert_eq!(cands[0], "辞职老师拒绝资助自己看世界");
        assert!(cands.len() <= 3);
        // ASCII 词命中热榜：优先按该词搜。
        let ascii = hotspot_candidates(
            "AI 工具实测",
            &[],
            "讲 AI 提效",
            &["AI也有逃不掉的原生家庭".to_owned(), "无关热点".to_owned()],
            3,
        );
        assert_eq!(ascii[0], "AI");
        // 无热榜（音乐场景）回退到话题，顺序保持且最多 3 个。
        let fallback = hotspot_candidates(
            "写号必备的4个工具站",
            &[
                "自媒体工具".to_owned(),
                "效率工具".to_owned(),
                "写作工具".to_owned(),
                "第四个".to_owned(),
            ],
            "",
            &[],
            3,
        );
        assert_eq!(fallback, vec!["自媒体工具", "效率工具", "写作工具"]);
        // 只有 2 字偶然重合（人生 ⊂ 普通人生活）不算命中，阈值是 4 字。
        let short = hotspot_candidates(
            "人生感悟",
            &[],
            "",
            &["消费税调整如何影响普通人生活".to_owned()],
            3,
        );
        assert_eq!(short, vec!["人生感悟"]);
    }

    #[test]
    fn ascii_tokens_filters_short_numeric_and_stopwords() {
        assert_eq!(
            ascii_tokens("The https 2026 x MoonPub A1 工具"),
            vec!["MoonPub", "A1"]
        );
    }

    #[test]
    fn title_cjk_chunks_splits_long_runs_into_four_char_windows() {
        assert_eq!(title_cjk_chunks("AI 工具 2026"), vec!["工具"]);
        assert_eq!(
            title_cjk_chunks("这是一段超过八个字的标题内容"),
            vec!["这是一段", "是一段超", "一段超过"]
        );
    }

    #[test]
    fn longest_common_substring_keeps_the_earliest_best_match() {
        assert_eq!(
            longest_common_substring("12345abcde", "abcde12345"),
            "12345"
        );
    }

    #[test]
    fn hotspot_candidates_rank_tag_and_ascii_matches_above_fallbacks() {
        // 话题「工具」命中热榜（score 8）应排在未命中的「效率」前。
        let tag_hit = hotspot_candidates(
            "",
            &["效率".to_owned(), "工具".to_owned()],
            "",
            &["工具推荐".to_owned()],
            3,
        );
        assert_eq!(tag_hit[..2], ["工具", "效率"]);
        // 话题命中 8 分高于 2 字母 ASCII 命中 7 分；把 +5 改成 *5 会翻成 10 分。
        let ascii_vs_tag = hotspot_candidates(
            "AA 工具",
            &["工具".to_owned()],
            "",
            &["AA工具推荐".to_owned()],
            3,
        );
        assert_eq!(ascii_vs_tag[..2], ["工具", "AA"]);
    }

    #[test]
    fn plan_rescans_live_description_for_forbidden_words_after_packaging() {
        let root = temp_dir("forbidden-rescan");
        let pkg = root.join("pkg");
        write_package(
            &pkg,
            "测试标题",
            "正常正文",
            &["工具"],
            &[("01.jpg", "image")],
        );
        assert!(plan_from_package(&pkg).is_ok());

        // 打包后往正文或话题里塞禁词/收款码，checks.passed=true 快照不得放行
        write_package(
            &pkg,
            "测试标题",
            "扫码进群领资料",
            &["工具"],
            &[("01.jpg", "image")],
        );
        let err = plan_from_package(&pkg).unwrap_err();
        assert!(err.contains("发布前重扫"), "err: {err}");

        write_package(
            &pkg,
            "测试标题",
            "正常正文",
            &["收款码"],
            &[("01.jpg", "image")],
        );
        assert!(plan_from_package(&pkg).is_err(), "话题里的收款码也要拦");
        let _ = fs::remove_dir_all(&root);
    }
}
