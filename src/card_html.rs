//! 竖版知识卡片的 HTML 模板：`cards --png` 的排版层。
//!
//! 纯字符串变换——不碰文件系统、不起浏览器、不联网，所以可以完整单测。截图由
//! `cover::capture_html_png_measured` 负责，调用方拿到的是「这段 HTML 该以多大画布截」。
//!
//! 四条判据来自 2026-12-14 手写八张卡片、返工三轮的教训，全部写成断言：
//! 1. **绝不输出 `<br>`**：当年 `lingkechaci<br />.com`、`down.mptext<br />.top`
//!    是我自己硬写的断点，不是浏览器折行，看上去像域名打错了；
//! 2. **字号由内容长度决定**，不由当天的心情决定（那三轮就是把 31px 手动改成 29px）；
//! 3. **放不下要明说**：`Fit::overflows` 只把这一节还差多少 px 报给调用方当提醒，
//!    硬拦交给同一次截图里浏览器的实测值——截图被裁掉的文字在 900px 缩略图里根本
//!    看不出来，只会在发布之后被发现。
//! 4. **行数按断行单元算，不按「字符数 × 系数」估**：见 `wrapped_lines`。判据 3 在
//!    2026-12-14 之前是假的——`capacity()` 把中文按 0.62em 折算，239 字的一节被判
//!    「放得下」，截图出来却丢了最后两段，工具一路绿灯。

use crate::html::escape;

/// 小红书 3:4 竖版画布。
pub const CARD_WIDTH: u32 = 1080;
pub const CARD_HEIGHT: u32 = 1440;

/// 文本区宽（px）：1080 画布减去左右各 120 的 `.card` padding。
const TEXT_WIDTH: f64 = 840.0;
const LINE_HEIGHT: f64 = 1.6;

/// 正文字号候选，从大到小。选「放得下的最大号」。
const BODY_FONTS: [f64; 4] = [44.0, 40.0, 36.0, 32.0];
/// 标题字号候选（行数由 `wrapped_lines` 决定，与正文同一套折行规则）。
const TITLE_FONTS: [f64; 4] = [92.0, 80.0, 68.0, 58.0];

/* 下面每一项都是 2026-12-14 用 Chrome 实测出来的常量：往 HTML 里注入一段脚本、
 * 用 `--dump-dom` 把 `getBoundingClientRect` 读回来（探针见 `writing/operations/`
 * 2026-12-14 那篇）。旧的 `TEXT_HEIGHT = 980` 是拍出来的——它既没扣标题占的行数，
 * 也没扣块间距，还把 footer 的落点算进了正文区。 */
const PAD_TOP: f64 = 130.0;
const PAD_BOTTOM: f64 = 120.0;
/// `.kicker`：28px 行盒 40 + `margin-bottom: 46px`。
const KICKER_BLOCK: f64 = 40.0 + 46.0;
/// `.rule`：5px 粗 + 上下 margin 42 / 46。
const RULE_BLOCK: f64 = 5.0 + 42.0 + 46.0;
/// `footer`：行盒 53 + `margin-top: 54px`。
const FOOTER_BLOCK: f64 = 53.0 + 54.0;
/// `h1 { line-height: 1.22 }`。
const HEAD_LINE_HEIGHT: f64 = 1.22;
/// `main { gap: 34px }` / `ul { gap: 26px }`：块间距同样吃正文预算。
const BLOCK_GAP: f64 = 34.0;
const ITEM_GAP: f64 = 26.0;
/// `li { padding-left: 44px }` 之后列表项的真实可用宽度。
const LIST_WIDTH: f64 = TEXT_WIDTH - 44.0;
/// 封面副信息：`.sub { font-size: 38px; line-height: 1.5; margin-top: 40px }`。
const SUB_FONT: f64 = 38.0;
const SUB_LINE_HEIGHT: f64 = 1.5;
const SUB_MARGIN_TOP: f64 = 40.0;
/// 浮点比较容差：字号候选都是整数 em 的除数，真正的平局按「放得下」处理。
const WRAP_EPS: f64 = 1e-9;

/// `word-break: keep-all` 下允许在其**之后**断行的标点。断行机会只有空白和这里
/// 列出的字符——中文短语不像英文那样逐词折行，两个标点之间是一整块。
///
/// 这份清单是对着 10 张真卡 22 个段落的 Chrome 实测行数收敛出来的，不是完整的
/// UAX#14 实现：`「` 这类开引号在这里按「之后可断」处理（真实规则相反）。本项目
/// 的文章没有「开引号后一长串不带标点直到撑爆一行」的形状，所以照实测写死，
/// 并在测试里用真句子锚住，不假称通用。
const BREAK_AFTER_PUNCT: &str = "、。，．：；！？）］｝》〉”’·—…・「」『』【】";

/// 一个字符相对 1em 的推进宽度。实测 PingFang SC 44px 下 20 个汉字占 880px，
/// 即 **1.0em**；ASCII（字母、数字、半角符号）约 0.55em。
///
/// 旧模型不分字符类型，一律按 `font * 0.62` 折算，对纯中文乐观了近 2 倍：
/// 44px 下它说一行放 30 字，实测 19 字，而真实散文只排到 13 字（差额正是
/// keep-all 造成的行尾空白，见 `wrapped_lines`）。
fn char_em(ch: char) -> f64 {
    if BREAK_AFTER_PUNCT.contains(ch) {
        1.0
    } else if (ch as u32) < 0x2E80 {
        0.55
    } else {
        1.0
    }
}

