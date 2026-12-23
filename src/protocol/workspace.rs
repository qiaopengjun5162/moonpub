use super::schema::{SchemaId, version};
use super::{escape_json, optional_json_string};
use crate::status::{StatusFileEntry, StatusStageReport};

/// 一个文件条目的 JSON。`status` 与 `workspace` 共用同一份，禁止各写一遍——
/// 两处各写一遍的结果是加字段时必然漏一处，两个命令对同一个工作区给出不同字段集。
fn file_json(file: &StatusFileEntry) -> String {
    format!(
        "{{\"file\":\"{}\",\"slug\":\"{}\",\"latest_status\":{},\"latest_detail\":{},\"media_id\":{}}}",
        escape_json(&file.file),
        escape_json(&file.slug),
        optional_json_string(file.latest_status.as_deref()),
        optional_json_string(file.latest_detail.as_deref()),
        optional_json_string(file.media_id.as_deref())
    )
}

fn stage_json(stage: &StatusStageReport) -> String {
    let files_json = stage
        .files
        .iter()
        .map(file_json)
        .collect::<Vec<_>>()
        .join(",");
    format!(
        "{{\"stage\":\"{}\",\"count\":{},\"files\":[{}],\"skipped_dataless\":{}}}",
        escape_json(&stage.stage),
        stage.files.len(),
        files_json,
        stage.skipped_dataless
    )
}

pub(crate) fn status_json(stages: &[StatusStageReport]) -> String {
    let (next_command, next_step) = super::next::compute(stages).into_pair();
    let skipped_dataless: usize = stages.iter().map(|stage| stage.skipped_dataless).sum();

    let stages_json = stages.iter().map(stage_json).collect::<Vec<_>>().join(",");
    format!(
        "{{\"command\":\"status\",\"schema_version\":\"{}\",\"stages\":[{}],\"next_command\":\"{}\",\"next_step\":\"{}\",\"skipped_dataless\":{}}}",
        version(SchemaId::Status),
        stages_json,
        escape_json(&next_command),
        escape_json(next_step),
        skipped_dataless
    )
}

pub(crate) fn workspace_json(stages: &[StatusStageReport]) -> String {
    let (next_command, next_step) = super::next::compute(stages).into_pair();
    let total_articles = stages.iter().map(|stage| stage.files.len()).sum::<usize>();
    let skipped_dataless: usize = stages.iter().map(|stage| stage.skipped_dataless).sum();
    let stage_counts = stages
        .iter()
        .map(|stage| format!("\"{}\":{}", escape_json(&stage.stage), stage.files.len()))
        .collect::<Vec<_>>()
        .join(",");
    let has_drafts = stages
        .iter()
        .find(|stage| stage.stage == "drafts")
        .is_some_and(|stage| !stage.files.is_empty());
    let has_ready = stages
        .iter()
        .find(|stage| stage.stage == "ready")
        .is_some_and(|stage| !stage.files.is_empty());
    let entry_path = if total_articles == 0 || has_drafts {
        "existing-markdown"
    } else if has_ready {
        "wechat-review"
    } else {
        "published-library"
    };
    let entry_label = match entry_path {
        "existing-markdown" => "existing Markdown article -> local preview -> WeChat draft",
        "wechat-review" => "review ready drafts -> WeChat backend preview-send -> manual publish",
        _ => "published library -> inspect previous bundles or start the next article",
    };
    let stages_json = stages.iter().map(stage_json).collect::<Vec<_>>().join(",");
    let capabilities = super::capabilities::workspace_view();
    let capabilities_json = capabilities
        .iter()
        .map(|capability| {
            format!(
                "{{\"id\":\"{}\",\"kind\":\"{}\",\"requires_network\":{},\"requires_browser\":{},\"next_step\":\"{}\"}}",
                escape_json(capability.id),
                escape_json(capability.kind),
                capability.requires_network,
                capability.requires_browser,
                escape_json(capability.next_step)
            )
        })
        .collect::<Vec<_>>()
        .join(",");

    format!(
        "{{\"command\":\"workspace\",\"schema_version\":\"{}\",\"workspace_kind\":\"local-publishing-core\",\"entry_path\":\"{}\",\"entry_path_label\":\"{}\",\"total_articles\":{},\"stage_counts\":{{{}}},\"stages\":[{}],\"capabilities\":[{}],\"next_command\":\"{}\",\"next_step\":\"{}\",\"skipped_dataless\":{}}}",
        version(SchemaId::Workspace),
        escape_json(entry_path),
        escape_json(entry_label),
        total_articles,
        stage_counts,
        stages_json,
        capabilities_json,
        escape_json(&next_command),
        escape_json(next_step),
        skipped_dataless
    )
}

