//! `package-all`：一份素材（文章 + `cards --png` 卡片目录 + 可选发布文案）离线生成
//! 五个平台的合规包（小红书 / 抖音 / 快手 / 视频号图文 / B 站图文动态），写一份汇总
//! manifest 并给出下一步 `publish-all` 预演命令。
//!
//! 边界（与各单平台打包器一致）：
//! - 零网络：不登录、不上传、不发布，各平台 `publish_action` 仍是 `none` / `manual`；
//! - 不编造：标题、正文、话题只来自显式参数或发布文案文件，缺失就让平台用自身的
//!   占位/默认值，并在 manifest 的 `inputs.*.source` 里如实记账；
//! - 不放宽门禁：各平台自己的禁词、张数、字数校验原样执行，本模块不做自动豁免；
//! - 任一平台构建报错（Err）时仍写出 manifest，再以 `BuildFailed` 退出；`overall_passed`
//!   为 false 但包已生成时命令成功退出，由调用方/人决定要不要补。

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use crate::ai_label::{self, ContentKind, GateResult, LabelPlatform};
use crate::article::{article_slug, parse_frontmatter, resolve_article_path};
use crate::bili_package::{self, BiliPackageOptions};
use crate::channels_image_post::{self, ChannelsImagePostOptions};
use crate::douyin_package::{self, DouyinPackageOptions};
use crate::error::AppError;
use crate::kuaishou_package::{self, KuaishouPackageOptions};
use crate::xhs_package::{self, XhsPackageOptions};

const STEP: &str = "package-all";

/// `package-all` 能出离线包的五类平台。公众号文章 / YouTube 没有这里的离线包。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackagePlatform {
    Xhs,
    Douyin,
    Kuaishou,
    Channels,
    Bili,
}

impl PackagePlatform {
    pub const ALL: [Self; 5] = [
        Self::Xhs,
        Self::Douyin,
        Self::Kuaishou,
        Self::Channels,
        Self::Bili,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::Xhs => "xhs",
            Self::Douyin => "douyin",
            Self::Kuaishou => "kuaishou",
            Self::Channels => "channels",
            Self::Bili => "bili",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Xhs => "小红书",
            Self::Douyin => "抖音",
            Self::Kuaishou => "快手",
            Self::Channels => "视频号",
            Self::Bili => "B 站",
        }
    }

    /// 输出根目录下的子目录名（视频号沿用单平台命令的目录名）。
    pub fn dir_name(self) -> &'static str {
        match self {
            Self::Xhs => "xhs",
            Self::Douyin => "douyin",
            Self::Kuaishou => "kuaishou",
            Self::Channels => "channels-image-post",
            Self::Bili => "bili",
        }
    }

    /// 交给 `publish-all --platforms` 的平台标识。
    fn publish_all_id(self) -> &'static str {
        match self {
            Self::Xhs => "xhs",
            Self::Douyin => "douyin",
            Self::Kuaishou => "kuaishou",
            Self::Channels => "wechat-channels",
            Self::Bili => "bili",
        }
    }

    fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "xhs" | "xiaohongshu" | "小红书" => Some(Self::Xhs),
            "douyin" | "dy" | "抖音" => Some(Self::Douyin),
            "kuaishou" | "ks" | "快手" => Some(Self::Kuaishou),
            "channels"
            | "wechat-channels"
            | "wechat_channels"
            | "channels-image-post"
            | "视频号" => Some(Self::Channels),
            "bili" | "bilibili" | "哔哩哔哩" | "b站" | "b 站" => Some(Self::Bili),
            _ => None,
        }
    }

    pub fn parse_list(raw: &str) -> Result<Vec<Self>, String> {
        let mut out: Vec<Self> = Vec::new();
        for part in raw
            .split(',')
            .map(str::trim)
            .filter(|part| !part.is_empty())
        {
            let Some(platform) = Self::parse(part) else {
                return Err(format!(
                    "未知平台 `{part}`（可选：xhs / douyin / kuaishou / channels / bili；wechat / youtube 没有离线包）"
                ));
            };
            if !out.contains(&platform) {
                out.push(platform);
            }
        }
        if out.is_empty() {
            return Err("需要至少一个平台".to_owned());
        }
        Ok(out)
    }
}

/// `package-all` 的已解析参数。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageAllArgs {
    pub article: PathBuf,
    pub out: PathBuf,
    /// 显式指定卡片目录；缺省探测 `<article_dir>/<slug>.cards`。
    pub cards: Option<PathBuf>,
    /// 显式指定发布文案文件；缺省探测 `<article_dir>/<slug>.publish-copy.md`。
    pub publish_copy: Option<PathBuf>,
    pub title: Option<String>,
    pub douyin_title: Option<String>,
    pub copy_file: Option<PathBuf>,
    pub tags: Option<String>,
    /// 空 = 全部五个平台。
    pub platforms: Vec<PackagePlatform>,
    pub allow_terms: Option<String>,
    pub ai_generated: bool,
    pub max_images: usize,
    pub music: Option<String>,
}

/// 从 `publish-copy.md` 里解析出的可用输入。
#[derive(Debug, Default, PartialEq, Eq)]
struct PublishCopy {
    title: Option<String>,
    body: Option<String>,
    tags: Vec<String>,
}

