//! Article render themes — color/font presets for WeChat HTML output.

#[derive(Debug, Clone)]

pub struct Theme {
    pub name: &'static str,
    pub section_bg: &'static str,
    pub section_font: &'static str,
    pub section_color: &'static str,
    pub heading_color: &'static str,
    pub heading_border: &'static str,
    pub text_color: &'static str,
    pub text_muted: &'static str,
    pub accent: &'static str,
    /// Background for inset blocks (blockquote, intro, figure, generic-fence).
    pub block_bg: &'static str,
    /// Background for inline `code` spans.
    pub code_bg: &'static str,
    /// Text color for inline `code` spans; empty string inherits body text color.
    pub code_color: &'static str,
    /// Softer accent background used by headings, tables, and list rows.
    pub accent_soft: &'static str,
    /// Thin border color that must stay readable in WeChat's editor.
    pub border: &'static str,
    /// Background for table headers and number badges.
    pub header_bg: &'static str,
}
impl Theme {
    pub const fn names() -> &'static [&'static str] {
        &[
            "default",
            "warm",
            "dark",
            "geek",
            "geek-black",
            "blueprint",
            "ai-lab",
            "paper",
            "magazine",
            "notebook",
            "classic",
            "forest",
            "sunset",
            "ocean",
            "mono",
            "editorial",
            "zen",
            "newsletter",
            "academic",
            "cyber",
            "letter",
            "mist",
            "gallery",
            "moonlit",
            "porcelain",
            "fieldnote",
            "monokai",
            "dracula",
            "nord",
            "one-dark",
            "gruvbox",
            "paper-red",
        ]
    }

    /// 判断主题背景是否为深色，用于决定代码块等内嵌块的配色。
    /// 依据 `section_bg` 的感知亮度（ITU-R BT.601）；无法解析时按浅色处理。
    pub fn is_dark(&self) -> bool {
        match parse_hex_rgb(self.section_bg) {
            Some((r, g, b)) => (0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32) < 128.0,
            None => false,
        }
    }

    pub fn default() -> Self {
        Theme {
            name: "default",
            section_bg: "#ffffff",
            section_font: "-apple-system, 'PingFang SC', 'Hiragino Sans GB', 'Microsoft YaHei', sans-serif",
            section_color: "#333",
            heading_color: "#1a1a1a",
            heading_border: "#2c2c2c",
            text_color: "#555",
            text_muted: "#888",
            accent: "#2c2c2c",
            block_bg: "#f8f8f8",
            code_bg: "#f5f5f5",
            code_color: "",
            accent_soft: "#f3f4f6",
            border: "#e5e7eb",
            header_bg: "#2c2c2c",
        }
    }
    pub fn warm() -> Self {
        Theme {
            name: "warm",
            section_bg: "#ffffff",
            section_font: "-apple-system, 'PingFang SC', 'Hiragino Sans GB', 'Microsoft YaHei', sans-serif",
            section_color: "#3e2723",
            heading_color: "#4e342e",
            heading_border: "#e67e22",
            text_color: "#5d4037",
            text_muted: "#8d6e63",
            accent: "#e67e22",
            block_bg: "#f5f0eb",
            code_bg: "#ede8e3",
            code_color: "",
            accent_soft: "#fff0df",
            border: "#ecd8c8",
            header_bg: "#d35400",
        }
    }
    pub fn dark() -> Self {
        Theme {
            name: "dark",
            section_bg: "#1a1a1a",
            section_font: "-apple-system, 'PingFang SC', 'Hiragino Sans GB', 'Microsoft YaHei', sans-serif",
            section_color: "#e0e0e0",
            heading_color: "#ffffff",
            heading_border: "#64b5f6",
            text_color: "#b0b0b0",
            text_muted: "#888888",
            accent: "#64b5f6",
            block_bg: "#2a2a2a",
            code_bg: "#333333",
            code_color: "#e0e0e0",
            accent_soft: "#243447",
            border: "#3b4552",
            header_bg: "#0f172a",
        }
    }
    pub fn geek() -> Self {
        // Light background with GitHub-flavored green accent and dark code blocks.
        // Pure dark section_bg rendered badly in WeChat mobile — light bg is safer.
        Theme {
            name: "geek",
            section_bg: "#ffffff",
            section_font: "-apple-system, 'PingFang SC', 'Hiragino Sans GB', 'Microsoft YaHei', sans-serif",
            section_color: "#24292f",
            heading_color: "#24292f",
            heading_border: "#2da44e",
            text_color: "#24292f",
            text_muted: "#57606a",
            accent: "#2da44e",
            block_bg: "#dafbe1",
            code_bg: "#0d1117",
            code_color: "#7ee787",
            accent_soft: "#ddf4ff",
            border: "#b6e3ff",
            header_bg: "#0969da",
        }
    }
    pub fn geek_black() -> Self {
        Theme {
            name: "geek-black",
            section_bg: "#0b1020",
            section_font: "'SF Pro Text', -apple-system, 'PingFang SC', 'Hiragino Sans GB', 'Microsoft YaHei', sans-serif",
            section_color: "#d7e1ee",
            heading_color: "#f8fafc",
            heading_border: "#22c55e",
            text_color: "#cbd5e1",
            text_muted: "#94a3b8",
            accent: "#22c55e",
            block_bg: "#111827",
            code_bg: "#020617",
            code_color: "#86efac",
            accent_soft: "#102a1d",
            border: "#1f3a2e",
            header_bg: "#14532d",
        }
    }
    pub fn blueprint() -> Self {
        Theme {
            name: "blueprint",
            section_bg: "#ffffff",
            section_font: "-apple-system, 'PingFang SC', 'Hiragino Sans GB', 'Microsoft YaHei', sans-serif",
            section_color: "#17324d",
            heading_color: "#0f2742",
            heading_border: "#2563eb",
            text_color: "#28435f",
            text_muted: "#6b829c",
            accent: "#2563eb",
            block_bg: "#eaf2ff",
            code_bg: "#dbeafe",
            code_color: "#1e3a8a",
            accent_soft: "#dbeafe",
            border: "#b8cdf8",
            header_bg: "#1e40af",
        }
    }
    pub fn ai_lab() -> Self {
        Theme {
            name: "ai-lab",
            section_bg: "#10111f",
            section_font: "'SF Pro Text', -apple-system, 'PingFang SC', 'Hiragino Sans GB', 'Microsoft YaHei', sans-serif",
            section_color: "#dde3ff",
            heading_color: "#f5f3ff",
            heading_border: "#8b5cf6",
            text_color: "#cfd7ff",
            text_muted: "#9aa7d9",
            accent: "#8b5cf6",
            block_bg: "#18172c",
            code_bg: "#09090f",
            code_color: "#c4b5fd",
            accent_soft: "#211b3d",
            border: "#3a3168",
            header_bg: "#4c1d95",
        }
    }
    pub fn paper() -> Self {
        Theme {
            name: "paper",
            section_bg: "#ffffff",
            section_font: "'Songti SC', 'Noto Serif CJK SC', 'Source Han Serif SC', serif",
            section_color: "#2f2a24",
            heading_color: "#1f1b16",
            heading_border: "#b88a44",
            text_color: "#3d352d",
            text_muted: "#8a7660",
            accent: "#b88a44",
            block_bg: "#f8f1e7",
            code_bg: "#f1e8db",
            code_color: "#5c4033",
            accent_soft: "#fbf3e6",
            border: "#eadcc8",
            header_bg: "#8f6a35",
        }
    }
    pub fn magazine() -> Self {
        Theme {
            name: "magazine",
            section_bg: "#ffffff",
            section_font: "-apple-system, 'PingFang SC', 'Hiragino Sans GB', 'Microsoft YaHei', sans-serif",
            section_color: "#19202a",
            heading_color: "#111827",
            heading_border: "#ef4444",
            text_color: "#334155",
            text_muted: "#64748b",
            accent: "#ef4444",
            block_bg: "#f8fafc",
            code_bg: "#111827",
            code_color: "#f8fafc",
            accent_soft: "#fef2f2",
            border: "#e2e8f0",
            header_bg: "#111827",
        }
    }
    pub fn notebook() -> Self {
        Theme {
            name: "notebook",
            section_bg: "#ffffff",
            section_font: "-apple-system, 'PingFang SC', 'Hiragino Sans GB', 'Microsoft YaHei', sans-serif",
            section_color: "#1f2937",
            heading_color: "#1e3a8a",
            heading_border: "#3b82f6",
            text_color: "#374151",
            text_muted: "#6b7280",
            accent: "#3b82f6",
            block_bg: "#eff6ff",
            code_bg: "#e0f2fe",
            code_color: "#0f172a",
            accent_soft: "#dbeafe",
            border: "#bfdbfe",
            header_bg: "#2563eb",
        }
    }
    pub fn classic() -> Self {
        Theme {
            name: "classic",
            section_bg: "#ffffff",
            section_font: "'Times New Roman', 'Songti SC', 'Noto Serif CJK SC', serif",
            section_color: "#2b2b2b",
            heading_color: "#111111",
            heading_border: "#7f1d1d",
            text_color: "#333333",
            text_muted: "#777777",
            accent: "#7f1d1d",
            block_bg: "#f7f7f5",
            code_bg: "#f1f1ee",
            code_color: "#333333",
            accent_soft: "#f5eeee",
            border: "#dedbd4",
            header_bg: "#2b2b2b",
        }
    }
    pub fn forest() -> Self {
        Theme {
            name: "forest",
            section_bg: "#ffffff",
            section_font: "'Songti SC', 'Noto Serif CJK SC', 'Source Han Serif SC', -apple-system, 'PingFang SC', serif",
            section_color: "#17251c",
            heading_color: "#274934",
            heading_border: "#5f8f68",
            text_color: "#3f3c35",
            text_muted: "#7a7469",
            accent: "#5f8f68",
            block_bg: "#f1f6ef",
            code_bg: "#10291c",
            code_color: "#d3f4dc",
            accent_soft: "#edf4e9",
            border: "#d5e1d1",
            header_bg: "#25573b",
        }
    }
    pub fn sunset() -> Self {
        Theme {
            name: "sunset",
            section_bg: "#ffffff",
            section_font: "-apple-system, 'PingFang SC', 'Hiragino Sans GB', 'Microsoft YaHei', sans-serif",
            section_color: "#3d261f",
            heading_color: "#5b2116",
            heading_border: "#e85d3f",
            text_color: "#55382f",
            text_muted: "#9a756a",
            accent: "#e85d3f",
            block_bg: "#fff0e8",
            code_bg: "#4a1f17",
            code_color: "#ffe7dd",
            accent_soft: "#ffebe0",
            border: "#f1c8b8",
            header_bg: "#b43822",
        }
    }
    pub fn ocean() -> Self {
        Theme {
            name: "ocean",
            section_bg: "#ffffff",
            section_font: "-apple-system, 'PingFang SC', 'Hiragino Sans GB', 'Microsoft YaHei', sans-serif",
            section_color: "#183342",
            heading_color: "#0f3b57",
            heading_border: "#0284c7",
            text_color: "#2b4b5f",
            text_muted: "#647f91",
            accent: "#0284c7",
            block_bg: "#eaf7ff",
            code_bg: "#082f49",
            code_color: "#bae6fd",
            accent_soft: "#e0f2fe",
            border: "#bae6fd",
            header_bg: "#075985",
        }
    }
    pub fn mono() -> Self {
        Theme {
            name: "mono",
            section_bg: "#ffffff",
            section_font: "'SF Pro Text', -apple-system, 'PingFang SC', 'Hiragino Sans GB', 'Microsoft YaHei', sans-serif",
            section_color: "#202020",
            heading_color: "#111111",
            heading_border: "#111111",
            text_color: "#333333",
            text_muted: "#737373",
            accent: "#111111",
            block_bg: "#f5f5f5",
            code_bg: "#111111",
            code_color: "#f5f5f5",
            accent_soft: "#eeeeee",
            border: "#d4d4d4",
            header_bg: "#111111",
        }
    }
    pub fn editorial() -> Self {
        Theme {
            name: "editorial",
            section_bg: "#ffffff",
            section_font: "'Songti SC', 'Noto Serif CJK SC', 'Source Han Serif SC', serif",
            section_color: "#271b15",
            heading_color: "#1f130e",
            heading_border: "#c2410c",
            text_color: "#3b2a22",
            text_muted: "#8a6b5a",
            accent: "#c2410c",
            block_bg: "#fff1df",
            code_bg: "#f5e4cf",
            code_color: "#5b2b16",
            accent_soft: "#ffedd5",
            border: "#e7c7a4",
            header_bg: "#7c2d12",
        }
    }
    pub fn zen() -> Self {
        Theme {
            name: "zen",
            section_bg: "#ffffff",
            section_font: "'Songti SC', 'Noto Serif CJK SC', 'Source Han Serif SC', serif",
            section_color: "#25251f",
            heading_color: "#1f1f1a",
            heading_border: "#6b705c",
            text_color: "#3f3f35",
            text_muted: "#7a7a69",
            accent: "#6b705c",
            block_bg: "#f1f1ea",
            code_bg: "#e8e8dc",
            code_color: "#36362e",
            accent_soft: "#eeeeE2",
            border: "#d7d7c8",
            header_bg: "#4a4e3f",
        }
    }
    pub fn newsletter() -> Self {
        Theme {
            name: "newsletter",
            section_bg: "#ffffff",
            section_font: "-apple-system, 'PingFang SC', 'Hiragino Sans GB', 'Microsoft YaHei', sans-serif",
            section_color: "#1f2937",
            heading_color: "#0f172a",
            heading_border: "#f59e0b",
            text_color: "#334155",
            text_muted: "#64748b",
            accent: "#f59e0b",
            block_bg: "#fffbeb",
            code_bg: "#fef3c7",
            code_color: "#78350f",
            accent_soft: "#fef3c7",
            border: "#fde68a",
            header_bg: "#92400e",
        }
    }
    pub fn academic() -> Self {
        Theme {
            name: "academic",
            section_bg: "#ffffff",
            section_font: "'Times New Roman', 'Songti SC', 'Noto Serif CJK SC', serif",
            section_color: "#1f2937",
            heading_color: "#111827",
            heading_border: "#1d4ed8",
            text_color: "#374151",
            text_muted: "#6b7280",
            accent: "#1d4ed8",
            block_bg: "#eef2ff",
            code_bg: "#e0e7ff",
            code_color: "#1e1b4b",
            accent_soft: "#e0e7ff",
            border: "#c7d2fe",
            header_bg: "#1e3a8a",
        }
    }
    pub fn cyber() -> Self {
        Theme {
            name: "cyber",
            section_bg: "#07111f",
            section_font: "'SF Pro Text', -apple-system, 'PingFang SC', 'Hiragino Sans GB', 'Microsoft YaHei', sans-serif",
            section_color: "#dbeafe",
            heading_color: "#e0f2fe",
            heading_border: "#22d3ee",
            text_color: "#bfdbfe",
            text_muted: "#7dd3fc",
            accent: "#22d3ee",
            block_bg: "#0f1f33",
            code_bg: "#020617",
            code_color: "#67e8f9",
            accent_soft: "#123047",
            border: "#155e75",
            header_bg: "#164e63",
        }
    }
    pub fn letter() -> Self {
        Theme {
            name: "letter",
            section_bg: "#ffffff",
            section_font: "'Songti SC', 'Noto Serif CJK SC', 'Source Han Serif SC', serif",
            section_color: "#2f241d",
            heading_color: "#2a1d16",
            heading_border: "#a6633c",
            text_color: "#4b3a2f",
            text_muted: "#8c7463",
            accent: "#a6633c",
            block_bg: "#fff3df",
            code_bg: "#f2e2cc",
            code_color: "#5a3926",
            accent_soft: "#faead5",
            border: "#e9d2b8",
            header_bg: "#6f3f25",
        }
    }
    pub fn mist() -> Self {
        Theme {
            name: "mist",
            // 2026-11-26：用户否掉「正文底下垫一层白灰」。微信里正文底色是满屏铺开的，
            // 任何一点灰都会变成一块卡在版心中央的色带；预览页的白色卡片还会把这点差放大。
            // 纸感交给字体与点缀色，底色回到纯白。
            section_bg: "#ffffff",
            section_font: "'Songti SC', 'Noto Serif CJK SC', 'Source Han Serif SC', -apple-system, 'PingFang SC', serif",
            section_color: "#22302f",
            heading_color: "#183130",
            heading_border: "#6f8f8a",
            text_color: "#344846",
            text_muted: "#768b87",
            accent: "#6f8f8a",
            // 图片外框、引用块都吃这个值。文章里的截图本身是纯白底，
            // 再垫一层浅绿就成了「白图躺在一块绿板上」；改纯白后靠 1px 边框分隔。
            block_bg: "#ffffff",
            code_bg: "#dfeae7",
            code_color: "#213d39",
            accent_soft: "#e7f0ed",
            border: "#d0dfdb",
            header_bg: "#345955",
        }
    }
    pub fn paper_red() -> Self {
        // 「纸本·朱砂」正文版：与同名封面风格共用一套配色（墨黑 `#1b1a17` +
        // 朱砂 `#b23a2b`）。底色沿用 mist 的经验保持纯白——微信里正文底色是满屏
        // 铺开的，暖纸底 #f7f4ee 会变成一块卡在版心中央的色带；纸感交给宋体与
        // 朱砂点缀（标题左边框、圆点、引用条、链接）。
        Theme {
            name: "paper-red",
            section_bg: "#ffffff",
            section_font: "'Songti SC', 'Noto Serif CJK SC', 'Source Han Serif SC', -apple-system, 'PingFang SC', serif",
            section_color: "#1b1a17",
            heading_color: "#1b1a17",
            heading_border: "#b23a2b",
            text_color: "#2f2d28",
            text_muted: "#6d675d",
            accent: "#b23a2b",
            // 图片外框、引用块不垫色：白底截图垫色会成色板，靠边框分隔。
            block_bg: "#ffffff",
            code_bg: "#f2f0eb",
            code_color: "#1b1a17",
            accent_soft: "#f7ebe8",
            border: "#e2ded5",
            header_bg: "#b23a2b",
        }
    }
    pub fn gallery() -> Self {
        Theme {
            name: "gallery",
            section_bg: "#ffffff",
            section_font: "-apple-system, 'PingFang SC', 'Hiragino Sans GB', 'Microsoft YaHei', sans-serif",
            section_color: "#24211d",
            heading_color: "#1f1b16",
            heading_border: "#b7791f",
            text_color: "#3f3a33",
            text_muted: "#83766a",
            accent: "#b7791f",
            block_bg: "#f8f2e9",
            code_bg: "#efe3d2",
            code_color: "#4b341b",
            accent_soft: "#f6ead8",
            border: "#e4d3bb",
            header_bg: "#8a5518",
        }
    }
    pub fn moonlit() -> Self {
        Theme {
            name: "moonlit",
            section_bg: "#ffffff",
            section_font: "'Songti SC', 'Noto Serif CJK SC', 'Source Han Serif SC', -apple-system, 'PingFang SC', serif",
            section_color: "#202632",
            heading_color: "#182132",
            heading_border: "#5d6f8c",
            text_color: "#313a4b",
            text_muted: "#788397",
            accent: "#5d6f8c",
            block_bg: "#eef2f8",
            code_bg: "#dfe6f0",
            code_color: "#1f2d45",
            accent_soft: "#e8edf5",
            border: "#d5dce8",
            header_bg: "#2c3b55",
        }
    }
    pub fn porcelain() -> Self {
        Theme {
            name: "porcelain",
            section_bg: "#ffffff",
            section_font: "-apple-system, 'PingFang SC', 'Hiragino Sans GB', 'Microsoft YaHei', sans-serif",
            section_color: "#1f2a33",
            heading_color: "#142333",
            heading_border: "#6c8aa1",
            text_color: "#334552",
            text_muted: "#7b8b96",
            accent: "#6c8aa1",
            block_bg: "#f0f6fa",
            code_bg: "#e4edf3",
            code_color: "#263b4c",
            accent_soft: "#eaf2f7",
            border: "#d5e2ea",
            header_bg: "#37556b",
        }
    }
    pub fn fieldnote() -> Self {
        Theme {
            name: "fieldnote",
            section_bg: "#ffffff",
            section_font: "'Songti SC', 'Noto Serif CJK SC', 'Source Han Serif SC', -apple-system, 'PingFang SC', serif",
            section_color: "#2c2920",
            heading_color: "#2f2a1f",
            heading_border: "#8c7356",
            text_color: "#4a4033",
            text_muted: "#887967",
            accent: "#8c7356",
            block_bg: "#f7f1e6",
            code_bg: "#ece2d2",
            code_color: "#4d3827",
            accent_soft: "#f3eadb",
            border: "#dfd0b9",
            header_bg: "#6d563d",
        }
    }
    /// Editor color schemes — dark palettes transplanted from popular code editors.
    /// These are intentionally dark (that is the whole point of the originals).
    /// `text_muted` is the original comment color lifted a step so secondary text
    /// stays legible against the dark background.
    pub fn monokai() -> Self {
        Theme {
            name: "monokai",
            section_bg: "#272822",
            section_font: "-apple-system, 'PingFang SC', 'Hiragino Sans GB', 'Microsoft YaHei', sans-serif",
            section_color: "#f8f8f2",
            heading_color: "#f8f8f2",
            heading_border: "#f92672",
            text_color: "#d6d6c8",
            text_muted: "#8c8878",
            accent: "#a6e22e",
            block_bg: "#33332c",
            code_bg: "#1d1e19",
            code_color: "#e6db74",
            accent_soft: "#3b3a30",
            border: "#49483e",
            header_bg: "#1d1e19",
        }
    }
    pub fn dracula() -> Self {
        Theme {
            name: "dracula",
            section_bg: "#282a36",
            section_font: "-apple-system, 'PingFang SC', 'Hiragino Sans GB', 'Microsoft YaHei', sans-serif",
            section_color: "#f8f8f2",
            heading_color: "#f8f8f2",
            heading_border: "#ff79c6",
            text_color: "#d7dae6",
            text_muted: "#9099c0",
            accent: "#bd93f9",
            block_bg: "#343746",
            code_bg: "#21222c",
            code_color: "#8be9fd",
            accent_soft: "#3c3f52",
            border: "#44475a",
            header_bg: "#191a21",
        }
    }
    pub fn nord() -> Self {
        Theme {
            name: "nord",
            section_bg: "#2e3440",
            section_font: "-apple-system, 'PingFang SC', 'Hiragino Sans GB', 'Microsoft YaHei', sans-serif",
            section_color: "#eceff4",
            heading_color: "#eceff4",
            heading_border: "#88c0d0",
            text_color: "#d8dee9",
            text_muted: "#8f9bb0",
            accent: "#88c0d0",
            block_bg: "#3b4252",
            code_bg: "#242933",
            code_color: "#a3be8c",
            accent_soft: "#3b4252",
            border: "#434c5e",
            header_bg: "#242933",
        }
    }
    pub fn one_dark() -> Self {
        Theme {
            name: "one-dark",
            section_bg: "#282c34",
            section_font: "-apple-system, 'PingFang SC', 'Hiragino Sans GB', 'Microsoft YaHei', sans-serif",
            section_color: "#abb2bf",
            heading_color: "#dcdfe4",
            heading_border: "#61afef",
            text_color: "#9da5b4",
            text_muted: "#737d8c",
            accent: "#98c379",
            block_bg: "#2f343d",
            code_bg: "#21252b",
            code_color: "#e5c07b",
            accent_soft: "#353b45",
            border: "#3e4451",
            header_bg: "#21252b",
        }
    }
    pub fn gruvbox() -> Self {
        Theme {
            name: "gruvbox",
            section_bg: "#282828",
            section_font: "-apple-system, 'PingFang SC', 'Hiragino Sans GB', 'Microsoft YaHei', sans-serif",
            section_color: "#ebdbb2",
            heading_color: "#fbf1c7",
            heading_border: "#fe8019",
            text_color: "#d5c4a1",
            text_muted: "#a89984",
            accent: "#b8bb26",
            block_bg: "#32302f",
            code_bg: "#1d2021",
            code_color: "#fabd2f",
            accent_soft: "#3c3836",
            border: "#504945",
            header_bg: "#1d2021",
        }
    }
    /// Resolve a theme name to a concrete theme, or `None` for an unknown name.
    /// Single source of truth for both `from_name` and `is_known_name`, including
    /// the historical underscore aliases (`geek_black` / `ai_lab` / `one_dark`).
    fn resolve(name: &str) -> Option<Self> {
        match name {
            "default" => Some(Self::default()),
            "warm" => Some(Self::warm()),
            "dark" => Some(Self::dark()),
            "geek" => Some(Self::geek()),
            "geek-black" | "geek_black" => Some(Self::geek_black()),
            "blueprint" => Some(Self::blueprint()),
            "ai-lab" | "ai_lab" => Some(Self::ai_lab()),
            "paper" => Some(Self::paper()),
            "magazine" => Some(Self::magazine()),
            "notebook" => Some(Self::notebook()),
            "classic" => Some(Self::classic()),
            "forest" => Some(Self::forest()),
            "sunset" => Some(Self::sunset()),
            "ocean" => Some(Self::ocean()),
            "mono" => Some(Self::mono()),
            "editorial" => Some(Self::editorial()),
            "zen" => Some(Self::zen()),
            "newsletter" => Some(Self::newsletter()),
            "academic" => Some(Self::academic()),
            "cyber" => Some(Self::cyber()),
            "letter" => Some(Self::letter()),
            "mist" => Some(Self::mist()),
            "gallery" => Some(Self::gallery()),
            "moonlit" => Some(Self::moonlit()),
            "porcelain" => Some(Self::porcelain()),
            "fieldnote" => Some(Self::fieldnote()),
            "monokai" => Some(Self::monokai()),
            "dracula" => Some(Self::dracula()),
            "nord" => Some(Self::nord()),
            "one-dark" | "one_dark" => Some(Self::one_dark()),
            "gruvbox" => Some(Self::gruvbox()),
            "paper-red" | "paper_red" => Some(Self::paper_red()),
            _ => None,
        }
    }

    pub fn from_name(name: &str) -> Self {
        Self::resolve(name).unwrap_or_else(Self::default)
    }

    /// Whether `name` is a registered theme name or a historical alias.
    /// Callers that accept theme names from config/frontmatter must reject
    /// unknown values before rendering — `from_name` alone silently degrades
    /// a typo such as `blu-print` to the default theme.
    pub fn is_known_name(name: &str) -> bool {
        Self::resolve(name).is_some()
    }

    pub fn section_style(&self) -> String {
        // 浅色主题的 section_bg 一律纯白（2026-12-24）：微信里这个 section 底色是满屏
        // 铺开的，带一点色就会在版心里变成「一层面板」；深色主题保留自己的深底。
        // `text-align: left` 必须显式写：公众号正文容器默认两端对齐（justify），
        // 而这个 section 是正文的根，不写就会让「**仓库**：<长 URL>」这类折行后的
        // 短行被拉满整行（2026-11-30 第 18 篇线上第一屏 `仓  库  ：`）。
        format!(
            "font-family: {}; font-size: 16px; line-height: 1.85; letter-spacing: 0.02em; text-align: left; color: {}; background: {}; padding: 0 4px; overflow-wrap:break-word;",
            self.section_font, self.section_color, self.section_bg
        )
    }
}

