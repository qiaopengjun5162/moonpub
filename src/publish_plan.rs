//! `publish-all` 的显式计划层：先纯决策，再由执行层消费。
//!
//! 借鉴 Sail（RustChinaConf 2026《深入 Sail：用 Rust 重建 Spark》）把「逻辑计划 /
//! 优化规则」与「物理执行」分开的思路：每个平台是跳过还是执行，先落成 `PublishPlan`
//! 数据（动作 + 稳定规则码 + 人读原因）；`--explain` 直接打印这份计划，执行层也只
//! 消费这份计划，不再各自重查台账或输入，避免两处判据慢慢漂移。
//!
//! 边界：本模块是纯决策层——只读调用方传入的台账快照、台账路径与 `PublishAllArgs`，
//! 不读环境变量、不碰文件、不调平台实现、不打开浏览器、不发请求。`--explain` 即使
//! 同时带 `--execute` 也必须零副作用，靠的就是这里没有可产生副作用的路径。

use std::path::Path;

use serde::Serialize;

use crate::cli::PublishAllArgs;
use crate::publish_ledger::{self, Ledger, Platform, PublishRecord};
use crate::receipt::Execution;

/// 计划里单个平台将要发生的事。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PlanAction {
    Execute,
    Skip,
}

/// 一条平台计划：动作 + 稳定规则码 + 人读原因。
///
/// `rule` 沿用回执跳过码（`already_published` / `already_package_ready` /
/// `missing_input`），执行就绪项为 `inputs_ready`；机器消费请认 `rule`，不要解析
/// `reason` 里的中文。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct PlanEntry {
    pub(crate) platform: Platform,
    pub(crate) action: PlanAction,
    pub(crate) rule: &'static str,
    pub(crate) reason: String,
}

/// 一次 `publish-all` 的全部平台计划，顺序与 `--platforms`（或默认全平台）一致。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PublishPlan {
    pub(crate) slug: String,
    pub(crate) entries: Vec<PlanEntry>,
}

impl PublishPlan {
    /// 计划里「将执行」的条目数（不含台账 / 输入导致的跳过）。
    pub(crate) fn execute_count(&self) -> usize {
        self.entries
            .iter()
            .filter(|entry| entry.action == PlanAction::Execute)
            .count()
    }
}

/// 纯决策入口：为每个选中平台算出动作、规则码与原因。
///
/// `ignore_ledger` 由调用方从环境变量解析后传入，本函数自己不读环境，测试可直接
/// 传两种取值验证台账规则。
pub(crate) fn plan_publish_all(
    slug: &str,
    platforms: &[Platform],
    ledger: &Ledger,
    ledger_path: &Path,
    ignore_ledger: bool,
    args: &PublishAllArgs,
) -> PublishPlan {
    let entries = platforms
        .iter()
        .map(|platform| plan_one(slug, *platform, ledger, ledger_path, ignore_ledger, args))
        .collect();
    PublishPlan {
        slug: slug.to_owned(),
        entries,
    }
}

fn plan_one(
    slug: &str,
    platform: Platform,
    ledger: &Ledger,
    ledger_path: &Path,
    ignore_ledger: bool,
    args: &PublishAllArgs,
) -> PlanEntry {
    if !ignore_ledger && let Some(record) = ledger.get(slug, platform) {
        match record.execution {
            Execution::Published => {
                return PlanEntry {
                    platform,
                    action: PlanAction::Skip,
                    rule: "already_published",
                    reason: already_published_reason(slug, record, ledger_path),
                };
            }
            Execution::PackageReady => {
                return PlanEntry {
                    platform,
                    action: PlanAction::Skip,
                    rule: "already_package_ready",
                    reason: package_ready_reason(slug, record),
                };
            }
            Execution::Previewed => {}
        }
    }
    if let Some(reason) = missing_input(args, platform) {
        return PlanEntry {
            platform,
            action: PlanAction::Skip,
            rule: "missing_input",
            reason,
        };
    }
    PlanEntry {
        platform,
        action: PlanAction::Execute,
        rule: "inputs_ready",
        reason: ready_reason(args, platform),
    }
}

