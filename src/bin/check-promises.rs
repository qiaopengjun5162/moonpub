//! 承诺台账与反注水核对（借鉴 factseal 的 proof-check，按 moonpub 边界适配）。
//!
//! 输入三份本地声明：
//!   - `promises.tsv`：`id / level / status / promise / evidence`（证据 id 逗号分隔）
//!   - `evidence.tsv`：`id / kind / ref / statement`
//!   - `gates.toml`：`[[gate]] name`（gate 类证据的落点）
//!
//! 三方核对（承诺 ↔ 证据 ↔ 实际代码/测试/门禁）：
//!   1. 每条承诺引用的证据 id 必须存在、不能重复、不能被证据表里没人引用的孤儿条目；
//!   2. `test` 证据必须指向仓库里真实存在、带测试属性的 `fn`；
//!   3. `gate` 证据必须指向 `gates.toml` 里真实登记的门禁名；
//!   4. 状态 `PROVED` / `TESTED` 至少要有一条 `test` / `gate` 可运行证据，只含
//!      `heuristic` 一律拒绝（禁止把启发式标为已证明）。
//!
//! 诚实边界：不移植 Kani / Lean，`kind` 只接受 `test | gate | heuristic`，出现
//! `kani` / `lean` 按非法 kind 拒绝；这里的 `PROVED` 只表示「由仓库内可运行的确定性
//! 测试/门禁机械核对」，不宣称形式化验证。
//!
//! 退出码：0 = 三方一致（或自测全部拦住）；1 = 核对失败 / 自测有场景未被拦住；
//! 2 = 输入缺失、表头/列数坏了（fail-closed，不是放行）。

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const PROMISE_HEADER: [&str; 5] = ["id", "level", "status", "promise", "evidence"];
const EVIDENCE_HEADER: [&str; 4] = ["id", "kind", "ref", "statement"];
const LEVELS: [&str; 4] = ["kernel", "spec", "system", "rule"];

/// 输入缺失或格式变了：对应 exit 2，与「门禁红」严格区分。
#[derive(Debug)]
struct BadInput(String);

impl fmt::Display for BadInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for BadInput {}

#[derive(Clone, Debug)]
struct Promise {
    id: String,
    level: String,
    status: String,
    description: String,
    evidence: Vec<String>,
}

#[derive(Clone, Debug)]
struct Evidence {
    id: String,
    kind: String,
    ref_text: String,
    statement: String,
}

#[derive(Clone)]
struct World {
    promises: Vec<Promise>,
    evidence_rows: Vec<Evidence>,
    gates: BTreeSet<String>,
    /// 被 `test` 证据引用的源码/测试文件内容；读不到就不在表里，由 validate 报红。
    files: BTreeMap<String, String>,
}

fn parse_tsv(path: &Path, header: &[&str]) -> Result<Vec<Vec<String>>, BadInput> {
    let text = fs::read_to_string(path)
        .map_err(|e| BadInput(format!("找不到或读不了 {}: {e}", path.display())))?;
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let first = lines
        .next()
        .ok_or_else(|| BadInput(format!("{} 为空，缺少表头", path.display())))?;
    let cols: Vec<&str> = first.split('\t').map(str::trim).collect();
    if cols != header {
        return Err(BadInput(format!(
            "{} 表头应为 {header:?}，实际 {cols:?}",
            path.display()
        )));
    }
    let mut rows = Vec::new();
    for (i, line) in lines.enumerate() {
        if line.trim_start().starts_with('#') {
            continue;
        }
        let fields: Vec<String> = line.split('\t').map(|s| s.trim().to_string()).collect();
        if fields.len() != header.len() {
            return Err(BadInput(format!(
                "{} 第 {} 行列数为 {}，表头要求 {}",
                path.display(),
                i + 2,
                fields.len(),
                header.len()
            )));
        }
        rows.push(fields);
    }
    Ok(rows)
}

