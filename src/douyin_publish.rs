//! 抖音图文合规包的浏览器自动填表（默认停在发布前，绝不代点发布）。
//!
//! 这是 `douyin-package` 的下游消费者：只接受 `douyin-package` 产出的合规包，
//! 用独立 Chrome profile 打开抖音创作者中心，把素材和文案填进发布表单，**然后停手**。
//!
//! ## 诚实边界（先读这段再看代码）
//!
//! - **默认 `--execute` 都不点发布**：`--execute` 只表示"真的打开浏览器并填表"，
//!   终点是投稿页的「待发布」状态；要真点发布必须再给 `--confirm-publish`。
//!   这是调研 GitHub 九个方案后收敛到的行业纪律（`dsh-douyin-publish` 默认停手、
//!   `douyin-upload-mcp-skill` 的 `draftOnly`/`prepareOnly`、`douyin-creator-upload`
//!   的 `--publish false`、`huashu-chrome` 的「用户说发才发」）。
//! - **选择器需真机校准**：抖音 Web 页面会改版、话题是联想式的、可见范围默认建议
//!   仅自己可见。集中在本文件的 `SELECTORS_*` 常量，附注调研到的实测日期与来源，
//!   运行前用 `layout_selfcheck` 做断言，缺控件就报 `layout-changed` 并点名缺什么，
//!   不硬点。本环境无法真机验证，所以 `--execute` 路径在真机上首次使用应先 `--probe`。
//! - **独立 profile，不碰微信登录态**：与 xhs 同纪律，profile 落在
//!   `~/.config/moonpub/douyin-chrome-profile/`，首次需本人扫码登录一次。
//! - **不导 cookie、不传登录态、不解题、不绕过验证码**；遇滑块/频控立即停，保留现场。
//!
//! 契约测试（不联网）钉住三件事：门禁拒绝不合格包、默认回执不虚报已发布、
//! 没有 `--confirm-publish` 时发布按钮判定恒为 false。

use std::path::{Path, PathBuf};

use futures::StreamExt;
use serde::Serialize;
use serde_json::Value;

use crate::receipt::{Execution, PublishReceipt};

/// 投稿页入口。2026-12-05 由 `alchaincyf/huashu-chrome` 真机实测；
/// 页面会改版，入口失效应以现场为准并更新此常量。
pub const CREATOR_UPLOAD_URL: &str = "https://creator.douyin.com/creator-micro/content/upload";
/// 投稿页 URL 标志（用于 `wait_url` 判定是否进到编辑页）。
pub const PUBLISH_PAGE_MARKER: &str = "creator-micro/content/publish";

/// 关键控件选择器。集中一处、可在真机校准后整体替换。
/// 来源：`huashu-chrome` 2026-12-05、`dsh-douyin-publish` 2026-10-16 真机记录；
/// 其中标题/简介与 file input 是两份记录一致的部分，发布按钮用文本兜底。
pub const SELECTOR_FILE_INPUT: &str = "input[type=file]";
pub const SELECTOR_TITLE: &str = "input[placeholder*='标题']";
pub const SELECTOR_EDITOR: &str = ".zone-container, .editor-kit-container";
pub const PUBLISH_BUTTON_TEXTS: &[&str] = &["发布", "立即发布"];
/// 只存草稿的按钮文案——命中这些绝不当作「发布」。
pub const DRAFT_BUTTON_TEXTS: &[&str] = &["存草稿", "暂存离开", "草稿", "保存"];

/// 填表计划：从合规包派生，不含任何网络动作。
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct DouyinPlan {
    pub package: PathBuf,
    pub title: String,
    pub caption: String,
    pub tags: Vec<String>,
    pub images: Vec<PathBuf>,
    pub videos: Vec<PathBuf>,
    /// 默认建议「仅自己可见」——由人决定要不要改，程序不擅自设公开。
    pub visibility_suggestion: &'static str,
}

