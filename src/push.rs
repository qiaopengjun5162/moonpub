use std::fs;
use std::path::{Path, PathBuf};

use crate::article::{parse_frontmatter, resolve_article_path, wechat_title};
use crate::bundle::{ArticleStage, move_article_bundle};
use crate::config::Config;
use crate::error::AppError;
use crate::plugin::{PublishContext, PublishOutcome, PublishTarget, run_publish_target};
use crate::render::{build_draft_json, ensure_render_is_fresh, render_article};
use crate::status::add_status_note;
use crate::wechat::WechatClient;

pub struct WechatDraftTarget;

pub struct PushOutput {
    pub media_id: String,
    pub stage: &'static str,
    pub message: String,
}

impl PublishTarget for WechatDraftTarget {
    fn id(&self) -> &'static str {
        "wechat-draft"
    }

    fn display_name(&self) -> &'static str {
        "WeChat Draft"
    }

    fn requires_network(&self) -> bool {
        true
    }

    fn requires_browser(&self) -> bool {
        true
    }

    fn publish(&self, ctx: PublishContext<'_>) -> Result<PublishOutcome, AppError> {
        let message = push_wechat_draft(
            ctx.articles_dir,
            ctx.article,
            ctx.auto_render,
            ctx.temporary_profile,
            ctx.config,
        )?;
        Ok(PublishOutcome { message })
    }
}

pub fn push_article(
    articles_dir: &Path,
    article: &Path,
    auto_render: bool,
    cfg: &Config,
) -> Result<String, AppError> {
    let output = push_article_output(articles_dir, article, auto_render, false, cfg)?;
    Ok(output.message)
}

pub fn push_article_output(
    articles_dir: &Path,
    article: &Path,
    auto_render: bool,
    temporary_profile: bool,
    cfg: &Config,
) -> Result<PushOutput, AppError> {
    let outcome = run_publish_target(
        &WechatDraftTarget,
        PublishContext {
            articles_dir,
            article,
            auto_render,
            temporary_profile,
            config: cfg,
        },
    )?;
    let media_id =
        parse_media_id_from_message(&outcome.message).ok_or_else(|| AppError::PushFailed {
            message: "push output missing media_id".to_owned(),
            ip_hint: None,
        })?;
    Ok(PushOutput {
        media_id,
        stage: "ready",
        message: outcome.message,
    })
}

/// Result of the network half of a draft push, before browser automation.
#[derive(Debug)]
struct DraftPush {
    result: String,
    media_id: String,
    draft_title: String,
}

/// `push` 在联网前对盘上产物做的那一步。两条鉴权路径（AppSecret / cookie）
/// 都必须先过这里。
///
/// 抽成一个函数不是为了去重，而是因为这段判断以前在两条路径各写了一遍，
/// 两边漏掉的是同一条：`--render` 只在 `draft.json` 缺失时才生效。于是
/// `stale_render` 报错教人加的 `--render`，在「draft 存在 + 产物过期」这个
/// 最常见的组合下是空操作——照做一遍还是同一个错。共用一份判断，这种
/// 「两边一起错」就没有第二次机会。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RenderGate {
    /// 既没产物也没要求重渲：先 `render` 再说。
    NeedDraft,
    /// 用户明确要求重渲：无条件重来，不看产物新旧。
    Render,
    /// 复用产物，但先证明它不是旧的。
    VerifyFresh,
}

pub(crate) fn render_gate(draft_exists: bool, auto_render: bool) -> RenderGate {
    match (draft_exists, auto_render) {
        (_, true) => RenderGate::Render,
        (false, false) => RenderGate::NeedDraft,
        (true, false) => RenderGate::VerifyFresh,
    }
}

/// 公众号发布前的广告法高危词命中（`copy_risk::Level::High`，按 `word@origin` 去重）。
///
/// 只收 `high-risk`：`notice` 级（「最好」「最大」「治疗」这类取决于语境的词）
/// 不进这里，发布侧不因它拒绝。`origin` 沿用 `copy_risk` 的定位口径
/// （`title` / `digest` / `text` / `body:L{n}`），用户照着能改到具体那一句。
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub(crate) struct WechatCopyRiskFinding {
    pub word: String,
    pub origin: String,
}

fn push_copy_risk_finding(findings: &mut Vec<WechatCopyRiskFinding>, word: String, origin: String) {
    let finding = WechatCopyRiskFinding { word, origin };
    if !findings.contains(&finding) {
        findings.push(finding);
    }
}

/// 把一批 `high-risk` 命中并入已有结果，按 `word@origin` 去重并保留首次出现顺序。
pub(crate) fn merge_copy_risk_findings(
    findings: &mut Vec<WechatCopyRiskFinding>,
    extra: impl IntoIterator<Item = WechatCopyRiskFinding>,
) {
    for finding in extra {
        push_copy_risk_finding(findings, finding.word, finding.origin);
    }
}

/// 扫一段纯文本（贴图标题/正文、`publish-tupian --title`）：只收 `high-risk`。
pub(crate) fn scan_plain_copy_risk(text: &str, origin: &str) -> Vec<WechatCopyRiskFinding> {
    let mut findings = Vec::new();
    for hit in crate::copy_risk::scan_plain(text, origin).hits {
        if hit.level == crate::copy_risk::Level::High {
            push_copy_risk_finding(&mut findings, hit.word, hit.origin);
        }
    }
    findings
}

/// 扫一篇公众号文章真正要发出去的文案：标题、非空摘要与正文（跳过 frontmatter、
/// 代码块、HTML 注释，口径与 `preflight` 的 `copy_risk` 一致）。只收 `high-risk`。
pub(crate) fn scan_article_copy_risk(md: &str) -> Vec<WechatCopyRiskFinding> {
    let front = parse_frontmatter(md);
    let mut findings = scan_plain_copy_risk(&wechat_title(&front, md), "title");
    if let Some(digest) = front
        .digest
        .as_deref()
        .map(str::trim)
        .filter(|digest| !digest.is_empty())
    {
        merge_copy_risk_findings(&mut findings, scan_plain_copy_risk(digest, "digest"));
    }
    let body: Vec<WechatCopyRiskFinding> = crate::copy_risk::scan_markdown(md)
        .hits
        .into_iter()
        .filter(|hit| hit.level == crate::copy_risk::Level::High)
        .map(|hit| WechatCopyRiskFinding {
            word: hit.word,
            origin: hit.origin,
        })
        .collect();
    merge_copy_risk_findings(&mut findings, body);
    findings
}

/// 命中列表的紧凑展示：最多 5 条 `word@origin`，用顿号连起来。
pub(crate) fn list_copy_risk_findings(findings: &[WechatCopyRiskFinding]) -> String {
    findings
        .iter()
        .take(5)
        .map(|finding| format!("{}@{}", finding.word, finding.origin))
        .collect::<Vec<_>>()
        .join("、")
}

/// `wechat_auto_publish` 会不会真的触发群发：开关打开且账号类型不是 personal。
pub(crate) fn auto_publish_active(cfg: &Config) -> bool {
    cfg.wechat_auto_publish
        && cfg.wechat_account_type.as_deref().unwrap_or("personal") != "personal"
}

/// 自动群发前的硬闸：真要自动群发（`wechat_auto_publish` + 非 personal 账号）且
/// 文案命中 `high-risk` 时，在换 token / 碰网络之前拒。只建草稿时不拒，把命中
/// 原样返回给调用方打印 warning。
pub(crate) fn auto_publish_copy_risk_gate(
    cfg: &Config,
    md: &str,
    step: &'static str,
) -> Result<Vec<WechatCopyRiskFinding>, AppError> {
    let findings = scan_article_copy_risk(md);
    if auto_publish_active(cfg) && !findings.is_empty() {
        return Err(AppError::BuildFailed {
            step,
            message: format!(
                "文案命中 {} 处广告法高危词（{}）：wechat_auto_publish 会在建草稿后自动群发，\
                 在换 token 之前拒；请先改标题/摘要/正文里这些词再重试（notice 级不拦）",
                findings.len(),
                list_copy_risk_findings(&findings)
            ),
        });
    }
    Ok(findings)
}

/// 草稿/预览路径上的警告行：内容还没有群发出去，但手动发表前必须先改文案。
pub(crate) fn copy_risk_warning_line(findings: &[WechatCopyRiskFinding]) -> Option<String> {
    (!findings.is_empty()).then(|| {
        format!(
            "\n  ⚠ 文案命中 {} 处广告法高危词（{}）；当前只建草稿/发预览，手动发表前请先改文案（notice 级不拦）",
            findings.len(),
            list_copy_risk_findings(findings)
        )
    })
}

/// `auto_publish_copy_risk_gate` + 草稿 warning 后缀（空串表示无命中）；
/// 推草稿/更新草稿/`ship` 共用，把「硬闸 + 提示」合成一次调用。
pub(crate) fn copy_risk_gate_suffix(
    cfg: &Config,
    md: &str,
    step: &'static str,
) -> Result<String, AppError> {
    let findings = auto_publish_copy_risk_gate(cfg, md, step)?;
    Ok(copy_risk_warning_line(&findings).unwrap_or_default())
}

/// cookie 推送等只建草稿、不会自动群发的路径：只要 warning 后缀（空串表示无命中）。
pub(crate) fn copy_risk_warning_suffix(md: &str) -> String {
    copy_risk_warning_line(&scan_article_copy_risk(md)).unwrap_or_default()
}

