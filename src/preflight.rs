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

/// `preflight` 的可选行为。默认全关：这个命令其余检查都是本地纯函数。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PreflightOptions {
    /// 探一次文中外链的可达性。要联网，只由 `--links` 打开。
    pub check_links: bool,
}

pub fn preflight_article(articles_dir: &Path, article: &Path) -> Result<PreflightReport, AppError> {
    preflight_article_with(articles_dir, article, &PreflightOptions::default())
}

pub fn preflight_article_with(
    articles_dir: &Path,
    article: &Path,
    options: &PreflightOptions,
) -> Result<PreflightReport, AppError> {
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

        // AI 腔调提醒：把提示词里「少用长句」「别套 不是…而是…」这类拉不住模型的软约束，
        // 下沉成可解释的程序扫描（判据来自 Oil 的 AI 视频工作流与 story-studio 的
        // 事实优先规则，Rust 自写，未搬代码）。和 copy_risk 一样 warn 不硬拦——正文里的
        // 强转折、长句、数字在人写的文章里都合法，硬拦只会把门禁变成噪音。
        let flavor_report = crate::ai_flavor::scan_markdown(&md);
        checks.push(if flavor_report.is_clean() {
            PreflightCheck {
                id: "ai_flavor",
                status: "pass",
                message: "no repeated cliche patterns, dense long sentences, or unsupported precise numbers"
                    .to_owned(),
            }
        } else {
            PreflightCheck {
                id: "ai_flavor",
                status: "warn",
                message: format!(
                    "AI-like writing patterns found: {} [kinds: {}] — a readability reminder, not a block; rewrite or confirm the context",
                    flavor_report.summary(),
                    flavor_report.kind_ids().join(", ")
                ),
            }
        });
        checks.push(tutorial_check(&md, &front));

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

    if options.check_links {
        push_link_checks(&mut checks, &bundle, crate::linkcheck::default_options());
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

/// 图文教程结构检查那一格。只对教程类文章生效，非教程文章记 skip。
///
/// 判据来自用户 2026-12-22 给的离线指南《图文教程制作指南》：劝退词、含糊写法、
/// 含糊验证、会随排版漂移的图号指代、未替换的【占位符】、步骤编号不连续、
/// 步骤段缺少预期结果、有步骤却没有排错/常见问题章节。和 `copy_risk` /
/// `ai_flavor` 同一取舍：只 warn 不硬拦——这些写法在正常行文里也可能合法，
/// 硬拦会把门禁变成噪音。
fn tutorial_check(md: &str, front: &crate::article::Frontmatter) -> PreflightCheck {
    let report = crate::tutorial_lint::scan_markdown(md, front);
    if !report.applicable {
        return PreflightCheck {
            id: "tutorial_lint",
            status: "skip",
            message: "not a tutorial article; tutorial checks skipped".to_owned(),
        };
    }
    if report.is_clean() {
        return PreflightCheck {
            id: "tutorial_lint",
            status: "pass",
            message: "tutorial structure looks complete: steps, expectations, and troubleshooting are present".to_owned(),
        };
    }
    PreflightCheck {
        id: "tutorial_lint",
        status: "warn",
        message: format!(
            "tutorial clarity issues found: {} [kinds: {}] — a readability reminder, not a block; fix or confirm each spot",
            report.summary(),
            report.kind_ids().join(", ")
        ),
    }
}

/// 外链探测那一格。只在 `--links` 下执行，且永远不产 `fail`。
///
/// 为什么不硬拦：探测结果受对端限流、JS 挑战、本机出口影响，误报率不可能为零；
/// 把一个不确定的信号接进发布门禁，用户很快会开始忽略整个 `preflight`。这与
/// `copy_risk` / `cover_safe_zone` 的既有定案同判据。
///
/// 探测参数由调用方传入而不是在函数里写死：报告文本要引用实际生效的 cap，写死就会
/// 在参数变化时说谎。生产路径只传 [`crate::linkcheck::default_options`]。
fn push_link_checks(
    checks: &mut Vec<PreflightCheck>,
    bundle: &ArticleBundle,
    link_options: crate::linkcheck::LinkCheckOptions,
) {
    let Ok(html) = std::fs::read_to_string(bundle.html_path()) else {
        checks.push(PreflightCheck {
            id: "links",
            status: "warn",
            message: format!(
                "link check skipped: rendered HTML unreadable at {}",
                bundle.html_path().display()
            ),
        });
        return;
    };

    let report = crate::linkcheck::check_links(&html, &link_options);
    let problems = report.problems();
    // 「probed」只能是真发过请求的那几条。把 excluded 也算进 probed，报告就会在同一
    // 行里自相矛盾（「3 条已探 …… 1 条未访问」），而这一行是唯一会被用户读到的东西。
    let excluded = report.count(|status| status == crate::linkcheck::LinkStatus::Excluded);
    let mut message = format!(
        "{} link(s) probed, {} excluded: {} ok, {} dead, {} timeout, {} unreachable; {} non-web skipped",
        report.findings.len() - excluded,
        excluded,
        report.count(|status| status == crate::linkcheck::LinkStatus::Ok),
        report.count(|status| matches!(status, crate::linkcheck::LinkStatus::Dead(_))),
        report.count(|status| status == crate::linkcheck::LinkStatus::Timeout),
        report.count(|status| status == crate::linkcheck::LinkStatus::Unreachable),
        report.non_web,
    );
    if report.capped > 0 {
        message.push_str(&format!(
            "; {} more not probed (cap {})",
            report.capped, link_options.max_links
        ));
    }
    if !problems.is_empty() {
        let listed = problems
            .iter()
            .take(5)
            .map(|finding| match &finding.note {
                Some(note) => format!("{} [{}] ({note})", finding.url, finding.status.as_str()),
                None => format!("{} [{}]", finding.url, finding.status.as_str()),
            })
            .collect::<Vec<_>>()
            .join("; ");
        let tail = if problems.len() > 5 {
            format!("; +{} more", problems.len() - 5)
        } else {
            String::new()
        };
        message.push_str(&format!(" | suspect: {listed}{tail}"));
    }

    checks.push(PreflightCheck {
        id: "links",
        status: if problems.is_empty() { "pass" } else { "warn" },
        message,
    });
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
            let next = if bytes.get(i + 2) == Some(&b'[') {
                wiki_embed(md, i, md_dir, &mut refs)
            } else {
                markdown_image(md, i, md_dir, &mut refs)
            };
            if let Some(next_i) = next {
                i = next_i;
                continue;
            }
        }
        i += 1;
    }
    refs
}

