//! 手写 MD5（RFC 1321）。
//!
//! 只为 wbi 签名服务：B 站 Web 接口在 query 里要的 `w_rid` 算法固定是 MD5，
//! 没有可替代选项。仓库已有 `sha2` / `blake3`，但两者都不是 MD5；引 `md-5`
//! crate 要过 supply-chain 门禁，并给依赖树再加一个纯哈希 crate。
//!
//! 这里约 80 行、无 unsafe、有 RFC 官方测试向量守着——比多一个依赖便宜。
//! **不要**把它当通用哈希用：MD5 已被攻破，本模块存在的唯一理由是协议要求。

/// 每轮循环左移位数（RFC 1321 §3.4）。
const SHIFTS: [u32; 64] = [
    7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9,
    14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10, 15,
    21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
];

/// `floor(2^32 * |sin(i + 1)|)`（RFC 1321 §3.4），常量表照抄标准。
const K: [u32; 64] = [
    0xd76a_a478,
    0xe8c7_b756,
    0x2420_70db,
    0xc1bd_ceee,
    0xf57c_0faf,
    0x4787_c62a,
    0xa830_4613,
    0xfd46_9501,
    0x6980_98d8,
    0x8b44_f7af,
    0xffff_5bb1,
    0x895c_d7be,
    0x6b90_1122,
    0xfd98_7193,
    0xa679_438e,
    0x49b4_0821,
    0xf61e_2562,
    0xc040_b340,
    0x265e_5a51,
    0xe9b6_c7aa,
    0xd62f_105d,
    0x0244_1453,
    0xd8a1_e681,
    0xe7d3_fbc8,
    0x21e1_cde6,
    0xc337_07d6,
    0xf4d5_0d87,
    0x455a_14ed,
    0xa9e3_e905,
    0xfcef_a3f8,
    0x676f_02d9,
    0x8d2a_4c8a,
    0xfffa_3942,
    0x8771_f681,
    0x6d9d_6122,
    0xfde5_380c,
    0xa4be_ea44,
    0x4bde_cfa9,
    0xf6bb_4b60,
    0xbebf_bc70,
    0x289b_7ec6,
    0xeaa1_27fa,
    0xd4ef_3085,
    0x0488_1d05,
    0xd9d4_d039,
    0xe6db_99e5,
    0x1fa2_7cf8,
    0xc4ac_5665,
    0xf429_2244,
    0x432a_ff97,
    0xab94_23a7,
    0xfc93_a039,
    0x655b_59c3,
    0x8f0c_cc92,
    0xffef_f47d,
    0x8584_5dd1,
    0x6fa8_7e4f,
    0xfe2c_e6e0,
    0xa301_4314,
    0x4e08_11a1,
    0xf753_7e82,
    0xbd3a_f235,
    0x2ad7_d2bb,
    0xeb86_d391,
];

