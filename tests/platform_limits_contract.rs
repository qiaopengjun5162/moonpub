//! 平台限制的数字必须只有一个真源，文档抄的那一份由机器对账。
//!
//! 起因是外部借鉴来的一条做法：多平台系统把平台能力做成**可查询数据**（标题 / 正文 /
//! 媒体数量），文档明确提醒「不要硬编码一套通用参数」。我方照做之后（`moonpub
//! capabilities --json` 现在带 `content_limits`），下一个问题立刻出现：文档里那些
//! 「最多 9 张图」「18 张是单篇可用上限」是不是也开始各写一份？
//!
//! 本仓对「对外数字」的既定纪律是**门禁而非手抄**（`AGENTS.md`：`landing_page_catalog_numbers_match_source_registries`
//! 对源码数组、`documented_command_count_lower_bound_matches_registry` 对
//! `help::COMMANDS`）。这里补的是同一族的第三个消费者，形状也一样：**期望串由真值
//! `format!` 出来再拿去比对文档**，数字不从文档解析、也不在本文件硬编码——写死 9
//! 的话，改成 5 之后本文件会跟着红，但红的原因是「文档没改」而不是「真值变了」，
//! 那种红会把人推向「顺手把测试里的 9 也改成 5」。

use std::fs;
use std::path::Path;

/// 一条对账：文档 `doc` 必须原样含有用 `phrase` 套上注册表真值后得到的那句短语。
struct DocNumberTie {
    doc: &'static str,
    capability: &'static str,
    limit: &'static str,
    /// 用 `{max}` 占位的文档原话骨架。刻意写成完整短语而不是「文档里出现这个数字」，
    /// 因为 `9` 在任何中文文档里都随处可见，只比数字等于没比。
    phrase: &'static str,
}

const TIES: &[DocNumberTie] = &[
    DocNumberTie {
        doc: "docs/ARCHITECTURE_BOUNDARIES_ZH.md",
        capability: "bilibili-image-post",
        limit: "max_images",
        phrase: "一条动态最多 {max} 张图",
    },
    DocNumberTie {
        doc: "docs/COMMANDS_ZH.md",
        capability: "bilibili-image-post",
        limit: "max_images",
        phrase: "一条动态最多 {max} 张图",
    },
    DocNumberTie {
        doc: "docs/XHS_PUBLISH_ZH.md",
        capability: "xiaohongshu-package",
        limit: "max_images_per_note",
        phrase: "{max} 张是单篇可用上限",
    },
    DocNumberTie {
        doc: "docs/XHS_PUBLISH_ZH.md",
        capability: "xiaohongshu-package",
        limit: "title_units",
        phrase: "标题 ≤{max} 字",
    },
    DocNumberTie {
        doc: "docs/XHS_PUBLISH_ZH.md",
        capability: "xiaohongshu-package",
        limit: "body_chars",
        phrase: "正文 ≤{max} 字",
    },
];

/// 从能力注册表取真值，不回落到文档、也不在本文件写字面量。
fn registry_max(capability: &str, limit: &str) -> usize {
    moonpub::plugin::builtin_capabilities()
        .into_iter()
        .find(|item| item.id == capability)
        .unwrap_or_else(|| panic!("能力注册表里没有 `{capability}`，对账失去真值来源"))
        .content_limits
        .iter()
        .find(|item| item.name == limit)
        .unwrap_or_else(|| panic!("`{capability}` 没登记限制 `{limit}`"))
        .max
}

fn read(doc: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(doc);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("读不到 {doc}: {e}"))
}

#[test]
fn documented_platform_numbers_match_the_capability_registry() {
    for tie in TIES {
        let max = registry_max(tie.capability, tie.limit);
        let expected = tie.phrase.replace("{max}", &max.to_string());
        let text = read(tie.doc);

        assert!(
            text.contains(&expected),
            "`{}` 里的「{}」与能力注册表不一致（真值是 {}）。改数字只该改执行侧那一处常量，\
             然后同步这句文档；不要改本测试里的期望。",
            tie.doc,
            tie.phrase,
            max
        );
    }
}

/// 反向自测：证明上面那条不是恒真。把任一数字改成别的值，对账必须找不到——
/// 这一步是必要的，因为 `contains` 的期望串一旦写松（比如只留数字），测试会
/// 永远绿而什么都守不住。
#[test]
fn the_tie_breaks_when_the_documented_number_drifts() {
    for tie in TIES {
        let true_max = registry_max(tie.capability, tie.limit);
        let drifted = tie.phrase.replace("{max}", &(true_max + 1).to_string());
        let text = read(tie.doc);

        assert!(
            !text.contains(&drifted),
            "`{}` 竟然同时含「{}」和「{}」，说明这句短语太宽松，对账抓不到漂移",
            tie.doc,
            tie.phrase,
            drifted
        );
    }
}

/// 注册表对外形状的最小断言：数字必须是 JSON number，且每条限制都带单位与证据档位。
/// 这条刻意不重复 `src/plugin.rs` 里的单测，它守的是**跨模块的对外契约**：
/// `capabilities --json` 是插件与 agent 读的接口，字段形状变了要在这里红。
#[test]
fn the_json_shape_keeps_limits_as_numbers_with_units() {
    let json = moonpub::plugin::capabilities_json();

    assert!(
        json.contains(r#""max":9,"unit":"images","source":"platform_unverified""#),
        "B 站张数在 JSON 里必须是数字并带上「平台文档口径、本账号未实测」这一档: {json}"
    );
    assert!(
        json.contains(r#""max":1000,"unit":"chars","source":"local""#),
        "正文上限必须标明是本仓本地保护，不能伪装成平台规则: {json}"
    );
    assert!(
        !json.contains(r#""max":""#),
        "限制值不许退化成字符串（数字保持数字，否则 agent 得自己解析）"
    );
}
