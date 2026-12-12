//! 真机证据 vs xhs 代码新鲜度判定器（scripts/xhs-evidence.sh 的 Rust 正统实现）。
//!
//! 2026-12-11 犯过的两个错，这条 checker 各管一个：
//!   ① 把 19:28 的过程截图当成 19:47 那次修复的证据 → 比对 mtime。
//!   ② 只看「有一张新截图」就宣布整张表有效 → 逐篇比对，结论落在每一个 note-* 上。
//!
//! 判据（机械的，不做解释）：
//!   合规包里每个 note-* 目录，都要有 publish-log/<note>.<png|jpg|jpeg>，
//!   且 mtime >= 最后一次改动 xhs 源码的提交时间。
//!   note-01.diag.png 这类过程截图不算发布证据（名字不是 <note>.<ext> 就不算）。
//!
//! 为什么是 Rust：原 shell 版用 `stat` 取 epoch，GNU 的 `stat -f` 语义是查文件系统
//! （多行文本、退出码 0），BSD 的才是 mtime，于是 Mac 绿 / Ubuntu 红。这里改用
//! `std::fs::metadata().modified()`，跨平台读同一个 SystemTime，方言坑从根上消失。
//!
//! 两个正交判据，别混为一谈（2026-12-12 三处记录互相矛盾的根因就是把它们当成一个）：
//!   - `published`：哪几篇发过？只看 publish-log/<note>.png 在不在，不依赖 git，
//!     能在 Obsidian 归档目录跑。发布是历史事实，不因后来改代码而变「没发过」。
//!   - `check`：这些证据还覆盖当前实现吗？逐篇比 mtime 与最后一次 xhs 代码改动。
//!
//! check 退出码：0 新鲜 / 1 过期 / 2 用法错 / 3 证据缺失。
//! published 退出码：0 有发布证据 / 4 无 / 2 用法错。
//! 它不判断「哪个结论还算有效」——平台事实不会因提交失效，被取代的是我们的实现；
//! 这条分类得人来做，checker 只报时间与覆盖。

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::UNIX_EPOCH;

const CODE_GLOB: &str = "src/xhs*.rs";
const EXIT_FRESH: i32 = 0;
const EXIT_STALE: i32 = 1;
const EXIT_USAGE: i32 = 2;
const EXIT_MISSING: i32 = 3;
/// `published` 专用：没有任何发布截图证据（是事实结论，不是用法错）。
const EXIT_NO_PUBLISH: i32 = 4;

/// 判定结果：结论(exit) + 报告(stdout) + 诊断(stderr) 分开，便于 selftest 精确断言。
struct EvalResult {
    code: i32,
    out: String,
    err: String,
}

/// 一篇的发布事实：id + 证据文件名 + 截图 mtime（仅展示，不参与 check 的新鲜度判定）。
struct PublishedEntry {
    note: String,
    shot: String,
    mtime: i64,
    /// 有截图但顶层没有对应 note-* 目录——证据与篇目不一致，如实标注。
    orphan: bool,
}

/// 跨平台读文件 mtime 的 epoch 秒。std 的 modified() 在 POSIX/Windows 上语义一致。
fn mtime_of(path: &Path) -> Option<i64> {
    let modified = fs::metadata(path).ok()?.modified().ok()?;
    let secs = modified.duration_since(UNIX_EPOCH).ok()?.as_secs();
    i64::try_from(secs).ok()
}

/// epoch 秒 → 本地 ISO "YYYY-MM-DDTHH:MM:SS"。只用于报告展示，不参与判定。
/// localtime_r(POSIX) / localtime_s(Windows) 参数顺序与返回值不同，差异收在这一处。
fn fmt_time(epoch: i64) -> String {
    let t = epoch as libc::time_t;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    #[cfg(not(windows))]
    let ok = !unsafe { libc::localtime_r(&t, &mut tm) }.is_null();
    #[cfg(windows)]
    let ok = unsafe { libc::localtime_s(&mut tm, &t) } == 0;
    if !ok {
        return format!("<invalid-time:{epoch}>");
    }
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min,
        tm.tm_sec
    )
}

