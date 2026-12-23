//! YouTube 的凭据与 OAuth 通道。
//!
//! # 为什么是 OAuth 而不是 API key
//!
//! `videos.insert` 是写操作，Google 明确不接受 API key 调用它。所以这条车道必然要求
//! 三样东西：`client_id`、`client_secret`、`refresh_token`。少任何一样都到不了平台，
//! 缺哪一样就必须说哪一样——把三个键名糊成一句「凭据未配置」等于让人去猜。
//!
//! # 可测性：环境与文件系统都从 [`Environment`] 进来
//!
//! 真实凭据永远不可能进 CI（`invariants.toml` 里那条「本地有凭据测出来的是本机能跑」
//! 的同源教训），所以刷新链的每一环都拆成「纯函数 + 一个从进程取输入的薄壳」。更直接的
//! 理由是：测「缺哪个键的文案」如果靠 `set_var`/`remove_var`，测试之间会并发改同一个
//! 进程环境而互相打架——`HOME` 一变，另外三个测试的令牌文件路径就全错了。改成注入之后，
//! 本模块一个测试都不碰真实环境。
//!
//! # 凭据纪律
//!
//! `refresh_token` 等价于「可长期代表该账号上传视频」的密码，且**不随 access token
//! 过期而失效**。因此：
//!
//! - [`Credentials`] 手写 `Debug`：`#[derive(Debug)]` 会让它跟着 `{:?}` 进日志、panic
//!   消息和 CI 输出（与 `bili/auth.rs` 同一条纪律）；
//! - 任何输出只走 [`Credentials::redacted`]，只说「有没有、从哪来」；
//! - 不落 `moonpub.toml`：配置文件会被提交、会被 `cat` 给人看，与 `WECHAT_SECRET`、
//!   `BILI_COOKIE` 同一条线；
//! - 授权回路的 `code` 是一次性的，换到 `refresh_token` 后即丢弃，落盘的只有
//!   `refresh_token`，权限 `600`。
//!
//! # 隔离
//!
//! 与微信（`wechat.rs` / `cdp.rs`）、B 站（`bili/auth.rs`）、小红书（`xhs.rs`）完全独立：
//! 不共用存储、不共用浏览器 profile、不读对方的环境变量。`invariants.toml` 登记了
//! 「youtube 不许读别平台凭据」这条红线。

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde_json::Value;

use crate::error::AppError;
use crate::http_client;

/// OAuth 客户端 ID。
pub(crate) const CLIENT_ID_ENV: &str = "YOUTUBE_CLIENT_ID";
/// OAuth 客户端密钥。
pub(crate) const CLIENT_SECRET_ENV: &str = "YOUTUBE_CLIENT_SECRET";
/// 长期刷新令牌；`moonpub youtube auth` 成功后也会自动写入本地文件（见 [`token_file`]）。
pub(crate) const REFRESH_TOKEN_ENV: &str = "YOUTUBE_REFRESH_TOKEN";

/// 令牌端点。测试用 [`OAuth::with_base`] 指到本地 mock。
pub(crate) const TOKEN_HOST: &str = "https://oauth2.googleapis.com";
/// 授权页。
pub(crate) const AUTHORIZE_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
/// 上传只需要这一个 scope：能传视频，读不到账号里的其它东西。
///
/// 最小化的理由在授权页本身：用户会在手机上看到这句权限名，多要一项就是多一次
/// 「这个 CLI 到底想干什么」的怀疑。
pub(crate) const SCOPE: &str = "https://www.googleapis.com/auth/youtube.upload";
/// 授权回路的默认端口。Google Cloud Console 里必须登记同一个 `http://localhost:<port>`。
pub(crate) const CALLBACK_PORT: u16 = 8765;
/// 等一次回调最多多久。授权要在浏览器里点几下，120 秒与 B 站扫码同一量级。
pub(crate) const CALLBACK_WAIT: Duration = Duration::from_secs(120);

/// 一次凭据读取能看到的全部外部输入。
///
/// 生产用 [`Environment::from_process`]，测试直接构造字面量。字段全是 `Option<String>`
/// 且**已按 [`clean`] 过滤过空白**，所以下游不必再区分「没设」与「设成空串」。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Environment {
    pub(crate) client_id: Option<String>,
    pub(crate) client_secret: Option<String>,
    /// `YOUTUBE_REFRESH_TOKEN`。
    pub(crate) refresh_token: Option<String>,
    /// 令牌文件里的 `refresh_token`，没有文件则 `None`。
    pub(crate) file_refresh_token: Option<String>,
}

impl Environment {
    pub(crate) fn from_process() -> Self {
        Self {
            client_id: clean(std::env::var(CLIENT_ID_ENV).ok().as_deref()),
            client_secret: clean(std::env::var(CLIENT_SECRET_ENV).ok().as_deref()),
            refresh_token: clean(std::env::var(REFRESH_TOKEN_ENV).ok().as_deref()),
            file_refresh_token: read_token_file(&token_file()),
        }
    }
}

/// 未设置、空串、全空白都算「没有」；有效值两侧空白去掉。
///
/// 空白不算凭据这条与 `bili::cli::env_cookie_is_usable` 同源：`export YOUTUBE_CLIENT_ID=' '`
/// 之后一路走到 Google 的 401，报错里不会出现「其实你导出过一个空格」。
fn clean(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

/// 三样凭据各自到位没有。**只存布尔，不存值**——探测结果会被打印，值不行。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Probe {
    pub(crate) client_id: bool,
    pub(crate) client_secret: bool,
    /// 环境变量或本地令牌文件，任一到位即为真。
    pub(crate) refresh_token: bool,
}

impl Probe {
    /// 缺的部分，按补齐顺序排（id → secret → token 是 Console 里的操作顺序）。
    pub(crate) fn missing(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        if !self.client_id {
            out.push(CLIENT_ID_ENV);
        }
        if !self.client_secret {
            out.push(CLIENT_SECRET_ENV);
        }
        if !self.refresh_token {
            out.push(REFRESH_TOKEN_ENV);
        }
        out
    }

    /// API 车道可用的最小条件。
    ///
    /// 单独一个方法而不是让调用点写 `probe().missing().is_empty()`：将来若支持服务账号，
    /// 「有凭据」的判据只改这里一处。
    pub(crate) fn api_ready(&self) -> bool {
        self.missing().is_empty()
    }
}

/// 探测：只回答「齐不齐」，一个值都不带，所以可以安全进输出。
///
/// 这里**再清一次**空白而不是依赖 `Environment` 已被 `clean()`：判据不该要求
/// 「构造者已经先把关」，否则从测试或新调用点直接填 `Some(" ")` 就能把一个空格说成
/// 「凭据已配置」，一路换回一个读不懂的 401。
pub(crate) fn probe(env: &Environment) -> Probe {
    let present =
        |value: &Option<String>| value.as_deref().is_some_and(|raw| !raw.trim().is_empty());
    Probe {
        client_id: present(&env.client_id),
        client_secret: present(&env.client_secret),
        refresh_token: present(&env.refresh_token) || present(&env.file_refresh_token),
    }
}

/// refresh_token 实际来自哪里。写路径要把它印出来：人得知道「这次是拿哪份凭据上传」。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TokenSource {
    Env,
    File,
}

