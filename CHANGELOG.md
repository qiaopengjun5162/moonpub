# Changelog

All notable changes to MoonPub.

## [0.4.61](https://github.com/qiaopengjun5162/moonpub/compare/v0.4.60...v0.4.61) (2026-12-18)


### Features

* absorb external AI-workflow ideas into copy-quality and radar guards ([#361](https://github.com/qiaopengjun5162/moonpub/issues/361)) ([d60fe8d](https://github.com/qiaopengjun5162/moonpub/commit/d60fe8d8f42eaba4cfb971bedb693d961d9d026d))
* add bili image-post package to package-all and publish-all ([#481](https://github.com/qiaopengjun5162/moonpub/issues/481)) ([d204248](https://github.com/qiaopengjun5162/moonpub/commit/d204248c076ba0bb36184bffe9ca6547a555e245))
* **ai:** 草稿提示先判断再动笔，未决问题落 frontmatter ([8aad46a](https://github.com/qiaopengjun5162/moonpub/commit/8aad46af3f9819fbe90e177291a212d524012ed0))
* **ai:** 草稿提示先判断再动笔，未决问题落 frontmatter ([1629505](https://github.com/qiaopengjun5162/moonpub/commit/162950578972cb9f9b02bb77b1a65fe4e12471b9))
* **audit:** flag blank text nodes between inline tags in layout-audit ([2ac7c16](https://github.com/qiaopengjun5162/moonpub/commit/2ac7c16bf4e848b028255f8de922d2a759989283))
* **bili:** add bilibili web integration for reads, video submit and image dynamics ([2b8086f](https://github.com/qiaopengjun5162/moonpub/commit/2b8086f22696ecf4721ecb63ef7375dac381dfa8))
* **bili:** publish long-form articles from Markdown ([#487](https://github.com/qiaopengjun5162/moonpub/issues/487)) ([864aecf](https://github.com/qiaopengjun5162/moonpub/commit/864aecf61c9e01a47cca0ee228e99e9a210039b9))
* **bili:** publish long-form 专栏 articles from Markdown ([#487](https://github.com/qiaopengjun5162/moonpub/issues/487)) ([864aecf](https://github.com/qiaopengjun5162/moonpub/commit/864aecf61c9e01a47cca0ee228e99e9a210039b9))
* **cards:** 文章一步到卡片包（cards --png / xhs-package --cards / --allow-terms） ([#376](https://github.com/qiaopengjun5162/moonpub/issues/376)) ([a285338](https://github.com/qiaopengjun5162/moonpub/commit/a285338493bad0356b734e7e4de7c18bf64cef0b))
* **channels:** 从合规包派生视频号离线发布计划（门禁+中立回执） ([#408](https://github.com/qiaopengjun5162/moonpub/issues/408)) ([fa75933](https://github.com/qiaopengjun5162/moonpub/commit/fa75933928aab65ed78d46b96e3693e956b5489d))
* **channels:** 新增视频号只读诊断 channels-doctor ([#387](https://github.com/qiaopengjun5162/moonpub/issues/387)) ([a44feab](https://github.com/qiaopengjun5162/moonpub/commit/a44feaba1cc9bcfe7d9005c32251fe60c45aada6))
* **channels:** 新增视频号图文动态离线合规包 channels-image-post ([#397](https://github.com/qiaopengjun5162/moonpub/issues/397)) ([dd25cb1](https://github.com/qiaopengjun5162/moonpub/commit/dd25cb145213f21dd218fe5e057e412d93626a63))
* **channels:** 新增视频号离线合规包 channels-package ([#391](https://github.com/qiaopengjun5162/moonpub/issues/391)) ([33c5e83](https://github.com/qiaopengjun5162/moonpub/commit/33c5e83c30840f9f3f5a96b2726a7634f53ec0ee))
* **channels:** 视频号发表页只读 DOM 探测 channels-publish --probe ([#400](https://github.com/qiaopengjun5162/moonpub/issues/400)) ([629f9f8](https://github.com/qiaopengjun5162/moonpub/commit/629f9f80bc7b1880e9cfe8aa23bf6502f641f4c0))
* **channels:** 视频号自动发布内核 --execute（校准门禁+shadow DOM 填传+发表安全闸+中立回执） ([#410](https://github.com/qiaopengjun5162/moonpub/issues/410)) ([53087e8](https://github.com/qiaopengjun5162/moonpub/commit/53087e89fd0ab2d56b4139022bebcf2ef0f4d6ff))
* **config:** add [brand] defaults for cover style and tag ([18f604d](https://github.com/qiaopengjun5162/moonpub/commit/18f604de051a962f04f61fed63d89effc12d9e44))
* **copy-risk:** warn on advertising-law wording in preflight ([c18a9c2](https://github.com/qiaopengjun5162/moonpub/commit/c18a9c27a9331e71c82f24d7e58cb8840da14f6b))
* **cover:** add 1:1 share card via --square with short-title rules ([3db930d](https://github.com/qiaopengjun5162/moonpub/commit/3db930d4aa6dcd6fa180a28ffa6eb8daa608fa94))
* **cover:** cover-gallery 把 22 个封面风格渲成一张样张总览图 ([64090c9](https://github.com/qiaopengjun5162/moonpub/commit/64090c9d4f56c9964bd1aef63c3e7e5fff62c1a4))
* **cover:** cover-safe-zone 把公众号裁切安全区从文档约束变成可执行检查 ([4e750fd](https://github.com/qiaopengjun5162/moonpub/commit/4e750fd2fe50334d368e39e2d15e328e485765b6))
* **douyin:** 抖音图文合规包 + 浏览器自动填表（停在发布前） ([#401](https://github.com/qiaopengjun5162/moonpub/issues/401)) ([5d20d1d](https://github.com/qiaopengjun5162/moonpub/commit/5d20d1d564f6b4d33b082e331a655ac7c0aa6994))
* **douyin:** 真机补齐 douyin-publish 填表+发布+发布设置（声明/封面/音乐/热点/合集/话题标签） ([#417](https://github.com/qiaopengjun5162/moonpub/issues/417)) ([62eb7c1](https://github.com/qiaopengjun5162/moonpub/commit/62eb7c13556d455e17e7abe7d34d406ad42e3003))
* **douyin:** 音乐搜索词按内容指定（--music 入包），缺省取默认/热门第一首 ([#433](https://github.com/qiaopengjun5162/moonpub/issues/433)) ([a9b8970](https://github.com/qiaopengjun5162/moonpub/commit/a9b89709d890cf3024cdebf9d209885cc5fe9ff1))
* **evidence:** 验证证据绑定源码哈希，代码一改自动过期 ([79b49f7](https://github.com/qiaopengjun5162/moonpub/commit/79b49f7fe6ee858c7dd4adc55837b8b4dc207f61))
* **health:** 一次巡检全部文章，并把「推了没记发」的稿子捞出来 ([35c58d6](https://github.com/qiaopengjun5162/moonpub/commit/35c58d699e2eab33cb0b4e4151cb07c4d5df3305))
* **help:** 让 error/v1 错误码在运行时可枚举 ([#164](https://github.com/qiaopengjun5162/moonpub/issues/164)) ([a6b6b37](https://github.com/qiaopengjun5162/moonpub/commit/a6b6b372da189dcbd48fae4fa5d350461ac57ce9))
* **intake:** 接 vkh，已归档的视频逐字稿不再转写第二遍 ([#289](https://github.com/qiaopengjun5162/moonpub/issues/289)) ([c63f562](https://github.com/qiaopengjun5162/moonpub/commit/c63f5621ac80805c580c12cef8a0da3894a62b9a))
* **kuaishou:** add browser fill lane and publish-all package gate ([#452](https://github.com/qiaopengjun5162/moonpub/issues/452)) ([447c6af](https://github.com/qiaopengjun5162/moonpub/commit/447c6af0b95991b6c9340835f9aba04a5bc36aa0))
* **kuaishou:** calibrate live image-text publish and add content-aware music/hotspot settings ([#462](https://github.com/qiaopengjun5162/moonpub/issues/462)) ([eaa76cd](https://github.com/qiaopengjun5162/moonpub/commit/eaa76cd74b7279ab43b9ad91d5979c118a6c2346))
* **kuaishou:** 新增离线合规包生成器，不登录不上传不发布 ([#394](https://github.com/qiaopengjun5162/moonpub/issues/394)) ([24ad3a8](https://github.com/qiaopengjun5162/moonpub/commit/24ad3a8f389496064485e776f8397e494a710ef8))
* **layout-audit:** 根 section 缺 text-align 直接判失败，把公众号两端对齐拦在发布前 ([4f986e4](https://github.com/qiaopengjun5162/moonpub/commit/4f986e41f424ebfdc067ade7f973923cf6e36965))
* **mcp:** replace the fastmcp server with a zero-dependency Rust bin ([dd77dd6](https://github.com/qiaopengjun5162/moonpub/commit/dd77dd65e9270924e60c0433045c61980720af34))
* **memoir:** 照片合集生成回忆录文章，配文只写可确认事实 ([feca9a4](https://github.com/qiaopengjun5162/moonpub/commit/feca9a4af99fea601b35365360933899a0a05407))
* native Rust photo/xhs packaging and gate checkers ([#318](https://github.com/qiaopengjun5162/moonpub/issues/318)) ([070a10e](https://github.com/qiaopengjun5162/moonpub/commit/070a10e854d3a7f84b66e58028c3dbe41fa35697))
* **package-all:** build four offline platform packages from one article ([#457](https://github.com/qiaopengjun5162/moonpub/issues/457)) ([c36e45e](https://github.com/qiaopengjun5162/moonpub/commit/c36e45ee0069622e72fe4fd0e2c4377a994d3389))
* **plugin:** 命令面板新增「为当前文章生成封面」，一键出 PNG ([98e50a3](https://github.com/qiaopengjun5162/moonpub/commit/98e50a3ab488a6336dc4f58588627bf061fa1834))
* **preflight:** `--links` 外链可达性探测（默认零出站、只 warn 不拦） ([#375](https://github.com/qiaopengjun5162/moonpub/issues/375)) ([8ee65ed](https://github.com/qiaopengjun5162/moonpub/commit/8ee65edae1f9271293f0e9101b1ccbd384131d80))
* **preflight:** 新增 --strict，让发布前质量门能卡住退出码 ([#161](https://github.com/qiaopengjun5162/moonpub/issues/161)) ([a747940](https://github.com/qiaopengjun5162/moonpub/commit/a7479407dfc6c46374a3f58fbe96663f7367a462))
* **protocol:** --json 失败路径补 error/v1 结构化错误对象 ([#163](https://github.com/qiaopengjun5162/moonpub/issues/163)) ([2e232de](https://github.com/qiaopengjun5162/moonpub/commit/2e232de0bd543326373997372a491fb1ee585d87))
* **protocol:** 失败对象补齐 first_check 与 lesson 指针 ([a5de1ba](https://github.com/qiaopengjun5162/moonpub/commit/a5de1babf240ddfb120b94662120a723442820c7))
* **protocol:** 失败对象补齐 first_check 与 lesson 指针 ([#191](https://github.com/qiaopengjun5162/moonpub/issues/191)) ([a5de1ba](https://github.com/qiaopengjun5162/moonpub/commit/a5de1babf240ddfb120b94662120a723442820c7))
* **protocol:** 给全部命令级 JSON 载荷补 schema_version ([#167](https://github.com/qiaopengjun5162/moonpub/issues/167)) ([712cf5b](https://github.com/qiaopengjun5162/moonpub/commit/712cf5bc7fb05749703bdb39dd1b419d64ee6081))
* **protocol:** 给诊断/状态类 JSON 载荷补 schema_version ([#166](https://github.com/qiaopengjun5162/moonpub/issues/166)) ([21e567c](https://github.com/qiaopengjun5162/moonpub/commit/21e567c1b41d0162fc8608bf83ad99ead41afdc7))
* **protocol:** 错误码带诊断与教训指针，工作流带命令白名单 ([f3a559d](https://github.com/qiaopengjun5162/moonpub/commit/f3a559d80687e496f5187eb4fd5c0288269ee0e4))
* **protocol:** 错误码带诊断与教训指针，工作流带命令白名单 ([#189](https://github.com/qiaopengjun5162/moonpub/issues/189)) ([f3a559d](https://github.com/qiaopengjun5162/moonpub/commit/f3a559d80687e496f5187eb4fd5c0288269ee0e4))
* **publish-all:** add --douyin-confirm-publish to publish on Douyin ([#447](https://github.com/qiaopengjun5162/moonpub/issues/447)) ([57a5a38](https://github.com/qiaopengjun5162/moonpub/commit/57a5a38254bcc1264504149196a305efa2e20d13))
* **publish-all:** add --kuaishou-confirm-publish to publish on Kuaishou ([#455](https://github.com/qiaopengjun5162/moonpub/issues/455)) ([7aeecc0](https://github.com/qiaopengjun5162/moonpub/commit/7aeecc0a8744906bbfe0d7cdaeb0065cd4987dfc))
* **publish:** split publish-all planning into a pure plan step and add --explain ([#461](https://github.com/qiaopengjun5162/moonpub/issues/461)) ([742bb10](https://github.com/qiaopengjun5162/moonpub/commit/742bb10458094670ff22f55d4ff77743af50444c))
* **publish:** unify cross-platform publish ledger with publish-status and publish-all ([#424](https://github.com/qiaopengjun5162/moonpub/issues/424)) ([0cdb863](https://github.com/qiaopengjun5162/moonpub/commit/0cdb863770dba4f6b981e598dc07d9314458abd1))
* **push:** 自动把 SVG 光栅化、超限图压缩、摘要按 UTF-16 截断 ([27c8ace](https://github.com/qiaopengjun5162/moonpub/commit/27c8ace7cb89aa4bda1c7354ba08ba88ee239cfd))
* **quote:** add --photos for a facts-only quote + photo collection ([533e83d](https://github.com/qiaopengjun5162/moonpub/commit/533e83d4009e7e84a70171d9c5138b774814f712))
* **quote:** turn one sentence into a short article with facts-only rules ([476465b](https://github.com/qiaopengjun5162/moonpub/commit/476465b87f2b9a04a54b61007bbf443f8502acf3))
* **quote:** 一张封面图 + 一句原文就够（--cover / --title / --heading / --subheading） ([#368](https://github.com/qiaopengjun5162/moonpub/issues/368)) ([a290624](https://github.com/qiaopengjun5162/moonpub/commit/a290624418b22fc1b37ac0047fe793e8284c4ad3))
* **quote:** 把参考号的引文版式固化成 `layout: quote` ([#364](https://github.com/qiaopengjun5162/moonpub/issues/364)) ([7f1fbc5](https://github.com/qiaopengjun5162/moonpub/commit/7f1fbc5bcf09596484bbfffd2891eebddef6c717))
* **radar:** read YouTube search results from the embedded ytInitialData ([660d7b0](https://github.com/qiaopengjun5162/moonpub/commit/660d7b0d8f1f8011554f8e5498f4938d29208f1d))
* **radar:** register list platforms and report HTTP status on empty scrapes ([#325](https://github.com/qiaopengjun5162/moonpub/issues/325)) ([33bd1ee](https://github.com/qiaopengjun5162/moonpub/commit/33bd1eea78437d817b19e2385ad7d3a5547dddb7))
* **radar:** rescue title readability checks and one-line title candidates ([#504](https://github.com/qiaopengjun5162/moonpub/issues/504)) ([1e0fc37](https://github.com/qiaopengjun5162/moonpub/commit/1e0fc378f814b1bde82abcbf458bb943212fb394))
* **radar:** 新增 radar velocity 增速榜并把 YouTube 播放量落成结构化 views ([3de37c7](https://github.com/qiaopengjun5162/moonpub/commit/3de37c77e1ba694e32f65dfcbbe7be76fff66bfe))
* **radar:** 新增 radar velocity 增速榜并把 YouTube 播放量落成结构化 views ([fc670ea](https://github.com/qiaopengjun5162/moonpub/commit/fc670ea89d34ab6c926c239df1143601e9f91798))
* **radar:** 新增 v2ex 与 github-search 两个读取入口 ([340c9e3](https://github.com/qiaopengjun5162/moonpub/commit/340c9e3a55048e88df54e4193d0bc16325f61162))
* **radar:** 新增 v2ex 与 github-search 两个读取入口 ([1f749b6](https://github.com/qiaopengjun5162/moonpub/commit/1f749b65e195d18e0b2e2467903adf8bfbfc1462))
* **radar:** 标题建议的钩子改为从正文抽取，不再编造数字 ([d1018d7](https://github.com/qiaopengjun5162/moonpub/commit/d1018d7a2041df43eac43ff8626227ee79de5a7f))
* **receipt:** 立中立回执契约，把 xhs 裸 published 收成 Execution::Published（附 mutants.sh 假绿修复） ([#374](https://github.com/qiaopengjun5162/moonpub/issues/374)) ([f2e63a2](https://github.com/qiaopengjun5162/moonpub/commit/f2e63a296d74658b16e90e4fa67a453a24e275f7))
* **release:** reconcile published release assets ([#475](https://github.com/qiaopengjun5162/moonpub/issues/475)) ([ed6fe3d](https://github.com/qiaopengjun5162/moonpub/commit/ed6fe3df1866e6c0897f013a13c3c8ed3fc3aa28))
* **render:** 用 .render.json 记录产物溯源，新鲜度判断从「推断」改成「对账」 ([397ba31](https://github.com/qiaopengjun5162/moonpub/commit/397ba31765825c23016d3eb18555717071dddc33))
* **test:** 补上变异测试与架构边界检查，「测试很扎实」不再是推断 ([6f3dc09](https://github.com/qiaopengjun5162/moonpub/commit/6f3dc09dd08585ac15c926068df5d1369077abaf))
* **theme:** 把「禁用黄色」做成三道闸门，不再只写在文档里 ([1bba296](https://github.com/qiaopengjun5162/moonpub/commit/1bba296be857d4c489f1aae1e53d4dcf90dd3cf9))
* **tools:** 新增 landed-check 分支落地判据（三向 blob 比对，squash 后仍可判） ([#381](https://github.com/qiaopengjun5162/moonpub/issues/381)) ([7079eeb](https://github.com/qiaopengjun5162/moonpub/commit/7079eeb7a664d5543e4ba9c98df6629b2b5672ce))
* **twitter:** add X compose lane and xhs video notes ([#513](https://github.com/qiaopengjun5162/moonpub/issues/513)) ([e8ca859](https://github.com/qiaopengjun5162/moonpub/commit/e8ca859ac504a0b68c213f7e951fc664c5127cc1))
* **wechat-image:** add newspic preview/publish automation with full pre-publish settings ([#473](https://github.com/qiaopengjun5162/moonpub/issues/473)) ([1673eb8](https://github.com/qiaopengjun5162/moonpub/commit/1673eb81da4e945b6d15ca3bdb41c17f0a32705a))
* **wechat-image:** guard newspic publish with preview receipts and add inspect command ([#474](https://github.com/qiaopengjun5162/moonpub/issues/474)) ([83dbe76](https://github.com/qiaopengjun5162/moonpub/commit/83dbe769739a09e8e18c5e90b709d39c458689d0))
* **wechat-image:** 一条命令把本地图片发成公众号贴图消息 ([#402](https://github.com/qiaopengjun5162/moonpub/issues/402)) ([5820a00](https://github.com/qiaopengjun5162/moonpub/commit/5820a001b89563ab90a0f9b35b536f01faab2542))
* **wiki:** add moonpub wiki import ([#369](https://github.com/qiaopengjun5162/moonpub/issues/369)) ([77c8636](https://github.com/qiaopengjun5162/moonpub/commit/77c86366d9b4f07d9ea275843e55291ef5061ccb))
* **xhs-skill-upload:** honor display_name/description_zh and skip cache noise ([#500](https://github.com/qiaopengjun5162/moonpub/issues/500)) ([c6d28b3](https://github.com/qiaopengjun5162/moonpub/commit/c6d28b34c059eec65ed54423213f1a2e4732234f))
* **xhs:** add automated Xiaohongshu publish channel with probe mode ([7360fea](https://github.com/qiaopengjun5162/moonpub/commit/7360fea00b8bf48384292de2e31e50fe04a97267))
* **xhs:** keep a publish ledger so a command rerun cannot post twice ([ff92f4f](https://github.com/qiaopengjun5162/moonpub/commit/ff92f4fb713c84b303d058496a6ff0cc15187e25))
* **xhs:** let xhs-package accept human-written copy, still guarded ([#323](https://github.com/qiaopengjun5162/moonpub/issues/323)) ([606abd5](https://github.com/qiaopengjun5162/moonpub/commit/606abd50b390471061759c780669c5cc97510036))
* **xhs:** read-only account diagnosis with `xhs-analyze` ([0a1195f](https://github.com/qiaopengjun5162/moonpub/commit/0a1195f2eda97567e955f31f34755e2f39a16289))
* **xhs:** read-only search suggestions with `xhs-keywords` ([4db2bbd](https://github.com/qiaopengjun5162/moonpub/commit/4db2bbdb2d149218d52a16a440b7bcc8bd7606ea))
* **xhs:** read-only search suggestions with `xhs-keywords` ([d8b7305](https://github.com/qiaopengjun5162/moonpub/commit/d8b7305ef9cbee2f23d857855b8feb71ca9acdc6))
* **xhs:** surface copy_risk in the package checks without blocking ([cd9d30b](https://github.com/qiaopengjun5162/moonpub/commit/cd9d30b5d01b0c209d44d4458ead6e2272874f99))
* **xhs:** trusted tab click, image input marking, and published verdict ([5ed6ffa](https://github.com/qiaopengjun5162/moonpub/commit/5ed6ffa58aba6d929b869295ad785345a050c3e2))
* **xhs:** upload Agent Skills to Xiaohongshu RedSkill ([#494](https://github.com/qiaopengjun5162/moonpub/issues/494)) ([b72a7b2](https://github.com/qiaopengjun5162/moonpub/commit/b72a7b28add56fc912730b31999cb803a3275155))
* **xhs:** xhs-keywords 给每个下拉词打本地意图标签 ([008725c](https://github.com/qiaopengjun5162/moonpub/commit/008725cc9b9aa655fcdb659ba09012ebab4d9e1d))
* **xhs:** xhs-keywords 给每个下拉词打本地意图标签 ([fe3c2de](https://github.com/qiaopengjun5162/moonpub/commit/fe3c2de143307a245ac21633640d0255d6adb8b3))
* YouTube search in radar and read-only xhs-analyze ([ab55032](https://github.com/qiaopengjun5162/moonpub/commit/ab5503283b1ee0bb4dd991e5fef630c2e307a17f))
* **youtube:** 两条发布车道 — 有 OAuth 走 Data API v3，缺凭据落 Studio 自动化（默认不发布） ([#405](https://github.com/qiaopengjun5162/moonpub/issues/405)) ([d428990](https://github.com/qiaopengjun5162/moonpub/commit/d42899031a5e113c6f8224e264eb92b0427ec38e))
* 出站链路脱敏与 bili 轮落地，附 invariants 重编号和变异排除第四次重钉 ([#372](https://github.com/qiaopengjun5162/moonpub/issues/372)) ([36e15df](https://github.com/qiaopengjun5162/moonpub/commit/36e15dff58a7bc7bca2b71bbad5fcc3fac033585))
* 参考 tyrchen 补上重试、文件锁、图片去重三条失败路径 ([a5d1f3e](https://github.com/qiaopengjun5162/moonpub/commit/a5d1f3e290442cebd4df6a83dc80d82f3cda870a))


### Bug Fixes

* **ai:** give the AI channel its own error codes and reject truncated output ([#427](https://github.com/qiaopengjun5162/moonpub/issues/427)) ([baff1b4](https://github.com/qiaopengjun5162/moonpub/commit/baff1b4c223eb9da42fa7271006b70ea87b7a27a))
* **article:** BOM 不再吞掉 frontmatter，写反的方括号不再让整篇崩溃 ([#186](https://github.com/qiaopengjun5162/moonpub/issues/186)) ([6f7217b](https://github.com/qiaopengjun5162/moonpub/commit/6f7217bd1f4bd755397bace4907a74e9b66507c2))
* **cards,xhs:** measured card fit, error attribution, xhs source dedupe and original declaration ([#414](https://github.com/qiaopengjun5162/moonpub/issues/414)) ([5336070](https://github.com/qiaopengjun5162/moonpub/commit/5336070c28733a3a12850765d52149223ecb94bd))
* **cdp:** 登录态落盘如实汇报，空 cookie 不再覆盖可用 session.json ([0e31d40](https://github.com/qiaopengjun5162/moonpub/commit/0e31d4025eb42fdd11f4a080df3a7a6ad6714166))
* **ci:** clear RUSTFLAGS in release-asset-smoke job ([#511](https://github.com/qiaopengjun5162/moonpub/issues/511)) ([3b0360a](https://github.com/qiaopengjun5162/moonpub/commit/3b0360a77579d04cb4616a9a1b92440d4e9dab6a))
* **cli:** configure 拼错步骤名不再静默跳过 ([#179](https://github.com/qiaopengjun5162/moonpub/issues/179)) ([c081277](https://github.com/qiaopengjun5162/moonpub/commit/c0812777d52c909c744cc5c6833bb6874235eab7))
* **cli:** cookie 模式没覆盖的命令不再把人送回起点 ([#207](https://github.com/qiaopengjun5162/moonpub/issues/207)) ([c021a04](https://github.com/qiaopengjun5162/moonpub/commit/c021a04dabc1a792505f90fb651a4b1638366f17))
* **cli:** delete-draft 不再退进一条跑不起来的通道 ([#208](https://github.com/qiaopengjun5162/moonpub/issues/208)) ([2ac4e54](https://github.com/qiaopengjun5162/moonpub/commit/2ac4e54e90ae81aebdf5d30b43ece376822708aa))
* **cli:** init 拒绝第二个位置参数，子命令 --help 扫描所有位置 ([#178](https://github.com/qiaopengjun5162/moonpub/issues/178)) ([147a147](https://github.com/qiaopengjun5162/moonpub/commit/147a147dc1413f14435e3d0087fbc164dd69a585))
* **cli:** intake 的 flag 与位置参数顺序无关，带值 selector 不再吞开关 ([#175](https://github.com/qiaopengjun5162/moonpub/issues/175)) ([8cd7a84](https://github.com/qiaopengjun5162/moonpub/commit/8cd7a84d06f9a2db2b408d1f67d1be6a1a904a2c))
* **cli:** radar 六个子命令统一收口，带值 flag 不再吞开关 ([#177](https://github.com/qiaopengjun5162/moonpub/issues/177)) ([1e44aa8](https://github.com/qiaopengjun5162/moonpub/commit/1e44aa8082e6ccc1a2ff9490aa000bf445a39582))
* **cli:** status 打印的路径能直接当下一条命令用，README 首屏一句话说清 ([#203](https://github.com/qiaopengjun5162/moonpub/issues/203)) ([deaeba3](https://github.com/qiaopengjun5162/moonpub/commit/deaeba38d995d7e71a4167cfca59acfd240342df))
* **cli:** 位置参数与布尔 flag 顺序无关 ([#168](https://github.com/qiaopengjun5162/moonpub/issues/168)) ([2b76a57](https://github.com/qiaopengjun5162/moonpub/commit/2b76a5745cf402c6c751e9c0daeffe2f95f89bf2))
* **cli:** 前置开关不再被当成路径或 flag 值 ([16dfd5d](https://github.com/qiaopengjun5162/moonpub/commit/16dfd5d774904c6e8863d8cab111c98edf56d7dd))
* **cli:** 同一个文件不再有两种写法，工具印出的路径都能粘回自己的命令 ([#215](https://github.com/qiaopengjun5162/moonpub/issues/215)) ([2ea283f](https://github.com/qiaopengjun5162/moonpub/commit/2ea283fd9bf4b4b54e5c9d100906521427b2a1b0))
* **cli:** 后置 --json 在 help / version 上不再静默失效 ([#162](https://github.com/qiaopengjun5162/moonpub/issues/162)) ([d652527](https://github.com/qiaopengjun5162/moonpub/commit/d6525277a6ffb692e35b49e7b4cb931a302fb5d1))
* **cli:** 固定参数个数命令不再静默吞掉多余参数 ([#173](https://github.com/qiaopengjun5162/moonpub/issues/173)) ([7f0b903](https://github.com/qiaopengjun5162/moonpub/commit/7f0b90380b1f0ebc034886e1818cb503cf0e0a2e))
* **cli:** 带值 flag 命令支持 flag 前置且不再静默吞参数 ([#171](https://github.com/qiaopengjun5162/moonpub/issues/171)) ([dd34102](https://github.com/qiaopengjun5162/moonpub/commit/dd3410211a1ef32414a61933f3fc85529e1b6625))
* **cli:** 推荐的下一步必须真能推进，check/new/render 都以 next 收尾 ([#204](https://github.com/qiaopengjun5162/moonpub/issues/204)) ([f138b53](https://github.com/qiaopengjun5162/moonpub/commit/f138b53dc13ab2d3cdefd99577ed0164d65f61b8))
* **cli:** 缺微信凭据不再是一句死胡同，doctor 终于看凭据 ([#206](https://github.com/qiaopengjun5162/moonpub/issues/206)) ([#206](https://github.com/qiaopengjun5162/moonpub/issues/206)) ([e18450d](https://github.com/qiaopengjun5162/moonpub/commit/e18450d4e658710fb42a3f6d448cfb25d3606176))
* **cli:** 自由文本命令不再把标题砍成第一个词，手写循环也不再吞参数 ([#174](https://github.com/qiaopengjun5162/moonpub/issues/174)) ([2f1962d](https://github.com/qiaopengjun5162/moonpub/commit/2f1962d5291695e7b2b9cf33c9012908a3199246))
* **cli:** 裸跑 moonpub 的第一行就是该跑的命令 ([#205](https://github.com/qiaopengjun5162/moonpub/issues/205)) ([69c65da](https://github.com/qiaopengjun5162/moonpub/commit/69c65da3f5297b9ffeda4ab24500061a92446d21))
* **cli:** 配置发现不再按「第一个非 flag token」猜路径 ([#176](https://github.com/qiaopengjun5162/moonpub/issues/176)) ([a2fa930](https://github.com/qiaopengjun5162/moonpub/commit/a2fa9307053212332c4f5a52dd6ce57f58855781))
* **cli:** 零 flag 命令不再静默吞掉多余参数 ([#169](https://github.com/qiaopengjun5162/moonpub/issues/169)) ([7410fae](https://github.com/qiaopengjun5162/moonpub/commit/7410fae889f0122590dd09ad4dfb9be568aba503))
* **cli:** 非数字 media_id 是参数错误，不是通道错误 ([#209](https://github.com/qiaopengjun5162/moonpub/issues/209)) ([6881b26](https://github.com/qiaopengjun5162/moonpub/commit/6881b2693e8d056e43e02167900c50c185cdaccf))
* **codeblock:** 代码块不再依赖 white-space，公众号后台里不再一个 token 一行 ([#217](https://github.com/qiaopengjun5162/moonpub/issues/217)) ([ac54d9f](https://github.com/qiaopengjun5162/moonpub/commit/ac54d9ff0f1cd3132149906099c90cf11d3fa148))
* **codeblock:** 代码块里的空格改成 &nbsp;，公众号成品不再连成一片 ([#218](https://github.com/qiaopengjun5162/moonpub/issues/218)) ([d407a09](https://github.com/qiaopengjun5162/moonpub/commit/d407a0970ef88ed8a512cac39948ae6daffaee8a))
* **codeblock:** 空白不再单独成节点，词间空格不会被后台删掉 ([#231](https://github.com/qiaopengjun5162/moonpub/issues/231)) ([c2da0d2](https://github.com/qiaopengjun5162/moonpub/commit/c2da0d200a34f38ca560e543d2f8928cc32e20ef))
* **config:** init 生成的配置能被自己读回来，行尾注释不再污染主题名 ([#197](https://github.com/qiaopengjun5162/moonpub/issues/197)) ([9228cd0](https://github.com/qiaopengjun5162/moonpub/commit/9228cd02668dd7b1b11c7190fdcc29348c3b10af))
* **cover:** blueprint 封面设了 cover_tag 就不再盖 ARCHITECTURE 章 ([#272](https://github.com/qiaopengjun5162/moonpub/issues/272)) ([2ccffee](https://github.com/qiaopengjun5162/moonpub/commit/2ccffee8f9975c4430dfc1eb89ff8d8943146b2f))
* **cover:** decode covers by content, not by extension ([#305](https://github.com/qiaopengjun5162/moonpub/issues/305)) ([c6a2cb8](https://github.com/qiaopengjun5162/moonpub/commit/c6a2cb860e10f90ebebac6356d2e0181288f4411))
* **cover:** resolve cover thumb and orphan scan via COVER_EXTENSIONS ([570f78c](https://github.com/qiaopengjun5162/moonpub/commit/570f78c314040092170d9d6429cc47faa98c4f82))
* **cover:** 中文长标题生成 ai-lab 封面不再 panic（UTF-8 char boundary） ([#170](https://github.com/qiaopengjun5162/moonpub/issues/170)) ([fc9aac2](https://github.com/qiaopengjun5162/moonpub/commit/fc9aac2985be1f92cf277386243fbc8fd517d7f6))
* **cover:** 封面风格名写错改为硬失败，不再静默回退 editorial ([61ec0e2](https://github.com/qiaopengjun5162/moonpub/commit/61ec0e2680f6bef865864b7e92c28b252a7e647f))
* **deps:** resvg 0.45 → 0.50，把未维护的字体栈换成 harfrust/skrifa ([e723c69](https://github.com/qiaopengjun5162/moonpub/commit/e723c6913ee1c5a0352a31bda3c223a9aa8f48fb))
* **deps:** 升级 serde_json 到 1.0.157，修复三个安全公告 ([0a5ca38](https://github.com/qiaopengjun5162/moonpub/commit/0a5ca3803ae7ed4f4873f2c12785dfef8e5f9cbc))
* **docs:** escape raw Liquid delimiters so the pages build passes ([#486](https://github.com/qiaopengjun5162/moonpub/issues/486)) ([d0c3d36](https://github.com/qiaopengjun5162/moonpub/commit/d0c3d36864de119d134b6ec17eafbce5e029fcf3))
* **docs:** 安装链接改用 latest，版本口径钉成契约测试 ([07ede1e](https://github.com/qiaopengjun5162/moonpub/commit/07ede1ebef50e52dc42fa58d526d28f4347cb5cf))
* **docs:** 安装链接改用 latest，版本口径钉成契约测试 ([#190](https://github.com/qiaopengjun5162/moonpub/issues/190)) ([07ede1e](https://github.com/qiaopengjun5162/moonpub/commit/07ede1ebef50e52dc42fa58d526d28f4347cb5cf))
* **docs:** 落地页能力数字对齐源码注册表，并加闸门防再次漂移 ([393ad31](https://github.com/qiaopengjun5162/moonpub/commit/393ad31d2c4642efb6afef9ff7b48a09bfa9c810))
* **douyin:** harden publish form filling and pre-publish verification ([#480](https://github.com/qiaopengjun5162/moonpub/issues/480)) ([25c16b8](https://github.com/qiaopengjun5162/moonpub/commit/25c16b8a0ee5a06cc2a642668f7376eea5b96584))
* **douyin:** 标题 20 字符上限改为硬闸（包 passed + 发布前拒绝） ([#419](https://github.com/qiaopengjun5162/moonpub/issues/419)) ([4975cf9](https://github.com/qiaopengjun5162/moonpub/commit/4975cf9d72aeba84506e29cefebe9215dc0f8215))
* **errors:** 拆分非微信平台的浏览器失败码，吸收黑灯软件工厂反馈原则 ([#507](https://github.com/qiaopengjun5162/moonpub/issues/507)) ([c1bb67c](https://github.com/qiaopengjun5162/moonpub/commit/c1bb67cec8a1c825c88bd176d00e5a4946426df1))
* **export:** date 严格校验，堵住 TOML 注入与路径穿越 ([0130c1a](https://github.com/qiaopengjun5162/moonpub/commit/0130c1a03a2587e56c01b70848c41fd56c503d9d))
* **export:** 导出的博客日期是 1970、摘要是标题、分类硬编码、图片全断链 ([#276](https://github.com/qiaopengjun5162/moonpub/issues/276)) ([e766a91](https://github.com/qiaopengjun5162/moonpub/commit/e766a91cf5e3e36b020f7ae9a002292891bcfc50))
* **fetch:** 按 host 判来源，封面扩展名清单收口为单一常量 ([760a3f6](https://github.com/qiaopengjun5162/moonpub/commit/760a3f6b109d54cc29c591eef43587c0719ca7aa))
* **footer:** 配置文案与二维码地址不再注入 HTML ([#223](https://github.com/qiaopengjun5162/moonpub/issues/223)) ([60b30aa](https://github.com/qiaopengjun5162/moonpub/commit/60b30aa4f97475e6b402fc0a7f36ee28c347eff2))
* **gates:** bind verification evidence to the commit, not the checkout ([#366](https://github.com/qiaopengjun5162/moonpub/issues/366)) ([2301b91](https://github.com/qiaopengjun5162/moonpub/commit/2301b917101f3b2f91dfd40db9dde7caf8111c6b))
* **gates:** make the registered --selftest gates actually run ([#463](https://github.com/qiaopengjun5162/moonpub/issues/463)) ([4606466](https://github.com/qiaopengjun5162/moonpub/commit/4606466a1e7cee07b2efa914f56f64c369b8b91d))
* **gates:** red-gate release PRs that list the same work twice ([#360](https://github.com/qiaopengjun5162/moonpub/issues/360)) ([7f59e4d](https://github.com/qiaopengjun5162/moonpub/commit/7f59e4d173d2dce8c593e35ae46da926b7ac3359))
* **gates:** refuse release PRs that publish nothing new ([#352](https://github.com/qiaopengjun5162/moonpub/issues/352)) ([015e8be](https://github.com/qiaopengjun5162/moonpub/commit/015e8be4782e3861059f9eeea9c9ccf1eb44d929))
* **gates:** scope release-PR content checks to changelog-visible commits ([#357](https://github.com/qiaopengjun5162/moonpub/issues/357)) ([ee7cf88](https://github.com/qiaopengjun5162/moonpub/commit/ee7cf88981bfec8d3948a83ee37a12ad3c8a36a2))
* **gates:** 登记表声称的 flag 必须是 recipe 真跑的那条（两道格式门禁原来恒真） ([#506](https://github.com/qiaopengjun5162/moonpub/issues/506)) ([35dd0df](https://github.com/qiaopengjun5162/moonpub/commit/35dd0df999168048dabeef4529d57a6300dabd6e))
* **help:** keep the English help registry free of Chinese notes ([c2d3c89](https://github.com/qiaopengjun5162/moonpub/commit/c2d3c89f0e65976c089f98e7e44242aefb2447df))
* **help:** rename Publish group to platform backends ([#423](https://github.com/qiaopengjun5162/moonpub/issues/423)) ([635d240](https://github.com/qiaopengjun5162/moonpub/commit/635d240fac88624c02a61742f9d2512b9266d533))
* **http:** scrub OIDC, OAuth code and S3 presign credential keys ([#451](https://github.com/qiaopengjun5162/moonpub/issues/451)) ([699d1bb](https://github.com/qiaopengjun5162/moonpub/commit/699d1bb5c458ef0e7e8a65ef4126cbe6d227eed6))
* **http:** scrub percent-encoded query keys and multi-at userinfo ([#450](https://github.com/qiaopengjun5162/moonpub/issues/450)) ([34ded0d](https://github.com/qiaopengjun5162/moonpub/commit/34ded0da0c5b71e9b0aa4c65b9c91cc17be691fa))
* **http:** 出站请求统一到 http_client，补上缺失的读超时 ([1157b4d](https://github.com/qiaopengjun5162/moonpub/commit/1157b4d2a27195dcdcf7435e55a1d3a048b36c2d))
* **humanize:** 中英混排文章不再 panic，30 字节回退窗口对齐字符边界 ([#182](https://github.com/qiaopengjun5162/moonpub/issues/182)) ([6accdbc](https://github.com/qiaopengjun5162/moonpub/commit/6accdbc555295fc1d6f64910ca55eb7ac39bf6ba))
* **image_prep:** SVG 超容回退按字节命名后缀，压缩阶梯跳过重复编码 ([25222b5](https://github.com/qiaopengjun5162/moonpub/commit/25222b51809ce619ba89c338ddeb8dcaa6c45df7))
* **image_prep:** SVG 默认字体族改成数据库里真实存在的那个 ([70e5483](https://github.com/qiaopengjun5162/moonpub/commit/70e5483272b0d2f6f46447e97af095373e4eeb5d))
* **image_prep:** 没有字体时 SVG 文字会静默消失，现在会提示 ([336fd8a](https://github.com/qiaopengjun5162/moonpub/commit/336fd8a0aaac0d2344c718d6c5020b1bda02cba1))
* **images:** 快手包改为复用 image_frame 底座，并补上「不许有第二处编码器」的机检 ([#403](https://github.com/qiaopengjun5162/moonpub/issues/403)) ([88cc037](https://github.com/qiaopengjun5162/moonpub/commit/88cc0376c7ffef6469d08777613e3510434f6dba))
* **intake:** quote every Inbox frontmatter value written by intake video ([27e4086](https://github.com/qiaopengjun5162/moonpub/commit/27e4086ad6124f90c8a4f7c28ea726e2efef6db8))
* **intake:** use the first materialized transcript candidate ([#291](https://github.com/qiaopengjun5162/moonpub/issues/291)) ([6df1d96](https://github.com/qiaopengjun5162/moonpub/commit/6df1d961b9932830ed4df2a071a4fa545b5b1fce))
* **kuaishou:** 裸经纬度数值对命中坐标硬门 ([#413](https://github.com/qiaopengjun5162/moonpub/issues/413)) ([19f4fee](https://github.com/qiaopengjun5162/moonpub/commit/19f4fee823008aac631f2a1b7bd52263b8d3a4a7))
* **layout:** 代码行显式归零 white-space，预检拦下 pre 系列旧产物 ([#228](https://github.com/qiaopengjun5162/moonpub/issues/228)) ([40421c5](https://github.com/qiaopengjun5162/moonpub/commit/40421c5f19bc0cf0f93a66a6362fb63832ff029f))
* **login:** 扫码等待时长可由 MOONPUB_LOGIN_TIMEOUT_SECS 拉长，超时文案改用真实秒数 ([#270](https://github.com/qiaopengjun5162/moonpub/issues/270)) ([6945ff9](https://github.com/qiaopengjun5162/moonpub/commit/6945ff9b36af2bb91f32a61f63dd3b115783f5c2))
* **markdown:** ::: 块的正文也走块解析器，卡片里的代码块不再是行内 span ([#216](https://github.com/qiaopengjun5162/moonpub/issues/216)) ([e1f4c3c](https://github.com/qiaopengjun5162/moonpub/commit/e1f4c3cfbbceaaf24eb8e9978de5719fff83c940))
* **markdown:** 孤立 | 行不再让整篇文章渲染崩溃 ([#185](https://github.com/qiaopengjun5162/moonpub/issues/185)) ([f389f49](https://github.com/qiaopengjun5162/moonpub/commit/f389f49edfcab672a3fdfe5a20421b165e75515b))
* **markdown:** 无空格井号标题与表格管道符不再泄漏到微信正文 ([#184](https://github.com/qiaopengjun5162/moonpub/issues/184)) ([a229d94](https://github.com/qiaopengjun5162/moonpub/commit/a229d94fd46738d97fbe7c72f059b2d9ddeb3138))
* **mutants:** mktemp -t 在 GNU coreutils 上直接报错，改用带 X 的路径模板 ([35c6992](https://github.com/qiaopengjun5162/moonpub/commit/35c69927510d92c257ce03868e9609336fee7bdd))
* **mutants:** re-pin ai.rs exclusion coordinates that drifted to zero hits ([#430](https://github.com/qiaopengjun5162/moonpub/issues/430)) ([9e59474](https://github.com/qiaopengjun5162/moonpub/commit/9e5947420ae15caf407be77449cb0258b264ba9e))
* **mutants:** re-pin drifted exclude coordinates and re-record evidence ([#336](https://github.com/qiaopengjun5162/moonpub/issues/336)) ([3a0c354](https://github.com/qiaopengjun5162/moonpub/commit/3a0c354d4e91b5b25bef864995de832b05bed415))
* **mutants:** re-pin the copy_risk exclusion coordinate drifted by [#471](https://github.com/qiaopengjun5162/moonpub/issues/471) ([#478](https://github.com/qiaopengjun5162/moonpub/issues/478)) ([b2da2ab](https://github.com/qiaopengjun5162/moonpub/commit/b2da2ab46db1959afeb9bb64776fd5d69a1cdadd))
* **preflight:** 正文读不出来时不再谎报通过 ([cea7cad](https://github.com/qiaopengjun5162/moonpub/commit/cea7cad89a3c1aab8c5a4a46420b869f0455fb85))
* **preview:** 打开前也校验产物新鲜度，别让人对着旧排版改代码 ([1fe0ad2](https://github.com/qiaopengjun5162/moonpub/commit/1fe0ad28d72d4e4c1f1f45d4b027293f2cfcaace))
* **protocol:** error/v1 的 next_step 不再泄漏散文 ([#165](https://github.com/qiaopengjun5162/moonpub/issues/165)) ([44ccda1](https://github.com/qiaopengjun5162/moonpub/commit/44ccda19c262eb3cc88cd973dd2ffc1aa1fe2e21))
* **publish:** 复核结论接进收尾输出，不再「四项全 ⚠」之后打 ✓ done ([f7a6d0c](https://github.com/qiaopengjun5162/moonpub/commit/f7a6d0c0fbadc8084755937979eb5afbdfcc61ea))
* **publish:** 复核落到别的草稿时点名说破，不再和「没保存」混为一谈 ([40fb4b7](https://github.com/qiaopengjun5162/moonpub/commit/40fb4b704138e754d17f70ff06eea1d322aad535))
* **publish:** 复核读空时重载重读一遍，并把「没渲染」与「没保存」分开说 ([77c9ebd](https://github.com/qiaopengjun5162/moonpub/commit/77c9ebd31995e07518e619719b5038ec5f1b5d3b))
* **publish:** 快手描述上限改 500 并修复视频号图文真发 ([#495](https://github.com/qiaopengjun5162/moonpub/issues/495)) ([d510c55](https://github.com/qiaopengjun5162/moonpub/commit/d510c55b24789d20ca42b7ebeca2af3fe51cac5e))
* **push:** --render 必须真的重渲，旧产物判据只看 style 属性 ([e12b433](https://github.com/qiaopengjun5162/moonpub/commit/e12b433ef658e1300eb31e3ebaf51b5bd770a458))
* **push:** 推送前拦下过期产物，旧 white-space 或源比产物新都拒绝 ([ac799e6](https://github.com/qiaopengjun5162/moonpub/commit/ac799e68ed2de0c60350f126473417bd7aafd22a))
* **push:** 状态记录失败不再静默，记不下 media_id 时回滚刚建的草稿 ([5868e97](https://github.com/qiaopengjun5162/moonpub/commit/5868e97d8a118a8d3e9d2b2b439366beeb35e3c1))
* **push:** 登录态过期在本地报错，微信域判定收口为后缀匹配 ([37cf86a](https://github.com/qiaopengjun5162/moonpub/commit/37cf86a3902d20bcec28cc7090652694b6521707))
* **quote:** write explicit non-yellow cover_style so quote articles ship clean ([4eba290](https://github.com/qiaopengjun5162/moonpub/commit/4eba29046d19383651be82a6b2e2a7d1c44d92d5))
* **quote:** 引文短文补回标准结尾，只去掉入群二维码 ([#370](https://github.com/qiaopengjun5162/moonpub/issues/370)) ([0ce2494](https://github.com/qiaopengjun5162/moonpub/commit/0ce24940c70e4a7bacc0d6831e362c673810e098))
* **radar:** dedupe trend samples at the single read entry ([#317](https://github.com/qiaopengjun5162/moonpub/issues/317)) ([7a67321](https://github.com/qiaopengjun5162/moonpub/commit/7a67321aa4bd65c3783e0d9bbaf7daeb26ab495c))
* **radar:** radar import 非法互动数值不再静默变空，失败时整批零写入 ([#181](https://github.com/qiaopengjun5162/moonpub/issues/181)) ([e8c1e6d](https://github.com/qiaopengjun5162/moonpub/commit/e8c1e6d89c5778fa9da698c4ad75efafe79cc437))
* **radar:** 修复抓取畸形 HTML 时 panic（字节窗口未对齐字符边界） ([#172](https://github.com/qiaopengjun5162/moonpub/issues/172)) ([df19581](https://github.com/qiaopengjun5162/moonpub/commit/df1958184c55a4e4709a41556e1b1df8673a27e6))
* **release:** 更正 [#257](https://github.com/qiaopengjun5162/moonpub/issues/257) 写错的退出码——`gh pr checks` 空列表是 exit 1，不是 0 ([#258](https://github.com/qiaopengjun5162/moonpub/issues/258)) ([dff03ec](https://github.com/qiaopengjun5162/moonpub/commit/dff03ec2710236def23db157b947fb45b2fc00ff))
* **release:** 查被扣住的 run 改用客户端按 head_sha 过滤，服务端 head_sha 对 PR run 返回 0 ([a421199](https://github.com/qiaopengjun5162/moonpub/commit/a4211999fb15de87d133b92a654217086547f465))
* **render:** href/src 里的危险协议换成 #，本地预览不再执行 javascript: ([#221](https://github.com/qiaopengjun5162/moonpub/issues/221)) ([3e367c6](https://github.com/qiaopengjun5162/moonpub/commit/3e367c63d29dab152a4929c69640347c2dd9f659))
* **render:** setext 标题不再印成空 &lt;mark&gt; 和半个 == ([#210](https://github.com/qiaopengjun5162/moonpub/issues/210)) ([b673f51](https://github.com/qiaopengjun5162/moonpub/commit/b673f514553e5bde94628e82bb45967283d40a54))
* **render:** 一段话不再被印成三段 ([#213](https://github.com/qiaopengjun5162/moonpub/issues/213)) ([5c9b014](https://github.com/qiaopengjun5162/moonpub/commit/5c9b014a0cf5896a7d9c432019c88b7217ab404e))
* **render:** 三级强调不再漏裸星号，五六级标题不再印出井号 ([#196](https://github.com/qiaopengjun5162/moonpub/issues/196)) ([8f1e463](https://github.com/qiaopengjun5162/moonpub/commit/8f1e463ad08b08cbc3622df9793e6869a131967f))
* **render:** 列表项的缩进续行不再掉成顶格段落 ([#212](https://github.com/qiaopengjun5162/moonpub/issues/212)) ([cd6309b](https://github.com/qiaopengjun5162/moonpub/commit/cd6309b4c646fa4da9596bb2b7392d8746bbbe2b))
* **render:** 块底色改用 theme.block_bg，修深色主题总结块白底浅字 ([#262](https://github.com/qiaopengjun5162/moonpub/issues/262)) ([72f9e88](https://github.com/qiaopengjun5162/moonpub/commit/72f9e88dca30d961804498b4fbeae9f2c051d366))
* **render:** 嵌套列表保住层级，引用里的列表不再漏 - 号 ([#194](https://github.com/qiaopengjun5162/moonpub/issues/194)) ([ccd78ff](https://github.com/qiaopengjun5162/moonpub/commit/ccd78ffe93bcdd14df742ab1c37eddd8bb99efa9))
* **render:** 引用块与正文根 section 显式左对齐，微信两端对齐不再拉散短行 ([84d99f9](https://github.com/qiaopengjun5162/moonpub/commit/84d99f97f226a94be1461a1bc0fb46e4243d235d))
* **render:** 引用块里的块级结构交回同一个块解析器，不再漏标记 ([#200](https://github.com/qiaopengjun5162/moonpub/issues/200)) ([7972114](https://github.com/qiaopengjun5162/moonpub/commit/79721144a2e649548cd79f7e100065ad4292ba36))
* **render:** 引用式链接不再把定义行印成正文，徽章按方括号嵌套配对 ([#202](https://github.com/qiaopengjun5162/moonpub/issues/202)) ([391cbf1](https://github.com/qiaopengjun5162/moonpub/commit/391cbf1ccd64894e678c52370632d8e634d87ccc))
* **render:** 微信摘要按字符截断，preflight 的 pass 不再与 draft.json 分叉 ([#183](https://github.com/qiaopengjun5162/moonpub/issues/183)) ([06e979f](https://github.com/qiaopengjun5162/moonpub/commit/06e979f45ad23e780c6c21010744bd7aa22dc9a0))
* **render:** 括号链接不再截成死链，段中图片不再嵌套 &lt;p&gt; ([929702a](https://github.com/qiaopengjun5162/moonpub/commit/929702a8eb28c44cfe3f5ab4442dc347bb6377cf))
* **render:** 括号链接不再截成死链，段中图片不再嵌套 &lt;p&gt; ([#193](https://github.com/qiaopengjun5162/moonpub/issues/193)) ([929702a](https://github.com/qiaopengjun5162/moonpub/commit/929702a8eb28c44cfe3f5ab4442dc347bb6377cf))
* **render:** 摘要按 UTF-16 单位截断，封面扩展名只从 URL path 取 ([76cba14](https://github.com/qiaopengjun5162/moonpub/commit/76cba14661b207b70a31340c8ad9d30523fed8fe))
* **render:** 无边框 Markdown 表格不再整块漏成正文 ([7addbcc](https://github.com/qiaopengjun5162/moonpub/commit/7addbcc93fb42c23ac9a59cd9dd8bff6819d3832))
* **render:** 无边框 Markdown 表格不再整块漏成正文 ([#192](https://github.com/qiaopengjun5162/moonpub/issues/192)) ([7addbcc](https://github.com/qiaopengjun5162/moonpub/commit/7addbcc93fb42c23ac9a59cd9dd8bff6819d3832))
* **render:** 正文里的 `<div>` 不再变成真标签，用户文本一律转义 ([#219](https://github.com/qiaopengjun5162/moonpub/issues/219)) ([88ea7a5](https://github.com/qiaopengjun5162/moonpub/commit/88ea7a5095d644d837e1ef010a1c4afb5b48c476))
* **render:** 波浪线围栏不再把代码煮成正文 ([#211](https://github.com/qiaopengjun5162/moonpub/issues/211)) ([5f91437](https://github.com/qiaopengjun5162/moonpub/commit/5f91437b6632ac53aed65596e2aba0ace0a25b94))
* **render:** 空主题名回落到默认主题，别再让渲染整条失败 ([#230](https://github.com/qiaopengjun5162/moonpub/issues/230)) ([868359c](https://github.com/qiaopengjun5162/moonpub/commit/868359cb1d08650ec0f69b9f6cb2cbc280b3a02e))
* **render:** 行内元素之间的空格落成 &nbsp;，成品里文字不再粘在一起 ([#220](https://github.com/qiaopengjun5162/moonpub/issues/220)) ([bdbb2e0](https://github.com/qiaopengjun5162/moonpub/commit/bdbb2e079493efe4c37c1c312a8edffdc4a5cbf7))
* **render:** 链接标题不再塞进 href，&lt;url&gt; 自动链接不再拆坏 ([#195](https://github.com/qiaopengjun5162/moonpub/issues/195)) ([9fd9587](https://github.com/qiaopengjun5162/moonpub/commit/9fd9587dadc509c1a9f1b748a055e5e57410bb1e))
* **rescue:** merge stranded worktree fixes and tighten clean ledger ([#476](https://github.com/qiaopengjun5162/moonpub/issues/476)) ([1e13bad](https://github.com/qiaopengjun5162/moonpub/commit/1e13bad4ecda0da5f89e3699f899a108504471e8))
* **scripts:** 变异差量档按 merge-base 取，堵住静默错范围（附变异轮 7 个变异体完整取证） ([#380](https://github.com/qiaopengjun5162/moonpub/issues/380)) ([1a1f429](https://github.com/qiaopengjun5162/moonpub/commit/1a1f429d093b9ca70eb5e64f4356172eaca42b1a))
* **security:** 转义按出口分口径，TOML / CSS / HTTP 头不再可注入 ([#225](https://github.com/qiaopengjun5162/moonpub/issues/225)) ([e1336e0](https://github.com/qiaopengjun5162/moonpub/commit/e1336e050fb031609abfb6baf3e29a98aefe6a14))
* **status:** 已推送的文章不再被当成「只渲染过」 ([#214](https://github.com/qiaopengjun5162/moonpub/issues/214)) ([22dc76b](https://github.com/qiaopengjun5162/moonpub/commit/22dc76b5eeef00a3323535bd36728fb48c0fce7c))
* **test:** 每周变异测试改成「改动行 + 单片上限」，让时长可预测 ([3a6b3d8](https://github.com/qiaopengjun5162/moonpub/commit/3a6b3d83cc73d6063d3cae36db9ab7e2bb804dea))
* **theme:** mist 正文与图片垫底改纯白，去掉微信里那块白灰色带 ([#274](https://github.com/qiaopengjun5162/moonpub/issues/274)) ([23890bb](https://github.com/qiaopengjun5162/moonpub/commit/23890bb6fbcf0a7ceb43e75f3b55494e79fa1225))
* **theme:** 拼错的主题名不再静默降级，check 不再谎报 publishable ([#180](https://github.com/qiaopengjun5162/moonpub/issues/180)) ([14e70ad](https://github.com/qiaopengjun5162/moonpub/commit/14e70ad32a510f8a8ae943ac16c7ad928178c9e6))
* **tools:** make clean.toml's header count a reconciled figure, not a stale comment ([#460](https://github.com/qiaopengjun5162/moonpub/issues/460)) ([da2e149](https://github.com/qiaopengjun5162/moonpub/commit/da2e149c35aab79bdab54dee67188a583811a541))
* **update-draft:** 推已有草稿前也校验产物新鲜度 ([a824844](https://github.com/qiaopengjun5162/moonpub/commit/a8248442384efc67a7a84a0d608653ad1506ed51))
* **wechat:** reject a draft json without articles instead of panicking ([62996b7](https://github.com/qiaopengjun5162/moonpub/commit/62996b7f8a034bbc7b939e715e64aa8191fec62a))
* **xhs-skill-upload:** avoid obstructed clicks and surface dynamic toast errors ([#503](https://github.com/qiaopengjun5162/moonpub/issues/503)) ([0c61701](https://github.com/qiaopengjun5162/moonpub/commit/0c61701481aa4a96e10c85d7dcb0726bf6c1f971))
* **xhs-skill-upload:** retry login restore, wait for tags, classify failures ([#505](https://github.com/qiaopengjun5162/moonpub/issues/505)) ([52adcff](https://github.com/qiaopengjun5162/moonpub/commit/52adcffa35bbbbd81499c09e6ed22fc2f32d0a5e))
* **xhs:** exclude unchecked in original-declaration modal and click the checkbox via DOM ([#477](https://github.com/qiaopengjun5162/moonpub/issues/477)) ([2345408](https://github.com/qiaopengjun5162/moonpub/commit/2345408aacf01587183f670d38772a3b80c8d244))
* **xhs:** hit-test the publish button before clicking it ([0afe021](https://github.com/qiaopengjun5162/moonpub/commit/0afe021160af7936f553acad8c799aa19c5995c7))
* **xhs:** make "is this evidence still valid" a check, not a memory ([#309](https://github.com/qiaopengjun5162/moonpub/issues/309)) ([ff63e1d](https://github.com/qiaopengjun5162/moonpub/commit/ff63e1d9a279bb87588152d3a67832645a2b63ba))
* **xhs:** measure titles with the platform's ruler, not char count ([1238caa](https://github.com/qiaopengjun5162/moonpub/commit/1238caa12f2cdf7a5164da889a44d2cd0adde78c))
* **xhs:** replay saved session when skill-hub bounces to login ([#499](https://github.com/qiaopengjun5162/moonpub/issues/499)) ([e236daf](https://github.com/qiaopengjun5162/moonpub/commit/e236daf5c8ed1d0000e4480b192c613aea3032ad))
* **xhs:** send real Enter for line breaks and keep topic tags in body ([4308d53](https://github.com/qiaopengjun5162/moonpub/commit/4308d537c4c3e57a44510be4cb88666304acfd1c))
* **xhs:** stage images in a temp dir and record CDP events while waiting for the editor ([af00640](https://github.com/qiaopengjun5162/moonpub/commit/af006400da983ab714d40acdffd01ae18f5c7507))
* **xhs:** switch to image tab and enter edit view before filling ([9278b14](https://github.com/qiaopengjun5162/moonpub/commit/9278b142219f0db12a664735289239816bd20d34))
* **xhs:** treat login-page URL as not logged in, guard the predicate ([b7a63a8](https://github.com/qiaopengjun5162/moonpub/commit/b7a63a8fb8743f64027fafee4fb2de5f80e8100e))
* **xhs:** verify publish landing before reporting success; click real publish control ([2bb52cf](https://github.com/qiaopengjun5162/moonpub/commit/2bb52cf760c2f08ef399254e6226d99ce45ff16a))
* **youtube:** make oauth state unique within the same clock tick ([#446](https://github.com/qiaopengjun5162/moonpub/issues/446)) ([05862d1](https://github.com/qiaopengjun5162/moonpub/commit/05862d11f009ab1161a38ac4d69ab4dd3ad6c1df))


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
* **cover:** 按职责拆成 mod/styles/ai/capture 四个文件 ([#246](https://github.com/qiaopengjun5162/moonpub/issues/246)) ([0e8a0bb](https://github.com/qiaopengjun5162/moonpub/commit/0e8a0bb1e75b7e2b0bf06a3d0df1281337d2ba42))
* **dotenv:** split load_dotenv into parse/apply behind a recorded golden test ([#458](https://github.com/qiaopengjun5162/moonpub/issues/458)) ([688c8c0](https://github.com/qiaopengjun5162/moonpub/commit/688c8c0b0b7232cfee3275d82d3b37c3ee20e77d))
* **export:** split export.rs into export/mod.rs + zola.rs ([e6df0e0](https://github.com/qiaopengjun5162/moonpub/commit/e6df0e0def580f0db6716e69976be9ee497e7bf1))
* **image-frame:** 把画框重编码从 xhs 抽成底座，并用 main 实测 hash 钉住对外字节 ([#396](https://github.com/qiaopengjun5162/moonpub/issues/396)) ([7dc6868](https://github.com/qiaopengjun5162/moonpub/commit/7dc6868598a73de7c2fe5b94a16909874cea340f))
* **init:** 把 stdin 抽成 WizardIo，行覆盖 26.46% 到 95.36% ([#253](https://github.com/qiaopengjun5162/moonpub/issues/253)) ([7c9f9fd](https://github.com/qiaopengjun5162/moonpub/commit/7c9f9fd1216054ae713a33890b2e577e6fb2a075))
* **invariants:** move invariant checker into Rust bin ([#322](https://github.com/qiaopengjun5162/moonpub/issues/322)) ([8ab12fe](https://github.com/qiaopengjun5162/moonpub/commit/8ab12fe6c4fc43fe494300e96d4ca58e5e8a8afb))
* **preflight:** split extract_local_image_refs helpers behind a recorded golden table ([#466](https://github.com/qiaopengjun5162/moonpub/issues/466)) ([61ae7d4](https://github.com/qiaopengjun5162/moonpub/commit/61ae7d48ae2ccbe12aff4999c1292e4c34fc2e37))
* **publish:** 把 configure 的步骤序列变成数据，行覆盖 12.68% 到 33.17% ([#252](https://github.com/qiaopengjun5162/moonpub/issues/252)) ([2808885](https://github.com/qiaopengjun5162/moonpub/commit/2808885d08f1ed1262e009c1aa26093f8d628290))
* **radar:** extract extract_real_numbers helpers behind a recorded golden table ([#456](https://github.com/qiaopengjun5162/moonpub/issues/456)) ([27f6af9](https://github.com/qiaopengjun5162/moonpub/commit/27f6af9c139309faf1e49f5e681b698ef4b13783))
* **ship:** 拆出凭据/封面/落盘 helper，行覆盖 24% 到 57% ([#250](https://github.com/qiaopengjun5162/moonpub/issues/250)) ([49b24b1](https://github.com/qiaopengjun5162/moonpub/commit/49b24b1f126132cc0ea173d556f25c8eef055017))
* **upload:** 图片上传的 MIME、multipart 与校验收口成单一实现 ([4661b6a](https://github.com/qiaopengjun5162/moonpub/commit/4661b6a0f70554f65276579ed07c594942d9fc1b))
* **xhs:** extract collect_hashtags behind a recorded golden table ([#454](https://github.com/qiaopengjun5162/moonpub/issues/454)) ([3dfe0e5](https://github.com/qiaopengjun5162/moonpub/commit/3dfe0e5956ab518245d51ec9d27299de432029b1))
* **xhs:** move evidence freshness checker into Rust bin ([#320](https://github.com/qiaopengjun5162/moonpub/issues/320)) ([d77ea4f](https://github.com/qiaopengjun5162/moonpub/commit/d77ea4f3fc89177064490c32b5a1289059b77d4a))
* **yaml:** consolidate three frontmatter escapers into one authority ([#313](https://github.com/qiaopengjun5162/moonpub/issues/313)) ([ac28ae9](https://github.com/qiaopengjun5162/moonpub/commit/ac28ae91be31c51f69e4d3fc6f9facafa0f5a9f5))


### Reverts

* **ci:** 撤销跳过 release-please job 的 if，它会连 draft release 一起跳掉 ([57cd25b](https://github.com/qiaopengjun5162/moonpub/commit/57cd25b4918fceccde401e1c7ac1752e8714ae21))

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
