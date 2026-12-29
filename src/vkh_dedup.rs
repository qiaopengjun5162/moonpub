//! 发布前查重闸门：调 `vkh check` 查来源是否已处理过。
//!
//! 规格：`docs/sdd/vkh-dedup-gate/spec.md`。三条上游事实决定了本模块的形状：
//!
//! 1. vkh 输入是查询串（BV 号 / 链接 / 标题关键词），不是文件；
//!    这里查「来源标识」，文件哈希查重不在本模块（那是 `image_dedup` 的事）。
//! 2. vkh 不输出相似度分数，是确定性匹配；置信度由查询种类派生——
//!    精确标识命中 1.0，标题子串命中 0.6，未命中 0.0。
//! 3. 普通 `check --json` 退出码只有 0 / 1 / 2；3 与其它码仍要处理，
//!    且「没查成」永远降级警告，绝不伪装成「查过且干净」。
//!
//! 本模块是叶子：只依赖 std 与 serde_json，不认识平台与发布路径。
//! 阶段 2 已把 dry-run 入口接进来（`publish-all` 计划模式、
//! `wechat-image --dry-run`）；真发布硬拒是阶段 3，尚未接线，
//! 本模块的结论在真发布路径上还不生效，不得宣称已拦截。

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

/// 与 `intake_video` 共用同一环境变量口径，避免一台机器两套配置。
const VKH_BIN_ENV: &str = "VKH_BIN";
const VKH_BIN_DEFAULT: &str = "vkh";

/// 精确标识命中的置信度：平台 ID / 规范化 URL 是确定性等价。
pub const CONFIDENCE_EXACT_HIT: f64 = 1.0;
/// 标题子串命中的置信度：同名不同源、系列标题相近都常见，只够警告。
pub const CONFIDENCE_TITLE_HIT: f64 = 0.6;
/// 拦截阈值默认 0.9：只有确定性命中能越过，标题命中永远只警告。
pub const DEFAULT_BLOCK_THRESHOLD: f64 = 0.9;
/// 警告阈值默认 0.5：标题命中（0.6）越过，未命中（0.0）不警告。
pub const DEFAULT_WARN_THRESHOLD: f64 = 0.5;

/// 查询种类：决定命中时派生多少置信度。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueryKind {
    /// 来源标识：URL / BV 号 / external_id 等精确标识。
    Source,
    /// 标题关键词：子串匹配，误报率高。
    Title,
}

impl QueryKind {
    pub fn id(self) -> &'static str {
        match self {
            Self::Source => "source",
            Self::Title => "title",
        }
    }

    fn hit_confidence(self) -> f64 {
        match self {
            Self::Source => CONFIDENCE_EXACT_HIT,
            Self::Title => CONFIDENCE_TITLE_HIT,
        }
    }
}

/// 闸门配置。默认值即规格第 6 节的建议值。
#[derive(Debug, Clone, PartialEq)]
pub struct DedupConfig {
    /// vkh 二进制路径；`None` 时读 `VKH_BIN`，再缺省为 `vkh`。
    pub bin: Option<String>,
    /// vault 路径；`Some` 时以 `--vault` 透传，`None` 沿用 vkh 自己的探测。
    pub vault: Option<PathBuf>,
    pub block_threshold: f64,
    pub warn_threshold: f64,
    /// 整体开关；关闭时结论为 `degraded` 并写明原因，不伪装成 `pass`。
    pub enabled: bool,
    /// 子进程超时（规格第 5 节建议 10 秒）；超时杀掉子进程并降级警告，
    /// 不许让 dry-run 无限挂起。
    pub timeout: Duration,
}

/// 默认超时 10 秒：vkh 启动约 2ms、现场扫描 vault，秒级应返回。
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(10);

impl Default for DedupConfig {
    fn default() -> Self {
        Self {
            bin: None,
            vault: None,
            block_threshold: DEFAULT_BLOCK_THRESHOLD,
            warn_threshold: DEFAULT_WARN_THRESHOLD,
            enabled: true,
            timeout: DEFAULT_TIMEOUT,
        }
    }
}

