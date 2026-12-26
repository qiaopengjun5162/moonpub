//! Generate Xiaohongshu-style vertical knowledge cards from a MoonPub article.
//!
//! This is the inheritable core distilled from the "Punk XHS Cards" methodology:
//! a long article is split into a cover + a sequence of inner cards, plus a
//! platform-agnostic `publish-copy` (title + alt titles + body + tags).
//!
//! By default it stays a **planning** tool: `card-plan.md` + `publish-copy.md`, no
//! imagery of any kind. With `png: true` it additionally renders the plan through
//! the built-in `card_html` templates and screenshots them at 1080×1440 with the
//! local Chrome, the same way `cover --screenshot` produces a cover PNG. That path
//! generates no artwork and calls no image API — it typesets text we already have.

use std::fs;
use std::path::Path;

use serde::Serialize;

use crate::article::{
    article_slug, cover_title, parse_frontmatter, resolve_article_path, strip_frontmatter,
};
use crate::card_html::{self, CardPaint, CardStyle};
use crate::config::Config;
use crate::error::AppError;

#[derive(Debug, Serialize)]
pub struct CardsResult {
    pub article: String,
    pub title: String,
    pub theme: Option<String>,
    /// 实际使用的卡片配色风格（`classic` / `sunset` / `ocean` / `midnight`）。
    pub style: &'static str,
    pub accent_color: String,
    /// 卡片总张数，**含封面**。以前这个字段记的是内页数，于是 `--png` 的摘要打印
    /// `cards: 6`，紧下一行又说 `png: … (7 files)`——同一个命令的两行自相矛盾，
    /// 读者不知道哪个是真的（2026-12-14 真机）。现在它和 `manifest.json` 里的条目数
    /// 同一个口径：封面就是 `01`。
    pub card_count: usize,
    pub card_plan_path: String,
    pub publish_copy_path: String,
    /// 目录名（`png: true` 时已创建），内部是 `01.png`..`NN.png`。
    pub cards_dir: Option<String>,
    /// 真正落盘的 PNG，**下标就是发布顺序**：`01` 是封面，`02` 起是内页。
    pub png_paths: Vec<String>,
    /// 排版越界提醒：文字装不下最小字号时必须说出来，不能等发布后才发现裁字。
    pub warnings: Vec<String>,
}

/// Map a MoonPub `theme` to a Xiaohongshu card accent color.
/// Mirrors each theme's visual identity without requiring image generation.
pub fn accent_color_for(theme: Option<&str>) -> &'static str {
    match theme {
        Some("geek-black") => "#22C55E",
        Some("cyber") => "#A855F7",
        Some("blueprint") => "#2563EB",
        Some("gradient") => "#EC4899",
        Some("newsletter") | Some("magazine") => "#B45309",
        Some("ink") | Some("serif") => "#1F2937",
        Some("minimal") | Some("porcelain") | Some("moonlit") => "#0F172A",
        Some("monokai") => "#5F8C1F",
        Some("dracula") => "#7C4DFF",
        Some("nord") => "#4C8A9E",
        Some("one-dark") => "#3B7DD8",
        Some("gruvbox") => "#C2410C",
        Some("paper-red") => "#B23A2B",
        _ => "#2563EB",
    }
}

/// Extract the inner text of a `:::name ... :::` fenced block (if present).
fn extract_fence_block(body: &str, name: &str) -> Option<String> {
    let marker = format!(":::{name}");
    let mut capture = false;
    let mut out: Vec<&str> = Vec::new();
    for raw in body.lines() {
        let line = raw.trim();
        if line == marker || line.starts_with(&format!("{marker} ")) {
            capture = true;
            continue;
        }
        if capture && line == ":::" {
            break;
        }
        if capture {
            out.push(raw);
        }
    }
    if out.is_empty() {
        None
    } else {
        Some(out.join("\n").trim().to_owned())
    }
}

/// Remove the given `:::name ... :::` fenced blocks (including inner lines).
fn remove_fence_blocks(body: &str, names: &[&str]) -> String {
    let mut out: Vec<&str> = Vec::new();
    let mut skipping = false;
    for raw in body.lines() {
        let line = raw.trim();
        if line.starts_with(":::") {
            let is_target = names
                .iter()
                .any(|n| line == format!(":::{n}") || line.starts_with(&format!(":::{n} ")));
            if is_target {
                skipping = true;
                continue;
            }
            if skipping && line == ":::" {
                skipping = false;
                continue;
            }
        }
        if !skipping {
            out.push(raw);
        }
    }
    out.join("\n")
}

