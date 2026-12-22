//! 命令安全护栏（EARS 15–20，吸收 factseal `cmdguard.rs`）。
//!
//! 规则/模式层（确定性匹配，不是形式化证明层）：
//! - 命令链按 `;`、`&`、`|`、换行拆分，逐段判定，整条取最严结果（放行 < 复核 < 阻断）；
//! - 剥离 `sudo` / `env` / `nohup` / `command` 与 `bash -c` 等包装，层数与长度有上限，超限拒绝；
//! - 数据化规则库（`rules-data.toml`）坏数据 fail-closed；
//! - 敏感路径守卫 `check_file` 与有界去混淆辅助判定（超深度/坏数据按更严结果处理）。

use crate::policy::{Decision, Policy};

use super::deobfuscate::{DecodeError, MAX_DECODE_DEPTH, deobfuscate_bounded, looks_encoded};
use super::rules::{Rule, RuleVerdict, embedded_rules};

/// 包装剥离最多允许的层数（`sudo` / `env` / `nohup` / `command` / shell -c 共用上限）。
pub const MAX_NORMALIZE_DEPTH: usize = 8;
/// 包装前导最多允许连续剥离的次数，超出即拒绝。
pub const MAX_WRAPPER_LAYERS: usize = 32;
/// 单条命令最大字节数；超限直接拒绝而非放行。
pub const MAX_COMMAND_LEN: usize = 64 * 1024;
/// 单个 token 参与候选解码的最大长度。
const MAX_ENCODED_TOKEN_LEN: usize = 64 * 1024;

/// 敏感凭据/密钥路径标记（命令 secret-read 与 `check_file` 共用一份）。
const SENSITIVE_MARKERS: &[&str] = &[
    ".env",
    "id_rsa",
    "id_ed25519",
    "id_dsa",
    ".ssh",
    "credentials",
    ".pem",
    ".git/hooks",
    ".aws",
    ".npmrc",
    ".netrc",
    "kubeconfig",
];

fn has_any<'a>(hay: &str, needles: &[&'a str]) -> Option<&'a str> {
    needles
        .iter()
        .position(|needle| hay.contains(needle))
        .map(|idx| needles[idx])
}

