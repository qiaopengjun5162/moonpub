//! 一条视频要发出去，先在这里变成一份**可判读的载荷**。
//!
//! # 为什么校验放在这一层
//!
//! `docs/MULTIPLATFORM_PUBLISH_ARCHITECTURE_ZH.md` 第二节的分工是「统一流程与结果的
//! 语言，不统一内容载荷的形状」：字段上限、格式判据、隐私档位这些是 YouTube 自己的事，
//! 所以它们住在这里，不进 `receipt`，也不进工作流层。放在这里的直接好处是**全部可单测**——
//! 一次上传要真账号、真网络、真配额，而「标题超长按平台口径会被拒」这件事不需要花配额
//! 就能验。
//!
//! # 判据的分寸：确定的才拦，不确定的只说
//!
//! 只有「平台文档写死且我们比它更宽或相等」的才硬拦（标题 100 字符是 `videos.insert`
//! 页面写明的）。标签总长度这类**我们没有真机复核过**的上限一律只提示不拦：误拦一次，
//! 用户面对的是一个连自己写得下的标题都发不出去的 CLI，比平台返回一句 `parameterInvalid`
//! 难查得多。这与 `copy_risk`、`preflight --links` 同一条判据（误报代价高于漏报）。
//!
//! # 文件是「读一遍字节」而不是「相信扩展名」
//!
//! 上传格式写错平台会以 `invalid` 收尾，而那句错误不会告诉你「你传的是改名的 mkv」。
//! 所以 [`detect_format`] 读容器魔数，扩展名只用来做交叉提示。这条与 `media_meta` 的
//! 「魔数认格式」同一口径（但本模块不 import 它——它管图片，视频判据在这里）。

use std::path::{Path, PathBuf};

use crate::error::AppError;

/// 标题长度上限：`videos.insert` 的 `snippet.title` 写明 maximum length: 100 characters。
///
/// 按 **char**（不是 byte）算：中文标题按 UTF-8 算字节会到 300，按平台口径仍是 100 字。
pub(crate) const TITLE_MAX_CHARS: usize = 100;

/// 描述长度上限：`snippet.description` 写明 maximum length: 5000 characters。
pub(crate) const DESCRIPTION_MAX_CHARS: usize = 5000;

/// 标签总长度的**提示**阈值（非硬拦，见模块头的分寸说明）。
///
/// 平台侧口径本轮没有真机复核过，所以它只产出一行提示，不改变 `Ok/Err`。
pub(crate) const TAGS_TOTAL_HINT_CHARS: usize = 500;

/// 隐私档位。对应 `status.privacyStatus`。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Privacy {
    Private,
    Unlisted,
    Public,
}

impl Privacy {
    /// 平台字段值，只有一份，别在调用点手抄。
    pub(crate) fn wire(self) -> &'static str {
        match self {
            Self::Private => "private",
            Self::Unlisted => "unlisted",
            Self::Public => "public",
        }
    }

    /// 是否真的对公众可见——回执文案要区分「上传成功」与「别人能看到」。
    pub(crate) fn is_public(self) -> bool {
        matches!(self, Self::Public)
    }

    /// 接受用户写的隐私档位（大小写不敏感）。
    ///
    /// 解析规则只在这一份：`cli` 的 `--privacy` 与测试都走它，否则「报错里列的可选值」
    /// 与「真正接受的值」会各自漂移。
    pub(crate) fn parse(value: &str) -> Result<Self, AppError> {
        match value.to_ascii_lowercase().as_str() {
            "private" => Ok(Self::Private),
            "unlisted" => Ok(Self::Unlisted),
            "public" => Ok(Self::Public),
            other => Err(AppError::MissingValueString(format!(
                "--privacy 只接受 {PRIVACY_CHOICES}，收到 `{other}`"
            ))),
        }
    }
}

/// 认出来的容器格式与其 MIME。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum VideoFormat {
    Mp4,
    Mov,
    Matroska,
    WebM,
    Avi,
    /// 魔数认不出：交给平台判断，本地只提示，不拦。
    Unknown,
}

impl VideoFormat {
    /// `X-Upload-Content-Type` 与 multipart part 的 `Content-Type` 用的值。
    pub(crate) fn mime(self) -> &'static str {
        match self {
            Self::Mp4 => "video/mp4",
            Self::Mov => "video/quicktime",
            Self::Matroska => "video/x-matroska",
            Self::WebM => "video/webm",
            Self::Avi => "video/x-msvideo",
            // 平台明确接受 application/octet-stream（方案第五节的接口事实清单），
            // 所以认不出时不该编一个 mp4 上去。
            Self::Unknown => "application/octet-stream",
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Mp4 => "mp4",
            Self::Mov => "mov",
            Self::Matroska => "mkv",
            Self::WebM => "webm",
            Self::Avi => "avi",
            Self::Unknown => "unknown container",
        }
    }
}

