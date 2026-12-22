//! Gate negative-coverage reconciliation — Rust rewrite of scripts/check-gates.sh.
//!
//! `gates.toml` must stay in one-to-one correspondence with the Justfile's
//! `check:` deps, every gate must declare how it can be proven red, `fast`
//! must be a strict subset of `check` carrying test+invariants, and each gate's
//! `tier` must agree with chain membership. The parsed table's semantic digest is
//! frozen in `gates.lock`: editing a gate without reviewing and re-freezing
//! (`--freeze`) turns the auditor red (absorbed from factseal's gate lock). This
//! binary is the *auditor* of the check chain, so it is deliberately NOT a member
//! of it (else infinite regress).
//!
//! Exit codes mirror the original shell/Python checker:
//!   0 = consistent; 1 = a gate problem; 2 = missing/malformed input.
//! The shell shim (`scripts/check-gates.sh`) execs this binary so CI keeps its
//! path while all judgement lives in Rust.

use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

const KNOWN_KEYS: &[&str] = &["coverage", "name", "script", "tier", "why"];
const COVERAGES: &[&str] = &["manual", "runner", "selftest", "tool"];
const TIERS: &[&str] = &["fast", "full"];
const MUST_FAST: &[&str] = &["test", "invariants"];
const LOCK_FILE: &str = "gates.lock";

/// (check deps, fast deps, all recipe names, whole Justfile text)
type Deps = (Vec<String>, Vec<String>, BTreeSet<String>, String);

/// A selftest scenario: how to break a synthetic repo, and whether that must turn
/// the checker red.
type Mutate = Box<dyn Fn(&Path)>;

/// A selftest scenario: (label, how to break the synthetic repo, must the checker
/// go red?). Grouped by what the scenario claims, so `scenario_cases` is the only
/// place that knows the whole matrix.
type Case = (&'static str, Mutate, bool);

#[derive(Debug, Clone)]
struct Gate {
    name: Option<String>,
    coverage: Option<String>,
    script: Option<String>,
    why: Option<String>,
    tier: Option<String>,
}

/// Missing or malformed input: "we cannot understand it", distinct from a red gate.
#[derive(Debug)]
struct BadInput(String);

fn read_text(path: &Path) -> Result<String, BadInput> {
    let bytes = fs::read(path).map_err(|_| BadInput(format!("找不到 {}", path.display())))?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn load_gates(root: &Path) -> Result<Vec<Gate>, BadInput> {
    let path = root.join("gates.toml");
    let text = read_text(&path)?;
    let value: toml::Value = text
        .parse()
        .map_err(|e| BadInput(format!("gates.toml 解析失败：{e}")))?;
    let items = value
        .get("gate")
        .and_then(|v| v.as_array())
        .filter(|a| !a.is_empty())
        .ok_or_else(|| BadInput("gates.toml 里没有 [[gate]] 条目".to_owned()))?;

    let mut gates = Vec::new();
    for item in items {
        let table = item
            .as_table()
            .ok_or_else(|| BadInput("gate 条目不是 table".to_owned()))?;
        let unknown: Vec<&str> = table
            .keys()
            .map(String::as_str)
            .filter(|k| !KNOWN_KEYS.contains(k))
            .collect();
        if !unknown.is_empty() {
            let name = table.get("name").and_then(|v| v.as_str()).unwrap_or("?");
            return Err(BadInput(format!("gate {name} 有未知字段 {unknown:?}")));
        }
        let get = |key: &str| table.get(key).and_then(|v| v.as_str()).map(str::to_owned);
        gates.push(Gate {
            name: get("name"),
            coverage: get("coverage"),
            script: get("script"),
            why: get("why"),
            tier: get("tier"),
        });
    }
    Ok(gates)
}

/// Parse a Justfile recipe header: `name: dep dep ...`.
/// Returns (name, deps tail); ignores comments, indented commands, non-recipe lines.
fn parse_recipe_line(line: &str) -> Option<(&str, &str)> {
    let bytes = line.as_bytes();
    if bytes.first().is_none_or(|b| !b.is_ascii_lowercase()) {
        return None;
    }
    let mut i = 1;
    while i < bytes.len()
        && (bytes[i].is_ascii_lowercase()
            || bytes[i].is_ascii_digit()
            || bytes[i] == b'_'
            || bytes[i] == b'-')
    {
        i += 1;
    }
    if bytes.get(i) != Some(&b':') {
        return None;
    }
    // Python's regex requires whitespace after ':' when a tail is present.
    if i + 1 < bytes.len() && !bytes[i + 1].is_ascii_whitespace() {
        return None;
    }
    Some((&line[..i], line[i + 1..].trim()))
}

fn check_deps(root: &Path) -> Result<Deps, BadInput> {
    let path = root.join("Justfile");
    let text = read_text(&path)?;
    let mut recipes = BTreeSet::new();
    let mut deps: Vec<String> = Vec::new();
    let mut fast: Vec<String> = Vec::new();
    for line in text.lines() {
        let Some((name, tail)) = parse_recipe_line(line) else {
            continue;
        };
        recipes.insert(name.to_owned());
        let tokens: Vec<String> = tail.split_whitespace().map(str::to_owned).collect();
        if name == "check" {
            deps = tokens;
        } else if name == "fast" {
            fast = tokens;
        }
    }
    if deps.is_empty() {
        return Err(BadInput(
            "Justfile 的 `check:` 没有依赖，无从对账".to_owned(),
        ));
    }
    if fast.is_empty() {
        return Err(BadInput(
            "Justfile 的 `fast:` 没有依赖，快速档无从对账".to_owned(),
        ));
    }
    Ok((deps, fast, recipes, text))
}

/// Flag tokens a piece of text claims: runs that start with `-` right after a word
/// boundary (string start, whitespace, or a backtick) and continue with `-`, ASCII
/// alphanumerics, `_` or `.`.
///
/// Two shapes are deliberately left out. A bare `--` is the end-of-options
/// separator and has no name to verify. And a dash glued to whatever precedes it
/// (`ret=-1`, `check-gates.sh`) is a value or a hyphenated word, not a claim about
/// a command line — counting those would turn the rule red over sentences that
/// never mention a flag.
fn claimed_flags(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let at_boundary = i == 0 || chars[i - 1].is_whitespace() || chars[i - 1] == '`';
        if !(chars[i] == '-' && at_boundary) {
            i += 1;
            continue;
        }
        let mut j = i;
        let mut run = String::new();
        while j < chars.len()
            && (chars[j] == '-'
                || chars[j].is_ascii_alphanumeric()
                || chars[j] == '_'
                || chars[j] == '.')
        {
            run.push(chars[j]);
            j += 1;
        }
        // At least one character after the dashes, or it is a separator.
        if run.chars().any(|c| c != '-') && !out.contains(&run) {
            out.push(run);
        }
        i = j;
    }
    out
}

/// The command lines of one recipe: every indented line below its header, up to the
/// next header or the first non-indented, non-blank line.
///
/// Blank lines are kept inside (just allows them); comment lines are dropped, so a
/// comment cannot vouch for what the recipe runs. `None` means the recipe does not
/// exist at all — a different problem, already reported by the name/recipe rule.
fn recipe_body(justfile: &str, name: &str) -> Option<String> {
    let mut body = String::new();
    let mut found = false;
    let mut inside = false;
    for line in justfile.lines() {
        if let Some((head, _)) = parse_recipe_line(line) {
            inside = head == name;
            found |= inside;
            continue;
        }
        if !inside {
            continue;
        }
        let indented = line.chars().next().is_none_or(|c| c.is_whitespace());
        if indented {
            let cmd = line.trim();
            if !cmd.is_empty() && !cmd.starts_with('#') {
                body.push_str(cmd);
                body.push('\n');
            }
        } else if !line.trim().is_empty() {
            inside = false;
        }
    }
    found.then_some(body)
}

/// Does some line both invoke `script` and carry a `selftest` token?
///
/// Comments are skipped on purpose: a Justfile comment saying 「`--selftest` 证明门禁
/// 本身会红」 next to the real invocation would otherwise make an unwired gate look
/// wired. Tokenised match (not `contains("selftest")`) so that a script literally
/// named `check-selftest.sh` cannot satisfy the rule by its own path. Blank lines
/// need no filter: an empty line can never contain the script name.
fn mentions_selftest(text: &str, script: &str) -> bool {
    let base = Path::new(script)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(script);
    text.lines()
        .map(str::trim)
        .filter(|line| !line.starts_with('#'))
        .any(|line| {
            line.contains(base)
                && line
                    .split(|c: char| !c.is_alphanumeric())
                    .any(|token| token == "selftest")
        })
}

/// Concatenated CI workflow text, or None when the repo has no workflows to check.
fn workflow_text(root: &Path) -> Option<String> {
    let entries = fs::read_dir(root.join(".github/workflows")).ok()?;
    let mut buf = String::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let yaml = path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.ends_with(".yml") || n.ends_with(".yaml"));
        if yaml && let Ok(text) = fs::read_to_string(&path) {
            buf.push_str(&text);
            buf.push('\n');
        }
    }
    (!buf.is_empty()).then_some(buf)
}