fn promise_from_row(row: Vec<String>) -> Promise {
    let mut it = row.into_iter();
    let id = it.next().unwrap_or_default();
    let level = it.next().unwrap_or_default();
    let status = it.next().unwrap_or_default();
    let description = it.next().unwrap_or_default();
    let evidence_text = it.next().unwrap_or_default();
    let evidence = evidence_text
        .split(',')
        .map(|x| x.trim().to_string())
        .filter(|x| !x.is_empty())
        .collect();
    Promise {
        id,
        level,
        status,
        description,
        evidence,
    }
}

fn evidence_from_row(row: Vec<String>) -> Evidence {
    let mut it = row.into_iter();
    Evidence {
        id: it.next().unwrap_or_default(),
        kind: it.next().unwrap_or_default(),
        ref_text: it.next().unwrap_or_default(),
        statement: it.next().unwrap_or_default(),
    }
}

fn read_gates(root: &Path) -> Result<BTreeSet<String>, BadInput> {
    let path = root.join("gates.toml");
    let text =
        fs::read_to_string(&path).map_err(|e| BadInput(format!("找不到 gates.toml: {e}")))?;
    let value: toml::Value = text
        .parse()
        .map_err(|e| BadInput(format!("gates.toml 解析失败: {e}")))?;
    let mut gates = BTreeSet::new();
    if let Some(arr) = value.get("gate").and_then(|v| v.as_array()) {
        for item in arr {
            if let Some(name) = item.get("name").and_then(|v| v.as_str()) {
                gates.insert(name.to_string());
            }
        }
    }
    Ok(gates)
}

fn collect_test_files(root: &Path, rows: &[Evidence]) -> BTreeMap<String, String> {
    let mut files = BTreeMap::new();
    for e in rows.iter().filter(|e| e.kind == "test") {
        let Some((path, _)) = e.ref_text.split_once("::") else {
            continue;
        };
        if files.contains_key(path) {
            continue;
        }
        if let Ok(text) = fs::read_to_string(root.join(path)) {
            files.insert(path.to_string(), text);
        }
    }
    files
}

fn load_world(root: &Path) -> Result<World, BadInput> {
    let promise_rows = parse_tsv(&root.join("promises.tsv"), &PROMISE_HEADER)?;
    let evidence_rows: Vec<Evidence> = parse_tsv(&root.join("evidence.tsv"), &EVIDENCE_HEADER)?
        .into_iter()
        .map(evidence_from_row)
        .collect();
    let gates = read_gates(root)?;
    let files = collect_test_files(root, &evidence_rows);
    Ok(World {
        promises: promise_rows.into_iter().map(promise_from_row).collect(),
        evidence_rows,
        gates,
        files,
    })
}

fn normalize_status(raw: &str) -> Option<&'static str> {
    match raw.trim() {
        "PROVED" | "已被证明" | "已证明" => Some("PROVED"),
        "TESTED" | "已被测试" | "已测试" => Some("TESTED"),
        "HEURISTIC" | "启发式" => Some("HEURISTIC"),
        _ => None,
    }
}

fn is_fn_named(line: &str, symbol: &str) -> bool {
    let t = line.trim_start();
    let t = t.strip_prefix("pub ").unwrap_or(t);
    let t = t.strip_prefix("async ").unwrap_or(t);
    t.starts_with(&format!("fn {symbol}(")) || t.starts_with(&format!("fn {symbol}<"))
}

fn has_test_symbol(text: &str, symbol: &str) -> bool {
    let lines: Vec<&str> = text.lines().collect();
    let Some(idx) = lines.iter().position(|line| is_fn_named(line, symbol)) else {
        return false;
    };
    let start = idx.saturating_sub(12);
    lines[start..idx].iter().any(|line| {
        let t = line.trim();
        t == "#[test]" || t.ends_with("::test]") || t.starts_with("#[test(")
    })
}