/// 文章的 AI 标识三态 + 公众号逐平台声明状态（`src/ai_label.rs` 同一判据，
/// 与 `package-all` 回执互不漂移）：`ai_content` 优先，旧 `ai_generated: true`
/// 等价 generated。
fn wechat_ai_label(md: &str) -> (crate::ai_label::ContentKind, &'static str) {
    let front = parse_frontmatter(md);
    let kind =
        crate::ai_label::ContentKind::resolve(front.ai_content.as_deref(), front.ai_generated);
    let results = crate::ai_label::check(
        kind,
        &front.ai_declared,
        &[crate::ai_label::LabelPlatform::Wechat],
    );
    (kind, results[0].status)
}

fn ai_kind_label(kind: crate::ai_label::ContentKind) -> &'static str {
    match kind {
        crate::ai_label::ContentKind::Generated => {
            "ai_content: generated / ai_generated: true（AI 生成）"
        }
        crate::ai_label::ContentKind::Assisted => "ai_content: assisted（AI 辅助）",
        crate::ai_label::ContentKind::Human => "ai_content: human（纯人工）",
        crate::ai_label::ContentKind::Unmarked => "未标记 ai_content",
    }
}

/// 公众号发布路径的 AI 标识硬闸（`push` / `publish --target wechat-draft` /
/// `ship`，含 `publish-all` 公众号路径与 cookie 会话推送）：公众号没有离线包，
/// 逐平台闸门不能只停在 `package-all` 回执里，必须在生成封面 / 渲染 / 换 token /
/// 开浏览器之前拦。
///
/// - AI 生成 / 辅助且 `ai_declared` 未包含 `wechat`：硬拒。其他平台的声明
///   不能替代公众号；补 `ai_declared: wechat` 是作者声明会在公众号后台发表时
///   勾选平台 AI 声明，工具不替人勾。
/// - 已声明 `wechat`：只建草稿放行并警告；但 `wechat_auto_publish` 生效
///   （开关打开且账号非 personal）时仍硬拒——草稿 API 写不进平台声明，
///   自动群发会把未在平台勾选声明的 AI 内容直接发出去，只能人工后台发表。
/// - 纯人工（`ai_content: human` 且无旧 `ai_generated: true`）：不拦不警告。
/// - 未标记：不拦（不误伤存量人工稿），只在结果里提示补标记。
pub(crate) fn wechat_ai_label_gate(
    cfg: &Config,
    md: &str,
    step: &'static str,
) -> Result<(), AppError> {
    let (kind, status) = wechat_ai_label(md);
    if status == "blocked" {
        return Err(AppError::BuildFailed {
            step,
            message: format!(
                "文章 frontmatter 声明 {}，但 ai_declared 未包含 wechat：\
                 公众号缺 AI 标识声明，发布在生成封面 / 渲染 / 换 token / 开浏览器之前被拦下；\
                 请在 frontmatter 加 `ai_declared: wechat` 并在公众号后台发表时勾选平台 AI 声明\
                 （其他平台声明不能替代公众号），或确认内容并非 AI 生成/辅助后改标 \
                 `ai_content: human` 再重试",
                ai_kind_label(kind)
            ),
        });
    }
    if status == "passed" && auto_publish_active(cfg) {
        return Err(AppError::BuildFailed {
            step,
            message: format!(
                "文章 frontmatter 声明 {} 且 ai_declared 已包含 wechat：\
                 wechat_auto_publish 会在建草稿后自动群发，但草稿 API 写不进平台 AI 声明，\
                 在生成封面 / 换 token 之前拒；请关掉 auto_publish 后只建草稿，\
                 人工在公众号后台发表并勾选平台 AI 声明",
                ai_kind_label(kind)
            ),
        });
    }
    Ok(())
}

/// 读文章文件并过 AI 标识硬闸，返回原文供调用方复用（cookie 路径后面还要
/// 解析 frontmatter，不必再读一遍）。读不到文章即 Io 错误：验不了标识就不放行。
pub(crate) fn wechat_ai_label_gate_article(
    cfg: &Config,
    article: &Path,
    step: &'static str,
) -> Result<String, AppError> {
    let md = fs::read_to_string(article).map_err(|source| AppError::Io {
        path: article.to_path_buf(),
        source,
    })?;
    wechat_ai_label_gate(cfg, &md, step)?;
    Ok(md)
}

/// 草稿路径上的 AI 标识警告行：已声明的 AI 内容提醒后台勾选；未标记只提示
/// 补标记不误伤存量；纯人工无警告。`update-draft` 只更新已有草稿、不群发，
/// 沿用警告不硬拒，未声明时同样把缺口说清。
pub(crate) fn ai_declaration_warning_line(md: &str) -> String {
    let (kind, status) = wechat_ai_label(md);
    match status {
        "passed" => format!(
            "\n  ⚠ 文章 frontmatter 声明 {} 且 ai_declared 已包含 wechat：当前只建草稿，\
             请在公众号后台发表时勾选平台 AI 声明（wechat_auto_publish 自动群发会拒绝 AI 内容）",
            ai_kind_label(kind)
        ),
        "blocked" => format!(
            "\n  ⚠ 文章 frontmatter 声明 {}，但 ai_declared 未包含 wechat：\
             push / ship 会硬拦公众号发布，请加 `ai_declared: wechat` 并在后台发表时勾选平台 AI 声明",
            ai_kind_label(kind)
        ),
        "unmarked" => "\n  ⚠ 文章未标记 ai_content（generated/assisted/human）：\
             未标记不等于纯人工，请标记后核查逐平台 AI 声明；本次不拦，避免误伤存量稿"
            .to_owned(),
        _ => String::new(),
    }
}

/// `wechat_ai_label_gate` + 草稿警告后缀；`publish_notes_suffix` 共用。
fn ai_declaration_gate_suffix(
    cfg: &Config,
    md: &str,
    step: &'static str,
) -> Result<String, AppError> {
    wechat_ai_label_gate(cfg, md, step)?;
    Ok(ai_declaration_warning_line(md))
}

/// 推草稿路径的合成提醒：AI 声明硬拒 + 文案高危词硬拒，按「AI → 文案」顺序，
/// 把两条警告拼成一个后缀，避免调用方每加一道门禁就多占一行。
pub(crate) fn publish_notes_suffix(
    cfg: &Config,
    md: &str,
    step: &'static str,
) -> Result<String, AppError> {
    let mut notes = ai_declaration_gate_suffix(cfg, md, step)?;
    notes.push_str(&copy_risk_gate_suffix(cfg, md, step)?);
    Ok(notes)
}

/// cookie 推送等只建草稿、不会自动群发的路径：文案与 AI 声明两条提醒的合成后缀。
pub(crate) fn draft_notes_suffix(md: &str) -> String {
    let mut notes = ai_declaration_warning_line(md);
    notes.push_str(&copy_risk_warning_suffix(md));
    notes
}

fn push_wechat_draft(
    articles_dir: &Path,
    article: &Path,
    auto_render: bool,
    temporary_profile: bool,
    cfg: &Config,
) -> Result<String, AppError> {
    let article = resolve_article_path(articles_dir, article);
    if article.extension().and_then(|e| e.to_str()) != Some("md") {
        return Err(AppError::InvalidArticlePath(article));
    }

    // Materialise draft.json before touching credentials or the network.
    // Ordering matters twice over: a missing draft must fail as NoDraftJson
    // rather than as a missing appid, and `push --render` must still write the
    // draft on machines that have no credentials configured.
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
    // `--render` 是用户明确说「重新生成」，所以只要给了就必须重渲，不管
    // `draft.json` 在不在。以前它只在 draft 缺失时才生效，于是 `stale_render`
    // 报错教人加的 `--render` 在「draft 存在 + 产物过期」这个最常见组合下
    // 是空操作——照着提示做一遍还是同一个错，问题原样留在盘上。
    match render_gate(draft_json.exists(), auto_render) {
        RenderGate::NeedDraft => return Err(AppError::NoDraftJson(draft_json)),
        RenderGate::Render => render_draft(articles_dir, &article, cfg)?,
        // 产物存在不等于产物是新的：旧二进制写的 HTML、或改完 Markdown 没重渲，
        // 都会让 `push` 静默推送过期内容。
        RenderGate::VerifyFresh => ensure_render_is_fresh(&article, &dir, &slug)?,
    }

    // AI 标识硬闸排在凭据 / 网络 / 浏览器之前（AI 拒绝优先于文案高危词）：
    // 未声明 wechat 的 AI 生成/辅助文章连草稿都不建，cookie 委托路径同样先过这里。
    // 放在 render_gate 之后：文章与 draft.json 都缺失时仍先报 NoDraftJson
    // （missing input 退出码契约），`--render` 的本地渲染不算发布、不在此拦。
    wechat_ai_label_gate_article(cfg, &article, "push")?;

    // Auth method: cookie session (no IP whitelist) or appsecret (default).
    // 判定只有一处：`Config::is_cookie_auth`（env 覆盖 toml、大小写不敏感），
    // 与 `ship` 共用。这里曾经自己写 `== "cookie"` 且只看 toml，于是
    // `WECHAT_AUTH_METHOD=COOKIE` 会退回 appsecret 并报「缺 WECHAT_APPID」。
    if cfg.cookie_auth_from_env() {
        // Fully delegate to the cookie-session path (bypasses the IP whitelist).
        return crate::push_browser::push_article_cookie(
            articles_dir,
            &article,
            auto_render,
            temporary_profile,
            cfg,
        );
    }

    let client = wechat_client(cfg)?;
    let drafted = push_wechat_draft_with_client(articles_dir, &article, cfg, &client)?;

    // Browser automation (single call)
    let mut result = drafted.result;
    // 收尾那行的语义（✓ 只在复核真的通过时打）抽在 publish 里，与 cookie
    // 路径共用同一份实现，也才能被单测锁住——详见 configure_closing_line。
    let configured = crate::publish::auto_configure(
        articles_dir,
        &drafted.media_id,
        &[],
        false,
        temporary_profile,
        cfg.template_name.as_deref(),
        None,
        Some(&drafted.draft_title),
    );
    result.push_str(&crate::publish::configure_closing_line(configured));

    Ok(result)
}

