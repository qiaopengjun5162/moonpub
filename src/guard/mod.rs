//! 命令/路径/数据流护栏（吸收 factseal `cmdguard.rs` / `flowguard.rs` / `deobfuscate.rs` / `rules.rs`）。
//!
//! 分层：本目录是确定性的规则判定层（最坏胜出：放行 < 复核 < 阻断），不是形式化验证层；
//! 子模块纯函数、不联网、不读写文件、不依赖命令层，只认识 `policy` 与自身内嵌规则数据。

pub mod cmdguard;
pub mod deobfuscate;
pub mod flowguard;
pub mod redact;
pub mod rules;

pub use cmdguard::{
    MAX_COMMAND_LEN, MAX_NORMALIZE_DEPTH, MAX_WRAPPER_LAYERS, check_command,
    check_command_against_rules, check_command_with_policy, check_command_with_rules, check_file,
};
pub use deobfuscate::{
    DecodeError, MAX_DECODE_DEPTH, b64_output_len_checked, deobfuscate_bounded,
    hex_output_len_checked,
};
pub use flowguard::{FlowState, FlowStep, check_flow, check_flow_from, scan_flow};
pub use redact::redact_pii;
pub use rules::{Rule, RuleVerdict, embedded_rules, parse_rules};