/// A `coverage = "selftest"` registration is only a claim until something runs it.
/// 2026-12-16: three gates (clean / invariants / ci-actions) declared a selftest,
/// the scripts supported it, and no runner ever invoked it — deleting `check()`'s
/// body would still have left `just check` and CI green. So require a real call
/// site in the Justfile and, when CI exists, in the workflow files as well.
fn wiring_problems(root: &Path, name: &str, script: &str, justfile: &str) -> Vec<String> {
    let mut out = Vec::new();
    if !mentions_selftest(justfile, script) {
        out.push(format!(
            "gate `{name}` 声明 coverage=selftest，但 Justfile 里没有任何非注释行同时调用 \
             {script} 与 selftest：登记等于没跑"
        ));
    }
    if let Some(ci) = workflow_text(root)
        && !mentions_selftest(&ci, script)
    {
        out.push(format!(
            "gate `{name}` 的 {script} selftest 调用只存在于本地链，.github/workflows 里没有——\
             CI 不会跑到它（本地绿、CI 不红正是这道门禁要防的形状）"
        ));
    }
    out
}

/// `coverage = "tool"` says “the tool itself turns red on bad input”. For a
/// formatter that claim is exactly one flag wide, and the flag lives in the recipe.
/// 2026-12-18: `gates.toml` registered `fmt` / `taplo-fmt` with a `why` reading
/// `cargo fmt --all -- --check` / `taplo fmt --check`, while both recipes ran the
/// *writing* variant — measured on taplo 0.10.0: write mode returns 0 and silently
/// edits the tree, `--check` on the same drift returns 1. So the check chain carried
/// two format gates that could not fail, and the table described behaviour nobody
/// was running. Hence: every flag the `why` claims must appear in that recipe's body.
fn flag_claim_problems(name: &str, why: &str, body: &str) -> Vec<String> {
    let claimed = claimed_flags(why);
    if claimed.is_empty() {
        return Vec::new();
    }
    if body.trim().is_empty() {
        return vec![format!(
            "gate `{name}` 标 coverage=tool 且 why 声称 {claimed:?}，但 recipe 体是空的：没有命令行，flag 无从核对"
        )];
    }
    let carried = claimed_flags(body);
    claimed
        .into_iter()
        .filter(|f| !carried.contains(f))
        .map(|f| {
            format!(
                "gate `{name}` 的 why 声称 flag `{f}`，但 Justfile 里该 recipe 的命令行没有它：登记的是只读检查，\
                 实跑可能是改完文件退 0 的写模式"
            )
        })
        .collect()
}

/// What a single gate's declaration is allowed to look like: `selftest` needs a
/// script that exists and supports the flag, no other coverage may carry a `script`
/// field, and a `tool` gate must actually run the flags its `why` claims.
fn coverage_shape_problems(
    root: &Path,
    name: &str,
    cov: &str,
    script: Option<&str>,
    why: &str,
    justfile: &str,
) -> Vec<String> {
    let mut out = Vec::new();
    match (cov, script) {
        ("selftest", None) => {
            out.push(format!(
                "gate `{name}` coverage=selftest 但没写 script 字段"
            ));
        }
        ("selftest", Some(script)) => {
            let sp = root.join(script);
            if !sp.is_file() {
                out.push(format!("gate `{name}` 的 script 不存在: {script}"));
            } else if !read_text(&sp).unwrap_or_default().contains("--selftest") {
                out.push(format!(
                    "gate `{name}` 声明 selftest 覆盖，但 {script} 里找不到 --selftest 标志"
                ));
            } else {
                out.extend(wiring_problems(root, name, script, justfile));
            }
        }
        (_, Some(_)) => out.push(format!(
            "gate `{name}` coverage={cov} 不该带 script 字段（只有 selftest 需要）"
        )),
        _ => {}
    }
    // The flag claim only binds `tool` gates: for selftest / runner / manual the
    // negative proof lives in the script or the assertions, and a `why` there is
    // free to mention flags that belong to the script rather than to the recipe.
    if cov == "tool"
        && let Some(body) = recipe_body(justfile, name)
    {
        out.extend(flag_claim_problems(name, why, &body));
    }
    out
}

