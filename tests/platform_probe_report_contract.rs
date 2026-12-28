//! SB-PROBE 离线校验：真机分类报告规范（`docs/PLATFORM_PROBE_REPORT_ZH.md`）、
//! 机器可读 schema（`docs/platform-probe-report.schema.json`）与脱敏示例
//! （`docs/platform-probe-report.example.json`）三处对账。
//!
//! 承接 #701 南向规范与 #702 暂定定级：X / YouTube 同为 L0，缺的是 SB-PROBE
//! 真机分类报告。本文只锁形状与判据，不产生真机证据——示例的
//! `evidence_kind` 是 `example`、结论 `remains_L0`，谁把它改成 L1 候选
//! 这里就红。L1 判据（真机 ok + 真机负向分类 + 漂移 fixture）写成可执行
//! 校验并带反向自测，恒绿的校验不登记。

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use serde_json::Value;

/// 分类封闭枚举，与规范第二节、schema `classification.enum` 三处一致。
const CLASSIFICATIONS: [&str; 9] = [
    "ok",
    "login_required",
    "challenge_required",
    "credential_missing",
    "permission_denied",
    "selector_drift",
    "rate_limited",
    "network_unreachable",
    "unknown",
];

const LANES: [&str; 4] = ["api", "cdp", "offline-package", "local-export"];
const EVIDENCE_KINDS: [&str; 3] = ["real_device", "fixture", "example"];
const VERDICTS: [&str; 2] = ["L1_candidate", "remains_L0"];
const CHECK_RESULTS: [&str; 3] = ["pass", "fail", "skip"];

/// 脱敏禁键：报告任何层级出现这些键名即判红（规范第六节）。
const FORBIDDEN_KEYS: [&str; 8] = [
    "token",
    "cookie",
    "password",
    "authorization",
    "refresh_token",
    "secret",
    "access_token",
    "api_key",
];

/// 升 L1 必备的负向真机分类用例（任一通过即可，规范第四节第 2 条）。
const NEGATIVE_CASES: [&str; 2] = ["SB-PROBE-02", "SB-PROBE-03"];

fn read_repo_file(rel: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(rel);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("读不到 {rel}: {e}"))
}

fn read_json(rel: &str) -> Value {
    serde_json::from_str(&read_repo_file(rel))
        .unwrap_or_else(|e| panic!("{rel} 不是合法 JSON: {e}"))
}

fn str_field<'a>(obj: &'a Value, key: &str, ctx: &str) -> Result<&'a str, String> {
    obj.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| format!("{ctx} 的 `{key}` 必须是非空字符串"))
}

fn check_no_forbidden_keys(value: &Value, ctx: &str) -> Result<(), String> {
    match value {
        Value::Object(map) => {
            for (key, inner) in map {
                if FORBIDDEN_KEYS.contains(&key.to_lowercase().as_str()) {
                    return Err(format!("{ctx} 含脱敏禁键 `{key}`，凭据不得进报告"));
                }
                check_no_forbidden_keys(inner, ctx)?;
            }
            Ok(())
        }
        Value::Array(items) => items
            .iter()
            .try_for_each(|i| check_no_forbidden_keys(i, ctx)),
        _ => Ok(()),
    }
}

/// 一份报告是否满足规范第四节 L1 四条判据中的证据部分（字段齐全与脱敏
/// 由 `validate_report` 另行校验）。`checks` 里每条用例带自己的
/// `evidence_kind` 时以用例为准，缺省继承报告级。
fn l1_evidence_satisfied(report: &Value) -> bool {
    let report_kind = report
        .get("evidence_kind")
        .and_then(Value::as_str)
        .unwrap_or("");
    let checks = match report.get("checks").and_then(Value::as_array) {
        Some(checks) => checks,
        None => return false,
    };
    let passed = |id: &str, kinds: &[&str]| {
        checks.iter().any(|check| {
            check.get("id").and_then(Value::as_str) == Some(id)
                && check.get("result").and_then(Value::as_str) == Some("pass")
                && kinds.contains(
                    &check
                        .get("evidence_kind")
                        .and_then(Value::as_str)
                        .unwrap_or(report_kind),
                )
        })
    };
    passed("SB-PROBE-01", &["real_device"])
        && NEGATIVE_CASES.iter().any(|id| passed(id, &["real_device"]))
        && passed("SB-PROBE-04", &["real_device", "fixture"])
}

