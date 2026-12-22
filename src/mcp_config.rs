//! `mcp-config`：打印可直接粘贴的 MCP 客户端配置与给 AI 助手的接入提示词。
//!
//! 只读、离线：不发起请求、不登录、不读取也不打印任何凭据。描述的是本机 stdio
//! 的 `moonpub-mcp`（薄壳调用本地 `moonpub` CLI），不是云端 endpoint，也没有
//! OAuth——这也是 moonpub「本地优先」与托管式平台在接入形态上的差别。
//!
//! 本模块零 `crate::` 依赖：只做参数解析后的纯格式化，因此放在 `LEAVES` 里守
//! 住「接入提示不该反过来认识命令层/网络栈」。

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

pub const SCHEMA_VERSION: &str = "mcp-config/v1";
pub const SERVER_NAME: &str = "moonpub";

/// 目标 MCP 客户端。三种客户端都用 `mcpServers` JSON 形状，差别只在配置路径提示；
/// `generic` 不承诺任何客户端的私有扩展字段。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum McpClient {
    #[default]
    Generic,
    Claude,
    Cursor,
}

impl McpClient {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "generic" => Some(Self::Generic),
            "claude" => Some(Self::Claude),
            "cursor" => Some(Self::Cursor),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Generic => "generic",
            Self::Claude => "claude",
            Self::Cursor => "cursor",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Generic => "通用 MCP 客户端",
            Self::Claude => "Claude Desktop",
            Self::Cursor => "Cursor",
        }
    }

    /// 配置文件位置提示。Claude Desktop 的 macOS / Windows 路径来自官方文档；
    /// Cursor 是各平台同一条 `~/.cursor/mcp.json`。
    pub fn config_hint(self) -> &'static str {
        match self {
            Self::Generic => "你的 MCP 客户端配置（mcpServers JSON 段）",
            Self::Claude => {
                "~/Library/Application Support/Claude/claude_desktop_config.json（macOS）；Windows: %APPDATA%\\Claude\\claude_desktop_config.json"
            }
            Self::Cursor => "~/.cursor/mcp.json",
        }
    }
}

/// 一份可直接写进 MCP 客户端配置的 server 描述。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Setup {
    pub client: McpClient,
    pub command: String,
    pub moonpub_bin: String,
    pub articles: String,
}

impl Setup {
    pub fn new(client: McpClient, command: String, moonpub_bin: String, articles: String) -> Self {
        Self {
            client,
            command,
            moonpub_bin,
            articles,
        }
    }

    pub fn config(&self) -> Value {
        json!({
            "mcpServers": {
                "moonpub": {
                    "command": self.command,
                    "env": {
                        "MOONPUB_BIN": self.moonpub_bin,
                        "MOONPUB_ARTICLES": self.articles,
                    }
                }
            }
        })
    }

    /// 可复制给 AI 助手的接入提示词。写清「先只读确认、写入前要人同意」，
    /// 与 CLI 默认预演、最后一下由人点的口径一致。
    pub fn prompt(&self) -> String {
        format!(
            "请把下面的 {SERVER_NAME} MCP server 加入当前 AI 助手的 MCP 配置：server 名 {SERVER_NAME}，command 为 {}，env 设置 MOONPUB_BIN={}、MOONPUB_ARTICLES={}。配置完成后重载 MCP，调用 tools/list 确认能看到 moonpub 的工具，再调用 doctor 与 capabilities 检查本地工作区。任何 push / publish / ship / publish_all(execute=true) 之前必须先征得我的明确同意；只读与预演步骤可以直接执行。",
            self.command, self.moonpub_bin, self.articles
        )
    }

    pub fn to_text(&self) -> String {
        let config =
            serde_json::to_string_pretty(&self.config()).unwrap_or_else(|_| "{}".to_owned());
        format!(
            "MoonPub MCP 配置（client: {}，{}）\n配置文件：{}\n\n{}\n\n配置好并重载 MCP 后，把下面这段提示词粘贴给 AI 助手：\n{}",
            self.client.as_str(),
            self.client.label(),
            self.client.config_hint(),
            config,
            self.prompt()
        )
    }

    pub fn to_json(&self) -> String {
        let payload = json!({
            "schema_version": SCHEMA_VERSION,
            "client": self.client.as_str(),
            "client_label": self.client.label(),
            "server_name": SERVER_NAME,
            "config_path_hint": self.client.config_hint(),
            "config": self.config(),
            "prompt": self.prompt(),
            "notes": [
                "仅本机 stdio：moonpub-mcp 跑在这台机器上并调用本地 moonpub CLI，没有云端 endpoint，也没有 OAuth 或 API Key。",
                "与 CLI 同口径地默认预演：push/publish/ship 是显式调用，publish_all 除非 execute=true 否则只出计划。",
                "不读取也不打印任何凭据；微信密钥仍留在你本地的 env / moonpub.toml。",
            ],
        });
        serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_owned())
    }
}

fn mcp_bin_name() -> &'static str {
    if cfg!(windows) {
        "moonpub-mcp.exe"
    } else {
        "moonpub-mcp"
    }
}

/// `--bin` 优先；否则看 `moonpub` 同目录有没有随包分发的 `moonpub-mcp`，最后回落 PATH。
pub fn resolve_command(explicit: Option<&Path>, exe_dir: Option<&Path>) -> String {
    if let Some(path) = explicit {
        return path.display().to_string();
    }
    if let Some(dir) = exe_dir {
        let candidate = dir.join(mcp_bin_name());
        if candidate.is_file() {
            return candidate.display().to_string();
        }
    }
    mcp_bin_name().to_owned()
}

