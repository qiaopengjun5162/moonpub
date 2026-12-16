//! 代码内部形态门禁：把《代码整洁之道》里可机器判定的三条形态规则做成**只减不增的棘轮**。
//!
//! 与另两张表的分工：
//!   - `invariants.toml` 管「对外红线有没有守卫」
//!   - `gates.toml` 管「每道门禁怎么证明它会红」
//!   - 这张 `clean.toml` 管「代码自身形态会不会继续变差」
//!
//! 它不要求今天就拆完 900 行的 `parse_command`，只要求三条：
//!   1. 新增的超标函数一律红（不在表里就报错）；
//!   2. 已登记的历史债**实测值必须等于登记值**——涨了红，降了也红（逼你回去改表）；
//!   3. 表里指向的函数在源码中不存在就红（拆完之后不许留一笔空账）。
//!
//! 判定核心 `check(root)` 是纯函数：只依赖显式传入的 root，不碰 cwd、不碰环境，
//! 所以 `--selftest` 能用合成仓库逐项证明「破坏形态全被拒」，而不是只证明「现在能过」。
//!
//! **边界（必须写清，别把它当成「代码已经整洁了」）**：
//!   - 计数是行级启发式（花括号配平），不是 AST，也不等于 `clippy::too_many_lines`
//!     的口径；长宏、`#[derive(...)]` 里的花括号可能带偏个别函数。表里的数字只对
//!     `check-clean` 自己成立，对外引用必须说明是哪个工具量的。
//!   - 嵌套层数按花括号算，`match` / `if let` 都算一层，`?` 提前返回不算——所以它
//!     度量的是「缩进有多深」，不是认知复杂度。
//!   - 函数体里再定义的嵌套 `fn` 不单独计量，整块算进外层（与 clippy 一致）。
//!   - `#[cfg(test)]` 区间整体豁免：测试里的长断言与 `unwrap()` 是正当写法。
//!   - `--bless` 会按实测重写账面数字，等于自己给自己改账本。它的正当用途只有
//!     「刚拆完一段，把账面降下来」；新增超标函数必须手写 `why`，让评审看得见这笔债。
//!
//! 退出码：0 = 账实相符；1 = 未登记超标 / 债涨 / 债已清未销 / 条目指向不存在的函数；
//! 2 = 输入缺失或格式变了（看不懂，不是门禁红）。

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

/// 阈值刻意与 clippy 同名 lint 的默认值对齐，方便两边互相印证：
/// `too_many_lines` 默认 100；`too_many_arguments` 默认 7，这里收紧到 6。
const DEFAULT_MAX_LINES: usize = 100;
const DEFAULT_MAX_NESTING: usize = 4;
const DEFAULT_MAX_PARAMS: usize = 6;
/// 防恒绿：真的扫到这么多函数才算扫描器在工作。低于它一律当输入错误而非通过。
const DEFAULT_MIN_FUNCTIONS: usize = 1500;
const DEFAULT_SCAN: &[&str] = &["src"];
/// 签名与属性最多往前后看这么多行，超过就认为不相关（防把无关的 `{` 当函数体开头）。
const SIG_LOOKAHEAD: usize = 12;
/// `why` 短到这种程度等于没写。
const MIN_WHY_CHARS: usize = 12;

const KNOWN_TOP: &[&str] = &["limits", "debt"];
const KNOWN_LIMITS: &[&str] = &[
    "max_lines",
    "max_nesting",
    "max_params",
    "min_functions",
    "scan",
];
const KNOWN_DEBT: &[&str] = &["fn", "lines", "nesting", "params", "why"];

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
struct Limits {
    max_lines: usize,
    max_nesting: usize,
    max_params: usize,
    min_functions: usize,
    scan: Vec<String>,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_lines: DEFAULT_MAX_LINES,
            max_nesting: DEFAULT_MAX_NESTING,
            max_params: DEFAULT_MAX_PARAMS,
            min_functions: DEFAULT_MIN_FUNCTIONS,
            scan: DEFAULT_SCAN.iter().map(|s| (*s).to_string()).collect(),
        }
    }
}

/// 一个函数的实测形态。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Shape {
    lines: usize,
    nesting: usize,
    params: usize,
}

/// 三条指标的三元组顺序，全文件统一用它遍历，避免漏掉一条。
const METRICS: [(&str, usize); 3] = [("lines", 0), ("nesting", 1), ("params", 2)];

impl Shape {
    fn get(&self, idx: usize) -> usize {
        match idx {
            0 => self.lines,
            1 => self.nesting,
            _ => self.params,
        }
    }

    fn set(&mut self, idx: usize, v: usize) {
        match idx {
            0 => self.lines = v,
            1 => self.nesting = v,
            _ => self.params = v,
        }
    }

    fn limit(&self, idx: usize, l: &Limits) -> usize {
        match idx {
            0 => l.max_lines,
            1 => l.max_nesting,
            _ => l.max_params,
        }
    }

    /// 超标项 `(指标名, 实测, 上限)`；空表示达标。
    fn offenders(&self, l: &Limits) -> Vec<(&'static str, usize, usize)> {
        METRICS
            .iter()
            .filter_map(|(name, idx)| {
                let actual = self.get(*idx);
                let max = self.limit(*idx, l);
                (actual > max).then_some((*name, actual, max))
            })
            .collect()
    }
}

#[derive(Debug)]
struct Table {
    limits: Limits,
    /// `src/x.rs::name` -> 账面值（含 why）
    debt: BTreeMap<String, Debt>,
}

#[derive(Clone, Debug, Default)]
struct Debt {
    shape: Shape,
    why: String,
}

// ---------------------------------------------------------------- 配置解析

fn load_table(root: &Path) -> Result<Table, BadInput> {
    let path = root.join("clean.toml");
    let text = fs::read_to_string(&path)
        .map_err(|_| BadInput(format!("找不到 {}：门禁不能靠默认值隐身", path.display())))?;
    let data: toml::Value = text
        .parse()
        .map_err(|e| BadInput(format!("clean.toml 解析失败: {e}")))?;
    let top = data
        .as_table()
        .ok_or_else(|| BadInput("clean.toml 顶层不是表".into()))?;
    reject_unknown(top.keys().map(String::as_str), KNOWN_TOP, "clean.toml 顶层")?;

    let limits = read_limits(top)?;
    if limits.max_lines == 0 || limits.max_params == 0 || limits.max_nesting < 2 {
        return Err(BadInput(
            "阈值写成 0 或 1 会让所有函数都不超标：这不是门禁，是关掉门禁".into(),
        ));
    }

    // 允许零债，但必须显式写 `debt = []`：整个键缺失 = 表被删了，不算通过。
    let raw = match top.get("debt") {
        None => {
            return Err(BadInput(
                "clean.toml 没有 debt 条目：零债也要显式写 debt = []，不能让门禁默默失效".into(),
            ));
        }
        Some(v) => v
            .as_array()
            .ok_or_else(|| BadInput("debt 必须是数组（[[debt]] 或 debt = []）".into()))?,
    };
    let mut debt = BTreeMap::new();
    for val in raw {
        let item = val
            .as_table()
            .ok_or_else(|| BadInput("debt 条目不是表（必须是 [[debt]]）".into()))?;
        reject_unknown(item.keys().map(String::as_str), KNOWN_DEBT, "[[debt]]")?;
        let key = item
            .get("fn")
            .and_then(toml::Value::as_str)
            .ok_or_else(|| BadInput("[[debt]] 缺少 fn = \"src/x.rs::name\"".into()))?
            .to_string();
        let why = item
            .get("why")
            .and_then(toml::Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        if why.chars().count() < MIN_WHY_CHARS {
            return Err(BadInput(format!(
                "debt {key} 的 why 只有 {} 字符（下限 {MIN_WHY_CHARS}）：凭什么允许它超标要写出来",
                why.chars().count()
            )));
        }
        let mut shape = Shape::default();
        for (name, idx) in &METRICS {
            shape.set(
                *idx,
                item.get(*name)
                    .and_then(toml::Value::as_integer)
                    .map(|v| v.max(0) as usize)
                    .unwrap_or(0),
            );
        }
        if debt.insert(key.clone(), Debt { shape, why }).is_some() {
            return Err(BadInput(format!("debt {key} 重复登记")));
        }
    }
    Ok(Table { limits, debt })
}

fn read_limits(top: &toml::map::Map<String, toml::Value>) -> Result<Limits, BadInput> {
    let mut limits = Limits::default();
    let Some(l) = top.get("limits").and_then(toml::Value::as_table) else {
        return Ok(limits);
    };
    reject_unknown(l.keys().map(String::as_str), KNOWN_LIMITS, "[limits]")?;
    for (key, dst) in [
        ("max_lines", &mut limits.max_lines),
        ("max_nesting", &mut limits.max_nesting),
        ("max_params", &mut limits.max_params),
        ("min_functions", &mut limits.min_functions),
    ] {
        if let Some(v) = l.get(key).and_then(toml::Value::as_integer) {
            *dst = v.max(0) as usize;
        }
    }
    if let Some(scan) = l.get("scan").and_then(toml::Value::as_array) {
        let dirs: Vec<String> = scan
            .iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect();
        if dirs.is_empty() {
            return Err(BadInput("limits.scan 里没有任何字符串目录".into()));
        }
        limits.scan = dirs;
    }
    Ok(limits)
}

fn reject_unknown<'a>(
    keys: impl Iterator<Item = &'a str>,
    known: &[&str],
    where_: &str,
) -> Result<(), BadInput> {
    let bad: Vec<&str> = keys.filter(|k| !known.contains(k)).collect();
    if bad.is_empty() {
        return Ok(());
    }
    Err(BadInput(format!(
        "{where_} 有未知字段 {}：字段名写错会让这条登记静默失效",
        bad.join(", ")
    )))
}

