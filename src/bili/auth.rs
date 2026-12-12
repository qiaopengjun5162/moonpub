//! B 站登录态（Cookie）的解析与保管。
//!
//! # 凭据纪律
//!
//! Cookie 里的 `SESSDATA` 等价于账号密码。这里只做三件事：解析、传给请求、
//! **不把它写进任何输出**。因此 [`BiliAccount`] 手写 `Debug`——`#[derive(Debug)]`
//! 会让凭据跟着 `{:?}` 进日志、panic 消息和 CI 输出，这是最常见的泄露方式。
//!
//! 凭据来源只有环境变量 [`COOKIE_ENV`]，不进 `moonpub.toml`：和 `WECHAT_SECRET`
//! 同一条纪律，配置文件会被提交、会被 `cat` 给人看。
//!
//! # 隔离
//!
//! 与微信 cookie 通道（`cdp.rs`）、小红书 profile（`xhs.rs`）完全独立，
//! 不共用存储、不共用浏览器。三者任何两个混用，都会让「换个平台登录把另一个
//! 顶掉」变成常态。

use crate::error::AppError;

/// 唯一凭据来源。
pub(crate) const COOKIE_ENV: &str = "BILI_COOKIE";

/// 登录态 Cookie。字段私有，只暴露脱敏后的访问器。
pub(crate) struct BiliAccount {
    sessdata: String,
    bili_jct: String,
    dede_user_id: String,
    buvid3: Option<String>,
}

impl BiliAccount {
    /// 从浏览器复制出来的整条 Cookie 头解析。
    ///
    /// 缺 `SESSDATA` 或 `bili_jct` 直接失败：前者没登录态，后者没 CSRF，
    /// 少任何一个后续请求都会以一个和原因无关的错误码收场（-101 或 -403），
    /// 不如在这里说清楚缺什么。
    pub(crate) fn from_cookie(raw: &str) -> Result<Self, AppError> {
        let pairs = parse_pairs(raw);
        let get = |name: &str| -> Option<String> {
            pairs
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.clone())
                .filter(|value| !value.is_empty())
        };

        let sessdata = get("SESSDATA").ok_or_else(|| missing("SESSDATA"))?;
        let bili_jct = get("bili_jct").ok_or_else(|| missing("bili_jct"))?;
        let dede_user_id = get("DedeUserID").ok_or_else(|| missing("DedeUserID"))?;

        Ok(Self {
            sessdata,
            bili_jct,
            dede_user_id,
            buvid3: get("buvid3"),
        })
    }

    /// 从环境变量读取。
    pub(crate) fn from_env() -> Result<Self, AppError> {
        let raw = std::env::var(COOKIE_ENV)
            .ok()
            .filter(|value| !value.trim().is_empty())
            .ok_or(AppError::MissingEnvVar(COOKIE_ENV))?;
        Self::from_cookie(&raw)
    }

    /// 写操作要的 CSRF token（B 站叫 `csrf`，值取自 `bili_jct`）。
    pub(crate) fn csrf(&self) -> &str {
        &self.bili_jct
    }

    /// 拼回 Cookie 请求头。
    pub(crate) fn cookie_header(&self) -> String {
        let mut out = format!(
            "SESSDATA={}; bili_jct={}; DedeUserID={}",
            self.sessdata, self.bili_jct, self.dede_user_id
        );
        if let Some(buvid3) = &self.buvid3 {
            out.push_str(&format!("; buvid3={buvid3}"));
        }
        out
    }

    /// 脱敏摘要，用于任何需要「证明有凭据」又不能泄露的输出。
    pub(crate) fn redacted(&self) -> String {
        format!(
            "mid={} sessdata={} bili_jct={} buvid3={}",
            self.dede_user_id,
            mask(&self.sessdata),
            mask(&self.bili_jct),
            self.buvid3.as_deref().map_or("absent".to_owned(), mask),
        )
    }
}

/// 手写脱敏 `Debug`。**不要**换成 derive——那会把凭据写进日志和 panic 消息。
impl std::fmt::Debug for BiliAccount {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BiliAccount")
            .field("mid", &self.dede_user_id)
            .field("sessdata", &mask(&self.sessdata))
            .field("bili_jct", &mask(&self.bili_jct))
            .field("buvid3", &self.buvid3.as_deref().map(mask))
            .finish()
    }
}

/// 只保留首尾各 2 字符，中间固定 6 个 `*`——长度本身也不暴露。
fn mask(value: &str) -> String {
    let chars: Vec<char> = value.chars().collect();
    if chars.len() <= 4 {
        return "******".to_owned();
    }
    let head: String = chars[..2].iter().collect();
    let tail: String = chars[chars.len() - 2..].iter().collect();
    format!("{head}******{tail}")
}

/// `a=1; b=2` → `[("a","1"), ("b","2")]`。容忍 `=` 出现在值里（base64 常见）。
fn parse_pairs(raw: &str) -> Vec<(String, String)> {
    raw.split(';')
        .filter_map(|part| {
            let part = part.trim();
            if part.is_empty() {
                return None;
            }
            let (key, value) = part.split_once('=')?;
            Some((key.trim().to_owned(), value.trim().to_owned()))
        })
        .collect()
}