fn validate_report(report: &Value) -> Result<(), String> {
    let ctx = "probe 报告";
    if str_field(report, "schema", ctx)? != "platform-probe-report/v1" {
        return Err(format!("{ctx} 的 schema 必须是 platform-probe-report/v1"));
    }
    str_field(report, "adapter", ctx)?;
    let lane = str_field(report, "lane", ctx)?;
    if !LANES.contains(&lane) {
        return Err(format!("{ctx} 的 lane `{lane}` 不在 {LANES:?}"));
    }
    let classification = str_field(report, "classification", ctx)?;
    if !CLASSIFICATIONS.contains(&classification) {
        return Err(format!(
            "{ctx} 的 classification `{classification}` 不在封闭枚举 {CLASSIFICATIONS:?}，新取值先改规范与 schema"
        ));
    }
    let evidence_kind = str_field(report, "evidence_kind", ctx)?;
    if !EVIDENCE_KINDS.contains(&evidence_kind) {
        return Err(format!("{ctx} 的 evidence_kind `{evidence_kind}` 不合法"));
    }
    let verdict = str_field(report, "verdict", ctx)?;
    if !VERDICTS.contains(&verdict) {
        return Err(format!("{ctx} 的 verdict `{verdict}` 不合法"));
    }
    for key in [
        "tested_at",
        "valid_until",
        "tester",
        "moonpub_version",
        "commit",
        "command",
        "next_action",
    ] {
        str_field(report, key, ctx)?;
    }
    let surface = report
        .get("platform_surface")
        .ok_or_else(|| format!("{ctx} 缺 platform_surface"))?;
    str_field(surface, "host", ctx)?;
    str_field(surface, "surface", ctx)?;
    let checks = report
        .get("checks")
        .and_then(Value::as_array)
        .filter(|c| !c.is_empty())
        .ok_or_else(|| format!("{ctx} 的 checks 必须是非空数组，没跑的用例写 skip 不许省略"))?;
    let mut seen = BTreeSet::new();
    for check in checks {
        let id = str_field(check, "id", ctx)?;
        if !seen.insert(id.to_owned()) {
            return Err(format!("{ctx} 的 checks 里 `{id}` 重复"));
        }
        str_field(check, "expected", ctx)?;
        let result = str_field(check, "result", ctx)?;
        if !CHECK_RESULTS.contains(&result) {
            return Err(format!("{ctx} 用例 `{id}` 的 result `{result}` 不合法"));
        }
        if result == "pass" {
            let actual = check.get("actual").and_then(Value::as_str);
            if actual != Some(str_field(check, "expected", ctx)?) {
                return Err(format!(
                    "{ctx} 用例 `{id}` 记 pass 但 actual 与 expected 不一致"
                ));
            }
        }
    }
    check_no_forbidden_keys(report, ctx)?;
    // 级别是证据的函数：L1 候选必须四条判据全满足，unknown / 非真机
    // 证据 / 缺负向分类都只能 remains_L0。
    if verdict == "L1_candidate" {
        if classification != "ok" {
            return Err(format!(
                "{ctx} classification 是 `{classification}` 却声称 L1_candidate"
            ));
        }
        if evidence_kind != "real_device" {
            return Err(format!(
                "{ctx} evidence_kind 是 `{evidence_kind}`，只有 real_device 能支撑升 L1"
            ));
        }
        if !l1_evidence_satisfied(report) {
            return Err(format!(
                "{ctx} 声称 L1_candidate 但证据不齐：需 SB-PROBE-01 真机 pass、SB-PROBE-02/03 任一真机 pass、SB-PROBE-04 pass"
            ));
        }
    }
    Ok(())
}