/// 读容器魔数。
///
/// 只看头部这几个字节，不解析 box 结构：目的不是当播放器，是把「改名的文件」和
/// 「真发上去才会知道的 invalid」提前一步说清楚。
pub(crate) fn detect_format(header: &[u8]) -> VideoFormat {
    // ISO BMFF（mp4/mov/m4v）：offset 4..8 == "ftyp"。mov 与 mp4 共用盒结构，
    // 靠 major brand 才分得开（qt  / mp42 / isom…），这里只按扩展名做二次归属。
    if header.len() >= 12 && &header[4..8] == b"ftyp" {
        return match &header[8..12] {
            b"qt  " => VideoFormat::Mov,
            _ => VideoFormat::Mp4,
        };
    }
    // EBML：MKV 与 WebM 都以 1A 45 DF A3 开头，靠 DocType 字符串区分。
    if header.len() >= 16 && &header[0..4] == b"\x1a\x45\xdf\xa3" {
        let probe = &header[4..];
        if probe.windows(4).any(|w| w == b"webm") {
            return VideoFormat::WebM;
        }
        return VideoFormat::Matroska;
    }
    if header.len() >= 12 && &header[0..4] == b"RIFF" && &header[8..12] == b"AVI " {
        return VideoFormat::Avi;
    }
    VideoFormat::Unknown
}

/// 用魔数认格式，失败时返回 [`VideoFormat::Unknown`] 而不是报错（读不动文件另说）。
pub(crate) fn detect_format_of(path: &Path) -> Result<VideoFormat, AppError> {
    use std::io::Read;

    let mut file = std::fs::File::open(path).map_err(|error| {
        AppError::MissingValueString(format!("读视频文件失败（{}）：{error}", path.display()))
    })?;
    let mut header = [0u8; 44];
    let read = file
        .read(&mut header)
        .map_err(|error| AppError::MissingValueString(format!("读视频头部失败：{error}")))?;
    Ok(detect_format(&header[..read]))
}

/// 一次上传的全部决定。跨车道（API / 浏览器）共用同一份，避免「预演讲的和执行的不是」。
///
/// `pub` 不是对外 API 的承诺：它只是因为 `Command::Youtube` 是个 `pub` 变体，
/// 字段类型必须同样可达（与 `bili::cli::BiliCommand` / `image_post::PostImagesPlan` 同一
/// 形状）。模块本身在 `lib.rs` 里是私有的，外部 crate 拿不到。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoPlan {
    pub(crate) file: PathBuf,
    pub(crate) title: String,
    pub(crate) description: String,
    pub(crate) tags: Vec<String>,
    pub(crate) privacy: Privacy,
    /// 走哪条车道在计划里就是数据，不是「运行时才发现没凭据」。
    pub(crate) lane: Lane,
    /// 声明是否儿童向（`status.selfDeclaredMadeForKids`）。`None` = 不写这个字段，
    /// 让平台按账号默认处理——替用户做 COPPA 判断不是这个 CLI 的职权。
    pub(crate) made_for_kids: Option<bool>,
    pub(crate) execute: bool,
    /// `--headed`：显式要可见浏览器（首次登录/人工核对）；默认无头后台运行。
    pub(crate) headed: bool,
    /// `--article <article.md>`：关联文章 slug，供统一台账拦截与入账。
    pub(crate) article: Option<std::path::PathBuf>,
}

/// 用哪条链路发。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lane {
    /// 有 OAuth 凭据就用官方 API，没有就落到浏览器自动化。
    Auto,
    /// 只走 API：缺凭据直接失败，不许悄悄改成开浏览器（那会改变风险形状）。
    Api,
    /// 只走自动化：即使用户有 API 凭据也显式要求走页面。
    Browser,
}

impl Lane {
    /// 同 [`Privacy::parse`]：`--via cdp` 是 `browser` 的历史别名，不对外的选项不该
    /// 出现在报错文案里，所以这里匹配的词比 [`VIA_CHOICES`] 多一个是故意的。
    pub(crate) fn parse(value: &str) -> Result<Self, AppError> {
        match value.to_ascii_lowercase().as_str() {
            "auto" => Ok(Self::Auto),
            "api" => Ok(Self::Api),
            "browser" | "cdp" => Ok(Self::Browser),
            other => Err(AppError::MissingValueString(format!(
                "--via 只接受 {VIA_CHOICES}，收到 `{other}`"
            ))),
        }
    }
}

/// 广告法 `high-risk` 命中（与其它平台共用 `src/copy_risk.rs`），同 `word@origin` 只记一次。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct VideoCopyRiskFinding {
    pub word: String,
    pub origin: String,
}