/// 用户 2026-11-22 明确否决的色系（暖橙 / 琥珀 / 米黄底，色相 30°–75°）。
///
/// 这份清单不只服务安装向导。它现在是「禁用黄色」这条红线的唯一来源：
/// 向导菜单拿它标「偏黄」，`moonpub layout-recipes` 的推荐组合拿它做过滤，
/// `cover` 拿它判断封面是否被静默换成了暖米褐。此前三处各写一份（菜单常量、
/// `docs/LAYOUT_RECIPES_ZH.md` 的散文、发布 SKILL），改一处漏两处——
/// 结果就是 CLI 一边说「禁用黄色」，一边把 `gallery` / `paper` 当首选推出去。
///
/// `zen` 是米白底 + 橄榄，属「慎用」，一并列进来（宁严不宽）。
pub const YELLOWISH_THEMES: &[&str] = &[
    "warm",
    "paper",
    "sunset",
    "newsletter",
    "editorial",
    "letter",
    "gallery",
    "fieldnote",
    "zen",
];

/// 主题名是否落在被否决的色系里。
///
/// 未知名字返回 `false`：这里只管配色判断，拼错的名字由
/// [`Theme::is_known_name`] 负责拦——两件事混在一起会变成「打错字也算违规」。
pub fn is_yellowish_theme(name: &str) -> bool {
    YELLOWISH_THEMES.contains(&name)
}