fn evidence_index(rows: &[Evidence]) -> BTreeMap<&str, &Evidence> {
    let mut by_id = BTreeMap::new();
    for e in rows {
        by_id.entry(e.id.as_str()).or_insert(e);
    }
    by_id
}

fn check_promise_ids(promises: &[Promise], errs: &mut Vec<String>) {
    let mut seen = BTreeSet::new();
    for p in promises {
        if p.id.trim().is_empty() {
            errs.push("承诺存在空 id".to_string());
        }
        if !seen.insert(p.id.as_str()) {
            errs.push(format!("promise id 重复: `{}`", p.id));
        }
    }
}

fn check_evidence_duplicates(rows: &[Evidence], errs: &mut Vec<String>) {
    let mut seen = BTreeSet::new();
    for e in rows {
        if !seen.insert(e.id.as_str()) {
            errs.push(format!("证据 `{}` 重复登记", e.id));
        }
    }
}

fn check_test_ref(w: &World, e: &Evidence, errs: &mut Vec<String>) {
    let Some((path, symbol)) = e.ref_text.split_once("::") else {
        errs.push(format!(
            "证据 `{}`: test 引用必须是 文件::测试函数，实际 `{}`",
            e.id, e.ref_text
        ));
        return;
    };
    if path.is_empty() || symbol.is_empty() || path.contains("..") || Path::new(path).is_absolute()
    {
        errs.push(format!(
            "证据 `{}`: 非法测试路径引用 `{}`",
            e.id, e.ref_text
        ));
        return;
    }
    let Some(text) = w.files.get(path) else {
        errs.push(format!(
            "证据 `{}`: 引用的源码/测试文件不存在 `{path}`",
            e.id
        ));
        return;
    };
    if !has_test_symbol(text, symbol) {
        errs.push(format!(
            "证据 `{}`: 未找到测试 `{symbol}`（在 `{path}` 中被删除或改名，或未带测试属性）",
            e.id
        ));
    }
}

fn check_evidence_ref(w: &World, e: &Evidence, errs: &mut Vec<String>) {
    if e.statement.trim().is_empty() {
        errs.push(format!(
            "证据 `{}`: statement 为空（没写清这条证据证明什么）",
            e.id
        ));
    }
    match e.kind.as_str() {
        "test" => check_test_ref(w, e, errs),
        "gate" => {
            if !w.gates.contains(&e.ref_text) {
                errs.push(format!(
                    "证据 `{}`: 引用的门禁 `{}` 不在 gates.toml",
                    e.id, e.ref_text
                ));
            }
        }
        "heuristic" => {
            if e.ref_text.trim().is_empty() {
                errs.push(format!("证据 `{}`: heuristic 证据缺少说明", e.id));
            }
        }
        other => errs.push(format!(
            "证据 `{}`: 非法 kind `{other}`（只接受 test|gate|heuristic；不接受 kani/lean 形式化证据）",
            e.id
        )),
    }
}

fn check_promise(
    by_id: &BTreeMap<&str, &Evidence>,
    p: &Promise,
    referenced: &mut BTreeSet<String>,
    errs: &mut Vec<String>,
) {
    if !LEVELS.contains(&p.level.as_str()) {
        errs.push(format!("承诺 `{}`: 非法 level `{}`", p.id, p.level));
    }
    let status = normalize_status(&p.status);
    if status.is_none() {
        errs.push(format!(
            "承诺 `{}`: 非法 status `{}`（只接受 PROVED/TESTED/HEURISTIC 及对应中文）",
            p.id, p.status
        ));
    }
    if p.description.trim().is_empty() {
        errs.push(format!("承诺 `{}`: 承诺描述为空", p.id));
    }
    if p.evidence.is_empty() {
        errs.push(format!("承诺 `{}`: 没有任何证据", p.id));
    }
    let mut has_runnable = false;
    for id in &p.evidence {
        let Some(ev) = by_id.get(id.as_str()) else {
            errs.push(format!("承诺 `{}`: 引用了不存在的证据 id `{id}`", p.id));
            continue;
        };
        referenced.insert(id.clone());
        if matches!(ev.kind.as_str(), "test" | "gate") {
            has_runnable = true;
        }
    }
    if let Some(status) = status
        && matches!(status, "PROVED" | "TESTED")
        && !has_runnable
    {
        errs.push(format!(
            "承诺 `{}`: 标 {status} 但证据只含启发式（没有任何 test/gate 可运行证据，不匹配）",
            p.id
        ));
    }
}

