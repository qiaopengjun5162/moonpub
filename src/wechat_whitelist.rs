//! 微信 IP 白名单的领域模型与本地持久化底座。
//!
//! 纯叶子模块：只依赖 `std` / `serde` / `serde_json` / `fs2` / `tempfile`，
//! 不 `use crate::` 任何业务模块、不认识 `AppError`、不联网不开浏览器。
//! 错误层、诊断层、运行时的所有白名单语义都从这里取，避免规则散进 `app.rs`。
//!
//! 三条不可退让的诚实底线：
//! - `current_ip` 只能来自本次 40164 的微信错误文本（或用户显式输入），
//!   绝不用 `expected_egress_ip` 或历史 IP 冒充；
//! - 成功只记「成功发生过」并清 `whitelist_blocked`，不臆造新 IP；
//! - 状态/回执损坏时降级为不可读，不自动覆盖、不编造值、不回显坏文件内容。

use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// 状态文件的 schema 版本；只接受这一个值，未知版本一律降级为不可读。
pub const WHITELIST_STATE_SCHEMA_VERSION: &str = "wechat-whitelist-state/v1";
/// 浏览器辅助回执的 schema 版本；Phase 1 不产生回执，但读写底座已就绪。
pub const WHITELIST_RECEIPT_SCHEMA_VERSION: &str = "wechat-whitelist-receipt/v1";
/// 本地工作区状态目录。
pub const WHITELIST_DIR: &str = ".moonpub";
/// 白名单状态文件名（可安全删除，只影响本地诊断）。
pub const WHITELIST_STATE_FILE: &str = "wechat-whitelist-state.json";
/// 并发写入用的短锁文件名。
pub const WHITELIST_STATE_LOCK_FILE: &str = "wechat-whitelist-state.lock";
/// 浏览器辅助回执文件名（可安全删除，只影响本地审计）。
pub const WHITELIST_RECEIPTS_FILE: &str = "wechat-whitelist-receipts.jsonl";
/// 回执滚动上限：只保留最近 50 条。
pub const MAX_RECEIPTS: usize = 50;
/// 命令名最长 64 字符（状态与回执共用同一上限）。
pub const MAX_COMMAND_CHARS: usize = 64;
/// 状态锁等待上限（毫秒）：拿不到锁不阻塞主命令，只报「状态未记录」。
pub const LOCK_WAIT_LIMIT_MS: u64 = 150;

/// 微信 API 通道：`appsecret`（受 IP 白名单约束）或 `cookie`（浏览器会话）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Channel {
    #[default]
    Appsecret,
    Cookie,
}

impl Channel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Appsecret => "appsecret",
            Self::Cookie => "cookie",
        }
    }

    /// 两端空白不算数，大小写不敏感；只认 `appsecret` / `cookie`。
    pub fn parse(value: &str) -> Option<Self> {
        let trimmed = value.trim();
        if trimmed.eq_ignore_ascii_case("cookie") {
            Some(Self::Cookie)
        } else if trimmed.eq_ignore_ascii_case("appsecret") {
            Some(Self::Appsecret)
        } else {
            None
        }
    }
}

/// 白名单策略：默认 `guide` 只给文字引导；`browser_assist` 仅表示 Phase 2
/// 允许提供辅助，绝不自动启动浏览器。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WhitelistPolicy {
    #[default]
    Guide,
    BrowserAssist,
}

impl WhitelistPolicy {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Guide => "guide",
            Self::BrowserAssist => "browser_assist",
        }
    }
}

/// 解析后的白名单配置（toml 与 env 合并结果）。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WhitelistSettings {
    pub policy: WhitelistPolicy,
    pub expected_egress_ip: Option<IpAddr>,
}

/// 配置值非法。调用方负责映射成 `InvalidConfig`，这里不默认回退。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WhitelistConfigError {
    InvalidPolicy { value: String },
    InvalidExpectedIp { value: String },
}

impl fmt::Display for WhitelistConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPolicy { value } => {
                write!(
                    f,
                    "invalid whitelist_policy `{value}` (expected: guide | browser_assist)"
                )
            }
            Self::InvalidExpectedIp { value } => {
                write!(
                    f,
                    "invalid expected_egress_ip `{value}` (expected: IPv4 或 IPv6 字面量)"
                )
            }
        }
    }
}

impl std::error::Error for WhitelistConfigError {}

/// 非空白才算设了值。
fn first_non_blank<'a>(primary: Option<&'a str>, fallback: Option<&'a str>) -> Option<&'a str> {
    [primary, fallback]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|value| !value.is_empty())
}

/// `whitelist_policy` 只认 `guide` / `browser_assist`；其他非空值不回退默认值。
pub fn parse_policy(value: &str) -> Result<WhitelistPolicy, WhitelistConfigError> {
    let trimmed = value.trim();
    if trimmed.eq_ignore_ascii_case("guide") {
        Ok(WhitelistPolicy::Guide)
    } else if trimmed.eq_ignore_ascii_case("browser_assist") {
        Ok(WhitelistPolicy::BrowserAssist)
    } else {
        Err(WhitelistConfigError::InvalidPolicy {
            value: trimmed.to_owned(),
        })
    }
}

/// `expected_egress_ip` 必须是合法 IPv4/IPv6 字面量。
pub fn parse_expected_ip(value: &str) -> Result<IpAddr, WhitelistConfigError> {
    let trimmed = value.trim();
    trimmed
        .parse::<IpAddr>()
        .map_err(|_| WhitelistConfigError::InvalidExpectedIp {
            value: trimmed.to_owned(),
        })
}

/// 合并 toml 与 env：env 非空白覆盖，空白视为未设，policy 缺省 `guide`。
pub fn merge_settings(
    cfg_policy: Option<&str>,
    cfg_ip: Option<&str>,
    env_policy: Option<&str>,
    env_ip: Option<&str>,
) -> Result<WhitelistSettings, WhitelistConfigError> {
    let policy = match first_non_blank(env_policy, cfg_policy) {
        Some(value) => parse_policy(value)?,
        None => WhitelistPolicy::Guide,
    };
    let expected_egress_ip = match first_non_blank(env_ip, cfg_ip) {
        Some(value) => Some(parse_expected_ip(value)?),
        None => None,
    };
    Ok(WhitelistSettings {
        policy,
        expected_egress_ip,
    })
}

/// 40164 发生时命令走到了哪一步。由调用流程显式标注，禁止按错误文本猜。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FailurePhase {
    /// 尚未发生也不可能有远端副作用（例如只获取 access_token）。
    BeforeSideEffects,
    /// 已发生或可能已发生远端副作用（上传素材、建草稿、预览、发布等）。
    AfterSideEffects,
}

impl FailurePhase {
    /// 唯一判据：`get_access_token` 在副作用前，其余操作一律保守视为副作用后。
    pub fn from_operation(operation: &str) -> Self {
        if operation == "get_access_token" {
            Self::BeforeSideEffects
        } else {
            Self::AfterSideEffects
        }
    }

    /// 只有副作用前才允许 TTY 一次确认重试。
    pub fn allows_confirmed_retry(self) -> bool {
        matches!(self, Self::BeforeSideEffects)
    }
}

/// `[wechat]` 白名单状态的本地持久化结构。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhitelistState {
    pub schema_version: String,
    pub channel: Channel,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_ip: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_ip: Option<String>,
    pub whitelist_blocked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_errcode: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_observed_at: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_success_at: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_command: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_marked_added_at: Option<u64>,
}

impl Default for WhitelistState {
    fn default() -> Self {
        Self {
            schema_version: WHITELIST_STATE_SCHEMA_VERSION.to_owned(),
            channel: Channel::Appsecret,
            current_ip: None,
            previous_ip: None,
            whitelist_blocked: false,
            last_errcode: None,
            last_observed_at: None,
            last_success_at: None,
            last_command: None,
            user_marked_added_at: None,
        }
    }
}

/// 状态读取三态：缺失、可读、损坏/未知（附原因，不回显坏文件内容）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StateLoad {
    Missing,
    Loaded(WhitelistState),
    Unreadable { reason: String },
}

/// 状态/回执存取错误。锁超时不阻塞主命令，调用方只提示「状态未记录」。
#[derive(Debug)]
pub enum WhitelistStoreError {
    LockTimeout { waited_ms: u64 },
    Io { path: PathBuf, source: io::Error },
    Validation(String),
}

impl fmt::Display for WhitelistStoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LockTimeout { waited_ms } => {
                write!(f, "状态锁 {waited_ms}ms 内未取得，本次状态未记录")
            }
            Self::Io { path, source } => write!(f, "{}: {source}", path.display()),
            Self::Validation(reason) => write!(f, "{reason}"),
        }
    }
}

impl std::error::Error for WhitelistStoreError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

