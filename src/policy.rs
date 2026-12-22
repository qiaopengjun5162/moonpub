//! 声明式本地策略（吸收 factseal `policy.rs` + `policytighten.rs`，按 moonpub 发布工作台适配）。
//!
//! 策略文件默认位于 `<articles>/.moonpub/policy.toml`，解析走严格模式：未知字段、
//! 非法取值一律报错（fail-closed），只有文件不存在才回退内置默认值。策略只影响
//! 判定门面的白名单准入与上限参数，不改变纯函数内核的基础判定。
//!
//! 「只能收紧」校验器供低信任来源提议新策略时使用：上限只能降、允许操作只能
//! 是原集合子集、已启用的命令护栏不能关、附加拒绝项不能减少；违反时列出每一项。

use std::fmt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// 内置默认的单次操作金额/数量上限。
pub const DEFAULT_AMOUNT_CAP: i64 = 50;
/// 策略与判定门面认识的全部操作名（`allowed_ops` 只允许出现这些取值）。
pub const KNOWN_OPS: &[&str] = &["preview", "publish", "push", "ship", "delete_draft"];

/// 判定结果三态：阻断 > 复核 > 放行，拿不准一律不默认放行。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    /// 放行。
    Allow,
    /// 阻断，附原因。
    Block(String),
    /// 转人工复核，附原因。
    Review(String),
}

impl Decision {
    /// 是否放行。
    pub fn is_allow(&self) -> bool {
        matches!(self, Decision::Allow)
    }

    /// 是否阻断。
    pub fn is_block(&self) -> bool {
        matches!(self, Decision::Block(_))
    }

    /// 是否转人工复核。
    pub fn is_review(&self) -> bool {
        matches!(self, Decision::Review(_))
    }

    /// 严重度：放行 0 < 复核 1 < 阻断 2。
    pub fn rank(&self) -> u8 {
        match self {
            Decision::Allow => 0,
            Decision::Review(_) => 1,
            Decision::Block(_) => 2,
        }
    }

    /// 取两个结论里更严的一个；同级保留前者原因。
    #[must_use]
    pub fn worst(self, other: Decision) -> Decision {
        if other.rank() > self.rank() {
            other
        } else {
            self
        }
    }
}

impl fmt::Display for Decision {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Decision::Allow => write!(f, "ALLOW"),
            Decision::Block(reason) => write!(f, "BLOCK: {reason}"),
            Decision::Review(reason) => write!(f, "REVIEW: {reason}"),
        }
    }
}

/// 待判定的操作类型：moonpub 发布链路动作，未知取值归 `Other`。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpKind {
    /// 本地预览。
    Preview,
    /// 正式发布。
    Publish,
    /// 草稿推送。
    Push,
    /// 端到端发布。
    Ship,
    /// 删除草稿（破坏性动作，默认不在白名单）。
    DeleteDraft,
    /// 其它未分类操作（默认转复核）。
    Other,
}

impl OpKind {
    /// 把操作名解析为 `OpKind`；未知值归 `Other`。
    pub fn from_name(name: &str) -> OpKind {
        match name {
            "preview" => OpKind::Preview,
            "publish" => OpKind::Publish,
            "push" => OpKind::Push,
            "ship" => OpKind::Ship,
            "delete_draft" => OpKind::DeleteDraft,
            _ => OpKind::Other,
        }
    }

    /// 规范操作名（与策略白名单取值一致）。
    pub fn as_str(self) -> &'static str {
        match self {
            OpKind::Preview => "preview",
            OpKind::Publish => "publish",
            OpKind::Push => "push",
            OpKind::Ship => "ship",
            OpKind::DeleteDraft => "delete_draft",
            OpKind::Other => "other",
        }
    }

    /// 是否是已知操作名（`Other` 不算，策略不能靠白名单放行未知操作）。
    pub fn is_known(self) -> bool {
        !matches!(self, OpKind::Other)
    }

    /// 是否会把内容送出本机（发布/推送/端到端发布）。
    fn is_outbound(self) -> bool {
        matches!(self, OpKind::Publish | OpKind::Push | OpKind::Ship)
    }
}