/// Split article body into inner-card sections. Each `## ` heading starts a new card.
fn split_into_sections(body: &str) -> Vec<(String, String)> {
    let mut sections: Vec<(String, String)> = Vec::new();
    let mut title: Option<String> = None;
    let mut buf: Vec<String> = Vec::new();

    for raw in body.lines() {
        let line = raw.trim_end();
        if let Some(rest) = line.strip_prefix("## ") {
            flush_section(&mut title, &mut buf, &mut sections);
            title = Some(rest.trim().to_owned());
            continue;
        }
        if line.starts_with("# ") {
            continue; // H1 is the article title (cover already carries it)
        }
        if line.starts_with(":::") {
            continue; // fence markers already stripped upstream
        }
        if is_directive_meta(line) {
            continue; // drop MoonPub block metadata (label:/number:/适合谁：…)
        }
        buf.push(line.to_owned());
    }
    flush_section(&mut title, &mut buf, &mut sections);

    if sections.is_empty() {
        let content = body.trim().to_owned();
        if !content.is_empty() {
            sections.push(("正文".to_owned(), content));
        }
    }
    sections
}

/// Drop MoonPub block metadata lines that are not real prose (shortcode directives).
fn is_directive_meta(line: &str) -> bool {
    let l = line.trim_start();
    l.starts_with("label:")
        || l.starts_with("number:")
        || l.starts_with("适合谁")
        || l.starts_with("type:")
        || l.starts_with("theme:")
        || l.starts_with("color:")
}

fn flush_section(
    title: &mut Option<String>,
    buf: &mut Vec<String>,
    sections: &mut Vec<(String, String)>,
) {
    let content = buf.join("\n").trim().to_owned();
    if content.is_empty() {
        return;
    }
    let heading = title.take().unwrap_or_else(|| "正文".to_owned());
    sections.push((heading, content));
    buf.clear();
}

/// Generate `card-plan.md` + `publish-copy.md` next to the article, and with
/// `png` also `<slug>.cards/NN.{html,png}` plus a `manifest.json`.
pub fn generate_cards(
    articles_dir: &Path,
    cfg: &Config,
    article: &Path,
    png: bool,
    style: Option<&str>,
) -> Result<CardsResult, AppError> {
    let style = match style {
        Some(name) => CardStyle::parse(name).ok_or_else(|| AppError::UnknownCardStyle {
            name: name.to_owned(),
        })?,
        None => CardStyle::Classic,
    };
    let article_path = resolve_article_path(articles_dir, article);
    let md = fs::read_to_string(&article_path).map_err(|source| AppError::Io {
        path: article_path.clone(),
        source,
    })?;
    let front = parse_frontmatter(&md);
    let body = strip_frontmatter(&md);

    let title = cover_title(&front, &md, &article_path);
    let theme = front.theme.clone();
    let accent = card_html::style_accent(style)
        .map(str::to_owned)
        .unwrap_or_else(|| accent_color_for(theme.as_deref()).to_owned());
    let author = cfg
        .wechat_author
        .clone()
        .or(front.wechat_author.clone())
        .or(front.author.clone())
        .unwrap_or_else(|| "寻月阁".to_owned());

    let intro = extract_fence_block(body, "intro");
    let summary = extract_fence_block(body, "summary");
    let subtitle = intro
        .as_deref()
        .and_then(|t| t.lines().find(|l| !l.trim().is_empty()))
        .unwrap_or("")
        .to_owned();

    let split_body = remove_fence_blocks(body, &["intro", "summary"]);
    let sections = split_into_sections(&split_body);

    let slug = article_slug(&article_path)?;
    let out_dir = article_path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| articles_dir.to_path_buf());
    let card_plan_path = out_dir.join(format!("{slug}.card-plan.md"));
    let publish_copy_path = out_dir.join(format!("{slug}.publish-copy.md"));

    let meta = PlanMeta {
        accent: &accent,
        theme: &theme,
        style: style.name(),
    };
    let card_plan = build_card_plan_with_style(&title, &author, &meta, &subtitle, &sections);
    let publish_copy = build_publish_copy(&title, &summary, &intro, &sections, &front.tags);

    fs::write(&card_plan_path, card_plan).map_err(|source| AppError::Io {
        path: card_plan_path.clone(),
        source,
    })?;
    fs::write(&publish_copy_path, publish_copy).map_err(|source| AppError::Io {
        path: publish_copy_path.clone(),
        source,
    })?;

    let mut warnings: Vec<String> = Vec::new();
    let mut png_paths: Vec<String> = Vec::new();
    let mut cards_dir: Option<String> = None;
    if png {
        let dir = out_dir.join(format!("{slug}.cards"));
        fs::create_dir_all(&dir).map_err(|source| AppError::Io {
            path: dir.clone(),
            source,
        })?;
        let paint = CardPaint::new(&accent, style);
        let (captured, capture_warnings) =
            render_card_pngs(&dir, &title, &subtitle, &author, paint, &sections, &slug)?;
        png_paths = captured;
        warnings = capture_warnings;
        cards_dir = Some(dir.display().to_string());
        if png_paths.is_empty() {
            // 用户点名要图，一张也没出来就不能退 0：只写 HTML 与「已生成」的
            // 绿灯叠在一起，下一个环节会把没图的卡片目录当成品打包。
            return Err(AppError::Io {
                path: dir,
                source: std::io::Error::other(warnings.join("; ")),
            });
        }
    }

    Ok(CardsResult {
        article: article_path.display().to_string(),
        title,
        theme,
        style: style.name(),
        accent_color: accent,
        card_count: sections.len() + 1,
        card_plan_path: card_plan_path.display().to_string(),
        publish_copy_path: publish_copy_path.display().to_string(),
        cards_dir,
        png_paths,
        warnings,
    })
}

