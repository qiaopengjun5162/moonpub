//! 远端/本地媒体提取：元数据、平台字幕、封面、视频/音频、ASR。
//!
//! 外部依赖全部是可选的本地 CLI：`yt-dlp`（公开链接元数据与下载）、
//! `ffmpeg`/`ffprobe`（音频转换、本地封面帧、时长探测）、`whisper-cli`
//! （用户显式提供模型时才启用的本地转写）。没有任何一步会去绕过平台水印、
//! 登录墙或访问控制；下载到的是平台公开下发的流。

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::AppError;
use crate::http_client::fetch_with_ua;

use super::tools::run_tool;
use super::transcript::{Cue, Transcript, format_stamp, parse_subtitle, read_text_lossy};

const USER_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36";
const METADATA_TIMEOUT: Duration = Duration::from_secs(90);
const SUBTITLE_TIMEOUT: Duration = Duration::from_secs(90);
const COVER_TIMEOUT: Duration = Duration::from_secs(120);
const MEDIA_TIMEOUT: Duration = Duration::from_secs(900);
const FFMPEG_TIMEOUT: Duration = Duration::from_secs(600);
const SHEET_TIMEOUT: Duration = Duration::from_secs(120);
const PROBE_TIMEOUT: Duration = Duration::from_secs(30);
const WHISPER_TIMEOUT: Duration = Duration::from_secs(3600);
const HTTP_TIMEOUT: Duration = Duration::from_secs(30);