// ---------------------------------------------------------------- 源码扫描

/// 一个函数定义在文件里的位置（行号 0-based）与登记用的命名空间路径。
struct Found {
    name: String,
    path: String,
    params: usize,
    open: usize,
    close: usize,
}

fn collect_rs(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            if !matches!(
                p.file_name().and_then(|n| n.to_str()),
                Some("target") | Some(".git")
            ) {
                collect_rs(&p, out);
            }
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// 把行注释、字符串与字符字面量的内容抹成空格，保留换行与字节偏移。
/// 不抹 `'{'` `'}'` 会让花括号配平被字符字面量带偏（自检专门测这一条）。
fn mask(src: &str) -> String {
    let b = src.as_bytes();
    let mut out = src.to_string();
    let mut scratch = String::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'/' && b.get(i + 1) == Some(&b'/') {
            let start = i;
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
            blank(&mut out, &mut scratch, start, i);
            continue;
        }
        if b[i] == b'r'
            && matches!(b.get(i + 1), Some(b'"') | Some(b'#'))
            && let Some(end) = raw_string_end(b, i)
        {
            blank(&mut out, &mut scratch, i, end);
            i = end;
            continue;
        }
        if b[i] == b'"' {
            let mut j = i + 1;
            while j < b.len() && b[j] != b'"' {
                if b[j] == b'\\' {
                    j += 1;
                }
                j += 1;
            }
            let end = if j < b.len() { j + 1 } else { j };
            blank(&mut out, &mut scratch, i, end);
            i = end;
            continue;
        }
        // 字符字面量：'{' / '\n' / '\''；生命周期标记 'a 找不到闭合引号，不误判
        if b[i] == b'\'' {
            let close = if b.get(i + 1) == Some(&b'\\') {
                (b.get(i + 3) == Some(&b'\'')).then_some(i + 4)
            } else {
                (b.get(i + 2) == Some(&b'\'')).then_some(i + 3)
            };
            if let Some(end) = close {
                blank(&mut out, &mut scratch, i, end);
                i = end;
                continue;
            }
        }
        i += 1;
    }
    out
}

/// `r"..."` / `r#"..."#` 的结束位置（不含）；未闭合则抹到文件末尾。
fn raw_string_end(b: &[u8], i: usize) -> Option<usize> {
    let mut hashes = 0usize;
    let mut j = i + 1;
    while matches!(b.get(j), Some(b'#')) {
        hashes += 1;
        j += 1;
    }
    if !matches!(b.get(j), Some(b'"')) {
        return None;
    }
    j += 1;
    while j < b.len() {
        if b[j] == b'"' {
            let mut h = 0usize;
            let mut k = j + 1;
            while h < hashes && matches!(b.get(k), Some(b'#')) {
                h += 1;
                k += 1;
            }
            if h == hashes {
                return Some(k);
            }
        }
        j += 1;
    }
    Some(b.len())
}

/// 把 [start, end) 里的内容换成空格：换行原样保留，非 ASCII 按其 UTF-8 字节长度
/// 铺等量空格。这样字节长度不变、调用方缓存的偏移仍然有效。
///
/// 非 ASCII 不能原样保留：注释全是中文时，遮蔽后行里还剩「说明」两个字，
/// `count_code_lines` 就把这行当代码行计数——纯中文注释的函数会虚高（真实仓库里很常见）。
fn blank(out: &mut String, scratch: &mut String, start: usize, end: usize) {
    scratch.clear();
    let end = end.min(out.len());
    for ch in out[start..end].chars() {
        if ch == '\n' {
            scratch.push('\n');
        } else if ch.is_ascii() {
            scratch.push(' ');
        } else {
            for _ in 0..ch.len_utf8() {
                scratch.push(' ');
            }
        }
    }
    out.replace_range(start..end, scratch);
}

/// 定位本行 `fn` 关键字的字节列：前后都必须是词边界，跳过空白后必须是标识符起始。
///
/// 「后跟空白」这一条不能省：`let fnum = 1;` 里的 `fn` 前面是空格，只看前边界会把它
/// 当成关键字，于是 `um` 被认成函数名——真实仓库里两处 `fnum` 就生成了两个同名 `um`，
/// 扫描器直接拒绝出表。标识符以 `fn` 开头（fnum/fnext/fnv）是很常见的写法。
fn fn_keyword_col(line: &str) -> Option<usize> {
    let b = line.as_bytes();
    let mut i = 0;
    while i + 3 <= b.len() {
        if &b[i..i + 2] == b"fn" && b[i + 2].is_ascii_whitespace() {
            let before_ok = i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_');
            let mut j = i + 2;
            while j < b.len() && b[j].is_ascii_whitespace() {
                j += 1;
            }
            if before_ok
                && b.get(j)
                    .is_some_and(|c| c.is_ascii_alphabetic() || *c == b'_')
            {
                return Some(i);
            }
        }
        i += 1;
    }
    None
}

/// 解析 `fn` 签名（可能跨行），返回函数名与参数个数（不含 self）。
fn parse_sig(lines: &[&str], li: usize, col: usize) -> (String, usize) {
    let mut buf = String::new();
    for l in lines.iter().skip(li).take(SIG_LOOKAHEAD) {
        buf.push_str(l);
        buf.push('\n');
    }
    let after = &buf[col + 2..];
    let head = after.trim_start();
    let name: String = head
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    // 泛型列表跟在函数名后面，所以要先剔掉名字再跳；直接对 `after` 跳会看到 `a<T...`。
    let Some(rest) = head.strip_prefix(&name) else {
        return (name, 0);
    };
    let Some(inner) = paren_contents(skip_generics(rest)) else {
        return (name, 0);
    };
    let mut params = 0usize;
    let mut depth = 0i32;
    let mut cur = String::new();
    for ch in inner.chars() {
        match ch {
            '<' | '(' | '[' => depth += 1,
            '>' | ')' | ']' => depth -= 1,
            ',' if depth == 0 => {
                params += is_param(&cur);
                cur.clear();
                continue;
            }
            _ => {}
        }
        cur.push(ch);
    }
    params += is_param(&cur);
    (name, params)
}