/// `manifest.json` 的卡片条目。
#[derive(Debug, Serialize)]
struct CardEntry {
    index: usize,
    html: String,
    png: String,
    heading: String,
}

/// `<slug>.cards/manifest.json`：把「编号 → 章节」的映射存成数据，不靠人记。
/// `title` 一并存进去：下游 `xhs-package --cards` 靠它把文章标题当默认标题基底，
/// 不用再猜「照片」还是「卡片」。
#[derive(Debug, Serialize)]
struct CardsManifest {
    article: String,
    title: String,
    canvas: [u32; 2],
    author: String,
    accent: String,
    style: &'static str,
    cards: Vec<CardEntry>,
}

/// 把切分计划渲染成 HTML 并逐张截图。
///
/// 文件名的下标就是发布顺序（`01` = 封面），不是「card-00 对应 assets/01」那种
/// 两套编号：2026-12-14 就是被这种错位坑到把新卡片覆盖到上一张的 PNG 上，
/// 事后只能靠 md5 + 肉眼重验。这里只有一个编号，没得错。
///
/// 返回（PNG 路径，警告）。警告包括：Chrome 缺失、单张截图失败、排版模型算出装不下、
/// 某张没被实测到。
///
/// 硬错只有一种：浏览器实测到文字溢出画布（`AppError::CardOverflow`）。估算当提醒、
/// 实测当终审——判据得分工，不然两个信号相互否定的时候没人知道听哪个（2026-12-14
/// 旧模型按 0.62em 折算字宽，对纯中文乐观 1.57 倍，386 字的一节它选 40px 报「装得下」，
/// 真实排版要 1216px）。
fn render_card_pngs(
    dir: &Path,
    title: &str,
    subtitle: &str,
    author: &str,
    paint: CardPaint<'_>,
    sections: &[(String, String)],
    slug: &str,
) -> Result<(Vec<String>, Vec<String>), AppError> {
    let total = sections.len() + 1;
    let mut htmls: Vec<(usize, String, String)> = Vec::with_capacity(total);
    let mut warnings: Vec<String> = Vec::new();
    htmls.push((
        COVER_CARD,
        title.to_owned(),
        card_html::cover_html_with_style(title, subtitle, author, paint),
    ));
    if card_html::plan_cover(title, subtitle).overflows() {
        // 封面的副信息来自 `:::intro`，长到顶穿页脚时先提醒，硬不硬由下面的实测定。
        warnings.push(format!(
            "card {COVER_CARD:02} (cover): subtitle is too tall for the cover canvas — shorten the `:::intro` block"
        ));
    }
    for (i, (heading, body)) in sections.iter().enumerate() {
        let index = inner_card_index(i);
        let fit = card_html::plan_inner(heading, body);
        if fit.overflows() {
            // 模型只提醒，不硬拦：排版的那份真相是 CSS，估算的作用是让人在不开
            // Chrome 的时候也能提前听见一句。数字一起给，是因为「超了」两个字
            // 不告诉人是差 8px 还是差 800px。
            warnings.push(format!(
                "card {index:02} (\"{heading}\"): {} chars need {:.0}px of {:.0}px at {:.0}px text — split this section or cut it down",
                card_html::body_chars(body),
                fit.need_px,
                fit.avail_px,
                fit.body_px
            ));
        }
        htmls.push((
            index,
            heading.clone(),
            card_html::inner_html_with_style(index, total, heading, body, author, paint),
        ));
    }

    let (width, height) = card_html::canvas();
    let mut pngs: Vec<String> = Vec::with_capacity(htmls.len());
    let mut entries: Vec<CardEntry> = Vec::with_capacity(htmls.len());
    let mut clipped: Vec<(usize, i64)> = Vec::new();
    for (index, label, html) in &htmls {
        let html_name = format!("{index:02}.html");
        let png_name = format!("{index:02}.png");
        let html_path = dir.join(&html_name);
        fs::write(&html_path, html).map_err(|source| AppError::Io {
            path: html_path.clone(),
            source,
        })?;
        let png_path = dir.join(&png_name);
        match crate::cover::capture_html_png_measured(&html_path, &png_path, width, height) {
            (Some(reason), _) => warnings.push(format!("card {index:02}: {reason}")),
            (None, over) => {
                let cut = over.filter(|px| *px > 0);
                if let Some(px) = cut {
                    // 实测说溢出，这张 PNG 就是被裁的残卡：删掉它，别让它进下游打包。
                    if let Err(source) = fs::remove_file(&png_path) {
                        warnings.push(format!(
                            "card {index:02}: cannot remove the clipped PNG {}: {source}",
                            png_path.display()
                        ));
                    }
                    clipped.push((*index, px));
                }
                if over.is_none() {
                    // 「没量到」不等于「没裁」：图照留，但要说清这张没被浏览器核过。
                    warnings.push(format!(
                        "card {index:02}: layout was not measured; check this PNG by eye"
                    ));
                }
                if cut.is_none() {
                    pngs.push(png_path.display().to_string());
                    entries.push(CardEntry {
                        index: *index,
                        html: html_name,
                        png: png_name,
                        heading: label.clone(),
                    });
                }
            }
        }
    }
    if !clipped.is_empty() {
        // 一次报全部，不报第一个就停：让人改一轮撞一张、七八张卡跑七八遍，
        // 是这条链路最贵的一种浪费（用户要的是「一次输入、多平台快发」）。
        return Err(card_overflow_error(dir, &clipped));
    }
    if !entries.is_empty() {
        // manifest.json 把「哪张号对应哪一节」写在地盘上：下游打包不用猜，
        // 也不用靠 md5 反推刚才截的到底是哪张。
        let manifest = CardsManifest {
            article: slug.to_owned(),
            title: title.to_owned(),
            canvas: [width, height],
            author: author.to_owned(),
            accent: paint.accent.to_owned(),
            style: paint.style.name(),
            cards: entries,
        };
        let path = dir.join("manifest.json");
        let json = serde_json::to_string_pretty(&manifest).map_err(|source| AppError::Io {
            path: path.clone(),
            source: std::io::Error::new(std::io::ErrorKind::InvalidData, source),
        })?;
        fs::write(&path, format!("{json}\n")).map_err(|source| AppError::Io { path, source })?;
    }
    Ok((pngs, warnings))
}

