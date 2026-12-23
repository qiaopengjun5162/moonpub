//! 计划/报告文件的封签读写（design §2.3.2）：
//! `seal = sha256(canonical_json(payload_without_seal))`。
//!
//! 文件落在 `<articles>/.moonpub/<kind>-<unix>.json`，不纳入 git；apply 前
//! 必须重新验签——文件缺失、不是合法 JSON、缺 `seal` 或字节被改都返回
//! `AppError`（非零、零写），不静默放行。

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::error::AppError;
use crate::publish_ledger::unix_now;
use crate::receipt::{hex_equal, sha256_hex};

pub(crate) const PLAN_DIR: &str = ".moonpub";
const SEAL_FIELD: &str = "seal";
const MAX_NAME_ATTEMPTS: u32 = 10_000;

/// 规范 JSON：对象按键排序、无多余空白，保证跨机器、跨进程、跨
/// `serde_json` 构建特性都能复算出同一串字节。
pub(crate) fn canonical_json(value: &Value) -> String {
    let mut out = String::new();
    write_canonical(value, &mut out);
    out
}

fn write_canonical(value: &Value, out: &mut String) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(flag) => out.push_str(if *flag { "true" } else { "false" }),
        Value::Number(number) => out.push_str(&number.to_string()),
        Value::String(text) => out.push_str(&serde_json::to_string(text).unwrap_or_default()),
        Value::Array(items) => write_canonical_array(items, out),
        Value::Object(map) => write_canonical_object(map, out),
    }
}

fn write_canonical_array(items: &[Value], out: &mut String) {
    out.push('[');
    for (index, item) in items.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        write_canonical(item, out);
    }
    out.push(']');
}

fn write_canonical_object(map: &serde_json::Map<String, Value>, out: &mut String) {
    let mut keys: Vec<&String> = map.keys().collect();
    keys.sort();
    out.push('{');
    for (index, key) in keys.into_iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str(&serde_json::to_string(key).unwrap_or_default());
        out.push(':');
        write_canonical(&map[key], out);
    }
    out.push('}');
}

/// 不含 `seal` 字段的规范字节 → sha256。
pub(crate) fn seal_of(payload: &Value) -> String {
    let stripped = without_seal(payload);
    sha256_hex(canonical_json(&stripped).as_bytes())
}

fn without_seal(payload: &Value) -> Value {
    let mut value = payload.clone();
    if let Value::Object(map) = &mut value {
        map.remove(SEAL_FIELD);
    }
    value
}

/// 写 `<articles>/.moonpub/<kind>-<unix>.json`（同一秒重复写加序号），
/// 返回实际路径与带 `seal` 的完整内容。
pub(crate) fn write_plan(
    articles_dir: &Path,
    kind: &str,
    mut payload: Value,
) -> Result<(PathBuf, Value), AppError> {
    if !payload.is_object() {
        return Err(build_err("plan payload must be a JSON object"));
    }
    let seal = seal_of(&payload);
    if let Value::Object(map) = &mut payload {
        map.insert(SEAL_FIELD.to_owned(), Value::String(seal));
    }
    let path = next_plan_path(articles_dir, kind);
    write_json(&path, &payload)?;
    Ok((path, payload))
}

fn next_plan_path(articles_dir: &Path, kind: &str) -> PathBuf {
    let dir = articles_dir.join(PLAN_DIR);
    let stamp = unix_now();
    let first = dir.join(format!("{kind}-{stamp}.json"));
    if !first.exists() {
        return first;
    }
    for suffix in 1..MAX_NAME_ATTEMPTS {
        let candidate = dir.join(format!("{kind}-{stamp}-{suffix}.json"));
        if !candidate.exists() {
            return candidate;
        }
    }
    dir.join(format!("{kind}-{stamp}-{}.json", std::process::id()))
}

fn write_json(path: &Path, payload: &Value) -> Result<(), AppError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|source| AppError::Io {
            path: parent.to_path_buf(),
            source,
        })?;
    }
    let mut body = serde_json::to_string_pretty(payload).map_err(|err| AppError::Io {
        path: path.to_path_buf(),
        source: io::Error::other(err.to_string()),
    })?;
    body.push('\n');
    fs::write(path, body).map_err(|source| AppError::Io {
        path: path.to_path_buf(),
        source,
    })
}

