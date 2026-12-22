//! 发布侧的中立回执契约：一次 `--execute` 到底走到了哪一步。
//!
//! 这是 `docs/MULTIPLATFORM_PUBLISH_ARCHITECTURE_ZH.md` 第四节「中立回执」的落地，
//! 对应第六节收编顺序的第 1 步（立契约）。本模块属于**基础层叶子**：不 import 任何业务
//! 模块，这条由 `tests/module_boundaries.rs` 的 `LEAVES` 名单守着，不是文档自觉。
//!
//! ## 为什么终态要三档，而不是一个 `published: bool`
//!
//! 裸 bool 表达不了「没发」和「发了但只出了包」这两种完全不同的事实。B 站那条红线禁止
//! 把接口回 0 写成已发布（见 `invariants.toml` id=10 的同源教训：小红书真机踩过一次假成功），
//! 而抖音的代发能力 2026 年被服务端收归主体资质，`--execute` 再诚实也只能产出待人工上传的
//! 合规包。如果契约里只有 bool，后一种平台要么谎报「已发布」，要么把「包已就绪」误报成失败
//! ——两种都会让调度器做错决定。三档加上由它派生的 `published()`，是为了让「没发成」和
//! 「不该由程序发」在类型上就是不同的事。
//!
//! ## 本轮刻意没有放进来两样东西
//!
//! 这是取舍，不是遗漏：
//!
//! - `Risk`：`src/bili/mod.rs::Risk` 已经在用，且 `invariants.toml` id=48 把三条守卫符号
//!   钉在 `src/bili/mod.rs::` 这个路径上。把它抬到共享层属于收编顺序第 2 步「收编 bili」，
//!   那一步会连同 `PublishCapability` trait 一起动。本轮先搬，等于让登记表先红一次、
//!   再让第 2 步重做一遍同样的搬迁。
//! - `Reachability`：唯一的读者是 `PublishCapability::reachability()`，而 trait 在第 2 步。
//!   现在定义就是一个永不被构造的枚举——`src/bili/mod.rs` 里为「为什么不设 `Spending` 档」
//!   写过的取舍在这里同样成立。

use std::fmt::Write as _;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// 一次执行走到哪一步。终态，不是进度百分比。
///
/// `Deserialize` 给统一发布台账（`src/publish_ledger.rs`）把落盘的执行档读回来用；
/// wire 名仍由 `rename_all = "snake_case"` 钉死，与序列化共用一张表。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Execution {
    /// 只校验、只打印，什么都没产出。也用于「显式要 `--execute`，但平台的可达性
    /// 只允许预演」——那是一次的**成功**执行，不是失败，只是没改平台状态。
    Previewed,
    /// 产出合规包 / 待上传物，等人去平台人工上传。退出码 0 的含义是「包已就绪」。
    PackageReady,
    /// 平台状态真的变了，且有核实证据（不是接口回 0）。
    Published,
}

/// 被台账 / 额度 / 去重拦下时的原因。
///
/// `code` 给机器分支，`reason` 给人看，两者不共用一种格式——脚本不该去解析中文。
/// 沿用 `src/xhs.rs::SkippedNote` 与 `src/xhs_ledger.rs::SkipReason::code` 的既有口径：
/// `code` 是 `&'static str`，因为它必须来自代码里的常量表（`already_published` /
/// `daily_cap`），不能是运行期拼出来的字符串——那样就没有稳定契约可言。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Skipped {
    pub code: &'static str,
    pub reason: String,
}