fn io_error(path: &Path, err: io::Error) -> WhitelistStoreError {
    WhitelistStoreError::Io {
        path: path.to_path_buf(),
        source: err,
    }
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

fn normalize_ip(candidate: Option<&str>) -> Option<String> {
    candidate
        .map(str::trim)
        .and_then(|value| value.parse::<IpAddr>().ok())
        .map(|ip| ip.to_string())
}

fn truncate_command(command: &str) -> String {
    command.chars().take(MAX_COMMAND_CHARS).collect()
}

fn validate_ip_field(field: &str, value: Option<&str>) -> Result<(), String> {
    match value {
        Some(raw) if raw.trim().parse::<IpAddr>().is_err() => {
            Err(format!("{field} 不是合法 IP 字面量"))
        }
        _ => Ok(()),
    }
}

fn validate_state(state: &WhitelistState) -> Result<(), String> {
    if state.schema_version != WHITELIST_STATE_SCHEMA_VERSION {
        return Err("不支持的 schema_version（仅接受 wechat-whitelist-state/v1）".to_owned());
    }
    validate_ip_field("current_ip", state.current_ip.as_deref())?;
    validate_ip_field("previous_ip", state.previous_ip.as_deref())?;
    if state
        .last_command
        .as_deref()
        .is_some_and(|cmd| cmd.chars().count() > MAX_COMMAND_CHARS)
    {
        return Err("last_command 超过 64 字符".to_owned());
    }
    Ok(())
}

fn parse_state(raw: &str) -> StateLoad {
    let state: WhitelistState = match serde_json::from_str(raw) {
        Ok(state) => state,
        Err(err) => {
            return StateLoad::Unreadable {
                reason: format!(
                    "状态文件不是合法 JSON（第 {} 行第 {} 列）",
                    err.line(),
                    err.column()
                ),
            };
        }
    };
    match validate_state(&state) {
        Ok(()) => StateLoad::Loaded(state),
        Err(reason) => StateLoad::Unreadable { reason },
    }
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), WhitelistStoreError> {
    let parent = path
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent).map_err(|err| io_error(parent, err))?;
    let mut temp = tempfile::NamedTempFile::new_in(parent).map_err(|err| io_error(path, err))?;
    temp.write_all(bytes).map_err(|err| io_error(path, err))?;
    temp.as_file()
        .sync_all()
        .map_err(|err| io_error(path, err))?;
    temp.persist(path)
        .map_err(|err| io_error(path, err.error))?;
    Ok(())
}

fn lock_with_deadline(guard: &File, lock_path: &Path) -> Result<(), WhitelistStoreError> {
    let deadline = Instant::now() + Duration::from_millis(LOCK_WAIT_LIMIT_MS);
    loop {
        match fs2::FileExt::try_lock_exclusive(guard) {
            Ok(()) => return Ok(()),
            Err(err) if err.kind() == ErrorKind::WouldBlock => {
                if Instant::now() >= deadline {
                    return Err(WhitelistStoreError::LockTimeout {
                        waited_ms: LOCK_WAIT_LIMIT_MS,
                    });
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(err) => return Err(io_error(lock_path, err)),
        }
    }
}

fn acquire_lock(lock_path: &Path) -> Result<File, WhitelistStoreError> {
    if let Some(parent) = lock_path.parent().filter(|dir| !dir.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(|err| io_error(parent, err))?;
    }
    let guard = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(lock_path)
        .map_err(|err| io_error(lock_path, err))?;
    lock_with_deadline(&guard, lock_path)?;
    Ok(guard)
}

/// 状态文件仓库：`.moonpub/wechat-whitelist-state.json` + 同目录短锁。
#[derive(Debug, Clone)]
pub struct WhitelistStateStore {
    root: PathBuf,
}

impl WhitelistStateStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn state_dir(&self) -> PathBuf {
        self.root.join(WHITELIST_DIR)
    }

    pub fn state_path(&self) -> PathBuf {
        self.state_dir().join(WHITELIST_STATE_FILE)
    }

    pub fn lock_path(&self) -> PathBuf {
        self.state_dir().join(WHITELIST_STATE_LOCK_FILE)
    }

    pub fn corrupt_path(&self, now: u64) -> PathBuf {
        self.state_dir()
            .join(format!("wechat-whitelist-state.corrupt-{now}.json"))
    }

    /// 读取状态；缺失返回 `Missing`，损坏/未知版本返回 `Unreadable{reason}`。
    pub fn load(&self) -> StateLoad {
        match fs::read_to_string(self.state_path()) {
            Ok(raw) => parse_state(&raw),
            Err(err) if err.kind() == ErrorKind::NotFound => StateLoad::Missing,
            Err(err) => StateLoad::Unreadable {
                reason: format!("读取状态文件失败: {err}"),
            },
        }
    }

    /// 把损坏状态原样转存到 `.corrupt-<epoch>.json`，同目录至多保留一份。
    pub fn backup_corrupt(&self, now: u64) -> Result<(), WhitelistStoreError> {
        let source = self.state_path();
        if !source.exists() {
            return Ok(());
        }
        self.prune_corrupt_backups();
        let target = self.corrupt_path(now);
        fs::rename(&source, &target).map_err(|err| io_error(&source, err))
    }

    fn prune_corrupt_backups(&self) {
        let Ok(entries) = fs::read_dir(self.state_dir()) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with("wechat-whitelist-state.corrupt-") && name.ends_with(".json") {
                let _ = fs::remove_file(entry.path());
            }
        }
    }

    fn persist_state(
        &self,
        state: &WhitelistState,
        backup_corrupt_at: Option<u64>,
    ) -> Result<(), WhitelistStoreError> {
        validate_state(state).map_err(WhitelistStoreError::Validation)?;
        if let Some(now) = backup_corrupt_at
            && matches!(self.load(), StateLoad::Unreadable { .. })
        {
            self.backup_corrupt(now)?;
        }
        let mut bytes = serde_json::to_vec_pretty(state)
            .map_err(|err| WhitelistStoreError::Validation(err.to_string()))?;
        bytes.push(b'\n');
        write_atomic(&self.state_path(), &bytes)
    }

    fn current_or_new(&self) -> WhitelistState {
        match self.load() {
            StateLoad::Loaded(state) => state,
            _ => WhitelistState::default(),
        }
    }

    /// 加锁后写入完整状态（损坏文件先备份再写）。
    pub fn save(&self, state: &WhitelistState) -> Result<(), WhitelistStoreError> {
        let _lock = acquire_lock(&self.lock_path())?;
        self.persist_state(state, Some(now_secs()))
    }

    /// 记录一次 40164 观测：`current_ip` 只在解析成功时更新，
    /// 旧值不同则降为 `previous_ip`（至多保留一个）。
    pub fn record_block(
        &self,
        current_ip: Option<&str>,
        errcode: i64,
        command: &str,
        now: u64,
    ) -> Result<(), WhitelistStoreError> {
        let _lock = acquire_lock(&self.lock_path())?;
        let mut state = self.current_or_new();
        if let Some(observed) = normalize_ip(current_ip) {
            if let Some(old) = state.current_ip.as_deref()
                && old != observed
            {
                state.previous_ip = Some(old.to_owned());
            }
            state.current_ip = Some(observed);
        }
        state.channel = Channel::Appsecret;
        state.whitelist_blocked = true;
        state.last_errcode = Some(errcode);
        state.last_observed_at = Some(now);
        state.last_command = Some(truncate_command(command));
        self.persist_state(&state, Some(now))
    }

    /// 记录一次真实 API 成功：清阻塞态与写入成功时间，保留旧 IP 与标记。
    pub fn record_success(&self, command: &str, now: u64) -> Result<(), WhitelistStoreError> {
        let _lock = acquire_lock(&self.lock_path())?;
        let mut state = self.current_or_new();
        state.channel = Channel::Appsecret;
        state.whitelist_blocked = false;
        state.last_success_at = Some(now);
        state.last_command = Some(truncate_command(command));
        self.persist_state(&state, Some(now))
    }

    /// 用户口头标记「我已加白」：只写时间戳，绝不清 `whitelist_blocked`。
    pub fn record_user_marked_added(&self, now: u64) -> Result<(), WhitelistStoreError> {
        let _lock = acquire_lock(&self.lock_path())?;
        let mut state = self.current_or_new();
        state.user_marked_added_at = Some(now);
        self.persist_state(&state, Some(now))
    }

    /// 清空状态：只删状态文件（损坏文件先备份），不触碰回执文件。
    pub fn clear(&self) -> Result<(), WhitelistStoreError> {
        self.clear_at(now_secs())
    }

    pub fn clear_at(&self, now: u64) -> Result<(), WhitelistStoreError> {
        let _lock = acquire_lock(&self.lock_path())?;
        match self.load() {
            StateLoad::Missing => Ok(()),
            StateLoad::Unreadable { .. } => self.backup_corrupt(now),
            StateLoad::Loaded(_) => {
                fs::remove_file(self.state_path()).map_err(|err| io_error(&self.state_path(), err))
            }
        }
    }
}

