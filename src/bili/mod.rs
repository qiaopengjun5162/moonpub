//! B 站（Bilibili）对接。
//!
//! 这个模块与 [`crate::wechat`] / [`crate::xhs`] 平级、互不相认：B 站的登录态、
//! 签名和端点都和微信、小红书没有任何共用部分，混在一起只会让「公众号发布」
//! 这条主链被迫跟着第三方接口一起漂。
//!
//! # 风险（先读这段再往下看）
//!
//! B 站 Web 接口**不是官方公开 API**。2026-01-28，GitHub 上最大的第三方 B 站
//! API 文档项目（`SocialSisterYi/bilibili-API-collect`）收到 B 站委托律师事务
//! 所的律师函，指控其整理「非公开 API 接口及其调用逻辑」，维护者当日宣布停止
//! 维护并清空代码。本模块的 wbi 签名实现正是参考那份文档。
//!
//! 官方开放平台（openhome.bilibili.com）有正规的稿件发布接口，但入驻页写明
//! 「暂未开通个人开发者的申请入驻」——需要企业资质。
//!
//! 因此这里的每个能力都按 [`Risk`] 分级，只读能力默认可用，写入能力一律默认
//! dry-run。**账号风险由操作者自担**；本模块不模拟互动、不做高频请求、不绕过
//! 任何访问控制。

mod article;
mod auth;
mod cli;
mod client;
mod image_post;
mod login;
mod md5;
mod publish;
mod subtitle;
mod upload;
mod wbi;

pub(crate) use cli::{BiliCommand, parse_bili_command, run_bili};

/// 图文动态的平台限制出口。能力注册表（`src/plugin.rs`）从这一条取数，
/// 不在别处抄第二份；名字带上 `DYNAMIC_` 是为了和视频投稿的 80 字标题上限区分开。
pub(crate) use image_post::{
    MAX_IMAGES as DYNAMIC_MAX_IMAGES, TEXT_MAX_CHARS as DYNAMIC_TEXT_MAX_CHARS,
    validate_for_package,
};

/// 广告法高危词命中（`high-risk` 级别）：打包记录与发布前重扫合并、
/// 按 `word@origin` 去重后的结果。`notice` 级不进这里（只警告不拒）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CopyRiskFinding {
    pub word: String,
    pub origin: String,
}

/// 把 `copy_risk` 扫描结果里的 `high-risk` 命中并入 `findings`，按 `word@origin` 去重。
/// 子模块（`bili_package` / `image_post` / `publish` / `article`）共用这一份，别各写各的。
pub(crate) fn collect_high_copy_risk(
    findings: &mut Vec<CopyRiskFinding>,
    hits: &[crate::copy_risk::Hit],
) {
    for hit in hits {
        if hit.level != crate::copy_risk::Level::High {
            continue;
        }
        let finding = CopyRiskFinding {
            word: hit.word.clone(),
            origin: hit.origin.clone(),
        };
        if !findings.contains(&finding) {
            findings.push(finding);
        }
    }
}

/// 错误/警告文案里的命中清单：最多列前 5 条 `word@origin`，用顿号连接。
pub(crate) fn list_copy_risk_findings(findings: &[CopyRiskFinding]) -> String {
    findings
        .iter()
        .take(5)
        .map(|f| format!("{}@{}", f.word, f.origin))
        .collect::<Vec<_>>()
        .join("、")
}

/// 单个能力的风险级别。
///
/// 分级不是文档装饰：它决定「默认能不能跑」与「要不要读凭据」。`Mutating`
/// 永远默认 dry-run，必须显式 `--execute` 才真的发出请求。
///
/// 只有四级：能花钱的能力（充电、购买）本模块**不实现**，所以没有 `Spending`
/// 档——留一个永远不会被构造的变体，只会变成一条没人用的死代码。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Risk {
    /// 不需要登录、不改状态：搜索、热门榜、视频详情。
    PublicRead,
    /// 需要登录态、只读：自己账号的稿件统计、播放来源。
    PrivateRead,
    /// 换取登录态本身：拉起独立 Chrome profile 让人扫码，把 cookie 存到本地。
    ///
    /// 它不需要已有登录态（那正是它要造的东西），也不改平台上的任何内容——
    /// 所以既不 `requires_login` 也不 `mutates`。单独一档是因为文案必须说清
    /// 「这条命令会开一个浏览器」，把它塞进 `PublicRead` 会让 `risk:` 行骗人。
    Session,
    /// 会改平台状态：投稿、删稿。
    Mutating,
}