/// 平台无关的一次发布结果。字段少而固定，平台专有细节不进这里。
///
/// 载荷**不**统一：各平台适配器自己持有强类型 Plan（bili 的 `tid`/`copyright`、
/// xhs 的 `images`/`passed`），跨过这条边界时只传回执。给 `PublishReceipt` 加平台
/// 专有字段，等于把刚刚拆掉的 `if platform == ...` 从工作流层挪进类型定义里。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PublishReceipt {
    /// 平台标识，进回执与日志，不用显示名。取值与方案第四节的清单一致：
    /// `wechat` / `xhs` / `bili` / `youtube` …
    pub platform: &'static str,
    /// 终态。`published()` 由它派生，不另设 bool。
    pub execution: Execution,
    /// 平台链接。草稿类与包模式可以为 `None`——「没有链接」本身就是信息。
    pub url: Option<String>,
    /// 被拦下时才有；与 `Execution::Previewed` 同时出现表示「程序决定不发」。
    pub skipped: Option<Skipped>,
    /// 人读的一句话，含下一步。
    pub detail: String,
}

impl PublishReceipt {
    /// 事实陈述：只有平台状态真的变了才算已发布。
    ///
    /// 刻意做成方法而不是字段——字段允许出现 `execution: Previewed, published: true`
    /// 这种自相矛盾的回执，而历史上「接口回 0 就写 published=true」正是假成功的来源
    /// （`invariants.toml` id=10）。
    pub fn published(&self) -> bool {
        matches!(self.execution, Execution::Published)
    }
}

/// 封签算法版本：回执写 `algo`，复核按声明选算法（对照 factseal 的 `SEAL_ALGO_V1`：
/// 脱敏/格式一变，同一份输入封签就会变，没有版本号会「旧证据突然不一致」或
/// 「新旧混用沉默通过」）。
pub const SEAL_ALGO_V1: &str = "v1";

/// 规范化封签输入的域名：与算法版本一起钉住「哪些字段参与、按什么顺序编码」。
const SEAL_DOMAIN: &str = "moonpub-publish-receipt/v1";

/// 回执封签：算法版本 + 小写十六进制 SHA-256。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seal {
    pub algo: String,
    pub sha256: String,
}

/// 回执的诚实三栏：已证 / 假设 / 不覆盖。
///
/// 借鉴 factseal 的 `proven` / `assumed` / `not_covered`：启发式判断不得写成已证，
/// 不覆盖项不得省略。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Honesty {
    pub proven: Vec<String>,
    pub assumed: Vec<String>,
    pub not_covered: Vec<String>,
}

/// 发布回执的默认诚实三栏。每栏都必须有内容：空栏只能配显式原因，不能静默省略。
pub fn default_publish_honesty() -> Honesty {
    Honesty {
        proven: vec![
            "execution 三档由代码内终态判据决定（published() 只认 Published），不从 URL 或「接口没报错」推断"
                .to_owned(),
            "封签由回执字段的规范化编码做 SHA-256 得到，同一输入可复算".to_owned(),
        ],
        assumed: vec!["平台适配器回报的状态与平台线上实际状态一致".to_owned()],
        not_covered: vec![
            "平台后续审核、限流、推荐与内容合规结果".to_owned(),
            "回执不证明规则本身合理；它只记录本次判定依据与结果".to_owned(),
        ],
    }
}

fn execution_tag(execution: Execution) -> &'static str {
    match execution {
        Execution::Previewed => "previewed",
        Execution::PackageReady => "package_ready",
        Execution::Published => "published",
    }
}

/// 长度前缀字段：`key=<字节数>:<内容>` 或 `key=-`。长度前缀让换行/分隔符/
/// 控制字符都不会造成两种不同输入编码成同一串。
pub(crate) fn push_field(out: &mut Vec<u8>, key: &str, value: Option<&str>) {
    out.extend_from_slice(key.as_bytes());
    out.push(b'=');
    match value {
        Some(text) => {
            out.extend_from_slice(text.len().to_string().as_bytes());
            out.push(b':');
            out.extend_from_slice(text.as_bytes());
        }
        None => out.push(b'-'),
    }
    out.push(b'\n');
}

