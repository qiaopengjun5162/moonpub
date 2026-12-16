//! 发布侧的中立回执契约：一次 `--execute` 到底走到了哪一步。
//!
//! 这是 `docs/MULTIPLATFORM_PUBLISH_ARCHITECTURE_ZH.md` 第四节「中立回执」的落地，
//! 对应第六节收编顺序的第 1 步（立契约）。本模块属于**基础层叶子**：不 import 任何业务
//! 模块，这条由 `tests/module_boundaries.rs` 的 `LEAVES` 名单守着，不是文档自觉。
//!
//! ## 为什么终态要三档，而不是一个 `published: bool`
//!
//! 裸 bool 表达不了「没发」和「发了但只出了包」这两种完全不同的事实。B 站那条红线禁止
//! 把接口回 0 写成已发布（见 `invariants.toml` id=10 的同源教训：小红书真机踩过一次假成功），
//! 而抖音的代发能力 2026 年被服务端收归主体资质，`--execute` 再诚实也只能产出待人工上传的
//! 合规包。如果契约里只有 bool，后一种平台要么谎报「已发布」，要么把「包已就绪」误报成失败
//! ——两种都会让调度器做错决定。三档加上由它派生的 `published()`，是为了让「没发成」和
//! 「不该由程序发」在类型上就是不同的事。
//!
//! ## 本轮刻意没有放进来两样东西
//!
//! 这是取舍，不是遗漏：
//!
//! - `Risk`：`src/bili/mod.rs::Risk` 已经在用，且 `invariants.toml` id=48 把三条守卫符号
//!   钉在 `src/bili/mod.rs::` 这个路径上。把它抬到共享层属于收编顺序第 2 步「收编 bili」，
//!   那一步会连同 `PublishCapability` trait 一起动。本轮先搬，等于让登记表先红一次、
//!   再让第 2 步重做一遍同样的搬迁。
//! - `Reachability`：唯一的读者是 `PublishCapability::reachability()`，而 trait 在第 2 步。
//!   现在定义就是一个永不被构造的枚举——`src/bili/mod.rs` 里为「为什么不设 `Spending` 档」
//!   写过的取舍在这里同样成立。

use serde::{Deserialize, Serialize};

/// 一次执行走到哪一步。终态，不是进度百分比。
///
/// `Deserialize` 给统一发布台账（`src/publish_ledger.rs`）把落盘的执行档读回来用；
/// wire 名仍由 `rename_all = "snake_case"` 钉死，与序列化共用一张表。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Execution {
    /// 只校验、只打印，什么都没产出。也用于「显式要 `--execute`，但平台的可达性
    /// 只允许预演」——那是一次的**成功**执行，不是失败，只是没改平台状态。
    Previewed,
    /// 产出合规包 / 待上传物，等人去平台人工上传。退出码 0 的含义是「包已就绪」。
    PackageReady,
    /// 平台状态真的变了，且有核实证据（不是接口回 0）。
    Published,
}

/// 被台账 / 额度 / 去重拦下时的原因。
///
/// `code` 给机器分支，`reason` 给人看，两者不共用一种格式——脚本不该去解析中文。
/// 沿用 `src/xhs.rs::SkippedNote` 与 `src/xhs_ledger.rs::SkipReason::code` 的既有口径：
/// `code` 是 `&'static str`，因为它必须来自代码里的常量表（`already_published` /
/// `daily_cap`），不能是运行期拼出来的字符串——那样就没有稳定契约可言。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Skipped {
    pub code: &'static str,
    pub reason: String,
}

/// 平台无关的一次发布结果。字段少而固定，平台专有细节不进这里。
///
/// 载荷**不**统一：各平台适配器自己持有强类型 Plan（bili 的 `tid`/`copyright`、
/// xhs 的 `images`/`passed`），跨过这条边界时只传回执。给 `PublishReceipt` 加平台
/// 专有字段，等于把刚刚拆掉的 `if platform == ...` 从工作流层挪进类型定义里。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PublishReceipt {
    /// 平台标识，进回执与日志，不用显示名。取值与方案第四节的清单一致：
    /// `wechat` / `xhs` / `bili` / `youtube` …
    pub platform: &'static str,
    /// 终态。`published()` 由它派生，不另设 bool。
    pub execution: Execution,
    /// 平台链接。草稿类与包模式可以为 `None`——「没有链接」本身就是信息。
    pub url: Option<String>,
    /// 被拦下时才有；与 `Execution::Previewed` 同时出现表示「程序决定不发」。
    pub skipped: Option<Skipped>,
    /// 人读的一句话，含下一步。
    pub detail: String,
}