/// 已经确认过存在、可以直接进车道的计划。
pub(crate) struct CheckedPlan {
    pub(crate) plan: VideoPlan,
    pub(crate) format: VideoFormat,
    pub(crate) size_bytes: u64,
    /// 只提示不拦的问题（例如标签总长度可能超平台口径）。
    pub(crate) warnings: Vec<String>,
    /// `--execute` 硬拒名单：标题 / 描述 / 标签里命中的 `high-risk` 广告法用语。
    pub(crate) copy_risk_high: Vec<VideoCopyRiskFinding>,
    /// `--article` 指向的文章 frontmatter 声明 `ai_generated: true`；预演警告、`--execute` 硬拒。
    pub(crate) ai_declaration_required: bool,
}

impl VideoPlan {
    /// 校验并补齐事实：文件存在且是普通文件、非空、标题非空、长度确定。
    ///
    /// 路径类报错统一走 [`path_error`]，不用 `AppError::InvalidArticlePath`——后者的
    /// 对外文案是「article path must point to a .md file」，套在视频上是句假话，而
    /// `error/v1` 的 `invalid_article_path` 会被调用方归成「文章输入有问题」。
    pub(crate) fn check(&self) -> Result<CheckedPlan, AppError> {
        let meta = std::fs::metadata(&self.file).map_err(|error| {
            path_error(format!(
                "读不到视频文件（{}）：{error}",
                self.file.display()
            ))
        })?;
        if !meta.is_file() {
            return Err(path_error(format!(
                "视频路径不是文件：{}",
                self.file.display()
            )));
        }
        if meta.len() == 0 {
            return Err(path_error(format!(
                "视频文件是 0 字节：{}",
                self.file.display()
            )));
        }

        let title_chars = self.title.chars().count();
        if title_chars == 0 {
            return Err(AppError::MissingValue("标题不能为空（--title）"));
        }
        if title_chars > TITLE_MAX_CHARS {
            return Err(AppError::MissingValueString(format!(
                "标题 {title_chars} 字符，超过平台上限 {TITLE_MAX_CHARS}（按字符算，中文一字算一个）"
            )));
        }
        let desc_chars = self.description.chars().count();
        if desc_chars > DESCRIPTION_MAX_CHARS {
            return Err(AppError::MissingValueString(format!(
                "描述 {desc_chars} 字符，超过平台上限 {DESCRIPTION_MAX_CHARS}"
            )));
        }

        let mut warnings = Vec::new();
        let tags_chars: usize = self.tags.iter().map(|tag| tag.chars().count()).sum();
        if tags_chars > TAGS_TOTAL_HINT_CHARS {
            warnings.push(format!(
                "标签总长 {tags_chars} 字符（提示阈值 {TAGS_TOTAL_HINT_CHARS}）：平台口径本轮未真机复核，只提示不拦，被拒时以平台错误为准"
            ));
        }
        for tag in &self.tags {
            if tag.trim().is_empty() {
                warnings
                    .push("有空白标签，已原样保留（平台会忽略或报错，不替用户改内容）".to_string());
                break;
            }
        }

        let format = detect_format_of(&self.file)?;
        if format == VideoFormat::Unknown {
            warnings.push(format!(
                "认不出容器格式（{}），按 {} 上传：扩展名与内容可能不一致",
                self.file.display(),
                VideoFormat::Unknown.mime()
            ));
        }
        if let Some(ext) = self
            .file
            .extension()
            .and_then(|ext| ext.to_str())
            .map(str::to_ascii_lowercase)
        {
            let claimed = match ext.as_str() {
                "mp4" | "m4v" => Some(VideoFormat::Mp4),
                "mov" => Some(VideoFormat::Mov),
                "mkv" => Some(VideoFormat::Matroska),
                "webm" => Some(VideoFormat::WebM),
                "avi" => Some(VideoFormat::Avi),
                _ => None,
            };
            // 以魔数为准，但认不出魔数时不比（否则每条 warning 都在说「我不知道」）。
            // 用 let-chain：仓库里这种写法已有 35 处（`src/cdp.rs`、`src/humanize.rs`），
            // MSRV 1.88 正是它稳定那一版，不需要为它多套一层 `if`。
            if let Some(claimed) = claimed
                && claimed != format
                && format != VideoFormat::Unknown
            {
                warnings.push(format!(
                    "扩展名写 .{ext} 但魔数是 {}，按魔数走",
                    format.label()
                ));
            }
        }

        let copy_risk_high = scan_video_copy_risk(self);
        if !copy_risk_high.is_empty() {
            warnings.push(video_copy_risk_warning(&copy_risk_high));
        }

        let ai_declaration_required = self
            .article
            .as_deref()
            .is_some_and(crate::article::article_ai_generated);
        if ai_declaration_required {
            warnings.push(crate::article::ai_declaration_warning("YouTube"));
        }

        Ok(CheckedPlan {
            plan: self.clone(),
            format,
            size_bytes: meta.len(),
            warnings,
            copy_risk_high,
            ai_declaration_required,
        })
    }
}