/// 人类可读的差距，用于解释「早了多久」而不是只说「早了」。
fn fmt_gap(secs: i64) -> String {
    let d = secs / 86_400;
    let h = (secs % 86_400) / 3_600;
    let m = (secs % 3_600) / 60;
    if d > 0 {
        format!("{d}天{h}小时")
    } else if h > 0 {
        format!("{h}小时{m}分")
    } else {
        format!("{m}分")
    }
}

/// `note-01.png` 是发布结果；`note-01.diag.png` 是过程截图，不算。
fn is_publish_shot(name: &str) -> bool {
    let Some(rest) = name.strip_prefix("note-") else {
        return false;
    };
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 {
        return false;
    }
    matches!(&rest[digits..], ".png" | ".jpg" | ".jpeg")
}

/// 从文件名抽出 note id：`note-01.png` -> `note-01`。只接受 is_publish_shot 通过的。
fn note_id_from_shot(name: &str) -> Option<&str> {
    if !is_publish_shot(name) {
        return None;
    }
    let dot = name.rfind('.')?;
    Some(&name[..dot])
}

/// 【发布事实判据】回答"这个包里哪几篇真的发出去过"。
///
/// 与 evaluate（证据是否覆盖当前代码）正交，且刻意不依赖 git：证据包常在 Obsidian
/// 归档里，根本不在 git 仓库；发布是已完成的历史事实，不会因为后来改了代码就变成
/// 「没发过」。2026-12-12 事故就是三处记录互相矛盾却没人能一句话说清"到底发过没"。
///
/// 判据只有一条：publish-log/ 下有 <note>.<png|jpg|jpeg> 就算这篇发过。
/// note-01.diag.png 这类过程截图不算（is_publish_shot 已排除）。
/// 不判定"发得对不对/证据新不新鲜"——那是 check 的职责。
fn evaluate_published(package: &Path, log_dir: &str) -> EvalResult {
    let mut out = String::new();
    let logs = package.join(log_dir);
    if !logs.is_dir() {
        out.push_str(&format!(
            "PUBLISHED: 无（{log_dir}/ 不存在，没有任何发布截图证据）\n"
        ));
        return EvalResult {
            code: EXIT_NO_PUBLISH,
            out,
            err: String::new(),
        };
    }

    // 顶层 note-* 目录：判断截图是不是孤儿（有截图没篇目）。
    let mut notes: Vec<String> = match fs::read_dir(package) {
        Ok(rd) => rd
            .filter_map(Result::ok)
            .filter(|e| e.path().is_dir())
            .filter_map(|e| {
                e.file_name()
                    .to_str()
                    .filter(|n| n.starts_with("note-"))
                    .map(str::to_owned)
            })
            .collect(),
        Err(_) => Vec::new(),
    };
    notes.sort();

    let mut shots: Vec<(String, std::path::PathBuf)> = match fs::read_dir(&logs) {
        Ok(rd) => rd
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.is_file())
            .filter_map(|p| {
                let name = p.file_name().and_then(|n| n.to_str())?.to_owned();
                note_id_from_shot(&name).map(|id| (id.to_owned(), p))
            })
            .collect(),
        Err(_) => Vec::new(),
    };
    shots.sort_by(|a, b| a.0.cmp(&b.0));

    let mut entries: Vec<PublishedEntry> = Vec::new();
    for (id, path) in &shots {
        let shot = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("?")
            .to_owned();
        let mtime = mtime_of(path).unwrap_or(0);
        let orphan = !notes.iter().any(|n| n == id);
        entries.push(PublishedEntry {
            note: id.clone(),
            shot,
            mtime,
            orphan,
        });
    }

    if entries.is_empty() {
        out.push_str("PUBLISHED: 无（publish-log/ 里没有合法的 <note>.png 发布截图）\n");
        return EvalResult {
            code: EXIT_NO_PUBLISH,
            out,
            err: String::new(),
        };
    }

    out.push_str("发布事实（只看截图在不在，不判断证据是否覆盖当前代码——那是 check 的事）:\n");
    for e in &entries {
        let flag = if e.orphan {
            "  ← 顶层无对应 note-* 目录"
        } else {
            ""
        };
        out.push_str(&format!(
            "  {:<10} 已发布  {}  {log_dir}/{}{}\n",
            e.note,
            fmt_time(e.mtime),
            e.shot,
            flag
        ));
    }
    out.push('\n');
    // 机器可读的一行：文档/脚本取这一行即可，不必解析人读表格。
    let ids: Vec<&str> = entries.iter().map(|e| e.note.as_str()).collect();
    out.push_str(&format!("PUBLISHED: {}\n", ids.join(", ")));
    EvalResult {
        code: EXIT_FRESH,
        out,
        err: String::new(),
    }
}