fn missing(name: &str) -> AppError {
    AppError::BiliApi {
        code: 0,
        message: format!(
            "{COOKIE_ENV} is missing `{name}`\n  \
             copy the whole Cookie header from a logged-in bilibili.com tab \
             (it must contain SESSDATA, bili_jct and DedeUserID)"
        ),
        voucher: false,
    }
}

#[cfg(test)]
mod tests {
    use super::{BiliAccount, mask, parse_pairs};

    const FULL: &str =
        "SESSDATA=abc123def456; bili_jct=csrf789token; DedeUserID=12345; buvid3=buvid-xyz";

    #[test]
    fn parses_a_full_cookie_header() {
        let account = BiliAccount::from_cookie(FULL).expect("应能解析");

        assert_eq!(account.csrf(), "csrf789token");
        assert!(account.redacted().contains("mid=12345"));
        assert!(account.cookie_header().contains("buvid3=buvid-xyz"));
    }

    /// `buvid3` 是风控参数而非登录凭据，缺了不该拦住解析——
    /// 拦住的话用户得回浏览器重新找一遍，而它本来就可以由服务端下发。
    #[test]
    fn buvid3_is_optional() {
        let account = BiliAccount::from_cookie("SESSDATA=a; bili_jct=b; DedeUserID=12345")
            .expect("缺 buvid3 不应失败");

        assert!(account.redacted().contains("mid=12345"));
        assert!(!account.cookie_header().contains("buvid3"));
    }

    /// 缺必需字段必须在这里失败，而不是变成一个和原因无关的 -101 / -403。
    #[test]
    fn missing_required_fields_fail_with_the_field_name() {
        for (cookie, expected) in [
            ("bili_jct=b; DedeUserID=1", "SESSDATA"),
            ("SESSDATA=a; DedeUserID=1", "bili_jct"),
            ("SESSDATA=a; bili_jct=b", "DedeUserID"),
        ] {
            let err = BiliAccount::from_cookie(cookie).expect_err("必须失败");
            let message = err.to_string();
            assert!(message.contains(expected), "{message}");
        }
    }

    /// 空值等于没给：浏览器里被清掉的 cookie 会留一个空壳。
    #[test]
    fn empty_values_count_as_missing() {
        assert!(BiliAccount::from_cookie("SESSDATA=; bili_jct=b; DedeUserID=1").is_err());
    }

    /// Cookie 名大小写不敏感：不同浏览器、不同复制方式大小写会不一致。
    #[test]
    fn cookie_names_are_case_insensitive() {
        let account = BiliAccount::from_cookie("sessdata=a; BILI_JCT=b; dedeuserid=1")
            .expect("大小写不同也应能解析");
        assert!(account.redacted().contains("mid=1 "));
    }

    /// 值里含 `=`（base64 / URL 编码常见）不能被截断。
    #[test]
    fn value_may_contain_equals_signs() {
        let pairs = parse_pairs("SESSDATA=abc==def; x=1");
        assert_eq!(pairs[0].1, "abc==def");
    }

    /// 整条 Cookie 头被复制进来时常常带换行和多余空格。
    #[test]
    fn tolerates_whitespace_and_empty_segments() {
        let account = BiliAccount::from_cookie("  SESSDATA=a ;\n bili_jct=b ;; DedeUserID=1  ")
            .expect("应能解析");
        assert_eq!(account.csrf(), "b");
    }

    /// 最关键的一条：凭据不能出现在 `{:?}` 里。
    /// derive(Debug) 会让 SESSDATA 跟着 panic 消息和日志一起出去。
    #[test]
    fn debug_output_never_contains_the_secret() {
        let account = BiliAccount::from_cookie(FULL).expect("应能解析");

        let debug = format!("{account:?}");
        let redacted = account.redacted();

        for secret in ["abc123def456", "csrf789token"] {
            assert!(!debug.contains(secret), "Debug 泄露了凭据：{debug}");
            assert!(
                !redacted.contains(secret),
                "redacted 泄露了凭据：{redacted}"
            );
        }
        assert!(debug.contains("12345"), "mid 不是秘密，应当可见：{debug}");
    }

    /// `cookie_header` 是唯一会带上真值的地方，它只能给 HTTP 请求用。
    #[test]
    fn cookie_header_carries_the_real_values() {
        let account = BiliAccount::from_cookie(FULL).expect("应能解析");
        let header = account.cookie_header();
        assert!(header.contains("SESSDATA=abc123def456"));
        assert!(header.contains("bili_jct=csrf789token"));
    }

    #[test]
    fn mask_hides_length_and_middle() {
        assert_eq!(mask("abcdefgh"), "ab******gh");
        assert_eq!(mask("abc"), "******");
        assert_eq!(mask(""), "******");
        assert!(!mask("abcdefgh").contains("cdef"));
    }

    /// 短凭据掩码后不能靠长度反推原值。
    #[test]
    fn short_secrets_are_fully_masked() {
        assert_eq!(mask("ab"), "******");
        assert_eq!(mask("abcd"), "******");
    }

    #[test]
    fn parse_pairs_skips_segments_without_equals() {
        let pairs = parse_pairs("a=1; garbage; b=2");
        assert_eq!(pairs.len(), 2);
        assert_eq!(pairs[1].0, "b");
    }
}
