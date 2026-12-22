//! `publish-all --material <dir>`：从 `package-all` 的 manifest 推导各平台离线包输入。
//!
//! `package-all <article.md> --out <dir>` 已经把 xhs / channels / douyin / kuaishou / bili
//! 五个离线包和 `<dir>/manifest.json`（`package-all/v1`）一次产出；用户再手抄五个
//! `--<platform>-package <dir>` 参数既慢又容易写错路径。这里只读 manifest 与检查目录
//! 是否存在，把「built 且 overall_passed=true」的平台包填进缺失的 `PublishAllArgs` 字段：
//!
//! - 显式传入的 `--<platform>-package` 永远优先，不覆盖；
//! - `--xhs-longform` / `--douyin-article` 是直接导入文章的车道，不被包目录覆盖；
//! - B 站已有 `--bili-video` 或 `--bili-image` 时保留用户给的那条输入；
//! - 清单 slug 与当前文章不一致直接报错，不会把另一篇的包拿去发布。
//!
//! 边界：本模块只读 `<dir>/manifest.json`、做 `Path::is_dir` 检查；不发布、不打开浏览器、
//! 不读环境变量、不改台账，也不认识任何平台实现。填充完成后仍交给 `publish_plan` 做纯
//! 决策，所以 `--explain` 与普通运行看到的是同一份计划。

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::cli::PublishAllArgs;

/// 与 `package_all::build_manifest` 同源的清单版本。
const SCHEMA_VERSION: &str = "package-all/v1";

/// manifest 里平台 id → `package-all --out` 下的子目录名。
const PACKAGE_DIRS: &[(&str, &str)] = &[
    ("xhs", "xhs"),
    ("channels", "channels-image-post"),
    ("douyin", "douyin"),
    ("kuaishou", "kuaishou"),
    ("bili", "bili"),
];

/// 从 `package-all` 物料目录解析出的五个可用离线包。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MaterialPackages {
    pub(crate) dir: PathBuf,
    pub(crate) slug: String,
    pub(crate) xhs: Option<PathBuf>,
    pub(crate) channels: Option<PathBuf>,
    pub(crate) douyin: Option<PathBuf>,
    pub(crate) kuaishou: Option<PathBuf>,
    pub(crate) bili: Option<PathBuf>,
}

/// 把 `--material` 推导出的包输入填进 `args`；显式参数优先，未带 `--material` 原样返回。
pub(crate) fn apply_material(args: &PublishAllArgs, slug: &str) -> Result<PublishAllArgs, String> {
    let Some(dir) = &args.material else {
        return Ok(args.clone());
    };
    let material = load_material(dir)?;
    if material.slug != slug {
        return Err(format!(
            "发布物料清单 {} 对应文章《{}》，与当前文章《{slug}》不一致；请确认 --material 路径，或分别发布",
            dir.join("manifest.json").display(),
            material.slug
        ));
    }
    let mut resolved = args.clone();
    if resolved.xhs_package.is_none() && !resolved.xhs_longform {
        resolved.xhs_package = material.xhs;
    }
    if resolved.channels_package.is_none() {
        resolved.channels_package = material.channels;
    }
    if resolved.douyin_package.is_none() && !resolved.douyin_article {
        resolved.douyin_package = material.douyin;
    }
    if resolved.kuaishou_package.is_none() {
        resolved.kuaishou_package = material.kuaishou;
    }
    let bili_explicit = resolved.bili_video.is_some() || !resolved.bili_images.is_empty();
    if resolved.bili_package.is_none() && !bili_explicit {
        resolved.bili_package = material.bili;
    }
    Ok(resolved)
}

/// 读取并校验 `<dir>/manifest.json`，对每个平台给出可用的离线包目录。
pub(crate) fn load_material(dir: &Path) -> Result<MaterialPackages, String> {
    let manifest_path = dir.join("manifest.json");
    let raw = fs::read_to_string(&manifest_path).map_err(|err| {
        format!(
            "读不到发布物料清单 {}：{err}；请先运行 moonpub package-all <article.md> --out <dir>",
            manifest_path.display()
        )
    })?;
    let manifest: Value = serde_json::from_str(&raw).map_err(|err| {
        format!(
            "发布物料清单 {} 不是合法 JSON：{err}",
            manifest_path.display()
        )
    })?;
    let schema = manifest.get("schema_version").and_then(Value::as_str);
    if schema != Some(SCHEMA_VERSION) {
        return Err(format!(
            "发布物料清单 {} 的 schema_version 不是 {SCHEMA_VERSION}；请重跑 moonpub package-all <article.md> --out <dir>",
            manifest_path.display()
        ));
    }
    let slug = manifest
        .pointer("/inputs/slug")
        .and_then(Value::as_str)
        .filter(|slug| !slug.is_empty())
        .ok_or_else(|| {
            format!(
                "发布物料清单 {} 缺少 inputs.slug；请重跑 moonpub package-all <article.md> --out <dir>",
                manifest_path.display()
            )
        })?
        .to_owned();
    if manifest
        .get("platforms")
        .and_then(Value::as_object)
        .is_none()
    {
        return Err(format!(
            "发布物料清单 {} 缺少 platforms 对象；请重跑 moonpub package-all <article.md> --out <dir>",
            manifest_path.display()
        ));
    }
    let mut packages = MaterialPackages {
        dir: dir.to_path_buf(),
        slug,
        xhs: None,
        channels: None,
        douyin: None,
        kuaishou: None,
        bili: None,
    };
    for (id, dir_name) in PACKAGE_DIRS {
        let found = ready_package(&manifest, dir, id, dir_name)?;
        match *id {
            "xhs" => packages.xhs = found,
            "channels" => packages.channels = found,
            "douyin" => packages.douyin = found,
            "kuaishou" => packages.kuaishou = found,
            "bili" => packages.bili = found,
            _ => {}
        }
    }
    Ok(packages)
}