/// 解析 `#rgb` / `#rrggbb` / `#rrggbbaa` 形式的颜色为 RGB 三元组。
fn parse_hex_rgb(hex: &str) -> Option<(u8, u8, u8)> {
    let h = hex.trim().trim_start_matches('#');
    let byte = |s: &str| u8::from_str_radix(s, 16).ok();
    match h.len() {
        3 => {
            let mut it = h.chars();
            let r = it.next()?.to_digit(16)? as u8 * 17;
            let g = it.next()?.to_digit(16)? as u8 * 17;
            let b = it.next()?.to_digit(16)? as u8 * 17;
            Some((r, g, b))
        }
        6 | 8 => Some((byte(&h[0..2])?, byte(&h[2..4])?, byte(&h[4..6])?)),
        _ => None,
    }
}

#[cfg(test)]
/// WCAG 2.x 相对亮度（sRGB 线性化后按 0.2126/0.7152/0.0722 加权）。
/// 只用于断言主题正文配色的可读性，不参与渲染。
fn relative_luminance(rgb: (u8, u8, u8)) -> f64 {
    fn linear(c: u8) -> f64 {
        let c = c as f64 / 255.0;
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }
    let (r, g, b) = rgb;
    0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
}

#[cfg(test)]
/// 两个 hex 颜色的 WCAG 对比度，范围 [1, 21]。解析失败返回 None。
/// `code_color` 为空表示继承正文色，调用方负责传实际前景色。
fn contrast_ratio(fg: &str, bg: &str) -> Option<f64> {
    let a = relative_luminance(parse_hex_rgb(fg)?);
    let b = relative_luminance(parse_hex_rgb(bg)?);
    let (hi, lo) = if a > b { (a, b) } else { (b, a) };
    Some((hi + 0.05) / (lo + 0.05))
}

