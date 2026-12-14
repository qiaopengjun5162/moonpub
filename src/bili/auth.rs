//! B 站登录态（Cookie）的解析与保管。
//!
//! # 凭据纪律
//!
//! Cookie 里的 `SESSDATA` 等价于账号密码。这里只做三件事：解析、传给请求、
//! **不把它写进任何输出**。因此 [`BiliAccount`] 手写 `Debug`——`#[derive(Debug)]`
//! 会让凭据跟着 `{:?}` 进日志、panic 消息和 CI 输出，这是最常见的泄露方式。
//!
//! 凭据有两个来源，优先级固定：环境变量 [`COOKIE_ENV`] > [`super::login`] 存下的
//! 登录态。两者都不进 `moonpub.toml`：和 `WECHAT_SECRET` 同一条纪律，配置文件会被
//! 提交、会被 `cat` 给人看。
//!
//! 环境变量排前面是为了「换个账号试一次」不必去删 session 文件；回落则是为了让
//! `moonpub bili login` 之后不用再手工导出任何东西——扫码登录的意义就在于不碰
//! DevTools。
//!
//! # 隔离
//!
//! 与微信 cookie 通道（`cdp.rs`）、小红书 profile（`xhs.rs`）完全独立，
//! 不共用存储、不共用浏览器。三者任何两个混用，都会让「换个平台登录把另一个
//! 顶掉」变成常态。

use crate::error::AppError;

/// 唯一凭据变量名。
pub(crate) const COOKIE_ENV: &str = "BILI_COOKIE";

/// 凭据实际来自哪里。
///
/// 写路径（`bili images --execute`）会把内容发到平台上，所以「用哪个账号发」
/// 必须是人能事先看见的事实，不能是解析顺序的副产物。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CredentialSource {
    /// 环境变量 `BILI_COOKIE`。
    Env,
    /// `moonpub bili login` 存下的登录态。
    Session,
}

