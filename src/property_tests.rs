//! 不变量测试：把「本该形式化证明的命题」写成对真实代码的属性测试。
//!
//! 为什么不用 proptest：项目零 dev-dependency，为三个不变量引入 proptest
//! （带 quick-error / rand / regex-syntax 等一串传递依赖）不划算。这里的
//! 生成器只有一个 xorshift64，种子写死，失败可复现。
//!
//! 这层测试和 Lean 证明是互补的，不是替代。
//!
//! Lean 证明（`verification/lean/BoundDigest.lean`）对**模型**给出任意输入的保证，
//! 但模型是手抄的，代码改了它不知道。这里的测试跑在**编译出来的真实代码**上，
//! 代码一改就红，但只覆盖到生成器能造出来的输入。两者叠起来才既「对所有输入
//! 成立」又「对真实代码成立」。

use crate::article::parse_frontmatter;
use crate::channels_publish::{
    DRAFT_LABELS, PUBLISH_LABELS, plan_publish_clicks as channels_plan_publish_clicks,
};
use crate::cover::COVER_EXTENSIONS;
use crate::html::{escape, escape_yaml_double_quoted};
use crate::render::cover_extension_from_url;
use crate::timefmt::{civil_from_days, civil_from_secs};
use crate::wechat::{DIGEST_MAX_UNITS, bound_digest, digest_units};
use crate::xhs::{
    MAX_IMAGES, MAX_TITLE_UNITS, PUBLISH_LABEL, SAVE_LABEL_MARKERS, note_plan_passes,
    parse_note_md, plan_publish_clicks, title_len, xhs_logged_in,
};
use crate::xhs_ledger::{Ledger, LedgerEntry, QUOTA_WINDOW_SECS, fingerprint};

/// 确定性 xorshift64：同样的种子跑出同样的用例，失败可原样复现。
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed | 1)
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % n as u64) as usize
    }
}

/// 字符池偏挑「会出事的」：星平面字符占 2 个 UTF-16 码元、空白会被折叠、
/// HTML 元字符要走转义、省略号本身是合法输入。
const POOL: [char; 15] = [
    'a', 'Z', '0', ' ', '\n', '\t', '中', '文', '，', '😀', '🚀', '&', '<', '>', '…',
];

fn random_text(rng: &mut Rng, max_chars: usize) -> String {
    let len = rng.below(max_chars + 1);
    (0..len).map(|_| POOL[rng.below(POOL.len())]).collect()
}

