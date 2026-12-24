//! 稿件提交（封面 + `x/vu/web/add/v3`）。
//!
//! 端点与请求体形状对着 biliup 的 `submit_by_web` / `cover_up` 核过：
//!
//! - 封面：`POST member.bilibili.com/x/vu/web/cover/up`，表单 `cover` 是
//!   `data:image/...;base64,...`、`csrf` 是 Cookie 里的 `bili_jct`；
//! - 稿件：`POST member.bilibili.com/x/vu/web/add/v3?t=<毫秒>&csrf=<bili_jct>`，
//!   body 是 Studio JSON。
//!
//! # 默认不发送
//!
//! 这是本模块唯一会改变平台状态的能力，所以 [`render_plan`] 是纯函数、
//! **一个请求都不发**；真正上传由调用方在显式 `--execute` 之后才走到
//! [`submit`]。把「预演」和「执行」写成两个函数而不是一个带开关的函数，
//! 是为了让「忘记加开关」这件事在结构上不成立。

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine;
use serde_json::Value;

use crate::error::AppError;

use super::Risk;
use super::auth::BiliAccount;
use super::client::{BiliClient, unwrap_envelope};
use super::wbi::encode_component;
use super::{CopyRiskFinding, collect_high_copy_risk, list_copy_risk_findings};

const COVER_UP_URL: &str = "https://member.bilibili.com/x/vu/web/cover/up";
const SUBMIT_URL: &str = "https://member.bilibili.com/x/vu/web/add/v3";

/// B 站标题上限（字符数，不是字节数）。
const TITLE_MAX_CHARS: usize = 80;

/// 封面按 base64 塞进表单，超过这个大小就不该走这条路。
const COVER_MAX_BYTES: u64 = 10 * 1024 * 1024;

/// 一次投稿的全部输入。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubmitPlan {
    pub(crate) title: String,
    pub(crate) file: PathBuf,
    pub(crate) tid: u16,
    pub(crate) desc: String,
    pub(crate) tag: String,
    /// 1 = 自制，2 = 转载。
    pub(crate) copyright: u8,
    pub(crate) cover: Option<PathBuf>,
    /// 只有它为真时才真的发请求。
    pub(crate) execute: bool,
    /// `--article <article.md>`：关联文章 slug，供统一台账拦截与入账。
    pub(crate) article: Option<PathBuf>,
}

/// 提交前必须成立的事。
///
/// 校验放在「执行」之外：预演也要报同样的错，否则操作者会先加 `--execute`
/// 撞一次墙，再回头改参数——而那一次已经传了文件。
pub(crate) fn validate(plan: &SubmitPlan) -> Result<(), AppError> {
    let title = plan.title.trim();
    if title.is_empty() {
        return Err(AppError::BiliApi {
            code: 0,
            message: "--title is required and cannot be blank".to_owned(),
            voucher: false,
        });
    }
    let chars = title.chars().count();
    if chars > TITLE_MAX_CHARS {
        return Err(AppError::BiliApi {
            code: 0,
            message: format!(
                "--title is {chars} characters; bilibili caps it at {TITLE_MAX_CHARS}\n  shorten it yourself — truncating silently would ship a title you never saw"
            ),
            voucher: false,
        });
    }
    if !matches!(plan.copyright, 1 | 2) {
        return Err(AppError::BiliApi {
            code: 0,
            message: format!(
                "--copyright must be 1 (自制) or 2 (转载), got {}",
                plan.copyright
            ),
            voucher: false,
        });
    }
    if plan.tid == 0 {
        return Err(AppError::BiliApi {
            code: 0,
            message: "--tid must be a real submission partition id (0 is not one)".to_owned(),
            voucher: false,
        });
    }
    check_readable(&plan.file, "video")?;
    if let Some(cover) = &plan.cover {
        let size = check_readable(cover, "cover")?;
        if size > COVER_MAX_BYTES {
            return Err(AppError::BiliApi {
                code: 0,
                message: format!(
                    "cover is {size} bytes; the upload path inlines it as base64 and caps at {COVER_MAX_BYTES}"
                ),
                voucher: false,
            });
        }
    }
    Ok(())
}

