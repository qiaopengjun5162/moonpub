//! `moonpub wiki` — keep a committed, regenerable wiki tree under `docs/wiki/`.
//!
//! The Qoder IDE writes its repository wiki to `.qoder/repowiki/`, which is
//! gitignored on purpose (`/.qoder/*`): the export carries a managed index, a
//! private session blob and a `last_commit_id` that goes stale the moment code
//! moves. `wiki import` copies the readable half of that export — the Markdown
//! under `zh/content/` — into the repository so it can be reviewed, diffed and
//! updated like any other document.
//!
//! Two rules make the copy safe to regenerate:
//!
//! * everything this command writes sits between `<!-- wiki:begin -->` and
//!   `<!-- wiki:end -->` (frontmatter included); text after the end marker is
//!   human-written and survives every re-import;
//! * each page records the content hash of every file it cites, so a later
//!   staleness check can tell which pages went stale without reading prose.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::error::AppError;

const BEGIN_MARKER: &str = "<!-- wiki:begin -->";
const END_MARKER: &str = "<!-- wiki:end -->";
const DEFAULT_FROM: &str = ".qoder/repowiki";
const DEFAULT_OUT: &str = "docs/wiki";
/// Where the readable pages live inside an export. Written into every page as
/// `imported_from`, so it must stay export-relative: an absolute `--from` would
/// otherwise commit this machine's home directory into the repository.
const EXPORT_CONTENT: &str = "zh/content";
const MANIFEST_NAME: &str = "_manifest.json";
const SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WikiCommand {
    Import {
        from: PathBuf,
        out: PathBuf,
        dry_run: bool,
    },
}

pub(crate) fn parse_wiki_command(args: &[String]) -> Result<WikiCommand, AppError> {
    let Some(sub) = args.first() else {
        return Err(AppError::MissingValue("wiki <import>"));
    };
    match sub.as_str() {
        "import" => {
            let mut from = PathBuf::from(DEFAULT_FROM);
            let mut out = PathBuf::from(DEFAULT_OUT);
            let mut dry_run = false;
            let mut rest = args[1..].iter();
            while let Some(arg) = rest.next() {
                match arg.as_str() {
                    "--from" => {
                        from = PathBuf::from(next_value(&mut rest, "--from")?);
                    }
                    "--out" => {
                        out = PathBuf::from(next_value(&mut rest, "--out")?);
                    }
                    "--dry-run" => dry_run = true,
                    v if v.starts_with('-') => return Err(AppError::UnknownOption(v.to_owned())),
                    v => return Err(AppError::UnknownCommand(v.to_owned())),
                }
            }
            Ok(WikiCommand::Import { from, out, dry_run })
        }
        other => Err(AppError::UnknownCommand(format!("wiki {other}"))),
    }
}

fn next_value<'a>(
    args: &mut impl Iterator<Item = &'a String>,
    flag: &'static str,
) -> Result<String, AppError> {
    args.next().cloned().ok_or(AppError::MissingValue(flag))
}

/// Runs the command against an explicit repository root.
///
/// The root is a parameter instead of `std::env::current_dir()` so the entry
/// point itself can be tested: a test that chdirs would mutate process-global
/// state, and `cargo test` runs unit tests on parallel threads.
pub fn run_wiki(command: &WikiCommand, repo_root: &Path) -> Result<String, AppError> {
    let WikiCommand::Import { from, out, dry_run } = command;
    let report = import(from, out, repo_root, *dry_run)?;
    Ok(report.text())
}

/// One imported page: where it came from and what it depends on.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Page {
    /// Path relative to the export's `zh/content` root.
    rel: PathBuf,
    sources: Vec<String>,
    hashes: BTreeMap<String, String>,
    missing: Vec<String>,
    docs_overlap: Vec<String>,
}

#[derive(Debug, Default)]
struct ImportReport {
    pages: Vec<Page>,
    out: PathBuf,
    content_root: PathBuf,
    dry_run: bool,
}

#[derive(Serialize)]
struct Manifest {
    schema_version: u32,
    generated_by: &'static str,
    hash: &'static str,
    pages: Vec<ManifestPage>,
}

