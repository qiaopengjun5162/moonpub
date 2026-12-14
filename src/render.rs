//! Article-level rendering: frontmatter → HTML + WeChat draft JSON.
//!
//! The actual Markdown → HTML transformation lives in `crate::markdown`; this
//! module only orchestrates file I/O, path resolution, footer injection, and
//! the final draft JSON shape.

use std::borrow::Cow;
use std::fs;
use std::io::Read;
use std::path::Path;

use crate::article::{parse_frontmatter, strip_frontmatter, strip_wechat_footer, wechat_title};
use crate::config::Config;
use crate::error::AppError;
use crate::footer;
use crate::json_util::escape_json;
use crate::markdown::md_to_wechat_html;
use crate::status::add_status_note;
use crate::theme;
use crate::wechat::WechatClient;

/// Render a single Markdown article into `.html` and `.draft.json`.
pub fn render_article(
    articles_dir: &Path,
    article: &Path,
    author: &str,
    thumb_media_id: &str,
    theme_name: &str,
    cover_html: Option<&str>,
    footer_cfg: &footer::FooterConfig,
) -> Result<String, AppError> {
    let article = crate::article::resolve_article_path(articles_dir, article);
    if article.extension().and_then(|e| e.to_str()) != Some("md") {
        return Err(AppError::InvalidArticlePath(article));
    }

    let md = fs::read_to_string(&article).map_err(|source| AppError::Io {
        path: article.clone(),
        source,
    })?;

    let front = parse_frontmatter(&md);
    let body = strip_frontmatter(&md);
    let body = strip_wechat_footer(body);

    // Per-article overrides take priority over caller-supplied values.
    let effective_author = front.wechat_author.as_deref().unwrap_or(author);
    // 空主题名等于「没配」，必须回落到默认主题。
    //
    // `[wechat] theme = ""` 在 TOML 里是合法写法，用户手上就有一份这样的
    // 配置；`check` 早就把空值过滤成 `default`，`render` 却把空串原样送进
    // 校验，直接报 `invalid theme name: `。后果不是"排版差一点"，而是**完全
    // 渲染不出新 HTML**：命令失败、旧 HTML 留在盘上，随后的 push 推的还是
    // 旧产物，线上就一直停在老排版上——2026-11-19 那次"代码老竖排、改了也
    // 没用"正是这样卡住的。空值按未设置处理，与 `check` 对齐。
    let effective_theme = front
        .theme
        .as_deref()
        .unwrap_or(theme_name)
        .trim()
        .to_owned();
    let effective_theme = if effective_theme.is_empty() {
        "default".to_owned()
    } else {
        effective_theme
    };
    let effective_theme = effective_theme.as_str();

    // A typo like `blu-print` used to fall through to the default theme while
    // the command still reported success. Reject it at the input boundary so
    // the rendered HTML always reflects the theme the caller asked for.
    if !theme::Theme::is_known_name(effective_theme) {
        return Err(AppError::InvalidThemeName(effective_theme.to_owned()));
    }

    let t = theme::Theme::from_name(effective_theme);
    // `layout: quote` 走引文固定版式：字体/字号/颜色/装饰全部由 quote 模块写死，
    // 不吃主题配色，也不挂页脚（参考号是干干净净的一段引文 + 出处）。
    //
    // 引文版式没有照片分段的位置，正文里一旦出现 Markdown 图片就回落普通主题，
    // 并明确告知——静默丢图比排版不统一严重得多。
    let wants_quote_layout = front.is_quote_layout();
    let has_images = body.contains("![");
    if wants_quote_layout && has_images {
        eprintln!(
            "  ⚠ layout: quote 不支持正文图片（会丢照片），已回落普通主题渲染；引文版式只用于纯文字引文"
        );
    }
    let is_quote_layout = wants_quote_layout && !has_images;
    let dir = article
        .parent()
        .ok_or_else(|| AppError::InvalidArticlePath(article.clone()))?;
    let html_body = if is_quote_layout {
        crate::quote::render_quote_article(&front, body, dir)?
    } else {
        md_to_wechat_html(body, &t)
    };
    // 2026-08-25: 封面 HTML 不再嵌入正文。
    //
    // 此前 `cover_html` 会整段拼到正文开头（<main class="cover"
    // data-cover-style=…> 标题 + digest + tag + 作者）。微信编辑器会剥离
    // 封面样式表，只留下裸 DOM，导致已发布文章正文顶部出现
    // "WEB3 · DEV Paxon Qiao" 这类构建 tag 文字（D17/D18/D19 线上文章实测）。
    // 封面作为 thumb_media_id 图片已单独设置，本地预览看 .cover.html/.cover.png，
    // 正文不需要再嵌一份封面模板。参数保留仅为兼容现有调用方，后续大版本清理。
    let _ = cover_html;
    let body_with_cover = html_body;

    let mut final_footer = footer_cfg.clone();
    // Per-article footer fields imply the user wants the footer even when the
    // global [footer] section is disabled.
    if front.footer_variant.is_some()
        || front.footer_qrcode.is_some()
        || front.footer_qrcode_note.is_some()
    {
        final_footer.enabled = true;
    }
    if let Some(variant) = front.footer_variant.as_deref() {
        final_footer.variant = variant.to_owned();
    }
    if let Some(qrcode) = front.footer_qrcode.as_deref() {
        final_footer.qrcode = qrcode.to_owned();
    }
    if let Some(qrcode_note) = front.footer_qrcode_note.as_deref() {
        final_footer.qrcode_note = qrcode_note.to_owned();
    }

    // Resolve qrcode and follow_image relative to the articles root so
    // footer.rs can read the file and inline it as a data URI, and so
    // upload_local_images (which resolves relative to article_dir) gets an
    // absolute path. 两条曾经各写一遍，见 `resolve_footer_asset`。
    final_footer.qrcode = resolve_footer_asset(articles_dir, &final_footer.qrcode).into_owned();
    if footer_asset_unreadable(&final_footer.qrcode) {
        eprintln!(
            "  ⚠ footer qrcode 路径不存在或不可读：{}；群二维码将不会显示",
            final_footer.qrcode
        );
    }

    // Resolve follow_image the same way: relative paths are anchored to the
    // articles root so footer.rs can read the file and inline it as a data URI
    // (WeChat strips/ignores bare relative <img src> in the editor otherwise).
    let abs_follow: String;
    let resolved_follow = if final_footer.follow_image.is_empty()
        || final_footer.follow_image.starts_with("http://")
        || final_footer.follow_image.starts_with("https://")
        || final_footer.follow_image.starts_with('/')
    {
        &final_footer.follow_image
    } else {
        abs_follow = articles_dir
            .join(&final_footer.follow_image)
            .to_string_lossy()
            .into_owned();
        &abs_follow
    };
    final_footer.follow_image = resolved_follow.to_owned();
    let full_html = if is_quote_layout {
        // 引文版式的页脚是「标准结尾去掉入群二维码」那一版，不是整段砍掉：
        // 用户 2026-12-14 说「不要二维码了 其它的要的」。
        let ending = footer::render_footer_brief(&final_footer, &t);
        crate::quote::append_quote_footer(&body_with_cover, &ending)
    } else {
        wrap_wechat_html(&body_with_cover, &t, &final_footer)
    };

    let title = wechat_title(&front, &md);
    // Only use explicit digest from frontmatter. If empty, WeChat auto-extracts.
    let digest = front.digest.clone().unwrap_or_default();

    let slug = article
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or_else(|| AppError::InvalidArticlePath(article.clone()))?;

    let html_path = dir.join(format!("{slug}.html"));
    let json_path = dir.join(format!("{slug}.draft.json"));

    let preview_html = if is_quote_layout {
        crate::quote::wrap_quote_document(&full_html)
    } else {
        wrap_preview_html(&full_html)
    };
    fs::write(&html_path, &preview_html).map_err(|source| AppError::Io {
        path: html_path.clone(),
        source,
    })?;

    let draft_json = build_draft_json(
        &title,
        effective_author,
        &digest,
        &full_html,
        thumb_media_id,
    );
    fs::write(&json_path, &draft_json).map_err(|source| AppError::Io {
        path: json_path.clone(),
        source,
    })?;

    // 记下「这份 HTML 出自哪份 Markdown、哪个版本」。整套新鲜度判断从此有事实
    // 可依，而不是靠 mtime 与某个旧 bug 的样式签名去推断。
    crate::provenance::write(&article, &html_path, crate::provenance::RENDERER_VERSION)?;

    let status_note = add_status_note(articles_dir, slug, "rendered", "");

    // 三个路径都印工作区相对形式：`next:` 那一行是要被原样粘回去执行的，
    // 绝对路径又长又带 `/private` 前缀，`html:` / `draft:` 则是用户要打开的文件。
    let shown_html = crate::human_path::display_path(articles_dir, &html_path);
    let shown_json = crate::human_path::display_path(articles_dir, &json_path);
    let shown_md = crate::human_path::display_path(articles_dir, &article);

    Ok(format!(
        "rendered\n  html:  {shown_html}\n  draft: {shown_json}\nnext: moonpub preview {shown_md}\nstep: open the rendered article in your browser{status_note}"
    ))
}

