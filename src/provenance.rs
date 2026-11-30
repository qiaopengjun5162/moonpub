//! 渲染产物的溯源记录：盘上的 `.html` 到底出自哪份 Markdown、哪个版本的 moonpub。
//!
//! 这件事以前是靠**推断**的：`render::ensure_render_is_fresh` 检查产物里有没有
//! `white-space:pre*`（只认旧二进制那一个 bug 的签名），再比 Markdown 与 HTML 的
//! mtime（`git checkout` / `cp` 都会让它说谎）。推断的两头都不牢：新 bug 不长那个
//! 签名就查不出来，mtime 一对调就放过。2026-11-30 第 18 篇线上那次「旧产物被推上去」
//! 就是这么漏的。
//!
//! 这里换成**记录事实**：`render` 时把三个指纹写进 `<slug>.render.json`。
//! 之后任何时刻只要再算一遍当前文件的指纹，就能在 O(1) 内回答「产物还是不是
//! 这份源 + 这个版本的产物」，不需要重渲，也不需要猜。三个指纹互相独立：
//!
//! - `source_blake3`：Markdown 内容。对不上 = 改了正文没重渲，推上去就是旧内容。
//! - `artifact_blake3`：HTML 内容。对不上 = 产物被手改过（可能是好事，也可能不是）。
//! - `renderer_version`：写它的 moonpub 版本。对不上 = 旧二进制的产物，那次修好的
//!   渲染改动不一定在这份 HTML 里。
//!
//! 记录缺失（0.4.33 及更早的产物）不报错，交给调用方回落到旧的 mtime 推断——
//! 兼容比整齐重要。

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::AppError;

/// 当前二进制的版本，作为 `renderer_version` 写进记录。
pub const RENDERER_VERSION: &str = env!("CARGO_PKG_VERSION");