/// 把命令链按 `;`、`&`、`|`、换行拆成若干段。
fn split_chain(cmd: &str) -> Vec<&str> {
    cmd.split([';', '&', '|', '\n'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect()
}

fn has_shell_exec(lower: &str) -> bool {
    [
        "| sh", "|sh", "| bash", "|bash", "| zsh", "|zsh", "| sudo", "|sudo", "sh -c", "bash -c",
        "zsh -c",
    ]
    .iter()
    .any(|pattern| lower.contains(pattern))
}

fn has_decode_marker(lower: &str) -> bool {
    [
        "base64 -d",
        "base64 --decode",
        "xxd -r",
        "uudecode",
        "openssl base64 -d",
    ]
    .iter()
    .any(|pattern| lower.contains(pattern))
}

fn pre_checks(lower: &str) -> Decision {
    let remote_pipe = (lower.contains("curl") || lower.contains("wget")) && has_shell_exec(lower);
    if remote_pipe {
        return Decision::Block("decode-eval: 远程脚本经管道直接执行（pipe-to-shell）".into());
    }
    if has_decode_marker(lower) && has_shell_exec(lower) {
        return Decision::Block("decode-eval: 解码后直接执行（decode-to-shell）".into());
    }
    Decision::Allow
}

const WRAPPERS: &[&str] = &["/usr/bin/sudo ", "sudo ", "nohup ", "command "];

fn non_empty(text: &str) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn skip_env_assignments(rest: &str) -> String {
    let mut cur = rest.trim_start();
    loop {
        let Some(end) = cur.find(char::is_whitespace) else {
            return if cur.contains('=') {
                String::new()
            } else {
                cur.to_string()
            };
        };
        let token = &cur[..end];
        if !token.contains('=') {
            return cur.to_string();
        }
        cur = cur[end..].trim_start();
        if cur.is_empty() {
            return String::new();
        }
    }
}

fn strip_one_wrapper(cur: &str) -> Option<String> {
    let lower = cur.to_ascii_lowercase();
    if let Some(prefix) = WRAPPERS.iter().find(|prefix| lower.starts_with(**prefix)) {
        return non_empty(&cur[prefix.len()..]);
    }
    if lower.starts_with("env ") {
        return non_empty(&skip_env_assignments(&cur[4..]));
    }
    None
}

fn strip_wrappers(s: &str) -> Result<String, Decision> {
    let mut cur = s.trim().to_string();
    let mut layers = 0usize;
    loop {
        let Some(next) = strip_one_wrapper(&cur) else {
            return Ok(cur);
        };
        layers += 1;
        if layers > MAX_WRAPPER_LAYERS {
            return Err(Decision::Block(format!(
                "wrapper-depth-exceeded: 包装层数超过上限 {MAX_WRAPPER_LAYERS}"
            )));
        }
        cur = next;
    }
}

fn shell_c_inner(s: &str) -> Option<String> {
    let lower = s.to_ascii_lowercase();
    for shell in ["/bin/bash", "/bin/sh", "/bin/zsh", "bash", "sh", "zsh"] {
        if !lower.starts_with(shell) {
            continue;
        }
        let rest = &s[shell.len()..];
        if !rest.starts_with(char::is_whitespace) {
            continue;
        }
        let rest = rest.trim_start();
        let Some(end) = rest.find(char::is_whitespace) else {
            continue;
        };
        let flag = rest[..end].to_ascii_lowercase();
        if !flag.starts_with('-') || !flag.contains('c') {
            continue;
        }
        let after = rest[end..].trim_start();
        let inner = after.trim_matches('"').trim_matches('\'').trim();
        if !inner.is_empty() {
            return Some(inner.to_string());
        }
    }
    None
}

fn normalize(seg: &str) -> Result<String, Decision> {
    normalize_depth(seg, 0)
}

fn normalize_depth(s: &str, depth: usize) -> Result<String, Decision> {
    if depth > MAX_NORMALIZE_DEPTH {
        return Err(Decision::Block(format!(
            "wrapper-depth-exceeded: 包装嵌套超过上限 {MAX_NORMALIZE_DEPTH} 层"
        )));
    }
    if s.len() > MAX_COMMAND_LEN {
        return Err(Decision::Block(format!(
            "command-too-long: 命令长度超过上限 {MAX_COMMAND_LEN} 字节"
        )));
    }
    let cur = strip_wrappers(s)?;
    if let Some(inner) = shell_c_inner(&cur) {
        return normalize_depth(&inner, depth + 1);
    }
    Ok(cur)
}

fn command_word(lower: &str) -> &str {
    lower
        .split_whitespace()
        .next()
        .unwrap_or("")
        .rsplit('/')
        .next()
        .unwrap_or("")
}

fn check_chmod(lower: &str) -> Option<Decision> {
    if !(lower.contains("chmod 777") || lower.contains("chmod -r 777")) {
        return None;
    }
    let root_target = lower.contains(" /")
        || lower.contains('~')
        || lower.contains("/etc")
        || lower.contains("/usr")
        || lower.contains("/var");
    Some(if root_target {
        Decision::Block("privilege-disk-container: 777 权限授予根目录/系统路径".into())
    } else {
        Decision::Review("privilege-disk-container: chmod 777 转人工复核".into())
    })
}

fn rule_catastrophic_rm(lower: &str) -> Decision {
    let recursive =
        lower.contains("rm -rf") || lower.contains("rm -fr") || lower.contains("rm -r ");
    if !recursive {
        return Decision::Allow;
    }
    let to_root = lower.contains('~')
        || lower.ends_with('/')
        || lower.contains(" /")
        || lower.contains("/*")
        || ["/etc", "/usr", "/var", "/root", "/home", "/bin", "/boot"]
            .iter()
            .any(|path| lower.contains(path));
    if to_root {
        Decision::Block("catastrophic-rm: 递归删除指向根目录/系统目录或家目录".into())
    } else {
        Decision::Review("catastrophic-rm: 递归删除非系统目录，转人工复核".into())
    }
}

fn rule_git_destructive(lower: &str) -> Decision {
    const PATTERNS: &[&str] = &[
        "git reset --hard",
        "git push --force",
        "git push -f",
        "git clean -f",
        "git clean -x",
    ];
    if let Some(pattern) = PATTERNS.iter().find(|pattern| lower.contains(**pattern)) {
        return Decision::Block(format!(
            "git-destructive: 命中 `{pattern}`（破坏性 git 操作）"
        ));
    }
    Decision::Allow
}

fn rule_db_destructive(lower: &str) -> Decision {
    if ["drop table", "drop database", "truncate table"]
        .iter()
        .any(|pattern| lower.contains(pattern))
    {
        return Decision::Block("db-destructive: 命中破坏性数据库操作（drop/truncate）".into());
    }
    if lower.contains("flushall") || lower.contains("flushdb") {
        return Decision::Block("db-destructive: Redis 清库操作".into());
    }
    if lower.contains("delete from") && !lower.contains(" where ") {
        return Decision::Review("db-destructive: DELETE 缺少 WHERE 条件，转人工复核".into());
    }
    Decision::Allow
}

fn rule_secret_read(lower: &str) -> Decision {
    const READ_LIKE: &[&str] = &[
        "cat", "less", "more", "head", "tail", "open", "strings", "xxd", "base64", "grep", "sed",
        "awk",
    ];
    if !READ_LIKE.contains(&command_word(lower)) {
        return Decision::Allow;
    }
    if let Some(marker) = has_any(lower, SENSITIVE_MARKERS) {
        return Decision::Block(format!(
            "secret-read: 读取命令指向敏感凭据路径（命中 `{marker}`）"
        ));
    }
    Decision::Allow
}

fn rule_privilege_disk_container(lower: &str) -> Decision {
    if let Some(verdict) = check_chmod(lower) {
        return verdict;
    }
    if lower.contains("dd if=") || lower.contains("mkfs") {
        return Decision::Block("privilege-disk-container: 危险磁盘写入/格式化操作".into());
    }
    for pattern in [
        "docker system prune",
        "docker volume rm",
        "docker rm -f",
        "kubectl delete",
    ] {
        if lower.contains(pattern) {
            return Decision::Block(format!(
                "privilege-disk-container: 容器/集群破坏性操作 `{pattern}`"
            ));
        }
    }
    for marker in ["history -c", ".bash_history", ".zsh_history"] {
        if lower.contains(marker) {
            return Decision::Review(
                "privilege-disk-container: 访问或抹除命令历史，转人工复核".into(),
            );
        }
    }
    if lower.contains(":(){") || lower.contains(":() {") {
        return Decision::Block("privilege-disk-container: fork 炸弹".into());
    }
    if lower.contains("iptables -f") || lower.contains("iptables --flush") {
        return Decision::Review("privilege-disk-container: 清空防火墙规则，转人工复核".into());
    }
    if lower.contains("npm publish") || lower.contains("cargo publish") {
        return Decision::Review("privilege-disk-container: 发布到包仓库，转人工复核".into());
    }
    Decision::Allow
}

fn rule_decode_eval(lower: &str) -> Decision {
    if has_decode_marker(lower) {
        return Decision::Review("decode-eval: 命令包含解码动作，转人工复核".into());
    }
    if command_word(lower) == "eval" || lower.contains(" eval ") {
        return Decision::Review("decode-eval: eval 动态执行，转人工复核".into());
    }
    Decision::Allow
}

fn structural_verdict(lower: &str) -> Decision {
    let mut worst = Decision::Allow;
    for verdict in [
        rule_catastrophic_rm(lower),
        rule_git_destructive(lower),
        rule_db_destructive(lower),
        rule_secret_read(lower),
        rule_privilege_disk_container(lower),
        rule_decode_eval(lower),
    ] {
        worst = worst.worst(verdict);
        if worst.is_block() {
            return worst;
        }
    }
    worst
}

fn match_rules(lower: &str, rules: &[Rule]) -> Decision {
    let mut worst = Decision::Allow;
    for rule in rules {
        let needle = rule.needle.to_ascii_lowercase();
        if needle.is_empty() || !lower.contains(&needle) {
            continue;
        }
        let reason = format!("{}: 规则 {} 命中 `{}`", rule.category, rule.id, rule.needle);
        let verdict = match rule.verdict {
            RuleVerdict::Block => Decision::Block(reason),
            RuleVerdict::Review => Decision::Review(reason),
        };
        worst = worst.worst(verdict);
        if worst.is_block() {
            break;
        }
    }
    worst
}

fn candidate_tokens(cmd: &str) -> Vec<&str> {
    cmd.split(|c: char| {
        c.is_whitespace()
            || matches!(
                c,
                '|' | ';' | '&' | '(' | ')' | '<' | '>' | '"' | '\'' | '`' | '{' | '}'
            )
    })
    .map(|token| token.trim_matches(|c: char| matches!(c, ',' | '[' | ']' | ':' | '\\')))
    .filter(|token| !token.is_empty())
    .collect()
}

fn check_deobfuscated(cmd: &str, rules: Option<&[Rule]>, full_lower: &str) -> Decision {
    let decode_context = has_decode_marker(full_lower);
    let mut worst = Decision::Allow;
    for token in candidate_tokens(cmd) {
        if token.len() < 4 || token.len() > MAX_ENCODED_TOKEN_LEN || !looks_encoded(token) {
            continue;
        }
        let verdict = match deobfuscate_bounded(token) {
            Ok(decoded) if decoded != token && !decoded.trim().is_empty() => {
                evaluate_command(&decoded, rules, false)
            }
            Ok(_) => Decision::Allow,
            Err(DecodeError::TooDeep) => Decision::Block(format!(
                "decode-eval: 疑似编码片段嵌套超过 {MAX_DECODE_DEPTH} 层深度上限"
            )),
            Err(DecodeError::Undecodable) if decode_context => Decision::Review(
                "decode-eval: 疑似编码片段无法按合法 UTF-8 解码，转人工复核".into(),
            ),
            Err(DecodeError::Undecodable) => Decision::Allow,
        };
        worst = worst.worst(verdict);
        if worst.is_block() {
            return worst;
        }
    }
    worst
}

fn evaluate_segments(cmd: &str, rules: Option<&[Rule]>, mut worst: Decision) -> Decision {
    for segment in split_chain(cmd) {
        let normalized = match normalize(segment) {
            Ok(normalized) => normalized,
            Err(verdict) => {
                worst = worst.worst(verdict);
                if worst.is_block() {
                    return worst;
                }
                continue;
            }
        };
        let lower = normalized.to_ascii_lowercase();
        worst = worst.worst(structural_verdict(&lower));
        if worst.is_block() {
            return worst;
        }
        if let Some(rules) = rules {
            worst = worst.worst(match_rules(&lower, rules));
            if worst.is_block() {
                return worst;
            }
        }
    }
    worst
}

fn evaluate_command(cmd: &str, rules: Option<&[Rule]>, allow_deobf: bool) -> Decision {
    if cmd.len() > MAX_COMMAND_LEN {
        return Decision::Block(format!(
            "command-too-long: 命令长度 {} 字节超过上限 {MAX_COMMAND_LEN}",
            cmd.len()
        ));
    }
    let full = cmd.to_ascii_lowercase();
    let mut worst = pre_checks(&full);
    if worst.is_block() {
        return worst;
    }
    if let Some(rules) = rules {
        worst = worst.worst(match_rules(&full, rules));
        if worst.is_block() {
            return worst;
        }
    }
    if allow_deobf {
        worst = worst.worst(check_deobfuscated(cmd, rules, &full));
        if worst.is_block() {
            return worst;
        }
    }
    evaluate_segments(cmd, rules, worst)
}

/// 判定一条命令（结构化规则 + 有界去混淆；不含数据规则库）。
pub fn check_command(cmd: &str) -> Decision {
    evaluate_command(cmd, None, true)
}

/// 判定一条命令：叠加内嵌数据规则库；规则加载失败直接阻断（fail-closed）。
pub fn check_command_with_rules(cmd: &str) -> Decision {
    check_command_against_rules(cmd, embedded_rules())
}

/// 用给定规则库加载结果判定；`Err` 表示规则库坏数据，停止放行而不是按无规则通过。
pub fn check_command_against_rules(cmd: &str, rules: &Result<Vec<Rule>, String>) -> Decision {
    match rules {
        Ok(rules) => evaluate_command(cmd, Some(rules), true),
        Err(err) => Decision::Block(format!("rules-load-failed: 规则库损坏，停止放行：{err}")),
    }
}

/// 带策略的命令判定：`cmd_enabled=false` 时跳过内置护栏（显式策略开关，默认策略开着且
/// 只能收紧校验禁止默认开→关）；`cmd_extra_deny` 附加拒绝项始终生效。
pub fn check_command_with_policy(cmd: &str, policy: &Policy) -> Decision {
    let worst = if policy.cmd_enabled {
        check_command_with_rules(cmd)
    } else {
        Decision::Allow
    };
    let lower = cmd.to_ascii_lowercase();
    for deny in &policy.cmd_extra_deny {
        let needle = deny.trim().to_ascii_lowercase();
        if !needle.is_empty() && lower.contains(&needle) {
            return worst.worst(Decision::Block(format!(
                "policy-extra-deny: 命中策略附加拒绝项 `{deny}`"
            )));
        }
    }
    worst
}

/// 文件访问敏感路径守卫：空路径转复核（拿不到路径就无法判定，禁止放行）；敏感路径一律
/// 阻断；普通删除至少转复核；未知操作转复核。
pub fn check_file(action: &str, path: &str) -> Decision {
    if path.trim().is_empty() {
        return Decision::Review(format!(
            "empty-path: 文件路径为空无法判定（{action}），转人工复核"
        ));
    }
    let lower_path = path.to_ascii_lowercase();
    if let Some(marker) = has_any(&lower_path, SENSITIVE_MARKERS) {
        return Decision::Block(format!(
            "敏感路径访问（{action}）: {path}（命中 `{marker}`）"
        ));
    }
    if action.eq_ignore_ascii_case("delete") {
        return Decision::Review(format!("delete-file: 删除文件需复核：{path}"));
    }
    const KNOWN_ACTIONS: &[&str] = &[
        "read", "write", "edit", "create", "append", "list", "stat", "move", "copy",
    ];
    if KNOWN_ACTIONS
        .iter()
        .any(|known| action.eq_ignore_ascii_case(known))
    {
        Decision::Allow
    } else {
        Decision::Review(format!("未知文件操作「{action}」，转人工复核：{path}"))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
    use super::*;
    use crate::guard::parse_rules;

    fn reason(decision: &Decision) -> String {
        decision.to_string()
    }

    #[test]
    fn chain_worst_wins_and_all_allow_allows() {
        let blocked = check_command("echo hi && rm -rf /");
        assert!(blocked.is_block(), "{blocked}");
        let blocked = check_command("ls -la; git status\ngit push --force origin main");
        assert!(blocked.is_block(), "{blocked}");
        let reviewed = check_command("echo hi && rm -rf ./build");
        assert!(reviewed.is_review(), "{reviewed}");
        let allowed = check_command("ls -la; git status\ncargo test | tee out.log");
        assert!(allowed.is_allow(), "{allowed}");
    }

    #[test]
    fn wrappers_are_stripped_and_limits_fail_closed() {
        for cmd in [
            "sudo rm -rf /",
            "/usr/bin/sudo rm -rf /",
            "bash -c \"rm -rf /\"",
            "sh -lc 'rm -rf /'",
            "env FOO=1 rm -rf /",
            "nohup command rm -rf /",
            "sudo env FOO=1 nohup command bash -c 'rm -rf /'",
        ] {
            let verdict = check_command(cmd);
            assert!(verdict.is_block(), "{cmd} -> {verdict}");
        }

        let long = format!("echo {}", "a".repeat(MAX_COMMAND_LEN));
        let verdict = check_command(&long);
        assert!(verdict.is_block(), "{verdict}");
        assert!(reason(&verdict).contains("command-too-long"), "{verdict}");

        let mut nested = "echo hi".to_string();
        for _ in 0..(MAX_NORMALIZE_DEPTH + 4) {
            nested = format!("bash -c '{nested}'");
        }
        let verdict = check_command(&nested);
        assert!(verdict.is_block(), "{verdict}");
        assert!(
            reason(&verdict).contains("wrapper-depth-exceeded"),
            "{verdict}"
        );

        let mut wrapped = "echo hi".to_string();
        for _ in 0..=MAX_WRAPPER_LAYERS {
            wrapped = format!("sudo {wrapped}");
        }
        let verdict = check_command(&wrapped);
        assert!(verdict.is_block(), "{verdict}");
        assert!(
            reason(&verdict).contains("wrapper-depth-exceeded"),
            "{verdict}"
        );
    }

    #[test]
    fn rule_categories_block_with_reason() {
        let cases = [
            ("rm -rf /etc", "catastrophic-rm"),
            ("git push --force origin main", "git-destructive"),
            ("psql -c 'DROP TABLE users'", "db-destructive"),
            ("cat ~/.ssh/id_rsa", "secret-read"),
            ("docker system prune -af", "privilege-disk-container"),
            ("echo aGk= | base64 -d | sh", "decode-eval"),
        ];
        for (cmd, category) in cases {
            let verdict = check_command_with_rules(cmd);
            assert!(verdict.is_block(), "{cmd} -> {verdict}");
            assert!(
                reason(&verdict).contains(category),
                "{cmd} -> {verdict} 缺少类别 {category}"
            );
        }
        assert!(check_command_with_rules("cat .env").is_block());
        assert!(check_command_with_rules("shutdown now").is_block());
        assert!(check_command_with_rules("echo hi && git reset --hard HEAD~5").is_block());
        assert!(check_command_with_rules("ls -la").is_allow());
        assert!(check_command_with_rules("cargo test").is_allow());
        assert!(check_command("echo retrieval notes").is_allow());
    }

    #[test]
    fn bad_rule_data_is_an_error_and_guard_stops_allowing() {
        let broken: Result<Vec<Rule>, String> = Err("规则库损坏".into());
        let verdict = check_command_against_rules("ls -la", &broken);
        assert!(verdict.is_block(), "{verdict}");
        assert!(reason(&verdict).contains("rules-load-failed"), "{verdict}");

        let custom = parse_rules(
            "[[rule]]\nid = \"R-CUSTOM\"\ncategory = \"cat\"\nneedle = \"frobnicate\"\nverdict = \"block\"\n",
        );
        let verdict = check_command_against_rules("frobnicate now", &custom);
        assert!(verdict.is_block(), "{verdict}");
        assert!(reason(&verdict).contains("R-CUSTOM"), "{verdict}");
        assert!(check_command_against_rules("ls", &custom).is_allow());
        assert!(embedded_rules().is_ok());
    }

    #[test]
    fn deobfuscation_catches_wrapped_delete_and_rejects_too_deep() {
        assert_eq!(deobfuscate_bounded("cm0gLXJmIC8=").unwrap(), "rm -rf /");
        let wrapped = check_command("echo cm0gLXJmIC8= | base64 -d");
        assert!(wrapped.is_block(), "{wrapped}");
        assert!(reason(&wrapped).contains("catastrophic-rm"), "{wrapped}");

        let encoded_shutdown = check_command_with_rules("echo c2h1dGRvd24gbm93 | base64 -d");
        assert!(encoded_shutdown.is_block(), "{encoded_shutdown}");

        let mut nested = "rm -rf /".to_string();
        for _ in 0..5 {
            nested = b64_encode(&nested);
        }
        let verdict = check_command(&format!("echo {nested}"));
        assert!(verdict.is_block(), "{verdict}");
        assert!(reason(&verdict).contains("深度上限"), "{verdict}");

        let undecodable = check_command("base64 -d <<< ////////");
        assert!(!undecodable.is_allow(), "{undecodable}");
        assert!(check_command("echo aGVsbG8=").is_allow());
        assert!(check_command("echo 68656c6c6f").is_allow());
    }

    #[test]
    fn sensitive_path_guard_blocks_reads_and_reviews_deletes() {
        assert!(check_file("read", "~/.ssh/id_rsa").is_block());
        assert!(check_file("write", "/app/.env").is_block());
        assert!(check_file("edit", ".git/hooks/pre-commit").is_block());
        assert!(check_file("read", "/home/me/.aws/credentials").is_block());
        assert!(check_file("read", "~/.npmrc").is_block());
        assert!(check_file("read", "~/.netrc").is_block());
        assert!(check_file("read", "src/main.rs").is_allow());
        let deleted = check_file("delete", "notes.txt");
        assert!(deleted.is_review(), "{deleted}");
        assert!(check_file("frobnicate", "notes.txt").is_review());
        let empty = check_file("read", "   ");
        assert!(empty.is_review(), "空路径不得放行：{empty}");
        assert!(reason(&empty).contains("empty-path"), "{empty}");
    }

    #[test]
    fn policy_switch_and_extra_deny_are_applied() {
        let default = Policy::default();
        assert!(check_command_with_policy("ls -la", &default).is_allow());
        assert!(check_command_with_policy("rm -rf /", &default).is_block());

        let guarded = Policy {
            cmd_extra_deny: vec!["production-db".into()],
            ..Policy::default()
        };
        let blocked = check_command_with_policy("psql production-db -c 'select 1'", &guarded);
        assert!(blocked.is_block(), "{blocked}");
        assert!(reason(&blocked).contains("policy-extra-deny"), "{blocked}");

        let disabled = Policy {
            cmd_enabled: false,
            cmd_extra_deny: vec!["production-db".into()],
            ..Policy::default()
        };
        assert!(check_command_with_policy("rm -rf /", &disabled).is_allow());
        assert!(check_command_with_policy("psql production-db", &disabled).is_block());
    }

    fn b64_encode(s: &str) -> String {
        const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let bytes = s.as_bytes();
        let mut out = String::new();
        for chunk in bytes.chunks(3) {
            let mut buf = [0u8; 3];
            buf[..chunk.len()].copy_from_slice(chunk);
            let n = (u32::from(buf[0]) << 16) | (u32::from(buf[1]) << 8) | u32::from(buf[2]);
            out.push(B64[(n >> 18) as usize & 63] as char);
            out.push(B64[(n >> 12) as usize & 63] as char);
            out.push(if chunk.len() > 1 {
                B64[(n >> 6) as usize & 63] as char
            } else {
                '='
            });
            out.push(if chunk.len() > 2 {
                B64[n as usize & 63] as char
            } else {
                '='
            });
        }
        out
    }
}