impl PublishReceipt {
    /// 事实陈述：只有平台状态真的变了才算已发布。
    ///
    /// 刻意做成方法而不是字段——字段允许出现 `execution: Previewed, published: true`
    /// 这种自相矛盾的回执，而历史上「接口回 0 就写 published=true」正是假成功的来源
    /// （`invariants.toml` id=10）。
    pub fn published(&self) -> bool {
        matches!(self.execution, Execution::Published)
    }
}

#[cfg(test)]
mod tests {
    use super::{Execution, PublishReceipt, Skipped};

    /// 三档终态各自的 `published()` 真值。
    ///
    /// 这条测试的存在理由：`matches!` 里少写一个变体、或者把 `PackageReady` 也当成
    /// 已发布，都会让「合规包」被调度器读成「已经发出去了」，于是那个平台的内容
    /// 永远等不到人工上传那一步。变异测试不为 `matches!` 的单个模式生成变异体，
    /// 所以判据必须逐档点名，不能只测正向的一档。
    #[test]
    fn published_only_believes_published() {
        let receipt = |execution| PublishReceipt {
            platform: "test",
            execution,
            url: None,
            skipped: None,
            detail: String::new(),
        };
        assert!(receipt(Execution::Published).published());
        assert!(!receipt(Execution::Previewed).published(), "预演不是已发布");
        assert!(
            !receipt(Execution::PackageReady).published(),
            "包已就绪不是已发布：这是抖音/视频号那类平台的终态"
        );
    }

    /// 对外的三档字符串一旦改变，读 JSON 分支的脚本就静默失效，所以这是契约的一部分。
    ///
    /// 断言写成「三档彼此不同 + 具体字面量」：只断言 equal 到字面量，改 `rename_all`
    /// 时三个都会红；只断言互不相同，则整族改名（比如全变成 PascalCase）能过去。
    #[test]
    fn execution_wire_names_are_stable_and_distinct() {
        let encode = |e| serde_json::to_string(&e).unwrap();
        assert_eq!(encode(Execution::Previewed), "\"previewed\"");
        assert_eq!(encode(Execution::PackageReady), "\"package_ready\"");
        assert_eq!(encode(Execution::Published), "\"published\"");
        let names = [
            encode(Execution::Previewed),
            encode(Execution::PackageReady),
            encode(Execution::Published),
        ];
        assert_eq!(
            names
                .iter()
                .collect::<std::collections::BTreeSet<_>>()
                .len(),
            3,
            "三档终态在对外表示上塌成了两档"
        );
    }

    /// 中立回执的完整对外形状。后续平台的回执必须长这样，字段名与 `Option` 的
    /// 序列化方式（缺省出 `null`，不是省略键）都在此钉死。
    #[test]
    fn receipt_json_shape_is_the_contract() {
        let full = serde_json::to_string(&PublishReceipt {
            platform: "xhs",
            execution: Execution::Published,
            url: Some("https://www.xiaohongshu.com/explore/abc".to_string()),
            skipped: Some(Skipped {
                code: "already_published",
                reason: "台账里已有同指纹内容".to_string(),
            }),
            detail: "note-01：已发布".to_string(),
        })
        .unwrap();
        assert_eq!(
            full,
            r#"{"platform":"xhs","execution":"published","url":"https://www.xiaohongshu.com/explore/abc","skipped":{"code":"already_published","reason":"台账里已有同指纹内容"},"detail":"note-01：已发布"}"#,
            "回执对外形状变了：读它的脚本会拿到 null 或找不到键，且新平台可借口自造字段"
        );

        // 没有链接、没有被拦：两个 Option 都必须显式出 null，不能被 skip_serializing_if 省掉。
        let bare = serde_json::to_string(&PublishReceipt {
            platform: "youtube",
            execution: Execution::Previewed,
            url: None,
            skipped: None,
            detail: "预演：未发起任何请求".to_string(),
        })
        .unwrap();
        assert_eq!(
            bare,
            r#"{"platform":"youtube","execution":"previewed","url":null,"skipped":null,"detail":"预演：未发起任何请求"}"#
        );
    }
}
