//! 把四页物联网课件重绘成 1080×1440（3:4）的小红书爆款风竖版知识卡片。
//!
//! 纯 Rust、零依赖：写 HTML → headless Chrome 截图 → 落 `wechat-cards/`，
//! 同时用 Chrome `--dump-dom` 实测每张卡的 scrollHeight / 最底 / 最右坐标，
//! 溢出直接报错退出，不靠肉眼判断。
//!
//! ```bash
//! rustc -O --edition 2021 gen_cards.rs -o /tmp/iot_cards
//! cd writing/articles/21-物联网 && /tmp/iot_cards
//! ```
//!
//! 内容只来自四张原始课件截图，不增加外部事实；口诀式短句只是压缩连接词。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const CHROME: &str = "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
const CARD_W: u32 = 1080;
const CARD_H: u32 = 1440;
/// `.card` padding-bottom = 58px；最底内容不得超过 1440 - 58。
const MAX_BOTTOM: i32 = 1382;
/// `.card` padding-right = 76px。
const MAX_RIGHT: i32 = 1010;

const CSS: &str = r##"
* { margin: 0; padding: 0; box-sizing: border-box; }
html, body { width: 1080px; height: 1440px; overflow: hidden; }
body {
  font-family: "PingFang SC", "Hiragino Sans GB", "Microsoft YaHei", sans-serif;
  -webkit-font-smoothing: antialiased;
  background: #FBF5E9;
  color: #161616;
}
.card {
  position: relative; width: 1080px; height: 1440px;
  padding: 74px 76px 58px;
  display: flex; flex-direction: column;
  overflow: hidden;
  background:
    radial-gradient(circle at 1px 1px, rgba(22, 22, 22, .13) 2px, transparent 2.4px) 0 0 / 46px 46px,
    #FBF5E9;
}
.deco-layer { position: absolute; inset: 0; overflow: hidden; pointer-events: none; }
.deco { position: absolute; border-radius: 50%; }
.deco-a { width: 600px; height: 600px; right: -200px; top: -190px; background: #DCE4FF; opacity: .7; }
.deco-b { width: 360px; height: 360px; left: -160px; bottom: -140px; background: #FFE45C; opacity: .5; }
.card > *:not(.deco-layer) { position: relative; z-index: 1; }

.top { display: flex; justify-content: space-between; align-items: center; flex: 0 0 auto; }
.tag { background: #1F4BFF; color: #fff; font-size: 27px; font-weight: 800; letter-spacing: 2px;
  padding: 10px 26px; border-radius: 999px; border: 3px solid #161616; box-shadow: 4px 4px 0 #161616; }
.pageno { background: #161616; color: #fff; font-size: 25px; font-weight: 800; letter-spacing: 2px;
  padding: 9px 22px; border-radius: 999px; font-variant-numeric: tabular-nums; }
.title { margin-top: 40px; font-size: 86px; line-height: 1.16; font-weight: 900;
  letter-spacing: -1.5px; -webkit-text-stroke: 1.2px #161616; color: #161616; }
.title.sm { font-size: 70px; letter-spacing: -1px; }
.title .badge { display: inline-block; vertical-align: 16px; margin-left: 18px; font-size: 32px;
  -webkit-text-stroke: 0; background: #161616; color: #FFE45C; border-radius: 14px;
  padding: 4px 18px; letter-spacing: 2px; font-weight: 800; }
.blue { color: #1F4BFF; }
.hl { background: linear-gradient(180deg, transparent 50%, #FFE45C 50%, #FFE45C 92%, transparent 92%);
  padding: 0 4px; font-weight: 900; }
.body { flex: 1; display: flex; flex-direction: column; min-height: 0; }
.foot { flex: 0 0 auto; display: flex; justify-content: space-between; align-items: center;
  padding-top: 20px; font-size: 23px; font-weight: 600; color: #8a8171; letter-spacing: 1px; }
.box { background: #fff; border: 3px solid #161616; border-radius: 28px; box-shadow: 7px 7px 0 #161616; }

/* 封面 */
.cover-kicker { align-self: flex-start; background: #fff; border: 3px solid #161616; border-radius: 999px;
  box-shadow: 4px 4px 0 #161616; padding: 10px 24px; font-size: 28px; font-weight: 800; letter-spacing: 1px; }
.cover-title { margin-top: 38px; font-size: 152px; line-height: 1.09; font-weight: 900;
  letter-spacing: -4px; -webkit-text-stroke: 2px #161616; color: #161616; }
.cover-title .q { color: #1F4BFF; -webkit-text-stroke: 0; }
.cover-sub { margin-top: 38px; max-width: 690px; font-size: 43px; line-height: 1.55;
  font-weight: 600; color: #3d382e; }
.cover-sub b { color: #161616; font-weight: 900;
  background: linear-gradient(180deg, transparent 56%, #FFE45C 56%); padding: 0 4px; }
.sticker-iot { position: absolute; right: 14px; top: 496px; width: 168px; height: 168px; border-radius: 50%;
  background: #1F4BFF; color: #fff; border: 4px solid #161616; box-shadow: 7px 7px 0 #161616;
  display: flex; flex-direction: column; align-items: center; justify-content: center;
  transform: rotate(10deg); font-weight: 900; }
.sticker-iot b { font-size: 50px; letter-spacing: 1px; line-height: 1; }
.sticker-iot span { font-size: 21px; letter-spacing: 3px; margin-top: 8px; color: #FFE45C; }
.cover-index { margin-top: 44px; display: grid; grid-template-columns: repeat(4, 1fr); gap: 16px; }
.idx { background: #fff; border: 3px solid #161616; border-radius: 22px; box-shadow: 5px 5px 0 #161616;
  padding: 15px 8px 13px; display: flex; flex-direction: column; align-items: center; gap: 3px; }
.idx b { font-size: 28px; font-weight: 900; color: #1F4BFF; }
.idx span { font-size: 27px; font-weight: 800; }
.save-tip { align-self: flex-end; margin-top: 22px; background: #FFE45C; border: 3px solid #161616;
  border-radius: 18px; box-shadow: 5px 5px 0 #161616; padding: 10px 22px; font-size: 29px;
  font-weight: 900; letter-spacing: 1px; transform: rotate(-3deg); display: flex; align-items: center; gap: 10px; }
.cta { margin-top: auto; background: #161616; color: #fff; border-radius: 24px; padding: 25px 34px;
  display: flex; justify-content: space-between; align-items: center; font-size: 36px; font-weight: 800; letter-spacing: 1px; }
.cta .arrow { color: #FFE45C; font-size: 42px; font-weight: 900; }

/* 定义页 */
.def { margin-top: 34px; padding: 30px 36px 34px; }
.def-tag { display: inline-block; background: #FFE45C; border: 2.5px solid #161616; border-radius: 999px;
  padding: 4px 18px; font-size: 25px; font-weight: 800; letter-spacing: 2px; }
.def p { margin-top: 18px; font-size: 50px; line-height: 1.5; font-weight: 800; letter-spacing: -.5px; }
.noun { background: #1F4BFF; color: #fff; border-radius: 14px; padding: 2px 14px; white-space: nowrap; }
.points { margin-top: 34px; display: flex; flex-direction: column; gap: 22px; }
.point { display: flex; align-items: flex-start; gap: 20px; }
.p-num { flex: 0 0 52px; width: 52px; height: 52px; border-radius: 16px; background: #161616; color: #FFE45C;
  font-size: 26px; font-weight: 900; display: flex; align-items: center; justify-content: center; }
.point p { font-size: 35px; line-height: 1.55; font-weight: 600; color: #2a2620; padding-top: 3px; }
.point b { font-weight: 900; color: #161616; }
.punch { margin-top: auto; background: #161616; color: #fff; border-radius: 26px; padding: 28px 34px;
  text-align: center; font-size: 40px; line-height: 1.45; font-weight: 800; letter-spacing: 1px; }
.punch .y { color: #FFE45C; font-size: 48px; font-weight: 900; letter-spacing: 2px; }

/* 起源页 */
.origin { margin-top: 32px; display: flex; align-items: center; gap: 26px; padding: 26px 30px; }
.origin-year { font-size: 100px; font-weight: 900; color: #FF5A36; line-height: 1;
  letter-spacing: -2px; -webkit-text-stroke: 1px #161616; font-variant-numeric: tabular-nums; }
.origin-side { display: flex; flex-direction: column; gap: 6px; padding-left: 26px; border-left: 3px solid #161616; }
.origin-side b { font-size: 44px; font-weight: 900; letter-spacing: -.5px; }
.origin-side span { font-size: 27px; font-weight: 600; color: #6f685b; }
.cup { margin-left: auto; flex: 0 0 104px; width: 104px; height: 104px; border-radius: 50%; background: #FFE45C;
  border: 3px solid #161616; box-shadow: 4px 4px 0 #161616; display: flex; align-items: center;
  justify-content: center; font-size: 56px; transform: rotate(-8deg); }
.cup svg { display: block; }
.steps { margin-top: 28px; flex: 1; display: grid; grid-template-columns: 1fr 1fr;
  grid-auto-rows: auto; align-content: center; gap: 24px; }
.step { padding: 36px 28px; display: flex; flex-direction: row; align-items: center; gap: 16px; }
.step .sn { width: 48px; height: 48px; border-radius: 50%; background: #1F4BFF; color: #fff;
  border: 2.5px solid #161616; box-shadow: 3px 3px 0 #161616; display: flex; align-items: center;
  justify-content: center; font-size: 26px; font-weight: 900; }
.step p { font-size: 35px; line-height: 1.52; font-weight: 700; color: #2a2620; }
.step p b { background: #FFE45C; padding: 0 4px; font-weight: 900; }

/* 发展时间线 */
.timeline { margin-top: 40px; display: flex; flex-direction: column; gap: 26px; }
.tl { display: grid; grid-template-columns: 178px 1fr; gap: 22px; align-items: stretch; }
.tl-year { display: flex; align-items: center; font-size: 64px; font-weight: 900; color: #1F4BFF;
  letter-spacing: -2px; -webkit-text-stroke: 1px #161616; font-variant-numeric: tabular-nums; }
.tl-year.sm { font-size: 46px; letter-spacing: 0; }
.tl-card { padding: 34px 30px; display: flex; align-items: center; font-size: 41px; line-height: 1.42; font-weight: 700; }
.tl-card b { font-weight: 900; }
.tl-card .mid { margin: 0 8px; color: #b3aa97; font-weight: 900; }
.next { margin-top: auto; margin-bottom: 6px; display: flex; justify-content: space-between; align-items: center;
  background: #DCE4FF; border: 2.5px dashed #161616; border-radius: 22px; padding: 20px 28px;
  font-size: 30px; font-weight: 800; color: #161616; }
.next .arrow { color: #1F4BFF; font-size: 34px; font-weight: 900; }

/* 标准演进页 */
.dates { margin-top: 30px; display: grid; grid-template-columns: 1fr 1fr; gap: 22px; }
.date-box { padding: 22px 26px; display: flex; flex-direction: column; gap: 4px; }
.date-box b { font-size: 44px; font-weight: 900; color: #1F4BFF; letter-spacing: -1px; font-variant-numeric: tabular-nums; }
.date-box span { font-size: 29px; font-weight: 700; color: #3d382e; }
.chain { margin-top: 30px; display: flex; flex-direction: column; }
.ev { display: grid; grid-template-columns: 118px 1fr; gap: 18px; padding: 26px 0;
  border-bottom: 2.5px dashed rgba(22, 22, 22, .22); }
.ev:last-child { border-bottom: none; }
.ev-year { font-size: 48px; font-weight: 900; color: #1F4BFF; letter-spacing: -1px;
  font-variant-numeric: tabular-nums; padding-top: 1px; }
.ev-main b { font-size: 40px; font-weight: 900; }
.ev-main .sub { margin-top: 5px; font-size: 29px; font-weight: 600; color: #6f685b; line-height: 1.5; }
.chips { margin-top: 12px; display: flex; flex-wrap: wrap; gap: 10px; }
.chips span { font-size: 26px; font-weight: 800; background: #FFE45C; border: 2.5px solid #161616;
  border-radius: 999px; padding: 5px 16px; }

/* 5G 结论页 */
.big-date { margin-top: 42px; font-size: 128px; line-height: 1.05; font-weight: 900; color: #1F4BFF;
  letter-spacing: -2px; -webkit-text-stroke: 1.5px #161616; font-variant-numeric: tabular-nums; }
.lead { margin-top: 30px; font-size: 46px; line-height: 1.5; font-weight: 800; color: #161616; letter-spacing: -.5px; }
.lead .mk { background: linear-gradient(180deg, transparent 50%, #FFE45C 50%, #FFE45C 92%, transparent 92%);
  padding: 0 6px; font-weight: 900; }
.rel { margin-top: 34px; padding: 26px 32px 30px; }
.rel-tag { display: inline-block; background: #1F4BFF; color: #fff; border-radius: 999px;
  padding: 5px 18px; font-size: 25px; font-weight: 800; letter-spacing: 2px; }
.rel p { margin-top: 14px; font-size: 36px; line-height: 1.5; font-weight: 700; }
.rel b { font-weight: 900; background: #FFE45C; padding: 0 4px; }
.body.center { justify-content: center; }
.punch2 { margin-top: 38px; background: #161616; color: #fff; border-radius: 26px; padding: 30px 34px;
  text-align: center; font-size: 39px; line-height: 1.5; font-weight: 800; }
.punch2 .y { color: #FFE45C; font-weight: 900; }
"##;

const FOOT: &str = r##"<div class="foot"><span>寻月隐君</span><span>物联网 · IoT</span></div>"##;

const MANIFEST_HEADINGS: [&str; 7] = [
    "封面",
    "什么是物联网",
    "特洛伊咖啡壶事件",
    "物联网的发展（上）",
    "物联网的发展（下）",
    "从 NB-M2M 到 NB-IoT",
    "汇聚于 5G 标准体系",
];

fn cards() -> Vec<String> {
    vec![
        // 01 · 封面
        r##"
<div class="top"><span class="tag">物联网 · IoT</span><span class="pageno">科普图解 · 7 张</span></div>
<div class="body" style="padding-top:44px">
  <div class="cover-kicker">零基础也能看懂 · 7 张图讲清</div>
  <h1 class="cover-title">物联网，<br>到底是<span class="q">什么</span>？</h1>
  <p class="cover-sub">从 <b>1991</b> 年的一杯咖啡，<br>到 <b>2020</b> 年的 <b>5G</b> 标准</p>
  <div class="sticker-iot"><b>IoT</b><span>1991→2020</span></div>
  <div class="cover-index">
    <div class="idx"><b>01</b><span>定义</span></div>
    <div class="idx"><b>02</b><span>起源</span></div>
    <div class="idx"><b>03</b><span>发展</span></div>
    <div class="idx"><b>04</b><span>NB-IoT</span></div>
  </div>
  <div class="save-tip"><svg width="30" height="30" viewBox="0 0 24 24" fill="#161616"><path d="M12 2.6l2.9 6.1 6.7.9-4.9 4.7 1.2 6.7L12 17.8 6.1 21l1.2-6.7L2.4 9.6l6.7-.9L12 2.6z"/></svg>建议先收藏，慢慢看</div>
  <div class="cta"><span>右滑，7 张图一次看懂</span><span class="arrow">→</span></div>
</div>
"##
        .to_string()
            + FOOT,
        // 02 · 什么是物联网
        r##"
<div class="top"><span class="tag">01 · 定义</span><span class="pageno">02 / 07</span></div>
<h2 class="title">什么是<span class="blue">物联网</span>？</h2>
<div class="body">
  <div class="def box">
    <span class="def-tag">一句话定义</span>
    <p>物联网就是 <span class="noun">物与物</span>、<span class="noun">物与人</span> 相连的互联网。</p>
  </div>
  <div class="points">
    <div class="point"><span class="p-num">01</span><p>全称 <b>Internet of Things</b>，简称 <b>IoT</b></p></div>
    <div class="point"><span class="p-num">02</span><p>新一代信息技术的重要组成部分，也是「信息化」时代的重要发展阶段</p></div>
    <div class="point"><span class="p-num">03</span><p>通过智能感知、识别技术与普适计算等通信感知技术，广泛应用于网络的融合中</p></div>
  </div>
  <div class="punch">继计算机、互联网之后<br><span class="y">世界信息发展的第三次浪潮</span></div>
</div>
"##
        .to_string()
            + FOOT,
        // 03 · 特洛伊咖啡壶
        r##"
<div class="top"><span class="tag">02 · 起源</span><span class="pageno">03 / 07</span></div>
<h2 class="title">物联网是怎么来的？</h2>
<div class="body">
  <div class="origin box">
    <div class="origin-year">1991</div>
    <div class="origin-side">
      <b>特洛伊咖啡壶事件</b>
      <span>剑桥大学特洛伊计算机实验室</span>
    </div>
    <div class="cup"><svg width="54" height="54" viewBox="0 0 52 52" fill="none" xmlns="http://www.w3.org/2000/svg"><path d="M9 20h26v12a10 10 0 0 1-10 10h-6A10 10 0 0 1 9 32V20Z" stroke="#161616" stroke-width="3.4" stroke-linejoin="round"/><path d="M35 23h5a5 5 0 0 1 0 10h-5" stroke="#161616" stroke-width="3.4" stroke-linecap="round"/><path d="M17 14c0-3 2-3 2-6M25 14c0-3 2-3 2-6" stroke="#161616" stroke-width="3.2" stroke-linecap="round"/><path d="M6 45h32" stroke="#161616" stroke-width="3.4" stroke-linecap="round"/></svg></div>
  </div>
  <div class="steps">
    <div class="step box"><span class="sn">1</span><p>科学家们常常要下楼看咖啡煮好没，又怕影响工作</p></div>
    <div class="step box"><span class="sn">2</span><p>为解决麻烦，编写一套程序，咖啡壶旁装了便携式摄像头</p></div>
    <div class="step box"><span class="sn">3</span><p>终端计算机图像捕捉，以 <b>3 帧/秒</b> 传到实验室计算机</p></div>
    <div class="step box"><span class="sn">4</span><p>随时查看咖啡煮好没 —— <b>物联网最早的雏形</b></p></div>
  </div>
</div>
"##
        .to_string()
            + FOOT,
        // 04 · 发展时间线（上）
        r##"
<div class="top"><span class="tag">03 · 发展</span><span class="pageno">04 / 07</span></div>
<h2 class="title">物联网的发展<span class="badge">上</span></h2>
<div class="body">
  <div class="timeline">
    <div class="tl"><div class="tl-year sm">起源</div><div class="tl-card box"><span><b>特洛伊咖啡壶</b><span class="mid">·</span>可乐贩售机</span></div></div>
    <div class="tl"><div class="tl-year">1995</div><div class="tl-card box"><span>比尔·盖茨《未来之路》</span></div></div>
    <div class="tl"><div class="tl-year">1999</div><div class="tl-card box"><span><b>MIT</b> 提出物联网概念</span></div></div>
    <div class="tl"><div class="tl-year">2008</div><div class="tl-card box"><span><b>IBM</b>「智慧地球」概念</span></div></div>
    <div class="tl"><div class="tl-year">2009</div><div class="tl-card box"><span>温家宝总理在无锡「感知中国」讲话</span></div></div>
  </div>
  <div class="next"><span>下一张：2013 → 十四五</span><span class="arrow">→</span></div>
</div>
"##
        .to_string()
            + FOOT,
        // 05 · 发展时间线（下）
        r##"
<div class="top"><span class="tag">04 · 发展</span><span class="pageno">05 / 07</span></div>
<h2 class="title">物联网的发展<span class="badge">下</span></h2>
<div class="body">
  <div class="timeline">
    <div class="tl"><div class="tl-year">2013</div><div class="tl-card box"><span>德国政府在汉诺威工业博览会提出<b>「工业 4.0」</b></span></div></div>
    <div class="tl"><div class="tl-year">2015</div><div class="tl-card box"><span>政府工作报告<b>「中国制造 2025」</b></span></div></div>
    <div class="tl"><div class="tl-year">2021</div><div class="tl-card box"><span>八部委发文《物联网新型基础设施建设三年行动计划（2021-2023 年）》</span></div></div>
    <div class="tl"><div class="tl-year sm">十四五</div><div class="tl-card box"><span>国家「十四五」规划和 2035 年远景目标纲要<div style="font-size:30px;color:#6f685b;margin-top:6px">建设数字中国</div></span></div></div>
  </div>
  <div class="next"><span>下一张：NB-M2M 如何演变为 NB-IoT</span><span class="arrow">→</span></div>
</div>
"##
        .to_string()
            + FOOT,
        // 06 · NB-IoT 来路
        r##"
<div class="top"><span class="tag">05 · 标准演进</span><span class="pageno">06 / 07</span></div>
<h2 class="title sm">从 NB-M2M 到 NB-IoT</h2>
<div class="body">
  <div class="dates">
    <div class="date-box box"><b>2015.09</b><span>NB-IoT 标准正式立项</span></div>
    <div class="date-box box"><b>2016.06</b><span>核心标准冻结</span></div>
  </div>
  <div class="chain">
    <div class="ev"><div class="ev-year">2014</div><div class="ev-main"><b>NB-M2M</b><div class="sub">窄带物联网技术 · 面向 LPWA 场景</div></div></div>
    <div class="ev"><div class="ev-year">2015</div><div class="ev-main"><b>NB-CIoT</b><div class="sub">融合 NB-OFDM 和 NB-LTE</div></div></div>
    <div class="ev"><div class="ev-year">2016</div><div class="ev-main"><b>Rel-13 标准冻结 · NB-IoT</b>
      <div class="chips"><span>深度覆盖能力</span><span>10 年电池寿命</span><span>超大容量</span></div></div></div>
    <div class="ev"><div class="ev-year">2017</div><div class="ev-main"><b>Rel-14 特性增强</b>
      <div class="chips"><span>支持站点定位</span><span>支持更高速率</span><span>支持多播业务</span></div></div></div>
  </div>
  <div class="next"><span>下一张：2020 年，正式纳入 5G</span><span class="arrow">→</span></div>
</div>
"##
        .to_string()
            + FOOT,
        // 07 · 纳入 5G 标准体系 + 结论
        r##"
<div class="top"><span class="tag">06 · 5G</span><span class="pageno">07 / 07</span></div>
<h2 class="title">汇聚于 5G 标准体系</h2>
<div class="body center">
  <div class="big-date">2020 年 7 月</div>
  <p class="lead">NB-IoT 正式纳入 5G 标准，成为 <span class="mk">mMTC</span> 场景核心技术。</p>
  <div class="rel box">
    <span class="rel-tag">REL-16 · 持续演进</span>
    <p>NB-IoT 技术已被纳入 <b>5G mMTC</b> 应用场景当中</p>
  </div>
  <div class="punch2">经历两次融合，NB-M2M 演变为 NB-IoT，<br>最终汇聚于 <span class="y">5G 标准体系</span>。</div>
</div>
"##
        .to_string()
            + FOOT,
    ]
}

/// 注入到每张 HTML 末尾：load 后把 DOM 实测写进 `<title>`，
/// `--dump-dom` 读回 `<title>` 即可校验，不靠肉眼。
const MEASURE_JS: &str = r##"<script>
window.addEventListener('load', function () {
  var card = document.querySelector('.card');
  var maxBottom = 0, maxRight = 0, over = '';
  document.querySelectorAll('.card *').forEach(function (el) {
    if (el.closest('.deco-layer')) return;
    var r = el.getBoundingClientRect();
    if (r.width === 0 && r.height === 0) return;
    if (r.bottom > maxBottom) maxBottom = r.bottom;
    if (r.right > maxRight) {
      maxRight = r.right;
      over = el.className || el.tagName;
    }
  });
  document.title = 'scroll=' + card.scrollHeight + ' client=' + card.clientHeight +
    ' maxBottom=' + Math.round(maxBottom) + ' maxRight=' + Math.round(maxRight) +
    ' over=' + over;
});
</script>"##;

fn page(body: &str) -> String {
    format!(
        "<!DOCTYPE html><html lang=\"zh-CN\"><head><meta charset=\"utf-8\"><style>{CSS}</style></head><body><div class=\"card\"><div class=\"deco-layer\"><div class=\"deco deco-a\"></div><div class=\"deco deco-b\"></div></div>{body}</div>{MEASURE_JS}</body></html>"
    )
}

fn chrome_base() -> Command {
    let mut cmd = Command::new(CHROME);
    cmd.args([
        "--headless=new",
        "--disable-gpu",
        "--disable-software-rasterizer",
        "--disable-dev-shm-usage",
        "--no-sandbox",
        "--no-first-run",
        "--hide-scrollbars",
        "--force-device-scale-factor=1",
    ]);
    cmd
}

/// 用 `--dump-dom` 读回 `<title>` 里的 DOM 实测，格式 `k=v k=v ...`。
fn measure(html_path: &Path) -> Result<Vec<(String, String)>, String> {
    let output = chrome_base()
        .args([
            "--user-data-dir=/tmp/mp-chrome-iot-measure",
            "--virtual-time-budget=1500",
            "--dump-dom",
        ])
        .arg(format!("file://{}", html_path.display()))
        .output()
        .map_err(|e| format!("启动 Chrome 量测失败: {e}"))?;
    let dom = String::from_utf8_lossy(&output.stdout);
    let start = dom.find("<title>").ok_or("dump-dom 输出里没有 <title>")? + 7;
    let end = dom[start..]
        .find("</title>")
        .ok_or("dump-dom 输出里 <title> 未闭合")?
        + start;
    let pairs: Vec<(String, String)> = dom[start..end]
        .split_whitespace()
        .filter_map(|kv| kv.split_once('='))
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    if pairs.is_empty() {
        return Err(format!("量测结果为空: {:?}", &dom[start..end]));
    }
    Ok(pairs)
}

fn num(pairs: &[(String, String)], key: &str) -> Result<i32, String> {
    pairs
        .iter()
        .find(|(k, _)| k == key)
        .ok_or_else(|| format!("量测结果缺少 {key}"))
        .and_then(|(_, v)| {
            v.parse::<i32>()
                .map_err(|e| format!("{key}={v} 非整数: {e}"))
        })
}

fn render_png(html_path: &Path, png_path: &Path) -> Result<(), String> {
    let tmp_png = PathBuf::from(format!(
        "/tmp/mp-iot-cards/card-{}.png",
        png_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("out")
    ));
    if let Some(parent) = tmp_png.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建临时目录失败: {e}"))?;
    }
    let _ = fs::remove_file(&tmp_png);
    let status = chrome_base()
        .args([
            "--user-data-dir=/tmp/mp-chrome-iot-cards",
            &format!("--window-size={CARD_W},{CARD_H}"),
        ])
        .arg(format!("--screenshot={}", tmp_png.display()))
        .arg(format!("file://{}", html_path.display()))
        .output()
        .map_err(|e| format!("启动 Chrome 截图失败: {e}"))?;
    if !tmp_png.is_file() {
        let stderr = String::from_utf8_lossy(&status.stderr);
        let tail: String = stderr
            .chars()
            .rev()
            .take(600)
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        return Err(format!("Chrome 未产出 {}：{tail}", tmp_png.display()));
    }
    fs::rename(&tmp_png, png_path).map_err(|e| {
        format!(
            "移动 {} -> {} 失败: {e}",
            tmp_png.display(),
            png_path.display()
        )
    })
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = Path::new("wechat-cards");
    fs::create_dir_all(out)?;
    fs::create_dir_all("/tmp/mp-iot-cards/html")?;
    let all = cards();
    assert_eq!(all.len(), 7, "总页数与页脚编号保持一致");
    for (i, body) in all.iter().enumerate() {
        let idx = i + 1;
        let html = page(body);
        let html_path = PathBuf::from(format!("/tmp/mp-iot-cards/html/card-{idx}.html"));
        fs::write(&html_path, html)?;
        let m = measure(&html_path).map_err(|e| format!("card {idx}: {e}"))?;
        let scroll = num(&m, "scroll")?;
        let client = num(&m, "client")?;
        let max_bottom = num(&m, "maxBottom")?;
        let max_right = num(&m, "maxRight")?;
        let over = m
            .iter()
            .find(|(k, _)| k == "over")
            .map(|(_, v)| v.as_str())
            .unwrap_or("");
        let ok = scroll == CARD_H as i32
            && client == CARD_H as i32
            && max_bottom <= MAX_BOTTOM
            && max_right <= MAX_RIGHT;
        let status = if ok { "OK" } else { "OVERFLOW" };
        println!(
            "card {idx}: {status} scroll={scroll} client={client} maxBottom={max_bottom} maxRight={max_right} over={over}"
        );
        if !ok {
            return Err(format!(
                "card {idx} 布局越界：要求 scroll=client={CARD_H}, maxBottom<={MAX_BOTTOM}, maxRight<={MAX_RIGHT}；溢出元素 {over}"
            )
            .into());
        }
        let png = out.join(format!("wechat-card-{idx}.png"));
        render_png(&html_path, &png).map_err(|e| format!("card {idx}: {e}"))?;
        println!("card {idx} -> {}", png.display());
    }
    // 下游 `xhs-package --cards` 读 manifest.json：编号即发布顺序，
    // 标题/作者/画布一并写进去，不靠下游按文件名猜。
    let entries: Vec<String> = (1..=all.len())
        .map(|i| {
            format!(
                "    {{\"index\":{i},\"html\":\"card-{i}.html\",\"png\":\"wechat-card-{i}.png\",\"heading\":\"{0}\"}}",
                MANIFEST_HEADINGS[i - 1]
            )
        })
        .collect();
    let manifest = format!(
        "{{\n  \"article\": \"21-物联网\",\n  \"title\": \"物联网，到底是什么？\",\n  \"canvas\": [{CARD_W}, {CARD_H}],\n  \"author\": \"寻月隐君\",\n  \"accent\": \"#1F4BFF\",\n  \"cards\": [\n{}\n  ]\n}}\n",
        entries.join(",\n")
    );
    fs::write(out.join("manifest.json"), manifest)?;
    println!("manifest -> {}", out.join("manifest.json").display());
    println!("done: {} cards ({}×{})", all.len(), CARD_W, CARD_H);
    Ok(())
}
