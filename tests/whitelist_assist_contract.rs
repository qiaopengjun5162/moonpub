//! 微信 IP 白名单 Phase 2 适配层全分支契约测试。
//!
//! 覆盖：策略门控（guide 零浏览器）、初始回执先落/结束时 upsert 单行、
//! 未登录/过期/探测失败/打开失败/取消/保存失败/复核不一致/API 验证失败与成功、
//! 单步等待上限与手动回退引导、只处理唯一最新 IP、回执滚动与无敏感值扫描。
//! 所有测试只用桩页面与本地临时目录，不启动浏览器、不联网、不碰真实微信后台。

use std::cell::RefCell;
use std::fs;
use std::path::PathBuf;
use std::rc::Rc;

use moonpub::wechat_whitelist::{MAX_RECEIPTS, SaveResult, WhitelistPolicy, WhitelistReceiptStore};
use moonpub::whitelist_assist::{
    ApiVerifier, ApiVerifyOutcome, AssistInput, AssistOutcome, AssistRequest, CdpWhitelistPage,
    MAX_BROWSER_STEP_WAIT_SECS, OFFICIAL_PORTAL_URL, PageOpen, PageProbe, PageReadback, PageWrite,
    SessionReadiness, WHITELIST_GUIDE_PATH, WhitelistBrowserPage, local_session_readiness_at,
    run_bounded_step, run_browser_assist,
};

type Log = Rc<RefCell<Vec<String>>>;

fn new_log() -> Log {
    Rc::new(RefCell::new(Vec::new()))
}

fn entries(log: &Log) -> Vec<String> {
    log.borrow().clone()
}

fn count_prefix(log: &Log, prefix: &str) -> usize {
    log.borrow()
        .iter()
        .filter(|entry| entry.starts_with(prefix))
        .count()
}

fn temp_store() -> (tempfile::TempDir, WhitelistReceiptStore) {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = WhitelistReceiptStore::new(dir.path());
    (dir, store)
}

fn request<'a>(target_ip: &'a str, command: &'a str, now: u64) -> AssistRequest<'a> {
    AssistRequest {
        target_ip,
        command,
        policy: WhitelistPolicy::BrowserAssist,
        now,
    }
}

#[derive(Clone)]
struct StubPage {
    probe: PageProbe,
    open: PageOpen,
    write: PageWrite,
    readback: PageReadback,
    log: Log,
    seen_ips: Log,
    history: Vec<String>,
}

impl WhitelistBrowserPage for StubPage {
    fn probe(&mut self) -> PageProbe {
        self.log.borrow_mut().push("probe".to_owned());
        self.probe.clone()
    }

    fn open(&mut self) -> PageOpen {
        self.log.borrow_mut().push("open".to_owned());
        self.open.clone()
    }

    fn add_current_ip(&mut self, target_ip: &str) -> PageWrite {
        self.log.borrow_mut().push(format!("add:{target_ip}"));
        self.seen_ips.borrow_mut().push(target_ip.to_owned());
        self.write.clone()
    }

    fn readback(&mut self, target_ip: &str) -> PageReadback {
        self.log.borrow_mut().push(format!("readback:{target_ip}"));
        self.seen_ips.borrow_mut().push(target_ip.to_owned());
        self.readback.clone()
    }
}

fn happy_page(log: &Log, seen_ips: &Log) -> StubPage {
    StubPage {
        probe: PageProbe::Verified,
        open: PageOpen::Opened,
        write: PageWrite::Saved,
        readback: PageReadback::TargetVisible,
        log: Rc::clone(log),
        seen_ips: Rc::clone(seen_ips),
        history: vec!["9.9.9.9".to_owned(), "8.8.8.8".to_owned()],
    }
}

struct StubInput {
    log: Log,
    confirm_write: bool,
    confirm_api: bool,
}

impl AssistInput for StubInput {
    fn confirm_write(&mut self, target_ip: &str, command: &str) -> bool {
        self.log
            .borrow_mut()
            .push(format!("confirm_write:{target_ip}:{command}"));
        self.confirm_write
    }