/// 把文本切成「不可断行单元」：空白是分隔符，标点归属于它前面的单元并在此处开放断行。
fn break_units(text: &str) -> Vec<&str> {
    let mut units: Vec<&str> = Vec::new();
    let mut start = 0usize;
    for (i, ch) in text.char_indices() {
        let end = i + ch.len_utf8();
        if ch.is_whitespace() {
            if start != i {
                units.push(&text[start..i]);
            }
            start = end;
            continue;
        }
        if BREAK_AFTER_PUNCT.contains(ch) {
            units.push(&text[start..end]);
            start = end;
        }
    }
    if start < text.len() {
        units.push(&text[start..]);
    }
    units
}

/// 一段文本在给定宽度与字号下占几行，复刻 Chrome 的 `keep-all` + `break-word`：
/// 单元放不进当前行就换行；单元自己超过一行（长中文短语、长 URL）时按容器宽硬切。
///
/// 这个函数是整个排版模型的支点，所以它不是「估算」——`tests` 里用真卡句子对着
/// Chrome 实测行数逐条钉死。
fn wrapped_lines(text: &str, width_px: f64, font_px: f64) -> usize {
    let cap = width_px / font_px;
    if cap <= WRAP_EPS {
        return 1;
    }
    let mut lines = 1usize;
    let mut cur = 0.0f64;
    for unit in break_units(text) {
        let mut w: f64 = unit.chars().map(char_em).sum();
        if cur > 0.0 && cur + w > cap + WRAP_EPS {
            lines += 1;
            cur = 0.0;
        }
        while w > cap + WRAP_EPS {
            w -= cap;
            lines += 1;
            cur = 0.0;
        }
        cur += w;
    }
    lines
}

/// 标题之外真正留给正文的高度。用两张已知卡反算校验：1 行 92px 标题的卡实测
/// `main` 高 792，2 行 92px 标题的封面实测 680，本式给出 792 / 680。
fn available_height(head_lines: usize, head_px: f64) -> f64 {
    let reserved = PAD_TOP + PAD_BOTTOM + KICKER_BLOCK + RULE_BLOCK + FOOTER_BLOCK;
    (CARD_HEIGHT as f64 - reserved - head_lines as f64 * head_px * HEAD_LINE_HEIGHT).max(0.0)
}

/// 一张卡片渲染出来的画布尺寸，供截图与 `--json` 回执共用。
pub const fn canvas() -> (u32, u32) {
    (CARD_WIDTH, CARD_HEIGHT)
}

/// `escape` 会产出的全部实体，反过来就是排版时要还原的那几个。
/// 只认这 5 个：卡片渲染链路里没有别的实体来源。
const ENTITIES: [(&str, char); 5] = [
    ("amp;", '&'),
    ("lt;", '<'),
    ("gt;", '>'),
    ("quot;", '"'),
    ("#39;", '\''),
];

/// 浏览器真正拿去排版的那串字符：`render_inline` 之后摘掉我们自己加的标签、
/// 还原转义实体。折行宽度必须按它算——按原始 Markdown 算会把 `**` 当字排
/// （一对粗体标记是 2.2em 的幽灵宽度），按转义后的串算会把 `&#39;` 数成 5 个字符。
/// 两种偏差都让模型比真实排版更悲观，而在 44px 那一档上，悲观到越过边界就会
/// 白白降一号字（2026-12-14 Chrome 实测）。量的是宽度，不是最终 HTML，所以标签
/// 一律剔掉。
fn rendered_text(md: &str) -> String {
    let html = render_inline(md);
    let mut out = String::with_capacity(html.len());
    let mut rest = html.as_str();
    while let Some(ch) = rest.chars().next() {
        let tail = &rest[ch.len_utf8()..];
        match ch {
            '<' => match tail.find('>') {
                Some(end) => rest = &tail[end + 1..],
                None => {
                    out.push(ch);
                    rest = tail;
                }
            },
            '&' => match ENTITIES.iter().find(|(name, _)| tail.starts_with(name)) {
                Some((name, value)) => {
                    out.push(*value);
                    rest = &tail[name.len()..];
                }
                None => {
                    out.push(ch);
                    rest = tail;
                }
            },
            _ => {
                out.push(ch);
                rest = tail;
            }
        }
    }
    out
}

/// 段落 / 列表两类块。卡片不需要更丰富的结构：表格式内容留给封面图与正文。
#[derive(Debug, Clone, PartialEq, Eq)]
enum Block {
    Para(String),
    Items(Vec<String>),
}

/// 把一段 Markdown 切成块：连续的行以 `-`、`*` 或 `1.` 开头时归成一个列表。
///
/// 只认本项目文章里真实出现的形状，不是通用 Markdown 解析器；标题行（`##`）
/// 在卡片里已由章节标题承载，掉进正文的 `###` 会被降级成粗体行。分隔线（`---`）
/// 不进卡片：它本来只是公众号排版的视觉停顿，落到卡上会占一行正文加一个 34px
/// 块间距，而卡片自己已经有 `.rule` 做这件事（2026-12-14 实测每张卡尾都多出一行
/// 「---」）。
fn parse_blocks(md: &str) -> Vec<Block> {
    let mut blocks: Vec<Block> = Vec::new();
    for raw in md.lines() {
        let line = raw.trim();
        if line.is_empty() || is_thematic_break(line) {
            continue;
        }
        let line = strip_quote(line);
        let bullet = strip_bullet(line);
        if let Some(item) = bullet {
            match blocks.last_mut() {
                Some(Block::Items(items)) => items.push(item.to_owned()),
                _ => blocks.push(Block::Items(vec![item.to_owned()])),
            }
            continue;
        }
        blocks.push(Block::Para(line.to_owned()));
    }
    blocks
}