impl DedupConfig {
    fn resolve_bin(&self) -> String {
        self.bin
            .clone()
            .filter(|b| !b.trim().is_empty())
            .or_else(|| {
                std::env::var(VKH_BIN_ENV)
                    .ok()
                    .filter(|b| !b.trim().is_empty())
            })
            .unwrap_or_else(|| VKH_BIN_DEFAULT.to_owned())
    }

    /// 从环境变量读配置（dry-run 入口用这个，不读 moonpub.toml 凭证）：
    ///
    /// - `VKH_BIN`：二进制路径（`resolve_bin` 处理，与 `intake_video` 共用）；
    /// - `VKH_VAULT`：vault 路径，设置后以 `--vault` 透传；
    /// - `MOONPUB_VKH_DEDUP=off|0|false|no`：整体关闭，结论仍为
    ///   `degraded` 并写明原因，不伪装成 `pass`（REQ-11）；
    /// - `MOONPUB_VKH_BLOCK_THRESHOLD` / `MOONPUB_VKH_WARN_THRESHOLD`：
    ///   0..=1 的阈值，解析失败或越界时保留默认值（REQ-10）；
    /// - `MOONPUB_VKH_TIMEOUT_SECS`：正整数秒，解析失败保留默认 10 秒。
    pub fn from_env() -> Self {
        let mut cfg = Self::default();
        if let Ok(vault) = std::env::var("VKH_VAULT")
            && !vault.trim().is_empty()
        {
            cfg.vault = Some(PathBuf::from(vault.trim()));
        }
        if let Ok(switch) = std::env::var("MOONPUB_VKH_DEDUP")
            && matches!(
                switch.trim().to_ascii_lowercase().as_str(),
                "off" | "0" | "false" | "no"
            )
        {
            cfg.enabled = false;
        }
        for (name, slot) in [
            ("MOONPUB_VKH_BLOCK_THRESHOLD", &mut cfg.block_threshold),
            ("MOONPUB_VKH_WARN_THRESHOLD", &mut cfg.warn_threshold),
        ] {
            if let Ok(raw) = std::env::var(name)
                && let Ok(value) = raw.trim().parse::<f64>()
                && (0.0..=1.0).contains(&value)
            {
                *slot = value;
            }
        }
        if let Ok(raw) = std::env::var("MOONPUB_VKH_TIMEOUT_SECS")
            && let Ok(secs) = raw.trim().parse::<u64>()
            && secs > 0
        {
            cfg.timeout = Duration::from_secs(secs);
        }
        cfg
    }
}

/// 一条命中条目。只保留回执需要的字段，不带文件绝对路径。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DedupMatch {
    pub id: String,
    pub title: String,
    pub url: String,
    pub url_norm: String,
    pub source_kind: String,
    pub kinds: Vec<String>,
}

/// 闸门结论。`status` 四档：pass / warn / blocked / degraded。
#[derive(Debug, Clone, PartialEq)]
pub struct DedupDecision {
    pub status: &'static str,
    pub query: String,
    pub query_kind: QueryKind,
    /// 派生置信度；不可信 / 未知时为 `None`，调阈值也不能把它调成「查过」。
    pub confidence: Option<f64>,
    pub block_threshold: f64,
    pub warn_threshold: f64,
    pub vkh_exit_code: Option<i32>,
    pub matches: Vec<DedupMatch>,
    pub dataless_count: usize,
    pub reason: String,
}

impl DedupDecision {
    pub fn is_blocked(&self) -> bool {
        self.status == "blocked"
    }

    /// dry-run 文本回执一行：状态、查询与理由都在，`blocked` 指名命中
    /// 来源 ID / 标题 / 已有成果类型（规格 6.4），`degraded` 明说没查成。
    pub fn report_line(&self) -> String {
        let mut line = format!(
            "vkh 查重 [{}] query={:?} ({})：{}",
            self.status,
            self.query,
            self.query_kind.id(),
            self.reason
        );
        for m in &self.matches {
            line.push_str(&format!(
                "\n    命中 {}《{}》已有成果：{}",
                m.id,
                m.title,
                if m.kinds.is_empty() {
                    "（未标注）".to_owned()
                } else {
                    m.kinds.join("、")
                }
            ));
        }
        line
    }