    fn confirm_api_verify(&mut self) -> bool {
        self.log.borrow_mut().push("confirm_api".to_owned());
        self.confirm_api
    }
}

fn recording_input(log: &Log, confirm_write: bool, confirm_api: bool) -> StubInput {
    StubInput {
        log: Rc::clone(log),
        confirm_write,
        confirm_api,
    }
}

struct StubVerifier {
    log: Log,
    outcome: ApiVerifyOutcome,
}

impl ApiVerifier for StubVerifier {
    fn verify_once(&mut self) -> ApiVerifyOutcome {
        self.log.borrow_mut().push("verify".to_owned());
        self.outcome.clone()
    }
}

fn recording_verifier(log: &Log, outcome: ApiVerifyOutcome) -> StubVerifier {
    StubVerifier {
        log: Rc::clone(log),
        outcome,
    }
}

struct InitialReceiptProbePage {
    receipts_path: PathBuf,
    saw_initial: bool,
}

impl WhitelistBrowserPage for InitialReceiptProbePage {
    fn probe(&mut self) -> PageProbe {
        let raw = fs::read_to_string(&self.receipts_path).unwrap_or_default();
        self.saw_initial = raw.contains("\"save_result\":\"not_attempted\"")
            && raw.contains("\"user_confirmed_write\":false")
            && raw.contains("\"page_verified\":false")
            && raw.contains("\"api_verified\":false");
        PageProbe::LoginRequired
    }

    fn open(&mut self) -> PageOpen {
        panic!("未登录分支不得继续 open");
    }

    fn add_current_ip(&mut self, _target_ip: &str) -> PageWrite {
        panic!("未登录分支不得写入");
    }

    fn readback(&mut self, _target_ip: &str) -> PageReadback {
        panic!("未登录分支不得复核");
    }
}

#[test]
fn assist_writes_initial_receipt_before_any_action() {
    let (_dir, store) = temp_store();
    let log = new_log();
    let mut page = InitialReceiptProbePage {
        receipts_path: store.receipts_path(),
        saw_initial: false,
    };
    let mut input = recording_input(&log, true, true);
    let mut verifier = recording_verifier(&log, ApiVerifyOutcome::Success);
    let req = request("1.2.3.4", "push", 99);
    let report = run_browser_assist(&req, &mut page, &store, &mut input, &mut verifier);
    assert!(page.saw_initial, "探测前必须先落初始 not_attempted 回执");
    assert_eq!(report.outcome, AssistOutcome::LoginRequired);
    let receipts = store.load_receipts();
    assert_eq!(receipts.len(), 1);
    assert_eq!(receipts[0].save_result, SaveResult::NotAttempted);
    assert!(!receipts[0].user_confirmed_write);
    assert!(entries(&log).is_empty());
}

#[test]
fn assist_guide_policy_is_browser_free_and_writes_no_receipt() {
    let (_dir, store) = temp_store();
    let log = new_log();
    let seen_ips = new_log();
    let mut page = happy_page(&log, &seen_ips);
    let mut input = recording_input(&log, true, true);
    let mut verifier = recording_verifier(&log, ApiVerifyOutcome::Success);
    let req = AssistRequest {
        target_ip: "1.2.3.4",
        command: "push",
        policy: WhitelistPolicy::Guide,
        now: 1,
    };
    let report = run_browser_assist(&req, &mut page, &store, &mut input, &mut verifier);
    assert_eq!(report.outcome, AssistOutcome::PolicyBlocked);
    assert!(report.receipt.is_none());
    assert!(report.api_verdict.is_none());
    assert!(!store.receipts_path().exists());
    assert!(entries(&log).is_empty());
    let guidance = report.guidance.join("\n");
    assert!(guidance.contains(OFFICIAL_PORTAL_URL));
    assert!(guidance.contains(WHITELIST_GUIDE_PATH));
}