/// 重扫真正要发出去的文案：标题 / 非空描述 / 每个非空标签走 `scan_plain`，只收
/// `Level::High`（`notice` 只警告不拒）。浏览器车道目前只填标题与描述，但计划层按
/// API 车道的全部字段统一扫描——不替某条车道开后门。
pub(crate) fn scan_video_copy_risk(plan: &VideoPlan) -> Vec<VideoCopyRiskFinding> {
    let mut findings = Vec::new();
    collect_video_high_risk(&mut findings, &plan.title, "title");
    if !plan.description.trim().is_empty() {
        collect_video_high_risk(&mut findings, &plan.description, "desc");
    }
    for tag in &plan.tags {
        if !tag.trim().is_empty() {
            collect_video_high_risk(&mut findings, tag, "tags");
        }
    }
    findings
}

fn collect_video_high_risk(findings: &mut Vec<VideoCopyRiskFinding>, text: &str, origin: &str) {
    for hit in crate::copy_risk::scan_plain(text, origin).hits {
        if hit.level != crate::copy_risk::Level::High {
            continue;
        }
        let finding = VideoCopyRiskFinding {
            word: hit.word,
            origin: hit.origin,
        };
        if !findings.contains(&finding) {
            findings.push(finding);
        }
    }
}

/// 最多列 5 条 `word@origin`，超出只报总数。
fn list_video_copy_risk_findings(findings: &[VideoCopyRiskFinding]) -> String {
    const MAX_LISTED: usize = 5;
    let listed: Vec<String> = findings
        .iter()
        .take(MAX_LISTED)
        .map(|f| format!("{}@{}", f.word, f.origin))
        .collect();
    if findings.len() > MAX_LISTED {
        format!("{} 等 {} 处", listed.join("、"), findings.len())
    } else {
        listed.join("、")
    }
}

/// 预演警告：不挡预演，但 `--execute` 会凭它硬拒。
pub(crate) fn video_copy_risk_warning(findings: &[VideoCopyRiskFinding]) -> String {
    format!(
        "标题/描述/标签命中广告法高危词（high-risk）{} 处：{}；`--execute` 会在上传之前拒，\
         请先改文案后重试（notice 级只警告）",
        findings.len(),
        list_video_copy_risk_findings(findings)
    )
}

/// `--execute` 前的硬拒理由；干净返回 `None`。
pub(crate) fn video_copy_risk_refusal(findings: &[VideoCopyRiskFinding]) -> Option<String> {
    if findings.is_empty() {
        return None;
    }
    Some(format!(
        "标题/描述/标签命中广告法高危词（high-risk）{} 处：{}；拒绝 --execute；\
         请改 --title / --desc / --tag 后重试，或人工确认后在 YouTube Studio 内上传",
        findings.len(),
        list_video_copy_risk_findings(findings)
    ))
}

/// 路径/文件类校验失败的统一造错。
///
/// 单独一个函数而不是在四处直接 `AppError::MissingValueString`：`error/v1` 会把它
/// 归成 `missing_value`，而这几处的真实成因是「文件本身不能用」。对外码先按现状复用
/// （新增一个 `ErrorCode` 要改 `ALL` 与文档契约，见 `src/protocol/error.rs:520` 的
/// 同一取舍），但文案只有一份，改起来不会漏。
pub(crate) fn path_error(detail: String) -> AppError {
    AppError::MissingValueString(format!(
        "{detail}\n  先确认路径存在、可读，再重跑（预演不传文件，不会占配额）"
    ))
}

/// 解析 `--tag a,b,c`（逗号分隔，保留顺序，丢掉完全空的项）。
pub(crate) fn parse_tags(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(str::trim)
        .filter(|tag| !tag.is_empty())
        .map(str::to_string)
        .collect()
}

/// 对外列出的可选值，与上面两个 `parse` 的匹配分支一一对应（别名除外）。
///
/// 它不是手抄的装饰：`documented_choices_all_parse` 把每一个列出的词喂回 `parse`，
/// 漏改一个就会红。
pub(crate) const PRIVACY_CHOICES: &str = "private|unlisted|public";
pub(crate) const VIA_CHOICES: &str = "auto|api|browser";