#[cfg(test)]
mod tests {
    use super::{Theme, contrast_ratio};

    /// 对比度函数自身的自检：黑白必须是 21:1，同色 1:1。
    /// 没有这条，下面那条主题测试可能因为函数写错而恒真。
    #[test]
    fn contrast_ratio_is_wcag_correct() {
        assert_eq!(contrast_ratio("#000", "#fff"), Some(21.0));
        assert_eq!(contrast_ratio("#fff", "#000"), Some(21.0));
        assert_eq!(contrast_ratio("#888", "#888"), Some(1.0));
        assert_eq!(contrast_ratio("nope", "#fff"), None);
    }

    /// 正文可读性：所有主题的正文/标题/代码前景色与各自背景的对比度 ≥ 4.5:1
    /// （WCAG AA 正文门槛）。现在 32 个主题全部达标；这条把「恰好达标」
    /// 变成「以后加主题也必须达标」。`text_muted` 是辅助文字（页脚/图注/meta），
    /// 不在正文之列，按 WCAG 只要求 3:1，故不纳入。
    #[test]
    fn every_theme_body_text_meets_wcag_aa_contrast() {
        for name in Theme::names() {
            assert!(Theme::is_known_name(name), "{name} must be registered");
            let t = Theme::from_name(name);
            let pairs = [
                ("section_color", t.section_color, t.section_bg),
                ("text_color", t.text_color, t.section_bg),
                (
                    "code_color",
                    if t.code_color.is_empty() {
                        t.text_color
                    } else {
                        t.code_color
                    },
                    t.code_bg,
                ),
            ];
            for (label, fg, bg) in pairs {
                let ratio = contrast_ratio(fg, bg)
                    .unwrap_or_else(|| panic!("{name}.{label} 颜色无法解析: fg={fg:?} bg={bg:?}"));
                assert!(
                    ratio >= 4.5,
                    "{name}.{label} 对比度 {ratio:.2} < 4.5 (fg={fg}, bg={bg})"
                );
            }
        }
    }

