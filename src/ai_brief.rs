//! AI 草稿提示的「动笔前判断」段。
//!
//! 2026-12-13：用户看到陈小浩 @haoge6699 的一条推文（小红书图文 skill：先问清需求
//! 再判风格、给「不建议 + 理由」）后，在四个选项里选了「接进 AI 草稿提示」。
//! 吸收的只有**流程结构**：动笔前先判断、给不建议的理由、把未决问题挪出正文。
//! 不吸收它的图像生成与提示词风格库，也不吸收任何平台数据——那条推文里的
//! 「一个月 96 万曝光」没有可核验的证据，提示里不许出现这类数字。
//!
//! 这段提示只**追加**到 `write` / `draft-from-inbox` 的 user prompt，不改既有要求；
//! `polish` / `expand` / `ship --ai` 改的是已有文章，不塞澄清。
//!
//! 落点为什么是 frontmatter 未知 key、而不是 HTML 注释：行内渲染会把 `<` 转义成
//! `&lt;`（见 `src/markdown/inline.rs`），写在正文里的注释会以**可见文字**出现在
//! 读者面前；而 frontmatter 在渲染前被 `strip_frontmatter` 整块丢掉，
//! `parse_frontmatter` 对未知 key 走 `_ => {}`。两条各有测试钉住
//! （`body_html_comments_become_visible_text` /
//! `unknown_frontmatter_keys_never_reach_rendered_html`）。
//!
//! 本模块是纯文本：零依赖（`tests/module_boundaries.rs` 的底座清单收录 `ai_brief`），
//! 不许在这里发起网络、调用 AI 或生成图像。

/// 接在 user prompt 要求之后的「动笔前判断」提示段。
pub const PRE_WRITE_BRIEF: &str = r#"动笔前先判断，再写：
1. 先判断这份输入的内容类型与传播目标（读者读完要带走什么），再决定结构与 Block 组合；Block 只用 system prompt 里已列出的模板名，不要发明新名字（没列出的名字只会渲染成普通容器）。
2. 写一条「不建议的结构 + 理由」，放进 frontmatter 的单行双引号标量 `not_recommended: "结构；理由"`：理由只能来自素材本身或本提示列出的约束，不许编造平台数据、阅读量、算法规则或任何未给定的数字。
3. 不要替用户决定 theme / cover_style / cover（来源补充要求里已明确给出的除外）：这些由用户与配置决定，素材没写就留空。
4. 有信息缺口时，把待确认问题写进 frontmatter 的单行双引号标量 `open_questions: "问题一；问题二"`（单行，不要换行，值里不要出现双引号）；不要把问题写进正文，也不要写成 HTML 注释——渲染会把注释转义成读者可见的文字。
5. 结构服从素材：字数与结构要求是上限不是配额，素材撑不起就写短，不要为了凑长度编内容。
6. 不要要求生成任何图片或封面图：本工具不生成图像，封面由 moonpub cover 另行处理。
7. 如果内容类型是教程/操作步骤：开头三行写清读完能得到什么、需要什么条件、大概花多久；一步只做一件事，每步写清「操作 → 应该看到什么 → 没看到怎么办」；验证写成看得见的结果（不要写「确认配置成功」）；界面文案用「」，命令、文件名、参数用代码格式；含糊处给具体示例，不写「显然」「很简单」「直接操作即可」「自行研究」；图注连续编号，不写「如下图」「上图」这类会随排版漂移的指代；遇到过的坑写成「现象 / 可能原因 / 解决办法」三列表格，只写你真遇到过的。
8. 开头钩子如需备选角度，只从这 6 类里挑与素材相符的 1–2 类试写（不是必填，素材撑不起就直接用平实陈述句）：数字开场 / 反常识 / 个人转变 / 权威引用 / 承认失误 / 未来冲击。事实约束：数字必须来自素材原文或可核对的本地数据，不得编造；反常识与个人转变只写真实经历，不虚构「我试了 N 次」或前后对比；权威引用必须给出素材里实际存在的出处，不伪造书名、论文、机构或引语；承认失误只写素材里真实记录的失败，不替用户编黑历史；未来冲击只描述已知事实的直接后果，不编造时间表、百分比或平台算法结论。所有角度都不得写成「总是 / 你一定 / 的真相」等空壳句式，也不得含引流、导流、诱导分享或高危广告法措辞（发布前仍由 `copy_risk` / `diversion` 门禁核查）。"#;

#[cfg(test)]
mod tests {
    use super::PRE_WRITE_BRIEF;
    use crate::article::{parse_frontmatter, strip_frontmatter};
    use crate::markdown::md_to_wechat_html;
    use crate::theme::{Theme, YELLOWISH_THEMES};

    #[test]
    fn brief_requires_judging_before_writing() {
        assert!(PRE_WRITE_BRIEF.contains("动笔前先判断"));
        assert!(PRE_WRITE_BRIEF.contains("内容类型与传播目标"));
        assert!(PRE_WRITE_BRIEF.contains("不建议的结构 + 理由"));
    }