#[test]
fn assist_missing_session_returns_not_attempted() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = WhitelistReceiptStore::new(dir.path());
    let log = new_log();
    let missing = dir.path().join("no-such-session.json");
    let mut page = CdpWhitelistPage::with_session_file(Some(missing), false);
    let mut input = recording_input(&log, true, true);
    let mut verifier = recording_verifier(&log, ApiVerifyOutcome::Success);
    let req = request("1.2.3.4", "push", 100);
    let report = run_browser_assist(&req, &mut page, &store, &mut input, &mut verifier);
    assert_eq!(report.outcome, AssistOutcome::LoginRequired);
    let receipt = report.receipt.expect("receipt");
    assert!(!receipt.page_verified);
    assert!(!receipt.user_confirmed_write);
    assert_eq!(receipt.save_result, SaveResult::NotAttempted);
    assert!(!receipt.api_verified);
    assert_eq!(store.load_receipts(), vec![receipt]);
    assert_eq!(count_prefix(&log, "confirm_write"), 0);
    assert_eq!(count_prefix(&log, "verify"), 0);
    assert!(report.guidance.join("\n").contains("moonpub login"));

    let expired = dir.path().join("expired-session.json");
    fs::write(
        &expired,
        r#"[{"domain":".weixin.qq.com","name":"slave_sid","value":"v","expires":1,"session":false}]"#,
    )
    .expect("seed expired");
    assert_eq!(
        local_session_readiness_at(Some(&expired), 1_000),
        SessionReadiness::Expired
    );
    let mut expired_page = CdpWhitelistPage::with_session_file(Some(expired), false);
    let req = request("1.2.3.4", "push", 101);
    let report = run_browser_assist(&req, &mut expired_page, &store, &mut input, &mut verifier);
    assert_eq!(report.outcome, AssistOutcome::LoginRequired);
    assert_eq!(
        report.receipt.expect("receipt").save_result,
        SaveResult::NotAttempted
    );
    assert_eq!(store.load_receipts().len(), 2);
}

#[test]
fn assist_corrupt_session_is_unavailable_soft_failure() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = WhitelistReceiptStore::new(dir.path());
    let corrupt = dir.path().join("corrupt-session.json");
    fs::write(&corrupt, "not json").expect("seed corrupt");
    assert_eq!(
        local_session_readiness_at(Some(&corrupt), 1_000),
        SessionReadiness::Unknown
    );
    let log = new_log();
    let mut page = CdpWhitelistPage::with_session_file(Some(corrupt), false);
    let mut input = recording_input(&log, true, true);
    let mut verifier = recording_verifier(&log, ApiVerifyOutcome::Success);
    let req = request("1.2.3.4", "push", 102);
    let report = run_browser_assist(&req, &mut page, &store, &mut input, &mut verifier);
    assert!(matches!(&report.outcome, AssistOutcome::SoftFailed { .. }));
    let receipt = report.receipt.expect("receipt");
    assert_eq!(receipt.save_result, SaveResult::NotAttempted);
    assert!(!receipt.page_verified);
    assert_eq!(store.load_receipts().len(), 1);
    assert!(report.guidance.join("\n").contains(OFFICIAL_PORTAL_URL));
}

#[test]
fn assist_probe_mismatch_soft_falls_back_without_writes() {
    let probes = [
        (
            PageProbe::PageMismatch {
                reason: "未实测的页面结构".to_owned(),
            },
            "页面结构未匹配",
        ),
        (
            PageProbe::Unavailable {
                reason: "浏览器启动失败".to_owned(),
            },
            "页面探测不可用",
        ),
    ];
    for (index, (probe, needle)) in probes.into_iter().enumerate() {
        let (_dir, store) = temp_store();
        let log = new_log();
        let seen_ips = new_log();
        let mut page = happy_page(&log, &seen_ips);
        page.probe = probe;
        let mut input = recording_input(&log, true, true);
        let mut verifier = recording_verifier(&log, ApiVerifyOutcome::Success);
        let now = 200 + index as u64;
        let req = request("2.2.2.2", "delete-draft", now);
        let report = run_browser_assist(&req, &mut page, &store, &mut input, &mut verifier);
        assert!(matches!(
            &report.outcome,
            AssistOutcome::SoftFailed { reason } if reason.contains(needle)
        ));
        assert_eq!(entries(&log), vec!["probe".to_owned()]);
        let receipt = report.receipt.expect("receipt");
        assert!(!receipt.page_verified);
        assert!(!receipt.user_confirmed_write);
        assert_eq!(receipt.save_result, SaveResult::NotAttempted);
        assert_eq!(store.load_receipts(), vec![receipt]);
        let guidance = report.guidance.join("\n");
        assert!(guidance.contains(OFFICIAL_PORTAL_URL));
        assert!(guidance.contains(WHITELIST_GUIDE_PATH));
        assert!(guidance.contains("2.2.2.2"));
        assert!(guidance.contains("不要累积历史 IP"));
    }
}