    #[test]
    fn is_known_name_accepts_every_registered_name_and_alias() {
        for name in Theme::names() {
            assert!(
                Theme::is_known_name(name),
                "registered name {name} must resolve"
            );
        }
        for alias in ["geek_black", "ai_lab", "one_dark", "paper_red"] {
            assert!(Theme::is_known_name(alias), "alias {alias} must resolve");
        }
    }

    #[test]
    fn is_known_name_rejects_typos() {
        for typo in ["blu-print", "BLUEPRINT", "blue print", "", "nope"] {
            assert!(
                !Theme::is_known_name(typo),
                "typo {typo:?} must be rejected"
            );
        }
    }

    #[test]
    fn article_theme_names_include_more_reading_styles() {
        let names = Theme::names();

        assert!(names.contains(&"default"));
        assert!(names.contains(&"warm"));
        assert!(names.contains(&"dark"));
        assert!(names.contains(&"geek"));
        assert!(names.contains(&"geek-black"));
        assert!(names.contains(&"blueprint"));
        assert!(names.contains(&"ai-lab"));
        assert!(names.contains(&"paper"));
        assert!(names.contains(&"magazine"));
        assert!(names.contains(&"notebook"));
        assert!(names.contains(&"classic"));
        assert!(names.contains(&"forest"));
        assert!(names.contains(&"sunset"));
        assert!(names.contains(&"ocean"));
        assert!(names.contains(&"mono"));
        assert!(names.contains(&"editorial"));
        assert!(names.contains(&"zen"));
        assert!(names.contains(&"newsletter"));
        assert!(names.contains(&"academic"));
        assert!(names.contains(&"cyber"));
        assert!(names.contains(&"letter"));
        assert!(names.contains(&"mist"));
        assert!(names.contains(&"gallery"));
        assert!(names.contains(&"moonlit"));
        assert!(names.contains(&"porcelain"));
        assert!(names.contains(&"fieldnote"));
        assert!(names.contains(&"monokai"));
        assert!(names.contains(&"dracula"));
        assert!(names.contains(&"nord"));
        assert!(names.contains(&"one-dark"));
        assert!(names.contains(&"gruvbox"));
        assert!(names.contains(&"paper-red"));
    }

