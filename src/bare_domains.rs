//! 裸域名检测：给各平台合规包的禁词表补上「没有协议头、也没有 `www.`」的站外链接。
//!
//! 背景（2026-12-23）：各平台包的 `FORBIDDEN` 只匹配 `http://` / `https://` / `www.`。
//! 2026-12-22 发布的文案里，配乐署名 `incompetech.com` 与项目仓库
//! `github.com/qiaopengjun5162/ferry` 都是裸域名，直接穿过了 `compliance.json`
//! （`overall_passed=true`），随后平台按站外导流提示违规。裸域名和带协议头的 URL
//! 在平台审核里是同一件事，缺的只是这一层确定性识别。
//!
//! 判据刻意收紧，避免把文件名与技术写法当成外链：
//! - 只扫 ASCII 字母、数字、`.`、`-`、`_` 组成的连续串；
//! - 至少两段标签，每段非空、长度不超过 63、不以 `-` 开头或结尾；
//! - 末段（顶级域）必须是纯字母且在 [`COMMON_TLDS`] 里。
//!   因此 `note.md`、`01.mp4`、`Node.js`、`v1.0`、`3.14`、`e.g.` 都不会误报。

/// 命中的统一标签。命中项会把域名本身拼进去，让人一眼看到是哪段文案出了问题。
pub const BARE_DOMAIN_HIT: &str = "站外域名";

/// 常见顶级域（小写）。只收真实会被注册/使用的常见后缀，不把 `.md` / `.js` /
/// `.mp4` 这类文件名扩展名算进来。
const COMMON_TLDS: &[&str] = &[
    "com", "cn", "net", "org", "io", "cc", "co", "me", "tv", "info", "biz", "xyz", "top", "vip",
    "site", "online", "shop", "store", "app", "dev", "ai", "gg", "ly", "us", "uk", "jp", "hk",
    "tw", "sg", "de", "fr", "ru", "in", "edu", "gov",
];

/// 文本里出现的裸域名（小写、去重、保持首次出现顺序）。
pub fn bare_domains(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for token in ascii_tokens(text) {
        let Some(domain) = valid_domain(token) else {
            continue;
        };
        let lower = domain.to_ascii_lowercase();
        if !out.contains(&lower) {
            out.push(lower);
        }
    }
    out
}

/// 给合规包用的命中项：`站外域名（github.com）`。多个域名各占一条。
pub fn bare_domain_hits(text: &str) -> Vec<String> {
    bare_domains(text)
        .into_iter()
        .map(|domain| format!("{BARE_DOMAIN_HIT}（{domain}）"))
        .collect()
}

/// 连续 ASCII 域名字符切片。非 ASCII 字节（中文标点等）天然把 token 切开。
fn ascii_tokens(text: &str) -> Vec<&str> {
    let bytes = text.as_bytes();
    let mut tokens = Vec::new();
    let mut start = None;
    for (i, b) in bytes.iter().enumerate() {
        if is_domain_byte(*b) {
            start.get_or_insert(i);
        } else if let Some(s) = start.take() {
            tokens.push(&text[s..i]);
        }
    }
    if let Some(s) = start {
        tokens.push(&text[s..]);
    }
    tokens
}

fn is_domain_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_')
}

fn valid_domain(token: &str) -> Option<&str> {
    let token = token.trim_matches(|c| c == '.' || c == '_');
    if token.is_empty() {
        return None;
    }
    let labels: Vec<&str> = token.split('.').collect();
    if labels.len() < 2 || !labels.iter().all(|label| valid_label(label)) {
        return None;
    }
    let tld = labels.last()?.to_ascii_lowercase();
    let tld_ok =
        tld.bytes().all(|b| b.is_ascii_alphabetic()) && COMMON_TLDS.contains(&tld.as_str());
    tld_ok.then_some(token)
}

fn valid_label(label: &str) -> bool {
    !label.is_empty()
        && label.len() <= 63
        && !label.starts_with('-')
        && !label.ends_with('-')
        && label
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catches_bare_domains_without_scheme_or_www() {
        assert_eq!(
            bare_domains("BGM：Bossa Antigua – Kevin MacLeod（incompetech.com），CC BY 3.0"),
            vec!["incompetech.com"]
        );
        assert_eq!(
            bare_domains("仓库在 github.com/qiaopengjun5162/ferry。"),
            vec!["github.com"]
        );
        assert_eq!(bare_domains("见 Example.COM."), vec!["example.com"]);
        assert_eq!(
            bare_domains("短链 t.me/demo 与 dwz.cn/abc"),
            vec!["t.me", "dwz.cn"]
        );
    }

    #[test]
    fn still_catches_domains_inside_full_urls() {
        assert_eq!(
            bare_domains("https://github.com/qiaopengjun5162/ferry/releases"),
            vec!["github.com"]
        );
        assert_eq!(bare_domains("www.example.com"), vec!["www.example.com"]);
    }

    #[test]
    fn ignores_file_names_versions_and_common_tech_tokens() {
        for text in [
            "文件名 note.md 与 01.mp4，还有 index.sources.json",
            "版本 v1.0 和 3.14，Node.js 与 Vue.js 都不是外链",
            "缩写 e.g. / i.e. 与编号 2026.12.22",
            "今天读完一本书，记录三点想法。",
            "坐标 39.9042,116.4074",
        ] {
            assert!(
                bare_domains(text).is_empty(),
                "{text} -> {:?}",
                bare_domains(text)
            );
        }
    }

    #[test]
    fn rejects_broken_labels() {
        assert!(bare_domains("-example.com").is_empty());
        assert!(bare_domains("example-.com").is_empty());
        assert!(bare_domains("a..com").is_empty());
        assert!(bare_domains(".com").is_empty());
    }

    #[test]
    fn deduplicates_in_first_seen_order() {
        assert_eq!(
            bare_domains("incompetech.com 与 INCOMPETECH.COM，再加 github.com"),
            vec!["incompetech.com", "github.com"]
        );
    }

    #[test]
    fn hit_items_carry_the_label_and_domain() {
        assert_eq!(
            bare_domain_hits("见 incompetech.com 与 github.com/x"),
            vec![
                "站外域名（incompetech.com）".to_owned(),
                "站外域名（github.com）".to_owned()
            ]
        );
        assert!(bare_domain_hits("没有域名").is_empty());
    }
}
