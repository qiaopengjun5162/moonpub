use std::path::Path;

use crate::ai_workflow::draft_from_inbox;
use crate::app::build_failed;
use crate::app_draft_follow_up::{DraftFollowUp, DraftJsonKind, finalize_draft_follow_up};
use crate::app_support::{load_config, run_feishu_intake_source};
use crate::cli::{Command, Options, PreviewOptions};
use crate::error::AppError;
use crate::intake::{intake_photos, vision_photo_paths};
use crate::intake_video::intake_video;

/// `quote`：一句话文章（可带照片/封面），全本地生成 Markdown。
pub(crate) fn run_quote_command(
    articles_dir: &Path,
    command: &Command,
) -> Result<String, AppError> {
    let Command::Quote {
        text,
        title,
        source,
        photos,
        cover,
        heading,
        subheading,
    } = command
    else {
        return Err(AppError::UnknownCommand("quote".to_owned()));
    };
    let meta = crate::quote::QuoteMeta {
        title: title.clone(),
        heading: heading.clone(),
        subheading: subheading.clone(),
        header_image: None,
    };
    let output = match photos {
        Some(dir) => crate::quote::generate_quote_with_photos_and_cover(
            articles_dir,
            text,
            source.as_deref(),
            dir,
            cover.as_deref(),
        )?,
        None => crate::quote::generate_quote_with_cover(
            articles_dir,
            text,
            source.as_deref(),
            cover.as_deref(),
            &meta,
        )?,
    };
    let shown = crate::human_path::display_path(articles_dir, &output.path);
    let mut message = format!(
        "一句话文章已生成：{}\n  标题：{}\n  出处：{}",
        shown,
        output.title,
        if output.has_source {
            "已标注"
        } else {
            "未提供（不编造）"
        }
    );
    if output.photos > 0 {
        message.push_str(&format!(
            "\n  {} 张照片，按年月分组，只记录可确认的事实",
            output.photos
        ));
    }
    if let Some(path) = &output.cover {
        message.push_str(&format!(
            "\n  封面：{}（1175×500，push 会自动当草稿缩略图）",
            crate::human_path::display_path(articles_dir, path)
        ));
    }
    if let Some(path) = &output.header_image {
        message.push_str(&format!(
            "\n  题头图：{}（480×480，排在书名上方）",
            crate::human_path::display_path(articles_dir, path)
        ));
    }
    if !output.skipped.is_empty() {
        message.push_str(&format!("\n  {} 张已跳过：", output.skipped.len()));
        for item in &output.skipped {
            message.push_str(&format!(
                "\n    - {}（{}）",
                item.path.display(),
                item.reason
            ));
        }
    }
    message.push_str(&format!(
        "\nnext: moonpub render {shown}\nnote: 引文逐字保留，发表仍需你手动确认"
    ));
    Ok(message)
}

/// `memoir`：把一文件夹照片按年月分组生成 Markdown 回忆录，仅本地，不触达微信。
pub(crate) fn run_memoir_command(
    articles_dir: &Path,
    command: &Command,
) -> Result<String, AppError> {
    let Command::Memoir { dir, name, out } = command else {
        return Err(AppError::UnknownCommand("memoir".to_owned()));
    };
    let result = crate::memoir::generate_memoir(dir, articles_dir, name, out.clone())?;
    let mut message = format!(
        "回忆录「{}」已生成：{}\n  {} 张照片，按年月分组，只记录可确认的事实",
        name,
        result.path.display(),
        result.photos
    );
    if !result.skipped.is_empty() {
        message.push_str(&format!("\n  {} 张已跳过：", result.skipped.len()));
        for item in &result.skipped {
            message.push_str(&format!(
                "\n    - {}（{}）",
                item.path.display(),
                item.reason
            ));
        }
    }
    message.push_str("\n  下一步：moonpub preview 看排版，确认后再接草稿箱");
    Ok(message)
}