/// 实测到文字溢出画布时构造硬错；顺手删掉上一轮的 `manifest.json`，避免下游
/// 把残卡当成品打包（2026-12-14 真机撞到过）。
fn card_overflow_error(dir: &Path, clipped: &[(usize, i64)]) -> AppError {
    // 上一轮成功留下的 manifest.json 必须一起删：它记的还是「七张全部就绪」，
    // 而 `xhs-package --cards` 只认这个台账、不看 `cards --png` 的退出码，
    // 残目录会被当成成品打包发出去。
    let stale_manifest = dir.join("manifest.json");
    let stale_note = match fs::remove_file(&stale_manifest) {
        Ok(()) => Some(
            "removed the stale manifest.json so no downstream step packages this partial set"
                .to_owned(),
        ),
        Err(source) if source.kind() == std::io::ErrorKind::NotFound => None,
        Err(source) => Some(format!(
            "could not remove the stale manifest {}: {source} — it describes an older, complete set; delete it before running xhs-package",
            stale_manifest.display()
        )),
    };
    let mut details = clipped
        .iter()
        .map(|(index, px)| {
            format!("card {index:02} spills {px}px past the canvas (text is cut off)")
        })
        .collect::<Vec<_>>();
    if let Some(note) = stale_note {
        details.push(note);
    }
    AppError::CardOverflow {
        details: details.join("\n  "),
    }
}

/// 封面固定占 1 号，内页从 2 号起。
const COVER_CARD: usize = 1;

/// 第 `section` 个内页（0 起）对应的卡片序号。
fn inner_card_index(section: usize) -> usize {
    COVER_CARD + 1 + section
}

/// 全部卡片序号：封面 + 每个内页一个。`card-plan.md` 的小节标题、`NN.html` /
/// `NN.png` 的文件名、`manifest.json` 的 `index` 三个地方都从这里取，否则就会重演
/// 2026-12-14 的事故：计划里「01 = 第一节」、文件里「01 = 封面」，照着计划编号
/// 截图的人把新卡覆盖到了上一张上。
fn card_indices(section_count: usize) -> Vec<usize> {
    std::iter::once(COVER_CARD)
        .chain((0..section_count).map(inner_card_index))
        .collect()
}

