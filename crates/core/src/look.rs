//! Chủ đề giao diện, chất liệu nền, kiểm tra tương phản WCAG, kho chủ đề nhúng sẵn và mã chia sẻ `pilune-1:`.

use serde::Deserialize;

use crate::color::{Color, MUTED, WHITE, hex, hsl_to_color, rgb_to_hsl};
use crate::config::Config;

/// Mã chủ đề mặc định (lấy theo hình nền từng màn hình).
pub const WALLPAPER_ID: &str = "wallpaper";
/// Mã chủ đề đen tuyền cho màn OLED.
pub const OLED_ID: &str = "pure_black";
/// Tiền tố cho chủ đề lấy từ Kho chủ đề nhúng sẵn.
pub const CATALOG_PREFIX: &str = "store:";
/// Tiền tố cho chủ đề người dùng tự lưu trong `themes.toml`.
pub const CUSTOM_PREFIX: &str = "custom:";
/// Tiền tố mã chia sẻ phiên bản 1.
pub const SHARE_PREFIX: &str = "pilune-1:";
/// Giới hạn độ dài mã chia sẻ dán vào để chống dữ liệu rác.
pub const MAX_SHARE_LEN: usize = 128;

/// Dữ liệu nhị phân gọn của Kho chủ đề (1.326 chủ đề tối từ `themes.json` của rustyfiles, MIT).
static CATALOG_BIN: &[u8] = include_bytes!("theme-catalog.bin");

/// Chất liệu nền (độc lập với chủ đề).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Material {
    /// Lấy tông màu từ hình nền (tương đương Mica). Mặc định.
    #[default]
    Wallpaper,
    /// Lấy tông màu từ hình nền, nhiều sắc hơn (tương đương Mica Alt).
    WallpaperVivid,
    /// Kính mờ làm mờ trực tiếp nền phía sau (tương đương Acrylic).
    FrostedGlass,
    /// Đúng màu của chủ đề, không lấy gì từ hình nền, nhẹ nhất.
    Solid,
    /// Chừa chỗ cho Việc 27 (Kính lỏng, chỉ dùng GPU). Nhận được từ cấu hình nhưng chưa hiện trong danh sách.
    LiquidGlass,
}

impl Material {
    /// Bốn lựa chọn hiện trong Cài đặt → Giao diện (chưa hiện `KinhLong`).
    pub const VISIBLE: [Self; 4] = [Self::Wallpaper, Self::WallpaperVivid, Self::FrostedGlass, Self::Solid];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Wallpaper => "wallpaper",
            Self::WallpaperVivid => "wallpaper_vivid",
            Self::FrostedGlass => "frosted_glass",
            Self::Solid => "solid",
            Self::LiquidGlass => "liquid_glass",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Wallpaper => crate::t!("Theo hình nền", "Wallpaper"),
            Self::WallpaperVivid => crate::t!("Theo hình nền, đậm màu", "Vivid wallpaper"),
            Self::FrostedGlass => crate::t!("Kính mờ", "Frosted glass"),
            Self::Solid => crate::t!("Màu đơn", "Solid"),
            Self::LiquidGlass => crate::t!("Kính lỏng", "Liquid glass"),
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Self::Wallpaper => crate::t!("Lấy tông màu nhẹ từ hình nền từng màn hình, hài hoà và nhẹ máy.", "Use a subtle tint from each wallpaper with low CPU use."),
            Self::WallpaperVivid => crate::t!("Lấy tông màu từ hình nền với sắc độ đậm và rõ hơn.", "Use richer colors from the wallpaper."),
            Self::FrostedGlass => crate::t!("Làm mờ trực tiếp những gì ở phía sau thanh, bảng, thẻ và Start.", "Blur the background of the bar, panels, cards and Start."),
            Self::Solid => crate::t!("Giữ đúng màu của chủ đề, không pha hình nền và nhẹ nhất.", "Use the theme color. Lowest resource use."),
            Self::LiquidGlass => crate::t!("Bẻ cong và làm mờ nền phía sau bằng GPU (sắp ra mắt).", "Bend and blur with the GPU (coming soon)."),
        }
    }

    const fn to_u8(self) -> u8 {
        match self {
            Self::Wallpaper => 0,
            Self::WallpaperVivid => 1,
            Self::FrostedGlass => 2,
            Self::Solid => 3,
            Self::LiquidGlass => 4,
        }
    }

    const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Wallpaper),
            1 => Some(Self::WallpaperVivid),
            2 => Some(Self::FrostedGlass),
            3 => Some(Self::Solid),
            _ => None,
        }
    }
}

/// Mức bo góc khung.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Corners {
    Square,
    #[default]
    Medium,
    Round,
}

impl Corners {
    pub const ALL: [Self; 3] = [Self::Square, Self::Medium, Self::Round];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Square => "square",
            Self::Medium => "medium",
            Self::Round => "round",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Square => crate::t!("Vuông vắn", "Square"),
            Self::Medium => crate::t!("Vừa", "Medium"),
            Self::Round => crate::t!("Tròn", "Round"),
        }
    }

    /// Hệ số nhân bán kính góc ở chỗ dựng khung. Hình tròn và viên thuốc luôn giữ tròn.
    pub const fn factor(self) -> f32 {
        match self {
            Self::Square => 0.42,
            Self::Medium => 1.0,
            Self::Round => 1.35,
        }
    }

    const fn to_u8(self) -> u8 {
        match self {
            Self::Medium => 0,
            Self::Square => 1,
            Self::Round => 2,
        }
    }

    const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Medium),
            1 => Some(Self::Square),
            2 => Some(Self::Round),
            _ => None,
        }
    }
}