    #[test]
    fn brief_forbids_invented_platform_data() {
        assert!(PRE_WRITE_BRIEF.contains("不许编造平台数据"));
        assert!(PRE_WRITE_BRIEF.contains("阅读量"));
        assert!(PRE_WRITE_BRIEF.contains("算法规则"));
        // 提示自己也不许带这类数字：那条推文的「96 万曝光」没有可核验证据。
        assert!(!PRE_WRITE_BRIEF.contains("96"));
        assert!(!PRE_WRITE_BRIEF.contains("曝光"));
    }

    #[test]
    fn brief_never_decides_theme_or_cover_for_the_user() {
        assert!(PRE_WRITE_BRIEF.contains("不要替用户决定 theme / cover_style / cover"));
        assert!(PRE_WRITE_BRIEF.contains("素材没写就留空"));
    }

    /// 提示里若出现具体主题名，必须不是被否决的黄色系。
    ///
    /// 判据从 `theme::YELLOWISH_THEMES` 取，不在这里另抄一份清单——第二份清单
    /// 迟早与真源分叉，而分叉之后没人知道哪份是真的。
    #[test]
    fn brief_never_names_a_yellowish_theme() {
        for name in YELLOWISH_THEMES {
            assert!(
                !PRE_WRITE_BRIEF.contains(&format!("theme: {name}")),
                "提示里引导了被否决的黄色系主题 `{name}`"
            );
        }
    }

    #[test]
    fn brief_keeps_open_questions_out_of_the_body() {
        assert!(PRE_WRITE_BRIEF.contains("open_questions"));
        assert!(PRE_WRITE_BRIEF.contains("not_recommended"));
        assert!(PRE_WRITE_BRIEF.contains("不要把问题写进正文"));
        assert!(PRE_WRITE_BRIEF.contains("HTML 注释"));
    }

    #[test]
    fn brief_never_asks_for_image_generation() {
        assert!(PRE_WRITE_BRIEF.contains("不要要求生成任何图片"));
        assert!(PRE_WRITE_BRIEF.contains("本工具不生成图像"));
    }

    /// 教程写作规则吸收自用户 2026-12-22 给的《图文教程制作指南》：
    /// 只对教程/操作步骤类内容生效，且不新增平台数字或主题推荐。
    #[test]
    fn brief_covers_tutorial_step_rules() {
        assert!(PRE_WRITE_BRIEF.contains("教程/操作步骤"));
        assert!(PRE_WRITE_BRIEF.contains("一步只做一件事"));
        assert!(PRE_WRITE_BRIEF.contains("应该看到什么"));
        assert!(PRE_WRITE_BRIEF.contains("没看到怎么办"));
        assert!(PRE_WRITE_BRIEF.contains("确认配置成功"));
        assert!(PRE_WRITE_BRIEF.contains("现象 / 可能原因 / 解决办法"));
        assert!(PRE_WRITE_BRIEF.contains("如下图"));
    }

    /// 6 个钩子角度是备选而非配额，且每一类都带事实约束，禁止编数字、引语与经历。
    #[test]
    fn brief_offers_six_fact_constrained_hook_angles() {
        for angle in [
            "数字开场",
            "反常识",
            "个人转变",
            "权威引用",
            "承认失误",
            "未来冲击",
        ] {
            assert!(PRE_WRITE_BRIEF.contains(angle), "缺少钩子角度 {angle}");
        }
        assert!(PRE_WRITE_BRIEF.contains("不是必填"));
        assert!(PRE_WRITE_BRIEF.contains("数字必须来自素材原文"));
        assert!(PRE_WRITE_BRIEF.contains("只写真实经历"));
        assert!(PRE_WRITE_BRIEF.contains("不伪造书名、论文、机构或引语"));
        assert!(PRE_WRITE_BRIEF.contains("不替用户编黑历史"));
        assert!(PRE_WRITE_BRIEF.contains("不编造时间表、百分比或平台算法结论"));
        assert!(PRE_WRITE_BRIEF.contains("copy_risk"));
        assert!(PRE_WRITE_BRIEF.contains("diversion"));
    }

    /// 未决问题与「不建议」的落点必须真的安全：frontmatter 整块在渲染前被丢掉，
    /// 未知 key 不进 `Frontmatter`，也不出现在成品 HTML 里。
    #[test]
    fn unknown_frontmatter_keys_never_reach_rendered_html() {
        let md = "---\ntitle: 演示\nopen_questions: \"问题一；问题二\"\nnot_recommended: \"不要用时间线；素材没有时间顺序\"\n---\n\n正文段落。\n";

        let front = parse_frontmatter(md);
        assert_eq!(front.title.as_deref(), Some("演示"));

        let html = md_to_wechat_html(strip_frontmatter(md), &Theme::from_name("default"));

        assert!(html.contains("正文段落"));
        assert!(!html.contains("open_questions"));
        assert!(!html.contains("not_recommended"));
        assert!(!html.contains("问题一"));
        assert!(!html.contains("时间线"));
    }

    /// 正文里的 HTML 注释不是安全落点：行内渲染把 `<` 转义成 `&lt;`，
    /// 注释会以可见文字出现在读者面前。
    #[test]
    fn body_html_comments_become_visible_text() {
        let html = md_to_wechat_html(
            "正文。\n\n<!-- 待确认：作者是谁 -->\n",
            &Theme::from_name("default"),
        );

        assert!(html.contains("&lt;!--"), "注释被转义成可见文字：{html}");
        assert!(html.contains("待确认：作者是谁"));
    }
}
