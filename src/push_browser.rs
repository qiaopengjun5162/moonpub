//! Cookie-session WeChat push — bypasses the IP whitelist.
//!
//! The default push path exchanges the appsecret for an `access_token` via
//! `api.weixin.qq.com/cgi-bin/token`. That endpoint enforces an IP whitelist
//! (errcode 40164), so it only works from an allowlisted egress IP.
//!
//! This module reuses the browser session created by `moonpub login`
//! (`~/.config/moonpub/session.json`), extracts the web-console `token` from
//! the logged-in URL, and calls the *same* draft endpoints on
//! `mp.weixin.qq.com` using the saved cookies. No IP whitelist is involved,
//! so it works from any network — at the cost of needing a valid login
//! session (re-run `moonpub login` when the cookies expire).

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::article::{parse_frontmatter, wechat_title};
use crate::bundle::{ArticleStage, move_article_bundle};
use crate::cdp::{BrowserProfileMode, open_browser, session_file_for, try_restore_session};
use crate::config::Config;
use crate::error::AppError;
use crate::render::{build_draft_json, ensure_render_is_fresh, render_article};
use crate::status::add_status_note;

/// Entry point used by `push.rs`. Spawns its own Tokio runtime so it stays
/// synchronous and preserves the structured `AppError` (cookie-session failures
/// surface as `AppError::CookieSessionRequired`).
pub fn push_article_cookie(
    articles_dir: &Path,
    article: &Path,
    auto_render: bool,
    temporary_profile: bool,
    cfg: &Config,
) -> Result<String, AppError> {
    tokio::runtime::Runtime::new()
        .map_err(|e| AppError::AutomationFailed {
            message: format!("tokio runtime: {e}"),
        })?
        .block_on(push_wechat_draft_cookie(
            articles_dir,
            article,
            auto_render,
            temporary_profile,
            cfg,
        ))
        .map(|(result, media_id, title)| {
            // Mirror the appsecret push path: backend automation runs after the
            // draft exists, and failures stay soft so the push result stands.
            // 收尾那行与 appsecret 路径共用纯函数，单测才能覆盖到这段语义。
            let configured = crate::publish::auto_configure(
                articles_dir,
                &media_id,
                &[],
                false,
                temporary_profile,
                cfg.template_name.as_deref(),
                None,
                Some(&title),
            );
            format!(
                "{result}{}",
                crate::publish::configure_closing_line(configured)
            )
        })
}

async fn push_wechat_draft_cookie(
    articles_dir: &Path,
    article: &Path,
    auto_render: bool,
    temporary_profile: bool,
    cfg: &Config,
) -> Result<(String, String, String), AppError> {
    let article = crate::article::resolve_article_path(articles_dir, article);
    if article.extension().and_then(|e| e.to_str()) != Some("md") {
        return Err(AppError::InvalidArticlePath(article));
    }
    // 报错里该重试哪条命令，由调用现场决定：这里只知道文章路径，
    // 但 `push` 与 `ship` 都会走到这条 cookie 通道，写死 `push` 就会让
    // `ship` 的报错教人去跑另一条命令。
    let retry = format!("moonpub push {}", article.display());
    let slug = article
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or_else(|| AppError::InvalidArticlePath(article.clone()))?
        .to_owned();
    let dir = article
        .parent()
        .ok_or_else(|| AppError::InvalidArticlePath(article.clone()))?
        .to_path_buf();

    let draft_json = dir.join(format!("{slug}.draft.json"));
    let media_id_path = dir.join(format!("{slug}.media_id"));
    let old_media_id = previous_media_id(&media_id_path)?;

    // 与 AppSecret 路径同一条规矩：`--render` 只要给了就重渲，draft 在不在都一样。
    // 判断本身在 `crate::push::render_gate`，两条路径共用，避免再一次「两边一起错」。
    match crate::push::render_gate(draft_json.exists(), auto_render) {
        crate::push::RenderGate::NeedDraft => return Err(AppError::NoDraftJson(draft_json)),
        crate::push::RenderGate::Render => {
            let author = cfg.wechat_author.as_deref().unwrap_or("作者").to_owned();
            let thumb = cfg.wechat_thumb_media_id.clone().unwrap_or_default();
            let mut footer_cfg = cfg.footer.clone();
            if footer_cfg.qrcode.is_empty() {
                footer_cfg.qrcode = cfg.qrcode_path.clone().unwrap_or_default();
            }
            render_article(
                articles_dir,
                &article,
                &author,
                &thumb,
                cfg.wechat_theme.as_deref().unwrap_or("default"),
                None,
                &footer_cfg,
            )?;
        }
        // 与 AppSecret 路径同一道闸：产物存在不等于产物是新的。
        crate::push::RenderGate::VerifyFresh => ensure_render_is_fresh(&article, &dir, &slug)?,
    }

    // AI 标识硬闸与 AppSecret 路径同一道：`ship` cookie 模式直达这里、不经
    // `push_wechat_draft` 入口，所以必须在开浏览器之前自己过闸（放在
    // render_gate 之后，缺 draft.json 仍先报 NoDraftJson，与 push 同序）。
    let md = crate::push::wechat_ai_label_gate_article(cfg, &article, "push")?;

    // ── browser session (reuses the login saved by `moonpub login`) ──
    let mode = BrowserProfileMode::from_temporary_flag(temporary_profile);
    let session_path = match session_file_for(&mode) {
        Some(p) if p.exists() => p,
        _ => {
            return Err(AppError::CookieSessionRequired {
                message: "session.json 不存在，cookie 模式无法推送".to_owned(),
                retry,
            });
        }
    };

    let session = open_browser(true, &mode)
        .await
        .map_err(|e| AppError::AutomationFailed { message: e })?;
    let browser = session.browser;
    let page = session.page;
    if !try_restore_session(&browser, &page, &mode).await {
        return Err(AppError::CookieSessionRequired {
            message: "cookie 会话已过期或失效（跳转到了登录页），请先 `moonpub login` 重新扫码"
                .to_owned(),
            retry,
        });
    }

    let url = page.url().await.unwrap_or(None).unwrap_or_default();
    let token = url
        .split("token=")
        .nth(1)
        .and_then(|t| t.split('&').next())
        .unwrap_or("")
        .to_owned();
    if token.is_empty() {
        return Err(AppError::CookieSessionRequired {
            message: "未能从后台 URL 提取 token".to_owned(),
            retry,
        });
    }

    // Build the cookie header from session.json; the HTTP calls below use ureq
    // + these cookies (independent of the browser process).
    let cookie_header = build_cookie_header(&session_path, &retry)?;
    drop(browser);

    // ── read content + frontmatter（md 已在入口过 AI 标识闸时读好）──
    let front = parse_frontmatter(&md);
    let title = wechat_title(&front, &md);
    let notes = crate::push::draft_notes_suffix(&md);
    let digest = crate::wechat::bound_digest(&front.digest.clone().unwrap_or_default());
    let author = front
        .wechat_author
        .as_deref()
        .or(cfg.wechat_author.as_deref())
        .unwrap_or("作者")
        .to_owned();
    let thumb = cfg.wechat_thumb_media_id.clone().unwrap_or_default();
    // Upload article-specific cover image if one was generated or downloaded by ship.
    let cover_img = crate::cover::cover_image_path(&article);
    let mut cover_url = String::new();
    let mut cover_fileid = String::new();
    if let Some(ref path) = cover_img {
        match upload_image_material_cookie(&token, &cookie_header, path) {
            Ok(up) => {
                cover_url = up.url.unwrap_or_default();
                cover_fileid = up.fileid.unwrap_or_default();
            }
            Err(e) => {
                eprintln!("  ⚠ cover upload failed: {e}");
            }
        }
    }

    let html_path = dir.join(format!("{slug}.html"));
    let html = if html_path.exists() {
        fs::read_to_string(&html_path).map_err(|source| AppError::Io {
            path: html_path.clone(),
            source,
        })?
    } else {
        String::new()
    };
    let (html, uploaded_images) = upload_local_images_cookie(&html, &dir, &token, &cookie_header)?;

    let draft = build_draft_json(&title, &author, &digest, &html, &thumb);
    fs::write(&draft_json, &draft).map_err(|source| AppError::Io {
        path: draft_json.clone(),
        source,
    })?;

    let media_id = create_draft_cookie(&token, &cookie_header, &draft, &cover_url, &cover_fileid)?;
    // 草稿此刻已经建在微信端了。本地记不下这个号，下次运行就看不到它：
    // `previous_media_id` 读到的还是上一份（或读不到），于是再建一份新的、
    // 而这一份永远没人删——后台就这么堆出重复草稿。宁可回滚这一份。
    persist_media_id(&media_id_path, &slug, &media_id, |id| {
        delete_draft_cookie(&token, &cookie_header, id).map_err(|e| e.to_string())
    })?;

    let mut moved = String::new();
    if let Some(target) = move_article_bundle(&dir, &slug, ArticleStage::Ready)? {
        moved = format!("\n  moved to {}", target.display());
    }
    let status_note = add_status_note(articles_dir, &slug, "ready", &media_id);
    let img_note = if uploaded_images > 0 {
        format!("\n  images: {uploaded_images} uploaded to WeChat CDN (cookie mode)")
    } else {
        String::new()
    };
    let mut result = format!(
        "pushed to WeChat draft (cookie session, no IP whitelist)\n  media_id: {media_id}{moved}{img_note}\n  next: check in WeChat backend, then publish manually{status_note}{notes}"
    );
    if let Some(old) = old_media_id.filter(|o| o != &media_id) {
        match delete_draft_cookie(&token, &cookie_header, &old) {
            Ok(()) => result.push_str(&format!("\n  deleted old draft: {old}")),
            Err(e) => result.push_str(&format!("\n  old draft cleanup failed: {e}")),
        }
    }

    // Auto-publish is only supported on the appsecret path today. Cookie-session
    // mode would need a web-console publish endpoint or browser click-through;
    // make the limitation explicit instead of silently ignoring the flag.
    if crate::push::auto_publish_active(cfg) {
        let acct_type = cfg.wechat_account_type.as_deref().unwrap_or("personal");
        result.push_str(&format!(
            "\n  ⚠ auto-publish skipped: not yet supported in cookie mode (account type: {acct_type})"
        ));
    }

    Ok((result, media_id, title))
}