#[derive(Serialize)]
struct ManifestPage {
    path: String,
    imported_from: String,
    sources: Vec<String>,
    source_hashes: BTreeMap<String, String>,
    missing_sources: Vec<String>,
    docs_overlap: Vec<String>,
}

fn import(
    from: &Path,
    out: &Path,
    repo_root: &Path,
    dry_run: bool,
) -> Result<ImportReport, AppError> {
    let content_root = from.join(EXPORT_CONTENT);
    // Links are written relative to the repository root, so the page directory
    // has to be repo-relative too. An absolute `--out` inside the repo would
    // otherwise produce a link that climbs out of the filesystem root.
    let out_rel = out.strip_prefix(repo_root).unwrap_or(out).to_path_buf();
    let mut rels = Vec::new();
    collect_markdown(&content_root, &content_root, &mut rels)?;
    rels.sort();

    let mut report = ImportReport {
        out: out_rel.clone(),
        content_root: content_root.clone(),
        dry_run,
        ..ImportReport::default()
    };

    for rel in rels {
        let raw = fs::read_to_string(content_root.join(&rel)).map_err(|source| AppError::Io {
            path: content_root.join(&rel),
            source,
        })?;
        let sources = extract_sources(&raw);
        let mut hashes = BTreeMap::new();
        let mut missing = Vec::new();
        let mut docs_overlap = Vec::new();
        for source in &sources {
            let path = repo_root.join(source);
            match fs::read(&path) {
                Ok(bytes) => {
                    hashes.insert(source.clone(), blake3::hash(&bytes).to_hex().to_string());
                }
                Err(_) => missing.push(source.clone()),
            }
            if source.starts_with("docs/") && source.ends_with(".md") {
                docs_overlap.push(source.clone());
            }
        }
        let page = Page {
            rel: rel.clone(),
            sources,
            hashes,
            missing,
            docs_overlap,
        };
        let target_rel = out_rel.join(&rel);
        let page_dir = target_rel.parent().unwrap_or(&out_rel).to_path_buf();
        let target = repo_root.join(&target_rel);
        let previous = fs::read_to_string(&target).ok();
        let rendered = render_page(&raw, &page, &page_dir, previous.as_deref());
        if !dry_run {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(|source| AppError::Io {
                    path: parent.to_path_buf(),
                    source,
                })?;
            }
            fs::write(&target, rendered).map_err(|source| AppError::Io {
                path: target.clone(),
                source,
            })?;
        }
        report.pages.push(page);
    }

    if !dry_run {
        let manifest = manifest_for(&report);
        let body = serde_json::to_string_pretty(&manifest).map_err(|err| AppError::Io {
            path: repo_root.join(&out_rel).join(MANIFEST_NAME),
            source: io::Error::other(err.to_string()),
        })?;
        fs::create_dir_all(repo_root.join(&out_rel)).map_err(|source| AppError::Io {
            path: repo_root.join(&out_rel),
            source,
        })?;
        let manifest_path = repo_root.join(&out_rel).join(MANIFEST_NAME);
        fs::write(&manifest_path, format!("{body}\n")).map_err(|source| AppError::Io {
            path: manifest_path,
            source,
        })?;
    }

    Ok(report)
}

fn collect_markdown(root: &Path, dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), AppError> {
    let entries = fs::read_dir(dir).map_err(|source| AppError::Io {
        path: dir.to_path_buf(),
        source,
    })?;
    for entry in entries {
        let entry = entry.map_err(|source| AppError::Io {
            path: dir.to_path_buf(),
            source,
        })?;
        let path = entry.path();
        if path.is_dir() {
            collect_markdown(root, &path, out)?;
        } else if path.extension().is_some_and(|ext| ext == "md") {
            let rel = path.strip_prefix(root).unwrap_or(&path).to_path_buf();
            out.push(rel);
        }
    }
    Ok(())
}

