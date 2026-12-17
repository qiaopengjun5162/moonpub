//! B 站 Web 接口客户端。
//!
//! 只做三件事：带 wbi 签名发请求、剥响应外壳、把「假成功」变成错误。
//! 不缓存业务数据、不重试、不并发——频率控制交给调用方，这里只保证
//! **单次请求的失败一定看得见**。
//!
//! 出站统一走 [`crate::http_client`]，不自己拼 agent：`src/` 里除
//! `http_client` 外不许出现 `ureq::`（`tests/http_policy.rs` 守着），而且代理
//! 策略必须和微信/封面/AI 是同一份，否则「配了代理却有一条路直连」这种问题
//! 没法查。

use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;

use crate::error::AppError;
use crate::http_client;

use super::auth::BiliAccount;
use super::wbi::{WbiKeys, signed_query};

const DEFAULT_BASE: &str = "https://api.bilibili.com";

/// 创作中心域。账号数据在 `member.bilibili.com` 而不是 `api.bilibili.com`，
/// 两套域的鉴权方式相同但路径不通用。
const MEMBER_BASE: &str = "https://member.bilibili.com";

/// 与浏览器一致的 UA。缺 UA 或带明显脚本特征会被 -412 拦掉。
const USER_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 \
                          (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36";

/// 主站首页。`api.bilibili.com` 上的公开只读请求用它，实测可通。
const REFERER_HOME: &str = "https://www.bilibili.com/";

/// 创作中心的同源 Referer。
///
/// 依据等级必须说清楚，别当结论用：biliup（被大量用户真实投稿验证过的实现）
/// 整条 web 投稿链路**根本不设 Referer**；nuko777/bilibili-mcp 的一手说明只覆盖
/// 「视频评论」（首页 Referer 会被判低信任进入 `state=17`）。「member 域给 member
/// Referer」是按真实浏览器行为推的——**没有一手文档依据，也没有真实账号验证**，
/// 而它改的正是尚未跑通的写链路。
const REFERER_MEMBER: &str = "https://member.bilibili.com/";

/// 风控指纹端点。公开：无需登录、无需 Referer（2026-12-12 curl 实测，带与不带
/// Referer 都回 `code: 0`）。
const FINGERPRINT_PATH: &str = "/x/frontend/finger/spi";

/// 指纹复用时长。CLI 是短进程，这个 TTL 实际只保证「一次运行只取一次」；
/// 留着是因为 `moonpub-mcp` 是长驻的。
const FINGERPRINT_TTL_SECS: u64 = 3600;

/// 取指纹**失败**后的静默期。比成功 TTL 短得多：spi 偶发抽风不该让一个长驻
/// 进程接下来一小时都不带指纹；但也不能是 0——失败后每个请求都重打一次 spi，
/// 就是把「可选加固」变成「请求量翻倍」。
const FINGERPRINT_FAILURE_TTL_SECS: u64 = 60;

/// 只读 GET 撞上这些码时换指纹 + 刷口令重试一次。
///
/// 写请求不在此列：重试一次 `add/v3` 可能多投一篇稿，「重试」在写链路上不是
/// 免费的。
const RISK_CODES: [i64; 2] = [-352, -403];

/// 这次失败是不是风控码。
///
/// 抽成函数不是为了少写几个字：判据写在 [`BiliClient::signed_get_referring`] 里的时候，
/// 它只能靠「真的发一轮请求」来测，而变异测试实测 `RISK_CODES` 少一个元素、或者把负号
/// 删掉之后，没有一条测试会红（2026-12-13：`-403` 那条存活）。两个码都必须在表里。
fn is_risk_code(code: i64) -> bool {
    RISK_CODES.contains(&code)
}

/// 风控指纹（buvid3 / buvid4）。
///
/// **不是登录凭据**：不登录也能拿、不代表任何身份，只是让请求更像一次真实
/// 浏览器会话。所以公开只读带上它不违反「公开只读不读 `BILI_COOKIE`」。
#[derive(Clone)]
struct Fingerprint {
    buvid3: String,
    buvid4: String,
}

impl Fingerprint {
    fn cookie_header(&self) -> String {
        format!("buvid3={}; buvid4={}", self.buvid3, self.buvid4)
    }
}

/// 指纹缓存位。**失败也要记时间**，否则 spi 一挂，每个请求都会多发一次注定
/// 失败的请求。
#[derive(Default)]
struct FingerprintSlot {
    value: Option<Fingerprint>,
    attempted_at: u64,
}

pub(crate) struct BiliClient {
    base: String,
    account: Option<BiliAccount>,
    keys: Option<WbiKeys>,
    /// 指纹要能被 `-352` 作废重取，而 GET 通道是 `&self`，所以放在锁里。
    fingerprint: Mutex<FingerprintSlot>,
}

impl BiliClient {
    pub(crate) fn new(account: Option<BiliAccount>) -> Self {
        Self {
            base: DEFAULT_BASE.to_owned(),
            account,
            keys: None,
            fingerprint: Mutex::new(FingerprintSlot::default()),
        }
    }

    /// 指向自定义 base（测试用本地 mock server）。
    ///
    /// loopback 不会被代理（见 `http_client::is_loopback_url`），所以测试在
    /// 配了 `HTTPS_PROXY` 的机器上也是绿的。
    ///
    /// `pub(crate)`：`image_post` 的端到端测试也要把这两步打向本地 mock。
    #[cfg(test)]
    pub(crate) fn with_base(base: &str, account: Option<BiliAccount>) -> Self {
        Self {
            base: base.trim_end_matches('/').to_owned(),
            account,
            keys: None,
            fingerprint: Mutex::new(FingerprintSlot::default()),
        }
    }

    /// 接口根。
    ///
    /// 写通道（`image_post`）也从这里取，不再各模块另立一个 `https://api.bilibili.com`
    /// 常量——同一份 base 定义两遍，改了一处另一处不会跟。
    pub(crate) fn base(&self) -> &str {
        &self.base
    }

    // ── 风控指纹 ────────────────────────────────────────────────────────────
    //
    // 加固，不是修复：现在不带指纹的公开只读请求实测能跑通，biliup 更是直接本地
    // 随机生成一个假 buvid 就能投稿。所以拿不到指纹时**软失败**——让「spi 挂了」
    // 把整个命令拖死，是拿一个可选优化换一个新故障点。

    /// 取（或复用）指纹的 Cookie 头；拿不到返回 `None`。
    fn fingerprint_cookie(&self) -> Option<String> {
        let mut slot = self.fingerprint.lock().ok()?;
        let now = now_secs();
        let ttl = if slot.value.is_some() {
            FINGERPRINT_TTL_SECS
        } else {
            FINGERPRINT_FAILURE_TTL_SECS
        };
        if within_ttl(now, slot.attempted_at, ttl) {
            return slot.value.as_ref().map(Fingerprint::cookie_header);
        }
        slot.attempted_at = now;
        slot.value = self.fetch_fingerprint().ok();
        slot.value.as_ref().map(Fingerprint::cookie_header)
    }

    /// 作废指纹（连同失败静默期），让下一个请求重新取一个。
    fn invalidate_fingerprint(&self) {
        if let Ok(mut slot) = self.fingerprint.lock() {
            *slot = FingerprintSlot::default();
        }
    }

    /// 裸请求 `spi`。
    ///
    /// 刻意**不**走 [`Self::get_raw_on`]：那条路会带指纹，自己调自己会死循环。
    fn fetch_fingerprint(&self) -> Result<Fingerprint, AppError> {
        let url = format!("{}{FINGERPRINT_PATH}", self.base);
        let agent = http_client::agent_for(&url)?;
        let response = agent
            .get(&url)
            .set("User-Agent", USER_AGENT)
            .set("Referer", REFERER_HOME)
            .set("Accept", "application/json")
            .call()
            .map_err(|source| AppError::BiliApi {
                code: 0,
                message: format!(
                    "fingerprint request failed: {}",
                    http_client::error_text(&source)
                ),
                voucher: false,
            })?;
        let body = response.into_string().map_err(|source| AppError::BiliApi {
            code: 0,
            message: format!("cannot read fingerprint response: {source}"),
            voucher: false,
        })?;

        let value: Value = serde_json::from_str(&body)
            .map_err(|source| not_json_response("fingerprint response", &body, &source))?;
        let buvid3 = value.pointer("/data/b_3").and_then(Value::as_str);
        let buvid4 = value.pointer("/data/b_4").and_then(Value::as_str);
        fingerprint_from(buvid3, buvid4, &body)
    }

    /// 拉 `nav` 刷新 wbi 口令。
    ///
    /// `nav` 未登录时返回 `code: -101`，但 `data.wbi_img` **照样存在**——口令是
    /// 全站统一的，和登录态无关。所以这里不能按错误码拒绝，否则未登录用户连
    /// 公开搜索都用不了。
    pub(crate) fn refresh_keys(&mut self) -> Result<(), AppError> {
        let body = self.get_raw("/x/web-interface/nav", None)?;
        let value: Value = serde_json::from_str(&body)
            .map_err(|source| not_json_response("nav response", &body, &source))?;

        let wbi = value
            .pointer("/data/wbi_img")
            .ok_or_else(|| AppError::BiliApi {
                code: 0,
                message: "nav response has no data.wbi_img — the endpoint shape changed".to_owned(),
                voucher: false,
            })?;
        let img_url = wbi.get("img_url").and_then(Value::as_str).unwrap_or("");
        let sub_url = wbi.get("sub_url").and_then(Value::as_str).unwrap_or("");

        self.keys = WbiKeys::from_nav_urls(img_url, sub_url);
        if self.keys.is_none() {
            return Err(AppError::BiliApi {
                code: 0,
                message: format!(
                    "cannot derive wbi keys from nav urls: img={img_url:?} sub={sub_url:?}"
                ),
                voucher: false,
            });
        }
        Ok(())
    }

    /// 带签名请求一个端点，返回剥掉外壳的 `data`。
    pub(crate) fn signed_get(
        &mut self,
        path: &str,
        params: &[(String, String)],
    ) -> Result<Value, AppError> {
        let base = self.base.clone();
        self.signed_get_on(&base, path, params)
    }

    /// 同 [`Self::signed_get`]，但指定域。
    ///
    /// 账号数据在 `member.bilibili.com`，与公开接口不同域；签名与鉴权方式相同。
    pub(crate) fn signed_get_on(
        &mut self,
        base: &str,
        path: &str,
        params: &[(String, String)],
    ) -> Result<Value, AppError> {
        self.signed_get_referring(base, path, params, None)
    }

    /// 带指定 Referer 的签名 GET；`None` 时按目标域推导。
    ///
    /// 口令缺失时先刷一次；拿到 `v_voucher` 时再刷一次并重试——口令每日更替，
    /// 跨天后的第一个请求必然失败，重试一次比让用户手动重跑友好。
    ///
    /// 风控码（`-352` / `-403`）同样只重试一次：换指纹 + 刷口令。**重试只存在于
    /// 这条只读 GET 通道**：写通道没有重试，因为重发一次 `add/v3` 可能多投一篇稿。
    fn signed_get_referring(
        &mut self,
        base: &str,
        path: &str,
        params: &[(String, String)],
        referer: Option<&str>,
    ) -> Result<Value, AppError> {
        if self.keys.is_none() {
            self.refresh_keys()?;
        }

        match self.signed_get_once(base, path, params, referer) {
            Err(AppError::BiliApi { voucher: true, .. }) => {
                self.keys = None;
                self.refresh_keys()?;
                self.signed_get_once(base, path, params, referer)
            }
            Err(AppError::BiliApi { code, .. }) if is_risk_code(code) => {
                self.invalidate_fingerprint();
                self.keys = None;
                self.refresh_keys()?;
                self.signed_get_once(base, path, params, referer)
            }
            other => other,
        }
    }

    fn signed_get_once(
        &self,
        base: &str,
        path: &str,
        params: &[(String, String)],
        referer: Option<&str>,
    ) -> Result<Value, AppError> {
        let keys = self.keys.as_ref().ok_or_else(|| AppError::BiliApi {
            code: 0,
            message: "wbi keys are not loaded".to_owned(),
            voucher: false,
        })?;
        let query = signed_query(params, keys, now_secs()).ok_or_else(|| AppError::BiliApi {
            code: 0,
            message: "wbi keys are malformed (too short or non-ASCII)".to_owned(),
            voucher: false,
        })?;
        let body = self.get_raw_on(base, path, Some(&query), referer)?;
        unwrap_envelope(&body)
    }

    fn get_raw(&self, path: &str, query: Option<&str>) -> Result<String, AppError> {
        self.get_raw_on(&self.base, path, query, None)
    }

    fn get_raw_on(
        &self,
        base: &str,
        path: &str,
        query: Option<&str>,
        referer: Option<&str>,
    ) -> Result<String, AppError> {
        let url = url_with_query(base, path, query);

        let agent = http_client::agent_for(&url)?;
        let mut request = agent
            .get(&url)
            .set("User-Agent", USER_AGENT)
            .set("Referer", referer.unwrap_or_else(|| referer_for(&url)))
            .set("Accept", "application/json");
        match &self.account {
            Some(account) => request = request.set("Cookie", &account.cookie_header()),
            // 公开只读：只带风控指纹，**绝不带登录 Cookie**。登录态请求的 Cookie
            // 已经带着用户浏览器自己的 buvid3/buvid4，再混进 spi 取的会不自洽。
            None => {
                if let Some(cookie) = self.fingerprint_cookie() {
                    request = request.set("Cookie", &cookie);
                }
            }
        }

        let response = request.call().map_err(|source| AppError::BiliApi {
            code: 0,
            message: format!(
                "request to {path} failed: {}",
                http_client::error_text(&source)
            ),
            voucher: false,
        })?;
        response.into_string().map_err(|source| AppError::BiliApi {
            code: 0,
            message: format!("cannot read response body from {path}: {source}"),
            voucher: false,
        })
    }

    /// 搜索视频。`search_type=video` 走 wbi 鉴权。
    pub(crate) fn search_video(&mut self, keyword: &str, page: u32) -> Result<Value, AppError> {
        self.signed_get(
            "/x/web-interface/wbi/search/type",
            &[
                ("search_type".to_owned(), "video".to_owned()),
                ("keyword".to_owned(), keyword.to_owned()),
                ("page".to_owned(), page.to_string()),
            ],
        )
    }

    /// 综合热门榜。
    pub(crate) fn popular(&mut self, page: u32, size: u32) -> Result<Value, AppError> {
        self.signed_get(
            "/x/web-interface/popular",
            &[
                ("pn".to_owned(), page.to_string()),
                ("ps".to_owned(), size.to_string()),
            ],
        )
    }

    /// 视频详情。`bvid` 与 `aid` 二选一，这里只收 `bvid`——它是用户手上唯一
    /// 能直接复制的东西。
    ///
    /// Referer 用视频页而不是首页：nuko777/bilibili-mcp 的一手说明是「评论用
    /// 首页 Referer 会被判低信任（`state=17`）」。详情接口是否同判据**没有证据**，
    /// 照做只是因为真实浏览器访问视频页时发的请求带的就是这个值。
    pub(crate) fn video_view(&mut self, bvid: &str) -> Result<Value, AppError> {
        let referer = format!("{REFERER_HOME}video/{bvid}");
        let base = self.base.clone();
        self.signed_get_referring(
            &base,
            "/x/web-interface/view",
            &[("bvid".to_owned(), bvid.to_owned())],
            Some(&referer),
        )
    }

    /// 播放器信息（含字幕轨列表）。
    ///
    /// 端点与参数形状来自 `qishuai6/bilibili-summarizer`（MIT，2026-10 的纯前端
    /// Chrome 扩展实现）：`/x/player/wbi/v2` 必须带 wbi 签名，不签名常返回空字幕
    /// 或 `-352`。**依据等级**：一手来源是一个第三方实现，**不是官方文档**，也没有
    /// 在真实账号上验证过。
    ///
    /// Referer 用视频页：参考实现在视频页里发这个请求，浏览器自然带的就是视频页。
    /// 这是按真实浏览器行为推的，**没有一手依据**——和 [`Self::video_view`] 同一条
    /// 纪律，别把它当结论。
    pub(crate) fn player_subtitles(&mut self, bvid: &str, cid: i64) -> Result<Value, AppError> {
        let referer = format!("{REFERER_HOME}video/{bvid}");
        let base = self.base.clone();
        self.signed_get_referring(
            &base,
            "/x/player/wbi/v2",
            &[
                ("bvid".to_owned(), bvid.to_owned()),
                ("cid".to_owned(), cid.to_string()),
            ],
            Some(&referer),
        )
    }

    /// 账号是否已登录（`nav` 的 `isLogin`）。未登录返回 `Ok(false)` 而不是错误：
    /// 「没登录」是一个可继续的状态，不是一次失败。
    pub(crate) fn is_logged_in(&mut self) -> Result<bool, AppError> {
        let body = self.get_raw("/x/web-interface/nav", None)?;
        let value: Value = serde_json::from_str(&body)
            .map_err(|source| not_json_response("nav response", &body, &source))?;
        Ok(value
            .pointer("/data/isLogin")
            .and_then(Value::as_bool)
            .unwrap_or(false))
    }

    // ── 账号数据（`private-read`：只读自己的数据，不改任何状态）──────────────
    //
    // 全部在 `member.bilibili.com`。调用前必须带登录态，否则返回 -101。

    /// UP 主整体数据（粉丝、播放、获赞等）。
    pub(crate) fn up_stat(&mut self) -> Result<Value, AppError> {
        self.signed_get_on(MEMBER_BASE, "/x/web/index/stat", &[])
    }

    /// 视频数据趋势。
    pub(crate) fn video_trend(&mut self) -> Result<Value, AppError> {
        self.signed_get_on(MEMBER_BASE, "/x/web/data/pandect", &[])
    }

    /// 播放来源分布。
    pub(crate) fn play_source(&mut self) -> Result<Value, AppError> {
        self.signed_get_on(MEMBER_BASE, "/x/web/data/playsource", &[])
    }

    /// 专栏数据统计。
    pub(crate) fn article_stat(&mut self) -> Result<Value, AppError> {
        self.signed_get_on(MEMBER_BASE, "/x/web/data/article", &[])
    }

    /// 写操作前必须确认已登录。
    ///
    /// 没有登录态就发写请求，平台会回一个和原因无关的 -101，而用户看到的是
    /// 「发布失败」——这里把「你没登录」和「发布失败」分开。
    pub(crate) fn require_account(&self) -> Result<&BiliAccount, AppError> {
        self.account.as_ref().ok_or_else(|| AppError::BiliApi {
            code: -101,
            message: format!(
                "this action needs a logged-in bilibili session\n  set {} to the Cookie header from a logged-in bilibili.com tab",
                super::auth::COOKIE_ENV
            ),
            voucher: false,
        })
    }

    // ── 写通道 ────────────────────────────────────────────────────────────
    //
    // 只读端点全是 GET；投稿链路要 POST/PUT，而且**分两种凭据**：创作中心
    // （member.bilibili.com）带 Cookie，upos CDN 只带 `X-Upos-Auth`。把 Cookie
    // 发给 CDN 等于把 SESSDATA 交给一个不该拿到它的域，所以两条通道在这里就
    // 分开，不靠调用方记得别传。
    //
    // **写通道一个重试都没有**，包括 `get_url`（preupload 虽然是 GET，但它是
    // 投稿状态机的第一步）：重发 `add/v3` 可能多投一篇稿，而一个中途悄悄重试
    // 的状态机会让「哪一步成功过」再也说不清。风控码原样报给操作者。

    /// 带 Cookie 的普通 GET（preupload 就是这样一个不签名的 GET）。
    pub(crate) fn get_url(&self, url: &str) -> Result<String, AppError> {
        let agent = http_client::agent_for(url)?;
        let mut request = agent
            .get(url)
            .set("User-Agent", USER_AGENT)
            .set("Referer", referer_for(url))
            .set("Accept", "application/json");
        if let Some(account) = &self.account {
            request = request.set("Cookie", &account.cookie_header());
        }
        let response = request.call().map_err(|error| {
            let (status, body) = http_client::error_status_and_body(error);
            http_failure("GET", url, status, &body)
        })?;
        response.into_string().map_err(|source| AppError::BiliApi {
            code: 0,
            message: format!("cannot read response body from {}: {source}", redact(url)),
            voucher: false,
        })
    }

    /// **不带任何 Cookie** 的裸 GET。
    ///
    /// 给字幕文件用：它躺在 B 站的 CDN 上、不需要登录态。把 `SESSDATA` 发给一个
    /// 只需要公开内容的域，等于把凭据交给一个不该拿到它的域——和 upos 那条纪律
    /// 同一个道理，只是方向相反（upos 是只带 `X-Upos-Auth`，这里是啥都不带）。
    ///
    /// 也不带风控指纹：指纹是给 `api.bilibili.com` 的只读请求加固用的，CDN 上的
    /// 一个静态 JSON 不需要它，混进去只是多发一次 `spi`。
    pub(crate) fn get_url_anonymous(&self, url: &str) -> Result<String, AppError> {
        let agent = http_client::agent_for(url)?;
        let response = agent
            .get(url)
            .set("User-Agent", USER_AGENT)
            .set("Referer", REFERER_HOME)
            .set("Accept", "application/json")
            .call()
            .map_err(|error| {
                let (status, body) = http_client::error_status_and_body(error);
                http_failure("GET", url, status, &body)
            })?;
        response.into_string().map_err(|source| AppError::BiliApi {
            code: 0,
            message: format!("cannot read response body from {}: {source}", redact(url)),
            voucher: false,
        })
    }

    /// 表单 POST，带 Cookie（封面上传）。
    pub(crate) fn post_form(
        &self,
        url: &str,
        form: &[(String, String)],
    ) -> Result<String, AppError> {
        self.post_form_on(url, form, referer_for(url))
    }

    /// 同 [`Self::post_form`]，但 Referer 由调用方指定。
    ///
    /// 创作中心（`x/article/creative/*`）只认 `https://member.bilibili.com/`，
    /// 而常规 API 用的是首页 Referer；两个口径不能混，所以显式留一个入口。
    pub(crate) fn post_form_on(
        &self,
        url: &str,
        form: &[(String, String)],
        referer: &str,
    ) -> Result<String, AppError> {
        let agent = http_client::agent_for(url)?;
        let pairs: Vec<(&str, &str)> = form
            .iter()
            .map(|(key, value)| (key.as_str(), value.as_str()))
            .collect();
        let mut request = agent
            .post(url)
            .set("User-Agent", USER_AGENT)
            .set("Referer", referer);
        if let Some(account) = &self.account {
            request = request.set("Cookie", &account.cookie_header());
        }
        let response = request.send_form(&pairs).map_err(|error| {
            let (status, body) = http_client::error_status_and_body(error);
            http_failure("POST", url, status, &body)
        })?;
        response.into_string().map_err(|source| AppError::BiliApi {
            code: 0,
            message: format!("cannot read response body from {}: {source}", redact(url)),
            voucher: false,
        })
    }

    /// multipart/form-data POST，带 Cookie（图文动态上传图片）。
    ///
    /// ureq 2 没有 multipart 构造器，所以这里手写边界：字段段与文件段的头部
    /// 格式固定，文件段带 `filename` 与 `Content-Type`。**零重试**——它和
    /// [`Self::post_form`] 一样会改平台状态（把文件写进 B 站 CDN），重发一次
    /// 就是同一张图传两遍。
    ///
    /// `file` 是 `(字段名, 文件名, Content-Type, 字节)`；`None` 表示纯字段。
    pub(crate) fn post_multipart(
        &self,
        url: &str,
        fields: &[(String, String)],
        file: Option<(&str, &str, &str, &[u8])>,
    ) -> Result<String, AppError> {
        let boundary = format!("----moonpub{}", now_nanos());
        let mut body: Vec<u8> = Vec::new();
        for (key, value) in fields {
            body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
            body.extend_from_slice(
                format!("Content-Disposition: form-data; name=\"{key}\"\r\n\r\n").as_bytes(),
            );
            body.extend_from_slice(value.as_bytes());
            body.extend_from_slice(b"\r\n");
        }
        if let Some((field, filename, content_type, bytes)) = file {
            body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
            body.extend_from_slice(
                format!(
                    "Content-Disposition: form-data; name=\"{field}\"; filename=\"{}\"\r\n",
                    sanitize_filename(filename)
                )
                .as_bytes(),
            );
            body.extend_from_slice(format!("Content-Type: {content_type}\r\n\r\n").as_bytes());
            body.extend_from_slice(bytes);
            body.extend_from_slice(b"\r\n");
        }
        body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());

        let agent = http_client::agent_for(url)?;
        let mut request = agent
            .post(url)
            .set("User-Agent", USER_AGENT)
            .set("Referer", referer_for(url))
            .set(
                "Content-Type",
                &format!("multipart/form-data; boundary={boundary}"),
            );
        if let Some(account) = &self.account {
            request = request.set("Cookie", &account.cookie_header());
        }
        let response = request.send_bytes(&body).map_err(|error| {
            let (status, text) = http_client::error_status_and_body(error);
            http_failure("POST", url, status, &text)
        })?;
        response.into_string().map_err(|source| AppError::BiliApi {
            code: 0,
            message: format!("cannot read response body from {}: {source}", redact(url)),
            voucher: false,
        })
    }

    /// JSON POST，带 Cookie（稿件提交）。
    pub(crate) fn post_json(&self, url: &str, body: &Value) -> Result<String, AppError> {
        let agent = http_client::agent_for(url)?;
        let mut request = agent
            .post(url)
            .set("User-Agent", USER_AGENT)
            .set("Referer", referer_for(url));
        if let Some(account) = &self.account {
            request = request.set("Cookie", &account.cookie_header());
        }
        let response = request.send_json(body).map_err(|error| {
            let (status, text) = http_client::error_status_and_body(error);
            http_failure("POST", url, status, &text)
        })?;
        response.into_string().map_err(|source| AppError::BiliApi {
            code: 0,
            message: format!("cannot read response body from {}: {source}", redact(url)),
            voucher: false,
        })
    }

    /// upos POST，**只带 `X-Upos-Auth`、不带 Cookie**。
    ///
    /// `body` 为 `None` 表示空体（申请 `upload_id` 就是空体 POST）。
    pub(crate) fn upos_post(
        &self,
        url: &str,
        auth: &str,
        body: Option<&Value>,
        timeouts: http_client::Timeouts,
    ) -> Result<String, AppError> {
        let agent = http_client::agent_for_with(url, timeouts)?;
        let request = agent
            .post(url)
            .set("User-Agent", USER_AGENT)
            .set("Referer", referer_for(url))
            .set("X-Upos-Auth", auth);
        let response = match body {
            Some(value) => request.send_json(value),
            None => request.send_bytes(&[]),
        }
        .map_err(|error| {
            let (status, text) = http_client::error_status_and_body(error);
            http_failure("POST", url, status, &text)
        })?;
        response.into_string().map_err(|source| AppError::BiliApi {
            code: 0,
            message: format!("cannot read upos response from {}: {source}", redact(url)),
            voucher: false,
        })
    }

    /// upos 分片 PUT，**只带 `X-Upos-Auth`、不带 Cookie**。
    pub(crate) fn upos_put(
        &self,
        url: &str,
        auth: &str,
        body: &[u8],
        timeouts: http_client::Timeouts,
    ) -> Result<String, AppError> {
        let agent = http_client::agent_for_with(url, timeouts)?;
        let response = agent
            .put(url)
            .set("User-Agent", USER_AGENT)
            .set("Referer", referer_for(url))
            .set("X-Upos-Auth", auth)
            .set("Content-Length", &body.len().to_string())
            .send_bytes(body)
            .map_err(|error| {
                let (status, text) = http_client::error_status_and_body(error);
                http_failure("PUT", url, status, &text)
            })?;
        response.into_string().map_err(|source| AppError::BiliApi {
            code: 0,
            message: format!("cannot read upos response from {}: {source}", redact(url)),
            voucher: false,
        })
    }
}

