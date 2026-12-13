//! Article footer — configurable via `[footer]` section in moonpub.toml.
//! If no `[footer]` section or `enabled = false`, no footer is rendered.

use std::fs;

use crate::theme::Theme;
use base64::Engine;

/// All fields are optional. Empty strings are silently skipped.
/// Set `enabled = true` to render the footer; default is disabled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FooterConfig {
    pub enabled: bool,
    pub variant: String,
    pub title: String,
    pub description: String,
    pub rules: String,
    pub qrcode: String,
    pub qrcode_note: String,
    pub follow_image: String,
    pub follow_text: String,
    pub divider: String,
    // Brand card — optional. Left empty means no brand card is rendered, so no
    // personal branding is ever hardcoded into the binary.
    pub brand_name: String,
    pub brand_avatar: String,
    pub brand_bio: String,
}

impl FooterConfig {
    pub fn from_config(enabled: bool, qrcode_path: &str) -> Self {
        Self {
            enabled,
            variant: default_variant(),
            qrcode: qrcode_path.to_owned(),
            ..Default::default()
        }
    }
}

fn default_variant() -> String {
    "community".to_owned()
}

fn local_to_data_uri(path: &str) -> Option<String> {
    let data = fs::read(path).ok()?;
    let mime = if path.to_lowercase().ends_with(".png") {
        "image/png"
    } else if path.to_lowercase().ends_with(".gif") {
        "image/gif"
    } else {
        "image/jpeg"
    };
    let b64 = base64::engine::general_purpose::STANDARD.encode(&data);
    Some(format!("data:{mime};base64,{b64}"))
}

impl Default for FooterConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            variant: default_variant(),
            title: String::new(),
            description: String::new(),
            rules: String::new(),
            qrcode: String::new(),
            qrcode_note: String::new(),
            follow_image: String::new(),
            follow_text: String::new(),
            divider: String::new(),
            brand_name: String::new(),
            brand_avatar: String::new(),
            brand_bio: String::new(),
        }
    }
}

/// Escape text bound for HTML output. Brand copy comes from user config, so it
/// must not be able to inject markup into the rendered article.
fn html_escape(s: &str) -> String {
    crate::html::escape(s)
}

/// 多行文案进 HTML 文本节点：**先转义文本、再把换行换成 `<br>`**。
///
/// 顺序是关键：配置里的 `<` / `&` 必须先变成字符引用，`<br>` 才能由我们自己
/// 安全地插入。反过来先替换换行再转义，会把 `<br>` 也转义成 `&lt;br&gt;`；
/// 只替换换行不转义（旧写法）则会让配置里的一句 `<script>` 变成真标签。
fn escaped_multiline(s: &str) -> String {
    html_escape(s).replace('\n', "<br>\n")
}

