use std::fs;
use std::path::{Path, PathBuf};

use crate::error::AppError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DraftWriteAction {
    Created,
    Updated,
}

impl DraftWriteAction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Created => "created",
            Self::Updated => "updated",
        }
    }
}

pub struct DraftWriteOutput {
    pub path: PathBuf,
    pub action: DraftWriteAction,
}

/// `new` 的骨架模板。`--template tutorial` 套用《图文教程制作指南》的教程骨架，
/// 默认仍是 `:::intro` / `:::summary` 两段空白骨架。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewTemplate {
    Default,
    Tutorial,
}

impl NewTemplate {
    /// `--template` 的可选值；拼错的名字返回 `None`，由命令层报 `UnknownOption`。
    pub fn parse(name: &str) -> Option<Self> {
        match name.trim() {
            "default" => Some(Self::Default),
            "tutorial" => Some(Self::Tutorial),
            _ => None,
        }
    }
}

pub fn new_article(articles_dir: &Path, title: &str) -> Result<String, AppError> {
    new_article_with_template(articles_dir, title, NewTemplate::Default)
}

pub fn new_article_with_template(
    articles_dir: &Path,
    title: &str,
    template: NewTemplate,
) -> Result<String, AppError> {
    let path = draft_article_path(articles_dir, title)?;
    let body = match template {
        NewTemplate::Default => default_article_template(title),
        NewTemplate::Tutorial => tutorial_article_template(title),
    };

    fs::write(&path, &body).map_err(|source| AppError::Io {
        path: path.clone(),
        source,
    })?;

    let shown = crate::human_path::display_path(articles_dir, &path);
    Ok(format!(
        "created\n  {shown}\nnext: moonpub render {shown}\nstep: write the article, then render it to html"
    ))
}

fn default_article_template(title: &str) -> String {
    format!(
        r#"---
title: {title}
digest:
date:
tags: []
---

:::intro

:::

:::summary

:::
"#
    )
}

/// 教程骨架：对应《图文教程制作指南》的可复制 Markdown 模板（定位 + 前置条件 +
/// 分步 + 排错四块必留，FAQ 与附录可选）。【】里是待替换的占位符，发布前
/// `preflight` 的 `tutorial_lint` 会提醒它们还没换成真实内容。
fn tutorial_article_template(title: &str) -> String {
    format!(
        r#"---
title: {title}
digest: 【一句话说明读者照着做完能得到什么】
date:
tags: [教程]
---

:::intro
【一句话定位】帮【谁】在【什么条件】下，用【多久】，完成【什么可验证的结果】。

- 预计耗时：【15 分钟】
- 难度：【入门】
- 更新于：【YYYY-MM】
- 适用版本：【软件 / 系统版本】
:::

## 完成后你会得到什么

【一两句话描述终点：读者最后会看到什么。】

![图 1 完成后效果](./images/01-result.png)

## 适用对象与前置条件

- 适用对象：【例如：第一次接触 XX 的 Windows 用户】
- 系统 / 版本：【Windows 10 / 11 64 位】
- 需要提前准备：【软件、账号、权限、网络条件】

## 步骤 1 · 【动词开头的标题】

![图 2 【这张图说明什么】](./images/02-step-1.png)

1. 操作：【具体点击哪里 / 输入什么，引用图上的序号 ①】
2. 预期结果：【做完后屏幕上应该看到什么】
3. 如果没看到：【见排错表第 1 条】

## 步骤 2 · 【动词开头的标题】

【按步骤 1 的格式继续补充，一步只做一件事】

预期结果：【做完后屏幕上应该看到什么】；如果没看到，见排错表第 1 条。

## 常见问题与排错

| 现象 | 可能原因 | 解决办法 |
| --- | --- | --- |
| 【读者看到的原话或报错】 | 【最常见的原因】 | 【可以直接照做的动作】 |

## FAQ

### 【问题 1：为什么这样做？】

【简短回答，不超过 3 行。】

## 附录

- 术语表：【术语 = 一句大白话解释】
- 参考链接：【标题 + 链接】
- 更新记录：【YYYY-MM】首版发布

:::summary
【回扣开头的一句话：读者现在能做到什么】
:::
"#
    )
}

pub fn write_article_file(
    articles_dir: &Path,
    title: &str,
    content: &str,
) -> Result<PathBuf, AppError> {
    let path = draft_article_path(articles_dir, title)?;
    fs::write(&path, content).map_err(|source| AppError::Io {
        path: path.clone(),
        source,
    })?;
    Ok(path)
}

pub fn write_or_update_article_file(
    articles_dir: &Path,
    title: &str,
    content: &str,
) -> Result<DraftWriteOutput, AppError> {
    let path = draft_article_output_path(articles_dir, title)?;
    let action = if path.exists() {
        DraftWriteAction::Updated
    } else {
        DraftWriteAction::Created
    };
    fs::write(&path, content).map_err(|source| AppError::Io {
        path: path.clone(),
        source,
    })?;
    Ok(DraftWriteOutput { path, action })
}

