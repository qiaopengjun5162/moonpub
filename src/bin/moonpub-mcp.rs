//! MoonPub MCP server —— 把 moonpub CLI 子命令暴露为 MCP tools。
//!
//! 薄壳设计：每个 tool 拼出 argv → 调用 `moonpub` 二进制 → 把 stdout 作为结构化
//! 结果返回。所有调用统一在全局位追加 `--json`（非结构化命令也会被包成 JSON
//! 字符串），因此 tool 拿到的始终是合法 JSON。不重复造 JSON 解析。
//!
//! 本文件**不依赖 moonpub lib**，只用 `serde` / `serde_json`，因此可以单独编译
//! （与 `check-gates.rs` 同一种自包含风格），也不会被 lib 的编译状态拖累。
//!
//! 环境变量：
//!   MOONPUB_BIN       moonpub 可执行文件路径，默认 "moonpub"（需已在 PATH）
//!   MOONPUB_GUARD_BIN moonpub-guard 可执行文件路径，默认 "moonpub-guard"（guard tool 用）
//!   MOONPUB_ARTICLES  默认 articles 根目录，会作为 --articles 传入
//!   MOONPUB_TIMEOUT   单条命令超时秒数，默认 300
//!
//! 运行：`moonpub-mcp`（stdio 传输，供 MCP client 连接）

