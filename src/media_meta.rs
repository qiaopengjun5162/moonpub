//! 图片字节的两份判据，只有这一处真源。
//!
//! 格式看魔数、元数据看段/块——两者都不能看扩展名：扩展名是给人看的，
//! 改个后缀不需要任何工具，而「声明成 `image/jpeg` 却塞 PNG 字节」在上传
//! 那一侧的表现是「要么被拒、要么存下一张坏图」，两种都很难查。
//!
//! # 为什么剥离而不是只警告
//!
//! 手机原图的 EXIF 里通常有 GPS 纬度和经度、机型和拍摄时间。把它们原样传上
//! 第三方 CDN，等于把「这顿饭拍在哪」交给平台。本模块在**上传前**做无损的
//! 段级剥离：图像数据一个字节都不动，只丢元数据段，所以画质、尺寸、色彩
//! 都不变——重新编码也能剥离，但那是拿画质换隐私。
//!
//! # 判据同源
//!
//! 「有没有元数据」和「剥离后是什么」来自同一次扫描（[`scan`]），不是两份
//! 各自实现的规则——两份判据迟早分叉，分叉之后没人知道哪份是真的。
//! [`has_metadata`] 在结构读不懂时返回 `true`（故障关闭）：读不懂就不该假设
//! 它干净。
//!
//! # 丢什么、留什么
//!
//! 丢：COM 注释段，以及 APP1–APP15 里除 APP2 / APP14 之外的全部。
//! APP1 装着 Exif 与 XMP；APP13 装着 IPTC / Photoshop；APP7–APP10 是厂商
//! 私有段（实测华为原图在这四段里放了东西）。留：APP0（JFIF 结构信息）、
//! APP2（ICC 色彩配置，丢了会偏色）、APP14（Adobe 标记，影响 YCbCr / CMYK
//! 怎么解释）。
//!
//! PNG 丢 `eXIf` 与三个文本块（`tEXt` / `zTXt` / `iTXt`，XMP 常藏在里面），
//! 其余块原样保留。GIF 没有标准化的定位元数据段，为免误伤动画结构，原样返回，
//! 并且**不声称查过**——见 [`Scan::inspected`]。

/// 图片的真实格式。**只看魔数。**
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ImageFormat {
    Jpeg,
    Png,
    Gif,
}

impl ImageFormat {
    /// 上传时声明的 MIME。必须与字节一致，不能跟扩展名走。
    pub(crate) fn mime(self) -> &'static str {
        match self {
            ImageFormat::Jpeg => "image/jpeg",
            ImageFormat::Png => "image/png",
            ImageFormat::Gif => "image/gif",
        }
    }

    /// 给人看的名字，报错用。
    pub(crate) fn label(self) -> &'static str {
        match self {
            ImageFormat::Jpeg => "JPEG",
            ImageFormat::Png => "PNG",
            ImageFormat::Gif => "GIF",
        }
    }

    /// 这个格式惯用的扩展名（小写，不含点）。用来查「扩展名与字节是否一致」。
    pub(crate) fn extensions(self) -> &'static [&'static str] {
        match self {
            ImageFormat::Jpeg => &["jpg", "jpeg"],
            ImageFormat::Png => &["png"],
            ImageFormat::Gif => &["gif"],
        }
    }
}

/// 按魔数认格式。认不出来就是 `None`——不猜。
pub(crate) fn sniff_format(bytes: &[u8]) -> Option<ImageFormat> {
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(ImageFormat::Jpeg)
    } else if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        Some(ImageFormat::Png)
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some(ImageFormat::Gif)
    } else {
        None
    }
}

/// 一次扫描的全部结论。
pub(crate) struct Scan {
    pub(crate) format: ImageFormat,
    /// 发现的元数据段/块；空只表示「没发现」。标签是给人看的，如 `APP1/Exif`。
    pub(crate) markers: Vec<&'static str>,
    /// 剥离元数据后的字节。没有元数据时与输入逐字节相同。
    pub(crate) stripped: Vec<u8>,
    /// 这次扫描**真的查过**元数据没有。
    ///
    /// `markers` 为空有两种意思：「查过，干净」和「压根没查」。把两者混成一句
    /// 「没有 EXIF/GPS」就是谎报——调用方必须先看这个字段，再决定怎么对外说话。
    pub(crate) inspected: bool,
}