    /// 回执 JSON（`vkh-dedup-gate/v1`），字段见规格第 7 节。
    /// 不含凭证、逐字稿正文与文件绝对路径。
    pub fn receipt_json(&self) -> Value {
        json!({
            "schema": "vkh-dedup-gate/v1",
            "status": self.status,
            "query": self.query,
            "query_kind": self.query_kind.id(),
            "confidence": self.confidence,
            "block_threshold": self.block_threshold,
            "warn_threshold": self.warn_threshold,
            "vkh_exit_code": self.vkh_exit_code,
            "matches": self.matches.iter().map(|m| json!({
                "id": m.id,
                "title": m.title,
                "url": m.url,
                "url_norm": m.url_norm,
                "source_kind": m.source_kind,
                "kinds": m.kinds,
            })).collect::<Vec<_>>(),
            "dataless_count": self.dataless_count,
            "reason": self.reason,
        })
    }
}

fn base(config: &DedupConfig, query: &str, kind: QueryKind) -> DedupDecision {
    DedupDecision {
        status: "degraded",
        query: query.to_owned(),
        query_kind: kind,
        confidence: None,
        block_threshold: config.block_threshold,
        warn_threshold: config.warn_threshold,
        vkh_exit_code: None,
        matches: Vec::new(),
        dataless_count: 0,
        reason: String::new(),
    }
}

/// 跑一次查重。永不硬失败：查不成就是 `degraded` 警告结论，
/// 调用方按 `status` 决定停还是继续，人工确认点不变。
pub fn check(config: &DedupConfig, query: &str, kind: QueryKind) -> DedupDecision {
    if !config.enabled {
        let mut d = base(config, query, kind);
        d.reason = "查重闸门已关闭，未执行 vkh check".to_owned();
        return d;
    }
    if query.trim().is_empty() {
        let mut d = base(config, query, kind);
        d.reason = "无可查的来源标识或标题，未执行查重".to_owned();
        return d;
    }
    let bin = config.resolve_bin();
    let mut cmd = Command::new(&bin);
    cmd.arg("check").arg(query).arg("--json");
    if let Some(vault) = &config.vault {
        cmd.arg("--vault").arg(vault);
    }
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = match cmd.spawn() {
        Ok(child) => child,
        Err(e) => {
            let mut d = base(config, query, kind);
            d.reason = format!(
                "vkh 不可用（{bin}: {e}），查重降级警告，不硬拦；\
                 安装 vkh 或用 VKH_BIN 指定绝对路径后可恢复查重"
            );
            return d;
        }
    };
    // 带超时等子进程：vkh 输出是小 JSON，管道缓冲足够；超时杀掉并降级，
    // 不许 dry-run 被挂死的 vkh 无限拖住（规格第 5 节）。
    let deadline = Instant::now() + config.timeout;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                let mut d = base(config, query, kind);
                d.reason = format!(
                    "vkh 超时（{} 秒未返回），查重降级警告，不硬拦；\
                     检查 vault 是否可读，或用 MOONPUB_VKH_TIMEOUT_SECS 调大超时",
                    config.timeout.as_secs()
                );
                return d;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(10)),
            Err(e) => {
                let mut d = base(config, query, kind);
                d.reason = format!("vkh 子进程等待失败（{e}），查重降级警告");
                return d;
            }
        }
    }
    match child.wait_with_output() {
        Ok(out) => evaluate(
            config,
            query,
            kind,
            out.status.code(),
            &String::from_utf8_lossy(&out.stdout),
            &String::from_utf8_lossy(&out.stderr),
        ),
        Err(e) => {
            let mut d = base(config, query, kind);
            d.reason = format!("vkh 输出读取失败（{e}），查重降级警告");
            d
        }
    }
}

