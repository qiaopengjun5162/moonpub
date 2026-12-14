//! B 站 Web 接口的 wbi 签名。
//!
//! 自 2023-03 起 B 站给大部分查询接口加了 wbi 鉴权：请求 query 里必须带
//! `wts`（秒级时间戳）和 `w_rid`（签名）。缺或错会返回 `v_voucher`，而不是
//! 明确的错误码——这正是它难查的地方：调用方看到的是「成功但没有数据」。
//!
//! 签名算法是公开的（[bilibili-API-collect](https://github.com/pskdje/bilibili-API-collect)
//! 的逆向文档），本模块只做实现，不含任何绕过风控的逻辑。
//!
//! **风险提示**：wbi 属于 B 站非公开接口的调用约定，上游随时可能改。2026-01-28
//! 该文档项目曾收到 B 站委托律师函并停止维护——本模块的测试向量同样来自那份
//! 文档，如果哪天全部请求开始返回 `v_voucher`，先怀疑这里的常量表过期了。

use super::md5::md5_hex;

/// 重排映射表（64 项）。`img_key + sub_key` 按这张表取字符，截前 32 位得
/// `mixin_key`。表来自逆向文档，**改一个数字所有签名就全错**，所以它和
/// 测试向量必须一起改、一起红。
const MIXIN_KEY_ENC_TAB: [u8; 64] = [
    46, 47, 18, 2, 53, 8, 23, 32, 15, 50, 10, 31, 58, 3, 45, 35, 27, 43, 5, 49, 33, 9, 42, 19, 29,
    28, 14, 39, 12, 38, 41, 13, 37, 48, 7, 16, 24, 55, 40, 61, 26, 17, 0, 1, 60, 51, 30, 4, 22, 25,
    54, 21, 56, 59, 6, 63, 57, 62, 11, 36, 20, 34, 44, 52,
];

/// 每日更替的实时口令。
///
/// 从 `nav` 接口的 `wbi_img.img_url` / `sub_url` 截出——那两个字段长得像 BFS
/// 里的 png 路径，**其实是伪装过的 token，不能也不需要去访问**。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WbiKeys {
    pub(crate) img_key: String,
    pub(crate) sub_key: String,
}

impl WbiKeys {
    /// 从 `nav` 的两个 URL 里截出口令。
    ///
    /// 返回 `None` 表示 URL 形状不对（没有 `/`、没有文件名、或文件名为空）。
    /// 宁可让调用方重新拉 `nav`，也不要用一个截歪的 key 去签——那会产生一个
    /// 看起来合法、服务端算不出来的 `w_rid`，排查起来比直接失败难得多。
    pub(crate) fn from_nav_urls(img_url: &str, sub_url: &str) -> Option<Self> {
        Some(Self {
            img_key: key_from_url(img_url)?,
            sub_key: key_from_url(sub_url)?,
        })
    }

    /// `img_key + sub_key` 按 [`MIXIN_KEY_ENC_TAB`] 重排，取前 32 位。
    ///
    /// 口令必须是 ASCII：重排是按字节取位置，非 ASCII 会让「第 N 个字符」
    /// 和上游的字节下标对不上。key 长度不足 64 时同样拒绝——那说明 `nav`
    /// 返回的字段被截断了，签出来的 `w_rid` 必然错。
    pub(crate) fn mixin_key(&self) -> Option<String> {
        if !self.img_key.is_ascii() || !self.sub_key.is_ascii() {
            return None;
        }
        let raw = format!("{}{}", self.img_key, self.sub_key);
        if raw.len() < MIXIN_KEY_ENC_TAB.len() {
            return None;
        }
        let raw = raw.as_bytes();
        let mut out = String::with_capacity(32);
        for &index in &MIXIN_KEY_ENC_TAB {
            out.push(char::from(raw[index as usize]));
            if out.len() == 32 {
                break;
            }
        }
        Some(out)
    }
}

/// `https://i0.hdslb.com/bfs/wbi/<32hex>.png` → `<32hex>`。
fn key_from_url(url: &str) -> Option<String> {
    let name = url.rsplit('/').next()?;
    let stem = name.split('.').next()?;
    if stem.is_empty() {
        return None;
    }
    Some(stem.to_owned())
}

