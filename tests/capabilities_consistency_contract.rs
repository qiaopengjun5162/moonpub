//! 能力清单一致性：`workspace` 内嵌的 capabilities 必须与 `capabilities` 命令同源
//! （`plugin::builtin_capabilities`），id 集合与条数一一对应；否则又会退回"三套能力
//! 清单各自漂移"——同一个通道在一个命令里出现、在另一个里消失。

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn workspace(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("moonpub-caps-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("Articles/drafts")).expect("create temp workspace");
    fs::create_dir_all(root.join("home")).expect("create isolated HOME");
    root
}

fn run(cwd: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_moonpub"))
        .args(args)
        .current_dir(cwd)
        .env("HOME", cwd.join("home"))
        .env_remove("WECHAT_APPID")
        .env_remove("WECHAT_SECRET")
        .output()
        .expect("run moonpub binary")
}

fn json(output: &Output) -> serde_json::Value {
    assert!(output.status.success(), "command failed: {:?}", output);
    serde_json::from_slice(&output.stdout).expect("stdout must be one JSON object")
}

fn ids(value: &serde_json::Value, key: &str) -> Vec<String> {
    value[key]
        .as_array()
        .unwrap_or_else(|| panic!("`{key}` must be an array: {value}"))
        .iter()
        .map(|item| {
            item["id"]
                .as_str()
                .unwrap_or_else(|| panic!("every entry needs an `id`: {item}"))
                .to_owned()
        })
        .collect()
}

#[test]
fn workspace_capabilities_mirror_the_capability_registry() {
    let root = workspace("mirror");

    let capabilities = json(&run(&root, &["--json", "capabilities"]));
    let workspace = json(&run(&root, &["--json", "workspace"]));

    let registry_ids = ids(&capabilities, "targets");
    let workspace_ids = ids(&workspace, "capabilities");

    assert!(!registry_ids.is_empty(), "capabilities 注册表不能为空");
    assert_eq!(
        registry_ids.len(),
        workspace_ids.len(),
        "workspace 内嵌能力条数({}) 与 registry({}) 不一致：{workspace}",
        workspace_ids.len(),
        registry_ids.len()
    );

    let registry_set: BTreeSet<&String> = registry_ids.iter().collect();
    let workspace_set: BTreeSet<&String> = workspace_ids.iter().collect();
    assert_eq!(
        registry_set, workspace_set,
        "workspace 内嵌能力 id 集与 registry 不一致：{workspace}"
    );

    fs::remove_dir_all(root).ok();
}