/// Thông số ba thanh kéo cho chất liệu Kính mờ (`0..=100`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GlassTune {
    /// Độ mờ Gaussian Blur (`0..=100`, mặc định `60`).
    pub blur: u8,
    /// Độ phủ màu nền tối lên lớp kính (`0..=100`, mặc định `65`).
    pub opacity: u8,
    /// Độ đậm sắc màu phủ (`0..=100`, mặc định `50`).
    pub tint: u8,
}

impl Default for GlassTune {
    fn default() -> Self {
        Self { blur: 60, opacity: 65, tint: 50 }
    }
}

impl GlassTune {
    /// Độ lệch chuẩn Gaussian Blur (DIP) gửi cho `Windows.UI.Composition`.
    pub fn blur_sigma(self) -> f32 {
        let v = f32::from(self.blur.min(100)) / 100.0;
        4.0 + v * 26.0
    }

    /// Độ đục lớp phủ màu trên kính mờ (`0.0..=0.76`, mặc định 65 cho đúng `0.62`). Kéo về 0 là trong suốt.
    pub fn wash_alpha(self) -> f32 {
        let v = f32::from(self.opacity.min(100)) / 100.0;
        if v < 0.65 { v / 0.65 * 0.62 } else { 0.62 + (v - 0.65) * 0.40 }
    }

    /// Hệ số nhân độ bão hoà màu phủ trên kính (`0.0..=2.0`, `50` giữ nguyên).
    pub fn chroma_scale(self) -> f32 {
        f32::from(self.tint.min(100)) / 50.0
    }
}

/// Một bộ chủ đề có sẵn (2 bộ mặc định của Pilune + 14 chủ đề tối từ rustyfiles MIT).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Preset {
    pub id: &'static str,
    pub name: &'static str,
    /// `None` chỉ dùng cho `Theo hình nền`.
    pub deep: Option<Color>,
    pub top: Option<Color>,
    pub accent: Option<Color>,
}

/// 16 chủ đề có sẵn: Theo hình nền, Đen tuyền và 14 chủ đề tối của rustyfiles (MIT, Özer Güzel).
pub static PRESETS: crate::lang::Table<Preset> = crate::lang::table!(label, [
    Preset { id: WALLPAPER_ID, name: label("Theo hình nền", "Wallpaper"), deep: None, top: None, accent: None },
    Preset {
        id: OLED_ID,
        name: label("Đen tuyền", "Pure black"),
        deep: Some(Color::rgb(0x000000)),
        top: Some(Color::rgb(0x000000)),
        accent: Some(Color::rgb(0x8ab4ff)),
    },
    Preset {
        id: "deep-tide",
        name: "Deep Tide",
        deep: Some(Color::rgb(0x0e1a24)),
        top: Some(Color::rgb(0x152633)),
        accent: Some(Color::rgb(0x3dd6c6)),
    },
    Preset {
        id: "glacier",
        name: "Glacier",
        deep: Some(Color::rgb(0x14191f)),
        top: Some(Color::rgb(0x1b222a)),
        accent: Some(Color::rgb(0x7faef5)),
    },
    Preset {
        id: "charcoal",
        name: "Charcoal",
        deep: Some(Color::rgb(0x1b1c1f)),
        top: Some(Color::rgb(0x232428)),
        accent: Some(Color::rgb(0xf0a64a)),
    },
    Preset {
        id: "ink",
        name: "Ink",
        deep: Some(Color::rgb(0x12151c)),
        top: Some(Color::rgb(0x1a1f29)),
        accent: Some(Color::rgb(0x6e9bff)),
    },
    Preset {
        id: "vampire",
        name: "Vampire",
        deep: Some(Color::rgb(0x1e1a24)),
        top: Some(Color::rgb(0x29232f)),
        accent: Some(Color::rgb(0xff5c8a)),
    },
    Preset {
        id: "fjord",
        name: "Fjord",
        deep: Some(Color::rgb(0x262b35)),
        top: Some(Color::rgb(0x2f3541)),
        accent: Some(Color::rgb(0x8cc4d8)),
    },
    Preset {
        id: "sage",
        name: "Sage",
        deep: Some(Color::rgb(0x1a201c)),
        top: Some(Color::rgb(0x232b25)),
        accent: Some(Color::rgb(0x6fcf97)),
    },
    Preset {
        id: "graphite",
        name: "Graphite",
        deep: Some(Color::rgb(0x202226)),
        top: Some(Color::rgb(0x2a2c31)),
        accent: Some(Color::rgb(0x7cc4b8)),
    },
    Preset {
        id: "onyx",
        name: "Onyx",
        deep: Some(Color::rgb(0x19181a)),
        top: Some(Color::rgb(0x222024)),
        accent: Some(Color::rgb(0xe3b964)),
    },
    Preset {
        id: "smoke",
        name: "Smoke",
        deep: Some(Color::rgb(0x26262a)),
        top: Some(Color::rgb(0x303035)),
        accent: Some(Color::rgb(0xb4a2ff)),
    },
    Preset {
        id: "espresso",
        name: "Espresso",
        deep: Some(Color::rgb(0x211c19)),
        top: Some(Color::rgb(0x2b2521)),
        accent: Some(Color::rgb(0xe08a5a)),
    },
    Preset {
        id: "obsidian",
        name: "Obsidian",
        deep: Some(Color::rgb(0x15141b)),
        top: Some(Color::rgb(0x1e1c26)),
        accent: Some(Color::rgb(0x9d7cff)),
    },
    Preset {
        id: "carbon",
        name: "Carbon",
        deep: Some(Color::rgb(0x1c1c1c)),
        top: Some(Color::rgb(0x252525)),
        accent: Some(Color::rgb(0xa3d96b)),
    },
    Preset {
        id: "storm",
        name: "Storm",
        deep: Some(Color::rgb(0x1e2228)),
        top: Some(Color::rgb(0x272c33)),
        accent: Some(Color::rgb(0x6cb8f0)),
    },
]);