// ── helpers ───────────────────────────────────────────────────────────────────

/// `create_draft` 成功、但本地记不下 media_id 时的报销文案。
///
/// 不变式：**消息里必须带 media_id**。这个号本地没留下来，用户唯一的补救
/// 线索就是它——丢了它，后台那份草稿只能靠人眼翻列表去找。
fn draft_orphan_message(
    slug: &str,
    media_id: &str,
    write_error: &str,
    rollback: Result<(), String>,
) -> String {
    match rollback {
        Ok(()) => format!(
            "{slug}: media_id 写入失败（{write_error}）；已在微信端回滚本次草稿 {media_id}，\
             重跑不会留下重复草稿"
        ),
        Err(e) => format!(
            "{slug}: media_id 写入失败（{write_error}）；微信端草稿 {media_id} 未能回滚（{e}）——\
             请到公众号后台手动删除，否则后台会残留一份重复草稿"
        ),
    }
}

/// 把刚拿到的 media_id 记到盘上；写不进去就调 `rollback` 删掉微信端那份草稿。
///
/// 抽出来是为了让「回滚只在写失败时发生、而且拿到的是这次新建的 id」能被
/// 测试钉住——它埋在一条要真浏览器的函数里时，只能靠肉眼 review。
/// `rollback` 由调用点注入，因为它跨网络。
fn persist_media_id(
    path: &Path,
    slug: &str,
    media_id: &str,
    rollback: impl FnOnce(&str) -> Result<(), String>,
) -> Result<(), AppError> {
    match fs::write(path, media_id) {
        Ok(()) => Ok(()),
        Err(source) => Err(AppError::PushFailed {
            message: draft_orphan_message(
                slug,
                media_id,
                &format!("{}: {source}", path.display()),
                rollback(media_id),
            ),
            ip_hint: None,
        }),
    }
}

fn previous_media_id(media_id_path: &Path) -> Result<Option<String>, AppError> {
    if !media_id_path.exists() {
        return Ok(None);
    }
    let media_id = fs::read_to_string(media_id_path).map_err(|source| AppError::Io {
        path: media_id_path.to_path_buf(),
        source,
    })?;
    let media_id = media_id.trim();
    if media_id.is_empty() {
        Ok(None)
    } else {
        Ok(Some(media_id.to_owned()))
    }
}

/// 读 `session.json` 并拼出 `Cookie:` 头。
fn build_cookie_header(session_path: &Path, retry: &str) -> Result<String, AppError> {
    let json = fs::read_to_string(session_path).map_err(|source| AppError::Io {
        path: session_path.to_path_buf(),
        source,
    })?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0);
    cookie_header_from_json(&json, now, retry)
}

/// 单个 cookie 是否已在 `now_secs`（UNIX 秒）之前过期。
///
/// 只认「明确给出且已经过去」的 `expires`：`-1`（CDP 用它表示不设过期）、
/// 缺失、`null`、非数字一律当不过期。保守方向的误判只是多带一个过期
/// cookie（微信会忽略），反向误判会让人以为登录还有效，然后在远端撞上
/// 一个说不清原因的 `ret`。
fn cookie_is_expired(cookie: &Value, now_secs: f64) -> bool {
    let Some(expires) = cookie["expires"].as_f64() else {
        return false;
    };
    expires > 0.0 && expires <= now_secs
}