/// 跳过泛型参数列表 `<...>`，返回从第一个真实左括号开始的切片。
///
/// 不跳的话，`fn a<T: Fn(u8, u8) -> u8>(v: T, w: u8)` 会把 bound 里的
/// `Fn(u8, u8)` 当成参数表，于是这条函数被记成 0 个参数（漏报）。计数时忽略
/// 箭头 `->`，否则 bound 里的箭头会让泛型列表提前闭合。
fn skip_generics(s: &str) -> &str {
    let t = s.trim_start();
    if !t.starts_with('<') {
        return t;
    }
    let b = t.as_bytes();
    let mut depth = 0i32;
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'<' => depth += 1,
            b'>' => {
                depth -= 1;
                if depth == 0 {
                    return &t[i + 1..];
                }
            }
            b'-' if b.get(i + 1) == Some(&b'>') => i += 1,
            _ => {}
        }
        i += 1;
    }
    t
}

/// 取出第一个平衡的 `( ... )` 内部文本；没有就返回 None。
fn paren_contents(after: &str) -> Option<&str> {
    let open = after.find('(')?;
    let mut depth = 0i32;
    for (k, ch) in after.char_indices().skip(open) {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&after[open + 1..k]);
                }
            }
            _ => {}
        }
    }
    None
}

/// `self` / `&self` / `&mut self` 与空槽不算参数；`x: T` 才算。
fn is_param(raw: &str) -> usize {
    let s = raw.trim();
    usize::from(!s.is_empty() && !s.ends_with("self") && s.contains(':'))
}

/// `#[cfg(test)]` / `#[cfg(all(test, ...))]` 所辖的行区间（0-based 含头含尾）。
fn cfg_test_regions(lines: &[&str]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let t = lines[i].trim_start();
        let hit = t.starts_with("#[cfg(test") || t.starts_with("#[cfg(all(test");
        if !hit {
            i += 1;
            continue;
        }
        let Some((oj, off)) = find_next(lines, i, '{') else {
            i += 1;
            continue;
        };
        let Some(ej) = balance_close(lines, oj, off) else {
            i += 1;
            continue;
        };
        out.push((i, ej));
        i = ej + 1;
    }
    out
}

fn in_regions(regions: &[(usize, usize)], line0: usize) -> bool {
    regions.iter().any(|(a, b)| line0 >= *a && line0 <= *b)
}

/// 从第 `from` 行起找第一个 `needle`，返回 (行号, 字节列)。
fn find_next(lines: &[&str], from: usize, needle: char) -> Option<(usize, usize)> {
    for (j, line) in lines.iter().enumerate().skip(from).take(SIG_LOOKAHEAD) {
        if let Some(p) = line.find(needle) {
            return Some((j, p));
        }
    }
    None
}

/// 从 (oj, off) 的花括号开始配平，返回闭合所在行号；不配平返回 None。
fn balance_close(lines: &[&str], oj: usize, off: usize) -> Option<usize> {
    let mut depth = 0i32;
    for (j, raw) in lines.iter().enumerate().skip(oj) {
        // 起始行可能从花括号中间切入，其余行整行走。
        let s = if j == oj { &raw[off..] } else { raw };
        for ch in s.chars() {
            match ch {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(j);
                    }
                }
                _ => {}
            }
        }
    }
    None
}

/// 签名之后第一个 `{` 的位置；遇到 `;` 说明是 trait/extern 声明，返回 None。
fn open_brace(lines: &[&str], li: usize, col: usize) -> Option<(usize, usize)> {
    for (j, line) in lines.iter().enumerate().skip(li).take(SIG_LOOKAHEAD) {
        let from = if j == li { col } else { 0 };
        let tail = &line[from..];
        if let Some(p) = tail.find('{') {
            return Some((j, from + p));
        }
        if tail.contains(';') {
            return None;
        }
    }
    None
}

/// 会引入命名空间的块头关键字。方法名在不同 `impl` 里本来就允许重名，
/// 登记表不带上下文就没法定位到底是哪一个（2026-12-14 真实仓库：
/// `src/bili/cli.rs` 里 `impl Tokens` 的 `fn number` 与自由函数 `fn number` 同名）。
const BLOCK_KEYWORDS: [&str; 3] = ["impl", "mod", "trait"];

/// 取块头标签与闭合行；不是块声明返回 None。
fn block_context(lines: &[&str], i: usize) -> Option<(String, usize)> {
    let head_line = lines[i].trim_start();
    let kw = BLOCK_KEYWORDS
        .iter()
        .copied()
        .find(|k| starts_with_keyword(head_line, k))?;
    // 块头可能跨行（`impl<'a>` 单独一行），取到第一个 `{` 为止；只关心标签，取不全都无所谓。
    let mut head = String::new();
    let mut open_line = None;
    for (j, raw) in lines
        .iter()
        .enumerate()
        .skip(i)
        .take(lines.len().min(i + SIG_LOOKAHEAD) - i)
    {
        let piece = if j == i { head_line } else { raw.trim() };
        match piece.find('{') {
            Some(_) => {
                head.push_str(piece.split('{').next().unwrap_or(piece));
                open_line = Some(j);
                break;
            }
            None => {
                head.push_str(piece);
                head.push(' ');
            }
        }
    }
    let oj = open_line?;
    let off = lines[oj].find('{')?;
    let ei = balance_close(lines, oj, off)?;
    Some((block_label(kw, &head), ei))
}

/// `impl` / `mod` / `trait` 头里的命名空间标签。
fn block_label(kw: &str, head: &str) -> String {
    let body = strip_keyword(head, kw);
    if kw != "impl" {
        // `mod tests` / `trait Foo`：关键字后第一个标识符就是名字。
        return body
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .to_string();
    }
    let body = skip_generics_body(&body).trim().to_string();
    if body.contains(" for ") {
        // `Default for Config`：trait 与类型一起带上，不然两个 impl 的同名方法会撞车。
        return body.split_whitespace().collect::<Vec<_>>().join(" ");
    }
    // `impl std::collections::HashMap<K, V>` -> 最后一段类型名。
    let tail = body.split('<').next().unwrap_or("");
    tail.rsplit("::").next().unwrap_or(tail).trim().to_string()
}

/// 行首是否是给定关键字（前后都按词边界，`implementation` 不算 `impl`）。
fn starts_with_keyword(s: &str, kw: &str) -> bool {
    match s.strip_prefix(kw) {
        Some(rest) => !rest
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_'),
        None => false,
    }
}

/// 去掉可见性前缀与关键字本身，返回关键字后面的内容。
fn strip_keyword(head: &str, kw: &str) -> String {
    let mut rest = head.trim();
    // `pub` / `pub(crate)` / `pub(super)`；后一个字符不是标识符字符才算前缀。
    while let Some(t) = rest.strip_prefix("pub") {
        match t.chars().next() {
            Some(c) if c.is_ascii_alphanumeric() || c == '_' => break,
            _ => rest = t.trim_start(),
        }
        if let Some(t) = rest.strip_prefix('(') {
            rest = t.split_once(')').map_or("", |(_, x)| x).trim_start();
        }
    }
    rest.strip_prefix(kw).unwrap_or(rest).to_string()
}

/// 跳过块头自带的泛型参数列表 `impl<'a> Foo` -> `Foo`；没闭合时原样返回。
fn skip_generics_body(s: &str) -> String {
    skip_generics(s.trim_start()).to_string()
}

/// 扫描一个文件里的函数定义，带上 `impl` / `mod` / 外层函数路径。
///
/// 逐行推进而不是整块跳过函数体，这样嵌在函数里的 `fn` 也能被看到（它们确实有自己
/// 的长度和嵌套，过去被外层函数一起掩盖了）。
fn find_fns(lines: &[&str]) -> Vec<Found> {
    let mut out = Vec::new();
    let mut stack: Vec<(String, usize)> = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        while stack.last().is_some_and(|(_, close)| i > *close) {
            stack.pop();
        }
        if let Some(found) = fn_at(lines, i, &stack) {
            stack.push((found.name.clone(), found.close));
            out.push(found);
        } else if let Some((label, close)) = block_context(lines, i) {
            stack.push((label, close));
        }
        i += 1;
    }
    out
}