pub fn render_footer(cfg: &FooterConfig, theme: &Theme) -> String {
    if !cfg.enabled {
        return String::new();
    }

    let muted = theme.text_muted;
    let accent = theme.accent;

    let mut html =
        "<section style=\"margin-top:3em;padding-top:2em;border-top:1px solid #e8e8e8;\">\n\n"
            .to_string();

    let minimal = cfg.variant == "minimal";

    // Brand card — rendered only when configured under `[footer]`.
    // 微信编辑器会剥掉 flex 布局（flex:1;min-width:0 丢失后文字列塌缩，
    // 名称被挤成竖排两行），品牌卡片必须用 table 布局；卡片内不再重复
    // 名称行（标题和简介里已有）。
    if !minimal && !cfg.brand_name.is_empty() {
        let name = html_escape(&cfg.brand_name);
        // avatar 进 src 属性：先按原始 URL 判协议（防 javascript:），再转义
        // （防引号截断）。顺序不能反——先转义会改变协议头、让过滤失效。
        let avatar = html_escape(crate::html::safe_destination(&cfg.brand_avatar));
        let bio = html_escape(&cfg.brand_bio);
        html.push_str(&format!(
            "<p style=\"margin:0.6em 0;color:#2c2c2c;font-size:15px;text-align:center;font-weight:bold;\">关于「{name}」</p>\n\n"
        ));
        html.push_str("<table border=\"0\" cellspacing=\"0\" cellpadding=\"0\" style=\"width:100%;border-collapse:collapse;border:none;margin:1em 0;background:#f7f8fa;border-radius:8px;\"><tr>\n");
        if !avatar.is_empty() {
            html.push_str(
                "<td style=\"width:56px;padding:16px 12px 16px 16px;vertical-align:middle;border:none;\">\n",
            );
            html.push_str(&format!(
                "<img src=\"{avatar}\" style=\"width:56px;height:56px;border-radius:50%;display:block;\" alt=\"{name}\">\n"
            ));
            html.push_str("</td>\n");
        }
        html.push_str(
            "<td style=\"padding:16px 16px 16px 0;vertical-align:middle;border:none;\">\n",
        );
        html.push_str(&format!(
            "<p style=\"margin:0;font-size:13px;color:#888;line-height:1.6;\">{bio}</p>\n"
        ));
        html.push_str("</td>\n</tr></table>\n\n");
    }

    // Divider
    if !minimal && !cfg.divider.is_empty() {
        html.push_str(&format!(
            "<p style=\"margin:1em 0;color:{muted};font-size:15px;text-align:center;\">{}</p>\n\n",
            html_escape(&cfg.divider)
        ));
    }

    let show_group_section = !minimal
        && (!cfg.title.is_empty()
            || !cfg.description.is_empty()
            || !cfg.rules.is_empty()
            || !cfg.qrcode_note.is_empty()
            || !cfg.qrcode.is_empty());

    // Title
    if show_group_section && !cfg.title.is_empty() {
        html.push_str(&format!(
            "<p style=\"margin:0.6em 0;color:{accent};font-size:15px;text-align:center;font-weight:bold;\">{}</p>\n\n",
            html_escape(&cfg.title)
        ));
    }

    // Description
    if show_group_section && !cfg.description.is_empty() {
        html.push_str(&format!(
            "<p style=\"margin:0.6em 0;color:{muted};font-size:14px;text-align:center;line-height:1.8;\">{}</p>\n\n",
            escaped_multiline(&cfg.description)
        ));
    }

    // Rules
    if show_group_section && !cfg.rules.is_empty() {
        html.push_str(&format!(
            "<p style=\"margin:1em 0 0.4em;color:{muted};font-size:13px;text-align:left;line-height:1.8;\">{}</p>\n\n",
            escaped_multiline(&cfg.rules)
        ));
    }

    // QR code note — when a QR code is present but no note is configured, use a
    // sensible default so the user knows why the QR code is there.
    let has_qr = !cfg.qrcode.is_empty();
    let has_note = !cfg.qrcode_note.is_empty();
    if show_group_section && (has_qr || has_note) {
        let note = if cfg.qrcode_note.is_empty() {
            "请先关注我的微信公众号"
        } else {
            &cfg.qrcode_note
        };
        html.push_str(&format!(
            "<p style=\"margin:1.2em 0 0.6em;color:{muted};font-size:13px;text-align:center;\">{}</p>\n\n",
            escaped_multiline(note)
        ));
    }

    // QR code image
    if !minimal {
        let qr_url = if cfg.qrcode.is_empty() {
            String::new()
        } else if cfg.qrcode.starts_with("http://") || cfg.qrcode.starts_with("https://") {
            // 进 src 属性：协议过滤 + 转义（引号截断）。qrcode 来自
            // frontmatter，不是可信配置。
            html_escape(crate::html::safe_destination(&cfg.qrcode))
        } else {
            // Local file path — convert to data URI to avoid upload dependency.
            // data URI 里的 base64 不过 safe_destination（会被误伤成 #），
            // 但同样要防配置路径里的引号截断属性。
            html_escape(&local_to_data_uri(&cfg.qrcode).unwrap_or_default())
        };
        // Skip the img entirely when there is nothing to show — an empty
        // src renders as a broken image in the WeChat editor.
        if !qr_url.is_empty() {
            html.push_str(&format!(
                "<p style=\"text-align:center;margin:1.5em 0 0.8em;\"><img src=\"{qr_url}\" style=\"display:block;margin:0 auto;max-width:80%;width:240px;height:auto;\" alt=\"群二维码\"></p>\n\n",
            ));
        }
    }

    // Follow image
    if !cfg.follow_image.is_empty() {
        let follow_url = if cfg.follow_image.starts_with("http://")
            || cfg.follow_image.starts_with("https://")
        {
            html_escape(crate::html::safe_destination(&cfg.follow_image))
        } else {
            // Local file path — convert to data URI so it renders in the
            // WeChat editor (bare relative paths are stripped upstream).
            // data URI 的 base64 不过 safe_destination，只防引号截断。
            html_escape(&local_to_data_uri(&cfg.follow_image).unwrap_or_default())
        };
        if !follow_url.is_empty() {
            html.push_str(&format!(
                "<p style=\"text-align:center;margin:1.5em 0 0.8em;\"><img src=\"{follow_url}\" style=\"max-width:100%;\" alt=\"关注\"></p>\n\n",
            ));
        }
    }

    // Follow text
    if !cfg.follow_text.is_empty() {
        html.push_str(&format!(
            "<p style=\"margin:0.8em 0;color:{muted};font-size:13px;text-align:center;\">{}</p>\n\n",
            html_escape(&cfg.follow_text)
        ));
    }

    html.push_str("</section>\n");
    html
}

