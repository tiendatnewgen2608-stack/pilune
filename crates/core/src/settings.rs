//! Cửa sổ Cài đặt: đang mở trang nào, và đổi từng khoá trong file cấu hình.
//!
//! Mọi thay đổi đi qua [`Edit::Put`]: ghi vào file rồi cấu hình mới quay lại bằng [`crate::msg::Event::Config`],
//! nên sửa bằng tay hay bằng cửa sổ này đều cho cùng kết quả.

use crate::app::{App, Open};
use crate::color::Color;
use crate::config::{Edit, Value};
use crate::data::{MonitorId, Ms, Tool, WallAsk, WallTab};
use crate::look::{self, CATALOG_PREFIX, CUSTOM_PREFIX, CatalogEntry, Corners, CustomTheme, GlassTune, Material, WALLPAPER_ID};
use crate::msg::{Action, Effect, Menu, Place, Sorted};
use crate::pill::FEEDBACK_MS;
use crate::widget::{self, Group, Info, WidgetId, find_tile, intern, zones};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tab {
    Hello,
    #[default]
    Bar,
    Pill,
    Look,
    Walls,
    Music,
    Alerts,
    Plugins,
    Apps,
    Start,
    Ai,
    Clock,
    Memory,
    Sort,
    Privacy,
    About,
}

impl Tab {
    pub const ALL: [Tab; 15] = [
        Tab::Bar,
        Tab::Pill,
        Tab::Look,
        Tab::Walls,
        Tab::Music,
        Tab::Alerts,
        Tab::Plugins,
        Tab::Apps,
        Tab::Start,
        Tab::Ai,
        Tab::Clock,
        Tab::Memory,
        Tab::Sort,
        Tab::Privacy,
        Tab::About,
    ];

    pub const ALL_WITH_HELLO: [Tab; 16] = [
        Tab::Hello,
        Tab::Bar,
        Tab::Pill,
        Tab::Look,
        Tab::Walls,
        Tab::Music,
        Tab::Alerts,
        Tab::Plugins,
        Tab::Apps,
        Tab::Start,
        Tab::Ai,
        Tab::Clock,
        Tab::Memory,
        Tab::Sort,
        Tab::Privacy,
        Tab::About,
    ];

    /// Một dòng nói trang này chỉnh gì, hiện dưới tên trang và ở các lối dẫn tới trang.
    pub fn about(self) -> &'static str {
        match self {
            Tab::Hello => crate::t!("Bấm vào phần bạn muốn chỉnh", "Click the part you want to change"),
            Tab::Bar => crate::t!("Vị trí, kích cỡ, tự ẩn và tiện ích", "Position, size, hiding and widgets"),
            Tab::Pill => crate::t!("Dáng, vị trí và các ô trong bảng", "Shape, position and panel tiles"),
            Tab::Look => crate::t!("Chủ đề, màu, cỡ chữ, ngôn ngữ và chuyển động", "Theme, colors, text size, language and motion"),
            Tab::Walls => crate::t!("Đổi hình nền cho từng màn hình", "Change the wallpaper of each display"),
            Tab::Music => crate::t!("Lời bài hát và bìa album trên pill", "Lyrics and album art on the pill"),
            Tab::Alerts => crate::t!("Tin hiện trên pill, app bị chặn và tải xuống", "Alerts on the pill, muted apps and downloads"),
            Tab::Plugins => crate::t!("Nối thêm dịch vụ khác vào thanh và pill", "Connect other services to the bar and pill"),
            Tab::Apps => crate::t!("Biểu tượng ứng dụng trên thanh và giờ tập trung", "App icons on the bar and focus time"),
            Tab::Start => crate::t!("Phím Win, Alt+Tab, terminal và chụp màn hình", "Win key, Alt+Tab, terminal and screenshots"),
            Tab::Ai => crate::t!("Trợ lý AI, GitHub và lệnh nhanh", "AI assistants, GitHub and quick commands"),
            Tab::Clock => crate::t!("Đồng hồ, lịch, nhắc hẹn và nơi xem thời tiết", "Clock, calendar, reminders and weather location"),
            Tab::Memory => crate::t!("Dọn máy, dọn RAM và sắp xếp file", "Clean up the PC and RAM, sort files"),
            Tab::Sort => crate::t!("Tự chuyển file vào đúng thư mục", "Move files into the right folders"),
            Tab::Privacy => crate::t!("Pilune gửi gì ra mạng và đặt lại cài đặt", "What Pilune sends online, and reset"),
            Tab::About => crate::t!("Phiên bản, cập nhật, sao lưu và báo lỗi", "Version, updates, backup and bug reports"),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Tab::Hello => crate::t!("Tổng quan", "Overview"),
            Tab::Bar => crate::t!("Thanh", "Bar"),
            Tab::Look => crate::t!("Chủ đề và chữ", "Theme and text"),
            Tab::Walls => crate::t!("Hình nền", "Wallpaper"),
            Tab::Pill => crate::t!("Pill và Notch", "Pill and notch"),
            Tab::Music => crate::t!("Nhạc và lời", "Music and lyrics"),
            Tab::Alerts => crate::t!("Thông báo", "Notifications"),
            Tab::Plugins => crate::t!("Plugin", "Plugins"),
            Tab::Apps => crate::t!("Ứng dụng", "Apps"),
            Tab::Start => crate::t!("Phím tắt và Start", "Shortcuts and Start"),
            Tab::Ai => crate::t!("AI và GitHub", "AI and GitHub"),
            Tab::Clock => crate::t!("Lịch và thời tiết", "Date and weather"),
            Tab::Memory => crate::t!("Tệp và dọn dẹp", "Files and cleanup"),
            Tab::Sort => crate::t!("Sắp xếp file", "Sort files"),
            Tab::Privacy => crate::t!("Riêng tư và đặt lại", "Privacy and reset"),
            Tab::About => crate::t!("Giới thiệu", "About"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Settings {
    pub page_undo: Option<crate::config::page::PageReset>,
    pub advanced: bool,
    pub reset: Option<bool>,
    pub display: usize,
    pub monitor: MonitorId,
    pub tab: Tab,
    /// Lần chạy đầu: trang Tổng quan có thêm nút Xong.
    pub hello: bool,
    /// Lần chuyển gần nhất là quay lại, nên trang mới vào từ bên trái.
    pub back: bool,
    /// Nhóm đang lọc và chữ đang tìm trong kho tiện ích.
    pub group: Option<Group>,
    pub query: String,
    /// Cụm đang chọn trong mô hình của thanh.
    pub picked: Option<WidgetId>,
    /// Plugin đang xem chi tiết.
    pub plugin: Option<WidgetId>,
    pub show_key: bool,
    pub plugin_form: PluginForm,
    /// Chỉ lưu số thứ tự clipboard, không giữ khoá người dùng chưa đồng ý.
    pub key_watch: Option<u32>,
    pub key_offer: Option<u32>,
    /// Ô đang gõ, chữ trong ô, và số lần mở ô để ô biết lúc nào phải lấy chữ mới.
    pub editing: Option<Slot>,
    pub text: String,
    pub turn: u32,
    pub mail: mail::Wizard,
    /// Thời điểm viên thuốc xem thử chuyển động co lại về cỡ nghỉ.
    pub motion_pulse_until: Option<Ms>,
    pub wheel_preview: Option<u8>,
    pub bar_size: Option<(bool, u8)>,
    pub bar_style: Option<(bool, u8)>,
    /// Chữ đang gõ trong ô "Tìm cài đặt" ở đầu cột trái.
    pub find: String,
    /// Dòng cài đặt vừa nhảy tới từ kết quả tìm, đang sáng lên một nhịp.
    pub highlight: Option<String>,
    pub highlight_until: Option<Ms>,
    /// Kết quả xuất hoặc nhập file cấu hình `.pilune` (`true` khi lỗi).
    pub io_note: Option<(String, bool)>,
    pub diagnostics_note: Option<&'static str>,
    /// Trang Thanh và trang Pill: đang xem phần sắp xếp (`false` là "Kiểu dáng").
    pub arrange: bool,
    pub delete_page: bool,
    /// Ô vừa được thêm hoặc chọn từ pill thật, để pill giả lập cuộn tới đúng ô đó.
    pub pill_reveal: Option<(WidgetId, u32)>,
    /// Kho chủ đề (chỉ nạp vào RAM khi mở, đóng là thả ngay).
    pub catalog_open: bool,
    pub catalog: Option<Vec<CatalogEntry>>,
    pub catalog_hits: Vec<usize>,
    pub catalog_query: String,
    pub catalog_scroll: usize,
    /// Danh sách chọn Chất liệu nền đang mở.
    pub material_menu: bool,
    /// Danh sách chọn việc khi bấm chỗ trống đang mở (`Some(false)` bấm đôi, `Some(true)` bấm giữa).
    pub blank_menu: Option<bool>,
    /// Thông báo kết quả chép / dán mã chia sẻ chủ đề (`true` là lỗi).
    pub share_note: Option<(String, bool)>,
    /// Chủ đề riêng đang chờ bấm lần hai trong 4 giây để xoá.
    pub delete_theme_confirm: Option<(String, Ms)>,
    /// Kho ảnh ở trang Hình nền, và màn hình sẽ nhận ảnh (`None` là tất cả).
    pub wall: WallTab,
    pub wall_on: Option<MonitorId>,
}

/// Chỉ giữ bản nháp trong trang hiện tại. Khoá chưa kiểm tra không vào cấu hình.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct PluginForm {
    pub draft: std::collections::BTreeMap<String, String>,
    pub checking: Option<Ms>,
    pub result: Option<Result<String, String>>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct PluginCheck {
    pub use_session: bool,
    pub id: WidgetId,
    pub turn: Ms,
    pub public: std::collections::BTreeMap<String, String>,
    pub secrets: std::collections::BTreeMap<String, String>,
}

// Bản nháp có cả ô công khai lẫn khoá. Không in giá trị khi ghi chẩn đoán.
impl std::fmt::Debug for PluginForm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PluginForm").field("checking", &self.checking).finish_non_exhaustive()
    }
}

impl std::fmt::Debug for PluginCheck {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PluginCheck").field("id", &self.id).field("turn", &self.turn).finish_non_exhaustive()
    }
}

impl Settings {
    /// Ảnh mà trang Hình nền đang cần.
    pub fn wall_ask(&self) -> WallAsk {
        WallAsk { tab: self.wall, big: true }
    }

    pub fn stage_field(&mut self, key: &str, text: &str) {
        let Some(id) = self.plugin else { return };
        let value = crate::plugin::clean_input(id, key, text);
        self.plugin_form.draft.insert(key.into(), value);
        self.plugin_form.result = None;
        self.text.clear();
        self.editing = None;
    }
}

/// Ô màu đang chọn bằng kính lúp lấy màu trên màn hình.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeColorSlot {
    Accent,
    Top,
    Deep,
}

/// Bản chụp chủ đề trước khi đổi để "Hoàn tác" trong 10 giây.
#[derive(Clone, Debug, PartialEq)]
pub struct ThemeSnapshot {
    pub theme: String,
    pub material: Material,
    pub glass: bool,
    pub background_top: String,
    pub background_bottom: String,
    pub corners: Corners,
    pub thin_border: bool,
    pub glass_opacity: u8,
    pub glass_tint: u8,
    pub glass_strength: u8,
    pub accent: String,
}

/// Trạng thái nút Hoàn tác chủ đề (tự biến mất sau 10 giây).
#[derive(Clone, Debug, PartialEq)]
pub struct ThemeUndo {
    pub prev: ThemeSnapshot,
    pub until: Ms,
}

/// Hạn nút Hoàn tác chủ đề: 10 giây.
pub const THEME_UNDO_MS: Ms = 10_000;
/// Hạn bấm lần hai để xoá chủ đề riêng: 4 giây.
const THEME_DELETE_MS: Ms = 4_000;

pub fn key_matches(hint: &str, text: &str) -> bool {
    let Some(prefix) = hint.strip_suffix('…').or_else(|| hint.strip_suffix("...")) else { return false };
    (3..=32).contains(&prefix.len()) && prefix.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        && text.starts_with(prefix) && (16..=2560).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_graphic())
}

pub mod mail;

/// Một ô gõ được.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Slot {
    FocusSite,
    FocusApp,
    PageName,
    Engine(Option<usize>),
    /// Mục và khoá trong file cấu hình.
    Text(String, String),
    /// Thêm một dòng vào danh sách.
    Append(String, String),
    /// Thêm server cần theo dõi: tên rồi tới địa chỉ, cách nhau bằng dấu cách.
    Site,
    /// Thêm lịch: tên rồi tới địa chỉ ICS. Địa chỉ là bí mật.
    Calendar,
    /// Tìm thành phố cho nơi xem thời tiết.
    City,
    /// Chọn thành phố cho Giờ thế giới.
    Zone,
    /// Khoá bí mật của plugin.
    Secret(WidgetId, String),
    /// Lưu chủ đề hiện tại thành chủ đề riêng mới.
    ThemeSaveName,
    /// Đổi tên một chủ đề riêng theo `id`.
    ThemeRename(String),
    /// Gõ hoặc dán tay mã chia sẻ `pilune-1:…`.
    ThemePasteCode,
}

