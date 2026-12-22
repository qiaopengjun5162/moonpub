//! 图文动态（把一组图片发成一条 B 站动态）。
//!
//! 端点与请求体形状对着 `pskdje/bilibili-API-collect` 的 `docs/dynamic/publish.md`
//! 核过（该仓库是 `SocialSisterYi/bilibili-API-collect` 在 2026-01 被清空后的 fork）：
//!
//! - 传图：`POST api.bilibili.com/x/dynamic/feed/draw/upload_bfs`，multipart，
//!   字段 `file_up`（文件）/ `category` / `biz` / `csrf`，返回 `image_url` 与宽高；
//! - 发布：`POST api.bilibili.com/x/dynamic/feed/create/dyn?csrf=<bili_jct>`，
//!   JSON `dyn_req`，`scene=2` 表示带图，`pics` 最多 9 个。
//!
//! **走接口，不走浏览器自动化**：这条链路是 web 端接口，有 Cookie + csrf 就能发，
//! 不需要 CDP 点页面。代价是它同样不是官方开放平台接口（那个要企业资质），
//! 账号风险由操作者自担——和 `submit` 同一条免责。
//!
//! # 文档核对与未覆盖项（2026-12-13）
//!
//! 端点、字段名、响应形状已对着上面那份 fork 文档逐项核过，全部一致：
//! `upload_bfs` 的 `file_up` / `category` / `biz` / `csrf` 与 `data` 的四个字段
//! （`image_url` / `image_width` / `image_height` / `img_size`，单位 K）；
//! `create/dyn` 的 `dyn_req.content.contents[]`、`pics[]`、`scene=2`、
//! `meta.app_meta`；`option` 刻意不传（文档：没有此项时默认开启评论区）。
//!
//! **文档没给、因此这里也没有**的三样，别当已验证：
//! - 单图大小上限：文档未写。实测图剥完 3.68 MB 能否过没有依据，本地也不设门禁；
//! - 正文长度上限：文档未写，[`TEXT_MAX_CHARS`] 是本地保护；
//! - `upload_id`：文档标「非必要」，形状是 `发送人mid_秒级时间戳_四位随机整数`，
//!   当前**没有传**。真发若撞风控或被判重复提交，这里是第一个该补的地方。
//!
//! 另外文档的格式清单只列 `jpg` / `png` / `gif`，[`IMAGE_EXTENSIONS`] 多收一个
//! `jpeg`——它和 `jpg` 是同一个东西，不算放宽。
//!
//! # 默认不发送
//!
//! [`render_plan`] 是纯函数、**一个请求都不发**；真正上传与发布只在显式
//! `--execute` 之后才走到 [`run`]。把「预演」和「执行」写成两个函数而不是
//! 一个带开关的函数，是为了让「忘记加开关」这件事在结构上不成立。
//!
//! # 零重试
//!
//! 两步都是写通道：传图会把文件写进 B 站 CDN，发布会产生一条真实动态。
//! 「重试」在这里不是免费的——重发 `create/dyn` 就是发两条动态。所以任一步
//! 失败都原样报给操作者，不偷偷再来一次。

use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::error::AppError;
use crate::media_meta::{self, ImageFormat};

use super::Risk;
use super::auth::BiliAccount;
use super::client::{BiliClient, unwrap_envelope};

/// 一条图文动态最多 9 张图（文档写死）。
pub(crate) const MAX_IMAGES: usize = 9;

const UPLOAD_PATH: &str = "/x/dynamic/feed/draw/upload_bfs";
const CREATE_PATH: &str = "/x/dynamic/feed/create/dyn";

/// 文档写明只支持这三种格式。`jpeg` 与 `jpg` 是同一个东西，两种写法都收。
const IMAGE_EXTENSIONS: &[&str] = &["jpg", "jpeg", "png", "gif"];

/// 正文长度上限。
///
/// **依据等级**：文档没有给动态正文的字数上限，这个数是本地保护，不是平台
/// 规则。它的作用是别让一次误操作把整篇文章塞进动态——真超了平台会回
/// `4100001 参数错误`，那个码比一句「太长了」难懂得多。
pub(crate) const TEXT_MAX_CHARS: usize = 2000;

/// 一次图文动态的全部输入。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PostImagesPlan {
    pub(crate) text: String,
    pub(crate) images: Vec<PathBuf>,
    /// 只有它为真时才真的发请求。
    pub(crate) execute: bool,
    /// `--article <article.md>`：关联文章 slug，供统一台账拦截与入账。
    pub(crate) article: Option<PathBuf>,
}

/// 提交前必须成立的事。
///
/// 校验放在「执行」之外：预演也要报同样的错，否则操作者会先加 `--execute`
/// 撞一次墙，再回头改参数——而那一次图片已经传到 CDN 了。
pub(crate) fn validate(plan: &PostImagesPlan) -> Result<(), AppError> {
    let text = plan.text.trim();
    if text.is_empty() {
        return Err(AppError::BiliApi {
            code: 0,
            message: "--text is required and cannot be blank".to_owned(),
            voucher: false,
        });
    }
    let chars = text.chars().count();
    if chars > TEXT_MAX_CHARS {
        return Err(AppError::BiliApi {
            code: 0,
            message: format!(
                "--text is {chars} characters; this command caps it at {TEXT_MAX_CHARS}\n  \
                 shorten it yourself — truncating silently would post text you never saw"
            ),
            voucher: false,
        });
    }

    if plan.images.is_empty() {
        return Err(AppError::BiliApi {
            code: 0,
            message: "at least one --image is required (a text-only dynamic is not this command)"
                .to_owned(),
            voucher: false,
        });
    }
    if plan.images.len() > MAX_IMAGES {
        return Err(AppError::BiliApi {
            code: 0,
            message: format!(
                "{} images given; one dynamic carries at most {MAX_IMAGES}\n  \
                 split them into several posts instead of letting the API drop the extras",
                plan.images.len()
            ),
            voucher: false,
        });
    }

    for path in &plan.images {
        inspect_image(path)?;
    }
    Ok(())
}

/// 一张图上传前必须成立的事实，以及它带不带拍摄信息。
struct ImageInfo {
    format: ImageFormat,
    /// 发现的元数据段；空只表示「没发现」，是否查过看 `inspected`。
    markers: Vec<&'static str>,
    /// 这次真的查过元数据没有（GIF 没查）。
    inspected: bool,
    original_len: usize,
    stripped_len: usize,
}

