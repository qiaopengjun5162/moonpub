//! B 站登录态的获取与持久化。
//!
//! # 为什么有这个模块
//!
//! [`super::auth`] 原本只认 `BILI_COOKIE` 环境变量——也就是要求操作者自己去浏览器
//! DevTools 里抠一条 Cookie 头出来。微信（`moonpub login`）和小红书（独立 profile）
//! 都是扫码登录，B 站不该是例外：手工复制既容易漏字段，也容易把凭据留在终端历史里。
//!
//! 这里用 CDP 拉起一个**独立**的 Chrome profile（[`bili_dir`]），让操作者扫码登录，
//! 然后从浏览器读出 cookie 存到 [`bili_session_file`]，之后 `bili images --execute`
//! 之类自己读它（见 [`saved_session_header`]）。
//!
//! # 隔离：故意不走 `crate::cdp`
//!
//! `tests/module_boundaries.rs` 明确禁止 `bili` 依赖 `cdp`——那是微信的浏览器通道，
//! 两条链路互不相认。所以 runtime、launch、等待都在这里自己写一遍：代价是重复一段，
//! 收益是 B 站的登录态不会和微信的 profile / session 混在一起。
//!
//! # 判据只有一份
//!
//! 「登录成功了吗」只看一件事：cookie 能不能拼出 `SESSDATA` + `bili_jct` +
//! `DedeUserID`（[`header_from_pairs`]）。**不看 URL、不看页面文案**——那些会变，
//! 而且变了之后失败方式很隐蔽（以为登录了，其实没有）。
//!
//! 判据是不依赖 `Cookie` 类型的纯函数，[`cookie_header_from_cookies`] 只是它的
//! 适配层：测试因此不用去构造 CDP 那个字段一大把、还带 camelCase 改名的结构体。

use std::path::PathBuf;
use std::time::{Duration, Instant};

use chromiumoxide::browser::{Browser, BrowserConfig};
use chromiumoxide::cdp::browser_protocol::network::Cookie;
use futures::StreamExt;

/// 登录入口。首页就够：未登录时导航栏就是登录入口，扫码后 cookie 落在 `.bilibili.com`。
const LOGIN_URL: &str = "https://www.bilibili.com/";

/// 等人扫码的默认时长。
///
/// 留环境变量而不是把默认值调大：没人扫码的脚本仍然只耗两分钟，人手操作时可以拉长。
fn login_wait_secs() -> u64 {
    std::env::var("MOONPUB_BILI_LOGIN_TIMEOUT_SECS")
        .ok()
        .and_then(|value| value.trim().parse::<u64>().ok())
        .filter(|secs| *secs > 0)
        .unwrap_or(120)
}

/// B 站专用 Chrome profile。与微信的 `chrome-profile`、小红书的 `xhs-chrome-profile`
/// 都不共用——共用一个 profile 意味着「换个平台登录把另一个顶掉」变成常态。
pub(crate) fn bili_dir() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_default();
    let dir = PathBuf::from(format!("{home}/.config/moonpub/bili-chrome-profile"));
    std::fs::create_dir_all(&dir).ok();
    dir
}

/// B 站登录态落盘位置。
pub(crate) fn bili_session_file() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_default();
    let dir = PathBuf::from(format!("{home}/.config/moonpub"));
    std::fs::create_dir_all(&dir).ok();
    dir.join("bili-session.json")
}

/// 这个域是不是 B 站的。纯函数，判据只有这一处。
///
/// 必须按**域边界**匹配而不是 `contains`：CDP 给的 cookie 域形如 `.bilibili.com`
/// / `www.bilibili.com`，而 `bilibili.com.evil.example` 里也含有那串字符——用
/// `contains` 会把攻击者域下的 cookie 当成登录态存下来。
pub(crate) fn is_bili_domain(domain: &str) -> bool {
    let domain = domain.trim_matches('.').to_ascii_lowercase();
    domain == "bilibili.com" || domain.ends_with(".bilibili.com")
}

/// 这条 cookie 是不是 B 站的。
fn is_bili_cookie(cookie: &Cookie) -> bool {
    is_bili_domain(&cookie.domain)
}

