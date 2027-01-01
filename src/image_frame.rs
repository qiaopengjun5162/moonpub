//! 图像画框底座：把「任意输入图 → 固定画框的 JPEG」做成一份可共用的判据。
//!
//! 这一层存在的唯一理由是「同一判据抄两遍迟早会漂」。在它出现之前，
//! `xhs_package` 自己持有 `transcode`（重编码到 1080x1440 + 三种 `Fit`）与
//! `dims_ok`（尺寸合规判据）；抖音那类新平台过来时只有两个坏选择：
//!
//! 1. 把那段重编码抄一份过去——两份阈值从此各自漂移，而没人知道哪份是真的
//!    （2026-12-14 render 那一轮记下的变异体存活根因正是这个形状）；
//! 2. 让新平台 `use crate::xhs_package`——把平台耦合塞进别人的发布链，
//!    `tests/module_boundaries.rs` 的黑名单制红线本来就是为挡这个写的。
//!
//! 所以抽到 `media_meta` 同层。两者分工不重叠，别合并：
//!
//! - [`crate::media_meta`] 回答「这张图的字节里有什么、剥掉元数据后是什么」，
//!   只做**段级无损**处理，不裁图、不重编码；
//! - 本模块回答「这张图放进固定画框该长成什么样」，**必然重编码**，
//!   因此天然不携带 EXIF/GPS（不复制 container）。
//!
//! 正因为第二条，本模块的输出永远是 JPEG，下游那些「进包即 jpg、无定位」的门禁
//! 才能依赖它。改动本模块时同步复核那句结论，别顺手加 PNG 输出分支。
//!
//! 与 `media_meta` / `receipt` 一样，本模块登记在 `tests/module_boundaries.rs`
//! 的 `LEAVES` 清单里：它是别人的地基，自己不许 import 任何业务模块。平台的画框
//! 尺寸、JPEG 质量、面向用户的 `--fit` 说明文案都留在各平台模块里，本模块只接受
//! 它们作为参数传入——否则「通用底座」会开始反过来认识小红书。

use std::fs;
use std::io::{BufReader, Cursor, Seek};
use std::path::Path;

use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, GenericImage, GenericImageView, Rgba};

/// 一次重编码的目标画框（像素）。
///
/// 刻意做成值类型而不是常量：平台之间的差异**只有**这里，把宽高写死在函数里
/// 就等于把第一个平台的口径当成通用规则。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
}

impl Frame {
    /// 这个画框的 `WxH` 写法，供平台侧拼用户可见文案。
    pub fn label(self) -> String {
        format!("{}x{}", self.width, self.height)
    }
}

/// 输入图如何落进画框。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fit {
    /// 等比缩到画框以内，不裁剪不加边（默认）。
    Keep,
    /// 裁切填满画框（会丢掉超出比例的画面）。
    Fill,
    /// 等比缩放后用纯色填满画框（会出现色带）。
    Pad,
}

impl Fit {
    /// 命令行口径：三个值都是稳定的对外契约，改名等于改 CLI。
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw {
            "keep" => Ok(Self::Keep),
            "fill" => Ok(Self::Fill),
            "pad" => Ok(Self::Pad),
            other => Err(format!("--fit 只接受 keep|fill|pad，收到 {other}")),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Keep => "keep",
            Self::Fill => "fill",
            Self::Pad => "pad",
        }
    }

    /// 重编码后的实际尺寸是否仍然满足这个 fit 的承诺。
    ///
    /// `Keep` 只保证「不超出」（原图本来就小就不要放大，放大会糊），
    /// `Fill` / `Pad` 必须精确等于画框，否则说明画布逻辑错了。
    /// 这条判据是给打包门禁用的，不是给 `transcode` 自己用的——它信任调用方
    /// 传进来的是真实产物的尺寸，而不是申报值。
    pub fn dims_ok(self, frame: Frame, w: u32, h: u32) -> bool {
        match self {
            Self::Keep => w > 0 && h > 0 && w <= frame.width && h <= frame.height,
            Self::Fill | Self::Pad => w == frame.width && h == frame.height,
        }
    }
}