/// SHA-256 over the parsed, semantic view of `gates.toml`: every gate's fields are
/// canonicalised to one tab-separated line, sorted (entry order, comments and
/// whitespace do not matter), and hashed. Freezing this digest in `gates.lock` makes
/// "edit the table to weaken a gate" a reviewed act: otherwise the table and the
/// check chain could stay in sync while the meaning quietly drifted.
fn gates_fingerprint(gates: &[Gate]) -> String {
    let mut lines: BTreeSet<String> = BTreeSet::new();
    for gate in gates {
        lines.insert(format!(
            "{}\t{}\t{}\t{}\t{}",
            gate.name.as_deref().unwrap_or(""),
            gate.coverage.as_deref().unwrap_or(""),
            gate.script.as_deref().unwrap_or(""),
            gate.tier.as_deref().unwrap_or(""),
            gate.why.as_deref().unwrap_or(""),
        ));
    }
    let joined = lines.into_iter().collect::<Vec<_>>().join("\n");
    format!("{:x}", Sha256::digest(joined.as_bytes()))
}

/// Verify the frozen digest. Fail-closed: missing, malformed and mismatched locks
/// are all red problems with their own reason, never a silently skipped check.
fn lock_problems(root: &Path, gates: &[Gate]) -> Vec<String> {
    let actual = gates_fingerprint(gates);
    let path = root.join(LOCK_FILE);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return vec![
                "缺少 gates.lock：门禁登记表语义未冻结（审查 gates.toml 后运行 ./scripts/check-gates.sh --freeze 生成）"
                    .to_owned(),
            ];
        }
        Err(e) => return vec![format!("gates.lock 读不出来：{e}")],
    };
    let value: serde_json::Value = match serde_json::from_str(&text) {
        Ok(v) => v,
        Err(e) => return vec![format!("gates.lock 不是合法 JSON：{e}")],
    };
    if value.get("schema").and_then(|v| v.as_u64()) != Some(1) {
        return vec![format!(
            "gates.lock 的 schema 必须是 1，实际 {:?}（重新运行 ./scripts/check-gates.sh --freeze）",
            value.get("schema")
        )];
    }
    let frozen = value.get("sha256").and_then(|v| v.as_str()).unwrap_or("");
    if frozen.len() != 64 || !frozen.bytes().all(|b| b.is_ascii_hexdigit()) {
        return vec![format!(
            "gates.lock 的 sha256 缺失或不是 64 位十六进制：{frozen:?}"
        )];
    }
    if !frozen.eq_ignore_ascii_case(&actual) {
        return vec![format!(
            "gates.toml 语义指纹与 gates.lock 不符（锁 {frozen}，实算 {actual}）：门禁登记是防线，改动须审查后运行 ./scripts/check-gates.sh --freeze 重新冻结"
        )];
    }
    Vec::new()
}

/// Write `gates.lock` from the current parsed table. Explicit, reviewed act: the
/// auditor only accepts the table after this has run.
fn freeze(root: &Path) -> Result<(usize, String), BadInput> {
    let gates = load_gates(root)?;
    let sha = gates_fingerprint(&gates);
    let body = format!("{{\n  \"schema\": 1,\n  \"sha256\": \"{sha}\"\n}}\n");
    let path = root.join(LOCK_FILE);
    fs::write(&path, body).map_err(|e| BadInput(format!("写不了 {}：{e}", path.display())))?;
    Ok((gates.len(), sha))
}

fn check(root: &Path) -> Result<Vec<String>, BadInput> {
    let mut problems = Vec::new();
    let gates = load_gates(root)?;
    let (deps, fast_deps, recipes, justfile) = check_deps(root)?;

    // Names must be non-empty strings and unique.
    let mut seen = BTreeSet::new();
    let mut names: Vec<&str> = Vec::new();
    for gate in &gates {
        match gate.name.as_deref() {
            Some(n) if !n.is_empty() => {
                if !seen.insert(n) {
                    problems.push(format!("gate 名字重复: {n}"));
                }
                names.push(n);
            }
            other => problems.push(format!("gate 缺少合法 name: {other:?}")),
        }
    }

    let dep_set: BTreeSet<&str> = deps.iter().map(String::as_str).collect();
    let gate_set: BTreeSet<&str> = names.iter().copied().collect();
    for d in dep_set.difference(&gate_set) {
        problems.push(format!(
            "`just check` 依赖 `{d}` 没有在 gates.toml 登记覆盖方式"
        ));
    }
    for g in gate_set.difference(&dep_set) {
        problems.push(format!(
            "gates.toml 登记了 `{g}`，但它不在 `just check` 依赖里"
        ));
    }

    // fast vs check.
    let fast_set: BTreeSet<&str> = fast_deps.iter().map(String::as_str).collect();
    for d in fast_set.difference(&dep_set) {
        problems.push(format!(
            "`just fast` 依赖 `{d}`，但它不在 `just check` 依赖里"
        ));
    }
    for must in MUST_FAST {
        if !fast_set.contains(must) {
            problems.push(format!(
                "`just fast` 缺少必需门禁 `{must}`（快速档不许退化成只查格式）"
            ));
        }
    }
    for gate in &gates {
        let Some(name) = gate.name.as_deref().filter(|n| !n.is_empty()) else {
            continue;
        };
        let tier = gate.tier.as_deref().unwrap_or("fast");
        if !TIERS.contains(&tier) {
            problems.push(format!("gate `{name}` tier={tier:?} 非法，须是 {TIERS:?}"));
            continue;
        }
        let in_fast = fast_set.contains(name);
        if tier == "fast" && !in_fast {
            problems.push(format!(
                "gate `{name}` 标 tier=fast，但不在 `just fast` 依赖里"
            ));
        }
        if tier == "full" && in_fast {
            problems.push(format!(
                "gate `{name}` 标 tier=full（全量专属），却出现在 `just fast` 依赖里"
            ));
        }
    }
    if fast_set == dep_set {
        problems.push(
            "`just fast` 与 `just check` 依赖完全相同，全量档失去意义；至少一道门禁应标 tier=full"
                .to_owned(),
        );
    }

    // Per-gate coverage declarations.
    for gate in &gates {
        let name = gate.name.as_deref().unwrap_or("?");
        let cov = gate.coverage.as_deref().unwrap_or("");
        let why = gate.why.as_deref().unwrap_or("");
        if !COVERAGES.contains(&cov) {
            problems.push(format!(
                "gate `{name}` coverage={cov:?} 非法，须是 {COVERAGES:?}"
            ));
        }
        if why.trim().chars().count() < 8 {
            problems.push(format!("gate `{name}` 的 why 太短或缺失，必须写清覆盖依据"));
        }
        if dep_set.contains(name) && !recipes.contains(name) {
            problems.push(format!(
                "gate `{name}` 在 check 依赖里却不是 Justfile recipe"
            ));
        }
        problems.extend(coverage_shape_problems(
            root,
            name,
            cov,
            gate.script.as_deref(),
            why,
            &justfile,
        ));
    }
    problems.extend(lock_problems(root, &gates));
    Ok(problems)
}