/// footer 资源路径的解析规则：空值、`http://`、`https://`、`/` 开头的绝对路径
/// 原样保留，其余按 articles 根目录解析成 owned。
///
/// 这段判据原先在 `render_article` 里抄了两份（qrcode 与 follow_image 各一份），
/// 2026-12-14 首轮变异测试因此在两个位置各种下三枚 `||`→`&&`，六枚全部存活——
/// 夹具只喂了「空值」和「相对路径」两种形状，`is_empty()` 一短路，后面三个
/// 操作数就再没人真正取过。收拢成一个函数、并直接对它做单元测试，是为了让
/// 「远程地址被当成相对路径 join 上 articles 根目录」这件事有人守。
fn resolve_footer_asset<'a>(articles_dir: &Path, raw: &'a str) -> Cow<'a, str> {
    if raw.is_empty()
        || raw.starts_with("http://")
        || raw.starts_with("https://")
        || raw.starts_with('/')
    {
        Cow::Borrowed(raw)
    } else {
        Cow::Owned(articles_dir.join(raw).to_string_lossy().into_owned())
    }
}

/// 解析后的本地 footer 资源是不是读不到：空值与远程地址不算，本地路径必须是文件。
///
/// 这个判据唯一的效果是往 stderr 打一行提醒（渲染本身照旧，二维码 `<img>` 由
/// `footer.rs` 自己跳过）。正因为只有 stderr，它整族变异体在首轮全部存活——
/// 没有断言看得见 stderr。抽成纯函数直接测，守的是「路径写错了却一声不吭」。
fn footer_asset_unreadable(resolved: &str) -> bool {
    !resolved.is_empty()
        && !resolved.starts_with("http://")
        && !resolved.starts_with("https://")
        && !Path::new(resolved).is_file()
}

/// Wrap the rendered body in the theme's outer section and append the footer.
fn wrap_wechat_html(body: &str, theme: &theme::Theme, footer_cfg: &footer::FooterConfig) -> String {
    let ending = footer::render_footer(footer_cfg, theme);
    format!(
        "<section style=\"{}\">\n\n{body}\n\n{ending}\n\n</section>\n",
        theme.section_style()
    )
}

/// 只在 `style="…"` 属性里认 `white-space:pre*`。
///
/// 判据的锚点是「旧二进制把值写进了属性」，不是「文章提到了这个词」。整篇
/// 搜字符串会把一篇讲 CSS 的文章（正文或代码块里就有 `white-space:pre`）
/// 一直判成旧产物——作者只能永远加 `--render`，闸门反而变成了摆设。
///
/// 做法：命中 `white-space` 后确认后面跟 `: pre*`，再回看最近的 `<`，
/// 若这之间没有 `>`（即仍在标签内部）且出现过 `style=`，才算真正的声明。
/// 正文和代码里的同样字符串前面一定有标签的 `>`，因此天然被排除。
fn declares_pre_wrapping(html: &str) -> bool {
    const PROP: &str = "white-space";
    let lower = html.to_ascii_lowercase();
    // 用 `match_indices` 而不是手推 `from`：`from = at + PROP.len()` 是循环的**推进量**，
    // 换成 `-` 之后索引倒回去、同一个 `white-space` 被反复找到，函数永不返回。首轮
    // 实测它就记成 Timeout（SIGTERM 在 116 秒，连带 392 个测试没跑完）——那是变异后
    // 永不返回，不是等价变异。声明式写法没有可变的推进量；留下的 `at + PROP.len()`
    // 只决定「从哪里开始看后缀」，换成 `*` / `-` 要么越界 panic、要么看到错误的字符，
    // 两种都会当场红，不会挂住。语义逐字节相同（同样是不重叠匹配、按字节位置给出）。
    for (at, _) in lower.match_indices(PROP) {
        let after = lower[at + PROP.len()..].trim_start();
        let Some(after_colon) = after.strip_prefix(':') else {
            continue;
        };
        if !after_colon.trim_start().starts_with("pre") {
            continue;
        }
        let tag_start = lower[..at].rfind('<').unwrap_or(0);
        let prefix = &lower[tag_start..at];
        if !prefix.contains('>') && prefix.contains("style=") {
            return true;
        }
    }
    false
}

/// `push` 会原样复用磁盘上的 `.html` / `.draft.json`，不会自动重渲。2026-11-18 的
/// 线上事故正是这样复发的：渲染器已经修好，盘上还是旧 HTML，`push` 一路推上去，
/// 读者看到的仍是竖排代码——而作者以为"已经修了"。
///
/// 判据分两层，先看事实再看推断：
///
/// 1. 有 `<slug>.render.json`（0.4.34 起 `render` 会写）就以记录为准。三个指纹
///    互相独立，命中哪一条说哪一条（见 `provenance`）：
///    - `source_blake3` 对不上 → **硬失败**：改了正文没重渲，推上去就是旧内容。
///    - `artifact_blake3` / `renderer_version` 对不上 → 只提示，不拦。手改产物
///      可能是有意的；换版本渲染也不代表这份 HTML 一定错（只是那次修复未必在里面）。
/// 2. 没有记录（0.4.33 及更早的产物）才回落到两个旧推断：产物里的
///    `white-space:pre*` 签名、以及 Markdown 的 mtime 晚于 HTML。
///
/// `white-space:pre*` 那条与记录无关，任何时候都查：当前渲染器从不输出这个值
/// （`#228` 起每行显式写 `normal`），出现即旧二进制遗留——而旧二进制写出的记录
/// 本身也可能是陈旧的。
///
/// 没有 HTML 时返回 `Ok`：那是 `NoHtml` 该报的错，交给后续流程给出更准的提示。
pub(crate) fn ensure_render_is_fresh(
    article: &Path,
    dir: &Path,
    slug: &str,
) -> Result<(), AppError> {
    let html_path = dir.join(format!("{slug}.html"));
    let Ok(html) = fs::read_to_string(&html_path) else {
        return Ok(());
    };
    if declares_pre_wrapping(&html) {
        return Err(AppError::StaleRender {
            html: html_path,
            reason:
                "the HTML still carries `white-space:pre*`, a signature only old binaries emit, \
                     so code blocks will topple one token per line in the WeChat editor"
                    .to_owned(),
        });
    }
    if let Some(drift) =
        crate::provenance::drift(article, &html_path, crate::provenance::RENDERER_VERSION)?
    {
        if let Some(mismatch) = &drift.source {
            return Err(AppError::StaleRender {
                html: html_path,
                reason: format!(
                    "the Markdown changed after this HTML was rendered (recorded {}, now {}), \
                     so the draft would publish stale content",
                    crate::provenance::short_hash(&mismatch.recorded),
                    crate::provenance::short_hash(&mismatch.current)
                ),
            });
        }
        for warning in drift.warnings() {
            eprintln!("⚠ {warning}");
        }
        return Ok(());
    }
    let modified = |p: &Path| fs::metadata(p).ok().and_then(|m| m.modified().ok());
    if let (Some(md_time), Some(html_time)) = (modified(article), modified(&html_path))
        && md_time > html_time
    {
        return Err(AppError::StaleRender {
            html: html_path,
            reason: "the Markdown is newer than the rendered HTML, so the draft would publish \
                     stale content"
                .to_owned(),
        });
    }
    Ok(())
}

fn wrap_preview_html(content: &str) -> String {
    format!(
        "<!doctype html>\n<html lang=\"zh-CN\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>MoonPub Preview</title>\n</head>\n<body style=\"margin:0;background:#f6f7f9;padding:24px 12px;\">\n<main style=\"box-sizing: border-box; max-width: 720px; margin: 0 auto; background:#fff; padding:28px 24px; box-shadow:0 12px 36px rgba(15,23,42,0.08);\">\n{content}\n</main>\n</body>\n</html>\n"
    )
}