#[cfg(test)]
mod tests {
    use super::{
        DESCRIPTION_MAX_CHARS, Lane, PRIVACY_CHOICES, Privacy, TAGS_TOTAL_HINT_CHARS,
        TITLE_MAX_CHARS, VIA_CHOICES, VideoCopyRiskFinding, VideoFormat, VideoPlan, detect_format,
        list_video_copy_risk_findings, parse_tags, video_copy_risk_refusal,
        video_copy_risk_warning,
    };
    use std::path::{Path, PathBuf};

    fn dir() -> PathBuf {
        std::env::temp_dir().join(format!("moonpub-youtube-plan-{}", std::process::id()))
    }

    fn file_named(name: &str, bytes: &[u8]) -> PathBuf {
        let dir = dir();
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let path = dir.join(name);
        std::fs::write(&path, bytes).expect("write fixture");
        path
    }

    fn plan(file: PathBuf) -> VideoPlan {
        VideoPlan {
            file,
            title: "一条测试视频".to_string(),
            description: String::new(),
            tags: Vec::new(),
            privacy: Privacy::Private,
            lane: Lane::Auto,
            made_for_kids: None,
            execute: false,
            headed: false,
            article: None,
        }
    }

    const MP4: &[u8] = b"\x00\x00\x00\x18ftypmp42\x00\x00\x00\x00mp42isom";
    const MOV: &[u8] = b"\x00\x00\x00\x14ftypqt  \x00\x00\x00\x00wide";
    const MKV: &[u8] = b"\x1a\x45\xdf\xa3\x01\x00\x00\x00\x00\x00\x00\x1f\x42\x82\x04matroska";
    const WEBM: &[u8] = b"\x1a\x45\xdf\xa3\x01\x00\x00\x00\x00\x00\x00\x1f\x42\x82\x02\x40\x85webm";

    /// 魔数判据逐格式点名。`Mp4` 与 `Mov` 共用 box 结构，靠 major brand 分开，
    /// 所以这两条不是重复——把 brand 判据删掉，mov 会被报成 mp4 而 MIME 就错了。
    #[test]
    fn container_magic_distinguishes_every_supported_format() {
        assert_eq!(detect_format(MP4), VideoFormat::Mp4);
        assert_eq!(detect_format(MOV), VideoFormat::Mov);
        assert_eq!(detect_format(MKV), VideoFormat::Matroska);
        assert_eq!(detect_format(WEBM), VideoFormat::WebM);
        assert_eq!(
            detect_format(b"RIFF\x00\x00\x00\x00AVI LIST"),
            VideoFormat::Avi
        );
        // 认不出就是认不出，不许猜成 mp4：编一个 MIME 上去，平台的报错会更难读。
        assert_eq!(detect_format(b"%PDF-1.7\n"), VideoFormat::Unknown);
        assert_eq!(detect_format(&[]), VideoFormat::Unknown);
        assert_eq!(detect_format(b"\x1a\x45\xdf"), VideoFormat::Unknown);
    }

    /// 每种格式的 MIME 必须互不相同，且 Unknown 必须是平台明确接受的那个值。
    #[test]
    fn every_format_has_a_distinct_mime_and_unknown_is_octet_stream() {
        let formats = [
            VideoFormat::Mp4,
            VideoFormat::Mov,
            VideoFormat::Matroska,
            VideoFormat::WebM,
            VideoFormat::Avi,
            VideoFormat::Unknown,
        ];
        let mimes: std::collections::BTreeSet<&str> = formats.iter().map(|f| f.mime()).collect();
        assert_eq!(
            mimes.len(),
            formats.len(),
            "MIME 有重复，说明某个格式写错了值"
        );
        assert_eq!(VideoFormat::Unknown.mime(), "application/octet-stream");
    }

    /// 格式短名逐个钉住，且必须互不相同。
    ///
    /// `label()` 不是内部标识，它出现在两句用户会读的话里：预演输出的 `format:` 行，
    /// 和「扩展名写 .x 但魔数是 y，按魔数走」那条 warning。把整个函数换成空串或
    /// `xyzzy`（2026-12-15 变异实测两个变异体都存活），warning 会变成「魔数是 ，按魔数
    /// 走」——话还在，但没人能从中看出自己的文件到底是什么。
    #[test]
    fn every_container_label_is_a_distinct_short_name() {
        assert_eq!(VideoFormat::Mp4.label(), "mp4");
        assert_eq!(VideoFormat::Mov.label(), "mov");
        assert_eq!(VideoFormat::Matroska.label(), "mkv");
        assert_eq!(VideoFormat::WebM.label(), "webm");
        assert_eq!(VideoFormat::Avi.label(), "avi");
        assert_eq!(VideoFormat::Unknown.label(), "unknown container");

        let labels = [
            VideoFormat::Mp4,
            VideoFormat::Mov,
            VideoFormat::Matroska,
            VideoFormat::WebM,
            VideoFormat::Avi,
            VideoFormat::Unknown,
        ]
        .iter()
        .map(|format| format.label())
        .collect::<std::collections::BTreeSet<&str>>();
        assert_eq!(
            labels.len(),
            6,
            "短名有重复，说明某个格式写错了值或者被换成了常量"
        );
    }