/// `#rrggbb` / `rrggbb` → 不透明 RGBA。alpha 恒 255：画布底色没有半透明语义。
pub fn parse_hex(rgb: &str) -> Result<Rgba<u8>, String> {
    let hex = rgb.strip_prefix('#').unwrap_or(rgb);
    if hex.len() != 6 {
        return Err(format!("--bg 要 #rrggbb，收到 {rgb}"));
    }
    let channel = |a: usize, b: usize| -> Result<u8, String> {
        u8::from_str_radix(&hex[a..b], 16).map_err(|_| format!("--bg 不是十六进制：{rgb}"))
    };
    Ok(Rgba([channel(0, 2)?, channel(2, 4)?, channel(4, 6)?, 255]))
}

/// EXIF Orientation（1..=8）。读不到、结构读不懂、值越界一律 1——不猜。
///
/// 手机竖拍的照片常带 `orientation=6/8`：像素是横躺的，靠这个标签声明「显示前
/// 转 90°」。重编码不复制 container，标签随之丢失；若不在重编码前把旋转烘进
/// 像素，出来的就是横躺图（2027-01-01 发布实测：0002.jpg 水杉林横躺）。
/// [`crate::media_meta`] 的段级剥离同理：无损剥段剥掉了标签，像素却还是横的。
pub fn orientation_of(path: &Path) -> u32 {
    let Ok(file) = fs::File::open(path) else {
        return 1;
    };
    orientation_from(&mut BufReader::new(file))
}

/// [`orientation_of`] 的字节版：给只持有字节的调用方（如 `image_prep`）用。
pub fn orientation_from_bytes(bytes: &[u8]) -> u32 {
    orientation_from(&mut Cursor::new(bytes))
}

fn orientation_from<R: std::io::BufRead + Seek>(reader: &mut R) -> u32 {
    let Ok(exif) = exif::Reader::new().read_from_container(reader) else {
        return 1;
    };
    exif.get_field(exif::Tag::Orientation, exif::In::PRIMARY)
        .and_then(|field| match &field.value {
            exif::Value::Short(v) => v.first().map(|n| u32::from(*n)),
            exif::Value::Long(v) => v.first().copied(),
            _ => None,
        })
        .filter(|v| (1..=8).contains(v))
        .unwrap_or(1)
}

/// 把 EXIF Orientation 烘焙进像素。`1`（以及未知值）原样返回。
///
/// 映射按 JEITA CP-3451 的 8 档定义，`5`/`7` 是转置/反转对角线，由旋转+镜像
/// 复合：`5 = rotate90 ∘ fliph`（等价 transpose），`7 = rotate90 ∘ flipv`
/// （等价 transverse）。复合顺序错了图不会报错、只会悄悄变成另一种错法，
/// 所以每档都有角落像素断言钉着。
pub fn apply_orientation(img: DynamicImage, orientation: u32) -> DynamicImage {
    match orientation {
        2 => img.fliph(),
        3 => img.rotate180(),
        4 => img.flipv(),
        5 => img.rotate90().fliph(),
        6 => img.rotate90(),
        7 => img.rotate90().flipv(),
        8 => img.rotate270(),
        _ => img,
    }
}