fn validate(w: &World) -> Vec<String> {
    let mut errs = Vec::new();
    check_promise_ids(&w.promises, &mut errs);
    check_evidence_duplicates(&w.evidence_rows, &mut errs);
    let by_id = evidence_index(&w.evidence_rows);
    let mut referenced = BTreeSet::new();
    for p in &w.promises {
        check_promise(&by_id, p, &mut referenced, &mut errs);
    }
    for e in &w.evidence_rows {
        check_evidence_ref(w, e, &mut errs);
        if !referenced.contains(e.id.as_str()) {
            errs.push(format!("证据 `{}`: 孤儿证据（没有任何承诺引用）", e.id));
        }
    }
    errs
}

type Mutation = (&'static str, fn(&mut World), &'static str);

fn m_proved_with_heuristic_only(w: &mut World) {
    let id = "E_SELFTEST_HEURISTIC".to_string();
    w.evidence_rows.push(Evidence {
        id: id.clone(),
        kind: "heuristic".to_string(),
        ref_text: "合成启发式证据".to_string(),
        statement: "自测用".to_string(),
    });
    if let Some(p) = w.promises.first_mut() {
        p.status = "PROVED".to_string();
        p.evidence = vec![id];
    }
}

fn m_tested_with_heuristic_only(w: &mut World) {
    m_proved_with_heuristic_only(w);
    if let Some(p) = w.promises.first_mut() {
        p.status = "TESTED".to_string();
    }
}

fn m_missing_evidence_id(w: &mut World) {
    if let Some(p) = w.promises.first_mut() {
        p.evidence.push("E_DOES_NOT_EXIST".to_string());
    }
}

fn m_orphan_evidence(w: &mut World) {
    w.evidence_rows.push(Evidence {
        id: "E_SELFTEST_ORPHAN".to_string(),
        kind: "heuristic".to_string(),
        ref_text: "无人引用".to_string(),
        statement: "自测用".to_string(),
    });
}

fn first_test_ref(w: &World) -> Option<String> {
    w.evidence_rows
        .iter()
        .find(|e| e.kind == "test")
        .map(|e| e.ref_text.clone())
}

fn m_rename_test_symbol(w: &mut World) {
    let Some(ref_text) = first_test_ref(w) else {
        return;
    };
    let Some((path, sym)) = ref_text.split_once("::") else {
        return;
    };
    let (path, sym) = (path.to_string(), sym.to_string());
    if let Some(text) = w.files.get_mut(&path) {
        *text = text.replace(&format!("fn {sym}("), &format!("fn {sym}_renamed("));
    }
}

fn m_delete_test_file(w: &mut World) {
    let Some(ref_text) = first_test_ref(w) else {
        return;
    };
    if let Some((path, _)) = ref_text.split_once("::") {
        w.files.remove(path);
    }
}

fn m_drop_gate(w: &mut World) {
    let gate = w
        .evidence_rows
        .iter()
        .find(|e| e.kind == "gate")
        .map(|e| e.ref_text.clone());
    if let Some(g) = gate {
        w.gates.remove(&g);
    }
}

fn m_duplicate_promise(w: &mut World) {
    if let Some(first) = w.promises.first().cloned() {
        w.promises.push(first);
    }
}

fn m_empty_description(w: &mut World) {
    if let Some(p) = w.promises.first_mut() {
        p.description.clear();
    }
}