/// `photo-article`：扫照片读 EXIF 分组生成 Markdown；全程不开浏览器。
pub(crate) fn run_photo_article_command(command: &Command, json: bool) -> Result<String, AppError> {
    let Command::PhotoArticle {
        srcs,
        out,
        group,
        night_cutoff,
        gps_precision,
        min_photos,
        titles_file,
        photo_notes_file,
        note,
        title,
        name_time,
        no_hour_headings,
        compact_caption,
        dry_run,
    } = command
    else {
        return Err(AppError::UnknownCommand("photo-article".to_owned()));
    };
    use crate::photo_article::{self, GroupMode, PhotoArticleOptions};
    // 这一段从头到尾不开浏览器：扫照片、读 EXIF、写 Markdown。以前失败印
    // `browser automation failed`，等于把排障方向整个指反。
    let mode = GroupMode::parse(group).map_err(|m| build_failed("photo-article", m))?;
    let opts = PhotoArticleOptions {
        srcs: srcs.clone(),
        out: out.clone(),
        group: mode,
        night_cutoff: *night_cutoff,
        gps_precision: *gps_precision,
        min_photos: *min_photos,
        titles_file: titles_file.clone(),
        photo_notes_file: photo_notes_file.clone(),
        note: note.clone(),
        title: title.clone(),
        name_time: *name_time,
        hour_headings: !*no_hour_headings,
        compact_caption: *compact_caption,
        dry_run: *dry_run,
    };
    let summary = photo_article::build(&opts).map_err(|m| build_failed("photo-article", m))?;
    if json {
        Ok(
            serde_json::to_string_pretty(&summary).map_err(|e| AppError::Io {
                path: out.clone(),
                source: std::io::Error::other(e),
            })?,
        )
    } else {
        let total: usize = summary.values().sum();
        let mut text = format!(
            "分组模式={}  共 {} 组（{} 张）：\n",
            group,
            summary.len(),
            total
        );
        for (key, count) in &summary {
            text.push_str(&format!("  {key}: {count} 张\n"));
        }
        text.push_str(&format!("输出根目录：{}\n", out.display()));
        if !*dry_run {
            text.push_str(
                "下一步：moonpub render <组目录>/index.md && moonpub preview <组目录>/index.md\n",
            );
        }
        Ok(text)
    }
}

/// `xhs-package`：把照片文章归档打成小红书合规包，本地不登录不发布。
pub(crate) fn run_xhs_package_command(command: &Command, json: bool) -> Result<String, AppError> {
    let Command::XhsPackage {
        src,
        out,
        article,
        titles,
        title_base,
        copy_file,
        tags,
        fit,
        max_images,
        bg,
        cards,
        allow_terms,
        ai_generated,
        inducement_confirmed,
    } = command
    else {
        return Err(AppError::UnknownCommand("xhs-package".to_owned()));
    };
    let opts = crate::xhs_package::XhsPackageOptions {
        src: src.clone(),
        out: out.clone(),
        article: article.clone(),
        titles: titles.clone(),
        title_base: title_base.clone(),
        copy_file: copy_file.clone(),
        tags: tags.clone(),
        fit: fit.clone(),
        max_images: *max_images,
        bg: bg.clone(),
        cards: cards.clone(),
        allow_terms: allow_terms.clone(),
        ai_generated: *ai_generated,
        inducement_confirmed: *inducement_confirmed,
    };
    let compliance =
        crate::xhs_package::build_package(&opts).map_err(|m| build_failed("xhs-package", m))?;
    if json {
        Ok(
            serde_json::to_string_pretty(&compliance).map_err(|e| AppError::Io {
                path: out.clone(),
                source: std::io::Error::other(e),
            })?,
        )
    } else {
        // 卡片包里的图是排版页，说「张」和「逐张看图」会把人往照片流程上带。
        let (unit, review_word) = if compliance["source_kind"] == "cards" {
            ("页卡片", "逐页")
        } else {
            ("张", "逐张")
        };
        // 红的时候必须把「拦住的是什么、下一步改什么」一并打出，
        // 只给一个 false 等于让用户自己开 checks.json 反推。
        let why = match compliance["failure_hint"].as_str() {
            Some(hint) if !hint.is_empty() => format!("\n原因：{hint}"),
            _ => String::new(),
        };
        let waived = compliance["allowed_terms"]
            .as_array()
            .filter(|a| !a.is_empty())
            .map(|a| {
                let words: Vec<&str> = a.iter().filter_map(serde_json::Value::as_str).collect();
                format!(
                    "\n已豁免禁词：{}（发布前请确认无站外导流含义）",
                    words.join("/")
                )
            })
            .unwrap_or_default();
        Ok(format!(
            "合规包已生成：{}\n共 {} {unit}，拆成 {} 篇；整体通过：{}{why}{waived}\n\n本包不会自动发布。请在小红书 App 内人工上传、{review_word}确认后再发。",
            out.display(),
            compliance["source_image_count"],
            compliance["note_count"],
            compliance["overall_passed"],
        ))
    }
}

