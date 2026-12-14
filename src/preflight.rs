use std::path::{Path, PathBuf};

use crate::article::{
    extract_title_from_body, parse_frontmatter, resolve_article_path, wechat_title,
};
use crate::bundle::ArticleBundle;
use crate::error::AppError;
use crate::layout_audit::audit_html_file;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreflightCheck {
    pub id: &'static str,
    pub status: &'static str,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreflightReport {
    pub article_path: PathBuf,
    pub html_path: PathBuf,
    pub draft_json_path: PathBuf,
    pub media_id_path: PathBuf,
    pub passed: bool,
    pub checks: Vec<PreflightCheck>,
    pub next_command: String,
    pub next_step: &'static str,
}

pub fn preflight_article(articles_dir: &Path, article: &Path) -> Result<PreflightReport, AppError> {
    let article = resolve_article_path(articles_dir, article);
    let bundle = ArticleBundle::from_markdown(&article)?;
    let mut checks = Vec::new();

    push_check(
        &mut checks,
        "markdown",
        bundle.has_markdown(),
        format!("markdown exists: {}", bundle.markdown_path().display()),
        format!("markdown missing: {}", bundle.markdown_path().display()),
    );
    push_check(
        &mut checks,
        "html",
        bundle.has_html(),
        format!("rendered HTML exists: {}", bundle.html_path().display()),
        format!("rendered HTML missing: {}", bundle.html_path().display()),
    );
    push_check(
        &mut checks,
        "draft_json",
        bundle.has_draft_json(),
        format!("draft JSON exists: {}", bundle.draft_json_path().display()),
        format!("draft JSON missing: {}", bundle.draft_json_path().display()),
    );

    // 盘上的 HTML 到底是不是「这份 Markdown + 这个二进制」渲染出来的。
    //
    // 以前只能靠 mtime 与旧 bug 的样式签名去猜（`ensure_render_is_fresh` 的第二层），
    // 而 `git checkout` 能把 mtime 拨新、新 bug 也不长那个签名。现在 `render` 会写
    // `<slug>.render.json`，这里直接对内容指纹：源变了就硬失败——那是唯一会
    // 「推上去是旧内容」的情形；产物被手改 / 换了版本渲染只提示。
    checks.push(if bundle.has_html() && bundle.has_markdown() {
        match crate::provenance::drift(
            bundle.markdown_path(),
            bundle.html_path(),
            crate::provenance::RENDERER_VERSION,
        )? {
            None => PreflightCheck {
                id: "artifact_provenance",
                status: "warn",
                message: "no render record next to this HTML; preflight cannot tell whether it \
                          still matches the Markdown — run `moonpub render <article.md>` to record it"
                    .to_owned(),
            },
            Some(drift) => match &drift.source {
                Some(mismatch) => PreflightCheck {
                    id: "artifact_provenance",
                    status: "fail",
                    message: format!(
                        "the Markdown changed after the HTML was rendered (recorded {}, now {}); \
                         the draft would publish stale content — run `moonpub render <article.md>`",
                        crate::provenance::short_hash(&mismatch.recorded),
                        crate::provenance::short_hash(&mismatch.current)
                    ),
                },
                None if drift.is_clean() => PreflightCheck {
                    id: "artifact_provenance",
                    status: "pass",
                    message: format!(
                        "render record matches this Markdown and moonpub {}",
                        crate::provenance::RENDERER_VERSION
                    ),
                },
                None => PreflightCheck {
                    id: "artifact_provenance",
                    status: "warn",
                    message: drift.warnings().join("; "),
                },
            },
        }
    } else {
        PreflightCheck {
            id: "artifact_provenance",
            status: "skip",
            message: "markdown or HTML missing; nothing to compare".to_owned(),
        }
    });

    if bundle.has_html() {
        let audit = audit_html_file(bundle.html_path())?;
        if audit.passed {
            checks.push(PreflightCheck {
                id: "layout_audit",
                status: if audit.warnings.is_empty() {
                    "pass"
                } else {
                    "warn"
                },
                message: if audit.warnings.is_empty() {
                    "layout audit passed".to_owned()
                } else {
                    format!(
                        "layout audit passed with warnings: {}",
                        audit.warnings.join("; ")
                    )
                },
            });
        } else {
            checks.push(PreflightCheck {
                id: "layout_audit",
                status: "fail",
                message: format!("layout audit failed: {}", audit.errors.join("; ")),
            });
        }
    } else {
        checks.push(PreflightCheck {
            id: "layout_audit",
            status: "skip",
            message: "rendered HTML missing; run render before layout audit".to_owned(),
        });
    }

    checks.push(PreflightCheck {
        id: "media_id",
        status: if bundle.has_media_id() {
            "pass"
        } else {
            "warn"
        },
        message: if bundle.has_media_id() {
            format!("media_id exists: {}", bundle.media_id_path().display())
        } else {
            "media_id missing; article has not been pushed to WeChat draft yet".to_owned()
        },
    });

    // 封面缺失时微信会拿正文第一张图当封面——这正是线上文章封面难看的根因。
    // `<slug>.cover.{png,jpg,jpeg}` 任一存在才算过（`cover_image_path` 的清单）。
    let cover = crate::cover::cover_image_path(bundle.markdown_path());
    checks.push(PreflightCheck {
        id: "cover",
        status: if cover.is_some() { "pass" } else { "warn" },
        message: match &cover {
            Some(p) => format!("cover image ready: {}", p.display()),
            None => "cover image missing; WeChat will use the first body image as the cover — run `moonpub cover <article> --screenshot`".to_owned(),
        },
    });

    // 原图完整 ≠ 公众号裁切后可用。2026-07-15 真实事故：900×500 工作流封面
    // 按 900×383 横版、500×500 方图裁切后，底部确认按钮和左侧素材卡被切掉。
    // 这里复用 cover-safe-zone 的像素启发式，只读、不写预览图；warn 不硬拦。
    checks.push(match &cover {
        Some(path) => match crate::cover::decode_cover(path) {
            Ok(decoded) => {
                let (_, _, verdicts) = crate::cover::inspect_image(&decoded);
                // 方图裁切是横版封面的常态：500×500 会从 900 宽里切掉左右各 200px，
                // 任何把标题放中间的模板都会「损失」三成以上像素。只要横版和缩略图
                // 没切到内容，方图这点损失不该天天报警——否则 19 篇里 8 篇都 warn，
                // 这个检查就变成了噪音，真问题反而被淹掉。
                let severe: Vec<_> = verdicts
                    .iter()
                    .filter(|v| v.is_severe())
                    .map(|v| format!("{} {}%", v.kind.label(), v.clipped_percent))
                    .collect();
                let square: Vec<_> = verdicts
                    .iter()
                    .filter(|v| v.is_square_only_clip())
                    .map(|v| format!("{} {}%", v.kind.label(), v.clipped_percent))
                    .collect();
                if severe.is_empty() {
                    PreflightCheck {
                        id: "cover_safe_zone",
                        status: "pass",
                        message: if square.is_empty() {
                            "cover content fits all three WeChat crop views".to_owned()
                        } else {
                            format!(
                                "landscape and thumbnail views are safe; the square share view trims the sides ({}), which is normal for a 900×500 cover",
                                square.join(", ")
                            )
                        },
                    }
                } else {
                    PreflightCheck {
                        id: "cover_safe_zone",
                        status: "warn",
                        message: format!(
                            "cover content may be clipped ({}); run `moonpub cover-safe-zone <article>` to see the overlay preview",
                            severe.join(", ")
                        ),
                    }
                }
            }
            Err(e) => PreflightCheck {
                id: "cover_safe_zone",
                status: "warn",
                message: format!("cover image cannot be decoded: {e}; skip safe-zone check"),
            },
        },
        None => PreflightCheck {
            id: "cover_safe_zone",
            status: "skip",
            message: "no cover image to check".to_owned(),
        },
    });

    // WeChat hard limits (ported from wx-cli scripts/check-public-draft-style.mjs):
    // title must exist and fit 64 chars, digest (when set) must fit 120 chars,
    // and the body H1 should match the authored title. Limits are character-based
    // (not UTF-8 bytes) so Chinese titles are not false-flagged.
    // 文件在却读不出来（非法 UTF-8 / 权限变化）不能当成「没有可检查的内容」：
    // 那会让标题、摘要、图片链接整块检查消失，而 passed 只看有没有 fail，
    // 于是门禁在最该拦的时候亮绿灯。这里必须留下一条显式 fail。
    let markdown = if bundle.has_markdown() {
        match std::fs::read_to_string(bundle.markdown_path()) {
            Ok(md) => Some(md),
            Err(source) => {
                checks.push(PreflightCheck {
                    id: "markdown_unreadable",
                    status: "fail",
                    message: format!(
                        "cannot read {} as UTF-8: {source}; title/digest/image checks were skipped",
                        bundle.markdown_path().display()
                    ),
                });
                None
            }
        }
    } else {
        None
    };
    if let Some(md) = markdown {
        let front = parse_frontmatter(&md);
        let effective_title = wechat_title(&front, &md);
        let title_chars = effective_title.chars().count();

        if effective_title.trim().is_empty() {
            checks.push(PreflightCheck {
                    id: "title_required",
                    status: "fail",
                    message: "title missing; WeChat requires a title (set frontmatter `title` or `wechat_title`)"
                        .to_owned(),
                });
        } else if title_chars > crate::wechat::TITLE_MAX_CHARS {
            checks.push(PreflightCheck {
                id: "title_limit",
                status: "fail",
                message: format!(
                    "title exceeds WeChat {}-char limit ({} chars): {}",
                    crate::wechat::TITLE_MAX_CHARS,
                    title_chars,
                    effective_title
                ),
            });
        } else {
            checks.push(PreflightCheck {
                id: "title_limit",
                status: "pass",
                message: format!(
                    "title within {}-char limit ({} chars)",
                    crate::wechat::TITLE_MAX_CHARS,
                    title_chars
                ),
            });
        }

        match &front.digest {
            Some(d) if !d.trim().is_empty() => {
                // WeChat counts UTF-16 units, so an emoji-heavy digest can blow
                // the limit while `chars().count()` still looks fine.
                let n = crate::wechat::digest_units(d);
                if n > crate::wechat::DIGEST_MAX_UNITS {
                    checks.push(PreflightCheck {
                        id: "digest_limit",
                        status: "warn",
                        message: format!(
                            "digest is {} UTF-16 units; push will cut it to {} and add '…' (source file unchanged)",
                            n,
                            crate::wechat::DIGEST_MAX_UNITS
                        ),
                    });
                } else {
                    checks.push(PreflightCheck {
                        id: "digest_limit",
                        status: "pass",
                        message: format!("digest within 120-unit limit ({n} units)"),
                    });
                }
            }
            _ => checks.push(PreflightCheck {
                id: "digest_limit",
                status: "warn",
                message: "digest empty; WeChat will auto-extract from content".to_owned(),
            }),
        }

        // 文案风险：广告法极限词与违规表述。扫标题、摘要与正文，跳过 frontmatter、
        // 围栏代码块、行内代码、链接目标和 HTML 注释。warn 不硬拦——「最好的做法」
        // 这类叙述在技术文章里是常态，硬拦会让门禁变成噪音，真问题反而被淹掉
        // （与 cover_safe_zone 同一取舍）。
        let mut copy_hits = crate::copy_risk::scan_plain(&effective_title, "title").hits;
        if let Some(d) = front.digest.as_deref() {
            copy_hits.extend(crate::copy_risk::scan_plain(d, "digest").hits);
        }
        copy_hits.extend(crate::copy_risk::scan_markdown(&md).hits);
        let copy_report = crate::copy_risk::CopyRiskReport { hits: copy_hits };
        checks.push(if copy_report.is_clean() {
            PreflightCheck {
                id: "copy_risk",
                status: "pass",
                message: "no advertising-law or platform wording risks in title, digest, or body"
                    .to_owned(),
            }
        } else {
            PreflightCheck {
                id: "copy_risk",
                status: "warn",
                message: format!(
                    "wording risks found: {} [rules: {}] — a reminder, not legal advice; rewrite or confirm the context before publishing",
                    copy_report.summary(),
                    copy_report.rule_ids().join(", ")
                ),
            }
        });

        // `cover_style` 写错会被 `cover` / `ship` 硬失败（2026-08-25 D19 事故模式：
        // 名字不存在 → 静默回退 editorial → 暖米褐封面发出去）。这里提前一步拦住，
        // 让人在还有时间改的时候看到，而不是等到推送那一刻报错。
        if let Some(requested) = front.cover_style.as_deref() {
            if front.cover.is_some() {
                checks.push(PreflightCheck {
                    id: "cover_style",
                    status: "skip",
                    message: format!(
                        "cover_style `{requested}` is unused: frontmatter `cover` is set, so ship keeps that image"
                    ),
                });
            } else if crate::cover::is_known_style(requested) {
                checks.push(PreflightCheck {
                    id: "cover_style",
                    status: "pass",
                    message: format!("cover_style `{requested}` is a known style"),
                });
            } else {
                checks.push(PreflightCheck {
                    id: "cover_style",
                    status: "fail",
                    message: format!(
                        "unknown cover_style `{requested}`; `cover` and `ship` will refuse to run rather than fall back to editorial — run `moonpub layout-recipes` for the {} valid names",
                        crate::cover::style_names().len()
                    ),
                });
            }
        }

        if let (Some(h1), Some(authored)) = (extract_title_from_body(&md), &front.title)
            && !authored.trim().is_empty()
            && h1.trim() != authored.trim()
        {
            checks.push(PreflightCheck {
                id: "title_h1_match",
                status: "warn",
                message: format!(
                    "body H1 `{}` differs from frontmatter title `{}`",
                    h1.trim(),
                    authored.trim()
                ),
            });
        }

        // Image link integrity (ported from wx-cli scripts/check-media-links.mjs):
        // local image references in the body must resolve on disk, otherwise the
        // WeChat upload silently drops the image. Orphan images named after this
        // article's slug but not referenced are reported as warnings only.
        let md_dir = bundle
            .markdown_path()
            .parent()
            .unwrap_or_else(|| Path::new("."));
        let slug = bundle
            .markdown_path()
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("");
        let image_refs = extract_local_image_refs(&md, md_dir);
        let missing_images: Vec<&PathBuf> = image_refs.iter().filter(|p| !p.exists()).collect();
        if missing_images.is_empty() {
            checks.push(PreflightCheck {
                id: "image_links",
                status: "pass",
                message: format!(
                    "all {} local image reference(s) resolve on disk",
                    image_refs.len()
                ),
            });
        } else {
            let listed = missing_images
                .iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>()
                .join("; ");
            checks.push(PreflightCheck {
                id: "image_links",
                status: "fail",
                message: format!("{} broken image link(s): {}", missing_images.len(), listed),
            });
        }

        // Push rasterizes SVG and re-encodes oversized images automatically.
        // Reporting it here removes the "preflight green, then push fails on an
        // image" surprise that this module used to have.
        let converted: Vec<&PathBuf> = image_refs
            .iter()
            .filter(|p| p.exists() && crate::image_prep::may_need_preparation(p))
            .collect();
        if !converted.is_empty() {
            let listed = converted
                .iter()
                .filter_map(|p| p.file_name().and_then(|n| n.to_str()))
                .collect::<Vec<_>>()
                .join("; ");
            checks.push(PreflightCheck {
                id: "image_upload_ready",
                status: "pass",
                message: format!(
                    "{} image(s) will be converted to jpg/png for WeChat on push: {}",
                    converted.len(),
                    listed
                ),
            });
        }

        let orphan_images = find_orphan_images(md_dir, slug, &image_refs, front.cover.as_deref());
        if !orphan_images.is_empty() {
            let listed = orphan_images
                .iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>()
                .join("; ");
            checks.push(PreflightCheck {
                id: "orphan_images",
                status: "warn",
                message: format!(
                    "{} orphan image(s) not referenced by the article: {}",
                    orphan_images.len(),
                    listed
                ),
            });
        }
    }

    let passed = checks.iter().all(|check| check.status != "fail");
    let (next_command, next_step) = if !bundle.has_html() || !bundle.has_draft_json() {
        (
            format!("moonpub render {}", bundle.markdown_path().display()),
            "render the article before preview or WeChat draft push",
        )
    } else if checks
        .iter()
        .any(|check| check.id == "layout_audit" && check.status == "fail")
    {
        (
            format!("moonpub layout-audit {}", bundle.html_path().display()),
            "fix the rendered HTML compatibility issues before publishing",
        )
    } else if !passed {
        // 有 fail 却让用户去 push 是自相矛盾的：preflight 是发布前门禁，
        // 说明「哪里不对」的同时必须指向补救动作，而不是下一步动作。
        let first_failure = checks
            .iter()
            .find(|check| check.status == "fail")
            .map(|check| check.id)
            .unwrap_or_default();
        (
            format!("moonpub preflight {}", bundle.markdown_path().display()),
            next_step_for_failure(first_failure),
        )
    } else if !bundle.has_media_id() {
        (
            format!("moonpub push {} --render", bundle.markdown_path().display()),
            "review local preview, then explicitly push to WeChat draft when ready",
        )
    } else {
        (
            "moonpub wechat-health".to_owned(),
            "check browser automation login before backend preview-send",
        )
    };

    Ok(PreflightReport {
        article_path: bundle.markdown_path().to_path_buf(),
        html_path: bundle.html_path().to_path_buf(),
        draft_json_path: bundle.draft_json_path().to_path_buf(),
        media_id_path: bundle.media_id_path().to_path_buf(),
        passed,
        checks,
        next_command,
        next_step,
    })
}