/// Hàng lọc nhanh trong Kho chủ đề.
pub const CATALOG_FILTERS: [&str; 12] = [
    "Catppuccin",
    "Nord",
    "Dracula",
    "Tokyo Night",
    "Gruvbox",
    "Rosé Pine",
    "One Dark",
    "Everforest",
    "Kanagawa",
    "Night Owl",
    "Monokai",
    "GitHub",
];

/// Một mục trong Kho chủ đề nhúng sẵn (từ `themes.json` của rustyfiles).
#[derive(Clone, Debug, PartialEq)]
pub struct CatalogEntry {
    pub id: String,
    pub name: String,
    pub author: String,
    pub deep: Color,
    pub top: Color,
    pub accent: Color,
}

/// Chủ đề riêng do người dùng lưu trong `%APPDATA%\Pilune\themes.toml`.
#[derive(Clone, Debug, PartialEq)]
pub struct CustomTheme {
    pub id: String,
    pub name: String,
    pub top: Option<Color>,
    pub deep: Option<Color>,
    pub accent: Option<Color>,
    pub corners: Corners,
    pub thin_border: bool,
}

/// Dữ liệu một chủ đề đã ghép sẵn để áp lên [`crate::color::Theme`].
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub id: String,
    pub wallpaper_base: bool,
    pub oled_pure: bool,
    pub top: Option<Color>,
    pub deep: Option<Color>,
    pub accent: Option<Color>,
    pub accent_override: Option<Color>,
    pub material: Material,
    pub glass: GlassTune,
    pub corners: Corners,
    pub thin_border: bool,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            id: WALLPAPER_ID.into(),
            wallpaper_base: true,
            oled_pure: false,
            top: None,
            deep: None,
            accent: None,
            accent_override: None,
            material: Material::Wallpaper,
            glass: GlassTune::default(),
            corners: Corners::Medium,
            thin_border: false,
        }
    }
}

impl Look {
    /// Ghép cấu hình `[appearance]`, `[color] accent` và danh sách chủ đề riêng thành `Look`.
    /// Không cấp phát toàn bộ Kho chủ đề: nếu đang dùng bộ `store:<id>` thì chỉ quét thẳng slice tĩnh để lấy một mục.
    pub fn resolve(cfg: &Config, custom: &[CustomTheme]) -> Self {
        let g = &cfg.appearance;
        let id = if g.theme.trim().is_empty() { WALLPAPER_ID } else { g.theme.trim() };
        let (wallpaper_base, oled_pure, mut top, mut deep, accent) = if id == WALLPAPER_ID {
            (true, false, None, None, None)
        } else if let Some(p) = preset(id) {
            (false, p.id == OLED_ID, p.top, p.deep, p.accent)
        } else if let Some(rest) = id.strip_prefix(CATALOG_PREFIX)
            && let Some(e) = find_catalog(rest)
        {
            (false, false, Some(e.top), Some(e.deep), Some(e.accent))
        } else if let Some(rest) = id.strip_prefix(CUSTOM_PREFIX)
            && let Some(c) = custom.iter().find(|c| c.id == rest)
        {
            (c.top.is_none() && c.deep.is_none(), false, c.top, c.deep, c.accent)
        } else {
            (true, false, None, None, None)
        };
        if let Some(c) = hex(&g.background_top) {
            top = Some(c);
        }
        if let Some(c) = hex(&g.background_bottom) {
            deep = Some(c);
        }
        let accent_override = hex(&cfg.color.accent);
        let material = if g.material == Material::Wallpaper && g.glass {
            Material::FrostedGlass
        } else {
            g.material
        };
        let glass = GlassTune {
            blur: g.glass_blur.min(100),
            opacity: g.glass_tint.min(100),
            tint: g.glass_saturation.min(100),
        };
        Self {
            id: id.into(),
            wallpaper_base: wallpaper_base && top.is_none() && deep.is_none(),
            oled_pure: oled_pure && hex(&g.background_top).is_none() && hex(&g.background_bottom).is_none(),
            top,
            deep,
            accent,
            accent_override,
            material,
            glass,
            corners: g.corners,
            thin_border: g.thin_border,
        }
    }

    /// Trả `true` khi là trạng thái mặc định thuần (Theo hình nền, không chỉnh gì thêm) để giữ sai lệch 0 điểm ảnh.
    pub fn is_plain_wallpaper(&self) -> bool {
        self.wallpaper_base
            && self.top.is_none()
            && self.deep.is_none()
            && self.accent.is_none()
            && self.accent_override.is_none()
            && self.material == Material::Wallpaper
            && self.corners == Corners::Medium
            && !self.thin_border
    }

    /// Chuyển thành dữ liệu gọn để mã hoá chuỗi chia sẻ `pilune-1:…`.
    pub fn to_share(&self) -> ShareLook {
        ShareLook {
            top: self.top,
            deep: self.deep,
            accent: self.accent_override.or(self.accent),
            material: if self.material == Material::LiquidGlass { Material::FrostedGlass } else { self.material },
            glass: self.glass,
            corners: self.corners,
            thin_border: self.thin_border,
        }
    }
}