impl PublishCopy {
    fn has_content(&self) -> bool {
        self.title.is_some() || self.body.is_some() || !self.tags.is_empty()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CopySection {
    None,
    Title,
    Body,
    Tags,
    Other,
}

/// 只认发布文案自己写出的已知小节；正文里自带的 `## 小标题` 不算小节边界，
/// 否则带二级标题的正文会被截断。
fn known_heading(line: &str) -> Option<CopySection> {
    let heading = line.strip_prefix("## ")?.trim();
    if heading.starts_with("推荐标题") {
        Some(CopySection::Title)
    } else if heading.starts_with("备选标题") {
        Some(CopySection::Other)
    } else if heading.starts_with("正文") {
        Some(CopySection::Body)
    } else if heading.starts_with("话题标签") {
        Some(CopySection::Tags)
    } else {
        None
    }
}

fn set_first_line(slot: &mut Option<String>, line: &str) {
    let trimmed = line.trim();
    if slot.is_none() && !trimmed.is_empty() {
        *slot = Some(trimmed.to_owned());
    }
}

fn finish_section(copy: &mut PublishCopy, section: CopySection, body_lines: &mut Vec<&str>) {
    if section == CopySection::Body && copy.body.is_none() {
        let joined = body_lines.join("\n");
        let trimmed = joined.trim();
        if !trimmed.is_empty() {
            copy.body = Some(trimmed.to_owned());
        }
    }
    body_lines.clear();
}

fn push_tag(out: &mut Vec<String>, raw: &str) {
    let tag = raw.trim().trim_start_matches('#').trim();
    if !tag.is_empty() && !out.iter().any(|existing| existing == tag) {
        out.push(tag.to_owned());
    }
}

fn push_tags(out: &mut Vec<String>, line: &str) {
    for raw in line.split_whitespace() {
        push_tag(out, raw);
    }
}

fn parse_publish_copy(raw: &str) -> PublishCopy {
    let mut copy = PublishCopy::default();
    let mut section = CopySection::None;
    let mut body_lines: Vec<&str> = Vec::new();
    for line in raw.lines() {
        if let Some(next) = known_heading(line) {
            finish_section(&mut copy, section, &mut body_lines);
            section = next;
            continue;
        }
        match section {
            CopySection::Title => set_first_line(&mut copy.title, line),
            CopySection::Body => body_lines.push(line),
            CopySection::Tags => push_tags(&mut copy.tags, line),
            CopySection::None | CopySection::Other => {}
        }
    }
    finish_section(&mut copy, section, &mut body_lines);
    copy
}

/// 显式 flag 优先、发布文案兜底之后的共享输入取值，以及每个值的来源记录。
#[derive(Debug, PartialEq, Eq)]
struct DerivedValues {
    title: Option<String>,
    title_source: Option<&'static str>,
    douyin_title: Option<String>,
    tags: Option<String>,
    tags_source: Option<&'static str>,
    copy_body: Option<String>,
    copy_source: Option<&'static str>,
}

fn non_empty(raw: &Option<String>) -> Option<String> {
    raw.as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
}

fn derive_values(args: &PackageAllArgs, copy: &PublishCopy) -> DerivedValues {
    let explicit_title = non_empty(&args.title);
    let title = explicit_title.clone().or_else(|| copy.title.clone());
    let title_source = if explicit_title.is_some() {
        Some("--title")
    } else if copy.title.is_some() {
        Some("publish-copy")
    } else {
        None
    };
    let douyin_title = non_empty(&args.douyin_title).or_else(|| title.clone());
    let explicit_tags = non_empty(&args.tags);
    let copy_tags = (!copy.tags.is_empty()).then(|| copy.tags.join("|"));
    let tags_source = if explicit_tags.is_some() {
        Some("--tags")
    } else if !copy.tags.is_empty() {
        Some("publish-copy")
    } else {
        None
    };
    let tags = explicit_tags.or(copy_tags);
    let copy_body = if args.copy_file.is_none() {
        copy.body.clone()
    } else {
        None
    };
    let copy_source = if args.copy_file.is_some() {
        Some("--copy-file")
    } else if copy_body.is_some() {
        Some("publish-copy")
    } else {
        None
    };
    DerivedValues {
        title,
        title_source,
        douyin_title,
        tags,
        tags_source,
        copy_body,
        copy_source,
    }
}

/// 五个平台共享的、已解析并落地的输入。
struct SharedInputs {
    article: PathBuf,
    article_name: String,
    slug: String,
    article_dir: PathBuf,
    cards: PathBuf,
    publish_copy: Option<PathBuf>,
    title: Option<String>,
    title_source: Option<&'static str>,
    douyin_title: Option<String>,
    tags: Option<String>,
    tags_source: Option<&'static str>,
    copy_path: Option<PathBuf>,
    copy_source: Option<&'static str>,
    title_file: Option<PathBuf>,
    allow_terms: Option<String>,
    ai_generated: bool,
    ai_label_kind: ContentKind,
    ai_label_results: Vec<GateResult>,
    max_images: usize,
    music: Option<String>,
    out_root: PathBuf,
    selected: Vec<PackagePlatform>,
}

fn fail(message: impl Into<String>) -> AppError {
    AppError::BuildFailed {
        step: STEP,
        message: message.into(),
    }
}

fn resolve_article(
    articles_dir: &Path,
    raw: &Path,
) -> Result<(PathBuf, String, PathBuf), AppError> {
    let candidate = resolve_article_path(articles_dir, raw);
    let article = fs::canonicalize(&candidate)
        .map_err(|e| fail(format!("找不到文章 {}：{e}", candidate.display())))?;
    if !article.is_file() {
        return Err(fail(format!("文章路径不是文件：{}", article.display())));
    }
    let slug = article_slug(&article)?;
    let article_dir = article
        .parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| fail(format!("文章没有所在目录：{}", article.display())))?;
    Ok((article, slug, article_dir))
}

fn resolve_cards(raw: Option<&Path>, article_dir: &Path, slug: &str) -> Result<PathBuf, AppError> {
    const HINT: &str = "先运行 `moonpub cards <article.md> --png` 生成卡片图，或用 --cards 指定";
    let candidate = match raw {
        Some(path) if path.is_dir() => path.to_path_buf(),
        Some(path) if !path.is_absolute() && article_dir.join(path).is_dir() => {
            article_dir.join(path)
        }
        Some(path) => return Err(fail(format!("找不到卡片目录 {}；{HINT}", path.display()))),
        None => {
            let default = article_dir.join(format!("{slug}.cards"));
            if !default.is_dir() {
                return Err(fail(format!(
                    "找不到卡片目录 {}；{HINT}",
                    default.display()
                )));
            }
            default
        }
    };
    fs::canonicalize(&candidate)
        .map_err(|e| fail(format!("找不到卡片目录 {}：{e}", candidate.display())))
}

fn resolve_existing_file(
    raw: &Path,
    article_dir: &Path,
    what: &str,
    hint: &str,
) -> Result<PathBuf, AppError> {
    let candidate = if raw.is_file() {
        raw.to_path_buf()
    } else if !raw.is_absolute() && article_dir.join(raw).is_file() {
        article_dir.join(raw)
    } else {
        return Err(fail(format!("{what} {} 不存在；{hint}", raw.display())));
    };
    fs::canonicalize(&candidate)
        .map_err(|e| fail(format!("找不到{what} {}：{e}", candidate.display())))
}

fn resolve_publish_copy(
    raw: Option<&Path>,
    article_dir: &Path,
    slug: &str,
) -> Result<Option<PathBuf>, AppError> {
    match raw {
        Some(path) => resolve_existing_file(
            path,
            article_dir,
            "发布文案文件",
            "用 --publish-copy 指定，或省略以不读取发布文案",
        )
        .map(Some),
        None => {
            let default = article_dir.join(format!("{slug}.publish-copy.md"));
            if !default.is_file() {
                return Ok(None);
            }
            fs::canonicalize(&default)
                .map(Some)
                .map_err(|e| fail(format!("找不到发布文案文件 {}：{e}", default.display())))
        }
    }
}

fn prepare_out_root(out: &Path) -> Result<PathBuf, AppError> {
    fs::create_dir_all(out)
        .map_err(|e| fail(format!("创建输出目录 {} 失败：{e}", out.display())))?;
    fs::canonicalize(out).map_err(|e| fail(format!("输出目录 {} 不可用：{e}", out.display())))
}

fn ensure_dir(path: &Path, what: &str) -> Result<(), AppError> {
    fs::create_dir_all(path).map_err(|e| fail(format!("创建{what} {} 失败：{e}", path.display())))
}

fn write_file(path: &Path, content: &str, what: &str) -> Result<(), AppError> {
    fs::write(path, content).map_err(|e| fail(format!("写{what} {} 失败：{e}", path.display())))
}

fn read_text(path: &Path, label: &str) -> Result<String, AppError> {
    fs::read_to_string(path).map_err(|e| fail(format!("读{label} {} 失败：{e}", path.display())))
}

/// 显式 `--copy-file` 原样沿用；否则把发布文案正文落到 `<out>/shared/copy.txt`，
/// 四平台共享同一份正文文件，避免各包各读各的版本。
fn prepare_copy(
    out_root: &Path,
    explicit: Option<&Path>,
    body: Option<&str>,
    source: Option<&'static str>,
) -> Result<(Option<PathBuf>, Option<&'static str>), AppError> {
    if let Some(path) = explicit {
        return Ok((Some(path.to_path_buf()), source));
    }
    let Some(body) = body else {
        return Ok((None, None));
    };
    let shared = out_root.join("shared");
    ensure_dir(&shared, "共享输入目录")?;
    let path = shared.join("copy.txt");
    write_file(&path, &format!("{body}\n"), "共享正文文件")?;
    Ok((Some(path), source))
}

fn shared_title_file(out_root: &Path, title: Option<&str>) -> Result<Option<PathBuf>, AppError> {
    let Some(title) = title else {
        return Ok(None);
    };
    let shared = out_root.join("shared");
    ensure_dir(&shared, "共享输入目录")?;
    let path = shared.join("title.txt");
    write_file(&path, &format!("{title}\n"), "共享短标题文件")?;
    Ok(Some(path))
}

fn resolve_shared(articles_dir: &Path, args: &PackageAllArgs) -> Result<SharedInputs, AppError> {
    let (article, slug, article_dir) = resolve_article(articles_dir, &args.article)?;
    let article_md = read_text(&article, "文章")?;
    let article_name = article
        .file_name()
        .and_then(|name| name.to_str())
        .map(ToOwned::to_owned)
        .ok_or_else(|| fail(format!("文章文件名不是合法 UTF-8：{}", article.display())))?;
    let cards = resolve_cards(args.cards.as_deref(), &article_dir, &slug)?;
    let publish_copy = resolve_publish_copy(args.publish_copy.as_deref(), &article_dir, &slug)?;
    let copy = match &publish_copy {
        Some(path) => {
            let parsed = parse_publish_copy(&read_text(path, "发布文案文件")?);
            if !parsed.has_content() {
                return Err(fail(format!(
                    "发布文案 {} 没有识别出 推荐标题 / 正文 / 话题标签 小节",
                    path.display()
                )));
            }
            parsed
        }
        None => PublishCopy::default(),
    };
    let derived = derive_values(args, &copy);
    let explicit_copy = match args.copy_file.as_deref() {
        Some(raw) => Some(resolve_existing_file(
            raw,
            &article_dir,
            "--copy-file",
            "用 --copy-file 指定存在的正文文件",
        )?),
        None => None,
    };
    let out_root = prepare_out_root(&args.out)?;
    let selected = if args.platforms.is_empty() {
        PackagePlatform::ALL.to_vec()
    } else {
        args.platforms.clone()
    };
    let (copy_path, copy_source) = prepare_copy(
        &out_root,
        explicit_copy.as_deref(),
        derived.copy_body.as_deref(),
        derived.copy_source,
    )?;
    let title_file = if selected.contains(&PackagePlatform::Channels) {
        shared_title_file(&out_root, derived.title.as_deref())?
    } else {
        None
    };
    let fm = parse_frontmatter(&article_md);
    let ai_label_kind = ContentKind::resolve(
        fm.ai_content.as_deref(),
        args.ai_generated || fm.ai_generated,
    );
    let ai_label_results = ai_label::check(ai_label_kind, &fm.ai_declared, &LabelPlatform::ALL);
    Ok(SharedInputs {
        article,
        article_name,
        slug,
        article_dir,
        cards,
        publish_copy,
        title: derived.title,
        title_source: derived.title_source,
        douyin_title: derived.douyin_title,
        tags: derived.tags,
        tags_source: derived.tags_source,
        copy_path,
        copy_source,
        title_file,
        allow_terms: non_empty(&args.allow_terms),
        ai_generated: args.ai_generated || fm.ai_generated,
        ai_label_kind,
        ai_label_results,
        max_images: args.max_images,
        music: non_empty(&args.music),
        out_root,
        selected,
    })
}

fn build_one(
    platform: PackagePlatform,
    shared: &SharedInputs,
    out: &Path,
) -> Result<Value, String> {
    let copy_arg = shared
        .copy_path
        .as_ref()
        .map(|path| path.display().to_string());
    match platform {
        PackagePlatform::Xhs => xhs_package::build_package(&XhsPackageOptions {
            src: shared.article_dir.clone(),
            out: out.to_path_buf(),
            article: Some(shared.article_name.clone()),
            titles: None,
            title_base: shared.title.clone(),
            copy_file: copy_arg,
            tags: shared.tags.clone(),
            fit: "keep".to_owned(),
            max_images: shared.max_images.min(xhs_package::MAX_IMAGES),
            bg: "#1e4d42".to_owned(),
            cards: Some(shared.cards.clone()),
            allow_terms: shared.allow_terms.clone(),
            ai_generated: shared.ai_generated,
            inducement_confirmed: false,
        }),
        PackagePlatform::Douyin => douyin_package::build_package(&DouyinPackageOptions {
            src: shared.cards.clone(),
            out: out.to_path_buf(),
            title: shared.douyin_title.clone(),
            caption_file: copy_arg,
            tags: shared.tags.clone(),
            music: shared.music.clone(),
            max_images: shared.max_images.min(douyin_package::MAX_IMAGES_PLATFORM),
            ai_generated: shared.ai_generated,
        }),
        PackagePlatform::Kuaishou => kuaishou_package::build_package(&KuaishouPackageOptions {
            src: shared.cards.clone(),
            out: out.to_path_buf(),
            title: shared.title.clone(),
            caption_file: copy_arg,
            tags: shared.tags.clone(),
            max_images: shared.max_images.min(kuaishou_package::MAX_IMAGES),
            ai_generated: shared.ai_generated,
        }),
        PackagePlatform::Channels => {
            channels_image_post::build_package(&ChannelsImagePostOptions {
                images_dir: shared.cards.clone(),
                out: out.to_path_buf(),
                copy_file: shared.copy_path.clone(),
                title_file: shared.title_file.clone(),
                allow_terms: shared.allow_terms.clone(),
                ai_generated: shared.ai_generated,
            })
        }
        PackagePlatform::Bili => bili_package::build_package(&BiliPackageOptions {
            src: shared.cards.clone(),
            out: out.to_path_buf(),
            text_file: copy_arg,
            tags: shared.tags.clone(),
            max_images: shared.max_images.min(bili_package::MAX_IMAGES),
            ai_generated: shared.ai_generated,
        }),
    }
}

struct PlatformOutcome {
    platform: PackagePlatform,
    status: &'static str,
    out: PathBuf,
    overall_passed: Option<bool>,
    failure_hint: Option<String>,
    error: Option<String>,
}

/// 单平台 `overall_passed=false` 时给出一句可读原因：优先各包自带的 `failure_hint`，
/// 否则用各平台返回的 `forbidden_hits` / `title_chars` 拼出来。
fn platform_failure_hint(
    platform: PackagePlatform,
    value: &Value,
    passed: Option<bool>,
) -> Option<String> {
    if passed != Some(false) {
        return None;
    }
    let explicit = value
        .get("failure_hint")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|hint| !hint.is_empty());
    let Some(explicit) = explicit else {
        let mut parts: Vec<String> = Vec::new();
        let hits: Vec<&str> = value
            .get("forbidden_hits")
            .and_then(Value::as_array)
            .map(|items| items.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        if !hits.is_empty() {
            parts.push(format!("禁词命中 {}", hits.join("、")));
        }
        let title_chars = value.get("title_chars").and_then(Value::as_u64);
        if platform == PackagePlatform::Douyin
            && title_chars.is_some_and(|n| n > douyin_package::TITLE_PLATFORM_LIMIT as u64)
        {
            parts.push(format!(
                "标题 {} 字超过 {} 字上限",
                title_chars.unwrap_or(0),
                douyin_package::TITLE_PLATFORM_LIMIT
            ));
        }
        let text_chars = value.get("text_chars").and_then(Value::as_u64);
        if platform == PackagePlatform::Bili
            && text_chars.is_some_and(|n| n > bili_package::TEXT_MAX_CHARS as u64)
        {
            parts.push(format!(
                "正文 {} 字超过 {} 字上限",
                text_chars.unwrap_or(0),
                bili_package::TEXT_MAX_CHARS
            ));
        }
        return if parts.is_empty() {
            Some("未通过，详见该平台包内 checks.json / compliance.json".to_owned())
        } else {
            Some(parts.join("；"))
        };
    };
    Some(explicit.to_owned())
}

fn run_platform(platform: PackagePlatform, shared: &SharedInputs) -> PlatformOutcome {
    let out = shared.out_root.join(platform.dir_name());
    if !shared.selected.contains(&platform) {
        return PlatformOutcome {
            platform,
            status: "skipped",
            out,
            overall_passed: None,
            failure_hint: None,
            error: None,
        };
    }
    match build_one(platform, shared, &out) {
        Ok(value) => {
            let overall_passed = value.get("overall_passed").and_then(Value::as_bool);
            let failure_hint = platform_failure_hint(platform, &value, overall_passed);
            PlatformOutcome {
                platform,
                status: "built",
                out,
                overall_passed,
                failure_hint,
                error: None,
            }
        }
        Err(message) => PlatformOutcome {
            platform,
            status: "error",
            out,
            overall_passed: None,
            failure_hint: None,
            error: Some(message),
        },
    }
}

fn outcome_json(outcome: &PlatformOutcome) -> Value {
    json!({
        "status": outcome.status,
        "out": outcome.out.display().to_string(),
        "overall_passed": outcome.overall_passed,
        "failure_hint": outcome.failure_hint,
        "error": outcome.error,
    })
}

fn platforms_json(outcomes: &[PlatformOutcome]) -> Value {
    let mut map = Map::new();
    for outcome in outcomes {
        map.insert(outcome.platform.id().to_owned(), outcome_json(outcome));
    }
    Value::Object(map)
}

/// 整体通过只认「选中的平台都 built 且 overall_passed=true」；skipped 不算失败。
fn label_blocked(shared: &SharedInputs, platform: PackagePlatform) -> bool {
    let id = platform.id();
    shared
        .ai_label_results
        .iter()
        .any(|r| r.platform.id() == id && r.status == "blocked")
}
fn manifest_passed(shared: &SharedInputs, outcomes: &[PlatformOutcome]) -> bool {
    outcomes.iter().all(|outcome| match outcome.status {
        "skipped" => true,
        "built" => outcome.overall_passed == Some(true) && !label_blocked(shared, outcome.platform),
        _ => false,
    })
}

/// 与 `app::shell_quote_path` 同款：安全字符原样，否则单引号包裹并转义单引号。
fn quote_arg(raw: &str) -> String {
    let safe = !raw.is_empty()
        && raw
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '/' | '.' | '_' | '-'));
    if safe {
        raw.to_owned()
    } else {
        format!("'{}'", raw.replace('\'', "'\\''"))
    }
}