pub(crate) fn workspace_text(stages: &[StatusStageReport]) -> String {
    let (next_command, next_step) = super::next::compute(stages).into_pair();
    let total_articles = stages.iter().map(|stage| stage.files.len()).sum::<usize>();
    let skipped_dataless: usize = stages.iter().map(|stage| stage.skipped_dataless).sum();
    let has_drafts = stages
        .iter()
        .find(|stage| stage.stage == "drafts")
        .is_some_and(|stage| !stage.files.is_empty());
    let has_ready = stages
        .iter()
        .find(|stage| stage.stage == "ready")
        .is_some_and(|stage| !stage.files.is_empty());
    let entry_label = if total_articles == 0 || has_drafts {
        "existing Markdown article -> local preview -> WeChat draft"
    } else if has_ready {
        "review ready drafts -> WeChat backend preview-send -> manual publish"
    } else {
        "published library -> inspect previous bundles or start the next article"
    };
    let mut output = String::new();
    output.push_str("workspace\n");
    output.push_str("  kind: local-publishing-core\n");
    output.push_str(&format!("  entry: {entry_label}\n"));
    output.push_str(&format!("  total_articles: {total_articles}\n"));
    for stage in stages {
        output.push_str(&format!("  {}: {}\n", stage.stage, stage.files.len()));
    }
    if skipped_dataless > 0 {
        output.push_str(&format!("  skipped_dataless: {skipped_dataless}\n"));
    }
    output.push_str(&format!("  next: {next_command}\n"));
    output.push_str(&format!("  step: {next_step}"));
    output
}

#[cfg(test)]
mod tests {
    use crate::status::{StatusFileEntry, StatusStageReport};

