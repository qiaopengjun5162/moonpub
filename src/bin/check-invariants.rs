//! 不变量守卫对齐检查的 Rust 实现（原 scripts/check-invariants.sh 的内联 Python）。
//!
//! 判定核心 `check(root)` 是纯函数：只依赖显式传入的 root，不碰 cwd、不碰环境，
//! 因此 selftest 能用 tempfile 造合成仓库，逐项证明「破坏形态全被拒」。
//! 退出码 0/1/2 与原 Python 版一致；stdout/stderr 分流也保持一致。
//!
//! 边界不变：只证明「凭据存在、符号在、门禁挂在 check 上、守卫没被注解架空」，
//! 证明不了凭据充分（守卫被改成恒真空壳抓不到，靠守卫自带的自测与变异测试）。

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

/// 输入缺失或格式变了：看不懂，不是门禁红（对应 Python 的 BadInput，exit 2）。
#[derive(Debug)]
struct BadInput(String);

impl fmt::Display for BadInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for BadInput {}

const KNOWN_KEYS: &[&str] = &[
    "id",
    "title",
    "kind",
    "gate",
    "guard",
    "also",
    "why",
    "review",
    "max_manual",
];

type Table = toml::map::Map<String, toml::Value>;

fn load_invariants(root: &Path) -> Result<(i64, Vec<Table>), BadInput> {
    let path = root.join("invariants.toml");
    let text =
        fs::read_to_string(&path).map_err(|_| BadInput(format!("找不到 {}", path.display())))?;
    let data: toml::Value = text
        .parse()
        .map_err(|e| BadInput(format!("invariants.toml 解析失败: {e}")))?;
    let table = data
        .as_table()
        .ok_or_else(|| BadInput("invariants.toml 顶层不是表".into()))?;
    let max_manual = table
        .get("max_manual")
        .and_then(toml::Value::as_integer)
        .ok_or_else(|| {
            BadInput("invariants.toml 缺少 max_manual：没有上限，manual 会变成默认状态".into())
        })?;
    let raw = table
        .get("invariant")
        .and_then(toml::Value::as_array)
        .ok_or_else(|| BadInput("invariants.toml 里没有 [[invariant]] 条目".into()))?;
    if raw.is_empty() {
        return Err(BadInput("invariants.toml 里没有 [[invariant]] 条目".into()));
    }
    let mut items = Vec::with_capacity(raw.len());
    for val in raw {
        let item = val
            .as_table()
            .ok_or_else(|| BadInput("invariant 条目不是表（必须是 [[invariant]]）".into()))?;
        let mut unknown: Vec<&str> = item
            .keys()
            .map(String::as_str)
            .filter(|k| !KNOWN_KEYS.contains(k))
            .collect();
        if !unknown.is_empty() {
            unknown.sort_unstable();
            return Err(BadInput(format!(
                "invariant {} 有未知字段 {}",
                py_display(item.get("id")),
                py_str_list(&unknown)
            )));
        }
        items.push(item.clone());
    }
    Ok((max_manual, items))
}

/// 整词匹配，避免 `truncation` 命中 `truncations`；与 Python 的
/// `(?<![A-Za-z0-9_])sym(?![A-Za-z0-9_])` 等价。sym 为空时正则恒匹配。
fn has_symbol(text: &str, sym: &str) -> bool {
    let bytes = text.as_bytes();
    let needle = sym.as_bytes();
    if needle.is_empty() {
        return true;
    }
    let mut i = 0;
    while i + needle.len() <= bytes.len() {
        if &bytes[i..i + needle.len()] == needle {
            let before_ok = i == 0 || !is_word_byte(bytes[i - 1]);
            let after = i + needle.len();
            let after_ok = after == bytes.len() || !is_word_byte(bytes[after]);
            if before_ok && after_ok {
                return true;
            }
        }
        i += 1;
    }
    false
}

fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// 找出 `fn <sym>(` 定义紧邻属性里的「永不运行」注解（`#[ignore]` / 条件 `#[cfg]`）。
///
/// 只看紧贴 `fn <sym>(` 上方、连续且不含空行的属性行；注释/空行夹在中间就放弃判定：
/// 宁可漏报，也不要把「依赖某个 cfg 支持矩阵」的正当写法误判成缺陷。
fn guarded_attrs(text: &str, sym: &str) -> Vec<String> {
    let lines: Vec<&str> = text.lines().collect();
    for (i, line) in lines.iter().enumerate() {
        if !is_fn_decl(line, sym) {
            continue;
        }
        let mut attrs = Vec::new();
        let mut j = i;
        while j > 0 {
            let prev = lines[j - 1].trim();
            if prev.starts_with("#[") {
                attrs.push(prev.to_owned());
                j -= 1;
            } else {
                break;
            }
        }
        return attrs
            .into_iter()
            .filter(|a| {
                a.contains("ignore") || a.starts_with("#[cfg(") || a.starts_with("#[cfg_attr(")
            })
            .collect();
    }
    Vec::new()
}

/// 匹配 `^\s*(pub(...)?\s+)?(async\s+)?fn\s+<sym>\b`。
fn is_fn_decl(line: &str, sym: &str) -> bool {
    let mut rest = line.trim_start();
    if let Some(r) = rest.strip_prefix("pub(") {
        let Some(end) = r.find(')') else {
            return false;
        };
        rest = r[end + 1..].trim_start();
    } else if let Some(r) = rest.strip_prefix("pub ") {
        rest = r.trim_start();
    }
    if let Some(r) = rest.strip_prefix("async ") {
        rest = r.trim_start();
    }
    let Some(tail) = rest.strip_prefix("fn") else {
        return false;
    };
    let tail = tail.trim_start();
    if !tail.starts_with(sym) {
        return false;
    }
    let after = &tail[sym.len()..];
    after.as_bytes().first().is_none_or(|b| !is_word_byte(*b))
}

/// 从 Justfile 取 `check:` 的直接依赖，递归展开到本地 recipe。
fn check(root: &Path) -> Result<Vec<String>, BadInput> {
    let (max_manual, items) = load_invariants(root)?;
    let deps = parse_check_deps(root)?;
    let dep_set: HashSet<&str> = deps.iter().map(String::as_str).collect();
    let mut problems: Vec<String> = Vec::new();

    problems.extend(id_problems(&items));

    let mut manual = 0i64;
    for item in &items {
        let ident = py_display(item.get("id"));
        let title_ok = item
            .get("title")
            .and_then(toml::Value::as_str)
            .is_some_and(|s| !s.trim().is_empty());
        if !title_ok {
            problems.push(format!("#{ident} title 为空"));
        }

        match get_str(item, "kind") {
            Some("manual") => {
                manual += 1;
                if !is_truthy(item.get("why")) || !is_truthy(item.get("review")) {
                    problems.push(format!("#{ident} manual 条目必须写 why 和 review"));
                }
                continue;
            }
            Some("auto") => {}
            _ => {
                problems.push(format!(
                    "#{ident} kind 只能是 auto/manual，实际 {}",
                    py_repr(item.get("kind"))
                ));
                continue;
            }
        }

        match item.get("gate").and_then(toml::Value::as_str) {
            Some(gate) if !gate.is_empty() => {
                if !dep_set.contains(gate) {
                    problems.push(format!(
                        "#{ident} 的 gate `{gate}` 不在 just check 依赖链里（当前 {deps:?}）"
                    ));
                }
            }
            _ => problems.push(format!("#{ident} 缺少 gate")),
        }

        let mut guards: Vec<Option<&toml::Value>> = vec![item.get("guard")];
        if let Some(also) = item.get("also").and_then(toml::Value::as_array) {
            guards.extend(also.iter().map(Some));
        }
        for spec_val in guards {
            let Some(spec) = spec_val.and_then(toml::Value::as_str) else {
                problems.push(format!(
                    "#{ident} guard 格式必须是 文件::符号，实际 {}",
                    py_repr(spec_val)
                ));
                continue;
            };
            let Some((rel, sym)) = spec.split_once("::") else {
                problems.push(format!(
                    "#{ident} guard 格式必须是 文件::符号，实际 {}",
                    py_repr(spec_val)
                ));
                continue;
            };
            let guard_path = root.join(rel);
            if !guard_path.is_file() {
                problems.push(format!("#{ident} 守卫文件不存在: {rel}"));
                continue;
            }
            let text = fs::read_to_string(&guard_path).unwrap_or_default();
            if !has_symbol(&text, sym) {
                problems.push(format!("#{ident} 守卫符号不在 {rel} 里: {sym}"));
                continue;
            }
            let attrs = guarded_attrs(&text, sym);
            if !attrs.is_empty() {
                problems.push(format!(
                    "#{ident} 守卫 {rel}::{sym} 被注解成永不运行: {}（符号还在，断言一次都不跑）",
                    attrs.join(" ")
                ));
            }
        }
    }

    if manual > max_manual {
        problems.push(format!(
            "manual 条目 {manual} 条，超过上限 {max_manual}；不能随手升上限"
        ));
    }
    Ok(problems)
}

