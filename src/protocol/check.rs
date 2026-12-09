use super::escape_json;
use super::serialize_json;
use crate::article::parse_frontmatter;
use crate::bundle::ArticleBundle;
use crate::error::AppError;
use crate::preflight::PreflightReport;
use crate::push::PushOutput;
use serde::Serialize;
use std::path::Path;
#[derive(Serialize)]
struct PreviewJsonPayload<'a> {
    command: &'static str,
    schema_version: &'static str,
    article_path: String,
    html_path: String,
    opened_browser: bool,
    next_command: &'a str,
}

/// `root` 只决定路径怎么印：JSON 里的 `article_path` / `html_path` 与文本版、
/// 与 `status` 列表共用同一套工作区相对形式。同一个文件在 JSON 和文本里
/// 有两种写法时，脚本与人对着同一段输出讨论的其实是两个字符串。
pub(crate) fn preview_json(
    root: &Path,
    article_path: &Path,
    html_path: &Path,
    open_browser: bool,
    next_command: &str,
) -> String {
    serialize_json(&PreviewJsonPayload {
        command: "preview",
        schema_version: "preview/v1",
        article_path: crate::human_path::display_path(root, article_path),
        html_path: crate::human_path::display_path(root, html_path),
        opened_browser: open_browser,
        next_command,
    })
}

/// `root` 只决定路径怎么印，判断逻辑与它无关。
pub(crate) fn check_json(
    root: &Path,
    bundle: &ArticleBundle,
    configured_theme: Option<&str>,
) -> Result<String, AppError> {
    let frontmatter_theme = bundle
        .has_markdown()
        .then(|| std::fs::read_to_string(bundle.markdown_path()).ok())
        .flatten()
        .and_then(|markdown| parse_frontmatter(&markdown).theme);
    let configured_theme = configured_theme
        .map(str::trim)
        .filter(|theme| !theme.is_empty());
    let effective_theme = frontmatter_theme
        .as_deref()
        .or(configured_theme)
        .unwrap_or("default");
    // Never tell an agent `publishable: true` with a typo'd theme: rendering
    // would silently degrade it to default. Report the same failure the render
    // path now does, instead of echoing the invalid name as `effective_theme`.
    if !crate::theme::Theme::is_known_name(effective_theme) {
        return Err(AppError::InvalidThemeName(effective_theme.to_owned()));
    }
    let theme_json = frontmatter_theme
        .as_deref()
        .map(|theme| format!("\"{}\"", escape_json(theme)))
        .unwrap_or_else(|| "null".to_owned());
    let theme_source = if frontmatter_theme.is_some() {
        "article_frontmatter"
    } else if configured_theme.is_some() {
        "wechat_config"
    } else {
        "default"
    };
    // 和文本报告共用同一份判断，避免「JSON 说 render、文本什么都不说」。
    let next = bundle.next_step(root);
    Ok(format!(
        "{{\"command\":\"check\",\"schema_version\":\"check/v1\",\"article_path\":\"{}\",\"html_path\":\"{}\",\"draft_json_path\":\"{}\",\"media_id_path\":\"{}\",\"has_markdown\":{},\"has_html\":{},\"has_draft_json\":{},\"has_media_id\":{},\"publishable\":{},\"theme\":{},\"effective_theme\":\"{}\",\"theme_source\":\"{}\",\"next_command\":\"{}\",\"next_step\":\"{}\"}}",
        escape_json(&crate::human_path::display_path(
            root,
            bundle.markdown_path()
        )),
        escape_json(&crate::human_path::display_path(root, bundle.html_path())),
        escape_json(&crate::human_path::display_path(
            root,
            bundle.draft_json_path()
        )),
        escape_json(&crate::human_path::display_path(
            root,
            bundle.media_id_path()
        )),
        bundle.has_markdown(),
        bundle.has_html(),
        bundle.has_draft_json(),
        bundle.has_media_id(),
        bundle.publishable(),
        theme_json,
        escape_json(effective_theme),
        theme_source,
        escape_json(&next.command),
        escape_json(next.step)
    ))
}