/// `bound_digest` 内部做的空白折叠，测试要复刻同一套口径来断言「前缀」。
fn normalized(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

// ---------------------------------------------------------------------------
// 不变量 1：摘要截断后永远不超过微信的 120 码元上限
// ---------------------------------------------------------------------------

/// 对应 Lean 定理 `boundDigest_units_le`，但跑在真实代码上。
///
/// 这条不变量以前只写在 `bound_digest` 的实现里靠读代码相信：超限的摘要
/// 会让 `push` 直接失败，而失败信息是微信返回的一句「摘要过长」，
/// 看不出是哪个环节截断错了。
#[test]
fn digest_never_exceeds_wechat_utf16_limit_under_random_input() {
    let mut rng = Rng::new(0x5EED_1234);
    for _ in 0..20_000 {
        // 上限拉到 400 字符，确保越过 120 这条线，同时混入大量 2 码元字符。
        let text = random_text(&mut rng, 400);
        let out = bound_digest(&text);
        let units = digest_units(&out);
        assert!(
            units <= DIGEST_MAX_UNITS,
            "bound_digest 超限: {units} > {DIGEST_MAX_UNITS}, input={text:?}, out={out:?}"
        );
    }
}

/// 边界值：正好 119 / 120 / 121 码元，以及用一个 2 码元字符跨越界线。
#[test]
fn digest_boundary_is_exact_at_120_units() {
    for units in [0, 1, 118, 119, 120, 121, 122, 240] {
        let text = "a".repeat(units);
        let out = bound_digest(&text);
        assert!(digest_units(&out) <= DIGEST_MAX_UNITS, "units={units}");
        if units <= DIGEST_MAX_UNITS {
            assert_eq!(out, text, "未超限的摘要必须原样保留，units={units}");
        } else {
            assert!(out.ends_with('…'), "超限必须加省略号，units={units}");
        }
    }

    // 118 个 ASCII 之后来一个星平面字符：119 装得下，再下一个就装不下。
    let astral = format!("{}😀", "a".repeat(118));
    assert_eq!(digest_units(&astral), 120, "前提：这个输入正好 120 码元");
    assert_eq!(bound_digest(&astral), astral, "120 是允许的，不该截断");

    let over = format!("{}😀b", "a".repeat(118));
    let out = bound_digest(&over);
    assert!(digest_units(&out) <= DIGEST_MAX_UNITS);
    assert!(out.ends_with('…'));
    // 截断不能把星平面字符劈成半个代理对。
    assert!(out.chars().all(|c| c.len_utf16() <= 2));
}

/// 截断只删尾巴，不插字、不重排：去掉末尾省略号后必须是原文（折叠空白后）的前缀。
#[test]
fn digest_truncation_only_cuts_the_tail() {
    let mut rng = Rng::new(0xC0FF_EE01);
    for _ in 0..20_000 {
        let text = random_text(&mut rng, 400);
        let out = bound_digest(&text);
        let body = out.strip_suffix('…').unwrap_or(&out);
        let base = normalized(&text);
        assert!(
            base.starts_with(body),
            "截断结果不是原文前缀: body={body:?}, normalized={base:?}"
        );
    }
}

/// 幂等：对已经处理过的摘要再处理一次，结果不变（重推草稿时会走两遍）。
#[test]
fn digest_bounding_is_idempotent() {
    let mut rng = Rng::new(0x1DE_A100);
    for _ in 0..5_000 {
        let text = random_text(&mut rng, 400);
        let once = bound_digest(&text);
        let twice = bound_digest(&once);
        assert_eq!(once, twice, "二次截断改变了结果, input={text:?}");
    }
}

// ---------------------------------------------------------------------------
// 不变量 2：日期换算与民用历互逆
// ---------------------------------------------------------------------------

/// Hinnant `days_from_civil`，`civil_from_days` 的逆运算。
///
/// 这里重写一遍而不是调库里现成的，是为了让「互逆」这条性质真的被检验：
/// 如果两边共用同一份实现，写错的地方会一起错，round-trip 测试就成了自证。
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn parse_civil(formatted: &str) -> (i64, i64, i64) {
    assert_eq!(formatted.len(), 10, "格式必须是 YYYY-MM-DD: {formatted:?}");
    let bytes = formatted.as_bytes();
    assert_eq!(bytes[4], b'-', "年与月之间必须是横线: {formatted:?}");
    assert_eq!(bytes[7], b'-', "月与日之间必须是横线: {formatted:?}");
    let year: i64 = formatted[0..4].parse().expect("年是四位数字");
    let month: i64 = formatted[5..7].parse().expect("月是两位数字");
    let day: i64 = formatted[8..10].parse().expect("日是两位数字");
    (year, month, day)
}

/// 完整 400 年格里历周期逐日 round-trip。
///
/// 146097 天正好覆盖闰年规则的全部组合：4 年一闰、100 年不闰、400 年又闰。
/// 从 1970 起算的这一轮里，2000 年是「400 年闰」、2100 年是「100 年不闰」，
/// 两个最容易写错的都被覆盖到。
#[test]
fn civil_days_round_trips_over_a_full_gregorian_cycle() {
    for days in 0..146_097i64 {
        let (y, m, d) = parse_civil(&civil_from_days(days));
        assert_eq!(
            days_from_civil(y, m, d),
            days,
            "round-trip 失败于 day={days}"
        );
    }
}

/// epoch 之前的负天数也要逐日 round-trip：`div_euclid` 写错成 `/` 就死在这里。
#[test]
fn civil_days_round_trips_before_the_epoch() {
    for days in -146_097..0i64 {
        let (y, m, d) = parse_civil(&civil_from_days(days));
        assert_eq!(
            days_from_civil(y, m, d),
            days,
            "round-trip 失败于 day={days}"
        );
    }
}

/// 每一年（0..9999）的首日与末日都要 round-trip，顺带守「补零」：
/// 1999-01-01 不能输出成 1999-1-1。
#[test]
fn civil_days_round_trips_on_every_year_boundary() {
    for year in 0..10_000i64 {
        for (month, day) in [(1, 1), (12, 31)] {
            let days = days_from_civil(year, month, day);
            let want = format!("{year:04}-{month:02}-{day:02}");
            assert_eq!(civil_from_days(days), want);
        }
    }
}

/// 严格单调：日期字符串的字典序必须与天数序一致。
///
/// 这条能抓到「格式宽度不齐」那类 bug —— 一旦某年输出成 5 位或带符号，
/// 字典序就断了，而 round-trip 测试发现不了（因为它只看单个值）。
#[test]
fn civil_days_string_order_matches_day_order() {
    let mut previous = civil_from_days(0);
    for days in 1..73_050i64 {
        let current = civil_from_days(days);
        assert!(
            current > previous,
            "字典序断裂: day={days} -> {current:?} 不大于 {previous:?}"
        );
        previous = current;
    }
}

/// 一天之内的任何一秒都必须落在同一天上，跨过零点才换日。
///
/// 这条专门守 `civil_from_secs` 的取整方向：写成 `/` 而不是 `div_euclid`
/// 时，epoch 之前的秒数会朝零截断，`1969-12-31T23:59:59Z` 被算成 1970-01-01。
/// 命题写成「秒 → 天」而不是照抄 `secs.div_euclid(86_400)`，否则测试和实现
/// 用同一份除法，写错的地方会一起错。
#[test]
fn civil_secs_keeps_every_second_of_a_day_on_that_day() {
    let mut rng = Rng::new(0x5EC5_0001);
    for _ in 0..20_000 {
        let day = rng.below(2_000_001) as i64 - 1_000_000;
        let offset = rng.below(86_400) as i64;
        let secs = day * 86_400 + offset;
        assert_eq!(
            civil_from_secs(secs),
            civil_from_days(day),
            "秒落在错的一天: secs={secs}, offset={offset}"
        );
    }
    // 边界：当天第一秒、最后一秒、下一秒。
    assert_eq!(civil_from_secs(-1), civil_from_days(-1));
    assert_eq!(civil_from_secs(-86_400), civil_from_days(-1));
    assert_eq!(civil_from_secs(-86_401), civil_from_days(-2));
    assert_eq!(civil_from_secs(86_399), civil_from_days(0));
    assert_eq!(civil_from_secs(86_400), civil_from_days(1));
}

// ---------------------------------------------------------------------------
// 不变量 3：HTML 转义不残留裸元字符，且可无损还原
// ---------------------------------------------------------------------------

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(index) = rest.find('&') {
        out.push_str(&rest[..index]);
        rest = &rest[index..];
        let (decoded, len) = if rest.starts_with("&amp;") {
            ('&', 5)
        } else if rest.starts_with("&lt;") {
            ('<', 4)
        } else if rest.starts_with("&gt;") {
            ('>', 4)
        } else if rest.starts_with("&quot;") {
            ('"', 6)
        } else if rest.starts_with("&#39;") {
            ('\'', 5)
        } else {
            ('&', 1)
        };
        out.push(decoded);
        rest = &rest[len..];
    }
    out.push_str(rest);
    out
}

