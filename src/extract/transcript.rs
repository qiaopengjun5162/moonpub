//! 字幕/文稿解析：WebVTT、SRT 与纯文本 → 带时间戳或不带时间戳的 `Cue`。
//!
//! 纯函数，不联网、不调外部工具。输出格式与 `bili subtitle` 对齐：有时间的行写成
//! `[mm:ss] 文本`（超过一小时写 `[h:mm:ss]`），这样 `radar::opening_hooks` 那套
//! 本地规则能直接读，不需要另写一份开场钩子判定。

use std::fs;
use std::path::Path;

use crate::error::AppError;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Cue {
    pub secs: Option<f64>,
    /// 字幕或 whisper 分段自带的结束秒；纯文本 `[mm:ss]` 文稿没有结束标签，为 `None`。
    pub end_secs: Option<f64>,
    pub text: String,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Transcript {
    pub cues: Vec<Cue>,
    /// `platform-subtitle` / `whisper` / `local-transcript` / `description`
    pub source: String,
    pub lang: Option<String>,
}

impl Transcript {
    pub(crate) fn timestamped_markdown(&self) -> String {
        let mut out = String::new();
        for cue in &self.cues {
            match cue.secs {
                Some(secs) => {
                    out.push_str(&format!("[{}] {}\n", format_stamp(secs), cue.text.trim()));
                }
                None => {
                    out.push_str(cue.text.trim());
                    out.push('\n');
                }
            }
        }
        out.trim_end().to_owned()
    }

    pub(crate) fn char_count(&self) -> usize {
        self.cues
            .iter()
            .map(|cue| cue.text.chars().count())
            .sum::<usize>()
    }

    pub(crate) fn has_timestamps(&self) -> bool {
        self.cues.iter().any(|cue| cue.secs.is_some())
    }
}

/// 从平台字幕文件/文本解析。自动识别 WEBVTT 与 SRT。
pub(crate) fn parse_subtitle(input: &str, source: &str, lang: Option<String>) -> Transcript {
    let cues = parse_cues(input);
    Transcript {
        cues,
        source: source.to_owned(),
        lang,
    }
}

/// 从本地 `.md` / `.txt` 文稿解析：有 `[mm:ss]` 前缀的保留时间，其余按行保留。
pub(crate) fn parse_plain_transcript(input: &str, source: &str) -> Transcript {
    let body = strip_frontmatter(input);
    let mut cues = Vec::new();
    for line in body.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        // 文稿首行的 H1 是文章标题，已进入 metadata.title，不再重复算作文稿正文。
        if cues.is_empty() && trimmed.starts_with("# ") {
            continue;
        }
        if let Some(cue) = parse_bracketed_line(trimmed) {
            cues.push(cue);
        } else {
            cues.push(Cue {
                secs: None,
                end_secs: None,
                text: trimmed.to_owned(),
            });
        }
    }
    Transcript {
        cues,
        source: source.to_owned(),
        lang: None,
    }
}

