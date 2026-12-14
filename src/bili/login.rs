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
    parse_wait_secs(
        std::env::var("MOONPUB_BILI_LOGIN_TIMEOUT_SECS")
            .ok()
            .as_deref(),
    )
}

/// 纯函数：环境变量的原文 → 等人扫码的秒数。
///
/// 抽成纯函数是为了能测判据而不碰进程环境变量：在测试里改 `HOME` / 环境变量会污染同一
/// 进程里的其它测试（`cargo test` 并行时更甚），所以环境层只留转发，判据全在这里。
fn parse_wait_secs(raw: Option<&str>) -> u64 {
    raw.and_then(|value| value.trim().parse::<u64>().ok())
        .filter(|secs| *secs > 0)
        .unwrap_or(120)
}

/// B 站专用 Chrome profile。与微信的 `chrome-profile`、小红书的 `xhs-chrome-profile`
/// 都不共用——共用一个 profile 意味着「换个平台登录把另一个顶掉」变成常态。
pub(crate) fn bili_dir() -> PathBuf {
    let dir = profile_dir_under(&std::env::var("HOME").unwrap_or_default());
    std::fs::create_dir_all(&dir).ok();
    dir
}

/// 纯函数：home → B 站专用 profile 目录（只算路径，不创建）。
fn profile_dir_under(home: &str) -> PathBuf {
    PathBuf::from(format!("{home}/.config/moonpub/bili-chrome-profile"))
}

/// B 站登录态落盘位置。
pub(crate) fn bili_session_file() -> PathBuf {
    let path = session_file_under(&std::env::var("HOME").unwrap_or_default());
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).ok();
    }
    path
}

/// 纯函数：home → session 文件路径（只算路径，不创建目录）。
fn session_file_under(home: &str) -> PathBuf {
    PathBuf::from(format!("{home}/.config/moonpub/bili-session.json"))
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
    session_header_from_path(&bili_session_file())
}