/// 只把 built 且通过的五个平台包交给 `publish-all` 预演，并直接用
/// `--material <out>` 指向本次 manifest（各离线包由 `publish_material` 从清单推导，
/// 不再手抄五个 `--<platform>-package`）：
/// 快手在 `--execute` 时会经 `kuaishou-publish` 填表，默认停在发布前（加
/// `--kuaishou-confirm-publish` 才在同一条命令里点发布）；B 站包在 `--execute`
/// 时经 `bili images` 直发图文动态。
fn next_step_command(shared: &SharedInputs, outcomes: &[PlatformOutcome]) -> Option<String> {
    let ids: Vec<&'static str> = outcomes
        .iter()
        .filter(|outcome| {
            outcome.status == "built"
                && outcome.overall_passed == Some(true)
                && !label_blocked(shared, outcome.platform)
        })
        .map(|outcome| outcome.platform.publish_all_id())
        .collect();
    if ids.is_empty() {
        return None;
    }
    let article = quote_arg(&shared.article.display().to_string());
    let material = quote_arg(&shared.out_root.display().to_string());
    Some(format!(
        "moonpub publish-all {article} --platforms {} --material {material}",
        ids.join(",")
    ))
}

fn build_manifest(
    shared: &SharedInputs,
    outcomes: &[PlatformOutcome],
    next_step: Option<&str>,
) -> Value {
    let failed: Vec<&'static str> = outcomes
        .iter()
        .filter(|outcome| outcome.status == "error")
        .map(|outcome| outcome.platform.id())
        .collect();
    let not_passed: Vec<&'static str> = outcomes
        .iter()
        .filter(|outcome| outcome.status == "built" && outcome.overall_passed != Some(true))
        .map(|outcome| outcome.platform.id())
        .collect();
    let selected: Vec<&'static str> = shared.selected.iter().map(|p| p.id()).collect();
    json!({
        "command": "package-all",
        "schema_version": "package-all/v1",
        "publish_action": "none",
        "overall_passed": manifest_passed(shared, outcomes),
        "inputs": {
            "article": shared.article.display().to_string(),
            "slug": shared.slug.as_str(),
            "cards": shared.cards.display().to_string(),
            "publish_copy": shared.publish_copy.as_ref().map(|p| p.display().to_string()),
            "title": {"value": shared.title.as_deref(), "source": shared.title_source},
            "copy": {
                "path": shared.copy_path.as_ref().map(|p| p.display().to_string()),
                "source": shared.copy_source,
            },
            "tags": {"value": shared.tags.as_deref(), "source": shared.tags_source},
            "platforms": selected,
            "allow_terms": shared.allow_terms.as_deref(),
            "ai_generated": shared.ai_generated,
            "max_images": shared.max_images,
            "music": shared.music.as_deref(),
        },
        "platforms": platforms_json(outcomes),
        "ai_label_gate": ai_label::gate_json(shared.ai_label_kind, &shared.ai_label_results),
        "failed_platforms": failed,
        "not_passed_platforms": not_passed,
        "next_step": next_step,
    })
}