fn push_check(
    checks: &mut Vec<PreflightCheck>,
    id: &'static str,
    ok: bool,
    ok_message: String,
    fail_message: String,
) {
    checks.push(PreflightCheck {
        id,
        status: if ok { "pass" } else { "fail" },
        message: if ok { ok_message } else { fail_message },
    });
}

/// 每个 fail 对应的补救动作。preflight 是发布前门禁：报错时 `next` 必须指向
/// 「怎么修」，而不是「下一步做什么」（否则等于一边拦一边放行）。
fn next_step_for_failure(id: &str) -> &'static str {
    match id {
        "markdown_unreadable" => {
            "fix the markdown file so it is valid UTF-8 and readable, then re-run preflight"
        }
        "title_required" => "add a frontmatter title (WeChat requires one), then re-run preflight",
        "title_limit" => {
            // 不把上限数字抄进这句：`next_step_for_failure` 返 `&'static str`，插值要改整个
            // `PreflightReport.next_step` 的类型；而真正的数字已经在同一条 `fail` 消息里
            // 由 `TITLE_MAX_CHARS` 插值出来了。这里复述一个 literal 只会在常量变动时说谎。
            "shorten the title below the limit shown above (or set frontmatter `wechat_title`), then re-run preflight"
        }
        "image_links" => "fix the broken image paths in the markdown, then re-run preflight",
        "cover_style" => {
            "fix cover_style in frontmatter (`moonpub layout-recipes` lists the valid names), then re-run preflight"
        }
        "cover_safe_zone" => {
            "run `moonpub cover-safe-zone <article>` to see the crop overlay, then pick a safer cover style"
        }
        _ => "fix the failing checks above, then re-run preflight",
    }
}