/// Cụm đang được kéo đi, ngay trên thanh hoặc trong Cài đặt. Thứ tự trong `config` đổi theo từng bước kéo, thả ra mới ghi.
#[derive(Clone, Debug, PartialEq)]
pub struct Sorting {
    pub id: WidgetId,
    /// Màn hình có thanh đang bị kéo. `None` là kéo trong Cài đặt.
    pub bar: Option<MonitorId>,
    /// Đã ra khỏi hàng: thả tay là bỏ cụm.
    pub away: bool,
    /// Thứ tự lúc chưa kéo.
    before: (Vec<String>, Vec<String>),
}

/// Một phần của cụm mà người dùng chọn hiện hay không trên thanh.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Machine(crate::msg::Tab),
    Quota(Tool),
}

impl Part {
    fn key(self) -> &'static str {
        match self {
            Part::Machine(crate::msg::Tab::Gpu) => "gpu",
            Part::Machine(crate::msg::Tab::Ram) => "ram",
            Part::Machine(_) => "cpu",
            Part::Quota(tool) => tool.key(),
        }
    }
}

/// Bên nào của pill.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Do {
    Reset(Option<bool>),
    ResetPage,
    UndoPage,
    Advanced,
    ConfirmReset,
    Display(usize),
    /// Mở cửa sổ ở trang này, hoặc chuyển trang khi đã mở.
    Open(Tab),
    Close,
    Group(Option<Group>),
    Plugin(Option<WidgetId>),
    Put(String, String, Value),
    /// Bỏ một dòng khỏi danh sách.
    Remove(String, String, String),
    RemoveSite(String),
    RemoveCalendar(String),
    Mail(mail::Do),
    /// Đặt lên thanh, hoặc bỏ xuống khi `None`.
    Place(WidgetId, Option<Side>),
    /// Hiện hoặc ẩn một phần của cụm trên thanh. Phần cuối cùng còn lại thì không ẩn được.
    Part(WidgetId, Part),
    /// Một bước kéo cụm có mã `id`. Mốc có thể là một cụm khác, hoặc [`LEFT_END`], [`RIGHT_END`].
    Sort { id: u64, step: Sorted, bar: bool },
    /// Thêm một ô vào cuối bảng chính của pill, hoặc bỏ ô đó.
    Tile(WidgetId, bool),
    PillPage(usize),
    AddPage(bool),
    DeletePage(bool),
    /// Một bước kéo ô có mã `id` trong bảng chính, ở pill thật hay trong Cài đặt.
    TileSort { id: u64, step: Sorted },
    /// Mở trang Pill và chọn sẵn ô này.
    Tiles(Option<WidgetId>),
    /// Chuyển giữa phần "Kiểu dáng" (`false`) và phần sắp xếp (`true`) trong trang Thanh hoặc Pill.
    Arrange(bool),
    /// Mở kho tiện ích của thanh.
    Widgets,
    /// Chữ trong ô tìm tiện ích.
    Query(String),
    /// Chọn một cụm trong mô hình của thanh, hoặc một ô ở trang Pill.
    Pick(Option<WidgetId>),
    Edit(Option<Slot>),
    /// Chữ trong ô vừa đổi.
    Typing(String),
    /// Enter trong ô đang gõ.
    Typed(String),
    /// Ghi chữ đang có trong ô.
    Save,
    /// `Esc`: thôi gõ, thôi xem chi tiết, rồi mới đóng cửa sổ.
    Escape,
    Minimize,
    Tool(Tool, bool),
    PluginFolder,
    PluginReload,
    Account(WidgetId, Account),
    ToggleKey,
    CheckPlugin,
    UseSession,
    KeyPage,
    UseKey,
    SkipKey,
    /// Xoá khoá đã lưu của plugin.
    Forget(WidgetId, String),
    /// Chạy lại viên thuốc xem thử chuyển động trong trang Giao diện.
    PreviewMotion,
    PreviewWheel(i32),
    StatusIcon(&'static str),
    BarSize(bool, u8),
    BarStyle(bool, u8),
    FinishSize,
    /// Chữ đang gõ trong ô "Tìm cài đặt" ở cột trái.
    Find(String),
    /// Bấm một dòng trong kết quả tìm: nhảy tới đúng trang và làm sáng dòng đó một nhịp.
    Jump { tab: Tab, row: String },
    CopyDiagnostics,
    /// Xuất cấu hình sang file `.pilune`.
    ExportConfig,
    /// Nhập cấu hình từ file `.pilune`.
    ImportConfig,
    /// Xoá toàn bộ bộ nhớ đệm bìa album động.
    ClearArtworkCache,
    /// Chọn một chủ đề có sẵn, trong kho (`store:<id>`) hoặc riêng (`custom:<id>`).
    PickTheme(String),
    /// Hoàn tác về chủ đề trước đó trong vòng 10 giây.
    UndoTheme,
    /// Mở/đóng danh sách chọn Chất liệu nền.
    ToggleMaterialMenu,
    /// Mở/đóng danh sách chọn việc khi bấm chỗ trống (`false` bấm đôi, `true` bấm giữa).
    ToggleBlankMenu(bool),
    /// Đổi việc khi bấm chỗ trống (`false` bấm đôi, `true` bấm giữa) và đóng danh sách.
    SetBlank(bool, crate::config::BlankAction),
    /// Đổi chất liệu nền (độc lập với chủ đề).
    SetMaterial(Material),
    /// Chỉnh ba thanh kéo Kính mờ (`0..=100`).
    SetGlass { blur: Option<u8>, opacity: Option<u8>, tint: Option<u8> },
    /// Đặt ba thanh kéo Kính mờ về mặc định.
    ResetGlass,
    /// Đổi mức bo góc khung.
    SetCorners(Corners),
    /// Bật/tắt viền mảnh 1 px quanh khung nổi.
    SetThinBorder(bool),
    /// Mở công cụ lấy màu trên màn hình cho màu nhấn / nền trên / nền dưới.
    PickThemeColor(ThemeColorSlot),
    /// Nhận màu vừa chấm trên màn hình (`None` khi nhấn Esc).
    ApplyPickedColor(ThemeColorSlot, Option<Color>),
    /// Xoá chỉnh thêm màu nền trên/dưới để trở về màu gốc của chủ đề.
    ResetThemeColors,
    /// Mở hoặc đóng Kho chủ đề (đóng là thả RAM ngay).
    CatalogOpen(bool),
    WallTab(WallTab),
    WallOn(Option<MonitorId>),
    /// Một việc `Action::Wall*` cho màn hình đang chọn.
    Wall(Box<Action>),
    /// Tìm theo tên hoặc tác giả trong Kho chủ đề.
    CatalogQuery(String),
    /// Cuộn danh sách ảo Kho chủ đề theo số nấc chuột (dương là lên).
    CatalogScroll(i32),
    /// Cuộn tới hàng chỉ định trong Kho chủ đề.
    CatalogScrollTo(usize),
    /// Nhân bản một chủ đề riêng.
    DuplicateTheme(String),
    /// Xoá một chủ đề riêng (bấm hai lần).
    DeleteTheme(String),
    /// Chép mã chia sẻ `pilune-1:…` vào clipboard.
    CopyThemeCode,
    /// Đọc mã chia sẻ từ clipboard rồi áp dụng.
    PasteThemeCode,
    /// Áp dụng chuỗi mã chia sẻ (từ clipboard hoặc ô nhập).
    ApplyShareCode(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Account {
    Login,
    Cancel,
    Logout,
}

/// Việc `platform` phải làm.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    Reset(bool),
    Mail(u64, mail::Job),
    CancelMail(u64),
    /// Cất vào Credential Manager. Trống là xoá.
    Secret(String, String, String),
    CheckPlugin(Box<PluginCheck>),
    Account(WidgetId, Account),
    KeyPage,
    UseKey,
    Folder,
    Reload,
    Minimize,
    CopyDiagnostics,
    ExportConfig,
    ImportConfig,
    ClearArtworkCache,
    /// Ghi `%APPDATA%\Pilune\themes.toml` ở luồng nền.
    SaveThemes(String),
    /// Mở công cụ lấy màu màn hình sẵn có cho ô màu của chủ đề.
    PickColor(ThemeColorSlot),
    /// Đọc văn bản trên clipboard để dán mã chia sẻ chủ đề.
    PasteThemeCode,
}

/// Mốc ở cuối bên trái (sát pill) và cuối bên phải, cho lúc bên đó không còn cụm nào.
pub const LEFT_END: u64 = 0;
pub const RIGHT_END: u64 = 1;
/// Tên của cụm trạng thái trong `[bar]`. Không nằm trong `left` hay `right` thì nằm góc phải mặc định.
pub const STATUS_ID: WidgetId = "status";

pub const STATUS_ICONS: crate::lang::Table<(&'static str, &'static str)> = crate::lang::table!(label, [
    ("input", label("Bộ gõ", "Input")), ("wifi", "Wi-Fi"), ("sound", label("Loa", "Sound")), ("battery", label("Pin", "Battery")),
    ("battery_percent", label("Phần trăm pin", "Battery percent")), ("date", label("Ngày", "Date")), ("time", label("Giờ", "Time")), ("tray", label("Mũi tên khay", "Tray arrow")),
]);

/// Mã số của một cụm, dùng khi kéo đổi chỗ.
pub fn code(id: &str) -> u64 {
    id.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)) | 2
}

/// Tên mục chứa khoá bí mật của các lịch, dùng làm tên plugin khi cất.
pub const CALENDARS: &str = "calendar";
/// Tên chủ trong Credential Manager cho mật khẩu ứng dụng của các hòm thư.
pub const MAIL: &str = "mail";

impl App {
    /// Cụm này đang nằm bên nào của pill.
    pub fn side_of(&self, id: &str) -> Option<Side> {
        let c = &self.config.bar;
        if c.left.iter().any(|x| x == id) {
            return Some(Side::Left);
        }
        c.right.iter().any(|x| x == id).then_some(Side::Right)
    }

    pub fn bar_style(&self, gap: bool) -> u8 {
        let saved = if gap { self.config.bar.gap } else { self.config.bar.shadow };
        self.settings.as_ref().and_then(|s| s.bar_style).filter(|v| v.0 == gap)
            .map_or(saved, |v| v.1).min(if gap { 24 } else { 100 })
    }

    pub fn bar_size(&self, height: bool) -> u8 {
        let bar = &self.config.bar;
        let saved = if height { bar.height } else { bar.icon_size };
        self.settings.as_ref().and_then(|s| s.bar_size)
            .filter(|&(h, _)| h == height).map_or(saved, |(_, v)| v)
    }

    pub fn bar_height(&self) -> f32 {
        f32::from(self.bar_size(true)) - if self.config.pill.shape == crate::config::Shape::Notch { 2. } else { 0. }
    }

    pub fn bar_icon(&self) -> f32 {
        f32::from(self.bar_size(false)).min(self.bar_height() - 6.)
    }

