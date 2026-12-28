//! SB-DESC 离线校验：存量平台适配器描述符（`docs/platform-adapters.json`）
//! 必须字段完整、id 与统一发布台账一致、闸门顺序合规、暂定级有证据支撑，
//! 且与人读注册表（`docs/PLATFORM_ADAPTER_REGISTRY_ZH.md`）定级一致。
//!
//! 规范见 `docs/PLATFORM_ADAPTER_CONFORMANCE_ZH.md` 第二、五节。描述符是声明
//! 不是承诺：验证不了的字段写 `unknown`，级别是证据的函数——L2/L3 必须有
//! 真机执行证据，L3 还必须有真机回读证据，没有证据的级别在这里红，而不是
//! 靠文档自述。已被能力注册表 `content_limits` 覆盖的限额数字与注册表真值
//! 对账，防止描述符变成第二个真源。

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use serde_json::Value;

/// 台账平台 id（`src/publish_ledger.rs`）加不在台账内的 Zola 导出目标。
const EXPECTED_IDS: [&str; 9] = [
    "wechat",
    "xhs",
    "douyin",
    "kuaishou",
    "wechat-channels",
    "bili",
    "twitter",
    "youtube",
    "zola",
];

const LANES: [&str; 4] = ["api", "cdp", "offline-package", "local-export"];
const CAPABILITIES: [&str; 6] = [
    "probe",
    "dry_run",
    "execute",
    "draft_only",
    "verify_published",
    "metrics_sync",
];
const EVIDENCE_KINDS: [&str; 3] = ["real_device", "code_only", "unknown"];
const LIMIT_TIERS: [&str; 4] = ["measured", "platform", "unverified", "local"];
const GATES: [&str; 6] = [
    "ai_label",
    "copy_risk",
    "diversion",
    "forbidden_hits",
    "ledger_daily_cap",
    "ledger_dedup",
];
const AUTH_KINDS: [&str; 5] = [
    "api_token_or_qr_session",
    "qr_session",
    "cookie_session",
    "oauth_or_qr_session",
    "none",
];
const LEVELS: [&str; 4] = ["L0", "L1", "L2", "L3"];

fn read_repo_file(rel: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(rel);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("读不到 {rel}: {e}"))
}

fn descriptors() -> Value {
    serde_json::from_str(&read_repo_file("docs/platform-adapters.json"))
        .expect("docs/platform-adapters.json 必须是合法 JSON")
}

fn field<'a>(obj: &'a Value, key: &str, ctx: &str) -> Result<&'a Value, String> {
    obj.get(key).ok_or_else(|| format!("{ctx} 缺字段 `{key}`"))
}

fn str_field<'a>(obj: &'a Value, key: &str, ctx: &str) -> Result<&'a str, String> {
    field(obj, key, ctx)?
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| format!("{ctx} 的 `{key}` 必须是非空字符串"))
}

fn str_array<'a>(obj: &'a Value, key: &str, ctx: &str) -> Result<Vec<&'a str>, String> {
    let items = field(obj, key, ctx)?
        .as_array()
        .ok_or_else(|| format!("{ctx} 的 `{key}` 必须是数组"))?;
    items
        .iter()
        .map(|item| {
            item.as_str()
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| format!("{ctx} 的 `{key}` 只能含非空字符串"))
        })
        .collect()
}

fn capability<'a>(adapter: &'a Value, name: &str, ctx: &str) -> Result<&'a Value, String> {
    let caps = field(adapter, "capabilities", ctx)?;
    field(caps, name, ctx)
}

fn capability_is_real_device(adapter: &Value, name: &str, ctx: &str) -> Result<bool, String> {
    let cap = capability(adapter, name, ctx)?;
    let supported = field(cap, "supported", ctx)?
        .as_bool()
        .ok_or_else(|| format!("{ctx} 能力 `{name}` 的 supported 必须是布尔"))?;
    Ok(supported && str_field(cap, "evidence", ctx)? == "real_device")
}