    /// 隐私档位的对外值只有一份，且 `is_public` 与它同步——回执文案「别人能不能看到」
    /// 靠这个方法，写成字段就会与 `privacy` 漂移。
    #[test]
    fn privacy_wire_values_are_pinned() {
        assert_eq!(Privacy::Private.wire(), "private");
        assert_eq!(Privacy::Unlisted.wire(), "unlisted");
        assert_eq!(Privacy::Public.wire(), "public");
        assert!(!Privacy::Private.is_public());
        assert!(!Privacy::Unlisted.is_public(), "unlisted 不是公开可见");
        assert!(Privacy::Public.is_public());
    }

    #[test]
    fn privacy_and_lane_parsing_reject_unknown_words() {
        assert_eq!(
            Privacy::parse("Public").unwrap(),
            Privacy::Public,
            "大小写不敏感，免得用户写 public 被判错"
        );
        assert!(Privacy::parse("secret").is_err());
        assert!(Privacy::parse("").is_err());
        assert_eq!(Lane::parse("cdp").unwrap(), Lane::Browser);
        assert!(Lane::parse("ftp").is_err());
    }

    /// 报错里列出的每个可选值都必须真能被 `parse` 接受。
    ///
    /// 这两份东西一个是文案、一个是行为，分开写迟早分叉：新增一档而忘改常量，用户看到
    /// 的菜单就比真实能力窄；反之照文案敲的命令会被拒。
    #[test]
    fn documented_choices_all_parse() {
        for choice in PRIVACY_CHOICES.split('|') {
            assert!(
                Privacy::parse(choice).is_ok(),
                "PRIVACY_CHOICES 列了 {choice}，但 Privacy::parse 不认"
            );
        }
        for choice in VIA_CHOICES.split('|') {
            assert!(
                Lane::parse(choice).is_ok(),
                "VIA_CHOICES 列了 {choice}，但 Lane::parse 不认"
            );
        }
        // 常量不能有空项：`x||y` 拆出空串，而 parse("") 是报错，上面两个循环会直接红，
        // 但这条断言把原因说清楚，免得只看到一个看不懂的失败。
        assert!(!PRIVACY_CHOICES.contains("||") && !VIA_CHOICES.contains("||"));
    }

    /// 标签解析：逗号分隔、trim、丢空项，但顺序必须保留（平台按顺序展示）。
    #[test]
    fn tag_parsing_keeps_order_and_drops_empties() {
        assert_eq!(
            parse_tags("rust, 微信 ,go,"),
            vec!["rust".to_string(), "微信".to_string(), "go".to_string()]
        );
        assert!(parse_tags(",, ,").is_empty());
    }

    #[test]
    fn missing_file_is_an_error_not_a_warning() {
        let error = plan(PathBuf::from("/definitely/not/here.mp4")).check();
        assert!(error.is_err(), "文件不存在必须立刻停，不能等到上传半途");
    }

    #[test]
    fn zero_byte_file_is_refused() {
        let path = file_named("zero.mp4", b"");
        assert!(plan(path).check().is_err(), "0 字节文件不该占一次上传配额");
    }

    #[test]
    fn empty_title_is_refused() {
        let path = file_named("titled.mp4", MP4);
        let mut p = plan(path);
        p.title.clear();
        assert!(p.check().is_err());
    }

    /// 长度按 char 算，且**边界两侧都要测**：只测超限，把 `>` 写成 `>=` 也能过；
    /// 只测合规，把上限改成 99 也能过。
    #[test]
    fn title_limit_counts_characters_not_bytes() {
        let path = file_named("long-title.mp4", MP4);

        let exactly = "字".repeat(TITLE_MAX_CHARS);
        assert_eq!(
            exactly.len(),
            TITLE_MAX_CHARS * "字".len(),
            "夹具本身要证明字节≠字符"
        );
        let mut p = plan(path.clone());
        p.title = exactly;
        assert!(p.check().is_ok(), "{TITLE_MAX_CHARS} 字符必须放行");

        let mut p = plan(path);
        p.title = "字".repeat(TITLE_MAX_CHARS + 1);
        assert!(p.check().is_err(), "超一个字符就该拦，这是平台写死的上限");
    }

    #[test]
    fn oversized_description_is_refused() {
        let path = file_named("long-desc.mp4", MP4);
        let mut p = plan(path);
        p.description = "x".repeat(DESCRIPTION_MAX_CHARS + 1);
        assert!(p.check().is_err());
    }