/// 从 `session.json` 文本拼出 `Cookie:` 头，只保留 weixin.qq.com 且未过期的项。
///
/// 「全部过期」与「一个 weixin cookie 都没有」分开报错：前者教人重新扫码，
/// 后者说明这份 session.json 是坏的或被别的域覆盖了。抽成纯函数是为了
/// 让过期判定能被测试钉住——这条路径本身要真浏览器 + 真登录态才能跑。
fn cookie_header_from_json(json: &str, now_secs: f64, retry: &str) -> Result<String, AppError> {
    let cookies: Vec<Value> = serde_json::from_str(json).map_err(|e| AppError::PushFailed {
        message: format!("session.json parse failed: {e}"),
        ip_hint: None,
    })?;
    let mut parts: Vec<String> = Vec::new();
    let mut expired = 0usize;
    for cookie in &cookies {
        let name = cookie["name"].as_str().unwrap_or("");
        let domain = cookie["domain"].as_str().unwrap_or("");
        if name.is_empty() || !crate::wechat::is_wechat_domain(domain) {
            continue;
        }
        if cookie_is_expired(cookie, now_secs) {
            expired += 1;
            continue;
        }
        parts.push(format!("{name}={}", cookie["value"].as_str().unwrap_or("")));
    }
    if parts.is_empty() {
        let message = if expired > 0 {
            format!("session.json 里的 {expired} 个 weixin.qq.com cookie 均已过期")
        } else {
            "session.json 中无 weixin.qq.com 的 cookie".to_owned()
        };
        return Err(AppError::CookieSessionRequired {
            message,
            retry: retry.to_owned(),
        });
    }
    Ok(parts.join("; "))
}

/// Percent-encode a string for `application/x-www-form-urlencoded` bodies.
fn form_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

/// POST `application/x-www-form-urlencoded` to a `mp.weixin.qq.com` endpoint
/// with the saved cookies. Returns the parsed JSON response.
fn post_form_with_cookies(
    url: &str,
    form: &[(&str, String)],
    cookie: &str,
) -> Result<Value, AppError> {
    let body: String = form
        .iter()
        .map(|(k, v)| format!("{}={}", form_escape(k), form_escape(v)))
        .collect::<Vec<_>>()
        .join("&");
    let resp = crate::http_client::agent_direct(crate::http_client::DEFAULT_TIMEOUTS)
        .post(url)
        .set(
            "Content-Type",
            "application/x-www-form-urlencoded; charset=utf-8",
        )
        .set("Cookie", cookie)
        .set("Referer", "https://mp.weixin.qq.com/")
        .set("X-Requested-With", "XMLHttpRequest")
        .send_string(&body)
        .map_err(|e| AppError::PushFailed {
            // cookie 通道的 URL 带 `token=<微信后台 token>`，而 ureq 的 `Display` 会把
            // 完整 URL 写进错误串——`{e}` 就是把 token 印进 stderr 和 `--json` 输出。
            message: format!("http_post: {}", crate::http_client::error_text(&e)),
            ip_hint: None,
        })?
        .into_string()
        .map_err(|e| AppError::PushFailed {
            message: format!("http_read: {e}"),
            ip_hint: None,
        })?;
    serde_json::from_str(&resp).map_err(|e| {
        // 会话过期时微信后台回的是登录页 HTML，不是 JSON。serde 只会说
        // 「expected value at line 1 column 1」，那句话读不出「该重新登录」。
        let message = if crate::http_client::response_body_is_markup(&resp) {
            format!(
                "json parse failed: expected JSON but got an HTML/XML page (login wall, rate limit or WAF challenge): {}",
                crate::http_client::body_preview(&resp, 200)
            )
        } else {
            format!(
                "json parse failed: {e}\n  raw: {}",
                crate::http_client::scrub_url_credentials(&resp)
            )
        };
        AppError::PushFailed {
            message,
            ip_hint: None,
        }
    })
}

/// 读取一张待上传的本地图片，并挡掉微信不会收的东西。
///
/// 正文图和封面上传此前各写了一份「后缀白名单 + 1 MB 上限 + 读文件」，
/// 两处改动容易只改到一处。后缀白名单和上限都来自同一处定义：
/// [`crate::wechat::is_uploadable_image_name`] 与
/// [`crate::image_prep::MAX_IMAGE_BYTES`]。
fn read_image_for_upload(image_path: &Path) -> Result<(String, Vec<u8>), AppError> {
    let filename = image_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("");
    if !crate::wechat::is_uploadable_image_name(filename) {
        return Err(AppError::PushFailed {
            message: format!("{filename}: 仅支持 jpg/png 图片"),
            ip_hint: None,
        });
    }
    let size = fs::metadata(image_path).map(|m| m.len()).unwrap_or(0);
    if size > crate::image_prep::MAX_IMAGE_BYTES {
        return Err(AppError::PushFailed {
            message: format!("{filename}: {size} 字节超过 1MB 限制"),
            ip_hint: None,
        });
    }
    let data = fs::read(image_path).map_err(|source| AppError::Io {
        path: image_path.to_path_buf(),
        source,
    })?;
    Ok((filename.to_owned(), data))
}

/// Upload a local article image to the WeChat image library via the
/// web-console `upload_material` endpoint (the `upload_mass_image` action
/// returns ret=200002 here). Returns the CDN URL usable for inline images.
fn upload_image_cookie(token: &str, cookie: &str, image_path: &Path) -> Result<String, AppError> {
    let (filename, data) = read_image_for_upload(image_path)?;
    let outcome = upload_image_material_bytes(token, cookie, &filename, &data)?;
    outcome.url.ok_or_else(|| AppError::PushFailed {
        message: format!("{filename}: upload_material 响应缺少 CDN URL"),
        ip_hint: None,
    })
}

/// Upload a local image as permanent material for use as the draft cover.
fn upload_image_material_cookie(
    token: &str,
    cookie: &str,
    image_path: &Path,
) -> Result<UploadOutcome, AppError> {
    let (filename, data) = read_image_for_upload(image_path)?;
    upload_image_material_bytes(token, cookie, &filename, &data)
}

/// Upload raw image bytes as permanent material for use as the draft cover.
/// Uses the `upload_material` endpoint which returns a numeric fileid and
/// optionally a CDN URL.
fn upload_image_material_bytes(
    token: &str,
    cookie: &str,
    filename: &str,
    data: &[u8],
) -> Result<UploadOutcome, AppError> {
    let raw = upload_image_to_endpoint(
        token,
        cookie,
        filename,
        data,
        "upload_material",
        "type=image&writetype=doublewrite&groupid=1",
    )?;
    parse_material_response(&raw)
}

