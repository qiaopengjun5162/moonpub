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
pub const TEXT_WIDTH: f64 = 840.0;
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
pub const LIST_WIDTH: f64 = TEXT_WIDTH - 44.0;
/// 封面副信息：`.sub { font-size: 38px; line-height: 1.5; margin-top: 40px }`。
const SUB_FONT: f64 = 38.0;
const SUB_LINE_HEIGHT: f64 = 1.5;
const SUB_MARGIN_TOP: f64 = 40.0;
/// 浮点比较容差：字号候选都是整数 em 的除数，真正的平局按「放得下」处理。
const WRAP_EPS: f64 = 1e-9;

/// 代码块（`pre`）的排版常量：字号与内边距是写死的，不跟着正文阶梯走——一段
/// `moonpub cards x.md --png` 的输出缩到 20px 以下就没人读得了，而卡片宁可少放
/// 一节，也不要一张「看着像图」的放大镜。
const CODE_FONT: f64 = 26.0;
const CODE_LINE_HEIGHT: f64 = 1.55;
const CODE_PAD_Y: f64 = 26.0;
const CODE_PAD_X: f64 = 30.0;
/// 左侧竖条宽（`border-left`），它吃的是水平空间，不影响行高。
const CODE_BAR: f64 = 6.0;
/// `pre` 里一行真正可排的宽度（px）。
const CODE_TEXT_WIDTH: f64 = TEXT_WIDTH - 2.0 * CODE_PAD_X - CODE_BAR;

/// 卡片配色风格。
///
/// `Classic` 保持原有浅色网格底 + 文章 `theme` 主色，输出与引入 `--style` 之前逐字节
/// 相同；`Sunset` / `Ocean` / `Midnight` 是 MoonPub 自研的三套渐变色系（CSS 独立编写，
/// 不复制任何外部仓库的模板或样式）。风格只改配色，不改字号、留白与排版模型，因此
/// 浏览器实测溢出与字号选择仍按同一套几何规则判定。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardStyle {
    Classic,
    Sunset,
    Ocean,
    Midnight,
}

/// 公开的样式名清单，顺序即帮助与报错里的顺序。
pub const STYLE_NAMES: [&str; 4] = ["classic", "sunset", "ocean", "midnight"];

impl CardStyle {
    pub fn name(self) -> &'static str {
        match self {
            CardStyle::Classic => "classic",
            CardStyle::Sunset => "sunset",
            CardStyle::Ocean => "ocean",
            CardStyle::Midnight => "midnight",
        }
    }

    /// 大小写与首尾空白都容忍；不认识的返回 `None`，由调用方报错而不是静默回退。
    pub fn parse(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "classic" => Some(CardStyle::Classic),
            "sunset" => Some(CardStyle::Sunset),
            "ocean" => Some(CardStyle::Ocean),
            "midnight" => Some(CardStyle::Midnight),
            _ => None,
        }
    }

    pub fn is_default(self) -> bool {
        matches!(self, CardStyle::Classic)
    }
}

pub fn style_names() -> &'static [&'static str] {
    &STYLE_NAMES
}

/// 渲染一张卡需要的配色参数：主色 + 风格。打成一个结构体传，既让调用方
/// 不必记两个独立参数，也把渲染函数的参数个数留在形态棘轮阈值内。
#[derive(Debug, Clone, Copy)]
pub struct CardPaint<'a> {
    pub accent: &'a str,
    pub style: CardStyle,
}

impl<'a> CardPaint<'a> {
    pub fn new(accent: &'a str, style: CardStyle) -> Self {
        Self { accent, style }
    }
}

/// 一套风格实际写进 CSS 的颜色槽位。`accent: None` 表示沿用文章 `theme` 映射的主色。
struct Palette {
    page_bg: &'static str,
    card_bg: &'static str,
    ink: &'static str,
    muted: &'static str,
    sub: &'static str,
    code_bg: &'static str,
    inline_code_bg: &'static str,
    frame_opacity: &'static str,
    accent: Option<&'static str>,
}

fn palette(style: CardStyle) -> Palette {
    match style {
        CardStyle::Classic => Palette {
            page_bg: "#f8fafc",
            card_bg: "linear-gradient(rgba(15,23,42,0.045) 1px, transparent 1px) 0 0 / 100% 60px,\n    linear-gradient(90deg, rgba(15,23,42,0.045) 1px, transparent 1px) 0 0 / 60px 100%,\n    #f8fafc",
            ink: "#0f172a",
            muted: "#94a3b8",
            sub: "#475569",
            code_bg: "rgba(15,23,42,.05)",
            inline_code_bg: "rgba(15,23,42,.06)",
            frame_opacity: ".28",
            accent: None,
        },
        CardStyle::Sunset => Palette {
            page_bg: "#fff7ed",
            card_bg: "radial-gradient(circle at 86% 8%, rgba(251,146,60,0.34), transparent 42%),\n    radial-gradient(circle at 8% 94%, rgba(244,114,182,0.22), transparent 46%),\n    linear-gradient(155deg, #fff7ed 0%, #ffedd5 52%, #fee2e2 100%)",
            ink: "#1c1917",
            muted: "#a16207",
            sub: "#57534e",
            code_bg: "rgba(120,53,15,.07)",
            inline_code_bg: "rgba(120,53,15,.09)",
            frame_opacity: ".34",
            accent: Some("#c2410c"),
        },
        CardStyle::Ocean => Palette {
            page_bg: "#f0f9ff",
            card_bg: "radial-gradient(circle at 12% 10%, rgba(56,189,248,0.28), transparent 44%),\n    radial-gradient(circle at 90% 90%, rgba(45,212,191,0.22), transparent 46%),\n    linear-gradient(160deg, #f0f9ff 0%, #e0f2fe 52%, #ccfbf1 100%)",
            ink: "#0f172a",
            muted: "#64748b",
            sub: "#475569",
            code_bg: "rgba(15,23,42,.05)",
            inline_code_bg: "rgba(15,23,42,.06)",
            frame_opacity: ".32",
            accent: Some("#0f766e"),
        },
        CardStyle::Midnight => Palette {
            page_bg: "#0b1120",
            card_bg: "radial-gradient(circle at 82% 10%, rgba(139,92,246,0.32), transparent 44%),\n    radial-gradient(circle at 10% 92%, rgba(34,211,238,0.18), transparent 46%),\n    linear-gradient(160deg, #0b1120 0%, #111827 52%, #1e1b4b 100%)",
            ink: "#f8fafc",
            muted: "#94a3b8",
            sub: "#cbd5e1",
            code_bg: "rgba(248,250,252,.08)",
            inline_code_bg: "rgba(248,250,252,.10)",
            frame_opacity: ".38",
            accent: Some("#22d3ee"),
        },
    }
}

