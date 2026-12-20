# 2026-12-14 卡片「装得下」复核材料

这组材料支撑两条记录：

- [`writing/operations/2026-12-14-卡片说装得下而浏览器说装不下.md`](../../operations/2026-12-14-卡片说装得下而浏览器说装不下.md)
- [`docs/ENGINEERING_LESSONS_ZH.md`](../../../docs/ENGINEERING_LESSONS_ZH.md) 2026-12-14 的两条（本地构建失败借了浏览器抬头 / 卡片排版模型把估算当终审）

结论一句话：**`cards --png` 的放行判据从「模型说装得下」换成「浏览器实测没溢出」**，模型只用来出提醒文案。

## 文件

| 文件 | 作用 |
| --- | --- |
| `collect-evidence.sh` | 修后主链路：`cards --png` 张数口径 → `xhs-package --cards` → 台账拒绝的错误归属 → 溢出硬错 → 残 `manifest.json` 被删 |
| `verify-fit.sh` | 模型 ↔ Chrome 实测逐元素对账，外加逐张 `over=` 溢出像素 |
| `src/bin/card-fit-lines.rs`（`card-fit-lines`） | 往卡片 HTML 注入探针，`--dump-dom` 回传每个元素的实测行数与 `.card` 溢出像素，直出 Rust 字面量（旧 `lines.py` 已删除） |
| `src/bin/card-fit-compare.rs`（`card-fit-compare`） | 把 `card_html::wrapped_lines` 的模型预测逐条对到实测上，末尾打 `# 不一致元素数: N`（旧 `compare.py` 已删除；`fit.py` 模型不再单独维护） |
| `ledger-cap-test.json` | 已有一条 24 小时内发布记录的临时台账，配 `MOONPUB_XHS_DAILY_CAP=1` 逼出「台账拒绝」这条分支 |
| `fixtures/renxing-cards.md` | 真文章，7 张全部装得下 |
| `fixtures/de-ruodian.md` | 真文章，第 4 节故意扩到 386 字 → 一张真会溢出的卡 |
| `evidence/01-11-*.txt` | 修后当晚原样日志（命令头由脚本打印，路径是当时的工作目录） |
| `evidence/12-15-*.txt` | 修前对照：`main` `9286076` 单独 worktree（`target/wt-before` + `CARGO_TARGET_DIR=target-before`）编出的二进制采的 |
| `evidence/16-xhs-cards-publish.txt` | 卡片包端到端真发小红书的三处落点（`xhs-evidence published` / `check` 判 FRESH、`compliance.json` 的 `source_kind: cards`、台账条目与截图 mtime）。**这一份不能照脚本复算**：它依赖 `target/` 下那个未跟踪的合规包目录和本机 `~/.config/moonpub/xhs-publish-ledger.json`，仓库里留下的是判定输出与判据字段，不是可重放的输入 |

对账工具自 2026-12-20 起全部是 `src/bin/` 的 Rust 入口，旧 `lines.py` / `compare.py` / `fit.py` 已删除（`fit.py` 的模型单一维护在 `src/card_html.rs::wrapped_lines`）。`verify-fit.sh` 用 `cargo run --quiet --bin card-fit-{lines,compare} --` 调用它们，不再需要 `PYTHONPATH`。

## 复算顺序

```bash
cargo build --all-features                       # 或把 BIN 指到你自己的二进制
bash writing/assets/2026-12-14-card-fit/collect-evidence.sh
bash writing/assets/2026-12-14-card-fit/verify-fit.sh
```

两个脚本都不写仓库：产物与日志落在 `mktemp -d`，想看旧的一份就对比 `evidence/`。可用 `BIN=` 和 `WORK=` 覆盖。

前提条件（不满足就不会得到同样的输出，别绕）：

- 本机有 Google Chrome，且**不能在 sandbox 里跑**——headless Chrome 在 sandbox 下建不出临时 user-data-dir。
- `xhs-publish` 的复现必须带 `--execute`：不带时台账根本不参与判定（`evidence/03-publish-no-execute.txt` 就是这条反例，`rc=0` 什么也没拦）。
- `MOONPUB_XHS_LEDGER` 指到临时文件，所以整条链路在 `cdp::run` 之前就被拒，不会打开发布页、不触达任何账号。

## 应当复现出的数字

| 判据 | 期望 |
| --- | --- |
| `card-fit-compare` 两组各 13 个元素 | `# 不一致元素数: 0`（合计 26 个元素） |
| `card-fit-lines` 逐张 | renxing 7 张 + de-ruodian 4 张 `over=0`；只有 `de-ruodian/04` `over=170 main=972.56` |
| `main` 高度 | 内页 1 行标题 `791.77`，封面 2 行标题 `679.53` |
| 溢出那次 `cards` | `rc=65`，`card 04 spills 170px past the canvas (text is cut off)`，且预置的 `manifest.json` 被删 |
| 台账拒绝那次 `xhs-publish --execute` | `rc=65`，抬头是 `xhs-publish failed:`（不是 `browser automation failed:`），`--json` 给 `code:"build_failed"` |
| 修前同一条 `xhs-publish --json` | `code:"automation_failed"`、`exit_code:1`、`first_check`/`next_step` 指向 `moonpub wechat-health`（小红书的问题被支去查微信） |
| 修前同一条 `cards de-ruodian.md --png` | `rc=0`，摘要 `cards: 4` 与下一行 `5 files` 打架，`04.png` 存在；旧 `04.html` 实测 `over=734 main=1536` |
| 卡片包真发小红书（`evidence/16`） | `xhs-evidence published` 报 `note-01 已发布 2026-12-14T18:52:09`，台账末条同标题同时刻，`compliance.json` 的 `source_kind` 是 `cards` 且 `source_input_formats` 只有 `.png` |

## 脱敏

日志里只有临时目录名、文章标题和环境变量名；无 cookie、无 `access_token`、无真实微信号、无二维码。`ledger-cap-test.json` 用的是 `note-01` 这类占位 note id。