    pub(crate) fn settings_do(&mut self, mon: MonitorId, what: Do, fx: &mut Vec<Effect>) {
        if matches!(what, Do::Open(_) | Do::Close | Do::Jump { .. } | Do::Find(_))
            && let Some(s) = &mut self.settings {
            s.reset=None;
            s.cancel_mail(fx);
            s.mail = mail::Wizard::default();
        }
        match what {
            Do::Open(tab) => {
                // Bấm sang trang khác ngay trong cửa sổ thì nó đang ở trước rồi.
                self.settings_up = self.settings.is_none() || self.open.is_some();
                self.set_open(None, fx);
                let old = self.settings.take();
                let hello = old.as_ref().is_some_and(|s| s.hello);
                let turn = old.as_ref().map_or(0, |s| s.turn.wrapping_add(1));
                self.settings = Some(Settings {
                    monitor: old.as_ref().map_or(mon, |s| s.monitor),
                    back: old.as_ref().is_some_and(|s| tab < s.tab),
                    page_undo: old.filter(|s| s.tab == tab).and_then(|s| s.page_undo),
                    tab,
                    hello,
                    turn,
                    ..Settings::default()
                });
                if tab == Tab::Sort {
                    self.sort.sync_rule_ids();
                    if self.sort.entries.is_empty() && !self.sort.busy {
                        self.sort_scan(fx);
                    }
                    self.sort_count(fx);
                }
            }
            Do::Close => self.settings = None,
            Do::Group(g) => {
                if let Some(s) = &mut self.settings {
                    s.group = g;
                }
            }
            Do::Plugin(id) => {
                // Mở từ kho tiện ích hay từ menu trên thanh thì phải sang trang Plugin trước.
                if id.is_some() && (self.open.is_some() || self.settings.as_ref().is_none_or(|s| s.tab != Tab::Plugins)) {
                    self.settings_do(mon, Do::Open(Tab::Plugins), fx);
                }
                if let Some(s) = &mut self.settings {
                    s.back = id.is_none();
                    s.plugin = id;
                    s.plugin_form = PluginForm::default();
                    s.text.clear();
                    s.key_watch = None;
                    s.key_offer = None;
                    s.show_key = false;
                    s.editing = None;
                }
            }
            Do::Put(section, key, value) => {
                // Cập nhật trực tiếp cấu hình màu/giao diện để người dùng và test thấy ngay không chờ đĩa.
                if section == "color"
                    && key == "accent"
                    && let Value::Text(ref t) = value
                {
                    self.config.color.accent = t.clone();
                    self.tint();
                } else if section == "appearance" {
                    match (key.as_str(), &value) {
                        ("background_top", Value::Text(t)) => {
                            self.config.appearance.background_top = t.clone();
                            self.tint();
                        }
                        ("background_bottom", Value::Text(t)) => {
                            self.config.appearance.background_bottom = t.clone();
                            self.tint();
                        }
                        ("glass", Value::Bool(b)) => {
                            self.config.appearance.glass = *b;
                            self.config.appearance.material =
                                if *b { Material::FrostedGlass } else { Material::Wallpaper };
                            self.tint();
                        }
                        _ => {}
                    }
                }
                put(fx, &section, &key, value);
            }
            Do::Remove(section, key, item) => {
                if section == "start" && key == "search_engines" && crate::config::engine(&item).is_some_and(|e| e.2 == self.config.start.web_search) {
                    put(fx, "start", "web_search", Value::Text(crate::config::ENGINES[0].2.into()));
                }
                let mut list = self.list(&section, &key);
                list.retain(|x| *x != item);
                put(fx, &section, &key, Value::List(list));
            }
            Do::RemoveSite(url) => {
                let left = self.config.sites.server.iter().filter(|s| s.url != url).cloned().collect();
                fx.push(Effect::EditConfig(Edit::Sites(left)));
            }
            Do::RemoveCalendar(name) => {
                let mut list = self.config.calendar.sources.clone();
                list.retain(|x| *x != name);
                fx.push(Effect::Settings(Ask::Secret(CALENDARS.into(), name, String::new())));
                put(fx, "calendar", "sources", Value::List(list));
            }
            Do::Mail(action) => {
                if action == mail::Do::Accounts
                    || (action == mail::Do::Add && (self.open.is_some() || self.settings.as_ref().is_none_or(|s| s.tab != Tab::Clock))) {
                    self.settings_do(mon, Do::Open(Tab::Clock), fx);
                }
                if let Some(s) = &mut self.settings {
                    s.mail_do(&self.config.mail, action, fx);
                }
            }
            Do::Place(id, side) => {
                if matches!(self.open, Some(Open { place: Place::Menu(Menu::Cluster(_)), .. })) {
                    self.set_open(None, fx);
                }
                let c = &mut self.config.bar;
                c.left.retain(|x| x != id);
                c.right.retain(|x| x != id);
                match side {
                    // Cụm mới nằm ngoài cùng, ngay sau hình nền ở góc: không chen vào chỗ các cụm đang quen mắt.
                    Some(Side::Left) => {
                        let at = usize::from(c.left.first().is_some_and(|x| x == "wallpaper") && id != "wallpaper");
                        c.left.insert(at, id.into());
                    }
                    Some(Side::Right) => c.right.push(id.into()),
                    None => {}
                }
                self.put_bar(fx);
            }
            Do::WallTab(tab) => {
                if let Some(s) = &mut self.settings { s.wall = tab; }
            }
            Do::WallOn(on) => {
                if let Some(s) = &mut self.settings { s.wall_on = on; }
            }
            Do::Wall(action) => {
                let on = self.settings.as_ref().and_then(|s| s.wall_on).filter(|&i| i < self.monitors.len());
                self.wall_do(on, *action, fx);
            }
            Do::Display(i) => {
                if let Some(s) = &mut self.settings { s.display = i; }
            }
            Do::StatusIcon(id) => {
                let bar = &mut self.config.bar;
                if bar.shows(id) {
                    bar.hidden_status.push(id.into());
                } else {
                    bar.hidden_status.retain(|v| v != id);
                }
                put(fx, "bar", "hidden_status", Value::List(bar.hidden_status.clone()));
                if matches!(self.open, Some(Open { place: Place::Menu(Menu::StatusIcon(_)), .. })) {
                    self.set_open(None, fx);
                }
            }
            Do::Part(id, part) => {
                let mut on: Vec<Part> = self.bar_parts(id).into_iter().filter(|p| p.1).map(|p| p.0).collect();
                match on.iter().position(|p| *p == part) {
                    Some(i) => _ = on.remove(i),
                    None => on.push(part),
                }
                if on.is_empty() {
                    return;
                }
                let list: Vec<String> = on.iter().map(|p| p.key().into()).collect();
                match part {
                    Part::Machine(_) => self.config.machine.show = list.clone(),
                    Part::Quota(_) => self.config.quota.show = list.clone(),
                }
                put(fx, id, "show", Value::List(list));
            }
            Do::Sort { id, step, bar } => self.sort_cluster(id, step, bar.then_some(mon), fx),
            Do::Query(text) => {
                if let Some(s) = &mut self.settings {
                    s.query = text;
                }
            }
            Do::Tile(id, on) => self.put_tile(id, on, fx),
            Do::TileSort { id, step } => self.sort_tile(id, step, fx),
            Do::PillPage(page) => self.select_page(page),
            Do::AddPage(lyrics) => self.add_page(lyrics, fx),
            Do::DeletePage(confirm) => self.delete_page(confirm, fx),
            Do::Tiles(id) => {
                if let Some(page) = id.and_then(|id| self.tile_page(id)) {
                    self.select_page(page);
                }
                self.settings_do(mon, Do::Open(Tab::Pill), fx);
                if let Some(s) = &mut self.settings {
                    s.arrange = true;
                    s.picked = id;
                    if let Some(id) = id {
                        let turn = s.pill_reveal.map_or(1, |(_, t)| t.wrapping_add(1));
                        s.pill_reveal = Some((id, turn));
                    }
                }
            }
            Do::Widgets => {
                self.settings_do(mon, Do::Open(Tab::Bar), fx);
                if let Some(s) = &mut self.settings {
                    s.arrange = true;
                }
            }
            Do::Arrange(on) => {
                if let Some(s) = &mut self.settings {
                    s.back = !on && s.arrange;
                    s.arrange = on;
                    s.pill_reveal = None;
                    s.editing = None;
                }
            }
            Do::Pick(id) => {
                if let Some(s) = &mut self.settings {
                    s.picked = id;
                }
            }
            Do::CheckPlugin | Do::UseSession => {
                let use_session = matches!(what, Do::UseSession);
                if self.settings.as_ref().is_some_and(|s| s.plugin.is_some() && s.editing.is_some()) {
                    self.settings_do(mon, Do::Save, fx);
                }
                let Some(s) = &mut self.settings else { return };
                let Some(p) = self.widgets.plugins.iter().find(|p| s.plugin == Some(p.id)) else { return };
                let form = &mut s.plugin_form;
                if form.checking.is_some() {
                    return;
                }
                // Có thể đóng rồi mở lại cùng plugin trước khi đồng hồ cập nhật.
                use std::sync::atomic::{AtomicU64, Ordering};
                static NEXT_CHECK: AtomicU64 = AtomicU64::new(1);
                let turn = NEXT_CHECK.fetch_add(1, Ordering::Relaxed);
                let mut check = PluginCheck { use_session, id: p.id, turn, public: Default::default(), secrets: Default::default() };
                for f in &p.fields {
                    if let Some(v) = form.draft.get(&f.key) && (!use_session || !f.secret) {
                        let to = if f.secret { &mut check.secrets } else { &mut check.public };
                        to.insert(f.key.clone(), v.clone());
                    }
                }
                s.key_offer = None;
                s.key_watch = None;
                form.result = None;
                form.checking = Some(check.turn);
                fx.push(Effect::Settings(Ask::CheckPlugin(Box::new(check))));
            }
            Do::Edit(slot) => {
                if slot.is_some() && self.settings.as_ref().is_some_and(|s| s.plugin.is_some() && s.editing.is_some()) {
                    self.settings_do(mon, Do::Save, fx);
                }
                let text = slot.as_ref().map(|s| self.text_of(s)).unwrap_or_default();
                if slot == Some(Slot::Zone) {
                    use crate::widget::{Ask, time};
                    fx.push(Effect::Widget(Ask::Time(time::Ask::Zones)));
                }
                if let Some(s) = &mut self.settings {
                    let text = match &slot {
                        Some(Slot::Text(section, key)) if section.starts_with("plugin.") => s.plugin_form.draft.get(key).cloned().unwrap_or(text),
                        Some(Slot::Secret(_, key)) => s.plugin_form.draft.get(key).cloned().unwrap_or_default(),
                        _ => text,
                    };
                    s.mail.reveal_list = false;
                    (s.editing, s.text) = (slot, text);
                    s.turn += 1;
                }
            }
            Do::Typing(text) => {
                if let Some(s) = &mut self.settings {
                    s.text = text;
                    s.plugin_form.result = None;
                }
            }
            Do::Save => {
                let text = self.settings.as_ref().map(|s| s.text.clone()).unwrap_or_default();
                self.settings_do(mon, Do::Typed(text), fx);
            }
            Do::Escape => {
                if self.settings.as_ref().is_some_and(|s| s.tab == Tab::Sort) && self.sort.editor.is_some() {
                    self.sort.editor = None;
                    return;
                }
                match &mut self.settings {
                    Some(s) if s.mail.step != mail::Step::List => s.mail_back(&self.config.mail, fx),
                    Some(s) if s.delete_page => s.delete_page = false,
                    Some(s) if s.editing.is_some() => {
                        s.editing = None;
                    }
                    Some(s) if s.material_menu => s.material_menu = false,
                    Some(s) if s.blank_menu.is_some() => s.blank_menu = None,
                    Some(s) if s.catalog_open => {
                        s.catalog_open = false;
                        s.catalog = None;
                        s.catalog_hits.clear();
                        s.catalog_query.clear();
                        s.catalog_scroll = 0;
                        s.back = true;
                    }
                    Some(s) if !s.find.is_empty() => {
                        s.find.clear();
                        s.turn = s.turn.wrapping_add(1);
                    }
                    Some(s) if s.plugin.is_some() => self.settings_do(mon, Do::Plugin(None), fx),
                    Some(s) if !s.query.is_empty() => {
                        s.query.clear();
                        s.turn = s.turn.wrapping_add(1);
                    }
                    Some(s) if s.picked.is_some() => s.picked = None,
                    _ => self.settings = None,
                }
            }
            Do::Minimize => fx.push(Effect::Settings(Ask::Minimize)),
            Do::Typed(text) => {
                let slot = self.settings.as_mut().and_then(|s| s.editing.take());
                if let Some(slot) = slot {
                    self.typed(slot, text.trim(), fx);
                }
            }
            Do::Tool(tool, on) => fx.push(Effect::Hook(tool, on)),
            Do::KeyPage => fx.push(Effect::Settings(Ask::KeyPage)),
            Do::UseKey => fx.push(Effect::Settings(Ask::UseKey)),
            Do::SkipKey => {
                if let Some(s) = &mut self.settings {
                    s.key_offer = None;
                }
            }
            Do::Account(id, action) => {
                if self.settings.as_ref().is_some_and(|s| s.plugin.is_some() && s.editing.is_some()) {
                    self.settings_do(mon, Do::Save, fx);
                }
                if let Some(s) = &mut self.settings {
                    s.plugin_form.result = None;
                    if let Some(p) = self.widgets.plugins.iter().find(|p| p.id == id) {
                        s.plugin_form.draft.retain(|k, _| p.fields.iter().any(|f| &f.key == k && !f.secret));
                    }
                    s.show_key = false;
                    s.key_offer = None;
                    s.key_watch = None;
                    s.editing = None;
                    s.text.clear();
                }
                fx.push(Effect::Settings(Ask::Account(id, action)));
            }
            Do::ToggleKey => {
                if self.settings.as_ref().is_some_and(|s| s.plugin.is_some() && s.editing.is_some()) {
                    self.settings_do(mon, Do::Save, fx);
                }
                if let Some(s) = &mut self.settings {
                    s.show_key = !s.show_key;
                    s.key_offer = None;
                    s.key_watch = None;
                    s.editing = None;
                    s.text.clear();
                }
            }
            Do::PluginFolder => fx.push(Effect::Settings(Ask::Folder)),
            Do::PluginReload => fx.push(Effect::Settings(Ask::Reload)),
            Do::Forget(id, key) => {
                if let Some(s) = &mut self.settings {
                    s.plugin_form.draft.remove(&key);
                    s.plugin_form.result = None;
                }
                fx.push(Effect::Settings(Ask::Secret(id.into(), key, String::new())));
            }
            Do::BarSize(height, size) => {
                if let Some(s) = &mut self.settings {
                    s.bar_size = Some((height, size));
                }
            }
            Do::BarStyle(gap, value) => {
                if let Some(s) = &mut self.settings {
                    s.bar_style = Some((gap, value));
                }
            }
            Do::FinishSize => {
                if let Some((gap, value)) = self.settings.as_mut().and_then(|s| s.bar_style.take()) {
                    put(fx, "bar", if gap { "gap" } else { "shadow" }, Value::Int(value.into()));
                }
                if let Some((height, size)) = self.settings.as_mut().and_then(|s| s.bar_size.take()) {
                    put(fx, "bar", if height { "height" } else { "icon_size" }, Value::Int(size.into()));
                }
            }
            Do::PreviewWheel(steps) => {
                if self.config.bar.wheel && let Some(s) = &mut self.settings {
                    let v = i32::from(s.wheel_preview.unwrap_or(50));
                    s.wheel_preview = Some(v.saturating_add(steps.saturating_mul(2)).clamp(0, 100) as u8);
                }
            }
            Do::PreviewMotion => self.trigger_motion_preview(self.now),
            Do::Find(text) => {
                if let Some(s) = &mut self.settings {
                    s.find = text;
                }
            }
            Do::Jump { tab, row } => {
                if let Some(s) = &mut self.settings {
                    s.back = tab < s.tab;
                    if tab != s.tab {
                        s.page_undo = None;
                    }
                    s.catalog_open = false;
                    s.reset = None;
                    s.tab = tab;
                    s.advanced = true;
                    s.arrange = false;
                    s.pill_reveal = None;
                    s.find.clear();
                    s.plugin = None;
                    s.plugin_form = PluginForm::default();
                    s.text.clear();
                    s.editing = None;
                    s.material_menu = false;
                    s.blank_menu = None;
                    s.highlight = Some(row);
                    s.highlight_until = Some(self.now.saturating_add(1_200));
                    s.turn = s.turn.wrapping_add(1);
                }
            }
            Do::ExportConfig => fx.push(Effect::Settings(Ask::ExportConfig)),
            Do::CopyDiagnostics => {
                if let Some(s) = &mut self.settings && s.tab == Tab::About {
                    s.diagnostics_note = Some(crate::t!("Đang đọc thông tin máy…", "Reading system details…"));
                    fx.push(Effect::Settings(Ask::CopyDiagnostics));
                }
            }
            Do::ResetPage | Do::UndoPage => {
                if let Some(s) = &mut self.settings {
                    if matches!(what, Do::UndoPage) {
                        if let Some(backup) = s.page_undo.take() {
                            fx.push(Effect::EditConfig(Edit::Page(s.tab, backup, true)));
                        }
                    } else if !crate::config::page::changed(s.tab, &self.config).is_empty() {
                        let backup = crate::config::page::PageReset::default();
                        s.page_undo = Some(backup.clone());
                        fx.push(Effect::EditConfig(Edit::Page(s.tab, backup, false)));
                    }
                }
            }
            Do::Advanced => {
                if let Some(s) = &mut self.settings {
                    s.advanced = !s.advanced;
                }
            }
            Do::Reset(choice) => {
                if let Some(s)=&mut self.settings && s.tab==Tab::Privacy {s.reset=choice;}
            }
            Do::ConfirmReset => {
                if let Some(s)=&mut self.settings && s.tab==Tab::Privacy && let Some(keys)=s.reset.take(){
                    fx.push(Effect::Settings(Ask::Reset(keys)));
                }
            }
            Do::ImportConfig => fx.push(Effect::Settings(Ask::ImportConfig)),
            Do::ClearArtworkCache => {
                self.artwork.clear();
                fx.push(Effect::Settings(Ask::ClearArtworkCache));
                self.state.pill.show_said(self.now, crate::t!("Đã xoá bộ nhớ đệm bìa động", "Animated cover cache cleared").into(), FEEDBACK_MS);
            }
            Do::PickTheme(id) => self.pick_theme(id, fx),
            Do::UndoTheme => self.undo_theme(fx),
            Do::ToggleMaterialMenu => {
                if let Some(s) = &mut self.settings {
                    s.material_menu = !s.material_menu;
                    if s.material_menu {
                        s.blank_menu = None;
                    }
                }
            }
            Do::ToggleBlankMenu(middle) => {
                if let Some(s) = &mut self.settings {
                    s.blank_menu = if s.blank_menu == Some(middle) { None } else { Some(middle) };
                    if s.blank_menu.is_some() {
                        s.material_menu = false;
                    }
                }
            }
            Do::SetBlank(middle, action) => {
                if let Some(s) = &mut self.settings {
                    s.blank_menu = None;
                }
                if middle {
                    self.config.bar.middle_click = action;
                    put(fx, "bar", "middle_click", Value::Text(action.key().into()));
                } else {
                    self.config.bar.double_click = action;
                    put(fx, "bar", "double_click", Value::Text(action.key().into()));
                }
            }
            Do::SetMaterial(mat) => {
                if let Some(s) = &mut self.settings {
                    s.material_menu = false;
                }
                let glass_on = matches!(mat, Material::FrostedGlass | Material::LiquidGlass);
                self.config.appearance.material = mat;
                self.config.appearance.glass = glass_on;
                put(fx, "appearance", "material", Value::Text(mat.key().into()));
                put(fx, "appearance", "glass", Value::Bool(glass_on));
                self.tint();
            }
            Do::SetGlass { blur, opacity, tint } => {
                if let Some(v) = blur {
                    let v = v.min(100);
                    self.config.appearance.glass_blur = v;
                    put(fx, "appearance", "glass_blur", Value::Int(i64::from(v)));
                }
                if let Some(v) = opacity {
                    let v = v.min(100);
                    self.config.appearance.glass_tint = v;
                    put(fx, "appearance", "glass_tint", Value::Int(i64::from(v)));
                }
                if let Some(v) = tint {
                    let v = v.min(100);
                    self.config.appearance.glass_saturation = v;
                    put(fx, "appearance", "glass_saturation", Value::Int(i64::from(v)));
                }
                self.tint();
            }
            Do::ResetGlass => {
                let d = GlassTune::default();
                self.config.appearance.glass_blur = d.blur;
                self.config.appearance.glass_tint = d.opacity;
                self.config.appearance.glass_saturation = d.tint;
                put(fx, "appearance", "glass_blur", Value::Int(i64::from(d.blur)));
                put(fx, "appearance", "glass_tint", Value::Int(i64::from(d.opacity)));
                put(fx, "appearance", "glass_saturation", Value::Int(i64::from(d.tint)));
                self.tint();
            }
            Do::SetCorners(c) => {
                self.config.appearance.corners = c;
                put(fx, "appearance", "corners", Value::Text(c.key().into()));
                self.tint();
            }
            Do::SetThinBorder(on) => {
                self.config.appearance.thin_border = on;
                put(fx, "appearance", "thin_border", Value::Bool(on));
                self.tint();
            }
            Do::PickThemeColor(slot) => fx.push(Effect::Settings(Ask::PickColor(slot))),
            Do::ApplyPickedColor(slot, color) => {
                let Some(color) = color else { return };
                let hex = look::hex_string(color);
                match slot {
                    ThemeColorSlot::Accent => {
                        self.config.color.accent = hex.clone();
                        put(fx, "color", "accent", Value::Text(hex));
                    }
                    ThemeColorSlot::Top => {
                        self.config.appearance.background_top = hex.clone();
                        put(fx, "appearance", "background_top", Value::Text(hex));
                    }
                    ThemeColorSlot::Deep => {
                        self.config.appearance.background_bottom = hex.clone();
                        put(fx, "appearance", "background_bottom", Value::Text(hex));
                    }
                }
                self.tint();
            }
            Do::ResetThemeColors => {
                self.config.appearance.background_top.clear();
                self.config.appearance.background_bottom.clear();
                put(fx, "appearance", "background_top", Value::Text(String::new()));
                put(fx, "appearance", "background_bottom", Value::Text(String::new()));
                self.tint();
            }
            Do::CatalogOpen(open) => {
                if let Some(s) = &mut self.settings {
                    s.back = !open && s.catalog_open;
                    s.catalog_open = open;
                    s.material_menu = false;
                    s.catalog_scroll = 0;
                    if open {
                        let list = look::load_catalog();
                        s.catalog_hits = (0..list.len()).collect();
                        s.catalog = Some(list);
                        s.catalog_query.clear();
                        s.turn = s.turn.wrapping_add(1);
                    } else {
                        // Đóng kho là thả Vec để trả RAM ngay.
                        s.catalog = None;
                        s.catalog_hits.clear();
                        s.catalog_query.clear();
                    }
                }
            }
            Do::CatalogQuery(q) => {
                if let Some(s) = &mut self.settings {
                    s.catalog_query = q;
                    s.catalog_scroll = 0;
                    if let Some(list) = &s.catalog {
                        s.catalog_hits = list
                            .iter()
                            .enumerate()
                            .filter(|(_, e)| look::matches_catalog(e, &s.catalog_query))
                            .map(|(i, _)| i)
                            .collect();
                    }
                }
            }
            Do::CatalogScroll(delta) => {
                if let Some(s) = &mut self.settings {
                    let rows = s.catalog_hits.len().div_ceil(3);
                    let max_top = rows.saturating_sub(4);
                    let next = (s.catalog_scroll as isize - delta as isize).clamp(0, max_top as isize) as usize;
                    s.catalog_scroll = next;
                }
            }
            Do::CatalogScrollTo(row) => {
                if let Some(s) = &mut self.settings {
                    let rows = s.catalog_hits.len().div_ceil(3);
                    let max_top = rows.saturating_sub(4);
                    s.catalog_scroll = row.min(max_top);
                }
            }
            Do::DuplicateTheme(id) => {
                if let Some(orig) = self.custom_themes.iter().find(|t| t.id == id).cloned() {
                    let name = crate::tf!("{} (bản sao)", "{} (copy)", orig.name);
                    let new_id = look::unique_custom_id(&name, &self.custom_themes);
                    self.custom_themes.push(CustomTheme { id: new_id, name, ..orig });
                    fx.push(Effect::Settings(Ask::SaveThemes(look::format_custom_themes(&self.custom_themes))));
                }
            }
            Do::DeleteTheme(id) => {
                let confirmed = self
                    .settings
                    .as_ref()
                    .and_then(|s| s.delete_theme_confirm.as_ref())
                    .is_some_and(|(cur, until)| cur == &id && self.now < *until);
                if !confirmed {
                    if let Some(s) = &mut self.settings {
                        s.delete_theme_confirm = Some((id, self.now.saturating_add(THEME_DELETE_MS)));
                    }
                    return;
                }
                if let Some(s) = &mut self.settings {
                    s.delete_theme_confirm = None;
                }
                let before = self.custom_themes.len();
                self.custom_themes.retain(|t| t.id != id);
                if self.custom_themes.len() != before {
                    if self.config.appearance.theme == format!("{CUSTOM_PREFIX}{id}") {
                        self.config.appearance.theme = WALLPAPER_ID.into();
                        put(fx, "appearance", "theme", Value::Text(WALLPAPER_ID.into()));
                        self.tint();
                    }
                    fx.push(Effect::Settings(Ask::SaveThemes(look::format_custom_themes(&self.custom_themes))));
                }
            }
            Do::CopyThemeCode => {
                let code = look::encode_share(&self.look().to_share());
                fx.push(Effect::Copy(code.clone()));
                if let Some(s) = &mut self.settings {
                    s.share_note = Some((crate::tf!("Đã chép mã: {code}", "Copied code: {code}"), false));
                }
            }
            Do::PasteThemeCode => fx.push(Effect::Settings(Ask::PasteThemeCode)),
            Do::ApplyShareCode(raw) => match look::decode_share(&raw) {
                Ok(sh) => {
                    self.snapshot_theme_undo();
                    let g = &mut self.config.appearance;
                    g.theme = WALLPAPER_ID.into();
                    g.background_top = sh.top.map(look::hex_string).unwrap_or_default();
                    g.background_bottom = sh.deep.map(look::hex_string).unwrap_or_default();
                    g.material = sh.material;
                    g.glass = matches!(sh.material, Material::FrostedGlass | Material::LiquidGlass);
                    g.corners = sh.corners;
                    g.thin_border = sh.thin_border;
                    g.glass_blur = sh.glass.blur;
                    g.glass_tint = sh.glass.opacity;
                    g.glass_saturation = sh.glass.tint;
                    self.config.color.accent = sh.accent.map(look::hex_string).unwrap_or_default();
                    self.flush_theme_config(fx);
                    self.tint();
                    if let Some(s) = &mut self.settings {
                        s.share_note = Some((crate::t!("Đã áp dụng chủ đề từ mã chia sẻ.", "Shared theme applied").into(), false));
                    }
                }
                Err(reason) => {
                    if let Some(s) = &mut self.settings {
                        s.share_note = Some((reason, true));
                    }
                }
            },
        }
    }