impl TokenSource {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Env => REFRESH_TOKEN_ENV,
            Self::File => "saved OAuth file (~/.config/moonpub/youtube-oauth.json)",
        }
    }
}

/// 完整凭据。字段私有，只暴露脱敏后的访问器。
pub(crate) struct Credentials {
    client_id: String,
    client_secret: String,
    refresh_token: String,
    source: TokenSource,
}

/// 手写 `Debug`：三个字段里两个是长期有效的凭据，`{:?}` 一旦进日志就收不回来。
impl std::fmt::Debug for Credentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Credentials")
            .field("client_id", &self.redacted_client_id())
            .field("client_secret", &"***")
            .field("refresh_token", &"***")
            .field("source", &self.source)
            .finish()
    }
}

impl Credentials {
    /// 从环境加载：三样都要，缺哪几样就在错误里列哪几样，并给出补齐动作。
    pub(crate) fn load(env: &Environment) -> Result<Self, AppError> {
        let missing = probe(env).missing();
        if !missing.is_empty() {
            return Err(AppError::YoutubeCredentials {
                missing,
                hint: setup_hint(env.client_id.is_some() && env.client_secret.is_some()),
            });
        }
        // 环境变量排前面：「换个账号试一次」不必去删文件（与 bili 的 cookie 同一秩序）。
        let (refresh_token, source) = match (&env.refresh_token, &env.file_refresh_token) {
            (Some(token), _) => (token.clone(), TokenSource::Env),
            (None, Some(token)) => (token.clone(), TokenSource::File),
            (None, None) => unreachable!("probe 已确认至少有一个"),
        };
        Ok(Self {
            client_id: env.client_id.clone().expect("probe 已确认"),
            client_secret: env.client_secret.clone().expect("probe 已确认"),
            refresh_token,
            source,
        })
    }

    pub(crate) fn token_source(&self) -> TokenSource {
        self.source
    }

    /// 脱敏摘要：只说形状，不说值。
    pub(crate) fn redacted(&self) -> String {
        format!(
            "client_id={} client_secret=*** refresh_token=***",
            self.redacted_client_id()
        )
    }

    /// client_id 不是密钥（它本来就会出现在授权页 URL 里），露头部是为了辨认哪个项目。
    ///
    /// 取「前 8 + 后 4」而不是等长截断：Google 桌面客户端 id 的判别位是那串 12 位项目号，
    /// 而尾巴恒为 `.com`（`apps.googleusercontent.com` 是常量，零信息）——保留后 4 位是为了
    /// 非 Google 形状的 id 也能辨认。短于 16 的一律全遮：那时头加尾已盖住原值大半，
    /// 「脱敏」就成了假动作。
    fn redacted_client_id(&self) -> String {
        let chars: Vec<char> = self.client_id.chars().collect();
        if chars.len() < 16 {
            return "***".to_string();
        }
        let head: String = chars.iter().take(8).collect();
        // 倒着取末尾 4 个，再翻回正常顺序。`copied()` 不是装饰：`iter().rev()` 出的是
        // `&char`，不抄一下就没法 `collect` 成 `Vec<char>`。
        let mut tail: Vec<char> = chars.iter().rev().take(4).copied().collect();
        tail.reverse();
        let tail: String = tail.into_iter().collect();
        format!("{head}…{tail}")
    }

    /// 换取一个短期 access token。
    pub(crate) fn access_token(&self, oauth: &OAuth) -> Result<String, AppError> {
        oauth.refresh(self)
    }
}

/// 本地令牌文件：`moonpub youtube auth` 的落点。
///
/// 与 B 站的 `bili-session.json`、小红书的 `xhs-chrome-profile` 同一目录约定，但文件
/// 各自独立——共用一个文件会让「删掉 B 站登录」顺手废掉 YouTube。
pub(crate) fn token_file() -> PathBuf {
    token_file_under(&std::env::var("HOME").unwrap_or_default())
}

/// 路径计算与 `HOME` 读取分开：这样「换台机器/换用户」的形状可单测，不必改进程环境。
fn token_file_under(home: &str) -> PathBuf {
    Path::new(home).join(".config/moonpub/youtube-oauth.json")
}

/// 读令牌文件。读不到 / 不是 JSON / 缺键 / 空白都返回 `None`。
///
/// 坏文件当「没有文件」而不是报错：`status` 要始终答得出「我现在到底有没有凭据」。
/// 手改过一次导致 JSON 坏掉是很常见的事，把它做成致命错误等于让人连问题是什么都问不出来。
#[cfg(test)]
pub(crate) fn file_token_at(path: &Path) -> Option<String> {
    read_token_file(path)
}

fn read_token_file(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let value: Value = serde_json::from_str(&text).ok()?;
    clean(value.get("refresh_token").and_then(Value::as_str))
}

/// 缺凭据时的补齐指引。
///
/// `has_client_pair` 决定指向哪一步：已有 id+secret 时该跑 `youtube auth` 拿 token；
/// 还没有时跑 `auth` 也没用（它正是需要那两个值），只能先去 Console。两种情况给同一条
/// 命令会让人在死路上来回跑。
pub(crate) fn setup_hint(has_client_pair: bool) -> String {
    if has_client_pair {
        "run `moonpub youtube auth` — it opens the Google consent page on localhost and saves the refresh token".to_owned()
    } else {
        "create an OAuth client (type: Desktop app) in Google Cloud Console with the YouTube Data API v3 enabled, put YOUTUBE_CLIENT_ID / YOUTUBE_CLIENT_SECRET in your environment or .env, then run `moonpub youtube auth`".to_owned()
    }
}

/// OAuth 端点。单独一个类型是为了让 `base` 可替换——整条刷新链就能打本地 mock，
/// 不必为了测一个 JSON 解析而真连 Google（同 `bili::client::BiliClient::with_base`）。
pub(crate) struct OAuth {
    base: String,
}

impl Default for OAuth {
    fn default() -> Self {
        Self::new()
    }
}

impl OAuth {
    pub(crate) fn new() -> Self {
        Self {
            base: TOKEN_HOST.to_owned(),
        }
    }

    /// 指向自定义端点根（测试用本地 mock server；loopback 不会被代理）。
    #[cfg(test)]
    pub(crate) fn with_base(base: &str) -> Self {
        Self {
            base: base.trim_end_matches('/').to_owned(),
        }
    }

    /// `POST <base>/token`，参数走 **body** 而不是 query。
    ///
    /// 这是刻意的：`ureq` 的 `Display` 会打印完整 URL，query 里的 `refresh_token`
    /// 就可能随一句 `format!("{e}")` 泄露；form body 不会出现在 URL 中。错误仍然必须过
    /// [`http_client::error_status_and_body`]——见 `tests/http_policy.rs` 那条扫描守卫。
    fn post_form(&self, fields: &[(&str, &str)]) -> Result<Value, AppError> {
        let url = format!("{}/token", self.base);
        let body = form_body(fields);
        let agent = http_client::agent_for(&url)?;
        let response = agent
            .post(&url)
            .set("Content-Type", "application/x-www-form-urlencoded")
            .send_string(&body)
            .map_err(|error| {
                let (status, text) = http_client::error_status_and_body(error);
                oauth_failure(&url, status, &text)
            })?;
        let text = response
            .into_string()
            .map_err(|source| AppError::YoutubeApi {
                status: 0,
                message: format!(
                    "cannot read OAuth response from {}: {source}",
                    path_of(&url)
                ),
            })?;
        serde_json::from_str(&text).map_err(|source| oauth_unparsable(&text, &source))
    }

