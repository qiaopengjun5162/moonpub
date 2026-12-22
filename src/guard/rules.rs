//! 数据化危险命令规则库（EARS 17）：严格 TOML 解析 + 内嵌规则库，坏数据 fail-closed。
//!
//! 规则数据放在 `rules-data.toml`（`[[rule]]` + id / category / needle / verdict）。
//! 解析走 `toml` + serde `deny_unknown_fields`：未知字段、缺字段、空 needle、重复 id、
//! 非法 verdict 或空规则集一律返回 `Err`，调用方据此阻断而不是按「无规则」放行。

use std::collections::BTreeSet;
use std::sync::OnceLock;

use serde::Deserialize;

/// 一条规则的判定动作：阻断或复核。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuleVerdict {
    /// 直接阻断。
    Block,
    /// 转人工复核。
    Review,
}

/// 解析后的一条数据化规则。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rule {
    /// 规则唯一 id（重复即坏数据）。
    pub id: String,
    /// 规则类别（灾难性删除 / 破坏性 git / 数据库 / 敏感读取 / 权限磁盘容器 / 解码执行）。
    pub category: String,
    /// 触发子串（小写匹配）。
    pub needle: String,
    /// 触发后的动作。
    pub verdict: RuleVerdict,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRuleSet {
    rule: Vec<RawRule>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRule {
    id: String,
    category: String,
    needle: String,
    verdict: String,
}

fn build_rule(raw: RawRule) -> Result<Rule, String> {
    if raw.id.trim().is_empty() {
        return Err("规则缺 id".to_string());
    }
    if raw.category.trim().is_empty() {
        return Err(format!("规则 {} 缺 category", raw.id));
    }
    if raw.needle.trim().is_empty() {
        return Err(format!("规则 {} 的 needle 为空", raw.id));
    }
    let verdict = match raw.verdict.as_str() {
        "block" => RuleVerdict::Block,
        "review" => RuleVerdict::Review,
        other => {
            return Err(format!(
                "规则 {}：非法 verdict `{other}`（只接受 block / review）",
                raw.id
            ));
        }
    };
    Ok(Rule {
        id: raw.id,
        category: raw.category,
        needle: raw.needle,
        verdict,
    })
}

/// 解析规则库 TOML 文本；任何结构/取值问题都返回 `Err`（坏数据 fail-closed）。
pub fn parse_rules(src: &str) -> Result<Vec<Rule>, String> {
    let raw: RawRuleSet = toml::from_str(src).map_err(|err| format!("规则库解析失败：{err}"))?;
    if raw.rule.is_empty() {
        return Err("规则库为空".to_string());
    }
    let mut seen = BTreeSet::new();
    let mut rules = Vec::with_capacity(raw.rule.len());
    for item in raw.rule {
        let rule = build_rule(item)?;
        if !seen.insert(rule.id.clone()) {
            return Err(format!("规则 id 重复：{}", rule.id));
        }
        rules.push(rule);
    }
    Ok(rules)
}

static EMBEDDED: OnceLock<Result<Vec<Rule>, String>> = OnceLock::new();

/// 加载内嵌规则库（首次解析后缓存）；坏数据返回 `Err`，调用方必须 fail-closed。
pub fn embedded_rules() -> &'static Result<Vec<Rule>, String> {
    EMBEDDED.get_or_init(|| parse_rules(include_str!("rules-data.toml")))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
    use super::*;

    #[test]
    fn parses_good_rules_and_rejects_bad_data() {
        let good =
            "[[rule]]\nid = \"R1\"\ncategory = \"cat\"\nneedle = \"boom\"\nverdict = \"block\"\n";
        let rules = parse_rules(good).unwrap();
        assert_eq!(rules.len(), 1);
        assert_eq!(rules[0].id, "R1");
        assert_eq!(rules[0].category, "cat");
        assert_eq!(rules[0].verdict, RuleVerdict::Block);

        assert!(parse_rules("").is_err(), "空文本必须报错");
        assert!(parse_rules("rule = []\n").is_err(), "空规则集必须报错");
        assert!(
            parse_rules("[[rule]]\nid = \"R\"\ncategory = \"c\"\nneedle = \"x\"\n").is_err(),
            "缺 verdict 必须报错"
        );
        assert!(
            parse_rules(
                "[[rule]]\nid = \"R\"\ncategory = \"c\"\nneedle = \"x\"\nverdict = \"nuke\"\n"
            )
            .is_err(),
            "非法 verdict 必须报错"
        );
        assert!(
            parse_rules(
                "[[rule]]\nid = \"R\"\ncategory = \"c\"\nneedle = \"  \"\nverdict = \"block\"\n"
            )
            .is_err(),
            "空 needle 必须报错"
        );
        assert!(
            parse_rules(
                "[[rule]]\nid = \"R\"\ncategory = \"c\"\nneedle = \"x\"\nverdict = \"block\"\nextra = 1\n"
            )
            .is_err(),
            "未知字段必须报错"
        );
        let dup = "[[rule]]\nid = \"R\"\ncategory = \"c\"\nneedle = \"x\"\nverdict = \"block\"\n[[rule]]\nid = \"R\"\ncategory = \"c\"\nneedle = \"y\"\nverdict = \"review\"\n";
        assert!(parse_rules(dup).is_err(), "重复 id 必须报错");
    }

    #[test]
    fn embedded_rules_parse_ok_and_cover_categories() {
        let rules = embedded_rules().as_ref().expect("内嵌规则库必须可解析");
        for category in [
            "catastrophic-rm",
            "git-destructive",
            "db-destructive",
            "secret-read",
            "privilege-disk-container",
            "decode-eval",
        ] {
            assert!(
                rules.iter().any(|r| r.category == category),
                "规则库缺少类别 {category}"
            );
        }
    }
}