pub(crate) const CONTACT_SHEET_DEFAULT_FRAMES: usize = 9;
pub(crate) const CONTACT_SHEET_MAX_FRAMES: usize = 16;
pub(crate) const CONTACT_SHEET_PATH: &str = "contact-sheet.png";
pub(crate) const CONTACT_SHEET_INDEX_PATH: &str = "contact-sheet.md";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct SubtitleLangs {
    pub manual: Vec<String>,
    pub automatic: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct RemoteMeta {
    pub title: String,
    pub author: Option<String>,
    pub description: Option<String>,
    pub duration_secs: Option<f64>,
    pub source_url: String,
    pub extractor: Option<String>,
    pub video_id: Option<String>,
    pub tags: Vec<String>,
    pub upload_date: Option<String>,
    pub thumbnail: Option<String>,
    pub subtitle_langs: SubtitleLangs,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SubtitlePick {
    pub lang: String,
    pub automatic: bool,
}

/// 拉取公开链接的规范化元数据（不保存 yt-dlp 原始 formats 表：里面含临时签名 URL）。
pub(crate) fn fetch_remote_metadata(url: &str) -> Result<RemoteMeta, AppError> {
    let args = vec![
        arg("-J"),
        arg("--no-playlist"),
        arg("--no-warnings"),
        arg("--skip-download"),
        arg(url),
    ];
    let output = run_tool("yt-dlp", &args, METADATA_TIMEOUT);
    ensure_tool_ok(
        &output,
        "yt-dlp",
        "读取链接元数据",
        metadata_failure_hint(&output),
    )?;
    let text = output.stdout_text();
    let value = parse_json_output(&text).ok_or_else(|| {
        extract_error(
            &format!(
                "yt-dlp 返回的不是可解析的 JSON：{}",
                preview_chars(text.trim(), 160)
            ),
            "确认链接可公开访问，并升级 yt-dlp 后重试",
        )
    })?;
    remote_from_json(&value, url)
}

fn remote_from_json(value: &Value, url: &str) -> Result<RemoteMeta, AppError> {
    let object = value.as_object().ok_or_else(|| {
        extract_error(
            "yt-dlp 元数据不是 JSON 对象",
            "确认链接指向一个公开的视频/图文",
        )
    })?;
    let id = string_field(object.get("id"));
    let title = string_field(object.get("title"))
        .or_else(|| string_field(object.get("fulltitle")))
        .or_else(|| id.clone())
        .unwrap_or_else(|| "untitled".to_owned());
    let author = string_field(object.get("uploader"))
        .or_else(|| string_field(object.get("channel")))
        .or_else(|| string_field(object.get("creator")));
    let duration_secs = object
        .get("duration")
        .and_then(|value| value.as_f64().or_else(|| value.as_u64().map(|n| n as f64)));
    let source_url = string_field(object.get("webpage_url"))
        .or_else(|| string_field(object.get("original_url")))
        .unwrap_or_else(|| url.to_owned());
    let extractor =
        string_field(object.get("extractor_key")).or_else(|| string_field(object.get("extractor")));
    let tags = string_list(object.get("tags"));
    let upload_date = string_field(object.get("upload_date"));
    let thumbnail = object
        .get("thumbnail")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .or_else(|| thumbnail_from_list(object.get("thumbnails")));
    let subtitle_langs = SubtitleLangs {
        manual: sorted_keys(object.get("subtitles")),
        automatic: sorted_keys(object.get("automatic_captions")),
    };
    Ok(RemoteMeta {
        title,
        author,
        description: string_field(object.get("description")),
        duration_secs,
        source_url,
        extractor,
        video_id: id,
        tags,
        upload_date,
        thumbnail,
        subtitle_langs,
    })
}

fn thumbnail_from_list(value: Option<&Value>) -> Option<String> {
    let list = value?.as_array()?;
    list.iter()
        .rev()
        .filter_map(|entry| entry.get("url").and_then(Value::as_str))
        .find(|url| !url.trim().is_empty())
        .map(str::to_owned)
}

fn sorted_keys(value: Option<&Value>) -> Vec<String> {
    let Some(map) = value.and_then(Value::as_object) else {
        return Vec::new();
    };
    let mut keys: Vec<String> = map
        .keys()
        .filter(|key| !key.trim().is_empty())
        .cloned()
        .collect();
    keys.sort();
    keys
}

fn string_field(value: Option<&Value>) -> Option<String> {
    value
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

fn string_list(value: Option<&Value>) -> Vec<String> {
    let Some(list) = value.and_then(Value::as_array) else {
        return Vec::new();
    };
    list.iter()
        .filter_map(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
        .collect()
}

fn parse_json_output(text: &str) -> Option<Value> {
    let trimmed = text.trim_start_matches('\u{feff}').trim();
    if let Ok(value) = serde_json::from_str::<Value>(trimmed) {
        return Some(value);
    }
    trimmed
        .lines()
        .rev()
        .filter(|line| line.trim_start().starts_with('{'))
        .find_map(|line| serde_json::from_str::<Value>(line.trim()).ok())
}

pub(crate) fn platform_for(extractor: Option<&str>, url: &str) -> String {
    let source = extractor.unwrap_or("").to_ascii_lowercase();
    let mapped = map_platform_name(&source);
    if mapped != "unknown" {
        return mapped.to_owned();
    }
    let from_url = map_platform_name(&url.to_ascii_lowercase());
    if from_url != "unknown" {
        return from_url.to_owned();
    }
    if source.is_empty() {
        "unknown".to_owned()
    } else {
        source
    }
}

fn map_platform_name(haystack: &str) -> &'static str {
    let rules: &[(&str, &str)] = &[
        ("douyin", "douyin"),
        ("xiaohongshu", "xiaohongshu"),
        ("xhslink", "xiaohongshu"),
        ("bilibili", "bilibili"),
        ("b23.tv", "bilibili"),
        ("youtube", "youtube"),
        ("youtu.be", "youtube"),
        ("tiktok", "tiktok"),
        ("kuaishou", "kuaishou"),
        ("channels.weixin", "wechat-channels"),
        ("weixin", "wechat-channels"),
        ("twitter", "x"),
        ("x.com", "x"),
    ];
    for (needle, name) in rules {
        if haystack.contains(needle) {
            return name;
        }
    }
    "unknown"
}

/// 选择字幕语言：用户显式 `--lang` 时只接受命中该语言的轨道（手工字幕优先于自动字幕），
/// 没给时按中文优先、英文其次、任意轨兜底。
pub(crate) fn choose_subtitle(
    manual: &[String],
    automatic: &[String],
    preferred: Option<&str>,
) -> Option<SubtitlePick> {
    if let Some(preferred) = preferred {
        return pick_by_preference(manual, automatic, preferred);
    }
    for pref in ["zh-hans", "zh-cn", "zh", "zh-hant", "zh-tw", "en"] {
        if let Some(pick) = pick_by_preference(manual, automatic, pref) {
            return Some(pick);
        }
    }
    manual
        .first()
        .map(|lang| SubtitlePick {
            lang: lang.clone(),
            automatic: false,
        })
        .or_else(|| {
            automatic.first().map(|lang| SubtitlePick {
                lang: lang.clone(),
                automatic: true,
            })
        })
}

fn pick_by_preference(
    manual: &[String],
    automatic: &[String],
    preferred: &str,
) -> Option<SubtitlePick> {
    let manual_best = best_lang_match(manual, preferred);
    if let Some(lang) = manual_best {
        return Some(SubtitlePick {
            lang: lang.to_owned(),
            automatic: false,
        });
    }
    best_lang_match(automatic, preferred).map(|lang| SubtitlePick {
        lang: lang.to_owned(),
        automatic: true,
    })
}

fn best_lang_match<'a>(keys: &'a [String], preferred: &str) -> Option<&'a str> {
    keys.iter()
        .filter_map(|key| lang_score(key, preferred).map(|score| (score, key.as_str())))
        .min_by_key(|(score, _)| *score)
        .map(|(_, key)| key)
}

fn lang_score(key: &str, preferred: &str) -> Option<u8> {
    let key = key.to_ascii_lowercase();
    let pref = preferred.to_ascii_lowercase();
    if pref.is_empty() {
        return None;
    }
    if key == pref {
        return Some(0);
    }
    if key.starts_with(&format!("{pref}-")) || key.starts_with(&format!("{pref}_")) {
        return Some(1);
    }
    if pref == "zh" && (key.contains("zh") || key == "cmn" || key.starts_with("cmn-")) {
        return Some(2);
    }
    if key.split(['-', '_']).any(|part| part == pref) {
        return Some(3);
    }
    if key.contains(&pref) {
        return Some(4);
    }
    None
}

/// 下载平台字幕并解析成时间轴文稿；失败只记 warning，不阻断元数据/封面。
pub(crate) fn fetch_subtitle(
    url: &str,
    pick: &SubtitlePick,
    tmp: &Path,
    warnings: &mut Vec<String>,
) -> Option<Transcript> {
    let template = tmp.join("sub.%(ext)s");
    let mut args: Vec<OsString> = vec![
        arg("--no-playlist"),
        arg("--skip-download"),
        arg("--no-warnings"),
        arg("--write-subs"),
    ];
    if pick.automatic {
        args.push(arg("--write-auto-subs"));
    }
    args.extend([
        arg("--sub-langs"),
        arg(&pick.lang),
        arg("--sub-format"),
        arg("vtt/srt/best"),
        arg("-o"),
        arg(template.as_os_str()),
        arg(url),
    ]);
    let output = run_tool("yt-dlp", &args, SUBTITLE_TIMEOUT);
    if !output.success {
        let reason = if output.missing {
            "yt-dlp 不可用".to_owned()
        } else if output.timed_out {
            "下载字幕超时".to_owned()
        } else {
            output.stderr_tail(200)
        };
        warnings.push(format!("平台字幕（{}）未取到：{reason}", pick.lang));
        return None;
    }
    let Some(file) = find_prefixed_file(tmp, "sub.") else {
        warnings.push(format!("平台字幕（{}）未返回 vtt/srt 文件", pick.lang));
        return None;
    };
    let text = match read_text_lossy(&file) {
        Ok(text) => text,
        Err(error) => {
            warnings.push(format!("读取平台字幕失败：{error}"));
            return None;
        }
    };
    let transcript = parse_subtitle(&text, "platform-subtitle", Some(pick.lang.clone()));
    if transcript.cues.is_empty() {
        warnings.push(format!("平台字幕（{}）内容为空", pick.lang));
        return None;
    }
    Some(transcript)
}

/// 获取封面：先试元数据里的缩略图 URL，失败再用 yt-dlp 写缩略图。
pub(crate) fn download_cover(
    url: &str,
    meta: &RemoteMeta,
    tmp: &Path,
    dest_dir: &Path,
    warnings: &mut Vec<String>,
) -> Option<PathBuf> {
    if let Some(thumbnail) = meta.thumbnail.as_deref() {
        match fetch_with_ua(thumbnail, USER_AGENT, None, HTTP_TIMEOUT) {
            Ok(result) if !result.truncated => {
                if let Some(ext) = image_ext(&result.body) {
                    let dest = dest_dir.join(format!("cover.{ext}"));
                    if let Err(error) = fs::write(&dest, &result.body) {
                        warnings.push(format!("封面写入失败：{error}"));
                    } else {
                        return Some(dest);
                    }
                } else {
                    warnings.push("缩略图响应不是可识别的图片格式".to_owned());
                }
            }
            Ok(_) => warnings.push("缩略图超过 8 MiB 上限，已跳过".to_owned()),
            Err(error) => warnings.push(format!("缩略图下载失败：{error}")),
        }
    }
    let template = tmp.join("cover.%(ext)s");
    let args: Vec<OsString> = vec![
        arg("--no-playlist"),
        arg("--skip-download"),
        arg("--no-warnings"),
        arg("--write-thumbnail"),
        arg("-o"),
        arg(template.as_os_str()),
        arg(url),
    ];
    let output = run_tool("yt-dlp", &args, COVER_TIMEOUT);
    if !output.success {
        warnings.push(format!(
            "备用封面下载失败：{}",
            if output.timed_out {
                "超时".to_owned()
            } else {
                output.stderr_tail(160)
            }
        ));
        return None;
    }
    let Some(source) = find_prefixed_file(tmp, "cover.") else {
        warnings.push("yt-dlp 没有返回缩略图文件".to_owned());
        return None;
    };
    let Ok(bytes) = fs::read(&source) else {
        warnings.push("读取下载的缩略图失败".to_owned());
        return None;
    };
    let Some(ext) = image_ext(&bytes) else {
        warnings.push("yt-dlp 返回的缩略图格式无法识别".to_owned());
        return None;
    };
    let dest = dest_dir.join(format!("cover.{ext}"));
    if let Err(error) = fs::write(&dest, &bytes) {
        warnings.push(format!("封面写入失败：{error}"));
        return None;
    }
    Some(dest)
}

pub(crate) fn image_ext(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("jpg")
    } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("webp")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("gif")
    } else {
        None
    }
}