fn m_invalid_status(w: &mut World) {
    if let Some(p) = w.promises.first_mut() {
        p.status = "FORMALLY_PROVED".to_string();
    }
}

fn m_formal_kind(w: &mut World) {
    if let Some(e) = w.evidence_rows.iter_mut().find(|e| e.kind == "test") {
        e.kind = "kani".to_string();
    }
}

fn m_empty_statement(w: &mut World) {
    if let Some(e) = w.evidence_rows.first_mut() {
        e.statement.clear();
    }
}

fn selftest_mutations() -> [Mutation; 12] {
    [
        (
            "PROVED 只给启发式证据必须拒",
            m_proved_with_heuristic_only,
            "只含启发式",
        ),
        (
            "TESTED 只给启发式证据必须拒",
            m_tested_with_heuristic_only,
            "只含启发式",
        ),
        (
            "引用不存在的证据 id 必须拒",
            m_missing_evidence_id,
            "不存在的证据 id",
        ),
        (
            "孤儿证据（无承诺引用）必须拒",
            m_orphan_evidence,
            "孤儿证据",
        ),
        ("测试函数被改名必须拒", m_rename_test_symbol, "未找到测试"),
        (
            "测试文件被删除必须拒",
            m_delete_test_file,
            "源码/测试文件不存在",
        ),
        (
            "门禁证据在 gates.toml 中不存在必须拒",
            m_drop_gate,
            "不在 gates.toml",
        ),
        ("重复承诺 id 必须拒", m_duplicate_promise, "promise id 重复"),
        ("承诺描述为空必须拒", m_empty_description, "承诺描述为空"),
        ("非法状态必须拒", m_invalid_status, "非法 status"),
        ("kani/lean 形式化证据类型必须拒", m_formal_kind, "非法 kind"),
        (
            "证据 statement 为空必须拒",
            m_empty_statement,
            "statement 为空",
        ),
    ]
}

fn run_selftest(root: &Path) -> Result<usize, BadInput> {
    let world = load_world(root)?;
    let mut bad = 0;
    for (name, mutate, needle) in selftest_mutations() {
        let mut m = world.clone();
        mutate(&mut m);
        let errs = validate(&m);
        if errs.iter().any(|e| e.contains(needle)) {
            println!("[selftest] PASS  {name}");
        } else {
            bad += 1;
            println!("[selftest] FAIL  {name}（期望命中 `{needle}`，实际 {errs:?}）");
        }
    }
    Ok(bad)
}

fn parse_args(args: &[String]) -> Result<(PathBuf, bool), BadInput> {
    let mut root: Option<PathBuf> = None;
    let mut selftest = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--selftest" => selftest = true,
            "--root" => {
                let Some(v) = args.get(i + 1) else {
                    return Err(BadInput("--root 缺少目录参数".into()));
                };
                root = Some(PathBuf::from(v));
                i += 1;
            }
            other => {
                return Err(BadInput(format!(
                    "未知参数: {other}（用法: check-promises [--selftest] [--root DIR]）"
                )));
            }
        }
        i += 1;
    }
    let root =
        root.unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    Ok((root, selftest))
}

