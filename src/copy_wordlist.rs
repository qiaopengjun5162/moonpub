//! 文案词表：跨平台统一的确定性替换，把「平台禁词」的改词从人工临场改写变成可回放的规则。
//!
//! 来源是实测而不是想象：2027-01-01 发布照片文章时，快手文案写「GPS」被
//! `forbidden_hits` 硬闸门拦下，人工把「GPS」改成「未标注地点」才过；小红书、
//! 抖音、B 站没有同类改写，于是同一套素材的文案在各平台开始分叉。词表把这次
//! 实测固化下来：**同源文案进各平台包之前先过这里**，分叉只发生在表里写明的
//! 替换上，`checks.json` 逐条留痕，不再靠人临时改词。
//!
//! 边界：
//! - 只做替换，不删内容、不改语序——替换表之外的字一个都不动；
//! - 替换发生在平台禁词门禁**之前**，门禁照旧跑（替换没命中时兜底）；
//! - 表是常量、写死在代码里：加一条就是一次真实踩坑，写测试钉住，不开放配置。

/// 替换表：`(from, to)`，大小写不敏感的子串替换（与 `forbidden_hits` 的匹配口径一致）。
///
/// 「GPS」→「未标注地点」取自 2027-01-01 快手硬闸门实测：原意是「未标注拍摄
/// 地点」，隐私含义不变，词面不再撞平台的隐私禁词。
pub(crate) const SUBSTITUTIONS: &[(&str, &str)] = &[("GPS", "未标注地点")];

/// 对文案应用词表。返回替换后的文案与逐条命中的说明（`from→to`），供
/// `checks.json` 留痕——看不见的改写等于没改。
pub fn apply(copy: &str) -> (String, Vec<String>) {
    let mut out = copy.to_owned();
    let mut applied = Vec::new();
    for (from, to) in SUBSTITUTIONS {
        let (next, count) = replace_ignore_ascii_case(&out, from, to);
        if count > 0 {
            out = next;
            applied.push(format!("{from}→{to}（{count} 处）"));
        }
    }
    (out, applied)
}

/// 大小写（仅 ASCII）不敏感的全量替换。逐字符推进、按 UTF-8 边界切片，
/// 中英混排不会切出半个汉字。
fn replace_ignore_ascii_case(hay: &str, needle: &str, replacement: &str) -> (String, usize) {
    if needle.is_empty() {
        return (hay.to_owned(), 0);
    }
    let h = hay.as_bytes();
    let n = needle.as_bytes();
    let mut out = String::with_capacity(hay.len());
    let mut i = 0;
    let mut count = 0;
    while i < h.len() {
        if i + n.len() <= h.len() && h[i..i + n.len()].eq_ignore_ascii_case(n) {
            out.push_str(replacement);
            i += n.len();
            count += 1;
        } else {
            let width = utf8_width(h[i]);
            out.push_str(&hay[i..i + width]);
            i += width;
        }
    }
    (out, count)
}

fn utf8_width(first: u8) -> usize {
    match first {
        0x00..=0x7F => 1,
        0xC0..=0xDF => 2,
        0xE0..=0xEF => 3,
        0xF0..=0xF7 => 4,
        // 非法首字节按 1 推进：宁可多比一次，不越界切片。
        _ => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gps_becomes_the_agreed_phrase_and_is_recorded() {
        let (out, applied) = apply("照片无 GPS 信息，只有树影。");
        assert_eq!(out, "照片无 未标注地点 信息，只有树影。");
        assert_eq!(applied, vec!["GPS→未标注地点（1 处）"]);
    }

    /// 门禁的匹配是大小写不敏感的，替换必须同口径：`gps` / `Gps` 一样改，
    /// 否则小写写法照样撞门禁，词表就成了摆设。
    #[test]
    fn matching_is_case_insensitive_like_the_gate() {
        let (out, applied) = apply("gps、Gps、GPS 各一次");
        assert_eq!(out, "未标注地点、未标注地点、未标注地点 各一次");
        assert_eq!(applied, vec!["GPS→未标注地点（3 处）"]);
    }

    #[test]
    fn untouched_copy_passes_through_byte_identical() {
        let text = "树树皆秋色，山山唯落晖。—— 王绩《野望》";
        let (out, applied) = apply(text);
        assert_eq!(out, text);
        assert!(applied.is_empty(), "{applied:?}");
    }

    /// 中英混排逐字符推进，替换不能把汉字切成半个。
    #[test]
    fn utf8_text_survives_replacement_intact() {
        let (out, _) = apply("坐标：未标注（GPS）；树影三张。");
        assert_eq!(out, "坐标：未标注（未标注地点）；树影三张。");
    }
}