pub(crate) fn download_video(url: &str, tmp: &Path, out_dir: &Path) -> Result<PathBuf, AppError> {
    let template = tmp.join("video.%(ext)s");
    let args: Vec<OsString> = vec![
        arg("--no-playlist"),
        arg("--no-warnings"),
        arg("-f"),
        arg("bv*+ba/b"),
        arg("--merge-output-format"),
        arg("mp4"),
        arg("-o"),
        arg(template.as_os_str()),
        arg(url),
    ];
    let output = run_tool("yt-dlp", &args, MEDIA_TIMEOUT);
    ensure_tool_ok(
        &output,
        "yt-dlp",
        "下载视频",
        "确认链接可公开访问、升级 yt-dlp，并安装 ffmpeg 以合并音视频流",
    )?;
    let Some(source) = find_prefixed_file(tmp, "video.") else {
        return Err(extract_error(
            "yt-dlp 完成后没有找到视频文件",
            "重试或检查 yt-dlp 的输出中是否包含错误",
        ));
    };
    let ext = source
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("mp4")
        .to_ascii_lowercase();
    let dest = out_dir.join(format!("video.{ext}"));
    place_file(&source, &dest)?;
    Ok(dest)
}

pub(crate) fn download_audio(url: &str, tmp: &Path, out_dir: &Path) -> Result<PathBuf, AppError> {
    let template = tmp.join("audio.%(ext)s");
    let args: Vec<OsString> = vec![
        arg("--no-playlist"),
        arg("--no-warnings"),
        arg("-f"),
        arg("ba/b"),
        arg("-o"),
        arg(template.as_os_str()),
        arg(url),
    ];
    let output = run_tool("yt-dlp", &args, MEDIA_TIMEOUT);
    ensure_tool_ok(
        &output,
        "yt-dlp",
        "下载音频",
        "确认链接可公开访问并升级 yt-dlp 后重试",
    )?;
    let Some(source) = find_prefixed_file(tmp, "audio.") else {
        return Err(extract_error(
            "yt-dlp 完成后没有找到音频文件",
            "重试或检查 yt-dlp 的输出中是否包含错误",
        ));
    };
    let ext = source
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("m4a")
        .to_ascii_lowercase();
    let dest = out_dir.join(format!("audio.{ext}"));
    place_file(&source, &dest)?;
    Ok(dest)
}