fn dispatch(root: &Path, selftest: bool) -> ExitCode {
    if selftest {
        return match run_selftest(root) {
            Ok(0) => {
                println!(
                    "[selftest] OK: {} 个变异场景全部被拦住",
                    selftest_mutations().len()
                );
                ExitCode::SUCCESS
            }
            Ok(bad) => {
                println!("[selftest] FAIL: {bad} 个变异场景未被拦住");
                ExitCode::FAILURE
            }
            Err(e) => {
                eprintln!("[check-promises] FAIL-CLOSED: {e}");
                ExitCode::from(2)
            }
        };
    }
    let world = match load_world(root) {
        Ok(w) => w,
        Err(e) => {
            eprintln!("[check-promises] FAIL-CLOSED: {e}");
            return ExitCode::from(2);
        }
    };
    let errs = validate(&world);
    if !errs.is_empty() {
        println!(
            "[check-promises] FAIL: 承诺台账核对失败（{} 项）：",
            errs.len()
        );
        for e in &errs {
            println!("  - {e}");
        }
        return ExitCode::FAILURE;
    }
    println!(
        "[check-promises] OK: {} 条承诺 / {} 条证据 —— 承诺↔证据↔源码/门禁 三方一致",
        world.promises.len(),
        world.evidence_rows.len()
    );
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match parse_args(&args) {
        Ok((root, selftest)) => dispatch(&root, selftest),
        Err(e) => {
            eprintln!("[check-promises] FAIL-CLOSED: {e}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world_with_one_test() -> World {
        let mut files = BTreeMap::new();
        files.insert(
            "tests/a.rs".to_string(),
            "#[test]\nfn covers_it() {\n    assert!(true);\n}\n".to_string(),
        );
        let mut gates = BTreeSet::new();
        gates.insert("test".to_string());
        World {
            promises: vec![Promise {
                id: "P1".to_string(),
                level: "system".to_string(),
                status: "PROVED".to_string(),
                description: "示例承诺".to_string(),
                evidence: vec!["E1".to_string()],
            }],
            evidence_rows: vec![Evidence {
                id: "E1".to_string(),
                kind: "test".to_string(),
                ref_text: "tests/a.rs::covers_it".to_string(),
                statement: "示例证据".to_string(),
            }],
            gates,
            files,
        }
    }

    #[test]
    fn status_aliases_normalize_and_unknown_is_rejected() {
        assert_eq!(normalize_status("PROVED"), Some("PROVED"));
        assert_eq!(normalize_status("已被证明"), Some("PROVED"));
        assert_eq!(normalize_status("启发式"), Some("HEURISTIC"));
        assert_eq!(normalize_status("FORMALLY_PROVED"), None);
    }

    #[test]
    fn healthy_world_passes_and_renamed_test_is_red() {
        let w = world_with_one_test();
        assert!(validate(&w).is_empty(), "{:?}", validate(&w));
        let mut broken = w.clone();
        broken.files.insert(
            "tests/a.rs".to_string(),
            "#[test]\nfn covers_it_renamed() {}\n".to_string(),
        );
        let errs = validate(&broken);
        assert!(
            errs.iter().any(|e| e.contains("未找到测试")),
            "改掉测试函数名必须红：{errs:?}"
        );
    }

    #[test]
    fn proved_claim_requires_runnable_evidence() {
        let mut w = world_with_one_test();
        w.promises[0].status = "PROVED".to_string();
        w.evidence_rows[0].kind = "heuristic".to_string();
        let errs = validate(&w);
        assert!(
            errs.iter().any(|e| e.contains("只含启发式")),
            "只有启发式证据的 PROVED 必须红：{errs:?}"
        );
    }

    #[test]
    fn has_test_symbol_requires_test_attribute_near_fn() {
        assert!(has_test_symbol("#[test]\nfn covers() {}", "covers"));
        assert!(has_test_symbol(
            "#[tokio::test]\nasync fn covers() {}",
            "covers"
        ));
        assert!(!has_test_symbol("fn covers() {}", "covers"));
        assert!(!has_test_symbol("#[test]\nfn covers_more() {}", "covers"));
    }

    #[test]
    fn repository_ledger_and_selftest_are_green() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let w = load_world(&root).expect("load real promises/evidence");
        assert!(
            !w.promises.is_empty() && !w.evidence_rows.is_empty(),
            "真实台账不能为空"
        );
        let errs = validate(&w);
        assert!(errs.is_empty(), "真实承诺台账核对失败：{errs:?}");
        assert_eq!(run_selftest(&root).expect("selftest runs"), 0);
    }
}
