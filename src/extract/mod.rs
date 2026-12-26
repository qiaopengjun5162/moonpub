//! `moonpub extract`：把公开链接或本地文件拆成可读的素材包。
//!
//! 借鉴 DouSnap 的「一条链接 → 元数据 / 文稿 / 媒体 / AI 拆解」工作流，但按 MoonPub
//! 的本地优先边界重写：默认不联网、不调用 AI；远端元数据/媒体只通过本机 `yt-dlp`
//! 取平台公开内容，本地 ASR 只在用户显式提供 whisper 模型时启动，AI 分析只在
//! `--ai` / `--summary` / `--hooks` / `--script` / `--translate` / `--ocr` 时调用已配置
//! 的 AI 通道。产物写到 `--out` 或 `output/extract/<slug>/`（默认被 `.gitignore` 忽略）。

mod ai;
mod blueprint;
mod cli;
mod media;
mod pack;
mod tools;
mod transcript;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::ai::AiProvider;
use crate::config::Config;
use crate::error::AppError;

use ai::AiSettings;
use media::{RemoteMeta, SubtitleLangs};
use pack::{AiSummary, Assets, CopyRiskBlock, Manifest, MetadataFile};
use transcript::Transcript;

pub(crate) use cli::parse_extract_command;

const DEFAULT_HOOKS: usize = 5;
const DEFAULT_OPENING_HOOKS: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaMode {
    None,
    Cover,
    Audio,
    Video,
    All,
}

impl MediaMode {
    pub(crate) fn parse(raw: &str) -> Result<Self, AppError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "none" => Ok(Self::None),
            "cover" => Ok(Self::Cover),
            "audio" => Ok(Self::Audio),
            "video" => Ok(Self::Video),
            "all" => Ok(Self::All),
            _ => Err(extract_error(
                &format!("未知的 --media 取值：{raw}"),
                "可选值：none | cover | audio | video | all",
            )),
        }
    }

    fn wants_cover(self) -> bool {
        matches!(self, Self::Cover | Self::All)
    }

    fn wants_audio(self) -> bool {
        matches!(self, Self::Audio | Self::All)
    }

    fn wants_video(self) -> bool {
        matches!(self, Self::Video | Self::All)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractCommand {
    pub input: String,
    pub out: Option<PathBuf>,
    pub platform: Option<String>,
    pub lang: Option<String>,
    pub media: MediaMode,
    pub ai: bool,
    pub summary: bool,
    pub hooks: Option<usize>,
    pub script: bool,
    pub translate: Option<String>,
    pub ocr: bool,
    pub blueprint: bool,
    pub check_blueprint: bool,
    pub strict: bool,
    pub export_cards: bool,
    pub export_brief: bool,
    pub declare_ai: bool,
    pub title: Option<String>,
    pub contact_sheet: bool,
    pub sheet_frames: Option<usize>,
    pub whisper_model: Option<PathBuf>,
    pub whisper_bin: Option<PathBuf>,
}

impl ExtractCommand {
    fn wants_summary(&self) -> bool {
        self.summary || self.ai
    }

    fn wants_script(&self) -> bool {
        self.script || self.ai
    }

    fn hook_count(&self) -> Option<usize> {
        if self.ai {
            Some(self.hooks.unwrap_or(DEFAULT_HOOKS))
        } else {
            self.hooks
        }
    }
}

#[derive(Debug, Clone, Default)]
pub(crate) struct SourceBrief {
    pub title: String,
    pub platform: String,
    pub author: Option<String>,
    pub duration_secs: Option<f64>,
    pub source_url: Option<String>,
    pub description: Option<String>,
}

struct ExtractState {
    out_dir: PathBuf,
    metadata: MetadataFile,
    transcript: Option<Transcript>,
    assets: Assets,
    ocr_images: Vec<PathBuf>,
    contact_sheet: Option<pack::ContactSheetSummary>,
    warnings: Vec<String>,
}

#[derive(Default)]
struct RemoteDownloads {
    cover: Option<PathBuf>,
    video: Option<PathBuf>,
    audio: Option<PathBuf>,
}

pub fn run_extract(cfg: &Config, command: &ExtractCommand, json: bool) -> Result<String, AppError> {
    if command.contact_sheet
        && (command.check_blueprint || command.export_cards || command.export_brief)
    {
        return Err(extract_error(
            "--contact-sheet 只能用于视频/媒体拆解，不能与 --check-blueprint / --export-cards / --export-brief 同用",
            "用法：moonpub extract <本地视频> --contact-sheet [--sheet-frames <n>]",
        ));
    }
    if command.export_cards && command.export_brief {
        return Err(extract_error(
            "--export-cards 与 --export-brief 不能同用",
            "用法：moonpub extract <blueprint.json> --export-cards ... 或 --export-brief ...",
        ));
    }
    if command.sheet_frames.is_some() && !command.contact_sheet {
        return Err(extract_error(
            "--sheet-frames 只能与 --contact-sheet 搭配使用",
            "用法：moonpub extract <本地视频> --contact-sheet [--sheet-frames <n>]",
        ));
    }
    if command.check_blueprint {
        return check_blueprint_command(command, json);
    }
    if command.export_cards {
        return export_cards_command(command, json);
    }
    if command.declare_ai {
        return Err(extract_error(
            "--declare-ai 只能与 --export-cards 搭配使用",
            "用法：moonpub extract <blueprint.json> --export-cards [--declare-ai]",
        ));
    }
    if command.export_brief {
        return export_brief_command(command, json);
    }
    if command.strict {
        return Err(extract_error(
            "--strict 只能与 --check-blueprint 搭配使用",
            "用法：moonpub extract <blueprint.json> --check-blueprint [--strict]",
        ));
    }
    if command.title.is_some() {
        return Err(extract_error(
            "--title 只能与 --export-cards 或 --export-brief 搭配使用",
            "用法：moonpub extract <blueprint.json> --export-cards|--export-brief [--title <标题>]",
        ));
    }
    let needs_ai = command.wants_summary()
        || command.wants_script()
        || command.hook_count().is_some()
        || command.translate.is_some()
        || command.ocr;
    let settings = if needs_ai {
        Some(AiSettings::resolve(cfg)?)
    } else {
        None
    };
    if command.ocr
        && settings
            .as_ref()
            .is_some_and(|settings| settings.provider != AiProvider::OpenAi)
    {
        return Err(AppError::PhotoVisionProviderUnsupported);
    }
    let mut state = if is_url(&command.input) {
        prepare_remote(command)?
    } else {
        prepare_local(command)?
    };
    let (ai_summary, risk) = generate_ai(settings.as_ref(), command, &mut state)?;
    let manifest = write_outputs(state, ai_summary, risk, command.blueprint)?;
    if json {
        serde_json::to_string(&manifest).map_err(|error| AppError::ExtractFailed {
            message: format!("序列化 extract 结果失败：{error}"),
            hint: "这是内部错误；请保留输入与报错信息".to_owned(),
        })
    } else {
        Ok(pack::render_report(&manifest))
    }
}

fn load_filled_blueprint(input_path: &str) -> Result<blueprint::FilledBlueprintInput, AppError> {
    let path = PathBuf::from(input_path);
    let raw = fs::read_to_string(&path).map_err(|source| AppError::Io {
        path: path.clone(),
        source,
    })?;
    let input: blueprint::FilledBlueprintInput = serde_json::from_str(&raw).map_err(|error| {
        extract_error(
            &format!("蓝图 JSON 解析失败：{error}"),
            "填写 new_text 后请保持合法 JSON；可用 moonpub extract <素材> --blueprint 重新生成",
        )
    })?;
    if input.schema_version != blueprint::BLUEPRINT_SCHEMA {
        return Err(extract_error(
            &format!("不支持的蓝图 schema：`{}`", input.schema_version),
            "只接受 moonpub extract --blueprint 生成的 extract-blueprint/v1 蓝图",
        ));
    }
    Ok(input)
}

fn write_check_reports(
    report: &blueprint::BlueprintCheckReport,
    out_dir: &Path,
) -> Result<(), AppError> {
    fs::create_dir_all(out_dir).map_err(|source| AppError::Io {
        path: out_dir.to_path_buf(),
        source,
    })?;
    pack::write_json(&out_dir.join("blueprint-check.json"), report)?;
    pack::write_text(
        &out_dir.join("blueprint-check.md"),
        &blueprint::render_check_markdown(report),
    )
}

fn default_report_dir(path: &Path) -> PathBuf {
    path.parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf()
}

fn build_contact_sheet(
    command: &ExtractCommand,
    video: &Path,
    out_dir: &Path,
    duration: Option<f64>,
    warnings: &mut Vec<String>,
) -> Option<pack::ContactSheetSummary> {
    let frames = command
        .sheet_frames
        .unwrap_or(media::CONTACT_SHEET_DEFAULT_FRAMES)
        .clamp(1, media::CONTACT_SHEET_MAX_FRAMES);
    let Some(duration) = duration
        .filter(|secs| secs.is_finite() && *secs > 0.0)
        .or_else(|| media::probe_duration(video))
    else {
        warnings.push("无法读取视频时长，未生成关键帧拼图".to_owned());
        return None;
    };
    if let Err(reason) = media::extract_contact_sheet(video, out_dir, duration, frames) {
        warnings.push(format!("生成关键帧拼图失败：{reason}"));
        return None;
    }
    let (columns, rows) = media::contact_sheet_grid(frames);
    let index = media::render_contact_sheet_index(
        &pack::asset_ref(out_dir, video),
        duration,
        frames,
        columns,
        rows,
    );
    if let Err(error) = pack::write_text(&out_dir.join(media::CONTACT_SHEET_INDEX_PATH), &index) {
        warnings.push(format!("写入关键帧拼图索引失败：{error}"));
        return None;
    }
    Some(pack::ContactSheetSummary {
        path: media::CONTACT_SHEET_PATH,
        index_path: media::CONTACT_SHEET_INDEX_PATH,
        frames,
        columns,
        rows,
        interval_secs: duration / frames as f64,
    })
}

fn check_blueprint_command(command: &ExtractCommand, json: bool) -> Result<String, AppError> {
    let input = load_filled_blueprint(&command.input)?;
    let report = blueprint::check_filled_blueprint(&input, &command.input, command.strict);
    let out_dir = command
        .out
        .clone()
        .unwrap_or_else(|| default_report_dir(Path::new(&command.input)));
    write_check_reports(&report, &out_dir)?;
    if command.strict && report.error_count > 0 {
        let failed: Vec<String> = report
            .issues
            .iter()
            .filter(|issue| issue.severity == "error")
            .take(10)
            .map(|issue| {
                format!(
                    "{}: {}",
                    issue
                        .beat_index
                        .map_or("全局".to_owned(), |i| format!("beat {i}")),
                    issue.message
                )
            })
            .collect();
        return Err(extract_error(
            &format!(
                "--check-blueprint --strict 发现 {} 项阻断问题：{}",
                report.error_count,
                failed.join("；")
            ),
            &format!(
                "详见 {}/blueprint-check.md 或 {}/blueprint-check.json；改完再重跑",
                out_dir.display(),
                out_dir.display()
            ),
        ));
    }
    if json {
        serde_json::to_string(&report).map_err(|error| {
            extract_error(
                &format!("序列化蓝图校验结果失败：{error}"),
                "这是内部错误；请保留输入与报错信息",
            )
        })
    } else {
        Ok(blueprint::render_check_report(&report))
    }
}

fn resolve_export_paths(
    command: &ExtractCommand,
    blueprint_path: &Path,
    suffix: &str,
) -> (PathBuf, PathBuf) {
    let stem = blueprint_path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("blueprint");
    match command.out.as_deref() {
        Some(path)
            if path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("md")) =>
        {
            let dir = default_report_dir(path);
            (path.to_path_buf(), dir)
        }
        Some(dir) => (dir.join(format!("{stem}.{suffix}")), dir.to_path_buf()),
        None => (
            blueprint_path.with_extension(suffix),
            default_report_dir(blueprint_path),
        ),
    }
}