#[test]
fn assist_step_timeout_is_bounded_and_cancellable() {
    assert_eq!(MAX_BROWSER_STEP_WAIT_SECS, 15);
    assert_eq!(run_bounded_step(async { Ok::<u8, String>(1) }), Ok(1));
    let (_dir, store) = temp_store();
    let log = new_log();
    let seen_ips = new_log();
    let mut page = happy_page(&log, &seen_ips);
    page.probe = PageProbe::Unavailable {
        reason: "浏览器单步等待超过 15 秒，已取消并软失败".to_owned(),
    };
    let mut input = recording_input(&log, true, true);
    let mut verifier = recording_verifier(&log, ApiVerifyOutcome::Success);
    let req = request("1.2.3.4", "push", 300);
    let report = run_browser_assist(&req, &mut page, &store, &mut input, &mut verifier);
    assert!(matches!(
        &report.outcome,
        AssistOutcome::SoftFailed { reason } if reason.contains("已取消")
    ));
    assert_eq!(
        report.receipt.expect("receipt").save_result,
        SaveResult::NotAttempted
    );
    assert_eq!(entries(&log), vec!["probe".to_owned()]);
    assert!(report.guidance.join("\n").contains("手动路径"));
}

#[test]
fn assist_open_login_required_or_failed_stops_before_confirmation() {
    let cases = [
        (PageOpen::LoginRequired, None),
        (
            PageOpen::Failed {
                reason: "入口不可达".to_owned(),
            },
            Some("打开白名单官方入口失败"),
        ),
    ];
    for (index, (open, needle)) in cases.into_iter().enumerate() {
        let (_dir, store) = temp_store();
        let log = new_log();
        let seen_ips = new_log();
        let mut page = happy_page(&log, &seen_ips);
        page.open = open;
        let mut input = recording_input(&log, true, true);
        let mut verifier = recording_verifier(&log, ApiVerifyOutcome::Success);
        let now = 310 + index as u64;
        let req = request("1.2.3.4", "push", now);
        let report = run_browser_assist(&req, &mut page, &store, &mut input, &mut verifier);
        match needle {
            None => assert_eq!(report.outcome, AssistOutcome::LoginRequired),
            Some(needle) => assert!(matches!(
                &report.outcome,
                AssistOutcome::SoftFailed { reason } if reason.contains(needle)
            )),
        }
        let receipt = report.receipt.expect("receipt");
        assert!(receipt.page_verified);
        assert!(!receipt.user_confirmed_write);
        assert_eq!(receipt.save_result, SaveResult::NotAttempted);
        assert_eq!(entries(&log), vec!["probe".to_owned(), "open".to_owned()]);
    }
}

#[test]
fn assist_only_targets_latest_ip_never_history() {
    let (_dir, store) = temp_store();
    let log = new_log();
    let seen_ips = new_log();
    let mut page = happy_page(&log, &seen_ips);
    let history_before = page.history.clone();
    let mut input = recording_input(&log, true, false);
    let mut verifier = recording_verifier(&log, ApiVerifyOutcome::Success);
    let req = request("2.2.2.2", "push", 400);
    let report = run_browser_assist(&req, &mut page, &store, &mut input, &mut verifier);
    assert_eq!(
        report.outcome,
        AssistOutcome::Completed {
            save_result: SaveResult::ReadbackVerified
        }
    );
    assert_eq!(
        *seen_ips.borrow(),
        vec!["2.2.2.2".to_owned(), "2.2.2.2".to_owned()]
    );
    assert_eq!(count_prefix(&log, "add:"), 1);
    let log_entries = entries(&log);
    assert!(log_entries.iter().any(|entry| entry == "add:2.2.2.2"));
    assert!(
        !log_entries
            .iter()
            .any(|entry| entry.contains("9.9.9.9") || entry.contains("8.8.8.8"))
    );
    assert_eq!(page.history, history_before);
    let guidance = report.guidance.join("\n");
    assert!(guidance.contains("2.2.2.2"));
    assert!(!guidance.contains("9.9.9.9"));
    assert!(!guidance.contains("8.8.8.8"));
    assert_eq!(report.receipt.expect("receipt").target_ip, "2.2.2.2");
}