    fn theme_snapshot(&self) -> ThemeSnapshot {
        let g = &self.config.appearance;
        ThemeSnapshot {
            theme: g.theme.clone(),
            material: g.material,
            glass: g.glass,
            background_top: g.background_top.clone(),
            background_bottom: g.background_bottom.clone(),
            corners: g.corners,
            thin_border: g.thin_border,
            glass_opacity: g.glass_blur,
            glass_tint: g.glass_tint,
            glass_strength: g.glass_saturation,
            accent: self.config.color.accent.clone(),
        }
    }

    fn snapshot_theme_undo(&mut self) {
        self.theme_undo = Some(ThemeUndo {
            prev: self.theme_snapshot(),
            until: self.now.saturating_add(THEME_UNDO_MS),
        });
    }

    fn flush_theme_config(&self, fx: &mut Vec<Effect>) {
        let g = &self.config.appearance;
        put(fx, "appearance", "theme", Value::Text(g.theme.clone()));
        put(fx, "appearance", "material", Value::Text(g.material.key().into()));
        put(fx, "appearance", "glass", Value::Bool(g.glass));
        put(fx, "appearance", "background_top", Value::Text(g.background_top.clone()));
        put(fx, "appearance", "background_bottom", Value::Text(g.background_bottom.clone()));
        put(fx, "appearance", "corners", Value::Text(g.corners.key().into()));
        put(fx, "appearance", "thin_border", Value::Bool(g.thin_border));
        put(fx, "appearance", "glass_blur", Value::Int(i64::from(g.glass_blur)));
        put(fx, "appearance", "glass_tint", Value::Int(i64::from(g.glass_tint)));
        put(fx, "appearance", "glass_saturation", Value::Int(i64::from(g.glass_saturation)));
        put(fx, "color", "accent", Value::Text(self.config.color.accent.clone()));
    }

