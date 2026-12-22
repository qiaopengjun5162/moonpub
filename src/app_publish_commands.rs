use std::path::Path;

use crate::article::resolve_article_path;
use crate::cdp::BrowserFlags;
use crate::config::Config;
use crate::error::AppError;
use crate::protocol::push_json;
use crate::publish_ledger::{self, Ledger, Platform, PublishRecord};
use crate::push::push_article_output;
use crate::receipt::{Execution, PublishReceipt};

pub(crate) type PublishAutomationFn = for<'a> fn(bool, BrowserFlags<'a>) -> Result<String, String>;

pub(crate) struct PushCommand<'a> {
    pub(crate) article: &'a Path,
    pub(crate) auto_render: bool,
    pub(crate) temporary_profile: bool,
    pub(crate) json: bool,
}

pub(crate) fn run_publish_automation(
    headed: bool,
    flags: BrowserFlags<'_>,
    action: PublishAutomationFn,
) -> Result<String, AppError> {
    action(headed, flags).map_err(|message| AppError::PushFailed {
        message,
        ip_hint: None,
    })
}

/// `step-test` 的账号名片搜索名要读 `<articles>/.moonpub/preview_to`，所以单独
/// 把 articles 根传进去（`run_publish_automation` 的其它动作不读写该文件）。
pub(crate) fn run_step_test_command(
    articles_dir: &Path,
    headed: bool,
    flags: BrowserFlags<'_>,
) -> Result<String, AppError> {
    crate::publish::step_test(articles_dir, headed, flags).map_err(|message| AppError::PushFailed {
        message,
        ip_hint: None,
    })
}

pub(crate) fn run_wechat_draft_command(
    articles_dir: &Path,
    cfg: &Config,
    command: PushCommand<'_>,
) -> Result<String, AppError> {
    let article_path = resolve_article_path(articles_dir, command.article);
    let slug = crate::article::article_slug(command.article)?;
    publish_ledger_gate(articles_dir, &slug, Platform::Wechat)?;
    let output = push_article_output(
        articles_dir,
        command.article,
        command.auto_render,
        command.temporary_profile,
        cfg,
    )?;
    record_publish_execution(
        articles_dir,
        &slug,
        Platform::Wechat,
        Execution::PackageReady,
        None,
        format!(
            "微信草稿已推送（media_id={}），去公众号后台发表后运行 moonpub mark-published {}",
            output.media_id,
            command.article.display()
        ),
    )?;
    if command.json {
        let next = "check in WeChat backend, then publish manually";
        Ok(push_json(
            &article_path,
            &output.media_id,
            output.stage,
            next,
        ))
    } else {
        Ok(output.message)
    }
}

pub(crate) fn run_publish_command(
    articles_dir: &Path,
    cfg: &Config,
    target: &str,
    command: PushCommand<'_>,
) -> Result<String, AppError> {
    match target {
        "wechat-draft" => run_wechat_draft_command(articles_dir, cfg, command),
        other => Err(AppError::UnknownCommand(format!("publish target {other}"))),
    }
}

/// 读统一台账；文件坏了或审计链/锚点校验失败会把警告打到 stderr（绝不污染 `--json` 的 stdout）。
pub(crate) fn load_publish_ledger(articles_dir: &Path) -> Ledger {
    let path = publish_ledger::ledger_path(articles_dir);
    let (ledger, warning) = Ledger::load(&path);
    if let Some(warning) = warning {
        eprintln!("⚠ {warning}");
    } else if path.exists()
        && let Err(error) = Ledger::verify_saved(&path)
    {
        eprintln!("⚠ 发布台账校验失败：{error}");
    }
    ledger
}