fn check_readable(path: &Path, what: &str) -> Result<u64, AppError> {
    let meta = std::fs::metadata(path).map_err(|source| AppError::BiliApi {
        code: 0,
        message: format!("{what} file {} cannot be read: {source}", path.display()),
        voucher: false,
    })?;
    if !meta.is_file() {
        return Err(AppError::BiliApi {
            code: 0,
            message: format!("{what} path {} is not a file", path.display()),
            voucher: false,
        });
    }
    if meta.len() == 0 {
        return Err(AppError::BiliApi {
            code: 0,
            message: format!("{what} file {} is empty", path.display()),
            voucher: false,
        });
    }
    Ok(meta.len())
}

/// 标题 / 简介 / 标签里的广告法高危词（`high-risk`）：发布前重扫真正要上传的文案。
/// 空字段跳过；`notice` 级不进这里（只警告不拒）。
pub(crate) fn copy_risk_high(plan: &SubmitPlan) -> Vec<CopyRiskFinding> {
    let mut findings = Vec::new();
    collect_high_copy_risk(
        &mut findings,
        &crate::copy_risk::scan_plain(plan.title.trim(), "title").hits,
    );
    if !plan.desc.trim().is_empty() {
        collect_high_copy_risk(
            &mut findings,
            &crate::copy_risk::scan_plain(plan.desc.trim(), "desc").hits,
        );
    }
    if !plan.tag.trim().is_empty() {
        collect_high_copy_risk(
            &mut findings,
            &crate::copy_risk::scan_plain(plan.tag.trim(), "tag").hits,
        );
    }
    findings
}

/// `--execute` 硬闸：文案有 `high-risk` 命中就在上传之前拒（`notice` 级只警告）。
pub(crate) fn execute_copy_risk_gate(plan: &SubmitPlan) -> Result<(), AppError> {
    let findings = copy_risk_high(plan);
    if findings.is_empty() {
        return Ok(());
    }
    Err(AppError::BiliApi {
        code: 0,
        message: format!(
            "标题/简介/标签命中 {} 处广告法高危词（{}）：`bili submit --execute` 在上传稿件之前拒，\
             请先改文案后再重试（`notice` 级只警告不拒）。",
            findings.len(),
            list_copy_risk_findings(&findings)
        ),
        voucher: false,
    })
}

/// Studio 请求体。
///
/// 字段名与默认值抄自 biliup 的 `Studio`：`copyright` / `tid` / `cover` /
/// `title` / `desc` / `tag` / `videos` 等都在，**没有** `tid_v2` / `dtime` /
/// `mission_id` 这类可选字段——少发一个可选字段是安全的，猜错一个不是。
pub(crate) fn studio_json(plan: &SubmitPlan, video_key: &str, cover_url: &str) -> Value {
    serde_json::json!({
        "copyright": plan.copyright,
        "source": "",
        "tid": plan.tid,
        "cover": cover_url,
        "title": plan.title.trim(),
        "desc_format_id": 0,
        "desc": plan.desc,
        "dynamic": "",
        "subtitle": { "open": 0, "lan": "" },
        "tag": plan.tag,
        "videos": [{ "title": Value::Null, "filename": video_key, "desc": "" }],
        "open_subtitle": false,
        "interactive": 0,
        "dolby": 0,
        "lossless_music": 0,
        "no_reprint": 0,
        "charging_pay": 0,
        "up_selection_reply": false,
        "up_close_reply": false,
        "up_close_danmu": false,
    })
}

