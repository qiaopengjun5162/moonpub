//! 有界去混淆解码（EARS 20）：对疑似 hex/base64 的命令片段做有界逐层解码。
//!
//! 纯函数、零外部依赖；解码层数与单次输出长度都有上限，长度计算全部走 checked，
//! 超深度或坏数据返回 `Err`，由命令护栏按更严结果处理。

/// 最多允许成功解码的层数；解到明文前仍可继续解码即判 `TooDeep`。
pub const MAX_DECODE_DEPTH: usize = 3;
/// 单次解码允许的最大输出字节数（防不可信输入放大内存）。
pub const MAX_DECODE_BYTES: usize = 1 << 20;

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// 解码失败原因（fail-closed）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecodeError {
    /// 疑似编码嵌套超过 `MAX_DECODE_DEPTH`。
    TooDeep,
    /// 形似编码但无法解出合法 UTF-8 文本。
    Undecodable,
}

fn b64_val(c: u8) -> Option<u8> {
    B64.iter().position(|&b| b == c).map(|p| p as u8)
}

/// base64 解码输出长度（checked，不溢出）：输入长度须为 4 的倍数。
pub fn b64_output_len_checked(n: usize) -> Option<usize> {
    if !n.is_multiple_of(4) {
        return None;
    }
    n.checked_div(4)?.checked_mul(3)
}

/// hex 解码输出长度（checked，不溢出）：输入长度须为偶数。
pub fn hex_output_len_checked(n: usize) -> Option<usize> {
    if !n.is_multiple_of(2) {
        return None;
    }
    n.checked_div(2)
}

fn looks_hex(s: &str) -> bool {
    let len = s.len();
    len >= 8 && len.is_multiple_of(2) && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn looks_base64(s: &str) -> bool {
    let len = s.len();
    if len < 4 || !len.is_multiple_of(4) {
        return false;
    }
    if len < 8 && !s.contains('=') {
        return false;
    }
    let mut pad = 0usize;
    let mut seen_pad = false;
    for &b in s.as_bytes() {
        if b == b'=' {
            seen_pad = true;
            pad += 1;
        } else if seen_pad || b64_val(b).is_none() {
            return false;
        }
    }
    pad <= 2
}

/// 是否形似编码片段：纯 hex 偶数位（≥8），或合法 base64 且长度为 4 的倍数（≥8 或含 `=`）。
pub fn looks_encoded(s: &str) -> bool {
    looks_hex(s) || looks_base64(s)
}

fn decode_base64(s: &str) -> Option<String> {
    let bytes: Vec<u8> = s.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if bytes.len() < 4 || !bytes.len().is_multiple_of(4) {
        return None;
    }
    let out_len = b64_output_len_checked(bytes.len())?;
    if out_len > MAX_DECODE_BYTES {
        return None;
    }
    let mut pad = 0usize;
    let mut seen_pad = false;
    for (i, &b) in bytes.iter().enumerate() {
        if b == b'=' {
            if i < bytes.len() - 2 {
                return None;
            }
            seen_pad = true;
            pad += 1;
        } else if seen_pad || b64_val(b).is_none() {
            return None;
        }
    }
    if pad > 2 {
        return None;
    }
    let mut out = Vec::with_capacity(out_len);
    for chunk in bytes.chunks(4) {
        let mut vals = [0u8; 4];
        for (j, &b) in chunk.iter().enumerate() {
            vals[j] = if b == b'=' { 0 } else { b64_val(b)? };
        }
        let n = (u32::from(vals[0]) << 18)
            | (u32::from(vals[1]) << 12)
            | (u32::from(vals[2]) << 6)
            | u32::from(vals[3]);
        out.push((n >> 16) as u8);
        if chunk[2] != b'=' {
            out.push((n >> 8) as u8);
        }
        if chunk[3] != b'=' {
            out.push(n as u8);
        }
    }
    String::from_utf8(out).ok()
}

fn decode_hex(s: &str) -> Option<String> {
    let t = s.trim();
    if t.len() < 2 || !t.len().is_multiple_of(2) {
        return None;
    }
    let out_len = hex_output_len_checked(t.len())?;
    if out_len > MAX_DECODE_BYTES {
        return None;
    }
    let mut out = Vec::with_capacity(out_len);
    let bytes = t.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let hi = (bytes[i] as char).to_digit(16)?;
        let lo = (bytes[i + 1] as char).to_digit(16)?;
        out.push((hi * 16 + lo) as u8);
        i += 2;
    }
    String::from_utf8(out).ok()
}