/// 用 ffmpeg 从视频里抽音轨为 mp3（原音频内容，不下载第二遍）。
pub(crate) fn extract_audio_from(media: &Path, out_dir: &Path) -> Result<PathBuf, AppError> {
    let dest = out_dir.join("audio.mp3");
    let args: Vec<OsString> = vec![
        arg("-y"),
        arg("-hide_banner"),
        arg("-loglevel"),
        arg("error"),
        arg("-i"),
        arg(media.as_os_str()),
        arg("-vn"),
        arg("-c:a"),
        arg("libmp3lame"),
        arg("-q:a"),
        arg("2"),
        arg(dest.as_os_str()),
    ];
    let output = run_tool("ffmpeg", &args, FFMPEG_TIMEOUT);
    ensure_tool_ok(
        &output,
        "ffmpeg",
        "抽取音频",
        "安装 ffmpeg（brew install ffmpeg）后重试",
    )?;
    if !dest.is_file() {
        return Err(extract_error(
            "ffmpeg 完成但没有生成 audio.mp3",
            "检查源媒体是否含音轨，或安装带 libmp3lame 的 ffmpeg",
        ));
    }
    Ok(dest)
}

/// 本地视频抽一帧当封面；1 秒处失败时退回第一帧。
pub(crate) fn extract_cover_frame(video: &Path, out_dir: &Path) -> Result<PathBuf, String> {
    let dest = out_dir.join("cover.jpg");
    let mut last_error = String::new();
    for seek in ["1", "0"] {
        let args: Vec<OsString> = vec![
            arg("-y"),
            arg("-hide_banner"),
            arg("-loglevel"),
            arg("error"),
            arg("-ss"),
            arg(seek),
            arg("-i"),
            arg(video.as_os_str()),
            arg("-frames:v"),
            arg("1"),
            arg("-q:v"),
            arg("2"),
            arg(dest.as_os_str()),
        ];
        let output = run_tool("ffmpeg", &args, FFMPEG_TIMEOUT);
        if output.success && dest.is_file() {
            return Ok(dest);
        }
        last_error = if output.missing {
            "ffmpeg 不在 PATH".to_owned()
        } else if output.timed_out {
            "ffmpeg 超时".to_owned()
        } else {
            output.stderr_tail(160)
        };
        if output.missing {
            break;
        }
    }
    Err(last_error)
}