/// Image extensions considered when scanning for orphan assets.
const IMAGE_EXTS: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "svg", "bmp"];

/// Extract local (non-external) image references from a markdown body, resolving
/// relative paths against the markdown's parent directory. Handles both the
/// standard `![alt](url)` syntax and Obsidian wiki embeds `![[path]]`.
fn extract_local_image_refs(md: &str, md_dir: &Path) -> Vec<PathBuf> {
    let mut refs = Vec::new();
    let bytes = md.as_bytes();
    let mut i = 0;
    while i + 1 < bytes.len() {
        if bytes[i] == b'!' && bytes[i + 1] == b'[' {
            if i + 2 < bytes.len() && bytes[i + 2] == b'[' {
                // Obsidian wiki embed: ![[path|alias#heading]]
                if let Some(end) = md[i + 3..].find("]]") {
                    let inner = &md[i + 3..i + 3 + end];
                    let raw = inner.split(['|', '#']).next().unwrap_or("").trim();
                    if !raw.is_empty() && !is_external(raw) {
                        refs.push(resolve_local(md_dir, raw));
                    }
                    i = i + 3 + end + 2;
                    continue;
                }
            } else if let Some(paren) = md[i + 2..].find("](") {
                // Markdown image: ![alt](url)
                let start = i + 2 + paren + 2;
                if let Some(close) = md[start..].find(')') {
                    let url = md[start..start + close].trim();
                    if !url.is_empty() && !is_external(url) && !url.contains(char::is_whitespace) {
                        refs.push(resolve_local(md_dir, url));
                    }
                    i = start + close + 1;
                    continue;
                }
            }
        }
        i += 1;
    }
    refs
}