    fn pick_theme(&mut self, id: String, fx: &mut Vec<Effect>) {
        let valid = id == WALLPAPER_ID
            || look::preset(&id).is_some()
            || id.strip_prefix(CATALOG_PREFIX).and_then(look::find_catalog).is_some()
            || id
                .strip_prefix(CUSTOM_PREFIX)
                .is_some_and(|rest| self.custom_themes.iter().any(|c| c.id == rest));
        if !valid {
            return;
        }
        self.snapshot_theme_undo();
        if let Some(rest) = id.strip_prefix(CUSTOM_PREFIX)
            && let Some(c) = self.custom_themes.iter().find(|t| t.id == rest).cloned()
        {
            self.config.appearance.corners = c.corners;
            self.config.appearance.thin_border = c.thin_border;
            put(fx, "appearance", "corners", Value::Text(c.corners.key().into()));
            put(fx, "appearance", "thin_border", Value::Bool(c.thin_border));
        }
        self.config.appearance.theme = id.clone();
        self.config.appearance.background_top.clear();
        self.config.appearance.background_bottom.clear();
        put(fx, "appearance", "theme", Value::Text(id));
        put(fx, "appearance", "background_top", Value::Text(String::new()));
        put(fx, "appearance", "background_bottom", Value::Text(String::new()));
        self.tint();
    }

    fn undo_theme(&mut self, fx: &mut Vec<Effect>) {
        let Some(undo) = self.theme_undo.take() else { return };
        if self.now >= undo.until {
            return;
        }
        let p = undo.prev;
        let g = &mut self.config.appearance;
        g.theme = p.theme;
        g.material = p.material;
        g.glass = p.glass;
        g.background_top = p.background_top;
        g.background_bottom = p.background_bottom;
        g.corners = p.corners;
        g.thin_border = p.thin_border;
        g.glass_blur = p.glass_opacity;
        g.glass_tint = p.glass_tint;
        g.glass_saturation = p.glass_strength;
        self.config.color.accent = p.accent;
        self.flush_theme_config(fx);
        self.tint();
    }

    pub(crate) fn trigger_motion_preview(&mut self, now: Ms) {
        if let Some(s) = &mut self.settings
            && s.tab == Tab::Look
        {
            let hold = (360.0 * self.config.appearance.motion_speed.factor()).round() as u64;
            s.motion_pulse_until = Some(now.saturating_add(hold));
        }
    }

    /// Chữ đang có của một ô. Khoá bí mật không bao giờ được đọc lại để hiện.
    fn text_of(&self, slot: &Slot) -> String {
        match slot {
            Slot::PageName => self.page_name().to_owned(),
            Slot::ThemeSaveName => {
                let n = self.custom_themes.len() + 1;
                crate::tf!("Chủ đề của tôi {n}", "My theme {n}")
            }
            Slot::Engine(index) => index.and_then(|i| self.config.start.search_engines.get(i)).cloned().unwrap_or_default(),
            Slot::ThemeRename(id) => self
                .custom_themes
                .iter()
                .find(|t| &t.id == id)
                .map(|t| t.name.clone())
                .unwrap_or_default(),
            Slot::ThemePasteCode => String::new(),
            Slot::Text(section, key) => {
                let c = &self.config;
                match (section.as_str(), key.as_str()) {
                    ("clock", "pattern") => c.clock.pattern.clone(),
                    ("color", "accent") => c.color.accent.clone(),
                    ("appearance", "background_top") => c.appearance.background_top.clone(),
                    ("appearance", "background_bottom") => c.appearance.background_bottom.clone(),
                    ("start", "web_search") => c.start.web_search.clone(),
                    ("terminal", "shortcut") => c.terminal.shortcut.clone(),
                    ("terminal", "font") => c.terminal.font.clone(),
                    ("wallpaper", "folder") => c.wallpaper.folder.clone(),
                    ("chat", "shortcut") => c.chat.shortcut.clone(),
                    ("chat", "model") => c.chat.model.clone(),
                    ("chat", "address") => c.chat.address.clone(),
                    ("screenshot", "shortcut") => c.screenshot.shortcut.clone(),
                    ("screenshot", "folder") => c.screenshot.folder.clone(),
                    ("downloads", "folder") => c.downloads.folder.clone(),
                    _ => {
                        let id = section.strip_prefix("plugin.").unwrap_or_default();
                        let field = |p: &crate::widget::Plugin| {
                            p.fields.iter().find(|f| f.key == *key && !f.secret).map(|f| f.value.clone())
                        };
                        self.widgets.plugins.iter().find(|p| p.id == id).and_then(field).unwrap_or_default()
                    }
                }
            }
            _ => String::new(),
        }
    }

    fn put_bar(&self, fx: &mut Vec<Effect>) {
        let c = &self.config.bar;
        put(fx, "bar", "left", Value::List(c.left.clone()));
        put(fx, "bar", "right", Value::List(c.right.clone()));
    }

    fn sort_cluster(&mut self, carried: u64, step: Sorted, bar: Option<MonitorId>, fx: &mut Vec<Effect>) {
        if step == Sorted::Start {
            let c = &self.config.bar;
            let id = c
                .left
                .iter()
                .chain(&c.right)
                .find(|x| code(x) == carried)
                .map(|x| intern(x))
                .or_else(|| (carried == code(STATUS_ID)).then_some(STATUS_ID));
            let Some(id) = id else { return };
            self.sorting =
                Some(Sorting { id, bar, away: false, before: (c.left.clone(), c.right.clone()) });
            self.dock = None;
            self.set_open(None, fx);
            return;
        }
        let Some(sorting) = &mut self.sorting else { return };
        let (id, c) = (sorting.id, &mut self.config.bar);
        let name = |app: &Self| app.cluster_name(id).to_string();
        match step {
            Sorted::Start | Sorted::Over(_) => {}
            Sorted::Near(slot, after) => {
                if std::mem::take(&mut sorting.away) {
                    self.state.pill.clear_said();
                }
                c.left.retain(|x| x != id);
                c.right.retain(|x| x != id);
                // Thả cụm trạng thái ở góc phải (`RIGHT_END`) thì gỡ khỏi danh sách để về góc phải mặc định.
                if id == STATUS_ID && slot == RIGHT_END {
                    return;
                }
                let at = |list: &[String]| list.iter().position(|x| code(x) == slot).map(|i| i + usize::from(after));
                match (slot, at(&c.left), at(&c.right)) {
                    (LEFT_END, ..) => c.left.push(id.into()),
                    (_, Some(i), _) => c.left.insert(i, id.into()),
                    (_, _, Some(i)) => c.right.insert(i, id.into()),
                    _ => c.right.push(id.into()),
                }
            }
            Sorted::Away => {
                // Cụm trạng thái không kéo ra khỏi thanh được: trả tạm về chỗ cũ để thả ngoài thì về chỗ cũ.
                if id == STATUS_ID {
                    (c.left, c.right) = sorting.before.clone();
                    sorting.away = false;
                    return;
                }
                sorting.away = true;
                c.left.retain(|x| x != id);
                c.right.retain(|x| x != id);
                let hint = crate::tf!("Thả tay để bỏ {}", "Release to remove {}", name(self));
                self.state.pill.show_said(self.now, hint, 10 * FEEDBACK_MS);
            }
            Sorted::Cancel => {
                (c.left, c.right) = std::mem::take(&mut sorting.before);
                self.sorting = None;
                self.state.pill.clear_said();
            }
            Sorted::Drop => {
                let moved = sorting.before != (c.left.clone(), c.right.clone());
                let away = sorting.away;
                self.sorting = None;
                if moved {
                    self.put_bar(fx);
                }
                if away {
                    let said = crate::tf!("Đã bỏ {} khỏi thanh", "Removed {} from the bar", name(self));
                    self.state.pill.show_said(self.now, said, FEEDBACK_MS);
                }
            }
        }
    }

    /// Danh sách đang có của một khoá mà cửa sổ Cài đặt cho thêm bớt từng dòng.
    fn list(&self, section: &str, key: &str) -> Vec<String> {
        let c = &self.config;
        match (section, key) {
            ("pill", "ignored_apps") => c.pill.ignored_apps.clone(),
            ("start", "search_engines") => c.start.search_engines.clone(),
            ("start", "project_folders") => c.start.project_folders.clone(),
            ("cleanup", "ignored") => c.cleanup.ignored.clone(),
            ("ram", "excluded") => c.ram.excluded.clone(),
            ("dev_ports", "extra") => c.dev_ports.extra.clone(),
            ("coding_time", "apps") => c.coding_time.apps.clone(),
            ("news", "sources") => c.news.sources.clone(),
            ("quick_commands", "commands") => c.quick_commands.commands.clone(),
            ("world_clock", "places") => c.world_clock.places.clone(),
            _ => vec![],
        }
    }

    fn typed(&mut self, slot: Slot, text: &str, fx: &mut Vec<Effect>) {
        // "Tên địa chỉ": địa chỉ là từ cuối cùng.
        let pair = || text.rsplit_once(char::is_whitespace).map(|(a, b)| (a.trim().to_string(), b.to_string()));
        match slot {
            Slot::PageName => self.rename_page(text, fx),
            Slot::Text(section, key) if section.starts_with("plugin.") => {
                if let Some(s) = &mut self.settings {
                    s.stage_field(&key, text);
                }
            }
            Slot::Text(section, key) => {
                self.settings_do(0, Do::Put(section, key, Value::Text(text.into())), fx);
            }
            Slot::Append(section, key) => {
                let mut list = self.list(&section, &key);
                if text.is_empty() || list.iter().any(|x| x == text) {
                    return;
                }
                list.push(text.into());
                put(fx, &section, &key, Value::List(list));
            }
            Slot::Engine(index) => {
                use crate::config::{engine, ENGINES};
                let Some((prefix, _, url)) = engine(text) else { return };
                let mut list = self.config.start.search_engines.clone();
                if ENGINES.iter().any(|e| e.0.eq_ignore_ascii_case(prefix))
                    || list.iter().enumerate().any(|(i, line)| Some(i) != index &&
                        engine(line).is_some_and(|e| e.0.eq_ignore_ascii_case(prefix))) { return; }
                if let Some(i) = index {
                    let Some(old) = list.get_mut(i) else { return };
                    if engine(old).is_some_and(|e| e.2 == self.config.start.web_search) {
                        put(fx, "start", "web_search", Value::Text(url.into()));
                    }
                    *old = text.into();
                } else { list.push(text.into()); }
                put(fx, "start", "search_engines", Value::List(list));
            }
            Slot::FocusApp => {}
            Slot::FocusSite => {
                if let Some(site) = crate::focus::domain(text)
                    && !self.saved.focus.as_ref().is_some_and(|f| f.sites.contains(&site))
                {
                    self.on_action(self.now, 0, crate::msg::Action::FocusSite(site), fx);
                }
            }
            Slot::Site => {
                let (name, url) = pair().unwrap_or_else(|| (host(text).to_string(), text.into()));
                if !is_web(&url) || self.config.sites.server.iter().any(|s| s.url == url) {
                    return;
                }
                let mut all = self.config.sites.server.clone();
                all.push(crate::config::SiteConfig { name, url });
                fx.push(Effect::EditConfig(Edit::Sites(all)));
            }
            Slot::Calendar => {
                let mut list = self.config.calendar.sources.clone();
                // Không đặt tên thì tự chọn tên chưa dùng, để không ghi đè lịch đã thêm.
                let free = || {
                    let named = (2..).map(|i| crate::tf!("Lịch {i}", "Calendar {i}"));
                    std::iter::once(crate::t!("Lịch", "Calendar").to_string()).chain(named).find(|n| !list.contains(n)).unwrap_or_default()
                };
                let (name, url) = pair().unwrap_or_else(|| (free(), text.into()));
                let url = url.replacen("webcal://", "https://", 1);
                if !is_web(&url) {
                    return;
                }
                if !list.contains(&name) {
                    list.push(name.clone());
                }
                // Cất địa chỉ trước, để lúc cấu hình mới tới thì đã đọc được.
                fx.push(Effect::Settings(Ask::Secret(CALENDARS.into(), name, url)));
                put(fx, "calendar", "sources", Value::List(list));
            }
            Slot::City => {
                if !text.is_empty() {
                    self.widget_do(
                        self.now,
                        crate::widget::Do::Online(crate::widget::online::Do::CitySearch(text.into())),
                        fx,
                    );
                }
            }
            Slot::Zone => {
                let mut list = self.config.world_clock.places.clone();
                // Không khớp nơi nào thì giữ ô để gõ lại, không thêm một dòng không ra giờ.
                match zones::search(text, &list).first().filter(|_| !text.is_empty()) {
                    Some(city) => {
                        list.push(city.name.into());
                        put(fx, "world_clock", "places", Value::List(list));
                    }
                    None => {
                        if let Some(s) = &mut self.settings {
                            s.editing = Some(Slot::Zone);
                        }
                    }
                }
            }
            Slot::Secret("chat", key) => {
                if let Some(s) = &mut self.settings {
                    s.text.clear();
                }
                if !text.is_empty() {
                    fx.push(Effect::Settings(Ask::Secret("chat".into(), key, text.into())));
                }
            }
            Slot::Secret(id, key) => {
                if let Some(s) = &mut self.settings && s.plugin == Some(id) {
                    if !text.is_empty() {
                        s.stage_field(&key, text);
                    } else {
                        s.plugin_form.draft.remove(&key);
                    }
                }
            }
            Slot::ThemeSaveName => {
                let name = text.trim();
                if name.is_empty() {
                    return;
                }
                let look_now = self.look();
                let id = look::unique_custom_id(name, &self.custom_themes);
                let saved = CustomTheme {
                    id: id.clone(),
                    name: name.into(),
                    top: look_now.top,
                    deep: look_now.deep,
                    accent: look_now.accent_override.or(look_now.accent),
                    corners: look_now.corners,
                    thin_border: look_now.thin_border,
                };
                self.snapshot_theme_undo();
                self.custom_themes.push(saved);
                let full_id = format!("{CUSTOM_PREFIX}{id}");
                self.config.appearance.theme = full_id.clone();
                self.config.appearance.background_top.clear();
                self.config.appearance.background_bottom.clear();
                put(fx, "appearance", "theme", Value::Text(full_id));
                put(fx, "appearance", "background_top", Value::Text(String::new()));
                put(fx, "appearance", "background_bottom", Value::Text(String::new()));
                fx.push(Effect::Settings(Ask::SaveThemes(look::format_custom_themes(&self.custom_themes))));
                self.tint();
            }
            Slot::ThemeRename(id) => {
                let name = text.trim();
                if name.is_empty() {
                    return;
                }
                if let Some(t) = self.custom_themes.iter_mut().find(|t| t.id == id) {
                    t.name = name.into();
                    fx.push(Effect::Settings(Ask::SaveThemes(look::format_custom_themes(&self.custom_themes))));
                }
            }
            Slot::ThemePasteCode => {
                self.settings_do(0, Do::ApplyShareCode(text.into()), fx);
            }
        }
    }