/// 校验一张图：读得到、是文件、扩展名在文档支持列表里、**字节与扩展名一致**、
/// 结构读得懂。
///
/// 判据只在 [`crate::media_meta`] 一处：格式看魔数、元数据看段/块。扩展名只用来
/// 查「有没有骗人」——声明成 `.jpg` 却塞 PNG 字节，B 站要么拒、要么存下一张坏图。
///
/// 结构读不懂就硬拦：读不懂的图，「它带不带 EXIF/GPS」无从判断，而默认它干净正是
/// 泄露发生的地方。
fn inspect_image(path: &Path) -> Result<ImageInfo, AppError> {
    let meta = std::fs::metadata(path).map_err(|source| AppError::BiliApi {
        code: 0,
        message: format!("image {} cannot be read: {source}", path.display()),
        voucher: false,
    })?;
    if !meta.is_file() {
        return Err(AppError::BiliApi {
            code: 0,
            message: format!("image path {} is not a file", path.display()),
            voucher: false,
        });
    }

    let extension = extension(path).unwrap_or_default();
    if !IMAGE_EXTENSIONS.contains(&extension.as_str()) {
        return Err(AppError::BiliApi {
            code: 0,
            message: format!(
                "image {} has extension {extension:?}; bilibili accepts {}",
                path.display(),
                IMAGE_EXTENSIONS.join(" / ")
            ),
            voucher: false,
        });
    }

    let bytes = std::fs::read(path).map_err(|source| AppError::BiliApi {
        code: 0,
        message: format!("image {} cannot be read: {source}", path.display()),
        voucher: false,
    })?;
    let scan = media_meta::scan(&bytes).map_err(|reason| AppError::BiliApi {
        code: 0,
        message: format!(
            "image {} cannot be verified: {reason}\n  \
             we refuse to upload a file whose structure we cannot read — that is the \
             only way to know whether it carries EXIF/GPS",
            path.display()
        ),
        voucher: false,
    })?;
    if !scan.format.extensions().contains(&extension.as_str()) {
        return Err(AppError::BiliApi {
            code: 0,
            message: format!(
                "image {} has extension {extension:?} but its bytes are {}\n  \
                 bilibili judges the upload by the bytes, so a mislabelled file is \
                 either rejected or stored broken — give it a truthful extension",
                path.display(),
                scan.format.label()
            ),
            voucher: false,
        });
    }

    Ok(ImageInfo {
        format: scan.format,
        markers: scan.markers,
        inspected: scan.inspected,
        original_len: bytes.len(),
        stripped_len: scan.stripped.len(),
    })
}

/// 离线包校验入口：与 `bili images` 上传前用同一套判据（扩展名、魔数、结构可读），
/// 让 `package-all` 的 B 站包不会放过一张真发时会被拒绝的图。
pub(crate) fn validate_for_package(path: &Path) -> Result<(), AppError> {
    inspect_image(path).map(|_| ())
}

/// 专栏封面上限：PC 编辑器前端限制（> 8 MB 拒绝，宽 < 640 或高 < 360 拒绝）。
pub(crate) const ARTICLE_COVER_MAX_BYTES: u64 = 8 * 1024 * 1024;
pub(crate) const ARTICLE_COVER_MIN_WIDTH: u32 = 640;
pub(crate) const ARTICLE_COVER_MIN_HEIGHT: u32 = 360;

/// 上传用途：动态图片带 `category=daily`（日常动态，没有非日常的尺寸门槛）；
/// 专栏封面按 PC 编辑器实际表单只传 `file_up` / `csrf` / `biz=article`。
#[derive(Clone, Copy)]
struct UploadKind {
    biz: &'static str,
    category: Option<&'static str>,
}

const DYNAMIC_UPLOAD: UploadKind = UploadKind {
    biz: "new_dyn",
    category: Some("daily"),
};
const ARTICLE_COVER_UPLOAD: UploadKind = UploadKind {
    biz: "article",
    category: None,
};

/// 专栏封面校验：与动态图片同一套扩展名/魔数/结构判据，另加 PC 编辑器的
/// 大小与尺寸门槛。预演阶段就跑，别等上传完才被平台拒。
pub(crate) fn inspect_article_cover(path: &Path) -> Result<(), AppError> {
    let size = std::fs::metadata(path)
        .map_err(|source| AppError::BiliApi {
            code: 0,
            message: format!("cover {} cannot be read: {source}", path.display()),
            voucher: false,
        })?
        .len();
    if size > ARTICLE_COVER_MAX_BYTES {
        return Err(AppError::BiliApi {
            code: 0,
            message: format!(
                "cover {} is {size} bytes; bilibili's article editor caps covers at {ARTICLE_COVER_MAX_BYTES}",
                path.display()
            ),
            voucher: false,
        });
    }
    inspect_image(path)?;
    let (width, height) = image::image_dimensions(path).map_err(|source| AppError::BiliApi {
        code: 0,
        message: format!(
            "cover {} dimensions cannot be read: {source}",
            path.display()
        ),
        voucher: false,
    })?;
    if width < ARTICLE_COVER_MIN_WIDTH || height < ARTICLE_COVER_MIN_HEIGHT {
        return Err(AppError::BiliApi {
            code: 0,
            message: format!(
                "cover {} is {width}x{height}; bilibili's article editor needs at least {ARTICLE_COVER_MIN_WIDTH}x{ARTICLE_COVER_MIN_HEIGHT}",
                path.display()
            ),
            voucher: false,
        });
    }
    Ok(())
}

/// 上传专栏封面到 B 站 CDN，返回可写进 `banner_url` 的 URL。
///
/// PC 编辑器的封面上传组件用的是同一个 `upload_bfs` 端点，只是 `biz=article`；
/// 响应里取 `data.image_url`（与动态图片同形）。
pub(crate) fn upload_article_cover(
    client: &BiliClient,
    account: &BiliAccount,
    path: &Path,
    base: &str,
) -> Result<String, AppError> {
    inspect_article_cover(path)?;
    let pic = upload_image(client, account, path, base, ARTICLE_COVER_UPLOAD)?;
    Ok(pic.image_url)
}

