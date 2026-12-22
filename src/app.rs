use std::path::Path;

use crate::ai_workflow::{draft_from_inbox, expand_article, polish_article, write_article};
use crate::app_article_commands::{
    CoverCommand, CoverGalleryCommand, CoverSafeZoneCommand, RenderCommand, run_cards_command,
    run_cover_command, run_cover_gallery_command, run_cover_safe_zone_command,
    run_humanize_command, run_preview_command, run_render_command,
};
use crate::app_draft_follow_up::{DraftFollowUp, DraftJsonKind, finalize_draft_follow_up};
use crate::app_publish_commands::{
    PublishAutomationFn, PushCommand, run_publish_automation, run_publish_command,
    run_step_test_command, run_wechat_draft_command,
};
use crate::app_support::{
    load_config, run_feishu_intake_source, run_mcp_config_command, run_wechat_health,
    wechat_channel_resolutions, whitelist_view_from_config,
};
use crate::app_syndicate::{
    run_bili_command, run_channels_publish_execute_command, run_douyin_article_command,
    run_douyin_publish_command, run_kuaishou_publish_command, run_mark_published, run_publish_all,
    run_publish_status, run_twitter_publish_command, run_xhs_analyze_command,
    run_xhs_keywords_command, run_xhs_longform_command, run_xhs_publish_command,
    run_xhs_skill_upload_command, run_youtube_command, ship_wechat_article, ship_wechat_article_ai,
};
use crate::article::{article_slug, resolve_article_path};
use crate::cdp::BrowserFlags;
use crate::cli::{Command, Options, PreviewOptions};
use crate::config::Config;
use crate::draft::new_article;
use crate::error::AppError;
use crate::evidence::{EvidenceReport, evidence_status};
use crate::export::export_article;
use crate::feedback::run_feedback;
use crate::init::init_config;
use crate::intake::{intake_photos, vision_photo_paths};
use crate::intake_video::intake_video;
use crate::layout_audit::{audit_html_file, layout_audit_text};
use crate::package_all::run_package_all;
use crate::preflight::{PreflightOptions, PreflightReport, preflight_article_with};
use crate::protocol::{
    DoctorReport, check_json, doctor_json, doctor_text, evidence_status_json, evidence_status_text,
    layout_audit_json, layout_recipes_json, layout_recipes_text, preflight_json, preflight_text,
    release_check_json, release_check_text, status_json, to_json_string, wechat_checklist_json,
    wechat_checklist_text, workflow_registry_json, workflow_registry_text, workspace_json,
    workspace_text,
};
use crate::push::{delete_draft, list_drafts, update_draft};
use crate::radar::run_radar;
use crate::release_check::{ReleaseCheckReport, release_check};
use crate::status::{add_status, check_article, check_article_bundle, status, status_report};
use crate::wechat_image::{ImagePostRequest, run_image_post};
use crate::wiki::run_wiki;

/// `wiki` 子命令：仓库根取当前工作目录，导入与查询都在那里解析。
fn run_wiki_in_cwd(command: &crate::wiki::WikiCommand) -> Result<String, AppError> {
    let repo_root = std::env::current_dir().map_err(|source| AppError::Io {
        path: std::path::PathBuf::from("."),
        source,
    })?;
    run_wiki(command, &repo_root)
}

/// `ship --ai`：读配置后走 AI 改写发布，与 `ship` 共用同一配置加载路径。
fn run_ship_ai_command(
    options: &Options,
    article: &std::path::Path,
    style: Option<&str>,
) -> Result<String, AppError> {
    let cfg = load_config(options)?;
    ship_wechat_article_ai(
        &options.articles,
        options.config.as_deref(),
        &cfg,
        article,
        style,
    )
}

/// `douyin-package`：构造包选项并离线生成，返回 JSON 或人类可读摘要。
fn run_douyin_package_command(command: &Command, json: bool) -> Result<String, AppError> {
    let Command::DouyinPackage {
        src,
        out,
        title,
        caption_file,
        tags,
        music,
        max_images,
        ai_generated,
    } = command
    else {
        return Err(AppError::UnknownCommand("douyin-package".to_owned()));
    };
    let opts = crate::douyin_package::DouyinPackageOptions {
        src: src.clone(),
        out: out.clone(),
        title: title.clone(),
        caption_file: caption_file.clone(),
        tags: tags.clone(),
        music: music.clone(),
        max_images: *max_images,
        ai_generated: *ai_generated,
    };
    let compliance = crate::douyin_package::build_package(&opts)
        .map_err(|m| build_failed("douyin-package", m))?;
    if json {
        serde_json::to_string_pretty(&compliance).map_err(|e| AppError::Io {
            path: out.clone(),
            source: std::io::Error::other(e),
        })
    } else {
        Ok(format!(
            "抖音图文合规包已生成：{}\n素材 {} 件（图 {} / 视频 {}）；整体通过：{}\n\n本包不登录、不上传、不发布。请在 creator.douyin.com 人工上传，逐项终审后由你自己点发布。",
            out.display(),
            compliance["asset_count"],
            compliance["image_count"],
            compliance["video_count"],
            compliance["overall_passed"],
        ))
    }
}

/// `channels-image-post`：构造包选项并离线生成，返回 JSON 或人类可读摘要。
fn run_channels_image_post_command(command: &Command, json: bool) -> Result<String, AppError> {
    let Command::ChannelsImagePost {
        images_dir,
        out,
        copy_file,
        title_file,
        allow_terms,
        music,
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
        music: music.clone(),
    };
    let compliance = crate::channels_image_post::build_package(&opts)
        .map_err(|m| build_failed("channels-image-post", m))?;
    if json {
        serde_json::to_string_pretty(&compliance).map_err(|e| AppError::Io {
            path: out.clone(),
            source: std::io::Error::other(e),
        })
    } else {
        Ok(crate::channels_image_post::render_text(&compliance, out))
    }
}

/// `test-yulan`：按 appmsgid / 标题 / 贴图模式分发公众号预览发送。
fn run_test_yulan_command(command: &Command, options: &Options) -> Result<String, AppError> {
    let Command::TestYulan {
        headed,
        temporary_profile,
        account,
        title,
        to_wxname,
        tupian,
        collection,
        output,
        appmsgid,
    } = command
    else {
        return Err(AppError::UnknownCommand("test-yulan".to_owned()));
    };
    let browser = BrowserFlags::new(*temporary_profile, account.as_deref());
    let result = if *tupian {
        let cfg = load_config(options)?;
        let resolved = crate::publish::resolve_newspic_collection(
            collection.as_deref(),
            cfg.wechat_newspic_collection.as_deref(),
        );
        // 贴图预览走后台贴图编辑器扫码，发微信号的 type=10 接口对贴图无效。
        // 微信编辑器在 headless 下不弹二维码，必须 headed（实测）。
        crate::publish::test_yulan_tupian(
            true,
            browser,
            &options.articles,
            title.as_deref(),
            output.as_deref(),
            Some(&resolved),
        )
    } else if let Some(appmsgid) = appmsgid {
        crate::publish::test_yulan_for_appmsgid(
            &options.articles,
            *headed,
            browser,
            appmsgid,
            to_wxname.as_deref(),
        )
    } else if let Some(title) = title {
        crate::publish::test_yulan_for_title(
            &options.articles,
            *headed,
            browser,
            Some(title),
            to_wxname.as_deref(),
        )
    } else {
        crate::publish::test_yulan_for_title(
            &options.articles,
            *headed,
            browser,
            None,
            to_wxname.as_deref(),
        )
        .map_err(|error| error.to_string())
    };
    result.map_err(|message| AppError::PushFailed {
        message,
        ip_hint: None,
    })
}

/// `publish-tupian`：解析合集名后走贴图校验/发表流程（默认无头，`--headed` 才开窗口）。
fn run_publish_tupian_command(command: &Command, options: &Options) -> Result<String, AppError> {
    let Command::PublishTupian {
        headed,
        title,
        temporary_profile,
        account,
        collection,
        force,
    } = command
    else {
        return Err(AppError::UnknownCommand("publish-tupian".to_owned()));
    };
    let cfg = load_config(options)?;
    let resolved = crate::publish::resolve_newspic_collection(
        collection.as_deref(),
        cfg.wechat_newspic_collection.as_deref(),
    );
    crate::publish::publish_tupian(
        *headed,
        BrowserFlags::new(*temporary_profile, account.as_deref()),
        &options.articles,
        title.as_deref(),
        Some(&resolved),
        *force,
    )
    .map_err(|message| AppError::PushFailed {
        message,
        ip_hint: None,
    })
}

/// `configure`：先按 `--collection` > `[wechat] collection` 解析图文合集名，再跑后台设置流水线。
fn run_configure_command(command: &Command, options: &Options) -> Result<String, AppError> {
    let Command::Configure {
        steps,
        headed,
        temporary_profile,
        account,
        evidence_dir,
        title,
        collection,
    } = command
    else {
        return Err(AppError::UnknownCommand("configure".to_owned()));
    };
    let cfg = load_config(options)?;
    let resolved = crate::publish::resolve_article_collection(
        collection.as_deref(),
        cfg.wechat_collection.as_deref(),
    );
    crate::publish::auto_configure(
        &options.articles,
        "",
        steps,
        *headed,
        BrowserFlags::new(*temporary_profile, account.as_deref()),
        crate::publish::ConfigureNames {
            template: cfg.template_name.as_deref(),
            collection: resolved.as_deref(),
            profile_name: cfg.wechat_profile_name.as_deref(),
        },
        evidence_dir.as_deref(),
        title.as_deref(),
    )
    .map(|report| report.summary())
    .map_err(|e| AppError::PushFailed {
        message: e,
        ip_hint: None,
    })
}

fn push_failed(message: String) -> AppError {
    AppError::PushFailed {
        message,
        ip_hint: None,
    }
}

/// `login`：按 `--account` / `--new-account` / `--temporary-profile` 打开对应登录态浏览器。
fn run_login_command(command: &Command) -> Result<String, AppError> {
    let Command::Login {
        temporary_profile,
        account,
        new_account,
    } = command
    else {
        return Err(AppError::UnknownCommand("login".to_owned()));
    };
    if *new_account {
        if *temporary_profile || account.is_some() {
            return Err(push_failed(
                "--new-account 不能与 --account 或 --temporary-profile 同时使用".to_owned(),
            ));
        }
        return crate::publish::login_new_account().map_err(push_failed);
    }
    crate::publish::login(BrowserFlags::new(*temporary_profile, account.as_deref()))
        .map_err(push_failed)
}

/// `wechat-health`：只读检查指定账号登录态是否可复用。
fn run_wechat_health_command(command: &Command, options: &Options) -> Result<String, AppError> {
    let Command::WechatHealth {
        headed,
        temporary_profile,
        account,
    } = command
    else {
        return Err(AppError::UnknownCommand("wechat-health".to_owned()));
    };
    run_wechat_health(
        options,
        *headed,
        BrowserFlags::new(*temporary_profile, account.as_deref()),
    )
}