    /// 刷新出 access token。缺 `access_token` 字段是「端点形状变了」，不是「没权限」。
    pub(crate) fn refresh(&self, creds: &Credentials) -> Result<String, AppError> {
        let value = self.post_form(&[
            ("client_id", &creds.client_id),
            ("client_secret", &creds.client_secret),
            ("grant_type", "refresh_token"),
            ("refresh_token", &creds.refresh_token),
        ])?;
        clean(
            value
                .get("access_token")
                .and_then(Value::as_str)
                .map(str::trim),
        )
        .ok_or_else(|| AppError::YoutubeApi {
            status: 0,
            message: "OAuth response has no access_token: the token endpoint shape changed"
                .to_owned(),
        })
    }

    /// 授权码换令牌（`moonpub youtube auth` 的最后一步）。
    pub(crate) fn exchange(
        &self,
        client_id: &str,
        client_secret: &str,
        code: &str,
        redirect_uri: &str,
    ) -> Result<Value, AppError> {
        self.post_form(&[
            ("client_id", client_id),
            ("client_secret", client_secret),
            ("code", code),
            ("grant_type", "authorization_code"),
            ("redirect_uri", redirect_uri),
        ])
    }
}

/// 手写 urlencoded：不引 `serde_urlencoded`，且顺序稳定（便于 mock 断言与排错）。
fn form_body(fields: &[(&str, &str)]) -> String {
    fields
        .iter()
        .map(|(key, value)| format!("{}={}", encode(key), encode(value)))
        .collect::<Vec<_>>()
        .join("&")
}

/// 报错里剥掉 query，host + path 故意留着。
///
/// 边界是「query 不进报错」（那里才可能带凭据），不是「只留 path」：后者会把
/// 「打的是哪个主机」这个诊断信息也抹掉，而 OAuth 端点恰好有多个子域。
fn path_of(url: &str) -> &str {
    url.split('?').next().unwrap_or(url)
}

/// OAuth 端点的 HTTP 失败。
///
/// Google 在这里回 `{"error":"invalid_grant","error_description":"Bad Request"}`，真正
/// 能指路的是 `error` 而不是 `error_description`（后者常常就是「Bad Request」四个字），
/// 所以优先 `error`，取不到才退回状态码 + 截断体。
fn oauth_failure(url: &str, status: Option<u16>, body: &str) -> AppError {
    let reason = serde_json::from_str::<Value>(body).ok().and_then(|value| {
        value
            .get("error")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .or_else(|| {
                value
                    .get("error_description")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            })
    });

    AppError::YoutubeApi {
        status: status.unwrap_or(0),
        message: match reason {
            Some(reason) => format!(
                "POST {} failed: {}",
                path_of(url),
                http_client::scrub_url_credentials(&reason)
            ),
            None => format!(
                "POST {} failed: {}",
                path_of(url),
                http_client::scrub_url_credentials(&http_client::body_preview(body, 200))
            ),
        },
    }
}

/// 2xx 但体不是 JSON：多数是登录墙 / 门户拦截 / 代理篡改页，必须与「授权被拒」区分开。
fn oauth_unparsable(body: &str, source: &serde_json::Error) -> AppError {
    let message = if http_client::response_body_is_markup(body) {
        format!(
            "OAuth response is not JSON: got an HTML/XML page (login wall, captive portal or proxy interference): {}",
            http_client::scrub_url_credentials(&http_client::body_preview(body, 200))
        )
    } else {
        format!("OAuth response is not JSON: {source}")
    };
    AppError::YoutubeApi { status: 0, message }
}

/// 起授权页需要的三样东西。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Consent {
    pub(crate) url: String,
    pub(crate) redirect_uri: String,
    pub(crate) state: String,
}

/// 已经校验过非空的 client 对。
///
/// 单独一个函数而不是让两个调用点各自 `as_deref().unwrap_or_default()`：后者能把
/// 「没配」变成「配了个空串」，拼进授权 URL 与换 token 的请求后，Google 回的是一个
/// 看不出谁的问题的 400。空白也不放行（与 [`probe`] 同一判据）。
pub(crate) fn client_pair(env: &Environment) -> Result<(String, String), AppError> {
    let present =
        |value: &Option<String>| value.as_deref().is_some_and(|raw| !raw.trim().is_empty());
    let mut missing = Vec::new();
    if !present(&env.client_id) {
        missing.push(CLIENT_ID_ENV);
    }
    if !present(&env.client_secret) {
        missing.push(CLIENT_SECRET_ENV);
    }
    if !missing.is_empty() {
        return Err(AppError::YoutubeCredentials {
            missing,
            hint: setup_hint(false),
        });
    }
    Ok((
        env.client_id.clone().expect("上面已确认"),
        env.client_secret.clone().expect("上面已确认"),
    ))
}

/// 授权计划：**只有 client 对齐了才起得来**。
///
/// 缺 id/secret 时的错误必须指向 Console，不能指向 `moonpub youtube auth`——那条命令
/// 正需要这两个值才能跑，指过去就是死循环（`setup_hint` 的同一取舍）。
pub(crate) fn consent_plan(env: &Environment) -> Result<Consent, AppError> {
    // 校验与取值都在 [`client_pair`] 里：起授权页与换 token 用的必须是同一对值，
    // 两份代码就会有两份判据。
    let (client_id, _secret) = client_pair(env)?;
    // refresh token 不是起授权页的前提（授权正是为了拿它），所以不列进缺项。
    let redirect_uri = redirect_uri(CALLBACK_PORT);
    let state = new_state();
    Ok(Consent {
        url: consent_url(&client_id, &redirect_uri, &state),
        redirect_uri,
        state,
    })
}

/// 起授权页的参数。纯函数，方便单测那条 URL 的形状。
///
/// `state` 由调用方生成并在校验时比对：回调里的 `code` 是别人能构造的，没有 state
/// 就等于「任何本地页面都能塞一个 code 进来让我换 token」。
pub(crate) fn consent_url(client_id: &str, redirect_uri: &str, state: &str) -> String {
    let mut out = String::from(AUTHORIZE_URL);
    out.push_str("?response_type=code");
    out.push_str("&access_type=offline");
    out.push_str(&format!("&prompt={CONSENT_PROMPT}"));
    out.push_str(&format!("&client_id={}", encode(client_id)));
    out.push_str(&format!("&redirect_uri={}", encode(redirect_uri)));
    out.push_str(&format!("&scope={}", encode(SCOPE)));
    out.push_str(&format!("&state={}", encode(state)));
    out
}

/// `access_type=offline` 只在**首次** consent 时才会发 refresh_token；重复授权默认
/// 复用已有同意记录、只回一个 access token。`prompt=consent` 强制重新走一次，否则第二
/// 次跑 `moonpub youtube auth` 会「成功但没存下 refresh_token」。
pub(crate) const CONSENT_PROMPT: &str = "consent";

/// 回调地址。Google 要求与 Console 里登记的**逐字符**一致（含端口与 scheme）。
pub(crate) fn redirect_uri(port: u16) -> String {
    format!("http://localhost:{port}")
}

