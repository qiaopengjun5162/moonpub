//! `extract` 的产物落盘：metadata.json、manifest.json、README.md、人工报告与文案风险扫描。

use std::fs;
use std::path::Path;

use serde::Serialize;

use crate::copy_risk;
use crate::error::AppError;

use super::media::SubtitleLangs;
use super::transcript::Transcript;

pub(crate) const SCHEMA_VERSION: &str = "extract/v1";

#[derive(Debug, Clone, Serialize)]
pub(crate) struct MetadataFile {
    pub input: String,
    pub kind: String,
    pub platform: String,
    pub title: String,
    pub author: Option<String>,
    pub description: Option<String>,
    pub duration_secs: Option<f64>,
    pub source_url: Option<String>,
    pub extractor: Option<String>,
    pub video_id: Option<String>,
    pub tags: Vec<String>,
    pub upload_date: Option<String>,
    pub thumbnail: Option<String>,
    pub subtitle_langs: SubtitleLangs,
    pub extracted_at: String,
}

#[derive(Debug, Clone, Default, Serialize)]
pub(crate) struct Assets {
    pub cover: Option<String>,
    pub video: Option<String>,
    pub audio: Option<String>,
    pub images: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct TranscriptSummary {
    pub path: &'static str,
    pub source: String,
    pub lang: Option<String>,
    pub lines: usize,
    pub chars: usize,
    pub timestamped: bool,
}

#[derive(Debug, Clone, Default, Serialize)]
pub(crate) struct AiSummary {
    pub enabled: bool,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub summary: bool,
    pub hooks_requested: usize,
    pub script: bool,
    pub translate: Option<String>,
    pub ocr: bool,
    pub files: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct RiskHit {
    pub rule_id: &'static str,
    pub level: &'static str,
    pub word: String,
    pub origin: String,
}

#[derive(Debug, Clone, Default, Serialize)]
pub(crate) struct CopyRiskBlock {
    pub hits: Vec<RiskHit>,
    pub summary: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub(crate) struct ContactSheetSummary {
    pub path: &'static str,
    pub index_path: &'static str,
    pub frames: usize,
    pub columns: usize,
    pub rows: usize,
    pub interval_secs: f64,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct Manifest {
    pub command: &'static str,
    pub schema_version: &'static str,
    pub input: String,
    pub kind: String,
    pub platform: String,
    pub title: String,
    pub author: Option<String>,
    pub source_url: Option<String>,
    pub duration_secs: Option<f64>,
    pub out_dir: String,
    pub metadata_path: &'static str,
    pub transcript: Option<TranscriptSummary>,
    pub assets: Assets,
    pub ai: AiSummary,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blueprint: Option<super::blueprint::BlueprintSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contact_sheet: Option<ContactSheetSummary>,
    pub copy_risk: CopyRiskBlock,
    pub warnings: Vec<String>,
    pub extracted_at: String,
    pub boundaries: Vec<&'static str>,
}

pub(crate) const BOUNDARIES: &[&str] = &[
    "only public or authorized content should be processed",
    "downloads are the platform's public streams; no watermark removal or access-control bypass is performed",
    "subtitle availability and media quality depend on the platform and yt-dlp support",
    "AI outputs are grounded drafts for reference, not legal advice; high-risk ad-law words are reported as warnings",
];

pub(crate) fn transcript_summary(transcript: &Transcript) -> TranscriptSummary {
    TranscriptSummary {
        path: "transcript.md",
        source: transcript.source.clone(),
        lang: transcript.lang.clone(),
        lines: transcript.cues.len(),
        chars: transcript.char_count(),
        timestamped: transcript.has_timestamps(),
    }
}

pub(crate) fn asset_ref(out_dir: &Path, path: &Path) -> String {
    path.strip_prefix(out_dir)
        .map(|relative| relative.display().to_string())
        .unwrap_or_else(|_| path.display().to_string())
}

pub(crate) fn write_text(path: &Path, content: &str) -> Result<(), AppError> {
    fs::write(path, content).map_err(|source| AppError::Io {
        path: path.to_path_buf(),
        source,
    })
}

pub(crate) fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<(), AppError> {
    let text = serde_json::to_string_pretty(value).map_err(|error| AppError::ExtractFailed {
        message: format!("序列化 JSON 失败：{error}"),
        hint: "这是内部错误；请保留输入与报错信息".to_owned(),
    })?;
    write_text(path, &(text + "\n"))
}

/// 扫描 AI 生成文件（以及可选的 OCR 文本）里的广告法高危词；只提示，不改写、不拦截。
pub(crate) fn scan_generated(files: &[(&str, &str)]) -> CopyRiskBlock {
    let mut hits = Vec::new();
    let mut summaries = Vec::new();
    for (name, text) in files {
        let report = copy_risk::scan_plain(text, name);
        if report.is_clean() {
            continue;
        }
        summaries.push(format!("{name}: {}", report.summary()));
        for hit in &report.hits {
            hits.push(RiskHit {
                rule_id: hit.rule_id,
                level: hit.level.label(),
                word: hit.word.clone(),
                origin: hit.origin.clone(),
            });
        }
    }
    CopyRiskBlock {
        hits,
        summary: if summaries.is_empty() {
            "未命中广告法高危词表".to_owned()
        } else {
            summaries.join("；")
        },
    }
}

pub(crate) fn render_readme(manifest: &Manifest) -> String {
    let mut out = String::new();
    out.push_str(&format!("# {}\n\n", manifest.title));
    out.push_str("> 由 `moonpub extract` 在本地生成的拆解包。\n\n");
    out.push_str("## 概览\n\n");
    out.push_str(&format!("- 输入：`{}`\n", manifest.input));
    out.push_str(&format!("- 平台：{}\n", manifest.platform));
    if let Some(author) = &manifest.author {
        out.push_str(&format!("- 作者：{author}\n"));
    }
    if let Some(duration) = manifest.duration_secs {
        out.push_str(&format!("- 时长：{duration:.1} 秒\n"));
    }
    if let Some(link) = &manifest.source_url {
        out.push_str(&format!("- 来源链接：{link}\n"));
    }
    out.push_str(&format!("- 生成日期：{}\n\n", manifest.extracted_at));

    out.push_str("## 产物\n\n");
    out.push_str("- `metadata.json`：规范化元数据\n");
    out.push_str("- `manifest.json`：机器可读索引（extract/v1）\n");
    if let Some(transcript) = &manifest.transcript {
        out.push_str(&format!(
            "- `transcript.md`：文稿（{} 行 / {} 字，来源 `{}`）\n",
            transcript.lines, transcript.chars, transcript.source
        ));
    }
    for (label, value) in [
        ("封面", &manifest.assets.cover),
        ("视频", &manifest.assets.video),
        ("音频", &manifest.assets.audio),
    ] {
        if let Some(value) = value {
            out.push_str(&format!("- {label}：`{value}`\n"));
        }
    }
    for image in &manifest.assets.images {
        out.push_str(&format!("- 图片：`{image}`\n"));
    }
    for file in &manifest.ai.files {
        out.push_str(&format!("- AI 产物：`{file}`\n"));
    }
    if let Some(blueprint) = &manifest.blueprint {
        out.push_str(&format!(
            "- 做同款结构蓝图：`blueprint.json` / `blueprint.md`（`{}`，{} 个节拍槽位，{} 项未恢复信息；离线规则生成，不调用 AI，`new_text` 留空待填）\n",
            blueprint.schema_version, blueprint.beats, blueprint.not_recovered_count
        ));
    }
    if let Some(sheet) = &manifest.contact_sheet {
        out.push_str(&format!(
            "- 关键帧抽样拼图：`{}`（{}×{} 共 {} 帧，约每 {:.2} 秒 1 帧，时间点见 `{}`；仅辅助人工核对画面分镜，不去水印、不绕访问控制）\n",
            sheet.path,
            sheet.columns,
            sheet.rows,
            sheet.frames,
            sheet.interval_secs,
            sheet.index_path
        ));
    }
    out.push('\n');

    if !manifest.ai.files.is_empty() {
        out.push_str("## AI 产物说明\n\n");
        out.push_str(&format!(
            "使用模型：`{}` / `{}`。所有 AI 文本只依据文稿生成，适合作为拆解与改写草稿；\n",
            manifest.ai.provider.as_deref().unwrap_or("unknown"),
            manifest.ai.model.as_deref().unwrap_or("unknown")
        ));
        out.push_str("发布前请人工核对事实、数字与引用，并按平台要求声明 AI 生成内容。\n");
        if !manifest.copy_risk.hits.is_empty() {
            out.push_str("\n广告法高危词提示（只提示，不是法律意见）：\n\n");
            out.push_str(&format!("- {}\n", manifest.copy_risk.summary));
        }
        out.push('\n');
    }

    out.push_str("## 边界\n\n");
    for boundary in &manifest.boundaries {
        out.push_str(&format!("- {boundary}\n"));
    }
    if !manifest.warnings.is_empty() {
        out.push_str("\n## 警告\n\n");
        for warning in &manifest.warnings {
            out.push_str(&format!("- {warning}\n"));
        }
    }
    out
}

pub(crate) fn render_report(manifest: &Manifest) -> String {
    let mut out = String::from("extracted\n");
    out.push_str(&format!("  title: {}\n", manifest.title));
    out.push_str(&format!("  platform: {}\n", manifest.platform));
    out.push_str(&format!("  out: {}\n", manifest.out_dir));
    if let Some(transcript) = &manifest.transcript {
        out.push_str(&format!(
            "  transcript: {} lines / {} chars ({}{}) -> transcript.md\n",
            transcript.lines,
            transcript.chars,
            transcript.source,
            transcript
                .lang
                .as_deref()
                .map(|lang| format!(", {lang}"))
                .unwrap_or_default()
        ));
    } else {
        out.push_str("  transcript: none\n");
    }
    let mut assets = Vec::new();
    if let Some(cover) = &manifest.assets.cover {
        assets.push(format!("cover={cover}"));
    }
    if let Some(video) = &manifest.assets.video {
        assets.push(format!("video={video}"));
    }
    if let Some(audio) = &manifest.assets.audio {
        assets.push(format!("audio={audio}"));
    }
    if !manifest.assets.images.is_empty() {
        assets.push(format!("images={}", manifest.assets.images.len()));
    }
    if !assets.is_empty() {
        out.push_str(&format!("  assets: {}\n", assets.join(" ")));
    }
    if !manifest.ai.files.is_empty() {
        out.push_str(&format!("  ai: {}\n", manifest.ai.files.join(" ")));
    }
    if let Some(blueprint) = &manifest.blueprint {
        out.push_str(&format!(
            "  blueprint: {} beats ({} not-recovered notes) -> blueprint.json / blueprint.md\n",
            blueprint.beats, blueprint.not_recovered_count
        ));
    }
    if let Some(sheet) = &manifest.contact_sheet {
        out.push_str(&format!(
            "  contact_sheet: {} frames ({}x{}) -> {} / {}\n",
            sheet.frames, sheet.columns, sheet.rows, sheet.path, sheet.index_path
        ));
    }
    if !manifest.copy_risk.hits.is_empty() {
        out.push_str(&format!("  copy_risk: {}\n", manifest.copy_risk.summary));
    }
    if !manifest.warnings.is_empty() {
        out.push_str(&format!("  warnings: {}\n", manifest.warnings.len()));
        for warning in &manifest.warnings {
            out.push_str(&format!("    - {warning}\n"));
        }
    }
    out.push_str(&format!("  manifest: {}/manifest.json", manifest.out_dir));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extract::transcript::{Cue, Transcript};

    fn sample_manifest() -> Manifest {
        Manifest {
            command: "extract",
            schema_version: SCHEMA_VERSION,
            input: "https://v.douyin.com/abc".to_owned(),
            kind: "url".to_owned(),
            platform: "douyin".to_owned(),
            title: "测试标题".to_owned(),
            author: Some("作者".to_owned()),
            source_url: Some("https://v.douyin.com/abc".to_owned()),
            duration_secs: Some(12.0),
            out_dir: "output/extract/test".to_owned(),
            metadata_path: "metadata.json",
            transcript: Some(transcript_summary(&Transcript {
                cues: vec![Cue {
                    secs: Some(1.0),
                    end_secs: None,
                    text: "带你了解最好的方法".to_owned(),
                }],
                source: "platform-subtitle".to_owned(),
                lang: Some("zh".to_owned()),
            })),
            assets: Assets {
                cover: Some("cover.jpg".to_owned()),
                ..Assets::default()
            },
            ai: AiSummary {
                enabled: true,
                provider: Some("deepseek".to_owned()),
                model: Some("deepseek-chat".to_owned()),
                summary: true,
                hooks_requested: 5,
                script: true,
                files: vec!["summary.md".to_owned()],
                ..AiSummary::default()
            },
            blueprint: None,
            contact_sheet: None,
            copy_risk: scan_generated(&[("summary.md", "这是最好的方法")]),
            warnings: vec!["示例警告".to_owned()],
            extracted_at: "2026-12-25".to_owned(),
            boundaries: BOUNDARIES.to_vec(),
        }
    }

    #[test]
    fn report_lists_outputs_and_warnings() {
        let report = render_report(&sample_manifest());
        assert!(report.contains("title: 测试标题"));
        assert!(report.contains("transcript: 1 lines"));
        assert!(report.contains("assets: cover=cover.jpg"));
        assert!(report.contains("示例警告"));
        assert!(report.contains("manifest.json"));
    }

    #[test]
    fn readme_mentions_boundaries_and_risk() {
        let readme = render_readme(&sample_manifest());
        assert!(readme.contains("不含去水印") || readme.contains("no watermark removal"));
        assert!(readme.contains("广告法高危词提示"));
        assert!(readme.contains("summary.md"));
    }

    #[test]
    fn scan_generated_reports_hits_per_file() {
        let block = scan_generated(&[("hooks.md", "最好的方法"), ("script.md", "普通内容")]);
        assert!(!block.hits.is_empty());
        assert!(block.summary.contains("hooks.md"));
        assert!(!block.summary.contains("script.md"));
    }
}
