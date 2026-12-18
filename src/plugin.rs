use std::path::Path;

use crate::config::Config;
use crate::error::AppError;
use crate::json_util::escape_json;

const CAPABILITIES_SCHEMA_VERSION: &str =
    crate::protocol::schema::version(crate::protocol::schema::SchemaId::Capabilities);

/// 一条限制的数字是谁定的。
///
/// 这三档在本仓不是装饰，是真实证据等级的差异：小红书的 18 张有真机发布成功的包
/// （`docs/XHS_PUBLISH_ZH.md` 的证据表），标题 20 是「已按平台规则实现、平台侧未
/// 核对」，B 站动态正文 2000 那么干脆是本仓自设的保护阈值。把三档合并成一档「平台
/// 硬限制」是这类注册表最典型的说谎方式：agent 会以为改小我方常量就能绕过平台，
/// 或者反过来把本地阈值当成不可商量的平台规则去给用户解释。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LimitSource {
    /// 平台侧文档或本仓真机证据直接支撑。
    Platform,
    /// 按已知平台规则实现，但未用本账号 / 本环境核对过。
    PlatformUnverified,
    /// 本仓自设的保护阈值，平台文档未写。
    Local,
}

impl LimitSource {
    pub fn as_str(&self) -> &'static str {
        match self {
            LimitSource::Platform => "platform",
            LimitSource::PlatformUnverified => "platform_unverified",
            LimitSource::Local => "local",
        }
    }
}

/// 一条可查询的内容限制。
///
/// 借鉴点：AiToEarn 那类多平台系统将平台能力做成可查询数据（`contentLimits`：
/// 标题 / 正文 / 媒体数量），文档明确提醒「不要硬编码一套通用参数」。本仓原有的
/// `TargetCapability` 只回答了「通道与凭据」（联网吗、开浏览器吗、要什么 env），
/// 内容限制一个都没进数据面，`capabilities` 答不出「小红书一篇能带几张图」。
///
/// `max` 必须引用执行侧的常量，不得在注册表里重新写一遍数字：注册表一旦自己
/// 另写一份数字，它就变成了第二个真源，而「两个真源不一致」正是本次要修的东西。
#[derive(Debug, Clone, Copy)]
pub struct ContentLimit {
    pub name: &'static str,
    pub max: usize,
    /// 计数单位的名字。单位口径不一是已踩过坑（「120 字」到底是字节还是 UTF-16
    /// 单位），所以宁可多一个字段把尺子写清。
    pub unit: &'static str,
    pub source: LimitSource,
    /// 证据来源与适用边界，给读 JSON 的人看。
    pub note: &'static str,
}

/// 微信公众号：标题与摘要。两个数都有名字且在执行侧只定一处。
const WECHAT_DRAFT_LIMITS: &[ContentLimit] = &[
    ContentLimit {
        name: "title_chars",
        max: crate::wechat::TITLE_MAX_CHARS,
        unit: "chars",
        source: LimitSource::Platform,
        note: "preflight 按 `chars()` 计数校验；微信 API 不拒而是编辑器截断",
    },
    ContentLimit {
        name: "digest_units",
        max: crate::wechat::DIGEST_MAX_UNITS,
        unit: "utf16_units",
        source: LimitSource::Platform,
        note: "微信按 UTF-16 单位计数（emoji 算 2），超过则 push 截断加 `…`",
    },
];

const XHS_PACKAGE_LIMITS: &[ContentLimit] = &[
    ContentLimit {
        name: "max_images_per_note",
        max: crate::xhs::MAX_IMAGES,
        unit: "images",
        source: LimitSource::Platform,
        note: "真机证据：恰好 18 张的包全部上传成功且发布成功（docs/XHS_PUBLISH_ZH.md §1.1）",
    },
    ContentLimit {
        name: "title_units",
        max: crate::xhs::MAX_TITLE_UNITS,
        unit: "title_len_units",
        source: LimitSource::PlatformUnverified,
        note: "尺子是 `xhs::title_len`（非 ASCII 计 2 字节、ASCII 计 1 字节，折半向上取整）；平台侧是否真按此截断未核对",
    },
    ContentLimit {
        name: "body_chars",
        max: crate::xhs::BODY_MAX_CHARS,
        unit: "chars",
        source: LimitSource::Local,
        note: "本仓自设的保护阈值，平台文档未写；超了是发布预检判不过，不是平台拒收",
    },
];