/// 卡片计划头部的配色元数据：主色、正文主题名与卡片风格。
struct PlanMeta<'a> {
    accent: &'a str,
    theme: &'a Option<String>,
    style: &'a str,
}

fn build_card_plan_with_style(
    title: &str,
    author: &str,
    meta: &PlanMeta<'_>,
    subtitle: &str,
    sections: &[(String, String)],
) -> String {
    let mut s = String::new();
    s.push_str(&format!("# 卡片切分计划 · {title}\n\n"));
    s.push_str("> 由 `moonpub cards` 生成（Punk XHS Cards 方法论：长文 → 竖版卡片）\n");
    s.push_str(&format!(
        "> 作者/IP：{author} · 主题色：{}（theme: {} · style: {}）\n\n",
        meta.accent,
        meta.theme.as_deref().unwrap_or("default"),
        meta.style,
    ));

    let indices = card_indices(sections.len());
    s.push_str(&format!("## {:02} · 封面\n", indices[0]));
    s.push_str(&format!("- 标题：{title}\n"));
    s.push_str(&format!("- 作者：{author}\n"));
    s.push_str(&format!("- 主色：{}\n", meta.accent));
    if !subtitle.is_empty() {
        s.push_str(&format!("- 副信息：{subtitle}\n"));
    }
    s.push('\n');

    match (indices.get(1), indices.last()) {
        (Some(&first), Some(&last)) if first <= last => {
            s.push_str(&format!("## 内页（{first:02}–{last:02}）\n"));
        }
        _ => s.push_str("## 内页\n"),
    }
    for (i, (heading, content)) in sections.iter().enumerate() {
        s.push_str(&format!("**{:02} · {heading}**\n", inner_card_index(i)));
        s.push_str(content);
        s.push_str("\n\n");
    }
    s
}

fn build_publish_copy(
    title: &str,
    summary: &Option<String>,
    intro: &Option<String>,
    sections: &[(String, String)],
    tags: &[String],
) -> String {
    let mut s = String::new();
    s.push_str(&format!("# 发布文案 · {title}\n\n"));
    s.push_str("> Punk XHS Cards 的 `publish-copy.md` 结构：1 主标题 + 3 备选 + 1 正文 + 标签\n\n");

    s.push_str("## 推荐标题\n");
    s.push_str(&format!("{title}\n\n"));

    s.push_str("## 备选标题\n");
    s.push_str(&format!("1. {title}｜一篇讲透\n"));
    s.push_str(&format!("2. 别再踩坑：{title}\n"));
    s.push_str(&format!("3. {title}（建议收藏）\n\n"));

    s.push_str("## 正文（可直接发布）\n");
    let body = if let Some(summary) = summary {
        summary.clone()
    } else if let Some(intro) = intro {
        let mut b = intro.clone();
        if let Some((_, first)) = sections.first() {
            b.push_str("\n\n");
            b.push_str(first);
        }
        b
    } else if let Some((_, first)) = sections.first() {
        first.clone()
    } else {
        String::new()
    };
    s.push_str(&body);
    s.push_str("\n\n");

    s.push_str("## 话题标签\n");
    if tags.is_empty() {
        s.push_str("#内容创作 #工具推荐 #公众号运营\n");
    } else {
        let joined = tags
            .iter()
            .map(|t| format!("#{t}"))
            .collect::<Vec<_>>()
            .join(" ");
        s.push_str(&joined);
        s.push('\n');
    }
    s
}