/// 16 字节摘要的小写十六进制（32 字符），wbi 的 `w_rid` 要的就是这个形态。
pub(crate) fn md5_hex(input: &[u8]) -> String {
    let digest = md5(input);
    let mut out = String::with_capacity(32);
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

fn md5(input: &[u8]) -> [u8; 16] {
    let mut state: [u32; 4] = [0x6745_2301, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476];

    // 填充到「长度 ≡ 56 (mod 64)」，再补 8 字节小端比特长度。
    // 用 wrapping_mul 而不是 `* 8`：单条消息超过 2^61 字节时不会 panic。
    let bit_len = (input.len() as u64).wrapping_mul(8);
    let mut message = Vec::with_capacity(input.len() + 72);
    message.extend_from_slice(input);
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&bit_len.to_le_bytes());

    for chunk in message.as_chunks::<64>().0 {
        let mut m = [0_u32; 16];
        for (i, word) in chunk.as_chunks::<4>().0.iter().enumerate() {
            m[i] = u32::from_le_bytes(*word);
        }

        let (mut a, mut b, mut c, mut d) = (state[0], state[1], state[2], state[3]);
        for i in 0..64 {
            let (f, g) = match i / 16 {
                0 => ((b & c) | (!b & d), i),
                1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let previous_d = d;
            d = c;
            c = b;
            let sum = a.wrapping_add(f).wrapping_add(K[i]).wrapping_add(m[g]);
            b = b.wrapping_add(sum.rotate_left(SHIFTS[i]));
            a = previous_d;
        }

        state[0] = state[0].wrapping_add(a);
        state[1] = state[1].wrapping_add(b);
        state[2] = state[2].wrapping_add(c);
        state[3] = state[3].wrapping_add(d);
    }

    let mut out = [0_u8; 16];
    for (i, word) in state.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::md5_hex;

    /// RFC 1321 §A.5 的官方测试向量。
    /// 手写哈希最怕「看起来对」——没有向量就是自证，这几条是唯一的真值来源。
    #[test]
    fn rfc1321_test_suites_match() {
        let cases = [
            ("", "d41d8cd98f00b204e9800998ecf8427e"),
            ("a", "0cc175b9c0f1b6a831c399e269772661"),
            ("abc", "900150983cd24fb0d6963f7d28e17f72"),
            ("message digest", "f96b697d7cb7938d525a2f31aaf161d0"),
            (
                "abcdefghijklmnopqrstuvwxyz",
                "c3fcd3d76192e4007dfb496cca67e13b",
            ),
            (
                "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789",
                "d174ab98d277d9f5a5611c2c9f419d9f",
            ),
            (
                "12345678901234567890123456789012345678901234567890123456789012345678901234567890",
                "57edf4a22be3c955ac49da2e2107b67a",
            ),
        ];
        for (input, expected) in cases {
            assert_eq!(md5_hex(input.as_bytes()), expected, "input: {input:?}");
        }
    }

    /// 填充分支：长度刚好落在 55 / 56 / 63 / 64 / 65 / 119 / 120 字节这几个边界上时，
    /// 「补一个 0x80 之后还要补多少个 0」最容易写错。逐个钉住**摘要值**，不是只看格式。
    ///
    /// 期望值来自两个独立实现（macOS `md5 -q` 与 `openssl md5`，2026-12-13 逐条互相比对一致），
    /// 不是从本模块算出来再抄回去的。
    ///
    /// 原先这条只断言「32 个十六进制字符」，于是我注入一个只影响长度 ≡ 55 (mod 64) 的
    /// 填充错误（恰好已经 ≡ 56 时多补一个 0），**4 条测试全绿**——因为 RFC 向量里的输入长度
    /// 是 0 / 1 / 3 / 14 / 26 / 62 / 80，没有一个 ≡ 55 (mod 64)，而 55 与 119 正好是这条要守的。
    #[test]
    fn padding_boundaries_do_not_shift_the_digest() {
        for (len, expected) in [
            (55_usize, "04364420e25c512fd958a70738aa8f72"),
            (56, "668a72d5ba17f08e62dabcafad6db14b"),
            (63, "7dc2ca208106a2f703567bdff99d8981"),
            (64, "c1bb4f81d892b2d57947682aeb252456"),
            (65, "1bc932052302d074bdec39795fe00cf6"),
            (119, "ab347a5f68c8a443cfcddc633f12c24f"),
            (120, "fb98667f98096de92620b64f46e1c5b5"),
        ] {
            let input = vec![b'x'; len];
            assert_eq!(md5_hex(&input), expected, "len {len}");
        }
    }

    /// 不同长度必须给出不同摘要——上面那条边界测试只验了「格式对」，
    /// 这条验「填充没有把内容吞掉」。
    #[test]
    fn distinct_lengths_give_distinct_digests() {
        let a = md5_hex(&[b'x'; 55]);
        let b = md5_hex(&[b'x'; 56]);
        let c = md5_hex(&[b'x'; 64]);
        assert_ne!(a, b);
        assert_ne!(b, c);
        assert_ne!(a, c);
    }

    /// 多字节 UTF-8 按字节进摘要，不是按字符。
    ///
    /// 期望值同样来自 `md5 -q` 与 `openssl md5` 两个独立实现（均为
    /// `6662beb70caf55e76156f338703c1f1d`）。原先只断言长度为 32 与「不等于 514」，
    /// 摘要算错也照样绿。
    #[test]
    fn utf8_input_is_hashed_bytewise() {
        let digest = md5_hex("五一四".as_bytes());
        assert_eq!(digest, "6662beb70caf55e76156f338703c1f1d");
        assert_ne!(digest, md5_hex("514".as_bytes()));
    }
}
