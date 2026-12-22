default:
    @just --list

# 代码格式化（写模式：会改文件，恒退 0，所以不进 fast/check 链）
fmt:
    cargo fmt

# TOML 格式化（写模式：同上，只用来修，不用来卡）
taplo-fmt:
    taplo fmt --option reorder_keys=true

# 格式检查（只读，进 fast/check 链）。2026-12-18：链上原先挂的是上面两条写模式
# recipe，而 gates.toml 给它们写的 why 是「--check 即非零退出」——格式化器改完
# 文件退 0，两道格式门禁在任何树上都不可能失败（实测 taplo 0.10.0：写模式 rc=0 且
# 静默改文件，同一份漂移 --check rc=1）。检查与修复分成两条 recipe，登记表描述的那条
# 才是真跑的那条；flag 一致性由 check-gates 机械锁定。
fmt-check:
    cargo fmt --all -- --check

taplo-check:
    taplo fmt --option reorder_keys=true --check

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
# 改 AGENTS.md 红线、守卫测试名、或 check 依赖链后必跑。
# 两行都是门禁：先跑 --selftest 证明这把尺本身会红，再拿它量本仓库。删掉任一行
# ./scripts/check-gates.sh 都会红——它要求 gates.toml 里 coverage=selftest 的脚本在
# Justfile 与 .github/workflows 里都有真实调用点（2026-12-16 之前它只校「脚本支持该
# 标志」，不校它真的被跑，于是三道门禁的自测在 CI 里从不执行）。
invariants:
    ./scripts/check-invariants.sh --selftest
    ./scripts/check-invariants.sh

# GitHub Actions 版本门禁（防止 action 回退到 Node 20 或新增未核对的 action）
ci-actions:
    ./scripts/check-actions.sh --selftest
    ./scripts/check-actions.sh

# 代码形态棘轮：函数长度 / 控制流嵌套 / 参数个数对账 clean.toml 的账面
# 拆完代码跑 ./scripts/check-clean.sh --bless 降账；--selftest 证明门禁本身会红
clean:
    ./scripts/check-clean.sh --selftest
    ./scripts/check-clean.sh

# 承诺台账与反注水核对：promises.tsv / evidence.tsv / gates.toml 三方一致；
# --selftest 用变异样本证明不注水、删测试改名、门禁缺失都会被拒。
promises:
    ./scripts/check-promises.sh --selftest
    ./scripts/check-promises.sh

# 规范驱动最低结构门禁：docs/superpowers/specs/*.md 必须说清目标 / 范围 / 可验证验收标准；
# 缺必需节即红；门禁以 --strict 运行，边界与仓库路径引用也计入失败；
# --selftest 用合成规格证明判定既会红也会绿（空目录按输入错，不是放行）。
specs:
    ./scripts/spec-lint.sh --selftest
    ./scripts/spec-lint.sh --strict

# 小红书真机证据核对器的自测（临时 fixture，不需要真机、不需要合规包）
# 真正的核对 `./scripts/xhs-evidence.sh check --package <合规包>` 在仓库外，属发布前第 0 步
xhs-evidence-selftest:
    ./scripts/xhs-evidence.sh selftest

# 变异测试判读逻辑的自测（合成 mutants.out 残留，不需要 cargo-mutants、不跑任何变异）
# 它证明的是「被打断的一轮会被判红」而不是被报成「全部被抓住」；真正的变异轮
# 本身太慢（实测每个约 100 秒），绝不能进这条链，进链的只是它的判读。
mutants-selftest:
    ./scripts/mutants.sh --selftest

# 已发布 release 资产对账器的自测（合成资产目录，不联网、不需要凭据）。
# 真正的对账 `./scripts/release-smoke.sh --tag vX.Y.Z --assets-dir DIR` 要先下载
# 发布后的资产，属发布后动作，挂在那边跑（见 .github/workflows/release-asset-smoke.yml）；
# 进本地链的只有「这把尺本身会红」那一半。它守的是 docs/RELEASE_CHECKLIST.md 里
# 「下载资产跑一次真实 smoke，不要只信 CI success」这条从来没有机检的人工约定。
release-smoke-selftest:
    ./scripts/release-smoke.sh --selftest

# 安装到本地
install:
    cargo install --path . --quiet

# 快速验收：改完 src 想立刻知道有没有搞坏，跑这条。
# 唯一刻意跳过的是 deny——它只查 Cargo.lock 的依赖漏洞/许可证，改 src 永远不影响结论，
# 留在全量档即可。除 deny 外其余全跑（这里不写「几道」：成员数写在注释里就一定会过期，
# 真实成员由 check-gates 对账 Justfile 与 gates.toml）；含 test 与 invariants，
# 快速档不会退化成「只查格式就报绿」。fast ⊆ check 与「必须含 test/invariants」由 check-gates.sh 机械锁定。
fast: fmt-check taplo-check clippy test typos invariants clean promises specs xhs-evidence-selftest ci-actions mutants-selftest release-smoke-selftest

# CI 完整检查（含依赖审计；fast 是它的真子集）
check: fmt-check taplo-check clippy test deny typos invariants clean promises specs xhs-evidence-selftest ci-actions mutants-selftest release-smoke-selftest

# 打 tag 并推送 (触发 GitHub Actions release)
release version:
    git tag -a "v{{version}}" -m "v{{version}}"
    git push origin "v{{version}}"