/// 引文版式的页脚：**保留收尾文案**（分隔符、「点个赞/推荐」那句、关注图），
/// **去掉整块入群招募**（标题、简介、入阁规矩、群二维码及其说明）。
///
/// 用户 2026-12-14 的原话：「我忘了说了 我们的标准模版结尾没了 以后这种文章就不要
/// 二维码了 其它的要的」。也就是不要再把整段页脚砍掉——入群那块全靠扫码才成立，
/// 二维码没了留着「长按下方二维码入阁」只会自相矛盾；而「点个「赞」让我知道你喜欢」
/// 这类收尾跟二维码无关，必须留着。
pub fn render_footer_brief(cfg: &FooterConfig, theme: &Theme) -> String {
    let mut brief = cfg.clone();
    brief.title.clear();
    brief.description.clear();
    brief.rules.clear();
    brief.qrcode.clear();
    brief.qrcode_note.clear();
    render_footer(&brief, theme)
}

#[cfg(test)]
mod tests {
    use super::{FooterConfig, render_footer};
    use crate::theme::Theme;

    #[test]
    fn footer_without_qrcode_shows_group_copy_but_skips_qr_image() {
        let cfg = FooterConfig {
            enabled: true,
            title: "My Community".to_owned(),
            description: "Community intro".to_owned(),
            rules: "Group rules".to_owned(),
            qrcode_note: "Scan to join".to_owned(),
            follow_image: "https://example.com/follow.png".to_owned(),
            follow_text: "Like if you enjoy this.".to_owned(),
            ..FooterConfig::default()
        };

        let html = render_footer(&cfg, &Theme::from_name("forest"));

        assert!(html.contains("My Community"));
        assert!(html.contains("Community intro"));
        assert!(html.contains("Group rules"));
        assert!(html.contains("Scan to join"));
        assert!(!html.contains("群二维码"));
        assert!(!html.contains("src=\"\""));
        assert!(html.contains("https://example.com/follow.png"));
        assert!(html.contains("Like if you enjoy this."));
    }

    #[test]
    fn footer_has_no_hardcoded_brand_content() {
        let cfg = FooterConfig {
            enabled: true,
            ..FooterConfig::default()
        };

        let html = render_footer(&cfg, &Theme::from_name("forest"));

        assert!(!html.contains("寻月隐君"));
        assert!(!html.contains("mmbiz.qpic.cn"));
        assert!(!html.contains(">公众号</span>"));
        assert!(!html.contains("display:flex"));
    }

    #[test]
    fn brand_card_has_no_fake_wechat_label() {
        let cfg = FooterConfig {
            enabled: true,
            brand_name: "寻月隐君".to_owned(),
            brand_avatar: "https://example.com/avatar.png".to_owned(),
            brand_bio: "技术的光，未来的道".to_owned(),
            ..FooterConfig::default()
        };

        let html = render_footer(&cfg, &Theme::from_name("forest"));

        assert!(html.contains("关于「寻月隐君」"));
        assert!(!html.contains(">公众号</span>"));
        // 微信编辑器会剥掉 flex，品牌卡片必须用 table 布局
        assert!(html.contains("<table"));
        assert!(!html.contains("display:flex"));
        // 微信编辑器会给 table 加默认边框，必须显式关闭
        assert!(html.contains("border=\"0\""));
        assert!(html.contains("border:none"));
        // 卡片内不再重复名称行（标题和简介里已有）
        assert!(!html.contains("font-weight:bold;color:#333;\">寻月隐君"));
    }