/// 渐变风格自带主色；`Classic` 返回 `None`，继续用文章 `theme` 映射的主色。
pub fn style_accent(style: CardStyle) -> Option<&'static str> {
    palette(style).accent
}

/// `word-break: keep-all` 下允许在其**之后**断行的标点。断行机会只有空白和这里
/// 列出的字符——中文短语不像英文那样逐词折行，两个标点之间是一整块。
///
/// 这份清单是对着 10 张真卡 22 个段落的 Chrome 实测行数收敛出来的，不是完整的
/// UAX#14 实现：`「` 这类开引号在这里按「之后可断」处理（真实规则相反）。本项目
/// 的文章没有「开引号后一长串不带标点直到撑爆一行」的形状，所以照实测写死，
/// 并在测试里用真句子锚住，不假称通用。
const BREAK_AFTER_PUNCT: &str = "、。，．：；！？）］｝》〉”’·—…・「」『』【】";

/// 码位在 CJK 统一汉字之前、但实测**占满一格**的符号。它们不该跟 ASCII 同口径。
///
/// 数值来自 2026-12-15 的逐字符实测（`target/char-width.rs`：PingFang SC 44px 下每个
/// 字符重复 20 次读 `getBoundingClientRect().width`）：`→` `↑` `↓` `●` `■` `◆` `★` 是
/// 1.000em，`–` 0.824，`≈` 0.782，`≤` `≥` 0.788，`✓` 0.764——都按整宽记。而 `“` `”` 0.537、
/// `‘` `’` 0.340、`°` 0.331、`·` 0.500、`€` 0.700、`×` 0.605、`±` 0.605 实测就是窄的，
/// 不进这张表。宁可把窄的误记成宽（模型变悲观，顶多多降一号字），不可把宽的记成窄——
/// 2026-12-15 那张 06 卡正是栽在这里：`8.78–33.12` 与 `小时级 → 秒级` 被少算了近半行，
/// 模型说 40px 装得下，浏览器排出 802px，而旧尺子看不见（见 `cover::capture` 的判据）。
const FULL_WIDTH_SYMBOLS: &str = "→←↑↓↔≈≤≥–—…●○■□◆◇★☆✓×÷";

/// 一个字符相对 1em 的推进宽度。实测 PingFang SC 44px 下 20 个汉字占 880px，
/// 即 **1.0em**；ASCII 小写字母约 0.56em（`a`），大写与数字更宽（`A` 0.657、`0` 0.600、
/// `W` 0.930），所以上下文里常见的全角大写/数字按 0.62em 记。
///
/// 旧模型不分字符类型，一律按 `font * 0.62` 折算，对纯中文乐观了近 2 倍：
/// 44px 下它说一行放 30 字，实测 19 字，而真实散文只排到 13 字（差额正是
/// keep-all 造成的行尾空白，见 `wrapped_lines`）。
fn char_em(ch: char) -> f64 {
    if BREAK_AFTER_PUNCT.contains(ch) || FULL_WIDTH_SYMBOLS.contains(ch) {
        1.0
    } else if ch == ' ' {
        // 实测 PingFang SC 44px 下一个空格 0.333em，比字母 `a`（0.559）窄一半。
        0.333
    } else if ch.is_ascii_uppercase() || ch.is_ascii_digit() {
        0.62
    } else if (ch as u32) < 0x2E80 {
        0.55
    } else {
        1.0
    }
}

/// 等宽字体下的推进宽度。ASCII 在 SF Mono 里比 PingFang 的 0.55em 宽（等宽就是
/// 每个字符都占满最宽那个），CJK 仍按整宽。数值取自 2026-12-15 对 `pre` 的
/// Chrome 实测（`code_block_lines_match_the_measured_pre_box` 钉住），不是抄手册。
fn mono_em(ch: char) -> f64 {
    if (ch as u32) < 0x2E80 { 0.62 } else { 1.0 }
}