pub(crate) fn probe_duration(path: &Path) -> Option<f64> {
    let args: Vec<OsString> = vec![
        arg("-v"),
        arg("error"),
        arg("-show_entries"),
        arg("format=duration"),
        arg("-of"),
        arg("default=nw=1:nk=1"),
        arg(path.as_os_str()),
    ];
    let output = run_tool("ffprobe", &args, PROBE_TIMEOUT);
    if !output.success {
        return None;
    }
    output
        .stdout_text()
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|secs| secs.is_finite())
}

/// 关键帧拼图网格：取接近正方形的列数，剩余格数由 `rows` 补齐（ffmpeg tile 会留白）。
pub(crate) fn contact_sheet_grid(frames: usize) -> (usize, usize) {
    let frames = frames.max(1);
    let columns = (frames as f64).sqrt().ceil() as usize;
    (columns, frames.div_ceil(columns))
}

/// 等间隔抽样时间点：从片头起每 `duration / frames` 秒取一帧（与 ffmpeg fps 过滤近似对齐）。
pub(crate) fn contact_sheet_times(duration: f64, frames: usize) -> Vec<f64> {
    let frames = frames.max(1);
    if !duration.is_finite() || duration <= 0.0 {
        return vec![0.0; frames];
    }
    let interval = duration / frames as f64;
    let last = (duration - 0.001).max(0.0);
    (0..frames)
        .map(|i| (i as f64 * interval).min(last))
        .collect()
}

/// 用 ffmpeg 把等间隔抽样帧拼成一张 tile 预览图；只读本地视频，不做任何去水印/访问控制绕过。
pub(crate) fn extract_contact_sheet(
    video: &Path,
    out_dir: &Path,
    duration: f64,
    frames: usize,
) -> Result<PathBuf, String> {
    let frames = frames.clamp(1, CONTACT_SHEET_MAX_FRAMES);
    let (columns, rows) = contact_sheet_grid(frames);
    let interval = (duration / frames as f64).max(0.05);
    let filter = format!(
        "fps={:.6},scale=320:-2,tile={columns}x{rows}:padding=6:margin=6:color=white",
        1.0 / interval
    );
    let dest = out_dir.join(CONTACT_SHEET_PATH);
    let args: Vec<OsString> = vec![
        arg("-y"),
        arg("-hide_banner"),
        arg("-loglevel"),
        arg("error"),
        arg("-i"),
        arg(video.as_os_str()),
        arg("-vf"),
        arg(filter),
        arg("-frames:v"),
        arg("1"),
        arg(dest.as_os_str()),
    ];
    let output = run_tool("ffmpeg", &args, SHEET_TIMEOUT);
    if output.success && dest.is_file() {
        return Ok(dest);
    }
    if output.missing {
        return Err("ffmpeg 不在 PATH".to_owned());
    }
    if output.timed_out {
        return Err("ffmpeg 超时".to_owned());
    }
    let stderr = output.stderr_tail(160);
    if stderr.is_empty() {
        Err("ffmpeg 完成但没有生成 contact-sheet.png".to_owned())
    } else {
        Err(stderr)
    }
}

/// 拼图索引：列出每格约时间点，方便人工对照节拍槽位填 `not_recovered` 画面分镜。
pub(crate) fn render_contact_sheet_index(
    video_label: &str,
    duration: f64,
    frames: usize,
    columns: usize,
    rows: usize,
) -> String {
    let frames = frames.max(1);
    let interval = duration / frames as f64;
    let mut out = String::from("# 关键帧抽样拼图\n\n");
    out.push_str(
        "> 由 `moonpub extract --contact-sheet` 在本地用 ffmpeg 生成，只用于人工核对画面分镜与节奏；\n> 抽样帧不等于逐帧镜头/转场识别，也不去水印、不绕过访问控制。\n\n",
    );
    out.push_str(&format!("- 视频：`{video_label}`\n"));
    out.push_str(&format!("- 时长：{duration:.1} 秒\n"));
    out.push_str(&format!(
        "- 拼图：`{CONTACT_SHEET_PATH}`（{columns}×{rows}，共 {frames} 帧，约每 {interval:.2} 秒 1 帧）\n\n"
    ));
    out.push_str("| 格 | 约时间点 | 对应画面（人工填写） |\n");
    out.push_str("| --- | --- | --- |\n");
    for (index, secs) in contact_sheet_times(duration, frames).iter().enumerate() {
        out.push_str(&format!("| {} | {} |  |\n", index + 1, format_stamp(*secs)));
    }
    out
}

