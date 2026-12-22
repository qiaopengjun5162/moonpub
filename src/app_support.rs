use std::path::Path;

use crate::cli::{FeishuIntakeSource, Options};
use crate::config::{
    ChannelResolution, Config, WECHAT_CHANNEL_COMMANDS, resolve_channel, resolve_whitelist_settings,
};
use crate::error::AppError;
use crate::intake::{
    IntakeOutput, intake_feishu, intake_feishu_latest, intake_feishu_minute_token,
    intake_feishu_query,
};
use crate::wechat_whitelist::{
    WhitelistSettings, WhitelistStateStore, WhitelistView, view_from_store,
};

pub(crate) fn load_config(options: &Options) -> Result<Config, AppError> {
    options
        .config
        .as_deref()
        .map(Config::load)
        .transpose()
        .map(|cfg| cfg.unwrap_or_default())
}

fn whitelist_settings_from_env(cfg: &Config) -> Result<WhitelistSettings, AppError> {
    let env_policy = std::env::var("WECHAT_WHITELIST_POLICY").ok();
    let env_ip = std::env::var("WECHAT_EXPECTED_EGRESS_IP").ok();
    resolve_whitelist_settings(cfg, env_policy.as_deref(), env_ip.as_deref())
}

/// 供 doctor / wechat-health 共享的本地白名单只读视图（不联网、不开浏览器）。
pub(crate) fn whitelist_view_from_config(cfg: &Config) -> Result<WhitelistView, AppError> {
    let settings = whitelist_settings_from_env(cfg)?;
    Ok(view_from_store(
        &WhitelistStateStore::new(Path::new("")),
        &settings,
    ))
}

pub(crate) fn whitelist_view_for_options(options: &Options) -> Result<WhitelistView, AppError> {
    let cfg = load_config(options).unwrap_or_default();
    whitelist_view_from_config(&cfg)
}

/// 8 个微信 API 命令的通道矩阵；全部来自 `config::resolve_channel`。
pub(crate) fn wechat_channel_resolutions(cfg: &Config) -> Vec<ChannelResolution> {
    let env_auth_method = std::env::var("WECHAT_AUTH_METHOD").ok();
    WECHAT_CHANNEL_COMMANDS
        .iter()
        .map(|command| resolve_channel(cfg, env_auth_method.as_deref(), command))
        .collect()
}

/// `wechat-health` 入口：先解析同源白名单视图（非法配置报 `InvalidConfig`），
/// 再由 `publish::health` 按 D12 决定只读本地还是 `--headed` 浏览器探测。
pub(crate) fn run_wechat_health(
    options: &Options,
    headed: bool,
    temporary_profile: bool,
) -> Result<String, AppError> {
    let whitelist = whitelist_view_for_options(options)?;
    crate::publish::health(headed, temporary_profile, options.json, &whitelist).map_err(|e| {
        AppError::PushFailed {
            message: e,
            ip_hint: None,
        }
    })
}

/// `mcp-config` 入口：只做本地路径解析与格式化，不读配置、不联网、不碰凭据。
pub(crate) fn run_mcp_config_command(
    articles: &Path,
    client: crate::mcp_config::McpClient,
    bin: Option<&Path>,
    json: bool,
) -> Result<String, AppError> {
    let self_exe = std::env::current_exe().ok();
    let setup = crate::mcp_config::build(articles, client, bin, self_exe.as_deref());
    Ok(if json {
        setup.to_json()
    } else {
        setup.to_text()
    })
}

pub(crate) fn run_feishu_intake_source(
    articles_dir: &Path,
    source: &FeishuIntakeSource,
) -> Result<IntakeOutput, AppError> {
    match source {
        FeishuIntakeSource::File(input) => intake_feishu(articles_dir, input),
        FeishuIntakeSource::MinuteToken(token) => intake_feishu_minute_token(articles_dir, token),
        FeishuIntakeSource::Latest => intake_feishu_latest(articles_dir),
        FeishuIntakeSource::Query(query) => intake_feishu_query(articles_dir, query),
    }
}