fn id_problems(items: &[Table]) -> Vec<String> {
    let mut problems = Vec::new();
    let ids: Vec<Option<i64>> = items.iter().map(|it| get_int(it, "id")).collect();
    let mut by_id: BTreeMap<i64, Vec<String>> = BTreeMap::new();
    for (item, id) in items.iter().zip(&ids) {
        if let Some(id) = id {
            by_id
                .entry(*id)
                .or_default()
                .push(py_display(item.get("title")));
        }
    }
    for (id, titles) in by_id.iter().filter(|(_, titles)| titles.len() > 1) {
        let shown = titles
            .iter()
            .map(|t| format!("`{t}`"))
            .collect::<Vec<_>>()
            .join(" / ");
        problems.push(format!("id {id} 重复 {} 次: {shown}", titles.len()));
    }
    if ids.iter().any(Option::is_none) {
        problems.push("每条 invariant 必须有整数 id".into());
    } else {
        let mut sorted: Vec<i64> = ids.iter().map(|x| x.unwrap_or_default()).collect();
        sorted.sort_unstable();
        let want: Vec<i64> = (1..=items.len() as i64).collect();
        if sorted != want {
            problems.push(format!("id 必须连续从 1 开始，实际 {sorted:?}"));
        }
    }
    problems
}

fn parse_check_deps(root: &Path) -> Result<Vec<String>, BadInput> {
    let justfile = root.join("Justfile");
    let text = fs::read_to_string(&justfile)
        .map_err(|_| BadInput(format!("找不到 {}", justfile.display())))?;
    let mut recipes: HashMap<String, Vec<String>> = HashMap::new();
    for line in text.lines() {
        let recipe_line = parse_recipe_line(line);
        if let Some((name, deps)) = recipe_line {
            recipes.insert(name, deps);
        }
    }
    recipes
        .get("check")
        .filter(|deps| !deps.is_empty())
        .ok_or_else(|| {
            BadInput("Justfile 里 check: 没有依赖：空清单上的「全部通过」是假绿".into())
        })?;

    fn expand(
        name: &str,
        recipes: &HashMap<String, Vec<String>>,
        seen: &mut HashSet<String>,
        out: &mut HashSet<String>,
    ) {
        if !seen.insert(name.to_owned()) {
            return;
        }
        out.insert(name.to_owned());
        if let Some(deps) = recipes.get(name) {
            for dep in deps {
                if recipes.contains_key(dep) {
                    expand(dep, recipes, seen, out);
                }
            }
        }
    }

    let mut seen = HashSet::new();
    let mut out = HashSet::new();
    expand("check", &recipes, &mut seen, &mut out);
    let mut deps: Vec<String> = out.into_iter().collect();
    deps.sort_unstable();
    Ok(deps)
}

/// 解析 `^([a-z][a-z0-9_-]*):(?:\s+(.*))?$`，只匹配 recipe 定义行（行首小写，非缩进命令）。
fn parse_recipe_line(line: &str) -> Option<(String, Vec<String>)> {
    let bytes = line.as_bytes();
    if bytes.is_empty() || !bytes[0].is_ascii_lowercase() {
        return None;
    }
    let mut end = 0;
    while end < bytes.len()
        && (bytes[end].is_ascii_lowercase()
            || bytes[end].is_ascii_digit()
            || bytes[end] == b'_'
            || bytes[end] == b'-')
    {
        end += 1;
    }
    if end == 0 || end >= bytes.len() || bytes[end] != b':' {
        return None;
    }
    let name = line[..end].to_owned();
    let deps = line[end + 1..]
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    Some((name, deps))
}

fn get_int(table: &Table, key: &str) -> Option<i64> {
    table.get(key).and_then(toml::Value::as_integer)
}

fn get_str<'a>(table: &'a Table, key: &str) -> Option<&'a str> {
    table.get(key).and_then(toml::Value::as_str)
}