/// 记录文件的扩展名：`19-xxx.md` → `19-xxx.render.json`。
pub const RECORD_EXTENSION: &str = "render.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Provenance {
    /// 渲染时 HTML 文件内容的 blake3。
    pub artifact_blake3: String,
    /// 渲染它的 moonpub 版本。
    pub renderer_version: String,
    /// 渲染时 Markdown 文件内容的 blake3。
    pub source_blake3: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mismatch {
    pub recorded: String,
    pub current: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Drift {
    pub source: Option<Mismatch>,
    pub artifact: Option<Mismatch>,
    pub renderer: Option<Mismatch>,
}

impl Drift {
    pub fn is_clean(&self) -> bool {
        self.source.is_none() && self.artifact.is_none() && self.renderer.is_none()
    }

    /// 是不是「推上去就是旧内容」那一类。只有它值得硬拦。
    pub fn source_changed(&self) -> bool {
        self.source.is_some()
    }

    /// 给人看的说明，一条一行。顺序固定：源 → 产物 → 渲染器。
    pub fn warnings(&self) -> Vec<String> {
        let mut out = Vec::new();
        if let Some(m) = &self.artifact {
            out.push(format!(
                "the HTML no longer matches the one this render produced ({} → {}); it was edited by hand after rendering",
                short_hash(&m.recorded),
                short_hash(&m.current)
            ));
        }
        if let Some(m) = &self.renderer {
            out.push(format!(
                "the HTML was rendered by moonpub {}, not {}; fixes made since then are not in it",
                m.recorded, m.current
            ));
        }
        out
    }
}

pub fn record_path(markdown: &Path) -> PathBuf {
    markdown.with_extension(RECORD_EXTENSION)
}

/// 把「这份 Markdown + 这份 HTML + 这个版本」写成记录。
///
/// 哈希取自**磁盘上的字节**（写完之后再读），这样记录里存的永远是真实产物，
/// 而不是内存里那份可能和落盘结果不一致的字符串。
pub fn write(markdown: &Path, html: &Path, renderer_version: &str) -> Result<Provenance, AppError> {
    let provenance = Provenance {
        artifact_blake3: hash_file(html)?,
        renderer_version: renderer_version.to_owned(),
        source_blake3: hash_file(markdown)?,
    };
    let path = record_path(markdown);
    let mut json =
        serde_json::to_string_pretty(&provenance).map_err(|e| AppError::ProvenanceRecord {
            path: path.clone(),
            detail: e.to_string(),
        })?;
    json.push('\n');
    fs::write(&path, json).map_err(|source| AppError::Io { path, source })?;
    Ok(provenance)
}

/// 读记录。没有记录返回 `Ok(None)`——那是 0.4.33 及更早产物的正常状态。
pub fn load(markdown: &Path) -> Result<Option<Provenance>, AppError> {
    let path = record_path(markdown);
    let raw = match fs::read_to_string(&path) {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(source) => return Err(AppError::Io { path, source }),
    };
    let parsed = serde_json::from_str(&raw).map_err(|e| AppError::ProvenanceRecord {
        path: path.clone(),
        detail: e.to_string(),
    })?;
    Ok(Some(parsed))
}

/// 当前状态与记录之间的差异。`Ok(None)` 表示没有记录，调用方自行决定回退策略。
pub fn drift(
    markdown: &Path,
    html: &Path,
    renderer_version: &str,
) -> Result<Option<Drift>, AppError> {
    let Some(record) = load(markdown)? else {
        return Ok(None);
    };
    let mut drift = Drift::default();

    let source = hash_file(markdown)?;
    if record.source_blake3 != source {
        drift.source = Some(Mismatch {
            recorded: record.source_blake3,
            current: source,
        });
    }

    let artifact = hash_file(html)?;
    if record.artifact_blake3 != artifact {
        drift.artifact = Some(Mismatch {
            recorded: record.artifact_blake3,
            current: artifact,
        });
    }

    if record.renderer_version != renderer_version {
        drift.renderer = Some(Mismatch {
            recorded: record.renderer_version,
            current: renderer_version.to_owned(),
        });
    }

    Ok(Some(drift))
}

fn hash_file(path: &Path) -> Result<String, AppError> {
    let bytes = fs::read(path).map_err(|source| AppError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    Ok(blake3::hash(&bytes).to_hex().to_string())
}

/// 报错里的哈希只留前 12 位：够区分，又不至于把一行撑爆。
pub(crate) fn short_hash(hash: &str) -> String {
    hash.chars().take(12).collect()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{Drift, Mismatch, RECORD_EXTENSION, drift, load, record_path, short_hash, write};

    fn temp_root(name: &str) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!(
            "moonpub-provenance-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or_default()
        ));
        std::fs::create_dir_all(&root).expect("create temp root");
        root
    }

    fn setup(name: &str, md: &str, html: &str) -> (std::path::PathBuf, std::path::PathBuf) {
        let root = temp_root(name);
        let md_path = root.join("a.md");
        let html_path = root.join("a.html");
        std::fs::write(&md_path, md).expect("write md");
        std::fs::write(&html_path, html).expect("write html");
        (md_path, html_path)
    }

    #[test]
    fn record_path_sits_next_to_the_article() {
        assert_eq!(
            record_path(Path::new("/tmp/19-产品说明.md")),
            Path::new("/tmp/19-产品说明.render.json")
        );
        assert!(
            record_path(Path::new("a.md"))
                .to_string_lossy()
                .ends_with(RECORD_EXTENSION)
        );
    }

    #[test]
    fn a_fresh_render_records_three_fingerprints() {
        let (md, html) = setup("fresh", "# 标题\n", "<section>正文</section>");
        let record = write(&md, &html, "0.4.34").expect("write record");

        assert_eq!(record.renderer_version, "0.4.34");
        assert_eq!(record.source_blake3.len(), 64, "blake3 hex 是 64 位");
        assert_ne!(
            record.source_blake3, record.artifact_blake3,
            "源与产物是两份不同内容，指纹不该相同"
        );

        let reloaded = load(&md).expect("load").expect("record exists");
        assert_eq!(reloaded, record);
    }

    #[test]
    fn an_unchanged_bundle_shows_no_drift() {
        let (md, html) = setup("clean", "# 标题\n", "<section>正文</section>");
        write(&md, &html, "0.4.34").expect("write record");

        let drift = drift(&md, &html, "0.4.34").expect("drift").expect("record");
        assert!(drift.is_clean(), "刚渲完不该有漂移: {drift:?}");
    }

    #[test]
    fn editing_the_markdown_after_rendering_is_source_drift() {
        // 最常见也最危险的一类：改了正文没重渲，推上去就是旧内容。
        let (md, html) = setup("source", "旧正文\n", "<section>旧正文</section>");
        write(&md, &html, "0.4.34").expect("write record");
        std::fs::write(&md, "新正文\n").expect("edit md");

        let drift = drift(&md, &html, "0.4.34").expect("drift").expect("record");
        assert!(drift.source_changed(), "改源必须报出来: {drift:?}");
        assert!(drift.artifact.is_none(), "源变了不代表产物被改过");
        assert!(drift.renderer.is_none(), "版本没变");
    }

    #[test]
    fn editing_the_html_after_rendering_is_artifact_drift() {
        let (md, html) = setup("artifact", "# 标题\n", "<section>正文</section>");
        write(&md, &html, "0.4.34").expect("write record");
        std::fs::write(&html, "<section>手改过的正文</section>").expect("edit html");

        let drift = drift(&md, &html, "0.4.34").expect("drift").expect("record");
        assert!(!drift.source_changed(), "源没动，不该报源漂移");
        assert!(drift.artifact.is_some(), "产物被改必须报出来");
        assert!(
            drift
                .warnings()
                .iter()
                .any(|w| w.contains("edited by hand")),
            "说明要说清是手改: {:?}",
            drift.warnings()
        );
    }

    #[test]
    fn a_record_from_another_version_is_renderer_drift() {
        // 2026-11-30 第 18 篇：渲染器修好了，盘上还是 0.4.29 的产物。
        let (md, html) = setup("renderer", "# 标题\n", "<section>正文</section>");
        write(&md, &html, "0.4.29").expect("write record");

        let drift = drift(&md, &html, "0.4.34").expect("drift").expect("record");
        assert!(drift.renderer.is_some(), "版本不符必须报出来");
        assert!(
            drift.warnings().iter().any(|w| w.contains("0.4.29")),
            "{:?}",
            drift.warnings()
        );
    }

    #[test]
    fn without_a_record_we_say_so_instead_of_guessing() {
        let (md, html) = setup("norecord", "# 标题\n", "<section>正文</section>");

        assert!(load(&md).expect("load").is_none());
        assert!(
            drift(&md, &html, "0.4.34").expect("drift").is_none(),
            "没有记录就不能编一个「干净」出来"
        );
    }

    #[test]
    fn the_record_is_deterministic_and_human_readable() {
        // 同样的输入必须写出同样的字节：记录本身要能被 git / diff 比较，
        // 也不能因为跑两次就「看起来变了」。
        let (md, html) = setup("stable", "# 标题\n", "<section>正文</section>");
        write(&md, &html, "0.4.34").expect("first");
        let first = std::fs::read_to_string(record_path(&md)).expect("read");
        write(&md, &html, "0.4.34").expect("second");
        let second = std::fs::read_to_string(record_path(&md)).expect("read");

        assert_eq!(first, second);
        assert!(
            first.contains("\"renderer_version\": \"0.4.34\""),
            "{first}"
        );
        assert!(first.contains("source_blake3"), "{first}");
        assert!(first.ends_with('\n'), "文件以换行结尾");
    }

    #[test]
    fn a_corrupt_record_is_an_error_not_a_silent_render() {
        let (md, html) = setup("corrupt", "# 标题\n", "<section>正文</section>");
        std::fs::write(record_path(&md), "{ not json").expect("write bad record");

        let err = drift(&md, &html, "0.4.34").expect_err("坏记录必须报错");
        assert!(err.to_string().contains("render.json"), "实际: {err}");
    }

    #[test]
    fn a_non_notfound_read_error_is_not_disguised_as_a_missing_record() {
        // `load` 只把 NotFound 当「老产物没有记录」。权限错、路径是目录这类
        // 真实 IO 错误必须如实报出来——不然 `push` 会假装一切正常继续走。
        let (md, _html) = setup("ioerr", "# 标题\n", "<section>正文</section>");
        // 把记录路径占成一个目录：读它必定报 IsADirectory（非 NotFound）。
        let record = record_path(&md);
        std::fs::create_dir_all(&record).expect("create dir at record path");

        let err = load(&md).expect_err("非 NotFound 的读错误必须报错，不能返回 Ok(None)");
        assert!(
            err.to_string().contains("render.json"),
            "报错要指到记录文件: {err}"
        );
    }

    #[test]
    fn short_hash_keeps_the_first_twelve_chars() {
        // 报错里的哈希缩写。写死长度与内容，防止被换成空串或占位串后
        // 警告里全变成同一个值，读者再也分不清是哪两个产物对不上。
        let full = "0123456789abcdef0123456789abcdef";
        assert_eq!(short_hash(full), "0123456789ab");
        assert_eq!(short_hash("short"), "short");
        assert_ne!(
            short_hash(&"a".repeat(64)),
            short_hash(&"b".repeat(64)),
            "不同哈希的缩写必须还能区分"
        );
    }

    #[test]
    fn artifact_warning_shows_both_short_hashes() {
        // `Drift::warnings` 要同时给出记录值与当前值的缩写，读者才知道
        // 是「从哪个哈希漂到了哪个哈希」，而不是只看到一句空泛的提示。
        let drift = Drift {
            source: None,
            artifact: Some(Mismatch {
                recorded: "a".repeat(64),
                current: "b".repeat(64),
            }),
            renderer: None,
        };
        let warnings = drift.warnings();
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("aaaaaaaaaaaa"), "{warnings:?}");
        assert!(warnings[0].contains("bbbbbbbbbbbb"), "{warnings:?}");
    }

    #[test]
    fn is_clean_is_false_when_any_single_field_drifts() {
        // 三个字段逐个单独置脏。`is_clean` 写成恒真、或把任一个 `&&` 改成 `||`，
        // 只要有一处漂移没被发现，`push` 就会把旧产物当成干净的继续推。
        let mismatch = || Mismatch {
            recorded: "a".repeat(64),
            current: "b".repeat(64),
        };
        assert!(Drift::default().is_clean());

        for dirty in [
            Drift {
                source: Some(mismatch()),
                ..Drift::default()
            },
            Drift {
                artifact: Some(mismatch()),
                ..Drift::default()
            },
            Drift {
                renderer: Some(mismatch()),
                ..Drift::default()
            },
        ] {
            assert!(!dirty.is_clean(), "任一字段漂移都不能算干净: {dirty:?}");
        }
    }

    #[test]
    fn warnings_are_ordered_source_free() {
        // `warnings()` 只讲产物与渲染器；源漂移是硬失败，由调用方单独处理，
        // 不能混进「可忽略的提示」里被顺手略过。
        let drift = Drift {
            source: Some(Mismatch {
                recorded: "a".repeat(64),
                current: "b".repeat(64),
            }),
            artifact: Some(Mismatch {
                recorded: "c".repeat(64),
                current: "d".repeat(64),
            }),
            renderer: None,
        };
        let warnings = drift.warnings();
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(
            !warnings[0].to_lowercase().contains("markdown"),
            "{warnings:?}"
        );
    }
}
