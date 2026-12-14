//! 竖版知识卡片的 HTML 模板：`cards --png` 的排版层。
//!
//! 纯字符串变换——不碰文件系统、不起浏览器、不联网，所以可以完整单测。截图由
//! `cover::capture_html_png` 负责，调用方拿到的是「这段 HTML 该以多大画布截」。
//!
//! 三条判据来自 2026-12-14 手写八张卡片、返工三轮的教训，全部写成断言：
//! 1. **绝不输出 `<br>`**：当年 `lingkechaci<br />.com`、`down.mptext<br />.top`
//!    是我自己硬写的断点，不是浏览器折行，看上去像域名打错了；
//! 2. **字号由内容长度决定**，不由当天的心情决定（那三轮就是把 31px 手动改成 29px）；
//! 3. **放不下要明说**：溢出返回 `true` 让调用方警告，而不是悄悄裁掉最后几行——
//!    截图被裁掉的文字在 900px 缩略图里根本看不出来，只会在发布之后被发现。

use crate::html::escape;

/// 小红书 3:4 竖版画布。
pub const CARD_WIDTH: u32 = 1080;
pub const CARD_HEIGHT: u32 = 1440;

/// 文本区宽高（px）：画布减去 56px 内框，再留页眉与页脚。
const TEXT_WIDTH: f64 = 840.0;
const TEXT_HEIGHT: f64 = 980.0;
const LINE_HEIGHT: f64 = 1.6;

/// 正文字号候选，从大到小。选「放得下的最大号」。
const BODY_FONTS: [f64; 4] = [44.0, 40.0, 36.0, 32.0];
/// 封面主标题字号候选（行数由高度决定，与正文同一套算法）。
const TITLE_FONTS: [f64; 4] = [92.0, 80.0, 68.0, 58.0];

/// 一行能放几个字符。CJK 字宽≈字号，ASCII 约 0.55 字号；按 0.62 折中，
/// 中英混排时偏保守（宁可提前降字号，也不要算出「放得下」却被浏览器折行）。
fn chars_per_line(font: f64) -> usize {
    (TEXT_WIDTH / (font * 0.62)).floor().max(1.0) as usize
}

/// 某个字号下整块文本区能放多少字符。
fn capacity(font: f64) -> usize {
    let lines = (TEXT_HEIGHT / (font * LINE_HEIGHT)).floor().max(1.0) as usize;
    chars_per_line(font) * lines
}

/// 按内容长度挑字号：返回（字号, 是否仍然溢出）。
///
/// 溢出位是真话：最小的号也装不下时必须让调用方知道，模板不会自动缩到不可读，
/// 也不会截断。长段落该由人切小标题，而不是由工具假装解决了。
fn fit_font(chars: usize, fonts: &[f64; 4]) -> (f64, bool) {
    // 标点、换行不进字数，但会占位；这里按字符数估算，留出 8% 余量。
    let need = chars + chars / 12;
    for &font in fonts {
        if capacity(font) >= need {
            return (font, false);
        }
    }
    // 候选表定长，最后一档由类型保证存在，不需要 `unwrap_or` 兜一个不可能的空表。
    let [_, _, _, smallest] = *fonts;
    // 上面的循环已经用同一个谓词试过包括最小档在内的四档，走到这里必然是装不下：
    // 溢出位恒真。曾写作 `capacity(smallest) < need`，那是一句没有输入能让它有区别的
    // 重复计算，变异测试里 `<`→`<=` 因此静静存活（2026-12-14 实测 88 个变异体时暴露）。
    (smallest, true)
}

/// 正文字号与溢出标记。
pub fn body_font(chars: usize) -> (f64, bool) {
    fit_font(chars, &BODY_FONTS)
}

/// 封面主标题字号与溢出标记。
pub fn title_font(chars: usize) -> (f64, bool) {
    fit_font(chars, &TITLE_FONTS)
}

