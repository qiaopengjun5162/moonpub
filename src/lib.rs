pub mod agent_cli_contract;
mod ai;
mod ai_brief;
pub mod ai_label;
pub mod ai_label_recovery;
pub mod ai_label_segments;
mod ai_workflow;
pub mod allowlist_tristate;
pub mod app;
mod app_article_commands;
mod app_content_commands;
mod app_draft_follow_up;
mod app_publish_commands;
mod app_support;
mod app_syndicate;
pub mod approval_expiry;
pub mod article;
pub mod aux_model_routing;
mod bare_domains;
pub mod bin_support;
pub mod bundle;
pub mod cli;
pub mod cli_output_contract;
pub mod collection_boundary;
pub mod config;
pub mod converge_check;
mod copy_wordlist;
mod diversion;
mod douyin_article;
mod douyin_package;
mod douyin_publish;
pub mod draft;
mod draft_audit;
mod draft_provenance;
pub mod dual_channel;
pub mod effect_log;
pub mod error;
pub mod evidence;
pub mod export;
mod feedback;
pub mod file_permission_tiers;
pub mod function_contract;
pub mod guard;
pub mod health;
pub mod help;
pub mod http_client;
pub mod hygiene;
mod image_dedup;
mod image_frame;
pub mod ineffective_check_audit;
pub mod init;
pub mod intake;
pub mod intake_video;
pub mod json_util;
pub mod knowledge;
mod kuaishou_package;
mod kuaishou_publish;
mod layout_audit;
mod linkcheck;
pub mod local_sync_engine;
pub mod log_ingest_scrub;
pub mod markdown;
pub mod material_label_check;
pub mod mcp_approval_ledger;
pub mod mcp_config;
pub mod mcp_sandbox_preview;
mod media_meta;
mod memoir;
pub mod model_escalation_gate;
pub mod mrtr_approval;
pub mod one_source_multi_platform;
pub mod outcome_audit;
pub mod package_all;
pub mod partial_rework;
pub mod pitfall_precheck;
pub mod platform_adapter_contract;
pub mod platform_doctor;
pub mod plugin;
pub mod policy;
pub mod policy_state;
pub mod preflight;
pub mod preview;
pub mod protocol;
pub mod provenance;
pub mod provenance_diff;
pub mod provenance_retention;
pub mod publish_operation_guard;
pub mod push;
mod push_browser;
mod quote;
pub mod receipt;
pub mod receipt_field_vocabulary;
pub mod redirect_credential_guard;
pub mod release_check;
pub mod release_signoff;
pub mod render;
pub mod rule_ablation;
pub mod service_sunset_export;
pub mod ship;
pub mod skill_mcp_prescan;
pub mod status;
pub mod system;
pub mod tag_budget;
pub mod vkh_dedup;

mod ai_flavor;
mod bili;
mod bili_package;
pub mod card_fit;
pub mod card_html;
mod cards;
mod cdp;
mod channels;
mod channels_image_post;
mod channels_package;
mod channels_publish;
mod copy_risk;
mod cover;
mod extract;
mod fetch;
mod footer;
mod html;
mod human_path;
mod humanize;
mod illustrate;
mod image_prep;
mod photo_article;
mod publish;
mod publish_ledger;
mod publish_material;
mod publish_plan;
mod publish_steps;
mod radar;
mod suggest;
mod theme;
mod timefmt;
mod tutorial_lint;
mod twitter_publish;
mod url_util;
mod web_reader;
mod wechat;
pub mod wechat_human_boundary;
mod wechat_image;
pub mod wechat_whitelist;
pub mod whitelist_assist;
pub mod whitelist_runtime;
mod wiki;
mod xhs;
mod xhs_analyze;
mod xhs_intent;
mod xhs_keywords;
mod xhs_ledger;
mod xhs_longform;
mod xhs_package;
mod xhs_skill;
mod youtube;

pub use wechat::WechatClient;

#[cfg(test)]
pub(crate) mod mock_wechat;

#[cfg(test)]
mod property_tests;

