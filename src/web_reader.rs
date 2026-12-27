//! 公开网页文章的离线正文提取器（clean-room Rust 实现）。
//!
//! 只做本地 HTML 解析与启发式正文选择：不发请求、不执行脚本、不读浏览器登录态。
//! 启发式顺序是：解析轻量 DOM → 读 meta/标题/作者 → 去掉导航、侧栏、评论、
//! 隐藏节点等噪声 → 给正文容器打分 → 把选中节点渲染成段落文本。

const MAX_DEPTH: usize = 256;
const MAX_NODES: usize = 200_000;

const SKIP_BODY_TAGS: &[&str] = &[
    "head", "script", "style", "noscript", "template", "svg", "canvas", "iframe", "nav", "header",
    "footer", "aside", "form", "button", "select", "option", "textarea", "input", "link", "meta",
    "title", "base", "dialog", "menu", "video", "audio", "object", "embed",
];

const RAW_SKIP_TAGS: &[&str] = &["script", "style", "noscript"];

const VOID_TAGS: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source",
    "track", "wbr",
];

const CANDIDATE_TAGS: &[&str] = &["article", "main", "div", "section", "td"];

const POSITIVE_TOKENS: &[&str] = &[
    "article", "content", "post", "entry", "story", "main", "prose", "markdown", "blog", "text",
    "rich", "richtext", "正文",
];

const NEGATIVE_TOKENS: &[&str] = &[
    "comment",
    "comments",
    "respond",
    "reply",
    "disqus",
    "sidebar",
    "related",
    "recommend",
    "recommended",
    "share",
    "sharing",
    "social",
    "newsletter",
    "subscribe",
    "subscription",
    "advert",
    "advertisement",
    "ads",
    "ad",
    "sponsor",
    "sponsored",
    "promo",
    "promotion",
    "banner",
    "breadcrumb",
    "breadcrumbs",
    "footer",
    "menu",
    "nav",
    "navbar",
    "navigation",
    "toolbar",
    "popup",
    "modal",
    "cookie",
    "consent",
    "widget",
    "pagination",
    "pager",
    "tags",
    "tag",
    "meta",
    "byline",
    "bio",
    "actions",
    "controls",
    "search",
    "login",
    "signup",
    "rating",
    "ratings",
];

const NEGATIVE_CLASS_EXACT: &[&str] = &[
    "sr-only",
    "visually-hidden",
    "screen-reader-text",
    "skip-link",
    "hidden",
];

const SKIP_ROLES: &[&str] = &[
    "navigation",
    "banner",
    "contentinfo",
    "complementary",
    "dialog",
    "alert",
    "search",
];

/// 提取出的网页文章。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ExtractedArticle {
    pub(crate) title: String,
    pub(crate) body: String,
    pub(crate) author: String,
}

/// 从 HTML 字符串提取标题、作者与正文；只处理公开页面已返回的 HTML。
pub(crate) fn extract_article(html: &str) -> Result<ExtractedArticle, String> {
    let dom = parse_dom(html);
    if !dom
        .nodes
        .iter()
        .any(|node| matches!(node.kind, NodeKind::Element { .. }))
    {
        return Err("页面不是可解析的 HTML，无法提取正文".to_owned());
    }
    let title = extract_title(&dom);
    let author = extract_author(&dom);
    let (stats, noise) = compute_stats(&dom);
    let content = select_content(&dom, &stats, &noise);
    let mut out = String::new();
    render_node(&dom, content, &noise, &mut out, 0);
    let body = strip_leading_title(cleanup_body(&out), &title);
    if body.is_empty() {
        return Err("未找到文章正文 — 页面可能需要 JavaScript 渲染、登录或有访问限制".to_owned());
    }
    Ok(ExtractedArticle {
        title,
        body,
        author,
    })
}

#[derive(Debug)]
enum NodeKind {
    Document,
    Element {
        tag: String,
        attrs: Vec<(String, String)>,
    },
    Text(String),
}