#[test]
fn assist_requires_confirmation_before_any_write() {
    let (_dir, store) = temp_store();
    let log = new_log();
    let seen_ips = new_log();
    let mut page = happy_page(&log, &seen_ips);
    let mut input = recording_input(&log, true, false);
    let mut verifier = recording_verifier(&log, ApiVerifyOutcome::Success);
    let req = request("2.2.2.2", "push", 500);
    let report = run_browser_assist(&req, &mut page, &store, &mut input, &mut verifier);
    assert_eq!(
        entries(&log),
        vec![
            "probe".to_owned(),
            "open".to_owned(),
            "confirm_write:2.2.2.2:push".to_owned(),
            "add:2.2.2.2".to_owned(),
            "readback:2.2.2.2".to_owned(),
            "confirm_api".to_owned(),
        ]
    );
    assert_eq!(count_prefix(&log, "confirm_write"), 1);
    assert_eq!(count_prefix(&log, "add:"), 1);
    assert!(report.receipt.expect("receipt").user_confirmed_write);
}

#[test]
fn assist_cancel_never_writes() {
    let (_dir, store) = temp_store();
    let log = new_log();
    let seen_ips = new_log();
    let mut page = happy_page(&log, &seen_ips);
    let mut input = recording_input(&log, false, true);
    let mut verifier = recording_verifier(&log, ApiVerifyOutcome::Success);
    let req = request("1.2.3.4", "push", 600);
    let report = run_browser_assist(&req, &mut page, &store, &mut input, &mut verifier);
    assert_eq!(report.outcome, AssistOutcome::Cancelled);
    assert_eq!(
        entries(&log),
        vec![
            "probe".to_owned(),
            "open".to_owned(),
            "confirm_write:1.2.3.4:push".to_owned(),
        ]
    );
    assert_eq!(count_prefix(&log, "add:"), 0);
    assert_eq!(count_prefix(&log, "readback:"), 0);
    assert_eq!(count_prefix(&log, "verify"), 0);
    assert!(seen_ips.borrow().is_empty());
    let receipt = report.receipt.expect("receipt");
    assert!(!receipt.user_confirmed_write);
    assert_eq!(receipt.save_result, SaveResult::NotAttempted);
    assert!(!receipt.api_verified);
    assert!(report.api_verdict.is_none());
    assert_eq!(store.load_receipts(), vec![receipt]);
    assert!(report.guidance.join("\n").contains("已取消"));
}

#[test]
fn assist_save_failure_keeps_not_attempted() {
    let (_dir, store) = temp_store();
    let log = new_log();
    let seen_ips = new_log();
    let mut page = happy_page(&log, &seen_ips);
    page.write = PageWrite::Failed {
        reason: "保存按钮不可用".to_owned(),
    };
    let mut input = recording_input(&log, true, true);
    let mut verifier = recording_verifier(&log, ApiVerifyOutcome::Success);
    let req = request("1.2.3.4", "push", 700);
    let report = run_browser_assist(&req, &mut page, &store, &mut input, &mut verifier);
    assert!(matches!(
        &report.outcome,
        AssistOutcome::SaveFailed { reason } if reason.contains("保存按钮不可用")
    ));
    assert_eq!(count_prefix(&log, "readback:"), 0);
    assert_eq!(count_prefix(&log, "confirm_api"), 0);
    assert_eq!(count_prefix(&log, "verify"), 0);
    let receipt = report.receipt.expect("receipt");
    assert!(receipt.page_verified);
    assert!(receipt.user_confirmed_write);
    assert_eq!(receipt.save_result, SaveResult::NotAttempted);
    assert!(!receipt.api_verified);
    assert!(report.guidance.join("\n").contains("保存当前 IP 失败"));
}