/// 与 `check` / `status` / `preview` 共用同一套工作区相对路径：
/// 同一个文件在工具的两条命令里印两种写法，人就没法判断是不是同一个文件。
pub(crate) fn preflight_text(root: &Path, report: &PreflightReport) -> String {
    let mut output = format!(
        "preflight {}\n  article: {}\n  html: {}\n  draft_json: {}\n  media_id: {}",
        if report.passed { "passed" } else { "failed" },
        crate::human_path::display_path(root, &report.article_path),
        crate::human_path::display_path(root, &report.html_path),
        crate::human_path::display_path(root, &report.draft_json_path),
        crate::human_path::display_path(root, &report.media_id_path)
    );
    output.push_str("\n  checks:");
    for check in &report.checks {
        output.push_str(&format!(
            "\n    - {} [{}]: {}",
            check.id, check.status, check.message
        ));
    }
    output.push_str(&format!(
        "\n  next: {}\n  next_step: {}",
        report.next_command, report.next_step
    ));
    output
}

pub(crate) fn preflight_json(root: &Path, report: &PreflightReport) -> String {
    let checks = report
        .checks
        .iter()
        .map(|check| {
            format!(
                "{{\"id\":\"{}\",\"status\":\"{}\",\"message\":\"{}\"}}",
                escape_json(check.id),
                escape_json(check.status),
                escape_json(&check.message)
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    format!(
        "{{\"command\":\"preflight\",\"schema_version\":\"preflight/v1\",\"article_path\":\"{}\",\"html_path\":\"{}\",\"draft_json_path\":\"{}\",\"media_id_path\":\"{}\",\"passed\":{},\"checks\":[{}],\"next_command\":\"{}\",\"next_step\":\"{}\"}}",
        escape_json(&crate::human_path::display_path(root, &report.article_path)),
        escape_json(&crate::human_path::display_path(root, &report.html_path)),
        escape_json(&crate::human_path::display_path(
            root,
            &report.draft_json_path
        )),
        escape_json(&crate::human_path::display_path(
            root,
            &report.media_id_path
        )),
        report.passed,
        checks,
        escape_json(&report.next_command),
        escape_json(report.next_step)
    )
}

pub(crate) fn push_json(
    article_path: &Path,
    media_id: &str,
    stage: &str,
    next_step: &str,
) -> String {
    format!(
        "{{\"command\":\"push\",\"schema_version\":\"push/v1\",\"article_path\":\"{}\",\"media_id\":\"{}\",\"stage\":\"{}\",\"next_step\":\"{}\"}}",
        escape_json(&article_path.display().to_string()),
        escape_json(media_id),
        escape_json(stage),
        escape_json(next_step)
    )
}

pub(crate) struct PushJsonMeta<'a> {
    pub media_id: &'a str,
    pub stage: &'a str,
    pub next_step: &'a str,
}

impl<'a> From<&'a PushOutput> for PushJsonMeta<'a> {
    fn from(output: &'a PushOutput) -> Self {
        let next_step = output
            .message
            .lines()
            .last()
            .unwrap_or_default()
            .trim()
            .strip_prefix("next: ")
            .unwrap_or("check in WeChat backend, then publish manually");
        Self {
            media_id: &output.media_id,
            stage: output.stage,
            next_step,
        }
    }
}

pub(crate) fn draft_from_inbox_json(
    input_path: &Path,
    draft_path: &Path,
    html_path: Option<&Path>,
    action: &str,
    next_command: &str,
    push: Option<PushJsonMeta<'_>>,
) -> String {
    let html = html_path
        .map(|path| format!("\"{}\"", escape_json(&path.display().to_string())))
        .unwrap_or_else(|| "null".to_owned());
    let push_fields = push.map_or_else(String::new, |push| {
        format!(
            ",\"pushed\":true,\"media_id\":\"{}\",\"stage\":\"{}\",\"next_step\":\"{}\"",
            escape_json(push.media_id),
            escape_json(push.stage),
            escape_json(push.next_step)
        )
    });
    format!(
        "{{\"command\":\"draft-from-inbox\",\"schema_version\":\"draft-from-inbox/v1\",\"input_path\":\"{}\",\"draft_path\":\"{}\",\"html_path\":{},\"action\":\"{}\",\"next_command\":\"{}\"{}}}",
        escape_json(&input_path.display().to_string()),
        escape_json(&draft_path.display().to_string()),
        html,
        escape_json(action),
        escape_json(next_command),
        push_fields
    )
}

pub(crate) fn intake_draft_preview_json(
    command_name: &str,
    inbox_path: &Path,
    draft_path: &Path,
    html_path: Option<&Path>,
    action: &str,
    next_command: &str,
    push: Option<PushJsonMeta<'_>>,
) -> String {
    let html = html_path
        .map(|path| format!("\"{}\"", escape_json(&path.display().to_string())))
        .unwrap_or_else(|| "null".to_owned());
    let push_fields = push.map_or_else(String::new, |push| {
        format!(
            ",\"pushed\":true,\"media_id\":\"{}\",\"stage\":\"{}\",\"next_step\":\"{}\"",
            escape_json(push.media_id),
            escape_json(push.stage),
            escape_json(push.next_step)
        )
    });
    format!(
        "{{\"command\":\"{}\",\"schema_version\":\"{}/v1\",\"inbox_path\":\"{}\",\"draft_path\":\"{}\",\"html_path\":{},\"action\":\"{}\",\"next_command\":\"{}\"{}}}",
        escape_json(command_name),
        command_name,
        escape_json(&inbox_path.display().to_string()),
        escape_json(&draft_path.display().to_string()),
        html,
        escape_json(action),
        escape_json(next_command),
        push_fields
    )
}

#[cfg(test)]
mod tests {
    use crate::bundle::ArticleBundle;
    use crate::preflight::{PreflightCheck, PreflightReport};
    use crate::test_helpers::{create_file, temp_root};
    use std::path::PathBuf;

    #[test]
    fn preflight_json_reports_checks_and_next_step() {
        let report = PreflightReport {
            article_path: PathBuf::from("Articles/drafts/demo.md"),
            html_path: PathBuf::from("Articles/drafts/demo.html"),
            draft_json_path: PathBuf::from("Articles/drafts/demo.draft.json"),
            media_id_path: PathBuf::from("Articles/drafts/demo.media_id"),
            passed: true,
            checks: vec![
                PreflightCheck {
                    id: "html",
                    status: "pass",
                    message: "rendered HTML exists".to_owned(),
                },
                PreflightCheck {
                    id: "media_id",
                    status: "warn",
                    message: "not pushed yet".to_owned(),
                },
            ],
            next_command: "moonpub push Articles/drafts/demo.md --render".to_owned(),
            next_step: "review local preview, then explicitly push to WeChat draft when ready",
        };

        let output = super::preflight_json(std::path::Path::new("."), &report);

        assert!(output.contains(r#""command":"preflight""#), "{output}");
        assert!(
            output.contains(r#""schema_version":"preflight/v1""#),
            "{output}"
        );
        assert!(output.contains(r#""passed":true"#), "{output}");
        assert!(
            output.contains(r#""checks":[{"id":"html","status":"pass""#),
            "{output}"
        );
        assert!(
            output.contains(r#""next_command":"moonpub push Articles/drafts/demo.md --render""#),
            "{output}"
        );
    }

    #[test]
    fn draft_from_inbox_json_builder_includes_paths_and_next_command() {
        let input = std::path::Path::new("Inbox/Feishu/demo.md");
        let draft = std::path::Path::new("Articles/drafts/demo.md");
        let html = std::path::Path::new("Articles/drafts/demo.html");

        let output = super::draft_from_inbox_json(
            input,
            draft,
            Some(html),
            "created",
            "moonpub push Articles/drafts/demo.md --render",
            None,
        );

        assert!(
            output.contains(r#""command":"draft-from-inbox""#),
            "{output}"
        );
        assert!(
            output.contains(r#""schema_version":"draft-from-inbox/v1""#),
            "{output}"
        );
        assert!(
            output.contains(r#""input_path":"Inbox/Feishu/demo.md""#),
            "{output}"
        );
        assert!(
            output.contains(r#""draft_path":"Articles/drafts/demo.md""#),
            "{output}"
        );
        assert!(
            output.contains(r#""html_path":"Articles/drafts/demo.html""#),
            "{output}"
        );
        assert!(output.contains(r#""action":"created""#), "{output}");
        assert!(
            output.contains(r#""next_command":"moonpub push Articles/drafts/demo.md --render""#),
            "{output}"
        );
    }

    #[test]
    fn intake_draft_preview_json_builder_includes_paths_and_next_command() {
        let inbox = std::path::Path::new("Inbox/Feishu/demo.md");
        let draft = std::path::Path::new("Articles/drafts/demo.md");
        let html = std::path::Path::new("Articles/drafts/demo.html");

        let output = super::intake_draft_preview_json(
            "intake-feishu",
            inbox,
            draft,
            Some(html),
            "updated",
            "moonpub push Articles/drafts/demo.md --render",
            None,
        );

        assert!(output.contains(r#""command":"intake-feishu""#), "{output}");
        assert!(
            output.contains(r#""schema_version":"intake-feishu/v1""#),
            "{output}"
        );
        assert!(
            output.contains(r#""inbox_path":"Inbox/Feishu/demo.md""#),
            "{output}"
        );
        assert!(
            output.contains(r#""draft_path":"Articles/drafts/demo.md""#),
            "{output}"
        );
        assert!(
            output.contains(r#""html_path":"Articles/drafts/demo.html""#),
            "{output}"
        );
        assert!(output.contains(r#""action":"updated""#), "{output}");
        assert!(
            output.contains(r#""next_command":"moonpub push Articles/drafts/demo.md --render""#),
            "{output}"
        );
    }

    #[test]
    fn intake_draft_preview_json_builder_supports_photos_command_name() {
        let inbox = std::path::Path::new("Inbox/Photos/day1.md");
        let draft = std::path::Path::new("Articles/drafts/day1.md");

        let output = super::intake_draft_preview_json(
            "intake-photos",
            inbox,
            draft,
            None,
            "created",
            "moonpub push Articles/drafts/day1.md --render",
            None,
        );

        assert!(output.contains(r#""command":"intake-photos""#), "{output}");
        assert!(
            output.contains(r#""schema_version":"intake-photos/v1""#),
            "{output}"
        );
        assert!(
            output.contains(r#""inbox_path":"Inbox/Photos/day1.md""#),
            "{output}"
        );
    }

    /// 视频来源的 JSON 契约。`schema_version` 由 `command_name` 拼出，拼错一个
    /// 字符调用方的分支就永远命中不到——这条测试钉住拼写本身。
    #[test]
    fn intake_draft_preview_json_builder_supports_video_command_name() {
        let inbox = std::path::Path::new("Inbox/Video/BV1mNkBzrEKM.md");
        let draft = std::path::Path::new("Articles/drafts/BV1mNkBzrEKM.md");

        let output = super::intake_draft_preview_json(
            "intake-video",
            inbox,
            draft,
            None,
            "created",
            "moonpub push Articles/drafts/BV1mNkBzrEKM.md --render",
            None,
        );

        assert!(output.contains(r#""command":"intake-video""#), "{output}");
        assert!(
            output.contains(r#""schema_version":"intake-video/v1""#),
            "{output}"
        );
        assert!(
            output.contains(r#""inbox_path":"Inbox/Video/BV1mNkBzrEKM.md""#),
            "{output}"
        );
    }

    #[test]
    fn draft_from_inbox_json_builder_includes_push_metadata_when_present() {
        let input = std::path::Path::new("Inbox/Feishu/demo.md");
        let draft = std::path::Path::new("Articles/drafts/demo.md");

        let output = super::draft_from_inbox_json(
            input,
            draft,
            None,
            "updated",
            "moonpub push Articles/drafts/demo.md --render",
            Some(super::PushJsonMeta {
                media_id: "123",
                stage: "ready",
                next_step: "check in WeChat backend, then publish manually",
            }),
        );

        assert!(output.contains(r#""action":"updated""#), "{output}");
        assert!(output.contains(r#""pushed":true"#), "{output}");
        assert!(output.contains(r#""media_id":"123""#), "{output}");
        assert!(output.contains(r#""stage":"ready""#), "{output}");
        assert!(
            output.contains(r#""next_step":"check in WeChat backend, then publish manually""#),
            "{output}"
        );
    }

    #[test]
    fn check_json_rejects_unknown_theme_instead_of_reporting_publishable()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("protocol-check-bad-theme")?;
        let article = root.join("Articles/drafts/demo.md");
        create_file(&article, "---\ntitle: Demo\n---\n正文\n")?;
        let bundle = ArticleBundle::from_markdown(&article)?;

        let err = super::check_json(&root, &bundle, Some("blu-print"))
            .expect_err("check must not report publishable with a typo'd theme");
        assert!(
            matches!(&err, crate::error::AppError::InvalidThemeName(name) if name == "blu-print"),
            "unexpected error: {err}"
        );
        Ok(())
    }

    #[test]
    fn check_json_reports_bundle_paths_and_next_step() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("protocol-check-json")?;
        let article = root.join("Articles/drafts/demo.md");
        create_file(&article, "---\ntitle: Demo\ntheme: geek-black\n---\n正文\n")?;
        create_file(&root.join("Articles/drafts/demo.html"), "<p>正文</p>")?;

        let bundle = ArticleBundle::from_markdown(&article)?;
        let output = super::check_json(&root, &bundle, Some("blueprint"))?;

        assert!(output.contains(r#""command":"check""#), "{output}");
        assert!(
            output.contains(r#""schema_version":"check/v1""#),
            "{output}"
        );
        assert!(output.contains(r#""has_markdown":true"#), "{output}");
        assert!(output.contains(r#""has_html":true"#), "{output}");
        assert!(output.contains(r#""has_draft_json":false"#), "{output}");
        assert!(output.contains(r#""theme":"geek-black""#), "{output}");
        assert!(
            output.contains(r#""effective_theme":"geek-black""#),
            "{output}"
        );
        assert!(
            output.contains(r#""theme_source":"article_frontmatter""#),
            "{output}"
        );
        assert!(
            output.contains(r#""next_command":"moonpub render "#),
            "{output}"
        );

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn check_json_reports_config_theme_when_article_theme_missing()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("protocol-check-json-config-theme")?;
        let article = root.join("Articles/drafts/demo.md");
        create_file(&article, "---\ntitle: Demo\n---\n正文\n")?;

        let bundle = ArticleBundle::from_markdown(&article)?;
        let output = super::check_json(&root, &bundle, Some("blueprint"))?;

        assert!(output.contains(r#""theme":null"#), "{output}");
        assert!(
            output.contains(r#""effective_theme":"blueprint""#),
            "{output}"
        );
        assert!(
            output.contains(r#""theme_source":"wechat_config""#),
            "{output}"
        );

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn check_json_reports_default_theme_when_no_theme_is_set()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("protocol-check-json-default-theme")?;
        let article = root.join("Articles/drafts/demo.md");
        create_file(&article, "---\ntitle: Demo\n---\n正文\n")?;

        let bundle = ArticleBundle::from_markdown(&article)?;
        let output = super::check_json(&root, &bundle, None)?;

        assert!(output.contains(r#""theme":null"#), "{output}");
        assert!(
            output.contains(r#""effective_theme":"default""#),
            "{output}"
        );
        assert!(output.contains(r#""theme_source":"default""#), "{output}");

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn push_json_declares_its_schema_version() {
        let output = super::push_json(
            std::path::Path::new("Articles/drafts/demo.md"),
            "MEDIA123",
            "ready",
            "check in WeChat backend, then publish manually",
        );

        assert!(output.contains(r#""command":"push""#), "{output}");
        assert!(output.contains(r#""schema_version":"push/v1""#), "{output}");
        assert!(output.contains(r#""media_id":"MEDIA123""#), "{output}");
    }
}