fn validate_adapter(adapter: &Value) -> Result<String, String> {
    let id = str_field(adapter, "id", "adapter")?.to_owned();
    let ctx = format!("适配器 `{id}`");
    str_field(adapter, "display_name", &ctx)?;
    str_array(adapter, "registry_ids", &ctx)?;
    let lanes = str_array(adapter, "lanes", &ctx)?;
    if lanes.is_empty() || lanes.iter().any(|lane| !LANES.contains(lane)) {
        return Err(format!("{ctx} 的 lanes 必须是非空且只含 {LANES:?}"));
    }
    if str_array(adapter, "content_kinds", &ctx)?.is_empty() {
        return Err(format!("{ctx} 的 content_kinds 不得为空，要逐形态列"));
    }
    for name in CAPABILITIES {
        let cap = capability(adapter, name, &ctx)?;
        let supported = field(cap, "supported", &ctx)?
            .as_bool()
            .ok_or_else(|| format!("{ctx} 能力 `{name}` 的 supported 必须是布尔"))?;
        let evidence = str_field(cap, "evidence", &ctx)?;
        if !EVIDENCE_KINDS.contains(&evidence) {
            return Err(format!("{ctx} 能力 `{name}` 的 evidence 非法：{evidence}"));
        }
        let via = field(cap, "via", &ctx)?;
        if supported {
            if via.as_str().is_none_or(|s| s.trim().is_empty()) {
                return Err(format!("{ctx} 能力 `{name}` 声明 supported 必须写 via"));
            }
            if evidence == "unknown" {
                return Err(format!(
                    "{ctx} 能力 `{name}` 声明 supported 时 evidence 不得是 unknown"
                ));
            }
        } else if !via.is_null() {
            return Err(format!("{ctx} 能力 `{name}` 未支持时 via 必须是 null"));
        }
    }
    let limits = field(adapter, "limits", &ctx)?
        .as_array()
        .ok_or_else(|| format!("{ctx} 的 limits 必须是数组"))?;
    for limit in limits {
        str_field(limit, "name", &ctx)?;
        str_field(limit, "unit", &ctx)?;
        str_field(limit, "note", &ctx)?;
        let tier = str_field(limit, "evidence_tier", &ctx)?;
        if !LIMIT_TIERS.contains(&tier) {
            return Err(format!("{ctx} 的 limits 证据档位非法：{tier}"));
        }
        let max = field(limit, "max", &ctx)?;
        if !max.is_null() && max.as_u64().is_none_or(|n| n == 0) {
            return Err(format!(
                "{ctx} 的 limits.max 必须是正整数或 null（unknown）"
            ));
        }
    }
    let gates = str_array(adapter, "gates", &ctx)?;
    let mut seen_gates = BTreeSet::new();
    for gate in &gates {
        if !GATES.contains(gate) {
            return Err(format!("{ctx} 登记了未知闸门 `{gate}`"));
        }
        if !seen_gates.insert(*gate) {
            return Err(format!("{ctx} 的闸门 `{gate}` 重复登记"));
        }
    }
    if let (Some(ai), Some(copy)) = (
        gates.iter().position(|g| *g == "ai_label"),
        gates.iter().position(|g| *g == "copy_risk"),
    ) {
        if ai > copy {
            return Err(format!(
                "{ctx} 的 AI 拒绝必须排在文案高危词之前（全仓约定）"
            ));
        }
    }
    let auth = str_field(adapter, "auth", &ctx)?;
    if !AUTH_KINDS.contains(&auth) {
        return Err(format!(
            "{ctx} 的 auth 只能声明方式枚举 {AUTH_KINDS:?}，不得写凭据本身：{auth}"
        ));
    }
    str_field(adapter, "human_confirm_point", &ctx)?;
    if field(adapter, "descriptor_version", &ctx)?.as_u64() != Some(1) {
        return Err(format!("{ctx} 的 descriptor_version 必须是 1"));
    }
    let conformance = field(adapter, "conformance", &ctx)?;
    let level = str_field(conformance, "level", &ctx)?;
    if !LEVELS.contains(&level) {
        return Err(format!("{ctx} 的暂定级非法：{level}"));
    }
    str_field(conformance, "scope", &ctx)?;
    if str_array(conformance, "evidence", &ctx)?.is_empty() {
        return Err(format!("{ctx} 的定级必须带证据，级别不是自评"));
    }
    if str_array(conformance, "known_limits", &ctx)?.is_empty() {
        return Err(format!("{ctx} 必须登记 known_limits，诚实边界不许空"));
    }
    if matches!(level, "L2" | "L3") && !capability_is_real_device(adapter, "execute", &ctx)? {
        return Err(format!("{ctx} 定 {level} 必须有真机执行证据"));
    }
    if level == "L3" && !capability_is_real_device(adapter, "verify_published", &ctx)? {
        return Err(format!("{ctx} 定 L3 必须有真机回读验证证据"));
    }
    if level == "L1" && !capability_is_real_device(adapter, "probe", &ctx)? {
        return Err(format!("{ctx} 定 L1 必须有真机 probe 分类证据"));
    }
    Ok(id)
}

fn validate(root: &Value) -> Result<Vec<String>, String> {
    if str_field(root, "schema", "描述符根")? != "platform-adapter-descriptors/v1" {
        return Err("描述符 schema 必须是 platform-adapter-descriptors/v1".to_owned());
    }
    if field(root, "descriptor_version", "描述符根")?.as_u64() != Some(1) {
        return Err("描述符 descriptor_version 必须是 1".to_owned());
    }
    str_field(root, "assessed_at", "描述符根")?;
    let adapters = field(root, "adapters", "描述符根")?
        .as_array()
        .ok_or_else(|| "描述符 adapters 必须是数组".to_owned())?;
    let mut ids = Vec::new();
    for adapter in adapters {
        ids.push(validate_adapter(adapter)?);
    }
    let unique: BTreeSet<&String> = ids.iter().collect();
    if unique.len() != ids.len() {
        return Err(format!("适配器 id 重复：{ids:?}"));
    }
    let expected: BTreeSet<&str> = EXPECTED_IDS.iter().copied().collect();
    let actual: BTreeSet<&str> = ids.iter().map(String::as_str).collect();
    if actual != expected {
        return Err(format!(
            "适配器 id 集必须与台账平台加 zola 一致，期望 {expected:?}，实际 {actual:?}"
        ));
    }
    Ok(ids)
}

