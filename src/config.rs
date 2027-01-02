use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::error::AppError;
use crate::footer::FooterConfig;
use crate::wechat_whitelist::{Channel, WhitelistConfigError, WhitelistSettings, merge_settings};

#[cfg(test)]
const THEME_HINT: &str = "default | warm | dark | geek | geek-black | blueprint | ai-lab | paper | magazine | notebook | classic | forest | sunset | ocean | mono | editorial | zen | newsletter | academic | cyber | letter | mist | gallery | moonlit | porcelain | fieldnote | monokai | dracula | nord | one-dark | gruvbox | paper-red";

/// cookie 通道实际覆盖的命令。
///
/// 单一事实来源：`MissingEnvVar` 的提示、`cookie_auth_unsupported` 的报错
/// 文案、以及文档里的范围说明都从这里取。`list-drafts` / `update-draft`
/// 只有 appsecret 实现（`push_browser` 里没有对应的后台接口封装），把它们
/// 写进这里就是承诺一条走不通的路。
pub const COOKIE_AUTH_COMMANDS: &[&str] = &["push", "ship", "delete-draft"];

/// 需要解析微信 API 通道的 8 个命令（`doctor` 的通道矩阵与运行时共用）。
/// 只读诊断命令（`doctor` / `wechat-health`）不参与这条矩阵。
pub const WECHAT_CHANNEL_COMMANDS: &[&str] = &[
    "push",
    "ship",
    "delete-draft",
    "list-drafts",
    "update-draft",
    "wechat-image",
    "test-yulan",
    "publish-tupian",
];

/// 单个命令的通道解析结果（来自 `resolve_channel`，全仓库唯一事实源）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ChannelResolution {
    pub command: &'static str,
    /// toml/默认解析值（不含 env 覆盖）：`appsecret` 或 `cookie`。
    pub configured_auth_method: &'static str,
    /// 非空 trim 后的 `WECHAT_AUTH_METHOD`；为空/未设时省略。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub env_override: Option<String>,
    pub resolved_channel: Channel,
    pub cookie_supported: bool,
}

/// toml 里的 `auth_method` 归一为两个合法 label；未知值按既有基线当 appsecret。
fn configured_auth_label(value: Option<&str>) -> &'static str {
    match value.map(str::trim).filter(|raw| !raw.is_empty()) {
        Some(raw) if raw.eq_ignore_ascii_case("cookie") => "cookie",
        _ => "appsecret",
    }
}

/// 通道解析的唯一实现：env > toml，空白视为未设，大小写不敏感。
pub fn resolve_channel(
    cfg: &Config,
    env_auth_method: Option<&str>,
    command: &'static str,
) -> ChannelResolution {
    let env_override = env_auth_method
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let effective = env_override.as_deref().map(Some).unwrap_or_else(|| {
        cfg.wechat_auth_method
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
    });
    let resolved_channel = match effective {
        Some(value) if value.eq_ignore_ascii_case("cookie") => Channel::Cookie,
        _ => Channel::Appsecret,
    };
    ChannelResolution {
        command,
        configured_auth_method: configured_auth_label(cfg.wechat_auth_method.as_deref()),
        env_override,
        resolved_channel,
        cookie_supported: COOKIE_AUTH_COMMANDS.contains(&command),
    }
}

/// 合并 toml 与 env 的白名单设置；非法值映射为 `AppError::InvalidConfig`，
/// 绝不回退默认 `guide`，也不把 `expected_egress_ip` 当成 `current_ip`。
pub fn resolve_whitelist_settings(
    cfg: &Config,
    env_policy: Option<&str>,
    env_ip: Option<&str>,
) -> Result<WhitelistSettings, AppError> {
    merge_settings(
        cfg.whitelist_policy.as_deref(),
        cfg.expected_egress_ip.as_deref(),
        env_policy,
        env_ip,
    )
    .map_err(|err| match err {
        WhitelistConfigError::InvalidPolicy { value } => AppError::InvalidConfig {
            key: "whitelist_policy",
            value,
            expected: "guide | browser_assist",
        },
        WhitelistConfigError::InvalidExpectedIp { value } => AppError::InvalidConfig {
            key: "expected_egress_ip",
            value,
            expected: "IPv4 或 IPv6 字面量",
        },
    })
}

/// `[brand]`：跨文章共享的封面偏好，避免每篇 frontmatter 重复交代。
///
/// 只放**当前没有别处归属**的偏好：`wechat.author` / `[wechat].theme` 已有自己的
/// 语义，再在 brand 里放一份同名字段会造成两份真源漂移。`cover_style` 是真正的
/// 缺口——没有它时每篇都得写，否则落到踩禁用黄名单的 `editorial`。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BrandConfig {
    /// 默认封面风格名；`cover` / `ship` 在 `--style`、frontmatter `cover_style`、
    /// frontmatter `theme` 都没给时用它，最后才回落 `editorial`。
    pub cover_style: Option<String>,
    /// 封面的分类小标（不写则不显示）。
    pub cover_tag: Option<String>,
}