/// 一个「不可断行单元」，以及它前面那段空白。
#[derive(Debug, PartialEq, Eq)]
struct Unit<'a> {
    /// 单元前的空白字符数。换行时这段空白被浏览器吞掉，留在同一行时它**占宽**：
    /// 实测 PingFang SC 下一个空格 0.333em，等宽块里一个空格与一个字母同宽（0.62em）。
    spaces: usize,
    text: &'a str,
}

/// 把文本切成「不可断行单元」：空白是分隔符，标点归属于它前面的单元并在此处开放断行。
fn break_units(text: &str) -> Vec<Unit<'_>> {
    let mut units: Vec<Unit<'_>> = Vec::new();
    let mut start = 0usize;
    let mut spaces = 0usize;
    for (i, ch) in text.char_indices() {
        let end = i + ch.len_utf8();
        if ch.is_whitespace() {
            if start != i {
                units.push(Unit {
                    spaces,
                    text: &text[start..i],
                });
                spaces = 0;
            }
            spaces += 1;
            start = end;
            continue;
        }
        if BREAK_AFTER_PUNCT.contains(ch) {
            units.push(Unit {
                spaces,
                text: &text[start..end],
            });
            spaces = 0;
            start = end;
        }
    }
    if start < text.len() {
        units.push(Unit {
            spaces,
            text: &text[start..],
        });
    }
    units
}

/// 一段文本在给定宽度与字号下占几行，复刻 Chrome 的 `keep-all` + `break-word`：
/// 单元放不进当前行就换行；单元自己超过一行（长中文短语、长 URL）时按容器宽硬切。
///
/// 这个函数是整个排版模型的支点，所以它不是「估算」——`tests` 里用真卡句子对着
/// Chrome 实测行数逐条钉死。
pub fn wrapped_lines(text: &str, width_px: f64, font_px: f64) -> usize {
    wrapped_lines_with(text, width_px, font_px, char_em)
}

