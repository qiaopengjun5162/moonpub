//! 轮询一个 PR 的必需检查，直到全部完成且 mergeStateStatus=CLEAN，或在检查失败时立刻退出。
//! 判定与轮询逻辑的原 Rust 实现；`scripts/pr-poll.sh` 只做转发，CLI / 输出 / 退出码保持一致。
//!
//! 用法：
//!   ./scripts/pr-poll.sh <pr-number> [interval-seconds=20] [max-polls=90]
//!   ./scripts/pr-poll.sh 457 5 3
//!
//! 环境：gh 继承调用者环境（代理、keyring 登录等）；这里只把 GH_PAGER/PAGER 固定为 cat，
//! 避免分页器卡住非交互调用。
//!
//! 退出码：
//!   0  所有检查 SUCCESS/SKIPPED、至少 1 个检查、且 mergeStateStatus=CLEAN（输出 READY_TO_MERGE）
//!   1  至少一个检查 COMPLETED 且非 SUCCESS/SKIPPED，打印失败明细后输出 HAS_FAILURE
//!   2  用法错误、gh 调用失败，或轮询到上限仍未就绪（输出 TIMEOUT_POLL）
//!
//! 注意：检查数为 0 时即使 mergeStateStatus 显示 CLEAN 也不算通过（release-please PR 在
//! workflow 等待人工批准时就是「run 存在但零 job」），脚本会继续轮询直到超时退出 2。

use std::process::{Command, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const USAGE: &str = "usage: ./scripts/pr-poll.sh <pr-number> [interval-seconds=20] [max-polls=90]";
const JSON_STATUS: &str = "mergeStateStatus,statusCheckRollup";
const JQ_STATUS: &str = r#"([.statusCheckRollup[] | select((.status//"")=="COMPLETED" and ((.conclusion//"")=="SUCCESS" or (.conclusion//"")=="SKIPPED"))]|length) as $ok | "\(.mergeStateStatus) ok=\($ok)/\(.statusCheckRollup|length)""#;
const JQ_FAIL_COUNT: &str = r#"[.statusCheckRollup[]|select((.status//"")=="COMPLETED" and (.conclusion//"")!="SUCCESS" and (.conclusion//"")!="SKIPPED")]|length"#;
const JQ_DETAILS: &str = r#".statusCheckRollup[]|"\(.name//.context): \(.status) \(.conclusion)""#;

#[derive(Debug, PartialEq, Eq)]
struct Config {
    pr: String,
    interval: u64,
    max_polls: u64,
}

#[derive(Debug, PartialEq, Eq)]
enum ArgError {
    Usage,
    Message(String),
}

fn parse_positive(label: &str, raw: &str) -> Result<u64, ArgError> {
    if raw.is_empty() || !raw.bytes().all(|b| b.is_ascii_digit()) {
        return Err(ArgError::Message(format!("{label} must be digits: {raw}")));
    }
    let parsed: u64 = raw
        .parse()
        .map_err(|_| ArgError::Message(format!("{label} must be digits: {raw}")))?;
    if parsed < 1 {
        return Err(ArgError::Message(format!("{label} must be >= 1")));
    }
    Ok(parsed)
}

/// 与 `${2:-20}` / `${3:-90}` 一致：参数缺失或为空串都回落到默认值。
fn parse_args(args: &[String]) -> Result<Config, ArgError> {
    let pr = match args.first() {
        Some(pr) if !pr.is_empty() => pr,
        _ => return Err(ArgError::Usage),
    };
    if !pr.bytes().all(|b| b.is_ascii_digit()) {
        return Err(ArgError::Message(format!("pr-number must be digits: {pr}")));
    }
    let interval_raw = args
        .get(1)
        .filter(|s| !s.is_empty())
        .map(String::as_str)
        .unwrap_or("20");
    let max_raw = args
        .get(2)
        .filter(|s| !s.is_empty())
        .map(String::as_str)
        .unwrap_or("90");
    let interval = parse_positive("interval-seconds", interval_raw)?;
    let max_polls = parse_positive("max-polls", max_raw)?;
    Ok(Config {
        pr: pr.clone(),
        interval,
        max_polls,
    })
}

fn exit_code(status: ExitStatus) -> i32 {
    if let Some(code) = status.code() {
        return code;
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(sig) = status.signal() {
            return 128 + sig;
        }
    }
    1
}

fn gh_view(pr: &str, json: &str, jq: &str) -> Command {
    let mut cmd = Command::new("gh");
    cmd.args(["pr", "view", pr, "--json", json, "--jq", jq])
        .env("GH_PAGER", "cat")
        .env("PAGER", "cat");
    cmd
}

/// 等价于 `line="$(gh ... 2>&1)"` + `rc=$?`：合并输出并去掉末尾换行。
fn status_line(pr: &str) -> (String, i32) {
    match gh_view(pr, JSON_STATUS, JQ_STATUS).output() {
        Ok(out) => {
            let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
            text.push_str(&String::from_utf8_lossy(&out.stderr));
            let trimmed = text.trim_end_matches('\n').to_owned();
            (trimmed, exit_code(out.status))
        }
        Err(err) => (format!("{err}"), 127),
    }
}

/// `CLEAN ok=N/M` 里的 M；不是该形状或 M 非数字时返回 None。
fn ready_total(line: &str) -> Option<usize> {
    if !line.starts_with("CLEAN ok=") {
        return None;
    }
    line.rsplit('/').next()?.parse::<usize>().ok()
}

/// 等价于 `${fails:-0} != "0"`：空输出按 0 处理，只有字面量 "0" 算没有失败。
fn fails_nonzero(output: &str) -> bool {
    let value = output.trim_end_matches('\n');
    let value = if value.is_empty() { "0" } else { value };
    value != "0"
}

fn failure_count_nonzero(pr: &str) -> bool {
    let out = match gh_view(pr, "statusCheckRollup", JQ_FAIL_COUNT)
        .stderr(Stdio::null())
        .output()
    {
        Ok(out) => out,
        Err(_) => return false,
    };
    if exit_code(out.status) != 0 {
        return false;
    }
    fails_nonzero(&String::from_utf8_lossy(&out.stdout))
}

fn print_failures(pr: &str) {
    let _ = gh_view(pr, "statusCheckRollup", JQ_DETAILS).status();
}

fn format_hms(hour: i32, minute: i32, second: i32) -> String {
    format!("{hour:02}:{minute:02}:{second:02}")
}

/// epoch 秒 → 本地 HH:MM:SS。localtime_r(POSIX) / localtime_s(Windows) 差异收在这一处。
fn local_hms() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let t = secs as libc::time_t;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    #[cfg(not(windows))]
    let ok = !unsafe { libc::localtime_r(&t, &mut tm) }.is_null();
    #[cfg(windows)]
    let ok = unsafe { libc::localtime_s(&mut tm, &t) } == 0;
    if !ok {
        return "??:??:??".to_owned();
    }
    format_hms(tm.tm_hour, tm.tm_min, tm.tm_sec)
}