/// 各段已声明的键。`from_toml` 用它拒绝未知键：拼错即停，不静默忽略。
/// 新增配置键时必须同步登记这里——漏登记等于把键变成启动即报错。
const KNOWN_KEYS_BY_SECTION: &[(&str, &[&str])] = &[
    ("articles", &["root"]),
    (
        "wechat",
        &[
            "appid",
            "author",
            "account_type",
            "auth_method",
            "expected_egress_ip",
            "whitelist_policy",
            "auto_publish",
            "theme",
            "collection",
            "newspic_collection",
            "thumb_media_id",
            "author_bio",
            "qrcode",
        ],
    ),
    (
        "footer",
        &[
            "enabled",
            "variant",
            "title",
            "description",
            "rules",
            "qrcode",
            "qrcode_note",
            "follow_image",
            "follow_text",
            "divider",
            "brand_name",
            "brand_avatar",
            "brand_bio",
        ],
    ),
    ("blog", &["root", "kind", "category"]),
    ("brand", &["cover_style", "cover_tag"]),
    ("template", &["name"]),
    ("ai", &["provider", "model", "api_key"]),
];

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Config {
    pub articles_root: Option<PathBuf>,
    pub wechat_appid: Option<String>,
    pub wechat_author: Option<String>,
    pub wechat_thumb_media_id: Option<String>,
    pub wechat_account_type: Option<String>,
    pub wechat_auth_method: Option<String>,
    /// `[wechat] expected_egress_ip`：期望公网出口 IP（仅用于漂移诊断）。
    pub expected_egress_ip: Option<String>,
    /// `[wechat] whitelist_policy`：`guide`（默认）或 `browser_assist`。
    pub whitelist_policy: Option<String>,
    pub wechat_auto_publish: bool,
    pub wechat_theme: Option<String>,
    pub wechat_collection: Option<String>,
    /// `[wechat] newspic_collection`：贴图（newspic）默认合集，未配置时用「隐于流光」。
    pub wechat_newspic_collection: Option<String>,
    pub blog_kind: Option<String>,
    /// `[blog] category`：导出到 Zola 时写进 frontmatter 的分类。没配就不写这一行。
    pub blog_category: Option<String>,
    pub blog_root: Option<PathBuf>,
    pub author_bio: Option<String>,
    pub qrcode_path: Option<String>,
    pub footer: FooterConfig,
    pub template_name: Option<String>,
    pub ai_provider: Option<String>,
    pub ai_model: Option<String>,
    pub ai_api_key: Option<String>,
    pub brand: BrandConfig,
}

impl Config {
    /// Minimal TOML parser that extracts string values from our known keys.
    ///
    /// 未知键与未知段**即停**，不静默忽略（借 MCP filesystem 3.0.0 的「未声明
    /// 参数即拒绝」）：一个拼错的键如果被静默吞掉，命令会照常启动，用户以为
    /// 写上的开关生效了——和 `--readonly` 拼错仍以可写启动是同一种事故形状。
    /// 只认声明的键；新增配置键时必须同时登记在 [`KNOWN_KEYS_BY_SECTION`]。
    pub fn from_toml(content: &str) -> Result<Self, AppError> {
        let mut cfg = Self::default();
        let mut section = "";
        let mut unknown: Vec<String> = Vec::new();

        for line in content.lines() {
            let line = line.trim();
            if line.starts_with('#') || line.is_empty() {
                continue;
            }
            if line.starts_with('[') {
                section = line.trim_matches(|c: char| c == '[' || c == ']').trim();
                if !KNOWN_KEYS_BY_SECTION
                    .iter()
                    .any(|(name, _)| *name == section)
                {
                    unknown.push(format!("[{section}]"));
                }
                continue;
            }
            if let Some((key, value)) = split_toml_pair(line) {
                if section.is_empty() {
                    // 任何段头之前出现的键都是未声明的：sample 配置的全部键都住段里。
                    unknown.push(key.to_owned());
                    continue;
                }
                let known_here = KNOWN_KEYS_BY_SECTION
                    .iter()
                    .find(|(name, _)| *name == section)
                    .map(|(_, keys)| keys.contains(&key));
                if known_here == Some(false) {
                    unknown.push(format!("{section}.{key}"));
                }
                let value = unescape_toml_string(value);
                apply_section_value(&mut cfg, section, key, &value);
            }
        }

        if unknown.is_empty() {
            Ok(cfg)
        } else {
            Err(AppError::UnknownConfigKey { keys: unknown })
        }
    }