/// 扫一遍字节，同时回答「有没有元数据」和「剥离后是什么」。
///
/// 结构读不懂（截断、段长度越界、魔数不认识）就返回 `Err`：调用方据此硬拦，
/// 不要把读不懂的图当成干净的图传出去。
pub(crate) fn scan(bytes: &[u8]) -> Result<Scan, String> {
    let format = sniff_format(bytes).ok_or_else(|| {
        "魔数不是 JPEG / PNG / GIF，无法确认格式，也无法确认是否带拍摄信息".to_owned()
    })?;
    let mut markers = Vec::new();
    let mut stripped = Vec::with_capacity(bytes.len());
    let inspected = match format {
        ImageFormat::Jpeg => {
            scan_jpeg(bytes, &mut stripped, &mut markers)?;
            true
        }
        ImageFormat::Png => {
            scan_png(bytes, &mut stripped, &mut markers)?;
            true
        }
        // GIF 没有标准化的定位元数据段，原样返回，不猜它的块结构——所以也没查过。
        ImageFormat::Gif => {
            stripped.extend_from_slice(bytes);
            false
        }
    };
    Ok(Scan {
        format,
        markers,
        stripped,
        inspected,
    })
}

/// 这张图带不带元数据。读不懂时算「带」——故障关闭。
///
/// 对没查过的格式（GIF）返回 `false`：它没有标准化的元数据段，本模块不猜它的块
/// 结构。**这不等于「它干净」**——要据此对外下结论，先看 [`Scan::inspected`]。
pub(crate) fn has_metadata(bytes: &[u8]) -> bool {
    match scan(bytes) {
        Ok(scan) => !scan.markers.is_empty(),
        Err(_) => true,
    }
}

/// JPEG 段级扫描：丢元数据段，其余原样拷贝。
///
/// 只在 SOS 之前做段解析。SOS 之后是熵编码数据，里面会出现 `FF 00` 转义，
/// 继续按段解析会把图像数据切坏——所以遇到 SOS 就把剩下的字节整段带走。
fn scan_jpeg(
    bytes: &[u8],
    out: &mut Vec<u8>,
    markers: &mut Vec<&'static str>,
) -> Result<(), String> {
    if bytes.len() < 4 {
        return Err("JPEG 短于 4 字节，没有可解析的段".to_owned());
    }
    out.extend_from_slice(&bytes[..2]); // SOI

    let mut i = 2;
    // 每一轮至少把 i 往前推 1（不带长度的 marker 推 header_end - i，带长度的段推
    // len ≥ 2），所以段数不可能超过字节数。给循环一个与输入长度挂钩的上限：一旦
    // 推进量被写错（变异测试实测 `header_end + len` 写成 `header_end - len` 会让 i
    // 往回走、在 `len == 2` 的夹具上原地打转），也只会多转几圈然后报错，而不是把
    // 整个测试进程挂到超时。
    for _ in 0..=bytes.len() {
        if i >= bytes.len() {
            return Err(format!("JPEG 在偏移 {i} 处截断（段头缺失）"));
        }
        if bytes[i] != 0xFF {
            return Err(format!("JPEG 偏移 {i} 处不是段边界（缺少 0xFF）"));
        }
        // marker 前允许有任意多个 0xFF 填充字节。上面已经拦过 `bytes[i] != 0xFF`，
        // 所以从 i 起找第一个不是 0xFF 的位置就是 marker；一路填到文件末尾就是
        // 没有 marker。
        //
        // 这里写成 find 而不是手推 `j += 1`：手推的写法同时养出两类变异噪音
        // （`i + 1` 改 `i * 1` 是等价变异，`j += 1` 改 `j *= 1` 是死循环变异），
        // 变异测试实测两者都活着或超时。find 没有可漂移的推进量。
        let j = (i..bytes.len())
            .find(|&k| bytes[k] != 0xFF)
            .ok_or_else(|| format!("JPEG 偏移 {i} 处的 marker 截断"))?;
        let marker = bytes[j];
        let seg_start = i;
        let header_end = j + 1;

        // 不带长度字段的 marker：SOI / TEM / RSTn。
        if marker == 0xD8 || marker == 0x01 || (0xD0..=0xD7).contains(&marker) {
            out.extend_from_slice(&bytes[seg_start..header_end]);
            i = header_end;
            continue;
        }
        // EOI：把剩下的都带走，收尾。
        if marker == 0xD9 {
            out.extend_from_slice(&bytes[seg_start..]);
            return Ok(());
        }
        if header_end + 2 > bytes.len() {
            return Err(format!("JPEG 偏移 {header_end} 处的段长度截断"));
        }
        let len = u16::from_be_bytes([bytes[header_end], bytes[header_end + 1]]) as usize;
        if len < 2 {
            return Err(format!("JPEG 偏移 {header_end} 处的段长度 {len} 小于 2"));
        }
        let seg_end = header_end + len;
        if seg_end > bytes.len() {
            return Err(format!(
                "JPEG 偏移 {seg_start} 处的段声明 {len} 字节，超出文件长度"
            ));
        }

        // SOS：此后是熵编码数据，原样带走，不再解析。
        if marker == 0xDA {
            out.extend_from_slice(&bytes[seg_start..]);
            return Ok(());
        }

        match jpeg_segment_label(marker, &bytes[header_end + 2..seg_end]) {
            Some(label) => markers.push(label),
            None => out.extend_from_slice(&bytes[seg_start..seg_end]),
        }
        i = seg_end;
    }
    Err(format!("JPEG 段数超过字节数 {}，结构异常", bytes.len()))
}

