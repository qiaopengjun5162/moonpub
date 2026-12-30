# 日志入库前脱敏与只读 key 规格

来源：Loglane（coreplanelabs/loglane，MIT，动态 2026-12-30，
<https://github.com/coreplanelabs/loglane>）。已核 README：
「Secret scrubbing and ingest rules: mask, drop, sample or extract
before anything is stored」；API key 按 scopes 限制 agent 能改什么；
自托管需 Cloudflare Workers Paid（$5/月）+ R2。只借脱敏与分权
形状，不部署 Loglane 本体、不开付费、不复制代码。口径 MoonPub
自定，qunmind 复用同一口径（日志/回执入库前同规则）。

## 为什么

排查 Workers 限额这类问题要查日志，但日志里常混着 token、
cookie、Authorization。先存后删等于凭据已经落盘；查日志的
key 若能写能删，agent 排查时顺手改配置的风险也堵不住。
所以脱敏必须在入库之前，只读 key 只能查。

## 判定（吸收 4/5）

- 吸收：入库前字段级脱敏（mask/drop）。
- 吸收：只读 key 与入库 key、写配置 key 分权不混用。
- 吸收：假 token 哨兵验收，验它存不进去。
- 吸收：本地先行，付费服务默认不开、启用须具名批准。
- 不吸收：部署 Loglane 本体与 Workers Paid/R2（成本与
  当前用量不匹配，触发条件：日志量或排查频率明显上升且
  本地日志查不清时再评估）。

## 验收标准

- AC-1 入库前脱敏：规则命中的字段 mask 成固定占位或整字段
  drop；普通字段原样保留。脱敏发生在入库之前，不许先存后删。
- AC-2 敏感字段无规则拒绝：token/secret/password/api_key/
  authorization/cookie/credential 类字段没有脱敏规则，整条
  记录拒绝入库并点名字段，错误信息永不回显原值。
- AC-3 凭据形状兜底：普通字段的值带 Bearer、常见 key 前缀
  或 key=value 凭据形状且无规则，整条拒绝（fail-closed）。
- AC-4 假 token 验收：带假 token 哨兵的日志脱敏后，存储
  表示里不得出现哨兵；无规则导致哨兵原样入库时验收必须
  失败（验证能失败）。真实凭据永不进验收。
- AC-5 只读 key 分权：ReadOnly 只能 Query；IngestOnly 只能
  Ingest 且不能回读；写配置/删除必须 WriteConfig。越权拒绝。
- AC-6 不开付费：启用付费外部可观测服务必须具名批准并写
  理由，缺一拒绝；本地脱敏与只读查询不需批准。

## 缺口（本 PR 不做）

- MoonPub/qunmind 真实日志写入路径接线（回执、agent 日志、
  qunmind 抓取日志入库前过本校验）。
- 只读 key 的真实签发、存储与 MCP/CLI 查询命令接线。
- 凭据形状模式库扩充（更多厂商前缀）与采样/抽取规则。