fn upload_image_to_endpoint(
    token: &str,
    cookie: &str,
    filename: &str,
    data: &[u8],
    action: &str,
    query: &str,
) -> Result<String, AppError> {
    if data.len() as u64 > crate::image_prep::MAX_IMAGE_BYTES {
        return Err(AppError::PushFailed {
            message: format!("{filename}: {} 字节超过 1MB 限制", data.len()),
            ip_hint: None,
        });
    }
    let boundary = "moonpub_cookie_boundary_7";
    let form = crate::wechat::multipart_image_body(boundary, "file", filename, data);

    let url = format!(
        "https://mp.weixin.qq.com/cgi-bin/filetransfer?token={token}&lang=zh_CN&f=json&ajax=1&action={action}&{query}"
    );
    let resp = crate::http_client::agent_direct(crate::http_client::DEFAULT_TIMEOUTS)
        .post(&url)
        .set(
            "Content-Type",
            &format!("multipart/form-data; boundary={boundary}"),
        )
        .set("Cookie", cookie)
        .set("Referer", "https://mp.weixin.qq.com/")
        .set("X-Requested-With", "XMLHttpRequest")
        .send_bytes(&form)
        .map_err(|e| AppError::PushFailed {
            message: format!("upload_image: {}", crate::http_client::error_text(&e)),
            ip_hint: None,
        })?
        .into_string()
        .map_err(|e| AppError::PushFailed {
            message: format!("upload_image read: {e}"),
            ip_hint: None,
        })?;
    Ok(resp)
}

fn parse_material_response(resp: &str) -> Result<UploadOutcome, AppError> {
    let v: Value = serde_json::from_str(resp).map_err(|e| AppError::PushFailed {
        message: format!(
            "upload_image json: {e}\n  raw: {}",
            crate::http_client::scrub_url_credentials(resp)
        ),
        ip_hint: None,
    })?;
    let ret = v["base_resp"]["ret"].as_i64().unwrap_or(-1);
    if ret != 0 {
        return Err(AppError::PushFailed {
            message: format!(
                "upload_image: ret={ret} {}",
                v["base_resp"]["err_msg"].as_str().unwrap_or("")
            ),
            ip_hint: None,
        });
    }
    let url = ["cdn_url", "cdn_url_235_1", "cdn_url_1_1", "url"]
        .iter()
        .filter_map(|k| v[k].as_str())
        .find(|s| s.starts_with("http"))
        .map(str::to_owned);
    let fileid = v["content"]
        .as_str()
        .filter(|s| s.chars().all(|c| c.is_ascii_digit()))
        .map(str::to_owned)
        .or_else(|| {
            v["fileid"]
                .as_str()
                .filter(|s| s.chars().all(|c| c.is_ascii_digit()))
                .map(str::to_owned)
        });
    if url.is_none() && fileid.is_none() {
        return Err(AppError::PushFailed {
            message: format!(
                "upload_image: 响应缺少可用 url/fileid\n  raw: {}",
                crate::http_client::scrub_url_credentials(resp)
            ),
            ip_hint: None,
        });
    }
    Ok(UploadOutcome { url, fileid })
}

/// Result of a web-console image upload: a usable CDN URL for inline
/// images, and/or a numeric fileid usable as the draft cover (`fileid0`).
struct UploadOutcome {
    url: Option<String>,
    fileid: Option<String>,
}

/// Mirror of `push::upload_local_images` but uploads via the web-console
/// endpoint so it works without the IP-whitelisted API.
fn upload_local_images_cookie(
    html: &str,
    article_dir: &Path,
    token: &str,
    cookie: &str,
) -> Result<(String, usize), AppError> {
    let mut result = html.to_owned();
    let mut search = result.as_str();
    let mut replacements: Vec<(String, String)> = Vec::new();
    let mut dedup = crate::image_dedup::UploadDedup::new();

    while let Some(pos) = search.find("src=\"") {
        let rest = &search[pos + 5..];
        let end = rest.find('"').unwrap_or(rest.len());
        let src = &rest[..end];

        if !src.starts_with("http://")
            && !src.starts_with("https://")
            && !src.is_empty()
            && !replacements.iter().any(|(k, _)| k == src)
        {
            // Embedded data URIs (e.g. the footer QR code) would be stripped
            // by the WeChat editor — decode and upload them to the CDN too.
            if let Some((filename, data)) = crate::wechat::decode_data_uri(src) {
                // Soft-fail: a broken QR image must not take down the push.
                // Inline images must go through material upload + uploadimg2cdn
                // conversion; raw material URLs are filtered by the draft
                // sanitizer, so the img never renders without the conversion.
                match dedup.upload_bytes(&data, || {
                    upload_image_material_bytes(token, cookie, &filename, &data).and_then(
                        |outcome| match outcome.url {
                            Some(url) => editor_image_url(token, cookie, &url),
                            None => Err(AppError::PushFailed {
                                message: "material upload: 响应缺少 CDN URL".to_owned(),
                                ip_hint: None,
                            }),
                        },
                    )
                }) {
                    Ok((url, _)) => replacements.push((src.to_owned(), url)),
                    Err(e) => eprintln!("  ⚠ embedded image upload failed: {e}; keeping data URI"),
                }
                search = &search[pos + 5 + end..];
                continue;
            }
            let path = if src.starts_with('/') {
                PathBuf::from(src)
            } else {
                article_dir.join(src)
            };
            if path.exists() {
                // Hash original bytes so two paths with identical content share
                // one upload; prepare_image's temp output differs per call.
                match dedup.upload_file(&path, || {
                    // WeChat's upload endpoint takes jpg/png <=1 MB only; rasterize
                    // SVG and shrink oversized photos before uploading.
                    let prepared = crate::image_prep::prepare_image(&path)?;
                    let upload_path = prepared.as_ref().map_or(path.as_path(), |p| p.path());
                    upload_image_cookie(token, cookie, upload_path)
                }) {
                    Ok((url, _)) => replacements.push((src.to_owned(), url)),
                    Err(e) => return Err(e),
                }
            }
        }
        search = &search[pos + 5 + end..];
    }

    let count = replacements.len();
    for (src, url) in replacements {
        result = result.replace(&format!("src=\"{src}\""), &format!("src=\"{url}\""));
    }
    Ok((result, count))
}

/// Extract the first `https://` image URL from the article HTML (used as the
/// draft cover `cdn_url` when no explicit cover is available in cookie mode).
fn first_image_url(html: &str) -> Option<String> {
    let mut search = html;
    while let Some(pos) = search.find("src=\"") {
        let rest = &search[pos + 5..];
        let end = rest.find('"').unwrap_or(rest.len());
        let src = &rest[..end];
        if src.starts_with("https://") {
            return Some(src.to_owned());
        }
        search = &search[pos + 5 + end..];
    }
    None
}

