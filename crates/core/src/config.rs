//! File cấu hình `%APPDATA%\Pilune\config.toml`. Tên mục và khoá bằng tiếng Việt không dấu, vì người dùng sửa tay.

pub mod page;

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::data::Zone;
use crate::look::{Corners, Material, WALLPAPER_ID};

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub bar: BarConfig,
    pub appearance: LookConfig,
    pub machine: MachineBar,
    pub quota: QuotaBar,
    pub color: ColorConfig,
    pub pill: PillConfig,
    pub dock: DockConfig,
    pub music: MusicConfig,
    pub weather: WeatherConfig,
    pub calendar: CalendarConfig,
    pub clock: ClockConfig,
    pub world_clock: ClocksConfig,
    pub currency: MoneyConfig,
    pub news: NewsConfig,
    pub mail: MailConfig,
    pub quick_commands: QuickConfig,
    pub t3code: T3Config,
    pub apps: AppsConfig,
    pub start: StartConfig,
    pub terminal: TerminalConfig,
    pub permissions: RightsConfig,
    pub keys: KeysConfig,
    pub screenshot: SnapConfig,
    pub chat: ChatConfig,
    pub tray: TrayConfig,
    pub cleanup: crate::sweep::Config,
    pub ram: CleanConfig,
    pub github: Switch,
    pub dev_ports: PortsConfig,
    pub sites: SitesConfig,
    pub clipboard: Switch,
    pub coding_time: CodeConfig,
    pub screen_time: Switch,
    pub wallpaper: WallsConfig,
    pub downloads: DownloadsConfig,
    pub task_manager: TaskMgrConfig,
    pub updates: UpdateConfig,
    /// Ô người dùng điền cho từng plugin, theo tên thư mục của nó. Khoá bí mật không nằm ở đây.
    pub plugin: BTreeMap<String, BTreeMap<String, String>>,
}

/// Cụm nào nằm ở đâu trên thanh. Tên cụm là [`crate::widget::Info::id`] hoặc tên thư mục của plugin.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BarConfig {
    pub position: Edge,
    /// Màn hình phụ cũng có thanh.
    pub other_screens: bool,
    pub desktop_corner: bool,
    pub gap: u8,
    pub shadow: u8,
    pub hidden_screens: Vec<String>,
    pub hidden_clusters: Vec<String>,
    pub apps_per_screen: bool,
    pub notices_on: NoticeScreen,
    /// Khi có app toàn màn hình: `"an"` (ẩn hẳn) hoặc `"cham_mep"` (chạm mép 300 ms thì trượt ra).
    pub fullscreen: FullscreenBar,
    /// Thanh trượt khỏi màn hình khi không dùng, chạm mép thì hiện lại. Cửa sổ phóng to được cả màn hình.
    #[serde(deserialize_with = "hide_mode")]
    pub auto_hide: AutoHide,
    pub reveal_delay: u64,
    pub slide: u16,
    pub wheel: bool,
    pub double_click: BlankAction,
    pub middle_click: BlankAction,
    pub height: u8,
    pub icon_size: u8,
    /// Khoảng trống giữa hai biểu tượng ứng dụng, tính bằng px.
    pub icon_gap: u8,
    pub hidden_status: Vec<String>,
    /// Bên trái pill, từ trái sang phải. `wallpaper` luôn nằm ở góc.
    pub left: Vec<String>,
    /// Bên phải pill, từ trái sang phải. Cụm trạng thái mặc định ở góc phải, kéo vào đây để đổi chỗ.
    pub right: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlankAction {
    #[default]
    None,
    Desktop,
    TaskManager,
    Mute,
    Screenshot,
    Start,
    HideBar,
}

