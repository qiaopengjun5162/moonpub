//! 话题预算：数出文案里会被平台识别成话题的 `#token`，把「正文自带话题 + `--tags`
//! 叠加」超上限挡在打包与填表之前。
//!
//! 背景（2027-01-01 快手真机）：共享文案尾行自带 8 个 `#话题`，打包器又把 `--tags`
//! 追加一行话题，点发布被平台打回「内容发布失败：话题标签数量超过上限：4」，前两轮
//! 实际没发出去。教训只写进检查表没进代码，同样的坑还能再踩——所以这里做成各平台
//! 共用的确定性判据，打包器与发布侧都拿它当硬门。

/// 文案里的话题名（去 `#`、去重、保持首次出现顺序）。
///
/// 口径与平台一致从严：`#` 后跟一串非空白、非 `#` 的字符就是一个话题名，
/// 紧跟的收尾 `#`（B 站 `#tag#` 写法）一并吃掉。`#tag`（抖音/快手/通用写法）
/// 与 `#tag#` 都归一成 `tag`。`C#`、单独的 `#`（如 Markdown 标题）不算；
/// `#1`、贴着字的 `#`（如 `C#话题`）会被计入——平台把 `#xxx` 一律当话题，
/// 本地判据宁可从严，报错信息把每个话题原样点名，误伤由人一眼裁决。
pub fn hashtag_topics(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '#' {
            continue;
        }
        let mut name = String::new();
        while let Some(&n) = chars.peek() {
            if n.is_whitespace() || n == '#' {
                break;
            }
            name.push(n);
            chars.next();
        }
        if chars.peek() == Some(&'#') {
            chars.next();
        }
        if name.is_empty() {
            continue;
        }
        if !out.contains(&name) {
            out.push(name);
        }
    }
    out
}

/// 话题总数（去重）超过 `max` 时返回 Err，把每个话题点名在报错里；
/// 未超限时返回话题列表，供回执/检查项打印核对。
///
/// `platform` 只进报错文案（「快手」「抖音」「B 站」），不做行为分叉。
pub fn ensure_topic_budget(text: &str, max: usize, platform: &str) -> Result<Vec<String>, String> {
    let topics = hashtag_topics(text);
    if topics.len() > max {
        let shown = topics
            .iter()
            .map(|t| format!("#{t}"))
            .collect::<Vec<_>>()
            .join(" ");
        return Err(format!(
            "{platform}话题共 {} 个（{shown}）超过上限 {max}；正文自带话题与 --tags 会叠加，\
             请裁剪话题（源 caption 不要自带话题行）后重新打包",
            topics.len()
        ));
    }
    Ok(topics)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_and_dedups_both_hash_forms() {
        assert_eq!(
            hashtag_topics("前文 #跑步 #夜跑# 尾行 #跑步"),
            vec!["跑步".to_owned(), "夜跑".to_owned()]
        );
        assert!(hashtag_topics("C# 不算，# 标题也不算，#1 算一个").len() == 1);
        assert!(hashtag_topics("没有任何话题").is_empty());
    }

    #[test]
    fn stacking_over_budget_is_rejected_with_names() {
        let copy = "标题\n\n正文\n\n#a #b #c #d";
        let err = ensure_topic_budget(copy, 3, "快手").unwrap_err();
        assert!(err.contains("4 个"), "{err}");
        assert!(err.contains("#a"), "{err}");
        // 同名话题去重后不占预算：3 个去重话题贴着上限应当放行。
        assert!(ensure_topic_budget("#a #a #b #c", 3, "快手").is_ok());
        assert!(ensure_topic_budget("#a #b", 3, "快手").is_ok());
    }
}