/// 转义后的文本里不能再出现裸 `<` 或 `>`。
///
/// 这条是「正文里的尖括号不会变成标签」的形式化版本：公众号后台会原样接受
/// 我们推上去的 HTML，一旦有裸标签漏进去，轻则排版错乱，重则整段被吞。
#[test]
fn escape_leaves_no_bare_angle_bracket() {
    let mut rng = Rng::new(0xB00D_0001);
    for _ in 0..20_000 {
        let text = random_text(&mut rng, 80);
        let escaped = escape(&text);
        assert!(
            !escaped.contains('<') && !escaped.contains('>'),
            "转义后仍有裸尖括号: input={text:?}, out={escaped:?}"
        );
    }
}

/// 转义不丢信息：还原后与原串逐字节相等。
#[test]
fn escape_round_trips_through_unescape() {
    let mut rng = Rng::new(0xB00D_0002);
    for _ in 0..20_000 {
        let text = random_text(&mut rng, 80);
        assert_eq!(unescape(&escape(&text)), text, "还原失败: input={text:?}");
    }
}

// ---------------------------------------------------------------------------
// 不变量 4：小红书自动化纯逻辑（登录判据 / note 解析 / 合规门禁）
// ---------------------------------------------------------------------------
//
// 这个模块的失败模式是「外部契约会变」（页面改版、登录态失效），不是
// 「内部算错」，所以不值得上形式化验证（见 docs/FORMAL_VERIFICATION_ZH.md）。
// 但其中有几个纯函数有清晰的、可枚举的契约，用属性测试钉在真实代码上
// 是秒级回报：它们被误改时单测的固定样例可能碰巧覆盖不到，随机输入能。

/// 任意大小写的 login 路径片段都不能判为已登录。
///
/// 真机 probe 首跑踩过：登录页 URL 也含 creator.xiaohongshu.com，用「含域名」
/// 判成功会在没扫码时就误判登录完成、把游客 cookie 发出去被 401 打回。
/// 这里枚举 login 的大小写变体，把「域名 && 非 login」这半条判据钉死。
#[test]
fn xhs_login_path_variants_are_never_logged_in() {
    let variants = [
        "login",
        "Login",
        "LOGIN",
        "loGIn",
        "/login",
        "/LOGIN",
        "/login?x=1",
    ];
    for v in variants {
        let url = format!("https://creator.xiaohongshu.com/{v}");
        assert!(!xhs_logged_in(&url), "含 login 的路径不能判已登录: {url}");
    }
    // 同一前缀的正常页必须判已登录，保证判据没有过严到「全 false 蒙混过关」。
    for path in ["", "/", "publish/publish", "new/home", "publish/success"] {
        let url = format!("https://creator.xiaohongshu.com/{path}");
        assert!(xhs_logged_in(&url), "正常创作页应判已登录: {url}");
    }
    // 非创作者域名一律不算登录。
    for url in [
        "https://www.xiaohongshu.com/explore",
        "https://creator.xiaohongshu.evil.example/home",
        "about:blank",
    ] {
        assert!(
            !xhs_logged_in(url),
            "非创作者域名/伪装域名不能判已登录: {url}"
        );
    }
}

/// note.md 的图片行与话题标签行绝不漏进正文。
///
/// 图片走 CDP 单独上传、话题标签不上正文——一旦这两类行漏进正文，
/// 发出去就是一串 `![](...)` 和 `#tag` 原文。用随机组合的行序列钉死。
#[test]
fn xhs_note_body_never_contains_images_or_topic_tags() {
    let mut rng = Rng::new(0xA551_0001);
    for _ in 0..10_000 {
        let mut lines: Vec<String> = Vec::new();
        for _ in 0..(rng.below(8) + 1) {
            match rng.below(4) {
                0 => lines.push(format!(
                    "![{}](images/{:02}.jpg)",
                    random_text(&mut rng, 6),
                    rng.below(19)
                )),
                1 => lines.push(format!(
                    "#{}{}",
                    random_text(&mut rng, 3),
                    random_text(&mut rng, 3)
                )),
                _ => lines.push(random_text(&mut rng, 20)),
            }
        }
        let md = lines.join("\n");
        let (_, body) = parse_note_md(&md);
        let mut tag_lines = 0;
        for line in body.lines() {
            assert!(!line.starts_with("!["), "图片行漏进正文: {body:?}");
            // 话题必须保留（否则发出去没有话题入口），但只能出现在末尾那一行，
            // 且每个 token 都是 `#词`，不能夹进正文文字里。
            if line.starts_with('#') {
                tag_lines += 1;
                assert!(
                    line.split_whitespace().all(|t| t.starts_with('#')),
                    "话题行混进非话题文本: {line:?}"
                );
            }
        }
        assert!(tag_lines <= 1, "话题应合并成一行追加在末尾: {body:?}");
    }
}

/// 标题永远是第一个 `# ` 开头行，且不含 markdown 标记残留。
#[test]
fn xhs_note_title_is_first_heading_and_clean() {
    let mut rng = Rng::new(0xA551_0002);
    for _ in 0..10_000 {
        // 第一行用不含换行的可见字符，保证「第一个 # 行」的界面明确。
        let first = format!("标题{}", rng.below(1000));
        let rest: Vec<String> = (0..(rng.below(5) + 1))
            .map(|_| format!("# {}", random_text(&mut rng, 8).replace(['\n', '\r'], "")))
            .collect();
        let md = format!("# {first}\n{}", rest.join("\n"));
        let (title, _) = parse_note_md(&md);
        assert_eq!(title, first, "标题必须是第一个 # 行, md={md:?}");
        assert!(!title.starts_with("!["), "标题残留图片标记: {title:?}");
        assert!(!title.contains('*'), "标题残留加粗标记: {title:?}");
    }
}