/// 判定核心。参数显式传入（尤其 code_time），是为了能自测：自测不该伪造一个 git 仓库。
fn evaluate(package: &Path, log_dir: &str, code_time: i64) -> EvalResult {
    let mut out = String::new();
    let mut err = String::new();
    let logs = package.join(log_dir);

    if !logs.is_dir() {
        err.push_str(&format!(
            "MISSING: {} 不存在——没有截图，任何「已验证」都无从复核。\n",
            logs.display()
        ));
        return EvalResult {
            code: EXIT_MISSING,
            out,
            err,
        };
    }

    // 截图：publish-log 顶层、扩展名 png/jpg/jpeg（大小写不敏感）、排序稳定。
    let mut shots: Vec<PathBuf> = match fs::read_dir(&logs) {
        Ok(rd) => rd
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| {
                p.is_file()
                    && p.extension().and_then(|e| e.to_str()).is_some_and(|e| {
                        matches!(e.to_ascii_lowercase().as_str(), "png" | "jpg" | "jpeg")
                    })
            })
            .collect(),
        Err(_) => Vec::new(),
    };
    shots.sort();
    if shots.is_empty() {
        err.push_str(&format!(
            "MISSING: {} 里没有截图（*.png / *.jpg）——无法证明任何一次发布发生过。\n",
            logs.display()
        ));
        return EvalResult {
            code: EXIT_MISSING,
            out,
            err,
        };
    }

    // 篇目：合规包顶层的 note-* 目录，排序稳定。
    let mut notes: Vec<String> = match fs::read_dir(package) {
        Ok(rd) => rd
            .filter_map(Result::ok)
            .filter(|e| e.path().is_dir())
            .filter_map(|e| {
                e.file_name()
                    .to_str()
                    .filter(|n| n.starts_with("note-"))
                    .map(str::to_owned)
            })
            .collect(),
        Err(_) => Vec::new(),
    };
    notes.sort();
    if notes.is_empty() {
        err.push_str(&format!(
            "MISSING: {} 里没有 note-* 目录——没有篇目就没有可核对的对象。\n",
            package.display()
        ));
        return EvalResult {
            code: EXIT_MISSING,
            out,
            err,
        };
    }

    // 与原 shell 版逐字等价：header 附最后一次改动 xhs 源码的 <sha> <subject>。
    // selftest 的临时包不在 git 仓库里，git 返回空 → '-'，与 shell 的 `|| echo '-'` 一致。
    let code_commit = Command::new("git")
        .args(["log", "-1", "--format=%h %s", "--", CODE_GLOB])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| {
            let s = String::from_utf8_lossy(&o.stdout).trim().to_owned();
            if s.is_empty() { "-".to_owned() } else { s }
        })
        .unwrap_or_else(|| "-".to_owned());
    out.push_str(&format!("证据目录:       {}\n", logs.display()));
    out.push_str(&format!(
        "xhs 代码改动:   {}  ({code_commit})\n",
        fmt_time(code_time)
    ));
    out.push('\n');

    for f in &shots {
        let name = f.file_name().and_then(|n| n.to_str()).unwrap_or("?");
        let Some(t) = mtime_of(f) else {
            out.push_str(&format!("  {name:<22} {}  {}\n", "?", "无法读取 mtime"));
            continue;
        };
        if !is_publish_shot(name) {
            out.push_str(&format!(
                "  {name:<22} {}  {}\n",
                fmt_time(t),
                "过程截图（不算发布证据）"
            ));
        } else if t >= code_time {
            out.push_str(&format!("  {name:<22} {}  {}\n", fmt_time(t), "≥代码 ✓"));
        } else {
            let gap = format!("早 {}", fmt_gap(code_time - t));
            out.push_str(&format!("  {name:<22} {}  {gap}\n", fmt_time(t)));
        }
    }
    out.push('\n');

    // 逐篇核对：结论落在每一篇上，不落在「最新那张」上。
    let mut missing = 0usize;
    let mut stale = 0usize;
    let mut stale_from = 0i64;
    out.push_str("逐篇核对:\n");
    for m in &notes {
        let shot = ["png", "jpg", "jpeg"]
            .into_iter()
            .map(|ext| logs.join(format!("{m}.{ext}")))
            .find(|p| p.is_file());
        let Some(shot) = shot else {
            let msg = format!("✗ 没有发布截图（需要 {log_dir}/{m}.png）");
            out.push_str(&format!("  {m:<10} {msg}\n"));
            missing += 1;
            continue;
        };
        let Some(t) = mtime_of(&shot) else {
            out.push_str(&format!("  {m:<10} {}  {}\n", "?", "无法读取 mtime"));
            missing += 1;
            continue;
        };
        let base = shot.file_name().and_then(|n| n.to_str()).unwrap_or("?");
        if t >= code_time {
            out.push_str(&format!("  {m:<10} {base:<18} {}  ✓\n", fmt_time(t)));
        } else {
            let gap = format!("✗ 早 {}", fmt_gap(code_time - t));
            out.push_str(&format!("  {m:<10} {base:<18} {}  {gap}\n", fmt_time(t)));
            stale += 1;
            if stale_from == 0 || t < stale_from {
                stale_from = t;
            }
        }
    }
    out.push('\n');

    if missing > 0 {
        err.push_str(&format!(
            "MISSING: {missing} 篇没有自己的发布截图——「整体有一张新的」不能替它们作证。\n"
        ));
        return EvalResult {
            code: EXIT_MISSING,
            out,
            err,
        };
    }
    if stale > 0 {
        // 与原 shell 版逐字等价：STALE 结论 + 标题走 stderr（原版 echo >&2），
        // 但改动列表走 stdout（原版 printf 无重定向）。三路别合并，否则逐字不等价。
        err.push_str(&format!(
            "STALE: {stale} 篇的截图早于 xhs 代码最后一次改动，这些截图证明不了当前实现。\n\n"
        ));
        err.push_str("证据之后有这些 xhs 代码改动（必须重新真机跑一遍才算数）:\n");
        for line in xhs_code_changes() {
            // 行格式固定为「<sha> <iso> <subject>」。不在这里加前导缩进：
            // 原 shell 版踩过「cut -d' ' -f2 把缩进切成空字段」导致列表静默变空的坑。
            let mut parts = line.splitn(3, ' ');
            let _sha = parts.next();
            let iso = parts.next().unwrap_or("");
            let et = parse_iso_epoch(iso).unwrap_or(0);
            if et > stale_from {
                out.push_str(&format!("  {line}\n"));
            }
        }
        return EvalResult {
            code: EXIT_STALE,
            out,
            err,
        };
    }

    out.push_str("FRESH: 每篇的截图都不早于 xhs 代码改动，证据对应当前实现。\n");
    EvalResult {
        code: EXIT_FRESH,
        out,
        err,
    }
}