impl Risk {
    /// 是否需要携带登录态 Cookie。
    pub(crate) fn requires_login(self) -> bool {
        matches!(self, Self::PrivateRead | Self::Mutating)
    }

    /// 是否可能改变平台状态。
    pub(crate) fn mutates(self) -> bool {
        matches!(self, Self::Mutating)
    }

    /// 对外文案。写进每条输出的 `risk:` 行，别另抄一份。
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::PublicRead => "public-read: no login, no state change",
            Self::PrivateRead => "private-read: reads your own account, no state change",
            Self::Session => {
                "session: opens a browser so you can sign in; no platform state change"
            }
            Self::Mutating => "mutating: changes platform state (dry-run by default)",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Risk;

    /// 分级一旦错位，「默认 dry-run」这条护栏就失效了：
    /// `Mutating` 被判成只读，投稿就会在没有 `--execute` 的情况下真的发出去。
    #[test]
    fn only_write_risks_mutate_and_require_login() {
        assert!(!Risk::PublicRead.mutates());
        assert!(!Risk::PublicRead.requires_login());

        assert!(!Risk::PrivateRead.mutates());
        assert!(Risk::PrivateRead.requires_login());

        // 登录这条命令的存在前提就是「还没有登录态」：它一旦被判成需要登录，
        // `account_for` 就会先去要一份 BILI_COOKIE，于是永远走不到扫码那一步。
        assert!(!Risk::Session.mutates());
        assert!(!Risk::Session.requires_login());

        assert!(Risk::Mutating.mutates());
        assert!(Risk::Mutating.requires_login());
    }

    /// 文案必须**双向**诚实：会改状态的说 dry-run，不改状态的别说；会开浏览器的说
    /// browser，不开浏览器的别说。
    ///
    /// 只测一半时另一半全绿：2026-12-13 实测「给 `Session` 文案加上 dry-run」与
    /// 「给 `PublicRead` 文案加上 opens a browser」两条注入都逃过了全部测试。`risk:` 行是
    /// 操作者在 `--execute` 之前唯一能看到的提示——声称「默认不执行」会让本该小心的命令
    /// 变得随意，声称「什么都不碰」会让人以为它真的什么都不碰。
    #[test]
    fn write_risks_advertise_dry_run() {
        // (变体, 必须含, 不得含)。期望值写死字面量，不用 `mutates()` 推（那会自指）。
        let cases: [(Risk, &[&str], &[&str]); 4] = [
            (Risk::PublicRead, &[], &["dry-run", "browser"]),
            (Risk::PrivateRead, &[], &["dry-run", "browser"]),
            (Risk::Session, &["browser"], &["dry-run"]),
            (Risk::Mutating, &["dry-run"], &["browser"]),
        ];
        for (risk, must, must_not) in cases {
            let label = risk.label();
            for word in must {
                assert!(
                    label.contains(word),
                    "{risk:?} 的文案必须含 {word}：{label}"
                );
            }
            for word in must_not {
                assert!(
                    !label.contains(word),
                    "{risk:?} 的文案不该含 {word}：{label}"
                );
            }
        }
    }

    /// risk 文案只有一份：任何子模块都不许手抄 [`Risk::label`] 的字面量。
    ///
    /// 手抄的副本不会跟着 `label()` 变——2026-12-13 实测 `publish.rs` 的预演输出里就有
    /// 一份，去掉它的 `(dry-run by default)` 之后全部测试仍然绿，而那一行恰恰是操作者
    /// 加 `--execute` 之前唯一能看到的提示之一。
    ///
    /// 想在测试里断言 `risk:` 行内容时，断言 `Risk::X.label()` 而不是把文案抄一遍。
    #[test]
    fn risk_labels_are_never_copied_into_the_submodules() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/bili");
        let mut checked = 0;
        for entry in std::fs::read_dir(&dir).expect("读 src/bili") {
            let path = entry.expect("目录项").path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("rs") {
                continue;
            }
            if path.file_name().and_then(|name| name.to_str()) == Some("mod.rs") {
                continue;
            }
            let text = std::fs::read_to_string(&path).expect("读源文件");
            for risk in [
                Risk::PublicRead,
                Risk::PrivateRead,
                Risk::Session,
                Risk::Mutating,
            ] {
                let label = risk.label();
                assert!(
                    !text.contains(label),
                    "{} 手抄了 risk 文案 `{label}`，应改用 Risk::label()",
                    path.display()
                );
            }
            checked += 1;
        }
        assert!(
            checked >= 10,
            "src/bili 下应至少 10 个子模块源文件，实际 {checked}（目录读空了就等于没守卫）"
        );
    }
}