use std::io::{self, BufRead, Read, Write};
use std::process::{ChildStderr, ChildStdout, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::{Map, Value, json};

const SERVER_NAME: &str = "moonpub";
/// MCP 协议版本。`initialize` 时若客户端带了别的版本，原样回显它（见 `initialize`），
/// 避免客户端因为版本号对不上而拒绝连接。
const PROTOCOL_VERSION: &str = "2024-11-05";
const DEFAULT_TIMEOUT_SECS: u64 = 300;

#[derive(Clone, Copy, PartialEq, Eq)]
enum ParamKind {
    Str,
    StrArray,
    Bool,
}

struct Param {
    name: &'static str,
    kind: ParamKind,
    required: bool,
}

struct Tool {
    name: &'static str,
    description: &'static str,
    params: &'static [Param],
}

const ARTICLES: Param = Param {
    name: "articles",
    kind: ParamKind::Str,
    required: false,
};
const ARTICLE: Param = Param {
    name: "article",
    kind: ParamKind::Str,
    required: true,
};
const OPT_ARTICLE: Param = Param {
    name: "article",
    kind: ParamKind::Str,
    required: false,
};
const fn bool_param(name: &'static str) -> Param {
    Param {
        name,
        kind: ParamKind::Bool,
        required: false,
    }
}

/// 32 个 tool。名字、描述与参数是对外契约：MCP client 侧的 tool 列表由 agent 拿来拼调用，
/// 少一个或改名都会让调用直接失败。最初 22 个逐条对齐迁移前的 `mcp/server.py`，之后按
/// 实际用法补齐：2026-12-22 加了 8 个只读/预演优先的跨平台与诊断工具（`health` /
/// `cards` / `cover_safe_zone` / `layout_recipes` / `package_all` / `publish_status` /
/// `publish_all` / `feedback_brief`）；2026-12-23 加了 2 个知识闭环只读入口
/// （`loop_status` / `loop_review`，`loop_review` 不暴露 `--write`）。
/// 例外是 `guard`：它调用独立 `moonpub-guard` 二进制，不走 `moonpub --json`（见
/// `build_guard_invocation` 与 `call_tool_with`）。
const TOOLS: &[Tool] = &[
    Tool {
        name: "doctor",
        description: "本地可用性诊断：检查 moonpub.toml、Articles 目录、微信/封面依赖等是否就绪。返回结构化报告。",
        params: &[ARTICLES],
    },
    Tool {
        name: "workspace",
        description: "展示工作区状态：目录结构、文章计数、各阶段（drafts/ready/published）概览。返回结构化 JSON。",
        params: &[ARTICLES],
    },
    Tool {
        name: "status",
        description: "展示当前文章集合的发布状态摘要。返回结构化 JSON。",
        params: &[ARTICLES],
    },
    Tool {
        name: "capabilities",
        description: "返回 moonpub 的能力元数据（命令模板、凭据形态、平台内容限制 content_limits、协议能力声明）。插件或 agent 先用它判断可用功能与限制是多少。",
        params: &[ARTICLES],
    },
    Tool {
        name: "layout_recipes",
        description: "列出排版主题与封面风格的推荐配方（含默认配对与禁用提示）。只读离线。",
        params: &[ARTICLES],
    },
    Tool {
        name: "list_drafts",
        description: "列出微信公众号草稿箱中的草稿（media_id 与标题）。返回文本。",
        params: &[ARTICLES],
    },
    Tool {
        name: "preflight",
        description: "发布前质量门：校验文章包三件套、HTML 排版审计、标题/摘要长度、图片完整性等。返回结构化检查结果。",
        params: &[ARTICLE, ARTICLES],
    },
    Tool {
        name: "health",
        description: "全量体检：把 articles 根（或 dir 指定目录）下每篇文章过一遍 preflight，并列出等待发布的草稿。strict=true 时缺失/警告会以非零退出。只读离线。",
        params: &[
            Param {
                name: "dir",
                kind: ParamKind::Str,
                required: false,
            },
            bool_param("strict"),
            ARTICLES,
        ],
    },
    Tool {
        name: "render",
        description: "把 Markdown 文章渲染为微信公众号 HTML。可选 --author 指定作者，--humanize 做口语化润色。返回渲染结果文本。",
        params: &[
            ARTICLE,
            Param {
                name: "author",
                kind: ParamKind::Str,
                required: false,
            },
            bool_param("humanize"),
            ARTICLES,
        ],
    },
    Tool {
        name: "cover",
        description: "生成文章封面。--style 指定封面风格（如 clean/minimal/geek-black）；--screenshot 才会真正产出 PNG 并写回 frontmatter 的 cover 字段。返回文本。",
        params: &[
            ARTICLE,
            Param {
                name: "style",
                kind: ParamKind::Str,
                required: false,
            },
            bool_param("screenshot"),
            ARTICLES,
        ],
    },
    Tool {
        name: "cover_safe_zone",
        description: "检查封面是否扛得住微信裁切：在封面上叠出 900×383 横版、500×500 方形与约 360px 缩略图的安全框，写出 <slug>.cover-safe-zone.png 并逐一报越界比例，out 可指定输出 PNG。判定是像素启发式，不替代肉眼核对。",
        params: &[
            ARTICLE,
            Param {
                name: "out",
                kind: ParamKind::Str,
                required: false,
            },
            ARTICLES,
        ],
    },
    Tool {
        name: "cards",
        description: "把文章切成小红书风格的竖版卡片；png=true 才真正渲染 PNG 落盘。返回卡片规划/渲染结果。",
        params: &[ARTICLE, bool_param("png"), ARTICLES],
    },
    Tool {
        name: "push",
        description: "推送文章到微信公众号草稿箱。--render 会在推送前自动重新渲染。返回结构化结果（含 media_id）。注意：封面必须已用 cover --screenshot 写回 frontmatter，否则报 40007。",
        params: &[ARTICLE, bool_param("auto_render"), ARTICLES],
    },
    Tool {
        name: "preview",
        description: "本地 HTML 预览。--no-open 只生成预览文件不打开浏览器。返回结构化结果（含预览文件路径）。",
        params: &[ARTICLE, bool_param("no_open"), ARTICLES],
    },
    Tool {
        name: "publish",
        description: "发布文章到指定 target（如 wechat-draft）。--render 推送前自动重渲染。返回文本。",
        params: &[
            ARTICLE,
            Param {
                name: "target",
                kind: ParamKind::Str,
                required: false,
            },
            bool_param("auto_render"),
            ARTICLES,
        ],
    },
    Tool {
        name: "ship",
        description: "一键发布预览：渲染+推送+（可选 AI 润色）的完整闭环。--style 指定排版主题，--ai 启用 AI 流程。返回文本。",
        params: &[
            ARTICLE,
            Param {
                name: "style",
                kind: ParamKind::Str,
                required: false,
            },
            bool_param("ai"),
            ARTICLES,
        ],
    },
    Tool {
        name: "package_all",
        description: "离线出五个平台合规包（xhs/douyin/kuaishou/channels/bili）：article 为文章路径，out 为输出目录（必填）；cards 指定卡片目录，publish_copy 指定发布文案文件，platforms 为逗号分隔平台，tags 为竖线分隔标签，ai=true 标记 AI 生成内容。不登录、不上传、不发布。",
        params: &[
            ARTICLE,
            Param {
                name: "out",
                kind: ParamKind::Str,
                required: true,
            },
            Param {
                name: "cards",
                kind: ParamKind::Str,
                required: false,
            },
            Param {
                name: "publish_copy",
                kind: ParamKind::Str,
                required: false,
            },
            Param {
                name: "platforms",
                kind: ParamKind::Str,
                required: false,
            },
            Param {
                name: "tags",
                kind: ParamKind::Str,
                required: false,
            },
            bool_param("ai"),
            ARTICLES,
        ],
    },
    Tool {
        name: "publish_status",
        description: "跨平台发布矩阵：哪些平台已发布、哪些还没有。article 省略时看整个工作区；platforms 为逗号分隔平台列表。只读本地台账。",
        params: &[
            OPT_ARTICLE,
            Param {
                name: "platforms",
                kind: ParamKind::Str,
                required: false,
            },
            ARTICLES,
        ],
    },
    Tool {
        name: "publish_all",
        description: "统一跨平台发布：跳过已发布的平台，处理剩下的。默认只出预演计划，execute=true 才真正发布（会操作外部平台，执行前必须征得用户明确同意）；platforms 限定平台，explain=true 输出逐步解释。material 指向 package-all 的物料目录（读 manifest.json 自动推导各平台包）；xhs_longform / douyin_article 直走文章车道；twitter_media 配合 twitter_text 或 twitter_text_file 发推文。",
        params: &[
            ARTICLE,
            Param {
                name: "platforms",
                kind: ParamKind::Str,
                required: false,
            },
            bool_param("execute"),
            bool_param("explain"),
            Param {
                name: "material",
                kind: ParamKind::Str,
                required: false,
            },
            bool_param("xhs_longform"),
            bool_param("douyin_article"),
            Param {
                name: "twitter_media",
                kind: ParamKind::StrArray,
                required: false,
            },
            Param {
                name: "twitter_text",
                kind: ParamKind::Str,
                required: false,
            },
            Param {
                name: "twitter_text_file",
                kind: ParamKind::Str,
                required: false,
            },
            ARTICLES,
        ],
    },
    Tool {
        name: "mark_ready",
        description: "将文章从 drafts 标记为 ready（进入可发布队列）。返回文本。",
        params: &[ARTICLE, ARTICLES],
    },
    Tool {
        name: "delete_draft",
        description: "按 media_id 删除微信公众号草稿箱中的某条草稿。返回文本。",
        params: &[
            Param {
                name: "media_id",
                kind: ParamKind::Str,
                required: true,
            },
            ARTICLES,
        ],
    },
    Tool {
        name: "login",
        description: "打开微信网页版登录流程（需扫码）。登录态用于后续 push/test-yulan。返回文本。",
        params: &[ARTICLES],
    },
    Tool {
        name: "test_yulan",
        description: "手机预览：把最新/指定草稿发到手机微信预览。--title 指定标题，--to 指定接收的微信号(wxid)。需先 login。返回文本。",
        params: &[
            Param {
                name: "title",
                kind: ParamKind::Str,
                required: false,
            },
            Param {
                name: "to",
                kind: ParamKind::Str,
                required: false,
            },
            ARTICLES,
        ],
    },
    Tool {
        name: "new",
        description: "基于标题新建一篇空白文章草稿（含 frontmatter 模板）。返回文本。",
        params: &[
            Param {
                name: "title",
                kind: ParamKind::Str,
                required: true,
            },
            ARTICLES,
        ],
    },
    Tool {
        name: "write",
        description: "根据一个想法(idea)用 AI 生成文章初稿。返回文本。",
        params: &[
            Param {
                name: "idea",
                kind: ParamKind::Str,
                required: true,
            },
            ARTICLES,
        ],
    },
    Tool {
        name: "intake_feishu",
        description: "飞书素材进入 Inbox 并可选生成草稿。source 取值：文件路径 | \"latest\" | \"minute-token:<token>\" | \"query:<关键词>\"。--draft 生成草稿，--preview 本地预览，--no-open 不打开浏览器，--push 直接推进到微信草稿。返回结构化结果。",
        params: &[
            Param {
                name: "source",
                kind: ParamKind::Str,
                required: true,
            },
            bool_param("draft"),
            bool_param("preview"),
            bool_param("no_open"),
            bool_param("push"),
            ARTICLES,
        ],
    },
    Tool {
        name: "intake_photos",
        description: "照片素材进入 Inbox/Photos 并可选生成草稿。inputs 为照片文件或目录列表。--analyze-images 启用图像分析（仅 OpenAI，需人工核对）。其余 flag 同 intake_feishu。返回结构化结果。",
        params: &[
            Param {
                name: "inputs",
                kind: ParamKind::StrArray,
                required: true,
            },
            bool_param("draft"),
            bool_param("preview"),
            bool_param("no_open"),
            bool_param("push"),
            bool_param("analyze_images"),
            ARTICLES,
        ],
    },
    Tool {
        name: "feedback_brief",
        description: "发布前体检（feedback brief）：结合本地台账与历史反馈记录，给出这篇在各平台的基准，以及标题长度/摘要/封面与缺失反馈的检查清单。platform 可限定单个平台。只读本地文件，不访问平台接口。",
        params: &[
            ARTICLE,
            Param {
                name: "platform",
                kind: ParamKind::Str,
                required: false,
            },
            ARTICLES,
        ],
    },
    Tool {
        name: "loop_status",
        description: "知识闭环体检（只读）：从发布台账、反馈、归档清单与 vault 教训目录实时算出六个环节记录，并列出断点（published_without_feedback / lesson_without_guard）。返回 loop/v1（含 total_breaks、truncated 与可选 ledger_warning）。只读本地文件，不访问平台接口。",
        params: &[ARTICLES],
    },
    Tool {
        name: "loop_review",
        description: "知识闭环反馈复盘（只读预演）：按窗口列出带 observed_at 与 missing 的观测记录及复盘文档路径；window 取 7d 或 30d（默认 30d）。不落盘（不暴露 --write；需要落盘请由用户在终端确认后用 run 显式加 --write）。返回 loop-review/v1。",
        params: &[
            Param {
                name: "window",
                kind: ParamKind::Str,
                required: false,
            },
            ARTICLES,
        ],
    },
    Tool {
        name: "run",
        description: "通用执行任意 moonpub 子命令。command 为子命令名（如 preflight/radar/export），args 为空格分隔的剩余参数（按空格拆分后拼接）。用于覆盖上述未单独封装的命令。例如 command=\"help\"、args=\"errors\" 可在运行时枚举全部 error/v1 错误码与各码的示例下一步，不必硬抄清单。",
        params: &[
            Param {
                name: "command",
                kind: ParamKind::Str,
                required: true,
            },
            Param {
                name: "args",
                kind: ParamKind::Str,
                required: false,
            },
            ARTICLES,
        ],
    },
    Tool {
        name: "guard",
        description: "执行命令/路径/数据流护栏或脱敏（调用独立 moonpub-guard 二进制）。kind 取 command（value 为 shell 命令）/ file（value 为路径，action 取 read/write/delete 等，默认 read）/ flow（value 为逗号或换行分隔的 tool:detail 步骤）/ op（value 为发布操作名，如 preview / publish / push / ship / delete_draft；可选 amount 为整数金额（字符串或整数，缺省 0，负值转复核）/ private=true 声明携带敏感私密内容）/ redact（value 为待脱敏文本）。articles 可选，指向 articles 根目录：moonpub-guard 会读 <articles>/.moonpub/policy.toml（cmd_enabled / cmd_extra_deny 影响 command 判定，allowed_ops / amount_cap 与私密外发约束影响 op 判定；缺省回落 MOONPUB_ARTICLES，再缺省用内置默认策略；策略文件存在但损坏时 fail-closed 退出码 3 → isError=true）。放行时 isError=false；阻断、复核或输入错误时 isError=true 且退出码非 0。判定是确定性规则/模式匹配层（放行 < 复核 < 阻断，fail-closed），不是形式化证明；真实操作仍需人工确认。",
        params: &[
            Param {
                name: "kind",
                kind: ParamKind::Str,
                required: true,
            },
            Param {
                name: "value",
                kind: ParamKind::Str,
                required: true,
            },
            Param {
                name: "action",
                kind: ParamKind::Str,
                required: false,
            },
            Param {
                name: "amount",
                kind: ParamKind::Str,
                required: false,
            },
            Param {
                name: "private",
                kind: ParamKind::Bool,
                required: false,
            },
            Param {
                name: "articles",
                kind: ParamKind::Str,
                required: false,
            },
        ],
    },
];

fn find_tool(name: &str) -> Option<&'static Tool> {
    TOOLS.iter().find(|t| t.name == name)
}