#[test]
fn assist_write_login_required_midflow_stops_without_readback() {
    let (_dir, store) = temp_store();
    let log = new_log();
    let seen_ips = new_log();
    let mut page = happy_page(&log, &seen_ips);
    page.write = PageWrite::LoginRequired;
    let mut input = recording_input(&log, true, true);
    let mut verifier = recording_verifier(&log, ApiVerifyOutcome::Success);
    let req = request("1.2.3.4", "push", 710);
    let report = run_browser_assist(&req, &mut page, &store, &mut input, &mut verifier);
    assert_eq!(report.outcome, AssistOutcome::LoginRequired);
    assert_eq!(count_prefix(&log, "readback:"), 0);
    assert_eq!(count_prefix(&log, "verify"), 0);
    let receipt = report.receipt.expect("receipt");
    assert!(receipt.user_confirmed_write);
    assert_eq!(receipt.save_result, SaveResult::NotAttempted);
    assert!(report.guidance.join("\n").contains("moonpub login"));
}

#[test]
fn assist_readback_mismatch_is_not_success() {
    let cases = [
        (
            PageReadback::TargetMissing,
            SaveResult::ReadbackMismatch,
            "未看到目标 IP",
        ),
        (
            PageReadback::Unreadable {
                reason: "刷新超时".to_owned(),
            },
            SaveResult::SavedUnverified,
            "无法读取复核结果",
        ),
    ];
    for (index, (readback, expected, needle)) in cases.into_iter().enumerate() {
        let (_dir, store) = temp_store();
        let log = new_log();
        let seen_ips = new_log();
        let mut page = happy_page(&log, &seen_ips);
        page.readback = readback;
        let mut input = recording_input(&log, true, false);
        let mut verifier = recording_verifier(&log, ApiVerifyOutcome::Success);
        let now = 800 + index as u64;
        let req = request("1.2.3.4", "push", now);
        let report = run_browser_assist(&req, &mut page, &store, &mut input, &mut verifier);
        assert_eq!(
            report.outcome,
            AssistOutcome::Completed {
                save_result: expected
            }
        );
        let receipt = report.receipt.expect("receipt");
        assert_eq!(receipt.save_result, expected);
        assert!(receipt.user_confirmed_write);
        let guidance = report.guidance.join("\n");
        assert!(guidance.contains(needle));
        assert!(guidance.contains("不得当作已解决"));
        assert_eq!(store.load_receipts(), vec![receipt]);
    }
}

#[test]
fn assist_optional_api_verification_runs_at_most_once() {
    let (_dir, store) = temp_store();
    let cases = [
        (false, ApiVerifyOutcome::Success, None, false, 0usize),
        (
            true,
            ApiVerifyOutcome::StillBlocked {
                current_ip: Some("3.3.3.3".to_owned()),
            },
            Some(ApiVerifyOutcome::StillBlocked {
                current_ip: Some("3.3.3.3".to_owned()),
            }),
            false,
            1,
        ),
        (
            true,
            ApiVerifyOutcome::Failed {
                reason: "网络错误".to_owned(),
            },
            Some(ApiVerifyOutcome::Failed {
                reason: "网络错误".to_owned(),
            }),
            false,
            1,
        ),
        (
            true,
            ApiVerifyOutcome::Success,
            Some(ApiVerifyOutcome::Success),
            true,
            1,
        ),
    ];
    for (index, (confirm_api, outcome, expected_verdict, expected_verified, expected_calls)) in
        cases.into_iter().enumerate()
    {
        let log = new_log();
        let seen_ips = new_log();
        let mut page = happy_page(&log, &seen_ips);
        let mut input = recording_input(&log, true, confirm_api);
        let mut verifier = recording_verifier(&log, outcome.clone());
        let now = 900 + index as u64;
        let req = request("1.2.3.4", "push", now);
        let report = run_browser_assist(&req, &mut page, &store, &mut input, &mut verifier);
        assert_eq!(
            report.outcome,
            AssistOutcome::Completed {
                save_result: SaveResult::ReadbackVerified
            }
        );
        assert_eq!(report.api_verdict, expected_verdict);
        assert_eq!(count_prefix(&log, "verify"), expected_calls);
        let receipt = report.receipt.expect("receipt");
        assert_eq!(receipt.api_verified, expected_verified);
        match &outcome {
            ApiVerifyOutcome::Success if confirm_api => {
                assert!(report.guidance.join("\n").contains("API 验证通过"));
            }
            ApiVerifyOutcome::StillBlocked {
                current_ip: Some(ip),
            } if confirm_api => {
                let guidance = report.guidance.join("\n");
                assert!(guidance.contains("仍返回 40164"));
                assert!(guidance.contains(ip));
                assert!(guidance.contains("不自动重试"));
            }
            ApiVerifyOutcome::Failed { reason } if confirm_api => {
                assert!(report.guidance.join("\n").contains(reason));
            }
            _ => {}
        }
        assert_eq!(
            store
                .load_receipts()
                .iter()
                .filter(|item| item.timestamp == now)
                .count(),
            1
        );
    }
}