/// 合规门禁的 soundness：判通过 ⇒ 逐篇校验、图片数、标题、正文长度全在限额内。
///
/// 反向（全在限额内 ⇒ 判通过）不成立也无需成立——files_ok 等文件系统判定
/// 在纯函数之外。这里只钉「不会放水」这一方向，正是 assay 所说的 floor。
#[test]
fn xhs_gate_pass_implies_all_limits_hold() {
    let mut rng = Rng::new(0xA551_0003);
    for _ in 0..20_000 {
        let check = rng.below(2) == 0;
        let images = rng.below(22); // 0..21，覆盖 18 上限两侧
        let title = random_text(&mut rng, 26); // 可能超过标题预算
        let body = random_text(&mut rng, 1_020); // 可能超过 1000 字符
        if note_plan_passes(check, images, &title, &body) {
            assert!(check, "check 未通过却被判通过");
            assert!((1..=MAX_IMAGES).contains(&images), "图片数越界: {images}");
            // 标题用平台尺子（ASCII 记 0.5 字）量，不是 chars().count()。
            let tl = title_len(&title);
            assert!(
                (1..=MAX_TITLE_UNITS).contains(&tl),
                "标题长度越界: {tl} 字（{} 个字符）",
                title.chars().count()
            );
            let bl = body.chars().count();
            assert!((1..=1000).contains(&bl), "正文长度越界: {bl}");
        }
    }
}

/// 门禁边界精确：刚好在限额上判通过，任一维越界一档就判不通过。
/// 单靠 soundness 抓不到「阈值被放宽到 19 图 / 21 字」这种改法。
#[test]
fn xhs_gate_boundaries_are_exact() {
    // 标题按平台预算（20 字）卡：20 个汉字正好用满，21 个必须拒。
    let good_title = "月".repeat(MAX_TITLE_UNITS);
    let good_body = "文".repeat(1000);
    assert_eq!(title_len(&good_title), MAX_TITLE_UNITS);
    assert!(note_plan_passes(true, 1, &good_title, &good_body));
    assert!(note_plan_passes(true, MAX_IMAGES, &good_title, &good_body));
    assert!(!note_plan_passes(false, 1, &good_title, &good_body));
    assert!(!note_plan_passes(true, 0, &good_title, &good_body));
    assert!(!note_plan_passes(
        true,
        MAX_IMAGES + 1,
        &good_title,
        &good_body
    ));
    // 半角字符记 0.5 字：40 个字母 = 20 字（放行），41 个 = 21 字（拒）。
    assert!(note_plan_passes(true, 1, &"a".repeat(40), &good_body));
    assert!(!note_plan_passes(true, 1, &"a".repeat(41), &good_body));
    assert!(!note_plan_passes(
        true,
        1,
        &"月".repeat(MAX_TITLE_UNITS + 1),
        &good_body
    ));
    assert!(!note_plan_passes(true, 1, "", &good_body));
    assert!(!note_plan_passes(true, 1, &good_title, &"文".repeat(1001)));
    assert!(!note_plan_passes(true, 1, &good_title, ""));
}

// ---------------------------------------------------------------------------
// 不变量：小红书正文里绝不出现连续空行
// ---------------------------------------------------------------------------

/// 正文永远不含连续空行，也不含空行/首尾空白。
///
/// 这条对应真实故障：把 `\n` 当文本塞进编辑器会弹「不支持连续空行输入」，
/// 而输入侧（`human_type` 用真回车）只是第二道闸——**第一道闸在解析**，
/// 空行必须在 `parse_note_md` 就断掉，否则真回车敲出来的照样是连续空行。
///
/// 写这条测试时抓到一个真实漏洞：只由 `*` 组成的行（`**` 这类写空的加粗
/// 标记）通过了「非空行」检查，却在 `trim_matches('*')` 之后变成空串，
/// `join("\n")` 于是造出 `\n\n`。随机行序列能稳定命中它，肉眼审代码没有。
#[test]
fn xhs_body_never_has_consecutive_blank_lines() {
    let mut rng = Rng::new(0xA551_0005);
    for _ in 0..10_000 {
        let mut lines: Vec<String> = Vec::new();
        for _ in 0..(rng.below(10) + 1) {
            let no_break = |rng: &mut Rng, n: usize| random_text(rng, n).replace(['\n', '\r'], "");
            lines.push(match rng.below(7) {
                0 => String::new(),                            // 真空行
                1 => "   \t".to_owned(),                       // 纯空白行
                2 => "*".repeat(rng.below(4) + 1),             // 纯星号行（`**` 这类）
                3 => format!("**{}**", no_break(&mut rng, 6)), // 加粗行
                4 => format!("![x](images/{:02}.jpg)", rng.below(20)),
                5 => format!("#{}", no_break(&mut rng, 4)), // 话题行
                _ => random_text(&mut rng, 12),
            });
        }
        let md = lines.join("\n");
        let (_, body) = parse_note_md(&md);
        assert!(
            !body.contains("\n\n"),
            "正文出现连续空行（编辑器会弹「不支持连续空行输入」）: md={md:?} body={body:?}"
        );
        for line in body.lines() {
            assert!(!line.trim().is_empty(), "正文出现空行: md={md:?}");
            assert_eq!(line, line.trim(), "行首尾残留空白: {line:?}");
        }
    }
}

// ---------------------------------------------------------------------------
// 不变量：发布选点绝不落在「暂存离开」或被遮挡的位置
// ---------------------------------------------------------------------------