/// 输入 jpg/jpeg/png/webp → 输出 jpg。重新编码天然剥离 EXIF/GPS（不复制 container），
/// 这正是下游「进包即 jpg、无定位」那条门禁所依赖的性质。
///
/// 解码后先按 [`orientation_of`] 把方向烘进像素再进画框——重编码丢掉方向标签，
/// 不烘就横躺。无标签（值 1）时输出与旧版逐字节一致：金哈希测试仍应全绿。
///
/// 返回实际写出的宽高（不是画框尺寸）：`Keep` 下两者本就不等，调用方要用
/// [`Fit::dims_ok`] 判合规，而不是假设返回值等于传入的 frame。
pub fn transcode(
    src: &Path,
    dst: &Path,
    frame: Frame,
    quality: u8,
    fit: Fit,
    bg: Rgba<u8>,
) -> Result<(u32, u32), String> {
    let img = image::open(src).map_err(|e| format!("解码 {} 失败：{e}", src.display()))?;
    let img = apply_orientation(img, orientation_of(src));
    let out = match fit {
        Fit::Keep => img.thumbnail(frame.width, frame.height),
        Fit::Fill => img.resize_to_fill(frame.width, frame.height, FilterType::Lanczos3),
        Fit::Pad => {
            let inner = img.resize(frame.width, frame.height, FilterType::Lanczos3);
            let mut canvas = DynamicImage::new_rgba8(frame.width, frame.height);
            for y in 0..frame.height {
                for x in 0..frame.width {
                    canvas.put_pixel(x, y, bg);
                }
            }
            let (iw, ih) = inner.dimensions();
            image::imageops::overlay(
                &mut canvas,
                &inner,
                i64::from(frame.width.saturating_sub(iw) / 2),
                i64::from(frame.height.saturating_sub(ih) / 2),
            );
            canvas
        }
    };
    let (w, h) = out.dimensions();
    let mut file = fs::File::create(dst).map_err(|e| format!("写 {} 失败：{e}", dst.display()))?;
    let mut encoder = JpegEncoder::new_with_quality(&mut file, quality);
    encoder
        .encode_image(&DynamicImage::ImageRgb8(out.to_rgb8()))
        .map_err(|e| format!("编码 {} 失败：{e}", dst.display()))?;
    Ok((w, h))
}

/// 上传前预压的长边上限（本地保护阈值，不是平台明文规格）。
///
/// 2027-01-01 实测：6192×4128 原图直传 B 站被 413 拒，人手压到 2000px 后成功——
/// 把这次实测固化成判据，别再靠人记得压图。
pub const UPLOAD_MAX_EDGE: u32 = 2000;

/// 上传前预压的字节上限（同上，本地保护阈值）。截图类 PNG 像素不大但字节可以很大，
/// 只看长边会漏掉它。
pub const UPLOAD_MAX_BYTES: u64 = 4 * 1024 * 1024;

/// 上传前预压的 JPEG 画质（同上，本地保护阈值）：与 xhs/kuaishou 画框重编码
/// 取同一个值，重编码口径只有一份。
pub const UPLOAD_JPEG_QUALITY: u8 = 88;

/// [`prep_for_upload_if_needed`] 的字节内核：给只持有字节的上传路径用。
/// 返回（重编码后的 jpg 字节，实际宽高）；不需要时返回 `Ok(None)` 且不动字节，
/// 调用方继续走原来的无损剥段路径（字节不动、画质不变）。
///
/// 触发条件任一成立：长边超 `max_edge`、字节超 `max_bytes`、或带 EXIF 方向标签
/// （重编码才能把方向烘进像素，剥段只会剥掉标签留下横躺像素）。GIF 永远不预压：
/// 转码会丢动画，宁可留给平台去拒。
pub fn prep_bytes_for_upload(
    src_name: &str,
    bytes: &[u8],
    max_edge: u32,
    max_bytes: u64,
    quality: u8,
) -> Result<Option<(Vec<u8>, u32, u32)>, String> {
    if matches!(image::guess_format(bytes), Ok(image::ImageFormat::Gif)) {
        return Ok(None);
    }
    let orientation = orientation_from_bytes(bytes);
    let img = image::load_from_memory(bytes).map_err(|e| format!("解码 {src_name} 失败：{e}"))?;
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return Err(format!("{src_name} 尺寸为 0，无法判断是否需要预压"));
    }
    let oversized = w.max(h) > max_edge || bytes.len() as u64 > max_bytes;
    if !oversized && orientation == 1 {
        return Ok(None);
    }
    let img = apply_orientation(img, orientation);
    let out = if w.max(h) > max_edge {
        // 只在超限时走 thumbnail：这里是缩小，不会放大。
        img.thumbnail(max_edge, max_edge)
    } else {
        img
    };
    let (ow, oh) = out.dimensions();
    let mut buf = Vec::new();
    let mut encoder = JpegEncoder::new_with_quality(&mut buf, quality);
    encoder
        .encode_image(&DynamicImage::ImageRgb8(out.to_rgb8()))
        .map_err(|e| format!("编码 {src_name} 失败：{e}"))?;
    Ok(Some((buf, ow, oh)))
}