/// 从待发布文章提取查重查询（规格 6.2，取到即停）：
/// frontmatter `source_url` → `external_id` → 正文第一个 http(s) 链接
/// （以上都是精确标识）→ 标题（frontmatter `title` 或正文 H1，只警告）。
/// 四者皆无返回 `None`，调用方必须报 `degraded`，不许报 `pass`。
pub fn extract_query(markdown: &str) -> Option<(String, QueryKind)> {
    let (frontmatter, body) = split_frontmatter(markdown);
    for key in ["source_url", "external_id"] {
        if let Some(value) = frontmatter_value(frontmatter, key) {
            return Some((value, QueryKind::Source));
        }
    }
    if let Some(url) = first_url(body) {
        return Some((url, QueryKind::Source));
    }
    if let Some(title) = frontmatter_value(frontmatter, "title") {
        return Some((title, QueryKind::Title));
    }
    body.lines()
        .find_map(|line| line.strip_prefix("# "))
        .map(|title| title.trim().to_owned())
        .filter(|title| !title.is_empty())
        .map(|title| (title, QueryKind::Title))
}

/// 对整篇文章跑查重：提取不到任何标识时结论为 `degraded`（无可查标识），
/// 绝不伪装成「查过且干净」。
pub fn check_article(config: &DedupConfig, markdown: &str) -> DedupDecision {
    match extract_query(markdown) {
        Some((query, kind)) => check(config, &query, kind),
        None => degraded(
            config,
            "文章无 source_url / external_id / 正文链接 / 标题，无可查标识，查重降级警告",
        ),
    }
}

/// 没查成的降级结论（文章读不到、无标识等）：状态 `degraded`、置信度
/// 为空，理由由调用方写清，绝不伪装成 `pass`。
pub fn degraded(config: &DedupConfig, reason: impl Into<String>) -> DedupDecision {
    let mut d = base(config, "", QueryKind::Title);
    d.reason = reason.into();
    d
}

fn split_frontmatter(markdown: &str) -> (&str, &str) {
    let text = markdown
        .strip_prefix('\u{feff}')
        .unwrap_or(markdown)
        .trim_start();
    if let Some(rest) = text.strip_prefix("---") {
        if let Some(end) = rest.find("\n---") {
            return (&rest[..end], &rest[end + 4..]);
        }
        return (rest, "");
    }
    ("", text)
}

fn frontmatter_value(frontmatter: &str, key: &str) -> Option<String> {
    frontmatter.lines().find_map(|line| {
        let (k, v) = line.trim().split_once(':')?;
        if k.trim() != key {
            return None;
        }
        let value = v
            .trim()
            .trim_matches(|c| c == '"' || c == '\'')
            .trim()
            .to_owned();
        (!value.is_empty()).then_some(value)
    })
}

fn first_url(body: &str) -> Option<String> {
    let start = [body.find("https://"), body.find("http://")]
        .into_iter()
        .flatten()
        .min()?;
    let url: String = body[start..]
        .chars()
        .take_while(|c| !c.is_whitespace() && !matches!(c, ')' | ']' | '>' | '"' | '\''))
        .collect();
    let url = url
        .trim_end_matches(['.', ',', ';', ':', '。', '，', '；', '：'])
        .to_owned();
    (!url.is_empty()).then_some(url)
}

