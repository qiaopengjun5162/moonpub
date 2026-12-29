# SDD：Agent-first CLI 契约（吸收 catbus 统一语法）

来源：公众号「豆子实验室」catbus 文章（github.com/cv-cat/catbus，统一语法操作多平台）。
文章所称星数与安全性为作者说法，未核验，不引用为事实。本规格只借抽象思路，不复制其代码。

## 1 意图

catbus 用「平台-资源-动作」统一语法降低 Agent 调用成本。MoonPub 已有适配器描述符
（docs/platform-adapters.json，schema platform-adapter-descriptors/v1）与台账平台 id，
缺一层可机核的北向契约：统一 item/回执、stdout JSON / stderr 日志分离、稳定退出码、
错误带下一步提示。本规格补这一层校验，不新增平台执行能力。

## 2 对照现有描述符

- platform 必须取描述符/台账 id 口径（wechat/xhs/douyin/kuaishou/wechat-channels/bili/twitter/youtube/zola），不另造第三套 id。
- resource 为内容形态（article/image-post/video/dynamic/draft/package），与描述符 content_kinds 对齐，unknown 不冒充 supported。
- action 只允许 plan/preflight/draft/publish/verify/feedback/probe；其余拒绝。

## 3 统一 item / 回执

item：schema=moonpub-item/v1、id、platform、resource、action、idempotency_key（publish 必填）、human_confirmed（publish 必须为 true）。
receipt：schema=moonpub-receipt/v1、item_id、status（planned/drafted/published/verified/failed/blocked）、exit_code 与 status 一致性机核。

## 4 Agent-first CLI 契约

- stdout 只输出单个 JSON 对象；日志一律 stderr，混入 stdout 判违规。
- 稳定退出码：0 成功、2 用法/校验、3 闸门拦截、4 平台/登录态、5 网络/外部、65 配置/合规硬拒。未知码拒绝。
- 错误必须含 code 与 next_step（下一步提示），缺一判违规；next_step 不得为空话占位。

## 5 边界（不吸收）

- 不吸收签名逆向、登录态抓取复用、自动私信、批量发布。
- 保留草稿、预检、人工确认、幂等；publish 无人工确认记录硬拒。
- 平台条款与登录态风险：绕过官方接口的操作可能违反平台条款并导致账号限制，

  MoonPub 只走既有车道（api/cdp/offline-package/local-export），契约层不新增执行通道。

## 6 验收

- AC1 合法 platform-resource-action 通过，非法平台/动作拒绝。
- AC2 dm/bulk-publish/sign 等禁止动作拒绝。
- AC3 publish 缺 idempotency_key 或 human_confirmed=false 拒绝。
- AC4 stdout 非单 JSON、错误缺 next_step、未知退出码拒绝。
- AC5 receipt status 与 exit_code 不一致拒绝。