    pub fn load(path: &Path) -> Result<Self, AppError> {
        let content = std::fs::read_to_string(path).map_err(|source| AppError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        Self::from_toml(&content)
    }

    /// 「这次推送走 cookie 还是 appsecret」的唯一判定处。
    ///
    /// 优先级 env > toml：非空的 `WECHAT_AUTH_METHOD` 覆盖 `[wechat] auth_method`，
    /// 值大小写不敏感，两端空白不算数——和 `error/v1` 的 `first_check` 承诺的
    /// 「env > .env > toml」以及 `ship` 的既有行为对齐。
    ///
    /// `push` 以前自己写 `auth_method == "cookie"`，既只看 toml 又区分大小写：
    /// 同一个工作区、同一个 `WECHAT_AUTH_METHOD=COOKIE`，`ship` 走 cookie 通道，
    /// `push` 却退回 appsecret 并报「缺 WECHAT_APPID」——而 cookie 模式根本
    /// 不需要 AppSecret。两条命令对同一份环境给出不同结论，用户只能猜。
    pub fn is_cookie_auth(&self, env_auth_method: Option<&str>) -> bool {
        resolve_channel(self, env_auth_method, "push").resolved_channel == Channel::Cookie
    }

    /// 读真实环境的版本。命令入口用它，避免每个调用点各写一遍
    /// `std::env::var("WECHAT_AUTH_METHOD")`。
    pub fn cookie_auth_from_env(&self) -> bool {
        self.is_cookie_auth(std::env::var("WECHAT_AUTH_METHOD").ok().as_deref())
    }

    /// appsecret 通道要的两个值各在不在：`(appid, secret)`。
    ///
    /// appid 可以来自 env 或 toml（`push` 两处都认），secret 只认 env
    /// （含 `.env`，由 `main` 启动时载入）。环境值传进来是为了让分支
    /// 在测试里能确定地跑一遍，不依赖跑测试的机器设了什么。
    pub fn appsecret_parts_from(
        &self,
        appid_from_env: Option<&str>,
        secret_from_env: Option<&str>,
    ) -> (bool, bool) {
        let appid = appid_from_env.is_some_and(|value| !value.trim().is_empty())
            || self
                .wechat_appid
                .as_deref()
                .is_some_and(|value| !value.trim().is_empty());
        let secret = secret_from_env.is_some_and(|value| !value.trim().is_empty());
        (appid, secret)
    }

    /// 读真实环境的版本，供命令入口判断「这条命令现在还跑不动吗」。
    pub fn appsecret_ready(&self) -> bool {
        let appid = std::env::var("WECHAT_APPID").ok();
        let secret = std::env::var("WECHAT_SECRET").ok();
        let (appid, secret) = self.appsecret_parts_from(appid.as_deref(), secret.as_deref());
        appid && secret
    }
}

pub fn split_toml_pair(line: &str) -> Option<(&str, &str)> {
    let (key, rest) = line.split_once('=')?;
    Some((key.trim(), parse_toml_value(rest.trim())))
}

/// 切开一条 `key = value` 的右侧。
///
/// `init` 生成的配置带行尾说明，例如：
/// `theme = "default" # default | warm | ...`。老实现只在「整行以引号结尾」时
/// 才去引号，于是把 `"default" # default | warm | ...` 整段当成主题名——主题
/// 校验一严，新建项目第一次 `render` 就报 `invalid theme name`。
///
/// 规则：引号字符串读到配对的收尾引号为止（`\"` 不算收尾，引号里的 `#` 也不是
/// 注释）；未加引号的值在第一个 ` #` 处截断。引号没闭合时原样返回。
fn parse_toml_value(rest: &str) -> &str {
    let Some(quote) = rest.chars().next().filter(|c| *c == '"' || *c == '\'') else {
        return match rest.find(" #") {
            Some(idx) => rest[..idx].trim_end(),
            None => rest,
        };
    };

    let mut escaped = false;
    for (idx, ch) in rest.char_indices().skip(1) {
        if escaped {
            escaped = false;
            continue;
        }
        match ch {
            '\\' if quote == '"' => escaped = true,
            c if c == quote => return &rest[1..idx],
            _ => {}
        }
    }
    rest
}

/// 把一段里已声明的键写进 `Config`；未知键不会走到这里被赋值，只会被
/// `from_toml` 记进报错清单。拆出独立函数也让 `from_toml` 留在形态预算内。
fn apply_section_value(cfg: &mut Config, section: &str, key: &str, value: &str) {
    match section {
        "brand" => match key {
            "cover_style" => cfg.brand.cover_style = Some(value.to_owned()),
            "cover_tag" => cfg.brand.cover_tag = Some(value.to_owned()),
            _ => {}
        },
        "articles" if key == "root" => {
            cfg.articles_root = Some(PathBuf::from(value));
        }
        "blog" if key == "root" => {
            cfg.blog_root = Some(PathBuf::from(value));
        }
        "blog" if key == "kind" => {
            cfg.blog_kind = Some(value.to_owned());
        }
        "blog" if key == "category" => {
            cfg.blog_category = Some(value.to_owned());
        }
        "wechat" => match key {
            "appid" => cfg.wechat_appid = Some(value.to_owned()),
            "author" => cfg.wechat_author = Some(value.to_owned()),
            "account_type" => cfg.wechat_account_type = Some(value.to_owned()),
            "auth_method" => cfg.wechat_auth_method = Some(value.to_owned()),
            "expected_egress_ip" => cfg.expected_egress_ip = Some(value.to_owned()),
            "whitelist_policy" => cfg.whitelist_policy = Some(value.to_owned()),
            "auto_publish" => cfg.wechat_auto_publish = value == "true",
            "theme" => cfg.wechat_theme = Some(value.to_owned()),
            "collection" => cfg.wechat_collection = Some(value.to_owned()),
            "newspic_collection" => cfg.wechat_newspic_collection = Some(value.to_owned()),
            "thumb_media_id" => cfg.wechat_thumb_media_id = Some(value.to_owned()),
            "author_bio" => cfg.author_bio = Some(value.to_owned()),
            "qrcode" => cfg.qrcode_path = Some(value.to_owned()),
            _ => {}
        },
        "footer" => match key {
            "enabled" => cfg.footer.enabled = value == "true",
            "variant" => cfg.footer.variant = value.to_owned(),
            "title" => cfg.footer.title = value.to_owned(),
            "description" => cfg.footer.description = value.to_owned(),
            "rules" => cfg.footer.rules = value.to_owned(),
            "qrcode" => cfg.footer.qrcode = value.to_owned(),
            "qrcode_note" => cfg.footer.qrcode_note = value.to_owned(),
            "follow_image" => cfg.footer.follow_image = value.to_owned(),
            "follow_text" => cfg.footer.follow_text = value.to_owned(),
            "divider" => cfg.footer.divider = value.to_owned(),
            "brand_name" => cfg.footer.brand_name = value.to_owned(),
            "brand_avatar" => cfg.footer.brand_avatar = value.to_owned(),
            "brand_bio" => cfg.footer.brand_bio = value.to_owned(),
            _ => {}
        },
        "template" if key == "name" => {
            cfg.template_name = Some(value.to_owned());
        }
        "ai" => match key {
            "provider" => cfg.ai_provider = Some(value.to_owned()),
            "model" => cfg.ai_model = Some(value.to_owned()),
            "api_key" => cfg.ai_api_key = Some(value.to_owned()),
            _ => {}
        },
        _ => {}
    }
}

pub fn sample_config() -> &'static str {
    r#"[articles]
root = "/path/to/articles"

[wechat]
appid = ""
author = ""
account_type = "personal"
auth_method = "appsecret" # appsecret (default, needs IP whitelist) | cookie (browser session, bypasses IP whitelist; run `moonpub login` first)
# expected_egress_ip = "1.2.3.4" # 可选：期望公网出口 IP 字面量（仅用于漂移诊断，不会当成当前 IP）
# whitelist_policy = "guide" # guide (default) | browser_assist (Phase 2 可选辅助，默认不启动浏览器)
auto_publish = false
theme = "default" # default | warm | dark | geek | geek-black | blueprint | ai-lab | paper | magazine | notebook | classic | forest | sunset | ocean | mono | editorial | zen | newsletter | academic | cyber | letter | mist | gallery | moonlit | porcelain | fieldnote | monokai | dracula | nord | one-dark | gruvbox | paper-red
collection = ""
newspic_collection = "" # 贴图默认合集（空则「隐于流光」）
thumb_media_id = ""
author_bio = ""
qrcode = ""

[footer]
enabled = false
variant = "community" # community | minimal
title = ""
description = ""
rules = ""
qrcode = ""
qrcode_note = "请先关注我的微信公众号，再长按下方二维码入群。\n若二维码过期，请在公众号后台回复 加群 获取最新二维码。"
follow_image = ""
follow_text = ""
divider = "— · —"

[blog]
kind = "zola"
root = "/path/to/blog"
# 导出到 Zola 时写进 frontmatter 的分类；不填就不写分类（不会替你猜一个）
# category = "随笔"

[brand]
# 默认封面风格：文章没写 cover_style / theme 时用，避免静默落到偏黄的 editorial
# cover_style = "geek-black"
# 封面分类小标（可选），文章可用 frontmatter cover_tag 覆盖
# cover_tag = ""

[template]
name = ""

[ai]
provider = "deepseek"
model = "deepseek-chat"
# api_key = "sk-..."   # 优先使用 DEEPSEEK_API_KEY / OPENAI_API_KEY 环境变量
"#
}