/// Render the article into `<slug>.html` + `<slug>.draft.json`.
fn render_draft(articles_dir: &Path, article: &Path, cfg: &Config) -> Result<(), AppError> {
    let author = cfg.wechat_author.as_deref().unwrap_or("作者").to_owned();
    let thumb = cfg
        .wechat_thumb_media_id
        .as_deref()
        .unwrap_or("")
        .to_owned();
    let mut footer_cfg = cfg.footer.clone();
    if footer_cfg.qrcode.is_empty() {
        footer_cfg.qrcode = cfg.qrcode_path.clone().unwrap_or_default();
    }
    render_article(
        articles_dir,
        article,
        &author,
        &thumb,
        cfg.wechat_theme.as_deref().unwrap_or("default"),
        None,
        &footer_cfg,
    )?;
    Ok(())
}

/// Everything a draft push does over the WeChat API, with the client injected.
///
/// Split out from [`push_wechat_draft`] so the whole pipeline — token, image
/// upload, draft creation, bundle move, auto-publish — can be verified end to
/// end against a mock API without launching a browser.
fn push_wechat_draft_with_client(
    articles_dir: &Path,
    article: &Path,
    cfg: &Config,
    client: &WechatClient,
) -> Result<DraftPush, AppError> {
    let slug = article
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or_else(|| AppError::InvalidArticlePath(article.to_path_buf()))?
        .to_owned();
    let dir = article
        .parent()
        .ok_or_else(|| AppError::InvalidArticlePath(article.to_path_buf()))?
        .to_path_buf();

    let draft_json = dir.join(format!("{slug}.draft.json"));
    let media_id_path = dir.join(format!("{slug}.media_id"));
    let old_media_id = previous_media_id(&media_id_path)?;

    let md = fs::read_to_string(article).map_err(|source| AppError::Io {
        path: article.to_path_buf(),
        source,
    })?;
    let front = parse_frontmatter(&md);
    let draft_title = wechat_title(&front, &md);
    // AI 声明硬拒排在文案高危词硬拒之前：两条都命中时先报 AI 声明。
    let notes = publish_notes_suffix(cfg, &md, "push")?;

    let token = client.access_token()?;

    // Upload local images in the HTML and rewrite draft.json before pushing.
    let html_path = dir.join(format!("{slug}.html"));
    let mut uploaded_images = 0usize;
    if html_path.exists() {
        let html = fs::read_to_string(&html_path).map_err(|source| AppError::Io {
            path: html_path.clone(),
            source,
        })?;
        // Resolve cover regardless of body images: frontmatter `cover` takes priority over config.
        let cover_thumb =
            crate::render::resolve_cover_thumb(&front, cfg, &dir, &slug, client, &token)?;
        let (updated, img_count) = upload_local_images(&html, &dir, client, &token)?;
        let needs_rebuild = img_count > 0 || cover_thumb.is_some();
        if needs_rebuild {
            uploaded_images = img_count;
            let html_to_use = if img_count > 0 { &updated } else { &html };
            if img_count > 0 {
                fs::write(&html_path, &updated).map_err(|source| AppError::Io {
                    path: html_path.clone(),
                    source,
                })?;
            }
            let thumb = cover_thumb
                .unwrap_or_else(|| cfg.wechat_thumb_media_id.clone().unwrap_or_default());
            let new_draft = draft_json_with_thumb(&md, html_to_use, cfg, &thumb);
            fs::write(&draft_json, &new_draft).map_err(|source| AppError::Io {
                path: draft_json.clone(),
                source,
            })?;
        }
    }

    let media_id = client.create_draft(&token, &draft_json)?;

    // Write .media_id file.
    fs::write(&media_id_path, &media_id).map_err(|source| AppError::Io {
        path: media_id_path.clone(),
        source,
    })?;

    let mut bundle_dir = dir.clone();
    let mut moved = String::new();
    if let Some(target) = move_article_bundle(&dir, &slug, ArticleStage::Ready)? {
        moved = format!(
            "\n  moved to {}",
            crate::human_path::display_path(articles_dir, &target)
        );
        bundle_dir = target;
    }

    let status_note = add_status_note(articles_dir, &slug, "ready", &media_id);
    let img_note = if uploaded_images > 0 {
        format!("\n  images: {uploaded_images} uploaded to WeChat CDN")
    } else {
        String::new()
    };
    let mut result = format!(
        "pushed to WeChat draft\n  media_id: {media_id}{moved}{img_note}\n  next: check in WeChat backend, then publish manually{status_note}{notes}"
    );
    if let Some(old_media_id) = old_media_id.filter(|old| old != &media_id) {
        match client.delete_draft(&token, &old_media_id) {
            Ok(()) => result.push_str(&format!("\n  deleted old draft: {old_media_id}")),
            Err(e) => result.push_str(&format!("\n  old draft cleanup failed: {e}")),
        }
    }

    // Auto-publish for verified/service accounts
    if auto_publish_active(cfg) {
        let acct_type = cfg.wechat_account_type.as_deref().unwrap_or("personal");
        match client.free_publish(&token, &media_id) {
            Ok(publish_id) => {
                result.push_str(&add_status_note(
                    articles_dir,
                    &slug,
                    "published",
                    &publish_id,
                ));
                if let Some(target) =
                    move_article_bundle(&bundle_dir, &slug, ArticleStage::Published)?
                {
                    result.push_str(&format!(
                        "\n  moved to {}",
                        crate::human_path::display_path(articles_dir, &target)
                    ));
                }
                result.push_str(&format!(
                    "\n  auto-published ({}): {}",
                    acct_type, publish_id
                ));
            }
            Err(e) => {
                result.push_str(&format!("\n  auto-publish failed: {e}"));
            }
        }
    }

    Ok(DraftPush {
        result,
        media_id,
        draft_title,
    })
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

fn parse_media_id_from_message(message: &str) -> Option<String> {
    let marker = "media_id: ";
    let start = message.find(marker)? + marker.len();
    let value = message[start..].lines().next()?.trim();
    if value.is_empty() {
        None
    } else {
        Some(value.to_owned())
    }
}

/// Scan HTML for local `src="..."` img attributes, upload each to WeChat,
/// and return the HTML with those src values replaced by CDN URLs.
/// Remote URLs (http/https) are left untouched.
fn upload_local_images(
    html: &str,
    article_dir: &Path,
    client: &WechatClient,
    token: &str,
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
            // Embedded data URIs (e.g. the footer QR code) are stripped by
            // the WeChat editor — upload them to the CDN as well.
            if let Some((filename, data)) = crate::wechat::decode_data_uri(src) {
                match dedup.upload_bytes(&data, || {
                    client.upload_image_url_bytes(token, &filename, &data)
                }) {
                    Ok((url, _)) => replacements.push((src.to_owned(), url)),
                    Err(e) => eprintln!("  ⚠ embedded image upload failed: {e}"),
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
                // Dedup on the ORIGINAL bytes: two paths (or two filenames)
                // pointing at identical content upload once. Hashing after
                // prepare_image would split them again (temp files differ).
                match dedup.upload_file(&path, || {
                    // WeChat rejects SVG and >1 MB images; convert to a temporary
                    // jpg/png first, then upload that copy.
                    let prepared = crate::image_prep::prepare_image(&path)?;
                    let upload_path = prepared.as_ref().map_or(path.as_path(), |p| p.path());
                    client.upload_image_url(token, upload_path)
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

pub fn update_draft(
    articles_dir: &Path,
    article: &Path,
    media_id_arg: Option<&str>,
    cfg: &Config,
) -> Result<String, AppError> {
    update_draft_with_client(articles_dir, article, media_id_arg, cfg, || {
        wechat_client(cfg)
    })
}

/// 与 `push_wechat_draft_with_client` 同一道缝，但注入的是「构造 client 的闭包」
/// 而不是建好的 client：凭据解析必须留在产物门禁之后（`update_draft` 的约定是
/// 「产物旧」要在换 token 之前就报）。测试注入 mock 之后，这条命令不再读进程环境
/// 里的真实 `WECHAT_APPID` / `WECHAT_SECRET`，也就不会真打微信接口——换 token 会
/// 让旧 token 失效，把用户正在用的会话搅坏。
fn update_draft_with_client<F>(
    articles_dir: &Path,
    article: &Path,
    media_id_arg: Option<&str>,
    cfg: &Config,
    make_client: F,
) -> Result<String, AppError>
where
    F: FnOnce() -> Result<WechatClient, AppError>,
{
    let article = resolve_article_path(articles_dir, article);
    if article.extension().and_then(|e| e.to_str()) != Some("md") {
        return Err(AppError::InvalidArticlePath(article));
    }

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
    if !draft_json.exists() {
        return Err(AppError::NoDraftJson(draft_json));
    }

    // media_id: CLI arg > .media_id file
    let media_id = if let Some(id) = media_id_arg {
        id.to_owned()
    } else {
        let media_id_path = dir.join(format!("{slug}.media_id"));
        fs::read_to_string(&media_id_path)
            .map(|s| s.trim().to_owned())
            .map_err(|_| AppError::PushFailed {
                message: format!(
                    "no media_id found — pass --media-id or ensure {slug}.media_id exists"
                ),
                ip_hint: None,
            })?
    };

    // cookie 通道没有 update-draft 的实现（`push_browser` 只封装了建草稿和删
    // 草稿）。cookie 用户在这里本来只会撞上「缺 WECHAT_SECRET」，而缺凭据的
    // 通用提示又会把他引回 cookie 模式——一条走不通的环路。所以先给命令专属
    // 答复，并指出 cookie 下真正能改稿的那条命令。
    let reply_path = shell_quote(&article.display().to_string());
    ensure_cookie_mode_can_run(
        cfg,
        "update-draft",
        &format!(
            "re-push instead (cookie mode covers it): moonpub push {reply_path} --render\n    (this creates a new draft and removes the old one, so the media_id changes)"
        ),
        &format!("moonpub push {reply_path} --render"),
    )?;

    // 与 `push` / `preview` 同一道闸。`update-draft` 的用途正是把「更新后的
    // HTML」推到已有草稿，一旦磁盘上还是旧二进制产物、或改了 Markdown 没重渲，
    // 推上去的就是上一版排版——读者看到的仍是竖排代码，而作者以为改好了。
    // 必须放在任何网络请求之前：先换 token 再报「产物旧」是白跑一趟。
    // 放在 cookie 检查之后是有意的：cookie 用户本来就走不通这条命令，
    // 专属提示优先于「先重渲」——后者会让他白重渲一次再撞同一堵墙。
    ensure_render_is_fresh(&article, &dir, &slug)?;

    let client = make_client()?;
    let token = client.access_token()?;

    let md = fs::read_to_string(&article).map_err(|source| AppError::Io {
        path: article.clone(),
        source,
    })?;
    let front = parse_frontmatter(&md);
    let copy_risk_high = scan_article_copy_risk(&md);
    let cover_thumb =
        crate::render::resolve_cover_thumb(&front, cfg, &dir, &slug, &client, &token)?;
    let html_path = dir.join(format!("{slug}.html"));
    let html = fs::read_to_string(&html_path).map_err(|source| AppError::Io {
        path: html_path.clone(),
        source,
    })?;
    let (updated_html, uploaded_images) = upload_local_images(&html, &dir, &client, &token)?;
    if uploaded_images > 0 {
        fs::write(&html_path, &updated_html).map_err(|source| AppError::Io {
            path: html_path,
            source,
        })?;
    }
    if uploaded_images > 0 || cover_thumb.is_some() {
        let thumb = cover_thumb
            .or_else(|| cfg.wechat_thumb_media_id.clone())
            .unwrap_or_default();
        let new_draft = draft_json_with_thumb(&md, &updated_html, cfg, &thumb);
        fs::write(&draft_json, new_draft).map_err(|source| AppError::Io {
            path: draft_json.clone(),
            source,
        })?;
    }

    client.update_draft(&token, &media_id, &draft_json)?;

    let mut out = format!(
        "updated draft\n  media_id: {media_id}\n  next: preview in WeChat backend, then publish"
    );
    if let Some(warning) = copy_risk_warning_line(&copy_risk_high) {
        out.push_str(&warning);
    }
    out.push_str(&ai_declaration_warning_line(&md));
    Ok(out)
}

fn draft_json_with_thumb(md: &str, html: &str, cfg: &Config, thumb: &str) -> String {
    let front = parse_frontmatter(md);
    let title = wechat_title(&front, md);
    let digest = crate::wechat::bound_digest(&front.digest.clone().unwrap_or_default());
    let author = front
        .wechat_author
        .as_deref()
        .unwrap_or_else(|| cfg.wechat_author.as_deref().unwrap_or("作者"));
    build_draft_json(&title, author, &digest, html, thumb)
}

fn wechat_client(cfg: &Config) -> Result<WechatClient, AppError> {
    let appid = std::env::var("WECHAT_APPID")
        .ok()
        .or_else(|| cfg.wechat_appid.clone())
        .ok_or(AppError::MissingEnvVar("WECHAT_APPID"))?;
    let secret =
        std::env::var("WECHAT_SECRET").map_err(|_| AppError::MissingEnvVar("WECHAT_SECRET"))?;
    Ok(WechatClient::new(appid, secret))
}

/// 这条命令在当前 auth 模式下跑得动吗。
///
/// 只在「选了 cookie、又没有 appsecret 凭据」时拦下：appsecret 齐全时
/// `list-drafts` / `update-draft` 照旧走 appsecret（cookie 只是没实现，
/// 不是禁用）；两样都没有且不是 cookie 模式时原样放行，交给
/// `MissingEnvVar` 报缺哪个变量——那条提示已经给了出处。
fn ensure_cookie_mode_can_run(
    cfg: &Config,
    command: &'static str,
    alternative: &str,
    next_command: &str,
) -> Result<(), AppError> {
    cookie_mode_block(cfg.appsecret_ready(), cfg.cookie_auth_from_env()).map_or(Ok(()), |_| {
        Err(AppError::CookieAuthUnsupported {
            command,
            alternative: alternative.to_owned(),
            next_command: next_command.to_owned(),
        })
    })
}

/// 判定本身是纯值入参，四个分支才能在测试里确定地跑一遍；
/// 环境读取留在 `ensure_cookie_mode_can_run` 那一层。
fn cookie_mode_block(appsecret_ready: bool, is_cookie_auth: bool) -> Option<()> {
    (!appsecret_ready && is_cookie_auth).then_some(())
}

/// 只为把路径嵌进可复制的命令提示：含空白或引号时用单引号包起来。
fn shell_quote(value: &str) -> String {
    if value
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '/' | '.' | '_' | '-' | ':'))
    {
        value.to_owned()
    } else {
        format!("'{}'", value.replace('\'', "'\\''"))
    }
}

pub fn list_drafts(cfg: &Config) -> Result<String, AppError> {
    ensure_cookie_mode_can_run(
        cfg,
        "list-drafts",
        "set WECHAT_APPID + WECHAT_SECRET in .env to read the backend draft box; for a local view run `moonpub status`",
        "moonpub status",
    )?;
    let client = wechat_client(cfg)?;
    let token = client.access_token()?;
    let (items, total) = client.list_drafts(&token, 0, 20)?;
    if items.is_empty() {
        return Ok("草稿箱为空".to_owned());
    }
    let mut out = format!("草稿总数: {total}\n");
    for item in &items {
        out.push_str(&format!("  {} | {}\n", item.media_id, item.title));
    }
    Ok(out.trim_end().to_owned())
}

pub fn delete_draft(media_id: &str, cfg: &Config) -> Result<String, AppError> {
    // Cookie-session path bypasses the IP whitelist (errcode 40164) that blocks
    // the appsecret delete endpoint from non-allowlisted egress IPs. Prefer it
    // for numeric AppMsgIds; fall back to appsecret for non-numeric ids.
    //
    // 回退不能无条件：`wechat_client` 缺凭据时只会再报一句「缺 WECHAT_SECRET」，
    // 把 cookie 的真实原因（会话没就绪）盖掉。cookie 模式下那就成了闭环——
    // 报错给的建议正是刚刚失败的那条路。所以只有 appsecret 真能跑时才回退。
    let cookie_selected = cfg.cookie_auth_from_env();
    let appsecret_ready = cfg.appsecret_ready();
    let numeric = media_id.chars().all(|c| c.is_ascii_digit());

    if numeric {
        match crate::push_browser::delete_draft_cookie_session(media_id) {
            Ok(msg) => return Ok(msg),
            Err(err) => match cookie_delete_outcome(appsecret_ready, cookie_selected) {
                CookieDeleteOutcome::Fallback { warn } => {
                    if warn {
                        // 一行说完：多行错误塞进括号会把整句截断，读者只会看到
                        // 半句英文半句中文。
                        eprintln!(
                            "  ⚠ cookie 会话删除失败（{}）；改用 AppSecret 通道",
                            first_line(&err.to_string())
                        );
                    }
                }
                CookieDeleteOutcome::Report => return Err(err),
            },
        }
    } else if !appsecret_ready {
        // 非数字 id 只能走 appsecret，而凭据又缺：这条路上没有 cookie 可退。
        // 这是参数问题，不是通道问题——别报成 push_failed 让人去查白名单。
        return Err(AppError::InvalidMediaId {
            media_id: media_id.to_owned(),
            reason: "cookie sessions only delete numeric AppMsgIds, and no AppSecret credentials are configured — delete it in the WeChat backend instead",
        });
    }
    let client = wechat_client(cfg)?;
    let token = client.access_token()?;
    client.delete_draft(&token, media_id)?;
    Ok(format!("已删除草稿: {media_id}"))
}

/// cookie 删草稿失败之后怎么办。
///
/// - appsecret 能跑：回退；用户选了 cookie 才值得提示（否则这是他没选过的通道，
///   报一句「回退」只会让人以为配置出了问题）。
/// - appsecret 跑不了、cookie 又是用户选的：把 cookie 的真实原因原样报出来。
/// - appsecret 跑不了、cookie 也不是用户选的：继续往下走，交给 `MissingEnvVar`
///   报「缺哪个变量」——那才是这个模式下的实情。
#[derive(Debug, PartialEq, Eq)]
enum CookieDeleteOutcome {
    Fallback { warn: bool },
    Report,
}

fn cookie_delete_outcome(appsecret_ready: bool, cookie_selected: bool) -> CookieDeleteOutcome {
    if appsecret_ready {
        CookieDeleteOutcome::Fallback {
            warn: cookie_selected,
        }
    } else if cookie_selected {
        CookieDeleteOutcome::Report
    } else {
        CookieDeleteOutcome::Fallback { warn: false }
    }
}

fn first_line(text: &str) -> &str {
    text.lines().next().unwrap_or(text)
}

#[cfg(test)]
mod tests {
    use crate::bundle::{ArticleStage, move_article_bundle};
    use crate::config::Config;
    use crate::error::AppError;
    use crate::error::extract_ip_from_message;
    use crate::plugin::PublishTarget;
    use crate::push::{
        CookieDeleteOutcome, RenderGate, cookie_delete_outcome, cookie_mode_block,
        draft_json_with_thumb, first_line, parse_media_id_from_message, previous_media_id,
        push_article, render_gate, shell_quote, update_draft,
    };
    use crate::test_helpers::{create_file, temp_root};

    /// `--render` 只有一条语义：给了就重渲。这条曾被写成「draft 缺失才生效」，
    /// 于是 `stale_render` 报错建议的 `--render` 在「draft 存在 + 产物过期」
    /// 这个最常见组合里是空操作——用户照做一遍，推上去的还是旧 HTML。
    /// 四种组合逐一锁死，尤其第一条。
    #[test]
    fn explicit_render_always_wins_over_an_existing_draft() {
        assert_eq!(
            render_gate(true, true),
            RenderGate::Render,
            "draft 存在时 --render 必须照样重渲，否则报错的建议是假的"
        );
        assert_eq!(
            render_gate(false, true),
            RenderGate::Render,
            "没有 draft 又要重渲：重渲并顺手生成 draft"
        );
        assert_eq!(
            render_gate(false, false),
            RenderGate::NeedDraft,
            "既没产物也没要求重渲：先报 NoDraftJson"
        );
        assert_eq!(
            render_gate(true, false),
            RenderGate::VerifyFresh,
            "复用现有产物，但必须先证明它不是旧的"
        );
    }

    /// cookie 通道只实现了建草稿（push / ship）与删草稿；`list-drafts` /
    /// `update-draft` 只有 appsecret 实现。三条分支都要锁住，否则要么拦错
    /// （有凭据也拦），要么放过（cookie 用户又撞回「缺 WECHAT_SECRET」）。
    #[test]
    fn cookie_mode_only_blocks_when_it_is_the_chosen_channel_and_creds_are_absent() {
        assert!(cookie_mode_block(false, true).is_some());
        assert!(cookie_mode_block(true, true).is_none());
        assert!(cookie_mode_block(false, false).is_none());
        assert!(cookie_mode_block(true, false).is_none());
    }

    /// `delete-draft` 在 cookie 模式下失败后能不能回退，取决于 appsecret 到底
    /// 跑不跑得起来。无条件回退会把 cookie 的真实原因盖成「缺 WECHAT_SECRET」，
    /// 而那条报错的建议正是刚刚失败的 cookie 通道——一个闭环。
    #[test]
    fn cookie_delete_falls_back_only_when_appsecret_can_actually_run() {
        // 凭据齐全：回退，且只有用户选了 cookie 才提示（否则是他没选过的通道）
        assert_eq!(
            cookie_delete_outcome(true, true),
            CookieDeleteOutcome::Fallback { warn: true }
        );
        assert_eq!(
            cookie_delete_outcome(true, false),
            CookieDeleteOutcome::Fallback { warn: false }
        );
        // 凭据缺失 + 用户选了 cookie：报 cookie 的真实原因，别伪装成缺凭据
        assert_eq!(
            cookie_delete_outcome(false, true),
            CookieDeleteOutcome::Report
        );
        // 凭据缺失 + 没选 cookie：继续走 MissingEnvVar 报缺哪个变量
        assert_eq!(
            cookie_delete_outcome(false, false),
            CookieDeleteOutcome::Fallback { warn: false }
        );
    }

    /// 回退提示只留第一行：多行错误塞进括号里，读者只会看到半句英文半句中文。
    #[test]
    fn fallback_warning_uses_only_the_first_line() {
        let multi = "WeChat cookie session not ready: session.json 不存在\n  run 'moonpub login'";
        assert_eq!(
            first_line(multi),
            "WeChat cookie session not ready: session.json 不存在"
        );
        assert_eq!(first_line("single"), "single");
    }

    /// 替代命令要能原样粘进终端：路径有空格或引号时必须被引住。
    #[test]
    fn shell_quote_only_quotes_when_needed() {
        assert_eq!(shell_quote("Articles/drafts/a.md"), "Articles/drafts/a.md");
        assert_eq!(
            shell_quote("Articles/drafts/我的 文章.md"),
            "'Articles/drafts/我的 文章.md'"
        );
        assert_eq!(shell_quote("a'b.md"), "'a'\\''b.md'");
    }

    #[test]
    fn push_fails_without_draft_json() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("push-no-draft")?;
        let md = root.join("Articles/drafts/demo.md");
        create_file(&md, "---\ntitle: T\n---\n\n正文。\n")?;

        let cfg = Config::default();
        let err = push_article(&root, &md, false, &cfg).unwrap_err();
        assert!(
            matches!(err, AppError::NoDraftJson(_)),
            "expected NoDraftJson, got: {err}"
        );

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn previous_media_id_trims_existing_bundle_id() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("push-previous-media-id")?;
        let media_id = root.join("Articles/ready/demo.media_id");
        create_file(&media_id, " old_media_id \n")?;

        assert_eq!(
            previous_media_id(&media_id)?,
            Some("old_media_id".to_owned())
        );

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn push_auto_render_creates_draft_json() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("push-auto-render")?;
        let md = root.join("Articles/drafts/demo.md");
        create_file(&md, "---\ntitle: 自动渲染测试\n---\n\n正文段落。\n")?;

        let cfg = Config {
            wechat_author: Some("Test Author".to_owned()),
            wechat_thumb_media_id: Some("thumb_abc".to_owned()),
            ..Config::default()
        };
        let _ = push_article(&root, &md, true, &cfg);

        assert!(
            root.join("Articles/drafts/demo.draft.json").exists(),
            "draft.json should be created by auto-render"
        );

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn draft_json_with_thumb_sets_fixed_cover_media_id() {
        let cfg = Config {
            wechat_author: Some("配置作者".to_owned()),
            ..Config::default()
        };
        let json = draft_json_with_thumb(
            "---\ntitle: 固定封面\ncover: fixed.png\n---\n\n正文。",
            "<p>正文。</p>",
            &cfg,
            "fixed_thumb_media_id",
        );

        assert!(json.contains("\"thumb_media_id\": \"fixed_thumb_media_id\""));
    }

    #[test]
    fn parse_media_id_from_message_reads_first_media_id_line() {
        let message = "pushed to WeChat draft\n  media_id: abc123\n  moved to Articles/ready\n  next: check in WeChat backend, then publish manually";

        assert_eq!(
            parse_media_id_from_message(message).as_deref(),
            Some("abc123")
        );
    }

    #[test]
    fn extract_ip_from_wechat_error() {
        let msg = "create draft: get access_token error : errcode=40164 , errormsg=invalid ip 1.2.3.4 ipv6";
        assert_eq!(extract_ip_from_message(msg).as_deref(), Some("1.2.3.4"));
    }

    #[test]
    fn wechat_draft_target_reports_capabilities() {
        let target = super::WechatDraftTarget;

        assert_eq!(target.id(), "wechat-draft");
        assert_eq!(target.display_name(), "WeChat Draft");
        assert!(target.requires_network());
        assert!(target.requires_browser());
    }

    #[test]
    fn pushed_bundle_moves_to_ready_not_published() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("push-ready-stage")?;
        let drafts = root.join("Articles/drafts");
        create_file(&drafts.join("demo.md"), "")?;
        create_file(&drafts.join("demo.html"), "")?;
        create_file(&drafts.join("demo.draft.json"), "{}")?;
        create_file(&drafts.join("demo.media_id"), "media_id")?;

        let target = move_article_bundle(&drafts, "demo", ArticleStage::Ready)?.expect("moved");

        assert_eq!(target, root.join("Articles/ready"));
        assert!(root.join("Articles/ready/demo.md").exists());
        assert!(root.join("Articles/ready/demo.html").exists());
        assert!(root.join("Articles/ready/demo.draft.json").exists());
        assert!(root.join("Articles/ready/demo.media_id").exists());
        assert!(!root.join("Articles/published/demo.md").exists());

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    /// End-to-end pipeline tests: article on disk → token → image upload →
    /// draft creation → bundle move, all against a mock WeChat API.
    mod pipeline {
        use super::*;
        use crate::mock_wechat::MockWechat;
        use crate::push::{
            ai_declaration_warning_line, auto_publish_active, auto_publish_copy_risk_gate,
            push_wechat_draft_with_client, scan_article_copy_risk, update_draft_with_client,
            wechat_ai_label_gate,
        };
        use crate::test_helpers::{create_file, temp_root};
        use crate::wechat::WechatClient;

        const DRAFT_JSON: &str =
            r#"{"articles":[{"title":"端到端","content":"<p>正文</p>","thumb_media_id":"t"}]}"#;

        fn client(mock: &MockWechat) -> WechatClient {
            WechatClient::with_base_url("wx_app", "wx_secret", mock.base_url())
        }

        fn article_dir(root: &std::path::Path) -> std::path::PathBuf {
            root.join("Articles/drafts")
        }

        #[test]
        fn push_uploads_local_image_then_creates_draft() -> Result<(), Box<dyn std::error::Error>> {
            let root = temp_root("push-pipeline-image")?;
            let drafts = article_dir(&root);
            create_file(
                &drafts.join("demo.md"),
                "---\ntitle: 图片文章\n---\n\n正文。\n",
            )?;
            create_file(&drafts.join("demo.draft.json"), DRAFT_JSON)?;
            create_file(
                &drafts.join("demo.html"),
                r#"<p>正文</p><img src="pic.png">"#,
            )?;
            // A real 2x2 PNG: `prepare_image` decodes the bytes to decide whether
            // a conversion is needed, so a 4-byte magic-number stub no longer
            // passes as an image.
            image::DynamicImage::new_rgb8(2, 2)
                .save_with_format(drafts.join("pic.png"), image::ImageFormat::Png)?;

            let mock = MockWechat::start([
                r#"{"access_token":"TOK","expires_in":7200}"#,
                r#"{"errcode":0,"url":"https://cdn.example/pic.png"}"#,
                r#"{"errcode":0,"media_id":"MEDIA_NEW"}"#,
            ]);

            let drafted = push_wechat_draft_with_client(
                &root,
                &drafts.join("demo.md"),
                &Config::default(),
                &client(&mock),
            )?;

            assert_eq!(drafted.media_id, "MEDIA_NEW");
            assert!(drafted.result.contains("MEDIA_NEW"));
            assert!(drafted.result.contains("1 uploaded to WeChat CDN"));

            let requests = mock.wait_for(3);
            let paths: Vec<&str> = requests.iter().map(|r| r.path()).collect();
            assert_eq!(
                paths,
                vec![
                    "/cgi-bin/token",
                    "/cgi-bin/media/uploadimg",
                    "/cgi-bin/draft/add"
                ]
            );

            // Local src rewritten to the CDN URL, on disk as well as in draft.json.
            let html = std::fs::read_to_string(root.join("Articles/ready/demo.html"))?;
            assert!(html.contains("https://cdn.example/pic.png"), "html: {html}");
            assert!(!html.contains("src=\"pic.png\""), "html: {html}");
            let draft_json = std::fs::read_to_string(root.join("Articles/ready/demo.draft.json"))?;
            assert!(
                draft_json.contains("https://cdn.example/pic.png"),
                "draft: {draft_json}"
            );

            // media_id recorded and bundle staged to ready.
            assert_eq!(
                std::fs::read_to_string(root.join("Articles/ready/demo.media_id"))?,
                "MEDIA_NEW"
            );
            assert!(root.join("Articles/ready/demo.md").exists());

            std::fs::remove_dir_all(root)?;
            Ok(())
        }

        #[test]
        fn push_auto_publishes_verified_accounts() -> Result<(), Box<dyn std::error::Error>> {
            let root = temp_root("push-pipeline-publish")?;
            let drafts = article_dir(&root);
            create_file(
                &drafts.join("demo.md"),
                "---\ntitle: 自动发布\n---\n\n正文。\n",
            )?;
            create_file(&drafts.join("demo.draft.json"), DRAFT_JSON)?;

            let mock = MockWechat::start([
                r#"{"access_token":"TOK","expires_in":7200}"#,
                r#"{"errcode":0,"media_id":"MEDIA_PUB"}"#,
                r#"{"errcode":0,"publish_id":"PUB_777"}"#,
            ]);
            let cfg = Config {
                wechat_auto_publish: true,
                wechat_account_type: Some("verified".to_owned()),
                ..Config::default()
            };

            let drafted = push_wechat_draft_with_client(
                &root,
                &drafts.join("demo.md"),
                &cfg,
                &client(&mock),
            )?;

            assert!(
                drafted
                    .result
                    .contains("auto-published (verified): PUB_777")
            );
            let requests = mock.wait_for(3);
            assert_eq!(requests[2].path(), "/cgi-bin/freepublish/submit");
            assert!(requests[2].body_text().contains("MEDIA_PUB"));
            assert!(
                root.join("Articles/published/demo.md").exists(),
                "auto-published bundle should move to published"
            );

            std::fs::remove_dir_all(root)?;
            Ok(())
        }

        #[test]
        fn push_deletes_the_previous_draft_media_id() -> Result<(), Box<dyn std::error::Error>> {
            let root = temp_root("push-pipeline-cleanup")?;
            let drafts = article_dir(&root);
            create_file(
                &drafts.join("demo.md"),
                "---\ntitle: 覆盖草稿\n---\n\n正文。\n",
            )?;
            create_file(&drafts.join("demo.draft.json"), DRAFT_JSON)?;
            create_file(&drafts.join("demo.media_id"), "MEDIA_OLD\n")?;

            let mock = MockWechat::start([
                r#"{"access_token":"TOK","expires_in":7200}"#,
                r#"{"errcode":0,"media_id":"MEDIA_FRESH"}"#,
                r#"{"errcode":0,"errmsg":"ok"}"#,
            ]);

            let drafted = push_wechat_draft_with_client(
                &root,
                &drafts.join("demo.md"),
                &Config::default(),
                &client(&mock),
            )?;

            assert!(drafted.result.contains("deleted old draft: MEDIA_OLD"));
            let requests = mock.wait_for(3);
            assert_eq!(requests[2].path(), "/cgi-bin/draft/delete");
            assert!(requests[2].body_text().contains("MEDIA_OLD"));

            std::fs::remove_dir_all(root)?;
            Ok(())
        }

        #[test]
        fn push_stops_when_credentials_are_rejected() -> Result<(), Box<dyn std::error::Error>> {
            let root = temp_root("push-pipeline-40164")?;
            let drafts = article_dir(&root);
            create_file(
                &drafts.join("demo.md"),
                "---\ntitle: IP 白名单\n---\n\n正文。\n",
            )?;
            create_file(&drafts.join("demo.draft.json"), DRAFT_JSON)?;

            let mock = MockWechat::start([
                r#"{"errcode":40164,"errmsg":"invalid ip 5.5.5.5 not in whitelist"}"#,
            ]);

            let err = push_wechat_draft_with_client(
                &root,
                &drafts.join("demo.md"),
                &Config::default(),
                &client(&mock),
            )
            .expect_err("token failure must abort the push");

            assert!(err.to_string().contains("40164"));
            // No draft was created, no media_id written, bundle untouched.
            assert_eq!(mock.request_count(), 1);
            assert!(!drafts.join("demo.media_id").exists());
            assert!(drafts.join("demo.md").exists());
            assert!(!root.join("Articles/ready/demo.md").exists());

            std::fs::remove_dir_all(root)?;
            Ok(())
        }

        #[test]
        fn push_reports_auto_publish_failure_without_failing_the_push()
        -> Result<(), Box<dyn std::error::Error>> {
            let root = temp_root("push-pipeline-publish-fail")?;
            let drafts = article_dir(&root);
            create_file(
                &drafts.join("demo.md"),
                "---\ntitle: 发布受限\n---\n\n正文。\n",
            )?;
            create_file(&drafts.join("demo.draft.json"), DRAFT_JSON)?;

            let mock = MockWechat::start([
                r#"{"access_token":"TOK","expires_in":7200}"#,
                r#"{"errcode":0,"media_id":"MEDIA_KEEP"}"#,
                r#"{"errcode":48001,"errmsg":"api unauthorized"}"#,
            ]);
            let cfg = Config {
                wechat_auto_publish: true,
                wechat_account_type: Some("verified".to_owned()),
                ..Config::default()
            };

            let drafted = push_wechat_draft_with_client(
                &root,
                &drafts.join("demo.md"),
                &cfg,
                &client(&mock),
            )?;

            assert!(
                drafted.result.contains("auto-publish failed"),
                "result: {}",
                drafted.result
            );
            assert!(drafted.result.contains("48001"));
            // Draft is still staged to ready, not published.
            assert!(root.join("Articles/ready/demo.md").exists());
            assert!(!root.join("Articles/published/demo.md").exists());

            std::fs::remove_dir_all(root)?;
            Ok(())
        }

        /// `update-draft` 的用途就是把更新后的 HTML 推到已有草稿，所以旧产物
        /// 对它的伤害比 `push` 更直接。门禁必须在换 token 之前生效——这里故意
        /// 不给任何微信凭据，若门禁排在联网之后，就会先报缺凭据而非 StaleRender。
        #[test]
        fn update_draft_rejects_stale_html_before_credentials()
        -> Result<(), Box<dyn std::error::Error>> {
            let root = temp_root("push-update-draft-stale")?;
            let md = root.join("Articles/drafts/demo.md");
            create_file(&md, "---\ntitle: T\n---\n\n正文。\n")?;
            create_file(
                &root.join("Articles/drafts/demo.html"),
                "<p style=\"white-space:pre-wrap;\">旧</p>\n",
            )?;
            create_file(
                &root.join("Articles/drafts/demo.draft.json"),
                "{\"articles\":[]}",
            )?;

            let err = update_draft(&root, &md, Some("MEDIA_1"), &Config::default()).unwrap_err();
            assert!(
                matches!(err, AppError::StaleRender { .. }),
                "expected StaleRender before any credential/network work, got: {err}"
            );

            std::fs::remove_dir_all(root)?;
            Ok(())
        }

        /// 反过来：新鲜产物不能被误拦，否则这条命令永远推不出去。
        ///
        /// 凭据走注入的 mock：这条命令在门禁之后会去换 token，测试若直接读进程环境
        /// 里的真实 `WECHAT_APPID` / `WECHAT_SECRET`，就会真的打微信接口（换 token
        /// 会让旧 token 失效）。门禁本身另用一次直接调用钉住，那条不依赖凭据通道。
        #[test]
        fn update_draft_allows_fresh_html_past_the_gate() -> Result<(), Box<dyn std::error::Error>>
        {
            let root = temp_root("push-update-draft-fresh")?;
            let md = root.join("Articles/drafts/demo.md");
            create_file(&md, "---\ntitle: T\n---\n\n正文。\n")?;
            create_file(
                &root.join("Articles/drafts/demo.html"),
                "<p style=\"white-space:normal;\">新</p>\n",
            )?;
            create_file(
                &root.join("Articles/drafts/demo.draft.json"),
                "{\"articles\":[]}",
            )?;

            // 门禁必须放行新鲜产物——这一条与凭据通道无关，是这个测试真正要守的。
            crate::render::ensure_render_is_fresh(&md, &root.join("Articles/drafts"), "demo")?;

            let mock = MockWechat::start([r#"{"access_token":"TOK","expires_in":7200}"#]);

            let err =
                update_draft_with_client(&root, &md, Some("MEDIA_1"), &Config::default(), || {
                    Ok(client(&mock))
                })
                .unwrap_err();

            assert!(
                !matches!(err, AppError::StaleRender { .. }),
                "fresh HTML must pass the gate, got: {err}"
            );

            std::fs::remove_dir_all(root)?;
            Ok(())
        }

        /// 文案扫描口径：标题 + 摘要 + 正文，跳过围栏代码块与行内代码；只收 high-risk，
        /// `notice` 级（「最好」）不进结果；按 `word@origin` 去重。
        #[test]
        fn scan_article_copy_risk_covers_title_digest_and_body_only_high_levels() {
            let md = "---\ntitle: 全网第一的 Rust 教程\ndigest: 最佳摘要，最好的选择\n---\n\n正文提到顶级方案。\n\n```text\n第一\n```\n\n行内 `最优` 不算。\n";

            let findings = scan_article_copy_risk(md);
            assert!(
                findings
                    .iter()
                    .any(|f| f.word == "第一" && f.origin == "title"),
                "{findings:?}"
            );
            assert!(
                findings
                    .iter()
                    .any(|f| f.word == "最佳" && f.origin == "digest"),
                "{findings:?}"
            );
            assert!(
                findings
                    .iter()
                    .any(|f| f.word == "顶级" && f.origin.starts_with("body:L")),
                "{findings:?}"
            );
            assert!(
                !findings.iter().any(|f| f.word == "最优"),
                "inline code must be skipped: {findings:?}"
            );
            assert!(
                !findings
                    .iter()
                    .any(|f| f.word == "第一" && f.origin.starts_with("body:")),
                "fenced code must be skipped: {findings:?}"
            );
            assert!(
                !findings.iter().any(|f| f.word == "最好"),
                "notice-level wording must not enter the high-risk list: {findings:?}"
            );
        }

        /// 硬闸只对「真会自动群发」的配置生效：开关打开且账号不是 personal。
        #[test]
        fn auto_publish_copy_risk_gate_only_fires_for_non_personal_auto_publish() {
            let risky = "---\ntitle: 全网第一的教程\n---\n\n正文。\n";
            let verified = Config {
                wechat_auto_publish: true,
                wechat_account_type: Some("verified".to_owned()),
                ..Config::default()
            };
            let err = auto_publish_copy_risk_gate(&verified, risky, "push")
                .expect_err("auto-publish must refuse high-risk copy");
            assert!(
                matches!(err, AppError::BuildFailed { step: "push", .. }),
                "got: {err:?}"
            );
            let message = err.to_string();
            assert!(message.contains("广告法高危词"), "{message}");
            assert!(message.contains("第一@title"), "{message}");

            let personal = Config {
                wechat_auto_publish: true,
                wechat_account_type: Some("personal".to_owned()),
                ..Config::default()
            };
            let hits = auto_publish_copy_risk_gate(&personal, risky, "push")
                .expect("personal accounts never auto-publish, so only warn");
            assert!(!hits.is_empty());

            let draft_only = Config::default();
            assert!(auto_publish_copy_risk_gate(&draft_only, risky, "push").is_ok());

            let clean = "---\ntitle: 普通标题\n---\n\n正文。\n";
            let service = Config {
                wechat_auto_publish: true,
                wechat_account_type: Some("service".to_owned()),
                ..Config::default()
            };
            assert!(auto_publish_copy_risk_gate(&service, clean, "push").is_ok());
            assert!(!auto_publish_active(&draft_only));
        }

        /// 公众号 AI 标识硬闸：AI 生成/辅助未声明 wechat 时连只建草稿也拒
        /// （其他平台声明不能替代）；已声明只建草稿放行、自动群发仍拒；
        /// 纯人工不拦，未标记不拦只提示。
        #[test]
        fn wechat_ai_label_gate_blocks_undeclared_ai_and_auto_publish() {
            let verified = Config {
                wechat_auto_publish: true,
                wechat_account_type: Some("verified".to_owned()),
                ..Config::default()
            };
            let draft_only = Config::default();

            // 旧 ai_generated: true 无 ai_declared：草稿路径也硬拒，错误走既有
            // BuildFailed 契约（--json 同 schema），且给出补声明的明确下一步。
            let ai_md = "---\ntitle: 普通标题\nai_generated: true\n---\n\n正文。\n";
            let err = wechat_ai_label_gate(&draft_only, ai_md, "push")
                .expect_err("undeclared AI-generated article must block wechat push");
            assert!(
                matches!(err, AppError::BuildFailed { step: "push", .. }),
                "got: {err:?}"
            );
            let message = err.to_string();
            assert!(message.contains("ai_generated: true"), "{message}");
            assert!(message.contains("ai_declared 未包含 wechat"), "{message}");
            assert!(message.contains("ai_declared: wechat"), "{message}");

            // ai_content: assisted 只声明了抖音：不能替代公众号，照样拒。
            let assisted =
                "---\ntitle: 普通标题\nai_content: assisted\nai_declared: douyin\n---\n\n正文。\n";
            let err = wechat_ai_label_gate(&draft_only, assisted, "ship")
                .expect_err("assisted without wechat declaration must block");
            assert!(
                matches!(err, AppError::BuildFailed { step: "ship", .. }),
                "got: {err:?}"
            );
            assert!(err.to_string().contains("AI 辅助"), "{err}");

            // 已声明 wechat：只建草稿 / personal 放行，自动群发仍拒（API 勾不了声明）。
            let declared = "---\ntitle: 普通标题\nai_content: generated\nai_declared: wechat,douyin\n---\n\n正文。\n";
            assert!(wechat_ai_label_gate(&draft_only, declared, "push").is_ok());
            let personal = Config {
                wechat_auto_publish: true,
                wechat_account_type: Some("personal".to_owned()),
                ..Config::default()
            };
            assert!(wechat_ai_label_gate(&personal, declared, "push").is_ok());
            let err = wechat_ai_label_gate(&verified, declared, "push")
                .expect_err("auto-publish must refuse AI content even when declared");
            assert!(err.to_string().contains("自动群发"), "{err}");
            assert!(
                err.to_string().contains("ai_declared 已包含 wechat"),
                "{err}"
            );

            // 纯人工不拦（自动群发也不拦）；未标记不拦只提示，不误伤存量。
            let human = "---\ntitle: 普通标题\nai_content: human\n---\n\n正文。\n";
            assert!(wechat_ai_label_gate(&verified, human, "push").is_ok());
            assert_eq!(ai_declaration_warning_line(human), "");
            let unmarked = "---\ntitle: 普通标题\n---\n\n正文。\n";
            assert!(wechat_ai_label_gate(&verified, unmarked, "push").is_ok());
            assert!(ai_declaration_warning_line(unmarked).contains("未标记 ai_content"));
            assert!(ai_declaration_warning_line(declared).contains("ai_declared 已包含 wechat"));
            assert!(ai_declaration_warning_line(ai_md).contains("ai_declared 未包含 wechat"));
        }

        /// 自动群发 + AI 声明：在换 token / 发任何请求之前拒，不写 media_id、不搬 bundle；
        /// 同时命中广告法高危词时先报 AI 声明（AI 拒绝排在文案高危词拒绝之前）。
        #[test]
        fn push_refuses_auto_publish_ai_declaration_before_any_request()
        -> Result<(), Box<dyn std::error::Error>> {
            let root = temp_root("push-pipeline-ai-declaration-block")?;
            let drafts = article_dir(&root);
            create_file(
                &drafts.join("demo.md"),
                "---\ntitle: 全网第一的 Rust 教程\nai_generated: true\n---\n\n正文。\n",
            )?;
            create_file(&drafts.join("demo.draft.json"), DRAFT_JSON)?;

            let mock = MockWechat::start([] as [&str; 0]);
            let cfg = Config {
                wechat_auto_publish: true,
                wechat_account_type: Some("verified".to_owned()),
                ..Config::default()
            };

            let err =
                push_wechat_draft_with_client(&root, &drafts.join("demo.md"), &cfg, &client(&mock))
                    .expect_err("AI-declared article must block auto-publish");
            assert!(
                matches!(&err, AppError::BuildFailed { step: "push", .. }),
                "got: {err:?}"
            );
            let message = err.to_string();
            assert!(message.contains("ai_generated: true"), "{message}");
            assert!(message.contains("AI 生成"), "{message}");
            assert!(
                !message.contains("广告法高危词"),
                "AI refusal must precede the copy-risk refusal: {message}"
            );
            assert_eq!(mock.request_count(), 0, "must refuse before any token call");
            assert!(!drafts.join("demo.media_id").exists());
            assert!(!root.join("Articles/ready/demo.md").exists());

            std::fs::remove_dir_all(root)?;
            Ok(())
        }

        /// 自动群发 + 高危文案：在换 token / 发任何请求之前拒，不写 media_id、不搬 bundle。
        #[test]
        fn push_refuses_auto_publish_high_risk_before_any_request()
        -> Result<(), Box<dyn std::error::Error>> {
            let root = temp_root("push-pipeline-copy-risk-block")?;
            let drafts = article_dir(&root);
            create_file(
                &drafts.join("demo.md"),
                "---\ntitle: 全网第一的 Rust 教程\n---\n\n正文。\n",
            )?;
            create_file(&drafts.join("demo.draft.json"), DRAFT_JSON)?;

            let mock = MockWechat::start([] as [&str; 0]);
            let cfg = Config {
                wechat_auto_publish: true,
                wechat_account_type: Some("verified".to_owned()),
                ..Config::default()
            };

            let err =
                push_wechat_draft_with_client(&root, &drafts.join("demo.md"), &cfg, &client(&mock))
                    .expect_err("high-risk copy must block auto-publish");
            assert!(
                matches!(&err, AppError::BuildFailed { step: "push", .. }),
                "got: {err:?}"
            );
            let message = err.to_string();
            assert!(message.contains("广告法高危词"), "{message}");
            assert!(message.contains("第一@title"), "{message}");
            assert_eq!(mock.request_count(), 0, "must refuse before any token call");
            assert!(!drafts.join("demo.media_id").exists());
            assert!(!root.join("Articles/ready/demo.md").exists());

            std::fs::remove_dir_all(root)?;
            Ok(())
        }

        /// 只建草稿（不自动群发）时不拒：照常建草稿，结果里打印 warning 与命中定位。
        #[test]
        fn draft_only_push_warns_on_high_risk_without_refusing()
        -> Result<(), Box<dyn std::error::Error>> {
            let root = temp_root("push-pipeline-copy-risk-warn")?;
            let drafts = article_dir(&root);
            create_file(
                &drafts.join("demo.md"),
                "---\ntitle: 全网第一的 Rust 教程\n---\n\n正文。\n",
            )?;
            create_file(&drafts.join("demo.draft.json"), DRAFT_JSON)?;

            let mock = MockWechat::start([
                r#"{"access_token":"TOK","expires_in":7200}"#,
                r#"{"errcode":0,"media_id":"MEDIA_RISK"}"#,
            ]);
            let drafted = push_wechat_draft_with_client(
                &root,
                &drafts.join("demo.md"),
                &Config::default(),
                &client(&mock),
            )?;

            assert_eq!(drafted.media_id, "MEDIA_RISK");
            assert!(
                drafted.result.contains("广告法高危词"),
                "{}",
                drafted.result
            );
            assert!(drafted.result.contains("第一@title"), "{}", drafted.result);
            assert!(drafted.result.contains("MEDIA_RISK"));
            let requests = mock.wait_for(2);
            assert_eq!(requests[0].path(), "/cgi-bin/token");
            assert_eq!(requests[1].path(), "/cgi-bin/draft/add");

            std::fs::remove_dir_all(root)?;
            Ok(())
        }

        /// 已声明 wechat 的 AI 文章只建草稿不拒：照常建草稿，结果里提醒
        /// 人工发表时勾选平台 AI 声明。
        #[test]
        fn draft_only_push_warns_on_ai_declaration_without_refusing()
        -> Result<(), Box<dyn std::error::Error>> {
            let root = temp_root("push-pipeline-ai-declaration-warn")?;
            let drafts = article_dir(&root);
            create_file(
                &drafts.join("demo.md"),
                "---\ntitle: 普通标题\nai_generated: true\nai_declared: wechat\n---\n\n正文。\n",
            )?;
            create_file(&drafts.join("demo.draft.json"), DRAFT_JSON)?;

            let mock = MockWechat::start([
                r#"{"access_token":"TOK","expires_in":7200}"#,
                r#"{"errcode":0,"media_id":"MEDIA_AI"}"#,
            ]);
            let drafted = push_wechat_draft_with_client(
                &root,
                &drafts.join("demo.md"),
                &Config::default(),
                &client(&mock),
            )?;

            assert_eq!(drafted.media_id, "MEDIA_AI");
            assert!(
                drafted.result.contains("ai_generated: true"),
                "{}",
                drafted.result
            );
            assert!(drafted.result.contains("AI 生成"), "{}", drafted.result);
            assert!(
                drafted.result.contains("ai_declared 已包含 wechat"),
                "{}",
                drafted.result
            );
            let requests = mock.wait_for(2);
            assert_eq!(requests[0].path(), "/cgi-bin/token");
            assert_eq!(requests[1].path(), "/cgi-bin/draft/add");

            std::fs::remove_dir_all(root)?;
            Ok(())
        }

        /// AI 辅助未声明 wechat：只建草稿也硬拒，且在换 token / 发任何请求之前，
        /// 不写 media_id、不搬 bundle（公众号无离线包，闸门必须落在发布路径上）。
        #[test]
        fn push_refuses_undeclared_ai_assisted_before_any_request()
        -> Result<(), Box<dyn std::error::Error>> {
            let root = temp_root("push-pipeline-ai-assisted-undeclared")?;
            let drafts = article_dir(&root);
            create_file(
                &drafts.join("demo.md"),
                "---\ntitle: 普通标题\nai_content: assisted\nai_declared: douyin\n---\n\n正文。\n",
            )?;
            create_file(&drafts.join("demo.draft.json"), DRAFT_JSON)?;

            let mock = MockWechat::start([] as [&str; 0]);
            let err = push_wechat_draft_with_client(
                &root,
                &drafts.join("demo.md"),
                &Config::default(),
                &client(&mock),
            )
            .expect_err("undeclared AI-assisted article must block wechat draft push");
            assert!(
                matches!(&err, AppError::BuildFailed { step: "push", .. }),
                "got: {err:?}"
            );
            let message = err.to_string();
            assert!(message.contains("AI 辅助"), "{message}");
            assert!(message.contains("ai_declared 未包含 wechat"), "{message}");
            assert_eq!(mock.request_count(), 0, "must refuse before any token call");
            assert!(!drafts.join("demo.media_id").exists());
            assert!(!root.join("Articles/ready/demo.md").exists());

            std::fs::remove_dir_all(root)?;
            Ok(())
        }

        /// `update-draft` 不拒但带出 warning：已有草稿的更新照常成功，手动发表前改文案。
        #[test]
        fn update_draft_warns_about_high_risk_copy_without_refusing()
        -> Result<(), Box<dyn std::error::Error>> {
            let root = temp_root("push-update-draft-copy-risk")?;
            let md = root.join("Articles/drafts/demo.md");
            create_file(&md, "---\ntitle: 全网第一的标题\n---\n\n正文。\n")?;
            create_file(
                &root.join("Articles/drafts/demo.html"),
                "<p style=\"white-space:normal;\">新</p>\n",
            )?;
            create_file(
                &root.join("Articles/drafts/demo.draft.json"),
                "{\"articles\":[{\"title\":\"全网第一的标题\",\"content\":\"<p>新</p>\"}]}",
            )?;
            let mock = MockWechat::start([
                r#"{"access_token":"TOK","expires_in":7200}"#,
                r#"{"errcode":0,"errmsg":"ok"}"#,
            ]);

            let result =
                update_draft_with_client(&root, &md, Some("MEDIA_1"), &Config::default(), || {
                    Ok(client(&mock))
                })?;

            assert!(result.contains("updated draft"), "{result}");
            assert!(result.contains("广告法高危词"), "{result}");
            assert!(result.contains("第一@title"), "{result}");
            let requests = mock.wait_for(2);
            assert_eq!(requests[0].path(), "/cgi-bin/token");
            assert_eq!(requests[1].path(), "/cgi-bin/draft/update");

            std::fs::remove_dir_all(root)?;
            Ok(())
        }

        /// `update-draft` 不拒 AI 声明文章，但结果里带 AI 声明提醒（只更新草稿、不群发）。
        #[test]
        fn update_draft_warns_about_ai_declaration_without_refusing()
        -> Result<(), Box<dyn std::error::Error>> {
            let root = temp_root("push-update-draft-ai-declaration")?;
            let md = root.join("Articles/drafts/demo.md");
            create_file(
                &md,
                "---\ntitle: 普通标题\nai_generated: true\n---\n\n正文。\n",
            )?;
            create_file(
                &root.join("Articles/drafts/demo.html"),
                "<p style=\"white-space:normal;\">新</p>\n",
            )?;
            create_file(
                &root.join("Articles/drafts/demo.draft.json"),
                "{\"articles\":[{\"title\":\"普通标题\",\"content\":\"<p>新</p>\"}]}",
            )?;
            let mock = MockWechat::start([
                r#"{"access_token":"TOK","expires_in":7200}"#,
                r#"{"errcode":0,"errmsg":"ok"}"#,
            ]);

            let result =
                update_draft_with_client(&root, &md, Some("MEDIA_1"), &Config::default(), || {
                    Ok(client(&mock))
                })?;

            assert!(result.contains("updated draft"), "{result}");
            assert!(result.contains("ai_generated: true"), "{result}");
            assert!(result.contains("AI 生成"), "{result}");
            let requests = mock.wait_for(2);
            assert_eq!(requests[0].path(), "/cgi-bin/token");
            assert_eq!(requests[1].path(), "/cgi-bin/draft/update");

            std::fs::remove_dir_all(root)?;
            Ok(())
        }
    }
}