/// Dữ liệu gọn để mã hoá thành chuỗi `pilune-1:…` (chỉ chứa màu và số).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShareLook {
    pub top: Option<Color>,
    pub deep: Option<Color>,
    pub accent: Option<Color>,
    pub material: Material,
    pub glass: GlassTune,
    pub corners: Corners,
    pub thin_border: bool,
}

/// Tìm bộ chủ đề có sẵn theo mã.
pub fn preset(id: &str) -> Option<&'static Preset> {
    PRESETS.iter().find(|p| p.id == id)
}

/// Số mục trong Kho chủ đề nhúng sẵn (đọc 2 byte đầu, không cấp phát RAM).
pub fn catalog_count() -> usize {
    if CATALOG_BIN.len() < 6 || &CATALOG_BIN[..4] != b"PLK1" {
        return 0;
    }
    u16::from_le_bytes([CATALOG_BIN[4], CATALOG_BIN[5]]) as usize
}

/// Duyệt từng bản ghi trong mảng nhị phân nhúng sẵn mà không cấp phát `Vec`.
fn scan_catalog(mut f: impl FnMut(&str, &str, &str, Color, Color, Color) -> bool) {
    if CATALOG_BIN.len() < 6 || &CATALOG_BIN[..4] != b"PLK1" {
        return;
    }
    let count = u16::from_le_bytes([CATALOG_BIN[4], CATALOG_BIN[5]]) as usize;
    let mut off = 6usize;
    let take_str = |off: &mut usize| -> Option<&'static str> {
        let len = usize::from(*CATALOG_BIN.get(*off)?);
        *off += 1;
        let end = off.checked_add(len)?;
        let s = std::str::from_utf8(CATALOG_BIN.get(*off..end)?).ok()?;
        *off = end;
        Some(s)
    };
    for _ in 0..count {
        if off + 9 > CATALOG_BIN.len() {
            break;
        }
        let deep = Color { r: CATALOG_BIN[off], g: CATALOG_BIN[off + 1], b: CATALOG_BIN[off + 2], a: 1.0 };
        let top = Color { r: CATALOG_BIN[off + 3], g: CATALOG_BIN[off + 4], b: CATALOG_BIN[off + 5], a: 1.0 };
        let accent = Color { r: CATALOG_BIN[off + 6], g: CATALOG_BIN[off + 7], b: CATALOG_BIN[off + 8], a: 1.0 };
        off += 9;
        let (Some(id), Some(name), Some(author)) = (take_str(&mut off), take_str(&mut off), take_str(&mut off)) else {
            break;
        };
        if !f(id, name, author, deep, top, accent) {
            break;
        }
    }
}

/// Chỉ gọi khi người dùng mở Kho chủ đề; đóng kho là thả `Vec` để trả RAM.
pub fn load_catalog() -> Vec<CatalogEntry> {
    let mut out = Vec::with_capacity(catalog_count());
    scan_catalog(|id, name, author, deep, top, accent| {
        out.push(CatalogEntry {
            id: id.into(),
            name: name.into(),
            author: author.into(),
            deep,
            top,
            accent,
        });
        true
    });
    out
}

/// Tìm đúng một chủ đề trong kho theo `id` mà không tải cả danh sách vào RAM.
pub fn find_catalog(want: &str) -> Option<CatalogEntry> {
    let mut found = None;
    scan_catalog(|id, name, author, deep, top, accent| {
        if id == want {
            found = Some(CatalogEntry {
                id: id.into(),
                name: name.into(),
                author: author.into(),
                deep,
                top,
                accent,
            });
            false
        } else {
            true
        }
    });
    found
}

/// Gấp chữ thường không dấu đơn giản (ASCII + dấu Latin phổ biến như `é`, tiếng Việt) để tìm nhanh tên và tác giả.
fn fold_query(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars().flat_map(char::to_lowercase) {
        let base = match ch {
            'à' | 'á' | 'ả' | 'ã' | 'ạ' | 'ă' | 'ằ' | 'ắ' | 'ẳ' | 'ẵ' | 'ặ' | 'â' | 'ầ' | 'ấ' | 'ẩ' | 'ẫ' | 'ậ'
            | 'ä' | 'å' => 'a',
            'è' | 'é' | 'ẻ' | 'ẽ' | 'ẹ' | 'ê' | 'ề' | 'ế' | 'ể' | 'ễ' | 'ệ' | 'ë' => 'e',
            'ì' | 'í' | 'ỉ' | 'ĩ' | 'ị' | 'î' | 'ï' => 'i',
            'ò' | 'ó' | 'ỏ' | 'õ' | 'ọ' | 'ô' | 'ồ' | 'ố' | 'ổ' | 'ỗ' | 'ộ' | 'ơ' | 'ờ' | 'ớ' | 'ở' | 'ỡ' | 'ợ'
            | 'ö' | 'ø' => 'o',
            'ù' | 'ú' | 'ủ' | 'ũ' | 'ụ' | 'ư' | 'ừ' | 'ứ' | 'ử' | 'ữ' | 'ự' | 'û' | 'ü' => 'u',
            'ỳ' | 'ý' | 'ỷ' | 'ỹ' | 'ỵ' | 'ÿ' => 'y',
            'đ' => 'd',
            'ñ' => 'n',
            'ç' => 'c',
            _ => ch,
        };
        out.push(base);
    }
    out
}