fn missing_input(args: &PublishAllArgs, platform: Platform) -> Option<String> {
    let missing = match platform {
        Platform::Wechat => return None,
        Platform::Xhs => {
            if args.xhs_longform {
                return None;
            }
            args.xhs_package.is_none().then_some(
                "--xhs-package <dir> 或 --xhs-longform（也可 --material <dir> 自动推导）",
            )
        }
        Platform::Channels => args
            .channels_package
            .is_none()
            .then_some("--channels-package <dir> 或 --material <dir> 自动推导"),
        Platform::Douyin => {
            if args.douyin_article {
                return None;
            }
            args.douyin_package.is_none().then_some(
                "--douyin-package <dir> 或 --douyin-article（也可 --material <dir> 自动推导）",
            )
        }
        Platform::Bili => return bili_missing(args),
        Platform::Youtube => args
            .youtube_video
            .is_none()
            .then_some("--youtube-video <file>"),
        Platform::Kuaishou => args
            .kuaishou_package
            .is_none()
            .then_some("--kuaishou-package <dir> 或 --material <dir> 自动推导"),
        Platform::Twitter => {
            if args.twitter_text.is_none() && args.twitter_text_file.is_none() {
                return Some(format!(
                    "缺少 --twitter-text <text> 或 --twitter-text-file <file>；{}",
                    platform.next_step()
                ));
            }
            None
        }
    }?;
    Some(format!("缺少 {missing}；{}", platform.next_step()))
}

fn bili_missing(args: &PublishAllArgs) -> Option<String> {
    if args.bili_video.is_some() {
        return None;
    }
    if args.bili_package.is_some() {
        return None;
    }
    if !args.bili_images.is_empty() {
        return args
            .bili_text
            .is_none()
            .then(|| "缺少 --bili-text（B 站图文动态必填正文）".to_owned());
    }
    Some(
        "缺少 --bili-video <file>（投稿视频）、--bili-package <dir>（图文离线包）或 --bili-image <file>... --bili-text <正文>（图文动态）"
            .to_owned(),
    )
}

fn ready_reason(args: &PublishAllArgs, platform: Platform) -> String {
    match platform {
        Platform::Wechat => "无需离线包：--execute 时先 ship 推草稿，再到公众号后台发表".to_owned(),
        Platform::Xhs => {
            if args.xhs_longform {
                "--xhs-longform（长文车道：直接导入文章正文，不走离线包）".to_owned()
            } else {
                package_ready_input(args.xhs_package.as_deref(), "--xhs-package")
            }
        }
        Platform::Channels => {
            package_ready_input(args.channels_package.as_deref(), "--channels-package")
        }
        Platform::Douyin => {
            let base = if args.douyin_article {
                "已选 --douyin-article（抖音文章车道：直接导入文章正文，不走离线包）".to_owned()
            } else {
                package_ready_input(args.douyin_package.as_deref(), "--douyin-package")
            };
            if args.douyin_confirm_publish {
                format!("{base}；带 --douyin-confirm-publish 会由程序点发布")
            } else {
                format!("{base}；未带 --douyin-confirm-publish 只填表停在发布前")
            }
        }
        Platform::Kuaishou => {
            let base = package_ready_input(args.kuaishou_package.as_deref(), "--kuaishou-package");
            if args.kuaishou_confirm_publish {
                format!("{base}；带 --kuaishou-confirm-publish 会由程序点发布")
            } else {
                format!("{base}；未带 --kuaishou-confirm-publish 只填表停在发布前")
            }
        }
        Platform::Bili => bili_ready_reason(args),
        Platform::Youtube => format!(
            "--youtube-video {}",
            args.youtube_video
                .as_deref()
                .map(|path| path.display().to_string())
                .unwrap_or_default()
        ),
        Platform::Twitter => {
            let text = if args.twitter_text.is_some() {
                "--twitter-text"
            } else {
                "--twitter-text-file"
            };
            format!(
                "已提供 --twitter-media ×{} 与 {text}",
                args.twitter_media.len()
            )
        }
    }
}

fn package_ready_input(package: Option<&Path>, flag: &str) -> String {
    match package {
        Some(path) => format!("已提供 {flag} {}", path.display()),
        None => format!("已提供 {flag}"),
    }
}

fn bili_ready_reason(args: &PublishAllArgs) -> String {
    if let Some(video) = &args.bili_video {
        return format!("已提供 --bili-video {}", video.display());
    }
    if let Some(package) = args.bili_package.as_deref() {
        return package_ready_input(Some(package), "--bili-package");
    }
    format!(
        "已提供 --bili-image ×{} 与 --bili-text",
        args.bili_images.len()
    )
}

fn already_published_reason(slug: &str, record: &PublishRecord, ledger_path: &Path) -> String {
    let link = record
        .url
        .as_deref()
        .filter(|url| !url.is_empty())
        .map(|url| format!("，链接 {url}"))
        .unwrap_or_default();
    format!(
        "《{slug}》已于 {} 发布到 {}{link}；已发布的内容不重复发布。确需重发请设 {}=1（或核对台账 {}）",
        publish_ledger::stamp(record.at),
        record.platform.label(),
        publish_ledger::IGNORE_ENV,
        ledger_path.display(),
    )
}