    #[test]
    fn footer_with_qrcode_keeps_group_copy() {
        let cfg = FooterConfig {
            enabled: true,
            title: "My Community".to_owned(),
            description: "Community intro".to_owned(),
            rules: "Group rules".to_owned(),
            qrcode: "https://example.com/qrcode.png".to_owned(),
            qrcode_note: "Scan to join".to_owned(),
            ..FooterConfig::default()
        };

        let html = render_footer(&cfg, &Theme::from_name("forest"));

        assert!(html.contains("My Community"));
        assert!(html.contains("Community intro"));
        assert!(html.contains("Group rules"));
        assert!(html.contains("Scan to join"));
        assert!(html.contains("https://example.com/qrcode.png"));
    }

    #[test]
    fn qrcode_note_supports_follow_first_copy_before_qr_image() {
        let cfg = FooterConfig {
            enabled: true,
            qrcode: "https://example.com/qrcode.png".to_owned(),
            qrcode_note:
                "请先关注我的微信公众号，再长按下方二维码入群。\n若二维码过期，请回复 加群。"
                    .to_owned(),
            ..FooterConfig::default()
        };

        let html = render_footer(&cfg, &Theme::from_name("forest"));
        let note_pos = html.find("请先关注我的微信公众号").unwrap();
        let image_pos = html.find("alt=\"群二维码\"").unwrap();

        assert!(html.contains("再长按下方二维码入群。<br>"));
        assert!(note_pos < image_pos);
    }

    #[test]
    fn minimal_footer_hides_all_community_fields_even_with_qrcode() {
        let cfg = FooterConfig {
            enabled: true,
            variant: "minimal".to_owned(),
            title: "My Community".to_owned(),
            description: "Community intro".to_owned(),
            rules: "Group rules".to_owned(),
            qrcode: "qrcode.png".to_owned(),
            qrcode_note: "Scan to join".to_owned(),
            follow_image: "https://example.com/follow.png".to_owned(),
            follow_text: "Like if you enjoy this.".to_owned(),
            divider: "— · —".to_owned(),
            brand_name: "寻月隐君".to_owned(),
            brand_avatar: "https://example.com/avatar.png".to_owned(),
            brand_bio: "技术的光，未来的道".to_owned(),
        };

        let html = render_footer(&cfg, &Theme::from_name("forest"));

        assert!(!html.contains("My Community"));
        assert!(!html.contains("Community intro"));
        assert!(!html.contains("Group rules"));
        assert!(!html.contains("Scan to join"));
        assert!(!html.contains("qrcode.png"));
        assert!(!html.contains("— · —"));
        assert!(html.contains("https://example.com/follow.png"));
        assert!(html.contains("Like if you enjoy this."));
        // minimal 变体同样隐藏品牌卡片
        assert!(!html.contains("寻月隐君"));
        assert!(!html.contains("<table"));
    }

    #[test]
    fn local_qrcode_is_embedded_as_data_uri() {
        let path = std::env::temp_dir().join("moonpub-test-qrcode.png");
        std::fs::write(&path, [0x89, 0x50, 0x4E, 0x47]).unwrap();
        let cfg = FooterConfig {
            enabled: true,
            qrcode: path.to_string_lossy().into_owned(),
            ..FooterConfig::default()
        };

        let html = render_footer(&cfg, &Theme::from_name("forest"));

        assert!(html.contains("src=\"data:image/png;base64,"));
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn unreadable_local_qrcode_skips_qr_image() {
        let cfg = FooterConfig {
            enabled: true,
            qrcode: "/nonexistent/qrcode.png".to_owned(),
            ..FooterConfig::default()
        };

        let html = render_footer(&cfg, &Theme::from_name("forest"));

        assert!(!html.contains("src=\"\""));
        assert!(!html.contains("群二维码"));
    }
}