/// 规范化编码：字段顺序固定、分隔符固定、不含时间/随机等易变字段。
fn canonical_bytes(
    platform: &str,
    execution: Execution,
    url: Option<&str>,
    skipped: Option<(&str, &str)>,
    detail: &str,
) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(SEAL_DOMAIN.as_bytes());
    out.push(b'\n');
    push_field(&mut out, "platform", Some(platform));
    push_field(&mut out, "execution", Some(execution_tag(execution)));
    push_field(&mut out, "url", url);
    push_field(&mut out, "skipped_code", skipped.map(|(code, _)| code));
    push_field(
        &mut out,
        "skipped_reason",
        skipped.map(|(_, reason)| reason),
    );
    push_field(&mut out, "detail", Some(detail));
    out
}

/// 一段发布回执的规范化字节（封签与外部复核共用同一份输入）。
pub fn canonical_receipt_bytes(receipt: &PublishReceipt) -> Vec<u8> {
    let skipped = receipt
        .skipped
        .as_ref()
        .map(|skipped| (skipped.code, skipped.reason.as_str()));
    canonical_bytes(
        receipt.platform,
        receipt.execution,
        receipt.url.as_deref(),
        skipped,
        &receipt.detail,
    )
}

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(64);
    for byte in digest {
        let _ = write!(hex, "{byte:02x}");
    }
    hex
}

pub(crate) fn hex_equal(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// 为发布回执生成 v1 封签。
pub fn seal_receipt(receipt: &PublishReceipt) -> Seal {
    Seal {
        algo: SEAL_ALGO_V1.to_owned(),
        sha256: sha256_hex(&canonical_receipt_bytes(receipt)),
    }
}

/// 按声明的算法版本校验字节封签。未声明按 v1；**未识别的版本返回 Err**，不静默退回。
pub fn verify_tagged(
    algo: Option<&str>,
    recorded_sha256: &str,
    bytes: &[u8],
) -> Result<bool, String> {
    match algo.unwrap_or(SEAL_ALGO_V1) {
        SEAL_ALGO_V1 => Ok(hex_equal(&sha256_hex(bytes), recorded_sha256)),
        other => Err(format!(
            "封签算法 `{other}` 无法识别（本程序只认 `{SEAL_ALGO_V1}`）：回执可能来自更新版本"
        )),
    }
}

/// 带封签与诚实三栏的发布回执视图：旧字段保持原名原义，只追加
/// `seal` / `proven` / `assumed` / `not_covered`。
#[derive(Debug, Serialize)]
pub struct SealedReceipt<'a> {
    #[serde(flatten)]
    pub receipt: &'a PublishReceipt,
    pub seal: Seal,
    #[serde(flatten)]
    pub honesty: Honesty,
}

impl<'a> SealedReceipt<'a> {
    pub fn new(receipt: &'a PublishReceipt) -> Self {
        Self {
            receipt,
            seal: seal_receipt(receipt),
            honesty: default_publish_honesty(),
        }
    }
}

/// 确定性 JSON 文本：字段顺序固定，重复生成逐字节一致。
pub fn sealed_receipt_json(receipt: &PublishReceipt) -> String {
    serde_json::to_string(&SealedReceipt::new(receipt))
        .expect("publish receipt serialization should not fail")
}

/// 给 `serde_json::json!` 用的带封签对象视图。
pub fn sealed_receipt_value(receipt: &PublishReceipt) -> serde_json::Value {
    serde_json::to_value(SealedReceipt::new(receipt))
        .expect("publish receipt serialization should not fail")
}

/// 从 JSON 读回的回执（owned 字段）。兼容旧格式：缺少 `seal` / 三栏时对应字段为
/// `None`，不报错也不伪造封签。
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ParsedReceipt {
    pub platform: String,
    pub execution: Execution,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub skipped: Option<ParsedSkipped>,
    #[serde(default)]
    pub detail: String,
    #[serde(default)]
    pub seal: Option<Seal>,
    #[serde(default)]
    pub proven: Option<Vec<String>>,
    #[serde(default)]
    pub assumed: Option<Vec<String>>,
    #[serde(default)]
    pub not_covered: Option<Vec<String>>,
}