/// Repo-relative paths cited as `[label](file://path)` in the export.
///
/// Anchors are dropped: `src/x.rs#L10` and `src/x.rs` depend on the same bytes.
fn extract_sources(body: &str) -> Vec<String> {
    let mut found = BTreeSet::new();
    let mut rest = body;
    while let Some(at) = rest.find("](file://") {
        let after = &rest[at + "](file://".len()..];
        let end = after.find(')').unwrap_or(after.len());
        let raw = &after[..end];
        let path = raw.split('#').next().unwrap_or(raw).trim();
        if !path.is_empty() {
            found.insert(path.to_owned());
        }
        rest = &after[end..];
    }
    found.into_iter().collect()
}

/// Rewrites `](file://path)` into a repo-relative link that works off the IDE.
fn rewrite_links(body: &str, page_dir: &Path) -> String {
    let mut out = String::with_capacity(body.len());
    let mut rest = body;
    while let Some(at) = rest.find("](file://") {
        out.push_str(&rest[..at + 2]);
        let after = &rest[at + "](file://".len()..];
        let end = after.find(')').unwrap_or(after.len());
        let raw = &after[..end];
        let (path, anchor) = match raw.split_once('#') {
            Some((path, anchor)) => (path, Some(anchor)),
            None => (raw, None),
        };
        out.push_str(&relative_link(page_dir, Path::new(path)));
        if let Some(anchor) = anchor {
            out.push('#');
            out.push_str(anchor);
        }
        out.push(')');
        rest = &after[(end + 1).min(after.len())..];
    }
    out.push_str(rest);
    out
}

/// Where a page came from, relative to the export root — never absolute, so the
/// committed page does not carry the machine that ran the import.
fn export_rel(rel: &Path) -> String {
    format!("{EXPORT_CONTENT}/{}", slash_path(rel))
}