/// 签好名的完整 query：参数按 key 升序编码，末尾追加 `w_rid` 与 `wts`。
///
/// `wts` 由调用方传入而不是内部取 `SystemTime`：签名是纯函数才能用官方测试
/// 向量钉住，内部取时间就只能测「格式对不对」，测不了「算得对不对」。
///
/// 签名用的 query **含** `wts`（它参与 md5），发出去的 query 里 `wts` 则只出现
/// 一次——两者不是同一个串。把签名串直接当请求串用会带上两个 `wts`，那是
/// 上游文档明确没有的形状。
///
/// 返回 `None` 表示口令不可用（见 [`WbiKeys::mixin_key`]）。
pub(crate) fn signed_query(
    params: &[(String, String)],
    keys: &WbiKeys,
    wts: u64,
) -> Option<String> {
    let mixin_key = keys.mixin_key()?;

    let mut sorted: Vec<(String, String)> = params
        .iter()
        .map(|(key, value)| (key.clone(), strip_reserved(value)))
        .collect();
    sorted.sort_by(|left, right| left.0.cmp(&right.0));

    // 请求串：只含调用方给的参数，不含 wts。
    let mut query = encode_pairs(&sorted);

    // 签名串：同一批参数再加上 wts，一起参与 md5。
    let mut signing = sorted;
    signing.push(("wts".to_owned(), wts.to_string()));
    signing.sort_by(|left, right| left.0.cmp(&right.0));
    let signing_query = encode_pairs(&signing);

    let w_rid = md5_hex(format!("{signing_query}{mixin_key}").as_bytes());
    if !query.is_empty() {
        query.push('&');
    }
    query.push_str(&format!("w_rid={w_rid}&wts={wts}"));
    Some(query)
}

fn encode_pairs(pairs: &[(String, String)]) -> String {
    pairs
        .iter()
        .map(|(key, value)| format!("{}={}", encode_component(key), encode_component(value)))
        .collect::<Vec<_>>()
        .join("&")
}

/// 签名**前**从参数值里删掉 `!'()*`。
///
/// 上游 JS 实现先过滤再编码。漏掉这一步的结果很隐蔽：这些字符 encodeURIComponent
/// 本来就不编码，所以编码后的 query 看着完全正常，但服务端过滤后重算的
/// `w_rid` 和我们发出去的对不上。
fn strip_reserved(value: &str) -> String {
    value
        .chars()
        .filter(|c| !matches!(c, '!' | '\'' | '(' | ')' | '*'))
        .collect()
}