#[test]
fn stock_adapter_descriptors_satisfy_sb_desc() {
    let root = descriptors();
    let ids = validate(&root).unwrap_or_else(|e| panic!("SB-DESC 校验失败：{e}"));
    assert_eq!(ids.len(), EXPECTED_IDS.len());
}

/// 已被能力注册表覆盖的限额，描述符数字必须与注册表真值一致。
#[test]
fn descriptor_limits_match_capability_registry_where_covered() {
    let root = descriptors();
    let ties = [
        ("wechat", "title_chars", "wechat-draft", "title_chars"),
        ("wechat", "digest_units", "wechat-draft", "digest_units"),
        (
            "xhs",
            "max_images_per_note",
            "xiaohongshu-package",
            "max_images_per_note",
        ),
        ("xhs", "title_units", "xiaohongshu-package", "title_units"),
        ("xhs", "body_chars", "xiaohongshu-package", "body_chars"),
        ("bili", "max_images", "bilibili-image-post", "max_images"),
        ("bili", "text_chars", "bilibili-image-post", "text_chars"),
    ];
    let registry = moonpub::plugin::builtin_capabilities();
    for (adapter_id, limit_name, capability_id, registry_limit) in ties {
        let adapter = root["adapters"]
            .as_array()
            .expect("adapters 数组")
            .iter()
            .find(|a| a["id"] == adapter_id)
            .unwrap_or_else(|| panic!("描述符缺适配器 {adapter_id}"));
        let descriptor_max = adapter["limits"]
            .as_array()
            .expect("limits 数组")
            .iter()
            .find(|l| l["name"] == limit_name)
            .unwrap_or_else(|| panic!("{adapter_id} 描述符缺限额 {limit_name}"))["max"]
            .as_u64()
            .unwrap_or_else(|| panic!("{adapter_id}.{limit_name} 已被注册表覆盖，不得写 unknown"));
        let registry_max = registry
            .iter()
            .find(|c| c.id == capability_id)
            .unwrap_or_else(|| panic!("能力注册表缺 {capability_id}"))
            .content_limits
            .iter()
            .find(|l| l.name == registry_limit)
            .unwrap_or_else(|| panic!("{capability_id} 注册表缺限额 {registry_limit}"))
            .max as u64;
        assert_eq!(
            descriptor_max, registry_max,
            "{adapter_id}.{limit_name} 与能力注册表真值不一致：改数字只改执行侧常量后同步描述符"
        );
    }
}

/// 人读注册表的定级总表必须与描述符暂定级一致，不许两边各说一份。
#[test]
fn registry_doc_levels_match_descriptors() {
    let root = descriptors();
    let doc = read_repo_file("docs/PLATFORM_ADAPTER_REGISTRY_ZH.md");
    for adapter in root["adapters"].as_array().expect("adapters 数组") {
        let id = adapter["id"].as_str().expect("id 字符串");
        let level = adapter["conformance"]["level"]
            .as_str()
            .expect("level 字符串");
        let row = doc
            .lines()
            .find(|line| line.starts_with(&format!("| `{id}` |")))
            .unwrap_or_else(|| panic!("注册表定级总表缺 `{id}` 行"));
        assert!(
            row.contains(&format!("| {level} |")),
            "注册表里 `{id}` 的级别与描述符 {level} 不一致：{row}"
        );
    }
}

/// 反向自测：校验本身必须能红。恒绿的 SB-DESC 等于没有。
#[test]
fn sb_desc_validation_rejects_broken_descriptors() {
    let root = descriptors();

    let mut duplicate = root.clone();
    duplicate["adapters"][1]["id"] = Value::String("wechat".to_owned());
    assert!(validate(&duplicate).is_err(), "id 重复必须红");

    let mut swapped_gates = root.clone();
    swapped_gates["adapters"][1]["gates"] =
        serde_json::json!(["copy_risk", "ai_label", "ledger_dedup"]);
    assert!(
        validate(&swapped_gates).is_err(),
        "AI 闸排到文案闸之后必须红"
    );

    let mut missing_confirm = root.clone();
    missing_confirm["adapters"][0]
        .as_object_mut()
        .expect("adapter 对象")
        .remove("human_confirm_point");
    assert!(validate(&missing_confirm).is_err(), "缺人工确认点必须红");

    let mut inflated_level = root.clone();
    let bili = inflated_level["adapters"]
        .as_array_mut()
        .expect("adapters 数组")
        .iter_mut()
        .find(|a| a["id"] == "bili")
        .expect("bili 适配器");
    bili["capabilities"]["verify_published"]["evidence"] = Value::String("code_only".to_owned());
    assert!(
        validate(&inflated_level).is_err(),
        "L3 没有真机回读证据必须红"
    );
}