/// 随机命中检测网格下，选点计划永远满足三条：
/// 1. 选中的点都在宿主内（被遮挡的点绝不被点）；
/// 2. 选中的点文案都不含「暂存/草稿/保存」（点它就是存草稿）；
/// 3. `verified` 的点文案含「发布」且不是宿主本身（空壳宿主的拼接文本不算）；
/// 4. 有确定点就只点一下；全部被遮挡时必须给出空计划并报出遮挡者。
///
/// 这组性质把 `invariants.toml` id=11/12 的两条红线从「单测举例」升级成
/// 「对任意构造的命中网格都成立」——单测只能覆盖我想到的布局，
/// 平台换个宽度、多个元素就换了一套坐标。
#[test]
fn xhs_click_plan_never_picks_save_or_covered_points() {
    let mut rng = Rng::new(0xA551_0006);
    for _ in 0..5_000 {
        let n = rng.below(6) + 1;
        let mut points = Vec::new();
        let mut labels: Vec<String> = Vec::new();
        let mut flags: Vec<(bool, bool)> = Vec::new();
        for i in 0..n {
            let label = match rng.below(5) {
                0 => PUBLISH_LABEL.to_owned(),
                1 => "暂存离开".to_owned(),
                2 => SAVE_LABEL_MARKERS[rng.below(SAVE_LABEL_MARKERS.len())].to_owned(),
                3 => String::new(),
                _ => "发布笔记".to_owned(),
            };
            let inside = rng.below(4) != 0; // 约 1/4 被遮挡
            let is_host = rng.below(3) == 0;
            flags.push((inside, is_host));
            labels.push(label.clone());
            points.push(serde_json::json!({
                "rx": 0.50 + 0.05 * i as f64,
                "x": 1_000.0 + i as f64,
                "y": 10.0,
                "inside": inside,
                "is_host": is_host,
                "hit": {"tag": "span", "text": label},
            }));
        }
        let probe =
            serde_json::json!({"x": 0.0, "y": 0.0, "w": 100.0, "h": 40.0, "points": points});
        let (plan, blocker) = plan_publish_clicks(&probe);
        for c in &plan {
            let i = (c.x - 1_000.0) as usize;
            assert!(i < labels.len(), "选中点无法映射回采样点: {}", c.x);
            assert!(flags[i].0, "选中了被遮挡的点: {:?}", labels[i]);
            assert!(
                !SAVE_LABEL_MARKERS.iter().any(|m| labels[i].contains(m)),
                "选中了暂存/草稿按钮: {:?}",
                labels[i]
            );
            if c.verified {
                assert!(
                    labels[i].contains(PUBLISH_LABEL),
                    "verified 点的文案不含「发布」: {:?}",
                    labels[i]
                );
                assert!(!flags[i].1, "空壳宿主本身不能标为确定点");
            }
        }
        if plan.iter().any(|c| c.verified) {
            assert_eq!(plan.len(), 1, "拿到确定点后只应点一下: {plan:?}");
        }
        if flags.iter().all(|(inside, _)| !inside) {
            assert!(plan.is_empty(), "全被遮挡却给出点击计划: {plan:?}");
            assert!(blocker.is_some(), "全被遮挡却没报出遮挡者");
        }
    }
}

/// 视频号发表按钮安全闸：任意命中网格都绝不点「存草稿 / 保存 / 暂存」，
/// 拿到确定点（verified）时只点一下，全被遮挡时一定给出点击计划之外的原因。
/// 与 xhs 同型——视频号多了「发表动态 / 发表视频」文案，草稿口径一致。
#[test]
fn channels_click_plan_never_picks_draft_or_covered_points() {
    let mut rng = Rng::new(0xC4A8_EE15);
    for _ in 0..5_000 {
        let n = rng.below(6) + 1;
        let mut points = Vec::new();
        let mut labels: Vec<String> = Vec::new();
        let mut flags: Vec<(bool, bool)> = Vec::new();
        for i in 0..n {
            let label = match rng.below(5) {
                0 => PUBLISH_LABELS[rng.below(PUBLISH_LABELS.len())].to_owned(),
                1 => "暂存离开".to_owned(),
                2 => DRAFT_LABELS[rng.below(DRAFT_LABELS.len())].to_owned(),
                3 => String::new(),
                _ => "发表动态".to_owned(),
            };
            let inside = rng.below(4) != 0;
            let is_host = rng.below(3) == 0;
            flags.push((inside, is_host));
            labels.push(label.clone());
            points.push(serde_json::json!({
                "rx": 0.50 + 0.05 * i as f64,
                "x": 1_000.0 + i as f64,
                "y": 10.0,
                "inside": inside,
                "is_host": is_host,
                "hit": {"tag": "span", "text": label},
            }));
        }
        let probe = serde_json::json!({"points": points});
        let (plan, blocker) = channels_plan_publish_clicks(&probe);
        for c in &plan {
            let i = (c.x - 1_000.0) as usize;
            assert!(i < labels.len(), "选中点无法映射回采样点: {}", c.x);
            assert!(flags[i].0, "选中了被遮挡的点: {:?}", labels[i]);
            assert!(
                !DRAFT_LABELS.iter().any(|m| labels[i].contains(m)),
                "选中了存草稿/保存按钮: {:?}",
                labels[i]
            );
            if c.verified {
                assert!(
                    PUBLISH_LABELS.iter().any(|p| labels[i].contains(p)),
                    "verified 点文案不含发表: {:?}",
                    labels[i]
                );
                // 宿主自身只有文案精确等于发表标签才可 verified——防「存草稿发表」
                // 这类拼接文案被当成纯发表。普通子元素允许 contains（可能含图标）。
                if flags[i].1 {
                    assert!(
                        PUBLISH_LABELS.iter().any(|p| labels[i] == *p),
                        "宿主拼接文案不能标为确定点: {:?}",
                        labels[i]
                    );
                }
            }
        }
        if plan.iter().any(|c| c.verified) {
            assert_eq!(plan.len(), 1, "确定点只应点一下: {plan:?}");
        }
        if flags.iter().all(|(inside, _)| !inside) {
            assert!(plan.is_empty(), "全被遮挡却给出点击计划: {plan:?}");
            assert!(blocker.is_some(), "全被遮挡却没报出遮挡者");
        }
    }
}