/// 判据本体：从 `(name, value)` 对里拼出 [`super::auth::BiliAccount`] 要的那条 Cookie 头。
///
/// 三个必需字段缺任何一个就返回 `None`——`SESSDATA` 是登录态、`bili_jct` 是 CSRF、
/// `DedeUserID` 是账号标识，少任何一个后续请求都会以一个和原因无关的错误码收场。
/// 名字大小写不敏感（不同浏览器大小写不一致，和 `auth::parse_pairs` 同一条）。
/// 空值不算数：cookie 存在但值为空，等于没有。
fn header_from_pairs<'a, I>(pairs: I) -> Option<String>
where
    I: Iterator<Item = (&'a str, &'a str)>,
{
    let mut sessdata = None;
    let mut bili_jct = None;
    let mut dede_user_id = None;
    let mut buvid3 = None;
    for (name, value) in pairs {
        if value.is_empty() {
            continue;
        }
        if name.eq_ignore_ascii_case("SESSDATA") {
            sessdata = Some(value);
        } else if name.eq_ignore_ascii_case("bili_jct") {
            bili_jct = Some(value);
        } else if name.eq_ignore_ascii_case("DedeUserID") {
            dede_user_id = Some(value);
        } else if name.eq_ignore_ascii_case("buvid3") {
            buvid3 = Some(value);
        }
    }

    let mut out = format!(
        "SESSDATA={}; bili_jct={}; DedeUserID={}",
        sessdata?, bili_jct?, dede_user_id?
    );
    // buvid3 是风控参数、不是登录凭据：有就带上，没有不该拦住登录。
    if let Some(buvid3) = buvid3 {
        out.push_str(&format!("; buvid3={buvid3}"));
    }
    Some(out)
}

/// 浏览器 cookie → Cookie 头。[`header_from_pairs`] 的适配层。
pub(crate) fn cookie_header_from_cookies(cookies: &[Cookie]) -> Option<String> {
    header_from_pairs(
        cookies
            .iter()
            .filter(|cookie| is_bili_cookie(cookie))
            .map(|cookie| (cookie.name.as_str(), cookie.value.as_str())),
    )
}

/// session.json 的内容 → Cookie 头。读不懂、字段不全都算没有。
fn session_header_from_json(json: &str) -> Option<String> {
    let cookies: Vec<Cookie> = serde_json::from_str(json).ok()?;
    cookie_header_from_cookies(&cookies)
}

/// 已保存的登录态；没有、读不懂、字段不全都算没有。
///
/// [`super::auth::BiliAccount::from_env`] 在 `BILI_COOKIE` 缺席时回落到这里。
pub(crate) fn saved_session_header() -> Option<String> {
    session_header_from_json(&std::fs::read_to_string(bili_session_file()).ok()?)
}

/// 落盘并把权限收到 0600。
///
/// session 文件里是整条登录态，落到默认的 0644 等于把账号凭据交给同机的其它用户。
/// `set_permissions` 失败也算失败——写进去了却没收紧权限，比不写更糟。
fn write_private(path: &std::path::Path, json: &str) -> Result<(), String> {
    std::fs::write(path, json).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
            .map_err(|e| format!("cannot chmod 600 {}: {e}", path.display()))?;
    }
    Ok(())
}

/// 拉起浏览器让操作者扫码登录，把 cookie 存下来。
///
/// 登录成功与否只由 [`cookie_header_from_cookies`] 判定：拿到能用的 Cookie 头才算成功。
pub(crate) fn login() -> Result<String, String> {
    let runtime =
        tokio::runtime::Runtime::new().map_err(|e| format!("cannot start tokio runtime: {e}"))?;
    runtime.block_on(login_async())
}