/// 折行本体，字符推进宽度由调用方给：正文用 `char_em`（比例字体），代码块用
/// `mono_em`（等宽）。同一套「单元放不下就换行、单元本身超宽就硬切」的判据，
/// 两处各写一份迟早只改一处。
fn wrapped_lines_with(text: &str, width_px: f64, font_px: f64, em: fn(char) -> f64) -> usize {
    let cap = width_px / font_px;
    if cap <= WRAP_EPS {
        return 1;
    }
    let space = em(' ');
    let mut lines = 1usize;
    let mut cur = 0.0f64;
    for unit in break_units(text) {
        let gap = unit.spaces as f64 * space;
        let mut w: f64 = unit.text.chars().map(em).sum();
        if cur > 0.0 {
            // 空白只有跟在同一行里才吃宽；换行时它被吸进断行点。
            if cur + gap + w > cap + WRAP_EPS {
                lines += 1;
                cur = 0.0;
            } else {
                cur += gap;
            }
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

/// 段落 / 列表 / 代码三类块。卡片不需要更丰富的结构：表格在这里折成列表项，
/// 真正的表格排版留给公众号正文。
#[derive(Debug, Clone, PartialEq, Eq)]
enum Block {
    Para(String),
    Items(Vec<String>),
    /// 一段围栏代码（``` / ~~~ 之间的行）。整块进 `<pre>`，行与行由 CSS 的
    /// `white-space: pre-wrap` 分开，不输出 `<br>`（判据 1 对代码块同样成立）。
    Code(Vec<String>),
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
    // 围栏内的行不参与段落 / 列表判定：一段终端输出里常有 `- xxx` 开头的行，
    // 当项目符号处理会把日志拆成奇形怪状的列表。
    let mut fence: Option<Vec<String>> = None;
    // 连续的表格行攒在一起，整张折成列表项。
    let mut table: Vec<Vec<String>> = Vec::new();
    for raw in md.lines() {
        if let Some(lines) = fence.as_mut() {
            if is_fence_marker(raw) {
                let code = dedent_lines(lines);
                if !code.is_empty() {
                    blocks.push(Block::Code(code));
                }
                fence = None;
                continue;
            }
            lines.push(raw.to_owned());
            continue;
        }
        if is_fence_marker(raw) {
            fence = Some(Vec::new());
            continue;
        }
        let line = raw.trim();
        if let Some(cells) = table_cells(line) {
            table.push(cells);
            continue;
        }
        flush_table(&mut table, &mut blocks);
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
    flush_table(&mut table, &mut blocks);
    // 没闭合的围栏（人写一半、或上游裁切）也要把代码留在卡上，不能当它不存在。
    if let Some(lines) = fence {
        let code = dedent_lines(&lines);
        if !code.is_empty() {
            blocks.push(Block::Code(code));
        }
    }
    blocks
}

/// 把攒下的表格行折成列表项接进块序列。空表什么都不留。
fn flush_table(table: &mut Vec<Vec<String>>, blocks: &mut Vec<Block>) {
    if table.is_empty() {
        return;
    }
    let rows = std::mem::take(table);
    let items = table_items(&rows);
    if !items.is_empty() {
        blocks.push(Block::Items(items));
    }
}

/// 一行是不是表格行：首尾都有 `|`，且至少两个单元格。`| 单列 |` 不算（那是正文
/// 里的管道符号）。
fn table_cells(line: &str) -> Option<Vec<String>> {
    let inner = line.strip_prefix('|')?.strip_suffix('|')?;
    if !inner.contains('|') {
        return None;
    }
    let cells: Vec<String> = inner.split('|').map(|c| c.trim().to_owned()).collect();
    if cells.iter().all(String::is_empty) {
        return None;
    }
    Some(cells)
}

/// 分隔线行：`| --- | :-: |`。
fn is_table_separator(cells: &[String]) -> bool {
    !cells.is_empty()
        && cells
            .iter()
            .all(|c| !c.is_empty() && c.chars().all(|ch| matches!(ch, '-' | ':')))
}

/// 卡片没有表格可用：2026-12-15 那张「摘要」卡上全是 `| 项 | 内容 |` 这种管道符
/// 汤。按 Markdown 的语义收干：表头行与分隔线不上卡，两列的表折成「键：值」，
/// 其余列用 ` / ` 连起来。
fn table_items(rows: &[Vec<String>]) -> Vec<String> {
    let mut rows = rows.to_vec();
    if rows.len() >= 2 && is_table_separator(&rows[1]) {
        rows.drain(0..2);
    }
    rows.retain(|r| !is_table_separator(r));
    rows.iter()
        .map(|cells| match cells.len() {
            2 => format!("{}：{}", cells[0], cells[1]),
            _ => cells.join(" / "),
        })
        .collect()
}

/// 把围栏里的行按公共缩进脱齐：终端输出的相对缩进是内容的一部分
/// （`  cards:` 对 `title:`），整行 `trim` 会把它抹平；而 Markdown 里嵌在列表里的
/// 代码又确实带了 2–4 格排版缩进。取两者的交集：只脱掉每行都有的那一截。
fn dedent_lines(lines: &[String]) -> Vec<String> {
    let indent = lines
        .iter()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.len() - l.trim_start().len())
        .min()
        .unwrap_or(0);
    lines
        .iter()
        .map(|l| {
            if l.trim().is_empty() {
                String::new()
            } else {
                l[indent.min(l.len() - l.trim_start().len())..].to_owned()
            }
        })
        .collect()
}

/// 围栏标记行：三个及以上连续的 `` ` `` 或 `~`，后面可带语言名。
/// 标记本身不进卡片——2026-12-15 那张探针图上，`` ```bash `` 被当成一个词排成
/// 小灰块、`` ``` `` 排成一个空块，代码块逐行散成一叠不对齐的 chip。
fn is_fence_marker(line: &str) -> bool {
    let compact: String = line.chars().filter(|c| !c.is_whitespace()).collect();
    let head = compact.chars().next().unwrap_or(' ');
    if head != '`' && head != '~' {
        return false;
    }
    let marks = compact.chars().take_while(|c| *c == head).count();
    if marks < 3 {
        return false;
    }
    // 围栏字符之后只能跟语言名：` ``` 是三个反引号 ` 这种正文不许被当成围栏。
    // （head 是 ASCII，它的字节数等于字符数，可以直接切；五个反引号的围栏也要认。）
    compact[marks..]
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '+' | '-' | '#'))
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
    // 图片在卡上没有图可显，只留图注：`![图注](路径)` 先当成 `[图注](路径)`，
    // 下一行就把 URL 丢干净。不这么做，卡片会显出一个孤零的 `!`。
    let mut out = escape(text).replace("![", "[");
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
            Block::Code(lines) => lines.iter().map(|l| visible_chars(l)).sum::<usize>(),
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
            // 代码块里的字符就是浏览器真正排的那些，不过 `render_inline`。
            Block::Code(lines) => Block::Code(lines.clone()),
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
            Block::Code(lines) => {
                // 代码块不跟着字号阶梯缩：它在任何一档下都占同一块高度。
                h += 2.0 * CODE_PAD_Y;
                for line in lines {
                    h += wrapped_lines_with(line, CODE_TEXT_WIDTH, CODE_FONT, mono_em) as f64
                        * CODE_FONT
                        * CODE_LINE_HEIGHT;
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
fn css(style: CardStyle, accent: &str, body_px: f64, title_px: f64, kicker: bool) -> String {
    let palette = palette(style);
    let (page_bg, card_bg) = (palette.page_bg, palette.card_bg);
    let (ink, muted, frame_opacity) = (palette.ink, palette.muted, palette.frame_opacity);
    let (code_bg, inline_code_bg) = (palette.code_bg, palette.inline_code_bg);
    format!(
        r#"* {{ margin: 0; padding: 0; box-sizing: border-box; }}
html, body {{ width: {CARD_WIDTH}px; height: {CARD_HEIGHT}px; }}
body {{
  background: {page_bg};
  font-family: "PingFang SC", "Hiragino Sans GB", "Noto Sans CJK SC", "Source Han Sans SC", sans-serif;
  color: {ink};
  -webkit-font-smoothing: antialiased;
}}
.card {{
  position: relative; width: {CARD_WIDTH}px; height: {CARD_HEIGHT}px;
  background:
    {card_bg};
  padding: 130px 120px 120px;
  display: flex; flex-direction: column;
}}
.frame {{
  position: absolute; inset: 56px; border: 2px solid {accent}; opacity: {frame_opacity};
}}
p, li, h1, h2 {{ word-break: keep-all; overflow-wrap: break-word; }}
p {{ font-size: {body_px}px; line-height: {LINE_HEIGHT}; }}
h1 {{ font-size: {title_px}px; font-weight: 700; line-height: 1.22; letter-spacing: -1px; }}
.kicker {{
  display: flex; justify-content: space-between; align-items: baseline;
  font-size: 28px; letter-spacing: 10px; color: {accent}; font-weight: 600;
  margin-bottom: 46px;
}}
.kicker .page {{ letter-spacing: 4px; color: {muted}; font-weight: 500; }}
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
pre {{
  font-family: "SF Mono", "JetBrains Mono", Menlo, monospace;
  font-size: {CODE_FONT}px; line-height: {CODE_LINE_HEIGHT};
  background: {code_bg}; border-left: {CODE_BAR}px solid {accent};
  padding: {CODE_PAD_Y}px {CODE_PAD_X}px;
  white-space: pre-wrap; overflow-wrap: anywhere;
}}
code {{
  font-family: "SF Mono", "JetBrains Mono", Menlo, monospace;
  font-size: .86em; background: {inline_code_bg}; padding: 2px 10px;
}}
footer {{ display: flex; justify-content: space-between; align-items: center; margin-top: 54px; }}
.byline {{ font-size: 28px; letter-spacing: 8px; color: {muted}; }}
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
    cover_html_with_style(
        title,
        subtitle,
        author,
        CardPaint::new(accent, CardStyle::Classic),
    )
}

/// 与 [`cover_html`] 相同，但允许指定配色参数。
pub fn cover_html_with_style(
    title: &str,
    subtitle: &str,
    author: &str,
    paint: CardPaint<'_>,
) -> String {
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
    let sub_css = format!(
        ".sub {{ font-size: 38px; color: {}; line-height: 1.5; margin-top: 40px; }}",
        palette(paint.style).sub
    );
    format!(
        "<!doctype html>\n<html lang=\"zh-CN\">\n<head>\n<meta charset=\"utf-8\">\n<style>\n{css}\n{sub_css}\n</style>\n</head>\n<body>\n<div class=\"card\">\n  <div class=\"frame\"></div>\n  <div class=\"kicker\"><span>知识卡片</span><span class=\"page\">{author}</span></div>\n  <h1>{title}</h1>\n  <div class=\"rule\"></div>\n  <main>{sub_html}</main>\n  <footer><span class=\"byline\">{author}</span><span class=\"stamp\">{stamp}</span></footer>\n</div>\n</body>\n</html>\n",
        css = css(paint.style, paint.accent, 40.0, title_px, false),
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
    inner_html_with_style(
        index,
        total,
        heading,
        body_md,
        author,
        CardPaint::new(accent, CardStyle::Classic),
    )
}

/// 与 [`inner_html`] 相同，但允许指定配色参数。
pub fn inner_html_with_style(
    index: usize,
    total: usize,
    heading: &str,
    body_md: &str,
    author: &str,
    paint: CardPaint<'_>,
) -> String {
    let fit = plan_inner(heading, body_md);
    let (body_px, head_px) = (fit.body_px, fit.head_px);
    let mut main = String::new();
    for block in parse_blocks(body_md) {
        match block {
            Block::Para(text) => main.push_str(&format!("<p>{}</p>", render_inline(&text))),
            Block::Code(lines) => {
                let body = escape(&lines.join("\n"));
                main.push_str(&format!("<pre>{body}</pre>"));
            }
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
        css = css(paint.style, paint.accent, body_px, head_px, false),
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

    /// 2026-12-15 的改动行变异测试在本文件前 9 个变异体上**全部 MISSED**，包括把整个
    /// `char_em` 换成常量 `1.0`。根因与 `docs/ENGINEERING_LESSONS_ZH.md` 同日「被调用不等于
    /// 被断言」同族：`MEASURED` 只喂纯中文句子，`0.55em` 那条分支和断行边界的几个操作数一次
    /// 都没被断言过——函数被调了、结果流进了 HTML，但没人断言它。下面每条注明它拦哪个改动。
    #[test]
    fn char_widths_and_break_units_are_asserted_not_just_called() {
        // 拦「char_em -> 1.0」整函数替换：ASCII 必须是 0.55em。
        assert!(approx(char_em('a'), 0.55), "ASCII 按 0.55em");
        assert!(approx(char_em('中'), 1.0), "汉字按 1.0em");
        assert!(approx(char_em('，'), 1.0), "全角标点按 1.0em");
        // 拦「(ch as u32) < 0x2E80」的 `-> ==` 与 `-> <=`：0x2E80 是 CJK 部首补充区的起点，
        // 前一格仍算窄字符。两个变异体都只在「恰好差一格」上现形。
        let below = char::from_u32(0x2E7F).expect("0x2E7F 是有效码点");
        let boundary = char::from_u32(0x2E80).expect("0x2E80 是有效码点");
        assert!(approx(char_em(below), 0.55), "0x2E7F 不算 CJK");
        assert!(approx(char_em(boundary), 1.0), "0x2E80 起算 CJK");

        // 拦「start != i -> start == i」：连续空白不得造出空单元。
        assert_eq!(
            break_units("甲  乙"),
            vec![
                Unit {
                    spaces: 0,
                    text: "甲"
                },
                Unit {
                    spaces: 2,
                    text: "乙"
                },
            ]
        );
        // 拦「start < text.len() -> start <= ...」：以断行标点结尾时不得留下空尾单元。
        assert_eq!(
            break_units("甲。"),
            vec![Unit {
                spaces: 0,
                text: "甲。"
            }]
        );
        assert_eq!(
            break_units("中文 english 混排"),
            vec![
                Unit {
                    spaces: 0,
                    text: "中文"
                },
                Unit {
                    spaces: 1,
                    text: "english"
                },
                Unit {
                    spaces: 1,
                    text: "混排"
                },
            ]
        );

        // 拦 LIST_WIDTH 的 `- -> +` 与 `- -> /`：44px 内缩来自 `li { padding-left: 44px }`。
        // 796/44 = 18.09em，所以 18 字一行、19 字硬切成两行；把内缩算反或算成除法都会挪动
        // 这一对边界。
        assert!(approx(LIST_WIDTH, 796.0), "840 - 44 = {LIST_WIDTH}");
        assert_eq!(wrapped_lines(&"字".repeat(18), LIST_WIDTH, 44.0), 1);
        assert_eq!(wrapped_lines(&"字".repeat(19), LIST_WIDTH, 44.0), 2);
    }

    /// `wrapped_lines` 里两个只有站过边界才分得清的判据：行首不得凭空多算一行，正好填满
    /// 一行不算溢出。改动行变异测试在这两处各留下一枚存活变异体（`>` 放宽成 `>=`、`+` 换成
    /// `-`），本文件的行数判据此前只在纯中文整段上锚过。
    #[test]
    fn wrapping_counts_no_extra_line_at_the_start_and_fits_an_exact_line() {
        // cap = 100/100 = 1em：三个汉字按容器硬切成 3 行。若行首也走「放不下就先换行」
        // 那一支（`cur > 0.0` 放宽成 `>=`），会得到 4 行。
        assert_eq!(wrapped_lines("甲乙丙", 100.0, 100.0), 3);
        // cap = 200/100 = 2em：「甲。」正好占满一行，「乙」只能起第二行。
        // 把 `cur + w` 写成 `cur - w` 就不触发换行，得到 1 行。
        assert_eq!(wrapped_lines("甲。乙", 200.0, 100.0), 2);
        // 恰好等于 cap 的单元不得被硬切支多算一行（`w > cap` 放宽成 `>=` 会变 2 行）。
        assert_eq!(wrapped_lines("甲乙", 200.0, 100.0), 1);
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
        // 图片在卡上只剩图注，不许留下孤零的 `!`。
        assert_eq!(
            render_inline("![修前的卡片](../assets/x/01.png)"),
            "修前的卡片"
        );
    }

    #[test]
    fn tables_fold_into_readable_items() {
        // 2026-12-15 的「摘要」卡在卡上是一锅管道符汤；表头与分隔线都不该上卡。
        let md = "| 项 | 内容 |\n| --- | --- |\n| 问题 | 慢 |\n| 修法 | 硬停 |\n\n收尾一句";
        let blocks = parse_blocks(md);
        assert_eq!(blocks.len(), 2, "{blocks:?}");
        assert_eq!(
            blocks[0],
            Block::Items(vec!["问题：慢".into(), "修法：硬停".into()])
        );
        assert_eq!(blocks[1], Block::Para("收尾一句".into()));
    }

    #[test]
    fn wide_tables_join_cells_and_a_lone_pipe_stays_prose() {
        // 三列以上没有「键：值」的语义，用斜杠连起来仍读得通。
        let rows: Vec<Vec<String>> = vec![vec!["a".into(), "b".into(), "c".into()]];
        assert_eq!(table_items(&rows), vec!["a / b / c".to_owned()]);
        // `| 单列 |` 是正文里的管道符号，不是表格。
        assert_eq!(table_cells("| 单列 |"), None);
        assert_eq!(table_cells("全是正文 | 带个竖线"), None);
        // 分隔线认得对齐冒号。
        assert!(is_table_separator(&[
            "---".into(),
            ":-:".into(),
            "---:".into()
        ]));
        assert!(!is_table_separator(&["---".into(), "内容".into()]));
    }

    #[test]
    fn two_tables_separated_by_prose_do_not_merge() {
        let md = "| a | 1 |\n\n中间一句\n\n| b | 2 |";
        let blocks = parse_blocks(md);
        assert_eq!(blocks.len(), 3, "{blocks:?}");
        assert_eq!(blocks[0], Block::Items(vec!["a：1".into()]));
        assert_eq!(blocks[2], Block::Items(vec!["b：2".into()]));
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
    fn style_names_parse_roundtrip_and_reject_unknown() {
        assert_eq!(style_names(), &["classic", "sunset", "ocean", "midnight"]);
        for name in style_names() {
            let parsed = CardStyle::parse(name).unwrap_or_else(|| panic!("{name}"));
            assert_eq!(parsed.name(), *name);
        }
        assert_eq!(CardStyle::parse("  SUNSET "), Some(CardStyle::Sunset));
        assert_eq!(CardStyle::parse("Midnight"), Some(CardStyle::Midnight));
        assert_eq!(CardStyle::parse("neon"), None);
        assert!(CardStyle::Classic.is_default());
        assert!(!CardStyle::Ocean.is_default());
    }

    #[test]
    fn classic_style_is_byte_identical_to_the_pre_style_default() {
        let cover = cover_html("标题", "副信息", "寻月阁", "#22C55E");
        assert_eq!(
            cover,
            cover_html_with_style(
                "标题",
                "副信息",
                "寻月阁",
                CardPaint::new("#22C55E", CardStyle::Classic)
            )
        );
        assert!(cover.contains("rgba(15,23,42,0.045) 1px"));
        assert!(cover.contains("opacity: .28"));
        assert!(cover.contains("color: #475569"));

        let inner = inner_html(2, 3, "标题", "正文", "寻月阁", "#2563EB");
        assert_eq!(
            inner,
            inner_html_with_style(
                2,
                3,
                "标题",
                "正文",
                "寻月阁",
                CardPaint::new("#2563EB", CardStyle::Classic)
            )
        );
    }

    #[test]
    fn gradient_styles_emit_their_own_surface_accent_and_ink() {
        for (style, page_bg, accent) in [
            (CardStyle::Sunset, "#fff7ed", "#c2410c"),
            (CardStyle::Ocean, "#f0f9ff", "#0f766e"),
            (CardStyle::Midnight, "#0b1120", "#22d3ee"),
        ] {
            assert_eq!(style_accent(style), Some(accent), "{style:?}");
            let html =
                cover_html_with_style("标题", "副信息", "寻月阁", CardPaint::new(accent, style));
            assert!(html.contains(page_bg), "{style:?} 缺底色 {page_bg}");
            assert!(html.contains("linear-gradient("), "{style:?} 缺渐变");
            assert!(html.contains(accent), "{style:?} 缺主色 {accent}");
            assert!(
                !html.contains("rgba(15,23,42,0.045) 1px"),
                "{style:?} 不该带 classic 网格"
            );
            assert!(
                !html.contains("#2563EB"),
                "{style:?} 不该混入被覆盖的 theme 主色"
            );
        }
        assert_eq!(style_accent(CardStyle::Classic), None);
        let midnight = inner_html_with_style(
            2,
            2,
            "标题",
            "正文",
            "寻月阁",
            CardPaint::new("#22d3ee", CardStyle::Midnight),
        );
        assert!(midnight.contains("color: #f8fafc"), "{midnight}");
        assert!(midnight.contains("rgba(248,250,252,.08)"), "{midnight}");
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

    /// 2026-12-15 的围栏探针：修前代码块逐行散成一叠不对齐的小灰块，` ```bash `
    /// 被当成一个词排成叫「bash」的 chip，` ``` ` 排成一个空块。修后整块进一个
    /// `<pre>`，标记本身不上卡。
    #[test]
    fn fenced_code_becomes_one_block_without_its_markers() {
        let md = "开头一句。\n\n```bash\nmoonpub cards probe.md --png\n```\n\n结论。";
        assert_eq!(
            parse_blocks(md),
            vec![
                Block::Para("开头一句。".into()),
                Block::Code(vec!["moonpub cards probe.md --png".into()]),
                Block::Para("结论。".into()),
            ],
        );
        let html = inner_html(2, 2, "标题", md, "A", "#000");
        assert_eq!(html.matches("<pre>").count(), 1, "{html}");
        assert!(!html.contains("```"), "围栏标记不许留在卡上:\n{html}");
        // 判据 1 对代码块同样成立：行与行靠 `white-space: pre-wrap`，不靠 `<br>`。
        assert!(!html.to_lowercase().contains("<br"), "{html}");
        assert!(html.contains("white-space: pre-wrap"), "{html}");
    }

    #[test]
    fn fence_markers_are_not_confused_with_prose_or_lists() {
        // 围栏里的 `- x` 是日志内容，不是项目符号；没闭合的围栏也要把代码留下。
        assert_eq!(
            parse_blocks("```text\n- 甲\n- 乙\n```"),
            vec![Block::Code(vec!["- 甲".into(), "- 乙".into()])],
        );
        assert_eq!(
            parse_blocks("```\n没闭合的一行"),
            vec![Block::Code(vec!["没闭合的一行".into()])],
        );
        // 单/双反引号与中文正文都不算围栏；`~~~` 算。
        assert!(!is_fence_marker("`单引号`"));
        assert!(!is_fence_marker("``` 是三个反引号的正文"));
        assert!(!is_fence_marker("---"));
        assert!(is_fence_marker("~~~"));
        assert!(is_fence_marker("```rs"));
        assert!(is_fence_marker("`````"), "五格围栏也是围栏");
    }

    /// 代码块的高度模型对着 Chrome 实测钉：两枚真值都来自 `src/bin/card-fit-lines.rs` 对
    /// `/tmp/fence-probe/probe{2,3}.cards/02.html` 的输出（2026-12-15，同一份 CSS）。
    /// `pre` 上下 padding 各 26px，行盒 26 × 1.55 = 40.3px：
    /// 4 行 = 213.19px，3 行各折一次共 6 行 = 293.78px。
    #[test]
    fn code_block_height_matches_the_measured_pre_box() {
        let four = parse_blocks(
            "```text\ncards generated\n  title:    围栏探针\n  accent:   #22C55E\n  cards:    2 (cover + 1 sections)\n```",
        );
        assert_eq!(four.len(), 1, "{four:?}");
        let h4 = content_height(&four, 44.0);
        assert!(
            (h4 - 213.19).abs() < 0.5,
            "Chrome 实测 pre 高 213.19px，模型算出 {h4}"
        );

        let wrapped = parse_blocks(
            "```text\nmoonpub xhs-package . --cards demo-cards.cards --out pkg --article demo-cards.md --tags 写作\n012345678901234567890123456789012345678901234567890123456789\n中文混排 english 一行里既有汉字也有 ASCII 字符的时候宽度怎么算\n```",
        );
        let h6 = content_height(&wrapped, 44.0);
        assert!(
            (h6 - 293.78).abs() < 0.5,
            "Chrome 实测 pre 高 293.78px（三行各折一次），模型算出 {h6}"
        );
        // 代码块不跟着正文字号阶梯缩：换一档正文号，它的高度不许变。
        assert_eq!(content_height(&four, 32.0), h4);
    }

    #[test]
    fn mono_wrapping_is_pinned_at_both_boundaries() {
        // 可用宽 774px / 26px = 29.77em：ASCII 按 0.62em 是 48 字一行，汉字按 1.0em 是 29 字。
        // 两侧都钉，只钉一边时 `>` 写成 `>=` 也能过。
        assert_eq!(
            wrapped_lines_with(&"a".repeat(48), CODE_TEXT_WIDTH, CODE_FONT, mono_em),
            1
        );
        assert_eq!(
            wrapped_lines_with(&"a".repeat(49), CODE_TEXT_WIDTH, CODE_FONT, mono_em),
            2
        );
        assert_eq!(
            wrapped_lines_with(&"字".repeat(29), CODE_TEXT_WIDTH, CODE_FONT, mono_em),
            1
        );
        assert_eq!(
            wrapped_lines_with(&"字".repeat(30), CODE_TEXT_WIDTH, CODE_FONT, mono_em),
            2
        );
        // 等宽与比例字体必须在 ASCII 上分道：同一串 49 个 ASCII，正文（0.55em）还装得下，
        // 代码（0.62em）已经要折——两者共用一个 `char_em` 就会把代码块判乐观。
        assert_eq!(wrapped_lines(&"a".repeat(49), TEXT_WIDTH, CODE_FONT), 1);
        assert!(approx(mono_em('a'), 0.62), "ASCII 等宽按 0.62em");
        assert!(approx(mono_em('字'), 1.0), "汉字按 1.0em");
    }

    #[test]
    fn dedent_keeps_relative_indent_inside_code() {
        // 只脱掉每行都有的那一截：终端输出的两格缩进是内容，不是排版噪声。
        assert_eq!(
            dedent_lines(&["  a".into(), "    b".into()]),
            vec!["a".to_string(), "  b".to_string()],
        );
        assert_eq!(
            dedent_lines(&["x".into(), "  y".into()]),
            vec!["x".to_string(), "  y".to_string()],
        );
        // 空行不参与取最小值，自己也不留空白。
        assert_eq!(
            dedent_lines(&["   ".into(), "  a".into()]),
            vec![String::new(), "a".to_string()],
        );
    }

    #[test]
    fn full_width_symbols_are_not_counted_as_ascii() {
        // 逐个字符实测（2026-12-15，`target/char-width.rs`，PingFang SC 44px）。
        // 箭头与几何图形是 1.000em，旧口径给它们 0.55em，一行「小时级 → 秒级」就差半行。
        for ch in ['→', '↑', '↓', '●', '■', '◆', '★'] {
            assert!(approx(char_em(ch), 1.0), "{ch} 实测 1.000em");
        }
        // 实测 0.76–0.82em 的那批也按整宽记：宁可悲观，不许假绿灯。
        for ch in ['–', '≈', '≤', '≥', '✓'] {
            assert!(approx(char_em(ch), 1.0), "{ch} 实测≥0.76em");
        }
        // 而开引号（0.537）、度数（0.331）、欧元（0.700）实测就是窄的，不许顺手抬到 1.0。
        for ch in ['“', '°', '€'] {
            assert!(
                approx(char_em(ch), 0.55),
                "{ch} 实测窄于 0.75em，未进整宽表"
            );
        }
        // 大写与数字比小写宽（a 0.559 / 0 0.600 / A 0.657）。
        assert!(approx(char_em('a'), 0.55), "小写 0.55em");
        assert!(approx(char_em('0'), 0.62), "数字 0.62em");
        assert!(approx(char_em('W'), 0.62), "大写 0.62em");
        // 整宽不是只改常量：44px 下一行容 19.09em，20 个箭头必须折。
        assert_eq!(wrapped_lines(&"→".repeat(19), TEXT_WIDTH, 44.0), 1);
        assert_eq!(wrapped_lines(&"→".repeat(20), TEXT_WIDTH, 44.0), 2);
    }

    /// 2026-12-14 的 26 个对账元素上，旧 `fit.py` 口径与现行模型恰好都是 0 不一致，
    /// 单靠 evidence 区分不出两个模型。这里补三组能把它们劈开的夹具：旧口径把
    /// `→`/`…` 与数字按 0.55em、空白不占宽，现行口径分别是 1.0 / 0.62 / 0.333em。
    #[test]
    fn current_model_disagrees_with_the_retired_fit_py_ruler() {
        // 旧：20 × 0.55 = 11em ≤ 19.09em → 1 行；现行：20 × 1.0 → 2 行。
        assert_eq!(wrapped_lines(&"→".repeat(20), TEXT_WIDTH, 44.0), 2);
        // 旧：31 × 0.55 = 17.05em → 1 行；现行：31 × 0.62 = 19.22em → 2 行。
        assert_eq!(wrapped_lines(&"0".repeat(31), TEXT_WIDTH, 44.0), 2);
        // cap = 1.2em：旧口径丢掉空格，a+b=1.1em 同处一行 → 2 行；
        // 现行口径空格占 0.333em，a+b+c 各占一行 → 3 行。
        assert_eq!(wrapped_lines("a b c", 120.0, 100.0), 3);
    }
}