/// `encodeURIComponent` 语义：只保留 `A-Za-z0-9-_.~`，其余按 UTF-8 字节编成
/// **大写** `%XX`，空格是 `%20` 而不是 `+`。
///
/// 用大写和 `%20` 不是风格问题——服务端按大写重算签名，小写编码或 `+` 都会
/// 让 `w_rid` 对不上，而且报错只是 `v_voucher`。
pub(crate) fn encode_component(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for &byte in value.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(char::from(byte));
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{WbiKeys, encode_component, key_from_url, signed_query, strip_reserved};

    /// 逆向文档给的口令样例（来自 `nav` 的真实响应）。
    const IMG_URL: &str = "https://i0.hdslb.com/bfs/wbi/7cd084941338484aae1ad9425b84077c.png";
    const SUB_URL: &str = "https://i0.hdslb.com/bfs/wbi/4932caff0ff746eab6f01bf08b70ac45.png";

    fn sample_keys() -> WbiKeys {
        WbiKeys::from_nav_urls(IMG_URL, SUB_URL).expect("样例 URL 形状正确")
    }

    /// 重排表的唯一真值来源：文档里 `img_key` / `sub_key` → `mixin_key` 的换算。
    /// 表被改错一个下标，这条必红。
    #[test]
    fn mixin_key_matches_the_documented_derivation() {
        assert_eq!(
            sample_keys().mixin_key().as_deref(),
            Some("ea1db124af3c7062474693fa704f4ff8")
        );
    }

    /// 文档给的完整签名样例：`wts=1702204169` 时 `w_rid` 应为
    /// `8f6f2b5b3d485fe1886cec6a0be8c5d4`，最终 query 形如
    /// `bar=514&foo=114&zab=1919810&w_rid=…&wts=1702204169`。
    /// 这条同时钉住排序、`wts` 注入位置、md5 拼接顺序三件事。
    #[test]
    fn signature_matches_the_documented_vector() {
        let params = vec![
            ("foo".to_owned(), "114".to_owned()),
            ("bar".to_owned(), "514".to_owned()),
            ("zab".to_owned(), "1919810".to_owned()),
        ];

        let query = signed_query(&params, &sample_keys(), 1_702_204_169).expect("可签");

        assert_eq!(
            query,
            "bar=514&foo=114&zab=1919810\
             &w_rid=8f6f2b5b3d485fe1886cec6a0be8c5d4&wts=1702204169"
        );
    }

    /// 回归：`wts` 曾经被拼了两次——签名串已经含 `wts`，末尾又追加了一遍。
    /// 两个同名参数是上游文档里没有的形状，服务端取哪一个取决于解析实现。
    #[test]
    fn timestamp_appears_exactly_once() {
        let params = vec![("keyword".to_owned(), "rust".to_owned())];

        let query = signed_query(&params, &sample_keys(), 1_702_204_169).expect("可签");

        assert_eq!(
            query.matches("wts=").count(),
            1,
            "wts 必须只出现一次：{query}"
        );
        assert_eq!(query.matches("w_rid=").count(), 1, "{query}");
    }

    /// 空参数集也要能签（某些接口只靠 wbi 鉴权，不带业务参数）。
    #[test]
    fn empty_parameters_still_produce_a_valid_query() {
        let query = signed_query(&[], &sample_keys(), 1_702_204_169).expect("可签");

        assert!(
            query.starts_with("w_rid=") && query.ends_with("&wts=1702204169"),
            "{query}"
        );
        assert!(!query.starts_with('&'), "空参数时不能留下悬空的 &：{query}");
    }

    /// 文档明确写了编码结果：`bar=%E4%BA%94%E4%B8%80%E5%9B%9B&baz=1919810&foo=one%20one%20four`。
    /// 空格必须是 `%20`（不是 `+`）、十六进制必须大写——两者错一个 `w_rid` 就不匹配。
    #[test]
    fn query_encoding_follows_encode_uri_component() {
        let params = vec![
            ("foo".to_owned(), "one one four".to_owned()),
            ("bar".to_owned(), "五一四".to_owned()),
            ("baz".to_owned(), "1919810".to_owned()),
        ];

        let query = signed_query(&params, &sample_keys(), 1_702_204_169).expect("可签");

        assert!(
            query.starts_with(
                "bar=%E4%BA%94%E4%B8%80%E5%9B%9B&baz=1919810&foo=one%20one%20four&w_rid="
            ),
            "{query}"
        );
    }

    /// `!'()*` 必须在编码**前**从值里删掉。
    /// 这条值编码后不产生任何 `%XX`，所以单看 query 看不出区别——
    /// 只有断言「`w_rid` 随过滤而变」才能证明过滤真的参与了签名。
    #[test]
    fn reserved_characters_are_filtered_before_signing() {
        let plain = vec![("keyword".to_owned(), "rust".to_owned())];
        let noisy = vec![("keyword".to_owned(), "r!u(s)t*'".to_owned())];

        let plain_query = signed_query(&plain, &sample_keys(), 1_702_204_169).expect("可签");
        let noisy_query = signed_query(&noisy, &sample_keys(), 1_702_204_169).expect("可签");

        assert_eq!(
            plain_query, noisy_query,
            "过滤后的值应当与干净值产出完全相同的 query 与签名"
        );
    }

    #[test]
    fn strip_reserved_removes_exactly_the_five_characters() {
        assert_eq!(strip_reserved("a!b'c(d)e*f"), "abcdef");
        assert_eq!(strip_reserved("正常中文"), "正常中文");
        assert_eq!(strip_reserved(""), "");
    }

    #[test]
    fn encode_component_keeps_unreserved_and_uppercases_hex() {
        assert_eq!(encode_component("aZ09-_.~"), "aZ09-_.~");
        assert_eq!(encode_component(" "), "%20");
        assert_eq!(encode_component("/?&="), "%2F%3F%26%3D");
        assert_eq!(encode_component("五"), "%E4%BA%94");
    }

    /// 参数顺序不能影响签名：上游按键名排序，调用方传什么顺序都一样。
    #[test]
    fn signature_is_independent_of_parameter_order() {
        let forward = vec![
            ("a".to_owned(), "1".to_owned()),
            ("b".to_owned(), "2".to_owned()),
        ];
        let backward = vec![
            ("b".to_owned(), "2".to_owned()),
            ("a".to_owned(), "1".to_owned()),
        ];

        assert_eq!(
            signed_query(&forward, &sample_keys(), 1_702_204_169),
            signed_query(&backward, &sample_keys(), 1_702_204_169)
        );
    }

    /// `wts` 参与签名：同一个口令、同一批参数，换时间戳必须换签名。
    #[test]
    fn timestamp_participates_in_the_signature() {
        let params = vec![("keyword".to_owned(), "rust".to_owned())];

        let earlier = signed_query(&params, &sample_keys(), 1_702_204_169).expect("可签");
        let later = signed_query(&params, &sample_keys(), 1_702_204_170).expect("可签");

        assert_ne!(earlier, later);
    }

    #[test]
    fn key_from_url_extracts_the_stem() {
        assert_eq!(
            key_from_url(IMG_URL).as_deref(),
            Some("7cd084941338484aae1ad9425b84077c")
        );
        assert_eq!(key_from_url("https://x/y/abc.png").as_deref(), Some("abc"));
    }

    /// 截歪的 key 不能签：宁可让调用方重拉 `nav`。
    #[test]
    fn malformed_keys_refuse_to_sign() {
        for (img, sub) in [
            ("", SUB_URL),
            (IMG_URL, ""),
            ("https://i0.hdslb.com/bfs/wbi/.png", SUB_URL),
        ] {
            let keys = WbiKeys::from_nav_urls(img, sub);
            let unusable = match keys {
                None => true,
                Some(keys) => keys.mixin_key().is_none(),
            };
            assert!(unusable, "应当拒绝签名：img={img:?} sub={sub:?}");
        }
    }

    /// 长度不足 64 的口令必须拒绝——否则重排会越界或静默取到短串。
    #[test]
    fn short_keys_refuse_to_sign() {
        let keys = WbiKeys {
            img_key: "abc".to_owned(),
            sub_key: "def".to_owned(),
        };
        assert!(keys.mixin_key().is_none());
        assert!(signed_query(&[], &keys, 1).is_none());
    }

    /// 非 ASCII 口令必须拒绝：重排按字节取位，和上游的字符下标会对不上。
    #[test]
    fn non_ascii_keys_refuse_to_sign() {
        let keys = WbiKeys {
            img_key: "五".repeat(32),
            sub_key: "四".repeat(32),
        };
        assert!(keys.mixin_key().is_none());
    }

    /// 只要有**一个**口令不是 ASCII 就必须拒绝。
    ///
    /// 2026-12-13 变异测试实测 `if !img.is_ascii() || !sub.is_ascii()` 的 `||`
    /// 换成 `&&` 存活：既有测试两个口令都非 ASCII，换成 `&&` 之后照样拒绝，所以
    /// 「只有一个坏了」这一侧没测。这与同族那条「夹具默认取值放过一整族」是同一个
    /// 形状：两个字段都取最坏值时，任何一侧被放宽都看不出来。
    ///
    /// 长度故意凑满：非 ASCII 的 32 个汉字是 96 字节，加上 32 个 ASCII 共 128 ≥ 64，
    /// 所以拦住它们的**只可能是 ASCII 判据**，不是长度判据。
    #[test]
    fn one_non_ascii_key_is_enough_to_refuse() {
        for (img, sub) in [
            ("五".repeat(32), "a".repeat(32)),
            ("a".repeat(32), "四".repeat(32)),
        ] {
            let keys = WbiKeys {
                img_key: img.clone(),
                sub_key: sub.clone(),
            };
            assert!(keys.mixin_key().is_none(), "img={img:?} sub={sub:?}");
            assert!(
                signed_query(&[], &keys, 1).is_none(),
                "img={img:?} sub={sub:?}"
            );
        }
    }
}