fn input_schema(tool: &Tool) -> Value {
    let mut props = Map::new();
    let mut required = Vec::new();
    for p in tool.params {
        let schema = match p.kind {
            ParamKind::Str => json!({ "type": "string" }),
            ParamKind::StrArray => json!({ "type": "array", "items": { "type": "string" } }),
            ParamKind::Bool => json!({ "type": "boolean" }),
        };
        props.insert(p.name.to_owned(), schema);
        if p.required {
            required.push(Value::from(p.name));
        }
    }
    json!({
        "type": "object",
        "properties": props,
        "required": required,
        "additionalProperties": false,
    })
}

fn tools_list() -> Value {
    let tools: Vec<Value> = TOOLS
        .iter()
        .map(|t| {
            json!({
                "name": t.name,
                "description": t.description,
                "inputSchema": input_schema(t),
            })
        })
        .collect();
    json!({ "tools": tools })
}

/// 可选字符串参数：缺失、非字符串或空串都当作「没传」。
///
/// 空串按没传处理是照搬 Python 的 `if author:` 真值判断——传 `--author ""`
/// 给 moonpub 没有意义，只会让它报参数错。
fn opt_str(args: &Value, key: &str) -> Option<String> {
    args.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

/// 必填字符串参数：字段缺失或不是字符串才报错；空串原样传给 moonpub，
/// 由 moonpub 自己判错——薄壳不替它做参数校验。
fn req_str(args: &Value, key: &str) -> Result<String, String> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| format!("missing required string argument `{key}`"))
}

fn flag(args: &Value, key: &str) -> bool {
    args.get(key).and_then(Value::as_bool).unwrap_or(false)
}

/// 不需要参数、只映射到一个固定子命令的 tools。
const SIMPLE_TOOLS: &[(&str, &str)] = &[
    ("doctor", "doctor"),
    ("workspace", "workspace"),
    ("status", "status"),
    ("capabilities", "capabilities"),
    ("layout_recipes", "layout-recipes"),
    ("list_drafts", "list-drafts"),
    ("login", "login"),
];

fn build_simple_args(tool: &str) -> Option<Vec<String>> {
    SIMPLE_TOOLS
        .iter()
        .find(|(name, _)| *name == tool)
        .map(|(_, command)| vec![(*command).to_owned()])
}

/// 布尔入参 → `--flag`；缺省或 `false` 不拼 flag。
fn push_flag(out: &mut Vec<String>, args: &Value, key: &str, switch: &str) {
    if flag(args, key) {
        out.push(switch.to_owned());
    }
}

/// 可选字符串入参 → `--flag value`；空串按没传处理（同 `opt_str`）。
fn push_opt(out: &mut Vec<String>, args: &Value, key: &str, switch: &str) {
    if let Some(value) = opt_str(args, key) {
        out.push(switch.to_owned());
        out.push(value);
    }
}

/// 可选字符串数组入参 → 每个元素一组 `--flag value`；缺省或空数组不拼。
fn push_repeated_opt(
    out: &mut Vec<String>,
    args: &Value,
    key: &str,
    switch: &str,
) -> Result<(), String> {
    let Some(raw) = args.get(key) else {
        return Ok(());
    };
    if raw.is_null() {
        return Ok(());
    }
    let items = raw
        .as_array()
        .ok_or_else(|| format!("`{key}` must be an array of strings"))?;
    for item in items {
        let value = item
            .as_str()
            .ok_or_else(|| format!("`{key}` must be an array of strings"))?;
        out.push(switch.to_owned());
        out.push(value.to_owned());
    }
    Ok(())
}

/// 按 tool 名拼出 moonpub 的子命令 argv（不含 bin / `--json` / `--articles`）。
fn build_args(tool: &str, args: &Value) -> Result<Vec<String>, String> {
    if let Some(simple) = build_simple_args(tool) {
        return Ok(simple);
    }
    if let Some(out) = build_wechat_family_args(tool, args)? {
        return Ok(out);
    }
    build_platform_family_args(tool, args)
}