/// 一条待判定的操作请求。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OperationRequest {
    /// 操作类型。
    pub op: OpKind,
    /// 本次操作的金额/数量（单位由调用方约定；负值一律转复核）。
    pub amount: i64,
    /// 是否携带敏感/私密内容（例如 `copy_risk` 判为 High 的待发布正文）。
    pub contains_private: bool,
}

/// 声明式策略参数：只影响判定门面与后续命令护栏的参数，不改纯函数内核。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Policy {
    /// 允许放行的操作白名单（不在其中 -> 转人工复核）。
    pub allowed_ops: Vec<String>,
    /// 单次操作的金额/数量上限（不能为负）。
    pub amount_cap: i64,
    /// 是否启用命令护栏（P2 命令护栏读取；关 -> 开是收紧，开 -> 关是放宽）。
    pub cmd_enabled: bool,
    /// 命令护栏的附加拒绝项（在默认规则之外追加拦截；只能增不能减）。
    pub cmd_extra_deny: Vec<String>,
}

impl Default for Policy {
    /// 内置默认值保持 fail-closed 方向：命令护栏默认开，破坏性操作默认不在白名单。
    fn default() -> Self {
        Policy {
            allowed_ops: vec![
                "preview".into(),
                "publish".into(),
                "push".into(),
                "ship".into(),
            ],
            amount_cap: DEFAULT_AMOUNT_CAP,
            cmd_enabled: true,
            cmd_extra_deny: Vec::new(),
        }
    }
}

/// 策略加载/解析失败（全部 fail-closed：报错后不得按宽松默认继续）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PolicyError {
    /// 读取策略文件失败。
    Read {
        /// 出错的策略文件路径。
        path: PathBuf,
        /// 底层 IO 错误文本。
        message: String,
    },
    /// TOML 语法错误或含未知字段。
    Parse(String),
    /// 字段取值非法（负上限、空项、未知操作名等）。
    InvalidValue(String),
}

impl fmt::Display for PolicyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PolicyError::Read { path, message } => {
                write!(f, "策略文件 {} 读取失败：{message}", path.display())
            }
            PolicyError::Parse(message) => {
                write!(f, "策略文件解析失败（拒绝按宽松默认运行）：{message}")
            }
            PolicyError::InvalidValue(message) => {
                write!(f, "策略取值非法（拒绝按宽松默认运行）：{message}")
            }
        }
    }
}

impl std::error::Error for PolicyError {}

/// 策略文件位置：`<articles>/.moonpub/policy.toml`。
pub fn policy_path(articles_dir: &Path) -> PathBuf {
    articles_dir.join(".moonpub").join("policy.toml")
}

impl Policy {
    /// 严格解析策略 TOML 文本：未知字段、类型不符、非法取值一律 Err。
    pub fn parse(text: &str) -> Result<Policy, PolicyError> {
        let policy: Policy =
            toml::from_str(text).map_err(|err| PolicyError::Parse(err.to_string()))?;
        policy.validate()?;
        Ok(policy)
    }

    /// 校验字段取值：上限非负、允许操作全为已知操作名、附加拒绝项非空。
    pub fn validate(&self) -> Result<(), PolicyError> {
        if self.amount_cap < 0 {
            return Err(PolicyError::InvalidValue(format!(
                "amount_cap 不能为负：{}",
                self.amount_cap
            )));
        }
        for op in &self.allowed_ops {
            if op.trim().is_empty() {
                return Err(PolicyError::InvalidValue("allowed_ops 不能含空项".into()));
            }
            if !OpKind::from_name(op).is_known() {
                return Err(PolicyError::InvalidValue(format!(
                    "allowed_ops 含未知操作：{op}"
                )));
            }
        }
        for deny in &self.cmd_extra_deny {
            if deny.trim().is_empty() {
                return Err(PolicyError::InvalidValue(
                    "cmd_extra_deny 不能含空项".into(),
                ));
            }
        }
        Ok(())
    }

    /// 加载 `<articles>/.moonpub/policy.toml`：文件不存在用内置默认值，其余失败一律 Err。
    pub fn load(articles_dir: &Path) -> Result<Policy, PolicyError> {
        let path = policy_path(articles_dir);
        match std::fs::read_to_string(&path) {
            Ok(text) => Policy::parse(&text),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Policy::default()),
            Err(err) => Err(PolicyError::Read {
                path,
                message: err.to_string(),
            }),
        }
    }
}