/// Kiểm tra một mục trong Kho chủ đề có khớp ô tìm (theo tên hoặc tác giả, không phân biệt hoa/thường và dấu).
pub fn matches_catalog(entry: &CatalogEntry, query: &str) -> bool {
    let q = fold_query(query.trim());
    if q.is_empty() {
        return true;
    }
    let name = fold_query(&entry.name);
    let author = fold_query(&entry.author);
    q.split_whitespace().all(|tok| name.contains(tok) || author.contains(tok))
}

// ---- Tương phản WCAG 2.1 ----

fn srgb_to_linear(v: u8) -> f32 {
    let s = f32::from(v) / 255.0;
    if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
}

/// Độ sáng tương đối WCAG 2.1 (`0.0..=1.0`).
pub fn luminance(c: Color) -> f32 {
    0.2126 * srgb_to_linear(c.r) + 0.7152 * srgb_to_linear(c.g) + 0.0722 * srgb_to_linear(c.b)
}

/// Tỉ lệ tương phản WCAG 2.1 giữa hai màu đặc (`1.0..=21.0`).
pub fn contrast_ratio(a: Color, b: Color) -> f32 {
    let la = luminance(a);
    let lb = luminance(b);
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// Trộn màu có alpha `fg` lên nền đặc `bg`.
pub fn blend_over(fg: Color, bg: Color) -> Color {
    let a = fg.a.clamp(0.0, 1.0);
    let mix = |f: u8, b: u8| (f32::from(f) * a + f32::from(b) * (1.0 - a)).round().clamp(0.0, 255.0) as u8;
    Color { r: mix(fg.r, bg.r), g: mix(fg.g, bg.g), b: mix(fg.b, bg.b), a: 1.0 }
}

/// Nền đạt chuẩn cho chữ trắng (>= 4,5:1) và chữ phụ xám (>= 3:1).
pub fn bg_contrast_ok(bg: Color) -> bool {
    let bg = bg.alpha(1.0);
    contrast_ratio(WHITE, bg) >= 4.5 && contrast_ratio(blend_over(MUTED, bg), bg) >= 3.0
}

/// Hạ độ sáng nếu màu nền quá sáng, giữ nguyên sắc (hue) và độ bão hoà. Trả `(màu mới, đã_hạ_sáng)`.
pub fn clamp_bg(c: Color) -> (Color, bool) {
    let opaque = c.alpha(1.0);
    if bg_contrast_ok(opaque) {
        return (opaque, false);
    }
    let (h, s, l) = rgb_to_hsl(opaque.r, opaque.g, opaque.b);
    let mut lo = 0.0_f32;
    let mut hi = l;
    for _ in 0..18 {
        let mid = (lo + hi) * 0.5;
        if bg_contrast_ok(hsl_to_color(h, s, mid)) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let out = hsl_to_color(h, s, lo);
    if bg_contrast_ok(out) {
        (out, true)
    } else {
        (hsl_to_color(h, s, (lo - 0.01).max(0.0)), true)
    }
}

/// Đảm bảo màu nhấn đạt tương phản >= 3:1 trên cả `top` và `deep`, nâng nhẹ độ sáng nếu cần, giữ nguyên sắc.
pub fn clamp_accent(accent: Color, top: Color, deep: Color) -> Color {
    let opaque = accent.alpha(1.0);
    let ok = |c: Color| contrast_ratio(c, top) >= 3.0 && contrast_ratio(c, deep) >= 3.0;
    if ok(opaque) {
        return opaque;
    }
    let (h, s, l) = rgb_to_hsl(opaque.r, opaque.g, opaque.b);
    let mut lo = l;
    let mut hi = 0.96_f32;
    for _ in 0..18 {
        let mid = (lo + hi) * 0.5;
        if ok(hsl_to_color(h, s, mid)) {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    let out = hsl_to_color(h, s, hi);
    if ok(out) { out } else { WHITE }
}

// ---- Mã chia sẻ `pilune-1:…` (chỉ màu và số, 16 byte nhị phân -> 22 ký tự base64url) ----

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

fn b64_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity((bytes.len() * 4).div_ceil(3));
    let mut i = 0;
    while i < bytes.len() {
        let b0 = u32::from(bytes[i]);
        let b1 = bytes.get(i + 1).copied().map(u32::from);
        let b2 = bytes.get(i + 2).copied().map(u32::from);
        let n = (b0 << 16) | (b1.unwrap_or(0) << 8) | b2.unwrap_or(0);
        out.push(B64[((n >> 18) & 63) as usize] as char);
        out.push(B64[((n >> 12) & 63) as usize] as char);
        if b1.is_some() {
            out.push(B64[((n >> 6) & 63) as usize] as char);
        }
        if b2.is_some() {
            out.push(B64[(n & 63) as usize] as char);
        }
        i += 3;
    }
    out
}

fn b64_val(b: u8) -> Option<u8> {
    match b {
        b'A'..=b'Z' => Some(b - b'A'),
        b'a'..=b'z' => Some(b - b'a' + 26),
        b'0'..=b'9' => Some(b - b'0' + 52),
        b'-' => Some(62),
        b'_' => Some(63),
        _ => None,
    }
}

fn b64_decode(s: &str) -> Option<Vec<u8>> {
    if !s.is_ascii() {
        return None;
    }
    let bytes = s.as_bytes();
    if bytes.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() * 3 / 4);
    let mut i = 0;
    while i < bytes.len() {
        let v0 = u32::from(b64_val(bytes[i])?);
        let v1 = u32::from(b64_val(*bytes.get(i + 1)?)?);
        out.push(((v0 << 2) | (v1 >> 4)) as u8);
        if let Some(&b2) = bytes.get(i + 2) {
            let v2 = u32::from(b64_val(b2)?);
            out.push((((v1 & 0x0f) << 4) | (v2 >> 2)) as u8);
            if let Some(&b3) = bytes.get(i + 3) {
                let v3 = u32::from(b64_val(b3)?);
                out.push((((v2 & 0x03) << 6) | v3) as u8);
            } else if v2 & 0x03 != 0 {
                return None;
            }
        } else if v1 & 0x0f != 0 {
            return None;
        }
        i += 4;
    }
    Some(out)
}

fn checksum16(bytes: &[u8]) -> u16 {
    let mut h = 0x811c_9dc5u32;
    for &b in bytes {
        h = (h ^ u32::from(b)).wrapping_mul(0x0100_0193);
    }
    ((h >> 16) ^ (h & 0xffff)) as u16
}

/// Mã hoá thành một dòng ngắn `pilune-1:…` chỉ gồm màu và số.
pub fn encode_share(s: &ShareLook) -> String {
    let mut flags = 0u8;
    if s.top.is_some() {
        flags |= 1 << 0;
    }
    if s.deep.is_some() {
        flags |= 1 << 1;
    }
    if s.accent.is_some() {
        flags |= 1 << 2;
    }
    if s.thin_border {
        flags |= 1 << 3;
    }
    flags |= (s.corners.to_u8() & 0x03) << 4;

    let mat = match s.material {
        Material::LiquidGlass => Material::FrostedGlass.to_u8(),
        m => m.to_u8(),
    };
    let rgb = |c: Option<Color>| c.map_or([0, 0, 0], |c| [c.r, c.g, c.b]);
    let [tr, tg, tb] = rgb(s.top);
    let [dr, dg, db] = rgb(s.deep);
    let [ar, ag, ab] = rgb(s.accent);

    let mut raw = [0u8; 16];
    raw[0] = flags;
    raw[1] = mat;
    raw[2] = tr;
    raw[3] = tg;
    raw[4] = tb;
    raw[5] = dr;
    raw[6] = dg;
    raw[7] = db;
    raw[8] = ar;
    raw[9] = ag;
    raw[10] = ab;
    raw[11] = s.glass.blur.min(100);
    raw[12] = s.glass.opacity.min(100);
    raw[13] = s.glass.tint.min(100);
    let sum = checksum16(&raw[..14]).to_le_bytes();
    raw[14] = sum[0];
    raw[15] = sum[1];

    format!("{SHARE_PREFIX}{}", b64_encode(&raw))
}

/// Giải mã chuỗi `pilune-1:…`. Không bao giờ panic với mọi đầu vào.
pub fn decode_share(input: &str) -> Result<ShareLook, String> {
    if input.len() > MAX_SHARE_LEN * 4 {
        return Err(crate::t!("Mã chủ đề quá dài (tối đa 128 ký tự).", "Theme code too long (128 characters max)").into());
    }
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(crate::t!("Chưa có mã chủ đề để dán.", "No theme code to paste").into());
    }
    if trimmed.len() > MAX_SHARE_LEN {
        return Err(crate::t!("Mã chủ đề quá dài (tối đa 128 ký tự).", "Theme code too long (128 characters max)").into());
    }
    if trimmed.bytes().any(|b| !b.is_ascii_graphic()) {
        return Err(crate::t!("Mã chủ đề chứa ký tự không hợp lệ.", "Invalid theme code characters").into());
    }
    let Some(after_brand) = trimmed.strip_prefix("pilune-") else {
        return Err(crate::t!("Không phải mã chủ đề của Pilune (phải bắt đầu bằng pilune-1:).", "Pilune codes must start with pilune-1:").into());
    };
    let Some((ver, payload)) = after_brand.split_once(':') else {
        return Err(crate::t!("Mã chủ đề bị thiếu dấu hai chấm sau phiên bản.", "Missing colon after the version").into());
    };
    if ver != "1" {
        return Err(crate::tf!("Phiên bản mã pilune-{ver} không được hỗ trợ (chỉ nhận pilune-1).", "Unsupported pilune-{ver} code. Use pilune-1."));
    }
    let Some(raw) = b64_decode(payload) else {
        return Err(crate::t!("Mã chủ đề sai định dạng hoặc bị cắt mất ký tự.", "Invalid or incomplete theme code").into());
    };
    if raw.len() != 16 {
        return Err(crate::t!("Mã chủ đề thiếu hoặc thừa dữ liệu.", "Wrong amount of theme data").into());
    }
    let want = checksum16(&raw[..14]);
    let got = u16::from_le_bytes([raw[14], raw[15]]);
    if want != got {
        return Err(crate::t!("Mã chủ đề bị sai hoặc chép không đủ (không khớp mã kiểm tra).", "Incomplete or invalid code (checksum mismatch)").into());
    }
    let flags = raw[0];
    if flags & 0b1100_0000 != 0 {
        return Err(crate::t!("Mã chủ đề chứa cờ không hợp lệ.", "Invalid theme flags").into());
    }
    let Some(corners) = Corners::from_u8((flags >> 4) & 0x03) else {
        return Err(crate::t!("Mức bo góc trong mã không hợp lệ.", "Invalid corner radius").into());
    };
    let Some(material) = Material::from_u8(raw[1]) else {
        return Err(crate::t!("Chất liệu nền trong mã không hợp lệ.", "Invalid background material").into());
    };
    if raw[11] > 100 || raw[12] > 100 || raw[13] > 100 {
        return Err(crate::t!("Thông số kính mờ trong mã vượt quá 0–100.", "Glass settings must be within 0–100").into());
    }
    let top = (flags & 1 != 0).then_some(Color { r: raw[2], g: raw[3], b: raw[4], a: 1.0 });
    let deep = (flags & 2 != 0).then_some(Color { r: raw[5], g: raw[6], b: raw[7], a: 1.0 });
    let accent = (flags & 4 != 0).then_some(Color { r: raw[8], g: raw[9], b: raw[10], a: 1.0 });
    Ok(ShareLook {
        top,
        deep,
        accent,
        material,
        glass: GlassTune { blur: raw[11], opacity: raw[12], tint: raw[13] },
        corners,
        thin_border: flags & 8 != 0,
    })
}

// ---- Chủ đề riêng (`%APPDATA%\Pilune\themes.toml`) ----

#[derive(Default, Deserialize)]
#[serde(default)]
struct CustomFile {
    themes: Vec<CustomRow>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct CustomRow {
    id: String,
    name: String,
    background_top: String,
    background_bottom: String,
    accent: String,
    corners: Corners,
    thin_border: bool,
}

/// Đọc danh sách chủ đề riêng từ nội dung `themes.toml`. File hỏng thì trả rỗng, không làm sập app.
pub fn parse_custom_themes(text: &str) -> Vec<CustomTheme> {
    let src = text.strip_prefix('\u{feff}').unwrap_or(text);
    let Ok(file) = toml_edit::de::from_str::<CustomFile>(src) else {
        return Vec::new();
    };
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for r in file.themes {
        let id = r.id.trim().to_string();
        let name = r.name.trim().to_string();
        if id.is_empty() || name.is_empty() || !seen.insert(id.clone()) {
            continue;
        }
        out.push(CustomTheme {
            id,
            name,
            top: hex(&r.background_top),
            deep: hex(&r.background_bottom),
            accent: hex(&r.accent),
            corners: r.corners,
            thin_border: r.thin_border,
        });
    }
    out
}

/// Ghi danh sách chủ đề riêng ra chuỗi TOML gọn để lưu `%APPDATA%\Pilune\themes.toml`.
pub fn format_custom_themes(list: &[CustomTheme]) -> String {
    let mut doc = toml_edit::DocumentMut::new();
    let mut arr = toml_edit::ArrayOfTables::new();
    for t in list {
        let mut tbl = toml_edit::Table::new();
        tbl.insert("id", toml_edit::value(t.id.as_str()));
        tbl.insert("name", toml_edit::value(t.name.as_str()));
        if let Some(c) = t.top {
            tbl.insert("background_top", toml_edit::value(hex_string(c)));
        }
        if let Some(c) = t.deep {
            tbl.insert("background_bottom", toml_edit::value(hex_string(c)));
        }
        if let Some(c) = t.accent {
            tbl.insert("accent", toml_edit::value(hex_string(c)));
        }
        tbl.insert("corners", toml_edit::value(t.corners.key()));
        tbl.insert("thin_border", toml_edit::value(t.thin_border));
        arr.push(tbl);
    }
    if !arr.is_empty() {
        doc.insert("themes", toml_edit::Item::ArrayOfTables(arr));
    }
    format!("# Chủ đề riêng của Pilune (%APPDATA%\\Pilune\\themes.toml).\n{doc}")
}

/// Tạo mã duy nhất (chỉ ASCII thường và gạch nối) cho chủ đề riêng mới.
pub fn unique_custom_id(name: &str, existing: &[CustomTheme]) -> String {
    let folded = fold_query(name);
    let mut slug = String::new();
    let mut prev_dash = false;
    for ch in folded.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch);
            prev_dash = false;
        } else if !prev_dash && !slug.is_empty() {
            slug.push('-');
            prev_dash = true;
        }
        if slug.len() >= 28 {
            break;
        }
    }
    let base = slug.trim_matches('-');
    let base = if base.is_empty() { "themes" } else { base };
    if !existing.iter().any(|t| t.id == base) {
        return base.into();
    }
    for n in 2..10_000 {
        let cand = format!("{base}-{n}");
        if !existing.iter().any(|t| t.id == cand) {
            return cand;
        }
    }
    format!("{base}-x")
}

