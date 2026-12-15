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

/// 输入 jpg/jpeg/png/webp → 输出 jpg。重新编码天然剥离 EXIF/GPS（不复制 container），
/// 这正是下游「进包即 jpg、无定位」那条门禁所依赖的性质。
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
}