/// 本地/远端媒体转写：ffmpeg 抽 16k 单声道 wav → whisper-cli JSON → 时间轴文稿。
pub(crate) fn transcribe_with_whisper(
    media: &Path,
    model: &Path,
    lang: Option<&str>,
    bin: Option<&Path>,
    tmp: &Path,
) -> Result<Transcript, AppError> {
    if !model.is_file() {
        return Err(extract_error(
            &format!("whisper 模型不存在：{}", model.display()),
            "传入 --whisper-model <ggml.bin 路径>，或设置 WHISPER_MODEL",
        ));
    }
    let wav = tmp.join("asr.wav");
    let ffmpeg_args: Vec<OsString> = vec![
        arg("-y"),
        arg("-hide_banner"),
        arg("-loglevel"),
        arg("error"),
        arg("-i"),
        arg(media.as_os_str()),
        arg("-vn"),
        arg("-ac"),
        arg("1"),
        arg("-ar"),
        arg("16000"),
        arg("-c:a"),
        arg("pcm_s16le"),
        arg(wav.as_os_str()),
    ];
    let converted = run_tool("ffmpeg", &ffmpeg_args, FFMPEG_TIMEOUT);
    ensure_tool_ok(
        &converted,
        "ffmpeg",
        "为转写准备音频",
        "安装 ffmpeg（brew install ffmpeg）后重试",
    )?;

    let prefix = tmp.join("whisper");
    let whisper_bin = bin.unwrap_or_else(|| Path::new("whisper-cli"));
    let args: Vec<OsString> = vec![
        arg("-m"),
        arg(model.as_os_str()),
        arg("-f"),
        arg(wav.as_os_str()),
        arg("-l"),
        arg(lang.unwrap_or("auto")),
        arg("-oj"),
        arg("-of"),
        arg(prefix.as_os_str()),
    ];
    let output = run_tool(whisper_bin, &args, WHISPER_TIMEOUT);
    ensure_tool_ok(
        &output,
        "whisper-cli",
        "转写音频",
        "安装 whisper.cpp 的 whisper-cli（或用 --whisper-bin 指定路径），并确认模型可用于该语言",
    )?;
    let json_path = prefix.with_extension("json");
    let raw = read_text_lossy(&json_path).map_err(|error| {
        extract_error(
            &format!(
                "whisper-cli 没有写出 JSON（{}）：{error}",
                json_path.display()
            ),
            "确认 --whisper-bin 指向 whisper.cpp 的 whisper-cli（支持 -oj -of）",
        )
    })?;
    let value: Value = serde_json::from_str(&raw).map_err(|error| {
        extract_error(
            &format!("解析 whisper JSON 失败：{error}"),
            "确认 whisper-cli 版本与 -oj 输出格式",
        )
    })?;
    let cues = parse_whisper_json(&value);
    if cues.is_empty() {
        return Err(extract_error(
            "whisper 转写结果为空",
            "检查音频是否含人声，或换用更大的模型",
        ));
    }
    let detected = value
        .get("result")
        .and_then(|result| result.get("language"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    Ok(Transcript {
        cues,
        source: "whisper".to_owned(),
        lang: detected
            .or_else(|| lang.map(str::to_owned))
            .or_else(|| Some("auto".to_owned())),
    })
}

pub(crate) fn parse_whisper_json(value: &Value) -> Vec<Cue> {
    let mut cues = Vec::new();
    if let Some(items) = value.get("transcription").and_then(Value::as_array) {
        for item in items {
            let text = normalize_whisper_text(item.get("text"));
            if text.is_empty() {
                continue;
            }
            let offsets = item.get("offsets");
            let secs = offsets
                .and_then(|offsets| offsets.get("from"))
                .and_then(Value::as_f64)
                .map(|ms| ms / 1000.0);
            let end_secs = offsets
                .and_then(|offsets| offsets.get("to"))
                .and_then(Value::as_f64)
                .map(|ms| ms / 1000.0);
            cues.push(Cue {
                secs,
                end_secs,
                text,
            });
        }
    }
    if cues.is_empty()
        && let Some(items) = value.get("segments").and_then(Value::as_array)
    {
        for item in items {
            let text = normalize_whisper_text(item.get("text"));
            if text.is_empty() {
                continue;
            }
            let secs = item.get("start").and_then(Value::as_f64);
            let end_secs = item.get("end").and_then(Value::as_f64);
            cues.push(Cue {
                secs,
                end_secs,
                text,
            });
        }
    }
    cues
}

fn normalize_whisper_text(value: Option<&Value>) -> String {
    let Some(text) = value.and_then(Value::as_str) else {
        return String::new();
    };
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn find_prefixed_file(dir: &Path, prefix: &str) -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_file()
                && path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.starts_with(prefix) && !name.ends_with(".part"))
        })
        .collect();
    candidates.sort();
    candidates.into_iter().next()
}