/// 纯函数（就文件而言）：session 文件路径 → Cookie 头。读不到、读不懂、字段不全都算没有。
fn session_header_from_path(path: &std::path::Path) -> Option<String> {
    session_header_from_json(&std::fs::read_to_string(path).ok()?)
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
    use super::{
        cookie_header_from_cookies, header_from_pairs, is_bili_domain, parse_wait_secs,
        profile_dir_under, session_file_under, session_header_from_json, session_header_from_path,
        write_private,
    };
    use chromiumoxide::cdp::browser_protocol::network::{
        Cookie, CookiePriority, CookieSourceScheme,
    };
    use std::path::PathBuf;

    /// 造一条 CDP cookie。`Network.Cookie` 的 builder 少一个必填字段就会报
    /// 「Field `x` is mandatory」，所以下面逐个给齐——不为省事而改被测代码的字段。
    fn cookie(name: &str, value: &str, domain: &str) -> Cookie {
        Cookie::builder()
            .name(name)
            .value(value)
            .domain(domain)
            .path("/")
            .expires(-1.0)
            .size(1_i64)
            .http_only(true)
            .secure(true)
            .session(false)
            .priority(CookiePriority::Medium)
            .source_scheme(CookieSourceScheme::Secure)
            .source_port(443_i64)
            .build()
            .expect("必填字段都给齐了")
    }

    /// 一份字段齐全的 session.json（就是 `login_async` 落盘的那个形状）。
    fn session_json() -> String {
        serde_json::to_string(&vec![
            cookie("SESSDATA", "s", ".bilibili.com"),
            cookie("bili_jct", "j", ".bilibili.com"),
            cookie("DedeUserID", "1", ".bilibili.com"),
        ])
        .expect("Cookie 可序列化")
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("moonpub-bili-login-{}-{tag}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("建临时目录");
        dir
    }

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

    /// 域判据的两侧：CDP 给的域可能前后都带点，也可能大小写不一。
    ///
    /// 这两条都是 cargo-mutants **生成不出变异体**的地方（`trim_matches` / `to_ascii_lowercase`
    /// 是方法调用，不是运算符）。我把它们各注入一次：把 `trim_matches` 换成 `trim_start_matches`、
    /// 删掉 `to_ascii_lowercase`，5 条测试全绿——也就是此前零覆盖。
    #[test]
    fn domains_tolerate_both_dots_and_any_case() {
        for yes in [
            ".bilibili.com.",
            "bilibili.com.",
            "WWW.BILIBILI.COM",
            ".BiliBili.Com",
        ] {
            assert!(is_bili_domain(yes), "{yes} 应算 B 站域");
        }
        // 归一化之后仍然必须按域边界匹配。
        for no in ["BILIBILI.COM.EVIL.EXAMPLE", ".bilibili.com.evil.example"] {
            assert!(!is_bili_domain(no), "{no} 不应算 B 站域");
        }
    }

    /// 别的域的 cookie 一个都不能进 Cookie 头。
    ///
    /// `bilibili.com.evil.example` 放在**后面**是刻意的：`header_from_pairs` 对同名取最后
    /// 一个，一旦域过滤失效，混进来的值就会赢——只测「没有它也能拼出来」是测不出过滤
    /// 失效的。
    #[test]
    fn cookies_from_other_domains_never_reach_the_header() {
        let cookies = vec![
            cookie("SESSDATA", "good", ".bilibili.com"),
            cookie("bili_jct", "j", ".bilibili.com"),
            cookie("DedeUserID", "1", ".bilibili.com"),
            cookie("SESSDATA", "evil", "bilibili.com.evil.example"),
            cookie("SESSDATA", "xhs", "xiaohongshu.com"),
        ];
        assert_eq!(
            cookie_header_from_cookies(&cookies).as_deref(),
            Some("SESSDATA=good; bili_jct=j; DedeUserID=1")
        );
        // 整批都是别的域时必须什么都没有，而不是「拿不到就回个空串」。
        let only_evil = vec![cookie("SESSDATA", "evil", "bilibili.com.evil.example")];
        assert_eq!(cookie_header_from_cookies(&only_evil), None);
    }

    /// 等人扫码的秒数：没给、给了非数字、给了 0 都必须回落到 120。
    ///
    /// 0 那一侧最容易被漏：`.filter(|secs| *secs > 0)` 换成 `>= 0` 之后，「立刻超时」会
    /// 变成默认行为，而操作者看到的只是「登录没等到」。
    #[test]
    fn wait_secs_fall_back_unless_a_positive_number_is_given() {
        for raw in [
            None,
            Some(""),
            Some("   "),
            Some("abc"),
            Some("-1"),
            Some("0"),
            Some("18446744073709551616"),
        ] {
            assert_eq!(parse_wait_secs(raw), 120, "raw = {raw:?}");
        }
        assert_eq!(parse_wait_secs(Some("30")), 30);
        assert_eq!(parse_wait_secs(Some(" 45 ")), 45);
    }

    /// 两个落盘路径都从 `$HOME` 派生，且 B 站 profile 不与微信 / 小红书共用。
    #[test]
    fn profile_and_session_paths_hang_off_home() {
        assert_eq!(
            profile_dir_under("/h"),
            PathBuf::from("/h/.config/moonpub/bili-chrome-profile")
        );
        assert_eq!(
            session_file_under("/h"),
            PathBuf::from("/h/.config/moonpub/bili-session.json")
        );
        // `HOME` 缺失时是 `unwrap_or_default()` 的空串，路径仍然确定。
        assert_eq!(
            profile_dir_under(""),
            PathBuf::from("/.config/moonpub/bili-chrome-profile")
        );
        assert_eq!(
            session_file_under(""),
            PathBuf::from("/.config/moonpub/bili-session.json")
        );
    }

    /// session.json 读不懂、字段不全都算没有登录态。
    #[test]
    fn session_json_must_parse_and_carry_all_three_fields() {
        assert_eq!(
            session_header_from_json(&session_json()).as_deref(),
            Some("SESSDATA=s; bili_jct=j; DedeUserID=1")
        );
        assert_eq!(session_header_from_json("not json"), None);
        assert_eq!(session_header_from_json("[]"), None);
        let partial = serde_json::to_string(&vec![cookie("SESSDATA", "s", ".bilibili.com")])
            .expect("可序列化");
        assert_eq!(session_header_from_json(&partial), None);
    }

    /// 落盘那条路径：文件不在、读不懂都算没有。
    #[test]
    fn session_file_is_read_from_the_given_path() {
        let dir = temp_dir("read");
        let path = dir.join("bili-session.json");
        std::fs::write(&path, session_json()).expect("写 session");
        assert_eq!(
            session_header_from_path(&path).as_deref(),
            Some("SESSDATA=s; bili_jct=j; DedeUserID=1")
        );
        assert_eq!(session_header_from_path(&dir.join("missing.json")), None);
        std::fs::write(&path, "not json").expect("改写成坏 JSON");
        assert_eq!(session_header_from_path(&path), None);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// session 文件里是整条登录态：写进去之后权限必须收到 0600。
    ///
    /// 默认的 0644 等于把账号凭据交给同机的其它用户；而「写成功了」并不等于「收紧了」——
    /// 只断言内容在，删掉 chmod 那一步照样全绿（实测：注入后 5 条测试全绿）。
    ///
    /// `#[cfg(unix)]` 只包住权限那一条断言，**不包住整个测试**：内容与「写失败必须报错」
    /// 两条在哪个平台都该有人管，而一个整个被条件编译掉的守卫等于这个平台上没有守卫
    /// （`check-invariants` 会把紧贴 `fn` 的 `#[cfg(...)]` 判成「永不运行」）。
    #[test]
    fn write_private_keeps_the_file_owner_only() {
        let dir = temp_dir("perm");
        let path = dir.join("bili-session.json");
        write_private(&path, "{}").expect("写临时 session");
        assert_eq!(std::fs::read_to_string(&path).expect("读回"), "{}");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).expect("stat").permissions().mode();
            assert_eq!(
                mode & 0o777,
                0o600,
                "权限必须是 0600，实际 {:o}",
                mode & 0o777
            );
        }
        // 写不进去必须报错：目录不存在时不能假装成功。
        let bad = dir.join("no-such-dir").join("bili-session.json");
        assert!(write_private(&bad, "{}").is_err(), "写失败必须报错");
        std::fs::remove_dir_all(&dir).ok();
    }
}
