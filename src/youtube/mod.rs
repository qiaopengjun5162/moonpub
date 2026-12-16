//! YouTube 车道：官方 Data API v3（有凭据时）与浏览器自动化（没凭据时）。
//!
//! 与 [`crate::wechat`] / [`crate::xhs`] / [`crate::bili`] 平级、互不相认：Google 的
//! OAuth、上传协议和页面结构与微信、B 站、小红书没有任何共用部分。
//! `tests/module_boundaries.rs` 把这条写成了结构约束，不是文档自觉。
//!
//! # 两条车道，不是一个二选一
//!
//! `videos.insert` 只接受 OAuth，不接受 API key，所以「有 API 就用 API」的前提是
//! 用户已经完成过一次 Google Cloud 的建项目 + 配同意屏幕。那条路对普通写作者并不
//! 现实——于是没凭据时必须落到浏览器自动化，而不是报错收场。选择逻辑在
//! [`cli::choose_lane`]，它是个纯函数：预演讲出来的车道与真走的车道不会是两回事。
//!
//! # 风险（先读这段再往下看）
//!
//! 与 B 站那条链相反，YouTube 这条**是**官方公开 API，走的是 Google 自己发的 OAuth
//! 令牌，不涉及逆向签名。但上传仍按 [`Risk::Mutating`] 分级：它会改变平台状态、会消耗
//! 每日配额，所以一律默认 dry-run，显式 `--execute` 才真的发。
//!
//! 自动化车道不同：它在 YouTube  Studio 的上传页里操作一个真实登录态的浏览器。2026-11-02
//! 起 Google 放松了「未验证项目必须 private」的限制，但**未验证 OAuth 应用的令牌 7 天
//! 过期**，且页面结构会变。所以这条车道默认**停在发布按钮之前**，`--execute` 才点它；
//! 一旦真的发布，回执必须来自回读而不是「点击没报错」。

mod api;
mod auth;
mod browser;
mod cli;
mod plan;

pub(crate) use cli::{YoutubeCommand, parse_youtube_command, run_youtube_capture};

/// 单个能力的风险级别。
///
/// 只有三档，且每档都被真实构造：`youtube status` 一个请求都不发，所以它不属于
/// B 站那套 `PublicRead`（「发了请求但不改状态」）。把「不联网」与「联网只读」混在
/// 一档，`risk:` 行就会对一条完全离线的命令撒谎。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Risk {
    /// 不发任何网络请求，只读本机配置与文件。
    Local,
    /// 开浏览器 / 起本地端口换授权：不碰平台上的任何内容。
    Session,
    /// 会改平台状态：上传、发布。
    Mutating,
}

impl Risk {
    /// 是否可能改变平台状态。`--execute` 护栏只读这一位。
    ///
    /// 这里故意**没有** `requires_credentials()`：B 站能拿它做「要不要加载 cookie」
    /// 的闸门，是因为那里一个风险等级对应一条链路；YouTube 的 `Mutating` 同时覆盖
    /// API（要三项 OAuth）与浏览器（只要页面登录态）两条车道，拿等级判凭据只会说谎。
    /// 凭据判据在 `auth::probe`，车道选择由它驱动 `cli::choose_lane`。
    pub(crate) fn mutates(self) -> bool {
        matches!(self, Self::Mutating)
    }

    /// 对外文案。写进每条输出的 `risk:` 行，别另抄一份。
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Local => "local: no network request, no credential values printed",
            Self::Session => {
                "session: opens a browser and listens on localhost so you can authorize; no platform state change"
            }
            Self::Mutating => {
                "mutating: changes platform state and spends upload quota (dry-run by default)"
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Risk;

    /// 分级一旦错位，「默认 dry-run」这条护栏就失效了：`Mutating` 被判成不写，
    /// 上传就会在没有 `--execute` 的情况下真的发出去。
    #[test]
    fn only_mutating_writes() {
        assert!(!Risk::Local.mutates());
        // 授权这一步不改平台状态：它一旦被判成 mutating，`run_auth` 会要求
        // --execute 才肯起授权页，而它正是为了拿凭据才跑的。
        assert!(!Risk::Session.mutates());
        assert!(Risk::Mutating.mutates());
    }

    /// 文案必须**双向**诚实：会改状态的说 dry-run，不改状态的别说；会开浏览器的说
    /// browser，不开浏览器的别说；会联网的说 network，不联网的别说。
    ///
    /// 只测一半时另一半全绿（`bili/mod.rs` 的同名测试记录了实测的漏网方式）。`risk:`
    /// 行是操作者在 `--execute` 之前唯一能看见的提示。
    #[test]
    fn risk_labels_are_honest_in_both_directions() {
        // (变体, 必须含, 不得含)。期望值写死字面量，不用 `mutates()` 推（那会自指）。
        let cases: [(Risk, &[&str], &[&str]); 3] = [
            (
                Risk::Local,
                &["no network"],
                &["dry-run", "browser", "quota"],
            ),
            (Risk::Session, &["browser"], &["dry-run", "quota"]),
            (Risk::Mutating, &["dry-run", "quota"], &["browser"]),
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
    #[test]
    fn risk_labels_are_never_copied_into_the_submodules() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/youtube");
        let mut checked = 0;
        for entry in std::fs::read_dir(&dir).expect("读 src/youtube") {
            let path = entry.expect("目录项").path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("rs") {
                continue;
            }
            if path.file_name().and_then(|name| name.to_str()) == Some("mod.rs") {
                continue;
            }
            let text = std::fs::read_to_string(&path).expect("读源文件");
            for risk in [Risk::Local, Risk::Session, Risk::Mutating] {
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
            checked >= 4,
            "src/youtube 下应至少 4 个子模块源文件，实际 {checked}（目录读空了就等于没守卫）"
        );
    }
}