    /// 2026-12-24：用户明确否掉「正文底下垫一层色」。微信里正文底色是满屏铺开的，
    /// 浅色主题只要带一点灰蓝/米白，就会在版心中央形成一整块色带（比预览卡片里显眼得多）。
    /// 浅色主题的正文底色必须是纯白；深色主题（白字）才保留自己的深底。
    #[test]
    fn light_themes_sit_on_pure_white_and_dark_themes_keep_their_dark_bg() {
        let names = [
            "default",
            "warm",
            "geek",
            "blueprint",
            "paper",
            "magazine",
            "notebook",
            "classic",
            "forest",
            "sunset",
            "ocean",
            "mono",
            "editorial",
            "zen",
            "newsletter",
            "academic",
            "letter",
            "mist",
            "gallery",
            "moonlit",
            "porcelain",
            "fieldnote",
            "paper-red",
        ];
        for name in names {
            let t = Theme::from_name(name);
            assert!(!t.is_dark(), "{name} 应为浅色主题");
            assert_eq!(
                t.section_bg.to_ascii_lowercase(),
                "#ffffff",
                "{name} 的正文底色必须是纯白，否则微信里会露出一块色带"
            );
        }
        for name in [
            "dark",
            "geek-black",
            "ai-lab",
            "cyber",
            "monokai",
            "dracula",
            "nord",
            "one-dark",
            "gruvbox",
        ] {
            let t = Theme::from_name(name);
            assert!(t.is_dark(), "{name} 应为深色主题");
            assert_ne!(
                t.section_bg.to_ascii_lowercase(),
                "#ffffff",
                "{name} 是白字深色主题，正文底色不能变白"
            );
        }
    }