impl CredentialSource {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Env => COOKIE_ENV,
            Self::Session => "saved session (~/.config/moonpub/bili-session.json)",
        }
    }
}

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

    /// 读取凭据：先 [`COOKIE_ENV`]，没有再回落到 [`super::login`] 存下的登录态。
    pub(crate) fn from_env() -> Result<Self, AppError> {
        Self::resolve().map(|(account, _)| account)
    }

    /// 同 [`Self::from_env`]，但连「凭据从哪来」一起给。
    ///
    /// `whoami` 要把它印出来：人得能确认「待会儿真发是用哪个账号发的」。
    pub(crate) fn resolve() -> Result<(Self, CredentialSource), AppError> {
        let env_raw = std::env::var(COOKIE_ENV).ok();
        pick(
            env_raw.as_deref(),
            super::login::saved_session_header().as_deref(),
        )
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

/// 凭据来源的选择。**纯函数**：两个来源都当参数传进来，所以测试不用碰进程环境
/// 也不用碰磁盘（改环境变量的测试在并行下本来就不可靠）。
///
/// 三条判据，缺一不可：
/// 1. 环境变量优先（要换账号试一次，不必去删 session 文件）；
/// 2. 环境变量没设或只是空白，才回落到已保存的登录态；
/// 3. **环境变量设了但解析不了时，绝不静默换用登录态**——写命令会把内容发到
///    平台上，悄悄换一个账号发出去比直接失败坏得多。要么修好那行，要么删掉它。
fn pick(
    env_raw: Option<&str>,
    session_header: Option<&str>,
) -> Result<(BiliAccount, CredentialSource), AppError> {
    let env_raw = env_raw.map(str::trim).filter(|raw| !raw.is_empty());
    match env_raw {
        Some(raw) => match BiliAccount::from_cookie(raw) {
            Ok(account) => Ok((account, CredentialSource::Env)),
            Err(reason) => match session_header {
                Some(_) => Err(broken_env_with_session(&reason)),
                None => Err(reason),
            },
        },
        None => {
            let header = session_header.ok_or(AppError::MissingEnvVar(COOKIE_ENV))?;
            Ok((BiliAccount::from_cookie(header)?, CredentialSource::Session))
        }
    }
}

fn broken_env_with_session(reason: &AppError) -> AppError {
    AppError::BiliApi {
        code: 0,
        message: format!(
            "{COOKIE_ENV} is set but unusable: {reason}\n  \
             a saved session exists, but moonpub will NOT switch to it on its own: \
             a write command would then post as an account you did not pick\n  \
             remove the {COOKIE_ENV} line from .env to use the saved session, \
             or run `moonpub bili login` and fix it there"
        ),
        voucher: false,
    }
}

fn missing(name: &str) -> AppError {
    AppError::BiliApi {
        code: 0,
        message: format!(
            "{COOKIE_ENV} is missing `{name}`\n  \
             easiest: run `moonpub bili login` and scan the QR code — it saves a usable cookie for you\n  \
             otherwise copy the whole Cookie header from a logged-in bilibili.com tab \
             (it must contain SESSDATA, bili_jct and DedeUserID)"
        ),
        voucher: false,
    }
}

#[cfg(test)]
mod tests {
    use super::{AppError, BiliAccount, COOKIE_ENV, CredentialSource, mask, parse_pairs, pick};

    const FULL: &str =
        "SESSDATA=abc123def456; bili_jct=csrf789token; DedeUserID=12345; buvid3=buvid-xyz";
    const SESSION: &str = "SESSDATA=sess; bili_jct=jct; DedeUserID=7";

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

    /// 环境变量优先：这是「换个账号试一次」不必去删 session 文件的前提。
    #[test]
    fn env_var_wins_over_the_saved_session() {
        let (account, source) = pick(Some(FULL), Some(SESSION)).expect("env 应优先");
        assert_eq!(source, CredentialSource::Env);
        assert!(account.redacted().contains("mid=12345"));
    }

    /// 没设、或者只设了空白，才回落到登录态（扫码登录的全部意义）。
    #[test]
    fn the_saved_session_is_used_when_the_env_var_is_absent_or_blank() {
        for env in [None, Some(""), Some("   ")] {
            let (account, source) = pick(env, Some(SESSION)).expect("应回落到 session");
            assert_eq!(source, CredentialSource::Session, "env={env:?}");
            assert!(account.redacted().contains("mid=7"), "env={env:?}");
        }
    }

    /// 最关键的一条：环境变量设了但坏了，即使有好的登录态也必须**失败**。
    /// 静默换账号会把内容以一个操作者没选的账号发到平台上。
    #[test]
    fn a_broken_env_var_never_silently_switches_accounts() {
        let err = pick(Some("buvid3=x; other=1"), Some(SESSION))
            .expect_err("坏的环境变量必须报错，不能悄悄换成 session");
        let message = err.to_string();
        assert!(message.contains("set but unusable"), "{message}");
        assert!(message.contains("will NOT switch"), "{message}");
        assert!(message.contains("moonpub bili login"), "{message}");
        // 原来的原因不能被吞掉：人得知道到底缺哪个字段。
        assert!(message.contains("SESSDATA"), "{message}");
    }

    /// 两边都没有时报「缺哪个变量」，而不是一个看不懂的解析错。
    #[test]
    fn no_credential_anywhere_names_the_env_var() {
        let err = pick(None, None).expect_err("两边都没有必须失败");
        assert!(
            matches!(err, AppError::MissingEnvVar(COOKIE_ENV)),
            "{err:?}"
        );
    }

    /// `whoami` 把 `label()` 印成 `source: …`，人靠那一行确认「待会儿真发是用哪个账号发的」。
    ///
    /// 2026-12-13 变异测试实测：`label()` 的两个「整个函数体换成常量返回」（`""` 与
    /// `"xyzzy"`）都存活——它的唯一调用方是 `cli.rs::run_whoami`，而那条路径要真实凭据，
    /// 单测跑不到。上面几条测试断言的是 `source == CredentialSource::Env` 这个**枚举值**，
    /// 没有任何一条断言它被渲染成什么；枚举对了、印给人看的字没了，同样是信息丢失。
    #[test]
    fn the_source_label_names_where_the_credential_came_from() {
        assert_eq!(CredentialSource::Env.label(), COOKIE_ENV);

        let session = CredentialSource::Session.label();
        assert!(session.contains("saved session"), "{session}");
        assert!(session.contains("bili-session.json"), "{session}");

        // 两个来源必须能被人分开看：都是空串、或都是同一句文案，操作者就无从确认
        // 「换个账号试一次」到底换没换成。
        assert_ne!(
            CredentialSource::Env.label(),
            CredentialSource::Session.label()
        );
    }
}