/// 纯分隔线：`---` / `***` / `___`（允许中间带空格）。
fn is_thematic_break(line: &str) -> bool {
    let marks = ['-', '*', '_'];
    let compact: Vec<char> = line.chars().filter(|c| !c.is_whitespace()).collect();
    match compact.first() {
        Some(&first) if marks.contains(&first) && compact.len() >= 3 => {
            compact.iter().all(|c| *c == first)
        }
        _ => false,
    }
}

/// 引文行的 `> ` 只用于语义，卡上没有引用样式，剥掉标记保留句子。
fn strip_quote(line: &str) -> &str {
    let mut out = line;
    while let Some(rest) = out.strip_prefix('>') {
        out = rest.trim_start();
    }
    out
}

/// 认出行首的项目符号 / 编号，返回去掉标记后的内容。
fn strip_bullet(line: &str) -> Option<&str> {
    for marker in ["- ", "* ", "· "] {
        if let Some(rest) = line.strip_prefix(marker) {
            return Some(rest.trim());
        }
    }
    let digits = line.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits > 0 && digits <= 2 {
        let rest = &line[digits..];
        if let Some(tail) = rest.strip_prefix(". ") {
            return Some(tail.trim());
        }
        if let Some(tail) = rest.strip_prefix("、") {
            return Some(tail.trim());
        }
    }
    None
}

/// 行内样式：先转义，再做极少量替换。
///
/// 顺序不能反——先替换后转义会让注入的 HTML 标签逃过 `escape`。
/// 链接只保留锚文本：卡片是给人看图，不是给人复制 URL 的，而且小红书合规链路里
/// `http://` / `www.` 本就是硬拦词，把 URL 渲染进图里等于给自己埋雷。
fn render_inline(md: &str) -> String {
    // 段落里混进来的小标题降级为粗体，卡片不需要第三级标题。
    let demoted = md.trim_start().strip_prefix('#').map(|rest| {
        let rest = rest.trim_start_matches('#').trim_start_matches(' ');
        format!("**{rest}**")
    });
    let mut text = md.trim();
    if let Some(bold) = &demoted {
        text = bold;
    }
    let mut out = escape(text);
    out = replace_pairs(&out, "**", "<strong>", "</strong>");
    out = replace_pairs(&out, "`", "<code>", "</code>");
    out = drop_link_urls(&out);
    out
}

/// 把成对标记（`**x**`、`` `x` ``）换成标签。非嵌套，左到右配对。
fn replace_pairs(text: &str, marker: &str, open: &str, close: &str) -> String {
    // 刻意用 `split` 而不是手推 `idx + marker.len()` 的游标：后者被变异成
    // `idx * marker.len()` 时游标不再前进，变异体永不返回，只能靠超时判——
    // 那一栏从此分不清「真缺口」和「死循环」（见 2026-12-14 变异测试记录）。
    let mut out = String::with_capacity(text.len());
    for (i, piece) in text.split(marker).enumerate() {
        if i > 0 {
            out.push_str(if i % 2 == 1 { open } else { close });
        }
        out.push_str(piece);
    }
    out
}

/// `[锚文本](url)` → 锚文本。URL 直接丢弃，不留悬空括号。
fn drop_link_urls(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        let Some(close) = rest[open..].find(']') else {
            break;
        };
        let label_end = open + close;
        // `[` 之前的文字必须先留下，否则「看 [X](u) 站」会连「看 」一起吃掉。
        out.push_str(&rest[..open]);
        let label = &rest[open + 1..label_end];
        let after = &rest[label_end + 1..];
        if !after.starts_with('(') {
            // 不是链接（数组下标、TODO 标记），方括号原样留着，不误伤普通文本。
            out.push('[');
            out.push_str(label);
            out.push(']');
            rest = after;
            continue;
        }
        out.push_str(label);
        // URL 正常以 `)` 结束；漏写右括号时以空白收尾，后面的正文仍要留在卡上。
        let tail = &after[1..];
        let cut = tail.find(')').or_else(|| tail.find(char::is_whitespace));
        let mut remainder = match cut {
            Some(idx) => &tail[idx..],
            None => &tail[tail.len()..],
        };
        if let Some(stripped) = remainder.strip_prefix(')') {
            remainder = stripped;
        }
        rest = remainder;
    }
    out.push_str(rest);
    out
}

/// 块内容里参与排版的有效字符数（标签、标记不算）。只用于给人看（报错信息里的
/// 「这一节多少字」），排版判定走 `wrapped_lines`，不再从字符数推高度。
pub fn body_chars(md: &str) -> usize {
    parse_blocks(md)
        .iter()
        .map(|block| match block {
            Block::Para(text) => visible_chars(text),
            Block::Items(items) => items.iter().map(|i| visible_chars(i)).sum::<usize>(),
        })
        .sum()
}

fn visible_chars(text: &str) -> usize {
    text.replace("**", "")
        .replace('`', "")
        .chars()
        .filter(|c| !c.is_whitespace())
        .count()
}