pub fn sample_config_for_articles_root(articles_root: &Path) -> String {
    let articles_root = escape_toml_string(&articles_root.display().to_string());
    format!(
        r#"[articles]
root = "{articles_root}"

[wechat]
appid = ""
author = ""
account_type = "personal"
auth_method = "appsecret" # appsecret (default, needs IP whitelist) | cookie (browser session, bypasses IP whitelist; run `moonpub login` first)
# expected_egress_ip = "1.2.3.4" # 可选：期望公网出口 IP 字面量（仅用于漂移诊断，不会当成当前 IP）
# whitelist_policy = "guide" # guide (default) | browser_assist (Phase 2 可选辅助，默认不启动浏览器)
auto_publish = false
theme = "default" # default | warm | dark | geek | geek-black | blueprint | ai-lab | paper | magazine | notebook | classic | forest | sunset | ocean | mono | editorial | zen | newsletter | academic | cyber | letter | mist | gallery | moonlit | porcelain | fieldnote | monokai | dracula | nord | one-dark | gruvbox | paper-red
collection = ""
newspic_collection = "" # 贴图默认合集（空则「隐于流光」）
thumb_media_id = ""
author_bio = ""
qrcode = ""

[footer]
enabled = false
variant = "community" # community | minimal
title = ""
description = ""
rules = ""
qrcode = ""
qrcode_note = "请先关注我的微信公众号，再长按下方二维码入群。\n若二维码过期，请在公众号后台回复 加群 获取最新二维码。"
follow_image = ""
follow_text = ""
divider = "— · —"

[brand]
# 默认封面风格：文章没写 cover_style / theme 时用，避免静默落到偏黄的 editorial
# cover_style = "geek-black"
# 封面分类小标（可选），文章可用 frontmatter cover_tag 覆盖
# cover_tag = ""

[template]
name = ""

[ai]
provider = "deepseek"
model = "deepseek-chat"
# api_key = "sk-..."   # 优先使用 DEEPSEEK_API_KEY / OPENAI_API_KEY 环境变量
"#
    )
}

fn escape_toml_string(value: &str) -> String {
    crate::html::escape_toml_string(value)
}

