//! 架构边界：谁能看见谁，写死在测试里，不靠记忆和自觉。
//!
//! Rust 只能拦住**循环**依赖，拦不住**方向**错误：`theme` 里 `use crate::ship`
//! 完全编译得过，评审时也只是一行 import，看着人畜无害，实际把「一张色卡」
//! 变成了「必须连着整个发布流程才能编译」。这类退化单次影响很小，攒三个月
//! 就没人说得清分层在哪了。
//!
//! 这里在源码文本上做一次极轻量的扫描，把三条底线钉住：
//!
//! 1. 底座不许反向依赖上层（`theme` 零依赖、`error` 不认识网络栈、
//!    `markdown` / `cover` 不认识推送与发布）；
//! 2. 命令层（`app*`）只许被命令层依赖，任何其它模块都不许 import 它；
//! 3. 规则本身不许烂掉——引用的模块必须真实存在，扫描器必须真的扫到东西。
//!
//! 第 3 条是这类「文本扫描测试」最容易出的假象：规则写错名字、目录改名、
//! 扫描器切注释切过头，测试都会安静地绿着，什么都守不住。所以这里同时断言
//! 扫描结果的**下界**和几条已知边的存在。

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

/// 一条边界规则：`module` 不许依赖 `forbidden` 里的任何一个顶层模块。
struct Rule {
    module: &'static str,
    forbidden: &'static [&'static str],
    why: &'static str,
}

