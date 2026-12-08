//! 1:1 分享卡：1080×1080 方图，用独立短标题，不把 21:9 长标题挤进来。
//!
//! 借鉴 guizang-social-card-skill 的 `title-shortener` / `platform-specs` 规则，
//! 只吸收「短标题 + 方卡独立出图」的做法，不复制其 AGPL 代码或模板。
//! 配色固定墨绿 + 冷白，避开项目禁用黄色系（`YELLOWISH_STYLES`）。

use std::path::{Path, PathBuf};

use super::capture::capture_html;

/// 1:1 方卡画布边长。微信分享到聊天/朋友圈按方形裁切，出图就用方形画布。
pub const SQUARE_PX: u32 = 1080;

/// 短标题可机检区间的上下界（中文字符数）。
///
/// 来源：guizang `references/title-shortener.md` 的实测——4–10 字在 1080×1080
/// 上做 88–120px 大字可读；少于 4 字撑不起画面，多于 10 字只能缩字号或换行成段。
pub const SHORT_TITLE_MIN: usize = 4;
pub const SHORT_TITLE_MAX: usize = 10;

/// 检查短标题是否适合 1:1 方卡。返回人可读的问题列表，空表示通过。
///
/// 只做**可机检**的部分：长度、句读标点、疑问式开头。
/// 「动宾结构」属于语义判断，机检会误伤（「秋日的山」这类好标题不是动宾），
/// 留给作者肉眼确认，不假装能测。
pub fn short_title_issues(title: &str) -> Vec<String> {
    let title = title.trim();
    let mut issues = Vec::new();

    if title.is_empty() {
        issues.push("short title is empty".to_owned());
        return issues;
    }

    let chars: Vec<char> = title.chars().collect();
    if chars.len() < SHORT_TITLE_MIN {
        issues.push(format!(
            "short title has {} chars; 1:1 covers need at least {SHORT_TITLE_MIN}",
            chars.len()
        ));
    }
    if chars.len() > SHORT_TITLE_MAX {
        issues.push(format!(
            "short title has {} chars; squeeze it to {SHORT_TITLE_MAX} — a 1:1 cover is not a \
             shrunken 21:9 title",
            chars.len()
        ));
    }

    // 方卡标题要么一行、要么硬断成两行；句读标点会让浏览器自由折行，
    // 出来的行数不可控（guizang 实测 3+ 行会塌成段落）。
    // 不把 `.` / `,` 算句读：`3.4kg` 小数点、`3,000` 千分位是好标题的常见写法。
    let punctuation = ['，', '。', '！', '？', '；', '：', '、', '!', '?', ';', ':'];
    if title.chars().any(|ch| punctuation.contains(&ch)) {
        issues.push(
            "short title contains punctuation; drop it and let the type carry the pause".to_owned(),
        );
    }

    // 疑问式标题天然偏长，方卡放不下（guizang 反模式清单）。
    for prefix in ["如何", "怎样", "怎么", "为什么", "什么是", "为何"] {
        if title.starts_with(prefix) {
            issues.push(format!(
                "short title starts with `{prefix}`; use a declarative form instead"
            ));
            break;
        }
    }

    issues
}

/// 方卡 HTML 文件名：`<slug>.cover-square.html`。
///
/// 刻意不用 `.cover.html`：`cover_html_path` 的那份是 21:9 主图，两份混写会互相覆盖。
pub fn square_html_path(article_path: &Path) -> PathBuf {
    side_path(article_path, "html")
}

/// 方卡 PNG 文件名：`<slug>.cover-square.png`。
///
/// 不叫 `.cover.png`：`cover_image_path()` 会按 `.cover.{png,jpg,jpeg}` 找草稿封面，
/// 方卡要是占了这个名字，就会把 1:1 图传成微信首图。
pub fn square_png_path(article_path: &Path) -> PathBuf {
    side_path(article_path, "png")
}

fn side_path(article_path: &Path, ext: &str) -> PathBuf {
    let slug = article_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("cover");
    let dir = article_path.parent().unwrap_or(article_path);
    dir.join(format!("{slug}.cover-square.{ext}"))
}