/// 本行是否为带函数体的定义；是则返回完整形态记录。
fn fn_at(lines: &[&str], i: usize, stack: &[(String, usize)]) -> Option<Found> {
    let col = fn_keyword_col(lines[i])?;
    let (name, params) = parse_sig(lines, i, col);
    if name.is_empty() {
        return None;
    }
    let (oi, off) = open_brace(lines, i, col)?;
    let close = balance_close(lines, oi, off)?;
    let mut path = stack
        .iter()
        .map(|(label, _)| label.as_str())
        .chain(std::iter::once(name.as_str()))
        .collect::<Vec<_>>()
        .join("::");
    if path.is_empty() {
        path = name.clone();
    }
    Some(Found {
        name,
        path,
        params,
        open: oi,
        close,
    })
}

/// 函数体内的有效代码行数（注释已被 mask 抹成空白，这里只再排除空行）。
fn count_code_lines(lines: &[&str], from: usize, to: usize) -> usize {
    lines[from..=to]
        .iter()
        .filter(|l| !l.trim().is_empty())
        .count()
}

/// 控制流关键字：只有它们带的花括号才算「嵌套一层」。
const CONTROL_KW: [&str; 6] = ["if", "else", "for", "while", "loop", "match"];

/// 函数体内部的最大控制流嵌套层数。
///
/// 只数 `if / else / for / while / loop / match`：`match` 分支的 `=> {}`、`unsafe {}`、
/// 结构体字面量和闭包体都不是认知嵌套层。把它们一起算会让「nesting 6」失去意义
/// （2026-12-14 实测：`src/main.rs::load_dotenv` 报 6 层，其中一层是 `unsafe {}`）。
/// 花括号全部入栈以保持配平，只在统计层数时过滤非控制流那层。
fn max_nesting(lines: &[&str], from: usize, to: usize) -> usize {
    let mut stack: Vec<bool> = Vec::new();
    let mut max = 0usize;
    for idx in from..=to {
        let line = lines[idx];
        let mut p = 0;
        while let Some(rel) = line[p..].find(['{', '}']) {
            let at = p + rel;
            if line.as_bytes()[at] == b'{' {
                let ctrl = is_control_open(lines, idx, at);
                stack.push(ctrl);
                max = max.max(stack.iter().filter(|ctrl| **ctrl).count());
            } else {
                stack.pop();
            }
            p = at + 1;
        }
    }
    max
}

/// 位于 `lines[idx][..at]` 的这个 `{` 是不是控制流块。
fn is_control_open(lines: &[&str], idx: usize, at: usize) -> bool {
    let before = lines[idx][..at].trim();
    // 整行到花括号之前什么都没有（rustfmt 会把多行条件的 `{` 单独放一行）：
    // 回拼上一个语句的头几行，直到碰到空行或以 `; { }` 结尾的行。
    let source = if before.is_empty() {
        stmt_above(lines, idx)
    } else {
        before.to_string()
    };
    // 只看本段最后一个语句边界之后的内容，并去掉 `A =>` 这种分支前缀。
    let head = source
        .rsplit([';', '{', '}'])
        .next()
        .unwrap_or("")
        .rsplit("=>")
        .next()
        .unwrap_or("")
        .trim();
    CONTROL_KW.iter().any(|kw| has_word(head, kw))
}

/// 第 `idx` 行之前那条语句的文本（用于花括号独占一行的写法）。
fn stmt_above(lines: &[&str], idx: usize) -> String {
    let mut acc = String::new();
    let mut back = idx;
    while back > 0 {
        back -= 1;
        let prev = lines[back].trim();
        if prev.is_empty() {
            break;
        }
        acc = format!("{prev} {acc}");
        if prev.ends_with([';', '{', '}']) {
            break;
        }
    }
    acc
}