/// 通用闸门：该文章在该平台已是 `Published` 时拒绝继续发布。
///
/// 没有碰浏览器、没有发请求，所以归到 `BuildFailed`（step 固定为 `publish-ledger`）；
/// 设 `MOONPUB_PUBLISH_IGNORE_LEDGER=1` 可显式绕过。
pub(crate) fn publish_ledger_gate(
    articles_dir: &Path,
    slug: &str,
    platform: Platform,
) -> Result<(), AppError> {
    if publish_ledger::ignore_ledger() {
        return Ok(());
    }
    let ledger = load_publish_ledger(articles_dir);
    if !ledger.is_published(slug, platform) {
        return Ok(());
    }
    let Some(record) = ledger.get(slug, platform) else {
        return Ok(());
    };
    let link = record
        .url
        .as_deref()
        .filter(|url| !url.is_empty())
        .map(|url| format!("，链接 {url}"))
        .unwrap_or_default();
    Err(AppError::BuildFailed {
        step: "publish-ledger",
        message: format!(
            "《{slug}》已于 {} 发布到 {}{link}；已发布的内容不重复发布。确需重发请设 {}=1（或核对台账 {}）",
            publish_ledger::stamp(record.at),
            platform.label(),
            publish_ledger::IGNORE_ENV,
            publish_ledger::ledger_path(articles_dir).display(),
        ),
    })
}

/// 写一条状态到统一台账（只升不降由 `Ledger::record` 保证）。
pub(crate) fn record_publish(articles_dir: &Path, incoming: PublishRecord) -> Result<(), AppError> {
    let path = publish_ledger::ledger_path(articles_dir);
    let (mut ledger, warning) = Ledger::load(&path);
    if let Some(warning) = warning {
        eprintln!("⚠ {warning}");
    }
    ledger.record(incoming);
    ledger
        .save(&path)
        .map_err(|source| AppError::Io { path, source })
}

/// 按 (slug, platform, execution) 记一条状态。
pub(crate) fn record_publish_execution(
    articles_dir: &Path,
    slug: &str,
    platform: Platform,
    execution: Execution,
    url: Option<String>,
    detail: String,
) -> Result<(), AppError> {
    record_publish(
        articles_dir,
        PublishRecord {
            slug: slug.to_owned(),
            platform,
            execution,
            url,
            detail,
            at: publish_ledger::unix_now(),
        },
    )
}

/// 把平台产出的中立回执记进统一台账；被拦下（`skipped`）或平台标识不认识时不改状态。
pub(crate) fn record_publish_receipt(
    articles_dir: &Path,
    slug: &str,
    receipt: &PublishReceipt,
) -> Result<(), AppError> {
    let path = publish_ledger::ledger_path(articles_dir);
    let (mut ledger, warning) = Ledger::load(&path);
    if let Some(warning) = warning {
        eprintln!("⚠ {warning}");
    }
    if !ledger.record_receipt(slug, receipt, publish_ledger::unix_now()) {
        return Ok(());
    }
    ledger
        .save(&path)
        .map_err(|source| AppError::Io { path, source })
}