fn package_ready_reason(slug: &str, record: &PublishRecord) -> String {
    format!(
        "《{slug}》在 {} 的最近状态是「待人工/待核实」（{}）：为避免重复发布或重复副作用先跳过。去平台确认后用 moonpub mark-published {slug} --platform {} --url <链接> 收口；确需重跑请设 {}=1",
        record.platform.label(),
        publish_ledger::stamp(record.at),
        record.platform.id(),
        publish_ledger::IGNORE_ENV,
    )
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{PlanAction, PublishPlan, plan_publish_all};
    use crate::cli::PublishAllArgs;
    use crate::publish_ledger::{Ledger, Platform, PublishRecord};
    use crate::receipt::Execution;

    fn publish_args(article: &str) -> PublishAllArgs {
        PublishAllArgs {
            article: PathBuf::from(article),
            platforms: Vec::new(),
            execute: false,
            explain: false,
            progress: None,
            headed: false,
            temporary_profile: false,
            material: None,
            xhs_package: None,
            xhs_longform: false,
            channels_package: None,
            douyin_package: None,
            douyin_article: false,
            douyin_confirm_publish: false,
            kuaishou_package: None,
            kuaishou_confirm_publish: false,
            bili_package: None,
            bili_video: None,
            bili_images: Vec::new(),
            bili_text: None,
            bili_title: None,
            bili_desc: None,
            bili_tag: None,
            bili_tid: None,
            bili_cover: None,
            youtube_video: None,
            youtube_title: None,
            youtube_desc: None,
            youtube_privacy: None,
            twitter_media: Vec::new(),
            twitter_text: None,
            twitter_text_file: None,
        }
    }

    fn ledger_with(slug: &str, platform: Platform, execution: Execution) -> Ledger {
        let mut ledger = Ledger::default();
        ledger.record(PublishRecord {
            slug: slug.to_owned(),
            platform,
            execution,
            url: Some("https://example.com/post".to_owned()),
            detail: "test".to_owned(),
            at: 0,
        });
        ledger
    }

    fn plan_for(ledger: &Ledger, ignore_ledger: bool, args: &PublishAllArgs) -> PublishPlan {
        plan_publish_all(
            "demo",
            Platform::ALL,
            ledger,
            Path::new("/tmp/articles/.moonpub/publish-ledger.json"),
            ignore_ledger,
            args,
        )
    }

    fn entry(plan: &PublishPlan, platform: Platform) -> &super::PlanEntry {
        plan.entries
            .iter()
            .find(|entry| entry.platform == platform)
            .expect("platform in plan")
    }

    #[test]
    fn ledger_skip_rules_win_over_missing_input() {
        let mut ledger = Ledger::default();
        ledger.record(PublishRecord {
            slug: "demo".to_owned(),
            platform: Platform::Xhs,
            execution: Execution::Published,
            url: Some("https://x/1".to_owned()),
            detail: "published".to_owned(),
            at: 0,
        });
        ledger.record(PublishRecord {
            slug: "demo".to_owned(),
            platform: Platform::Douyin,
            execution: Execution::PackageReady,
            url: None,
            detail: "filled".to_owned(),
            at: 0,
        });

        let args = publish_args("demo.md");
        let plan = plan_for(&ledger, false, &args);

        let xhs = entry(&plan, Platform::Xhs);
        assert_eq!(xhs.action, PlanAction::Skip);
        assert_eq!(xhs.rule, "already_published");
        assert!(xhs.reason.contains("https://x/1"), "{}", xhs.reason);
        assert!(
            xhs.reason.contains("MOONPUB_PUBLISH_IGNORE_LEDGER"),
            "{}",
            xhs.reason
        );
        assert!(xhs.reason.contains("publish-ledger.json"), "{}", xhs.reason);

        let douyin = entry(&plan, Platform::Douyin);
        assert_eq!(douyin.action, PlanAction::Skip);
        assert_eq!(douyin.rule, "already_package_ready");
        assert!(
            douyin.reason.contains("mark-published demo"),
            "{}",
            douyin.reason
        );

        let bili = entry(&plan, Platform::Bili);
        assert_eq!(bili.rule, "missing_input");
    }

    #[test]
    fn previewed_ledger_entry_does_not_block_execution() {
        let ledger = ledger_with("demo", Platform::Xhs, Execution::Previewed);
        let mut args = publish_args("demo.md");
        args.xhs_package = Some(PathBuf::from("pkg"));
        let plan = plan_for(&ledger, false, &args);
        let xhs = entry(&plan, Platform::Xhs);
        assert_eq!(xhs.action, PlanAction::Execute);
        assert_eq!(xhs.rule, "inputs_ready");
        assert!(xhs.reason.contains("--xhs-package pkg"), "{}", xhs.reason);
    }

    #[test]
    fn ignore_ledger_turns_published_into_execute() {
        let ledger = ledger_with("demo", Platform::Xhs, Execution::Published);
        let mut args = publish_args("demo.md");
        args.xhs_package = Some(PathBuf::from("pkg"));
        let plan = plan_for(&ledger, true, &args);
        let xhs = entry(&plan, Platform::Xhs);
        assert_eq!(xhs.action, PlanAction::Execute);
        assert_eq!(xhs.rule, "inputs_ready");
    }

    #[test]
    fn missing_input_names_the_required_flag_per_platform() {
        let ledger = Ledger::default();
        let args = publish_args("demo.md");
        let plan = plan_for(&ledger, false, &args);
        for (platform, flag) in [
            (Platform::Xhs, "--xhs-package"),
            (Platform::Channels, "--channels-package"),
            (Platform::Douyin, "--douyin-package"),
            (Platform::Kuaishou, "--kuaishou-package"),
            (Platform::Youtube, "--youtube-video"),
            (Platform::Bili, "--bili-video"),
            (Platform::Twitter, "twitter-publish"),
        ] {
            let row = entry(&plan, platform);
            assert_eq!(row.action, PlanAction::Skip, "{platform:?}");
            assert_eq!(row.rule, "missing_input", "{platform:?}");
            assert!(row.reason.contains(flag), "{platform:?}: {}", row.reason);
            assert!(
                row.reason.starts_with("缺少 "),
                "{platform:?}: {}",
                row.reason
            );
        }
    }

    #[test]
    fn bili_accepts_video_or_image_text_pair_only() {
        let ledger = Ledger::default();
        let mut args = publish_args("demo.md");
        args.bili_images = vec![PathBuf::from("a.png")];
        let plan = plan_for(&ledger, false, &args);
        let bili = entry(&plan, Platform::Bili);
        assert_eq!(bili.rule, "missing_input");
        assert!(bili.reason.contains("--bili-text"), "{}", bili.reason);

        args.bili_text = Some("正文".to_owned());
        let plan = plan_for(&ledger, false, &args);
        let bili = entry(&plan, Platform::Bili);
        assert_eq!(bili.action, PlanAction::Execute);
        assert!(bili.reason.contains("--bili-image ×1"), "{}", bili.reason);

        args.bili_images.clear();
        args.bili_video = Some(PathBuf::from("clip.mp4"));
        let plan = plan_for(&ledger, false, &args);
        let bili = entry(&plan, Platform::Bili);
        assert_eq!(bili.action, PlanAction::Execute);
        assert!(bili.reason.contains("clip.mp4"), "{}", bili.reason);

        // 离线包是第三条输入：有包就不需要单张图与正文；视频仍优先于包。
        args.bili_video = None;
        args.bili_package = Some(PathBuf::from("bili-pkg"));
        let plan = plan_for(&ledger, false, &args);
        let bili = entry(&plan, Platform::Bili);
        assert_eq!(bili.action, PlanAction::Execute);
        assert!(
            bili.reason.contains("--bili-package bili-pkg"),
            "{}",
            bili.reason
        );
        args.bili_video = Some(PathBuf::from("clip.mp4"));
        let plan = plan_for(&ledger, false, &args);
        let bili = entry(&plan, Platform::Bili);
        assert!(bili.reason.contains("clip.mp4"), "{}", bili.reason);
    }

    #[test]
    fn wechat_needs_no_local_package_and_confirm_flags_are_described() {
        let ledger = Ledger::default();
        let mut args = publish_args("demo.md");
        args.douyin_package = Some(PathBuf::from("dy"));
        args.kuaishou_package = Some(PathBuf::from("ks"));
        let plan = plan_for(&ledger, false, &args);
        assert_eq!(entry(&plan, Platform::Wechat).action, PlanAction::Execute);

        let douyin = entry(&plan, Platform::Douyin);
        assert!(
            douyin.reason.contains("只填表停在发布前"),
            "{}",
            douyin.reason
        );
        let kuaishou = entry(&plan, Platform::Kuaishou);
        assert!(
            kuaishou.reason.contains("只填表停在发布前"),
            "{}",
            kuaishou.reason
        );

        args.douyin_confirm_publish = true;
        args.kuaishou_confirm_publish = true;
        let plan = plan_for(&ledger, false, &args);
        let douyin = entry(&plan, Platform::Douyin);
        assert!(
            douyin.reason.contains("会由程序点发布"),
            "{}",
            douyin.reason
        );
        let kuaishou = entry(&plan, Platform::Kuaishou);
        assert!(
            kuaishou.reason.contains("会由程序点发布"),
            "{}",
            kuaishou.reason
        );
    }

    #[test]
    fn plan_preserves_platform_order_and_counts_execute_entries() {
        let ledger = Ledger::default();
        let mut args = publish_args("demo.md");
        args.xhs_package = Some(PathBuf::from("pkg"));
        args.youtube_video = Some(PathBuf::from("clip.mp4"));
        let selected = [Platform::Kuaishou, Platform::Wechat, Platform::Xhs];
        let plan = plan_publish_all(
            "demo",
            &selected,
            &ledger,
            Path::new("ledger.json"),
            false,
            &args,
        );
        let order: Vec<Platform> = plan.entries.iter().map(|entry| entry.platform).collect();
        assert_eq!(order, selected);
        assert_eq!(plan.execute_count(), 2);
        assert_eq!(entry(&plan, Platform::Kuaishou).rule, "missing_input");
        assert_eq!(entry(&plan, Platform::Xhs).action, PlanAction::Execute);
    }

    #[test]
    fn published_reason_without_url_has_no_blank_link() {
        let mut ledger = Ledger::default();
        ledger.record(PublishRecord {
            slug: "demo".to_owned(),
            platform: Platform::Wechat,
            execution: Execution::Published,
            url: None,
            detail: String::new(),
            at: 0,
        });
        let plan = plan_for(&ledger, false, &publish_args("demo.md"));
        let wechat = entry(&plan, Platform::Wechat);
        assert!(!wechat.reason.contains("链接"), "{}", wechat.reason);
    }

    #[test]
    fn longform_and_article_lanes_make_xhs_and_douyin_ready() {
        let ledger = Ledger::default();
        let mut args = publish_args("demo.md");
        args.xhs_longform = true;
        args.douyin_article = true;
        let plan = plan_for(&ledger, false, &args);

        let xhs = entry(&plan, Platform::Xhs);
        assert_eq!(xhs.action, PlanAction::Execute);
        assert_eq!(xhs.rule, "inputs_ready");
        assert!(xhs.reason.contains("--xhs-longform"), "{}", xhs.reason);

        let douyin = entry(&plan, Platform::Douyin);
        assert_eq!(douyin.action, PlanAction::Execute);
        assert_eq!(douyin.rule, "inputs_ready");
        assert!(
            douyin.reason.contains("--douyin-article"),
            "{}",
            douyin.reason
        );
        assert!(
            douyin.reason.contains("只填表停在发布前"),
            "{}",
            douyin.reason
        );

        args.douyin_confirm_publish = true;
        let plan = plan_for(&ledger, false, &args);
        let douyin = entry(&plan, Platform::Douyin);
        assert!(
            douyin.reason.contains("会由程序点发布"),
            "{}",
            douyin.reason
        );
    }

    #[test]
    fn twitter_needs_copy_text_and_reports_media_count() {
        let ledger = Ledger::default();
        let mut args = publish_args("demo.md");
        args.twitter_media = vec![PathBuf::from("a.png"), PathBuf::from("b.png")];
        let plan = plan_for(&ledger, false, &args);
        let twitter = entry(&plan, Platform::Twitter);
        assert_eq!(twitter.action, PlanAction::Skip);
        assert_eq!(twitter.rule, "missing_input");
        assert!(
            twitter.reason.contains("--twitter-text"),
            "{}",
            twitter.reason
        );
        assert!(
            twitter.reason.contains("twitter-publish"),
            "{}",
            twitter.reason
        );

        args.twitter_text = Some("hello".to_owned());
        let plan = plan_for(&ledger, false, &args);
        let twitter = entry(&plan, Platform::Twitter);
        assert_eq!(twitter.action, PlanAction::Execute);
        assert_eq!(twitter.rule, "inputs_ready");
        assert!(
            twitter.reason.contains("--twitter-media ×2"),
            "{}",
            twitter.reason
        );
        assert!(
            twitter.reason.contains("--twitter-text"),
            "{}",
            twitter.reason
        );

        args.twitter_text = None;
        args.twitter_text_file = Some(PathBuf::from("copy.txt"));
        let plan = plan_for(&ledger, false, &args);
        let twitter = entry(&plan, Platform::Twitter);
        assert_eq!(twitter.action, PlanAction::Execute);
        assert!(
            twitter.reason.contains("--twitter-text-file"),
            "{}",
            twitter.reason
        );
    }
}