/// 预演输出。纯函数：不读网络、不读文件之外的东西、不发任何请求。
pub(crate) fn render_plan(plan: &PostImagesPlan) -> String {
    let mut out = format!("risk: {}\n", Risk::Mutating.label());
    out.push_str(
        "dry run: nothing was uploaded and nothing was posted (add --execute to really send)\n\n",
    );
    out.push_str(&format!("text: {}\n", plan.text));
    out.push_str(&format!(
        "images: {} (max {MAX_IMAGES})\n",
        plan.images.len()
    ));
    for (index, path) in plan.images.iter().enumerate() {
        match inspect_image(path) {
            Ok(info) => {
                // 三种情况必须分开说：「没查」「查过且干净」「查过且带元数据」。
                // 把第一种说成第二种，就是对一张没看过的图承诺它干净。
                let note = if !info.inspected {
                    ", metadata not inspected (GIF carries no standard EXIF/GPS segment; \
                     uploaded unchanged)"
                        .to_owned()
                } else if info.markers.is_empty() {
                    ", no EXIF/GPS".to_owned()
                } else {
                    format!(
                        ", carries {} ({} → {} bytes once stripped; stripping happens before upload)",
                        info.markers.join(" / "),
                        info.original_len,
                        info.stripped_len
                    )
                };
                out.push_str(&format!(
                    "{}. {} — {}{}\n",
                    index + 1,
                    path.display(),
                    info.format.label(),
                    note
                ));
            }
            Err(e) => out.push_str(&format!("{}. {} — {e}\n", index + 1, path.display())),
        }
    }
    out.push_str("\nstep 1 uploads each image to bilibili's CDN; step 2 posts one dynamic\n");
    out
}

/// 真的传图并发布。调用方必须已经确认 `plan.execute`。
///
/// base 取自 [`BiliClient::base`]：测试用 `with_base` 把两步打向本地 mock，生产
/// 走 `DEFAULT_BASE`。**不要**在这里再写一份 `https://api.bilibili.com`——同一份
/// base 定义两遍，改了一处另一处不会跟。
pub(crate) fn run(
    client: &BiliClient,
    account: &BiliAccount,
    plan: &PostImagesPlan,
) -> Result<Value, AppError> {
    let base = client.base();
    // 执行入口自带校验：调用方（`cli.rs`）已经校验过一遍，但「谁调用 `run`」不该
    // 决定「有没有校验」。多读一遍小文件，换掉的是一整类「路径绕过了门禁」的可能。
    validate(plan)?;
    let mut pics = Vec::with_capacity(plan.images.len());
    for path in &plan.images {
        pics.push(upload_image(client, account, path, base, DYNAMIC_UPLOAD)?);
    }
    create_dynamic(client, account, plan.text.trim(), &pics, base)
}

/// 上传一张图，返回发动态时要回填的那四个字段。
struct UploadedPic {
    image_url: String,
    width: u64,
    height: u64,
    /// 文档的单位是 K（示例 `662.6005859375`），原样回填，不自己换算。
    size_kb: f64,
}

fn upload_image(
    client: &BiliClient,
    account: &BiliAccount,
    path: &Path,
    base: &str,
    kind: UploadKind,
) -> Result<UploadedPic, AppError> {
    let bytes = std::fs::read(path).map_err(|source| AppError::BiliApi {
        code: 0,
        message: format!("image {} cannot be read: {source}", path.display()),
        voucher: false,
    })?;
    // 上传前剥离 EXIF/GPS：图像数据一个字节都不动，只丢元数据段，所以画质不变。
    // 预演阶段 [`inspect_image`] 已经用同一个 [`media_meta::scan`] 报过一遍，
    // 这里再扫一次不会和预演说的不一致——判据只有一份。
    let scan = media_meta::scan(&bytes).map_err(|reason| AppError::BiliApi {
        code: 0,
        message: format!(
            "image {} cannot be verified before upload: {reason}",
            path.display()
        ),
        voucher: false,
    })?;
    // 剥离完再验一遍：万一剥离逻辑有漏洞，这一步让上传失败，而不是把 EXIF/GPS
    // 悄悄送出去。验的是同一次 scan 的产物，所以不是第二份判据。
    // 只对查过的格式有意义：GIF 没剥离、也没查过，对它复验等于对没看的东西下结论。
    if scan.inspected && media_meta::has_metadata(&scan.stripped) {
        return Err(AppError::BiliApi {
            code: 0,
            message: format!(
                "image {} still carries metadata after stripping; refusing to upload it",
                path.display()
            ),
            voucher: false,
        });
    }
    let filename = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("image")
        .to_owned();

    let mut fields = Vec::new();
    if let Some(category) = kind.category {
        fields.push(("category".to_owned(), category.to_owned()));
    }
    fields.push(("biz".to_owned(), kind.biz.to_owned()));
    fields.push(("csrf".to_owned(), account.csrf().to_owned()));
    let body = client.post_multipart(
        &format!("{base}{UPLOAD_PATH}"),
        &fields,
        // MIME 跟字节走，不跟扩展名走：写错只会让平台拒掉或存下一张坏图。
        Some(("file_up", &filename, scan.format.mime(), &scan.stripped)),
    )?;
    let data = unwrap_envelope(&body)?;

    let image_url = data
        .get("image_url")
        .and_then(Value::as_str)
        .filter(|url| !url.is_empty())
        .ok_or_else(|| AppError::BiliApi {
            code: 0,
            message: format!(
                "upload response has no data.image_url for {} — the shape changed: {}",
                path.display(),
                data
            ),
            voucher: false,
        })?
        .to_owned();

    Ok(UploadedPic {
        image_url,
        width: data.get("image_width").and_then(Value::as_u64).unwrap_or(0),
        height: data
            .get("image_height")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        size_kb: data.get("img_size").and_then(Value::as_f64).unwrap_or(0.0),
    })
}

fn create_dynamic(
    client: &BiliClient,
    account: &BiliAccount,
    text: &str,
    pics: &[UploadedPic],
    base: &str,
) -> Result<Value, AppError> {
    let pics: Vec<Value> = pics
        .iter()
        .map(|pic| {
            serde_json::json!({
                "img_src": pic.image_url,
                "img_width": pic.width,
                "img_height": pic.height,
                "img_size": pic.size_kb,
            })
        })
        .collect();

    // `scene=2` 是文档里的「带图」；`meta.app_meta` 是网页版的来源信息。
    // `option` 故意不传：文档说没有此项时默认开启评论区，别替操作者关评论。
    let body = serde_json::json!({
        "dyn_req": {
            "content": {
                "contents": [{ "raw_text": text, "type": 1, "biz_id": "" }]
            },
            "pics": pics,
            "scene": 2,
            "meta": { "app_meta": { "from": "create.dynamic.web", "mobi_app": "web" } }
        }
    });

    // csrf 走 query，所以这条 URL 的错误信息必须脱敏——`post_json` 内部会 `redact`。
    let url = format!("{base}{CREATE_PATH}?csrf={}", account.csrf());
    let raw = client.post_json(&url, &body)?;
    unwrap_envelope(&raw)
}