#[test]
fn assist_receipt_is_upserted_single_row_per_run() {
    let (_dir, store) = temp_store();
    let log = new_log();
    let seen_ips = new_log();

    let mut login_page = happy_page(&log, &seen_ips);
    login_page.probe = PageProbe::LoginRequired;
    let mut input = recording_input(&log, true, false);
    let mut verifier = recording_verifier(&log, ApiVerifyOutcome::Success);
    let req = request("1.2.3.4", "push", 100);
    let first = run_browser_assist(&req, &mut login_page, &store, &mut input, &mut verifier);
    assert_eq!(first.outcome, AssistOutcome::LoginRequired);

    let mut page = happy_page(&log, &seen_ips);
    let req = request("1.2.3.4", "push", 101);
    let second = run_browser_assist(&req, &mut page, &store, &mut input, &mut verifier);
    assert_eq!(
        second.outcome,
        AssistOutcome::Completed {
            save_result: SaveResult::ReadbackVerified
        }
    );
    assert_eq!(store.load_receipts().len(), 2);

    let mut cancelled_page = happy_page(&log, &seen_ips);
    let mut cancel_input = recording_input(&log, false, false);
    let req = request("1.2.3.4", "push", 101);
    let third = run_browser_assist(
        &req,
        &mut cancelled_page,
        &store,
        &mut cancel_input,
        &mut verifier,
    );
    assert_eq!(third.outcome, AssistOutcome::Cancelled);

    let receipts = store.load_receipts();
    assert_eq!(receipts.len(), 2);
    assert_eq!(receipts[0].timestamp, 100);
    assert_eq!(receipts[0].save_result, SaveResult::NotAttempted);
    assert_eq!(receipts[1].timestamp, 101);
    assert_eq!(receipts[1].save_result, SaveResult::NotAttempted);
    assert!(!receipts[1].user_confirmed_write);
    assert_eq!(
        receipts.iter().filter(|item| item.timestamp == 101).count(),
        1
    );
    assert_eq!(
        fs::read_to_string(store.receipts_path())
            .unwrap()
            .lines()
            .count(),
        2
    );
}

#[test]
fn assist_receipt_rotation_keeps_latest_fifty() {
    let (dir, store) = temp_store();
    let log = new_log();
    let seen_ips = new_log();
    let mut input = recording_input(&log, true, false);
    let mut verifier = recording_verifier(&log, ApiVerifyOutcome::Success);
    for now in 0..55u64 {
        let mut page = happy_page(&log, &seen_ips);
        let req = request("1.2.3.4", "push", now);
        let report = run_browser_assist(&req, &mut page, &store, &mut input, &mut verifier);
        assert_eq!(
            report.outcome,
            AssistOutcome::Completed {
                save_result: SaveResult::ReadbackVerified
            }
        );
    }
    let receipts = store.load_receipts();
    assert_eq!(receipts.len(), MAX_RECEIPTS);
    assert_eq!(receipts.first().unwrap().timestamp, 5);
    assert_eq!(receipts.last().unwrap().timestamp, 54);
    let raw = fs::read_to_string(store.receipts_path()).expect("receipts file");
    assert_eq!(raw.lines().count(), MAX_RECEIPTS);
    drop(dir);
}