// ---------------------------------------------------------------------------
// Selftest: synthetic repos, each with one deliberate mutation. Mirrors the 14
// scenarios of the original checker so regression coverage is preserved.
// ---------------------------------------------------------------------------

// Bodies carry the real flags on purpose: a `coverage = "tool"` gate may only claim
// a flag its recipe actually passes, so the baseline has to be a consistent repo.
const JUSTFILE: &str = "fmt:\n    cargo fmt --all -- --check\nclippy:\n    cargo clippy -D warnings\ntest:\n    cargo nextest\ndeny:\n    cargo deny check\ninvariants:\n    ./scripts/check-invariants.sh --selftest\n    ./scripts/check-invariants.sh\nfast: fmt clippy test invariants\ncheck: fmt clippy test deny invariants\n";
const WORKFLOW: &str = "jobs:\n  test:\n    steps:\n      - name: Invariant guards aligned\n\
        run: |\n          ./scripts/check-invariants.sh --selftest\n          ./scripts/check-invariants.sh\n";
const SCRIPT: &str = "#!/usr/bin/env bash\n# supports --selftest\necho ok\n";

fn gates_toml() -> String {
    [
        "[[gate]]\nname = \"fmt\"\ncoverage = \"tool\"\nwhy = \"cargo fmt --check 天然对坏输入红\"",
        "[[gate]]\nname = \"clippy\"\ncoverage = \"tool\"\nwhy = \"-D warnings 对任意警告红\"",
        "[[gate]]\nname = \"test\"\ncoverage = \"runner\"\nwhy = \"nextest 断言失败即红\"",
        "[[gate]]\nname = \"deny\"\ncoverage = \"tool\"\ntier = \"full\"\nwhy = \"cargo deny check 依赖违规即失败，改 src 不改变结论故只进全量\"",
        "[[gate]]\nname = \"invariants\"\ncoverage = \"selftest\"\nscript = \"scripts/check-invariants.sh\"\nwhy = \"check-invariants --selftest 合成破坏全拒\"",
    ]
    .join("\n\n")
        + "\n"
}

fn replace_in(root: &Path, rel: &str, from: &str, to: &str) {
    let path = root.join(rel);
    let text = fs::read_to_string(&path).expect("synthetic file must exist");
    fs::write(&path, text.replace(from, to)).expect("write synthetic file");
}

fn make_repo(root: &Path, mutate: &dyn Fn(&Path)) {
    fs::create_dir_all(root).expect("create synthetic repo");
    fs::create_dir_all(root.join("scripts")).expect("create scripts dir");
    fs::write(root.join("Justfile"), JUSTFILE).expect("write synthetic Justfile");
    fs::write(root.join("gates.toml"), gates_toml()).expect("write synthetic gates.toml");
    fs::write(root.join("scripts/check-invariants.sh"), SCRIPT).expect("write synthetic script");
    fs::create_dir_all(root.join(".github/workflows")).expect("create synthetic workflows");
    fs::write(root.join(".github/workflows/build.yml"), WORKFLOW)
        .expect("write synthetic workflow");
    freeze(root).expect("freeze synthetic gates.lock");
    mutate(root);
}

/// Scenarios for the wiring rule: a registered selftest must have a real call site
/// in the Justfile *and* in CI. The green side is the baseline case, which is only
/// green because the fixtures carry the invocation.
fn wired_cases() -> Vec<Case> {
    vec![
        (
            "Justfile 删掉 selftest 调用行",
            Box::new(|r| {
                replace_in(
                    r,
                    "Justfile",
                    "invariants:\n    ./scripts/check-invariants.sh --selftest\n",
                    "invariants:\n",
                )
            }),
            true,
        ),
        (
            "CI workflow 删掉 selftest 调用行",
            Box::new(|r| {
                replace_in(
                    r,
                    ".github/workflows/build.yml",
                    "          ./scripts/check-invariants.sh --selftest\n",
                    "",
                )
            }),
            true,
        ),
    ]
}

/// Scenario group: the shape of the registry itself (missing entry, ghost entry,
/// bogus coverage, selftest without a flag, why too short).
fn registry_cases() -> Vec<Case> {
    let noop: Mutate = Box::new(|_| {});
    vec![
        ("基线应绿", noop, false),
        (
            "check 依赖少登记一道",
            Box::new(|r| {
                replace_in(
                    r,
                    "gates.toml",
                    "[[gate]]\nname = \"clippy\"\ncoverage = \"tool\"\nwhy = \"-D warnings 对任意警告红\"\n\n",
                    "",
                )
            }),
            true,
        ),
        (
            "登记了不在 check 里的门禁",
            Box::new(|r| {
                let p = r.join("gates.toml");
                let mut s = fs::read_to_string(&p).unwrap();
                s.push_str("\n[[gate]]\nname = \"ghost\"\ncoverage = \"tool\"\nwhy = \"这个门禁根本不存在于 check 链\"\n");
                fs::write(&p, s).unwrap();
            }),
            true,
        ),
        (
            "coverage 非法",
            Box::new(|r| {
                replace_in(
                    r,
                    "gates.toml",
                    "coverage = \"tool\"",
                    "coverage = \"bogus\"",
                )
            }),
            true,
        ),
        (
            "selftest 但脚本没有 --selftest 标志",
            Box::new(|r| {
                fs::write(
                    r.join("scripts/check-invariants.sh"),
                    "#!/usr/bin/env bash\necho ok\n",
                )
                .unwrap()
            }),
            true,
        ),
        (
            "selftest 但缺 script 字段",
            Box::new(|r| {
                replace_in(
                    r,
                    "gates.toml",
                    "script = \"scripts/check-invariants.sh\"\n",
                    "",
                )
            }),
            true,
        ),
        (
            "tool 却带 script 字段",
            Box::new(|r| {
                replace_in(
                    r,
                    "gates.toml",
                    "name = \"fmt\"\ncoverage = \"tool\"",
                    "name = \"fmt\"\ncoverage = \"tool\"\nscript = \"scripts/check-invariants.sh\"",
                )
            }),
            true,
        ),
        (
            "why 太短",
            Box::new(|r| {
                replace_in(
                    r,
                    "gates.toml",
                    "why = \"cargo fmt --check 天然对坏输入红\"",
                    "why = \"x\"",
                )
            }),
            true,
        ),
    ]
}