fn is_external(raw: &str) -> bool {
    let lower = raw.to_ascii_lowercase();
    lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("data:")
        || lower.starts_with("mailto:")
        || lower.starts_with("ftp://")
}

fn resolve_local(md_dir: &Path, raw: &str) -> PathBuf {
    let p = Path::new(raw);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        md_dir.join(raw)
    }
}

/// Find image files in the article directory named after this article's slug but
/// not referenced by the body or cover. Restricting to slug-prefixed names avoids
/// false positives from sibling articles sharing a `drafts`/`ready` directory.
fn find_orphan_images(
    md_dir: &Path,
    slug: &str,
    referenced: &[PathBuf],
    cover: Option<&str>,
) -> Vec<PathBuf> {
    let Ok(dir) = md_dir.read_dir() else {
        return Vec::new();
    };
    let cover_path = cover.map(|c| resolve_local(md_dir, c));
    let mut orphans = Vec::new();
    for entry in dir.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !IMAGE_EXTS.contains(&ext.as_str()) {
            continue;
        }
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        // 工具自己生成的图不算孤儿：`<slug>.cover.{png,jpg,jpeg}` 是封面，
        // `<slug>.cover-gallery.png` 是 `cover-gallery` 给作者挑风格看的拼图。
        // 正文永远不会引用它们，不跳过的话每跑一次 `cover-gallery` 就会让下一次
        // `preflight` 多一条自己造出来的警告。封面扩展名走 `cover::COVER_EXTENSIONS`
        // 同一份清单：只认 png 的话，`ship` 下载远程封面落盘的 `.cover.jpg` 会被
        // 当成孤儿图误报一遍（2026-12-13 实测）。
        let is_cover = crate::cover::COVER_EXTENSIONS
            .iter()
            .any(|ext| name == format!("{slug}.cover.{ext}"));
        if is_cover || name == format!("{slug}.cover-gallery.png") {
            continue;
        }
        if referenced.iter().any(|r| r == &path) {
            continue;
        }
        if let Some(cp) = &cover_path
            && cp == &path
        {
            continue;
        }
        if !slug.is_empty() && name.starts_with(slug) {
            orphans.push(path);
        }
    }
    orphans
}