fn is_truthy(value: Option<&toml::Value>) -> bool {
    match value {
        None => false,
        Some(toml::Value::String(s)) => !s.is_empty(),
        Some(toml::Value::Integer(i)) => *i != 0,
        Some(toml::Value::Boolean(b)) => *b,
        Some(toml::Value::Array(a)) => !a.is_empty(),
        Some(toml::Value::Table(t)) => !t.is_empty(),
        Some(_) => true,
    }
}

/// Python 的 str()：字符串不带引号，其余按字面。
fn py_display(value: Option<&toml::Value>) -> String {
    match value {
        None => "None".into(),
        Some(toml::Value::String(s)) => s.clone(),
        Some(toml::Value::Integer(i)) => i.to_string(),
        Some(toml::Value::Boolean(b)) => b.to_string(),
        Some(toml::Value::Float(f)) => f.to_string(),
        Some(v) => v.to_string().replace('\n', " "),
    }
}

/// Python 的 repr()：字符串带单引号（这里 guard/kind 都是字符串或 None）。
fn py_repr(value: Option<&toml::Value>) -> String {
    match value {
        Some(toml::Value::String(s)) => format!("'{s}'"),
        other => py_display(other),
    }
}

fn py_str_list(xs: &[&str]) -> String {
    let inner = xs
        .iter()
        .map(|s| format!("'{s}'"))
        .collect::<Vec<_>>()
        .join(", ");
    format!("[{inner}]")
}