/// 把块里的 Markdown 换成浏览器真正排版的文本，只为量宽度。块的结构不变，
/// 所以 `content_height` 里的块间距、列表项间距还是原来那份。
fn laid_out_blocks(blocks: &[Block]) -> Vec<Block> {
    blocks
        .iter()
        .map(|block| match block {
            Block::Para(text) => Block::Para(rendered_text(text)),
            Block::Items(items) => Block::Items(items.iter().map(|i| rendered_text(i)).collect()),
        })
        .collect()
}

/// 一段正文在给定字号下要占多少垂直像素，含 `main` 的块间距与 `ul` 的项间距。
fn content_height(blocks: &[Block], font: f64) -> f64 {
    let mut h = 0.0f64;
    for (i, block) in blocks.iter().enumerate() {
        if i > 0 {
            h += BLOCK_GAP;
        }
        match block {
            Block::Para(text) => {
                h += wrapped_lines(text, TEXT_WIDTH, font) as f64 * font * LINE_HEIGHT;
            }
            Block::Items(items) => {
                for (j, item) in items.iter().enumerate() {
                    if j > 0 {
                        h += ITEM_GAP;
                    }
                    h += wrapped_lines(item, LIST_WIDTH, font) as f64 * font * LINE_HEIGHT;
                }
            }
        }
    }
    h
}

/// 一张卡渲染完后的排版预算。调用方拿到的不是「行不行」一个比特，而是
/// 四个可直接写进报错的数字：选中的字号、标题占几行、需要多高、可用多高。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fit {
    pub body_px: f64,
    pub head_px: f64,
    pub head_lines: usize,
    pub need_px: f64,
    pub avail_px: f64,
}

impl Fit {
    /// 内容需求超过可用高度——必须停下来让人切段，而不是缩到看不清或悄悄裁字。
    pub fn overflows(&self) -> bool {
        self.need_px > self.avail_px + WRAP_EPS
    }
}

/// 挑标题字号：取「不超过两行」的最大档。keep-all 下中文标题在 92px 很容易占三行
/// （实测「二、赞赏比批评值钱一百倍」就是三行），而每一行都在吃正文的预算，
/// 所以行数是选号的条件，不是事后才知道的结果。
fn head_plan(heading: &str) -> (f64, usize) {
    let heading = rendered_text(heading);
    let heading = heading.as_str();
    for &font in &TITLE_FONTS {
        let lines = wrapped_lines(heading, TEXT_WIDTH, font);
        if lines <= 2 {
            return (font, lines);
        }
    }
    let smallest = TITLE_FONTS[TITLE_FONTS.len() - 1];
    (smallest, wrapped_lines(heading, TEXT_WIDTH, smallest))
}

/// 挑正文字号：从上往下第一个装得下的。全装不下就报最小档 + 溢出。
///
/// 循环用同一个谓词试过包括最小档在内的四档，所以走到循环外必然是装不下，
/// 不需要再算一次 `content_height(…, smallest) > avail` 当作溢出位——那是一个
/// 没有输入能让它有区别的重复计算（旧实现里它的 `<`→`<=` 变异体静静存活过）。
fn body_plan(blocks: &[Block], avail: f64) -> (f64, f64) {
    for &font in &BODY_FONTS {
        let need = content_height(blocks, font);
        if need <= avail + WRAP_EPS {
            return (font, need);
        }
    }
    let smallest = BODY_FONTS[BODY_FONTS.len() - 1];
    (smallest, content_height(blocks, smallest))
}

/// 内页卡的排版预算。`inner_html` 渲染时用的就是这份预算，两者不可能对不上。
pub fn plan_inner(heading: &str, body_md: &str) -> Fit {
    let (head_px, head_lines) = head_plan(heading);
    let avail_px = available_height(head_lines, head_px);
    let blocks = laid_out_blocks(&parse_blocks(body_md));
    let (body_px, need_px) = body_plan(&blocks, avail_px);
    Fit {
        body_px,
        head_px,
        head_lines,
        need_px,
        avail_px,
    }
}

/// 封面卡的排版预算：主标题 + 一句副信息。副信息不参与选号（固定 38px），
/// 但它占的高度要从同一份预算里扣，否则长 `:::intro` 会把封面顶到页脚上。
pub fn plan_cover(title: &str, subtitle: &str) -> Fit {
    let (head_px, head_lines) = head_plan(title);
    let avail_px = available_height(head_lines, head_px);
    let sub = rendered_text(subtitle);
    let sub = sub.trim();
    let need_px = if sub.is_empty() {
        0.0
    } else {
        SUB_MARGIN_TOP
            + wrapped_lines(sub, TEXT_WIDTH, SUB_FONT) as f64 * SUB_FONT * SUB_LINE_HEIGHT
    };
    Fit {
        body_px: SUB_FONT,
        head_px,
        head_lines,
        need_px,
        avail_px,
    }
}