pub(crate) fn read_text_lossy(path: &Path) -> Result<String, AppError> {
    let bytes = fs::read(path).map_err(|source| AppError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

pub(crate) fn parse_cues(input: &str) -> Vec<Cue> {
    let normalized = input
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let blocks = split_blocks(&normalized);
    let mut cues = Vec::new();
    let mut previous_lines: Vec<String> = Vec::new();
    for block in blocks {
        let lines: Vec<&str> = block.lines().collect();
        let Some(timing_index) = lines.iter().position(|line| line.contains("-->")) else {
            continue;
        };
        let end_raw = lines[timing_index]
            .split_once("-->")
            .map_or("", |(_, end)| end);
        if lines
            .iter()
            .take(timing_index)
            .any(|line| is_metadata_block(line))
        {
            continue;
        }
        let Some(secs) = parse_timing_start(lines[timing_index]) else {
            continue;
        };
        let cleaned: Vec<String> = lines
            .iter()
            .skip(timing_index + 1)
            .map(|line| clean_caption_line(line))
            .filter(|line| !line.is_empty())
            .collect();
        if cleaned.is_empty() {
            continue;
        }
        let end_secs = end_raw
            .split_whitespace()
            .next()
            .and_then(parse_timestamp)
            .filter(|end| *end > secs);
        push_cue(&mut cues, secs, end_secs, &cleaned, &previous_lines);
        previous_lines = cleaned;
    }
    merge_same_second(cues)
}

fn push_cue(
    cues: &mut Vec<Cue>,
    secs: f64,
    end_secs: Option<f64>,
    cleaned: &[String],
    previous_lines: &[String],
) {
    let mut fresh: Vec<String> = Vec::new();
    for line in cleaned {
        if previous_lines.iter().any(|previous| previous == line) {
            continue;
        }
        if fresh.last() == Some(line) {
            continue;
        }
        fresh.push(line.clone());
    }
    let text = fresh.join(" ");
    if text.is_empty() {
        return;
    }
    if let Some(last) = cues.last_mut() {
        if last.text == text {
            return;
        }
        // 自动字幕的逐词展开：新块是旧块的延长，用更完整的文本替换，保留起始时间并刷新结束时间。
        if cleaned.len() == 1 && text.starts_with(last.text.as_str()) {
            last.text = text;
            last.end_secs = end_secs;
            return;
        }
    }
    cues.push(Cue {
        secs: Some(secs),
        end_secs,
        text,
    });
}

fn merge_same_second(cues: Vec<Cue>) -> Vec<Cue> {
    let mut out: Vec<Cue> = Vec::new();
    for cue in cues {
        if let Some(last) = out.last_mut()
            && let (Some(previous), Some(current)) = (last.secs, cue.secs)
            && previous.floor() as i64 == current.floor() as i64
        {
            if cue.text == last.text {
                continue;
            }
            if cue.text.starts_with(last.text.as_str()) {
                last.text = cue.text;
            } else if !last.text.ends_with(cue.text.as_str()) {
                last.text = format!("{} {}", last.text, cue.text);
            }
            if cue.end_secs.is_some() {
                last.end_secs = cue.end_secs;
            }
            continue;
        }
        out.push(cue);
    }
    out
}

fn split_blocks(input: &str) -> Vec<&str> {
    let mut blocks = Vec::new();
    let mut start = 0usize;
    let mut offset = 0usize;
    for line in input.split_inclusive('\n') {
        if line.trim().is_empty() {
            if offset > start {
                blocks.push(&input[start..offset]);
            }
            start = offset + line.len();
        }
        offset += line.len();
    }
    if offset > start {
        blocks.push(&input[start..offset]);
    }
    blocks
}

fn is_metadata_block(line: &str) -> bool {
    let trimmed = line.trim();
    trimmed.starts_with("NOTE")
        || trimmed.starts_with("STYLE")
        || trimmed.starts_with("REGION")
        || trimmed.starts_with("WEBVTT")
}

fn parse_timing_start(line: &str) -> Option<f64> {
    let (start, _end) = line.split_once("-->")?;
    parse_timestamp(start)
}

fn parse_timestamp(raw: &str) -> Option<f64> {
    let token = raw.split_whitespace().next()?.trim();
    let normalized = token.replace(',', ".");
    let parts: Vec<&str> = normalized.split(':').collect();
    if parts.len() < 2 || parts.len() > 3 {
        return None;
    }
    let seconds: f64 = parts.last()?.parse().ok()?;
    if !seconds.is_finite() || seconds < 0.0 {
        return None;
    }
    let mut total = seconds;
    let mut multiplier = 60.0;
    for part in parts[..parts.len() - 1].iter().rev() {
        if part.is_empty() {
            return None;
        }
        let value: f64 = part.parse().ok()?;
        if !value.is_finite() || value < 0.0 {
            return None;
        }
        total += value * multiplier;
        multiplier *= 60.0;
    }
    Some(total)
}

fn clean_caption_line(line: &str) -> String {
    let stripped = strip_angle_tags(line);
    let decoded = decode_entities(&stripped);
    decoded.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// 去掉 `<c.color>`, `</c>`, `<00:00:01.000>` 这类标签；标签外的字符按 char 推进，
/// 不按字节切片，不会被多字节字符切断。
fn strip_angle_tags(line: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    for ch in line.chars() {
        match ch {
            '<' => inside = true,
            '>' => inside = false,
            _ if !inside => out.push(ch),
            _ => {}
        }
    }
    out
}

fn decode_entities(text: &str) -> String {
    text.replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

fn parse_bracketed_line(line: &str) -> Option<Cue> {
    let rest = line.strip_prefix('[')?;
    let close = rest.find(']')?;
    let stamp = &rest[..close];
    let text = rest[close + 1..].trim();
    if text.is_empty() {
        return None;
    }
    let secs = parse_timestamp(stamp)?;
    Some(Cue {
        secs: Some(secs),
        end_secs: None,
        text: text.to_owned(),
    })
}

fn strip_frontmatter(input: &str) -> &str {
    let trimmed = input.trim_start_matches('\u{feff}');
    if !trimmed.starts_with("---") {
        return trimmed;
    }
    let mut lines = trimmed.split_inclusive('\n');
    let Some(first) = lines.next() else {
        return trimmed;
    };
    if first.trim() != "---" {
        return trimmed;
    }
    let mut offset = first.len();
    for line in lines {
        offset += line.len();
        if line.trim() == "---" {
            return &trimmed[offset..];
        }
    }
    trimmed
}

pub(crate) fn format_stamp(secs: f64) -> String {
    let total = secs.max(0.0).floor() as u64;
    if total >= 3600 {
        format!(
            "{}:{:02}:{:02}",
            total / 3600,
            (total % 3600) / 60,
            total % 60
        )
    } else {
        format!("{:02}:{:02}", total / 60, total % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_vtt_with_tags_and_entities() {
        let input = "WEBVTT\n\nNOTE ignored\n\n00:00:01.000 --> 00:00:03.500 align:start\n<c.color>你好</c> &amp; 世界\n\n01:02:03.000 --> 01:02:04.000\n第二行\n";
        let transcript = parse_subtitle(input, "platform-subtitle", Some("zh".to_owned()));
        assert_eq!(transcript.cues.len(), 2);
        assert_eq!(transcript.cues[0].secs, Some(1.0));
        assert_eq!(transcript.cues[0].text, "你好 & 世界");
        assert_eq!(transcript.cues[1].text, "第二行");
        assert!(
            transcript
                .timestamped_markdown()
                .contains("[1:02:03] 第二行")
        );
    }

    #[test]
    fn parses_srt_with_comma_milliseconds() {
        let input = "1\r\n00:00:00,500 --> 00:00:02,000\r\n第一句\r\n\r\n2\r\n00:00:02,000 --> 00:00:03,000\r\n第二句\r\n";
        let cues = parse_cues(input);
        assert_eq!(cues.len(), 2);
        assert_eq!(cues[0].secs, Some(0.5));
        assert_eq!(cues[0].end_secs, Some(2.0));
        assert_eq!(cues[1].end_secs, Some(3.0));
        assert_eq!(cues[0].text, "第一句");
        assert_eq!(cues[1].text, "第二句");
    }

    #[test]
    fn dedupes_youtube_rolling_auto_captions() {
        let input = "WEBVTT\n\n00:00:00.000 --> 00:00:02.000\nhello world\n\n00:00:02.000 --> 00:00:04.000\nhello world\nthis is\n\n00:00:04.000 --> 00:00:06.000\nthis is\na test\n";
        let cues = parse_cues(input);
        let texts: Vec<&str> = cues.iter().map(|cue| cue.text.as_str()).collect();
        assert_eq!(texts, vec!["hello world", "this is", "a test"]);
    }

    #[test]
    fn extends_progressive_single_line_caption() {
        let input = "WEBVTT\n\n00:00:00.000 --> 00:00:01.000\n你\n\n00:00:01.000 --> 00:00:02.000\n你好\n\n00:00:02.000 --> 00:00:03.000\n你好世界\n";
        let cues = parse_cues(input);
        assert_eq!(cues.len(), 1);
        assert_eq!(cues[0].text, "你好世界");
        assert_eq!(cues[0].secs, Some(0.0));
        assert_eq!(cues[0].end_secs, Some(3.0));
    }

    #[test]
    fn merges_cues_in_the_same_second() {
        let input = "WEBVTT\n\n00:00:01.000 --> 00:00:01.200\n第一段\n\n00:00:01.500 --> 00:00:01.900\n第二段\n";
        let cues = parse_cues(input);
        assert_eq!(cues.len(), 1);
        assert_eq!(cues[0].text, "第一段 第二段");
    }

    #[test]
    fn ignores_malformed_blocks_and_multibyte_text_survives() {
        let input = "随笔无时间\n\n00:00:bad --> 00:00:02.000\n坏时间\n\n00:00:03.000 --> 00:00:04.000\n中文字符\u{1f600}与<p>标签</p>\n";
        let cues = parse_cues(input);
        assert_eq!(cues.len(), 1);
        assert_eq!(cues[0].text, "中文字符\u{1f600}与标签");
    }

    #[test]
    fn plain_transcript_keeps_bracketed_timestamps_and_strips_frontmatter() {
        let input = "---\ntitle: 测试\n---\n# 标题\n[00:01] 开场\n普通一行\n";
        let transcript = parse_plain_transcript(input, "local-transcript");
        assert_eq!(transcript.cues.len(), 2);
        assert_eq!(transcript.cues[0].secs, Some(1.0));
        assert_eq!(transcript.cues[0].text, "开场");
        assert!(transcript.cues[1].secs.is_none());
    }

    #[test]
    fn formats_hour_timestamps() {
        assert_eq!(format_stamp(3599.9), "59:59");
        assert_eq!(format_stamp(3600.0), "1:00:00");
    }
}