#[derive(Debug)]
struct Node {
    kind: NodeKind,
    children: Vec<usize>,
    depth: usize,
}

#[derive(Debug)]
struct Dom {
    nodes: Vec<Node>,
}

enum Token {
    Open {
        tag: String,
        attrs: Vec<(String, String)>,
        self_closing: bool,
    },
    Close(String),
    Skip,
}

fn parse_dom(html: &str) -> Dom {
    let mut dom = Dom {
        nodes: vec![Node {
            kind: NodeKind::Document,
            children: Vec::new(),
            depth: 0,
        }],
    };
    let mut stack = vec![0usize];
    let mut pos = 0usize;
    while pos < html.len() && dom.nodes.len() < MAX_NODES {
        let Some(relative) = html[pos..].find('<') else {
            push_text(&mut dom, &stack, &html[pos..]);
            break;
        };
        let lt = pos + relative;
        if lt > pos {
            push_text(&mut dom, &stack, &html[pos..lt]);
        }
        let Some((token, next)) = parse_markup(html, lt) else {
            push_text(&mut dom, &stack, "<");
            pos = lt + 1;
            continue;
        };
        apply_token(&mut dom, &mut stack, token);
        pos = next;
    }
    dom
}

fn parse_markup(html: &str, lt: usize) -> Option<(Token, usize)> {
    let rest = &html[lt..];
    if rest.starts_with("<!--") {
        let end = html[lt + 4..]
            .find("-->")
            .map(|i| lt + 4 + i + 3)
            .unwrap_or(html.len());
        return Some((Token::Skip, end));
    }
    if rest.starts_with("<!") || rest.starts_with("<?") {
        let end = html[lt + 2..]
            .find('>')
            .map(|i| lt + 2 + i + 1)
            .unwrap_or(html.len());
        return Some((Token::Skip, end));
    }
    if rest.starts_with("</") {
        let end = find_tag_end(html, lt + 2)?;
        let name = tag_name(&html[lt + 2..end]);
        return Some((
            if name.is_empty() {
                Token::Skip
            } else {
                Token::Close(name)
            },
            end + 1,
        ));
    }
    let bytes = html.as_bytes();
    if lt + 1 >= bytes.len() || !bytes[lt + 1].is_ascii_alphabetic() {
        return None;
    }
    let end = find_tag_end(html, lt + 1)?;
    let mut inner = &html[lt + 1..end];
    let self_closing = inner.trim_end().ends_with('/');
    if self_closing {
        inner = inner.trim_end().trim_end_matches('/');
    }
    let name_end = tag_name_end(inner);
    let tag = inner[..name_end].to_ascii_lowercase();
    if tag.is_empty() {
        return Some((Token::Skip, end + 1));
    }
    if RAW_SKIP_TAGS.contains(&tag.as_str()) && !self_closing {
        return Some((Token::Skip, skip_raw_content(html, end + 1, &tag)));
    }
    let attrs = parse_attrs(&inner[name_end..]);
    Some((
        Token::Open {
            tag,
            attrs,
            self_closing,
        },
        end + 1,
    ))
}

