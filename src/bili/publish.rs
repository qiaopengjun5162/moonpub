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

use super::auth::BiliAccount;
use super::client::{BiliClient, unwrap_envelope};
use super::wbi::encode_component;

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
    out.push_str("risk: mutating: changes platform state (dry-run by default)\n");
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
}