    /// 描述上限两侧都要测，理由与标题那条同一条纪律：只测超限，把 `>` 写成 `>=` 也能过。
    ///
    /// 更要紧的是这条判据管的是「一次配额 100 单位、传完才发现被拒就白烧」，所以恰好写满
    /// 5000 字符的描述必须放行——那是用户按平台口径写的合法输入。
    #[test]
    fn description_limit_is_tested_on_both_sides() {
        let path = file_named("desc-boundary.mp4", MP4);

        let mut p = plan(path.clone());
        p.description = "x".repeat(DESCRIPTION_MAX_CHARS);
        assert!(
            p.check().is_ok(),
            "恰好 {DESCRIPTION_MAX_CHARS} 字符必须放行，否则 `>` 被写成 `>=` 无人发现"
        );

        let mut p = plan(path);
        p.description = "x".repeat(DESCRIPTION_MAX_CHARS + 1);
        // 不用 `expect_err`：它要求 `CheckedPlan: Debug`，而给生产类型加 derive 只是为了
        // 测试方便，不值当。
        let error = match p.check() {
            Ok(_) => panic!("超一个字符就该拦"),
            Err(error) => error,
        };
        let text = error.to_string();
        assert!(
            text.contains("描述") && text.contains("超过平台上限"),
            "报错要说清是哪一段超了：{text}"
        );
    }

    /// 标签总长是**提示**而不是拦截，所以两侧都要钉：恰好等于阈值不提示，超一个字符才提示，
    /// 而且提示之后 `check()` 仍然成功。
    #[test]
    fn tags_hint_fires_only_above_the_threshold_and_never_blocks() {
        let path = file_named("tags.mp4", MP4);

        // 字面量而不是「阈值 / 2」：夹具若由被测常量算出来，常量改小它仍然自洽。
        assert_eq!(TAGS_TOTAL_HINT_CHARS, 500, "阈值变了要同步文档与本测试");
        let mut p = plan(path.clone());
        p.tags = vec!["a".repeat(250), "b".repeat(250)];
        let checked = p.check().expect("提示不该变成拦截");
        assert!(
            !checked.warnings.iter().any(|w| w.contains("标签总长")),
            "恰好等于阈值不该提示：`>` 被写成 `>=` 会在这里红 {:?}",
            checked.warnings
        );

        let mut p = plan(path);
        p.tags = vec!["a".repeat(250), "b".repeat(250), "c".to_string()];
        let checked = p.check().expect("提示不该变成拦截");
        let warning = checked
            .warnings
            .into_iter()
            .find(|w| w.contains("标签总长"))
            .expect("超阈值必须提示；`>` 写成 `<` 或 `==` 会在这里红");
        assert!(
            warning.contains(&format!("{} 字符", TAGS_TOTAL_HINT_CHARS + 1)),
            "提示要报出实际字符数：{warning}"
        );
    }

    /// 认不出格式**不拦**，但必须留下一句话。
    ///
    /// 这条守的是分寸：把它改成硬错误，用户的改名文件就再也发不出去；
    /// 把它彻底删掉，则会静默按 application/octet-stream 上传而无人知情。
    #[test]
    fn unknown_container_warns_but_still_passes() {
        let path = file_named("mystery.bin", b"not a video container at all");
        let checked = plan(path).check().expect("认不出格式不该拦");
        assert_eq!(checked.format, VideoFormat::Unknown);
        assert!(
            checked
                .warnings
                .iter()
                .any(|w| w.contains("认不出容器格式")),
            "警告必须落在输出里：{:?}",
            checked.warnings
        );
    }

    /// 扩展名与魔数不一致时以魔数为准，并说明做了什么。
    #[test]
    fn extension_conflict_with_magic_warns_and_defers_to_magic() {
        let path = file_named("actually-mkv.mp4", MKV);
        let checked = plan(path).check().expect("冲突只提示");
        assert_eq!(checked.format, VideoFormat::Matroska);
        assert!(
            checked.warnings.iter().any(|w| w.contains("按魔数走")),
            "{:?}",
            checked.warnings
        );
    }

    /// 每条扩展名 arm 都得被点到一次。
    ///
    /// 上面那条只走 `.mp4`，所以把 `"mov"` / `"mkv"` / `"webm"` / `"avi"` 四条 arm 逐条删掉，
    /// 全量测试仍然是绿的（2026-12-15 变异实测 4 个存活）。删掉一条的后果不是报错而是
    /// **少一条 warning**：`claimed` 变成 `None`，那行不一致就被默默咽下去。断言因此钉整句
    /// 文本（含短名），而不是钉「有没有 warning」。
    #[test]
    fn extension_conflict_is_named_for_every_supported_extension() {
        for (ext, magic, detected) in [
            ("mov", MP4, "mp4"),
            ("mkv", MOV, "mov"),
            ("webm", MKV, "mkv"),
            ("avi", WEBM, "webm"),
            ("mp4", MKV, "mkv"),
        ] {
            let path = file_named(&format!("mismatch.{ext}"), magic);
            let checked = plan(path).check().expect("冲突只提示不拦");
            let wanted = format!("扩展名写 .{ext} 但魔数是 {detected}，按魔数走");
            assert!(
                checked.warnings.iter().any(|w| w == &wanted),
                "{ext} 这条 arm 没被走到，或短名不是 {detected}：{:?}",
                checked.warnings
            );
        }
    }