/// Create a draft via the web-console `operate_appmsg` endpoint
/// (cookie-authenticated; this is what the mp.weixin.qq.com editor itself
/// calls, so no IP whitelist applies). Per-article fields carry a `0` suffix.
/// `cover_url` is the CDN URL of the uploaded article cover; when empty the
/// draft falls back to the first https image in the body.
fn create_draft_cookie(
    token: &str,
    cookie: &str,
    draft_json: &str,
    cover_url: &str,
    cover_fileid: &str,
) -> Result<String, AppError> {
    let form = build_create_draft_form(token, draft_json, cover_url, cover_fileid)?;
    let url = format!(
        "https://mp.weixin.qq.com/cgi-bin/operate_appmsg?t=ajax-response&sub=create&type=77&token={token}&lang=zh_CN"
    );
    let resp = post_form_with_cookies(&url, &form, cookie)?;
    let ret = resp["base_resp"]["ret"].as_i64().unwrap_or(-1);
    if ret != 0 {
        return Err(AppError::PushFailed {
            message: format!(
                "create_draft(operate_appmsg): ret={ret} {}",
                resp["base_resp"]["err_msg"].as_str().unwrap_or("")
            ),
            ip_hint: None,
        });
    }
    // The web console returns an appMsgId (number or string) — it identifies
    // the draft in the mp.weixin.qq.com backend.
    let media_id = resp["appMsgId"]
        .as_str()
        .map(str::to_owned)
        .or_else(|| resp["appMsgId"].as_i64().map(|n| n.to_string()))
        .unwrap_or_default();
    if media_id.is_empty() {
        return Err(AppError::PushFailed {
            message: format!("create_draft: 响应缺少 appMsgId\n  raw: {resp}"),
            ip_hint: None,
        });
    }
    Ok(media_id)
}

fn build_create_draft_form(
    token: &str,
    draft_json: &str,
    cover_url: &str,
    cover_fileid: &str,
) -> Result<Vec<(&'static str, String)>, AppError> {
    let v: Value = serde_json::from_str(draft_json).map_err(|e| AppError::PushFailed {
        message: format!("draft_json parse: {e}"),
        ip_hint: None,
    })?;
    // `articles` 缺失 / 为空 / 不是数组时不能索引 `[0]`：serde_json 的 `Index` 对越界
    // 索引直接 panic，会把「草稿文件坏了」变成进程崩溃。
    let art = v
        .get("articles")
        .and_then(Value::as_array)
        .and_then(|articles| articles.first())
        .ok_or_else(|| AppError::PushFailed {
            message: "draft_json has no articles".to_owned(),
            ip_hint: None,
        })?;
    let title = art["title"].as_str().unwrap_or("").to_owned();
    let author = art["author"].as_str().unwrap_or("").to_owned();
    let digest = crate::wechat::bound_digest(art["digest"].as_str().unwrap_or(""));
    let content = art["content"].as_str().unwrap_or("").to_owned();
    let cover = if !cover_url.is_empty() {
        cover_url.to_owned()
    } else if !cover_fileid.is_empty() {
        // A numeric fileid is sufficient for the backend to render the cover;
        // leave the CDN URL empty so it does not fall back to a body image.
        String::new()
    } else {
        first_image_url(&content).unwrap_or_default()
    };
    let random = format!(
        "0.{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or(123_456_789)
    );
    let form: Vec<(&str, String)> = vec![
        ("token", token.to_owned()),
        ("lang", "zh_CN".to_string()),
        ("f", "json".to_string()),
        ("ajax", "1".to_string()),
        ("random", random),
        ("AppMsgId", String::new()),
        ("count", "1".to_string()),
        ("data_seq", "0".to_string()),
        ("operate_from", "Chrome".to_string()),
        ("isnew", "0".to_string()),
        ("articlenum", "1".to_string()),
        ("pre_timesend_set", "0".to_string()),
        ("is_multi", "0".to_string()),
        ("title0", title),
        ("author0", author),
        ("digest0", digest),
        ("content0", content),
        ("fileid0", cover_fileid.to_owned()),
        ("cdn_url0", cover.clone()),
        ("cdn_235_1_url0", cover.clone()),
        ("cdn_1_1_url0", cover),
        ("show_cover_pic0", "1".to_string()),
        ("sourceurl0", String::new()),
        ("need_open_comment0", "0".to_string()),
        ("only_fans_can_comment0", "0".to_string()),
        ("free_content0", String::new()),
        ("music_id0", String::new()),
        ("video_id0", String::new()),
        ("copyright_type0", "0".to_string()),
    ];
    Ok(form)
}

/// Best-effort cleanup of a superseded draft via the web-console endpoint.
/// Only works with web-console appMsgIds (not API media_ids) — failures are
/// tolerated by the caller.
/// Convert a material CDN URL into an editor-accepted inline image URL.
///
/// WeChat's draft sanitizer only keeps inline images that went through the
/// editor's own upload pipeline. Raw `upload_material` CDN URLs work as draft
/// covers (via fileid) but are filtered when used as inline `<img>` sources.
/// The web console's `uploadimg2cdn` endpoint performs the conversion — this
/// is the same two-step flow the editor itself uses for pasted images.
fn editor_image_url(token: &str, cookie: &str, imgurl: &str) -> Result<String, AppError> {
    let url = format!("https://mp.weixin.qq.com/cgi-bin/uploadimg2cdn?token={token}");
    let form: Vec<(&str, String)> = vec![
        ("imgurl", imgurl.to_owned()),
        ("t", "ajax-editor-upload-img".to_owned()),
    ];
    let resp = post_form_with_cookies(&url, &form, cookie)?;
    let errcode = resp["errcode"].as_i64().unwrap_or(-1);
    if errcode != 0 {
        return Err(AppError::PushFailed {
            message: format!(
                "uploadimg2cdn: errcode={errcode} {}",
                resp["errmsg"].as_str().unwrap_or("")
            ),
            ip_hint: None,
        });
    }
    resp["url"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| AppError::PushFailed {
            message: format!("uploadimg2cdn: 响应缺少 url\n  raw: {resp}"),
            ip_hint: None,
        })
}

fn delete_draft_cookie(token: &str, cookie: &str, media_id: &str) -> Result<(), AppError> {
    // API media_ids are long base64-ish strings; the web console uses numeric
    // appMsgIds. Skip deletion for IDs we cannot address via this endpoint.
    if !media_id.chars().all(|c| c.is_ascii_digit()) {
        return Err(AppError::PushFailed {
            message: "old draft uses an API media_id; delete it in the WeChat backend manually"
                .to_owned(),
            ip_hint: None,
        });
    }
    let url = format!(
        "https://mp.weixin.qq.com/cgi-bin/operate_appmsg?t=ajax-response&sub=del&token={token}&lang=zh_CN"
    );
    let form: Vec<(&str, String)> = vec![
        ("token", token.to_owned()),
        ("lang", "zh_CN".to_string()),
        ("f", "json".to_string()),
        ("ajax", "1".to_string()),
        ("AppMsgId", media_id.to_owned()),
    ];
    let resp = post_form_with_cookies(&url, &form, cookie)?;
    let ret = resp["base_resp"]["ret"].as_i64().unwrap_or(-1);
    if ret != 0 {
        return Err(AppError::PushFailed {
            message: format!("delete_draft: ret={ret}"),
            ip_hint: None,
        });
    }
    Ok(())
}