/// 台账的两条硬性质（发布幂等的唯一防线）：
///
/// 1. **拒绝必须有证据**：没被记过的指纹，只能因「24 小时额度用完」被拦；
///    绝不能凭空拒发一条全新的内容——那会让真正该发的笔记永远发不出去。
/// 2. **记过就永远拦**：同一指纹记一次之后再判定，无论时间过去多久、额度是否
///    还剩，都必须报 `already_published`。这是「脚本跑两遍不会重复发」的形式化说法。
#[test]
fn xhs_ledger_only_blocks_what_it_recorded() {
    let mut rng = Rng::new(0xA551_0007);
    for _ in 0..2_000 {
        let cap = rng.below(4) + 1; // 1..=4
        let now = 1_700_000_000 + rng.below(1_000_000) as i64;
        let n = rng.below(8);
        let mut ledger = Ledger::default();
        let mut recorded: Vec<String> = Vec::new();
        for i in 0..n {
            let fp = format!("fp-{i}");
            // 时间跨度覆盖窗口内外：一半落在窗口内、一半落在窗口外。
            let at = now - rng.below(2 * QUOTA_WINDOW_SECS as usize) as i64;
            ledger.record(LedgerEntry {
                fingerprint: fp.clone(),
                source_fingerprint: None,
                note: format!("note-{i:02}"),
                title: "标题".to_owned(),
                url: "https://creator.xiaohongshu.com/publish/success".to_owned(),
                at,
            });
            recorded.push(fp);
        }

        // 未记录过的指纹：只允许因额度被拦；一旦放行，额度必然还没用完。
        let probe = format!("fp-{n}");
        match ledger.decide(&probe, None, now, cap) {
            Some(reason) => {
                assert_eq!(
                    reason.code(),
                    "daily_cap",
                    "没记过的内容不能以别的理由被拒: {reason:?}"
                );
                assert!(reason.text().contains("过去 24 小时"), "{}", reason.text());
            }
            None => assert!(
                ledger.recent_count(now) < cap,
                "窗口内已有 {} 篇、上限 {cap}，却放行了新内容",
                ledger.recent_count(now)
            ),
        }

        // 记过的指纹：无条件被拦，且理由必须说清「这条发过了」。
        for fp in &recorded {
            let reason = ledger
                .decide(fp, None, now, cap)
                .unwrap_or_else(|| panic!("记过的指纹 {fp} 必须被拦"));
            assert_eq!(reason.code(), "already_published", "{reason:?}");
            assert!(reason.text().contains("不重发"), "{}", reason.text());
        }

        // 记录后立刻再判定：同指纹必拦（发完这一秒又跑一遍的主场景）。
        ledger.record(LedgerEntry {
            fingerprint: probe.clone(),
            source_fingerprint: None,
            note: "note-fresh".to_owned(),
            title: "标题".to_owned(),
            url: "https://creator.xiaohongshu.com/publish/success".to_owned(),
            at: now,
        });
        assert!(
            ledger.decide(&probe, None, now, cap).is_some(),
            "刚发布的指纹必须立刻被拦"
        );
    }
}

/// 源指纹去重的硬性质：同一份源素材重新分批/改文案后内容指纹全新，
/// 只要源指纹被记过就必须报 `already_published_from_source`；
/// 没记过的源和内容一样，只能因额度被拦，不能凭空拒发。
#[test]
fn xhs_ledger_source_fingerprint_blocks_repackaged_notes() {
    let mut rng = Rng::new(0xA551_0008);
    for _ in 0..2_000 {
        let cap = rng.below(4) + 1;
        let now = 1_700_000_000 + rng.below(1_000_000) as i64;
        let n = rng.below(8);
        let mut ledger = Ledger::default();
        let mut recorded_sources: Vec<String> = Vec::new();
        for i in 0..n {
            // 一半条目带源指纹、一半是老条目（None）。
            let source = (rng.below(2) == 0).then(|| format!("src-{i}"));
            let at = now - rng.below(2 * QUOTA_WINDOW_SECS as usize) as i64;
            if let Some(s) = &source {
                recorded_sources.push(s.clone());
            }
            ledger.record(LedgerEntry {
                fingerprint: format!("fp-{i}"),
                source_fingerprint: source,
                note: format!("note-{i:02}"),
                title: "标题".to_owned(),
                url: "https://creator.xiaohongshu.com/publish/success".to_owned(),
                at,
            });
        }

        let probe_fp = format!("fp-fresh-{n}");

        // 没记过的源（含空串）：只能因额度被拦。
        for fresh_source in [None, Some(""), Some("src-never-seen")] {
            match ledger.decide(&probe_fp, fresh_source, now, cap) {
                Some(reason) => {
                    assert_eq!(reason.code(), "daily_cap", "{reason:?}");
                }
                None => assert!(ledger.recent_count(now) < cap),
            }
        }

        // 记过的源：换一个全新的内容指纹也必须被拦，理由是源级重复。
        for s in &recorded_sources {
            let reason = ledger
                .decide(&probe_fp, Some(s), now, cap)
                .unwrap_or_else(|| panic!("记过的源 {s} 必须被拦"));
            assert_eq!(reason.code(), "already_published_from_source", "{reason:?}");
        }
    }
}

// ---------------------------------------------------------------------------
// 不变量：远程封面 URL 的扩展名只来自 path，且永远落在白名单内
// ---------------------------------------------------------------------------