fn place_file(source: &Path, dest: &Path) -> Result<(), AppError> {
    if source == dest {
        return Ok(());
    }
    match fs::rename(source, dest) {
        Ok(()) => Ok(()),
        Err(_) => {
            fs::copy(source, dest).map_err(|source_error| AppError::Io {
                path: dest.to_path_buf(),
                source: source_error,
            })?;
            let _ = fs::remove_file(source);
            Ok(())
        }
    }
}

fn metadata_failure_hint(output: &super::tools::ToolOutput) -> &'static str {
    if output.missing {
        return "安装 yt-dlp（brew install yt-dlp）后重试";
    }
    if output.timed_out {
        return "检查网络或代理后重试，或换一个可公开访问的链接";
    }
    let stderr = output.stderr.to_ascii_lowercase();
    if stderr.contains("no video could be found") || stderr.contains("no video formats found") {
        return "该链接没有可提取的公开视频（纯文字或图片推文不在视频提取范围）；可改用本地图片/文稿，或换公开视频/音频链接";
    }
    if stderr.contains("unsupported url") {
        return "当前 yt-dlp 不支持该链接；确认是公开视频/音频链接，或改用本地图片/文稿";
    }
    "确认链接可公开访问且包含视频/音频；必要时升级 yt-dlp 后重试"
}

fn ensure_tool_ok(
    output: &super::tools::ToolOutput,
    program: &str,
    action: &str,
    hint: &str,
) -> Result<(), AppError> {
    if output.success {
        return Ok(());
    }
    let message = if output.missing {
        format!("找不到外部工具 `{program}`，无法{action}")
    } else if output.timed_out {
        format!("{program} {action}超时")
    } else {
        let detail = output.stderr_tail(220);
        if detail.is_empty() {
            format!("{program} {action}失败（无 stderr 输出）")
        } else {
            format!("{program} {action}失败：{detail}")
        }
    };
    Err(extract_error(&message, hint))
}

fn extract_error(message: &str, hint: &str) -> AppError {
    AppError::ExtractFailed {
        message: message.to_owned(),
        hint: hint.to_owned(),
    }
}

fn arg(value: impl AsRef<std::ffi::OsStr>) -> OsString {
    value.as_ref().to_os_string()
}