const BILI_DYNAMIC_LIMITS: &[ContentLimit] = &[
    ContentLimit {
        name: "max_images",
        max: crate::bili::DYNAMIC_MAX_IMAGES,
        unit: "images",
        source: LimitSource::PlatformUnverified,
        note: "取自平台文档，未用本账号实测；只收 jpg/jpeg/png/gif（格式判据在 `media_meta`，本轮不进数据面）",
    },
    ContentLimit {
        name: "text_chars",
        max: crate::bili::DYNAMIC_TEXT_MAX_CHARS,
        unit: "chars",
        source: LimitSource::Local,
        note: "平台文档未写正文上限；真超了平台回 `4100001`，这条是把那个难懂的码换成一句人话",
    },
];

pub struct TargetCapability {
    pub id: &'static str,
    pub display_name: &'static str,
    /// 实现它的 CLI 命令族（`publish` / `export` / `xhs-package` …）。
    /// 取值必须能被 `advertised_capability_commands_are_parseable_and_match_their_kind`
    /// 的 match 对上；新增一个 kind 不补 arm 会在测试里 panic 而不是默默绿。
    pub kind: &'static str,
    pub command: &'static [&'static str],
    pub article_arg: &'static str,
    pub required_env: &'static [&'static str],
    pub required_config: &'static [&'static str],
    /// 凭据从哪来。`required_env` 表达不了「二选一」与「扫一次码落盘」这两种形态，
    /// 而 agent 要判的恰恰是「今天拿不拿得到凭据」，所以单独一句。
    pub credential: &'static str,
    pub requires_network: bool,
    pub requires_browser: bool,
    pub risk: &'static str,
    pub next_step: &'static str,
    pub content_limits: &'static [ContentLimit],
}

pub struct PublishContext<'a> {
    pub articles_dir: &'a Path,
    pub article: &'a Path,
    pub auto_render: bool,
    pub temporary_profile: bool,
    pub config: &'a Config,
}

pub struct PublishOutcome {
    pub message: String,
}

pub struct ExportContext<'a> {
    pub articles_dir: &'a Path,
    pub article: &'a Path,
    pub export_root: &'a Path,
    /// `[blog] category`：写进 Zola frontmatter 的分类；`None` 表示不写这一行。
    pub category: Option<&'a str>,
}

pub struct ExportOutcome {
    pub message: String,
}