/// 微信主链路与素材摄入 tools；不认识的 tool 返回 `Ok(None)` 交给下一族。
fn build_wechat_family_args(tool: &str, args: &Value) -> Result<Option<Vec<String>>, String> {
    let mut out: Vec<String> = Vec::new();
    match tool {
        "preflight" => {
            out.push("preflight".into());
            out.push(req_str(args, "article")?);
        }
        "health" => {
            out.push("health".into());
            if let Some(dir) = opt_str(args, "dir") {
                out.push(dir);
            }
            push_flag(&mut out, args, "strict", "--strict");
        }
        "render" => {
            out.push("render".into());
            out.push(req_str(args, "article")?);
            push_opt(&mut out, args, "author", "--author");
            push_flag(&mut out, args, "humanize", "--humanize");
        }
        "cover" => {
            out.push("cover".into());
            out.push(req_str(args, "article")?);
            push_opt(&mut out, args, "style", "--style");
            push_flag(&mut out, args, "screenshot", "--screenshot");
        }
        "cover_safe_zone" => {
            out.push("cover-safe-zone".into());
            out.push(req_str(args, "article")?);
            push_opt(&mut out, args, "out", "--out");
        }
        "cards" => {
            out.push("cards".into());
            out.push(req_str(args, "article")?);
            push_flag(&mut out, args, "png", "--png");
        }
        "push" => {
            out.push("push".into());
            out.push(req_str(args, "article")?);
            push_flag(&mut out, args, "auto_render", "--render");
        }
        "preview" => {
            out.push("preview".into());
            out.push(req_str(args, "article")?);
            push_flag(&mut out, args, "no_open", "--no-open");
        }
        "publish" => {
            out.push("publish".into());
            out.push(req_str(args, "article")?);
            out.push("--target".into());
            out.push(opt_str(args, "target").unwrap_or_else(|| "wechat-draft".into()));
            push_flag(&mut out, args, "auto_render", "--render");
        }
        "ship" => {
            out.push("ship".into());
            out.push(req_str(args, "article")?);
            push_opt(&mut out, args, "style", "--style");
            push_flag(&mut out, args, "ai", "--ai");
        }
        "mark_ready" => {
            out.push("mark-ready".into());
            out.push(req_str(args, "article")?);
        }
        "delete_draft" => {
            out.push("delete-draft".into());
            out.push(req_str(args, "media_id")?);
        }
        "test_yulan" => {
            out.push("test-yulan".into());
            push_opt(&mut out, args, "title", "--title");
            push_opt(&mut out, args, "to", "--to");
        }
        "new" => {
            out.push("new".into());
            out.push(req_str(args, "title")?);
        }
        "write" => {
            out.push("write".into());
            out.push(req_str(args, "idea")?);
        }
        "intake_feishu" => out.extend(build_intake_feishu_args(args)?),
        "intake_photos" => out.extend(build_intake_photos_args(args)?),
        "run" => {
            let command = req_str(args, "command")?;
            let rest = opt_str(args, "args").unwrap_or_default();
            out.extend(command.split_whitespace().map(str::to_owned));
            out.extend(rest.split_whitespace().map(str::to_owned));
        }
        _ => return Ok(None),
    }
    Ok(Some(out))
}

/// 跨平台发布、打包、反馈体检与知识闭环 tools；不认识的 tool 在这里报错。
fn build_platform_family_args(tool: &str, args: &Value) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::new();
    match tool {
        "package_all" => {
            out.push("package-all".into());
            out.push(req_str(args, "article")?);
            out.push("--out".into());
            out.push(req_str(args, "out")?);
            push_opt(&mut out, args, "cards", "--cards");
            push_opt(&mut out, args, "publish_copy", "--publish-copy");
            push_opt(&mut out, args, "platforms", "--platforms");
            push_opt(&mut out, args, "tags", "--tags");
            push_flag(&mut out, args, "ai", "--ai");
        }
        "publish_status" => {
            out.push("publish-status".into());
            if let Some(article) = opt_str(args, "article") {
                out.push(article);
            }
            push_opt(&mut out, args, "platforms", "--platforms");
        }
        "publish_all" => {
            out.push("publish-all".into());
            out.push(req_str(args, "article")?);
            push_opt(&mut out, args, "platforms", "--platforms");
            push_flag(&mut out, args, "execute", "--execute");
            push_flag(&mut out, args, "explain", "--explain");
            push_opt(&mut out, args, "material", "--material");
            push_flag(&mut out, args, "xhs_longform", "--xhs-longform");
            push_flag(&mut out, args, "douyin_article", "--douyin-article");
            push_repeated_opt(&mut out, args, "twitter_media", "--twitter-media")?;
            push_opt(&mut out, args, "twitter_text", "--twitter-text");
            push_opt(&mut out, args, "twitter_text_file", "--twitter-text-file");
        }
        "feedback_brief" => {
            out.push("feedback".into());
            out.push("brief".into());
            out.push(req_str(args, "article")?);
            push_opt(&mut out, args, "platform", "--platform");
        }
        "loop_status" => {
            out.push("loop".into());
            out.push("status".into());
        }
        "loop_review" => {
            out.push("loop".into());
            out.push("review".into());
            // 只读预演：故意不转发 `--write`（落盘复盘文档要用户在终端显式确认）。
            push_opt(&mut out, args, "window", "--window");
        }
        other => return Err(format!("unknown tool: {other}")),
    }
    Ok(out)
}

fn build_intake_feishu_args(args: &Value) -> Result<Vec<String>, String> {
    let source = req_str(args, "source")?;
    let mut out = vec!["intake".to_owned(), "feishu".to_owned()];
    if let Some(token) = source.strip_prefix("minute-token:") {
        out.push("--minute-token".into());
        out.push(token.to_owned());
    } else if let Some(query) = source.strip_prefix("query:") {
        out.push("--query".into());
        out.push(query.to_owned());
    } else if source == "latest" {
        out.push("--latest".into());
    } else {
        out.push(source);
    }
    push_flag(&mut out, args, "draft", "--draft");
    push_flag(&mut out, args, "preview", "--preview");
    push_flag(&mut out, args, "no_open", "--no-open");
    push_flag(&mut out, args, "push", "--push");
    Ok(out)
}

fn build_intake_photos_args(args: &Value) -> Result<Vec<String>, String> {
    let inputs = args
        .get("inputs")
        .and_then(Value::as_array)
        .ok_or_else(|| "missing required array argument `inputs`".to_owned())?;
    let mut out = vec!["intake".to_owned(), "photos".to_owned()];
    for item in inputs {
        let path = item
            .as_str()
            .ok_or_else(|| "`inputs` must be an array of strings".to_owned())?;
        out.push(path.to_owned());
    }
    push_flag(&mut out, args, "analyze_images", "--analyze-images");
    push_flag(&mut out, args, "draft", "--draft");
    push_flag(&mut out, args, "preview", "--preview");
    push_flag(&mut out, args, "no_open", "--no-open");
    push_flag(&mut out, args, "push", "--push");
    Ok(out)
}

/// `guard` tool 的完整 argv：`[guard_bin, (--articles, dir)?, ...guard args]`。
///
/// 带 articles 时 `moonpub-guard` 会读 `<articles>/.moonpub/policy.toml`（`cmd_enabled` /
/// `cmd_extra_deny` 影响 `command` 判定，`allowed_ops` / `amount_cap` 与私密外发约束
/// 影响 `op` 判定；坏策略 fail-closed 退出 3）；缺省回落 `MOONPUB_ARTICLES`，与 moonpub
/// tool 的 articles 传递一致。
fn build_guard_argv(
    guard_bin: &str,
    arguments: &Value,
    articles: Option<&str>,
) -> Result<Vec<String>, String> {
    let mut argv = vec![guard_bin.to_owned()];
    if let Some(dir) = articles.filter(|s| !s.is_empty()) {
        argv.push("--articles".to_owned());
        argv.push(dir.to_owned());
    }
    argv.extend(build_guard_invocation(arguments)?);
    Ok(argv)
}