/// 按目标域推导 Referer。
///
/// `member.bilibili.com` 给 member 首页，其余给主站首页。upos CDN（`*.bilivideo.com`）
/// 落在「其余」里是**沿用现状**：biliup 在 upos 上压根不设 Referer，我们没有依据
/// 给它发明一个值，就不去动那条未验证的链路。
fn referer_for(url: &str) -> &'static str {
    if url.starts_with(MEMBER_BASE) {
        REFERER_MEMBER
    } else {
        REFERER_HOME
    }
}

/// 错误信息里不能出现 query：投稿 URL 带 `csrf=`，upos URL 带 `auth`。
///
/// 只管**本模块自己拼进报错的那个 URL**。ureq 的 `Display` 另有一条通道——它会把
/// 完整 URL（含 query）写进错误串，所以那里走 [`http_client::error_text`]；服务端回
/// 的文本走 [`http_client::scrub_url_credentials`]。
fn redact(url: &str) -> &str {
    url.split('?').next().unwrap_or(url)
}

pub(crate) fn clip(text: &str, limit: usize) -> String {
    let mut out: String = text.chars().take(limit).collect();
    if text.chars().count() > limit {
        out.push('…');
    }
    out
}

/// 本该是 JSON 的响应体解析失败时造 `BiliApi`。
///
/// 两种成因的处置完全不同：JSON 本身坏了是接口形状变了（该改代码），服务端回了
/// 一页 HTML 是登录墙 / 限流页 / WAF 挑战页（该重新登录或等一等）。serde 对后者
/// 只会说「expected value at line 1 column 1」，操作者看不出该做哪一件事。
///
/// 只报形态，不猜成因，也不给处置建议——`error/v1` 的 `first_check` / `next_step`
/// 才是指路的地方。预览走 [`http_client::body_preview`]：折叠空白后按字符截断。
pub(crate) fn not_json_response(what: &str, body: &str, source: &serde_json::Error) -> AppError {
    let message = if http_client::response_body_is_markup(body) {
        format!(
            "{what} is not JSON: got an HTML/XML page (login wall, rate limit or WAF challenge): {}",
            http_client::scrub_url_credentials(&http_client::body_preview(body, 200))
        )
    } else {
        format!("{what} is not JSON: {source}")
    };
    AppError::BiliApi {
        code: 0,
        message,
        voucher: false,
    }
}