fn outcome_line(outcome: &PlatformOutcome) -> String {
    let label = outcome.platform.label();
    let out = outcome.out.display();
    match outcome.status {
        "skipped" => format!("[跳过] {label}（未选择）"),
        "built" if outcome.overall_passed == Some(true) => format!("[通过] {label} → {out}"),
        "built" => match &outcome.failure_hint {
            Some(hint) => format!("[未通过] {label} → {out}（{hint}）"),
            None => format!("[未通过] {label} → {out}"),
        },
        _ => format!(
            "[失败] {label}：{}",
            outcome.error.as_deref().unwrap_or("未知错误")
        ),
    }
}

fn render_text(
    shared: &SharedInputs,
    outcomes: &[PlatformOutcome],
    manifest_path: &Path,
    next_step: Option<&str>,
) -> String {
    let publish_copy = shared
        .publish_copy
        .as_ref()
        .map(|path| path.display().to_string())
        .unwrap_or_else(|| "未找到（不代写标题/正文/标签，各平台用自身占位/默认）".to_owned());
    let source = |value: Option<&'static str>| value.unwrap_or("无");
    let mut lines = vec![
        "package-all · 离线多平台包（只出包，不登录/不上传/不发布）".to_owned(),
        String::new(),
        format!("输出：{}", shared.out_root.display()),
        format!("文章：{}", shared.article.display()),
        format!("卡片：{}", shared.cards.display()),
        format!("发布文案：{publish_copy}"),
        format!(
            "输入来源：标题={}｜标签={}｜正文={}",
            source(shared.title_source),
            source(shared.tags_source),
            source(shared.copy_source)
        ),
        String::new(),
        "各平台结果：".to_owned(),
    ];
    for outcome in outcomes {
        lines.push(format!("  {}", outcome_line(outcome)));
    }
    lines.push(String::new());
    lines.push("AI 标识闸门（逐平台）：".to_owned());
    for r in &shared.ai_label_results {
        lines.push(format!(
            "  [{}] {}：{}",
            r.status,
            r.platform.label(),
            r.reason
        ));
    }
    lines.push(format!("整体通过：{}", manifest_passed(shared, outcomes)));
    lines.push(format!("清单：{}", manifest_path.display()));
    match next_step {
        Some(command) => {
            lines.push(
                "下一步（publish-all 预演，不加 --execute 不会发布；--material 从清单推导离线包）："
                    .to_owned(),
            );
            lines.push(format!("  {command}"));
        }
        None => lines.push(
            "下一步：没有可直接交给 publish-all 的通过包；按上面的失败/未通过原因补齐后重跑。"
                .to_owned(),
        ),
    }
    let kuaishou_built = outcomes
        .iter()
        .any(|outcome| outcome.platform == PackagePlatform::Kuaishou && outcome.status == "built");
    if kuaishou_built {
        let article = quote_arg(&shared.article.display().to_string());
        lines.push(format!(
            "快手默认停在发布前：`publish-all --execute` 会填表停在发布前（加 `--kuaishou-confirm-publish` 才点发布），发布后用 `moonpub mark-published {article} --platform kuaishou --url <url>` 记台账。"
        ));
    }
    let bili_built = outcomes
        .iter()
        .any(|outcome| outcome.platform == PackagePlatform::Bili && outcome.status == "built");
    if bili_built {
        let article = quote_arg(&shared.article.display().to_string());
        lines.push(format!(
            "B 站图文包由 `publish-all --execute` 经 `bili images` 直发动态，回执只记「待核实」，发布后请到 B 站核对链接再用 `moonpub mark-published {article} --platform bili --url <url>` 收口。"
        ));
    }
    lines.push("本命令只出离线包，不登录、不上传、不发布；各平台人工终审仍由你完成。".to_owned());
    lines.join("\n")
}