/// 浏览器辅助保存结果的诚实枚举（Phase 2 使用，未见目标 IP 不得宣称验证成功）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SaveResult {
    NotAttempted,
    SavedUnverified,
    ReadbackMismatch,
    ReadbackVerified,
}

/// 浏览器辅助的一行审计回执；字段顺序固定，无任何凭据/cookie。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserAssistReceipt {
    pub schema_version: String,
    pub command: String,
    pub target_ip: String,
    pub page_verified: bool,
    pub user_confirmed_write: bool,
    pub save_result: SaveResult,
    pub api_verified: bool,
    pub timestamp: u64,
}

impl BrowserAssistReceipt {
    pub fn initial(command: &str, target_ip: &str, timestamp: u64) -> Self {
        Self {
            schema_version: WHITELIST_RECEIPT_SCHEMA_VERSION.to_owned(),
            command: truncate_command(command),
            target_ip: target_ip.trim().to_owned(),
            page_verified: false,
            user_confirmed_write: false,
            save_result: SaveResult::NotAttempted,
            api_verified: false,
            timestamp,
        }
    }
}

fn validate_receipt(receipt: &BrowserAssistReceipt) -> Result<(), WhitelistStoreError> {
    if receipt.schema_version != WHITELIST_RECEIPT_SCHEMA_VERSION {
        return Err(WhitelistStoreError::Validation(format!(
            "不支持的 receipt schema_version `{}`",
            receipt.schema_version
        )));
    }
    let command_chars = receipt.command.chars().count();
    if command_chars == 0 || command_chars > MAX_COMMAND_CHARS {
        return Err(WhitelistStoreError::Validation(format!(
            "command 长度必须在 1..={MAX_COMMAND_CHARS} 字符之间"
        )));
    }
    if receipt.target_ip.parse::<IpAddr>().is_err() {
        return Err(WhitelistStoreError::Validation(format!(
            "target_ip `{}` 不是合法 IP 字面量",
            receipt.target_ip
        )));
    }
    Ok(())
}

fn parse_receipt_line(line: &str) -> Option<BrowserAssistReceipt> {
    let receipt: BrowserAssistReceipt = serde_json::from_str(line).ok()?;
    validate_receipt(&receipt).ok()?;
    Some(receipt)
}

/// 回执文件仓库：单行 JSON 追加、坏行跳过、最多保留最近 50 条。
#[derive(Debug, Clone)]
pub struct WhitelistReceiptStore {
    root: PathBuf,
}

impl WhitelistReceiptStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn receipts_path(&self) -> PathBuf {
        self.root.join(WHITELIST_DIR).join(WHITELIST_RECEIPTS_FILE)
    }

    /// 读取全部合法回执（跳过坏行与未知 schema_version）；读不到返回空。
    pub fn load_receipts(&self) -> Vec<BrowserAssistReceipt> {
        let Ok(raw) = fs::read_to_string(self.receipts_path()) else {
            return Vec::new();
        };
        raw.lines()
            .filter_map(parse_receipt_line)
            .collect::<Vec<_>>()
    }

    /// 追加一条回执：先校验（非法不落半行），单行 JSON 追加；
    /// 超过 50 条时只保留最新 50 条并原子重写。写失败返回软错误。
    pub fn append_receipt(
        &self,
        receipt: &BrowserAssistReceipt,
    ) -> Result<(), WhitelistStoreError> {
        validate_receipt(receipt)?;
        let path = self.receipts_path();
        let parent = path
            .parent()
            .filter(|dir| !dir.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        fs::create_dir_all(parent).map_err(|err| io_error(parent, err))?;
        let mut line = serde_json::to_string(receipt)
            .map_err(|err| WhitelistStoreError::Validation(err.to_string()))?;
        line.push('\n');
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .map_err(|err| io_error(&path, err))?;
        file.write_all(line.as_bytes())
            .map_err(|err| io_error(&path, err))?;
        file.sync_all().map_err(|err| io_error(&path, err))?;
        self.rotate_if_needed(&path)
    }

    /// 以 `timestamp` 为键 upsert 本次回执：先移除同一 timestamp 的旧行，
    /// 再追加 `receipt` 并原子重写；超过 50 条时只保留最新 50 条。
    ///
    /// 用于「开始先落一行 not_attempted，结束时用同一 timestamp 换成最终结果」，
    /// 保证一次辅助流程在回执文件里有且仅有一条本次回执。
    pub fn replace_receipt_at(
        &self,
        timestamp: u64,
        receipt: &BrowserAssistReceipt,
    ) -> Result<(), WhitelistStoreError> {
        validate_receipt(receipt)?;
        let path = self.receipts_path();
        let parent = path
            .parent()
            .filter(|dir| !dir.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        fs::create_dir_all(parent).map_err(|err| io_error(parent, err))?;
        let mut receipts = self.load_receipts();
        receipts.retain(|existing| existing.timestamp != timestamp);
        receipts.push(receipt.clone());
        if receipts.len() > MAX_RECEIPTS {
            let drop_count = receipts.len() - MAX_RECEIPTS;
            receipts.drain(..drop_count);
        }
        let body = serialize_receipts(&receipts)?;
        write_atomic(&path, body.as_bytes())
    }

    fn rotate_if_needed(&self, path: &Path) -> Result<(), WhitelistStoreError> {
        let receipts = self.load_receipts();
        if receipts.len() <= MAX_RECEIPTS {
            return Ok(());
        }
        let kept = &receipts[receipts.len() - MAX_RECEIPTS..];
        let body = serialize_receipts(kept)?;
        write_atomic(path, body.as_bytes())
    }
}

fn serialize_receipts(receipts: &[BrowserAssistReceipt]) -> Result<String, WhitelistStoreError> {
    let mut body = String::new();
    for receipt in receipts {
        let line = serde_json::to_string(receipt)
            .map_err(|err| WhitelistStoreError::Validation(err.to_string()))?;
        body.push_str(&line);
        body.push('\n');
    }
    Ok(body)
}

/// 漂移判据：仅有 `current_ip` 且与期望出口/上次 IP 对照不同才算漂移。
pub fn drift_detected(
    current_ip: Option<&str>,
    previous_ip: Option<&str>,
    expected_egress_ip: Option<IpAddr>,
) -> bool {
    let Some(current) = current_ip.and_then(|value| value.trim().parse::<IpAddr>().ok()) else {
        return false;
    };
    if expected_egress_ip.is_some_and(|expected| expected != current) {
        return true;
    }
    previous_ip
        .and_then(|value| value.trim().parse::<IpAddr>().ok())
        .is_some_and(|previous| previous != current)
}

/// 可安全重建的原命令：必须以 `moonpub ` 开头、不含换行，
/// 且绝不能只把人指回不涉及白名单的 `moonpub wechat-health`。
pub fn safe_rebuilt_command(candidate: Option<&str>) -> Option<&str> {
    let trimmed = candidate?.trim();
    let starts_with_cli = trimmed.starts_with("moonpub ");
    let has_control = trimmed.contains('\n') || trimmed.contains('\r');
    let is_health_only =
        trimmed == "moonpub wechat-health" || trimmed.starts_with("moonpub wechat-health ");
    if starts_with_cli && !has_control && !is_health_only {
        Some(trimmed)
    } else {
        None
    }
}

/// 本次 40164 的观测事实（由错误层/运行层提供）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WhitelistObservation {
    pub errcode: i64,
    pub current_ip: Option<String>,
    pub command: Option<String>,
    pub cookie_supported: bool,
}

/// 建议动作类型；顺序固定：`stabilize_egress` → `add_to_whitelist`
/// → `rerun_command` → `switch_channel`。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionKind {
    StabilizeEgress,
    AddToWhitelist,
    RerunCommand,
    SwitchChannel,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SuggestedAction {
    pub kind: ActionKind,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
}

/// 40164 的同源诊断：错误文本、`error/v1` 与 doctor 视图都从这里派生。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhitelistDiagnosis {
    pub drift_detected: bool,
    pub retryable: bool,
    pub channel: Channel,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_ip: Option<String>,
    pub suggested_actions: Vec<SuggestedAction>,
    pub diagnosed_at: u64,
}

fn add_to_whitelist_description(current_ip: Option<&str>) -> String {
    match current_ip {
        Some(ip) => format!(
            "当前出口 IP 为 {ip}：登录微信公众平台后台，进入「设置与开发 → 基本配置 → IP 白名单」，把该 IP 添加到白名单并保存。"
        ),
        None => "本次错误未解析出当前出口 IP：登录微信公众平台后台「设置与开发 → 基本配置 → IP 白名单」对照查看当前 IP，或等待下一次 40164 报错取得后再添加。".to_owned(),
    }
}