pub trait PublishTarget {
    fn id(&self) -> &'static str;
    fn display_name(&self) -> &'static str;
    fn requires_network(&self) -> bool;
    fn requires_browser(&self) -> bool;
    fn publish(&self, ctx: PublishContext<'_>) -> Result<PublishOutcome, AppError>;
}

pub fn run_publish_target(
    target: &impl PublishTarget,
    ctx: PublishContext<'_>,
) -> Result<PublishOutcome, AppError> {
    target.publish(ctx)
}

pub trait ExportTarget {
    fn id(&self) -> &'static str;
    fn display_name(&self) -> &'static str;
    fn export(&self, ctx: ExportContext<'_>) -> Result<ExportOutcome, AppError>;
}

pub fn run_export_target(
    target: &impl ExportTarget,
    ctx: ExportContext<'_>,
) -> Result<ExportOutcome, AppError> {
    target.export(ctx)
}

pub fn builtin_capabilities() -> Vec<TargetCapability> {
    vec![
        TargetCapability {
            id: "wechat-draft",
            display_name: "WeChat Draft",
            kind: "publish",
            command: &["publish", "{article}", "--target", "wechat-draft"],
            article_arg: "{article}",
            required_env: &["WECHAT_APPID", "WECHAT_SECRET"],
            required_config: &[],
            credential: "WECHAT_APPID / WECHAT_SECRET 走 env 或 .env；cookie 通道另读 chrome-profile",
            requires_network: true,
            requires_browser: true,
            risk: "calls WeChat API and may open Chrome automation",
            next_step: "manual final confirmation in WeChat backend",
            content_limits: WECHAT_DRAFT_LIMITS,
        },
        TargetCapability {
            id: "zola",
            display_name: "Zola",
            kind: "export",
            command: &["export", "{article}", "--target", "zola"],
            article_arg: "{article}",
            required_env: &[],
            required_config: &["blog.root"],
            credential: "none",
            requires_network: false,
            requires_browser: false,
            risk: "writes Markdown files into the configured local blog root",
            next_step: "review the generated Zola Markdown before publishing the blog",
            content_limits: &[],
        },
        // 以下三条是把已经存在、但从未进入能力数据面的两条发布链路登记进来。
        // 广告的命令模板一律是 dry-run 形态：不带 `--execute`。这不是保守，而是
        // 「最终发布由人工确认」这条既定边界在数据层的体现——agent 抄模板直接跑
        // 不会造成外部副作用，要真发必须它自己显式加那个 flag。
        TargetCapability {
            id: "xiaohongshu-package",
            display_name: "Xiaohongshu Package",
            kind: "xhs-package",
            command: &["xhs-package", "{src}", "--out", "out/xhs"],
            article_arg: "{src}",
            required_env: &[],
            required_config: &[],
            credential: "none",
            requires_network: false,
            requires_browser: false,
            risk: "reads a local photo archive and writes a compliance package; no upload, no login, EXIF/GPS stripped unconditionally",
            next_step: "人工逐张看图确认，再跑 xhs-publish",
            content_limits: XHS_PACKAGE_LIMITS,
        },
        TargetCapability {
            id: "xiaohongshu-publish",
            display_name: "Xiaohongshu Publish",
            kind: "xhs-publish",
            // 模板得写全 `--note note-01`：只给包路径会被解析器拒（必须 `--note` /
            // `--all` / `--probe` 三选一）。这一条是下面那个 parseability 守卫当场抓过的——
            // 广告的模板必须能直接跑，不能只是看着像真命令。
            command: &["xhs-publish", "{package}", "--note", "note-01"],
            article_arg: "{package}",
            required_env: &[],
            required_config: &[],
            credential: "~/.config/moonpub/xhs-session.json（需 --headed 扫一次码），无环境变量通道",
            requires_network: true,
            requires_browser: true,
            risk: "不带 --execute 只跑预检；带 --execute 会打开 Chrome、上传图片并真发，不可幂等",
            next_step: "先不带 --execute 跑一次看预检结论，再由人在 App 内确认发布",
            content_limits: XHS_PACKAGE_LIMITS,
        },
        TargetCapability {
            id: "bilibili-image-post",
            display_name: "Bilibili Image Dynamic",
            kind: "bili",
            command: &["bili", "images", "--text", "正文", "--image", "photo.jpg"],
            article_arg: "",
            required_env: &[],
            required_config: &[],
            credential: "BILI_COOKIE 或 ~/.config/moonpub/bili-session.json，两条任选其一",
            requires_network: true,
            requires_browser: false,
            risk: "不带 --execute 一个请求都不发；写通道零重试，真发一次就是发出去了",
            next_step: "先跑不带 --execute 的预演读回风险，再显式加 --execute",
            content_limits: BILI_DYNAMIC_LIMITS,
        },
    ]
}

pub fn capabilities_text() -> String {
    let mut output = String::from("capabilities\n");
    for capability in builtin_capabilities() {
        output.push_str(&format!(
            "  {} ({})\n    kind: {}\n    network: {}\n    browser: {}\n    env: {}\n    config: {}\n    credential: {}\n    limits: {}\n    risk: {}\n    next: {}\n",
            capability.id,
            capability.display_name,
            capability.kind,
            yes_no(capability.requires_network),
            yes_no(capability.requires_browser),
            list_or_none(capability.required_env),
            list_or_none(capability.required_config),
            capability.credential,
            limits_summary(capability.content_limits),
            capability.risk,
            capability.next_step
        ));
    }
    output.trim_end().to_owned()
}

/// 文本视图里的一行限制摘要。数字带上单位与证据档位，是为了让人在第一眼就看到
/// 「这个 20 是平台说的，还是我们自己的阈值」，而不是只看到一个无出处的数。
fn limits_summary(limits: &[ContentLimit]) -> String {
    if limits.is_empty() {
        return "none".to_owned();
    }
    limits
        .iter()
        .map(|limit| {
            format!(
                "{}<={} {} [{}]",
                limit.name,
                limit.max,
                limit.unit,
                limit.source.as_str()
            )
        })
        .collect::<Vec<_>>()
        .join("; ")
}

pub fn capabilities_json() -> String {
    let items = builtin_capabilities()
        .into_iter()
        .map(|capability| {
            let command = capability
                .command
                .iter()
                .map(|part| format!("\"{}\"", escape_json(part)))
                .collect::<Vec<_>>()
                .join(",");
            let required_env = json_string_array(capability.required_env);
            let required_config = json_string_array(capability.required_config);
            let content_limits = limits_json(capability.content_limits);
            format!(
                "{{\"id\":\"{}\",\"display_name\":\"{}\",\"kind\":\"{}\",\"command\":[{}],\"article_arg\":\"{}\",\"required_env\":{},\"required_config\":{},\"credential\":\"{}\",\"requires_network\":{},\"requires_browser\":{},\"content_limits\":{},\"risk\":\"{}\",\"next_step\":\"{}\"}}",
                escape_json(capability.id),
                escape_json(capability.display_name),
                escape_json(capability.kind),
                command,
                escape_json(capability.article_arg),
                required_env,
                required_config,
                escape_json(capability.credential),
                capability.requires_network,
                capability.requires_browser,
                content_limits,
                escape_json(capability.risk),
                escape_json(capability.next_step)
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    format!(
        "{{\"schema_version\":\"{}\",\"moonpub_version\":\"{}\",\"targets\":[{items}]}}",
        escape_json(CAPABILITIES_SCHEMA_VERSION),
        escape_json(env!("CARGO_PKG_VERSION"))
    )
}

fn yes_no(value: bool) -> &'static str {
    if value { "yes" } else { "no" }
}

fn list_or_none(values: &[&str]) -> String {
    if values.is_empty() {
        "none".to_owned()
    } else {
        values.join(", ")
    }
}

/// 把限制列表序列化成 JSON 数组。数字保持数字（不是字符串），单位与证据档位
/// 各自一个字段，让读的人不用猜 `20` 到底是什么尺子。
fn limits_json(limits: &[ContentLimit]) -> String {
    let items = limits
        .iter()
        .map(|limit| {
            format!(
                "{{\"name\":\"{}\",\"max\":{},\"unit\":\"{}\",\"source\":\"{}\",\"note\":\"{}\"}}",
                escape_json(limit.name),
                limit.max,
                escape_json(limit.unit),
                escape_json(limit.source.as_str()),
                escape_json(limit.note)
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    format!("[{items}]")
}

fn json_string_array(values: &[&str]) -> String {
    let items = values
        .iter()
        .map(|value| format!("\"{}\"", escape_json(value)))
        .collect::<Vec<_>>()
        .join(",");
    format!("[{items}]")
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use crate::config::Config;
    use crate::error::AppError;
    use crate::plugin::{
        ExportContext, ExportOutcome, ExportTarget, PublishContext, PublishOutcome, PublishTarget,
        run_export_target, run_publish_target,
    };

    struct FakeTarget;

    impl PublishTarget for FakeTarget {
        fn id(&self) -> &'static str {
            "fake"
        }

        fn display_name(&self) -> &'static str {
            "Fake"
        }

        fn requires_network(&self) -> bool {
            false
        }

        fn requires_browser(&self) -> bool {
            false
        }

        fn publish(&self, ctx: PublishContext<'_>) -> Result<PublishOutcome, AppError> {
            Ok(PublishOutcome {
                message: format!(
                    "{}:{}:{}",
                    ctx.articles_dir.display(),
                    ctx.article.display(),
                    ctx.auto_render
                ),
            })
        }
    }

    struct FakeExportTarget;

    impl ExportTarget for FakeExportTarget {
        fn id(&self) -> &'static str {
            "fake-export"
        }

        fn display_name(&self) -> &'static str {
            "Fake Export"
        }

        fn export(&self, ctx: ExportContext<'_>) -> Result<ExportOutcome, AppError> {
            Ok(ExportOutcome {
                message: format!(
                    "{}:{}:{}:{}",
                    ctx.articles_dir.display(),
                    ctx.article.display(),
                    ctx.export_root.display(),
                    ctx.category.unwrap_or("-")
                ),
            })
        }
    }

    #[test]
    fn publish_target_exposes_capability_metadata() {
        let target = FakeTarget;

        assert_eq!(target.id(), "fake");
        assert_eq!(target.display_name(), "Fake");
        assert!(!target.requires_network());
        assert!(!target.requires_browser());
    }

    #[test]
    fn run_publish_target_dispatches_context() -> Result<(), Box<dyn std::error::Error>> {
        let cfg = Config::default();
        let target = FakeTarget;
        let outcome = run_publish_target(
            &target,
            PublishContext {
                articles_dir: Path::new("/vault"),
                article: Path::new("Articles/drafts/demo.md"),
                auto_render: true,
                temporary_profile: false,
                config: &cfg,
            },
        )?;

        assert_eq!(outcome.message, "/vault:Articles/drafts/demo.md:true");
        Ok(())
    }

    #[test]
    fn export_target_dispatches_context() -> Result<(), Box<dyn std::error::Error>> {
        let target = FakeExportTarget;

        assert_eq!(target.id(), "fake-export");
        assert_eq!(target.display_name(), "Fake Export");

        let outcome = run_export_target(
            &target,
            ExportContext {
                articles_dir: Path::new("/vault"),
                article: Path::new("Articles/published/demo.md"),
                export_root: Path::new("/blog"),
                category: Some("随笔"),
            },
        )?;

        assert_eq!(
            outcome.message,
            "/vault:Articles/published/demo.md:/blog:随笔"
        );
        Ok(())
    }

    #[test]
    fn capabilities_json_exposes_wechat_draft_risks() {
        let json = crate::plugin::capabilities_json();

        assert!(json.contains(r#""id":"wechat-draft""#));
        assert!(json.contains(r#""requires_network":true"#));
        assert!(json.contains(r#""requires_browser":true"#));
        assert!(json.contains("manual final confirmation"));
    }

    #[test]
    fn capabilities_json_exposes_wechat_draft_command_template() {
        let json = crate::plugin::capabilities_json();

        assert!(json.contains(r#""command":["publish","{article}","--target","wechat-draft"]"#));
        assert!(json.contains(r#""article_arg":"{article}""#));
    }

    #[test]
    fn capabilities_json_exposes_wechat_draft_requirements() {
        let json = crate::plugin::capabilities_json();

        assert!(json.contains(r#""required_env":["WECHAT_APPID","WECHAT_SECRET"]"#));
        assert!(json.contains(r#""required_config":[]"#));
    }

    #[test]
    fn capabilities_json_exposes_schema_and_cli_version() {
        let json = crate::plugin::capabilities_json();

        assert!(
            json.starts_with(r#"{"schema_version":"capabilities/v1","moonpub_version":""#),
            "{json}"
        );
        assert!(json.contains(r#""targets":["#));
    }

    #[test]
    fn capabilities_json_exposes_zola_export() {
        let json = crate::plugin::capabilities_json();

        assert!(json.contains(r#""id":"zola""#));
        assert!(json.contains(r#""kind":"export""#));
        assert!(json.contains(r#""requires_network":false"#));
        assert!(json.contains(r#""requires_browser":false"#));
    }

    #[test]
    fn capabilities_json_exposes_zola_command_template() {
        let json = crate::plugin::capabilities_json();

        assert!(json.contains(r#""command":["export","{article}","--target","zola"]"#));
        assert!(json.contains(r#""article_arg":"{article}""#));
    }

    #[test]
    fn capabilities_json_exposes_zola_requirements() {
        let json = crate::plugin::capabilities_json();

        assert!(json.contains(r#""required_env":[]"#));
        assert!(json.contains(r#""required_config":["blog.root"]"#));
    }

    #[test]
    fn capabilities_text_is_human_readable() {
        let text = crate::plugin::capabilities_text();

        assert!(text.contains("wechat-draft"));
        assert!(text.contains("network: yes"));
        assert!(text.contains("browser: yes"));
        assert!(text.contains("manual final confirmation"));
    }

    /// An agent reads `capabilities --json` and copies the `command` template
    /// verbatim. Existing tests only assert the template's literal strings —
    /// they never feed it back to the parser. If a CLI rename or a flag change
    /// drifts the two apart, those tests stay green while every agent call
    /// built from the advertised template fails. Derived from the real
    /// `builtin_capabilities()`, so adding a target automatically joins the
    /// guard (mirrors the help↔parser bridge in cli.rs).
    #[test]
    fn advertised_capability_commands_are_parseable_and_match_their_kind() {
        use crate::bili::BiliCommand;
        use crate::cli::{Command, Options};

        for capability in crate::plugin::builtin_capabilities() {
            let argv = capability
                .command
                .iter()
                .map(|part| {
                    if *part == capability.article_arg {
                        "demo.md".to_owned()
                    } else {
                        (*part).to_owned()
                    }
                })
                .collect::<Vec<_>>();
            let options = Options::parse(argv.clone()).unwrap_or_else(|err| {
                panic!(
                    "capability `{}` advertises command {:?} but the parser rejects it: {err}",
                    capability.id, argv
                )
            });

            match capability.kind {
                "publish" => match &options.command {
                    Command::Publish { target, .. } => assert_eq!(
                        target, "wechat-draft",
                        "capability `{}` kind=publish must target wechat-draft",
                        capability.id
                    ),
                    other => panic!(
                        "capability `{}` advertises kind=publish but parsed as {other:?}",
                        capability.id
                    ),
                },
                "export" => match &options.command {
                    Command::Export { target, .. } => assert_eq!(
                        target.as_deref(),
                        Some("zola"),
                        "capability `{}` kind=export must target zola",
                        capability.id
                    ),
                    other => panic!(
                        "capability `{}` advertises kind=export but parsed as {other:?}",
                        capability.id
                    ),
                },
                // 以下三个 kind 对应新登记的两条发布链路。故意按命令族命名而不是
                // 发明一套「publish / package」的抽象分类：kind 的取值就是「跑哪条
                // 命令」，agent 拿着它能直接执行，不需要再多一层映射表。
                "xhs-package" => assert!(
                    matches!(&options.command, Command::XhsPackage { .. }),
                    "capability `{}` kind=xhs-package but parsed as {:?}",
                    capability.id,
                    options.command
                ),
                "xhs-publish" => assert!(
                    matches!(&options.command, Command::XhsPublish { .. }),
                    "capability `{}` kind=xhs-publish but parsed as {:?}",
                    capability.id,
                    options.command
                ),
                "bili" => assert!(
                    matches!(&options.command, Command::Bili(BiliCommand::PostImages(_))),
                    "capability `{}` kind=bili but parsed as {:?}",
                    capability.id,
                    options.command
                ),
                other => panic!(
                    "capability `{}` has unguarded kind `{other}` — add a match arm",
                    capability.id
                ),
            }
        }
    }

    /// 注册表里的数字必须是「外面的事实」，不是「代码里那个常量的回声」。
    /// 值一律写死字面量：断言若写成 `== crate::xhs::MAX_IMAGES`，把常量改成 5
    /// 这条照样绿，而能力数据已经开始对 agent 说谎。同一个形状在
    /// `src/bili/publish.rs` 的标题上限上已经被踩过一次。
    #[test]
    fn advertised_limits_are_written_facts_not_const_echoes() {
        let max = |id: &str, name: &str| -> Option<usize> {
            crate::plugin::builtin_capabilities()
                .into_iter()
                .find(|capability| capability.id == id)
                .and_then(|capability| {
                    capability
                        .content_limits
                        .iter()
                        .find(|limit| limit.name == name)
                        .map(|limit| limit.max)
                })
        };

        assert_eq!(max("wechat-draft", "title_chars"), Some(64));
        assert_eq!(max("wechat-draft", "digest_units"), Some(120));
        assert_eq!(max("xiaohongshu-package", "max_images_per_note"), Some(18));
        assert_eq!(max("xiaohongshu-package", "title_units"), Some(20));
        assert_eq!(max("xiaohongshu-package", "body_chars"), Some(1000));
        assert_eq!(max("bilibili-image-post", "max_images"), Some(9));
        assert_eq!(max("bilibili-image-post", "text_chars"), Some(2000));
        // 发布与打包共用同一张限制表，不是两份手抄
        assert_eq!(max("xiaohongshu-publish", "max_images_per_note"), Some(18));
        // zola 是本地导出，没有平台限制：空数组是事实，不是漏填
        assert_eq!(max("zola", "title_chars"), None);
        assert!(
            crate::plugin::builtin_capabilities()
                .into_iter()
                .find(|capability| capability.id == "zola")
                .is_some_and(|capability| capability.content_limits.is_empty()),
            "zola 应该显式带一张空限制表"
        );
    }

    /// 广告出去的那个数，必须就是真拦人的那个数：同一把尺子在 N 放行、N+1 拒绝。
    /// 这条与上一条合起来才有意义：只比字面量证明了「注册表没抄错」，只跑判据证明了
    /// 「判据自身自洽」，两边都在才能说「agent 读到的数字是真的」。
    #[test]
    fn the_advertised_number_is_the_number_that_actually_refuses() {
        use crate::xhs::{note_plan_passes, title_len};

        let title = "月".repeat(20); // 中文一字计一个单位
        let body = "字".repeat(1000);
        assert!(
            note_plan_passes(true, 18, &title, &body),
            "注册表 advertises 18/20/1000，这一档必须真放行"
        );
        assert!(
            !note_plan_passes(true, 19, &title, &body),
            "注册表说 18 是上限，19 张就必须被拒"
        );
        assert!(
            !note_plan_passes(true, 18, &"月".repeat(21), &body),
            "注册表说 20 是上限，21 个单位就必须被拒"
        );
        assert!(
            !note_plan_passes(true, 18, &title, &"字".repeat(1001)),
            "注册表说 1000 是上限，1001 字就必须被拒"
        );
        // `title_units` 这个单位名不是装饰：40 个 ASCII 折半正好 20 单位，41 就越界。
        // 把它当成「20 个字符」读的 agent 会对英文标题给出不一样结论。
        assert_eq!(title_len(&"a".repeat(40)), 20);
        assert!(title_len(&"a".repeat(41)) > 20);
    }

    /// 两张新链路必须真的出现在对外数据里，而不只在 `builtin_capabilities()` 内存里。
    #[test]
    fn capabilities_expose_limits_as_data_not_prose() {
        let json = crate::plugin::capabilities_json();

        for id in [
            "xiaohongshu-package",
            "xiaohongshu-publish",
            "bilibili-image-post",
        ] {
            assert!(
                json.contains(&format!("\"id\":\"{id}\"")),
                "{id} 未进 JSON: {json}"
            );
        }
        // 数字是数字（不是被引号包起来的字符串），单位与证据档位各自一个字段。
        assert!(
            json.contains(
                r#""content_limits":[{"name":"title_chars","max":64,"unit":"chars","source":"platform""#
            ),
            "{json}"
        );
        assert!(
            json.contains(r#""name":"body_chars","max":1000,"unit":"chars","source":"local""#),
            "{json}"
        );

        let text = crate::plugin::capabilities_text();

        assert!(
            text.contains("max_images_per_note<=18 images [platform]"),
            "{text}"
        );
        assert!(text.contains("text_chars<=2000 chars [local]"), "{text}");
        assert!(
            text.contains("limits: none"),
            "zola 没限制也要显式说出来: {text}"
        );
    }

    /// 能力数据是给人抄着直接跑的，所以模板里绝不能出现 `--execute`。
    /// 真发必须调用方自己显式加那个 flag，这是「最终发布由人工确认」在数据层的体现。
    #[test]
    fn advertised_command_templates_are_dry_run() {
        for capability in crate::plugin::builtin_capabilities() {
            assert!(
                !capability.command.contains(&"--execute"),
                "capability `{}` 广告的模板会真发出去: {:?}",
                capability.id,
                capability.command
            );
            // 凭据来源与每条限制的口径都不许留空白：一个空的 `credential` 会被
            // 读成「不需要凭据」，而那恰好是最贵的误读。
            assert!(!capability.credential.is_empty(), "{}", capability.id);
            for limit in capability.content_limits {
                assert!(
                    !limit.unit.is_empty(),
                    "{}/{} 缺单位",
                    capability.id,
                    limit.name
                );
                assert!(
                    !limit.note.is_empty(),
                    "{}/{} 缺证据口径说明",
                    capability.id,
                    limit.name
                );
            }
        }
    }
}