/// 解析后回执里的跳过原因。
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ParsedSkipped {
    pub code: String,
    pub reason: String,
}

/// 复核一个已解析回执的封签状态。`Unsealed` 是旧格式的显式标记，不是通过。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SealStatus {
    Valid,
    Mismatch,
    Unsealed,
    UnsupportedAlgorithm(String),
}

impl SealStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Valid => "valid",
            Self::Mismatch => "mismatch",
            Self::Unsealed => "unsealed",
            Self::UnsupportedAlgorithm(_) => "unsupported_algorithm",
        }
    }
}

impl ParsedReceipt {
    /// 重算封签并对照：无封签标 `Unsealed`，算法不认识标 `UnsupportedAlgorithm`。
    pub fn seal_status(&self) -> SealStatus {
        let Some(seal) = &self.seal else {
            return SealStatus::Unsealed;
        };
        let skipped = self
            .skipped
            .as_ref()
            .map(|skipped| (skipped.code.as_str(), skipped.reason.as_str()));
        let bytes = canonical_bytes(
            &self.platform,
            self.execution,
            self.url.as_deref(),
            skipped,
            &self.detail,
        );
        match verify_tagged(Some(&seal.algo), &seal.sha256, &bytes) {
            Ok(true) => SealStatus::Valid,
            Ok(false) => SealStatus::Mismatch,
            Err(message) => SealStatus::UnsupportedAlgorithm(message),
        }
    }
}

/// 解析回执 JSON；旧格式（无 `seal` 与三栏）也能读，交给 `seal_status()` 显式标无封签。
pub fn parse_receipt_json(raw: &str) -> Result<ParsedReceipt, String> {
    serde_json::from_str(raw).map_err(|e| format!("回执 JSON 解析失败：{e}"))
}

#[cfg(test)]
mod tests {
    use super::{
        Execution, PublishReceipt, SEAL_ALGO_V1, SealStatus, Skipped, canonical_receipt_bytes,
        parse_receipt_json, seal_receipt, sealed_receipt_json, verify_tagged,
    };

    /// 三档终态各自的 `published()` 真值。
    ///
    /// 这条测试的存在理由：`matches!` 里少写一个变体、或者把 `PackageReady` 也当成
    /// 已发布，都会让「合规包」被调度器读成「已经发出去了」，于是那个平台的内容
    /// 永远等不到人工上传那一步。变异测试不为 `matches!` 的单个模式生成变异体，
    /// 所以判据必须逐档点名，不能只测正向的一档。
    #[test]
    fn published_only_believes_published() {
        let receipt = |execution| PublishReceipt {
            platform: "test",
            execution,
            url: None,
            skipped: None,
            detail: String::new(),
        };
        assert!(receipt(Execution::Published).published());
        assert!(!receipt(Execution::Previewed).published(), "预演不是已发布");
        assert!(
            !receipt(Execution::PackageReady).published(),
            "包已就绪不是已发布：这是抖音/视频号那类平台的终态"
        );
    }

    /// 对外的三档字符串一旦改变，读 JSON 分支的脚本就静默失效，所以这是契约的一部分。
    ///
    /// 断言写成「三档彼此不同 + 具体字面量」：只断言 equal 到字面量，改 `rename_all`
    /// 时三个都会红；只断言互不相同，则整族改名（比如全变成 PascalCase）能过去。
    #[test]
    fn execution_wire_names_are_stable_and_distinct() {
        let encode = |e| serde_json::to_string(&e).unwrap();
        assert_eq!(encode(Execution::Previewed), "\"previewed\"");
        assert_eq!(encode(Execution::PackageReady), "\"package_ready\"");
        assert_eq!(encode(Execution::Published), "\"published\"");
        let names = [
            encode(Execution::Previewed),
            encode(Execution::PackageReady),
            encode(Execution::Published),
        ];
        assert_eq!(
            names
                .iter()
                .collect::<std::collections::BTreeSet<_>>()
                .len(),
            3,
            "三档终态在对外表示上塌成了两档"
        );
    }