fn warning_messages(report: &blueprint::BlueprintCheckReport) -> Vec<String> {
    report
        .issues
        .iter()
        .filter(|issue| issue.severity == "warning")
        .map(|issue| issue.message.clone())
        .collect()
}

fn export_cards_command(command: &ExtractCommand, json: bool) -> Result<String, AppError> {
    let input = load_filled_blueprint(&command.input)?;
    let report = blueprint::check_filled_blueprint(&input, &command.input, false);
    let blueprint_path = PathBuf::from(&command.input);
    let (out_path, report_dir) = resolve_export_paths(command, &blueprint_path, "cards-source.md");
    write_check_reports(&report, &report_dir)?;
    if report.error_count > 0 {
        return Err(extract_error(
            &format!(
                "--export-cards 前需先消除 {} 项阻断问题（已写出 blueprint-check.md）",
                report.error_count
            ),
            &format!(
                "运行 moonpub extract {} --check-blueprint --json 查看详情；改完再导出",
                command.input
            ),
        ));
    }
    let md = blueprint::render_cards_source(&input, command.title.as_deref(), command.declare_ai);
    let parent = default_report_dir(&out_path);
    fs::create_dir_all(&parent).map_err(|source| AppError::Io {
        path: parent.clone(),
        source,
    })?;
    pack::write_text(&out_path, &md)?;
    let summary = blueprint::CardsExportSummary {
        schema_version: blueprint::CARDS_EXPORT_SCHEMA,
        input_path: command.input.clone(),
        output_path: out_path.display().to_string(),
        title: blueprint::resolve_export_title(
            &input,
            command.title.as_deref(),
            blueprint::DEFAULT_CARDS_TITLE,
        ),
        beats_total: input.beats.len(),
        cards_expected: input.beats.len().max(1),
        declare_ai: command.declare_ai,
        warnings: warning_messages(&report),
    };
    if json {
        serde_json::to_string(&summary).map_err(|error| {
            extract_error(
                &format!("序列化卡片导出结果失败：{error}"),
                "这是内部错误；请保留输入与报错信息",
            )
        })
    } else {
        Ok(blueprint::render_cards_export_text(&summary))
    }
}

fn export_brief_command(command: &ExtractCommand, json: bool) -> Result<String, AppError> {
    let input = load_filled_blueprint(&command.input)?;
    let report = blueprint::check_filled_blueprint(&input, &command.input, false);
    let blueprint_path = PathBuf::from(&command.input);
    let (out_path, report_dir) = resolve_export_paths(command, &blueprint_path, "brief.md");
    write_check_reports(&report, &report_dir)?;
    if report.error_count > 0 {
        return Err(extract_error(
            &format!(
                "--export-brief 前需先消除 {} 项阻断问题（已写出 blueprint-check.md）",
                report.error_count
            ),
            &format!(
                "运行 moonpub extract {} --check-blueprint --json 查看详情；改完再导出",
                command.input
            ),
        ));
    }
    let md = blueprint::render_write_brief(&input, command.title.as_deref());
    let parent = default_report_dir(&out_path);
    fs::create_dir_all(&parent).map_err(|source| AppError::Io {
        path: parent.clone(),
        source,
    })?;
    pack::write_text(&out_path, &md)?;
    let summary = blueprint::BriefExportSummary {
        schema_version: blueprint::BRIEF_EXPORT_SCHEMA,
        input_path: command.input.clone(),
        output_path: out_path.display().to_string(),
        title: blueprint::resolve_export_title(
            &input,
            command.title.as_deref(),
            blueprint::DEFAULT_BRIEF_TITLE,
        ),
        beats_total: input.beats.len(),
        beats_filled: input
            .beats
            .iter()
            .filter(|beat| !beat.new_text.trim().is_empty())
            .count(),
        warnings: warning_messages(&report),
    };
    if json {
        serde_json::to_string(&summary).map_err(|error| {
            extract_error(
                &format!("序列化简报导出结果失败：{error}"),
                "这是内部错误；请保留输入与报错信息",
            )
        })
    } else {
        Ok(blueprint::render_brief_export_text(&summary))
    }
}

fn is_url(input: &str) -> bool {
    let trimmed = input.trim();
    trimmed.starts_with("http://") || trimmed.starts_with("https://")
}

fn prepare_remote(command: &ExtractCommand) -> Result<ExtractState, AppError> {
    let meta = media::fetch_remote_metadata(command.input.trim())?;
    let platform = command
        .platform
        .clone()
        .unwrap_or_else(|| media::platform_for(meta.extractor.as_deref(), &meta.source_url));
    let out_dir = resolve_out_dir(command, &meta.title)?;
    let tmp = make_tempdir()?;
    let mut warnings = Vec::new();
    let downloads = download_remote_assets(command, &meta, &out_dir, tmp.path(), &mut warnings)?;
    let contact_sheet = if command.contact_sheet {
        let Some(video) = downloads.video.as_deref() else {
            return Err(extract_error(
                "--contact-sheet 需要本地视频：远端链接请加 --media video 下载视频后再抽帧",
                "例如：moonpub extract <url> --media video --contact-sheet",
            ));
        };
        build_contact_sheet(command, video, &out_dir, meta.duration_secs, &mut warnings)
    } else {
        None
    };
    let mut ocr_images = Vec::new();
    if command.ocr
        && let Some(cover) = &downloads.cover
    {
        ocr_images.push(cover.clone());
    }
    let transcript =
        acquire_remote_transcript(command, &meta, &downloads, tmp.path(), &mut warnings)?;
    let metadata = MetadataFile {
        input: command.input.trim().to_owned(),
        kind: "url".to_owned(),
        platform,
        title: meta.title.clone(),
        author: meta.author.clone(),
        description: meta.description.clone(),
        duration_secs: meta.duration_secs,
        source_url: Some(meta.source_url.clone()),
        extractor: meta.extractor.clone(),
        video_id: meta.video_id.clone(),
        tags: meta.tags.clone(),
        upload_date: meta.upload_date.clone(),
        thumbnail: meta.thumbnail.clone(),
        subtitle_langs: meta.subtitle_langs.clone(),
        extracted_at: String::new(),
    };
    let assets = assets_from_downloads(&out_dir, &downloads);
    Ok(ExtractState {
        out_dir,
        metadata,
        transcript,
        assets,
        ocr_images,
        contact_sheet,
        warnings,
    })
}