/// 把一次 HTTP 失败变成 `BiliApi`。
///
/// 上传链路的错误体是 B 站自己的 JSON（preupload 限流就是 `code: 601`），
/// 能解析就按业务码报——那个码才能告诉操作者「等一等」还是「参数错了」；
/// 解析不了才退回 HTTP 状态码 + 截断后的体。
fn http_failure(method: &str, url: &str, status: Option<u16>, body: &str) -> AppError {
    let parsed = serde_json::from_str::<Value>(body).ok().and_then(|value| {
        let code = value.get("code").and_then(Value::as_i64)?;
        let message = value
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        Some((code, message))
    });

    match parsed {
        Some((code, message)) => AppError::BiliApi {
            code,
            message: format!(
                "{method} {}: {}",
                redact(url),
                http_client::scrub_url_credentials(&message)
            ),
            voucher: false,
        },
        None => AppError::BiliApi {
            code: 0,
            message: format!(
                "{method} {} failed{}: {}",
                redact(url),
                status.map(|s| format!(" (HTTP {s})")).unwrap_or_default(),
                clip(&http_client::scrub_url_credentials(body), 400)
            ),
            voucher: false,
        },
    }
}

/// multipart 的 `filename` 里出现 `"` / `\r` / `\n` 会截断头部、甚至伪造出一个
/// 新字段。本地文件名偶尔真会带这些字符，所以统一换成 `_`。
fn sanitize_filename(name: &str) -> String {
    name.chars()
        .map(|c| {
            if matches!(c, '"' | '\r' | '\n' | '\\') {
                '_'
            } else {
                c
            }
        })
        .collect()
}