fn draft_article_path(articles_dir: &Path, title: &str) -> Result<PathBuf, AppError> {
    let path = draft_article_output_path(articles_dir, title)?;
    if path.exists() {
        return Err(AppError::Io {
            path,
            source: std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                "article already exists",
            ),
        });
    }
    Ok(path)
}

/// Windows 保留字符与路径分隔符换成全角，控制字符直接丢。
///
/// 标题是用户自由文本（`new <title>`、`write <idea>`），此前这里只做
/// 「空白→连字符」，于是 `/` 原样留在文件名里，两个真实后果都能用二进制复现：
/// `moonpub new "a/b"` 写到并不存在的 `drafts/a/b.md` 直接失败；更糟的是
/// `moonpub new "../x"` 把文件写到 `Articles/x.md`（drafts 之外）却打印
/// `created`。`quote` 早就知道这件事——它宁可用 `slugify_shared` 绕开，也不肯
/// 复用这条路径（见 `quote.rs` 的 `generate_quote` 注释）。
///
/// 做法借自 cobalt `api/src/processing/create-filename.js` 的 `sanitizeString`：
/// 逐字符换成跨平台合法的全角字符而不是删掉，`3/4` 变成 `3／4` 仍然读得出来。
/// 全角斜杠不是路径分隔符，所以「穿越出去」和「写到不存在的子目录」一并消失。
/// 保留大小写与中文——`new <title>` 的文件名大小写是 release smoke 钉住的契约。
fn sanitize_title_char(ch: char) -> Option<char> {
    if ch.is_control() {
        // C0、DEL、C1：进了文件名只是噪声，`\n` 之外还会在 shell 里断行。
        return None;
    }
    Some(match ch {
        '/' => '／',
        '\\' => '＼',
        ':' => '：',
        '*' => '＊',
        '?' => '？',
        '"' => '＂',
        '<' => '＜',
        '>' => '＞',
        '|' => '｜',
        other => other,
    })
}