fn assets_from_downloads(out_dir: &Path, downloads: &RemoteDownloads) -> Assets {
    Assets {
        cover: downloads
            .cover
            .as_deref()
            .map(|path| pack::asset_ref(out_dir, path)),
        video: downloads
            .video
            .as_deref()
            .map(|path| pack::asset_ref(out_dir, path)),
        audio: downloads
            .audio
            .as_deref()
            .map(|path| pack::asset_ref(out_dir, path)),
        images: Vec::new(),
    }
}

fn download_remote_assets(
    command: &ExtractCommand,
    meta: &RemoteMeta,
    out_dir: &Path,
    tmp: &Path,
    warnings: &mut Vec<String>,
) -> Result<RemoteDownloads, AppError> {
    let mut downloads = RemoteDownloads::default();
    if command.media.wants_cover() || command.ocr {
        downloads.cover = media::download_cover(&meta.source_url, meta, tmp, out_dir, warnings);
    }
    if command.media.wants_video() {
        let video = media::download_video(&meta.source_url, tmp, out_dir)?;
        downloads.video = Some(video);
    }
    if command.media.wants_audio() {
        let audio = match &downloads.video {
            Some(video) => match media::extract_audio_from(video, out_dir) {
                Ok(path) => path,
                Err(error) => {
                    warnings.push(format!("从视频抽取音频失败，改用 yt-dlp 单独下载：{error}"));
                    media::download_audio(&meta.source_url, tmp, out_dir)?
                }
            },
            None => media::download_audio(&meta.source_url, tmp, out_dir)?,
        };
        downloads.audio = Some(audio);
    }
    Ok(downloads)
}

fn acquire_remote_transcript(
    command: &ExtractCommand,
    meta: &RemoteMeta,
    downloads: &RemoteDownloads,
    tmp: &Path,
    warnings: &mut Vec<String>,
) -> Result<Option<Transcript>, AppError> {
    if let Some(pick) = media::choose_subtitle(
        &meta.subtitle_langs.manual,
        &meta.subtitle_langs.automatic,
        command.lang.as_deref(),
    ) && let Some(transcript) = media::fetch_subtitle(&meta.source_url, &pick, tmp, warnings)
    {
        return Ok(Some(transcript));
    }
    if let Some(model) = resolve_whisper_model(command) {
        let source = match (&downloads.audio, &downloads.video) {
            (Some(audio), _) => audio.clone(),
            (None, Some(video)) => video.clone(),
            (None, None) => media::download_audio(&meta.source_url, tmp, tmp)?,
        };
        let transcript = media::transcribe_with_whisper(
            &source,
            &model,
            command.lang.as_deref(),
            command.whisper_bin.as_deref(),
            tmp,
        )?;
        return Ok(Some(transcript));
    }
    warnings.push(
        "未取得可用文稿：平台没有匹配字幕，且未提供 whisper 模型；可用 --whisper-model <path> 启用本地转写"
            .to_owned(),
    );
    Ok(None)
}

fn resolve_whisper_model(command: &ExtractCommand) -> Option<PathBuf> {
    command.whisper_model.clone().or_else(|| {
        std::env::var("WHISPER_MODEL")
            .ok()
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    })
}

fn prepare_local(command: &ExtractCommand) -> Result<ExtractState, AppError> {
    let path = PathBuf::from(&command.input);
    let metadata = fs::metadata(&path).map_err(|source| AppError::Io {
        path: path.clone(),
        source,
    })?;
    let ext = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if command.contact_sheet && (metadata.is_dir() || !is_video_ext(&ext)) {
        return Err(extract_error(
            &format!(
                "--contact-sheet 需要本地视频输入，当前是：{}",
                path.display()
            ),
            "支持 mp4/mov/m4v/mkv/webm 等本地视频；远端链接请加 --media video 下载视频后再抽帧",
        ));
    }
    if metadata.is_dir() {
        let images = collect_dir_images(&path)?;
        let title = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "images".to_owned());
        return prepare_local_images(command, &title, images);
    }
    if is_image_ext(&ext) {
        let title = path
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_else(|| "image".to_owned());
        return prepare_local_images(command, &title, vec![path]);
    }
    if is_video_ext(&ext) || is_audio_ext(&ext) {
        return prepare_local_media(command, &path, &ext);
    }
    if is_transcript_ext(&ext) {
        return prepare_local_transcript(command, &path, &ext);
    }
    Err(extract_error(
        &format!("不支持的本地输入类型：{}", path.display()),
        "支持公开链接、图片（jpg/jpeg/png/webp）、视频/音频文件、.srt/.vtt/.md/.txt 文稿或图片目录",
    ))
}

fn collect_dir_images(dir: &Path) -> Result<Vec<PathBuf>, AppError> {
    let entries = fs::read_dir(dir).map_err(|source| AppError::Io {
        path: dir.to_path_buf(),
        source,
    })?;
    let mut images: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_file()
                && path
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| is_image_ext(&ext.to_ascii_lowercase()))
        })
        .collect();
    images.sort();
    if images.is_empty() {
        return Err(extract_error(
            &format!("目录中没有可识别的图片：{}", dir.display()),
            "支持的图片格式：jpg/jpeg/png/webp",
        ));
    }
    Ok(images)
}

fn prepare_local_images(
    command: &ExtractCommand,
    title: &str,
    images: Vec<PathBuf>,
) -> Result<ExtractState, AppError> {
    let out_dir = resolve_out_dir(command, title)?;
    let platform = command
        .platform
        .clone()
        .unwrap_or_else(|| "local".to_owned());
    let metadata = local_metadata(command, "local-images", &platform, title, None);
    let assets = Assets {
        images: images
            .iter()
            .map(|path| pack::asset_ref(&out_dir, path))
            .collect(),
        ..Assets::default()
    };
    Ok(ExtractState {
        out_dir,
        metadata,
        transcript: None,
        assets,
        ocr_images: images,
        contact_sheet: None,
        warnings: Vec::new(),
    })
}

fn prepare_local_transcript(
    command: &ExtractCommand,
    path: &Path,
    ext: &str,
) -> Result<ExtractState, AppError> {
    let text = transcript::read_text_lossy(path)?;
    let fallback = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| "transcript".to_owned());
    let title = transcript_title(&text, &fallback);
    let transcript = if matches!(ext, "srt" | "vtt") {
        transcript::parse_subtitle(&text, "local-subtitle", command.lang.clone())
    } else {
        let mut parsed = transcript::parse_plain_transcript(&text, "local-transcript");
        parsed.lang = command.lang.clone();
        parsed
    };
    if transcript.cues.is_empty() {
        return Err(extract_error(
            &format!("本地文稿为空：{}", path.display()),
            "确认文件包含可读文本或合法的字幕时间轴",
        ));
    }
    let out_dir = resolve_out_dir(command, &title)?;
    let platform = command
        .platform
        .clone()
        .unwrap_or_else(|| "local".to_owned());
    let metadata = local_metadata(command, "local-transcript", &platform, &title, None);
    Ok(ExtractState {
        out_dir,
        metadata,
        transcript: Some(transcript),
        assets: Assets::default(),
        ocr_images: Vec::new(),
        contact_sheet: None,
        warnings: Vec::new(),
    })
}