/// Obsidian `![[path|alias#heading]]`：从 `i`（指向 `!`）解析，命中则返回下个扫描位置。
fn wiki_embed(md: &str, i: usize, md_dir: &Path, refs: &mut Vec<PathBuf>) -> Option<usize> {
    let end = md[i + 3..].find("]]")?;
    let inner = &md[i + 3..i + 3 + end];
    let raw = inner.split(['|', '#']).next().unwrap_or("").trim();
    push_local_ref(md_dir, raw, false, refs);
    Some(i + 3 + end + 2)
}

/// Markdown `![alt](url)`：从 `i`（指向 `!`）解析，找到 `)` 才消费并返回下个扫描位置。
fn markdown_image(md: &str, i: usize, md_dir: &Path, refs: &mut Vec<PathBuf>) -> Option<usize> {
    let paren = md[i + 2..].find("](")?;
    let start = i + 2 + paren + 2;
    let close = md[start..].find(')')?;
    let url = md[start..start + close].trim();
    push_local_ref(md_dir, url, true, refs);
    Some(start + close + 1)
}

/// 非空、非外链、且（markdown 形态）不含空白时，才把 `raw` 解析成本地路径收进 `refs`。
fn push_local_ref(md_dir: &Path, raw: &str, reject_whitespace: bool, refs: &mut Vec<PathBuf>) {
    if raw.is_empty() || is_external(raw) {
        return;
    }
    if reject_whitespace && raw.contains(char::is_whitespace) {
        return;
    }
    refs.push(resolve_local(md_dir, raw));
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
    use crate::bundle::ArticleBundle;
    use crate::preflight::{
        PreflightOptions, preflight_article, preflight_article_with, push_link_checks,
    };
    use crate::test_helpers::{HttpFixture, HttpReply, create_file, temp_root};
    use std::time::Duration;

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
    fn preflight_warns_on_ai_flavor_without_blocking() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("preflight-ai-flavor")?;
        let article = root.join("Articles/drafts/demo.md");
        create_file(
            &article,
            "---\ntitle: 一个普通的标题\ndigest: 摘要\n---\n\n这不是运气，而是长期积累。\n那也不是偶然，而是必然。\n",
        )?;
        create_file(&root.join("Articles/drafts/demo.html"), "<p>正文</p>")?;
        create_file(&root.join("Articles/drafts/demo.draft.json"), "{}")?;

        let report = preflight_article(&root, &article)?;
        let flavor = report
            .checks
            .iter()
            .find(|check| check.id == "ai_flavor")
            .expect("ai_flavor check must exist");
        assert_eq!(flavor.status, "warn", "{}", flavor.message);
        assert!(
            flavor.message.contains("cliche@body:L2"),
            "{}",
            flavor.message
        );
        assert!(flavor.message.contains("kinds:"), "{}", flavor.message);
        assert!(
            !report
                .checks
                .iter()
                .any(|c| c.id == "ai_flavor" && c.status == "fail"),
            "ai_flavor must never fail the gate"
        );

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn preflight_warns_on_tutorial_lint_without_blocking() -> Result<(), Box<dyn std::error::Error>>
    {
        let root = temp_root("preflight-tutorial-lint")?;
        let article = root.join("Articles/drafts/demo.md");
        create_file(
            &article,
            "---\ntitle: 配置教程\ntags: [教程]\n---\n\n## 步骤 1 · 打开配置\n\n显然很简单，完成后确认配置成功。\n\n## 步骤 3 · 保存\n\n预期结果：页面顶部出现「已保存」。\n",
        )?;
        create_file(&root.join("Articles/drafts/demo.html"), "<p>正文</p>")?;
        create_file(&root.join("Articles/drafts/demo.draft.json"), "{}")?;

        let report = preflight_article(&root, &article)?;
        let lint = report
            .checks
            .iter()
            .find(|check| check.id == "tutorial_lint")
            .expect("tutorial_lint check must exist");
        assert_eq!(lint.status, "warn", "{}", lint.message);
        for kind in [
            "deterrent",
            "vague-verification",
            "step-numbering",
            "missing-troubleshooting",
        ] {
            assert!(
                lint.message.contains(kind),
                "{kind} missing: {}",
                lint.message
            );
        }
        assert!(
            !report
                .checks
                .iter()
                .any(|c| c.id == "tutorial_lint" && c.status == "fail"),
            "tutorial_lint must never fail the gate"
        );

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn preflight_skips_tutorial_lint_for_plain_essays() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("preflight-tutorial-skip")?;
        let article = root.join("Articles/drafts/demo.md");
        create_file(
            &article,
            "---\ntitle: 周末随笔\ndigest: 摘要\n---\n\n显然天气很好，如下图的花。\n",
        )?;
        create_file(&root.join("Articles/drafts/demo.html"), "<p>正文</p>")?;
        create_file(&root.join("Articles/drafts/demo.draft.json"), "{}")?;

        let report = preflight_article(&root, &article)?;
        let lint = report
            .checks
            .iter()
            .find(|check| check.id == "tutorial_lint")
            .expect("tutorial_lint check must exist");
        assert_eq!(lint.status, "skip", "{}", lint.message);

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

    /// 记录-回放对账：把 `extract_local_image_refs` 的完整输出逐字录成表，重构前后必须一致。
    /// 覆盖：markdown 图与 Obsidian wiki 嵌入、别名/锚点切分、外链与 data URI 跳过、
    /// markdown URL 含空白被跳过而 wiki 路径允许空白、空 URL/空路径/未闭合括号跳过、
    /// 非图片链接不抓、重复 `!!` 前缀、相对与绝对路径解析、出现顺序与扫描位置推进。
    #[test]
    fn extract_local_image_refs_matches_the_recorded_golden_table() {
        use std::path::{Path, PathBuf};
        fn p(s: &str) -> PathBuf {
            Path::new("docs").join(s)
        }
        let md_dir = Path::new("docs");
        let cases: Vec<(&str, Vec<PathBuf>)> = vec![
            ("", vec![]),
            ("![alt](./a.png)", vec![p("./a.png")]),
            ("![[b.png]]", vec![p("b.png")]),
            ("![[c.png|alias#heading]]", vec![p("c.png")]),
            ("![[d.png#sec|alias]]", vec![p("d.png")]),
            ("![[ my image.png ]]", vec![p("my image.png")]),
            ("![a](my image.png) ![b]( ok.png )", vec![p("ok.png")]),
            ("![]( ) ![](./d.png) ![[]] ![[|alias]]", vec![p("./d.png")]),
            (
                "![a](https://x/a.png) ![b](HTTP://x/b.png) ![c](data:image/png;base64,xx) ![[https://x/c.png]] ![[mailto:a@b]]",
                vec![],
            ),
            (
                "![[unclosed ![a](./x.png) ![b](no-close",
                vec![p("./x.png")],
            ),
            ("!![a](x.png)", vec![p("x.png")]),
            ("[a](b.png)", vec![]),
            (
                "![a](./a.png#frag) ![b](./sub/c.png)",
                vec![p("./a.png#frag"), p("./sub/c.png")],
            ),
            (
                "x ![1](a.png) y ![[b.png]] z ![2](./sub/c.png)",
                vec![p("a.png"), p("b.png"), p("./sub/c.png")],
            ),
            ("![]()", vec![]),
            ("![a](x.png))", vec![p("x.png")]),
            ("![[a.png]", vec![]),
        ];
        for (input, expected) in cases {
            let got = super::extract_local_image_refs(input, md_dir);
            assert_eq!(got, expected, "输入 `{input:?}` 的输出与录制表不一致");
        }

        let abs = std::env::temp_dir().join("moonpub-preflight-abs.png");
        let md = format!("![a]({})", abs.display());
        assert_eq!(super::extract_local_image_refs(&md, md_dir), vec![abs]);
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

    #[test]
    fn preflight_without_links_stays_offline() -> Result<(), Box<dyn std::error::Error>> {
        // help.rs 对外承诺了「Without --links it stays offline: no outbound request」。
        // 承诺要有会红的测试守着：不加 --links 时既不能出现 links 检查，也不能发出
        // 任何请求（夹具真的在听）。
        let root = temp_root("preflight-links-off")?;
        let article = root.join("Articles/drafts/demo.md");
        create_file(&article, "# demo")?;
        let mut fixture = HttpFixture::start(|_method, _path| HttpReply::code(200))?;
        create_file(
            &root.join("Articles/drafts/demo.html"),
            &format!(
                r#"<section style="margin:0;"><p><a href="{}/doc">doc</a></p></section>"#,
                fixture.base()
            ),
        )?;
        create_file(&root.join("Articles/drafts/demo.draft.json"), "{}")?;

        let report = preflight_article_with(&root, &article, &PreflightOptions::default())?;

        assert!(
            !report.checks.iter().any(|check| check.id == "links"),
            "默认路径不该出现 links 检查：{:?}",
            report
                .checks
                .iter()
                .map(|check| &check.id)
                .collect::<Vec<_>>()
        );
        assert!(
            fixture.hits().is_empty(),
            "默认路径一次出站请求都不该发：{:?}",
            fixture.hits()
        );

        fixture.shutdown();
        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn preflight_links_check_needs_the_flag_and_never_blocks()
    -> Result<(), Box<dyn std::error::Error>> {
        // 开了开关才会多出这一格；回环被生产默认排除，所以即便文章里有本地链接，
        // 结论也只能是 pass（没探过就没结论）而且 passed 不被翻转。
        let root = temp_root("preflight-links-on")?;
        let article = root.join("Articles/drafts/demo.md");
        create_file(&article, "# demo")?;
        let mut fixture = HttpFixture::start(|_method, _path| HttpReply::code(200))?;
        create_file(
            &root.join("Articles/drafts/demo.html"),
            &format!(
                r#"<section style="margin:0;"><p><a href="{}/doc">doc</a></p></section>"#,
                fixture.base()
            ),
        )?;
        create_file(&root.join("Articles/drafts/demo.draft.json"), "{}")?;

        let report =
            preflight_article_with(&root, &article, &PreflightOptions { check_links: true })?;

        let check = report
            .checks
            .iter()
            .find(|check| check.id == "links")
            .expect("--links 必须多出 links 这一格");
        assert_eq!(check.status, "pass", "{check:?}");
        assert!(
            check.message.contains("1 excluded"),
            "回环要被算成排除而不是隐没：{check:?}"
        );
        assert!(
            check.message.starts_with("0 link(s) probed, 1 excluded"),
            "一条都没探就不能自称 probed：{check:?}"
        );
        assert!(
            report.passed,
            "外链探测不能翻转 passed：{:?}",
            report.checks
        );
        assert!(
            fixture.hits().is_empty(),
            "生产默认排除回环，不该真的去拨本机端口：{:?}",
            fixture.hits()
        );

        fixture.shutdown();
        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn link_checks_warn_but_never_fail_the_gate() -> Result<(), Box<dyn std::error::Error>> {
        // 真发请求的三种失败形状：明确 404、连上不回包、端口没人听。它们都只能
        // warn——passed 的算法是「没有任何 fail」，一次误报就能拦掉发布的话，用户
        // 很快会开始忽略整个 preflight。
        let root = temp_root("preflight-links-warn")?;
        let article = root.join("Articles/drafts/demo.md");
        create_file(&article, "# demo")?;
        let mut fixture = HttpFixture::start(|_method, path| {
            if path.ends_with("dead") {
                HttpReply::code(404)
            } else if path.ends_with("hang") {
                HttpReply::hang()
            } else {
                HttpReply::code(200)
            }
        })?;
        // 占一个端口再立刻放开，得到「本机无人监听」。
        let refused = {
            let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
            listener.local_addr()?.port()
        };
        create_file(
            &root.join("Articles/drafts/demo.html"),
            &format!(
                concat!(
                    r#"<section style="margin:0;"><p>"#,
                    r#"<a href="{base}/dead">d</a> "#,
                    r#"<a href="{base}/hang">h</a> "#,
                    r#"<a href="http://127.0.0.1:{refused}/">r</a> "#,
                    r#"<a href="{base}/ok">o</a>"#,
                    r#"</p></section>"#,
                ),
                base = fixture.base(),
                refused = refused
            ),
        )?;

        let bundle = ArticleBundle::from_markdown(&article)?;
        let mut checks = Vec::new();
        push_link_checks(
            &mut checks,
            &bundle,
            crate::linkcheck::LinkCheckOptions {
                connect: Duration::from_millis(1500),
                read: Duration::from_millis(700),
                max_links: 10,
                workers: 4,
                // 夹具在回环上，不关掉默认排除就一条也探不到。
                exclude_loopback: false,
            },
        );

        assert_eq!(checks.len(), 1, "只该多出一格：{:?}", checks);
        let check = &checks[0];
        assert_eq!(check.id, "links");
        assert_eq!(check.status, "warn", "{check:?}");
        // 报的「probed」必须等于真发出去的请求数，不然这一行只是自称。
        assert!(
            check.message.starts_with("4 link(s) probed, 0 excluded"),
            "{check:?}"
        );
        assert_eq!(
            fixture.hits().len(),
            3,
            "只有夹具上的三条真被访问（另一条打在无人监听的端口上）：{check:?}"
        );
        assert!(check.message.contains("1 dead"), "{check:?}");
        assert!(check.message.contains("1 timeout"), "{check:?}");
        assert!(check.message.contains("1 unreachable"), "{check:?}");
        assert!(check.message.contains("1 ok"), "{check:?}");
        assert!(
            check.message.contains("/dead [dead]"),
            "要报出具体哪条链接：{check:?}"
        );
        // 没被上限挡过就不能在报告里出现「还有没探的」——`report.capped > 0` 改成
        // `>= 0` 只会多出这一句垃圾，上面的 starts_with 拓不到它。
        assert!(
            !check.message.contains("more"),
            "capped 为 0 时不该出现余量句：{check:?}"
        );
        // 与 passed 算法对齐：这一格永不进入 fail 集合。
        assert!(checks.iter().all(|check| check.status != "fail"));

        fixture.shutdown();
        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn cap_notice_names_the_unprobed_remainder() -> Result<(), Box<dyn std::error::Error>> {
        // 四条链接只许探两条：另两条必须被点名「没探」，而不是悄悄消失，也不能被写成
        // unreachable（那会长得像「这链接死了」）。`capped > 0` 改成 `< 0` 就是让它永不出现。
        let root = temp_root("preflight-links-cap")?;
        let article = root.join("Articles/drafts/demo.md");
        create_file(&article, "# demo")?;
        let mut fixture = HttpFixture::start(|_method, _path| HttpReply::code(404))?;
        create_file(
            &root.join("Articles/drafts/demo.html"),
            &format!(
                concat!(
                    r#"<section style="margin:0;"><p>"#,
                    r#"<a href="{base}/d1">1</a> <a href="{base}/d2">2</a> "#,
                    r#"<a href="{base}/d3">3</a> <a href="{base}/d4">4</a>"#,
                    r#"</p></section>"#,
                ),
                base = fixture.base()
            ),
        )?;

        let bundle = ArticleBundle::from_markdown(&article)?;
        let mut checks = Vec::new();
        push_link_checks(
            &mut checks,
            &bundle,
            crate::linkcheck::LinkCheckOptions {
                connect: Duration::from_millis(1500),
                read: Duration::from_millis(700),
                max_links: 2,
                workers: 2,
                exclude_loopback: false,
            },
        );

        let check = &checks[0];
        assert!(
            check.message.contains("2 more not probed (cap 2)"),
            "被上限挡掉的条数要写明：{check:?}"
        );
        assert!(
            check.message.starts_with("2 link(s) probed, 0 excluded"),
            "上限之外的一条都没探，probed 就只能算 2：{check:?}"
        );
        assert_eq!(
            fixture.hits().len(),
            2,
            "max_links 限的是网络往返次数，不是链接条数：{:?}",
            fixture.hits()
        );

        fixture.shutdown();
        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn suspect_list_keeps_five_and_says_the_remainder() -> Result<(), Box<dyn std::error::Error>> {
        // 阈值两侧都要有断言：`problems.len() > 5` 改成 `>= 5` 只在「恰好 5 条」时露馅
        // （多出一句 `+0 more`），改成 `== 5` 只在「6 条以上」时露馅（该报余量却不报）。
        // 只测一个形状的门禁等于没有门禁。
        for count in [5usize, 7] {
            let root = temp_root(&format!("preflight-links-suspect-{count}"))?;
            let article = root.join("Articles/drafts/demo.md");
            create_file(&article, "# demo")?;
            let mut fixture = HttpFixture::start(|_method, _path| HttpReply::code(404))?;
            let anchors = (1..=count)
                .map(|i| format!(r#"<a href="{}/d{}">{}</a>"#, fixture.base(), i, i))
                .collect::<Vec<_>>()
                .join(" ");
            create_file(
                &root.join("Articles/drafts/demo.html"),
                &format!(r#"<section style="margin:0;"><p>{anchors}</p></section>"#),
            )?;

            let bundle = ArticleBundle::from_markdown(&article)?;
            let mut checks = Vec::new();
            push_link_checks(
                &mut checks,
                &bundle,
                crate::linkcheck::LinkCheckOptions {
                    connect: Duration::from_millis(1500),
                    read: Duration::from_millis(700),
                    max_links: 20,
                    workers: 4,
                    exclude_loopback: false,
                },
            );

            let check = &checks[0];
            assert_eq!(check.status, "warn", "{check:?}");
            assert_eq!(
                check.message.matches("[dead]").count(),
                5.min(count),
                "suspect 最多列 5 条，剩下的折算成余量：{check:?}"
            );
            if count > 5 {
                assert!(
                    check.message.contains(&format!("; +{} more", count - 5)),
                    "{count} 条问题要报出未列出的余量：{check:?}"
                );
            } else {
                // capped 为 0、条数不超上限，整行不该出现任何「more」。
                assert!(
                    !check.message.contains("more"),
                    "恰好 5 条时不该凭空多出余量句：{check:?}"
                );
            }

            fixture.shutdown();
            std::fs::remove_dir_all(root)?;
        }
        Ok(())
    }
}