#[cfg(test)]
pub(crate) mod test_helpers {
    use std::fs;
    use std::io::{self, BufRead, BufReader, Write};
    use std::net::{TcpListener, TcpStream};
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::{Arc, Mutex};
    use std::thread::JoinHandle;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    /// 测试用临时根目录：`pid` 区分并发进程，进程内自增序号区分时钟精度范围内的并发调用。
    /// 不能只靠时钟：macOS 的 `SystemTime` 实际精度是微秒，并行测试会在同一纳秒值上撞名，
    /// 共用目录后一个测试会读到另一个测试写入的内容（2026-12-24 `radar::suggest` 实测过）。
    pub fn temp_root(name: &str) -> io::Result<PathBuf> {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "moonpub-{name}-{}-{nanos}-{seq}",
            std::process::id()
        ));
        fs::create_dir_all(&root)?;
        Ok(root)
    }

    pub fn create_file(path: &Path, content: &str) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, content)
    }

    /// 一次请求的响应计划：状态行 + 是否立刻回包。
    #[derive(Debug, Clone)]
    pub struct HttpReply {
        pub status: u16,
        pub silence: bool,
    }

    impl HttpReply {
        pub fn code(status: u16) -> Self {
            Self {
                status,
                silence: false,
            }
        }
        /// 收下请求但不回任何字节，用来让客户端撞上读超时。
        pub fn hang() -> Self {
            Self {
                status: 200,
                silence: true,
            }
        }
    }

    /// 一条被收到的请求。请求行与 UA 必须同一次上锁写入：分两个 Vec 的话，并发连接
    /// 下两边的到达顺序会交错，`hits()[i]` 和 `user_agents()[i]` 就不是同一个请求了。
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct HttpRequest {
        /// 形如 `HEAD /doc`。
        pub line: String,
        /// 客户端带来的 `User-Agent`，缺头为空串。
        pub user_agent: String,
    }

    /// 本地 HTTP 夹具（`http://127.0.0.1:<随机端口>`）。
    ///
    /// 放在 `test_helpers` 而不是某个产品模块的 `mod tests` 里，是因为多个模块都要
    /// 用它计数「到底发没发请求」——「默认不联网」这类断言只有拿到真实 hits 才算证
    /// 据，抄两份夹具早晚会在其中一份上漏掉断言。
    ///
    /// 三处防挂：`accept` 非阻塞轮询带截止时间（到点 panic 并说明在等什么）；
    /// `accept()` 出的连接显式切回阻塞（macOS/BSD 上它会继承 listener 的 O_NONBLOCK，
    /// 那会让 SO_RCVTIMEO 被忽略、首读 EAGAIN）；每条连接的读带超时（客户端连上却不
    /// 发东西时线程不会卡死）。
    ///
    /// 每条连接一个线程，而不是在 accept 循环里就地处理：「故意不回包」这类场景要在
    /// 服务端 sleep，单线程会把后面的连接全堵住，让并行探测的测试要么误判状态码、
    /// 要么因为被串行化而测不出「按完成顺序排」这个 bug。
    pub struct HttpFixture {
        base: String,
        hits: Arc<Mutex<Vec<HttpRequest>>>,
        stop: Arc<AtomicBool>,
        server: Option<JoinHandle<()>>,
    }

    impl HttpFixture {
        pub fn start(
            respond: impl Fn(&str, &str) -> HttpReply + Send + Sync + 'static,
        ) -> Result<Self, Box<dyn std::error::Error>> {
            let listener = TcpListener::bind("127.0.0.1:0")?;
            let port = listener.local_addr()?.port();
            listener.set_nonblocking(true)?;
            let hits = Arc::new(Mutex::new(Vec::<HttpRequest>::new()));
            let stop = Arc::new(AtomicBool::new(false));

            let server_hits = Arc::clone(&hits);
            let server_stop = Arc::clone(&stop);
            let handler = Arc::new(respond);
            let server = std::thread::spawn(move || {
                let deadline = std::time::Instant::now() + Duration::from_secs(30);
                loop {
                    if server_stop.load(Ordering::Relaxed) {
                        return;
                    }
                    match listener.accept() {
                        Ok((stream, _addr)) => {
                            let respond = Arc::clone(&handler);
                            let hits = Arc::clone(&server_hits);
                            std::thread::spawn(move || {
                                stream.set_nonblocking(false).unwrap();
                                stream
                                    .set_read_timeout(Some(Duration::from_millis(800)))
                                    .unwrap();
                                if let Err(error) = serve(stream, respond.as_ref(), &hits) {
                                    eprintln!("fixture: {error}");
                                }
                            });
                        }
                        Err(ref error) if error.kind() == io::ErrorKind::WouldBlock => {
                            std::thread::sleep(Duration::from_millis(5));
                        }
                        Err(error) => panic!("fixture accept failed: {error}"),
                    }
                    if std::time::Instant::now() > deadline {
                        panic!("fixture 超过 30 秒仍在等待请求，测试可能已经挂住");
                    }
                }
            });

            Ok(Self {
                base: format!("http://127.0.0.1:{port}"),
                hits,
                stop,
                server: Some(server),
            })
        }

        pub fn base(&self) -> &str {
            &self.base
        }

        pub fn url(&self, path: &str) -> String {
            format!("{}{path}", self.base)
        }

        /// 已收到的请求行，每项形如 `HEAD /doc`。顺序是到达顺序，不是发送顺序。
        /// 带 sleep 的连接（`HttpReply::hang`）可能在线程里还没退完，所以写入发生在
        /// 回包之前、而不是之后。
        pub fn hits(&self) -> Vec<String> {
            self.hits
                .lock()
                .unwrap()
                .iter()
                .map(|request| request.line.clone())
                .collect()
        }

        /// 每个请求带来的 `User-Agent`（与请求行同一条记录，不会错位）。
        pub fn user_agents(&self) -> Vec<String> {
            self.hits
                .lock()
                .unwrap()
                .iter()
                .map(|request| request.user_agent.clone())
                .collect()
        }

        pub fn shutdown(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
            if let Some(handle) = self.server.take() {
                let _ = handle.join();
            }
        }
    }

    fn serve(
        mut stream: TcpStream,
        respond: &(impl Fn(&str, &str) -> HttpReply + Send + Sync),
        hits: &Arc<Mutex<Vec<HttpRequest>>>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let mut line = String::new();
        let mut reader = BufReader::new(stream.try_clone()?);
        reader.read_line(&mut line)?;
        let mut fields = line.split_whitespace();
        let method = fields.next().unwrap_or("").to_owned();
        let path = fields.next().unwrap_or("").to_owned();
        // 把请求头读干净再记录：UA 只有在真正收到时才可能被断言，而空行是请求结束的
        // 标志。读失败（客户端没发完就断）只丢掉 UA，不影响这条记录存在。
        let mut user_agent = String::new();
        for _ in 0..64 {
            let mut header = String::new();
            if reader.read_line(&mut header).unwrap_or(0) == 0 || header.trim().is_empty() {
                break;
            }
            if let Some((name, value)) = header.split_once(':')
                && name.eq_ignore_ascii_case("user-agent")
            {
                user_agent = value.trim().to_owned();
            }
        }
        hits.lock().unwrap().push(HttpRequest {
            line: format!("{method} {path}"),
            user_agent,
        });

        let reply = respond(&method, &path);
        if reply.silence {
            // 故意不回包：让客户端撞上读超时。不阻塞 accept 循环（每连接一个线程）。
            std::thread::sleep(Duration::from_millis(1500));
            return Ok(());
        }
        let reason = if reply.status == 200 { "OK" } else { "Nope" };
        write!(
            stream,
            "HTTP/1.1 {} {reason}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
            reply.status
        )?;
        stream.flush()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use crate::app::run;
    use crate::cli::{Command, Options};
    use crate::test_helpers::temp_root;

    #[test]
    fn status_json_returns_structured_payload() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("json-status")?;
        let options = Options {
            articles: root.clone(),
            command: Command::Status,
            json: true,
            config: None,
        };

        let output = run(&options)?;

        assert!(
            output.starts_with(
                "{\"command\":\"status\",\"schema_version\":\"status/v1\",\"stages\":["
            )
        );
        assert!(output.contains(r#""stage":"drafts""#));
        assert!(output.contains(r#""stage":"ready""#));
        assert!(output.contains(r#""stage":"published""#));
        assert!(output.contains(r#""next_command":"moonpub new \"你的第一篇文章\"""#));
        assert!(
            output
                .contains(r#""next_step":"create your first article draft to start the workflow""#)
        );

        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn workspace_json_returns_structured_payload() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("json-workspace")?;
        let options = Options {
            articles: root.clone(),
            command: Command::Workspace,
            json: true,
            config: None,
        };

        let output = run(&options)?;

        assert!(output.starts_with("{\"command\":\"workspace\""));
        assert!(output.contains(r#""workspace_kind":"local-publishing-core""#));
        assert!(output.contains(r#""entry_path":"existing-markdown""#));
        assert!(output.contains(r#""next_command":"moonpub new \"你的第一篇文章\"""#));

        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn temp_root_is_unique_across_parallel_callers() -> Result<(), Box<dyn std::error::Error>> {
        let handles: Vec<_> = (0..32)
            .map(|_| {
                std::thread::spawn(|| temp_root("same-name").expect("temp_root should succeed"))
            })
            .collect();
        let mut roots: Vec<_> = handles
            .into_iter()
            .map(|handle| handle.join().expect("thread should not panic"))
            .collect();
        let total = roots.len();
        roots.sort();
        roots.dedup();
        assert_eq!(
            roots.len(),
            total,
            "parallel temp_root calls must not share a directory"
        );
        for root in &roots {
            assert!(root.is_dir(), "{} should exist", root.display());
            fs::remove_dir_all(root)?;
        }
        Ok(())
    }
}
