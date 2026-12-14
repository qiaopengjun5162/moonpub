use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;

use moonpub::app::run;
use moonpub::cli::Options;

fn main() -> ExitCode {
    load_dotenv();
    let args: Vec<String> = std::env::args().skip(1).collect();
    match execute(&args) {
        Ok(output) => {
            if !output.is_empty() {
                println!("{output}");
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            // Only callers that explicitly opted into JSON get a machine-readable
            // failure. Text mode keeps stdout empty and stderr human-readable.
            if args.iter().any(|arg| arg == "--json") {
                println!("{}", moonpub::protocol::error_json(&args, &error));
            }
            // 与 std 给 `Result<(), E: Debug>` 的终止实现逐字一致（`Error: {err:?}`
            // 加一个换行），只把退出码换成按失败分类的那个。写失败不 panic：
            // stderr 被关掉时，报错本身不该再炸一次。
            let _ = writeln!(std::io::stderr(), "Error: {error:?}");
            ExitCode::from(moonpub::protocol::error_exit_code(&error))
        }
    }
}

/// Parse and run in one place, so parse failures and runtime failures both go
/// through the same error-reporting path.
fn execute(args: &[String]) -> anyhow::Result<String> {
    let options = Options::parse(args.iter().cloned())?;
    Ok(run(&options)?)
}

/// Load .env files from cwd, ~/.moonpub.env, and XDG config dir.
/// Never overwrites existing env vars — the user's shell always wins.
fn load_dotenv() {
    let mut candidates = vec![PathBuf::from(".env")];
    if let Ok(home) = std::env::var("HOME") {
        candidates.push(PathBuf::from(&home).join(".moonpub.env"));
    }
    for path in &candidates {
        if let Ok(content) = std::fs::read_to_string(path) {
            for line in content.lines() {
                let line = line.trim();
                if line.is_empty() || line.starts_with('#') {
                    continue;
                }
                if let Some((key, val)) = line.split_once('=') {
                    let key = key.trim();
                    let val = val.trim().trim_matches('"').trim();
                    if std::env::var(key).is_err() {
                        // SAFETY: we have not spawned any threads yet, this runs before CLI parsing
                        unsafe {
                            std::env::set_var(key, val);
                        }
                    }
                }
            }
        }
    }
}