/// 历史 bug（`76cba14` / `760a3f6`）：对整个 URL 取最后一个点，
/// `?token=a.b` 会把 `.b` 当扩展名、`?v=1.2` 会把 PNG 字节标成 `.2`，拼进
/// 临时文件名后写出目录或上传格式错。这条以前只有 5 个列举式单测守着，
/// 这里改成对任意 query/fragment 注入都不成立反例。
const QUERY_TRICKS: [&str; 9] = [
    "?v=1.2",
    "?token=a.b",
    "?x=.png",
    "#section.jpeg",
    "?file=cover.png&v=2",
    "?a.b=c.jpg",
    "#/deep/path.webp",
    "?q=a?b.c",
    "",
];

fn random_cover_path(rng: &mut Rng) -> String {
    let host = ["img.example.com", "x.cn/pics", "a.b/c/d"][rng.below(3)];
    let name: String = (0..rng.below(8) + 1)
        .map(|_| POOL[rng.below(POOL.len())])
        .collect();
    let ext = ["png", "jpg", "jpeg", "webp", "b", "1.2", ""][rng.below(7)];
    let dot = if ext.is_empty() { "" } else { "." };
    format!("https://{host}/{name}{dot}{ext}")
}

/// 性质 1（白名单封闭 + 安全片段）：任意 URL 的结果都必须属于
/// `COVER_EXTENSIONS`，且不能含路径分隔符或点——它会被直接拼进临时文件名。
#[test]
fn cover_extension_is_always_whitelisted_and_path_safe() {
    let mut rng = Rng::new(0x4C0_7E57);
    for _ in 0..20_000 {
        let url = random_cover_path(&mut rng);
        let ext = cover_extension_from_url(&url);
        assert!(
            COVER_EXTENSIONS.contains(&ext),
            "扩展名不在白名单: {ext:?}, url={url:?}"
        );
        assert!(
            !ext.is_empty()
                && !ext.contains('/')
                && !ext.contains('\\')
                && !ext.contains('?')
                && !ext.contains('#')
                && !ext.contains('.'),
            "扩展名不是安全文件名片段: {ext:?}, url={url:?}"
        );
    }
}

/// 性质 2（query/fragment 不改变结论）：给同一个 path 追加任意查询串或锚点，
/// 结果必须和不带时一致。这正是历史 bug 的形态——把 `?` 后的点当扩展名。
#[test]
fn cover_extension_ignores_query_and_fragment_under_random_injection() {
    let mut rng = Rng::new(0xBEEF_0C0D);
    for _ in 0..20_000 {
        let path = random_cover_path(&mut rng);
        let base = cover_extension_from_url(&path);
        let injection = QUERY_TRICKS[rng.below(QUERY_TRICKS.len())];
        let with = format!("{path}{injection}");
        let got = cover_extension_from_url(&with);
        assert_eq!(
            got, base,
            "query/fragment 改变了扩展名: base={path:?}->{base:?}, with={with:?}->{got:?}"
        );
    }
}

/// 可视自测（防恒真空壳）：函数若被改成「永远返回 jpg」，上面两条性质都过。
/// 这条保证每个白名单拼写都被真正识别，且不安全的拼写回落 jpg。
#[test]
fn cover_extension_recognizes_each_whitelisted_spelling() {
    for ext in COVER_EXTENSIONS {
        let url = format!("https://img.example.com/photo.{ext}");
        assert_eq!(cover_extension_from_url(&url), ext, "白名单拼写必须被识别");
        let with_query = format!("{url}?token=a.b#frag.jpeg");
        assert_eq!(
            cover_extension_from_url(&with_query),
            ext,
            "加了 query 后仍须识别白名单拼写"
        );
    }
    assert_eq!(
        cover_extension_from_url("https://img.example.com/photo.webp"),
        "jpg",
        "白名单外的拼写回落 jpg"
    );
}

// ---------------------------------------------------------------------------
// 不变量：写进双引号 frontmatter 的值，读回来必须等价（换行归一为空格）
// ---------------------------------------------------------------------------

/// 写侧 `escape_yaml_double_quoted` 与读侧 `article::parse_yaml_scalar` 是一对契约。
/// 历史上写侧有三份拷贝、其中两份漏了换行折叠，标题里的 `\nstatus: published`
/// 会在 frontmatter 里注入第二个键。这里对任意文本断言：
///   1. 写出来的 frontmatter 里只有一行 title（没被换行劈开）；
///   2. 读回来的标题 == 原文把 `\r\n` 折成空格后的结果。
#[test]
fn yaml_frontmatter_round_trips_without_key_injection() {
    let mut rng = Rng::new(0x1A5_0A5C);
    for _ in 0..20_000 {
        let raw = random_text(&mut rng, 40);
        let md = format!(
            "---\ntitle: \"{}\"\n---\n正文\n",
            escape_yaml_double_quoted(&raw)
        );
        let fm = parse_frontmatter(&md);
        // 写侧把换行折成空格，读侧应当拿回同样的归一化结果。
        let expected = raw.replace(['\r', '\n'], " ");
        assert_eq!(
            fm.title.as_deref(),
            Some(expected.as_str()),
            "frontmatter 往返不一致: raw={raw:?}, md={md:?}, got={:?}",
            fm.title
        );
        // 没有多出来的键：title 行只有一条，正文没被注入。
        assert_eq!(
            md.lines().filter(|l| l.starts_with("title:")).count(),
            1,
            "标题注入了额外的 title 行: {md:?}"
        );
    }
}