/// 预演输出：把将要发生的事说清楚，并明确「什么都还没发」。
pub(crate) fn render_plan(plan: &SubmitPlan) -> String {
    let mut out = String::new();
    // risk 文案只有一份：手抄的副本不会跟着 `Risk::label()` 变，而这一行是操作者
    // 加 `--execute` 之前唯一能看到的提示之一，两份分叉就等于护栏只对一半路径生效。
    out.push_str(&format!("risk: {}\n", Risk::Mutating.label()));
    out.push_str("DRY RUN — nothing was uploaded, nothing was sent to bilibili.\n\n");
    out.push_str(&format!("video: {}\n", plan.file.display()));
    if let Ok(meta) = std::fs::metadata(&plan.file) {
        out.push_str(&format!("  size: {} bytes\n", meta.len()));
    }
    match &plan.cover {
        Some(cover) => out.push_str(&format!("cover: {}\n", cover.display())),
        None => out.push_str(
            "cover: (none) — bilibili usually rejects a submission without one; pass --cover <file>\n",
        ),
    }
    out.push_str(&format!("endpoint: {SUBMIT_URL}\n"));
    out.push_str(&format!("title: {}\n", plan.title.trim()));
    out.push_str(&format!("tid: {}\n", plan.tid));
    out.push_str(&format!(
        "copyright: {} ({})\n",
        plan.copyright,
        if plan.copyright == 2 {
            "转载"
        } else {
            "自制"
        }
    ));
    if !plan.tag.trim().is_empty() {
        out.push_str(&format!("tag: {}\n", plan.tag));
    }
    if !plan.desc.trim().is_empty() {
        out.push_str(&format!("desc: {}\n", plan.desc));
    }
    let findings = copy_risk_high(plan);
    if !findings.is_empty() {
        out.push_str(&format!(
            "warning: 标题/简介/标签命中 {} 处广告法高危词（{}）；`bili submit --execute` 会在上传稿件之前拒（`notice` 级只警告）。\n",
            findings.len(),
            list_copy_risk_findings(&findings)
        ));
    }
    out.push_str(&format!(
        "\nto actually upload and submit, rerun with --execute (needs {} set to a logged-in cookie)\n",
        super::auth::COOKIE_ENV
    ));
    out
}

/// 上传封面，返回可写进 Studio 的 URL。
pub(crate) fn upload_cover(
    client: &BiliClient,
    account: &BiliAccount,
    path: &Path,
) -> Result<String, AppError> {
    let bytes = std::fs::read(path).map_err(|source| AppError::BiliApi {
        code: 0,
        message: format!("cannot read cover {}: {source}", path.display()),
        voucher: false,
    })?;
    let mime = cover_mime(&bytes).ok_or_else(|| AppError::BiliApi {
        code: 0,
        message: format!(
            "cover {} is neither JPEG nor PNG; bilibili's cover endpoint takes a data: URL and we refuse to mislabel it",
            path.display()
        ),
        voucher: false,
    })?;

    let data_url = format!(
        "data:{mime};base64,{}",
        base64::engine::general_purpose::STANDARD.encode(&bytes)
    );
    let body = client.post_form(
        COVER_UP_URL,
        &[
            ("cover".to_owned(), data_url),
            ("csrf".to_owned(), account.csrf().to_owned()),
        ],
    )?;
    let data = unwrap_envelope(&body)?;
    data.get("url")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| AppError::BiliApi {
            code: 0,
            message: format!(
                "cover upload returned no url: {}",
                super::client::clip(&body, 200)
            ),
            voucher: false,
        })
}

/// 提交稿件，返回响应里的 `data`。
pub(crate) fn submit(
    client: &BiliClient,
    account: &BiliAccount,
    studio: &Value,
) -> Result<Value, AppError> {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let url = format!(
        "{SUBMIT_URL}?t={millis}&csrf={}",
        encode_component(account.csrf())
    );
    let body = client.post_json(&url, studio)?;
    unwrap_envelope(&body)
}

