# Changelog

All notable changes to MoonPub.

## [0.4.83](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.82...v0.4.83) (2027-01-02)


### Features

* absorb external AI-workflow ideas into copy-quality and radar guards ([#361](https://github.com/qiaopengjun5162/moonpub/issues/361)) ([d60fe8d](https://github.com/qiaopengjun5162/moonpub/commit/d60fe8d8f42eaba4cfb971bedb693d961d9d026d))
* **adapters:** 存量平台适配器描述符与 L0-L3 暂定定级 ([#702](https://github.com/qiaopengjun5162/moonpub/issues/702)) ([857d805](https://github.com/qiaopengjun5162/moonpub/commit/857d805209657c2ddba33d6b14bd7359975c3985))
* add bili image-post package to package-all and publish-all ([#481](https://github.com/qiaopengjun5162/moonpub/issues/481)) ([d204248](https://github.com/qiaopengjun5162/moonpub/commit/d204248c076ba0bb36184bffe9ca6547a555e245))
* **agent:** 文件收件箱本地执行桥与开发发布拓扑 ([ecdaf7b](https://github.com/qiaopengjun5162/moonpub/commit/ecdaf7bd0dfbd2f83779898e7874d986a31cd688))
* **agent:** 文件收件箱本地执行桥与开发发布拓扑 ([0d39d08](https://github.com/qiaopengjun5162/moonpub/commit/0d39d08a0ae7bb22f4700e34560705d762bf1cc2))
* **ai-label:** AI标识按文案/图片/音频/视频四环节拆分记录 ([#736](https://github.com/qiaopengjun5162/moonpub/issues/736)) ([a07a046](https://github.com/qiaopengjun5162/moonpub/commit/a07a046be2031cb8e333e378810afedd143fb737))
* **ai:** AI 写作管线产物强制写入 ai_generated 声明 ([#645](https://github.com/qiaopengjun5162/moonpub/issues/645)) ([1c55580](https://github.com/qiaopengjun5162/moonpub/commit/1c55580dcb2df700887bd91dc345f46bfa615f94))
* **ai:** 写作提示词补 6 个带事实约束的可选钩子角度 ([#682](https://github.com/qiaopengjun5162/moonpub/issues/682)) ([bece413](https://github.com/qiaopengjun5162/moonpub/commit/bece413e5fc38088fef32fc05e59f52b53cf90a9))
* AI标识逐平台闸门与限流恢复（吸收Meta未标识规则） ([#724](https://github.com/qiaopengjun5162/moonpub/issues/724)) ([0bbb31f](https://github.com/qiaopengjun5162/moonpub/commit/0bbb31f595b4df30313612368d271c5b0690af90))
* AI标识逐平台闸门与限流恢复规格与校验（吸收Meta未标识规则） ([382b20b](https://github.com/qiaopengjun5162/moonpub/commit/382b20b79367870d0550156154e1dad527a62567))
* **ai:** 草稿提示先判断再动笔，未决问题落 frontmatter ([8aad46a](https://github.com/qiaopengjun5162/moonpub/commit/8aad46af3f9819fbe90e177291a212d524012ed0))
* **ai:** 草稿提示先判断再动笔，未决问题落 frontmatter ([1629505](https://github.com/qiaopengjun5162/moonpub/commit/162950578972cb9f9b02bb77b1a65fe4e12471b9))
* **audit:** add read-only draft-audit for provenance and AI review markers ([#686](https://github.com/qiaopengjun5162/moonpub/issues/686)) ([cb88979](https://github.com/qiaopengjun5162/moonpub/commit/cb889793a9f8b0f3a27e3434c33ec54643556cd2))
* **bili:** add bilibili web integration for reads, video submit and image dynamics ([2b8086f](https://github.com/qiaopengjun5162/moonpub/commit/2b8086f22696ecf4721ecb63ef7375dac381dfa8))
* **bili:** publish long-form articles from Markdown ([#487](https://github.com/qiaopengjun5162/moonpub/issues/487)) ([864aecf](https://github.com/qiaopengjun5162/moonpub/commit/864aecf61c9e01a47cca0ee228e99e9a210039b9))
* **bili:** publish long-form 专栏 articles from Markdown ([#487](https://github.com/qiaopengjun5162/moonpub/issues/487)) ([864aecf](https://github.com/qiaopengjun5162/moonpub/commit/864aecf61c9e01a47cca0ee228e99e9a210039b9))
* **bili:** 专栏长文消费 frontmatter AI 声明，存草稿前硬拒 ([#659](https://github.com/qiaopengjun5162/moonpub/issues/659)) ([b317f7d](https://github.com/qiaopengjun5162/moonpub/commit/b317f7de704282a959fa98e3d956f5ef447cd968))
* **bili:** 广告法高危词在 B 站发布前硬拒并重扫将发出的文案 ([#634](https://github.com/qiaopengjun5162/moonpub/issues/634)) ([60ba0c1](https://github.com/qiaopengjun5162/moonpub/commit/60ba0c1bc4037ad99c5617a01f9777b3c03e0980))
* **cards:** 文章一步到卡片包（cards --png / xhs-package --cards / --allow-terms） ([#376](https://github.com/qiaopengjun5162/moonpub/issues/376)) ([a285338](https://github.com/qiaopengjun5162/moonpub/commit/a285338493bad0356b734e7e4de7c18bf64cef0b))
* **cards:** 新增 --style 自研渐变色系卡片样式 ([#678](https://github.com/qiaopengjun5162/moonpub/issues/678)) ([f6c90e5](https://github.com/qiaopengjun5162/moonpub/commit/f6c90e5caa218304c3e4d5c9c095eb1f390fe354))
* **channels:** --probe --headed 落到登录页时等扫码并回写 cookie ([#762](https://github.com/qiaopengjun5162/moonpub/issues/762)) ([fe40041](https://github.com/qiaopengjun5162/moonpub/commit/fe400417a53818e5f84fb455a43489bf6aed7400))
* **channels:** 从合规包派生视频号离线发布计划（门禁+中立回执） ([#408](https://github.com/qiaopengjun5162/moonpub/issues/408)) ([fa75933](https://github.com/qiaopengjun5162/moonpub/commit/fa75933928aab65ed78d46b96e3693e956b5489d))
* **channels:** 广告法高危词在 channels-publish --execute 前硬拒并同步重扫文案 ([#632](https://github.com/qiaopengjun5162/moonpub/issues/632)) ([53f35f1](https://github.com/qiaopengjun5162/moonpub/commit/53f35f15767270cd5e2862f2d537c44d86b598f3))
* **channels:** 新增视频号只读诊断 channels-doctor ([#387](https://github.com/qiaopengjun5162/moonpub/issues/387)) ([a44feab](https://github.com/qiaopengjun5162/moonpub/commit/a44feaba1cc9bcfe7d9005c32251fe60c45aada6))
* **channels:** 新增视频号图文动态离线合规包 channels-image-post ([#397](https://github.com/qiaopengjun5162/moonpub/issues/397)) ([dd25cb1](https://github.com/qiaopengjun5162/moonpub/commit/dd25cb145213f21dd218fe5e057e412d93626a63))
* **channels:** 新增视频号离线合规包 channels-package ([#391](https://github.com/qiaopengjun5162/moonpub/issues/391)) ([33c5e83](https://github.com/qiaopengjun5162/moonpub/commit/33c5e83c30840f9f3f5a96b2726a7634f53ec0ee))
* **channels:** 视频号包写入并消费 AI 声明标记，--execute 在开浏览器前硬拒 ([#654](https://github.com/qiaopengjun5162/moonpub/issues/654)) ([3de6ac0](https://github.com/qiaopengjun5162/moonpub/commit/3de6ac0fb5be9d7ab0d52c436de958320be47507))
* **channels:** 视频号发表页只读 DOM 探测 channels-publish --probe ([#400](https://github.com/qiaopengjun5162/moonpub/issues/400)) ([629f9f8](https://github.com/qiaopengjun5162/moonpub/commit/629f9f80bc7b1880e9cfe8aa23bf6502f641f4c0))
* **channels:** 视频号自动发布内核 --execute（校准门禁+shadow DOM 填传+发表安全闸+中立回执） ([#410](https://github.com/qiaopengjun5162/moonpub/issues/410)) ([53087e8](https://github.com/qiaopengjun5162/moonpub/commit/53087e89fd0ab2d56b4139022bebcf2ef0f4d6ff))
* CLI 输出契约增量（吸收 quicknode qn 退出码5/非TTY自动JSON/分流） ([#735](https://github.com/qiaopengjun5162/moonpub/issues/735)) ([46fe3c8](https://github.com/qiaopengjun5162/moonpub/commit/46fe3c80ca5b67cc2dbb2cd076c32e730bb14250))
* **compliance:** 公众号发布路径接 AI 标识硬拦截 ([#700](https://github.com/qiaopengjun5162/moonpub/issues/700)) ([f9facd2](https://github.com/qiaopengjun5162/moonpub/commit/f9facd2cf5d6845e002cbdf95818cd30569b9b49))
* **compliance:** 逐平台 AI 标识闸门 ([#690](https://github.com/qiaopengjun5162/moonpub/issues/690)) ([6e0e60e](https://github.com/qiaopengjun5162/moonpub/commit/6e0e60ef3eb7b104291c807f01ab52eaa4dd894d))
* **content:** 移植 xhs-longform、douyin-article 与 paper-red ([#580](https://github.com/qiaopengjun5162/moonpub/issues/580)) ([b0c7332](https://github.com/qiaopengjun5162/moonpub/commit/b0c7332118053741e7d9ac72559a74a9f502524a))
* **contract:** Agent-first CLI 契约校验（吸收 catbus 统一语法） ([c8ec2eb](https://github.com/qiaopengjun5162/moonpub/commit/c8ec2eb448487eb0c8311b968c0d7e682f4af4e4))
* **contract:** Agent-first CLI 契约校验（吸收 catbus 统一语法） ([07a5b57](https://github.com/qiaopengjun5162/moonpub/commit/07a5b57678f331472f863fd3ffe465745d0c2021))
* **copy-risk:** warn on advertising-law wording in preflight ([c18a9c2](https://github.com/qiaopengjun5162/moonpub/commit/c18a9c27a9331e71c82f24d7e58cb8840da14f6b))
* **copy:** 文案词表——平台禁词改写固化成可回放规则 ([#770](https://github.com/qiaopengjun5162/moonpub/issues/770)) ([1288d42](https://github.com/qiaopengjun5162/moonpub/commit/1288d42a26d68272ef13031ff7d2581ebd95f6ac))
* **dedup:** vkh 发布前查重闸门规格与模块（阶段1） ([8c4d239](https://github.com/qiaopengjun5162/moonpub/commit/8c4d239c8481956fc2fe36624005d8d73928b009))
* **dedup:** vkh 发布前查重闸门规格与模块（阶段1） ([7757fa9](https://github.com/qiaopengjun5162/moonpub/commit/7757fa95138ca45632b450c805566d67efe2c57b))
* **dedup:** vkh 查重闸门接进 dry-run 路径（阶段2） ([206e961](https://github.com/qiaopengjun5162/moonpub/commit/206e961f366d895bdce825cc82b440574d6ce068))
* **dedup:** vkh 查重闸门接进 dry-run 路径（阶段2） ([93b6629](https://github.com/qiaopengjun5162/moonpub/commit/93b6629d741b5209e7d7e2ffee1c9dbdae129996))
* **douyin-article:** 文章直发消费 frontmatter AI 声明，--execute 在开浏览器前硬拒 ([#656](https://github.com/qiaopengjun5162/moonpub/issues/656)) ([6063610](https://github.com/qiaopengjun5162/moonpub/commit/606361043307eadabe9e05cd6a3541df81f960c5))
* **douyin,bili:** 文章直发接入共享站外导流守卫，统一拒绝顺序 ([#662](https://github.com/qiaopengjun5162/moonpub/issues/662)) ([06ada88](https://github.com/qiaopengjun5162/moonpub/commit/06ada882f1da031b35d4c5b3e5a2d5d64373059a))
* **douyin,kuaishou,bili:** 发布侧消费 AI 声明标记，--execute 在开浏览器/传图前硬拒 ([#651](https://github.com/qiaopengjun5162/moonpub/issues/651)) ([0e1f781](https://github.com/qiaopengjun5162/moonpub/commit/0e1f78187d2285e4d1dc43cdd4c880ae35207024))
* **douyin:** 广告法高危词在抖音/快手发布前硬拒并同步重扫文案 ([#633](https://github.com/qiaopengjun5162/moonpub/issues/633)) ([1fce53a](https://github.com/qiaopengjun5162/moonpub/commit/1fce53a752bbf77154cf004d1858cb44fcd705c2))
* **douyin:** 抖音图文合规包 + 浏览器自动填表（停在发布前） ([#401](https://github.com/qiaopengjun5162/moonpub/issues/401)) ([5d20d1d](https://github.com/qiaopengjun5162/moonpub/commit/5d20d1d564f6b4d33b082e331a655ac7c0aa6994))
* **douyin:** 真机补齐 douyin-publish 填表+发布+发布设置（声明/封面/音乐/热点/合集/话题标签） ([#417](https://github.com/qiaopengjun5162/moonpub/issues/417)) ([62eb7c1](https://github.com/qiaopengjun5162/moonpub/commit/62eb7c13556d455e17e7abe7d34d406ad42e3003))
* **douyin:** 音乐搜索词按内容指定（--music 入包），缺省取默认/热门第一首 ([#433](https://github.com/qiaopengjun5162/moonpub/issues/433)) ([a9b8970](https://github.com/qiaopengjun5162/moonpub/commit/a9b89709d890cf3024cdebf9d209885cc5fe9ff1))
* **effect-log:** 语义效果日志轻量核对（ReFlex 吸收） ([4bee978](https://github.com/qiaopengjun5162/moonpub/commit/4bee978eda359a9cb37ca4039732df47587d9fee))
* **effect-log:** 语义效果日志轻量核对规格与校验 ([6277117](https://github.com/qiaopengjun5162/moonpub/commit/6277117a94a2d9883b778a2b2d7916cdfac4dd22))
* **extract:** 新增公开链接与本地素材拆解命令 ([#665](https://github.com/qiaopengjun5162/moonpub/issues/665)) ([4738107](https://github.com/qiaopengjun5162/moonpub/commit/4738107f728638079765c110e2eeebaaf5ba7909))
* **extract:** 新增离线 --blueprint 做同款节拍槽位蓝图并保留字幕结束时间 ([#667](https://github.com/qiaopengjun5162/moonpub/issues/667)) ([3d2025e](https://github.com/qiaopengjun5162/moonpub/commit/3d2025e3e8bd02c18a95ee0c20093d23482fd0d5))
* **extract:** 新增离线 --check-blueprint 回填校验与 --strict 门禁 ([#668](https://github.com/qiaopengjun5162/moonpub/issues/668)) ([60e8b2d](https://github.com/qiaopengjun5162/moonpub/commit/60e8b2d6822dde09c17a90b0ec84eccadee16222))
* **extract:** 新增离线 --contact-sheet ffmpeg 关键帧拼图预览 ([#675](https://github.com/qiaopengjun5162/moonpub/issues/675)) ([e2ca6b1](https://github.com/qiaopengjun5162/moonpub/commit/e2ca6b14be642c04494dfed5b446ca459be6b3d6))
* **extract:** 新增离线 --export-brief 导出写作简报 ([#676](https://github.com/qiaopengjun5162/moonpub/issues/676)) ([cc4c2c4](https://github.com/qiaopengjun5162/moonpub/commit/cc4c2c46388345a7a402627ea1745687e4910b86))
* **extract:** 新增离线 --export-cards 将校验通过的蓝图槽位导出为 cards 输入稿 ([#670](https://github.com/qiaopengjun5162/moonpub/issues/670)) ([7954abc](https://github.com/qiaopengjun5162/moonpub/commit/7954abcde805f5fefb59555043e807e356300b27))
* **factseal:** 吸收 factseal 可信闸门（回执封签/台账链/策略/护栏/脱敏/承诺台账） ([#539](https://github.com/qiaopengjun5162/moonpub/issues/539)) ([9188f4a](https://github.com/qiaopengjun5162/moonpub/commit/9188f4acc6c1cd3a9d29b364cd3555c3e5a84681))
* **feedback:** lesson 独立记录发布过程经验并回流 brief ([#693](https://github.com/qiaopengjun5162/moonpub/issues/693)) ([b692ebb](https://github.com/qiaopengjun5162/moonpub/commit/b692ebb2ca4bf8ae197d155c1180c1614b28a968))
* **feedback:** 补上发布复盘闭环——xhs 指标自动同步与 7/30 天增长 ([#528](https://github.com/qiaopengjun5162/moonpub/issues/528)) ([75fe8a5](https://github.com/qiaopengjun5162/moonpub/commit/75fe8a53ba655b13edd8f1215fed744cb45eb429))
* **fetch:** 支持公开网页文章离线正文提取（clean-room 吸收 PostBot 阅读器思路） ([#685](https://github.com/qiaopengjun5162/moonpub/issues/685)) ([a9583b1](https://github.com/qiaopengjun5162/moonpub/commit/a9583b187a94cfb9126daa9aa98f78ced89112de))
* **guard:** MCP guard 工具支持 op 发布操作判定 ([#630](https://github.com/qiaopengjun5162/moonpub/issues/630)) ([1b9c75e](https://github.com/qiaopengjun5162/moonpub/commit/1b9c75eef6854cf19734462f48b33b1081af1854))
* **guard:** moonpub-guard op 子命令接入 allowed_ops 与 amount_cap ([#626](https://github.com/qiaopengjun5162/moonpub/issues/626)) ([e03bc19](https://github.com/qiaopengjun5162/moonpub/commit/e03bc199d819bfcbc3fba51ad9b133738d37d608))
* **guard:** moonpub-guard 接入 policy tighten 与 policy status ([#649](https://github.com/qiaopengjun5162/moonpub/issues/649)) ([e96e1f0](https://github.com/qiaopengjun5162/moonpub/commit/e96e1f02d463d1b21d2f1c9ea44bcb3fb0f95ed0))
* **guard:** 不变量检查显式诊断重复 id 并补 manual 剩余额度 ([#674](https://github.com/qiaopengjun5162/moonpub/issues/674)) ([66ed0b9](https://github.com/qiaopengjun5162/moonpub/commit/66ed0b926f5cc9e419fc4e6e37de48b69d2c3685))
* **guard:** 声明式策略接入 moonpub-guard 与 MCP guard ([#624](https://github.com/qiaopengjun5162/moonpub/issues/624)) ([a51e547](https://github.com/qiaopengjun5162/moonpub/commit/a51e5477b9eee5181672b349b2e353b2dfb6410c))
* **hygiene:** repo-hygiene --apply 幂等补全 ignore 与 check-ignore 正反样例（obsidian 规格 M3） ([#618](https://github.com/qiaopengjun5162/moonpub/issues/618)) ([144a6b7](https://github.com/qiaopengjun5162/moonpub/commit/144a6b7d1e190177e0a217b76100341d4aed3009))
* **hygiene:** repo-hygiene 整合检查 plugin/snapshot/duplicates/branch 与 --check/--vault（obsidian 规格 M4） ([#620](https://github.com/qiaopengjun5162/moonpub/issues/620)) ([570a7b3](https://github.com/qiaopengjun5162/moonpub/commit/570a7b331ce6126163ecb6bda07646cb41c37a90))
* **hygiene:** 体检快照预演与 --apply-snapshot 显式写入（obsidian 规格 M5） ([#623](https://github.com/qiaopengjun5162/moonpub/issues/623)) ([1e22f5f](https://github.com/qiaopengjun5162/moonpub/commit/1e22f5f21b947c49de585bc6d405868c36c2cc8c))
* **hygiene:** 新增未提交项分类库与只读 repo-hygiene CLI（obsidian 规格 M2） ([#617](https://github.com/qiaopengjun5162/moonpub/issues/617)) ([cb870e3](https://github.com/qiaopengjun5162/moonpub/commit/cb870e37943276283c3e67681543ed79f38ce817))
* **image:** 上传前预压接进 B 站打包/上传与视频号打包，超限图不再撞 413 ([#771](https://github.com/qiaopengjun5162/moonpub/issues/771)) ([2ed20df](https://github.com/qiaopengjun5162/moonpub/commit/2ed20df8446a1f75716e6c6f05bd7c3510a42fa2))
* **knowledge:** M0 骨架——archive/retention/loop 三命令注册与空报告 ([#607](https://github.com/qiaopengjun5162/moonpub/issues/607)) ([8270661](https://github.com/qiaopengjun5162/moonpub/commit/82706615973db963e13b395e0f940b6f28750198))
* **knowledge:** M1 归档衔接——archive plan/apply/verify ([#608](https://github.com/qiaopengjun5162/moonpub/issues/608)) ([becc0ec](https://github.com/qiaopengjun5162/moonpub/commit/becc0ec88979c71a0d25661eb1462344564f7ad6))
* **knowledge:** M2 存档分级——retention scan/apply ([#609](https://github.com/qiaopengjun5162/moonpub/issues/609)) ([9e57be1](https://github.com/qiaopengjun5162/moonpub/commit/9e57be10e4da4afd07f2670dcfcd3b44890d097b))
* **knowledge:** M3 闭环——loop status/review/advice ([#610](https://github.com/qiaopengjun5162/moonpub/issues/610)) ([7c7b6b2](https://github.com/qiaopengjun5162/moonpub/commit/7c7b6b23ae69b745ee5e4dac8c62e6e98224051b))
* **knowledge:** M4 三方契约与插件只读入口 ([#611](https://github.com/qiaopengjun5162/moonpub/issues/611)) ([53e90ce](https://github.com/qiaopengjun5162/moonpub/commit/53e90cedf5147c2894b190700b40664ed2866695))
* **kuaishou:** add browser fill lane and publish-all package gate ([#452](https://github.com/qiaopengjun5162/moonpub/issues/452)) ([447c6af](https://github.com/qiaopengjun5162/moonpub/commit/447c6af0b95991b6c9340835f9aba04a5bc36aa0))
* **kuaishou:** calibrate live image-text publish and add content-aware music/hotspot settings ([#462](https://github.com/qiaopengjun5162/moonpub/issues/462)) ([eaa76cd](https://github.com/qiaopengjun5162/moonpub/commit/eaa76cd74b7279ab43b9ad91d5979c118a6c2346))
* **kuaishou:** 新增离线合规包生成器，不登录不上传不发布 ([#394](https://github.com/qiaopengjun5162/moonpub/issues/394)) ([24ad3a8](https://github.com/qiaopengjun5162/moonpub/commit/24ad3a8f389496064485e776f8397e494a710ef8))
* **mcp:** replace the fastmcp server with a zero-dependency Rust bin ([dd77dd6](https://github.com/qiaopengjun5162/moonpub/commit/dd77dd65e9270924e60c0433045c61980720af34))
* MCP审批台账校验（hints不是权限，批准行才能连接） ([#749](https://github.com/qiaopengjun5162/moonpub/issues/749)) ([86c87b9](https://github.com/qiaopengjun5162/moonpub/commit/86c87b95cb623ead40fe7f545b2cab6337dadc0d))
* **mcp:** 新增 mcp-config 命令并把 moonpub-mcp 工具面扩到 30 个 ([#550](https://github.com/qiaopengjun5162/moonpub/issues/550)) ([851e7cb](https://github.com/qiaopengjun5162/moonpub/commit/851e7cb8a59708ab5d0968c421479940ea0fe8a3))
* **mcp:** 知识闭环只读入口 loop_status 与 loop_review ([#622](https://github.com/qiaopengjun5162/moonpub/issues/622)) ([5d9a82a](https://github.com/qiaopengjun5162/moonpub/commit/5d9a82a475d0621fe21450f76c4d2891fe451c34))
* **model-escalation-gate:** 模型升级长度门规格与校验（Chime 吸收） ([823f0d5](https://github.com/qiaopengjun5162/moonpub/commit/823f0d5d1f9cff98c8f9d9e91dfc0950a5dfadba))
* **one-source:** Rust brief validation, drop validate.py (python-free guard) ([4d4d919](https://github.com/qiaopengjun5162/moonpub/commit/4d4d91909e3286c0e5861b581728dedc52db4fad))
* **package-all:** build four offline platform packages from one article ([#457](https://github.com/qiaopengjun5162/moonpub/issues/457)) ([c36e45e](https://github.com/qiaopengjun5162/moonpub/commit/c36e45ee0069622e72fe4fd0e2c4377a994d3389))
* **package-all:** 下一步预演命令改用 --material &lt;out&gt; 取代手抄五个离线包路径 ([#588](https://github.com/qiaopengjun5162/moonpub/issues/588)) ([5f4b6d2](https://github.com/qiaopengjun5162/moonpub/commit/5f4b6d2f140e931943083c7ae390505b6787109e))
* platform doctor 只报缺项不打印凭据 ([#738](https://github.com/qiaopengjun5162/moonpub/issues/738)) ([2e7e780](https://github.com/qiaopengjun5162/moonpub/commit/2e7e7806833d5c528be5bc3de9cc1ecb1e47d4ce))
* **plugin:** 命令面板新增「生成五平台离线包」并展示 publish-all --material 预演命令 ([#590](https://github.com/qiaopengjun5162/moonpub/issues/590)) ([7a269af](https://github.com/qiaopengjun5162/moonpub/commit/7a269affe8e464bb36e748e3c44f63692edfa2e2))
* **precheck:** pitfall gates pure validators — tags separator + inducement precheck (cloud pilot) ([#754](https://github.com/qiaopengjun5162/moonpub/issues/754)) ([e28147b](https://github.com/qiaopengjun5162/moonpub/commit/e28147b57a0f8d025fde772c7ef78794c1f0d8a0))
* **preflight:** `--links` 外链可达性探测（默认零出站、只 warn 不拦） ([#375](https://github.com/qiaopengjun5162/moonpub/issues/375)) ([8ee65ed](https://github.com/qiaopengjun5162/moonpub/commit/8ee65edae1f9271293f0e9101b1ccbd384131d80))
* **provenance:** attach minimal Inbox processing metadata to generated drafts ([#688](https://github.com/qiaopengjun5162/moonpub/issues/688)) ([424aaa2](https://github.com/qiaopengjun5162/moonpub/commit/424aaa2ed77745dfc1f430fd090075c39eb3dae0))
* publish operation guard (retry same operation id) ([#732](https://github.com/qiaopengjun5162/moonpub/issues/732)) ([a090d98](https://github.com/qiaopengjun5162/moonpub/commit/a090d98a1117f7317e1aa13d736ef55bdcf5e377))
* **publish-all:** add --douyin-confirm-publish to publish on Douyin ([#447](https://github.com/qiaopengjun5162/moonpub/issues/447)) ([57a5a38](https://github.com/qiaopengjun5162/moonpub/commit/57a5a38254bcc1264504149196a305efa2e20d13))
* **publish-all:** add --kuaishou-confirm-publish to publish on Kuaishou ([#455](https://github.com/qiaopengjun5162/moonpub/issues/455)) ([7aeecc0](https://github.com/qiaopengjun5162/moonpub/commit/7aeecc0a8744906bbfe0d7cdaeb0065cd4987dfc))
* **publish:** dual-channel plan validation (minigame skill absorption) ([5b9c03c](https://github.com/qiaopengjun5162/moonpub/commit/5b9c03c07160e9b8c5d79dc78a7eb32d879b5a24))
* **publish:** dual-channel plan validation from minigame skill absorption ([2161215](https://github.com/qiaopengjun5162/moonpub/commit/21612151e812c884b06346f7c7b8aca2dfb0a49e))
* **publish:** split publish-all planning into a pure plan step and add --explain ([#461](https://github.com/qiaopengjun5162/moonpub/issues/461)) ([742bb10](https://github.com/qiaopengjun5162/moonpub/commit/742bb10458094670ff22f55d4ff77743af50444c))
* **publish:** unify cross-platform publish ledger with publish-status and publish-all ([#424](https://github.com/qiaopengjun5162/moonpub/issues/424)) ([0cdb863](https://github.com/qiaopengjun5162/moonpub/commit/0cdb863770dba4f6b981e598dc07d9314458abd1))
* **publish:** 统一发布物料推导并把 xhs-longform/douyin-article/twitter 接入 publish-all ([#585](https://github.com/qiaopengjun5162/moonpub/issues/585)) ([4e08c1d](https://github.com/qiaopengjun5162/moonpub/commit/4e08c1dd8abbf8742b16e272f2289ca3c6882d3f))
* **quote:** 一张封面图 + 一句原文就够（--cover / --title / --heading / --subheading） ([#368](https://github.com/qiaopengjun5162/moonpub/issues/368)) ([a290624](https://github.com/qiaopengjun5162/moonpub/commit/a290624418b22fc1b37ac0047fe793e8284c4ad3))
* **quote:** 把参考号的引文版式固化成 `layout: quote` ([#364](https://github.com/qiaopengjun5162/moonpub/issues/364)) ([7f1fbc5](https://github.com/qiaopengjun5162/moonpub/commit/7f1fbc5bcf09596484bbfffd2891eebddef6c717))
* **radar:** add read-only local candidate digest ([#689](https://github.com/qiaopengjun5162/moonpub/issues/689)) ([2b3d714](https://github.com/qiaopengjun5162/moonpub/commit/2b3d714d85b6146b9930b8bea91f0cd7e1d248a6))
* **radar:** radar suggest 引用历史反馈与复盘作为选题依据 ([#615](https://github.com/qiaopengjun5162/moonpub/issues/615)) ([2ff0694](https://github.com/qiaopengjun5162/moonpub/commit/2ff0694467395b8aa46f6679888a000d2935b7b0))
* **radar:** read YouTube search results from the embedded ytInitialData ([660d7b0](https://github.com/qiaopengjun5162/moonpub/commit/660d7b0d8f1f8011554f8e5498f4938d29208f1d))
* **radar:** register list platforms and report HTTP status on empty scrapes ([#325](https://github.com/qiaopengjun5162/moonpub/issues/325)) ([33bd1ee](https://github.com/qiaopengjun5162/moonpub/commit/33bd1eea78437d817b19e2385ad7d3a5547dddb7))
* **radar:** rescue title readability checks and one-line title candidates ([#504](https://github.com/qiaopengjun5162/moonpub/issues/504)) ([1e0fc37](https://github.com/qiaopengjun5162/moonpub/commit/1e0fc378f814b1bde82abcbf458bb943212fb394))
* **radar:** 新增 radar velocity 增速榜并把 YouTube 播放量落成结构化 views ([3de37c7](https://github.com/qiaopengjun5162/moonpub/commit/3de37c77e1ba694e32f65dfcbbe7be76fff66bfe))
* **radar:** 新增 radar velocity 增速榜并把 YouTube 播放量落成结构化 views ([fc670ea](https://github.com/qiaopengjun5162/moonpub/commit/fc670ea89d34ab6c926c239df1143601e9f91798))
* **radar:** 新增 v2ex 与 github-search 两个读取入口 ([340c9e3](https://github.com/qiaopengjun5162/moonpub/commit/340c9e3a55048e88df54e4193d0bc16325f61162))
* **radar:** 新增 v2ex 与 github-search 两个读取入口 ([1f749b6](https://github.com/qiaopengjun5162/moonpub/commit/1f749b65e195d18e0b2e2467903adf8bfbfc1462))
* **radar:** 新增低粉爆文对标排名 lowfans ([#683](https://github.com/qiaopengjun5162/moonpub/issues/683)) ([0030c78](https://github.com/qiaopengjun5162/moonpub/commit/0030c78adb4f64420614a3188231fc2f8df17f75))
* **radar:** 选题建议输出补证据来源与风险提示 ([#681](https://github.com/qiaopengjun5162/moonpub/issues/681)) ([c314845](https://github.com/qiaopengjun5162/moonpub/commit/c314845480d7b68d1c5f5ba288de9094cfb84b6d))
* **receipt:** 立中立回执契约，把 xhs 裸 published 收成 Execution::Published（附 mutants.sh 假绿修复） ([#374](https://github.com/qiaopengjun5162/moonpub/issues/374)) ([f2e63a2](https://github.com/qiaopengjun5162/moonpub/commit/f2e63a296d74658b16e90e4fa67a453a24e275f7))
* **release:** reconcile published release assets ([#475](https://github.com/qiaopengjun5162/moonpub/issues/475)) ([ed6fe3d](https://github.com/qiaopengjun5162/moonpub/commit/ed6fe3df1866e6c0897f013a13c3c8ed3fc3aa28))
* **release:** 归档打包 moonpub-guard 与 moonpub-mcp ([#547](https://github.com/qiaopengjun5162/moonpub/issues/547)) ([8f7ceec](https://github.com/qiaopengjun5162/moonpub/commit/8f7ceec66825942e53668a6346acdbeecdc830c0))
* **security-patch:** 安全修复单独小版规格与校验（agentsmith 吸收） ([3acf97b](https://github.com/qiaopengjun5162/moonpub/commit/3acf97b8822e96674efd2ae154e41c1c75228dba))
* **security-patch:** 安全修复单独小版规格与校验（agentsmith 吸收） ([3136266](https://github.com/qiaopengjun5162/moonpub/commit/313626650805bc326432cf92f7854ade1a964125))
* Spec converge 对账规格与校验（吸收 Spec Kit converge 形状） ([#729](https://github.com/qiaopengjun5162/moonpub/issues/729)) ([44611aa](https://github.com/qiaopengjun5162/moonpub/commit/44611aa910a1b1a0919fdac1f9c5a6f2a5f549d8))
* **spec:** --advice 扩展验收强键优先、占位符残留与风险节空壳 ([#589](https://github.com/qiaopengjun5162/moonpub/issues/589)) ([c171d26](https://github.com/qiaopengjun5162/moonpub/commit/c171d2618868835ab89a615fdbdf10352fc95dbf))
* **spec:** spec-lint 路径存在性核验与不阻断质量提示 ([#577](https://github.com/qiaopengjun5162/moonpub/issues/577)) ([7349681](https://github.com/qiaopengjun5162/moonpub/commit/73496813150074abcad8d3396a0285124204a46b))
* **spec:** 吸收规范驱动幻灯片并落地规格最低结构门禁 ([#555](https://github.com/qiaopengjun5162/moonpub/issues/555)) ([de90c04](https://github.com/qiaopengjun5162/moonpub/commit/de90c04048a0ec0c1ed4cca320bc4b0f1b0b9cfa))
* **spec:** 规格最低结构门禁切到 --strict 并由接线守卫钉住 ([#562](https://github.com/qiaopengjun5162/moonpub/issues/562)) ([aa4ef8c](https://github.com/qiaopengjun5162/moonpub/commit/aa4ef8c4e8eef2391efad6110579b3722ac3737f))
* **suggest:** add reviewable AI suggestion diff and confirm-to-apply path ([#687](https://github.com/qiaopengjun5162/moonpub/issues/687)) ([442ac3c](https://github.com/qiaopengjun5162/moonpub/commit/442ac3ca34e07e0dbc112fa141a925e0123c1d35))
* **sync:** local sync engine model validation (PostBot absorption) ([a0b566b](https://github.com/qiaopengjun5162/moonpub/commit/a0b566b430a7834f73fdfeaec284ab85123596bd))
* **sync:** reject debugger/all-sites adapter permissions ([ba384ae](https://github.com/qiaopengjun5162/moonpub/commit/ba384aeb5d8fd3348b9ed25584d93cf1775cb6ac))
* **sync:** 本地同步引擎模型校验（吸收 PostBot） ([a33041c](https://github.com/qiaopengjun5162/moonpub/commit/a33041c0fd0a76e3765b9d55e612f078cfab1d0b))
* **tooling:** 清零 Python 脚本并把对账工具迁到 Rust ([#524](https://github.com/qiaopengjun5162/moonpub/issues/524)) ([861a009](https://github.com/qiaopengjun5162/moonpub/commit/861a0097db711eef3fa390123b533189068e1358))
* **tools:** 新增 landed-check 分支落地判据（三向 blob 比对，squash 后仍可判） ([#381](https://github.com/qiaopengjun5162/moonpub/issues/381)) ([7079eeb](https://github.com/qiaopengjun5162/moonpub/commit/7079eeb7a664d5543e4ba9c98df6629b2b5672ce))
* **tutorial:** 吸收《图文教程制作指南》——tutorial_lint 检查 + 教程骨架 + AI 提示 ([#574](https://github.com/qiaopengjun5162/moonpub/issues/574)) ([07eb85a](https://github.com/qiaopengjun5162/moonpub/commit/07eb85a51ce8120ef219f79b710402101b50f7fd))
* **twitter:** add X compose lane and xhs video notes ([#513](https://github.com/qiaopengjun5162/moonpub/issues/513)) ([e8ca859](https://github.com/qiaopengjun5162/moonpub/commit/e8ca859ac504a0b68c213f7e951fc664c5127cc1))
* **twitter:** 广告法高危词在 X（推特）发布前硬拒并重扫文案 ([#640](https://github.com/qiaopengjun5162/moonpub/issues/640)) ([6290e30](https://github.com/qiaopengjun5162/moonpub/commit/6290e30ebad07ae39a58bcce1d8d07da42f1b79f))
* **wechat-image:** add newspic preview/publish automation with full pre-publish settings ([#473](https://github.com/qiaopengjun5162/moonpub/issues/473)) ([1673eb8](https://github.com/qiaopengjun5162/moonpub/commit/1673eb81da4e945b6d15ca3bdb41c17f0a32705a))
* **wechat-image:** guard newspic publish with preview receipts and add inspect command ([#474](https://github.com/qiaopengjun5162/moonpub/issues/474)) ([83dbe76](https://github.com/qiaopengjun5162/moonpub/commit/83dbe769739a09e8e18c5e90b709d39c458689d0))
* **wechat-image:** 一条命令把本地图片发成公众号贴图消息 ([#402](https://github.com/qiaopengjun5162/moonpub/issues/402)) ([5820a00](https://github.com/qiaopengjun5162/moonpub/commit/5820a001b89563ab90a0f9b35b536f01faab2542))
* **wechat-image:** 离线 dry-run 预演闸门 ([d96ddcf](https://github.com/qiaopengjun5162/moonpub/commit/d96ddcfab0d267c9f17f1aea414833a1481894b4))
* **wechat-image:** 离线 dry-run 预演闸门 ([f89c8aa](https://github.com/qiaopengjun5162/moonpub/commit/f89c8aa282788ccc237d5db295202a8832c4ede0))
* **wechat-image:** 贴图车道 --ai 声明门禁与 publish-tupian AI 侧车硬拒 ([#664](https://github.com/qiaopengjun5162/moonpub/issues/664)) ([dfd3329](https://github.com/qiaopengjun5162/moonpub/commit/dfd33298740d03ad3da441cb3194af31076a3d0f))
* **wechat:** 公众号文章车道消费 frontmatter AI 声明，自动群发前硬拒 ([#657](https://github.com/qiaopengjun5162/moonpub/issues/657)) ([f93e890](https://github.com/qiaopengjun5162/moonpub/commit/f93e890f065d0849f99ac7f3f15aa76832812893))
* **wechat:** 广告法高危词在公众号群发/贴图发表前硬拒并重扫文案 ([#636](https://github.com/qiaopengjun5162/moonpub/issues/636)) ([c3219c8](https://github.com/qiaopengjun5162/moonpub/commit/c3219c8d2ff0c2a88e019aae5fb37d007cc23c8d))
* **wechat:** 微信 IP 白名单 Phase 1 落地与退化入口 ([#533](https://github.com/qiaopengjun5162/moonpub/issues/533)) ([8b58f2a](https://github.com/qiaopengjun5162/moonpub/commit/8b58f2ac734e6dfce2a0f3e160721d8f876788be))
* **wechat:** 微信 IP 白名单 Phase 2 半自动浏览器辅助适配层 ([#536](https://github.com/qiaopengjun5162/moonpub/issues/536)) ([27a6861](https://github.com/qiaopengjun5162/moonpub/commit/27a686106329e6522c2f43dc57a01a1d1be061bd))
* **wiki:** add moonpub wiki import ([#369](https://github.com/qiaopengjun5162/moonpub/issues/369)) ([77c8636](https://github.com/qiaopengjun5162/moonpub/commit/77c86366d9b4f07d9ea275843e55291ef5061ccb))
* **x,youtube:** 文章车道消费 frontmatter AI 声明，自动发布前硬拒 ([#658](https://github.com/qiaopengjun5162/moonpub/issues/658)) ([5b16442](https://github.com/qiaopengjun5162/moonpub/commit/5b164428fa2eca2940f39621ae4f80453a757919))
* **xhs-longform:** 长文直发补齐 AI 生成内容声明门禁 ([#644](https://github.com/qiaopengjun5162/moonpub/issues/644)) ([67876cb](https://github.com/qiaopengjun5162/moonpub/commit/67876cb3a956496a3cc08c162f395a10517862f2))
* **xhs-skill-upload:** honor display_name/description_zh and skip cache noise ([#500](https://github.com/qiaopengjun5162/moonpub/issues/500)) ([c6d28b3](https://github.com/qiaopengjun5162/moonpub/commit/c6d28b34c059eec65ed54423213f1a2e4732234f))
* **xhs-skill:** 小红书 Skill 上传前重扫广告法高危词并在 --execute 硬拒 ([#642](https://github.com/qiaopengjun5162/moonpub/issues/642)) ([b0f43bb](https://github.com/qiaopengjun5162/moonpub/commit/b0f43bb84eeb64fd03e0e520a3952e9c9ae9bfb4))
* **xhs:** read-only account diagnosis with `xhs-analyze` ([0a1195f](https://github.com/qiaopengjun5162/moonpub/commit/0a1195f2eda97567e955f31f34755e2f39a16289))
* **xhs:** read-only search suggestions with `xhs-keywords` ([4db2bbd](https://github.com/qiaopengjun5162/moonpub/commit/4db2bbdb2d149218d52a16a440b7bcc8bd7606ea))
* **xhs:** read-only search suggestions with `xhs-keywords` ([d8b7305](https://github.com/qiaopengjun5162/moonpub/commit/d8b7305ef9cbee2f23d857855b8feb71ca9acdc6))
* **xhs:** surface copy_risk in the package checks without blocking ([cd9d30b](https://github.com/qiaopengjun5162/moonpub/commit/cd9d30b5d01b0c209d44d4458ead6e2272874f99))
* **xhs:** upload Agent Skills to Xiaohongshu RedSkill ([#494](https://github.com/qiaopengjun5162/moonpub/issues/494)) ([b72a7b2](https://github.com/qiaopengjun5162/moonpub/commit/b72a7b28add56fc912730b31999cb803a3275155))
* **xhs:** xhs-keywords 给每个下拉词打本地意图标签 ([008725c](https://github.com/qiaopengjun5162/moonpub/commit/008725cc9b9aa655fcdb659ba09012ebab4d9e1d))
* **xhs:** xhs-keywords 给每个下拉词打本地意图标签 ([fe3c2de](https://github.com/qiaopengjun5162/moonpub/commit/fe3c2de143307a245ac21633640d0255d6adb8b3))
* **xhs:** 发布前独立重扫 note.md 并去重合并高危词命中 ([#631](https://github.com/qiaopengjun5162/moonpub/issues/631)) ([d94d4e3](https://github.com/qiaopengjun5162/moonpub/commit/d94d4e340fcec3981443f74a20dd843a00b90bd3))
* **xhs:** 图文包与 package-all 继承文章 frontmatter 的 ai_generated 声明 ([#646](https://github.com/qiaopengjun5162/moonpub/issues/646)) ([b17a7f5](https://github.com/qiaopengjun5162/moonpub/commit/b17a7f5c1249e59ca3a07317fa79d9dab2bbdd97))
* **xhs:** 小红书写长文补齐站外导流与联系方式硬拒 ([#647](https://github.com/qiaopengjun5162/moonpub/issues/647)) ([6341c73](https://github.com/qiaopengjun5162/moonpub/commit/6341c7328861ea20e01b3e3763b046038a6cead7))
* **xhs:** 广告法高危词命中在 xhs-publish --execute 前硬拒 ([#629](https://github.com/qiaopengjun5162/moonpub/issues/629)) ([a5224b8](https://github.com/qiaopengjun5162/moonpub/commit/a5224b8b86bb93c1140f3f4275d08ef9a9050c8c))
* **xhs:** 广告法高危词在小红书长文发布前硬拒并重扫文案 ([#639](https://github.com/qiaopengjun5162/moonpub/issues/639)) ([a8f2ee3](https://github.com/qiaopengjun5162/moonpub/commit/a8f2ee328cd96638cb03a331009f205b7f362dcd))
* **xhs:** 抽共享导流红线模块，RedSkill 上传补站外导流与联系方式硬拒 ([#661](https://github.com/qiaopengjun5162/moonpub/issues/661)) ([cbe8081](https://github.com/qiaopengjun5162/moonpub/commit/cbe8081c4ff7b43123943484296d558466c75512))
* **xhs:** 标记 AI 生成内容包并拒绝 xhs-publish --execute ([#628](https://github.com/qiaopengjun5162/moonpub/issues/628)) ([404682e](https://github.com/qiaopengjun5162/moonpub/commit/404682ec29010c600a98ca6467be816c5be921c6))
* YouTube search in radar and read-only xhs-analyze ([ab55032](https://github.com/qiaopengjun5162/moonpub/commit/ab5503283b1ee0bb4dd991e5fef630c2e307a17f))
* **youtube:** 两条发布车道 — 有 OAuth 走 Data API v3，缺凭据落 Studio 自动化（默认不发布） ([#405](https://github.com/qiaopengjun5162/moonpub/issues/405)) ([d428990](https://github.com/qiaopengjun5162/moonpub/commit/d42899031a5e113c6f8224e264eb92b0427ec38e))
* **youtube:** 广告法高危词在 YouTube 上传前硬拒并重扫文案 ([#641](https://github.com/qiaopengjun5162/moonpub/issues/641)) ([19b600b](https://github.com/qiaopengjun5162/moonpub/commit/19b600bceb711478afe660ca6444917c0c3f73e3))
* 出站链路脱敏与 bili 轮落地，附 invariants 重编号和变异排除第四次重钉 ([#372](https://github.com/qiaopengjun5162/moonpub/issues/372)) ([36e15df](https://github.com/qiaopengjun5162/moonpub/commit/36e15dff58a7bc7bca2b71bbad5fcc3fac033585))
* 函数契约 requires/ensures/信任假设校验 ([#745](https://github.com/qiaopengjun5162/moonpub/issues/745)) ([ec72aa4](https://github.com/qiaopengjun5162/moonpub/commit/ec72aa44e314b14ac9745a1d1bb6916f00cfadc4))
* 协议底座统一 + 发布实时进度(schema/next/capabilities/progress/flow-ledger) ([#516](https://github.com/qiaopengjun5162/moonpub/issues/516)) ([134a3aa](https://github.com/qiaopengjun5162/moonpub/commit/134a3aae983b3bad7279b5f6d6f64b95103b6764))
* 发布事后对账回查平台现状（吸收 outcome-audit） ([#730](https://github.com/qiaopengjun5162/moonpub/issues/730)) ([a5a49a3](https://github.com/qiaopengjun5162/moonpub/commit/a5a49a3865b565f07eae2fc6cb3ce5b1b33fcf92))
* 发布确认批准过期作废规格与校验（移植 veriDSH） ([#721](https://github.com/qiaopengjun5162/moonpub/issues/721)) ([268e68d](https://github.com/qiaopengjun5162/moonpub/commit/268e68d9b22b68d13c78684da92e7be2cb26766a))
* 发版三方签字与剩余缺陷公示 ([#741](https://github.com/qiaopengjun5162/moonpub/issues/741)) ([4b291d6](https://github.com/qiaopengjun5162/moonpub/commit/4b291d652f8ef6a960a21d84da99b5b35b2d8bda))
* 回执字段词表与演进校验（吸收 weaver/semantic-conventions 形状） ([#734](https://github.com/qiaopengjun5162/moonpub/issues/734)) ([01262c5](https://github.com/qiaopengjun5162/moonpub/commit/01262c55bf96d3d8169c920607ef426840815f60))
* 外部 MCP 离线沙箱预览校验 ([#746](https://github.com/qiaopengjun5162/moonpub/issues/746)) ([5e26d69](https://github.com/qiaopengjun5162/moonpub/commit/5e26d69813dcf553562440a180778f32cb633679))
* 外部 skill/MCP 安装前扫描校验 ([#742](https://github.com/qiaopengjun5162/moonpub/issues/742)) ([98da3ef](https://github.com/qiaopengjun5162/moonpub/commit/98da3efaf625a40ef4cc0379287470c5522b8d98))
* 局部返工只重做出错片段与 style skill 偏好（移植 Dent） ([#723](https://github.com/qiaopengjun5162/moonpub/issues/723)) ([cf2deda](https://github.com/qiaopengjun5162/moonpub/commit/cf2dedaf1a2382d1706ea1246c3bb275988ba875))
* 平台适配器契约纯校验（吸收 embedded-hal trait 收敛形状） ([#733](https://github.com/qiaopengjun5162/moonpub/issues/733)) ([8839b2e](https://github.com/qiaopengjun5162/moonpub/commit/8839b2e032fc45fd3007ff2284d6c0922540b385))
* 微信公众号真人发布边界规格与校验 ([#728](https://github.com/qiaopengjun5162/moonpub/issues/728)) ([bc3b2f7](https://github.com/qiaopengjun5162/moonpub/commit/bc3b2f7633b2217e13f758d5ffc47d5ac549d0f1))
* 文件权限分级校验（产物0644/凭据0600） ([#748](https://github.com/qiaopengjun5162/moonpub/issues/748)) ([5045ed0](https://github.com/qiaopengjun5162/moonpub/commit/5045ed098900fb1b739d9ac04db4ce95ebe78aff))
* 无效检查审计校验（防不住任何东西的检查待审计/具名删除） ([#751](https://github.com/qiaopengjun5162/moonpub/issues/751)) ([9786b69](https://github.com/qiaopengjun5162/moonpub/commit/9786b698757ead4eec68dd7637602a294dd392d1))
* 日志入库前脱敏与只读key分权校验 ([#747](https://github.com/qiaopengjun5162/moonpub/issues/747)) ([c711a13](https://github.com/qiaopengjun5162/moonpub/commit/c711a13472de5dcfa9cd7bb3042da3b243865ab2))
* 服务下线导出闸门校验（浏览器/API截止分开记，未导齐不宣称迁移） ([#750](https://github.com/qiaopengjun5162/moonpub/issues/750)) ([b3f1de1](https://github.com/qiaopengjun5162/moonpub/commit/b3f1de1cabbf9178859bec91fb34d82d7d885c82))
* 模型升级长度门规格与校验（吸收 Chime 长度门） ([6ef0d19](https://github.com/qiaopengjun5162/moonpub/commit/6ef0d19f4b52548d43fbbe482701353ebca59259))
* 溯源保留硬拒规格与校验（移植加州溯源保留） ([#726](https://github.com/qiaopengjun5162/moonpub/issues/726)) ([518e50d](https://github.com/qiaopengjun5162/moonpub/commit/518e50d88856021adf18f3946061c484abc2dad7))
* 真发布确认 MRTR 无状态审批重试规格与校验（移植 MCP MRTR） ([#727](https://github.com/qiaopengjun5162/moonpub/issues/727)) ([2a03253](https://github.com/qiaopengjun5162/moonpub/commit/2a03253023fd62a581e2febb8cbf772e26e44090))
* 空 allowlist 三态校验 ([#743](https://github.com/qiaopengjun5162/moonpub/issues/743)) ([800abfd](https://github.com/qiaopengjun5162/moonpub/commit/800abfd7afa6263b7bdf44ec730a3a69708e3043))
* 素材级AI标识核查（图片5%/视频2秒/元数据三项） ([#737](https://github.com/qiaopengjun5162/moonpub/issues/737)) ([16ba605](https://github.com/qiaopengjun5162/moonpub/commit/16ba605b942e2f070e6051b194560ebac369b91f))
* 规则库消融复测规格与校验 ([cd1791a](https://github.com/qiaopengjun5162/moonpub/commit/cd1791a07dbe2c65e12e21e1b74a7f7385dd6272))
* 规则库消融复测规格与校验（吸收 Claude Code 砍提示词思路） ([4cf2f2b](https://github.com/qiaopengjun5162/moonpub/commit/4cf2f2b96ce968ccf621d214f153b3368c043306))
* 转码溯源 diff 四态校验，lost 硬拦换原图（移植 RenderCheck） ([#722](https://github.com/qiaopengjun5162/moonpub/issues/722)) ([ade858d](https://github.com/qiaopengjun5162/moonpub/commit/ade858d99c6c2dbe93f5c76db9b212bddd3a1305))
* 辅助模型按任务分工规格与校验（吸收 DeepSeek Harness，规格先行） ([#720](https://github.com/qiaopengjun5162/moonpub/issues/720)) ([4b075af](https://github.com/qiaopengjun5162/moonpub/commit/4b075af499c3a4c5099917b75dd4ba46b544e1de))
* 采集边界，代码能力不宽于声明（吸收Anthropic防欺诈测试教训） ([#725](https://github.com/qiaopengjun5162/moonpub/issues/725)) ([df94366](https://github.com/qiaopengjun5162/moonpub/commit/df94366fd4605b8b7c61ec5441d1841c115f00dc))
* 重定向不带密钥闸门，跨主机与降级停发（吸收 rigdepot 0.2.1） ([#731](https://github.com/qiaopengjun5162/moonpub/issues/731)) ([a7213c2](https://github.com/qiaopengjun5162/moonpub/commit/a7213c2bbf15147f61b6ec4f46c507ef8dd6c4f6))


### Bug Fixes

* **agent:** launchd 下自动找到同目录 moonpub，并在 plist 写入工具 PATH ([#765](https://github.com/qiaopengjun5162/moonpub/issues/765)) ([fc3a547](https://github.com/qiaopengjun5162/moonpub/commit/fc3a5474b8a7717822fb1f367a7f796f568235bd))
* **agent:** publish-execute 不带 --explain 防确认后空转 ([#753](https://github.com/qiaopengjun5162/moonpub/issues/753)) ([3762db1](https://github.com/qiaopengjun5162/moonpub/commit/3762db138a58c6bf3c38818f4edefefbbdc02b29))
* **agent:** 移除未用导入过 clippy ([d73e59c](https://github.com/qiaopengjun5162/moonpub/commit/d73e59c7b353e20c38044137e7b5c5d1253d0477))
* **ai:** give the AI channel its own error codes and reject truncated output ([#427](https://github.com/qiaopengjun5162/moonpub/issues/427)) ([baff1b4](https://github.com/qiaopengjun5162/moonpub/commit/baff1b4c223eb9da42fa7271006b70ea87b7a27a))
* **browser:** add disable-gpu so CDP channels load in GPU-less sandboxes ([#530](https://github.com/qiaopengjun5162/moonpub/issues/530)) ([5388534](https://github.com/qiaopengjun5162/moonpub/commit/53885345a2705496b00cc2cbb21f266d4b98e288))
* **cards,xhs:** measured card fit, error attribution, xhs source dedupe and original declaration ([#414](https://github.com/qiaopengjun5162/moonpub/issues/414)) ([5336070](https://github.com/qiaopengjun5162/moonpub/commit/5336070c28733a3a12850765d52149223ecb94bd))
* **channels,kuaishou:** 视频号/快手登录态落盘 + 探针先恢复会话 ([#757](https://github.com/qiaopengjun5162/moonpub/issues/757)) ([7c65523](https://github.com/qiaopengjun5162/moonpub/commit/7c655231dca5e6023cae9633b31b37d3d2a99691))
* **channels:** 登录态确认后再报恢复成功，并回写轮换后的 cookie ([#760](https://github.com/qiaopengjun5162/moonpub/issues/760)) ([69b03ec](https://github.com/qiaopengjun5162/moonpub/commit/69b03ec2bbaaf4a24bfd659485df0f7416f91d44))
* **ci:** clear RUSTFLAGS in release-asset-smoke job ([#511](https://github.com/qiaopengjun5162/moonpub/issues/511)) ([3b0360a](https://github.com/qiaopengjun5162/moonpub/commit/3b0360a77579d04cb4616a9a1b92440d4e9dab6a))
* clippy map_unwrap_or in dual_channel ([99c1e80](https://github.com/qiaopengjun5162/moonpub/commit/99c1e8000f91a81c8a9ae66c7cf0623b5846b1b6))
* **compliance:** 五平台合规包禁词扫描补裸域名，拦下无协议头的站外导流 ([#599](https://github.com/qiaopengjun5162/moonpub/issues/599)) ([b2d55c6](https://github.com/qiaopengjun5162/moonpub/commit/b2d55c6d569959a365d427f5266cb7f20e4eb34a))
* **cover:** resolve cover thumb and orphan scan via COVER_EXTENSIONS ([570f78c](https://github.com/qiaopengjun5162/moonpub/commit/570f78c314040092170d9d6429cc47faa98c4f82))
* **cover:** 封面分类小标改由 cover_tag 控制，不写就不渲染 ([#773](https://github.com/qiaopengjun5162/moonpub/issues/773)) ([1ed0b91](https://github.com/qiaopengjun5162/moonpub/commit/1ed0b912be09f3019be31f3d90f41872a15c0d05))
* **docs:** escape raw Liquid delimiters so the pages build passes ([#486](https://github.com/qiaopengjun5162/moonpub/issues/486)) ([d0c3d36](https://github.com/qiaopengjun5162/moonpub/commit/d0c3d36864de119d134b6ec17eafbce5e029fcf3))
* **douyin:** harden publish form filling and pre-publish verification ([#480](https://github.com/qiaopengjun5162/moonpub/issues/480)) ([25c16b8](https://github.com/qiaopengjun5162/moonpub/commit/25c16b8a0ee5a06cc2a642668f7376eea5b96584))
* **douyin:** 持久化登录态并支持多账号 profile ([#755](https://github.com/qiaopengjun5162/moonpub/issues/755)) ([592efa6](https://github.com/qiaopengjun5162/moonpub/commit/592efa6f8a44ce9ce772d91f9db32628d915ea4e))
* **douyin:** 标题 20 字符上限改为硬闸（包 passed + 发布前拒绝） ([#419](https://github.com/qiaopengjun5162/moonpub/issues/419)) ([4975cf9](https://github.com/qiaopengjun5162/moonpub/commit/4975cf9d72aeba84506e29cefebe9215dc0f8215))
* **errors:** 拆分非微信平台的浏览器失败码，吸收黑灯软件工厂反馈原则 ([#507](https://github.com/qiaopengjun5162/moonpub/issues/507)) ([c1bb67c](https://github.com/qiaopengjun5162/moonpub/commit/c1bb67cec8a1c825c88bd176d00e5a4946426df1))
* **gates:** bind verification evidence to the commit, not the checkout ([#366](https://github.com/qiaopengjun5162/moonpub/issues/366)) ([2301b91](https://github.com/qiaopengjun5162/moonpub/commit/2301b917101f3b2f91dfd40db9dde7caf8111c6b))
* **gates:** make the registered --selftest gates actually run ([#463](https://github.com/qiaopengjun5162/moonpub/issues/463)) ([4606466](https://github.com/qiaopengjun5162/moonpub/commit/4606466a1e7cee07b2efa914f56f64c369b8b91d))
* **gates:** red-gate release PRs that list the same work twice ([#360](https://github.com/qiaopengjun5162/moonpub/issues/360)) ([7f59e4d](https://github.com/qiaopengjun5162/moonpub/commit/7f59e4d173d2dce8c593e35ae46da926b7ac3359))
* **gates:** refuse release PRs that publish nothing new ([#352](https://github.com/qiaopengjun5162/moonpub/issues/352)) ([015e8be](https://github.com/qiaopengjun5162/moonpub/commit/015e8be4782e3861059f9eeea9c9ccf1eb44d929))
* **gates:** scope release-PR content checks to changelog-visible commits ([#357](https://github.com/qiaopengjun5162/moonpub/issues/357)) ([ee7cf88](https://github.com/qiaopengjun5162/moonpub/commit/ee7cf88981bfec8d3948a83ee37a12ad3c8a36a2))
* **gates:** 登记表声称的 flag 必须是 recipe 真跑的那条（两道格式门禁原来恒真） ([#506](https://github.com/qiaopengjun5162/moonpub/issues/506)) ([35dd0df](https://github.com/qiaopengjun5162/moonpub/commit/35dd0df999168048dabeef4529d57a6300dabd6e))
* **health:** 待发判定复用生效状态并修 layout-audit 中文切片 panic ([#648](https://github.com/qiaopengjun5162/moonpub/issues/648)) ([33f18c2](https://github.com/qiaopengjun5162/moonpub/commit/33f18c2c257a684dc482453f32f1539ede29e2c7))
* **help:** rename Publish group to platform backends ([#423](https://github.com/qiaopengjun5162/moonpub/issues/423)) ([635d240](https://github.com/qiaopengjun5162/moonpub/commit/635d240fac88624c02a61742f9d2512b9266d533))
* **http:** scrub OIDC, OAuth code and S3 presign credential keys ([#451](https://github.com/qiaopengjun5162/moonpub/issues/451)) ([699d1bb](https://github.com/qiaopengjun5162/moonpub/commit/699d1bb5c458ef0e7e8a65ef4126cbe6d227eed6))
* **http:** scrub percent-encoded query keys and multi-at userinfo ([#450](https://github.com/qiaopengjun5162/moonpub/issues/450)) ([34ded0d](https://github.com/qiaopengjun5162/moonpub/commit/34ded0da0c5b71e9b0aa4c65b9c91cc17be691fa))
* **humanize:** 套话直接删不换皮并补最终标点清理；新增 6 个自媒体 Skill 参考审计 ([#663](https://github.com/qiaopengjun5162/moonpub/issues/663)) ([57b2077](https://github.com/qiaopengjun5162/moonpub/commit/57b2077f859780372fef265f667e63ce0447a12d))
* **images:** 快手包改为复用 image_frame 底座，并补上「不许有第二处编码器」的机检 ([#403](https://github.com/qiaopengjun5162/moonpub/issues/403)) ([88cc037](https://github.com/qiaopengjun5162/moonpub/commit/88cc0376c7ffef6469d08777613e3510434f6dba))
* **image:** 重编码前把 EXIF Orientation 烘进像素，竖拍图不再横躺 ([#769](https://github.com/qiaopengjun5162/moonpub/issues/769)) ([44c3be9](https://github.com/qiaopengjun5162/moonpub/commit/44c3be92a0d7639152a81f25690be854cdeb0837))
* **knowledge:** 台账不可信时 retention scan 按 fail-closed 降级为待人工判定 ([#613](https://github.com/qiaopengjun5162/moonpub/issues/613)) ([a1b3b17](https://github.com/qiaopengjun5162/moonpub/commit/a1b3b1752a49a3baec36da9e44743b61d55bcaa0))
* **kuaishou:** 裸经纬度数值对命中坐标硬门 ([#413](https://github.com/qiaopengjun5162/moonpub/issues/413)) ([19f4fee](https://github.com/qiaopengjun5162/moonpub/commit/19f4fee823008aac631f2a1b7bd52263b8d3a4a7))
* **mutants:** re-pin ai.rs exclusion coordinates that drifted to zero hits ([#430](https://github.com/qiaopengjun5162/moonpub/issues/430)) ([9e59474](https://github.com/qiaopengjun5162/moonpub/commit/9e5947420ae15caf407be77449cb0258b264ba9e))
* **mutants:** re-pin drifted exclude coordinates and re-record evidence ([#336](https://github.com/qiaopengjun5162/moonpub/issues/336)) ([3a0c354](https://github.com/qiaopengjun5162/moonpub/commit/3a0c354d4e91b5b25bef864995de832b05bed415))
* **mutants:** re-pin the copy_risk exclusion coordinate drifted by [#471](https://github.com/qiaopengjun5162/moonpub/issues/471) ([#478](https://github.com/qiaopengjun5162/moonpub/issues/478)) ([b2da2ab](https://github.com/qiaopengjun5162/moonpub/commit/b2da2ab46db1959afeb9bb64776fd5d69a1cdadd))
* pre-commit自动格式化暂存文件并重新暂存 ([#752](https://github.com/qiaopengjun5162/moonpub/issues/752)) ([8118c45](https://github.com/qiaopengjun5162/moonpub/commit/8118c45f8b402c02cc56ec8bea8b09a717294236))
* **publish:** 四条包发布车道发布前重扫硬禁词防改字绕过，补强制诱导分享高危词与收款码禁词 ([#666](https://github.com/qiaopengjun5162/moonpub/issues/666)) ([20ae21e](https://github.com/qiaopengjun5162/moonpub/commit/20ae21e176bd091e5733b68fa84aaa81edbca2d4))
* **publish:** 快手描述上限改 500 并修复视频号图文真发 ([#495](https://github.com/qiaopengjun5162/moonpub/issues/495)) ([d510c55](https://github.com/qiaopengjun5162/moonpub/commit/d510c55b24789d20ca42b7ebeca2af3fe51cac5e))
* **publish:** 浏览器通道默认无头并补 --headed，preview_to 锚定 articles 根，X 发布轮询响应并补流程日志 ([#535](https://github.com/qiaopengjun5162/moonpub/issues/535)) ([18ede96](https://github.com/qiaopengjun5162/moonpub/commit/18ede96ede39e257a15aa0902bb6dc909392b17e))
* **quote:** 引文短文补回标准结尾，只去掉入群二维码 ([#370](https://github.com/qiaopengjun5162/moonpub/issues/370)) ([0ce2494](https://github.com/qiaopengjun5162/moonpub/commit/0ce24940c70e4a7bacc0d6831e362c673810e098))
* **release:** Windows .sha256 改用小写 hex + 单行 LF ([#545](https://github.com/qiaopengjun5162/moonpub/issues/545)) ([ca31301](https://github.com/qiaopengjun5162/moonpub/commit/ca313010a3dbdaa3818908a3488abe0a3ce1c432))
* **release:** 合并发版 PR 后自动发布 draft 并触发资产构建 ([#763](https://github.com/qiaopengjun5162/moonpub/issues/763)) ([a87bd64](https://github.com/qiaopengjun5162/moonpub/commit/a87bd64ceec372d84b8452449fd499c65cd7f6d9))
* **release:** 已发布资产对账改由 release job 派发，workflow_run 不认 tag ref ([#767](https://github.com/qiaopengjun5162/moonpub/issues/767)) ([3247d68](https://github.com/qiaopengjun5162/moonpub/commit/3247d68121566f944f3641e6dbc432958300f61e))
* **render:** 浅色主题正文底色改纯白，统一正文字阶 16px ([#635](https://github.com/qiaopengjun5162/moonpub/issues/635)) ([ff6eb53](https://github.com/qiaopengjun5162/moonpub/commit/ff6eb53730decb7c17dabe63a27c68f7113d065b))
* **rescue:** merge stranded worktree fixes and tighten clean ledger ([#476](https://github.com/qiaopengjun5162/moonpub/issues/476)) ([1e13bad](https://github.com/qiaopengjun5162/moonpub/commit/1e13bad4ecda0da5f89e3699f899a108504471e8))
* **scripts:** 变异差量档按 merge-base 取，堵住静默错范围（附变异轮 7 个变异体完整取证） ([#380](https://github.com/qiaopengjun5162/moonpub/issues/380)) ([1a1f429](https://github.com/qiaopengjun5162/moonpub/commit/1a1f429d093b9ca70eb5e64f4356172eaca42b1a))
* **spec:** 结构判定再收紧——识别 setext 标题、边界正文只看围栏与行内代码外 ([#605](https://github.com/qiaopengjun5162/moonpub/issues/605)) ([9794c9e](https://github.com/qiaopengjun5162/moonpub/commit/9794c9e208fa821915343434bc4dad91f75a3f1b))
* **spec:** 结构判定收紧——H1 不充当必需节，围栏代码块不算验收条目 ([#596](https://github.com/qiaopengjun5162/moonpub/issues/596)) ([7580643](https://github.com/qiaopengjun5162/moonpub/commit/7580643ae83deb297dc70e3d9266f92896917fd7))
* **status:** 跳过 iCloud dataless 占位符并在 status/workspace/health 报告 skipped_dataless ([#616](https://github.com/qiaopengjun5162/moonpub/issues/616)) ([9de6265](https://github.com/qiaopengjun5162/moonpub/commit/9de62655a0b90176de6b8c196fd13f994082952c))
* **test:** temp_root 用 pid + 原子序号消除并行测试临时目录撞名 ([#643](https://github.com/qiaopengjun5162/moonpub/issues/643)) ([2f5b30d](https://github.com/qiaopengjun5162/moonpub/commit/2f5b30d9e8e6b3c108e5a30ca05b0f55337ee32e))
* **tooling:** parse coverage gate by Lines column header ([#679](https://github.com/qiaopengjun5162/moonpub/issues/679)) ([25d0093](https://github.com/qiaopengjun5162/moonpub/commit/25d009386a8276d747ad5a759e27797d99c1e196))
* **tooling:** warn and cap mutants parallelism above four ([#677](https://github.com/qiaopengjun5162/moonpub/issues/677)) ([bfd7d00](https://github.com/qiaopengjun5162/moonpub/commit/bfd7d004d1eaf3e349e30366f219a47b9b477b13))
* **tooling:** 排除 taplo-check 对 target 等生成目录的误扫 ([#673](https://github.com/qiaopengjun5162/moonpub/issues/673)) ([96fc5be](https://github.com/qiaopengjun5162/moonpub/commit/96fc5beb3837d98ebd02bb5be4d600d8e7fcd395))
* **tools:** make clean.toml's header count a reconciled figure, not a stale comment ([#460](https://github.com/qiaopengjun5162/moonpub/issues/460)) ([da2e149](https://github.com/qiaopengjun5162/moonpub/commit/da2e149c35aab79bdab54dee67188a583811a541))
* **twitter:** calibrate 2026 composer and CLI media parsing ([#520](https://github.com/qiaopengjun5162/moonpub/issues/520)) ([e6a4193](https://github.com/qiaopengjun5162/moonpub/commit/e6a4193fa73d5103aebff319907d1d7f41501637))
* **wechat:** reject a draft json without articles instead of panicking ([62996b7](https://github.com/qiaopengjun5162/moonpub/commit/62996b7f8a034bbc7b939e715e64aa8191fec62a))
* **xhs-skill-upload:** avoid obstructed clicks and surface dynamic toast errors ([#503](https://github.com/qiaopengjun5162/moonpub/issues/503)) ([0c61701](https://github.com/qiaopengjun5162/moonpub/commit/0c61701481aa4a96e10c85d7dcb0726bf6c1f971))
* **xhs-skill-upload:** retry login restore, wait for tags, classify failures ([#505](https://github.com/qiaopengjun5162/moonpub/issues/505)) ([52adcff](https://github.com/qiaopengjun5162/moonpub/commit/52adcffa35bbbbd81499c09e6ed22fc2f32d0a5e))
* **xhs:** exclude unchecked in original-declaration modal and click the checkbox via DOM ([#477](https://github.com/qiaopengjun5162/moonpub/issues/477)) ([2345408](https://github.com/qiaopengjun5162/moonpub/commit/2345408aacf01587183f670d38772a3b80c8d244))
* **xhs:** replay saved session when skill-hub bounces to login ([#499](https://github.com/qiaopengjun5162/moonpub/issues/499)) ([e236daf](https://github.com/qiaopengjun5162/moonpub/commit/e236daf5c8ed1d0000e4480b192c613aea3032ad))
* **xhs:** stage images in a temp dir and record CDP events while waiting for the editor ([af00640](https://github.com/qiaopengjun5162/moonpub/commit/af006400da983ab714d40acdffd01ae18f5c7507))
* **youtube:** make oauth state unique within the same clock tick ([#446](https://github.com/qiaopengjun5162/moonpub/issues/446)) ([05862d1](https://github.com/qiaopengjun5162/moonpub/commit/05862d11f009ab1161a38ac4d69ab4dd3ad6c1df))
* **youtube:** 回调监听与测试夹具 accept 后切回阻塞读（macOS 继承 O_NONBLOCK 空读） ([#619](https://github.com/qiaopengjun5162/moonpub/issues/619)) ([a574607](https://github.com/qiaopengjun5162/moonpub/commit/a5746074be90af224ac77879a2e42f01d6cb0f25))
* **youtube:** 浏览器车道补弹窗作用域与可见性回读四证，防私享草稿记已发布 ([#650](https://github.com/qiaopengjun5162/moonpub/issues/650)) ([ea64211](https://github.com/qiaopengjun5162/moonpub/commit/ea642114743d4261b44a0997218090cea632b022))


### Refactoring

* **cli:** parse_command 按域切分第一刀，cover 族收进独立函数（478→429 行） ([#406](https://github.com/qiaopengjun5162/moonpub/issues/406)) ([5885a63](https://github.com/qiaopengjun5162/moonpub/commit/5885a633c1da360270640554b80d2985ea7661be))
* **cli:** parse_command 按域切分第七刀，publish 臂收进独立函数（275→258 行） ([#441](https://github.com/qiaopengjun5162/moonpub/issues/441)) ([005a3d2](https://github.com/qiaopengjun5162/moonpub/commit/005a3d28ea83b1005e78876d5bbf41f774f29eba))
* **cli:** parse_command 按域切分第三刀，草稿链路三条 arm 收进独立函数（399→358 行） ([#420](https://github.com/qiaopengjun5162/moonpub/issues/420)) ([0fce0bd](https://github.com/qiaopengjun5162/moonpub/commit/0fce0bdbb2cbe5180e60940358f8a5114561f312))
* **cli:** parse_command 按域切分第二刀，xhs 族收进独立函数（429→386 行） ([#407](https://github.com/qiaopengjun5162/moonpub/issues/407)) ([683d5f4](https://github.com/qiaopengjun5162/moonpub/commit/683d5f41459a0d989976c0cbb49974115754d257))
* **cli:** parse_command 按域切分第五刀，init 臂收进独立函数（309→292 行） ([#432](https://github.com/qiaopengjun5162/moonpub/issues/432)) ([e379f3b](https://github.com/qiaopengjun5162/moonpub/commit/e379f3b04da8701e0180763c40c8b26483e12365))
* **cli:** parse_command 按域切分第六刀，render 臂收进独立函数（292→275 行） ([#439](https://github.com/qiaopengjun5162/moonpub/issues/439)) ([f129af9](https://github.com/qiaopengjun5162/moonpub/commit/f129af976e4e840b6c4e77fb857a1f597265d92a))
* **cli:** parse_command 按域切分第四刀，configure 族两条 arm 收进独立函数（358→309 行） ([#429](https://github.com/qiaopengjun5162/moonpub/issues/429)) ([b79326c](https://github.com/qiaopengjun5162/moonpub/commit/b79326cdc7e688df0dced47993fb9a7d790c4482))
* **cli:** 代码形态棘轮门禁 + parse_command 声明式扫描（885→467 行） ([#392](https://github.com/qiaopengjun5162/moonpub/issues/392)) ([9260037](https://github.com/qiaopengjun5162/moonpub/commit/92600376aa3d7251da3bb8e8e082cbd3822b1945))
* **copy_risk:** split mask_non_prose link-target loop behind a golden table ([#471](https://github.com/qiaopengjun5162/moonpub/issues/471)) ([694eb07](https://github.com/qiaopengjun5162/moonpub/commit/694eb07afebca6b3f051dbe3adcc6a85a4cb8b36))
* **cover:** fold art direction categories into one data table ([#448](https://github.com/qiaopengjun5162/moonpub/issues/448)) ([05d487b](https://github.com/qiaopengjun5162/moonpub/commit/05d487b578eabc98ef1723f4243acbd81a06c044))
* **dotenv:** split load_dotenv into parse/apply behind a recorded golden test ([#458](https://github.com/qiaopengjun5162/moonpub/issues/458)) ([688c8c0](https://github.com/qiaopengjun5162/moonpub/commit/688c8c0b0b7232cfee3275d82d3b37c3ee20e77d))
* **effect-log:** 拆分核对函数过 clean 棘轮并同步 main ([c036a3d](https://github.com/qiaopengjun5162/moonpub/commit/c036a3db41f02eebe5dce21438b774000f4abc40))
* **image-frame:** 把画框重编码从 xhs 抽成底座，并用 main 实测 hash 钉住对外字节 ([#396](https://github.com/qiaopengjun5162/moonpub/issues/396)) ([7dc6868](https://github.com/qiaopengjun5162/moonpub/commit/7dc6868598a73de7c2fe5b94a16909874cea340f))
* **preflight:** split extract_local_image_refs helpers behind a recorded golden table ([#466](https://github.com/qiaopengjun5162/moonpub/issues/466)) ([61ae7d4](https://github.com/qiaopengjun5162/moonpub/commit/61ae7d48ae2ccbe12aff4999c1292e4c34fc2e37))
* **radar:** extract extract_real_numbers helpers behind a recorded golden table ([#456](https://github.com/qiaopengjun5162/moonpub/issues/456)) ([27f6af9](https://github.com/qiaopengjun5162/moonpub/commit/27f6af9c139309faf1e49f5e681b698ef4b13783))
* **tooling:** migrate maintenance scripts to Rust binaries ([#669](https://github.com/qiaopengjun5162/moonpub/issues/669)) ([45eee4c](https://github.com/qiaopengjun5162/moonpub/commit/45eee4c0ffd01efe7ed383907ee811d109b36156))
* **tooling:** 抽出 src/bin 共用路径与进程辅助 ([#672](https://github.com/qiaopengjun5162/moonpub/issues/672)) ([af16c5c](https://github.com/qiaopengjun5162/moonpub/commit/af16c5c81bd7e1ff24c01d4c5c46735ce8e8d500))
* **xhs:** extract collect_hashtags behind a recorded golden table ([#454](https://github.com/qiaopengjun5162/moonpub/issues/454)) ([3dfe0e5](https://github.com/qiaopengjun5162/moonpub/commit/3dfe0e5956ab518245d51ec9d27299de432029b1))

## [0.4.82](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.81...v0.4.82) (2027-01-02)


### Features

* **copy:** 文案词表——平台禁词改写固化成可回放规则 ([#770](https://github.com/qiaopengjun5162/moonpub/issues/770)) ([1288d42](https://github.com/qiaopengjun5162/moonpub/commit/1288d42a26d68272ef13031ff7d2581ebd95f6ac))
* **image:** 上传前预压接进 B 站打包/上传与视频号打包，超限图不再撞 413 ([#771](https://github.com/qiaopengjun5162/moonpub/issues/771)) ([2ed20df](https://github.com/qiaopengjun5162/moonpub/commit/2ed20df8446a1f75716e6c6f05bd7c3510a42fa2))


### Bug Fixes

* **cover:** 封面分类小标改由 cover_tag 控制，不写就不渲染 ([#773](https://github.com/qiaopengjun5162/moonpub/issues/773)) ([1ed0b91](https://github.com/qiaopengjun5162/moonpub/commit/1ed0b912be09f3019be31f3d90f41872a15c0d05))
* **image:** 重编码前把 EXIF Orientation 烘进像素，竖拍图不再横躺 ([#769](https://github.com/qiaopengjun5162/moonpub/issues/769)) ([44c3be9](https://github.com/qiaopengjun5162/moonpub/commit/44c3be92a0d7639152a81f25690be854cdeb0837))

## [0.4.81](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.80...v0.4.81) (2027-01-01)


### Bug Fixes

* **release:** 已发布资产对账改由 release job 派发，workflow_run 不认 tag ref ([#767](https://github.com/qiaopengjun5162/moonpub/issues/767)) ([3247d68](https://github.com/qiaopengjun5162/moonpub/commit/3247d68121566f944f3641e6dbc432958300f61e))

## [0.4.80](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.79...v0.4.80) (2026-12-31)


### Features

* **channels:** --probe --headed 落到登录页时等扫码并回写 cookie ([#762](https://github.com/qiaopengjun5162/moonpub/issues/762)) ([fe40041](https://github.com/qiaopengjun5162/moonpub/commit/fe400417a53818e5f84fb455a43489bf6aed7400))
* **precheck:** pitfall gates pure validators — tags separator + inducement precheck (cloud pilot) ([#754](https://github.com/qiaopengjun5162/moonpub/issues/754)) ([e28147b](https://github.com/qiaopengjun5162/moonpub/commit/e28147b57a0f8d025fde772c7ef78794c1f0d8a0))


### Bug Fixes

* **agent:** launchd 下自动找到同目录 moonpub，并在 plist 写入工具 PATH ([#765](https://github.com/qiaopengjun5162/moonpub/issues/765)) ([fc3a547](https://github.com/qiaopengjun5162/moonpub/commit/fc3a5474b8a7717822fb1f367a7f796f568235bd))
* **channels:** 登录态确认后再报恢复成功，并回写轮换后的 cookie ([#760](https://github.com/qiaopengjun5162/moonpub/issues/760)) ([69b03ec](https://github.com/qiaopengjun5162/moonpub/commit/69b03ec2bbaaf4a24bfd659485df0f7416f91d44))
* **release:** 合并发版 PR 后自动发布 draft 并触发资产构建 ([#763](https://github.com/qiaopengjun5162/moonpub/issues/763)) ([a87bd64](https://github.com/qiaopengjun5162/moonpub/commit/a87bd64ceec372d84b8452449fd499c65cd7f6d9))

## [0.4.79](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.78...v0.4.79) (2026-12-30)


### Features

* **adapters:** 存量平台适配器描述符与 L0-L3 暂定定级 ([#702](https://github.com/qiaopengjun5162/moonpub/issues/702)) ([857d805](https://github.com/qiaopengjun5162/moonpub/commit/857d805209657c2ddba33d6b14bd7359975c3985))
* **agent:** 文件收件箱本地执行桥与开发发布拓扑 ([ecdaf7b](https://github.com/qiaopengjun5162/moonpub/commit/ecdaf7bd0dfbd2f83779898e7874d986a31cd688))
* **agent:** 文件收件箱本地执行桥与开发发布拓扑 ([0d39d08](https://github.com/qiaopengjun5162/moonpub/commit/0d39d08a0ae7bb22f4700e34560705d762bf1cc2))
* **ai-label:** AI标识按文案/图片/音频/视频四环节拆分记录 ([#736](https://github.com/qiaopengjun5162/moonpub/issues/736)) ([a07a046](https://github.com/qiaopengjun5162/moonpub/commit/a07a046be2031cb8e333e378810afedd143fb737))
* AI标识逐平台闸门与限流恢复（吸收Meta未标识规则） ([#724](https://github.com/qiaopengjun5162/moonpub/issues/724)) ([0bbb31f](https://github.com/qiaopengjun5162/moonpub/commit/0bbb31f595b4df30313612368d271c5b0690af90))
* AI标识逐平台闸门与限流恢复规格与校验（吸收Meta未标识规则） ([382b20b](https://github.com/qiaopengjun5162/moonpub/commit/382b20b79367870d0550156154e1dad527a62567))
* CLI 输出契约增量（吸收 quicknode qn 退出码5/非TTY自动JSON/分流） ([#735](https://github.com/qiaopengjun5162/moonpub/issues/735)) ([46fe3c8](https://github.com/qiaopengjun5162/moonpub/commit/46fe3c80ca5b67cc2dbb2cd076c32e730bb14250))
* **compliance:** 公众号发布路径接 AI 标识硬拦截 ([#700](https://github.com/qiaopengjun5162/moonpub/issues/700)) ([f9facd2](https://github.com/qiaopengjun5162/moonpub/commit/f9facd2cf5d6845e002cbdf95818cd30569b9b49))
* **contract:** Agent-first CLI 契约校验（吸收 catbus 统一语法） ([c8ec2eb](https://github.com/qiaopengjun5162/moonpub/commit/c8ec2eb448487eb0c8311b968c0d7e682f4af4e4))
* **contract:** Agent-first CLI 契约校验（吸收 catbus 统一语法） ([07a5b57](https://github.com/qiaopengjun5162/moonpub/commit/07a5b57678f331472f863fd3ffe465745d0c2021))
* **dedup:** vkh 发布前查重闸门规格与模块（阶段1） ([8c4d239](https://github.com/qiaopengjun5162/moonpub/commit/8c4d239c8481956fc2fe36624005d8d73928b009))
* **dedup:** vkh 发布前查重闸门规格与模块（阶段1） ([7757fa9](https://github.com/qiaopengjun5162/moonpub/commit/7757fa95138ca45632b450c805566d67efe2c57b))
* **dedup:** vkh 查重闸门接进 dry-run 路径（阶段2） ([206e961](https://github.com/qiaopengjun5162/moonpub/commit/206e961f366d895bdce825cc82b440574d6ce068))
* **dedup:** vkh 查重闸门接进 dry-run 路径（阶段2） ([93b6629](https://github.com/qiaopengjun5162/moonpub/commit/93b6629d741b5209e7d7e2ffee1c9dbdae129996))
* **effect-log:** 语义效果日志轻量核对（ReFlex 吸收） ([4bee978](https://github.com/qiaopengjun5162/moonpub/commit/4bee978eda359a9cb37ca4039732df47587d9fee))
* **effect-log:** 语义效果日志轻量核对规格与校验 ([6277117](https://github.com/qiaopengjun5162/moonpub/commit/6277117a94a2d9883b778a2b2d7916cdfac4dd22))
* MCP审批台账校验（hints不是权限，批准行才能连接） ([#749](https://github.com/qiaopengjun5162/moonpub/issues/749)) ([86c87b9](https://github.com/qiaopengjun5162/moonpub/commit/86c87b95cb623ead40fe7f545b2cab6337dadc0d))
* **model-escalation-gate:** 模型升级长度门规格与校验（Chime 吸收） ([823f0d5](https://github.com/qiaopengjun5162/moonpub/commit/823f0d5d1f9cff98c8f9d9e91dfc0950a5dfadba))
* **one-source:** Rust brief validation, drop validate.py (python-free guard) ([4d4d919](https://github.com/qiaopengjun5162/moonpub/commit/4d4d91909e3286c0e5861b581728dedc52db4fad))
* platform doctor 只报缺项不打印凭据 ([#738](https://github.com/qiaopengjun5162/moonpub/issues/738)) ([2e7e780](https://github.com/qiaopengjun5162/moonpub/commit/2e7e7806833d5c528be5bc3de9cc1ecb1e47d4ce))
* publish operation guard (retry same operation id) ([#732](https://github.com/qiaopengjun5162/moonpub/issues/732)) ([a090d98](https://github.com/qiaopengjun5162/moonpub/commit/a090d98a1117f7317e1aa13d736ef55bdcf5e377))
* **publish:** dual-channel plan validation (minigame skill absorption) ([5b9c03c](https://github.com/qiaopengjun5162/moonpub/commit/5b9c03c07160e9b8c5d79dc78a7eb32d879b5a24))
* **publish:** dual-channel plan validation from minigame skill absorption ([2161215](https://github.com/qiaopengjun5162/moonpub/commit/21612151e812c884b06346f7c7b8aca2dfb0a49e))
* **security-patch:** 安全修复单独小版规格与校验（agentsmith 吸收） ([3acf97b](https://github.com/qiaopengjun5162/moonpub/commit/3acf97b8822e96674efd2ae154e41c1c75228dba))
* **security-patch:** 安全修复单独小版规格与校验（agentsmith 吸收） ([3136266](https://github.com/qiaopengjun5162/moonpub/commit/313626650805bc326432cf92f7854ade1a964125))
* Spec converge 对账规格与校验（吸收 Spec Kit converge 形状） ([#729](https://github.com/qiaopengjun5162/moonpub/issues/729)) ([44611aa](https://github.com/qiaopengjun5162/moonpub/commit/44611aa910a1b1a0919fdac1f9c5a6f2a5f549d8))
* **sync:** local sync engine model validation (PostBot absorption) ([a0b566b](https://github.com/qiaopengjun5162/moonpub/commit/a0b566b430a7834f73fdfeaec284ab85123596bd))
* **sync:** reject debugger/all-sites adapter permissions ([ba384ae](https://github.com/qiaopengjun5162/moonpub/commit/ba384aeb5d8fd3348b9ed25584d93cf1775cb6ac))
* **sync:** 本地同步引擎模型校验（吸收 PostBot） ([a33041c](https://github.com/qiaopengjun5162/moonpub/commit/a33041c0fd0a76e3765b9d55e612f078cfab1d0b))
* **wechat-image:** 离线 dry-run 预演闸门 ([d96ddcf](https://github.com/qiaopengjun5162/moonpub/commit/d96ddcfab0d267c9f17f1aea414833a1481894b4))
* **wechat-image:** 离线 dry-run 预演闸门 ([f89c8aa](https://github.com/qiaopengjun5162/moonpub/commit/f89c8aa282788ccc237d5db295202a8832c4ede0))
* 函数契约 requires/ensures/信任假设校验 ([#745](https://github.com/qiaopengjun5162/moonpub/issues/745)) ([ec72aa4](https://github.com/qiaopengjun5162/moonpub/commit/ec72aa44e314b14ac9745a1d1bb6916f00cfadc4))
* 发布事后对账回查平台现状（吸收 outcome-audit） ([#730](https://github.com/qiaopengjun5162/moonpub/issues/730)) ([a5a49a3](https://github.com/qiaopengjun5162/moonpub/commit/a5a49a3865b565f07eae2fc6cb3ce5b1b33fcf92))
* 发布确认批准过期作废规格与校验（移植 veriDSH） ([#721](https://github.com/qiaopengjun5162/moonpub/issues/721)) ([268e68d](https://github.com/qiaopengjun5162/moonpub/commit/268e68d9b22b68d13c78684da92e7be2cb26766a))
* 发版三方签字与剩余缺陷公示 ([#741](https://github.com/qiaopengjun5162/moonpub/issues/741)) ([4b291d6](https://github.com/qiaopengjun5162/moonpub/commit/4b291d652f8ef6a960a21d84da99b5b35b2d8bda))
* 回执字段词表与演进校验（吸收 weaver/semantic-conventions 形状） ([#734](https://github.com/qiaopengjun5162/moonpub/issues/734)) ([01262c5](https://github.com/qiaopengjun5162/moonpub/commit/01262c55bf96d3d8169c920607ef426840815f60))
* 外部 MCP 离线沙箱预览校验 ([#746](https://github.com/qiaopengjun5162/moonpub/issues/746)) ([5e26d69](https://github.com/qiaopengjun5162/moonpub/commit/5e26d69813dcf553562440a180778f32cb633679))
* 外部 skill/MCP 安装前扫描校验 ([#742](https://github.com/qiaopengjun5162/moonpub/issues/742)) ([98da3ef](https://github.com/qiaopengjun5162/moonpub/commit/98da3efaf625a40ef4cc0379287470c5522b8d98))
* 局部返工只重做出错片段与 style skill 偏好（移植 Dent） ([#723](https://github.com/qiaopengjun5162/moonpub/issues/723)) ([cf2deda](https://github.com/qiaopengjun5162/moonpub/commit/cf2dedaf1a2382d1706ea1246c3bb275988ba875))
* 平台适配器契约纯校验（吸收 embedded-hal trait 收敛形状） ([#733](https://github.com/qiaopengjun5162/moonpub/issues/733)) ([8839b2e](https://github.com/qiaopengjun5162/moonpub/commit/8839b2e032fc45fd3007ff2284d6c0922540b385))
* 微信公众号真人发布边界规格与校验 ([#728](https://github.com/qiaopengjun5162/moonpub/issues/728)) ([bc3b2f7](https://github.com/qiaopengjun5162/moonpub/commit/bc3b2f7633b2217e13f758d5ffc47d5ac549d0f1))
* 文件权限分级校验（产物0644/凭据0600） ([#748](https://github.com/qiaopengjun5162/moonpub/issues/748)) ([5045ed0](https://github.com/qiaopengjun5162/moonpub/commit/5045ed098900fb1b739d9ac04db4ce95ebe78aff))
* 无效检查审计校验（防不住任何东西的检查待审计/具名删除） ([#751](https://github.com/qiaopengjun5162/moonpub/issues/751)) ([9786b69](https://github.com/qiaopengjun5162/moonpub/commit/9786b698757ead4eec68dd7637602a294dd392d1))
* 日志入库前脱敏与只读key分权校验 ([#747](https://github.com/qiaopengjun5162/moonpub/issues/747)) ([c711a13](https://github.com/qiaopengjun5162/moonpub/commit/c711a13472de5dcfa9cd7bb3042da3b243865ab2))
* 服务下线导出闸门校验（浏览器/API截止分开记，未导齐不宣称迁移） ([#750](https://github.com/qiaopengjun5162/moonpub/issues/750)) ([b3f1de1](https://github.com/qiaopengjun5162/moonpub/commit/b3f1de1cabbf9178859bec91fb34d82d7d885c82))
* 模型升级长度门规格与校验（吸收 Chime 长度门） ([6ef0d19](https://github.com/qiaopengjun5162/moonpub/commit/6ef0d19f4b52548d43fbbe482701353ebca59259))
* 溯源保留硬拒规格与校验（移植加州溯源保留） ([#726](https://github.com/qiaopengjun5162/moonpub/issues/726)) ([518e50d](https://github.com/qiaopengjun5162/moonpub/commit/518e50d88856021adf18f3946061c484abc2dad7))
* 真发布确认 MRTR 无状态审批重试规格与校验（移植 MCP MRTR） ([#727](https://github.com/qiaopengjun5162/moonpub/issues/727)) ([2a03253](https://github.com/qiaopengjun5162/moonpub/commit/2a03253023fd62a581e2febb8cbf772e26e44090))
* 空 allowlist 三态校验 ([#743](https://github.com/qiaopengjun5162/moonpub/issues/743)) ([800abfd](https://github.com/qiaopengjun5162/moonpub/commit/800abfd7afa6263b7bdf44ec730a3a69708e3043))
* 素材级AI标识核查（图片5%/视频2秒/元数据三项） ([#737](https://github.com/qiaopengjun5162/moonpub/issues/737)) ([16ba605](https://github.com/qiaopengjun5162/moonpub/commit/16ba605b942e2f070e6051b194560ebac369b91f))
* 规则库消融复测规格与校验 ([cd1791a](https://github.com/qiaopengjun5162/moonpub/commit/cd1791a07dbe2c65e12e21e1b74a7f7385dd6272))
* 规则库消融复测规格与校验（吸收 Claude Code 砍提示词思路） ([4cf2f2b](https://github.com/qiaopengjun5162/moonpub/commit/4cf2f2b96ce968ccf621d214f153b3368c043306))
* 转码溯源 diff 四态校验，lost 硬拦换原图（移植 RenderCheck） ([#722](https://github.com/qiaopengjun5162/moonpub/issues/722)) ([ade858d](https://github.com/qiaopengjun5162/moonpub/commit/ade858d99c6c2dbe93f5c76db9b212bddd3a1305))
* 辅助模型按任务分工规格与校验（吸收 DeepSeek Harness，规格先行） ([#720](https://github.com/qiaopengjun5162/moonpub/issues/720)) ([4b075af](https://github.com/qiaopengjun5162/moonpub/commit/4b075af499c3a4c5099917b75dd4ba46b544e1de))
* 采集边界，代码能力不宽于声明（吸收Anthropic防欺诈测试教训） ([#725](https://github.com/qiaopengjun5162/moonpub/issues/725)) ([df94366](https://github.com/qiaopengjun5162/moonpub/commit/df94366fd4605b8b7c61ec5441d1841c115f00dc))
* 重定向不带密钥闸门，跨主机与降级停发（吸收 rigdepot 0.2.1） ([#731](https://github.com/qiaopengjun5162/moonpub/issues/731)) ([a7213c2](https://github.com/qiaopengjun5162/moonpub/commit/a7213c2bbf15147f61b6ec4f46c507ef8dd6c4f6))


### Bug Fixes

* **agent:** publish-execute 不带 --explain 防确认后空转 ([#753](https://github.com/qiaopengjun5162/moonpub/issues/753)) ([3762db1](https://github.com/qiaopengjun5162/moonpub/commit/3762db138a58c6bf3c38818f4edefefbbdc02b29))
* **agent:** 移除未用导入过 clippy ([d73e59c](https://github.com/qiaopengjun5162/moonpub/commit/d73e59c7b353e20c38044137e7b5c5d1253d0477))
* **channels,kuaishou:** 视频号/快手登录态落盘 + 探针先恢复会话 ([#757](https://github.com/qiaopengjun5162/moonpub/issues/757)) ([7c65523](https://github.com/qiaopengjun5162/moonpub/commit/7c655231dca5e6023cae9633b31b37d3d2a99691))
* clippy map_unwrap_or in dual_channel ([99c1e80](https://github.com/qiaopengjun5162/moonpub/commit/99c1e8000f91a81c8a9ae66c7cf0623b5846b1b6))
* **douyin:** 持久化登录态并支持多账号 profile ([#755](https://github.com/qiaopengjun5162/moonpub/issues/755)) ([592efa6](https://github.com/qiaopengjun5162/moonpub/commit/592efa6f8a44ce9ce772d91f9db32628d915ea4e))
* pre-commit自动格式化暂存文件并重新暂存 ([#752](https://github.com/qiaopengjun5162/moonpub/issues/752)) ([8118c45](https://github.com/qiaopengjun5162/moonpub/commit/8118c45f8b402c02cc56ec8bea8b09a717294236))


### Refactoring

* **effect-log:** 拆分核对函数过 clean 棘轮并同步 main ([c036a3d](https://github.com/qiaopengjun5162/moonpub/commit/c036a3db41f02eebe5dce21438b774000f4abc40))

## [0.4.78](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.77...v0.4.78) (2026-12-28)


### Features

* **ai:** AI 写作管线产物强制写入 ai_generated 声明 ([#645](https://github.com/qiaopengjun5162/moonpub/issues/645)) ([1c55580](https://github.com/qiaopengjun5162/moonpub/commit/1c55580dcb2df700887bd91dc345f46bfa615f94))
* **ai:** 写作提示词补 6 个带事实约束的可选钩子角度 ([#682](https://github.com/qiaopengjun5162/moonpub/issues/682)) ([bece413](https://github.com/qiaopengjun5162/moonpub/commit/bece413e5fc38088fef32fc05e59f52b53cf90a9))
* **audit:** add read-only draft-audit for provenance and AI review markers ([#686](https://github.com/qiaopengjun5162/moonpub/issues/686)) ([cb88979](https://github.com/qiaopengjun5162/moonpub/commit/cb889793a9f8b0f3a27e3434c33ec54643556cd2))
* **bili:** 专栏长文消费 frontmatter AI 声明，存草稿前硬拒 ([#659](https://github.com/qiaopengjun5162/moonpub/issues/659)) ([b317f7d](https://github.com/qiaopengjun5162/moonpub/commit/b317f7de704282a959fa98e3d956f5ef447cd968))
* **bili:** 广告法高危词在 B 站发布前硬拒并重扫将发出的文案 ([#634](https://github.com/qiaopengjun5162/moonpub/issues/634)) ([60ba0c1](https://github.com/qiaopengjun5162/moonpub/commit/60ba0c1bc4037ad99c5617a01f9777b3c03e0980))
* **cards:** 新增 --style 自研渐变色系卡片样式 ([#678](https://github.com/qiaopengjun5162/moonpub/issues/678)) ([f6c90e5](https://github.com/qiaopengjun5162/moonpub/commit/f6c90e5caa218304c3e4d5c9c095eb1f390fe354))
* **channels:** 广告法高危词在 channels-publish --execute 前硬拒并同步重扫文案 ([#632](https://github.com/qiaopengjun5162/moonpub/issues/632)) ([53f35f1](https://github.com/qiaopengjun5162/moonpub/commit/53f35f15767270cd5e2862f2d537c44d86b598f3))
* **channels:** 视频号包写入并消费 AI 声明标记，--execute 在开浏览器前硬拒 ([#654](https://github.com/qiaopengjun5162/moonpub/issues/654)) ([3de6ac0](https://github.com/qiaopengjun5162/moonpub/commit/3de6ac0fb5be9d7ab0d52c436de958320be47507))
* **douyin-article:** 文章直发消费 frontmatter AI 声明，--execute 在开浏览器前硬拒 ([#656](https://github.com/qiaopengjun5162/moonpub/issues/656)) ([6063610](https://github.com/qiaopengjun5162/moonpub/commit/606361043307eadabe9e05cd6a3541df81f960c5))
* **douyin,bili:** 文章直发接入共享站外导流守卫，统一拒绝顺序 ([#662](https://github.com/qiaopengjun5162/moonpub/issues/662)) ([06ada88](https://github.com/qiaopengjun5162/moonpub/commit/06ada882f1da031b35d4c5b3e5a2d5d64373059a))
* **douyin,kuaishou,bili:** 发布侧消费 AI 声明标记，--execute 在开浏览器/传图前硬拒 ([#651](https://github.com/qiaopengjun5162/moonpub/issues/651)) ([0e1f781](https://github.com/qiaopengjun5162/moonpub/commit/0e1f78187d2285e4d1dc43cdd4c880ae35207024))
* **douyin:** 广告法高危词在抖音/快手发布前硬拒并同步重扫文案 ([#633](https://github.com/qiaopengjun5162/moonpub/issues/633)) ([1fce53a](https://github.com/qiaopengjun5162/moonpub/commit/1fce53a752bbf77154cf004d1858cb44fcd705c2))
* **extract:** 新增公开链接与本地素材拆解命令 ([#665](https://github.com/qiaopengjun5162/moonpub/issues/665)) ([4738107](https://github.com/qiaopengjun5162/moonpub/commit/4738107f728638079765c110e2eeebaaf5ba7909))
* **extract:** 新增离线 --blueprint 做同款节拍槽位蓝图并保留字幕结束时间 ([#667](https://github.com/qiaopengjun5162/moonpub/issues/667)) ([3d2025e](https://github.com/qiaopengjun5162/moonpub/commit/3d2025e3e8bd02c18a95ee0c20093d23482fd0d5))
* **extract:** 新增离线 --check-blueprint 回填校验与 --strict 门禁 ([#668](https://github.com/qiaopengjun5162/moonpub/issues/668)) ([60e8b2d](https://github.com/qiaopengjun5162/moonpub/commit/60e8b2d6822dde09c17a90b0ec84eccadee16222))
* **extract:** 新增离线 --contact-sheet ffmpeg 关键帧拼图预览 ([#675](https://github.com/qiaopengjun5162/moonpub/issues/675)) ([e2ca6b1](https://github.com/qiaopengjun5162/moonpub/commit/e2ca6b14be642c04494dfed5b446ca459be6b3d6))
* **extract:** 新增离线 --export-brief 导出写作简报 ([#676](https://github.com/qiaopengjun5162/moonpub/issues/676)) ([cc4c2c4](https://github.com/qiaopengjun5162/moonpub/commit/cc4c2c46388345a7a402627ea1745687e4910b86))
* **extract:** 新增离线 --export-cards 将校验通过的蓝图槽位导出为 cards 输入稿 ([#670](https://github.com/qiaopengjun5162/moonpub/issues/670)) ([7954abc](https://github.com/qiaopengjun5162/moonpub/commit/7954abcde805f5fefb59555043e807e356300b27))
* **feedback:** lesson 独立记录发布过程经验并回流 brief ([#693](https://github.com/qiaopengjun5162/moonpub/issues/693)) ([b692ebb](https://github.com/qiaopengjun5162/moonpub/commit/b692ebb2ca4bf8ae197d155c1180c1614b28a968))
* **fetch:** 支持公开网页文章离线正文提取（clean-room 吸收 PostBot 阅读器思路） ([#685](https://github.com/qiaopengjun5162/moonpub/issues/685)) ([a9583b1](https://github.com/qiaopengjun5162/moonpub/commit/a9583b187a94cfb9126daa9aa98f78ced89112de))
* **guard:** MCP guard 工具支持 op 发布操作判定 ([#630](https://github.com/qiaopengjun5162/moonpub/issues/630)) ([1b9c75e](https://github.com/qiaopengjun5162/moonpub/commit/1b9c75eef6854cf19734462f48b33b1081af1854))
* **guard:** moonpub-guard op 子命令接入 allowed_ops 与 amount_cap ([#626](https://github.com/qiaopengjun5162/moonpub/issues/626)) ([e03bc19](https://github.com/qiaopengjun5162/moonpub/commit/e03bc199d819bfcbc3fba51ad9b133738d37d608))
* **guard:** moonpub-guard 接入 policy tighten 与 policy status ([#649](https://github.com/qiaopengjun5162/moonpub/issues/649)) ([e96e1f0](https://github.com/qiaopengjun5162/moonpub/commit/e96e1f02d463d1b21d2f1c9ea44bcb3fb0f95ed0))
* **guard:** 不变量检查显式诊断重复 id 并补 manual 剩余额度 ([#674](https://github.com/qiaopengjun5162/moonpub/issues/674)) ([66ed0b9](https://github.com/qiaopengjun5162/moonpub/commit/66ed0b926f5cc9e419fc4e6e37de48b69d2c3685))
* **guard:** 声明式策略接入 moonpub-guard 与 MCP guard ([#624](https://github.com/qiaopengjun5162/moonpub/issues/624)) ([a51e547](https://github.com/qiaopengjun5162/moonpub/commit/a51e5477b9eee5181672b349b2e353b2dfb6410c))
* **hygiene:** repo-hygiene --apply 幂等补全 ignore 与 check-ignore 正反样例（obsidian 规格 M3） ([#618](https://github.com/qiaopengjun5162/moonpub/issues/618)) ([144a6b7](https://github.com/qiaopengjun5162/moonpub/commit/144a6b7d1e190177e0a217b76100341d4aed3009))
* **hygiene:** repo-hygiene 整合检查 plugin/snapshot/duplicates/branch 与 --check/--vault（obsidian 规格 M4） ([#620](https://github.com/qiaopengjun5162/moonpub/issues/620)) ([570a7b3](https://github.com/qiaopengjun5162/moonpub/commit/570a7b331ce6126163ecb6bda07646cb41c37a90))
* **hygiene:** 体检快照预演与 --apply-snapshot 显式写入（obsidian 规格 M5） ([#623](https://github.com/qiaopengjun5162/moonpub/issues/623)) ([1e22f5f](https://github.com/qiaopengjun5162/moonpub/commit/1e22f5f21b947c49de585bc6d405868c36c2cc8c))
* **hygiene:** 新增未提交项分类库与只读 repo-hygiene CLI（obsidian 规格 M2） ([#617](https://github.com/qiaopengjun5162/moonpub/issues/617)) ([cb870e3](https://github.com/qiaopengjun5162/moonpub/commit/cb870e37943276283c3e67681543ed79f38ce817))
* **knowledge:** M0 骨架——archive/retention/loop 三命令注册与空报告 ([#607](https://github.com/qiaopengjun5162/moonpub/issues/607)) ([8270661](https://github.com/qiaopengjun5162/moonpub/commit/82706615973db963e13b395e0f940b6f28750198))
* **knowledge:** M1 归档衔接——archive plan/apply/verify ([#608](https://github.com/qiaopengjun5162/moonpub/issues/608)) ([becc0ec](https://github.com/qiaopengjun5162/moonpub/commit/becc0ec88979c71a0d25661eb1462344564f7ad6))
* **knowledge:** M2 存档分级——retention scan/apply ([#609](https://github.com/qiaopengjun5162/moonpub/issues/609)) ([9e57be1](https://github.com/qiaopengjun5162/moonpub/commit/9e57be10e4da4afd07f2670dcfcd3b44890d097b))
* **knowledge:** M3 闭环——loop status/review/advice ([#610](https://github.com/qiaopengjun5162/moonpub/issues/610)) ([7c7b6b2](https://github.com/qiaopengjun5162/moonpub/commit/7c7b6b23ae69b745ee5e4dac8c62e6e98224051b))
* **knowledge:** M4 三方契约与插件只读入口 ([#611](https://github.com/qiaopengjun5162/moonpub/issues/611)) ([53e90ce](https://github.com/qiaopengjun5162/moonpub/commit/53e90cedf5147c2894b190700b40664ed2866695))
* **mcp:** 知识闭环只读入口 loop_status 与 loop_review ([#622](https://github.com/qiaopengjun5162/moonpub/issues/622)) ([5d9a82a](https://github.com/qiaopengjun5162/moonpub/commit/5d9a82a475d0621fe21450f76c4d2891fe451c34))
* **provenance:** attach minimal Inbox processing metadata to generated drafts ([#688](https://github.com/qiaopengjun5162/moonpub/issues/688)) ([424aaa2](https://github.com/qiaopengjun5162/moonpub/commit/424aaa2ed77745dfc1f430fd090075c39eb3dae0))
* **radar:** add read-only local candidate digest ([#689](https://github.com/qiaopengjun5162/moonpub/issues/689)) ([2b3d714](https://github.com/qiaopengjun5162/moonpub/commit/2b3d714d85b6146b9930b8bea91f0cd7e1d248a6))
* **radar:** radar suggest 引用历史反馈与复盘作为选题依据 ([#615](https://github.com/qiaopengjun5162/moonpub/issues/615)) ([2ff0694](https://github.com/qiaopengjun5162/moonpub/commit/2ff0694467395b8aa46f6679888a000d2935b7b0))
* **radar:** 新增低粉爆文对标排名 lowfans ([#683](https://github.com/qiaopengjun5162/moonpub/issues/683)) ([0030c78](https://github.com/qiaopengjun5162/moonpub/commit/0030c78adb4f64420614a3188231fc2f8df17f75))
* **radar:** 选题建议输出补证据来源与风险提示 ([#681](https://github.com/qiaopengjun5162/moonpub/issues/681)) ([c314845](https://github.com/qiaopengjun5162/moonpub/commit/c314845480d7b68d1c5f5ba288de9094cfb84b6d))
* **suggest:** add reviewable AI suggestion diff and confirm-to-apply path ([#687](https://github.com/qiaopengjun5162/moonpub/issues/687)) ([442ac3c](https://github.com/qiaopengjun5162/moonpub/commit/442ac3ca34e07e0dbc112fa141a925e0123c1d35))
* **twitter:** 广告法高危词在 X（推特）发布前硬拒并重扫文案 ([#640](https://github.com/qiaopengjun5162/moonpub/issues/640)) ([6290e30](https://github.com/qiaopengjun5162/moonpub/commit/6290e30ebad07ae39a58bcce1d8d07da42f1b79f))
* **wechat-image:** 贴图车道 --ai 声明门禁与 publish-tupian AI 侧车硬拒 ([#664](https://github.com/qiaopengjun5162/moonpub/issues/664)) ([dfd3329](https://github.com/qiaopengjun5162/moonpub/commit/dfd33298740d03ad3da441cb3194af31076a3d0f))
* **wechat:** 公众号文章车道消费 frontmatter AI 声明，自动群发前硬拒 ([#657](https://github.com/qiaopengjun5162/moonpub/issues/657)) ([f93e890](https://github.com/qiaopengjun5162/moonpub/commit/f93e890f065d0849f99ac7f3f15aa76832812893))
* **wechat:** 广告法高危词在公众号群发/贴图发表前硬拒并重扫文案 ([#636](https://github.com/qiaopengjun5162/moonpub/issues/636)) ([c3219c8](https://github.com/qiaopengjun5162/moonpub/commit/c3219c8d2ff0c2a88e019aae5fb37d007cc23c8d))
* **x,youtube:** 文章车道消费 frontmatter AI 声明，自动发布前硬拒 ([#658](https://github.com/qiaopengjun5162/moonpub/issues/658)) ([5b16442](https://github.com/qiaopengjun5162/moonpub/commit/5b164428fa2eca2940f39621ae4f80453a757919))
* **xhs-longform:** 长文直发补齐 AI 生成内容声明门禁 ([#644](https://github.com/qiaopengjun5162/moonpub/issues/644)) ([67876cb](https://github.com/qiaopengjun5162/moonpub/commit/67876cb3a956496a3cc08c162f395a10517862f2))
* **xhs-skill:** 小红书 Skill 上传前重扫广告法高危词并在 --execute 硬拒 ([#642](https://github.com/qiaopengjun5162/moonpub/issues/642)) ([b0f43bb](https://github.com/qiaopengjun5162/moonpub/commit/b0f43bb84eeb64fd03e0e520a3952e9c9ae9bfb4))
* **xhs:** 发布前独立重扫 note.md 并去重合并高危词命中 ([#631](https://github.com/qiaopengjun5162/moonpub/issues/631)) ([d94d4e3](https://github.com/qiaopengjun5162/moonpub/commit/d94d4e340fcec3981443f74a20dd843a00b90bd3))
* **xhs:** 图文包与 package-all 继承文章 frontmatter 的 ai_generated 声明 ([#646](https://github.com/qiaopengjun5162/moonpub/issues/646)) ([b17a7f5](https://github.com/qiaopengjun5162/moonpub/commit/b17a7f5c1249e59ca3a07317fa79d9dab2bbdd97))
* **xhs:** 小红书写长文补齐站外导流与联系方式硬拒 ([#647](https://github.com/qiaopengjun5162/moonpub/issues/647)) ([6341c73](https://github.com/qiaopengjun5162/moonpub/commit/6341c7328861ea20e01b3e3763b046038a6cead7))
* **xhs:** 广告法高危词命中在 xhs-publish --execute 前硬拒 ([#629](https://github.com/qiaopengjun5162/moonpub/issues/629)) ([a5224b8](https://github.com/qiaopengjun5162/moonpub/commit/a5224b8b86bb93c1140f3f4275d08ef9a9050c8c))
* **xhs:** 广告法高危词在小红书长文发布前硬拒并重扫文案 ([#639](https://github.com/qiaopengjun5162/moonpub/issues/639)) ([a8f2ee3](https://github.com/qiaopengjun5162/moonpub/commit/a8f2ee328cd96638cb03a331009f205b7f362dcd))
* **xhs:** 抽共享导流红线模块，RedSkill 上传补站外导流与联系方式硬拒 ([#661](https://github.com/qiaopengjun5162/moonpub/issues/661)) ([cbe8081](https://github.com/qiaopengjun5162/moonpub/commit/cbe8081c4ff7b43123943484296d558466c75512))
* **xhs:** 标记 AI 生成内容包并拒绝 xhs-publish --execute ([#628](https://github.com/qiaopengjun5162/moonpub/issues/628)) ([404682e](https://github.com/qiaopengjun5162/moonpub/commit/404682ec29010c600a98ca6467be816c5be921c6))
* **youtube:** 广告法高危词在 YouTube 上传前硬拒并重扫文案 ([#641](https://github.com/qiaopengjun5162/moonpub/issues/641)) ([19b600b](https://github.com/qiaopengjun5162/moonpub/commit/19b600bceb711478afe660ca6444917c0c3f73e3))


### Bug Fixes

* **health:** 待发判定复用生效状态并修 layout-audit 中文切片 panic ([#648](https://github.com/qiaopengjun5162/moonpub/issues/648)) ([33f18c2](https://github.com/qiaopengjun5162/moonpub/commit/33f18c2c257a684dc482453f32f1539ede29e2c7))
* **humanize:** 套话直接删不换皮并补最终标点清理；新增 6 个自媒体 Skill 参考审计 ([#663](https://github.com/qiaopengjun5162/moonpub/issues/663)) ([57b2077](https://github.com/qiaopengjun5162/moonpub/commit/57b2077f859780372fef265f667e63ce0447a12d))
* **knowledge:** 台账不可信时 retention scan 按 fail-closed 降级为待人工判定 ([#613](https://github.com/qiaopengjun5162/moonpub/issues/613)) ([a1b3b17](https://github.com/qiaopengjun5162/moonpub/commit/a1b3b1752a49a3baec36da9e44743b61d55bcaa0))
* **publish:** 四条包发布车道发布前重扫硬禁词防改字绕过，补强制诱导分享高危词与收款码禁词 ([#666](https://github.com/qiaopengjun5162/moonpub/issues/666)) ([20ae21e](https://github.com/qiaopengjun5162/moonpub/commit/20ae21e176bd091e5733b68fa84aaa81edbca2d4))
* **render:** 浅色主题正文底色改纯白，统一正文字阶 16px ([#635](https://github.com/qiaopengjun5162/moonpub/issues/635)) ([ff6eb53](https://github.com/qiaopengjun5162/moonpub/commit/ff6eb53730decb7c17dabe63a27c68f7113d065b))
* **spec:** 结构判定再收紧——识别 setext 标题、边界正文只看围栏与行内代码外 ([#605](https://github.com/qiaopengjun5162/moonpub/issues/605)) ([9794c9e](https://github.com/qiaopengjun5162/moonpub/commit/9794c9e208fa821915343434bc4dad91f75a3f1b))
* **status:** 跳过 iCloud dataless 占位符并在 status/workspace/health 报告 skipped_dataless ([#616](https://github.com/qiaopengjun5162/moonpub/issues/616)) ([9de6265](https://github.com/qiaopengjun5162/moonpub/commit/9de62655a0b90176de6b8c196fd13f994082952c))
* **test:** temp_root 用 pid + 原子序号消除并行测试临时目录撞名 ([#643](https://github.com/qiaopengjun5162/moonpub/issues/643)) ([2f5b30d](https://github.com/qiaopengjun5162/moonpub/commit/2f5b30d9e8e6b3c108e5a30ca05b0f55337ee32e))
* **tooling:** parse coverage gate by Lines column header ([#679](https://github.com/qiaopengjun5162/moonpub/issues/679)) ([25d0093](https://github.com/qiaopengjun5162/moonpub/commit/25d009386a8276d747ad5a759e27797d99c1e196))
* **tooling:** warn and cap mutants parallelism above four ([#677](https://github.com/qiaopengjun5162/moonpub/issues/677)) ([bfd7d00](https://github.com/qiaopengjun5162/moonpub/commit/bfd7d004d1eaf3e349e30366f219a47b9b477b13))
* **tooling:** 排除 taplo-check 对 target 等生成目录的误扫 ([#673](https://github.com/qiaopengjun5162/moonpub/issues/673)) ([96fc5be](https://github.com/qiaopengjun5162/moonpub/commit/96fc5beb3837d98ebd02bb5be4d600d8e7fcd395))
* **youtube:** 回调监听与测试夹具 accept 后切回阻塞读（macOS 继承 O_NONBLOCK 空读） ([#619](https://github.com/qiaopengjun5162/moonpub/issues/619)) ([a574607](https://github.com/qiaopengjun5162/moonpub/commit/a5746074be90af224ac77879a2e42f01d6cb0f25))
* **youtube:** 浏览器车道补弹窗作用域与可见性回读四证，防私享草稿记已发布 ([#650](https://github.com/qiaopengjun5162/moonpub/issues/650)) ([ea64211](https://github.com/qiaopengjun5162/moonpub/commit/ea642114743d4261b44a0997218090cea632b022))


### Refactoring

* **tooling:** migrate maintenance scripts to Rust binaries ([#669](https://github.com/qiaopengjun5162/moonpub/issues/669)) ([45eee4c](https://github.com/qiaopengjun5162/moonpub/commit/45eee4c0ffd01efe7ed383907ee811d109b36156))
* **tooling:** 抽出 src/bin 共用路径与进程辅助 ([#672](https://github.com/qiaopengjun5162/moonpub/issues/672)) ([af16c5c](https://github.com/qiaopengjun5162/moonpub/commit/af16c5c81bd7e1ff24c01d4c5c46735ce8e8d500))

## [0.4.77](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.76...v0.4.77) (2026-12-23)


### Bug Fixes

* **compliance:** 五平台合规包禁词扫描补裸域名，拦下无协议头的站外导流 ([#599](https://github.com/qiaopengjun5162/moonpub/issues/599)) ([b2d55c6](https://github.com/qiaopengjun5162/moonpub/commit/b2d55c6d569959a365d427f5266cb7f20e4eb34a))

## [0.4.76](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.75...v0.4.76) (2026-12-23)


### Bug Fixes

* **spec:** 结构判定收紧——H1 不充当必需节，围栏代码块不算验收条目 ([#596](https://github.com/qiaopengjun5162/moonpub/issues/596)) ([7580643](https://github.com/qiaopengjun5162/moonpub/commit/7580643ae83deb297dc70e3d9266f92896917fd7))

## [0.4.75](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.74...v0.4.75) (2026-12-22)


### Features

* **spec:** --advice 扩展验收强键优先、占位符残留与风险节空壳 ([#589](https://github.com/qiaopengjun5162/moonpub/issues/589)) ([c171d26](https://github.com/qiaopengjun5162/moonpub/commit/c171d2618868835ab89a615fdbdf10352fc95dbf))

## [0.4.74](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.73...v0.4.74) (2026-12-22)


### Features

* **package-all:** 下一步预演命令改用 --material &lt;out&gt; 取代手抄五个离线包路径 ([#588](https://github.com/qiaopengjun5162/moonpub/issues/588)) ([5f4b6d2](https://github.com/qiaopengjun5162/moonpub/commit/5f4b6d2f140e931943083c7ae390505b6787109e))
* **plugin:** 命令面板新增「生成五平台离线包」并展示 publish-all --material 预演命令 ([#590](https://github.com/qiaopengjun5162/moonpub/issues/590)) ([7a269af](https://github.com/qiaopengjun5162/moonpub/commit/7a269affe8e464bb36e748e3c44f63692edfa2e2))

## [0.4.73](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.72...v0.4.73) (2026-12-22)


### Features

* **publish:** 统一发布物料推导并把 xhs-longform/douyin-article/twitter 接入 publish-all ([#585](https://github.com/qiaopengjun5162/moonpub/issues/585)) ([4e08c1d](https://github.com/qiaopengjun5162/moonpub/commit/4e08c1dd8abbf8742b16e272f2289ca3c6882d3f))

## [0.4.72](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.71...v0.4.72) (2026-12-22)


### Features

* **content:** 移植 xhs-longform、douyin-article 与 paper-red ([#580](https://github.com/qiaopengjun5162/moonpub/issues/580)) ([b0c7332](https://github.com/qiaopengjun5162/moonpub/commit/b0c7332118053741e7d9ac72559a74a9f502524a))
* **spec:** spec-lint 路径存在性核验与不阻断质量提示 ([#577](https://github.com/qiaopengjun5162/moonpub/issues/577)) ([7349681](https://github.com/qiaopengjun5162/moonpub/commit/73496813150074abcad8d3396a0285124204a46b))

## [0.4.71](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.70...v0.4.71) (2026-12-22)


### Features

* **tutorial:** 吸收《图文教程制作指南》——tutorial_lint 检查 + 教程骨架 + AI 提示 ([#574](https://github.com/qiaopengjun5162/moonpub/issues/574)) ([07eb85a](https://github.com/qiaopengjun5162/moonpub/commit/07eb85a51ce8120ef219f79b710402101b50f7fd))

## [0.4.70](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.69...v0.4.70) (2026-12-22)


### Features

* **spec:** 规格最低结构门禁切到 --strict 并由接线守卫钉住 ([#562](https://github.com/qiaopengjun5162/moonpub/issues/562)) ([aa4ef8c](https://github.com/qiaopengjun5162/moonpub/commit/aa4ef8c4e8eef2391efad6110579b3722ac3737f))

## [0.4.69](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.68...v0.4.69) (2026-12-22)


### Features

* **spec:** 吸收规范驱动幻灯片并落地规格最低结构门禁 ([#555](https://github.com/qiaopengjun5162/moonpub/issues/555)) ([de90c04](https://github.com/qiaopengjun5162/moonpub/commit/de90c04048a0ec0c1ed4cca320bc4b0f1b0b9cfa))

## [0.4.68](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.67...v0.4.68) (2026-12-22)


### Features

* **mcp:** 新增 mcp-config 命令并把 moonpub-mcp 工具面扩到 30 个 ([#550](https://github.com/qiaopengjun5162/moonpub/issues/550)) ([851e7cb](https://github.com/qiaopengjun5162/moonpub/commit/851e7cb8a59708ab5d0968c421479940ea0fe8a3))

## [0.4.67](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.66...v0.4.67) (2026-12-22)


### Features

* **release:** 归档打包 moonpub-guard 与 moonpub-mcp ([#547](https://github.com/qiaopengjun5162/moonpub/issues/547)) ([8f7ceec](https://github.com/qiaopengjun5162/moonpub/commit/8f7ceec66825942e53668a6346acdbeecdc830c0))


### Bug Fixes

* **release:** Windows .sha256 改用小写 hex + 单行 LF ([#545](https://github.com/qiaopengjun5162/moonpub/issues/545)) ([ca31301](https://github.com/qiaopengjun5162/moonpub/commit/ca313010a3dbdaa3818908a3488abe0a3ce1c432))

## [0.4.66](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.65...v0.4.66) (2026-12-22)


### Features

* **factseal:** 吸收 factseal 可信闸门（回执封签/台账链/策略/护栏/脱敏/承诺台账） ([#539](https://github.com/qiaopengjun5162/moonpub/issues/539)) ([9188f4a](https://github.com/qiaopengjun5162/moonpub/commit/9188f4acc6c1cd3a9d29b364cd3555c3e5a84681))

## [0.4.65](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.64...v0.4.65) (2026-12-21)


### Features

* **wechat:** 微信 IP 白名单 Phase 1 落地与退化入口 ([#533](https://github.com/qiaopengjun5162/moonpub/issues/533)) ([8b58f2a](https://github.com/qiaopengjun5162/moonpub/commit/8b58f2ac734e6dfce2a0f3e160721d8f876788be))
* **wechat:** 微信 IP 白名单 Phase 2 半自动浏览器辅助适配层 ([#536](https://github.com/qiaopengjun5162/moonpub/issues/536)) ([27a6861](https://github.com/qiaopengjun5162/moonpub/commit/27a686106329e6522c2f43dc57a01a1d1be061bd))


### Bug Fixes

* **publish:** 浏览器通道默认无头并补 --headed，preview_to 锚定 articles 根，X 发布轮询响应并补流程日志 ([#535](https://github.com/qiaopengjun5162/moonpub/issues/535)) ([18ede96](https://github.com/qiaopengjun5162/moonpub/commit/18ede96ede39e257a15aa0902bb6dc909392b17e))

## [0.4.64](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.63...v0.4.64) (2026-12-21)


### Features

* **feedback:** 补上发布复盘闭环——xhs 指标自动同步与 7/30 天增长 ([#528](https://github.com/qiaopengjun5162/moonpub/issues/528)) ([75fe8a5](https://github.com/qiaopengjun5162/moonpub/commit/75fe8a53ba655b13edd8f1215fed744cb45eb429))


### Bug Fixes

* **browser:** add disable-gpu so CDP channels load in GPU-less sandboxes ([#530](https://github.com/qiaopengjun5162/moonpub/issues/530)) ([5388534](https://github.com/qiaopengjun5162/moonpub/commit/53885345a2705496b00cc2cbb21f266d4b98e288))

## [0.4.63](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.62...v0.4.63) (2026-12-20)


### Features

* **tooling:** 清零 Python 脚本并把对账工具迁到 Rust ([#524](https://github.com/qiaopengjun5162/moonpub/issues/524)) ([861a009](https://github.com/qiaopengjun5162/moonpub/commit/861a0097db711eef3fa390123b533189068e1358))

## [0.4.62](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.61...v0.4.62) (2026-12-19)


### Bug Fixes

* **twitter:** calibrate 2026 composer and CLI media parsing ([#520](https://github.com/qiaopengjun5162/moonpub/issues/520)) ([e6a4193](https://github.com/qiaopengjun5162/moonpub/commit/e6a4193fa73d5103aebff319907d1d7f41501637))

## [0.4.61](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.60...v0.4.61) (2026-12-18)


### Features

* 协议底座统一 + 发布实时进度(schema/next/capabilities/progress/flow-ledger) ([#516](https://github.com/qiaopengjun5162/moonpub/issues/516)) ([134a3aa](https://github.com/qiaopengjun5162/moonpub/commit/134a3aae983b3bad7279b5f6d6f64b95103b6764))

## [0.4.60](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.59...v0.4.60) (2026-12-18)


### Features

* **twitter:** add X compose lane and xhs video notes ([#513](https://github.com/qiaopengjun5162/moonpub/issues/513)) ([e8ca859](https://github.com/qiaopengjun5162/moonpub/commit/e8ca859ac504a0b68c213f7e951fc664c5127cc1))


### Bug Fixes

* **ci:** clear RUSTFLAGS in release-asset-smoke job ([#511](https://github.com/qiaopengjun5162/moonpub/issues/511)) ([3b0360a](https://github.com/qiaopengjun5162/moonpub/commit/3b0360a77579d04cb4616a9a1b92440d4e9dab6a))

## [0.4.59](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.58...v0.4.59) (2026-12-18)


### Features

* **radar:** rescue title readability checks and one-line title candidates ([#504](https://github.com/qiaopengjun5162/moonpub/issues/504)) ([1e0fc37](https://github.com/qiaopengjun5162/moonpub/commit/1e0fc378f814b1bde82abcbf458bb943212fb394))
* **xhs-skill-upload:** honor display_name/description_zh and skip cache noise ([#500](https://github.com/qiaopengjun5162/moonpub/issues/500)) ([c6d28b3](https://github.com/qiaopengjun5162/moonpub/commit/c6d28b34c059eec65ed54423213f1a2e4732234f))
* **xhs:** upload Agent Skills to Xiaohongshu RedSkill ([#494](https://github.com/qiaopengjun5162/moonpub/issues/494)) ([b72a7b2](https://github.com/qiaopengjun5162/moonpub/commit/b72a7b28add56fc912730b31999cb803a3275155))


### Bug Fixes

* **errors:** 拆分非微信平台的浏览器失败码，吸收黑灯软件工厂反馈原则 ([#507](https://github.com/qiaopengjun5162/moonpub/issues/507)) ([c1bb67c](https://github.com/qiaopengjun5162/moonpub/commit/c1bb67cec8a1c825c88bd176d00e5a4946426df1))
* **gates:** 登记表声称的 flag 必须是 recipe 真跑的那条（两道格式门禁原来恒真） ([#506](https://github.com/qiaopengjun5162/moonpub/issues/506)) ([35dd0df](https://github.com/qiaopengjun5162/moonpub/commit/35dd0df999168048dabeef4529d57a6300dabd6e))
* **publish:** 快手描述上限改 500 并修复视频号图文真发 ([#495](https://github.com/qiaopengjun5162/moonpub/issues/495)) ([d510c55](https://github.com/qiaopengjun5162/moonpub/commit/d510c55b24789d20ca42b7ebeca2af3fe51cac5e))
* **xhs-skill-upload:** avoid obstructed clicks and surface dynamic toast errors ([#503](https://github.com/qiaopengjun5162/moonpub/issues/503)) ([0c61701](https://github.com/qiaopengjun5162/moonpub/commit/0c61701481aa4a96e10c85d7dcb0726bf6c1f971))
* **xhs-skill-upload:** retry login restore, wait for tags, classify failures ([#505](https://github.com/qiaopengjun5162/moonpub/issues/505)) ([52adcff](https://github.com/qiaopengjun5162/moonpub/commit/52adcffa35bbbbd81499c09e6ed22fc2f32d0a5e))
* **xhs:** replay saved session when skill-hub bounces to login ([#499](https://github.com/qiaopengjun5162/moonpub/issues/499)) ([e236daf](https://github.com/qiaopengjun5162/moonpub/commit/e236daf5c8ed1d0000e4480b192c613aea3032ad))

## [0.4.58](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.57...v0.4.58) (2026-12-17)


### Features

* **bili:** publish long-form articles from Markdown ([#487](https://github.com/qiaopengjun5162/moonpub/issues/487)) ([864aecf](https://github.com/qiaopengjun5162/moonpub/commit/864aecf61c9e01a47cca0ee228e99e9a210039b9))
* **bili:** publish long-form 专栏 articles from Markdown ([#487](https://github.com/qiaopengjun5162/moonpub/issues/487)) ([864aecf](https://github.com/qiaopengjun5162/moonpub/commit/864aecf61c9e01a47cca0ee228e99e9a210039b9))


### Bug Fixes

* **docs:** escape raw Liquid delimiters so the pages build passes ([#486](https://github.com/qiaopengjun5162/moonpub/issues/486)) ([d0c3d36](https://github.com/qiaopengjun5162/moonpub/commit/d0c3d36864de119d134b6ec17eafbce5e029fcf3))

## [0.4.57](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.56...v0.4.57) (2026-12-17)


### Features

* add bili image-post package to package-all and publish-all ([#481](https://github.com/qiaopengjun5162/moonpub/issues/481)) ([d204248](https://github.com/qiaopengjun5162/moonpub/commit/d204248c076ba0bb36184bffe9ca6547a555e245))
* **release:** reconcile published release assets ([#475](https://github.com/qiaopengjun5162/moonpub/issues/475)) ([ed6fe3d](https://github.com/qiaopengjun5162/moonpub/commit/ed6fe3df1866e6c0897f013a13c3c8ed3fc3aa28))
* **wechat-image:** add newspic preview/publish automation with full pre-publish settings ([#473](https://github.com/qiaopengjun5162/moonpub/issues/473)) ([1673eb8](https://github.com/qiaopengjun5162/moonpub/commit/1673eb81da4e945b6d15ca3bdb41c17f0a32705a))
* **wechat-image:** guard newspic publish with preview receipts and add inspect command ([#474](https://github.com/qiaopengjun5162/moonpub/issues/474)) ([83dbe76](https://github.com/qiaopengjun5162/moonpub/commit/83dbe769739a09e8e18c5e90b709d39c458689d0))


### Bug Fixes

* **douyin:** harden publish form filling and pre-publish verification ([#480](https://github.com/qiaopengjun5162/moonpub/issues/480)) ([25c16b8](https://github.com/qiaopengjun5162/moonpub/commit/25c16b8a0ee5a06cc2a642668f7376eea5b96584))
* **mutants:** re-pin the copy_risk exclusion coordinate drifted by [#471](https://github.com/qiaopengjun5162/moonpub/issues/471) ([#478](https://github.com/qiaopengjun5162/moonpub/issues/478)) ([b2da2ab](https://github.com/qiaopengjun5162/moonpub/commit/b2da2ab46db1959afeb9bb64776fd5d69a1cdadd))
* **rescue:** merge stranded worktree fixes and tighten clean ledger ([#476](https://github.com/qiaopengjun5162/moonpub/issues/476)) ([1e13bad](https://github.com/qiaopengjun5162/moonpub/commit/1e13bad4ecda0da5f89e3699f899a108504471e8))
* **xhs:** exclude unchecked in original-declaration modal and click the checkbox via DOM ([#477](https://github.com/qiaopengjun5162/moonpub/issues/477)) ([2345408](https://github.com/qiaopengjun5162/moonpub/commit/2345408aacf01587183f670d38772a3b80c8d244))


### Refactoring

* **copy_risk:** split mask_non_prose link-target loop behind a golden table ([#471](https://github.com/qiaopengjun5162/moonpub/issues/471)) ([694eb07](https://github.com/qiaopengjun5162/moonpub/commit/694eb07afebca6b3f051dbe3adcc6a85a4cb8b36))

## [0.4.56](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.55...v0.4.56) (2026-12-16)


### Features

* **kuaishou:** add browser fill lane and publish-all package gate ([#452](https://github.com/qiaopengjun5162/moonpub/issues/452)) ([447c6af](https://github.com/qiaopengjun5162/moonpub/commit/447c6af0b95991b6c9340835f9aba04a5bc36aa0))
* **kuaishou:** calibrate live image-text publish and add content-aware music/hotspot settings ([#462](https://github.com/qiaopengjun5162/moonpub/issues/462)) ([eaa76cd](https://github.com/qiaopengjun5162/moonpub/commit/eaa76cd74b7279ab43b9ad91d5979c118a6c2346))
* **package-all:** build four offline platform packages from one article ([#457](https://github.com/qiaopengjun5162/moonpub/issues/457)) ([c36e45e](https://github.com/qiaopengjun5162/moonpub/commit/c36e45ee0069622e72fe4fd0e2c4377a994d3389))
* **publish-all:** add --douyin-confirm-publish to publish on Douyin ([#447](https://github.com/qiaopengjun5162/moonpub/issues/447)) ([57a5a38](https://github.com/qiaopengjun5162/moonpub/commit/57a5a38254bcc1264504149196a305efa2e20d13))
* **publish-all:** add --kuaishou-confirm-publish to publish on Kuaishou ([#455](https://github.com/qiaopengjun5162/moonpub/issues/455)) ([7aeecc0](https://github.com/qiaopengjun5162/moonpub/commit/7aeecc0a8744906bbfe0d7cdaeb0065cd4987dfc))
* **publish:** split publish-all planning into a pure plan step and add --explain ([#461](https://github.com/qiaopengjun5162/moonpub/issues/461)) ([742bb10](https://github.com/qiaopengjun5162/moonpub/commit/742bb10458094670ff22f55d4ff77743af50444c))


### Bug Fixes

* **gates:** make the registered --selftest gates actually run ([#463](https://github.com/qiaopengjun5162/moonpub/issues/463)) ([4606466](https://github.com/qiaopengjun5162/moonpub/commit/4606466a1e7cee07b2efa914f56f64c369b8b91d))
* **http:** scrub OIDC, OAuth code and S3 presign credential keys ([#451](https://github.com/qiaopengjun5162/moonpub/issues/451)) ([699d1bb](https://github.com/qiaopengjun5162/moonpub/commit/699d1bb5c458ef0e7e8a65ef4126cbe6d227eed6))
* **http:** scrub percent-encoded query keys and multi-at userinfo ([#450](https://github.com/qiaopengjun5162/moonpub/issues/450)) ([34ded0d](https://github.com/qiaopengjun5162/moonpub/commit/34ded0da0c5b71e9b0aa4c65b9c91cc17be691fa))
* **tools:** make clean.toml's header count a reconciled figure, not a stale comment ([#460](https://github.com/qiaopengjun5162/moonpub/issues/460)) ([da2e149](https://github.com/qiaopengjun5162/moonpub/commit/da2e149c35aab79bdab54dee67188a583811a541))
* **youtube:** make oauth state unique within the same clock tick ([#446](https://github.com/qiaopengjun5162/moonpub/issues/446)) ([05862d1](https://github.com/qiaopengjun5162/moonpub/commit/05862d11f009ab1161a38ac4d69ab4dd3ad6c1df))


### Refactoring

* **cli:** parse_command 按域切分第七刀，publish 臂收进独立函数（275→258 行） ([#441](https://github.com/qiaopengjun5162/moonpub/issues/441)) ([005a3d2](https://github.com/qiaopengjun5162/moonpub/commit/005a3d28ea83b1005e78876d5bbf41f774f29eba))
* **cli:** parse_command 按域切分第六刀，render 臂收进独立函数（292→275 行） ([#439](https://github.com/qiaopengjun5162/moonpub/issues/439)) ([f129af9](https://github.com/qiaopengjun5162/moonpub/commit/f129af976e4e840b6c4e77fb857a1f597265d92a))
* **cover:** fold art direction categories into one data table ([#448](https://github.com/qiaopengjun5162/moonpub/issues/448)) ([05d487b](https://github.com/qiaopengjun5162/moonpub/commit/05d487b578eabc98ef1723f4243acbd81a06c044))
* **dotenv:** split load_dotenv into parse/apply behind a recorded golden test ([#458](https://github.com/qiaopengjun5162/moonpub/issues/458)) ([688c8c0](https://github.com/qiaopengjun5162/moonpub/commit/688c8c0b0b7232cfee3275d82d3b37c3ee20e77d))
* **preflight:** split extract_local_image_refs helpers behind a recorded golden table ([#466](https://github.com/qiaopengjun5162/moonpub/issues/466)) ([61ae7d4](https://github.com/qiaopengjun5162/moonpub/commit/61ae7d48ae2ccbe12aff4999c1292e4c34fc2e37))
* **radar:** extract extract_real_numbers helpers behind a recorded golden table ([#456](https://github.com/qiaopengjun5162/moonpub/issues/456)) ([27f6af9](https://github.com/qiaopengjun5162/moonpub/commit/27f6af9c139309faf1e49f5e681b698ef4b13783))
* **xhs:** extract collect_hashtags behind a recorded golden table ([#454](https://github.com/qiaopengjun5162/moonpub/issues/454)) ([3dfe0e5](https://github.com/qiaopengjun5162/moonpub/commit/3dfe0e5956ab518245d51ec9d27299de432029b1))

## [0.4.55](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.54...v0.4.55) (2026-12-16)


### Features

* **channels:** 视频号自动发布内核 --execute（校准门禁+shadow DOM 填传+发表安全闸+中立回执） ([#410](https://github.com/qiaopengjun5162/moonpub/issues/410)) ([53087e8](https://github.com/qiaopengjun5162/moonpub/commit/53087e89fd0ab2d56b4139022bebcf2ef0f4d6ff))
* **douyin:** 真机补齐 douyin-publish 填表+发布+发布设置（声明/封面/音乐/热点/合集/话题标签） ([#417](https://github.com/qiaopengjun5162/moonpub/issues/417)) ([62eb7c1](https://github.com/qiaopengjun5162/moonpub/commit/62eb7c13556d455e17e7abe7d34d406ad42e3003))
* **douyin:** 音乐搜索词按内容指定（--music 入包），缺省取默认/热门第一首 ([#433](https://github.com/qiaopengjun5162/moonpub/issues/433)) ([a9b8970](https://github.com/qiaopengjun5162/moonpub/commit/a9b89709d890cf3024cdebf9d209885cc5fe9ff1))
* **publish:** unify cross-platform publish ledger with publish-status and publish-all ([#424](https://github.com/qiaopengjun5162/moonpub/issues/424)) ([0cdb863](https://github.com/qiaopengjun5162/moonpub/commit/0cdb863770dba4f6b981e598dc07d9314458abd1))


### Bug Fixes

* **ai:** give the AI channel its own error codes and reject truncated output ([#427](https://github.com/qiaopengjun5162/moonpub/issues/427)) ([baff1b4](https://github.com/qiaopengjun5162/moonpub/commit/baff1b4c223eb9da42fa7271006b70ea87b7a27a))
* **cards,xhs:** measured card fit, error attribution, xhs source dedupe and original declaration ([#414](https://github.com/qiaopengjun5162/moonpub/issues/414)) ([5336070](https://github.com/qiaopengjun5162/moonpub/commit/5336070c28733a3a12850765d52149223ecb94bd))
* **douyin:** 标题 20 字符上限改为硬闸（包 passed + 发布前拒绝） ([#419](https://github.com/qiaopengjun5162/moonpub/issues/419)) ([4975cf9](https://github.com/qiaopengjun5162/moonpub/commit/4975cf9d72aeba84506e29cefebe9215dc0f8215))
* **help:** rename Publish group to platform backends ([#423](https://github.com/qiaopengjun5162/moonpub/issues/423)) ([635d240](https://github.com/qiaopengjun5162/moonpub/commit/635d240fac88624c02a61742f9d2512b9266d533))
* **kuaishou:** 裸经纬度数值对命中坐标硬门 ([#413](https://github.com/qiaopengjun5162/moonpub/issues/413)) ([19f4fee](https://github.com/qiaopengjun5162/moonpub/commit/19f4fee823008aac631f2a1b7bd52263b8d3a4a7))
* **mutants:** re-pin ai.rs exclusion coordinates that drifted to zero hits ([#430](https://github.com/qiaopengjun5162/moonpub/issues/430)) ([9e59474](https://github.com/qiaopengjun5162/moonpub/commit/9e5947420ae15caf407be77449cb0258b264ba9e))


### Refactoring

* **cli:** parse_command 按域切分第三刀，草稿链路三条 arm 收进独立函数（399→358 行） ([#420](https://github.com/qiaopengjun5162/moonpub/issues/420)) ([0fce0bd](https://github.com/qiaopengjun5162/moonpub/commit/0fce0bdbb2cbe5180e60940358f8a5114561f312))
* **cli:** parse_command 按域切分第五刀，init 臂收进独立函数（309→292 行） ([#432](https://github.com/qiaopengjun5162/moonpub/issues/432)) ([e379f3b](https://github.com/qiaopengjun5162/moonpub/commit/e379f3b04da8701e0180763c40c8b26483e12365))
* **cli:** parse_command 按域切分第四刀，configure 族两条 arm 收进独立函数（358→309 行） ([#429](https://github.com/qiaopengjun5162/moonpub/issues/429)) ([b79326c](https://github.com/qiaopengjun5162/moonpub/commit/b79326cdc7e688df0dced47993fb9a7d790c4482))

## [0.4.54](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.53...v0.4.54) (2026-12-15)


### Features

* **cards:** 文章一步到卡片包（cards --png / xhs-package --cards / --allow-terms） ([#376](https://github.com/qiaopengjun5162/moonpub/issues/376)) ([a285338](https://github.com/qiaopengjun5162/moonpub/commit/a285338493bad0356b734e7e4de7c18bf64cef0b))
* **channels:** 从合规包派生视频号离线发布计划（门禁+中立回执） ([#408](https://github.com/qiaopengjun5162/moonpub/issues/408)) ([fa75933](https://github.com/qiaopengjun5162/moonpub/commit/fa75933928aab65ed78d46b96e3693e956b5489d))
* **channels:** 新增视频号只读诊断 channels-doctor ([#387](https://github.com/qiaopengjun5162/moonpub/issues/387)) ([a44feab](https://github.com/qiaopengjun5162/moonpub/commit/a44feaba1cc9bcfe7d9005c32251fe60c45aada6))
* **channels:** 新增视频号图文动态离线合规包 channels-image-post ([#397](https://github.com/qiaopengjun5162/moonpub/issues/397)) ([dd25cb1](https://github.com/qiaopengjun5162/moonpub/commit/dd25cb145213f21dd218fe5e057e412d93626a63))
* **channels:** 新增视频号离线合规包 channels-package ([#391](https://github.com/qiaopengjun5162/moonpub/issues/391)) ([33c5e83](https://github.com/qiaopengjun5162/moonpub/commit/33c5e83c30840f9f3f5a96b2726a7634f53ec0ee))
* **channels:** 视频号发表页只读 DOM 探测 channels-publish --probe ([#400](https://github.com/qiaopengjun5162/moonpub/issues/400)) ([629f9f8](https://github.com/qiaopengjun5162/moonpub/commit/629f9f80bc7b1880e9cfe8aa23bf6502f641f4c0))
* **douyin:** 抖音图文合规包 + 浏览器自动填表（停在发布前） ([#401](https://github.com/qiaopengjun5162/moonpub/issues/401)) ([5d20d1d](https://github.com/qiaopengjun5162/moonpub/commit/5d20d1d564f6b4d33b082e331a655ac7c0aa6994))
* **kuaishou:** 新增离线合规包生成器，不登录不上传不发布 ([#394](https://github.com/qiaopengjun5162/moonpub/issues/394)) ([24ad3a8](https://github.com/qiaopengjun5162/moonpub/commit/24ad3a8f389496064485e776f8397e494a710ef8))
* **preflight:** `--links` 外链可达性探测（默认零出站、只 warn 不拦） ([#375](https://github.com/qiaopengjun5162/moonpub/issues/375)) ([8ee65ed](https://github.com/qiaopengjun5162/moonpub/commit/8ee65edae1f9271293f0e9101b1ccbd384131d80))
* **quote:** 一张封面图 + 一句原文就够（--cover / --title / --heading / --subheading） ([#368](https://github.com/qiaopengjun5162/moonpub/issues/368)) ([a290624](https://github.com/qiaopengjun5162/moonpub/commit/a290624418b22fc1b37ac0047fe793e8284c4ad3))
* **quote:** 把参考号的引文版式固化成 `layout: quote` ([#364](https://github.com/qiaopengjun5162/moonpub/issues/364)) ([7f1fbc5](https://github.com/qiaopengjun5162/moonpub/commit/7f1fbc5bcf09596484bbfffd2891eebddef6c717))
* **receipt:** 立中立回执契约，把 xhs 裸 published 收成 Execution::Published（附 mutants.sh 假绿修复） ([#374](https://github.com/qiaopengjun5162/moonpub/issues/374)) ([f2e63a2](https://github.com/qiaopengjun5162/moonpub/commit/f2e63a296d74658b16e90e4fa67a453a24e275f7))
* **tools:** 新增 landed-check 分支落地判据（三向 blob 比对，squash 后仍可判） ([#381](https://github.com/qiaopengjun5162/moonpub/issues/381)) ([7079eeb](https://github.com/qiaopengjun5162/moonpub/commit/7079eeb7a664d5543e4ba9c98df6629b2b5672ce))
* **wechat-image:** 一条命令把本地图片发成公众号贴图消息 ([#402](https://github.com/qiaopengjun5162/moonpub/issues/402)) ([5820a00](https://github.com/qiaopengjun5162/moonpub/commit/5820a001b89563ab90a0f9b35b536f01faab2542))
* **wiki:** add moonpub wiki import ([#369](https://github.com/qiaopengjun5162/moonpub/issues/369)) ([77c8636](https://github.com/qiaopengjun5162/moonpub/commit/77c86366d9b4f07d9ea275843e55291ef5061ccb))
* **youtube:** 两条发布车道 — 有 OAuth 走 Data API v3，缺凭据落 Studio 自动化（默认不发布） ([#405](https://github.com/qiaopengjun5162/moonpub/issues/405)) ([d428990](https://github.com/qiaopengjun5162/moonpub/commit/d42899031a5e113c6f8224e264eb92b0427ec38e))
* 出站链路脱敏与 bili 轮落地，附 invariants 重编号和变异排除第四次重钉 ([#372](https://github.com/qiaopengjun5162/moonpub/issues/372)) ([36e15df](https://github.com/qiaopengjun5162/moonpub/commit/36e15dff58a7bc7bca2b71bbad5fcc3fac033585))


### Bug Fixes

* **gates:** bind verification evidence to the commit, not the checkout ([#366](https://github.com/qiaopengjun5162/moonpub/issues/366)) ([2301b91](https://github.com/qiaopengjun5162/moonpub/commit/2301b917101f3b2f91dfd40db9dde7caf8111c6b))
* **images:** 快手包改为复用 image_frame 底座，并补上「不许有第二处编码器」的机检 ([#403](https://github.com/qiaopengjun5162/moonpub/issues/403)) ([88cc037](https://github.com/qiaopengjun5162/moonpub/commit/88cc0376c7ffef6469d08777613e3510434f6dba))
* **quote:** 引文短文补回标准结尾，只去掉入群二维码 ([#370](https://github.com/qiaopengjun5162/moonpub/issues/370)) ([0ce2494](https://github.com/qiaopengjun5162/moonpub/commit/0ce24940c70e4a7bacc0d6831e362c673810e098))
* **scripts:** 变异差量档按 merge-base 取，堵住静默错范围（附变异轮 7 个变异体完整取证） ([#380](https://github.com/qiaopengjun5162/moonpub/issues/380)) ([1a1f429](https://github.com/qiaopengjun5162/moonpub/commit/1a1f429d093b9ca70eb5e64f4356172eaca42b1a))


### Refactoring

* **cli:** parse_command 按域切分第一刀，cover 族收进独立函数（478→429 行） ([#406](https://github.com/qiaopengjun5162/moonpub/issues/406)) ([5885a63](https://github.com/qiaopengjun5162/moonpub/commit/5885a633c1da360270640554b80d2985ea7661be))
* **cli:** parse_command 按域切分第二刀，xhs 族收进独立函数（429→386 行） ([#407](https://github.com/qiaopengjun5162/moonpub/issues/407)) ([683d5f4](https://github.com/qiaopengjun5162/moonpub/commit/683d5f41459a0d989976c0cbb49974115754d257))
* **cli:** 代码形态棘轮门禁 + parse_command 声明式扫描（885→467 行） ([#392](https://github.com/qiaopengjun5162/moonpub/issues/392)) ([9260037](https://github.com/qiaopengjun5162/moonpub/commit/92600376aa3d7251da3bb8e8e082cbd3822b1945))
* **image-frame:** 把画框重编码从 xhs 抽成底座，并用 main 实测 hash 钉住对外字节 ([#396](https://github.com/qiaopengjun5162/moonpub/issues/396)) ([7dc6868](https://github.com/qiaopengjun5162/moonpub/commit/7dc6868598a73de7c2fe5b94a16909874cea340f))

## [0.4.53](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.52...v0.4.53) (2026-12-13)


### Features

* absorb external AI-workflow ideas into copy-quality and radar guards ([#361](https://github.com/qiaopengjun5162/moonpub/issues/361)) ([d60fe8d](https://github.com/qiaopengjun5162/moonpub/commit/d60fe8d8f42eaba4cfb971bedb693d961d9d026d))


### Bug Fixes

* **gates:** red-gate release PRs that list the same work twice ([#360](https://github.com/qiaopengjun5162/moonpub/issues/360)) ([7f59e4d](https://github.com/qiaopengjun5162/moonpub/commit/7f59e4d173d2dce8c593e35ae46da926b7ac3359))

## [0.4.52](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.51...v0.4.52) (2026-12-13)


### Features

* **radar:** 新增 radar velocity 增速榜并把 YouTube 播放量落成结构化 views ([3de37c7](https://github.com/qiaopengjun5162/moonpub/commit/3de37c77e1ba694e32f65dfcbbe7be76fff66bfe))
* **radar:** 新增 radar velocity 增速榜并把 YouTube 播放量落成结构化 views ([fc670ea](https://github.com/qiaopengjun5162/moonpub/commit/fc670ea89d34ab6c926c239df1143601e9f91798))


### Bug Fixes

* **gates:** scope release-PR content checks to changelog-visible commits ([#357](https://github.com/qiaopengjun5162/moonpub/issues/357)) ([ee7cf88](https://github.com/qiaopengjun5162/moonpub/commit/ee7cf88981bfec8d3948a83ee37a12ad3c8a36a2))

## [0.4.51](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.50...v0.4.51) (2026-12-13)


### Bug Fixes

* **gates:** refuse release PRs that publish nothing new ([#352](https://github.com/qiaopengjun5162/moonpub/issues/352)) ([015e8be](https://github.com/qiaopengjun5162/moonpub/commit/015e8be4782e3861059f9eeea9c9ccf1eb44d929))

## [0.4.50](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.49...v0.4.50) (2026-12-13)


### Features

* **radar:** 新增 v2ex 与 github-search 两个读取入口 ([340c9e3](https://github.com/qiaopengjun5162/moonpub/commit/340c9e3a55048e88df54e4193d0bc16325f61162))
* **radar:** 新增 v2ex 与 github-search 两个读取入口 ([1f749b6](https://github.com/qiaopengjun5162/moonpub/commit/1f749b65e195d18e0b2e2467903adf8bfbfc1462))

## [0.4.49](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.48...v0.4.49) (2026-12-13)


### Features

* **ai:** 草稿提示先判断再动笔，未决问题落 frontmatter ([8aad46a](https://github.com/qiaopengjun5162/moonpub/commit/8aad46af3f9819fbe90e177291a212d524012ed0))
* **ai:** 草稿提示先判断再动笔，未决问题落 frontmatter ([1629505](https://github.com/qiaopengjun5162/moonpub/commit/162950578972cb9f9b02bb77b1a65fe4e12471b9))
* **xhs:** xhs-keywords 给每个下拉词打本地意图标签 ([008725c](https://github.com/qiaopengjun5162/moonpub/commit/008725cc9b9aa655fcdb659ba09012ebab4d9e1d))

## [0.4.48](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.47...v0.4.48) (2026-12-13)


### Features

* **xhs:** read-only search suggestions with `xhs-keywords` ([4db2bbd](https://github.com/qiaopengjun5162/moonpub/commit/4db2bbdb2d149218d52a16a440b7bcc8bd7606ea))

## [0.4.47](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.46...v0.4.47) (2026-12-13)


### Features

* **radar:** read YouTube search results from the embedded ytInitialData ([660d7b0](https://github.com/qiaopengjun5162/moonpub/commit/660d7b0d8f1f8011554f8e5498f4938d29208f1d))
* **xhs:** read-only account diagnosis with `xhs-analyze` ([0a1195f](https://github.com/qiaopengjun5162/moonpub/commit/0a1195f2eda97567e955f31f34755e2f39a16289))
* YouTube search in radar and read-only xhs-analyze ([ab55032](https://github.com/qiaopengjun5162/moonpub/commit/ab5503283b1ee0bb4dd991e5fef630c2e307a17f))


### Bug Fixes

* **mutants:** re-pin drifted exclude coordinates and re-record evidence ([#336](https://github.com/qiaopengjun5162/moonpub/issues/336)) ([3a0c354](https://github.com/qiaopengjun5162/moonpub/commit/3a0c354d4e91b5b25bef864995de832b05bed415))

## [0.4.46](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.45...v0.4.46) (2026-12-12)


### Features

* **bili:** add bilibili web integration for reads, video submit and image dynamics ([2b8086f](https://github.com/qiaopengjun5162/moonpub/commit/2b8086f22696ecf4721ecb63ef7375dac381dfa8))
* **copy-risk:** warn on advertising-law wording in preflight ([c18a9c2](https://github.com/qiaopengjun5162/moonpub/commit/c18a9c27a9331e71c82f24d7e58cb8840da14f6b))
* **mcp:** replace the fastmcp server with a zero-dependency Rust bin ([dd77dd6](https://github.com/qiaopengjun5162/moonpub/commit/dd77dd65e9270924e60c0433045c61980720af34))
* **radar:** register list platforms and report HTTP status on empty scrapes ([#325](https://github.com/qiaopengjun5162/moonpub/issues/325)) ([33bd1ee](https://github.com/qiaopengjun5162/moonpub/commit/33bd1eea78437d817b19e2385ad7d3a5547dddb7))
* **xhs:** let xhs-package accept human-written copy, still guarded ([#323](https://github.com/qiaopengjun5162/moonpub/issues/323)) ([606abd5](https://github.com/qiaopengjun5162/moonpub/commit/606abd50b390471061759c780669c5cc97510036))
* **xhs:** surface copy_risk in the package checks without blocking ([cd9d30b](https://github.com/qiaopengjun5162/moonpub/commit/cd9d30b5d01b0c209d44d4458ead6e2272874f99))
* **xhs:** trusted tab click, image input marking, and published verdict ([5ed6ffa](https://github.com/qiaopengjun5162/moonpub/commit/5ed6ffa58aba6d929b869295ad785345a050c3e2))


### Bug Fixes

* **cover:** resolve cover thumb and orphan scan via COVER_EXTENSIONS ([570f78c](https://github.com/qiaopengjun5162/moonpub/commit/570f78c314040092170d9d6429cc47faa98c4f82))
* **wechat:** reject a draft json without articles instead of panicking ([62996b7](https://github.com/qiaopengjun5162/moonpub/commit/62996b7f8a034bbc7b939e715e64aa8191fec62a))
* **xhs:** stage images in a temp dir and record CDP events while waiting for the editor ([af00640](https://github.com/qiaopengjun5162/moonpub/commit/af006400da983ab714d40acdffd01ae18f5c7507))


### Refactoring

* **invariants:** move invariant checker into Rust bin ([#322](https://github.com/qiaopengjun5162/moonpub/issues/322)) ([8ab12fe](https://github.com/qiaopengjun5162/moonpub/commit/8ab12fe6c4fc43fe494300e96d4ca58e5e8a8afb))
* **xhs:** move evidence freshness checker into Rust bin ([#320](https://github.com/qiaopengjun5162/moonpub/issues/320)) ([d77ea4f](https://github.com/qiaopengjun5162/moonpub/commit/d77ea4f3fc89177064490c32b5a1289059b77d4a))

## [0.4.45](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.44...v0.4.45) (2026-12-12)


### Features

* native Rust photo/xhs packaging and gate checkers ([#318](https://github.com/qiaopengjun5162/moonpub/issues/318)) ([070a10e](https://github.com/qiaopengjun5162/moonpub/commit/070a10e854d3a7f84b66e58028c3dbe41fa35697))


### Bug Fixes

* **radar:** dedupe trend samples at the single read entry ([#317](https://github.com/qiaopengjun5162/moonpub/issues/317)) ([7a67321](https://github.com/qiaopengjun5162/moonpub/commit/7a67321aa4bd65c3783e0d9bbaf7daeb26ab495c))


### Refactoring

* **yaml:** consolidate three frontmatter escapers into one authority ([#313](https://github.com/qiaopengjun5162/moonpub/issues/313)) ([ac28ae9](https://github.com/qiaopengjun5162/moonpub/commit/ac28ae91be31c51f69e4d3fc6f9facafa0f5a9f5))

## [0.4.44](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.43...v0.4.44) (2026-12-11)


### Bug Fixes

* **cover:** decode covers by content, not by extension ([#305](https://github.com/qiaopengjun5162/moonpub/issues/305)) ([c6a2cb8](https://github.com/qiaopengjun5162/moonpub/commit/c6a2cb860e10f90ebebac6356d2e0181288f4411))
* **xhs:** make "is this evidence still valid" a check, not a memory ([#309](https://github.com/qiaopengjun5162/moonpub/issues/309)) ([ff63e1d](https://github.com/qiaopengjun5162/moonpub/commit/ff63e1d9a279bb87588152d3a67832645a2b63ba))

## [0.4.43](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.42...v0.4.43) (2026-12-11)


### Features

* **xhs:** keep a publish ledger so a command rerun cannot post twice ([ff92f4f](https://github.com/qiaopengjun5162/moonpub/commit/ff92f4fb713c84b303d058496a6ff0cc15187e25))


### Bug Fixes

* **xhs:** hit-test the publish button before clicking it ([0afe021](https://github.com/qiaopengjun5162/moonpub/commit/0afe021160af7936f553acad8c799aa19c5995c7))
* **xhs:** measure titles with the platform's ruler, not char count ([1238caa](https://github.com/qiaopengjun5162/moonpub/commit/1238caa12f2cdf7a5164da889a44d2cd0adde78c))
* **xhs:** send real Enter for line breaks and keep topic tags in body ([4308d53](https://github.com/qiaopengjun5162/moonpub/commit/4308d537c4c3e57a44510be4cb88666304acfd1c))
* **xhs:** switch to image tab and enter edit view before filling ([9278b14](https://github.com/qiaopengjun5162/moonpub/commit/9278b142219f0db12a664735289239816bd20d34))
* **xhs:** verify publish landing before reporting success; click real publish control ([2bb52cf](https://github.com/qiaopengjun5162/moonpub/commit/2bb52cf760c2f08ef399254e6226d99ce45ff16a))

## [0.4.42](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.41...v0.4.42) (2026-12-11)


### Features

* **xhs:** add automated Xiaohongshu publish channel with probe mode ([7360fea](https://github.com/qiaopengjun5162/moonpub/commit/7360fea00b8bf48384292de2e31e50fe04a97267))


### Bug Fixes

* **xhs:** treat login-page URL as not logged in, guard the predicate ([b7a63a8](https://github.com/qiaopengjun5162/moonpub/commit/b7a63a8fb8743f64027fafee4fb2de5f80e8100e))

## [0.4.41](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.40...v0.4.41) (2026-12-10)


### Bug Fixes

* **help:** keep the English help registry free of Chinese notes ([c2d3c89](https://github.com/qiaopengjun5162/moonpub/commit/c2d3c89f0e65976c089f98e7e44242aefb2447df))

## [0.4.40](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.39...v0.4.40) (2026-12-09)


### Bug Fixes

* **intake:** quote every Inbox frontmatter value written by intake video ([27e4086](https://github.com/qiaopengjun5162/moonpub/commit/27e4086ad6124f90c8a4f7c28ea726e2efef6db8))

## [0.4.39](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.38...v0.4.39) (2026-12-09)


### Features

* **intake:** 接 vkh，已归档的视频逐字稿不再转写第二遍 ([#289](https://github.com/qiaopengjun5162/moonpub/issues/289)) ([c63f562](https://github.com/qiaopengjun5162/moonpub/commit/c63f5621ac80805c580c12cef8a0da3894a62b9a))


### Bug Fixes

* **intake:** use the first materialized transcript candidate ([#291](https://github.com/qiaopengjun5162/moonpub/issues/291)) ([6df1d96](https://github.com/qiaopengjun5162/moonpub/commit/6df1d961b9932830ed4df2a071a4fa545b5b1fce))

## [0.4.38](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.37...v0.4.38) (2026-12-09)


### Refactoring

* **export:** split export.rs into export/mod.rs + zola.rs ([e6df0e0](https://github.com/qiaopengjun5162/moonpub/commit/e6df0e0def580f0db6716e69976be9ee497e7bf1))

## [0.4.37](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.36...v0.4.37) (2026-12-09)


### Bug Fixes

* **quote:** write explicit non-yellow cover_style so quote articles ship clean ([4eba290](https://github.com/qiaopengjun5162/moonpub/commit/4eba29046d19383651be82a6b2e2a7d1c44d92d5))

## [0.4.36](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.35...v0.4.36) (2026-12-09)


### Features

* **quote:** add --photos for a facts-only quote + photo collection ([533e83d](https://github.com/qiaopengjun5162/moonpub/commit/533e83d4009e7e84a70171d9c5138b774814f712))
* **quote:** turn one sentence into a short article with facts-only rules ([476465b](https://github.com/qiaopengjun5162/moonpub/commit/476465b87f2b9a04a54b61007bbf443f8502acf3))

## [0.4.35](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.34...v0.4.35) (2026-12-09)


### Features

* **audit:** flag blank text nodes between inline tags in layout-audit ([2ac7c16](https://github.com/qiaopengjun5162/moonpub/commit/2ac7c16bf4e848b028255f8de922d2a759989283))
* **config:** add [brand] defaults for cover style and tag ([18f604d](https://github.com/qiaopengjun5162/moonpub/commit/18f604de051a962f04f61fed63d89effc12d9e44))
* **cover:** add 1:1 share card via --square with short-title rules ([3db930d](https://github.com/qiaopengjun5162/moonpub/commit/3db930d4aa6dcd6fa180a28ffa6eb8daa608fa94))
* **evidence:** 验证证据绑定源码哈希，代码一改自动过期 ([79b49f7](https://github.com/qiaopengjun5162/moonpub/commit/79b49f7fe6ee858c7dd4adc55837b8b4dc207f61))
* **memoir:** 照片合集生成回忆录文章，配文只写可确认事实 ([feca9a4](https://github.com/qiaopengjun5162/moonpub/commit/feca9a4af99fea601b35365360933899a0a05407))
* **radar:** 标题建议的钩子改为从正文抽取，不再编造数字 ([d1018d7](https://github.com/qiaopengjun5162/moonpub/commit/d1018d7a2041df43eac43ff8626227ee79de5a7f))


### Bug Fixes

* **cdp:** 登录态落盘如实汇报，空 cookie 不再覆盖可用 session.json ([0e31d40](https://github.com/qiaopengjun5162/moonpub/commit/0e31d4025eb42fdd11f4a080df3a7a6ad6714166))
* **cli:** 前置开关不再被当成路径或 flag 值 ([16dfd5d](https://github.com/qiaopengjun5162/moonpub/commit/16dfd5d774904c6e8863d8cab111c98edf56d7dd))
* **deps:** 升级 serde_json 到 1.0.157，修复三个安全公告 ([0a5ca38](https://github.com/qiaopengjun5162/moonpub/commit/0a5ca3803ae7ed4f4873f2c12785dfef8e5f9cbc))
* **export:** date 严格校验，堵住 TOML 注入与路径穿越 ([0130c1a](https://github.com/qiaopengjun5162/moonpub/commit/0130c1a03a2587e56c01b70848c41fd56c503d9d))
* **fetch:** 按 host 判来源，封面扩展名清单收口为单一常量 ([760a3f6](https://github.com/qiaopengjun5162/moonpub/commit/760a3f6b109d54cc29c591eef43587c0719ca7aa))
* **http:** 出站请求统一到 http_client，补上缺失的读超时 ([1157b4d](https://github.com/qiaopengjun5162/moonpub/commit/1157b4d2a27195dcdcf7435e55a1d3a048b36c2d))
* **image_prep:** SVG 超容回退按字节命名后缀，压缩阶梯跳过重复编码 ([25222b5](https://github.com/qiaopengjun5162/moonpub/commit/25222b51809ce619ba89c338ddeb8dcaa6c45df7))
* **preflight:** 正文读不出来时不再谎报通过 ([cea7cad](https://github.com/qiaopengjun5162/moonpub/commit/cea7cad89a3c1aab8c5a4a46420b869f0455fb85))
* **push:** 状态记录失败不再静默，记不下 media_id 时回滚刚建的草稿 ([5868e97](https://github.com/qiaopengjun5162/moonpub/commit/5868e97d8a118a8d3e9d2b2b439366beeb35e3c1))
* **push:** 登录态过期在本地报错，微信域判定收口为后缀匹配 ([37cf86a](https://github.com/qiaopengjun5162/moonpub/commit/37cf86a3902d20bcec28cc7090652694b6521707))
* **render:** 摘要按 UTF-16 单位截断，封面扩展名只从 URL path 取 ([76cba14](https://github.com/qiaopengjun5162/moonpub/commit/76cba14661b207b70a31340c8ad9d30523fed8fe))


### Refactoring

* **upload:** 图片上传的 MIME、multipart 与校验收口成单一实现 ([4661b6a](https://github.com/qiaopengjun5162/moonpub/commit/4661b6a0f70554f65276579ed07c594942d9fc1b))

## [0.4.34](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.33...v0.4.34) (2026-11-30)


### Features

* **plugin:** 命令面板新增「为当前文章生成封面」，一键出 PNG ([98e50a3](https://github.com/qiaopengjun5162/moonpub/commit/98e50a3ab488a6336dc4f58588627bf061fa1834))
* **render:** 用 .render.json 记录产物溯源，新鲜度判断从「推断」改成「对账」 ([397ba31](https://github.com/qiaopengjun5162/moonpub/commit/397ba31765825c23016d3eb18555717071dddc33))


### Bug Fixes

* **docs:** 落地页能力数字对齐源码注册表，并加闸门防再次漂移 ([393ad31](https://github.com/qiaopengjun5162/moonpub/commit/393ad31d2c4642efb6afef9ff7b48a09bfa9c810))
* **release:** 查被扣住的 run 改用客户端按 head_sha 过滤，服务端 head_sha 对 PR run 返回 0 ([a421199](https://github.com/qiaopengjun5162/moonpub/commit/a4211999fb15de87d133b92a654217086547f465))

## [0.4.33](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.32...v0.4.33) (2026-11-30)


### Features

* **cover:** cover-gallery 把 22 个封面风格渲成一张样张总览图 ([64090c9](https://github.com/qiaopengjun5162/moonpub/commit/64090c9d4f56c9964bd1aef63c3e7e5fff62c1a4))
* **cover:** cover-safe-zone 把公众号裁切安全区从文档约束变成可执行检查 ([4e750fd](https://github.com/qiaopengjun5162/moonpub/commit/4e750fd2fe50334d368e39e2d15e328e485765b6))
* **health:** 一次巡检全部文章，并把「推了没记发」的稿子捞出来 ([35c58d6](https://github.com/qiaopengjun5162/moonpub/commit/35c58d699e2eab33cb0b4e4151cb07c4d5df3305))
* **layout-audit:** 根 section 缺 text-align 直接判失败，把公众号两端对齐拦在发布前 ([4f986e4](https://github.com/qiaopengjun5162/moonpub/commit/4f986e41f424ebfdc067ade7f973923cf6e36965))
* **push:** 自动把 SVG 光栅化、超限图压缩、摘要按 UTF-16 截断 ([27c8ace](https://github.com/qiaopengjun5162/moonpub/commit/27c8ace7cb89aa4bda1c7354ba08ba88ee239cfd))
* **test:** 补上变异测试与架构边界检查，「测试很扎实」不再是推断 ([6f3dc09](https://github.com/qiaopengjun5162/moonpub/commit/6f3dc09dd08585ac15c926068df5d1369077abaf))
* **theme:** 把「禁用黄色」做成三道闸门，不再只写在文档里 ([1bba296](https://github.com/qiaopengjun5162/moonpub/commit/1bba296be857d4c489f1aae1e53d4dcf90dd3cf9))
* 参考 tyrchen 补上重试、文件锁、图片去重三条失败路径 ([a5d1f3e](https://github.com/qiaopengjun5162/moonpub/commit/a5d1f3e290442cebd4df6a83dc80d82f3cda870a))


### Bug Fixes

* **deps:** resvg 0.45 → 0.50，把未维护的字体栈换成 harfrust/skrifa ([e723c69](https://github.com/qiaopengjun5162/moonpub/commit/e723c6913ee1c5a0352a31bda3c223a9aa8f48fb))
* **image_prep:** SVG 默认字体族改成数据库里真实存在的那个 ([70e5483](https://github.com/qiaopengjun5162/moonpub/commit/70e5483272b0d2f6f46447e97af095373e4eeb5d))
* **image_prep:** 没有字体时 SVG 文字会静默消失，现在会提示 ([336fd8a](https://github.com/qiaopengjun5162/moonpub/commit/336fd8a0aaac0d2344c718d6c5020b1bda02cba1))
* **mutants:** mktemp -t 在 GNU coreutils 上直接报错，改用带 X 的路径模板 ([35c6992](https://github.com/qiaopengjun5162/moonpub/commit/35c69927510d92c257ce03868e9609336fee7bdd))
* **render:** 引用块与正文根 section 显式左对齐，微信两端对齐不再拉散短行 ([84d99f9](https://github.com/qiaopengjun5162/moonpub/commit/84d99f97f226a94be1461a1bc0fb46e4243d235d))
* **test:** 每周变异测试改成「改动行 + 单片上限」，让时长可预测 ([3a6b3d8](https://github.com/qiaopengjun5162/moonpub/commit/3a6b3d83cc73d6063d3cae36db9ab7e2bb804dea))

## [0.4.32](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.31...v0.4.32) (2026-11-27)


### Bug Fixes

* **export:** 导出的博客日期是 1970、摘要是标题、分类硬编码、图片全断链 ([#276](https://github.com/qiaopengjun5162/moonpub/issues/276)) ([e766a91](https://github.com/qiaopengjun5162/moonpub/commit/e766a91cf5e3e36b020f7ae9a002292891bcfc50))

## [0.4.31](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.30...v0.4.31) (2026-11-26)


### Bug Fixes

* **cover:** blueprint 封面设了 cover_tag 就不再盖 ARCHITECTURE 章 ([#272](https://github.com/qiaopengjun5162/moonpub/issues/272)) ([2ccffee](https://github.com/qiaopengjun5162/moonpub/commit/2ccffee8f9975c4430dfc1eb89ff8d8943146b2f))
* **theme:** mist 正文与图片垫底改纯白，去掉微信里那块白灰色带 ([#274](https://github.com/qiaopengjun5162/moonpub/issues/274)) ([23890bb](https://github.com/qiaopengjun5162/moonpub/commit/23890bb6fbcf0a7ceb43e75f3b55494e79fa1225))

## [0.4.30](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.29...v0.4.30) (2026-11-26)


### Bug Fixes

* **login:** 扫码等待时长可由 MOONPUB_LOGIN_TIMEOUT_SECS 拉长，超时文案改用真实秒数 ([#270](https://github.com/qiaopengjun5162/moonpub/issues/270)) ([6945ff9](https://github.com/qiaopengjun5162/moonpub/commit/6945ff9b36af2bb91f32a61f63dd3b115783f5c2))

## [0.4.29](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.28...v0.4.29) (2026-11-25)


### Bug Fixes

* **publish:** 复核落到别的草稿时点名说破，不再和「没保存」混为一谈 ([40fb4b7](https://github.com/qiaopengjun5162/moonpub/commit/40fb4b704138e754d17f70ff06eea1d322aad535))
* **publish:** 复核读空时重载重读一遍，并把「没渲染」与「没保存」分开说 ([77c9ebd](https://github.com/qiaopengjun5162/moonpub/commit/77c9ebd31995e07518e619719b5038ec5f1b5d3b))

## [0.4.28](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.27...v0.4.28) (2026-11-25)


### Bug Fixes

* **publish:** 复核结论接进收尾输出，不再「四项全 ⚠」之后打 ✓ done ([f7a6d0c](https://github.com/qiaopengjun5162/moonpub/commit/f7a6d0c0fbadc8084755937979eb5afbdfcc61ea))

## [0.4.27](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.26...v0.4.27) (2026-11-25)


### Bug Fixes

* **cover:** 封面风格名写错改为硬失败，不再静默回退 editorial ([61ec0e2](https://github.com/qiaopengjun5162/moonpub/commit/61ec0e2680f6bef865864b7e92c28b252a7e647f))

## [0.4.26](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.25...v0.4.26) (2026-11-25)


### Bug Fixes

* **render:** 块底色改用 theme.block_bg，修深色主题总结块白底浅字 ([#262](https://github.com/qiaopengjun5162/moonpub/issues/262)) ([72f9e88](https://github.com/qiaopengjun5162/moonpub/commit/72f9e88dca30d961804498b4fbeae9f2c051d366))

## [0.4.25](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.24...v0.4.25) (2026-11-23)


### Bug Fixes

* **release:** 更正 [#257](https://github.com/qiaopengjun5162/moonpub/issues/257) 写错的退出码——`gh pr checks` 空列表是 exit 1，不是 0 ([#258](https://github.com/qiaopengjun5162/moonpub/issues/258)) ([dff03ec](https://github.com/qiaopengjun5162/moonpub/commit/dff03ec2710236def23db157b947fb45b2fc00ff))

## [0.4.24](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.23...v0.4.24) (2026-11-23)


### Refactoring

* **cover:** 按职责拆成 mod/styles/ai/capture 四个文件 ([#246](https://github.com/qiaopengjun5162/moonpub/issues/246)) ([0e8a0bb](https://github.com/qiaopengjun5162/moonpub/commit/0e8a0bb1e75b7e2b0bf06a3d0df1281337d2ba42))
* **init:** 把 stdin 抽成 WizardIo，行覆盖 26.46% 到 95.36% ([#253](https://github.com/qiaopengjun5162/moonpub/issues/253)) ([7c9f9fd](https://github.com/qiaopengjun5162/moonpub/commit/7c9f9fd1216054ae713a33890b2e577e6fb2a075))
* **publish:** 把 configure 的步骤序列变成数据，行覆盖 12.68% 到 33.17% ([#252](https://github.com/qiaopengjun5162/moonpub/issues/252)) ([2808885](https://github.com/qiaopengjun5162/moonpub/commit/2808885d08f1ed1262e009c1aa26093f8d628290))
* **ship:** 拆出凭据/封面/落盘 helper，行覆盖 24% 到 57% ([#250](https://github.com/qiaopengjun5162/moonpub/issues/250)) ([49b24b1](https://github.com/qiaopengjun5162/moonpub/commit/49b24b1f126132cc0ea173d556f25c8eef055017))


### Reverts

* **ci:** 撤销跳过 release-please job 的 if，它会连 draft release 一起跳掉 ([57cd25b](https://github.com/qiaopengjun5162/moonpub/commit/57cd25b4918fceccde401e1c7ac1752e8714ae21))

## [0.4.23](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.22...v0.4.23) (2026-11-19)


### Bug Fixes

* **update-draft:** 推已有草稿前也校验产物新鲜度 ([a824844](https://github.com/qiaopengjun5162/moonpub/commit/a8248442384efc67a7a84a0d608653ad1506ed51))

## [0.4.22](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.21...v0.4.22) (2026-11-19)


### Bug Fixes

* **preview:** 打开前也校验产物新鲜度，别让人对着旧排版改代码 ([1fe0ad2](https://github.com/qiaopengjun5162/moonpub/commit/1fe0ad28d72d4e4c1f1f45d4b027293f2cfcaace))

## [0.4.21](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.20...v0.4.21) (2026-11-19)


### Bug Fixes

* **push:** --render 必须真的重渲，旧产物判据只看 style 属性 ([e12b433](https://github.com/qiaopengjun5162/moonpub/commit/e12b433ef658e1300eb31e3ebaf51b5bd770a458))

## [0.4.20](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.19...v0.4.20) (2026-11-19)


### Bug Fixes

* **push:** 推送前拦下过期产物，旧 white-space 或源比产物新都拒绝 ([ac799e6](https://github.com/qiaopengjun5162/moonpub/commit/ac799e68ed2de0c60350f126473417bd7aafd22a))

## [0.4.19](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.18...v0.4.19) (2026-11-19)


### Bug Fixes

* **codeblock:** 空白不再单独成节点，词间空格不会被后台删掉 ([#231](https://github.com/qiaopengjun5162/moonpub/issues/231)) ([c2da0d2](https://github.com/qiaopengjun5162/moonpub/commit/c2da0d200a34f38ca560e543d2f8928cc32e20ef))
* **layout:** 代码行显式归零 white-space，预检拦下 pre 系列旧产物 ([#228](https://github.com/qiaopengjun5162/moonpub/issues/228)) ([40421c5](https://github.com/qiaopengjun5162/moonpub/commit/40421c5f19bc0cf0f93a66a6362fb63832ff029f))
* **render:** 空主题名回落到默认主题，别再让渲染整条失败 ([#230](https://github.com/qiaopengjun5162/moonpub/issues/230)) ([868359c](https://github.com/qiaopengjun5162/moonpub/commit/868359cb1d08650ec0f69b9f6cb2cbc280b3a02e))

## [0.4.18](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.17...v0.4.18) (2026-11-19)


### Bug Fixes

* **security:** 转义按出口分口径，TOML / CSS / HTTP 头不再可注入 ([#225](https://github.com/qiaopengjun5162/moonpub/issues/225)) ([e1336e0](https://github.com/qiaopengjun5162/moonpub/commit/e1336e050fb031609abfb6baf3e29a98aefe6a14))

## [0.4.17](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.16...v0.4.17) (2026-11-19)


### Bug Fixes

* **footer:** 配置文案与二维码地址不再注入 HTML ([#223](https://github.com/qiaopengjun5162/moonpub/issues/223)) ([60b30aa](https://github.com/qiaopengjun5162/moonpub/commit/60b30aa4f97475e6b402fc0a7f36ee28c347eff2))

## [0.4.16](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.15...v0.4.16) (2026-11-19)


### Bug Fixes

* **cli:** cookie 模式没覆盖的命令不再把人送回起点 ([#207](https://github.com/qiaopengjun5162/moonpub/issues/207)) ([c021a04](https://github.com/qiaopengjun5162/moonpub/commit/c021a04dabc1a792505f90fb651a4b1638366f17))
* **cli:** delete-draft 不再退进一条跑不起来的通道 ([#208](https://github.com/qiaopengjun5162/moonpub/issues/208)) ([2ac4e54](https://github.com/qiaopengjun5162/moonpub/commit/2ac4e54e90ae81aebdf5d30b43ece376822708aa))
* **cli:** status 打印的路径能直接当下一条命令用，README 首屏一句话说清 ([#203](https://github.com/qiaopengjun5162/moonpub/issues/203)) ([deaeba3](https://github.com/qiaopengjun5162/moonpub/commit/deaeba38d995d7e71a4167cfca59acfd240342df))
* **cli:** 同一个文件不再有两种写法，工具印出的路径都能粘回自己的命令 ([#215](https://github.com/qiaopengjun5162/moonpub/issues/215)) ([2ea283f](https://github.com/qiaopengjun5162/moonpub/commit/2ea283fd9bf4b4b54e5c9d100906521427b2a1b0))
* **cli:** 推荐的下一步必须真能推进，check/new/render 都以 next 收尾 ([#204](https://github.com/qiaopengjun5162/moonpub/issues/204)) ([f138b53](https://github.com/qiaopengjun5162/moonpub/commit/f138b53dc13ab2d3cdefd99577ed0164d65f61b8))
* **cli:** 缺微信凭据不再是一句死胡同，doctor 终于看凭据 ([#206](https://github.com/qiaopengjun5162/moonpub/issues/206)) ([#206](https://github.com/qiaopengjun5162/moonpub/issues/206)) ([e18450d](https://github.com/qiaopengjun5162/moonpub/commit/e18450d4e658710fb42a3f6d448cfb25d3606176))
* **cli:** 裸跑 moonpub 的第一行就是该跑的命令 ([#205](https://github.com/qiaopengjun5162/moonpub/issues/205)) ([69c65da](https://github.com/qiaopengjun5162/moonpub/commit/69c65da3f5297b9ffeda4ab24500061a92446d21))
* **cli:** 非数字 media_id 是参数错误，不是通道错误 ([#209](https://github.com/qiaopengjun5162/moonpub/issues/209)) ([6881b26](https://github.com/qiaopengjun5162/moonpub/commit/6881b2693e8d056e43e02167900c50c185cdaccf))
* **codeblock:** 代码块不再依赖 white-space，公众号后台里不再一个 token 一行 ([#217](https://github.com/qiaopengjun5162/moonpub/issues/217)) ([ac54d9f](https://github.com/qiaopengjun5162/moonpub/commit/ac54d9ff0f1cd3132149906099c90cf11d3fa148))
* **codeblock:** 代码块里的空格改成 &nbsp;，公众号成品不再连成一片 ([#218](https://github.com/qiaopengjun5162/moonpub/issues/218)) ([d407a09](https://github.com/qiaopengjun5162/moonpub/commit/d407a0970ef88ed8a512cac39948ae6daffaee8a))
* **markdown:** ::: 块的正文也走块解析器，卡片里的代码块不再是行内 span ([#216](https://github.com/qiaopengjun5162/moonpub/issues/216)) ([e1f4c3c](https://github.com/qiaopengjun5162/moonpub/commit/e1f4c3cfbbceaaf24eb8e9978de5719fff83c940))
* **render:** href/src 里的危险协议换成 #，本地预览不再执行 javascript: ([#221](https://github.com/qiaopengjun5162/moonpub/issues/221)) ([3e367c6](https://github.com/qiaopengjun5162/moonpub/commit/3e367c63d29dab152a4929c69640347c2dd9f659))
* **render:** setext 标题不再印成空 &lt;mark&gt; 和半个 == ([#210](https://github.com/qiaopengjun5162/moonpub/issues/210)) ([b673f51](https://github.com/qiaopengjun5162/moonpub/commit/b673f514553e5bde94628e82bb45967283d40a54))
* **render:** 一段话不再被印成三段 ([#213](https://github.com/qiaopengjun5162/moonpub/issues/213)) ([5c9b014](https://github.com/qiaopengjun5162/moonpub/commit/5c9b014a0cf5896a7d9c432019c88b7217ab404e))
* **render:** 列表项的缩进续行不再掉成顶格段落 ([#212](https://github.com/qiaopengjun5162/moonpub/issues/212)) ([cd6309b](https://github.com/qiaopengjun5162/moonpub/commit/cd6309b4c646fa4da9596bb2b7392d8746bbbe2b))
* **render:** 引用块里的块级结构交回同一个块解析器，不再漏标记 ([#200](https://github.com/qiaopengjun5162/moonpub/issues/200)) ([7972114](https://github.com/qiaopengjun5162/moonpub/commit/79721144a2e649548cd79f7e100065ad4292ba36))
* **render:** 引用式链接不再把定义行印成正文，徽章按方括号嵌套配对 ([#202](https://github.com/qiaopengjun5162/moonpub/issues/202)) ([391cbf1](https://github.com/qiaopengjun5162/moonpub/commit/391cbf1ccd64894e678c52370632d8e634d87ccc))
* **render:** 正文里的 `<div>` 不再变成真标签，用户文本一律转义 ([#219](https://github.com/qiaopengjun5162/moonpub/issues/219)) ([88ea7a5](https://github.com/qiaopengjun5162/moonpub/commit/88ea7a5095d644d837e1ef010a1c4afb5b48c476))
* **render:** 波浪线围栏不再把代码煮成正文 ([#211](https://github.com/qiaopengjun5162/moonpub/issues/211)) ([5f91437](https://github.com/qiaopengjun5162/moonpub/commit/5f91437b6632ac53aed65596e2aba0ace0a25b94))
* **render:** 行内元素之间的空格落成 &nbsp;，成品里文字不再粘在一起 ([#220](https://github.com/qiaopengjun5162/moonpub/issues/220)) ([bdbb2e0](https://github.com/qiaopengjun5162/moonpub/commit/bdbb2e079493efe4c37c1c312a8edffdc4a5cbf7))
* **status:** 已推送的文章不再被当成「只渲染过」 ([#214](https://github.com/qiaopengjun5162/moonpub/issues/214)) ([22dc76b](https://github.com/qiaopengjun5162/moonpub/commit/22dc76b5eeef00a3323535bd36728fb48c0fce7c))

## [0.4.15](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.14...v0.4.15) (2026-11-18)


### Features

* **cli:** 帮助系统改为命令注册表驱动 ([#150](https://github.com/qiaopengjun5162/moonpub/issues/150)) ([3d73291](https://github.com/qiaopengjun5162/moonpub/commit/3d73291d3aba6a9b57fcc25f8a2e73358cd0f906))
* **cover:** fit cover text to the canvas and add series tag ([3c6cba2](https://github.com/qiaopengjun5162/moonpub/commit/3c6cba21eaad916af6810088353fe36fdd075a29))
* **cover:** read cover fields from frontmatter and size titles by length ([1a456b7](https://github.com/qiaopengjun5162/moonpub/commit/1a456b7bde1d0908bfefd9a4d03d55747712de57))
* **cover:** 封面风格可发现，并把写错的 cover_style 拦在发布前 ([#157](https://github.com/qiaopengjun5162/moonpub/issues/157)) ([e93e6ea](https://github.com/qiaopengjun5162/moonpub/commit/e93e6ea1d9f01c6aea64ec3dd86657b8449d6d98))
* **cover:** 新增 frontmatter cover_style，cover 与 ship 共用风格解析链 ([#154](https://github.com/qiaopengjun5162/moonpub/issues/154)) ([7c6378c](https://github.com/qiaopengjun5162/moonpub/commit/7c6378c3ef5ec54ca31cbdf2e809ab7f185fdd6c))
* **cover:** 新增 swiss-dark 风格，swiss 封面把「N 字节」提成数据锚点 ([#156](https://github.com/qiaopengjun5162/moonpub/issues/156)) ([0d28ce3](https://github.com/qiaopengjun5162/moonpub/commit/0d28ce3fbc0826697c007f3a9b5d2e15584b3380))
* **help:** `--json help` 输出命令注册表，不再把整段帮助文本塞进 {"output"} ([#155](https://github.com/qiaopengjun5162/moonpub/issues/155)) ([d41053e](https://github.com/qiaopengjun5162/moonpub/commit/d41053ea5b5e3e2eb57b02691496158cf576edfc))
* **help:** 让 error/v1 错误码在运行时可枚举 ([#164](https://github.com/qiaopengjun5162/moonpub/issues/164)) ([a6b6b37](https://github.com/qiaopengjun5162/moonpub/commit/a6b6b372da189dcbd48fae4fa5d350461ac57ce9))
* **init:** add --yes flag for non-interactive setup ([d9f88c0](https://github.com/qiaopengjun5162/moonpub/commit/d9f88c08eed46376a76becb0d556e43229edf397))
* **preflight:** flag missing cover image before push ([be24d2a](https://github.com/qiaopengjun5162/moonpub/commit/be24d2af78b5fd0fa50c0ac02ac263672663dcc9))
* **preflight:** 新增 --strict，让发布前质量门能卡住退出码 ([#161](https://github.com/qiaopengjun5162/moonpub/issues/161)) ([a747940](https://github.com/qiaopengjun5162/moonpub/commit/a7479407dfc6c46374a3f58fbe96663f7367a462))
* **protocol:** --json 失败路径补 error/v1 结构化错误对象 ([#163](https://github.com/qiaopengjun5162/moonpub/issues/163)) ([2e232de](https://github.com/qiaopengjun5162/moonpub/commit/2e232de0bd543326373997372a491fb1ee585d87))
* **protocol:** 失败对象补齐 first_check 与 lesson 指针 ([a5de1ba](https://github.com/qiaopengjun5162/moonpub/commit/a5de1babf240ddfb120b94662120a723442820c7))
* **protocol:** 失败对象补齐 first_check 与 lesson 指针 ([#191](https://github.com/qiaopengjun5162/moonpub/issues/191)) ([a5de1ba](https://github.com/qiaopengjun5162/moonpub/commit/a5de1babf240ddfb120b94662120a723442820c7))
* **protocol:** 给全部命令级 JSON 载荷补 schema_version ([#167](https://github.com/qiaopengjun5162/moonpub/issues/167)) ([712cf5b](https://github.com/qiaopengjun5162/moonpub/commit/712cf5bc7fb05749703bdb39dd1b419d64ee6081))
* **protocol:** 给诊断/状态类 JSON 载荷补 schema_version ([#166](https://github.com/qiaopengjun5162/moonpub/issues/166)) ([21e567c](https://github.com/qiaopengjun5162/moonpub/commit/21e567c1b41d0162fc8608bf83ad99ead41afdc7))
* **protocol:** 错误码带诊断与教训指针，工作流带命令白名单 ([f3a559d](https://github.com/qiaopengjun5162/moonpub/commit/f3a559d80687e496f5187eb4fd5c0288269ee0e4))
* **protocol:** 错误码带诊断与教训指针，工作流带命令白名单 ([#189](https://github.com/qiaopengjun5162/moonpub/issues/189)) ([f3a559d](https://github.com/qiaopengjun5162/moonpub/commit/f3a559d80687e496f5187eb4fd5c0288269ee0e4))


### Bug Fixes

* **article:** BOM 不再吞掉 frontmatter，写反的方括号不再让整篇崩溃 ([#186](https://github.com/qiaopengjun5162/moonpub/issues/186)) ([6f7217b](https://github.com/qiaopengjun5162/moonpub/commit/6f7217bd1f4bd755397bace4907a74e9b66507c2))
* **build:** 声明真实 MSRV 为 1.88，并在 CI 验证 ([#151](https://github.com/qiaopengjun5162/moonpub/issues/151)) ([a46a921](https://github.com/qiaopengjun5162/moonpub/commit/a46a921edab16f321fe1ba4fcd883d594d1445e6))
* **cli:** configure 拼错步骤名不再静默跳过 ([#179](https://github.com/qiaopengjun5162/moonpub/issues/179)) ([c081277](https://github.com/qiaopengjun5162/moonpub/commit/c0812777d52c909c744cc5c6833bb6874235eab7))
* **cli:** init 拒绝第二个位置参数，子命令 --help 扫描所有位置 ([#178](https://github.com/qiaopengjun5162/moonpub/issues/178)) ([147a147](https://github.com/qiaopengjun5162/moonpub/commit/147a147dc1413f14435e3d0087fbc164dd69a585))
* **cli:** intake 的 flag 与位置参数顺序无关，带值 selector 不再吞开关 ([#175](https://github.com/qiaopengjun5162/moonpub/issues/175)) ([8cd7a84](https://github.com/qiaopengjun5162/moonpub/commit/8cd7a84d06f9a2db2b408d1f67d1be6a1a904a2c))
* **cli:** radar 六个子命令统一收口，带值 flag 不再吞开关 ([#177](https://github.com/qiaopengjun5162/moonpub/issues/177)) ([1e44aa8](https://github.com/qiaopengjun5162/moonpub/commit/1e44aa8082e6ccc1a2ff9490aa000bf445a39582))
* **cli:** 位置参数与布尔 flag 顺序无关 ([#168](https://github.com/qiaopengjun5162/moonpub/issues/168)) ([2b76a57](https://github.com/qiaopengjun5162/moonpub/commit/2b76a5745cf402c6c751e9c0daeffe2f95f89bf2))
* **cli:** 后置 --json 在 help / version 上不再静默失效 ([#162](https://github.com/qiaopengjun5162/moonpub/issues/162)) ([d652527](https://github.com/qiaopengjun5162/moonpub/commit/d6525277a6ffb692e35b49e7b4cb931a302fb5d1))
* **cli:** 固定参数个数命令不再静默吞掉多余参数 ([#173](https://github.com/qiaopengjun5162/moonpub/issues/173)) ([7f0b903](https://github.com/qiaopengjun5162/moonpub/commit/7f0b90380b1f0ebc034886e1818cb503cf0e0a2e))
* **cli:** 带值 flag 命令支持 flag 前置且不再静默吞参数 ([#171](https://github.com/qiaopengjun5162/moonpub/issues/171)) ([dd34102](https://github.com/qiaopengjun5162/moonpub/commit/dd3410211a1ef32414a61933f3fc85529e1b6625))
* **cli:** 自由文本命令不再把标题砍成第一个词，手写循环也不再吞参数 ([#174](https://github.com/qiaopengjun5162/moonpub/issues/174)) ([2f1962d](https://github.com/qiaopengjun5162/moonpub/commit/2f1962d5291695e7b2b9cf33c9012908a3199246))
* **cli:** 配置发现不再按「第一个非 flag token」猜路径 ([#176](https://github.com/qiaopengjun5162/moonpub/issues/176)) ([a2fa930](https://github.com/qiaopengjun5162/moonpub/commit/a2fa9307053212332c4f5a52dd6ce57f58855781))
* **cli:** 零 flag 命令不再静默吞掉多余参数 ([#169](https://github.com/qiaopengjun5162/moonpub/issues/169)) ([7410fae](https://github.com/qiaopengjun5162/moonpub/commit/7410fae889f0122590dd09ad4dfb9be568aba503))
* **config:** init 生成的配置能被自己读回来，行尾注释不再污染主题名 ([#197](https://github.com/qiaopengjun5162/moonpub/issues/197)) ([9228cd0](https://github.com/qiaopengjun5162/moonpub/commit/9228cd02668dd7b1b11c7190fdcc29348c3b10af))
* **cover:** use generated cover.png when frontmatter has no cover field ([b837ac0](https://github.com/qiaopengjun5162/moonpub/commit/b837ac03e1392a04da35811565f6271b21f58b88))
* **cover:** 中文长标题生成 ai-lab 封面不再 panic（UTF-8 char boundary） ([#170](https://github.com/qiaopengjun5162/moonpub/issues/170)) ([fc9aac2](https://github.com/qiaopengjun5162/moonpub/commit/fc9aac2985be1f92cf277386243fbc8fd517d7f6))
* **cover:** 显式 cover_subtitle 不被 cover_title 逗号覆盖 ([c1608c2](https://github.com/qiaopengjun5162/moonpub/commit/c1608c217de383c415161fe1880b56b4f823e992))
* **docs:** 安装链接改用 latest，版本口径钉成契约测试 ([07ede1e](https://github.com/qiaopengjun5162/moonpub/commit/07ede1ebef50e52dc42fa58d526d28f4347cb5cf))
* **docs:** 安装链接改用 latest，版本口径钉成契约测试 ([#190](https://github.com/qiaopengjun5162/moonpub/issues/190)) ([07ede1e](https://github.com/qiaopengjun5162/moonpub/commit/07ede1ebef50e52dc42fa58d526d28f4347cb5cf))
* **doctor:** 警告逐条成行，并把 first-run 的 next_step 改成可执行动作 ([#153](https://github.com/qiaopengjun5162/moonpub/issues/153)) ([c4a14c9](https://github.com/qiaopengjun5162/moonpub/commit/c4a14c934e4559194934a641127063a9ee4d53b2))
* **help:** radar 帮助页与报错提示补全 suggest / scrape 子命令 ([#158](https://github.com/qiaopengjun5162/moonpub/issues/158)) ([6922240](https://github.com/qiaopengjun5162/moonpub/commit/6922240ce487e7ba101f2189e9c7e64969f5056f))
* **humanize:** 中英混排文章不再 panic，30 字节回退窗口对齐字符边界 ([#182](https://github.com/qiaopengjun5162/moonpub/issues/182)) ([6accdbc](https://github.com/qiaopengjun5162/moonpub/commit/6accdbc555295fc1d6f64910ca55eb7ac39bf6ba))
* **illustrate:** 代码块词间保留真实空格，避免从单词中间硬断 ([6b943f7](https://github.com/qiaopengjun5162/moonpub/commit/6b943f770fcd8b5d421b69fb776cc472f260ada0))
* **layout:** 排版审计仅匹配带引号的真实属性 ([69668ed](https://github.com/qiaopengjun5162/moonpub/commit/69668ed95314ea68c54a9d0bb9c002721628bbcd))
* **markdown:** 同步有序列表测试断言，修复 main 上失败的用例 ([7eddfbb](https://github.com/qiaopengjun5162/moonpub/commit/7eddfbb9fb9c37d9e5da57c80a7273925b8784e9))
* **markdown:** 孤立 | 行不再让整篇文章渲染崩溃 ([#185](https://github.com/qiaopengjun5162/moonpub/issues/185)) ([f389f49](https://github.com/qiaopengjun5162/moonpub/commit/f389f49edfcab672a3fdfe5a20421b165e75515b))
* **markdown:** 无空格井号标题与表格管道符不再泄漏到微信正文 ([#184](https://github.com/qiaopengjun5162/moonpub/issues/184)) ([a229d94](https://github.com/qiaopengjun5162/moonpub/commit/a229d94fd46738d97fbe7c72f059b2d9ddeb3138))
* **preflight:** 提取正文标题时跳过代码围栏，不再把 shell 注释当 H1 ([2876c89](https://github.com/qiaopengjun5162/moonpub/commit/2876c895bde2569f818f423cfd66626969f1409a))
* **protocol:** error/v1 的 next_step 不再泄漏散文 ([#165](https://github.com/qiaopengjun5162/moonpub/issues/165)) ([44ccda1](https://github.com/qiaopengjun5162/moonpub/commit/44ccda19c262eb3cc88cd973dd2ffc1aa1fe2e21))
* **push:** check for draft.json before reading credentials ([e5ef3a4](https://github.com/qiaopengjun5162/moonpub/commit/e5ef3a4a99b7f8d5a44539c8824a341874d09c1f))
* **push:** render the draft before reading credentials ([191d2f7](https://github.com/qiaopengjun5162/moonpub/commit/191d2f798e07226954e6b1f56d83f30ef19fc927))
* **radar:** radar import 非法互动数值不再静默变空，失败时整批零写入 ([#181](https://github.com/qiaopengjun5162/moonpub/issues/181)) ([e8c1e6d](https://github.com/qiaopengjun5162/moonpub/commit/e8c1e6d89c5778fa9da698c4ad75efafe79cc437))
* **radar:** 修复抓取畸形 HTML 时 panic（字节窗口未对齐字符边界） ([#172](https://github.com/qiaopengjun5162/moonpub/issues/172)) ([df19581](https://github.com/qiaopengjun5162/moonpub/commit/df1958184c55a4e4709a41556e1b1df8673a27e6))
* **render:** 三级强调不再漏裸星号，五六级标题不再印出井号 ([#196](https://github.com/qiaopengjun5162/moonpub/issues/196)) ([8f1e463](https://github.com/qiaopengjun5162/moonpub/commit/8f1e463ad08b08cbc3622df9793e6869a131967f))
* **render:** 代码块配色跟随主题明暗，浅色主题不再出现黑色终端块 ([ab30fad](https://github.com/qiaopengjun5162/moonpub/commit/ab30fad540e65f672ae51381b85430ed699aa5c2))
* **render:** 嵌套列表保住层级，引用里的列表不再漏 - 号 ([#194](https://github.com/qiaopengjun5162/moonpub/issues/194)) ([ccd78ff](https://github.com/qiaopengjun5162/moonpub/commit/ccd78ffe93bcdd14df742ab1c37eddd8bb99efa9))
* **render:** 微信摘要按字符截断，preflight 的 pass 不再与 draft.json 分叉 ([#183](https://github.com/qiaopengjun5162/moonpub/issues/183)) ([06e979f](https://github.com/qiaopengjun5162/moonpub/commit/06e979f45ad23e780c6c21010744bd7aa22dc9a0))
* **render:** 括号链接不再截成死链，段中图片不再嵌套 &lt;p&gt; ([929702a](https://github.com/qiaopengjun5162/moonpub/commit/929702a8eb28c44cfe3f5ab4442dc347bb6377cf))
* **render:** 括号链接不再截成死链，段中图片不再嵌套 &lt;p&gt; ([#193](https://github.com/qiaopengjun5162/moonpub/issues/193)) ([929702a](https://github.com/qiaopengjun5162/moonpub/commit/929702a8eb28c44cfe3f5ab4442dc347bb6377cf))
* **render:** 排版修复——卡片长串换行 + 表格/列表行式重写 ([39b276d](https://github.com/qiaopengjun5162/moonpub/commit/39b276dfec3777dd1b20147b6b5d581277091fec))
* **render:** 无边框 Markdown 表格不再整块漏成正文 ([7addbcc](https://github.com/qiaopengjun5162/moonpub/commit/7addbcc93fb42c23ac9a59cd9dd8bff6819d3832))
* **render:** 无边框 Markdown 表格不再整块漏成正文 ([#192](https://github.com/qiaopengjun5162/moonpub/issues/192)) ([7addbcc](https://github.com/qiaopengjun5162/moonpub/commit/7addbcc93fb42c23ac9a59cd9dd8bff6819d3832))
* **render:** 行内代码改用 span + 内联样式，不再输出 code 标签 ([67722ff](https://github.com/qiaopengjun5162/moonpub/commit/67722ffc3605ff7c4d97af0a4d0bd458a6bfb48e))
* **render:** 链接标题不再塞进 href，&lt;url&gt; 自动链接不再拆坏 ([#195](https://github.com/qiaopengjun5162/moonpub/issues/195)) ([9fd9587](https://github.com/qiaopengjun5162/moonpub/commit/9fd9587dadc509c1a9f1b748a055e5e57410bb1e))
* **theme:** 拼错的主题名不再静默降级，check 不再谎报 publishable ([#180](https://github.com/qiaopengjun5162/moonpub/issues/180)) ([14e70ad](https://github.com/qiaopengjun5162/moonpub/commit/14e70ad32a510f8a8ae943ac16c7ad928178c9e6))

## [0.4.14](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.13...v0.4.14) (2026-11-18)


### Features

* **help:** 让 error/v1 错误码在运行时可枚举 ([#164](https://github.com/qiaopengjun5162/moonpub/issues/164)) ([a6b6b37](https://github.com/qiaopengjun5162/moonpub/commit/a6b6b372da189dcbd48fae4fa5d350461ac57ce9))
* **preflight:** 新增 --strict，让发布前质量门能卡住退出码 ([#161](https://github.com/qiaopengjun5162/moonpub/issues/161)) ([a747940](https://github.com/qiaopengjun5162/moonpub/commit/a7479407dfc6c46374a3f58fbe96663f7367a462))
* **protocol:** --json 失败路径补 error/v1 结构化错误对象 ([#163](https://github.com/qiaopengjun5162/moonpub/issues/163)) ([2e232de](https://github.com/qiaopengjun5162/moonpub/commit/2e232de0bd543326373997372a491fb1ee585d87))
* **protocol:** 失败对象补齐 first_check 与 lesson 指针 ([a5de1ba](https://github.com/qiaopengjun5162/moonpub/commit/a5de1babf240ddfb120b94662120a723442820c7))
* **protocol:** 失败对象补齐 first_check 与 lesson 指针 ([#191](https://github.com/qiaopengjun5162/moonpub/issues/191)) ([a5de1ba](https://github.com/qiaopengjun5162/moonpub/commit/a5de1babf240ddfb120b94662120a723442820c7))
* **protocol:** 给全部命令级 JSON 载荷补 schema_version ([#167](https://github.com/qiaopengjun5162/moonpub/issues/167)) ([712cf5b](https://github.com/qiaopengjun5162/moonpub/commit/712cf5bc7fb05749703bdb39dd1b419d64ee6081))
* **protocol:** 给诊断/状态类 JSON 载荷补 schema_version ([#166](https://github.com/qiaopengjun5162/moonpub/issues/166)) ([21e567c](https://github.com/qiaopengjun5162/moonpub/commit/21e567c1b41d0162fc8608bf83ad99ead41afdc7))
* **protocol:** 错误码带诊断与教训指针，工作流带命令白名单 ([f3a559d](https://github.com/qiaopengjun5162/moonpub/commit/f3a559d80687e496f5187eb4fd5c0288269ee0e4))
* **protocol:** 错误码带诊断与教训指针，工作流带命令白名单 ([#189](https://github.com/qiaopengjun5162/moonpub/issues/189)) ([f3a559d](https://github.com/qiaopengjun5162/moonpub/commit/f3a559d80687e496f5187eb4fd5c0288269ee0e4))


### Bug Fixes

* **article:** BOM 不再吞掉 frontmatter，写反的方括号不再让整篇崩溃 ([#186](https://github.com/qiaopengjun5162/moonpub/issues/186)) ([6f7217b](https://github.com/qiaopengjun5162/moonpub/commit/6f7217bd1f4bd755397bace4907a74e9b66507c2))
* **cli:** configure 拼错步骤名不再静默跳过 ([#179](https://github.com/qiaopengjun5162/moonpub/issues/179)) ([c081277](https://github.com/qiaopengjun5162/moonpub/commit/c0812777d52c909c744cc5c6833bb6874235eab7))
* **cli:** init 拒绝第二个位置参数，子命令 --help 扫描所有位置 ([#178](https://github.com/qiaopengjun5162/moonpub/issues/178)) ([147a147](https://github.com/qiaopengjun5162/moonpub/commit/147a147dc1413f14435e3d0087fbc164dd69a585))
* **cli:** intake 的 flag 与位置参数顺序无关，带值 selector 不再吞开关 ([#175](https://github.com/qiaopengjun5162/moonpub/issues/175)) ([8cd7a84](https://github.com/qiaopengjun5162/moonpub/commit/8cd7a84d06f9a2db2b408d1f67d1be6a1a904a2c))
* **cli:** radar 六个子命令统一收口，带值 flag 不再吞开关 ([#177](https://github.com/qiaopengjun5162/moonpub/issues/177)) ([1e44aa8](https://github.com/qiaopengjun5162/moonpub/commit/1e44aa8082e6ccc1a2ff9490aa000bf445a39582))
* **cli:** 位置参数与布尔 flag 顺序无关 ([#168](https://github.com/qiaopengjun5162/moonpub/issues/168)) ([2b76a57](https://github.com/qiaopengjun5162/moonpub/commit/2b76a5745cf402c6c751e9c0daeffe2f95f89bf2))
* **cli:** 后置 --json 在 help / version 上不再静默失效 ([#162](https://github.com/qiaopengjun5162/moonpub/issues/162)) ([d652527](https://github.com/qiaopengjun5162/moonpub/commit/d6525277a6ffb692e35b49e7b4cb931a302fb5d1))
* **cli:** 固定参数个数命令不再静默吞掉多余参数 ([#173](https://github.com/qiaopengjun5162/moonpub/issues/173)) ([7f0b903](https://github.com/qiaopengjun5162/moonpub/commit/7f0b90380b1f0ebc034886e1818cb503cf0e0a2e))
* **cli:** 带值 flag 命令支持 flag 前置且不再静默吞参数 ([#171](https://github.com/qiaopengjun5162/moonpub/issues/171)) ([dd34102](https://github.com/qiaopengjun5162/moonpub/commit/dd3410211a1ef32414a61933f3fc85529e1b6625))
* **cli:** 自由文本命令不再把标题砍成第一个词，手写循环也不再吞参数 ([#174](https://github.com/qiaopengjun5162/moonpub/issues/174)) ([2f1962d](https://github.com/qiaopengjun5162/moonpub/commit/2f1962d5291695e7b2b9cf33c9012908a3199246))
* **cli:** 配置发现不再按「第一个非 flag token」猜路径 ([#176](https://github.com/qiaopengjun5162/moonpub/issues/176)) ([a2fa930](https://github.com/qiaopengjun5162/moonpub/commit/a2fa9307053212332c4f5a52dd6ce57f58855781))
* **cli:** 零 flag 命令不再静默吞掉多余参数 ([#169](https://github.com/qiaopengjun5162/moonpub/issues/169)) ([7410fae](https://github.com/qiaopengjun5162/moonpub/commit/7410fae889f0122590dd09ad4dfb9be568aba503))
* **cover:** 中文长标题生成 ai-lab 封面不再 panic（UTF-8 char boundary） ([#170](https://github.com/qiaopengjun5162/moonpub/issues/170)) ([fc9aac2](https://github.com/qiaopengjun5162/moonpub/commit/fc9aac2985be1f92cf277386243fbc8fd517d7f6))
* **docs:** 安装链接改用 latest，版本口径钉成契约测试 ([07ede1e](https://github.com/qiaopengjun5162/moonpub/commit/07ede1ebef50e52dc42fa58d526d28f4347cb5cf))
* **docs:** 安装链接改用 latest，版本口径钉成契约测试 ([#190](https://github.com/qiaopengjun5162/moonpub/issues/190)) ([07ede1e](https://github.com/qiaopengjun5162/moonpub/commit/07ede1ebef50e52dc42fa58d526d28f4347cb5cf))
* **help:** radar 帮助页与报错提示补全 suggest / scrape 子命令 ([#158](https://github.com/qiaopengjun5162/moonpub/issues/158)) ([6922240](https://github.com/qiaopengjun5162/moonpub/commit/6922240ce487e7ba101f2189e9c7e64969f5056f))
* **humanize:** 中英混排文章不再 panic，30 字节回退窗口对齐字符边界 ([#182](https://github.com/qiaopengjun5162/moonpub/issues/182)) ([6accdbc](https://github.com/qiaopengjun5162/moonpub/commit/6accdbc555295fc1d6f64910ca55eb7ac39bf6ba))
* **markdown:** 孤立 | 行不再让整篇文章渲染崩溃 ([#185](https://github.com/qiaopengjun5162/moonpub/issues/185)) ([f389f49](https://github.com/qiaopengjun5162/moonpub/commit/f389f49edfcab672a3fdfe5a20421b165e75515b))
* **markdown:** 无空格井号标题与表格管道符不再泄漏到微信正文 ([#184](https://github.com/qiaopengjun5162/moonpub/issues/184)) ([a229d94](https://github.com/qiaopengjun5162/moonpub/commit/a229d94fd46738d97fbe7c72f059b2d9ddeb3138))
* **protocol:** error/v1 的 next_step 不再泄漏散文 ([#165](https://github.com/qiaopengjun5162/moonpub/issues/165)) ([44ccda1](https://github.com/qiaopengjun5162/moonpub/commit/44ccda19c262eb3cc88cd973dd2ffc1aa1fe2e21))
* **radar:** radar import 非法互动数值不再静默变空，失败时整批零写入 ([#181](https://github.com/qiaopengjun5162/moonpub/issues/181)) ([e8c1e6d](https://github.com/qiaopengjun5162/moonpub/commit/e8c1e6d89c5778fa9da698c4ad75efafe79cc437))
* **radar:** 修复抓取畸形 HTML 时 panic（字节窗口未对齐字符边界） ([#172](https://github.com/qiaopengjun5162/moonpub/issues/172)) ([df19581](https://github.com/qiaopengjun5162/moonpub/commit/df1958184c55a4e4709a41556e1b1df8673a27e6))
* **render:** 三级强调不再漏裸星号，五六级标题不再印出井号 ([#196](https://github.com/qiaopengjun5162/moonpub/issues/196)) ([8f1e463](https://github.com/qiaopengjun5162/moonpub/commit/8f1e463ad08b08cbc3622df9793e6869a131967f))
* **render:** 嵌套列表保住层级，引用里的列表不再漏 - 号 ([#194](https://github.com/qiaopengjun5162/moonpub/issues/194)) ([ccd78ff](https://github.com/qiaopengjun5162/moonpub/commit/ccd78ffe93bcdd14df742ab1c37eddd8bb99efa9))
* **render:** 微信摘要按字符截断，preflight 的 pass 不再与 draft.json 分叉 ([#183](https://github.com/qiaopengjun5162/moonpub/issues/183)) ([06e979f](https://github.com/qiaopengjun5162/moonpub/commit/06e979f45ad23e780c6c21010744bd7aa22dc9a0))
* **render:** 括号链接不再截成死链，段中图片不再嵌套 &lt;p&gt; ([929702a](https://github.com/qiaopengjun5162/moonpub/commit/929702a8eb28c44cfe3f5ab4442dc347bb6377cf))
* **render:** 括号链接不再截成死链，段中图片不再嵌套 &lt;p&gt; ([#193](https://github.com/qiaopengjun5162/moonpub/issues/193)) ([929702a](https://github.com/qiaopengjun5162/moonpub/commit/929702a8eb28c44cfe3f5ab4442dc347bb6377cf))
* **render:** 无边框 Markdown 表格不再整块漏成正文 ([7addbcc](https://github.com/qiaopengjun5162/moonpub/commit/7addbcc93fb42c23ac9a59cd9dd8bff6819d3832))
* **render:** 无边框 Markdown 表格不再整块漏成正文 ([#192](https://github.com/qiaopengjun5162/moonpub/issues/192)) ([7addbcc](https://github.com/qiaopengjun5162/moonpub/commit/7addbcc93fb42c23ac9a59cd9dd8bff6819d3832))
* **render:** 链接标题不再塞进 href，&lt;url&gt; 自动链接不再拆坏 ([#195](https://github.com/qiaopengjun5162/moonpub/issues/195)) ([9fd9587](https://github.com/qiaopengjun5162/moonpub/commit/9fd9587dadc509c1a9f1b748a055e5e57410bb1e))
* **theme:** 拼错的主题名不再静默降级，check 不再谎报 publishable ([#180](https://github.com/qiaopengjun5162/moonpub/issues/180)) ([14e70ad](https://github.com/qiaopengjun5162/moonpub/commit/14e70ad32a510f8a8ae943ac16c7ad928178c9e6))

## [0.4.13](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.12...v0.4.13) (2026-11-06)


### Features

* **cli:** 帮助系统改为命令注册表驱动 ([#150](https://github.com/qiaopengjun5162/moonpub/issues/150)) ([3d73291](https://github.com/qiaopengjun5162/moonpub/commit/3d73291d3aba6a9b57fcc25f8a2e73358cd0f906))
* **cover:** 封面风格可发现，并把写错的 cover_style 拦在发布前 ([#157](https://github.com/qiaopengjun5162/moonpub/issues/157)) ([e93e6ea](https://github.com/qiaopengjun5162/moonpub/commit/e93e6ea1d9f01c6aea64ec3dd86657b8449d6d98))
* **cover:** 新增 frontmatter cover_style，cover 与 ship 共用风格解析链 ([#154](https://github.com/qiaopengjun5162/moonpub/issues/154)) ([7c6378c](https://github.com/qiaopengjun5162/moonpub/commit/7c6378c3ef5ec54ca31cbdf2e809ab7f185fdd6c))
* **cover:** 新增 swiss-dark 风格，swiss 封面把「N 字节」提成数据锚点 ([#156](https://github.com/qiaopengjun5162/moonpub/issues/156)) ([0d28ce3](https://github.com/qiaopengjun5162/moonpub/commit/0d28ce3fbc0826697c007f3a9b5d2e15584b3380))
* **help:** `--json help` 输出命令注册表，不再把整段帮助文本塞进 {"output"} ([#155](https://github.com/qiaopengjun5162/moonpub/issues/155)) ([d41053e](https://github.com/qiaopengjun5162/moonpub/commit/d41053ea5b5e3e2eb57b02691496158cf576edfc))


### Bug Fixes

* **build:** 声明真实 MSRV 为 1.88，并在 CI 验证 ([#151](https://github.com/qiaopengjun5162/moonpub/issues/151)) ([a46a921](https://github.com/qiaopengjun5162/moonpub/commit/a46a921edab16f321fe1ba4fcd883d594d1445e6))
* **doctor:** 警告逐条成行，并把 first-run 的 next_step 改成可执行动作 ([#153](https://github.com/qiaopengjun5162/moonpub/issues/153)) ([c4a14c9](https://github.com/qiaopengjun5162/moonpub/commit/c4a14c934e4559194934a641127063a9ee4d53b2))

## [0.4.12](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.11...v0.4.12) (2026-11-06)


### Bug Fixes

* **render:** 行内代码改用 span + 内联样式，不再输出 code 标签 ([67722ff](https://github.com/qiaopengjun5162/moonpub/commit/67722ffc3605ff7c4d97af0a4d0bd458a6bfb48e))

## [0.4.11](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.10...v0.4.11) (2026-11-06)


### Bug Fixes

* **markdown:** 同步有序列表测试断言，修复 main 上失败的用例 ([7eddfbb](https://github.com/qiaopengjun5162/moonpub/commit/7eddfbb9fb9c37d9e5da57c80a7273925b8784e9))
* **preflight:** 提取正文标题时跳过代码围栏，不再把 shell 注释当 H1 ([2876c89](https://github.com/qiaopengjun5162/moonpub/commit/2876c895bde2569f818f423cfd66626969f1409a))
* **render:** 代码块配色跟随主题明暗，浅色主题不再出现黑色终端块 ([ab30fad](https://github.com/qiaopengjun5162/moonpub/commit/ab30fad540e65f672ae51381b85430ed699aa5c2))
* **render:** 排版修复——卡片长串换行 + 表格/列表行式重写 ([39b276d](https://github.com/qiaopengjun5162/moonpub/commit/39b276dfec3777dd1b20147b6b5d581277091fec))

## [0.4.10](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.9...v0.4.10) (2026-11-01)


### Bug Fixes

* **illustrate:** 代码块词间保留真实空格，避免从单词中间硬断 ([6b943f7](https://github.com/qiaopengjun5162/moonpub/commit/6b943f770fcd8b5d421b69fb776cc472f260ada0))

## [0.4.9](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.8...v0.4.9) (2026-10-31)


### Features

* **cover:** fit cover text to the canvas and add series tag ([3c6cba2](https://github.com/qiaopengjun5162/moonpub/commit/3c6cba21eaad916af6810088353fe36fdd075a29))
* **cover:** read cover fields from frontmatter and size titles by length ([1a456b7](https://github.com/qiaopengjun5162/moonpub/commit/1a456b7bde1d0908bfefd9a4d03d55747712de57))
* **init:** add --yes flag for non-interactive setup ([d9f88c0](https://github.com/qiaopengjun5162/moonpub/commit/d9f88c08eed46376a76becb0d556e43229edf397))
* **preflight:** flag missing cover image before push ([be24d2a](https://github.com/qiaopengjun5162/moonpub/commit/be24d2af78b5fd0fa50c0ac02ac263672663dcc9))


### Bug Fixes

* **cover:** use generated cover.png when frontmatter has no cover field ([b837ac0](https://github.com/qiaopengjun5162/moonpub/commit/b837ac03e1392a04da35811565f6271b21f58b88))
* **cover:** 显式 cover_subtitle 不被 cover_title 逗号覆盖 ([c1608c2](https://github.com/qiaopengjun5162/moonpub/commit/c1608c217de383c415161fe1880b56b4f823e992))
* **layout:** 排版审计仅匹配带引号的真实属性 ([69668ed](https://github.com/qiaopengjun5162/moonpub/commit/69668ed95314ea68c54a9d0bb9c002721628bbcd))

## [0.4.8](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.7...v0.4.8) (2026-10-29)


### Bug Fixes

* **push:** check for draft.json before reading credentials ([e5ef3a4](https://github.com/qiaopengjun5162/moonpub/commit/e5ef3a4a99b7f8d5a44539c8824a341874d09c1f))
* **push:** render the draft before reading credentials ([191d2f7](https://github.com/qiaopengjun5162/moonpub/commit/191d2f798e07226954e6b1f56d83f30ef19fc927))

## [0.4.7](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.6...v0.4.7) (2026-10-29)


### Refactoring

* **cli:** split Options::parse into staged helpers ([3043433](https://github.com/qiaopengjun5162/moonpub/commit/30434333af9d50aea7568cf7154031be1e1f9174))
* **html:** share one HTML escaper across renderers ([ff64d47](https://github.com/qiaopengjun5162/moonpub/commit/ff64d476a3740b4d3820383a61b479db07e396b7))

## [0.4.6](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.5...v0.4.6) (2026-10-29)


### CI / Deployment

* **release:** hide docs commits from version bumps ([7abde7b](https://github.com/qiaopengjun5162/moonpub/commit/7abde7bfb752b454d45eb04c7a62aa96d872b496))

## [0.4.5](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.4...v0.4.5) (2026-10-28)


### Features

* add cards + wechat-checklist commands and cover/theme metadata ([dff8525](https://github.com/qiaopengjun5162/moonpub/commit/dff8525ae40829a10e1e31ec7b45bdb93390d10d))
* **cover:** AI 封面生成能力（cover --style ai-art/cartoon/anime） ([55db2e0](https://github.com/qiaopengjun5162/moonpub/commit/55db2e0459eb1a5919b0d37a78bb130739bf1109))
* **cover:** 新增 5 套高级海报封面风格（swiss/aurora/riso/noir/bauhaus） ([317a1ef](https://github.com/qiaopengjun5162/moonpub/commit/317a1ef04fa8c92b096d35e96a5fe3a2611d83d5))
* **cover:** 新增 Editorial 内容驱动少文字封面风格 ([329b9cb](https://github.com/qiaopengjun5162/moonpub/commit/329b9cb0380873a4492e17dae7d6cbbf842d595e))
* **mcp:** add MoonPub MCP server and companion publish skill ([2e7c2b0](https://github.com/qiaopengjun5162/moonpub/commit/2e7c2b0912dfefcbd20402a7cd71f6adb58bb61d))
* **ship:** 在 ship 命令集成 AI 封面（--style ai-art） ([2d9e74f](https://github.com/qiaopengjun5162/moonpub/commit/2d9e74fd6e8d02154f272e4acb4274c6b7bf26f0))
* **ship:** 封面风格校验防静默fallback + 输出带style ([4c9d8dc](https://github.com/qiaopengjun5162/moonpub/commit/4c9d8dc03a42d696c11b2943ecbe1b8c6b198e33))
* **theme:** 新增 5 套编辑器配色主题（monokai/dracula/nord/one-dark/gruvbox） ([e9bf1f8](https://github.com/qiaopengjun5162/moonpub/commit/e9bf1f8907ab8dc67ba3ee6616af7578ce9d44ee))


### Bug Fixes

* **cover:** AI 封面 provider 守卫前置，避免误导性报错 ([9c3790a](https://github.com/qiaopengjun5162/moonpub/commit/9c3790a58d61474995493fea07764212f82be8df))
* **cover:** replace internal build signature in geek-black cover with neutral text ([58be536](https://github.com/qiaopengjun5162/moonpub/commit/58be5361d515835dcd99f3220d673e60220cb502))
* **cover:** replace internal build signature in geek-black cover with neutral text ([cd83b7f](https://github.com/qiaopengjun5162/moonpub/commit/cd83b7fcfb3ff30fba35611bae4e5fed98f46484))
* **footer:** inline local follow_image as data URI like qrcode ([5bfaa1d](https://github.com/qiaopengjun5162/moonpub/commit/5bfaa1d8566a47bbbab2103029fc85dbfeb50db5))
* **release:** derive release gate doc path from CARGO_PKG_VERSION ([9b11a91](https://github.com/qiaopengjun5162/moonpub/commit/9b11a91fc3852b52b2e6fcd28e2207861094762c))
* **render:** blockquote text uses text_color for contrast on tinted backgrounds ([1d2d800](https://github.com/qiaopengjun5162/moonpub/commit/1d2d80026b8565d2930826744be4adced4f0b493))
* **render:** render list markers inline instead of 34px leading column (empty column on WeChat mobile) ([b758b99](https://github.com/qiaopengjun5162/moonpub/commit/b758b99431fd37a5ad67cda00dd719743e9add11))
* **render:** 封面HTML不再嵌入微信正文, 修复构建tag泄漏(WEB3·DEV) D17-D19已发布文章实测 ([3d67d91](https://github.com/qiaopengjun5162/moonpub/commit/3d67d91cbe12d59ee5b6d970d285ef036e5844d0))
* **render:** 微信兼容代码块——弃用 &lt;pre&gt; 改逐行 &lt;p&gt;，Xcode Dark 主题，去语言标签 ([f415809](https://github.com/qiaopengjun5162/moonpub/commit/f4158095145729a5f94c51244b8a4066781d785d))


### Refactoring

* **protocol:** 将单文件 protocol.rs 抽取为 protocol/ 模块 ([c4561ef](https://github.com/qiaopengjun5162/moonpub/commit/c4561ef49220d1249a9d7a6d5d5fb9e21491e769))


### Documentation

* **lessons:** footer follow_image data URI 内联修复记录 ([9dc8d17](https://github.com/qiaopengjun5162/moonpub/commit/9dc8d1758b88d01116ab5e78688216a9c2a6d3df))
* **readme:** 同步封面风格文档与代码默认风格 ([c59f310](https://github.com/qiaopengjun5162/moonpub/commit/c59f3103eb42f3da72307bb66e115432c582bcef))
* **release:** correct v0.4.4 publication facts in gate doc and ROADMAP ([b834ca4](https://github.com/qiaopengjun5162/moonpub/commit/b834ca405659eac355428895b177907bf2ca85f5))


### Maintenance

* **deps:** bump rustls ecosystem to patch security releases ([c2caae0](https://github.com/qiaopengjun5162/moonpub/commit/c2caae0917b968f7db97eb956c8f3c3db412f1d7))
* 忽略生成物目录与覆盖率产物 ([c42f595](https://github.com/qiaopengjun5162/moonpub/commit/c42f59521f46cf27f3a2b86e982e15df569a1931))
* 收口并行会话在途改动并闭合测试套件 ([a022fdb](https://github.com/qiaopengjun5162/moonpub/commit/a022fdb1205e0ff4f3058d9365c6dfc0bbd64419))
* 补充仓库基础工程配置与文档 ([5dc9417](https://github.com/qiaopengjun5162/moonpub/commit/5dc94178bcad61352f58d34003963b4395d5182e))

## [0.4.1] — 2026-06-23

### Added
- `moonpub --version` / `moonpub -V` prints the current CLI version for install checks and support requests.
- Release workflow now builds a native macOS ARM64 asset (`moonpub-macos-arm64.tar.gz`) in addition to macOS x86_64, Linux, and Windows assets.

### Fixed
- Non-interactive `moonpub init` now writes the current directory as `[articles].root`, so the first-run local flow works from a clean directory instead of writing `/path/to/ObsidianMain`.
- The hand-written TOML parser now unescapes basic string sequences used by generated config paths.

### Verified
- v0.4.0 macOS amd64 asset download and sha256 verification passed, but first-run smoke test failed because `moonpub init` wrote the placeholder articles root. v0.4.1 is the intended first broadly shareable release candidate.

## [0.4.0] — 2026-06-17

### Added
- **AI 写作**: `write`, `expand`, `polish` 三个命令，通过 DeepSeek API 实现
- **Obsidian 插件**: Cmd+P 输入"发布"即可推送到微信
- **去 AI 味**: `humanize` 命令，6 阶段规则处理
- **自动加载 .env**: 启动时自动加载 `.env` 和 `~/.moonpub.env`
- **封面风格**: 新增 `ink`(水墨)、`sunset`(日落)、`forest`(森林) 三种风格，共 10 种
- **封面自动下载**: frontmatter 中 `cover: https://...` URL 自动下载上传为微信封面图
- **用户使用说明书**: `docs/USER_GUIDE.md`
- **新手上手指南**: `docs/GETTING_STARTED.md`
- **项目首页**: `docs/index.html`

### Changed
- **Footer 模块化**: `[footer]` TOML section 可配置结尾模板，未配置则不渲染
- **ship --ai**: 润色后发布，一步到位
- **首段摘要**: 不再自动填充 digest，由微信自行抓取

### Fixed
- 微读导入笔记的 Obsidian callout `[!abstract]` 不再渲染为超长 blockquote
- TOML 解析器按 section 区分同名 key，root 不再冲突
- 配置自动发现：不传 `--config` 时自动检测 `moonpub.toml`

### Infrastructure
- GitHub Actions release 构建 (macOS)
- CODE_OF_CONDUCT.md, CONTRIBUTING.md
- 129 个测试全过

## [0.3.2] — 2026-06-16

### Added
- **浏览器自动化全通**: 原创声明、赞赏、留言、创作来源、预览全部稳定
- **创作来源 radio value 选择器**: 精确到 `input[value="4"]`
- **预览发送**: headless 下成功发送预览到手机
- **文章状态追踪**: `status` / `check` 命令
- **阅读量数据采集**: `radar` 命令组

### Fixed
- headless 下 target="_blank" 新 tab 检测不可靠，改用 `page.goto(url)` 直接导航
- 创作来源弹窗文本匹配不稳定，改用 DOM 结构标记
- 赞赏 toggle offsetParent 不可见，改用 JS `.click()` 绕过
- `<blockquote>` 样式被微信剥离，改用 `<section>` 标签

## [0.3.0] — 2026-06-15

### Changed
- monolithic `lib.rs` 按职责拆分为 13 个模块
- `wechat.rs` 与 `app.rs` 循环依赖修复
- geek 主题从纯黑改为 GitHub light 配色
- `ship` 每次截图封面 PNG → 上传微信 → 新 media_id

## [0.2.0] — 2026-06-14

### Added
- `ship` 一键发布命令
- 封面生成 (`cover`) — 6 种风格
- 浏览器自动化 (CDP) — 原创声明/赞赏/留言/预览
- WeChat API 客户端 — ureq, 零 SDK
- Zola 博客导出
- 4 种主题: default, warm, dark, geek

## [0.1.0] — 2026-06-13

### Added
- Markdown → WeChat HTML 渲染
- Block 模板系统 (intro, callout, steps, summary 等)
- 命令行解析和配置管理
- 手写 TOML 解析器
