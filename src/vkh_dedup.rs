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
//! 接线（dry-run 输出、真发布硬拒）是规格第 2 / 3 阶段的事。

use std::path::PathBuf;
use std::process::Command;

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
}

impl Default for DedupConfig {
    fn default() -> Self {
        Self {
            bin: None,
            vault: None,
            block_threshold: DEFAULT_BLOCK_THRESHOLD,
            warn_threshold: DEFAULT_WARN_THRESHOLD,
            enabled: true,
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
    match cmd.output() {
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
            d.reason = format!(
                "vkh 不可用（{bin}: {e}），查重降级警告，不硬拦；\
                 安装 vkh 或用 VKH_BIN 指定绝对路径后可恢复查重"
            );
            d
        }
    }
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
}