fn selftest() -> i32 {
    const BASE_INV: &str = "max_manual = 2\n\n[[invariant]]\nid = 1\ntitle = \"x\"\nkind = \"auto\"\ngate = \"test\"\nguard = \"tests/g.rs::guards_it\"\n\n[[invariant]]\nid = 2\ntitle = \"y\"\nkind = \"manual\"\nwhy = \"w\"\nreview = \"r\"\n";
    const BASE_JUST: &str = "check: test fmt\ntest:\n    cargo nextest\nfmt:\n    cargo fmt\n";
    const HEALTHY_G: &str = "#[test]\nfn guards_it() {}\n";
    const RENAMED_G: &str = "fn other() {}\n";
    const IGNORED_G: &str = "#[test]\n#[ignore]\nfn guards_it() {}\n";
    const CFG_G: &str = "#[test]\n#[cfg(feature = \"slow\")]\nfn guards_it() {}\n";

    struct Case {
        name: &'static str,
        inv: String,
        guard: Option<&'static str>,
        just: &'static str,
        should_fail: bool,
        expect_detail: &'static [&'static str],
    }

    let cases = vec![
        Case {
            name: "健康仓库",
            inv: BASE_INV.into(),
            guard: Some(HEALTHY_G),
            just: BASE_JUST,
            should_fail: false,
            expect_detail: &[],
        },
        Case {
            name: "守卫文件不存在",
            inv: BASE_INV.into(),
            guard: None,
            just: BASE_JUST,
            should_fail: true,
            expect_detail: &[],
        },
        Case {
            name: "守卫符号被改名",
            inv: BASE_INV.into(),
            guard: Some(RENAMED_G),
            just: BASE_JUST,
            should_fail: true,
            expect_detail: &[],
        },
        Case {
            name: "gate 摘出 check 链",
            inv: BASE_INV.replace("gate = \"test\"", "gate = \"deny\""),
            guard: Some(HEALTHY_G),
            just: BASE_JUST,
            should_fail: true,
            expect_detail: &[],
        },
        Case {
            name: "id 不连续",
            inv: BASE_INV.replace("id = 2", "id = 3"),
            guard: Some(HEALTHY_G),
            just: BASE_JUST,
            should_fail: true,
            expect_detail: &[],
        },
        Case {
            name: "id 重复",
            inv: BASE_INV.replace("id = 2", "id = 1"),
            guard: Some(HEALTHY_G),
            just: BASE_JUST,
            should_fail: true,
            expect_detail: &["id 1 重复 2 次", "`x`", "`y`"],
        },
        Case {
            name: "title 为空",
            inv: BASE_INV.replace("title = \"x\"", "title = \"\""),
            guard: Some(HEALTHY_G),
            just: BASE_JUST,
            should_fail: true,
            expect_detail: &[],
        },
        Case {
            name: "重复键",
            inv: BASE_INV.replace("title = \"x\"", "title = \"x\"\ntitle = \"y\""),
            guard: Some(HEALTHY_G),
            just: BASE_JUST,
            should_fail: true,
            expect_detail: &["解析失败"],
        },
        Case {
            name: "unknown 字段",
            inv: BASE_INV.replace("title = \"x\"", "title = \"x\"\ntypo = 1"),
            guard: Some(HEALTHY_G),
            just: BASE_JUST,
            should_fail: true,
            expect_detail: &[],
        },
        Case {
            name: "manual 超上限",
            inv: BASE_INV.replace("max_manual = 2", "max_manual = 0"),
            guard: Some(HEALTHY_G),
            just: BASE_JUST,
            should_fail: true,
            expect_detail: &[],
        },
        Case {
            name: "check 依赖为空",
            inv: BASE_INV.into(),
            guard: Some(HEALTHY_G),
            just: "check:\n",
            should_fail: true,
            expect_detail: &[],
        },
        Case {
            name: "守卫被 #[ignore]",
            inv: BASE_INV.into(),
            guard: Some(IGNORED_G),
            just: BASE_JUST,
            should_fail: true,
            expect_detail: &[],
        },
        Case {
            name: "守卫被条件 #[cfg]",
            inv: BASE_INV.into(),
            guard: Some(CFG_G),
            just: BASE_JUST,
            should_fail: true,
            expect_detail: &[],
        },
    ];

    let tmp = match tempfile::tempdir() {
        Ok(d) => d,
        Err(e) => {
            eprintln!("无法创建临时目录: {e}");
            return 2;
        }
    };
    let mut failed = 0usize;
    for (i, case) in cases.iter().enumerate() {
        let dir = tmp.path().join(format!("case{i}"));
        fs::create_dir_all(dir.join("tests")).expect("create tests dir");
        if let Some(g) = case.guard {
            fs::write(dir.join("tests/g.rs"), g).expect("write guard");
        }
        fs::write(dir.join("Justfile"), case.just).expect("write Justfile");
        fs::write(dir.join("invariants.toml"), &case.inv).expect("write invariants");

        // 门禁红（problems 非空）与输入错误（BadInput，exit 2）都算「被拒绝」。
        let (rejected, detail): (bool, String) = match check(&dir) {
            Ok(problems) => (!problems.is_empty(), format!("{problems:?}")),
            Err(e) => (true, format!("BadInput: {e}")),
        };
        let detail_ok = case
            .expect_detail
            .iter()
            .all(|needle| detail.contains(needle));
        let ok = rejected == case.should_fail && detail_ok;
        println!(
            "  {} {}: {}",
            if ok { "OK " } else { "BAD" },
            case.name,
            if rejected { "拒绝" } else { "放行" }
        );
        if !ok {
            failed += 1;
            println!("      detail={detail}");
        }
    }
    if failed > 0 {
        println!("自测失败：{failed} 个场景未按预期反应");
        1
    } else {
        println!("自测通过：{} 个场景全部按预期反应", cases.len());
        0
    }
}

fn summary_line(total: usize, auto: usize, manual: usize, max_manual: i64) -> String {
    let remaining = max_manual - manual as i64;
    format!(
        "不变量守卫对齐：{total} 条（auto {auto} / manual {manual} / max_manual {max_manual}，剩余 {remaining}）"
    )
}