/// 生成 1080×1080 方卡 HTML。墨绿底 + 冷白大字 + 青绿细线，无黄色。
fn render_square_html(title: &str, author: &str, tag: Option<&str>) -> String {
    let title = crate::html::escape(title.trim());
    let author = crate::html::escape(author.trim());
    let tag_html = tag
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| {
            format!(
                "<p style=\"margin:0 0 46px 0;font-size:26px;letter-spacing:.22em;color:#6fae91;\">{}</p>",
                crate::html::escape(s)
            )
        })
        .unwrap_or_default();
    let author_html = if author.is_empty() {
        String::new()
    } else {
        format!(
            "<p style=\"margin:56px 0 0 0;font-size:26px;letter-spacing:.08em;color:#c3d8cd;\">{author}</p>"
        )
    };

    // 不用 CSS 变量、不用 class：这是一份独立 HTML，由 Chrome 本地截图，
    // 不进微信正文，但仍按最小面写，避免文件名/作者带引号时破版。
    format!(
        concat!(
            "<!doctype html><html lang=\"zh\"><head><meta charset=\"utf-8\">",
            "<style>html,body{{margin:0;padding:0;width:1080px;height:1080px;}}",
            "body{{background:#12352a;color:#eef4f0;",
            "font-family:'PingFang SC','Noto Sans CJK SC','Microsoft YaHei',sans-serif;",
            "display:flex;flex-direction:column;align-items:center;justify-content:center;",
            "text-align:center;box-sizing:border-box;}}",
            ".rule{{width:96px;height:3px;background:#6fae91;margin:0 auto 46px;}}</style>",
            "</head><body>",
            "{tag_html}",
            "<h1 style=\"margin:0;font-size:112px;font-weight:500;line-height:1.24;",
            "letter-spacing:.02em;max-width:900px;\">{title}</h1>",
            "<p class=\"rule\"></p>",
            "{author_html}",
            "</body></html>"
        ),
        tag_html = tag_html,
        title = title,
        author_html = author_html,
    )
}

/// 写方卡 HTML 到文章目录，返回路径。
pub fn write_square_html(
    article_path: &Path,
    title: &str,
    author: &str,
    tag: Option<&str>,
) -> Result<PathBuf, crate::error::AppError> {
    let path = square_html_path(article_path);
    std::fs::write(&path, render_square_html(title, author, tag)).map_err(|source| {
        crate::error::AppError::Io {
            path: path.clone(),
            source,
        }
    })?;
    Ok(path)
}

/// 把方卡 HTML 截成 1080×1080 PNG。返回 `Some(message)` 表示截图被跳过或失败。
pub fn capture_square_png(html_path: &Path, png_path: &Path) -> Option<String> {
    capture_html(html_path, png_path, SQUARE_PX, SQUARE_PX, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_title_accepts_four_to_ten_chars() {
        // 小数点 / 千分位不算句读：guizang 自己的好标题样例就是「装备减重 3.4kg」。
        for title in [
            "AI 接管便签纸",
            "装备减重 3.4kg",
            "北京到大理",
            "为不丑不为美",
        ] {
            assert!(short_title_issues(title).is_empty(), "{title}");
        }
    }

    #[test]
    fn short_title_rejects_squeezed_long_title() {
        let issues = short_title_issues("开源了一个 Skill，让 AI 接管你屏幕边那张便签纸");
        assert!(issues.iter().any(|i| i.contains("chars")));
        assert!(issues.iter().any(|i| i.contains("punctuation")));
    }

    #[test]
    fn short_title_rejects_question_form() {
        for title in ["如何减重装备", "为什么去大理", "什么是好内容"] {
            let issues = short_title_issues(title);
            assert!(
                issues.iter().any(|i| i.contains("declarative")),
                "{title}: {issues:?}"
            );
        }
    }

    #[test]
    fn short_title_rejects_empty() {
        assert_eq!(
            short_title_issues("   "),
            vec!["short title is empty".to_owned()]
        );
    }

    #[test]
    fn short_title_reports_both_length_bounds() {
        assert!(
            short_title_issues("三者")
                .iter()
                .any(|i| i.contains("at least 4"))
        );
        assert!(
            short_title_issues("一二三四五六七八九十一")
                .iter()
                .any(|i| i.contains("squeeze"))
        );
    }

    #[test]
    fn square_html_is_fixed_canvas_and_escapes_user_text() {
        let html = render_square_html("测试 <div> & \"q\"", "作者 <script>", Some("TAG &"));
        assert!(html.contains("width:1080px"));
        assert!(html.contains("height:1080px"));
        assert!(html.contains("#12352a"));
        assert!(html.contains("&lt;div&gt;"));
        assert!(html.contains("&lt;script&gt;"));
        assert!(html.contains("TAG &amp;"));
        assert!(!html.contains("<script>"));
    }

    #[test]
    fn square_html_omits_empty_author_and_tag() {
        let html = render_square_html("标题四字", "", None);
        assert!(!html.contains("#c3d8cd"));
        assert!(!html.contains("letter-spacing:.22em"));
    }

    #[test]
    fn square_paths_do_not_collide_with_main_cover() {
        let article = Path::new("/vault/Posts/demo.md");
        assert_eq!(
            square_png_path(article),
            PathBuf::from("/vault/Posts/demo.cover-square.png")
        );
        assert_eq!(
            square_html_path(article),
            PathBuf::from("/vault/Posts/demo.cover-square.html")
        );
        assert_ne!(
            square_png_path(article),
            super::super::cover_png_path(article)
        );
    }

    #[test]
    fn square_html_avoids_yellow_palette() {
        let html = render_square_html("装备减重 3.4kg", "作者", Some("AI"));
        let lower = html.to_ascii_lowercase();
        for banned in ["#ffd500", "#fef3c7", "#f59e0b", "#78350f", "#fffbeb"] {
            assert!(!lower.contains(banned), "方卡不该出现黄色 {banned}");
        }
    }
}
