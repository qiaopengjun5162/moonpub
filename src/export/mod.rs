//! Zola blog export.
//!
//! `export_article` is the stable public entry point (used by `ship` and `app`);
//! the Zola-specific implementation lives in [`zola`], reached through the
//! `ExportTarget` trait. Splitting the module keeps room for future export
//! targets (Hugo, local folder) without growing one file.

pub(crate) mod zola;

pub use zola::export_article;