    /// Tên để hiện của một cụm, có sẵn hay của plugin.
    pub fn cluster_name<'a>(&'a self, id: &'a str) -> &'a str {
        if id == STATUS_ID {
            return crate::t!("Trạng thái", "Status");
        }
        let plugin = || self.widgets.plugins.iter().find(|p| p.id == id).map(|p| p.name.as_str());
        find_tile(id).map(|i| i.name).or_else(plugin).unwrap_or(id)
    }

    /// Các phần chọn được của cụm `id`, và phần nào đang hiện trên thanh. Luôn có ít nhất một phần hiện.
    pub fn bar_parts(&self, id: &str) -> Vec<(Part, bool)> {
        use crate::data::QuotaState;
        use crate::msg::Tab;
        let (all, chosen, usual): (Vec<Part>, &[String], usize) = match id {
            "machine" => {
                let gpu = self.sample.gpu.is_some();
                let all = [Tab::Cpu, Tab::Gpu, Tab::Ram].into_iter().filter(|t| *t != Tab::Gpu || gpu);
                (all.map(Part::Machine).collect(), &self.config.machine.show, 1)
            }
            "quota" => {
                let ready = self.quotas.iter().filter(|q| q.state != QuotaState::NotSignedIn && !q.windows.is_empty());
                (ready.map(|q| Part::Quota(q.tool)).collect(), &self.config.quota.show, 2)
            }
            _ => return vec![],
        };
        let on = |p: &Part| chosen.iter().any(|k| k == p.key());
        let any = all.iter().any(on);
        all.iter().enumerate().map(|(i, p)| (*p, if any { on(p) } else { i < usual })).collect()
    }

    /// Mọi cụm trên thanh theo thứ tự đang hiện.
    pub fn bar_order(&self) -> (Vec<WidgetId>, Vec<WidgetId>) {
        let ids = |v: &[String]| v.iter().map(|x| intern(x)).collect();
        (ids(&self.config.bar.left), ids(&self.config.bar.right))
    }
}

/// Tiện ích khớp với chữ đang tìm: theo tên trước, rồi theo lời giới thiệu và nhóm.
pub fn search(query: &str) -> Vec<&'static Info> {
    let mut hits: Vec<(f32, &Info)> = widget::ALL
        .iter()
        .enumerate()
        .filter_map(|(index, i)| {
            let score = |item: &Info, english| {
                fits(query, item.name, &format!("{} {}", item.about, item.group.localized(english)))
            };
            let vi = score(&widget::ALL.vi[index], false);
            let en = score(&widget::ALL.en[index], true);
            let translated = (crate::lang::active() > 1)
                .then(|| fits(query, i.name, &format!("{} {}", i.about, i.group.name()))).flatten();
            Some((vi.into_iter().chain(en).chain(translated).max_by(f32::total_cmp)?, i))
        })
        .collect();
    hits.sort_by(|a, b| b.0.total_cmp(&a.0));
    hits.into_iter().map(|h| h.1).collect()
}

/// Một món tên `name` có lời giới thiệu `about` khớp tới đâu với chữ đang tìm.
pub fn fits(query: &str, name: &str, about: &str) -> Option<f32> {
    use crate::search::{bare, matches, ways};
    let (name, about) = (bare(name), bare(about));
    let best = ways(query.trim()).iter().map(|q| matches(&name, &about, q)).fold(0.0, f32::max);
    (best > 0.0).then_some(best)
}

fn put(fx: &mut Vec<Effect>, section: &str, key: &str, value: Value) {
    fx.push(Effect::EditConfig(Edit::Put(section.into(), key.into(), value)));
}