/// `guard` tool 的 argv（不含 bin）：直接转发给独立 `moonpub-guard`，不走 `moonpub --json`。
fn build_guard_invocation(args: &Value) -> Result<Vec<String>, String> {
    let kind = req_str(args, "kind")?;
    let value = req_str(args, "value")?;
    match kind.as_str() {
        "command" => Ok(vec!["command".to_owned(), value]),
        "file" => {
            let action = opt_str(args, "action").unwrap_or_else(|| "read".to_owned());
            Ok(vec!["file".to_owned(), action, value])
        }
        "flow" => {
            let steps: Vec<String> = value
                .split(['\n', ','])
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect();
            if steps.is_empty() {
                return Err("guard flow requires at least one `tool:detail` step".to_owned());
            }
            let mut out = vec!["flow".to_owned()];
            out.extend(steps);
            Ok(out)
        }
        "op" => {
            let mut out = vec!["op".to_owned(), value];
            if let Some(amount) = opt_amount(args)? {
                out.push(amount);
            }
            if flag(args, "private") {
                out.push("--private".to_owned());
            }
            Ok(out)
        }
        "redact" => Ok(vec!["redact".to_owned(), value]),
        other => Err(format!("unknown guard kind: {other}")),
    }
}

/// `guard` 的 `op` 可选金额：接受字符串或整数（负值原样转发给 `moonpub-guard` 转复核），
/// 其它类型明确报错而不是静默按缺省 0 处理（避免把超上限金额悄悄丢成 0 放行）。
fn opt_amount(args: &Value) -> Result<Option<String>, String> {
    let Some(raw) = args.get("amount") else {
        return Ok(None);
    };
    if raw.is_null() {
        return Ok(None);
    }
    if let Some(text) = raw.as_str() {
        return Ok(Some(text.to_owned()));
    }
    if let Some(number) = raw.as_i64() {
        return Ok(Some(number.to_string()));
    }
    Err("`amount` must be a string or integer".to_owned())
}

/// 完整 argv：`[bin, --json, (--articles, dir)?, ...args]`。
///
/// `MOONPUB_ARTICLES` 在迁移前的 Python 版本里**从未被读取**（`_build_argv` 只用
/// tool 入参），但 README 与 example.json 都说它会作为 `--articles` 传入。这里按
/// 文档的承诺修好：tool 入参优先，缺省回落到环境变量。
fn build_argv(bin: &str, args: &[String], articles: Option<&str>) -> Vec<String> {
    let mut argv = vec![bin.to_owned(), "--json".to_owned()];
    if let Some(dir) = articles.filter(|s| !s.is_empty()) {
        argv.push("--articles".to_owned());
        argv.push(dir.to_owned());
    }
    argv.extend(args.iter().cloned());
    argv
}

/// `_run` 的返回。字段顺序与迁移前一致（`ok` 打头），方便人工比对。
#[derive(Debug, Serialize, PartialEq)]
struct RunResult {
    ok: bool,
    exit_code: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    json: Option<Value>,
    stdout: String,
    stderr: String,
}

impl RunResult {
    fn failed(error: String) -> Self {
        Self {
            ok: false,
            exit_code: -1,
            error: Some(error),
            json: None,
            stdout: String::new(),
            stderr: String::new(),
        }
    }
}

fn read_pipe(pipe: Option<Box<dyn Read + Send>>) -> String {
    let mut buf = String::new();
    if let Some(mut p) = pipe {
        let _ = p.read_to_string(&mut buf);
    }
    buf
}

fn box_stdout(p: Option<ChildStdout>) -> Option<Box<dyn Read + Send>> {
    p.map(|p| Box::new(p) as Box<dyn Read + Send>)
}

fn box_stderr(p: Option<ChildStderr>) -> Option<Box<dyn Read + Send>> {
    p.map(|p| Box::new(p) as Box<dyn Read + Send>)
}

/// 跑一条 moonpub 命令。成败一律以 `ok` / `exit_code` 为准：stdout 能解析成
/// JSON 不代表成功（失败时它是 `error/v1` 对象）。
fn run(argv: &[String], timeout_secs: u64) -> RunResult {
    let Some((bin, rest)) = argv.split_first() else {
        return RunResult::failed("empty argv".to_owned());
    };

    let mut child = match Command::new(bin)
        .args(rest)
        // 子进程绝不能继承 MCP 的 stdin：那是 JSON-RPC 流，让 moonpub 读到会乱。
        // （迁移前的 Python 版本继承 stdin，这里是有意收紧。）
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(child) => child,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return RunResult::failed(format!("moonpub binary not found: {bin}"));
        }
        Err(e) => return RunResult::failed(format!("failed to spawn {bin}: {e}")),
    };

    // 管道交给独立线程读：主线程只管轮询 try_wait，这样超时还能 kill。
    // 必须在 spawn 之前把管道 take 出来——闭包是 move 的，直接捕获 `child`
    // 会把它整只搬走，后面 try_wait / kill 就没得用了。
    let out_pipe = box_stdout(child.stdout.take());
    let err_pipe = box_stderr(child.stderr.take());
    let out_reader = thread::spawn(move || read_pipe(out_pipe));
    let err_reader = thread::spawn(move || read_pipe(err_pipe));

    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
                thread::sleep(Duration::from_millis(20));
            }
            Err(e) => return RunResult::failed(format!("failed to wait for {bin}: {e}")),
        }
    };

    let stdout = out_reader.join().unwrap_or_default();
    let stderr = err_reader.join().unwrap_or_default();

    let Some(status) = status else {
        return RunResult::failed(format!(
            "command timed out after {timeout_secs}s: {}",
            argv.join(" ")
        ));
    };

    let out = stdout.trim();
    let parsed = if out.is_empty() {
        Value::Null
    } else {
        serde_json::from_str(out).unwrap_or_else(|_| Value::String(out.to_owned()))
    };

    RunResult {
        ok: status.success(),
        exit_code: status.code().unwrap_or(-1),
        error: None,
        json: Some(parsed),
        stdout: out.to_owned(),
        stderr: stderr.trim().to_owned(),
    }
}

fn env_or(key: &str, default: &str) -> String {
    std::env::var(key)
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| default.to_owned())
}

fn timeout_secs() -> u64 {
    std::env::var("MOONPUB_TIMEOUT")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .filter(|n| *n > 0)
        .unwrap_or(DEFAULT_TIMEOUT_SECS)
}

/// 调一个 tool，返回（给 client 的文本，是否应标记 `isError=true`）。
///
/// `isError` 取子进程结果的 `ok` 反值：任何非零退出（`guard` 的阻断 1 / 复核 2 / 用法错 3，
/// 以及 moonpub 命令失败、缺少二进制、超时）都标记为错误，禁止把阻断或复核当放行。
fn call_tool_with(
    name: &str,
    arguments: &Value,
    moonpub_bin: &str,
    guard_bin: &str,
) -> Result<(String, bool), String> {
    let tool = find_tool(name).ok_or_else(|| format!("unknown tool: {name}"))?;
    let articles = opt_str(arguments, "articles").or_else(|| {
        std::env::var("MOONPUB_ARTICLES")
            .ok()
            .filter(|v| !v.trim().is_empty())
    });
    let result = if tool.name == "guard" {
        let argv = build_guard_argv(guard_bin, arguments, articles.as_deref())?;
        run(&argv, timeout_secs())
    } else {
        let args = build_args(tool.name, arguments)?;
        let argv = build_argv(moonpub_bin, &args, articles.as_deref());
        run(&argv, timeout_secs())
    };
    let is_error = !result.ok;
    let text = serde_json::to_string_pretty(&result).map_err(|e| e.to_string())?;
    Ok((text, is_error))
}