/// 取 xhs 源码最后一次提交的 epoch（git log %ct）。glob 空结果 → None（由入口判为用法错）。
fn code_time_from_git() -> Option<i64> {
    let out = Command::new("git")
        .args(["log", "-1", "--format=%ct", "--", CODE_GLOB])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout);
    s.trim().parse().ok()
}

/// 列出改动过 xhs 源码的提交（"<sha> <iso8601> <subject>"），用于 STALE 时说明「证据之后变了什么」。
fn xhs_code_changes() -> Vec<String> {
    let out = Command::new("git")
        .args(["log", "--format=%h %cI %s", "--", CODE_GLOB])
        .output()
        .ok();
    let Some(out) = out else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::to_owned)
        .collect()
}

/// 解析 git %cI 的 ISO-8601 到 epoch 秒，含末尾 ±HH:MM 偏移。
/// 必须尊重偏移：截图 mtime 是真 epoch，若把 commit 的 wall-clock 当 UTC 会错 8 小时，
/// 于是边界附近的 commit 被误列入「证据之后」的清单（实测多列 5 条）。
/// 本机原 shell 版用 `date -d "..."` 按本地 +08:00 解释，恰好等于正确解析 +08:00 偏移；
/// 但正确解析偏移与机器时区无关，跨平台更稳，且在本机与 shell 版逐字等价。
fn parse_iso_epoch(iso: &str) -> Option<i64> {
    let core = iso.get(0..19)?;
    let y: i64 = core.get(0..4)?.parse().ok()?;
    let mo: i64 = core.get(5..7)?.parse().ok()?;
    let d: i64 = core.get(8..10)?.parse().ok()?;
    let h: i64 = core.get(11..13)?.parse().ok()?;
    let mi: i64 = core.get(14..16)?.parse().ok()?;
    let s: i64 = core.get(17..19)?.parse().ok()?;
    let wall = days_from_civil(y, mo as u32, d as u32) * 86_400 + h * 3_600 + mi * 60 + s;

    // 解析末尾 Z 或 ±HH:MM；缺省按 UTC（git %cI 总是带偏移，这是兜底）。
    let offset_secs = if iso.ends_with('Z') {
        0
    } else if iso.len() >= 25 {
        let tail = &iso[19..];
        let sign = match tail.as_bytes().first() {
            Some(b'+') => 1,
            Some(b'-') => -1,
            _ => 0,
        };
        let oh: i64 = tail.get(1..3).and_then(|x| x.parse().ok()).unwrap_or(0);
        let om: i64 = tail.get(4..6).and_then(|x| x.parse().ok()).unwrap_or(0);
        sign * (oh * 3_600 + om * 60)
    } else {
        0
    };
    Some(wall - offset_secs)
}