/// 只把 `status == "built"` 且 `overall_passed == true` 的平台当作可用包；
/// `out` 指向的目录不在时回落到 `<material>/<dir_name>`（manifest 里的相对路径
/// 换了工作目录就找不到），两边都不存在则报错，避免拿一份不完整的包去发布。
fn ready_package(
    manifest: &Value,
    material_dir: &Path,
    id: &str,
    dir_name: &str,
) -> Result<Option<PathBuf>, String> {
    let Some(entry) = manifest.get("platforms").and_then(|p| p.get(id)) else {
        return Ok(None);
    };
    let built = entry.get("status").and_then(Value::as_str) == Some("built");
    let passed = entry.get("overall_passed").and_then(Value::as_bool) == Some(true);
    if !built || !passed {
        return Ok(None);
    }
    if let Some(out) = entry
        .get("out")
        .and_then(Value::as_str)
        .map(PathBuf::from)
        .filter(|path| path.is_dir())
    {
        return Ok(Some(out));
    }
    let fallback = material_dir.join(dir_name);
    if fallback.is_dir() {
        return Ok(Some(fallback));
    }
    Err(format!(
        "发布物料清单标记 {id} 已通过，但找不到离线包目录（manifest.out 与回退目录 {} 都不存在）；请重跑 package-all 或显式传 --{id}-package <dir>",
        fallback.display()
    ))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};

    use serde_json::{Value, json};

    use super::{apply_material, load_material};
    use crate::cli::PublishAllArgs;

    fn base_args(article: &str) -> PublishAllArgs {
        PublishAllArgs {
            article: PathBuf::from(article),
            platforms: Vec::new(),
            execute: false,
            explain: false,
            progress: None,
            headed: false,
            temporary_profile: false,
            material: None,
            xhs_package: None,
            xhs_longform: false,
            channels_package: None,
            douyin_package: None,
            douyin_article: false,
            douyin_confirm_publish: false,
            kuaishou_package: None,
            kuaishou_confirm_publish: false,
            bili_package: None,
            bili_video: None,
            bili_images: Vec::new(),
            bili_text: None,
            bili_title: None,
            bili_desc: None,
            bili_tag: None,
            bili_tid: None,
            bili_cover: None,
            youtube_video: None,
            youtube_title: None,
            youtube_desc: None,
            youtube_privacy: None,
            twitter_media: Vec::new(),
            twitter_text: None,
            twitter_text_file: None,
        }
    }

    fn manifest(slug: &str, platforms: Value) -> Value {
        json!({
            "command": "package-all",
            "schema_version": "package-all/v1",
            "publish_action": "none",
            "overall_passed": false,
            "inputs": { "slug": slug },
            "platforms": platforms,
        })
    }

    fn write_material(dir: &Path, manifest: &Value) {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join("manifest.json"), manifest.to_string()).unwrap();
    }

    fn outcome(out: &Path, passed: bool) -> Value {
        json!({
            "status": "built",
            "out": out.display().to_string(),
            "overall_passed": passed,
            "failure_hint": null,
            "error": null,
        })
    }

    #[test]
    fn material_without_flag_is_a_noop_clone() {
        let args = base_args("demo.md");
        assert_eq!(apply_material(&args, "demo").unwrap(), args);
    }

    #[test]
    fn manifest_fills_missing_packages_and_explicit_flags_win() {
        let dir = tempfile::tempdir().unwrap();
        let material = dir.path().join("pkg");
        for sub in ["xhs", "kuaishou", "bili"] {
            fs::create_dir_all(material.join(sub)).unwrap();
        }
        write_material(
            &material,
            &manifest(
                "demo",
                json!({
                    "xhs": outcome(&material.join("xhs"), true),
                    "douyin": outcome(&material.join("douyin"), false),
                    "kuaishou": outcome(&material.join("kuaishou"), true),
                    "bili": outcome(&material.join("bili"), true),
                    "channels": { "status": "skipped", "out": "", "overall_passed": null },
                }),
            ),
        );

        let mut args = base_args("demo.md");
        args.material = Some(material.clone());
        let resolved = apply_material(&args, "demo").unwrap();
        assert_eq!(resolved.material, Some(material.clone()));
        assert_eq!(resolved.xhs_package, Some(material.join("xhs")));
        assert_eq!(resolved.kuaishou_package, Some(material.join("kuaishou")));
        assert_eq!(resolved.bili_package, Some(material.join("bili")));
        assert_eq!(resolved.douyin_package, None, "未通过的平台不能自动填");
        assert_eq!(resolved.channels_package, None, "未选择的平台不能自动填");

        let mut explicit = base_args("demo.md");
        explicit.material = Some(material.clone());
        explicit.xhs_package = Some(PathBuf::from("explicit-xhs"));
        explicit.kuaishou_package = Some(PathBuf::from("explicit-ks"));
        explicit.bili_video = Some(PathBuf::from("clip.mp4"));
        let resolved = apply_material(&explicit, "demo").unwrap();
        assert_eq!(resolved.xhs_package, Some(PathBuf::from("explicit-xhs")));
        assert_eq!(
            resolved.kuaishou_package,
            Some(PathBuf::from("explicit-ks"))
        );
        assert_eq!(resolved.bili_package, None, "显式 --bili-video 优先于包");
    }

    #[test]
    fn longform_and_article_lanes_are_not_overridden_by_packages() {
        let dir = tempfile::tempdir().unwrap();
        let material = dir.path().join("pkg");
        fs::create_dir_all(material.join("xhs")).unwrap();
        fs::create_dir_all(material.join("douyin")).unwrap();
        write_material(
            &material,
            &manifest(
                "demo",
                json!({
                    "xhs": outcome(&material.join("xhs"), true),
                    "douyin": outcome(&material.join("douyin"), true),
                }),
            ),
        );
        let mut args = base_args("demo.md");
        args.material = Some(material);
        args.xhs_longform = true;
        args.douyin_article = true;
        let resolved = apply_material(&args, "demo").unwrap();
        assert_eq!(resolved.xhs_package, None);
        assert_eq!(resolved.douyin_package, None);
    }

    #[test]
    fn slug_mismatch_and_broken_manifests_are_reported() {
        let dir = tempfile::tempdir().unwrap();
        let material = dir.path().join("pkg");
        write_material(&material, &manifest("other", json!({})));
        let mut args = base_args("demo.md");
        args.material = Some(material.clone());
        let err = apply_material(&args, "demo").unwrap_err();
        assert!(err.contains("不一致"), "{err}");
        assert!(err.contains("other"), "{err}");

        let missing = dir.path().join("absent");
        let err = load_material(&missing).unwrap_err();
        assert!(err.contains("package-all"), "{err}");

        let bad = dir.path().join("bad");
        fs::create_dir_all(&bad).unwrap();
        fs::write(bad.join("manifest.json"), "{not json").unwrap();
        assert!(load_material(&bad).unwrap_err().contains("合法 JSON"));

        let wrong_schema = dir.path().join("old");
        write_material(
            &wrong_schema,
            &json!({ "schema_version": "package-all/v0" }),
        );
        let err = load_material(&wrong_schema).unwrap_err();
        assert!(err.contains("schema_version"), "{err}");

        let no_slug = dir.path().join("no-slug");
        write_material(
            &no_slug,
            &json!({ "schema_version": "package-all/v1", "platforms": {} }),
        );
        let err = load_material(&no_slug).unwrap_err();
        assert!(err.contains("inputs.slug"), "{err}");
    }

    #[test]
    fn passed_platform_without_directory_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let material = dir.path().join("pkg");
        write_material(
            &material,
            &manifest(
                "demo",
                json!({ "xhs": outcome(&dir.path().join("gone"), true) }),
            ),
        );
        let err = load_material(&material).unwrap_err();
        assert!(err.contains("xhs"), "{err}");
        assert!(err.contains("package-all"), "{err}");
        assert!(err.contains("--xhs-package"), "{err}");
    }

    #[test]
    fn relative_manifest_out_falls_back_to_material_subdirectory() {
        let dir = tempfile::tempdir().unwrap();
        let material = dir.path().join("pkg");
        fs::create_dir_all(material.join("channels-image-post")).unwrap();
        let mut value = manifest(
            "demo",
            json!({ "channels": outcome(Path::new("relative-out"), true) }),
        );
        value["platforms"]["channels"]["out"] = json!("relative-out");
        write_material(&material, &value);
        let packages = load_material(&material).unwrap();
        assert_eq!(
            packages.channels,
            Some(material.join("channels-image-post"))
        );
    }
}