    /// 中立回执的完整对外形状。后续平台的回执必须长这样，字段名与 `Option` 的
    /// 序列化方式（缺省出 `null`，不是省略键）都在此钉死。
    #[test]
    fn receipt_json_shape_is_the_contract() {
        let full = serde_json::to_string(&PublishReceipt {
            platform: "xhs",
            execution: Execution::Published,
            url: Some("https://www.xiaohongshu.com/explore/abc".to_string()),
            skipped: Some(Skipped {
                code: "already_published",
                reason: "台账里已有同指纹内容".to_string(),
            }),
            detail: "note-01：已发布".to_string(),
        })
        .unwrap();
        assert_eq!(
            full,
            r#"{"platform":"xhs","execution":"published","url":"https://www.xiaohongshu.com/explore/abc","skipped":{"code":"already_published","reason":"台账里已有同指纹内容"},"detail":"note-01：已发布"}"#,
            "回执对外形状变了：读它的脚本会拿到 null 或找不到键，且新平台可借口自造字段"
        );

        // 没有链接、没有被拦：两个 Option 都必须显式出 null，不能被 skip_serializing_if 省掉。
        let bare = serde_json::to_string(&PublishReceipt {
            platform: "youtube",
            execution: Execution::Previewed,
            url: None,
            skipped: None,
            detail: "预演：未发起任何请求".to_string(),
        })
        .unwrap();
        assert_eq!(
            bare,
            r#"{"platform":"youtube","execution":"previewed","url":null,"skipped":null,"detail":"预演：未发起任何请求"}"#
        );
    }

    fn sample_receipt() -> PublishReceipt {
        PublishReceipt {
            platform: "xhs",
            execution: Execution::Published,
            url: Some("https://www.xiaohongshu.com/explore/abc".to_owned()),
            skipped: None,
            detail: "note-01：已发布".to_owned(),
        }
    }

    /// 同一输入同封签；任一参与字段变化封签必须变（包括 Option 的 None/Some 切换）。
    #[test]
    fn seal_is_deterministic_and_field_sensitive() {
        let base = sample_receipt();
        let seal = seal_receipt(&base);
        assert_eq!(seal, seal_receipt(&base));
        assert_eq!(seal.algo, SEAL_ALGO_V1);
        assert_eq!(seal.sha256.len(), 64);

        let mut variants = Vec::new();
        let mut changed = base.clone();
        changed.platform = "wechat";
        variants.push(changed);
        let mut changed = base.clone();
        changed.execution = Execution::Previewed;
        variants.push(changed);
        let mut changed = base.clone();
        changed.url = None;
        variants.push(changed);
        let mut changed = base.clone();
        changed.detail = "note-01：已发布 ".to_owned();
        variants.push(changed);
        let mut changed = base.clone();
        changed.skipped = Some(Skipped {
            code: "daily_cap",
            reason: "今日额度已满".to_owned(),
        });
        variants.push(changed);
        for variant in &variants {
            assert_ne!(
                seal_receipt(variant),
                seal,
                "参与字段变了封签必须不同：{variant:?}"
            );
        }
        let mut skipped_code = base.clone();
        skipped_code.skipped = Some(Skipped {
            code: "a",
            reason: "r".to_owned(),
        });
        let mut skipped_reason = base.clone();
        skipped_reason.skipped = Some(Skipped {
            code: "b",
            reason: "r".to_owned(),
        });
        assert_ne!(seal_receipt(&skipped_code), seal_receipt(&skipped_reason));
    }

    /// 未知算法版本必须显式报错，不能被当成通过或静默退回 v1。
    #[test]
    fn unknown_seal_algorithm_is_error_not_pass() {
        let bytes = canonical_receipt_bytes(&sample_receipt());
        let seal = seal_receipt(&sample_receipt());
        assert_eq!(
            verify_tagged(Some(SEAL_ALGO_V1), &seal.sha256, &bytes),
            Ok(true)
        );
        assert_eq!(verify_tagged(None, &seal.sha256, &bytes), Ok(true));
        assert_eq!(
            verify_tagged(Some(SEAL_ALGO_V1), "deadbeef", &bytes),
            Ok(false)
        );
        let err = verify_tagged(Some("v2"), &seal.sha256, &bytes).unwrap_err();
        assert!(err.contains("v2") && err.contains(SEAL_ALGO_V1), "{err}");
    }