fn prepare_local_media(
    command: &ExtractCommand,
    path: &Path,
    ext: &str,
) -> Result<ExtractState, AppError> {
    let title = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| "media".to_owned());
    let out_dir = resolve_out_dir(command, &title)?;
    let platform = command
        .platform
        .clone()
        .unwrap_or_else(|| "local".to_owned());
    let duration = media::probe_duration(path);
    let metadata = local_metadata(command, "local-media", &platform, &title, duration);
    let mut warnings = Vec::new();
    let mut assets = Assets::default();
    let mut ocr_images = Vec::new();
    if is_video_ext(ext) {
        prepare_local_video(
            command,
            path,
            &out_dir,
            &mut assets,
            &mut ocr_images,
            &mut warnings,
        )?;
    } else {
        prepare_local_audio(command, path, &out_dir, &mut assets, &mut warnings);
    }
    let contact_sheet = if is_video_ext(ext) && command.contact_sheet {
        build_contact_sheet(command, path, &out_dir, duration, &mut warnings)
    } else {
        None
    };
    let transcript = acquire_local_media_transcript(command, path, &mut warnings)?;
    Ok(ExtractState {
        out_dir,
        metadata,
        transcript,
        assets,
        ocr_images,
        contact_sheet,
        warnings,
    })
}

fn prepare_local_video(
    command: &ExtractCommand,
    path: &Path,
    out_dir: &Path,
    assets: &mut Assets,
    ocr_images: &mut Vec<PathBuf>,
    warnings: &mut Vec<String>,
) -> Result<(), AppError> {
    if command.media.wants_video() {
        assets.video = Some(pack::asset_ref(out_dir, path));
    }
    if command.media.wants_audio() {
        let audio = media::extract_audio_from(path, out_dir)?;
        assets.audio = Some(pack::asset_ref(out_dir, &audio));
    }
    if command.media.wants_cover() || command.ocr {
        match media::extract_cover_frame(path, out_dir) {
            Ok(cover) => {
                if command.ocr {
                    ocr_images.push(cover.clone());
                }
                assets.cover = Some(pack::asset_ref(out_dir, &cover));
            }
            Err(reason) => warnings.push(format!("本地视频抽封面失败：{reason}")),
        }
    }
    Ok(())
}

fn prepare_local_audio(
    command: &ExtractCommand,
    path: &Path,
    out_dir: &Path,
    assets: &mut Assets,
    warnings: &mut Vec<String>,
) {
    if command.media == MediaMode::Video {
        warnings.push("输入是音频文件，没有视频可导出".to_owned());
    }
    if command.media.wants_audio() {
        assets.audio = Some(pack::asset_ref(out_dir, path));
    }
    if command.media == MediaMode::Cover || command.media == MediaMode::All || command.ocr {
        warnings.push("输入是音频文件，没有封面画面可抽".to_owned());
    }
}

fn acquire_local_media_transcript(
    command: &ExtractCommand,
    path: &Path,
    warnings: &mut Vec<String>,
) -> Result<Option<Transcript>, AppError> {
    if let Some((sidecar, text)) = find_sidecar_transcript(path) {
        let transcript = transcript::parse_subtitle(&text, "local-subtitle", command.lang.clone());
        if !transcript.cues.is_empty() {
            return Ok(Some(transcript));
        }
        warnings.push(format!("同名字幕内容为空，已忽略：{}", sidecar.display()));
    }
    if let Some(model) = resolve_whisper_model(command) {
        let tmp = make_tempdir()?;
        let transcript = media::transcribe_with_whisper(
            path,
            &model,
            command.lang.as_deref(),
            command.whisper_bin.as_deref(),
            tmp.path(),
        )?;
        return Ok(Some(transcript));
    }
    warnings.push(
        "未找到同名字幕（.srt/.vtt），且未提供 whisper 模型；可用 --whisper-model <path> 本地转写"
            .to_owned(),
    );
    Ok(None)
}

fn find_sidecar_transcript(path: &Path) -> Option<(PathBuf, String)> {
    for ext in ["srt", "vtt"] {
        let candidate = path.with_extension(ext);
        if candidate.is_file()
            && let Ok(text) = transcript::read_text_lossy(&candidate)
        {
            return Some((candidate, text));
        }
    }
    None
}

fn local_metadata(
    command: &ExtractCommand,
    kind: &str,
    platform: &str,
    title: &str,
    duration_secs: Option<f64>,
) -> MetadataFile {
    MetadataFile {
        input: command.input.clone(),
        kind: kind.to_owned(),
        platform: platform.to_owned(),
        title: title.to_owned(),
        author: None,
        description: None,
        duration_secs,
        source_url: None,
        extractor: None,
        video_id: None,
        tags: Vec::new(),
        upload_date: None,
        thumbnail: None,
        subtitle_langs: SubtitleLangs::default(),
        extracted_at: String::new(),
    }
}

fn transcript_title(text: &str, fallback: &str) -> String {
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("# ") {
            let title = rest.trim().trim_end_matches('#').trim();
            if !title.is_empty() {
                return title.to_owned();
            }
        }
    }
    fallback.to_owned()
}

fn is_image_ext(ext: &str) -> bool {
    matches!(ext, "jpg" | "jpeg" | "png" | "webp")
}

fn is_video_ext(ext: &str) -> bool {
    matches!(
        ext,
        "mp4" | "mov" | "m4v" | "mkv" | "webm" | "avi" | "flv" | "ts" | "mpg" | "mpeg" | "wmv"
    )
}

fn is_audio_ext(ext: &str) -> bool {
    matches!(
        ext,
        "mp3" | "m4a" | "wav" | "aac" | "flac" | "ogg" | "opus" | "wma" | "amr"
    )
}

fn is_transcript_ext(ext: &str) -> bool {
    matches!(ext, "srt" | "vtt" | "md" | "markdown" | "txt")
}

fn resolve_out_dir(command: &ExtractCommand, title: &str) -> Result<PathBuf, AppError> {
    let out = command
        .out
        .clone()
        .unwrap_or_else(|| PathBuf::from("output").join("extract").join(slug(title)));
    if out.exists() && !out.is_dir() {
        return Err(AppError::Io {
            path: out,
            source: io::Error::new(io::ErrorKind::AlreadyExists, "输出路径已存在且不是目录"),
        });
    }
    fs::create_dir_all(&out).map_err(|source| AppError::Io {
        path: out.clone(),
        source,
    })?;
    Ok(out)
}

pub(crate) fn slug(title: &str) -> String {
    let mut out = String::new();
    let mut last_dash = false;
    for ch in title.trim().chars() {
        if ch.is_alphanumeric() {
            for lower in ch.to_lowercase() {
                out.push(lower);
            }
            last_dash = false;
        } else if !out.is_empty() && !last_dash {
            out.push('-');
            last_dash = true;
        }
    }
    let limited: String = out
        .trim_matches('-')
        .chars()
        .take(60)
        .collect::<String>()
        .trim_matches('-')
        .to_owned();
    if limited.is_empty() {
        "extract".to_owned()
    } else {
        limited
    }
}

fn make_tempdir() -> Result<tempfile::TempDir, AppError> {
    tempfile::Builder::new()
        .prefix("moonpub-extract-")
        .tempdir()
        .map_err(|source| AppError::Io {
            path: std::env::temp_dir(),
            source,
        })
}

fn source_brief(metadata: &MetadataFile) -> SourceBrief {
    SourceBrief {
        title: metadata.title.clone(),
        platform: metadata.platform.clone(),
        author: metadata.author.clone(),
        duration_secs: metadata.duration_secs,
        source_url: metadata.source_url.clone(),
        description: metadata.description.clone(),
    }
}

fn generate_ai(
    settings: Option<&AiSettings>,
    command: &ExtractCommand,
    state: &mut ExtractState,
) -> Result<(AiSummary, CopyRiskBlock), AppError> {
    let wants_summary = command.wants_summary();
    let wants_script = command.wants_script();
    let hooks_requested = command.hook_count().unwrap_or(0);
    let wants_translate = command.translate.is_some();
    let needs_text_ai = wants_summary || wants_script || hooks_requested > 0 || wants_translate;
    if !needs_text_ai && !command.ocr {
        return Ok((AiSummary::default(), CopyRiskBlock::default()));
    }
    let settings = settings.ok_or_else(|| {
        extract_error(
            "AI 配置缺失，无法生成 AI 产物",
            "检查 moonpub.toml [ai] 配置",
        )
    })?;
    let mut summary = AiSummary {
        enabled: true,
        provider: Some(provider_label(settings.provider).to_owned()),
        model: Some(settings.model.clone()),
        summary: wants_summary,
        hooks_requested,
        script: wants_script,
        translate: command.translate.clone(),
        ocr: command.ocr,
        files: Vec::new(),
    };
    let brief = source_brief(&state.metadata);
    let mut draft = AiDraft::default();
    if needs_text_ai {
        let transcript = state.transcript.as_ref().ok_or_else(|| {
            extract_error(
                "没有可用文稿，无法生成摘要 / 钩子 / 脚本 / 翻译",
                "提供平台字幕、同名字幕文件，或用 --whisper-model <path> 启用本地 whisper 转写",
            )
        })?;
        append_text_ai(
            settings,
            command,
            transcript,
            &brief,
            &mut draft,
            &mut state.warnings,
        )?;
    }
    if command.ocr {
        let text = ai::ocr_images(settings, &state.ocr_images, &mut state.warnings)?;
        draft
            .generated
            .push(("ocr.md".to_owned(), ensure_newline(text)));
    }
    let pairs: Vec<(&str, &str)> = draft
        .generated
        .iter()
        .map(|(name, content)| (name.as_str(), content.as_str()))
        .collect();
    let risk = pack::scan_generated(&pairs);
    for (name, content) in draft.generated {
        pack::write_text(&state.out_dir.join(&name), &content)?;
        summary.files.push(name);
    }
    Ok((summary, risk))
}