fn preview_chars(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_platforms_from_extractor_and_url() {
        assert_eq!(platform_for(Some("Douyin"), "https://x"), "douyin");
        assert_eq!(platform_for(Some("BiliBili"), "https://x"), "bilibili");
        assert_eq!(platform_for(Some("Youtube"), "https://x"), "youtube");
        assert_eq!(
            platform_for(Some("XiaoHongShu"), "https://x"),
            "xiaohongshu"
        );
        assert_eq!(platform_for(None, "https://v.douyin.com/abc"), "douyin");
        assert_eq!(
            platform_for(None, "https://www.bilibili.com/video/BV1"),
            "bilibili"
        );
        assert_eq!(
            platform_for(Some("Custom"), "https://example.com"),
            "custom"
        );
        assert_eq!(platform_for(None, "https://example.com"), "unknown");
    }

    #[test]
    fn chooses_chinese_subtitle_before_english() {
        let manual = vec!["en".to_owned()];
        let auto = vec!["ai-zh".to_owned(), "en".to_owned()];
        let pick = choose_subtitle(&manual, &auto, None).expect("should pick");
        assert_eq!(pick.lang, "ai-zh");
        assert!(pick.automatic);
    }

    #[test]
    fn explicit_language_prefers_manual_then_auto() {
        let manual = vec!["en-US".to_owned(), "zh-Hans".to_owned()];
        let auto = vec!["zh".to_owned()];
        let pick = choose_subtitle(&manual, &auto, Some("zh")).expect("should pick");
        assert_eq!(pick.lang, "zh-Hans");
        assert!(!pick.automatic);
        let pick = choose_subtitle(&manual, &auto, Some("en")).expect("should pick");
        assert_eq!(pick.lang, "en-US");
        assert!(choose_subtitle(&manual, &auto, Some("ja")).is_none());
    }

    #[test]
    fn parses_metadata_json_and_ignores_raw_formats() {
        let value = serde_json::json!({
            "id": "123",
            "title": "标题",
            "uploader": "作者",
            "duration": 12.5,
            "webpage_url": "https://v.douyin.com/abc",
            "extractor_key": "Douyin",
            "tags": ["a", " ", "b"],
            "thumbnail": "https://example.com/t.jpg",
            "subtitles": {"zh-Hans": [{"ext": "vtt", "url": "https://secret"}]},
            "automatic_captions": {"ai-zh": [{"ext": "vtt", "url": "https://secret"}]},
            "formats": [{"url": "https://signed.example/video"}]
        });
        let meta = remote_from_json(&value, "https://v.douyin.com/abc").expect("parse");
        assert_eq!(meta.title, "标题");
        assert_eq!(meta.author.as_deref(), Some("作者"));
        assert_eq!(meta.duration_secs, Some(12.5));
        assert_eq!(meta.tags, vec!["a", "b"]);
        assert_eq!(meta.subtitle_langs.manual, vec!["zh-Hans"]);
        assert_eq!(meta.subtitle_langs.automatic, vec!["ai-zh"]);
        let serialized = serde_json::to_string(&meta).expect("serialize");
        assert!(!serialized.contains("signed.example"));
    }

    #[test]
    fn parses_json_output_with_prefixed_log_lines() {
        let text = "WARNING: something\n{\"title\":\"ok\"}\n";
        let value = parse_json_output(text).expect("json");
        assert_eq!(value["title"], "ok");
    }

    #[test]
    fn detects_image_magic_bytes() {
        assert_eq!(image_ext(&[0xff, 0xd8, 0xff, 0xe0]), Some("jpg"));
        assert_eq!(image_ext(b"\x89PNG\r\n\x1a\nrest"), Some("png"));
        assert_eq!(image_ext(b"RIFF1234WEBPrest"), Some("webp"));
        assert_eq!(image_ext(b"GIF89a"), Some("gif"));
        assert_eq!(image_ext(b"not an image"), None);
    }

    #[test]
    fn parses_whisper_transcription_offsets() {
        let value = serde_json::json!({
            "result": {"language": "zh"},
            "transcription": [
                {"offsets": {"from": 0, "to": 1200}, "text": " 你好 世界 "},
                {"offsets": {"from": 1200, "to": 2400}, "text": ""}
            ]
        });
        let cues = parse_whisper_json(&value);
        assert_eq!(cues.len(), 1);
        assert_eq!(cues[0].secs, Some(0.0));
        assert_eq!(cues[0].end_secs, Some(1.2));
        assert_eq!(cues[0].text, "你好 世界");
    }

    #[test]
    fn parses_whisper_segments_fallback() {
        let value = serde_json::json!({
            "segments": [{"start": 1.5, "end": 2.5, "text": "second format"}]
        });
        let cues = parse_whisper_json(&value);
        assert_eq!(cues[0].secs, Some(1.5));
        assert_eq!(cues[0].end_secs, Some(2.5));
        assert_eq!(cues[0].text, "second format");
    }

    #[test]
    fn metadata_failure_hint_names_no_video_and_missing_tool() {
        let no_video = crate::extract::tools::ToolOutput {
            stderr: "ERROR: [twitter] 123: No video could be found in this tweet".to_owned(),
            ..Default::default()
        };
        assert!(metadata_failure_hint(&no_video).contains("没有可提取的公开视频"));
        let missing = crate::extract::tools::ToolOutput {
            missing: true,
            ..Default::default()
        };
        assert!(metadata_failure_hint(&missing).contains("brew install yt-dlp"));
        let unsupported = crate::extract::tools::ToolOutput {
            stderr: "ERROR: Unsupported URL: https://example.com/page".to_owned(),
            ..Default::default()
        };
        assert!(metadata_failure_hint(&unsupported).contains("不支持该链接"));
    }

    #[test]
    fn contact_sheet_grid_keeps_near_square_layout() {
        assert_eq!(contact_sheet_grid(1), (1, 1));
        assert_eq!(contact_sheet_grid(4), (2, 2));
        assert_eq!(contact_sheet_grid(6), (3, 2));
        assert_eq!(contact_sheet_grid(8), (3, 3));
        assert_eq!(contact_sheet_grid(9), (3, 3));
        assert_eq!(contact_sheet_grid(12), (4, 3));
        assert_eq!(contact_sheet_grid(16), (4, 4));
    }

    #[test]
    fn contact_sheet_times_stay_inside_duration_and_are_evenly_spaced() {
        let times = contact_sheet_times(10.0, 9);
        assert_eq!(times.len(), 9);
        assert_eq!(times[0], 0.0);
        assert!(times.windows(2).all(|pair| pair[1] > pair[0]));
        assert!((times[1] - 10.0 / 9.0).abs() < 1e-9);
        assert!(times.last().is_some_and(|last| *last < 10.0));
        assert_eq!(contact_sheet_times(0.0, 4), vec![0.0; 4]);
        assert_eq!(contact_sheet_times(f64::NAN, 2), vec![0.0; 2]);
    }

    #[test]
    fn contact_sheet_index_lists_grid_and_timestamps() {
        let markdown = render_contact_sheet_index("demo.mp4", 10.0, 9, 3, 3);
        assert!(markdown.contains("demo.mp4"));
        assert!(markdown.contains("contact-sheet.png"));
        assert!(markdown.contains("3×3"));
        assert!(markdown.contains("共 9 帧"));
        assert!(markdown.contains("| 1 | 00:00 |"));
        assert!(markdown.contains("| 9 | 00:08 |"));
        assert!(markdown.contains("不去水印"));
        assert!(markdown.contains("不绕过访问控制"));
        assert!(markdown.contains("逐帧"));
    }
}