fn is_web(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

fn host(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |x| x.1);
    rest.split(['/', '?', ':']).next().unwrap_or(rest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::data::Saved;
    use crate::msg::{Action, Msg};

    fn run(app: &mut App, what: Do) -> Vec<Effect> {
        app.on(app.now + 1, Msg::Do(0, Action::Settings(what))).into_iter().filter(|e| !matches!(e, Effect::Wake(_) | Effect::Widgets(..))).collect()
    }

    fn app() -> App {
        let mut config = Config::default();
        config.bar.left = ["wallpaper", "project", "machine", "quota"].map(String::from).into();
        config.bar.right = ["apps", "github"].map(String::from).into();
        App::new(config, Saved::default())
    }

    #[test]
    fn reset_requires_separate_confirmation(){
        let mut a=app();
        run(&mut a,Do::Open(Tab::Privacy));
        assert!(run(&mut a,Do::ConfirmReset).is_empty());
        for keys in [false,true]{
            run(&mut a,Do::Reset(Some(keys)));
            assert_eq!(run(&mut a,Do::ConfirmReset),[Effect::Settings(Ask::Reset(keys))]);
            assert!(run(&mut a,Do::ConfirmReset).is_empty());
        }
    }

    #[test]
    fn plugin_debug_does_not_print_draft_or_submitted_keys() {
        let mut form = PluginForm::default();
        form.draft.insert("key".into(), "fake-sensitive".into());
        let check = PluginCheck {
            use_session: false,
            id: "demo",
            turn: 1,
            public: Default::default(),
            secrets: form.draft.clone(),
        };
        assert!(!format!("{form:?}").contains("fake-sensitive"));
        assert!(!format!("{:?}", Ask::CheckPlugin(Box::new(check))).contains("fake-sensitive"));
    }

    #[test]
    fn chat_key_is_saved_separately_from_plugin_drafts() {
        let mut app = app();
        let url = "https://example.org/chat".to_owned();
        run(&mut app, Do::Open(Tab::Ai));
        run(&mut app, Do::Edit(Some(Slot::Secret("chat", url.clone()))));
        run(&mut app, Do::Typing("fake".into()));
        let fx = run(&mut app, Do::Save);
        assert!(fx.contains(&Effect::Settings(Ask::Secret("chat".into(), url, "fake".into()))));
        assert!(app.settings.unwrap().plugin_form.draft.is_empty());
    }

    #[test]
    fn clipboard_keys_need_an_explicit_prefix() {
        assert!(key_matches("lin_api_…", "lin_api_0123456789abcdef"));
        assert!(key_matches("sk-…", "sk-abcdefghijklmno"));
        assert!(!key_matches("…", "sk-abcdefghijklmno"));
        assert!(!key_matches("sk-…", "sk-short"));
        assert!(!key_matches("sk-…", "sk-abcd efghijklmnop"));
        assert!(!key_matches("sk-…", "lin_api_0123456789abcdef"));
    }

    #[test]
    fn a_new_widget_goes_to_the_outer_end_and_comes_off_again() {
        let mut app = app();
        run(&mut app, Do::Place(intern("weather"), Some(Side::Left)));
        assert_eq!(app.config.bar.left, ["wallpaper", "weather", "project", "machine", "quota"]);
        run(&mut app, Do::Place(intern("weather"), Some(Side::Right)));
        assert_eq!(app.config.bar.left, ["wallpaper", "project", "machine", "quota"]);
        assert_eq!(app.config.bar.right, ["apps", "github", "weather"]);
        let fx = run(&mut app, Do::Place(intern("weather"), None));
        assert_eq!(app.side_of("weather"), None);
        assert_eq!(fx.len(), 2, "ghi cả hai bên");
    }

    #[test]
    fn dragging_reorders_live_and_saves_only_on_drop() {
        let mut app = app();
        let step = |app: &mut App, id: &str, step| run(app, Do::Sort { id: code(id), step, bar: true });
        let (left, right) = (app.config.bar.left.clone(), app.config.bar.right.clone());

        step(&mut app, "github", Sorted::Start);
        assert_eq!(step(&mut app, "github", Sorted::Near(code("machine"), false)), [], "chưa thả thì chưa ghi file");
        assert_eq!(app.config.bar.left, ["wallpaper", "project", "github", "machine", "quota"]);
        step(&mut app, "github", Sorted::Near(code("machine"), true));
        assert_eq!(app.config.bar.left, ["wallpaper", "project", "machine", "github", "quota"]);
        assert_eq!(app.config.bar.right, ["apps"]);
        // Esc trả về đúng như cũ, không ghi gì.
        assert_eq!(step(&mut app, "github", Sorted::Cancel), []);
        assert_eq!((&app.config.bar.left, &app.config.bar.right), (&left, &right));
        assert_eq!(app.sorting, None);

        // Kéo qua bên kia, tới mốc cuối mỗi bên.
        step(&mut app, "project", Sorted::Start);
        step(&mut app, "project", Sorted::Near(RIGHT_END, false));
        assert_eq!(app.config.bar.right, ["apps", "github", "project"]);
        step(&mut app, "project", Sorted::Near(LEFT_END, true));
        assert_eq!(app.config.bar.left, ["wallpaper", "machine", "quota", "project"]);
        assert_eq!(step(&mut app, "project", Sorted::Drop).len(), 2, "ghi cả hai bên");

        // Nhấc lên rồi đặt lại chỗ cũ thì không ghi, mã lạ thì bỏ qua.
        step(&mut app, "project", Sorted::Start);
        assert_eq!(step(&mut app, "project", Sorted::Drop), []);
        step(&mut app, "missing", Sorted::Start);
        assert_eq!(app.sorting, None);
    }

    #[test]
    fn dragging_a_cluster_off_the_bar_removes_it() {
        let mut app = app();
        let step = |app: &mut App, step| run(app, Do::Sort { id: code("github"), step, bar: true });
        step(&mut app, Sorted::Start);
        step(&mut app, Sorted::Away);
        assert!(app.sorting.as_ref().unwrap().away);
        assert_eq!(app.pill, crate::app::Pill::Said("Thả tay để bỏ GitHub".into()));
        // Đưa về lại thì vẫn còn.
        step(&mut app, Sorted::Near(code("apps"), true));
        assert_eq!(app.config.bar.right, ["apps", "github"]);
        step(&mut app, Sorted::Away);
        assert_eq!(step(&mut app, Sorted::Drop).len(), 2);
        assert_eq!(app.side_of("github"), None);
        assert_eq!(app.pill, crate::app::Pill::Said("Đã bỏ GitHub khỏi thanh".into()));
    }

    #[test]
    fn parts_of_a_cluster_are_chosen_one_by_one_and_never_all_hidden() {
        use crate::msg::Tab as Card;
        let mut app = app();
        let (cpu, gpu, ram) = (Part::Machine(Card::Cpu), Part::Machine(Card::Gpu), Part::Machine(Card::Ram));
        app.sample.gpu = Some(5);
        assert_eq!(app.bar_parts("machine"), [(cpu, true), (gpu, false), (ram, false)]);
        let id = intern("machine");
        let fx = run(&mut app, Do::Part(id, ram));
        let list = |v: &[&str]| Value::List(v.iter().map(|s| s.to_string()).collect());
        assert_eq!(fx, [Effect::EditConfig(Edit::Put("machine".into(), "show".into(), list(&["cpu", "ram"])))]);
        run(&mut app, Do::Part(id, cpu));
        assert_eq!(app.bar_parts("machine"), [(cpu, false), (gpu, false), (ram, true)]);
        assert_eq!(run(&mut app, Do::Part(id, ram)), [], "phần cuối cùng thì giữ lại");

        // Máy không có GPU rời mà cấu hình chỉ chọn GPU: vẫn có gì đó để hiện.
        app.config.machine.show = vec!["gpu".into()];
        app.sample.gpu = None;
        assert_eq!(app.bar_parts("machine"), [(cpu, true), (ram, false)]);
    }

    #[test]
    fn widgets_are_found_by_name_then_by_what_they_do() {
        let ids = |q: &str| search(q).iter().map(|i| i.id).collect::<Vec<_>>();
        assert_eq!(ids("pin")[..2], ["battery", "device_batteries"]);
        assert!(ids("bàn phím").contains(&"device_batteries"));
        assert!(ids("json").contains(&"dev_tools"));
        assert!(ids("qqqq").is_empty());
    }

    #[test]
    fn escape_clears_the_search_before_closing() {
        let mut app = app();
        run(&mut app, Do::Open(Tab::Bar));
        run(&mut app, Do::Query("lịch".into()));
        run(&mut app, Do::Pick(Some(intern("github"))));
        run(&mut app, Do::Escape);
        assert_eq!(app.settings.as_ref().unwrap().query, "");
        run(&mut app, Do::Escape);
        assert_eq!(app.settings.as_ref().unwrap().picked, None);
        run(&mut app, Do::Escape);
        assert!(app.settings.is_none());
    }

    #[test]
    fn opening_about_reads_claude_tokens() {
        let mut app = app();
        let fx = run(&mut app, Do::Open(Tab::About));
        assert!(fx.iter().any(|e| matches!(e, Effect::Look(look) if look.tokens)));
    }

    #[test]
    fn a_calendar_address_is_a_secret_and_never_reaches_the_config() {
        let mut app = app();
        run(&mut app, Do::Open(Tab::Clock));
        run(&mut app, Do::Edit(Some(Slot::Calendar)));
        let fx = run(&mut app, Do::Typed("Lịch riêng webcal://x.example/abc.ics".into()));
        assert_eq!(
            fx,
            [
                Effect::Settings(Ask::Secret("calendar".into(), "Lịch riêng".into(), "https://x.example/abc.ics".into())),
                Effect::EditConfig(Edit::Put("calendar".into(), "sources".into(), Value::List(vec!["Lịch riêng".into()]))),
            ]
        );
        assert_eq!(app.settings.as_ref().unwrap().editing, None);
    }

    #[test]
    fn a_calendar_without_a_name_never_replaces_another() {
        let mut app = app();
        app.config.calendar.sources = vec!["Lịch".into(), "Lịch 2".into()];
        run(&mut app, Do::Open(Tab::Clock));
        run(&mut app, Do::Edit(Some(Slot::Calendar)));
        let fx = run(&mut app, Do::Typed("https://x.example/moi.ics".into()));
        assert_eq!(fx[0], Effect::Settings(Ask::Secret("calendar".into(), "Lịch 3".into(), "https://x.example/moi.ics".into())));
    }

    #[test]
    fn custom_engine_add_edit_and_remove_default() {
        let mut app = app();
        run(&mut app, Do::Open(Tab::Start));
        let original = "vd Ví dụ https://example.org/?q={}";
        let edited = "vd Mới https://example.net/?q={}";
        for (index, line) in [(None, original), (Some(0), edited)] {
            run(&mut app, Do::Edit(Some(Slot::Engine(index))));
            let fx = run(&mut app, Do::Typed(line.into()));
            let Some(Effect::EditConfig(Edit::Put(_, _, Value::List(list)))) = fx.last() else { panic!() };
            assert_eq!(list, &[line]);
            app.config.start.search_engines = list.clone();
            let url = crate::config::engine(line).unwrap().2;
            if index.is_some() {
                assert!(fx.contains(&Effect::EditConfig(Edit::Put("start".into(), "web_search".into(), Value::Text(url.into())))));
            }
            app.config.start.web_search = url.into();
        }
        let fx = run(&mut app, Do::Remove("start".into(), "search_engines".into(), edited.into()));
        assert!(matches!(fx.last(), Some(Effect::EditConfig(Edit::Put(_, _, Value::List(v)))) if v.is_empty()));
        assert_eq!(fx.len(), 2);
    }

    #[test]
    fn typed_rows_are_checked_before_they_are_kept() {
        let mut app = app();
        run(&mut app, Do::Open(Tab::Ai));
        for bad in ["", "api", "ftp://x"] {
            run(&mut app, Do::Edit(Some(Slot::Site)));
            assert!(run(&mut app, Do::Typed(bad.into())).is_empty(), "{bad}");
        }
        run(&mut app, Do::Edit(Some(Slot::Site)));
        let fx = run(&mut app, Do::Typed("https://api.example.com/health".into()));
        let [Effect::EditConfig(Edit::Sites(list))] = fx.as_slice() else { panic!("{fx:?}") };
        assert_eq!((list[0].name.as_str(), list.len()), ("api.example.com", 1));
    }

    #[test]
    fn bar_status_can_hide_every_icon_and_restore_one() {
        let mut app = app();
        for (id, _) in STATUS_ICONS {
            let fx = run(&mut app, Do::StatusIcon(id));
            assert!(!app.config.bar.shows(id));
            assert!(fx.iter().any(|e| matches!(e, Effect::EditConfig(_))));
        }
        assert_eq!(app.config.bar.hidden_status.len(), 8);
        run(&mut app, Do::StatusIcon("time"));
        assert!(app.config.bar.shows("time"));
        assert!(!app.config.bar.shows("date"));
    }

    #[test]
    fn bar_size_commits_only_on_release() {
        let mut app = app();
        let mut fx = vec![];
        app.settings_do(0, Do::Open(Tab::Bar), &mut fx);
        app.settings_do(0, Do::BarSize(true, 50), &mut fx);
        assert_eq!(app.bar_height(), 50.);
        assert_eq!(app.config.bar.height, 34);
        assert!(!fx.iter().any(|f| matches!(f, Effect::EditConfig(_))));
        app.settings_do(0, Do::FinishSize, &mut fx);
        assert!(fx.contains(&Effect::EditConfig(Edit::Put("bar".into(), "height".into(), Value::Int(50)))));
        app.settings_do(0, Do::BarSize(false, 16), &mut fx);
        assert_eq!(app.bar_icon(), 16.);
    }

    #[test]
    fn first_run_mark_lasts_until_the_window_closes() {
        let mut app = app();
        assert!(!Tab::ALL.contains(&Tab::Hello), "--check dùng Tab::ALL nên không mở Tổng quan");
        app.settings = Some(Settings { tab: Tab::Hello, hello: true, ..Settings::default() });

        run(&mut app, Do::Open(Tab::Bar));
        let s = app.settings.as_ref().unwrap();
        assert_eq!(s.tab, Tab::Bar);
        assert!(s.hello && !s.arrange, "trang Thanh mở phần Kiểu dáng trước");

        run(&mut app, Do::Close);
        run(&mut app, Do::Open(Tab::Hello));
        assert!(!app.settings.as_ref().unwrap().hello);

        run(&mut app, Do::Widgets);
        let s = app.settings.as_ref().unwrap();
        assert!(s.tab == Tab::Bar && s.arrange);
    }

    #[test]
    fn world_clock_city_is_picked_from_the_list() {
        let mut app = app();
        app.config.world_clock.places = vec!["Tokyo".into()];
        run(&mut app, Do::Open(Tab::Clock));
        let fx = run(&mut app, Do::Edit(Some(Slot::Zone)));
        assert_eq!(fx, [Effect::Widget(crate::widget::Ask::Time(crate::widget::time::Ask::Zones))]);
        // Gõ tên nước cũng ra, và ghi tên thật của thành phố.
        let fx = run(&mut app, Do::Typed("đức".into()));
        let list = |items: &[&str]| Value::List(items.iter().map(|s| s.to_string()).collect());
        assert_eq!(fx, [Effect::EditConfig(Edit::Put("world_clock".into(), "places".into(), list(&["Tokyo", "Berlin"])))]);
        assert_eq!(app.settings.as_ref().unwrap().editing, None);

        // Gõ thứ không có, hay chưa gõ gì, thì ô vẫn mở và không thêm gì.
        for text in ["qqqq", ""] {
            run(&mut app, Do::Edit(Some(Slot::Zone)));
            assert_eq!(run(&mut app, Do::Typed(text.into())), []);
            assert_eq!(app.settings.as_ref().unwrap().editing, Some(Slot::Zone));
        }
    }

    #[test]
    fn weather_city_slot_searches_city() {
        let mut app = app();
        run(&mut app, Do::Open(Tab::Hello));
        run(&mut app, Do::Edit(Some(Slot::City)));
        let fx = run(&mut app, Do::Typed("Hà Nội".into()));
        assert_eq!(
            fx,
            [Effect::Widget(crate::widget::Ask::Online(crate::widget::online::Ask::SearchCity("Hà Nội".into())))]
        );
    }

    #[test]
    fn mail_preserves_input_and_ignores_cancelled_results() {
        use super::mail::{Do as M, Job, Provider, Step};
        let mut app = app();
        app.config.mail.google_client_id = Some(String::new());
        let mut send = |action| run(&mut app, Do::Mail(action));
        send(M::Add);
        send(M::Choose(Provider::Gmail));
        send(M::Email("an@gmail.com".into()));
        send(M::Password(crate::data::Secret("abcd efgh ijkl mnop".into())));
        let fx = send(M::Submit);
        let [Effect::Settings(Ask::Mail(id, Job::Imap { password, .. }))] = &fx[..] else { panic!() };
        assert_eq!(password.0, "abcdefghijklmnop");
        send(M::Done(*id, Err(mail::Failure::Message("lỗi"))));
        let m = &app.settings.as_ref().unwrap().mail;
        assert_eq!(m.password.0, "abcd efgh ijkl mnop");
        assert_eq!(m.error, Some("lỗi"));
        let fx = run(&mut app, Do::Mail(M::Submit));
        let [Effect::Settings(Ask::Mail(id, _))] = &fx[..] else { panic!() };
        assert!(run(&mut app, Do::Escape).contains(&Effect::Settings(Ask::CancelMail(*id))));
        run(&mut app, Do::Mail(M::Done(*id, Ok(()))));
        assert_eq!(app.settings.as_ref().unwrap().mail.step, Step::Form(Provider::Gmail));
        run(&mut app, Do::Escape);
        assert_eq!(app.settings.as_ref().unwrap().mail.step, Step::Choose);
        run(&mut app, Do::Mail(M::Choose(Provider::Other)));
        run(&mut app, Do::Mail(M::Email("a@example.org".into())));
        run(&mut app, Do::Mail(M::Password(crate::data::Secret("  test  ".into()))));
        let fx = run(&mut app, Do::Mail(M::Submit));
        assert!(matches!(&fx[..], [Effect::Settings(Ask::Mail(_, Job::Imap {password, host: None, ..}))] if password.0 == "  test  "));
    }

    #[test]
    fn changing_motion_in_look_tab_pulses_preview_and_clears_after_deadline() {
        let mut app = app();
        run(&mut app, Do::Open(Tab::Look));
        assert_eq!(app.settings.as_ref().unwrap().motion_pulse_until, None);

        let mut cfg = app.config.clone();
        cfg.appearance.motion = crate::config::MotionFeel::Smooth;
        let fx = app.on(100, Msg::Event(crate::msg::Event::Config(Box::new(cfg))));
        let until = app.settings.as_ref().unwrap().motion_pulse_until.expect("phải kích hoạt ô xem thử");
        assert!(until > 100);
        assert!(fx.iter().any(|e| matches!(e, Effect::Wake(Some(t)) if *t <= until)));

        app.on(until, Msg::Event(crate::msg::Event::Wake));
        assert_eq!(app.settings.as_ref().unwrap().motion_pulse_until, None);

        app.on(until + 50, Msg::Do(0, Action::Settings(Do::PreviewMotion)));
        assert!(app.settings.as_ref().unwrap().motion_pulse_until.is_some());
    }

    #[test]
    fn status_cluster_drags_between_corner_left_right_and_never_leaves_bar() {
        let mut app = app();
        // Đang mở Control Center -> kéo cụm trạng thái phải đóng Control Center trước.
        app.open = Some(Open {
            monitor: 0,
            place: Place::Card(crate::msg::Card::Control(crate::msg::ControlPage::Main)),
            held: true,
        });
        let step = |app: &mut App, step| run(app, Do::Sort { id: code(STATUS_ID), step, bar: true });

        assert_eq!(app.side_of(STATUS_ID), None);
        step(&mut app, Sorted::Start);
        assert!(app.open.is_none(), "kéo cụm trạng thái phải đóng Control Center trước");
        assert_eq!(app.sorting.as_ref().map(|s| s.id), Some(STATUS_ID));

        step(&mut app, Sorted::Near(code("machine"), false));
        assert_eq!(app.side_of(STATUS_ID), Some(Side::Left));
        assert!(app.config.bar.left.contains(&STATUS_ID.to_string()));
        assert_eq!(step(&mut app, Sorted::Drop).len(), 2);

        // Kéo ra khỏi thanh rồi thả -> phải về đúng chỗ cũ, không mất khỏi thanh.
        let before_trai = app.config.bar.left.clone();
        step(&mut app, Sorted::Start);
        step(&mut app, Sorted::Near(code("apps"), true));
        step(&mut app, Sorted::Away);
        assert!(!app.sorting.as_ref().unwrap().away);
        assert!(step(&mut app, Sorted::Drop).is_empty());
        assert_eq!(app.config.bar.left, before_trai);

        // Thả ở góc phải (`RIGHT_END`) -> gỡ khỏi cả hai danh sách để về góc phải mặc định.
        step(&mut app, Sorted::Start);
        step(&mut app, Sorted::Near(RIGHT_END, false));
        assert_eq!(app.side_of(STATUS_ID), None);
        assert_eq!(step(&mut app, Sorted::Drop).len(), 2);
        assert!(!app.config.bar.left.iter().any(|x| x == STATUS_ID));
        assert!(!app.config.bar.right.iter().any(|x| x == STATUS_ID));
    }

    #[test]
    fn reopening_current_page_keeps_undo_until_leaving() {
        let mut app = app();
        run(&mut app, Do::Open(Tab::Music));
        app.config.music.lyrics = !crate::config::Config::default().music.lyrics;
        run(&mut app, Do::ResetPage);
        let backup = app.settings.as_ref().unwrap().page_undo.clone().unwrap();
        run(&mut app, Do::Advanced);
        run(&mut app, Do::Open(Tab::Music));
        assert_eq!(app.settings.as_ref().unwrap().page_undo.as_ref(), Some(&backup));
        run(&mut app, Do::Open(Tab::Bar));
        assert!(app.settings.as_ref().unwrap().page_undo.is_none());
    }

    #[test]
    fn find_jump_highlights_row_and_clears_on_wake_and_escape() {
        let mut app = app();
        run(&mut app, Do::Open(Tab::Bar));
        run(&mut app, Do::Find("kính".into()));
        assert_eq!(app.settings.as_ref().unwrap().find, "kính");

        // Esc lần đầu xoá ô tìm trước khi đóng cửa sổ Cài đặt.
        run(&mut app, Do::Escape);
        assert_eq!(app.settings.as_ref().unwrap().find, "");
        assert!(app.settings.is_some());

        // Bấm kết quả tìm -> nhảy tới đúng trang, xoá chữ tìm, bật sáng một nhịp rồi tự tắt.
        run(&mut app, Do::Find("am luong".into()));
        let fx = app.on(500, Msg::Do(0, Action::Settings(Do::Jump {
            tab: Tab::Start,
            row: "Phím âm lượng hiện trên pill".into(),
        })));
        let s = app.settings.as_ref().unwrap();
        assert_eq!(s.tab, Tab::Start);
        assert_eq!(s.find, "");
        assert_eq!(s.highlight.as_deref(), Some("Phím âm lượng hiện trên pill"));
        let until = s.highlight_until.expect("phải đặt hạn tắt sáng");
        assert!(until > 500);
        assert!(fx.iter().any(|e| matches!(e, Effect::Wake(Some(t)) if *t <= until)));

        app.on(until, Msg::Event(crate::msg::Event::Wake));
        assert_eq!(app.settings.as_ref().unwrap().highlight, None);
        assert_eq!(app.settings.as_ref().unwrap().highlight_until, None);
    }

    #[test]
    fn pill_page_opens_on_style_and_tiles_opens_arrange() {
        let mut app = app();
        run(&mut app, Do::Open(Tab::Pill));
        assert!(!app.settings.as_ref().unwrap().arrange);

        run(&mut app, Do::Arrange(true));
        assert!(app.settings.as_ref().unwrap().arrange);
        assert!(!app.settings.as_ref().unwrap().back);

        run(&mut app, Do::Arrange(false));
        assert!(!app.settings.as_ref().unwrap().arrange);
        assert!(app.settings.as_ref().unwrap().back);

        // Nhảy từ ô tìm tới một dòng của trang Pill -> mở phần "Kiểu dáng" và làm sáng dòng đó.
        run(&mut app, Do::Open(Tab::Bar));
        run(&mut app, Do::Jump { tab: Tab::Pill, row: "Lời bài hát".into() });
        let s = app.settings.as_ref().unwrap();
        assert_eq!(s.tab, Tab::Pill);
        assert!(!s.arrange);
        assert_eq!(s.highlight.as_deref(), Some("Lời bài hát"));

        // Do::Tiles mở "Sắp xếp ô", chọn ô và đánh dấu cuộn tới nó.
        run(&mut app, Do::Tiles(Some("todos")));
        let s = app.settings.as_ref().unwrap();
        assert_eq!(s.tab, Tab::Pill);
        assert!(s.arrange);
        assert_eq!(s.picked, Some("todos"));
        assert_eq!(s.pill_reveal.map(|(id, _)| id), Some("todos"));
    }

    #[test]
    fn theme_pick_undo_custom_crud_catalog_ram_and_share_code() {
        let mut app = app();
        app.themes = vec![
            crate::color::theme(&crate::data::Bitmap { w: 4, h: 4, px: [210, 80, 20, 255].repeat(16) }, None),
            crate::color::theme(&crate::data::Bitmap { w: 4, h: 4, px: [20, 100, 210, 255].repeat(16) }, None),
        ];
        run(&mut app, Do::Open(Tab::Look));

        // 1. Chọn từng bộ có sẵn đều áp ngay cho mọi màn hình, rồi hoàn tác trong 10 giây.
        let orig_t0 = app.themes[0].clone();
        let fx = app.on(1_000, Msg::Do(0, Action::Settings(Do::PickTheme("deep-tide".into()))));
        assert_eq!(app.config.appearance.theme, "deep-tide");
        assert_eq!(app.themes[0].accent, Color::rgb(0x3dd6c6));
        assert!(app.theme_undo.is_some());
        assert!(fx.iter().any(|e| matches!(e, Effect::Wake(Some(t)) if *t <= 11_000)));

        app.on(5_000, Msg::Do(0, Action::Settings(Do::UndoTheme)));
        assert_eq!(app.config.appearance.theme, WALLPAPER_ID);
        assert_eq!(app.themes[0], orig_t0);
        assert!(app.theme_undo.is_none());

        // Quá 10 giây nút hoàn tác tự tắt.
        app.on(10_000, Msg::Do(0, Action::Settings(Do::PickTheme("vampire".into()))));
        app.on(20_000, Msg::Event(crate::msg::Event::Wake));
        assert!(app.theme_undo.is_none());

        // 2. Lưu thành chủ đề riêng, đổi tên, nhân bản, xoá hai lần.
        app.on(21_000, Msg::Do(0, Action::Settings(Do::Edit(Some(Slot::ThemeSaveName)))));
        let fx = app.on(21_100, Msg::Do(0, Action::Settings(Do::Typed("Đêm riêng".into()))));
        assert_eq!(app.custom_themes.len(), 1);
        assert_eq!(app.custom_themes[0].name, "Đêm riêng");
        assert!(fx.iter().any(|e| matches!(e, Effect::Settings(Ask::SaveThemes(_)))));
        let cid = app.custom_themes[0].id.clone();

        app.on(21_200, Msg::Do(0, Action::Settings(Do::Edit(Some(Slot::ThemeRename(cid.clone()))))));
        app.on(21_300, Msg::Do(0, Action::Settings(Do::Typed("Đêm tím".into()))));
        assert_eq!(app.custom_themes[0].name, "Đêm tím");

        app.on(21_400, Msg::Do(0, Action::Settings(Do::DuplicateTheme(cid.clone()))));
        assert_eq!(app.custom_themes.len(), 2);

        // Xoá lần 1 chỉ hiện xác nhận, lần 2 mới xoá thật và trả về Theo hình nền.
        app.on(21_500, Msg::Do(0, Action::Settings(Do::DeleteTheme(cid.clone()))));
        assert_eq!(app.custom_themes.len(), 2);
        app.on(22_000, Msg::Do(0, Action::Settings(Do::DeleteTheme(cid))));
        assert_eq!(app.custom_themes.len(), 1);
        assert_eq!(app.config.appearance.theme, WALLPAPER_ID);

        // 3. Mở Kho chủ đề mới nạp RAM, lọc theo tên/tác giả, đóng kho trả RAM ngay.
        assert!(app.settings.as_ref().unwrap().catalog.is_none());
        app.on(23_000, Msg::Do(0, Action::Settings(Do::CatalogOpen(true))));
        let loaded = app.settings.as_ref().unwrap().catalog.as_ref().unwrap().len();
        assert!(loaded >= 1200 && loaded == look::catalog_count());
        app.on(23_100, Msg::Do(0, Action::Settings(Do::CatalogQuery("Catppuccin".into()))));
        assert!(!app.settings.as_ref().unwrap().catalog_hits.is_empty());
        let first_idx = app.settings.as_ref().unwrap().catalog_hits[0];
        let cat_id = app.settings.as_ref().unwrap().catalog.as_ref().unwrap()[first_idx].id.clone();
        app.on(23_200, Msg::Do(0, Action::Settings(Do::PickTheme(format!("{CATALOG_PREFIX}{cat_id}")))));
        assert_eq!(app.config.appearance.theme, format!("{CATALOG_PREFIX}{cat_id}"));
        app.on(23_300, Msg::Do(0, Action::Settings(Do::CatalogOpen(false))));
        assert!(app.settings.as_ref().unwrap().catalog.is_none());

        // 4. Chia sẻ: chép mã, dán mã sai không đổi gì, dán mã đúng khôi phục đủ.
        app.on(24_000, Msg::Do(0, Action::Settings(Do::SetMaterial(Material::FrostedGlass))));
        app.on(24_100, Msg::Do(0, Action::Settings(Do::SetGlass { blur: Some(75), opacity: Some(55), tint: Some(80) })));
        let fx = app.on(24_200, Msg::Do(0, Action::Settings(Do::CopyThemeCode)));
        let code = fx.iter().find_map(|e| if let Effect::Copy(c) = e { Some(c.clone()) } else { None }).unwrap();
        assert!(code.starts_with(look::SHARE_PREFIX));

        let before = app.config.appearance.clone();
        app.on(24_300, Msg::Do(0, Action::Settings(Do::ApplyShareCode("pilune-9:bad".into()))));
        assert_eq!(app.config.appearance, before);
        assert!(app.settings.as_ref().unwrap().share_note.as_ref().unwrap().1);

        app.on(24_400, Msg::Do(0, Action::Settings(Do::PickTheme("pure_black".into()))));
        app.on(24_500, Msg::Do(0, Action::Settings(Do::ApplyShareCode(code))));
        assert_eq!(app.config.appearance.material, Material::FrostedGlass);
        assert_eq!((app.config.appearance.glass_blur, app.config.appearance.glass_tint, app.config.appearance.glass_saturation), (75, 55, 80));
    }

    #[test]
    fn blank_action_dropdown_toggles_selects_and_escapes() {
        use crate::config::BlankAction;
        let mut app = app();
        app.on(0, Msg::Do(0, Action::Settings(Do::Open(Tab::Look))));
        assert_eq!(app.settings.as_ref().unwrap().blank_menu, None);

        // Mở danh sách bấm đôi, chuyển sang bấm giữa thì tự đóng bấm đôi, Esc thì đóng hẳn.
        app.on(10, Msg::Do(0, Action::Settings(Do::ToggleBlankMenu(false))));
        assert_eq!(app.settings.as_ref().unwrap().blank_menu, Some(false));
        app.on(20, Msg::Do(0, Action::Settings(Do::ToggleBlankMenu(true))));
        assert_eq!(app.settings.as_ref().unwrap().blank_menu, Some(true));
        app.on(30, Msg::Do(0, Action::Settings(Do::Escape)));
        assert_eq!(app.settings.as_ref().unwrap().blank_menu, None);
        assert!(app.settings.is_some());

        // Chọn một việc thì cập nhật ngay cấu hình, ghi file và đóng danh sách.
        app.on(40, Msg::Do(0, Action::Settings(Do::ToggleBlankMenu(false))));
        let fx = app.on(50, Msg::Do(0, Action::Settings(Do::SetBlank(false, BlankAction::Desktop))));
        assert_eq!(app.settings.as_ref().unwrap().blank_menu, None);
        assert_eq!(app.config.bar.double_click, BlankAction::Desktop);
        assert!(fx.contains(&Effect::EditConfig(Edit::Put(
            "bar".into(),
            "double_click".into(),
            Value::Text("desktop".into()),
        ))));
    }
}