/// `step-test`：透传 `--account` 登录态。
fn dispatch_step_test_command(articles_dir: &Path, command: &Command) -> Result<String, AppError> {
    let Command::StepTest {
        headed,
        temporary_profile,
        account,
    } = command
    else {
        return Err(AppError::UnknownCommand("step-test".to_owned()));
    };
    run_step_test_command(
        articles_dir,
        *headed,
        BrowserFlags::new(*temporary_profile, account.as_deref()),
    )
}

/// `test-zanshang` / `test-chuangzuo`：共享 action 类型，透传 `--account` 登录态。
fn run_publish_automation_command(
    command: &Command,
    action: PublishAutomationFn,
) -> Result<String, AppError> {
    let (Command::TestZanshang {
        headed,
        temporary_profile,
        account,
    }
    | Command::TestChuangzuo {
        headed,
        temporary_profile,
        account,
    }) = command
    else {
        return Err(AppError::UnknownCommand("browser automation".to_owned()));
    };
    run_publish_automation(
        *headed,
        BrowserFlags::new(*temporary_profile, account.as_deref()),
        action,
    )
}

/// `inspect-tupian`：只读检查指定账号下的贴图草稿与预览回执。
fn run_inspect_tupian_command(command: &Command, options: &Options) -> Result<String, AppError> {
    let Command::InspectTupian {
        headed,
        title,
        temporary_profile,
        account,
    } = command
    else {
        return Err(AppError::UnknownCommand("inspect-tupian".to_owned()));
    };
    crate::publish::inspect_tupian(
        *headed,
        BrowserFlags::new(*temporary_profile, account.as_deref()),
        &options.articles,
        title.as_deref(),
    )
    .map_err(push_failed)
}