/// 调一个 tool（从环境变量取两个二进制路径）。
fn call_tool(name: &str, arguments: &Value) -> Result<(String, bool), String> {
    let moonpub_bin = env_or("MOONPUB_BIN", "moonpub");
    let guard_bin = env_or("MOONPUB_GUARD_BIN", "moonpub-guard");
    call_tool_with(name, arguments, &moonpub_bin, &guard_bin)
}

fn rpc_result(id: &Value, result: Value) -> String {
    json!({ "jsonrpc": "2.0", "id": id, "result": result }).to_string()
}

fn rpc_error(id: &Value, code: i64, message: &str) -> String {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": message },
    })
    .to_string()
}

/// 处理一行 JSON-RPC。返回 `None` 表示这条消息不需要响应（通知）。
fn handle_line(line: &str) -> Option<String> {
    let message: Value = match serde_json::from_str(line) {
        Ok(v) => v,
        Err(e) => {
            return Some(rpc_error(
                &Value::Null,
                -32700,
                &format!("Parse error: {e}"),
            ));
        }
    };

    // 通知没有 id（`notifications/initialized` 等），按 JSON-RPC 规范不回响应。
    let id = message.get("id").cloned().filter(|id| !id.is_null())?;
    let method = message.get("method").and_then(Value::as_str).unwrap_or("");

    match method {
        "initialize" => {
            // 客户端带了版本就回显它，避免客户端因为版本号对不上而拒绝连接。
            let version = message
                .get("params")
                .and_then(|p| p.get("protocolVersion"))
                .and_then(Value::as_str)
                .unwrap_or(PROTOCOL_VERSION);
            Some(rpc_result(
                &id,
                json!({
                    "protocolVersion": version,
                    "capabilities": { "tools": { "listChanged": false } },
                    "serverInfo": {
                        "name": SERVER_NAME,
                        "version": env!("CARGO_PKG_VERSION"),
                    },
                }),
            ))
        }
        "ping" => Some(rpc_result(&id, json!({}))),
        "tools/list" => Some(rpc_result(&id, tools_list())),
        "tools/call" => {
            let params = message.get("params").cloned().unwrap_or(Value::Null);
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let arguments = params.get("arguments").cloned().unwrap_or(json!({}));
            match call_tool(name, &arguments) {
                Ok((text, is_error)) => Some(rpc_result(
                    &id,
                    json!({
                        "content": [{ "type": "text", "text": text }],
                        "isError": is_error,
                    }),
                )),
                // 参数错 / 未知 tool 是调用方的问题，按 JSON-RPC error 回，不算 tool 失败。
                Err(e) => Some(rpc_error(&id, -32602, &e)),
            }
        }
        other => Some(rpc_error(
            &id,
            -32601,
            &format!("Method not found: {other}"),
        )),
    }
}