    /// 2026-11-26：用户明确否掉「正文底下垫一层白灰」。
    ///
    /// 微信里正文底色是**满屏铺开**的（不像预览页那样被白色卡片框住），任何一点灰都会
    /// 变成一块卡在版心中央的色带，而且手机屏幕越大越显眼。纸感交给宋体与灰绿点缀色，
    /// 底色必须是纯白。
    #[test]
    fn mist_sits_on_pure_white_so_wechat_shows_no_grey_band() {
        let mist = Theme::mist();
        assert_eq!(
            mist.section_bg.to_ascii_lowercase(),
            "#ffffff",
            "mist 的正文底色必须是纯白，否则微信里会露出一块灰底"
        );
        // 底色白了，气质靠这两处撑住，别一起改掉。
        assert_eq!(mist.accent, "#6f8f8a");
        assert_eq!(mist.heading_border, "#6f8f8a");
        assert_eq!(mist.text_color, "#344846");
        // 图片外框吃 block_bg：正文里贴的多半是纯白底截图，垫一层浅绿就成了
        // 「白图躺在一块绿板上」。框靠边框分隔，不靠底色。
        assert_eq!(
            mist.block_bg.to_ascii_lowercase(),
            "#ffffff",
            "mist 的图片/引用块垫底也必须是白的"
        );
    }

    #[test]
    fn new_article_themes_have_distinct_names() {
        assert_eq!(Theme::from_name("paper").name, "paper");
        assert_eq!(Theme::from_name("geek-black").name, "geek-black");
        assert_eq!(Theme::from_name("geek_black").name, "geek-black");
        assert_eq!(Theme::from_name("blueprint").name, "blueprint");
        assert_eq!(Theme::from_name("ai-lab").name, "ai-lab");
        assert_eq!(Theme::from_name("ai_lab").name, "ai-lab");
        assert_eq!(Theme::from_name("magazine").name, "magazine");
        assert_eq!(Theme::from_name("notebook").name, "notebook");
        assert_eq!(Theme::from_name("classic").name, "classic");
        assert_eq!(Theme::from_name("forest").name, "forest");
        assert_eq!(Theme::from_name("sunset").name, "sunset");
        assert_eq!(Theme::from_name("ocean").name, "ocean");
        assert_eq!(Theme::from_name("mono").name, "mono");
        assert_eq!(Theme::from_name("editorial").name, "editorial");
        assert_eq!(Theme::from_name("zen").name, "zen");
        assert_eq!(Theme::from_name("newsletter").name, "newsletter");
        assert_eq!(Theme::from_name("academic").name, "academic");
        assert_eq!(Theme::from_name("cyber").name, "cyber");
        assert_eq!(Theme::from_name("letter").name, "letter");
        assert_eq!(Theme::from_name("mist").name, "mist");
        assert_eq!(Theme::from_name("gallery").name, "gallery");
        assert_eq!(Theme::from_name("moonlit").name, "moonlit");
        assert_eq!(Theme::from_name("porcelain").name, "porcelain");
        assert_eq!(Theme::from_name("fieldnote").name, "fieldnote");
        assert_eq!(Theme::from_name("monokai").name, "monokai");
        assert_eq!(Theme::from_name("dracula").name, "dracula");
        assert_eq!(Theme::from_name("nord").name, "nord");
        assert_eq!(Theme::from_name("one-dark").name, "one-dark");
        assert_eq!(Theme::from_name("one_dark").name, "one-dark");
        assert_eq!(Theme::from_name("gruvbox").name, "gruvbox");
        assert_eq!(Theme::from_name("paper-red").name, "paper-red");
        assert_eq!(Theme::from_name("paper_red").name, "paper-red");
    }

    /// 纸本·朱砂正文版：纯白底 + 墨色字 + 朱砂点缀。底色不能跟着封面的暖纸走
    /// （微信满屏铺开露色带），墨和朱砂则必须与封面 `paper-red` 一致。
    #[test]
    fn paper_red_theme_keeps_ink_and_cinnabar_on_pure_white() {
        let t = Theme::paper_red();
        assert_eq!(t.section_bg, "#ffffff");
        assert_eq!(t.heading_color, "#1b1a17");
        assert_eq!(t.accent, "#b23a2b");
        assert_eq!(t.heading_border, "#b23a2b");
        assert_eq!(t.text_color, "#2f2d28");
        assert_eq!(t.block_bg, "#ffffff");
    }

    #[test]
    fn editor_scheme_themes_use_authentic_dark_palettes() {
        let monokai = Theme::from_name("monokai");
        assert_eq!(monokai.section_bg, "#272822");
        assert_eq!(monokai.heading_border, "#f92672");
        assert_eq!(monokai.code_color, "#e6db74");
        assert_eq!(monokai.accent, "#a6e22e");

        let dracula = Theme::from_name("dracula");
        assert_eq!(dracula.section_bg, "#282a36");
        assert_eq!(dracula.heading_border, "#ff79c6");
        assert_eq!(dracula.accent, "#bd93f9");
        assert_eq!(dracula.code_color, "#8be9fd");

        let nord = Theme::from_name("nord");
        assert_eq!(nord.section_bg, "#2e3440");
        assert_eq!(nord.accent, "#88c0d0");
        assert_eq!(nord.code_color, "#a3be8c");

        let one_dark = Theme::from_name("one-dark");
        assert_eq!(one_dark.section_bg, "#282c34");
        assert_eq!(one_dark.heading_border, "#61afef");
        assert_eq!(one_dark.accent, "#98c379");

        let gruvbox = Theme::from_name("gruvbox");
        assert_eq!(gruvbox.section_bg, "#282828");
        assert_eq!(gruvbox.heading_border, "#fe8019");
        assert_eq!(gruvbox.code_color, "#fabd2f");
    }