/// 这个 JPEG 段是不是元数据。是就返回给人看的标签。
fn jpeg_segment_label(marker: u8, payload: &[u8]) -> Option<&'static str> {
    match marker {
        // COM：注释段，可能写着备注或相机说明。
        0xFE => Some("COM"),
        // APP0（JFIF / JFXX）：结构与缩略图信息，留着。
        0xE0 => None,
        // APP2：ICC 色彩配置，丢了会偏色。
        0xE2 => None,
        // APP14：Adobe 标记，影响 YCbCr / CMYK 怎么解释。
        0xEE => None,
        // APP1：Exif 或 XMP。
        0xE1 => Some(if payload.starts_with(b"Exif\0\0") {
            "APP1/Exif"
        } else if payload.starts_with(b"http://ns.adobe.com/xap/1.0/") {
            "APP1/XMP"
        } else {
            "APP1"
        }),
        // 其余 APPn：APP13 是 IPTC / Photoshop，APP7–APP10 是厂商私有段。
        0xE3..=0xEF => Some("APPn"),
        _ => None,
    }
}

/// PNG 块级扫描：丢元数据块，其余原样拷贝。
///
/// 保留的块连同各自的 CRC 原样搬运，所以不需要重算任何校验。
fn scan_png(
    bytes: &[u8],
    out: &mut Vec<u8>,
    markers: &mut Vec<&'static str>,
) -> Result<(), String> {
    out.extend_from_slice(&bytes[..8]); // 签名
    let mut i = 8;
    while i < bytes.len() {
        if i + 8 > bytes.len() {
            return Err(format!("PNG 偏移 {i} 处的块头截断"));
        }
        let len = u32::from_be_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]) as usize;
        let kind = &bytes[i + 4..i + 8];
        // 4 字节长度 + 4 字节类型 + 数据 + 4 字节 CRC。
        let end = i
            .checked_add(12)
            .and_then(|v| v.checked_add(len))
            .ok_or_else(|| format!("PNG 偏移 {i} 处的块长度 {len} 溢出"))?;
        if end > bytes.len() {
            return Err(format!("PNG 偏移 {i} 处的块声明 {len} 字节，超出文件长度"));
        }
        match png_chunk_label(kind) {
            Some(label) => markers.push(label),
            None => out.extend_from_slice(&bytes[i..end]),
        }
        i = end;
        if kind == b"IEND" {
            // IEND 之后多余的东西原样留着，不替它做主。
            //
            // 写 `i != bytes.len()` 而不是 `i < bytes.len()`：上面已经拦过
            // `end > bytes.len()`，所以 i 恒 ≤ len，两者完全等价。但 `<` 改 `<=`
            // 是等价变异（i == len 时多切一个空切片），而 `!=` 改 `==` 会被
            // `bytes_after_iend_are_kept_untouched` 抓住——少养一条 exclude。
            if i != bytes.len() {
                out.extend_from_slice(&bytes[i..]);
            }
            return Ok(());
        }
    }
    Err("PNG 没有 IEND 块，结构不完整".to_owned())
}