impl BlankAction {
    pub const ALL: [Self; 7] = [
        Self::None,
        Self::Desktop,
        Self::TaskManager,
        Self::Mute,
        Self::Screenshot,
        Self::Start,
        Self::HideBar,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Desktop => "desktop",
            Self::TaskManager => "task_manager",
            Self::Mute => "mute",
            Self::Screenshot => "screenshot",
            Self::Start => "start",
            Self::HideBar => "hide_bar",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::None => crate::t!("Không làm gì", "Do nothing"),
            Self::Desktop => crate::t!("Hiện desktop", "Show desktop"),
            Self::TaskManager => crate::t!("Trình quản lý tác vụ", "Task manager"),
            Self::Mute => crate::t!("Tắt tiếng", "Mute"),
            Self::Screenshot => crate::t!("Chụp màn hình", "Screenshot"),
            Self::Start => crate::t!("Mở Start", "Open Start"),
            Self::HideBar => crate::t!("Ẩn thanh", "Hide bar"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoticeScreen { All, Main, Active }

impl BarConfig {
    pub fn enabled_for(&self, i: usize, key: &str) -> bool {
        self.enabled_on(i) && (key.is_empty() || !self.hidden_screens.iter().any(|s| s == key))
    }

    pub fn enabled_on(&self, i: usize) -> bool {
        (i == 0 || self.other_screens) && !self.hidden_screens.iter().any(|s| s.parse::<usize>() == Ok(i + 1))
    }

    pub fn cluster_on(&self, i: usize, id: &str) -> bool {
        !self.hidden_clusters.iter().any(|s| s.split_once(':').is_some_and(|(n, key)| key == id && n.parse::<usize>() == Ok(i + 1)))
    }

    pub fn shows(&self, id: &str) -> bool {
        !self.hidden_status.iter().any(|item| item == id)
    }
}

/// Bộ ô mà bản 0.1.0 và 0.1.1 tự ghi vào file lần đầu chạy.
const OLD_BAR: (&[&str], &[&str]) = (&["wallpaper", "project", "machine", "quota"], &["apps", "github"]);
const OLD_TILES: &[&str] = &[
    "music", "weather", "agent", "project", "quota", "timer", "focus", "todos", "notifications", "dev_ports",
    "clipboard", "shelf", "layouts", "coding_time", "server", "calendar",
];

impl Default for BarConfig {
    fn default() -> Self {
        let list = |v: &[&str]| v.iter().map(|s| s.to_string()).collect();
        Self {
            position: Edge::Top,
            other_screens: true,
            desktop_corner: true,
            gap: 10,
            shadow: 18,
            hidden_screens: vec![],
            hidden_clusters: vec![],
            apps_per_screen: false,
            notices_on: NoticeScreen::All,
            fullscreen: FullscreenBar::Hidden,
            auto_hide: AutoHide::Never,
            reveal_delay: 200,
            slide: 100,
            wheel: true,
            double_click: BlankAction::None,
            middle_click: BlankAction::None,
            height: 34,
            icon_size: 22,
            icon_gap: 9,
            hidden_status: vec![],
            left: list(&["apps"]),
            right: vec![],
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutoHide {
    #[default]
    Never,
    Always,
    Maximized,
    Touching,
}

impl AutoHide {
    pub fn enabled(self) -> bool { self != Self::Never }
    pub fn smart(self) -> bool { matches!(self, Self::Maximized | Self::Touching) }
}

// Tệp cũ lưu tu_an dưới dạng đúng/sai.
fn hide_mode<'de, D: serde::Deserializer<'de>>(d: D) -> Result<AutoHide, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Setting { Old(bool), Mode(AutoHide) }
    Ok(match Setting::deserialize(d)? {
        Setting::Old(false) => AutoHide::Never,
        Setting::Old(true) => AutoHide::Always,
        Setting::Mode(mode) => mode,
    })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FullscreenBar {
    #[default]
    Hidden,
    EdgeTouch,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LookConfig {
    pub language: Language,
    pub size: UiSize,
    pub font_weight: FontWeight,
    pub motion: MotionFeel,
    pub motion_speed: MotionSpeed,
    /// Giữ tương thích với file cấu hình cũ (`kinh = true` tương đương `chat_lieu = "kinh_mo"`).
    pub glass: bool,
    /// Chủ đề đang dùng: `"wallpaper"`, `"pure_black"`, tên bộ có sẵn, `"store:<id>"` hoặc `"custom:<id>"`.
    pub theme: String,
    /// Chất liệu nền độc lập với chủ đề: `"theo_hinh_nen"`, `"hinh_nen_dam"`, `"kinh_mo"`, `"mau_don"` (chừa `"kinh_long"`).
    pub material: Material,
    /// Chỉnh thêm màu nền trên (`#RRGGBB`), trống là theo chủ đề.
    pub background_top: String,
    /// Chỉnh thêm màu nền dưới (`#RRGGBB`), trống là theo chủ đề.
    pub background_bottom: String,
    /// Mức bo góc khung: `"square"`, `"medium"`, `"round"`.
    pub corners: Corners,
    /// Viền mảnh 1 px quanh các khung nổi.
    pub thin_border: bool,
    /// Ba thanh kéo khi dùng Kính mờ (0–100): độ mờ, độ phủ màu, độ đậm màu.
    pub glass_blur: u8,
    pub glass_tint: u8,
    pub glass_saturation: u8,
}

impl Default for LookConfig {
    fn default() -> Self {
        Self {
            language: Language::default(),
            size: UiSize::default(),
            font_weight: FontWeight::default(),
            motion: MotionFeel::default(),
            motion_speed: MotionSpeed::default(),
            glass: false,
            theme: WALLPAPER_ID.into(),
            material: Material::Wallpaper,
            background_top: String::new(),
            background_bottom: String::new(),
            corners: Corners::Medium,
            thin_border: false,
            glass_blur: 60,
            glass_tint: 65,
            glass_saturation: 50,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UiSize {
    Small,
    #[default]
    Medium,
    Large,
    ExtraLarge,
}

impl UiSize {
    pub const fn factor(self) -> f32 {
        match self {
            Self::Small => 0.9,
            Self::Medium => 1.0,
            Self::Large => 1.12,
            Self::ExtraLarge => 1.25,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FontWeight {
    Light,
    #[default]
    Regular,
    Bold,
}

impl FontWeight {
    pub const fn delta(self) -> i32 {
        match self {
            Self::Light => -100,
            Self::Regular => 0,
            Self::Bold => 100,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MotionFeel {
    #[default]
    Bouncy,
    Smooth,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MotionSpeed {
    Slow,
    #[default]
    Normal,
    Fast,
}

impl MotionSpeed {
    pub const fn factor(self) -> f32 {
        match self {
            Self::Slow => 1.35,
            Self::Normal => 1.0,
            Self::Fast => 0.72,
        }
    }
}

/// Số nào hiện trên cụm Máy tính: `cpu`, `gpu`, `ram`. Thẻ của cụm luôn có đủ cả ba.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MachineBar {
    pub show: Vec<String>,
}

impl Default for MachineBar {
    fn default() -> Self {
        Self { show: vec!["cpu".into()] }
    }
}

/// Công cụ AI nào hiện trên cụm Hạn mức, theo [`crate::data::Tool::key`]. Trống là hai công cụ đầu tiên.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct QuotaBar {
    pub show: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Edge {
    #[default]
    Top,
    Bottom,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ColorConfig {
    pub follow_app: bool,
    /// Màu nhấn dạng `#8ab4ff`. Trống là lấy theo hình nền.
    pub accent: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DockConfig {
    pub magnify: Magnify,
    pub middle_click_closes: bool,
    pub labels: bool,
    pub split_windows: bool,
    /// Dừng chuột trên app thì hiện hình các cửa sổ của nó.
    pub previews: bool,
}

impl Default for DockConfig {
    fn default() -> Self {
        Self { magnify: Magnify::Large, previews: true, middle_click_closes: false, labels: false, split_windows: false }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Magnify {
    #[default]
    Large,
    Medium,
    Off,
}

/// Độ nét bìa album động tải từ Apple Music.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CoverQuality {
    /// 360 px.
    Saver,
    /// 486 px.
    #[default]
    Medium,
    /// 768 px.
    Sharp,
}

impl CoverQuality {
    pub const fn height(self) -> u32 {
        match self {
            Self::Saver => 360,
            Self::Medium => 486,
            Self::Sharp => 768,
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            Self::Saver => "saver",
            Self::Medium => "medium",
            Self::Sharp => "sharp",
        }
    }
}

/// Ngôn ngữ giao diện, xem [`crate::lang`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Language {
    /// Tiếng Việt khi Windows có tiếng Việt trong danh sách ngôn ngữ, còn lại là tiếng Anh.
    #[default]
    Auto,
    Vi,
    En,
    Other(u8),
}

impl<'de> serde::Deserialize<'de> for Language {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let code = String::deserialize(deserializer)?;
        Ok(match code.as_str() {
            "auto" => Self::Auto,
            "vi" => Self::Vi,
            "en" => Self::En,
            _ => crate::lang::LANGUAGES.iter().position(|pair| pair.0 == code)
                .map_or(Self::En, |i| Self::Other(i as u8 + 2)),
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlbumBackground {
    Off,
    AroundTile,
    #[default]
    WholePanel,
}

fn album_background<'de, D: serde::Deserializer<'de>>(d: D) -> Result<AlbumBackground, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Setting { Old(bool), Mode(AlbumBackground) }
    Ok(match Setting::deserialize(d)? {
        Setting::Old(false) => AlbumBackground::Off,
        Setting::Old(true) => AlbumBackground::WholePanel,
        Setting::Mode(mode) => mode,
    })
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MusicConfig {
    /// Lời bài hát chạy trên pill. Tên bài và ca sĩ được gửi tới LRCLIB để tìm lời.
    pub lyrics: bool,
    /// Hiện bìa album động từ Apple Music trong ô Nhạc.
    pub motion_cover: bool,
    #[serde(deserialize_with = "album_background")]
    pub album_background: AlbumBackground,
    /// Độ nét bìa động: `"saver"` (360), `"vua"` (486), `"net"` (768).
    pub cover_quality: CoverQuality,
}

impl Default for MusicConfig {
    fn default() -> Self {
        Self {
            lyrics: true,
            motion_cover: true,
            album_background: AlbumBackground::WholePanel,
            cover_quality: CoverQuality::Medium,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WeatherConfig {
    /// Tên nơi xem thời tiết, để hiện. Trống là chưa chọn.
    pub place: String,
    pub latitude: f64,
    pub longitude: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WeekStart {
    #[default]
    Monday,
    Sunday,
}

impl WeekStart {
    /// Số ngày kể từ đầu tuần cho một thứ chuẩn (`0 = Thứ 2 .. 6 = Chủ nhật`).
    pub const fn offset(self, weekday_mon0: u8) -> u8 {
        let w = weekday_mon0 % 7;
        match self {
            Self::Monday => w,
            Self::Sunday => (w + 1) % 7,
        }
    }

    pub fn names(self) -> [&'static str; 7] {
        if crate::lang::english() {
            return match self {
                Self::Monday => ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"],
                Self::Sunday => ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"],
            };
        }
        match self {
            Self::Monday => ["T2", "T3", "T4", "T5", "T6", "T7", "CN"],
            Self::Sunday => ["CN", "T2", "T3", "T4", "T5", "T6", "T7"],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ClockConfig {
    pub twelve_hour: bool,
    pub seconds: bool,
    pub weekday: bool,
    pub two_lines: bool,
    pub date: DateStyle,
    pub pattern: String,
}

impl Default for ClockConfig {
    fn default() -> Self {
        Self { twelve_hour: false, seconds: false, weekday: true, two_lines: false, date: DateStyle::Numeric, pattern: String::new() }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DateStyle { #[default] Numeric, Text, Year }

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CalendarConfig {
    pub early_reminder: u8,
    pub final_reminder: u8,
    pub chime: bool,
    /// Hiện ngày âm lịch.
    pub lunar: bool,
    /// Ngày đầu tuần: `"thu_hai"` hoặc `"chu_nhat"`.
    pub week_start: WeekStart,
    /// Tên các lịch đã nối. Địa chỉ của chúng là bí mật nên nằm trong Credential Manager.
    pub sources: Vec<String>,
}

impl Default for CalendarConfig {
    fn default() -> Self {
        Self { early_reminder:5, final_reminder:1, chime:true, lunar: true, week_start: WeekStart::Monday, sources: vec![] }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ClocksConfig {
    /// Tên thành phố trong [`crate::widget::zones::CITIES`].
    pub places: Vec<String>,
}

impl Default for ClocksConfig {
    fn default() -> Self {
        Self { places: ["San Francisco", "London", "Tokyo"].map(str::to_string).into() }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MoneyConfig {
    pub from: String,
    pub to: String,
}

impl Default for MoneyConfig {
    fn default() -> Self {
        Self { from: "USD".into(), to: "VND".into() }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct NewsConfig {
    /// Địa chỉ RSS hoặc Atom.
    pub sources: Vec<String>,
}

impl Default for NewsConfig {
    fn default() -> Self {
        Self { sources: vec!["https://hnrss.org/frontpage".into()] }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MailConfig {
    /// Địa chỉ hòm thư, ví dụ `"ten@gmail.com"` hoặc `"ten@congty.vn imap.congty.vn"`.
    /// Mật khẩu ứng dụng nằm trong Credential Manager, chủ là `mail`, khoá gồm địa chỉ thư và máy chủ.
    pub accounts: Vec<String>,
    pub microsoft_client_id: Option<String>,
    pub google_client_id: Option<String>,
    pub google_client_secret: Option<String>,
}

impl MailConfig {
    // Chỉ là thông tin định danh ứng dụng Desktop. Chuỗi rỗng tắt cả mã có sẵn khi biên dịch.
    pub fn microsoft(&self) -> Option<&str> {
        self.microsoft_client_id.as_deref().or(option_env!("PILUNE_MICROSOFT_CLIENT_ID"))
            .map(str::trim).filter(|id| !id.is_empty())
    }

    pub fn google(&self) -> Option<(&str, &str)> {
        let id = self.google_client_id.as_deref().or(option_env!("PILUNE_GOOGLE_CLIENT_ID"))?.trim();
        let secret = self.google_client_secret.as_deref().or(option_env!("PILUNE_GOOGLE_CLIENT_SECRET"))?.trim();
        (!id.is_empty() && !secret.is_empty()).then_some((id, secret))
    }
}

/// Lệnh riêng trong tiện ích Nút nhanh.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct QuickConfig {
    /// Mỗi dòng dạng `Tên = lệnh`. `{project}` trong lệnh là thư mục của dự án đang mở.
    pub commands: Vec<String>,
}

impl QuickConfig {
    /// Tên và lệnh. Dòng thiếu một trong hai thì bỏ qua.
    pub fn commands(&self) -> impl Iterator<Item = (&str, &str)> {
        let part = |l| str::split_once(l, '=').map(|(a, b): (&str, &str)| (a.trim(), b.trim()));
        self.commands.iter().filter_map(move |l| part(l.as_str())).filter(|(a, b)| !a.is_empty() && !b.is_empty())
    }
}

/// Một phần chỉ có bật và tắt.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Switch {
    pub enabled: bool,
}

impl Default for Switch {
    fn default() -> Self {
        Self { enabled: true }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PortsConfig {
    /// Tên file exe hiện thêm trong Cổng dev.
    pub extra: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SitesConfig {
    pub server: Vec<SiteConfig>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SiteConfig {
    pub name: String,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CodeConfig {
    pub enabled: bool,
    /// Tên app tính thêm vào thời gian code.
    pub apps: Vec<String>,
}

impl Default for CodeConfig {
    fn default() -> Self {
        Self { enabled: true, apps: vec![] }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WallsConfig {
    /// Thư mục của nhóm "Của tôi". Trống là thư mục Ảnh của Windows.
    pub folder: String,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DownloadsConfig {
    /// Thư mục lưu file tải về. Trống là thư mục Tải về của Windows.
    pub folder: String,
    /// Bật thì liên kết http/https thường cũng giao cho hyperdownload khi đang chạy.
    pub use_hyperdownload: bool,
}

fn default_true() -> bool {
    true
}

fn default_notice_seconds() -> u8 {
    6
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PillConfig {
    pub name: String,
    #[serde(default)]
    pub pages: Vec<PillPage>,
    /// Phân biệt người đã xoá trang lời với cấu hình cũ chưa có trang này.
    pub lyrics_page_removed: bool,
    pub shape: Shape,
    pub open_by: OpenBy,
    /// Mép màn hình của pill.
    #[serde(default)]
    pub edge: PillEdge,
    /// Pill nằm khác mép với thanh thì luôn hiện và có chỗ riêng. Tắt thì nó đè lên app rồi tự thu vào mép.
    #[serde(default)]
    pub reserve_space: bool,
    /// Pill tự ẩn thì thu vào mép sau chừng này giây.
    #[serde(default = "default_hide")]
    pub hide_after: u8,
    /// Đang phát nhạc thì không thu vào.
    #[serde(default = "default_true")]
    pub stay_for_music: bool,
    /// Lúc bình thường pill chỉ là một icon tròn, có nhạc thì là ảnh bìa.
    #[serde(default)]
    pub icon_only: bool,
    /// Nhạc hiện thành thanh dọc hẹp ở mép trái thay vì trên pill.
    #[serde(default)]
    pub side_music: bool,
    /// Các ô trong bảng chính, theo thứ tự. Xem [`crate::app::App::tiles`].
    #[serde(default = "default_tiles")]
    pub tiles: Vec<String>,
    /// Hiện thẻ Hôm nay, là ô `calendar` trong bảng chính.
    #[serde(default = "default_true")]
    pub today: bool,
    /// Thời gian một tin nằm trên pill (giây), 3 tới 15.
    #[serde(default = "default_notice_seconds")]
    pub notice_seconds: u8,
    /// Báo trên pill khi trình duyệt đang tải file và lúc tải xong.
    #[serde(default = "default_true")]
    pub download_notices: bool,
    /// Tắt banner của Windows để một tin chỉ hiện trên pill.
    #[serde(default = "default_true")]
    pub hide_banners: bool,
    /// AppUserModelID hoặc tên app không được hiện thông báo trên pill.
    pub ignored_apps: Vec<String>,
}

pub const MAX_PAGES: usize = 6;

#[derive(Clone, Default, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PillPage {
    pub name: String,
    pub tiles: Vec<String>,
    /// Rỗng là lưới ô thông thường, "loi" dành cho lời bài hát.
    pub id: String,
}

fn default_hide() -> u8 {
    5
}

fn default_tiles() -> Vec<String> {
    [
        "music", "weather", "timer", "focus", "todos", "notifications", "clipboard", "shelf", "calendar",
    ]
    .map(String::from)
    .into()
}

impl Default for PillConfig {
    fn default() -> Self {
        Self {
            shape: Shape::default(),
            open_by: OpenBy::default(),
            edge: PillEdge::default(),
            reserve_space: false,
            hide_after: default_hide(),
            stay_for_music: true,
            icon_only: false,
            side_music: false,
            tiles: default_tiles(),
            name: String::new(),
            pages: vec![PillPage { id: "lyrics".into(), ..Default::default() }],
            lyrics_page_removed: false,
            today: true,
            notice_seconds: default_notice_seconds(),
            download_notices: true,
            hide_banners: true,
            ignored_apps: Vec::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PillEdge {
    #[default]
    Bar,
    Top,
    Bottom,
}

impl Config {
    pub fn bar_height_reserved(&self) -> f32 {
        let h = f32::from(self.bar.height);
        if self.pill.shape == Shape::Notch { h } else { h + f32::from(self.bar.gap.min(24)) + 4. }
    }

    /// Thanh nằm ở mép dưới màn hình.
    pub fn bar_below(&self) -> bool {
        self.bar.position == Edge::Bottom
    }

    /// Pill nằm ở mép kia của màn hình, không ở giữa thanh.
    pub fn pill_apart(&self) -> bool {
        self.pill_below() != self.bar_below()
    }

    /// Pill tự thu vào mép khi không có gì mới. Nằm giữa thanh thì nó đi theo thanh.
    pub fn pill_hides(&self) -> bool {
        if self.pill_apart() { !self.pill.reserve_space } else { self.bar.auto_hide.enabled() }
    }

    /// Pill nằm ở mép dưới màn hình.
    pub fn pill_below(&self) -> bool {
        match self.pill.edge {
            PillEdge::Bar => self.bar_below(),
            edge => edge == PillEdge::Bottom,
        }
    }
}

impl PillConfig {
    /// Thời gian một tin nằm trên pill theo mili giây (luôn kẹp trong 3 tới 15 giây).
    pub fn notice_ms(&self) -> crate::data::Ms {
        crate::data::Ms::from(self.notice_seconds.clamp(3, 15)) * 1_000
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
    /// Viên bo tròn cách mép trên 10 px.
    #[default]
    Floating,
    /// Dính mép trên như MacBook.
    Notch,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OpenBy {
    /// Trỏ chuột vào pill là bảng tự bung.
    #[default]
    Hover,
    /// Chỉ mở khi bấm.
    Click,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct T3Config {
    pub enabled: bool,
}

pub const GROUP_PREFIX: &str = "group:";

pub fn group_key(index: usize) -> String {
    format!("{GROUP_PREFIX}{index}")
}

pub fn parse_group_key(key: &str) -> Option<usize> {
    key.strip_prefix(GROUP_PREFIX)?.parse().ok()
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AppGroup {
    pub name: String,
    pub apps: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AppsConfig {
    /// `None` là chưa chạy lần nào: chép từ taskbar của Windows.
    pub pinned: Option<Vec<String>>,
    /// Thứ tự các app và nhóm (`group:<số>`) trên thanh, gồm cả app chưa ghim.
    pub order: Vec<String>,
    /// Các nhóm app trên thanh.
    pub groups: Vec<AppGroup>,
    /// App ẩn khỏi thanh (vẫn có trong Start và Alt+Tab).
    pub hidden: Vec<String>,
    /// Icon riêng theo `id = "tên file"` trong `%LOCALAPPDATA%\Pilune\icon\`.
    pub icons: BTreeMap<String, String>,
}

impl AppsConfig {
    /// Mọi mã app cần nạp tên và icon sẵn: app ghim và app trong các nhóm.
    pub fn meta_ids(&self) -> Vec<String> {
        let mut out = Vec::new();
        for id in self.pinned.iter().flatten().chain(self.groups.iter().flat_map(|g| &g.apps)) {
            if !id.is_empty() && !out.iter().any(|x| x == id) {
                out.push(id.clone());
            }
        }
        out
    }

    pub fn sanitize_groups(&mut self) {
        enum Outcome {
            Drop,
            Single(String),
            Keep(usize),
        }
        let mut seen_apps = std::collections::HashSet::new();
        let mut outcomes = Vec::with_capacity(self.groups.len());
        let mut new_groups = Vec::with_capacity(self.groups.len());
        let mut app_to_new_group = std::collections::HashMap::new();

        for mut g in std::mem::take(&mut self.groups) {
            let mut cleaned = Vec::with_capacity(g.apps.len());
            for id in g.apps {
                if !id.is_empty() && seen_apps.insert(id.clone()) {
                    cleaned.push(id);
                }
            }
            g.name = g.name.trim().to_string();
            match cleaned.len() {
                0 => outcomes.push(Outcome::Drop),
                1 => outcomes.push(Outcome::Single(cleaned.pop().unwrap())),
                _ => {
                    let new_idx = new_groups.len();
                    for id in &cleaned {
                        app_to_new_group.insert(id.clone(), new_idx);
                    }
                    new_groups.push(AppGroup { name: g.name, apps: cleaned });
                    outcomes.push(Outcome::Keep(new_idx));
                }
            }
        }
        self.groups = new_groups;

        let mut explicit_groups = std::collections::HashSet::new();
        for tok in &self.order {
            if let Some(old_idx) = parse_group_key(tok)
                && let Some(Outcome::Keep(new_idx)) = outcomes.get(old_idx)
            {
                explicit_groups.insert(*new_idx);
            }
        }

        let mut new_order = Vec::with_capacity(self.order.len());
        let mut placed = std::collections::HashSet::new();
        for tok in std::mem::take(&mut self.order) {
            if let Some(rest) = tok.strip_prefix(GROUP_PREFIX) {
                if let Ok(old_idx) = rest.parse::<usize>() {
                    match outcomes.get(old_idx) {
                        Some(Outcome::Keep(new_idx)) => {
                            let key = group_key(*new_idx);
                            if placed.insert(key.clone()) {
                                new_order.push(key);
                            }
                        }
                        Some(Outcome::Single(app_id)) if placed.insert(app_id.clone()) => {
                            new_order.push(app_id.clone());
                        }
                        _ => {}
                    }
                }
                continue;
            }
            if let Some(&new_idx) = app_to_new_group.get(&tok) {
                if !explicit_groups.contains(&new_idx) {
                    let key = group_key(new_idx);
                    if placed.insert(key.clone()) {
                        new_order.push(key);
                    }
                }
                continue;
            }
            if !tok.is_empty() && placed.insert(tok.clone()) {
                new_order.push(tok);
            }
        }
        self.order = new_order;
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TerminalConfig {
    pub admin: bool,
    pub enabled: bool,
    pub shortcut: String,
    pub shell: String,
    pub height: f32,
    pub font: String,
    pub font_size: u16,
}

impl Default for TerminalConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            admin: false,
            shortcut: "win+`".into(),
            shell: String::new(),
            height: 0.45,
            font: "Cascadia Mono".into(),
            font_size: 13,
        }
    }
}

impl TerminalConfig {
    pub fn hotkey(&self) -> u16 {
        if !self.enabled { return 0; }
        match self.shortcut.to_ascii_uppercase().strip_prefix("WIN+").map(str::as_bytes) {
            Some(b"`") => 192,
            Some([key @ b'A'..=b'Z']) => u16::from(*key),
            _ => 0,
        }
    }
}

impl Config {
    pub fn pilune_terminal(&self) -> bool {
        self.terminal.enabled && self.start.terminal == "pilune"
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct StartConfig {
    pub terminal: String,
    /// `None` là chưa chạy lần nào: chép từ Start của Windows.
    pub pinned: Option<Vec<String>>,
    /// App ẩn khỏi danh sách "Tất cả" và tìm kiếm trong Start.
    pub hidden: Vec<String>,
    /// Trang chính của Start chỉ hiện app đã ghim, bỏ dự án và file gần đây.
    pub pinned_only: bool,
    /// Thư mục chứa các dự án. Trống thì tự tìm từ lịch sử của VS Code và T3 Code.
    pub project_folders: Vec<String>,
    /// Pilune nhận phím Win. Tắt thì Start của Windows mở như cũ.
    pub win_key: bool,
    pub alt_tab: bool,
    pub alt_tab_this_screen: bool,
    pub alt_tab_delay: u64,
    /// Địa chỉ tìm trên web, `{}` là từ khoá.
    pub web_search: String,
    pub search_engines: Vec<String>,
}

pub const ENGINES: [(&str, &str, &str); 6] = [
    ("g", "Google", "https://www.google.com/search?q={}"),
    ("b", "Bing", "https://www.bing.com/search?q={}"),
    ("ddg", "DuckDuckGo", "https://duckduckgo.com/?q={}"),
    ("cc", "Cốc Cốc", "https://coccoc.com/search?query={}"),
    ("q", "Qwant", "https://www.qwant.com/?q={}"),
    ("k", "Kagi", "https://kagi.com/search?q={}"),
];

pub fn engine(line: &str) -> Option<(&str, &str, &str)> {
    let (prefix, rest) = line.trim().split_once(' ')?;
    let (name, url) = rest.trim().rsplit_once(' ')?;
    let host = url.strip_prefix("https://")?.split_once('/')?.0;
    (!host.is_empty() && !host.contains(['@', '{', '}', '\\']) && !url.contains(char::is_whitespace)
        && url.contains("{}") && !name.trim().is_empty() && !prefix.is_empty()
        && prefix.chars().all(char::is_alphanumeric)).then_some((prefix, name, url))
}

impl StartConfig {
    pub fn web_target<'a>(&'a self, query: &'a str) -> (&'a str, &'a str) {
        if let Some((p, q)) = query.strip_prefix('!').and_then(|s| s.split_once(' '))
            && !q.trim().is_empty()
            && let Some((_, _, url)) = ENGINES.into_iter().chain(self.search_engines.iter().filter_map(|s| engine(s)))
                .find(|e| e.0.eq_ignore_ascii_case(p))
        {
            return (url, q.trim());
        }
        (&self.web_search, query)
    }
}

impl Default for StartConfig {
    fn default() -> Self {
        Self {
            terminal: "windows".into(),
            pinned: None,
            hidden: vec![],
            pinned_only: false,
            project_folders: vec![],
            win_key: true,
            alt_tab: true,
            alt_tab_this_screen: false,
            alt_tab_delay: 0,
            search_engines: vec![],
            web_search: "https://www.google.com/search?q={}".into(),
        }
    }
}

/// Phím tắt bổ sung của Pilune.
/// Một công tắc cho mọi việc cần quyền quản trị. Tắt thì Windows hỏi quyền từng lần.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RightsConfig {
    pub admin: bool,
}

impl RightsConfig {
    /// Chỉ lưu khi Windows đã cho phép cài hoặc gỡ trợ thủ.
    pub fn change(&mut self, enable: bool, approved: bool) -> Option<Edit> {
        if !approved { return None; }
        self.admin = enable;
        Some(Edit::Put("permissions".into(), "admin".into(), Value::Bool(enable)))
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct KeysConfig {
    /// Bỏ qua Win riêng lẻ khi ứng dụng đang dùng chiếm toàn màn hình.
    pub block_win_in_games: bool,
    /// `Win+A` mở hoặc đóng Control Center.
    pub win_a: bool,
    /// `Win+B` mở bảng biểu tượng khay và đi bằng phím mũi tên.
    pub win_b: bool,
    /// `Win+V` mở kho tạm thay cho bảng clipboard của Windows.
    pub win_v: bool,
    /// `Win+N` mở thông báo của Pilune.
    pub win_n: bool,
    /// `Win+S` và `Win+Q` mở Start để tìm.
    pub win_s: bool,
    /// `Win+X` mở menu nhanh của nút Windows.
    pub win_x: bool,
    /// `Ctrl+Shift+Esc` mở Trình quản lý tác vụ của Pilune thay cho của Windows.
    pub ctrl_shift_esc: bool,
    /// Pilune nhận phím âm lượng và hiện mức trên pill thay cho ô của Windows.
    pub volume: bool,
}

impl Default for KeysConfig {
    fn default() -> Self {
        Self {
            block_win_in_games: false,
            win_a: true,
            win_b: true,
            win_v: true,
            win_n: true,
            win_s: true,
            win_x: true,
            ctrl_shift_esc: true,
            volume: true,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SnapTool {
    #[default]
    Pilune,
    Windows,
}

/// Chụp màn hình tích hợp trong Pilune.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SnapConfig {
    pub auto_name: bool,
    /// `"pilune"` dùng chụp của Pilune, `"windows"` mở công cụ của Windows như trước.
    pub tool: SnapTool,
    /// Bật thì phím Print Screen mở chụp của Pilune qua hook đang có.
    pub print_screen: bool,
    /// Phím tắt riêng để chụp, ví dụ `"Ctrl+Shift+S"`. Trống là tắt.
    pub shortcut: String,
    /// Thư mục lưu ảnh chụp. Trống là `Ảnh\Pilune`.
    pub folder: String,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TrayConfig {
    pub hidden: Vec<String>,
    /// Khoá của icon luôn hiện trên thanh, theo thứ tự. `None` là chưa chạy lần nào.
    pub pinned: Option<Vec<String>>,
    /// Thứ tự các icon ẩn.
    pub order: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CleanConfig {
    /// Số thứ tự vùng, 1 tới 8, xem [`Zone::ALL`].
    pub zones: Vec<u8>,
    /// Tên file exe không bị dọn.
    pub excluded: Vec<String>,
    pub auto: bool,
    /// Khoá cũ, nay là `[permissions] admin`. Giữ lại để đọc được file cấu hình đang có.
    pub skip_admin_prompt: bool,
    /// Đặt chế độ tiết kiệm cho Start, Tìm kiếm và Widgets của Windows khi Pilune đang ẩn taskbar.
    pub quiet_windows: bool,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TaskMgrConfig {
    /// Ghi lịch sử CPU, RAM, ổ đĩa, GPU mỗi phút vào `%LOCALAPPDATA%\Pilune`. Tắt là dừng ghi hẳn.
    pub history: bool,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct UpdateConfig {
    /// Mỗi ngày hỏi GitHub một lần, có bản mới thì tải ở nền và cài khi mở Pilune lần sau.
    pub auto: bool,
}

impl Default for UpdateConfig {
    fn default() -> Self {
        Self { auto: true }
    }
}

impl Default for TaskMgrConfig {
    fn default() -> Self {
        Self { history: true }
    }
}

impl Default for CleanConfig {
    fn default() -> Self {
        Self {
            zones: vec![1, 2, 3, 6, 7, 8],
            excluded: vec![],
            auto: false,
            skip_admin_prompt: false,
            quiet_windows: false,
        }
    }
}

impl CleanConfig {
    pub fn zones(&self) -> Vec<Zone> {
        Zone::ALL.into_iter().filter(|z| self.zones.contains(&(*z as u8))).collect()
    }
}

/// Một thay đổi Pilune tự ghi vào file cấu hình. Phần còn lại của file, kể cả ghi chú, phải giữ nguyên.
#[derive(Clone, Debug, PartialEq)]
pub enum Edit {
    Page(crate::settings::Tab, page::PageReset, bool),
    PillPages { first: Vec<String>, pages: Vec<PillPage>, removed: Option<usize> },
    PinnedApps(Vec<String>),
    AppOrder(Vec<String>),
    AppGroups { groups: Vec<AppGroup>, order: Vec<String> },
    HiddenApps(Vec<String>),
    AppIcon(String, Option<String>),
    StartPins(Vec<String>),
    StartHidden(Vec<String>),
    Tray { pinned: Vec<String>, order: Vec<String> },
    CleanZones(Vec<u8>),
    AutoClean(bool),
    Sites(Vec<SiteConfig>),
    /// Một khoá bất kỳ, từ cửa sổ Cài đặt: tên mục, tên khoá, giá trị. Mục con viết `plugin.name`.
    Put(String, String, Value),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Bool(bool),
    Text(String),
    Int(i64),
    Number(f64),
    List(Vec<String>),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    #[default]
    ClaudeCode,
    Codex,
    ApiKey,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Api {
    #[default]
    Openai,
    Anthropic,
}
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ChatConfig {
    pub enabled: bool,
    pub shortcut: String,
    pub provider: Provider,
    pub api: Api,
    pub address: String,
    pub model: String,
}
impl Default for ChatConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            shortcut: "Alt+C".into(),
            provider: Provider::default(),
            api: Api::default(),
            address: String::new(),
            model: String::new(),
        }
    }
}

pub const DEFAULT: &str = "\
# Pilune's settings (%APPDATA%\\Pilune\\config.toml).
# Save the file to apply it at once. After a mistake, Pilune keeps the old settings and tells you the line.
# Everything here is also in the Settings window: right-click the pill and choose Settings.

[bar]
# \"top\" or \"bottom\".
position = \"top\"
# Show the bar on the other screens too.
other_screens = true
# Click the end of the bar to show the desktop, and again to bring the windows back.
desktop_corner = true
# Gap around the floating bar in px, and shadow strength in percent.
gap = 10
shadow = 18
# Hashed screen ids. Numbers counted from 1 work too.
hidden_screens = []
# Hide single clusters, for example [\"2:machine\"].
hidden_clusters = []
# Show an app only on the screen its window is on.
apps_per_screen = false
# Screens that show notifications: \"all\", \"main\" or \"active\".
notices_on = \"all\"
# When an app is full screen: \"hidden\", or \"edge_touch\" (touch the edge for 300 ms to slide it out).
fullscreen = \"hidden\"
# Auto-hide: \"never\", \"always\", \"maximized\" or \"touching\". false and true mean never and always.
auto_hide = false
# How long to wait at the edge before showing, in milliseconds.
reveal_delay = 200
# Slide time in percent of the default. 0 is instant.
slide = 100
# Scroll on the bar for volume, with Ctrl for brightness, with Shift in steps of 1%.
wheel = true
# Double-click and middle-click on an empty part of the bar.
double_click = \"none\"
middle_click = \"none\"
# Height of the floating bar, in px at 100%. The notch is 2 px lower.
height = 34
# App icon size. It shrinks when the bar is too low.
icon_size = 22
# Space around each app icon, in px (4 to 24).
icon_gap = 9
# Icons hidden from the status cluster.
hidden_status = []
# Clusters on each side of the pill, left to right. The status cluster sits in the right corner by default.
left = [\"apps\"]
right = []

[appearance]
# \"auto\" (same as Windows), \"vi\" or \"en\".
language = \"auto\"
# \"wallpaper\", \"pure_black\", a built-in theme, \"store:<id>\" or \"custom:<id>\".
theme = \"wallpaper\"
# \"wallpaper\", \"wallpaper_vivid\", \"frosted_glass\", \"liquid_glass\" or \"solid\".
material = \"wallpaper\"
# Top and bottom background colors (#RRGGBB). Empty follows the theme.
background_top = \"\"
background_bottom = \"\"
# \"square\", \"medium\" or \"round\".
corners = \"medium\"
# A 1 px line around floating panels.
thin_border = false
# Frosted glass, 0 to 100: blur, tint and color strength.
glass_blur = 60
glass_tint = 65
glass_saturation = 50
# \"small\" (0.9), \"medium\" (1), \"large\" (1.12) or \"extra_large\" (1.25).
size = \"medium\"
# \"light\", \"regular\" or \"bold\".
font_weight = \"regular\"
# \"bouncy\" (springs) or \"smooth\" (never overshoots).
motion = \"bouncy\"
# \"slow\", \"normal\" or \"fast\".
motion_speed = \"normal\"

[machine]
# Numbers on the Computer cluster: \"cpu\", \"gpu\", \"ram\". Its card always shows all of them.
show = [\"cpu\"]

[quota]
# AIs on the Quota cluster: \"claude\", \"codex\", \"antigravity\", \"opencode\". Empty shows the first two.
show = []

[color]
# Tint the bar with the icon of the app in front, screen by screen.
follow_app = false
# Accent color, for example \"#8ab4ff\". Empty follows the wallpaper.
accent = \"\"

[dock]
# Middle-click closes the last used window instead of opening a new one.
middle_click_closes = false
# Show the name next to the icon of a running app when there is room.
labels = false
# One slot on the bar for every window.
split_windows = false
# Icons grow under the pointer: \"large\", \"medium\" or \"off\".
magnify = \"large\"
# Rest the pointer on an app to see its windows.
previews = true

[music]
# Lyrics on the pill. The song title and artist are sent to lrclib.net to find them.
lyrics = true
# Moving album covers from Apple Music in the Music tile.
motion_cover = true
# Album cover as background: \"off\", \"around_tile\" or \"whole_panel\".
album_background = \"whole_panel\"
# Moving cover size: \"saver\" (360), \"medium\" (486) or \"sharp\" (768).
cover_quality = \"medium\"

[clock]
# 12-hour clock.
twelve_hour = false
# Show seconds while the bar is visible.
seconds = false
# Weekday before the date.
weekday = true
# Time above, date below.
two_lines = false
# \"numeric\", \"text\" or \"year\".
date = \"numeric\"
# Your own date: %a weekday, %d day, %m month, %Y year.
pattern = \"\"

[calendar]
# Vietnamese lunar dates in the Calendar card.
lunar = true
# \"monday\" or \"sunday\".
week_start = \"monday\"

[pill]
# \"floating\", or \"notch\" (joined to the screen edge like a MacBook).
shape = \"floating\"
# How the main panel opens: \"hover\" or \"click\".
open_by = \"hover\"
# Screen edge of the pill: \"bar\" (in the middle of the bar), \"top\" or \"bottom\".
edge = \"bar\"
# When the pill is on another edge than the bar: false lays it over apps and tucks it away until you touch the edge,
# true keeps it visible with its own space, so maximized windows never cover it.
reserve_space = false
# Tuck it away after this many seconds, 2 to 60.
hide_after = 5
# Keep the pill visible while music plays.
stay_for_music = true
# Show the idle pill as one round icon (the album cover while music plays).
icon_only = false
# Show music as a slim vertical bar on the left edge instead of on the pill.
side_music = false
# Tiles in the main panel, in order. Besides widgets and plugins: music, agent, notifications, layouts.
# A tile with nothing to show hides itself.
tiles = [\"music\", \"weather\", \"timer\", \"focus\", \"todos\", \"notifications\", \"clipboard\", \"shelf\", \"calendar\"]
# Show the Today card, the \"calendar\" tile in the main panel.
today = true
# Seconds a notification stays on the pill, 3 to 15.
notice_seconds = 6
# Tell on the pill when a browser downloads a file and when it is done.
download_notices = true
# Turn off Windows' own banners, so a notification shows only on the pill. Sounds and the list still work.
hide_banners = true
# AppUserModelIDs or names of apps that never notify on the pill.
ignored_apps = []

# Page 2 shows the lyrics. Set lyrics_page_removed = true to remove it.
# Up to 5 pages after the main one. A tile sits on one page only.
# [[pill.pages]]
# id = \"lyrics\"
#
# [[pill.pages]]
# name = \"Computer\"
# tiles = [\"machine\", \"network\", \"disks\"]

[t3code]
# Read AI quotas and agent status from T3 Code.
enabled = false

[apps]
# Apps pinned to the bar (AppUserModelID, or the lowercase path of the exe).
# Leave this out on the first run to copy them from the Windows taskbar.
# pinned = []
# Order of apps and groups (group:0, group:1, ...) on the bar, unpinned apps too.
order = []
# App groups on the bar, for example: groups = [{ name = \"Work\", apps = [\"code\", \"terminal\"] }]
groups = []
# Apps hidden from the bar (still in Start and Alt+Tab).
hidden = []

[apps.icons]
# Your own icon for an app (a file name in %LOCALAPPDATA%\\Pilune\\icon\\).

[terminal]
admin = false
# The drop-down terminal and its shortcut (Win with the backquote or a letter).
enabled = true
shortcut = \"win+`\"
# Empty picks PowerShell 7 or Windows PowerShell. Also: cmd, git-bash, wsl.
shell = \"\"
# Part of the screen height, font and font size.
height = 0.45
font = \"Cascadia Mono\"
font_size = 13

[start]
# Open a terminal from Project and Start with \"windows\" or \"pilune\".
terminal = \"windows\"
# Apps pinned in Start. Leave this out on the first run to copy them from Windows Start.
# pinned = []
# Apps hidden from the list and search in Start.
hidden = []
# Show only pinned apps on the first page of Start, without projects and recent files.
pinned_only = false
# Folders that hold your projects. Empty finds them from the history of VS Code and T3 Code.
project_folders = []
# The Win key opens Pilune's Start. Off opens Windows Start.
win_key = true
# Pilune's Alt+Tab.
alt_tab = true
# List only windows on the screen the pointer is on when Alt+Tab starts.
alt_tab_this_screen = false
# Delay before the Alt+Tab panel shows, in milliseconds.
alt_tab_delay = 0
# Each line is a prefix, a name and an HTTPS address with {}.
search_engines = []
# Web search address. {} is what you typed.
web_search = \"https://www.google.com/search?q={}\"

[permissions]
# Shortcuts inside admin games, closing admin apps and deep RAM cleaning without asking again.
# Turn it on in Settings, so Windows can ask to install the helper.
admin = false

[keys]
# Block the Win key alone while the app in front is full screen.
block_win_in_games = false
# Win+A opens Control Center.
win_a = true
# Win+B opens the tray icons for the arrow keys.
win_b = true
# Win+V opens Pilune's clipboard instead of the one in Windows. Needs [clipboard].
win_v = true
# Win+N opens Pilune's notifications.
win_n = true
# Win+S and Win+Q open Start to search.
win_s = true
# Win+X opens the quick menu of the Windows button.
win_x = true
# Ctrl+Shift+Esc opens Pilune's Task Manager instead of the one in Windows.
ctrl_shift_esc = true
# Volume keys go through Pilune and show the level on the pill.
volume = true

[chat]
# Off by default. An empty shortcut turns it off. Provider: \"claude_code\", \"codex\" or \"api_key\".
enabled = false
shortcut = \"Alt+C\"
provider = \"claude_code\"
# With an API key: \"openai\" or \"anthropic\", the full HTTPS address and the model name.
api = \"openai\"
address = \"\"
model = \"\"

[screenshot]
# \"pilune\" or \"windows\".
tool = \"pilune\"
# Print Screen opens Pilune's screenshot tool.
print_screen = false
# For example \"Ctrl+Shift+S\". Empty is off.
shortcut = \"\"
# Where screenshots go. Empty is Pictures\\Pilune.
folder = \"\"

[tray]
# Icons hidden from the tray panel too. Show them again in Apps.
hidden = []
# Tray icons always on the bar. Leave this out on the first run to copy them from Windows.
# pinned = []
# Order of the hidden icons in the tray panel.
order = []

[cleanup]
# Days a project must be idle, folders to skip, and choices that differ from the defaults.
project_days = 30
ignored = []
toggled = []

[ram]
# Memory areas to clean, 1 to 8. 4 and 5 are off because they can make the computer stutter.
zones = [1, 2, 3, 6, 7, 8]
# Exe names to skip in area 1.
excluded = []
# Clean by itself when RAM passes 90% (always skips 4 and 5).
auto = false
# Put Start, Search and Widgets of Windows in efficiency mode while Pilune hides the taskbar.
quiet_windows = false

[github]
# Needs the gh command, signed in.
enabled = true

[dev_ports]
# More exe names to list in Dev ports, besides node, python, java, postgres and other well-known tools.
extra = []

[sites]
# Servers to watch, asked once a minute. For example:
# server = [{ name = \"api\", url = \"https://api.example.com/health\" }]

[clipboard]
# Keeps the last 30 copies in RAM. Pinned ones (up to 50 texts) are saved encrypted on this computer.
enabled = true

[coding_time]
enabled = true
# More apps to count as coding.
apps = []

[screen_time]
# Counts how long you use each app. Only app names and seconds, kept on this computer for eight days.
enabled = true

[wallpaper]
# Folder of the My pictures group. Empty is the Pictures folder of Windows.
folder = \"\"

[downloads]
# Where downloads go. Empty is the Downloads folder of Windows.
folder = \"\"
# Hand normal links to hyperdownload too while it runs.
use_hyperdownload = false

[task_manager]
# Record CPU, RAM, disk and GPU every minute for up to 30 days. Only app names and numbers, on this computer.
history = true

[updates]
# Ask GitHub once a day. A new version downloads in the background and installs the next time Pilune starts.
auto = true
";

/// Đọc cấu hình từ chuỗi TOML. Mọi lỗi đều kèm số dòng để báo trên pill.
pub fn parse(text: &str) -> Result<Config, String> {
    let src = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut cfg = toml_edit::de::from_str::<Config>(src).map_err(|err| {
        let line = err
            .span()
            .map(|r| line_of(src, r.start))
            .or_else(|| find_unknown_field_line(src, err.message()))
            .unwrap_or(1);
        crate::tf!("dòng {line}: {}", "line {line}: {}", err.message())
    })?;
    let mut keys = std::collections::HashSet::new();
    cfg.mail.accounts.retain(|entry| keys.insert(crate::widget::mail::entry_key(entry)));
    let t = &cfg.terminal;
    if !matches!(cfg.start.terminal.as_str(), "windows" | "pilune")
        || !matches!(t.shell.as_str(), "" | "cmd" | "git-bash" | "wsl")
        || !(0.15..=0.9).contains(&t.height) || !(8..=40).contains(&t.font_size)
        || t.font.trim().is_empty() || t.font.contains(char::is_control)
        || (t.enabled && t.hotkey() == 0)
    {
        return Err(crate::t!("Kiểm tra vỏ, phím Win, phông, cỡ chữ (8–40), chiều cao (0.15–0.9) và cách mở terminal.", "Check shell, Win key, font, size (8–40), height (0.15–0.9) and terminal command.").into());
    }
    // Ai chưa sửa bộ ô có sẵn của bản cũ thì nhận bộ gọn hiện nay.
    if cfg.bar.left == OLD_BAR.0 && cfg.bar.right == OLD_BAR.1 {
        let new = BarConfig::default();
        (cfg.bar.left, cfg.bar.right) = (new.left, new.right);
    }
    if cfg.pill.tiles == OLD_TILES {
        cfg.pill.tiles = default_tiles();
    }
    cfg.bar.height = cfg.bar.height.clamp(30, 50);
    cfg.bar.icon_size = cfg.bar.icon_size.clamp(16, 32);
    cfg.bar.icon_gap = cfg.bar.icon_gap.clamp(4, 24);
    cfg.bar.reveal_delay = cfg.bar.reveal_delay.min(5000);
    cfg.bar.slide = cfg.bar.slide.min(300);
    cfg.pill.pages.truncate(MAX_PAGES - 1);
    let mut lyrics = false;
    cfg.pill.pages.retain(|p| p.id.is_empty() || (p.id == "lyrics" && !std::mem::replace(&mut lyrics, true)));
    if lyrics {
        cfg.pill.lyrics_page_removed = false;
    } else if !cfg.pill.lyrics_page_removed && cfg.pill.pages.len() < MAX_PAGES - 1 {
        cfg.pill.pages.insert(0, PillPage { id: "lyrics".into(), ..Default::default() });
    }
    cfg.pill.notice_seconds = cfg.pill.notice_seconds.clamp(3, 15);
    cfg.appearance.glass_blur = cfg.appearance.glass_blur.min(100);
    cfg.appearance.glass_tint = cfg.appearance.glass_tint.min(100);
    cfg.appearance.glass_saturation = cfg.appearance.glass_saturation.min(100);
    // File cấu hình cũ chỉ có `kinh = true` thì tự hiểu thành chất liệu Kính mờ.
    if cfg.appearance.glass && cfg.appearance.material == Material::Wallpaper {
        cfg.appearance.material = Material::FrostedGlass;
    }
    cfg.apps.sanitize_groups();
    Ok(cfg)
}

/// Sửa một mục trong chuỗi TOML mà giữ nguyên ghi chú, thứ tự và các khoá lạ.
pub fn edit(text: &str, e: &Edit) -> Result<String, String> {
    let (bom, src) = match text.strip_prefix('\u{feff}') {
        Some(rest) => ("\u{feff}", rest),
        None => ("", text),
    };
    let mut doc = src.parse::<toml_edit::DocumentMut>().map_err(|err| {
        let line = err.span().map(|r| line_of(src, r.start)).unwrap_or(1);
        crate::tf!("dòng {line}: {}", "line {line}: {}", err.message())
    })?;

    match e {
        Edit::Page(tab, backup, undo) => backup.apply(&mut doc, *tab, *undo)?,
        Edit::PillPages { first, pages, removed } => {
            let pill = table_mut(&mut doc, "pill")?;
            // Khi chỉ đổi tên hay thêm trang, giữ cả ghi chú giữa các phần tử của mảng cũ.
            let update_tiles = |t: &mut toml_edit::Table, ids: &[String]| {
                let same = t.get("tiles").and_then(toml_edit::Item::as_array).is_some_and(|arr| {
                    arr.iter().map(toml_edit::Value::as_str).eq(ids.iter().map(|s| Some(s.as_str())))
                });
                if !same {
                    set_value(t, "tiles", str_array(ids));
                }
            };
            update_tiles(pill, first);
            let mut tables = pill.remove("pages").and_then(|i| i.into_array_of_tables().ok()).unwrap_or_default();
            // Khớp chỉ số với trang mặc định vừa chèn khi đọc file cũ, giữ ghi chú theo đúng trang.
            let implicit = tables.len() < MAX_PAGES - 1
                && pill.get("lyrics_page_removed").and_then(toml_edit::Item::as_bool) != Some(true)
                && !tables.iter().any(|t| t.get("id").and_then(toml_edit::Item::as_str) == Some("lyrics"));
            if implicit {
                let mut first = toml_edit::Table::new();
                if let Some(pos) = tables.get(0).and_then(toml_edit::Table::position) {
                    first.set_position(pos);
                }
                tables = std::iter::once(first).chain(tables).collect();
            }
            if pages.iter().any(|p| p.id == "lyrics") {
                pill.remove("lyrics_page_removed");
            } else {
                set_value(pill, "lyrics_page_removed", true.into());
            }
            if let Some(i) = *removed && i < tables.len() {
                tables.remove(i);
            }
            for (i, page) in pages.iter().enumerate() {
                if i == tables.len() {
                    tables.push(toml_edit::Table::new());
                }
                let table = tables.get_mut(i).unwrap();
                set_value(table, "name", page.name.as_str().into());
                update_tiles(table, &page.tiles);
                if page.id.is_empty() {
                    table.remove("id");
                } else {
                    set_value(table, "id", page.id.as_str().into());
                }
            }
            while tables.len() > pages.len() {
                tables.remove(tables.len() - 1);
            }
            if !tables.is_empty() {
                pill.insert("pages", toml_edit::Item::ArrayOfTables(tables));
            }
        }
        Edit::PinnedApps(apps) => {
            let t = table_mut(&mut doc, "apps")?;
            set_value(t, "pinned", str_array(apps));
        }
        Edit::AppOrder(order) => {
            let t = table_mut(&mut doc, "apps")?;
            set_value(t, "order", str_array(order));
        }
        Edit::AppGroups { groups, order } => {
            let rows = groups.iter().map(|g| {
                let mut row = toml_edit::InlineTable::new();
                row.insert("name", g.name.as_str().into());
                row.insert("apps", str_array(&g.apps));
                row
            });
            let t = table_mut(&mut doc, "apps")?;
            set_value(t, "groups", toml_edit::Value::Array(toml_edit::Array::from_iter(rows)));
            set_value(t, "order", str_array(order));
        }
        Edit::HiddenApps(hidden) => {
            let t = table_mut(&mut doc, "apps")?;
            set_value(t, "hidden", str_array(hidden));
        }
        Edit::AppIcon(id, file) => {
            let t = table_mut(&mut doc, "apps")?;
            match file {
                Some(file) => {
                    let item = t.entry("icons").or_insert_with(|| toml_edit::Item::Table(toml_edit::Table::new()));
                    let icons = as_table(item).ok_or_else(|| crate::t!("mục [apps.icons] không phải bảng", "[apps.icons] must be a table").to_string())?;
                    set_value(icons, id, file.as_str().into());
                }
                None => {
                    if let Some(icons) = t.get_mut("icons").and_then(as_table) {
                        icons.remove(id);
                    }
                }
            }
        }
        Edit::StartPins(apps) => {
            let t = table_mut(&mut doc, "start")?;
            set_value(t, "pinned", str_array(apps));
        }
        Edit::StartHidden(apps) => {
            let t = table_mut(&mut doc, "start")?;
            set_value(t, "hidden", str_array(apps));
        }
        Edit::Tray { pinned, order } => {
            let t = table_mut(&mut doc, "tray")?;
            set_value(t, "pinned", str_array(pinned));
            set_value(t, "order", str_array(order));
        }
        Edit::CleanZones(zones) => {
            let t = table_mut(&mut doc, "ram")?;
            set_value(t, "zones", u8_array(zones));
        }
        Edit::AutoClean(on) => {
            let t = table_mut(&mut doc, "ram")?;
            set_value(t, "auto", toml_edit::Value::from(*on));
        }
        Edit::Sites(list) => {
            let rows = list.iter().map(|s| {
                let mut row = toml_edit::InlineTable::new();
                row.insert("name", s.name.as_str().into());
                row.insert("url", s.url.as_str().into());
                row
            });
            let t = table_mut(&mut doc, "sites")?;
            set_value(t, "server", toml_edit::Value::Array(toml_edit::Array::from_iter(rows)));
        }
        Edit::Put(section, key, value) => {
            let value = match value {
                Value::Bool(v) => (*v).into(),
                Value::Text(v) => v.as_str().into(),
                Value::Int(v) => (*v).into(),
                Value::Number(v) => (*v).into(),
                Value::List(v) => str_array(v),
            };
            let (first, rest) = section.split_once('.').map_or((section.as_str(), None), |(a, b)| (a, Some(b)));
            let mut t = table_mut(&mut doc, first)?;
            if let Some(name) = rest {
                t.set_implicit(true);
                let item = t.entry(name).or_insert_with(|| toml_edit::Item::Table(toml_edit::Table::new()));
                t = as_table(item).ok_or_else(|| crate::tf!("mục [{section}] không phải bảng", "[{section}] must be a table"))?;
            }
            set_value(t, key, value);
        }
    }

    Ok(format!("{bom}{doc}"))
}

/// Kết quả xuất cấu hình sang máy khác (`.pilune`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportReport {
    /// Nội dung TOML đã bỏ thông tin riêng của máy hiện tại.
    pub toml: String,
    /// Danh sách các mục đã bỏ khi xuất để báo rõ cho người dùng.
    pub stripped: Vec<String>,
}

impl ExportReport {
    /// Tóm tắt gọn những gì đã bỏ để hiện ngay trên trang Giới thiệu.
    pub fn summary(&self) -> String {
        if self.stripped.is_empty() {
            crate::t!("Đã xuất cấu hình. Khoá bí mật nằm trong Credential Manager nên không có trong file xuất.", "Settings exported. Secrets stay in Credential Manager.").into()
        } else {
            crate::tf!(
                "Đã xuất cấu hình. Đã bỏ: {}. Khoá bí mật trong Credential Manager không được xuất.", "Settings exported. Skipped: {}. Secrets stay in Credential Manager.",
                self.stripped.join(", ")
            )
        }
    }
}

/// Chuỗi là đường dẫn tuyệt đối gắn với máy này (ổ đĩa hoặc UNC), không phải AUMID hay `%LOCALAPPDATA%`.
fn is_machine_path(s: &str) -> bool {
    let b = s.as_bytes();
    s.starts_with("\\\\")
        || s.starts_with('/')
        || (b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'\\' | b'/'))
}

/// Lọc bỏ các phần tử là đường dẫn tuyệt đối của máy này trong một mảng TOML. Trả `true` nếu có bỏ bớt.
fn strip_paths_in_array(doc: &mut toml_edit::DocumentMut, section: &str, key: &str) -> bool {
    let Some(table) = doc.get_mut(section).and_then(as_table) else { return false };
    let Some(arr) = table.get_mut(key).and_then(|i| i.as_array_mut()) else { return false };
    let before = arr.len();
    arr.retain(|v| v.as_str().is_none_or(|s| !is_machine_path(s)));
    arr.len() != before
}

/// Tạo bản TOML mang sang máy khác: bỏ địa chỉ thư, lịch đã nối, thư mục riêng, icon riêng và đường dẫn ổ đĩa.
pub fn export_portable(text: &str) -> Result<ExportReport, String> {
    // Kiểm tra bản gốc bằng đúng bộ đọc cấu hình trước khi xuất.
    parse(text)?;
    let (bom, src) = match text.strip_prefix('\u{feff}') {
        Some(rest) => ("\u{feff}", rest),
        None => ("", text),
    };
    let mut doc = src.parse::<toml_edit::DocumentMut>().map_err(|err| {
        let line = err.span().map(|r| line_of(src, r.start)).unwrap_or(1);
        crate::tf!("dòng {line}: {}", "line {line}: {}", err.message())
    })?;
    let mut stripped = Vec::new();

    if let Some(t) = doc.get_mut("mail").and_then(as_table) {
        for key in ["microsoft_client_id", "google_client_id", "google_client_secret"] {
            t.remove(key);
        }
    }
    if let Some(t) = doc.get_mut("mail").and_then(as_table)
        && t.get("accounts").and_then(|i| i.as_array()).is_some_and(|a| !a.is_empty())
    {
        set_value(t, "accounts", str_array(&[]));
        stripped.push(crate::t!("địa chỉ thư ([mail].accounts)", "email addresses ([mail].accounts)").into());
    }

    if let Some(t) = doc.get_mut("calendar").and_then(as_table)
        && t.get("sources").and_then(|i| i.as_array()).is_some_and(|a| !a.is_empty())
    {
        set_value(t, "sources", str_array(&[]));
        stripped.push(crate::t!("lịch đã nối ([calendar].sources)", "linked calendars ([calendar].sources)").into());
    }

    for (section, name) in [("wallpaper", crate::t!("hình nền", "wallpapers")), ("screenshot", crate::t!("ảnh chụp", "screenshots")), ("downloads", crate::t!("file tải xuống", "downloads"))] {
        if let Some(t) = doc.get_mut(section).and_then(as_table)
            && t.get("folder").and_then(|i| i.as_str()).is_some_and(|s| !s.trim().is_empty())
        {
            set_value(t, "folder", "".into());
            stripped.push(crate::tf!("thư mục {name} ([{section}].folder)", "{name} folder ([{section}].folder)"));
        }
    }

    if let Some(t) = doc.get_mut("start").and_then(as_table)
        && t.get("project_folders").and_then(|i| i.as_array()).is_some_and(|a| !a.is_empty())
    {
        set_value(t, "project_folders", str_array(&[]));
        stripped.push(crate::t!("thư mục dự án ([start].project_folders)", "project folder ([start].project_folders)").into());
    }

    if let Some(t) = doc.get_mut("apps").and_then(as_table)
        && let Some(icons) = t.get_mut("icons").and_then(as_table)
        && !icons.is_empty()
    {
        icons.clear();
        stripped.push(crate::t!("icon riêng của app ([apps.icons])", "custom app icons ([apps.icons])").into());
    }

    let mut dropped_app_paths = false;
    for (sec, key) in [
        ("apps", "pinned"),
        ("apps", "order"),
        ("apps", "hidden"),
        ("start", "pinned"),
        ("start", "hidden"),
    ] {
        dropped_app_paths |= strip_paths_in_array(&mut doc, sec, key);
    }
    if let Some(t) = doc.get_mut("apps").and_then(as_table) {
        if let Some(arr) = t.get_mut("groups").and_then(|i| i.as_array_mut()) {
            for v in arr.iter_mut() {
                if let Some(tbl) = v.as_inline_table_mut()
                    && let Some(apps) = tbl.get_mut("apps").and_then(|i| i.as_array_mut())
                {
                    let before = apps.len();
                    apps.retain(|x| x.as_str().is_none_or(|s| !is_machine_path(s)));
                    dropped_app_paths |= apps.len() != before;
                }
            }
        } else if let Some(arr) = t.get_mut("groups").and_then(|i| i.as_array_of_tables_mut()) {
            for tbl in arr.iter_mut() {
                if let Some(apps) = tbl.get_mut("apps").and_then(|i| i.as_array_mut()) {
                    let before = apps.len();
                    apps.retain(|x| x.as_str().is_none_or(|s| !is_machine_path(s)));
                    dropped_app_paths |= apps.len() != before;
                }
            }
        }
    }
    if dropped_app_paths {
        stripped.push(crate::t!("đường dẫn app riêng trên máy này ([apps], [start])", "local app paths ([apps], [start])").into());
    }

    if let Some(plugins) = doc.get_mut("plugin").and_then(as_table) {
        let mut dropped_plugin_paths = false;
        for (_, item) in plugins.iter_mut() {
            if let Some(sub) = as_table(item) {
                for (_, val) in sub.iter_mut() {
                    if val.as_str().is_some_and(is_machine_path) {
                        *val = toml_edit::Item::Value("".into());
                        dropped_plugin_paths = true;
                    }
                }
            }
        }
        if dropped_plugin_paths {
            stripped.push(crate::t!("đường dẫn riêng trong cài đặt plugin ([plugin])", "local paths in plugin settings ([plugin])").into());
        }
    }

    let toml = format!("{bom}{doc}");
    parse(&toml)?;
    Ok(ExportReport { toml, stripped })
}

fn line_of(text: &str, byte_offset: usize) -> usize {
    let end = byte_offset.min(text.len());
    text[..end].bytes().filter(|&b| b == b'\n').count() + 1
}

/// Dự phòng khi lỗi từ `serde` (`deny_unknown_fields`) không trả về vị trí trong file.
fn find_unknown_field_line(src: &str, msg: &str) -> Option<usize> {
    let rest = msg.strip_prefix("unknown field `")?;
    let field = rest.split('`').next()?;
    for (i, line) in src.lines().enumerate() {
        let trimmed = line.trim_start();
        if trimmed.starts_with('#') {
            continue;
        }
        if let Some(after) = trimmed.strip_prefix(field) {
            let after = after.trim_start();
            if after.starts_with('=') || after.starts_with('.') {
                return Some(i + 1);
            }
        }
        if trimmed == format!("[{field}]") || trimmed.starts_with(&format!("[{field}.")) {
            return Some(i + 1);
        }
    }
    None
}

fn table_mut<'a>(doc: &'a mut toml_edit::DocumentMut, name: &str) -> Result<&'a mut toml_edit::Table, String> {
    if !doc.contains_key(name) {
        doc.insert(name, toml_edit::Item::Table(toml_edit::Table::new()));
    }
    doc.get_mut(name).and_then(as_table).ok_or_else(|| crate::tf!("mục [{name}] không phải bảng", "[{name}] must be a table"))
}

/// Bảng để sửa. Bảng viết gọn trên một dòng (`thoi_tiet = { noi = "Huế" }`) được đổi thành bảng thường.
fn as_table(item: &mut toml_edit::Item) -> Option<&mut toml_edit::Table> {
    if item.is_inline_table() {
        *item = toml_edit::Item::Table(std::mem::take(item).into_table().ok()?);
    }
    item.as_table_mut()
}

fn set_value(table: &mut toml_edit::Table, key: &str, mut val: toml_edit::Value) {
    if let Some(toml_edit::Item::Value(existing)) = table.get_mut(key) {
        // Giữ nguyên khoảng trắng và ghi chú cuối dòng đang gắn trên giá trị cũ.
        *val.decor_mut() = existing.decor().clone();
        *existing = val;
    } else {
        table.insert(key, toml_edit::Item::Value(val));
    }
}

fn str_array(items: &[String]) -> toml_edit::Value {
    toml_edit::Value::Array(toml_edit::Array::from_iter(items.iter().map(String::as_str)))
}

fn u8_array(items: &[u8]) -> toml_edit::Value {
    toml_edit::Value::Array(toml_edit::Array::from_iter(items.iter().map(|&n| i64::from(n))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uncommented_examples_load_together() {
        let mut text = String::new();
        for line in DEFAULT.lines() {
            let example = line.strip_prefix("# ").filter(|s| {
                s.starts_with("[[") || s.split_once(" = ").is_some_and(|(key, _)| !key.contains(' '))
            });
            text.push_str(example.unwrap_or(line));
            text.push('\n');
        }
        let cfg = parse(&text).unwrap();
        assert_eq!(cfg.pill.pages[0].id, "lyrics");
        assert_eq!(cfg.pill.pages[1].tiles, ["machine", "network", "disks"]);
        assert_eq!(cfg.apps.pinned, Some(vec![]));
        assert_eq!(cfg.start.pinned, Some(vec![]));
        assert_eq!(cfg.tray.pinned, Some(vec![]));
        assert_eq!(cfg.sites.server[0].name, "api");
    }

    #[test]
    fn ram_quiet_windows_defaults_false_and_keeps_old_config_valid() {
        assert!(!Config::default().ram.quiet_windows);
        assert!(!parse("[ram]\nauto = true\n").unwrap().ram.quiet_windows);
        assert!(!parse(DEFAULT).unwrap().ram.quiet_windows);
        assert!(DEFAULT.contains("quiet_windows = false"));
        let edited = edit(DEFAULT, &Edit::Put("ram".into(), "quiet_windows".into(), Value::Bool(true))).unwrap();
        assert!(parse(&edited).unwrap().ram.quiet_windows);
    }

    #[test]
    fn terminal_defaults_and_choices(){
        let old=parse("[start]\nwin_key = false").unwrap();
        assert_eq!(old.start.terminal,"windows");
        assert_eq!(old.terminal.shortcut,"win+\x60");
        assert_eq!(old.terminal.hotkey(),192);
        assert_eq!(parse(DEFAULT).unwrap().terminal,old.terminal);
        let c=parse("[terminal]\nshell='cmd'\nshortcut='win+t'\nheight=0.6\nfont_size=16\n[start]\nterminal='pilune'").unwrap();
        assert!(!c.terminal.admin);
        assert!(parse("[terminal]\nadmin=true").unwrap().terminal.admin);
        assert_eq!(c.terminal.hotkey(),84);
        assert_eq!(c.start.terminal,"pilune");
        assert!(parse("[terminal]\nshell='cmd /c echo'").is_err());
        assert!(parse("[terminal]\nheight=nan").is_err());
        assert!(parse("[terminal]\nla=true").is_err());
    }
    #[test]
    fn the_pill_follows_the_bar_unless_it_has_its_own_edge() {
        let edges = |text: &str| parse(text).map(|c| (c.bar_below(), c.pill_below())).unwrap();
        assert_eq!(edges(""), (false, false));
        assert_eq!(edges(DEFAULT), (false, false));
        assert_eq!(edges("[bar]\nposition = \"bottom\"\n"), (true, true));
        assert_eq!(edges("[bar]\nposition = \"bottom\"\n[pill]\nedge = \"top\"\n"), (true, false));
        assert_eq!(edges("[pill]\nedge = \"bottom\"\n"), (false, true));
        for text in ["", DEFAULT] {
            let pill = parse(text).unwrap().pill;
            assert_eq!((pill.reserve_space, pill.hide_after, pill.stay_for_music), (false, 5, true));
        }
    }

    #[test]
    fn pill_today_defaults_true_and_can_be_turned_off() {
        assert!(Config::default().pill.today);
        assert!(parse("").unwrap().pill.today);
        assert!(parse(DEFAULT).unwrap().pill.today);
        assert!(!parse("[pill]\ntoday = false\n").unwrap().pill.today);
    }

    #[test]
    fn win_game_default_and_opt_in() {
        assert!(!parse("").unwrap().keys.block_win_in_games);
        assert!(parse("[keys]\nblock_win_in_games = true").unwrap().keys.block_win_in_games);
        assert!(DEFAULT.contains("block_win_in_games = false"));
    }

    #[test]
    fn admin_switch_stays_off_on_denial() {
        let mut config = parse("").unwrap().permissions;
        assert!(!config.admin);
        assert!(parse("[permissions]\nadmin = true").unwrap().permissions.admin);
        assert!(parse("[ram]\nskip_admin_prompt = true").is_ok(), "file cấu hình cũ vẫn phải đọc được");
        assert!(config.change(true, false).is_none());
        assert!(!config.admin);
        assert!(config.change(true, true).is_some());
        assert!(config.admin);
    }

    #[test]
    fn keys_defaults_true_and_keeps_old_config_working() {
        let def = Config::default();
        assert!((def.keys.win_a, def.keys.win_b, def.keys.volume) == (true, true, true));
        let empty = parse("").unwrap();
        assert_eq!(empty.keys, def.keys);
        let from_default = parse(DEFAULT).unwrap();
        assert_eq!(from_default.keys, def.keys);
        assert!(DEFAULT.contains("[keys]"));
        let partial = parse("[keys]\nwin_a = false\nvolume = false\n").unwrap();
        assert!(!partial.keys.win_a && partial.keys.win_b && !partial.keys.volume);
    }

    #[test]
    fn screenshot_defaults_and_preserves_old_configs() {
        let def = Config::default();
        assert_eq!(def.screenshot.tool, SnapTool::Pilune);
        assert!(!def.screenshot.print_screen);
        assert!(def.screenshot.shortcut.is_empty() && def.screenshot.folder.is_empty());
        assert_eq!(parse("").unwrap().screenshot, def.screenshot);
        assert_eq!(parse(DEFAULT).unwrap().screenshot, def.screenshot);
        assert!(DEFAULT.contains("[screenshot]"));
        let custom = parse("[screenshot]\ntool = \"windows\"\nprint_screen = true\nshortcut = \"Ctrl+Shift+S\"\nfolder = \"D:\\\\Anh\"\n").unwrap();
        assert_eq!(custom.screenshot.tool, SnapTool::Windows);
        assert!(custom.screenshot.print_screen);
        assert_eq!(custom.screenshot.shortcut, "Ctrl+Shift+S");
        assert_eq!(custom.screenshot.folder, "D:\\Anh");
    }

    #[test]
    fn start_hidden_and_pinned_only_parse_and_round_trip() {
        // Cấu hình cũ không có `hidden` và `pinned_only` vẫn đọc bình thường.
        let old = parse("[start]\nwin_key = true\n").unwrap();
        assert!(old.start.hidden.is_empty());
        assert!(!old.start.pinned_only);
        assert!(!parse(DEFAULT).unwrap().start.pinned_only);

        let edited = edit(DEFAULT, &Edit::StartHidden(vec!["discord".into()])).unwrap();
        assert_eq!(parse(&edited).unwrap().start.hidden, vec!["discord"]);
        let pinned = parse("[start]\npinned_only = true\nhidden = [\"a\", \"b\"]\n").unwrap();
        assert!(pinned.start.pinned_only);
        assert_eq!(pinned.start.hidden, vec!["a", "b"]);
    }

    #[test]
    fn app_order_hidden_and_custom_icons_roundtrip_and_keep_old_configs_valid() {
        let old = "[apps]\npinned = [\"code\"]\n";
        let parsed = parse(old).unwrap();
        assert_eq!(parsed.apps.pinned, Some(vec!["code".into()]));
        assert!(parsed.apps.order.is_empty());
        assert!(parsed.apps.hidden.is_empty());
        assert!(parsed.apps.icons.is_empty());

        let s1 = edit(DEFAULT, &Edit::AppOrder(vec!["discord".into(), "code".into()])).unwrap();
        let s2 = edit(&s1, &Edit::HiddenApps(vec!["spotify".into()])).unwrap();
        let id = r"%LOCALAPPDATA%\programs\code\code.exe";
        let s3 = edit(&s2, &Edit::AppIcon(id.into(), Some("abcd1234.png".into()))).unwrap();
        let cfg = parse(&s3).unwrap();
        assert_eq!(cfg.apps.order, ["discord", "code"]);
        assert_eq!(cfg.apps.hidden, ["spotify"]);
        assert_eq!(cfg.apps.icons.get(id).map(String::as_str), Some("abcd1234.png"));

        let s4 = edit(&s3, &Edit::AppIcon(id.into(), None)).unwrap();
        assert!(parse(&s4).unwrap().apps.icons.is_empty());
    }

    #[test]
    fn pill_notice_seconds_defaults_6_clamps_3_to_15_and_edits_as_integer() {
        assert_eq!(Config::default().pill.notice_seconds, 6);
        assert_eq!(parse("").unwrap().pill.notice_seconds, 6);
        assert_eq!(parse(DEFAULT).unwrap().pill.notice_seconds, 6);
        assert!(DEFAULT.contains("notice_seconds = 6"));
        assert_eq!(parse("[pill]\nnotice_seconds = 1\n").unwrap().pill.notice_seconds, 3);
        assert_eq!(parse("[pill]\nnotice_seconds = 3\n").unwrap().pill.notice_seconds, 3);
        assert_eq!(parse("[pill]\nnotice_seconds = 15\n").unwrap().pill.notice_seconds, 15);
        assert_eq!(parse("[pill]\nnotice_seconds = 99\n").unwrap().pill.notice_seconds, 15);

        let edited = edit(DEFAULT, &Edit::Put("pill".into(), "notice_seconds".into(), Value::Int(11))).unwrap();
        assert!(edited.contains("notice_seconds = 11"), "{edited}");
        assert_eq!(parse(&edited).unwrap().pill.notice_seconds, 11);
    }

    #[test]
    fn pill_download_notices_defaults_true_and_can_be_disabled() {
        assert!(Config::default().pill.download_notices);
        assert!(parse("").unwrap().pill.download_notices);
        assert!(parse(DEFAULT).unwrap().pill.download_notices);
        assert!(DEFAULT.contains("download_notices = true"));
        assert!(!parse("[pill]\ndownload_notices = false\n").unwrap().pill.download_notices);
    }

    #[test]
    fn appearance_defaults_and_old_config_still_parses() {
        let def = Config::default();
        assert_eq!(def.appearance.size, UiSize::Medium);
        assert_eq!(def.appearance.font_weight, FontWeight::Regular);
        assert_eq!(def.appearance.motion, MotionFeel::Bouncy);
        assert_eq!(def.appearance.motion_speed, MotionSpeed::Normal);
        assert_eq!(parse("").unwrap().appearance, def.appearance);
        assert_eq!(parse(DEFAULT).unwrap().appearance, def.appearance);
        assert!(DEFAULT.contains("[appearance]"));

        assert_eq!(UiSize::Small.factor(), 0.9);
        assert_eq!(UiSize::Medium.factor(), 1.0);
        assert_eq!(UiSize::Large.factor(), 1.12);
        assert_eq!(UiSize::ExtraLarge.factor(), 1.25);

        assert_eq!(FontWeight::Light.delta(), -100);
        assert_eq!(FontWeight::Regular.delta(), 0);
        assert_eq!(FontWeight::Bold.delta(), 100);

        assert_eq!(MotionSpeed::Slow.factor(), 1.35);
        assert_eq!(MotionSpeed::Normal.factor(), 1.0);
        assert_eq!(MotionSpeed::Fast.factor(), 0.72);

        let custom = parse(
            "[appearance]\nsize = \"extra_large\"\nfont_weight = \"bold\"\nmotion = \"smooth\"\nmotion_speed = \"fast\"\nglass = true\n",
        )
        .unwrap();
        assert_eq!(custom.appearance.size, UiSize::ExtraLarge);
        assert_eq!(custom.appearance.font_weight, FontWeight::Bold);
        assert_eq!(custom.appearance.motion, MotionFeel::Smooth);
        assert_eq!(custom.appearance.motion_speed, MotionSpeed::Fast);
        assert!(!def.appearance.glass);
        assert!(custom.appearance.glass);
        assert_eq!(custom.appearance.material, Material::FrostedGlass);
        assert!(DEFAULT.contains("theme = \"wallpaper\""));

        // Chất liệu Kính lỏng (chừa cho việc 27) đọc được mà không lỗi.
        let liquid = parse("[appearance]\nmaterial = \"liquid_glass\"\ncorners = \"square\"\nthin_border = true\n").unwrap();
        assert_eq!(liquid.appearance.material, Material::LiquidGlass);
        assert_eq!(liquid.appearance.corners, Corners::Square);
        assert!(liquid.appearance.thin_border);
    }

    #[test]
    fn fullscreen_bar_and_week_start_defaults_and_parse() {
        let def = Config::default();
        assert_eq!(def.bar.fullscreen, FullscreenBar::Hidden);
        assert_eq!(def.calendar.week_start, WeekStart::Monday);
        assert_eq!(parse("").unwrap().bar.fullscreen, FullscreenBar::Hidden);
        assert_eq!(parse("").unwrap().calendar.week_start, WeekStart::Monday);
        assert_eq!(parse(DEFAULT).unwrap().bar.fullscreen, FullscreenBar::Hidden);
        assert_eq!(parse(DEFAULT).unwrap().calendar.week_start, WeekStart::Monday);
        assert!(DEFAULT.contains("fullscreen = \"hidden\""));
        assert!(DEFAULT.contains("week_start = \"monday\""));

        let cfg = parse("[bar]\nfullscreen = \"edge_touch\"\n[calendar]\nweek_start = \"sunday\"\n").unwrap();
        assert_eq!(cfg.bar.fullscreen, FullscreenBar::EdgeTouch);
        assert_eq!(cfg.calendar.week_start, WeekStart::Sunday);

        assert_eq!((0..7).map(|w| WeekStart::Monday.offset(w)).collect::<Vec<_>>(), [0, 1, 2, 3, 4, 5, 6]);
        assert_eq!((0..7).map(|w| WeekStart::Sunday.offset(w)).collect::<Vec<_>>(), [1, 2, 3, 4, 5, 6, 0]);
        assert_eq!(WeekStart::Sunday.names()[0], "CN");
        assert_eq!(WeekStart::Monday.names()[0], "T2");
    }

    #[test]
    fn export_portable_strips_emails_machine_paths_and_lists_what_was_removed() {
        let src = r#"
[appearance]
size = "large"
glass = true

[mail]
accounts = ["an@gmail.com", "bi@congty.vn imap.congty.vn"]
microsoft_client_id = "sample-client"
google_client_id = "sample-client"
google_client_secret = "sample-secret"

[calendar]
week_start = "sunday"
sources = ["Lịch việc"]

[wallpaper]
folder = "D:\\Anh\\Nen"

[screenshot]
folder = "D:\\Anh\\Chup"

[downloads]
folder = "D:\\Tai"

[start]
project_folders = ["E:\\code\\alpha", "C:\\Users\\demo\\work"]
pinned = ["Microsoft.WindowsTerminal_8wekyb3d8bbwe!App", "D:\\Tools\\custom.exe"]

[apps]
pinned = ["%LOCALAPPDATA%\\programs\\code\\code.exe", "E:\\portable\\tool.exe", "Discord"]
hidden = ["C:\\Games\\game.exe"]

[apps.icons]
"Discord" = "abc123.png"
"#;
        let report = export_portable(src).expect("cấu hình hợp lệ phải xuất được");
        let parsed = parse(&report.toml).expect("file xuất ra phải đọc lại hợp lệ");

        // Cài đặt chung giữ nguyên.
        assert_eq!(parsed.appearance.size, UiSize::Large);
        assert!(parsed.appearance.glass);
        assert_eq!(parsed.calendar.week_start, WeekStart::Sunday);

        // Địa chỉ thư, lịch đã nối, thư mục riêng, icon riêng và đường dẫn ổ đĩa riêng đều bị bỏ.
        assert!(parsed.mail.accounts.is_empty());
        assert_eq!(parsed.mail.microsoft_client_id, None);
        assert_eq!(parsed.mail.google_client_id, None);
        assert_eq!(parsed.mail.google_client_secret, None);
        assert!(parsed.calendar.sources.is_empty());
        assert!(parsed.wallpaper.folder.is_empty());
        assert!(parsed.screenshot.folder.is_empty() && parsed.downloads.folder.is_empty());
        assert!(parsed.start.project_folders.is_empty());
        assert!(parsed.apps.icons.is_empty());
        assert_eq!(parsed.start.pinned.as_deref(), Some(&["Microsoft.WindowsTerminal_8wekyb3d8bbwe!App".to_string()][..]));
        assert_eq!(
            parsed.apps.pinned.as_deref(),
            Some(&["%LOCALAPPDATA%\\programs\\code\\code.exe".to_string(), "Discord".to_string()][..])
        );
        assert!(parsed.apps.hidden.is_empty());

        // Không còn sót email hay đường dẫn ổ đĩa trong văn bản xuất ra.
        assert!(!report.toml.contains("gmail.com"));
        assert!(!report.toml.contains("D:\\Anh\\Nen"));
        assert!(!report.toml.contains("E:\\code\\alpha"));
        assert!(!report.toml.contains("abc123.png"));

        // Ghi rõ đã bỏ những gì.
        assert!(report.stripped.len() >= 5, "phải liệt kê đủ các mục đã bỏ: {:?}", report.stripped);
        let summary = report.summary();
        assert!(summary.contains("Credential Manager"), "{summary}");
        assert!(!summary.contains('—'), "không dùng gạch ngang dài: {summary}");
    }

    #[test]
    fn downloads_config_defaults_and_preserves_old_configs() {
        let def = Config::default();
        assert_eq!(def.downloads.folder, "");
        assert!(!def.downloads.use_hyperdownload);
        assert_eq!(parse("").unwrap().downloads, def.downloads);
        assert_eq!(parse(DEFAULT).unwrap().downloads, def.downloads);
        assert!(DEFAULT.contains("[downloads]"));

        let custom = parse("[downloads]\nfolder = \"D:/Tai\"\nuse_hyperdownload = true\n").unwrap();
        assert_eq!(custom.downloads.folder, "D:/Tai");
        assert!(custom.downloads.use_hyperdownload);
    }

    #[test]
    fn app_groups_old_config_parses_and_roundtrips() {
        let old = parse("[apps]\npinned = [\"code\"]\norder = [\"code\"]\n").unwrap();
        assert!(old.apps.groups.is_empty());
        assert!(DEFAULT.contains("groups = []"));
        assert!(parse(DEFAULT).unwrap().apps.groups.is_empty());

        let groups = vec![
            AppGroup { name: "Làm việc".into(), apps: vec!["code".into(), "term".into()] },
            AppGroup { name: "".into(), apps: vec!["edge".into(), "slack".into()] },
        ];
        let order = vec!["group:0".into(), "discord".into(), "group:1".into()];
        let edited = edit(DEFAULT, &Edit::AppGroups { groups: groups.clone(), order: order.clone() }).unwrap();
        let parsed = parse(&edited).unwrap();
        assert_eq!(parsed.apps.groups, groups);
        assert_eq!(parsed.apps.order, order);
    }

    #[test]
    fn untouched_old_layout_becomes_the_simple_one() {
        let new = Config::default();
        assert_eq!((new.bar.left.as_slice(), new.bar.right.len()), (["apps".to_string()].as_slice(), 0));
        let old = parse(r#"
[bar]
left = ["wallpaper", "project", "machine", "quota"]
right = ["apps", "github"]
[pill]
tiles = ["music", "weather", "agent", "project", "quota", "timer", "focus", "todos", "notifications", "dev_ports", "clipboard", "shelf", "layouts", "coding_time", "server", "calendar"]
"#).unwrap();
        assert_eq!((old.bar, old.pill.tiles), (new.bar, new.pill.tiles));

        let mine = parse("[bar]\nleft = [\"project\", \"machine\"]\nright = [\"apps\", \"github\"]\n[pill]\ntiles = [\"quota\"]").unwrap();
        assert_eq!(mine.bar.left, ["project", "machine"]);
        assert_eq!(mine.bar.right, ["apps", "github"]);
        assert_eq!(mine.pill.tiles, ["quota"]);
    }

    #[test]
    fn app_groups_sanitizes_duplicates_empty_and_single_groups_without_failing() {
        let broken = r#"
[apps]
order = ["group:0", "group:1", "group:2", "group:3", "group:99", "group:abc", "code"]
groups = [
  { name = "Trong", apps = [] },
  { name = "G1", apps = ["code", "term", "code", ""] },
  { name = "G2", apps = ["term", "edge"] },
  { name = "G3", apps = ["code", "slack", "figma"] },
]
"#;
        let cfg = parse(broken).expect("file sửa tay bị sai một phần không được lỗi cả file");
        assert_eq!(
            cfg.apps.groups,
            vec![
                AppGroup { name: "G1".into(), apps: vec!["code".into(), "term".into()] },
                AppGroup { name: "G3".into(), apps: vec!["slack".into(), "figma".into()] },
            ]
        );
        // group:0 (trống) bị bỏ, group:1 -> group:0, group:2 còn 1 app ("edge") tự tan thành "edge",
        // group:3 -> group:1, group:99 & nhom:abc bị bỏ, "code" đã nằm trong group:0 nên không lặp ở thu_tu.
        assert_eq!(cfg.apps.order, vec!["group:0", "edge", "group:1"]);
    }
}