pub fn run(options: &Options) -> Result<String, AppError> {
    let raw = match &options.command {
        Command::Init { path, yes } => init_config(path, *yes),
        Command::Workspace => {
            let stages = status_report(&options.articles)?;
            if options.json {
                Ok(workspace_json(&stages))
            } else {
                Ok(workspace_text(&stages))
            }
        }
        Command::Doctor => {
            let report = doctor_report(options)?;
            if options.json {
                Ok(doctor_json(&report))
            } else {
                Ok(doctor_text(&report))
            }
        }
        Command::WorkflowRegistry => {
            if options.json {
                Ok(workflow_registry_json())
            } else {
                Ok(workflow_registry_text())
            }
        }
        Command::EvidenceStatus { strict } => {
            let report = evidence_status()?;
            if *strict {
                ensure_release_evidence_complete(&report)?;
            }
            if options.json {
                Ok(evidence_status_json(&report))
            } else {
                Ok(evidence_status_text(&report))
            }
        }
        Command::ReleaseCheck { strict } => {
            let report = release_check()?;
            if *strict {
                ensure_release_gate_complete(&report)?;
            }
            if options.json {
                Ok(release_check_json(&report))
            } else {
                Ok(release_check_text(&report))
            }
        }
        Command::WechatChecklist => {
            if options.json {
                Ok(wechat_checklist_json())
            } else {
                Ok(wechat_checklist_text())
            }
        }
        Command::LayoutRecipes => {
            if options.json {
                Ok(layout_recipes_json())
            } else {
                Ok(layout_recipes_text())
            }
        }
        Command::LayoutAudit { html } => {
            let report = audit_html_file(&resolve_article_path(&options.articles, html))?;
            if options.json {
                Ok(layout_audit_json(&report))
            } else {
                Ok(layout_audit_text(&report))
            }
        }
        Command::Status => {
            if options.json {
                let stages = status_report(&options.articles)?;
                Ok(status_json(&stages))
            } else {
                status(&options.articles)
            }
        }
        Command::Check { article } => {
            if options.json {
                let bundle = check_article_bundle(&options.articles, article)?;
                let cfg = load_config(options)?;
                Ok(check_json(
                    &options.articles,
                    &bundle,
                    cfg.wechat_theme.as_deref(),
                )?)
            } else {
                check_article(&options.articles, article)
            }
        }
        Command::Preflight {
            article,
            strict,
            links,
        } => {
            let report = preflight_article_with(
                &options.articles,
                article,
                &PreflightOptions {
                    check_links: *links,
                },
            )?;
            if *strict {
                ensure_preflight_passed(&report)?;
            }
            if options.json {
                Ok(preflight_json(&options.articles, &report))
            } else {
                Ok(preflight_text(&options.articles, &report))
            }
        }
        Command::Health { dir, strict } => {
            let root = dir.clone().unwrap_or_else(|| options.articles.clone());
            let report = crate::health::run_health(&root, &options.articles)?;
            // `--strict` 只为硬伤变红。草稿箱里有待发稿子是正常状态
            // （作者可能故意攒一批再发），把它当失败会让定时任务天天误报。
            if *strict {
                let failed = report.failed_details();
                if !failed.is_empty() {
                    return Err(AppError::PreflightGateFailed {
                        failed_checks: failed,
                        next_command: "moonpub health --json".to_owned(),
                    });
                }
            }
            Ok(if options.json {
                crate::health::report_json(&report)
            } else {
                crate::health::report_text(&report)
            })
        }
        Command::Render {
            article,
            author,
            thumb_media_id,
            humanize: do_humanize,
        } => {
            let cfg = load_config(options)?;
            run_render_command(
                &options.articles,
                &cfg,
                RenderCommand {
                    article,
                    author: author.as_deref(),
                    thumb_media_id: thumb_media_id.as_deref(),
                    humanize: *do_humanize,
                },
            )
        }
        Command::Cover {
            article,
            style,
            screenshot,
            square,
        } => {
            let cfg = load_config(options)?;
            run_cover_command(
                &options.articles,
                &cfg,
                CoverCommand {
                    article,
                    style: style.as_deref(),
                    screenshot: *screenshot,
                    square: *square,
                },
            )
        }
        Command::CoverGallery {
            article,
            out,
            styles,
            cols,
        } => {
            let cfg = load_config(options)?;
            run_cover_gallery_command(
                &options.articles,
                &cfg,
                CoverGalleryCommand {
                    article,
                    out: out.as_deref(),
                    styles: styles.as_deref(),
                    cols: *cols,
                },
                options.json,
            )
        }
        Command::CoverSafeZone { article, out } => {
            let cfg = load_config(options)?;
            run_cover_safe_zone_command(
                &options.articles,
                &cfg,
                CoverSafeZoneCommand {
                    article,
                    out: out.as_deref(),
                },
                options.json,
            )
        }
        Command::Login { .. } => run_login_command(&options.command),
        Command::WechatHealth { .. } => run_wechat_health_command(&options.command, options),
        Command::ChannelsHealth {
            headed,
            temporary_profile,
        } => crate::publish::channels_health(*headed, *temporary_profile, options.json).map_err(
            |e| AppError::PushFailed {
                message: e,
                ip_hint: None,
            },
        ),
        Command::ChannelsPublishProbe {
            headed,
            temporary_profile,
        } => crate::publish::channels_publish_probe(*headed, *temporary_profile, options.json)
            .map_err(|e| AppError::PushFailed {
                message: e,
                ip_hint: None,
            }),
        Command::ChannelsPublish { package } => {
            crate::publish::channels_publish_plan_cmd(package, options.json).map_err(|e| {
                AppError::PushFailed {
                    message: e,
                    ip_hint: None,
                }
            })
        }
        Command::ChannelsPublishExecute { .. } => {
            run_channels_publish_execute_command(&options.articles, &options.command, options.json)
        }
        Command::Configure { .. } => run_configure_command(&options.command, options),
        Command::StepTest { .. } => dispatch_step_test_command(&options.articles, &options.command),
        Command::TestZanshang { .. } => {
            run_publish_automation_command(&options.command, crate::publish::test_zanshang)
        }
        Command::TestYulan { .. } => run_test_yulan_command(&options.command, options),
        Command::PublishTupian { .. } => run_publish_tupian_command(&options.command, options),
        Command::InspectTupian { .. } => run_inspect_tupian_command(&options.command, options),
        Command::TestChuangzuo { .. } => {
            run_publish_automation_command(&options.command, crate::publish::test_chuangzuo)
        }
        Command::ListDrafts => {
            let cfg = load_config(options)?;
            list_drafts(&cfg)
        }
        Command::DeleteDraft { media_id } => {
            let cfg = load_config(options)?;
            delete_draft(media_id, &cfg)
        }
        Command::Humanize { article } => run_humanize_command(&options.articles, article),
        Command::Cards { article, png } => {
            let cfg = load_config(options)?;
            run_cards_command(&options.articles, &cfg, article, *png, options.json)
        }
        Command::Fetch { url } => match crate::fetch::fetch_article(url) {
            Ok(article) => Ok(format!(
                "title:  {}\nauthor: {}\n\n{}",
                article.title, article.author, article.body
            )),
            Err(e) => Ok(format!("fetch failed: {e}")),
        },
        Command::IntakeFeishu {
            source,
            draft,
            preview,
            auto_push,
        } => {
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
        Command::IntakePhotos {
            inputs,
            analyze_images,
            draft,
            preview,
            auto_push,
        } => {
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
        Command::IntakeVideo { url, vault, draft } => {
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
        Command::Memoir { dir, name, out } => {
            let result = crate::memoir::generate_memoir(dir, &options.articles, name, out.clone())?;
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
        Command::Push {
            article,
            auto_render,
            temporary_profile,
        } => {
            let cfg = load_config(options)?;
            run_wechat_draft_command(
                &options.articles,
                &cfg,
                PushCommand {
                    article,
                    auto_render: *auto_render,
                    temporary_profile: *temporary_profile,
                    json: options.json,
                },
            )
        }
        Command::Publish {
            article,
            target,
            auto_render,
            temporary_profile,
        } => {
            let cfg = load_config(options)?;
            run_publish_command(
                &options.articles,
                &cfg,
                target,
                PushCommand {
                    article,
                    auto_render: *auto_render,
                    temporary_profile: *temporary_profile,
                    json: false,
                },
            )
        }
        Command::WechatImage {
            images,
            title,
            text,
            to,
            publish,
        } => {
            let cfg = load_config(options)?;
            let outcome = run_image_post(
                &cfg,
                ImagePostRequest {
                    images,
                    title,
                    text,
                    to: to.as_deref(),
                    publish: *publish,
                },
            )?;
            if options.json {
                Ok(outcome.json_report())
            } else {
                Ok(outcome.text_report())
            }
        }
        Command::UpdateDraft { article, media_id } => {
            let cfg = load_config(options)?;
            update_draft(&options.articles, article, media_id.as_deref(), &cfg)
        }
        Command::MarkReady { article } => {
            let slug = article_slug(article)?;
            add_status(&options.articles, &slug, "ready", "confirmed")
        }
        Command::Ship { article, style } => ship_wechat_article(
            &options.articles,
            options.config.as_deref(),
            article,
            style.as_deref(),
        ),
        Command::MarkPublished {
            article,
            platform,
            url,
        } => run_mark_published(&options.articles, article, *platform, url.as_deref()),
        Command::Export { article, target } => {
            if let Some(target) = target
                && target != "zola"
            {
                return Err(AppError::UnknownCommand(format!("export target {target}")));
            }
            let cfg = load_config(options)?;
            let blog_root = cfg
                .blog_root
                .as_deref()
                .ok_or(AppError::MissingValue("blog.root in config"))?;
            export_article(
                &options.articles,
                article,
                blog_root,
                cfg.blog_category.as_deref(),
            )
        }
        Command::Preview { article, open } => {
            run_preview_command(&options.articles, article, *open, options.json)
        }
        Command::New { title } => new_article(&options.articles, title),
        Command::Quote {
            text,
            title,
            source,
            photos,
            cover,
            heading,
            subheading,
        } => {
            let meta = crate::quote::QuoteMeta {
                title: title.clone(),
                heading: heading.clone(),
                subheading: subheading.clone(),
                header_image: None,
            };
            let output = match photos {
                Some(dir) => crate::quote::generate_quote_with_photos_and_cover(
                    &options.articles,
                    text,
                    source.as_deref(),
                    dir,
                    cover.as_deref(),
                )?,
                None => crate::quote::generate_quote_with_cover(
                    &options.articles,
                    text,
                    source.as_deref(),
                    cover.as_deref(),
                    &meta,
                )?,
            };
            let shown = crate::human_path::display_path(&options.articles, &output.path);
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
                    crate::human_path::display_path(&options.articles, path)
                ));
            }
            if let Some(path) = &output.header_image {
                message.push_str(&format!(
                    "\n  题头图：{}（480×480，排在书名上方）",
                    crate::human_path::display_path(&options.articles, path)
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
        Command::Write { idea } => {
            let cfg = load_config(options)?;
            write_article(&options.articles, &cfg, idea)
        }
        Command::DraftFromInbox {
            input,
            preview,
            auto_push,
        } => {
            let cfg = load_config(options)?;
            let output = draft_from_inbox(&options.articles, &cfg, input)?;
            let input_path = resolve_article_path(&options.articles, input);
            finalize_draft_follow_up(
                &options.articles,
                &cfg,
                DraftFollowUp {
                    preview: *preview,
                    auto_push: *auto_push,
                    json: options.json,
                    leading_message: None,
                    json_kind: DraftJsonKind::FromInbox {
                        input_path: &input_path,
                    },
                    draft_output: &output,
                },
            )
        }
        Command::Polish { article } => {
            let cfg = load_config(options)?;
            polish_article(&options.articles, &cfg, article)
        }
        Command::Expand { article } => {
            let cfg = load_config(options)?;
            expand_article(&options.articles, &cfg, article)
        }
        Command::ShipAi { article, style } => {
            run_ship_ai_command(options, article, style.as_deref())
        }
        Command::Radar(command) => run_radar(&options.articles, command),
        Command::Feedback(command) => run_feedback(&options.articles, command, options.json),
        Command::Wiki(command) => run_wiki_in_cwd(command),
        Command::Bili(command) => run_bili_command(&options.articles, command),
        Command::Youtube(command) => run_youtube_command(&options.articles, command),
        Command::TwitterPublish { .. } => {
            run_twitter_publish_command(&options.articles, &options.command, options.json)
        }
        Command::PhotoArticle {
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
        } => {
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
            let summary =
                photo_article::build(&opts).map_err(|m| build_failed("photo-article", m))?;
            if options.json {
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
                    text.push_str("下一步：moonpub render <组目录>/index.md && moonpub preview <组目录>/index.md\n");
                }
                Ok(text)
            }
        }
        Command::XhsPackage {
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
        } => {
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
            };
            let compliance = crate::xhs_package::build_package(&opts)
                .map_err(|m| build_failed("xhs-package", m))?;
            if options.json {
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
                        let words: Vec<&str> =
                            a.iter().filter_map(serde_json::Value::as_str).collect();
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
        Command::ChannelsPackage {
            video,
            out,
            copy_file,
            allow_terms,
        } => {
            let opts = crate::channels_package::ChannelsPackageOptions {
                video: video.clone(),
                out: out.clone(),
                copy_file: copy_file.clone(),
                allow_terms: allow_terms.clone(),
            };
            let compliance = crate::channels_package::build_package(&opts)
                .map_err(|m| build_failed("channels-package", m))?;
            if options.json {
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
        Command::ChannelsImagePost { .. } => {
            run_channels_image_post_command(&options.command, options.json)
        }
        Command::KuaishouPackage {
            src,
            out,
            title,
            caption_file,
            tags,
            max_images,
            ai_generated,
        } => {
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
            if options.json {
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
        Command::DouyinPackage { .. } => run_douyin_package_command(&options.command, options.json),
        Command::DouyinPublish { .. } => {
            run_douyin_publish_command(&options.articles, &options.command, options.json)
        }
        Command::DouyinArticle { .. } => {
            run_douyin_article_command(&options.articles, &options.command, options.json)
        }
        Command::KuaishouPublish { .. } => {
            run_kuaishou_publish_command(&options.articles, &options.command, options.json)
        }
        Command::XhsPublish { .. } => {
            run_xhs_publish_command(&options.articles, &options.command, options.json)
        }
        Command::PublishStatus { article, platforms } => run_publish_status(
            &options.articles,
            article.as_deref(),
            platforms,
            options.json,
        ),
        Command::PublishAll(args) => run_publish_all(
            &options.articles,
            options.config.as_deref(),
            args,
            options.json,
        ),
        Command::PackageAll(args) => run_package_all(&options.articles, args, options.json),
        Command::XhsAnalyze { .. } => run_xhs_analyze_command(&options.command, options.json),
        Command::XhsKeywords { .. } => run_xhs_keywords_command(&options.command, options.json),
        Command::XhsSkillUpload { .. } => {
            run_xhs_skill_upload_command(&options.command, options.json)
        }
        Command::XhsLongform { .. } => {
            run_xhs_longform_command(&options.articles, &options.command, options.json)
        }
        Command::Capabilities => {
            if options.json {
                Ok(crate::plugin::capabilities_json())
            } else {
                Ok(crate::plugin::capabilities_text())
            }
        }
        Command::McpConfig { client, bin } => {
            run_mcp_config_command(&options.articles, *client, bin.as_deref(), options.json)
        }
        Command::Version => Ok(format!("moonpub {}", env!("CARGO_PKG_VERSION"))),
        Command::Help { topic } => match topic {
            // `errors` is a help topic, not a command: it exposes the full
            // error/v1 vocabulary that failures can actually produce.
            Some(topic) if topic == crate::help::ERROR_TOPIC => Ok(if options.json {
                crate::help::error_codes_json()
            } else {
                crate::help::error_codes_text()
            }),
            // `--json` returns the command registry itself, not the prose wrapped
            // in {"output": ...} — callers should not have to parse help text.
            Some(topic) if options.json => {
                crate::help::for_command_json(topic).ok_or(AppError::UnknownCommand(topic.clone()))
            }
            Some(topic) => {
                crate::help::for_command(topic).ok_or(AppError::UnknownCommand(topic.clone()))
            }
            None if options.json => Ok(crate::help::overview_json()),
            None => Ok(crate::error::help_text()),
        },
    }?;

    if options.json && !options.command.has_structured_json_output() {
        Ok(to_json_string(&raw))
    } else {
        Ok(raw)
    }
}

fn doctor_report(options: &Options) -> Result<DoctorReport, AppError> {
    let mut warnings = Vec::new();
    let config_path = options
        .config
        .clone()
        .unwrap_or_else(|| options.articles.join("moonpub.toml"));
    let config_status = if config_path.exists() {
        "found"
    } else {
        warnings.push(format!(
            "moonpub.toml not found at {}; run moonpub init or set Articles root",
            config_path.display()
        ));
        "missing"
    };
    if !options.articles.exists() {
        warnings.push(format!(
            "articles root does not exist: {}",
            options.articles.display()
        ));
    }
    let articles_dir_exists = options.articles.join("Articles").exists();
    if !articles_dir_exists {
        warnings.push("Articles/ directory not found; no articles yet".to_owned());
    }
    let next_command = if config_status == "missing" {
        format!("moonpub init {}", shell_quote_path(&config_path))
    } else if !articles_dir_exists {
        "moonpub new \"我的第一篇文章\"".to_owned()
    } else {
        "moonpub workspace --json".to_owned()
    };
    let next_step = if config_status == "missing" {
        "create or select the Articles root before using the Obsidian homepage"
    } else if warnings.is_empty() {
        "open the Obsidian MoonPub homepage and choose current article, Feishu, or photos"
    } else if !articles_dir_exists {
        // 这一步唯一的警告就是「还没写过东西」，而 next_command 正是它的解法；
        // 再让用户「检查警告」等于指着一个不存在的问题去找答案。
        "create your first article with the command above; it scaffolds Articles/ for you"
    } else {
        "review the local setup warnings before entering the first-run workflow"
    };
    let loaded = if config_status == "found" {
        Config::load(&config_path).ok()
    } else {
        None
    };
    let wechat_auth = if config_status != "found" {
        "unknown (no moonpub.toml yet)".to_owned()
    } else if let Some(cfg) = loaded.as_ref() {
        wechat_auth_status(cfg)
    } else {
        "unknown (moonpub.toml could not be read)".to_owned()
    };
    // AI 那一行不等配置文件：provider 有默认值（deepseek），key 也能只来自环境
    // 变量，所以没 toml 时照样给得出可核对的事实。
    let ai_status = ai_status(loaded.as_ref().unwrap_or(&Config::default()));
    let default_cfg = Config::default();
    let effective_cfg = loaded.as_ref().unwrap_or(&default_cfg);
    let wechat_channels = wechat_channel_resolutions(effective_cfg);
    let whitelist = whitelist_view_from_config(effective_cfg)?;
    Ok(DoctorReport {
        moonpub_version: env!("CARGO_PKG_VERSION"),
        articles_root: options.articles.clone(),
        config_status,
        capabilities_summary: crate::protocol::capabilities::doctor_view(),
        wechat_auth,
        ai_status,
        warnings,
        next_step,
        next_command,
        wechat_channels,
        whitelist,
    })
}

/// doctor 的 `wechat_auth:` 这一行回答的是「我现在能不能 push」。
///
/// 之前 doctor 完全没看微信凭据，`capabilities` 里却写着「wechat draft push
/// requires explicit action」——而 `push` 失败时错误对象的 `next_step` 正好
/// 就是 `moonpub doctor`，于是用户被送到一个不看凭据的命令上，查完还是不知道
/// 缺什么。这里只陈述事实和可选的下一步，不新增 warning：warning 条数是
/// 环境相关的，会让同一份工作区在不同机器上打印出不同结构。
fn wechat_auth_status(cfg: &Config) -> String {
    let env_auth_method = std::env::var("WECHAT_AUTH_METHOD").ok();
    let appid_from_env = std::env::var("WECHAT_APPID").ok();
    let secret_from_env = std::env::var("WECHAT_SECRET").ok();
    wechat_auth_status_with(
        cfg,
        env_auth_method.as_deref(),
        appid_from_env.as_deref(),
        secret_from_env.as_deref(),
    )
}

/// 环境变量当参数传进来，doctor 的四个分支才能在测试里确定地跑一遍——
/// 这一行说错话的代价比不打印更大：写着 ready 而 `push` 仍然失败，人就再也不信它。
fn wechat_auth_status_with(
    cfg: &Config,
    env_auth_method: Option<&str>,
    appid_from_env: Option<&str>,
    secret_from_env: Option<&str>,
) -> String {
    if cfg.is_cookie_auth(env_auth_method) {
        return "cookie (no AppSecret needed; run `moonpub login` once)".to_owned();
    }
    let (appid_ready, secret_ready) = cfg.appsecret_parts_from(appid_from_env, secret_from_env);
    match (appid_ready, secret_ready) {
        (true, true) => "appsecret (WECHAT_APPID + WECHAT_SECRET ready)",
        (false, false) => "appsecret (missing WECHAT_APPID + WECHAT_SECRET) — add both to .env, or run `moonpub login` and use cookie mode",
        (false, true) => {
            "appsecret (missing WECHAT_APPID) — add it to .env, or run `moonpub login` and use cookie mode"
        }
        (true, false) => {
            "appsecret (missing WECHAT_SECRET) — add it to .env, or run `moonpub login` and use cookie mode"
        }
    }
    .to_owned()
}

/// doctor 的 `ai_status:` 这一行回答的是「`write` / `expand` / `polish` /
/// `ship --ai` 现在能不能跑起来」。
///
/// 加它的原因是错误契约已经指到了这儿：两个「provider 不支持」码的 `next_step`
/// 都是 `moonpub doctor`，而 doctor 过去完全不看 `[ai]` 这一段——和当年「doctor
/// 没看微信凭据」是同一个缺陷换了个通道。这里同样只陈述事实、不新增 warning：
/// warning 条数是环境相关的，会让同一份工作区在不同机器上打印出不同结构。
fn ai_status(cfg: &Config) -> String {
    let deepseek_key = std::env::var("DEEPSEEK_API_KEY").ok();
    let openai_key = std::env::var("OPENAI_API_KEY").ok();
    let fallback_key = std::env::var("AI_API_KEY").ok();
    ai_status_with(
        cfg,
        deepseek_key.as_deref(),
        openai_key.as_deref(),
        fallback_key.as_deref(),
    )
}

/// key 的三个来源当参数传进来，这一行的每个分支才能在测试里确定地跑一遍。
///
/// 优先级必须和真正发请求时一致（`ai_workflow::resolve_ai_config` 先看
/// `[ai] api_key`，`ai::api_key` 再看本 provider 的变量和 `AI_API_KEY`），否则
/// doctor 报的出处会和调用时用的那份不吻合，照它改环境反而没效果。
fn ai_status_with(
    cfg: &Config,
    deepseek_key: Option<&str>,
    openai_key: Option<&str>,
    fallback_key: Option<&str>,
) -> String {
    let name = cfg.ai_provider.as_deref().unwrap_or("deepseek");
    let Ok(provider) = name.parse::<crate::ai::AiProvider>() else {
        // 这正是 `write` / `polish` 会撞上的第一个错（`ai_config_invalid`），而且
        // 它一个请求都不发；doctor 提前说破，比让人跑完一轮再回来查配置。
        return format!("provider `{name}` is not supported (use deepseek or openai)");
    };
    let model = cfg
        .ai_model
        .as_deref()
        .unwrap_or_else(|| provider.default_model());
    let env_name = provider.env_var_name();
    let provider_key = match provider {
        crate::ai::AiProvider::DeepSeek => deepseek_key,
        crate::ai::AiProvider::OpenAi => openai_key,
    };
    let sources = [
        (cfg.ai_api_key.as_deref(), "[ai] api_key"),
        (provider_key, env_name),
        (fallback_key, "AI_API_KEY"),
    ];
    match sources.into_iter().find(|(value, _)| value.is_some()) {
        // 空串必须单列：`std::env::var("K")` 对 `K=` 也返回 `Ok("")`，那条通道会
        // 真的带着一个空头 `Bearer` 发出去。这里写 ready 就是谎报。
        Some((Some(value), source)) if value.trim().is_empty() => format!(
            "{name} + {model} ({source} is set but blank) — put a real key there, or unset the variable"
        ),
        Some((_, source)) => format!("{name} + {model} (key from {source})"),
        None => format!(
            "{name} + {model} (missing {env_name}) — set it in your shell or .env; \
             `write` / `expand` / `polish` / `ship --ai` need it, plain render + push do not"
        ),
    }
}

fn shell_quote_path(path: &std::path::Path) -> String {
    let value = path.display().to_string();
    if value
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '/' | '.' | '_' | '-'))
    {
        value
    } else {
        format!("'{}'", value.replace('\'', "'\\''"))
    }
}

/// 本地构建失败（未开浏览器）：从「步骤 + 消息」构造，分发里不用反复展开错误结构。
fn build_failed(step: &'static str, message: String) -> AppError {
    AppError::BuildFailed { step, message }
}

/// 小红书发布失败按阶段归因：预检拒绝是本地构建问题，浏览器阶段才算自动化失败。
pub(crate) fn map_xhs_publish_error(stage: crate::xhs::XhsPublishError) -> AppError {
    match stage {
        crate::xhs::XhsPublishError::Browser(message) => {
            AppError::PlatformAutomationFailed { message }
        }
        crate::xhs::XhsPublishError::Preflight(message) => build_failed("xhs-publish", message),
    }
}

/// 抖音文章失败按阶段归因：读文章/限额/图片缺失/缺封面是本地构建问题，
/// 浏览器阶段才是自动化失败（与 `xhs-longform` 同一口径）。
pub(crate) fn map_douyin_article_error(
    stage: crate::douyin_article::DouyinArticleError,
) -> AppError {
    match stage {
        crate::douyin_article::DouyinArticleError::Browser(message) => {
            AppError::PlatformAutomationFailed { message }
        }
        crate::douyin_article::DouyinArticleError::Preflight(message) => {
            build_failed("douyin-article", message)
        }
    }
}

/// 小红书写长文失败按阶段归因：导入/清洗/限制/台账拒绝是本地构建问题，
/// 浏览器阶段才是自动化失败（与 `xhs-publish` 同一口径）。
pub(crate) fn map_xhs_longform_error(stage: crate::xhs_longform::XhsLongformError) -> AppError {
    match stage {
        crate::xhs_longform::XhsLongformError::Browser(message) => {
            AppError::PlatformAutomationFailed { message }
        }
        crate::xhs_longform::XhsLongformError::Preflight(message) => {
            build_failed("xhs-longform", message)
        }
    }
}

fn ensure_release_evidence_complete(report: &EvidenceReport) -> Result<(), AppError> {
    if report.passed {
        Ok(())
    } else {
        Err(AppError::EvidenceMissing {
            missing_count: report.missing_count,
            next_command: report.next_command,
        })
    }
}

fn ensure_release_gate_complete(report: &ReleaseCheckReport) -> Result<(), AppError> {
    if report.passed {
        Ok(())
    } else {
        let failed_count = report
            .checks
            .iter()
            .filter(|check| check.status == crate::release_check::ReleaseCheckStatus::Fail)
            .count();
        Err(AppError::ReleaseGateIncomplete {
            failed_count,
            next_command: report.next_command.clone(),
        })
    }
}

/// Turns the advisory `preflight` report into a process-level gate.
///
/// By default every report exits 0 so plugins can read `passed` from the JSON
/// without a failed check looking like a crash. `--strict` is the opt-in for
/// shell/CI chaining (`preflight a.md --strict && push a.md`). The failing
/// checks travel with the error because that path prints no stdout.
fn ensure_preflight_passed(report: &PreflightReport) -> Result<(), AppError> {
    if report.passed {
        return Ok(());
    }
    let failed_checks = report
        .checks
        .iter()
        .filter(|check| check.status == "fail")
        .map(|check| check.message.clone())
        .collect();
    Err(AppError::PreflightGateFailed {
        failed_checks,
        next_command: report.next_command.clone(),
    })
}

fn push_probe_group(lines: &mut Vec<String>, name: &str, hits: &[crate::xhs::ProbeHit]) {
    lines.push(format!("{name}："));
    for hit in hits {
        lines.push(format!(
            "  [{}] {} · {}",
            if hit.count > 0 { "命中" } else { "未命中" },
            hit.selector,
            hit.sample.as_deref().unwrap_or("无")
        ));
    }
}

pub(crate) fn xhs_probe_text(r: &crate::xhs::XhsProbeReport) -> String {
    let mut lines = vec![
        "小红书发布页诊断（只读 · 不填、不点、不发）".to_owned(),
        format!("URL：{}", r.url),
        format!("页面标题：{}", r.page_title),
        format!(
            "登录状态：{}",
            if r.logged_in {
                "已登录"
            } else {
                "未登录"
            }
        ),
        format!(
            "webdriver：{}",
            if r.webdriver {
                "仍为 true（stealth 未生效）"
            } else {
                "已隐藏"
            }
        ),
        String::new(),
    ];
    push_probe_group(&mut lines, "图片上传", &r.upload);
    push_probe_group(&mut lines, "标题输入", &r.title_fields);
    push_probe_group(&mut lines, "正文编辑", &r.content_fields);
    push_probe_group(&mut lines, "发布按钮", &r.publish_buttons);
    if !r.tabs.is_empty() {
        lines.push("发布页 tab 候选：".to_owned());
        for t in &r.tabs {
            let vis = if t["visible"].as_bool() == Some(true) {
                "可见"
            } else {
                "隐藏"
            };
            let sh = if t["in_shadow"].as_bool() == Some(true) {
                "shadow"
            } else {
                "main"
            };
            lines.push(format!(
                "  [{}·{}·{}] {}<{}> @({},{}) {}x{}",
                t["text"].as_str().unwrap_or("?"),
                vis,
                sh,
                t["tag"].as_str().unwrap_or("?"),
                t["cls"].as_str().unwrap_or(""),
                t["rect"]["x"].as_i64().unwrap_or(0),
                t["rect"]["y"].as_i64().unwrap_or(0),
                t["rect"]["w"].as_i64().unwrap_or(0),
                t["rect"]["h"].as_i64().unwrap_or(0),
            ));
        }
    }
    lines.push(String::new());
    if r.ready {
        lines.push("结论：关键元素齐全，可谨慎尝试真发；发布前仍需你人工确认页面内容。".to_owned());
    } else {
        let why = if r.logged_in {
            format!("缺失 {}", r.missing.join("、"))
        } else {
            "未登录（请带 --headed 扫码）".to_owned()
        };
        let upload_hit = r.upload.iter().any(|h| h.count > 0);
        let title_missing = r.missing.iter().any(|m| m == "标题输入");
        if r.logged_in && upload_hit && title_missing {
            // 真机诊断（2026-12-11）：/publish/publish 默认停在视频 tab，
            // 标题/正文框要「切图文 tab + 上传图片」后才出现，probe 只读不传图
            // 所以看不到属正常，不是选择器失效。
            lines.push(format!(
                "结论：{why}。这是初始上传页（默认视频 tab）的正常状态：标题/正文框在切「上传图文」并上传图片后才出现，probe 只读不传图故看不到；真发流程会自动切 tab 并传图。若真发仍失败，再用 F12 抓新选择器。"
            ));
        } else {
            lines.push(format!(
                "结论：{why}；真机发布可能失败。用 F12 抓取新选择器后改 src/xhs.rs 常量表。"
            ));
        }
    }
    lines.push(String::new());
    lines.push(format!("ℹ {}", r.risk_notice));
    lines.join("\n")
}

pub(crate) fn xhs_report_text(report: &crate::xhs::XhsReport) -> String {
    let mut lines = vec![
        format!("小红书发布报告 · {}", report.mode),
        format!("合规包：{}", report.package),
        String::new(),
    ];
    for plan in &report.notes {
        lines.push(format!(
            "  {}：{}（{} 张图，门禁 {}）",
            plan.name,
            plan.title,
            plan.image_count,
            if plan.passed { "通过" } else { "未过" }
        ));
    }
    if !report.skipped.is_empty() {
        lines.push(String::new());
        for s in &report.skipped {
            lines.push(format!("  跳过 {}（{}）：{}", s.note, s.code, s.reason));
        }
    }
    if !report.receipts.is_empty() {
        lines.push(String::new());
        for r in &report.receipts {
            // 状态行走中立契约的 `published()`：跟台账入账、`report.mode` 用同一份判据
            // （见 `crate::xhs::PublishReceipt::neutral`），终端文案与内部判定不会分叉。
            let status = if r.neutral().published() {
                "已发布"
            } else {
                "未确认（请到小红书后台核实，勿盲目重发）"
            };
            lines.push(format!(
                "  {} {}：{}（截图 {}）",
                status,
                r.note,
                if r.url_after.is_empty() {
                    "页面未跳转"
                } else {
                    &r.url_after
                },
                r.screenshot.display()
            ));
        }
    }
    // 源指纹复核不了（旧包没记指纹、源目录已删）时 plan_package 只警告不拦，
    // 但警告不能只躺在 --json 里：人看的是这段文本，静默等于守卫悄悄失效。
    if !report.warnings.is_empty() {
        lines.push(String::new());
        for w in &report.warnings {
            lines.push(format!("  ⚠ {w}"));
        }
    }
    lines.push(String::new());
    lines.push(format!("⚠ {}", report.risk_notice));
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use crate::app::{
        ai_status, ai_status_with, doctor_report, ensure_release_evidence_complete, run,
        wechat_auth_status_with, xhs_report_text,
    };
    use crate::cli::{Command, Options};
    use crate::config::Config;
    use crate::evidence::evidence_status_from;
    use crate::test_helpers::{create_file, temp_root};
    use crate::xhs::{NotePlan, PublishReceipt, SkippedNote, XhsReport};

    /// 状态行的「算不算已发布」现在读的是中立契约 `neutral().published()`，不是裸字段。
    /// 这段文本是 `xhs publish` 唯一的非 JSON 出口，也是人决定是否补发的依据，所以
    /// 三种状态（已发布 / 未确认 / 台账跳过）加上警告必须在这里各钉一条——整函数替换
    /// 的变异体只有靠内容断言才打得死。
    #[test]
    fn xhs_report_text_renders_every_state_the_contract_distinguishes() {
        let report = XhsReport {
            package: "output/xhs/demo".to_owned(),
            mode: "execute",
            notes: vec![NotePlan {
                name: "note-01".to_owned(),
                title: "第一篇".to_owned(),
                body: String::new(),
                images: Vec::new(),
                image_count: 3,
                passed: false,
                video: None,
            }],
            receipts: vec![
                PublishReceipt {
                    note: "note-01".to_owned(),
                    url_after: "https://www.xiaohongshu.com/explog/abc".to_owned(),
                    screenshot: PathBuf::from("publish-log/note-01.png"),
                    published: true,
                },
                PublishReceipt {
                    note: "note-02".to_owned(),
                    url_after: String::new(),
                    screenshot: PathBuf::from("publish-log/note-02.png"),
                    published: false,
                },
            ],
            skipped: vec![SkippedNote {
                note: "note-03".to_owned(),
                code: "already_published".to_owned(),
                reason: "24 小时内同一篇已发过".to_owned(),
            }],
            warnings: vec!["源指纹无法复核：包里没有 fingerprint".to_owned()],
            risk_notice: "真发前请确认账号风险".to_owned(),
            passed: true,
        };

        let text = xhs_report_text(&report);

        assert!(text.starts_with("小红书发布报告 · execute"), "{text}");
        assert!(text.contains("合规包：output/xhs/demo"), "{text}");
        // 预检门禁与发布状态是两件事：`passed: false` 的篇目照样要印「门禁 未过」。
        assert!(
            text.contains("note-01：第一篇（3 张图，门禁 未过）"),
            "{text}"
        );
        assert!(
            text.contains("已发布 note-01：https://www.xiaohongshu.com/explog/abc（截图 publish-log/note-01.png）"),
            "{text}"
        );
        // 未确认的那条必须把人需要的两件事都说清：去哪核实、以及别盲目重发。
        assert!(
            text.contains("未确认（请到小红书后台核实，勿盲目重发） note-02：页面未跳转"),
            "{text}"
        );
        assert!(
            text.contains("跳过 note-03（already_published）：24 小时内同一篇已发过"),
            "{text}"
        );
        assert!(text.contains("⚠ 源指纹无法复核"), "{text}");
        assert!(text.contains("⚠ 真发前请确认账号风险"), "{text}");
        // 两行状态不能互换：扫一眼的人只看得到行首那两个词，读反的代价是直接重发。
        let published_line = text
            .lines()
            .find(|l| l.contains("note-01：https"))
            .unwrap_or_default();
        let unconfirmed_line = text
            .lines()
            .find(|l| l.contains("note-02"))
            .unwrap_or_default();
        assert!(published_line.trim_start().starts_with("已发布 "), "{text}");
        assert!(
            unconfirmed_line
                .trim_start()
                .starts_with("未确认（请到小红书后台核实，勿盲目重发）"),
            "{text}"
        );
        assert!(!unconfirmed_line.contains("已发布 "), "{unconfirmed_line}");
    }

    #[test]
    fn doctor_wechat_auth_reports_the_channel_push_will_use() {
        let cookie_cfg = Config {
            wechat_auth_method: Some("appsecret".to_owned()),
            ..Config::default()
        };
        // env 说 cookie 就算 cookie，哪怕 toml 写的是 appsecret。
        assert!(
            wechat_auth_status_with(&cookie_cfg, Some("COOKIE"), None, None).starts_with("cookie"),
            "{}",
            wechat_auth_status_with(&cookie_cfg, Some("COOKIE"), None, None)
        );
    }

    #[test]
    fn doctor_wechat_auth_names_the_exact_missing_variables() {
        let cfg = Config::default();

        let both = wechat_auth_status_with(&cfg, None, None, None);
        assert!(
            both.contains("missing WECHAT_APPID + WECHAT_SECRET"),
            "{both}"
        );

        let secret = wechat_auth_status_with(&cfg, None, Some("wx123"), None);
        assert!(secret.contains("missing WECHAT_SECRET"), "{secret}");
        assert!(!secret.contains("missing WECHAT_APPID"), "{secret}");

        let appid = wechat_auth_status_with(&cfg, None, None, Some("s3cr3t"));
        assert!(appid.contains("missing WECHAT_APPID"), "{appid}");
        assert!(!appid.contains("missing WECHAT_SECRET"), "{appid}");

        // appid 也可以只写在 toml 里（`push` 会回落读配置），空的等于没写。
        let from_config = wechat_auth_status_with(
            &Config {
                wechat_appid: Some("wx123".to_owned()),
                ..Config::default()
            },
            None,
            None,
            Some("s3cr3t"),
        );
        assert!(from_config.contains("ready"), "{from_config}");

        let empty_appid = wechat_auth_status_with(
            &Config {
                wechat_appid: Some("   ".to_owned()),
                ..Config::default()
            },
            None,
            None,
            Some("s3cr3t"),
        );
        assert!(
            empty_appid.contains("missing WECHAT_APPID"),
            "{empty_appid}"
        );
    }

    #[test]
    fn doctor_ai_status_names_the_provider_model_and_the_key_source() {
        // key 的三条来源必须按真实优先级报：`[ai] api_key` > 本 provider 的环境变量
        // > `AI_API_KEY`。报错了出处，人照着改环境就没效果。
        let from_toml = ai_status_with(
            &Config {
                ai_provider: Some("openai".to_owned()),
                ai_model: Some("gpt-4o-mini".to_owned()),
                ai_api_key: Some("sk-toml".to_owned()),
                ..Config::default()
            },
            Some("sk-deepseek"),
            Some("sk-env"),
            Some("sk-any"),
        );
        assert_eq!(from_toml, "openai + gpt-4o-mini (key from [ai] api_key)");

        // 没写 toml 时走 provider 自己的环境变量；DeepSeek 的 key 不能算给 OpenAI。
        let from_env = ai_status_with(
            &Config {
                ai_provider: Some("openai".to_owned()),
                ..Config::default()
            },
            Some("sk-deepseek"),
            None,
            Some("sk-any"),
        );
        assert_eq!(from_env, "openai + gpt-4o (key from AI_API_KEY)");

        // 什么都没配：说清缺哪个变量，也要说清核心发布链路不依赖它。
        let missing = ai_status_with(&Config::default(), None, None, None);
        assert!(
            missing.starts_with("deepseek + deepseek-chat (missing DEEPSEEK_API_KEY)"),
            "{missing}"
        );
        assert!(missing.contains("plain render + push do not"), "{missing}");
    }

    /// 空串必须单列一档：`std::env::var("K")` 对 `K=` 也返回 `Ok("")`，那条通道
    /// 会真的带着一个空头 `Bearer` 发出去。这里写 ready 就是谎报。
    #[test]
    fn doctor_ai_status_does_not_call_a_blank_key_ready() {
        let blank = ai_status_with(
            &Config {
                ai_api_key: Some("   ".to_owned()),
                ..Config::default()
            },
            Some("sk-real"),
            None,
            None,
        );
        assert!(blank.contains("[ai] api_key is set but blank"), "{blank}");
        assert!(!blank.contains("key from"), "{blank}");

        let blank_env = ai_status_with(&Config::default(), Some(""), None, Some("sk-real"));
        assert!(
            blank_env.contains("DEEPSEEK_API_KEY is set but blank"),
            "{blank_env}"
        );
    }

    /// provider 名字拼错时，`write` / `polish` 一个请求都不会发（`ai_config_invalid`）。
    /// doctor 提前说破，比让人跑完一轮再回来查配置。
    #[test]
    fn doctor_ai_status_flags_an_unsupported_provider() {
        let output = ai_status_with(
            &Config {
                ai_provider: Some("deepseekk".to_owned()),
                ai_api_key: Some("sk-real".to_owned()),
                ..Config::default()
            },
            None,
            None,
            None,
        );

        assert_eq!(
            output,
            "provider `deepseekk` is not supported (use deepseek or openai)"
        );
    }

    /// `ai_status` 是 doctor 里唯一直接读进程环境的那层薄壳（判据全在
    /// `ai_status_with`，靠参数注入测）。把整个函数换成常量返回时，上面那些测试
    /// 全绿，而 doctor 的 AI 行会静默变成一句与环境无关的话——那一行存在的意义
    /// 正是「可核对的事实」，所以薄壳也得有人看着。
    ///
    /// 环境变量是进程级的：nextest 每条测试独立进程，泄漏面本来就小，但 `cargo test`
    /// 是同进程多线程。仓库里 `http_client` 的 proxy 测试已立了同一套规矩（一把
    /// 互斥锁串行化 + `Drop` 逐个还原），这里照抄，不给「换条命令跑就脏了环境」留入口。
    static AI_KEY_ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    struct AiKeyEnvGuard {
        saved: Vec<(&'static str, Option<std::ffi::OsString>)>,
        _lock: std::sync::MutexGuard<'static, ()>,
    }

    impl AiKeyEnvGuard {
        /// 三个 key 变量先全部清空再按 `values` 设，否则机器上原有
        /// `DEEPSEEK_API_KEY` 会让「只设 OPENAI_API_KEY」那一段测不出东西。
        fn set(values: &[(&'static str, &str)]) -> Self {
            const KEYS: [&str; 3] = ["DEEPSEEK_API_KEY", "OPENAI_API_KEY", "AI_API_KEY"];
            let lock = AI_KEY_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            let saved: Vec<_> = KEYS
                .iter()
                .map(|&key| (key, std::env::var_os(key)))
                .collect();
            unsafe {
                for &key in &KEYS {
                    std::env::remove_var(key);
                }
                for &(key, value) in values {
                    std::env::set_var(key, value);
                }
            }
            Self { saved, _lock: lock }
        }
    }

    impl Drop for AiKeyEnvGuard {
        fn drop(&mut self) {
            unsafe {
                for (key, value) in &self.saved {
                    match value {
                        Some(v) => std::env::set_var(key, v),
                        None => std::env::remove_var(key),
                    }
                }
            }
        }
    }

    /// 变量名不能指错：这一行报的出处就是用户要去改的那一处，指错了等于白指。
    #[test]
    fn doctor_ai_status_reads_the_key_variables_from_the_environment() {
        {
            let _guard = AiKeyEnvGuard::set(&[("DEEPSEEK_API_KEY", "sk-from-deepseek-env")]);
            assert_eq!(
                ai_status(&Config::default()),
                "deepseek + deepseek-chat (key from DEEPSEEK_API_KEY)"
            );
        }
        {
            // 默认的 provider 是 deepseek，只设 OPENAI_API_KEY 不算数——它必须老实说「没 key」。
            let _guard = AiKeyEnvGuard::set(&[("OPENAI_API_KEY", "sk-from-openai-env")]);
            let openai_only = ai_status(&Config::default());
            assert!(
                openai_only.starts_with("deepseek + deepseek-chat (missing DEEPSEEK_API_KEY)"),
                "{openai_only}"
            );
            assert!(!openai_only.contains("AI_API_KEY"), "{openai_only}");
        }
        {
            // 本 provider 的变量没设时，fallback 确实能用，出处也要报对。
            let _guard = AiKeyEnvGuard::set(&[("AI_API_KEY", "sk-fallback")]);
            assert_eq!(
                ai_status(&Config::default()),
                "deepseek + deepseek-chat (key from AI_API_KEY)"
            );
        }
    }

    /// `doctor_report` 只在配置文件存在时把它读进来喂给 AI 那一行。这条判据写成
    /// `!=` 时，有配置的工作区反而拿默认值：doctor 指着用户写了 `[ai] provider =
    /// "openai"` 的 toml 说「deepseek + 缺 DEEPSEEK_API_KEY」，照它改环境白改。
    /// 走的是 toml 里的 `api_key`，所以这一条不依赖环境变量。
    #[test]
    fn doctor_ai_status_follows_the_loaded_config() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("doctor-ai-follows-config")?;
        create_file(
            &root.join("moonpub.toml"),
            "[articles]\nroot = \".\"\n\n[ai]\nprovider = \"openai\"\nmodel = \"gpt-4o-mini\"\napi_key = \"sk-in-toml\"\n",
        )?;

        let report = doctor_report(&Options {
            articles: root.clone(),
            command: Command::Doctor,
            json: true,
            config: Some(root.join("moonpub.toml")),
        })?;

        assert_eq!(report.config_status, "found");
        assert_eq!(
            report.ai_status,
            "openai + gpt-4o-mini (key from [ai] api_key)"
        );

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn mark_published_moves_ready_bundle_to_published() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("mark-published-move")?;
        let ready = root.join("Articles/ready");
        create_file(&ready.join("demo.md"), "# demo")?;
        create_file(&ready.join("demo.html"), "<p>demo</p>")?;
        create_file(&ready.join("demo.draft.json"), "{}")?;
        create_file(&ready.join("demo.media_id"), "media_id")?;

        let output = run(&Options {
            articles: root.clone(),
            command: Command::MarkPublished {
                article: PathBuf::from("Articles/ready/demo.md"),
                platform: None,
                url: None,
            },
            json: false,
            config: None,
        })?;

        assert_eq!(output, "demo: published");
        assert!(root.join("Articles/published/demo.md").exists());
        assert!(root.join("Articles/published/demo.html").exists());
        assert!(root.join("Articles/published/demo.draft.json").exists());
        assert!(root.join("Articles/published/demo.media_id").exists());
        assert!(!root.join("Articles/ready/demo.md").exists());

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn capabilities_outputs_text() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("capabilities-text")?;

        let output = run(&Options {
            articles: root.clone(),
            command: Command::Capabilities,
            json: false,
            config: None,
        })?;

        assert!(output.contains("wechat-draft"));
        assert!(output.contains("network: yes"));
        assert!(output.contains("manual final confirmation"));

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn capabilities_outputs_json_without_wrapping() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("capabilities-json")?;

        let output = run(&Options {
            articles: root.clone(),
            command: Command::Capabilities,
            json: true,
            config: None,
        })?;

        assert!(output.starts_with(r#"{"schema_version":"capabilities/v1","moonpub_version":""#));
        assert!(output.contains(r#""targets":["#));
        assert!(output.contains(r#""id":"wechat-draft""#));
        assert!(!output.contains("{\"output\":"));

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    /// `docs/COMMANDS.md` promises `moonpub help <command> --json` returns a
    /// single `help/v1` page. It used to print prose because `help` was missing
    /// from `supports_subcommand_json`, so the trailing flag was never stripped.
    #[test]
    fn trailing_json_help_topic_returns_one_command_page() -> Result<(), Box<dyn std::error::Error>>
    {
        let options =
            Options::parse(["help".to_owned(), "render".to_owned(), "--json".to_owned()])?;
        let output = run(&options)?;

        assert!(output.starts_with(r#"{"schema_version":"help/v1","moonpub_version":""#));
        assert!(output.contains(r#""name":"render""#));
        assert!(!output.contains("Usage:"));
        Ok(())
    }

    #[test]
    fn trailing_json_help_overview_returns_registry() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse(["help".to_owned(), "--json".to_owned()])?;
        let output = run(&options)?;

        assert!(output.contains(r#""commands":["#));
        assert!(!output.contains("Usage:"));
        Ok(())
    }

    #[test]
    fn trailing_json_version_returns_wrapped_output() -> Result<(), Box<dyn std::error::Error>> {
        let options = Options::parse(["version".to_owned(), "--json".to_owned()])?;
        let output = run(&options)?;

        assert!(output.starts_with(r#"{"output":"moonpub "#));
        Ok(())
    }

    #[test]
    fn json_help_returns_the_registry_instead_of_wrapped_text()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("help-json")?;

        let output = run(&Options {
            articles: root.clone(),
            command: Command::Help { topic: None },
            json: true,
            config: None,
        })?;

        assert!(output.starts_with(r#"{"schema_version":"help/v1","moonpub_version":""#));
        assert!(output.contains(r#""commands":["#));
        assert!(output.contains(r#""name":"render""#));
        // 关键点：不再退化成 {"output": "<整段帮助文本>"}。
        assert!(!output.contains("{\"output\":"));
        assert!(!output.contains("Usage:"));

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn json_help_with_a_topic_returns_one_command() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("help-json-topic")?;

        let output = run(&Options {
            articles: root.clone(),
            command: Command::Help {
                topic: Some("preflight".to_owned()),
            },
            json: true,
            config: None,
        })?;

        assert!(output.starts_with(r#"{"schema_version":"help/v1","moonpub_version":""#));
        assert!(output.contains(r#""command":{"#));
        assert!(output.contains(r#""name":"preflight""#));
        assert!(!output.contains(r#""commands":["#));

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn text_help_still_emits_prose() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("help-text")?;

        let output = run(&Options {
            articles: root.clone(),
            command: Command::Help { topic: None },
            json: false,
            config: None,
        })?;

        assert!(output.starts_with("MoonPub CLI "));
        assert!(output.contains("Usage:"));
        assert!(!output.contains("schema_version"));

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn subcommand_json_suffix_outputs_json_without_wrapping()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("workspace-json-suffix")?;
        let options = Options::parse([
            "--articles".to_owned(),
            root.display().to_string(),
            "workspace".to_owned(),
            "--json".to_owned(),
        ])?;

        let output = run(&options)?;

        assert!(output.starts_with(r#"{"command":"workspace""#), "{output}");
        assert!(!output.contains("{\"output\":"));

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn doctor_json_outputs_local_readiness_without_wrapping()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("doctor-json")?;

        let output = run(&Options {
            articles: root.clone(),
            command: Command::Doctor,
            json: true,
            config: None,
        })?;

        assert!(output.starts_with(r#"{"command":"doctor""#), "{output}");
        assert!(output.contains(r#""moonpub_version":"#), "{output}");
        assert!(output.contains(r#""config_status":"missing""#), "{output}");
        assert!(output.contains("moonpub.toml not found"), "{output}");
        // 凭据状态跟着配置走：没有配置就老实说不知道，别假装 push 可用。
        assert!(
            output.contains(r#""wechat_auth":"unknown (no moonpub.toml yet)""#),
            "{output}"
        );
        assert!(
            output.contains(r#""next_command":"moonpub init "#),
            "{output}"
        );
        assert!(!output.contains("{\"output\":"));

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn doctor_json_reports_ready_local_setup() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("doctor-ready")?;
        create_file(&root.join("moonpub.toml"), "[articles]\nroot = \".\"\n")?;
        std::fs::create_dir_all(root.join("Articles/drafts"))?;

        let output = run(&Options {
            articles: root.clone(),
            command: Command::Doctor,
            json: true,
            config: Some(root.join("moonpub.toml")),
        })?;

        assert!(output.contains(r#""command":"doctor""#), "{output}");
        assert!(output.contains(r#""config_status":"found""#), "{output}");
        assert!(output.contains(r#""warnings":[]"#), "{output}");
        // 细节值依赖跑测试的机器是否设了 WECHAT_APPID/WECHAT_SECRET，
        // 这里只锁字段存在；具体三种取值由 `wechat_auth_status` 的分支覆盖。
        assert!(output.contains(r#""wechat_auth":"#), "{output}");
        // 细节值依赖跑测试的机器是否设了 DEEPSEEK_API_KEY/OPENAI_API_KEY，
        // 这里只锁字段存在；具体几种取值由 `ai_status_with` 的分支覆盖。
        assert!(output.contains(r#""ai_status":"#), "{output}");
        assert!(
            output.contains(r#""next_command":"moonpub workspace --json""#),
            "{output}"
        );

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn doctor_text_points_at_first_article_when_only_articles_dir_is_missing()
    -> Result<(), Box<dyn std::error::Error>> {
        // init 之后只有 moonpub.toml，没有 Articles/：这条警告的解法就是 next 那条命令，
        // 所以 next_step 不能再让用户「检查警告」。
        let root = temp_root("doctor-no-articles")?;
        create_file(&root.join("moonpub.toml"), "[articles]\nroot = \".\"\n")?;

        let output = run(&Options {
            articles: root.clone(),
            command: Command::Doctor,
            json: false,
            config: Some(root.join("moonpub.toml")),
        })?;

        assert!(output.contains("warnings (1):"), "{output}");
        assert!(
            output.contains("\n    - Articles/ directory not found"),
            "{output}"
        );
        assert!(
            output.contains(r#"next: moonpub new "我的第一篇文章""#),
            "{output}"
        );
        assert!(output.contains("create your first article"), "{output}");
        assert!(
            !output.contains("review the local setup warnings"),
            "{output}"
        );

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn layout_recipes_outputs_text() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("layout-recipes-text")?;

        let output = run(&Options {
            articles: root.clone(),
            command: Command::LayoutRecipes,
            json: false,
            config: None,
        })?;

        assert!(output.contains("layout recipes"));
        assert!(output.contains("theme chooser"));
        assert!(output.contains("极客黑"));
        assert!(output.contains("生活随笔"));
        assert!(output.contains("photo-grid"));
        assert!(output.contains("docs/LAYOUT_RECIPES_ZH.md"));
        // 封面风格此前只存在于源码里，`--style` 有哪些取值没有文档。
        assert!(output.contains("cover styles"));
        assert!(output.contains("swiss-dark"));

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn layout_recipes_outputs_json_without_wrapping() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("layout-recipes-json")?;

        let output = run(&Options {
            articles: root.clone(),
            command: Command::LayoutRecipes,
            json: true,
            config: None,
        })?;

        assert!(output.starts_with(r#"{"command":"layout-recipes""#));
        assert!(output.contains(r#""theme_groups""#));
        assert!(output.contains(r#""theme_spotlights""#));
        assert!(output.contains(r#""id":"life-essay""#));
        assert!(output.contains(r#""themes":["mist","porcelain","forest"]"#));
        assert!(output.contains(r#""cover_styles":["editorial","swiss","swiss-dark""#));
        assert!(!output.contains("{\"output\":"));

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn workflow_registry_outputs_json_without_wrapping() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("workflow-registry-json")?;

        let output = run(&Options {
            articles: root.clone(),
            command: Command::WorkflowRegistry,
            json: true,
            config: None,
        })?;

        assert!(output.starts_with(r#"{"command":"workflow-registry""#));
        assert!(output.contains(r#""id":"feishu-minutes""#));
        assert!(output.contains(r#""safe_start_command":"moonpub wechat-health""#));
        assert!(!output.contains("{\"output\":"));

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn wechat_checklist_outputs_json_without_wrapping() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("wechat-checklist-json")?;

        let output = run(&Options {
            articles: root.clone(),
            command: Command::WechatChecklist,
            json: true,
            config: None,
        })?;

        assert!(output.starts_with(r#"{"command":"wechat-checklist""#));
        assert!(output.contains(r#""id":"title-hook""#));
        assert!(output.contains(r#""id":"safety-boundary""#));
        assert!(output.contains(
            r#""next_command":"moonpub check <article.md> && moonpub preflight <article.md>""#
        ));
        assert!(!output.contains("{\"output\":"));

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn evidence_status_outputs_json_without_wrapping() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("evidence-status-json")?;

        let output = run(&Options {
            articles: root.clone(),
            command: Command::EvidenceStatus { strict: false },
            json: true,
            config: None,
        })?;

        assert!(output.starts_with(r#"{"command":"evidence-status""#));
        assert!(output.contains(r#""id":"wechat-draft-created""#));
        assert!(output.contains(r#""passed":"#));
        assert!(!output.contains("{\"output\":"));

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn strict_evidence_status_fails_when_required_files_are_missing()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("evidence-strict-missing")?;
        let report = evidence_status_from(&root);

        let error = ensure_release_evidence_complete(&report).unwrap_err();

        assert!(error.to_string().contains("release evidence incomplete"));
        assert!(error.to_string().contains("11 required file(s) missing"));
        assert!(error.to_string().contains("moonpub evidence-status --json"));

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn strict_evidence_status_passes_when_required_files_exist()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("evidence-strict-complete")?;
        for path in [
            "homepage/homepage-workspace.png",
            "homepage/homepage-context.png",
            "feishu/feishu-home-entry.png",
            "feishu/feishu-result-modal.png",
            "feishu/feishu-draft-opened.png",
            "photos/photos-image-opened.png",
            "photos/photos-result-modal.png",
            "photos/photos-draft-opened.png",
            "wechat/wechat-draft-created.png",
            "wechat/configure-headed.png",
            "wechat/preview-sent.png",
        ] {
            create_file(&root.join(path), "redacted screenshot placeholder")?;
        }
        let report = evidence_status_from(&root);

        ensure_release_evidence_complete(&report)?;

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn release_check_outputs_json_without_wrapping() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("release-check-json")?;

        let output = run(&Options {
            articles: root.clone(),
            command: Command::ReleaseCheck { strict: false },
            json: true,
            config: None,
        })?;

        assert!(output.starts_with(r#"{"command":"release-check""#));
        assert!(output.contains(r#""id":"release-evidence-files""#));
        assert!(!output.contains("{\"output\":"));

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn layout_audit_outputs_json_without_wrapping() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("layout-audit-json")?;
        let html = root.join("demo.html");
        create_file(
            &html,
            r#"<section style="margin:0;text-align:left;"><p style="color:#333;">正文</p></section>"#,
        )?;

        let output = run(&Options {
            articles: root.clone(),
            command: Command::LayoutAudit {
                html: html.strip_prefix(&root)?.to_path_buf(),
            },
            json: true,
            config: None,
        })?;

        assert!(output.starts_with(r#"{"command":"layout-audit""#));
        assert!(output.contains(r#""passed":true"#));
        assert!(!output.contains("{\"output\":"));

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn strict_preflight_fails_when_bundle_is_missing() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("preflight-strict-missing")?;
        let article = root.join("Articles/drafts/demo.md");

        let error = run(&Options {
            articles: root.clone(),
            command: Command::Preflight {
                article: article.strip_prefix(&root)?.to_path_buf(),
                strict: true,
                links: false,
            },
            json: true,
            config: None,
        })
        .expect_err("--strict must turn a failed gate into a non-zero exit");

        let message = error.to_string();
        assert!(message.contains("preflight gate failed"));
        assert!(message.contains("markdown missing"));
        assert!(message.contains("moonpub render"));

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn default_preflight_still_returns_failed_report_as_output()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("preflight-advisory")?;
        let article = root.join("Articles/drafts/demo.md");

        // Without --strict the gate is advisory: run() succeeds even when checks
        // fail, so plugin callers keep reading `passed` from the JSON report.
        let output = run(&Options {
            articles: root.clone(),
            command: Command::Preflight {
                article: article.strip_prefix(&root)?.to_path_buf(),
                strict: false,
                links: false,
            },
            json: true,
            config: None,
        })?;

        assert!(output.contains(r#""passed":false"#));

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn strict_preflight_passes_when_bundle_is_complete() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("preflight-strict-ok")?;
        let article = root.join("Articles/drafts/demo.md");
        create_file(&article, "# demo")?;
        create_file(
            &root.join("Articles/drafts/demo.html"),
            r#"<section style="margin:0;text-align:left;"><p style="color:#333;">正文</p></section>"#,
        )?;
        create_file(&root.join("Articles/drafts/demo.draft.json"), "{}")?;

        let output = run(&Options {
            articles: root.clone(),
            command: Command::Preflight {
                article: article.strip_prefix(&root)?.to_path_buf(),
                strict: true,
                links: false,
            },
            json: true,
            config: None,
        })?;

        assert!(output.contains(r#""passed":true"#));

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn preflight_outputs_json_without_wrapping() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("preflight-json")?;
        let article = root.join("Articles/drafts/demo.md");
        create_file(&article, "# demo")?;
        create_file(
            &root.join("Articles/drafts/demo.html"),
            r#"<section style="margin:0;text-align:left;"><p style="color:#333;">正文</p></section>"#,
        )?;
        create_file(&root.join("Articles/drafts/demo.draft.json"), "{}")?;

        let output = run(&Options {
            articles: root.clone(),
            command: Command::Preflight {
                article: article.strip_prefix(&root)?.to_path_buf(),
                strict: false,
                links: false,
            },
            json: true,
            config: None,
        })?;

        assert!(output.starts_with(r#"{"command":"preflight""#));
        assert!(output.contains(r#""passed":true"#));
        assert!(output.contains(r#""id":"layout_audit","status":"pass""#));
        assert!(output.contains(r#""id":"media_id","status":"warn""#));
        assert!(!output.contains("{\"output\":"));

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn check_json_uses_discovered_config_theme() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("check-json-config-theme")?;
        create_file(
            &root.join("moonpub.toml"),
            "[wechat]\ntheme = \"blueprint\"\n",
        )?;
        create_file(
            &root.join("Articles/drafts/demo.md"),
            "---\ntitle: Demo\n---\n正文\n",
        )?;

        let options = Options::parse([
            "--articles".to_owned(),
            root.display().to_string(),
            "--json".to_owned(),
            "check".to_owned(),
            "Articles/drafts/demo.md".to_owned(),
        ])?;
        let output = run(&options)?;

        assert!(output.starts_with(r#"{"command":"check""#), "{output}");
        assert!(output.contains(r#""theme":null"#), "{output}");
        assert!(
            output.contains(r#""effective_theme":"blueprint""#),
            "{output}"
        );
        assert!(
            output.contains(r#""theme_source":"wechat_config""#),
            "{output}"
        );

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn publish_unknown_target_fails_before_network() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("publish-unknown-target")?;

        let err = run(&Options {
            articles: root.clone(),
            command: Command::Publish {
                article: PathBuf::from("Articles/ready/demo.md"),
                target: "unknown".to_owned(),
                auto_render: false,
                temporary_profile: false,
            },
            json: false,
            config: None,
        })
        .expect_err("unknown target should fail");

        assert!(err.to_string().contains("publish target unknown"));

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn export_unknown_target_fails_before_config() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("export-unknown-target")?;

        let err = run(&Options {
            articles: root.clone(),
            command: Command::Export {
                article: PathBuf::from("Articles/published/demo.md"),
                target: Some("unknown".to_owned()),
            },
            json: false,
            config: None,
        })
        .expect_err("unknown target should fail");

        assert!(err.to_string().contains("export target unknown"));

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn preview_json_includes_paths_and_next_command() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("preview-json")?;
        let drafts = root.join("Articles/drafts");
        let md = drafts.join("demo.md");
        let html = drafts.join("demo.html");
        create_file(&md, "---\ntitle: Demo\n---\n正文\n")?;
        create_file(&html, "<p>正文</p>")?;

        let output = run(&Options {
            articles: root.clone(),
            command: Command::Preview {
                article: PathBuf::from("Articles/drafts/demo.md"),
                open: false,
            },
            json: true,
            config: None,
        })?;

        assert!(output.contains(r#""command":"preview""#), "{output}");
        // JSON 与文本、与 `status` 共用同一套工作区相对路径：同一个文件在这里
        // 印绝对路径、在那里印相对路径，人和脚本就没法用同一个字符串对话。
        assert!(
            output.contains(r#""article_path":"Articles/drafts/demo.md""#),
            "{output}"
        );
        assert!(
            output.contains(r#""html_path":"Articles/drafts/demo.html""#),
            "{output}"
        );
        assert!(
            output.contains(r#""next_command":"moonpub push "#),
            "{output}"
        );

        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn push_json_fails_with_no_draft_before_network() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("push-json-no-draft")?;
        let md = root.join("Articles/drafts/demo.md");
        create_file(&md, "---\ntitle: Demo\n---\n正文\n")?;

        let err = run(&Options {
            articles: root.clone(),
            command: Command::Push {
                article: PathBuf::from("Articles/drafts/demo.md"),
                auto_render: false,
                temporary_profile: false,
            },
            json: true,
            config: None,
        })
        .expect_err("push without draft.json should fail before network");

        assert!(
            matches!(err, crate::error::AppError::NoDraftJson(_)),
            "{err}"
        );

        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn intake_photos_json_without_draft_still_uses_default_wrapper()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("intake-photos-json-wrapper")?;
        create_file(&root.join("camera/day1/a.jpg"), "fake-jpg")?;

        let output = run(&Options {
            articles: root.clone(),
            command: Command::IntakePhotos {
                inputs: vec![root.join("camera/day1")],
                analyze_images: false,
                draft: false,
                preview: crate::cli::PreviewOptions::default(),
                auto_push: false,
            },
            json: true,
            config: None,
        })?;

        assert!(
            output.starts_with(r#"{"output":"intake created"#),
            "{output}"
        );
        assert!(output.contains("Inbox/Photos/"), "{output}");

        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn intake_photos_draft_preview_json_creates_inbox_draft_and_html()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("intake-photos-draft-preview-json")?;
        create_file(&root.join("camera/day1/a.jpg"), "fake-jpg-a")?;
        create_file(&root.join("camera/day1/b.png"), "fake-png-b")?;
        crate::ai::set_test_ai_response(Some(
            "---\ntitle: Day1\ndigest: 简短记录\ndate: 2026-07-02\ntags: [生活]\n---\n\n:::intro\n今天留一份简单记录。\n:::\n\n照片里的内容先按事实留档。\n\n:::summary\n先记下来，后面再慢慢整理。\n:::",
        ));
        let config_path = root.join("moonpub.toml");
        create_file(
            &config_path,
            "[ai]\nprovider = \"openai\"\nmodel = \"gpt-4o\"\napi_key = \"test-key\"\n",
        )?;

        let output = run(&Options {
            articles: root.clone(),
            command: Command::IntakePhotos {
                inputs: vec![root.join("camera/day1")],
                analyze_images: false,
                draft: true,
                preview: crate::cli::PreviewOptions {
                    enabled: true,
                    open: false,
                },
                auto_push: false,
            },
            json: true,
            config: Some(config_path),
        })?;

        assert!(output.contains(r#""command":"intake-photos""#), "{output}");
        assert!(output.contains(r#""inbox_path":"#), "{output}");
        assert!(output.contains(r#""draft_path":"#), "{output}");
        assert!(output.contains(r#""html_path":"#), "{output}");
        assert!(root.join("Inbox/Photos").exists());
        let payload: serde_json::Value = serde_json::from_str(&output)?;
        let draft_path = payload["draft_path"]
            .as_str()
            .expect("draft_path should exist in intake photos json");
        let html_path = payload["html_path"]
            .as_str()
            .expect("html_path should exist in intake photos json");
        assert!(std::path::Path::new(draft_path).exists(), "{draft_path}");
        assert!(std::path::Path::new(html_path).exists(), "{html_path}");

        crate::ai::set_test_ai_response(None);
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn intake_feishu_draft_preview_json_creates_inbox_draft_and_html()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("intake-feishu-draft-preview-json")?;
        create_file(
            &root.join("exports/minutes.txt"),
            "晨跑后想到的事情\n\n今天跑完步，想先留一份简单记录。",
        )?;
        crate::ai::set_test_ai_response(Some(
            "---\ntitle: 晨跑后想到的事情\ndigest: 一份简短记录\ndate: 2026-07-02\ntags: [生活]\n---\n\n:::intro\n先把今天的念头记下来。\n:::\n\n这是一份基于原始转写整理的短文。\n\n:::summary\n以后再慢慢展开。\n:::",
        ));
        let config_path = root.join("moonpub.toml");
        create_file(
            &config_path,
            "[ai]\nprovider = \"openai\"\nmodel = \"gpt-4o\"\napi_key = \"test-key\"\n",
        )?;

        let output = run(&Options {
            articles: root.clone(),
            command: Command::IntakeFeishu {
                source: crate::cli::FeishuIntakeSource::File(root.join("exports/minutes.txt")),
                draft: true,
                preview: crate::cli::PreviewOptions {
                    enabled: true,
                    open: false,
                },
                auto_push: false,
            },
            json: true,
            config: Some(config_path),
        })?;

        assert!(output.contains(r#""command":"intake-feishu""#), "{output}");
        assert!(output.contains(r#""inbox_path":"#), "{output}");
        assert!(output.contains(r#""draft_path":"#), "{output}");
        assert!(output.contains(r#""html_path":"#), "{output}");
        assert!(root.join("Inbox/Feishu").exists());
        let payload: serde_json::Value = serde_json::from_str(&output)?;
        let draft_path = payload["draft_path"]
            .as_str()
            .expect("draft_path should exist in intake feishu json");
        let html_path = payload["html_path"]
            .as_str()
            .expect("html_path should exist in intake feishu json");
        assert!(std::path::Path::new(draft_path).exists(), "{draft_path}");
        assert!(std::path::Path::new(html_path).exists(), "{html_path}");

        crate::ai::set_test_ai_response(None);
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn ensure_preview_html_renders_html_before_returning_path()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("ensure-preview-html")?;
        let draft = root.join("Articles/drafts/day1.md");
        create_file(&draft, "---\ntitle: Day1\ndigest: hello\n---\n\n正文\n")?;

        let html_path = crate::app_draft_follow_up::ensure_preview_html(
            &root,
            &crate::config::Config::default(),
            &draft,
            crate::cli::PreviewOptions {
                enabled: true,
                open: false,
            },
        )?
        .expect("html path should exist");

        assert!(html_path.exists(), "{}", html_path.display());
        assert_eq!(html_path, root.join("Articles/drafts/day1.html"));

        fs::remove_dir_all(root)?;
        Ok(())
    }

    /// 四个 `*-package` 的本地构建失败曾还挂在 `AutomationFailed`
    /// （next_step 指到 `moonpub wechat-health`）；它们根本没开浏览器。
    /// 这条端到端走 `run()`，钉住 `step` 是各命令自己的名字，而不是兜底码。
    #[test]
    fn package_build_failures_are_local_build_failures_with_their_own_step()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("package-build-failed")?;
        let missing = root.join("no-such-input");
        let out = root.join("out");
        let commands = [
            (
                "douyin-package",
                Command::DouyinPackage {
                    src: missing.clone(),
                    out: out.clone(),
                    title: None,
                    caption_file: None,
                    tags: None,
                    music: None,
                    max_images: 9,
                    ai_generated: false,
                },
            ),
            (
                "channels-package",
                Command::ChannelsPackage {
                    video: missing.clone(),
                    out: out.clone(),
                    copy_file: None,
                    allow_terms: None,
                },
            ),
            (
                "channels-image-post",
                Command::ChannelsImagePost {
                    images_dir: missing.clone(),
                    out: out.clone(),
                    copy_file: None,
                    title_file: None,
                    allow_terms: None,
                    music: None,
                },
            ),
            (
                "kuaishou-package",
                Command::KuaishouPackage {
                    src: missing.clone(),
                    out: out.clone(),
                    title: None,
                    caption_file: None,
                    tags: None,
                    max_images: 9,
                    ai_generated: false,
                },
            ),
        ];
        for (expected_step, command) in commands {
            let err = run(&Options {
                articles: root.clone(),
                command,
                json: false,
                config: None,
            })
            .expect_err("missing input must fail");
            match err {
                crate::error::AppError::BuildFailed { step, .. } => {
                    assert_eq!(step, expected_step);
                }
                other => panic!("{expected_step} did not report BuildFailed: {other:?}"),
            }
        }
        fs::remove_dir_all(root)?;
        Ok(())
    }
}