/// 一次回调里解析出来的东西。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Callback {
    pub(crate) code: String,
    pub(crate) state: Option<String>,
    pub(crate) error: Option<String>,
}

/// 从回调 URL 取 `code` / `state` / `error`。
///
/// 现实里用户可能粘贴三种形状：完整 URL、带 fragment 的、只有 query 那截；请求行
/// `GET /?code=… HTTP/1.1` 也要能吃下。这里都接受，但 `code` 缺失或 `state` 不符必须
/// 拒绝——不是仪式，是「拿别人的 code 换我自己的 token」这条路要在这里断掉。
pub(crate) fn parse_callback(raw: &str) -> Callback {
    // 先剥掉请求行的方法、末尾的 ` HTTP/1.1`，再从第一个 `?`（或 `#`）之后取 query。
    let target = raw
        .split(' ')
        .find(|token| token.contains('?') || token.contains('#'))
        .unwrap_or(raw)
        .split(' ')
        .next()
        .unwrap_or(raw);
    let query = match target.find(['?', '#']) {
        Some(at) => &target[at + 1..],
        None => target,
    };
    // query 到 `#` 为止：fragment 从不上服务端，但人从地址栏粘贴时会带上它。不截的话
    // `state=S#hash` 会被当成 state 不符，把一次成功的授权报成「残留标签页回敲」。
    let query = query.split('#').next().unwrap_or(query);
    let mut out = Callback {
        code: String::new(),
        state: None,
        error: None,
    };
    for pair in query.split('&') {
        let Some((key, value)) = pair.split_once('=') else {
            continue;
        };
        match key {
            "code" => out.code = decode(value),
            "state" => out.state = Some(decode(value)),
            "error" => out.error = Some(decode(value)),
            _ => {}
        }
    }
    out
}

/// `state` 校验：期望值与实际值都在才算过。
///
/// 单独一个函数是为了把「不一致」和「压根没带 state」分开报——后者说明回调不是来自
/// 我们起的那个授权页（端口上另有东西），前者说明是上一轮残留的标签页。
pub(crate) fn check_state(cb: &Callback, expected: &str) -> Result<(), AppError> {
    match cb.state.as_deref() {
        Some(seen) if seen == expected => Ok(()),
        Some(seen) => Err(AppError::YoutubeAuth {
            message: format!(
                "the callback's state does not match this run (expected {expected}, got {seen}) — a stale consent tab is answering, rerun and complete the page it opens"
            ),
        }),
        None => Err(AppError::YoutubeAuth {
            message: "the callback carried no state parameter, so it did not come from the consent page this command opened".to_owned(),
        }),
    }
}

/// 用户拒绝授权时 Google 回的是 `?error=access_denied` 且没有 code。
/// 这条必须单独成句：把它报成「没拿到 code」会让人去查端口通不通。
pub(crate) fn callback_error_message(error: &str) -> String {
    format!(
        "Google reported `{error}` instead of a code — the consent page was declined, or the OAuth client's redirect URI does not match {}",
        redirect_uri(CALLBACK_PORT)
    )
}

/// 最小 percent-encoding（RFC 3986 的 unreserved 之外全部转义）。
///
/// 不引新依赖（本项目能不加依赖就不加）。`SCOPE` 和 `redirect_uri` 里的 `:` `/`
/// 若原样进 query，Google 的严格解析会按分隔符切开再报 `invalid_request`；`+` 在
/// query 里是空格，token 里却可能出现，必须转。
fn encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

fn decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            // 按字节切片再试解析：`&value[a..b]` 会切在 UTF-8 序列中间 panic，而这里的
            // 输入来自用户粘来的 URL，不保证是 ASCII。非 ASCII 的 `%` 一律当非法转义原样留。
            let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).unwrap_or("");
            if let Ok(byte) = u8::from_str_radix(hex, 16) {
                out.push(byte);
                index += 3;
                continue;
            }
        }
        match bytes[index] {
            b'+' => out.push(b' '),
            other => out.push(other),
        }
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// 授权回路的 `state`：进程内唯一即可，作用是「这次回调对应这次授权」。
///
/// 不用密码学随机：这个端口只在本机存活几十秒，且真正的凭据交换还要 client_secret。
/// 时间戳 + pid 足以区分「上一轮没关掉的标签页回敲了一个旧 code」；但 `SystemTime`
/// 在同一时钟 tick 内连调会拿到相同纳秒（macOS 实测撞过 `state_is_not_repeatable`），
/// 所以再加一个进程内单调计数器兜底。
pub(crate) fn new_state() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{:x}-{:x}-{:x}", std::process::id(), nanos, seq)
}

/// 在 127.0.0.1 上等一次回调，返回浏览器请求的那一行（含 query）。
///
/// 只绑 loopback：绑 `0.0.0.0` 会让同网段任何人都能来敲这个端口。
/// 失败文案区分「超时」与「端口被占」——前者是用户没完成授权，后者要去 Console 改登记端口。
pub(crate) fn wait_for_callback(port: u16, within: Duration) -> Result<String, AppError> {
    let listener = TcpListener::bind(("127.0.0.1", port)).map_err(|source| AppError::YoutubeAuth {
        message: format!(
            "cannot listen on 127.0.0.1:{port}: {source}\n  another process holds that port; register the port `moonpub youtube auth --port <n>` prints and rerun"
        ),
    })?;
    listener
        .set_nonblocking(true)
        .map_err(|source| AppError::YoutubeAuth {
            message: format!("cannot arm the callback listener: {source}"),
        })?;
    let deadline = std::time::Instant::now() + within;
    loop {
        match listener.accept() {
            Ok((mut stream, _)) => {
                let request = read_request_line(&mut stream);
                let _ = stream.write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=utf-8\r\nConnection: close\r\n\r\nMoonPub received the authorization code. You can close this tab.\r\n",
                );
                let _ = stream.flush();
                return Ok(request);
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                if std::time::Instant::now() >= deadline {
                    return Err(AppError::YoutubeAuth {
                        message: format!(
                            "no callback arrived on 127.0.0.1:{port} within {}s\n  finish the consent page in the browser; if it redirected to a different port, register {} in Google Cloud Console and rerun",
                            within.as_secs(),
                            redirect_uri(port)
                        ),
                    });
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(source) => {
                return Err(AppError::YoutubeAuth {
                    message: format!("callback listener failed: {source}"),
                });
            }
        }
    }
}

/// 只取请求第一行（`GET /?code=…&state=… HTTP/1.1`），够解析回调参数。
///
/// 读一行而不是读干净：浏览器随后还会发 favicon 请求，那个端口的其余字节没有任何用途；
/// 读满 buffer 反而会把「客户端还没发完」误判成错误。
fn read_request_line(stream: &mut std::net::TcpStream) -> String {
    // macOS 上从 nonblocking listener accept 出的 socket 会继承 O_NONBLOCK：
    // 浏览器先建连、请求行后到时，不切回阻塞就会立刻 WouldBlock 读成空串，
    // 回调解码拿不到 code/state。切回阻塞后再靠 2s 读超时兼顾浏览器不发请求的场景。
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let mut line = String::new();
    let mut byte = [0_u8; 1];
    while stream.read(&mut byte).unwrap_or(0) == 1 {
        let char = byte[0] as char;
        if char == '\n' {
            break;
        }
        if char != '\r' {
            line.push(char);
        }
        if line.len() > 8192 {
            break;
        }
    }
    line
}

/// 保存 refresh_token，返回落盘路径。
pub(crate) fn save_refresh_token(refresh_token: &str) -> Result<PathBuf, AppError> {
    save_refresh_token_at(&token_file(), refresh_token)
}

/// 路径显式传入：写盘逻辑（含转义、权限）要能在临时目录里测，不碰真实的 `~/.config`。
fn save_refresh_token_at(path: &Path, refresh_token: &str) -> Result<PathBuf, AppError> {
    let parent = path.parent().unwrap_or(path);
    std::fs::create_dir_all(parent).map_err(|source| AppError::YoutubeAuth {
        message: format!("cannot create {}: {source}", parent.display()),
    })?;
    let json = format!(
        "{{\n  \"refresh_token\": \"{}\",\n  \"saved_by\": \"moonpub youtube auth\"\n}}\n",
        escape_json(refresh_token)
    );
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(path)
        .map_err(|source| AppError::YoutubeAuth {
            message: format!("cannot write {}: {source}", path.display()),
        })?;
    file.write_all(json.as_bytes())
        .map_err(|source| AppError::YoutubeAuth {
            message: format!("cannot write {}: {source}", path.display()),
        })?;
    file.flush().map_err(|source| AppError::YoutubeAuth {
        message: format!("cannot flush {}: {source}", path.display()),
    })?;
    // 已存在的文件不会被 OpenOptions 影响权限，落盘后显式再收一次。
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).map_err(
            |source| AppError::YoutubeAuth {
                message: format!("cannot chmod {} to 600: {source}", path.display()),
            },
        )?;
    }
    Ok(path.to_path_buf())
}