#[test]
fn assist_receipts_never_contain_sensitive_values() {
    let (_dir, store) = temp_store();
    let log = new_log();
    let seen_ips = new_log();
    let mut page = happy_page(&log, &seen_ips);
    let mut input = recording_input(&log, true, true);
    let mut verifier = recording_verifier(&log, ApiVerifyOutcome::Success);
    let req = request("1.2.3.4", "push", 1_234);
    let report = run_browser_assist(&req, &mut page, &store, &mut input, &mut verifier);
    let raw = fs::read_to_string(store.receipts_path()).expect("receipts file");
    let guidance = report.guidance.join("\n");
    let json: serde_json::Value =
        serde_json::from_str(raw.lines().next().expect("one line")).expect("receipt json");
    let mut keys: Vec<&str> = json
        .as_object()
        .expect("receipt object")
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        vec![
            "api_verified",
            "command",
            "page_verified",
            "save_result",
            "schema_version",
            "target_ip",
            "timestamp",
            "user_confirmed_write",
        ]
    );
    for sample in [
        "WECHAT_APPID",
        "WECHAT_SECRET",
        "access_token",
        "cookie",
        "password",
        "authorization",
        "Bearer ",
        "secret=",
        "token=",
    ] {
        assert!(!raw.contains(sample), "receipt leaked {sample}");
        assert!(!guidance.contains(sample), "guidance leaked {sample}");
    }
}

#[test]
fn assist_invalid_ip_or_missing_command_soft_fails_without_receipt() {
    let (_dir, store) = temp_store();
    let log = new_log();
    let seen_ips = new_log();
    let mut page = happy_page(&log, &seen_ips);
    let mut input = recording_input(&log, true, true);
    let mut verifier = recording_verifier(&log, ApiVerifyOutcome::Success);

    let req = request("not-an-ip", "push", 1);
    let report = run_browser_assist(&req, &mut page, &store, &mut input, &mut verifier);
    assert!(matches!(
        &report.outcome,
        AssistOutcome::SoftFailed { reason } if reason.contains("不是合法 IP")
    ));
    assert!(report.receipt.is_none());
    assert!(!store.receipts_path().exists());

    let req = request(" 1.2.3.4 ", "   ", 2);
    let report = run_browser_assist(&req, &mut page, &store, &mut input, &mut verifier);
    assert!(matches!(
        &report.outcome,
        AssistOutcome::SoftFailed { reason } if reason.contains("命令名")
    ));
    assert!(report.receipt.is_none());
    assert!(!store.receipts_path().exists());
    assert!(entries(&log).is_empty());
    assert!(report.guidance.join("\n").contains(OFFICIAL_PORTAL_URL));
}

#[test]
fn assist_unwritable_initial_receipt_blocks_browser() {
    let dir = tempfile::tempdir().expect("tempdir");
    let blocker = dir.path().join("occupied");
    fs::write(&blocker, "not a directory").expect("seed blocker");
    let store = WhitelistReceiptStore::new(blocker);
    let log = new_log();
    let seen_ips = new_log();
    let mut page = happy_page(&log, &seen_ips);
    let mut input = recording_input(&log, true, true);
    let mut verifier = recording_verifier(&log, ApiVerifyOutcome::Success);
    let req = request("1.2.3.4", "push", 3);
    let report = run_browser_assist(&req, &mut page, &store, &mut input, &mut verifier);
    assert!(matches!(
        &report.outcome,
        AssistOutcome::SoftFailed { reason } if reason.contains("初始回执")
    ));
    assert!(report.receipt.is_none());
    assert!(report.receipt_error.is_some());
    assert!(entries(&log).is_empty());
    assert!(report.guidance.join("\n").contains(OFFICIAL_PORTAL_URL));
}