/// Howard Hinnant 的 days_from_civil：公历日期 → 距 1970-01-01 的天数。
fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = y - i64::from(m <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = m as i64 + if m > 2 { -3 } else { 9 };
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

// ---------------------------------------------------------------- selftest
fn mk_pkg(dir: &Path, notes: &[&str]) {
    fs::create_dir_all(dir.join("publish-log")).unwrap();
    for n in notes {
        fs::create_dir_all(dir.join(n)).unwrap();
    }
}

fn mk_shot(path: &Path, epoch: i64) {
    fs::write(path, b"x").unwrap();
    // std::fs::set_times 要 1.99，高于本项目 MSRV 1.88，所以用 filetime。
    // 它跨平台设置 mtime，也不依赖 `touch -t` 的 GNU/BSD 方言（那正是本 checker
    // 要根治的坑）。本机 rustc 1.100 把该 API 标为 deprecated 并指向 std，
    // 但 1.88 下并不弃用——局部抑制，CI 的 msrv job 才不会误红。
    #[allow(deprecated)]
    filetime::set_file_mtime(path, filetime::FileTime::from_unix_time(epoch, 0)).unwrap();
}

/// run_case 返回是否通过；needle "-" 表示只断言退出码。
fn run_case(desc: &str, want: i32, needle: &str, r: &EvalResult) -> bool {
    if r.code != want {
        println!("  ✗ {desc}：期望 exit {want}，实际 exit {}", r.code);
        print_result(r);
        return false;
    }
    if needle != "-" {
        let combined = format!("{}{}", r.out, r.err);
        if !combined.contains(needle) {
            println!("  ✗ {desc}：exit {want} 对了，但输出里没有「{needle}」");
            print_result(r);
            return false;
        }
    }
    println!("  ✓ {desc} (exit {})", r.code);
    true
}

fn print_result(r: &EvalResult) {
    for line in r.out.lines() {
        println!("      {line}");
    }
    for line in r.err.lines() {
        println!("      {line}");
    }
}

fn selftest() -> i32 {
    println!("xhs-evidence selftest (Rust)");
    let tmp = tempfile::tempdir().expect("selftest 需要临时目录");
    let root = tmp.path();

    let code_time = 2_000_000_000i64; // 2033-05-18，比下面所有 fixture 都新
    let old_stamp = 1_965_000_000i64; // 早于 code_time
    let new_stamp = 2_100_000_000i64; // 晚于 code_time

    let mut pass = 0usize;
    let mut fail = 0usize;
    // run_case 返回 bool，累加放在调用处，避免闭包长期持有 pass/fail 的可变借用。
    let check = |pass: &mut usize,
                 fail: &mut usize,
                 desc: &str,
                 want: i32,
                 needle: &str,
                 r: &EvalResult| {
        if run_case(desc, want, needle, r) {
            *pass += 1;
        } else {
            *fail += 1;
        }
    };

    // 1) 两篇都有新鲜截图 → FRESH；同时钉住「跨平台读 mtime 必须读出设置的 epoch」。
    let p = root.join("fresh");
    mk_pkg(&p, &["note-01", "note-02"]);
    let shot1 = p.join("publish-log/note-01.png");
    mk_shot(&shot1, new_stamp);
    mk_shot(&p.join("publish-log/note-02.png"), new_stamp);
    if mtime_of(&shot1) == Some(new_stamp) {
        println!("  ✓ mtime_of 跨平台读出设置的 epoch ({new_stamp})");
        pass += 1;
    } else {
        println!(
            "  ✗ mtime_of 应读出 {new_stamp}，实际 {:?}",
            mtime_of(&shot1)
        );
        fail += 1;
    }
    let r = evaluate(&p, "publish-log", code_time);
    check(&mut pass, &mut fail, "两篇都新鲜", EXIT_FRESH, "FRESH", &r);

    // 2) 一篇过期 → STALE，且必须点名那一篇（不能只说「有过期」）。
    let p = root.join("stale");
    mk_pkg(&p, &["note-01", "note-02"]);
    mk_shot(&p.join("publish-log/note-01.png"), new_stamp);
    mk_shot(&p.join("publish-log/note-02.png"), old_stamp);
    let r = evaluate(&p, "publish-log", code_time);
    check(
        &mut pass,
        &mut fail,
        "只有 note-02 过期",
        EXIT_STALE,
        "note-02",
        &r,
    );

    // 3) 核心回归：note-01 新鲜，note-02 压根没截图 → 不能因「有一张新的」就 FRESH。
    let p = root.join("no-shot");
    mk_pkg(&p, &["note-01", "note-02"]);
    mk_shot(&p.join("publish-log/note-01.png"), new_stamp);
    let r = evaluate(&p, "publish-log", code_time);
    check(
        &mut pass,
        &mut fail,
        "note-02 没有截图（旧版此处会误判 FRESH）",
        EXIT_MISSING,
        "note-02",
        &r,
    );

    // 4) 只有过程截图不算：note-02.diag.png 不能顶替 note-02.png。
    let p = root.join("diag-only");
    mk_pkg(&p, &["note-01", "note-02"]);
    mk_shot(&p.join("publish-log/note-01.png"), new_stamp);
    mk_shot(&p.join("publish-log/note-02.diag.png"), new_stamp);
    let r = evaluate(&p, "publish-log", code_time);
    check(
        &mut pass,
        &mut fail,
        "note-02 只有 diag 过程截图",
        EXIT_MISSING,
        "note-02",
        &r,
    );

    // 5) publish-log 目录不在 → 3。
    let p = root.join("no-logdir");
    fs::create_dir_all(p.join("note-01")).unwrap();
    let r = evaluate(&p, "publish-log", code_time);
    check(
        &mut pass,
        &mut fail,
        "没有 publish-log 目录",
        EXIT_MISSING,
        "MISSING",
        &r,
    );

    // 6) publish-log 空 → 3。
    let p = root.join("empty-log");
    mk_pkg(&p, &["note-01"]);
    let r = evaluate(&p, "publish-log", code_time);
    check(
        &mut pass,
        &mut fail,
        "publish-log 是空的",
        EXIT_MISSING,
        "MISSING",
        &r,
    );

    // 7) 退出码与 stderr 分离：STALE 的结论必须在 stderr，报告在 stdout。
    let r = evaluate(&root.join("stale"), "publish-log", code_time);
    if r.code == EXIT_STALE && r.err.contains("STALE") && r.out.contains("逐篇核对") {
        println!("  ✓ STALE 结论走 stderr、报告走 stdout");
        pass += 1;
    } else {
        println!("  ✗ STALE 的 stdout/stderr 分离不对");
        fail += 1;
    }

    // ---- published：回答「发过没」，与代码时间正交，全程不依赖 git ----

    // 8) 两篇都有发布截图 → 0，且机器可读行精确列出两篇（含时间展示）。
    let p = root.join("pub-both");
    mk_pkg(&p, &["note-01", "note-02"]);
    mk_shot(&p.join("publish-log/note-01.png"), old_stamp); // 故意用旧时间：
    mk_shot(&p.join("publish-log/note-02.png"), old_stamp); // 发布事实不受代码时间影响
    let r = evaluate_published(&p, "publish-log");
    check(
        &mut pass,
        &mut fail,
        "两篇都有截图 → 已发布（旧时间也算发过）",
        EXIT_FRESH,
        "PUBLISHED: note-01, note-02",
        &r,
    );

    // 9) 只有过程截图 → 无发布证据（note-01.diag.png 不算）。
    let p = root.join("pub-diag");
    mk_pkg(&p, &["note-01"]);
    mk_shot(&p.join("publish-log/note-01.diag.png"), new_stamp);
    let r = evaluate_published(&p, "publish-log");
    check(
        &mut pass,
        &mut fail,
        "只有 diag 过程截图 → 无发布证据",
        EXIT_NO_PUBLISH,
        "PUBLISHED: 无",
        &r,
    );

    // 10) publish-log 不存在 → 无发布证据（不是用法错）。
    let p = root.join("pub-nodir");
    fs::create_dir_all(p.join("note-01")).unwrap();
    let r = evaluate_published(&p, "publish-log");
    check(
        &mut pass,
        &mut fail,
        "没有 publish-log 目录 → 无发布证据",
        EXIT_NO_PUBLISH,
        "PUBLISHED: 无",
        &r,
    );

    // 11) 孤儿截图（有截图但顶层无对应 note 目录）→ 仍判已发过，但如实标注不一致。
    let p = root.join("pub-orphan");
    mk_pkg(&p, &[]);
    mk_shot(&p.join("publish-log/note-09.png"), new_stamp);
    let r = evaluate_published(&p, "publish-log");
    check(
        &mut pass,
        &mut fail,
        "孤儿截图 → 已发布且标注无对应目录",
        EXIT_FRESH,
        "顶层无对应",
        &r,
    );

    println!();
    if fail > 0 {
        eprintln!("SELFTEST FAILED: {pass} 通过 / {fail} 失败");
        return 1;
    }
    println!("SELFTEST OK: {pass} 场景全过");
    0
}

// ---------------------------------------------------------------- 入口
fn usage() -> ! {
    eprintln!("用法:");
    eprintln!("  xhs-evidence published --package <合规包目录> [--log-dir <证据子目录>]");
    eprintln!("      判定「哪几篇发过」——不依赖 git，可在 Obsidian 归档目录运行");
    eprintln!("  xhs-evidence check --package <合规包目录> [--log-dir <证据子目录>]");
    eprintln!("      判定「证据是否覆盖当前代码」——依赖 git，须在仓库内运行");
    eprintln!("  xhs-evidence selftest | --selftest");
    eprintln!();
    eprintln!("check 退出码: 0 新鲜 / 1 过期 / 2 用法错 / 3 证据缺失");
    eprintln!("published 退出码: 0 有发布证据 / 4 无发布证据 / 2 用法错");
    std::process::exit(EXIT_USAGE);
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let mut mode = "";
    let mut package: Option<String> = None;
    let mut log_dir = "publish-log".to_owned();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "check" => {
                mode = "check";
                i += 1;
            }
            "published" => {
                mode = "published";
                i += 1;
            }
            "selftest" | "--selftest" => {
                mode = "selftest";
                i += 1;
            }
            "--package" => {
                i += 1;
                if i >= args.len() {
                    usage();
                }
                package = Some(args[i].clone());
                i += 1;
            }
            "--log-dir" => {
                i += 1;
                if i >= args.len() {
                    usage();
                }
                log_dir = args[i].clone();
                i += 1;
            }
            "-h" | "--help" => usage(),
            other => {
                eprintln!("未知参数: {other}");
                usage();
            }
        }
    }

    if mode == "selftest" {
        std::process::exit(selftest());
    }
    if mode != "check" && mode != "published" {
        usage();
    }
    let Some(raw_pkg) = package else {
        usage();
    };

    // 允许 ~ 与结尾斜杠，否则后面拼 publish-log 会出双斜杠。
    let mut pkg = raw_pkg;
    if let Some(rest) = pkg.strip_prefix('~')
        && let Ok(home) = env::var("HOME")
    {
        pkg = format!("{home}{rest}");
    }
    while pkg.len() > 1 && pkg.ends_with('/') {
        pkg.pop();
    }
    let package = PathBuf::from(&pkg);
    if !package.is_dir() {
        eprintln!("不是目录: {pkg}");
        std::process::exit(EXIT_USAGE);
    }

    // published 不碰 git——发布是历史事实，证据包也常在 git 仓库外（Obsidian 归档）。
    // 必须在下面的 git 自证之前返回，否则归档目录会因「glob 匹配不到」被误判用法错。
    if mode == "published" {
        let r = evaluate_published(&package, &log_dir);
        print!("{}", r.out);
        eprint!("{}", r.err);
        std::process::exit(r.code);
    }

    // 代码覆盖面先自证：glob 一个文件都没匹配到，任何 FRESH 都是假的。
    // 用 git ls-files 而不是硬编码清单，新增 src/xhs_*.rs 不会被静默漏掉。
    let listed = Command::new("git")
        .args(["ls-files", "--", CODE_GLOB])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .unwrap_or_default();
    if listed.is_empty() {
        eprintln!("用法错: git ls-files '{CODE_GLOB}' 一个文件都没匹配到，无法确定代码时间。");
        std::process::exit(EXIT_USAGE);
    }
    println!(
        "代码覆盖范围:   {}(glob '{CODE_GLOB}')",
        listed.lines().fold(String::new(), |mut a, l| {
            a.push_str(l);
            a.push(' ');
            a
        })
    );

    let Some(code_time) = code_time_from_git() else {
        eprintln!("用法错: 无法从 git log 读取 '{CODE_GLOB}' 的提交时间。");
        std::process::exit(EXIT_USAGE);
    };

    let r = evaluate(&package, &log_dir, code_time);
    print!("{}", r.out);
    eprint!("{}", r.err);
    std::process::exit(r.code);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime};

    #[test]
    fn publish_shot_name_is_exact() {
        assert!(is_publish_shot("note-01.png"));
        assert!(is_publish_shot("note-123.jpg"));
        assert!(is_publish_shot("note-2.jpeg"));
        assert!(!is_publish_shot("note-01.diag.png"));
        assert!(!is_publish_shot("note-01.PNG")); // 判定大小写敏感，与 shell 版一致
        assert!(!is_publish_shot("note-.png"));
        assert!(!is_publish_shot("memo-01.png"));
        assert!(!is_publish_shot("note-01.png.bak"));
    }

    #[test]
    fn fmt_gap_is_human_readable() {
        assert_eq!(fmt_gap(0), "0分");
        assert_eq!(fmt_gap(90), "1分");
        assert_eq!(fmt_gap(3_600), "1小时0分");
        assert_eq!(fmt_gap(86_400), "1天0小时");
    }

    #[test]
    fn iso_epoch_respects_timezone_offset() {
        // 1970-01-01T00:00:00Z = 0。
        assert_eq!(parse_iso_epoch("1970-01-01T00:00:00+00:00"), Some(0));
        // 带 +08:00 偏移要扣除 8 小时才是 UTC epoch；这是修「STALE 清单多列 5 条」的关键。
        // 2025-09-06T21:01:02+08:00 == 2025-09-06T13:01:02Z。
        let wall = days_from_civil(2025, 9, 6) * 86_400 + 21 * 3_600 + 60 + 2;
        let got = parse_iso_epoch("2025-09-06T21:01:02+08:00").unwrap();
        assert_eq!(got, wall - 8 * 3_600);
        // 同一时刻的 Z 与 +08:00 两种写法解析结果相同。
        assert_eq!(
            parse_iso_epoch("2025-09-06T13:01:02Z"),
            parse_iso_epoch("2025-09-06T21:01:02+08:00")
        );
        // 负偏移方向相反。
        assert_eq!(
            parse_iso_epoch("2025-09-06T09:01:02-04:00"),
            Some(wall - 8 * 3_600)
        );
    }

    #[test]
    fn mtime_read_is_cross_platform() {
        // std::fs::modified 在两平台都返回同一个 SystemTime；这里只验证签名可编译、
        // epoch 换算不溢出（真正的 selftest 用 filetime 造 fixture 钉住读值）。
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or(Duration::ZERO)
            .as_secs();
        assert!(i64::try_from(now).is_ok());
    }
}