/// Delete a draft via the browser/cookie session, bypassing the IP whitelist
/// (errcode 40164) that blocks the appsecret delete endpoint from non-allowlisted
/// egress IPs. This mirrors the cookie deletion `push` already uses for stale
/// drafts, so `delete-draft` works from any network — not just an allowlisted IP.
///
/// Returns a hard error (never a silent skip) if the id is not a numeric AppMsgId
/// the cookie endpoint can address, or if no valid login session exists.
pub fn delete_draft_cookie_session(media_id: &str) -> Result<String, AppError> {
    let retry = format!("moonpub delete-draft {media_id}");
    if !media_id.chars().all(|c| c.is_ascii_digit()) {
        return Err(AppError::InvalidMediaId {
            media_id: media_id.to_owned(),
            reason: "cookie sessions only delete numeric AppMsgIds — delete it in the WeChat backend instead",
        });
    }
    tokio::runtime::Runtime::new()
        .map_err(|e| AppError::AutomationFailed {
            message: format!("tokio runtime: {e}"),
        })?
        .block_on(async {
            let mode = BrowserProfileMode::from_temporary_flag(false);
            let session_path = match session_file_for(&mode) {
                Some(p) if p.exists() => p,
                _ => {
                    return Err(AppError::CookieSessionRequired {
                        message: "session.json 不存在，cookie 模式无法删除草稿".to_owned(),
                        retry,
                    });
                }
            };
            let session = open_browser(true, &mode)
                .await
                .map_err(|e| AppError::AutomationFailed { message: e })?;
            let browser = session.browser;
            let page = session.page;
            if !try_restore_session(&browser, &page, &mode).await {
                return Err(AppError::CookieSessionRequired {
                    message:
                        "cookie 会话已过期或失效（跳转到了登录页），请先 `moonpub login` 重新扫码"
                            .to_owned(),
                    retry,
                });
            }
            let url = page.url().await.unwrap_or(None).unwrap_or_default();
            let token = url
                .split("token=")
                .nth(1)
                .and_then(|t| t.split('&').next())
                .unwrap_or("")
                .to_owned();
            if token.is_empty() {
                return Err(AppError::CookieSessionRequired {
                    message: "未能从后台 URL 提取 token".to_owned(),
                    retry,
                });
            }
            let cookie_header = build_cookie_header(&session_path, &retry)?;
            drop(browser);
            delete_draft_cookie(&token, &cookie_header, media_id)?;
            Ok(format!("已删除草稿(浏览器会话): {media_id}"))
        })
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{
        build_create_draft_form, cookie_header_from_json, cookie_is_expired,
        delete_draft_cookie_session, draft_orphan_message, first_image_url, form_escape,
        parse_material_response, persist_media_id, post_form_with_cookies, push_article_cookie,
        push_wechat_draft_cookie, read_image_for_upload,
    };

    /// session.json 里同时有微信域、别的域、空名和已过期项时，只有「微信域 +
    /// 有名字 + 没过期」的会被拼进 Cookie 头。掺进别的域的 cookie 会让整次
    /// 请求被拒，所以这是产品路径而不是洁癖。
    #[test]
    fn cookie_header_keeps_only_live_wechat_cookies() {
        let json = r#"[
            {"name":"bizuin","value":"1","domain":".weixin.qq.com","expires":-1},
            {"name":"slave_sid","value":"2","domain":"mp.weixin.qq.com","expires":1900000000},
            {"name":"stale","value":"3","domain":".weixin.qq.com","expires":1700000000},
            {"name":"sid","value":"4","domain":".google.com","expires":-1},
            {"name":"","value":"5","domain":".weixin.qq.com","expires":-1}
        ]"#;
        let header =
            cookie_header_from_json(json, 1_800_000_000.0, "moonpub push a.md").expect("header");
        assert_eq!(header, "bizuin=1; slave_sid=2", "{header}");
    }

    /// 全部过期时必须就地报 `CookieSessionRequired` 并说清「已过期」，而不是
    /// 拼出一个必然被微信拒绝的头，让人对着远端 ret 码猜。
    #[test]
    fn cookie_header_reports_expiry_when_every_wechat_cookie_is_stale() {
        let json = r#"[
            {"name":"a","value":"1","domain":".weixin.qq.com","expires":1700000000},
            {"name":"b","value":"2","domain":".weixin.qq.com","expires":1700000001}
        ]"#;
        let err = cookie_header_from_json(json, 1_800_000_000.0, "moonpub push a.md").unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("2 个 weixin.qq.com cookie 均已过期"), "{msg}");
        assert!(msg.contains("moonpub login"), "{msg}");
    }

    /// 一个微信 cookie 都没有时，文案要指向「session.json 内容不对」，不能
    /// 误报成过期——否则会让人以为重新扫码一次就能好。
    #[test]
    fn cookie_header_distinguishes_missing_from_expired() {
        let json = r#"[{"name":"sid","value":"4","domain":".google.com","expires":-1}]"#;
        let err = cookie_header_from_json(json, 1_800_000_000.0, "moonpub push a.md").unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("无 weixin.qq.com 的 cookie"), "{msg}");
        assert!(!msg.contains("过期"), "{msg}");
    }

    /// 畸形 JSON 报 `PushFailed` 而不是 panic。
    #[test]
    fn cookie_header_rejects_malformed_session_json() {
        let err =
            cookie_header_from_json("not json", 1_800_000_000.0, "moonpub push a.md").unwrap_err();
        assert!(err.to_string().contains("parse failed"), "{err}");
    }

    /// 过期判定只认「明确给出且已经过去」的 expires：`-1` / 缺失 / null /
    /// 非数字一律当不过期。反向误判会让人以为登录失效并白扫一次码。
    #[test]
    fn cookie_expiry_only_trusts_an_explicit_past_timestamp() {
        let now = 1_800_000_000.0;
        let expired = |v: serde_json::Value| cookie_is_expired(&v, now);
        assert!(
            !expired(serde_json::json!({"expires": -1})),
            "-1 表示不设过期"
        );
        assert!(!expired(serde_json::json!({})), "缺失当不过期");
        assert!(
            !expired(serde_json::json!({"expires": null})),
            "null 当不过期"
        );
        assert!(
            !expired(serde_json::json!({"expires": "soon"})),
            "非数字当不过期"
        );
        assert!(
            !expired(serde_json::json!({"expires": now + 1.0})),
            "未来不算过期"
        );
        assert!(
            expired(serde_json::json!({"expires": now})),
            "刚好到期算过期"
        );
        assert!(
            expired(serde_json::json!({"expires": now - 1.0})),
            "过去算过期"
        );
    }

    /// 域名判定按后缀，不做子串匹配。`notweixin.qq.com` 与
    /// `weixin.qq.com.cn` 含同一段子串却不是微信的域。
    #[test]
    fn wechat_domain_matches_suffix_not_substring() {
        assert!(crate::wechat::is_wechat_domain(".weixin.qq.com"));
        assert!(crate::wechat::is_wechat_domain("mp.weixin.qq.com"));
        assert!(crate::wechat::is_wechat_domain("weixin.qq.com"));
        assert!(!crate::wechat::is_wechat_domain("notweixin.qq.com"));
        assert!(!crate::wechat::is_wechat_domain("weixin.qq.com.cn"));
        assert!(!crate::wechat::is_wechat_domain("evil.com"));
    }

    /// 正文图和封面上传共用同一道本地校验。这里钉住三条：非 jpg/png 拒绝、
    /// 超过 1 MB 拒绝、合法文件原样返回文件名与字节。三条都是纯文件操作，
    /// 不需要 Chrome。
    #[test]
    fn local_upload_gate_mirrors_the_wechat_limits() {
        let dir = std::env::temp_dir().join(format!(
            "moonpub-upload-gate-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or_default()
        ));
        std::fs::create_dir_all(&dir).expect("create temp dir");

        let gif = dir.join("a.gif");
        std::fs::write(&gif, b"GIF89a").expect("write gif");
        let err = read_image_for_upload(&gif).unwrap_err().to_string();
        assert!(err.contains("仅支持 jpg/png"), "{err}");

        let big = dir.join("big.png");
        std::fs::write(
            &big,
            vec![0u8; (crate::image_prep::MAX_IMAGE_BYTES + 1) as usize],
        )
        .expect("write oversized png");
        let err = read_image_for_upload(&big).unwrap_err().to_string();
        assert!(err.contains("超过 1MB"), "{err}");

        let ok = dir.join("ok.PNG");
        std::fs::write(&ok, b"PNGDATA").expect("write png");
        let (name, data) = read_image_for_upload(&ok).expect("png under cap");
        assert_eq!(name, "ok.PNG");
        assert_eq!(data, b"PNGDATA");
    }

    /// 两个 cookie 入口在**进浏览器之前**先校验文章路径。给一个非 `.md` 文件，
    /// 它们必须报 InvalidArticlePath，而不是假装推送成功。变异测试曾把这两个
    /// 函数的返回值整体换成 `Ok(常量)`，因为它们是真 Chrome 边界、没人测到——
    /// 这条失败路径不需要浏览器，正好把这些「假装成功」的变异全部抓住。
    #[test]
    fn cookie_push_rejects_a_non_article_path_without_launching_a_browser() {
        let dir = std::env::temp_dir();
        let not_an_article = Path::new("definitely-not-an-article.txt");
        let cfg = crate::config::Config::default();

        let err = futures::executor::block_on(push_wechat_draft_cookie(
            &dir,
            not_an_article,
            false,
            false,
            &cfg,
        ))
        .expect_err("非 .md 路径必须报错");
        assert!(
            matches!(err, crate::error::AppError::InvalidArticlePath(_)),
            "got {err:?}"
        );

        // 外层 wrapper 也走同一道校验（它只是包了 Tokio runtime）。
        let err = push_article_cookie(&dir, not_an_article, false, false, &cfg)
            .expect_err("非 .md 路径必须报错");
        assert!(
            matches!(err, crate::error::AppError::InvalidArticlePath(_)),
            "got {err:?}"
        );
    }

    /// cookie 推送同样过 AI 标识硬闸：AI 生成未声明 wechat 时在开浏览器 /
    /// 查 session 之前拒（`ship` cookie 模式直达这里，不经 push 入口）。
    #[test]
    fn cookie_push_refuses_undeclared_ai_before_browser() {
        let dir = std::env::temp_dir().join(format!(
            "moonpub-cookie-ai-gate-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or_default()
        ));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let article = dir.join("demo.md");
        std::fs::write(
            &article,
            "---\ntitle: 普通标题\nai_content: generated\n---\n\n正文。\n",
        )
        .expect("write article");
        std::fs::write(dir.join("demo.draft.json"), "{}").expect("write draft json");
        let cfg = crate::config::Config::default();

        let err = push_article_cookie(&dir, &article, false, false, &cfg)
            .expect_err("undeclared AI article must block cookie push");
        assert!(
            matches!(
                err,
                crate::error::AppError::BuildFailed { step: "push", .. }
            ),
            "got {err:?}"
        );
        assert!(
            err.to_string().contains("ai_declared 未包含 wechat"),
            "{err}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 非数字 id 在**进浏览器之前**就该被拒绝：开一个 Chrome 去撞 API 只会
    /// 让用户多等十几秒，还拿到一句「接口报错」。
    #[test]
    fn cookie_delete_rejects_non_numeric_ids_before_launching_a_browser() {
        let err = delete_draft_cookie_session("R1LkThumb").expect_err("must reject");
        assert!(
            matches!(
                err,
                crate::error::AppError::InvalidMediaId { ref media_id, .. } if media_id == "R1LkThumb"
            ),
            "got {err:?}"
        );
    }

    fn draft_json_with_content(content: &str) -> String {
        serde_json::json!({
            "articles": [{
                "title": "测试标题",
                "author": "作者",
                "digest": "摘要",
                "content": content
            }]
        })
        .to_string()
    }

    fn form_value<'a>(form: &'a [(&str, String)], key: &str) -> &'a str {
        form.iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| v.as_str())
            .unwrap_or("")
    }

    #[test]
    fn first_image_url_picks_first_https_src() {
        let html = r#"<p><img src="local.png"><img src="https://mmbiz.qpic.cn/a.jpg"><img src="https://x.com/b.png"></p>"#;
        assert_eq!(
            first_image_url(html).as_deref(),
            Some("https://mmbiz.qpic.cn/a.jpg")
        );
    }

    #[test]
    fn first_image_url_none_without_https() {
        assert_eq!(first_image_url(r#"<img src="cover.png">"#), None);
    }

    #[test]
    fn form_escape_keeps_unreserved_chars() {
        assert_eq!(form_escape("abcXYZ0129-_.~"), "abcXYZ0129-_.~");
    }

    #[test]
    fn form_escape_encodes_spaces_and_symbols() {
        assert_eq!(form_escape("a b&c=d"), "a%20b%26c%3Dd");
    }

    #[test]
    fn form_escape_encodes_chinese() {
        // 中文 → percent-encoded UTF-8 bytes
        assert_eq!(form_escape("标题"), "%E6%A0%87%E9%A2%98");
    }

    #[test]
    fn create_draft_form_prefers_explicit_cover_url() -> Result<(), Box<dyn std::error::Error>> {
        let draft = draft_json_with_content(r#"<img src="https://body.example/a.jpg">"#);
        let form = build_create_draft_form(
            "token-1",
            &draft,
            "https://cover.example/cover.jpg",
            "12345",
        )?;

        assert_eq!(form_value(&form, "token"), "token-1");
        assert_eq!(form_value(&form, "fileid0"), "12345");
        assert_eq!(
            form_value(&form, "cdn_url0"),
            "https://cover.example/cover.jpg"
        );
        assert_eq!(
            form_value(&form, "cdn_235_1_url0"),
            "https://cover.example/cover.jpg"
        );
        assert_eq!(
            form_value(&form, "cdn_1_1_url0"),
            "https://cover.example/cover.jpg"
        );
        Ok(())
    }

    #[test]
    fn create_draft_form_uses_fileid_without_body_image_fallback()
    -> Result<(), Box<dyn std::error::Error>> {
        let draft = draft_json_with_content(r#"<img src="https://body.example/a.jpg">"#);
        let form = build_create_draft_form("token-1", &draft, "", "12345")?;

        assert_eq!(form_value(&form, "fileid0"), "12345");
        assert_eq!(form_value(&form, "cdn_url0"), "");
        assert_eq!(form_value(&form, "cdn_235_1_url0"), "");
        assert_eq!(form_value(&form, "cdn_1_1_url0"), "");
        Ok(())
    }

    #[test]
    fn create_draft_form_falls_back_to_first_body_https_image()
    -> Result<(), Box<dyn std::error::Error>> {
        let draft = draft_json_with_content(
            r#"<img src="local.png"><img src="https://body.example/a.jpg">"#,
        );
        let form = build_create_draft_form("token-1", &draft, "", "")?;

        assert_eq!(form_value(&form, "fileid0"), "");
        assert_eq!(form_value(&form, "cdn_url0"), "https://body.example/a.jpg");
        Ok(())
    }

    /// 草稿 JSON 缺 `articles` / 空数组 / 不是数组时必须报错，而不是 panic：
    /// `serde_json` 的 `Index` 对越界索引直接 panic，会把「草稿文件坏了」变成
    /// 进程崩溃。
    #[test]
    fn create_draft_form_rejects_draft_json_without_articles() {
        for draft in [
            r#"{"articles":[]}"#,
            r#"{}"#,
            r#"{"articles":{"title":"T"}}"#,
        ] {
            let err = build_create_draft_form("token-1", draft, "", "").unwrap_err();
            assert!(err.to_string().contains("no articles"), "{draft}: {err}");
        }
    }

    #[test]
    fn material_response_accepts_numeric_content_as_cover_fileid()
    -> Result<(), Box<dyn std::error::Error>> {
        let outcome =
            parse_material_response(r#"{"base_resp":{"ret":0},"content":"98765","cdn_url":""}"#)?;

        assert_eq!(outcome.fileid.as_deref(), Some("98765"));
        assert_eq!(outcome.url, None);
        Ok(())
    }

    #[test]
    fn orphan_draft_message_names_the_media_id_after_a_successful_rollback() {
        let message =
            draft_orphan_message("a", "1234567", "/art/a.media_id: Permission denied", Ok(()));

        // 没记下 id 时，这个号是用户唯一的线索——回滚成功也得写出来，
        // 否则日志里连「刚才建了哪一份」都查不到。
        assert!(message.contains("1234567"), "{message}");
        assert!(message.contains("回滚"), "{message}");
        assert!(message.contains("Permission denied"), "{message}");
    }

    #[test]
    fn orphan_draft_message_tells_the_user_what_to_do_when_rollback_fails() {
        let message = draft_orphan_message(
            "a",
            "1234567",
            "/art/a.media_id: No space left on device",
            Err("ret=200002".to_owned()),
        );

        assert!(message.contains("1234567"), "{message}");
        assert!(message.contains("手动删除"), "{message}");
        assert!(message.contains("ret=200002"), "{message}");
    }

    #[test]
    fn a_recorded_media_id_never_triggers_a_rollback() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("a.media_id");

        let mut rolled_back = false;
        persist_media_id(&path, "a", "1234567", |_| {
            rolled_back = true;
            Ok(())
        })?;

        assert!(!rolled_back, "记下来了就不该去动微信端的草稿");
        assert_eq!(std::fs::read_to_string(&path)?, "1234567");
        Ok(())
    }

    #[test]
    fn an_unwritable_media_id_rolls_back_the_draft_it_just_created()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        // 拿一个普通文件当目录用，`fs::write` 必然失败，不需要改权限位。
        let blocker = dir.path().join("blocker");
        std::fs::write(&blocker, "x")?;
        let path = blocker.join("a.media_id");

        let mut rolled_back: Option<String> = None;
        let err = persist_media_id(&path, "a", "1234567", |id| {
            rolled_back = Some(id.to_owned());
            Ok(())
        })
        .expect_err("写不进去就该报错");

        assert_eq!(
            rolled_back.as_deref(),
            Some("1234567"),
            "回滚必须针对这次新建的那一份"
        );
        let message = err.to_string();
        assert!(message.contains("1234567"), "{message}");
        assert!(message.contains("回滚"), "{message}");
        Ok(())
    }

    /// cookie 通道的每个 URL 都带 `token=<微信后台 token>`，而 ureq 2.x 的
    /// `Display` 会把完整 URL 写进错误串——`format!("http_post: {e}")` 就是把
    /// 后台 token 印进 stderr 和 `--json` 输出。
    ///
    /// 前提（Display 确实带 URL）由 `src/http_client.rs::
    /// error_text_never_carries_the_request_url` 钉住，这里钉的是「这条通道真的
    /// 走了安全出口」：打一个关着的端口，消息里不许出现 token。
    #[test]
    fn a_failed_cookie_request_never_prints_the_console_token() {
        let url = "http://127.0.0.1:1/cgi-bin/operate_appmsg?token=CONSOLE_TOKEN&lang=zh_CN";
        let err = post_form_with_cookies(url, &[("k", "v".to_owned())], "bizuin=1")
            .expect_err("关着的端口必须失败");
        let message = err.to_string();
        assert!(!message.contains("CONSOLE_TOKEN"), "{message}");
        assert!(!message.contains("token="), "{message}");
        assert!(message.contains("http_post"), "操作名要留下来：{message}");
    }

    /// 响应体是不可信文本：`upload_image json:` / `响应缺少可用 url/fileid` 印
    /// 出来的 `raw:` 必须先过脱敏，否则一个带 token 的错误页会把凭据交出去。
    #[test]
    fn a_broken_material_response_never_prints_a_token_from_the_body() {
        let body = "not json, see https://mp.weixin.qq.com/x?token=LEAKED";
        let err = parse_material_response(body)
            .err()
            .expect("不是 JSON 就该报错");
        let message = err.to_string();
        assert!(!message.contains("LEAKED"), "{message}");
        assert!(message.contains("token=***"), "{message}");
        assert!(message.contains("not json"), "原始体要留下来：{message}");
    }
}