/// 一张卡片渲染出来的画布尺寸，供截图与 `--json` 回执共用。
pub const fn canvas() -> (u32, u32) {
    (CARD_WIDTH, CARD_HEIGHT)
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
/// 在卡片里已由章节标题承载，掉进正文的 `###` 会被降级成粗体行。
fn parse_blocks(md: &str) -> Vec<Block> {
    let mut blocks: Vec<Block> = Vec::new();
    for raw in md.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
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

/// 块内容里参与排版的有效字符数（标签、标记不算）。
fn body_chars(md: &str) -> usize {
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
    let (title_px, _) = title_font(title.chars().count());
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
    let chars = body_chars(body_md);
    let (body_px, _) = body_font(chars);
    let (head_px, _) = title_font(heading.chars().count());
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

/// 内容是否超出最小字号的承载能力（溢出必须警告，不能悄悄裁字）。
pub fn overflows(md: &str) -> bool {
    let (font, overflow) = body_font(body_chars(md));
    overflow && font <= BODY_FONTS[BODY_FONTS.len() - 1]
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

    #[test]
    fn font_shrinks_as_the_content_grows() {
        // 判据 2：字号是内容长度的函数，不是人当天调的数。
        let (short, _) = body_font(40);
        let (long, _) = body_font(420);
        assert!(short > long, "内容变长必须降号: {short} vs {long}");
        assert_eq!(short, BODY_FONTS[0]);
        // 单调：更长的内容永远不会拿到更大的字号。
        let sizes: Vec<f64> = (0..600usize).step_by(20).map(|n| body_font(n).0).collect();
        for pair in sizes.windows(2) {
            assert!(pair[0] >= pair[1], "字号随长度非递增: {sizes:?}");
        }
    }

    #[test]
    fn overflow_is_reported_instead_of_silently_clipped() {
        // 判据 3：最小字号也装不下时必须报警。
        assert!(overflows(&"字".repeat(4000)), "超长内容必须报溢出");
        assert!(!overflows("一小段正文。"));
        let (font, flagged) = body_font(4000);
        assert_eq!(font, BODY_FONTS[BODY_FONTS.len() - 1]);
        assert!(flagged);
    }

    #[test]
    fn body_font_boundaries_are_hand_computed_literals() {
        // 期望值是人按 TEXT_WIDTH=840 / TEXT_HEIGHT=980 / LINE_HEIGHT=1.6 手算出来的
        // 字面量，不是从被测常量推出来的：推出来的断言在常量被改小时照样绿（自指）。
        // capacity(44)=30*13=390, (40)=33*15=495, (36)=37*17=629, (32)=42*19=798;
        // need(n) = n + n/12。
        assert_eq!(
            body_font(360),
            (44.0, false),
            "need=390 正好等于 capacity(44)"
        );
        assert_eq!(body_font(361), (40.0, false), "need=391 起降到 40");
        assert_eq!(body_font(457), (40.0, false), "need=495 是 40 的上沿");
        assert_eq!(body_font(458), (36.0, false), "need=496 起降到 36");
        assert_eq!(body_font(581), (36.0, false), "need=629 是 36 的上沿");
        assert_eq!(body_font(582), (32.0, false), "need=630 起降到最小号");
        assert_eq!(body_font(737), (32.0, false), "need=798 正好装得下");
        assert_eq!(body_font(738), (32.0, true), "need=799 起报溢出");
    }

    #[test]
    fn title_font_has_its_own_ladder_and_is_actually_used() {
        // 封面标题走另一套字号（92/80/68/58）。这条以前一个测试都没有，
        // 于是「整个函数换成 (1.0, false)」这种变异体可以静静活着。
        // capacity(92)=14*6=84, (80)=16*7=112, (68)=19*9=171, (58)=23*10=230。
        assert_eq!(title_font(10), (92.0, false));
        assert_eq!(
            title_font(78),
            (92.0, false),
            "need=84 正好等于 capacity(92)"
        );
        assert_eq!(title_font(79), (80.0, false), "need=85 起降到 80");
        assert_eq!(title_font(104), (80.0, false), "need=112 是 80 的上沿");
        assert_eq!(title_font(105), (68.0, false), "need=113 起降到 68");
        assert_eq!(title_font(158), (68.0, false), "need=171 是 68 的上沿");
        assert_eq!(title_font(159), (58.0, false), "need=172 起降到 58");
        assert_eq!(title_font(213), (58.0, false), "need=230 正好装得下");
        assert_eq!(title_font(214), (58.0, true), "need=231 起报溢出");
        // 同一个输入上，标题阶梯必须比正文阶梯大——换错表要能被发现。
        assert!(title_font(600).0 > body_font(600).0);
    }

    #[test]
    fn overflows_is_false_when_the_smallest_font_still_fits() {
        // `overflow && font <= smallest` 里的 `&&` 换成 `||` 后，凡是落到最小号的
        // 内容都会被报成溢出，`cards --png` 会对一篇本来排得下的文章直接报错。
        let fits = "字".repeat(600); // body_chars=600 -> need=650 <= capacity(32)=798
        assert_eq!(body_font(600), (32.0, false));
        assert!(!overflows(&fits), "600 字在 32px 下装得下，不许报溢出");
        assert!(overflows(&"字".repeat(738)), "738 字起才该报溢出");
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