/// 只认 JPEG / PNG 的魔数。
///
/// 声明成 `image/jpeg` 却塞 PNG 字节，B 站要么拒、要么存下一张坏图——两种都
/// 比在这里报错难查。
///
/// 判据在 [`crate::media_meta::sniff_format`] 一处，和图文动态用的是同一份：
/// 「同一件事两种判据」迟早分叉，分叉之后没人知道哪份是真的。
fn cover_mime(bytes: &[u8]) -> Option<&'static str> {
    match crate::media_meta::sniff_format(bytes) {
        Some(crate::media_meta::ImageFormat::Jpeg) => Some("image/jpeg"),
        Some(crate::media_meta::ImageFormat::Png) => Some("image/png"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan() -> SubmitPlan {
        SubmitPlan {
            title: "一个标题".to_owned(),
            file: PathBuf::from("video.mp4"),
            tid: 171,
            desc: "简介".to_owned(),
            tag: "测试,标签".to_owned(),
            copyright: 1,
            cover: None,
            execute: false,
            article: None,
        }
    }

    /// 标题超限必须在这里拒绝，而不是悄悄截断后发出去。
    #[test]
    fn overlong_titles_are_refused_not_truncated() {
        let mut plan = plan();
        plan.title = "字".repeat(TITLE_MAX_CHARS + 1);

        let err = validate(&plan).expect_err("超长标题必须拒绝");

        assert!(err.to_string().contains("80"), "{err}");
    }

    #[test]
    fn blank_titles_are_refused() {
        let mut plan = plan();
        plan.title = "   ".to_owned();
        assert!(validate(&plan).is_err());
    }

    #[test]
    fn copyright_must_be_one_or_two() {
        for value in [0_u8, 3, 255] {
            let mut plan = plan();
            plan.copyright = value;
            assert!(validate(&plan).is_err(), "copyright={value} 应被拒绝");
        }
    }

    #[test]
    fn a_missing_video_file_is_refused_before_anything_is_sent() {
        let mut plan = plan();
        plan.file = PathBuf::from("/definitely/not/here.mp4");

        let err = validate(&plan).expect_err("文件不存在必须拒绝");

        assert!(err.to_string().contains("video"), "{err}");
    }

    /// Studio 请求体：提交用的 filename 是对象 key，不是标题。
    #[test]
    fn studio_carries_the_object_key_not_the_title() {
        let studio = studio_json(&plan(), "8b2c", "https://i0.hdslb.com/cover.jpg");

        assert_eq!(studio["videos"][0]["filename"], "8b2c");
        assert_eq!(studio["title"], "一个标题");
        assert_eq!(studio["cover"], "https://i0.hdslb.com/cover.jpg");
        assert_eq!(studio["tid"], 171);
        assert_eq!(studio["copyright"], 1);
        assert_eq!(studio["tag"], "测试,标签");
    }

    /// 不该出现猜出来的可选字段：少发安全，猜错不安全。
    #[test]
    fn studio_omits_optional_fields_we_cannot_verify() {
        let studio = studio_json(&plan(), "8b2c", "");
        for absent in ["tid_v2", "dtime", "mission_id", "aid", "extra_fields"] {
            assert!(studio.get(absent).is_none(), "不该出现 {absent}");
        }
    }

    /// 预演输出必须明说「什么都没发」——这是操作者加 `--execute` 前唯一的提示。
    #[test]
    fn dry_run_output_says_nothing_was_sent() {
        let text = render_plan(&plan());

        assert!(text.contains("DRY RUN"), "{text}");
        assert!(text.contains("nothing was uploaded"), "{text}");
        assert!(text.contains("--execute"), "{text}");
        assert!(text.contains(SUBMIT_URL), "{text}");
    }

    #[test]
    fn cover_mime_reads_the_magic_bytes() {
        assert_eq!(cover_mime(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("image/jpeg"));
        assert_eq!(
            cover_mime(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]),
            Some("image/png")
        );
        assert_eq!(cover_mime(b"GIF89a"), None);
        assert_eq!(cover_mime(&[]), None);
        // PNG 签名要 8 字节齐全：半截签名不该被当成 PNG。
        assert_eq!(cover_mime(&[0x89, b'P', b'N', b'G', 0x0D]), None);
    }

    // ── 真实文件夹具 ────────────────────────────────────────────────────────
    //
    // `validate` 会读文件系统（`check_readable`），所以下面这些用例不能只改 plan
    // 字段：它们要一个真的存在、非空的视频文件，否则会先红在「文件不存在」上，
    // 而那条错误与待测的判据无关。

    /// 同进程内多次调用时靠计数器区分（`cargo test` 下并发；nextest 下 pid 本就不同）。
    static TEMP_SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

    /// 建一个真实文件，测试结束自动删。
    struct TempFile(PathBuf);

    impl TempFile {
        fn new(name: &str, bytes: &[u8]) -> Self {
            let seq = TEMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "moonpub-publish-{}-{seq}-{name}",
                std::process::id()
            ));
            std::fs::write(&path, bytes).expect("写临时文件");
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempFile {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    /// 把默认 plan 的 `file` 换成真实文件。
    fn plan_with_video(video: &Path) -> SubmitPlan {
        let mut plan = plan();
        plan.file = video.to_path_buf();
        plan
    }

    /// 上限是「超过才拒」，不是「达到就拒」：恰好 80 字符必须通过。
    ///
    /// 2026-12-13 变异测试实测 `chars > TITLE_MAX_CHARS` 的 `>=` 存活——现有用例只
    /// 测了 81 字符被拒，而 `>=` 之后 81 字符照样被拒。
    ///
    /// 长度同样写死字面量 80：把常量改小不会生成变异体（`const X: usize = 80` 里没有
    /// 运算符可换），所以变异测试查不出「上限被改成 40」这种错，只能靠字面量断言。
    #[test]
    fn a_title_of_exactly_the_limit_is_accepted() {
        const BILIBILI_TITLE_LIMIT: usize = 80;
        assert_eq!(
            TITLE_MAX_CHARS, BILIBILI_TITLE_LIMIT,
            "B 站标题上限是 80 个字符"
        );

        let video = TempFile::new("title-limit.mp4", b"not really a video");
        let mut plan = plan_with_video(video.path());
        plan.title = "字".repeat(BILIBILI_TITLE_LIMIT);

        validate(&plan).expect("恰好 80 字符必须通过");
    }

    /// 封面大小上限同理：恰好等于上限通过，多一个字节就拒。
    ///
    /// 输入**必须写死字面量**，不能写 `COVER_MAX_BYTES as usize`：那是拿被测常量去
    /// 构造输入，常量被改成 `10 * 1024 + 1024`（11264）之后输入也跟着变成 11264，
    /// 测试照样绿——自指的测试等于没写。2026-12-13 变异测试第一版就是这么写的，
    /// 于是 `10 * 1024 * 1024` 的两个 `*` 里有三个算子（`36:40` 的 `+` / `/` 与
    /// `36:33` 的 `+`）**在补了这条测试之后仍然存活**；`36:33` 的 `/` 侥幸被抓住，
    /// 是因为 `10 / 1024 * 1024` 整数除法下是 0，0 字节先撞上了「空文件」判据，
    /// 与本条要测的上限无关。
    ///
    /// 改成字面量后三条都夹得住：`11264` 与 `10` 会被「恰好 10 MiB 必须通过」抓住，
    /// `1048586`（比真值大 10）会被「多一个字节必须拒」抓住。同理 `size > COVER_MAX_BYTES`
    /// 的 `==` / `<` / `>=` 三个算子也要靠这两头夹住——只测「超了被拒」时它们全活。
    #[test]
    fn a_cover_at_exactly_the_limit_is_accepted_and_one_byte_more_is_refused() {
        const TEN_MIB: usize = 10 * 1024 * 1024;
        assert_eq!(
            COVER_MAX_BYTES, TEN_MIB as u64,
            "封面按 base64 内联进表单，上限是 10 MiB"
        );

        let video = TempFile::new("cover-limit.mp4", b"video");
        let exact = TempFile::new("cover-exact.jpg", &vec![0xFF; TEN_MIB]);
        let over = TempFile::new("cover-over.jpg", &vec![0xFF; TEN_MIB + 1]);

        let mut at_limit = plan_with_video(video.path());
        at_limit.cover = Some(exact.path().to_path_buf());
        validate(&at_limit).expect("恰好 10 MiB 的封面必须通过");

        let mut too_big = plan_with_video(video.path());
        too_big.cover = Some(over.path().to_path_buf());
        let err = validate(&too_big).expect_err("超一个字节必须拒绝");
        assert!(err.to_string().contains("bytes"), "{err}");
    }

    /// 目录不是文件：`metadata` 对目录同样成功，只有 `is_file()` 能拦住。
    ///
    /// 2026-12-13 变异测试实测 `if !meta.is_file()` 的 `delete !` 存活。
    #[test]
    fn a_directory_is_not_accepted_as_the_video() {
        let dir = std::env::temp_dir().join(format!("moonpub-publish-{}-dir", std::process::id()));
        std::fs::create_dir_all(&dir).expect("建目录");
        let mut plan = plan();
        plan.file = dir.clone();

        let err = validate(&plan).expect_err("目录必须拒绝");
        assert!(err.to_string().contains("not a file"), "{err}");

        let _ = std::fs::remove_dir(&dir);
    }

    /// 空文件等于没传：0 字节的视频传上去只会换回一个看不懂的上游错误。
    ///
    /// 2026-12-13 变异测试实测 `meta.len() == 0` 的 `!=` 存活。
    #[test]
    fn an_empty_video_file_is_refused() {
        let video = TempFile::new("empty.mp4", b"");
        let plan = plan_with_video(video.path());

        let err = validate(&plan).expect_err("空文件必须拒绝");
        assert!(err.to_string().contains("empty"), "{err}");
    }

    /// 预演输出不给空字段留行：空 tag / 空 desc 不该印成 `tag: `。
    ///
    /// 2026-12-13 变异测试实测 `if !plan.tag.trim().is_empty()` 与 desc 那一条的
    /// `delete !` 都存活——默认 plan 的两个字段都有值，所以只有「空的那一侧」没测。
    /// 反向断言同样必要：不印可以靠「永远不印」实现，所以有值时必须印出来。
    #[test]
    fn blank_tag_and_desc_leave_no_line_in_the_dry_run() {
        let mut blank = plan();
        blank.tag = "   ".to_owned();
        blank.desc = String::new();

        let text = render_plan(&blank);
        assert!(!text.contains("tag:"), "{text}");
        assert!(!text.contains("desc:"), "{text}");

        let full = render_plan(&plan());
        assert!(full.contains("tag: 测试,标签"), "{full}");
        assert!(full.contains("desc: 简介"), "{full}");
    }

    /// 标题 / 简介 / 标签里的广告法高危词要被预演警告与执行硬闸看到；notice 只警告不拒。
    #[test]
    fn copy_risk_high_is_rescanned_from_title_desc_and_tags() {
        // 干净默认 plan：无警告、硬闸放行。
        assert!(copy_risk_high(&plan()).is_empty());
        assert!(execute_copy_risk_gate(&plan()).is_ok());
        assert!(!render_plan(&plan()).contains("广告法高危词"));

        let mut title = plan();
        title.title = "行业第一的视频".to_owned();
        let text = render_plan(&title);
        assert!(text.contains("广告法高危词"), "{text}");
        assert!(text.contains("第一@title"), "{text}");
        let err = execute_copy_risk_gate(&title).expect_err("标题高危词必须硬拒");
        assert!(err.to_string().contains("第一@title"), "{err}");

        let mut desc = plan();
        desc.desc = "这是最佳方案".to_owned();
        assert!(
            copy_risk_high(&desc)
                .iter()
                .any(|f| f.word == "最佳" && f.origin == "desc"),
            "简介里的高危词要扫出来"
        );
        assert!(execute_copy_risk_gate(&desc).is_err());

        let mut tag = plan();
        tag.tag = "独家,分享".to_owned();
        assert!(
            copy_risk_high(&tag)
                .iter()
                .any(|f| f.word == "独家" && f.origin == "tag"),
            "标签里的高危词要扫出来"
        );
        assert!(execute_copy_risk_gate(&tag).is_err());

        // 「最好」是 notice 级：不进硬拒名单，也不硬拒。
        let mut notice = plan();
        notice.title = "这是最好的做法".to_owned();
        notice.desc.clear();
        notice.tag.clear();
        assert!(copy_risk_high(&notice).is_empty(), "notice 不该进硬拒名单");
        assert!(execute_copy_risk_gate(&notice).is_ok());
    }
}