/// Scenario group: the dependency-set relation between the `fast` and `check`
/// tiers (dropped gate, ghost gate, full-only gate promoted, mislabelled tier).
fn tier_cases() -> Vec<Case> {
    vec![
        (
            "fast 少了 test（退化成只查格式）",
            Box::new(|r| {
                replace_in(
                    r,
                    "Justfile",
                    "fast: fmt clippy test invariants",
                    "fast: fmt clippy invariants",
                )
            }),
            true,
        ),
        (
            "fast 少了 invariants",
            Box::new(|r| {
                replace_in(
                    r,
                    "Justfile",
                    "fast: fmt clippy test invariants",
                    "fast: fmt clippy test",
                )
            }),
            true,
        ),
        (
            "fast 混入 check 没有的门禁",
            Box::new(|r| {
                replace_in(
                    r,
                    "Justfile",
                    "fast: fmt clippy test invariants",
                    "fast: fmt clippy test invariants ghost",
                )
            }),
            true,
        ),
        (
            "full 门禁被塞进 fast",
            Box::new(|r| {
                replace_in(
                    r,
                    "Justfile",
                    "fast: fmt clippy test invariants",
                    "fast: fmt clippy test deny invariants",
                )
            }),
            true,
        ),
        (
            "deny 改标 fast（导致 fast==check）",
            Box::new(|r| {
                replace_in(
                    r,
                    "gates.toml",
                    "name = \"deny\"\ncoverage = \"tool\"\ntier = \"full\"",
                    "name = \"deny\"\ncoverage = \"tool\"",
                )
            }),
            true,
        ),
        (
            "tier 值非法",
            Box::new(|r| replace_in(r, "gates.toml", "tier = \"full\"", "tier = \"bogus\"")),
            true,
        ),
    ]
}

/// Scenario group: the flag claim of a `coverage = "tool"` gate against the recipe
/// body. The baseline is green only because the fixture's recipes pass the very
/// flags their `why` names.
fn flag_claim_cases() -> Vec<Case> {
    vec![
        (
            "tool 门禁的 recipe 退回写模式（why 仍声称 --check）",
            Box::new(|r| {
                replace_in(
                    r,
                    "Justfile",
                    "fmt:\n    cargo fmt --all -- --check",
                    "fmt:\n    cargo fmt",
                )
            }),
            true,
        ),
        (
            "flag 只出现在 recipe 体内的注释行",
            Box::new(|r| {
                replace_in(
                    r,
                    "Justfile",
                    "fmt:\n    cargo fmt --all -- --check",
                    "fmt:\n    # cargo fmt --all -- --check\n    cargo fmt",
                )
            }),
            true,
        ),
        (
            "tool 门禁的 recipe 体被清空",
            Box::new(|r| {
                replace_in(
                    r,
                    "Justfile",
                    "fmt:\n    cargo fmt --all -- --check",
                    "fmt:",
                )
            }),
            true,
        ),
        (
            "why 不声称 flag 时，写模式 recipe 不误伤",
            Box::new(|r| {
                replace_in(
                    r,
                    "gates.toml",
                    "why = \"cargo fmt --check 天然对坏输入红\"",
                    "why = \"cargo fmt 系列天然对坏输入红，本行不列具体参数\"",
                );
                replace_in(
                    r,
                    "Justfile",
                    "fmt:\n    cargo fmt --all -- --check",
                    "fmt:\n    cargo fmt",
                );
                freeze(r).expect("re-freeze synthetic gates.lock after why edit");
            }),
            false,
        ),
    ]
}

/// Scenario group: the semantic fingerprint freeze (`gates.lock`, absorbed from
/// factseal's gate definition lock). Editing a gate without re-freezing must turn
/// the auditor red; frozen after review must go green again. The lock is written
/// for the baseline by `make_repo`, so a green baseline proves freeze works too.
fn lock_cases() -> Vec<Case> {
    vec![
        (
            "改了 gates.toml 语义但没重新冻结 gates.lock",
            Box::new(|r| {
                replace_in(
                    r,
                    "gates.toml",
                    "why = \"cargo fmt --check 天然对坏输入红\"",
                    "why = \"cargo fmt --check 天然对坏输入红，语义被改\"",
                )
            }),
            true,
        ),
        (
            "gates.lock 缺失",
            Box::new(|r| {
                fs::remove_file(r.join(LOCK_FILE)).unwrap();
            }),
            true,
        ),
        (
            "gates.lock 不是合法 JSON",
            Box::new(|r| {
                fs::write(r.join(LOCK_FILE), "{ not json").unwrap();
            }),
            true,
        ),
        (
            "gates.lock 的 sha256 被改成伪造值",
            Box::new(|r| {
                fs::write(
                    r.join(LOCK_FILE),
                    "{\n  \"schema\": 1,\n  \"sha256\": \"0000000000000000000000000000000000000000000000000000000000000000\"\n}\n",
                )
                .unwrap();
            }),
            true,
        ),
        (
            "改了 gates.toml 语义并重新冻结 gates.lock",
            Box::new(|r| {
                replace_in(
                    r,
                    "gates.toml",
                    "why = \"cargo fmt --check 天然对坏输入红\"",
                    "why = \"cargo fmt --check 天然对坏输入红，语义被改\"",
                );
                freeze(r).expect("re-freeze synthetic gates.lock");
            }),
            false,
        ),
    ]
}

/// The whole matrix, in one place: every group must be non-empty and every group
/// must reach the runner, otherwise a gate that silently loses its scenarios still
/// prints SELFTEST OK.
fn scenario_cases() -> Vec<Case> {
    let mut cases = registry_cases();
    cases.extend(tier_cases());
    // 接线规则的场景单独造：基线之所以绿，只因为夹具里真的带着 selftest 调用点。
    cases.extend(wired_cases());
    // flag 声称与 recipe 体的对账同理：基线绿只因为夹具的命令行真带着那些 flag。
    cases.extend(flag_claim_cases());
    // 语义指纹冻结：mutation 改登记表不重冻结必红，重冻结才放行。
    cases.extend(lock_cases());
    cases
}