/// Human-readable summary for non-JSON output.
pub fn cards_text(result: &CardsResult) -> String {
    // 张数必须说清「含封面」：只印一个数，读者会拿它去对目录里的 PNG 数量，
    // 而 `card-plan.md` 里内页是从 `02` 开始编的。
    let inner = result.card_count.saturating_sub(1);
    let mut out = format!(
        "cards generated\n  title:    {}\n  style:    {}\n  accent:   {}\n  cards:    {} (cover + {inner} sections)\n  plan:     {}\n  copy:     {}",
        result.title,
        result.style,
        result.accent_color,
        result.card_count,
        result.card_plan_path,
        result.publish_copy_path,
    );
    if let Some(dir) = &result.cards_dir {
        out.push_str(&format!(
            "\n  png:      {} ({} files, 01 is the cover)",
            dir,
            result.png_paths.len(),
        ));
    }
    for warning in &result.warnings {
        out.push_str(&format!("\n  warn:     {warning}"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_card_plan(
        title: &str,
        author: &str,
        accent: &str,
        theme: &Option<String>,
        subtitle: &str,
        sections: &[(String, String)],
    ) -> String {
        let meta = PlanMeta {
            accent,
            theme,
            style: CardStyle::Classic.name(),
        };
        build_card_plan_with_style(title, author, &meta, subtitle, sections)
    }

    #[test]
    fn accent_color_falls_back_to_blueprint_blue() {
        assert_eq!(accent_color_for(None), "#2563EB");
        assert_eq!(accent_color_for(Some("blueprint")), "#2563EB");
        assert_eq!(accent_color_for(Some("geek-black")), "#22C55E");
        assert_eq!(accent_color_for(Some("unknown-theme")), "#2563EB");
    }

    #[test]
    fn accent_color_covers_editor_scheme_themes() {
        assert_eq!(accent_color_for(Some("monokai")), "#5F8C1F");
        assert_eq!(accent_color_for(Some("dracula")), "#7C4DFF");
        assert_eq!(accent_color_for(Some("nord")), "#4C8A9E");
        assert_eq!(accent_color_for(Some("one-dark")), "#3B7DD8");
        assert_eq!(accent_color_for(Some("gruvbox")), "#C2410C");
        assert_eq!(accent_color_for(Some("paper-red")), "#B23A2B");
    }

    #[test]
    fn unknown_style_is_rejected_before_touching_the_article() {
        let err = generate_cards(
            Path::new("/nonexistent"),
            &Config::default(),
            Path::new("missing.md"),
            false,
            Some("neon"),
        )
        .unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("unknown card style: neon"), "{msg}");
        assert!(msg.contains("classic, sunset, ocean, midnight"), "{msg}");
    }

    #[test]
    fn gradient_style_overrides_theme_accent_and_is_recorded_in_the_plan() {
        let dir = tmp_articles_dir("style");
        let md = dir.join("article.md");
        fs::write(
            &md,
            "---\ntitle: 风格\ntheme: geek-black\n---\n\n## 第一节\n正文。\n",
        )
        .unwrap();
        let classic = generate_cards(
            &dir,
            &Config::default(),
            Path::new("article.md"),
            false,
            None,
        )
        .unwrap();
        assert_eq!(classic.style, "classic");
        assert_eq!(classic.accent_color, "#22C55E");

        let midnight = generate_cards(
            &dir,
            &Config::default(),
            Path::new("article.md"),
            false,
            Some("Midnight"),
        )
        .unwrap();
        assert_eq!(midnight.style, "midnight");
        assert_eq!(midnight.accent_color, "#22d3ee");
        let plan = fs::read_to_string(&midnight.card_plan_path).unwrap();
        assert!(plan.contains("style: midnight"), "{plan}");
        assert!(plan.contains("#22d3ee"), "{plan}");
        let text = cards_text(&midnight);
        assert!(text.contains("style:    midnight"), "{text}");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn split_into_sections_uses_h2_headings() {
        let body =
            "# 标题\n\n:::intro\n引言内容\n:::\n\n## 第一节\n第一节正文\n\n## 第二节\n第二节正文\n";
        let stripped = remove_fence_blocks(body, &["intro", "summary"]);
        let sections = split_into_sections(&stripped);
        assert_eq!(sections.len(), 2);
        assert_eq!(sections[0].0, "第一节");
        assert!(sections[0].1.contains("第一节正文"));
        assert_eq!(sections[1].0, "第二节");
    }

    #[test]
    fn split_into_sections_falls_back_to_single_card() {
        let body = "只有一段正文，没有小标题。\n";
        let sections = split_into_sections(body);
        assert_eq!(sections.len(), 1);
        assert_eq!(sections[0].0, "正文");
    }

    #[test]
    fn extract_fence_block_reads_inner_text() {
        let body = "前言\n\n:::summary\n这是摘要。\n多行。\n:::\n\n后文";
        assert_eq!(
            extract_fence_block(body, "summary"),
            Some("这是摘要。\n多行。".to_owned())
        );
    }

    use crate::config::Config;
    use std::fs;
    use std::path::Path;

    #[test]
    fn build_card_plan_numbers_inner_sections_and_renders_meta() {
        let sections = vec![
            ("第一节".to_string(), "第一节正文".to_string()),
            ("第二节".to_string(), "第二节正文".to_string()),
        ];
        let plan = build_card_plan(
            "示例标题",
            "寻月阁",
            "#2563EB",
            &Some("blueprint".to_string()),
            "引言一句",
            &sections,
        );
        assert!(plan.contains("## 01 · 封面"));
        assert!(plan.contains("**02 · 第一节**"));
        assert!(plan.contains("**03 · 第二节**"));
        assert!(plan.contains("寻月阁"));
        assert!(plan.contains("#2563EB"));
        assert!(plan.contains("theme: blueprint"));
        assert!(plan.contains("副信息：引言一句"));
    }

    #[test]
    fn build_card_plan_omits_subtitle_when_empty() {
        let sections = vec![("正文".to_string(), "内容".to_string())];
        let plan = build_card_plan("T", "A", "#000", &None, "", &sections);
        assert!(!plan.contains("副信息"));
        assert!(plan.contains("theme: default"));
    }

    #[test]
    fn card_plan_and_png_files_share_one_numbering() {
        // 计划里写的编号必须就是文件名里的编号；这两套数字一旦分叉，
        // 下游照着计划取图就会差一位（2026-12-14 的覆盖事故）。
        assert_eq!(card_indices(3), vec![1, 2, 3, 4]);
        assert_eq!(inner_card_index(0), 2);
        assert_eq!(inner_card_index(2), 4);

        let sections = vec![("第一节".to_string(), "内容".to_string())];
        let plan = build_card_plan("T", "A", "#000", &None, "", &sections);
        assert!(plan.contains("**02 · 第一节**"), "{plan}");
        assert!(!plan.contains("**01 · 第一节**"), "{plan}");
    }

    #[test]
    fn card_plan_survives_an_empty_section_list() {
        let plan = build_card_plan("T", "A", "#000", &None, "", &[]);
        assert!(plan.contains("## 01 · 封面"), "{plan}");
        assert!(plan.contains("## 内页\n"), "{plan}");
    }

    #[test]
    fn build_publish_copy_prefers_summary_then_intro_then_first_section() {
        let sections = vec![("第一节".to_string(), "首节内容".to_string())];
        let summary = build_publish_copy(
            "标题",
            &Some("摘要文本".to_string()),
            &Some("引言文本".to_string()),
            &sections,
            &[],
        );
        assert!(summary.contains("摘要文本"));
        assert!(!summary.contains("引言文本"));

        let intro =
            build_publish_copy("标题", &None, &Some("引言文本".to_string()), &sections, &[]);
        assert!(intro.contains("引言文本"));
        assert!(intro.contains("首节内容"));

        let first = build_publish_copy("标题", &None, &None, &sections, &[]);
        assert!(first.contains("首节内容"));
    }

    #[test]
    fn build_publish_copy_uses_default_tags_when_empty() {
        let sections = vec![("正文".to_string(), "内容".to_string())];
        let copy = build_publish_copy("T", &None, &None, &sections, &[]);
        assert!(copy.contains("#内容创作 #工具推荐 #公众号运营"));
    }

    #[test]
    fn build_publish_copy_uses_provided_tags() {
        let sections = vec![("正文".to_string(), "内容".to_string())];
        let copy = build_publish_copy(
            "T",
            &None,
            &None,
            &sections,
            &["Rust".to_string(), "编程".to_string()],
        );
        assert!(copy.contains("#Rust #编程"));
        assert!(!copy.contains("#内容创作"));
    }

    #[test]
    fn remove_fence_blocks_strips_named_blocks() {
        let body = "前\n\n:::intro\n引言\n:::\n\n中\n\n:::summary\n摘要\n:::\n\n后";
        let out = remove_fence_blocks(body, &["intro", "summary"]);
        assert!(out.contains("前"));
        assert!(out.contains("中"));
        assert!(out.contains("后"));
        assert!(!out.contains("引言"));
        assert!(!out.contains("摘要"));
    }

    #[test]
    fn is_directive_meta_recognizes_shortcode_metadata() {
        assert!(is_directive_meta("label: foo"));
        assert!(is_directive_meta("number: 3"));
        assert!(is_directive_meta("适合谁：所有人"));
        assert!(is_directive_meta("type: callout"));
        assert!(is_directive_meta("theme: cyber"));
        assert!(is_directive_meta("color: red"));
        assert!(!is_directive_meta("普通正文一行"));
    }

    #[test]
    fn cards_text_renders_summary() {
        let r = CardsResult {
            article: "a.md".to_string(),
            title: "T".to_string(),
            theme: Some("cyber".to_string()),
            style: "classic",
            accent_color: "#A855F7".to_string(),
            card_count: 3,
            card_plan_path: "p".to_string(),
            publish_copy_path: "c".to_string(),
            cards_dir: None,
            png_paths: vec![],
            warnings: vec![],
        };
        let t = cards_text(&r);
        assert!(t.contains("cards generated"));
        assert!(t.contains("T"));
        assert!(t.contains("cards:    3 (cover + 2 sections)"), "{t}");
        // 没开 --png 时不该假称有图。
        assert!(!t.contains("png:"), "{t}");
    }

    #[test]
    fn cards_text_reports_png_dir_and_warnings() {
        let r = CardsResult {
            article: "a.md".to_string(),
            title: "T".to_string(),
            theme: None,
            style: "classic",
            accent_color: "#2563EB".to_string(),
            card_count: 5,
            card_plan_path: "p".to_string(),
            publish_copy_path: "c".to_string(),
            cards_dir: Some("a.cards".to_string()),
            png_paths: vec!["a.cards/01.png".to_string(), "a.cards/02.png".to_string()],
            warnings: vec!["card 03: screenshot failed".to_string()],
        };
        let t = cards_text(&r);
        assert!(t.contains("a.cards"), "{t}");
        assert!(t.contains("2 files"), "{t}");
        assert!(t.contains("01 is the cover"), "{t}");
        assert!(t.contains("card 03: screenshot failed"), "{t}");
    }

    /// 张数必须含封面，且与给文件名的那套编号同一个口径。
    ///
    /// 真机 2026-12-14：摘要打 `cards: 6`、png 行打 `7 files`，同一个命令的两行
    /// 自相矛盾。这条测试钉住「封面算一张」，并把 `card_count` 与 `card_indices`
    /// 对齐——下游 `xhs-package --cards` 认的是文件名编号，不是章节序号。
    #[test]
    fn the_summary_counts_the_cover_like_the_file_numbers_do() {
        let dir = tmp_articles_dir("count");
        let md = dir.join("article.md");
        fs::write(
            &md,
            "---\ntitle: 计数\n---\n\n## 第一节\n甲\n\n## 第二节\n乙\n",
        )
        .unwrap();

        let result = generate_cards(
            &dir,
            &Config::default(),
            Path::new("article.md"),
            false,
            None,
        )
        .unwrap();
        assert_eq!(result.card_count, 3, "封面就是 01，必须算一张");
        assert_eq!(
            card_indices(result.card_count - 1).len(),
            result.card_count,
            "card_count 与文件名编号不是同一个口径"
        );
        let t = cards_text(&result);
        assert!(t.contains("cards:    3 (cover + 2 sections)"), "{t}");

        let _ = fs::remove_dir_all(&dir);
    }

    fn tmp_articles_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("moonpub-cards-{tag}"));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn generate_cards_splits_long_article_into_multiple_cards() {
        let dir = tmp_articles_dir("multi");
        let md = dir.join("article.md");
        fs::write(
            &md,
            "---\ntitle: 示例文章\n---\n\n:::intro\n引言内容\n:::\n\n## 第一节\n第一节正文\n\n## 第二节\n第二节正文\n",
        )
        .unwrap();

        let result = generate_cards(
            &dir,
            &Config::default(),
            Path::new("article.md"),
            false,
            None,
        )
        .unwrap();
        // 两节 + 封面 = 3 张，与计划里的 `01 封面 / 02 / 03` 对得上。
        assert_eq!(result.card_count, 3);
        assert!(fs::metadata(&result.card_plan_path).is_ok());
        assert!(fs::metadata(&result.publish_copy_path).is_ok());

        let plan = fs::read_to_string(&result.card_plan_path).unwrap();
        assert!(plan.contains("**02 · 第一节**"));
        assert!(plan.contains("**03 · 第二节**"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn generate_cards_falls_back_to_single_card_without_h2() {
        let dir = tmp_articles_dir("single");
        let md = dir.join("article.md");
        fs::write(&md, "---\ntitle: 单卡\n---\n\n只有一段正文，没有小标题。\n").unwrap();

        let result = generate_cards(
            &dir,
            &Config::default(),
            Path::new("article.md"),
            false,
            None,
        )
        .unwrap();
        // 只有一段正文也要加封面：1 + 1 = 2。
        assert_eq!(result.card_count, 2);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn generate_cards_strips_block_metadata_from_card_body() {
        let dir = tmp_articles_dir("meta");
        let md = dir.join("article.md");
        fs::write(
            &md,
            "---\ntitle: 元数据清理\n---\n\n## 一节\nlabel: foo\nnumber: 3\n适合谁：所有人\n真实正文\n",
        )
        .unwrap();

        let result = generate_cards(
            &dir,
            &Config::default(),
            Path::new("article.md"),
            false,
            None,
        )
        .unwrap();
        let plan = fs::read_to_string(&result.card_plan_path).unwrap();
        assert!(!plan.contains("label: foo"));
        assert!(!plan.contains("number: 3"));
        assert!(!plan.contains("适合谁：所有人"));
        assert!(plan.contains("真实正文"));

        let _ = fs::remove_dir_all(&dir);
    }
}