/// 整词包含：`format!` 不算 `for`，`if_needed` 不算 `if`。
fn has_word(hay: &str, needle: &str) -> bool {
    let b = hay.as_bytes();
    let n = needle.as_bytes();
    let mut i = 0;
    while i + n.len() <= b.len() {
        if &b[i..i + n.len()] == n {
            let before_ok = i == 0 || !is_word_byte(b[i - 1]);
            let after = i + n.len();
            let after_ok = after == b.len() || !is_word_byte(b[after]);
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

/// 扫描整个仓库，返回 `相对路径::函数名` -> 形态。跳过 `#[cfg(test)]` 区间。
fn scan(root: &Path, limits: &Limits) -> Result<BTreeMap<String, Shape>, BadInput> {
    let mut files = Vec::new();
    for dir in &limits.scan {
        let full = root.join(dir);
        if !full.is_dir() {
            return Err(BadInput(format!(
                "limits.scan 里的目录不存在: {}",
                full.display()
            )));
        }
        collect_rs(&full, &mut files);
    }
    let mut out: BTreeMap<String, Shape> = BTreeMap::new();
    for f in files {
        let Ok(raw) = fs::read_to_string(&f) else {
            continue;
        };
        let masked = mask(&raw);
        let lines: Vec<&str> = masked.lines().collect();
        let regions = cfg_test_regions(&lines);
        let rel = f
            .strip_prefix(root)
            .unwrap_or(f.as_path())
            .display()
            .to_string();
        for found in find_fns(&lines) {
            if in_regions(&regions, found.open) {
                continue;
            }
            let key = format!("{rel}::{}", found.path);
            let shape = Shape {
                lines: count_code_lines(&lines, found.open, found.close),
                nesting: max_nesting(&lines, found.open, found.close),
                params: found.params,
            };
            if out.insert(key.clone(), shape).is_some() {
                return Err(BadInput(format!(
                    "{key} 在一个文件里出现多次：同名函数让登记无法定位，请改名或拆模块"
                )));
            }
        }
    }
    if out.len() < limits.min_functions {
        return Err(BadInput(format!(
            "只扫到 {} 个函数，低于下限 {}：扫描器或路径出了问题，此时的「全绿」是假的",
            out.len(),
            limits.min_functions
        )));
    }
    Ok(out)
}

// ---------------------------------------------------------------- 判定

/// 核心判定：账实对得上返回空，否则逐条列出问题。
fn check(root: &Path) -> Result<Vec<String>, BadInput> {
    let table = load_table(root)?;
    let shapes = scan(root, &table.limits)?;
    let mut problems = reconcile(&table, &shapes);
    problems.extend(header_count_problems(root, table.debt.len()));
    Ok(problems)
}

/// 表头那句 `# 历史债清单（N 笔）` 的三种读法。
enum HeaderCount {
    /// 文件里没有这一行：手写表可以不带表头，本轮不强制
    Absent,
    /// 有这一行且括号里读得出数字
    Stated(usize),
    /// 有这一行但括号里不是数字
    Malformed,
}

const HEADER_PREFIX: &str = "# 历史债清单（";

fn read_header_count(text: &str) -> HeaderCount {
    let Some(line) = text
        .lines()
        .find(|l| l.trim_start().starts_with(HEADER_PREFIX))
    else {
        return HeaderCount::Absent;
    };
    let rest = line.trim_start()[HEADER_PREFIX.len()..].trim_start();
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    match digits.parse::<usize>() {
        Ok(n) => HeaderCount::Stated(n),
        Err(_) => HeaderCount::Malformed,
    }
}

/// 表头笔数也是账面。它不是 TOML 字段，`reconcile` 看不见；而两侧各自 `--bless` 再合
/// 并时，`[[debt]]` 行数一起减、注释只留一份，表头就静默过期（2026-12-16 #449 落到
/// main 后就是 37 行 / 表头 38）。规则只有一条：带了表头就必须等于在册行数。
fn header_disagreement(header: &HeaderCount, rows: usize) -> Option<String> {
    match header {
        HeaderCount::Absent => None,
        HeaderCount::Stated(n) if *n == rows => None,
        HeaderCount::Stated(n) => Some(format!(
            "clean.toml 表头写 {n} 笔、在册 [[debt]] {rows} 行：两份各自 --bless 的账本合并后表头会过期，\
             跑 `./scripts/check-clean.sh --bless` 同步"
        )),
        HeaderCount::Malformed => Some(
            "clean.toml 有 `# 历史债清单（` 表头但括号里不是数字：读不出笔数的表头等于没有表头"
                .to_string(),
        ),
    }
}

fn header_count_problems(root: &Path, rows: usize) -> Vec<String> {
    // 缺文件 / 读不到由 load_table 报，这里不重复报一次。
    let Ok(text) = fs::read_to_string(root.join("clean.toml")) else {
        return Vec::new();
    };
    header_disagreement(&read_header_count(&text), rows)
        .into_iter()
        .collect()
}

fn reconcile(table: &Table, shapes: &BTreeMap<String, Shape>) -> Vec<String> {
    let mut problems = Vec::new();
    for (key, shape) in shapes {
        let Some(debt) = table.debt.get(key) else {
            for (metric, actual, max) in shape.offenders(&table.limits) {
                problems.push(format!(
                    "{key} 的 {metric} = {actual} 超过上限 {max}，且未登记 clean.toml"
                ));
            }
            continue;
        };
        audit_one(&table.limits, key, shape, &debt.shape, &mut problems);
    }
    for key in table.debt.keys() {
        if !shapes.contains_key(key) {
            problems.push(format!(
                "[[debt]] 登记的 {key} 在源码里不存在：已改名/删除/移进测试就该销账"
            ));
        }
    }
    problems
}

fn audit_one(limits: &Limits, key: &str, actual: &Shape, booked: &Shape, out: &mut Vec<String>) {
    for (name, idx) in &METRICS {
        let (a, b, max) = (
            actual.get(*idx),
            booked.get(*idx),
            actual.limit(*idx, limits),
        );
        if a > max && b == 0 {
            out.push(format!(
                "{key} 的 {name} = {a} 超过上限 {max}，但 [[debt]] 没登记这一项"
            ));
        } else if b > 0 && b != a {
            let direction = if a > b { "涨了" } else { "降了" };
            out.push(format!(
                "{key} 的 {name} 账面 {b}、实测 {a}（{direction}）：\
                 涨了必须继续拆，降了必须同步把账面改小"
            ));
        } else if b > 0 && a <= max {
            out.push(format!(
                "{key} 的 {name} 实测 {a} 已在上限 {max} 内：这笔债清了，删掉该登记"
            ));
        }
    }
}

// ---------------------------------------------------------------- 格式化输出

/// 生成整张 clean.toml。只写实际超标的指标，按 key 排序，输出稳定可 diff。
///
/// 顺序很关键：零债时的 `debt = []` 是顶层标量，必须写在 `[limits]` 表头**之前**；
/// 写在其后会被 TOML 归入 `[limits]`，下一轮加载就报「未知字段」——门禁拒掉自己
/// 生成的表。bless_roundtrip_selftest 就是钉这一条的。
fn render_table(shapes: &BTreeMap<String, Shape>, limits: &Limits, old: &Table) -> String {
    let over: Vec<(&String, &Shape)> = shapes
        .iter()
        .filter(|(_, s)| !s.offenders(limits).is_empty())
        .collect();
    let mut out = String::new();
    if over.is_empty() {
        // 拆到零债是好事，但不能把表整个删掉：显式写一行零债，新增超标函数时仍会红。
        out.push_str(
            "# 当前零债：生产代码里没有任何函数超过下面的阈值。\n\
             # 新增超标函数时门禁会红；确要留债就在末尾加 [[debt]] 并写 why。\n\
             debt = []\n\n",
        );
    }
    out.push_str(&render_limits(limits));
    if over.is_empty() {
        return out;
    }
    out.push_str(&format!(
        "\n# 历史债清单（{} 笔）。数字由 `./scripts/check-clean.sh --bless` 写入，不是手抄：\n\
         # 实测不等于账面就会红，所以这张表只会随重构往下减。\n\
         # 新增一笔必须改写 why，说明为什么允许它存在。\n",
        over.len()
    ));
    for (key, shape) in over {
        let why = old.debt.get(key).map(|d| d.why.clone()).unwrap_or_else(|| {
            "历史债：本轮登记时未逐条评估，下次改到它先拆或补具体理由".to_string()
        });
        out.push_str("\n[[debt]]\n");
        out.push_str(&format!("fn = \"{}\"\n", escape_toml(key)));
        for (metric, actual, _) in shape.offenders(limits) {
            out.push_str(&format!("{metric} = {actual}\n"));
        }
        out.push_str(&format!("why = \"{}\"\n", escape_toml(&why)));
    }
    out
}

fn escape_toml(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

/// 超标函数个数。三处消费者（表格注释、bless 输出、通过时的摘要）共用一个算法，
/// 避免各自算出不同的「债务笔数」。
fn over_count(shapes: &BTreeMap<String, Shape>, limits: &Limits) -> usize {
    shapes
        .values()
        .filter(|s| !s.offenders(limits).is_empty())
        .count()
}

fn render_limits(limits: &Limits) -> String {
    let scan: Vec<String> = limits.scan.iter().map(|s| format!("\"{s}\"")).collect();
    format!(
        "# 阈值口径见 src/bin/check-clean.rs 顶部注释：行级花括号配平，不等于 clippy 的计数。\n\
         # 只扫生产代码，#[cfg(test)] 区间豁免。\n\
         [limits]\n\
         max_lines = {}\n\
         max_nesting = {}\n\
         max_params = {}\n\
         min_functions = {}\n\
         scan = [{}]\n",
        limits.max_lines,
        limits.max_nesting,
        limits.max_params,
        limits.min_functions,
        scan.join(", ")
    )
}

// ---------------------------------------------------------------- selftest

/// 合成仓库的一个场景。`should_pass` 两侧都测：只测「坏的要红」不能证明检查器
/// 不是恒红，只测「好的要绿」不能证明它不是恒绿。
struct Case {
    name: &'static str,
    should_pass: bool,
    files: Vec<(String, String)>,
}

const SYN_LIMITS: &str =
    "[limits]\nmax_lines = 6\nmax_nesting = 2\nmax_params = 2\nmin_functions = 1\n";

/// `big` 有 9 行代码（超过 max_lines=6），`small` 达标。
const SYN_SRC: &str = "fn big() {\n    let a = 1;\n    let b = 2;\n    let c = 3;\n    let d = 4;\n    let e = 5;\n    let f = 6;\n    let g = 7;\n}\n\nfn small() {\n    let x = 1;\n}\n";

/// 完全达标的源码，用来测「零债且干净」必须放行，否则一个恒红的检查器
/// 看起来也是「拒绝一切」，与真正在工作难以区分。
const SYN_CLEAN: &str = "fn ok() {\n    let x = 1;\n}\n";

/// 零债的合法写法：`debt = []` 是顶层标量，必须在 `[limits]` 表头之前。
/// 写在后面会被 TOML 归入 `[limits]`，夹具本身就会错——往返自测刚抓过一次。
fn zero_debt() -> String {
    format!("debt = []\n{SYN_LIMITS}")
}

fn debt_table(edit: fn(&mut String)) -> String {
    let mut s = SYN_LIMITS.to_string();
    s.push_str("\n[[debt]]\nfn = \"src/a.rs::big\"\nlines = 9\nwhy = \"合成仓库的历史债，用来验证账实相符会放行\"\n");
    edit(&mut s);
    s
}

/// 夹具的默认源码就是 `SYN_SRC`，一个场景只需给表。
fn mk_case(name: &'static str, should_pass: bool, table: String) -> Case {
    Case {
        name,
        should_pass,
        files: vec![
            ("clean.toml".into(), table),
            ("src/a.rs".into(), SYN_SRC.to_string()),
        ],
    }
}

/// 表头笔数的场景单独成组：`cases()` 本来就贴着行数上限，新判据加在这里，
/// 免得「加一条场景」先变成「拆一次函数」。
fn header_cases() -> Vec<Case> {
    vec![
        mk_case(
            "表头笔数比在册行数多（两份各自 bless 的账本合并）",
            false,
            debt_table(|s| *s = format!("{HEADER_PREFIX}2 笔）。表头数字由 --bless 写入\n{s}")),
        ),
        mk_case(
            "表头笔数与在册行数一致",
            true,
            debt_table(|s| *s = format!("{HEADER_PREFIX}1 笔）。表头数字由 --bless 写入\n{s}")),
        ),
        mk_case(
            "表头括号里不是数字（读不出笔数的表头等于没有）",
            false,
            debt_table(|s| *s = format!("{HEADER_PREFIX}N 笔）\n{s}")),
        ),
    ]
}

fn cases() -> Vec<Case> {
    let mk = mk_case;
    let mut out = vec![
        mk("账面与实测相符", true, debt_table(|_| {})),
        mk(
            "债涨了（账面 4，实测 9）",
            false,
            debt_table(|s| *s = s.replace("lines = 9", "lines = 4")),
        ),
        mk(
            "债降了未同步（账面 40，实测 9）",
            false,
            debt_table(|s| *s = s.replace("lines = 9", "lines = 40")),
        ),
        mk(
            "登记指向不存在的函数",
            false,
            debt_table(|s| *s = s.replace("src/a.rs::big", "src/a.rs::gone")),
        ),
        mk(
            "超标函数没登记（显式 debt = [] 也拦得住）",
            false,
            zero_debt(),
        ),
        Case {
            name: "零债且真的达标（证明门禁不是恒红）",
            should_pass: true,
            files: vec![
                ("clean.toml".into(), zero_debt()),
                ("src/a.rs".into(), SYN_CLEAN.to_string()),
            ],
        },
        mk(
            "登记了已达标的指标",
            false,
            SYN_LIMITS.to_string()
                + "\n[[debt]]\nfn = \"src/a.rs::small\"\nlines = 3\nwhy = \"这条登记指向一个本来就没超标的函数\"\n",
        ),
        mk(
            "why 太短",
            false,
            debt_table(|s| {
                *s = s.replace(
                    "why = \"合成仓库的历史债，用来验证账实相符会放行\"",
                    "why = \"短\"",
                )
            }),
        ),
        mk(
            "未知字段（fn 写成 name）",
            false,
            debt_table(|s| *s = s.replace("fn = \"src/a.rs::big\"", "name = \"src/a.rs::big\"")),
        ),
        mk(
            "阈值写成 0（等于关掉门禁）",
            false,
            debt_table(|s| *s = s.replace("max_lines = 6", "max_lines = 0")),
        ),
        mk(
            "扫到的函数数低于下限（防恒绿）",
            false,
            debt_table(|s| *s = s.replace("min_functions = 1", "min_functions = 99999")),
        ),
        mk(
            "debt 键整个缺失（表被删不算通过）",
            false,
            SYN_LIMITS.to_string(),
        ),
        Case {
            name: "缺 clean.toml（门禁不能靠默认值隐身）",
            should_pass: false,
            files: vec![("src/a.rs".into(), SYN_SRC.to_string())],
        },
        mk(
            "scan 目录不存在（防扫错地方导致恒绿）",
            false,
            debt_table(|s| {
                *s = s.replace("min_functions = 1", "min_functions = 1\nscan = [\"nope\"]")
            }),
        ),
    ];
    out.extend(header_cases());
    out
}

/// 花括号计数器的反向自测：字符字面量里的 `{` `}` 必须被 mask 掉，
/// 否则函数体会在 `let b = '}';` 处提前闭合，行数从 11 掉到 3。
fn brace_counter_selftest(tmp: &Path, failed: &mut usize) {
    let dir = tmp.join("brace");
    fs::create_dir_all(dir.join("src")).expect("create brace dir");
    fs::write(
        dir.join("src/a.rs"),
        "fn big() {\n    let a = '{';\n    let b = '}';\n    let c = '{';\n    let d = 4;\n    let e = 5;\n    let f = 6;\n    let g = 7;\n    let h = 8;\n    let i = 9;\n}\n",
    )
    .expect("write brace src");
    let limits = Limits {
        min_functions: 1,
        ..Limits::default()
    };
    let shapes = scan(&dir, &limits).unwrap_or_default();
    let got = shapes.get("src/a.rs::big").map(|s| s.lines);
    let nesting = shapes.get("src/a.rs::big").map(|s| s.nesting);
    let ok = got == Some(11) && nesting == Some(0);
    println!(
        "  {} 字符字面量不参与配平（测得 lines={got:?} nesting={nesting:?}，应为 11/0）",
        if ok { "OK " } else { "BAD" }
    );
    if !ok {
        *failed += 1;
    }
}

/// cfg(test) 豁免的反向自测：测试里的长函数不得进表，生产里的必须进。
fn cfg_test_selftest(tmp: &Path, failed: &mut usize) {
    let dir = tmp.join("cfgtest");
    fs::create_dir_all(dir.join("src")).expect("create cfgtest dir");
    fs::write(
        dir.join("src/a.rs"),
        "fn prod() {\n    let a = 1;\n    let b = 2;\n    let c = 3;\n    let d = 4;\n    let e = 5;\n    let f = 6;\n    let g = 7;\n}\n\n#[cfg(test)]\nmod tests {\n    fn in_test() {\n        let a = 1;\n        let b = 2;\n        let c = 3;\n        let d = 4;\n        let e = 5;\n        let f = 6;\n        let g = 7;\n    }\n}\n",
    )
    .expect("write cfgtest src");
    let limits = Limits {
        min_functions: 1,
        ..Limits::default()
    };
    let shapes = scan(&dir, &limits).unwrap_or_default();
    let ok = shapes.contains_key("src/a.rs::prod") && !shapes.contains_key("src/a.rs::in_test");
    println!(
        "  {} #[cfg(test)] 区间豁免（prod 在表={}，in_test 不在表={}）",
        if ok { "OK " } else { "BAD" },
        shapes.contains_key("src/a.rs::prod"),
        !shapes.contains_key("src/a.rs::in_test")
    );
    if !ok {
        *failed += 1;
    }
}

/// bless 往返自测：把生成的表写回去再检查，必须能加载且账实相符。
/// 两个方向都测（有债 / 零债），零债那条就是钉 `debt = []` 不能被写进 `[limits]` 的。
fn bless_roundtrip_selftest(tmp: &Path, failed: &mut usize) {
    let empty_old = Table {
        limits: Limits::default(),
        debt: BTreeMap::new(),
    };
    for (label, src) in [("有债", SYN_SRC), ("零债", SYN_CLEAN)] {
        let dir = tmp.join(format!("bless-{}", label));
        fs::create_dir_all(dir.join("src")).expect("create bless dir");
        fs::write(dir.join("src/a.rs"), src).expect("write bless src");
        fs::write(dir.join("clean.toml"), zero_debt()).expect("write bless table");
        let table = match load_table(&dir) {
            Ok(t) => t,
            Err(e) => {
                println!("  BAD {label}往返：初始表就加载失败 {e}");
                *failed += 1;
                continue;
            }
        };
        let shapes = scan(&dir, &table.limits).expect("scan synthetic");
        let text = render_table(&shapes, &table.limits, &empty_old);
        fs::write(dir.join("clean.toml"), &text).expect("write blessed");
        let ok = match check(&dir) {
            Ok(p) => p.is_empty(),
            Err(e) => {
                println!("  BAD {label}往返：门禁拒了自己生成的表 — {e}");
                *failed += 1;
                continue;
            }
        };
        println!(
            "  {} {label}往返：生成的表能加载且账实相符",
            if ok { "OK " } else { "BAD" }
        );
        if !ok {
            *failed += 1;
        }
    }
}

fn run_selftest() -> i32 {
    let tmp = match tempfile::tempdir() {
        Ok(d) => d,
        Err(e) => {
            eprintln!("无法创建临时目录: {e}");
            return 2;
        }
    };
    let mut failed = 0usize;
    let all = cases();
    for (i, case) in all.iter().enumerate() {
        let dir = tmp.path().join(format!("case{i}"));
        fs::create_dir_all(dir.join("src")).expect("create src dir");
        for (name, content) in &case.files {
            fs::write(dir.join(name), content).expect("write case file");
        }
        // 门禁红（problems 非空）与输入错误（BadInput，exit 2）都算「被拒绝」。
        let (rejected, detail) = match check(&dir) {
            Ok(problems) => (!problems.is_empty(), format!("{problems:?}")),
            Err(e) => (true, format!("BadInput: {e}")),
        };
        let ok = rejected == !case.should_pass;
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
    brace_counter_selftest(tmp.path(), &mut failed);
    cfg_test_selftest(tmp.path(), &mut failed);
    bless_roundtrip_selftest(tmp.path(), &mut failed);
    if failed > 0 {
        println!("自测失败：{failed} 个场景未按预期反应");
        return 1;
    }
    println!(
        "自测通过：{} 个对账场景 + 2 个计数器反向场景全部按预期反应",
        all.len()
    );
    0
}

// ---------------------------------------------------------------- main

const USAGE: &str = "用法: check-clean [--selftest | --bless | --root DIR]";

fn resolve_root(args: &[String]) -> Result<PathBuf, String> {
    if let Some(bad) = args
        .iter()
        .find(|a| !matches!(a.as_str(), "--selftest" | "--bless" | "--root"))
    {
        // --root 的值是位置参数，不是 flag
        if !args.iter().any(|a| a == "--root") || !args.contains(bad) {
            return Err(format!("未知参数 {bad}"));
        }
    }
    Ok(match args.iter().position(|a| a == "--root") {
        Some(p) => match args.get(p + 1) {
            Some(v) => PathBuf::from(v),
            None => return Err("--root 需要一个目录参数".into()),
        },
        None => std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
    })
}

fn main() {
    let argv: Vec<String> = std::env::args().collect();
    let args = &argv[1..];
    if args.iter().any(|a| a == "--selftest") {
        std::process::exit(run_selftest());
    }
    let root = match resolve_root(args) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("{e}\n{USAGE}");
            std::process::exit(2);
        }
    };
    let code = if args.iter().any(|a| a == "--bless") {
        bless(&root)
    } else {
        verdict(&root)
    };
    std::process::exit(code);
}

fn verdict(root: &Path) -> i32 {
    match check(root) {
        Err(BadInput(msg)) => {
            eprintln!("输入错误: {msg}");
            2
        }
        Ok(problems) if !problems.is_empty() => {
            println!("代码形态预算超支（{} 处）：", problems.len());
            for p in problems {
                println!("  - {p}");
            }
            println!(
                "\n处置：继续拆函数；确要留债就在 clean.toml 加 [[debt]] 并写 why，让评审看得见。"
            );
            1
        }
        Ok(_) => match report_ok(root) {
            Ok(line) => {
                println!("{line}");
                0
            }
            Err(BadInput(msg)) => {
                eprintln!("输入错误: {msg}");
                2
            }
        },
    }
}

fn report_ok(root: &Path) -> Result<String, BadInput> {
    let table = load_table(root)?;
    let shapes = scan(root, &table.limits)?;
    let booked = over_count(&shapes, &table.limits);
    Ok(format!(
        "代码形态在预算内：{} 个生产函数，阈值 lines<={} nesting<={} params<={}，在册历史债 {booked} 笔",
        shapes.len(),
        table.limits.max_lines,
        table.limits.max_nesting,
        table.limits.max_params
    ))
}

fn bless(root: &Path) -> i32 {
    let table = match load_table(root) {
        Ok(t) => t,
        Err(BadInput(msg)) => {
            eprintln!("输入错误: {msg}");
            return 2;
        }
    };
    let shapes = match scan(root, &table.limits) {
        Ok(s) => s,
        Err(BadInput(msg)) => {
            eprintln!("输入错误: {msg}");
            return 2;
        }
    };
    let text = render_table(&shapes, &table.limits, &table);
    match fs::write(root.join("clean.toml"), text) {
        Ok(()) => {
            println!(
                "已按实测重写 clean.toml：{} 笔在册超标，{} 个生产函数",
                over_count(&shapes, &table.limits),
                shapes.len()
            );
            0
        }
        Err(e) => {
            eprintln!("写 clean.toml 失败: {e}");
            2
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shapes_of(src: &str) -> BTreeMap<String, Shape> {
        let dir = tempfile::tempdir().expect("tmpdir");
        fs::write(dir.path().join("src.rs"), src).expect("write");
        let masked = mask(&fs::read_to_string(dir.path().join("src.rs")).expect("read"));
        let lines: Vec<&str> = masked.lines().collect();
        let mut out = BTreeMap::new();
        for f in find_fns(&lines) {
            out.insert(
                f.path.clone(),
                Shape {
                    lines: count_code_lines(&lines, f.open, f.close),
                    nesting: max_nesting(&lines, f.open, f.close),
                    params: f.params,
                },
            );
        }
        out
    }

    #[test]
    fn identifier_starting_with_fn_is_not_a_definition() {
        // 2026-12-14 实际踩到：src/photo_article.rs 里两处 `let fnum = ...` 被当成
        // 两个同名 `fn um`，扫描器直接拒绝生成表。名字以 fn 开头的局部变量很常见。
        let s = shapes_of("fn a() {\n    let fnum = 1;\n    let fnext = 2;\n}\n");
        assert_eq!(
            s.len(),
            1,
            "只该认出 a，得到 {:?}",
            s.keys().collect::<Vec<_>>()
        );
        assert!(!s.contains_key("um") && !s.contains_key("ext"));
    }

    #[test]
    fn comment_only_lines_are_not_counted() {
        let s = shapes_of("fn a() {\n    // note\n    // note\n    let x = 1;\n}\n");
        assert_eq!(s["a"].lines, 3, "两行注释不该进账");
    }

    #[test]
    fn chinese_comment_lines_are_not_counted() {
        // 本项目注释主要是中文：遮蔽时若原样保留非 ASCII，这两行会继续被算成代码行，
        // 函数长度整体虚高。这条钉住 blank() 的字节等长铺空格。
        let s = shapes_of(
            "fn a() {\n    /// 中文文档注释一行\n    // 又一个中文注释\n    let x = 1;\n}\n",
        );
        assert_eq!(s["a"].lines, 3, "中文注释行不该进账，得到 {:?}", s["a"]);
    }

    #[test]
    fn string_braces_do_not_break_balancing() {
        let s = shapes_of("fn a() {\n    let x = \"} } }\";\n    let y = 2;\n}\nfn b() {}\n");
        assert_eq!(s["a"].lines, 4);
        assert!(s.contains_key("b"), "被字符串带偏后就找不到 b 了");
    }

    #[test]
    fn raw_string_braces_do_not_break_balancing() {
        let s =
            shapes_of("fn a() {\n    let h = r#\"<i>{{{{</i>\"#;\n    let y = 2;\n}\nfn b() {}\n");
        assert_eq!(s["a"].lines, 4);
        assert!(s.contains_key("b"));
    }

    #[test]
    fn char_literal_braces_do_not_break_balancing() {
        let s = shapes_of(
            "fn a() {\n    let l = '{';\n    let r = '}';\n    let y = 4;\n}\nfn b() {}\n",
        );
        assert_eq!(s["a"].lines, 5);
        assert!(s.contains_key("b"));
    }

    #[test]
    fn lifetimes_are_not_char_literals() {
        let s = shapes_of("fn a<'x>(v: &'x str) -> &'x str {\n    v\n}\n");
        assert_eq!(s["a"].lines, 3);
        assert_eq!(s["a"].params, 1);
    }

    #[test]
    fn self_is_not_a_param() {
        assert_eq!(shapes_of("fn a(&self, x: u8) {}\n")["a"].params, 1);
        assert_eq!(shapes_of("fn a(&mut self) {}\n")["a"].params, 0);
        assert_eq!(shapes_of("fn a() {}\n")["a"].params, 0);
    }

    #[test]
    fn generic_commas_do_not_count_as_params() {
        let s = shapes_of("fn a<T: Fn(u8, u8) -> u8>(v: T, w: u8) {}\n");
        assert_eq!(s["a"].params, 2, "泛型里的逗号不能算参数");
    }

    #[test]
    fn nested_depth_counts_control_flow_only() {
        let s = shapes_of("fn a() { if x { match y { Z { if w { q(); } } } } }\n");
        // if + match + if = 3；`Z {` 是数据字面量，不算一层。
        assert_eq!(s["a"].nesting, 3, "每条控制流都要算进去，得到 {:?}", s["a"]);
    }

    #[test]
    fn match_arm_block_is_not_a_nesting_level() {
        let s = shapes_of(
            "fn a() {\n    match x {\n        A => {\n            if y {}\n        }\n    }\n}\n",
        );
        assert_eq!(
            s["a"].nesting, 2,
            "match 分支的 `=> {{}}` 不算层：match + if = 2"
        );
    }

    #[test]
    fn multiline_condition_with_brace_on_own_line_counts() {
        // rustfmt 对长条件会把 `{` 单独放一行，不回拼语句头就会漏算整块。
        let s = shapes_of("fn a() {\n    if x\n        && y\n    {\n        z();\n    }\n}\n");
        assert_eq!(s["a"].nesting, 1, "得到 {:?}", s["a"]);
    }

    #[test]
    fn unsafe_and_closure_blocks_are_not_nesting() {
        let s = shapes_of(
            "fn a() {\n    let c = || {\n        unsafe {\n            for i in 0..3 {\n                if x {}\n            }\n        }\n    };\n}\n",
        );
        assert_eq!(s["a"].nesting, 2, "只有 for + if 算层，得到 {:?}", s["a"]);
    }

    #[test]
    fn trait_declarations_are_not_functions() {
        let s = shapes_of("trait T { fn decl(&self) -> u32; }\nfn real() {}\n");
        assert!(!s.contains_key("decl"), "只有签名没有函数体，不该进表");
        assert!(s.contains_key("real"));
    }

    #[test]
    fn fn_mentioned_in_comment_is_not_a_definition() {
        let s = shapes_of("fn a() {}\n// fn fake() { not counted }\n");
        assert_eq!(s.len(), 1, "注释被 mask 后才比较，不该识别出 fake");
        assert!(!s.contains_key("fake"));
    }

    #[test]
    fn offenders_reports_all_three_metrics() {
        let l = Limits {
            max_lines: 2,
            max_nesting: 0,
            max_params: 0,
            min_functions: 1,
            scan: vec!["src".into()],
        };
        // 三行体：lines 超 max_lines=2，if 嵌套超 max_nesting=0，一个参数超 max_params=0。
        let s = shapes_of("fn a(x: u8) {\n    if y {\n        z();\n    }\n}\n");
        let got: Vec<&str> = s["a"].offenders(&l).iter().map(|(n, ..)| *n).collect();
        assert_eq!(
            got,
            vec!["lines", "nesting", "params"],
            "三条指标都得能被报出来"
        );
    }

    #[test]
    fn reconcile_flags_growth_and_clears_nothing_silently() {
        let mut shapes = BTreeMap::new();
        shapes.insert(
            "src/a.rs::f".to_string(),
            Shape {
                lines: 200,
                nesting: 9,
                params: 9,
            },
        );
        let table = Table {
            limits: Limits::default(),
            debt: BTreeMap::from([(
                "src/a.rs::f".to_string(),
                Debt {
                    shape: Shape {
                        lines: 150,
                        ..Shape::default()
                    },
                    why: "账面比实测小，必须报债涨".to_string(),
                },
            )]),
        };
        let problems = reconcile(&table, &shapes);
        assert_eq!(
            problems.len(),
            3,
            "lines 涨 + nesting/params 未登记，共 3 条"
        );
    }

    #[test]
    fn bless_output_is_byte_stable() {
        let mut shapes = BTreeMap::new();
        shapes.insert(
            "src/a.rs::f".to_string(),
            Shape {
                lines: 200,
                nesting: 0,
                params: 7,
            },
        );
        let l = Limits::default();
        let old = Table {
            limits: l.clone(),
            debt: BTreeMap::new(),
        };
        let once = render_table(&shapes, &l, &old);
        let twice = render_table(&shapes, &l, &old);
        assert_eq!(
            once, twice,
            "同样的输入必须产出同样的文本，否则 --bless 会制造无意义 diff"
        );
        assert!(once.contains("lines = 200") && once.contains("params = 7"));
        // 必须是独立字段行：`max_nesting = 4` 里也含子串 "nesting ="，子串断言会假败。
        assert!(
            !once.lines().any(|l| l.starts_with("nesting = ")),
            "没超标的指标不该写进表"
        );
    }

    #[test]
    fn ledger_header_count_must_equal_row_count() {
        // 表头不是 TOML 字段，reconcile 看不见它；两侧各自 --bless 再合并就会留下
        // 「37 行 / 表头 38」这种自述过期的账本（#449 落到 main 后就是这样）。
        let ok = format!("{HEADER_PREFIX}1 笔）\n{SYN_LIMITS}");
        assert!(header_disagreement(&read_header_count(&ok), 1).is_none());
        let stale = format!("{HEADER_PREFIX}38 笔）\n{SYN_LIMITS}");
        let msg = header_disagreement(&read_header_count(&stale), 37).expect("表头过期必须红");
        assert!(
            msg.contains("表头写 38 笔") && msg.contains("37 行"),
            "消息要把两个数都打出来：{msg}"
        );
    }

    #[test]
    fn ledger_header_absent_is_allowed_but_malformed_is_not() {
        // 手写表可以不带表头（本轮不新增强制字段），但带了就必须读得出数字。
        assert!(matches!(read_header_count(SYN_LIMITS), HeaderCount::Absent));
        assert!(matches!(
            read_header_count(&format!("{HEADER_PREFIX}N 笔）")),
            HeaderCount::Malformed
        ));
        assert!(header_disagreement(&HeaderCount::Absent, 9).is_none());
        assert!(header_disagreement(&HeaderCount::Malformed, 9).is_some());
    }

    /// 把 `--selftest` 接进 nextest。`Justfile` 的 `clean` 只调 `./scripts/check-clean.sh`（不带
    /// `--selftest`），所以此前把 `check()` 换成恒空返回，17 个合成场景一个都不会跑，
    /// 而门禁看起来仍是「全绿」—— 8 个存活变异体（`check` / `header_count_problems` /
    /// `cases` / `header_cases` 被换成常量）全部指向这一个原因。
    #[test]
    fn selftest_scenarios_are_wired_and_actually_reach_check() {
        let headers = header_cases();
        assert!(
            !headers.is_empty(),
            "表头场景整组为空：删掉它们不会有人发现，而它们钉的正是本轮修的失效"
        );
        assert!(
            headers.iter().any(|c| c.should_pass) && headers.iter().any(|c| !c.should_pass),
            "表头场景必须同时有「该放行」与「该拒绝」两侧，否则等于只测一半"
        );
        let all = cases();
        for want in &headers {
            assert!(
                all.iter().any(|c| c.name == want.name),
                "cases() 没把表头场景接进去：{}",
                want.name
            );
        }
        // 这一句才是主体：把 `check()` 改成恒空或恒非空，`run_selftest()` 就会返回 1。
        assert_eq!(
            run_selftest(),
            0,
            "合成仓库自测有场景未按预期反应（单独跑 `./scripts/check-clean.sh --selftest` 看是哪条）"
        );
    }
}