/// 上传前预压的文件版：[`prep_bytes_for_upload`] 触发时把重编码结果写到 `dst`
/// 并返回实际宽高；不触发返回 `Ok(None)` 且不写 `dst`。
pub fn prep_for_upload_if_needed(
    src: &Path,
    dst: &Path,
    max_edge: u32,
    max_bytes: u64,
    quality: u8,
) -> Result<Option<(u32, u32)>, String> {
    let bytes = fs::read(src).map_err(|e| format!("读 {} 失败：{e}", src.display()))?;
    let Some((jpeg, w, h)) = prep_bytes_for_upload(
        &src.display().to_string(),
        &bytes,
        max_edge,
        max_bytes,
        quality,
    )?
    else {
        return Ok(None);
    };
    fs::write(dst, jpeg).map_err(|e| format!("写 {} 失败：{e}", dst.display()))?;
    Ok(Some((w, h)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 画框文案：平台的 `--fit` 说明要拼它，拼错一个 `x` 就是对外口径漂移。
    #[test]
    fn frame_label_is_the_shape_docs_quote() {
        assert_eq!(
            Frame {
                width: 1080,
                height: 1440
            }
            .label(),
            "1080x1440"
        );
    }

    /// `Fit::parse` 是 CLI 的稳定面：改名会让用户的 `--fill` 变成报错。
    #[test]
    fn fit_parse_is_round_trippable_and_rejects_anything_else() {
        for raw in ["keep", "fill", "pad"] {
            assert_eq!(Fit::parse(raw).unwrap().as_str(), raw);
        }
        for bad in ["", "KEEP", "cover", "contain", "keep "] {
            assert!(Fit::parse(bad).is_err(), "{bad} 不该被接受");
        }
    }

    /// `dims_ok` 三档各有边界，且「等于画框」这个值同时满足 Keep 与 Fill/Pad——
    /// 少测一侧的话，把 `<=` 改成 `<` 或把 `==` 改成 `>=` 都不会有人发现。
    #[test]
    fn dims_ok_keeps_the_three_contracts_distinct() {
        let frame = Frame {
            width: 1080,
            height: 1440,
        };
        assert!(Fit::Keep.dims_ok(frame, 1, 1));
        assert!(Fit::Keep.dims_ok(frame, 1080, 1440));
        assert!(!Fit::Keep.dims_ok(frame, 1081, 1440));
        assert!(!Fit::Keep.dims_ok(frame, 0, 0));

        assert!(Fit::Fill.dims_ok(frame, 1080, 1440));
        assert!(!Fit::Fill.dims_ok(frame, 1, 1));
        assert!(!Fit::Pad.dims_ok(frame, 1079, 1440));
    }

    #[test]
    fn parse_hex_accepts_both_spellings_and_rejects_the_rest() {
        assert_eq!(parse_hex("#1e4d42").unwrap(), Rgba([30, 77, 66, 255]));
        assert_eq!(parse_hex("1e4d42").unwrap(), Rgba([30, 77, 66, 255]));
        for bad in ["#1e4d4", "#1e4d422", "zzzzzz", "", "#abcde"] {
            assert!(parse_hex(bad).is_err(), "{bad} 不该被接受");
        }
    }

    /// 2x3 非对称测试图：四角各一色，转错了角会换色，比尺寸断言灵敏。
    fn corners() -> DynamicImage {
        let mut buf = image::RgbaImage::from_pixel(2, 3, Rgba([0, 0, 0, 255]));
        buf.put_pixel(0, 0, Rgba([255, 0, 0, 255])); // (0,0) 红
        buf.put_pixel(1, 0, Rgba([0, 255, 0, 255])); // (1,0) 绿
        buf.put_pixel(0, 2, Rgba([0, 0, 255, 255])); // (0,2) 蓝
        buf.put_pixel(1, 2, Rgba([255, 255, 0, 255])); // (1,2) 黄
        DynamicImage::ImageRgba8(buf)
    }

    fn px(img: &DynamicImage, x: u32, y: u32) -> Rgba<u8> {
        img.as_rgba8().unwrap().get_pixel(x, y).to_owned()
    }

    const RED: Rgba<u8> = Rgba([255, 0, 0, 255]);
    const GREEN: Rgba<u8> = Rgba([0, 255, 0, 255]);
    const BLUE: Rgba<u8> = Rgba([0, 0, 255, 255]);
    const YELLOW: Rgba<u8> = Rgba([255, 255, 0, 255]);

    /// 八档 Orientation 各自的角落落点，按 JEITA CP-3451 的显示变换逐档钉死。
    /// `5`/`7` 是复合变换，顺序错了角会换色，单靠尺寸断言发现不了。
    #[test]
    fn apply_orientation_maps_all_eight_stances() {
        let base = corners();
        // 1 原样
        let o1 = apply_orientation(base.clone(), 1);
        assert_eq!(o1.dimensions(), (2, 3));
        assert_eq!(px(&o1, 0, 0), RED);
        // 2 水平镜像
        let o2 = apply_orientation(base.clone(), 2);
        assert_eq!(o2.dimensions(), (2, 3));
        assert_eq!(px(&o2, 0, 0), GREEN);
        assert_eq!(px(&o2, 1, 0), RED);
        // 3 旋转 180°
        let o3 = apply_orientation(base.clone(), 3);
        assert_eq!(o3.dimensions(), (2, 3));
        assert_eq!(px(&o3, 0, 0), YELLOW);
        // 4 垂直镜像
        let o4 = apply_orientation(base.clone(), 4);
        assert_eq!(o4.dimensions(), (2, 3));
        assert_eq!(px(&o4, 0, 0), BLUE);
        // 5 转置（主对角线）：尺寸互换，(0,0) 仍是红
        let o5 = apply_orientation(base.clone(), 5);
        assert_eq!(o5.dimensions(), (3, 2));
        assert_eq!(px(&o5, 0, 0), RED);
        assert_eq!(px(&o5, 0, 1), GREEN);
        // 6 顺时针 90°
        let o6 = apply_orientation(base.clone(), 6);
        assert_eq!(o6.dimensions(), (3, 2));
        assert_eq!(px(&o6, 0, 0), BLUE);
        assert_eq!(px(&o6, 2, 0), RED);
        // 7 反对角线
        let o7 = apply_orientation(base.clone(), 7);
        assert_eq!(o7.dimensions(), (3, 2));
        assert_eq!(px(&o7, 0, 0), YELLOW);
        // 8 顺时针 270°（逆 90°）
        let o8 = apply_orientation(base.clone(), 8);
        assert_eq!(o8.dimensions(), (3, 2));
        assert_eq!(px(&o8, 0, 0), GREEN);
        assert_eq!(px(&o8, 2, 0), YELLOW);
        assert_eq!(px(&o8, 2, 1), BLUE);
        // 越界值与 1 同义：不猜
        assert_eq!(px(&apply_orientation(base.clone(), 0), 0, 0), RED);
        assert_eq!(px(&apply_orientation(base, 9), 0, 0), RED);
    }

    /// 造一段带 Orientation 的 APP1/Exif：TIFF 大端、IFD0 单条 SHORT(3) tag 0x0112。
    fn jpeg_with_orientation(orientation: u16) -> Vec<u8> {
        let mut base = std::io::Cursor::new(Vec::new());
        corners()
            .write_to(&mut base, image::ImageFormat::Jpeg)
            .unwrap();
        let base = base.into_inner();

        let mut tiff = Vec::new();
        tiff.extend_from_slice(b"Exif\0\0");
        tiff.extend_from_slice(b"MM\x00\x2a");
        tiff.extend_from_slice(&8u32.to_be_bytes()); // IFD0 偏移
        tiff.extend_from_slice(&1u16.to_be_bytes()); // 1 条目录项
        tiff.extend_from_slice(&0x0112u16.to_be_bytes()); // Orientation
        tiff.extend_from_slice(&3u16.to_be_bytes()); // SHORT
        tiff.extend_from_slice(&1u32.to_be_bytes()); // count 1
        tiff.extend_from_slice(&orientation.to_be_bytes());
        tiff.extend_from_slice(&0u16.to_be_bytes()); // 4 字节值字段补齐
        tiff.extend_from_slice(&0u32.to_be_bytes()); // 无下一 IFD

        let mut out = Vec::from(&base[..2]); // SOI
        out.extend_from_slice(&[0xFF, 0xE1]);
        out.extend_from_slice(&((tiff.len() + 2) as u16).to_be_bytes());
        out.extend_from_slice(&tiff);
        out.extend_from_slice(&base[2..]);
        out
    }

    #[test]
    fn orientation_reads_the_exif_tag_and_defaults_to_one() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("o8.jpg");
        fs::write(&path, jpeg_with_orientation(8)).unwrap();
        assert_eq!(orientation_of(&path), 8);
        assert_eq!(orientation_from_bytes(&fs::read(&path).unwrap()), 8);

        let plain = dir.path().join("plain.jpg");
        let mut cur = std::io::Cursor::new(Vec::new());
        corners()
            .write_to(&mut cur, image::ImageFormat::Jpeg)
            .unwrap();
        fs::write(&plain, cur.into_inner()).unwrap();
        assert_eq!(orientation_of(&plain), 1, "没有标签时必须是 1，不猜");

        let bogus = dir.path().join("bogus.jpg");
        fs::write(&bogus, jpeg_with_orientation(9)).unwrap();
        assert_eq!(orientation_of(&bogus), 1, "越界值按 1 处理");

        let missing = dir.path().join("missing.jpg");
        assert_eq!(orientation_of(&missing), 1, "读不到文件按 1 处理");
    }

    /// 端到端：`orientation=8` 的 2x3 图过 `transcode` 后必须是 3x2 的正图——
    /// 这就是 2027-01-01 发布时 0002.jpg 横躺的那条路径。画框取 3x2：不转的话
    /// 2x3 竖图塞不进 3x2 横框，尺寸会先缩成别的值，断言就红。
    #[test]
    fn transcode_bakes_the_orientation_before_fitting() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("rotated.jpg");
        fs::write(&src, jpeg_with_orientation(8)).unwrap();
        let dst = dir.path().join("out.jpg");
        let (w, h) = transcode(
            &src,
            &dst,
            Frame {
                width: 3,
                height: 2,
            },
            88,
            Fit::Keep,
            Rgba([0, 0, 0, 255]),
        )
        .unwrap();
        assert_eq!((w, h), (3, 2), "orientation=8 必须转成宽 3 高 2");
    }

    #[test]
    fn small_clean_image_is_left_alone_and_dst_stays_unwritten() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("ok.jpg");
        let mut cur = std::io::Cursor::new(Vec::new());
        corners()
            .write_to(&mut cur, image::ImageFormat::Jpeg)
            .unwrap();
        fs::write(&src, cur.into_inner()).unwrap();
        let dst = dir.path().join("out.jpg");
        let got = prep_for_upload_if_needed(&src, &dst, 2000, 4 * 1024 * 1024, 88).unwrap();
        assert_eq!(got, None, "干净小图不该重编码");
        assert!(!dst.exists(), "没预压就不许写 dst");
    }

    /// 2027-01-01 B 站 413 的那条路径：长边超限必须缩到 2000px 以内。
    #[test]
    fn oversized_image_is_shrunk_to_the_edge_cap() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("big.jpg");
        DynamicImage::new_rgb8(2200, 1000)
            .save_with_format(&src, image::ImageFormat::Jpeg)
            .unwrap();
        let dst = dir.path().join("out.jpg");
        let (w, h) = prep_for_upload_if_needed(&src, &dst, 2000, 4 * 1024 * 1024, 88)
            .unwrap()
            .expect("超限必须预压");
        assert_eq!((w, h), (2000, 909), "长边压到 2000，等比不放大");
        assert!(dst.exists());
    }

    /// 尺寸不超但字节超（截图类 PNG）也要压：只看长边会漏掉它。
    #[test]
    fn byte_budget_alone_triggers_prep() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("tiny.png");
        corners()
            .save_with_format(&src, image::ImageFormat::Png)
            .unwrap();
        let dst = dir.path().join("out.jpg");
        let got = prep_for_upload_if_needed(&src, &dst, 2000, 10, 88).unwrap();
        assert!(got.is_some(), "字节超限必须预压");
        assert!(dst.exists());
    }

    /// 带方向标签的小图也要预压：剥段剥不正，重编码才能把方向烘进像素。
    #[test]
    fn orientation_tag_alone_triggers_prep() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("rotated.jpg");
        fs::write(&src, jpeg_with_orientation(8)).unwrap();
        let dst = dir.path().join("out.jpg");
        let (w, h) = prep_for_upload_if_needed(&src, &dst, 2000, 4 * 1024 * 1024, 88)
            .unwrap()
            .expect("带方向标签必须预压");
        assert_eq!((w, h), (3, 2), "方向先烘再落盘");
    }

    /// GIF 永远不预压：转码会丢动画，宁可把拒掉的机会留给平台。
    #[test]
    fn gif_is_never_reencoded() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("anim.gif");
        corners()
            .save_with_format(&src, image::ImageFormat::Gif)
            .unwrap();
        let dst = dir.path().join("out.jpg");
        let got = prep_for_upload_if_needed(&src, &dst, 2, 1, 88).unwrap();
        assert_eq!(got, None, "GIF 尺寸和字节双双超限也不许转");
        assert!(!dst.exists());
    }

    /// 字节版与文件版同一判据：超限输入返回 JPEG 字节（SOI 开头），不碰文件系统。
    #[test]
    fn prep_bytes_returns_jpeg_for_oversized_input() {
        let mut cur = std::io::Cursor::new(Vec::new());
        DynamicImage::new_rgb8(2200, 1000)
            .write_to(&mut cur, image::ImageFormat::Png)
            .unwrap();
        let png = cur.into_inner();
        let (jpeg, w, h) = prep_bytes_for_upload("big.png", &png, 2000, 4 * 1024 * 1024, 88)
            .unwrap()
            .expect("超限必须预压");
        assert_eq!((w, h), (2000, 909), "长边压到 2000，等比不放大");
        assert_eq!(&jpeg[..2], &[0xFF, 0xD8], "产物必须是 JPEG");
    }

    /// 干净小图的字节原样返回 None：上传路径继续走无损剥段。
    #[test]
    fn prep_bytes_leaves_clean_small_images_alone() {
        let mut cur = std::io::Cursor::new(Vec::new());
        corners()
            .write_to(&mut cur, image::ImageFormat::Jpeg)
            .unwrap();
        let jpeg = cur.into_inner();
        assert_eq!(
            prep_bytes_for_upload("ok.jpg", &jpeg, 2000, 4 * 1024 * 1024, 88).unwrap(),
            None
        );
    }
}