    /// 新回执 JSON 必须带封签与三栏，且三栏各非空；旧字段名与值保持原样。
    #[test]
    fn sealed_output_has_seal_and_all_three_honesty_columns() {
        let raw = sealed_receipt_json(&sample_receipt());
        let value: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(value["platform"], "xhs");
        assert_eq!(value["execution"], "published");
        assert_eq!(value["seal"]["algo"], SEAL_ALGO_V1);
        assert_eq!(value["seal"]["sha256"].as_str().unwrap().len(), 64);
        for column in ["proven", "assumed", "not_covered"] {
            let items = value[column].as_array().unwrap();
            assert!(!items.is_empty(), "{column} 不得为空");
        }
        let parsed = parse_receipt_json(&raw).unwrap();
        assert_eq!(parsed.seal_status(), SealStatus::Valid);
        assert!(
            parsed.proven.is_some() && parsed.assumed.is_some() && parsed.not_covered.is_some()
        );
    }

    /// 同输入重复生成逐字节一致；引号/换行/控制字符不破坏 JSON 结构且封签可复算。
    #[test]
    fn sealed_json_is_deterministic_and_escapes_special_chars() {
        let mut receipt = sample_receipt();
        receipt.detail = "含\"引号\"\n换行\t与控制\u{1}字符\\反斜杠".to_owned();
        receipt.url = None;
        receipt.skipped = Some(Skipped {
            code: "dry_run",
            reason: "未加 \"--execute\"".to_owned(),
        });
        let first = sealed_receipt_json(&receipt);
        let second = sealed_receipt_json(&receipt);
        assert_eq!(first, second, "重复生成必须逐字节一致");
        let parsed = parse_receipt_json(&first).unwrap();
        assert_eq!(parsed.detail, receipt.detail);
        assert_eq!(
            parsed.skipped.as_ref().unwrap().reason,
            "未加 \"--execute\""
        );
        assert_eq!(parsed.seal_status(), SealStatus::Valid);
    }

    /// 篡改任一字段后重算不符必须报 Mismatch；旧格式缺封签可解析但标 Unsealed。
    #[test]
    fn tampered_seal_mismatches_and_old_receipt_is_unsealed() {
        let raw = sealed_receipt_json(&sample_receipt());
        let mut value: serde_json::Value = serde_json::from_str(&raw).unwrap();
        value["url"] = serde_json::Value::String("https://evil.example/x".to_owned());
        let tampered = parse_receipt_json(&value.to_string()).unwrap();
        assert_eq!(tampered.seal_status(), SealStatus::Mismatch);

        let mut unsupported = serde_json::from_str::<serde_json::Value>(&raw).unwrap();
        unsupported["seal"]["algo"] = serde_json::Value::String("v9".to_owned());
        let parsed = parse_receipt_json(&unsupported.to_string()).unwrap();
        assert!(matches!(
            parsed.seal_status(),
            SealStatus::UnsupportedAlgorithm(message) if message.contains("v9")
        ));

        let old = r#"{"platform":"xhs","execution":"published","url":"https://x/1","skipped":null,"detail":"旧回执"}"#;
        let legacy = parse_receipt_json(old).expect("旧格式必须能解析");
        assert!(legacy.seal.is_none());
        assert_eq!(legacy.seal_status(), SealStatus::Unsealed);
        assert_eq!(legacy.seal_status().as_str(), "unsealed");
        assert_eq!(legacy.url.as_deref(), Some("https://x/1"));
        assert_eq!(legacy.detail, "旧回执");
    }
}