fn rerun_description(user_marked_added: bool) -> String {
    if user_marked_added {
        "你已标记「我已加白」：重新运行下面的命令验证；若仍报 40164，请核对当前出口 IP 是否与白名单一致。".to_owned()
    } else {
        "把当前出口 IP 加入白名单后，重新运行下面的命令验证。".to_owned()
    }
}

fn switch_channel_action(observation: &WhitelistObservation) -> SuggestedAction {
    let is_wechat_image = observation.command.as_deref() == Some("wechat-image");
    if is_wechat_image && !observation.cookie_supported {
        return SuggestedAction {
            kind: ActionKind::SwitchChannel,
            description: "wechat-image 的 cookie 通道尚未支持：改用 `moonpub test-yulan --tupian` 或 `moonpub publish-tupian` 作为替代路径，或先加白出口 IP 后继续用 appsecret。".to_owned(),
            command: None,
        };
    }
    SuggestedAction {
        kind: ActionKind::SwitchChannel,
        description: "改走 cookie 通道（不受 IP 白名单约束）：先运行 `moonpub login` 扫码登录，再设置 `WECHAT_AUTH_METHOD=cookie`；当前支持 cookie 的命令为 push / ship / delete-draft。".to_owned(),
        command: observation
            .cookie_supported
            .then(|| "moonpub login".to_owned()),
    }
}

impl WhitelistDiagnosis {
    /// 由状态 + 本次 40164 观测 + 配置同源派生诊断（纯函数，不联网）。
    pub fn from_state_and_error(
        state: &WhitelistState,
        error: &WhitelistObservation,
        settings: &WhitelistSettings,
        channel: Channel,
        now: u64,
        rebuilt_command: Option<&str>,
    ) -> Self {
        let current_ip = normalize_ip(error.current_ip.as_deref());
        let drift = drift_detected(
            current_ip.as_deref(),
            state.previous_ip.as_deref(),
            settings.expected_egress_ip,
        );
        let mut suggested_actions = Vec::new();
        if drift {
            suggested_actions.push(SuggestedAction {
                kind: ActionKind::StabilizeEgress,
                description: "检测到公网出口 IP 漂移：先固定出口（关闭或固定系统代理、避免移动网络/ISP 出口变化），不要无限累积历史 IP 白名单。".to_owned(),
                command: None,
            });
        }
        suggested_actions.push(SuggestedAction {
            kind: ActionKind::AddToWhitelist,
            description: add_to_whitelist_description(current_ip.as_deref()),
            command: None,
        });
        if let Some(command) = safe_rebuilt_command(rebuilt_command) {
            suggested_actions.push(SuggestedAction {
                kind: ActionKind::RerunCommand,
                description: rerun_description(state.user_marked_added_at.is_some()),
                command: Some(command.to_owned()),
            });
        }
        suggested_actions.push(switch_channel_action(error));
        Self {
            drift_detected: drift,
            retryable: false,
            channel,
            current_ip,
            suggested_actions,
            diagnosed_at: now,
        }
    }

    /// 可重建则回退到原命令，否则回退 `moonpub doctor`；绝不返回 `moonpub wechat-health`。
    pub fn next_step(&self, rebuilt_command: Option<&str>) -> String {
        safe_rebuilt_command(rebuilt_command)
            .unwrap_or("moonpub doctor")
            .to_owned()
    }
}

/// `doctor` / `wechat-health` 共享的白名单只读视图。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhitelistView {
    pub schema_version: String,
    pub state_readable: bool,
    pub state_path: String,
    pub whitelist_blocked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_ip: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_ip: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_errcode: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_observed_at: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_success_at: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_command: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_marked_added_at: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_egress_ip: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drift_detected: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unreadable_reason: Option<String>,
}

impl Default for WhitelistView {
    fn default() -> Self {
        Self {
            schema_version: WHITELIST_STATE_SCHEMA_VERSION.to_owned(),
            state_readable: true,
            state_path: format!("{WHITELIST_DIR}/{WHITELIST_STATE_FILE}"),
            whitelist_blocked: false,
            current_ip: None,
            previous_ip: None,
            last_errcode: None,
            last_observed_at: None,
            last_success_at: None,
            last_command: None,
            user_marked_added_at: None,
            expected_egress_ip: None,
            drift_detected: None,
            unreadable_reason: None,
        }
    }
}

fn display_state_path(store: &WhitelistStateStore) -> String {
    let shown = store.state_path().display().to_string();
    shown.strip_prefix("./").unwrap_or(&shown).to_owned()
}

/// 由三态读取结果派生视图：缺失=可读且未阻塞，损坏=不可读且保守视为阻塞。
pub fn view_from_load(
    load: &StateLoad,
    state_path: String,
    settings: &WhitelistSettings,
) -> WhitelistView {
    let expected_egress_ip = settings.expected_egress_ip.map(|ip| ip.to_string());
    let base = WhitelistView {
        state_path,
        expected_egress_ip,
        ..WhitelistView::default()
    };
    match load {
        StateLoad::Missing => base,
        StateLoad::Unreadable { reason } => WhitelistView {
            state_readable: false,
            whitelist_blocked: true,
            unreadable_reason: Some(reason.clone()),
            ..base
        },
        StateLoad::Loaded(state) => {
            let drift = state_current_drift(state, settings);
            WhitelistView {
                current_ip: state.current_ip.clone(),
                previous_ip: state.previous_ip.clone(),
                whitelist_blocked: state.whitelist_blocked,
                last_errcode: state.last_errcode,
                last_observed_at: state.last_observed_at,
                last_success_at: state.last_success_at,
                last_command: state.last_command.clone(),
                user_marked_added_at: state.user_marked_added_at,
                drift_detected: drift,
                ..base
            }
        }
    }
}

fn state_current_drift(state: &WhitelistState, settings: &WhitelistSettings) -> Option<bool> {
    normalize_ip(state.current_ip.as_deref())?;
    Some(drift_detected(
        state.current_ip.as_deref(),
        state.previous_ip.as_deref(),
        settings.expected_egress_ip,
    ))
}

