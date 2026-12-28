//! Trạng thái của Pilune và cách nó đổi. Không gọi Windows, không đọc đồng hồ: mọi mốc thời gian được truyền vào.

use std::collections::{HashMap, VecDeque};

use crate::artwork::{self, ArtworkState};
use crate::code;
use crate::coding::Coding;
use crate::settings::Settings;
use crate::widget::Widgets;
use crate::color::{Color, Theme};
use crate::config::{Config, Edit, OpenBy};
use crate::control::Control;
use crate::data::*;
use crate::dock::{self, Dock};
use crate::lyrics::{self, LyricsState};
use crate::msg::{Action, Card, ControlPage, Effect, Event, Hot, Look, Menu, Msg, Page, Place, Set, Sorted, Tab, TrayNav, Why};
use crate::pill::{CODE_MS, DOWNLOAD_BEFORE_MEDIA_MS, ERROR_MS, FEEDBACK_MS, News, PillBox};
pub use crate::pill::CalendarPill;
use crate::start::Start;
use crate::switch::Switch;

/// Số lần đọc giữ lại cho biểu đồ 60 giây.
pub const HISTORY: usize = 30;

const HOVER_OPEN_MS: Ms = 250;
const PEEK_OPEN_MS: Ms = 800;
/// Đợi cửa sổ ngừng di chuyển qua mép, tránh trượt ra vào giữa lúc kéo.
const BAR_SETTLE_MS: Ms = 160;
/// Rời thanh tự ẩn chừng này thì nó trượt đi.
const BAR_HIDE_MS: Ms = 700;
/// Vừa đổi cài đặt của thanh thì cho thấy chừng này.
const BAR_LOOK_MS: Ms = 2_500;

fn copy_failed<T>(label: impl FnOnce(&'static str, &'static str) -> T) -> T {
    label("Chưa chép được, bấm lại", "Copy failed, try again")
}

const HOVER_CLOSE_MS: Ms = 500;
/// Kéo thanh tua thì chờ tay dừng chừng này rồi mới báo app nhạc, để nhạc không giật theo từng điểm ảnh.
const SEEK_DELAY_MS: Ms = 150;
const SEEK_HOLD_MS: Ms = 300;
const IDLE_QUOTA_MS: Ms = 30 * 60 * 1000;
const CLEAN_DONE_MS: Ms = 1_800;
const TRAY_KILL_CONFIRM_MS: Ms = 3_000;
const AUTO_CLEAN_GAP_MS: Ms = 10 * 60 * 1000;
const APP_KILL_CONFIRM_MS: Ms = 3_000;
const APP_MENU_POLL_MS: Ms = 1_000;
const TIMER_OVERDUE_DROP_SECS: Unix = 60;
const AGENT_RECENT_SECS: Unix = 30 * 60;
const AGENT_MAX: usize = 5;

/// Nội dung pill đang hiện. Số ưu tiên theo mục 4.2 của bản thiết kế.
#[derive(Clone, Debug, PartialEq)]
pub enum Pill {
    /// 1. Mã đăng nhập. `app` là app gửi mã.
    Code { app: String, code: String, ends: Ms },
    /// 2. Hết giờ hẹn.
    TimeUp(TimerKind),
    /// 3. Agent chờ duyệt.
    AgentWaiting(Agent),
    /// 4. Agent xong hoặc lỗi.
    AgentDone(Agent),
    /// 5. Tin nhắn, thông báo khác.
    Notice(Notice),
    /// 5. PR của người dùng vừa lỗi CI.
    Ci(Pull),
    /// 5. Server đang theo dõi vừa ngừng trả lời.
    Site(Site),
    /// Phản hồi ngắn 1,3 giây, đè lên mọi thứ khác.
    Volume(Volume),
    Said(String),
    /// 6. Hẹn giờ hoặc phiên tập trung đang chạy.
    Timer(Timer),
    /// 6. Sự kiện lịch sắp bắt đầu trong vòng 30 phút (đứng trước nhạc).
    Calendar(CalendarPill),
    Renewal(u32, i32),
    /// 7. Nhạc đang phát.
    Media(Media),
    /// 8. Thứ, ngày.
    Date,
    /// 5. Tai nghe hoặc loa Bluetooth vừa kết nối (5 giây).
    Headset(Headset),
    /// 5. File vừa tải xong. Bấm để mở thư mục và chọn sẵn file.
    DownloadDone(DownloadDone),
    /// 5. Đã chép ảnh chụp màn hình. Bấm để mở lại phần vẽ từ bản lịch sử.
    Converted(String),
    SnapCopied(String),
    /// Đang tải file từ trình duyệt. Đứng sau tin quan trọng hơn, trước nhạc trong 5 giây đầu rồi nhường nhạc.
    Download(Vec<ActiveDownload>),
    /// Đang kéo file từ Explorer tới pill.
    DropFile,
}

impl Pill {
    /// Tin tức thời (1–5): rê chuột giữ tin đứng yên thay vì mở bảng.
    pub fn is_news(&self) -> bool {
        matches!(
            self,
            Pill::Code { .. }
                | Pill::TimeUp(_)
                | Pill::AgentWaiting(_)
                | Pill::AgentDone(_)
                | Pill::Renewal(..)
                | Pill::Notice(_)
                | Pill::Ci(_)
                | Pill::Site(_)
                | Pill::Headset(_)
                | Pill::DownloadDone(_)
                | Pill::Converted(_)
                | Pill::SnapCopied(_)
        )
    }

    /// Đổi khi pill hiện một thứ khác. Câu hát, giây đang chạy và phần trăm tải là cùng một thứ.
    fn topic(&self) -> u64 {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut h = DefaultHasher::new();
        std::mem::discriminant(self).hash(&mut h);
        match self {
            Pill::Media(m) => (&m.title, &m.artist).hash(&mut h),
            Pill::Calendar(ev) => ev.title.hash(&mut h),
            Pill::Timer(t) => t.ends_at.hash(&mut h),
            _ => {}
        }
        h.finish()
    }
}

/// Nơi đang mở, và mở kiểu gì.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Open {
    pub monitor: MonitorId,
    pub place: Place,
    /// Mở bằng cách bấm nên không tự đóng khi rời chuột.
    pub held: bool,
}

/// Trạng thái chạm mép để trượt thanh ra khi có app toàn màn hình (`[bar] toan_man_hinh = "cham_mep"`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EdgePeek {
    pub shown: bool,
    pub touch_since: Option<Ms>,
    pub leave_since: Option<Ms>,
}

impl EdgePeek {
    pub const SHOW_MS: Ms = 300;
    pub const HIDE_MS: Ms = 500;

    /// Cập nhật theo vị trí con trỏ tại thời điểm `now`. Trả `true` nếu trạng thái `shown` đổi.
    pub fn step(&mut self, now: Ms, at_edge: bool, in_bar: bool) -> bool {
        let was = self.shown;
        if !self.shown {
            self.leave_since = None;
            if at_edge {
                let start = *self.touch_since.get_or_insert(now);
                if now.saturating_sub(start) >= Self::SHOW_MS {
                    self.shown = true;
                    self.touch_since = None;
                }
            } else {
                self.touch_since = None;
            }
        } else {
            self.touch_since = None;
            if in_bar || at_edge {
                self.leave_since = None;
            } else {
                let start = *self.leave_since.get_or_insert(now);
                if now.saturating_sub(start) >= Self::HIDE_MS {
                    self.shown = false;
                    self.leave_since = None;
                }
            }
        }
        self.shown != was
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CleanState {
    #[default]
    Idle,
    Running,
    /// Vừa xong, nút hiện "Đã dọn xong".
    JustDone,
}

/// Icon app đang được kéo đổi chỗ trên thanh.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppSorting {
    pub id: String,
    pub monitor: MonitorId,
    pub away: bool,
    /// Đang giữ chuột ở giữa mục này, chờ đủ 400 ms để bật vòng sáng gộp nhóm.
    pub pending_merge: Option<(String, Ms)>,
    /// Đã giữ đủ 400 ms trên mục này: vẽ vòng sáng, thả tay sẽ gộp thành nhóm.
    pub merge_target: Option<String>,
    before: Vec<String>,
    before_visible: Vec<String>,
}

/// App đang được kéo trong hàng của một nhóm (đổi chỗ hoặc kéo ra khỏi hàng để bỏ khỏi nhóm).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupSorting {
    pub group: usize,
    pub id: String,
    pub monitor: MonitorId,
    pub away: bool,
    before: Vec<String>,
}

/// Một ô trên hàng ứng dụng của thanh: app lẻ hoặc nhóm app.
#[derive(Clone, Debug)]
pub enum BarItem<'a> {
    App(&'a AppEntry),
    Window(&'a AppEntry, &'a AppWindow),
    Group { index: usize, name: &'a str, apps: Vec<&'a AppEntry> },
}

impl<'a> BarItem<'a> {
    pub fn slot_key(&self) -> String {
        match self {
            BarItem::App(a) | BarItem::Window(a, _) => a.id.clone(),
            BarItem::Group { index, .. } => crate::config::group_key(*index),
        }
    }

    pub fn is_pinned(&self, pins: &[String]) -> bool {
        match self {
            BarItem::App(a) | BarItem::Window(a, _) => pins.iter().any(|p| p == &a.id),
            BarItem::Group { .. } => true,
        }
    }

    pub fn running(&self) -> bool {
        match self {
            BarItem::Window(..) => true,
            BarItem::App(a) => !a.windows.is_empty(),
            BarItem::Group { apps, .. } => apps.iter().any(|a| !a.windows.is_empty()),
        }
    }

    pub fn active(&self) -> bool {
        match self {
            BarItem::Window(_, w) => w.active,
            BarItem::App(a) => a.windows.iter().any(|w| w.active),
            BarItem::Group { apps, .. } => apps.iter().any(|a| a.windows.iter().any(|w| w.active)),
        }
    }

    pub fn attention(&self) -> bool {
        match self {
            BarItem::Window(_, w) => w.attention,
            BarItem::App(a) => a.windows.iter().any(|w| w.attention),
            BarItem::Group { apps, .. } => apps.iter().any(|a| a.windows.iter().any(|w| w.attention)),
        }
    }
}

pub struct App {
    pub terminal_shells: Option<Vec<String>>,
    pub terminal_alert: Option<u64>,
    pub now: Ms,
    pub clock: Clock,
    /// `now` lúc nhận `clock`, để tính ra giây hiện tại.
    pub clock_at: Ms,
    pub config: Config,
    pub saved: Saved,
    pub focus: Option<Box<crate::focus::Session>>,
    pub focus_question: Option<Box<(u32, String)>>,
    pub monitors: Vec<MonitorInfo>,
    pub monitor_keys: Vec<String>,
    pub themes: Vec<Theme>,
    /// Chủ đề riêng đọc từ `%APPDATA%\Pilune\themes.toml`.
    pub custom_themes: Vec<crate::look::CustomTheme>,
    /// Nút Hoàn tác chủ đề hiện trong 10 giây sau khi đổi chủ đề.
    pub theme_undo: Option<crate::settings::ThemeUndo>,
    pub fullscreen: Vec<bool>,
    pub reduced_motion: bool,
    /// Đang bật chế độ tiết kiệm pin của Windows.
    pub power_saver: bool,
    /// Thứ đang ngăn Windows hiện kính mờ.
    pub glass_block: Option<crate::data::GlassBlock>,
    pub away: bool,
    /// Không đụng tới chuột và bàn phím quá 2 phút.
    pub idle: bool,
    /// Có thời gian dùng app chưa ghi ra file, xem `App::code_save`.
    pub(crate) unsaved: bool,
    pub autostart: bool,
    pub update: crate::update::Update,
    /// Taskbar của Windows đang hiện. `app` đặt, vì chỉ nơi ẩn taskbar mới biết.
    pub taskbar_shown: bool,
    /// Tên hiển thị của tài khoản Windows, để chào. Rỗng là không biết. `app` đặt một lần lúc khởi động.
    pub name: String,
    /// Thư mục người dùng (`%USERPROFILE%`), để rút gọn thành `~` trong trang Tiến trình.
    pub home_dir: String,

    pub pill: Pill,
    /// Màn hình đang kéo thanh nhạc dọc ra. `None` là nó thu thành vạch.
    pub side_peek: Option<MonitorId>,
    /// Còn agent chờ duyệt: chấm cam ở góc pill.
    pub waiting: bool,
    pub open: Option<Open>,
    /// Lần chuyển trang gần nhất là quay lại (về bảng chính, hoặc về ô bên trái), nên trang mới vào từ bên trái.
    pub back: bool,

    pub dock: Option<Dock>,
    /// App đã ghim đứng trước theo thứ tự trong cấu hình, rồi tới app đang mở.
    pub apps: Vec<AppEntry>,
    pub net: Net,
    pub volume: Volume,
    pub battery: Option<Battery>,
    pub privacy: Privacy,
    pub keyboard: Option<String>,
    pub tray_pinned: Vec<TrayIcon>,
    pub tray_hidden: Vec<TrayIcon>,
    /// Ô đang chọn bằng bàn phím (`Win+B`) trong bảng biểu tượng khay.
    pub tray_picked: Option<usize>,
    /// Icon khay đang nằm dưới chuột, để thẻ khay ghi thông tin của nó.
    pub tray_over: Option<TrayId>,
    /// Biểu tượng khay đang chờ bấm lần hai trong 3 giây để tắt hẳn.
    pub tray_kill_confirm: Option<TrayId>,
    media_apps: Vec<(String, bool)>,
    pub media: Option<Media>,
    pub contexts: Contexts,
    pub trees: Trees,
    /// Đã lọc và xếp theo mục 4.3. `None` là không có nguồn.
    pub agents: Option<Vec<Agent>>,
    pub quotas: Vec<Quota>,
    pub notices: Vec<Notice>,
    pub reply_values: Vec<String>,
    pub sending: Option<u32>,

    pub sample: Sample,
    pub cpu_history: VecDeque<u8>,
    pub gpu_history: VecDeque<u8>,
    pub ram_history: VecDeque<u8>,
    pub detail: Option<Detail>,
    pub procs: crate::procs::ProcsState,
    pub cleaning: CleanState,

    pub chat: crate::ask::Chat,
    pub start: Start,
    /// Đang giữ Alt để chọn cửa sổ.
    pub switch: Option<Switch>,
    pub control: Control,
    pub coding: Coding,
    pub sweep: crate::sweep::State,
    pub sort: crate::sort::State,
    pub widgets: Widgets,
    /// File đang nằm trên Kệ file.
    pub shelf: Vec<ShelfItem>,
    /// Đang kéo file từ bên ngoài qua pill.
    pub shelf_drag: bool,
    /// File đang mở menu chuột phải trên trang Kệ file.
    pub shelf_menu: Option<String>,
    /// Các file đang được trình duyệt tải về.
    pub downloads: Vec<ActiveDownload>,
    /// 20 ảnh chụp màn hình gần nhất (chỉ đọc từ ổ đĩa khi mở thẻ Ảnh chụp).
    pub image: Option<Box<crate::snap::Source>>,
    pub undo_shot: Option<Box<(String,String)>>,
    pub snap_history: Vec<crate::snap::HistoryItem>,
    /// Việc vừa thêm trong lần mở bảng này, để danh sách cuộn tới nó.
    pub new_todo: Option<u32>,
    pub layout: crate::layout::State,
    /// Lời bài hát đang đệm trong RAM.
    pub lyrics: LyricsState,
    /// Trạng thái bìa album động đang đệm trong RAM.
    pub artwork: ArtworkState,
    /// Cửa sổ Cài đặt đang mở.
    pub settings: Option<Settings>,
    /// Cửa sổ Trình quản lý tác vụ đang mở.
    pub taskmgr: Option<crate::taskmgr::TaskMgrState>,
    /// Cụm trên thanh đang được kéo đi.
    pub sorting: Option<crate::settings::Sorting>,
    /// Icon app đang được kéo đổi chỗ trên thanh.
    pub app_sorting: Option<AppSorting>,
    /// App đang được kéo trong hàng của một nhóm.
    pub group_sorting: Option<GroupSorting>,
    /// App đang hiện hình xem trước cửa sổ ngay dưới hàng của nhóm đang bung.
    pub group_preview: Option<String>,
    /// Đang đổi tên nhóm trong menu chuột phải: `(chỉ mục, tên đang gõ, lượt)`.
    pub group_rename: Option<(usize, String, u32)>,
    /// Trang mở thẳng bằng phím tắt (`Win+V`, `Win+N`): Esc đóng luôn thay vì về bảng chính, và bấm vào mục kho tạm thì dán.
    pub direct: Option<Page>,
    /// Trang pill được giữ trong phiên.
    pub pill_page: usize,
    /// Ô của bảng chính đang được kéo đổi chỗ.
    pub tile_sorting: Option<crate::tiles::TileSorting>,
    /// Chuột đang ở trên thanh tua, nên hiện núm kéo.
    pub seek_near: bool,
    /// Pill nằm riêng ở mép kia đang thu vào mép, chỉ còn một vạch nhỏ.
    pub tucked: bool,
    /// Màn hình mà thanh tự ẩn đang hiện, xem [`App::sync_bar`].
    pub bar_up: Option<MonitorId>,
    /// Icon riêng đã nạp theo mã app.
    pub custom_icons: HashMap<String, Pic>,
    /// Các cửa sổ đang treo của app mở menu chuột phải.
    pub menu_hung: Vec<WindowId>,
    /// App đang mở menu không được phép buộc tắt (như `explorer.exe` hoặc nằm trong thư mục Windows).
    pub menu_no_kill: bool,
    /// App vừa bấm "Buộc tắt" lần đầu, đang chờ bấm lần nữa trong 3 giây.
    pub app_kill_confirm: Option<String>,
    /// Vừa có lệnh mở cửa sổ Cài đặt: đưa nó lên trước dù nó đang nằm dưới app khác. `app` xoá khi đã làm.
    pub settings_up: bool,
    /// Đã bật nhận phím trong app quản trị nhưng không mở được trợ thủ.
    pub admin_keys_failed: bool,
    /// Vừa có lệnh mở cửa sổ Trình quản lý tác vụ: đưa lên trước.
    pub taskmgr_up: bool,
    pub(crate) state: State,
}

pub(crate) struct AppCycle {
    app_id: String,
    order: Vec<WindowId>,
    index: usize,
}

struct RecentNotice {
    phone_link: bool,
    title: String,
    body: String,
    at: Unix,
}

const MAX_RECENT_NOTICES: usize = 64;

pub(crate) struct State {
    pub(crate) pill: PillBox,
    last_wake: Option<Ms>,
    has_clock: bool,
    timer_restored: bool,
    has_volume: bool,
    pill_hovered: Option<MonitorId>,
    hover_open: Option<(MonitorId, Ms)>,
    hover_close: Option<Ms>,
    /// Đang kéo thanh tua: lúc này thì gửi chỗ mới cho app nhạc.
    seek_send: Option<Ms>,
    /// Trước lúc này thì số của app nhạc có thể còn là chỗ cũ.
    seek_hold: Ms,
    /// Lúc pill thu vào mép, và thứ nó hiện lần cuối, xem [`App::sync_tuck`].
    tuck_at: Option<Ms>,
    /// Chuột đang ở thanh hoặc mép của nó. Pill có số riêng là `pill_hovered`.
    bar_near: Option<MonitorId>,
    hidden_once: Option<MonitorId>,
    charge_id: u64,
    lowest_battery: u8,
    /// Lúc thanh tự ẩn hiện ra, và lúc nó trượt đi.
    bar_windows: Vec<(MonitorId, bool, Rect)>,
    bar_pending: Vec<(MonitorId, bool, Rect)>,
    bar_settle: Option<Ms>,
    bar_show: Option<Ms>,
    bar_hide: Option<Ms>,
    topic: Option<(u64, bool, crate::config::Shape)>,
    raw_themes: Vec<Theme>,
    front_icons: Vec<Option<Pic>>,
    settled_icons: Vec<Option<Pic>>,
    icon_deadline: Option<Ms>,
    icon_colors: VecDeque<(Pic, Option<Theme>)>,
    raw_apps: Vec<AppEntry>,
    known_apps: HashMap<String, (String, Option<Pic>)>,
    app_cycle: Option<AppCycle>,
    /// Cửa sổ vừa được bấm đưa lên trước (`true`) hay thu nhỏ, và lúc bấm.
    toggled: Option<(WindowId, bool, Ms)>,
    pub(crate) dock: dock::Timers,
    raw_tray: Vec<TrayIcon>,
    tray_kill_until: Option<Ms>,
    seen_agents: bool,
    prev_agents: HashMap<String, AgentState>,
    armed_resets: Vec<(Tool, Unix)>,
    idle_quota_at: Ms,
    clean_done_until: Option<Ms>,
    last_clean_ms: Option<Ms>,
    app_kill_until: Ms,
    app_menu_poll: Option<Ms>,
    recent_notices: Vec<RecentNotice>,
    download_since: Option<Ms>,
}

impl App {
    pub fn new(config: Config, saved: Saved) -> Self {
        let quotas = saved.quotas.clone();
        let timer_restored = saved.timer.is_some();
        let pill = saved.timer.as_ref().map_or(Pill::Date, |t| Pill::Timer(t.clone()));
        let mut app = Self {
            now: 0,
            clock: Clock::default(),
            clock_at: 0,
            config,
            saved,
            focus: None,
            focus_question: None,
            monitors: Vec::new(),
            monitor_keys: Vec::new(),
            side_peek: None,
            themes: Vec::new(),
            custom_themes: Vec::new(),
            theme_undo: None,
            fullscreen: Vec::new(),
            reduced_motion: false,
            power_saver: false,
            glass_block: None,
            away: false,
            idle: false,
            unsaved: false,
            autostart: false,
            update: Default::default(),
            taskbar_shown: false,
            name: String::new(),
            home_dir: String::new(),
            pill,
            waiting: false,
            open: None,
            back: false,
            dock: None,
            apps: Vec::new(),
            net: Net::default(),
            volume: Volume::default(),
            battery: None,
            privacy: Privacy::default(),
            keyboard: None,
            tray_pinned: Vec::new(),
            tray_hidden: Vec::new(),
            tray_picked: None,
            tray_over: None,
            tray_kill_confirm: None,
            media_apps: vec![],
            media: None,
            contexts: Contexts::new(),
            trees: Trees::default(),
            agents: None,
            terminal_shells: None,
            terminal_alert: None,
            quotas,
            notices: Vec::new(),
            reply_values: Vec::new(),
            sending: None,
            sample: Sample::default(),
            cpu_history: VecDeque::with_capacity(HISTORY),
            gpu_history: VecDeque::with_capacity(HISTORY),
            ram_history: VecDeque::with_capacity(HISTORY),
            detail: None,
            procs: crate::procs::ProcsState::default(),
            cleaning: CleanState::Idle,
            chat: Default::default(),
            start: Start::default(),
            switch: None,
            control: Control::default(),
            coding: Coding::default(),
            sweep: Default::default(),
            sort: Default::default(),
            widgets: Widgets::default(),
            shelf: Vec::new(),
            shelf_drag: false,
            shelf_menu: None,
            downloads: Vec::new(),
            image: None,
            undo_shot: None,
            snap_history: Vec::new(),
            new_todo: None,
            layout: Default::default(),
            lyrics: LyricsState::default(),
            artwork: ArtworkState::default(),
            settings: None,
            taskmgr: None,
            sorting: None,
            app_sorting: None,
            group_sorting: None,
            group_preview: None,
            group_rename: None,
            direct: None,
            pill_page: 0,
            tile_sorting: None,
            seek_near: false,
            tucked: false,
            bar_up: None,
            custom_icons: HashMap::new(),
            menu_hung: Vec::new(),
            menu_no_kill: false,
            app_kill_confirm: None,
            settings_up: false,
            admin_keys_failed: false,
            taskmgr_up: false,
            state: State {
                pill: PillBox::default(),
                last_wake: None,
                has_clock: false,
                timer_restored,
                has_volume: false,
                pill_hovered: None,
                hover_open: None,
                hover_close: None,
                seek_send: None,
                seek_hold: 0,
                tuck_at: None,
                bar_near: None,
                hidden_once: None,
                charge_id: 0,
                lowest_battery: 100,
                bar_windows: vec![],
                bar_pending: vec![],
                bar_settle: None,
                bar_show: None,
                bar_hide: None,
                topic: None,
                raw_themes: vec![],
                front_icons: vec![],
                settled_icons: vec![],
                icon_deadline: None,
                icon_colors: Default::default(),
                raw_apps: Vec::new(),
                known_apps: HashMap::new(),
                app_cycle: None,
                toggled: None,
                dock: Default::default(),
                raw_tray: Vec::new(),
                tray_kill_until: None,
                seen_agents: false,
                prev_agents: HashMap::new(),
                armed_resets: Vec::new(),
                idle_quota_at: IDLE_QUOTA_MS,
                clean_done_until: None,
                last_clean_ms: None,
                app_kill_until: 0,
                app_menu_poll: None,
                recent_notices: Vec::new(),
                download_since: None,
            },
        };
        app.config.apps.sanitize_groups();
        app.rebuild_apps();
        app.start_pins();
        app
    }

    /// Giây Unix hiện tại, suy từ lần báo giờ gần nhất.
    pub fn unix(&self) -> Unix {
        self.clock.unix + (self.now.saturating_sub(self.clock_at) / 1000) as Unix
    }

    /// Cửa vào duy nhất để đổi trạng thái. `now` là `GetTickCount64`.
    pub fn on(&mut self, now: Ms, msg: Msg) -> Vec<Effect> {
        self.now = now.max(self.now);
        let now = self.now;
        self.state.pill.set_notice_ms(self.config.pill.notice_ms());
        let mut fx = Vec::new();
        self.code_count(now);
        crate::widget::machine::count(self, now);

        if matches!(msg, Msg::Event(Event::Wake)) {
            // Mốc hẹn trước đã về, platform không còn giữ bộ hẹn cũ.
            self.state.last_wake = None;
        }

        match msg {
            Msg::Event(Event::Wake) => {
                self.advance_timers(now, &mut fx);
            }
            Msg::Event(Event::Clock(c)) => {
                self.on_clock(now, c, &mut fx);
                self.advance_timers(now, &mut fx);
            }
            Msg::Event(Event::Away(true)) => {
                self.away = true;
                self.focus_front(&mut fx);
                self.control.bt.leave(&mut fx);
                self.code_save(&mut fx);
                self.watch_detail(&mut fx);
                self.watch_control(&mut fx);
                self.advance_timers(now, &mut fx);
            }
            Msg::Event(Event::Away(false)) => {
                // Xử lý mọi mốc quá hạn lúc còn vắng mặt trước, tránh hỏi hạn mức hay kêu chuông bù.
                self.advance_timers(now, &mut fx);
                self.away = false;
                self.focus_front(&mut fx);
                self.watch_detail(&mut fx);
                self.watch_control(&mut fx);
                if self.state.idle_quota_at <= now {
                    self.state.idle_quota_at = now.saturating_add(IDLE_QUOTA_MS);
                }
            }
            Msg::Event(Event::Fullscreen(mon, true)) => {
                self.set_fullscreen(mon, true, &mut fx);
                self.dock = None;
                self.dock_forget();
                self.advance_timers(now, &mut fx);
            }
            Msg::Event(Event::Fullscreen(mon, false)) => {
                self.advance_timers(now, &mut fx);
                self.set_fullscreen(mon, false, &mut fx);
                if !self.any_fullscreen() && self.state.idle_quota_at <= now {
                    self.state.idle_quota_at = now.saturating_add(IDLE_QUOTA_MS);
                }
            }
            Msg::Event(Event::Config(cfg)) => {
                if self.config.chat != cfg.chat {
                    self.chat.reset(&mut fx);
                    if !cfg.chat.enabled && matches!(self.open, Some(Open { place: Place::Chat, .. })) {
                        self.set_open(None, &mut fx);
                    }
                }
                self.on_config(now, *cfg);
                self.sync_open_group(&mut fx);
                self.advance_timers(now, &mut fx);
            }
            Msg::Event(Event::Monitors(list)) => {
                self.on_monitors(list, &mut fx);
                self.advance_timers(now, &mut fx);
            }
            Msg::Event(Event::Media(media)) => {
                // Hủy lệnh tua của bài cũ trước khi xét hạn gửi.
                self.on_media(now, media);
                self.advance_timers(now, &mut fx);
            }
            Msg::Event(ev) => {
                self.advance_timers(now, &mut fx);
                self.on_event(now, ev, &mut fx);
            }
            Msg::Do(mon, action) => {
                self.advance_timers(now, &mut fx);
                self.on_action(now, mon, action, &mut fx);
            }
        }

        self.coding_after(now, &mut fx);
        self.watch_trees(&mut fx);
        self.sweep_after(&mut fx);
        self.sort_after();
        self.widgets_after(&mut fx);
        self.sync_artwork(&mut fx);
        self.sync_pill(now);
        self.sync_bar(now);
        self.sync_tuck(now);
        self.sync_lyrics(&mut fx);

        let next = self.next_wake(now);
        if next != self.state.last_wake {
            self.state.last_wake = next;
            fx.push(Effect::Wake(next));
        }

        fx
    }

    pub(crate) fn is_focus(&self) -> bool {
        matches!(self.saved.timer, Some(Timer { kind: TimerKind::Focus, .. }))
    }

    /// Chủ đề và chất liệu nền đã ghép sẵn cho mọi màn hình.
    pub fn look(&self) -> crate::look::Look {
        use crate::look::Material;
        let mut look = crate::look::Look::resolve(&self.config, &self.custom_themes);
        if self.glass_block.is_some() && matches!(look.material, Material::FrostedGlass | Material::LiquidGlass) {
            look.material = Material::Wallpaper;
        }
        look
    }

    pub fn set_glass_block(&mut self, reason: Option<crate::data::GlassBlock>) {
        if self.glass_block != reason {
            self.glass_block = reason;
            self.tint();
        }
    }

    /// Chất liệu nền đã chọn (file cấu hình cũ `kinh = true` đọc thành `KinhMo`).
    pub fn material(&self) -> crate::look::Material {
        let g = &self.config.appearance;
        if g.material == crate::look::Material::Wallpaper && g.glass {
            crate::look::Material::FrostedGlass
        } else {
            g.material
        }
    }

    /// Đang bật kính mờ và môi trường Windows hỗ trợ.
    pub fn glass(&self) -> bool {
        matches!(self.material(), crate::look::Material::FrostedGlass | crate::look::Material::LiquidGlass)
            && self.glass_block.is_none()
    }

    fn any_fullscreen(&self) -> bool {
        self.fullscreen.iter().any(|&f| f)
    }

    /// Mọi màn hình đều có app toàn màn hình, tức là không còn chỗ nào thấy pill.
    fn pill_hidden(&self) -> bool {
        !self.fullscreen.is_empty() && self.fullscreen.iter().all(|&f| f)
    }

    fn panel_open(&self) -> bool {
        matches!(self.open, Some(Open { place: Place::Panel(_), .. }))
    }

    /// Gộp lượt đang tải từ trình duyệt (Việc 5) và tiện ích Tải xuống để dùng chung một pill.
    fn all_active_downloads(&self) -> Vec<ActiveDownload> {
        let mut out = self.downloads.clone();
        out.extend(self.widgets.downloads.active_for_pill());
        out
    }

    fn has_active_downloads(&self) -> bool {
        !self.downloads.is_empty() || self.widgets.downloads.has_active()
    }

    fn sync_pill(&mut self, now: Ms) {
        self.state.pill.tick(now, self.is_focus());
        if self.panel_open() {
            self.state.pill.clear_volume();
        }
        let active_dl = if self.config.pill.download_notices {
            self.all_active_downloads()
        } else {
            Vec::new()
        };
        if active_dl.is_empty() {
            self.state.download_since = None;
        } else if self.state.download_since.is_none() {
            self.state.download_since = Some(now);
        }
        self.pill = if self.shelf_drag {
            Pill::DropFile
        } else {
            let dl = self
                .state
                .download_since
                .filter(|_| !active_dl.is_empty())
                .map(|at| (active_dl.as_slice(), at));
            self.state.pill.resolve(
                now,
                self.saved.timer.as_ref(),
                crate::widget::days::pill_event(self),
                dl,
                self.media.as_ref(),
            )
        };
        if self.shelf_drag || (self.pill.is_news() && !matches!(&self.pill, Pill::Notice(n) if !n.toast.buttons.is_empty())) {
            self.state.hover_open = None;
        }
    }

    /// Thanh tự ẩn hiện ra khi chuột chạm mép hoặc khi có thứ đang mở từ nó, rời đi một lúc thì trượt khỏi màn hình.
    fn sync_bar(&mut self, now: Ms) {
        if self.state.bar_settle.is_some_and(|at| now >= at) {
            self.state.bar_windows = std::mem::take(&mut self.state.bar_pending);
            self.state.bar_settle = None;
        }
        if self.state.hidden_once.is_some() && self.state.hidden_once == self.bar_up {
            self.state.hidden_once = None;
        }
        if !self.config.bar.auto_hide.enabled() && self.state.hidden_once.is_none() {
            (self.bar_up, self.state.bar_near) = (None, None);
            (self.state.bar_show, self.state.bar_hide) = (None, None);
            return;
        }
        let apart = self.config.pill_apart();
        let of_bar = |o: &&Open| !apart || !matches!(o.place, Place::Chat | Place::Panel(_) | Place::Menu(Menu::Pill));
        let near = self.state.bar_near.or(self.state.pill_hovered.filter(|_| !apart));
        let held = (self.open.as_ref().filter(of_bar).map(|o| o.monitor))
            .or(self.sorting.as_ref().and_then(|s| s.bar))
            .or(self.app_sorting.as_ref().map(|s| s.monitor))
            .or(self.group_sorting.as_ref().map(|s| s.monitor))
            .or(near.filter(|&mon| self.bar_up == Some(mon)));
        let State { bar_show, bar_hide, .. } = &mut self.state;
        if near.is_none() {
            *bar_show = None;
        }
        if held.is_some() {
            (self.bar_up, *bar_show, *bar_hide) = (held, None, None);
        } else if near.is_some() && now >= *bar_show.get_or_insert(now.saturating_add(self.config.bar.reveal_delay)) {
            (self.bar_up, *bar_show, *bar_hide) = (near, None, None);
        } else if self.bar_up.is_some() && now >= *bar_hide.get_or_insert(now.saturating_add(BAR_HIDE_MS)) {
            (self.bar_up, *bar_hide) = (None, None);
        }
    }

    /// Thanh đang trượt khỏi màn hình này.
    pub fn bar_tucked(&self, mon: MonitorId) -> bool {
        // Trên app toàn màn hình thì chế độ chạm mép đã lo việc ẩn hiện.
        let covered = self.fullscreen.get(mon).copied().unwrap_or(false);
        use crate::config::AutoHide;
        if self.bar_up == Some(mon) || covered { return false; }
        if self.state.hidden_once == Some(mon) { return true; }
        match self.config.bar.auto_hide {
            AutoHide::Never => false,
            AutoHide::Always => true,
            AutoHide::Maximized => self.state.bar_windows.iter().any(|&(id, max, _)| id == mon && max),
            AutoHide::Touching => self.monitors.get(mon).is_some_and(|m| {
                let screen = m.rect;
                let h = (self.config.bar_height_reserved() * m.scale).round() as i32;
                let y = if self.config.bar_below() { screen.y + screen.h - h } else { screen.y };
                self.state.bar_windows.iter().any(|&(_, _, r)| {
                    r.x < screen.x + screen.w && r.x + r.w > screen.x && r.y < y + h && r.y + r.h > y
                })
            }),
        }
    }

    /// Pill đang thu lại còn một vạch trên màn hình này. Nằm giữa thanh thì thanh hiện là nó hiện theo.
    pub fn pill_tucked(&self, mon: MonitorId) -> bool {
        (self.state.hidden_once == Some(mon) && !self.config.pill_apart() && self.bar_tucked(mon))
            || (self.tucked && (self.config.pill_apart() || self.bar_tucked(mon)))
    }

    /// Pill tự ẩn thì hiện khi có thứ mới, khi đang được dùng, rồi tự thu vào mép cho khỏi che app.
    fn sync_tuck(&mut self, now: Ms) {
        let pill = &self.config.pill;
        if !self.config.pill_hides() {
            (self.tucked, self.state.tuck_at, self.state.topic) = (false, None, None);
            return;
        }
        let wait = Ms::from(pill.hide_after.clamp(2, 60)) * 1_000;
        let used = matches!(self.pill, Pill::Volume(_) | Pill::Said(_) | Pill::DropFile)
            || self.pill.is_news()
            || self.state.pill_hovered.is_some()
            || matches!(
                self.open,
                Some(Open {
                    place: Place::Chat | Place::Panel(_) | Place::Menu(Menu::Pill),
                    ..
                })
            )
            || (pill.stay_for_music && self.media.as_ref().is_some_and(|m| m.playing));
        // Đổi dáng cũng hiện ra, để người dùng thấy dáng vừa chọn.
        let topic = Some((self.pill.topic(), self.waiting, pill.shape));
        let fresh = std::mem::replace(&mut self.state.topic, topic) != topic;
        if used {
            (self.tucked, self.state.tuck_at) = (false, None);
        } else if fresh || (!self.tucked && self.state.tuck_at.is_none()) {
            // Nằm giữa thanh mà vừa được dùng xong thì đi cùng lúc với thanh.
            let wait = if fresh || self.config.pill_apart() { wait } else { BAR_HIDE_MS };
            (self.tucked, self.state.tuck_at) = (false, Some(now.saturating_add(wait)));
        } else if self.state.tuck_at.is_some_and(|at| now >= at) {
            (self.tucked, self.state.tuck_at) = (true, None);
        }
    }

    /// Câu lời đang hát ở thời điểm hiện tại. `None` khi tắt lời, không có lời, trước câu đầu hoặc đoạn không lời.
    pub fn current_lyric(&self) -> Option<&str> {
        if !self.config.music.lyrics {
            return None;
        }
        let m = self.media.as_ref()?;
        let key = lyrics::track_key(m)?;
        let pos = lyrics::media_position(m, self.now);
        self.lyrics.get(&key)?.as_ref()?.line_at(pos)
    }

    /// Bài đang phát có lời, kể cả lúc đang dạo nhạc. Video thì không tính.
    fn song_has_lyrics(&self) -> bool {
        self.config.music.lyrics
            && self.media.as_ref().filter(|m| !m.video).and_then(lyrics::track_key)
                .and_then(|key| self.lyrics.get(&key)?.as_ref())
                .is_some_and(|l| !l.lines.is_empty())
    }

    /// Câu quyết định bề rộng pill lúc đang có lời, xem [`LyricsState::typical_long_line`]. Đoạn dạo dài thì `None`.
    pub fn lyric_for_width(&self) -> Option<&str> {
        let m = self.media.as_ref().filter(|_| self.config.music.lyrics)?;
        if self.lyrics.get(&lyrics::track_key(m)?)?.as_ref()?.rests_at(lyrics::media_position(m, self.now)) {
            return None;
        }
        self.lyrics.typical_long_line(m)
    }

    /// Có được phép hiện bìa album động hay không (cấu hình, pin, giảm chuyển động, toàn màn hình).
    pub fn animated_art_allowed(&self) -> bool {
        self.config.music.motion_cover
            && !self.away
            && !self.reduced_motion
            && !self.power_saver
            && !self.any_fullscreen()
    }

    /// Đường dẫn file `.mp4` bìa động của bài hiện tại nếu đã sẵn sàng và được phép hiện.
    pub fn current_artwork(&self) -> Option<&str> {
        if !self.animated_art_allowed() {
            return None;
        }
        let m = self.media.as_ref()?;
        let key = artwork::art_key(m, self.config.music.cover_quality)?;
        self.artwork.path_of(&key)
    }

    /// Ưu tiên ảnh cục bộ nếu đủ nét. Bìa Apple chỉ dùng khi tính năng được bật.
    pub fn current_cover(&self) -> Option<&Pic> {
        let media = self.media.as_ref()?;
        let local = media.cover.as_ref();
        if self.animated_art_allowed()
            && let Some(key) = artwork::art_key(media, self.config.music.cover_quality)
            && let Some(pic) = self.artwork.still_of(&key)
            && local.is_none_or(|p| p.0.w.min(p.0.h) < pic.0.w.min(pic.0.h))
        {
            return Some(pic);
        }
        local
    }

    /// Bìa nét nhất đang có, để phủ cả bảng.
    pub fn current_backdrop(&self) -> Option<&Pic> {
        let small = self.current_cover();
        let big = self.media.as_ref().and_then(|m| m.backdrop.as_ref());
        big.filter(|b| small.is_none_or(|s| s.0.w.min(s.0.h) < b.0.w.min(b.0.h))).or(small)
    }

    fn sync_artwork(&mut self, fx: &mut Vec<Effect>) {
        let want = if self.animated_art_allowed() {
            self.media
                .as_ref()
                .filter(|m| m.playing)
                .and_then(|m| artwork::art_key(m, self.config.music.cover_quality))
        } else {
            None
        };
        if let Some(ask) = self.artwork.sync(want) {
            fx.push(Effect::FetchArtwork(ask));
        }
    }

    /// Trang lời mở từ câu đang hát hoặc nút lời, không phải một trang người dùng gắn vào pill.
    pub fn lyrics_from_media(&self) -> bool {
        matches!(self.open, Some(Open { place: Place::Panel(Page::Lyrics), .. }))
    }

    fn shows_lyrics(&self, place: &Place) -> bool {
        match place {
            Place::Panel(Page::Lyrics) => true,
            Place::Panel(Page::Home) => self.extra_page().is_some_and(|p| p.id == "lyrics"),
            _ => false,
        }
    }

    pub fn lyrics_open(&self) -> bool {
        self.open.as_ref().is_some_and(|o| self.shows_lyrics(&o.place))
    }

    fn lyric_screen(&self, mon: MonitorId) -> bool {
        !self.fullscreen.get(mon).copied().unwrap_or(false) && !self.pill_tucked(mon) && self.has_bar(mon)
    }

    /// Tách hai nơi hiện lời vì bảng có thể mở trên một màn hình, pill vẫn ở màn hình kia.
    fn lyric_views(&self) -> (bool, bool) {
        if !self.config.music.lyrics || self.away || self.pill_hidden() {
            return (false, false);
        }
        let (mut pill, mut page) = (false, false);
        for mon in 0..self.monitors.len().max(1) {
            if !self.lyric_screen(mon) {
                continue;
            }
            match self.open.as_ref().filter(|o| o.monitor == mon).map(|o| &o.place) {
                Some(p) if self.shows_lyrics(p) => page = true,
                Some(Place::Panel(_) | Place::Chat | Place::Start) => {}
                _ => pill |= self.terminal_alert.is_none() && matches!(self.pill, Pill::Media(_)),
            }
        }
        (pill, page)
    }

    fn sync_lyrics(&mut self, fx: &mut Vec<Effect>) {
        if !self.lyrics_open() || !self.config.music.lyrics || self.lyrics.resume.is_some_and(|t| self.now >= t) {
            self.lyrics.follow();
        }
        // Nạp trước cả khi bảng chính đang che pill. Chỉ hẹn câu kế cho nơi thực sự hiện lời.
        if self.config.music.lyrics && !self.away && !self.pill_hidden()
            && let Some(m) = self.media.as_ref().filter(|m| m.playing)
            && (if self.config.pill.pages.iter().any(|p| p.id == "lyrics") {
                (0..self.monitors.len().max(1)).any(|i| self.lyric_screen(i))
            } else {
                self.lyric_views() != (false, false)
            })
            && let Some(key) = lyrics::track_key(m)
            && let Some(ask) = self.lyrics.request_if_needed(key)
        {
            fx.push(Effect::FetchLyrics(ask));
        }
    }

    fn lyric_wake(&self, now: Ms) -> Option<Ms> {
        let (pill, page) = self.lyric_views();
        let page = page && self.lyrics.preview.is_none();
        if !pill && !page { return None; }
        let m = self.media.as_ref().filter(|m| m.playing)?;
        let key = lyrics::track_key(m)?;
        let lyr = self.lyrics.get(&key)?.as_ref()?;
        if lyr.plain { return None; }
        let pos = lyrics::media_position(m, now);
        let next = |lead: Ms| {
            let target = |l: &lyrics::LyricLine| l.at.saturating_sub(lead);
            let idx = lyr.lines.partition_point(|l| target(l) <= pos);
            let at = target(lyr.lines.get(idx)?);
            (m.length == 0 || at <= m.length).then(|| now.saturating_add(at - pos))
        };
        let lead = if !self.reduced_motion && self.config.bar.slide != 0 { lyrics::LEAD } else { 0 };
        [if pill { next(0) } else { None }, if page { next(lead) } else { None }].into_iter().flatten().min()
    }

    fn lyric_action(&mut self, action: lyrics::LyricDo, fx: &mut Vec<Effect>) {
        use lyrics::LyricDo::*;
        if !self.lyrics_open() { return; }
        if action == Enable {
            fx.push(Effect::EditConfig(crate::config::Edit::Put("music".into(), "lyrics".into(), crate::config::Value::Bool(true))));
            return;
        }
        let Some(m) = &self.media else { return };
        let Some(key) = lyrics::track_key(m) else { return };
        if !self.config.music.lyrics { return; }
        if action == Retry {
            self.lyrics.retry(&key);
            return;
        }
        let Some(Some(lyr)) = self.lyrics.get(&key) else { return };
        match action {
            Scroll(step) => {
                // Bắt đầu từ câu đang sáng trên trang, kể cả lúc trượt sớm trước mốc hát.
                let lead = if m.playing && !self.reduced_motion && self.config.bar.slide != 0 { lyrics::LEAD } else { 0 };
                let pos = lyrics::media_position(m, self.now).saturating_add(lead);
                let active = lyr.lines.partition_point(|l| l.at <= pos).saturating_sub(1);
                let from = self.lyrics.preview.unwrap_or(if lyr.plain { 0 } else { active });
                let to = from.saturating_add_signed(-(step as isize)).min(lyr.lines.len().saturating_sub(1));
                self.lyrics.resume = (!lyr.plain).then(|| self.now.saturating_add(4500));
                self.lyrics.preview = Some(to);
                self.lyrics.menu = None;
            }
            Follow => self.lyrics.follow(),
            Menu(i) if i < lyr.lines.len() => {
                self.lyrics.menu = (self.lyrics.menu != Some(i)).then_some(i);
                if self.lyrics.resume.is_some() { self.lyrics.resume = Some(self.now.saturating_add(4500)); }
            }
            Copy(all) => {
                let Some(line) = self.lyrics.menu.and_then(|i| lyr.lines.get(i)) else { return };
                let text = if all {
                    lyr.lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join("\r\n")
                } else { line.text.clone() };
                fx.push(Effect::Copy(text));
                self.lyrics.menu = None;
            }
            Seek(id, i) if id == key.id() && !lyr.plain && m.can_seek && m.length > 0 => {
                let Some(line) = lyr.lines.get(i) else { return };
                let at = line.at.min(m.length);
                self.lyrics.follow();
                if let Some(m) = &mut self.media {
                    (m.position, m.at) = (at, self.now);
                    self.state.seek_send = Some(self.now.saturating_add(SEEK_DELAY_MS));
                }
            }
            _ => {}
        }
    }

    fn advance_timers(&mut self, now: Ms, fx: &mut Vec<Effect>) {
        if self.state.icon_deadline.is_some_and(|at| now >= at) {
            self.state.icon_deadline = None;
            self.tint();
        }
        // 1. Hẹn giờ hết hạn trước để nếu TimeUp vừa hiện thì không bị hover mở bảng đè lên.
        if let Some(s) = &self.focus
            && let Some(t) = &self.saved.timer
        {
            let end = s.at.saturating_add(u64::from(t.total) * 1000);
            if now >= end {
                self.finish_timer(now, t.clone(), now - end > TIMER_OVERDUE_DROP_SECS as u64 * 1000, fx);
            }
        } else if let Some(t) = self.saved.timer.clone()
            && (!self.state.timer_restored || self.state.has_clock)
        {
            let now_unix = self.unix();
            if now_unix >= t.ends_at {
                let drop_silent = now_unix > t.ends_at + TIMER_OVERDUE_DROP_SECS;
                self.finish_timer(now, t, drop_silent, fx);
            }
        }

        if let Some(s) = &mut self.focus
            && !s.allowed.is_empty()
        {
            s.allowed.retain(|(_, end)| *end > now);
            if let Some((probe, key)) = &s.allowed_front
                && !s.exempt(key, now)
            {
                fx.push(Effect::FocusMinimize(*probe, key.clone()));
                s.allowed_front = None;
            }
        }

        // 2. Cập nhật hàng đợi pill và đồng bộ self.pill trước khi kiểm tra hover hoặc xử lý thao tác.
        self.sync_pill(now);

        // 3. Mở / đóng bảng khi rê chuột.
        if let Some((mon, at)) = self.state.hover_open
            && now >= at
        {
            self.state.hover_open = None;
            if self.open.is_none() && let Pill::Notice(n) = &self.pill && !n.toast.buttons.is_empty() {
                self.set_open(Some(Open { monitor: mon, place: Place::Panel(Page::Reply(n.id)), held: false }), fx);
            } else if self.config.pill.open_by == OpenBy::Hover && !self.pill.is_news() {
                self.set_open(Some(Open { monitor: mon, place: Place::Panel(Page::Home), held: false }), fx);
            }
        }
        if let Some(at) = self.state.hover_close
            && now >= at
        {
            self.state.hover_close = None;
            if matches!(self.open, Some(Open { place: Place::Panel(_), held: false, .. })) {
                self.set_open(None, fx);
            }
        }

        if self.state.seek_send.is_some_and(|at| now >= at) {
            self.state.seek_send = None;
            if let Some(m) = &mut self.media {
                m.at = now;
                self.state.seek_hold = now.saturating_add(SEEK_HOLD_MS);
                fx.push(Effect::Seek(m.position));
            }
        }

        self.dock_tick(now, fx);
        self.start_tick(now, fx);
        self.control_tick(now, fx);
        self.coding_tick(now, fx);
        self.widgets_tick(now, fx);
        self.procs.tick(now);
        if let Some(tm) = &mut self.taskmgr {
            tm.tick(now);
        }

        if self.state.tray_kill_until.is_some_and(|at| now >= at) {
            self.tray_kill_confirm = None;
            self.state.tray_kill_until = None;
        }
        if let Some(s) = &mut self.settings {
            if s.motion_pulse_until.is_some_and(|at| now >= at) {
                s.motion_pulse_until = None;
            }
            if s.highlight_until.is_some_and(|at| now >= at) {
                s.highlight = None;
                s.highlight_until = None;
            }
            if s.delete_theme_confirm.as_ref().is_some_and(|(_, at)| now >= *at) {
                s.delete_theme_confirm = None;
            }
        }
        if self.theme_undo.as_ref().is_some_and(|u| now >= u.until) {
            self.theme_undo = None;
        }

        // 4. Trạng thái "Đã dọn xong" sau 1,8 giây, xác nhận buộc tắt sau 3 giây, và hỏi cửa sổ treo mỗi giây.
        if let Some(until) = self.state.clean_done_until
            && now >= until
        {
            self.state.clean_done_until = None;
            if self.cleaning == CleanState::JustDone {
                self.cleaning = CleanState::Idle;
            }
        }
        if self.app_kill_confirm.is_some() && now >= self.state.app_kill_until {
            self.app_kill_confirm = None;
        }
        if let Some(s) = &mut self.app_sorting
            && let Some((target, _)) = s.pending_merge.take_if(|(_, at)| now >= *at)
        {
            s.merge_target = Some(target);
        }
        if let Some(at) = self.state.app_menu_poll
            && now >= at
        {
            if !self.away
                && let Some(Open { place: Place::Menu(Menu::App(id)), .. }) = &self.open
            {
                let wins = self.app_window_ids(id);
                if !wins.is_empty() {
                    fx.push(Effect::InspectAppMenu(id.clone(), wins));
                    self.state.app_menu_poll = Some(now.saturating_add(APP_MENU_POLL_MS));
                } else {
                    self.state.app_menu_poll = None;
                }
            } else {
                self.state.app_menu_poll = None;
            }
        }

        // 5. Hạn mức AI: luôn dọn mốc resets_at đã qua; chỉ hỏi khi không vắng mặt và không toàn màn hình.
        let now_unix = self.unix();
        let mut reset_passed = false;
        self.state.armed_resets.retain(|&(_, r)| {
            if r <= now_unix {
                reset_passed = true;
                false
            } else {
                true
            }
        });
        if !self.away && !self.any_fullscreen() {
            if reset_passed {
                self.request_quota(now, Why::ResetPassed, fx);
            } else if now >= self.state.idle_quota_at {
                self.request_quota(now, Why::Idle, fx);
            }
        }
    }

    /// Pill giả lập trong cửa sổ Cài đặt → Pill ("Sắp xếp ô") đang hiển thị trực tiếp.
    pub(crate) fn pill_preview_open(&self) -> bool {
        !self.away
            && self.settings.as_ref().is_some_and(|s| {
                s.tab == crate::settings::Tab::Pill && s.arrange && s.find.trim().is_empty()
            })
    }

    pub fn bar_time(&self) -> String {
        let c = self.clock;
        let cfg = &self.config.clock;
        let hour = if cfg.twelve_hour { (c.hour + 11) % 12 + 1 } else { c.hour };
        let mut time = format!("{hour:02}:{:02}", c.minute);
        if cfg.seconds { time.push_str(&format!(":{:02}", self.unix().rem_euclid(60))); }
        if cfg.twelve_hour { time.push_str(if c.hour < 12 { crate::t!(" SA", " AM") } else { crate::t!(" CH", " PM") }); }
        time
    }

    pub fn bar_date(&self) -> String {
        use crate::config::DateStyle;
        let c = self.clock;
        let cfg = &self.config.clock;
        let day = crate::config::WeekStart::Monday.names()[usize::from(c.weekday % 7)];
        if !cfg.pattern.trim().is_empty() {
            return cfg.pattern.trim().chars().filter(|c| !c.is_control()).take(32).collect::<String>()
                .replace("%a", day).replace("%d", &format!("{:02}", c.day))
                .replace("%m", &format!("{:02}", c.month)).replace("%Y", &c.year.to_string());
        }
        let date = match cfg.date {
            DateStyle::Numeric => crate::tf!("{}/{}", "{1}/{0}", c.day, c.month),
            DateStyle::Text => crate::t!(format!("{} thg {}", c.day, c.month), format!("{} {}", crate::fmt::month(c.month), c.day)),
            DateStyle::Year => crate::tf!("{}/{}/{}", "{1}/{0}/{2}", c.day, c.month, c.year),
        };
        if cfg.weekday { crate::tf!("{day} {date}", "{day}, {date}") } else { date }
    }

    fn next_wake(&self, now: Ms) -> Option<Ms> {
        self.wake_deadlines(now).into_iter().flatten().min()
    }

    /// Hạn đổi lời và hạn sớm nhất của mọi việc khác. Giao diện có thể
    /// cập nhật riêng pill khi chỉ hạn đầu tới, kể cả lúc nhận mẫu máy.
    pub fn wake_deadlines(&self, now: Ms) -> [Option<Ms>; 2] {
        let mut earliest: Option<Ms> = self.state.icon_deadline;
        let mut consider = |t: Ms| {
            earliest = Some(earliest.map_or(t, |e| e.min(t)));
        };

        if let Some(s) = &self.focus {
            if let Some(t) = &self.saved.timer {
                consider(s.at.saturating_add(u64::from(t.total) * 1000));
            }
            for (_, end) in &s.allowed {
                consider(*end);
            }
        }
        if let Some(s) = &self.switch && s.show_at > now { consider(s.show_at); }
        if self.config.clock.seconds && self.config.bar.shows("time") && !self.away && self.monitors.iter().enumerate().any(|(i, _)| {
            self.has_bar(i) && !self.bar_tucked(i)
                && !self.fullscreen.get(i).copied().unwrap_or(false)
        }) {
            let elapsed = now.saturating_sub(self.clock_at);
            consider(now.saturating_add(1000 - elapsed % 1000));
        }
        if let Some((_, at)) = self.state.hover_open {
            consider(at);
        }
        if let Some(at) = self.state.hover_close {
            consider(at);
        }
        let State { seek_send, tuck_at, bar_show, bar_hide, .. } = self.state;
        for at in [seek_send, tuck_at, bar_show, bar_hide, self.state.bar_settle].into_iter().flatten() {
            consider(at);
        }
        for at in [
            self.dock_wake(),
            self.start_wake(),
            self.control_wake(),
            self.coding_wake(),
            self.sweep.until,
            self.sweep.expires,
            self.widgets_wake(now),
            self.procs.next_wake(),
            self.taskmgr.as_ref().and_then(|tm| tm.next_wake()),
        ]
        .into_iter()
        .flatten()
        {
            consider(at);
        }
        if let Some(at) = self.state.pill.next_deadline() {
            consider(at);
        }
        if let Some(at) = self.state.clean_done_until {
            consider(at);
        }
        if let Some(at) = self.state.tray_kill_until {
            consider(at);
        }
        if self.app_kill_confirm.is_some() {
            consider(self.state.app_kill_until);
        }
        if let Some((_, at)) = self.app_sorting.as_ref().and_then(|s| s.pending_merge.as_ref()) {
            consider(*at);
        }
        if let Some(at) = self.settings.as_ref().and_then(|s| s.motion_pulse_until) {
            consider(at);
        }
        if let Some(at) = self.settings.as_ref().and_then(|s| s.highlight_until) {
            consider(at);
        }
        if let Some((_, at)) = self.settings.as_ref().and_then(|s| s.delete_theme_confirm.as_ref()) {
            consider(*at);
        }
        if let Some(u) = &self.theme_undo {
            consider(u.until);
        }
        if !self.away
            && let Some(at) = self.state.app_menu_poll
        {
            consider(at);
        }

        let now_unix = self.unix();
        if let Some(t) = &self.saved.timer
            && (!self.state.timer_restored || self.state.has_clock)
            && t.ends_at > now_unix
        {
            let end_ms = self.focus.as_ref().map_or_else(
                || {
                    self.clock_at
                        .saturating_add(((t.ends_at - self.clock.unix) as u64).saturating_mul(1_000))
                },
                |s| s.at.saturating_add(u64::from(t.total) * 1000),
            );
            let countdown_visible = !self.away
                && (matches!(self.pill, Pill::Timer(_))
                    || matches!(
                        self.open,
                        Some(Open { place: Place::Panel(Page::Timer | Page::Focus), .. })
                    )
                    || self.tile_visible(if t.kind == TimerKind::Focus { "focus" } else { "timer" }));
            if countdown_visible {
                let elapsed = now.saturating_sub(self.clock_at);
                let next_sec = self.clock_at.saturating_add((elapsed / 1_000 + 1).saturating_mul(1_000));
                consider(next_sec.min(end_ms));
            } else {
                consider(end_ms);
            }
        }

        if !self.away {
            // Vòng đếm ngược quanh mã đăng nhập, và giờ của bài đang phát trong bảng: mỗi giây một lần.
            if let Pill::Code { ends, .. } = &self.pill
                && let Some(left) = ends.checked_sub(now + 1)
            {
                consider(ends - left / 1_000 * 1_000);
            }
            if self.tile_visible("music")
                && let Some(m) = &self.media
                && m.playing
                && m.length > 0
            {
                let position = m.position.saturating_add(now.saturating_sub(m.at));
                consider(now.saturating_add(1_000 - position % 1_000));
            }
            if let Some(at) = self.lyrics.resume && self.lyric_views().1 { consider(at); }
            if self.config.pill.download_notices
                && self.has_active_downloads()
                && let Some(since) = self.state.download_since
                && self.media.as_ref().is_some_and(|m| m.playing)
            {
                let yield_at = since.saturating_add(DOWNLOAD_BEFORE_MEDIA_MS);
                if yield_at > now {
                    consider(yield_at);
                }
            }
        }

        if !self.away && !self.any_fullscreen() {
            for &(_, r) in &self.state.armed_resets {
                if r > now_unix {
                    let reset_ms = self.clock_at.saturating_add(((r - self.clock.unix) as u64).saturating_mul(1_000));
                    consider(reset_ms);
                }
            }
            consider(self.state.idle_quota_at);
        }

        [self.lyric_wake(now), earliest]
    }

    fn edit_plan(&mut self, mon: MonitorId, id: u32, fx: &mut Vec<Effect>) {
        self.set_open(Some(Open { monitor: mon, place: crate::widget::place("subscriptions"), held: true }), fx);
        crate::widget::billing::act(self, crate::widget::billing::Do::Edit(Some(id)), fx);
    }

    fn on_clock(&mut self, now: Ms, c: Clock, fx: &mut Vec<Effect>) {
        let prev_has_clock = self.state.has_clock;
        let expected_unix = if prev_has_clock { Some(self.unix()) } else { None };
        if let (Some(session), Some(timer)) = (&self.focus, &mut self.saved.timer) {
            let left = (u64::from(timer.total) * 1000).saturating_sub(now.saturating_sub(session.at));
            timer.ends_at = c.unix.saturating_add(left.div_ceil(1000) as i64);
        }
        if (!prev_has_clock || (c.year, c.month, c.day) != (self.clock.year, self.clock.month, self.clock.day))
            && let Some(f) = &mut self.saved.focus
            && f.prune(crate::focus::day(&c))
        {
            fx.push(Effect::Save(Box::new(self.saved.clone())));
        }
        self.clock = c;
        self.clock_at = now;
        self.state.has_clock = true;
        if !self.away {crate::widget::days::reminder(self,now,fx);}
        crate::widget::billing::clock(self, fx);
        self.coding_clock(fx);
        crate::widget::time::prune_events(self, fx);

        if !prev_has_clock && !self.quotas.is_empty() {
            self.arm_quota_resets();
        }

        if let Some(t) = self.saved.timer.clone() {
            if self.focus.is_none() && c.unix >= t.ends_at {
                let overdue_restored = self.state.timer_restored && c.unix > t.ends_at + TIMER_OVERDUE_DROP_SECS;
                let overdue_monotonic = expected_unix.is_some_and(|eu| eu > t.ends_at + TIMER_OVERDUE_DROP_SECS);
                self.finish_timer(now, t, overdue_restored || overdue_monotonic, fx);
            } else {
                self.state.timer_restored = false;
            }
        }

        self.prune_old_agents();
    }

    fn record_focus(&mut self, now: Ms, completed: bool) {
        let Some(session) = self.focus.take() else { return };
        let Some(timer) = &self.saved.timer else { return };
        if session.blocked.is_some() {
            self.state.pill.clear_said();
        }
        let seconds = if completed {
            timer.total
        } else {
            (now.saturating_sub(session.at) / 1000).min(u64::from(timer.total)) as u32
        };
        if seconds > 0 {
            self.saved
                .focus
                .get_or_insert_default()
                .history
                .push(crate::focus::Record {
                    start: session.start,
                    day: session.day,
                    seconds,
                    task: session.task.as_ref().map(|t| t.1.clone()),
                    completed,
                });
        }
        if completed {
            self.focus_question = session.task.map(Box::new);
        }
    }

    fn finish_timer(&mut self, now: Ms, timer: Timer, drop_silent: bool, fx: &mut Vec<Effect>) {
        self.record_focus(now, true);
        if timer.kind == TimerKind::Focus
            && !drop_silent
            && let Some(f) = &self.saved.focus
            && f.breaks
        {
            let total = f.rest(crate::focus::day(&self.clock)) * 60;
            self.saved.timer = Some(Timer {
                kind: TimerKind::Timer,
                ends_at: self.unix() + i64::from(total),
                total,
            });
        } else {
            self.saved.timer = None;
        }
        self.state.timer_restored = false;
        fx.push(Effect::Save(Box::new(self.saved.clone())));
        if drop_silent {
            return;
        }
        self.state.pill.push(now, News::TimeUp(timer.kind), false);
        // Lúc xem phim hay khoá máy thì không thấy pill, nên tiếng chuông càng cần.
        fx.push(Effect::Chime);
    }

    fn on_config(&mut self, now: Ms, cfg: Config) {
        let motion_changed = cfg.appearance.motion != self.config.appearance.motion
            || cfg.appearance.motion_speed != self.config.appearance.motion_speed;
        if cfg.bar != self.config.bar || cfg.pill.shape != self.config.pill.shape {
            // Thanh đang ẩn mà đổi cài đặt của nó thì hiện ra cho thấy.
            self.bar_up = Some(self.settings.as_ref().map_or(0, |s| s.monitor));
            self.state.bar_hide = Some(now.saturating_add(BAR_LOOK_MS));
        }
        // Không để lần thả hoặc huỷ kéo ghi đè danh sách trang vừa nạp từ đĩa.
        if self.tile_sorting.take().is_some() {
            self.keep_panel(false);
        }
        if self.config.pill.pages != cfg.pill.pages && let Some(s) = &mut self.settings {
            s.delete_page = false;
        }
        self.config = cfg;
        self.pill_page = self.page_index();
        self.config.apps.sanitize_groups();
        if motion_changed {
            self.trigger_motion_preview(now);
        }
        crate::widget::mail::filter_report(self);
        // Nguồn nào đổi cấu hình thì được tạo lại và chưa biết đang mở gì, nên nói lại từ đầu.
        self.coding.private.look = Look::default();
        if self.config.pill.open_by == OpenBy::Click {
            self.state.hover_open = None;
        }
        if !self.config.pill.download_notices {
            self.downloads.clear();
            self.state.download_since = None;
        }
        self.rebuild_apps();
        self.rebuild_tray();
        self.start_pins();
        self.tint();
    }

    /// Bảng màu gốc rút từ hình nền của màn hình (chưa đè chủ đề).
    pub fn raw_theme(&self, mon: MonitorId) -> Option<&Theme> {
        self.state.raw_themes.get(mon).or_else(|| self.themes.get(mon))
    }

    /// Màu của từng màn hình: lấy từ hình nền rồi đè chủ đề và chất liệu nền đang chọn.
    pub(crate) fn tint(&mut self) {
        if self.state.raw_themes.is_empty() && !self.themes.is_empty() {
            self.state.raw_themes = self.themes.clone();
        }
        let look = self.look();
        let state = &mut self.state;
        if !self.config.color.follow_app {
            state.icon_deadline = None;
            state.settled_icons.clear();
            state.icon_colors.clear();
        } else if state.icon_deadline.is_none() {
            state.settled_icons.clone_from(&state.front_icons);
        }
        for (mon, (now, raw)) in self.themes.iter_mut().zip(&state.raw_themes).enumerate() {
            *now = raw.with(&look);
            let Some(Some(icon)) = state.settled_icons.get(mon) else { continue };
            let cache = &mut state.icon_colors;
            let colors = if let Some((_, colors)) = cache.iter().find(|(pic, _)| pic == icon) {
                colors
            } else {
                let t = crate::color::theme(&icon.0, None);
                let colors = (t.top.r != t.top.g || t.top.g != t.top.b).then_some(t);
                if cache.len() >= 32 {
                    cache.pop_front();
                }
                cache.push_back((icon.clone(), colors));
                &cache.back().unwrap().1
            };
            if let Some(colors) = colors {
                now.tint_from_icon(colors);
            }
        }
    }

    fn on_monitors(&mut self, list: Vec<MonitorInfo>, fx: &mut Vec<Effect>) {
        let count = list.len();
        if count != self.monitors.len() {
            // The shell already remapped surviving devices to their new indices.
            self.control.rate_checks.retain(|r| r.monitor < count);
            // Đang kéo file trên màn hình vừa rút thì không còn tin nào báo là đã thả.
            self.shelf_drag = false;
        }
        self.monitors = list;
        self.fullscreen.resize(count, false);
        if self.themes.len() > count {
            self.themes.truncate(count);
        } else {
            while self.themes.len() < count {
                self.themes.push(default_theme());
            }
        }
        if !self.state.raw_themes.is_empty() {
            if self.state.raw_themes.len() > count {
                self.state.raw_themes.truncate(count);
            } else {
                while self.state.raw_themes.len() < count {
                    self.state.raw_themes.push(default_theme());
                }
            }
            self.tint();
        }
        if self.open.as_ref().is_some_and(|o| o.monitor >= count) {
            self.set_open(None, fx);
        }
        self.clear_hidden_hover(|m| m >= count);
    }

    // Khi thanh biến mất, Windows không còn báo chuột rời pill.
    fn clear_hidden_hover(&mut self, hidden: impl Fn(MonitorId) -> bool) {
        if self.state.pill_hovered.is_some_and(&hidden) {
            self.state.pill_hovered = None;
            self.state.pill.resume_active(self.now);
        }
        if self.state.hover_open.is_some_and(|(m, _)| hidden(m)) {
            self.state.hover_open = None;
        }
        if self.state.bar_near.is_some_and(hidden) {
            self.state.bar_near = None;
        }
    }

    fn set_fullscreen(&mut self, mon: MonitorId, on: bool, fx: &mut Vec<Effect>) {
        if mon >= self.fullscreen.len() {
            self.fullscreen.resize(mon + 1, false);
        }
        if self.fullscreen[mon] == on {
            return;
        }
        self.fullscreen[mon] = on;
        if on {
            self.clear_hidden_hover(|m| m == mon);
        }
        if on && self.open.as_ref().is_some_and(|o| o.monitor == mon) {
            self.set_open(None, fx);
        }
    }

    pub fn focus_current(&self, probe: crate::focus::Probe, now: Ms) -> bool {
        self.focus.as_ref().is_some_and(|s| {
            s.at == probe.session
                && s.request == probe.request
                && self
                    .saved
                    .timer
                    .as_ref()
                    .is_some_and(|t| now.saturating_sub(s.at) < u64::from(t.total) * 1000)
        }) && !self.away
    }

    pub fn focus_title(&self, probe: crate::focus::Probe, now: Ms, key: &str) -> Option<(&str, bool)> {
        if !self.focus_current(probe, now) {
            return None;
        }
        let (app, w) = front(&self.state.raw_apps)?;
        let f = self.saved.focus.as_ref()?;
        let web = app.id != key;
        if probe.window != w.id
            || self.focus.as_ref()?.exempt(key, now)
            || !(if web {
                f.sites.iter().any(|x| x == key)
            } else {
                f.apps.iter().any(|a| a.0 == key)
            })
        {
            return None;
        }
        Some((&w.title, web))
    }

    fn focus_front(&mut self, fx: &mut Vec<Effect>) {
        let (Some(s), Some(f)) = (&mut self.focus, &self.saved.focus) else {
            return;
        };
        s.request = s.request.wrapping_add(1);
        s.allowed_front = None;
        if self.away || f.apps.is_empty() && f.sites.is_empty() {
            return;
        }
        let Some((app, w)) = front(&self.state.raw_apps) else {
            return;
        };
        if crate::focus::protected(&app.id) {
            return;
        }
        let probe = crate::focus::Probe {
            window: w.id,
            session: s.at,
            request: s.request,
        };
        if f.apps.iter().any(|a| a.0 == app.id) {
            if s.exempt(&app.id, self.now) {
                s.allowed_front = Some((probe, app.id.clone()));
            } else {
                fx.push(Effect::FocusMinimize(probe, app.id.clone()));
            }
        } else if !f.sites.is_empty() {
            fx.push(Effect::FocusRead(probe, f.sites.clone()));
        }
    }

    fn on_event(&mut self, now: Ms, ev: Event, fx: &mut Vec<Effect>) {
        match ev {
            Event::FocusMatch(probe, key) => {
                if self.focus_current(probe, now)
                    && self.saved.focus.as_ref().is_some_and(|f| f.sites.contains(&key))
                    && let Some(s) = &mut self.focus
                {
                    if s.exempt(&key, now) {
                        s.allowed_front = Some((probe, key));
                    } else {
                        fx.push(Effect::FocusMinimize(probe, key));
                    }
                }
            }
            Event::FocusBlocked(probe, key) => {
                if self.focus_current(probe, now)
                    && let Some(s) = &mut self.focus
                {
                    let name = self
                        .saved
                        .focus
                        .as_ref()
                        .and_then(|f| f.apps.iter().find(|a| a.0 == key))
                        .map_or(&key, |a| &a.1);
                    let text = crate::tf!("{name} đang bị chặn", "{name} is blocked");
                    self.state.pill.show_said(now, text.clone(), 8_000);
                    s.blocked = Some((key, probe.window, text));
                }
            }
            Event::Wake
            | Event::Clock(_)
            | Event::Away(_)
            | Event::Fullscreen(_, _)
            | Event::Config(_)
            | Event::Monitors(_) => {}
            Event::Installed(_) => {
                self.start_event(ev, fx);
                self.rebuild_apps();
                self.sync_open_group(fx);
            }
            Event::Repos(_) | Event::Recent(_) | Event::Files(..) => {
                self.start_event(ev, fx);
            }
            Event::Icons(mut list) => {
                for (id, pic) in &mut list {
                    if let Some(custom) = self.custom_icons.get(id) {
                        *pic = custom.clone();
                    }
                }
                crate::widget::machine::on_icons(self, &list);
                self.start_event(Event::Icons(list), fx);
            }
            Event::Pairing(update) => self.bt_update(update),
            Event::Wifi(wifi) => self.wifi_event(wifi),
            Event::WifiTried(name, how) => self.wifi_tried(&name, how),
            Event::WifiKey(key) => self.wifi_key(key, fx),
            Event::Radios(_)
            | Event::Bluetooth(_)
            | Event::Sound(_)
            | Event::Displays(_)
            | Event::Power(_)
            | Event::PowerPlans(_) => self.control_event(ev, fx),
            Event::Project(_)
            | Event::GitHub(_)
            | Event::Commits(_)
            | Event::Ports(_)
            | Event::Containers(_)
            | Event::Sites(_)
            | Event::Clips(_)
            | Event::ClipBody(..)
            | Event::Walls(_)
            | Event::Tokens(_)
            | Event::Hooks(_)
            | Event::Idle(_)
            | Event::Say(_) => self.coding_event(now, ev),
            Event::ClipUndoRestored(line) => {
                self.coding.clip_ui.undo = line.map(|line| crate::coding::ClipUndo {
                    line,
                    until: now.saturating_add(crate::coding::CLIP_UNDO_MS),
                });
            }
            Event::Sweep(b) => self.sweep.merge(b),
            Event::Sort(b) => self.sort_event(now, b, fx),
            Event::Widget(data) => self.widget_event(now, data, fx),
            Event::Plugins(list) => {
                // Khi nạp lại plugin ngoài, không chuyển bản nháp bí mật sang ô công khai hoặc máy chủ khác.
                if let Some(s) = &mut self.settings
                    && let Some(id) = s.plugin
                    && let Some(old) = self.widgets.plugins.iter().find(|p| p.id == id && !p.bundled)
                    && !list.iter().any(|p| p.id == id && p.hosts == old.hosts && p.command == old.command
                        && p.fields.iter().map(|f| (&f.key, f.secret)).eq(old.fields.iter().map(|f| (&f.key, f.secret))))
                {
                    s.plugin_form = Default::default();
                    s.editing = None;
                    s.text.clear();
                    s.key_offer = None;
                    s.key_watch = None;
                }
                self.widgets.plugins = list;
            }
            Event::PluginChecked(id, turn, public, result) => {
                if result.is_ok() {
                    for (key, value) in public {
                        fx.push(Effect::EditConfig(crate::config::Edit::Put(
                            format!("plugin.{id}"), key, crate::config::Value::Text(value),
                        )));
                    }
                }
                if let Some(s) = &mut self.settings
                    && s.plugin == Some(id) && s.plugin_form.checking == Some(turn)
                {
                    if result.is_ok() {
                        s.plugin_form.draft.clear();
                    }
                    s.plugin_form.checking = None;
                    s.plugin_form.result = Some(result);
                }
            }
            Event::Shelf(list) => self.shelf = list,
            Event::Spots(spots) => self.layout_read(now, spots, fx),
            Event::LyricsFailed(key) => self.lyrics.fail(key),
            Event::Lyrics(key, lyr) => self.lyrics.insert(key, lyr),
            Event::Artwork(key, path) => self.artwork.insert(key, path),
            Event::ArtworkStill(key, pic) => self.artwork.insert_still(key, pic),
            Event::Headset(h) => {
                self.state.pill.push(now, News::Headset(h), self.is_focus());
            }
            Event::Downloads(list) => {
                if !self.config.pill.download_notices || list.is_empty() {
                    self.downloads.clear();
                    self.state.download_since = None;
                } else {
                    if self.downloads.is_empty() {
                        self.state.download_since = Some(now);
                    }
                    self.downloads = list;
                }
            }
            Event::DownloadDone(done) => {
                if self.config.pill.download_notices {
                    self.state.pill.push(now, News::DownloadDone(done), self.is_focus());
                }
            }
            Event::Chat(u) => self.chat.update(u),
            Event::Snap(ev) => self.on_snap_event(now, ev, fx),
            Event::Copied(code, true) => {
                let shown = self.state.pill.code() == Some(code.as_str());
                if shown {
                    self.state.pill.take_active();
                }
                self.state.pill.show_said(now, if shown { crate::t!("Đã chép mã", "Code copied") } else { crate::t!("Đã chép", "Copied") }.into(), FEEDBACK_MS);
            }
            Event::Copied(_, false) => {
                self.state.pill.show_said(now, copy_failed(crate::lang::label).into(), FEEDBACK_MS);
            }
            Event::ConfigError(msg) => {
                // Phần sau dấu hai chấm là lời của bộ đọc TOML, bằng tiếng Anh. Pill chỉ cần chỗ sai.
                let at = msg.split(':').next().unwrap_or_default();
                self.state.pill.show_said(now, crate::tf!("File cấu hình sai, {at}", "Invalid config, {at}"), ERROR_MS);
            }
            Event::Recovered(old) => {
                self.saved.recover(*old);
                self.quotas = self.saved.quotas.clone();
                if self.state.has_clock { self.arm_quota_resets(); }
                self.on_event(now, Event::Saved(Box::new(self.saved.clone())), fx);
            }
            Event::Saved(saved) => {
                self.saved = *saved;
                self.focus = None;
                crate::widget::billing::refresh(self);
                if self.state.has_clock {
                    crate::widget::time::prune_events(self, fx);
                }
                if let Some(t) = self.saved.timer.clone() {
                    if self.state.has_clock {
                        if self.unix() >= t.ends_at {
                            let drop_silent = self.unix() > t.ends_at + TIMER_OVERDUE_DROP_SECS;
                            self.finish_timer(now, t, drop_silent, fx);
                        } else {
                            self.state.timer_restored = false;
                        }
                    } else {
                        self.state.timer_restored = true;
                    }
                } else {
                    self.state.timer_restored = false;
                }
                if self.quotas.is_empty() && !self.saved.quotas.is_empty() {
                    self.quotas = self.saved.quotas.clone();
                    if self.state.has_clock {
                        self.arm_quota_resets();
                    }
                }
            }
            Event::Theme(mon, theme) => {
                if mon >= self.themes.len() {
                    self.themes.resize_with(mon + 1, default_theme);
                }
                if mon >= self.state.raw_themes.len() {
                    self.state.raw_themes.resize_with(mon + 1, default_theme);
                }
                self.state.raw_themes[mon] = theme;
                self.tint();
            }
            Event::CustomThemes(list) => {
                self.custom_themes = list;
                self.tint();
            }
            Event::ReducedMotion(on) => {
                self.reduced_motion = on;
            }
            Event::FrontIcons(icons) => {
                if icons != self.state.front_icons {
                    self.state.front_icons = icons;
                    self.state.icon_deadline = (self.config.color.follow_app
                        && self.state.front_icons != self.state.settled_icons).then_some(now.saturating_add(150));
                }
            }
            Event::Apps(list) => {
                let before: Vec<_> = self.apps.iter().flat_map(|a| &a.windows).map(|w| w.id).collect();
                let changed = self.focus.is_some() && front_key(&list) != front_key(&self.state.raw_apps);
                self.on_apps(list, fx);
                if changed {
                    self.focus_front(fx);
                }
                self.layout_apps(now, &before, fx);
            }
            Event::AppMenuStatus { app_id, hung, can_kill } => {
                if matches!(&self.open, Some(Open { place: Place::Menu(Menu::App(m)), .. }) if m == &app_id) {
                    self.menu_hung = hung;
                    self.menu_no_kill = !can_kill || is_protected_app_id(&app_id);
                    if self.menu_no_kill {
                        self.app_kill_confirm = None;
                    }
                }
            }
            Event::CustomIcons(map) => {
                if self.state.raw_apps.is_empty() && !self.apps.is_empty() {
                    self.state.raw_apps = self.apps.clone();
                }
                for old_id in self.custom_icons.keys() {
                    if !map.contains_key(old_id) {
                        self.start.icons.remove(old_id);
                    }
                }
                for (id, pic) in &map {
                    if self.start.icons.contains_key(id) {
                        self.start.icons.insert(id.clone(), pic.clone());
                    }
                }
                self.custom_icons = map;
                self.rebuild_apps();
            }
            Event::AppIconPicked(id, file, pic) => {
                if self.state.raw_apps.is_empty() && !self.apps.is_empty() {
                    self.state.raw_apps = self.apps.clone();
                }
                self.config.apps.icons.insert(id.clone(), file.clone());
                self.custom_icons.insert(id.clone(), pic.clone());
                if !self.start.icons.is_empty() {
                    self.start.icons.insert(id.clone(), pic);
                }
                self.rebuild_apps();
                fx.push(Effect::EditConfig(Edit::AppIcon(id, Some(file))));
            }
            Event::Net(net) => {
                self.net = net;
            }
            Event::BarWindows(list) => {
                self.state.bar_pending = list;
                self.state.bar_settle = Some(now.saturating_add(BAR_SETTLE_MS));
            }
            Event::WheelResult(Ok(label)) => self.state.pill.show_said(now, label, 1500),
            Event::WheelResult(Err(delta)) => self.scroll_volume(now, delta, fx),
            Event::Volume(vol) => {
                let vol = self.told_volume(vol);
                let changed = self.state.has_volume && self.volume != vol;
                self.volume = vol;
                self.state.has_volume = true;
                if changed && !self.panel_open() {
                    self.state.pill.show_volume(now, vol);
                }
            }
            Event::ChargeTime(id, minutes) => {
                if id == self.state.charge_id && let Some(b) = self.battery.filter(|b| b.charging) {
                    let mut label = crate::tf!("Cắm sạc {}%", "Charging {}%", b.percent);
                    if b.percent < 100 && let Some(m) = minutes {
                        label.push_str(&crate::tf!(" · đầy sau khoảng {}", " · full in about {}", crate::widget::machine::fmt_hm_mins(m)));
                    }
                    self.state.pill.show_said(now, label, 3500);
                }
            }
            Event::Battery(b) => {
                match (self.battery, b) {
                    (Some(old), Some(new)) if old.charging != new.charging => {
                        self.state.lowest_battery = new.percent;
                        if new.charging {
                            self.state.charge_id += 1;
                            fx.push(Effect::ChargeTime(self.state.charge_id));
                        } else {
                            self.state.pill.show_said(now, crate::tf!("Rút sạc {}%", "Unplugged {}%", new.percent), 3500);
                        }
                    }
                    (Some(_), Some(new)) if !new.charging => {
                        let low = &mut self.state.lowest_battery;
                        if [20, 10].iter().any(|&limit| *low > limit && new.percent <= limit) {
                            self.state.pill.show_said(now, crate::tf!("Còn {}% pin", "{}% battery left", new.percent), 3500);
                        }
                        *low = (*low).min(new.percent);
                    }
                    (_, Some(new)) => self.state.lowest_battery = new.percent,
                    (_, None) => self.state.charge_id += 1,
                }
                if b.is_none() {
                    self.widgets.machine.battery = Some(Default::default());
                } else if self.battery.is_none() {
                    self.widgets.machine.battery = None;
                }
                self.battery = b;
            }
            Event::Privacy(p) => {
                self.privacy = p;
            }
            Event::Keyboard(k) => {
                self.keyboard = k;
            }
            Event::Tray(list) => {
                self.update_tray(list);
                if let Some(Open { place: Place::Menu(Menu::Tray(id)), .. }) = &self.open
                    && !self.tray_pinned.iter().chain(&self.tray_hidden).any(|t| t.id == *id)
                {
                    self.set_open(None, fx);
                }
            }
            Event::MediaApps(ids) => self.media_apps = ids,
            Event::Media(_) => {}
            Event::Contexts(data) => self.contexts = data,
            Event::TreeCounts(paths, counts) => {
                if self.trees.projects == paths {
                    self.trees.counts = counts;
                }
            }
            Event::Trees(seq, rows, error) => {
                if self.trees.seq == seq {
                    self.trees.rows = rows;
                    self.trees.busy = false;
                    self.trees.error = error;
                    self.trees.projects.clear();
                }
            }
            Event::TreeSize(seq, path, size) => {
                if seq == self.trees.seq
                    && let Some(row) = self.trees.rows.iter_mut().find(|r| r.path == path)
                {
                    row.bytes = Some(size);
                }
            }
            Event::Agents(opt) => {
                self.on_agents(now, opt, fx);
                self.awake_check(fx);
            }
            Event::Quota(tool, list) => {
                self.on_quota(tool, list, fx);
            }
            Event::Sample(sample) => {
                self.on_sample(now, sample, fx);
            }
            Event::Detail(detail) => {
                if self.detail_matches_open(&detail) {
                    self.detail = Some(detail);
                }
            }
            Event::Procs(data) => {
                if machine_tab(&self.open) == Some(Tab::Procs) {
                    self.procs.on_data(now, data);
                }
            }
            Event::TaskMgr(data) => {
                if let Some(tm) = &mut self.taskmgr {
                    tm.on_data(now, data, fx);
                }
            }
            Event::SleepFailed => {
                self.state.pill.show_said(now, crate::t!("Không thể đưa máy vào chế độ ngủ", "Could not put this PC to sleep").into(), ERROR_MS);
            }
            Event::CleanFailed => {
                self.cleaning = CleanState::Idle;
                self.state.pill.show_said(now, crate::t!("Không dọn được RAM", "Could not free up RAM").into(), ERROR_MS);
            }
            Event::CleanPartial(cleaned) => {
                self.saved.cleaned = Some(cleaned);
                fx.push(Effect::Save(Box::new(self.saved.clone())));
                self.cleaning = CleanState::Idle;
                self.state.pill.show_said(now, crate::t!("Đã dọn một phần", "Partially cleared").into(), ERROR_MS);
            }
            Event::Cleaned(cleaned) => {
                self.saved.cleaned = Some(cleaned);
                fx.push(Effect::Save(Box::new(self.saved.clone())));
                if self.cleaning == CleanState::Running {
                    self.cleaning = CleanState::JustDone;
                    self.state.clean_done_until = Some(now.saturating_add(CLEAN_DONE_MS));
                }
            }
            Event::Notice(notice) => {
                if self.reply_id() == Some(notice.id)
                    && !self.notices.iter().any(|n| n.id == notice.id && n.app_id == notice.app_id && n.toast == notice.toast)
                {
                    self.set_open(None, fx);
                }
                self.on_notice(now, notice);
            }
            Event::NoticeResult(id, ok) => {
                self.sending = None;
                if ok {
                    self.on_action(now, self.first_bar(), Action::NoticeClose(id), fx);
                }
                let message = if ok { crate::t!("Đã gửi yêu cầu", "Request sent") }
                    else { crate::t!("Không gửi được", "Could not send") };
                self.state.pill.show_said(now, message.into(), ERROR_MS);
            }
            Event::Notices(list) => {
                let list = dedup_phone_link_notices(list);
                let live = |n: &Notice| list.iter().any(|m| m.id == n.id && m.app_id == n.app_id && m.toast == n.toast);
                self.state.pill.retain_notices(live);
                if let Some(id) = self.reply_id() && !self.notices.iter().any(|n| n.id == id && live(n)) {
                    self.set_open(None, fx);
                }
                self.notices = list;
            }
            Event::TaskbarBusy(reason) => {
                self.state.pill.show_said(now, reason, ERROR_MS);
            }
            Event::Autostart(on) => {
                self.autostart = on;
            }
            Event::Update(state) => {
                if let crate::update::Update::Ready(version) = &state && self.update != state {
                    self.state.pill.show_said(now, crate::update::ready_notice(version), ERROR_MS);
                }
                self.update = state;
            }
        }
    }

    /// Đang kéo thanh tua, chưa gửi chỗ mới cho app nhạc.
    pub fn seeking(&self) -> bool {
        self.state.seek_send.is_some()
    }

    pub fn media_status(&self, id: &str) -> Option<bool> {
        self.media_session(id).map(|(_, playing)| *playing)
    }

    fn media_session(&self, id: &str) -> Option<&(String, bool)> {
        if id.is_empty() { return None; }
        if let Some(exact) = self.media_apps.iter().find(|(source, _)| source.eq_ignore_ascii_case(id)) {
            return Some(exact);
        }
        let name = fallback_app_name(&id.to_ascii_lowercase());
        let mut candidates = self.media_apps.iter().filter(|(source, _)| {
            let source = source.to_ascii_lowercase();
            let stem = fallback_app_name(&source);
            name == stem || (name == "spotifyab.spotifymusic_zpdnekdrzrea0!spotify" && stem == "spotify")
        });
        let found = candidates.next()?;
        candidates.next().is_none().then_some(found)
    }

    fn on_media(&mut self, now: Ms, mut media: Option<Media>) {
        if media.as_ref().and_then(lyrics::track_key) != self.media.as_ref().and_then(lyrics::track_key) {
            self.lyrics.follow();
        }
        let same = matches!((&media, &self.media), (Some(a), Some(b))
            if a.can_seek && a.length == b.length && a.title == b.title && a.artist == b.artist);
        if !same {
            self.state.seek_send = None;
            self.state.seek_hold = 0;
        } else if (self.seeking() || now < self.state.seek_hold)
            && let (Some(new), Some(old)) = (&mut media, &self.media)
        {
            // App nhạc còn báo chỗ cũ, lấy theo thì thanh nhảy lùi rồi mới nhảy tới.
            let ran = if old.playing { now.saturating_sub(old.at) } else { 0 };
            (new.position, new.at) = (old.position.saturating_add(ran).min(old.length), now);
        }
        self.media = media;
    }

    /// Giữ bảng mở trong lúc kéo một ô. Thôi giữ khi chuột đã ở ngoài thì bảng đóng như khi rời pill.
    pub(crate) fn keep_panel(&mut self, keep: bool) {
        let away = self.state.pill_hovered.is_none()
            && matches!(self.open, Some(Open { place: Place::Panel(_), held: false, .. }));
        self.state.hover_close = (!keep && away).then(|| self.now.saturating_add(HOVER_CLOSE_MS));
    }

    fn scroll_volume(&mut self, now: Ms, delta: i32, fx: &mut Vec<Effect>) {
        if delta == 0 { return; }
        let next = i32::from(self.volume.level).saturating_add(delta).clamp(0, 100) as u8;
        self.volume.level = next;
        if delta > 0 { self.volume.muted = false; }
        self.state.has_volume = true;
        fx.push(Effect::SetVolume(next));
        if !self.panel_open() { self.state.pill.show_volume(now, self.volume); }
    }

    pub(crate) fn on_action(&mut self, now: Ms, mon: MonitorId, action: Action, fx: &mut Vec<Effect>) {
        match action {
            Action::PillEnter => {
                self.state.pill_hovered = Some(mon);
                if matches!(self.open, Some(Open { monitor: m, place: Place::Panel(_), held: false }) if m == mon) {
                    self.state.hover_close = None;
                    return;
                }
                if !self.panel_open() && self.pill.is_news() {
                    self.state.hover_open = (self.open.is_none() && matches!(&self.pill, Pill::Notice(n) if !n.toast.buttons.is_empty()))
                        .then_some((mon, now.saturating_add(HOVER_OPEN_MS)));
                    self.state.pill.pause_active(now);
                    return;
                }
                // Đang giữ mở thẻ, menu hay bảng thì lướt qua pill không được đóng mất nó.
                if self.config.pill.open_by == OpenBy::Hover && !self.open.as_ref().is_some_and(|o| o.held) {
                    // Chạm mép để gọi pill ra thì chỉ hiện pill, ở lại lâu hơn mới bung bảng.
                    let wait = if self.pill_tucked(mon) { PEEK_OPEN_MS } else { HOVER_OPEN_MS };
                    self.state.hover_open = Some((mon, now.saturating_add(wait)));
                }
            }
            Action::SideHover(on) => self.side_peek = on.then_some(mon),
            Action::PillLeave => {
                if self.state.pill_hovered == Some(mon) {
                    self.state.pill_hovered = None;
                }
                self.state.hover_open = None;
                if self.reply_id().is_none() { self.state.pill.resume_active(now); }
                // Kéo một ô ra ngoài để bỏ thì bảng vẫn phải mở tới lúc thả tay.
                if self.tile_sorting.is_none()
                    && matches!(self.open, Some(Open { monitor: m, place: Place::Panel(_), held: false }) if m == mon)
                {
                    self.state.hover_close = Some(now.saturating_add(HOVER_CLOSE_MS));
                }
            }
            Action::BlankBar(middle) => {
                use crate::config::BlankAction;
                let bar = &self.config.bar;
                let action = if middle { bar.middle_click } else { bar.double_click };
                let next = match action {
                    BlankAction::None => return,
                    BlankAction::Desktop => Action::Widget(crate::widget::Do::Machine(crate::widget::machine::Do::ShowDesktop)),
                    BlankAction::TaskManager => Action::Hot(Hot::TaskManager),
                    BlankAction::Mute => Action::Hot(Hot::VolumeMute),
                    BlankAction::Screenshot => Action::Hot(Hot::Snap),
                    BlankAction::Start => Action::StartButton,
                    BlankAction::HideBar => {
                        self.set_open(None, fx);
                        self.state.hidden_once = Some(mon);
                        self.bar_up = None;
                        self.state.bar_near = None;
                        self.state.bar_show = None;
                        self.state.bar_hide = None;
                        return;
                    }
                };
                self.on_action(now, mon, next, fx);
            }
            Action::BarNear(true) => self.state.bar_near = Some(mon),
            Action::BarNear(false) => {
                if self.state.bar_near == Some(mon) {
                    self.state.bar_near = None;
                }
            }
            Action::BarShow => (self.state.bar_near, self.bar_up) = (Some(mon), Some(mon)),
            Action::PillClick => {
                self.state.hover_open = None;
                self.state.hover_close = None;
                if let Some(id) = self.reply_id() {
                    self.set_open(Some(Open { monitor: mon, place: Place::Panel(Page::Reply(id)), held: true }), fx);
                    return;
                }
                if let Pill::Notice(n) = &self.pill && !n.toast.buttons.is_empty() && self.pill_visible_on(mon)
                    && !self.panel_open() {
                    self.state.pill.pause_active(now);
                    self.set_open(Some(Open { monitor: mon, place: Place::Panel(Page::Reply(n.id)), held: true }), fx);
                    return;
                }
                if self.sort_pill_click(now, fx) {
                    return;
                }
                let retry = matches!(&self.pill, Pill::Said(s)
                    if copy_failed(|vi, en| s == vi || s == en || s == crate::lang::label(vi, en)))
                    && self.state.pill.code().is_some();
                if !self.panel_open() && (self.pill.is_news() || retry) && self.pill_visible_on(mon) {
                    // Mã còn trên pill tới khi chép xong, để bấm lại được nếu app khác đang giữ clipboard.
                    if let Some(code) = self.state.pill.code() {
                        fx.push(Effect::CopyText(code.into()));
                    } else if let Some(news) = self.state.pill.take_active() {
                        match news {
                            News::Code { .. } | News::TimeUp(_) => {}
                            News::AgentWaiting(a) | News::AgentDone(a) => {
                                fx.push(Effect::OpenAgent(a.id));
                            }
                            News::Renewal(id, _) => {
                                self.edit_plan(mon, id, fx);
                            }
                            News::Notice(n) => {
                                self.notices.retain(|item| item.id != n.id);
                                fx.push(Effect::OpenNotice(n.id));
                            }
                            News::Ci(p) => fx.push(Effect::OpenUrl(p.url)),
                            News::Site(_) => {
                                let place = Place::Panel(Page::Sites);
                                self.set_open(Some(Open { monitor: mon, place, held: true }), fx);
                            }
                            News::Headset(_) => {
                                let place = Place::Card(Card::Control(ControlPage::Bluetooth));
                                self.set_open(Some(Open { monitor: mon, place, held: true }), fx);
                            }
                            News::DownloadDone(done) => {
                                fx.push(Effect::RevealFile(done.path));
                            }
                            News::Meeting(_) => {
                                self.set_open(Some(Open{monitor:mon,place:Place::Card(Card::Widget("calendar")),held:true}),fx);
                            }
                            News::Converted(_,path) => fx.push(Effect::RevealFile(path)),
                            News::SnapCopied(path) => {
                                fx.push(Effect::Snap(crate::snap::Ask::Reopen(path)));
                            }
                        }
                    }
                    return;
                }
                if !self.panel_open() && matches!(self.pill, Pill::Media(_)) && self.song_has_lyrics() {
                    self.on_action(now, mon, Action::Open(Place::Panel(Page::Lyrics)), fx);
                    return;
                }
                if !self.panel_open() && matches!(self.pill, Pill::Calendar(_)) {
                    let place = Place::Card(Card::Widget(crate::widget::intern("calendar")));
                    self.set_open(Some(Open { monitor: mon, place, held: true }), fx);
                    return;
                }
                if !self.panel_open()
                    && matches!(self.pill, Pill::Download(_))
                    && self.widgets.downloads.has_active()
                {
                    let place = Place::Card(Card::Widget(crate::widget::intern("downloads")));
                    self.set_open(Some(Open { monitor: mon, place, held: true }), fx);
                    return;
                }
                if !self.panel_open() {
                    // Không có lời để xem thì luôn về trang đầu, không ở lại trang mở lần trước.
                    self.select_page(0);
                }
                match &mut self.open {
                    // Bấm trong bảng đang mở chỉ giữ bảng lại, không đóng.
                    Some(open) if matches!(open.place, Place::Panel(_)) && open.monitor == mon => open.held = true,
                    _ => self.set_open(Some(Open { monitor: mon, place: Place::Panel(Page::Home), held: true }), fx),
                }
            }
            Action::Open(mut place) => {
                if place == Place::Panel(Page::Lyrics)
                    && let Some(i) = self.config.pill.pages.iter().position(|p| p.id == "lyrics")
                {
                    self.select_page(i + 1);
                    place = Place::Panel(Page::Home);
                }
                self.state.hover_open = None;
                self.state.hover_close = None;
                self.set_open(Some(Open { monitor: mon, place, held: true }), fx);
            }
            Action::Toggle(place) => {
                self.state.hover_open = None;
                self.state.hover_close = None;
                let same = self.open.as_ref().is_some_and(|o| o.monitor == mon && o.place == place);
                if same {
                    self.set_open(None, fx);
                } else {
                    self.set_open(Some(Open { monitor: mon, place, held: true }), fx);
                }
            }
            Action::Back => {
                self.state.hover_open = None;
                self.state.hover_close = None;
                if self.start_back(fx) {
                    return;
                }
                if self.group_rename.take().is_some() {
                    return;
                }
                if self.trees.root.is_some() {
                    return self.on_action(now, mon, Action::TreePage(None), fx);
                }
                if machine_tab(&self.open) == Some(Tab::Procs) && self.procs.back() {
                    return;
                }
                if matches!(self.open, Some(Open { place: Place::Panel(Page::Clips), .. }))
                    && self.coding.clip_ui.preview.is_some()
                {
                    self.coding.clip_ui.preview = None;
                    return;
                }
                let next = match &self.open {
                    Some(Open { monitor, place: Place::Card(Card::Control(page)), held }) if *page != ControlPage::Main => {
                        Some(Open { monitor: *monitor, place: Place::Card(Card::Control(ControlPage::Main)), held: *held })
                    }
                    Some(Open { monitor, place: Place::Card(Card::Machine(Tab::Clean)), held }) => {
                        Some(Open { monitor: *monitor, place: Place::Card(Card::Machine(Tab::Ram)), held: *held })
                    }
                    Some(Open { monitor, place: Place::Panel(page), held })
                        if *page != Page::Home && self.direct != Some(*page) =>
                    {
                        Some(Open { monitor: *monitor, place: Place::Panel(Page::Home), held: *held })
                    }
                    _ => None,
                };
                self.set_open(next, fx);
            }
            Action::Dismiss => {
                self.state.hover_open = None;
                self.state.hover_close = None;
                self.set_open(None, fx);
            }
            Action::AppClick(id) => {
                self.state.app_cycle = None;
                let Some(entry) = self.apps.iter().find(|a| a.id == id).cloned() else {
                    return;
                };
                match entry.windows.as_slice() {
                    [] => {
                        self.set_open(None, fx);
                        fx.push(Effect::Launch(entry.id));
                    }
                    [w] => {
                        self.set_open(None, fx);
                        self.toggle_window(w, fx);
                    }
                    _ => {
                        let place = Place::Card(Card::Windows(entry.id));
                        // Đang xem trước thì bấm là giữ lại.
                        let next = Open { monitor: mon, place, held: true };
                        self.set_open(if self.open.as_ref() == Some(&next) { None } else { Some(next) }, fx);
                    }
                }
            }
            Action::Dock(_)
            | Action::DragApp(_) | Action::DragWindow(_) | Action::DragAway
            | Action::AppEnter(_)
            | Action::GroupEnter(_)
            | Action::AppLeave
            | Action::PreviewEnter
            | Action::PreviewLeave
            | Action::GroupAppEnter(_)
            | Action::GroupAppLeave
            | Action::GroupPreviewEnter
            | Action::GroupPreviewLeave => {
                self.on_dock(now, mon, action);
            }
            Action::AppMiddle(id) => {
                if !self.config.dock.middle_click_closes {
                    self.on_action(now, mon, Action::AppNew(id), fx);
                } else if let Some(entry) = self.apps.iter().find(|a| a.id == id)
                    && let Some(w) = entry.windows.iter().min_by_key(|w| std::cmp::Reverse((w.active, w.used)))
                {
                    self.on_action(now, mon, Action::WindowClose(w.id), fx);
                }
            }
            Action::AppNew(id) => {
                self.state.app_cycle = None;
                self.set_open(None, fx);
                fx.push(Effect::Launch(id));
            }
            Action::AppPin(id, pin) => {
                let mut pins = self.config.apps.pinned.clone().unwrap_or_default();
                let mut unhid = false;
                if pin {
                    if !pins.iter().any(|x| x == &id) {
                        pins.push(id.clone());
                    }
                    let before = self.config.apps.hidden.len();
                    self.config.apps.hidden.retain(|x| x != &id);
                    unhid = self.config.apps.hidden.len() != before;
                } else {
                    pins.retain(|x| x != &id);
                    self.state.raw_apps.retain(|a| !(a.id == id && a.windows.is_empty()));
                }
                self.config.apps.pinned = Some(pins.clone());
                self.start.menu = None;
                self.rebuild_apps();
                if matches!(self.open, Some(Open { place: Place::Menu(Menu::App(_)), .. })) {
                    self.set_open(None, fx);
                }
                fx.push(Effect::EditConfig(Edit::PinnedApps(pins)));
                if unhid {
                    fx.push(Effect::EditConfig(Edit::HiddenApps(self.config.apps.hidden.clone())));
                }
            }
            Action::AppClose(id) => {
                self.state.app_cycle = None;
                if let Some(entry) = self.apps.iter().find(|a| a.id == id) {
                    fx.push(Effect::CloseApp(entry.windows.iter().map(|w| w.id).collect()));
                }
                if matches!(
                    &self.open,
                    Some(Open { place: Place::Menu(Menu::App(m)), .. }) if m == &id
                ) || matches!(
                    &self.open,
                    Some(Open { place: Place::Card(Card::Windows(w)), .. }) if w == &id
                ) {
                    self.set_open(None, fx);
                }
            }
            Action::AppSort(carried, step) => self.sort_app(now, mon, carried, step, fx),
            Action::GroupClick(idx) => {
                self.state.app_cycle = None;
                if self.group_apps(idx).len() < 2 {
                    return;
                }
                let next = Open { monitor: mon, place: Place::Card(Card::Group(idx)), held: true };
                self.set_open(if self.open.as_ref() == Some(&next) { None } else { Some(next) }, fx);
            }
            Action::GroupAppSort(carried, step) => self.sort_group_app(mon, carried, step, fx),
            Action::GroupRemoveApp(idx, id) => self.remove_app_from_group(idx, &id, fx),
            Action::GroupOpenAll(idx) => self.open_all_in_group(idx, fx),
            Action::GroupUngroup(idx) => self.ungroup(idx, fx),
            Action::GroupRenameStart(idx) => {
                if let Some(g) = self.config.apps.groups.get(idx) {
                    let turn = self.group_rename.as_ref().map_or(1, |r| r.2.wrapping_add(1));
                    self.group_rename = Some((idx, g.name.clone(), turn));
                }
            }
            Action::GroupRenameType(text) => {
                if let Some((_, draft, _)) = &mut self.group_rename {
                    *draft = text;
                }
            }
            Action::GroupRenameSave => {
                if let Some((idx, draft, _)) = self.group_rename.take()
                    && let Some(g) = self.config.apps.groups.get_mut(idx)
                {
                    g.name = draft.trim().to_string();
                    self.set_open(None, fx);
                    fx.push(Effect::EditConfig(Edit::AppGroups {
                        groups: self.config.apps.groups.clone(),
                        order: self.config.apps.order.clone(),
                    }));
                }
            }
            Action::AppHide(id, hide) => {
                if hide {
                    if !self.config.apps.hidden.iter().any(|x| x == &id) {
                        self.config.apps.hidden.push(id.clone());
                    }
                    if matches!(
                        &self.open,
                        Some(Open { place: Place::Menu(Menu::App(m)), .. }) if m == &id
                    ) || matches!(
                        &self.open,
                        Some(Open { place: Place::Card(Card::Windows(w)), .. }) if w == &id
                    ) {
                        self.set_open(None, fx);
                    }
                } else {
                    self.config.apps.hidden.retain(|x| x != &id);
                }
                fx.push(Effect::EditConfig(Edit::HiddenApps(self.config.apps.hidden.clone())));
            }
            Action::AppPickIcon(id) => {
                if matches!(self.open, Some(Open { place: Place::Menu(Menu::App(_)), .. })) {
                    self.set_open(None, fx);
                }
                fx.push(Effect::PickAppIcon(id));
            }
            Action::AppResetIcon(id) => {
                if self.state.raw_apps.is_empty() && !self.apps.is_empty() {
                    self.state.raw_apps = self.apps.clone();
                }
                self.config.apps.icons.remove(&id);
                self.custom_icons.remove(&id);
                self.start.icons.remove(&id);
                self.rebuild_apps();
                if matches!(&self.open, Some(Open { place: Place::Menu(Menu::App(m)), .. }) if m == &id) {
                    self.set_open(None, fx);
                }
                if matches!(self.open, Some(Open { place: Place::Start, .. })) {
                    fx.push(Effect::LoadIcons(vec![id.clone()]));
                }
                fx.push(Effect::EditConfig(Edit::AppIcon(id, None)));
            }
            Action::AppKill(id) => {
                let wins = self.app_window_ids(&id);
                if wins.is_empty() || self.menu_no_kill || is_protected_app_id(&id) {
                    return;
                }
                if self.app_kill_confirm.as_deref() == Some(id.as_str()) {
                    self.app_kill_confirm = None;
                    self.set_open(None, fx);
                    fx.push(Effect::ForceKillApp(id, wins));
                } else {
                    self.app_kill_confirm = Some(id);
                    self.state.app_kill_until = now.saturating_add(APP_KILL_CONFIRM_MS);
                }
            }
            Action::Hot(Hot::Number(n)) => {
                enum Pick {
                    Group(usize),
                    App(AppEntry),
                }
                let pick = match self.bar_slots().get(n) {
                    Some(BarItem::Window(_, w)) => {
                        let w = (*w).clone();
                        self.toggle_window(&w, fx);
                        return;
                    }
                    Some(BarItem::Group { index, .. }) => Pick::Group(*index),
                    Some(BarItem::App(entry)) => Pick::App((*entry).clone()),
                    None => return,
                };
                match pick {
                    Pick::Group(index) => {
                        self.state.app_cycle = None;
                        let next = Open { monitor: mon, place: Place::Card(Card::Group(index)), held: true };
                        self.set_open(if self.open.as_ref() == Some(&next) { None } else { Some(next) }, fx);
                    }
                    Pick::App(entry) => match entry.windows.as_slice() {
                        [] => {
                            self.state.app_cycle = None;
                            fx.push(Effect::Launch(entry.id));
                        }
                        [w] => {
                            self.state.app_cycle = None;
                            self.toggle_window(w, fx);
                        }
                        windows => {
                            let wid = self.cycle_app_window(&entry.id, windows);
                            fx.push(Effect::Activate(wid));
                        }
                    },
                }
            }
            Action::WindowClick(wid) => {
                self.state.app_cycle = None;
                self.set_open(None, fx);
                fx.push(Effect::Activate(wid));
            }
            Action::WindowClose(wid) => {
                fx.push(Effect::CloseWindow(wid));
            }
            Action::Hot(Hot::Control) => {
                let open = matches!(self.open, Some(Open { place: Place::Card(Card::Control(_)), .. }));
                let next = (!open).then_some(Open {
                    monitor: mon,
                    place: Place::Card(Card::Control(ControlPage::Main)),
                    held: true,
                });
                self.set_open(next, fx);
            }
            Action::Hot(Hot::Tray) => {
                if matches!(self.open, Some(Open { place: Place::Card(Card::Tray), .. })) {
                    return self.set_open(None, fx);
                }
                self.set_open(Some(Open { monitor: mon, place: Place::Card(Card::Tray), held: true }), fx);
                self.tray_picked = (!self.tray_hidden.is_empty()).then_some(0);
            }
            Action::Hot(key @ (Hot::Clips | Hot::Notices | Hot::Quick)) => {
                let place = match key {
                    Hot::Clips => Place::Panel(Page::Clips),
                    Hot::Notices => Place::Panel(Page::Notices),
                    _ => Place::Menu(Menu::Windows),
                };
                // Bấm lần nữa thì đóng, dù chuột đã sang màn hình khác.
                let shown = self.open.as_ref().is_some_and(|o| o.place == place && o.held);
                self.state.hover_close = None;
                let page = match &place {
                    Place::Panel(p) if !shown => Some(*p),
                    _ => None,
                };
                self.set_open((!shown).then_some(Open { monitor: mon, place, held: true }), fx);
                self.direct = page;
            }
            Action::Hot(Hot::NewWindow(n)) => {
                match self.bar_slots().get(n) {
                    Some(BarItem::App(a) | BarItem::Window(a, _)) => {
                        let id = a.id.clone();
                        self.on_action(now, mon, Action::AppNew(id), fx);
                    }
                    // Nhóm không có một app để mở thêm: bung hàng của nhóm như `Win+số`.
                    Some(BarItem::Group { .. }) => self.on_action(now, mon, Action::Hot(Hot::Number(n)), fx),
                    None => {}
                }
            }
            Action::Hot(Hot::VolumeUp) => {
                let next = self.volume.level.saturating_add(2).min(100);
                let unmute = self.volume.muted;
                self.volume = Volume { level: next, muted: false };
                self.state.has_volume = true;
                fx.push(Effect::SetVolume(next));
                if unmute {
                    fx.push(Effect::Set(Set::Mute(false)));
                }
                if !self.panel_open() && !self.pill_hidden() {
                    self.state.pill.show_volume(now, self.volume);
                }
            }
            Action::Hot(Hot::VolumeDown) => {
                let next = self.volume.level.saturating_sub(2);
                self.volume.level = next;
                self.state.has_volume = true;
                fx.push(Effect::SetVolume(next));
                if !self.panel_open() && !self.pill_hidden() {
                    self.state.pill.show_volume(now, self.volume);
                }
            }
            Action::Hot(Hot::VolumeMute) => {
                let muted = !self.volume.muted;
                self.volume.muted = muted;
                self.state.has_volume = true;
                fx.push(Effect::Set(Set::Mute(muted)));
                if !self.panel_open() && !self.pill_hidden() {
                    self.state.pill.show_volume(now, self.volume);
                }
            }
            Action::Hot(Hot::Chat) => {
                if self.config.chat.enabled {
                    self.on_action(now, mon, Action::Toggle(Place::Chat), fx)
                }
            }
            Action::Chat(a) => {
                if self.config.chat.enabled {
                    self.chat.act(a, fx)
                }
            }
            Action::Hot(Hot::Snap) => {
                self.set_open(None, fx);
                fx.push(Effect::Snap(crate::snap::Ask::Start));
            }
            Action::Hot(Hot::TaskManager) => {
                self.taskmgr_open(mon, None, fx);
            }
            Action::StartButton
            | Action::Hot(Hot::Win | Hot::Search)
            | Action::StartType(_)
            | Action::StartNav(_)
            | Action::StartGo(_)
            | Action::StartLetter(_)
            | Action::StartPick(_)
            | Action::StartRun(_)
            | Action::StartMenu(_)
            | Action::StartPin(..)
            | Action::StartHide(..)
            | Action::StartMove(..)
            | Action::AppOpen(_)
            | Action::AppVerb(..)
            | Action::RepoOpen(..)
            | Action::FileOpen(_)
            | Action::FileReveal(_) => self.start_do(mon, action, fx),
            Action::Hot(key) => self.switch_key(mon, key, fx),
            Action::SwitchHover(id) => {
                if let Some(s) = &mut self.switch {
                    s.hover = id;
                }
            }
            Action::SwitchDesktop => self.switch_desktop(fx),
            Action::SwitchClick(id) => self.switch_click(id, fx),
            Action::PortOpen(_)
            | Action::PortKill(_)
            | Action::ContainerRun(..)
            | Action::Url(_)
            | Action::Copy(_)
            | Action::ClipCopy(_)
            | Action::ClipDrop(_)
            | Action::ClipClear
            | Action::Clip(_)
            | Action::WallSet(_)
            | Action::WallRandom
            | Action::WallUndo
            | Action::WallPick
            | Action::Hook(..)
            | Action::GitHubLogin => self.coding_action(now, mon, action, fx),
            Action::Sweep(d) => self.sweep_do(d, fx),
            Action::Sort(d) => self.sort_do(mon, d, fx),
            Action::Widget(crate::widget::Do::Time(crate::widget::time::Do::Billing(crate::widget::billing::Do::Edit(Some(id))))) => self.edit_plan(mon, id, fx),
            Action::Widget(what) => self.widget_do(now, what, fx),
            Action::Settings(what) => self.settings_do(mon, what, fx),
            Action::ShelfDrag(_)
            | Action::ShelfDrop(_)
            | Action::ShelfOpen(_)
            | Action::ShelfReveal(_)
            | Action::ShelfRemove(_)
            | Action::ShelfClear
            | Action::ShelfMenu(_) => self.shelf_action(now, action, fx),
            Action::Layout(what) => self.layout_do(now, mon, what, fx),
            Action::Snap(crate::snap::Do::Reopen(path)) => {
                self.set_open(None, fx);
                fx.push(Effect::Snap(crate::snap::Ask::Reopen(path)));
            }
            Action::Set(_) | Action::Awake(_) | Action::Sys(_) => self.control_do(mon, action, fx),
            Action::Bt(what) => self.bt_do(now, what, fx),
            Action::Wifi(what) => self.wifi_do(what, fx),
            Action::StatusClick => {
                self.on_action(now, mon, Action::Toggle(Place::Card(Card::Control(ControlPage::Main))), fx);
            }
            Action::NextKeyboard => fx.push(Effect::NextKeyboard),
            Action::Scroll(steps) => self.scroll_volume(now, steps.saturating_mul(2), fx),
            Action::BarWheel(id, steps, ctrl, shift) => {
                if !self.config.bar.wheel || steps == 0 { return; }
                let delta = steps.saturating_mul(if shift { 1 } else { 2 });
                if ctrl {
                    fx.push(Effect::WheelLight(mon, delta));
                } else if let Some(app) = self.apps.iter().find(|a| Some(&a.id) == id.as_ref() && !a.windows.is_empty()) {
                    fx.push(Effect::WheelApp(app.name.clone(), app.windows.iter().map(|w| w.id).collect(), delta));
                } else {
                    self.scroll_volume(now, delta, fx);
                }
            }
            Action::TrayClick(id, click, rect) => {
                match click {
                    TrayClick::HoverIn => self.tray_over = Some(id),
                    TrayClick::HoverOut if self.tray_over == Some(id) => self.tray_over = None,
                    _ => {}
                }
                fx.push(Effect::TrayClick(id, click, rect));
            }
            Action::TrayNav(nav) => self.on_tray_nav(nav, fx),
            Action::TrayKill(id) => self.on_tray_kill(now, id, fx),
            Action::TrayHide(key, hide) => {
                let hidden = &mut self.config.tray.hidden;
                hidden.retain(|v| v != &key);
                if hide && !key.is_empty() { hidden.push(key); }
                fx.push(Effect::EditConfig(Edit::Put("tray".into(), "hidden".into(), crate::config::Value::List(hidden.clone()))));
                self.rebuild_tray();
                if hide { self.set_open(None, fx); }
            }
            Action::TrayDrop { id, pinned, before } => {
                self.on_tray_drop(id, pinned, before, fx);
            }
            Action::AppMedia(id, key) => {
                if let Some((id, _)) = self.media_session(&id) {
                    fx.push(Effect::AppMedia(id.clone(), key));
                }
            }
            Action::Media(key) => {
                fx.push(Effect::Media(key));
            }
            Action::Lyric(action) => self.lyric_action(action, fx),
            Action::Seek(to) => {
                self.lyrics.follow();
                if let Some(m) = self.media.as_mut().filter(|m| m.can_seek && m.length > 0) {
                    m.position = m.length * Ms::from(to.min(1_000)) / 1_000;
                    m.at = now;
                    self.state.seek_send = Some(now.saturating_add(SEEK_DELAY_MS));
                    // Kéo lố ra ngoài bảng thì bảng vẫn mở chừng nào còn đang kéo.
                    if let Some(at) = &mut self.state.hover_close {
                        *at = now.saturating_add(HOVER_CLOSE_MS);
                    }
                }
            }
            Action::SeekNear(near) => self.seek_near = near,
            Action::TreePage(root) => {
                self.trees.root = root;
                self.trees.rows.clear();
                self.tree_job(TreeJob::Read, fx);
            }
            Action::TreeAsk(path) => {
                self.trees.confirm = self
                    .trees
                    .rows
                    .iter()
                    .filter(|r| r.block.is_none() && path.as_ref().map_or(r.merged, |p| *p == r.path))
                    .cloned()
                    .collect();
            }
            Action::TreeCancel => self.trees.confirm.clear(),
            Action::TreeConfirm => {
                let rows = std::mem::take(&mut self.trees.confirm);
                if !rows.is_empty() {
                    self.tree_job(TreeJob::Remove(rows), fx);
                }
            }
            Action::TreeCreate(name) => self.tree_job(TreeJob::Create(name), fx),
            Action::AgentClick(id) => {
                self.set_open(None, fx);
                fx.push(Effect::OpenAgent(id));
            }
            Action::NoticeSelect(i) => {
                if let Some(id) = self.reply_id()
                    && let Some(field) = self.notices.iter().find(|n| n.id == id).and_then(|n| n.toast.inputs.get(i))
                    && let Some(value) = self.reply_values.get_mut(i) && !field.choices.is_empty() {
                    let next = field.choices.iter().position(|(v,_)| v == value).unwrap_or(0) + 1;
                    value.clone_from(&field.choices[next % field.choices.len()].0);
                    if let Some(o) = &mut self.open { o.held = true; }
                }
            }
            Action::NoticeEdit(i, text, submit) => {
                let Some(id) = self.reply_id() else { return };
                let Some(value) = self.reply_values.get_mut(i) else { return };
                *value = text;
                if let Some(o) = &mut self.open { o.held = true; }
                self.state.hover_close = None;
                if submit && let Some(n) = self.notices.iter().find(|n| n.id == id) {
                    let buttons = &n.toast.buttons;
                    let index = buttons.iter().position(|b| b.input.as_ref() == Some(&n.toast.inputs[i].id))
                        .or_else(|| (buttons.len()==1 && matches!(buttons[0].target, Activation::Callback{..})).then_some(0));
                    if let Some(index) = index { self.on_action(now, mon, Action::NoticeButton(id,index),fx); }
                }
            }
            Action::NoticeButton(id,index) => {
                if self.sending.is_some() { return; }
                let Some(n) = self.notices.iter().find(|n| n.id == id) else { return };
                let Some(b) = n.toast.buttons.get(index) else { return };
                if b.target == Activation::Dismiss {
                    self.on_action(now,mon,Action::NoticeClose(id),fx);
                    return;
                }
                let needs_input = b.input.is_some() || !n.toast.buttons.iter().any(|other| other.input.is_some());
                if needs_input && !n.toast.inputs.is_empty() && matches!(b.target, Activation::Callback{..}) && self.reply_id()!=Some(id) {
                    self.set_open(Some(Open { monitor: mon, place: Place::Panel(Page::Reply(id)), held: true }),fx);
                    return;
                }
                let values = if needs_input && self.reply_id()==Some(id) { self.reply_values.clone() } else { Vec::new() };
                if values.iter().any(|s| s.len()>8192 || s.contains('\0')) ||
                    n.toast.inputs.iter().zip(&values).any(|(f,v)| (b.input.as_ref()==Some(&f.id) ||
                        (n.toast.buttons.len()==1 && f.choices.is_empty())) && v.trim().is_empty()) {
                    self.state.pill.show_said(now,crate::t!("Kiểm tra nội dung","Check your reply").into(),ERROR_MS);
                    return;
                }
                self.sending = Some(id);
                fx.push(Effect::InvokeNotice(Box::new(n.clone()),index,values));
            }
            Action::NoticeClick(id) => {
                self.state.pill.retain_notices(|n| n.id != id);
                self.notices.retain(|n| n.id != id);
                self.set_open(None, fx);
                fx.push(Effect::OpenNotice(id));
            }
            Action::NoticeClose(id) => {
                self.state.pill.retain_notices(|n| n.id != id);
                if self.reply_id() == Some(id) { self.set_open(None, fx); }
                self.notices.retain(|n| n.id != id);
                fx.push(Effect::CloseNotice(Some(id)));
            }
            Action::NoticesRead => {
                self.saved.notices_read = self.notices.iter().map(|n| n.at).max().unwrap_or_default();
                fx.push(Effect::Save(Box::new(self.saved.clone())));
            }
            Action::NoticesClear => {
                self.state.pill.retain_notices(|_| false);
                self.notices.clear();
                fx.push(Effect::CloseNotice(None));
            }
            Action::FocusTodo(id) => {
                let Some(todo) = self.saved.todos.iter().find(|t| t.id == id) else {
                    return;
                };
                let task = (id, todo.text.clone());
                self.on_action(now, mon, Action::StartTimer(TimerKind::Focus, 25), fx);
                if let Some(session) = &mut self.focus {
                    session.task = Some(task);
                }
                self.on_action(now, mon, Action::Open(Place::Panel(Page::Focus)), fx);
            }
            Action::FocusAnswer(done) => {
                if let Some(task) = self.focus_question.take()
                    && done
                    && let Some(todo) = self.saved.todos.iter_mut().find(|t| t.id == task.0 && t.text == task.1)
                {
                    todo.done = true;
                    fx.push(Effect::Save(Box::new(self.saved.clone())));
                }
                if matches!(self.pill, Pill::TimeUp(TimerKind::Focus)) {
                    self.state.pill.take_active();
                }
            }
            Action::FocusGoal => {
                self.saved.focus.get_or_insert_default().next_goal();
                fx.push(Effect::Save(Box::new(self.saved.clone())));
            }
            Action::FocusBreaks => {
                let f = self.saved.focus.get_or_insert_default();
                f.breaks = !f.breaks;
                fx.push(Effect::Save(Box::new(self.saved.clone())));
            }
            Action::ForgetFocus => {
                if let Some(f) = &mut self.saved.focus {
                    f.history.clear();
                }
                fx.push(Effect::Save(Box::new(self.saved.clone())));
            }
            Action::FocusSite(input) => {
                let Some(site) = crate::focus::domain(&input) else {
                    return;
                };
                let sites = &mut self.saved.focus.get_or_insert_default().sites;
                if sites.contains(&site) {
                    sites.retain(|s| s != &site);
                } else {
                    sites.push(site);
                }
                fx.push(Effect::Save(Box::new(self.saved.clone())));
            }
            Action::FocusApp(id, name) => {
                let apps = &mut self.saved.focus.get_or_insert_default().apps;
                if apps.iter().any(|a| a.0 == id) {
                    apps.retain(|a| a.0 != id);
                } else if !crate::focus::protected(&id) {
                    apps.push((id, name));
                }
                fx.push(Effect::Save(Box::new(self.saved.clone())));
            }
            Action::FocusResume(allow) => {
                if let Some(s) = &mut self.focus
                    && let Some((key, w, _)) = s.blocked.take()
                {
                    self.state.pill.clear_said();
                    if allow {
                        s.allow(key, now);
                        fx.push(Effect::Activate(w));
                    }
                }
            }
            Action::StartTimer(kind, minutes) => {
                if minutes == 0 {
                    return;
                }
                self.record_focus(now, false);
                self.focus_question = None;
                if kind == TimerKind::Focus {
                    self.focus = Some(Box::new(crate::focus::Session {
                        at: now,
                        start: self.unix(),
                        day: crate::focus::day(&self.clock),
                        ..Default::default()
                    }));
                }
                let total = minutes.saturating_mul(60);
                let ends_at = self.unix()
                    + total as Unix
                    + i64::from(
                        kind == TimerKind::Focus && !now.saturating_sub(self.clock_at).is_multiple_of(1000),
                    );
                self.saved.timer = Some(Timer { kind, ends_at, total });
                self.state.timer_restored = false;
                if kind == TimerKind::Focus {
                    self.state.pill.drop_focus_filtered();
                    self.focus_front(fx);
                }
                fx.push(Effect::Save(Box::new(self.saved.clone())));
            }
            Action::NameShot(path) => {
                if self.snap_history.iter().any(|item|item.path==path){
                    fx.push(Effect::Snap(crate::snap::Ask::Rename(path,None)));
                }
            }
            Action::UndoShot => {
                if let Some(pair)=&self.undo_shot{
                    fx.push(Effect::Snap(crate::snap::Ask::Rename(pair.0.clone(),Some(pair.1.clone()))));
                }
            }
            Action::Image(src) => {
                self.image=Some(Box::new(src));
                self.set_open(Some(Open{monitor:mon,place:Place::Panel(Page::Image),held:true}),fx);
            }
            Action::Resize(preset) => {
                if let Some(src)=self.image.take(){
                    self.set_open(None,fx);
                    fx.push(Effect::Resize(*src,preset));
                }
            }
            Action::Prompt => {
                self.set_open(None,fx);
                fx.push(Effect::Prompt);
            }
            Action::StopTimer => {
                self.record_focus(now, false);
                if self.saved.timer.take().is_some() {
                    self.state.timer_restored = false;
                    fx.push(Effect::Save(Box::new(self.saved.clone())));
                }
            }
            Action::TodoAdd(text) => self.add_todo(&text, fx),
            Action::TodoToggle(id) => {
                if let Some(t) = self.saved.todos.iter_mut().find(|t| t.id == id) {
                    t.done = !t.done;
                    fx.push(Effect::Save(Box::new(self.saved.clone())));
                }
            }
            Action::TodoRemove(id) => {
                let before = self.saved.todos.len();
                self.saved.todos.retain(|t| t.id != id);
                if self.saved.todos.len() != before {
                    fx.push(Effect::Save(Box::new(self.saved.clone())));
                }
            }
            Action::ZoneToggle(zone) => {
                let num = zone as u8;
                if self.config.ram.zones.contains(&num) {
                    self.config.ram.zones.retain(|&z| z != num);
                } else {
                    self.config.ram.zones.push(num);
                    self.config.ram.zones.sort_unstable();
                }
                fx.push(Effect::EditConfig(Edit::CleanZones(self.config.ram.zones.clone())));
            }
            Action::AutoClean(on) => {
                self.config.ram.auto = on;
                fx.push(Effect::EditConfig(Edit::AutoClean(on)));
            }
            Action::Clean => {
                if self.cleaning == CleanState::Running {
                    return;
                }
                let zones = self.config.ram.zones();
                if zones.is_empty() {
                    return;
                }
                self.cleaning = CleanState::Running;
                self.state.clean_done_until = None;
                self.state.last_clean_ms = Some(now);
                fx.push(Effect::Clean(zones));
            }
            Action::Procs(what) => {
                if machine_tab(&self.open) == Some(Tab::Procs) {
                    let home = self.home_dir.clone();
                    self.procs.on_do(now, &home, what, fx);
                }
            }
            Action::TaskMgr(what) => self.taskmgr_do(now, mon, what, fx),
            Action::OpenLicenses => fx.push(Effect::OpenLicenses),
            Action::CheckUpdate => fx.push(Effect::CheckUpdate),
            Action::InstallUpdate => fx.push(Effect::InstallUpdate),
            Action::OpenConfig => {
                self.set_open(None, fx);
                fx.push(Effect::OpenConfig);
            }
            Action::ShowTaskbar => {
                self.set_open(None, fx);
                fx.push(Effect::ShowTaskbar);
            }
            Action::Autostart(on) => {
                self.autostart = on;
                if matches!(self.open, Some(Open { place: Place::Menu(_), .. })) {
                    self.set_open(None, fx);
                }
                fx.push(Effect::SetAutostart(on));
            }
            Action::Term(_) => {}, // Trao cho cửa sổ terminal trong shell.
            Action::Quit => {
                self.code_save(fx);
                fx.push(Effect::Quit);
            }
        }
    }

    pub(crate) fn add_todo(&mut self, text: &str, fx: &mut Vec<Effect>) {
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        let id = self.saved.todos.iter().map(|t| t.id).max().unwrap_or(0).saturating_add(1);
        self.saved.todos.push(Todo { id, text: text.into(), done: false });
        self.new_todo = Some(id);
        fx.push(Effect::Save(Box::new(self.saved.clone())));
    }

    /// Khoá máy thì thôi đọc số chi tiết của thẻ đang mở, mở máy lại thì đọc tiếp.
    fn watch_detail(&self, fx: &mut Vec<Effect>) {
        match machine_tab(&self.open) {
            Some(Tab::Procs) => fx.push(Effect::Procs(crate::procs::Ask::Watch(!self.away))),
            Some(tab) => fx.push(Effect::WatchDetail((!self.away).then_some(tab))),
            None => {}
        }
        if self.taskmgr.is_some() {
            self.taskmgr_watch_sync(fx);
        }
    }

    fn reply_id(&self) -> Option<u32> {
        match self.open { Some(Open { place: Place::Panel(Page::Reply(id)), .. }) => Some(id), _ => None }
    }

    pub(crate) fn set_open(&mut self, next: Option<Open>, fx: &mut Vec<Effect>) {
        if !matches!(next,Some(Open{place:Place::Panel(Page::Image),..})){ self.image=None; }
        self.new_todo = None;
        self.direct = None;
        let old_tab = machine_tab(&self.open);
        let new_tab = machine_tab(&next);
        if old_tab != new_tab {
            let old_detail = old_tab.filter(|t| *t != Tab::Procs);
            let new_detail = new_tab.filter(|t| *t != Tab::Procs);
            if old_detail != new_detail {
                self.detail = None;
                fx.push(Effect::WatchDetail(new_detail.filter(|_| !self.away)));
            }
            let was_procs = old_tab == Some(Tab::Procs);
            let now_procs = new_tab == Some(Tab::Procs);
            if was_procs != now_procs {
                if !now_procs {
                    self.procs.clear_snapshot();
                }
                fx.push(Effect::Procs(crate::procs::Ask::Watch(now_procs && !self.away)));
            }
        }

        let was_quota = is_quota_open(&self.open);
        let now_quota = is_quota_open(&next);
        if !was_quota && now_quota {
            self.request_quota(self.now, Why::CardOpened, fx);
        }

        if matches!(next, Some(Open { place: Place::Panel(_), .. })) {
            self.state.pill.clear_volume();
        }

        let was_shelf = matches!(self.open, Some(Open { place: Place::Panel(Page::Shelf), .. }));
        let now_shelf = matches!(next, Some(Open { place: Place::Panel(Page::Shelf), .. }));
        if !was_shelf && now_shelf {
            fx.push(Effect::ShelfRefresh);
        }
        if was_shelf && !now_shelf {
            self.shelf_menu = None;
        }

        let was_sort = matches!(self.open, Some(Open { place: Place::Panel(Page::Sort), .. }));
        let now_sort = matches!(next, Some(Open { place: Place::Panel(Page::Sort), .. }));
        if !was_sort && now_sort {
            self.sort.just_done = None;
            self.sort.scroll_top = 0;
            self.sort.file_menu = None;
            if !self.sort.busy {
                self.sort_scan(fx);
            }
            self.sort_count(fx);
        }
        if was_sort && !now_sort {
            self.sort.file_menu = None;
        }

        let was_snap = matches!(self.open, Some(Open { place: Place::Card(Card::Widget("screenshot")), .. }));
        let now_snap = matches!(next, Some(Open { place: Place::Card(Card::Widget("screenshot")), .. }));
        if !was_snap && now_snap {
            fx.push(Effect::Snap(crate::snap::Ask::LoadHistory));
        }

        let old_app_menu = app_menu_id(&self.open).map(str::to_string);
        let new_app_menu = app_menu_id(&next).map(str::to_string);
        if old_app_menu != new_app_menu {
            self.menu_hung.clear();
            self.app_kill_confirm = None;
            if let Some(id) = new_app_menu {
                self.menu_no_kill = is_protected_app_id(&id);
                let wins = self.app_window_ids(&id);
                if !wins.is_empty() && !self.away {
                    fx.push(Effect::InspectAppMenu(id, wins));
                    self.state.app_menu_poll = Some(self.now.saturating_add(APP_MENU_POLL_MS));
                } else {
                    self.state.app_menu_poll = None;
                }
            } else {
                self.menu_no_kill = false;
                self.state.app_menu_poll = None;
            }
        }

        self.dock_forget();
        if self.open != next {
            self.group_preview = None;
            self.group_rename = None;
        }
        if !matches!(next, Some(Open { place: Place::Card(Card::Tray), .. })) {
            (self.tray_picked, self.tray_over) = (None, None);
        }
        if !matches!(next, Some(Open { place: Place::Menu(Menu::Tray(_)), .. })) {
            self.tray_kill_confirm = None;
            self.state.tray_kill_until = None;
        }
        self.back = page_rank(&next) < page_rank(&self.open);
        let old_reply = self.reply_id();
        let before = std::mem::replace(&mut self.open, next);
        if let Some(id) = self.reply_id() {
            self.direct = Some(Page::Reply(id));
        }
        if old_reply != self.reply_id() {
            self.reply_values.clear();
            if old_reply.is_some() && self.state.pill_hovered.is_none() {
                self.state.pill.resume_active(self.now);
            }
            if let Some(id) = self.reply_id() {
                if matches!(&self.pill, Pill::Notice(n) if n.id == id) {
                    self.state.pill.pause_active(self.now);
                }
                if let Some(n) = self.notices.iter().find(|n| n.id == id) {
                    self.reply_values.extend(n.toast.inputs.iter().map(|f| f.initial.clone()));
                }
            }
        }
        self.start_moved(before.as_ref(), fx);
        self.control_moved(before.as_ref(), fx);
    }

    fn request_quota(&mut self, now: Ms, why: Why, fx: &mut Vec<Effect>) {
        // Người dùng tự mở thẻ thì vẫn hỏi, dù màn hình kia đang có phim toàn màn hình.
        if self.away || (self.any_fullscreen() && why != Why::CardOpened) {
            return;
        }
        self.state.idle_quota_at = now.saturating_add(IDLE_QUOTA_MS);
        let effect = Effect::RefreshQuota(why);
        if !fx.contains(&effect) {
            fx.push(effect);
        }
    }

    /// Đang ở trước thì thu nhỏ, không thì đưa lên trước. Bấm lại quá nhanh thì đảo lệnh vừa gửi, vì danh sách
    /// cửa sổ lúc đó còn là của trước cú bấm.
    fn toggle_window(&mut self, w: &AppWindow, fx: &mut Vec<Effect>) {
        const SETTLE_MS: Ms = 1_000;
        let front = match self.state.toggled {
            Some((id, front, at)) if id == w.id && self.now < at + SETTLE_MS => front,
            _ => w.active && !w.minimized,
        };
        self.state.toggled = Some((w.id, !front, self.now));
        fx.push(if front { Effect::Minimize(w.id) } else { Effect::Activate(w.id) });
    }

    fn on_apps(&mut self, list: Vec<AppEntry>, fx: &mut Vec<Effect>) {
        // App đã đóng chỉ còn cần tên và ảnh ở hàng ghim, nhóm hoặc Cài đặt.
        let c = &self.config.apps;
        self.state.known_apps.retain(|id, _| {
            c.pinned.as_ref().is_some_and(|pins| pins.contains(id))
                || c.groups.iter().any(|group| group.apps.contains(id))
                || c.hidden.contains(id)
                || c.icons.contains_key(id)
        });
        for entry in &list {
            self.state.known_apps.insert(entry.id.clone(), (entry.name.clone(), entry.icon.clone()));
        }
        self.state.raw_apps = list;
        self.rebuild_apps();

        if let Some(cycle) = &self.state.app_cycle {
            let other_active = self.apps.iter().any(|a| a.id != cycle.app_id && a.windows.iter().any(|w| w.active));
            let still_multi = self.apps.iter().any(|a| a.id == cycle.app_id && a.windows.len() > 1);
            if other_active || !still_multi {
                self.state.app_cycle = None;
            }
        }

        let close_windows = match &self.open {
            // Id rỗng là danh sách app không đủ chỗ trên thanh.
            Some(Open { place: Place::Card(Card::Windows(id)), held, .. }) if !id.is_empty() => {
                !self.apps.iter().any(|a| a.id == *id && a.windows.len() > usize::from(*held))
            }
            _ => false,
        };
        if close_windows {
            self.set_open(None, fx);
        }
        if let Some(id) = &self.group_preview
            && !self.apps.iter().any(|a| a.id == *id && !a.windows.is_empty())
        {
            self.group_preview = None;
        }
        self.sync_open_group(fx);
        if let Some(id) = &self.app_kill_confirm
            && self.app_window_ids(id).is_empty()
        {
            self.app_kill_confirm = None;
        }
        if let Some(id) = app_menu_id(&self.open).map(str::to_string) {
            let live = self.app_window_ids(&id);
            self.menu_hung.retain(|w| live.contains(w));
            if live.is_empty() {
                self.state.app_menu_poll = None;
            }
        }
        self.switch_sync();
    }

    /// App này đang bị ẩn khỏi thanh.
    pub fn is_app_hidden(&self, id: &str) -> bool {
        self.config.apps.hidden.iter().any(|x| x == id)
    }

    /// Các ô trên thanh sau khi lọc theo màn hình.
    pub fn slots_on(&self, monitor: MonitorId) -> Vec<BarItem<'_>> {
        let mut items = self.bar_slots();
        if self.config.bar.apps_per_screen {
            let here = |a: &AppEntry| a.windows.is_empty() || a.windows.iter().any(|w| w.monitor == monitor);
            items.retain_mut(|item| match item {
                BarItem::App(a) => here(a),
                BarItem::Window(_, w) => w.monitor == monitor,
                BarItem::Group { apps, .. } => {
                    apps.retain(|a| here(a));
                    !apps.is_empty()
                }
            });
        }
        items
    }

    pub fn monitor_key(&self, i: usize) -> &str {
        self.monitor_keys.get(i).map_or("", String::as_str)
    }

    pub fn bar_enabled(&self, i: usize) -> bool {
        self.config.bar.enabled_for(i, self.monitor_key(i))
    }

    pub fn cluster_enabled(&self, i: usize, id: &str) -> bool {
        let key = self.monitor_key(i);
        self.config.bar.cluster_on(i, id) && !self.config.bar.hidden_clusters.iter().any(|s|
            !key.is_empty() && s.split_once(':') == Some((key, id)))
    }

    pub fn first_bar(&self) -> usize {
        (0..self.monitors.len()).find(|&i| self.bar_enabled(i)).unwrap_or(0)
    }

    pub fn has_bar(&self, i: usize) -> bool {
        self.bar_enabled(i) || (i == 0 && self.first_bar() == 0)
    }

    pub fn pill_visible_on(&self, monitor: MonitorId) -> bool {
        !matches!(self.pill, Pill::Notice(_) | Pill::Code { .. }) || self.notice_on(monitor)
    }

    pub fn notice_on(&self, monitor: MonitorId) -> bool {
        use crate::config::NoticeScreen;
        match self.config.bar.notices_on {
            NoticeScreen::All => true,
            NoticeScreen::Main => monitor == self.first_bar(),
            NoticeScreen::Active => self.apps.iter().flat_map(|a| &a.windows)
                .find(|w| w.active && self.bar_enabled(w.monitor)).map_or_else(|| self.first_bar(), |w| w.monitor) == monitor,
        }
    }

    /// Tách ô theo cửa sổ sau khi đã sắp xếp và giữ nguyên các nhóm do người dùng tạo.
    pub fn bar_slots(&self) -> Vec<BarItem<'_>> {
        let items = self.bar_items();
        if !self.config.dock.split_windows { return items; }
        let mut slots = Vec::new();
        for item in items {
            match item {
                BarItem::App(a) if !a.windows.is_empty() => {
                    slots.extend(a.windows.iter().map(|w| BarItem::Window(a, w)));
                }
                _ => slots.push(item),
            }
        }
        slots
    }

    /// Các app hiện trên thanh (đã lọc app ẩn), chưa gộp nhóm.
    #[cfg(test)]
    fn bar_apps(&self) -> Vec<&AppEntry> {
        self.apps.iter().filter(|a| !self.is_app_hidden(&a.id)).collect()
    }

    /// Các ô trên thanh (app lẻ và nhóm, đã lọc app ẩn), theo đúng thứ tự hiển thị và `Win+1..9`.
    pub fn bar_items(&self) -> Vec<BarItem<'_>> {
        let mut claimed = std::collections::HashSet::new();
        for g in &self.config.apps.groups {
            for id in &g.apps {
                claimed.insert(id.as_str());
            }
        }
        let mut candidates: Vec<(String, Option<String>, BarItem<'_>)> = Vec::new();
        let mut emitted = vec![false; self.config.apps.groups.len()];

        for entry in &self.apps {
            if let Some(idx) = self.group_of(&entry.id) {
                if !emitted[idx] {
                    emitted[idx] = true;
                    let apps = self.group_apps(idx);
                    let key = crate::config::group_key(idx);
                    match apps.len() {
                        0 => {}
                        1 => candidates.push((key, Some(apps[0].id.clone()), BarItem::App(apps[0]))),
                        _ => candidates.push((
                            key,
                            None,
                            BarItem::Group { index: idx, name: &self.config.apps.groups[idx].name, apps },
                        )),
                    }
                }
                continue;
            }
            if !self.is_app_hidden(&entry.id) && !claimed.contains(entry.id.as_str()) {
                candidates.push((entry.id.clone(), None, BarItem::App(entry)));
            }
        }

        if self.config.apps.order.is_empty() {
            return candidates.into_iter().map(|(_, _, item)| item).collect();
        }
        let mut out = Vec::with_capacity(candidates.len());
        let mut placed = vec![false; candidates.len()];
        for tok in &self.config.apps.order {
            if let Some(pos) = candidates.iter().enumerate().position(|(i, (k, alt, _))| {
                !placed[i] && (k == tok || alt.as_deref() == Some(tok.as_str()))
            }) {
                placed[pos] = true;
                out.push(candidates[pos].2.clone());
            }
        }
        for (i, (_, _, item)) in candidates.into_iter().enumerate() {
            if !placed[i] {
                out.push(item);
            }
        }
        out
    }

    /// Các app hiện được của nhóm `index` (đã lọc app ẩn và app gỡ cài đặt).
    pub fn group_apps(&self, index: usize) -> Vec<&AppEntry> {
        let Some(g) = self.config.apps.groups.get(index) else {
            return Vec::new();
        };
        g.apps
            .iter()
            .filter(|id| !self.is_app_hidden(id) && self.is_app_present(id))
            .filter_map(|id| self.apps.iter().find(|a| a.id == *id))
            .collect()
    }

    /// Chỉ mục nhóm chứa `app_id`, nếu có.
    pub fn group_of(&self, app_id: &str) -> Option<usize> {
        self.config.apps.groups.iter().position(|g| g.apps.iter().any(|x| x == app_id))
    }

    /// App còn tồn tại trên máy: đang mở, chưa nhận danh sách cài đặt, hoặc nằm trong `Event::Installed`.
    pub fn is_app_present(&self, id: &str) -> bool {
        self.state.raw_apps.iter().any(|a| a.id == id && !a.windows.is_empty())
            || self.start.apps.is_empty()
            || self.start.apps.iter().any(|a| a.id == id)
    }

    fn sync_open_group(&mut self, fx: &mut Vec<Effect>) {
        if matches!(
            self.open,
            Some(Open { place: Place::Card(Card::Group(i)) | Place::Menu(Menu::Group(i)), .. })
                if self.group_apps(i).len() < 2
        ) {
            self.set_open(None, fx);
        }
    }

    fn seeded_bar_order(&self) -> Vec<String> {
        let mut order = self.config.apps.order.clone();
        for item in self.bar_items() {
            let key = item.slot_key();
            if !order.iter().any(|x| x == &key) {
                order.push(key);
            }
        }
        order
    }

    fn detach_from_stale_group(&mut self, app_id: &str) {
        let Some(idx) = self.group_of(app_id) else {
            return;
        };
        let gkey = crate::config::group_key(idx);
        self.config.apps.groups[idx].apps.retain(|x| x != app_id);
        if self.config.apps.groups[idx].apps.len() < 2 {
            let mut rep = self.config.apps.groups.remove(idx).apps;
            rep.push(app_id.to_string());
            if let Some(pos) = self.config.apps.order.iter().position(|x| x == &gkey) {
                self.config.apps.order.splice(pos..=pos, rep);
            }
            remap_order_after_remove(&mut self.config.apps.order, idx);
        }
    }

    fn merge_into_group(&mut self, dragged: &str, target: &str, fx: &mut Vec<Effect>) {
        if dragged == target || crate::config::parse_group_key(dragged).is_some() {
            return;
        }
        self.detach_from_stale_group(dragged);
        if let Some(idx) = crate::config::parse_group_key(target) {
            let mut order = self.seeded_bar_order();
            let Some(g) = self.config.apps.groups.get_mut(idx) else {
                return;
            };
            if !g.apps.iter().any(|x| x == dragged) {
                g.apps.push(dragged.to_string());
            }
            order.retain(|x| x != dragged);
            let gkey = crate::config::group_key(idx);
            if !order.iter().any(|x| x == &gkey) {
                order.push(gkey);
            }
            self.config.apps.order = order;
        } else {
            self.detach_from_stale_group(target);
            let mut order = self.seeded_bar_order();
            let new_idx = self.config.apps.groups.len();
            let gkey = crate::config::group_key(new_idx);
            self.config.apps.groups.push(crate::config::AppGroup {
                name: String::new(),
                apps: vec![target.to_string(), dragged.to_string()],
            });
            order.retain(|x| x != dragged);
            if let Some(pos) = order.iter().position(|x| x == target) {
                order[pos] = gkey;
            } else {
                order.push(gkey);
            }
            self.config.apps.order = order;
        }
        self.config.apps.sanitize_groups();
        self.rebuild_apps();
        fx.push(Effect::EditConfig(Edit::AppGroups {
            groups: self.config.apps.groups.clone(),
            order: self.config.apps.order.clone(),
        }));
    }

    fn open_all_in_group(&mut self, idx: usize, fx: &mut Vec<Effect>) {
        let apps: Vec<AppEntry> = self.group_apps(idx).into_iter().cloned().collect();
        if apps.is_empty() {
            return;
        }
        self.set_open(None, fx);
        for entry in apps {
            if let Some(w) = entry.windows.first() {
                fx.push(Effect::Activate(w.id));
            } else {
                fx.push(Effect::Launch(entry.id));
            }
        }
    }

    fn ungroup(&mut self, idx: usize, fx: &mut Vec<Effect>) {
        if idx >= self.config.apps.groups.len() {
            return;
        }
        let mut order = self.seeded_bar_order();
        let gkey = crate::config::group_key(idx);
        let apps = self.config.apps.groups.remove(idx).apps;
        if let Some(pos) = order.iter().position(|x| x == &gkey) {
            order.splice(pos..=pos, apps.iter().cloned());
        } else {
            order.extend(apps.iter().cloned());
        }
        remap_order_after_remove(&mut order, idx);
        for id in &apps {
            if !self.config.apps.pinned.iter().flatten().any(|p| p == id) {
                self.state.raw_apps.retain(|a| !(a.id == *id && a.windows.is_empty()));
            }
        }
        self.config.apps.order = order;
        self.config.apps.sanitize_groups();
        self.rebuild_apps();
        self.adjust_open_after_group_remove(idx, fx);
        fx.push(Effect::EditConfig(Edit::AppGroups {
            groups: self.config.apps.groups.clone(),
            order: self.config.apps.order.clone(),
        }));
    }

    fn remove_app_from_group(&mut self, idx: usize, app_id: &str, fx: &mut Vec<Effect>) {
        if idx >= self.config.apps.groups.len()
            || !self.config.apps.groups[idx].apps.iter().any(|x| x == app_id)
        {
            return;
        }
        let mut order = self.seeded_bar_order();
        let gkey = crate::config::group_key(idx);
        self.config.apps.groups[idx].apps.retain(|x| x != app_id);
        let remaining = self.config.apps.groups[idx].apps.len();

        if remaining >= 2 {
            if !order.iter().any(|x| x == app_id) {
                if let Some(pos) = order.iter().position(|x| x == &gkey) {
                    order.insert(pos + 1, app_id.to_string());
                } else {
                    order.push(app_id.to_string());
                }
            }
        } else {
            // Còn một app (hoặc rỗng) thì nhóm tự tan.
            let mut replacement = self.config.apps.groups.remove(idx).apps;
            replacement.push(app_id.to_string());
            if let Some(pos) = order.iter().position(|x| x == &gkey) {
                order.splice(pos..=pos, replacement);
            } else {
                order.extend(replacement);
            }
            remap_order_after_remove(&mut order, idx);
            self.adjust_open_after_group_remove(idx, fx);
        }

        if !self.config.apps.pinned.iter().flatten().any(|p| p == app_id) {
            self.state.raw_apps.retain(|a| !(a.id == app_id && a.windows.is_empty()));
        }
        self.config.apps.order = order;
        self.config.apps.sanitize_groups();
        self.rebuild_apps();
        self.sync_open_group(fx);
        fx.push(Effect::EditConfig(Edit::AppGroups {
            groups: self.config.apps.groups.clone(),
            order: self.config.apps.order.clone(),
        }));
    }

    fn adjust_open_after_group_remove(&mut self, removed_idx: usize, fx: &mut Vec<Effect>) {
        let next = match &self.open {
            Some(Open { place: Place::Card(Card::Group(i)) | Place::Menu(Menu::Group(i)), .. }) if *i == removed_idx => {
                Some(None)
            }
            Some(Open { monitor, place: Place::Card(Card::Group(i)), held }) if *i > removed_idx => {
                Some(Some(Open { monitor: *monitor, place: Place::Card(Card::Group(i - 1)), held: *held }))
            }
            Some(Open { monitor, place: Place::Menu(Menu::Group(i)), held }) if *i > removed_idx => {
                Some(Some(Open { monitor: *monitor, place: Place::Menu(Menu::Group(i - 1)), held: *held }))
            }
            _ => None,
        };
        if let Some(target) = next {
            self.set_open(target, fx);
        }
    }

    fn sort_group_app(&mut self, mon: MonitorId, carried: u64, step: Sorted, fx: &mut Vec<Effect>) {
        use crate::settings::code;
        if step == Sorted::Start {
            let Some(Open { place: Place::Card(Card::Group(idx)), .. }) = self.open else {
                return;
            };
            let Some(id) = self.group_apps(idx).into_iter().find(|a| code(&a.id) == carried).map(|a| a.id.clone()) else {
                return;
            };
            let Some(before) = self.config.apps.groups.get(idx).map(|g| g.apps.clone()) else {
                return;
            };
            self.group_sorting = Some(GroupSorting { group: idx, id, monitor: mon, away: false, before });
            self.group_preview = None;
            self.dock_forget();
            return;
        }
        let Some((idx, id)) = self.group_sorting.as_ref().map(|s| (s.group, s.id.clone())) else {
            return;
        };
        match step {
            Sorted::Start | Sorted::Over(_) => {}
            Sorted::Near(slot, after) => {
                let Some(g) = self.config.apps.groups.get_mut(idx) else {
                    return;
                };
                let Some(target) = g.apps.iter().find(|x| code(x) == slot).cloned() else {
                    return;
                };
                if target == id {
                    return;
                }
                if let Some(s) = self.group_sorting.as_mut() {
                    s.away = false;
                }
                g.apps.retain(|x| x != &id);
                if let Some(pos) = g.apps.iter().position(|x| x == &target) {
                    g.apps.insert(pos + usize::from(after), id);
                } else {
                    g.apps.push(id);
                }
            }
            Sorted::Away => {
                let Some(s) = self.group_sorting.as_mut() else {
                    return;
                };
                s.away = true;
                if let Some(g) = self.config.apps.groups.get_mut(idx) {
                    g.apps = s.before.clone();
                }
            }
            Sorted::Cancel => {
                if let Some(s) = self.group_sorting.take()
                    && let Some(g) = self.config.apps.groups.get_mut(s.group)
                {
                    g.apps = s.before;
                }
            }
            Sorted::Drop => {
                let Some(s) = self.group_sorting.take() else {
                    return;
                };
                if s.away {
                    self.remove_app_from_group(s.group, &s.id, fx);
                } else if self.config.apps.groups.get(s.group).is_some_and(|g| g.apps != s.before) {
                    fx.push(Effect::EditConfig(Edit::AppGroups {
                        groups: self.config.apps.groups.clone(),
                        order: self.config.apps.order.clone(),
                    }));
                }
            }
        }
    }

    /// Tên để hiện cho một mã app (dùng ở trang Cài đặt kể cả khi app đang đóng).
    pub fn app_display_name(&self, id: &str) -> String {
        if let Some(a) = self.apps.iter().find(|a| a.id == id) {
            return a.name.clone();
        }
        if let Some(a) = self.start.apps.iter().find(|a| a.id == id) {
            return a.name.clone();
        }
        if let Some((name, _)) = self.state.known_apps.get(id) {
            return name.clone();
        }
        fallback_app_name(id)
    }

    /// Icon hiện có của một mã app, ưu tiên icon riêng.
    pub fn app_icon(&self, id: &str) -> Option<&Pic> {
        self.custom_icons
            .get(id)
            .or_else(|| self.apps.iter().find(|a| a.id == id).and_then(|a| a.icon.as_ref()))
            .or_else(|| self.start.icons.get(id))
            .or_else(|| self.state.known_apps.get(id).and_then(|(_, i)| i.as_ref()))
    }

    fn app_window_ids(&self, id: &str) -> Vec<WindowId> {
        self.apps
            .iter()
            .find(|a| a.id == id)
            .map(|a| a.windows.iter().map(|w| w.id).collect())
            .unwrap_or_default()
    }

    fn sort_app(&mut self, now: Ms, mon: MonitorId, carried: u64, step: Sorted, fx: &mut Vec<Effect>) {
        const GROUP_HOLD_MS: Ms = 400;
        use crate::settings::code;
        if step == Sorted::Start {
            if self.state.raw_apps.is_empty() && !self.apps.is_empty() {
                self.state.raw_apps = self.apps.clone();
            }
            let visible: Vec<String> = self.bar_items().iter().map(BarItem::slot_key).collect();
            let Some(id) = visible.iter().find(|id| code(id) == carried).cloned() else { return };
            self.app_sorting = Some(AppSorting {
                id,
                monitor: mon,
                away: false,
                pending_merge: None,
                merge_target: None,
                before: self.config.apps.order.clone(),
                before_visible: visible,
            });
            self.dock = None;
            self.dock_forget();
            self.set_open(None, fx);
            return;
        }
        let Some(id) = self.app_sorting.as_ref().map(|s| s.id.clone()) else { return };
        match step {
            Sorted::Start => {}
            Sorted::Over(slot) => {
                if crate::config::parse_group_key(&id).is_some() {
                    return;
                }
                let visible: Vec<String> = self.bar_items().into_iter().map(|i| i.slot_key()).collect();
                let Some(target) = visible.iter().find(|x| code(x) == slot).cloned() else { return };
                let Some(sorting) = self.app_sorting.as_mut() else { return };
                if target == id {
                    sorting.pending_merge = None;
                    sorting.merge_target = None;
                    return;
                }
                sorting.away = false;
                if sorting.merge_target.as_deref() == Some(target.as_str()) {
                    return;
                }
                if sorting.pending_merge.as_ref().is_some_and(|(t, _)| t == &target) {
                    return;
                }
                sorting.merge_target = None;
                sorting.pending_merge = Some((target, now.saturating_add(GROUP_HOLD_MS)));
            }
            Sorted::Near(slot, after) => {
                let visible: Vec<String> = self.bar_items().into_iter().map(|i| i.slot_key()).collect();
                let Some(target) = visible.iter().find(|x| code(x) == slot).cloned() else { return };
                if let Some(sorting) = self.app_sorting.as_mut() {
                    sorting.pending_merge = None;
                    sorting.merge_target = None;
                    sorting.away = false;
                }
                if target == id {
                    return;
                }
                let mut order = self.config.apps.order.clone();
                for v in &visible {
                    if !order.iter().any(|x| x == v) {
                        order.push(v.clone());
                    }
                }
                order.retain(|x| x != &id);
                if let Some(pos) = order.iter().position(|x| x == &target) {
                    order.insert(pos + usize::from(after), id);
                } else {
                    order.push(id);
                }
                self.config.apps.order = order;
                self.rebuild_apps();
            }
            Sorted::Away => {
                let Some(sorting) = self.app_sorting.as_mut() else { return };
                sorting.pending_merge = None;
                sorting.merge_target = None;
                sorting.away = true;
                self.config.apps.order = sorting.before.clone();
                self.rebuild_apps();
            }
            Sorted::Cancel => {
                let before = self.app_sorting.take().map(|s| s.before).unwrap_or_default();
                self.config.apps.order = before;
                self.rebuild_apps();
            }
            Sorted::Drop => {
                let Some(sorting) = self.app_sorting.take() else { return };
                if let Some(target) = sorting.merge_target.filter(|_| !sorting.away) {
                    self.config.apps.order = sorting.before;
                    self.rebuild_apps();
                    self.merge_into_group(&sorting.id, &target, fx);
                    return;
                }
                if sorting.away {
                    self.config.apps.order = sorting.before;
                    self.rebuild_apps();
                    return;
                }
                let now_visible: Vec<String> = self.bar_items().iter().map(BarItem::slot_key).collect();
                if now_visible == sorting.before_visible {
                    self.config.apps.order = sorting.before;
                    self.rebuild_apps();
                } else {
                    fx.push(Effect::EditConfig(Edit::AppOrder(self.config.apps.order.clone())));
                }
            }
        }
    }

    fn rebuild_apps(&mut self) {
        let mut base = Vec::new();
        let mut used = Vec::new();
        let configured = self
            .config
            .apps
            .pinned
            .iter()
            .flatten()
            .chain(self.config.apps.groups.iter().flat_map(|g| &g.apps));
        for id in configured {
            if id.is_empty() || used.iter().any(|u| u == id) {
                continue;
            }
            used.push(id.clone());
            let mut entry = if let Some(entry) = self.state.raw_apps.iter().find(|a| a.id == *id) {
                entry.clone()
            } else if let Some((name, icon)) = self.state.known_apps.get(id) {
                AppEntry { id: id.clone(), name: name.clone(), icon: icon.clone(), windows: Vec::new() }
            } else if let Some(inst) = self.start.apps.iter().find(|a| a.id == *id) {
                AppEntry {
                    id: id.clone(),
                    name: inst.name.clone(),
                    icon: self.start.icons.get(id).cloned(),
                    windows: Vec::new(),
                }
            } else {
                AppEntry { id: id.clone(), name: fallback_app_name(id), icon: None, windows: Vec::new() }
            };
            if let Some(custom) = self.custom_icons.get(&entry.id) {
                entry.icon = Some(custom.clone());
            }
            base.push(entry);
        }
        for entry in &self.state.raw_apps {
            if !used.iter().any(|u| u == &entry.id) {
                used.push(entry.id.clone());
                let mut entry = entry.clone();
                if let Some(custom) = self.custom_icons.get(&entry.id) {
                    entry.icon = Some(custom.clone());
                }
                base.push(entry);
            }
        }
        if self.config.apps.order.is_empty() {
            self.apps = base;
            return;
        }
        let mut out = Vec::with_capacity(base.len());
        let mut placed = vec![false; base.len()];
        for id in &self.config.apps.order {
            if let Some((idx, _)) = base.iter().enumerate().find(|(i, a)| !placed[*i] && a.id == *id) {
                placed[idx] = true;
                out.push(base[idx].clone());
            }
        }
        for (idx, entry) in base.into_iter().enumerate() {
            if !placed[idx] {
                out.push(entry);
            }
        }
        self.apps = out;
    }

    fn cycle_app_window(&mut self, app_id: &str, windows: &[AppWindow]) -> WindowId {
        if let Some(cycle) = &mut self.state.app_cycle
            && cycle.app_id == app_id
        {
            cycle.order.retain(|id| windows.iter().any(|w| w.id == *id));
            for w in windows {
                if !cycle.order.contains(&w.id) {
                    cycle.order.push(w.id);
                }
            }
            if !cycle.order.is_empty() {
                cycle.index = (cycle.index + 1) % cycle.order.len();
                return cycle.order[cycle.index];
            }
        }

        let order: Vec<WindowId> = windows.iter().map(|w| w.id).collect();
        let index = if windows.len() > 1 && windows[0].active && !windows[0].minimized { 1 } else { 0 };
        let wid = order[index];
        self.state.app_cycle = Some(AppCycle { app_id: app_id.into(), order, index });
        wid
    }

    pub fn tray_name<'a>(&'a self, key: &'a str) -> &'a str {
        self.state.raw_tray.iter().find(|t| t.key == key && !t.app.is_empty()).map_or(key, |t| &t.app)
    }

    fn update_tray(&mut self, list: Vec<TrayIcon>) {
        let old = std::mem::replace(&mut self.state.raw_tray, list);
        let current = &self.state.raw_tray;
        // Only membership, keys and order affect placement. Config edits rebuild separately.
        if old.is_empty() || old.len() != current.len()
            || old.iter().zip(current).any(|(a, b)| a.id != b.id || a.key != b.key)
        {
            self.rebuild_tray();
            return;
        }
        for (before, next) in old.iter().zip(current) {
            if before != next
                && let Some(icon) = self.tray_pinned.iter_mut().chain(&mut self.tray_hidden).find(|t| t.id == next.id)
            {
                *icon = next.clone();
            }
        }
    }

    fn rebuild_tray(&mut self) {
        let pins = self.config.tray.pinned.as_deref().unwrap_or(&[]);
        let order = &self.config.tray.order;
        let mut pinned = Vec::new();
        let mut used_ids: Vec<_> = self.state.raw_tray.iter()
            .filter(|t| self.config.tray.hidden.contains(&t.key)).map(|t| t.id).collect();

        for key in pins {
            for icon in &self.state.raw_tray {
                if icon.key == *key && !used_ids.contains(&icon.id) {
                    used_ids.push(icon.id);
                    pinned.push(icon.clone());
                }
            }
        }

        // Bộ gõ đang dùng luôn nằm trên thanh, trừ khi người dùng đã tự kéo nó vào phần ẩn.
        for icon in &self.state.raw_tray {
            if icon.is_vietnamese_ime() && !order.contains(&icon.key) && !used_ids.contains(&icon.id) {
                used_ids.push(icon.id);
                pinned.push(icon.clone());
            }
        }

        let mut hidden = Vec::new();
        for key in order {
            for icon in &self.state.raw_tray {
                if icon.key == *key && !used_ids.contains(&icon.id) {
                    used_ids.push(icon.id);
                    hidden.push(icon.clone());
                }
            }
        }
        for icon in &self.state.raw_tray {
            if !used_ids.contains(&icon.id) {
                used_ids.push(icon.id);
                hidden.push(icon.clone());
            }
        }

        self.tray_pinned = pinned;
        self.tray_hidden = hidden;
        if self.tray_hidden.is_empty() {
            self.tray_picked = None;
        } else if let Some(i) = self.tray_picked {
            self.tray_picked = Some(i.min(self.tray_hidden.len() - 1));
        }
    }

    fn on_tray_nav(&mut self, nav: TrayNav, fx: &mut Vec<Effect>) {
        if !matches!(self.open, Some(Open { place: Place::Card(Card::Tray), .. })) {
            return;
        }
        let n = self.tray_hidden.len();
        if n == 0 {
            self.tray_picked = None;
            return;
        }
        const COLS: usize = 5;
        match nav {
            TrayNav::Enter | TrayNav::Menu => {
                let Some(t) = self.tray_picked.and_then(|i| self.tray_hidden.get(i)) else {
                    return;
                };
                let click = if nav == TrayNav::Enter { TrayClick::Left } else { TrayClick::Right };
                fx.push(Effect::TrayClick(t.id, click, Rect { x: 0, y: 0, w: 0, h: 0 }));
            }
            _ => {
                let cur = match self.tray_picked {
                    Some(i) if i < n => i,
                    _ => {
                        self.tray_picked = Some(0);
                        return;
                    }
                };
                let next = match nav {
                    TrayNav::Left => (cur + n - 1) % n,
                    TrayNav::Right => (cur + 1) % n,
                    TrayNav::Down => {
                        if cur + COLS < n {
                            cur + COLS
                        } else if cur / COLS < (n - 1) / COLS {
                            n - 1
                        } else {
                            cur % COLS
                        }
                    }
                    TrayNav::Up => {
                        if cur >= COLS {
                            cur - COLS
                        } else {
                            ((n - 1) / COLS * COLS + cur % COLS).min(n - 1)
                        }
                    }
                    TrayNav::Enter | TrayNav::Menu => cur,
                };
                self.tray_picked = Some(next);
            }
        }
    }

    fn on_tray_kill(&mut self, now: Ms, id: TrayId, fx: &mut Vec<Effect>) {
        let allowed = self
            .tray_pinned
            .iter()
            .chain(self.tray_hidden.iter())
            .any(|t| t.id == id && t.can_kill);
        if !allowed {
            return;
        }
        if self.tray_kill_confirm == Some(id) {
            self.tray_kill_confirm = None;
            self.state.tray_kill_until = None;
            self.set_open(None, fx);
            fx.push(Effect::KillTray(id));
        } else {
            self.tray_kill_confirm = Some(id);
            self.state.tray_kill_until = Some(now.saturating_add(TRAY_KILL_CONFIRM_MS));
        }
    }

    fn on_tray_drop(&mut self, id: TrayId, pinned: bool, before: Option<TrayId>, fx: &mut Vec<Effect>) {
        let Some(dragged_key) = self
            .tray_pinned
            .iter()
            .chain(self.tray_hidden.iter())
            .find(|t| t.id == id)
            .map(|t| t.key.clone())
        else {
            return;
        };
        if before == Some(id) {
            return;
        }
        let before_key = before.and_then(|bid| {
            let list = if pinned { &self.tray_pinned } else { &self.tray_hidden };
            list.iter().find(|t| t.id == bid).map(|t| t.key.clone())
        });

        let mut pins = self.config.tray.pinned.clone().unwrap_or_default();
        let mut order = self.config.tray.order.clone();
        for icon in &self.tray_pinned {
            if !pins.contains(&icon.key) {
                pins.push(icon.key.clone());
            }
        }
        for icon in &self.tray_hidden {
            if !pins.contains(&icon.key) && !order.contains(&icon.key) {
                order.push(icon.key.clone());
            }
        }

        pins.retain(|k| k != &dragged_key);
        order.retain(|k| k != &dragged_key);

        let target = if pinned { &mut pins } else { &mut order };
        if let Some(bk) = before_key
            && let Some(pos) = target.iter().position(|k| k == &bk)
        {
            target.insert(pos, dragged_key);
        } else {
            target.push(dragged_key);
        }

        self.config.tray.pinned = Some(pins.clone());
        self.config.tray.order = order.clone();
        self.rebuild_tray();
        fx.push(Effect::EditConfig(Edit::Tray { pinned: pins, order }));
    }

    fn tree_job(&mut self, job: TreeJob, fx: &mut Vec<Effect>) {
        let t = &mut self.trees;
        t.seq = t.seq.wrapping_add(1);
        t.confirm.clear();
        t.busy = t.root.is_some();
        t.error = false;
        fx.push(Effect::Trees(t.seq, t.root.clone(), job));
    }

    fn watch_trees(&mut self, fx: &mut Vec<Effect>) {
        if !matches!(
            self.open.as_ref().map(|o| &o.place),
            Some(Place::Panel(Page::Project) | Place::Card(Card::Project))
        ) {
            if self.trees.root.take().is_some() {
                self.trees.rows.clear();
                self.tree_job(TreeJob::Read, fx);
            }
            self.trees.projects.clear();
            return;
        }
        let Some(project) = &self.coding.project else { return };
        let paths = std::iter::once(&project.repo)
            .chain(self.start.repos.iter().filter(|r| r.path != project.repo.path).take(3))
            .map(|r| &r.path);
        if !paths.clone().eq(&self.trees.projects) {
            self.trees.projects = paths.cloned().collect();
            fx.push(Effect::TreeCounts(self.trees.projects.clone()));
        }
    }

    fn on_agents(&mut self, now: Ms, opt: Option<Vec<Agent>>, fx: &mut Vec<Effect>) {
        let Some(raw) = opt else {
            self.agents = None;
            self.waiting = false;
            self.state.seen_agents = false;
            self.state.prev_agents.clear();
            self.state.pill.clear_waiting_agents(now, self.is_focus());
            return;
        };

        let focus = self.is_focus();
        self.waiting = raw.iter().any(|a| is_waiting(a.state));

        if self.state.seen_agents {
            // Gỡ tin chờ duyệt của những agent không còn chờ.
            for (old_id, &old_state) in &self.state.prev_agents {
                if is_waiting(old_state) {
                    let still_waiting = raw.iter().any(|a| a.id == *old_id && is_waiting(a.state));
                    if !still_waiting {
                        self.state.pill.remove_waiting_agent(old_id, now, focus);
                    }
                }
            }

            let mut any_finished = false;
            for agent in &raw {
                let prev = self.state.prev_agents.get(&agent.id).copied();
                if is_waiting(agent.state) && prev != Some(agent.state) {
                    self.state.pill.push(now, News::AgentWaiting(agent.clone()), focus);
                } else if is_finished(agent.state) && !prev.is_some_and(is_finished) {
                    any_finished = true;
                    if !agent.child {
                        self.state.pill.push(now, News::AgentDone(agent.clone()), focus);
                    }
                }
            }
            if any_finished {
                self.request_quota(now, Why::AgentFinished, fx);
            }
        } else {
            self.state.seen_agents = true;
        }

        self.state.prev_agents = raw.iter().map(|a| (a.id.clone(), a.state)).collect();
        self.agents = Some(filter_agents(raw, self.unix()));
    }

    fn prune_old_agents(&mut self) {
        let now_unix = self.unix();
        if let Some(list) = &mut self.agents {
            list.retain(|a| !is_finished(a.state) || now_unix.saturating_sub(a.since) <= AGENT_RECENT_SECS);
        }
    }

    fn on_quota(&mut self, tool: Tool, list: Vec<Quota>, fx: &mut Vec<Effect>) {
        let pos = self.quotas.iter().position(|q| q.tool == tool);
        self.quotas.retain(|q| q.tool != tool);
        match pos {
            Some(idx) => {
                for (offset, q) in list.iter().cloned().enumerate() {
                    self.quotas.insert(idx + offset, q);
                }
            }
            None => self.quotas.extend(list.iter().cloned()),
        }

        let now_unix = self.unix();
        self.state.armed_resets.retain(|&(t, _)| t != tool);
        for q in &list {
            for w in &q.windows {
                if let Some(r) = w.resets_at
                    && r > now_unix
                    && !self.state.armed_resets.contains(&(tool, r))
                {
                    self.state.armed_resets.push((tool, r));
                }
            }
        }

        self.saved.quotas = self.quotas.clone();
        fx.push(Effect::Save(Box::new(self.saved.clone())));
    }

    fn arm_quota_resets(&mut self) {
        let now_unix = self.unix();
        self.state.armed_resets.clear();
        for q in &self.quotas {
            for w in &q.windows {
                if let Some(r) = w.resets_at
                    && r > now_unix
                    && !self.state.armed_resets.contains(&(q.tool, r))
                {
                    self.state.armed_resets.push((q.tool, r));
                }
            }
        }
    }

    fn on_sample(&mut self, now: Ms, sample: Sample, fx: &mut Vec<Effect>) {
        self.sample = sample;
        push_history(&mut self.cpu_history, sample.cpu);
        if let Some(gpu) = sample.gpu {
            push_history(&mut self.gpu_history, gpu);
        }
        let ram_pct = sample.ram.percent();
        push_history(&mut self.ram_history, ram_pct);

        if self.config.ram.auto
            && ram_pct > 90
            && self.cleaning != CleanState::Running
            && self.state.last_clean_ms.is_none_or(|t| now.saturating_sub(t) >= AUTO_CLEAN_GAP_MS)
        {
            let zones: Vec<Zone> = self.config.ram.zones().into_iter().filter(|z| !z.may_stutter()).collect();
            if !zones.is_empty() {
                self.cleaning = CleanState::Running;
                self.state.clean_done_until = None;
                self.state.last_clean_ms = Some(now);
                fx.push(Effect::Clean(zones));
            }
        }
    }

    fn detail_matches_open(&self, detail: &Detail) -> bool {
        matches!(
            (&self.open, detail),
            (Some(Open { place: Place::Card(Card::Machine(Tab::Cpu)), .. }), Detail::Cpu { .. })
                | (Some(Open { place: Place::Card(Card::Machine(Tab::Gpu)), .. }), Detail::Gpu { .. })
                | (Some(Open { place: Place::Card(Card::Machine(Tab::Ram)), .. }), Detail::Ram { .. })
                | (Some(Open { place: Place::Card(Card::Machine(Tab::Clean)), .. }), Detail::Clean { .. })
        )
    }

    pub fn is_unread(&self, notice: &Notice) -> bool {
        notice.at > self.saved.notices_read
    }

    pub fn unread(&self) -> usize {
        self.notices.iter().filter(|n| self.is_unread(n)).count()
    }

    fn on_notice(&mut self, now: Ms, notice: Notice) {
        let pl = notice.is_phone_link();
        let norm_title = normalize_notice_text(&notice.title);
        let norm_body = normalize_notice_text(&notice.body);
        let has_content = !norm_title.is_empty() || !norm_body.is_empty();

        if has_content {
            if let Some(existing) = self.notices.iter_mut().find(|n| n.id != notice.id && n.phone_link_duplicate(&notice)) {
                if existing.is_phone_link() && !pl {
                    *existing = notice.clone();
                }
                if let Some(r) = self.state.recent_notices.iter_mut().find(|r| {
                    (pl || r.phone_link)
                        && notice.at.abs_diff(r.at) <= PHONE_LINK_DEDUP_SECS as u64
                        && r.title == norm_title
                        && r.body == norm_body
                }) {
                    r.phone_link &= pl;
                }
                return;
            }
            if let Some(r) = self.state.recent_notices.iter_mut().find(|r| {
                (pl || r.phone_link)
                    && notice.at.abs_diff(r.at) <= PHONE_LINK_DEDUP_SECS as u64
                    && r.title == norm_title
                    && r.body == norm_body
            }) {
                r.phone_link &= pl;
                if !pl {
                    self.notices.retain(|n| n.id != notice.id);
                    self.notices.insert(0, notice);
                }
                return;
            }

            self.state
                .recent_notices
                .retain(|r| notice.at.abs_diff(r.at) <= PHONE_LINK_DEDUP_SECS as u64);
            if self.state.recent_notices.len() >= MAX_RECENT_NOTICES {
                self.state.recent_notices.remove(0);
            }
            self.state.recent_notices.push(RecentNotice {
                phone_link: pl,
                title: norm_title,
                body: norm_body,
                at: notice.at,
            });
        }

        self.notices.retain(|n| n.id != notice.id);
        self.notices.insert(0, notice.clone());

        let app_lower = notice.app.to_lowercase();
        let id_lower = notice.app_id.to_lowercase();
        if self.config.pill.ignored_apps.iter().any(|skip| {
            let s = skip.to_lowercase();
            s == app_lower || s == id_lower
        }) {
            return;
        }
        if self.config.t3code.enabled && app_lower.starts_with("t3 code") {
            return;
        }

        let focus = self.is_focus();
        if !notice.toast.persistent() && let Some(code) = code::find(&notice.title, &notice.body) {
            self.state.pill.push(
                now,
                News::Code { app: notice.app, code, ends: now.saturating_add(CODE_MS) },
                focus,
            );
        } else {
            self.state.pill.push(now, News::Notice(notice), focus);
        }
    }
}

fn default_theme() -> Theme {
    Theme {
        accent: Color::rgb(0x8ab4ff),
        accent_light: Color::rgb(0xbbd3ff),
        top: Color::rgb(0x1f2229),
        deep: Color::rgb(0x0d0f13),
        backdrop: None,
        strip: None,
        thumb: None,
        surface: crate::color::Surface::WALLPAPER_DEFAULT,
    }
}

fn machine_tab(open: &Option<Open>) -> Option<Tab> {
    match open {
        Some(Open { place: Place::Card(Card::Machine(tab)), .. }) => Some(*tab),
        _ => None,
    }
}

fn app_menu_id(open: &Option<Open>) -> Option<&str> {
    match open {
        Some(Open { place: Place::Menu(Menu::App(id)), .. }) => Some(id.as_str()),
        _ => None,
    }
}

/// Kiểm tra sơ bộ các mã app chắc chắn thuộc Windows hoặc Explorer để ẩn ngay nút Buộc tắt.
pub fn is_protected_app_id(id: &str) -> bool {
    let lower = id.trim().to_ascii_lowercase().replace('/', "\\");
    let leaf = lower.rsplit('\\').next().unwrap_or(&lower);
    if leaf == "explorer.exe" || lower == "microsoft.windows.explorer" {
        return true;
    }
    lower.starts_with(r"c:\windows\")
        || lower.starts_with(r"%windir%\")
        || lower.starts_with(r"%systemroot%\")
}

fn front(apps: &[AppEntry]) -> Option<(&AppEntry, &AppWindow)> {
    apps.iter()
        .find_map(|app| app.windows.iter().find(|w| w.active && !w.minimized).map(|w| (app, w)))
}
fn front_key(apps: &[AppEntry]) -> Option<(&str, WindowId, &str)> {
    front(apps).map(|(a, w)| (a.id.as_str(), w.id, w.title.as_str()))
}

/// Thứ tự trái sang phải của trang con, để biết trang mới vào từ bên nào.
fn page_rank(open: &Option<Open>) -> u8 {
    match open {
        Some(Open { place: Place::Panel(page), .. }) => u8::from(*page != Page::Home),
        Some(Open { place: Place::Card(Card::Machine(tab)), .. }) => *tab as u8,
        Some(Open { place: Place::Card(Card::Control(page)), .. }) => u8::from(*page != ControlPage::Main),
        Some(Open { place: Place::Card(Card::Walls(tab)), .. }) => *tab as u8,
        _ => 0,
    }
}

fn is_quota_open(open: &Option<Open>) -> bool {
    matches!(open, Some(Open { place: Place::Card(Card::Quota) | Place::Panel(Page::Quota), .. }))
}

fn is_waiting(state: AgentState) -> bool {
    matches!(state, AgentState::WaitingCommand | AgentState::WaitingInput)
}

pub(crate) fn is_finished(state: AgentState) -> bool {
    matches!(state, AgentState::Done | AgentState::Failed)
}

fn filter_agents(raw: Vec<Agent>, now_unix: Unix) -> Vec<Agent> {
    let mut kept: Vec<Agent> = raw
        .into_iter()
        .filter(|a| !is_finished(a.state) || now_unix.saturating_sub(a.since) <= AGENT_RECENT_SECS)
        .collect();
    kept.sort_by(|a, b| {
        agent_group(a.state).cmp(&agent_group(b.state)).then_with(|| b.since.cmp(&a.since))
    });
    kept.truncate(AGENT_MAX);
    kept
}

fn agent_group(state: AgentState) -> u8 {
    match state {
        AgentState::WaitingCommand | AgentState::WaitingInput => 0,
        AgentState::Running => 1,
        AgentState::Done | AgentState::Failed => 2,
    }
}

fn push_history(buf: &mut VecDeque<u8>, val: u8) {
    if buf.len() == HISTORY {
        buf.pop_front();
    }
    buf.push_back(val);
}

fn remap_order_after_remove(order: &mut [String], removed_idx: usize) {
    for tok in order.iter_mut() {
        if let Some(k) = crate::config::parse_group_key(tok)
            && k > removed_idx
        {
            *tok = crate::config::group_key(k - 1);
        }
    }
}

fn fallback_app_name(id: &str) -> String {
    let leaf = id.rsplit(['\\', '/']).next().unwrap_or(id);
    leaf.strip_suffix(".exe").unwrap_or(leaf).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Edit, OpenBy};
    use crate::msg::{Action, Card, Event, Page, Tab, Why};

    fn mk_clock(unix: Unix) -> Clock {
        Clock { unix, year: 2026, month: 12, day: 24, weekday: 3, hour: 14, minute: 5 }
    }

    #[test]
    #[ignore = "Đo riêng CPU và bộ nhớ trên dữ liệu giả"]
    fn focus_cost() {
        let mut app = mk_app();
        if std::env::var_os("PILUNE_FOCUS_BENCH").is_some() {
            let rules: Vec<_> = (0..10).map(|n| format!("app{n}.exe")).collect();
            app.saved.focus.get_or_insert_default().apps = rules.into_iter().map(|id| (id.clone(), id)).collect();
            app.on(0, Msg::Do(0, Action::StartTimer(TimerKind::Focus, 25)));
        }
        for i in 1..=100_000 {
            let msg = if i % 10 == 0 {
                Msg::Event(Event::Apps(vec![mk_entry("editor.exe", vec![mk_win(1, true)])]))
            } else {
                Msg::Event(Event::Wake)
            };
            std::hint::black_box(app.on(i, msg));
        }
        std::thread::sleep(std::time::Duration::from_millis(400));
    }

    #[test]
    fn focus_clock_sleep_break_and_task() {
        let mut app = mk_app();
        app.on(0, Msg::Do(0, Action::TodoAdd("Viết bài".into())));
        app.on(0, Msg::Do(0, Action::FocusBreaks));
        app.on(0, Msg::Do(0, Action::FocusTodo(1)));
        app.on(30_000, Msg::Event(Event::Clock(mk_clock(100_000))));
        assert!(app.is_focus());
        app.on(60_000, Msg::Event(Event::Clock(mk_clock(5_000))));
        app.on(1_500_000, Msg::Event(Event::Wake));
        assert!(!app.is_focus());
        assert_eq!(app.saved.timer.as_ref().unwrap().total, 300);
        app.on(1_500_000, Msg::Do(0, Action::FocusAnswer(true)));
        assert!(app.saved.todos[0].done);
        for i in 0..3 {
            let at = 1_600_000 + i * 70_000;
            app.on(at, Msg::Do(0, Action::StartTimer(TimerKind::Focus, 1)));
            app.on(at + 60_000, Msg::Event(Event::Wake));
        }
        assert_eq!(app.saved.timer.as_ref().unwrap().total, 900);
        app.on(2_000_000, Msg::Do(0, Action::StartTimer(TimerKind::Focus, 25)));
        app.on(2_042_500, Msg::Do(0, Action::StopTimer));
        let f = app.saved.focus.as_ref().unwrap();
        assert_eq!(f.history[0].task.as_deref(), Some("Viết bài"));
        assert_eq!(f.history.last().unwrap().seconds, 42);
        assert_eq!(f.week(crate::focus::day(&app.clock))[6], 1722);
        app.on(2_050_000, Msg::Do(0, Action::ForgetFocus));
        assert!(app.saved.focus.unwrap().history.is_empty());
    }

    #[test]
    fn focus_allow_expires_even_when_app_stays_in_front() {
        let mut app = mk_app();
        app.on(0, Msg::Do(0, Action::FocusApp("fun.exe".into(), "Fun".into())));
        let front = || Msg::Event(Event::Apps(vec![mk_entry("fun.exe", vec![mk_win(8, true)])]));
        app.on(0, front());
        let fx = app.on(20, Msg::Do(0, Action::StartTimer(TimerKind::Focus, 25)));
        let p = fx
            .iter()
            .find_map(|e| {
                if let Effect::FocusMinimize(p, _) = e {
                    Some(*p)
                } else {
                    None
                }
            })
            .unwrap();
        app.on(25, Msg::Event(Event::FocusBlocked(p, "fun.exe".into())));
        app.on(35, Msg::Event(Event::Apps(vec![])));
        let fx = app.on(40, Msg::Do(0, Action::FocusResume(true)));
        assert!(fx.contains(&Effect::Activate(8)));
        assert!(
            !app.on(50, front())
                .iter()
                .any(|e| matches!(e, Effect::FocusMinimize(..)))
        );
        assert!(
            app.on(300_040, Msg::Event(Event::Wake))
                .iter()
                .any(|e| matches!(e, Effect::FocusMinimize(..)))
        );
    }

    #[test]
    fn focus_only_checks_changes_and_discards_stale_reads() {
        let mut app = mk_app();
        let tabs = |title: &str| {
            let mut w = mk_win(17, true);
            w.title = title.into();
            Msg::Event(Event::Apps(vec![mk_entry("chrome.exe", vec![w])]))
        };
        app.on(0, Msg::Do(0, Action::FocusSite("example.org".into())));
        assert!(!app.on(1, tabs("A")).iter().any(|e| matches!(e, Effect::FocusRead(..))));
        let fx = app.on(2, Msg::Do(0, Action::StartTimer(TimerKind::Focus, 25)));
        let probe = fx
            .iter()
            .find_map(|e| {
                if let Effect::FocusRead(p, _) = e {
                    Some(*p)
                } else {
                    None
                }
            })
            .unwrap();
        assert!(!app.on(3, tabs("A")).iter().any(|e| matches!(e, Effect::FocusRead(..))));
        assert!(app.on(4, tabs("B")).iter().any(|e| matches!(e, Effect::FocusRead(..))));
        assert!(!app.focus_current(probe, 4));
        let late = Msg::Event(Event::FocusMatch(probe, "example.org".into()));
        assert!(!app.on(5, late).iter().any(|e| matches!(e, Effect::FocusMinimize(..))));
        app.on(6, Msg::Do(0, Action::StopTimer));
        assert!(app.focus.is_none());
    }

    fn mk_app() -> App {
        let mut app = App::new(Config::default(), Saved::default());
        app.on(0, Msg::Event(Event::Clock(mk_clock(10_000))));
        app.on(
            0,
            Msg::Event(Event::Monitors(vec![
                MonitorInfo { rect: Rect { x: 0, y: 0, w: 1920, h: 1080 }, scale: 1.0, hz: 180 },
                MonitorInfo { rect: Rect { x: 1920, y: 0, w: 1920, h: 1080 }, scale: 1.0, hz: 60 },
            ])),
        );
        app
    }

    #[test]
    fn icon_tint_settles_per_screen_and_evicts_old_icons() {
        let mut app = mk_app();
        let base = app.themes.clone();
        let icon = |b, g, r| Pic(std::sync::Arc::new(Bitmap { w: 8, h: 8, px: [b, g, r, 255].repeat(64) }));
        let blue = icon(255, 90, 0);
        let green = icon(50, 240, 10);
        app.on(1, Msg::Event(Event::FrontIcons(vec![Some(blue.clone()), None])));
        assert_eq!(app.themes, base);
        app.on(2, Msg::Event(Event::FrontIcons(vec![None, None])));
        app.config.color.follow_app = true;
        app.tint();
        app.on(10, Msg::Event(Event::FrontIcons(vec![Some(green.clone()), Some(blue.clone())])));
        app.on(100, Msg::Event(Event::FrontIcons(vec![Some(blue.clone()), Some(green)])));
        app.on(249, Msg::Event(Event::Wake));
        assert_eq!(app.themes[0].top, base[0].top);
        app.on(250, Msg::Event(Event::Wake));
        assert!(app.themes[0].top.b > app.themes[0].top.g);
        assert!(app.themes[1].top.g > app.themes[1].top.b);
        assert!(app.themes[0].top.b < 110);
        app.on(300, Msg::Event(Event::FrontIcons(vec![Some(icon(120,120,120)), None])));
        app.on(450, Msg::Event(Event::Wake));
        assert_eq!(app.themes, base);
        for i in 1..40 {
            app.on(500+i*200, Msg::Event(Event::FrontIcons(vec![Some(icon(i as u8, 255, 0))])));
            app.on(650+i*200, Msg::Event(Event::Wake));
        }
        assert_eq!(app.state.icon_colors.len(), 32);
    }

    fn mk_notice(id: u32, app: &str, title: &str, body: &str) -> Notice {
        Notice {
            toast: Default::default(),
            id,
            app_id: app.to_lowercase(),
            app: app.into(),
            icon: None,
            title: title.into(),
            body: body.into(),
            at: 10_000,
        }
    }

    #[test]
    fn cleanup_only_confirms_eligible_merged_rows_and_discards_stale_sizes() {
        let mut app = mk_app();
        let act = |a| Msg::Do(0, a);
        app.on(1, act(Action::Open(Place::Panel(Page::Project))));
        app.on(2, act(Action::TreePage(Some("demo".into()))));
        let seq = app.trees.seq;
        let eligible = Worktree {
            path: "a".into(),
            merged: true,
            ..Default::default()
        };
        let rows = vec![
            eligible.clone(),
            Worktree {
                path: "b".into(),
                merged: true,
                block: Some("Khoá".into()),
                ..Default::default()
            },
            Worktree {
                path: "c".into(),
                ..Default::default()
            },
        ];
        app.on(3, Msg::Event(Event::Trees(seq, rows, false)));
        app.on(4, act(Action::TreeAsk(None)));
        assert_eq!(app.trees.confirm, vec![eligible.clone()]);
        let fx = app.on(5, act(Action::TreeConfirm));
        assert!(fx.contains(&Effect::Trees(
            seq + 1,
            Some("demo".into()),
            TreeJob::Remove(vec![eligible])
        )));
        app.on(6, Msg::Event(Event::TreeSize(seq, "a".into(), 99)));
        assert_eq!(app.trees.rows[0].bytes, None);
        app.on(7, act(Action::Back));
        assert!(app.trees.root.is_none() && app.open.is_some(), "Esc ở trang worktree thì về trang dự án trước");
        app.on(8, act(Action::TreePage(Some("demo".into()))));
        app.on(9, act(Action::Dismiss));
        assert!(app.trees.root.is_none());
    }

    fn mk_agent(id: &str, state: AgentState, since: Unix, child: bool) -> Agent {
        Agent {
            id: id.into(),
            title: format!("Task {id}"),
            project: "pilune".into(),
            tool: Tool::Codex,
            name: "Codex".into(),
            state,
            since,
            child,
        }
    }

    fn mk_media(playing: bool) -> Media {
        Media {
            title: "Jeux de vagues".into(),
            artist: "Claude Debussy".into(),
            album: String::new(),
            cover: None,
            backdrop: None,
            playing,
            position: 0,
            at: 0,
            length: 120_000,
            can_prev: true,
            can_next: true,
            can_seek: true,
            video: false,
        }
    }

    fn mk_win(id: WindowId, active: bool) -> AppWindow {
        AppWindow { id, title: format!("Win {id}"), monitor: 0, minimized: false, active, attention: false, used: 0 }
    }

    #[test]
    fn perf_closed_icons() {
        use std::sync::Arc;
        let mut app = mk_app();
        app.config.apps.pinned = Some(vec!["0".into()]);
        app.config.apps.hidden = vec!["1".into()];
        let mut icons = Vec::new();
        for n in 0..120 {
            let mut entry = mk_entry(&n.to_string(), vec![]);
            let pic = Arc::new(Bitmap { w: 48, h: 48, px: vec![255; 48 * 48 * 4] });
            icons.push(Arc::downgrade(&pic));
            entry.icon = Some(Pic(pic));
            app.on(n, Msg::Event(Event::Apps(vec![entry])));
        }
        assert_eq!(icons.iter().filter(|p| p.strong_count() > 0).count(), 3);
        for id in ["0", "1", "119"] {
            assert!(app.app_icon(id).is_some());
        }
    }

    fn mk_entry(id: &str, windows: Vec<AppWindow>) -> AppEntry {
        AppEntry { id: id.into(), name: id.into(), icon: None, windows }
    }

    fn mk_tray(id: TrayId, key: &str) -> TrayIcon {
        TrayIcon { id, key: key.into(), app: key.into(), tip: key.into(), icon: None, can_kill: true }
    }

    fn mk_ram(used_pct: u64) -> Sample {
        Sample {
            cpu: 10,
            gpu: Some(5),
            ram: Ram { total: 1000, used: used_pct * 10, cached: 50, free: 1000 - used_pct * 10 },
        }
    }

    fn wakes(fx: &[Effect]) -> Vec<Option<Ms>> {
        fx.iter().filter_map(|e| match e { Effect::Wake(w) => Some(*w), _ => None }).collect()
    }

    // ---- Rê chuột ----

    #[test]
    fn hidden_pill_releases_paused_news_and_cancels_hover() {
        for unplug in [false, true] {
            let mut app = mk_app();
            let hide = || if unplug {
                Event::Monitors(vec![mk_app().monitors[0].clone()])
            } else {
                Event::Fullscreen(1, true)
            };
            app.on(0, Msg::Event(Event::Notice(mk_notice(1, "Test", "A", "B"))));
            app.on(1_000, Msg::Do(1, Action::PillEnter));
            app.on(2_000, Msg::Event(hide()));
            app.on(6_999, Msg::Event(Event::Wake));
            assert!(matches!(app.pill, Pill::Notice(_)));
            app.on(7_000, Msg::Event(Event::Wake));
            assert_eq!(app.pill, Pill::Date);

            let mut app = mk_app();
            app.on(0, Msg::Do(1, Action::PillEnter));
            app.on(100, Msg::Event(hide()));
            app.on(300, Msg::Event(Event::Wake));
            assert_eq!(app.open, None);
        }
    }

    #[test]
    fn hover_opens_at_250_and_cancels_on_early_leave() {
        let mut app = mk_app();
        let fx = app.on(0, Msg::Do(0, Action::PillEnter));
        assert_eq!(wakes(&fx), vec![Some(250)]);
        assert_eq!(app.open, None);

        // Wake đến sớm vài ms chưa được mở, phải hẹn lại 250.
        let fx = app.on(246, Msg::Event(Event::Wake));
        assert_eq!(app.open, None);
        assert_eq!(wakes(&fx), vec![Some(250)]);

        app.on(250, Msg::Event(Event::Wake));
        assert_eq!(app.open, Some(Open { monitor: 0, place: Place::Panel(Page::Home), held: false }));

        // Rời chuột ở 100 thì không mở.
        let mut app2 = mk_app();
        app2.on(0, Msg::Do(0, Action::PillEnter));
        app2.on(100, Msg::Do(0, Action::PillLeave));
        app2.on(250, Msg::Event(Event::Wake));
        assert_eq!(app2.open, None);
    }

    #[test]
    fn hover_leave_closes_after_500_and_reenter_cancels() {
        let mut app = mk_app();
        app.on(0, Msg::Do(0, Action::PillEnter));
        app.on(250, Msg::Event(Event::Wake));
        assert!(app.open.is_some());

        let fx = app.on(300, Msg::Do(0, Action::PillLeave));
        assert_eq!(wakes(&fx), vec![Some(800)]);

        // Rê vào lại trước 800 thì giữ mở.
        app.on(600, Msg::Do(0, Action::PillEnter));
        app.on(800, Msg::Event(Event::Wake));
        assert_eq!(app.open, Some(Open { monitor: 0, place: Place::Panel(Page::Home), held: false }));

        // Rời hẳn rồi chờ đủ 500 thì đóng.
        let fx = app.on(900, Msg::Do(0, Action::PillLeave));
        assert_eq!(wakes(&fx), vec![Some(1400)]);
        app.on(1395, Msg::Event(Event::Wake));
        assert!(app.open.is_some());
        app.on(1400, Msg::Event(Event::Wake));
        assert_eq!(app.open, None);
    }

    #[test]
    fn hover_click_holds_and_handles_rapid_enter_leave_and_mid_wait_click() {
        // Đang mở kiểu rê -> bấm giữ lại, rời chuột không đóng.
        let mut app = mk_app();
        app.on(0, Msg::Do(0, Action::PillEnter));
        app.on(250, Msg::Event(Event::Wake));
        app.on(300, Msg::Do(0, Action::PillClick));
        assert_eq!(app.open, Some(Open { monitor: 0, place: Place::Panel(Page::Home), held: true }));
        app.on(400, Msg::Do(0, Action::PillLeave));
        app.on(1000, Msg::Event(Event::Wake));
        assert_eq!(app.open, Some(Open { monitor: 0, place: Place::Panel(Page::Home), held: true }));

        // Bấm giữa lúc đang chờ mở 250 ms.
        let mut app2 = mk_app();
        app2.on(0, Msg::Do(0, Action::PillEnter));
        app2.on(100, Msg::Do(0, Action::PillClick));
        assert_eq!(app2.open, Some(Open { monitor: 0, place: Place::Panel(Page::Home), held: true }));
        app2.on(250, Msg::Event(Event::Wake));
        app2.on(300, Msg::Do(0, Action::PillLeave));
        app2.on(900, Msg::Event(Event::Wake));
        assert_eq!(app2.open, Some(Open { monitor: 0, place: Place::Panel(Page::Home), held: true }));

        // Bấm giữa lúc đang chờ đóng 500 ms.
        let mut app3 = mk_app();
        app3.on(0, Msg::Do(0, Action::PillEnter));
        app3.on(250, Msg::Event(Event::Wake));
        app3.on(300, Msg::Do(0, Action::PillLeave));
        app3.on(500, Msg::Do(0, Action::PillClick));
        assert_eq!(app3.open, Some(Open { monitor: 0, place: Place::Panel(Page::Home), held: true }));
        app3.on(900, Msg::Event(Event::Wake));
        assert!(app3.open.is_some());

        // Ra vào liên tục: chỉ mở sau 250 ms tính từ lần vào cuối.
        let mut app4 = mk_app();
        app4.on(0, Msg::Do(0, Action::PillEnter));
        app4.on(60, Msg::Do(0, Action::PillLeave));
        app4.on(120, Msg::Do(0, Action::PillEnter));
        app4.on(200, Msg::Do(0, Action::PillLeave));
        let fx = app4.on(220, Msg::Do(0, Action::PillEnter));
        assert_eq!(wakes(&fx), vec![Some(470)]);
        app4.on(250, Msg::Event(Event::Wake));
        assert_eq!(app4.open, None);
        app4.on(469, Msg::Event(Event::Wake));
        assert_eq!(app4.open, None);
        app4.on(470, Msg::Event(Event::Wake));
        assert_eq!(app4.open, Some(Open { monitor: 0, place: Place::Panel(Page::Home), held: false }));
    }

    #[test]
    fn click_opens_lyrics_only_for_songs_that_have_them() {
        let song = lyrics::parse_lrc("[00:20.00]Gió về");
        // Tên trường hợp, có lời, là video, mở trang lời.
        for (name, found, video, wants) in [("có lời", true, false, true), ("không lời", false, false, false), ("video", true, true, false)] {
            let mut app = mk_app();
            // Đang ở đoạn dạo, chưa tới câu đầu.
            let m = Media { position: 1_000, video, ..mk_media(true) };
            app.lyrics.insert(lyrics::track_key(&m).unwrap(), found.then(|| song.clone()));
            app.on(0, Msg::Event(Event::Media(Some(m))));
            assert!(matches!(app.pill, Pill::Media(_)));
            app.select_page(app.config.pill.pages.len());
            app.on(10, Msg::Do(0, Action::PillClick));
            assert_eq!(app.lyrics_open(), wants, "{name}");
            assert!(app.open.is_some() && (wants || app.page_index() == 0), "{name}");
        }
    }

    #[test]
    fn a_ready_update_is_announced_once() {
        use crate::update::{Update, ready_notice};
        let mut app = mk_app();
        let ready = || Msg::Event(Event::Update(Update::Ready("0.2.0".into())));
        app.on(0, Msg::Event(Event::Update(Update::Getting { version: "0.2.0".into(), percent: 40 })));
        assert!(!matches!(app.pill, Pill::Said(_)), "đang tải thì im lặng");
        app.on(10, ready());
        assert_eq!(app.pill, Pill::Said(ready_notice("0.2.0")));
        app.on(60_000, Msg::Event(Event::Wake));
        app.on(60_010, ready());
        assert!(!matches!(app.pill, Pill::Said(_)), "hỏi lại hôm sau thì không báo nữa");
        assert!(app.on(60_020, Msg::Do(0, Action::InstallUpdate)).contains(&Effect::InstallUpdate));
    }

    #[test]
    fn open_by_bam_only_opens_on_click() {
        let mut cfg = Config::default();
        cfg.pill.open_by = OpenBy::Click;
        let mut app = App::new(cfg, Saved::default());
        app.on(0, Msg::Event(Event::Clock(mk_clock(10_000))));

        let fx = app.on(0, Msg::Do(0, Action::PillEnter));
        assert!(!wakes(&fx).contains(&Some(250)));
        app.on(250, Msg::Event(Event::Wake));
        assert_eq!(app.open, None);

        app.on(300, Msg::Do(0, Action::PillClick));
        assert_eq!(app.open, Some(Open { monitor: 0, place: Place::Panel(Page::Home), held: true }));
        app.on(400, Msg::Do(0, Action::PillLeave));
        app.on(1000, Msg::Event(Event::Wake));
        assert!(app.open.is_some());

        // Bấm thêm trong bảng không đóng bảng. Đóng bằng Esc hoặc bấm ra ngoài.
        app.on(1100, Msg::Do(0, Action::PillClick));
        assert!(app.open.is_some());
        app.on(1200, Msg::Do(0, Action::Dismiss));
        assert_eq!(app.open, None);
    }

    #[test]
    fn hover_does_not_steal_a_held_card() {
        let mut app = mk_app();
        let card = Place::Card(Card::Quota);
        app.on(0, Msg::Do(0, Action::Toggle(card.clone())));
        app.on(100, Msg::Do(0, Action::PillEnter));
        app.on(400, Msg::Event(Event::Wake));
        assert_eq!(app.open.as_ref().map(|o| &o.place), Some(&card));
        // Bấm thì vẫn mở bảng chính.
        app.on(500, Msg::Do(0, Action::PillClick));
        assert_eq!(app.open.as_ref().map(|o| &o.place), Some(&Place::Panel(Page::Home)));
    }

    #[test]
    fn seek_is_cancelled_if_media_changes_at_the_deadline() {
        for next in [
            None,
            Some(Media { title: "Khác".into(), ..mk_media(true) }),
            Some(Media { can_seek: false, ..mk_media(true) }),
            Some(Media { length: 30_000, ..mk_media(true) }),
        ] {
            let mut app = mk_app();
            app.on(0, Msg::Event(Event::Media(Some(mk_media(true)))));
            app.on(10, Msg::Do(0, Action::Seek(900)));
            let fx = app.on(10 + SEEK_DELAY_MS, Msg::Event(Event::Media(next)));
            assert!(!fx.iter().any(|e| matches!(e, Effect::Seek(_))));
            assert!(!app.seeking());
        }
    }

    #[test]
    fn dragging_the_seek_bar_moves_at_once_and_tells_the_player_when_the_hand_rests() {
        let mut app = mk_app();
        app.on(0, Msg::Event(Event::Media(Some(mk_media(true)))));
        let seeks = |fx: &[Effect]| fx.iter().filter_map(|e| match e { Effect::Seek(at) => Some(*at), _ => None }).collect::<Vec<_>>();
        assert_eq!(seeks(&app.on(1_000, Msg::Do(0, Action::Seek(250)))), [0; 0]);
        assert_eq!(app.media.as_ref().unwrap().position, 30_000);
        assert_eq!(seeks(&app.on(1_100, Msg::Do(0, Action::Seek(500)))), [0; 0], "còn đang kéo thì chưa gửi");
        // App nhạc báo số cũ giữa lúc kéo: thanh không nhảy lùi.
        app.on(1_150, Msg::Event(Event::Media(Some(Media { position: 1_150, at: 1_150, ..mk_media(true) }))));
        assert_eq!(app.media.as_ref().unwrap().position, 60_050);
        assert!(app.seeking());
        assert_eq!(seeks(&app.on(1_250, Msg::Event(Event::Wake))), [60_050]);
        assert!(!app.seeking());
        app.on(1_300, Msg::Event(Event::Media(Some(Media { position: 1_300, at: 1_300, ..mk_media(true) }))));
        assert_eq!(app.media.as_ref().unwrap().position, 60_100);
        // Hết lúc chờ thì tin app nhạc.
        app.on(3_000, Msg::Event(Event::Media(Some(Media { position: 58_000, at: 3_000, ..mk_media(true) }))));
        assert_eq!(app.media.as_ref().unwrap().position, 58_000);

        // Đổi bài giữa lúc kéo thì thôi, app không cho tua thì không làm gì.
        app.on(4_000, Msg::Do(0, Action::Seek(900)));
        app.on(4_050, Msg::Event(Event::Media(Some(Media { title: "Bài khác".into(), ..mk_media(true) }))));
        assert_eq!(seeks(&app.on(4_500, Msg::Event(Event::Wake))), [0; 0]);
        app.on(5_000, Msg::Event(Event::Media(Some(Media { can_seek: false, ..mk_media(true) }))));
        app.on(5_100, Msg::Do(0, Action::Seek(900)));
        assert!(!app.seeking());
    }

    #[test]
    fn a_pill_on_its_own_edge_shows_up_for_something_new_and_tucks_itself_away() {
        use crate::config::{Edge, PillEdge};
        let mut app = mk_app();
        app.config.bar.position = Edge::Bottom;
        app.config.pill.edge = PillEdge::Top;
        let wake = Msg::Event(Event::Wake);
        let fx = app.on(0, wake.clone());
        assert!(!app.tucked && wakes(&fx).contains(&Some(5_000)));
        app.on(4_999, wake.clone());
        assert!(!app.tucked);
        app.on(5_000, wake.clone());
        assert!(app.tucked, "hết 5 giây thì thu vào mép");

        // Đang phát nhạc thì ở lại tới khi nhạc dừng.
        app.on(5_100, Msg::Event(Event::Media(Some(mk_media(true)))));
        app.on(5_900, wake.clone());
        assert!(!app.tucked && app.state.tuck_at.is_none());
        app.on(5_950, Msg::Event(Event::Media(None)));
        assert!(!app.tucked);
        app.on(10_950, wake.clone());
        assert!(app.tucked, "nhạc dừng thì thu vào như thường");

        // Tắt trong Cài đặt: bài mới thì hiện ra, cùng bài mà app nhạc báo lại vị trí thì thôi.
        app.config.pill.stay_for_music = false;
        app.on(11_000, Msg::Event(Event::Media(Some(mk_media(true)))));
        assert!(!app.tucked);
        app.on(16_000, wake.clone());
        assert!(app.tucked);
        app.on(17_000, Msg::Event(Event::Media(Some(Media { position: 40_000, at: 17_000, ..mk_media(true) }))));
        assert!(app.tucked);

        // Tin đang hiện thì ở lại, hết tin rồi mới đếm.
        app.on(20_000, Msg::Event(Event::Notice(mk_notice(1, "Discord", "Minh", "Chào bạn"))));
        assert!(!app.tucked);
        app.on(25_500, wake.clone());
        assert!(!app.tucked, "tin còn trên pill");
        app.on(26_000, wake.clone());
        app.on(31_000, wake.clone());
        assert!(app.tucked);

        // Chạm mép: hiện pill ngay, ở lại lâu hơn mới bung bảng, rời đi thì lại thu vào.
        app.on(40_000, Msg::Do(0, Action::PillEnter));
        assert!(!app.tucked);
        app.on(40_300, wake.clone());
        assert_eq!(app.open, None, "vừa chạm mép thì chưa bung bảng");
        app.on(40_400, Msg::Do(0, Action::PillLeave));
        app.on(45_399, wake.clone());
        assert!(!app.tucked);
        app.on(45_400, wake.clone());
        assert!(app.tucked);

        // Đổi dáng thì hiện ra cho thấy.
        app.config.pill.shape = crate::config::Shape::Notch;
        app.on(46_000, wake.clone());
        assert!(!app.tucked);

        // Có chỗ riêng, hoặc về nằm giữa thanh, thì luôn hiện.
        app.config.pill.reserve_space = true;
        app.on(50_000, wake.clone());
        app.on(70_000, wake.clone());
        assert!(!app.tucked);
        app.config.pill.reserve_space = false;
        app.config.pill.edge = PillEdge::Bar;
        app.on(90_000, wake.clone());
        app.on(99_000, wake);
        assert!(!app.tucked);
    }

    #[test]
    fn battery_pill_once_per_transition() {
        let mut app = mk_app();
        let bat = |percent, charging| Msg::Event(Event::Battery(Some(Battery { percent, charging })));
        app.on(0, bat(32, false));
        assert!(!matches!(app.pill, Pill::Said(_)));
        assert!(app.on(1, bat(32, true)).contains(&Effect::ChargeTime(1)));
        app.on(2, Msg::Event(Event::ChargeTime(1, Some(75))));
        assert_eq!(app.pill, Pill::Said("Cắm sạc 32% · đầy sau khoảng 1 giờ 15 phút".into()));
        app.on(3, bat(33, false));
        assert_eq!(app.pill, Pill::Said("Rút sạc 33%".into()));
        app.on(4, bat(20, false));
        assert_eq!(app.pill, Pill::Said("Còn 20% pin".into()));
        app.on(5000, bat(21, false));
        app.on(5001, bat(20, false));
        assert!(!matches!(app.pill, Pill::Said(_)));
        app.on(5002, bat(9, false));
        assert_eq!(app.pill, Pill::Said("Còn 9% pin".into()));
        app.on(5003, Msg::Event(Event::ChargeTime(1, None)));
        assert_eq!(app.pill, Pill::Said("Còn 9% pin".into()));
    }

    #[test]
    fn bar_blank_actions_are_opt_in_and_hide_is_reversible() {
        use crate::config::BlankAction;
        let mut app = mk_app();
        let middle = Msg::Do(1, Action::BlankBar(true));
        assert!(!app.on(0, middle.clone()).iter().any(|e| matches!(e, Effect::Set(_))));
        app.config.bar.middle_click = BlankAction::Mute;
        assert!(app.on(10, middle).contains(&Effect::Set(Set::Mute(true))));
        app.config.bar.double_click = BlankAction::HideBar;
        app.on(20, Msg::Do(1, Action::BlankBar(false)));
        assert!(app.bar_tucked(1) && !app.bar_tucked(0));
        app.on(30, Msg::Do(1, Action::BarShow));
        assert!(!app.bar_tucked(1));
    }

    #[test]
    fn bar_clock_wakes_only_when_visible() {
        let mut app = mk_app();
        app.clock.hour = 0;
        app.clock.unix = 60;
        app.config.clock.seconds = true;
        app.config.clock.twelve_hour = true;
        assert_eq!(app.bar_time(), "12:05:00 SA");
        assert_eq!(app.next_wake(0), Some(1000));
        app.away = true;
        assert_ne!(app.next_wake(0), Some(1000));
        app.away = false;
        app.config.bar.auto_hide = crate::config::AutoHide::Always;
        assert_ne!(app.next_wake(0), Some(1000));
        app.config.clock.pattern = "%a %d/%m".into();
        assert_eq!(app.bar_date(), "T5 24/12");
    }

    #[test]
    fn smart_bar_only_tucks_on_the_covered_monitor() {
        use crate::config::AutoHide;
        let mut app = mk_app();
        app.config.bar.auto_hide = AutoHide::Maximized;
        app.config.bar.reveal_delay = 0;
        let cover = |max| Msg::Event(Event::BarWindows(vec![(1, max, Rect { x: 2000, y: 0, w: 900, h: 600 })]));
        app.on(0, cover(false));
        assert!(!app.bar_tucked(0) && !app.bar_tucked(1));
        app.on(1, cover(true));
        assert!(!app.bar_tucked(1));
        app.on(161, Msg::Event(Event::Wake));
        assert!(!app.bar_tucked(0) && app.bar_tucked(1));
        app.on(162, Msg::Do(1, Action::BarNear(true)));
        assert!(!app.bar_tucked(1));
        app.on(163, Msg::Do(1, Action::BarNear(false)));
        app.config.bar.auto_hide = AutoHide::Touching;
        app.on(1000, cover(false));
        app.on(1160, Msg::Event(Event::Wake));
        assert!(app.bar_tucked(1));
        app.config.bar.position = crate::config::Edge::Bottom;
        assert!(!app.bar_tucked(1));
        assert_eq!(crate::config::parse("[bar]\nauto_hide=true").unwrap().bar.auto_hide, AutoHide::Always);
        assert_eq!(crate::config::parse("[bar]\nauto_hide=false").unwrap().bar.auto_hide, AutoHide::Never);
    }

    #[test]
    fn an_auto_hiding_bar_comes_out_at_the_edge_and_slides_away_after_use() {
        let mut app = mk_app();
        app.config.bar.auto_hide = crate::config::AutoHide::Always;
        app.config.pill.open_by = OpenBy::Click;
        let wake = Msg::Event(Event::Wake);
        app.on(0, wake.clone());
        assert!(app.bar_tucked(0) && app.bar_tucked(1));
        assert!(!app.pill_tucked(0), "pill hiện lúc đầu rồi mới thu vào");
        app.on(5_000, wake.clone());
        assert!(app.pill_tucked(0));

        // Lướt qua mép thì thanh không bật ra, dừng lại ở mép mới hiện, và chỉ trên màn hình đó.
        let fx = app.on(6_000, Msg::Do(0, Action::BarNear(true)));
        assert!(wakes(&fx).contains(&Some(6_200)));
        app.on(6_100, Msg::Do(0, Action::BarNear(false)));
        app.on(6_300, wake.clone());
        assert!(app.bar_tucked(0));
        app.on(7_000, Msg::Do(0, Action::BarNear(true)));
        app.on(7_200, wake.clone());
        assert!(!app.bar_tucked(0) && app.bar_tucked(1));
        assert!(!app.pill_tucked(0) && app.pill_tucked(1), "pill nằm giữa thanh thì hiện cùng thanh");

        // Sang pill: tin vào pill tới trước tin rời thanh, thanh vẫn ở lại.
        app.on(8_000, Msg::Do(0, Action::PillEnter));
        app.on(8_001, Msg::Do(0, Action::BarNear(false)));
        app.on(9_500, wake.clone());
        assert!(!app.bar_tucked(0));
        let fx = app.on(10_000, Msg::Do(0, Action::PillLeave));
        assert!(wakes(&fx).contains(&Some(10_700)));
        app.on(10_699, wake.clone());
        assert!(!app.bar_tucked(0) && !app.pill_tucked(0));
        app.on(10_700, wake.clone());
        assert!(app.bar_tucked(0) && app.pill_tucked(0), "thanh và pill đi cùng lúc");

        // Mở thẻ bằng phím: thanh hiện ngay và ở lại tới khi đóng.
        app.on(20_000, Msg::Do(1, Action::Open(Place::Card(Card::Quota))));
        assert!(!app.bar_tucked(1) && app.bar_tucked(0));
        app.on(29_000, wake.clone());
        assert!(!app.bar_tucked(1));
        app.on(30_000, Msg::Do(1, Action::Dismiss));
        app.on(30_700, wake.clone());
        assert!(app.bar_tucked(1));

        // Đang phát nhạc thì pill ở lại dù thanh đã đi.
        app.on(40_000, Msg::Event(Event::Media(Some(mk_media(true)))));
        app.on(60_000, wake.clone());
        assert!(app.bar_tucked(0) && !app.pill_tucked(0));

        // Bấm vào mép thì khỏi chờ. App toàn màn hình thì không còn nhớ chuột đang ở đó.
        app.on(61_000, Msg::Do(0, Action::BarShow));
        assert!(!app.bar_tucked(0));
        app.on(62_000, Msg::Event(Event::Fullscreen(0, true)));
        app.on(63_000, wake.clone());
        app.on(64_000, Msg::Event(Event::Fullscreen(0, false)));
        assert!(app.bar_tucked(0));

        // Đổi cài đặt của thanh thì thanh hiện ra cho thấy. Tắt tự ẩn thì luôn hiện.
        let mut cfg = app.config.clone();
        cfg.bar.position = crate::config::Edge::Bottom;
        app.on(70_000, Msg::Event(Event::Config(Box::new(cfg.clone()))));
        assert!(!app.bar_tucked(0));
        app.on(72_500, wake.clone());
        assert!(app.bar_tucked(0));
        cfg.bar.auto_hide = crate::config::AutoHide::Never;
        app.on(80_000, Msg::Event(Event::Config(Box::new(cfg))));
        app.on(90_000, wake);
        assert!(!app.bar_tucked(0) && !app.pill_tucked(0) && app.bar_up.is_none());
    }

    #[test]
    fn hover_on_news_does_not_open_and_pauses_with_at_least_1s_left() {
        let mut app = mk_app();
        app.on(0, Msg::Event(Event::Notice(mk_notice(1, "Discord", "Minh", "Chào bạn"))));
        assert!(matches!(app.pill, Pill::Notice(_)));

        // Rê chuột khi còn 500 ms -> không mở bảng và dừng đếm.
        let fx = app.on(5_500, Msg::Do(0, Action::PillEnter));
        assert!(!wakes(&fx).contains(&Some(5_750)));
        app.on(5_750, Msg::Event(Event::Wake));
        assert_eq!(app.open, None);
        assert!(matches!(app.pill, Pill::Notice(_)));

        app.on(10_000, Msg::Event(Event::Wake));
        assert!(matches!(app.pill, Pill::Notice(_)));

        // Rời chuột ở 10_000 -> còn ít nhất 1 giây (tới 11_000).
        let fx = app.on(10_000, Msg::Do(0, Action::PillLeave));
        assert_eq!(wakes(&fx), vec![Some(11_000)]);
        app.on(10_999, Msg::Event(Event::Wake));
        assert!(matches!(app.pill, Pill::Notice(_)));
        app.on(11_000, Msg::Event(Event::Wake));
        assert_eq!(app.pill, Pill::Date);

        // Còn nhiều hơn 1 giây (4 giây) -> giữ đủ 4 giây sau khi rời.
        app.on(20_000, Msg::Event(Event::Notice(mk_notice(2, "Discord", "Minh", "Tin 2"))));
        app.on(22_000, Msg::Do(0, Action::PillEnter));
        app.on(25_000, Msg::Do(0, Action::PillLeave));
        app.on(28_999, Msg::Event(Event::Wake));
        assert!(matches!(app.pill, Pill::Notice(_)));
        app.on(29_000, Msg::Event(Event::Wake));
        assert_eq!(app.pill, Pill::Date);
    }

    // ---- Ưu tiên pill ----

    #[test]
    fn replacement_notice_cancels_stale_reply() {
        let mut app = mk_app();
        let mut n = mk_notice(7, "Chat", "Lan", "A");
        let toast = std::sync::Arc::make_mut(&mut n.toast);
        toast.inputs.push(ToastInput { id: "msg".into(), ..Default::default() });
        toast.buttons.push(ToastButton {
            label: "Send".into(), input: Some("msg".into()), style: String::new(),
            target: Activation::Callback { clsid: 1, args: String::new(), background: false },
        });
        app.on(0, Msg::Event(Event::Notice(n)));
        app.on(1, Msg::Do(0, Action::NoticeButton(7, 0)));
        assert_eq!(app.reply_id(), Some(7));
        app.on(2, Msg::Event(Event::Notice(mk_notice(7, "Other", "An", "B"))));
        let fx = app.on(3, Msg::Do(0, Action::NoticeEdit(0, "abc".into(), true)));
        assert!(app.reply_id().is_none() && app.reply_values.is_empty());
        assert!(!fx.iter().any(|e| matches!(e, Effect::InvokeNotice(..))));
    }

    #[test]
    fn reply_stays_bound_to_original_notice_until_escape_or_removal() {
        let mut app = mk_app();
        let mut n = mk_notice(7,"Chat","Lan","A");
        let toast = std::sync::Arc::make_mut(&mut n.toast);
        toast.inputs.push(ToastInput { id:"msg".into(), ..Default::default() });
        toast.buttons.push(ToastButton { label:"Send".into(), input:Some("msg".into()), style:String::new(),
            target: Activation::Callback { clsid:1, args:String::new(),background:false } });
        app.on(0,Msg::Event(Event::Notice(n.clone())));
        app.on(1,Msg::Do(0,Action::PillEnter));
        app.on(500,Msg::Event(Event::Wake));
        assert_eq!(app.reply_id(),Some(7));
        assert!(!app.open.as_ref().unwrap().held);
        app.on(501,Msg::Do(0,Action::PillClick));
        app.on(502,Msg::Do(0,Action::NoticeEdit(0,"abc".into(),false)));
        app.on(503,Msg::Do(0,Action::PillLeave));
        app.on(70000,Msg::Event(Event::Notice(mk_notice(8,"Chat","An","B"))));
        assert_eq!(app.reply_id(),Some(7));
        assert_eq!(app.reply_values,["abc"]);
        assert!(matches!(app.pill,Pill::Notice(ref n) if n.id==7));
        let fx=app.on(70001,Msg::Do(0,Action::NoticeEdit(0,"abc".into(),true)));
        assert!(fx.iter().any(|e| matches!(e,Effect::InvokeNotice(n,0,v) if n.id==7 && v==&["abc"])));
        let second = app.on(70001, Msg::Do(0, Action::NoticeButton(7, 0)));
        assert!(!second.iter().any(|e| matches!(e, Effect::InvokeNotice(..))));
        app.on(70002,Msg::Do(0,Action::Back));
        assert!(app.open.is_none() && app.reply_values.is_empty());
        app.on(70003,Msg::Event(Event::Notices(vec![])));
        assert!(!matches!(app.pill,Pill::Notice(_)));
    }

    #[test]
    fn calls_preempt_and_reminders_survive_queue_ttl() {
        let mut app = mk_app();
        for (id,scenario) in [(1,"reminder"),(2,"incomingCall")] {
            let mut n = mk_notice(id,"Chat","Lan","A");
            std::sync::Arc::make_mut(&mut n.toast).scenario = scenario.into();
            app.on(id as u64,Msg::Event(Event::Notice(n)));
        }
        app.on(100000,Msg::Event(Event::Wake));
        assert!(matches!(app.pill,Pill::Notice(ref n) if n.id==2));
        app.on(100001,Msg::Do(0,Action::NoticeClose(2)));
        assert!(matches!(app.pill,Pill::Notice(ref n) if n.id==1));
    }

    #[test]
    fn notice_burst_keeps_fifo_beyond_thirty_seconds() {
        let mut app = mk_app();
        for id in 1..=8 {
            app.on(0, Msg::Event(Event::Notice(mk_notice(id, "Chat", "Tin", &format!("Lần {id}")))));
        }
        for id in 1..=8 {
            app.on(u64::from(id - 1) * 6000, Msg::Event(Event::Wake));
            assert!(matches!(&app.pill, Pill::Notice(n) if n.id == id));
        }
    }

    #[test]
    fn pill_priority_preemption_requeue_and_30s_expiry() {
        let mut app = mk_app();
        app.on(0, Msg::Event(Event::Agents(Some(vec![mk_agent("a", AgentState::Running, 10_000, false)]))));

        // Notice (mục 5, 6 giây) ở 0.
        app.on(0, Msg::Event(Event::Notice(mk_notice(1, "Discord", "Minh", "Xin chào"))));
        assert!(matches!(app.pill, Pill::Notice(_)));

        // Ở 2_000 (còn 4 giây), AgentDone (mục 4, 6 giây) đến -> thay ngay.
        app.on(2_000, Msg::Event(Event::Agents(Some(vec![mk_agent("a", AgentState::Done, 10_002, false)]))));
        assert!(matches!(app.pill, Pill::AgentDone(_)));

        // Hết 6 giây ở 8_000 -> Notice quay lại với đúng 4 giây còn lại (tới 12_000).
        app.on(8_000, Msg::Event(Event::Wake));
        assert!(matches!(app.pill, Pill::Notice(ref n) if n.id == 1));
        app.on(11_999, Msg::Event(Event::Wake));
        assert!(matches!(app.pill, Pill::Notice(ref n) if n.id == 1));
        app.on(12_000, Msg::Event(Event::Wake));
        assert_eq!(app.pill, Pill::Date);

        // Bằng ưu tiên -> xếp hàng.
        app.on(20_000, Msg::Event(Event::Notice(mk_notice(10, "Discord", "A", "Một"))));
        app.on(21_000, Msg::Event(Event::Notice(mk_notice(11, "Discord", "B", "Hai"))));
        assert!(matches!(app.pill, Pill::Notice(ref n) if n.id == 10));
        app.on(26_000, Msg::Event(Event::Wake));
        assert!(matches!(app.pill, Pill::Notice(ref n) if n.id == 11));
        app.on(32_000, Msg::Event(Event::Wake));
        assert_eq!(app.pill, Pill::Date);

        // Thấp hơn và chờ quá 30 giây -> bị bỏ.
        app.on(40_000, Msg::Event(Event::Notice(mk_notice(20, "Google", "Mã", "Mã xác minh của bạn là 482913"))));
        assert!(matches!(app.pill, Pill::Code { .. }));
        app.on(41_000, Msg::Event(Event::Notice(mk_notice(21, "Discord", "C", "Chờ quá lâu"))));
        app.on(100_000, Msg::Event(Event::Wake));
        assert_eq!(app.pill, Pill::Date);
    }

    #[test]
    fn pill_code_expires_at_absolute_60s_and_click_copies_with_said() {
        let mut app = mk_app();
        app.on(1_000, Msg::Event(Event::Notice(mk_notice(1, "Google", "Đăng nhập", "Mã xác minh của bạn là 482913"))));
        assert_eq!(app.pill, Pill::Code { app: "Google".into(), code: "482913".into(), ends: 61_000 });

        // Mã thứ 2 đến ở 10_000 -> hết hạn tuyệt đối lúc 70_000.
        app.on(10_000, Msg::Event(Event::Notice(mk_notice(2, "GitHub", "Login", "OTP: 7391"))));
        assert!(matches!(app.pill, Pill::Code { ref code, .. } if code == "482913"));

        // App khác đang giữ clipboard -> báo lỗi rồi hiện lại đúng mã đó.
        let fx = app.on(18_000, Msg::Do(0, Action::PillClick));
        assert!(fx.contains(&Effect::CopyText("482913".into())));
        assert!(matches!(app.pill, Pill::Code { ref code, .. } if code == "482913"));
        app.on(18_000, Msg::Event(Event::Copied("482913".into(), false)));
        assert_eq!(app.pill, Pill::Said("Chưa chép được, bấm lại".into()));
        // Bấm lại ngay lúc đang báo lỗi cũng phải chép, không mở bảng.
        let fx = app.on(18_100, Msg::Do(0, Action::PillClick));
        assert!(fx.contains(&Effect::CopyText("482913".into())));
        assert_eq!(app.open, None);
        app.on(19_300, Msg::Event(Event::Wake));
        assert!(matches!(app.pill, Pill::Code { ref code, .. } if code == "482913"));

        // Bấm chép mã đầu ở 20_000 -> CopyText + "Đã chép mã" 1,3 giây.
        let fx = app.on(20_000, Msg::Do(0, Action::PillClick));
        assert!(fx.contains(&Effect::CopyText("482913".into())));
        // Kết quả của một mã khác không được làm mất mã đang hiện.
        app.on(20_000, Msg::Event(Event::Copied("000000".into(), true)));
        assert_eq!(app.state.pill.code(), Some("482913"));
        app.on(20_000, Msg::Event(Event::Copied("482913".into(), true)));
        assert_eq!(app.pill, Pill::Said("Đã chép mã".into()));

        app.on(21_299, Msg::Event(Event::Wake));
        assert_eq!(app.pill, Pill::Said("Đã chép mã".into()));

        // Hết 1,3 giây -> hiện mã thứ 2 với mốc tuyệt đối 70_000 (không phải 21_300 + 60_000).
        app.on(21_300, Msg::Event(Event::Wake));
        assert_eq!(app.pill, Pill::Code { app: "GitHub".into(), code: "7391".into(), ends: 70_000 });

        app.on(69_999, Msg::Event(Event::Wake));
        assert!(matches!(app.pill, Pill::Code { .. }));
        app.on(70_000, Msg::Event(Event::Wake));
        assert_eq!(app.pill, Pill::Date);
    }

    #[test]
    fn pill_alphanumeric_code_keeps_uppercase_when_shown_and_copied() {
        let mut app = mk_app();
        app.on(1_000, Msg::Event(Event::Notice(mk_notice(1, "GitHub", "Đăng nhập", "Mã xác minh của bạn là 7KQ-2XM"))));
        assert_eq!(app.pill, Pill::Code { app: "GitHub".into(), code: "7KQ2XM".into(), ends: 61_000 });
        let fx = app.on(2_000, Msg::Do(0, Action::PillClick));
        assert!(fx.contains(&Effect::CopyText("7KQ2XM".into())));
    }

    #[test]
    fn phone_link_dedups_within_10_minutes_keeps_desktop_app_and_allows_other_apps_twice() {
        let mut app = mk_app();
        let pl = |id, title: &str, body: &str, at| Notice {
            toast: Default::default(),
            id,
            app_id: "Microsoft.YourPhone_8wekyb3d8bbwe!App".into(),
            app: "Phone Link".into(),
            icon: None,
            title: title.into(),
            body: body.into(),
            at,
        };
        let desk = |id, app_name: &str, title: &str, body: &str, at| Notice {
            toast: Default::default(),
            id,
            app_id: app_name.to_lowercase(),
            app: app_name.into(),
            icon: None,
            title: title.into(),
            body: body.into(),
            at,
        };

        // 1. Phone Link tới trước, app trên máy tới sau (khác khoảng trắng thừa): chỉ hiện 1 tin trên pill, danh sách giữ app trên máy.
        app.on(1_000, Msg::Event(Event::Notice(pl(1, "Minh  ", "Đi  ăn\nkhông?", 10_000))));
        assert!(matches!(&app.pill, Pill::Notice(n) if n.id == 1));
        app.on(8_000, Msg::Event(Event::Wake));
        assert_eq!(app.pill, Pill::Date);

        app.on(9_000, Msg::Event(Event::Notice(desk(2, "Zalo", "Minh", "Đi ăn không?", 10_008))));
        assert_eq!(app.pill, Pill::Date, "trùng Phone Link trong 10 phút không được hiện lại trên pill");
        assert_eq!(app.notices.len(), 1);
        assert_eq!(app.notices[0].id, 2, "danh sách phải giữ bản của app trên máy");
        assert_eq!(app.notices[0].app, "Zalo");

        // 2. App trên máy tới trước, Phone Link tới sau (trong 10 phút): bỏ qua Phone Link, vẫn giữ app trên máy.
        app.on(20_000, Msg::Event(Event::Notice(desk(3, "Telegram", "Lan", "Gửi file nhé", 10_020))));
        assert!(matches!(&app.pill, Pill::Notice(n) if n.id == 3));
        app.on(27_000, Msg::Event(Event::Wake));
        app.on(28_000, Msg::Event(Event::Notice(pl(4, " Lan ", "Gửi   file nhé", 10_620))));
        assert_eq!(app.pill, Pill::Date);
        assert_eq!(app.notices.iter().filter(|n| n.title.trim() == "Lan").count(), 1);
        assert!(app.notices.iter().any(|n| n.id == 3));

        // 3. Phone Link gửi lại cùng tin sau hơn 10 phút (601 giây): được tính là tin mới.
        app.on(30_000, Msg::Event(Event::Notice(pl(5, "Lan", "Gửi file nhé", 10_621))));
        assert!(matches!(&app.pill, Pill::Notice(n) if n.id == 5));
        app.on(37_000, Msg::Event(Event::Wake));

        // 4. Phone Link tự gửi lại chính nó trong 10 phút: chỉ hiện một.
        app.on(38_000, Msg::Event(Event::Notice(pl(6, "Lan", "Gửi  file\nnhé", 10_700))));
        assert_eq!(app.pill, Pill::Date);

        // 5. App khác (không phải Phone Link) gửi 2 tin giống hệt nhau: vẫn hiện đủ cả 2.
        app.on(40_000, Msg::Event(Event::Notice(desk(7, "Discord", "Hùng", "OK", 10_710))));
        assert!(matches!(&app.pill, Pill::Notice(n) if n.id == 7));
        app.on(47_000, Msg::Event(Event::Wake));
        app.on(48_000, Msg::Event(Event::Notice(desk(8, "Discord", "Hùng", "OK", 10_718))));
        assert!(matches!(&app.pill, Pill::Notice(n) if n.id == 8));
        assert_eq!(app.notices.iter().filter(|n| n.app == "Discord" && n.body == "OK").count(), 2);

        // 6. Event::Notices cũng khử trùng Phone Link và ưu tiên app trên máy.
        app.on(
            50_000,
            Msg::Event(Event::Notices(vec![
                pl(10, "Tùng", "Chiều gặp", 11_005),
                desk(11, "Zalo", "Tùng", "Chiều  gặp", 11_000),
            ])),
        );
        assert_eq!(app.notices.len(), 1);
        assert_eq!(app.notices[0].id, 11);
    }

    #[test]
    fn pill_notice_seconds_controls_duration_between_3_and_15_seconds() {
        let mut app = mk_app();
        app.config.pill.notice_seconds = 3;
        app.on(1_000, Msg::Event(Event::Notice(mk_notice(1, "Discord", "An", "Nhanh"))));
        assert!(matches!(&app.pill, Pill::Notice(n) if n.id == 1));
        app.on(3_999, Msg::Event(Event::Wake));
        assert!(matches!(&app.pill, Pill::Notice(n) if n.id == 1));
        app.on(4_000, Msg::Event(Event::Wake));
        assert_eq!(app.pill, Pill::Date);

        app.config.pill.notice_seconds = 15;
        app.on(10_000, Msg::Event(Event::Notice(mk_notice(2, "Discord", "An", "Lâu"))));
        app.on(24_999, Msg::Event(Event::Wake));
        assert!(matches!(&app.pill, Pill::Notice(n) if n.id == 2));
        app.on(25_000, Msg::Event(Event::Wake));
        assert_eq!(app.pill, Pill::Date);
    }

    #[test]
    fn pill_download_priority_yields_to_media_after_5s_and_done_reveals_file() {
        let mut app = mk_app();
        let dl = |bytes, speed| ActiveDownload { name: "ubuntu.iso".into(), bytes, speed };

        // 1. Không có nhạc: đang tải hiện trên pill lâu hơn 5 giây vẫn giữ.
        app.on(1_000, Msg::Event(Event::Downloads(vec![dl(10_000_000, 2_000_000)])));
        assert!(matches!(&app.pill, Pill::Download(list) if list.len() == 1));
        app.on(10_000, Msg::Event(Event::Wake));
        assert!(matches!(&app.pill, Pill::Download(_)));

        // Tin quan trọng hơn (mã đăng nhập, thông báo) đứng trước đang tải.
        app.on(11_000, Msg::Event(Event::Notice(mk_notice(1, "Discord", "An", "Tin mới"))));
        assert!(matches!(&app.pill, Pill::Notice(_)));
        app.on(17_000, Msg::Event(Event::Wake));
        assert!(matches!(&app.pill, Pill::Download(_)), "hết thông báo thì quay về đang tải");

        // Xong tải: dừng danh sách đang tải, báo tải xong, bấm vào thì mở thư mục chọn sẵn file.
        app.on(18_000, Msg::Event(Event::Downloads(vec![])));
        app.on(
            18_000,
            Msg::Event(Event::DownloadDone(DownloadDone {
                name: "ubuntu.iso".into(),
                path: r"C:\Users\u\Downloads\ubuntu.iso".into(),
            })),
        );
        assert!(matches!(&app.pill, Pill::DownloadDone(d) if d.name == "ubuntu.iso"));
        let fx = app.on(19_000, Msg::Do(0, Action::PillClick));
        assert!(fx.contains(&Effect::RevealFile(r"C:\Users\u\Downloads\ubuntu.iso".into())));
        assert_eq!(app.pill, Pill::Date);

        // 2. Đang phát nhạc: file mới tải đứng trước nhạc đúng 5 giây đầu rồi nhường nhạc.
        let media = mk_media(true);
        app.on(30_000, Msg::Event(Event::Media(Some(media.clone()))));
        assert_eq!(app.pill, Pill::Media(media.clone()));

        let fx = app.on(31_000, Msg::Event(Event::Downloads(vec![dl(5_000_000, 1_000_000)])));
        assert!(matches!(&app.pill, Pill::Download(_)));
        assert!(fx.contains(&Effect::Wake(Some(36_000))), "phải hẹn thức lúc đủ 5 giây để nhường nhạc");
        app.on(35_999, Msg::Event(Event::Wake));
        assert!(matches!(&app.pill, Pill::Download(_)));
        app.on(36_000, Msg::Event(Event::Wake));
        assert_eq!(app.pill, Pill::Media(media));

        // 3. Tắt `download_notices`: không hiện tải file hay tải xong.
        let mut cfg = app.config.clone();
        cfg.pill.download_notices = false;
        app.on(40_000, Msg::Event(Event::Config(Box::new(cfg))));
        app.on(41_000, Msg::Event(Event::Media(None)));
        app.on(42_000, Msg::Event(Event::Downloads(vec![dl(1_000, 500)])));
        assert_eq!(app.pill, Pill::Date);
        app.on(
            43_000,
            Msg::Event(Event::DownloadDone(DownloadDone { name: "a.zip".into(), path: r"C:\a.zip".into() })),
        );
        assert_eq!(app.pill, Pill::Date);
    }

    #[test]
    fn away_stops_reading_details_of_the_open_card() {
        let mut app = mk_app();
        app.on(0, Msg::Do(0, Action::Open(Place::Card(Card::Machine(Tab::Gpu)))));
        assert!(app.on(1_000, Msg::Event(Event::Away(true))).contains(&Effect::WatchDetail(None)));
        // Đổi thẻ lúc đang khoá máy cũng không được đọc.
        let fx = app.on(1_500, Msg::Do(0, Action::Open(Place::Card(Card::Machine(Tab::Ram)))));
        assert!(fx.contains(&Effect::WatchDetail(None)));
        assert!(app.on(2_000, Msg::Event(Event::Away(false))).contains(&Effect::WatchDetail(Some(Tab::Ram))));
    }

    #[test]
    fn pill_focus_session_allows_1_2_3_and_drops_4_5_without_backlog() {
        let mut app = mk_app();
        app.on(
            0,
            Msg::Event(Event::Agents(Some(vec![
                mk_agent("a", AgentState::Running, 10_000, false),
                mk_agent("b", AgentState::Running, 10_000, false),
            ]))),
        );
        app.on(0, Msg::Do(0, Action::StartTimer(TimerKind::Focus, 10)));
        assert!(matches!(app.pill, Pill::Timer(Timer { kind: TimerKind::Focus, .. })));

        // Mục 5 (Notice) và mục 4 (AgentDone) bị bỏ ngay.
        app.on(1_000, Msg::Event(Event::Notice(mk_notice(1, "Discord", "Minh", "Ping"))));
        assert!(matches!(app.pill, Pill::Timer(_)));
        app.on(2_000, Msg::Event(Event::Agents(Some(vec![
            mk_agent("a", AgentState::Done, 10_002, false),
            mk_agent("b", AgentState::Running, 10_000, false),
        ]))));
        assert!(matches!(app.pill, Pill::Timer(_)));

        // Mục 3 (AgentWaiting) vẫn hiện.
        app.on(3_000, Msg::Event(Event::Agents(Some(vec![
            mk_agent("a", AgentState::Done, 10_002, false),
            mk_agent("b", AgentState::WaitingCommand, 10_003, false),
        ]))));
        assert!(matches!(app.pill, Pill::AgentWaiting(_)));
        app.on(13_000, Msg::Event(Event::Wake));
        assert!(matches!(app.pill, Pill::Timer(_)));

        // Mục 1 (Code) vẫn hiện.
        app.on(14_000, Msg::Event(Event::Notice(mk_notice(2, "Google", "", "OTP: 7391"))));
        assert!(matches!(app.pill, Pill::Code { .. }));
        app.on(15_000, Msg::Do(0, Action::PillClick));
        app.on(15_000, Msg::Event(Event::Copied("7391".into(), true)));
        app.on(16_300, Msg::Event(Event::Wake));
        assert!(matches!(app.pill, Pill::Timer(_)));

        // Dừng phiên tập trung -> không dồn mục 4, 5 đã bị bỏ.
        app.on(20_000, Msg::Do(0, Action::StopTimer));
        assert_eq!(app.pill, Pill::Date);

        // Mục 2 (TimeUp) của phiên tập trung vẫn hiện.
        app.on(30_000, Msg::Do(0, Action::StartTimer(TimerKind::Focus, 1)));
        app.on(90_000, Msg::Event(Event::Wake));
        assert_eq!(app.pill, Pill::TimeUp(TimerKind::Focus));
    }

    #[test]
    fn pill_volume_shows_1_3s_returns_previous_and_hidden_when_panel_open() {
        let mut app = mk_app();
        let media = mk_media(true);
        app.on(0, Msg::Event(Event::Media(Some(media.clone()))));
        app.on(0, Msg::Event(Event::Volume(Volume { level: 50, muted: false })));
        assert_eq!(app.pill, Pill::Media(media.clone()));

        app.on(1_000, Msg::Do(0, Action::Scroll(1)));
        assert_eq!(app.pill, Pill::Volume(Volume { level: 52, muted: false }));
        app.on(2_299, Msg::Event(Event::Wake));
        assert_eq!(app.pill, Pill::Volume(Volume { level: 52, muted: false }));
        app.on(2_300, Msg::Event(Event::Wake));
        assert_eq!(app.pill, Pill::Media(media.clone()));

        // Bảng đang mở -> không hiện Pill::Volume.
        app.on(3_000, Msg::Do(0, Action::Open(Place::Panel(Page::Home))));
        let fx = app.on(3_100, Msg::Do(0, Action::Scroll(1)));
        assert!(fx.contains(&Effect::SetVolume(54)));
        assert_eq!(app.pill, Pill::Media(media));
    }

    #[test]
    fn pill_media_playing_vs_paused_falls_back_to_date() {
        let mut app = mk_app();
        assert_eq!(app.pill, Pill::Date);

        let playing = mk_media(true);
        app.on(100, Msg::Event(Event::Media(Some(playing.clone()))));
        assert_eq!(app.pill, Pill::Media(playing));

        app.on(200, Msg::Event(Event::Media(Some(mk_media(false)))));
        assert_eq!(app.pill, Pill::Date);

        app.on(300, Msg::Event(Event::Media(None)));
        assert_eq!(app.pill, Pill::Date);
    }

    // ---- Agent ----

    #[test]
    fn agent_newly_waiting_shows_10s_and_keeps_waiting_dot() {
        let mut app = mk_app();
        app.on(0, Msg::Event(Event::Agents(Some(vec![mk_agent("a", AgentState::Running, 10_000, false)]))));
        assert!(!app.waiting);
        assert_eq!(app.pill, Pill::Date);

        app.on(1_000, Msg::Event(Event::Agents(Some(vec![mk_agent("a", AgentState::WaitingCommand, 10_001, false)]))));
        assert!(app.waiting);
        assert!(matches!(app.pill, Pill::AgentWaiting(ref a) if a.id == "a"));

        app.on(10_999, Msg::Event(Event::Wake));
        assert!(matches!(app.pill, Pill::AgentWaiting(_)));
        app.on(11_000, Msg::Event(Event::Wake));
        assert_eq!(app.pill, Pill::Date);
        assert!(app.waiting);

        app.on(12_000, Msg::Event(Event::Agents(Some(vec![mk_agent("a", AgentState::Running, 10_012, false)]))));
        assert!(!app.waiting);
    }

    #[test]
    fn agent_first_list_does_not_announce_done_but_sets_waiting_dot() {
        let mut app = mk_app();
        let fx = app.on(
            0,
            Msg::Event(Event::Agents(Some(vec![
                mk_agent("done", AgentState::Done, 9_900, false),
                mk_agent("wait", AgentState::WaitingInput, 9_950, false),
            ]))),
        );
        assert_eq!(app.pill, Pill::Date);
        assert!(app.waiting);
        assert!(!fx.iter().any(|e| matches!(e, Effect::RefreshQuota(Why::AgentFinished))));
    }

    #[test]
    fn agent_child_only_announces_when_waiting_and_finish_refreshes_quota() {
        let mut app = mk_app();
        app.on(
            0,
            Msg::Event(Event::Agents(Some(vec![
                mk_agent("sub", AgentState::Running, 10_000, true),
                mk_agent("main1", AgentState::Running, 10_000, false),
                mk_agent("main2", AgentState::Running, 10_000, false),
            ]))),
        );

        // Thread con chờ duyệt -> báo trên pill.
        app.on(
            1_000,
            Msg::Event(Event::Agents(Some(vec![
                mk_agent("sub", AgentState::WaitingCommand, 10_001, true),
                mk_agent("main1", AgentState::Running, 10_000, false),
                mk_agent("main2", AgentState::Running, 10_000, false),
            ]))),
        );
        assert!(matches!(app.pill, Pill::AgentWaiting(ref a) if a.id == "sub"));
        app.on(11_000, Msg::Event(Event::Wake));
        assert_eq!(app.pill, Pill::Date);

        // Thread con xong -> không báo AgentDone, nhưng vẫn RefreshQuota(AgentFinished).
        let fx = app.on(
            12_000,
            Msg::Event(Event::Agents(Some(vec![
                mk_agent("sub", AgentState::Done, 10_012, true),
                mk_agent("main1", AgentState::Running, 10_000, false),
                mk_agent("main2", AgentState::Running, 10_000, false),
            ]))),
        );
        assert_eq!(app.pill, Pill::Date);
        assert!(fx.contains(&Effect::RefreshQuota(Why::AgentFinished)));

        // Thread chính lỗi -> báo AgentDone + RefreshQuota(AgentFinished).
        let fx = app.on(
            13_000,
            Msg::Event(Event::Agents(Some(vec![
                mk_agent("sub", AgentState::Done, 10_012, true),
                mk_agent("main1", AgentState::Failed, 10_013, false),
                mk_agent("main2", AgentState::Running, 10_000, false),
            ]))),
        );
        assert!(matches!(app.pill, Pill::AgentDone(ref a) if a.id == "main1"));
        assert!(fx.contains(&Effect::RefreshQuota(Why::AgentFinished)));

        // Thread chính xong -> báo AgentDone + RefreshQuota(AgentFinished).
        app.on(19_000, Msg::Event(Event::Wake));
        let fx = app.on(
            20_000,
            Msg::Event(Event::Agents(Some(vec![
                mk_agent("sub", AgentState::Done, 10_012, true),
                mk_agent("main1", AgentState::Failed, 10_013, false),
                mk_agent("main2", AgentState::Done, 10_020, false),
            ]))),
        );
        assert!(matches!(app.pill, Pill::AgentDone(ref a) if a.id == "main2"));
        assert!(fx.contains(&Effect::RefreshQuota(Why::AgentFinished)));
    }

    #[test]
    fn agent_list_filters_30min_sorts_waiting_first_and_limits_to_5() {
        let mut app = mk_app(); // unix = 10_000
        app.on(
            0,
            Msg::Event(Event::Agents(Some(vec![
                mk_agent("old_done", AgentState::Done, 10_000 - 1_801, false),
                mk_agent("done_recent", AgentState::Done, 10_000 - 600, false),
                mk_agent("run1", AgentState::Running, 10_000 - 200, false),
                mk_agent("wait1", AgentState::WaitingCommand, 10_000 - 300, false),
                mk_agent("fail_recent", AgentState::Failed, 10_000 - 300, false),
                mk_agent("run2", AgentState::Running, 10_000 - 50, false),
                mk_agent("wait2", AgentState::WaitingInput, 10_000 - 10, false),
            ]))),
        );
        let list = app.agents.as_ref().expect("agents list");
        let ids: Vec<&str> = list.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(ids, vec!["wait2", "wait1", "run2", "run1", "fail_recent"]);
    }

    // ---- Thông báo ----

    #[test]
    fn notice_filters_ignored_apps_t3code_and_promotes_otp_to_priority_1() {
        let mut cfg = Config::default();
        cfg.pill.ignored_apps = vec!["Slack".into()];
        cfg.t3code.enabled = true;
        let mut app = App::new(cfg, Saved::default());
        app.on(0, Msg::Event(Event::Clock(mk_clock(10_000))));

        app.on(100, Msg::Event(Event::Notice(mk_notice(1, "Slack", "Team", "Tin nhắn"))));
        assert_eq!(app.pill, Pill::Date);

        app.on(200, Msg::Event(Event::Notice(mk_notice(2, "T3 Code Nightly", "Agent", "Xong rồi"))));
        assert_eq!(app.pill, Pill::Date);

        // Thông báo thường rồi tới thông báo có mã -> mã đè ngay (mục 1).
        app.on(300, Msg::Event(Event::Notice(mk_notice(3, "Discord", "Minh", "Hẹn 7 giờ"))));
        assert!(matches!(app.pill, Pill::Notice(ref n) if n.id == 3));
        app.on(400, Msg::Event(Event::Notice(mk_notice(4, "Google", "Xác minh", "OTP: 7391"))));
        assert!(matches!(app.pill, Pill::Code { ref code, .. } if code == "7391"));

        // Tắt T3 Code thì thông báo "T3 Code" hiện bình thường.
        let mut cfg2 = Config::default();
        cfg2.t3code.enabled = false;
        let mut app2 = App::new(cfg2, Saved::default());
        app2.on(0, Msg::Event(Event::Clock(mk_clock(10_000))));
        app2.on(100, Msg::Event(Event::Notice(mk_notice(5, "T3 Code", "Agent", "Xong rồi"))));
        assert!(matches!(app2.pill, Pill::Notice(ref n) if n.id == 5));
    }

    // ---- Hẹn giờ ----

    #[test]
    fn timer_start_saves_wakes_per_second_only_when_visible_and_chimes_once() {
        let mut app = mk_app(); // unix = 10_000 at now = 0
        let fx = app.on(0, Msg::Do(0, Action::StartTimer(TimerKind::Timer, 10)));
        assert_eq!(
            app.saved.timer,
            Some(Timer { kind: TimerKind::Timer, ends_at: 10_600, total: 600 })
        );
        assert!(fx.iter().any(|e| matches!(e, Effect::Save(s) if s.timer == app.saved.timer)));
        assert!(matches!(app.pill, Pill::Timer(_)));
        // Đang hiện trên pill -> hẹn mỗi giây (1_000).
        assert_eq!(wakes(&fx), vec![Some(1_000)]);

        // Bị che bởi Notice (6 giây) và bảng đang đóng -> không hẹn mỗi giây, hẹn lúc hết Notice (7_000).
        let fx = app.on(1_000, Msg::Event(Event::Notice(mk_notice(1, "Discord", "A", "Che pill"))));
        assert_eq!(wakes(&fx), vec![Some(7_000)]);

        // Nếu mở trang Hẹn giờ trong bảng dù pill bị che -> lại hẹn mỗi giây!
        let fx = app.on(2_000, Msg::Do(0, Action::Open(Place::Panel(Page::Timer))));
        assert_eq!(wakes(&fx), vec![Some(3_000)]);
        app.on(2_500, Msg::Do(0, Action::Dismiss));

        // Tới giờ (600_000 ms) -> TimeUp + Chime đúng một lần.
        let fx = app.on(600_000, Msg::Event(Event::Wake));
        assert_eq!(app.pill, Pill::TimeUp(TimerKind::Timer));
        assert_eq!(app.saved.timer, None);
        assert_eq!(fx.iter().filter(|e| matches!(e, Effect::Chime)).count(), 1);
        assert!(fx.iter().any(|e| matches!(e, Effect::Save(s) if s.timer.is_none())));

        // Wake thừa sau đó không kêu lần hai.
        let fx = app.on(601_000, Msg::Event(Event::Wake));
        assert!(!fx.contains(&Effect::Chime));
    }

    #[test]
    fn timer_overdue_over_60s_on_resume_drops_no_chime_and_clock_jump_3h_chimes_once() {
        // Mở máy lại với timer đã quá giờ hơn 60 giây -> bỏ hẹn giờ, không kêu.
        let saved = Saved {
            timer: Some(Timer { kind: TimerKind::Timer, ends_at: 10_000, total: 600 }),
            ..Default::default()
        };
        let mut app = App::new(Config::default(), saved);
        let fx = app.on(0, Msg::Event(Event::Clock(mk_clock(10_061))));
        assert_eq!(app.saved.timer, None);
        assert_eq!(app.pill, Pill::Date);
        assert!(!fx.contains(&Effect::Chime));
        assert!(fx.iter().any(|e| matches!(e, Effect::Save(s) if s.timer.is_none())));

        // Ngủ quên quá 60 giây lúc đang chạy -> bỏ hẹn giờ, không kêu.
        let mut app_sleep = mk_app();
        app_sleep.on(0, Msg::Do(0, Action::StartTimer(TimerKind::Timer, 10))); // ends_at = 10_600
        let fx = app_sleep.on(700_000, Msg::Event(Event::Clock(mk_clock(10_700))));
        assert_eq!(app_sleep.saved.timer, None);
        assert_eq!(app_sleep.pill, Pill::Date);
        assert!(!fx.contains(&Effect::Chime));

        // Đồng hồ hệ thống nhảy tới 3 giờ -> kêu đúng một lần.
        let mut app_jump = mk_app();
        app_jump.on(0, Msg::Do(0, Action::StartTimer(TimerKind::Timer, 10))); // ends_at = 10_600
        let fx = app_jump.on(5_000, Msg::Event(Event::Clock(mk_clock(10_000 + 3 * 3600))));
        assert_eq!(app_jump.pill, Pill::TimeUp(TimerKind::Timer));
        assert_eq!(app_jump.saved.timer, None);
        assert_eq!(fx.iter().filter(|e| matches!(e, Effect::Chime)).count(), 1);

        let fx2 = app_jump.on(6_000, Msg::Event(Event::Wake));
        assert!(!fx2.contains(&Effect::Chime));
    }

    // ---- Ứng dụng ----

    #[test]
    fn bar_labels_split_windows_without_losing_a_pin() {
        let mut app = mk_app();
        app.apps = vec![mk_entry("a", vec![mk_win(1, false), mk_win(2, true)]), mk_entry("b", vec![])];
        assert_eq!(app.bar_slots().len(), 2);
        app.config.dock.split_windows = true;
        let slots = app.bar_slots();
        assert_eq!(slots.len(), 3);
        assert!(matches!(slots[1], BarItem::Window(_, w) if w.id == 2));
        assert!(!slots[2].running());
    }

    #[test]
    fn bar_middle_uses_most_recent_window() {
        let mut app = mk_app();
        let mut recent = mk_win(22, false);
        recent.used = 50;
        app.on(0, Msg::Event(Event::Apps(vec![mk_entry("multi", vec![mk_win(11, false), recent])])));
        let press = Msg::Do(0, Action::AppMiddle("multi".into()));
        assert!(app.on(1, press.clone()).contains(&Effect::Launch("multi".into())));
        app.config.dock.middle_click_closes = true;
        assert!(app.on(2, press).contains(&Effect::CloseWindow(22)));
        assert!(app.on(3, Msg::Do(0, Action::WindowClose(11))).contains(&Effect::CloseWindow(11)));
        assert!(app.on(4, Msg::Do(0, Action::AppClose("multi".into()))).contains(&Effect::CloseApp(vec![11, 22])));
    }

    #[test]
    fn app_click_launch_activate_minimize_and_toggle_windows() {
        let mut app = mk_app();
        app.on(
            0,
            Msg::Event(Event::Apps(vec![
                mk_entry("closed", vec![]),
                mk_entry("one_inactive", vec![mk_win(1, false)]),
                mk_entry("one_active", vec![mk_win(2, true)]),
                mk_entry("multi", vec![mk_win(10, false), mk_win(11, false)]),
            ])),
        );

        assert_eq!(app.on(10, Msg::Do(0, Action::AppClick("closed".into()))), vec![Effect::Launch("closed".into())]);
        assert_eq!(app.on(20, Msg::Do(0, Action::AppClick("one_inactive".into()))), vec![Effect::Activate(1)]);
        assert_eq!(app.on(30, Msg::Do(0, Action::AppClick("one_active".into()))), vec![Effect::Minimize(2)]);

        app.on(40, Msg::Do(0, Action::AppClick("multi".into())));
        assert_eq!(app.open, Some(Open { monitor: 0, place: Place::Card(Card::Windows("multi".into())), held: true }));
        app.on(50, Msg::Do(0, Action::AppClick("multi".into())));
        assert_eq!(app.open, None);
    }

    /// Bấm dồn dập: danh sách cửa sổ chưa kịp cập nhật thì mỗi cú bấm vẫn phải đảo chiều, không bị nuốt.
    #[test]
    fn quick_clicks_always_toggle() {
        let mut app = mk_app();
        let list = |active| Msg::Event(Event::Apps(vec![mk_entry("a", vec![mk_win(1, active)]), mk_entry("b", vec![mk_win(2, false)])]));
        app.on(0, list(true));
        let click = |app: &mut App, at, id: &str| app.on(at, Msg::Do(0, Action::AppClick(id.into())));
        assert_eq!(click(&mut app, 100, "a"), vec![Effect::Minimize(1)]);
        assert_eq!(click(&mut app, 180, "a"), vec![Effect::Activate(1)]);
        // Tin cũ tới muộn, lúc cửa sổ còn đang thu nhỏ, không được làm sai cú bấm sau.
        app.on(200, list(false));
        assert_eq!(click(&mut app, 260, "a"), vec![Effect::Minimize(1)]);
        // Sang app khác thì tính lại từ đầu.
        assert_eq!(click(&mut app, 320, "b"), vec![Effect::Activate(2)]);
        // Đủ lâu thì tin theo danh sách thật.
        app.on(900, list(true));
        assert_eq!(click(&mut app, 2_000, "a"), vec![Effect::Minimize(1)]);
    }

    #[test]
    fn app_number_activates_mru_cycles_and_ignores_out_of_bounds() {
        let mut app = mk_app();
        app.on(
            0,
            Msg::Event(Event::Apps(vec![mk_entry(
                "vscode",
                vec![mk_win(10, false), mk_win(20, false), mk_win(30, false)],
            )])),
        );

        assert_eq!(app.on(10, Msg::Do(0, Action::Hot(Hot::Number(0)))), vec![Effect::Activate(10)]);
        // Giả lập Windows báo lại cửa sổ 10 vừa lên đầu.
        app.on(
            15,
            Msg::Event(Event::Apps(vec![mk_entry(
                "vscode",
                vec![mk_win(10, true), mk_win(20, false), mk_win(30, false)],
            )])),
        );
        assert_eq!(app.on(20, Msg::Do(0, Action::Hot(Hot::Number(0)))), vec![Effect::Activate(20)]);
        app.on(
            25,
            Msg::Event(Event::Apps(vec![mk_entry(
                "vscode",
                vec![mk_win(20, true), mk_win(10, false), mk_win(30, false)],
            )])),
        );
        assert_eq!(app.on(30, Msg::Do(0, Action::Hot(Hot::Number(0)))), vec![Effect::Activate(30)]);
        assert_eq!(app.on(40, Msg::Do(0, Action::Hot(Hot::Number(0)))), vec![Effect::Activate(10)]);

        // Vượt danh sách -> không làm gì.
        assert!(app.on(50, Msg::Do(0, Action::Hot(Hot::Number(5)))).is_empty());
    }

    #[test]
    fn apps_merges_pinned_order_and_keeps_closed_pinned_apps() {
        let mut cfg = Config::default();
        cfg.apps.pinned = Some(vec!["term".into(), "code".into(), "edge".into()]);
        let mut app = App::new(cfg, Saved::default());
        app.on(
            0,
            Msg::Event(Event::Apps(vec![
                mk_entry("discord", vec![mk_win(1, false)]),
                mk_entry("edge", vec![mk_win(2, false)]),
                mk_entry("term", vec![mk_win(3, true)]),
            ])),
        );
        let ids: Vec<&str> = app.apps.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(ids, vec!["term", "code", "edge", "discord"]);
        assert!(app.apps[1].windows.is_empty());
    }

    #[test]
    fn app_order_handles_pinned_unpinned_hidden_and_new_apps() {
        let mut cfg = Config::default();
        cfg.apps.pinned = Some(vec!["term".into(), "code".into(), "edge".into()]);
        cfg.apps.order = vec!["discord".into(), "closed_unpinned".into(), "edge".into(), "term".into()];
        cfg.apps.hidden = vec!["edge".into()];
        let mut app = App::new(cfg, Saved::default());
        app.on(
            0,
            Msg::Event(Event::Apps(vec![
                mk_entry("discord", vec![mk_win(1, false)]),
                mk_entry("edge", vec![mk_win(2, false)]),
                mk_entry("term", vec![mk_win(3, true)]),
                mk_entry("new-app", vec![mk_win(4, false)]),
            ])),
        );
        // `apps` giữ mọi app (kể cả app ẩn) để Alt+Tab vẫn thấy, bỏ app chưa ghim đang đóng.
        let all_ids: Vec<&str> = app.apps.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(all_ids, vec!["discord", "edge", "term", "code", "new-app"]);
        // `bar_apps` lọc app ẩn và giữ đúng thứ tự trên thanh.
        let bar_ids: Vec<&str> = app.bar_apps().iter().map(|a| a.id.as_str()).collect();
        assert_eq!(bar_ids, vec!["discord", "term", "code", "new-app"]);
        // Win+1 tới Win+4 theo đúng thứ tự đang thấy trên thanh (bỏ qua `edge` bị ẩn).
        assert_eq!(app.on(10, Msg::Do(0, Action::Hot(Hot::Number(0)))), vec![Effect::Activate(1)]);
        assert_eq!(app.on(20, Msg::Do(0, Action::Hot(Hot::Number(1)))), vec![Effect::Minimize(3)]);
        assert_eq!(app.on(30, Msg::Do(0, Action::Hot(Hot::Number(2)))), vec![Effect::Launch("code".into())]);
        assert_eq!(app.on(40, Msg::Do(0, Action::Hot(Hot::Number(3)))), vec![Effect::Activate(4)]);
    }

    #[test]
    fn dragging_app_icon_reorders_without_pinning_and_away_or_cancel_restores() {
        use crate::settings::code;
        let mut cfg = Config::default();
        cfg.apps.pinned = Some(vec!["term".into(), "code".into()]);
        let mut app = App::new(cfg, Saved::default());
        app.on(
            0,
            Msg::Event(Event::Apps(vec![
                mk_entry("term", vec![mk_win(1, false)]),
                mk_entry("code", vec![mk_win(2, false)]),
                mk_entry("discord", vec![mk_win(3, false)]),
            ])),
        );
        fn ids(a: &App) -> Vec<&str> {
            a.bar_apps().into_iter().map(|e| e.id.as_str()).collect()
        }
        let step = |a: &mut App, id: &str, s| a.on(a.now + 10, Msg::Do(0, Action::AppSort(code(id), s)));

        // Kéo app chưa ghim `discord` lên đầu hàng rồi thả: lưu `order`, không tự ghim.
        step(&mut app, "discord", Sorted::Start);
        let fx_move = step(&mut app, "discord", Sorted::Near(code("term"), false));
        assert!(fx_move.is_empty(), "chưa thả thì chưa ghi file");
        assert_eq!(ids(&app), ["discord", "term", "code"]);
        let fx_drop = step(&mut app, "discord", Sorted::Drop);
        assert!(fx_drop.contains(&Effect::EditConfig(Edit::AppOrder(vec![
            "discord".into(),
            "term".into(),
            "code".into(),
        ]))));
        assert_eq!(app.config.apps.pinned, Some(vec!["term".into(), "code".into()]));
        // Win+1 bây giờ mở `discord`.
        assert_eq!(app.on(100, Msg::Do(0, Action::Hot(Hot::Number(0)))), vec![Effect::Activate(3)]);

        // Kéo ra khỏi hàng app rồi thả: về chỗ cũ, không bỏ ghim, không ghi file.
        step(&mut app, "term", Sorted::Start);
        step(&mut app, "term", Sorted::Near(code("code"), true));
        assert_eq!(ids(&app), ["discord", "code", "term"]);
        step(&mut app, "term", Sorted::Away);
        assert_eq!(ids(&app), ["discord", "term", "code"]);
        let fx_away_drop = step(&mut app, "term", Sorted::Drop);
        assert!(!fx_away_drop.iter().any(|e| matches!(e, Effect::EditConfig(_))));
        assert_eq!(ids(&app), ["discord", "term", "code"]);
        assert_eq!(app.config.apps.pinned, Some(vec!["term".into(), "code".into()]));

        // Huỷ bằng Esc hoặc chuột phải: về chỗ cũ, không ghi file.
        step(&mut app, "code", Sorted::Start);
        step(&mut app, "code", Sorted::Near(code("discord"), false));
        assert_eq!(ids(&app), ["code", "discord", "term"]);
        let fx_cancel = step(&mut app, "code", Sorted::Cancel);
        assert!(!fx_cancel.iter().any(|e| matches!(e, Effect::EditConfig(_))));
        assert_eq!(ids(&app), ["discord", "term", "code"]);
    }

    #[test]
    fn app_menu_polls_hung_every_second_and_force_kill_requires_confirm() {
        let mut app = mk_app();
        app.on(
            0,
            Msg::Event(Event::Apps(vec![
                mk_entry("vscode", vec![mk_win(10, false), mk_win(11, false)]),
                mk_entry(r"c:\windows\explorer.exe", vec![mk_win(20, false)]),
            ])),
        );
        // Mở menu app -> hỏi ngay InspectAppMenu và hẹn sau 1 giây.
        let fx = app.on(1_000, Msg::Do(0, Action::Open(Place::Menu(Menu::App("vscode".into())))));
        assert!(fx.contains(&Effect::InspectAppMenu("vscode".into(), vec![10, 11])));
        assert_eq!(wakes(&fx), vec![Some(2_000)]);

        app.on(1_100, Msg::Event(Event::AppMenuStatus { app_id: "vscode".into(), hung: vec![11], can_kill: true }));
        assert_eq!(app.menu_hung, vec![11]);
        assert!(!app.menu_no_kill);

        // Sau 1 giây hỏi tiếp.
        let fx = app.on(2_000, Msg::Event(Event::Wake));
        assert!(fx.contains(&Effect::InspectAppMenu("vscode".into(), vec![10, 11])));

        // Buộc tắt: bấm lần đầu đổi sang xác nhận trong 3 giây, chưa tắt.
        let fx = app.on(2_100, Msg::Do(0, Action::AppKill("vscode".into())));
        assert!(!fx.iter().any(|e| matches!(e, Effect::ForceKillApp(..))));
        assert_eq!(app.app_kill_confirm.as_deref(), Some("vscode"));
        // Hết 3 giây -> huỷ xác nhận.
        app.on(5_100, Msg::Event(Event::Wake));
        assert_eq!(app.app_kill_confirm, None);

        // Bấm 2 lần trong 3 giây -> gửi ForceKillApp và đóng menu.
        app.on(5_200, Msg::Do(0, Action::AppKill("vscode".into())));
        let fx = app.on(6_000, Msg::Do(0, Action::AppKill("vscode".into())));
        assert!(fx.contains(&Effect::ForceKillApp("vscode".into(), vec![10, 11])));
        assert_eq!(app.open, None);
        // Đóng menu rồi thì không hỏi InspectAppMenu nữa.
        let fx = app.on(7_000, Msg::Event(Event::Wake));
        assert!(!fx.iter().any(|e| matches!(e, Effect::InspectAppMenu(..))));

        // explorer.exe bị chặn buộc tắt.
        app.on(8_000, Msg::Do(0, Action::Open(Place::Menu(Menu::App(r"c:\windows\explorer.exe".into())))));
        assert!(app.menu_no_kill);
        let fx = app.on(8_100, Msg::Do(0, Action::AppKill(r"c:\windows\explorer.exe".into())));
        assert!(fx.is_empty());
        assert_eq!(app.app_kill_confirm, None);
    }

    #[test]
    fn custom_icons_and_hide_from_bar_work_across_bar_start_and_alt_tab() {
        let mut app = mk_app();
        let pic = Pic(std::sync::Arc::new(Bitmap { w: 4, h: 4, px: vec![255; 64] }));
        app.on(0, Msg::Event(Event::Apps(vec![mk_entry("vscode", vec![mk_win(10, false)])])));
        app.on(10, Msg::Event(Event::AppIconPicked("vscode".into(), "deadbeef.png".into(), pic.clone())));
        assert_eq!(app.apps[0].icon.as_ref(), Some(&pic));
        assert_eq!(app.config.apps.icons.get("vscode").map(String::as_str), Some("deadbeef.png"));

        // Event::Icons từ Start cũng bị thay bằng icon riêng.
        let orig = Pic(std::sync::Arc::new(Bitmap { w: 2, h: 2, px: vec![1; 16] }));
        app.on(20, Msg::Do(0, Action::StartButton));
        app.on(25, Msg::Event(Event::Icons(vec![("vscode".into(), orig)])));
        assert_eq!(app.start.icons.get("vscode"), Some(&pic));

        // Ẩn khỏi thanh: không còn trong bar_apps, nhưng Alt+Tab vẫn thấy.
        let fx = app.on(30, Msg::Do(0, Action::AppHide("vscode".into(), true)));
        assert!(fx.contains(&Effect::EditConfig(Edit::HiddenApps(vec!["vscode".into()]))));
        assert!(app.bar_apps().is_empty());
        assert_eq!(app.apps.len(), 1);
        app.on(40, Msg::Do(0, Action::Hot(Hot::Switch { back: false })));
        assert_eq!(app.switch.as_ref().map(|s| s.windows.clone()), Some(vec![10]));

        // Về icon gốc -> xoá khỏi cấu hình và custom_icons.
        let fx = app.on(50, Msg::Do(0, Action::AppResetIcon("vscode".into())));
        assert!(fx.contains(&Effect::EditConfig(Edit::AppIcon("vscode".into(), None))));
        assert!(app.custom_icons.is_empty());
        assert!(app.config.apps.icons.is_empty());
        assert_eq!(app.apps[0].icon, None);
    }

    #[test]
    fn app_group_create_add_remove_dissolve_and_roundtrip_order() {
        use crate::config::{AppGroup, group_key};
        use crate::settings::code;

        let mut cfg = Config::default();
        cfg.apps.pinned = Some(vec!["term".into(), "code".into(), "edge".into(), "slack".into()]);
        let mut app = App::new(cfg, Saved::default());
        app.on(
            0,
            Msg::Event(Event::Apps(vec![
                mk_entry("term", vec![mk_win(1, false)]),
                mk_entry("code", vec![mk_win(2, false)]),
                mk_entry("edge", vec![]),
                mk_entry("slack", vec![]),
            ])),
        );
        let keys = |a: &App| a.bar_items().into_iter().map(|i| i.slot_key()).collect::<Vec<_>>();

        // Kéo `term` lên giữa `code`, giữ dưới 400 ms chưa bật vòng sáng; kéo qua mép thì đổi chỗ như việc 1.
        app.on(100, Msg::Do(0, Action::AppSort(code("term"), Sorted::Start)));
        app.on(110, Msg::Do(0, Action::AppSort(code("term"), Sorted::Over(code("code")))));
        app.on(509, Msg::Event(Event::Wake));
        assert_eq!(app.app_sorting.as_ref().and_then(|s| s.merge_target.as_deref()), None);
        app.on(510, Msg::Event(Event::Wake));
        assert_eq!(app.app_sorting.as_ref().and_then(|s| s.merge_target.as_deref()), Some("code"));

        // Kéo qua mép phải trước khi thả: tắt vòng sáng và đổi chỗ thay vì gộp nhóm.
        app.on(520, Msg::Do(0, Action::AppSort(code("term"), Sorted::Near(code("code"), true))));
        assert_eq!(app.app_sorting.as_ref().and_then(|s| s.merge_target.as_deref()), None);
        assert_eq!(keys(&app), ["code", "term", "edge", "slack"]);
        app.on(530, Msg::Do(0, Action::AppSort(code("term"), Sorted::Cancel)));
        assert_eq!(keys(&app), ["term", "code", "edge", "slack"]);

        // Giữ đủ 400 ms trên giữa `code` rồi thả -> tạo nhóm ["code", "term"] ở vị trí `code`.
        app.on(1_000, Msg::Do(0, Action::AppSort(code("term"), Sorted::Start)));
        app.on(1_010, Msg::Do(0, Action::AppSort(code("term"), Sorted::Over(code("code")))));
        app.on(1_410, Msg::Event(Event::Wake));
        let fx = app.on(1_420, Msg::Do(0, Action::AppSort(code("term"), Sorted::Drop)));
        assert_eq!(app.config.apps.groups, vec![AppGroup { name: "".into(), apps: vec!["code".into(), "term".into()] }]);
        assert_eq!(keys(&app), ["group:0", "edge", "slack"]);
        assert!(fx.iter().any(|e| matches!(e, Effect::EditConfig(Edit::AppGroups { .. }))));

        // Kéo `slack` lên giữa nhóm `group:0`, giữ 400 ms rồi thả -> vào nhóm.
        app.on(2_000, Msg::Do(0, Action::AppSort(code("slack"), Sorted::Start)));
        app.on(2_010, Msg::Do(0, Action::AppSort(code("slack"), Sorted::Over(code(&group_key(0))))));
        app.on(2_410, Msg::Event(Event::Wake));
        assert_eq!(app.app_sorting.as_ref().and_then(|s| s.merge_target.as_deref()), Some("group:0"));
        let fx = app.on(2_420, Msg::Do(0, Action::AppSort(code("slack"), Sorted::Drop)));
        assert_eq!(app.config.apps.groups[0].apps, vec!["code", "term", "slack"]);
        assert_eq!(keys(&app), ["group:0", "edge"]);
        assert!(fx.iter().any(|e| matches!(e, Effect::EditConfig(Edit::AppGroups { .. }))));

        // Kéo đổi chỗ chính nhóm `group:0` ra sau `edge`, rồi lưu và đọc lại file cấu hình.
        app.on(3_000, Msg::Do(0, Action::AppSort(code(&group_key(0)), Sorted::Start)));
        app.on(3_010, Msg::Do(0, Action::AppSort(code(&group_key(0)), Sorted::Near(code("edge"), true))));
        let fx = app.on(3_020, Msg::Do(0, Action::AppSort(code(&group_key(0)), Sorted::Drop)));
        assert_eq!(keys(&app), ["edge", "group:0"]);
        assert!(fx.iter().any(|e| matches!(e, Effect::EditConfig(Edit::AppOrder(_)))));

        let toml = crate::config::edit(
            crate::config::DEFAULT,
            &Edit::AppGroups { groups: app.config.apps.groups.clone(), order: app.config.apps.order.clone() },
        )
        .unwrap();
        let mut reloaded = crate::config::parse(&toml).unwrap();
        reloaded.apps.pinned = Some(vec!["term".into(), "code".into(), "edge".into(), "slack".into()]);
        let mut app2 = App::new(reloaded, Saved::default());
        app2.on(0, Msg::Event(Event::Apps(vec![mk_entry("term", vec![mk_win(1, false)]), mk_entry("code", vec![mk_win(2, false)])])));
        assert_eq!(keys(&app2), ["edge", "group:0"]);

        // Mở hàng nhóm rồi kéo `slack` ra ngoài -> rời nhóm, nhóm còn 2 app.
        app.on(4_000, Msg::Do(0, Action::GroupClick(0)));
        assert_eq!(app.open, Some(Open { monitor: 0, place: Place::Card(Card::Group(0)), held: true }));
        app.on(4_010, Msg::Do(0, Action::GroupAppSort(code("slack"), Sorted::Start)));
        app.on(4_020, Msg::Do(0, Action::GroupAppSort(code("slack"), Sorted::Away)));
        let fx = app.on(4_030, Msg::Do(0, Action::GroupAppSort(code("slack"), Sorted::Drop)));
        assert_eq!(app.config.apps.groups[0].apps, vec!["code", "term"]);
        assert_eq!(keys(&app), ["edge", "group:0", "slack"]);
        assert!(fx.iter().any(|e| matches!(e, Effect::EditConfig(Edit::AppGroups { .. }))));

        // Bỏ tiếp `term` ra khỏi nhóm -> còn 1 app (`code`), nhóm tự tan!
        let fx = app.on(4_100, Msg::Do(0, Action::GroupRemoveApp(0, "term".into())));
        assert!(app.config.apps.groups.is_empty());
        assert_eq!(keys(&app), ["edge", "code", "term", "slack"]);
        assert_eq!(app.open, None);
        assert!(fx.iter().any(|e| matches!(e, Effect::EditConfig(Edit::AppGroups { .. }))));
    }

    #[test]
    fn app_group_menu_rename_open_all_ungroup_and_win_number() {
        use crate::config::AppGroup;

        let mut cfg = Config::default();
        cfg.apps.pinned = Some(vec!["edge".into(), "code".into(), "term".into()]);
        cfg.apps.groups = vec![AppGroup { name: "".into(), apps: vec!["code".into(), "term".into()] }];
        cfg.apps.order = vec!["edge".into(), "group:0".into()];
        let mut app = App::new(cfg, Saved::default());
        app.on(
            0,
            Msg::Event(Event::Apps(vec![
                mk_entry("edge", vec![mk_win(1, false)]),
                mk_entry("code", vec![mk_win(2, false)]),
                mk_entry("term", vec![]),
            ])),
        );

        // Win+2 trỏ vào nhóm 0 -> mở hàng của nhóm; bấm lần nữa đóng.
        app.on(10, Msg::Do(0, Action::Hot(Hot::Number(1))));
        assert_eq!(app.open, Some(Open { monitor: 0, place: Place::Card(Card::Group(0)), held: true }));
        app.on(20, Msg::Do(0, Action::Hot(Hot::Number(1))));
        assert_eq!(app.open, None);
        // Win+Shift+số cũng đếm theo ô: ô 1 mở thêm cửa sổ của app lẻ, ô 2 là nhóm nên bung hàng.
        assert_eq!(app.on(22, Msg::Do(0, Action::Hot(Hot::NewWindow(0)))), vec![Effect::Launch("edge".into())]);
        app.on(24, Msg::Do(0, Action::Hot(Hot::NewWindow(1))));
        assert_eq!(app.open, Some(Open { monitor: 0, place: Place::Card(Card::Group(0)), held: true }));
        app.on(26, Msg::Do(0, Action::Hot(Hot::NewWindow(1))));
        assert_eq!(app.open, None);

        // Đổi tên trong menu nhóm (Esc huỷ đổi tên trước khi đóng menu).
        app.on(30, Msg::Do(0, Action::Open(Place::Menu(Menu::Group(0)))));
        app.on(40, Msg::Do(0, Action::GroupRenameStart(0)));
        assert!(app.group_rename.is_some());
        app.on(50, Msg::Do(0, Action::GroupRenameType("Làm việc".into())));
        app.on(60, Msg::Do(0, Action::Back));
        assert_eq!(app.group_rename, None);
        assert_eq!(app.open, Some(Open { monitor: 0, place: Place::Menu(Menu::Group(0)), held: true }));

        app.on(70, Msg::Do(0, Action::GroupRenameStart(0)));
        app.on(80, Msg::Do(0, Action::GroupRenameType("  Làm việc  ".into())));
        let fx = app.on(90, Msg::Do(0, Action::GroupRenameSave));
        assert_eq!(app.config.apps.groups[0].name, "Làm việc");
        assert_eq!(app.open, None);
        assert!(fx.iter().any(|e| matches!(e, Effect::EditConfig(Edit::AppGroups { .. }))));

        // Mở tất cả: app đang mở được Activate, app đang đóng được Launch.
        let fx = app.on(100, Msg::Do(0, Action::GroupOpenAll(0)));
        assert!(fx.contains(&Effect::Activate(2)));
        assert!(fx.contains(&Effect::Launch("term".into())));

        // Tách nhóm: giữ đúng vị trí của nhóm trong `order`.
        let fx = app.on(110, Msg::Do(0, Action::GroupUngroup(0)));
        assert!(app.config.apps.groups.is_empty());
        assert_eq!(app.config.apps.order, vec!["edge", "code", "term"]);
        assert!(fx.iter().any(|e| matches!(e, Effect::EditConfig(Edit::AppGroups { .. }))));
    }

    #[test]
    fn app_group_handles_uninstalled_apps_and_keeps_autohide_bar_open() {
        use crate::config::AppGroup;

        let installed = |id: &str| Installed { id: id.into(), name: id.into(), exe: id.into(), since: None, loose: false };
        let mut cfg = Config::default();
        cfg.bar.auto_hide = crate::config::AutoHide::Always;
        cfg.apps.groups = vec![
            AppGroup { name: "Ba".into(), apps: vec!["code".into(), "term".into(), "gone1".into()] },
            AppGroup { name: "Hai".into(), apps: vec!["edge".into(), "gone2".into()] },
        ];
        cfg.apps.order = vec!["group:0".into(), "group:1".into()];
        let mut app = App::new(cfg, Saved::default());
        app.on(0, Msg::Event(Event::Installed(vec![installed("code"), installed("term"), installed("edge")])));

        // Nhóm 0 còn 2 app đã cài -> vẫn là nhóm; nhóm 1 chỉ còn 1 app (`edge`) -> hiện thẳng như app lẻ.
        let items = app.bar_items();
        assert_eq!(items.len(), 2);
        match &items[0] {
            BarItem::Group { index, apps, .. } => {
                assert_eq!(*index, 0);
                assert_eq!(apps.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), vec!["code", "term"]);
            }
            other => panic!("phải là nhóm 0: {other:?}"),
        }
        match &items[1] {
            BarItem::App(a) => assert_eq!(a.id, "edge"),
            other => panic!("chỉ còn một app nên phải hiện như app lẻ: {other:?}"),
        }

        // Mở tất cả trên nhóm 0 không được chạy `gone1`.
        let fx = app.on(10, Msg::Do(0, Action::GroupOpenAll(0)));
        assert!(fx.contains(&Effect::Launch("code".into())));
        assert!(fx.contains(&Effect::Launch("term".into())));
        assert!(!fx.contains(&Effect::Launch("gone1".into())));

        // Thanh tự ẩn phải ở lại khi hàng của nhóm đang mở, kể cả khi chuột rời khỏi thanh quá thời gian ẩn.
        app.on(20, Msg::Do(0, Action::GroupClick(0)));
        assert_eq!(app.bar_up, Some(0));
        app.on(30, Msg::Do(0, Action::BarNear(false)));
        app.on(10_000, Msg::Event(Event::Wake));
        assert_eq!(app.bar_up, Some(0));
    }

    // ---- Khay ----

    #[test]
    fn tray_updates_content_immediately_and_rebuilds_on_key_or_order_changes() {
        let mut app = App::new(Config::default(), Default::default());
        app.config.tray.pinned = Some(vec!["pin".into()]);
        app.config.tray.hidden = vec!["excluded".into()];
        let mut list = vec![mk_tray(1, "pin"), mk_tray(2, "other"), mk_tray(3, "excluded")];
        app.on(1, Msg::Event(Event::Tray(list.clone())));
        app.tray_picked = Some(0);
        list[0].tip = "new".into();
        list[1].can_kill = false;
        list[2].app = "updated".into();
        app.on(2, Msg::Event(Event::Tray(list.clone())));
        assert_eq!(app.tray_pinned, [list[0].clone()]);
        assert_eq!(app.tray_hidden, [list[1].clone()]);
        assert_eq!(app.tray_name("excluded"), "updated");
        assert_eq!(app.tray_picked, Some(0));
        list[0].key = "other".into();
        app.on(3, Msg::Event(Event::Tray(list.clone())));
        assert!(app.tray_pinned.is_empty());
        assert_eq!(app.tray_hidden, list[..2]);
        list.swap(0, 1);
        app.on(4, Msg::Event(Event::Tray(list.clone())));
        assert_eq!(app.tray_hidden, list[..2]);
        app.on(5, Msg::Event(Event::Tray(vec![])));
        assert!(app.tray_hidden.is_empty());
        assert_eq!(app.tray_picked, None);
    }

    #[test]
    fn tray_hide_is_reversible_for_pinned_and_overflow() {
        let mut app = mk_app();
        app.config.tray.pinned = Some(vec!["pin".into()]);
        app.on(1, Msg::Event(Event::Tray(vec![mk_tray(1, "pin"), mk_tray(2, "other")])));
        for id in ["pin", "other"] {
            app.on(2, Msg::Do(0, Action::TrayHide(id.into(), true)));
        }
        assert!(app.tray_pinned.is_empty() && app.tray_hidden.is_empty());
        for id in ["pin", "other"] {
            app.on(3, Msg::Do(0, Action::TrayHide(id.into(), false)));
        }
        assert_eq!((app.tray_pinned.len(), app.tray_hidden.len()), (1, 1));
    }

    #[test]
    fn tray_drop_reorders_pins_emits_edit_and_unknown_appends_to_hidden() {
        let mut cfg = Config::default();
        cfg.tray.pinned = Some(vec!["unikey".into()]);
        cfg.tray.order = vec!["docker".into()];
        let mut app = App::new(cfg, Saved::default());
        app.on(
            0,
            Msg::Event(Event::Tray(vec![
                mk_tray(1, "unikey"),
                mk_tray(2, "steam"),
                mk_tray(3, "docker"),
                mk_tray(4, "ollama"),
            ])),
        );
        assert_eq!(app.tray_pinned.iter().map(|t| t.key.as_str()).collect::<Vec<_>>(), vec!["unikey"]);
        assert_eq!(
            app.tray_hidden.iter().map(|t| t.key.as_str()).collect::<Vec<_>>(),
            vec!["docker", "steam", "ollama"]
        );

        let fx = app.on(10, Msg::Do(0, Action::TrayDrop { id: 2, pinned: true, before: Some(1) }));
        assert_eq!(app.tray_pinned.iter().map(|t| t.key.as_str()).collect::<Vec<_>>(), vec!["steam", "unikey"]);
        assert_eq!(app.tray_hidden.iter().map(|t| t.key.as_str()).collect::<Vec<_>>(), vec!["docker", "ollama"]);
        assert!(fx.contains(&Effect::EditConfig(Edit::Tray {
            pinned: vec!["steam".into(), "unikey".into()],
            order: vec!["docker".into(), "ollama".into()],
        })));
    }

    #[test]
    fn any_vietnamese_ime_starts_on_the_bar_and_stays_where_it_is_dropped() {
        let mut app = mk_app();
        app.config.tray.pinned = Some(vec!["steam".into()]);
        let mut by_guid = mk_tray(3, "11223344-5566-7788-99aa-bbccddeeff00");
        by_guid.app = "OpenKey".into();
        app.on(0, Msg::Event(Event::Tray(vec![mk_tray(1, "evkey64.exe:2"), mk_tray(2, "steam"), by_guid, mk_tray(4, "docker")])));
        let ids = |list: &[TrayIcon]| list.iter().map(|t| t.id).collect::<Vec<_>>();
        assert_eq!((ids(&app.tray_pinned), ids(&app.tray_hidden)), (vec![2, 1, 3], vec![4]));
        app.on(1, Msg::Do(0, Action::TrayDrop { id: 2, pinned: true, before: Some(3) }));
        assert_eq!(ids(&app.tray_pinned), [1, 2, 3]);
        app.on(2, Msg::Do(0, Action::TrayDrop { id: 1, pinned: false, before: None }));
        assert_eq!((ids(&app.tray_pinned), ids(&app.tray_hidden)), (vec![2, 3], vec![4, 1]));
    }

    // ---- Nơi mở ----

    #[test]
    fn open_replaces_back_navigates_and_monitor_unplug_closes() {
        let mut app = mk_app();
        app.on(0, Msg::Do(0, Action::Open(Place::Panel(Page::Todos))));
        app.on(10, Msg::Do(0, Action::Back));
        assert_eq!(app.open, Some(Open { monitor: 0, place: Place::Panel(Page::Home), held: true }));
        app.on(20, Msg::Do(0, Action::Back));
        assert_eq!(app.open, None);

        // Mở nơi khác thay nơi cũ; Back từ Clean về Ram, Back từ Ram đóng.
        app.on(30, Msg::Do(0, Action::Open(Place::Card(Card::Quota))));
        app.on(40, Msg::Do(1, Action::Open(Place::Card(Card::Machine(Tab::Clean)))));
        assert_eq!(app.open, Some(Open { monitor: 1, place: Place::Card(Card::Machine(Tab::Clean)), held: true }));
        let fx = app.on(50, Msg::Do(1, Action::Back));
        assert_eq!(app.open, Some(Open { monitor: 1, place: Place::Card(Card::Machine(Tab::Ram)), held: true }));
        assert!(fx.contains(&Effect::WatchDetail(Some(Tab::Ram))));

        // Rút màn hình 1 khi đang mở trên màn hình 1 -> đóng và ngừng WatchDetail.
        let fx = app.on(
            60,
            Msg::Event(Event::Monitors(vec![MonitorInfo {
                rect: Rect { x: 0, y: 0, w: 1920, h: 1080 },
                scale: 1.0,
                hz: 180,
            }])),
        );
        assert_eq!(app.open, None);
        assert!(fx.contains(&Effect::WatchDetail(None)));
    }

    #[test]
    fn open_machine_card_emits_watch_detail_on_open_switch_and_close() {
        let mut app = mk_app();
        let fx = app.on(0, Msg::Do(0, Action::Toggle(Place::Card(Card::Machine(Tab::Cpu)))));
        assert!(fx.contains(&Effect::WatchDetail(Some(Tab::Cpu))));

        let fx = app.on(10, Msg::Do(0, Action::Open(Place::Card(Card::Machine(Tab::Gpu)))));
        assert!(fx.contains(&Effect::WatchDetail(Some(Tab::Gpu))));

        let fx = app.on(20, Msg::Do(0, Action::Dismiss));
        assert!(fx.contains(&Effect::WatchDetail(None)));
    }

    #[test]
    fn quota_refreshes_on_card_opened_reset_passed_and_30min_idle() {
        let mut app = mk_app(); // unix = 10_000 at now = 0

        let fx = app.on(100, Msg::Do(0, Action::Open(Place::Card(Card::Quota))));
        assert!(fx.contains(&Effect::RefreshQuota(Why::CardOpened)));
        app.on(200, Msg::Do(0, Action::Dismiss));

        let fx = app.on(300, Msg::Do(0, Action::Open(Place::Panel(Page::Quota))));
        assert!(fx.contains(&Effect::RefreshQuota(Why::CardOpened)));
        app.on(400, Msg::Do(0, Action::Dismiss));

        // resets_at vừa qua -> ResetPassed đúng một lần.
        let quota = Quota {
            tool: Tool::Claude,
            account: String::new(),
            plan: Some("Max".into()),
            windows: vec![QuotaWindow { kind: QuotaKind::FiveHours, used: 50, resets_at: Some(10_060) }],
            source: QuotaSource::Tool,
            state: QuotaState::Ok,
            read_at: 10_000,
        };
        let fx = app.on(1_000, Msg::Event(Event::Quota(Tool::Claude, vec![quota])));
        assert_eq!(wakes(&fx), vec![Some(60_000)]);

        let fx = app.on(60_000, Msg::Event(Event::Wake));
        assert!(fx.contains(&Effect::RefreshQuota(Why::ResetPassed)));
        let fx2 = app.on(61_000, Msg::Event(Event::Wake));
        assert!(!fx2.contains(&Effect::RefreshQuota(Why::ResetPassed)));

        // 30 phút không có gì kể từ lần hỏi ở 60_000 -> Idle ở 1_860_000.
        let fx = app.on(60_000 + 30 * 60 * 1000, Msg::Event(Event::Wake));
        assert!(fx.contains(&Effect::RefreshQuota(Why::Idle)));
    }

    // ---- Dọn RAM ----

    #[test]
    fn partial_clean_ends_running_without_just_done() {
        let mut app = mk_app();
        app.cleaning = CleanState::Running;
        let report = Cleaned { at: 10, freed: 12, freed_after: None };
        app.on(100, Msg::Event(Event::CleanPartial(report)));
        assert_eq!(app.cleaning, CleanState::Idle);
        assert_eq!(app.saved.cleaned, Some(report));
    }

    #[test]
    fn failed_clip_edit_resyncs_undo() {
        let mut app = mk_app();
        app.on(100, Msg::Event(Event::ClipUndoRestored(Some("a".into()))));
        assert_eq!(app.coding.clip_ui.undo.as_ref().unwrap().line, "a");
        app.on(200, Msg::Event(Event::ClipUndoRestored(None)));
        assert!(app.coding.clip_ui.undo.is_none());
    }

    #[test]
    fn sleep_failure_is_visible() {
        let mut app = mk_app();
        app.on(100, Msg::Event(Event::SleepFailed));
        assert_eq!(app.pill, Pill::Said("Không thể đưa máy vào chế độ ngủ".into()));
    }

    #[test]
    fn failed_clean_does_not_save() {
        let mut app = mk_app();
        app.cleaning = CleanState::Running;
        let old = app.saved.cleaned;
        let fx = app.on(100, Msg::Event(Event::CleanFailed));
        assert_eq!(app.cleaning, CleanState::Idle);
        assert_eq!(app.saved.cleaned, old);
        assert!(!fx.iter().any(|e| matches!(e, Effect::Save(_))));
    }

    #[test]
    fn clean_runs_once_while_running_and_just_done_for_1_8s() {
        let mut app = mk_app();
        let expected_zones = app.config.ram.zones();
        let fx = app.on(1_000, Msg::Do(0, Action::Clean));
        assert_eq!(app.cleaning, CleanState::Running);
        assert!(fx.contains(&Effect::Clean(expected_zones)));

        // Đang chạy bấm nữa không gửi thêm.
        let fx = app.on(1_500, Msg::Do(0, Action::Clean));
        assert!(!fx.iter().any(|e| matches!(e, Effect::Clean(_))));

        // Xong -> JustDone 1,8 giây.
        let fx = app.on(5_000, Msg::Event(Event::Cleaned(Cleaned { at: 10_005, freed: 500, freed_after: None })));
        assert_eq!(app.cleaning, CleanState::JustDone);
        assert_eq!(wakes(&fx), vec![Some(6_800)]);

        app.on(6_799, Msg::Event(Event::Wake));
        assert_eq!(app.cleaning, CleanState::JustDone);
        app.on(6_800, Msg::Event(Event::Wake));
        assert_eq!(app.cleaning, CleanState::Idle);
    }

    #[test]
    fn auto_clean_over_90_percent_skips_zones_4_and_5_with_10min_cooldown() {
        let mut cfg = Config::default();
        cfg.ram.auto = true;
        cfg.ram.zones = vec![1, 2, 3, 4, 5, 6, 7, 8];
        let mut app = App::new(cfg, Saved::default());
        app.on(0, Msg::Event(Event::Clock(mk_clock(10_000))));

        // 90% chưa dọn.
        let fx = app.on(1_000, Msg::Event(Event::Sample(mk_ram(90))));
        assert!(!fx.iter().any(|e| matches!(e, Effect::Clean(_))));

        // 91% -> dọn, bỏ vùng 4 và 5.
        let fx = app.on(2_000, Msg::Event(Event::Sample(mk_ram(91))));
        let expected = vec![
            Zone::AppMemory,
            Zone::FileCache,
            Zone::PendingWrites,
            Zone::LowStandby,
            Zone::Registry,
            Zone::Combine,
        ];
        assert!(fx.contains(&Effect::Clean(expected.clone())));
        assert_eq!(app.cleaning, CleanState::Running);

        app.on(3_000, Msg::Event(Event::Cleaned(Cleaned { at: 10_003, freed: 100, freed_after: None })));
        app.on(5_000, Msg::Event(Event::Wake));

        // Chưa đủ 10 phút -> không dọn.
        let fx = app.on(500_000, Msg::Event(Event::Sample(mk_ram(95))));
        assert!(!fx.iter().any(|e| matches!(e, Effect::Clean(_))));

        // Đủ 10 phút kể từ 2_000 -> dọn lại.
        let fx = app.on(602_000, Msg::Event(Event::Sample(mk_ram(95))));
        assert!(fx.contains(&Effect::Clean(expected)));
    }

    // ---- Vắng mặt ----

    #[test]
    fn away_and_fullscreen_suppress_quota_but_timer_still_chimes_once() {
        let mut app = mk_app();
        app.on(0, Msg::Event(Event::Agents(Some(vec![mk_agent("a", AgentState::Running, 10_000, false)]))));
        app.on(0, Msg::Do(0, Action::StartTimer(TimerKind::Timer, 1))); // ends_at = 10_060
        app.on(1_000, Msg::Event(Event::Away(true)));

        // Không RefreshQuota khi Away.
        let fx = app.on(2_000, Msg::Do(0, Action::Open(Place::Card(Card::Quota))));
        assert!(!fx.iter().any(|e| matches!(e, Effect::RefreshQuota(_))));
        let fx = app.on(3_000, Msg::Event(Event::Agents(Some(vec![mk_agent("a", AgentState::Done, 10_003, false)]))));
        assert!(!fx.iter().any(|e| matches!(e, Effect::RefreshQuota(_))));

        // Hẹn giờ vẫn chạy và vẫn kêu đúng lúc, vì người dùng đã đặt.
        let fx = app.on(60_000, Msg::Event(Event::Wake));
        assert_eq!(app.saved.timer, None);
        assert!(fx.contains(&Effect::Chime));

        // 30 phút lúc Away -> không Idle RefreshQuota.
        let fx = app.on(1_900_000, Msg::Event(Event::Wake));
        assert!(!fx.iter().any(|e| matches!(e, Effect::RefreshQuota(_))));

        // Quay lại -> không Chime bù.
        let fx = app.on(1_901_000, Msg::Event(Event::Away(false)));
        assert!(!fx.contains(&Effect::Chime));

        // Toàn màn hình: không tự hỏi hạn mức, hẹn giờ vẫn kêu một lần.
        let mut app2 = mk_app();
        app2.on(0, Msg::Do(0, Action::StartTimer(TimerKind::Timer, 1)));
        app2.on(1_000, Msg::Event(Event::Fullscreen(0, true)));
        let fx = app2.on(60_000, Msg::Event(Event::Wake));
        assert_eq!(app2.saved.timer, None);
        assert!(fx.contains(&Effect::Chime));
        let fx = app2.on(65_000, Msg::Event(Event::Fullscreen(0, false)));
        assert!(!fx.contains(&Effect::Chime));
        let fx = app2.on(1_900_000, Msg::Event(Event::Fullscreen(0, true)));
        assert!(!fx.iter().any(|e| matches!(e, Effect::RefreshQuota(_))));
        // Tự mở thẻ thì vẫn hỏi.
        let fx = app2.on(1_900_100, Msg::Do(0, Action::Open(Place::Card(Card::Quota))));
        assert!(fx.contains(&Effect::RefreshQuota(Why::CardOpened)));
    }

    // ---- Âm lượng ----

    #[test]
    fn bar_wheel_routes_and_respects_modifiers() {
        let mut app = mk_app();
        app.volume.level = 50;
        let roll = |id: Option<&str>, ctrl, shift| Msg::Do(0, Action::BarWheel(id.map(str::to_owned), 1, ctrl, shift));
        assert!(app.on(1, roll(None, false, true)).contains(&Effect::SetVolume(51)));
        assert!(app.on(2, roll(None, false, false)).contains(&Effect::SetVolume(53)));
        assert!(app.on(3, roll(Some("a"), true, true)).contains(&Effect::WheelLight(0, 1)));
        assert_eq!(app.volume.level, 53);
        app.apps.push(AppEntry {
            id: "a".into(), name: "Nhạc".into(), icon: None,
            windows: vec![mk_win(42, false)],
        });
        assert!(app.on(4, roll(Some("a"), false, false)).contains(&Effect::WheelApp("Nhạc".into(), vec![42], 2)));
        assert!(app.on(5, Msg::Event(Event::WheelResult(Err(2)))).contains(&Effect::SetVolume(55)));
        app.on(6, Msg::Event(Event::WheelResult(Ok("Nhạc 32%".into()))));
        assert_eq!(app.pill, Pill::Said("Nhạc 32%".into()));
        app.config.bar.wheel = false;
        app.on(7, roll(None, false, false));
        assert_eq!(app.volume.level, 55);
    }

    #[test]
    fn volume_scroll_steps_by_2_clamps_0_100_and_unmutes_on_increase() {
        let mut app = mk_app();
        app.on(0, Msg::Event(Event::Volume(Volume { level: 1, muted: true })));

        let fx = app.on(10, Msg::Do(0, Action::Scroll(-2)));
        assert_eq!(app.volume, Volume { level: 0, muted: true });
        assert!(fx.contains(&Effect::SetVolume(0)));

        let fx = app.on(20, Msg::Do(0, Action::Scroll(1)));
        assert_eq!(app.volume, Volume { level: 2, muted: false });
        assert!(fx.contains(&Effect::SetVolume(2)));

        let fx = app.on(30, Msg::Do(0, Action::Scroll(60)));
        assert_eq!(app.volume, Volume { level: 100, muted: false });
        assert!(fx.contains(&Effect::SetVolume(100)));
    }

    // ---- Mốc hẹn ----

    #[test]
    fn wake_emitted_only_when_earliest_changes_and_handles_extra_wake() {
        let mut app = mk_app();
        let fx = app.on(0, Msg::Do(0, Action::PillEnter));
        assert_eq!(wakes(&fx), vec![Some(250)]);

        // Sự kiện khác không làm đổi mốc 250 -> không trả Wake.
        let fx = app.on(50, Msg::Event(Event::Sample(mk_ram(30))));
        assert!(wakes(&fx).is_empty());

        // Wake thừa khi không có việc cần làm lúc Away -> không lỗi, không hẹn lại.
        let mut app2 = mk_app();
        app2.on(0, Msg::Event(Event::Away(true)));
        let fx = app2.on(100, Msg::Event(Event::Wake));
        assert!(fx.is_empty());
    }

    #[test]
    fn todos_zones_app_pin_config_error_and_sample_app() {
        let mut app = mk_app();

        // Việc cần làm.
        let fx = app.on(10, Msg::Do(0, Action::TodoAdd("  Viết test  ".into())));
        assert_eq!(app.saved.todos, vec![Todo { id: 1, text: "Viết test".into(), done: false }]);
        assert!(fx.iter().any(|e| matches!(e, Effect::Save(_))));
        app.on(20, Msg::Do(0, Action::TodoToggle(1)));
        assert!(app.saved.todos[0].done);
        app.on(30, Msg::Do(0, Action::TodoRemove(1)));
        assert!(app.saved.todos.is_empty());

        // Đổi vùng dọn RAM và tự dọn.
        let fx = app.on(40, Msg::Do(0, Action::ZoneToggle(Zone::Modified)));
        assert!(app.config.ram.zones.contains(&4));
        assert!(fx.iter().any(|e| matches!(e, Effect::EditConfig(Edit::CleanZones(_)))));
        let fx = app.on(50, Msg::Do(0, Action::AutoClean(true)));
        assert!(app.config.ram.auto);
        assert!(fx.contains(&Effect::EditConfig(Edit::AutoClean(true))));

        // Ghim / bỏ ghim app.
        let fx = app.on(60, Msg::Do(0, Action::AppPin("code".into(), true)));
        assert!(fx.contains(&Effect::EditConfig(Edit::PinnedApps(vec!["code".into()]))));
        assert_eq!(app.apps.len(), 1);
        let fx = app.on(70, Msg::Do(0, Action::AppPin("code".into(), false)));
        assert!(fx.contains(&Effect::EditConfig(Edit::PinnedApps(vec![]))));
        assert!(app.apps.is_empty());

        // File cấu hình sai giữ cấu hình cũ và báo trên pill.
        app.on(80, Msg::Event(Event::ConfigError("dòng 12".into())));
        assert!(matches!(app.pill, Pill::Said(ref s) if s.contains("dòng 12")));
        assert!(app.config.ram.auto);

        // Dữ liệu mẫu dựng được với cấu trúc App mới.
        let pic = |_name: &str| Pic(std::sync::Arc::new(Bitmap { w: 1, h: 1, px: vec![0, 0, 0, 255] }));
        let sample = crate::sample::app(&pic);
        assert_eq!(sample.clock.unix, crate::sample::NOW);
        assert!(sample.waiting);
    }

    #[test]
    fn hover_code_pause_news_during_hover_wait_and_news_clicks() {
        let mut app = mk_app();
        // Rê chuột vào pill lúc đang chờ 250 ms mà có tin mới -> huỷ mở bảng.
        app.on(0, Msg::Do(0, Action::PillEnter));
        app.on(100, Msg::Event(Event::Notice(mk_notice(1, "Discord", "A", "Tin tới"))));
        app.on(250, Msg::Event(Event::Wake));
        assert_eq!(app.open, None);
        assert!(matches!(app.pill, Pill::Notice(ref n) if n.id == 1));

        // Bấm vào Pill::Notice -> OpenNotice và xoá khỏi danh sách.
        let fx = app.on(300, Msg::Do(0, Action::PillClick));
        assert!(fx.contains(&Effect::OpenNotice(1)));
        assert!(app.notices.is_empty());
        assert_eq!(app.pill, Pill::Date);

        // Rê chuột giữ Pill::Code không bị biến mất dưới con trỏ, rời ra còn ít nhất 1 giây.
        app.on(1_000, Msg::Event(Event::Notice(mk_notice(2, "Google", "", "OTP: 7391"))));
        app.on(60_500, Msg::Do(0, Action::PillEnter));
        app.on(62_000, Msg::Event(Event::Wake));
        assert!(matches!(app.pill, Pill::Code { ref code, .. } if code == "7391"));
        app.on(62_000, Msg::Do(0, Action::PillLeave));
        app.on(62_999, Msg::Event(Event::Wake));
        assert!(matches!(app.pill, Pill::Code { .. }));
        app.on(63_000, Msg::Event(Event::Wake));
        assert_eq!(app.pill, Pill::Date);
    }

    #[test]
    fn timer_hidden_wakes_only_at_end_and_agent_waiting_not_dropped_by_30s() {
        let mut app = mk_app();
        app.on(0, Msg::Do(0, Action::StartTimer(TimerKind::Timer, 1))); // kết thúc lúc 60_000
        // Tin nhắn (6 giây) che mất pill và bảng đóng -> đồng hồ không hiện nên chỉ hẹn lúc tin hết, rồi lúc hết giờ.
        let fx = app.on(1_000, Msg::Event(Event::Notice(mk_notice(1, "Discord", "Minh", "Chào bạn"))));
        assert_eq!(wakes(&fx), vec![Some(7_000)]);
        // Mã OTP có vòng đếm ngược nên hẹn từng giây.
        let fx = app.on(1_500, Msg::Event(Event::Notice(mk_notice(3, "Google", "", "OTP: 7391"))));
        assert_eq!(wakes(&fx), vec![Some(2_500)]);

        // Agent chờ duyệt xếp sau mã OTP (60 giây) không bị bỏ theo hạn 30 giây.
        let mut app2 = mk_app();
        app2.on(0, Msg::Event(Event::Agents(Some(vec![mk_agent("a", AgentState::Running, 10_000, false)]))));
        app2.on(0, Msg::Event(Event::Notice(mk_notice(2, "Google", "", "OTP: 7391"))));
        app2.on(1_000, Msg::Event(Event::Agents(Some(vec![mk_agent("a", AgentState::WaitingCommand, 10_001, false)]))));
        app2.on(60_000, Msg::Event(Event::Wake));
        assert!(matches!(app2.pill, Pill::AgentWaiting(ref a) if a.id == "a"));
        let fx = app2.on(61_000, Msg::Do(0, Action::PillClick));
        assert!(fx.contains(&Effect::OpenAgent("a".into())));
        assert!(app2.waiting);
    }

    #[test]
    fn cleaned_60s_followup_saves_without_reentering_just_done() {
        let mut app = mk_app();
        app.on(1_000, Msg::Do(0, Action::Clean));
        app.on(2_000, Msg::Event(Event::Cleaned(Cleaned { at: 10_002, freed: 500, freed_after: None })));
        assert_eq!(app.cleaning, CleanState::JustDone);
        app.on(3_800, Msg::Event(Event::Wake));
        assert_eq!(app.cleaning, CleanState::Idle);

        // Bản đo lại sau 60 giây chỉ cập nhật saved.cleaned, không bật lại JustDone.
        let fx = app.on(62_000, Msg::Event(Event::Cleaned(Cleaned { at: 10_002, freed: 500, freed_after: Some(300) })));
        assert_eq!(app.cleaning, CleanState::Idle);
        assert_eq!(app.saved.cleaned.and_then(|c| c.freed_after), Some(300));
        assert!(fx.iter().any(|e| matches!(e, Effect::Save(_))));
    }

    #[test]
    fn win_a_toggles_control_center_on_cursor_monitor() {
        let mut app = mk_app();
        let fx = app.on(10, Msg::Do(1, Action::Hot(Hot::Control)));
        assert_eq!(app.open, Some(Open { monitor: 1, place: Place::Card(Card::Control(ControlPage::Main)), held: true }));
        assert!(fx.contains(&Effect::WatchControl(Some(ControlPage::Main))));

        // Đang ở trang con, bấm Win+A vẫn đóng Control Center.
        app.on(20, Msg::Do(1, Action::Open(Place::Card(Card::Control(ControlPage::Power)))));
        let fx = app.on(30, Msg::Do(0, Action::Hot(Hot::Control)));
        assert_eq!(app.open, None);
        assert!(fx.contains(&Effect::WatchControl(None)));
    }

    #[test]
    fn fullscreen_start_on_secondary_survives_repeated_status() {
        let mut app = mk_app();
        app.on(1, Msg::Event(Event::Fullscreen(1, true)));
        app.on(2, Msg::Do(1, Action::Hot(Hot::Win)));
        let start = Some(Open { monitor: 1, place: Place::Start, held: true });
        assert_eq!(app.open, start);
        app.on(3, Msg::Event(Event::Fullscreen(1, true)));
        assert_eq!(app.open, start);
        app.on(4, Msg::Do(1, Action::Hot(Hot::Win)));
        assert_eq!(app.open, None);
        assert_eq!(app.fullscreen, [false, true]);
    }

    #[test]
    fn win_key_opens_start_and_leaves_the_settings_window_alone() {
        let mut app = mk_app();
        app.on(10, Msg::Do(0, Action::Settings(crate::settings::Do::Open(crate::settings::Tab::Bar))));
        app.on(20, Msg::Do(0, Action::Hot(Hot::Win)));
        assert_eq!(app.open, Some(Open { monitor: 0, place: Place::Start, held: true }));
        assert!(app.settings.is_some());
        app.on(30, Msg::Do(0, Action::Hot(Hot::Win)));
        assert_eq!(app.open, None);
        assert!(app.settings.is_some(), "đóng Start thì Cài đặt vẫn còn");
    }

    #[test]
    fn windows_own_shortcuts_open_and_close_the_matching_place() {
        let mut app = mk_app();
        for (key, place) in [
            (Hot::Clips, Place::Panel(Page::Clips)),
            (Hot::Notices, Place::Panel(Page::Notices)),
            (Hot::Quick, Place::Menu(Menu::Windows)),
            (Hot::Tray, Place::Card(Card::Tray)),
            (Hot::Search, Place::Start),
        ] {
            app.on(10, Msg::Do(1, Action::Hot(key)));
            assert_eq!(app.open, Some(Open { monitor: 1, place, held: true }), "{key:?}");
            // Bấm lần nữa thì đóng, dù chuột đã sang màn hình khác.
            app.on(20, Msg::Do(0, Action::Hot(key)));
            assert_eq!(app.open, None, "{key:?}");
        }
        // Mở thẳng bằng phím thì Esc đóng luôn; đi từ bảng chính thì Esc về bảng chính.
        app.on(22, Msg::Do(0, Action::Hot(Hot::Notices)));
        app.on(24, Msg::Do(0, Action::Back));
        assert_eq!(app.open, None);
        app.on(26, Msg::Do(0, Action::Open(Place::Panel(Page::Notices))));
        app.on(28, Msg::Do(0, Action::Back));
        assert_eq!(app.open.as_ref().map(|o| &o.place), Some(&Place::Panel(Page::Home)));
        // Đang mở chỗ khác thì chuyển sang, không phải đóng rồi mới mở.
        app.on(30, Msg::Do(0, Action::Hot(Hot::Notices)));
        app.on(40, Msg::Do(0, Action::Hot(Hot::Clips)));
        assert_eq!(app.open, Some(Open { monitor: 0, place: Place::Panel(Page::Clips), held: true }));
        // Bảng mới hiện vì rê chuột thì phím giữ nó lại chứ không đóng.
        app.open.as_mut().unwrap().held = false;
        app.on(50, Msg::Do(0, Action::Hot(Hot::Clips)));
        assert!(app.open.as_ref().is_some_and(|o| o.held));
    }

    #[test]
    fn win_b_opens_tray_and_navigates_grid_with_arrows_enter_menu_esc() {
        let mut app = mk_app();
        app.on(
            0,
            Msg::Event(Event::Tray(
                (1..=7).map(|i| mk_tray(i, &format!("app{i}"))).collect(),
            )),
        );
        // 7 icon trong lưới 5 cột: hàng 0 là [0..=4], hàng 1 là [5, 6].
        app.on(10, Msg::Do(1, Action::Hot(Hot::Tray)));
        assert_eq!(app.open, Some(Open { monitor: 1, place: Place::Card(Card::Tray), held: true }));
        assert_eq!(app.tray_picked, Some(0));

        app.on(20, Msg::Do(1, Action::TrayNav(TrayNav::Right)));
        assert_eq!(app.tray_picked, Some(1));
        app.on(30, Msg::Do(1, Action::TrayNav(TrayNav::Down)));
        assert_eq!(app.tray_picked, Some(6));
        // Sang phải từ ô cuối quay về đầu.
        app.on(40, Msg::Do(1, Action::TrayNav(TrayNav::Right)));
        assert_eq!(app.tray_picked, Some(0));
        // Sang trái từ ô đầu quay về cuối.
        app.on(50, Msg::Do(1, Action::TrayNav(TrayNav::Left)));
        assert_eq!(app.tray_picked, Some(6));
        // Lên từ (1, 1) về (0, 1).
        app.on(60, Msg::Do(1, Action::TrayNav(TrayNav::Up)));
        assert_eq!(app.tray_picked, Some(1));
        // Xuống từ cột 3 hàng 0 (ô 3) kẹp vào ô cuối hàng 1 (ô 6).
        app.on(70, Msg::Do(1, Action::TrayNav(TrayNav::Right)));
        app.on(80, Msg::Do(1, Action::TrayNav(TrayNav::Right)));
        assert_eq!(app.tray_picked, Some(3));
        app.on(90, Msg::Do(1, Action::TrayNav(TrayNav::Down)));
        assert_eq!(app.tray_picked, Some(6));

        let zero = Rect { x: 0, y: 0, w: 0, h: 0 };
        let fx = app.on(100, Msg::Do(1, Action::TrayNav(TrayNav::Enter)));
        assert!(fx.contains(&Effect::TrayClick(7, TrayClick::Left, zero)));
        let fx = app.on(110, Msg::Do(1, Action::TrayNav(TrayNav::Menu)));
        assert!(fx.contains(&Effect::TrayClick(7, TrayClick::Right, zero)));

        // Trỏ sang icon khác: tin vào icon mới có thể tới trước tin rời icon cũ.
        app.on(111, Msg::Do(1, Action::TrayClick(3, TrayClick::HoverIn, zero)));
        app.on(112, Msg::Do(1, Action::TrayClick(4, TrayClick::HoverIn, zero)));
        app.on(113, Msg::Do(1, Action::TrayClick(3, TrayClick::HoverOut, zero)));
        assert_eq!(app.tray_over, Some(4));

        // Esc đóng bảng và bỏ chọn.
        app.on(120, Msg::Do(1, Action::Back));
        assert_eq!(app.open, None);
        assert_eq!((app.tray_picked, app.tray_over), (None, None));
    }

    #[test]
    fn volume_hotkeys_step_by_2_unmute_on_up_and_stay_quiet_in_fullscreen() {
        let mut app = mk_app();
        app.on(0, Msg::Event(Event::Volume(Volume { level: 50, muted: true })));

        // Giảm khi đang tắt tiếng: giảm 2 nấc, vẫn tắt tiếng, hiện pill.
        let fx = app.on(10, Msg::Do(0, Action::Hot(Hot::VolumeDown)));
        assert_eq!(app.volume, Volume { level: 48, muted: true });
        assert!(fx.contains(&Effect::SetVolume(48)));
        assert!(!fx.contains(&Effect::Set(Set::Mute(false))));
        assert_eq!(app.pill, Pill::Volume(Volume { level: 48, muted: true }));

        // Tăng khi đang tắt tiếng: tăng 2 nấc và bật tiếng lại.
        let fx = app.on(20, Msg::Do(0, Action::Hot(Hot::VolumeUp)));
        assert_eq!(app.volume, Volume { level: 50, muted: false });
        assert!(fx.contains(&Effect::SetVolume(50)));
        assert!(fx.contains(&Effect::Set(Set::Mute(false))));
        assert_eq!(app.pill, Pill::Volume(Volume { level: 50, muted: false }));

        // Tắt tiếng đảo trạng thái.
        let fx = app.on(30, Msg::Do(0, Action::Hot(Hot::VolumeMute)));
        assert_eq!(app.volume, Volume { level: 50, muted: true });
        assert!(fx.contains(&Effect::Set(Set::Mute(true))));
        assert_eq!(app.pill, Pill::Volume(Volume { level: 50, muted: true }));

        // Toàn màn hình ở mọi màn hình: vẫn đổi âm lượng nhưng không hiện pill.
        app.on(2_000, Msg::Event(Event::Wake));
        app.on(2_010, Msg::Event(Event::Fullscreen(0, true)));
        app.on(2_010, Msg::Event(Event::Fullscreen(1, true)));
        let fx = app.on(2_020, Msg::Do(0, Action::Hot(Hot::VolumeUp)));
        assert_eq!(app.volume, Volume { level: 52, muted: false });
        assert!(fx.contains(&Effect::SetVolume(52)));
        assert_eq!(app.pill, Pill::Date);
    }

    #[test]
    fn tray_kill_requires_double_click_within_3s_and_blocks_non_killable() {
        let mut app = mk_app();
        let mut sys_tray = mk_tray(2, "sec");
        sys_tray.can_kill = false;
        app.on(0, Msg::Event(Event::Tray(vec![mk_tray(1, "discord"), sys_tray])));
        app.on(10, Msg::Do(0, Action::Open(Place::Menu(Menu::Tray(1)))));

        // Lần bấm 1: chỉ vào trạng thái chờ xác nhận 3 giây.
        let fx = app.on(100, Msg::Do(0, Action::TrayKill(1)));
        assert!(!fx.iter().any(|e| matches!(e, Effect::KillTray(_))));
        assert_eq!(app.tray_kill_confirm, Some(1));

        // Quá 3 giây: hết hạn xác nhận.
        app.on(3_100, Msg::Event(Event::Wake));
        assert_eq!(app.tray_kill_confirm, None);

        // Bấm 2 lần trong 3 giây: phát KillTray và đóng menu.
        app.on(4_000, Msg::Do(0, Action::TrayKill(1)));
        let fx = app.on(5_500, Msg::Do(0, Action::TrayKill(1)));
        assert!(fx.contains(&Effect::KillTray(1)));
        assert_eq!(app.tray_kill_confirm, None);
        assert_eq!(app.open, None);

        // Tiến trình trong thư mục Windows (can_kill = false): bấm mấy lần cũng không tắt.
        app.on(6_000, Msg::Do(0, Action::TrayKill(2)));
        let fx = app.on(6_100, Msg::Do(0, Action::TrayKill(2)));
        assert!(!fx.iter().any(|e| matches!(e, Effect::KillTray(_))));
        assert_eq!(app.tray_kill_confirm, None);
    }

    #[test]
    fn notices_can_be_marked_read_and_closed_one_by_one() {
        let mut app = App::new(Config::default(), Saved::default());
        let at = |id, at| Notice { at, ..mk_notice(id, "Discord", "Minh", &format!("Tin {id}")) };
        app.on(0, Msg::Event(Event::Notices(vec![at(3, 300), at(2, 200), at(1, 100)])));
        assert_eq!(app.unread(), 3);
        let fx = app.on(1, Msg::Do(0, Action::NoticesRead));
        assert!(fx.iter().any(|e| matches!(e, Effect::Save(s) if s.notices_read == 300)));
        assert_eq!((app.unread(), app.notices.len()), (0, 3), "đã đọc thì vẫn còn trong danh sách");
        // Tin mới tới sau đó là chưa đọc.
        app.on(2, Msg::Event(Event::Notices(vec![at(4, 400), at(3, 300), at(2, 200), at(1, 100)])));
        assert_eq!(app.unread(), 1);
        let fx = app.on(3, Msg::Do(0, Action::NoticeClose(2)));
        assert!(fx.contains(&Effect::CloseNotice(Some(2))) && !fx.contains(&Effect::OpenNotice(2)));
        assert_eq!(app.notices.iter().map(|n| n.id).collect::<Vec<_>>(), [4, 3, 1]);
        let fx = app.on(4, Msg::Do(0, Action::NoticesClear));
        assert!(fx.contains(&Effect::CloseNotice(None)) && app.notices.is_empty());
    }

    #[test]
    fn fullscreen_edge_peek_respects_300ms_show_and_500ms_hide() {
        let mut peek = EdgePeek::default();
        // Chạm mép chưa đủ 300 ms rồi rời -> không hiện.
        assert!(!peek.step(100, true, false));
        assert!(!peek.step(350, true, false));
        assert!(!peek.step(360, false, false));
        assert!(!peek.shown);

        // Chạm mép đủ 300 ms -> trượt ra.
        assert!(!peek.step(500, true, false));
        assert!(!peek.step(799, true, false));
        assert!(peek.step(800, true, false));
        assert!(peek.shown);

        // Rời khỏi thanh nhưng quay lại trước 500 ms -> vẫn giữ.
        assert!(!peek.step(1_000, false, false));
        assert!(!peek.step(1_450, false, false));
        assert!(!peek.step(1_460, false, true));
        assert!(peek.shown);

        // Rời khỏi thanh đủ 500 ms -> ẩn lại.
        assert!(!peek.step(2_000, false, false));
        assert!(!peek.step(2_499, false, false));
        assert!(peek.step(2_500, false, false));
        assert!(!peek.shown);
    }
}

#[test]
fn blocked_glass_keeps_preference_and_rebuilds_wallpaper() {
    use crate::{data::GlassBlock, look::Material};
    let mut app = App::new(Default::default(), Default::default());
    app.config.appearance.glass = true;
    app.themes = vec![default_theme()];
    app.tint();
    app.set_glass_block(Some(GlassBlock::Unsupported));
    assert_eq!(app.material(), Material::FrostedGlass);
    assert_eq!(app.look().material, Material::Wallpaper);
    assert!(!app.glass());
    assert_eq!(app.themes[0].surface.material, Material::Wallpaper);
    app.set_glass_block(None);
    assert!(app.glass());
    assert_eq!(app.themes[0].surface.material, Material::FrostedGlass);
    app.config.appearance.material = Material::Solid;
    app.set_glass_block(Some(GlassBlock::Unsupported));
    assert_eq!(app.look().material, Material::Solid);
}
