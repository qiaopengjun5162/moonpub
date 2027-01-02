# 2027-01-02 actions-run-audit 白名单变更（A3 bot dispatch 例外）

**上下文**：每日定时巡检 `~/.local/bin/actions-run-audit` 对三仓库跑 GitHub Actions 异常检查。2027-01-02 首轮运行 moonpub 报 5 条 A3 异常，逐条核查确认全部是发版链路的 bot 自动 dispatch（规则误报），用户「继续」确认后加白名单消除误报。脚本在 `~/.local/bin/`，不在仓库内，无提交/PR。

## 意图

让巡检不再把「moonpub 发版流程自己用 GITHUB_TOKEN 以 `github-actions[bot]` 身份 dispatch `release-asset-smoke`」打红；同时保证白名单不是后门——bot 触发名单外的任何 workflow 仍报 A3。

## 输入

涉及文件与命令：

```bash
# 首轮巡检（发现误报，退出码 1）
~/.local/bin/actions-run-audit qiaopengjun5162/taiyin-guqin qiaopengjun5162/moonpub qiaopengjun5162/assay --since 2026-12-26 --until 2027-01-02

# 逐条核查异常 run 的真实身份
gh run view 53252262541 -R qiaopengjun5162/moonpub --json displayTitle,workflowName,event,headBranch,url -q '...'
```

前提条件：

- 脚本本体：`~/.local/bin/actions-run-audit`（Python3，纯函数 `detect()` 便于塞样验收，自带 `--selftest`）
- 触发场景：moonpub 的 `release` workflow 在 tag 分支上运行后，会用 `GITHUB_TOKEN` dispatch `release-asset-smoke`，此时 run 的 `triggering_actor` 是 `github-actions[bot]` 而非 owner

## 输出

首轮巡检（修复前）：

```text
[qiaopengjun5162/moonpub] 窗口 2026-12-26..2027-01-02: 654 runs, 2 个 workflows 提交 -> 5 条异常
  !! A3 2027-01-02T05:08 run=53252262541 高风险事件 workflow_dispatch 触发者非owner trig=github-actions[bot]
  !! A3 2027-01-02T04:44 run=53249876283 高风险事件 workflow_dispatch 触发者非owner trig=github-actions[bot]
  !! A3 2027-01-01T07:24 run=53106582554 高风险事件 workflow_dispatch 触发者非owner trig=github-actions[bot]
  !! A3 2027-01-01T07:06 run=53104612088 高风险事件 workflow_dispatch 触发者非owner trig=github-actions[bot]
  !! A3 2027-01-01T04:25 run=53088227177 高风险事件 workflow_dispatch 触发者非owner trig=github-actions[bot]
```

`gh run view` 逐条核查：5 条分别是 `release-asset-smoke`（main）×2 和 `release`（v0.4.80/v0.4.81/v0.4.82 tag 分支）×3，全部是发版链路。

## 解释

A3 规则的本意是「高风险事件（workflow_dispatch/repository_dispatch）只能由 owner 亲手触发」，防的是**人**冒用 bot 名义。但 GitHub 的机制是：workflow 内部用 GITHUB_TOKEN 发起的 dispatch，`triggering_actor` 就是 `github-actions[bot]`——这是链式自动化的正常形态，不是冒用。所以例外必须同时满足两个条件才放行：触发者是 `github-actions[bot]` **且** workflow 名在已登记名单内。两个条件缺一不可：只看触发者会把「bot 触发陌生 workflow」放进来；只看 workflow 名会把「陌生触发者冒用 release 名义」放进来。

## 问题

> 现象：每次发版后巡检必报 5 条 A3，全是指向 `release` / `release-asset-smoke` 的 bot dispatch，需要人工逐条核查才能确认是误报。

## 怎么解决的

1. 试想直接把 `github-actions[bot]` 从 A3 整体豁免 → 走不通：等于宣布「bot dispatch 永远安全」，一旦某个 workflow 被注入恶意 dispatch 逻辑，巡检就瞎了。
2. 换成 workflow 名单制 → 走通：新增 `BOT_DISPATCH_ALLOWED_WORKFLOWS = {"release", "release-asset-smoke"}`，A3 判定改为「触发者非 owner 且非（bot + 名单内 workflow）才报」。脚本注释里写明了登记约定：以后新增 bot 自动 dispatch 的 workflow 必须把名字登记进来。
3. 同时扩展 `--selftest` 加两个反向场景：白名单 bot dispatch 不得误报；bot dispatch 名单外 workflow 必须报 A3——保证白名单本身有验收，不是裸豁免。

## 变更明细（脚本三处）

1. 常量区新增（带注释）：

   ```python
   BOT_DISPATCH_ALLOWED_WORKFLOWS = {"release", "release-asset-smoke"}
   ```

2. `detect()` 的 A3 分支：

   ```python
   if event in RISKY_EVENTS and trig != owner_repo.split("/")[0]:
       bot_ok = (
           trig == "github-actions[bot]"
           and (r.get("name") or "") in BOT_DISPATCH_ALLOWED_WORKFLOWS
       )
       if not bot_ok:
           findings.append(f"A3 {when} run={rid} 高风险事件 {event} 触发者非owner trig={trig}")
   ```

3. `selftest()` 新增 2 个塞样：run 999005（bot dispatch `release-asset-smoke`，必须无异常）、run 999006（bot dispatch `not-in-allowlist`，必须报 A3）。

## 证据

- selftest：`~/.local/bin/actions-run-audit --selftest` → `SELFTEST PASS: 4 类注入全部识别（A1 触发者/A2 fork/A3 高风险事件/W1 陌生作者），白名单 bot dispatch 与正常记录均无误报`
- 复跑巡检（修复后）：

  ```text
  [qiaopengjun5162/taiyin-guqin] 窗口 2026-12-26..2027-01-02: 542 runs, 10 个 workflows 提交 -> 正常
  [qiaopengjun5162/moonpub] 窗口 2026-12-26..2027-01-02: 654 runs, 2 个 workflows 提交 -> 正常
  [qiaopengjun5162/assay] 窗口 2026-12-26..2027-01-02: 167 runs, 1 个 workflows 提交 -> 正常
  exit=0
  ```

- 异常 run 链接（误报样本）：`moonpub/actions/runs/53252262541`、`53249876283`、`53106582554`、`53104612088`、`53088227177`
- 复算命令：`~/.local/bin/actions-run-audit --selftest && ~/.local/bin/actions-run-audit qiaopengjun5162/taiyin-guqin qiaopengjun5162/moonpub qiaopengjun5162/assay --since 2026-12-26 --until 2027-01-02; echo "exit=$?"`

## 能写成什么

可支撑一篇「安全巡检白名单怎么加才不是后门」的短文核心论点：例外要同时绑定「触发者身份 + 目标对象」两个维度，且白名单本身要进自测。

## 还有没解决的

- 脚本在 `~/.local/bin/`，无版本管理、无备份。若后续要长期维护，可考虑迁到某个受管仓库（Rust 重写与否等用户决定，Python 例外仅限仓库外个人工具）。
- 2027-01-02 05:08 那条 release-asset-smoke 的 dispatch 是否真的对应 v0.4.82 发版流程的自动触发，是按 workflow 名与时间链路推断的，未逐条比对 dispatch payload；如对某次发版有疑问，仍以 run 页面的 workflow 引用链为准。