fn find_tag_end(html: &str, start: usize) -> Option<usize> {
    let bytes = html.as_bytes();
    let mut i = start;
    let mut quote = 0u8;
    while i < bytes.len() {
        let b = bytes[i];
        if quote != 0 {
            if b == quote {
                quote = 0;
            }
        } else if b == b'"' || b == b'\'' {
            quote = b;
        } else if b == b'>' {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn tag_name(raw: &str) -> String {
    let end = tag_name_end(raw.trim_start());
    raw.trim_start()[..end].to_ascii_lowercase()
}

fn tag_name_end(raw: &str) -> usize {
    raw.bytes()
        .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b':' | b'_'))
        .count()
}

fn skip_raw_content(html: &str, start: usize, tag: &str) -> usize {
    let needle = format!("</{tag}");
    let bytes = html.as_bytes();
    let needle_bytes = needle.as_bytes();
    let mut i = start;
    while i + needle_bytes.len() <= bytes.len() {
        if ascii_ci_match(&bytes[i..i + needle_bytes.len()], needle_bytes) {
            return html[i..]
                .find('>')
                .map(|offset| i + offset + 1)
                .unwrap_or(html.len());
        }
        i += 1;
    }
    html.len()
}

fn ascii_ci_match(left: &[u8], right: &[u8]) -> bool {
    left.len() == right.len()
        && left
            .iter()
            .zip(right)
            .all(|(a, b)| a.eq_ignore_ascii_case(b))
}

fn parse_attrs(raw: &str) -> Vec<(String, String)> {
    let bytes = raw.as_bytes();
    let mut attrs = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b'/') {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let name_start = i;
        while i < bytes.len()
            && !bytes[i].is_ascii_whitespace()
            && bytes[i] != b'='
            && bytes[i] != b'/'
        {
            i += 1;
        }
        let name = raw[name_start..i].to_ascii_lowercase();
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let mut value = String::new();
        if i < bytes.len() && bytes[i] == b'=' {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            let (parsed, next) = parse_attr_value(raw, i);
            value = parsed;
            i = next;
        }
        if !name.is_empty() {
            attrs.push((name, decode_entities(&value)));
        } else if i < bytes.len() {
            i += 1;
        }
    }
    attrs
}

fn parse_attr_value(raw: &str, start: usize) -> (String, usize) {
    let bytes = raw.as_bytes();
    if start >= bytes.len() {
        return (String::new(), start);
    }
    let first = bytes[start];
    if first == b'"' || first == b'\'' {
        let mut i = start + 1;
        while i < bytes.len() && bytes[i] != first {
            i += 1;
        }
        let value = raw[start + 1..i].to_owned();
        return (value, (i + 1).min(bytes.len()));
    }
    let mut i = start;
    while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    (raw[start..i].to_owned(), i)
}

fn apply_token(dom: &mut Dom, stack: &mut Vec<usize>, token: Token) {
    match token {
        Token::Open {
            tag,
            attrs,
            self_closing,
        } => {
            if stack.len() >= MAX_DEPTH {
                return;
            }
            let parent = *stack.last().unwrap_or(&0);
            let depth = dom.nodes[parent].depth + 1;
            let idx = add_node(dom, parent, NodeKind::Element { tag, attrs }, depth);
            let tag = match &dom.nodes[idx].kind {
                NodeKind::Element { tag, .. } => tag.clone(),
                _ => return,
            };
            if !self_closing && !VOID_TAGS.contains(&tag.as_str()) {
                stack.push(idx);
            }
        }
        Token::Close(tag) => close_element(dom, stack, &tag),
        Token::Skip => {}
    }
}

fn add_node(dom: &mut Dom, parent: usize, kind: NodeKind, depth: usize) -> usize {
    let idx = dom.nodes.len();
    dom.nodes.push(Node {
        kind,
        children: Vec::new(),
        depth,
    });
    dom.nodes[parent].children.push(idx);
    idx
}

fn push_text(dom: &mut Dom, stack: &[usize], raw: &str) {
    let decoded = decode_entities(raw);
    if decoded.is_empty() {
        return;
    }
    let parent = *stack.last().unwrap_or(&0);
    let depth = dom.nodes[parent].depth + 1;
    if let Some(&last) = dom.nodes[parent].children.last()
        && let NodeKind::Text(existing) = &mut dom.nodes[last].kind
    {
        existing.push_str(&decoded);
        return;
    }
    add_node(dom, parent, NodeKind::Text(decoded), depth);
}

fn close_element(dom: &Dom, stack: &mut Vec<usize>, tag: &str) {
    for pos in (1..stack.len()).rev() {
        if let NodeKind::Element { tag: open, .. } = &dom.nodes[stack[pos]].kind
            && open == tag
        {
            stack.truncate(pos);
            return;
        }
    }
}

fn attr_value<'a>(attrs: &'a [(String, String)], key: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(key))
        .map(|(_, value)| value.as_str())
}