    /// 真实大小要进计划：resumable 的 `X-Upload-Content-Length` 与「单请求 PUT」的
    /// 可行性判断都读它，不能等到发请求时才现算。
    #[test]
    fn checked_plan_carries_size() {
        let path = file_named("sized.mp4", MP4);
        let checked = plan(path.clone()).check().expect("check");
        assert_eq!(checked.size_bytes as usize, MP4.len());
        assert_eq!(checked.plan.file, path);
    }

    /// `check` 不改写用户的任何字段——预演讲的必须就是执行要发的。
    #[test]
    fn check_never_mutates_the_plan() {
        let path = file_named("immutable.mp4", MP4);
        let original = plan(path);
        let checked = original.clone().check().expect("check");
        assert_eq!(checked.plan, original);
        let _ = Path::new(&checked.plan.file);
    }

    /// 广告法高危词：标题 / 非空描述 / 每个非空标签各自扫描，只收 high-risk，同
    /// `word@origin` 去重；`check()` 不因高危词报错（硬拒留给 `--execute`），
    /// notice 级不进硬拒名单。
    #[test]
    fn copy_risk_scan_covers_title_description_and_tags_deduped() {
        let path = file_named("copy-risk.mp4", MP4);
        let clean = plan(path.clone()).check().expect("干净文案必须过");
        assert!(clean.copy_risk_high.is_empty());
        assert!(
            !clean.warnings.iter().any(|w| w.contains("广告法高危词")),
            "干净文案不该出现广告法警告：{:?}",
            clean.warnings
        );

        let mut p = plan(path.clone());
        p.title = "行业第一的教程 行业第一".to_owned();
        p.description = "国家级方案".to_owned();
        p.tags = vec!["最佳工具".to_owned(), "rust".to_owned()];
        let checked = p.check().expect("高危词只进硬拒名单，不在 check 里报错");
        assert_eq!(
            checked.copy_risk_high,
            vec![
                VideoCopyRiskFinding {
                    word: "第一".to_owned(),
                    origin: "title".to_owned(),
                },
                VideoCopyRiskFinding {
                    word: "国家级".to_owned(),
                    origin: "desc".to_owned(),
                },
                VideoCopyRiskFinding {
                    word: "最佳".to_owned(),
                    origin: "tags".to_owned(),
                },
            ],
            "同 word@origin 只记一次，且三个字段都扫到"
        );
        assert!(
            checked
                .warnings
                .iter()
                .any(|w| w.contains("广告法高危词") && w.contains("第一@title")),
            "预演警告要把命中列出来：{:?}",
            checked.warnings
        );
        let refusal = video_copy_risk_refusal(&checked.copy_risk_high).expect("非空必须给拒绝理由");
        assert!(
            refusal.contains("第一@title") && refusal.contains("--execute"),
            "{refusal}"
        );
        assert_eq!(video_copy_risk_refusal(&[]), None);

        // notice 级（「最好的季节」）只警告不拒：不进 copy_risk_high，也不给拒绝理由。
        let mut notice = plan(path);
        notice.title = "最好的季节".to_owned();
        let checked = notice.check().expect("notice 级不该拦");
        assert!(
            checked.copy_risk_high.is_empty(),
            "{:?}",
            checked.copy_risk_high
        );
        assert!(video_copy_risk_refusal(&checked.copy_risk_high).is_none());
    }

    /// 命中清单最多列 5 条，超出只报总数——理由与 twitter / xhs 的同形实现。
    #[test]
    fn copy_risk_listing_truncates_after_five_and_reports_total() {
        let findings: Vec<VideoCopyRiskFinding> = (0..6)
            .map(|i| VideoCopyRiskFinding {
                word: format!("词{i}"),
                origin: "title".to_owned(),
            })
            .collect();
        let listed = list_video_copy_risk_findings(&findings);
        assert!(
            listed.contains("词0@title") && listed.contains("词4@title"),
            "{listed}"
        );
        assert!(!listed.contains("词5"), "超过 5 条只报总数：{listed}");
        assert!(listed.contains("6 处"), "{listed}");
        assert!(video_copy_risk_warning(&findings).contains("6 处"));
    }
}