async fn login_async() -> Result<String, String> {
    // `with_head` 是必须的：扫码登录要人看着屏幕。headless 下这个命令没有意义。
    let config = BrowserConfig::builder()
        .no_sandbox()
        .user_data_dir(bili_dir())
        .with_head()
        .arg("--start-maximized")
        .build()
        .map_err(|e| format!("browser config: {e}"))?;
    let (browser, mut handler) = Browser::launch(config)
        .await
        .map_err(|e| format!("launch: {e}"))?;
    // handler 不驱动的话 CDP 消息会堵住；失败就退出循环，不 panic。
    tokio::task::spawn(async move {
        while let Some(event) = handler.next().await {
            if event.is_err() {
                break;
            }
        }
    });

    browser
        .new_page(LOGIN_URL)
        .await
        .map_err(|e| format!("open {LOGIN_URL}: {e}"))?;

    let secs = login_wait_secs();
    println!("▶ 请在打开的浏览器里扫码登录 B 站（最多等 {secs} 秒）…");
    let deadline = Instant::now() + Duration::from_secs(secs);
    loop {
        if let Ok(cookies) = browser.get_cookies().await
            && cookie_header_from_cookies(&cookies).is_some()
        {
            let bili: Vec<&Cookie> = cookies.iter().filter(|c| is_bili_cookie(c)).collect();
            let json = serde_json::to_string_pretty(&bili)
                .map_err(|e| format!("cannot serialize cookies: {e}"))?;
            let path = bili_session_file();
            write_private(&path, &json)?;
            // mid 不是秘密（`auth::redacted` 也原样输出它），报出来是为了让操作者
            // 确认「登进去的是我以为的那个账号」，而不是登错了还往下发。
            let mid = bili
                .iter()
                .find(|c| c.name.eq_ignore_ascii_case("DedeUserID"))
                .map(|c| c.value.as_str())
                .unwrap_or("(unknown)");
            return Ok(format!(
                "logged in as mid={mid}; saved {} B 站 cookies to {}",
                bili.len(),
                path.display()
            ));
        }
        if Instant::now() >= deadline {
            return Err(format!(
                "login timeout: no usable B 站 cookie within {secs}s \
                 (set MOONPUB_BILI_LOGIN_TIMEOUT_SECS to wait longer)"
            ));
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::{header_from_pairs, is_bili_domain};

    fn header(pairs: &[(&str, &str)]) -> Option<String> {
        header_from_pairs(pairs.iter().copied())
    }

    /// 三个必需字段齐全才拼得出来；少任何一个都必须是 `None`，
    /// 否则会拿着半条 Cookie 去发请求，然后收到一个和原因无关的 -101 / -403。
    #[test]
    fn all_three_required_fields_are_needed() {
        assert_eq!(
            header(&[("SESSDATA", "s"), ("bili_jct", "j"), ("DedeUserID", "1")]).as_deref(),
            Some("SESSDATA=s; bili_jct=j; DedeUserID=1")
        );
        assert_eq!(header(&[("bili_jct", "j"), ("DedeUserID", "1")]), None);
        assert_eq!(header(&[("SESSDATA", "s"), ("DedeUserID", "1")]), None);
        assert_eq!(header(&[("SESSDATA", "s"), ("bili_jct", "j")]), None);
        assert_eq!(header(&[]), None);
    }

    /// 空值等于没有：cookie 存在但值为空时，`auth::from_cookie` 也会当缺失报错，
    /// 这里提前一步，免得白等一场登录。
    #[test]
    fn empty_values_do_not_count() {
        assert_eq!(
            header(&[("SESSDATA", ""), ("bili_jct", "j"), ("DedeUserID", "1")]),
            None
        );
        assert_eq!(
            header(&[("SESSDATA", "s"), ("bili_jct", "j"), ("DedeUserID", "")]),
            None
        );
    }

    /// buvid3 是风控参数而非登录凭据：有就带上，没有不该拦住登录。
    #[test]
    fn buvid3_is_carried_but_not_required() {
        assert_eq!(
            header(&[
                ("SESSDATA", "s"),
                ("bili_jct", "j"),
                ("DedeUserID", "1"),
                ("buvid3", "b")
            ])
            .as_deref(),
            Some("SESSDATA=s; bili_jct=j; DedeUserID=1; buvid3=b")
        );
        assert_eq!(
            header(&[("SESSDATA", "s"), ("bili_jct", "j"), ("DedeUserID", "1")]).as_deref(),
            Some("SESSDATA=s; bili_jct=j; DedeUserID=1")
        );
    }

    /// 名字大小写不敏感：浏览器之间不一致，不能因为大小写就判成没登录。
    #[test]
    fn cookie_names_are_case_insensitive() {
        assert_eq!(
            header(&[("sessdata", "s"), ("BILI_JCT", "j"), ("dedeuserid", "1")]).as_deref(),
            Some("SESSDATA=s; bili_jct=j; DedeUserID=1")
        );
    }

    /// 别的平台的 cookie 混进来也不影响——过滤只看域，且只认 bilibili.com。
    ///
    /// `bilibili.com.evil.example` 是这条守卫存在的原因：它含有 `bilibili.com`
    /// 子串，但把它的 cookie 当登录态存下来，等于把账号交给别人。
    #[test]
    fn only_bilibili_domains_are_bilibili() {
        for yes in [
            ".bilibili.com",
            "www.bilibili.com",
            "api.bilibili.com",
            "bilibili.com",
        ] {
            assert!(is_bili_domain(yes), "{yes} 应算 B 站域");
        }
        for no in [
            "xiaohongshu.com",
            "bilibili.com.evil.example",
            "notbilibili.com",
            "bilibili.cn",
            "",
        ] {
            assert!(!is_bili_domain(no), "{no} 不应算 B 站域");
        }
    }
}