fn extension(path: &Path) -> Option<String> {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_ascii_lowercase())
}

/// 发布成功后的输出。**不写「已发布」**：接口回 0 只说明动态建出来了。
pub(crate) fn render_posted(data: &Value) -> String {
    let mut out = format!("risk: {}\n", Risk::Mutating.label());
    let dyn_id = data
        .get("dyn_id_str")
        .and_then(Value::as_str)
        .map(str::to_owned)
        // 只有数字 `dyn_id` 时也要能用：`dyn_id_str` 是它的字符串版本，
        // 两者缺失其一不该让整条输出变成「没发出去」。
        .or_else(|| {
            data.get("dyn_id")
                .and_then(Value::as_i64)
                .map(|id| id.to_string())
        })
        .filter(|id| !id.is_empty());

    match dyn_id {
        Some(id) => {
            out.push_str(&format!("dynamic id: {id}\n"));
            // 这条链接只能当入口，不能当验证（2026-12-14 对照矩阵，见
            // `writing/assets/2026-12-14-bili-link-01-probe-matrix.sh`）：带浏览器 UA 时真实 dyn_id 与一个编造的
            // 19 位 id 都回 `200 / 3523B / 「动态-哔哩哔哩」`，逐字节相同——它是前端
            // 壳页面，不校验 id 存不存在。不带 UA 则回 `200 / 「验证码_哔哩哔哩」`
            // 的风控页，**状态码在这条路径上完全不携带信息**。
            out.push_str(&format!("url: https://t.bilibili.com/{id}\n"));
            // 唯一区分得开的是 opus + 浏览器 UA：真实 dyn_id 回 200 且标题带作者名
            // （「寻月隐君的动态 - 哔哩哔哩」），编造 id 回 404「出错啦」。所以判定要
            // 看标题，别只看状态码；也只在带 UA 时成立（不带 UA 两种 id 都回 200 风控页）。
            out.push_str(&format!("verify: https://www.bilibili.com/opus/{id}\n"));
        }
        None => out.push_str("dynamic id: (not returned)\n"),
    }
    out.push_str("\nthe API returned success, which means the dynamic was created — go check it on bilibili before calling it published\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};
    use std::thread;

    fn plan(text: &str, images: &[&str]) -> PostImagesPlan {
        PostImagesPlan {
            text: text.to_owned(),
            images: images.iter().map(PathBuf::from).collect(),
            execute: false,
            article: None,
        }
    }

    fn temp_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("moonpub-bili-img-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("建临时目录");
        dir
    }

    /// 真图（`image` 编出来的）。校验要读字节认魔数、扫段结构，假字节过不了——
    /// 而且只有真图才能证明剥离没有把图像数据切坏。
    fn real_jpeg() -> Vec<u8> {
        let img = image::RgbImage::from_pixel(4, 4, image::Rgb([10, 20, 30]));
        let mut buf = Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut buf, image::ImageFormat::Jpeg)
            .expect("编码 jpg");
        buf.into_inner()
    }

    fn real_png() -> Vec<u8> {
        let img = image::RgbImage::from_pixel(4, 4, image::Rgb([10, 20, 30]));
        let mut buf = Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut buf, image::ImageFormat::Png)
            .expect("编码 png");
        buf.into_inner()
    }

    /// 在 SOI 之后插一个 APP1/Exif 段，得到「带拍摄信息的 JPEG」。
    fn jpeg_with_exif(base: &[u8]) -> Vec<u8> {
        let payload = b"Exif\0\0MM\x00\x2a\x00\x00\x00\x08";
        let mut out = Vec::from(&base[..2]);
        out.extend_from_slice(&[0xFF, 0xE1]);
        out.extend_from_slice(&((payload.len() + 2) as u16).to_be_bytes());
        out.extend_from_slice(payload);
        out.extend_from_slice(&base[2..]);
        out
    }

    /// 一张按扩展名给对格式的真图。
    fn temp_image(name: &str) -> PathBuf {
        let path = temp_dir().join(name);
        let bytes = match extension(&path).as_deref() {
            Some("gif") => b"GIF89a\x01\x00\x01\x00\x00\x00\x00".to_vec(),
            Some("png") => real_png(),
            _ => real_jpeg(),
        };
        std::fs::write(&path, bytes).expect("写临时图片");
        path
    }

    // ── 校验 ────────────────────────────────────────────────────────────────

    #[test]
    fn validate_rejects_blank_text() {
        let image = temp_image("a.jpg");
        let err = validate(&plan("   ", &[image.to_str().unwrap()])).expect_err("空正文必须报错");
        assert!(err.to_string().contains("--text"), "{err}");
    }

    /// 「没有图」和「图太多」是两个不同的错：前者是漏了参数，后者是超了平台上限。
    #[test]
    fn validate_rejects_zero_and_too_many_images() {
        let none = validate(&plan("正文", &[])).expect_err("0 张必须报错");
        assert!(none.to_string().contains("at least one"), "{none}");

        let image = temp_image("b.jpg");
        let one = image.to_str().unwrap().to_owned();
        let many: Vec<&str> = vec![one.as_str(); MAX_IMAGES + 1];
        let too_many = validate(&plan("正文", &many)).expect_err("超上限必须报错");
        assert!(too_many.to_string().contains("at most 9"), "{too_many}");
    }

    /// 文档写死只支持 jpg / png / gif。在本地拦下，别等平台回一个参数错误。
    #[test]
    fn validate_rejects_unsupported_extensions() {
        let dir = std::env::temp_dir().join(format!("moonpub-bili-img-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("建临时目录");
        for name in ["c.webp", "d.heic", "e.bmp"] {
            let path = dir.join(name);
            std::fs::write(&path, b"fake").expect("写临时文件");
            let err = validate(&plan("正文", &[path.to_str().unwrap()]))
                .expect_err("不支持的扩展名必须报错");
            assert!(
                err.to_string().contains("bilibili accepts"),
                "{name}: {err}"
            );
        }
    }

    /// 扩展名大小写不该拦住用户：macOS 相机导出的图常是 `.JPG`。
    #[test]
    fn validate_accepts_uppercase_extensions() {
        let image = temp_image("upper.JPG");
        validate(&plan("正文", &[image.to_str().unwrap()])).expect("大写扩展名应通过");
    }

    #[test]
    fn validate_rejects_a_missing_file() {
        let err = validate(&plan("正文", &["/nonexistent/nope.jpg"])).expect_err("缺文件必须报错");
        assert!(err.to_string().contains("cannot be read"), "{err}");
    }

    #[test]
    fn validate_accepts_a_normal_plan() {
        let image = temp_image("ok.jpg");
        validate(&plan("正文", &[image.to_str().unwrap()])).expect("正常输入应通过");
    }

    /// 正文上限是本地保护，但必须真的生效。
    #[test]
    fn validate_caps_the_text_length() {
        let image = temp_image("long.jpg");
        // 输入写死字面量，不拿 `TEXT_MAX_CHARS` 构造：常量被改小之后测试输入跟着变，
        // 「超了」那一头就永远成立（2026-12-13 实测把 2000 改成 1999，21 条仍全绿）。
        let long = "字".repeat(2001);
        let err = validate(&plan(&long, &[image.to_str().unwrap()])).expect_err("超长必须报错");
        assert!(err.to_string().contains("2001 characters"), "{err}");
        assert!(err.to_string().contains("caps it at 2000"), "{err}");
    }

    /// 恰好到上限必须放行。只测「超了」的话，`>` 被改成 `>=` 会把 2000 字拦下
    /// 而没人发现——变异测试抓到过这个缺口。
    #[test]
    fn validate_accepts_text_at_exactly_the_cap() {
        let image = temp_image("cap.jpg");
        let exact = "字".repeat(2000);
        validate(&plan(&exact, &[image.to_str().unwrap()])).expect("恰好 2000 字应通过");
        // 上限数值本身也要钉住：常量里没有运算符，cargo-mutants 不为它生成变异体，
        // 只能靠字面量断言看着（不然改小了上面那条照样绿）。
        assert_eq!(TEXT_MAX_CHARS, 2000, "上限数值被改小了");
    }

    /// 恰好 9 张必须放行。同上：只测 10 张的话，`>` 改 `>=` 会把 9 张拦下。
    #[test]
    fn validate_accepts_exactly_the_maximum_number_of_images() {
        let image = temp_image("max.jpg");
        let one = image.to_str().unwrap().to_owned();
        let exactly: Vec<&str> = vec![one.as_str(); MAX_IMAGES];
        validate(&plan("正文", &exactly)).expect("恰好 9 张应通过");
    }

    // ── 预演 ────────────────────────────────────────────────────────────────

    /// 预演输出必须明说「什么都没发」，否则操作者会以为已经发出去了。
    #[test]
    fn render_plan_states_nothing_was_sent() {
        let image = temp_image("plan.jpg");
        let text = render_plan(&plan("正文", &[image.to_str().unwrap()]));

        assert!(text.contains("dry run"), "{text}");
        assert!(text.contains("--execute"), "{text}");
        assert!(text.contains("mutating"), "{text}");
        assert!(text.contains("images: 1"), "{text}");
    }

    // ── 端到端（本地 mock）──────────────────────────────────────────────────

    const UPLOAD_BODY: &str = r#"{"code":0,"message":"0","ttl":1,"data":{
        "image_url":"http://i0.hdslb.com/bfs/new_dyn/abc.png",
        "image_width":1080,"image_height":1440,"img_size":662.6}}"#;
    const CREATE_BODY: &str = r#"{"code":0,"message":"0","ttl":1,"data":{"dyn_id":755402172521250838,"dyn_id_str":"755402172521250838","dyn_type":2}}"#;

    /// 起一个本地 mock：按到达顺序回 body，并把每个请求的原始报文记下来。
    fn mock(
        bodies: Vec<&'static str>,
    ) -> (String, thread::JoinHandle<()>, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let base = format!("http://{}", listener.local_addr().expect("addr"));
        let log = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&log);

        let handle = thread::spawn(move || {
            for body in bodies {
                let Ok((mut stream, _)) = listener.accept() else {
                    return;
                };
                let mut raw = Vec::new();
                let mut chunk = [0_u8; 4096];
                // 读到 header 结束，再按 Content-Length 把 body 收完。
                loop {
                    match stream.read(&mut chunk) {
                        Ok(0) => break,
                        Ok(n) => {
                            raw.extend_from_slice(&chunk[..n]);
                            let text = String::from_utf8_lossy(&raw).into_owned();
                            let Some(headers_end) = text.find("\r\n\r\n") else {
                                continue;
                            };
                            let length = text
                                .split("\r\n")
                                .find_map(|line| {
                                    let (name, value) = line.split_once(':')?;
                                    name.eq_ignore_ascii_case("content-length")
                                        .then(|| value.trim().parse::<usize>().ok())?
                                })
                                .unwrap_or(0);
                            if raw.len() >= headers_end + 4 + length {
                                break;
                            }
                        }
                        Err(_) => break,
                    }
                }
                sink.lock()
                    .expect("lock")
                    .push(String::from_utf8_lossy(&raw).into_owned());
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
            }
        });

        (base, handle, log)
    }

    /// 等到 mock 收到 `n` 个请求再返回。
    ///
    /// 不能直接 `handle.join()`：`join` 等的是 mock 线程收完它预期的全部请求，被测
    /// 代码一旦「一个请求都不发」（变异测试正是这么改的），线程就卡在 `accept` 上
    /// 直到测试超时——那会被记成 Timeout 而不是 Caught，等于把真缺口藏进超时里。
    fn wait_for_requests(log: &Arc<Mutex<Vec<String>>>, n: usize) -> Vec<String> {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            let got = log.lock().expect("lock").clone();
            if got.len() >= n {
                return got;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "等 {n} 个请求超时，只到了 {} 个：{:?}",
                got.len(),
                got
            );
            thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    fn account() -> BiliAccount {
        BiliAccount::from_cookie("SESSDATA=sess-secret; bili_jct=csrf-token; DedeUserID=42")
            .expect("测试凭据")
    }

    /// 一条动态走两步：先逐张传图，再发一次 `create/dyn`。
    /// 这条测试同时钉住请求体形状——字段名写错时平台只会回一个笼统的参数错误。
    #[test]
    fn execute_uploads_then_posts_with_the_documented_shape() {
        let image = temp_image("e2e.jpg");
        let (base, handle, log) = mock(vec![UPLOAD_BODY, CREATE_BODY]);
        let client = BiliClient::with_base(&base, Some(account()));

        let data = run(
            &client,
            &account(),
            &plan("正文", &[image.to_str().unwrap()]),
        )
        .expect("端到端应成功");
        let requests = wait_for_requests(&log, 2);
        handle.join().expect("mock 线程");

        assert_eq!(
            data.get("dyn_id_str").and_then(Value::as_str),
            Some("755402172521250838")
        );

        assert_eq!(requests.len(), 2, "应当正好两步：{:?}", requests.len());

        let upload = &requests[0];
        assert!(
            upload.starts_with("POST /x/dynamic/feed/draw/upload_bfs"),
            "{upload}"
        );
        assert!(
            upload.contains("multipart/form-data; boundary=----moonpub"),
            "{upload}"
        );
        assert!(
            upload.contains(r#"name="file_up"; filename="e2e.jpg""#),
            "{upload}"
        );
        assert!(upload.contains("Content-Type: image/jpeg"), "{upload}");
        assert!(upload.contains(r#"name="category""#), "{upload}");
        assert!(upload.contains("daily"), "{upload}");
        assert!(upload.contains(r#"name="biz""#), "{upload}");
        assert!(upload.contains("new_dyn"), "{upload}");
        assert!(upload.contains("csrf-token"), "csrf 字段缺失：{upload}");
        assert!(upload.contains("Cookie: SESSDATA=sess-secret"), "{upload}");

        let create = &requests[1];
        assert!(
            create.starts_with("POST /x/dynamic/feed/create/dyn?csrf=csrf-token"),
            "{create}"
        );
        assert!(create.contains(r#""scene":2"#), "{create}");
        assert!(create.contains(r#""raw_text":"正文""#), "{create}");
        assert!(
            create.contains("http://i0.hdslb.com/bfs/new_dyn/abc.png"),
            "pics 里的 img_src 没回填上传结果：{create}"
        );
        assert!(create.contains(r#""img_width":1080"#), "{create}");
        assert!(create.contains(r#""img_height":1440"#), "{create}");
        assert!(create.contains("create.dynamic.web"), "{create}");
        // 不传 option 就是默认开评论区，别替操作者关。
        assert!(!create.contains("close_comment"), "{create}");
    }

    /// 两张图 = 两次上传 + 一次发布。传图次数和图片数必须对上，
    /// 否则多图会被静默发成单图。
    #[test]
    fn every_image_is_uploaded_before_the_single_post() {
        let first = temp_image("m1.jpg");
        let second = temp_image("m2.png");
        let (base, handle, log) = mock(vec![UPLOAD_BODY, UPLOAD_BODY, CREATE_BODY]);
        let client = BiliClient::with_base(&base, Some(account()));

        run(
            &client,
            &account(),
            &plan("正文", &[first.to_str().unwrap(), second.to_str().unwrap()]),
        )
        .expect("端到端应成功");
        let requests = wait_for_requests(&log, 3);
        handle.join().expect("mock 线程");

        assert_eq!(requests.len(), 3, "两张图应当是 2 次上传 + 1 次发布");
        assert!(
            requests[1].contains(r#"filename="m2.png""#),
            "{}",
            requests[1]
        );
        assert!(
            requests[1].contains("Content-Type: image/png"),
            "{}",
            requests[1]
        );
    }

    /// 上传失败必须立刻停：已经传上去的图不会自动回滚，
    /// 但绝不能带着半套图片去发一条残缺动态。
    #[test]
    fn a_failed_upload_stops_before_posting() {
        let image = temp_image("fail.jpg");
        let (base, handle, log) = mock(vec![r#"{"code":4100001,"message":"参数错误","ttl":1}"#]);
        let client = BiliClient::with_base(&base, Some(account()));

        let err = run(
            &client,
            &account(),
            &plan("正文", &[image.to_str().unwrap()]),
        )
        .expect_err("上传失败必须报错");
        let requests = wait_for_requests(&log, 1);
        handle.join().expect("mock 线程");

        assert!(err.to_string().contains("4100001"), "{err}");
        assert_eq!(requests.len(), 1, "上传失败后不该再发 create/dyn");
    }

    /// gif 必须带自己的 Content-Type。文档写明支持 gif，而平台靠 multipart 头
    /// 判断类型，写错只会被拒或被当成二进制流。
    #[test]
    fn gif_is_uploaded_with_its_own_content_type() {
        let image = temp_image("anim.gif");
        let (base, handle, log) = mock(vec![UPLOAD_BODY, CREATE_BODY]);
        let client = BiliClient::with_base(&base, Some(account()));

        run(
            &client,
            &account(),
            &plan("正文", &[image.to_str().unwrap()]),
        )
        .expect("端到端应成功");
        let requests = wait_for_requests(&log, 2);
        handle.join().expect("mock 线程");

        assert!(
            requests[0].contains(r#"filename="anim.gif""#),
            "{}",
            requests[0]
        );
        assert!(
            requests[0].contains("Content-Type: image/gif"),
            "{}",
            requests[0]
        );
    }

    /// 发布成功也不等于「已发布」：输出必须让操作者自己去确认。
    #[test]
    fn posted_output_does_not_claim_it_is_live() {
        let text = render_posted(&serde_json::json!({
            "dyn_id_str": "755402172521250838",
            "dyn_type": 2
        }));

        assert!(text.contains("755402172521250838"), "{text}");
        assert!(text.contains("go check it"), "{text}");
        assert!(!text.contains("published successfully"), "{text}");
    }

    /// 响应里没有 dyn_id 时不能拼一个 `https://t.bilibili.com/(not returned)`。
    #[test]
    fn posted_output_omits_the_url_when_the_id_is_missing() {
        let text = render_posted(&serde_json::json!({ "dyn_type": 2 }));
        assert!(text.contains("(not returned)"), "{text}");
        assert!(!text.contains("t.bilibili.com"), "{text}");
        assert!(!text.contains("/opus/"), "{text}");
    }

    /// 扩展名骗人必须拦：声明 `.jpg` 却塞 PNG 字节，B 站要么拒、要么存下一张坏图。
    #[test]
    fn validate_rejects_a_file_whose_bytes_contradict_its_extension() {
        let path = temp_dir().join("liar.jpg");
        std::fs::write(&path, real_png()).expect("写临时图片");
        let err = validate(&plan("正文", &[path.to_str().unwrap()]))
            .expect_err("字节与扩展名不符必须报错");
        assert!(err.to_string().contains("but its bytes are PNG"), "{err}");
    }

    /// 结构读不懂就不能当成干净的图：那正是「它带不带 EXIF/GPS」无从判断的时候。
    #[test]
    fn validate_rejects_a_file_whose_structure_cannot_be_read() {
        let path = temp_dir().join("broken.jpg");
        std::fs::write(&path, b"\xff\xd8\xff\xe0fake-jpeg").expect("写临时图片");
        let err =
            validate(&plan("正文", &[path.to_str().unwrap()])).expect_err("结构读不懂必须报错");
        assert!(err.to_string().contains("cannot be verified"), "{err}");
    }

    /// 带 EXIF 的图：预演要说人话，执行时上传的字节必须真的不再含 Exif。
    #[test]
    fn exif_is_reported_in_the_plan_and_never_uploaded() {
        let path = temp_dir().join("exif.jpg");
        std::fs::write(&path, jpeg_with_exif(&real_jpeg())).expect("写临时图片");

        let text = render_plan(&plan("正文", &[path.to_str().unwrap()]));
        assert!(text.contains("APP1/Exif"), "{text}");
        assert!(text.contains("stripping happens before upload"), "{text}");

        let (base, handle, log) = mock(vec![UPLOAD_BODY, CREATE_BODY]);
        let client = BiliClient::with_base(&base, Some(account()));
        run(
            &client,
            &account(),
            &plan("正文", &[path.to_str().unwrap()]),
        )
        .expect("端到端应成功");
        let requests = wait_for_requests(&log, 2);
        handle.join().expect("mock 线程");

        assert!(
            !requests[0].contains("Exif"),
            "上传的字节里不该再有 Exif：{}",
            requests[0]
        );
    }

    /// 干净的图不该被说成「带拍摄信息」——预演里那句判断必须两向都对。
    #[test]
    fn a_clean_image_is_reported_as_clean() {
        let image = temp_image("clean.jpg");
        let text = render_plan(&plan("正文", &[image.to_str().unwrap()]));
        assert!(text.contains("no EXIF/GPS"), "{text}");
        assert!(!text.contains("stripping happens before upload"), "{text}");
    }

    /// GIF 本模块没查过元数据：预演不能说它「no EXIF/GPS」，只能说没查。
    /// 这条测试是那句承诺的负向边界——把 `inspected` 改成恒真会在这里变红。
    #[test]
    fn a_gif_is_reported_as_not_inspected_rather_than_clean() {
        let image = temp_image("uninspected.gif");
        let text = render_plan(&plan("正文", &[image.to_str().unwrap()]));
        assert!(text.contains("metadata not inspected"), "{text}");
        assert!(
            !text.contains("no EXIF/GPS"),
            "没查过的格式不能说干净：{text}"
        );
    }

    /// `.jpeg` 与 `.jpg` 是同一个东西，两种写法都收（文档只列了 `jpg`）。
    ///
    /// 2026-12-13 实测把 `IMAGE_EXTENSIONS` 里的 `jpeg` 删掉，21 条测试全绿——数组元素
    /// 不是变异对象，所以这条只能靠测试看着。
    #[test]
    fn validate_accepts_the_jpeg_spelling() {
        let image = temp_image("spelling.jpeg");
        validate(&plan("正文", &[image.to_str().unwrap()])).expect("jpeg 拼写应通过");
    }

    /// 执行入口必须自带校验：`cli.rs` 校验过一遍，不代表每个调用方都校验过。
    ///
    /// 2026-12-13 实测把 `run` 里的 `validate(plan)?;` 整条删掉，21 条测试全绿——cargo-mutants
    /// 不为「删掉一条语句」生成变异体（25 个变异体里没有它），所以这条红线变异测试管不到。
    /// 夹具用「正文空白 + 一张真图」而不是「0 张图」：0 张图时无论如何都不会有上传发生，
    /// 测不出「先传图、再发现参数不对」；这里校验一旦缺席，那张图会真的被推进 mock。
    #[test]
    fn run_refuses_an_invalid_plan_before_sending_anything() {
        let image = temp_image("guard.jpg");
        let (base, _handle, log) = mock(vec![UPLOAD_BODY, CREATE_BODY]);
        let client = BiliClient::with_base(&base, Some(account()));

        let err = run(
            &client,
            &account(),
            &plan("   ", &[image.to_str().unwrap()]),
        )
        .expect_err("执行入口必须自带校验");

        assert!(err.to_string().contains("--text"), "{err}");
        // 这里没有竞态：mock 线程是「先记账再回包」，被测代码必须收到回包才会返回，
        // 所以 `run` 一旦返回，该发的请求早就记在 log 里了。
        let seen = log.lock().expect("lock").clone();
        assert!(seen.is_empty(), "校验没过之前一个请求都不能发：{seen:?}");
    }

    /// 上传回了空 `image_url` 必须拒：把空串填进 `pics` 发出去，平台要么报错，
    /// 要么存下一条指向空地址的坏动态。
    ///
    /// 2026-12-13 实测把 `.filter(|url| !url.is_empty())` 整条删掉，21 条测试全绿——
    /// 变异的只是 `delete !`（只会让非空 URL 反而被滤掉），删掉整条过滤器不生成变异体。
    #[test]
    fn an_empty_image_url_is_refused_before_posting() {
        const EMPTY_URL_BODY: &str = r#"{"code":0,"message":"0","ttl":1,"data":{
            "image_url":"","image_width":1080,"image_height":1440,"img_size":662.6}}"#;
        let image = temp_image("emptyurl.jpg");
        let (base, handle, log) = mock(vec![EMPTY_URL_BODY]);
        let client = BiliClient::with_base(&base, Some(account()));

        let err = run(
            &client,
            &account(),
            &plan("正文", &[image.to_str().unwrap()]),
        )
        .expect_err("空 image_url 必须报错");
        let requests = wait_for_requests(&log, 1);
        handle.join().expect("mock 线程");

        assert!(err.to_string().contains("no data.image_url"), "{err}");
        assert_eq!(requests.len(), 1, "上传结果不可用时不该再发 create/dyn");
    }

    /// 只有数字 `dyn_id` 时也要能出 id 与 URL——`dyn_id_str` 缺失不该让整条输出
    /// 变成「没发出去」。
    ///
    /// 2026-12-13 实测把那个 `or_else` 整块删掉，21 条测试全绿。
    #[test]
    fn posted_output_falls_back_to_the_numeric_id() {
        let text = render_posted(&serde_json::json!({
            "dyn_id": 755402172521250838_i64,
            "dyn_type": 2
        }));

        assert!(text.contains("dynamic id: 755402172521250838"), "{text}");
        assert!(
            text.contains("https://t.bilibili.com/755402172521250838"),
            "{text}"
        );
    }

    /// 响应回了空串 id 时不能拼一个 `https://t.bilibili.com/`：那是一个谁点都打不开
    /// 的地址，比老实说「没拿到」更坏。
    ///
    /// 2026-12-13 实测把 `.filter(|id| !id.is_empty())` 整条删掉，21 条测试全绿。
    #[test]
    fn posted_output_omits_the_url_when_the_id_is_empty() {
        let text = render_posted(&serde_json::json!({ "dyn_id_str": "", "dyn_type": 2 }));

        assert!(text.contains("(not returned)"), "{text}");
        assert!(!text.contains("t.bilibili.com"), "{text}");
        assert!(!text.contains("/opus/"), "{text}");
    }

    /// 真发之后要能核实，而 `t.bilibili.com` 那行核实不了——壳页面对编造 id 也回 200。
    ///
    /// 2026-12-14 对照矩阵（`writing/assets/2026-12-14-bili-link-01-probe-matrix.sh`）：带浏览器 UA 时真实 dyn_id 在
    /// `www.bilibili.com/opus/<id>` 回 200 且标题带作者名，编造 id 回 404「出错啦」；
    /// 同一天 `t.bilibili.com` 对两种 id 回逐字节相同的壳页面。只有 opus 区分得开。
    #[test]
    fn posted_output_adds_the_discriminating_opus_link() {
        let text = render_posted(&serde_json::json!({ "dyn_id_str": "1281542344802304017" }));
        assert!(text.contains("dynamic id: 1281542344802304017"), "{text}");
        assert!(
            text.contains("url: https://t.bilibili.com/1281542344802304017"),
            "壳页面链接仍可作为入口保留: {text}"
        );
        assert!(
            text.contains("verify: https://www.bilibili.com/opus/1281542344802304017"),
            "必须给出能区分真实与编造的 opus 链接: {text}"
        );
    }

    // ── 专栏封面 ────────────────────────────────────────────────────────────

    fn png_with_size(path: &Path, width: u32, height: u32) {
        let img = image::RgbImage::from_pixel(width, height, image::Rgb([10, 20, 30]));
        let mut buf = Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut buf, image::ImageFormat::Png)
            .expect("编码 png");
        std::fs::write(path, buf.into_inner()).expect("写临时图片");
    }

    /// 封面门槛数值本身也要钉住：常量里没有运算符，cargo-mutants 不为它生成变异体。
    #[test]
    fn article_cover_limits_match_the_editor() {
        assert_eq!(ARTICLE_COVER_MAX_BYTES, 8 * 1024 * 1024);
        assert_eq!(ARTICLE_COVER_MIN_WIDTH, 640);
        assert_eq!(ARTICLE_COVER_MIN_HEIGHT, 360);
    }

    /// 专栏封面：PC 编辑器要求 >= 640x360；恰好到门槛放行，差一像素拒。
    #[test]
    fn article_cover_checks_minimum_dimensions() {
        let dir = temp_dir();
        let ok = dir.join("cover-ok.png");
        png_with_size(&ok, ARTICLE_COVER_MIN_WIDTH, ARTICLE_COVER_MIN_HEIGHT);
        inspect_article_cover(&ok).expect("640x360 应通过");

        let narrow = dir.join("cover-narrow.png");
        png_with_size(
            &narrow,
            ARTICLE_COVER_MIN_WIDTH - 1,
            ARTICLE_COVER_MIN_HEIGHT,
        );
        let err = inspect_article_cover(&narrow).expect_err("宽不足必须拒");
        assert!(err.to_string().contains("639x360"), "{err}");

        let short = dir.join("cover-short.png");
        png_with_size(
            &short,
            ARTICLE_COVER_MIN_WIDTH,
            ARTICLE_COVER_MIN_HEIGHT - 1,
        );
        let err = inspect_article_cover(&short).expect_err("高不足必须拒");
        assert!(err.to_string().contains("640x359"), "{err}");
    }

    /// 8 MB 上限按文件字节：恰好 8 MB 不是大小错误，多 1 字节才报 caps covers at。
    #[test]
    fn article_cover_checks_the_size_limit() {
        let dir = temp_dir();
        let exact = dir.join("cover-exact.png");
        std::fs::write(&exact, vec![0_u8; ARTICLE_COVER_MAX_BYTES as usize]).expect("写临时文件");
        // 恰好 8MB 会进入结构扫描，假字节过不了；只要确认拦它的是结构扫描不是大小门。
        let err = inspect_article_cover(&exact).expect_err("假字节必须被结构扫描拒");
        assert!(!err.to_string().contains("caps covers at"), "{err}");

        let over = dir.join("cover-over.png");
        std::fs::write(&over, vec![0_u8; ARTICLE_COVER_MAX_BYTES as usize + 1])
            .expect("写临时文件");
        let err = inspect_article_cover(&over).expect_err("超 8MB 必须拒");
        assert!(err.to_string().contains("caps covers at"), "{err}");
    }

    /// 封面复用动态图片那套扩展名/魔数/结构判据，缺文件与不支持扩展名都在预演就拦。
    #[test]
    fn article_cover_reuses_the_image_checks() {
        let dir = temp_dir();
        let missing = dir.join("nope-cover.png");
        let err = inspect_article_cover(&missing).expect_err("缺文件必须报错");
        assert!(err.to_string().contains("cannot be read"), "{err}");

        let webp = dir.join("cover.webp");
        std::fs::write(&webp, b"RIFF....WEBP").expect("写临时文件");
        let err = inspect_article_cover(&webp).expect_err("不支持的扩展名必须报错");
        assert!(err.to_string().contains("bilibili accepts"), "{err}");
    }

    /// 封面走同一个 upload_bfs 端点，但按 PC 编辑器的表单传 `biz=article`，不带 category。
    #[test]
    fn article_cover_uploads_with_article_biz_and_no_category() {
        let dir = temp_dir();
        let cover = dir.join("article-cover.png");
        png_with_size(&cover, ARTICLE_COVER_MIN_WIDTH, ARTICLE_COVER_MIN_HEIGHT);
        let (base, handle, log) = mock(vec![UPLOAD_BODY]);
        let client = BiliClient::with_base(&base, Some(account()));

        let url = upload_article_cover(&client, &account(), &cover, &base).expect("上传应成功");
        let requests = wait_for_requests(&log, 1);
        handle.join().expect("mock 线程");

        assert_eq!(url, "http://i0.hdslb.com/bfs/new_dyn/abc.png");
        let upload = &requests[0];
        assert!(
            upload.starts_with("POST /x/dynamic/feed/draw/upload_bfs"),
            "{upload}"
        );
        assert!(
            upload.contains(r#"name="file_up"; filename="article-cover.png""#),
            "{upload}"
        );
        assert!(
            upload.contains("name=\"biz\"\r\n\r\narticle"),
            "biz 必须是 article: {upload}"
        );
        assert!(upload.contains("csrf-token"), "csrf 字段缺失：{upload}");
        assert!(
            !upload.contains(r#"name="category""#),
            "文章封面表单不带 category: {upload}"
        );
    }
}