    #[test]
    fn status_json_includes_stage_counts_and_latest_status() {
        let output = super::status_json(&[
            StatusStageReport {
                stage: "drafts".to_owned(),
                files: vec![StatusFileEntry {
                    file: "demo.md".to_owned(),
                    slug: "demo".to_owned(),
                    latest_status: Some("ready".to_owned()),
                    latest_detail: Some("confirmed".to_owned()),
                    // 已渲染的草稿：下一步才是 check（未渲染时该推 render）。
                    has_html: true,
                    media_id: None,
                }],
                skipped_dataless: 0,
            },
            StatusStageReport {
                stage: "ready".to_owned(),
                files: Vec::new(),
                skipped_dataless: 0,
            },
        ]);

        assert!(output.contains(r#""command":"status""#), "{output}");
        assert!(
            output.contains(r#""schema_version":"status/v1""#),
            "{output}"
        );
        assert!(output.contains(r#""stage":"drafts""#), "{output}");
        assert!(output.contains(r#""count":1"#), "{output}");
        assert!(output.contains(r#""file":"demo.md""#), "{output}");
        assert!(output.contains(r#""latest_status":"ready""#), "{output}");
        assert!(
            output.contains(r#""latest_detail":"confirmed""#),
            "{output}"
        );
        assert!(
            output.contains(r#""next_command":"moonpub check Articles/drafts/demo.md""#),
            "{output}"
        );
        assert!(
            output.contains(
                r#""next_step":"inspect the first draft article and continue preview or push""#
            ),
            "{output}"
        );
        assert!(output.contains(r#""stage":"ready""#), "{output}");
        assert!(output.contains(r#""count":0"#), "{output}");
    }

    #[test]
    fn workspace_json_includes_entry_path_and_capabilities() {
        let output = super::workspace_json(&[
            StatusStageReport {
                stage: "drafts".to_owned(),
                files: vec![StatusFileEntry {
                    file: "demo.md".to_owned(),
                    slug: "demo".to_owned(),
                    latest_status: Some("ready".to_owned()),
                    latest_detail: Some("confirmed".to_owned()),
                    // 已渲染的草稿：下一步才是 check（未渲染时该推 render）。
                    has_html: true,
                    media_id: None,
                }],
                skipped_dataless: 0,
            },
            StatusStageReport {
                stage: "ready".to_owned(),
                files: Vec::new(),
                skipped_dataless: 0,
            },
            StatusStageReport {
                stage: "published".to_owned(),
                files: Vec::new(),
                skipped_dataless: 0,
            },
        ]);

        assert!(output.contains(r#""command":"workspace""#), "{output}");
        assert!(
            output.contains(r#""schema_version":"workspace/v1""#),
            "{output}"
        );
        assert!(
            output.contains(r#""workspace_kind":"local-publishing-core""#),
            "{output}"
        );
        assert!(
            output.contains(r#""entry_path":"existing-markdown""#),
            "{output}"
        );
        assert!(
            output.contains(
                r#""entry_path_label":"existing Markdown article -> local preview -> WeChat draft""#
            ),
            "{output}"
        );
        assert!(output.contains(r#""total_articles":1"#), "{output}");
        assert!(
            output.contains(r#""stage_counts":{"drafts":1,"ready":0,"published":0}"#),
            "{output}"
        );
        assert!(output.contains(r#""id":"wechat-draft""#), "{output}");
        assert!(
            output.contains(r#""next_command":"moonpub check Articles/drafts/demo.md""#),
            "{output}"
        );
    }

    #[test]
    fn status_and_workspace_json_expose_skipped_dataless() {
        let stages = vec![
            StatusStageReport {
                stage: "drafts".to_owned(),
                files: Vec::new(),
                skipped_dataless: 2,
            },
            StatusStageReport {
                stage: "ready".to_owned(),
                files: Vec::new(),
                skipped_dataless: 0,
            },
            StatusStageReport {
                stage: "published".to_owned(),
                files: Vec::new(),
                skipped_dataless: 1,
            },
        ];

        let status = super::status_json(&stages);
        assert!(status.contains(r#""stage":"drafts""#), "{status}");
        assert!(status.contains(r#""skipped_dataless":2"#), "{status}");
        assert!(status.contains(r#""skipped_dataless":1"#), "{status}");
        assert!(
            status.trim_end().ends_with(r#""skipped_dataless":3}"#),
            "顶层的 skipped_dataless 应在既有字段之后：{status}"
        );

        let workspace = super::workspace_json(&stages);
        assert!(workspace.contains(r#""skipped_dataless":2"#), "{workspace}");
        assert!(
            workspace.trim_end().ends_with(r#""skipped_dataless":3}"#),
            "{workspace}"
        );

        let text = super::workspace_text(&stages);
        assert!(text.contains("  skipped_dataless: 3\n"), "{text}");

        // 全部为 0 时：JSON 仍带字段，文本不多打印一行。
        let zero = vec![StatusStageReport {
            stage: "drafts".to_owned(),
            files: Vec::new(),
            skipped_dataless: 0,
        }];
        assert!(super::status_json(&zero).contains(r#""skipped_dataless":0"#));
        assert!(super::workspace_json(&zero).contains(r#""skipped_dataless":0"#));
        let text = super::workspace_text(&zero);
        assert!(!text.contains("skipped_dataless"), "{text}");
    }
}