fn unescape_toml_string(value: &str) -> String {
    let mut out = String::new();
    let mut chars = value.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some('\\') => out.push('\\'),
                Some('"') => out.push('"'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use crate::cli::Options;
    use crate::config::{
        COOKIE_AUTH_COMMANDS, Config, THEME_HINT, WECHAT_CHANNEL_COMMANDS, resolve_channel,
        resolve_whitelist_settings, sample_config, sample_config_for_articles_root,
        split_toml_pair,
    };
    use crate::error::AppError;
    use crate::footer::FooterConfig;
    use crate::test_helpers::{create_file, temp_root};
    use crate::wechat_whitelist::{Channel, WhitelistPolicy};

    #[test]
    fn config_root_uses_section_not_order() {
        let toml = r#"
[blog]
root = "/my/blog"

[articles]
root = "/my/vault"
"#;
        let cfg = Config::from_toml(toml).expect("valid test config");
        assert_eq!(cfg.articles_root, Some(PathBuf::from("/my/vault")));
        assert_eq!(cfg.blog_root, Some(PathBuf::from("/my/blog")));
    }

    #[test]
    fn config_parses_blog_category_from_its_own_section() {
        let toml = r#"
[blog]
root = "/my/blog"
category = "随笔"

[wechat]
author = "随笔"
"#;
        let cfg = Config::from_toml(toml).expect("valid test config");
        assert_eq!(cfg.blog_root, Some(PathBuf::from("/my/blog")));
        assert_eq!(cfg.blog_category.as_deref(), Some("随笔"));
        // 不能把 [wechat] 里的同名 key 当成 blog 分类。
        assert_eq!(cfg.wechat_author.as_deref(), Some("随笔"));
    }

    #[test]
    fn config_parses_articles_root() {
        let toml = r#"
[articles]
root = "/my/vault"

[wechat]
appid = "wx123"
"#;
        let cfg = Config::from_toml(toml).expect("valid test config");
        assert_eq!(cfg.articles_root, Some(PathBuf::from("/my/vault")));
        assert_eq!(cfg.wechat_appid.as_deref(), Some("wx123"));
    }

    #[test]
    fn config_parses_brand_cover_preferences() {
        let toml = r#"
[brand]
cover_style = "geek-black"
cover_tag = "SOLANA · WEB3"

[wechat]
theme = "mist"
"#;
        let cfg = Config::from_toml(toml).expect("valid test config");
        assert_eq!(cfg.brand.cover_style.as_deref(), Some("geek-black"));
        assert_eq!(cfg.brand.cover_tag.as_deref(), Some("SOLANA · WEB3"));
        // 不能把 [wechat] 的 theme 当成 brand 封面风格。
        assert_eq!(cfg.brand.cover_style.as_deref(), Some("geek-black"));
    }

    #[test]
    fn sample_config_brand_keys_are_commented_out_and_read_back() {
        // 自己写出的配置必须能回读；注释掉的示例不能被当成真值。
        let cfg = Config::from_toml(sample_config()).expect("valid test config");
        assert_eq!(cfg.brand.cover_style, None);
        assert_eq!(cfg.brand.cover_tag, None);
    }

    #[test]
    fn config_overrides_articles_in_options() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("config-articles")?;
        let config_path = root.join("moonpub.toml");
        let articles_path = root.join("my-articles");
        std::fs::create_dir_all(&articles_path)?;
        create_file(
            &config_path,
            &format!("[articles]\nroot = \"{}\"\n", articles_path.display()),
        )?;

        let options = Options::parse([
            "--config".to_owned(),
            config_path.to_str().unwrap().to_owned(),
            "status".to_owned(),
        ])?;

        assert_eq!(options.articles, articles_path);

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn split_toml_pair_quoted_value() {
        let (k, v) = split_toml_pair(r#"root = "/my/vault""#).unwrap();
        assert_eq!(k, "root");
        assert_eq!(v, "/my/vault");
    }

    #[test]
    fn split_toml_pair_unquoted_value() {
        let (k, v) = split_toml_pair("auto_publish = true").unwrap();
        assert_eq!(k, "auto_publish");
        assert_eq!(v, "true");
    }

    #[test]
    fn split_toml_pair_value_with_equals() {
        let (k, v) = split_toml_pair(r#"appid = "wx=abc""#).unwrap();
        assert_eq!(k, "appid");
        assert_eq!(v, "wx=abc");
    }

    #[test]
    fn split_toml_pair_no_equals_returns_none() {
        assert!(split_toml_pair("just a header line").is_none());
    }

    #[test]
    fn split_toml_pair_strips_a_trailing_comment() {
        // `init` 自己生成的配置就长这样：值后面跟一段 `#` 说明。
        // 老实现只在「整行以引号结尾」时才去引号，于是 `theme` 变成
        // `"default" # default | warm | ...` 一整串，主题校验一严就直接报错。
        let (k, v) = split_toml_pair(r#"theme = "default" # default | warm | dark"#).unwrap();
        assert_eq!(k, "theme");
        assert_eq!(v, "default", "行尾注释被当成了值的一部分");
    }

    #[test]
    fn split_toml_pair_unquoted_value_with_comment() {
        let (k, v) = split_toml_pair("auto_publish = false # 默认关闭").unwrap();
        assert_eq!(k, "auto_publish");
        assert_eq!(v, "false");
    }

    #[test]
    fn split_toml_pair_keeps_hash_inside_quotes() {
        let (_, v) = split_toml_pair(r##"description = "C# 与 # 号" # 注释"##).unwrap();
        assert_eq!(v, "C# 与 # 号", "引号里的 # 不是注释");
    }

    #[test]
    fn split_toml_pair_handles_escaped_quote() {
        let (_, v) = split_toml_pair(r#"title = "他说 \"你好\"" # 注释"#).unwrap();
        assert_eq!(v, r#"他说 \"你好\""#, "转义引号不能被当成字符串结束");
    }

    #[test]
    fn sample_config_round_trips_into_usable_values() {
        // 这条锁的是「自己写出来的配置必须能被自己读回来」——
        // 之前没有任何测试做过回读，行尾注释污染值的问题一直躲过了全量测试，
        // 直到发版 smoke 里 init → render 才炸出来。
        let cfg = Config::from_toml(sample_config()).expect("valid test config");
        let theme = cfg.wechat_theme.clone().unwrap_or_default();
        assert!(
            crate::theme::Theme::is_known_name(&theme),
            "示例配置的主题必须能直接用于 render，实际解析出：{theme}"
        );
        assert_eq!(cfg.wechat_auth_method.as_deref(), Some("appsecret"));
        assert_eq!(cfg.footer.variant, "community");
    }

    #[test]
    fn sample_config_for_articles_root_uses_given_path() {
        let root = PathBuf::from("/tmp/moonpub articles");
        let toml = crate::config::sample_config_for_articles_root(&root);
        let cfg = Config::from_toml(&toml).expect("valid test config");

        assert_eq!(cfg.articles_root, Some(root));
        assert_eq!(cfg.blog_root, None);
    }

    #[test]
    fn sample_configs_document_all_article_themes() {
        let generated = crate::config::sample_config();
        let generated_for_root =
            crate::config::sample_config_for_articles_root(&PathBuf::from("/tmp/moonpub"));

        assert!(generated.contains(THEME_HINT));
        assert!(generated_for_root.contains(THEME_HINT));
    }

    #[test]
    fn sample_configs_include_follow_first_qrcode_note() {
        let generated = crate::config::sample_config();
        let generated_for_root =
            crate::config::sample_config_for_articles_root(&PathBuf::from("/tmp/moonpub"));
        let note = "请先关注我的微信公众号，再长按下方二维码入群。";

        assert!(generated.contains(note));
        assert!(generated_for_root.contains(note));
    }

    #[test]
    fn sample_config_for_articles_root_escapes_quotes() {
        let root = PathBuf::from("/tmp/moonpub \"drafts\"");
        let toml = crate::config::sample_config_for_articles_root(&root);
        let cfg = Config::from_toml(&toml).expect("valid test config");

        assert!(toml.contains(r#"root = "/tmp/moonpub \"drafts\"""#));
        assert_eq!(cfg.articles_root, Some(root));
    }

    #[test]
    fn config_unescapes_basic_toml_strings() {
        let toml = r#"
[articles]
root = "C:\\Users\\moonpub \"drafts\""
"#;
        let cfg = Config::from_toml(toml).expect("valid test config");

        assert_eq!(
            cfg.articles_root,
            Some(PathBuf::from(r#"C:\Users\moonpub "drafts""#))
        );
    }

    #[test]
    fn footer_parsing_enabled() {
        let toml = r#"
[footer]
enabled = true
variant = "minimal"
title = "加群"
description = "欢迎"
"#;
        let cfg = Config::from_toml(toml).expect("valid test config");
        assert!(cfg.footer.enabled);
        assert_eq!(cfg.footer.variant, "minimal");
        assert_eq!(cfg.footer.title, "加群");
        assert_eq!(cfg.footer.description, "欢迎");
        assert!(cfg.footer.qrcode.is_empty());
    }

    #[test]
    fn footer_default_disabled() {
        let toml = r#"
[articles]
root = "/tmp"
"#;
        let cfg = Config::from_toml(toml).expect("valid test config");
        assert!(!cfg.footer.enabled);
        assert_eq!(cfg.footer, FooterConfig::default());
    }

    #[test]
    fn parse_template_name() {
        let cfg = Config::from_toml(
            r#"
[template]
name = "My Standard Ending"
"#,
        )
        .expect("valid test config");
        assert_eq!(cfg.template_name, Some("My Standard Ending".to_owned()));
    }

    #[test]
    fn parse_ai_config() {
        let cfg = Config::from_toml(
            r#"
[ai]
provider = "openai"
model = "gpt-4o-mini"
api_key = "sk-test"
"#,
        )
        .expect("valid test config");
        assert_eq!(cfg.ai_provider, Some("openai".to_owned()));
        assert_eq!(cfg.ai_model, Some("gpt-4o-mini".to_owned()));
        assert_eq!(cfg.ai_api_key, Some("sk-test".to_owned()));
    }

    /// 回归：toml 写着 appsecret 时，`WECHAT_AUTH_METHOD=cookie` 必须赢。
    /// `push` 曾把 toml 排在前面，于是照文档设了 env 的用户仍然被要求填
    /// AppSecret——一条命令上写的配置压过了用户当场给的环境变量。
    #[test]
    fn env_auth_method_overrides_config_auth_method() {
        let cfg = Config {
            wechat_auth_method: Some("appsecret".to_owned()),
            ..Config::default()
        };

        assert!(cfg.is_cookie_auth(Some("cookie")));
    }

    /// 回归：`WECHAT_AUTH_METHOD=COOKIE` 曾因为 `== "cookie"` 被判成 appsecret，
    /// 而同一个值的 `ship` 走 cookie。大小写、两端空白都不能改变结论。
    #[test]
    fn auth_method_value_is_trimmed_and_case_insensitive() {
        let cfg = Config::default();

        assert!(cfg.is_cookie_auth(Some("COOKIE")));
        assert!(cfg.is_cookie_auth(Some("  Cookie ")));
        assert!(
            Config {
                wechat_auth_method: Some("Cookie".to_owned()),
                ..Config::default()
            }
            .is_cookie_auth(None)
        );
    }

    /// cookie 覆盖范围是与「有没有实现」绑定的承诺：这两个命令只有
    /// appsecret 实现（`push_browser` 里没有对应封装），写进常量就会让
    /// 缺凭据提示把用户引回同一个错误。
    #[test]
    fn commands_without_a_cookie_implementation_are_not_advertised() {
        for command in ["list-drafts", "update-draft", "wechat-image"] {
            assert!(
                !COOKIE_AUTH_COMMANDS.contains(&command),
                "{command} has no cookie implementation; advertising it sends users in a circle"
            );
        }
        for command in COOKIE_AUTH_COMMANDS {
            assert!(
                crate::help::for_command(command).is_some(),
                "{command} is not a registered command"
            );
        }
    }

    #[test]
    fn appsecret_parts_accept_appid_from_env_or_toml_but_secret_only_from_env() {
        let from_toml = Config {
            wechat_appid: Some("wx-toml".to_owned()),
            ..Config::default()
        };
        assert_eq!(
            from_toml.appsecret_parts_from(None, Some("s3cr3t")),
            (true, true)
        );
        // appid 在 toml 里，secret 缺 → 不算齐全
        assert_eq!(from_toml.appsecret_parts_from(None, None), (true, false));
        // 纯空白等于没写
        assert_eq!(
            Config::default().appsecret_parts_from(Some("   "), Some(" s3cr3t ")),
            (false, true)
        );
        assert_eq!(
            Config::default().appsecret_parts_from(Some("wx-env"), None),
            (true, false)
        );
    }

    #[test]
    fn empty_or_absent_auth_method_falls_back_to_config_then_appsecret() {
        let cookie_cfg = Config {
            wechat_auth_method: Some("cookie".to_owned()),
            ..Config::default()
        };
        assert!(cookie_cfg.is_cookie_auth(Some("")));
        assert!(cookie_cfg.is_cookie_auth(Some("   ")));

        // 两处都没写就是 appsecret，这是推出草稿的默认通道。
        assert!(!Config::default().is_cookie_auth(None));
        assert!(!Config::default().is_cookie_auth(Some("appsecret")));
    }

    #[test]
    fn from_toml_reads_whitelist_settings_keys() {
        let cfg = Config::from_toml(
            r#"
[wechat]
auth_method = "appsecret"
expected_egress_ip = "1.2.3.4"
whitelist_policy = "browser_assist"
"#,
        )
        .expect("valid test config");
        assert_eq!(cfg.expected_egress_ip.as_deref(), Some("1.2.3.4"));
        assert_eq!(cfg.whitelist_policy.as_deref(), Some("browser_assist"));
        // 未配置时字段保持 None，不提前替解析函数填默认值。
        let empty = Config::from_toml("[wechat]\nauth_method = \"appsecret\"\n")
            .expect("valid test config");
        assert_eq!(empty.expected_egress_ip, None);
        assert_eq!(empty.whitelist_policy, None);
    }

    /// 未知键即停（借 MCP filesystem 3.0.0「未声明参数即拒绝」）：塞一个
    /// 拼错的 `dry_run = true`，命令必须拒绝启动，而不是静默忽略后照常跑。
    #[test]
    fn from_toml_rejects_unknown_keys_instead_of_ignoring_them() {
        let err = Config::from_toml("[wechat]\ndry_run = true\n")
            .expect_err("an undeclared key must stop the command");
        let msg = err.to_string();
        assert!(msg.contains("wechat.dry_run"), "{msg}");
        assert!(msg.contains("moonpub doctor"), "{msg}");

        // 未知段与段头之前的裸键同样即停。
        let section = Config::from_toml("[dryrun]\nanything = \"x\"\n")
            .expect_err("an undeclared section must stop the command");
        assert!(section.to_string().contains("[dryrun]"), "{section}");
        let bare = Config::from_toml("dry_run = true\n")
            .expect_err("a bare top-level key must stop the command");
        assert!(bare.to_string().contains("dry_run"), "{bare}");

        // 多个未知键一次性报全，不用逐个撞。
        let both = Config::from_toml("[wechat]\ndry_run = true\nfoo = \"bar\"\n")
            .expect_err("all unknown keys are reported at once");
        let msg = both.to_string();
        assert!(
            msg.contains("wechat.dry_run") && msg.contains("wechat.foo"),
            "{msg}"
        );
    }

    /// sample 配置与 articles-root 变体必须只使用已声明的键：收紧后任何
    /// 漏登记的键都会让 `moonpub init` 生成的配置直接无法启动。
    #[test]
    fn sample_configs_only_use_declared_keys() {
        Config::from_toml(sample_config()).expect("sample config parses");
        Config::from_toml(&sample_config_for_articles_root(&PathBuf::from(
            "/tmp/moonpub",
        )))
        .expect("articles-root sample config parses");
    }

    #[test]
    fn sample_config_mentions_whitelist_keys_without_real_credentials() {
        let samples = [
            sample_config().to_owned(),
            crate::config::sample_config_for_articles_root(&PathBuf::from("/tmp/moonpub")),
        ];
        for sample in samples {
            assert!(sample.contains("expected_egress_ip"));
            assert!(sample.contains("whitelist_policy"));
            assert!(!sample.contains("WECHAT_SECRET"));
            assert!(!sample.contains("appsecret_value"));
            // 两行示例都是注释，回读后不能真的生效。
            let cfg = Config::from_toml(&sample).expect("valid test config");
            assert_eq!(cfg.expected_egress_ip, None);
            assert_eq!(cfg.whitelist_policy, None);
        }
    }

    #[test]
    fn resolve_whitelist_settings_prefers_env_over_toml() {
        let cfg = Config {
            whitelist_policy: Some("guide".to_owned()),
            expected_egress_ip: Some("1.2.3.4".to_owned()),
            ..Config::default()
        };
        let settings =
            resolve_whitelist_settings(&cfg, Some("  BROWSER_ASSIST "), Some("2001:db8::1"))
                .expect("valid env values must override toml");
        assert_eq!(settings.policy, WhitelistPolicy::BrowserAssist);
        assert_eq!(
            settings
                .expected_egress_ip
                .map(|ip| ip.to_string())
                .as_deref(),
            Some("2001:db8::1")
        );
    }

    #[test]
    fn blank_whitelist_env_falls_back_to_toml() {
        let cfg = Config {
            whitelist_policy: Some("browser_assist".to_owned()),
            expected_egress_ip: Some("1.2.3.4".to_owned()),
            ..Config::default()
        };
        let settings = resolve_whitelist_settings(&cfg, Some("   "), Some(""))
            .expect("blank env counts as unset");
        assert_eq!(settings.policy, WhitelistPolicy::BrowserAssist);
        assert_eq!(
            settings
                .expected_egress_ip
                .map(|ip| ip.to_string())
                .as_deref(),
            Some("1.2.3.4")
        );
        let defaults = resolve_whitelist_settings(&Config::default(), None, None).unwrap();
        assert_eq!(defaults.policy, WhitelistPolicy::Guide);
        assert_eq!(defaults.expected_egress_ip, None);
    }

    #[test]
    fn invalid_whitelist_policy_reports_invalid_config() {
        for (toml, env, expected_value) in [
            (Some("bogus"), None, "bogus"),
            (Some("guide"), Some("manual"), "manual"),
        ] {
            let cfg = Config {
                whitelist_policy: toml.map(str::to_owned),
                ..Config::default()
            };
            let err = resolve_whitelist_settings(&cfg, env, None)
                .expect_err("invalid policy must not silently fall back to guide");
            match err {
                AppError::InvalidConfig {
                    key,
                    value,
                    expected,
                } => {
                    assert_eq!(key, "whitelist_policy");
                    assert_eq!(value, expected_value);
                    assert_eq!(expected, "guide | browser_assist");
                }
                other => panic!("expected InvalidConfig, got {other:?}"),
            }
        }
    }

    #[test]
    fn invalid_expected_ip_reports_invalid_config() {
        let cfg = Config {
            expected_egress_ip: Some("not-an-ip".to_owned()),
            ..Config::default()
        };
        let err = resolve_whitelist_settings(&cfg, None, None)
            .expect_err("invalid expected IP is not the same as unset");
        match err {
            AppError::InvalidConfig {
                key,
                value,
                expected,
            } => {
                assert_eq!(key, "expected_egress_ip");
                assert_eq!(value, "not-an-ip");
                assert_eq!(expected, "IPv4 或 IPv6 字面量");
            }
            other => panic!("expected InvalidConfig, got {other:?}"),
        }
        let env_bad = resolve_whitelist_settings(&Config::default(), None, Some("999.1.1.1"));
        assert!(matches!(
            env_bad,
            Err(AppError::InvalidConfig {
                key: "expected_egress_ip",
                ..
            })
        ));
    }

    #[test]
    fn resolve_channel_matrix_covers_every_cookie_command() {
        let cfg = Config::default();
        for command in WECHAT_CHANNEL_COMMANDS {
            let res = resolve_channel(&cfg, None, command);
            assert_eq!(res.command, *command);
            assert_eq!(res.resolved_channel, Channel::Appsecret);
            assert_eq!(res.cookie_supported, COOKIE_AUTH_COMMANDS.contains(command));
        }
        for command in ["push", "ship", "delete-draft"] {
            assert!(resolve_channel(&cfg, Some("cookie"), command).cookie_supported);
        }
        for command in [
            "wechat-image",
            "list-drafts",
            "update-draft",
            "test-yulan",
            "publish-tupian",
        ] {
            let res = resolve_channel(&cfg, Some("cookie"), command);
            assert!(
                !res.cookie_supported,
                "{command} must not advertise cookie support"
            );
            assert_eq!(res.resolved_channel, Channel::Cookie);
        }
        // 只读诊断命令不参与 API 通道矩阵。
        assert!(!WECHAT_CHANNEL_COMMANDS.contains(&"doctor"));
        assert!(!WECHAT_CHANNEL_COMMANDS.contains(&"wechat-health"));
    }

    #[test]
    fn resolve_channel_keeps_configured_method_separate_from_env_override() {
        let cfg = Config {
            wechat_auth_method: Some("Cookie".to_owned()),
            ..Config::default()
        };
        let res = resolve_channel(&cfg, Some("  appsecret "), "push");
        assert_eq!(res.configured_auth_method, "cookie");
        assert_eq!(res.env_override.as_deref(), Some("appsecret"));
        assert_eq!(res.resolved_channel, Channel::Appsecret);

        let blank_env = resolve_channel(&cfg, Some("   "), "push");
        assert_eq!(blank_env.env_override, None);
        assert_eq!(blank_env.resolved_channel, Channel::Cookie);
        assert_eq!(blank_env.configured_auth_method, "cookie");

        let default = resolve_channel(&Config::default(), None, "push");
        assert_eq!(default.configured_auth_method, "appsecret");
        assert_eq!(default.resolved_channel, Channel::Appsecret);
        assert_eq!(default.env_override, None);
    }

    #[test]
    fn is_cookie_auth_delegates_to_resolve_channel() {
        for (toml, env) in [
            (None, None),
            (Some("appsecret"), None),
            (Some("appsecret"), Some("cookie")),
            (Some("cookie"), None),
            (Some("cookie"), Some("")),
            (Some("COOKIE"), Some("  Appsecret  ")),
            (None, Some(" COOKIE ")),
        ] {
            let cfg = Config {
                wechat_auth_method: toml.map(str::to_owned),
                ..Config::default()
            };
            let expected = resolve_channel(&cfg, env, "push").resolved_channel == Channel::Cookie;
            assert_eq!(
                cfg.is_cookie_auth(env),
                expected,
                "toml={toml:?} env={env:?} must match resolve_channel"
            );
        }
    }
}