const RULES: &[Rule] = &[
    Rule {
        module: "provenance",
        forbidden: &[
            "app",
            "cdp",
            "cover",
            "markdown",
            "protocol",
            "publish",
            "publish_steps",
            "push",
            "push_browser",
            "render",
            "ship",
            "wechat",
        ],
        why: "产物记录只算内容指纹、只读写自己的 .render.json；一旦它认识渲染器或推送，谁想校验产物就得把整条发布链编进来",
    },
    Rule {
        module: "error",
        forbidden: &[
            "ai",
            "app",
            "cdp",
            "cover",
            "markdown",
            "publish",
            "push",
            "push_browser",
            "render",
            "ship",
            "status",
            "wechat",
        ],
        why: "错误类型在依赖图最底层（三十多个模块用它），它一反向依赖就等于把网络栈拖进所有人",
    },
    Rule {
        module: "markdown",
        forbidden: &[
            "app",
            "cdp",
            "cover",
            "protocol",
            "publish",
            "push",
            "push_browser",
            "ship",
            "status",
            "wechat",
        ],
        why: "正文渲染只该认识排版与主题，不该知道封面、推送、发布长什么样",
    },
    Rule {
        // 2026-12-14 新增：卡片模板是这一轮唯一能把「排版判据」完全单测 + 变异测试覆盖的地方，
        // 靠的就是它只依赖 html::escape。一旦它开始认识 Chrome 截图或平台，字号与溢出判据就
        // 只能真机验——那正是本轮要消掉的「每个平台都耗时很久」。
        module: "card_html",
        forbidden: &[
            "app",
            "bili",
            "cards",
            "cdp",
            "cover",
            "http_client",
            "protocol",
            "publish",
            "publish_steps",
            "push",
            "push_browser",
            "render",
            "ship",
            "wechat",
            "xhs",
        ],
        why: "卡片模板只做字符串到 HTML：它不许认识截图、推送或任何平台；`cards` 反过来依赖它，方向一反就是环，而且排版判据会退化成只能真机验证",
    },
    Rule {
        module: "cover",
        forbidden: &[
            "app",
            "cdp",
            "protocol",
            "publish",
            "publish_steps",
            "push",
            "push_browser",
            "ship",
            "status",
            "wechat",
        ],
        why: "封面是一张图，不该知道发布流程；`ship` 反过来依赖 `cover`，方向一反就是环",
    },
    Rule {
        module: "wechat",
        forbidden: &[
            "app",
            "cdp",
            "cover",
            "publish",
            "publish_steps",
            "push",
            "push_browser",
            "render",
            "ship",
        ],
        why: "公众号 API 客户端在发布流程之下，上层编排不该被它反过来看见",
    },
    Rule {
        module: "http_client",
        forbidden: &[
            "ai",
            "app",
            "app_article_commands",
            "app_draft_follow_up",
            "app_publish_commands",
            "cdp",
            "cover",
            "markdown",
            "protocol",
            "publish",
            "publish_steps",
            "push",
            "push_browser",
            "render",
            "ship",
            "status",
            "wechat",
        ],
        why: "出站 HTTP 的超时与代理策略是所有人的地基（微信 API、控制台、封面下载、AI 都依赖它），它一反向认识业务客户端就成了环",
    },
    Rule {
        module: "protocol",
        forbidden: &[
            "app",
            "app_article_commands",
            "app_draft_follow_up",
            "app_publish_commands",
            "app_support",
            "cli",
        ],
        why: "对外输出契约不许反向依赖命令层，否则 JSON 结构会跟着 CLI 解析器一起漂",
    },
    Rule {
        module: "status",
        forbidden: &["app", "publish", "publish_steps", "push", "ship"],
        why: "状态台账是记账层，只记事实，不调流程",
    },
    // 统一发布台账（2026-12-16）：跨平台的「发到哪了 / 还能不能发」记账层。它只依赖
    // receipt、timefmt 与 serde，一旦开始认识各平台实现或命令层，就会把平台链路重新
    // 耦合回一个必编译全部平台的模块，已发布拦截也会变成某个平台私有规则。
    Rule {
        module: "publish_ledger",
        forbidden: &[
            "app",
            "app_article_commands",
            "app_draft_follow_up",
            "app_publish_commands",
            "app_syndicate",
            "app_support",
            "bili",
            "cdp",
            "channels_publish",
            "cli",
            "douyin_publish",
            "kuaishou_publish",
            "publish",
            "publish_steps",
            "push",
            "push_browser",
            "ship",
            "status",
            "wechat",
            "xhs",
            "xhs_ledger",
            "xhs_package",
            "youtube",
        ],
        why: "统一台账是跨平台记账层：只认识 receipt 的三档终态与自己的文件，不许看见平台实现或命令层，否则已发布判据会跟着单个平台漂",
    },
    // 发布反馈层（2026-12-20）：只读写本地 JSONL 与统一发布台账，借用标题尺子做体检；
    // 一旦认识平台实现、浏览器或推送，report/brief 就可能偷偷抓数或触发发布。
    Rule {
        module: "feedback",
        forbidden: &[
            "app",
            "app_article_commands",
            "app_draft_follow_up",
            "app_publish_commands",
            "app_syndicate",
            "app_support",
            "bili",
            "cards",
            "cdp",
            "channels_publish",
            "cover",
            "douyin_publish",
            "http_client",
            "kuaishou_publish",
            "markdown",
            "protocol",
            "publish",
            "publish_steps",
            "push",
            "push_browser",
            "render",
            "ship",
            "status",
            "twitter_publish",
            "xhs_ledger",
            "xhs_package",
            "youtube",
        ],
        why: "发布后反馈闭环只该读写本地反馈文件与统一台账、借用平台标题尺子；一旦认识平台实现、浏览器或推送，report/brief 就可能偷偷抓数或触发发布，违背只读本地事实、不自动发帖的边界",
    },
    // 发布计划层（2026-12-16）：计划/执行分离的纯决策模块。它只读调用方传入的台账快照与
    // PublishAllArgs，一旦认识平台实现、浏览器、文件或网络，`--explain` 就不再是零副作用。
    Rule {
        module: "publish_plan",
        forbidden: &[
            "app",
            "app_article_commands",
            "app_draft_follow_up",
            "app_publish_commands",
            "app_syndicate",
            "app_support",
            "bili",
            "cards",
            "cdp",
            "channels_publish",
            "cover",
            "douyin_publish",
            "http_client",
            "kuaishou_publish",
            "markdown",
            "protocol",
            "publish",
            "publish_steps",
            "push",
            "push_browser",
            "render",
            "ship",
            "status",
            "wechat",
            "xhs",
            "youtube",
        ],
        why: "发布计划是纯决策层：只读调用方传入的台账快照、台账路径与 PublishAllArgs，不许自己碰平台实现、浏览器、网络或文件系统，否则 --explain 不再是零副作用且规则判据会随平台漂",
    },
    // 发布物料层（2026-12-22）：`publish-all --material <dir>` 只读 package-all 清单推导包输入。
    // 它只依赖 cli 与 serde_json，不发布、不打开浏览器、不改台账，也不认识任何平台实现。
    Rule {
        module: "publish_material",
        forbidden: &[
            "app",
            "app_article_commands",
            "app_draft_follow_up",
            "app_publish_commands",
            "app_syndicate",
            "app_support",
            "bili",
            "cdp",
            "channels_publish",
            "douyin_article",
            "douyin_publish",
            "http_client",
            "kuaishou_publish",
            "package_all",
            "protocol",
            "publish",
            "publish_ledger",
            "publish_plan",
            "publish_steps",
            "push",
            "push_browser",
            "render",
            "ship",
            "status",
            "twitter_publish",
            "wechat",
            "xhs",
            "xhs_longform",
            "youtube",
        ],
        why: "发布物料层只读 package-all manifest 并检查目录是否存在，把缺失的包输入填进 PublishAllArgs；一旦认识平台实现、浏览器、网络或台账，--explain 就不再是零副作用，包与车道推导也可能随平台漂",
    },
    Rule {
        module: "bili",
        forbidden: &[
            "app",
            "cdp",
            "cover",
            "markdown",
            "publish",
            "publish_steps",
            "push",
            "push_browser",
            "render",
            "ship",
            "status",
            "wechat",
            "xhs",
            "xhs_ledger",
            "xhs_package",
        ],
        why: "B 站是独立平台适配层：登录态、wbi 签名和端点只该认识 http_client / error / media_meta / article（只读 frontmatter 的 ai_generated 声明，不引入发布链） / 自己的子模块；一旦它看见微信或小红书的发布链，两条互不相干的链路就会一起漂",
    },
    // 2026-12-14 新增：youtube 的模块头（`src/youtube/browser.rs`）公开承诺「与微信/小红书/B 站
    // 的浏览器通道隔离」，那句承诺只有挂在这里才是约束，写在注释里只是意图。两条车道各自
    // 踩过坑才定下 profile 目录与 CDP 超时，共享依赖会让它们跟着别的平台一起漂。
    Rule {
        module: "youtube",
        forbidden: &[
            "app",
            "cdp",
            "cover",
            "markdown",
            "publish",
            "publish_steps",
            "push",
            "push_browser",
            "render",
            "ship",
            "status",
            "wechat",
            "xhs",
            "xhs_ledger",
            "xhs_package",
            "bili",
        ],
        why: "YouTube 是独立平台适配层：OAuth、resumable 上传和 Studio 页面只该认识 http_client / error / receipt 与 cli::flag_value（`cli` 不禁，因为 bili::cli 与 radar::cli 同样依赖它）。禁 `cdp` 是因为那是微信的浏览器通道——profile 目录和 CDP 超时各自是被真机坑逼出来的判据，共一条依赖就等于共一份漂移",
    },
    // 2026-12-18 新增：X（推特）浏览器发帖车道与其它平台共享的是同一条「真 Chrome CDP +
    // 独立 profile + 优雅关闭」经验（2026-12-18 才在 YouTube 车道上踩实 cookie 落盘的坑），
    // 但登录态、选择器和回执判据各自独立：一旦 import 别的平台实现或微信的 `cdp` 通道，
    // 一个平台的改版/登录失效会把另一条链路一起带下去。
    Rule {
        module: "twitter_publish",
        forbidden: &[
            "app",
            "app_article_commands",
            "app_draft_follow_up",
            "app_publish_commands",
            "app_syndicate",
            "app_support",
            "bili",
            "cdp",
            "channels_publish",
            "cover",
            "douyin_publish",
            "kuaishou_publish",
            "markdown",
            "publish",
            "publish_steps",
            "push",
            "push_browser",
            "render",
            "ship",
            "status",
            "wechat",
            "xhs",
            "xhs_ledger",
            "xhs_package",
            "youtube",
        ],
        why: "X（推特）是独立平台适配层：只该认识 chromiumoxide / receipt / serde；profile 目录、登录等待、CreateTweet 响应解析与发布确认判据都是这一条车道单独校准出来的，不许反向依赖其它平台实现或命令层",
    },
    // 2026-12-22 新增：吸收 factseal 的命令/路径/数据流护栏。它只认识 `policy` 与自身内嵌
    // 规则数据；一旦 import 平台实现、网络栈或命令层，判定就会随发布链路漂移，也无法脱离
    // 浏览器/网络单独单测（所以不放进 `LEAVES`：它合法依赖 `policy` 的三态判定与策略字段）。
    Rule {
        module: "guard",
        forbidden: &[
            "app",
            "app_article_commands",
            "app_draft_follow_up",
            "app_publish_commands",
            "app_support",
            "app_syndicate",
            "cdp",
            "cli",
            "http_client",
            "publish",
            "publish_steps",
            "push",
            "push_browser",
            "ship",
            "wechat",
            "xhs",
            "youtube",
        ],
        why: "命令/路径/数据流护栏是纯本地判定层，只认识 policy 与自身内嵌规则；一旦认识平台实现、网络栈或命令层，判定就会随发布链路漂移，也无法脱离浏览器/网络单独单测",
    },
    // 2026-12-22 新增：从《图文教程制作指南》吸收的教程可读性扫描。它只认识 `article` 的
    // frontmatter 剥离，不许看见命令层、推送、发布或任何平台；一旦认识这些，教程判据就会
    // 随发布链路漂移，也没法脱离浏览器/网络单独单测。
    Rule {
        module: "tutorial_lint",
        forbidden: &[
            "app",
            "app_article_commands",
            "app_draft_follow_up",
            "app_publish_commands",
            "app_support",
            "app_syndicate",
            "cdp",
            "cli",
            "http_client",
            "publish",
            "publish_steps",
            "push",
            "push_browser",
            "ship",
            "wechat",
        ],
        why: "教程可读性扫描是纯本地只读判定层，只认识 article 的 frontmatter 剥离；一旦认识命令层、网络栈或平台实现，教程判据就会随发布链路漂移，也无法脱离浏览器/网络单独单测",
    },
    Rule {
        module: "whitelist_assist",
        forbidden: &[
            "app",
            "app_article_commands",
            "app_draft_follow_up",
            "app_publish_commands",
            "app_support",
            "app_syndicate",
            "protocol",
            "publish",
            "push",
            "push_browser",
            "ship",
            "wechat",
            "wechat_image",
            "whitelist_runtime",
        ],
        why: "微信 IP 白名单半自动辅助适配层只该认识 wechat_whitelist 领域模型、cdp 会话层与外部 crate；一旦认识命令层、推送、发布、协议或平台实现，就把浏览器辅助与发布链耦在一起，默认 guide 不启动浏览器的边界也没法单测",
    },
    // 2026-12-23 新增：knowledge loop（archive / retention / loop）只读本地事实源
    // （feedback / publish_ledger / provenance / article / intake / system），不许认识
    // 平台实现、浏览器、网络、渲染/发布链或命令层。`cli` 不禁：与 bili::cli /
    // radar::cli / feedback::cli 同一条 `cli::flag_value`。
    Rule {
        module: "knowledge",
        forbidden: &[
            "ai",
            "ai_workflow",
            "app",
            "app_article_commands",
            "app_content_commands",
            "app_draft_follow_up",
            "app_publish_commands",
            "app_support",
            "app_syndicate",
            "bili",
            "cards",
            "cdp",
            "channels_publish",
            "cover",
            "douyin_publish",
            "http_client",
            "kuaishou_publish",
            "markdown",
            "protocol",
            "publish",
            "publish_steps",
            "push",
            "push_browser",
            "render",
            "ship",
            "status",
            "twitter_publish",
            "wechat",
            "wechat_image",
            "xhs_ledger",
            "xhs_package",
            "youtube",
        ],
        why: "归档/分级/闭环只读本地事实源；一旦认识平台实现、浏览器、网络栈、发布链或命令层，判据就会随发布链路漂移，也没法脱离浏览器/网络单独单测",
    },
    // 2026-12-23 新增：未提交项治理（uncommitted_obsidian）的只读分类/整合检查库。
    // 它只解析 git 输出、读本地文件与 `system` 的 dataless 判定；一旦认识平台实现、
    // 浏览器、网络栈、渲染/发布链或命令层，「只读报告」就会变成带副作用的半条发布链。
    Rule {
        module: "hygiene",
        forbidden: &[
            "app",
            "app_article_commands",
            "app_content_commands",
            "app_draft_follow_up",
            "app_publish_commands",
            "app_support",
            "app_syndicate",
            "cdp",
            "cli",
            "http_client",
            "protocol",
            "publish",
            "publish_steps",
            "push",
            "push_browser",
            "render",
            "ship",
            "status",
            "wechat",
            "wechat_image",
            "xhs",
            "youtube",
        ],
        why: "未提交项治理库只做只读分类与整合检查：只该认识 git 输出、本地文件与 system；一旦认识平台实现、浏览器、网络栈、发布链或命令层，只读报告就会带副作用并随发布链路漂移",
    },
];