/// `channels-package`：视频号离线合规包，只出待上传目录，不登录不上传不发布。
pub(crate) fn run_channels_package_command(
    command: &Command,
    json: bool,
) -> Result<String, AppError> {
    let Command::ChannelsPackage {
        video,
        out,
        copy_file,
        allow_terms,
        ai_generated,
    } = command
    else {
        return Err(AppError::UnknownCommand("channels-package".to_owned()));
    };
    let opts = crate::channels_package::ChannelsPackageOptions {
        video: video.clone(),
        out: out.clone(),
        copy_file: copy_file.clone(),
        allow_terms: allow_terms.clone(),
        ai_generated: *ai_generated,
    };
    let compliance = crate::channels_package::build_package(&opts)
        .map_err(|m| build_failed("channels-package", m))?;
    if json {
        Ok(
            serde_json::to_string_pretty(&compliance).map_err(|e| AppError::Io {
                path: out.clone(),
                source: std::io::Error::other(e),
            })?,
        )
    } else {
        Ok(crate::channels_package::render_text(&compliance, out))
    }
}

/// `channels-image-post`：视频号图文动态离线合规包，复用 cards 卡片，只出不上传不发布。
pub(crate) fn run_channels_image_post_command(
    command: &Command,
    json: bool,
) -> Result<String, AppError> {
    let Command::ChannelsImagePost {
        images_dir,
        out,
        copy_file,
        title_file,
        allow_terms,
        ai_generated,
    } = command
    else {
        return Err(AppError::UnknownCommand("channels-image-post".to_owned()));
    };
    let opts = crate::channels_image_post::ChannelsImagePostOptions {
        images_dir: images_dir.clone(),
        out: out.clone(),
        copy_file: copy_file.clone(),
        title_file: title_file.clone(),
        allow_terms: allow_terms.clone(),
        ai_generated: *ai_generated,
    };
    let compliance = crate::channels_image_post::build_package(&opts)
        .map_err(|m| build_failed("channels-image-post", m))?;
    if json {
        Ok(
            serde_json::to_string_pretty(&compliance).map_err(|e| AppError::Io {
                path: out.clone(),
                source: std::io::Error::other(e),
            })?,
        )
    } else {
        Ok(crate::channels_image_post::render_text(&compliance, out))
    }
}

/// `kuaishou-package`：快手合规包打包，纯本地，只出素材+文案+终审清单。
pub(crate) fn run_kuaishou_package_command(
    command: &Command,
    json: bool,
) -> Result<String, AppError> {
    let Command::KuaishouPackage {
        src,
        out,
        title,
        caption_file,
        tags,
        max_images,
        ai_generated,
    } = command
    else {
        return Err(AppError::UnknownCommand("kuaishou-package".to_owned()));
    };
    let opts = crate::kuaishou_package::KuaishouPackageOptions {
        src: src.clone(),
        out: out.clone(),
        title: title.clone(),
        caption_file: caption_file.clone(),
        tags: tags.clone(),
        max_images: *max_images,
        ai_generated: *ai_generated,
    };
    let compliance = crate::kuaishou_package::build_package(&opts)
        .map_err(|m| build_failed("kuaishou-package", m))?;
    if json {
        serde_json::to_string_pretty(&compliance).map_err(|e| AppError::Io {
            path: out.clone(),
            source: std::io::Error::other(e),
        })
    } else {
        Ok(format!(
            "快手合规包已生成：{}\n素材 {} 件（图 {} / 视频 {}）；整体通过：{}\n\n本包不登录、不上传、不发布。请在快手 App 内人工上传，逐项终审后由你自己点发布。",
            out.display(),
            compliance["asset_count"],
            compliance["image_count"],
            compliance["video_count"],
            compliance["overall_passed"],
        ))
    }
}