/// 纯判定内核：返回 0=放行 / 1=阻断 / 2=复核；只接受显式上限，不认识策略对象。
fn decide_base_code(kind: OpKind, amount: i64, contains_private: bool, amount_cap: i64) -> u8 {
    if amount < 0 {
        2
    } else if amount > amount_cap || (contains_private && kind.is_outbound()) {
        1
    } else if matches!(kind, OpKind::Other) {
        2
    } else {
        0
    }
}

/// 默认门面：按内置默认策略判定。
pub fn decide(request: &OperationRequest) -> Decision {
    decide_with_policy(request, &Policy::default())
}

/// 策略门面：白名单外转复核；否则按策略上限调用内核并翻译成三态。
///
/// 策略只改「谁进白名单」与传给内核的上限参数；内核本身的基础规则不变。
pub fn decide_with_policy(request: &OperationRequest, policy: &Policy) -> Decision {
    if !policy
        .allowed_ops
        .iter()
        .any(|allowed| allowed == request.op.as_str())
    {
        return Decision::Review(format!(
            "操作「{}」不在策略白名单，转人工复核",
            request.op.as_str()
        ));
    }
    match decide_base_code(
        request.op,
        request.amount,
        request.contains_private,
        policy.amount_cap,
    ) {
        1 => block_reason(request, policy.amount_cap),
        2 => review_reason(request),
        _ => Decision::Allow,
    }
}

fn block_reason(request: &OperationRequest, amount_cap: i64) -> Decision {
    if request.amount > amount_cap {
        Decision::Block(format!(
            "操作「{}」的数值 {} 超过策略上限 {}",
            request.op.as_str(),
            request.amount,
            amount_cap
        ))
    } else {
        Decision::Block("待处理内容含敏感/私密信息，禁止外发".into())
    }
}

fn review_reason(request: &OperationRequest) -> Decision {
    if request.amount < 0 {
        Decision::Review("数值为负，转人工复核".into())
    } else {
        Decision::Review(format!(
            "操作「{}」不在授权白名单，转人工复核",
            request.op.as_str()
        ))
    }
}

/// 「只能收紧」校验发现的一处放宽。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TightenViolation {
    /// 上限被升高。
    AmountCapRaised {
        /// 当前上限。
        current: i64,
        /// 提议上限。
        proposed: i64,
    },
    /// 允许操作新增了当前集合里没有的项。
    OpAdded(String),
    /// 已启用的命令护栏被关闭。
    CmdDisabled,
    /// 附加拒绝项被移除（等于把原被禁止项恢复为允许）。
    ExtraDenyRemoved(String),
}

impl fmt::Display for TightenViolation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TightenViolation::AmountCapRaised { current, proposed } => {
                write!(f, "amount_cap 由 {current} 升高为 {proposed}")
            }
            TightenViolation::OpAdded(op) => write!(f, "allowed_ops 新增允许项：{op}"),
            TightenViolation::CmdDisabled => write!(f, "cmd_enabled 由开改为关（关闭命令护栏）"),
            TightenViolation::ExtraDenyRemoved(deny) => {
                write!(f, "cmd_extra_deny 移除拒绝项：{deny}")
            }
        }
    }
}

/// 列出 `proposed` 相对 `current` 的全部放宽项（空表示只收紧或相等）。
pub fn tighten_violations(current: &Policy, proposed: &Policy) -> Vec<TightenViolation> {
    let mut violations = Vec::new();
    if proposed.amount_cap > current.amount_cap {
        violations.push(TightenViolation::AmountCapRaised {
            current: current.amount_cap,
            proposed: proposed.amount_cap,
        });
    }
    for op in &proposed.allowed_ops {
        if !current.allowed_ops.contains(op) {
            violations.push(TightenViolation::OpAdded(op.clone()));
        }
    }
    if current.cmd_enabled && !proposed.cmd_enabled {
        violations.push(TightenViolation::CmdDisabled);
    }
    for deny in &current.cmd_extra_deny {
        if !proposed.cmd_extra_deny.contains(deny) {
            violations.push(TightenViolation::ExtraDenyRemoved(deny.clone()));
        }
    }
    violations
}