#[derive(Default)]
struct AiDraft {
    generated: Vec<(String, String)>,
    truncation_noted: bool,
}

fn append_text_ai(
    settings: &AiSettings,
    command: &ExtractCommand,
    transcript: &Transcript,
    brief: &SourceBrief,
    draft: &mut AiDraft,
    warnings: &mut Vec<String>,
) -> Result<(), AppError> {
    if command.wants_summary() {
        let result = ai::summarize(settings, brief, transcript)?;
        note_truncation(
            warnings,
            &mut draft.truncation_noted,
            result.input_truncated,
        );
        draft
            .generated
            .push(("summary.md".to_owned(), ensure_newline(result.text)));
    }
    if let Some(count) = command.hook_count()
        && count > 0
    {
        let result = ai::hooks(settings, brief, transcript, count)?;
        note_truncation(
            warnings,
            &mut draft.truncation_noted,
            result.input_truncated,
        );
        draft.generated.push((
            "hooks.md".to_owned(),
            render_hooks_doc(transcript, &result.text),
        ));
    }
    if command.wants_script() {
        let result = ai::rewrite_script(settings, brief, transcript)?;
        note_truncation(
            warnings,
            &mut draft.truncation_noted,
            result.input_truncated,
        );
        draft
            .generated
            .push(("script.md".to_owned(), ensure_newline(result.text)));
    }
    if let Some(target) = &command.translate {
        let result = ai::translate(settings, brief, transcript, target)?;
        let file = format!("translation.{}.md", slug(target));
        draft.generated.push((file, ensure_newline(result.text)));
    }
    Ok(())
}

fn note_truncation(warnings: &mut Vec<String>, noted: &mut bool, truncated: bool) {
    if truncated && !*noted {
        *noted = true;
        warnings.push(format!(
            "文稿超过 {} 字：摘要 / 钩子 / 脚本只分析了前 {} 字，完整文稿见 transcript.md",
            ai::MAX_AI_TRANSCRIPT_CHARS,
            ai::MAX_AI_TRANSCRIPT_CHARS
        ));
    }
}

fn render_hooks_doc(transcript: &Transcript, ai_text: &str) -> String {
    let mut out = String::from("# 黄金 3 秒钩子\n\n");
    out.push_str(&local_hooks_section(transcript));
    out.push_str("## AI 改写钩子\n\n");
    out.push_str(ai_text.trim());
    out.push('\n');
    out
}

fn local_hooks_section(transcript: &Transcript) -> String {
    let markdown = transcript.timestamped_markdown();
    if markdown.trim().is_empty() {
        return String::new();
    }
    let receipt = crate::radar::opening_hooks(
        &markdown,
        crate::radar::OPENING_WINDOW_SECS,
        DEFAULT_OPENING_HOOKS,
    );
    if receipt.candidates.is_empty() {
        return String::new();
    }
    let mut out = String::from("## 原片开场（本地规则，带时间戳）\n\n");
    for candidate in &receipt.candidates {
        let evidence = candidate
            .evidence
            .first()
            .map(|evidence| format!("，依据 {} @ {}", evidence.source, evidence.ref_id))
            .unwrap_or_default();
        out.push_str(&format!(
            "- {}：{}（规则分 {:.2}{evidence}）\n",
            candidate.angle,
            candidate.hook,
            candidate.confidence.value()
        ));
    }
    out.push('\n');
    out
}

fn provider_label(provider: AiProvider) -> &'static str {
    match provider {
        AiProvider::DeepSeek => "deepseek",
        AiProvider::OpenAi => "openai",
    }
}

fn ensure_newline(text: String) -> String {
    let trimmed = text.trim_end();
    format!("{trimmed}\n")
}

fn write_outputs(
    mut state: ExtractState,
    ai_summary: AiSummary,
    risk: CopyRiskBlock,
    want_blueprint: bool,
) -> Result<Manifest, AppError> {
    let extracted_at = crate::timefmt::today_utc();
    state.metadata.extracted_at = extracted_at.clone();
    pack::write_json(&state.out_dir.join("metadata.json"), &state.metadata)?;
    if let Some(transcript) = &state.transcript {
        let body = render_transcript_file(transcript);
        pack::write_text(&state.out_dir.join("transcript.md"), &body)?;
    }
    let blueprint = if want_blueprint {
        let mut bp = blueprint::build_blueprint(&state.metadata, state.transcript.as_ref());
        bp.visual_preview = state.contact_sheet.clone();
        pack::write_json(&state.out_dir.join("blueprint.json"), &bp)?;
        pack::write_text(
            &state.out_dir.join("blueprint.md"),
            &blueprint::render_markdown(&bp),
        )?;
        Some(bp.summary())
    } else {
        None
    };
    let manifest = Manifest {
        command: "extract",
        schema_version: pack::SCHEMA_VERSION,
        input: state.metadata.input.clone(),
        kind: state.metadata.kind.clone(),
        platform: state.metadata.platform.clone(),
        title: state.metadata.title.clone(),
        author: state.metadata.author.clone(),
        source_url: state.metadata.source_url.clone(),
        duration_secs: state.metadata.duration_secs,
        out_dir: state.out_dir.display().to_string(),
        metadata_path: "metadata.json",
        transcript: state.transcript.as_ref().map(pack::transcript_summary),
        assets: state.assets,
        ai: ai_summary,
        blueprint,
        contact_sheet: state.contact_sheet,
        copy_risk: risk,
        warnings: state.warnings,
        extracted_at,
        boundaries: pack::BOUNDARIES.to_vec(),
    };
    pack::write_json(&state.out_dir.join("manifest.json"), &manifest)?;
    pack::write_text(
        &state.out_dir.join("README.md"),
        &pack::render_readme(&manifest),
    )?;
    Ok(manifest)
}

fn render_transcript_file(transcript: &Transcript) -> String {
    let mut out = String::from("# 文稿\n\n");
    out.push_str(&format!("> 来源：{}", transcript.source));
    if let Some(lang) = &transcript.lang {
        out.push_str(&format!(" · 语言：{lang}"));
    }
    out.push_str(&format!(
        " · 行数：{} · 字数：{}\n",
        transcript.cues.len(),
        transcript.char_count()
    ));
    if transcript.source == "whisper" {
        out.push_str("> 说明：本机 whisper 转写可能有错别字或断句偏差，请核对。\n");
    }
    out.push('\n');
    out.push_str(&transcript.timestamped_markdown());
    out.push('\n');
    out
}