/// `MOONPUB_BIN` 默认指向当前 `moonpub` 可执行文件（绝对路径），拿不到才回落 PATH。
pub fn resolve_moonpub_bin(self_exe: Option<&Path>) -> String {
    match self_exe {
        Some(path) if path.is_file() => path.display().to_string(),
        _ => "moonpub".to_owned(),
    }
}

/// articles 根尽量写成绝对路径（canonicalize 失败时保留原样，不因路径不存在而报错）。
pub fn resolve_articles(articles: &Path) -> String {
    std::fs::canonicalize(articles)
        .unwrap_or_else(|_| articles.to_path_buf())
        .display()
        .to_string()
}

/// 组合出一份 Setup。`self_exe` 由调用方传 `std::env::current_exe().ok()`，纯函数便于测。
pub fn build(
    articles: &Path,
    client: McpClient,
    bin: Option<&Path>,
    self_exe: Option<&Path>,
) -> Setup {
    let exe_dir: Option<PathBuf> = self_exe.and_then(Path::parent).map(Path::to_path_buf);
    Setup::new(
        client,
        resolve_command(bin, exe_dir.as_deref()),
        resolve_moonpub_bin(self_exe),
        resolve_articles(articles),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> Setup {
        Setup::new(
            McpClient::Claude,
            "/opt/moonpub/moonpub-mcp".to_owned(),
            "/opt/moonpub/moonpub".to_owned(),
            "/work/articles".to_owned(),
        )
    }

    #[test]
    fn client_parse_accepts_documented_values_and_rejects_others() {
        assert_eq!(McpClient::parse("generic"), Some(McpClient::Generic));
        assert_eq!(McpClient::parse("claude"), Some(McpClient::Claude));
        assert_eq!(McpClient::parse("cursor"), Some(McpClient::Cursor));
        assert_eq!(McpClient::parse("vscode"), None);
        assert_eq!(McpClient::parse("Claude"), None);
    }

    #[test]
    fn default_client_is_generic() {
        assert_eq!(McpClient::default(), McpClient::Generic);
    }

    #[test]
    fn config_shape_is_mcp_servers_with_env() {
        let config = setup().config();
        let server = &config["mcpServers"]["moonpub"];
        assert_eq!(server["command"], json!("/opt/moonpub/moonpub-mcp"));
        assert_eq!(server["env"]["MOONPUB_BIN"], json!("/opt/moonpub/moonpub"));
        assert_eq!(server["env"]["MOONPUB_ARTICLES"], json!("/work/articles"));
    }

    #[test]
    fn prompt_carries_paths_and_confirmation_boundary() {
        let prompt = setup().prompt();
        assert!(prompt.contains("/opt/moonpub/moonpub-mcp"), "{prompt}");
        assert!(
            prompt.contains("MOONPUB_ARTICLES=/work/articles"),
            "{prompt}"
        );
        assert!(prompt.contains("tools/list"), "{prompt}");
        assert!(prompt.contains("征得我的明确同意"), "{prompt}");
    }

    #[test]
    fn text_output_has_config_hint_and_parseable_config() {
        let text = setup().to_text();
        assert!(text.contains("client: claude"), "{text}");
        assert!(text.contains("claude_desktop_config.json"), "{text}");
        assert!(text.contains("\"moonpub\""), "{text}");
    }

    #[test]
    fn json_output_is_structured_and_has_notes() {
        let raw = setup().to_json();
        let parsed: Value = serde_json::from_str(&raw).expect("valid json");
        assert_eq!(parsed["schema_version"], json!("mcp-config/v1"));
        assert_eq!(parsed["client"], json!("claude"));
        assert_eq!(parsed["server_name"], json!("moonpub"));
        assert_eq!(
            parsed["config"]["mcpServers"]["moonpub"]["command"],
            json!("/opt/moonpub/moonpub-mcp")
        );
        assert!(parsed["prompt"].as_str().is_some());
        assert!(parsed["notes"].as_array().is_some_and(|n| !n.is_empty()));
    }

    #[test]
    fn resolve_command_prefers_explicit_then_sibling_binary_then_path() {
        let tmp = std::env::temp_dir().join(format!(
            "moonpub-mcp-resolve-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&tmp).expect("temp dir");
        let explicit = Path::new("/custom/moonpub-mcp");
        assert_eq!(
            resolve_command(Some(explicit), Some(&tmp)),
            "/custom/moonpub-mcp"
        );
        assert_eq!(resolve_command(None, Some(&tmp)), mcp_bin_name());
        let sibling = tmp.join(mcp_bin_name());
        std::fs::write(&sibling, b"").expect("write sibling");
        assert_eq!(
            resolve_command(None, Some(&tmp)),
            sibling.display().to_string()
        );
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn resolve_moonpub_bin_falls_back_when_self_exe_is_missing() {
        assert_eq!(
            resolve_moonpub_bin(Some(Path::new("/definitely/missing/moonpub"))),
            "moonpub"
        );
        assert_eq!(resolve_moonpub_bin(None), "moonpub");
    }

    #[test]
    fn resolve_articles_keeps_relative_path_when_it_does_not_exist() {
        assert_eq!(
            resolve_articles(Path::new("/definitely/missing/articles-root")),
            "/definitely/missing/articles-root"
        );
    }

    #[test]
    fn build_uses_explicit_bin_and_generic_fallback() {
        let setup = build(
            Path::new("/definitely/missing/articles-root"),
            McpClient::Generic,
            Some(Path::new("/custom/moonpub-mcp")),
            None,
        );
        assert_eq!(setup.client, McpClient::Generic);
        assert_eq!(setup.command, "/custom/moonpub-mcp");
        assert_eq!(setup.moonpub_bin, "moonpub");
        assert_eq!(setup.articles, "/definitely/missing/articles-root");
    }
}