/// 底座模块：它们是别人的地基，自己不许踩任何东西。
///
/// `theme` 是色卡、`html` 是标签片段、`json_util` 是字段读取、`url_util`
/// 是 host 解析、`media_meta` 是图片字节的格式与元数据判据、`ai_brief` 是提示文本
/// 常量、`receipt` 是发布回执契约、`image_frame` 是画框重编码——八者都是「纯数据到纯数据」，一旦开始 import 业务
/// 模块，就说明抽象位置放错了。
/// `ai_brief` 进这张清单是为了把「提示层不许发起网络、不许调 AI、不许生成图像」写成
/// 结构约束，而不是只靠模块顶部那句注释。
/// `receipt` 是发布侧的中立回执契约（2026-12-14 落地顺序第 1 步）。它进这张清单的理由
/// 与 `media_meta` 同类：契约一旦可以 import 业务模块，它就会开始反过来认识平台，
/// 「平台之间零横向依赖」立刻失去意义——所以这里把它顶在最低一层，而不是只写在注释里。
/// `image_frame` 同理：它就是为了让 xhs 与后续平台共用一份重编码判据而抽出来的。
/// 若它哪天开始 `use crate::xhs_package`，「共用底座」就变成了双向环，
/// 抽这一层的理由同时消失。
/// `policy` / `policy_state` 是声明式策略与生效状态机（2026-12-22 吸收 factseal）：
/// 纯数据到判定的叶子，只认自己的配置与状态机；一旦认识平台实现、命令层或文件布局，
/// 「策略只影响门面、不改内核」就会随调用方漂。
/// `mcp_config` 是接入配置的纯格式化层（2026-12-22）：只把命令层给它的路径拼成
/// `mcpServers` JSON 与提示词；一旦反过来认识配置加载、发布模块或网络栈，
/// 「接入提示只描述本地 stdio、不碰凭据」就守不住了。
/// `copy_wordlist` 是文案词表（2027-01-01）：纯字符串→字符串的确定性替换，
/// 一旦 import 平台模块就会变成「某个平台的改词规则」，跨平台同源文案立刻分叉。
const LEAVES: &[&str] = &[
    "theme",
    "html",
    "json_util",
    "url_util",
    "media_meta",
    "ai_brief",
    "receipt",
    "image_frame",
    "wechat_whitelist",
    "policy",
    "policy_state",
    "mcp_config",
    "copy_wordlist",
];