/// 共享样式表。`overflow-wrap: break-word` + `word-break: keep-all` 是判据 1 的
/// 机器版本：正常词永不折行，只有「整行装不下的超长 token」才被强行断开。
fn css(accent: &str, body_px: f64, title_px: f64, kicker: bool) -> String {
    format!(
        r#"* {{ margin: 0; padding: 0; box-sizing: border-box; }}
html, body {{ width: {CARD_WIDTH}px; height: {CARD_HEIGHT}px; }}
body {{
  background: #f8fafc;
  font-family: "PingFang SC", "Hiragino Sans GB", "Noto Sans CJK SC", "Source Han Sans SC", sans-serif;
  color: #0f172a;
  -webkit-font-smoothing: antialiased;
}}
.card {{
  position: relative; width: {CARD_WIDTH}px; height: {CARD_HEIGHT}px;
  background:
    linear-gradient(rgba(15,23,42,0.045) 1px, transparent 1px) 0 0 / 100% 60px,
    linear-gradient(90deg, rgba(15,23,42,0.045) 1px, transparent 1px) 0 0 / 60px 100%,
    #f8fafc;
  padding: 130px 120px 120px;
  display: flex; flex-direction: column;
}}
.frame {{
  position: absolute; inset: 56px; border: 2px solid {accent}; opacity: .28;
}}
p, li, h1, h2 {{ word-break: keep-all; overflow-wrap: break-word; }}
p {{ font-size: {body_px}px; line-height: {LINE_HEIGHT}; }}
h1 {{ font-size: {title_px}px; font-weight: 700; line-height: 1.22; letter-spacing: -1px; }}
.kicker {{
  display: flex; justify-content: space-between; align-items: baseline;
  font-size: 28px; letter-spacing: 10px; color: {accent}; font-weight: 600;
  margin-bottom: 46px;
}}
.kicker .page {{ letter-spacing: 4px; color: #94a3b8; font-weight: 500; }}
.rule {{ width: 110px; height: 5px; background: {accent}; margin: 42px 0 46px; }}
main {{ flex: 1; display: flex; flex-direction: column; gap: 34px; }}
main p {{ text-align: justify; }}
main ul {{ list-style: none; display: flex; flex-direction: column; gap: 26px; }}
main li {{
  font-size: {body_px}px; line-height: {LINE_HEIGHT};
  padding-left: 44px; position: relative;
}}
main li::before {{
  content: ""; position: absolute; left: 0; top: 0.62em;
  width: 16px; height: 16px; background: {accent}; opacity: .85;
}}
strong {{ font-weight: 700; }}
code {{
  font-family: "SF Mono", "JetBrains Mono", Menlo, monospace;
  font-size: .86em; background: rgba(15,23,42,.06); padding: 2px 10px;
}}
footer {{ display: flex; justify-content: space-between; align-items: center; margin-top: 54px; }}
.byline {{ font-size: 28px; letter-spacing: 8px; color: #94a3b8; }}
.stamp {{
  font-size: 24px; letter-spacing: 6px; color: {accent};
  border: 2px solid {accent}; padding: 8px 18px; transform: rotate(-2deg);
}}
{hero}"#,
        hero = if kicker {
            "h1 { font-size: 100px; line-height: 1.16; letter-spacing: -2px; }"
        } else {
            ""
        }
    )
}

/// 封面卡：大标题 + 一句副信息 + 作者。页码写「共 N 页」而不是「01/N」，
/// 因为封面在小红书里就是首图，读者不需要知道它是第几张。
pub fn cover_html(title: &str, subtitle: &str, author: &str, accent: &str) -> String {
    let title_px = plan_cover(title, subtitle).head_px;
    let sub = subtitle.trim();
    let sub_html = if sub.is_empty() {
        String::new()
    } else {
        format!(
            "<p class=\"sub\">{}</p>",
            render_inline(&format!("**{sub}**"))
        )
    };
    format!(
        "<!doctype html>\n<html lang=\"zh-CN\">\n<head>\n<meta charset=\"utf-8\">\n<style>\n{css}\n.sub {{ font-size: 38px; color: #475569; line-height: 1.5; margin-top: 40px; }}\n</style>\n</head>\n<body>\n<div class=\"card\">\n  <div class=\"frame\"></div>\n  <div class=\"kicker\"><span>知识卡片</span><span class=\"page\">{author}</span></div>\n  <h1>{title}</h1>\n  <div class=\"rule\"></div>\n  <main>{sub_html}</main>\n  <footer><span class=\"byline\">{author}</span><span class=\"stamp\">{stamp}</span></footer>\n</div>\n</body>\n</html>\n",
        css = css(accent, 40.0, title_px, false),
        title = render_inline(title),
        sub_html = sub_html,
        author = escape(author),
        stamp = escape(author),
    )
}

/// 内页卡：章节标题 + 正文。`index` 从 1 开始，与输出文件名 `NN` 完全一致。
pub fn inner_html(
    index: usize,
    total: usize,
    heading: &str,
    body_md: &str,
    author: &str,
    accent: &str,
) -> String {
    let fit = plan_inner(heading, body_md);
    let (body_px, head_px) = (fit.body_px, fit.head_px);
    let mut main = String::new();
    for block in parse_blocks(body_md) {
        match block {
            Block::Para(text) => main.push_str(&format!("<p>{}</p>", render_inline(&text))),
            Block::Items(items) => {
                let lis = items
                    .iter()
                    .map(|i| format!("<li>{}</li>", render_inline(i)))
                    .collect::<Vec<_>>()
                    .join("\n    ");
                main.push_str(&format!("<ul>\n    {lis}\n  </ul>"));
            }
        }
    }
    format!(
        "<!doctype html>\n<html lang=\"zh-CN\">\n<head>\n<meta charset=\"utf-8\">\n<style>\n{css}\n</style>\n</head>\n<body>\n<div class=\"card\">\n  <div class=\"frame\"></div>\n  <div class=\"kicker\"><span>{index:02} / {total:02}</span><span class=\"page\">{author}</span></div>\n  <h1 style=\"font-size: {head_px}px;\">{heading}</h1>\n  <div class=\"rule\"></div>\n  <main>\n  {main}\n  </main>\n  <footer><span class=\"byline\">{author}</span><span class=\"stamp\">CARD</span></footer>\n</div>\n</body>\n</html>\n",
        css = css(accent, body_px, head_px, false),
        index = index,
        total = total,
        heading = render_inline(heading),
        main = main,
        author = escape(author),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_emits_a_hard_line_break() {
        // 判据 1：手写卡片时我自己写过 `lingkechaci<br />.com`，这里从源头禁掉。
        let html = inner_html(
            1,
            3,
            "工具站",
            "零克查词 lingkechaci.com 发文前先扫一遍。\n\n- down.mptext.top 长文下载\n- 创作罐头 czgts.cn",
            "寻月阁",
            "#2563EB",
        );
        assert!(
            !html.to_lowercase().contains("<br"),
            "模板不许输出换行标签:\n{html}"
        );
        // 折行只交给 CSS，且必须是「整行放不下才断」。
        assert!(html.contains("overflow-wrap: break-word"));
        assert!(html.contains("word-break: keep-all"));
    }

    /// Chrome 实测夹具：`(浏览器真正排版的文本, 字号, 容器宽 px, 实测行数)`。
    ///
    /// 量法是元素 `getBoundingClientRect().height / line-height`（探针与对账日志都在
    /// `writing/assets/2026-12-14-card-fit/`：两份真卡片集共 26 个元素逐条对上，不一致数 0）。
    /// 不用 `Range.getClientRects().length`：它对 `text-align: justify` 的段落虚高
    /// （真 2 行报成 5 行）。行数也不是从字号阶梯推出来的——改 `TEXT_WIDTH` 或改
    /// 候选字号都不会让这里变绿，只会让断言说出「模型与浏览器不再折在同一行」。
    const MEASURED: &[(&str, f64, f64, usize)] = &[
        // —— 标题 h1（文本区 840px 宽）
        ("读《人性的弱点》三个处世密码", 92.0, 840.0, 2),
        ("把「读得懂」变成「用得上」的三步", 92.0, 840.0, 2),
        ("为什么大多数人卡在第二步", 92.0, 840.0, 2),
        ("批评最无效", 92.0, 840.0, 1),
        ("三步压缩法", 92.0, 840.0, 1),
        ("我选的那一句", 92.0, 840.0, 1),
        // —— 正文段（同一宽度，字号由模型选出来，这里按实测那一档钉住）
        (
            "卡耐基说：一个人不论做错了什么事，100 次中有 99 次都不会自责。我们批评别人，以为能改变什么，但批评触发的第一反应不是反思，而是防御——对方会开始为自己辩护，而不是承认错误。真正起作用的是了解他们，弄明白他们为什么那么做。这不是软弱，是更高明的方式。",
            44.0,
            840.0,
            9,
        ),
        (
            "林肯年轻时写过嘲讽对手的文章，差点为此决斗。那之后他再也没写过侮辱他人的信，再也没批评过任何人。一个统治国家的人，学会了闭嘴。钢铁大王施科勃也说：充分发挥一个人才能的方法，正是赞赏和鼓励；上司的批评最容易扼杀一个人的雄心壮志。",
            44.0,
            840.0,
            8,
        ),
        (
            "拿破仑拥有一切，却说一生中找不到 6 天快乐的日子。海伦·凯勒既聋且哑又盲，却写道：我发现人生是如此美妙。这句话我读了好几遍。它不是心灵鸡汤，它是一个值得反复验证的假设：当你改变看法，你会发现事情本身也在改变。",
            44.0,
            840.0,
            7,
        ),
        // —— 封面副信息（.sub 固定 38px）
        (
            "一本书读完就忘，不是记性差，是没有把它压成能执行的三步。",
            38.0,
            840.0,
            2,
        ),
        // —— 列表项（li 有 44px 缩进，实测可用宽 796）
        (
            "第一步：合上书，用一句自己的话复述这一节，说不清就是没读懂",
            44.0,
            796.0,
            3,
        ),
        (
            "第三步：在未来七天里找一个真实机会用它一次，用不上就删掉这条笔记",
            44.0,
            796.0,
            3,
        ),
        // —— 被硬拦的那张残卡：最小号仍然 19 行（实测 972.56px，溢出画布 170px）
        (SECTION_386, 32.0, 840.0, 19),
    ];

    /// 一节真正文（248 字），Chrome 在 32px 下实测 12 行 = 614.4px，正好装得下。
    const SECTION_248: &str = "因为场景太难找。我们习惯了把「有道理」当成「已经会了」，于是一本接一本往下读，用上的还是第一次读到的那两句。要打破这个循环，只能把速度降下来：同一时间只读一本，每一节只挑一句，把这一句逼进真实的生活里，等到它变成你说话的方式、做决定的习惯，再往下读下一本。慢就是快，这句被说烂了的话，放在读书这件事上确实是成立的，因为它对抗的是我们最顽固的那个错觉——输入越多，改变就越大。而事实恰恰相反：没有输出的输入，只会让人产生一种自己在进步的错觉，这种错觉比不读书更危险，因为它让你以为自己已经在路上了。";
    /// 同一节再加两句（386 字）——就是真机上被 `card_overflow` 拦下的那一张。
    const SECTION_386: &str = "因为场景太难找。我们习惯了把「有道理」当成「已经会了」，于是一本接一本往下读，用上的还是第一次读到的那两句。要打破这个循环，只能把速度降下来：同一时间只读一本，每一节只挑一句，把这一句逼进真实的生活里，等到它变成你说话的方式、做决定的习惯，再往下读下一本。慢就是快，这句被说烂了的话，放在读书这件事上确实是成立的，因为它对抗的是我们最顽固的那个错觉——输入越多，改变就越大。而事实恰恰相反：没有输出的输入，只会让人产生一种自己在进步的错觉，这种错觉比不读书更危险，因为它让你以为自己已经在路上了。更麻烦的是，读得越多，可引用的句子也越多，于人前说话时能拿出来现成的说法，于是「懂得多」和「做不到」之间的落差被掩盖得越来越好，直到某一天你发现，自己引用的那几句话，没有一句真正改变过你做决定的方式。所以真正的门槛从来不在读懂，而在承认：一条你从未用过的道理，其实还不属于你。";

    fn approx(actual: f64, expected: f64) -> bool {
        (actual - expected).abs() < 0.01
    }

    #[test]
    fn line_counts_match_what_chrome_actually_rendered() {
        // 判据 4 的根：行数按断行单元算出来的结果，必须和浏览器真折出来的一致。
        for row in MEASURED {
            let (text, font, width, real) = *row;
            assert_eq!(
                wrapped_lines(text, width, font),
                real,
                "{font}px / {width}px 宽下实测 {real} 行:\n{text}"
            );
        }
    }

    #[test]
    fn available_height_matches_the_measured_main_box() {
        // 正文预算不是拍出来的：1 行 92px 标题的卡实测 main 高 791.77，
        // 2 行 92px 标题的封面实测 679.53（同一张卡的 .card 高度都是 1440）。
        assert!(
            approx(available_height(1, 92.0), 791.76),
            "实测 791.77: {}",
            available_height(1, 92.0)
        );
        assert!(
            approx(available_height(2, 92.0), 679.52),
            "实测 679.53: {}",
            available_height(2, 92.0)
        );
        // 标题每多一行就多吃 92*1.22，这份差额必须真的从正文预算里扣掉。
        assert!(approx(
            available_height(1, 92.0) - available_height(2, 92.0),
            112.24
        ));
    }

    #[test]
    fn the_ladder_switches_at_the_measured_boundaries() {
        // 44px 下一行装 840/44 = 19.09em：19 个汉字一行，20 个才折第二行。
        // 旧模型按 0.62em 折算说一行 30 字，正是它让 239 字的一节看起来「装得下」。
        assert_eq!(wrapped_lines(&"字".repeat(19), 840.0, 44.0), 1);
        assert_eq!(wrapped_lines(&"字".repeat(20), 840.0, 44.0), 2);
        // 标题同一套规则：92px 一行 9.13em，18 字两行，19 字起变三行就得降号。
        assert_eq!(head_plan(&"题".repeat(18)), (92.0, 2));
        assert_eq!(head_plan(&"题".repeat(19)), (80.0, 2));
        // 降到最小档还是三行时，如实报三行，不假装放得下。
        assert_eq!(head_plan(&"题".repeat(30)), (58.0, 3));
    }

    #[test]
    fn font_choice_is_non_increasing_as_the_section_grows() {
        // 判据 2：字号是内容长度的函数，不是人当天调的数；更长只会更小。
        let sizes: Vec<f64> = (1..=40usize)
            .map(|n| plan_inner("标题", &"字".repeat(n * 10)).body_px)
            .collect();
        for pair in sizes.windows(2) {
            assert!(pair[0] >= pair[1], "字号随长度非递增: {sizes:?}");
        }
        assert_eq!(sizes.first(), Some(&BODY_FONTS[0]), "短内容拿最大号");
        assert_eq!(
            sizes.last(),
            Some(&BODY_FONTS[BODY_FONTS.len() - 1]),
            "400 字只能降到最小号"
        );
    }

    #[test]
    fn markdown_markers_do_not_eat_line_width() {
        // 真卡实测：这一节 73 字在 44px 下是 5 行（h=351.95 / lh=70.4），
        // 因为 `**` 只是标签，不占宽度。带着标记算会得到 6 行、need 多 70.4px。
        let md = "很多人读书的产出是一堆高亮。高亮只是承认「这句说得对」，它没有回答「我明天遇到那件事该怎么做」。真正的读得懂，是能把一段话**翻译成一条可执行的动作**。";
        let fit = plan_inner("划线不等于读懂", md);
        assert_eq!(fit.body_px, 44.0, "{fit:?}");
        assert!(
            approx(fit.need_px, 5.0 * 44.0 * 1.6),
            "实测 5 行: {}",
            fit.need_px
        );
        assert!(!fit.overflows(), "{fit:?}");
        // 接线本身也要能被抓住：绕过 rendered_text 就退回 6 行。
        assert_eq!(
            wrapped_lines(md, TEXT_WIDTH, 44.0),
            6,
            "原始 Markdown 比渲染后的文本多一行，所以才必须先走 rendered_text"
        );
        assert_eq!(rendered_text(md).matches('*').count(), 0);
    }

    #[test]
    fn a_real_overflowing_section_is_flagged_and_a_fitting_one_is_not() {
        // 判据 3：最小号也装不下时要报警，且报的是差多少 px，不是「有点挤」。
        let heading = "为什么大多数人卡在第二步";
        let over = plan_inner(heading, SECTION_386);
        assert_eq!(over.body_px, 32.0, "已降到最小号: {over:?}");
        assert_eq!(over.head_lines, 2);
        assert!(approx(over.need_px, 19.0 * 32.0 * 1.6), "{over:?}");
        assert!(over.overflows(), "{over:?}");
        // 同一节少两句（248 字）就装得下：Chrome 实测 12 行 / 614.4px。
        // 这条挡住「把 `>` 写成 `>=`、或干脆恒报溢出」那类变异。
        let fits = plan_inner(heading, SECTION_248);
        assert_eq!(fits.body_px, 32.0, "{fits:?}");
        assert!(approx(fits.need_px, 12.0 * 32.0 * 1.6), "{fits:?}");
        assert!(!fits.overflows(), "{fits:?}");
    }

    #[test]
    fn rules_and_quote_markers_stay_out_of_the_card() {
        // `---` 只是公众号排版的视觉停顿，落到卡上白吃一行正文加一个 34px 块间距；
        // `> ` 的引用样式卡上没有，只留句子。两条都是 2026-12-14 实测每张卡尾的垃圾行。
        let blocks = parse_blocks("> 知识不是用来积累的，是用来改变的。\n\n---\n\n收尾一句。");
        assert_eq!(
            blocks,
            vec![
                Block::Para("知识不是用来积累的，是用来改变的。".into()),
                Block::Para("收尾一句。".into()),
            ],
            "{blocks:?}"
        );
        let html = inner_html(2, 3, "标题", "> 一句\n\n---\n\n- 甲", "A", "#000");
        assert_eq!(html.matches("<p>").count(), 1, "{html}");
        assert!(!html.contains("<hr"), "{html}");
    }

    #[test]
    fn zero_digit_prefix_is_not_a_list_marker() {
        // `digits > 0` 放宽成 `>= 0` 之后，以「. 」或「、」开头的正文会被当成编号项，
        // 句子被剥掉开头还进了列表。
        assert_eq!(strip_bullet(". 空开头"), None);
        assert_eq!(strip_bullet("、顿号开头"), None);
        assert_eq!(strip_bullet("0. 零号项"), Some("零号项"));
    }

    #[test]
    fn escapes_markup_before_applying_inline_tags() {
        // 先转义再替换，否则注入的标签会逃过 escape。
        let html = render_inline("<img src=x onerror=alert(1)>");
        assert!(!html.contains("<img"), "{html}");
        assert!(html.contains("&lt;img"), "{html}");
    }

    #[test]
    fn bold_and_code_become_tags() {
        assert_eq!(render_inline("这是 **重点**"), "这是 <strong>重点</strong>");
        assert_eq!(
            render_inline("跑 `cargo test`"),
            "跑 <code>cargo test</code>"
        );
    }

    #[test]
    fn links_keep_the_label_and_drop_the_url() {
        // 卡片是图，URL 既没人复制，也会撞下游合规硬拦词。
        assert_eq!(
            render_inline("看 [零克查词](https://lingkechaci.com) 站"),
            "看 零克查词 站"
        );
        // 没有 URL 部分时方括号原样留着，不误伤普通文本。
        assert_eq!(render_inline("数组[0] 取值"), "数组[0] 取值");
        // 未闭合的括号不吞掉整行。
        assert_eq!(render_inline("[半截](https://x"), "半截");
    }

    #[test]
    fn stray_headings_downgrade_to_bold_instead_of_nesting() {
        assert_eq!(render_inline("### 小结"), "<strong>小结</strong>");
    }

    #[test]
    fn bullets_and_numbers_become_list_items() {
        let blocks = parse_blocks("- 甲\n- 乙\n\n收尾一句\n\n1、第一\n2. 第二");
        assert_eq!(blocks.len(), 3, "{blocks:?}");
        assert_eq!(blocks[0], Block::Items(vec!["甲".into(), "乙".into()]));
        assert_eq!(blocks[1], Block::Para("收尾一句".into()));
        assert_eq!(blocks[2], Block::Items(vec!["第一".into(), "第二".into()]));
    }

    #[test]
    fn list_markers_are_not_stripped_from_ordinary_sentences() {
        // 「-」出现在词中间不算列表；小数点后的数字也不算编号。
        assert_eq!(strip_bullet("增速-下滑明显"), None);
        assert_eq!(strip_bullet("v1.2 发布了"), None);
        // 两位数封顶，防止把「2026. 年」这类误判成列表。
        assert_eq!(strip_bullet("2026. 年计划"), None);
    }

    #[test]
    fn inner_cards_are_numbered_from_one_and_match_the_filename() {
        let html = inner_html(1, 5, "第一节", "内容", "寻月阁", "#2563EB");
        assert!(html.contains("01 / 05"), "{html}");
        assert!(!html.contains("00 /"), "编号从 1 起，杜绝 0N↔0(N-1) 错位");
    }

    #[test]
    fn cover_and_inner_share_the_accent_and_canvas() {
        let cover = cover_html("标题", "一句副信息", "寻月阁", "#22C55E");
        assert!(cover.contains("#22C55E"));
        assert!(cover.contains("1080px"));
        assert!(cover.contains("寻月阁"));
        assert!(cover.contains("知识卡片"));
        assert_eq!(canvas(), (1080, 1440));
    }

    #[test]
    fn empty_subtitle_does_not_render_an_empty_paragraph() {
        let cover = cover_html("标题", "   ", "A", "#000");
        assert!(!cover.contains("class=\"sub\""), "{cover}");
    }

    #[test]
    fn author_is_escaped_in_the_footer() {
        let cover = cover_html("T", "", "</footer><script>x</script>", "#000");
        assert!(!cover.contains("<script>"), "{cover}");
    }
}