fn selftest(cases: &[Case]) -> i32 {
    let mut failed = 0;
    let tmp = tempfile::tempdir().expect("create selftest tempdir");
    for (i, (name, mutate, should_be_red)) in cases.iter().enumerate() {
        let dir = tmp.path().join(format!("case{i}"));
        make_repo(&dir, mutate);
        let problems = check(&dir).expect("synthetic repo must be valid input");
        let got_red = !problems.is_empty();
        let ok = got_red == *should_be_red;
        println!(
            "  {} {}: {}",
            if ok { "OK " } else { "BAD" },
            name,
            if got_red { "红" } else { "绿" }
        );
        if !ok {
            failed += 1;
            println!("      problems={problems:?}");
        }
    }
    if failed == 0 {
        println!("  SELFTEST OK：{} 场景全通过", cases.len());
    }
    i32::from(failed > 0)
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.iter().any(|a| a == "--selftest") {
        std::process::exit(selftest(&scenario_cases()));
    }
    let root = if let Some(idx) = args.iter().position(|a| a == "--root") {
        match args.get(idx + 1) {
            Some(p) => PathBuf::from(p),
            None => {
                eprintln!("[check-gates] 输入问题：--root 需要一个目录参数");
                std::process::exit(2);
            }
        }
    } else {
        env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
    };

    if args.iter().any(|a| a == "--freeze") {
        match freeze(&root) {
            Ok((n, sha)) => {
                println!("[check-gates] 已冻结 gates.lock：{n} 道门禁，sha256={sha}");
            }
            Err(BadInput(msg)) => {
                eprintln!("[check-gates] 输入问题：{msg}");
                std::process::exit(2);
            }
        }
        return;
    }

    match check(&root) {
        Err(BadInput(msg)) => {
            eprintln!("[check-gates] 输入问题：{msg}");
            std::process::exit(2);
        }
        Ok(problems) if problems.is_empty() => {
            let n = load_gates(&root).map(|g| g.len()).unwrap_or(0);
            println!(
                "[check-gates] OK：{n} 道门禁与 check 链一致、均有覆盖方式、gates.lock 指纹一致"
            );
        }
        Ok(problems) => {
            eprintln!("[check-gates] 发现 {} 处门禁对账问题：", problems.len());
            for p in problems {
                eprintln!("  - {p}");
            }
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_recipe_line_accepts_valid_headers() {
        assert_eq!(
            parse_recipe_line("check: fmt clippy test"),
            Some(("check", "fmt clippy test"))
        );
        assert_eq!(
            parse_recipe_line("fast: fmt test"),
            Some(("fast", "fmt test"))
        );
        assert_eq!(parse_recipe_line("deny:"), Some(("deny", "")));
    }

    #[test]
    fn parse_recipe_line_ignores_commands_and_comments() {
        assert_eq!(parse_recipe_line("    echo fmt"), None);
        assert_eq!(parse_recipe_line("# a comment"), None);
        assert_eq!(parse_recipe_line("2bad: x"), None);
        assert_eq!(parse_recipe_line("A: x"), None);
    }

    #[test]
    fn synthetic_baseline_is_green() {
        let tmp = tempfile::tempdir().unwrap();
        make_repo(tmp.path(), &|_| {});
        assert!(check(tmp.path()).unwrap().is_empty());
    }

    #[test]
    fn selftest_scenarios_all_pass() {
        // Exercise the whole matrix through the same entry CI uses. Capturing
        // stdout is unnecessary; assert the pure function instead.
        assert_eq!(selftest(&scenario_cases()), 0);
    }

    #[test]
    fn scenario_matrix_carries_every_group() {
        // Guards against two silences: a group that degrades to `vec![]`, and a
        // group that stops being extended into the matrix. Both would otherwise
        // still print "SELFTEST OK".
        for (label, group) in [
            ("registry", registry_cases()),
            ("tier", tier_cases()),
            ("wired", wired_cases()),
            ("flag", flag_claim_cases()),
            ("lock", lock_cases()),
        ] {
            assert!(
                !group.is_empty(),
                "{label} 组场景为空，矩阵等于悄悄少了一类破坏场景"
            );
        }
        let all = scenario_cases();
        let names: Vec<&str> = all.iter().map(|(name, _, _)| *name).collect();
        for (label, group) in [
            ("registry", registry_cases()),
            ("tier", tier_cases()),
            ("wired", wired_cases()),
            ("flag", flag_claim_cases()),
            ("lock", lock_cases()),
        ] {
            for (name, _, _) in &group {
                assert!(names.contains(name), "矩阵少了 {label} 组场景 {name:?}");
            }
        }
        assert_eq!(
            all.len(),
            registry_cases().len()
                + tier_cases().len()
                + wired_cases().len()
                + flag_claim_cases().len()
                + lock_cases().len(),
            "矩阵条数不等于五组之和，说明有场景被重复登记或被丢掉"
        );
    }

    #[test]
    fn selftest_notices_a_flipped_expectation() {
        // The selftest runner must be able to fail. Flip one scenario's
        // expectation: the very same matrix has to report red.
        let mut cases = scenario_cases();
        assert!(!cases.is_empty());
        cases[0].2 = !cases[0].2;
        assert_eq!(
            selftest(&cases),
            1,
            "期望值翻转后 selftest 仍返回 0，它就是个恒绿空壳"
        );
    }

    /// 扫描器就是这条规则的全部边界：分隔符、贴在值前的连字符、带连字符的词都不能
    /// 变成「声称」，否则一句没提 flag 的话也会把门禁拉红。
    #[test]
    fn flag_scanner_ignores_separators_and_attached_dashes() {
        assert_eq!(
            claimed_flags("cargo fmt --all -- --check：跑它"),
            vec!["--all".to_owned(), "--check".to_owned()]
        );
        assert!(
            claimed_flags("ret=-1 与 check-gates.sh 混在一句里").is_empty(),
            "贴在 = 后的值与一个带连字符的文件名都不是 flag 声称"
        );
        assert_eq!(
            claimed_flags("带 `--selftest` 的那行"),
            vec!["--selftest".to_owned()]
        );
        assert!(claimed_flags("只查 Cargo.lock 的依赖漏洞，2026-12-18 实测").is_empty());
    }

    #[test]
    fn recipe_body_keeps_commands_and_drops_comments() {
        let justfile = "fmt:\n    # cargo fmt --check\n    cargo fmt\ntest:\n    cargo nextest\n";
        assert_eq!(
            recipe_body(justfile, "fmt").as_deref(),
            Some("cargo fmt\n"),
            "注释行不能替 recipe 担保它真跑了那个 flag"
        );
        assert_eq!(recipe_body(justfile, "nope"), None);
    }

    #[test]
    fn write_mode_recipe_under_a_check_claim_names_the_missing_flag() {
        let tmp = tempfile::tempdir().unwrap();
        make_repo(tmp.path(), &|r| {
            replace_in(
                r,
                "Justfile",
                "fmt:\n    cargo fmt --all -- --check",
                "fmt:\n    cargo fmt",
            )
        });
        let problems = check(tmp.path()).unwrap();
        assert!(
            problems
                .iter()
                .any(|p| p.contains("fmt") && p.contains("`--check`")),
            "{problems:?}"
        );
    }

    #[test]
    fn empty_recipe_body_is_reported_once_not_per_flag() {
        let tmp = tempfile::tempdir().unwrap();
        make_repo(tmp.path(), &|r| {
            replace_in(
                r,
                "Justfile",
                "fmt:\n    cargo fmt --all -- --check",
                "fmt:",
            )
        });
        let problems = check(tmp.path()).unwrap();
        let hits: Vec<&String> = problems
            .iter()
            .filter(|p| p.contains("fmt") && p.contains("recipe 体是空的"))
            .collect();
        assert_eq!(
            hits.len(),
            1,
            "{hits:?}：空体只该出一条，不是每个 flag 一条"
        );
    }

    #[test]
    fn a_tool_gate_without_flag_claims_tolerates_a_write_mode_body() {
        // 反向场景：规则不许是「只要 recipe 里没 --check 就红」那种恒红判据。
        let tmp = tempfile::tempdir().unwrap();
        make_repo(tmp.path(), &|r| {
            replace_in(
                r,
                "gates.toml",
                "why = \"cargo fmt --check 天然对坏输入红\"",
                "why = \"cargo fmt 系列天然对坏输入红，本行不列具体参数\"",
            );
            replace_in(
                r,
                "Justfile",
                "fmt:\n    cargo fmt --all -- --check",
                "fmt:\n    cargo fmt",
            );
            freeze(r).expect("re-freeze after intentional wording change");
        });
        assert_eq!(check(tmp.path()).unwrap(), Vec::<String>::new());
    }

    #[test]
    fn tier_full_in_fast_is_rejected() {
        let tmp = tempfile::tempdir().unwrap();
        make_repo(tmp.path(), &|r| {
            replace_in(
                r,
                "Justfile",
                "fast: fmt clippy test invariants",
                "fast: fmt clippy test deny invariants",
            )
        });
        let problems = check(tmp.path()).unwrap();
        assert!(
            problems.iter().any(|p| p.contains("tier=full")),
            "{problems:?}"
        );
    }

    #[test]
    fn missing_gate_registration_is_rejected() {
        let tmp = tempfile::tempdir().unwrap();
        make_repo(tmp.path(), &|r| {
            replace_in(r, "gates.toml", "name = \"clippy\"", "name = \"clippyX\"")
        });
        let problems = check(tmp.path()).unwrap();
        assert!(
            problems
                .iter()
                .any(|p| p.contains("没有在 gates.toml 登记")),
            "{problems:?}"
        );
    }

    // Precise-message tests: the selftest matrix only asserts red-vs-green, so a
    // single broken predicate can hide behind another firing one. These pin each
    // judgement to its own message and are what the mutation checks exercise.
    #[test]
    fn fast_missing_test_reports_that_exact_reason() {
        let tmp = tempfile::tempdir().unwrap();
        make_repo(tmp.path(), &|r| {
            replace_in(
                r,
                "Justfile",
                "fast: fmt clippy test invariants",
                "fast: fmt clippy invariants",
            )
        });
        let problems = check(tmp.path()).unwrap();
        assert!(
            problems.iter().any(|p| p.contains("缺少必需门禁 `test`")),
            "must report test missing from fast, got {problems:?}"
        );
    }

    #[test]
    fn fast_missing_invariants_reports_that_exact_reason() {
        let tmp = tempfile::tempdir().unwrap();
        make_repo(tmp.path(), &|r| {
            replace_in(
                r,
                "Justfile",
                "fast: fmt clippy test invariants",
                "fast: fmt clippy test",
            )
        });
        let problems = check(tmp.path()).unwrap();
        assert!(
            problems
                .iter()
                .any(|p| p.contains("缺少必需门禁 `invariants`")),
            "must report invariants missing from fast, got {problems:?}"
        );
    }

    #[test]
    fn duplicate_gate_name_reports_that_exact_reason() {
        let tmp = tempfile::tempdir().unwrap();
        make_repo(tmp.path(), &|r| {
            replace_in(r, "gates.toml", "name = \"clippy\"", "name = \"fmt\"")
        });
        let problems = check(tmp.path()).unwrap();
        assert!(
            problems.iter().any(|p| p.contains("gate 名字重复")),
            "must report duplicate name, got {problems:?}"
        );
    }

    #[test]
    fn selftest_script_without_flag_reports_that_exact_reason() {
        let tmp = tempfile::tempdir().unwrap();
        make_repo(tmp.path(), &|r| {
            fs::write(
                r.join("scripts/check-invariants.sh"),
                "#!/usr/bin/env bash\necho ok\n",
            )
            .unwrap()
        });
        let problems = check(tmp.path()).unwrap();
        assert!(
            problems
                .iter()
                .any(|p| p.contains("找不到 --selftest 标志")),
            "must report missing selftest flag, got {problems:?}"
        );
    }

    #[test]
    fn tier_illegal_value_reports_that_exact_reason() {
        let tmp = tempfile::tempdir().unwrap();
        make_repo(tmp.path(), &|r| {
            replace_in(r, "gates.toml", "tier = \"full\"", "tier = \"bogus\"")
        });
        let problems = check(tmp.path()).unwrap();
        assert!(
            problems.iter().any(|p| p.contains("tier=\"bogus\" 非法")),
            "must report illegal tier, got {problems:?}"
        );
    }

    // Wiring rule: a registration must have a live call site, and the two halves
    // of that judgement (Justfile, CI) are separate predicates.
    #[test]
    fn justfile_without_selftest_call_site_reports_that_exact_reason() {
        let tmp = tempfile::tempdir().unwrap();
        make_repo(tmp.path(), &|r| {
            replace_in(
                r,
                "Justfile",
                "invariants:\n    ./scripts/check-invariants.sh --selftest\n",
                "invariants:\n",
            )
        });
        let problems = check(tmp.path()).unwrap();
        assert!(
            problems
                .iter()
                .any(|p| p.contains("Justfile 里没有任何非注释行")),
            "must report unwired selftest in Justfile, got {problems:?}"
        );
    }

    #[test]
    fn workflow_without_selftest_call_site_reports_that_exact_reason() {
        let tmp = tempfile::tempdir().unwrap();
        make_repo(tmp.path(), &|r| {
            replace_in(
                r,
                ".github/workflows/build.yml",
                "          ./scripts/check-invariants.sh --selftest\n",
                "",
            )
        });
        let problems = check(tmp.path()).unwrap();
        assert!(
            problems
                .iter()
                .any(|p| p.contains(".github/workflows 里没有")),
            "must report unwired selftest in CI, got {problems:?}"
        );
    }

    #[test]
    fn commented_out_selftest_call_site_is_not_wiring() {
        let tmp = tempfile::tempdir().unwrap();
        make_repo(tmp.path(), &|r| {
            replace_in(
                r,
                "Justfile",
                "    ./scripts/check-invariants.sh --selftest\n",
                "    # ./scripts/check-invariants.sh --selftest\n",
            );
            replace_in(
                r,
                ".github/workflows/build.yml",
                "          ./scripts/check-invariants.sh --selftest\n",
                "          # ./scripts/check-invariants.sh --selftest\n",
            );
        });
        let problems = check(tmp.path()).unwrap();
        assert!(
            problems.iter().any(|p| p.contains("登记等于没跑"))
                && problems.iter().any(|p| p.contains("CI 不会跑到它")),
            "comment lines must not count as call sites, got {problems:?}"
        );
    }

    #[test]
    fn bare_selftest_subcommand_counts_as_a_call_site() {
        // scripts/xhs-evidence.sh is invoked as `... selftest` in the Justfile and
        // `... --selftest` in CI; both forms are real call sites.
        let tmp = tempfile::tempdir().unwrap();
        make_repo(tmp.path(), &|r| {
            replace_in(
                r,
                "Justfile",
                "./scripts/check-invariants.sh --selftest",
                "./scripts/check-invariants.sh selftest",
            );
        });
        assert!(check(tmp.path()).unwrap().is_empty());
    }

    #[test]
    fn unrelated_selftest_line_does_not_wire_another_script() {
        // A `--selftest` token on a line that never names the script proves the
        // match is per-line, not per-file.
        let tmp = tempfile::tempdir().unwrap();
        make_repo(tmp.path(), &|r| {
            replace_in(
                r,
                "Justfile",
                "    ./scripts/check-invariants.sh --selftest\n",
                "    cargo run --bin check-gates -- --selftest\n",
            );
        });
        let problems = check(tmp.path()).unwrap();
        assert!(
            problems.iter().any(|p| p.contains("登记等于没跑")),
            "a selftest token on another script's line must not count, got {problems:?}"
        );
    }

    #[test]
    fn missing_gates_lock_reports_that_exact_reason() {
        let tmp = tempfile::tempdir().unwrap();
        make_repo(tmp.path(), &|r| {
            fs::remove_file(r.join(LOCK_FILE)).unwrap();
        });
        let problems = check(tmp.path()).unwrap();
        assert!(
            problems.iter().any(|p| p.contains("缺少 gates.lock")),
            "must report missing gates.lock, got {problems:?}"
        );
    }

    #[test]
    fn edited_why_without_refreezing_reports_mismatch() {
        let tmp = tempfile::tempdir().unwrap();
        make_repo(tmp.path(), &|r| {
            replace_in(
                r,
                "gates.toml",
                "why = \"cargo fmt --check 天然对坏输入红\"",
                "why = \"cargo fmt --check 天然对坏输入红，语义被改\"",
            )
        });
        let problems = check(tmp.path()).unwrap();
        assert!(
            problems
                .iter()
                .any(|p| p.contains("语义指纹与 gates.lock 不符") && p.contains("--freeze")),
            "must report fingerprint mismatch with re-freeze hint, got {problems:?}"
        );
    }

    #[test]
    fn malformed_lock_and_bad_schema_report_their_own_reason() {
        let tmp = tempfile::tempdir().unwrap();
        make_repo(tmp.path(), &|r| {
            fs::write(r.join(LOCK_FILE), "{ not json").unwrap();
        });
        let problems = check(tmp.path()).unwrap();
        assert!(
            problems.iter().any(|p| p.contains("不是合法 JSON")),
            "must report malformed JSON, got {problems:?}"
        );

        let tmp = tempfile::tempdir().unwrap();
        make_repo(tmp.path(), &|r| {
            fs::write(r.join(LOCK_FILE), "{\"schema\": 2, \"sha256\": \"x\"}").unwrap();
        });
        let problems = check(tmp.path()).unwrap();
        assert!(
            problems.iter().any(|p| p.contains("schema 必须是 1")),
            "must report unsupported schema, got {problems:?}"
        );
    }

    #[test]
    fn freeze_roundtrip_turns_a_tampered_table_green_again() {
        let tmp = tempfile::tempdir().unwrap();
        make_repo(tmp.path(), &|r| {
            replace_in(
                r,
                "gates.toml",
                "why = \"cargo fmt --check 天然对坏输入红\"",
                "why = \"cargo fmt --check 天然对坏输入红，语义被改\"",
            );
        });
        assert!(!check(tmp.path()).unwrap().is_empty(), "改动后未冻结必须红");
        let (n, sha) = freeze(tmp.path()).unwrap();
        assert_eq!(n, 5, "夹具应有 5 道门禁");
        assert_eq!(sha.len(), 64);
        assert!(check(tmp.path()).unwrap().is_empty(), "重新冻结后必须绿");
    }

    #[test]
    fn fingerprint_ignores_comments_order_and_whitespace() {
        let tmp = tempfile::tempdir().unwrap();
        make_repo(tmp.path(), &|r| {
            let p = r.join("gates.toml");
            let text = fs::read_to_string(&p).unwrap();
            let blocks: Vec<&str> = text.split("\n\n").collect();
            let mut reversed: Vec<&str> = blocks.clone();
            reversed.reverse();
            fs::write(
                &p,
                format!(
                    "# 注释、空白与条目顺序都不参与指纹\n\n{}\n",
                    reversed.join("\n\n")
                ),
            )
            .unwrap();
        });
        let problems = check(tmp.path()).unwrap();
        assert!(
            problems.is_empty(),
            "注释、空白与条目顺序都不该改变语义指纹，got {problems:?}"
        );
    }
}