fn text_of(dom: &Dom, idx: usize) -> String {
    let mut raw = String::new();
    collect_text(dom, idx, &mut raw, 0);
    collapse_ws(&raw)
}

fn collect_text(dom: &Dom, idx: usize, out: &mut String, depth: usize) {
    if depth > MAX_DEPTH {
        return;
    }
    match &dom.nodes[idx].kind {
        NodeKind::Text(text) => out.push_str(text),
        _ => {
            for &child in &dom.nodes[idx].children {
                collect_text(dom, child, out, depth + 1);
            }
        }
    }
}

fn collapse_ws(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn find_first_tag(dom: &Dom, wanted: &str) -> Option<usize> {
    dom.nodes
        .iter()
        .position(|node| matches!(&node.kind, NodeKind::Element { tag, .. } if tag == wanted))
}

fn meta_contents(dom: &Dom, keys: &[&str]) -> Vec<String> {
    let mut values = Vec::new();
    for key in keys {
        for node in &dom.nodes {
            let NodeKind::Element { tag, attrs } = &node.kind else {
                continue;
            };
            if tag != "meta" {
                continue;
            }
            let name = attr_value(attrs, "property").or_else(|| attr_value(attrs, "name"));
            if !name.is_some_and(|value| value.eq_ignore_ascii_case(key)) {
                continue;
            }
            if let Some(content) = attr_value(attrs, "content") {
                let cleaned = collapse_ws(content);
                if !cleaned.is_empty() {
                    values.push(cleaned);
                }
            }
        }
    }
    values
}

fn extract_title(dom: &Dom) -> String {
    if let Some(title) = meta_contents(dom, &["og:title", "twitter:title"])
        .into_iter()
        .next()
    {
        return title;
    }
    for tag in ["title", "h1"] {
        if let Some(idx) = find_first_tag(dom, tag) {
            let text = text_of(dom, idx);
            if !text.is_empty() {
                return text;
            }
        }
    }
    String::new()
}

fn extract_author(dom: &Dom) -> String {
    let keys = [
        "author",
        "article:author",
        "og:article:author",
        "byl",
        "parsely-author",
        "dc.creator",
        "sailthru.author",
    ];
    for value in meta_contents(dom, &keys) {
        if !looks_like_url(&value) {
            return value;
        }
    }
    for (idx, node) in dom.nodes.iter().enumerate() {
        let NodeKind::Element { tag, attrs } = &node.kind else {
            continue;
        };
        if tag != "a" {
            continue;
        }
        let is_author = attr_value(attrs, "rel").is_some_and(|rel| {
            rel.split_whitespace()
                .any(|part| part.eq_ignore_ascii_case("author"))
        });
        if is_author {
            let text = text_of(dom, idx);
            if !text.is_empty() && !looks_like_url(&text) {
                return text;
            }
        }
    }
    String::new()
}

fn looks_like_url(text: &str) -> bool {
    let lower = text.trim_start().to_ascii_lowercase();
    lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("//")
        || lower.starts_with('/')
}

fn attr_tokens(attrs: &[(String, String)]) -> Vec<String> {
    let mut tokens = Vec::new();
    for (name, value) in attrs {
        if name != "class" && name != "id" {
            continue;
        }
        for chunk in value.split(|c: char| !c.is_alphanumeric()) {
            if !chunk.is_empty() {
                tokens.push(chunk.to_lowercase());
            }
        }
    }
    tokens
}

fn class_noise(value: &str) -> bool {
    for name in value.split_whitespace() {
        let lower = name.to_ascii_lowercase();
        if NEGATIVE_CLASS_EXACT.contains(&lower.as_str()) {
            return true;
        }
        let parts: Vec<&str> = lower
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|part| !part.is_empty())
            .collect();
        if parts
            .iter()
            .any(|part| matches!(*part, "has" | "with" | "without" | "no"))
        {
            continue;
        }
        if parts.iter().any(|part| NEGATIVE_TOKENS.contains(part)) {
            return true;
        }
    }
    false
}