/// 纯判定：退出码 + stdout + stderr → 结论。单测离线覆盖全部分支，
/// 不依赖真实 vault 与真实 vkh 二进制。
pub fn evaluate(
    config: &DedupConfig,
    query: &str,
    kind: QueryKind,
    exit_code: Option<i32>,
    stdout: &str,
    stderr: &str,
) -> DedupDecision {
    let mut d = base(config, query, kind);
    d.vkh_exit_code = exit_code;
    match exit_code {
        Some(0) => match parse_matches(stdout) {
            Ok(matches) if !matches.is_empty() => {
                let confidence = kind.hit_confidence();
                d.confidence = Some(confidence);
                d.status = status_for(config, confidence);
                d.reason = format!(
                    "vkh 命中 {} 条已归档来源（{}），置信度 {confidence:.1}：{}",
                    matches.len(),
                    matches
                        .iter()
                        .map(|m| m.id.as_str())
                        .collect::<Vec<_>>()
                        .join(", "),
                    match d.status {
                        "blocked" => "同源素材已处理过，发布前拦截，请复用或换素材",
                        "warn" => "疑似同源，请人工确认是否重复",
                        _ => "低于警告阈值，放行",
                    }
                );
                d.matches = matches;
                d
            }
            Ok(_) => {
                d.reason = "vkh 报告命中但未返回条目，查重降级警告".to_owned();
                d
            }
            Err(e) => {
                d.reason = format!("vkh 输出无法解析（{e}），查重降级警告");
                d
            }
        },
        Some(1) => {
            let dataless = parse_dataless_count(stdout);
            d.dataless_count = dataless;
            if dataless > 0 {
                d.status = "warn";
                d.reason = format!(
                    "vkh 未命中，但有 {dataless} 个归档被 iCloud 收走未纳入扫描，\
                     未命中结论不可信，先同步 vault 再查"
                );
            } else {
                d.status = "pass";
                d.confidence = Some(0.0);
                d.reason = "vkh 未命中，vault 已完整扫描，确为新来源".to_owned();
            }
            d
        }
        Some(3) => {
            d.status = "warn";
            d.reason = "vkh 命中但成果缺失或未落地（退出码 3），请人工确认后再发布".to_owned();
            d
        }
        Some(2) => {
            d.reason = format!(
                "vkh 拒绝该查询（退出码 2，参数错误），查重降级警告：{}",
                stderr.trim()
            );
            d
        }
        other => {
            d.reason = format!("vkh 异常退出（{other:?}），查重降级警告：{}", stderr.trim());
            d
        }
    }
}

fn status_for(config: &DedupConfig, confidence: f64) -> &'static str {
    if confidence >= config.block_threshold {
        "blocked"
    } else if confidence >= config.warn_threshold {
        "warn"
    } else {
        "pass"
    }
}

/// 解析命中输出：单条是对象、多条是数组，两种形态都认。
/// 未知字段忽略；缺 `id` 的条目视为契约漂移，整体报错降级。
fn parse_matches(stdout: &str) -> Result<Vec<DedupMatch>, String> {
    let value: Value =
        serde_json::from_str(stdout.trim()).map_err(|e| format!("JSON 解析失败: {e}"))?;
    let items = match value {
        Value::Array(items) => items,
        other => vec![other],
    };
    items
        .iter()
        .map(|item| {
            let get = |key: &str| {
                item.get(key)
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned()
            };
            let id = get("id");
            if id.is_empty() {
                return Err("命中条目缺 id 字段".to_owned());
            }
            let kinds = item
                .get("kinds")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default();
            Ok(DedupMatch {
                id,
                title: get("title"),
                url: get("url"),
                url_norm: get("url_norm"),
                source_kind: get("source_kind"),
                kinds,
            })
        })
        .collect()
}