pub fn hex_string(c: Color) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lcg(seed: &mut u64) -> u64 {
        *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        *seed
    }

    #[test]
    fn presets_and_catalog_have_expected_entries_and_filters() {
        assert_eq!(PRESETS.len(), 16);
        assert_eq!(PRESETS[0].id, WALLPAPER_ID);
        assert_eq!(PRESETS[1].id, OLED_ID);
        assert_eq!(preset("deep-tide").unwrap().name, "Deep Tide");
        assert!(catalog_count() >= 1200);

        let all = load_catalog();
        assert_eq!(all.len(), catalog_count());
        assert!(all.iter().all(|e| bg_contrast_ok(e.top) && bg_contrast_ok(e.deep)));
        let first = &all[0];
        assert_eq!(find_catalog(&first.id).as_ref(), Some(first));
        for f in CATALOG_FILTERS {
            assert!(all.iter().any(|e| matches_catalog(e, f)), "thiếu kết quả cho bộ lọc {f}");
        }
        // Tìm không dấu vẫn khớp "Rosé Pine".
        assert!(all.iter().any(|e| matches_catalog(e, "rose pine")));
    }

    #[test]
    fn contrast_holds_for_all_presets_catalog_and_500_random_colors() {
        for p in &PRESETS {
            if let (Some(top), Some(deep), Some(accent)) = (p.top, p.deep, p.accent) {
                let (ct, _) = clamp_bg(top);
                let (cd, _) = clamp_bg(deep);
                let ca = clamp_accent(accent, ct, cd);
                assert!(bg_contrast_ok(ct), "preset {} top không đủ tương phản", p.id);
                assert!(bg_contrast_ok(cd), "preset {} deep không đủ tương phản", p.id);
                assert!(contrast_ratio(ca, ct) >= 3.0 && contrast_ratio(ca, cd) >= 3.0);
            }
        }
        for e in load_catalog() {
            let (ct, _) = clamp_bg(e.top);
            let (cd, _) = clamp_bg(e.deep);
            let ca = clamp_accent(e.accent, ct, cd);
            assert!(bg_contrast_ok(ct), "kho {} top không đủ tương phản", e.id);
            assert!(bg_contrast_ok(cd), "kho {} deep không đủ tương phản", e.id);
            assert!(contrast_ratio(ca, ct) >= 3.0 && contrast_ratio(ca, cd) >= 3.0);
        }
        // 500 màu ngẫu nhiên từ sáng chói tới đen thẫm đều phải đạt chuẩn tương phản.
        let mut seed = 0x5eed_cafe_1234_5678u64;
        for i in 0..500 {
            let r = (lcg(&mut seed) >> 32) as u8;
            let g = (lcg(&mut seed) >> 32) as u8;
            let b = (lcg(&mut seed) >> 32) as u8;
            let c = Color { r, g, b, a: 1.0 };
            let (clamped, darkened) = clamp_bg(c);
            assert!(bg_contrast_ok(clamped), "màu #{i} ({c:?}) sau hạ sáng ({clamped:?}) không đủ tương phản");
            if bg_contrast_ok(c) {
                assert!(!darkened);
                assert_eq!(clamped, c);
            } else {
                assert!(darkened);
            }
            let ac = clamp_accent(c, clamped, Color::rgb(0x0a0a0a));
            assert!(contrast_ratio(ac, clamped) >= 3.0, "màu nhấn #{i} ({ac:?}) trên ({clamped:?}) < 3:1");
        }
    }

    #[test]
    fn share_code_roundtrip_validation_and_1000_fuzz_inputs() {
        let cases = [
            ShareLook {
                top: None,
                deep: None,
                accent: None,
                material: Material::Wallpaper,
                glass: GlassTune::default(),
                corners: Corners::Medium,
                thin_border: false,
            },
            ShareLook {
                top: Some(Color::rgb(0x152633)),
                deep: Some(Color::rgb(0x0e1a24)),
                accent: Some(Color::rgb(0x3dd6c6)),
                material: Material::FrostedGlass,
                glass: GlassTune { blur: 80, opacity: 55, tint: 70 },
                corners: Corners::Round,
                thin_border: true,
            },
            ShareLook {
                top: Some(Color::rgb(0x000000)),
                deep: Some(Color::rgb(0x000000)),
                accent: Some(Color::rgb(0xff5c8a)),
                material: Material::Solid,
                glass: GlassTune { blur: 0, opacity: 100, tint: 0 },
                corners: Corners::Square,
                thin_border: false,
            },
        ];
        for c in cases {
            let code = encode_share(&c);
            assert!(code.starts_with(SHARE_PREFIX));
            assert!(code.len() <= 40, "mã quá dài: {code}");
            assert!(code.is_ascii());
            assert_eq!(decode_share(&code).unwrap(), c);
        }
        assert!(decode_share("").is_err());
        assert!(decode_share(&"a".repeat(200)).is_err());
        assert!(decode_share("pilune-2:AAAAAAAAAAAAAAAAAAAAAA").is_err());
        assert!(decode_share("not-pilune:123").is_err());
        let mut tampered = encode_share(&cases[1]);
        let last = tampered.pop().unwrap();
        tampered.push(if last == 'A' { 'B' } else { 'A' });
        assert!(decode_share(&tampered).is_err());

        // 1.000 chuỗi ngẫu nhiên (kể cả Unicode nhiều byte, ký tự điều khiển) không bao giờ panic.
        let mut seed = 0xdead_beef_c0de_9999u64;
        let alphabet = ['a', 'Z', '0', ':', '-', '_', 'ế', 'ộ', '🚀', '\0', '\n', ' ', '#', '/', '\\', '='];
        for i in 0..1000 {
            let len = ((lcg(&mut seed) >> 32) as usize) % 180;
            let mut s = if i % 4 == 0 {
                SHARE_PREFIX.to_string()
            } else if i % 4 == 1 {
                "pilune-9:".to_string()
            } else {
                String::new()
            };
            for _ in 0..len {
                let idx = ((lcg(&mut seed) >> 32) as usize) % alphabet.len();
                s.push(alphabet[idx]);
            }
            let _ = decode_share(&s);
        }
    }

    #[test]
    fn custom_themes_roundtrip_and_bad_toml_never_panics() {
        let list = vec![
            CustomTheme {
                id: "warm-night".into(),
                name: "Đêm ấm".into(),
                top: Some(Color::rgb(0x2b2521)),
                deep: Some(Color::rgb(0x1b1714)),
                accent: Some(Color::rgb(0xe08a5a)),
                corners: Corners::Round,
                thin_border: true,
            },
            CustomTheme {
                id: "minimal".into(),
                name: "Tối giản".into(),
                top: None,
                deep: None,
                accent: Some(Color::rgb(0x7faef5)),
                corners: Corners::Square,
                thin_border: false,
            },
        ];
        let toml = format_custom_themes(&list);
        assert_eq!(parse_custom_themes(&toml), list);
        assert!(parse_custom_themes("not valid toml [[[").is_empty());
    }
}