fn style_hides(style: &str) -> bool {
    let compact: String = style
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_ascii_lowercase();
    compact.contains("display:none") || compact.contains("visibility:hidden")
}

fn is_noise_element(node: &Node) -> bool {
    let NodeKind::Element { tag, attrs } = &node.kind else {
        return false;
    };
    if tag == "body" || tag == "html" {
        return false;
    }
    if SKIP_BODY_TAGS.contains(&tag.as_str()) {
        return true;
    }
    if attrs.iter().any(|(name, _)| name == "hidden") {
        return true;
    }
    if attr_value(attrs, "aria-hidden").is_some_and(|v| v.trim().eq_ignore_ascii_case("true")) {
        return true;
    }
    if attr_value(attrs, "role")
        .is_some_and(|v| SKIP_ROLES.contains(&v.trim().to_ascii_lowercase().as_str()))
    {
        return true;
    }
    if attr_value(attrs, "style").is_some_and(style_hides) {
        return true;
    }
    attrs
        .iter()
        .any(|(name, value)| (name == "class" || name == "id") && class_noise(value))
}

#[derive(Debug, Clone, Copy, Default)]
struct Stats {
    text_len: usize,
    link_len: usize,
    p_count: usize,
    punct: usize,
}

fn count_visible_chars(text: &str) -> usize {
    text.chars().filter(|c| !c.is_whitespace()).count()
}

fn count_punct(text: &str) -> usize {
    text.chars()
        .filter(|c| {
            matches!(
                c,
                '。' | '！' | '？' | '；' | '：' | '，' | '、' | '.' | '!' | '?' | ';' | ':' | ','
            )
        })
        .count()
}

fn compute_stats(dom: &Dom) -> (Vec<Stats>, Vec<bool>) {
    let len = dom.nodes.len();
    let mut stats = vec![Stats::default(); len];
    let mut noise = vec![false; len];
    for idx in (0..len).rev() {
        let is_noise = is_noise_element(&dom.nodes[idx]);
        noise[idx] = is_noise;
        if is_noise {
            continue;
        }
        let mut current = match &dom.nodes[idx].kind {
            NodeKind::Text(text) => Stats {
                text_len: count_visible_chars(text),
                punct: count_punct(text),
                ..Stats::default()
            },
            NodeKind::Element { tag, .. } => {
                let mut base = Stats::default();
                if tag == "p" {
                    base.p_count = 1;
                }
                base
            }
            NodeKind::Document => Stats::default(),
        };
        for &child in &dom.nodes[idx].children {
            let child_stats = stats[child];
            current.text_len += child_stats.text_len;
            current.link_len += child_stats.link_len;
            current.p_count += child_stats.p_count;
            current.punct += child_stats.punct;
        }
        if matches!(&dom.nodes[idx].kind, NodeKind::Element { tag, .. } if tag == "a") {
            current.link_len = current.text_len;
        }
        stats[idx] = current;
    }
    (stats, noise)
}

fn is_candidate(node: &Node) -> bool {
    let NodeKind::Element { tag, attrs } = &node.kind else {
        return false;
    };
    if CANDIDATE_TAGS.contains(&tag.as_str()) {
        return true;
    }
    attr_value(attrs, "role").is_some_and(|role| {
        let lower = role.trim().to_ascii_lowercase();
        lower == "main" || lower == "article"
    })
}

fn semantic_bonus(node: &Node) -> (f64, usize) {
    let NodeKind::Element { tag, attrs } = &node.kind else {
        return (0.0, 0);
    };
    let tag_bonus: f64 = match tag.as_str() {
        "article" => 120.0,
        "main" => 80.0,
        "td" => 10.0,
        _ => 0.0,
    };
    let role_bonus: f64 = match attr_value(attrs, "role").map(|v| v.trim().to_ascii_lowercase()) {
        Some(role) if role == "article" => 100.0,
        Some(role) if role == "main" => 60.0,
        _ => 0.0,
    };
    let positive = attr_tokens(attrs)
        .iter()
        .filter(|token| POSITIVE_TOKENS.contains(&token.as_str()))
        .count();
    (tag_bonus.max(role_bonus), positive)
}

