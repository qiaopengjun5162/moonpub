default:
    @just --list

# 代码格式化
fmt:
    cargo fmt

# TOML 格式化
taplo-fmt:
    taplo fmt --option reorder_keys=true

# 静态分析 (零容忍)
clippy:
    cargo clippy --all-targets --all-features --tests --benches -- -D warnings

# 运行测试 (使用 cargo-nextest)
test:
    cargo nextest run --all-features

# 依赖审计
deny:
    cargo deny check

# 拼写检查
typos:
    typos

# 不变量守卫对齐检查（红线→守卫文件/符号→just check 依赖链）
# 改 AGENTS.md 红线、守卫测试名、或 check 依赖链后必跑；--selftest 验证门禁本身会红
invariants:
    ./scripts/check-invariants.sh

# GitHub Actions 版本门禁（防止 action 回退到 Node 20 或新增未核对的 action）
ci-actions:
    ./scripts/check-actions.sh

# 小红书真机证据核对器的自测（临时 fixture，不需要真机、不需要合规包）
# 真正的核对 `./scripts/xhs-evidence.sh check --package <合规包>` 在仓库外，属发布前第 0 步
xhs-evidence-selftest:
    ./scripts/xhs-evidence.sh selftest

# 安装到本地
install:
    cargo install --path . --quiet

# CI 完整检查
check: fmt taplo-fmt clippy test deny typos invariants xhs-evidence-selftest ci-actions

# 打 tag 并推送 (触发 GitHub Actions release)
release version:
    git tag -a "v{{version}}" -m "v{{version}}"
    git push origin "v{{version}}"