/// 直接从状态仓库读取并派生视图（`doctor` / `wechat-health` 用）。
pub fn view_from_store(store: &WhitelistStateStore, settings: &WhitelistSettings) -> WhitelistView {
    let load = store.load();
    view_from_load(&load, display_state_path(store), settings)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let root = std::env::temp_dir().join(format!("moonpub-wl-{name}-{nanos}"));
        fs::create_dir_all(&root).expect("create temp root");
        root
    }

    fn settings(expected: Option<&str>) -> WhitelistSettings {
        WhitelistSettings {
            policy: WhitelistPolicy::Guide,
            expected_egress_ip: expected.map(|ip| ip.parse::<IpAddr>().expect("valid ip")),
        }
    }

    fn observation(command: &str, cookie_supported: bool) -> WhitelistObservation {
        WhitelistObservation {
            errcode: 40164,
            current_ip: None,
            command: Some(command.to_owned()),
            cookie_supported,
        }
    }

    #[test]
    fn policy_parsing_is_trimmed_and_case_insensitive() {
        assert_eq!(parse_policy(" Guide ").unwrap(), WhitelistPolicy::Guide);
        assert_eq!(
            parse_policy("  BROWSER_ASSIST\t").unwrap(),
            WhitelistPolicy::BrowserAssist
        );
        let err = parse_policy("auto").unwrap_err();
        assert_eq!(
            err,
            WhitelistConfigError::InvalidPolicy {
                value: "auto".to_owned()
            }
        );
        assert!(matches!(err, WhitelistConfigError::InvalidPolicy { .. }));
    }

    #[test]
    fn blank_setting_is_treated_as_unset() {
        let merged = merge_settings(
            Some("browser_assist"),
            Some("1.2.3.4"),
            Some("   "),
            Some("\t"),
        )
        .unwrap();
        assert_eq!(merged.policy, WhitelistPolicy::BrowserAssist);
        assert_eq!(merged.expected_egress_ip, Some("1.2.3.4".parse().unwrap()));

        let overridden = merge_settings(
            Some("guide"),
            Some("1.2.3.4"),
            Some("browser_assist"),
            Some("2001:db8::1"),
        )
        .unwrap();
        assert_eq!(overridden.policy, WhitelistPolicy::BrowserAssist);
        assert_eq!(
            overridden.expected_egress_ip,
            Some("2001:db8::1".parse().unwrap())
        );

        let default = merge_settings(None, None, None, None).unwrap();
        assert_eq!(default.policy, WhitelistPolicy::Guide);
        assert_eq!(default.expected_egress_ip, None);
    }

    #[test]
    fn expected_ip_accepts_ipv4_and_ipv6_and_rejects_garbage() {
        assert_eq!(
            parse_expected_ip(" 1.2.3.4 ").unwrap().to_string(),
            "1.2.3.4"
        );
        assert_eq!(
            parse_expected_ip("2001:db8::1").unwrap().to_string(),
            "2001:db8::1"
        );
        for garbage in ["1.2.3", "not-an-ip", "1.2.3.4:443", ""] {
            assert!(
                matches!(
                    parse_expected_ip(garbage),
                    Err(WhitelistConfigError::InvalidExpectedIp { .. })
                ),
                "{garbage} must be rejected"
            );
        }
    }

    #[test]
    fn failure_phase_is_marked_by_call_site_not_error_text() {
        assert_eq!(
            FailurePhase::from_operation("get_access_token"),
            FailurePhase::BeforeSideEffects
        );
        assert!(FailurePhase::from_operation("get_access_token").allows_confirmed_retry());
        for op in ["image/get", "draft/add", "preview", "freepublish"] {
            assert_eq!(
                FailurePhase::from_operation(op),
                FailurePhase::AfterSideEffects
            );
            assert!(!FailurePhase::from_operation(op).allows_confirmed_retry());
        }
    }

    #[test]
    fn state_roundtrip_and_atomic_replace() {
        let root = temp_root("roundtrip");
        let store = WhitelistStateStore::new(&root);
        let state = WhitelistState {
            current_ip: Some("1.2.3.4".to_owned()),
            whitelist_blocked: true,
            last_errcode: Some(40164),
            last_command: Some("push".to_owned()),
            ..Default::default()
        };
        store.save(&state).unwrap();
        assert_eq!(store.load(), StateLoad::Loaded(state.clone()));

        store.record_success("push", 77).unwrap();
        let StateLoad::Loaded(after) = store.load() else {
            panic!("state must be readable");
        };
        assert!(!after.whitelist_blocked);
        assert_eq!(after.last_success_at, Some(77));
        assert_eq!(after.current_ip, Some("1.2.3.4".to_owned()));
        let raw = fs::read_to_string(store.state_path()).unwrap();
        assert!(raw.ends_with('\n'));
        let leftover = root
            .join(WHITELIST_DIR)
            .read_dir()
            .unwrap()
            .flatten()
            .any(|entry| entry.file_name().to_string_lossy().contains("tmp"));
        assert!(!leftover);
        let corrupt = root
            .join(WHITELIST_DIR)
            .read_dir()
            .unwrap()
            .flatten()
            .filter(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("wechat-whitelist-state.corrupt-")
            })
            .count();
        assert_eq!(corrupt, 0);
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn state_keeps_only_current_and_one_previous_ip() {
        let root = temp_root("ips");
        let store = WhitelistStateStore::new(&root);
        store
            .record_block(Some("1.1.1.1"), 40164, "push", 10)
            .unwrap();
        store
            .record_block(Some("2.2.2.2"), 40164, "push", 20)
            .unwrap();
        let StateLoad::Loaded(first) = store.load() else {
            panic!("readable");
        };
        assert_eq!(first.current_ip.as_deref(), Some("2.2.2.2"));
        assert_eq!(first.previous_ip.as_deref(), Some("1.1.1.1"));

        store
            .record_block(Some("3.3.3.3"), 40164, "push", 30)
            .unwrap();
        let StateLoad::Loaded(second) = store.load() else {
            panic!("readable");
        };
        assert_eq!(second.current_ip.as_deref(), Some("3.3.3.3"));
        assert_eq!(second.previous_ip.as_deref(), Some("2.2.2.2"));

        store.record_block(None, 40164, "push", 40).unwrap();
        let StateLoad::Loaded(third) = store.load() else {
            panic!("readable");
        };
        assert_eq!(third.current_ip.as_deref(), Some("3.3.3.3"));
        assert_eq!(third.previous_ip.as_deref(), Some("2.2.2.2"));
        assert_eq!(third.last_observed_at, Some(40));
        assert!(third.whitelist_blocked);
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn corrupt_or_unknown_state_degrades_without_fabricating_ip() {
        let root = temp_root("corrupt");
        let store = WhitelistStateStore::new(&root);
        fs::create_dir_all(store.state_dir()).unwrap();
        fs::write(store.state_path(), "{not json SECRET_SAMPLE").unwrap();
        let StateLoad::Unreadable { reason } = store.load() else {
            panic!("must be unreadable");
        };
        assert!(reason.contains("不是合法 JSON"), "{reason}");
        assert!(!reason.contains("SECRET_SAMPLE"), "{reason}");

        fs::write(
            store.state_path(),
            r#"{"schema_version":"wechat-whitelist-state/v99","channel":"appsecret","whitelist_blocked":false}"#,
        )
        .unwrap();
        let StateLoad::Unreadable { reason } = store.load() else {
            panic!("unknown schema must be unreadable");
        };
        assert!(reason.contains("schema_version"), "{reason}");

        fs::write(
            store.state_path(),
            r#"{"schema_version":"wechat-whitelist-state/v1","channel":"appsecret","current_ip":"not-an-ip","whitelist_blocked":false}"#,
        )
        .unwrap();
        let StateLoad::Unreadable { reason } = store.load() else {
            panic!("invalid ip must be unreadable");
        };
        assert!(reason.contains("current_ip"), "{reason}");
        assert!(!reason.contains("not-an-ip"), "{reason}");
        let view = view_from_store(&store, &settings(None));
        assert!(!view.state_readable);
        assert!(view.whitelist_blocked);
        assert_eq!(view.current_ip, None);
        assert!(view.unreadable_reason.is_some());

        // 后续写前先把损坏文件备份，不静默覆盖。
        store
            .record_block(Some("5.6.7.8"), 40164, "push", 100)
            .unwrap();
        assert!(store.corrupt_path(100).exists());
        let StateLoad::Loaded(state) = store.load() else {
            panic!("fresh state after backup");
        };
        assert_eq!(state.current_ip.as_deref(), Some("5.6.7.8"));
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn mark_added_never_clears_blocked() {
        let root = temp_root("mark");
        let store = WhitelistStateStore::new(&root);
        store
            .record_block(Some("1.2.3.4"), 40164, "push", 10)
            .unwrap();
        store.record_user_marked_added(55).unwrap();
        let StateLoad::Loaded(state) = store.load() else {
            panic!("readable");
        };
        assert_eq!(state.user_marked_added_at, Some(55));
        assert!(state.whitelist_blocked);
        assert_eq!(state.current_ip.as_deref(), Some("1.2.3.4"));
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn clear_removes_state_only() {
        let root = temp_root("clear");
        let state_store = WhitelistStateStore::new(&root);
        let receipt_store = WhitelistReceiptStore::new(&root);
        state_store
            .record_block(Some("1.2.3.4"), 40164, "push", 10)
            .unwrap();
        let receipt = BrowserAssistReceipt::initial("push", "1.2.3.4", 10);
        receipt_store.append_receipt(&receipt).unwrap();
        state_store.clear_at(99).unwrap();
        assert_eq!(state_store.load(), StateLoad::Missing);
        assert_eq!(receipt_store.load_receipts(), vec![receipt]);
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn state_lock_timeout_reports_without_blocking() {
        let root = temp_root("lock");
        let store = WhitelistStateStore::new(&root);
        let guard = acquire_lock(&store.lock_path()).unwrap();
        let started = Instant::now();
        let (tx, rx) = std::sync::mpsc::channel();
        let blocking_store = store.clone();
        let handle = std::thread::spawn(move || {
            let _ = tx.send(blocking_store.record_success("push", 10));
        });
        let err = rx
            .recv_timeout(Duration::from_secs(5))
            .expect("lock wait must be bounded")
            .unwrap_err();
        assert!(
            matches!(err, WhitelistStoreError::LockTimeout { .. }),
            "{err}"
        );
        assert!(
            started.elapsed() >= Duration::from_millis(100),
            "lock wait returned too early: {:?}",
            started.elapsed()
        );
        assert!(err.to_string().contains("状态未记录"));
        handle.join().unwrap();
        drop(guard);
        store.record_success("push", 10).unwrap();
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn receipts_skip_bad_lines() {
        let root = temp_root("bad-lines");
        let store = WhitelistReceiptStore::new(&root);
        fs::create_dir_all(root.join(WHITELIST_DIR)).unwrap();
        let good =
            serde_json::to_string(&BrowserAssistReceipt::initial("push", "1.2.3.4", 1)).unwrap();
        let unknown_version = r#"{"schema_version":"wechat-whitelist-receipt/v9","command":"push","target_ip":"1.2.3.4","page_verified":false,"user_confirmed_write":false,"save_result":"not_attempted","api_verified":false,"timestamp":2}"#;
        let raw = format!("{good}\nnot json\n{unknown_version}\n{good}\n");
        fs::write(store.receipts_path(), raw).unwrap();
        let loaded = store.load_receipts();
        assert_eq!(loaded.len(), 2);
        assert!(loaded.iter().all(|receipt| receipt.target_ip == "1.2.3.4"));
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn receipt_rejects_non_ip_target_and_oversized_command() {
        let root = temp_root("validate");
        let store = WhitelistReceiptStore::new(&root);
        let bad_ip = BrowserAssistReceipt::initial("push", "not-an-ip", 1);
        assert!(matches!(
            store.append_receipt(&bad_ip),
            Err(WhitelistStoreError::Validation(_))
        ));
        let long_command = "x".repeat(MAX_COMMAND_CHARS + 1);
        let mut oversized = BrowserAssistReceipt::initial("push", "1.2.3.4", 1);
        oversized.command = long_command;
        assert!(matches!(
            store.append_receipt(&oversized),
            Err(WhitelistStoreError::Validation(_))
        ));
        let empty = BrowserAssistReceipt::initial("", "1.2.3.4", 1);
        assert!(matches!(
            store.append_receipt(&empty),
            Err(WhitelistStoreError::Validation(_))
        ));
        assert!(!store.receipts_path().exists());
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn receipt_append_is_single_complete_line() {
        let root = temp_root("single-line");
        let store = WhitelistReceiptStore::new(&root);
        let receipt = BrowserAssistReceipt::initial("push", "2001:db8::1", 42);
        store.append_receipt(&receipt).unwrap();
        let raw = fs::read_to_string(store.receipts_path()).unwrap();
        assert_eq!(raw.lines().count(), 1);
        assert!(raw.ends_with('\n'));
        assert!(raw.starts_with(
            r#"{"schema_version":"wechat-whitelist-receipt/v1","command":"push","target_ip":"2001:db8::1","page_verified":false,"user_confirmed_write":false,"save_result":"not_attempted","api_verified":false,"timestamp":42}"#
        ));
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn receipt_rotation_keeps_latest_fifty() {
        let root = temp_root("rotate");
        let store = WhitelistReceiptStore::new(&root);
        for index in 0..55u64 {
            let receipt = BrowserAssistReceipt::initial(&format!("push-{index}"), "1.2.3.4", index);
            store.append_receipt(&receipt).unwrap();
        }
        let loaded = store.load_receipts();
        assert_eq!(loaded.len(), MAX_RECEIPTS);
        assert_eq!(loaded.first().unwrap().command, "push-5");
        assert_eq!(loaded.last().unwrap().command, "push-54");
        assert_eq!(loaded.last().unwrap().timestamp, 54);
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn receipt_replace_at_upserts_same_timestamp_in_place() {
        let root = temp_root("upsert");
        let store = WhitelistReceiptStore::new(&root);
        store
            .append_receipt(&BrowserAssistReceipt::initial("push", "1.2.3.4", 10))
            .unwrap();
        let initial = BrowserAssistReceipt::initial("push", "1.2.3.4", 20);
        store.append_receipt(&initial).unwrap();
        let mut finished = initial.clone();
        finished.page_verified = true;
        store.replace_receipt_at(20, &finished).unwrap();
        let loaded = store.load_receipts();
        assert_eq!(loaded.len(), 2);
        assert_eq!(loaded[0].timestamp, 10);
        assert_eq!(loaded[1], finished);
        assert!(
            loaded
                .iter()
                .all(|item| item.timestamp != 20 || item == &finished)
        );
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn receipt_replace_at_rejects_invalid_and_keeps_rotation_bounded() {
        let root = temp_root("upsert-validate");
        let store = WhitelistReceiptStore::new(&root);
        for index in 0..MAX_RECEIPTS as u64 + 5 {
            let receipt = BrowserAssistReceipt::initial("push", "1.2.3.4", index);
            store.append_receipt(&receipt).unwrap();
        }
        let mut replacement = BrowserAssistReceipt::initial("push", "1.2.3.4", 1_000);
        replacement.page_verified = true;
        store.replace_receipt_at(1_000, &replacement).unwrap();
        let loaded = store.load_receipts();
        assert_eq!(loaded.len(), MAX_RECEIPTS);
        assert_eq!(loaded.last().unwrap(), &replacement);

        let bad = BrowserAssistReceipt::initial("push", "not-an-ip", 1_001);
        assert!(matches!(
            store.replace_receipt_at(1_001, &bad),
            Err(WhitelistStoreError::Validation(_))
        ));
        assert_eq!(store.load_receipts().len(), MAX_RECEIPTS);
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn diagnosis_marks_drift_and_orders_actions() {
        let state = WhitelistState {
            current_ip: Some("2.2.2.2".to_owned()),
            previous_ip: Some("1.1.1.1".to_owned()),
            whitelist_blocked: true,
            ..Default::default()
        };
        let mut obs = observation("push", true);
        obs.current_ip = Some("2.2.2.2".to_owned());
        let diagnosis = WhitelistDiagnosis::from_state_and_error(
            &state,
            &obs,
            &settings(None),
            Channel::Appsecret,
            1000,
            Some("moonpub push Articles/a.md"),
        );
        assert!(diagnosis.drift_detected);
        assert!(!diagnosis.retryable);
        assert_eq!(diagnosis.channel, Channel::Appsecret);
        assert_eq!(diagnosis.current_ip.as_deref(), Some("2.2.2.2"));
        let kinds: Vec<ActionKind> = diagnosis
            .suggested_actions
            .iter()
            .map(|action| action.kind)
            .collect();
        assert_eq!(
            kinds,
            vec![
                ActionKind::StabilizeEgress,
                ActionKind::AddToWhitelist,
                ActionKind::RerunCommand,
                ActionKind::SwitchChannel,
            ]
        );
        let add = &diagnosis.suggested_actions[1];
        assert!(add.description.contains("2.2.2.2"), "{}", add.description);
        assert!(add.description.contains("IP 白名单"), "{}", add.description);
        assert!(!add.description.contains("1.1.1.1"), "{}", add.description);
        assert_eq!(
            diagnosis.suggested_actions[2].command.as_deref(),
            Some("moonpub push Articles/a.md")
        );
        assert_eq!(
            diagnosis.suggested_actions[3].command.as_deref(),
            Some("moonpub login")
        );

        let clean = WhitelistDiagnosis::from_state_and_error(
            &WhitelistState::default(),
            &obs,
            &settings(None),
            Channel::Appsecret,
            1000,
            None,
        );
        assert!(!clean.drift_detected);
        assert_eq!(clean.suggested_actions[0].kind, ActionKind::AddToWhitelist);

        let expected_drift = WhitelistDiagnosis::from_state_and_error(
            &WhitelistState::default(),
            &obs,
            &settings(Some("9.9.9.9")),
            Channel::Appsecret,
            1000,
            None,
        );
        assert!(expected_drift.drift_detected);
        assert_eq!(
            expected_drift.suggested_actions[0].kind,
            ActionKind::StabilizeEgress
        );

        let image = WhitelistDiagnosis::from_state_and_error(
            &WhitelistState::default(),
            &observation("wechat-image", false),
            &settings(None),
            Channel::Appsecret,
            1000,
            None,
        );
        let switch = image.suggested_actions.last().unwrap();
        assert_eq!(switch.kind, ActionKind::SwitchChannel);
        assert_eq!(switch.command, None);
        assert!(switch.description.contains("test-yulan --tupian"));
        assert!(switch.description.contains("publish-tupian"));
    }

    #[test]
    fn diagnosis_without_observed_ip_never_fabricates_address() {
        let state = WhitelistState {
            current_ip: Some("1.1.1.1".to_owned()),
            previous_ip: Some("0.0.0.1".to_owned()),
            ..Default::default()
        };
        let obs = observation("push", true);
        let diagnosis = WhitelistDiagnosis::from_state_and_error(
            &state,
            &obs,
            &settings(Some("9.9.9.9")),
            Channel::Appsecret,
            1000,
            None,
        );
        assert_eq!(diagnosis.current_ip, None);
        assert!(!diagnosis.drift_detected);
        assert_eq!(
            diagnosis.suggested_actions[0].kind,
            ActionKind::AddToWhitelist
        );
        for action in &diagnosis.suggested_actions {
            for banned in ["1.1.1.1", "0.0.0.1", "9.9.9.9"] {
                assert!(
                    !action.description.contains(banned),
                    "{} leaked {banned}",
                    action.description
                );
            }
        }
        assert!(
            diagnosis.suggested_actions[0]
                .description
                .contains("对照查看当前 IP")
        );
    }

    #[test]
    fn diagnosis_next_step_uses_rebuilt_command_or_doctor() {
        let diagnosis = WhitelistDiagnosis::from_state_and_error(
            &WhitelistState::default(),
            &observation("push", true),
            &settings(None),
            Channel::Appsecret,
            1000,
            None,
        );
        assert_eq!(
            diagnosis.next_step(Some("moonpub push Articles/a.md")),
            "moonpub push Articles/a.md"
        );
        for fallback in [
            None,
            Some("moonpub wechat-health"),
            Some("moonpub wechat-health --json"),
            Some("echo hi"),
            Some("moonpub push\nrm -rf /"),
        ] {
            assert_eq!(diagnosis.next_step(fallback), "moonpub doctor");
        }
    }

    #[test]
    fn diagnosis_never_names_only_wechat_health() {
        let candidates = [
            None,
            Some("moonpub doctor"),
            Some("moonpub wechat-health"),
            Some("moonpub wechat-health --headed"),
            Some("moonpub push Articles/x.md"),
            Some("not moonpub"),
        ];
        for command in ["push", "wechat-image", "list-drafts"] {
            for cookie_supported in [true, false] {
                for rebuilt in candidates {
                    let diagnosis = WhitelistDiagnosis::from_state_and_error(
                        &WhitelistState::default(),
                        &observation(command, cookie_supported),
                        &settings(None),
                        Channel::Appsecret,
                        1000,
                        rebuilt,
                    );
                    let next_step = diagnosis.next_step(rebuilt);
                    assert!(next_step.starts_with("moonpub "), "{next_step}");
                    assert!(
                        !next_step.starts_with("moonpub wechat-health"),
                        "{next_step}"
                    );
                    for action in &diagnosis.suggested_actions {
                        if let Some(built) = action.command.as_deref() {
                            assert!(built.starts_with("moonpub "), "{built}");
                            assert!(!built.starts_with("moonpub wechat-health"), "{built}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn view_reports_missing_blocked_and_drift_tri_state() {
        let root = temp_root("view");
        let store = WhitelistStateStore::new(&root);
        let missing = view_from_store(&store, &settings(Some("1.2.3.4")));
        assert!(missing.state_readable);
        assert!(!missing.whitelist_blocked);
        assert_eq!(missing.current_ip, None);
        assert_eq!(missing.drift_detected, None);
        assert_eq!(missing.expected_egress_ip.as_deref(), Some("1.2.3.4"));

        store
            .record_block(Some("5.6.7.8"), 40164, "push", 10)
            .unwrap();
        let blocked = view_from_store(&store, &settings(Some("1.2.3.4")));
        assert!(blocked.state_readable);
        assert!(blocked.whitelist_blocked);
        assert_eq!(blocked.current_ip.as_deref(), Some("5.6.7.8"));
        assert_eq!(blocked.drift_detected, Some(true));
        assert_eq!(blocked.last_errcode, Some(40164));
        assert!(blocked.state_path.contains(WHITELIST_STATE_FILE));
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn sensitive_values_never_leak_into_serialized_state_or_receipts() {
        let raw_state = r#"{
            "schema_version": "wechat-whitelist-state/v1",
            "channel": "appsecret",
            "current_ip": "1.2.3.4",
            "whitelist_blocked": true,
            "secret": "WEAPP_SECRET_SAMPLE_9f3a",
            "access_token": "access_token=SAMPLE",
            "cookie": "session_cookie=SAMPLE"
        }"#;
        let StateLoad::Loaded(state) = parse_state(raw_state) else {
            panic!("state with unknown fields must still load");
        };
        let state_json = serde_json::to_string(&state).unwrap();
        let raw_receipt = r#"{
            "schema_version": "wechat-whitelist-receipt/v1",
            "command": "push",
            "target_ip": "1.2.3.4",
            "page_verified": false,
            "user_confirmed_write": false,
            "save_result": "not_attempted",
            "api_verified": false,
            "timestamp": 1,
            "secret": "WEAPP_SECRET_SAMPLE_9f3a",
            "access_token": "access_token=SAMPLE",
            "cookie": "session_cookie=SAMPLE"
        }"#;
        let Some(receipt) = parse_receipt_line(raw_receipt) else {
            panic!("receipt with unknown fields must still parse");
        };
        let receipt_json = serde_json::to_string(&receipt).unwrap();
        for sample in [
            "WEAPP_SECRET_SAMPLE_9f3a",
            "access_token=SAMPLE",
            "session_cookie=SAMPLE",
        ] {
            assert!(!state_json.contains(sample), "state leaked {sample}");
            assert!(!receipt_json.contains(sample), "receipt leaked {sample}");
        }
        assert!(!state_json.contains("\"secret\""), "{state_json}");
        assert!(!receipt_json.contains("\"cookie\""), "{receipt_json}");
        assert!(!state_json.contains("\"access_token\""), "{state_json}");
    }

    #[test]
    fn channel_and_policy_string_forms_roundtrip() {
        assert_eq!(Channel::Appsecret.as_str(), "appsecret");
        assert_eq!(Channel::Cookie.as_str(), "cookie");
        assert_eq!(Channel::parse(" Cookie "), Some(Channel::Cookie));
        assert_eq!(Channel::parse("APPSECRET"), Some(Channel::Appsecret));
        assert_eq!(Channel::parse("browser"), None);
        assert_eq!(Channel::parse(""), None);
        assert_eq!(WhitelistPolicy::Guide.as_str(), "guide");
        assert_eq!(WhitelistPolicy::BrowserAssist.as_str(), "browser_assist");
    }

    #[test]
    fn config_error_display_names_key_value_and_expected() {
        let policy = WhitelistConfigError::InvalidPolicy {
            value: "auto".to_owned(),
        }
        .to_string();
        assert!(policy.contains("whitelist_policy"), "{policy}");
        assert!(policy.contains("auto"), "{policy}");
        assert!(policy.contains("guide | browser_assist"), "{policy}");
        let ip = WhitelistConfigError::InvalidExpectedIp {
            value: "bad".to_owned(),
        }
        .to_string();
        assert!(ip.contains("expected_egress_ip"), "{ip}");
        assert!(ip.contains("bad"), "{ip}");
        assert!(ip.contains("IPv4 或 IPv6 字面量"), "{ip}");
    }

    #[test]
    fn store_error_display_and_source_expose_io_cause() {
        let timeout = WhitelistStoreError::LockTimeout { waited_ms: 150 };
        assert!(timeout.to_string().contains("状态未记录"));
        assert!(std::error::Error::source(&timeout).is_none());
        let validation = WhitelistStoreError::Validation("bad receipt".to_owned());
        assert_eq!(validation.to_string(), "bad receipt");
        assert!(std::error::Error::source(&validation).is_none());
        let io = WhitelistStoreError::Io {
            path: PathBuf::from("/tmp/whitelist-state.json"),
            source: io::Error::new(ErrorKind::PermissionDenied, "denied"),
        };
        let text = io.to_string();
        assert!(text.contains("/tmp/whitelist-state.json"), "{text}");
        assert!(text.contains("denied"), "{text}");
        let source = std::error::Error::source(&io).expect("io cause");
        assert!(source.to_string().contains("denied"));
    }

    #[test]
    fn store_paths_are_rooted_under_moonpub_dir() {
        let root = temp_root("paths");
        let state = WhitelistStateStore::new(&root);
        let dir = root.join(WHITELIST_DIR);
        assert_eq!(state.state_dir(), dir);
        assert_eq!(state.state_path(), dir.join(WHITELIST_STATE_FILE));
        assert_eq!(state.lock_path(), dir.join(WHITELIST_STATE_LOCK_FILE));
        assert_eq!(
            state.corrupt_path(42),
            dir.join("wechat-whitelist-state.corrupt-42.json")
        );
        let receipts = WhitelistReceiptStore::new(&root);
        assert_eq!(receipts.receipts_path(), dir.join(WHITELIST_RECEIPTS_FILE));
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn load_reports_unreadable_when_state_path_is_a_directory() {
        let root = temp_root("state-dir");
        let store = WhitelistStateStore::new(&root);
        fs::create_dir_all(store.state_path()).unwrap();
        let StateLoad::Unreadable { reason } = store.load() else {
            panic!("directory at state path must be unreadable");
        };
        assert!(reason.contains("读取状态文件失败"), "{reason}");
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn atomic_write_creates_missing_parent_dirs() {
        let root = temp_root("atomic");
        let target = root.join("nested").join("dir").join("state.json");
        write_atomic(&target, b"{}\n").unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap(), "{}\n");
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn state_validation_enforces_command_length_boundary() {
        let root = temp_root("state-cmd-len");
        let store = WhitelistStateStore::new(&root);
        let at_limit = WhitelistState {
            last_command: Some("x".repeat(MAX_COMMAND_CHARS)),
            ..Default::default()
        };
        store.save(&at_limit).unwrap();
        assert_eq!(store.load(), StateLoad::Loaded(at_limit));
        let over_limit = WhitelistState {
            last_command: Some("x".repeat(MAX_COMMAND_CHARS + 1)),
            ..Default::default()
        };
        let err = store.save(&over_limit).unwrap_err();
        assert!(matches!(err, WhitelistStoreError::Validation(_)));
        assert!(err.to_string().contains("last_command"), "{err}");
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn receipt_validation_accepts_exactly_max_command_length() {
        let root = temp_root("receipt-cmd-len");
        let store = WhitelistReceiptStore::new(&root);
        let mut receipt = BrowserAssistReceipt::initial("push", "1.2.3.4", 1);
        receipt.command = "y".repeat(MAX_COMMAND_CHARS);
        store.append_receipt(&receipt).unwrap();
        assert_eq!(store.load_receipts(), vec![receipt]);
        let mut too_long = BrowserAssistReceipt::initial("push", "1.2.3.4", 2);
        too_long.command = "y".repeat(MAX_COMMAND_CHARS + 1);
        assert!(matches!(
            store.append_receipt(&too_long),
            Err(WhitelistStoreError::Validation(_))
        ));
        assert_eq!(store.load_receipts().len(), 1);
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn backup_corrupt_prunes_old_backups_and_reports_rename_errors() {
        let root = temp_root("backup");
        let store = WhitelistStateStore::new(&root);
        fs::create_dir_all(store.state_dir()).unwrap();
        fs::write(store.state_path(), "corrupt-source").unwrap();
        fs::write(store.corrupt_path(1), "older").unwrap();
        fs::write(store.corrupt_path(2), "older").unwrap();
        store.backup_corrupt(100).unwrap();
        assert!(!store.state_path().exists());
        assert!(!store.corrupt_path(1).exists());
        assert!(!store.corrupt_path(2).exists());
        assert_eq!(
            fs::read_to_string(store.corrupt_path(100)).unwrap(),
            "corrupt-source"
        );

        fs::write(store.state_path(), "corrupt-again").unwrap();
        fs::create_dir_all(store.corrupt_path(200)).unwrap();
        let err = store.backup_corrupt(200).unwrap_err();
        assert!(matches!(err, WhitelistStoreError::Io { .. }), "{err}");
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn clear_and_save_use_current_epoch_only_for_corrupt_backup() {
        let root = temp_root("clear-now");
        let store = WhitelistStateStore::new(&root);
        fs::create_dir_all(store.state_dir()).unwrap();
        fs::write(store.state_path(), "{broken").unwrap();
        store.clear().unwrap();
        assert_eq!(store.load(), StateLoad::Missing);
        let backups: Vec<u64> = fs::read_dir(store.state_dir())
            .unwrap()
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name().to_string_lossy().into_owned();
                name.strip_prefix("wechat-whitelist-state.corrupt-")
                    .and_then(|rest| rest.strip_suffix(".json"))
                    .and_then(|epoch| epoch.parse::<u64>().ok())
            })
            .collect();
        assert_eq!(backups.len(), 1, "{backups:?}");
        assert!(backups[0] > 1_600_000_000, "{backups:?}");

        let loaded = WhitelistState {
            current_ip: Some("1.2.3.4".to_owned()),
            whitelist_blocked: true,
            ..Default::default()
        };
        store.save(&loaded).unwrap();
        store.clear().unwrap();
        assert_eq!(store.load(), StateLoad::Missing);
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn drift_detection_handles_equal_and_invalid_addresses() {
        let expected: IpAddr = "1.2.3.4".parse().unwrap();
        assert!(!drift_detected(None, Some("5.6.7.8"), Some(expected)));
        assert!(!drift_detected(Some("1.2.3.4"), None, Some(expected)));
        assert!(!drift_detected(Some("1.2.3.4"), Some("1.2.3.4"), None));
        assert!(drift_detected(Some("1.2.3.4"), Some("5.6.7.8"), None));
        assert!(!drift_detected(
            Some("not-an-ip"),
            Some("5.6.7.8"),
            Some(expected)
        ));
        assert!(!drift_detected(
            Some("1.2.3.4"),
            Some("bad"),
            Some(expected)
        ));
    }

    #[test]
    fn diagnosis_rerun_and_switch_channel_descriptions() {
        let mut obs = observation("push", true);
        obs.current_ip = Some("2.2.2.2".to_owned());
        let unmarked = WhitelistDiagnosis::from_state_and_error(
            &WhitelistState::default(),
            &obs,
            &settings(None),
            Channel::Appsecret,
            1000,
            Some("moonpub push a.md"),
        );
        let rerun = unmarked
            .suggested_actions
            .iter()
            .find(|action| action.kind == ActionKind::RerunCommand)
            .expect("rerun action");
        assert!(rerun.description.contains("重新运行下面的命令验证"));
        assert!(!rerun.description.contains("你已标记"));
        assert_eq!(rerun.command.as_deref(), Some("moonpub push a.md"));

        let marked_state = WhitelistState {
            user_marked_added_at: Some(5),
            ..Default::default()
        };
        let marked = WhitelistDiagnosis::from_state_and_error(
            &marked_state,
            &obs,
            &settings(None),
            Channel::Appsecret,
            1000,
            Some("moonpub push a.md"),
        );
        let marked_rerun = marked
            .suggested_actions
            .iter()
            .find(|action| action.kind == ActionKind::RerunCommand)
            .expect("rerun action");
        assert!(
            marked_rerun.description.contains("你已标记"),
            "{}",
            marked_rerun.description
        );

        let push_appsecret_only = WhitelistDiagnosis::from_state_and_error(
            &WhitelistState::default(),
            &observation("push", false),
            &settings(None),
            Channel::Appsecret,
            1000,
            None,
        );
        let switch = push_appsecret_only.suggested_actions.last().unwrap();
        assert_eq!(switch.kind, ActionKind::SwitchChannel);
        assert!(
            switch.description.contains("改走 cookie 通道"),
            "{}",
            switch.description
        );
        assert_eq!(switch.command, None);
        assert!(!switch.description.contains("test-yulan"));
    }

    #[test]
    fn view_surfaces_every_state_field_and_custom_path() {
        let state = WhitelistState {
            current_ip: Some("2.2.2.2".to_owned()),
            previous_ip: Some("1.1.1.1".to_owned()),
            whitelist_blocked: true,
            last_errcode: Some(40164),
            last_observed_at: Some(10),
            last_success_at: Some(20),
            last_command: Some("push".to_owned()),
            user_marked_added_at: Some(30),
            ..Default::default()
        };
        let view = view_from_load(
            &StateLoad::Loaded(state),
            "/custom/state.json".to_owned(),
            &settings(Some("9.9.9.9")),
        );
        assert_eq!(view.state_path, "/custom/state.json");
        assert_eq!(view.expected_egress_ip.as_deref(), Some("9.9.9.9"));
        assert!(view.state_readable);
        assert!(view.whitelist_blocked);
        assert_eq!(view.current_ip.as_deref(), Some("2.2.2.2"));
        assert_eq!(view.previous_ip.as_deref(), Some("1.1.1.1"));
        assert_eq!(view.last_errcode, Some(40164));
        assert_eq!(view.last_observed_at, Some(10));
        assert_eq!(view.last_success_at, Some(20));
        assert_eq!(view.last_command.as_deref(), Some("push"));
        assert_eq!(view.user_marked_added_at, Some(30));
        assert_eq!(view.drift_detected, Some(true));

        let no_ip = view_from_load(
            &StateLoad::Loaded(WhitelistState::default()),
            "/custom/state.json".to_owned(),
            &settings(None),
        );
        assert_eq!(no_ip.drift_detected, None);
    }

    #[test]
    fn receipt_rotation_from_oversized_file_keeps_latest_fifty() {
        let root = temp_root("rotate-large");
        let store = WhitelistReceiptStore::new(&root);
        let path = store.receipts_path();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut body = String::new();
        for index in 0..120u64 {
            let receipt = BrowserAssistReceipt::initial(&format!("push-{index}"), "1.2.3.4", index);
            body.push_str(&serde_json::to_string(&receipt).unwrap());
            body.push('\n');
        }
        fs::write(&path, body).unwrap();
        store.rotate_if_needed(&path).unwrap();
        let loaded = store.load_receipts();
        assert_eq!(loaded.len(), MAX_RECEIPTS);
        assert_eq!(loaded.first().unwrap().command, "push-70");
        assert_eq!(loaded.last().unwrap().command, "push-119");
        fs::remove_dir_all(root).ok();
    }
}