/// 解析某个发布包对应的文章 slug：显式 `--article` 优先；否则读合规包的
/// `source_article`（只有 xhs-package 会记）。两边都没有返回 `None`——
/// 不猜 slug，调用方据此跳过台账入账而不是往错误文章上记一笔。
pub(crate) fn package_article_slug(
    package: &Path,
    explicit: Option<&Path>,
) -> Result<Option<String>, AppError> {
    if let Some(article) = explicit {
        return Ok(Some(crate::article::article_slug(article)?));
    }
    let path = package.join("compliance.json");
    let Ok(raw) = std::fs::read_to_string(path) else {
        return Ok(None);
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return Ok(None);
    };
    Ok(value
        .get("source_article")
        .and_then(|v| v.as_str())
        .map(Path::new)
        .and_then(|path| path.file_stem())
        .and_then(|stem| stem.to_str())
        .map(str::to_owned))
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{
        PushCommand, package_article_slug, record_publish_receipt, run_publish_automation,
        run_publish_command,
    };
    use crate::cdp::BrowserFlags;
    use crate::config::Config;
    use crate::error::AppError;
    use crate::publish_ledger::{Ledger, Platform, ledger_path};
    use crate::receipt::{Execution, PublishReceipt, Skipped};

    fn failing_automation(_: bool, _: BrowserFlags<'_>) -> Result<String, String> {
        Err("browser session expired".to_owned())
    }

    #[test]
    fn publish_automation_maps_string_error_to_push_failed() {
        let err = run_publish_automation(false, BrowserFlags::new(true, None), failing_automation)
            .unwrap_err();

        match err {
            AppError::PushFailed { message, ip_hint } => {
                assert_eq!(message, "browser session expired");
                assert_eq!(ip_hint, None);
            }
            other => panic!("expected PushFailed, got {other:?}"),
        }
    }

    #[test]
    fn unknown_publish_target_fails_before_article_or_network_access() {
        let command = PushCommand {
            article: Path::new("missing.md"),
            auto_render: true,
            temporary_profile: false,
            json: true,
        };
        let err = run_publish_command(
            Path::new("/definitely/missing/articles"),
            &Config::default(),
            "ghost",
            command,
        )
        .unwrap_err();

        match err {
            AppError::UnknownCommand(command) => {
                assert_eq!(command, "publish target ghost");
            }
            other => panic!("expected UnknownCommand, got {other:?}"),
        }
    }

    fn receipt_with(
        platform: &'static str,
        execution: Execution,
        skipped: Option<Skipped>,
    ) -> PublishReceipt {
        PublishReceipt {
            platform,
            execution,
            url: Some("https://x/1".to_owned()),
            skipped,
            detail: "ok".to_owned(),
        }
    }

    #[test]
    fn record_publish_receipt_persists_published_receipt_to_ledger() {
        let dir = tempfile::tempdir().unwrap();
        let articles = dir.path();

        record_publish_receipt(
            articles,
            "demo",
            &receipt_with("xhs", Execution::Published, None),
        )
        .unwrap();

        let (ledger, warning) = Ledger::load(&ledger_path(articles));
        assert!(warning.is_none(), "{warning:?}");
        let stored = ledger.get("demo", Platform::Xhs).unwrap();
        assert_eq!(stored.execution, Execution::Published);
        assert_eq!(stored.url.as_deref(), Some("https://x/1"));
        assert_eq!(stored.detail, "ok");
    }

    #[test]
    fn record_publish_receipt_ignores_skipped_and_unknown_platform_receipts() {
        let skipped = receipt_with(
            "bili",
            Execution::Previewed,
            Some(Skipped {
                code: "already_published",
                reason: "已发布".to_owned(),
            }),
        );
        let dir = tempfile::tempdir().unwrap();
        record_publish_receipt(dir.path(), "demo", &skipped).unwrap();
        assert!(
            !ledger_path(dir.path()).exists(),
            "被拦下的回执不该新建台账文件"
        );

        let unknown = receipt_with("ghost", Execution::Published, None);
        let dir = tempfile::tempdir().unwrap();
        record_publish_receipt(dir.path(), "demo", &unknown).unwrap();
        assert!(
            !ledger_path(dir.path()).exists(),
            "不认识的平台标识不该入账"
        );
    }

    #[test]
    fn package_article_slug_reads_explicit_article_then_compliance_source() {
        let dir = tempfile::tempdir().unwrap();
        let package = dir.path();

        assert_eq!(
            package_article_slug(package, Some(Path::new("notes/explicit.md"))).unwrap(),
            Some("explicit".to_owned())
        );
        assert_eq!(package_article_slug(package, None).unwrap(), None);

        std::fs::write(package.join("compliance.json"), "{}").unwrap();
        assert_eq!(package_article_slug(package, None).unwrap(), None);

        std::fs::write(package.join("compliance.json"), "not json").unwrap();
        assert_eq!(package_article_slug(package, None).unwrap(), None);

        std::fs::write(
            package.join("compliance.json"),
            r#"{"source_article":"notes/demo.md"}"#,
        )
        .unwrap();
        assert_eq!(
            package_article_slug(package, None).unwrap(),
            Some("demo".to_owned())
        );

        std::fs::write(package.join("compliance.json"), r#"{"source_article":""}"#).unwrap();
        assert_eq!(package_article_slug(package, None).unwrap(), None);
    }
}