fn score_candidate(node: &Node, stats: Stats) -> f64 {
    if stats.text_len == 0 {
        return 0.0;
    }
    let (tag_bonus, positive) = semantic_bonus(node);
    let link_density = stats.link_len as f64 / stats.text_len as f64;
    stats.text_len as f64 * (1.0 - link_density * 0.85)
        + tag_bonus
        + positive as f64 * 60.0
        + stats.p_count as f64 * 25.0
        + stats.punct as f64 * 6.0
}

fn select_content(dom: &Dom, stats: &[Stats], noise: &[bool]) -> usize {
    let mut best: Option<(f64, usize)> = None;
    for (idx, node) in dom.nodes.iter().enumerate() {
        if noise[idx] || !is_candidate(node) {
            continue;
        }
        let score = score_candidate(node, stats[idx]);
        if score <= 0.0 {
            continue;
        }
        let replace = match best {
            None => true,
            Some((best_score, best_idx)) => {
                let higher = score > best_score + 0.01;
                let tied_deeper = (score - best_score).abs() <= 0.01
                    && dom.nodes[idx].depth > dom.nodes[best_idx].depth;
                higher || tied_deeper
            }
        };
        if replace {
            best = Some((score, idx));
        }
    }
    best.map(|(_, idx)| idx)
        .or_else(|| find_first_tag(dom, "body"))
        .unwrap_or(0)
}

fn is_block_tag(tag: &str) -> bool {
    matches!(
        tag,
        "p" | "div"
            | "section"
            | "article"
            | "main"
            | "blockquote"
            | "pre"
            | "ul"
            | "ol"
            | "li"
            | "table"
            | "tr"
            | "td"
            | "th"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "dt"
            | "dd"
            | "figcaption"
            | "address"
    )
}

fn trim_trailing_spaces(out: &mut String) {
    while out.ends_with(' ') || out.ends_with('\t') {
        out.pop();
    }
}

fn begin_block(out: &mut String, tag: &str) {
    trim_trailing_spaces(out);
    if out.is_empty() {
        return;
    }
    if tag == "li" {
        if !out.ends_with('\n') {
            out.push('\n');
        }
        return;
    }
    if !out.ends_with("\n\n") {
        if !out.ends_with('\n') {
            out.push('\n');
        }
        out.push('\n');
    }
}

fn end_block(out: &mut String, tag: &str) {
    trim_trailing_spaces(out);
    if out.is_empty() {
        return;
    }
    if tag == "li" {
        if !out.ends_with('\n') {
            out.push('\n');
        }
        return;
    }
    if !out.ends_with("\n\n") {
        if !out.ends_with('\n') {
            out.push('\n');
        }
        out.push('\n');
    }
}

fn push_collapsed(out: &mut String, text: &str) {
    for ch in text.chars() {
        if ch.is_whitespace() {
            if !out.is_empty() && !out.ends_with(' ') && !out.ends_with('\n') {
                out.push(' ');
            }
        } else {
            out.push(ch);
        }
    }
}

fn render_node(dom: &Dom, idx: usize, noise: &[bool], out: &mut String, depth: usize) {
    if depth > MAX_DEPTH || noise[idx] {
        return;
    }
    match &dom.nodes[idx].kind {
        NodeKind::Text(text) => push_collapsed(out, text),
        NodeKind::Document => {
            for &child in &dom.nodes[idx].children {
                render_node(dom, child, noise, out, depth + 1);
            }
        }
        NodeKind::Element { tag, .. } => {
            if tag == "br" {
                trim_trailing_spaces(out);
                out.push('\n');
                return;
            }
            if tag == "hr" {
                begin_block(out, "hr");
                return;
            }
            let block = is_block_tag(tag);
            if block {
                begin_block(out, tag);
            }
            if tag == "li" {
                out.push_str("- ");
            }
            for &child in &dom.nodes[idx].children {
                render_node(dom, child, noise, out, depth + 1);
            }
            if block {
                end_block(out, tag);
            }
        }
    }
}