#[test]
fn example_report_is_valid_and_not_evidence() {
    let example = read_json("docs/platform-probe-report.example.json");
    validate_report(&example).expect("示例报告必须通过离线校验");
    assert_eq!(
        example["evidence_kind"], "example",
        "示例的 evidence_kind 必须是 example，示例不是证据"
    );
    assert_eq!(
        example["verdict"], "remains_L0",
        "示例结论必须是 remains_L0，不得引用示例升 L1"
    );
    assert_eq!(
        example["classification"], "unknown",
        "未真机运行的示例只能兜底 unknown"
    );
}

#[test]
fn schema_and_spec_agree_on_classification_enum() {
    let schema = read_json("docs/platform-probe-report.schema.json");
    let enum_values: Vec<&str> = schema["properties"]["classification"]["enum"]
        .as_array()
        .expect("schema 必须声明 classification.enum")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert_eq!(
        enum_values, CLASSIFICATIONS,
        "schema 的 classification 枚举必须与契约测试一致"
    );
    let spec = read_repo_file("docs/PLATFORM_PROBE_REPORT_ZH.md");
    for name in CLASSIFICATIONS {
        assert!(
            spec.contains(&format!("`{name}`")),
            "规范文档缺分类 `{name}`，文档 / schema / 测试三处必须对账"
        );
    }
    for case in ["SB-PROBE-01", "SB-PROBE-02", "SB-PROBE-03", "SB-PROBE-04"] {
        assert!(spec.contains(case), "规范文档缺升 L1 必备用例 {case}");
    }
    assert!(
        spec.contains("仍是 L0") || spec.contains("维持 #702 的 L0"),
        "规范必须写明本文合并后 X / YouTube 仍 L0，不冒充真机证据"
    );
}

#[test]
fn validator_rejects_l1_claims_without_real_device_evidence() {
    let base = read_json("docs/platform-probe-report.example.json");
    let mut mutations: Vec<(&str, Value)> = Vec::new();

    let mut m = base.clone();
    m["verdict"] = Value::from("L1_candidate");
    mutations.push(("example 证据声称 L1", m));

    let mut m = base.clone();
    m["evidence_kind"] = Value::from("real_device");
    m["classification"] = Value::from("ok");
    m["verdict"] = Value::from("L1_candidate");
    mutations.push(("真机 ok 但缺负向与漂移用例", m));

    let mut m = base.clone();
    m["classification"] = Value::from("logged_out");
    mutations.push(("发明分类近义词", m));

    let mut m = base.clone();
    m["account_ref"] = Value::from("x");
    m["platform_surface"]["token"] = Value::from("should-not-be-here");
    mutations.push(("报告含脱敏禁键", m));

    let mut m = base.clone();
    m["checks"][0]["result"] = Value::from("pass");
    mutations.push(("pass 但 actual 与 expected 不一致", m));

    for (name, mutated) in mutations {
        assert!(
            validate_report(&mutated).is_err(),
            "反向自测：{name} 必须被校验判红，恒绿校验不登记"
        );
    }
}

#[test]
fn validator_accepts_complete_l1_evidence_shape() {
    // 合成形状只证明判据可满足，不构成真机证据；真实报告由维护者真机
    // 运行后附在升 L1 的 PR 里。
    let mut report = read_json("docs/platform-probe-report.example.json");
    report["evidence_kind"] = Value::from("real_device");
    report["classification"] = Value::from("ok");
    report["verdict"] = Value::from("L1_candidate");
    report["checks"] = serde_json::json!([
        {"id": "SB-PROBE-01", "expected": "ok", "actual": "ok", "result": "pass", "note": "合成形状"},
        {"id": "SB-PROBE-02", "expected": "login_required", "actual": "login_required", "result": "pass", "note": "合成形状"},
        {"id": "SB-PROBE-04", "expected": "selector_drift", "actual": "selector_drift", "result": "pass", "note": "合成形状", "evidence_kind": "fixture"}
    ]);
    validate_report(&report).expect("四条判据齐全的形状必须能通过校验");
}