fn now_nanos() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or_default()
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// 缓存还在有效期内吗？**恰好到期就算过期**。
///
/// 判据原本写在 [`BiliClient::fingerprint_cookie`] 里，而那个函数要发网络请求才能跑
/// 到——变异测试实测 `<` 改成 `<=` 存活（2026-12-13）：恰好到期时继续用旧指纹，
/// 而「恰好到期」这件事在真实运行里几乎撞不上，没有测试会红。
///
/// `saturating_sub` 是有意的：时钟往回拨（NTP 校正）时差值归零，而不是回绕成一个
/// 天文数字把缓存永久作废。
fn within_ttl(now: u64, attempted_at: u64, ttl: u64) -> bool {
    now.saturating_sub(attempted_at) < ttl
}

/// 从 spi 响应里取出的两个 buvid 拼出指纹；缺字段或空串都算「没取到」。
///
/// 空串必须挡住：空 buvid 拼进 Cookie 头之后请求照样发得出去，上游把它当成一次
/// **没有**指纹的请求——于是「指纹没取到」被伪装成「指纹没用上」，而这两件事的处置
/// 完全不同（前者等一等，后者该去查为什么被风控）。
///
/// `body` 只用来在报错里给一段预览。抽成纯函数是因为原判据藏在一个必须发 HTTP 的
/// 函数里：变异测试实测「守卫改成 `true`」与「`&&` 改成 `||`」都存活。
fn fingerprint_from(
    buvid3: Option<&str>,
    buvid4: Option<&str>,
    body: &str,
) -> Result<Fingerprint, AppError> {
    match (buvid3, buvid4) {
        (Some(buvid3), Some(buvid4)) if !buvid3.is_empty() && !buvid4.is_empty() => {
            Ok(Fingerprint {
                buvid3: buvid3.to_owned(),
                buvid4: buvid4.to_owned(),
            })
        }
        _ => Err(AppError::BiliApi {
            code: 0,
            message: format!(
                "fingerprint response has no data.b_3 / data.b_4: {}",
                clip(body, 200)
            ),
            voucher: false,
        }),
    }
}

/// 拼请求 URL：空 query 等于没有 query。
///
/// 空 query 留下一个光秃秃的 `?` 会让请求行变成 `GET /path? HTTP/1.1`——多数服务端
/// 无感，但签名校验是按整条 URL 算的，多一个字符就是另一个签名。抽出来是因为
/// 判据原本藏在 [`BiliClient::get_raw_on`] 里（变异测试实测三个算子全存活）。
fn url_with_query(base: &str, path: &str, query: Option<&str>) -> String {
    match query {
        Some(query) if !query.is_empty() => format!("{base}{path}?{query}"),
        _ => format!("{base}{path}"),
    }
}