fn extract_error(message: &str, hint: &str) -> AppError {
    AppError::ExtractFailed {
        message: message.to_owned(),
        hint: hint.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::{last_test_ai_prompt, set_test_ai_response};
    use crate::test_helpers::{create_file, temp_root};
    use serde_json::Value;

    fn base_command(input: &str, out: PathBuf) -> ExtractCommand {
        ExtractCommand {
            input: input.to_owned(),
            out: Some(out),
            platform: None,
            lang: None,
            media: MediaMode::None,
            ai: false,
            summary: false,
            hooks: None,
            script: false,
            translate: None,
            ocr: false,
            blueprint: false,
            check_blueprint: false,
            strict: false,
            export_cards: false,
            export_brief: false,
            declare_ai: false,
            title: None,
            contact_sheet: false,
            sheet_frames: None,
            whisper_model: None,
            whisper_bin: None,
        }
    }

    fn ai_config(provider: &str) -> Config {
        Config {
            ai_provider: Some(provider.to_owned()),
            ai_model: Some("test-model".to_owned()),
            ai_api_key: Some("test-key".to_owned()),
            ..Config::default()
        }
    }

    #[test]
    fn slug_keeps_unicode_and_trims_separators() {
        assert_eq!(slug("Hello, 世界！ Test"), "hello-世界-test");
        assert_eq!(slug("  !!!  "), "extract");
        let long: String = "a".repeat(100);
        assert_eq!(slug(&long).chars().count(), 60);
    }

    #[test]
    fn ai_flag_enables_summary_script_and_default_hooks() {
        let mut command = base_command("note.txt", PathBuf::from("out"));
        command.ai = true;
        assert!(command.wants_summary());
        assert!(command.wants_script());
        assert_eq!(command.hook_count(), Some(5));
    }

    #[test]
    fn local_transcript_runs_summary_and_writes_manifest() -> Result<(), Box<dyn std::error::Error>>
    {
        let root = temp_root("extract-local-transcript")?;
        let input = root.join("note.md");
        create_file(
            &input,
            "# 开场标题\n\n[00:00] 你知道吗\n[00:02] 这是最好的方法\n",
        )?;
        let out = root.join("out");
        let mut command = base_command(input.to_str().unwrap_or(""), out.clone());
        command.summary = true;
        set_test_ai_response(Some("## 一句话概括\n这是最好的方法"));
        let result = run_extract(&ai_config("deepseek"), &command, true);
        set_test_ai_response(None);
        let json = result?;
        let manifest: Value = serde_json::from_str(&json)?;
        assert_eq!(manifest["schema_version"], "extract/v1");
        assert_eq!(manifest["kind"], "local-transcript");
        assert_eq!(manifest["title"], "开场标题");
        assert_eq!(manifest["transcript"]["lines"], 2);
        assert_eq!(manifest["ai"]["files"][0], "summary.md");
        assert!(out.join("transcript.md").is_file());
        assert!(out.join("summary.md").is_file());
        assert!(out.join("manifest.json").is_file());
        assert!(out.join("README.md").is_file());
        assert!(
            manifest["copy_risk"]["hits"]
                .as_array()
                .is_some_and(|hits| !hits.is_empty())
        );
        let prompt = last_test_ai_prompt().expect("prompt");
        assert!(prompt.contains("[00:02] 这是最好的方法"));
        let _ = fs::remove_dir_all(root);
        Ok(())
    }

    #[test]
    fn local_video_uses_sidecar_subtitle_without_ffmpeg() -> Result<(), Box<dyn std::error::Error>>
    {
        let root = temp_root("extract-sidecar")?;
        let video = root.join("clip.mp4");
        create_file(&video, "not a real video")?;
        create_file(
            &root.join("clip.srt"),
            "1\n00:00:01,000 --> 00:00:02,000\n同名字幕第一句\n",
        )?;
        let out = root.join("out");
        let command = base_command(video.to_str().unwrap_or(""), out.clone());
        let json = run_extract(&Config::default(), &command, true)?;
        let manifest: Value = serde_json::from_str(&json)?;
        assert_eq!(manifest["transcript"]["source"], "local-subtitle");
        assert_eq!(manifest["transcript"]["lines"], 1);
        assert!(out.join("transcript.md").is_file());
        let _ = fs::remove_dir_all(root);
        Ok(())
    }

    #[test]
    fn local_images_ocr_requires_openai_and_writes_ocr() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("extract-images")?;
        let image = root.join("note.png");
        create_file(&image, "fake png")?;
        let out = root.join("out");
        let mut command = base_command(image.to_str().unwrap_or(""), out.clone());
        command.ocr = true;
        let error = run_extract(&ai_config("deepseek"), &command, true)
            .expect_err("deepseek must reject ocr");
        assert!(matches!(error, AppError::PhotoVisionProviderUnsupported));
        set_test_ai_response(Some("图片里的标题"));
        let json = run_extract(&ai_config("openai"), &command, true);
        set_test_ai_response(None);
        let manifest: Value = serde_json::from_str(&json?)?;
        assert_eq!(manifest["ai"]["ocr"], true);
        assert_eq!(manifest["ai"]["files"][0], "ocr.md");
        assert_eq!(
            manifest["assets"]["images"][0],
            image.to_string_lossy().as_ref()
        );
        assert!(out.join("ocr.md").is_file());
        let _ = fs::remove_dir_all(root);
        Ok(())
    }

    #[test]
    fn local_image_dir_requires_supported_images() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("extract-empty-dir")?;
        create_file(&root.join("readme.txt"), "no images")?;
        let command = base_command(root.to_str().unwrap_or(""), root.join("out"));
        let error = run_extract(&Config::default(), &command, false)
            .expect_err("empty image dir must fail");
        assert!(matches!(error, AppError::ExtractFailed { .. }));
        let _ = fs::remove_dir_all(root);
        Ok(())
    }

    #[test]
    fn ai_request_without_transcript_fails_with_actionable_hint()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("extract-no-transcript")?;
        let video = root.join("clip.mp4");
        create_file(&video, "not a real video")?;
        let out = root.join("out");
        let mut command = base_command(video.to_str().unwrap_or(""), out.clone());
        command.summary = true;
        set_test_ai_response(Some("unused"));
        let error = run_extract(&ai_config("deepseek"), &command, true)
            .expect_err("no transcript must fail");
        set_test_ai_response(None);
        assert!(matches!(error, AppError::ExtractFailed { .. }));
        assert!(error.to_string().contains("whisper-model"));
        assert!(!out.join("transcript.md").exists());
        let _ = fs::remove_dir_all(root);
        Ok(())
    }

    #[test]
    fn blueprint_flag_writes_slot_files_offline_without_ai_and_is_additive_in_manifest()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("extract-blueprint")?;
        let input = root.join("ref.srt");
        create_file(
            &input,
            "1\n00:00:00,500 --> 00:00:02,000\n三秒说清痛点\n\n\
             2\n00:00:02,000 --> 00:00:06,000\n拆开结构再换素材\n\n\
             3\n00:00:06,000 --> 00:00:10,000\n结尾给一个行动\n",
        )?;
        let plain_out = root.join("plain");
        let plain_cmd = base_command(input.to_str().unwrap_or(""), plain_out.clone());
        let plain_json = run_extract(&Config::default(), &plain_cmd, true)?;
        let plain_manifest: Value = serde_json::from_str(&plain_json)?;
        assert!(plain_manifest.get("blueprint").is_none());
        assert!(!plain_out.join("blueprint.json").exists());

        let out = root.join("bp");
        let mut command = base_command(input.to_str().unwrap_or(""), out.clone());
        command.blueprint = true;
        assert!(!command.wants_summary() && !command.wants_script() && !command.ocr);
        let report = run_extract(&Config::default(), &command, false)?;
        assert!(report.contains("blueprint: 3 beats"));
        let bp_raw = fs::read_to_string(out.join("blueprint.json"))?;
        let bp: Value = serde_json::from_str(&bp_raw)?;
        assert_eq!(bp["schema_version"], "extract-blueprint/v1");
        assert_eq!(bp["method"], "rule-based-offline");
        assert_eq!(bp["beats"][0]["ref_text"], "三秒说清痛点");
        assert_eq!(bp["beats"][2]["new_text"], "");
        assert_eq!(bp["beats"][2]["end_secs"], Value::from(10.0));
        assert_eq!(bp["not_recovered"].as_array().map(Vec::len), Some(1));
        let md = fs::read_to_string(out.join("blueprint.md"))?;
        assert!(md.contains("参考句（仅对位，勿照抄）"));
        let manifest: Value =
            serde_json::from_str(&fs::read_to_string(out.join("manifest.json"))?)?;
        assert_eq!(manifest["blueprint"]["beats"], 3);
        let readme = fs::read_to_string(out.join("README.md"))?;
        assert!(readme.contains("做同款结构蓝图"));
        let _ = fs::remove_dir_all(root);
        Ok(())
    }

    #[test]
    fn blueprint_on_untimestamped_transcript_keeps_ref_char_budget_and_marks_gaps()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("extract-blueprint-plain")?;
        let input = root.join("note.txt");
        create_file(&input, "第一句没有时间点\n第二句也没有\n")?;
        let out = root.join("out");
        let mut command = base_command(input.to_str().unwrap_or(""), out.clone());
        command.blueprint = true;
        run_extract(&Config::default(), &command, true)?;
        let bp: Value = serde_json::from_str(&fs::read_to_string(out.join("blueprint.json"))?)?;
        assert_eq!(bp["beats"][0]["start_secs"], Value::Null);
        assert_eq!(
            bp["beats"][0]["suggested_max_chars"],
            bp["beats"][0]["ref_chars"]
        );
        let gaps = bp["not_recovered"].as_array().expect("gaps");
        assert!(
            gaps.iter()
                .any(|g| g.as_str().is_some_and(|s| s.contains("缺少时间戳")))
        );
        assert!(
            gaps.iter()
                .any(|g| g.as_str().is_some_and(|s| s.contains("画面分镜切换")))
        );
        let _ = fs::remove_dir_all(root);
        Ok(())
    }

    #[test]
    fn missing_local_input_is_io_error() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("extract-missing")?;
        let command = base_command(
            root.join("missing.txt").to_str().unwrap_or(""),
            root.join("out"),
        );
        let error = run_extract(&Config::default(), &command, false).expect_err("missing");
        assert!(matches!(error, AppError::Io { .. }));
        let _ = fs::remove_dir_all(root);
        Ok(())
    }

    #[test]
    fn check_blueprint_writes_reports_and_strict_gates_only_on_errors()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("extract-blueprint-check")?;
        let input = root.join("ref.srt");
        create_file(
            &input,
            "1\n00:00:00,000 --> 00:00:02,000\n大部分人做视频顺序反了\n\n\
             2\n00:00:02,000 --> 00:00:08,000\n先拆结构再填自己的素材然后再录口播\n",
        )?;
        let bp_out = root.join("bp");
        let mut bp_cmd = base_command(input.to_str().unwrap_or(""), bp_out.clone());
        bp_cmd.blueprint = true;
        run_extract(&Config::default(), &bp_cmd, true)?;
        let bp_path = bp_out.join("blueprint.json");

        let mut bp: Value = serde_json::from_str(&fs::read_to_string(&bp_path)?)?;
        bp["beats"][0]["new_text"] = Value::from("用自己的故事开场");
        bp["beats"][1]["new_text"] =
            Value::from("全网第一最好用教程加微信咨询先拆结构再填自己的素材然后再录口播");
        fs::write(&bp_path, serde_json::to_string_pretty(&bp)?)?;

        let mut check_cmd = base_command(bp_path.to_str().unwrap_or(""), bp_out.clone());
        check_cmd.out = None;
        check_cmd.check_blueprint = true;
        let report_json = run_extract(&Config::default(), &check_cmd, true)?;
        let report: Value = serde_json::from_str(&report_json)?;
        assert_eq!(report["schema_version"], "blueprint-check/v1");
        assert_eq!(report["status"], "fail");
        assert_eq!(report["error_count"], 2);
        assert_eq!(report["warning_count"], 3);
        assert_eq!(report["beats_filled"], 2);
        assert!(bp_out.join("blueprint-check.json").is_file());
        assert!(bp_out.join("blueprint-check.md").is_file());

        check_cmd.strict = true;
        let error = run_extract(&Config::default(), &check_cmd, true)
            .expect_err("strict must fail on blocking issues");
        assert!(matches!(error, AppError::ExtractFailed { .. }));
        assert!(error.to_string().contains("--check-blueprint --strict"));
        assert!(error.to_string().contains("2 项阻断问题"));
        assert!(error.to_string().contains("blueprint-check.md"));
        assert!(bp_out.join("blueprint-check.md").is_file());

        bp["beats"][1]["new_text"] = Value::from("换成自己的案例重讲一遍");
        fs::write(&bp_path, serde_json::to_string_pretty(&bp)?)?;
        let passed = run_extract(&Config::default(), &check_cmd, true)?;
        let passed: Value = serde_json::from_str(&passed)?;
        assert_eq!(passed["status"], "pass");
        assert_eq!(passed["error_count"], 0);
        assert_eq!(passed["warning_count"], 0);
        let _ = fs::remove_dir_all(root);
        Ok(())
    }

    #[test]
    fn check_blueprint_rejects_bad_schema_strict_without_check_and_missing_file()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("extract-blueprint-check-errors")?;
        let bad = root.join("bad.json");
        create_file(&bad, "{\"schema_version\": \"unknown/v9\", \"beats\": []}")?;
        let mut cmd = base_command(bad.to_str().unwrap_or(""), root.join("out"));
        cmd.check_blueprint = true;
        let err = run_extract(&Config::default(), &cmd, false).expect_err("bad schema");
        assert!(err.to_string().contains("不支持的蓝图 schema"));

        let note = root.join("note.txt");
        create_file(&note, "普通文稿\n")?;
        let mut strict_only = base_command(note.to_str().unwrap_or(""), root.join("out2"));
        strict_only.strict = true;
        let err = run_extract(&Config::default(), &strict_only, false).expect_err("strict alone");
        assert!(
            err.to_string()
                .contains("--strict 只能与 --check-blueprint")
        );

        let mut missing = base_command(
            root.join("missing.json").to_str().unwrap_or(""),
            root.join("out3"),
        );
        missing.check_blueprint = true;
        assert!(matches!(
            run_extract(&Config::default(), &missing, false),
            Err(AppError::Io { .. })
        ));
        let _ = fs::remove_dir_all(root);
        Ok(())
    }

    #[test]
    fn export_cards_reuses_check_gate_and_feeds_moonpub_cards()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("extract-export-cards")?;
        let input = root.join("ref.srt");
        create_file(
            &input,
            "1\n00:00:00,000 --> 00:00:02,000\n大部分人做视频顺序反了\n\n\
             2\n00:00:02,000 --> 00:00:06,000\n先拆结构再填自己的素材\n\n\
             3\n00:00:06,000 --> 00:00:10,000\n今晚就试第一条\n",
        )?;
        let out = root.join("bp");
        let mut bp_cmd = base_command(input.to_str().unwrap_or(""), out.clone());
        bp_cmd.blueprint = true;
        run_extract(&Config::default(), &bp_cmd, true)?;
        let bp_path = out.join("blueprint.json");
        let mut bp: Value = serde_json::from_str(&fs::read_to_string(&bp_path)?)?;
        bp["beats"][0]["new_text"] = Value::from("用自己的故事开场");
        bp["beats"][1]["new_text"] = Value::from("把结构先拆出来再换素材");
        bp["beats"][2]["new_text"] = Value::from("今晚就试第一条");
        fs::write(&bp_path, serde_json::to_string_pretty(&bp)?)?;

        let mut cmd = base_command(bp_path.to_str().unwrap_or(""), out.clone());
        cmd.out = None;
        cmd.export_cards = true;
        cmd.declare_ai = true;
        cmd.title = Some("我的做同款卡片".to_owned());
        let json = run_extract(&Config::default(), &cmd, true)?;
        let summary: Value = serde_json::from_str(&json)?;
        assert_eq!(summary["schema_version"], "blueprint-cards-export/v1");
        assert_eq!(summary["cards_expected"], 3);
        assert_eq!(summary["declare_ai"], true);
        assert_eq!(summary["warnings"].as_array().map(Vec::len), Some(0));
        let exported = out.join("blueprint.cards-source.md");
        assert!(exported.is_file());
        assert!(out.join("blueprint-check.json").is_file());
        let source = fs::read_to_string(&exported)?;
        assert!(source.contains("title: \"我的做同款卡片\"\nai_generated: true\n"));
        assert!(source.contains(":::intro\n用自己的故事开场\n:::"));
        assert!(source.contains("## 第 2 拍\n把结构先拆出来再换素材"));

        let cards_result =
            crate::cards::generate_cards(&root, &Config::default(), &exported, false, None)?;
        assert_eq!(cards_result.card_count, 3);
        let plan = fs::read_to_string(&cards_result.card_plan_path)?;
        assert!(plan.contains("## 01 · 封面"));
        assert!(plan.contains("**02 · 第 2 拍**"));
        assert!(plan.contains("**03 · 第 3 拍**"));
        assert!(plan.contains("把结构先拆出来再换素材"));
        let _ = fs::remove_dir_all(root);
        Ok(())
    }

    #[test]
    fn export_cards_refuses_blocking_issues_and_rejects_orphan_flags()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("extract-export-cards-errors")?;
        let bp_path = root.join("blueprint.json");
        create_file(
            &bp_path,
            r#"{"schema_version":"extract-blueprint/v1","title":"测试","beats":[{"index":1,"ref_text":"原句","suggested_max_chars":20,"new_text":"加微信咨询"}]}"#,
        )?;
        let mut cmd = base_command(bp_path.to_str().unwrap_or(""), root.join("out"));
        cmd.out = None;
        cmd.export_cards = true;
        let err = run_extract(&Config::default(), &cmd, false).expect_err("blocked");
        assert!(matches!(err, AppError::ExtractFailed { .. }));
        assert!(err.to_string().contains("--export-cards 前需先消除"));
        assert!(root.join("blueprint-check.md").is_file());
        assert!(!root.join("blueprint.cards-source.md").exists());

        let note = root.join("note.txt");
        create_file(&note, "文本\n")?;
        let mut declare_only = base_command(note.to_str().unwrap_or(""), root.join("out2"));
        declare_only.declare_ai = true;
        let err = run_extract(&Config::default(), &declare_only, false).expect_err("declare");
        assert!(
            err.to_string()
                .contains("--declare-ai 只能与 --export-cards")
        );
        let mut title_only = base_command(note.to_str().unwrap_or(""), root.join("out3"));
        title_only.title = Some("标题".to_owned());
        let err = run_extract(&Config::default(), &title_only, false).expect_err("title");
        assert!(err.to_string().contains("--title 只能与 --export-cards"));
        let _ = fs::remove_dir_all(root);
        Ok(())
    }

    #[test]
    fn export_brief_reuses_check_gate_and_writes_offline_brief()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("extract-export-brief")?;
        let bp_path = root.join("blueprint.json");
        create_file(
            &bp_path,
            r#"{"schema_version":"extract-blueprint/v1","title":"参考标题","beats":[{"index":1,"ref_text":"原句不要出现","suggested_max_chars":20,"new_text":"自己的开场\n第二行"},{"index":2,"ref_text":"另一句原句","suggested_max_chars":30,"new_text":"自己的正文"}]}"#,
        )?;
        let mut cmd = base_command(bp_path.to_str().unwrap_or(""), root.join("ignored"));
        cmd.out = None;
        cmd.export_brief = true;
        cmd.title = Some("我的写作简报".to_owned());
        let json = run_extract(&Config::default(), &cmd, true)?;
        let summary: Value = serde_json::from_str(&json)?;
        assert_eq!(summary["schema_version"], "blueprint-brief-export/v1");
        assert_eq!(summary["title"], "我的写作简报");
        assert_eq!(summary["beats_total"], 2);
        assert_eq!(summary["beats_filled"], 2);
        assert_eq!(summary["warnings"].as_array().map(Vec::len), Some(0));
        let exported = root.join("blueprint.brief.md");
        assert!(exported.is_file());
        assert!(root.join("blueprint-check.json").is_file());
        let brief = fs::read_to_string(&exported)?;
        assert!(brief.starts_with("# 我的写作简报\n\n"));
        assert!(brief.contains("1. 第 1 拍（建议 ≤ 20 字）：自己的开场 第二行\n"));
        assert!(brief.contains("2. 第 2 拍（建议 ≤ 30 字）：自己的正文\n"));
        assert!(brief.contains("## 写作提醒\n"));
        assert!(!brief.contains("原句不要出现"));
        assert!(!brief.contains("另一句原句"));

        let text = run_extract(&Config::default(), &cmd, false)?;
        assert!(text.contains("brief-export: "));
        assert!(text.contains("next: moonpub draft-from-inbox "));
        let _ = fs::remove_dir_all(root);
        Ok(())
    }

    #[test]
    fn export_brief_refuses_blocking_issues_and_rejects_combined_flags()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("extract-export-brief-errors")?;
        let bp_path = root.join("blueprint.json");
        create_file(
            &bp_path,
            r#"{"schema_version":"extract-blueprint/v1","title":"测试","beats":[{"index":1,"ref_text":"原句","suggested_max_chars":20,"new_text":"加微信咨询"}]}"#,
        )?;
        let mut cmd = base_command(bp_path.to_str().unwrap_or(""), root.join("out"));
        cmd.out = None;
        cmd.export_brief = true;
        let err = run_extract(&Config::default(), &cmd, false).expect_err("blocked");
        assert!(matches!(err, AppError::ExtractFailed { .. }));
        assert!(err.to_string().contains("--export-brief 前需先消除"));
        assert!(root.join("blueprint-check.md").is_file());
        assert!(!root.join("blueprint.brief.md").exists());

        let mut declare = base_command(bp_path.to_str().unwrap_or(""), root.join("out2"));
        declare.out = None;
        declare.export_brief = true;
        declare.declare_ai = true;
        let err = run_extract(&Config::default(), &declare, false).expect_err("declare");
        assert!(
            err.to_string()
                .contains("--declare-ai 只能与 --export-cards")
        );

        let mut both = base_command(bp_path.to_str().unwrap_or(""), root.join("out3"));
        both.export_cards = true;
        both.export_brief = true;
        let err = run_extract(&Config::default(), &both, false).expect_err("both");
        assert!(
            err.to_string()
                .contains("--export-cards 与 --export-brief 不能同用")
        );

        let mut combo = base_command("blueprint.json", root.join("out4"));
        combo.export_brief = true;
        combo.contact_sheet = true;
        let err = run_extract(&Config::default(), &combo, false).expect_err("combo");
        assert!(err.to_string().contains("--export-brief 同用"));
        let _ = fs::remove_dir_all(root);
        Ok(())
    }

    #[test]
    fn contact_sheet_rejects_non_video_and_orphan_flags() -> Result<(), Box<dyn std::error::Error>>
    {
        let root = temp_root("extract-contact-sheet-errors")?;
        let note = root.join("note.txt");
        create_file(&note, "文本\n")?;
        let mut cmd = base_command(note.to_str().unwrap_or(""), root.join("out"));
        cmd.contact_sheet = true;
        let err = run_extract(&Config::default(), &cmd, false).expect_err("non-video");
        assert!(matches!(err, AppError::ExtractFailed { .. }));
        assert!(err.to_string().contains("--contact-sheet 需要本地视频输入"));
        assert!(!root.join("out").exists());

        let mut orphan = base_command(note.to_str().unwrap_or(""), root.join("out2"));
        orphan.sheet_frames = Some(9);
        let err = run_extract(&Config::default(), &orphan, false).expect_err("orphan");
        assert!(
            err.to_string()
                .contains("--sheet-frames 只能与 --contact-sheet")
        );

        let mut combo = base_command("blueprint.json", root.join("out3"));
        combo.check_blueprint = true;
        combo.contact_sheet = true;
        let err = run_extract(&Config::default(), &combo, false).expect_err("combo");
        assert!(
            err.to_string()
                .contains("不能与 --check-blueprint / --export-cards / --export-brief 同用")
        );
        let _ = fs::remove_dir_all(root);
        Ok(())
    }

    #[test]
    fn contact_sheet_flows_into_manifest_blueprint_and_readme()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("extract-contact-sheet-state")?;
        let srt = root.join("ref.srt");
        create_file(
            &srt,
            "1\n00:00:00,000 --> 00:00:04,000\n开场\n\n2\n00:00:04,000 --> 00:00:08,000\n正文\n",
        )?;
        let cmd = base_command(srt.to_str().unwrap_or(""), root.join("out"));
        let mut state = prepare_local_transcript(&cmd, &srt, "srt")?;
        state.contact_sheet = Some(pack::ContactSheetSummary {
            path: media::CONTACT_SHEET_PATH,
            index_path: media::CONTACT_SHEET_INDEX_PATH,
            frames: 9,
            columns: 3,
            rows: 3,
            interval_secs: 8.0 / 9.0,
        });
        let manifest = write_outputs(state, AiSummary::default(), CopyRiskBlock::default(), true)?;
        assert_eq!(manifest.contact_sheet.as_ref().map(|s| s.frames), Some(9));
        let out = root.join("out");
        let manifest_json = fs::read_to_string(out.join("manifest.json"))?;
        assert!(manifest_json.contains("\"contact_sheet\""));
        let blueprint_json = fs::read_to_string(out.join("blueprint.json"))?;
        assert!(blueprint_json.contains("\"visual_preview\""));
        let blueprint_md = fs::read_to_string(out.join("blueprint.md"))?;
        assert!(blueprint_md.contains("画面抽样预览"));
        assert!(blueprint_md.contains("contact-sheet.png"));
        let readme = fs::read_to_string(out.join("README.md"))?;
        assert!(readme.contains("关键帧抽样拼图"));
        let report = pack::render_report(&manifest);
        assert!(report.contains("contact_sheet: 9 frames (3x3)"));

        let plain_cmd = base_command(srt.to_str().unwrap_or(""), root.join("plain"));
        let plain_state = prepare_local_transcript(&plain_cmd, &srt, "srt")?;
        let plain_manifest = write_outputs(
            plain_state,
            AiSummary::default(),
            CopyRiskBlock::default(),
            true,
        )?;
        assert!(plain_manifest.contact_sheet.is_none());
        let plain_json = fs::read_to_string(root.join("plain/manifest.json"))?;
        assert!(!plain_json.contains("contact_sheet"));
        let plain_blueprint = fs::read_to_string(root.join("plain/blueprint.json"))?;
        assert!(!plain_blueprint.contains("visual_preview"));
        let _ = fs::remove_dir_all(root);
        Ok(())
    }

    #[test]
    fn contact_sheet_warns_when_duration_is_unknown() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("extract-contact-sheet-duration")?;
        let mut cmd = base_command("missing.mp4", root.join("out"));
        cmd.contact_sheet = true;
        let mut warnings = Vec::new();
        let sheet =
            build_contact_sheet(&cmd, &root.join("missing.mp4"), &root, None, &mut warnings);
        assert!(sheet.is_none());
        assert!(
            warnings
                .iter()
                .any(|warning| warning.contains("无法读取视频时长"))
        );
        let _ = fs::remove_dir_all(root);
        Ok(())
    }
}