/// 这个 PNG 块是不是元数据。是就返回给人看的标签。
fn png_chunk_label(kind: &[u8]) -> Option<&'static str> {
    match kind {
        b"eXIf" => Some("eXIf"),
        b"tEXt" => Some("tEXt"),
        b"zTXt" => Some("zTXt"),
        b"iTXt" => Some("iTXt"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    /// 用 `image` 编一张真图——假字节过不了段扫描，也证明不了剥离没把图切坏。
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

    /// 在 SOI 之后插一个段，得到「带元数据的 JPEG」。
    fn jpeg_with_segment(base: &[u8], marker: u8, payload: &[u8]) -> Vec<u8> {
        let mut out = Vec::from(&base[..2]);
        out.push(0xFF);
        out.push(marker);
        let len = (payload.len() + 2) as u16;
        out.extend_from_slice(&len.to_be_bytes());
        out.extend_from_slice(payload);
        out.extend_from_slice(&base[2..]);
        out
    }

    /// 在第一个块之后插一个块，得到「带元数据的 PNG」。
    fn png_with_chunk_after_ihdr(base: &[u8], kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let ihdr_len = u32::from_be_bytes([base[8], base[9], base[10], base[11]]) as usize;
        let cut = 8 + 12 + ihdr_len;
        let mut out = Vec::from(&base[..cut]);
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        out.extend_from_slice(&[0, 0, 0, 0]); // CRC：扫描器不校验，原样搬运
        out.extend_from_slice(&base[cut..]);
        out
    }

    fn decodes(bytes: &[u8], format: image::ImageFormat) -> image::DynamicImage {
        image::load_from_memory_with_format(bytes, format).expect("剥离后的图必须仍能解码")
    }

    /// `expect_err` 要求 `Scan: Debug`。不想为了测试给产品结构挂 derive（它还会让
    /// `exclude_re` 里的行号漂移），用这个代替。
    fn scan_err(bytes: &[u8], what: &str) -> String {
        match scan(bytes) {
            Ok(ok) => panic!("{what}：不该扫成功，markers={:?}", ok.markers),
            Err(e) => e,
        }
    }

    /// 在 SOI 之后插若干个 `0xFF` 填充字节，再接一个段。
    ///
    /// 填充字节（fill bytes）是合规 JPEG 的一部分：marker 前允许有任意多个 `0xFF`，
    /// 不是所有编码器都会产生，但产生了就是合法图——扫描器把它们当成「读不懂」就
    /// 是把能用的图硬拦在门外。
    fn jpeg_with_padding_and_segment(
        base: &[u8],
        padding: usize,
        marker: u8,
        payload: &[u8],
    ) -> Vec<u8> {
        let mut out = Vec::from(&base[..2]);
        out.extend(std::iter::repeat_n(0xFF_u8, padding));
        out.push(0xFF);
        out.push(marker);
        let len = (payload.len() + 2) as u16;
        out.extend_from_slice(&len.to_be_bytes());
        out.extend_from_slice(payload);
        out.extend_from_slice(&base[2..]);
        out
    }

    /// 在 SOI 之后插一个不带长度字段的 marker（SOI / TEM / RSTn）。
    fn jpeg_with_bare_marker(base: &[u8], marker: u8) -> Vec<u8> {
        let mut out = Vec::from(&base[..2]);
        out.extend_from_slice(&[0xFF, marker]);
        out.extend_from_slice(&base[2..]);
        out
    }

    #[test]
    fn format_comes_from_magic_bytes_not_from_the_extension() {
        assert_eq!(
            sniff_format(&[0xFF, 0xD8, 0xFF, 0xE0]),
            Some(ImageFormat::Jpeg)
        );
        assert_eq!(
            sniff_format(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]),
            Some(ImageFormat::Png)
        );
        assert_eq!(sniff_format(b"GIF89a...."), Some(ImageFormat::Gif));
        assert_eq!(sniff_format(b"GIF87a...."), Some(ImageFormat::Gif));
        assert_eq!(sniff_format(b"BM......"), None);
        assert_eq!(sniff_format(&[]), None);
    }

    #[test]
    fn mime_follows_the_real_format() {
        assert_eq!(ImageFormat::Jpeg.mime(), "image/jpeg");
        assert_eq!(ImageFormat::Png.mime(), "image/png");
        assert_eq!(ImageFormat::Gif.mime(), "image/gif");
        assert_eq!(ImageFormat::Jpeg.extensions(), &["jpg", "jpeg"]);
    }

    #[test]
    fn a_clean_jpeg_is_returned_byte_for_byte() {
        let jpeg = real_jpeg();
        let scan = scan(&jpeg).expect("真 jpg 必须能扫");
        assert_eq!(scan.format, ImageFormat::Jpeg);
        assert!(scan.inspected, "JPEG 必须真的查过");
        assert!(scan.markers.is_empty(), "image 编码的 jpg 不该带元数据段");
        assert_eq!(scan.stripped, jpeg, "没有元数据时不该改动任何字节");
    }

    #[test]
    fn exif_is_found_and_removed_without_touching_the_pixels() {
        let base = real_jpeg();
        let with_exif = jpeg_with_segment(&base, 0xE1, b"Exif\0\0MM\x00\x2a\x00\x00\x00\x08");
        let scan = scan(&with_exif).expect("必须能扫");
        assert_eq!(scan.markers, vec!["APP1/Exif"]);
        assert!(!has_metadata(&scan.stripped), "剥离后不该再带元数据");
        assert_eq!(
            decodes(&scan.stripped, image::ImageFormat::Jpeg)
                .to_rgb8()
                .dimensions(),
            (4, 4)
        );
    }

    #[test]
    fn xmp_and_vendor_segments_are_removed() {
        let base = real_jpeg();
        let xmp = jpeg_with_segment(&base, 0xE1, b"http://ns.adobe.com/xap/1.0/\0<x:xmpmeta/>");
        let vendor = jpeg_with_segment(&xmp, 0xE7, b"HUAWEI-PRIVATE");
        let scan = scan(&vendor).expect("必须能扫");
        assert!(scan.markers.contains(&"APP1/XMP"), "{:?}", scan.markers);
        assert!(scan.markers.contains(&"APPn"), "{:?}", scan.markers);
        assert!(!has_metadata(&scan.stripped));
    }

    #[test]
    fn comments_are_removed_but_colour_critical_segments_stay() {
        let base = real_jpeg();
        let with_com = jpeg_with_segment(&base, 0xFE, b"shot at home");
        let with_icc = jpeg_with_segment(&with_com, 0xE2, b"ICC_PROFILE\0");
        let with_adobe = jpeg_with_segment(&with_icc, 0xEE, b"Adobe");
        let scan = scan(&with_adobe).expect("必须能扫");
        assert_eq!(scan.markers, vec!["COM"], "只该丢 COM");
        let kept = String::from_utf8_lossy(&scan.stripped).into_owned();
        assert!(kept.contains("ICC_PROFILE"), "ICC 必须留，丢了会偏色");
        assert!(kept.contains("Adobe"), "APP14 必须留");
    }

    #[test]
    fn a_png_loses_its_exif_and_text_chunks_but_keeps_the_image() {
        let base = real_png();
        let with_exif = png_with_chunk_after_ihdr(&base, b"eXIf", b"MM\x00\x2a");
        let with_text = png_with_chunk_after_ihdr(&with_exif, b"tEXt", b"Comment\0home");
        let scan = scan(&with_text).expect("必须能扫");
        assert!(scan.markers.contains(&"eXIf"), "{:?}", scan.markers);
        assert!(scan.markers.contains(&"tEXt"), "{:?}", scan.markers);
        assert!(scan.inspected, "PNG 必须真的查过");
        assert!(!has_metadata(&scan.stripped));
        assert_eq!(
            decodes(&scan.stripped, image::ImageFormat::Png)
                .to_rgb8()
                .dimensions(),
            (4, 4)
        );
    }

    #[test]
    fn gif_is_passed_through_untouched() {
        let mut gif = Vec::from(b"GIF89a");
        gif.extend_from_slice(&[0x01, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00]);
        let scan = scan(&gif).expect("GIF 必须能扫");
        assert_eq!(scan.format, ImageFormat::Gif);
        assert!(scan.markers.is_empty());
        assert!(
            !scan.inspected,
            "没查过就不能被当成干净——inspected 必须为假"
        );
        assert_eq!(scan.stripped, gif);
    }

    #[test]
    fn an_unreadable_structure_fails_closed() {
        // 声明了一个超出文件长度的段：读不懂就不能当成干净的图。
        let broken = vec![0xFF, 0xD8, 0xFF, 0xE1, 0xFF, 0xFF, 0x00];
        assert!(scan(&broken).is_err());
        assert!(has_metadata(&broken), "读不懂必须按「带元数据」处理");
        assert!(scan(b"not an image at all").is_err());
        assert!(has_metadata(b"not an image at all"));
        assert!(scan(&[0xFF, 0xD8]).is_err());
    }

    #[test]
    fn a_png_without_iend_is_rejected() {
        let mut png = real_png();
        let cut = png.len() - 12; // 砍掉 IEND
        png.truncate(cut);
        assert!(scan(&png).is_err(), "缺 IEND 的 PNG 不能当成干净图");
        // 报错要说清是缺 IEND，而不是「块头截断」：后者会把排查方向带到文件是怎么
        // 传输坏的上面。变异测试实测 `while i < bytes.len()` 的 `<` 改成 `<=` 活着
        // —— 两种写法都报错，只有错误信息能分清。
        let err = scan_err(&png, "缺 IEND 必须报错");
        assert!(err.contains("没有 IEND"), "{err}");
    }

    /// 块头（4 字节长度 + 4 字节类型）被砍一半，与「块头完整但数据不够」是两件事。
    ///
    /// 变异测试实测：`i + 8 > bytes.len()` 的 `>` 改成 `==` 活着——旧夹具里没有块头
    /// 不完整的 PNG，那条分支从未执行。
    #[test]
    fn a_png_chunk_header_cut_in_half_is_rejected() {
        let base = real_png();
        let mut cut = base.clone();
        cut.truncate(12); // 签名 + 半个块头
        let err = scan_err(&cut, "块头截断必须报错");
        assert!(err.contains("块头截断"), "{err}");

        let mut short = base.clone();
        short.truncate(16); // 块头刚好完整，块数据被砍
        let err = scan_err(&short, "块数据不全必须报错");
        assert!(err.contains("超出文件长度"), "{err}");
    }

    #[test]
    fn a_jpeg_without_sos_is_rejected() {
        let base = real_jpeg();
        let sos = base
            .windows(2)
            .position(|w| w == [0xFF, 0xDA])
            .expect("真 jpg 必有 SOS");
        let truncated = &base[..sos];
        assert!(
            scan(truncated).is_err(),
            "没有图像数据的 JPEG 不能当成干净图"
        );
    }

    /// marker 前的 `0xFF` 填充字节必须跳过，不能让扫描失败。
    ///
    /// 变异测试实测：没有这条时，填充循环整块没被测到——循环体只在有填充时才执行，
    /// 而旧夹具一个填充都没有。循环后来改写成了 `find`（手推的 `j += 1` 同时养出
    /// 等价变异和死循环变异两类噪音），但「带填充的图必须能扫」这条约束没变。
    #[test]
    fn marker_fill_bytes_are_skipped_and_kept() {
        let padded = jpeg_with_padding_and_segment(&real_jpeg(), 3, 0xE1, b"Exif\0\0MM\x00\x2a");
        let padded_scan = scan(&padded).expect("带填充字节的 JPEG 必须能扫");
        assert_eq!(padded_scan.markers, vec!["APP1/Exif"], "填充不该影响认段");

        // 填充字节属于被丢的那个段的一部分，跟着段一起走；所以带填充与不带填充
        // 剥离出来的字节必须逐字节相同——多一个少一个 `0xFF` 都说明认段错位了。
        let plain = jpeg_with_segment(&real_jpeg(), 0xE1, b"Exif\0\0MM\x00\x2a");
        let plain_scan = scan(&plain).expect("无填充的对照图必须能扫");
        assert_eq!(
            padded_scan.stripped, plain_scan.stripped,
            "填充字节不该改变剥离结果"
        );
        assert!(!has_metadata(&padded_scan.stripped));
        assert_eq!(
            decodes(&padded_scan.stripped, image::ImageFormat::Jpeg)
                .to_rgb8()
                .dimensions(),
            (4, 4)
        );
    }

    /// 填充一路顶到文件末尾：没有 marker 可认，报「marker 截断」而不是越界 panic。
    #[test]
    fn fill_bytes_running_to_the_end_are_rejected_as_truncated() {
        let err = scan_err(&[0xFF, 0xD8, 0xFF, 0xFF, 0xFF], "没有 marker 必须报错");
        assert!(err.contains("marker 截断"), "{err}");
    }

    /// 段流里出现不带长度字段的 marker（SOI / TEM / RSTn）时不能去读长度。
    ///
    /// 读了就是把后面两个字节当成长度——要么越界，要么把图从错误的位置切开。
    /// 变异测试实测：`||` 改成 `&&` 两个变异体都活着（旧夹具里没有这种 marker）。
    #[test]
    fn markers_without_a_length_field_are_passed_through() {
        for marker in [0xD8, 0x01, 0xD0, 0xD7] {
            let bytes = jpeg_with_bare_marker(&real_jpeg(), marker);
            let scan =
                scan(&bytes).unwrap_or_else(|e| panic!("marker {marker:#04X} 必须能扫：{e}"));
            assert!(
                scan.markers.is_empty(),
                "marker {marker:#04X} 不该被当成元数据：{:?}",
                scan.markers
            );
            assert_eq!(
                scan.stripped, bytes,
                "marker {marker:#04X} 必须原样保留，不该动任何字节"
            );
        }
    }

    /// 报错要说清坏在哪：「太短」和「段长度字段缺失」是两件事。
    ///
    /// 只断言 `is_err()` 时，变异测试把 `bytes.len() < 4` 改成 `== 4` 是活的：
    /// 4 字节输入的报错会从「段长度截断」变成「短于 4 字节」，操作者看到的
    /// 排查方向直接跑偏。
    #[test]
    fn a_truncated_jpeg_says_which_part_is_missing() {
        let short = scan_err(&[0xFF, 0xD8, 0xFF], "3 字节必须报错");
        assert!(short.contains("短于 4 字节"), "{short}");
        let no_length = scan_err(&[0xFF, 0xD8, 0xFF, 0xE0], "4 字节必须报错");
        assert!(no_length.contains("段长度截断"), "{no_length}");
    }

    /// 「长度字段本身被截断」和「长度字段完整但段超出文件」是两件事，报错要分清。
    ///
    /// 变异测试实测：`header_end + 2 > bytes.len()` 的 `>` 改成 `==` / `>=` 都活着
    /// —— 旧夹具里没有任何输入会让长度字段不完整，那条分支从未执行。
    #[test]
    fn a_truncated_length_field_is_told_apart_from_an_overlong_segment() {
        let cut = scan_err(&[0xFF, 0xD8, 0xFF, 0xE0, 0x00], "长度字段被截断必须报错");
        assert!(cut.contains("段长度截断"), "{cut}");
        let overlong = scan_err(&[0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x04], "段超出文件必须报错");
        assert!(overlong.contains("超出文件长度"), "{overlong}");
    }

    /// 段声明的长度恰好等于文件剩余长度：不是「超出文件长度」，而是「后面没有 marker」。
    ///
    /// 这是 `seg_end > bytes.len()` 的边界：`>=` 会把合法的临界值当越界，而两种
    /// 写法在这里返回的错完全不一样（一个说段头缺失，一个说段声明超出文件）。
    #[test]
    fn a_segment_that_ends_exactly_at_the_end_is_truncated_not_overlong() {
        // 长度字段声明 4 字节，段恰好占满剩下的 4 字节：段本身完整，缺的是下一个 marker。
        let err = scan_err(
            &[0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x04, 0x00, 0x00],
            "没有 SOS 必须报错",
        );
        assert!(err.contains("段头缺失"), "{err}");
    }

    /// 段长度字段的值必须 ≥ 2：它含自身那两个字节。2 是合法的空 payload，1 不合法。
    ///
    /// 变异测试实测：`len < 2` 改成 `len == 2` 活着——旧夹具里没有长度字段为 1 或
    /// 恰好为 2 的段，整条分支从未被分开测过。
    #[test]
    fn a_segment_length_must_include_its_own_two_bytes() {
        // len == 2：空 payload 的 APP0，后面跟 EOI 收尾——必须能扫。
        let ok =
            scan(&[0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x02, 0xFF, 0xD9]).expect("len == 2 的段合法");
        assert!(ok.markers.is_empty(), "{:?}", ok.markers);
        // len == 1：连自己的长度都包不住，必须报错，而不是拿它去切后面的字节。
        let err = scan_err(
            &[0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x01, 0xFF, 0xD9],
            "len == 1 必须报错",
        );
        assert!(err.contains("小于 2"), "{err}");
    }

    /// IEND 之后多余的东西原样留着：它是别人附加的，不归本模块管，但也不能丢。
    ///
    /// 变异测试实测：旧夹具里没有 IEND 之后还带字节的 PNG，这条分支从未执行。现在
    /// 判断写成 `i != bytes.len()`，`!=` 改 `==` 会让尾部字节直接消失。
    #[test]
    fn bytes_after_iend_are_kept_untouched() {
        let mut png = real_png();
        png.extend_from_slice(b"TRAILING-GARBAGE");
        let scan = scan(&png).expect("IEND 之后的多余字节不该让图读不懂");
        assert!(scan.markers.is_empty(), "{:?}", scan.markers);
        assert_eq!(scan.stripped, png, "IEND 之后的字节必须原样保留");
    }

    /// 三个文本块（`tEXt` / `zTXt` / `iTXt`）都要剥离：XMP 最常藏在后两个里。
    ///
    /// 变异测试实测：删掉 `zTXt` 那一行活着——旧测试只造了 eXIf 与 tEXt。
    #[test]
    fn every_text_chunk_kind_is_stripped() {
        for kind in [b"zTXt", b"iTXt"] {
            let with_chunk = png_with_chunk_after_ihdr(&real_png(), kind, b"Comment\0home");
            let scan = scan(&with_chunk).expect("必须能扫");
            let label = std::str::from_utf8(kind).expect("ASCII 块名");
            assert!(scan.markers.contains(&label), "{label}: {:?}", scan.markers);
            assert!(!has_metadata(&scan.stripped), "{label} 必须被剥离");
            assert_eq!(
                decodes(&scan.stripped, image::ImageFormat::Png)
                    .to_rgb8()
                    .dimensions(),
                (4, 4),
                "{label} 剥离后图必须还能解码"
            );
        }
    }

    /// 块长度超过 64 KB 时，长度字段的高位字节不再是 0——索引算错就藏不住了。
    ///
    /// 变异测试实测：`bytes[i + 1]` 写成 `bytes[i * 1]` 存活。旧夹具的块长度全都
    /// 小于 256，长度字段前两个字节都是 0，两个写法读出来的 `len` 一模一样，等价
    /// 变异就是这么长出来的。真实照片的 IDAT 动辄几十万字节，这条不是锦上添花。
    #[test]
    fn a_chunk_longer_than_64k_is_measured_by_its_real_length() {
        let base = real_png();
        let big = png_with_chunk_after_ihdr(&base, b"tEXt", &vec![b'x'; 70_000]);
        let scan = scan(&big).expect("带 70 KB 文本块的 PNG 必须能扫");
        assert_eq!(scan.markers, vec!["tEXt"]);
        assert_eq!(
            scan.stripped, base,
            "剥掉这个大块之后应该正好回到原图，一个字节都不差"
        );
    }

    /// 扫描必须在有限时间内返回。
    ///
    /// 死循环不会让测试「失败」，只会让它挂住——挂住会被变异测试记成 Timeout，
    /// 看起来像「测试没抓住」，其实是「测试没法失败」。上传前挂死比报错更难收拾，
    /// 所以这条属性值得单独守。现在 `scan_jpeg` 的循环以 `0..=bytes.len()` 为上限，
    /// 推进量算错也只会多转几圈然后报错；这条测试是那道上限的兜底。
    #[test]
    fn scanning_always_terminates() {
        let cases: Vec<Vec<u8>> = vec![
            vec![0xFF, 0xD8, 0xFF, 0xE0],
            vec![0xFF, 0xD8, 0xFF, 0xFF, 0xFF],
            real_jpeg(),
            jpeg_with_padding_and_segment(&real_jpeg(), 3, 0xE1, b"Exif\0\0"),
            jpeg_with_bare_marker(&real_jpeg(), 0x01),
        ];
        for bytes in cases {
            let (tx, rx) = std::sync::mpsc::channel();
            let owned = bytes.clone();
            std::thread::spawn(move || {
                let _ = tx.send(scan(&owned).is_ok());
            });
            assert!(
                rx.recv_timeout(std::time::Duration::from_secs(10)).is_ok(),
                "扫描 10 秒内没有返回（死循环）：{:X?}",
                bytes
            );
        }
    }
}