fn cleanup_body(raw: &str) -> String {
    let mut out = String::new();
    let mut pending_blank = false;
    for raw_line in raw.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            if !out.is_empty() {
                pending_blank = true;
            }
            continue;
        }
        if !out.is_empty() {
            out.push('\n');
            if pending_blank {
                out.push('\n');
            }
        }
        out.push_str(line);
        pending_blank = false;
    }
    out
}

fn strip_leading_title(body: String, title: &str) -> String {
    let normalized_title = collapse_ws(title);
    if normalized_title.is_empty() {
        return body;
    }
    let first = body.lines().next().unwrap_or("").trim();
    let first_normalized = collapse_ws(first);
    if first_normalized == normalized_title
        || first_normalized.eq_ignore_ascii_case(&normalized_title)
    {
        return body
            .split_once('\n')
            .map(|(_, rest)| rest.trim_start().to_owned())
            .unwrap_or_default();
    }
    body
}

fn decode_entities(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        let decoded = after
            .find(';')
            .filter(|&end| end > 0 && end <= 12)
            .and_then(|end| decode_entity(&after[..end]).map(|ch| (ch, end)));
        if let Some((ch, end)) = decoded {
            out.push(ch);
            rest = &after[end + 1..];
        } else {
            out.push('&');
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

fn decode_entity(entity: &str) -> Option<char> {
    if let Some(hex) = entity
        .strip_prefix("#x")
        .or_else(|| entity.strip_prefix("#X"))
    {
        let value = u32::from_str_radix(hex, 16).ok()?;
        return char::from_u32(value);
    }
    if let Some(decimal) = entity.strip_prefix('#') {
        let value = decimal.parse::<u32>().ok()?;
        return char::from_u32(value);
    }
    let ch = match entity {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => ' ',
        "copy" => '©',
        "reg" => '®',
        "trade" => '™',
        "hellip" => '…',
        "mdash" => '—',
        "ndash" => '–',
        "laquo" => '«',
        "raquo" => '»',
        "ldquo" => '“',
        "rdquo" => '”',
        "lsquo" => '‘',
        "rsquo" => '’',
        "middot" => '·',
        "bull" => '•',
        "times" => '×',
        "divide" => '÷',
        "deg" => '°',
        "euro" => '€',
        "pound" => '£',
        "yen" => '¥',
        "cent" => '¢',
        "sect" => '§',
        "para" => '¶',
        "larr" => '←',
        "rarr" => '→',
        "uarr" => '↑',
        "darr" => '↓',
        "harr" => '↔',
        "emsp" => ' ',
        "ensp" => ' ',
        "thinsp" => ' ',
        "zwnj" => '\u{200c}',
        "zwj" => '\u{200d}',
        "shy" => '\u{00ad}',
        _ => return None,
    };
    Some(ch)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_article_and_strips_navigation_sidebar_comments_scripts() {
        let html = r#"<!doctype html>
        <html><head>
          <title>页面标题 - 站点名</title>
          <meta property="og:title" content="真实标题 &amp; 副题">
          <meta name="author" content="寻月隐君">
        </head><body>
          <header>站点导航头</header>
          <nav><a href="/">首页</a></nav>
          <main class="layout has-sidebar">
            <article class="post-content">
              <h1>真实标题 &amp; 副题</h1>
              <p>第一段 &amp; 内容。</p>
              <p>第二段&#33;</p>
              <div class="related-posts"><a href="/x">相关推荐</a></div>
            </article>
            <aside class="sidebar">侧栏广告</aside>
          </main>
          <section class="comments">评论区内容</section>
          <div class="share-buttons">分享按钮</div>
          <script>var bad = "<p>脚本里的假正文</p>";</script>
          <style>.x { color: red; }</style>
        </body></html>"#;
        let article = extract_article(html).unwrap();
        assert_eq!(article.title, "真实标题 & 副题");
        assert_eq!(article.author, "寻月隐君");
        assert!(
            article.body.starts_with("第一段 & 内容。"),
            "{}",
            article.body
        );
        assert!(article.body.contains("\n\n第二段!"), "{}", article.body);
        assert_eq!(
            article.body.matches("真实标题").count(),
            0,
            "{}",
            article.body
        );
        for noise in [
            "站点导航头",
            "首页",
            "相关推荐",
            "侧栏广告",
            "评论区内容",
            "分享按钮",
            "脚本里的假正文",
        ] {
            assert!(!article.body.contains(noise), "{noise} in {}", article.body);
        }
    }

    #[test]
    fn falls_back_to_title_tag_and_h1_and_rel_author() {
        let html = r#"<html><head><title>  Fallback   Title </title></head>
        <body><article><p>Body paragraph.</p></article>
        <a rel="nofollow author" href="/about">作者甲</a></body></html>"#;
        let article = extract_article(html).unwrap();
        assert_eq!(article.title, "Fallback Title");
        assert_eq!(article.author, "作者甲");
        assert_eq!(article.body, "Body paragraph.");
    }

    #[test]
    fn formats_breaks_lists_and_skips_hidden_nodes() {
        let html = r#"<article>
          <p>line<br>next</p>
          <ul><li>one</li><li>two</li></ul>
          <div style="display: none">secret-style</div>
          <span hidden>secret-attr</span>
          <p aria-hidden="true">secret-aria</p>
          <div class="sr-only">secret-sr</div>
        </article>"#;
        let article = extract_article(html).unwrap();
        assert!(article.body.contains("line\nnext"), "{}", article.body);
        assert!(article.body.contains("- one\n- two"), "{}", article.body);
        for noise in ["secret-style", "secret-attr", "secret-aria", "secret-sr"] {
            assert!(!article.body.contains(noise), "{noise} in {}", article.body);
        }
    }

    #[test]
    fn decodes_entities_once_and_keeps_unknown_literal() {
        assert_eq!(decode_entities("a &amp;lt; b"), "a &lt; b");
        assert_eq!(decode_entities("&#20013;&#x6587;"), "中文");
        assert_eq!(decode_entities("&nbsp;x&bogus;"), " x&bogus;");
        let html = r#"<meta property="og:title" content="A &amp; B"><article><p>&#25991;&#x5b57;</p></article>"#;
        let article = extract_article(html).unwrap();
        assert_eq!(article.title, "A & B");
        assert_eq!(article.body, "文字");
    }

    #[test]
    fn deep_nesting_and_malformed_tags_do_not_panic() {
        let mut html = String::new();
        for _ in 0..400 {
            html.push_str("<div>");
        }
        html.push_str("<p>deep text</p>");
        for _ in 0..400 {
            html.push_str("</div>");
        }
        let deep = extract_article(&html).unwrap();
        assert!(deep.body.contains("deep text"), "{}", deep.body);

        let malformed = extract_article("<article><p>hello <b>world</p></b></article>").unwrap();
        assert!(malformed.body.contains("hello world"), "{}", malformed.body);
    }

    #[test]
    fn rejects_non_html_and_empty_pages() {
        let err = extract_article("plain text without tags").unwrap_err();
        assert!(err.contains("HTML"), "{err}");
        let err = extract_article("<html><body><nav>menu</nav></body></html>").unwrap_err();
        assert!(err.contains("未找到文章正文"), "{err}");
    }

    #[test]
    fn keeps_leading_body_sentence_when_it_only_starts_like_title() {
        let body = strip_leading_title("标题党\n\n正文".to_owned(), "标题党");
        assert_eq!(body, "正文");
        let body = strip_leading_title("标题党其实很好\n\n正文".to_owned(), "标题党");
        assert_eq!(body, "标题党其实很好\n\n正文");
    }
}