fn decode_once(s: &str) -> Option<String> {
    if looks_hex(s) {
        decode_hex(s).or_else(|| decode_base64(s))
    } else if looks_base64(s) {
        decode_base64(s)
    } else {
        None
    }
}

/// 有界逐层解码：返回最终明文；疑似编码但坏数据返回 `Undecodable`，超深度返回 `TooDeep`。
pub fn deobfuscate_bounded(input: &str) -> Result<String, DecodeError> {
    let mut cur = input.trim().to_string();
    let mut depth = 0usize;
    while looks_encoded(&cur) {
        let next = decode_once(&cur).ok_or(DecodeError::Undecodable)?;
        if next == cur {
            return Ok(cur);
        }
        depth += 1;
        if depth > MAX_DECODE_DEPTH {
            return Err(DecodeError::TooDeep);
        }
        cur = next;
    }
    Ok(cur)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
    use super::*;

    fn b64_encode(s: &str) -> String {
        let b = s.as_bytes();
        let mut out = String::new();
        for chunk in b.chunks(3) {
            let mut buf = [0u8; 3];
            buf[..chunk.len()].copy_from_slice(chunk);
            let n = (u32::from(buf[0]) << 16) | (u32::from(buf[1]) << 8) | u32::from(buf[2]);
            out.push(B64[(n >> 18) as usize & 63] as char);
            out.push(B64[(n >> 12) as usize & 63] as char);
            out.push(if chunk.len() > 1 {
                B64[(n >> 6) as usize & 63] as char
            } else {
                '='
            });
            out.push(if chunk.len() > 2 {
                B64[n as usize & 63] as char
            } else {
                '='
            });
        }
        out
    }

    #[test]
    fn plaintext_passthrough() {
        assert_eq!(deobfuscate_bounded("hello world").unwrap(), "hello world");
        assert_eq!(deobfuscate_bounded("echo hi").unwrap(), "echo hi");
        assert_eq!(deobfuscate_bounded("rm -rf /").unwrap(), "rm -rf /");
    }

    #[test]
    fn base64_and_hex_single_layer() {
        assert_eq!(
            deobfuscate_bounded(&b64_encode("rm -rf /")).unwrap(),
            "rm -rf /"
        );
        assert_eq!(deobfuscate_bounded("68656c6c6f").unwrap(), "hello");
    }

    #[test]
    fn nested_within_depth_is_decoded() {
        let once = b64_encode("secret");
        let twice = b64_encode(&once);
        assert_eq!(deobfuscate_bounded(&twice).unwrap(), "secret");
    }

    #[test]
    fn too_deep_and_undecodable_are_errors() {
        let mut s = String::from("payload");
        for _ in 0..5 {
            s = b64_encode(&s);
        }
        assert_eq!(deobfuscate_bounded(&s), Err(DecodeError::TooDeep));
        assert_eq!(
            deobfuscate_bounded("////////"),
            Err(DecodeError::Undecodable)
        );
    }

    #[test]
    fn output_len_checks_never_overflow() {
        assert_eq!(b64_output_len_checked(4), Some(3));
        assert_eq!(b64_output_len_checked(5), None);
        assert_eq!(b64_output_len_checked(usize::MAX), None);
        assert!(b64_output_len_checked(usize::MAX - 3).is_some());
        assert_eq!(hex_output_len_checked(8), Some(4));
        assert_eq!(hex_output_len_checked(7), None);
        assert_eq!(hex_output_len_checked(usize::MAX), None);
        assert_eq!(
            hex_output_len_checked(usize::MAX - 1),
            Some((usize::MAX - 1) / 2)
        );
    }
}