/// 读取计划/报告文件并重算封签；任何不符都返回 `AppError`（非零、零写）。
pub(crate) fn load_and_verify(path: &Path) -> Result<Value, AppError> {
    let raw = fs::read_to_string(path).map_err(|source| AppError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    let value: Value = serde_json::from_str(&raw)
        .map_err(|err| build_err(&format!("{} is not valid JSON: {err}", path.display())))?;
    let recorded = value
        .get(SEAL_FIELD)
        .and_then(Value::as_str)
        .ok_or_else(|| build_err(&format!("{} has no seal field", path.display())))?
        .to_owned();
    let expected = seal_of(&value);
    if !hex_equal(&recorded, &expected) {
        return Err(build_err(&format!(
            "{} seal mismatch (recorded {recorded}, recomputed {expected}): the file changed after it was written",
            path.display()
        )));
    }
    Ok(value)
}

fn build_err(message: &str) -> AppError {
    AppError::BuildFailed {
        step: "knowledge plan",
        message: message.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn payload() -> Value {
        json!({
            "schema": "archive-plan/v1",
            "action": "planned",
            "entries": [{"path": "a.md", "action": "archive"}],
        })
    }

    #[test]
    fn canonical_json_sorts_object_keys_and_keeps_arrays_ordered() {
        let left = json!({"b": 1, "a": {"z": true, "y": [2, 1]}});
        let right = json!({"a": {"y": [2, 1], "z": true}, "b": 1});
        assert_eq!(canonical_json(&left), canonical_json(&right));
        assert_eq!(canonical_json(&left), r#"{"a":{"y":[2,1],"z":true},"b":1}"#);
        assert_ne!(seal_of(&left), seal_of(&json!({"a": {"y": [1, 2]}})));
    }

    #[test]
    fn write_then_load_verifies_and_returns_sealed_payload() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (path, sealed) = write_plan(dir.path(), "archive-plan", payload()).expect("write");
        assert!(path.starts_with(dir.path().join(".moonpub")));
        assert!(
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("archive-plan-") && name.ends_with(".json"))
        );
        let seal = sealed["seal"].as_str().expect("seal string");
        assert_eq!(seal.len(), 64);
        let loaded = load_and_verify(&path).expect("verify");
        assert_eq!(loaded, sealed);
    }

    #[test]
    fn two_writes_in_the_same_second_get_distinct_paths() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (first, _) = write_plan(dir.path(), "archive-plan", payload()).expect("first");
        let (second, _) = write_plan(dir.path(), "archive-plan", payload()).expect("second");
        assert_ne!(first, second);
        load_and_verify(&first).expect("first still verifies");
        load_and_verify(&second).expect("second still verifies");
    }

    #[test]
    fn tampering_a_single_byte_fails_verification() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (path, _) = write_plan(dir.path(), "archive-plan", payload()).expect("write");
        let raw = fs::read_to_string(&path).expect("read");
        let tampered = raw.replacen("a.md", "b.md", 1);
        assert_ne!(raw, tampered);
        fs::write(&path, tampered).expect("write tampered");
        let err = load_and_verify(&path).expect_err("篡改必须验签失败");
        assert!(matches!(err, AppError::BuildFailed { .. }), "{err:?}");
    }

    #[test]
    fn missing_file_missing_seal_and_bad_json_are_rejected() {
        let dir = tempfile::tempdir().expect("tempdir");
        let missing = dir.path().join("nope.json");
        let err = load_and_verify(&missing).expect_err("缺文件必须报错");
        assert!(matches!(err, AppError::Io { .. }), "{err:?}");

        let no_seal = dir.path().join("no-seal.json");
        fs::write(&no_seal, r#"{"schema":"archive-plan/v1"}"#).expect("write");
        let err = load_and_verify(&no_seal).expect_err("缺 seal 必须报错");
        assert!(matches!(err, AppError::BuildFailed { .. }), "{err:?}");

        let bad_json = dir.path().join("bad.json");
        fs::write(&bad_json, "{not json").expect("write");
        let err = load_and_verify(&bad_json).expect_err("坏 JSON 必须报错");
        assert!(matches!(err, AppError::BuildFailed { .. }), "{err:?}");
    }
}