/// 归属守卫（5S「同一条规则一个权威定义」）：源码里不许再出现私有副本。
/// 这条是可机械化的——不靠人记得「别再复制一份」。
#[test]
fn yaml_escaping_has_one_authoritative_definition() {
    let root = env!("CARGO_MANIFEST_DIR");
    let src = std::path::Path::new(root).join("src");
    let mut found = Vec::new();
    let mut walk = vec![src.clone()];
    while let Some(dir) = walk.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk.push(path);
            } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                let text = std::fs::read_to_string(&path).unwrap();
                // 只看真正的定义行（行首可有空白），不把注释里提到的名字算进去。
                let has_def = text.lines().any(|line| {
                    let trimmed = line.trim_start();
                    !trimmed.starts_with("//") && trimmed.starts_with("fn yaml_escape(")
                });
                if has_def {
                    found.push(path.display().to_string());
                }
            }
        }
    }
    assert!(
        found.is_empty(),
        "出现私有 yaml_escape 副本，转义规则会再次漂移: {found:?}"
    );
}

// ---------------------------------------------------------------------------
// 不变量：小红书内容指纹必须把字段边界算进去
// ---------------------------------------------------------------------------

/// `fingerprint` 的输入是 `(标题, 正文, [(图片名, 字节数)])`。长度前缀唯一的存在
/// 理由就是让字段边界进入哈希：没有它，`("ab","c")` 与 `("a","bc")` 拼起来字节
/// 相同，会撞成同一个指纹——改过标题的笔记被当成同一条，或者该拦的被放过去。
///
/// `xhs_ledger.rs` 里只有两个固定样例守着这条（一个边界反例 + 五条固定变异）。
/// 这里对随机输入专门枚举「在字段之间搬运字符」这类**字节总量不变、只有边界变**
/// 的变异：样例覆盖不到，因为得先凑出两侧拼接后字节相同才撞得上。
#[test]
fn xhs_fingerprint_separates_field_boundaries() {
    /// 第 `k` 个字符的起始字节下标；`k == chars().count()` 时返回串尾。
    fn byte_at(s: &str, k: usize) -> usize {
        s.char_indices()
            .map(|(i, _)| i)
            .chain(std::iter::once(s.len()))
            .nth(k)
            .unwrap_or(s.len())
    }

    let mut rng = Rng::new(0xF1C0_0001);
    for _ in 0..20_000 {
        let title = random_text(&mut rng, 12);
        let body = random_text(&mut rng, 40);
        let count = rng.below(5);
        let images: Vec<(String, u64)> = (0..count)
            .map(|i| (format!("{i:02}.jpg"), rng.below(4_000_000) as u64))
            .collect();
        let base = fingerprint(&title, &body, &images);

        // 同样的输入必须算出同样的指纹，否则台账去重形同虚设。
        assert_eq!(base, fingerprint(&title, &body, &images), "指纹必须确定");

        // 标题尾部搬进正文开头：字节总量不变，只有边界变了。
        if !title.is_empty() {
            let cut = byte_at(&title, rng.below(title.chars().count() + 1));
            let (head, tail) = title.split_at(cut);
            let moved_title = head.to_owned();
            let moved_body = format!("{tail}{body}");
            if moved_title != title || moved_body != body {
                assert_ne!(
                    base,
                    fingerprint(&moved_title, &moved_body, &images),
                    "标题/正文边界不可区分: title={title:?} body={body:?} cut={cut}"
                );
            }
        }

        // 正文头部搬进标题末尾：同样是只挪边界。
        if !body.is_empty() {
            let cut = byte_at(&body, rng.below(body.chars().count() + 1));
            let (head, tail) = body.split_at(cut);
            let moved_title = format!("{title}{head}");
            let moved_body = tail.to_owned();
            if moved_title != title || moved_body != body {
                assert_ne!(
                    base,
                    fingerprint(&moved_title, &moved_body, &images),
                    "正文/标题边界不可区分: title={title:?} body={body:?} cut={cut}"
                );
            }
        }

        // 标题尾部搬进第一张图的文件名：跨「文本字段 / 图片字段」的边界。
        if !title.is_empty() && !images.is_empty() {
            let cut = byte_at(&title, rng.below(title.chars().count() + 1));
            let (head, tail) = title.split_at(cut);
            let moved_title = head.to_owned();
            let mut moved_images = images.clone();
            moved_images[0].0 = format!("{tail}{}", images[0].0);
            if moved_title != title || moved_images != images {
                assert_ne!(
                    base,
                    fingerprint(&moved_title, &body, &moved_images),
                    "标题/图片名边界不可区分: title={title:?} images={images:?} cut={cut}"
                );
            }
        }

        // 图片顺序必须影响指纹：顺序变了就是另一份内容。
        if images.len() >= 2 {
            let i = rng.below(images.len());
            let mut j = rng.below(images.len());
            if i == j {
                j = (i + 1) % images.len();
            }
            let mut moved_images = images.clone();
            moved_images.swap(i, j);
            if moved_images != images {
                assert_ne!(
                    base,
                    fingerprint(&title, &body, &moved_images),
                    "图片顺序不可区分: {images:?} 交换 {i}<->{j}"
                );
            }
        }

        // 张数变化：多一张、少一张都必须变。
        let mut more = images.clone();
        more.push(("99.jpg".to_owned(), 1));
        assert_ne!(
            base,
            fingerprint(&title, &body, &more),
            "多一张图必须变: {images:?}"
        );
        if !images.is_empty() {
            let mut less = images.clone();
            less.pop();
            assert_ne!(
                base,
                fingerprint(&title, &body, &less),
                "少一张图必须变: {images:?}"
            );
        }

        // 图被重新压缩（字节数变）必须变——这正是台账能挡住「重新打包」的依据。
        if !images.is_empty() {
            let mut moved_images = images.clone();
            moved_images[0].1 = moved_images[0].1.wrapping_add(1);
            assert_ne!(
                base,
                fingerprint(&title, &body, &moved_images),
                "图片字节数变化必须变: {images:?}"
            );
        }

        // 标题多一个字符（含多字节）必须变。
        let longer = format!("{title}尾");
        assert_ne!(
            base,
            fingerprint(&longer, &body, &images),
            "标题多一个字必须变: {title:?}"
        );
    }
}