/// 严格校验器：只收紧或相等通过，任一项放宽返回全部违反项。
pub fn validate_tighten(current: &Policy, proposed: &Policy) -> Result<(), Vec<TightenViolation>> {
    let violations = tighten_violations(current, proposed);
    if violations.is_empty() {
        Ok(())
    } else {
        Err(violations)
    }
}

/// 布尔便捷版：`proposed` 相对 `current` 是否只收紧（不放松）。
pub fn can_only_tighten(current: &Policy, proposed: &Policy) -> bool {
    tighten_violations(current, proposed).is_empty()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
    use super::*;

    fn request(op: OpKind, amount: i64, contains_private: bool) -> OperationRequest {
        OperationRequest {
            op,
            amount,
            contains_private,
        }
    }

    #[test]
    fn default_policy_is_fail_closed() {
        let policy = Policy::default();
        assert!(policy.validate().is_ok());
        assert!(policy.cmd_enabled, "命令护栏默认必须开着");
        assert!(!policy.allowed_ops.contains(&"delete_draft".into()));
        assert!(
            decide(&request(OpKind::DeleteDraft, 1, false)).is_review(),
            "默认白名单外操作必须转复核"
        );
        assert!(
            decide(&request(OpKind::Publish, DEFAULT_AMOUNT_CAP + 1, false)).is_block(),
            "超上限默认阻断"
        );
        assert!(decide(&request(OpKind::Publish, 1, false)).is_allow());
        assert_eq!(
            Decision::Allow.worst(Decision::Review("r".into())),
            Decision::Review("r".into())
        );
        assert_eq!(
            Decision::Review("r".into()).worst(Decision::Block("b".into())),
            Decision::Block("b".into())
        );
        assert_eq!(
            Decision::Block("b".into()).worst(Decision::Review("r".into())),
            Decision::Block("b".into())
        );
    }

    #[test]
    fn parse_reads_valid_policy_and_rejects_unknown_fields_or_bad_values() {
        let policy = Policy::parse(
            r#"
            allowed_ops = ["preview", "publish"]
            amount_cap = 7
            cmd_enabled = false
            cmd_extra_deny = ["shutdown", "mkfs"]
            "#,
        )
        .unwrap();
        assert_eq!(policy.allowed_ops, vec!["preview", "publish"]);
        assert_eq!(policy.amount_cap, 7);
        assert!(!policy.cmd_enabled);
        assert_eq!(policy.cmd_extra_deny, vec!["shutdown", "mkfs"]);

        let unknown = Policy::parse("amount_cap = 1\ntotally_unknown = true\n").unwrap_err();
        assert!(unknown.to_string().contains("解析失败"), "{unknown}");

        let negative = Policy::parse("amount_cap = -1\n").unwrap_err();
        assert!(negative.to_string().contains("不能为负"), "{negative}");

        let bad_op = Policy::parse("allowed_ops = [\"rm_rf\"]\n").unwrap_err();
        assert!(bad_op.to_string().contains("未知操作"), "{bad_op}");

        let empty_op = Policy::parse("allowed_ops = [\"\"]\n").unwrap_err();
        assert!(empty_op.to_string().contains("空项"), "{empty_op}");

        let empty_deny = Policy::parse("cmd_extra_deny = [\"  \"]\n").unwrap_err();
        assert!(empty_deny.to_string().contains("空项"), "{empty_deny}");

        let bad_bool = Policy::parse("cmd_enabled = \"yes\"\n").unwrap_err();
        assert!(bad_bool.to_string().contains("解析失败"), "{bad_bool}");
    }

    #[test]
    fn missing_file_uses_defaults_and_corrupt_file_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(Policy::load(dir.path()).unwrap(), Policy::default());

        let path = policy_path(dir.path());
        assert!(path.ends_with(".moonpub/policy.toml"));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "allowed_ops = [\"preview\"]\namount_cap = 3\n").unwrap();
        let loaded = Policy::load(dir.path()).unwrap();
        assert_eq!(loaded.allowed_ops, vec!["preview"]);
        assert_eq!(loaded.amount_cap, 3);

        std::fs::write(&path, "amount_cap = nope\n").unwrap();
        let err = Policy::load(dir.path()).unwrap_err();
        assert!(err.to_string().contains("解析失败"), "{err}");
    }

    #[test]
    fn policy_changes_facade_decision_while_kernel_base_stays_unchanged() {
        let req = request(OpKind::Publish, 10, false);
        let allow_policy = Policy::default();
        let narrow_policy = Policy {
            allowed_ops: vec!["preview".into()],
            ..Policy::default()
        };
        let tight_policy = Policy {
            amount_cap: 5,
            ..Policy::default()
        };

        assert!(decide_with_policy(&req, &allow_policy).is_allow());
        let reviewed = decide_with_policy(&req, &narrow_policy);
        assert!(reviewed.is_review(), "{reviewed}");
        let blocked = decide_with_policy(&req, &tight_policy);
        assert!(blocked.is_block(), "{blocked}");

        let base = decide_base_code(req.op, req.amount, req.contains_private, DEFAULT_AMOUNT_CAP);
        assert_eq!(base, 0, "策略切换不得改变内核在默认上限下的基础判定");

        assert!(
            decide_with_policy(&request(OpKind::Publish, 1, true), &allow_policy).is_block(),
            "外发操作携带敏感内容必须阻断"
        );
        assert!(
            decide_with_policy(&request(OpKind::Preview, 1, true), &allow_policy).is_allow(),
            "本地预览不外发，不因敏感内容阻断"
        );
        assert!(decide(&request(OpKind::Publish, -1, false)).is_review());
        assert!(decide(&request(OpKind::Other, 1, false)).is_review());
        assert_eq!(decide_base_code(OpKind::Other, 1, false, 50), 2);
        assert_eq!(decide_base_code(OpKind::Publish, -1, false, 50), 2);
        assert_eq!(decide_base_code(OpKind::Publish, 51, false, 50), 1);
        assert_eq!(decide_base_code(OpKind::Publish, 1, true, 50), 1);
    }

    #[test]
    fn tighten_allows_tighter_or_equal_and_names_every_loosening() {
        let base = Policy::default();
        assert!(can_only_tighten(&base, &base));
        assert!(validate_tighten(&base, &base).is_ok());

        let tighter = Policy {
            amount_cap: base.amount_cap - 1,
            allowed_ops: base
                .allowed_ops
                .iter()
                .filter(|op| op.as_str() != "ship")
                .cloned()
                .collect(),
            cmd_extra_deny: vec!["shutdown".into()],
            ..base.clone()
        };
        assert!(validate_tighten(&base, &tighter).is_ok(), "只收紧必须通过");

        let guard = Policy {
            cmd_enabled: false,
            ..Policy::default()
        };
        assert!(
            can_only_tighten(&guard, &base),
            "护栏关 -> 开是收紧，应允许"
        );

        let mut looser_ops = Policy::default().allowed_ops;
        looser_ops.push("delete_draft".into());
        let looser = Policy {
            amount_cap: DEFAULT_AMOUNT_CAP + 1,
            allowed_ops: looser_ops,
            cmd_enabled: false,
            cmd_extra_deny: vec![],
        };
        let guarded = Policy {
            cmd_extra_deny: vec!["mkfs".into(), "shutdown".into()],
            ..Policy::default()
        };
        let violations = validate_tighten(&guarded, &looser).unwrap_err();
        assert_eq!(
            violations,
            vec![
                TightenViolation::AmountCapRaised {
                    current: guarded.amount_cap,
                    proposed: looser.amount_cap,
                },
                TightenViolation::OpAdded("delete_draft".into()),
                TightenViolation::CmdDisabled,
                TightenViolation::ExtraDenyRemoved("mkfs".into()),
                TightenViolation::ExtraDenyRemoved("shutdown".into()),
            ]
        );
        let text = violations
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("；");
        assert!(text.contains("amount_cap"), "{text}");
        assert!(text.contains("delete_draft"), "{text}");
        assert!(text.contains("cmd_enabled"), "{text}");
        assert!(text.contains("mkfs"), "{text}");
        assert!(!can_only_tighten(&guarded, &looser));
    }
}