/// `/`-joined path, so a page generated on Windows still reads like one
/// generated on macOS — the output is committed, and a separator flip would
/// show up as a whole-file diff.
fn slash_path(path: &Path) -> String {
    path.components()
        .map(|component| component.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

/// Plain YAML scalars break on a handful of characters. Quote only when one is
/// actually present, so the generated frontmatter stays parseable whatever path
/// a future export happens to cite.
fn yaml_scalar(value: &str) -> String {
    const INDICATORS: &[char] = &[
        '-', '?', ':', ',', '[', ']', '{', '}', '#', '&', '*', '!', '|', '>', '\'', '"', '%', '@',
        '`',
    ];
    let needs_quotes = value.is_empty()
        || value.starts_with(INDICATORS)
        || value.ends_with(':')
        || value.contains(": ")
        || value.contains(" #")
        || value.trim() != value;
    if needs_quotes {
        format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
    } else {
        value.to_owned()
    }
}

/// Relative link from `from_dir` (repo-relative) to `to` (repo-relative).
fn relative_link(from_dir: &Path, to: &Path) -> String {
    let from: Vec<_> = from_dir.components().collect();
    let target: Vec<_> = to.components().collect();
    let common = from
        .iter()
        .zip(target.iter())
        .take_while(|(a, b)| a == b)
        .count();
    let mut parts: Vec<String> = Vec::new();
    for _ in common..from.len() {
        parts.push("..".to_owned());
    }
    for component in &target[common..] {
        parts.push(component.as_os_str().to_string_lossy().into_owned());
    }
    if parts.is_empty() {
        ".".to_owned()
    } else {
        parts.join("/")
    }
}

fn render_page(raw: &str, page: &Page, page_dir: &Path, previous: Option<&str>) -> String {
    let body = rewrite_links(raw, page_dir);
    let mut out = String::new();
    out.push_str("---\n");
    out.push_str("kind: imported\n");
    out.push_str(&format!(
        "imported_from: {}\n",
        yaml_scalar(&export_rel(&page.rel))
    ));
    out.push_str("generated_by: moonpub wiki import\n");
    out.push_str("hash: blake3\n");
    out.push_str("sources:\n");
    for source in &page.sources {
        out.push_str(&format!("  - {}\n", yaml_scalar(source)));
    }
    out.push_str("source_hashes:\n");
    for (source, hash) in &page.hashes {
        out.push_str(&format!("  {}: {hash}\n", yaml_scalar(source)));
    }
    if !page.missing.is_empty() {
        out.push_str("missing_sources:\n");
        for source in &page.missing {
            out.push_str(&format!("  - {}\n", yaml_scalar(source)));
        }
    }
    if !page.docs_overlap.is_empty() {
        out.push_str("docs_overlap:\n");
        for source in &page.docs_overlap {
            out.push_str(&format!("  - {}\n", yaml_scalar(source)));
        }
    }
    out.push_str("---\n\n");
    out.push_str(
        "<!-- Generated by `moonpub wiki import`; edits between the markers are overwritten. -->\n",
    );
    out.push_str(BEGIN_MARKER);
    out.push('\n');
    out.push_str(body.trim_end());
    out.push('\n');
    out.push_str(END_MARKER);
    out.push('\n');
    // Text after the end marker is human-written; a re-import must not eat it.
    let tail = previous
        .and_then(|text| text.split_once(END_MARKER).map(|(_, tail)| tail))
        .filter(|tail| !tail.trim().is_empty());
    if let Some(tail) = tail {
        out.push_str(tail.trim_start_matches('\n'));
        if !tail.ends_with('\n') {
            out.push('\n');
        }
    }
    out
}

fn manifest_for(report: &ImportReport) -> Manifest {
    Manifest {
        schema_version: SCHEMA_VERSION,
        generated_by: "moonpub wiki import",
        hash: "blake3",
        pages: report
            .pages
            .iter()
            .map(|page| ManifestPage {
                path: slash_path(&report.out.join(&page.rel)),
                imported_from: export_rel(&page.rel),
                sources: page.sources.clone(),
                source_hashes: page.hashes.clone(),
                missing_sources: page.missing.clone(),
                docs_overlap: page.docs_overlap.clone(),
            })
            .collect(),
    }
}

impl ImportReport {
    fn text(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!("wiki import · {} pages\n", self.pages.len()));
        out.push_str(&format!("  from: {}\n", self.content_root.display()));
        out.push_str(&format!("  out:  {}\n", self.out.display()));
        if self.dry_run {
            out.push_str("  dry-run: nothing written\n");
        }
        let hashed: usize = self.pages.iter().map(|page| page.hashes.len()).sum();
        let missing: BTreeSet<&String> = self
            .pages
            .iter()
            .flat_map(|page| page.missing.iter())
            .collect();
        out.push_str(&format!(
            "  sources: {hashed} hashed (blake3), {} missing\n",
            missing.len()
        ));
        for source in missing {
            out.push_str(&format!("    missing: {source}\n"));
        }
        let mut overlapping: Vec<&Page> = self
            .pages
            .iter()
            .filter(|page| !page.docs_overlap.is_empty())
            .collect();
        overlapping.sort_by(|a, b| {
            b.docs_overlap
                .len()
                .cmp(&a.docs_overlap.len())
                .then_with(|| a.rel.cmp(&b.rel))
        });
        if overlapping.is_empty() {
            out.push_str("  docs overlap: none\n");
        } else {
            out.push_str("  docs overlap (pages citing docs/*.md, most first):\n");
            for page in overlapping {
                out.push_str(&format!(
                    "    {:>3}  {}\n",
                    page.docs_overlap.len(),
                    page.rel.display()
                ));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn write(path: &Path, body: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, body).unwrap();
    }

    fn fixture() -> (TempDir, PathBuf) {
        let dir = TempDir::new().unwrap();
        let root = dir.path().to_path_buf();
        write(&root.join("src/app.rs"), "fn main() {}\n");
        write(&root.join("docs/COMMANDS.md"), "# commands\n");
        // Two near-misses for the `docs/` + `.md` test: each satisfies exactly
        // one half, so flipping that `&&` to `||` shows up in `docs_overlap`.
        write(&root.join("docs/guide.rs"), "// not markdown\n");
        write(&root.join("notes/readme.md"), "# not under docs\n");
        write(
            &root.join(".qoder/repowiki/zh/content/项目概览.md"),
            "# 项目概览\n\n见 [app.rs](file://src/app.rs) 与 [命令](file://docs/COMMANDS.md#L3)。\n",
        );
        write(
            &root.join(".qoder/repowiki/zh/content/指南/深入.md"),
            "# 深入\n\n见 [gone.rs](file://src/gone.rs) 与 [app.rs](file://src/app.rs#L2-L9)，\
             还有 [guide](file://docs/guide.rs) 与 [readme](file://notes/readme.md)。\n",
        );
        (dir, root)
    }

    #[test]
    fn parse_defaults_to_the_ignored_export_and_docs_wiki() {
        let args = vec!["import".to_owned()];
        assert_eq!(
            parse_wiki_command(&args).unwrap(),
            WikiCommand::Import {
                from: PathBuf::from(DEFAULT_FROM),
                out: PathBuf::from(DEFAULT_OUT),
                dry_run: false,
            }
        );
    }

    #[test]
    fn parse_reads_flags_and_rejects_strays() {
        let args = vec![
            "import".to_owned(),
            "--from".to_owned(),
            "/tmp/export".to_owned(),
            "--out".to_owned(),
            "/tmp/wiki".to_owned(),
            "--dry-run".to_owned(),
        ];
        assert_eq!(
            parse_wiki_command(&args).unwrap(),
            WikiCommand::Import {
                from: PathBuf::from("/tmp/export"),
                out: PathBuf::from("/tmp/wiki"),
                dry_run: true,
            }
        );
        assert!(matches!(
            parse_wiki_command(&["import".to_owned(), "--nope".to_owned()]),
            Err(AppError::UnknownOption(_))
        ));
        assert!(matches!(
            parse_wiki_command(&["import".to_owned(), "extra".to_owned()]),
            Err(AppError::UnknownCommand(_))
        ));
        assert!(matches!(
            parse_wiki_command(&["import".to_owned(), "--from".to_owned()]),
            Err(AppError::MissingValue(_))
        ));
        assert!(matches!(
            parse_wiki_command(&["export".to_owned()]),
            Err(AppError::UnknownCommand(_))
        ));
        assert!(matches!(
            parse_wiki_command(&[]),
            Err(AppError::MissingValue(_))
        ));
    }

    #[test]
    fn sources_drop_anchors_and_deduplicate() {
        let body = "[a](file://src/x.rs#L1) [b](file://src/x.rs) [c](file://docs/y.md)";
        assert_eq!(extract_sources(body), vec!["docs/y.md", "src/x.rs"]);
    }

    #[test]
    fn relative_link_climbs_out_of_the_page_directory() {
        assert_eq!(
            relative_link(Path::new("docs/wiki/指南"), Path::new("src/app.rs")),
            "../../../src/app.rs"
        );
        assert_eq!(
            relative_link(Path::new("docs/wiki"), Path::new("docs/wiki/a.md")),
            "a.md"
        );
    }

    #[test]
    fn import_writes_pages_manifest_and_relative_links() {
        let (_guard, root) = fixture();
        let report = import(
            &root.join(".qoder/repowiki"),
            &root.join("docs/wiki"),
            &root,
            false,
        )
        .unwrap();
        assert_eq!(report.pages.len(), 2);

        let page = fs::read_to_string(root.join("docs/wiki/项目概览.md")).unwrap();
        assert!(page.starts_with("---\nkind: imported\n"));
        assert!(page.contains("  - src/app.rs\n"));
        assert!(page.contains("  - docs/COMMANDS.md\n"));
        assert!(page.contains("docs_overlap:\n  - docs/COMMANDS.md\n"));
        assert!(page.contains("](../../src/app.rs)"));
        // `docs/wiki` and `docs/COMMANDS.md` share the `docs` prefix, so the link
        // climbs one level, not two.
        assert!(page.contains("](../COMMANDS.md#L3)"));
        assert!(page.contains(BEGIN_MARKER) && page.contains(END_MARKER));

        let deep = fs::read_to_string(root.join("docs/wiki/指南/深入.md")).unwrap();
        assert!(deep.contains("missing_sources:\n  - src/gone.rs\n"));
        assert!(deep.contains("](../../../src/app.rs#L2-L9)"));
        // `docs/guide.rs` and `notes/readme.md` each satisfy one half of the
        // `docs/` + `.md` test, so neither may land in `docs_overlap`.
        assert!(!deep.contains("docs_overlap:"));

        let manifest = fs::read_to_string(root.join("docs/wiki").join(MANIFEST_NAME)).unwrap();
        assert!(manifest.contains("\"schema_version\": 1"));
        assert!(manifest.contains("\"hash\": \"blake3\""));
        assert!(manifest.contains("src/gone.rs"));
        // The manifest path is repo-relative; dropping the output root from the
        // report would silently rewrite every entry to a bare file name.
        assert!(manifest.contains("\"path\": \"docs/wiki/项目概览.md\""));
    }

    #[test]
    fn reimport_keeps_human_text_after_the_end_marker() {
        let (_guard, root) = fixture();
        let out = root.join("docs/wiki");
        import(&root.join(".qoder/repowiki"), &out, &root, false).unwrap();
        let target = out.join("项目概览.md");
        let first = fs::read_to_string(&target).unwrap();
        fs::write(&target, format!("{first}\n人工补充：这段不该被覆盖。\n")).unwrap();

        import(&root.join(".qoder/repowiki"), &out, &root, false).unwrap();
        let second = fs::read_to_string(&target).unwrap();
        assert!(second.contains("人工补充：这段不该被覆盖。"));
        assert_eq!(second.matches(BEGIN_MARKER).count(), 1);
        // The tail already ends in a newline; adding a second one would leave a
        // blank line behind on every re-import.
        assert!(second.ends_with("人工补充：这段不该被覆盖。\n"));
        assert!(!second.ends_with("\n\n"));
    }

    #[test]
    fn dry_run_writes_nothing() {
        let (_guard, root) = fixture();
        let out = root.join("docs/wiki");
        let report = import(&root.join(".qoder/repowiki"), &out, &root, true).unwrap();
        assert_eq!(report.pages.len(), 2);
        assert!(!out.exists());
    }

    #[test]
    fn hash_tracks_content_not_path_or_order() {
        let (_guard, root) = fixture();
        let before = import(
            &root.join(".qoder/repowiki"),
            &root.join("docs/wiki"),
            &root,
            true,
        )
        .unwrap();
        write(&root.join("src/app.rs"), "fn main() { println!(); }\n");
        let after = import(
            &root.join(".qoder/repowiki"),
            &root.join("docs/wiki"),
            &root,
            true,
        )
        .unwrap();
        let hash = |report: &ImportReport| {
            report.pages[0]
                .hashes
                .get("src/app.rs")
                .cloned()
                .unwrap_or_default()
        };
        assert_ne!(hash(&before), hash(&after));
    }

    #[test]
    fn report_counts_missing_sources_and_overlap() {
        let (_guard, root) = fixture();
        let report = import(
            &root.join(".qoder/repowiki"),
            &root.join("docs/wiki"),
            &root,
            true,
        )
        .unwrap();
        let text = report.text();
        assert!(text.contains("2 pages"));
        assert!(text.contains("missing: src/gone.rs"));
        // Only 项目概览 cites a `docs/*.md`; 深入 cites two near-misses that
        // must not be listed.
        assert!(text.contains("      1  项目概览.md\n"));
        assert!(!text.contains("深入"));
    }

    #[test]
    fn committed_pages_never_carry_the_importing_machine() {
        let (_guard, root) = fixture();
        import(
            &root.join(".qoder/repowiki"),
            &root.join("docs/wiki"),
            &root,
            false,
        )
        .unwrap();
        let page = fs::read_to_string(root.join("docs/wiki/项目概览.md")).unwrap();
        assert!(page.contains("imported_from: zh/content/项目概览.md\n"));
        assert!(!page.contains(root.to_string_lossy().as_ref()));
        let deep = fs::read_to_string(root.join("docs/wiki/指南/深入.md")).unwrap();
        assert!(deep.contains("imported_from: zh/content/指南/深入.md\n"));
    }

    #[test]
    fn yaml_scalars_are_quoted_only_when_a_character_forces_it() {
        assert_eq!(yaml_scalar("src/app.rs"), "src/app.rs");
        assert_eq!(yaml_scalar("docs/指南/深入.md"), "docs/指南/深入.md");
        assert_eq!(yaml_scalar("- leading.md"), "\"- leading.md\"");
        assert_eq!(yaml_scalar("a: b.md"), "\"a: b.md\"");
        assert_eq!(yaml_scalar("a #b.md"), "\"a #b.md\"");
        assert_eq!(yaml_scalar("trailing:"), "\"trailing:\"");
        assert_eq!(yaml_scalar(""), "\"\"");
        // A quote in the middle of a plain scalar is legal YAML; only a leading
        // one is an indicator, and that one has to be escaped.
        assert_eq!(yaml_scalar("say \"hi\".md"), "say \"hi\".md");
        assert_eq!(yaml_scalar("\"leading.md"), "\"\\\"leading.md\"");
    }

    #[test]
    fn slash_path_joins_with_forward_slashes() {
        let nested = Path::new("a").join("b").join("c.md");
        assert_eq!(slash_path(&nested), "a/b/c.md");
    }

    #[test]
    fn rewrite_links_consumes_each_link_exactly_once() {
        // Exact output, not `contains`: an advance that stops one byte short
        // leaves a stray `)` (or a stray path tail) in the text, and a
        // `contains` assertion on the rewritten target would still pass.
        assert_eq!(
            rewrite_links(
                "见 [a](file://src/app.rs) 与 [b](file://docs/COMMANDS.md#L3)。\n",
                Path::new("docs/wiki"),
            ),
            "见 [a](../../src/app.rs) 与 [b](../COMMANDS.md#L3)。\n"
        );
        assert_eq!(
            rewrite_links("[a](file://src/app.rs)", Path::new("docs/wiki")),
            "[a](../../src/app.rs)"
        );
    }

    #[test]
    fn run_wiki_reports_the_import_under_the_given_root() {
        let (_guard, root) = fixture();
        let command = WikiCommand::Import {
            from: root.join(".qoder/repowiki"),
            out: root.join("docs/wiki"),
            dry_run: true,
        };
        let text = run_wiki(&command, &root).unwrap();
        assert!(text.contains("wiki import · 2 pages\n"));
        assert!(text.contains("  out:  docs/wiki\n"));
        assert!(text.contains("  dry-run: nothing written\n"));
        assert!(!root.join("docs/wiki").exists());
    }

    #[test]
    fn report_text_names_the_export_the_output_and_the_dry_run() {
        let (_guard, root) = fixture();
        let report = import(
            &root.join(".qoder/repowiki"),
            &root.join("docs/wiki"),
            &root,
            true,
        )
        .unwrap();
        let text = report.text();
        let content_root = root.join(".qoder/repowiki").join(EXPORT_CONTENT);
        assert!(text.contains(&format!("  from: {}\n", content_root.display())));
        assert!(text.contains("  out:  docs/wiki\n"));
        assert!(text.contains("  dry-run: nothing written\n"));
        assert!(text.contains("  sources: 5 hashed (blake3), 1 missing\n"));
    }

    #[test]
    fn report_says_none_when_no_page_cites_docs() {
        let dir = TempDir::new().unwrap();
        let root = dir.path().to_path_buf();
        write(&root.join("src/app.rs"), "fn main() {}\n");
        write(
            &root.join(".qoder/repowiki/zh/content/only.md"),
            "# only\n\n见 [app.rs](file://src/app.rs)。\n",
        );
        let report = import(
            &root.join(".qoder/repowiki"),
            &root.join("docs/wiki"),
            &root,
            true,
        )
        .unwrap();
        let text = report.text();
        assert!(text.contains("  docs overlap: none\n"));
        assert!(!text.contains("docs overlap (pages citing"));
    }
}