/// `package-all` 入口：解析共享输入 → 按固定顺序构建选中的平台 → 写 manifest。
pub fn run_package_all(
    articles_dir: &Path,
    args: &PackageAllArgs,
    json: bool,
) -> Result<String, AppError> {
    let shared = resolve_shared(articles_dir, args)?;
    let outcomes: Vec<PlatformOutcome> = PackagePlatform::ALL
        .iter()
        .map(|platform| run_platform(*platform, &shared))
        .collect();
    let next_step = next_step_command(&shared, &outcomes);
    let manifest = build_manifest(&shared, &outcomes, next_step.as_deref());
    let body = serde_json::to_string_pretty(&manifest)
        .map_err(|e| fail(format!("序列化 manifest.json 失败：{e}")))?;
    let manifest_path = shared.out_root.join("manifest.json");
    write_file(&manifest_path, &format!("{body}\n"), "manifest.json")?;
    let errors: Vec<String> = outcomes
        .iter()
        .filter(|outcome| outcome.status == "error")
        .map(|outcome| {
            format!(
                "{}：{}",
                outcome.platform.label(),
                outcome.error.as_deref().unwrap_or("未知错误")
            )
        })
        .collect();
    if !errors.is_empty() {
        let mut message = format!(
            "部分平台打包失败（manifest 已写入 {}）：{}",
            manifest_path.display(),
            errors.join("；")
        );
        let term_hit = outcomes.iter().any(|outcome| {
            outcome.status == "error"
                && outcome
                    .error
                    .as_deref()
                    .is_some_and(|error| error.contains("禁词") || error.contains("allow-terms"))
        });
        if term_hit {
            message.push_str("；若命中主题禁词，可用 --allow-terms 或 --tags 覆盖后重跑");
        }
        return Err(fail(message));
    }
    if json {
        Ok(body)
    } else {
        Ok(render_text(
            &shared,
            &outcomes,
            &manifest_path,
            next_step.as_deref(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_helpers::temp_root;

    const PUBLISH_COPY: &str = "# 发布文案 · 三个工具\n\n## 推荐标题\n三个工具\n\n## 备选标题\n1. 三个工具｜一篇讲透\n\n## 正文（可直接发布）\n这是一段正文。\n\n## 话题标签\n#工具 #效率\n";

    fn write_png(path: &Path) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        let image = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
            108,
            144,
            image::Rgb([10, 20, 30]),
        ));
        image
            .write_to(
                &mut fs::File::create(path).unwrap(),
                image::ImageFormat::Png,
            )
            .unwrap();
    }

    fn cards_fixture(dir: &Path, title: &str) {
        fs::create_dir_all(dir).unwrap();
        write_png(&dir.join("01.png"));
        write_png(&dir.join("02.png"));
        let manifest = json!({
            "article": "demo",
            "title": title,
            "canvas": [1080, 1440],
            "cards": [
                {"index": 1, "html": "01.html", "png": "01.png", "heading": "封面"},
                {"index": 2, "html": "02.html", "png": "02.png", "heading": "正文"},
            ],
        });
        fs::write(dir.join("manifest.json"), manifest.to_string()).unwrap();
    }

    fn base_args(article: &str, out: &Path) -> PackageAllArgs {
        PackageAllArgs {
            article: PathBuf::from(article),
            out: out.to_path_buf(),
            cards: None,
            publish_copy: None,
            title: None,
            douyin_title: None,
            copy_file: None,
            tags: None,
            platforms: Vec::new(),
            allow_terms: None,
            ai_generated: false,
            max_images: 18,
            music: None,
        }
    }

    fn workspace(name: &str) -> (PathBuf, PackageAllArgs) {
        let root = temp_root(name).unwrap();
        fs::write(
            root.join("demo.md"),
            "---\ntitle: 三个工具\n---\n\n# 三个工具\n\n正文。\n",
        )
        .unwrap();
        cards_fixture(&root.join("demo.cards"), "三个工具");
        fs::write(root.join("demo.publish-copy.md"), PUBLISH_COPY).unwrap();
        let args = base_args("demo.md", &root.join("pkg"));
        (root, args)
    }

    fn read_json(path: &Path) -> Value {
        let raw = fs::read_to_string(path).unwrap();
        serde_json::from_str(&raw).unwrap()
    }

    fn test_shared() -> SharedInputs {
        SharedInputs {
            article: PathBuf::new(),
            article_name: String::new(),
            slug: String::new(),
            article_dir: PathBuf::new(),
            cards: PathBuf::new(),
            publish_copy: None,
            title: None,
            title_source: None,
            douyin_title: None,
            tags: None,
            tags_source: None,
            copy_path: None,
            copy_source: None,
            title_file: None,
            allow_terms: None,
            ai_generated: false,
            ai_label_kind: ContentKind::Human,
            ai_label_results: vec![],
            max_images: 0,
            music: None,
            out_root: PathBuf::new(),
            selected: vec![],
        }
    }
    fn outcome(status: &'static str, overall_passed: Option<bool>) -> PlatformOutcome {
        PlatformOutcome {
            platform: PackagePlatform::Xhs,
            status,
            out: PathBuf::from("x"),
            overall_passed,
            failure_hint: None,
            error: None,
        }
    }

    #[test]
    fn platform_parse_list_accepts_aliases_and_rejects_unknown() {
        assert_eq!(
            PackagePlatform::parse_list("xhs, XIAOHONGSHU, 小红书").unwrap(),
            vec![PackagePlatform::Xhs]
        );
        assert_eq!(
            PackagePlatform::parse_list("douyin,dy,抖音,kuaishou,ks,快手").unwrap(),
            vec![PackagePlatform::Douyin, PackagePlatform::Kuaishou]
        );
        assert_eq!(
            PackagePlatform::parse_list(
                "channels,wechat-channels,wechat_channels,channels-image-post,视频号"
            )
            .unwrap(),
            vec![PackagePlatform::Channels]
        );
        assert_eq!(
            PackagePlatform::parse_list("bili, bilibili, 哔哩哔哩, b站, b 站").unwrap(),
            vec![PackagePlatform::Bili]
        );
        let err = PackagePlatform::parse_list("wechat").unwrap_err();
        assert!(err.contains("未知平台 `wechat`"), "{err}");
        assert!(
            err.contains("xhs / douyin / kuaishou / channels / bili"),
            "{err}"
        );
        assert!(err.contains("wechat / youtube"), "{err}");
        let err = PackagePlatform::parse_list(" , ").unwrap_err();
        assert!(err.contains("需要至少一个平台"), "{err}");
    }

    #[test]
    fn parse_publish_copy_extracts_title_body_and_tags() {
        let copy = parse_publish_copy(PUBLISH_COPY);
        assert_eq!(copy.title.as_deref(), Some("三个工具"));
        assert_eq!(copy.body.as_deref(), Some("这是一段正文。"));
        assert_eq!(copy.tags, vec!["工具", "效率"]);
        assert!(copy.has_content());

        // 正文里自带的 `## 小节` 不是小节边界，不能被截断。
        let nested = "# 发布文案\n\n## 推荐标题\nT\n\n## 正文（可直接发布）\n第一段\n\n## 小节\n第二段\n\n## 话题标签\n#a #a #b\n";
        let copy = parse_publish_copy(nested);
        assert_eq!(copy.title.as_deref(), Some("T"));
        assert_eq!(copy.body.as_deref(), Some("第一段\n\n## 小节\n第二段"));
        assert_eq!(copy.tags, vec!["a", "b"]);

        let empty_body = "## 推荐标题\nT\n\n## 正文\n\n\n## 话题标签\n#a\n";
        let copy = parse_publish_copy(empty_body);
        assert_eq!(copy.body, None);
        assert_eq!(copy.title.as_deref(), Some("T"));

        let nothing = parse_publish_copy("# 只是标题\n\n随便写点");
        assert!(!nothing.has_content());

        // 任一小节单独出现都算有内容（has_content 的三个分支各钉一次）。
        let only_title = parse_publish_copy("## 推荐标题\n仅标题\n");
        assert!(only_title.has_content());
        assert_eq!(only_title.title.as_deref(), Some("仅标题"));
        assert_eq!(only_title.body, None);
        assert!(only_title.tags.is_empty());
        let only_body = parse_publish_copy("## 正文\n只有正文。\n");
        assert!(only_body.has_content());
        assert_eq!(only_body.body.as_deref(), Some("只有正文。"));
        let only_tags = parse_publish_copy("## 话题标签\n#工具\n");
        assert!(only_tags.has_content());
        assert_eq!(only_tags.tags, vec!["工具"]);

        // 标题只取首个非空行；重复的正文小节只认第一段，不被后一段覆盖。
        let repeated = parse_publish_copy(
            "## 推荐标题\n第一行\n第二行\n\n## 正文\n第一段\n\n## 正文\n第二段\n",
        );
        assert_eq!(repeated.title.as_deref(), Some("第一行"));
        assert_eq!(repeated.body.as_deref(), Some("第一段"));
    }

    #[test]
    fn run_package_all_builds_all_five_packages_and_manifest() {
        let (root, args) = workspace("package-all-happy");
        let text = run_package_all(&root, &args, false).unwrap();
        for needle in [
            "[通过] 小红书",
            "[通过] 抖音",
            "[通过] 快手",
            "[通过] 视频号",
            "[通过] B 站",
            "不登录、不上传、不发布",
            "整体通过：true",
            "moonpub publish-all",
            "mark-published",
            "--material",
        ] {
            assert!(text.contains(needle), "missing {needle:?} in:\n{text}");
        }
        let out = root.join("pkg");
        let manifest = read_json(&out.join("manifest.json"));
        assert_eq!(manifest["schema_version"], "package-all/v1");
        assert_eq!(manifest["command"], "package-all");
        assert_eq!(manifest["publish_action"], "none");
        assert_eq!(manifest["overall_passed"], true);
        assert_eq!(manifest["inputs"]["slug"], "demo");
        assert_eq!(manifest["inputs"]["title"]["value"], "三个工具");
        assert_eq!(manifest["inputs"]["title"]["source"], "publish-copy");
        assert_eq!(manifest["inputs"]["tags"]["value"], "工具|效率");
        assert_eq!(manifest["inputs"]["tags"]["source"], "publish-copy");
        assert_eq!(manifest["inputs"]["copy"]["source"], "publish-copy");
        assert!(
            manifest["inputs"]["copy"]["path"]
                .as_str()
                .unwrap()
                .ends_with("shared/copy.txt")
        );
        assert_eq!(
            manifest["inputs"]["platforms"],
            json!(["xhs", "douyin", "kuaishou", "channels", "bili"])
        );
        assert_eq!(manifest["failed_platforms"], json!([]));
        assert_eq!(manifest["not_passed_platforms"], json!([]));
        for (id, dir) in [
            ("xhs", "xhs"),
            ("douyin", "douyin"),
            ("kuaishou", "kuaishou"),
            ("channels", "channels-image-post"),
            ("bili", "bili"),
        ] {
            let entry = &manifest["platforms"][id];
            assert_eq!(entry["status"], "built", "{id}");
            assert_eq!(entry["overall_passed"], true, "{id}");
            assert!(entry["failure_hint"].is_null(), "{id}");
            assert!(entry["error"].is_null(), "{id}");
            assert!(entry["out"].as_str().unwrap().ends_with(dir), "{id}");
        }
        let next = manifest["next_step"].as_str().unwrap();
        assert!(next.starts_with("moonpub publish-all "), "{next}");
        assert!(
            next.contains("--platforms xhs,douyin,kuaishou,wechat-channels,bili"),
            "{next}"
        );
        assert!(next.contains("--material "), "{next}");
        assert!(next.contains(&out.display().to_string()), "{next}");
        for flag in [
            "--xhs-package",
            "--douyin-package",
            "--kuaishou-package",
            "--channels-package",
            "--bili-package",
        ] {
            assert!(!next.contains(flag), "unexpected {flag} in {next}");
        }

        assert_eq!(
            read_json(&out.join("xhs/compliance.json"))["publish_action"],
            "none"
        );
        assert_eq!(
            read_json(&out.join("douyin/manifest.json"))["publish_action"],
            "none"
        );
        assert_eq!(
            read_json(&out.join("kuaishou/manifest.json"))["publish_action"],
            "none"
        );
        assert_eq!(
            read_json(&out.join("channels-image-post/compliance.json"))["publish_action"],
            "manual"
        );
        assert_eq!(
            read_json(&out.join("bili/manifest.json"))["publish_action"],
            "none"
        );
        let bili_text = fs::read_to_string(out.join("bili/text.txt")).unwrap();
        assert!(bili_text.contains("#工具# #效率#"), "{bili_text}");
        assert!(
            fs::read_to_string(out.join("bili/README.md"))
                .unwrap()
                .contains("--bili-package")
        );
        assert_eq!(
            fs::read_to_string(out.join("channels-image-post/title.txt"))
                .unwrap()
                .trim(),
            "三个工具"
        );

        let mut json_args = args.clone();
        json_args.out = root.join("pkg-json");
        let json_body = run_package_all(&root, &json_args, true).unwrap();
        let parsed: Value = serde_json::from_str(&json_body).unwrap();
        assert_eq!(parsed["schema_version"], "package-all/v1");
        assert_eq!(parsed["overall_passed"], true);
        assert_eq!(
            parsed["next_step"],
            read_json(&root.join("pkg-json/manifest.json"))["next_step"]
        );
    }

    #[test]
    fn default_publish_copy_tags_fail_xhs_until_allow_terms() {
        let (root, mut args) = workspace("package-all-default-tags");
        fs::write(
            root.join("demo.publish-copy.md"),
            "## 推荐标题\n三个工具\n\n## 正文（可直接发布）\n这是一段正文。\n\n## 话题标签\n#内容创作 #工具推荐 #公众号运营\n",
        )
        .unwrap();
        let err = run_package_all(&root, &args, false).unwrap_err();
        let message = err.to_string();
        for needle in [
            "部分平台打包失败",
            "小红书",
            "禁词",
            "公众号",
            "--allow-terms",
            "manifest 已写入",
        ] {
            assert!(
                message.contains(needle),
                "missing {needle:?} in:\n{message}"
            );
        }
        let manifest = read_json(&root.join("pkg/manifest.json"));
        assert_eq!(manifest["overall_passed"], false);
        assert_eq!(manifest["failed_platforms"], json!(["xhs"]));
        assert_eq!(manifest["not_passed_platforms"], json!([]));
        assert_eq!(manifest["platforms"]["xhs"]["status"], "error");
        assert!(
            manifest["platforms"]["xhs"]["error"]
                .as_str()
                .unwrap()
                .contains("公众号")
        );
        assert!(manifest["platforms"]["xhs"]["overall_passed"].is_null());
        for id in ["douyin", "kuaishou", "channels", "bili"] {
            assert_eq!(manifest["platforms"][id]["status"], "built", "{id}");
            assert_eq!(manifest["platforms"][id]["overall_passed"], true, "{id}");
        }
        let next = manifest["next_step"].as_str().unwrap();
        assert!(
            next.contains("--platforms douyin,kuaishou,wechat-channels,bili "),
            "{next}"
        );
        assert!(next.contains("--material "), "{next}");

        let out_two = root.join("pkg-allowed");
        args.out = out_two.clone();
        args.allow_terms = Some("公众号".to_owned());
        let text = run_package_all(&root, &args, false).unwrap();
        assert!(text.contains("整体通过：true"), "{text}");
        let manifest = read_json(&out_two.join("manifest.json"));
        assert_eq!(manifest["overall_passed"], true);
        assert_eq!(manifest["inputs"]["allow_terms"], "公众号");
        assert_eq!(manifest["platforms"]["xhs"]["overall_passed"], true);
    }

    #[test]
    fn explicit_flags_override_publish_copy_and_forward_ai_music() {
        let (root, mut args) = workspace("package-all-overrides");
        let copy_file = root.join("custom-copy.txt");
        fs::write(&copy_file, "自定义正文，不含日期。\n").unwrap();
        let canonical_copy = fs::canonicalize(&copy_file).unwrap();
        args.title = Some("总标题".to_owned());
        args.douyin_title = Some("抖音标题".to_owned());
        args.tags = Some("工具|效率".to_owned());
        args.copy_file = Some(copy_file);
        args.ai_generated = true;
        args.music = Some("春节".to_owned());
        let text = run_package_all(&root, &args, false).unwrap();
        assert!(
            text.contains("输入来源：标题=--title｜标签=--tags｜正文=--copy-file"),
            "{text}"
        );
        let out = root.join("pkg");
        let manifest = read_json(&out.join("manifest.json"));
        assert_eq!(manifest["inputs"]["title"]["value"], "总标题");
        assert_eq!(manifest["inputs"]["title"]["source"], "--title");
        assert_eq!(manifest["inputs"]["tags"]["source"], "--tags");
        assert_eq!(manifest["inputs"]["copy"]["source"], "--copy-file");
        assert_eq!(
            manifest["inputs"]["copy"]["path"],
            canonical_copy.display().to_string()
        );
        assert_eq!(manifest["inputs"]["music"], "春节");
        assert_eq!(manifest["inputs"]["ai_generated"], true);

        let douyin_manifest = read_json(&out.join("douyin/manifest.json"));
        assert_eq!(douyin_manifest["title"], "抖音标题");
        assert_eq!(douyin_manifest["music"], "春节");
        assert_eq!(
            read_json(&out.join("douyin/checks.json"))["ai_declaration_required"],
            true
        );
        let kuaishou_manifest = read_json(&out.join("kuaishou/manifest.json"));
        assert_eq!(kuaishou_manifest["title"], "总标题");
        assert_eq!(
            read_json(&out.join("kuaishou/checks.json"))["ai_declaration_required"],
            true
        );
        let xhs_compliance = read_json(&out.join("xhs/compliance.json"));
        assert_eq!(xhs_compliance["topic_tags"], json!(["工具", "效率"]));
        assert_eq!(xhs_compliance["ai_generated"], true);
        assert_eq!(
            read_json(&out.join("xhs/note-01/checks.json"))["ai_declaration_required"],
            true
        );
        let bili_checks = read_json(&out.join("bili/checks.json"));
        assert_eq!(bili_checks["ai_declaration_required"], true);
        let channels_compliance = read_json(&out.join("channels-image-post/compliance.json"));
        assert_eq!(channels_compliance["ai_declaration_required"], true);
        let bili_text = fs::read_to_string(out.join("bili/text.txt")).unwrap();
        assert!(bili_text.contains("自定义正文，不含日期。"));
        assert!(bili_text.contains("#工具# #效率#"), "{bili_text}");
    }

    /// 文章 frontmatter `ai_generated: true`（AI 写作命令自动写入）不靠 `--ai` 也要流进
    /// 全部平台的包与 manifest：每个包的 `ai_declaration_required` 与小红书的
    /// `compliance.json.ai_generated` 必须一致。
    #[test]
    fn article_frontmatter_ai_declaration_flows_into_every_package() {
        let (root, args) = workspace("package-all-frontmatter-ai");
        fs::write(
            root.join("demo.md"),
            "---\ntitle: 三个工具\nai_generated: true\n---\n\n# 三个工具\n\n正文。\n",
        )
        .unwrap();
        assert!(!args.ai_generated);
        run_package_all(&root, &args, false).unwrap();
        let out = root.join("pkg");
        let manifest = read_json(&out.join("manifest.json"));
        assert_eq!(manifest["inputs"]["ai_generated"], true);
        assert_eq!(
            read_json(&out.join("xhs/compliance.json"))["ai_generated"],
            true
        );
        for checks in [
            "xhs/note-01/checks.json",
            "douyin/checks.json",
            "kuaishou/checks.json",
            "channels-image-post/compliance.json",
            "bili/checks.json",
        ] {
            assert_eq!(
                read_json(&out.join(checks))["ai_declaration_required"],
                true,
                "{checks}"
            );
        }
    }

    #[test]
    fn missing_publish_copy_leaves_sources_null_and_uses_placeholders() {
        let (root, args) = workspace("package-all-no-copy");
        fs::remove_file(root.join("demo.publish-copy.md")).unwrap();
        let text = run_package_all(&root, &args, false).unwrap();
        assert!(
            text.contains("未找到（不代写标题/正文/标签"),
            "missing placeholder note in:\n{text}"
        );
        assert!(
            text.contains("输入来源：标题=无｜标签=无｜正文=无"),
            "{text}"
        );
        let out = root.join("pkg");
        let manifest = read_json(&out.join("manifest.json"));
        assert!(manifest["inputs"]["publish_copy"].is_null());
        assert!(manifest["inputs"]["title"]["value"].is_null());
        assert!(manifest["inputs"]["title"]["source"].is_null());
        assert!(manifest["inputs"]["tags"]["value"].is_null());
        assert!(manifest["inputs"]["tags"]["source"].is_null());
        assert!(manifest["inputs"]["copy"]["path"].is_null());
        assert!(manifest["inputs"]["copy"]["source"].is_null());
        assert_eq!(manifest["overall_passed"], true);

        let douyin_manifest = read_json(&out.join("douyin/manifest.json"));
        assert_eq!(douyin_manifest["title"], "请在此填写标题");
        let caption = fs::read_to_string(out.join("douyin/caption.txt")).unwrap();
        assert!(
            caption.contains("（请在此填写正文；本包不代写内容）"),
            "{caption}"
        );
        let kuaishou_manifest = read_json(&out.join("kuaishou/manifest.json"));
        assert_eq!(kuaishou_manifest["title"], "请在此填写标题");
        let xhs_compliance = read_json(&out.join("xhs/compliance.json"));
        assert_eq!(xhs_compliance["source_kind"], "cards");
        assert_eq!(xhs_compliance["notes"][0]["title"], "三个工具");
        assert!(!out.join("channels-image-post/title.txt").exists());
        let bili_checks = read_json(&out.join("bili/checks.json"));
        assert_eq!(bili_checks["passed"], true);
        assert_eq!(bili_checks["text_is_placeholder"], true);
    }

    #[test]
    fn platforms_subset_skips_unselected() {
        let (root, mut args) = workspace("package-all-subset");
        args.platforms = PackagePlatform::parse_list("xhs,channels,小红书").unwrap();
        let text = run_package_all(&root, &args, false).unwrap();
        assert!(text.contains("[跳过] 抖音（未选择）"), "{text}");
        assert!(text.contains("[跳过] 快手（未选择）"), "{text}");
        assert!(text.contains("[跳过] B 站（未选择）"), "{text}");
        assert!(text.contains("[通过] 视频号"), "{text}");
        assert!(!text.contains("mark-published"), "{text}");
        let out = root.join("pkg");
        let manifest = read_json(&out.join("manifest.json"));
        assert_eq!(manifest["inputs"]["platforms"], json!(["xhs", "channels"]));
        for id in ["douyin", "kuaishou", "bili"] {
            assert_eq!(manifest["platforms"][id]["status"], "skipped", "{id}");
            assert!(
                manifest["platforms"][id]["overall_passed"].is_null(),
                "{id}"
            );
            assert!(manifest["platforms"][id]["error"].is_null(), "{id}");
        }
        assert!(!out.join("douyin").exists());
        assert!(!out.join("kuaishou").exists());
        assert!(!out.join("bili").exists());
        let next = manifest["next_step"].as_str().unwrap();
        assert!(next.contains("--platforms xhs,wechat-channels "), "{next}");
        assert!(next.contains("--material "), "{next}");
    }

    #[test]
    fn max_images_is_clamped_to_each_platform_cap() {
        let (root, mut args) = workspace("package-all-clamp");
        args.max_images = 30;
        run_package_all(&root, &args, false).unwrap();
        let out = root.join("pkg");
        let manifest = read_json(&out.join("manifest.json"));
        assert_eq!(manifest["inputs"]["max_images"], 30);
        assert_eq!(manifest["platforms"]["xhs"]["status"], "built");
        assert_eq!(manifest["platforms"]["kuaishou"]["status"], "built");
        let compliance = read_json(&out.join("xhs/compliance.json"));
        assert_eq!(compliance["max_images_per_note"], 18);
        let douyin_manifest = read_json(&out.join("douyin/manifest.json"));
        assert_eq!(douyin_manifest["schema"], "douyin-package/v1");
        assert_eq!(manifest["platforms"]["bili"]["status"], "built");
        let bili_checks = read_json(&out.join("bili/checks.json"));
        assert_eq!(bili_checks["image_count_limit"], 9);
    }

    #[test]
    fn platform_build_error_still_writes_manifest_and_exits_build_failed() {
        let (root, mut args) = workspace("package-all-tag-error");
        args.tags = Some("a|b|c|d|e|f".to_owned());
        let err = run_package_all(&root, &args, false).unwrap_err();
        let message = err.to_string();
        for needle in [
            "部分平台打包失败",
            "抖音",
            "话题最多 5 个",
            "快手",
            "话题最多 3 个",
            "manifest 已写入",
        ] {
            assert!(
                message.contains(needle),
                "missing {needle:?} in:\n{message}"
            );
        }
        assert!(!message.contains("--allow-terms"), "{message}");
        let manifest = read_json(&root.join("pkg/manifest.json"));
        assert_eq!(manifest["overall_passed"], false);
        assert_eq!(manifest["failed_platforms"], json!(["douyin", "kuaishou"]));
        assert_eq!(manifest["not_passed_platforms"], json!([]));
        assert_eq!(manifest["platforms"]["douyin"]["status"], "error");
        assert!(
            manifest["platforms"]["douyin"]["error"]
                .as_str()
                .unwrap()
                .contains("话题最多 5 个")
        );
        assert_eq!(manifest["platforms"]["kuaishou"]["status"], "error");
        assert!(
            manifest["platforms"]["kuaishou"]["error"]
                .as_str()
                .unwrap()
                .contains("话题最多 3 个")
        );
        for id in ["xhs", "channels", "bili"] {
            assert_eq!(manifest["platforms"][id]["status"], "built", "{id}");
        }
        let next = manifest["next_step"].as_str().unwrap();
        assert!(
            next.contains("--platforms xhs,wechat-channels,bili "),
            "{next}"
        );
        assert!(next.contains("--material "), "{next}");
        assert!(!next.contains("douyin"), "{next}");
        assert!(!next.contains("kuaishou"), "{next}");
    }

    #[test]
    fn built_but_not_passed_stays_ok_and_reports_hint() {
        let (root, mut args) = workspace("package-all-not-passed");
        args.douyin_title = Some("字".repeat(21));
        let text = run_package_all(&root, &args, false).unwrap();
        assert!(text.contains("[未通过] 抖音"), "{text}");
        assert!(text.contains("标题 21 字超过 20 字上限"), "{text}");
        assert!(text.contains("整体通过：false"), "{text}");
        let out = root.join("pkg");
        let manifest = read_json(&out.join("manifest.json"));
        assert_eq!(manifest["overall_passed"], false);
        assert_eq!(manifest["failed_platforms"], json!([]));
        assert_eq!(manifest["not_passed_platforms"], json!(["douyin"]));
        assert_eq!(manifest["platforms"]["douyin"]["status"], "built");
        assert_eq!(manifest["platforms"]["douyin"]["overall_passed"], false);
        assert_eq!(
            manifest["platforms"]["douyin"]["failure_hint"],
            "标题 21 字超过 20 字上限"
        );
        let next = manifest["next_step"].as_str().unwrap();
        assert!(
            next.contains("--platforms xhs,kuaishou,wechat-channels,bili "),
            "{next}"
        );
        assert!(next.contains("--material "), "{next}");
    }

    #[test]
    fn forbidden_copy_marks_built_platforms_not_passed_without_next_step() {
        let (root, mut args) = workspace("package-all-forbidden");
        let copy_file = root.join("risky-copy.txt");
        fs::write(&copy_file, "访问 www.example.com 看详情。\n").unwrap();
        args.copy_file = Some(copy_file);
        let text = run_package_all(&root, &args, false).unwrap();
        assert!(text.contains("[未通过] 小红书"), "{text}");
        assert!(text.contains("[未通过] 抖音"), "{text}");
        assert!(text.contains("[未通过] 快手"), "{text}");
        assert!(text.contains("[未通过] 视频号"), "{text}");
        assert!(text.contains("[未通过] B 站"), "{text}");
        assert!(
            text.contains("没有可直接交给 publish-all 的通过包"),
            "{text}"
        );
        let manifest = read_json(&root.join("pkg/manifest.json"));
        assert_eq!(manifest["overall_passed"], false);
        assert_eq!(manifest["failed_platforms"], json!([]));
        assert_eq!(
            manifest["not_passed_platforms"],
            json!(["xhs", "douyin", "kuaishou", "channels", "bili"])
        );
        assert!(manifest["next_step"].is_null());
        for id in ["xhs", "douyin", "kuaishou", "channels", "bili"] {
            assert_eq!(manifest["platforms"][id]["status"], "built", "{id}");
            assert_eq!(manifest["platforms"][id]["overall_passed"], false, "{id}");
            assert!(
                manifest["platforms"][id]["failure_hint"].is_string(),
                "{id}"
            );
        }
        assert_eq!(
            manifest["platforms"]["douyin"]["failure_hint"],
            "禁词命中 www.、站外域名（www.example.com）"
        );
        assert_eq!(
            manifest["platforms"]["kuaishou"]["failure_hint"],
            "禁词命中 www.、站外域名（www.example.com）"
        );
        assert_eq!(
            manifest["platforms"]["bili"]["failure_hint"],
            "禁词命中 www.、站外域名（www.example.com）"
        );
    }

    #[test]
    fn platform_failure_hint_falls_back_and_respects_passed_flag() {
        let empty = json!({});
        assert_eq!(
            platform_failure_hint(PackagePlatform::Kuaishou, &empty, Some(true)),
            None
        );
        assert_eq!(
            platform_failure_hint(PackagePlatform::Kuaishou, &empty, None),
            None
        );
        assert_eq!(
            platform_failure_hint(PackagePlatform::Kuaishou, &empty, Some(false)).as_deref(),
            Some("未通过，详见该平台包内 checks.json / compliance.json")
        );
        let hits = json!({"forbidden_hits": ["www.", "扫码"], "title_chars": 3});
        assert_eq!(
            platform_failure_hint(PackagePlatform::Douyin, &hits, Some(false)).as_deref(),
            Some("禁词命中 www.、扫码")
        );
        let long_title = json!({"forbidden_hits": [], "title_chars": 21});
        assert_eq!(
            platform_failure_hint(PackagePlatform::Douyin, &long_title, Some(false)).as_deref(),
            Some("标题 21 字超过 20 字上限")
        );
        assert_eq!(
            platform_failure_hint(PackagePlatform::Kuaishou, &long_title, Some(false)).as_deref(),
            Some("未通过，详见该平台包内 checks.json / compliance.json")
        );
        // 恰好 20 字不算超过上限（边界是严格大于）。
        let exact_title = json!({"forbidden_hits": [], "title_chars": 20});
        assert_eq!(
            platform_failure_hint(PackagePlatform::Douyin, &exact_title, Some(false)).as_deref(),
            Some("未通过，详见该平台包内 checks.json / compliance.json")
        );
        let both = json!({"forbidden_hits": ["扫码"], "title_chars": 21});
        assert_eq!(
            platform_failure_hint(PackagePlatform::Douyin, &both, Some(false)).as_deref(),
            Some("禁词命中 扫码；标题 21 字超过 20 字上限")
        );
        let explicit = json!({"failure_hint": "自带的提示", "forbidden_hits": ["扫码"]});
        assert_eq!(
            platform_failure_hint(PackagePlatform::Xhs, &explicit, Some(false)).as_deref(),
            Some("自带的提示")
        );
        let long_text = json!({"forbidden_hits": [], "text_chars": 2001});
        assert_eq!(
            platform_failure_hint(PackagePlatform::Bili, &long_text, Some(false)).as_deref(),
            Some("正文 2001 字超过 2000 字上限")
        );
        let exact_text = json!({"forbidden_hits": [], "text_chars": 2000});
        assert_eq!(
            platform_failure_hint(PackagePlatform::Bili, &exact_text, Some(false)).as_deref(),
            Some("未通过，详见该平台包内 checks.json / compliance.json")
        );
        let bili_both = json!({"forbidden_hits": ["扫码"], "text_chars": 2001});
        assert_eq!(
            platform_failure_hint(PackagePlatform::Bili, &bili_both, Some(false)).as_deref(),
            Some("禁词命中 扫码；正文 2001 字超过 2000 字上限")
        );
    }

    #[test]
    fn manifest_passed_rules() {
        assert!(manifest_passed(&test_shared(), &[outcome("skipped", None)]));
        assert!(manifest_passed(
            &test_shared(),
            &[outcome("built", Some(true))]
        ));
        assert!(!manifest_passed(
            &test_shared(),
            &[outcome("built", Some(false))]
        ));
        assert!(!manifest_passed(&test_shared(), &[outcome("built", None)]));
        assert!(!manifest_passed(&test_shared(), &[outcome("error", None)]));
    }

    #[test]
    fn quote_arg_matches_shell_quoting_rules() {
        assert_eq!(quote_arg("/tmp/pkg/xhs"), "/tmp/pkg/xhs");
        assert_eq!(quote_arg("A1_b-c.d"), "A1_b-c.d");
        assert_eq!(quote_arg(""), "''");
        assert_eq!(quote_arg("hello world"), "'hello world'");
        assert_eq!(quote_arg("it's"), "'it'\\''s'");
        assert_eq!(quote_arg("中文 路径"), "'中文 路径'");
    }

    #[test]
    fn next_step_and_mark_published_quote_paths_with_spaces() {
        let (root, mut args) = workspace("package-all-space");
        args.out = root.join("pkg dir");
        run_package_all(&root, &args, false).unwrap();
        let manifest = read_json(&root.join("pkg dir/manifest.json"));
        let next = manifest["next_step"].as_str().unwrap();
        assert!(next.contains("--material '"), "{next}");
        assert!(next.contains("pkg dir'"), "{next}");
    }

    #[test]
    fn missing_cards_reports_the_cards_hint() {
        let (root, args) = workspace("package-all-no-cards");
        fs::remove_dir_all(root.join("demo.cards")).unwrap();
        let err = run_package_all(&root, &args, false)
            .unwrap_err()
            .to_string();
        assert!(err.contains("找不到卡片目录"), "{err}");
        assert!(err.contains("moonpub cards <article.md> --png"), "{err}");
    }

    #[test]
    fn explicit_relative_cards_and_publish_copy_resolve_against_article_dir() {
        let (root, mut args) = workspace("package-all-relative");
        fs::rename(root.join("demo.cards"), root.join("custom.cards")).unwrap();
        fs::write(root.join("source-copy.md"), PUBLISH_COPY).unwrap();
        args.cards = Some(PathBuf::from("custom.cards"));
        args.publish_copy = Some(PathBuf::from("source-copy.md"));
        let text = run_package_all(&root, &args, false).unwrap();
        assert!(text.contains("整体通过：true"), "{text}");
        let manifest = read_json(&root.join("pkg/manifest.json"));
        assert!(
            manifest["inputs"]["cards"]
                .as_str()
                .unwrap()
                .ends_with("custom.cards")
        );
        assert!(
            manifest["inputs"]["publish_copy"]
                .as_str()
                .unwrap()
                .ends_with("source-copy.md")
        );
    }

    #[test]
    fn absolute_cards_directory_outside_article_dir_is_accepted() {
        let (root, mut args) = workspace("package-all-abs-cards");
        let elsewhere = temp_root("package-all-abs-cards-src").unwrap();
        let cards = elsewhere.join("external.cards");
        cards_fixture(&cards, "三个工具");
        args.cards = Some(cards);
        args.out = root.join("pkg-abs");
        let text = run_package_all(&root, &args, false).unwrap();
        assert!(text.contains("整体通过：true"), "{text}");
        let manifest = read_json(&args.out.join("manifest.json"));
        assert!(
            manifest["inputs"]["cards"]
                .as_str()
                .unwrap()
                .ends_with("external.cards"),
            "{}",
            manifest["inputs"]["cards"]
        );
    }

    #[test]
    fn explicit_missing_paths_report_their_flags() {
        let (root, mut args) = workspace("package-all-missing-flags");
        args.cards = Some(PathBuf::from("ghost.cards"));
        let err = run_package_all(&root, &args, false)
            .unwrap_err()
            .to_string();
        assert!(err.contains("找不到卡片目录 ghost.cards"), "{err}");
        assert!(err.contains("--cards"), "{err}");

        args.cards = None;
        args.publish_copy = Some(PathBuf::from("ghost-copy.md"));
        let err = run_package_all(&root, &args, false)
            .unwrap_err()
            .to_string();
        assert!(err.contains("发布文案文件 ghost-copy.md 不存在"), "{err}");
        assert!(err.contains("--publish-copy"), "{err}");

        args.publish_copy = None;
        args.copy_file = Some(root.join("ghost-backup.md"));
        let err = run_package_all(&root, &args, false)
            .unwrap_err()
            .to_string();
        assert!(err.contains("--copy-file"), "{err}");
        assert!(err.contains("不存在"), "{err}");
    }

    #[test]
    fn publish_copy_without_known_sections_is_rejected() {
        let (root, mut args) = workspace("package-all-empty-copy");
        fs::write(
            root.join("demo.publish-copy.md"),
            "只有一段文字，没有小节。",
        )
        .unwrap();
        let err = run_package_all(&root, &args, false)
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("没有识别出 推荐标题 / 正文 / 话题标签 小节"),
            "{err}"
        );

        args.publish_copy = Some(root.join("explicit-empty.md"));
        fs::write(root.join("explicit-empty.md"), "也没有小节").unwrap();
        let err = run_package_all(&root, &args, false)
            .unwrap_err()
            .to_string();
        assert!(err.contains("没有识别出"), "{err}");
    }

    #[test]
    fn missing_or_directory_article_is_rejected() {
        let (root, mut args) = workspace("package-all-article-errors");
        args.article = PathBuf::from("ghost.md");
        let err = run_package_all(&root, &args, false)
            .unwrap_err()
            .to_string();
        assert!(err.contains("找不到文章"), "{err}");
        assert!(err.contains("ghost.md"), "{err}");

        fs::create_dir_all(root.join("folder.md")).unwrap();
        args.article = PathBuf::from("folder.md");
        let err = run_package_all(&root, &args, false)
            .unwrap_err()
            .to_string();
        assert!(err.contains("文章路径不是文件"), "{err}");
    }
}