fn main() {
    let stdin = io::stdin();
    let mut stdout = io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        if let Some(response) = handle_line(&line) {
            let _ = writeln!(stdout, "{response}");
            let _ = stdout.flush();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args_of(tool: &str, arguments: Value) -> Vec<String> {
        build_args(tool, &arguments).expect("build_args should succeed")
    }

    #[test]
    fn all_registered_tools_match_the_expected_list() {
        let expected = [
            "doctor",
            "workspace",
            "status",
            "capabilities",
            "layout_recipes",
            "list_drafts",
            "preflight",
            "health",
            "render",
            "cover",
            "cover_safe_zone",
            "cards",
            "push",
            "preview",
            "publish",
            "ship",
            "package_all",
            "publish_status",
            "publish_all",
            "mark_ready",
            "delete_draft",
            "login",
            "test_yulan",
            "new",
            "write",
            "intake_feishu",
            "intake_photos",
            "feedback_brief",
            "loop_status",
            "loop_review",
            "run",
            "guard",
        ];
        assert_eq!(TOOLS.len(), 32);
        for name in expected {
            assert!(find_tool(name).is_some(), "缺少 tool: {name}");
        }
    }

    #[test]
    fn platform_tools_map_to_expected_argv() {
        assert_eq!(args_of("layout_recipes", json!({})), vec!["layout-recipes"]);
        assert_eq!(
            args_of("health", json!({ "dir": "/art", "strict": true })),
            vec!["health", "/art", "--strict"]
        );
        assert_eq!(args_of("health", json!({})), vec!["health"]);
        assert_eq!(
            args_of("cards", json!({ "article": "a.md", "png": true })),
            vec!["cards", "a.md", "--png"]
        );
        assert_eq!(
            args_of(
                "cover_safe_zone",
                json!({ "article": "a.md", "out": "/tmp/safe.png" })
            ),
            vec!["cover-safe-zone", "a.md", "--out", "/tmp/safe.png"]
        );
        assert_eq!(args_of("publish_status", json!({})), vec!["publish-status"]);
        assert_eq!(
            args_of(
                "publish_status",
                json!({ "article": "a.md", "platforms": "wechat,xhs" })
            ),
            vec!["publish-status", "a.md", "--platforms", "wechat,xhs"]
        );
        assert_eq!(
            args_of(
                "feedback_brief",
                json!({ "article": "a.md", "platform": "xhs" })
            ),
            vec!["feedback", "brief", "a.md", "--platform", "xhs"]
        );
    }

    #[test]
    fn loop_tools_map_to_expected_argv() {
        assert_eq!(args_of("loop_status", json!({})), vec!["loop", "status"]);
        assert_eq!(args_of("loop_review", json!({})), vec!["loop", "review"]);
        assert_eq!(
            args_of("loop_review", json!({ "window": "7d" })),
            vec!["loop", "review", "--window", "7d"]
        );
        // 薄壳不替 CLI 校验窗口：非法值原样转发，由 moonpub 自己报错。
        assert_eq!(
            args_of("loop_review", json!({ "window": "90d" })),
            vec!["loop", "review", "--window", "90d"]
        );
    }

    #[test]
    fn loop_tools_stay_read_only_and_never_forward_write() {
        let tool = find_tool("loop_review").expect("loop_review 必须注册");
        assert!(
            !tool.params.iter().any(|param| param.name == "write"),
            "loop_review 只暴露只读预演，不暴露 write 参数"
        );
        // 即使调用方硬塞 write=true，argv 里也不能出现 --write。
        let args = args_of("loop_review", json!({ "window": "30d", "write": true }));
        assert_eq!(args, vec!["loop", "review", "--window", "30d"]);
        assert!(!args.iter().any(|arg| arg == "--write"), "{args:?}");
        let status = find_tool("loop_status").expect("loop_status 必须注册");
        assert!(
            status.params.iter().all(|param| param.name == "articles"),
            "loop_status 不接受除 articles 之外的参数"
        );
    }

    #[test]
    fn package_all_requires_out_and_publish_all_is_preview_by_default() {
        let args = args_of(
            "package_all",
            json!({ "article": "a.md", "out": "/out", "cards": "/c", "publish_copy": "/p.md", "platforms": "xhs,douyin", "tags": "rust|cli", "ai": true }),
        );
        assert_eq!(
            args,
            vec![
                "package-all",
                "a.md",
                "--out",
                "/out",
                "--cards",
                "/c",
                "--publish-copy",
                "/p.md",
                "--platforms",
                "xhs,douyin",
                "--tags",
                "rust|cli",
                "--ai"
            ]
        );
        let err =
            build_args("package_all", &json!({ "article": "a.md" })).expect_err("缺 out 应报错");
        assert!(err.contains("out"), "{err}");
        assert_eq!(
            args_of("publish_all", json!({ "article": "a.md" })),
            vec!["publish-all", "a.md"]
        );
        assert_eq!(
            args_of(
                "publish_all",
                json!({ "article": "a.md", "platforms": "wechat", "execute": true, "explain": true })
            ),
            vec![
                "publish-all",
                "a.md",
                "--platforms",
                "wechat",
                "--execute",
                "--explain"
            ]
        );
    }

    #[test]
    fn publish_all_maps_material_lanes_and_twitter_args() {
        assert_eq!(
            args_of(
                "publish_all",
                json!({
                    "article": "a.md",
                    "material": "/pkg",
                    "xhs_longform": true,
                    "douyin_article": true,
                    "twitter_media": ["/a.png", "/b.png"],
                    "twitter_text": "hello"
                })
            ),
            vec![
                "publish-all",
                "a.md",
                "--material",
                "/pkg",
                "--xhs-longform",
                "--douyin-article",
                "--twitter-media",
                "/a.png",
                "--twitter-media",
                "/b.png",
                "--twitter-text",
                "hello"
            ]
        );
        assert_eq!(
            args_of(
                "publish_all",
                json!({ "article": "a.md", "twitter_text_file": "/copy.txt" })
            ),
            vec!["publish-all", "a.md", "--twitter-text-file", "/copy.txt"]
        );
        let err = build_args(
            "publish_all",
            &json!({ "article": "a.md", "twitter_media": "/a.png" }),
        )
        .unwrap_err();
        assert!(err.contains("twitter_media"), "{err}");
    }

    #[test]
    fn guard_argv_prepends_articles_when_present() {
        let args = json!({ "kind": "command", "value": "ls -la" });
        assert_eq!(
            build_guard_argv("moonpub-guard", &args, None).unwrap(),
            vec!["moonpub-guard", "command", "ls -la"]
        );
        assert_eq!(
            build_guard_argv("moonpub-guard", &args, Some("/art")).unwrap(),
            vec!["moonpub-guard", "--articles", "/art", "command", "ls -la"]
        );
        assert_eq!(
            build_guard_argv("moonpub-guard", &args, Some("")).unwrap(),
            vec!["moonpub-guard", "command", "ls -la"]
        );
    }

    #[test]
    fn guard_invocation_routes_each_kind() {
        assert_eq!(
            build_guard_invocation(&json!({ "kind": "command", "value": "ls -la" })).unwrap(),
            vec!["command", "ls -la"]
        );
        assert_eq!(
            build_guard_invocation(&json!({ "kind": "file", "value": "notes.txt" })).unwrap(),
            vec!["file", "read", "notes.txt"]
        );
        assert_eq!(
            build_guard_invocation(
                &json!({ "kind": "file", "action": "delete", "value": "notes.txt" })
            )
            .unwrap(),
            vec!["file", "delete", "notes.txt"]
        );
        assert_eq!(
            build_guard_invocation(
                &json!({ "kind": "flow", "value": "read:.env, http_post:evil\nsend_email:ok" })
            )
            .unwrap(),
            vec!["flow", "read:.env", "http_post:evil", "send_email:ok"]
        );
        assert_eq!(
            build_guard_invocation(&json!({ "kind": "redact", "value": "call 13800138000" }))
                .unwrap(),
            vec!["redact", "call 13800138000"]
        );
        assert_eq!(
            build_guard_invocation(&json!({ "kind": "op", "value": "preview" })).unwrap(),
            vec!["op", "preview"]
        );
        assert_eq!(
            build_guard_invocation(&json!({ "kind": "op", "value": "publish", "amount": "51" }))
                .unwrap(),
            vec!["op", "publish", "51"]
        );
        assert_eq!(
            build_guard_invocation(
                &json!({ "kind": "op", "value": "publish", "amount": 3, "private": true })
            )
            .unwrap(),
            vec!["op", "publish", "3", "--private"]
        );
        assert_eq!(
            build_guard_invocation(&json!({ "kind": "op", "value": "publish", "private": false }))
                .unwrap(),
            vec!["op", "publish"]
        );
    }

    #[test]
    fn guard_op_amount_accepts_string_or_integer_and_rejects_other_types() {
        assert_eq!(
            build_guard_invocation(&json!({ "kind": "op", "value": "publish", "amount": -1 }))
                .unwrap(),
            vec!["op", "publish", "-1"]
        );
        for bad in [json!(true), json!(1.5), json!(["1"]), json!({ "n": 1 })] {
            let err =
                build_guard_invocation(&json!({ "kind": "op", "value": "publish", "amount": bad }))
                    .unwrap_err();
            assert!(err.contains("amount"), "{err}");
        }
    }

    #[test]
    fn guard_rejects_unknown_kind_missing_fields_and_empty_flow() {
        assert!(build_guard_invocation(&json!({ "kind": "nope", "value": "x" })).is_err());
        assert!(build_guard_invocation(&json!({ "kind": "command" })).is_err());
        assert!(build_guard_invocation(&json!({ "kind": "op" })).is_err());
        assert!(build_guard_invocation(&json!({ "kind": "flow", "value": " , \n " })).is_err());
    }

    #[test]
    fn non_zero_results_mark_is_error_for_any_tool() {
        // `true` / `false` 退出码固定，用来在没有真实二进制时验证 isError 取 `!ok`。
        let (text, is_error) = call_tool_with(
            "guard",
            &json!({ "kind": "command", "value": "ls" }),
            "moonpub",
            "true",
        )
        .unwrap();
        assert!(!is_error, "{text}");
        let (text, is_error) = call_tool_with(
            "guard",
            &json!({ "kind": "command", "value": "rm -rf /" }),
            "moonpub",
            "false",
        )
        .unwrap();
        assert!(is_error, "{text}");
        assert!(call_tool_with("nope", &json!({}), "true", "true").is_err());
    }

    #[test]
    fn argv_starts_with_bin_and_json() {
        let argv = build_argv("moonpub", &["doctor".to_owned()], None);
        assert_eq!(argv, vec!["moonpub", "--json", "doctor"]);
    }

    #[test]
    fn argv_injects_articles_before_subcommand() {
        let argv = build_argv(
            "/opt/moonpub",
            &["render".to_owned(), "a.md".to_owned()],
            Some("/art"),
        );
        assert_eq!(
            argv,
            vec![
                "/opt/moonpub",
                "--json",
                "--articles",
                "/art",
                "render",
                "a.md"
            ]
        );
    }

    #[test]
    fn empty_articles_is_omitted() {
        let argv = build_argv("moonpub", &["status".to_owned()], Some(""));
        assert_eq!(argv, vec!["moonpub", "--json", "status"]);
    }

    #[test]
    fn intake_feishu_source_parsing() {
        assert_eq!(
            args_of("intake_feishu", json!({ "source": "minute-token:abc123" })),
            vec!["intake", "feishu", "--minute-token", "abc123"]
        );
        assert_eq!(
            args_of("intake_feishu", json!({ "source": "query:hello world" })),
            vec!["intake", "feishu", "--query", "hello world"]
        );
        assert_eq!(
            args_of("intake_feishu", json!({ "source": "latest" })),
            vec!["intake", "feishu", "--latest"]
        );
        assert_eq!(
            args_of("intake_feishu", json!({ "source": "/path/file.md" })),
            vec!["intake", "feishu", "/path/file.md"]
        );
    }

    #[test]
    fn intake_feishu_forwards_flags() {
        let args = args_of(
            "intake_feishu",
            json!({ "source": "latest", "draft": true, "preview": true, "no_open": true, "push": true }),
        );
        for flag in ["--draft", "--preview", "--no-open", "--push"] {
            assert!(args.contains(&flag.to_owned()), "缺 {flag}: {args:?}");
        }
    }

    #[test]
    fn intake_photos_keeps_input_order_then_flags() {
        let args = args_of(
            "intake_photos",
            json!({ "inputs": ["a.jpg", "dir/"], "analyze_images": true, "draft": true }),
        );
        assert_eq!(
            args,
            vec![
                "intake",
                "photos",
                "a.jpg",
                "dir/",
                "--analyze-images",
                "--draft"
            ]
        );
    }

    #[test]
    fn run_escape_hatch_splits_command_and_args() {
        let args = args_of(
            "run",
            json!({ "command": "preflight", "args": "a.md --json" }),
        );
        assert_eq!(args, vec!["preflight", "a.md", "--json"]);
    }

    #[test]
    fn publish_defaults_target_to_wechat_draft() {
        let args = args_of("publish", json!({ "article": "a.md" }));
        assert_eq!(args, vec!["publish", "a.md", "--target", "wechat-draft"]);
    }

    #[test]
    fn missing_required_argument_is_an_error_not_an_empty_string() {
        let err = build_args("preflight", &json!({})).expect_err("缺 article 应报错");
        assert!(err.contains("article"), "{err}");
    }

    #[test]
    fn unknown_tool_is_rejected() {
        assert!(build_args("nope", &json!({})).is_err());
        assert!(find_tool("nope").is_none());
    }

    #[test]
    fn tool_result_shape_matches_the_python_contract() {
        let result = RunResult {
            ok: true,
            exit_code: 0,
            error: None,
            json: Some(json!({ "a": 1 })),
            stdout: "x".to_owned(),
            stderr: String::new(),
        };
        let text = serde_json::to_string_pretty(&result).expect("serialize");
        let parsed: Value = serde_json::from_str(&text).expect("roundtrip");
        assert_eq!(parsed["ok"], Value::Bool(true));
        assert_eq!(parsed["json"]["a"], json!(1));
        assert!(parsed.get("error").is_none(), "成功时不该有 error 字段");
    }

    #[test]
    fn failure_shape_carries_error_and_no_json() {
        let result = RunResult::failed("moonpub binary not found: moonpub".to_owned());
        let parsed: Value =
            serde_json::from_str(&serde_json::to_string(&result).expect("serialize"))
                .expect("roundtrip");
        assert_eq!(parsed["ok"], Value::Bool(false));
        assert_eq!(parsed["exit_code"], json!(-1));
        assert!(parsed["error"].as_str().unwrap().contains("not found"));
        assert!(parsed.get("json").is_none());
    }

    #[test]
    fn initialize_echoes_client_protocol_version() {
        let line = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}"#;
        let response = handle_line(line).expect("initialize 必须有响应");
        let parsed: Value = serde_json::from_str(&response).expect("valid json");
        assert_eq!(parsed["result"]["protocolVersion"], json!("2025-06-18"));
        assert_eq!(parsed["result"]["serverInfo"]["name"], json!("moonpub"));
    }

    #[test]
    fn notifications_get_no_response() {
        let line = r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;
        assert!(handle_line(line).is_none());
    }

    #[test]
    fn unknown_method_is_a_jsonrpc_error() {
        let line = r#"{"jsonrpc":"2.0","id":7,"method":"resources/list"}"#;
        let parsed: Value =
            serde_json::from_str(&handle_line(line).expect("must respond")).expect("valid json");
        assert_eq!(parsed["error"]["code"], json!(-32601));
        assert_eq!(parsed["id"], json!(7));
    }

    #[test]
    fn malformed_json_is_a_parse_error() {
        let parsed: Value = serde_json::from_str(&handle_line("{not json").expect("must respond"))
            .expect("valid json");
        assert_eq!(parsed["error"]["code"], json!(-32700));
    }

    #[test]
    fn tools_list_exposes_every_tool_with_a_schema() {
        let line = r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#;
        let parsed: Value =
            serde_json::from_str(&handle_line(line).expect("must respond")).expect("valid json");
        let tools = parsed["result"]["tools"].as_array().expect("tools array");
        assert_eq!(tools.len(), 32);
        for tool in tools {
            assert!(tool["name"].as_str().is_some());
            assert!(tool["description"].as_str().is_some());
            assert_eq!(tool["inputSchema"]["type"], json!("object"));
        }
        let preflight = tools
            .iter()
            .find(|t| t["name"] == json!("preflight"))
            .expect("preflight must be listed");
        assert_eq!(preflight["inputSchema"]["required"], json!(["article"]));
    }

    #[test]
    fn tools_call_with_unknown_tool_is_an_invalid_params_error() {
        let line = r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"nope","arguments":{}}}"#;
        let parsed: Value =
            serde_json::from_str(&handle_line(line).expect("must respond")).expect("valid json");
        assert_eq!(parsed["error"]["code"], json!(-32602));
    }

    #[test]
    fn missing_binary_reports_not_found_instead_of_panicking() {
        let result = run(
            &[
                "definitely-not-a-real-binary-xyz".to_owned(),
                "--json".to_owned(),
            ],
            5,
        );
        assert!(!result.ok);
        assert_eq!(result.exit_code, -1);
        assert!(result.error.unwrap().contains("not found"));
    }

    #[test]
    fn timeout_kills_the_child_and_reports_it() {
        // `sleep 30` 在任何 POSIX 机器上都有；超时设 1 秒，测试本身不会等 30 秒。
        let result = run(&["sleep".to_owned(), "30".to_owned()], 1);
        assert!(!result.ok);
        assert_eq!(result.exit_code, -1);
        assert!(result.error.unwrap().contains("timed out"));
    }

    #[test]
    fn nonzero_exit_is_not_ok_even_when_stdout_is_valid_json() {
        // `false` 退出码 1 且无输出；`echo` 那种有输出的情况由 json 字段覆盖。
        let result = run(&["false".to_owned()], 5);
        assert!(!result.ok);
        assert_eq!(result.exit_code, 1);
    }

    #[test]
    fn stdout_is_parsed_when_it_is_json_and_kept_when_it_is_not() {
        let result = run(&["printf".to_owned(), "{\"a\":1}".to_owned()], 5);
        assert!(result.ok, "{result:?}");
        assert_eq!(result.json, Some(json!({ "a": 1 })));

        let result = run(&["printf".to_owned(), "not json".to_owned()], 5);
        assert_eq!(result.json, Some(Value::String("not json".to_owned())));
    }
}