#[cfg(test)]
mod tests {
    use crate::preflight::preflight_article;
    use crate::test_helpers::{create_file, temp_root};

    #[test]
    fn preflight_reports_missing_render_outputs() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("preflight-missing-render")?;
        let article = root.join("Articles/drafts/demo.md");
        create_file(&article, "# demo")?;

        let report = preflight_article(&root, &article)?;

        assert!(!report.passed);
        assert!(
            report
                .checks
                .iter()
                .any(|check| check.id == "html" && check.status == "fail")
        );
        assert_eq!(
            report.next_command,
            format!("moonpub render {}", article.display())
        );

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn preflight_passes_local_ready_bundle_without_media_id()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("preflight-local-ready")?;
        let article = root.join("Articles/drafts/demo.md");
        create_file(&article, "# demo")?;
        create_file(
            &root.join("Articles/drafts/demo.html"),
            r#"<section style="margin:0;text-align:left;"><p style="color:#333;">正文</p></section>"#,
        )?;
        create_file(&root.join("Articles/drafts/demo.draft.json"), "{}")?;

        let report = preflight_article(&root, &article)?;

        assert!(report.passed);
        assert!(
            report
                .checks
                .iter()
                .any(|check| check.id == "media_id" && check.status == "warn")
        );
        assert_eq!(
            report.next_command,
            format!("moonpub push {} --render", article.display())
        );

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn preflight_fails_when_markdown_is_not_valid_utf8() -> Result<(), Box<dyn std::error::Error>> {
        // 文件在、渲染产物齐，但正文不是合法 UTF-8。read_to_string 的错误曾
        // 被 `.and_then(Result::ok)` 抹成 None，标题/摘要/image_links 整块检查
        // 随之消失，report 反而 passed=true——门禁在最该拦的时候睁一只眼。
        let root = temp_root("preflight-bad-utf8")?;
        let article = root.join("Articles/drafts/demo.md");
        create_file(&article, "placeholder")?; // 先建父目录，再覆盖成非法 UTF-8
        std::fs::write(&article, [0xff, 0xfe, b'#', b' ', b'd', b'e', b'm', b'o'])?;
        create_file(
            &root.join("Articles/drafts/demo.html"),
            r#"<section style="margin:0;text-align:left;"><p>正文</p></section>"#,
        )?;
        create_file(&root.join("Articles/drafts/demo.draft.json"), "{}")?;

        let report = preflight_article(&root, &article)?;

        assert!(
            !report.passed,
            "正文读不出来时不能放行：{:?}",
            report
                .checks
                .iter()
                .map(|c| (&c.id, c.status))
                .collect::<Vec<_>>()
        );
        assert!(
            report
                .checks
                .iter()
                .any(|c| c.id == "markdown_unreadable" && c.status == "fail"),
            "应明确指出 markdown 读不出来：{:?}",
            report.checks
        );
        assert!(
            report.next_step.contains("UTF-8"),
            "补救动作要指向怎么修，而不是泛泛的提示：{}",
            report.next_step
        );

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn preflight_fails_when_the_markdown_changed_after_rendering()
    -> Result<(), Box<dyn std::error::Error>> {
        // 唯一会「推上去是旧内容」的情形：改了正文没重渲。mtime 可能被 git 拨新，
        // 内容指纹不会说谎。
        let root = temp_root("preflight-provenance-stale")?;
        let article = root.join("Articles/drafts/demo.md");
        let html = root.join("Articles/drafts/demo.html");
        create_file(&article, "# 旧标题\n\n旧正文。\n")?;
        create_file(
            &html,
            r#"<section style="margin:0;text-align:left;"><p>旧正文。</p></section>"#,
        )?;
        create_file(&root.join("Articles/drafts/demo.draft.json"), "{}")?;
        crate::provenance::write(&article, &html, crate::provenance::RENDERER_VERSION)?;

        create_file(&article, "# 旧标题\n\n新正文。\n")?;

        let report = preflight_article(&root, &article)?;

        assert!(!report.passed, "源变了必须判失败");
        let check = report
            .checks
            .iter()
            .find(|check| check.id == "artifact_provenance")
            .expect("artifact_provenance check must exist");
        assert_eq!(check.status, "fail");
        assert!(
            check
                .message
                .contains("changed after the HTML was rendered"),
            "结论要说清是源变了，实际: {}",
            check.message
        );
        assert!(
            check.message.contains("moonpub render"),
            "要给出重渲命令，实际: {}",
            check.message
        );

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn preflight_passes_when_the_render_record_matches() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("preflight-provenance-fresh")?;
        let article = root.join("Articles/drafts/demo.md");
        let html = root.join("Articles/drafts/demo.html");
        create_file(&article, "# demo\n\n正文。\n")?;
        create_file(
            &html,
            r#"<section style="margin:0;text-align:left;"><p>正文。</p></section>"#,
        )?;
        create_file(&root.join("Articles/drafts/demo.draft.json"), "{}")?;
        crate::provenance::write(&article, &html, crate::provenance::RENDERER_VERSION)?;

        let report = preflight_article(&root, &article)?;
        let check = report
            .checks
            .iter()
            .find(|check| check.id == "artifact_provenance")
            .expect("artifact_provenance check must exist");

        assert_eq!(check.status, "pass", "实际: {}", check.message);
        assert!(report.passed);

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    /// 0.4.33 及更早的产物没有记录。这时不能假装「通过」——只能说「看不出来」，
    /// 并把重渲作为下一步。假绿是这套记录要消灭的东西。
    #[test]
    fn preflight_warns_when_there_is_no_render_record() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("preflight-provenance-missing")?;
        let article = root.join("Articles/drafts/demo.md");
        create_file(&article, "# demo\n\n正文。\n")?;
        create_file(
            &root.join("Articles/drafts/demo.html"),
            r#"<section style="margin:0;text-align:left;"><p>正文。</p></section>"#,
        )?;
        create_file(&root.join("Articles/drafts/demo.draft.json"), "{}")?;

        let report = preflight_article(&root, &article)?;
        let check = report
            .checks
            .iter()
            .find(|check| check.id == "artifact_provenance")
            .expect("artifact_provenance check must exist");

        assert_eq!(check.status, "warn", "实际: {}", check.message);
        assert!(
            check.message.contains("no render record"),
            "实际: {}",
            check.message
        );

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn preflight_fails_on_an_unknown_cover_style() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("preflight-cover-style-typo")?;
        let article = root.join("Articles/drafts/demo.md");
        create_file(
            &article,
            "---\ntitle: 测试\ncover_style: swis\n---\n\n# 测试\n\n正文\n",
        )?;
        create_file(&root.join("Articles/drafts/demo.html"), "<p>正文</p>")?;
        create_file(&root.join("Articles/drafts/demo.draft.json"), "{}")?;

        let report = preflight_article(&root, &article)?;
        let check = report
            .checks
            .iter()
            .find(|check| check.id == "cover_style")
            .expect("cover_style check must exist");
        assert_eq!(check.status, "fail");
        assert!(check.message.contains("swis"), "{}", check.message);
        assert!(
            check.message.contains("layout-recipes"),
            "{}",
            check.message
        );
        assert!(!report.passed, "写错风格名时 preflight 不应放行");
        // 有 fail 时不能还叫用户 push —— next 应指向补救动作。
        assert!(
            report.next_command.starts_with("moonpub preflight"),
            "{}",
            report.next_command
        );
        assert!(
            !report.next_command.contains("push"),
            "{}",
            report.next_command
        );
        assert!(
            report.next_step.contains("cover_style"),
            "{}",
            report.next_step
        );

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn preflight_passes_a_known_cover_style() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("preflight-cover-style-ok")?;
        let article = root.join("Articles/drafts/demo.md");
        create_file(
            &article,
            "---\ntitle: 测试\ncover_style: swiss-dark\n---\n\n# 测试\n\n正文\n",
        )?;
        create_file(&root.join("Articles/drafts/demo.html"), "<p>正文</p>")?;
        create_file(&root.join("Articles/drafts/demo.draft.json"), "{}")?;

        let report = preflight_article(&root, &article)?;
        let check = report
            .checks
            .iter()
            .find(|check| check.id == "cover_style")
            .expect("cover_style check must exist");
        assert_eq!(check.status, "pass", "{}", check.message);

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn preflight_skips_cover_style_when_a_custom_cover_is_set()
    -> Result<(), Box<dyn std::error::Error>> {
        // `cover:` 存在时 ship 不生成封面，风格名字写错也不影响结果，不该拦发布。
        let root = temp_root("preflight-cover-style-unused")?;
        let article = root.join("Articles/drafts/demo.md");
        create_file(
            &article,
            "---\ntitle: 测试\ncover: ./my-cover.jpg\ncover_style: whatever\n---\n\n# 测试\n\n正文\n",
        )?;
        create_file(&root.join("Articles/drafts/demo.html"), "<p>正文</p>")?;
        create_file(&root.join("Articles/drafts/demo.draft.json"), "{}")?;

        let report = preflight_article(&root, &article)?;
        let check = report
            .checks
            .iter()
            .find(|check| check.id == "cover_style")
            .expect("cover_style check must exist");
        assert_eq!(check.status, "skip", "{}", check.message);

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn preflight_warns_when_cover_image_is_missing() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("preflight-no-cover")?;
        let article = root.join("Articles/drafts/demo.md");
        create_file(&article, "# demo")?;
        create_file(&root.join("Articles/drafts/demo.html"), "<p>正文</p>")?;
        create_file(&root.join("Articles/drafts/demo.draft.json"), "{}")?;

        let report = preflight_article(&root, &article)?;
        let cover = report
            .checks
            .iter()
            .find(|check| check.id == "cover")
            .expect("cover check must exist");
        assert_eq!(cover.status, "warn");
        assert!(cover.message.contains("first body image"));

        // 生成封面后应转为 pass
        std::fs::write(root.join("Articles/drafts/demo.cover.png"), b"png")?;
        let report = preflight_article(&root, &article)?;
        let cover = report
            .checks
            .iter()
            .find(|check| check.id == "cover")
            .expect("cover check must exist");
        assert_eq!(cover.status, "pass");

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn preflight_warns_on_copy_risk_without_blocking() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("preflight-copy-risk")?;
        let article = root.join("Articles/drafts/demo.md");
        create_file(
            &article,
            "---\ntitle: 全网第一的 Rust 教程\ndigest: 摘要\n---\n\n正文一段。\n",
        )?;
        create_file(&root.join("Articles/drafts/demo.html"), "<p>正文</p>")?;
        create_file(&root.join("Articles/drafts/demo.draft.json"), "{}")?;

        let report = preflight_article(&root, &article)?;
        let copy = report
            .checks
            .iter()
            .find(|check| check.id == "copy_risk")
            .expect("copy_risk check must exist");
        assert_eq!(copy.status, "warn", "{}", copy.message);
        assert!(copy.message.contains("第一@title"), "{}", copy.message);
        assert!(copy.message.contains("rules:"), "{}", copy.message);
        // 文案风险是提示不是门禁：passed 只看有没有 fail，这里不该因为它变 false。
        assert!(
            !report
                .checks
                .iter()
                .any(|c| c.id == "copy_risk" && c.status == "fail"),
            "copy_risk must never fail the gate"
        );

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn preflight_passes_clean_copy() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("preflight-copy-clean")?;
        let article = root.join("Articles/drafts/demo.md");
        create_file(
            &article,
            "---\ntitle: 用 Rust 写一个发布工具\ndigest: 摘要\n---\n\n第一步先装依赖。\n\n```bash\n# 第一个版本\necho 最强\n```\n",
        )?;
        create_file(&root.join("Articles/drafts/demo.html"), "<p>正文</p>")?;
        create_file(&root.join("Articles/drafts/demo.draft.json"), "{}")?;

        let report = preflight_article(&root, &article)?;
        let copy = report
            .checks
            .iter()
            .find(|check| check.id == "copy_risk")
            .expect("copy_risk check must exist");
        // 序数「第一步」、代码块里的「最强」都不算风险。
        assert_eq!(copy.status, "pass", "{}", copy.message);

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn preflight_flags_overlong_wechat_title() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("preflight-title-limit")?;
        let article = root.join("Articles/drafts/demo.md");
        let long_title = "测".repeat(70);
        create_file(
            &article,
            &format!(
                "---\ntitle: \"{}\"\ndigest: 摘要\n---\n\n# {}\n\n正文\n",
                long_title, long_title
            ),
        )?;

        // 补上 render 产物，否则 `next_step` 会停在「先去 render」那个分支，
        // `title_limit` 对应的补救文案根本不会被读到。
        create_file(&root.join("Articles/drafts/demo.html"), "<p>正文</p>")?;
        create_file(&root.join("Articles/drafts/demo.draft.json"), "{}")?;

        let report = preflight_article(&root, &article)?;

        assert!(
            report
                .checks
                .iter()
                .any(|c| c.id == "title_limit" && c.status == "fail"),
            "overlong title should fail the WeChat {}-char limit",
            crate::wechat::TITLE_MAX_CHARS
        );
        assert!(!report.passed);
        // 门禁报错必须指向「怎么修」。删掉 `title_limit` 那个 match 分支不会炸测试
        // ——它会落进 `_` 兜底文案，看起来仍然「有下一步」，但用户拿到的是
        // 「fix the failing checks above」这种同义反复。所以这里钉住具体文案。
        assert!(
            report.next_step.contains("shorten the title"),
            "title_limit 的 next_step 应指向缩短标题，实际：{}",
            report.next_step
        );

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    /// 这条测试钉的是比较符，不是那个数字：标题正好 `TITLE_MAX_CHARS` 字必须过，
    /// 多一字必须不过。这里刻意用常量而不是 literal —— 要抓的变异是 `>` 改成 `>=`；
    /// 「对外文档里的数字必须是独立字面量」那条规矩管的是给人抄的文案（见
    /// `tests/platform_limits_contract.rs`），管到专测运算符的边界上就只会在常量
    /// 变动时红成另一件事。
    #[test]
    fn preflight_title_limit_boundary_sits_on_the_constant()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("preflight-title-boundary")?;
        let article = root.join("Articles/drafts/demo.md");

        for (chars, expected) in [
            (crate::wechat::TITLE_MAX_CHARS, "pass"),
            (crate::wechat::TITLE_MAX_CHARS + 1, "fail"),
        ] {
            let title = "测".repeat(chars);
            create_file(
                &article,
                &format!("---\ntitle: \"{title}\"\ndigest: 摘要\n---\n\n正文\n"),
            )?;
            let report = preflight_article(&root, &article)?;
            let check = report
                .checks
                .iter()
                .find(|c| c.id == "title_limit")
                .expect("title_limit check must exist");
            assert_eq!(
                check.status, expected,
                "{} 字的标题应该是 {expected}: {}",
                chars, check.message
            );
        }

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn preflight_passes_valid_title_and_digest() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("preflight-valid-limits")?;
        let article = root.join("Articles/drafts/demo.md");
        create_file(
            &article,
            "---\ntitle: \"做公众号必备的 4 个工具站\"\ndigest: 从查违规词到抓素材，这份清单覆盖做号最核心的需求。\n---\n\n# 做公众号必备的 4 个工具站\n\n正文\n",
        )?;

        let report = preflight_article(&root, &article)?;

        assert!(
            report
                .checks
                .iter()
                .any(|c| c.id == "title_limit" && c.status == "pass"),
            "valid title should pass"
        );
        assert!(
            report
                .checks
                .iter()
                .any(|c| c.id == "digest_limit" && c.status == "pass"),
            "valid digest should pass"
        );

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn preflight_flags_broken_image_link() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("preflight-broken-image")?;
        let article = root.join("Articles/drafts/demo.md");
        create_file(
            &article,
            "---\ntitle: \"标题\"\ndigest: 摘要\n---\n\n# 标题\n\n![图](./missing.png)\n",
        )?;

        let report = preflight_article(&root, &article)?;

        assert!(!report.passed);
        assert!(
            report
                .checks
                .iter()
                .any(|c| c.id == "image_links" && c.status == "fail"),
            "broken image link should fail preflight"
        );

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn preflight_passes_resolved_image_reference() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("preflight-resolved-image")?;
        let article = root.join("Articles/drafts/demo.md");
        create_file(
            &article,
            "---\ntitle: \"标题\"\ndigest: 摘要\n---\n\n# 标题\n\n![图](./ok.png)\n",
        )?;
        create_file(&root.join("Articles/drafts/ok.png"), "png-bytes")?;

        let report = preflight_article(&root, &article)?;

        assert!(
            report
                .checks
                .iter()
                .any(|c| c.id == "image_links" && c.status == "pass"),
            "resolved image reference should pass"
        );

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn cover_gallery_sheet_is_not_an_orphan_image() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("preflight-gallery-image")?;
        let article = root.join("Articles/drafts/demo.md");
        create_file(
            &article,
            "---\ntitle: \"标题\"\ndigest: 摘要\n---\n\n# 标题\n\n正文\n",
        )?;
        create_file(
            &root.join("Articles/drafts/demo.cover-gallery.png"),
            "png-bytes",
        )?;

        let report = preflight_article(&root, &article)?;

        assert!(
            !report.checks.iter().any(|c| c.id == "orphan_images"),
            "the contact sheet is a tool artifact, not an unreferenced article image: {:?}",
            report.checks
        );

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    /// `<slug>.cover.jpg` 同样是封面，不是孤儿图。
    ///
    /// 只认 png 时，`ship` 下载远程封面落盘的 jpg 会被报成「正文没引用的图」，
    /// 而它恰恰是这篇文章的封面。
    #[test]
    fn jpg_cover_is_not_an_orphan_image() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("preflight-jpg-cover")?;
        let article = root.join("Articles/drafts/demo.md");
        create_file(
            &article,
            "---\ntitle: \"标题\"\ndigest: 摘要\n---\n\n# 标题\n\n正文\n",
        )?;
        create_file(&root.join("Articles/drafts/demo.cover.jpg"), "jpg-bytes")?;

        let report = preflight_article(&root, &article)?;

        assert!(
            !report.checks.iter().any(|c| c.id == "orphan_images"),
            "a .cover.jpg is the article's cover, not an orphan: {:?}",
            report.checks
        );
        assert!(
            report
                .checks
                .iter()
                .any(|c| c.id == "cover" && c.status == "pass"),
            "cover_image_path 已经认 jpg，cover 检查不该 warn：{:?}",
            report.checks
        );

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn preflight_warns_on_orphan_image() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("preflight-orphan-image")?;
        let article = root.join("Articles/drafts/demo.md");
        create_file(
            &article,
            "---\ntitle: \"标题\"\ndigest: 摘要\n---\n\n# 标题\n\n正文\n",
        )?;
        create_file(&root.join("Articles/drafts/demo-unused.png"), "png-bytes")?;

        let report = preflight_article(&root, &article)?;

        assert!(
            report
                .checks
                .iter()
                .any(|c| c.id == "orphan_images" && c.status == "warn"),
            "slug-prefixed unreferenced image should warn"
        );

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn preflight_checks_cover_safe_zone_when_a_cover_exists()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("preflight-safe-zone")?;
        let article = root.join("Articles/drafts/demo.md");
        create_file(
            &article,
            "---\ntitle: 标题\ndigest: 摘要\n---\n\n# 标题\n\n正文\n",
        )?;
        // 纯色封面：没有任何越界内容，检查项应为 pass（而不是 skip）。
        let cover = image::RgbaImage::from_pixel(900, 500, image::Rgba([10, 10, 10, 255]));
        image::save_buffer_with_format(
            root.join("Articles/drafts/demo.cover.png"),
            cover.as_raw(),
            cover.width(),
            cover.height(),
            image::ExtendedColorType::Rgba8,
            image::ImageFormat::Png,
        )?;

        let report = preflight_article(&root, &article)?;
        let check = report
            .checks
            .iter()
            .find(|c| c.id == "cover_safe_zone")
            .expect("cover_safe_zone check must exist");
        assert_eq!(check.status, "pass", "{:?}", check);

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn preflight_skips_cover_safe_zone_without_a_cover() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("preflight-no-cover-safe-zone")?;
        let article = root.join("Articles/drafts/demo.md");
        create_file(&article, "---\ntitle: 标题\n---\n\n# 标题\n\n正文\n")?;

        let report = preflight_article(&root, &article)?;
        let check = report
            .checks
            .iter()
            .find(|c| c.id == "cover_safe_zone")
            .expect("cover_safe_zone check must exist");
        assert_eq!(check.status, "skip", "{:?}", check);

        std::fs::remove_dir_all(root)?;
        Ok(())
    }
}