fn main() {
    let argv: Vec<String> = std::env::args().collect();
    let args = &argv[1..];
    if args == ["--selftest"] {
        std::process::exit(selftest());
    }
    let root = if args.is_empty() {
        std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
    } else if args.len() == 2 && args[0] == "--root" {
        PathBuf::from(&args[1])
    } else {
        // 原脚本以 `python3 - "$@"` 运行，sys.argv[0] 恒为 "-"。这里固定成同样文本，
        // 让用法错误分支的 stderr 也与 Python 版逐字节一致（门禁只跑 selftest/默认，
        // 但等价性做到底，不留「差不多」的口子）。argv 实际只用于解析，不回显。
        eprintln!("用法: - [--selftest | --root DIR]");
        std::process::exit(2);
    };

    let code = match check(&root) {
        Err(BadInput(msg)) => {
            eprintln!("输入错误: {msg}");
            2
        }
        Ok(problems) if !problems.is_empty() => {
            println!("不变量守卫未对齐：");
            for p in problems {
                println!("  - {p}");
            }
            1
        }
        Ok(_) => {
            let (max_manual, items) = match load_invariants(&root) {
                Ok(v) => v,
                Err(BadInput(msg)) => {
                    eprintln!("输入错误: {msg}");
                    std::process::exit(2);
                }
            };
            let auto = items
                .iter()
                .filter(|it| get_str(it, "kind") == Some("auto"))
                .count();
            let manual = items
                .iter()
                .filter(|it| get_str(it, "kind") == Some("manual"))
                .count();
            println!("{}", summary_line(items.len(), auto, manual, max_manual));
            0
        }
    };
    std::process::exit(code);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn has_symbol_is_whole_word() {
        assert!(has_symbol("fn truncation_only() {}", "truncation_only"));
        // 整词：短名不得命中长名的子串。
        assert!(!has_symbol("fn truncations() {}", "truncation"));
        assert!(!has_symbol("fn my_truncation() {}", "truncation"));
        assert!(!has_symbol("fn truncation() {}", "truncations"));
    }

    #[test]
    fn guarded_attrs_flags_ignore_and_cfg_but_not_plain_test() {
        assert_eq!(
            guarded_attrs("#[test]\n#[ignore]\nfn guards_it() {}", "guards_it"),
            vec!["#[ignore]"]
        );
        assert_eq!(
            guarded_attrs(
                "#[test]\n#[cfg(feature = \"slow\")]\nfn guards_it() {}",
                "guards_it"
            ),
            vec!["#[cfg(feature = \"slow\")]"]
        );
        // 普通 #[test] 不算架空；正当的 pub/async 写法不误判。
        assert!(guarded_attrs("#[test]\nfn guards_it() {}", "guards_it").is_empty());
        assert!(guarded_attrs("#[test]\npub async fn guards_it() {}", "guards_it").is_empty());
    }

    #[test]
    fn guarded_attrs_stops_at_blank_line() {
        // 注释/空行夹在中间就放弃判定：宁可漏报，别把正当 cfg 误判成缺陷。
        let src = "#[ignore]\n\nfn guards_it() {}";
        assert!(guarded_attrs(src, "guards_it").is_empty());
    }

    #[test]
    fn is_fn_decl_handles_visibility_and_async() {
        assert!(is_fn_decl("fn guards_it() {}", "guards_it"));
        assert!(is_fn_decl("    fn guards_it() {}", "guards_it"));
        assert!(is_fn_decl("pub fn guards_it() {}", "guards_it"));
        assert!(is_fn_decl(
            "pub(crate) async fn guards_it() {}",
            "guards_it"
        ));
        assert!(!is_fn_decl("fn guards_it_extra() {}", "guards_it"));
        assert!(!is_fn_decl("let guards_it = 1;", "guards_it"));
    }

    #[test]
    fn summary_line_reports_remaining_manual_budget() {
        assert_eq!(
            summary_line(90, 89, 1, 2),
            "不变量守卫对齐：90 条（auto 89 / manual 1 / max_manual 2，剩余 1）"
        );
        assert_eq!(
            summary_line(2, 0, 2, 2),
            "不变量守卫对齐：2 条（auto 0 / manual 2 / max_manual 2，剩余 0）"
        );
    }

    #[test]
    fn id_problems_lists_duplicate_titles() {
        let data: toml::Value =
            "[[invariant]]\nid = 1\ntitle = \"x\"\n\n[[invariant]]\nid = 1\ntitle = \"y\"\n"
                .parse()
                .unwrap();
        let items: Vec<Table> = data["invariant"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_table().unwrap().clone())
            .collect();
        let problems = id_problems(&items);
        assert!(
            problems
                .iter()
                .any(|p| p.contains("id 1 重复 2 次: `x` / `y`")),
            "{problems:?}"
        );
    }

    #[test]
    fn parse_recipe_line_only_matches_definitions() {
        assert_eq!(
            parse_recipe_line("check: fmt test invariants"),
            Some((
                "check".into(),
                vec!["fmt".into(), "test".into(), "invariants".into()]
            ))
        );
        assert_eq!(parse_recipe_line("test:"), Some(("test".into(), vec![])));
        // 缩进的命令不是 recipe 定义。
        assert_eq!(parse_recipe_line("    cargo nextest"), None);
        assert_eq!(
            parse_recipe_line("check: fmt"),
            Some(("check".into(), vec!["fmt".into()]))
        );
    }
}