/// 剥掉 `{"code":..,"message":..,"data":{..}}` 外壳。
///
/// 三件事必须在这里做完，漏一件上层就会把失败当成「没数据」：
/// 1. 非 JSON → 错误；
/// 2. `code != 0` → 错误（保留原始 code）；
/// 3. `code == 0` 但 `data` 里只有 `v_voucher` → **也是错误**。这是 wbi 签名被
///    拒的形态，HTTP 200、业务码 0，看起来完全成功。
pub(crate) fn unwrap_envelope(body: &str) -> Result<Value, AppError> {
    let value: Value = serde_json::from_str(body)
        .map_err(|source| not_json_response("response", body, &source))?;

    let code = value.get("code").and_then(Value::as_i64).unwrap_or(0);
    let message = value
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let data = value.get("data");

    let voucher = data
        .and_then(|d| d.get("v_voucher"))
        .and_then(Value::as_str)
        .is_some_and(|v| !v.is_empty());
    if voucher {
        return Err(AppError::BiliApi {
            code,
            message: "wbi signature rejected (data carried v_voucher, not a payload)".to_owned(),
            voucher: true,
        });
    }

    if code != 0 {
        return Err(AppError::BiliApi {
            code,
            message,
            voucher: false,
        });
    }

    Ok(data.cloned().unwrap_or(Value::Null))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{ErrorKind, Read, Write};
    use std::net::{Shutdown, TcpListener};
    use std::sync::Arc;
    use std::thread;
    use std::time::{Duration, Instant};

    /// `http_failure` 的「解析不了」分支会把 `body` 原样截断后拼进报错，而传输层
    /// 失败时那个 `body` 位装的是 ureq 的错误文本——它带完整 URL（含 `csrf=`）。
    /// 自己拼的那个 URL 早就用 `redact` 去了 query，这条通道之前漏了。
    #[test]
    fn http_failure_never_echoes_credentials_from_the_error_body() {
        let url = "https://member.bilibili.com/x/vu/web/add/v3?t=1&csrf=BILI_JCT";
        let body = "https://member.bilibili.com/x/vu/web/add/v3?t=1&csrf=BILI_JCT: Network Error";

        let err = http_failure("POST", url, None, body);

        let message = err.to_string();
        assert!(!message.contains("BILI_JCT"), "{message}");
        assert!(message.contains("csrf=***"), "{message}");
        assert!(message.contains("/x/vu/web/add/v3"), "{message}");
    }

    /// 业务码分支的 `message` 同样来自服务端，不能原样存。
    ///
    /// 边界：脱敏只认 URL 上下文（`?` / `&` / `#` 之后的键值对），裸的
    /// `csrf=xxx` 写在句子里不动——见 `http_client::scrub_url_credentials` 的说明。
    #[test]
    fn http_failure_scrubs_the_business_message_too() {
        let err = http_failure(
            "POST",
            "https://member.bilibili.com/x/vu/web/add/v3",
            Some(400),
            r#"{"code":-400,"message":"rejected https://member.bilibili.com/x?csrf=LEAKED"}"#,
        );

        let message = err.to_string();
        assert!(message.contains("-400"), "{message}");
        assert!(!message.contains("LEAKED"), "{message}");
        assert!(message.contains("csrf=***"), "{message}");
    }

    /// 登录墙页面的预览里若带凭据 URL，同样不能原样进报错。
    #[test]
    fn not_json_response_scrubs_the_page_preview() {
        let body =
            "<html><body>请重新登录 https://api.bilibili.com/x?access_token=TOKEN</body></html>";
        let source = serde_json::from_str::<Value>(body).expect_err("HTML 不是 JSON");

        let message = not_json_response("nav response", body, &source).to_string();

        assert!(message.contains("HTML/XML page"), "{message}");
        assert!(!message.contains("TOKEN"), "{message}");
    }

    /// 写完响应后把接收缓冲区读干净再关连接。
    ///
    /// 不读就关是一个随机 flake：服务端 close 时接收队列里还堆着客户端发来的未读
    /// 字节（单次 `read` 常常只拿到请求头），内核会直接发 RST，客户端随后的读就失败
    /// （macOS 上是 `EINVAL` / code 22），表现为「同一个测试十次里挂一次」。
    /// 所以：写完 → 关写半边 → 读到 EOF 或超时为止，保证 close 时没有未读数据。
    fn respond(stream: &mut std::net::TcpStream, body: &str) {
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let _ = stream.write_all(response.as_bytes());
        let _ = stream.flush();
        let _ = stream.shutdown(Shutdown::Write);
        let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
        let mut sink = [0_u8; 4096];
        while let Ok(read) = stream.read(&mut sink) {
            if read == 0 {
                break;
            }
        }
    }

    /// 等一条请求最多等这么久。
    ///
    /// 挂住比红更糟：红会告诉你哪一步错了，挂住只告诉你「有什么东西不对劲」，还会
    /// 把变异测试里**已经被抓住的**变异体误记成 Timeout。2026-12-13 实测 13 个：
    /// 日志里全都已经有 FAIL，只是 mock 线程卡在 `accept()` 上把整轮拖到 120 秒上限。
    const ACCEPT_TIMEOUT: Duration = Duration::from_secs(5);

    /// 等一个连接，最多 [`ACCEPT_TIMEOUT`]；等不到就 panic。
    ///
    /// `accept()` 本身没有超时：被测代码少发一个请求（变异测试里几乎必然出现）时，
    /// mock 线程会永久阻塞，测试于是挂到工具的超时上限，而不是红在「少发了请求」上。
    fn accept_within(listener: &TcpListener, path: &str, within: Duration) -> std::net::TcpStream {
        listener.set_nonblocking(true).expect("nonblocking");
        let deadline = Instant::now() + within;
        loop {
            match listener.accept() {
                Ok((stream, _)) => {
                    stream.set_nonblocking(false).expect("blocking");
                    return stream;
                }
                Err(err) if err.kind() == ErrorKind::WouldBlock => {
                    assert!(
                        Instant::now() < deadline,
                        "等了 {within:?} 也没等到请求 {path}：被测代码少发了请求，或打到了别处"
                    );
                    thread::sleep(Duration::from_millis(10));
                }
                Err(err) => panic!("accept 失败（等 {path}）：{err}"),
            }
        }
    }

    /// 把一个 HTTP 请求**收完整**再交回文本：header 到齐、且 `Content-Length`
    /// 承诺的 body 也到齐，或者读超时 / 对端断开。
    ///
    /// 为什么不能只 `read` 一次：loopback 上 header 与 body 通常合在一个 segment
    /// 里，但高负载下会分开。旧写法读完第一段就写响应并关连接，随后到达的 body 落
    /// 在一个已关闭的 socket 上，内核用 RST 代替 FIN，连带丢掉客户端尚未读走的响应
    /// ——报出来就是 `Invalid argument (os error 22)` / `Connection reset by peer`。
    /// 不等 EOF 是因为 keep-alive 客户端根本不会关写入方向，那会死等；超时是兜底，
    /// 真超时了就返回已收到的部分，让上层那句路径断言去报可懂的错。
    fn read_request(stream: &mut std::net::TcpStream) -> String {
        let mut buf: Vec<u8> = Vec::new();
        let mut chunk = [0_u8; 1024];
        let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
        loop {
            if let Some(end) = find_sub(&buf, b"\r\n\r\n") {
                let need = content_length(&buf[..end]).unwrap_or(0);
                if buf.len() >= end + 4 + need {
                    break;
                }
            }
            match stream.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(n) => buf.extend_from_slice(&chunk[..n]),
            }
        }
        String::from_utf8_lossy(&buf).into_owned()
    }

    fn find_sub(hay: &[u8], needle: &[u8]) -> Option<usize> {
        hay.windows(needle.len()).position(|w| w == needle)
    }

    /// 只在 header 区里找，返回字节数。拿不到就当作 0（GET 请求本来就没 body）。
    /// 冒号后的空格必须跳过去：`Content-Length: 7` 不从第一个非空白字符开始，
    /// 就会把长度读成 0，于是「收完整」退化成「拿到 header 就走」——坑就在这。
    fn content_length(headers: &[u8]) -> Option<usize> {
        let lowered = headers.to_ascii_lowercase();
        let key = b"content-length:";
        let mut at = find_sub(&lowered, key)? + key.len();
        while matches!(lowered.get(at), Some(b' ') | Some(b'\t')) {
            at += 1;
        }
        let start = at;
        let mut end = start;
        while matches!(lowered.get(end), Some(c) if c.is_ascii_digit()) {
            end += 1;
        }
        if end == start {
            return None;
        }
        std::str::from_utf8(&lowered[start..end]).ok()?.parse().ok()
    }

    /// 起一个本地 mock：按请求行里的路径返回固定 body。
    ///
    /// 返回 `(base_url, handle)`，handle 必须 join，否则线程泄漏。
    fn mock(routes: Vec<(&'static str, &'static str)>) -> (String, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let handle = thread::spawn(move || {
            // 每个路由服务一次；顺序与调用顺序一致。
            for (path, body) in routes {
                let mut stream = accept_within(&listener, path, ACCEPT_TIMEOUT);
                let request = read_request(&mut stream);
                if !request.contains(path) {
                    panic!("期望请求 {path}，实际收到：{request}");
                }
                respond(&mut stream, body);
            }
        });
        (format!("http://{addr}"), handle)
    }

    const NAV_BODY: &str = r#"{"code":-101,"message":"账号未登录","ttl":1,"data":{"isLogin":false,"wbi_img":{"img_url":"https://i0.hdslb.com/bfs/wbi/7cd084941338484aae1ad9425b84077c.png","sub_url":"https://i0.hdslb.com/bfs/wbi/4932caff0ff746eab6f01bf08b70ac45.png"}}}"#;

    const SPI_BODY: &str =
        r#"{"code":0,"data":{"b_3":"buvid-three","b_4":"buvid-four"},"message":"ok"}"#;

    /// 同 [`mock`]，但把每个请求的原始报文记下来——要断言 header 就用它。
    fn mock_recording(
        routes: Vec<(&'static str, &'static str)>,
    ) -> (String, thread::JoinHandle<()>, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&seen);
        let handle = thread::spawn(move || {
            for (path, body) in routes {
                let mut stream = accept_within(&listener, path, ACCEPT_TIMEOUT);
                let request = read_request(&mut stream);
                if !request.contains(path) {
                    panic!("期望请求 {path}，实际收到：{request}");
                }
                log.lock().expect("log").push(request);
                respond(&mut stream, body);
            }
        });
        (format!("http://{addr}"), handle, seen)
    }

    /// 同 [`mock`]，但服务完所有路由后**数一数还有没有请求来**（返回值）。
    ///
    /// 「写请求不重试」是行为断言，不能靠「mock 没报错」证明：重试请求打在已
    /// 关闭的 listener 上只会拿到一个连接错误，和没重试长得一模一样。
    fn mock_counting(
        routes: Vec<(&'static str, &'static str)>,
    ) -> (String, thread::JoinHandle<usize>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let handle = thread::spawn(move || {
            for (path, body) in routes {
                let mut stream = accept_within(&listener, path, ACCEPT_TIMEOUT);
                let request = read_request(&mut stream);
                if !request.contains(path) {
                    panic!("期望请求 {path}，实际收到：{request}");
                }
                respond(&mut stream, body);
            }
            // 服务完了：等一下（重试会紧跟着发），再非阻塞地数排队中的连接。
            listener.set_nonblocking(true).expect("nonblocking");
            thread::sleep(Duration::from_millis(150));
            let mut extra = 0_usize;
            while let Ok((mut stream, _)) = listener.accept() {
                extra += 1;
                respond(
                    &mut stream,
                    r#"{"code":-352,"message":"unexpected extra request"}"#,
                );
            }
            extra
        });
        (format!("http://{addr}"), handle)
    }

    /// 未登录的 nav（`code: -101`）仍然要能拿到口令。
    /// 写成按 code 拒绝的话，未登录用户连公开搜索都用不了。
    #[test]
    fn nav_without_login_still_yields_wbi_keys() {
        let (base, handle) = mock(vec![
            (FINGERPRINT_PATH, SPI_BODY),
            ("/x/web-interface/nav", NAV_BODY),
        ]);
        let mut client = BiliClient::with_base(&base, None);

        client.refresh_keys().expect("未登录也应有口令");

        assert!(client.keys.is_some());
        assert_eq!(
            client.keys.as_ref().unwrap().mixin_key().as_deref(),
            Some("ea1db124af3c7062474693fa704f4ff8")
        );
        handle.join().expect("mock");
    }

    /// 正常响应：剥掉外壳后拿到 `data`。
    #[test]
    fn signed_request_returns_unwrapped_data() {
        let (base, handle) = mock(vec![
            (FINGERPRINT_PATH, SPI_BODY),
            ("/x/web-interface/nav", NAV_BODY),
            (
                "/x/web-interface/popular",
                r#"{"code":0,"message":"0","ttl":1,"data":{"list":[{"bvid":"BV1x"}]}}"#,
            ),
        ]);
        let mut client = BiliClient::with_base(&base, None);

        let data = client.popular(1, 20).expect("应成功");

        assert_eq!(
            data.pointer("/list/0/bvid").and_then(Value::as_str),
            Some("BV1x")
        );
        handle.join().expect("mock");
    }

    /// 业务错误码必须变成 Err，且保留原始 code——它是 B 站侧唯一的分类依据。
    #[test]
    fn non_zero_code_is_an_error_even_with_http_200() {
        let (base, handle) = mock(vec![
            (FINGERPRINT_PATH, SPI_BODY),
            (
                "/x/web-interface/view",
                r#"{"code":-412,"message":"请求被拦截","ttl":1}"#,
            ),
        ]);
        let mut client = BiliClient::with_base(&base, None);
        // 塞一份合法口令，跳过 nav，直奔端点。
        client.keys = WbiKeys::from_nav_urls(
            "https://i0.hdslb.com/bfs/wbi/7cd084941338484aae1ad9425b84077c.png",
            "https://i0.hdslb.com/bfs/wbi/4932caff0ff746eab6f01bf08b70ac45.png",
        );

        let err = client.video_view("BV1x").expect_err("必须报错");

        match err {
            AppError::BiliApi { code, voucher, .. } => {
                assert_eq!(code, -412);
                assert!(!voucher);
            }
            other => panic!("应是 BiliApi，实际 {other:?}"),
        }
        handle.join().expect("mock");
    }

    /// `v_voucher` 是本模块最该拦住的东西：HTTP 200、`code: 0`、没有 data，
    /// 看起来完全成功。放过它，上层会报告「没搜到结果」。
    #[test]
    fn v_voucher_is_an_error_not_an_empty_result() {
        let body = r#"{"code":0,"message":"0","ttl":1,"data":{"v_voucher":"voucher_abc"}}"#;

        let err = unwrap_envelope(body).expect_err("v_voucher 必须报错");

        match err {
            AppError::BiliApi { voucher, .. } => assert!(voucher, "必须标记为签名被拒"),
            other => panic!("应是 BiliApi，实际 {other:?}"),
        }
    }

    /// 拿到 `v_voucher` 时应刷新口令重试一次，而不是直接失败。
    /// 口令每日更替，跨天后的第一个请求必然撞上这个。
    #[test]
    fn voucher_triggers_one_key_refresh_and_retry() {
        let (base, handle) = mock(vec![
            (FINGERPRINT_PATH, SPI_BODY),
            ("/x/web-interface/nav", NAV_BODY),
            (
                "/x/web-interface/popular",
                r#"{"code":0,"message":"0","ttl":1,"data":{"v_voucher":"voucher_abc"}}"#,
            ),
            ("/x/web-interface/nav", NAV_BODY),
            (
                "/x/web-interface/popular",
                r#"{"code":0,"message":"0","ttl":1,"data":{"list":[]}}"#,
            ),
        ]);
        let mut client = BiliClient::with_base(&base, None);

        let data = client.popular(1, 20).expect("刷新口令后重试应成功");

        assert!(data.get("list").is_some());
        handle.join().expect("mock");
    }

    /// 重试只做一次：第二次仍是 voucher 就失败，不能无限刷 nav。
    #[test]
    fn voucher_retry_happens_only_once() {
        let (base, handle) = mock(vec![
            (FINGERPRINT_PATH, SPI_BODY),
            ("/x/web-interface/nav", NAV_BODY),
            (
                "/x/web-interface/popular",
                r#"{"code":0,"message":"0","ttl":1,"data":{"v_voucher":"voucher_abc"}}"#,
            ),
            ("/x/web-interface/nav", NAV_BODY),
            (
                "/x/web-interface/popular",
                r#"{"code":0,"message":"0","ttl":1,"data":{"v_voucher":"voucher_abc"}}"#,
            ),
        ]);
        let mut client = BiliClient::with_base(&base, None);

        let err = client.popular(1, 20).expect_err("第二次仍被拒就应失败");

        assert!(matches!(err, AppError::BiliApi { voucher: true, .. }));
        handle.join().expect("mock");
    }

    /// nav 少了 `wbi_img` 是「接口形状变了」，不能静默继续。
    #[test]
    fn nav_without_wbi_img_is_an_error() {
        let (base, handle) = mock(vec![
            (FINGERPRINT_PATH, SPI_BODY),
            (
                "/x/web-interface/nav",
                r#"{"code":0,"message":"0","ttl":1,"data":{"isLogin":true}}"#,
            ),
        ]);
        let mut client = BiliClient::with_base(&base, None);

        assert!(client.refresh_keys().is_err());
        handle.join().expect("mock");
    }

    /// `code: 0` 但完全没有 `data` 字段：返回 Null，不报错。
    /// 「没有数据」和「调用失败」是两回事。
    #[test]
    fn missing_data_without_error_code_is_null() {
        let data = unwrap_envelope(r#"{"code":0,"message":"0","ttl":1}"#).expect("不应报错");
        assert!(data.is_null());
    }

    #[test]
    fn non_json_response_is_an_error() {
        let err = unwrap_envelope("<html>429</html>").expect_err("必须报错");
        assert!(matches!(err, AppError::BiliApi { .. }));
    }

    /// 限流页 / 登录墙必须被说成「页面」，不能停在 serde 的 cryptic 文本上：
    /// 两种成因的处置完全不同（改代码 vs 重新登录 / 等一等）。
    #[test]
    fn an_html_body_is_reported_as_a_page_not_as_a_syntax_error() {
        let err = unwrap_envelope("<!DOCTYPE html>\n<html><body>429</body></html>")
            .expect_err("必须报错");

        match err {
            AppError::BiliApi { message, .. } => {
                assert!(
                    message.contains("HTML/XML page"),
                    "必须点明是页面：{message}"
                );
                assert!(
                    message.contains("<!DOCTYPE html> <html><body>429</body></html>"),
                    "预览必须折叠成一行：{message}"
                );
            }
            other => panic!("应是 BiliApi，实际 {other:?}"),
        }
    }

    /// 真的只是 JSON 坏了（不是页面）时，报错不能被改成「登录墙」。
    #[test]
    fn a_broken_json_body_keeps_the_parser_message() {
        let err = unwrap_envelope("{\"code\":0,").expect_err("必须报错");

        match err {
            AppError::BiliApi { message, .. } => {
                assert!(!message.contains("HTML/XML page"), "{message}");
                assert!(message.starts_with("response is not JSON:"), "{message}");
            }
            other => panic!("应是 BiliApi，实际 {other:?}"),
        }
    }

    /// 空的 `v_voucher` 字符串不算签名被拒——只认非空值。
    #[test]
    fn empty_voucher_string_is_not_treated_as_rejection() {
        let data = unwrap_envelope(r#"{"code":0,"message":"0","data":{"v_voucher":""}}"#)
            .expect("空凭证不应判为被拒");
        assert!(data.get("v_voucher").is_some());
    }

    /// 未登录不是失败：`is_logged_in` 返回 Ok(false)。
    #[test]
    fn is_logged_in_reports_false_without_error() {
        let (base, handle) = mock(vec![
            (FINGERPRINT_PATH, SPI_BODY),
            ("/x/web-interface/nav", NAV_BODY),
        ]);
        let mut client = BiliClient::with_base(&base, None);

        assert!(!client.is_logged_in().expect("未登录不应报错"));
        handle.join().expect("mock");
    }

    /// 公开只读带风控指纹，但**绝不带登录 Cookie**。
    ///
    /// 指纹是 spi 发的、不代表任何身份；`SESSDATA` 才是凭据。两者混进同一个
    /// `Cookie` 头之后，就再也分不清「这个请求为什么能读到私有数据」了。
    #[test]
    fn public_read_carries_the_fingerprint_but_never_a_login_cookie() {
        let (base, handle, seen) = mock_recording(vec![
            (FINGERPRINT_PATH, SPI_BODY),
            ("/x/web-interface/nav", NAV_BODY),
            (
                "/x/web-interface/popular",
                r#"{"code":0,"message":"0","ttl":1,"data":{"list":[]}}"#,
            ),
        ]);
        let mut client = BiliClient::with_base(&base, None);

        client.popular(1, 20).expect("应成功");
        handle.join().expect("mock");

        let requests = seen.lock().expect("log").clone();
        let popular = requests
            .iter()
            .find(|request| request.contains("/x/web-interface/popular"))
            .expect("popular 请求");
        assert!(
            popular.contains("buvid3=buvid-three") && popular.contains("buvid4=buvid-four"),
            "公开只读应带风控指纹：{popular}"
        );
        assert!(
            !popular.to_lowercase().contains("sessdata"),
            "公开只读绝不能带登录 Cookie：{popular}"
        );
    }

    /// 撞风控码时换指纹 + 刷口令，重试一次。
    #[test]
    fn risk_code_swaps_the_fingerprint_and_retries_once() {
        let (base, handle, seen) = mock_recording(vec![
            (FINGERPRINT_PATH, SPI_BODY),
            ("/x/web-interface/nav", NAV_BODY),
            (
                "/x/web-interface/popular",
                r#"{"code":-352,"message":"风控校验失败","ttl":1}"#,
            ),
            (FINGERPRINT_PATH, SPI_BODY),
            ("/x/web-interface/nav", NAV_BODY),
            (
                "/x/web-interface/popular",
                r#"{"code":0,"message":"0","ttl":1,"data":{"list":[]}}"#,
            ),
        ]);
        let mut client = BiliClient::with_base(&base, None);

        let data = client.popular(1, 20).expect("换指纹后应成功");
        handle.join().expect("mock");

        assert!(data.get("list").is_some());
        let requests = seen.lock().expect("log").clone();
        let fingerprint_calls = requests
            .iter()
            .filter(|request| request.contains(FINGERPRINT_PATH))
            .count();
        assert_eq!(fingerprint_calls, 2, "风控码应触发重新取指纹");
    }

    /// 重试只做一次：第二次仍被风控就失败，不能无限刷 spi。
    #[test]
    fn risk_code_retry_happens_only_once() {
        let (base, handle) = mock(vec![
            (FINGERPRINT_PATH, SPI_BODY),
            ("/x/web-interface/nav", NAV_BODY),
            (
                "/x/web-interface/popular",
                r#"{"code":-352,"message":"风控校验失败","ttl":1}"#,
            ),
            (FINGERPRINT_PATH, SPI_BODY),
            ("/x/web-interface/nav", NAV_BODY),
            (
                "/x/web-interface/popular",
                r#"{"code":-352,"message":"风控校验失败","ttl":1}"#,
            ),
        ]);
        let mut client = BiliClient::with_base(&base, None);

        let err = client.popular(1, 20).expect_err("第二次仍被风控就应失败");
        handle.join().expect("mock");

        assert!(matches!(err, AppError::BiliApi { code: -352, .. }));
    }

    /// 指纹拿不到时**软失败**：只读请求照发，而且**不会每个请求都重打一次 spi**。
    ///
    /// 不带指纹的只读请求实测能跑通，所以 spi 挂了不该把整个命令拖死；更不该
    /// 让每个请求都多发一次注定失败的请求——那才是真的拿加固换故障。
    #[test]
    fn fingerprint_failure_is_soft_and_not_retried_on_every_request() {
        let (base, handle, seen) = mock_recording(vec![
            (FINGERPRINT_PATH, r#"{"code":0,"data":{},"message":"ok"}"#),
            ("/x/web-interface/nav", NAV_BODY),
            (
                "/x/web-interface/popular",
                r#"{"code":0,"message":"0","ttl":1,"data":{"list":[]}}"#,
            ),
        ]);
        let mut client = BiliClient::with_base(&base, None);

        let data = client.popular(1, 20).expect("没有指纹也应成功");
        handle.join().expect("mock");

        assert!(data.get("list").is_some());
        let requests = seen.lock().expect("log").clone();
        let fingerprint_calls = requests
            .iter()
            .filter(|request| request.contains(FINGERPRINT_PATH))
            .count();
        assert_eq!(fingerprint_calls, 1, "spi 失败后不该每个请求都重试");
        assert!(
            !requests.iter().any(|request| request.contains("buvid3=")),
            "拿不到指纹就不该带一个空的 Cookie 头"
        );
    }

    /// Referer 按目标域推导；upos 落在「其余」里是沿用现状。
    #[test]
    fn referer_follows_the_target_host() {
        assert_eq!(
            referer_for("https://api.bilibili.com/x/web-interface/view"),
            REFERER_HOME
        );
        assert_eq!(
            referer_for("https://member.bilibili.com/x/vu/web/add/v3"),
            REFERER_MEMBER
        );
        assert_eq!(
            referer_for("https://upos-sz-1.bilivideo.com/upgcxcode"),
            REFERER_HOME
        );
    }

    /// 视频详情带视频页 Referer，不带首页。
    #[test]
    fn video_view_uses_the_video_page_referer() {
        let (base, handle, seen) = mock_recording(vec![
            (FINGERPRINT_PATH, SPI_BODY),
            ("/x/web-interface/nav", NAV_BODY),
            (
                "/x/web-interface/view",
                r#"{"code":0,"message":"0","ttl":1,"data":{"title":"t"}}"#,
            ),
        ]);
        let mut client = BiliClient::with_base(&base, None);

        client.video_view("BV1x").expect("应成功");
        handle.join().expect("mock");

        let requests = seen.lock().expect("log").clone();
        let view = requests
            .iter()
            .find(|request| request.contains("/x/web-interface/view"))
            .expect("view 请求");
        assert!(
            view.contains("https://www.bilibili.com/video/BV1x"),
            "详情请求应带视频页 Referer：{view}"
        );
    }

    /// `content_length` 是个纯函数，单独钉住：下面那条分段测试只能证明
    /// 「mock 没拆 RST」，证不了「长度读对了」；而第一版实现就是把冒号后的
    /// 空格当数字开头，把 7 读成 None，分段测试依旧全红。
    #[test]
    fn content_length_skips_whitespace_and_survives_absence() {
        assert_eq!(
            content_length(b"POST /x HTTP/1.1\r\nContent-Length: 7"),
            Some(7),
            "冒号后的空格必须跳过"
        );
        assert_eq!(
            content_length(b"POST /x HTTP/1.1\r\ncontent-length:\t123"),
            Some(123),
            "大小写与制表符都不能拒收"
        );
        assert_eq!(content_length(b"GET /x HTTP/1.1\r\nHost: a"), None);
        assert_eq!(
            content_length(b"POST /x HTTP/1.1\r\nContent-Length: abc"),
            None
        );
    }

    /// mock 必须把请求**收干净**再回话，否则它自己会吃掉刚写进去的响应。
    ///
    /// 机制：服务端只 `read` 一次就拿头一段（header 到了、body 还在路上），写完
    /// 响应就关连接；随后到达的 body 落在一个已关闭的 socket 上，内核用 RST 代替
    /// FIN，而 RST 会丢弃客户端**尚未被读走**的接收队列——客户端于是看到
    /// `cannot read response body … Invalid argument (os error 22)`。loopback 上
    /// 请求通常一个 segment 就到，所以只有高负载时才偶发。
    #[test]
    fn mock_answers_a_request_that_arrives_in_two_segments() {
        const BODY: &str = r#"{"code":-352,"message":"风控校验失败","ttl":1}"#;
        let (base, handle) = mock_counting(vec![("/x/vu/web/add/v3", BODY)]);
        let addr = base
            .strip_prefix("http://")
            .expect("base url")
            .parse::<std::net::SocketAddr>()
            .expect("addr");
        let mut sock = std::net::TcpStream::connect(addr).expect("connect");
        sock.set_read_timeout(Some(Duration::from_secs(2)))
            .expect("read timeout");
        let body = r#"{"a":1}"#;
        sock.write_all(
            format!(
                "POST /x/vu/web/add/v3?csrf=secret HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            )
            .as_bytes(),
        )
        .expect("write headers");
        sock.flush().expect("flush headers");
        // 先只给 header，等 mock 读完那一段再补 body——复现真实客户端在负载下的时序。
        thread::sleep(Duration::from_millis(120));
        sock.write_all(body.as_bytes()).expect("write body");
        // 留出 RST 一个来回：不睡这一下，客户端读响应的速度会赢过 RST，这条测试
        // 就退化成「偶尔红」，证不了任何事。
        thread::sleep(Duration::from_millis(150));

        let mut got = String::new();
        sock.read_to_string(&mut got)
            .expect("分段到达的请求也该拿到响应");
        let extra = handle.join().expect("mock");

        assert!(got.contains("HTTP/1.1 200 OK"), "状态行没回来：{got}");
        assert!(got.contains("-352"), "响应体被 RST 吃掉了：{got}");
        assert_eq!(extra, 0, "mock 不该把这当成第二次请求");
    }

    /// 写请求撞风控码**一个重试都不许**。
    ///
    /// 重发 `add/v3` 可能多投一篇稿；这个后果不能靠「反正会失败」兜住。
    /// 注意 `post_json` 只回原始 body（业务码由调用方判），所以这里断言的是
    /// 「只发了一次」而不是「报了错」——后者即使重试了也照样成立。
    #[test]
    fn write_requests_are_never_retried_on_a_risk_code() {
        let (base, handle) = mock_counting(vec![(
            "/x/vu/web/add/v3",
            r#"{"code":-352,"message":"风控校验失败","ttl":1}"#,
        )]);
        let client = BiliClient::with_base(&base, None);

        let body = client
            .post_json(
                &format!("{base}/x/vu/web/add/v3?csrf=secret"),
                &serde_json::json!({"title": "t"}),
            )
            .expect("HTTP 200 就该回 body");

        assert!(body.contains("-352"), "业务码应原样交给调用方：{body}");
        let extra = handle.join().expect("mock");
        assert_eq!(extra, 0, "写请求重试了 {extra} 次——多投一篇稿的风险");
    }

    /// 报错里的 URL 不能带 query：投稿 URL 带 `csrf=`，upos URL 带 `auth`。
    #[test]
    fn redact_drops_the_query_and_keeps_a_bare_url() {
        assert_eq!(
            redact("https://member.bilibili.com/x/vu/web/add/v3?t=1&csrf=BILI_JCT"),
            "https://member.bilibili.com/x/vu/web/add/v3"
        );
        assert_eq!(
            redact("https://upos-sz-1.bilivideo.com/upgcxcode"),
            "https://upos-sz-1.bilivideo.com/upgcxcode"
        );
        assert_eq!(redact(""), "");
    }

    /// 截断只在真的砍掉了字符时加省略号；**恰好等于上限不算砍**。
    ///
    /// 边界就是这条函数唯一值得测的东西：`>` 改成 `>=` 之后，一段刚好到上限的文本
    /// 会被标成「还有下文」，读的人会去找一段不存在的后半句。
    #[test]
    fn clip_marks_only_what_it_actually_cut() {
        assert_eq!(clip("abc", 3), "abc", "恰好等于上限：不加省略号");
        assert_eq!(clip("abcd", 3), "abc…", "多一个字符才算被截断");
        assert_eq!(clip("ab", 3), "ab", "没到上限：原样返回");
        assert_eq!(clip("中文测试", 2), "中文…", "按字符算，不是按字节");
        assert_eq!(clip("", 0), "");
        assert_eq!(clip("a", 0), "…");
    }

    /// multipart 边界串必须来自真实时钟。
    ///
    /// 写成常量返回的话，同一毫秒里发出的两个请求会共用一个 boundary，第二个的 body
    /// 会被当成第一个的续写——而这在测试里永远复现不了（时钟总在走），只能靠「它读的
    /// 是墙钟」这条断言守住。
    #[test]
    fn the_multipart_boundary_comes_from_the_wall_clock() {
        let nanos = now_nanos();
        // 2023-11-14 之后的纳秒数。用固定下界而不是「比上一次大」，是因为墙钟可能被
        // NTP 往回拨；这条断言只需要证明它不是常量。
        assert!(
            nanos > 1_700_000_000_000_000_000,
            "now_nanos 必须读真实时钟：{nanos}"
        );
    }

    /// 风控码是白名单：只有 `-352` / `-403` 触发换指纹重试。
    ///
    /// 两个码都要测到——`RISK_CODES` 是数组，少一个元素（或者把负号删掉）之后另一个码
    /// 还在，行为看起来一切正常，只有真正撞上那个码的用户会被静默拒绝。
    #[test]
    fn only_the_two_known_risk_codes_trigger_a_retry() {
        for code in [-352, -403] {
            assert!(is_risk_code(code), "{code} 必须触发重试");
        }
        for code in [352, 403, -412, -101, 0, 1] {
            assert!(!is_risk_code(code), "{code} 不该触发重试");
        }
    }

    /// 缓存有效期卡的是「超过」而不是「达到」。
    #[test]
    fn a_cache_entry_expires_exactly_at_its_ttl() {
        for (now, attempted_at, ttl, expected) in [
            (100, 0, 3600, true),   // 还没到期
            (3600, 0, 3600, false), // 恰好到期：必须重新取
            (3601, 0, 3600, false), // 已经过期
            (0, 100, 60, true),     // 时钟往回拨：saturating_sub 归零，仍在期内
            (0, 100, 0, false),     // ttl 为 0：任何时刻都过期
        ] {
            assert_eq!(
                within_ttl(now, attempted_at, ttl),
                expected,
                "now={now} attempted_at={attempted_at} ttl={ttl}"
            );
        }
    }

    /// 指纹两个字段都必须有值：空串不算「拿到了」。
    #[test]
    fn a_fingerprint_needs_both_buvids_and_neither_may_be_empty() {
        let ok = fingerprint_from(Some("b3"), Some("b4"), "{}").expect("两个字段都有值");
        assert_eq!((ok.buvid3.as_str(), ok.buvid4.as_str()), ("b3", "b4"));

        for (buvid3, buvid4) in [
            (Some(""), Some("b4")),
            (Some("b3"), Some("")),
            (Some(""), Some("")),
            (None, Some("b4")),
            (Some("b3"), None),
            (None, None),
        ] {
            // `Fingerprint` 没有实现 `Debug`，而 `expect_err` 要求 Ok 类型可 Debug。
            let Err(err) = fingerprint_from(buvid3, buvid4, r#"{"code":0}"#) else {
                panic!("缺字段或空串都必须报错：{buvid3:?} / {buvid4:?}");
            };
            match err {
                AppError::BiliApi {
                    code,
                    message,
                    voucher,
                } => {
                    assert_eq!(code, 0);
                    assert!(!voucher);
                    assert!(message.contains("no data.b_3 / data.b_4"), "{message}");
                }
                other => panic!("应是 BiliApi，实际 {other:?}"),
            }
        }
    }

    /// 空 query 不能留下一个光秃秃的 `?`。
    #[test]
    fn an_empty_query_never_leaves_a_dangling_question_mark() {
        assert_eq!(url_with_query("http://h", "/p", None), "http://h/p");
        assert_eq!(url_with_query("http://h", "/p", Some("")), "http://h/p");
        assert_eq!(
            url_with_query("http://h", "/p", Some("a=1")),
            "http://h/p?a=1"
        );
    }

    /// 没登录就发写请求，平台回一个和原因无关的码；这里必须先把「你没登录」说清楚。
    ///
    /// `-101` 是操作者唯一的分类依据：把它写成正数之后，报错仍然是「报错」，但脚本
    /// 再也分不出「该去登录」和「该去查接口」。
    #[test]
    fn requiring_an_account_keeps_the_login_code_and_names_the_env_var() {
        let client = BiliClient::new(None);
        let Err(err) = client.require_account() else {
            panic!("没有账号必须报错");
        };
        match err {
            AppError::BiliApi {
                code,
                message,
                voucher,
            } => {
                assert_eq!(code, -101, "code 是操作者唯一的分类依据");
                assert!(!voucher);
                assert!(
                    message.contains(super::super::auth::COOKIE_ENV),
                    "{message}"
                );
            }
            other => panic!("应是 BiliApi，实际 {other:?}"),
        }
    }
}