/// If frontmatter has a `cover` field, resolve it to a WeChat thumb_media_id.
///
/// Supports:
///   - HTTP URLs: download → upload to WeChat
///   - Local absolute paths: upload directly
///   - Local relative paths: resolve relative to article directory → upload
pub fn resolve_cover_thumb(
    front: &crate::article::Frontmatter,
    _cfg: &Config,
    dir: &Path,
    slug: &str,
    client: &WechatClient,
    token: &str,
) -> Result<Option<String>, AppError> {
    // 没有显式 cover 时回退到 `moonpub cover --screenshot` 的同目录产物，
    // 否则 thumb_media_id 为空，微信会拿正文第一张图当封面。
    let (file_path, is_temp) = match &front.cover {
        None => {
            // 扩展名必须走 `cover::COVER_EXTENSIONS` 同一份清单，不能写死 png：
            // `ship` 下载远程封面按 Content-Type / 魔数落盘，产出的是 `.cover.jpg`，
            // 而 `cover_image_path` 认三种扩展名。写死 png 时这里静默返回 None，
            // draft.json 于是完全不带 thumb_media_id，微信 draft/update 直接报
            // 40007 invalid media_id —— 报错指向 media_id，真凶是封面扩展名
            // （2026-12-13 照片文章实测，绕过去要靠 frontmatter 显式写 cover:）。
            let Some(generated) = crate::cover::COVER_EXTENSIONS
                .iter()
                .map(|ext| dir.join(format!("{slug}.cover.{ext}")))
                .find(|p| p.exists())
            else {
                return Ok(None);
            };
            (generated, false)
        }
        Some(src) if src.starts_with("http://") || src.starts_with("https://") => {
            // Download the cover image to a temp file
            let resp = crate::http_client::agent_for(src)?
                .get(src)
                .call()
                .map_err(|e| AppError::PushFailed {
                    // 走 error_text：ureq 的 `Display` 会把完整 URL 写进错误串，
                    // 封面 URL 带签名参数时就等于把凭据抄进报错（见 http_policy 的扫描）。
                    message: format!(
                        "failed to download cover image: {}",
                        crate::http_client::error_text(&e)
                    ),
                    ip_hint: None,
                })?;
            let mut buf = Vec::new();
            resp.into_reader()
                .read_to_end(&mut buf)
                .map_err(|e| AppError::PushFailed {
                    message: format!("failed to read cover image: {e}"),
                    ip_hint: None,
                })?;
            let ext = cover_extension_from_url(src);
            let tmp = dir.join(format!("_cover_download.{ext}"));
            std::fs::write(&tmp, &buf).map_err(|source| AppError::Io {
                path: tmp.clone(),
                source,
            })?;
            (tmp, true)
        }
        Some(src) => {
            // 绝对路径直接使用；相对路径以文章目录为基准。
            // 不能用 starts_with('/') 判断，Windows 盘符路径不以 / 开头。
            let p = Path::new(src);
            let p = if p.is_absolute() {
                p.to_path_buf()
            } else {
                dir.join(p)
            };
            (p, false)
        }
    };
    if !file_path.exists() {
        return Ok(None);
    }
    let media_id = client.upload_image(token, &file_path)?;
    // Clean up temp download
    if is_temp {
        let _ = std::fs::remove_file(&file_path);
    }
    Ok(Some(media_id))
}

/// Extension of a remote cover URL, taken from its **path** only.
///
/// Taking the last dot of the whole URL made `?token=a.b` produce a filename
/// like `_cover_download.com/cover` (parent directory missing → write fails)
/// and `?v=1.2` label PNG bytes as `.2` (uploaded as `image/jpeg`). The allowed
/// spellings come from the same `COVER_EXTENSIONS` constant the other cover
/// paths use, so a new format cannot be accepted in one place only.
pub(crate) fn cover_extension_from_url(url: &str) -> &str {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    let name = path.rsplit('/').next().unwrap_or("");
    let Some((_, ext)) = name.rsplit_once('.') else {
        return "jpg";
    };
    if crate::cover::COVER_EXTENSIONS.contains(&ext) {
        ext
    } else {
        "jpg"
    }
}

/// Build the JSON payload expected by WeChat's draft/add API.
pub fn build_draft_json(
    title: &str,
    author: &str,
    digest: &str,
    content: &str,
    thumb_media_id: &str,
) -> String {
    // WeChat counts the digest in UTF-16 units (an emoji is 2). The push path
    // already bounds it with `wechat::bound_digest`; do the same at the render
    // boundary so the stored draft.json matches what preflight promises and
    // what WeChat will actually accept. Counting `chars()` here used to write
    // 100 emoji = 200 units into a field capped at 120.
    let digest = crate::wechat::bound_digest(digest);
    // Hand-build JSON to keep zero deps.
    // WeChat draft/add API rejects empty thumb_media_id (error 40007).
    let thumb_field = if thumb_media_id.is_empty() {
        String::new()
    } else {
        format!(
            ",\n      \"thumb_media_id\": \"{}\"",
            escape_json(thumb_media_id)
        )
    };
    format!(
        "{{\n  \"articles\": [\n    {{\n      \"title\": \"{}\",\n      \"author\": \"{}\",\n      \"digest\": \"{}\",\n      \"content\": \"{}\"{thumb_field}\n    }}\n  ]\n}}\n",
        escape_json(title),
        escape_json(author),
        escape_json(&digest),
        escape_json(content),
    )
}

#[cfg(test)]
mod tests {
    use std::fs;

    use crate::app::run;
    use crate::article::parse_frontmatter;
    use crate::cli::Options;
    use crate::config::Config;
    use crate::footer;
    use crate::mock_wechat::MockWechat;
    use crate::render::{
        build_draft_json, cover_extension_from_url, render_article, resolve_cover_thumb,
    };
    use crate::test_helpers::{create_file, temp_root};
    use crate::wechat::WechatClient;

    /// 旧二进制写的 HTML 会带着 `white-space:pre*` 这个签名。`push` 以前照单
    /// 全收，于是「渲染器修好了、线上还是旧排版」——2026-11-18 的事故正是这样
    /// 复发的。这道闸的作用是让陈旧的产物在联网之前就失败。
    #[test]
    fn push_rejects_html_written_by_an_old_renderer() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("stale-render-old-binary")?;
        let md = root.join("a.md");
        create_file(&md, "---\ntitle: T\n---\n\n正文。\n")?;
        create_file(
            &root.join("a.html"),
            r#"<section><p style="margin:0;white-space:pre-wrap;">let x = 1;</p></section>"#,
        )?;