/// `intake-feishu`：摄入飞书素材到 Inbox，可选落草稿并续跑预览/推送。
pub(crate) fn run_intake_feishu_command(options: &Options) -> Result<String, AppError> {
    let Command::IntakeFeishu {
        source,
        draft,
        preview,
        auto_push,
    } = &options.command
    else {
        return Err(AppError::UnknownCommand("intake-feishu".to_owned()));
    };
    let output = run_feishu_intake_source(&options.articles, source)?;
    if !draft {
        Ok(output.message)
    } else {
        let cfg = load_config(options)?;
        let draft_output = draft_from_inbox(&options.articles, &cfg, &output.path)?;
        finalize_draft_follow_up(
            &options.articles,
            &cfg,
            DraftFollowUp {
                preview: *preview,
                auto_push: *auto_push,
                json: options.json,
                leading_message: Some(output.message.as_str()),
                json_kind: DraftJsonKind::Intake {
                    command_name: "intake-feishu",
                    inbox_path: &output.path,
                },
                draft_output: &draft_output,
            },
        )
    }
}

/// `intake-photos`：摄入照片素材到 Inbox，可选视觉分析、落草稿并续跑预览/推送。
pub(crate) fn run_intake_photos_command(options: &Options) -> Result<String, AppError> {
    let Command::IntakePhotos {
        inputs,
        analyze_images,
        draft,
        preview,
        auto_push,
    } = &options.command
    else {
        return Err(AppError::UnknownCommand("intake-photos".to_owned()));
    };
    let mut output = intake_photos(&options.articles, inputs)?;
    if *analyze_images {
        let cfg = load_config(options)?;
        let images = vision_photo_paths(inputs)?;
        crate::ai_workflow::add_photo_vision_to_inbox(&cfg, &output.path, &images)?;
        output
            .message
            .push_str("\n  visual analysis: added to Inbox");
    }
    if !draft {
        Ok(output.message)
    } else {
        let cfg = load_config(options)?;
        let draft_output = draft_from_inbox(&options.articles, &cfg, &output.path)?;
        finalize_draft_follow_up(
            &options.articles,
            &cfg,
            DraftFollowUp {
                preview: *preview,
                auto_push: *auto_push,
                json: options.json,
                leading_message: Some(output.message.as_str()),
                json_kind: DraftJsonKind::Intake {
                    command_name: "intake-photos",
                    inbox_path: &output.path,
                },
                draft_output: &draft_output,
            },
        )
    }
}

/// `intake-video`：摄入视频素材到 Inbox，可选落草稿并续跑预览/推送。
pub(crate) fn run_intake_video_command(options: &Options) -> Result<String, AppError> {
    let Command::IntakeVideo { url, vault, draft } = &options.command else {
        return Err(AppError::UnknownCommand("intake-video".to_owned()));
    };
    let output = intake_video(&options.articles, url, vault.as_deref())?;
    if !*draft {
        Ok(output.message)
    } else {
        let cfg = load_config(options)?;
        let draft_output = draft_from_inbox(&options.articles, &cfg, &output.path)?;
        finalize_draft_follow_up(
            &options.articles,
            &cfg,
            DraftFollowUp {
                preview: PreviewOptions::default(),
                auto_push: false,
                json: options.json,
                leading_message: Some(output.message.as_str()),
                json_kind: DraftJsonKind::Intake {
                    command_name: "intake-video",
                    inbox_path: &output.path,
                },
                draft_output: &draft_output,
            },
        )
    }
}
