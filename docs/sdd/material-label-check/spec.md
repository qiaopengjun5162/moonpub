# 素材级 AI 标识核查（material-label-check）

## 背景与台账

台账已有逐平台 AI 声明闸门（PR #690/#700）与未标识限流恢复（PR #724）：
管「哪个平台声明了没有」。本规格补素材级一层：管「标识本身量不量得够」。
首次登记，未重复吸收。

## 规则

- 只核查已声明 AI 生成 / AI 辅助的素材；是否标识的决定权归用户。
- 纯人工、未声明素材不强制要求标识（`not_applicable`）。
- 图片：显式标识高度 ≥ 最短边的 5%（整数判定 `label*20 >= shortest`）。
- 视频：显式标识持续 ≥ 2 秒。
- 隐式元数据三项必填非空：内容属性、提供者、内容编号；任一缺失拦下。
- 尺寸/时长无法测量（缺失、为零、NaN）拦下并写明，不得默认通过。
- 任一项 blocked 则素材整体 blocked；结论只覆盖尺寸、时长与元数据字段，
  不宣称整体法规合规。

## 验收

- [x] 图片标识 <5% 拦下、=5% 通过（单测 `small_image_label_blocked` /
  `compliant_image_and_video_pass`）
- [x] 视频标识 <2s 拦下、=2s 通过（`short_video_label_blocked`）
- [x] 元数据任一字段缺失/空白拦下（`each_missing_metadata_field_blocked`）
- [x] 无法测量拦下（`unmeasurable_blocked_not_default_pass`）
- [x] 纯人工/未声明不强制（`human_and_unmarked_not_forced`）
- [x] 预演回执逐项显示测量值与缺项原因（`receipt_shows_measurements_and_block_reason`）
- [ ] 接 dry-run 执行路径：从真实文件量标识尺寸/时长、读文件元数据后喂入
  本校验，并把回执并入发布预演回执（后续 PR）

## 预演回执样例

```text
素材标识核查（预演回执）
- cover.png [image] passed
  - explicit_label: passed（标识高 60px / 最短边 1080px（5.56%），要求 ≥54px（5%））图片标识高度达到最短边 5%
  - metadata_content_attribute: passed（ai_generated）元数据内容属性齐全
  - metadata_provider: passed（moonpub）元数据提供者齐全
  - metadata_content_id: passed（mp-2026-001）元数据内容编号齐全
- clip.mp4 [video] blocked
  - explicit_label: blocked（标识持续 1.00s，要求 ≥2.00s）视频标识持续不足 2 秒，拦下
  - metadata_content_attribute: passed（ai_generated）元数据内容属性齐全
  - metadata_provider: passed（moonpub）元数据提供者齐全
  - metadata_content_id: passed（mp-2026-001）元数据内容编号齐全
```
