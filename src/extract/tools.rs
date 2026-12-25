//! 外部命令执行：带截止时间、并发读管道、失败不挂死。
//!
//! 实现形状与 `radar/scrape.rs::run_command` 相同（spawn + 两个读线程 +
//! `try_wait` 轮询 + 到点 kill），因为 yt-dlp / ffmpeg / whisper-cli 都可能
//! 在失败时仍往 stderr 狂写，用 `.output()` 或先 `wait()` 再读管道会把进程
//! 卡死在管道缓冲写满上。这里额外把 stdout/stderr 的回收放进 `mpsc`，
//! 子进程被 kill 后若仍有后代握着管道，也不会无限等 `join()`。

use std::ffi::OsStr;
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// 单条管道最多保留的字节数：yt-dlp 的 `-J` 元数据偶尔带很长的格式表，
/// 但不需要无限读进内存；超出的部分直接丢弃。
const MAX_PIPE_BYTES: u64 = 32 * 1024 * 1024;
const POLL_INTERVAL: Duration = Duration::from_millis(20);
const DRAIN_GRACE: Duration = Duration::from_millis(500);

#[derive(Debug, Default)]
pub(crate) struct ToolOutput {
    pub missing: bool,
    pub timed_out: bool,
    pub success: bool,
    pub stdout: Vec<u8>,
    pub stderr: String,
}

impl ToolOutput {
    /// stderr 的末行摘要：给报错用，避免把整段下载进度糊到用户脸上。
    pub(crate) fn stderr_tail(&self, max_chars: usize) -> String {
        let text = self.stderr.trim();
        let line = text
            .lines()
            .rev()
            .find(|line| !line.trim().is_empty())
            .unwrap_or("")
            .trim();
        line.chars().take(max_chars).collect()
    }

    pub(crate) fn stdout_text(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }
}

pub(crate) fn run_tool(
    program: impl AsRef<OsStr>,
    args: &[impl AsRef<OsStr>],
    timeout: Duration,
) -> ToolOutput {
    let mut child = match Command::new(program)
        .args(args.iter().map(|arg| arg.as_ref()))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(child) => child,
        Err(error) => {
            return ToolOutput {
                missing: error.kind() == std::io::ErrorKind::NotFound,
                stderr: error.to_string(),
                ..ToolOutput::default()
            };
        }
    };

    let (tx, rx) = mpsc::channel::<(bool, Vec<u8>)>();
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let stdout_tx = tx.clone();
    std::thread::spawn(move || {
        let data = read_limited(stdout_pipe);
        let _ = stdout_tx.send((true, data));
    });
    std::thread::spawn(move || {
        let data = read_limited(stderr_pipe);
        let _ = tx.send((false, data));
    });

    let deadline = Instant::now() + timeout;
    let mut timed_out = false;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if Instant::now() >= deadline => {
                timed_out = true;
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            Ok(None) => std::thread::sleep(POLL_INTERVAL),
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };

    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let drain_deadline = Instant::now() + DRAIN_GRACE;
    for _ in 0..2 {
        let remaining = drain_deadline.saturating_duration_since(Instant::now());
        match rx.recv_timeout(remaining) {
            Ok((true, data)) => stdout = data,
            Ok((false, data)) => stderr = data,
            Err(_) => break,
        }
    }

    ToolOutput {
        missing: false,
        timed_out,
        success: status.is_some_and(|status| status.success()) && !timed_out,
        stdout,
        stderr: String::from_utf8_lossy(&stderr).into_owned(),
    }
}

fn read_limited(pipe: Option<impl Read>) -> Vec<u8> {
    let mut buffer = Vec::new();
    if let Some(pipe) = pipe {
        let _ = pipe.take(MAX_PIPE_BYTES).read_to_end(&mut buffer);
    }
    buffer
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captures_stdout_and_stderr() {
        let output = run_tool(
            "/bin/sh",
            &["-c", "printf 'out'; printf 'err' >&2"],
            Duration::from_secs(5),
        );
        assert!(output.success);
        assert_eq!(output.stdout_text(), "out");
        assert_eq!(output.stderr_tail(40), "err");
    }

    #[test]
    fn reports_missing_program() {
        let output = run_tool(
            "moonpub-definitely-not-a-real-tool",
            &["--version"],
            Duration::from_secs(1),
        );
        assert!(output.missing);
        assert!(!output.success);
    }

    #[test]
    fn kills_process_at_deadline() {
        let started = Instant::now();
        let output = run_tool("/bin/sh", &["-c", "sleep 5"], Duration::from_millis(80));
        assert!(output.timed_out);
        assert!(!output.success);
        assert!(started.elapsed() < Duration::from_secs(3));
    }
}