fn poll(cfg: &Config) -> i32 {
    let mut polled = 0u64;
    while polled < cfg.max_polls {
        let (line, rc) = status_line(&cfg.pr);
        if rc != 0 {
            println!("{line}");
            eprintln!("gh pr view failed (exit {rc})");
            return 2;
        }
        println!("[{}] {}", local_hms(), line);
        if let Some(total) = ready_total(&line)
            && total > 0
        {
            println!("READY_TO_MERGE");
            return 0;
        }
        if failure_count_nonzero(&cfg.pr) {
            println!("HAS_FAILURE");
            print_failures(&cfg.pr);
            return 1;
        }
        polled += 1;
        if polled < cfg.max_polls {
            thread::sleep(Duration::from_secs(cfg.interval));
        }
    }
    println!("TIMEOUT_POLL");
    2
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cfg = match parse_args(&args) {
        Ok(cfg) => cfg,
        Err(ArgError::Usage) => {
            eprintln!("{USAGE}");
            std::process::exit(2);
        }
        Err(ArgError::Message(msg)) => {
            eprintln!("{msg}");
            std::process::exit(2);
        }
    };
    std::process::exit(poll(&cfg));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn parse_args_uses_defaults_and_overrides() {
        let cfg = parse_args(&args(&["457"])).expect("pr only");
        assert_eq!(
            cfg,
            Config {
                pr: "457".to_owned(),
                interval: 20,
                max_polls: 90
            }
        );
        let cfg = parse_args(&args(&["457", "5", "3"])).expect("all args");
        assert_eq!(cfg.interval, 5);
        assert_eq!(cfg.max_polls, 3);
        // 空串在 bash 里由 `${2:-20}` 回落到默认值，不是错误。
        let cfg = parse_args(&args(&["457", "", "3"])).expect("empty interval");
        assert_eq!(cfg.interval, 20);
        assert_eq!(cfg.max_polls, 3);
    }

    #[test]
    fn parse_args_rejects_bad_input_like_the_script() {
        assert_eq!(parse_args(&[]).unwrap_err(), ArgError::Usage);
        assert_eq!(parse_args(&args(&[""])).unwrap_err(), ArgError::Usage);
        assert_eq!(
            parse_args(&args(&["12a"])).unwrap_err(),
            ArgError::Message("pr-number must be digits: 12a".to_owned())
        );
        assert_eq!(
            parse_args(&args(&["1", "x"])).unwrap_err(),
            ArgError::Message("interval-seconds must be digits: x".to_owned())
        );
        assert_eq!(
            parse_args(&args(&["1", "0"])).unwrap_err(),
            ArgError::Message("interval-seconds must be >= 1".to_owned())
        );
        assert_eq!(
            parse_args(&args(&["1", "2", "0"])).unwrap_err(),
            ArgError::Message("max-polls must be >= 1".to_owned())
        );
        assert_eq!(
            parse_args(&args(&["1", "2", "-1"])).unwrap_err(),
            ArgError::Message("max-polls must be digits: -1".to_owned())
        );
    }

    #[test]
    fn ready_total_matches_clean_ok_shape() {
        assert_eq!(ready_total("CLEAN ok=3/4"), Some(4));
        assert_eq!(ready_total("CLEAN ok=0/0"), Some(0));
        assert_eq!(ready_total("DIRTY ok=3/4"), None);
        assert_eq!(ready_total("CLEAN ok=3/"), None);
        assert_eq!(ready_total("CLEAN ok=3"), None);
        // 与原脚本 `${line##*/}` 一致：只看最后一个 `/` 后面的数字，不看 `ok=` 前半段。
        assert_eq!(ready_total("CLEAN ok=x/2"), Some(2));
    }

    #[test]
    fn fails_nonzero_treats_empty_as_zero() {
        assert!(!fails_nonzero("0\n"));
        assert!(!fails_nonzero(""));
        assert!(!fails_nonzero("0"));
        assert!(fails_nonzero("2\n"));
        assert!(fails_nonzero(" 0"));
        assert!(fails_nonzero("0\r\n"));
    }

    #[test]
    fn format_hms_is_zero_padded() {
        assert_eq!(format_hms(3, 4, 5), "03:04:05");
        assert_eq!(format_hms(23, 59, 0), "23:59:00");
    }
}