/// 命令层：只许被同类依赖。
const APP_LAYER: &[&str] = &[
    "app",
    "app_article_commands",
    "app_content_commands",
    "app_draft_follow_up",
    "app_publish_commands",
    "app_support",
    "app_syndicate",
];

fn src_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

fn rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let entries = fs::read_dir(dir).unwrap_or_else(|e| panic!("read {}: {e}", dir.display()));
    for entry in entries {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            rs_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// `src/cover/mod.rs` → `cover`，`src/app_support.rs` → `app_support`。
fn top_level_module_in(root: &Path, path: &Path) -> String {
    let rel = path.strip_prefix(root).expect("file under src/");
    let mut parts: Vec<String> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    let last = parts.pop().expect("file name");
    let stem = last.strip_suffix(".rs").expect("rs file");
    if stem != "mod" {
        parts.push(stem.to_string());
    }
    parts.remove(0)
}

fn top_level_module(path: &Path) -> String {
    top_level_module_in(&src_root(), path)
}

/// 去掉测试模块、行注释与块注释后的源码。行号保持原样（用等长空格替换），
/// 这样报错能指回真实位置。
fn code_only(source: &str) -> String {
    let source = match source.rfind("\n#[cfg(test)]") {
        Some(idx) => &source[..idx],
        None => source,
    };

    let bytes: Vec<char> = source.chars().collect();
    let mut out = String::with_capacity(source.len());
    let mut i = 0;
    while i < bytes.len() {
        let rest: String = bytes[i..].iter().take(2).collect();
        if rest == "//" {
            while i < bytes.len() && bytes[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if rest == "/*" {
            let mut depth = 1_usize;
            i += 2;
            while i < bytes.len() && depth > 0 {
                let pair: String = bytes[i..].iter().take(2).collect();
                if pair == "*/" {
                    depth -= 1;
                    i += 2;
                } else if pair == "/*" {
                    depth += 1;
                    i += 2;
                } else {
                    if bytes[i] == '\n' {
                        out.push('\n');
                    }
                    i += 1;
                }
            }
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    out
}

/// 这个文件依赖了哪些顶层模块（不含自身）。
fn dependencies_in(root: &Path, path: &Path) -> BTreeSet<String> {
    let source =
        fs::read_to_string(path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    let code = code_only(&source);
    let own = top_level_module_in(root, path);
    let mut deps = BTreeSet::new();
    for (idx, _) in code.match_indices("crate::") {
        // 跳过 `crate::` 之后紧跟的非标识符（例如注释残留）。
        let tail = &code[idx + "crate::".len()..];
        let name: String = tail
            .chars()
            .take_while(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == '_')
            .collect();
        if name.is_empty() || name == own {
            continue;
        }
        deps.insert(name);
    }
    deps
}

fn dependencies(path: &Path) -> BTreeSet<String> {
    dependencies_in(&src_root(), path)
}

fn line_of(code: &str, idx: usize) -> usize {
    code[..idx].matches('\n').count() + 1
}

fn scan_in(root: &Path) -> Vec<(PathBuf, BTreeSet<String>)> {
    let mut files = Vec::new();
    rs_files(root, &mut files);
    files.sort();
    files
        .into_iter()
        .map(|p| {
            let deps = dependencies_in(root, &p);
            (p, deps)
        })
        .collect()
}

fn scan() -> Vec<(PathBuf, BTreeSet<String>)> {
    scan_in(&src_root())
}

fn boundary_violations_for(root: &Path, entries: &[(PathBuf, BTreeSet<String>)]) -> Vec<String> {
    let mut violations = Vec::new();
    for (path, deps) in entries {
        let own = top_level_module_in(root, path);
        for rule in RULES {
            if rule.module != own {
                continue;
            }
            for dep in deps {
                if rule.forbidden.contains(&dep.as_str()) {
                    violations.push(format!(
                        "{}: `{own}` 依赖了 `{dep}` —— {}",
                        path.display(),
                        rule.why
                    ));
                }
            }
        }
    }
    violations
}

fn boundary_violations(entries: &[(PathBuf, BTreeSet<String>)]) -> Vec<String> {
    boundary_violations_for(&src_root(), entries)
}

#[test]
fn no_module_depends_on_a_layer_it_must_not_see() {
    let violations = boundary_violations(&scan());
    assert!(
        violations.is_empty(),
        "架构边界被打破（{} 处）：\n{}",
        violations.len(),
        violations.join("\n")
    );
}

#[test]
fn base_modules_stay_leaf() {
    let mut violations = Vec::new();
    for (path, deps) in scan() {
        let own = top_level_module(&path);
        if !LEAVES.contains(&own.as_str()) {
            continue;
        }
        if !deps.is_empty() {
            violations.push(format!(
                "{}: `{own}` 是纯数据层，不该依赖 {:?}",
                path.display(),
                deps
            ));
        }
    }
    assert!(
        violations.is_empty(),
        "底座模块开始踩业务了：\n{}",
        violations.join("\n")
    );
}

#[test]
fn only_the_command_layer_depends_on_the_command_layer() {
    let mut violations = Vec::new();
    for (path, deps) in scan() {
        let own = top_level_module(&path);
        for dep in &deps {
            if APP_LAYER.contains(&dep.as_str()) && !APP_LAYER.contains(&own.as_str()) {
                violations.push(format!(
                    "{}: `{own}` 依赖了命令层 `{dep}`（命令层只在 `app` 内部自相依赖）",
                    path.display()
                ));
            }
        }
    }
    assert!(violations.is_empty(), "{}", violations.join("\n"));
}

/// 白名单半自动辅助只准认识 `wechat_whitelist` 领域模型与 `cdp` 会话层。
///
/// `RULES` 的黑名单只挡「不许认识谁」，挡不住它反过来 import 任何新业务模块；
/// 这里把允许清单钉死，并先断言扫描器确实看到了这两条边（否则会恒真）。
#[test]
fn whitelist_assist_only_depends_on_whitelist_domain_and_cdp() {
    let path = src_root().join("whitelist_assist.rs");
    let deps = dependencies(&path);
    assert!(
        deps.contains("wechat_whitelist") && deps.contains("cdp"),
        "扫描器没在 whitelist_assist.rs 里看到 wechat_whitelist/cdp：{deps:?}"
    );
    let allowed: BTreeSet<&str> = ["cdp", "wechat_whitelist"].into_iter().collect();
    let unexpected: Vec<&String> = deps
        .iter()
        .filter(|dep| !allowed.contains(dep.as_str()))
        .collect();
    assert!(
        unexpected.is_empty(),
        "whitelist_assist 只允许依赖 wechat_whitelist / cdp 与外部 crate，发现多余依赖：{unexpected:?}"
    );
}

/// 规则自身不许烂掉：写的模块名必须真的存在，否则那条规则永远为真、守不住任何东西。
#[test]
fn every_rule_names_a_module_that_exists() {
    let mut files = Vec::new();
    rs_files(&src_root(), &mut files);
    let existing: BTreeSet<String> = files.iter().map(|p| top_level_module(p)).collect();

    let mut missing = Vec::new();
    for rule in RULES {
        if !existing.contains(rule.module) {
            missing.push(format!("规则引用了不存在的模块 `{}`", rule.module));
        }
        for dep in rule.forbidden {
            if !existing.contains(*dep) {
                missing.push(format!(
                    "规则 `{}` 的禁用项 `{dep}` 不存在（改名了？这条规则现在无效）",
                    rule.module
                ));
            }
        }
    }
    for leaf in LEAVES {
        if !existing.contains(*leaf) {
            missing.push(format!("底座清单里的 `{leaf}` 不存在"));
        }
    }
    for app in APP_LAYER {
        if !existing.contains(*app) {
            missing.push(format!("命令层清单里的 `{app}` 不存在"));
        }
    }
    assert!(missing.is_empty(), "{}", missing.join("\n"));
}

/// 扫描器自检：它必须真的扫到东西。
///
/// 切注释切过头、目录结构变了、`crate::` 换成 `super::`——任何一种都会让上面
/// 三条测试变成恒真。这里用「边的总数下界 + 几条已知边」把扫描器本身钉住，
/// 免得一整组边界检查安静地失效。
#[test]
fn the_scanner_actually_sees_dependencies() {
    let all = scan();
    let mut edges = BTreeMap::new();
    let mut total = 0_usize;
    for (path, deps) in &all {
        let own = top_level_module(path);
        for dep in deps {
            total += 1;
            edges.insert(format!("{own}->{dep}"), path.clone());
        }
    }

    assert!(
        all.len() >= 70,
        "只扫到 {} 个源文件，目录结构或扩展名判断出问题了",
        all.len()
    );
    assert!(
        total >= 120,
        "只扫到 {total} 条依赖边，扫描器可能切掉了真实代码"
    );
    for known in [
        "render->markdown",
        "cover->theme",
        "ship->push",
        "app->status",
        "protocol->theme",
        "bili->http_client",
        "bili->media_meta",
        "bili->article",
        "youtube->http_client",
        "youtube->receipt",
        "xhs_package->image_frame",
        "bili_package->image_frame",
        "bili->image_frame",
        "channels_image_post->image_frame",
        "kuaishou_package->copy_wordlist",
        "publish_plan->publish_ledger",
        "publish_plan->cli",
        "publish_material->cli",
        "twitter_publish->receipt",
        "whitelist_assist->cdp",
        "whitelist_assist->wechat_whitelist",
    ] {
        assert!(
            edges.contains_key(known),
            "已知依赖边 `{known}` 没扫到，说明扫描器漏读了这个方向的依赖"
        );
    }
}

/// 规则判定必须在合成违规仓库里真的变红；否则扫描器自检和下界断言都只是
/// 在确认「扫到了什么」，挡不住规则遍历本身被写成永不报错。
#[test]
fn boundary_rules_fail_for_a_synthetic_violation_repo() {
    let repo = tempfile::tempdir().expect("synthetic repo");
    let src = repo.path().join("src");
    fs::create_dir_all(&src).expect("src dir");
    fs::write(src.join("provenance.rs"), "use crate::ship;\n").expect("provenance");
    fs::write(src.join("ship.rs"), "pub fn run() {}\n").expect("ship");

    let scanned = scan_in(&src);
    assert_eq!(scanned.len(), 2, "合成仓库应只扫到两个文件");
    let violations = boundary_violations_for(&src, &scanned);
    assert_eq!(violations.len(), 1, "{violations:?}");
    assert!(violations[0].contains("`provenance` 依赖了 `ship`"));
    assert!(violations[0].contains("provenance.rs"));

    let clean_repo = tempfile::tempdir().expect("clean repo");
    let clean_src = clean_repo.path().join("src");
    fs::create_dir_all(&clean_src).expect("clean src");
    fs::write(clean_src.join("provenance.rs"), "use crate::theme;\n").expect("clean provenance");
    fs::write(clean_src.join("theme.rs"), "pub fn color() {}\n").expect("theme");
    let clean_scanned = scan_in(&clean_src);
    assert!(
        boundary_violations_for(&clean_src, &clean_scanned).is_empty(),
        "无害依赖边不应被报成越界"
    );
}

/// 报错信息里带行号，是给人看的：一眼能找到改哪一行。
#[test]
fn violations_point_at_a_real_line() {
    let code = code_only("fn a() {}\n\nuse crate::ship;\n");
    let idx = code.find("crate::ship").expect("依赖仍在代码里");
    assert_eq!(line_of(&code, idx), 3);

    let commented = code_only("// use crate::ship;\nfn b() {}\n");
    assert!(
        !commented.contains("crate::ship"),
        "行注释里的 import 不算依赖"
    );

    let block = code_only("/* use crate::push;\n use crate::ship; */\nfn c() {}\n");
    assert!(!block.contains("crate::"), "块注释里的 import 不算依赖");

    let tests = code_only("fn d() {}\n#[cfg(test)]\nmod tests { use crate::cover; }\n");
    assert!(
        !tests.contains("crate::cover"),
        "测试模块里的 import 不算架构依赖"
    );
}

/// 画框重编码只许有一处持有 JPEG 编码器。
///
/// 理由不是审美。PR #396 把判据抽成 `image_frame`，登记进 `invariants.toml` 的那条红线
/// 标题写着「画框重编码只有一份判据」；而 #394 的 `kuaishou_package` 紧接着又自带了一份
/// `thumbnail` + `JpegEncoder::new_with_quality(_, 88)` 副本——常量相同（1080x1440 / 88）、
/// 产物实测逐字节相同，但两份都得各自维护，将来任一处改错另一处不会红。`LEAVES` 那张
/// 清单只管「底座不许反向依赖上层」，管不住「业务模块自己再写一份底座」，所以那条红线
/// 当时实际上无人守。本测试把它变成机检。
///
/// `image_prep` 在白名单里是**有意**的，不是漏网：它做的是「把图压进 1 MB 上传预算」——
/// 迭代缩小 + 质量梯度搜索 + PNG 回退，产出字节而非固定画框文件。那是另一条判据，硬塞
/// 进 `image_frame` 会把两种契约混成一份。若将来它也要走画框语义，应改成消费底座而不是
/// 继续留在名单里。
#[test]
fn only_one_module_owns_the_framed_jpeg_encoder() {
    const ALLOWED: &[&str] = &["image_frame", "image_prep"];
    const NEEDLE: &str = "JpegEncoder::new_with_quality";

    let mut holders = BTreeSet::<String>::new();
    for (path, _) in scan() {
        let source =
            fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
        if code_only(&source).contains(NEEDLE) {
            holders.insert(top_level_module(&path));
        }
    }

    // 反恒真：模式写错（拼错、依赖升级改了 API 名）会让 holders 空掉，上面那个循环
    // 变成永不为真，断言就恒绿。先确认扫描器真的看见了底座自己那一个。
    assert!(
        holders.contains("image_frame"),
        "扫描器没在 src/image_frame.rs 里找到 `{NEEDLE}`，本测试的模式已失效而不是通过：{holders:?}",
    );

    let extra: Vec<&str> = holders
        .iter()
        .map(String::as_str)
        .filter(|module| !ALLOWED.contains(module))
        .collect();
    assert!(
        extra.is_empty(),
        "多出一处画框 JPEG 编码点：{extra:?}。它绕过 [`image_frame`] 底座自带重编码，\n         两份阈值从此各自漂移而没人知道哪份是真的。修法：把画框尺寸 / 质量 / 底色作参数\n         传给 `image_frame::transcode`，只在本模块留平台事实；若它确实不是「固定画框」而是\n         另一种判据（如按字节预算压缩），再把它加进 ALLOWED 并写明理由。",
    );
}