    #[test]
    fn editor_scheme_themes_keep_muted_text_legible_on_dark_bg() {
        for theme_name in ["monokai", "dracula", "nord", "one-dark", "gruvbox"] {
            let theme = Theme::from_name(theme_name);

            // dark section background + near-white body text
            assert_ne!(theme.section_bg, "#fff", "{theme_name} should be dark");
            // muted text must not collapse into the background
            assert_ne!(theme.text_muted, theme.section_bg, "{theme_name}");
            assert_ne!(theme.text_color, theme.section_bg, "{theme_name}");
            // code block background must differ from the section background
            assert_ne!(theme.code_bg, theme.section_bg, "{theme_name}");
        }
    }

    #[test]
    fn forest_theme_uses_soft_reading_palette() {
        let theme = Theme::from_name("forest");

        assert_eq!(theme.text_color, "#3f3c35");
        assert_eq!(theme.text_muted, "#7a7469");
        assert_eq!(theme.heading_color, "#274934");
        // 2026-12-24：浅色主题一律纯白底，微信里不再露一层色带（见 light_themes_* 测试）。
        assert_eq!(theme.section_bg, "#ffffff");
        assert_eq!(theme.accent, "#5f8f68");
        assert_eq!(theme.block_bg, "#f1f6ef");
        assert_eq!(theme.border, "#d5e1d1");
    }

    #[test]
    fn quiet_life_themes_avoid_bright_green_accents() {
        for theme_name in ["moonlit", "porcelain", "fieldnote"] {
            let theme = Theme::from_name(theme_name);

            assert_ne!(theme.accent, "#2da44e");
            assert_ne!(theme.heading_border, "#2da44e");
            assert_ne!(theme.code_color, "#7ee787");
        }
    }

    #[test]
    fn geek_black_theme_uses_terminal_like_dark_palette() {
        let theme = Theme::from_name("geek-black");

        assert_eq!(theme.section_bg, "#0b1020");
        assert_eq!(theme.text_color, "#cbd5e1");
        assert_eq!(theme.heading_border, "#22c55e");
        assert_eq!(theme.code_bg, "#020617");
        assert_eq!(theme.code_color, "#86efac");
    }

    #[test]
    fn technical_themes_cover_architecture_and_ai_notes() {
        let blueprint = Theme::from_name("blueprint");
        let ai_lab = Theme::from_name("ai-lab");

        assert_eq!(blueprint.heading_border, "#2563eb");
        assert_eq!(blueprint.block_bg, "#eaf2ff");
        assert_eq!(ai_lab.heading_border, "#8b5cf6");
        assert_eq!(ai_lab.code_bg, "#09090f");
    }

    #[test]
    fn is_dark_distinguishes_light_and_dark_themes() {
        assert!(!Theme::from_name("notebook").is_dark());
        assert!(!Theme::default().is_dark());
        assert!(Theme::from_name("geek-black").is_dark());
        assert!(Theme::from_name("dark").is_dark());
    }

    #[test]
    fn parse_hex_rgb_handles_short_and_long_forms() {
        assert_eq!(super::parse_hex_rgb("#fff"), Some((255, 255, 255)));
        assert_eq!(super::parse_hex_rgb("#0b1020"), Some((11, 16, 32)));
        assert_eq!(super::parse_hex_rgb("nope"), None);
    }

    /// 文档示例是用户直接抄的：抄到一个被禁主题，等于红线只写在散文里。
    ///
    /// 只看两处**可执行**的推荐位——`推荐主题：` 行里的反引号名字，以及
    /// frontmatter 示例里的 `theme:` 值。正文叙述不看：红线说明段本身必须能
    /// 写出这些名字，否则没法讲清禁了什么。
    #[test]
    fn layout_recipes_doc_never_suggests_a_disabled_theme() {
        use super::{Theme, is_yellowish_theme};

        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/LAYOUT_RECIPES_ZH.md");
        let doc = std::fs::read_to_string(&path).expect("读取排版配方文档");

        let mut offenders = Vec::new();
        let mut seen = 0usize;
        for (idx, line) in doc.lines().enumerate() {
            let line_no = idx + 1;
            let trimmed = line.trim_start();
            if let Some(rest) = trimmed.strip_prefix("推荐主题：") {
                for name in backticked(rest) {
                    seen += 1;
                    if is_yellowish_theme(name) {
                        offenders.push(format!("{line_no}: 推荐主题 {name}"));
                    } else if !Theme::is_known_name(name) {
                        offenders.push(format!("{line_no}: 推荐主题 {name} 不是已注册主题"));
                    }
                }
            } else if let Some(rest) = trimmed.strip_prefix("theme:") {
                let name = rest
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .trim_matches(|c| c == '"' || c == '\'' || c == '`');
                if name.is_empty() {
                    continue;
                }
                seen += 1;
                if is_yellowish_theme(name) {
                    offenders.push(format!("{line_no}: theme 示例 {name}"));
                }
            }
        }

        assert!(seen >= 20, "只扫到 {seen} 处推荐位，解析规则可能失效");
        assert!(
            offenders.is_empty(),
            "docs/LAYOUT_RECIPES_ZH.md 仍在推荐被禁（偏黄）主题：\n  {}",
            offenders.join("\n  ")
        );
    }

    /// 取出 `text` 里每一对反引号之间的内容。
    fn backticked(text: &str) -> Vec<&str> {
        text.split('`').skip(1).step_by(2).collect()
    }
}