/// 未命中输出里的 `dataless` 计数；解析失败按 0 处理，
/// 因为退出码 1 本身已是「未命中」结论，计数只是可信度修正。
fn parse_dataless_count(stdout: &str) -> usize {
    serde_json::from_str::<Value>(stdout.trim())
        .ok()
        .and_then(|v| {
            v.get("dataless")
                .and_then(Value::as_array)
                .map(|arr| arr.len())
        })
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HIT_ONE: &str = r#"{"id":"BV1mNkBzrEKM","title":"AI-Native 版本管理引擎",
        "url":"https://www.bilibili.com/video/BV1mNkBzrEKM",
        "url_norm":"www.bilibili.com/video/BV1mNkBzrEKM","source_kind":"bili",
        "speaker":"","date":"2026-12-08","kinds":["结构化笔记","逐字稿"],
        "files":[{"kind":"transcript","rel":"10-RAW/x.md","abs":"/vault/10-RAW/x.md",
        "exists":true,"dataless":false}]}"#;

    fn cfg() -> DedupConfig {
        DedupConfig::default()
    }

    #[test]
    fn exact_source_hit_blocks_with_full_confidence() {
        let d = evaluate(
            &cfg(),
            "https://www.bilibili.com/video/BV1mNkBzrEKM",
            QueryKind::Source,
            Some(0),
            HIT_ONE,
            "",
        );
        assert_eq!(d.status, "blocked");
        assert!(d.is_blocked());
        assert_eq!(d.confidence, Some(1.0));
        assert_eq!(d.matches.len(), 1);
        assert_eq!(d.matches[0].id, "BV1mNkBzrEKM");
        assert_eq!(d.matches[0].kinds, vec!["结构化笔记", "逐字稿"]);
    }

    #[test]
    fn title_hit_only_warns_by_default() {
        let d = evaluate(&cfg(), "版本管理", QueryKind::Title, Some(0), HIT_ONE, "");
        assert_eq!(d.status, "warn");
        assert_eq!(d.confidence, Some(0.6));
    }

    #[test]
    fn lowering_block_threshold_makes_title_hit_block() {
        let mut c = cfg();
        c.block_threshold = 0.5;
        let d = evaluate(&c, "版本管理", QueryKind::Title, Some(0), HIT_ONE, "");
        assert_eq!(d.status, "blocked");
        assert_eq!(d.receipt_json()["block_threshold"], 0.5);
    }

    #[test]
    fn clean_miss_passes_but_dataless_miss_warns() {
        let clean = evaluate(
            &cfg(),
            "BV1AAAAAAAAA",
            QueryKind::Source,
            Some(1),
            r#"{"found":false,"query":"BV1AAAAAAAAA","dataless":[],"hint":"safe"}"#,
            "",
        );
        assert_eq!(clean.status, "pass");
        assert_eq!(clean.confidence, Some(0.0));

        let shaky = evaluate(
            &cfg(),
            "BV1AAAAAAAAA",
            QueryKind::Source,
            Some(1),
            r#"{"found":false,"query":"x","dataless":["a.md","b.md"],"hint":"sync"}"#,
            "",
        );
        assert_eq!(shaky.status, "warn");
        assert_eq!(shaky.dataless_count, 2);
        assert_eq!(shaky.confidence, None, "扫描不完整时不许给出可信置信度");
    }

    #[test]
    fn missing_binary_degrades_instead_of_blocking_or_passing() {
        let mut c = cfg();
        c.bin = Some("/nonexistent/moonpub-test-vkh".to_owned());
        let d = check(&c, "BV1mNkBzrEKM", QueryKind::Source);
        assert_eq!(d.status, "degraded");
        assert_eq!(d.vkh_exit_code, None);
        assert!(d.reason.contains("VKH_BIN"), "理由要指名修法: {}", d.reason);
    }

    #[test]
    fn bad_exit_codes_and_broken_json_never_pass() {
        for (code, out) in [
            (Some(2), ""),
            (Some(3), ""),
            (Some(9), ""),
            (None, ""),
            (Some(0), "not json"),
            (Some(0), r#"{"unexpected":1}"#),
            (Some(0), "[]"),
        ] {
            let d = evaluate(&cfg(), "q", QueryKind::Source, code, out, "err");
            assert_ne!(d.status, "pass", "code={code:?} out={out:?} 不许放行");
            assert_ne!(d.status, "blocked", "没查成不许硬拦: code={code:?}");
        }
        let three = evaluate(&cfg(), "q", QueryKind::Source, Some(3), "", "");
        assert_eq!(three.status, "warn");
    }

    #[test]
    fn array_hits_all_land_in_matches() {
        let out = format!("[{HIT_ONE},{HIT_ONE}]");
        let d = evaluate(&cfg(), "版本管理", QueryKind::Title, Some(0), &out, "");
        assert_eq!(d.matches.len(), 2);
        assert_eq!(d.status, "warn");
    }

    #[test]
    fn disabled_gate_and_empty_query_degrade_visibly() {
        let mut c = cfg();
        c.enabled = false;
        assert_eq!(
            check(&c, "BV1mNkBzrEKM", QueryKind::Source).status,
            "degraded"
        );
        assert_eq!(check(&cfg(), "  ", QueryKind::Source).status, "degraded");
    }

    #[test]
    fn receipt_has_all_fields_and_no_absolute_paths() {
        let d = evaluate(
            &cfg(),
            "https://www.bilibili.com/video/BV1mNkBzrEKM",
            QueryKind::Source,
            Some(0),
            HIT_ONE,
            "",
        );
        let r = d.receipt_json();
        for key in [
            "schema",
            "status",
            "query",
            "query_kind",
            "confidence",
            "block_threshold",
            "warn_threshold",
            "vkh_exit_code",
            "matches",
            "dataless_count",
            "reason",
        ] {
            assert!(r.get(key).is_some(), "回执缺字段 {key}");
        }
        assert_eq!(r["schema"], "vkh-dedup-gate/v1");
        assert!(
            !r.to_string().contains("/vault/"),
            "回执不许带文件绝对路径: {r}"
        );
    }

    /// AC-9 前置（规格 6.2）：查询提取顺序 source_url > external_id >
    /// 正文首链 > 标题；精确标识与标题的种类不能混。
    #[test]
    fn extract_query_follows_spec_order() {
        let md = "---\ntitle: 标题\nsource_url: https://www.bilibili.com/video/BV1\nexternal_id: bili:BV2\n---\n\n正文 https://example.com/a\n";
        assert_eq!(
            extract_query(md),
            Some((
                "https://www.bilibili.com/video/BV1".to_owned(),
                QueryKind::Source
            ))
        );
        let md = "---\ntitle: 标题\nexternal_id: bili:BV2\n---\n\n正文 https://example.com/a\n";
        assert_eq!(
            extract_query(md),
            Some(("bili:BV2".to_owned(), QueryKind::Source))
        );
        let md = "---\ntitle: 标题\n---\n\n看 [视频](https://www.bilibili.com/video/BV3)。\n";
        assert_eq!(
            extract_query(md),
            Some((
                "https://www.bilibili.com/video/BV3".to_owned(),
                QueryKind::Source
            ))
        );
        let md = "---\ntitle: 只有标题\n---\n\n正文没有链接。\n";
        assert_eq!(
            extract_query(md),
            Some(("只有标题".to_owned(), QueryKind::Title))
        );
        assert_eq!(
            extract_query("# H1 标题\n\n正文。\n"),
            Some(("H1 标题".to_owned(), QueryKind::Title))
        );
        assert_eq!(extract_query("正文没有标识也没有标题。\n"), None);
    }

    /// 无可查标识时降级警告，绝不报 pass（规格 6.2）。
    #[test]
    fn article_without_identifier_degrades_not_passes() {
        let d = check_article(&cfg(), "正文没有标识也没有标题。\n");
        assert_eq!(d.status, "degraded");
        assert!(d.report_line().contains("[degraded]"));
    }

    /// 超时必须降级而不是挂死 dry-run（规格第 5 节）。
    #[cfg(unix)]
    #[test]
    fn slow_vkh_times_out_into_degraded() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("moonpub-vkh-slow-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("vkh-slow");
        std::fs::write(&script, "#!/bin/sh\nsleep 5\n").unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let mut c = cfg();
        c.bin = Some(script.display().to_string());
        c.timeout = Duration::from_millis(200);
        let started = Instant::now();
        let d = check(&c, "BV1mNkBzrEKM", QueryKind::Source);
        assert_eq!(d.status, "degraded");
        assert!(d.reason.contains("超时"), "{}", d.reason);
        assert!(started.elapsed() < Duration::from_secs(3));
        std::fs::remove_dir_all(dir).ok();
    }
}