        let err = crate::render::ensure_render_is_fresh(&md, &root, "a")
            .expect_err("an HTML carrying white-space:pre* must not be pushed as-is");
        let msg = err.to_string();
        assert!(
            msg.contains("white-space:pre"),
            "报错要说清是哪个签名，实际: {msg}"
        );
        assert!(msg.contains("--render"), "报错要给出重渲命令，实际: {msg}");
        Ok(())
    }

    /// 判据只在 `style` 属性里生效。一篇讲 CSS 的文章，正文、行内代码、代码块
    /// 里都会出现 `white-space:pre`——整篇搜字符串会把它当成旧产物，从此每次推送
    /// 都被拦，用户只能永远加 `--render`，闸门反而失去意义。
    #[test]
    fn prose_that_mentions_pre_wrapping_is_not_a_stale_artifact()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("stale-render-prose")?;
        let md = root.join("a.md");
        let html = root.join("a.html");
        create_file(&md, "---\ntitle: T\n---\n\n讲 white-space:pre 的文章。\n")?;
        create_file(
            &html,
            r#"<section><p style="margin:0;white-space:normal;">旧二进制会写 <code>white-space:pre-wrap</code>，而 <code>white-space: pre</code> 也不行。</p></section>"#,
        )?;
        // 让产物比源新，隔离出「属性判据」这一条单独验证
        let file = fs::File::options().write(true).open(&html)?;
        file.set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(60))?;

        crate::render::ensure_render_is_fresh(&md, &root, "a")
            .expect("正文里提到 white-space:pre 不是旧产物");

        // 同样的字符串落进 style 属性就必须拦，否则收窄变成了放水
        assert!(crate::render::declares_pre_wrapping(
            r#"<p style="white-space:pre-wrap;">x</p>"#
        ));
        assert!(crate::render::declares_pre_wrapping(
            r#"<p style="white-space: pre;">x</p>"#
        ));
        // 冒号**前**有空格也是同一个声明。注入测试证明删掉 `after` 上的
        // `trim_start()` 全量照绿——没有任何夹具喂过这种写法，这条宽容会在无声中
        // 变成「不宽容」也没人发现。钉住它不是发明需求，而是让将来的改动必须显式选边。
        assert!(crate::render::declares_pre_wrapping(
            r#"<p style="white-space :pre-wrap;">x</p>"#
        ));
        assert!(!crate::render::declares_pre_wrapping(
            r#"<p style="white-space:normal;">white-space:pre</p>"#
        ));
        Ok(())
    }

    /// 改了 Markdown 却没重渲，是最常见的静默错误：产物存在、内容却是上一版。
    #[test]
    fn push_rejects_html_older_than_its_markdown() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("stale-render-older-html")?;
        let md = root.join("a.md");
        let html = root.join("a.html");
        create_file(&md, "---\ntitle: T\n---\n\n新正文。\n")?;
        create_file(&html, r#"<section><p>旧正文</p></section>"#)?;

        // 把产物时间拨回一分钟，避免依赖文件系统的 mtime 精度。
        let file = fs::File::options().write(true).open(&html)?;
        file.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(60))?;

        let err = crate::render::ensure_render_is_fresh(&md, &root, "a")
            .expect_err("HTML older than the Markdown must not be pushed as-is");
        assert!(err.to_string().contains("Markdown is newer"), "实际: {err}");
        Ok(())
    }

    /// 产物比源新时不该打扰用户——否则每次 push 都得加 `--render`，闸就白设了。
    #[test]
    fn fresh_render_passes_the_staleness_gate() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("stale-render-fresh")?;
        let md = root.join("a.md");
        create_file(
            &root.join("a.html"),
            r#"<section><p style="margin:0;white-space:normal;">let x = 1;</p></section>"#,
        )?;
        create_file(&md, "---\ntitle: T\n---\n\n正文。\n")?;
        let html = root.join("a.html");
        let file = fs::File::options().write(true).open(&html)?;
        file.set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(60))?;

        crate::render::ensure_render_is_fresh(&md, &root, "a")?;
        Ok(())
    }

    /// 记录比 mtime 可靠的地方：`git checkout` / `cp` 会把 mtime 拨新，旧闸门于是
    /// 放行；记录只看内容，改没改一目了然。这条用例刻意把 Markdown 的 mtime 拨到
    /// 产物之前——旧判据会认为「产物更新，可以推」，记录必须把它拦住。
    #[test]
    fn the_render_record_catches_edits_that_mtime_misses() -> Result<(), Box<dyn std::error::Error>>
    {
        let root = temp_root("stale-render-record")?;
        let md = root.join("a.md");
        let html = root.join("a.html");
        create_file(&md, "---\ntitle: T\n---\n\n旧正文。\n")?;
        create_file(&html, r#"<section><p>旧正文</p></section>"#)?;
        crate::provenance::write(&md, &html, crate::provenance::RENDERER_VERSION)?;

        // 改正文，再把 mtime 拨回去：只看时间戳的话这里是「产物更新」。
        create_file(&md, "---\ntitle: T\n---\n\n新正文。\n")?;
        let file = fs::File::options().write(true).open(&md)?;
        file.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(60))?;

        let err = crate::render::ensure_render_is_fresh(&md, &root, "a")
            .expect_err("改了 Markdown 就必须重渲，不能靠 mtime 蒙过去");
        let msg = err.to_string();
        assert!(
            msg.contains("changed after this HTML was rendered"),
            "报错要说清是源变了，实际: {msg}"
        );
        assert!(msg.contains("--render"), "报错要给出重渲命令，实际: {msg}");
        Ok(())
    }

    /// 换版本渲染只提示不拦：`--render` 一次就能刷新，但老产物未必是错的，
    /// 天天硬拦会让闸门变成噪音。
    #[test]
    fn a_record_from_another_binary_does_not_block_the_push()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("stale-render-older-record")?;
        let md = root.join("a.md");
        let html = root.join("a.html");
        create_file(&md, "---\ntitle: T\n---\n\n正文。\n")?;
        create_file(&html, r#"<section><p>正文</p></section>"#)?;
        crate::provenance::write(&md, &html, "0.3.1")?;

        crate::render::ensure_render_is_fresh(&md, &root, "a").expect("换版本渲染只提示，不该拦");
        Ok(())
    }

    /// 渲染完最想干的事是「看一眼」——所以下一步必须是 preview，而不是让人自己猜。
    #[test]
    fn render_output_points_at_preview() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("render-next")?;
        let md_path = root.join("demo.md");
        create_file(&md_path, "---\ntitle: T\n---\n\n正文。\n")?;

        let output = render_article(
            &root,
            &md_path,
            "A",
            "t",
            "default",
            None,
            &footer::FooterConfig::default(),
        )?;

        // 印的是工作区相对路径，和 `status` 列表里的那一行逐字相同——
        // 用户在两个命令之间复制粘贴时，看到的必须是同一个字符串。
        assert!(output.contains("next: moonpub preview demo.md"), "{output}");
        assert!(output.contains("  html:  demo.html"), "{output}");
        assert!(output.contains("  draft: demo.draft.json"), "{output}");
        assert!(output.contains("step: "), "{output}");

        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn render_produces_html_and_draft_json() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("render-basic")?;
        let md_path = root.join("demo.md");
        create_file(
            &md_path,
            "---\ntitle: 测试文章标题\ndigest: 这是摘要\n---\n\n正文第一段。\n",
        )?;

        render_article(
            &root,
            &md_path,
            "Test Author",
            "thumb123",
            "default",
            None,
            &footer::FooterConfig::default(),
        )?;

        let html = fs::read_to_string(root.join("demo.html"))?;
        assert!(
            html.starts_with("<!doctype html>"),
            "本地预览应有 HTML 文档头"
        );
        assert!(
            html.contains("<meta charset=\"utf-8\">"),
            "本地预览应声明 UTF-8"
        );
        assert!(
            html.contains("max-width: 720px"),
            "本地预览应模拟微信阅读宽度"
        );
        assert!(
            html.contains("box-sizing: border-box"),
            "本地预览卡片实际外宽不应被 padding 撑大"
        );
        assert!(html.contains("margin: 0 auto"), "本地预览应居中显示");
        assert!(html.contains("<section"), "缺少 section 容器");
        assert!(html.contains("正文第一段"), "正文未渲染");

        let json_str = fs::read_to_string(root.join("demo.draft.json"))?;
        assert!(json_str.contains("\"title\": \"测试文章标题\""));
        assert!(json_str.contains("\"author\": \"Test Author\""));
        assert!(json_str.contains("\"digest\": \"这是摘要\""));
        assert!(json_str.contains("\"thumb_media_id\": \"thumb123\""));
        assert!(
            !json_str.contains("<!doctype html>"),
            "微信 draft JSON 不应包含本地预览外壳"
        );

        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn render_rejects_unknown_theme_name_from_both_sources()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("render-bad-theme")?;

        // Path 1: a typo in article frontmatter.
        let typo_md = root.join("typo.md");
        create_file(
            &typo_md,
            "---\ntitle: 拼错主题\ntheme: blu-print\n---\n\n正文。\n",
        )?;
        let err = render_article(
            &root,
            &typo_md,
            "Author",
            "",
            "default",
            None,
            &footer::FooterConfig::default(),
        )
        .expect_err("a typo'd theme must fail, not degrade to default");
        assert!(
            matches!(&err, crate::error::AppError::InvalidThemeName(name) if name == "blu-print"),
            "unexpected error: {err}"
        );
        assert!(!root.join("typo.html").exists(), "no HTML on invalid theme");

        // Path 2: a typo in the caller-supplied theme (config in production).
        let plain_md = root.join("plain.md");
        create_file(&plain_md, "---\ntitle: 正常\n---\n\n正文。\n")?;
        let err = render_article(
            &root,
            &plain_md,
            "Author",
            "",
            "BLUEPRINT",
            None,
            &footer::FooterConfig::default(),
        )
        .expect_err("a typo'd configured theme must fail");
        assert!(
            matches!(&err, crate::error::AppError::InvalidThemeName(name) if name == "BLUEPRINT"),
            "unexpected error: {err}"
        );
        assert!(
            !root.join("plain.html").exists(),
            "no HTML on invalid theme"
        );

        fs::remove_dir_all(root)?;
        Ok(())
    }

    /// 空主题名 = 没配，必须回落到默认主题，而不是让整条渲染命令失败。
    ///
    /// 用户配置里 `[wechat] theme = ""` 是真实存在的写法；`render` 曾经把空串
    /// 原样送进校验并报 `invalid theme name: `，于是新 HTML 永远生成不出来、
    /// 盘上一直躺着旧产物，push 出去的还是老排版。
    #[test]
    fn empty_theme_falls_back_to_default_instead_of_blocking_render()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("render-empty-theme")?;
        let md = root.join("empty.md");
        create_file(&md, "---\ntitle: 空主题\n---\n\n正文。\n")?;
        let html_path = root.join("empty.html");

        render_article(
            &root,
            &md,
            "Author",
            "",
            "",
            None,
            &footer::FooterConfig::default(),
        )?;
        let empty = fs::read_to_string(&html_path)?;
        assert!(empty.contains("正文"), "空主题也要渲染出正文");

        render_article(
            &root,
            &md,
            "Author",
            "",
            "   ",
            None,
            &footer::FooterConfig::default(),
        )?;
        let blank = fs::read_to_string(&html_path)?;
        assert_eq!(empty, blank, "空串与纯空白都该等价于默认主题");

        render_article(
            &root,
            &md,
            "Author",
            "",
            "default",
            None,
            &footer::FooterConfig::default(),
        )?;
        let explicit = fs::read_to_string(&html_path)?;
        assert_eq!(empty, explicit, "空主题必须与显式 default 完全一致");

        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn render_still_accepts_hyphenated_names_and_aliases() -> Result<(), Box<dyn std::error::Error>>
    {
        let root = temp_root("render-valid-theme")?;
        let md_path = root.join("alias.md");
        create_file(
            &md_path,
            "---\ntitle: 主题别名\ntheme: ai_lab\n---\n\n正文。\n",
        )?;
        render_article(
            &root,
            &md_path,
            "Author",
            "",
            "default",
            None,
            &footer::FooterConfig::default(),
        )?;
        let html = fs::read_to_string(root.join("alias.html"))?;
        assert!(
            html.contains("background:"),
            "valid alias must still render"
        );
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn cover_html_not_embedded_into_body() -> Result<(), Box<dyn std::error::Error>> {
        // 2026-08-25 回归测试：封面模板不得拼进正文（微信剥离 CSS 后
        // 会露出 "WEB3 · DEV Paxon Qiao" 裸 tag，D17/D18/D19 线上文章实测）。
        let root = temp_root("render-cover-no-embed")?;
        let md_path = root.join("demo.md");
        create_file(
            &md_path,
            "---\ntitle: 测试文章标题\ndigest: 这是摘要\n---\n\n正文第一段。\n",
        )?;

        let cover = "<main class=\"cover\" data-cover-style=\"geek-black\"><div class=\"tag\">WEB3 · DEV</div><h1>测试文章标题</h1><p>Paxon Qiao</p></main>";
        render_article(
            &root,
            &md_path,
            "Test Author",
            "thumb123",
            "default",
            Some(cover),
            &footer::FooterConfig::default(),
        )?;

        let html = fs::read_to_string(root.join("demo.html"))?;
        let json_str = fs::read_to_string(root.join("demo.draft.json"))?;
        assert!(
            !html.contains("data-cover-style"),
            "本地预览不应嵌入封面 HTML"
        );
        assert!(
            !json_str.contains("data-cover-style"),
            "微信推送正文不应嵌入封面 HTML"
        );
        assert!(
            !json_str.contains("WEB3 · DEV"),
            "tag 文字不得泄漏进微信正文"
        );

        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn render_enables_footer_when_frontmatter_has_footer_fields()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("render-footer-auto-enable")?;
        let md_path = root.join("article.md");
        create_file(
            &md_path,
            "---\ntitle: T\nfooter_variant: community\nfooter_qrcode: Context/assets/group.png\n---\n\n正文。\n",
        )?;
        create_file(&root.join("Context/assets/group.png"), "fake-png-data")?;

        render_article(
            &root,
            &md_path,
            "作者",
            "",
            "default",
            None,
            &footer::FooterConfig::default(),
        )?;

        let html = fs::read_to_string(root.join("article.html"))?;
        assert!(
            html.contains("群二维码"),
            "frontmatter footer_qrcode 应自动启用 footer"
        );
        assert!(
            html.contains("src=\"data:image/png;base64,"),
            "本地二维码应嵌入为 data URI"
        );

        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn render_enables_footer_when_frontmatter_has_qrcode_note_only()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("render-footer-note-auto-enable")?;
        let md_path = root.join("article.md");
        create_file(
            &md_path,
            "---\ntitle: T\nfooter_qrcode_note: \"请先关注公众号\\n再扫码入群\"\n---\n\n正文。\n",
        )?;

        render_article(
            &root,
            &md_path,
            "作者",
            "",
            "default",
            None,
            &footer::FooterConfig::default(),
        )?;

        let html = fs::read_to_string(root.join("article.html"))?;
        assert!(html.contains("请先关注公众号<br>"));
        assert!(html.contains("再扫码入群"));
        assert!(!html.contains("群二维码"));

        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn render_applies_article_footer_variant_and_qrcode_overrides()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("render-footer-override")?;
        let md_path = root.join("article.md");
        create_file(
            &md_path,
            "---\ntitle: T\nfooter_variant: community\nfooter_qrcode: Context/assets/group.png\nfooter_qrcode_note: 先关注公众号，再扫码入群\n---\n\n正文。\n",
        )?;
        create_file(&root.join("Context/assets/group.png"), "png-bytes")?;

        let footer_cfg = footer::FooterConfig {
            enabled: true,
            variant: "minimal".to_owned(),
            title: "社群标题".to_owned(),
            qrcode: String::new(),
            ..footer::FooterConfig::default()
        };
        render_article(&root, &md_path, "作者", "", "default", None, &footer_cfg)?;

        let html = fs::read_to_string(root.join("article.html"))?;
        assert!(html.contains("社群标题"));
        assert!(html.contains("先关注公众号，再扫码入群"));
        assert!(html.contains("src=\"data:image/png;base64,"));

        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn render_digest_falls_back_to_first_paragraph() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("render-digest")?;
        let md_path = root.join("article.md");
        create_file(
            &md_path,
            "---\ntitle: 标题\n---\n\n## 一级标题\n\n第一段文字内容。\n",
        )?;

        render_article(
            &root,
            &md_path,
            "作者",
            "",
            "default",
            None,
            &footer::FooterConfig::default(),
        )?;

        let json_str = fs::read_to_string(root.join("article.draft.json"))?;
        assert!(json_str.contains("第一段文字内容"), "摘要应取自第一段正文");

        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn render_markdown_elements() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("render-elements")?;
        let md_path = root.join("elem.md");
        create_file(
            &md_path,
            "---\ntitle: T\n---\n\n## 章节标题\n\n**粗体** 和 *斜体* 和 `代码`。\n\n> 引用文字\n\n---\n",
        )?;

        render_article(
            &root,
            &md_path,
            "a",
            "",
            "default",
            None,
            &footer::FooterConfig::default(),
        )?;

        let html = fs::read_to_string(root.join("elem.html"))?;
        assert!(html.contains("<h2 "), "h2 未渲染");
        assert!(html.contains("<strong "), "strong 未渲染");
        assert!(html.contains("<em>"), "em 未渲染");
        assert!(html.contains("<span style=\"background"), "行内代码未渲染");
        assert!(html.contains("border-left: 4px solid"), "blockquote 未渲染");
        assert!(html.contains("width:42px;height:2px"), "hr 未渲染");

        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn render_uses_config_author_and_thumb() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("render-config")?;
        let cfg_path = root.join("moonpub.toml");
        create_file(
            &cfg_path,
            "[wechat]\nauthor = \"从配置读\"\nthumb_media_id = \"cfg_thumb\"\n",
        )?;
        let md_path = root.join("article.md");
        create_file(&md_path, "---\ntitle: T\n---\n\n正文。\n")?;

        let options = Options::parse([
            "--config".to_owned(),
            cfg_path.to_str().unwrap().to_owned(),
            "--articles".to_owned(),
            root.to_str().unwrap().to_owned(),
            "render".to_owned(),
            md_path.to_str().unwrap().to_owned(),
        ])?;
        run(&options)?;

        let json_str = fs::read_to_string(root.join("article.draft.json"))?;
        assert!(json_str.contains("\"author\": \"从配置读\""));
        assert!(json_str.contains("\"thumb_media_id\": \"cfg_thumb\""));

        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn render_cli_flag_overrides_config() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("render-override")?;
        let cfg_path = root.join("moonpub.toml");
        create_file(
            &cfg_path,
            "[wechat]\nauthor = \"配置作者\"\nthumb_media_id = \"cfg_thumb\"\n",
        )?;
        let md_path = root.join("article.md");
        create_file(&md_path, "---\ntitle: T\n---\n\n正文。\n")?;

        let options = Options::parse([
            "--config".to_owned(),
            cfg_path.to_str().unwrap().to_owned(),
            "--articles".to_owned(),
            root.to_str().unwrap().to_owned(),
            "render".to_owned(),
            md_path.to_str().unwrap().to_owned(),
            "--author".to_owned(),
            "命令行作者".to_owned(),
            "--thumb".to_owned(),
            "cli_thumb".to_owned(),
        ])?;
        run(&options)?;

        let json_str = fs::read_to_string(root.join("article.draft.json"))?;
        assert!(json_str.contains("\"author\": \"命令行作者\""));
        assert!(json_str.contains("\"thumb_media_id\": \"cli_thumb\""));

        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn build_draft_json_omits_thumb_when_empty() {
        let json = build_draft_json("标题", "作者", "摘要", "<p>内容</p>", "");
        assert!(
            !json.contains("thumb_media_id"),
            "空 thumb 不应出现在 JSON 里"
        );
        assert!(json.contains("\"title\": \"标题\""));
        assert!(json.contains("\"author\": \"作者\""));
    }

    #[test]
    fn build_draft_json_includes_thumb_when_set() {
        let json = build_draft_json("标题", "作者", "摘要", "<p>内容</p>", "media_abc123");
        assert!(json.contains("\"thumb_media_id\": \"media_abc123\""));
    }

    fn draft_digest(json: &str) -> String {
        let value: serde_json::Value =
            serde_json::from_str(json).expect("draft json must be valid");
        value["articles"][0]["digest"]
            .as_str()
            .expect("digest must be a string")
            .to_owned()
    }

    #[test]
    fn build_draft_json_truncates_digest_by_chars_not_bytes() {
        let digest = "中".repeat(100); // 100 chars, 300 bytes
        let json = build_draft_json("标题", "作者", &digest, "<p>内容</p>", "");
        assert_eq!(
            draft_digest(&json),
            digest,
            "100 个汉字（300 字节）应完整保留"
        );
    }

    #[test]
    fn build_draft_json_digest_exact_120_mixed_chars_unchanged() {
        let digest = format!("{}{}", "a".repeat(115), "中".repeat(5)); // 120 chars, 130 bytes
        let json = build_draft_json("标题", "作者", &digest, "<p>内容</p>", "");
        let got = draft_digest(&json);
        assert_eq!(got.chars().count(), 120, "恰好 120 字符不应被截断");
        assert_eq!(got, digest);
    }

    #[test]
    fn build_draft_json_digest_121_chars_truncated_to_120_utf16_units() {
        let digest = "中".repeat(121); // 121 UTF-16 units, 363 bytes
        let json = build_draft_json("标题", "作者", &digest, "<p>内容</p>", "");
        let got = draft_digest(&json);
        assert_eq!(
            crate::wechat::digest_units(&got),
            crate::wechat::DIGEST_MAX_UNITS,
            "应按微信的 UTF-16 单位口径截到上限"
        );
        assert_eq!(got, format!("{}…", "中".repeat(119)));
    }

    #[test]
    fn build_draft_json_short_digest_unchanged() {
        let json = build_draft_json("标题", "作者", "摘要", "<p>内容</p>", "");
        assert_eq!(draft_digest(&json), "摘要");
    }

    #[test]
    fn build_draft_json_digest_ascii_121_truncated_to_120() {
        let json = build_draft_json("标题", "作者", &"a".repeat(121), "<p>内容</p>", "");
        assert_eq!(draft_digest(&json), format!("{}…", "a".repeat(119)));
    }

    #[test]
    fn build_draft_json_bounds_emoji_digest_by_utf16_units() {
        // 100 emoji = 100 chars but 200 UTF-16 units. The old chars().count()
        // cut wrote a digest WeChat rejects, while preflight promised 120.
        let json = build_draft_json("标题", "作者", &"😀".repeat(100), "<p>内容</p>", "");
        let got = draft_digest(&json);
        assert!(
            crate::wechat::digest_units(&got) <= crate::wechat::DIGEST_MAX_UNITS,
            "emoji digest must fit WeChat's UTF-16 limit"
        );
        assert!(got.ends_with('…'), "truncation must be visible");
        assert!(got.chars().count() < 100, "emoji must count as 2 units");
    }

    #[test]
    fn cover_extension_from_url_ignores_query_and_fragment() {
        assert_eq!(cover_extension_from_url("https://example.com/a.png"), "png");
        assert_eq!(
            cover_extension_from_url("https://example.com/a.png?v=1.2"),
            "png"
        );
        assert_eq!(
            cover_extension_from_url("https://example.com/a.jpeg#section"),
            "jpeg"
        );
        assert_eq!(
            cover_extension_from_url("https://example.com/cover?token=abc"),
            "jpg",
            "a query must not become part of the temp filename"
        );
        assert_eq!(
            cover_extension_from_url("https://example.com/a.webp?v=1"),
            "jpg",
            "spellings outside COVER_EXTENSIONS fall back to jpg"
        );
    }

    #[test]
    fn frontmatter_cover_field_is_parsed() {
        let md = "---\ntitle: 测试\ncover: ./my-cover.jpg\n---\n\n正文。\n";
        let front = parse_frontmatter(md);
        assert_eq!(front.cover.as_deref(), Some("./my-cover.jpg"));
    }

    #[test]
    fn resolve_cover_thumb_skips_nonexistent_file() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("cover-nonexistent")?;
        let dir = root.join("Articles/drafts");
        fs::create_dir_all(&dir)?;
        let front = parse_frontmatter("---\ntitle: T\ncover: missing.jpg\n---\n\n正文\n");
        let client = WechatClient::new("fake_appid", "fake_secret");
        let result = resolve_cover_thumb(
            &front,
            &Config::default(),
            &dir,
            "demo",
            &client,
            "fake_token",
        );
        assert!(
            result.is_ok(),
            "nonexistent cover should return Ok(None), not error"
        );
        assert!(result.unwrap().is_none(), "nonexistent cover file → None");
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn resolve_cover_thumb_downloads_and_fails_for_bad_url()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("cover-http")?;
        let dir = root.join("Articles/drafts");
        fs::create_dir_all(&dir)?;
        let front = parse_frontmatter(
            "---\ntitle: T\ncover: https://invalid.example/not-found.jpg\n---\n\n正文\n",
        );
        let client = WechatClient::new("fake_appid", "fake_secret");
        let result = resolve_cover_thumb(
            &front,
            &Config::default(),
            &dir,
            "demo",
            &client,
            "fake_token",
        );
        // Bad URL → download fails → returns error
        assert!(result.is_err());
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn resolve_cover_thumb_returns_none_when_no_cover_field()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("cover-none")?;
        let dir = root.join("Articles/drafts");
        fs::create_dir_all(&dir)?;
        let front = parse_frontmatter("---\ntitle: T\n---\n\n正文\n");
        let client = WechatClient::new("fake_appid", "fake_secret");
        let result = resolve_cover_thumb(
            &front,
            &Config::default(),
            &dir,
            "demo",
            &client,
            "fake_token",
        );
        assert!(result.is_ok());
        assert!(result.unwrap().is_none(), "no cover field → None");
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn resolve_cover_thumb_falls_back_to_generated_cover_png()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("cover-generated")?;
        let dir = root.join("Articles/drafts");
        fs::create_dir_all(&dir)?;
        fs::write(dir.join("demo.cover.png"), b"fake-png-bytes")?;
        let mock = MockWechat::start([r#"{"media_id":"COVER_MEDIA"}"#]);
        let client = WechatClient::with_base_url("appid", "secret", mock.base_url());
        let front = parse_frontmatter("---\ntitle: T\n---\n\n正文\n");

        let media_id =
            resolve_cover_thumb(&front, &Config::default(), &dir, "demo", &client, "tok")?
                .expect("generated cover should resolve");

        assert_eq!(media_id, "COVER_MEDIA");
        let requests = mock.requests();
        assert_eq!(requests.len(), 1);
        assert!(
            requests[0].path().contains("add_material"),
            "path: {}",
            requests[0].path()
        );
        fs::remove_dir_all(root)?;
        Ok(())
    }

    /// 回退分支必须认 `.cover.jpg`，不只是 `.cover.png`。
    ///
    /// 写死 png 时这个测试拿到的是 `None`（不是报错），draft.json 于是没有
    /// thumb_media_id，微信报 40007 —— 一个静默失败，所以必须钉住。
    #[test]
    fn resolve_cover_thumb_falls_back_to_a_generated_cover_jpg()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("cover-generated-jpg")?;
        let dir = root.join("Articles/drafts");
        fs::create_dir_all(&dir)?;
        fs::write(dir.join("demo.cover.jpg"), b"fake-jpg-bytes")?;
        let mock = MockWechat::start([r#"{"media_id":"COVER_JPG"}"#]);
        let client = WechatClient::with_base_url("appid", "secret", mock.base_url());
        let front = parse_frontmatter("---\ntitle: T\n---\n\n正文\n");

        let media_id =
            resolve_cover_thumb(&front, &Config::default(), &dir, "demo", &client, "tok")?
                .expect("a .cover.jpg must resolve just like a .cover.png");

        assert_eq!(media_id, "COVER_JPG");
        fs::remove_dir_all(root)?;
        Ok(())
    }

    /// 两种扩展名并存时按 `COVER_EXTENSIONS` 的偏好顺序取 png。
    ///
    /// 顺序是契约（`cover_extension_preference_order_is_pinned` 钉住清单本身），
    /// 这里钉住回退分支确实照着它走，而不是碰巧取到先创建的那个。
    #[test]
    fn resolve_cover_thumb_prefers_png_when_both_extensions_exist()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("cover-preference")?;
        let dir = root.join("Articles/drafts");
        fs::create_dir_all(&dir)?;
        // jpg 先落盘，png 后落盘：按创建顺序取会拿到 jpg。
        fs::write(dir.join("demo.cover.jpg"), b"fake-jpg-bytes")?;
        fs::write(dir.join("demo.cover.png"), b"fake-png-bytes")?;
        let mock = MockWechat::start([r#"{"media_id":"COVER_PNG"}"#]);
        let client = WechatClient::with_base_url("appid", "secret", mock.base_url());
        let front = parse_frontmatter("---\ntitle: T\n---\n\n正文\n");

        let media_id =
            resolve_cover_thumb(&front, &Config::default(), &dir, "demo", &client, "tok")?
                .expect("cover should resolve");

        assert_eq!(media_id, "COVER_PNG");
        let requests = mock.requests();
        let raw = String::from_utf8_lossy(&requests[0].body);
        assert!(raw.contains("demo.cover.png"), "上传的应是 png：{raw}");
        fs::remove_dir_all(root)?;
        Ok(())
    }

    /// 首轮 15 个存活里有 6 个是 footer 资源路径判据的 `||`→`&&`（qrcode 三份、
    /// follow_image 三份）。它们能活下来不是因为判据多余，而是夹具从不喂
    /// `http://` / `https://` / 绝对路径这三种形状——第一个操作数 `is_empty()`
    /// 一短路，后面三个从未被真正读过，放宽哪个都看不出区别。
    #[test]
    fn footer_assets_keep_remote_and_absolute_paths_and_only_join_relative_ones() {
        let root = std::path::Path::new("/articles");
        assert_eq!(&*crate::render::resolve_footer_asset(root, ""), "");
        assert_eq!(
            &*crate::render::resolve_footer_asset(root, "http://cdn/q.png"),
            "http://cdn/q.png",
            "http 远程地址不能被 join 上 articles 目录"
        );
        assert_eq!(
            &*crate::render::resolve_footer_asset(root, "https://cdn/q.png"),
            "https://cdn/q.png",
            "https 远程地址不能被 join 上 articles 目录"
        );
        assert_eq!(
            &*crate::render::resolve_footer_asset(root, "/abs/q.png"),
            "/abs/q.png",
            "绝对路径已经定位了，不能再拼一层 articles"
        );
        assert_eq!(
            &*crate::render::resolve_footer_asset(root, "ctx/q.png"),
            root.join("ctx/q.png").to_string_lossy(),
            "相对路径必须按 articles 根目录解析"
        );
    }

    /// 二维码路径写错时的那一行提醒只走 stderr，所以首轮它的 7 个变异体全活。
    /// 两头都要钉：漏提醒（路径错了不提示）是静默失败，误提醒（远程地址也报
    /// 「路径不存在」）会把正常的图床配置说成坏配置。
    #[test]
    fn footer_qrcode_warning_only_fires_for_an_unreadable_local_path()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("footer-qrcode-unreadable")?;
        let present = root.join("ok.png");
        create_file(&present, "png-bytes")?;

        assert!(
            crate::render::footer_asset_unreadable(&root.join("absent.png").to_string_lossy()),
            "本地路径读不到必须提醒"
        );
        assert!(
            !crate::render::footer_asset_unreadable(&present.to_string_lossy()),
            "读得到的本地路径不该提醒"
        );
        assert!(
            !crate::render::footer_asset_unreadable(""),
            "空值等于没配二维码，不是「配了但读不到」"
        );
        assert!(
            !crate::render::footer_asset_unreadable("http://cdn/q.png"),
            "http 地址不在本地，不能报路径不存在"
        );
        assert!(
            !crate::render::footer_asset_unreadable("https://cdn/q.png"),
            "https 地址同理"
        );

        fs::remove_dir_all(root)?;
        Ok(())
    }

    /// `footer_variant` / `footer_qrcode` / `footer_qrcode_note` 任一存在都要启用
    /// footer。首轮的 `92:9 replace || with &&` 存活，因为两条现成夹具要么同时给
    /// variant + qrcode，要么只给 note——「只有一个字段」的组合没人喂。
    #[test]
    fn each_footer_frontmatter_field_alone_enables_the_footer()
    -> Result<(), Box<dyn std::error::Error>> {
        // 只给 footer_variant：配置里带标题，启用与否在 HTML 里看得见。
        let root = temp_root("footer-variant-only")?;
        let md = root.join("article.md");
        create_file(
            &md,
            "---\ntitle: T\nfooter_variant: community\n---\n\n正文。\n",
        )?;
        let cfg = footer::FooterConfig {
            enabled: false,
            title: "社群标题".to_owned(),
            ..footer::FooterConfig::default()
        };
        render_article(&root, &md, "作者", "", "default", None, &cfg)?;
        let html = fs::read_to_string(root.join("article.html"))?;
        assert!(
            html.contains("社群标题"),
            "只有 footer_variant 时也必须启用 footer：{html}"
        );
        fs::remove_dir_all(root)?;

        // 只给 footer_qrcode：二维码必须真进 HTML（data URI）。
        let root = temp_root("footer-qrcode-only")?;
        let md = root.join("article.md");
        create_file(
            &md,
            "---\ntitle: T\nfooter_qrcode: ctx/group.png\n---\n\n正文。\n",
        )?;
        create_file(&root.join("ctx/group.png"), "png-bytes")?;
        render_article(
            &root,
            &md,
            "作者",
            "",
            "default",
            None,
            &footer::FooterConfig::default(),
        )?;
        let html = fs::read_to_string(root.join("article.html"))?;
        assert!(
            html.contains("src=\"data:image/png;base64,"),
            "只有 footer_qrcode 时也必须启用 footer：{html}"
        );
        fs::remove_dir_all(root)?;
        Ok(())
    }

    /// mtime 判据是「Markdown 比产物新」。两条现成用例都把时间拨了 ±60 秒，
    /// 没有一个「恰好相等」，于是首轮的 `replace > with >=` 存活。相等不是「源更新
    /// 了」，必须放行——否则同一秒内完成的 render+push 也会被拦。
    #[test]
    fn an_exactly_equal_mtime_does_not_trip_the_staleness_gate()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("stale-render-equal")?;
        let md = root.join("a.md");
        let html = root.join("a.html");
        create_file(&md, "---\ntitle: T\n---\n\n正文。\n")?;
        create_file(
            &html,
            r#"<section><p style="white-space:normal;">正文</p></section>"#,
        )?;
        let at = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        for path in [&md, &html] {
            let file = fs::File::options().write(true).open(path)?;
            file.set_modified(at)?;
        }

        crate::render::ensure_render_is_fresh(&md, &root, "a")
            .expect("mtime 相等不是「源比产物新」，不该拦");
        fs::remove_dir_all(root)?;
        Ok(())
    }

    /// 注入实证的盲区：把 `render_article` 里的 `provenance::write(...)` 整行删掉，
    /// 全量测试照绿。那一行是「推断式新鲜度判据」换成事实判据的全部意义：没记录，
    /// `ensure_render_is_fresh` 就静默退回 mtime 推断，而 `git checkout` / `cp` 会把
    /// mtime 拨新，「改了正文没重渲」这道 push 前最后的硬闸就此形同虚设。
    #[test]
    fn render_writes_the_provenance_record_the_staleness_gate_reads()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("render-provenance")?;
        let md = root.join("article.md");
        create_file(&md, "---\ntitle: T\n---\n\n正文。\n")?;
        render_article(
            &root,
            &md,
            "作者",
            "",
            "default",
            None,
            &footer::FooterConfig::default(),
        )?;

        let raw = fs::read_to_string(root.join("article.render.json"))
            .expect("render 必须把 provenance 记录写到产物旁边");
        for field in ["source_blake3", "artifact_blake3", "renderer_version"] {
            assert!(raw.contains(field), "记录要含 {field}：{raw}");
        }

        // 行为层再钉一次：改正文并把 mtime 拨到产物之前。只看时间戳会放行，
        // 只有「真的读了记录」才会硬拦。
        create_file(&md, "---\ntitle: T\n---\n\n新正文。\n")?;
        let file = fs::File::options().write(true).open(&md)?;
        file.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(60))?;
        let err = crate::render::ensure_render_is_fresh(&md, &root, "article")
            .expect_err("记录说正文变了，mtime 再新也不能放行");
        assert!(
            err.to_string()
                .contains("changed after this HTML was rendered"),
            "实际: {err}"
        );
        fs::remove_dir_all(root)?;
        Ok(())
    }

    /// draft JSON 是手拼的，`escape_json` 是它唯一的护栏。注入实证：把 title 的
    /// `escape_json(...)` 换成裸值，全量测试照绿——因为没有夹具喂过带引号的标题。
    /// 一个 `"` 就足以让整份 draft.json 不是合法 JSON，或让内容逃进别的字段。
    #[test]
    fn build_draft_json_escapes_every_field_the_author_controls() {
        let json = build_draft_json(
            r#"标题里有"引号"和\反斜杠"#,
            r#"作者"also"#,
            r#"摘要"digest"#,
            r#"<p>正文"content"换行</p>"#,
            r#"thumb\"id"#,
        );
        let value: serde_json::Value =
            serde_json::from_str(&json).expect("手拼的 draft JSON 必须能被解析");
        let article = &value["articles"][0];
        assert_eq!(
            article["title"].as_str().unwrap(),
            r#"标题里有"引号"和\反斜杠"#
        );
        assert_eq!(article["author"].as_str().unwrap(), r#"作者"also"#);
        assert_eq!(article["digest"].as_str().unwrap(), r#"摘要"digest"#);
        assert_eq!(
            article["content"].as_str().unwrap(),
            r#"<p>正文"content"换行</p>"#
        );
        assert_eq!(article["thumb_media_id"].as_str().unwrap(), r#"thumb\"id"#);
    }

    /// 注入实证：删掉 `resolve_cover_thumb` 里的 `remove_file` 清理，全量照绿。
    /// 后果是每发一次带远程封面的文章，就在文章目录留一个 `_cover_download.*`：
    /// 它会被 `status` 当作产物看见，也会被下一轮的封面扫到。
    #[test]
    fn resolve_cover_thumb_removes_the_temporary_download() -> Result<(), Box<dyn std::error::Error>>
    {
        let root = temp_root("cover-download-cleanup")?;
        let dir = root.join("Articles/drafts");
        fs::create_dir_all(&dir)?;
        // 第一应答给封面下载（内容是什么不重要，只要求 200），第二应答给上传。
        let mock = MockWechat::start([r#"{"bytes":"fake"}"#, r#"{"media_id":"REMOTE"}"#]);
        let front = parse_frontmatter(&format!(
            "---\ntitle: T\ncover: {}/cover.jpg\n---\n\n正文\n",
            mock.base_url()
        ));
        let client = WechatClient::with_base_url("appid", "secret", mock.base_url());

        let media_id =
            resolve_cover_thumb(&front, &Config::default(), &dir, "demo", &client, "tok")?
                .expect("远程封面应解析成 media_id");
        assert_eq!(media_id, "REMOTE");

        let leftovers: Vec<String> = fs::read_dir(&dir)?
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.starts_with("_cover_download"))
            .collect();
        assert!(
            leftovers.is_empty(),
            "临时下载必须清掉，实际留下: {leftovers:?}"
        );
        fs::remove_dir_all(root)?;
        Ok(())
    }

    /// 引文版式刻意**不挂页脚**：参考号那类读书号文末没有「关注/二维码」的推广
    /// 尾巴，用户 2026-12-14 明确「以后这种文章就不要二维码了 其它的要的」。
    ///
    /// 这条守的正是那个分界：**同一份启用页脚的配置**下，普通文章必须带页脚、
    /// `layout: quote` 必须不带。只在末端加一个 if 很容易在改 footer 时被顺手
    /// 抹平，所以两边都要断言，而不是只测「引文没有」。
    #[test]
    fn quote_layout_keeps_the_sign_off_line_but_drops_the_qrcode()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("quote-footer")?;
        let quote_md = root.join("q.md");
        create_file(
            &quote_md,
            "---\ntitle: \"引文\"\nlayout: quote\nheading: \"人生智慧录\"\n---\n\n> 一句话。\n\n> —— 选自　某人\n",
        )?;
        let normal_md = root.join("n.md");
        create_file(&normal_md, "---\ntitle: \"普通\"\n---\n\n普通正文。\n")?;

        let footer_cfg = footer::FooterConfig {
            enabled: true,
            title: String::from("加入「寻月阁」"),
            rules: String::from("入阁规矩"),
            qrcode_note: String::from("长按下方二维码即可入阁"),
            follow_text: String::from(
                "点个「赞」让我知道你喜欢，点个「推荐」让更多「寻月者」看到。",
            ),
            ..footer::FooterConfig::default()
        };

        render_article(&root, &quote_md, "作者", "", "mist", None, &footer_cfg)?;
        render_article(&root, &normal_md, "作者", "", "mist", None, &footer_cfg)?;

        let quote_html = fs::read_to_string(root.join("q.html"))?;
        let normal_html = fs::read_to_string(root.join("n.html"))?;

        // 收尾那句必须在，并且落在 677px 容器里（页脚上边框在 </main> 之前）。
        assert!(
            quote_html.contains("点个「赞」让我知道你喜欢"),
            "引文短文缺了标准结尾那句：{quote_html}"
        );
        assert!(
            quote_html.contains("margin-top:3em"),
            "页脚上边框不该被整段砍掉：{quote_html}"
        );
        let footer_at = quote_html.find("margin-top:3em").expect("footer present");
        let main_at = quote_html.rfind("</main>").expect("main closes");
        assert!(footer_at < main_at, "页脚跑到 677px 容器外了：{quote_html}");

        // 入群那半块必须消失：标题、规矩、二维码说明一条都不能剩。
        for gone in ["加入「寻月阁」", "入阁规矩", "长按下方二维码即可入阁"] {
            assert!(
                !quote_html.contains(gone),
                "引文短文不该带入群区块（{gone}）：{quote_html}"
            );
        }

        // 普通文章六件套照旧，一个都不能少——否则「引文没带」也可能只是页脚整体没了。
        for kept in [
            "加入「寻月阁」",
            "入阁规矩",
            "长按下方二维码即可入阁",
            "点个「赞」让我知道你喜欢",
        ] {
            assert!(
                normal_html.contains(kept),
                "普通文章少了（{kept}）：{normal_html}"
            );
        }
        Ok(())
    }
}