fn draft_article_output_path(articles_dir: &Path, title: &str) -> Result<PathBuf, AppError> {
    let drafts = articles_dir.join("Articles").join("drafts");
    fs::create_dir_all(&drafts).map_err(|source| AppError::Io {
        path: drafts.clone(),
        source,
    })?;

    let slug = title
        .chars()
        .filter_map(|ch| {
            if ch.is_whitespace() {
                Some('-')
            } else {
                sanitize_title_char(ch)
            }
        })
        .collect::<String>()
        .split('-')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-");

    // 只由控制字符组成的标题清洗完是空的，直接拼会得到隐藏文件 `drafts/.md`。
    let slug = if slug.is_empty() { "untitled" } else { &slug };

    Ok(drafts.join(format!("{slug}.md")))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use crate::draft::{
        DraftWriteAction, NewTemplate, new_article, new_article_with_template, write_article_file,
        write_or_update_article_file,
    };
    use crate::error::AppError;
    use crate::test_helpers::temp_root;

    #[test]
    fn new_article_creates_template_in_drafts() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("draft-new")?;

        let output = new_article(&root, "我的 第一篇 文章")?;

        let path = root.join("Articles/drafts/我的-第一篇-文章.md");
        let content = fs::read_to_string(&path)?;
        assert!(
            output.contains("  Articles/drafts/我的-第一篇-文章.md"),
            "{output}"
        );
        assert!(content.contains("title: 我的 第一篇 文章"));
        assert!(content.contains(":::intro"));
        assert!(content.contains(":::summary"));

        fs::remove_dir_all(root)?;
        Ok(())
    }

    /// 教程模板对应《图文教程制作指南》的骨架：定位、前置条件、分步（含预期与
    /// 没看到怎么办）、三列排错表、FAQ 与附录，标签自带「教程」让 preflight 的
    /// `tutorial_lint` 认得出这是教程类文章。
    #[test]
    fn new_article_with_tutorial_template_writes_steps_and_troubleshooting()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("draft-tutorial")?;

        let output = new_article_with_template(&root, "安装演示", NewTemplate::Tutorial)?;

        let path = root.join("Articles/drafts/安装演示.md");
        let content = fs::read_to_string(&path)?;
        assert!(
            output.contains("next: moonpub render Articles/drafts/安装演示.md"),
            "{output}"
        );
        assert!(content.contains("tags: [教程]"), "{content}");
        assert!(content.contains("## 步骤 1 ·"), "{content}");
        assert!(content.contains("## 常见问题与排错"), "{content}");
        assert!(
            content.contains("| 现象 | 可能原因 | 解决办法 |"),
            "{content}"
        );
        assert!(content.contains(":::summary"), "{content}");

        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn new_template_parses_known_names_only() {
        assert_eq!(NewTemplate::parse("default"), Some(NewTemplate::Default));
        assert_eq!(
            NewTemplate::parse(" tutorial "),
            Some(NewTemplate::Tutorial)
        );
        assert_eq!(NewTemplate::parse("bogus"), None);
    }

    /// 造出文件之后必须告诉人下一步跑什么，否则新手只知道「有个文件了」。
    ///
    /// 印出来的路径必须是**工作区相对**形式，与 `status` 列表逐字相同：
    /// 同一个文件在工具的两个地方有两种写法，用户就没法判断自己看到的是不是
    /// 同一个东西（macOS 上还会被印成 `/private/...`，连自己敲过的目录名都对不上）。
    #[test]
    fn new_article_points_at_render() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("draft-new-next")?;

        let output = new_article(&root, "下一步")?;

        assert!(
            output.contains("next: moonpub render Articles/drafts/下一步.md"),
            "{output}"
        );
        assert!(output.contains("step: "), "{output}");
        assert!(
            !output.contains(&root.display().to_string()),
            "工作区前缀不该出现在引导里：{output}"
        );

        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn write_article_file_rejects_existing_draft() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("draft-existing")?;
        let path = write_article_file(&root, "same title", "first")?;

        let err = write_article_file(&root, "same title", "second").unwrap_err();

        assert_eq!(path, root.join("Articles/drafts/same-title.md"));
        let AppError::Io { source, .. } = err else {
            panic!("expected Io error for existing draft");
        };
        assert_eq!(source.kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read_to_string(&path)?, "first");

        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn write_or_update_article_file_updates_existing_draft()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("draft-update-existing")?;

        let created = write_or_update_article_file(&root, "same title", "first")?;
        let updated = write_or_update_article_file(&root, "same title", "second")?;

        assert_eq!(created.path, root.join("Articles/drafts/same-title.md"));
        assert_eq!(created.action, DraftWriteAction::Created);
        assert_eq!(updated.path, created.path);
        assert_eq!(updated.action, DraftWriteAction::Updated);
        assert_eq!(fs::read_to_string(&updated.path)?, "second");

        fs::remove_dir_all(root)?;
        Ok(())
    }

    /// 标题里的 `/` 必须是文件名的一部分，不是路径分隔符。
    ///
    /// 两个旧行为都在这里钉死：`a/b` 原本写到不存在的 `drafts/a/b.md` 直接失败，
    /// `../x` 原本写到 `Articles/x.md` 却打印 `created`。两条都是用真实二进制
    /// 复现出来的，不是读码推断。
    #[test]
    fn title_separators_stay_inside_the_filename() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("draft-separators")?;

        let slash = write_article_file(&root, "a/b", "slash")?;
        let escaped = write_article_file(&root, "../x", "escaped")?;

        let drafts = root.join("Articles/drafts");
        assert_eq!(slash, drafts.join("a／b.md"));
        assert_eq!(escaped, drafts.join("..／x.md"));
        // 两条都必须落在 drafts 里面，没有一个能绕出去。
        assert!(slash.starts_with(&drafts) && escaped.starts_with(&drafts));
        assert!(!root.join("Articles/x.md").exists());
        assert!(!root.join("Articles/drafts/a").exists());

        fs::remove_dir_all(root)?;
        Ok(())
    }

    /// Windows 保留字符与控制字符都不能原样进文件名。
    ///
    /// `:` `?` `*` `"` `<` `>` `|` `\` 在 Windows 上会让 `fs::write` 直接失败，
    /// 控制字符则会在 shell 里断行。换成全角而不是删掉，是为了 `3/4` 仍读得出
    /// `3／4`；控制字符没有可读性可言，直接丢。
    #[test]
    fn reserved_and_control_characters_never_reach_the_filename()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("draft-reserved")?;

        let reserved = write_article_file(&root, r#"Q&A: "x" <y> |z| ?*"#, "reserved")?;
        let control = write_article_file(&root, "a\u{0}b\u{7f}c", "control")?;
        let only_control = write_article_file(&root, "\u{7f}", "only-control")?;

        let name = reserved.file_name().and_then(|n| n.to_str()).unwrap_or("");
        assert_eq!(name, "Q&A：-＂x＂-＜y＞-｜z｜-？＊.md");
        for bad in ['/', '\\', ':', '*', '?', '"', '<', '>', '|'] {
            assert!(!name.contains(bad), "{bad:?} leaked into {name}");
        }
        assert_eq!(control.file_name().and_then(|n| n.to_str()), Some("abc.md"));
        // 清洗完为空时不能拼出隐藏文件 `.md`。
        assert_eq!(
            only_control.file_name().and_then(|n| n.to_str()),
            Some("untitled.md")
        );

        fs::remove_dir_all(root)?;
        Ok(())
    }

    /// 清洗不能伤到已有的命名契约：大小写、中文、空白转连字符。
    ///
    /// release smoke 靠的是「`new <title>` 保留标题大小写」，改成 slugify 就会
    /// 让 Windows / Linux / macOS 三边对不上同一篇文章。
    #[test]
    fn sanitising_keeps_case_chinese_and_hyphenation() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("draft-sanitize-keeps")?;

        let path = write_article_file(&root, "Run Notes 01 早上散步", "keep")?;

        assert_eq!(path, root.join("Articles/drafts/Run-Notes-01-早上散步.md"));

        fs::remove_dir_all(root)?;
        Ok(())
    }
}