/// JSON 字符串转义。token 现实中只可能是 base64url 子集，但这是**写盘前唯一的形状
/// 检查**：一个未转义的引号会让文件永远读不回来，而那时错误发生在下一次 `auth` 之前，
/// 没人会怀疑到写盘这一侧。
fn escape_json(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for char in value.chars() {
        match char {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other if (other as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", other as u32)),
            other => out.push(other),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use std::thread;

    fn env(client: Option<&str>, secret: Option<&str>, token: Option<&str>) -> Environment {
        Environment {
            client_id: client.map(str::to_owned),
            client_secret: secret.map(str::to_owned),
            refresh_token: token.map(str::to_owned),
            file_refresh_token: None,
        }
    }

    /// 探测只返回布尔，所以它可以安全进输出。这条断言的是**类型形状**：`Probe` 一旦
    /// 带上任何 String 字段，「打印探测结果」就变成「打印凭据」。
    #[test]
    fn probe_is_three_booleans_and_lists_all_missing_names() {
        let none = env(None, None, None);
        let p = probe(&none);
        assert_eq!(
            p.missing(),
            vec![CLIENT_ID_ENV, CLIENT_SECRET_ENV, REFRESH_TOKEN_ENV]
        );
        assert!(!p.api_ready());

        let p = probe(&env(Some("cid"), Some("secret"), None));
        assert_eq!(p.missing(), vec![REFRESH_TOKEN_ENV]);
        assert!(!p.api_ready());

        assert!(probe(&env(Some("cid"), Some("secret"), Some("tok"))).api_ready());
    }

    /// `missing` 的顺序是 Console 里的操作顺序，不是字母序：文案要指向「先做哪一步」。
    #[test]
    fn missing_keeps_setup_order_not_alphabetical() {
        let p = probe(&env(None, Some("s"), Some("t")));
        assert_eq!(p.missing(), vec![CLIENT_ID_ENV]);
    }

    #[test]
    fn blank_and_padded_env_values_are_normalised() {
        assert_eq!(clean(None), None);
        assert_eq!(clean(Some("")), None);
        assert_eq!(clean(Some("   ")), None, "空白串不是凭据");
        assert_eq!(clean(Some("  real-id  ")).as_deref(), Some("real-id"));
    }

    /// 文件来源也算「有 refresh_token」，否则跑完 `auth` 再跑 `upload` 会白配。
    #[test]
    fn the_token_file_counts_as_a_refresh_token() {
        let mut e = env(Some("cid"), Some("secret"), None);
        e.file_refresh_token = Some("1//from-file".to_owned());
        assert!(probe(&e).api_ready());
        assert_eq!(
            Credentials::load(&e).expect("load").token_source(),
            TokenSource::File
        );

        // 两边都有时环境变量赢。
        e.refresh_token = Some("1//from-env".to_owned());
        assert_eq!(
            Credentials::load(&e).expect("load").token_source(),
            TokenSource::Env
        );
    }

    /// 手写 `Debug` 里不得出现任何凭据值。
    ///
    /// 这条防的是「顺手加回 `#[derive(Debug)]`」：那行 attr 看着无害，实际让
    /// `println!("{creds:?}")` 把 refresh_token 写进日志，而日志会被贴进 issue。
    #[test]
    fn debug_never_prints_the_secret_fields() {
        let creds = Credentials {
            client_id: "1234567890-abcdef.apps.googleusercontent.com".to_owned(),
            client_secret: "GOCSPX-SECRET-VALUE".to_owned(),
            refresh_token: "1//REFRESH-TOKEN-VALUE".to_owned(),
            source: TokenSource::Env,
        };
        let text = format!("{creds:?}");
        assert!(!text.contains("GOCSPX-SECRET-VALUE"), "{text}");
        assert!(!text.contains("REFRESH-TOKEN-VALUE"), "{text}");
        assert!(!text.contains("apps.googleusercontent"), "{text}");
        assert!(
            text.contains("12345678….com"),
            "client_id 要露头部辨认项目：{text}"
        );
        assert_eq!(
            creds.redacted(),
            "client_id=12345678….com client_secret=*** refresh_token=***"
        );
    }

    /// 短 client_id 不许被切成「露一半」——既不便于辨认，又可能泄露真实结构。
    ///
    /// 两侧都钉：只断言「短的会被遮」的话，把 `chars.len() < 16` 随手改成 `< 40`
    /// 也能过，而那就等于没人再能辨认自己的项目。
    #[test]
    fn a_short_client_id_is_fully_masked() {
        let masked = |id: &str| {
            Credentials {
                client_id: id.to_owned(),
                client_secret: "s".to_owned(),
                refresh_token: "t".to_owned(),
                source: TokenSource::File,
            }
            .redacted_client_id()
        };
        assert_eq!(masked("abc"), "***");
        assert_eq!(masked("123456789012345"), "***", "15 个：遮");
        assert_eq!(masked("1234567890123456"), "12345678…3456", "16 个：不遮");
    }

    #[test]
    fn token_source_labels_name_the_actual_source() {
        assert_eq!(TokenSource::Env.label(), REFRESH_TOKEN_ENV);
        assert!(
            TokenSource::File.label().contains("youtube-oauth.json"),
            "文案要指到具体文件，否则人不知道去删哪个：{}",
            TokenSource::File.label()
        );
    }

    /// 缺 id/secret 时，`auth` 只能出现在食谱的最后一环。
    ///
    /// 这是「可行动文案」最容易写错的一处：三种缺失情况看起来都该指向同一条命令。但
    /// 断言不能是「文案里不许出现 `moonpub youtube auth`」——全空时的正确食谱本身就是
    /// 「先去 Console → 再配 env → 最后跑 auth」，一刀切子串会误杀真话。要钉的是**顺序**。
    #[test]
    fn the_setup_hint_never_points_at_a_command_that_cannot_run() {
        match Credentials::load(&env(None, None, None)).expect_err("nothing configured") {
            AppError::YoutubeCredentials { missing, hint } => {
                assert_eq!(
                    missing,
                    vec![CLIENT_ID_ENV, CLIENT_SECRET_ENV, REFRESH_TOKEN_ENV]
                );
                let console = hint.find("Google Cloud Console").expect("必须先说 Console");
                if let Some(at) = hint.find("moonpub youtube auth") {
                    assert!(console < at, "auth 排在 Console 前面就是死循环：{hint}");
                }
            }
            other => panic!("expected YoutubeCredentials, got {other:?}"),
        }

        match Credentials::load(&env(Some("cid"), Some("secret"), None)).expect_err("no token") {
            AppError::YoutubeCredentials { missing, hint } => {
                assert_eq!(missing, vec![REFRESH_TOKEN_ENV]);
                assert!(hint.contains("moonpub youtube auth"), "{hint}");
            }
            other => panic!("{other:?}"),
        }
    }

    /// 授权页 URL 的每个必需参数。
    ///
    /// 逐参数断言而不是整串比对：Google 改参数顺序不该让测试红，但少任何一个都会在
    /// 浏览器里以一句 `invalid_request` 收场，而那句报错不会告诉你是哪个参数缺了。
    #[test]
    fn consent_url_carries_every_required_parameter() {
        let url = consent_url("CID", "http://localhost:8765", "STATE");
        for required in [
            "response_type=code",
            "access_type=offline",
            "prompt=consent",
            "client_id=CID",
            "state=STATE",
        ] {
            assert!(url.contains(required), "缺 {required}：{url}");
        }
        // scope 与 redirect_uri 都含 `:` `/`，必须转义，否则被按分隔符切开。
        assert!(
            url.contains("redirect_uri=http%3A%2F%2Flocalhost%3A8765"),
            "{url}"
        );
        assert!(
            url.contains("scope=https%3A%2F%2Fwww.googleapis.com%2Fauth%2Fyoutube.upload"),
            "{url}"
        );
        assert!(url.starts_with(AUTHORIZE_URL), "{url}");
    }

    /// `access_type=offline` 与 `prompt=consent` 是一对：少了后者，第二次授权只回
    /// access token，`youtube auth` 于是「成功了但没存下 refresh_token」。
    #[test]
    fn offline_consent_is_demanded_explicitly() {
        let url = consent_url("a", "b", "c");
        assert!(url.contains("access_type=offline"));
        assert!(url.contains(&format!("prompt={CONSENT_PROMPT}")));
        assert_eq!(CONSENT_PROMPT, "consent");
    }

    /// scope 只能是上传那一个。
    ///
    /// 有人为了方便加上 `youtube.readonly` 是「顺手扩权」：它会让授权页多出「读取你的
    /// 频道」这句话，也让一次凭据泄露的影响面变大。
    #[test]
    fn the_requested_scope_is_upload_only() {
        assert_eq!(SCOPE, "https://www.googleapis.com/auth/youtube.upload");
        assert!(!SCOPE.contains("readonly"));
        assert_eq!(consent_url("a", "b", "c").matches("scope=").count(), 1);
    }

    #[test]
    fn redirect_uri_matches_the_console_registration_shape() {
        assert_eq!(redirect_uri(CALLBACK_PORT), "http://localhost:8765");
        assert_eq!(redirect_uri(9000), "http://localhost:9000");
    }

    /// 回调解析要能吃下用户真会粘的几种形状。
    #[test]
    fn callback_parsing_accepts_the_shapes_a_person_pastes() {
        let full = parse_callback("GET /?code=CODE123&state=XYZ HTTP/1.1");
        assert_eq!(full.code, "CODE123");
        assert_eq!(full.state.as_deref(), Some("XYZ"));
        assert!(full.error.is_none());

        let bare = parse_callback("?code=ABC");
        assert_eq!(bare.code, "ABC");
        assert!(bare.state.is_none());

        let query_only = parse_callback("code=DEF&state=S");
        assert_eq!(query_only.code, "DEF");
        assert_eq!(query_only.state.as_deref(), Some("S"));

        let url = parse_callback("http://localhost:8765/?code=GHI&state=S#hash");
        assert_eq!(url.code, "GHI");
        assert_eq!(url.state.as_deref(), Some("S"));
    }

    /// 拒绝授权与「没拿到 code」是两件事。
    #[test]
    fn a_declined_consent_is_reported_as_declined() {
        let cb = parse_callback("/?error=access_denied&state=S");
        assert!(cb.code.is_empty());
        assert_eq!(cb.error.as_deref(), Some("access_denied"));
        let message = callback_error_message("access_denied");
        assert!(message.contains("access_denied"), "{message}");
        assert!(message.contains("declined"), "{message}");
    }

    /// state 的三种结局：一致、不一致、根本没带。
    ///
    /// 只测「一致就放过」的话，把 `Some(seen) if seen == expected` 改成 `Some(_) => Ok(())`
    /// 也能过——而那正是「接受任意伪造回调」的那一步。
    #[test]
    fn state_must_be_present_and_match() {
        let good = parse_callback("/?code=C&state=EXPECTED");
        assert!(check_state(&good, "EXPECTED").is_ok());

        let stale = parse_callback("/?code=C&state=OLD");
        let err = check_state(&stale, "EXPECTED").expect_err("mismatch must fail");
        assert!(err.to_string().contains("stale consent tab"), "{err}");

        let absent = parse_callback("/?code=C");
        let err = check_state(&absent, "EXPECTED").expect_err("missing state must fail");
        assert!(err.to_string().contains("no state"), "{err}");
    }

    #[test]
    fn percent_encoding_round_trips_the_values_we_put_in_queries() {
        for value in [
            SCOPE,
            "http://localhost:8765",
            "ya29.a0AfH6SM...",
            "a b+c%d",
        ] {
            assert_eq!(decode(&encode(value)), value, "{value}");
        }
        // `+` 必须被转义：query 里它是空格，而 token 里它可能出现。
        assert!(encode("a+b").contains('%'));
        assert_eq!(decode("a+b"), "a b");
        // 非法的 `%zz` 要原样留下，不能 panic 也不能吞掉后面的字节。
        assert_eq!(decode("100%zz"), "100%zz");
        // `%` 后面是非 ASCII：按字符索引切片会 panic 在 UTF-8 序列中间。
        assert_eq!(decode("%中"), "%中", "粘来的 URL 不保证是 ASCII");
    }

    /// form body 的编码同样不能漏 `+`：refresh_token 里出现 `+` 时，不转义会被
    /// Google 解成空格，换来一句读不懂的 `invalid_grant`。
    #[test]
    fn form_body_encodes_every_token_character() {
        let body = form_body(&[("refresh_token", "1//a+b c&d=e")]);
        assert_eq!(body, "refresh_token=1%2F%2Fa%2Bb%20c%26d%3De");
        assert_eq!(body.matches('&').count(), 0, "值里的 & 不能当分隔符");
    }

    /// state 每次不同：同一个进程里连跑两次 `auth` 不能共用一个 state，否则
    /// 「上一轮残留标签页的回调」会被当成这一轮的。
    #[test]
    fn state_is_not_repeatable() {
        assert_ne!(new_state(), new_state());
        assert!(new_state().contains('-'));
        // 同一时钟 tick 内连调也必须各不相同：macOS 上 SystemTime 可能重复。
        let states: std::collections::HashSet<String> = (0..256).map(|_| new_state()).collect();
        assert_eq!(states.len(), 256);
    }

    /// JSON 转义是写盘前唯一的形状检查。
    #[test]
    fn token_escaping_keeps_the_file_parsable() {
        for token in [
            "plain",
            "with\"quote",
            "back\\slash",
            "tab\tnewline\n",
            "中文",
        ] {
            let json = format!("{{\"refresh_token\":\"{}\"}}", escape_json(token));
            let value: Value = serde_json::from_str(&json).expect("escaped token must parse");
            assert_eq!(value["refresh_token"].as_str().unwrap(), token);
        }
    }

    #[test]
    fn the_token_file_hangs_off_home_not_the_cwd() {
        let path = token_file_under("/Users/tester");
        assert_eq!(
            path,
            PathBuf::from("/Users/tester/.config/moonpub/youtube-oauth.json")
        );
        // 真实 `HOME` 的解析结果必须与 `token_file_under` 一致，不能两处各拼一份。
        assert!(token_file().ends_with(".config/moonpub/youtube-oauth.json"));
    }

    /// 坏掉的令牌文件当「没有文件」，不能让 `status` 直接崩。
    #[test]
    fn an_unparsable_token_file_reads_as_absent() {
        let path = unique_path("bad");
        std::fs::write(&path, "{ not json").expect("write");
        assert_eq!(read_token_file(&path), None);

        std::fs::write(&path, r#"{"refresh_token":"  "}"#).expect("write");
        assert_eq!(read_token_file(&path), None, "空白 token 不算凭据");

        std::fs::write(&path, r#"{"other":"x"}"#).expect("write");
        assert_eq!(read_token_file(&path), None);

        std::fs::write(&path, r#"{"refresh_token":"ok"}"#).expect("write");
        assert_eq!(read_token_file(&path).as_deref(), Some("ok"));

        std::fs::remove_file(&path).ok();
    }

    /// 保存要能原样读回来，且文件权限是 600。
    ///
    /// 权限断言只在 unix 上做：Windows 的 ACL 模型不同，`mode()` 不等价。
    #[test]
    fn saved_token_file_round_trips_at_mode_600() {
        let path = unique_path("save");
        save_refresh_token_at(&path, "1//quote\"inside").expect("save creates parents too");
        assert_eq!(read_token_file(&path).as_deref(), Some("1//quote\"inside"));

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).expect("meta").permissions().mode();
            assert_eq!(mode & 0o777, 0o600, "凭据文件对其他用户可读：{mode:o}");
        }

        // 覆盖写：第二次 auth 不该留下第一轮的尾巴。
        save_refresh_token_at(&path, "1//second").expect("rewrite");
        assert_eq!(read_token_file(&path).as_deref(), Some("1//second"));

        std::fs::remove_dir_all(path.parent().expect("parent")).ok();
    }

    /// 每个测试用独立的临时文件：并发跑时不能互相覆盖（这正是本模块不碰 `HOME` 的原因）。
    fn unique_path(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "moonpub-youtube-auth-{tag}-{}-{}",
            std::process::id(),
            new_state()
        ));
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir.join("youtube-oauth.json")
    }

    // ── OAuth 端点的本地 mock ─────────────────────────────────────────────
    //
    // [`OAuth::with_base`] 存在的理由就是这几条：整条刷新链必须能在不真连 Google 的前提下
    // 跑通。与 `bili::client` 同一套纪律：`accept()` 与读都带超时——挂住比红更糟，红会
    // 指出哪一步错了，挂住只把变异测试里**已经抓住的**变异体误记成 Timeout。
    // 不复用 api.rs 那份 mock：跨文件共享测试夹具会让「一处改动」变成另一处的隐性破坏，
    // 而这里要的是请求体，那里要的是状态码与跳转。

    const ACCEPT_TIMEOUT: Duration = Duration::from_secs(5);

    fn accept_within(listener: &TcpListener, within: Duration) -> Option<std::net::TcpStream> {
        let _ = listener.set_nonblocking(true);
        let deadline = std::time::Instant::now() + within;
        loop {
            match listener.accept() {
                Ok((stream, _)) => {
                    // 必须摸回阻塞：macOS/BSD 的 `accept()` 会继承监听口的 O_NONBLOCK，
                    // 否则「读完整一个请求」会退化成「读到算一个」，间歇性假失败。
                    // 理由见 `youtube::api` 同名函数里的注释与 `bili::client::accept_within`。
                    let _ = stream.set_nonblocking(false);
                    return Some(stream);
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    if std::time::Instant::now() >= deadline {
                        return None;
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
                Err(_) => return None,
            }
        }
    }

    /// 收完整一个请求（header + `Content-Length` 承诺的 body）再交回原文。
    ///
    /// 必须读干净才关连接：否则服务端 close 时接收队列里还有未读字节，内核发 RST，
    /// 客户端随后的读随机失败（macOS 上是 `EINVAL`）。
    fn read_full_request(stream: &mut std::net::TcpStream) -> String {
        let mut buf: Vec<u8> = Vec::new();
        let mut chunk = [0_u8; 1024];
        let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
        loop {
            if let Some(end) = find_sub(&buf, b"\r\n\r\n")
                && buf.len() >= end + 4 + header_value(&buf[..end]).unwrap_or(0)
            {
                break;
            }
            match stream.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(read) => buf.extend_from_slice(&chunk[..read]),
            }
        }
        String::from_utf8_lossy(&buf).into_owned()
    }

    fn find_sub(hay: &[u8], needle: &[u8]) -> Option<usize> {
        hay.windows(needle.len())
            .position(|window| window == needle)
    }

    /// 只在 header 区找 `Content-Length`，冒号后的空白必须跳过去。
    fn header_value(headers: &[u8]) -> Option<usize> {
        let lowered = headers.to_ascii_lowercase();
        let key = b"content-length:";
        let mut at = find_sub(&lowered, key)? + key.len();
        while matches!(lowered.get(at), Some(b' ') | Some(b'\t')) {
            at += 1;
        }
        let start = at;
        let mut end = start;
        while matches!(lowered.get(end), Some(byte) if byte.is_ascii_digit()) {
            end += 1;
        }
        if end == start {
            return None;
        }
        std::str::from_utf8(&lowered[start..end]).ok()?.parse().ok()
    }

    /// 服务一次 `POST /token`，并把收到的原始报文记下来。
    fn mock_token(
        status: u16,
        body: &str,
    ) -> (String, thread::JoinHandle<()>, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&seen);
        let body = body.to_owned();
        let handle = thread::spawn(move || {
            let Some(mut stream) = accept_within(&listener, ACCEPT_TIMEOUT) else {
                panic!("等不到 /token 的请求");
            };
            let request = read_full_request(&mut stream);
            log.lock().expect("log").push(request);
            let reason = match status {
                200 => "OK",
                400 => "Bad Request",
                _ => "Unknown",
            };
            let response = format!(
                "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
            let _ = stream.shutdown(std::net::Shutdown::Write);
            // 把客户端剩下的字节吸干，别让它撞在已关闭的 socket 上。
            let mut sink = [0_u8; 1024];
            while let Ok(read) = stream.read(&mut sink) {
                if read == 0 {
                    break;
                }
            }
        });
        (format!("http://{addr}"), handle, seen)
    }

    fn creds() -> Credentials {
        Credentials {
            client_id: "cid-1234".to_owned(),
            client_secret: "GOCSPX-secret".to_owned(),
            refresh_token: "1//REFRESH-VALUE".to_owned(),
            source: TokenSource::Env,
        }
    }

    /// 凭据走 body 不走 query：这是本模块选 form POST 的唯一理由，必须有人守着。
    #[test]
    fn refresh_puts_the_credentials_in_the_body_never_the_url() {
        let (base, handle, seen) = mock_token(
            200,
            r#"{"access_token":"  ya29.a0REAL  ","expires_in":3599}"#,
        );
        // 走 `Credentials::access_token` 而不是直接 `oauth.refresh`：真实调用点用的是前者。
        let token = creds()
            .access_token(&OAuth::with_base(&base))
            .expect("refresh");
        assert_eq!(token, "ya29.a0REAL", "两端空白不该带进 Authorization 头");

        handle.join().expect("mock");
        let request = seen.lock().expect("log").join("\n");
        let line = request.lines().next().unwrap_or_default();
        assert!(line.starts_with("POST /token "), "端点不对：{line}");
        assert!(
            !line.contains("REFRESH-VALUE") && !line.contains("GOCSPX"),
            "凭据出现在请求行（query）里：{line}"
        );
        assert!(request.contains("grant_type=refresh_token"), "{request}");
        assert!(
            request.contains("refresh_token=1%2F%2FREFRESH-VALUE"),
            "{request}"
        );
        assert!(request.contains("client_secret=GOCSPX-secret"), "{request}");
        assert!(
            request
                .to_ascii_lowercase()
                .contains("content-type: application/x-www-form-urlencoded"),
            "{request}"
        );
    }

    /// 非 2xx：能指路的是 `error` 字段，而且这条报错里不能出现凭据值。
    #[test]
    fn an_http_failure_names_the_grant_error_and_leaves_the_token_out() {
        let (base, handle, _) = mock_token(
            400,
            r#"{"error":"invalid_grant","error_description":"Bad Request"}"#,
        );
        let error = creds()
            .access_token(&OAuth::with_base(&base))
            .expect_err("400 must not read as a token");

        let message = error.to_string();
        assert!(message.contains("invalid_grant"), "{message}");
        // 端点要在（`/token`），query 不许在；`path_of` 保留 host，所以不断言整个前缀。
        assert!(message.contains("POST"), "要说清是哪个方法：{message}");
        assert!(message.contains("/token"), "{message}");
        assert!(
            !message.contains("REFRESH-VALUE") && !message.contains("GOCSPX"),
            "报错里泄漏凭据：{message}"
        );
        handle.join().expect("mock");
    }

    /// 200 但回的是页面：登录墙 / 门户 / 代理篡改，与「授权被拒」处置完全不同。
    #[test]
    fn a_login_page_where_a_token_should_be_is_named_as_markup() {
        let (base, handle, _) = mock_token(
            200,
            r#"<html><body>sign in <a href="https://x?refresh_token=1//REFRESH-VALUE">go</a></body></html>"#,
        );
        let error = creds()
            .access_token(&OAuth::with_base(&base))
            .expect_err("markup is not a token response");

        let message = error.to_string();
        assert!(message.contains("HTML/XML page"), "{message}");
        assert!(
            !message.contains("REFRESH-VALUE"),
            "报错里泄漏凭据：{message}"
        );
        handle.join().expect("mock");
    }

    /// 2xx 但缺 `access_token`：这是「端点形状变了」，不能让人以为是权限问题去重跑 auth。
    #[test]
    fn a_response_without_an_access_token_blames_the_shape_not_the_user() {
        let (base, handle, _) = mock_token(200, r#"{"expires_in":3599,"token_type":"Bearer"}"#);
        let error = creds()
            .access_token(&OAuth::with_base(&base))
            .expect_err("no access_token, no upload");

        assert!(error.to_string().contains("shape changed"), "{error}");
        handle.join().expect("mock");
    }

    /// 授权码换令牌（`moonpub youtube auth` 的最后一步）：grant_type 与 redirect_uri
    /// 必须与起授权页时登记的一致，否则 Google 回 `redirect_uri_mismatch`。
    #[test]
    fn exchange_sends_the_authorization_code_grant() {
        let (base, handle, seen) = mock_token(
            200,
            r#"{"access_token":"ya29","refresh_token":"1//fresh","expires_in":3599}"#,
        );
        let value = OAuth::with_base(&base)
            .exchange(
                "cid-1234",
                "GOCSPX-secret",
                "4/CODE-VALUE",
                "http://localhost:8765",
            )
            .expect("exchange");
        assert_eq!(value["refresh_token"], "1//fresh");

        handle.join().expect("mock");
        let request = seen.lock().expect("log").join("\n");
        assert!(
            request.contains("grant_type=authorization_code"),
            "{request}"
        );
        assert!(request.contains("code=4%2FCODE-VALUE"), "{request}");
        assert!(
            request.contains("redirect_uri=http%3A%2F%2Flocalhost%3A8765"),
            "redirect_uri 必须原样送回去：{request}"
        );
    }

    /// 回调请求行可能在 accept 之后才到（浏览器先建连，再把请求写进来）。
    ///
    /// macOS 上 nonblocking listener accept 出的 socket 会继承 O_NONBLOCK：
    /// 旧实现在这里读到 WouldBlock、返回空串，回调解码拿不到 code/state。
    #[test]
    fn wait_for_callback_reads_a_request_that_arrives_after_accept() {
        let probe = std::net::TcpListener::bind("127.0.0.1:0").expect("pick port");
        let port = probe.local_addr().expect("addr").port();
        drop(probe);

        let client = thread::spawn(move || {
            let deadline = std::time::Instant::now() + Duration::from_secs(3);
            let mut stream = loop {
                match std::net::TcpStream::connect(("127.0.0.1", port)) {
                    Ok(stream) => break stream,
                    Err(_) if std::time::Instant::now() < deadline => {
                        thread::sleep(Duration::from_millis(20));
                    }
                    Err(error) => panic!("connect callback listener: {error}"),
                }
            };
            // 让 accept 落在请求字节到达之前，重现「先建连、后发请求」的时序。
            thread::sleep(Duration::from_millis(300));
            stream
                .write_all(b"GET /?code=CODE123&state=XYZ HTTP/1.1\r\nHost: localhost\r\n\r\n")
                .expect("write callback request");
            stream.flush().expect("flush callback request");
        });

        let line = wait_for_callback(port, Duration::from_secs(5)).expect("callback");
        client.join().expect("client");
        assert_eq!(line, "GET /?code=CODE123&state=XYZ HTTP/1.1");
    }
}