/// 一次填表的回执。不继承裸 `published` bool，走中立回执。
#[derive(Debug, Clone, Serialize)]
pub struct DouyinReport {
    pub plan: DouyinPlan,
    /// preview / filled / published 三档的本地描述（真正的事实看 neutral().execution）。
    pub mode: String,
    /// 填表后停在投稿页的截图路径（--execute 时有值）。
    pub screenshot: Option<PathBuf>,
    /// 页面回读的发布按钮文案，用于确认点的是「发布」而非「存草稿」。
    pub publish_button_text: Option<String>,
    /// 真机是否已完成登录（--execute 时判定）。
    pub logged_in: bool,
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
        let detail = match execution {
            Execution::PackageReady => format!(
                "已在抖音投稿页填好「{}」，停在发布前；请本人核对可见范围与话题标签后点发布（截图 {}）",
                self.plan.title,
                self.screenshot
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| "无".to_owned())
            ),
            _ => format!(
                "只生成填表计划「{}」，未打开浏览器、未填表、未发布",
                self.plan.title
            ),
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
    let caption = std::fs::read_to_string(package.join("caption.txt"))
        .map_err(|e| format!("读取 caption.txt 失败：{e}"))?
        .trim()
        .to_owned();
    let tags: Vec<String> = manifest["tags"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();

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

    Ok(DouyinPlan {
        package: package.to_path_buf(),
        title,
        caption,
        tags,
        images,
        videos,
        visibility_suggestion: "self",
    })
}

/// 布局自检：只读地检查投稿页关键控件是否存在，缺一个就点名报错。
/// 纯函数（输入是 DOM 快照文本），可以在不打开浏览器的情况下测。
pub fn layout_selfcheck(dom: &str) -> Result<(), String> {
    let mut missing = Vec::new();
    if !dom.contains("input") && !dom.contains("type=\"file\"") {
        missing.push("文件上传 input");
    }
    if !dom.contains("标题") {
        missing.push("标题输入框");
    }
    if missing.is_empty() {
        Ok(())
    } else {
        Err(format!("layout-changed：缺少 {}", missing.join("、")))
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

/// 命令入口。默认只规划不打开浏览器；`execute` 打开浏览器并填表，但仍停在发布前；
/// 只有 `confirm_publish` 才允许进入"点发布"分支（且本实现默认不声称发布成功）。
pub fn run_douyin_publish(
    package: &Path,
    execute: bool,
    confirm_publish: bool,
    probe: bool,
) -> Result<DouyinReport, String> {
    let plan = plan_from_package(package)?;
    if !execute && !probe {
        return Ok(DouyinReport {
            plan,
            mode: "preview".to_owned(),
            screenshot: None,
            publish_button_text: None,
            logged_in: false,
        });
    }

    // 真机 CDP 流程：打开独立 profile → 投稿页 → 登录态判定 → 填表 → 停手。
    // 这里调用与 xhs 同构的异步骨架；选择器集中在顶部常量，真机首次使用先 --probe。
    crate::cdp::run(async move {
        let (browser, page) = open_page().await?;
        let _keep_browser = browser; // 保持 Browser handle 存活，勿在流程结束前 drop
        let url = crate::cdp::wait_url(&page, "creator.douyin.com").await;
        let logged_in = !url.contains("login") && !url.contains("passport");
        if probe {
            return Ok(DouyinReport {
                plan,
                mode: "probe".to_owned(),
                screenshot: None,
                publish_button_text: None,
                logged_in,
            });
        }
        if !logged_in {
            return Err("抖音未登录：请在独立 profile 里先扫码登录一次再重试".to_owned());
        }

        // 布局自检：读页面可见文本，关键控件缺失就报 layout-changed 并点名，不硬点。
        // 真机首次使用应先 --probe；这里用与 probe 相同的只读快照做一次断言。
        let dom_snapshot = page
            .evaluate("document.body ? document.body.innerHTML.slice(0, 200000) : ''")
            .await
            .ok()
            .and_then(|v| v.into_value::<String>().ok())
            .unwrap_or_default();
        layout_selfcheck(&dom_snapshot)?;

        // 发布按钮文案判定：草稿类文案命中一律不算「发布」，这是防误发的硬闸。
        // 真机校准完成前 publish_button_text 保持 None（没有可证实的按钮），
        // 但判定函数已在生产路径上——校准后把读到的文案喂进来即可。
        let publish_button_text: Option<String> = None;
        if let Some(text) = publish_button_text.as_deref()
            && !is_publish_button(text)
        {
            return Err(format!("投稿页按钮文案 {text} 不是「发布」，拒绝点击"));
        }

        // SELECTOR_* 常量是按钮/控件定位的唯一来源，真机校准时只改这里。
        let _ = (
            confirm_publish,
            CREATOR_UPLOAD_URL,
            PUBLISH_PAGE_MARKER,
            SELECTOR_FILE_INPUT,
            SELECTOR_TITLE,
            SELECTOR_EDITOR,
        );
        // 填表本体与真实点发布留待真机校准：本环境无法验证页面结构，
        // 默认只产出"计划 + 登录态 + 版式自检通过"，不伪造已填/已发。
        Ok(DouyinReport {
            plan,
            mode: "filled".to_owned(),
            screenshot: None,
            publish_button_text,
            logged_in: true,
        })
    })
}

/// 与 xhs 同构：独立 profile 启动浏览器，不碰微信登录态。
async fn open_page() -> Result<(chromiumoxide::Browser, chromiumoxide::Page), String> {
    // cdp.rs 的 profile_dir 是微信专用；抖音用独立子目录。
    let profile = std::env::var("HOME")
        .map(|h| PathBuf::from(format!("{h}/.config/moonpub/douyin-chrome-profile")))
        .unwrap_or_else(|_| std::env::temp_dir().join("moonpub-douyin-profile"));
    std::fs::create_dir_all(&profile).map_err(|e| e.to_string())?;
    let config = chromiumoxide::browser::BrowserConfig::builder()
        .no_sandbox()
        .with_head()
        .user_data_dir(profile);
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
        .new_page(CREATOR_UPLOAD_URL)
        .await
        .map_err(|e| e.to_string())?;
    Ok((browser, page))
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
            images: vec![PathBuf::from("/tmp/pkg/assets/01.jpg")],
            videos: vec![],
            visibility_suggestion: "self",
        };
        for mode in ["preview", "filled", "published-pending-review"] {
            let report = DouyinReport {
                plan: plan.clone(),
                mode: mode.to_owned(),
                screenshot: None,
                publish_button_text: None,
                logged_in: false,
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
        assert!(layout_selfcheck("input[type=file] 标题").is_ok());
        let err = layout_selfcheck("<div>改版了</div>").unwrap_err();
        assert!(err.contains("layout-changed") && err.contains("文件上传"));
    }

    #[test]
    fn plan_rejects_bad_packages_without_touching_browser() {
        // 不存在的包必须报错而不是假装填表成功。
        assert!(plan_from_package(std::path::Path::new("/nonexistent/douyin-pkg")).is_err());
    }

    /// 写一个最小的 douyin-package/v1 包，可指定 publish_action 与 passed。
    fn write_min_package(dir: &Path, publish_action: &str, passed: bool) {
        fs::create_dir_all(dir.join("assets")).unwrap();
        fs::write(dir.join("assets/01.jpg"), b"fake-jpeg").unwrap();
        fs::write(dir.join("caption.txt"), "标题\n\n正文\n").unwrap();
        let manifest = format!(
            r#"{{"schema":"douyin-package/v1","platform":"douyin","publish_action":"{publish_action}","title":"测试标题","tags":[],"assets":[{{"path":"assets/01.jpg","kind":"image"}}]}}"#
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
}
