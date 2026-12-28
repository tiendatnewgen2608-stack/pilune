//! Vòng chạy của thanh: nguồn báo sự kiện vào hàng đợi, luồng giao diện lấy hết một lượt, đưa qua
//! [`App::on`], làm các [`Effect`] rồi dựng lại một lần.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::process::ExitCode;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use pilune_core::app::{App, EdgePeek, Open, Pill};
use pilune_core::config::{Config, Edit, FullscreenBar, MotionFeel, SnapTool};
use pilune_core::data::{MonitorId, Ms, Rect, TrayClick, TrayId, WindowId};
use pilune_core::msg::{Action, Card, Effect, Emit, Event, Hot, Menu, Msg, Place, Why};
use pilune_core::update::{Update, ready_notice};
use pilune_core::{layout, procs, settings, snap as core_snap, taskmgr, widget};
use pilune_platform::agents::T3;
use pilune_platform::apps::{self, Apps};
use pilune_platform::arrange::Arrange;
use pilune_platform::artwork::{ArtPlayer, ArtworkSource};
use pilune_platform::catalog::{self, Catalog};
use pilune_platform::clips::Clips;
use pilune_platform::control::{self, ControlCenter};
use pilune_platform::dev::Dev;
use pilune_platform::downloads::Downloads;
use pilune_platform::files::Files;
use pilune_platform::find::Finder;
use pilune_platform::github::GitHubSource;
use pilune_platform::hooks::Hooks;
use pilune_platform::keys::{Keys, UiHealth, Want};
use pilune_platform::landing::Landing;
use pilune_platform::lyrics::LyricsSource;
use pilune_platform::machine::Machine;
use pilune_platform::media::MediaSource;
use pilune_platform::notices::Notices;
use pilune_platform::picker::{self, Pick, Picker};
use pilune_platform::plugins::Plugins;
use pilune_platform::procs::{self as platform_procs, Procs, QuietWindows};
use pilune_platform::quota::Quotas;
use pilune_platform::repos::{self, Repos};
use pilune_platform::screens::{self, Screen};
use pilune_platform::shelf::{self, Shelf};
use pilune_platform::sites::Sites;
use pilune_platform::status::{self, Status};
use pilune_platform::taskbar::Hidden;
use pilune_platform::taskmgr::{self as platform_taskmgr, TaskMgr};
use pilune_platform::tokens::TokenCount;
use pilune_platform::tray::{self, MenuWatch, Step, Tray};
use pilune_platform::wallpaper::Wallpaper;
use pilune_platform::walls::WallLibrary;
use pilune_platform::widgets::{Ctx, Widgets};
use pilune_platform::worker::{self, PollHandle, Worker};
use pilune_platform::update::Updater;
use pilune_platform::{autostart, clean, desktop, icons, idle, secrets, system};
use pilune_ui::node::{Key, Kick};
use pilune_ui::win::FileDrop;
use pilune_ui::{Frame, Input, RectF, Ui, Win};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, ReleaseCapture, SetCapture, VK_CONTROL, VK_DELETE, VK_DOWN, VK_END,
    VK_ESCAPE, VK_F, VK_HOME, VK_LEFT, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, CreateWindowExW, DefWindowProcW, GetCursorPos, GetForegroundWindow,
    GetWindowRect, HWND_TOP, IsIconic, KillTimer, PBT_APMRESUMEAUTOMATIC,
    PBT_APMSUSPEND, PostMessageW, PostQuitMessage,
    RegisterClassExW, SIZE_MINIMIZED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SetCoalescableTimer, SetForegroundWindow, SetTimer, SetWindowPos, WA_INACTIVE, WM_ACTIVATE, WM_APP,
    WM_CAPTURECHANGED, WM_ENDSESSION, WM_EXITSIZEMOVE, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_POWERBROADCAST, WM_SETTINGCHANGE, WM_SIZE, WM_SYSKEYDOWN, WM_TIMER,
    WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::w;

use crate::check::Check;
use crate::frames;
use crate::snap::{PinEvent, PinnedSnap, SnapOut, SnapOverlay};
use crate::view::{self, ARROW, Cluster, Cx, LYRIC_W, lyric_room, tray_key};

#[derive(Clone, Copy, Debug, Default)]
pub struct Options {
    /// Ẩn taskbar của Windows, nhận khay hệ thống và phím `Win`+số. Tắt để thử mà không đụng tới máy.
    pub take_over: bool,
    /// Tự mở mọi trang và thẻ, đo bộ nhớ rồi thoát.
    pub check: bool,
}

const WM_QUEUE: u32 = WM_APP + 1;
const WM_UI_PING: u32 = WM_APP + 2;
const TIMER_WAKE: usize = 1;
const TIMER_WAVE: usize = 2;
const TIMER_POP: usize = 3;
const TIMER_CHECK: usize = 4;
const TIMER_FS_EDGE: usize = 5;
pub(crate) const TIMER_TERM: usize = 6;
const TIMER_TRAY: usize = 7;
const TIMER_HOP: usize = 8;
const TIMER_TASKMGR_VIS: usize = 9;
const TIMER_ART_IDLE: usize = 10;
const TIMER_SWITCH: usize = 11;
const TIMER_DISPLAY: usize = 12;
/// Đóng bảng quá 10 giây thì bỏ hẳn bộ phát bìa động để trả RAM.
const ART_IDLE_MS: u32 = 10_000;
/// Chu kỳ kiểm tra cửa sổ Trình quản lý tác vụ có bị thu nhỏ hay che kín không (chỉ chạy khi cửa sổ đang mở).
const TASKMGR_VIS_MS: u32 = 1_000;
/// Nhịp xem menu của app khay còn mở không, chỉ chạy trong lúc nó mở.
const TRAY_MENU_MS: u32 = 100;
/// Thẻ khay mất quyền gõ trong chừng này sau cú bấm phải là do app mở menu.
const TRAY_MENU_OPENS: Ms = 3_000;
/// Mười lần mỗi giây. Đợt 0 đo được 15 lần làm `dwm.exe` tăng sát trần 0,5%.
const WAVE_MS: u32 = 100;
/// Chỉ chạy khi có app toàn màn hình ở chế độ `cham_mep`.
const FS_EDGE_MS: u32 = 50;

/// Cửa sổ nào của Pilune: thanh không bao giờ nhận phím, còn pill và thẻ thì có khi mở bằng cách bấm.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Role {
    Pill(MonitorId),
    Pop(MonitorId),
    /// Cửa sổ Cài đặt: tự nhận phím như mọi cửa sổ thường, nên không nằm trong phần giành và trả quyền gõ.
    Settings,
    /// Cửa sổ Trình quản lý tác vụ: cửa sổ độc lập, tự nhận phím và tự quản lý vòng đời.
    TaskMgr,
}

#[derive(Default)]
struct TaskMgrUi {
    hwnd: HWND,
    scale: f32,
    scrollbar: Option<RectF>,
    max_scroll: f32,
    dragging_scroll: bool,
    search_rect: Option<RectF>,
    search_focused: bool,
    on_processes: bool,
    has_overlay: bool,
}

#[path = "term.rs"]
mod term;
mod diagnostics;

fn admin_update() -> &'static str {
    pilune_core::t!("Trợ thủ quyền quản trị cần cập nhật", "The administrator helper needs an update")
}

fn admin_hint() -> &'static str {
    pilune_core::t!("Game này chạy quyền quản trị nên Windows giữ Alt+Tab", "This game runs as administrator, so Windows keeps Alt+Tab")
}

enum Item {
    PreparePage(MonitorId, usize),
    AdminSetup(bool, bool),
    AdminStatus(bool),
    Term(term::Event),
    Shells(Vec<String>),
    ConfigIo { text: String, error: bool },
    Diagnostics(u32, String),
    Msg(Msg),
    Pick(Pick),
    Prompt(prompt::Cmd),
    Snap(SnapOut),
    SnapReopen(pilune_core::data::Bitmap),
    Pin(PinEvent),
    OcrDone(Result<pilune_platform::snap::OcrOut, pilune_platform::snap::OcrError>),
    FocusLost(Role),
    Activated(Role),
    WantKeys(Role),
    TaskMgrFocusSearch,
    ScreensChanged,
    DisplaySettled,
    OverlayReady,
    GlassCheck,
    ArtReady,
    ArtLoading(pilune_core::artwork::ArtKey),
}

/// Hàng đợi từ mọi luồng về luồng giao diện. Nhiều tin dồn lại chỉ gửi một thông điệp Windows.
#[derive(Default)]
struct Queue {
    items: Mutex<Vec<Item>>,
    posted: AtomicBool,
    host: AtomicIsize,
}

impl Queue {
    fn push(&self, item: Item) {
        self.items.lock().unwrap().push(item);
        self.post();
    }
    fn post(&self) {
        let host = self.host.load(Ordering::Acquire);
        if host != 0 && !self.posted.swap(true, Ordering::AcqRel) {
            // SAFETY: Chỉ gửi mã tin. Cửa sổ đã đóng thì Windows trả lỗi, không sao.
            if unsafe { PostMessageW(Some(HWND(host as _)), WM_QUEUE, WPARAM(0), LPARAM(0)) }.is_err() {
                self.posted.store(false, Ordering::Release);
            }
        }
    }
    fn take(&self) -> Vec<Item> {
        self.posted.store(false, Ordering::Release);
        std::mem::take(&mut self.items.lock().unwrap())
    }
}

thread_local! {
    static SHELL: RefCell<Option<Shell>> = const { RefCell::new(None) };
}

struct Monitor {
    screen: Screen,
    bar: Win<Action>,
    pill: Win<Action>,
    clusters: Vec<(Cluster, RectF)>,
    pill_rect: RectF,
    bar_tucked: bool,
    pill_tucked: bool,
    bar_frames: Vec<Frame<Action>>,
    pill_frames: Vec<Frame<Action>>,
    lyric_room: f32,
    fs_peek: EdgePeek,
    wait_for_display: bool,
}

/// Các nguồn dữ liệu. Thứ tự khai báo là thứ tự dừng: trả phím và khay trước, taskbar sau cùng.
struct Sources {
    update: Updater,
    keys: Option<Keys>,
    admin: Option<pilune_platform::elevation::Client>,
    admin_busy: bool,
    admin_game: Option<MonitorId>,
    admin_notified: bool,
    tray: Option<Tray>,
    _status: Status,
    wallpaper: Wallpaper,
    apps: Apps,
    /// `None` khi chỉ kiểm tra.
    landing: Option<Landing>,
    media: MediaSource,
    notices: Notices,
    machine: Machine,
    procs: Procs,
    taskmgr: TaskMgr,
    quotas: Quotas,
    sessions: pilune_platform::tokens::SessionWatch,
    trees: pilune_platform::worktrees::Browser,
    t3: Option<T3>,
    catalog: Catalog,
    repos: Repos,
    finder: Finder,
    control: ControlCenter,
    github: GitHubSource,
    dev: Dev,
    _sites: Sites,
    /// `None` khi người dùng tắt kho tạm.
    clips: Option<Clips>,
    walls: WallLibrary,
    sweep: pilune_platform::sweep::Session,
    sort: pilune_platform::sort::Session,
    widgets: Widgets,
    plugins: Plugins,
    tokens: TokenCount,
    hooks: Hooks,
    shelf: Shelf,
    lyrics: LyricsSource,
    artwork: ArtworkSource,
    /// `None` khi người dùng tắt báo tải file trên pill.
    downloads: Option<Downloads>,
    _idle: PollHandle,
    quiet: Option<QuietWindows>,
    hidden: Option<Hidden>,
}

/// Icon trên thanh đáp lại cửa sổ: phồng lên khi cửa sổ vừa bay về, nảy từng nhịp trong lúc app đang mở.
struct Hop {
    app: String,
    at: Ms,
    /// Số nhịp nảy còn lại. `None` là một lần phồng.
    jumps: Option<u8>,
    /// Số cửa sổ lúc bấm mở: có thêm cửa sổ là app đã lên, thôi nảy.
    windows: usize,
}

/// Cửa sổ bay về tới icon mất chừng này kể từ lúc Pilune biết nó đang thu nhỏ.
const LAND_MS: Ms = 130;
const JUMP_MS: Ms = 620;

struct Shell {
    next_ram: Ms,
    bar_asleep: bool,
    term: term::Terminal,
    app: App,
    src: Sources,
    files: Files,
    worker: Worker,
    emit: Emit,
    focus_read: Option<(pilune_core::focus::Probe, pilune_platform::focus::Reading)>,
    arrange: Arc<Arrange>,
    queue: Arc<Queue>,
    host: HWND,
    ui: Rc<Ui>,
    /// Danh sách màn hình gốc theo DPI của Windows, trước khi nhân hệ số `[appearance] size`.
    raw_screens: Vec<Screen>,
    monitors: Vec<Monitor>,
    pop: Win<Action>,
    pop_on: Option<MonitorId>,
    /// Chỗ thẻ đang mở chảy ra, chốt từ lúc mở.
    pop_anchor: Option<(Place, RectF)>,
    pop_frames: Vec<Frame<Action>>,
    /// Alt+Tab. Cửa sổ riêng vì ảnh trực tiếp đè lên mọi thứ khác trong cùng cửa sổ.
    switch: Win<Action>,
    /// Cửa sổ toàn màn hình đã nhường chỗ cho bảng Alt+Tab, để trả lại khi huỷ chọn.
    switch_back: Option<HWND>,
    /// Đợi luồng kích hoạt chuyển tiêu điểm trước khi ẩn bảng đang ở trước.
    switch_wait: Option<Instant>,
    screens_pending: bool,
    switch_frames: Vec<Frame<Action>>,
    /// Cửa sổ Cài đặt, chỉ tạo khi mở lần đầu rồi dùng lại.
    settings: Option<Win<Action>>,
    settings_frames: Vec<Frame<Action>>,
    /// Cửa sổ Trình quản lý tác vụ: tạo khi mở, đóng là huỷ hẳn để trả toàn bộ bộ nhớ vẽ.
    taskmgr: Option<Win<Action>>,
    taskmgr_frames: Vec<Frame<Action>>,
    taskmgr_ui: Rc<RefCell<TaskMgrUi>>,
    taskmgr_vis_on: bool,
    taskmgr_page: Option<taskmgr::Page>,
    ui_health: UiHealth,
    /// Đang lấy màu: cửa sổ nhận chuột, và cửa sổ của kính lúp.
    picking: Option<(Picker, Win<Action>)>,
    /// Nếu đang lấy màu cho trang Cài đặt → Giao diện thay vì tiện ích Lấy màu.
    picking_for: Option<settings::ThemeColorSlot>,
    chat: Option<pilune_platform::ask::Run>,
    /// Lớp phủ chụp màn hình đang mở; thả ra là trả ngay bộ nhớ ảnh các màn hình.
    snapping: Option<SnapOverlay>,
    /// Các ảnh đã ghim nổi lên màn hình.
    prompt: Option<Box<prompt::Prompt>>,
    pinned_snaps: Vec<PinnedSnap>,
    /// Cửa sổ đang giữ quyền gõ, và cửa sổ của app khác để trả lại khi đóng.
    typing: Option<Role>,
    /// Mạng Wi-Fi đang có ô mật khẩu.
    asking: Option<String>,
    /// Màn hình đang mở danh sách Kho tạm có ô tìm cần tự nhận tiêu điểm.
    clips_focus: Option<MonitorId>,
    /// Lần bấm phải gần nhất vào icon trong thẻ khay, và menu của app đang mở từ đó.
    tray_right: Option<(Ms, MenuWatch)>,
    tray_menu: Option<MenuWatch>,
    focus_back: HWND,
    placed: Vec<(TrayId, Rect)>,
    wave: [f32; 4],
    wave_step: usize,
    wave_on: bool,
    fs_edge_on: bool,
    art_player: Option<ArtPlayer>,
    art_surface_id: u64,
    art_idle: ArtIdle,
    art_loading: Option<pilune_core::artwork::ArtKey>,
    /// File `.mp4` gần nhất phát lỗi, tránh mở lặp lại ở mỗi khung hình.
    art_failed_path: Option<std::path::PathBuf>,
    hops: Vec<Hop>,
    opt: Options,
    check: Option<Check>,
}

/// Giữ dấu album sau khi trả bộ giải mã để lần vẽ sau không mở lại.
#[derive(Default)]
struct ArtIdle {
    prepared: Option<std::path::PathBuf>,
    deadline: Option<u64>,
}

impl ArtIdle {
    fn activate(&mut self, path: &std::path::Path, panel_open: bool, playing: bool, has_player: bool, at: u64) -> bool {
        let changed = self.prepared.as_deref() != Some(path);
        if !panel_open && !has_player && (!changed || !playing) {
            return false;
        }
        if changed {
            self.prepared = Some(path.to_path_buf());
        }
        if panel_open {
            self.deadline = None;
        } else if changed || self.deadline.is_none() {
            self.deadline = Some(at + u64::from(ART_IDLE_MS));
        }
        true
    }

    fn expired(&self, at: u64) -> bool {
        self.deadline.is_some_and(|d| at >= d)
    }
}

#[test]
fn art_idle_releases_once_and_only_reopens_on_demand() {
    let path = std::path::Path::new("album.mp4");
    let mut idle = ArtIdle::default();
    assert!(idle.activate(path, false, true, false, 0));
    assert!(idle.activate(path, false, true, true, 9_000));
    assert!(!idle.expired(9_999));
    assert!(idle.expired(10_000));
    idle.deadline.take();
    assert!(!idle.activate(path, false, true, false, 11_000));
    assert!(idle.activate(path, true, true, false, 12_000));
    assert!(idle.activate(path, false, true, true, 13_000));
    assert!(idle.activate(path, true, true, true, 22_999));
    assert!(!idle.expired(23_000));
    assert!(idle.activate(path, false, true, true, 24_000));
    assert!(idle.activate(std::path::Path::new("other.mp4"), false, true, true, 29_000));
    assert!(!idle.expired(34_000));
    assert!(idle.expired(39_000));
}

fn now() -> u64 {
    // SAFETY: Không có tham số. Cùng đồng hồ với `Media::at`.
    unsafe { GetTickCount64() }
}

/// Chạy thanh tới khi người dùng thoát.
pub fn run(opt: Options) -> ExitCode {
    match start(opt) {
        Ok(()) => {}
        Err(e) => {
            eprintln!("Không mở được Pilune: {e}");
            return ExitCode::FAILURE;
        }
    }
    let queue = SHELL.with_borrow(|s| s.as_ref().map(|s| s.queue.clone())).unwrap_or_default();
    let result = pilune_ui::run(move || queue.push(Item::ScreensChanged));
    let mut shell = SHELL.with_borrow_mut(Option::take);
    let failed = shell.as_mut().and_then(|s| s.check.take()).map(Check::finish).unwrap_or_default();
    drop(shell);
    for f in &failed {
        println!("LỖI: {f}");
    }
    if result.is_ok() && failed.is_empty() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

fn start(opt: Options) -> windows::core::Result<()> {
    let queue = Arc::new(Queue::default());
    let emit: Emit = {
        let queue = queue.clone();
        Arc::new(move |ev| queue.push(Item::Msg(Msg::Event(ev))))
    };
    #[cfg(feature = "measure")]
    pilune_ui::measure::startup("bar");
    let worker = Worker::start();
    // Đọc trong lúc dựng UI, vẫn có đủ dữ liệu trước khi nhận lệnh mở Start.
    let (send, ready) = std::sync::mpsc::channel();
    worker.run(move || {
        let _ = send.send((Catalog::cached(&Files::local_dir()), desktop::display_name()));
    });
    let ui = Ui::new()?;
    #[cfg(feature = "measure")]
    pilune_ui::measure::startup("Ui");
    let host = host_window()?;
    let raw_screens = screens::screens()?;
    #[cfg(feature = "measure")]
    pilune_ui::measure::startup("màn hình");
    let (files, mut config, saved) = Files::open(emit.clone());
    pilune_platform::status::set_wlan_logger(files.logger());
    let license = files.local().join("licenses.txt");
    worker.run(move || {
        if license.is_file() {
            let _ = sync_license(&license);
        }
    });
    let first_open = files.config_created();
    first_run(&files, &mut config, !opt.check);
    apply_language(&config);
    apply_look_ui(&ui, &config);
    let screens = scale_screens(&raw_screens, &config);

    #[cfg(feature = "measure")]
    pilune_ui::measure::startup("cấu hình");
    // Ẩn taskbar trước rồi mới nhận khay, để icon khay không nháy trên taskbar cũ.
    let hidden = opt.take_over.then(|| Hidden::start(&with_bar(&screens, &config), &frames::reserved(&config), emit.clone()));
    let hidden = match hidden {
        Some(Err(reason)) => {
            files.log("taskbar", &reason);
            emit(Event::TaskbarBusy(reason));
            None
        }
        other => other.and_then(Result::ok),
    };
    #[cfg(feature = "measure")]
    pilune_ui::measure::startup("vùng thanh");
    let ui_health = UiHealth::new(host.0 as isize, WM_UI_PING);
    let log = |what: &str, e: String| files.log(what, &e);
    let tray = opt.take_over.then(|| Tray::start(emit.clone()).map_err(|e| log("tray", e)).ok()).flatten();
    let keys = opt
        .take_over
        .then(|| hot_keys(&queue, &config, hidden.is_some(), &ui_health).map_err(|e| log("keys", e.to_string())).ok())
        .flatten();
    #[cfg(feature = "measure")]
    pilune_ui::measure::startup("khay và phím");
    let t3 = config.t3code.enabled.then(|| T3::start(&worker, emit.clone())).flatten();
    let (cached, name) = ready.recv().unwrap_or_else(|_| (Catalog::cached(files.local()), desktop::display_name()));
    let src = Sources {
        admin: (opt.take_over && !opt.check && config.permissions.admin)
            .then(|| admin_keys(&queue, &config, hidden.is_some(), &ui_health))
            .flatten(),
        admin_busy: false,
        admin_game: None,
        admin_notified: false,
        keys,
        tray,
        _status: Status::start(&worker, emit.clone()),
        wallpaper: Wallpaper::start(
            &worker,
            &screens,
            |path, max| pilune_ui::load(path, max).ok(),
            pilune_ui::backdrop,
            emit.clone(),
        ),
        apps: Apps::start(&worker, emit.clone()),
        landing: (!opt.check).then(Landing::start),
        media: MediaSource::start(emit.clone(), pilune_ui::load_cover),
        notices: Notices::start(&worker, own_banners(&config, opt.check, hidden.is_some()), emit.clone()),
        machine: Machine::start(&worker, emit.clone()),
        procs: Procs::start(&worker, emit.clone()),
        taskmgr: TaskMgr::start(&worker, files.local().into(), config.task_manager.history, emit.clone()),
        quotas: Quotas::start(&worker, config.t3code.enabled, saved.quotas.clone(), emit.clone()),
        sessions: pilune_platform::tokens::SessionWatch::start(&worker, emit.clone()),
        trees: Default::default(),
        t3,
        catalog: Catalog::start(&worker, files.local().into(), cached, emit.clone()),
        repos: Repos::start(&worker, config.start.project_folders.clone(), emit.clone()),
        finder: Finder::start(emit.clone()),
        control: ControlCenter::start(&worker, &screens, emit.clone()),
        github: GitHubSource::start(&worker, config.github.enabled, emit.clone()),
        dev: Dev::start(&worker, config.dev_ports.extra.clone(), emit.clone()),
        _sites: Sites::start(&worker, config.sites.server.clone(), emit.clone()),
        clips: config.clipboard.enabled.then(|| Clips::start(files.local().into(), emit.clone())),
        walls: walls(&worker, &files, &config, &screens, &emit),
        sweep: Default::default(),
        sort: pilune_platform::sort::Session::start(
            files.config_path().with_file_name("sort.toml"),
            files.local().join("sort"),
            emit.clone(),
        ),
        widgets: Widgets::new(Ctx {
            worker: worker.clone(),
            emit: emit.clone(),
            local: files.local().into(),
            config: config.clone(),
        }),
        plugins: Plugins::start(&worker, files.config_path().with_file_name("plugin"), &config, emit.clone(), Box::new(files.logger())),
        tokens: TokenCount::start(&worker, config.t3code.enabled, emit.clone()),
        hooks: Hooks::start(&worker, !config.t3code.enabled, emit.clone()),
        shelf: Shelf::start(&worker, files.local().join("shelf.json"), emit.clone()),
        lyrics: LyricsSource::start(emit.clone()),
        artwork: ArtworkSource::start(files.local().join("motion-cover"), emit.clone()),
        downloads: config.pill.download_notices.then(|| Downloads::start(emit.clone())),
        _idle: idle::watch(&worker, emit.clone()),
        quiet: (!opt.check && config.ram.quiet_windows && hidden.is_some())
            .then(|| QuietWindows::start(platform_procs::quiet_state_path(files.local()))),
        update: Updater::start(&worker, config.updates.auto && !opt.check, emit.clone(), files.logger()),
        hidden,
    };
    src.apps.watch_bounds(config.bar.auto_hide.smart());
    src.apps.pinned(&config.apps.meta_ids());
    if !config.apps.icons.is_empty() {
        let icon_dir = files.local().join("icon");
        let entries = config.apps.icons.clone();
        let emit_icons = emit.clone();
        worker.run(move || {
            let loaded = icons::load_custom_icons(&icon_dir, &entries, 48);
            emit_icons(Event::CustomIcons(loaded));
        });
    }
    src.quotas.refresh(Why::Idle);

    // Hỏi Task Scheduler mất vài chục mili giây, không bắt thanh chờ.
    {
        let (emit, log, upgrade) = (emit.clone(), files.logger(), opt.take_over && !opt.check);
        worker.run(move || {
            if upgrade && let Err(e) = autostart::upgrade() {
                log("autostart", &e.to_string());
            }
            emit(Event::Autostart(autostart::enabled()));
        });
    }
    #[cfg(feature = "measure")]
    pilune_ui::measure::startup("nguồn dữ liệu");
    let pop = {
        let queue = queue.clone();
        Win::new(&ui, true, move |input| {
            // Thẻ chỉ mở ở một màn hình, nên màn hình thật được điền lúc lấy khỏi hàng đợi.
            queue.push(item(input, Role::Pop(MonitorId::MAX), MonitorId::MAX));
        })?
    };
    if let Err(e) = pop.accept_files() {
        files.log("processes", &e.to_string());
    }
    let switch = {
        let queue = queue.clone();
        Win::new(&ui, false, move |input| queue.push(item(input, Role::Pop(MonitorId::MAX), MonitorId::MAX)))?
    };
    #[cfg(feature = "measure")]
    pilune_ui::measure::startup("cửa sổ phụ");
    let mut app = App::new(config, saved);
    let mut decimal = [0u16; 4];
    // SAFETY: Tên null chọn vùng người dùng, Windows chỉ ghi trong lát cắt được truyền.
    let written = unsafe {
        use windows::Win32::Globalization::{GetLocaleInfoEx, LOCALE_SDECIMAL};
        GetLocaleInfoEx(windows::core::PCWSTR::null(), LOCALE_SDECIMAL, Some(&mut decimal))
    };
    app.start.decimal_point = written == 2 && decimal[0] == u16::from(b'.');
    let themes_path = files.config_path().with_file_name("themes.toml");
    if let Ok(text) = std::fs::read_to_string(&themes_path) {
        app.custom_themes = pilune_core::look::parse_custom_themes(&text);
    }
    app.name = name;
    app.home_dir = std::env::var("USERPROFILE").unwrap_or_default();
    app.taskbar_shown = src.hidden.is_none();
    app.set_glass_block(ui.glass_block());
    app.power_saver = pilune_platform::artwork::is_power_saver();
    if first_open && !opt.check {
        app.settings = Some(settings::Settings {
            tab: settings::Tab::Hello,
            hello: true,
            ..settings::Settings::default()
        });
        app.settings_up = true;
    }
    src.repos.count_commits(app.config.github.enabled);
    #[cfg(feature = "measure")]
    pilune_ui::measure::startup("App");
    let mut shell = Shell {
        focus_read: None,
        next_ram: now() + 60_000,
        bar_asleep: false,
        term: Default::default(),
        app,
        src,
        files,
        worker,
        emit,
        arrange: Arc::default(),
        queue: queue.clone(),
        host,
        ui,
        raw_screens,
        monitors: Vec::new(),
        pop,
        pop_on: None,
        pop_anchor: None,
        pop_frames: Vec::new(),
        switch,
        switch_back: None,
        switch_wait: None,
        screens_pending: false,
        switch_frames: Vec::new(),
        settings: None,
        settings_frames: Vec::new(),
        taskmgr: None,
        taskmgr_frames: Vec::new(),
        taskmgr_ui: Rc::new(RefCell::new(TaskMgrUi::default())),
        taskmgr_vis_on: false,
        taskmgr_page: None,
        ui_health,
        picking: None,
        picking_for: None,
        chat: None,
        snapping: None,
        prompt: None,
        pinned_snaps: Vec::new(),
        typing: None,
        asking: None,
        clips_focus: None,
        tray_right: None,
        tray_menu: None,
        focus_back: HWND::default(),
        placed: Vec::new(),
        wave: [0.0; 4],
        wave_step: 0,
        wave_on: false,
        fs_edge_on: false,
        art_player: None,
        art_surface_id: 0,
        art_idle: ArtIdle::default(),
        art_loading: None,
        art_failed_path: None,
        hops: Vec::new(),
        opt,
        check: opt.check.then(Check::new),
    };
    let mut effects = Vec::new();
    shell.set_screens(screens, &mut effects)?;
    #[cfg(feature = "measure")]
    pilune_ui::measure::startup("cửa sổ thanh");
    shell.render();
    #[cfg(feature = "measure")]
    pilune_ui::measure::startup("đã gọi hiện thanh");
    for effect in effects {
        shell.perform(effect);
    }
    if opt.check {
        shell.timer(TIMER_CHECK, Some(500));
    }
    SHELL.set(Some(shell));
    queue.host.store(host.0 as isize, Ordering::Release);
    queue.post();
    Ok(())
}

fn sync_license(path: &std::path::Path) -> std::io::Result<()> {
    let text = include_bytes!("../../../THIRD-PARTY-NOTICES.md");
    if std::fs::read(path).as_deref().ok() != Some(text.as_slice()) {
        pilune_platform::files::write_atomic_file(path, text)?;
    }
    Ok(())
}

#[test]
fn v37_license_refresh() {
    let dir = std::env::temp_dir().join(format!("pilune-license-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("licenses.txt");
    std::fs::write(&path, b"old").unwrap();
    sync_license(&path).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), include_bytes!("../../../THIRD-PARTY-NOTICES.md").as_slice());
    std::fs::remove_dir_all(dir).unwrap();
}

fn glass_blur_sigma(c: &Config) -> f32 {
    pilune_core::look::GlassTune {
        blur: c.appearance.glass_blur,
        opacity: c.appearance.glass_tint,
        tint: c.appearance.glass_saturation,
    }
    .blur_sigma()
}

/// Áp độ đậm chữ, kiểu chuyển động, độ mờ kính mờ và hệ số cỡ giao diện vào `Ui`.
fn apply_look_ui(ui: &Ui, c: &Config) {
    ui.set_ui_scale(c.appearance.size.factor());
    ui.set_weight_shift(c.appearance.font_weight.delta());
    ui.set_motion(c.appearance.motion == MotionFeel::Smooth, c.appearance.motion_speed.factor());
    ui.set_glass_blur(glass_blur_sigma(c));
}

/// Đồng bộ độ mờ kính mờ với `Ui` sau mỗi đợt xử lý tin nhắn, xoá bộ nhớ đệm khung khi độ mờ thật sự đổi.
fn sync_glass_blur_after_batch(ui: &Ui, c: &Config, clear_frames: impl FnOnce()) -> bool {
    if !ui.set_glass_blur(glass_blur_sigma(c)) {
        return false;
    }
    clear_frames();
    true
}

/// Nhân cỡ giao diện vào tỉ lệ DPI của từng màn hình ở một chỗ duy nhất.
fn scale_screens(raw: &[Screen], c: &Config) -> Vec<Screen> {
    let factor = c.appearance.size.factor();
    raw.iter()
        .map(|s| {
            let mut s = s.clone();
            s.info.scale *= factor;
            s
        })
        .collect()
}

/// Vùng làm việc khả dụng của màn hình, lùi về khung toàn màn nếu hệ thống không báo work area.
fn usable_rect(screen: &Screen) -> Rect {
    if screen.work.w > 0 && screen.work.h > 0 { screen.work } else { screen.info.rect }
}

/// Khoá phiên RDP hoặc rút màn cuối có lúc báo danh sách rỗng. Giữ thanh cũ tới khi có màn thật.
fn displays_changed<T: PartialEq>(old: &[T], new: &[T]) -> bool {
    !new.is_empty() && old != new
}

/// Màn để đặt cửa sổ, `None` khi máy chưa báo màn nào.
fn window_monitor(requested: usize, count: usize) -> Option<usize> {
    Some(requested.min(count.checked_sub(1)?))
}

#[test]
fn other_pc_first_run_waits_for_a_screen_before_placing_settings() {
    assert_eq!(window_monitor(0, 0), None);
    assert_eq!(window_monitor(3, 1), Some(0));
}

#[test]
fn other_pc_empty_display_snapshot_cannot_replace_the_last_screen() {
    assert!(!displays_changed(&[1], &[]));
    assert!(displays_changed(&[], &[1]));
    assert!(displays_changed(&[1, 2], &[2]));
    assert!(!displays_changed(&[1], &[1]));
}

/// Những màn hình có thanh.
fn with_bar(screens: &[Screen], c: &Config) -> Vec<Screen> {
    let mut shown: Vec<_> = screens.iter().enumerate()
        .filter(|(i, s)| c.bar.enabled_for(*i, &s.key)).map(|(_, s)| s.clone()).collect();
    if shown.is_empty() { shown.extend(screens.first().cloned()); }
    shown
}

fn walls(worker: &Worker, files: &Files, config: &Config, screens: &[Screen], emit: &Emit) -> WallLibrary {
    let folder = config.wallpaper.folder.clone();
    WallLibrary::start(worker, files.local(), folder, screens, |path, max| pilune_ui::load(path, max).ok(), emit.clone())
}

/// Lần chạy đầu: chép app ghim và icon khay đang hiện từ taskbar của Windows vào file cấu hình.
fn first_run(files: &Files, config: &mut Config, write: bool) {
    if config.apps.pinned.is_none() {
        let pins = apps::taskbar_pins();
        if write {
            files.edit(&Edit::PinnedApps(pins.clone()));
        }
        config.apps.pinned = Some(pins);
    }
    if config.tray.pinned.is_none() {
        let pinned = tray::default_pins();
        if write {
            files.edit(&Edit::Tray { pinned: pinned.clone(), order: config.tray.order.clone() });
        }
        config.tray.pinned = Some(pinned);
    }
    if config.start.pinned.is_none() {
        let pins = catalog::start_pins();
        if write {
            files.edit(&Edit::StartPins(pins.clone()));
        }
        config.start.pinned = Some(pins);
    }
}

fn keys_want(config: &Config, hidden: bool) -> Want {
    let pilune_snap = config.screenshot.tool == SnapTool::Pilune;
    Want {
        win: config.start.win_key,
        disable_game_win: config.keys.block_win_in_games,
        tab: config.start.alt_tab,
        win_a: config.keys.win_a,
        win_b: config.keys.win_b,
        win_v: config.keys.win_v && config.clipboard.enabled,
        win_n: config.keys.win_n,
        win_s: config.keys.win_s,
        win_x: config.keys.win_x,
        ctrl_shift_esc: config.keys.ctrl_shift_esc,
        volume: config.keys.volume,
        numbers: hidden,
        prtsc: pilune_snap && config.screenshot.print_screen,
        chat: config
            .chat
            .enabled
            .then(|| core_snap::parse_shortcut(&config.chat.shortcut))
            .flatten(),
        snap: pilune_snap
            .then(|| core_snap::parse_shortcut(&config.screenshot.shortcut))
            .flatten(),
        terminal: config.terminal.hotkey(),
    }
}

fn apply_language(config: &Config) {
    use pilune_core::lang;
    lang::select(config.appearance.language, || !pilune_platform::system::speaks_vietnamese());
}

/// Phím trợ thủ quyền quản trị vừa báo.
static ADMIN_KEY: Mutex<Option<(Hot, Instant)>> = Mutex::new(None);

/// Giữ Win+V trong game: lần đầu tới từ trợ thủ, bảng Pilune lên trước, rồi những lần lặp tới hook thường. Đó không phải
/// lần bấm mới, nhận thì bảng vừa mở lại đóng.
fn repeats(last: &mut Option<(Hot, Instant)>, key: Hot, now: Instant) -> bool {
    if matches!(key, Hot::Switch { .. } | Hot::VolumeUp | Hot::VolumeDown | Hot::VolumeMute | Hot::Commit | Hot::Cancel) {
        return false;
    }
    let same = last.is_some_and(|(k, at)| k == key && now.saturating_duration_since(at) < Duration::from_millis(600));
    *last = same.then_some((key, now));
    same
}

#[test]
fn held_admin_key_does_not_toggle_twice() {
    let at = Instant::now();
    let ms = |n| at + Duration::from_millis(n);
    let mut last = Some((Hot::Clips, at));
    assert!(repeats(&mut last, Hot::Clips, ms(500)) && repeats(&mut last, Hot::Clips, ms(900)));
    assert!(!repeats(&mut last, Hot::Clips, ms(1600)), "nhả rồi bấm lại là lần mới");
    let mut last = Some((Hot::Clips, at));
    assert!(!repeats(&mut last, Hot::Win, ms(100)));
    let mut last = Some((Hot::Switch { back: false }, at));
    assert!(!repeats(&mut last, Hot::Switch { back: false }, ms(30)));
}

fn admin_keys(queue: &Arc<Queue>, c: &Config, hidden: bool, health: &UiHealth) -> Option<pilune_platform::elevation::Client> {
    let (keys, status) = (queue.clone(), queue.clone());
    pilune_platform::elevation::Client::start(
        keys_want(c, hidden),
        health.clone(),
        move |key| {
            *ADMIN_KEY.lock().unwrap() = Some((key, Instant::now()));
            keys.push(Item::Msg(Msg::Do(0, Action::Hot(key))));
        },
        move |running| status.push(Item::AdminStatus(running)),
    )
    .ok()
}

fn hot_keys(queue: &Arc<Queue>, config: &Config, hidden: bool, health: &UiHealth) -> std::io::Result<Keys> {
    let queue = queue.clone();
    let want = keys_want(config, hidden);
    // Màn hình thật được điền lúc lấy khỏi hàng đợi.
    Keys::start_with_health(want, Some(health.clone()), move |key| {
        if !repeats(&mut ADMIN_KEY.lock().unwrap(), key, Instant::now()) {
            queue.push(Item::Msg(Msg::Do(0, Action::Hot(key))));
        }
    })
}

fn drag_target(click: Option<&Action>) -> Action {
    match click {
        Some(Action::AppClick(id)) => Action::DragApp(id.clone()),
        Some(Action::WindowClick(id)) => Action::DragWindow(*id),
        _ => Action::DragAway,
    }
}

fn item(input: Input<Action>, role: Role, monitor: MonitorId) -> Item {
    match input {
        Input::PreparePage(page) => Item::PreparePage(monitor, page),
        Input::Do(Action::TrayClick(id, TrayClick::Right, _))
            if {
                // SAFETY: Đọc trạng thái phím Shift ngay trong callback WM_RBUTTONUP (cả trên thanh không giữ bàn phím).
                unsafe { GetAsyncKeyState(i32::from(VK_SHIFT.0)) < 0 }
            } =>
        {
            Item::Msg(Msg::Do(monitor, Action::Open(Place::Menu(Menu::Tray(id)))))
        }
        Input::Do(Action::TaskMgr(taskmgr::Do::RowClick { key, .. })) if role == Role::TaskMgr => {
            // SAFETY: Đọc trạng thái Ctrl và Shift ngay trong cú bấm chuột lên hàng tiến trình.
            let (ctrl, shift) = unsafe {
                (GetAsyncKeyState(i32::from(VK_CONTROL.0)) < 0, GetAsyncKeyState(i32::from(VK_SHIFT.0)) < 0)
            };
            Item::Msg(Msg::Do(monitor, Action::TaskMgr(taskmgr::Do::RowClick { key, ctrl, shift })))
        }
        Input::Do(a) => Item::Msg(Msg::Do(monitor, a)),
        Input::Escape if role == Role::TaskMgr => Item::Msg(Msg::Do(0, Action::TaskMgr(taskmgr::Do::Escape))),
        Input::Close if role == Role::TaskMgr => Item::Msg(Msg::Do(0, Action::TaskMgr(taskmgr::Do::Close))),
        Input::Escape if role == Role::Settings => Item::Msg(Msg::Do(0, Action::Settings(settings::Do::Escape))),
        Input::Close => Item::Msg(Msg::Do(0, Action::Settings(settings::Do::Close))),
        Input::Escape => Item::Msg(Msg::Do(monitor, Action::Back)),
        Input::Activated => Item::Activated(role),
        Input::FocusLost => Item::FocusLost(role),
        Input::WantKeys => Item::WantKeys(role),
        Input::FileDrop(FileDrop::Enter) if matches!(role, Role::Pop(_)) => {
            Item::Msg(Msg::Do(monitor, Action::Procs(procs::Do::Drag(true))))
        }
        Input::FileDrop(FileDrop::Leave) if matches!(role, Role::Pop(_)) => {
            Item::Msg(Msg::Do(monitor, Action::Procs(procs::Do::Drag(false))))
        }
        Input::FileDrop(FileDrop::Drop(paths)) if matches!(role, Role::Pop(_)) => {
            Item::Msg(Msg::Do(monitor, Action::Procs(procs::Do::Drop(paths))))
        }
        Input::FileDrop(FileDrop::Enter) => Item::Msg(Msg::Do(monitor, Action::ShelfDrag(true))),
        Input::FileDrop(FileDrop::Leave) => Item::Msg(Msg::Do(monitor, Action::ShelfDrag(false))),
        Input::FileDrop(FileDrop::Drop(paths)) => Item::Msg(Msg::Do(monitor, Action::ShelfDrop(paths))),
    }
}

/// Nhóm việc cho bộ đếm CPU, không mang nội dung.
fn kind(item: &Item) -> &'static str {
    match item {
        Item::Msg(Msg::Event(e)) => match e {
            Event::Sample(_) => "sample",
            Event::Wake => "timer",
            Event::Media(_) => "music",
            Event::Tray(_) => "tray",
            Event::Apps(_) => "apps",
            _ => "event",
        },
        Item::Msg(Msg::Do(..)) => "action",
        Item::Term(_) => "terminal",
        Item::GlassCheck => "glass",
        _ => "other",
    }
}

impl Shell {
    fn pump(&mut self) {
        if crate::ram::due(now(), &mut self.next_ram) {
            let pics = crate::ram::images(&self.app);
            let raw = self.src.clips.as_ref().map(Clips::image_bytes);
            let layers = self.monitors.iter().flat_map(|m| [&m.bar, &m.pill])
                .chain([&self.pop, &self.switch]).chain(&self.settings).chain(&self.taskmgr)
                .map(Win::layer_bytes).sum();
            let text = pilune_ui::text::cache_bytes();
            let log = self.files.logger();
            let costs = crate::ram::take_costs();
            self.worker.slow(move || {
                let bytes = raw.and_then(|rx| rx.recv_timeout(std::time::Duration::from_millis(100)).ok()).unwrap_or(0);
                log("ram", &crate::ram::line(pics, bytes, layers, text));
                log("cpu", &costs);
                log("tray", &format!("{:?} {:x?}", pilune_platform::tray::counts(), pilune_platform::tray::busiest()));
            });
        }
        loop {
            let mut items = self.queue.take();
            if items.is_empty() {
                break;
            }
            let _cost = crate::ram::cost(kind(&items[0]));
            let only_table_hover = coalesce_table_hover(&mut items);
            let alert = self.app.terminal_alert;
            let mut glass = GlassBatch::default();
            let only_glass = items.iter().all(|item| matches!(item, Item::GlassCheck));
            let old_glass = (self.app.glass_block, self.app.power_saver);
            let was_away = self.app.away;
            let old_sample = self.app.sample;
            let old_visibility = (self.app.bar_up, self.app.tucked, self.app.open.is_some());
            let only_samples = items.iter().all(|item| matches!(item, Item::Msg(Msg::Event(Event::Sample(_)))));
            let quiet = items.iter().all(|item| matches!(item, Item::Msg(Msg::Event(Event::Sample(_) | Event::Wake))))
                .then(|| QuietBatch::begin(&self.app)).flatten();
            let old_face = items.iter().all(|item| matches!(item, Item::Msg(Msg::Event(Event::Tray(_) | Event::Agents(_)))))
                .then(|| tray_agent_face(&self.app));
            let titles = matches!(items.as_slice(), [Item::Msg(Msg::Event(Event::Apps(_)))])
                .then(|| TitleBatch::begin(&self.app)).flatten();
            let only_term = items.iter().all(|item| matches!(item, Item::Term(_)));
            let mut effects = Vec::new();
            for item in items {
                if matches!(&item, Item::GlassCheck
                    | Item::Msg(Msg::Event(Event::Battery(_) | Event::ReducedMotion(_) | Event::Config(_))))
                    && glass.request()
                {
                    self.sync_glass();
                }
                match item {
                    Item::AdminSetup(enable, ok) => {
                        self.src.admin_busy = false;
                        let change = self.app.config.permissions.change(enable, ok);
                        self.sync_admin();
                        if let Some(edit) = change {
                            self.files.edit(&edit);
                        } else {
                            self.feed(Msg::Event(Event::Say(pilune_core::t!("Chưa đổi được. Hãy duyệt quyền bằng cùng tài khoản.", "Not changed. Approve the prompt with this same account.").into())), &mut effects);
                        }
                    }
                    Item::AdminStatus(running) => {
                        let failed = !running && self.src.admin.is_some();
                        // Còn thử lại nhiều lần, chỉ báo lần đầu.
                        if std::mem::replace(&mut self.app.admin_keys_failed, failed) != failed && failed {
                            self.files.log("admin", "Không nối được trợ thủ quyền quản trị");
                            self.feed(Msg::Event(Event::Say(admin_update().into())), &mut effects);
                        }
                    }
                    Item::Shells(list) => self.app.terminal_shells = Some(list),
                    Item::Term(e) => self.term_event(e),
                    Item::Diagnostics(sequence, report) => {
                        // SAFETY: Read only the change counter, never clipboard content.
                        let unchanged = unsafe { windows::Win32::System::DataExchange::GetClipboardSequenceNumber() } == sequence;
                        if let Some(s) = &mut self.app.settings && s.tab == settings::Tab::About {
                            let copied = unchanged && desktop::copy_secret(self.host, &report).is_ok();
                            let text = if copied {
                                pilune_core::t!("Đã chép thông tin báo lỗi.", "Bug report details copied.")
                            } else {
                                pilune_core::t!("Không chép được. Hãy thử lại.", "Could not copy. Please try again.")
                            };
                            s.diagnostics_note = Some(text);
                        }
                    }
                    Item::ConfigIo { text, error } => {
                        if let Some(s) = &mut self.app.settings {
                            s.io_note = Some((text, error));
                        }
                    }
                    Item::Msg(msg) => self.feed(msg, &mut effects),
                    Item::PreparePage(i, page) => self.prepare_page(i, page),
                    Item::Pick(Pick::Move { x, y, area }) => self.loupe(x, y, &area),
                    Item::Pick(Pick::Done(color)) => {
                        self.picking = None;
                        if let Some(slot) = self.picking_for.take() {
                            self.feed(
                                Msg::Do(0, Action::Settings(settings::Do::ApplyPickedColor(slot, color))),
                                &mut effects,
                            );
                        } else {
                            self.feed(Msg::Event(Event::Widget(widget::Data::Color(color))), &mut effects);
                        }
                    }
                    Item::Prompt(cmd) => {
                        if let Some(p) = &mut self.prompt && !p.handle(cmd) {
                            self.prompt = None;
                        }
                    }
                    Item::Snap(out) => {
                        self.snapping = None;
                        self.on_snap_out(out);
                    }
                    Item::SnapReopen(bmp) => self.open_snap_reopen(bmp),
                    Item::Pin(PinEvent::Close(id)) => {
                        self.pinned_snaps.retain(|p| p.id != id);
                    }
                    Item::Pin(PinEvent::Copy(bmp)) => {
                        self.on_snap_out(SnapOut::Copy(bmp));
                    }
                    Item::OcrDone(res) => match res {
                        Ok(out) => {
                            if out.words > 0 {
                                self.try_to("clipboard", desktop::copy(self.host, &out.text));
                            }
                            self.feed(
                                Msg::Event(Event::Snap(core_snap::SnapEvent::OcrDone { words: out.words })),
                                &mut effects,
                            );
                        }
                        Err(e) => {
                            if let pilune_platform::snap::OcrError::Failed(ref msg) = e {
                                self.files.log("screenshot-ocr", msg);
                            }
                            self.feed(
                                Msg::Event(Event::Snap(core_snap::SnapEvent::Notice(e.user_message()))),
                                &mut effects,
                            );
                        }
                    },
                    // Đổi từ thẻ sang bảng cũng làm thẻ mất quyền gõ: chỉ đóng khi đúng nơi đang mở bị mất.
                    Item::Activated(Role::Settings) => self.clipboard_key(false),
                    Item::Activated(_) => {}
                    Item::FocusLost(role) => {
                        let role = match role {
                            Role::Pop(_) => Role::Pop(self.pop_on.unwrap_or(0)),
                            role => role,
                        };
                        if self.wants_typing() == Some(role) && !self.tray_menu_opens() {
                            self.feed(Msg::Do(0, Action::Dismiss), &mut effects);
                        }
                    }
                    // Bấm ô gõ trong bảng mở bằng rê chuột: giữ bảng lại để `move_typing` cấp quyền gõ ngay.
                    Item::WantKeys(Role::Pill(mon)) => {
                        if matches!(
                            self.app.open,
                            Some(Open { monitor: m, place: Place::Panel(_), held: false }) if m == mon
                        ) {
                            self.feed(Msg::Do(mon, Action::PillClick), &mut effects);
                        }
                    }
                    Item::WantKeys(_) => {}
                    Item::TaskMgrFocusSearch => {
                        if let Some(win) = &self.taskmgr {
                            win.focus();
                        }
                    }
                    Item::ScreensChanged => {
                        self.screens_pending = true;
                        self.timer(TIMER_DISPLAY, Some(200));
                    }
                    Item::DisplaySettled => {
                        if self.app.switch.is_some() || self.switch_wait.is_some() {
                            self.timer(TIMER_DISPLAY, Some(200));
                            continue;
                        }
                        for m in &mut self.monitors { m.wait_for_display = false; }
                        if std::mem::take(&mut self.screens_pending)
                            && let Ok(raw) = screens::screens().inspect_err(diagnostics::record)
                            && displays_changed(&self.raw_screens, &raw)
                        {
                            self.sync_glass();
                            self.raw_screens = raw;
                            let screens = scale_screens(&self.raw_screens, &self.app.config);
                            if let Err(e) = self.set_screens(screens, &mut effects) {
                                diagnostics::record(&e);
                                self.files.log("screens", &e.to_string());
                            }
                        }
                    }
                    Item::GlassCheck => {}
                    Item::OverlayReady | Item::ArtReady => {}
                    Item::ArtLoading(key) => {
                        if self.app.artwork.is_pending(&key) {
                            self.art_loading = Some(key);
                        }
                    }
                }
            }
            // Dựng lại trước, để thẻ trả quyền gõ rồi mới đưa cửa sổ khác lên.
            let blur_changed = self.sync_glass_blur();
            let redraw = blur_changed
                || if only_glass {
                    old_glass != (self.app.glass_block, self.app.power_saver)
                } else if let Some(old) = old_face
                    && effects.is_empty()
                    && old_visibility == (self.app.bar_up, self.app.tucked, self.app.open.is_some())
                {
                    tray_agent_dirty(&self.app, old)
                } else if let Some(old) = titles
                    && old_visibility == (self.app.bar_up, self.app.tucked, self.app.open.is_some())
                {
                    old.dirty(&self.app, &effects)
                } else if only_table_hover
                    && effects.is_empty()
                    && old_visibility == (self.app.bar_up, self.app.tucked, self.app.open.is_some())
                {
                    false
                } else if only_samples
                    && effects.is_empty()
                    && old_visibility == (self.app.bar_up, self.app.tucked, self.app.open.is_some())
                {
                    let visible = (0..self.monitors.len()).any(|i| self.bar_visible(i) && !self.app.bar_tucked(i));
                    sample_dirty(&self.app, old_sample, visible)
                } else {
                    !only_term || alert != self.app.terminal_alert
                };
            if redraw && (!was_away || !self.app.away) {
                if self.switch_back.is_some() && self.app.switch.is_none() {
                    if effects.iter().any(|e| matches!(e, Effect::Activate(_))) {
                        self.switch_wait = Some(Instant::now());
                        self.timer(TIMER_SWITCH, Some(16));
                    } else if effects.iter().any(|e| matches!(e, Effect::Minimize(_))) {
                        self.switch_back = None;
                        self.switch.takes_keys(false);
                    }
                }
                if !blur_changed && old_visibility == (self.app.bar_up, self.app.tucked, self.app.open.is_some())
                    && let Some(lyrics) = quiet.and_then(|q| q.lyric_only(&self.app, &effects))
                    && (old_sample == self.app.sample || self.refresh_sample())
                {
                    if lyrics {
                        for i in 0..self.monitors.len() {
                            if self.bar_visible(i) && !self.app.pill_tucked(i) { self.render_pill(i); }
                        }
                    }
                } else {
                    self.render();
                }
            }
            for effect in effects {
                self.perform(effect);
            }
        }
    }

    fn sync_admin(&mut self) {
        self.app.admin_keys_failed = false;
        self.src.admin = None;
        if self.opt.take_over && !self.opt.check && self.app.config.permissions.admin {
            self.src.admin = admin_keys(&self.queue, &self.app.config, self.src.hidden.is_some(), &self.ui_health);
        }
    }

    /// App quản trị đang ở trước thì Windows không cho Pilune tự đổi cửa sổ, nên nhờ trợ thủ phím.
    fn claim(&self, hwnd: HWND) {
        // SAFETY: Chỉ đọc cửa sổ đang ở trước.
        if let Some(client) = &self.src.admin && unsafe { GetForegroundWindow() } != hwnd {
            client.front(hwnd.0 as isize);
        }
    }

    fn feed(&mut self, msg: Msg, effects: &mut Vec<Effect>) {
        if let Msg::Event(Event::Fullscreen(i, false)) = &msg
            && self.app.fullscreen.get(*i) == Some(&true)
            && let Some(m) = self.monitors.get_mut(*i)
        {
            m.wait_for_display = true;
            self.timer(TIMER_DISPLAY, Some(200));
        }
        if let Msg::Do(_, Action::Settings(settings::Do::Put(section, key, pilune_core::config::Value::Bool(enable)))) = &msg
            && section == "permissions" && key == "admin"
        {
            if !self.src.admin_busy && self.opt.take_over && !self.opt.check {
                self.src.admin_busy = true;
                // Ngắt trợ thủ đang chạy để file của nó gỡ được.
                self.src.admin = None;
                let queue = self.queue.clone();
                let enable = *enable;
                self.worker.slow(move || {
                    let ok = clean::helper().and_then(|exe| clean::configure_helper(enable, &exe)).is_ok();
                    queue.push(Item::AdminSetup(enable, ok));
                });
            }
            return;
        }
        if !self.src.admin_notified && !self.app.config.permissions.admin
            && let Msg::Event(Event::Fullscreen(i, full)) = &msg
        {
            if *full && pilune_platform::elevation::foreground_high() {
                self.src.admin_game = Some(*i);
            } else if !full && self.src.admin_game == Some(*i) {
                self.src.admin_notified = true;
                (self.emit)(Event::Say(admin_hint().into()));
            }
        }
        let msg = match msg {
            Msg::Do(m, Action::PillClick) if matches!(&self.app.pill, Pill::Said(s) if s == admin_hint() || s == admin_update()) =>
                Msg::Do(m, Action::Settings(settings::Do::Open(settings::Tab::Start))),
            Msg::Do(m, Action::PillClick) if matches!((&self.app.pill, &self.app.update), (Pill::Said(s), Update::Ready(v)) if *s == ready_notice(v)) =>
                Msg::Do(m, Action::Settings(settings::Do::Open(settings::Tab::About))),
            msg => msg,
        };
        let msg = match msg {
            Msg::Do(MonitorId::MAX, action) => Msg::Do(self.pop_on.unwrap_or(0), action),
            msg => msg,
        };
        let msg = match msg {
            Msg::Do(m, Action::TrayClick(id, click, _)) => {
                Msg::Do(m, Action::TrayClick(id, click, self.tray_rect(m, id)))
            }
            Msg::Do(_, Action::Hot(Hot::TaskManager)) => {
                let foreground = self.taskmgr.as_ref().is_some_and(|w| {
                    // SAFETY: Chỉ hỏi trạng thái hiện hành của cửa sổ thuộc chính tiến trình.
                    unsafe { GetForegroundWindow() == w.hwnd() && !IsIconic(w.hwnd()).as_bool() }
                });
                Msg::Do(self.under_cursor(), Action::TaskMgr(taskmgr::Do::ToggleHotkey { foreground }))
            }
            Msg::Do(_, Action::Hot(key @ Hot::Switch { .. })) => Msg::Do(self.cursor_monitor(), Action::Hot(key)),
            Msg::Do(_, Action::Hot(key)) => Msg::Do(self.under_cursor(), Action::Hot(key)),
            msg => msg,
        };
        match &msg {
            Msg::Event(Event::ReducedMotion(on)) => {
                self.ui.reduced_motion(*on);
            }
            Msg::Do(_, Action::TaskMgr(
                taskmgr::Do::OpenContextMenu { .. } | taskmgr::Do::ConnContextMenu { .. } | taskmgr::Do::StartupContextMenu { .. },
            )) => {
                let ui = self.taskmgr_ui.borrow();
                let (mut p, mut r) = (POINT::default(), windows::Win32::Foundation::RECT::default());
                // SAFETY: Cửa sổ Tác vụ thuộc luồng này, hai vùng ghi hợp lệ.
                let known = unsafe { GetCursorPos(&mut p).is_ok() && GetWindowRect(ui.hwnd, &mut r).is_ok() };
                let inside = p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom;
                if let Some(tm) = &mut self.app.taskmgr {
                    tm.menu_at = (known && inside && ui.scale > 0.0)
                        .then(|| ((p.x - r.left) as f32 / ui.scale, (p.y - r.top) as f32 / ui.scale));
                }
            }
            Msg::Do(_, Action::Hot(Hot::Terminal)) => return self.term_event(term::Event::Cmd(pilune_core::term::Cmd::Toggle)),
            Msg::Do(_, Action::Term(c)) => return self.term_event(term::Event::Cmd(*c)),
            Msg::Event(Event::Agents(list)) => {
                use pilune_core::data::AgentState;
                self.src.dev.agents(
                    list.iter()
                        .flatten()
                        .any(|a| !matches!(a.state, AgentState::Done | AgentState::Failed)),
                );
                if let Some(agents) = list {
                    self.term_agents(agents);
                }
            }
            Msg::Event(Event::Away(on)) => self.worker.pause(*on),
            _ => {}
        }
        let old = matches!(msg, Msg::Event(Event::Config(_))).then(|| self.app.config.clone());
        let shown: Option<HashSet<WindowId>> = matches!(msg, Msg::Event(Event::Apps(_))).then(|| {
            self.app.apps.iter().flat_map(|a| &a.windows).filter(|w| !w.minimized).map(|w| w.id).collect()
        });
        effects.extend(self.app.on(now(), msg));
        if self
            .focus_read
            .as_ref()
            .is_some_and(|(p, _)| !self.app.focus_current(*p, now()))
        {
            self.focus_read = None;
        }
        if let Some(shown) = shown {
            self.catch_windows(&shown);
        }
        let visible = matches!(
            self.app.open.as_ref().map(|o| &o.place),
            Some(Place::Panel(pilune_core::msg::Page::Agents))
        ) || self.app.side_of("agent").is_some();
        self.src.sessions.look(if visible {
            self.app.agents.as_deref().unwrap_or_default()
        } else {
            &[]
        });
        if let Some(old) = old {
            self.config_changed(&old, effects);
        }
    }

    /// Màn hình đang chứa tâm của một cửa sổ thuộc Pilune.
    fn monitor_of_hwnd(&self, hwnd: HWND) -> Option<MonitorId> {
        let mut r = windows::Win32::Foundation::RECT::default();
        // SAFETY: `hwnd` là cửa sổ của chính tiến trình, `r` là vùng ghi hợp lệ.
        unsafe { GetWindowRect(hwnd, &mut r).ok()? };
        let (cx, cy) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
        self.monitors.iter().position(|m| {
            let mr = m.screen.info.rect;
            (mr.x..mr.x + mr.w).contains(&cx) && (mr.y..mr.y + mr.h).contains(&cy)
        })
    }

    /// Màn hình đang có con trỏ chuột.
    fn under_cursor(&self) -> MonitorId {
        let i = self.cursor_monitor();
        if self.app.bar_enabled(i) { i } else { self.app.first_bar() }
    }

    fn cursor_monitor(&self) -> MonitorId {
        let mut at = POINT::default();
        // SAFETY: `at` là vùng ghi hợp lệ.
        let _ = unsafe { GetCursorPos(&mut at) };
        let inside = |r: &Rect| (r.x..r.x + r.w).contains(&at.x) && (r.y..r.y + r.h).contains(&at.y);
        self.monitors.iter().position(|m| inside(&m.screen.info.rect)).unwrap_or(0)
    }

    fn clipboard_key(&mut self, confirmed: bool) {
        let Some(s) = &mut self.app.settings else { return };
        let Some(before) = (if confirmed { s.key_offer.take() } else { s.key_watch.take() }) else { return };
        let Some(p) = self.app.widgets.plugins.iter().find(|p| Some(p.id) == s.plugin) else { return };
        let Some(win) = &self.settings else { return };
        let Some(field) = p.fields.iter().find(|f| f.secret && f.hint.ends_with(['…', '.'])) else { return };
        // SAFETY: Chỉ đọc bộ đếm của Windows, không mở hay sửa clipboard.
        let sequence = || unsafe { windows::Win32::System::DataExchange::GetClipboardSequenceNumber() };
        let current = sequence();
        if current == 0 || (current == before) != confirmed {
            return;
        }
        let Some(text) = pilune_ui::win::clipboard_text(win.hwnd()) else { return };
        if sequence() != current || !settings::key_matches(&field.hint, text.trim()) {
            return;
        }
        if confirmed {
            s.stage_field(&field.key, &text);
        } else {
            s.key_offer = Some(current);
        }
    }

    fn sync_glass(&mut self) {
        self.app.set_glass_block(self.ui.glass_block());
        // glass_block đã đọc trạng thái nguồn, trừ phiên từ xa và máy không có kính.
        self.app.power_saver = match self.app.glass_block {
            Some(pilune_core::data::GlassBlock::Remote | pilune_core::data::GlassBlock::Unsupported) => {
                pilune_platform::artwork::is_power_saver()
            }
            block => block == Some(pilune_core::data::GlassBlock::Saver),
        };
        if !self.app.glass() {
            self.ui.release_glass();
        }
    }

    fn clear_frames(&mut self) {
        for m in &mut self.monitors {
            m.bar_frames.clear();
            m.pill_frames.clear();
        }
        self.pop_frames.clear();
        self.switch_frames.clear();
        self.settings_frames.clear();
        self.taskmgr_frames.clear();
    }

    fn sync_glass_blur(&mut self) -> bool {
        let mut clear = false;
        let changed = sync_glass_blur_after_batch(&self.ui, &self.app.config, || clear = true);
        if clear {
            self.clear_frames();
        }
        changed
    }

    fn config_changed(&mut self, old: &Config, effects: &mut Vec<Effect>) {
        if old.terminal != self.app.config.terminal || old.bar.position != self.app.config.bar.position { self.term_config_changed(); }
        let hidden = self.src.hidden.is_some();
        if self.app.config.appearance != old.appearance || self.app.config.color != old.color {
            apply_language(&self.app.config);
            if self.app.config.appearance.language != old.appearance.language {
                // Chữ của plugin dịch lúc đọc file.
                self.src.plugins.ask(&settings::Ask::Reload);
            }
            apply_look_ui(&self.ui, &self.app.config);
            if (self.app.config.appearance.glass != old.appearance.glass
                || self.app.config.appearance.material != old.appearance.material)
                && !self.app.glass()
            {
                self.ui.release_glass();
            }
            if self.app.config.appearance.font_weight != old.appearance.font_weight
                || self.app.config.appearance.glass_blur != old.appearance.glass_blur
            {
                self.clear_frames();
            }
            if self.app.config.appearance.size != old.appearance.size {
                self.apply_scale(effects);
            }
            self.term_config_changed();
        }
        if old.permissions.admin != self.app.config.permissions.admin {
            self.sync_admin();
        }
        let c = &self.app.config;
        if keys_want(c, hidden) != keys_want(old, hidden) && self.opt.take_over {
            if let Some(client) = &self.src.admin { client.update(keys_want(c, hidden)); }
            self.src.keys = None;
            self.src.keys = hot_keys(&self.queue, c, hidden, &self.ui_health)
                .map_err(|e| self.files.log("keys", &e.to_string()))
                .ok();
        }
        if c.start.project_folders != old.start.project_folders {
            self.src.repos = Repos::start(&self.worker, c.start.project_folders.clone(), self.emit.clone());
            self.src.repos.count_commits(c.github.enabled);
        }
        self.src.apps.watch_bounds(c.bar.auto_hide.smart());
        self.src.apps.pinned(&c.apps.meta_ids());
        if c.apps.icons != old.apps.icons {
            let icon_dir = self.files.local().join("icon");
            let entries = c.apps.icons.clone();
            let emit = self.emit.clone();
            self.worker.run(move || {
                let loaded = icons::load_custom_icons(&icon_dir, &entries, 48);
                emit(Event::CustomIcons(loaded));
            });
        }
        if c.github != old.github {
            self.src.github = GitHubSource::start(&self.worker, c.github.enabled, self.emit.clone());
            self.src.repos.count_commits(c.github.enabled);
        }
        if c.dev_ports != old.dev_ports {
            self.src.dev = Dev::start(&self.worker, c.dev_ports.extra.clone(), self.emit.clone());
        }
        if c.sites != old.sites {
            self.src._sites = Sites::start(&self.worker, c.sites.server.clone(), self.emit.clone());
        }
        if c.clipboard != old.clipboard {
            self.src.clips = c.clipboard.enabled.then(|| Clips::start(self.files.local().into(), self.emit.clone()));
            if !c.clipboard.enabled {
                (self.emit)(Event::Clips(vec![]));
            }
        }
        if c.pill.download_notices != old.pill.download_notices {
            self.src.downloads = c.pill.download_notices.then(|| Downloads::start(self.emit.clone()));
            if !c.pill.download_notices {
                (self.emit)(Event::Downloads(vec![]));
            }
        }
        if c.wallpaper.folder != old.wallpaper.folder {
            let screens: Vec<Screen> = self.monitors.iter().map(|m| m.screen.clone()).collect();
            self.src.walls = walls(&self.worker, &self.files, c, &screens, &self.emit);
        }
        if c.task_manager.history != old.task_manager.history {
            self.src.taskmgr.set_history_enabled(c.task_manager.history);
        }
        self.src.update.auto(c.updates.auto);
        let kept = |c: &Config| (c.bar.position, c.bar.other_screens, c.bar.auto_hide, c.bar.height, c.pill.shape, c.pill.edge, c.pill.reserve_space);
        if (kept(c) != kept(old) || c.bar.hidden_screens != old.bar.hidden_screens || c.bar.gap != old.bar.gap)
            && let Some(hidden) = &mut self.src.hidden
        {
            let screens: Vec<Screen> = self.monitors.iter().map(|m| m.screen.clone()).collect();
            hidden.update(&with_bar(&screens, c), &frames::reserved(c));
        }
        if c != old {
            self.src.widgets.config(c);
            self.src.plugins.config(c);
        }
        let banners = |c| own_banners(c, self.opt.check, self.src.hidden.is_some());
        if banners(c) != banners(old) {
            self.src.notices.banners(banners(c));
        }
        let quiet_changed = c.ram.quiet_windows != old.ram.quiet_windows;
        let t3 = c.t3code.enabled;
        if t3 != old.t3code.enabled {
            self.src.t3 = t3.then(|| T3::start(&self.worker, self.emit.clone())).flatten();
            if !t3 {
                (self.emit)(Event::Agents(None));
            }
            self.src.quotas = Quotas::start(&self.worker, t3, self.app.quotas.clone(), self.emit.clone());
            self.src.quotas.refresh(Why::CardOpened);
            self.src.tokens = TokenCount::start(&self.worker, t3, self.emit.clone());
            self.src.hooks = Hooks::start(&self.worker, !t3, self.emit.clone());
        }
        if quiet_changed {
            self.sync_quiet_windows();
        }
    }

    // ---- Màn hình ----

    fn set_screens(&mut self, screens: Vec<Screen>, effects: &mut Vec<Effect>) -> windows::core::Result<()> {
        // Rút một màn hoặc các màn đổi thứ tự: đóng thẻ và huỷ lần rê chuột đang chờ, không để chúng nhảy sang màn khác.
        let same = |(i, m): (usize, &Monitor)| screens.get(i).is_some_and(|s| s.device == m.screen.device);
        if !self.monitors.iter().enumerate().all(same) {
            let new_ids: Vec<_> = self.monitors.iter().map(|m| {
                screens.iter().position(|s| s.device == m.screen.device)
            }).collect();
            screens_changed(&mut self.app, &new_ids, effects, now());
        }
        self.monitors.truncate(screens.len());
        for (i, screen) in screens.iter().enumerate() {
            if i == self.monitors.len() {
                let queue = self.queue.clone();
                let bar = Win::new(&self.ui, false, move |x| queue.push(item(x, Role::Pill(i), i)))?;
                // Thanh dưới cùng không cần một HWND cao từ đỉnh đến đáy màn hình.
                bar.compact_overlay(true);
                bar.drag_room(320.0);
                let queue = self.queue.clone();
                let pill = Win::new(&self.ui, false, move |x| queue.push(item(x, Role::Pill(i), i)))?;
                bar.drag_hover(true, drag_target);
                if let Err(e) = bar.accept_files() {
                    self.files.log("drag-app", &e.to_string());
                }
                if let Err(e) = pill.accept_files() {
                    self.files.log("shelf", &e.to_string());
                }
                self.monitors.push(Monitor {
                    screen: screen.clone(),
                    bar,
                    pill,
                    clusters: Vec::new(),
                    pill_rect: RectF::default(),
                    bar_tucked: false,
                    pill_tucked: false,
                    bar_frames: Vec::new(),
                    pill_frames: Vec::new(),
                    lyric_room: LYRIC_W,
                    fs_peek: EdgePeek::default(),
                    wait_for_display: false,
                });
            }
            let m = &mut self.monitors[i];
            m.screen = screen.clone();
            let info = &screen.info;
            for win in [&m.bar, &m.pill] {
                win.origin(info.rect.x, info.rect.y, info.scale);
            }
            self.pop_anchor = None;
            // Đổi tỉ lệ thì phải dựng lại dù cây giao diện không đổi.
            m.bar_frames.clear();
            m.pill_frames.clear();
        }
        self.settings_frames.clear();
        self.app.monitor_keys = screens.iter().map(|s| s.key.clone()).collect();
        let infos = screens.iter().map(|s| s.info.clone()).collect();
        effects.extend(self.app.on(now(), Msg::Event(Event::Monitors(infos))));
        self.src.apps.screens(&screens);
        self.src.control.screens(&screens);
        self.src.walls.screens(&screens);
        let mut own: Vec<isize> = [self.pop.hwnd(), self.switch.hwnd(), self.host].map(|h| h.0 as isize).into();
        own.extend(self.monitors.iter().flat_map(|m| [m.bar.hwnd().0 as isize, m.pill.hwnd().0 as isize]));
        self.src.apps.own(&own);
        self.src.wallpaper.screens(&screens);
        self.term_config_changed();
        if let Some(hidden) = &mut self.src.hidden {
            let c = &self.app.config;
            hidden.update(&with_bar(&screens, c), &frames::reserved(c));
        }
        Ok(())
    }

    /// Cập nhật tỉ lệ mới cho mọi cửa sổ và vùng làm việc khi `[appearance] size` đổi, không nạp lại hình nền.
    fn apply_scale(&mut self, effects: &mut Vec<Effect>) {
        let screens = scale_screens(&self.raw_screens, &self.app.config);
        for (m, screen) in self.monitors.iter_mut().zip(&screens) {
            m.screen = screen.clone();
            let info = &screen.info;
            for win in [&m.bar, &m.pill] {
                win.origin(info.rect.x, info.rect.y, info.scale);
            }
            m.bar_frames.clear();
            m.pill_frames.clear();
        }
        self.pop_anchor = None;
        self.pop_frames.clear();
        self.switch_frames.clear();
        self.settings_frames.clear();
        self.taskmgr_frames.clear();
        self.app.monitor_keys = screens.iter().map(|s| s.key.clone()).collect();
        let infos = screens.iter().map(|s| s.info.clone()).collect();
        effects.extend(self.app.on(now(), Msg::Event(Event::Monitors(infos))));
        if let Some(hidden) = &mut self.src.hidden {
            let c = &self.app.config;
            hidden.update(&with_bar(&screens, c), &frames::reserved(c));
        }
    }

    fn logical_width(&self, i: MonitorId) -> f32 {
        let info = &self.monitors[i].screen.info;
        info.rect.w as f32 / info.scale
    }

    fn bar_visible(&self, i: usize) -> bool {
        if !self.app.has_bar(i) || self.monitors.get(i).is_some_and(|m| m.wait_for_display) {
            return false;
        }
        let fs = self.app.fullscreen.get(i).copied().unwrap_or(false);
        !fs || (self.app.config.bar.fullscreen == FullscreenBar::EdgeTouch
            && self.monitors.get(i).is_some_and(|m| m.fs_peek.shown))
    }

    fn set_fs_edge(&mut self) {
        // Task Manager và Cài đặt là cửa sổ riêng, vẫn cần số liệu khi mọi thanh bị che.
        let open = self.app.open.is_some() || self.app.settings.is_some() || self.app.taskmgr.is_some();
        let asleep = bar_asleep(self.app.away, open,
            (0..self.monitors.len()).any(|i| self.bar_visible(i)));
        if self.bar_asleep != asleep {
            self.bar_asleep = asleep;
            self.worker.hide_bar(asleep);
            self.src.notices.pause(asleep);
            self.src.plugins.pause(asleep);
            if let Some(tray) = &self.src.tray { tray.pause(asleep); }
        }
        let edge_touch = self.app.config.bar.fullscreen == FullscreenBar::EdgeTouch;
        for (i, m) in self.monitors.iter_mut().enumerate() {
            let fs = self.app.fullscreen.get(i).copied().unwrap_or(false);
            if !fs || !edge_touch {
                m.fs_peek.reset();
            }
        }
        // Không hỏi vị trí chuột định kỳ khi không có app toàn màn hình.
        let want = edge_touch
            && !self.app.away
            && self
                .app
                .fullscreen
                .iter()
                .enumerate()
                .any(|(i, &f)| f && self.app.has_bar(i));
        if want != self.fs_edge_on {
            self.fs_edge_on = want;
            self.timer(TIMER_FS_EDGE, want.then_some(FS_EDGE_MS));
        }
    }

    fn fs_edge_tick(&mut self) {
        if self.app.config.bar.fullscreen != FullscreenBar::EdgeTouch || self.app.away {
            self.set_fs_edge();
            return;
        }
        let now_ms = now();
        let edges = [self.app.config.bar_below(), self.app.config.pill_below()];
        let mut changed = false;
        for i in 0..self.monitors.len() {
            let fs = self.app.fullscreen.get(i).copied().unwrap_or(false);
            if !fs || !self.app.has_bar(i) {
                self.monitors[i].fs_peek.reset();
                continue;
            }
            let info = self.monitors[i].screen.info.clone();
            let r = info.rect;
            let open_here = self.app.open.as_ref().is_some_and(|o| o.monitor == i);
            let (at_edge, in_bar) = match apps::fullscreen_cursor_pos(r) {
                Some((x, y)) if (r.x..r.x + r.w).contains(&x) && (r.y..r.y + r.h).contains(&y) => {
                    let band = (54.0 * info.scale).ceil() as i32;
                    let edge = edges.iter().any(|&below| if below { y >= r.y + r.h - 3 } else { y <= r.y + 2 });
                    let near = |&below: &bool| if below { y >= r.y + r.h - band } else { y < r.y + band };
                    let bar = open_here || edges.iter().any(near);
                    (edge, bar)
                }
                _ => (false, open_here),
            };
            if self.monitors[i].fs_peek.step(now_ms, at_edge, in_bar) {
                changed = true;
            }
        }
        if changed {
            self.render();
        }
    }

    // ---- Dựng hình ----

    fn render(&mut self) {
        let _cost = crate::ram::cost("build");
        self.render_once();
        // DWM hoặc compositor có thể từ chối ngay trong lần dựng đầu tiên.
        if self.app.glass() && self.ui.glass_failed() {
            self.sync_glass();
            self.render_once();
        }
    }

    fn refresh_sample(&mut self) -> bool {
        for i in 0..self.monitors.len() {
            if !self.bar_visible(i) { continue; }
            let w = self.logical_width(i);
            let m = &mut self.monitors[i];
            let cx = Cx::new(&self.app, i, self.ui.ink());
            if !frames::update_machine(&cx, w, &m.bar, &mut m.bar_frames) { return false; }
        }
        true
    }

    fn render_once(&mut self) {
        self.set_fs_edge();
        // Trả tiêu điểm trước khi ẩn cửa sổ, lúc Windows vẫn biết bảng nào đang ở trước.
        let typing = self.wants_typing();
        let entering = self.typing != typing;
        if typing.is_none() && self.typing.is_some() {
            self.move_typing();
        }
        // Hiện bảng đích và chuyển quyền gõ trước khi ẩn pill đang giữ tiêu điểm.
        let to_pop = matches!((self.typing, typing), (Some(Role::Pill(_)), Some(Role::Pop(_))));
        if to_pop {
            self.render_pop();
            self.move_typing();
        }
        // Nhận chữ ngay khi Start hiện. Trên game, chờ cả Win+V có nội dung rồi mới lấy tiêu điểm.
        let first = start_first(self.app.open.as_ref(), self.typing).or_else(|| match typing {
            Some(Role::Pill(i)) if self.app.fullscreen.get(i) == Some(&true) && self.typing != typing => Some(i),
            _ => None,
        });
        let mut waiting_pill = None;
        if let Some(i) = first.filter(|&i| i < self.monitors.len()) {
            self.render_pill(i);
            let pill = &self.monitors[i].pill;
            if self.overlay_ready(pill) {
                if !show(pill, true) { raise(pill); }
                self.move_typing();
            } else {
                waiting_pill = Some(i);
            }
        }
        // Giữ bộ phát cũ tới sau `render_pill` để mọi lớp Composition tách khỏi brush trước khi đóng.
        let _retired_art = self.sync_art_player();
        for i in 0..self.monitors.len() {
            let on = self.bar_visible(i);
            if on {
                let w = self.logical_width(i);
                if matches!(self.app.pill, Pill::Media(_)) && self.app.lyric_for_width().is_some() {
                    let room = lyric_room(&self.cx(i), w);
                    let m = &mut self.monitors[i];
                    m.lyric_room = frames::steady_room(m.lyric_room, room);
                }
                let busy = self.app.sorting.is_some() || self.app.open.is_some();
                let bar = if layout_bar(self.app.bar_tucked(i), busy, !self.monitors[i].clusters.is_empty()) {
                    let (bar, clusters) = frames::bar(&self.cx(i), w);
                    self.monitors[i].clusters = clusters;
                    bar
                } else {
                    vec![frames::tucked_strip(&self.cx(i), w)]
                };
                let m = &mut self.monitors[i];
                if m.bar_frames != bar {
                    m.bar_frames.clone_from(&bar);
                    let tucked = self.app.bar_tucked(i);
                    if std::mem::replace(&mut m.bar_tucked, tucked) != tucked {
                        m.bar.set_slide(bar, self.app.config.bar.slide);
                    } else {
                        m.bar.set(bar);
                    }
                }
            } else {
                let m = &mut self.monitors[i];
                if !m.bar_frames.is_empty() {
                    m.bar.visible(false);
                    m.bar_frames.clear();
                    m.bar.set(Vec::new());
                }
            }
            // Start, Chat và các trang mở bằng phím dùng cửa sổ pill, kể cả khi thanh bị ẩn.
            let pill_on = on || typing == Some(Role::Pill(i));
            if pill_on && first != Some(i) {
                self.render_pill(i);
            } else if !pill_on {
                let m = &mut self.monitors[i];
                if !m.pill_frames.is_empty() {
                    m.pill.visible(false);
                    m.pill_frames.clear();
                    m.pill.set(Vec::new());
                }
            }
            let m = &self.monitors[i];
            // Khi rời game, chuẩn bị thanh và pill trong cùng lượt ghép hình.
            if on && typing != Some(Role::Pill(i)) && !self.overlay_ready(&m.bar) { continue; }
            // Thanh vừa hiện lên đầu nhóm: đưa pill và bảng đang mở trở lại trên thanh, không thì chúng mất chuột.
            if show(&m.bar, on) {
                if m.pill.is_visible() { raise(&m.pill); }
                if self.pop.is_visible() { raise(&self.pop); }
            }
            if waiting_pill != Some(i) && !show(&m.pill, pill_on) && raise_pill(i, typing, self.typing) {
                raise(&m.pill);
            }
        }
        if !to_pop { self.render_pop(); }
        self.render_switch();
        self.render_settings();
        self.render_taskmgr();
        if waiting_pill.is_none() { self.move_typing(); }
        self.focus_password();
        if waiting_pill.is_none() { self.focus_clips(entering); }
        self.place_tray();
        self.place_landing();
        self.set_wave();
    }

    fn cx(&self, monitor: MonitorId) -> Cx<'_> {
        let lyric_room = self.monitors.get(monitor).map_or(LYRIC_W, |m| m.lyric_room);
        Cx { wave: self.wave, lyric_room, ..Cx::new(&self.app, monitor, self.ui.ink()) }
    }

    fn home_open(&self, i: MonitorId) -> bool {
        matches!(self.app.open, Some(Open { monitor, place: Place::Panel(pilune_core::msg::Page::Home), .. }) if monitor == i)
    }

    fn prepare_page(&mut self, i: MonitorId, page: usize) {
        if !self.home_open(i) || i >= self.monitors.len() || page > self.app.config.pill.pages.len() {
            return;
        }
        // Chỉ mượn chỉ số để dựng ảnh. Nguồn tiện ích đổi sau khi trượt xong.
        let old = std::mem::replace(&mut self.app.pill_page, page);
        let result = self.monitors[i].pill.prepare_page(page, || {
            let art = self.art_surface_for(i);
            let cx = Cx { art: art.as_ref(), ..self.cx(i) };
            frames::pill(&cx, self.logical_width(i)).remove(0)
        });
        self.app.pill_page = old;
        if let Err(err) = result {
            self.files.log("pill-pages", &err.to_string());
            self.monitors[i].pill.paging(0, 0, |n| Action::Settings(settings::Do::PillPage(n)));
        }
    }

    fn render_pill(&mut self, i: MonitorId) {
        self.monitors[i].pill.compact_overlay(self.app.config.pill_below() || self.app.fullscreen.get(i) == Some(&true));
        let count = if self.home_open(i) { self.app.config.pill.pages.len() + 1 } else { 0 };
        if self.monitors[i].pill.paging_motion(self.app.page_index(), count, |n| Action::Settings(settings::Do::PillPage(n)), self.app.config.bar.slide != 0) {
            return;
        }
        let art_surf = self.art_surface_for(i);
        let mut cx = self.cx(i);
        cx.art = art_surf.as_ref();
        let pill = frames::pill(&cx, self.logical_width(i));
        let m = &mut self.monitors[i];
        m.pill_rect = pill[0].rect;
        if m.pill_frames != pill {
            m.pill_frames.clone_from(&pill);
            let tucked = self.app.pill_tucked(i);
            if std::mem::replace(&mut m.pill_tucked, tucked) != tucked && !self.app.config.pill_apart() {
                m.pill.set_slide(pill, self.app.config.bar.slide);
            } else {
                m.pill.set(pill);
            }
        }
    }

    fn art_surface_for(&self, monitor: MonitorId) -> Option<pilune_ui::Surface> {
        if !self.app.animated_art_allowed() {
            return None;
        }
        let open_home = matches!(
            self.app.open,
            Some(Open { monitor: m, place: Place::Panel(pilune_core::msg::Page::Home | pilune_core::msg::Page::Lyrics), .. }) if m == monitor
        );
        if !open_home {
            return None;
        }
        let player = self.art_player.as_ref()?;
        let brush = player.brush()?;
        Some(pilune_ui::Surface::cover(self.art_surface_id, Some(brush.clone())).with_portrait(player.portrait()))
    }

    fn sync_art_player(&mut self) -> Option<ArtPlayer> {
        if !self.app.animated_art_allowed() {
            return self.take_art_player();
        }
        let panel_open = match self.app.open {
            Some(Open { monitor, place: Place::Panel(pilune_core::msg::Page::Home | pilune_core::msg::Page::Lyrics), .. }) => {
                self.bar_visible(monitor) && (self.app.lyrics_open() || (self.app.page_index() == 0 && self.app.config.music.album_background == pilune_core::config::AlbumBackground::WholePanel)
                    || self.app.tiles().contains(&"music"))
            }
            _ => false,
        };
        let (Some(media), Some(path_str)) = (&self.app.media, self.app.current_artwork()) else {
            self.art_idle.prepared = None;
            if panel_open && self.art_loading.as_ref().is_some_and(|k| self.app.artwork.is_pending(k)) {
                if self.art_player.is_none() {
                    let queue = self.queue.clone();
                    if let Ok(player) = ArtPlayer::prepare(move || queue.push(Item::ArtReady)) {
                        self.art_player = Some(player);
                        self.art_idle.deadline = Some(now() + u64::from(ART_IDLE_MS));
                        self.timer(TIMER_ART_IDLE, Some(ART_IDLE_MS));
                        return None;
                    }
                } else if self.art_player.as_ref().is_some_and(|p| p.path().as_os_str().is_empty() && !p.failed()) {
                    return None;
                }
            }
            return self.take_art_player();
        };
        self.art_loading = None;
        let path = std::path::Path::new(path_str);
        let old_deadline = self.art_idle.deadline;
        if !self.art_idle.activate(path, panel_open, media.playing, self.art_player.is_some(), now()) {
            return None;
        }
        if self.art_idle.deadline != old_deadline {
            self.timer(TIMER_ART_IDLE, self.art_idle.deadline.map(|_| ART_IDLE_MS));
        }
        if let Some(p) = &mut self.art_player
            && p.poll_ready(self.ui.compositor())
        {
            self.art_surface_id = self.art_surface_id.wrapping_add(1).max(1);
        }
        if self.art_player.as_ref().is_some_and(ArtPlayer::failed) {
            if let Some(p) = &self.art_player {
                if let Some(err) = p.last_error() {
                    self.files.log("motion-cover", &err);
                }
                self.art_failed_path = Some(p.path().to_path_buf());
            }
            return self.take_art_player();
        }
        if self.art_failed_path.as_deref() == Some(path) {
            return self.take_art_player();
        }
        if let Some(p) = &mut self.art_player {
            if p.path() == path {
                // Bảng đóng: chỉ chạy tới FIRSTFRAMEREADY, giữ khung đó tới lúc hết giờ nghỉ.
                p.set_playing(media.playing && (panel_open || !p.ready()));
                return None;
            }
            if !media.playing {
                return self.take_art_player();
            }
            if p.switch(path, true) {
                self.art_failed_path = None;
                return None;
            }
        }
        // Không mở tiến trình phụ mới khi nhạc đang tạm dừng để tránh tốn RAM vô ích.
        if !media.playing {
            return self.take_art_player();
        }
        let retired = self.art_player.take();
        let queue = self.queue.clone();
        match ArtPlayer::open(path, true, move || {
            queue.push(Item::ArtReady);
        }) {
            Ok(player) => {
                self.art_failed_path = None;
                self.art_player = Some(player);
            }
            Err(e) => {
                self.art_failed_path = Some(path.to_path_buf());
                self.files.log("motion-cover", &e.to_string());
            }
        }
        retired
    }

    fn take_art_player(&mut self) -> Option<ArtPlayer> {
        self.art_loading = None;
        if self.art_idle.deadline.take().is_some() {
            self.timer(TIMER_ART_IDLE, None);
        }
        self.art_player.take()
    }

    fn drop_art_player(&mut self) {
        let _ = self.take_art_player();
    }

    /// Nơi thẻ hoặc menu chảy ra.
    fn anchor(&self, i: MonitorId, place: &Place) -> RectF {
        let m = &self.monitors[i];
        let key = |k: Key| m.bar.rect_of(k);
        let cluster = |c: Cluster| m.clusters.iter().find(|p| p.0 == c).map(|p| p.1);
        let found = match place {
            Place::Card(Card::Tray) => key(ARROW).or_else(|| cluster(Cluster::Status)),
            Place::Card(Card::Windows(id)) if id.is_empty() => key(Key::of("app-more")),
            Place::Card(Card::Group(idx)) | Place::Menu(Menu::Group(idx)) => {
                key(Key::at("group", *idx)).or_else(|| cluster(Cluster::Apps))
            }
            Place::Card(Card::Windows(id)) | Place::Menu(Menu::App(id)) => {
                let in_pop = (self.pop_on == Some(i)).then(|| self.pop.rect_of(Key::at("group-app", id))).flatten();
                in_pop
                    .or_else(|| key(Key::at("app", id)))
                    .or_else(|| self.app.group_of(id).and_then(|idx| key(Key::at("group", idx))))
                    .or_else(|| cluster(Cluster::Apps))
            }
            Place::Card(card) => cluster(frames::home(card)),
            Place::Menu(Menu::StartApp(id)) => m.pill.rect_of(Key::at("start-app", id)),
            // Opened from an empty part of the bar, the menu comes out where the pointer is.
            Place::Menu(Menu::Windows) => frames::BAR_SPACE.iter()
                .find_map(|id| m.bar.pointer_on(Key::of(id)))
                .or_else(|| key(Key::of("app-start"))),
            Place::Menu(Menu::Cluster(id)) => cluster(Cluster::of(id)),
            Place::Menu(Menu::StatusIcon(_)) => cluster(Cluster::Status),
            Place::Menu(Menu::Tray(id)) => {
                let in_card = (self.pop_on == Some(i)).then(|| self.pop.rect_of(tray_key(*id))).flatten();
                in_card.or_else(|| key(tray_key(*id))).or_else(|| key(ARROW)).or_else(|| cluster(Cluster::Status))
            }
            Place::Menu(Menu::Pill) | Place::Panel(_) | Place::Chat | Place::Start => None,
        };
        found.unwrap_or(m.pill_rect)
    }

    fn render_pop(&mut self) {
        let open = self.app.open.clone().and_then(|mut o| {
            match (&o.place, &self.app.start.menu) {
                (Place::Start, Some(id)) => o.place = Place::Menu(Menu::StartApp(id.clone())),
                (Place::Start | Place::Chat | Place::Panel(_), _) => return None,
                _ => {}
            }
            Some(o)
        });
        let Some(open) = open.filter(|o| o.monitor < self.monitors.len()) else {
            self.pop_anchor = None;
            if !self.pop_frames.is_empty() {
                self.pop_frames.clear();
                self.pop.set(Vec::new());
                self.timer(TIMER_POP, Some(150));
            }
            return;
        };
        let i = open.monitor;
        if self.pop_on != Some(i) {
            // Sang màn hình khác thì không trượt ngang qua hai màn: đóng hẳn rồi mở mới.
            self.pop.set(Vec::new());
            self.pop.visible(false);
            self.pop_frames.clear();
            self.pop_on = Some(i);
            self.pop_anchor = None;
        }
        let info = &self.monitors[i].screen.info;
        self.pop.drag_hover(matches!(open.place, Place::Card(Card::Windows(_))), drag_target);
        self.pop.origin(info.rect.x, info.rect.y, info.scale);
        let kept = self.pop_anchor.take().filter(|(p, _)| frames::same_spot(p, &open.place));
        let anchor = kept.map_or_else(|| self.anchor(i, &open.place), |(_, r)| r);
        self.pop_anchor = Some((open.place.clone(), anchor));
        let frame = frames::pop(&self.cx(i), &open.place, self.logical_width(i), anchor);
        let frames: Vec<_> = frame.into_iter().collect();
        self.timer(TIMER_POP, None);
        if self.pop_frames != frames {
            self.pop_frames.clone_from(&frames);
            self.pop.set(frames);
        }
        show(&self.pop, true);
    }

    fn overlay_ready(&self, win: &Win<Action>) -> bool {
        if win.is_visible() { return true; }
        let queue = self.queue.clone();
        win.first_frame_ready(move || queue.push(Item::OverlayReady))
    }

    fn render_switch(&mut self) {
        let on = self.app.visible_switch().map(|s| s.monitor).filter(|&i| i < self.monitors.len());
        if let Some(since) = self.switch_wait {
            // SW_HIDE khi bảng còn ở trước có thể làm Windows tự kích hoạt lại game.
            // SAFETY: Chỉ đọc cửa sổ ở trước.
            let held = unsafe { GetForegroundWindow() } == self.switch.hwnd();
            let Some(keep) = switch_settled(on.is_some(), held, since.elapsed()) else { return };
            self.timer(TIMER_SWITCH, None);
            self.switch_wait = None;
            if !keep {
                self.switch_back = None;
                self.switch.takes_keys(false);
            }
        }
        if on.is_none() {
            if let Some(back) = self.switch_back.take() {
                self.switch.takes_keys(false);
                // SAFETY: Trả tiêu điểm trước khi ẩn, chỉ khi bảng vẫn giữ tiêu điểm.
                if unsafe { GetForegroundWindow() } == self.switch.hwnd() {
                    // SAFETY: Windows bỏ qua nếu cửa sổ đã đóng.
                    let _ = unsafe { SetForegroundWindow(back) };
                    self.claim(back);
                }
            }
            self.switch.visible(false);
        }
        let frames = match on {
            Some(i) => vec![frames::switch(&self.cx(i), self.logical_width(i))],
            None => vec![],
        };
        if let Some(i) = on {
            let info = &self.monitors[i].screen.info;
            self.switch.compact_overlay(self.app.fullscreen.contains(&true));
            self.switch.origin(info.rect.x, info.rect.y, info.scale);
        }
        if self.switch_frames != frames {
            self.switch_frames.clone_from(&frames);
            self.switch.set(frames);
        }
        if on.is_none() || self.switch.is_visible() || !self.overlay_ready(&self.switch) { return; }
        // Phải hỏi trước khi đặt bảng lên trên. Game không viền chỉ cần DWM ghép bảng vào.
        let back = if self.opt.check { None } else { apps::exclusive_foreground() };
        self.switch_back = back;
        open_switch(&self.switch, back.is_some(), |win| {
            win.focus();
            self.claim(win.hwnd());
        });
    }

    fn render_settings(&mut self) {
        if self.app.settings.as_ref().is_some_and(|s| s.tab == settings::Tab::Start)
            && self.app.terminal_shells.is_none()
        {
            self.app.terminal_shells = Some(Vec::new());
            let q = self.queue.clone();
            self.worker.slow(move || {
                let list = ["git-bash", "wsl"].into_iter()
                    .filter(|name| pilune_platform::term::shell(name).is_some())
                    .map(String::from).collect();
                q.push(Item::Shells(list));
            });
        }
        let Some(s) = &self.app.settings else {
            // Đóng là bỏ hẳn cửa sổ, để trả lại bộ nhớ vẽ của nó.
            self.settings_frames.clear();
            self.settings = None;
            return;
        };
        if self.settings.is_none() {
            let queue = self.queue.clone();
            match Win::window(&self.ui, pilune_core::t!("Cài đặt Pilune", "Pilune settings"), move |x| queue.push(item(x, Role::Settings, 0))) {
                Ok(win) => self.settings = Some(win),
                Err(e) => {
                    diagnostics::record(&e);
                    return self.files.log("settings", &e.to_string());
                }
            }
        }
        let Some(win) = &self.settings else { return };
        let Some(i) = window_monitor(s.monitor, self.monitors.len()) else { return };
        let opening = !win.is_visible();
        let mon = if opening { i } else { self.monitor_of_hwnd(win.hwnd()).unwrap_or(i) };
        let frames = vec![frames::settings(&self.cx(mon), s)];
        let size = (frames[0].rect.w, frames[0].rect.h);
        let screen = &self.monitors[mon].screen;
        let (ox, oy, scale) = view::settings::window_placement(usable_rect(screen), screen.info.scale, size);
        if opening {
            // Giữa màn hình đang mở. Sau đó người dùng kéo đi đâu thì nằm đó.
            win.origin(ox, oy, scale);
        }
        if self.settings_frames != frames {
            self.settings_frames.clone_from(&frames);
            if opening {
                win.set(frames);
            } else {
                win.rescale(scale, frames);
            }
        }
        if opening {
            win.visible(true);
        }
        if std::mem::take(&mut self.app.settings_up) && !self.opt.check {
            win.bring();
            self.claim(win.hwnd());
        }
    }

    fn render_taskmgr(&mut self) {
        self.src.taskmgr.watch_history(self.app.taskmgr.as_ref().is_some_and(|tm| tm.page == taskmgr::Page::History));
        if self.app.taskmgr.is_none() {
            // Đóng là bỏ hẳn cửa sổ và khung vẽ để trả toàn bộ bộ nhớ D2D/GPU về hệ điều hành.
            self.taskmgr_frames.clear();
            self.taskmgr_frames.shrink_to_fit();
            self.taskmgr = None;
            self.taskmgr_page = None;
            if self.taskmgr_vis_on {
                self.taskmgr_vis_on = false;
                self.timer(TIMER_TASKMGR_VIS, None);
            }
            return;
        }
        let asked = self.app.taskmgr.as_ref().map_or(0, |tm| tm.monitor);
        let Some(mon_idx) = window_monitor(asked, self.monitors.len()) else { return };
        if self.taskmgr.is_none() {
            let queue = self.queue.clone();
            match Win::window(&self.ui, pilune_core::t!("Trình quản lý tác vụ", "Task manager"), move |x| queue.push(item(x, Role::TaskMgr, 0))) {
                Ok(win) => {
                    let q_raw = self.queue.clone();
                    let ui_st = self.taskmgr_ui.clone();
                    ui_st.borrow_mut().hwnd = win.hwnd();
                    win.raw_input(move |msg, wp, lp| taskmgr_raw_input(&q_raw, &ui_st, msg, wp, lp));
                    self.taskmgr = Some(win);
                }
                Err(e) => {
                    diagnostics::record(&e);
                    return self.files.log("tasks", &e.to_string());
                }
            }
        }
        let Some(hwnd) = self.taskmgr.as_ref().map(Win::hwnd) else { return };
        let cur_mon = self.monitor_of_hwnd(hwnd).unwrap_or(mon_idx);
        let (win_w, win_h) = view::taskmgr::window_size(&self.cx(cur_mon));
        if let Some(tm) = &mut self.app.taskmgr {
            let vh = view::taskmgr::list_viewport_height_for(win_h, tm.page, tm.confirm_kill.is_some() || tm.startup_confirm.is_some());
            if (tm.viewport_h - vh).abs() > 0.5 {
                tm.viewport_h = vh;
            }
        }

        let Some(win) = &self.taskmgr else { return };
        let opening = !win.is_visible();
        let bringing = std::mem::take(&mut self.app.taskmgr_up);
        let paused = self.app.taskmgr.as_ref().is_some_and(|tm| tm.paused);
        let page = self.app.taskmgr.as_ref().unwrap().page;
        let changed = self.taskmgr_page.replace(page) != Some(page);
        // SAFETY: Cửa sổ thuộc luồng này, còn sống trong suốt lần dựng.
        let minimized = unsafe { IsIconic(hwnd).as_bool() };
        let check = check_visibility(page, minimized, self.app.away);
        let resume = check && !self.taskmgr_vis_on;
        if self.taskmgr_vis_on != check {
            self.taskmgr_vis_on = check;
            self.timer(TIMER_TASKMGR_VIS, check.then_some(TASKMGR_VIS_MS));
        }
        if check && (changed || resume) && !opening {
            self.taskmgr_vis_tick();
        } else if !check && !self.app.away && !minimized && paused {
            self.queue.push(Item::Msg(Msg::Do(0, Action::TaskMgr(taskmgr::Do::SetPaused(false)))));
        }

        let scale = if opening {
            let areas: Vec<(Rect, f32)> =
                self.monitors.iter().map(|m| (usable_rect(&m.screen), m.screen.info.scale)).collect();
            let (ox, oy, sc) =
                view::taskmgr::restore_pos(self.app.saved.taskmgr_pos, &areas, mon_idx, (win_w, win_h));
            win.origin(ox, oy, sc);
            sc
        } else {
            self.monitors[cur_mon].screen.info.scale
        };

        if paused && !opening && !bringing {
            return;
        }

        let cx = self.cx(cur_mon);
        let Some(tm) = &self.app.taskmgr else { return };
        let sb = view::taskmgr::scrollbar_rect(&cx, tm);
        let max_scroll = tm.page_virtual_window(tm.viewport_h).max_scroll;
        let on_processes = tm.page == taskmgr::Page::Processes;
        let has_overlay = tm.context_menu.is_some()
            || tm.conn_menu.is_some()
            || tm.startup_menu.is_some()
            || tm.header_menu;
        let frames = vec![frames::taskmgr(&cx, tm)];

        let Some(win) = &self.taskmgr else { return };
        if self.taskmgr_frames != frames {
            self.taskmgr_frames.clone_from(&frames);
            if opening {
                win.set(frames);
            } else {
                win.rescale(scale, frames);
            }
        }
        {
            let mut st = self.taskmgr_ui.borrow_mut();
            st.hwnd = win.hwnd();
            st.scale = scale;
            st.scrollbar = sb;
            st.max_scroll = max_scroll;
            st.search_rect = win.rect_of(Key::of("tm-search"));
            st.on_processes = on_processes;
            st.has_overlay = has_overlay;
        }
        if opening {
            win.visible(true);
        }
        if bringing && !self.opt.check {
            win.bring();
            self.claim(win.hwnd());
        }
    }

    fn taskmgr_vis_tick(&self) {
        let Some(win) = &self.taskmgr else {
            return;
        };
        if !self.taskmgr_vis_on || !win.is_visible() {
            return;
        }
        let paused = platform_taskmgr::is_minimized_or_occluded(win.hwnd());
        if self.app.taskmgr.as_ref().is_some_and(|tm| tm.paused != paused) {
            self.queue.push(Item::Msg(Msg::Do(0, Action::TaskMgr(taskmgr::Do::SetPaused(paused)))));
        }
    }

    // ---- Lấy màu ----

    fn pick_color(&mut self) {
        let queue = self.queue.clone();
        let started = Win::new(&self.ui, false, |_| {})
            .and_then(|win| Ok((Picker::start(move |p| queue.push(Item::Pick(p)))?, win)));
        match started {
            Ok(both) => self.picking = Some(both),
            Err(e) => self.files.log("sample", &e.to_string()),
        }
    }

    // ---- Chụp màn hình ----

    fn own_hwnds(&self) -> Vec<WindowId> {
        let mut out: Vec<WindowId> = vec![self.host.0 as isize, self.pop.hwnd().0 as isize, self.switch.hwnd().0 as isize];
        for m in &self.monitors {
            out.push(m.bar.hwnd().0 as isize);
            out.push(m.pill.hwnd().0 as isize);
        }
        if let Some(s) = &self.settings {
            out.push(s.hwnd().0 as isize);
        }
        if let Some(t) = &self.taskmgr {
            out.push(t.hwnd().0 as isize);
        }
        if let Some(s) = &self.snapping {
            out.push(s.hwnd().0 as isize);
        }
        for p in &self.pinned_snaps {
            out.push(p.hwnd().0 as isize);
        }
        out
    }

    fn start_snap(&mut self) {
        self.snapping = None;
        // Ẩn ngay thẻ đang thu nhỏ để không lọt vào ảnh chụp.
        self.pop.visible(false);
        self.pop_frames.clear();
        self.pop_on = None;
        let screens: Vec<Screen> = self.monitors.iter().map(|m| m.screen.clone()).collect();
        let own = self.own_hwnds();
        let captured = match pilune_platform::snap::capture_all(&screens, &own) {
            Ok(c) => c,
            Err(e) => {
                self.files.log("screenshot", &e.to_string());
                (self.emit)(Event::Snap(core_snap::SnapEvent::Notice(pilune_core::t!("Không chụp được màn hình", "Could not capture the screen").into())));
                return;
            }
        };
        let shots = captured.into_iter().map(|c| c.shot).collect();
        let windows = pilune_platform::snap::visible_windows(&own);
        let accent = self.app.themes.first().map_or(pilune_core::color::Color::rgb(0x8ab4ff), |t| t.accent);
        let queue = self.queue.clone();
        match SnapOverlay::start(shots, windows, self.ui.ink().clone(), accent, move |out| {
            queue.push(Item::Snap(out));
        }) {
            Ok(overlay) => self.snapping = Some(overlay),
            Err(e) => self.files.log("screenshot", &e.to_string()),
        }
    }

    fn on_snap_out(&mut self, out: SnapOut) {
        match out {
            SnapOut::Cancel => {}
            SnapOut::Pin { bitmap, region } => {
                let accent = self.app.themes.first().map_or(pilune_core::color::Color::rgb(0x8ab4ff), |t| t.accent);
                let queue = self.queue.clone();
                match PinnedSnap::open(bitmap, region, accent, move |ev| queue.push(Item::Pin(ev))) {
                    Ok(pin) => self.pinned_snaps.push(pin),
                    Err(e) => self.files.log("screenshot-pin", &e.to_string()),
                }
            }
            SnapOut::Ocr(bmp) => {
                let queue = self.queue.clone();
                worker::aside(move || {
                    let res = pilune_platform::snap::recognize(&bmp);
                    queue.push(Item::OcrDone(res));
                });
            }
            SnapOut::Copy(bmp) => {
                match pilune_platform::snap::build_clipboard_image(&bmp) {
                    Ok(clip) => {
                        if let Err(e) = pilune_platform::snap::copy_image_to_clipboard(self.host, &clip) {
                            self.files.log("screenshot-clipboard", &e.to_string());
                            (self.emit)(Event::Snap(core_snap::SnapEvent::Notice(
                                pilune_core::t!("Chưa chép được ảnh vào clipboard", "Could not copy the image").into(),
                            )));
                            return;
                        }
                        let hist_dir = self.files.local().join("screenshot");
                        let emit = self.emit.clone();
                        let log = self.files.logger();
                        let auto=self.app.config.screenshot.auto_name;
                        let png = clip.png;
                        worker::aside(move || match pilune_platform::snap::save_history(&hist_dir, &png) {
                            Ok(path) => {
                                let mut current=path.to_string_lossy().into_owned();
                                if auto {
                                    let event=pilune_platform::snap::naming::history(&hist_dir,current.clone(),None);
                                    if let core_snap::SnapEvent::Renamed(Some((new,_)))=&event{current=new.clone();}
                                    emit(Event::Snap(event));
                                }
                                emit(Event::Snap(core_snap::SnapEvent::Copied(current)));
                            },
                            Err(e) => {
                                log("screenshot-history", &e.to_string());
                                emit(Event::Snap(core_snap::SnapEvent::Notice(pilune_core::t!("Đã chép ảnh", "Image copied").into())));
                            }
                        });
                    }
                    Err(e) => {
                        self.files.log("screenshot-png", &e.to_string());
                        (self.emit)(Event::Snap(core_snap::SnapEvent::Notice(pilune_core::t!("Không xuất được ảnh", "Could not export the image").into())));
                    }
                }
            }
            SnapOut::Save(bmp) => {
                let auto=self.app.config.screenshot.auto_name;
                let save_dir = pilune_platform::snap::resolve_save_dir(&self.app.config.screenshot.folder);
                let hist_dir = self.files.local().join("screenshot");
                let emit = self.emit.clone();
                let log = self.files.logger();
                worker::aside(move || {
                    let png = match pilune_platform::snap::encode_png(&bmp) {
                        Ok(p) => p,
                        Err(e) => {
                            log("screenshot-png", &e.to_string());
                            emit(Event::Snap(core_snap::SnapEvent::Notice(pilune_core::t!("Không mã hoá được PNG", "Could not encode the PNG").into())));
                            return;
                        }
                    };
                    let stamp = pilune_platform::snap::local_stamp_now();
                    match pilune_platform::snap::save_unique_png(&save_dir, &stamp, &png) {
                        Ok(saved) => {
                            let history = pilune_platform::snap::save_history(&hist_dir, &png).ok();
                            // Ảnh không có chữ thì giữ tên theo giờ, vẫn báo đã lưu như thường.
                            let named = auto.then(|| pilune_platform::snap::naming::name_saved(&saved, history.as_deref()).ok()).flatten();
                            let (saved, history) = named.unwrap_or((saved, history));
                            emit(Event::Snap(core_snap::SnapEvent::Saved {
                                path: saved.to_string_lossy().into_owned(),
                                history:history.map(|p|p.to_string_lossy().into_owned()),
                            }));
                        }
                        Err(e) => {
                            log("screenshot-save", &e.kind().to_string());
                            emit(Event::Snap(core_snap::SnapEvent::Notice(pilune_core::t!("Không lưu được ảnh", "Could not save the image").into())));
                        }
                    }
                });
            }
        }
    }

    fn open_snap_reopen(&mut self, bmp: pilune_core::data::Bitmap) {
        self.snapping = None;
        let mon_idx = self.under_cursor().min(self.monitors.len().saturating_sub(1));
        let Some(mon) = self.monitors.get(mon_idx) else { return };
        let accent = self
            .app
            .themes
            .get(mon_idx)
            .map_or(pilune_core::color::Color::rgb(0x8ab4ff), |t| t.accent);
        let queue = self.queue.clone();
        match SnapOverlay::reopen(bmp, mon.screen.info.clone(), self.ui.ink().clone(), accent, move |out| {
            queue.push(Item::Snap(out));
        }) {
            Ok(overlay) => self.snapping = Some(overlay),
            Err(e) => self.files.log("screenshot-reopen", &e.to_string()),
        }
    }

    /// Kính lúp nằm chếch dưới con trỏ, sát mép màn hình thì đổi sang phía còn lại.
    fn loupe(&self, x: i32, y: i32, area: &[u8]) {
        let Some((_, win)) = &self.picking else { return };
        let i = self.monitors.iter().position(|m| {
            let r = m.screen.info.rect;
            (r.x..r.x + r.w).contains(&x) && (r.y..r.y + r.h).contains(&y)
        });
        let Some(info) = self.monitors.get(i.unwrap_or(0)).map(|m| &m.screen.info) else { return };
        let place = |at: i32, start: i32, room: i32, size: f32| {
            const AWAY: f32 = 22.0;
            let (size, away) = ((size * info.scale) as i32, (AWAY * info.scale) as i32);
            if at + away + size > start + room { at - away - size } else { at + away }
        };
        let surface = self
            .app
            .themes
            .get(i.unwrap_or(0))
            .map_or(pilune_core::color::Color::rgb(0x1c1c1f), |t| t.surface.menu);
        let node = view::picker::loupe_on(area, picker::middle(area), surface);
        let size = pilune_ui::layout(self.ui.ink(), &node, 400.0, 400.0).rect;
        // Dời cả cửa sổ chứ không dời khung bên trong: khung trượt theo lò xo nên sẽ đuổi theo sau chuột.
        let (x, y) = (place(x, info.rect.x, info.rect.w, size.w), place(y, info.rect.y, info.rect.h, size.h));
        win.origin(x, y, info.scale);
        win.set(vec![frames::loupe(size, node)]);
        show(win, true);
    }

    // ---- Quyền gõ ----

    fn wants_typing(&self) -> Option<Role> {
        let open = self.app.open.as_ref()?;
        match open.place {
            Place::Panel(_) => open.held.then_some(Role::Pill(open.monitor)),
            Place::Start | Place::Chat => Some(Role::Pill(open.monitor)),
            // Hình xem trước hoặc hàng nhóm hiện ra lúc rê chuột thì không được cướp chỗ đang gõ của app khác.
            Place::Card(Card::Windows(_) | Card::Group(_)) if !open.held => None,
            _ => Some(Role::Pop(open.monitor)),
        }
    }

    /// Ô mật khẩu hoặc ô đổi tên nhóm vừa hiện trong thẻ đang mở thì gõ được ngay, khỏi bấm thêm lần nữa.
    fn focus_password(&mut self) {
        let joining = self.app.control.wifi_ui.joining.as_ref().filter(|j| j.ask);
        let now = joining
            .map(|j| j.name.clone())
            .or_else(|| self.app.group_rename.as_ref().map(|(i, _, t)| format!("group-rename:{i}:{t}")));
        if now != self.asking {
            if now.is_some() {
                self.pop.focus();
            }
            self.asking = now;
        }
    }

    /// Trang Kho tạm vừa mở (hoặc vừa đóng xem trước) thì ô tìm nhận phím ngay.
    fn focus_clips(&mut self, entering: bool) {
        let now = self.app.open.as_ref().and_then(|o| {
            (o.held
                && o.place == Place::Panel(pilune_core::msg::Page::Clips)
                && self.app.coding.clip_ui.preview.is_none())
            .then_some(o.monitor)
        });
        if now != self.clips_focus {
            if !entering && let Some(mon) = now
                && let Some(m) = self.monitors.get(mon)
            {
                m.pill.focus();
                self.claim(m.pill.hwnd());
            }
            self.clips_focus = now;
        }
    }

    fn move_typing(&mut self) {
        if self.check.as_ref().is_some_and(|c| !c.hovering()) {
            return;
        }
        let want = self.wants_typing();
        if want == self.typing {
            return;
        }
        let had = std::mem::replace(&mut self.typing, want);
        for (i, m) in self.monitors.iter().enumerate() {
            m.pill.takes_keys(want == Some(Role::Pill(i)));
        }
        // Menu nằm đè lên Start thì không được lấy quyền gõ của ô tìm.
        self.pop.takes_keys(matches!(want, Some(Role::Pop(_))));
        // SAFETY: Chỉ đọc cửa sổ đang ở trước.
        let front = unsafe { GetForegroundWindow() };
        let ours = self.owns(front);
        match want {
            Some(role) => {
                if had.is_none() && !ours {
                    self.focus_back = front;
                }
                match role {
                    Role::Pop(_) => {
                        self.pop.focus();
                        self.claim(self.pop.hwnd());
                    }
                    Role::Pill(i) => {
                        self.monitors[i].pill.focus();
                        self.claim(self.monitors[i].pill.hwnd());
                    }
                    Role::Settings | Role::TaskMgr => {}
                }
            }
            // Đang ở app khác rồi thì không giành lại.
            None if ours && !self.focus_back.is_invalid() => {
                // SAFETY: Cửa sổ có thể đã đóng, khi đó Windows bỏ qua.
                unsafe {
                    let _ = SetForegroundWindow(self.focus_back);
                }
                self.claim(self.focus_back);
            }
            None => {}
        }
    }

    fn owns(&self, hwnd: HWND) -> bool {
        hwnd == self.pop.hwnd() || hwnd == self.switch.hwnd() || self.monitors.iter().any(|m| hwnd == m.pill.hwnd() || hwnd == m.bar.hwnd())
    }

    // ---- Khay ----

    fn to_screen(&self, i: MonitorId, r: RectF) -> Rect {
        let info = &self.monitors[i].screen.info;
        let px = |v: f32| (v * info.scale).round() as i32;
        Rect { x: info.rect.x + px(r.x), y: info.rect.y + px(r.y), w: px(r.w), h: px(r.h) }
    }

    /// Chỗ của icon trên màn hình, để app đặt menu của nó sát icon.
    fn tray_rect(&self, i: MonitorId, id: TrayId) -> Rect {
        let i = i.min(self.monitors.len().saturating_sub(1));
        let Some(m) = self.monitors.get(i) else {
            return Rect { x: 0, y: 0, w: 0, h: 0 };
        };
        let in_card = (self.pop_on == Some(i)).then(|| self.pop.rect_of(tray_key(id))).flatten();
        let rect = in_card.or_else(|| m.bar.rect_of(tray_key(id))).or_else(|| m.bar.rect_of(ARROW));
        self.to_screen(i, rect.unwrap_or(m.pill_rect))
    }

    fn tray_open(&self) -> bool {
        matches!(self.app.open, Some(Open { place: Place::Card(Card::Tray), .. }))
    }

    /// Thẻ khay vừa mất quyền gõ vì app mở menu chuột phải: giữ thẻ lại và bắt đầu theo dõi menu đó.
    fn tray_menu_opens(&mut self) -> bool {
        let Some((at, watch)) = self.tray_right.take() else { return false };
        let now = now();
        if !self.tray_open() || now.saturating_sub(at) >= TRAY_MENU_OPENS {
            return false;
        }
        self.tray_menu = Some(watch.opened(now));
        self.timer(TIMER_TRAY, Some(TRAY_MENU_MS));
        true
    }

    fn tray_menu_tick(&mut self) {
        let front = self.tray_menu.as_ref().and_then(tray::front);
        let ours = front.is_some_and(|f| self.owns(HWND(f.hwnd as _)));
        let open = self.tray_open();
        let Some(watch) = self.tray_menu.as_mut().filter(|_| open && !ours) else {
            self.tray_menu = None;
            self.timer(TIMER_TRAY, None);
            return;
        };
        match (watch.step(now(), front), front) {
            (Step::Wait, _) | (_, None) => {}
            (Step::Back, Some(front)) => {
                self.pop.focus();
                // Mục vừa chọn trong menu vẫn được mở cửa sổ của app lên trước thẻ.
                // SAFETY: Chỉ cấp quyền lên trước cho tiến trình của app khay.
                let _ = unsafe { AllowSetForegroundWindow(front.pid) };
            }
            (Step::Leave, _) => {
                self.tray_menu = None;
                self.timer(TIMER_TRAY, None);
                self.queue.push(Item::Msg(Msg::Do(0, Action::Dismiss)));
            }
        }
    }

    fn place_tray(&mut self) {
        let (Some(tray), Some(m)) = (&self.src.tray, self.monitors.first()) else {
            return;
        };
        let ids = self.app.tray_pinned.iter().map(|t| t.id);
        let mut rects: Vec<_> = ids.filter_map(|id| Some((id, self.to_screen(0, m.bar.rect_of(tray_key(id))?)))).collect();
        if let Some(r) = m.bar.rect_of(ARROW) {
            rects.push((tray::ARROW, self.to_screen(0, r)));
        }
        if rects != self.placed {
            tray.place(rects.clone());
            self.placed = rects;
        }
    }

    // ---- Cửa sổ bay về icon ----

    /// Khoá của icon đang đại diện cho app này trên thanh của màn hình `i`.
    fn icon_key(&self, i: MonitorId, id: &str) -> Option<Key> {
        self.app.apps.iter().find(|a| a.id == id)?;
        [Some(Key::at("app", id)), self.app.group_of(id).map(|g| Key::at("group", g)), Some(Key::of("app-more"))]
            .into_iter()
            .flatten()
            .find(|k| self.monitors[i].bar.rect_of(*k).is_some())
    }

    /// Báo cho Windows ô icon của từng cửa sổ, để hiệu ứng thu nhỏ và mở lại bay đúng về đó.
    fn place_landing(&self) {
        const ICON: f32 = 22.0;
        let Some(landing) = &self.src.landing else { return };
        let mut spots = HashMap::new();
        if self.src.hidden.is_some() {
            for app in &self.app.apps {
                for w in &app.windows {
                    let Some(i) = [w.monitor, 0].into_iter().find(|&i| i < self.monitors.len() && self.bar_visible(i)) else {
                        continue;
                    };
                    let m = &self.monitors[i];
                    // Thanh đang tự ẩn thì không có icon, bay về giữa cụm ứng dụng ở mép màn hình.
                    let spot = self.icon_key(i, &app.id).and_then(|k| m.bar.rect_of(k));
                    let Some(r) = spot.or_else(|| m.clusters.iter().find(|p| p.0 == Cluster::Apps).map(|p| p.1)) else {
                        continue;
                    };
                    let icon = RectF { x: r.x + (r.w - ICON) * 0.5, y: r.y + (r.h - ICON) * 0.5, w: ICON, h: ICON };
                    spots.insert(w.id, self.to_screen(i, icon));
                }
            }
        }
        landing.set(spots);
    }

    /// Cửa sổ nào trong `shown` vừa thu nhỏ thì hẹn icon của nó phồng lên lúc cửa sổ bay tới nơi.
    fn catch_windows(&mut self, shown: &HashSet<WindowId>) {
        let landed = |a: &&pilune_core::data::AppEntry| a.windows.iter().any(|w| w.minimized && shown.contains(&w.id));
        let at = now() + LAND_MS;
        let new: Vec<Hop> =
            self.app.apps.iter().filter(landed).map(|a| Hop { app: a.id.clone(), at, jumps: None, windows: 0 }).collect();
        if !new.is_empty() {
            // Bấm dồn dập thì mỗi icon chỉ chờ một lần phồng.
            self.hops.retain(|h| h.jumps.is_some() || new.iter().all(|n| n.app != h.app));
            self.hops.extend(new);
            self.hop_tick();
        }
    }

    /// Icon của app vừa bấm mở nảy cho tới khi có cửa sổ mới, để biết máy đã nhận lệnh.
    fn jump_until_open(&mut self, id: &str) {
        let windows = self.app.apps.iter().find(|a| a.id == id).map_or(0, |a| a.windows.len());
        self.hops.retain(|h| h.app != id);
        let jumps = Some(if windows == 0 { 10 } else { 3 });
        self.hops.push(Hop { app: id.into(), at: now(), jumps, windows });
        self.hop_tick();
    }

    fn hop_tick(&mut self) {
        let now = now();
        let mut hops = std::mem::take(&mut self.hops);
        hops.retain(|h| {
            let app = self.app.apps.iter().find(|a| a.id == h.app);
            match h.jumps {
                Some(_) => app.is_none_or(|a| a.windows.len() <= h.windows),
                // Cửa sổ đã được phóng ra lại trước khi bay tới nơi: không có gì để đón.
                None => app.is_some_and(|a| a.windows.iter().any(|w| w.minimized)),
            }
        });
        for h in hops.iter_mut().filter(|h| h.at <= now) {
            let how = if h.jumps.is_some() { Kick::Hop { down: !self.app.config.bar_below() } } else { Kick::Swell };
            for i in (0..self.monitors.len()).filter(|&i| self.bar_visible(i)) {
                if let Some(key) = self.icon_key(i, &h.app) {
                    self.monitors[i].bar.kick(key, how);
                }
            }
            h.jumps = Some(h.jumps.map_or(0, |n| n - 1));
            h.at = now + JUMP_MS;
        }
        hops.retain(|h| h.jumps != Some(0));
        let next = hops.iter().map(|h| h.at.saturating_sub(now)).min();
        self.hops = hops;
        self.timer(TIMER_HOP, next.map(|ms| ms.clamp(10, JUMP_MS) as u32));
    }

    // ---- Sóng nhạc ----

    fn set_wave(&mut self) {
        let app = &self.app;
        let on = (0..self.monitors.len()).any(|i| wave_visible(app, i, self.bar_visible(i)));
        if on != self.wave_on {
            self.wave_on = on;
            self.timer(TIMER_WAVE, on.then_some(WAVE_MS));
            if !on {
                status::release_peak();
            }
        }
    }

    /// Bốn cột theo độ lớn của tiếng đang phát. Mỗi cột một tỉ lệ khác nhau, xoay vòng để không lên xuống đều nhau.
    fn wave_tick(&mut self) {
        let _cost = crate::ram::cost("wave");
        self.wave_step = self.wave_step.wrapping_add(1);
        let target = wave_levels(self.wave_step, status::peak());
        if target != self.wave {
            self.wave = target;
            let heights = wave_heights(target);
            for i in 0..self.monitors.len() {
                if wave_visible(&self.app, i, self.bar_visible(i))
                    && !self.monitors[i].pill.centered_heights(Key::of("pill"), &heights)
                {
                    self.render_pill(i);
                }
            }
        }
    }

    // ---- Việc phải làm ----

    fn perform(&mut self, effect: Effect) {
        // Kiểm tra thì không được đổi gì của người dùng.
        if self.opt.check
            && matches!(
                effect,
                Effect::Clean(_)
                    | Effect::FocusRead(..)
                    | Effect::FocusMinimize(..)
                    | Effect::Save(_)
                    | Effect::EditConfig(_)
                    | Effect::ShelfAdd(_)
                    | Effect::ShelfRemove(_)
                    | Effect::ShelfClear
                    | Effect::FetchLyrics(_)
                    | Effect::FetchArtwork(_)
                    | Effect::ForceKillApp(..)
                    | Effect::PickAppIcon(_)
                    | Effect::Procs(procs::Ask::Kill { .. } | procs::Ask::Eco { .. })
                    | Effect::TaskMgr(
                        taskmgr::Ask::Kill(_)
                            | taskmgr::Ask::Eco { .. }
                            | taskmgr::Ask::Priority { .. }
                            | taskmgr::Ask::ToggleStartup { .. }
                            | taskmgr::Ask::DeleteStartup(_)
                            | taskmgr::Ask::ClearHistory
                    )
            )
        {
            return;
        }
        match effect {
            Effect::FocusRead(probe, sites) => {
                if self.app.focus_current(probe, now()) {
                    self.focus_read =
                        pilune_platform::focus::read(probe, sites, self.emit.clone()).map(|r| (probe, r));
                }
            }
            Effect::FocusMinimize(probe, key) => {
                if let Some((title, web)) = self.app.focus_title(probe, now(), &key)
                    && pilune_platform::focus::minimize(probe, title, web)
                {
                    (self.emit)(Event::FocusBlocked(probe, key));
                }
            }
            Effect::Wake(at) => {
                self.timer(TIMER_WAKE, at.map(|at| at.saturating_sub(now()).clamp(10, 86_400_000) as u32));
            }
            Effect::Activate(w) => {
                self.claim(HWND(w as _));
                apps::activate(w);
            }
            Effect::Minimize(w) => apps::minimize(w),
            Effect::CloseWindow(w) => self.close_windows(&[w]),
            Effect::CloseApp(windows) => self.close_windows(&windows),
            Effect::InspectAppMenu(app_id, windows) => {
                let emit = self.emit.clone();
                self.worker.run(move || {
                    let (hung, can_kill) = apps::inspect_menu(&windows);
                    emit(Event::AppMenuStatus { app_id, hung, can_kill });
                });
            }
            Effect::ForceKillApp(_, windows) => {
                let emit = self.emit.clone();
                self.worker.slow(move || {
                    if !apps::force_kill(&windows) {
                        emit(Event::Say(pilune_core::t!("Không tắt được app này", "Could not force quit this app").into()));
                    }
                });
            }
            Effect::PickAppIcon(app_id) => {
                let icon_dir = self.files.local().join("icon");
                let emit = self.emit.clone();
                let log = self.files.logger();
                worker::aside(move || {
                    let Some(path) = icons::pick_icon_file() else { return };
                    match icons::import_custom_icon(&path, &icon_dir) {
                        Ok((file, pic)) => emit(Event::AppIconPicked(app_id, file, pic)),
                        Err(e) => {
                            log("app-icon", &e.to_string());
                            emit(Event::Say(pilune_core::t!("Không đọc được icon từ file đã chọn", "Could not read an icon from that file").into()));
                        }
                    }
                });
            }
            Effect::Launch(id) => {
                self.jump_until_open(&id);
                self.aside("open-app", move || {
                    if let Some(appid) = pilune_platform::steam::app_id(&id) {
                        pilune_platform::steam::launch(appid)
                    } else {
                        apps::launch(&id)
                    }
                });
            }
            Effect::OpenStart => status::open_start(),
            Effect::NextKeyboard => status::next_keyboard(),
            Effect::LoadStart => {
                self.src.repos.refresh();
                self.src.finder.recent(self.app.start.repos.clone());
            }
            Effect::LoadIcons(ids) => {
                let mut custom = Vec::new();
                let mut rest = Vec::new();
                for id in ids {
                    if let Some(pic) = self.app.custom_icons.get(&id) {
                        custom.push((id, pic.clone()));
                    } else {
                        rest.push(id);
                    }
                }
                if !custom.is_empty() {
                    (self.emit)(Event::Icons(custom));
                }
                if !rest.is_empty() {
                    let scale = self.monitors.iter().map(|m| m.screen.info.scale).fold(1.0, f32::max);
                    self.src.catalog.icons(rest, (56.0 * scale).round() as u32);
                }
            }
            Effect::FindFiles(seq, query) => self.src.finder.find(seq, query, self.app.start.repos.clone()),
            Effect::AppVerb(id, verb) => self.aside("app", move || catalog::verb(&id, verb)),
            Effect::OpenRepo(path, pilune_core::msg::RepoIn::Terminal) if self.app.config.pilune_terminal() => {
                self.term_open(path);
                self.term_refresh();
            }
            Effect::Sys(pilune_core::msg::Sys::Terminal) if self.app.config.pilune_terminal() => {
                self.term_event(term::Event::Cmd(pilune_core::term::Cmd::New));
            }
            Effect::OpenRepo(path, how) => {
                let t3 = self.app.config.t3code.enabled;
                self.aside("project", move || repos::open(&path, how, t3));
            }
            Effect::OpenFile(path) => self.aside("file", move || {
                desktop::open_file(path.as_ref());
                Ok::<_, std::io::Error>(())
            }),
            Effect::OpenWindowsPage(idx) => self.aside("windows", move || catalog::open_windows_page(idx)),
            Effect::OpenUrl(url) => self.aside("web", move || system::open_url(&url)),
            Effect::TreeCounts(paths) => pilune_platform::worktrees::counts(paths, self.emit.clone()),
            Effect::Trees(seq, root, job) => {
                self.src
                    .trees
                    .run(seq, root, job, self.app.config.t3code.enabled, self.emit.clone())
            }
            Effect::Look(look) => {
                self.src.repos.look(look.project, look.changes);
                self.src.github.look(look.github);
                self.src.dev.look(look.ports, look.containers);
                self.src.tokens.look(look.tokens);
                self.src.walls.look(look.walls);
            }
            Effect::KillPort(port, pid) => self.src.dev.kill(port, pid),
            Effect::ContainerRun(id, on) => self.src.dev.container(&id, on),
            Effect::ClipCopy(id) => {
                if let Some(clips) = &self.src.clips {
                    clips.copy(id);
                }
            }
            Effect::ClipPaste { id, plain } => {
                if let Some(clips) = &self.src.clips {
                    // Bảng mở bằng rê chuột không lấy tiêu điểm, khi đó cửa sổ đang ở trước mới là nơi cần dán.
                    // SAFETY: Chỉ đọc cửa sổ đang ở trước.
                    let front = unsafe { GetForegroundWindow() };
                    let back = if self.owns(front) { self.focus_back } else { front };
                    let target = (!back.is_invalid() && !self.owns(back)).then_some(back.0 as isize);
                    clips.paste(id, plain, target);
                }
            }
            Effect::ClipPin(id) => {
                if let Some(clips) = &self.src.clips {
                    clips.pin(id);
                }
            }
            Effect::ClipDrop(id) => {
                if let Some(clips) = &self.src.clips {
                    clips.drop(id);
                }
            }
            Effect::ClipUndo => {
                if let Some(clips) = &self.src.clips {
                    clips.undo();
                }
            }
            Effect::ClipCommitDrop => {
                if let Some(clips) = &self.src.clips {
                    clips.commit_drop();
                }
            }
            Effect::ClipRead(id) => {
                if let Some(clips) = &self.src.clips {
                    clips.read(id);
                }
            }
            Effect::ClipClear => {
                if let Some(clips) = &self.src.clips {
                    clips.clear();
                }
            }
            Effect::WallSet(monitor, id) => self.src.walls.set(monitor, id),
            Effect::WallRandom(monitor, tab) => self.src.walls.random(monitor, tab),
            Effect::WallUndo(monitor) => self.src.walls.undo(monitor),
            Effect::WallPick(monitor) => self.src.walls.pick(monitor),
            Effect::Hook(tool, on) => self.src.hooks.set(tool, on),
            Effect::GitHubLogin => self.src.github.login(),
            Effect::WatchControl(page) => self.src.control.watch(page),
            Effect::ChargeTime(id) => {
                let emit = self.emit.clone();
                self.worker.run(move || {
                    emit(Event::ChargeTime(id, pilune_platform::widgets::charge_minutes()));
                });
            }
            Effect::WheelApp(name, windows, delta) => {
                let emit = self.emit.clone();
                self.worker.run(move || {
                    let result = match control::sound::wheel(&windows, delta) {
                        Ok(Some(level)) => Ok(format!("{name} {level}%")),
                        Ok(None) => Err(delta),
                        Err(_) => Ok(pilune_core::t!("Không chỉnh được âm lượng", "Could not change the volume").into()),
                    };
                    emit(Event::WheelResult(result));
                });
            }
            Effect::WheelLight(mon, delta) => self.src.control.wheel_light(mon, delta),
            Effect::Set(set) => self.src.control.set(set),
            Effect::Sweep(a) => self.src.sweep.ask(
                a,
                self.emit.clone(),
                self.app.coding.project.as_ref().map(|p| p.repo.path.clone()),
            ),
            Effect::Sort(a) => self.src.sort.ask(a, self.emit.clone()),
            Effect::Widgets(on, open) => {
                self.src.widgets.want(&on, open);
                self.src.plugins.want(&on, open);
            }
            Effect::Widget(widget::Ask::PickColor) => {
                self.picking_for = None;
                self.pick_color();
            }
            Effect::Widget(what) => self.src.widgets.ask(what),
            Effect::Settings(settings::Ask::Secret(owner, entry, password)) if owner == "chat" => {
                self.aside("secrets", move || secrets::set(&owner, &entry, &password));
            }
            Effect::Settings(settings::Ask::CancelMail(id)) => self.src.widgets.cancel_mail(id),
            Effect::Settings(settings::Ask::Mail(id, job)) => {
                let queue = self.queue.clone();
                self.src.widgets.save_mail(&self.files, id, job, move |result| {
                    let done = settings::mail::Do::Done(id, result);
                    queue.push(Item::Msg(Msg::Do(0, Action::Settings(settings::Do::Mail(done)))));
                });
            }
            Effect::Settings(settings::Ask::KeyPage) => {
                if let Some(s) = &mut self.app.settings
                    && let Some(p) = self.app.widgets.plugins.iter().find(|p| Some(p.id) == s.plugin)
                    && let Some(url) = p.key_page.clone()
                {
                    // SAFETY: Chỉ đọc số thứ tự để bỏ qua nội dung có sẵn.
                    s.key_watch = Some(unsafe { windows::Win32::System::DataExchange::GetClipboardSequenceNumber() });
                    s.key_offer = None;
                    self.aside("web", move || system::open_url(&url));
                }
            }
            Effect::Settings(settings::Ask::UseKey) => {
                self.clipboard_key(true);
                self.render_settings();
            }
            Effect::Settings(settings::Ask::CopyDiagnostics) => {
                let queue = self.queue.clone();
                let screens = self.raw_screens.clone();
                // SAFETY: Only read the counter to avoid replacing a newer copy.
                let sequence = unsafe { windows::Win32::System::DataExchange::GetClipboardSequenceNumber() };
                worker::aside(move || queue.push(Item::Diagnostics(sequence, diagnostics::collect(&screens))));
            }
            Effect::Settings(settings::Ask::ExportConfig) => {
                let exporter = self.files.exporter();
                let queue = self.queue.clone();
                self.aside("export-settings", move || {
                    let Some(path) = pilune_platform::files::pick_export_file() else {
                        return Ok::<(), String>(());
                    };
                    let (text, error) = match exporter(&path) {
                        Ok(report) => (report.summary(), false),
                        Err(err) => (err, true),
                    };
                    queue.push(Item::ConfigIo { text, error });
                    Ok(())
                });
            }
            Effect::Settings(settings::Ask::Reset(keys)) => {
                let reset=self.files.resetter();
                let queue=self.queue.clone();
                self.worker.run(move||{
                    let (text,error)=match reset(){
                        Err(_)=>(pilune_core::t!("Không sao lưu hoặc đặt lại được cấu hình","Could not back up or reset settings"),true),
                        Ok(_) if keys && secrets::clear_pilune().is_err()=>(pilune_core::t!("Đã đặt lại nhưng chưa xoá hết khoá","Settings reset, some credentials remain"),true),
                        Ok(_)=>(pilune_core::t!("Đã đặt lại và sao lưu cấu hình cũ","Settings reset and backed up"),false)
                    };
                    queue.push(Item::ConfigIo{text:text.into(),error});
                });
            }
            Effect::Settings(settings::Ask::ImportConfig) => {
                let importer = self.files.importer();
                let queue = self.queue.clone();
                self.aside("import-settings", move || {
                    let Some(path) = pilune_platform::files::pick_import_file() else {
                        return Ok::<(), String>(());
                    };
                    let (text, error) = match importer(&path) {
                        Ok(_) => (
                            pilune_core::t!("Đã nhập cấu hình và áp dụng ngay. Bản cũ được lưu ở config.before-import.toml.", "Settings imported and applied. The old ones are in config.before-import.toml.").into(),
                            false,
                        ),
                        Err(err) => (pilune_core::tf!("Không nhập được cấu hình: {err}", "Could not import settings: {err}"), true),
                    };
                    queue.push(Item::ConfigIo { text, error });
                    Ok(())
                });
            }
            Effect::Settings(settings::Ask::ClearArtworkCache) => {
                self.art_failed_path = None;
                self.drop_art_player();
                self.src.artwork.clear_cache();
            }
            Effect::Settings(settings::Ask::SaveThemes(toml)) => {
                let path = self.files.config_path().with_file_name("themes.toml");
                self.aside("themes", move || {
                    pilune_platform::files::write_atomic_file(&path, toml.as_bytes())
                });
            }
            Effect::Settings(settings::Ask::PickColor(slot)) => {
                self.picking_for = Some(slot);
                self.pick_color();
            }
            Effect::Settings(settings::Ask::PasteThemeCode) => {
                let hwnd = self.settings.as_ref().map_or(self.host, |w| w.hwnd());
                let text = pilune_ui::win::clipboard_text(hwnd).unwrap_or_default();
                self.queue.push(Item::Msg(Msg::Do(0, Action::Settings(settings::Do::ApplyShareCode(text)))));
            }
            Effect::Settings(what) => {
                if let settings::Ask::Secret(owner, key, value) = &what
                    && matches!(owner.as_str(), settings::CALENDARS | settings::MAIL)
                {
                    self.try_to("secrets", secrets::set(owner, key, value));
                    self.src.widgets.secret(owner);
                    return;
                }
                if what == settings::Ask::Minimize
                    && let Some(win) = &self.settings
                {
                    win.minimize();
                }
                self.src.plugins.ask(&what);
            }
            Effect::ShelfAdd(paths) => self.src.shelf.add(paths),
            Effect::ShelfRemove(path) => self.src.shelf.remove(path),
            Effect::ShelfClear => self.src.shelf.clear(),
            Effect::ShelfRefresh => self.src.shelf.refresh(),
            Effect::Layout(what) => {
                let (arrange, emit) = (self.arrange.clone(), self.emit.clone());
                let screens = self.app.monitors.iter().map(|m| (m.rect, m.scale)).collect();
                Arrange::enqueue(&self.worker, move || match what {
                    layout::Ask::Read(ids) => emit(Event::Spots(arrange.read(&ids, &screens))),
                    layout::Ask::Grid(grid, monitor, ids) => arrange.grid(grid, monitor, &ids, &screens),
                    layout::Ask::Put(list, fresh) => arrange.put(&list, fresh, &screens),
                    layout::Ask::Undo => arrange.undo(),
                });
            }
            Effect::Chat(req) => {
                self.chat = None;
                if self.app.config.chat.enabled
                    && let Some(req) = req
                {
                    self.chat = Some(pilune_platform::ask::start(
                        self.app.config.chat.clone(),
                        req,
                        self.emit.clone(),
                    ));
                }
            }
            Effect::Resize(src,preset) => {
                let emit=self.emit.clone();
                self.worker.slow(move || emit(Event::Snap(pilune_platform::snap::image::run(src,preset))));
            }
            Effect::Prompt => {
                if let Some(p) = &self.prompt {
                    p.win.bring();
                } else if let Some(m) = self.monitors.get(self.cursor_monitor()) {
                    match prompt::Prompt::open(&self.ui, &m.screen.info, &self.queue) {
                        Ok(p) => self.prompt = Some(Box::new(p)),
                        Err(_) => (self.emit)(Event::Snap(core_snap::SnapEvent::Notice(pilune_core::t!("Không mở được kịch bản", "Cannot open scripts").into()))),
                    }
                }
            }
            Effect::Snap(what) => match what {
                core_snap::Ask::Start => self.start_snap(),
                core_snap::Ask::Reopen(path) => {
                    let queue = self.queue.clone();
                    let emit = self.emit.clone();
                    let log = self.files.logger();
                    worker::aside(move || match pilune_platform::snap::load_png_file(std::path::Path::new(&path)) {
                        Ok(bmp) => queue.push(Item::SnapReopen(bmp)),
                        Err(e) => {
                            log("screenshot-reopen", &e.kind().to_string());
                            emit(Event::Snap(core_snap::SnapEvent::Notice(
                                pilune_core::t!("Không mở lại được ảnh chụp", "Could not reopen the screenshot").into(),
                            )));
                        }
                    });
                }
                core_snap::Ask::Rename(path,undo) => {
                    let dir=self.files.local().join("screenshot");
                    let emit=self.emit.clone();
                    self.worker.slow(move|| emit(Event::Snap(pilune_platform::snap::naming::history(&dir,path,undo))));
                }
                core_snap::Ask::LoadHistory => {
                    let dir = self.files.local().join("screenshot");
                    let emit = self.emit.clone();
                    self.worker.run(move || {
                        let items = pilune_platform::snap::list_history(&dir, 48);
                        emit(Event::Snap(core_snap::SnapEvent::History(items)));
                    });
                }
            },
            Effect::RevealFile(path) => self.aside("shelf", move || shelf::reveal(&path)),
            Effect::FetchLyrics(key) => self.src.lyrics.fetch(key),
            Effect::FetchArtwork(key) => {
                let cover = self.app.current_cover().cloned();
                let queue = self.queue.clone();
                self.src.artwork.fetch_with_still(key, Some((cover, pilune_ui::load_cover)), move |key| {
                    queue.push(Item::ArtLoading(key));
                });
            }
            Effect::KeepAwake(on) => system::keep_awake(on),
            Effect::Sys(what) => {
                let emit = self.emit.clone();
                self.aside("system", move || {
                    let result = system::run(what).inspect_err(diagnostics::record);
                    if result.is_err() && what == pilune_core::msg::Sys::Sleep {
                        emit(Event::SleepFailed);
                    }
                    result
                });
            }
            Effect::SetVolume(v) => status::set_volume(v),
            Effect::TrayClick(id, click, at) => {
                if let Some(tray) = &self.src.tray {
                    let at = if at.w == 0 && at.h == 0 {
                        self.tray_rect(self.pop_on.unwrap_or(0), id)
                    } else {
                        at
                    };
                    if click == TrayClick::Right {
                        let now = now();
                        self.tray_right = Some((now, MenuWatch::new(now)));
                    }
                    tray.click(id, click, at);
                }
            }
            Effect::KillTray(id) => {
                if let Some(tray) = &self.src.tray {
                    tray.kill(id);
                }
            }
            Effect::AppMedia(id, key) => self.src.media.press_app(id, key),
            Effect::Media(key) => self.src.media.press(key),
            Effect::Seek(at) => self.src.media.seek(at),
            Effect::CopyText(text) => {
                let copied = desktop::copy_secret(self.host, &text);
                (self.emit)(Event::Copied(text, copied.is_ok()));
                if let Err(e) = copied {
                    self.files.log("clipboard", &e.to_string());
                }
            }
            Effect::WifiKey => {
                let emit = self.emit.clone();
                let wifi = self.app.control.wifi.as_ref();
                let adapter = wifi.and_then(|w| w.adapter);
                let name = wifi.and_then(|w| w.name.clone());
                worker::aside(move || emit(Event::WifiKey(control::wifi::key(adapter, name.as_deref()))));
            }
            Effect::Copy(text) => self.try_to("clipboard", desktop::copy(self.host, &text)),
            Effect::OpenAgent(thread) => {
                if let Some(t3) = &self.src.t3 {
                    t3.open(&thread);
                }
            }
            Effect::InvokeNotice(n,index,values) => self.src.notices.invoke(*n,index,values),
            Effect::OpenNotice(id) => self.src.notices.open(id),
            Effect::CloseNotice(id) => self.src.notices.close(id),
            Effect::RefreshQuota(why) => self.src.quotas.refresh(why),
            Effect::WatchDetail(tab) => self.src.machine.watch(tab),
            Effect::Procs(ask) => match ask {
                procs::Ask::Watch(on) => self.src.procs.watch(on),
                procs::Ask::Kill { pid, start } => self.src.procs.kill(pid, start),
                procs::Ask::Eco { pid, start, on } => self.src.procs.eco(pid, start, on),
                procs::Ask::FileLock { seq, path } => self.src.procs.file_lock(seq, path),
            },
            Effect::TaskMgr(ask) => match ask {
                taskmgr::Ask::Watch(mode) => self.src.taskmgr.watch(mode),
                taskmgr::Ask::Inspect { seq, pid, start, path } => {
                    self.src.taskmgr.inspect(seq, pid, start, path);
                }
                taskmgr::Ask::CopyCmdline { pid, start } => self.src.taskmgr.copy_cmdline(pid, start),
                taskmgr::Ask::Kill(targets) => self.src.taskmgr.kill(targets),
                taskmgr::Ask::Eco { pid, start, on } => self.src.taskmgr.eco(pid, start, on),
                taskmgr::Ask::Priority { pid, start, priority } => {
                    self.src.taskmgr.priority(pid, start, priority);
                }
                taskmgr::Ask::Minimize => {
                    if let Some(win) = &self.taskmgr {
                        win.minimize();
                    }
                }
                taskmgr::Ask::FocusSearch => {
                    if let Some(win) = &self.taskmgr {
                        self.taskmgr_ui.borrow_mut().search_focused = true;
                        win.focus();
                    }
                }
                taskmgr::Ask::LoadHistory => self.src.taskmgr.load_history(),
                taskmgr::Ask::ClearHistory => self.src.taskmgr.clear_history(),
                taskmgr::Ask::ResolveHost(ip) => self.src.taskmgr.resolve_host(ip),
                taskmgr::Ask::DeleteStartup(ids) => self.src.taskmgr.delete_startup(ids),
                taskmgr::Ask::LoadStartup => self.src.taskmgr.load_startup(),
                taskmgr::Ask::ToggleStartup { id, enable } => {
                    self.src.taskmgr.toggle_startup(id, enable);
                }
            },
            Effect::Clean(zones) => {
                let c = self.app.config.ram.clone();
                let emit = self.emit.clone();
                let helper = self.src.admin.as_ref().map(|c| c.handle());
                self.worker.slow(move || clean::clean(&zones, &c.excluded, helper.as_ref(), emit));
            }
            Effect::Chime => status::chime(),
            Effect::Save(saved) => self.files.save(&saved),
            Effect::EditConfig(edit) => {
                self.files.edit(&edit);
                self.src.apps.pinned(&self.app.config.apps.meta_ids());
            }
            Effect::OpenConfig => self.perform(Effect::OpenFile(self.files.config_path().to_string_lossy().into())),
            Effect::OpenLicenses => {
                let path = self.files.local().join("licenses.txt");
                self.aside("licenses", move || {
                    sync_license(&path)?;
                    desktop::open_file(&path);
                    Ok::<_, std::io::Error>(())
                });
            }
            Effect::ShowTaskbar => self.toggle_taskbar(),
            Effect::SetAutostart(on) => {
                let (emit, log) = (self.emit.clone(), self.files.logger());
                self.worker.run(move || {
                    if let Err(e) = autostart::set(on) {
                        log("autostart", &e.to_string());
                    }
                    emit(Event::Autostart(autostart::enabled()));
                });
            }
            Effect::CheckUpdate => self.src.update.check(),
            // Bộ cài tự dừng Pilune, nên hỏi về lệnh đang chạy trước.
            Effect::InstallUpdate => if self.terminal_quit() {
                self.src.update.install();
            },
            // SAFETY: Kết thúc vòng lặp của chính luồng này.
            Effect::Quit => if self.terminal_quit() {
                // SAFETY: Dừng vòng lặp trên luồng của shell.
                unsafe { PostQuitMessage(0) }
            },
        }
    }

    /// Việc mở app có thể đứng chờ rất lâu, ví dụ tới khi người dùng trả lời hộp thoại xin quyền, nên không làm trên
    /// luồng giao diện.
    fn aside<E: std::fmt::Display>(&self, what: &'static str, job: impl FnOnce() -> Result<(), E> + Send + 'static) {
        let log = self.files.logger();
        worker::aside(move || {
            if let Err(e) = job() {
                log(what, &e.to_string());
            }
        });
    }

    fn try_to<E: std::fmt::Display>(&self, what: &str, result: Result<(), E>) {
        if let Err(e) = result {
            self.files.log(what, &e.to_string());
        }
    }

    fn toggle_taskbar(&mut self) {
        if self.src.hidden.take().is_none() && self.opt.take_over {
            let screens: Vec<Screen> = self.monitors.iter().map(|m| m.screen.clone()).collect();
            let c = &self.app.config;
            match Hidden::start(&with_bar(&screens, c), &frames::reserved(c), self.emit.clone()) {
                Ok(h) => self.src.hidden = Some(h),
                Err(reason) => (self.emit)(Event::TaskbarBusy(reason)),
            }
        }
        self.app.taskbar_shown = self.src.hidden.is_none();
        self.sync_quiet_windows();
        if self.opt.take_over {
            let hidden = self.src.hidden.is_some();
            if let Some(client) = &self.src.admin { client.update(keys_want(&self.app.config, hidden)); }
            self.src.keys = None;
            self.src.keys = hot_keys(&self.queue, &self.app.config, hidden, &self.ui_health)
                .map_err(|e| self.files.log("keys", &e.to_string()))
                .ok();
        }
    }

    fn sync_quiet_windows(&mut self) {
        let want =
            !self.opt.check && self.app.config.ram.quiet_windows && self.src.hidden.is_some();
        match (want, self.src.quiet.is_some()) {
            (true, false) => {
                let path = platform_procs::quiet_state_path(self.files.local());
                self.src.quiet = Some(QuietWindows::start(path));
            }
            (false, true) => {
                self.src.quiet = None;
            }
            _ => {}
        }
    }

    /// Đóng các cửa sổ. Cửa sổ của app chạy bằng quyền quản trị thì nhờ `pilune-clean`, không đóng được thì báo.
    fn close_windows(&self, windows: &[WindowId]) {
        let admin: Vec<_> = windows.iter().filter_map(|&w| Some((w, apps::close(w)?))).collect();
        if admin.is_empty() {
            return;
        }
        let helper = self.src.admin.as_ref().map(|c| c.handle());
        let emit = self.emit.clone();
        self.worker.slow(move || {
            if let Some(why) = clean::close_windows(&admin, helper.as_ref()) {
                emit(Event::Say(why.into()));
            }
        });
    }

    fn timer(&self, id: usize, after: Option<u32>) {
        // SAFETY: Hẹn giờ thuộc cửa sổ `host` của luồng này. Đặt lại cùng số thì thay cho lần trước.
        unsafe {
            match after {
                Some(ms) if matches!(id, TIMER_ART_IDLE | TIMER_TASKMGR_VIS) && ms >= 1_000 => {
                    SetCoalescableTimer(Some(self.host), id, ms, None, 100);
                }
                Some(ms) => {
                    SetTimer(Some(self.host), id, ms, None);
                }
                None => {
                    let _ = KillTimer(Some(self.host), id);
                }
            }
        }
    }

    fn on_timer(&mut self, id: usize) {
        let _cost = match id {
            TIMER_WAVE => None, // wave_tick đã tính riêng
            TIMER_TERM => Some(crate::ram::cost("timer-terminal")),
            TIMER_FS_EDGE => Some(crate::ram::cost("edge")),
            TIMER_TRAY => Some(crate::ram::cost("tray-menu")),
            TIMER_HOP => Some(crate::ram::cost("caret")),
            _ => Some(crate::ram::cost("timer-shell")),
        };
        match id {
            TIMER_WAKE => {
                self.timer(TIMER_WAKE, None);
                self.queue.push(Item::Msg(Msg::Event(Event::Wake)));
            }
            TIMER_TERM => self.term_tick(),
            // KillTimer không rút tin đã xếp hàng. Đừng mở lại bộ đo vừa trả.
            TIMER_WAVE if self.wave_on => self.wave_tick(),
            // Thẻ đã thu xong thì ẩn cửa sổ, 15 giây sau mặt vẽ của nó được bỏ.
            TIMER_POP if self.pop.settled() => {
                self.timer(TIMER_POP, None);
                self.pop.visible(false);
                self.pop_on = None;
            }
            TIMER_CHECK => self.check_step(),
            TIMER_FS_EDGE => self.fs_edge_tick(),
            TIMER_TRAY => self.tray_menu_tick(),
            TIMER_HOP => self.hop_tick(),
            TIMER_TASKMGR_VIS => self.taskmgr_vis_tick(),
            TIMER_ART_IDLE => {
                let at = now();
                if self.art_idle.expired(at) {
                    self.drop_art_player();
                } else if let Some(end) = self.art_idle.deadline {
                    // Tin hẹn cũ có thể đã nằm trong hàng đợi khi đổi album.
                    self.timer(TIMER_ART_IDLE, Some((end - at) as u32));
                }
            }
            TIMER_SWITCH => self.render_switch(),
            TIMER_DISPLAY => {
                self.timer(TIMER_DISPLAY, None);
                self.queue.push(Item::DisplaySettled);
            }
            _ => {}
        }
    }

    fn check_step(&mut self) {
        let Some(check) = &mut self.check else { return };
        let windows: Vec<HWND> = self.monitors.iter().flat_map(|m| [m.bar.hwnd(), m.pill.hwnd()]).collect();
        let Some((action, wait)) = check.next(&self.app, &windows, self.pop_frames.len()) else {
            return self.perform(Effect::Quit);
        };
        if let Some(action) = action {
            self.queue.push(Item::Msg(Msg::Do(0, action)));
        }
        self.timer(TIMER_CHECK, Some(wait));
    }
}

/// Sau lệnh chuyển từ bảng Alt+Tab phủ game: `None` là còn chờ đích nhận tiêu điểm, `Some(true)` là vẫn giữ đường
/// trả về game. Đích đã đóng hay từ chối thì hết giờ trả về game, không để bảng ẩn đi mà không ai giữ phím.
fn switch_settled(reopened: bool, held: bool, waited: Duration) -> Option<bool> {
    if !reopened && held && waited < Duration::from_millis(800) {
        return None;
    }
    Some(reopened || held)
}

#[test]
fn switch_falls_back_to_game_when_target_refuses_focus() {
    let ms = Duration::from_millis;
    assert_eq!(switch_settled(false, true, ms(16)), None);
    assert_eq!(switch_settled(false, false, ms(16)), Some(false), "đích đã lên trước");
    assert_eq!(switch_settled(false, true, ms(800)), Some(true), "đích không nhận, trả về game");
    assert_eq!(switch_settled(true, true, ms(16)), Some(true), "bảng mở lại vẫn giữ đường về");
}

fn raise_pill(i: MonitorId, want: Option<Role>, had: Option<Role>) -> bool {
    want == Some(Role::Pill(i)) && want != had
}

fn open_switch(win: &Win<Action>, exclusive: bool, focus: impl FnOnce(&Win<Action>)) {
    if show(win, true) && exclusive {
        win.takes_keys(true);
        focus(win);
    }
}

#[test]
fn game_focus_on_private_desktop() {
    use pilune_core::data::{AppEntry, AppWindow};
    use windows::Win32::System::StationsAndDesktops::{CreateDesktopW, SetThreadDesktop};
    use windows::Win32::UI::{Input::KeyboardAndMouse::{GetFocus, SetFocus}, WindowsAndMessaging::WM_SETFOCUS};
    // SAFETY: Chỉ gắn luồng thử vào desktop riêng, không chuyển desktop nhập liệu.
    unsafe {
        let desk = CreateDesktopW(w!("PiluneThuChuyenGame"), None, None, Default::default(), 0x1ff, None).unwrap();
        SetThreadDesktop(desk).unwrap();
    }
    let ui = Ui::new().unwrap();
    let count = Rc::new(std::cell::Cell::new(0));
    let window = |keys| {
        let win: Win<Action> = Win::new(&ui, keys, |_| {}).unwrap();
        let counter = count.clone();
        win.raw_input(move |msg, _, _| {
            if msg == WM_SETFOCUS { counter.set(counter.get() + 1); }
            false
        });
        win
    };
    let (game, dest, panel) = (window(true), window(true), window(false));
    // Không dùng Win::focus vì bản liên kết ngoài crate UI còn gửi tin chuột.
    let focus = |win: &Win<Action>| {
        // SAFETY: Ba cửa sổ nhỏ cùng luồng thử, chỉ đổi tiêu điểm nội bộ.
        unsafe { let _ = SetFocus(Some(win.hwnd())); }
    };
    game.visible(true);
    dest.visible(true);
    let run = |old: bool, exclusive: bool, held: bool, end: Hot| {
        let mut app = App::new(Default::default(), Default::default());
        let list = [&game, &dest].into_iter().enumerate().map(|(i, w)| AppEntry {
            id: i.to_string(), name: String::new(), icon: None,
            windows: vec![AppWindow {
                id: w.hwnd().0 as isize, title: String::new(), monitor: 0, minimized: false,
                active: i == 0, attention: false, used: 2 - i as u64,
            }],
        }).collect();
        app.on(0, Msg::Event(Event::Apps(list)));
        app.on(1, Msg::Event(Event::Fullscreen(0, true)));
        focus(&game);
        count.set(0);
        if end == Hot::Win {
            app.on(2, Msg::Do(0, Action::Hot(Hot::Win)));
            assert_eq!(start_first(app.open.as_ref(), None), Some(0));
            show(&panel, true);
            focus(&panel);
            app.on(200, Msg::Do(0, Action::Hot(Hot::Win)));
            assert!(app.open.is_none());
            focus(&game);
        } else {
            app.on(2, Msg::Do(0, Action::Hot(Hot::Switch { back: false })));
            if held { app.on(150, Msg::Event(Event::Wake)); }
            // Mô phỏng bản cũ đặt trễ 0 và lấy tiêu điểm với mọi cửa sổ kín màn hình.
            if old || app.visible_switch().is_some() {
                open_switch(&panel, old || exclusive, focus);
            }
            assert_eq!(panel.is_visible(), old || held);
            let fx = app.on(if held { 180 } else { 40 }, Msg::Do(0, Action::Hot(end)));
            if old { panel.visible(false); }
            if end == Hot::Commit {
                assert!(fx.contains(&Effect::Activate(dest.hwnd().0 as isize)));
                focus(&dest);
            } else if old || exclusive {
                focus(&game);
            }
        }
        panel.takes_keys(false);
        panel.visible(false);
        // SAFETY: Chỉ đọc tiêu điểm trên luồng thử.
        assert_eq!(unsafe { GetFocus() }, if end == Hot::Commit { dest.hwnd() } else { game.hwnd() });
        count.get()
    };
    for (held, end, borderless, exclusive) in [
        (true, Hot::Commit, 1, 2), (false, Hot::Commit, 1, 1),
        (true, Hot::Cancel, 0, 2), (true, Hot::Win, 2, 2),
    ] {
        let before = run(true, false, held, end);
        let after = [run(false, false, held, end), run(false, true, held, end)];
        eprintln!("Giữ {held}, {end:?}, cũ {before}, không viền và độc quyền {after:?}");
        assert!(before >= 2);
        assert_eq!(after, [borderless, exclusive]);
    }
}

fn start_first(open: Option<&Open>, typing: Option<Role>) -> Option<MonitorId> {
    let open = open?;
    (matches!(open.place, Place::Start) && typing != Some(Role::Pill(open.monitor)))
        .then_some(open.monitor)
}

#[test]
fn admin_raise_only_on_panel_entry() {
    assert!(raise_pill(0, Some(Role::Pill(0)), None));
    assert!(!raise_pill(0, Some(Role::Pill(0)), Some(Role::Pill(0))));
    assert!(!raise_pill(1, Some(Role::Pill(0)), None));
}

#[test]
fn start_commit_latency_on_private_desktop() {
    use windows::Win32::System::StationsAndDesktops::{CreateDesktopW, SetThreadDesktop};
    use windows::Win32::UI::WindowsAndMessaging::{DispatchMessageW, MSG, PM_REMOVE, PeekMessageW};
    // SAFETY: Desktop thử không bao giờ được nối với màn hình nhập liệu.
    unsafe {
        let desk = CreateDesktopW(w!("PiluneThuChoStart"), None, None, Default::default(), 0x1ff, None).unwrap();
        SetThreadDesktop(desk).unwrap();
    }
    let ui = Ui::new().unwrap();
    let pill = Win::new(&ui, false, |_| {}).unwrap();
    pill.compact_overlay(true);
    let mut app = App::new(Default::default(), Default::default());
    app.on(1, Msg::Event(Event::Fullscreen(0, true)));
    app.on(2, Msg::Do(0, Action::Hot(Hot::Win)));
    let mut times = [Vec::new(), Vec::new()];
    let mut waits = Vec::new();
    for i in 0..42 {
        let wait = i % 2;
        let start = Instant::now();
        pill.set(frames::pill(&Cx::new(&app, 0, ui.ink()), 1920.0));
        let built = Instant::now();
        if wait == 1 {
            let (tx, rx) = std::sync::mpsc::channel();
            if !pill.first_frame_ready(move || { let _ = tx.send(()); }) {
                while rx.try_recv().is_err() {
                    assert!(built.elapsed() < Duration::from_secs(2));
                    // SAFETY: Chỉ bơm tin trên luồng thử. Không gửi phím hay tin chuột.
                    unsafe {
                        let mut msg = MSG::default();
                        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                            DispatchMessageW(&msg);
                        }
                    }
                    std::thread::yield_now();
                }
                assert!(pill.first_frame_ready(|| {}));
            }
            if i > 1 { waits.push(built.elapsed()); }
        }
        assert!(show(&pill, true));
        if i > 1 { times[wait].push(start.elapsed()); }
        pill.visible(false);
        pill.set(Vec::new());
    }
    for (name, samples) in ["trước", "sau", "chờ"].into_iter().zip(times.iter_mut().chain([&mut waits])) {
        samples.sort();
        eprintln!("Start {name}, p50 {:?}, p95 {:?}", samples[9], samples[18]);
    }
}

#[test]
fn v38_start_focus_on_private_desktop() {
    use windows::Win32::System::StationsAndDesktops::{CreateDesktopW, SetThreadDesktop};
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetFocus, SetFocus};
    // Không gọi Win::focus từ crate phụ vì bản ngoài cfg(test) còn gửi tin chuột.
    let focus = |win: &Win<Action>| {
        // SAFETY: Hai cửa sổ đều do luồng thử tạo trên desktop ẩn.
        unsafe {
            let _ = SetForegroundWindow(win.hwnd());
            let _ = SetFocus(Some(win.hwnd()));
        }
    };
    // SAFETY: Luồng thử chưa tạo cửa sổ, không chuyển desktop đang dùng.
    unsafe {
        let desk = CreateDesktopW(windows::core::w!("PiluneThuStart38"), None, None, Default::default(), 0x1ff, None).unwrap();
        SetThreadDesktop(desk).unwrap();
    }
    let ui = Ui::new().unwrap();
    let pill = Win::new(&ui, true, |_| {}).unwrap();
    let other: Win<Action> = Win::new(&ui, true, |_| {}).unwrap();
    let mut samples = Vec::new();
    let mut foreground = 0;
    let mut early = 0;
    for i in 0..21 {
        let mut app = App::new(Default::default(), Default::default());
        other.visible(true);
        focus(&other);
        let mon = i % 2;
        let start = std::time::Instant::now();
        app.on(1, Msg::Do(mon, Action::Hot(Hot::Win)));
        let first = start_first(app.open.as_ref(), None);
        let draw_bars = || {
            for m in 0..2 {
                let cx = Cx::new(&app, m, ui.ink());
                std::hint::black_box(frames::bar(&cx, 1920.0));
                if m != mon {
                    std::hint::black_box(frames::pill(&cx, 1920.0));
                }
            }
        };
        if first != Some(mon) { draw_bars(); } else { early += 1; }
        pill.set(frames::pill(&Cx::new(&app, mon, ui.ink()), 1920.0));
        show(&pill, true);
        pill.takes_keys(true);
        focus(&pill);
        // SAFETY: Chỉ đọc tiêu điểm và cửa sổ tiền cảnh trên desktop thử.
        unsafe {
            assert_eq!(GetFocus(), pill.hwnd());
            foreground += usize::from(GetForegroundWindow() == pill.hwnd());
        }
        if i > 0 { samples.push(start.elapsed()); }
        if first == Some(mon) { draw_bars(); }
        pill.visible(false);
    }
    samples.sort();
    eprintln!("Hot::Win p50 {:?}, p95 {:?}, tiền cảnh {foreground}/21", samples[9], samples[18]);
    assert_eq!(early, 21);
}

/// Hiện hay ẩn. Cửa sổ vừa hiện phải tự lên trên các cửa sổ luôn-ở-trên khác.
/// Trả về `true` khi cửa sổ vừa chuyển từ ẩn sang hiện.
fn show(win: &Win<Action>, on: bool) -> bool {
    let shown = on && !win.is_visible();
    win.visible(on);
    if shown {
        raise(win);
    }
    shown
}

fn raise(win: &Win<Action>) {
    // SAFETY: Các lớp phủ đã có WS_EX_TOPMOST từ lúc tạo. Chỉ đưa lên đầu nhóm một lần.
    unsafe {
        let _ = SetWindowPos(win.hwnd(), Some(HWND_TOP), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

fn host_window() -> windows::core::Result<HWND> {
    // SAFETY: Lớp cửa sổ và tên là chuỗi tĩnh, hàm xử lý sống hết tiến trình.
    unsafe {
        let instance = GetModuleHandleW(None)?.into();
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(host_proc),
            hInstance: instance,
            lpszClassName: w!("PiluneShell"),
            ..Default::default()
        };
        RegisterClassExW(&class);
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("PiluneShell"),
            w!(""),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance),
            None,
        )
    }
}

unsafe extern "system" fn host_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        // Tắt máy hay đăng xuất thì Windows dừng Pilune ngay, không kịp chạy phần dọn thường lệ.
        WM_ENDSESSION if wp.0 != 0 => {
            pilune_platform::banners::restore();
            LRESULT(0)
        }
        WM_QUEUE | WM_TIMER | WM_UI_PING | WM_SETTINGCHANGE | WM_POWERBROADCAST => {
            SHELL.with(|shell| {
                // Một lời gọi Windows bên trong có thể chạy vòng tin riêng. Tin còn trong hàng đợi, lượt đang chạy lấy tiếp.
                if let Ok(mut shell) = shell.try_borrow_mut()
                    && let Some(shell) = shell.as_mut()
                {
                    shell.ui_health.pong();
                    if msg == WM_TIMER {
                        shell.on_timer(wp.0);
                    } else if msg == WM_SETTINGCHANGE || msg == WM_POWERBROADCAST {
                        if msg == WM_POWERBROADCAST {
                            if wp.0 == PBT_APMSUSPEND as usize {
                                shell.src.taskmgr.on_suspend();
                            } else if wp.0 == PBT_APMRESUMEAUTOMATIC as usize {
                                shell.src.taskmgr.on_resume();
                            }
                        }
                        shell.queue.push(Item::GlassCheck);
                    } else if msg == WM_QUEUE {
                        shell.pump();
                    }
                }
            });
            LRESULT(0)
        }
        // SAFETY: Tin khác giao lại cho Windows.
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

/// Xử lý phím điều hướng, giữ Ctrl đóng băng danh sách, kéo thanh cuộn ảo và trạng thái thu nhỏ/dời cửa sổ
/// cho Trình quản lý tác vụ mà không sửa `crates/ui`.
fn taskmgr_raw_input(queue: &Arc<Queue>, ui: &Rc<RefCell<TaskMgrUi>>, msg: u32, wp: usize, lp: isize) -> bool {
    let push = |what: taskmgr::Do| queue.push(Item::Msg(Msg::Do(0, Action::TaskMgr(what))));
    match msg {
        WM_SIZE => {
            if wp == SIZE_MINIMIZED as usize {
                push(taskmgr::Do::SetPaused(true));
            } else {
                push(taskmgr::Do::SetPaused(false));
            }
            false
        }
        WM_EXITSIZEMOVE => {
            let hwnd = ui.borrow().hwnd;
            // SAFETY: `hwnd` là cửa sổ Trình quản lý tác vụ thuộc luồng hiện tại.
            let iconic = unsafe { IsIconic(hwnd).as_bool() };
            if !iconic {
                let mut r = windows::Win32::Foundation::RECT::default();
                // SAFETY: `r` là vùng ghi hợp lệ cho `GetWindowRect`.
                if unsafe { GetWindowRect(hwnd, &mut r) }.is_ok() {
                    push(taskmgr::Do::WindowMoved(r.left, r.top));
                }
            }
            false
        }
        WM_ACTIVATE => {
            if (wp & 0xffff) == WA_INACTIVE as usize {
                ui.borrow_mut().dragging_scroll = false;
                push(taskmgr::Do::SetFreeze(false));
            }
            false
        }
        WM_KEYUP => {
            if wp == usize::from(VK_CONTROL.0) {
                push(taskmgr::Do::SetFreeze(false));
            }
            false
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            if wp == usize::from(VK_CONTROL.0) {
                push(taskmgr::Do::SetFreeze(true));
                return false;
            }
            if wp == usize::from(VK_ESCAPE.0) {
                ui.borrow_mut().search_focused = false;
                return false;
            }
            // SAFETY: Đọc trạng thái Ctrl và Shift ngay trong WM_KEYDOWN.
            let (ctrl, shift) = unsafe {
                (GetAsyncKeyState(i32::from(VK_CONTROL.0)) < 0, GetAsyncKeyState(i32::from(VK_SHIFT.0)) < 0)
            };
            if ctrl && wp == usize::from(VK_F.0) {
                ui.borrow_mut().search_focused = true;
                queue.push(Item::TaskMgrFocusSearch);
                return true;
            }
            let (on_proc, has_overlay, search_focused, max_scroll) = {
                let st = ui.borrow();
                (st.on_processes, st.has_overlay, st.search_focused, st.max_scroll)
            };
            if !on_proc || has_overlay {
                return false;
            }
            if wp == usize::from(VK_UP.0) {
                push(taskmgr::Do::MoveCursor { delta: -1, shift });
                return true;
            }
            if wp == usize::from(VK_DOWN.0) {
                push(taskmgr::Do::MoveCursor { delta: 1, shift });
                return true;
            }
            if wp == usize::from(VK_PRIOR.0) {
                push(taskmgr::Do::ScrollSteps(4));
                return true;
            }
            if wp == usize::from(VK_NEXT.0) {
                push(taskmgr::Do::ScrollSteps(-4));
                return true;
            }
            if search_focused {
                if wp == usize::from(VK_RETURN.0) {
                    ui.borrow_mut().search_focused = false;
                    push(taskmgr::Do::ToggleDetail);
                    return true;
                }
                return false;
            }
            match wp {
                v if v == usize::from(VK_LEFT.0) => {
                    push(taskmgr::Do::ExpandActive(false));
                    true
                }
                v if v == usize::from(VK_RIGHT.0) => {
                    push(taskmgr::Do::ExpandActive(true));
                    true
                }
                v if v == usize::from(VK_HOME.0) => {
                    push(taskmgr::Do::ScrollTo(0.0));
                    true
                }
                v if v == usize::from(VK_END.0) => {
                    push(taskmgr::Do::ScrollTo(max_scroll));
                    true
                }
                v if v == usize::from(VK_RETURN.0) => {
                    push(taskmgr::Do::ToggleDetail);
                    true
                }
                v if v == usize::from(VK_DELETE.0) => {
                    push(taskmgr::Do::KillSelected);
                    true
                }
                _ => false,
            }
        }
        WM_LBUTTONDOWN => {
            let x = (lp & 0xffff) as i16 as f32;
            let y = ((lp >> 16) & 0xffff) as i16 as f32;
            let mut st = ui.borrow_mut();
            let scale = st.scale.max(0.5);
            let (lx, ly) = (x / scale, y / scale);
            let in_search = st.search_rect.is_some_and(|r| {
                lx >= r.x - 24.0 && lx <= r.x + r.w + 32.0 && ly >= r.y - 6.0 && ly <= r.y + r.h + 6.0
            });
            st.search_focused = in_search;
            if let Some(sb) = st.scrollbar
                && st.max_scroll > 0.0
                && lx >= sb.x - 4.0
                && lx <= sb.x + sb.w + 4.0
                && ly >= sb.y
                && ly <= sb.y + sb.h
            {
                st.dragging_scroll = true;
                let ratio = ((ly - sb.y) / sb.h.max(1.0)).clamp(0.0, 1.0);
                let target = ratio * st.max_scroll;
                let hwnd = st.hwnd;
                drop(st);
                // SAFETY: Giữ chuột trong lúc kéo thanh cuộn trên chính cửa sổ này.
                unsafe { SetCapture(hwnd) };
                push(taskmgr::Do::ScrollTo(target));
                return true;
            }
            false
        }
        WM_MOUSEMOVE => {
            let st = ui.borrow();
            if !st.dragging_scroll {
                return false;
            }
            let Some(sb) = st.scrollbar else { return false };
            let y = ((lp >> 16) & 0xffff) as i16 as f32 / st.scale.max(0.5);
            let ratio = ((y - sb.y) / sb.h.max(1.0)).clamp(0.0, 1.0);
            let target = ratio * st.max_scroll;
            drop(st);
            push(taskmgr::Do::ScrollTo(target));
            true
        }
        WM_LBUTTONUP | WM_CAPTURECHANGED => {
            let mut st = ui.borrow_mut();
            if !st.dragging_scroll {
                return false;
            }
            st.dragging_scroll = false;
            drop(st);
            if msg == WM_LBUTTONUP {
                // SAFETY: Nhả chuột sau khi kết thúc kéo thanh cuộn.
                let _ = unsafe { ReleaseCapture() };
                return true;
            }
            false
        }
        _ => false,
    }
}

fn screens_changed(app: &mut App, new_ids: &[Option<usize>], effects: &mut Vec<Effect>, at: Ms) {
    use pilune_core::msg::Set;
    effects.extend(app.on(at, Msg::Do(0, Action::Hot(Hot::Cancel))));
    effects.extend(app.on(at, Msg::Do(0, Action::Dismiss)));
    // Cả lệnh đã xếp hàng trong lượt này vẫn dùng chỉ số của danh sách cũ.
    let remap = |id: &mut MonitorId| {
        let Some(&Some(new)) = new_ids.get(*id) else { return false };
        *id = new;
        true
    };
    app.control.rate_checks.retain_mut(|r| remap(&mut r.monitor));
    effects.retain_mut(|fx| match fx {
        Effect::Set(Set::Rate(id, _) | Set::KeepRate(id)) => remap(id),
        _ => true,
    });
    if let Some(displays) = &mut app.control.displays {
        displays.list.retain_mut(|d| remap(&mut d.monitor));
        displays.list.sort_by_key(|d| d.monitor);
    }
}

// Chỉ áp dụng cho Sample và Wake. Không đoán nguồn của Wake: nếu trùng
// hạn khác (kể cả giây đồng hồ, hover và tự ẩn), dùng đường dựng đầy đủ.
struct QuietBatch {
    media: bool,
    waiting: bool,
    /// Pill đang rộng theo lời. Đổi thì cả thanh phải xếp lại.
    wide: bool,
    deadlines: [Option<Ms>; 2],
}

impl QuietBatch {
    fn idle(app: &App) -> bool {
        app.open.is_none() && app.settings.is_none() && app.taskmgr.is_none() && app.switch.is_none()
            && app.sorting.is_none() && app.app_sorting.is_none() && app.dock.is_none() && !app.away
            && matches!(app.pill, Pill::Date | Pill::Media(_))
    }

    fn begin(app: &App) -> Option<Self> {
        Self::idle(app).then(|| Self {
            media: matches!(app.pill, Pill::Media(_)),
            waiting: app.waiting,
            wide: app.lyric_for_width().is_some(),
            deadlines: app.wake_deadlines(app.now),
        })
    }

    fn lyric_only(self, app: &App, effects: &[Effect]) -> Option<bool> {
        let [lyric, other] = self.deadlines;
        if !Self::idle(app) || self.media != matches!(app.pill, Pill::Media(_)) || self.waiting != app.waiting
            || self.wide != app.lyric_for_width().is_some()
            || other.is_some_and(|at| at <= app.now) || effects.iter().any(|e| !matches!(e, Effect::Wake(_)))
        {
            return None;
        }
        Some(lyric.is_some_and(|at| at <= app.now))
    }
}

// Khi thanh chỉ hiện icon, tiêu đề mới vẫn vào App để mở thẻ sau này.
// So sánh cả danh sách sau khi App đã áp dụng ghim, nhóm và icon tùy chỉnh.
struct TitleBatch(QuietBatch, Vec<pilune_core::data::AppEntry>);

impl TitleBatch {
    fn begin(app: &App) -> Option<Self> {
        if app.focus.is_some() { return None; }
        QuietBatch::begin(app).map(|quiet| Self(quiet, app.apps.clone()))
    }

    fn dirty(mut self, app: &App, effects: &[Effect]) -> bool {
        if self.0.lyric_only(app, effects) != Some(false) { return true; }
        for (old, new) in self.1.iter_mut().zip(&app.apps) {
            for (a, b) in old.windows.iter_mut().zip(&new.windows) {
                a.title.clone_from(&b.title);
            }
        }
        self.1 != app.apps
    }
}

#[test]
fn title_batch_keeps_icon_and_attention_changes() {
    use pilune_core::data::{Bitmap, Pic};
    let icon = Pic(Arc::new(Bitmap { w: 1, h: 1, px: vec![255; 4] }));
    let mut app = pilune_core::sample::app(&|_| icon.clone());
    app.on(0, Msg::Event(Event::Media(None)));
    let mut renders = 0;
    for i in 0..100 {
        let old = TitleBatch::begin(&app).unwrap();
        let entry = app.apps.iter_mut().find(|a| !a.windows.is_empty()).unwrap();
        entry.windows[0].title = i.to_string();
        if i == 40 { entry.icon = None; }
        if i == 80 { entry.windows[0].attention ^= true; }
        renders += usize::from(old.dirty(&app, &[]));
    }
    assert_eq!(renders, 2);
}

// Win đã cập nhật lớp phủ ngay khi nhận WM_MOUSEMOVE. Core chỉ cần biết có giữ
// thứ tự dòng ở lần lấy mẫu sau hay không. Giữ nguyên thứ tự khi có tin khác xen vào.
fn coalesce_table_hover(items: &mut Vec<Item>) -> bool {
    if !items.iter().all(|item| matches!(item, Item::Msg(Msg::Do(_, Action::TaskMgr(taskmgr::Do::HoverTable(_)))))) {
        return false;
    }
    if items.len() > 1 {
        items.drain(..items.len() - 1);
    }
    !items.is_empty()
}

#[test]
fn table_hover_keeps_last_state_and_preserves_mixed_batches() {
    let hover = |on| Item::Msg(Msg::Do(0, Action::TaskMgr(taskmgr::Do::HoverTable(on))));
    let mut items = vec![hover(true), hover(true), hover(false)];
    assert!(coalesce_table_hover(&mut items));
    assert!(matches!(items.as_slice(), [Item::Msg(Msg::Do(_, Action::TaskMgr(taskmgr::Do::HoverTable(false))))]));
    let mut mixed = vec![hover(true), Item::Msg(Msg::Event(Event::Wake)), hover(false)];
    assert!(!coalesce_table_hover(&mut mixed));
    assert_eq!(mixed.len(), 3);
}

fn sample_dirty(app: &App, old: pilune_core::data::Sample, visible: bool) -> bool {
    use pilune_core::msg::Tab;
    // Thẻ có đồ thị, còn bảng và Cài đặt có thể hiện cả số ngoài thanh.
    if app.open.is_some() || app.settings.is_some() || app.sorting.is_some() {
        return true;
    }
    if !visible || app.side_of("machine").is_none() {
        return false;
    }
    let new = app.sample;
    old.gpu.is_some() != new.gpu.is_some()
        || app.bar_parts("machine").into_iter().any(|(part, shown)| {
            shown && match part {
                settings::Part::Machine(Tab::Gpu) => old.gpu != new.gpu,
                settings::Part::Machine(Tab::Ram) => old.ram.percent().min(100) != new.ram.percent().min(100),
                _ => old.cpu != new.cpu,
            }
        })
}

// Khi đóng bảng chỉ icon ghim và mũi tên khay xuất hiện trên thanh.
type TrayAgentFace = (Vec<pilune_core::data::TrayIcon>, bool, Pill, bool, Option<u64>);

fn tray_agent_face(app: &App) -> TrayAgentFace {
    (app.tray_pinned.clone(), app.tray_hidden.is_empty(), app.pill.clone(), app.waiting, app.terminal_alert)
}

fn tray_agent_dirty(app: &App, (pins, empty, pill, waiting, alert): TrayAgentFace) -> bool {
    app.open.is_some() || app.settings.is_some() || app.sorting.is_some()
        || pins != app.tray_pinned || empty != app.tray_hidden.is_empty() || pill != app.pill
        || waiting != app.waiting || alert != app.terminal_alert
}

#[test]
fn perf_terminal_alert() {
    let mut app = App::new(Config::default(), Default::default());
    let old = tray_agent_face(&app);
    app.terminal_alert = Some(7);
    assert!(tray_agent_dirty(&app, old));
}

#[test]
fn perf_minute() {
    use pilune_core::{data::{Bitmap, Pic}, lyrics, msg::Card, sample};
    use windows::{Win32::System::StationsAndDesktops::{CreateDesktopW, SetThreadDesktop}, core::HSTRING};
    let name = HSTRING::from(format!("PiluneMinute{}", std::process::id()));
    // SAFETY: Luồng thử chưa có HWND, desktop riêng tồn tại tới khi tiến trình thoát.
    unsafe {
        let desk = CreateDesktopW(&name, None, None, Default::default(), 0x1ff, None).unwrap();
        SetThreadDesktop(desk).unwrap();
    }
    let ui = Ui::new().unwrap();
    let wins = [(); 3].map(|_| Win::new(&ui, false, |_| {}).unwrap());
    let mut prev = [(); 3].map(|_| Vec::new());
    let mut app = sample::app(&|_| Pic(Arc::new(Bitmap { w: 1, h: 1, px: vec![255; 4] })));
    let mut tray = app.tray_hidden.clone();
    let mut agents = app.agents.clone().unwrap();
    let key = lyrics::track_key(app.media.as_ref().unwrap()).unwrap();
    let start = app.now;
    let mut totals = [[0; 5]; 6];
    let mut skipped = [0; 6];
    for sec in 1..=60 {
        let mut sample = app.sample;
        sample.cpu = (sec % 40) as u8;
        sample.ram.used += 1024;
        tray[0].tip = sec.to_string();
        let mut events = vec![(1, Msg::Event(Event::Tray(tray.clone())))];
        if sec % 2 == 0 {
            events.insert(0, (0, Msg::Event(Event::Sample(sample))));
        }
        if sec % 5 == 0 {
            agents[0].title = sec.to_string();
            events.push((2, Msg::Event(Event::Agents(Some(agents.clone())))));
        }
        if sec == 1 {
            events.push((3, Msg::Event(Event::Lyrics(key.clone(), Some(lyrics::parse_lrc("[00:01]A\n[00:12]B"))))));
        }
        if sec == 60 {
            let mut clock = app.clock;
            clock.unix += 60;
            clock.minute += 1;
            events.push((4, Msg::Event(Event::Clock(clock))));
        }
        if sec == 55 {
            events.push((5, Msg::Do(0, Action::Open(Place::Card(Card::Tray)))));
        }
        for (kind, msg) in events {
            let old = app.sample;
            let tray_before = matches!(kind, 1 | 2).then(|| tray_agent_face(&app));
            let effects = app.on(start + sec * 1000, msg);
            let skip = effects.is_empty() && tray_before.is_some_and(|face| !tray_agent_dirty(&app, face));
            if kind == 0 && effects.is_empty() && !sample_dirty(&app, old, true) {
                continue;
            }
            if skip {
                // Dựng đối chứng trong bài thử để phát hiện bỏ sót thay đổi.
                skipped[kind] += 1;
                let cx = Cx::new(&app, 0, ui.ink());
                assert!(prev[0] == frames::bar(&cx, 1920.).0);
                assert!(prev[1] == frames::pill(&cx, 1920.));
                continue;
            }
            let row = &mut totals[kind];
            row[0] += 1;
            let cx = Cx::new(&app, 0, ui.ink());
            let pop = app.open.as_ref().and_then(|o| frames::pop(&cx, &o.place, 1920., RectF::default()));
            for (i, next) in [frames::bar(&cx, 1920.).0, frames::pill(&cx, 1920.), pop.into_iter().collect()].into_iter().enumerate() {
                row[i + 1] += usize::from(i != 2 || app.open.is_some());
                if prev[i] != next {
                    wins[i].set(next.clone());
                    prev[i] = next;
                    row[4] += 1;
                }
            }
        }
    }
    eprintln!("render/bar/pill/pop/set {totals:?} skipped {skipped:?}");
    assert_eq!(totals[1][3], 5);
    assert!(totals[1][0] < 10);
    assert!(totals[2][0] < 3);
}

#[test]
fn perf_sample() {
    let mut app = App::new(Config::default(), Default::default());
    app.config.bar.left.push("machine".into());
    app.config.machine.show = vec!["cpu".into()];
    let mut frames = 0;
    for i in 1..=30 {
        let old = app.sample;
        let mut next = old;
        next.ram.cached = i;
        app.on(i, Msg::Event(Event::Sample(next)));
        frames += usize::from(sample_dirty(&app, old, true));
    }
    assert_eq!(frames, 0);
    assert_eq!(app.sample.ram.cached, 30);
    let old = app.sample;
    app.sample.cpu = 12;
    assert!(sample_dirty(&app, old, true));
    assert!(!sample_dirty(&app, old, false));
    app.config.machine.show = vec!["ram".into()];
    assert!(!sample_dirty(&app, old, true));
    app.sample.ram.total = 100;
    app.sample.ram.used = 91;
    assert!(sample_dirty(&app, old, true));
    app.config.machine.show = vec!["gpu".into()];
    let old = app.sample;
    app.sample.gpu = Some(0);
    assert!(sample_dirty(&app, old, true));
}

fn layout_bar(tucked: bool, busy: bool, cached: bool) -> bool {
    !tucked || busy || !cached
}

#[test]
fn perf_hidden() {
    assert_eq!((0..30).filter(|_| layout_bar(true, false, true)).count(), 0);
    assert!(layout_bar(true, true, true));
    assert!(layout_bar(false, false, true));
    assert!(layout_bar(true, false, false));
}

fn bar_asleep(away: bool, open: bool, any_visible: bool) -> bool {
    away || (!open && !any_visible)
}

#[test]
fn sleep_only_when_all_bars_covered_or_away() {
    assert!(bar_asleep(true, true, true));
    assert!(bar_asleep(false, false, false));
    assert!(!bar_asleep(false, true, false));
    assert!(!bar_asleep(false, false, true));
}

#[cfg(all(test, feature = "measure"))]
#[path = "timings.rs"]
mod timings;

fn wave_heights(wave: [f32; 4]) -> [(Key, f32); 4] {
    std::array::from_fn(|i| (Key::at("wave", i), view::pill::wave_height(wave[i])))
}

fn wave_levels(step: usize, peak: f32) -> [f32; 4] {
    const SHAPE: [f32; 7] = [0.55, 1.0, 0.7, 0.9, 0.45, 0.8, 0.6];
    let level = peak.clamp(0.0, 1.0).sqrt();
    std::array::from_fn(|i| {
        let k = SHAPE[(step * 3 + i * 2) % SHAPE.len()];
        // Làm tròn theo pixel của cột cao 14 px, để lúc im tiếng thì không có gì phải vẽ lại.
        ((0.15 + 0.85 * level * k) * 14.0).round() / 14.0
    })
}

/// App vẫn giữ banner của Windows khi Pilune nhận phần báo tin, `None` là để Windows tự lo.
fn own_banners(c: &Config, check: bool, took_over: bool) -> Option<Vec<String>> {
    (c.pill.hide_banners && !check && took_over).then(|| c.pill.ignored_apps.clone())
}

fn wave_visible(app: &App, i: MonitorId, bar: bool) -> bool {
    matches!(&app.pill, Pill::Media(m) if m.playing)
        && !app.config.pill.side_music
        && !app.away
        && !app.reduced_motion
        && bar
        && !app.pill_tucked(i)
        && app.terminal_alert.is_none()
        && !app.open.as_ref().is_some_and(|o| {
            o.monitor == i && matches!(o.place, Place::Start | Place::Chat | Place::Panel(_))
        })
}

#[cfg(test)]
#[path = "wake_measure.rs"]
mod wake_measure;

fn check_visibility(page: taskmgr::Page, minimized: bool, away: bool) -> bool {
    !away && !minimized && !matches!(page, taskmgr::Page::History | taskmgr::Page::Startup)
}

#[test]
fn perf_visibility() {
    use taskmgr::Page::*;
    for (page, mini) in [(History, false), (Startup, false), (Processes, true)] {
        assert_eq!((0..60).filter(|_| check_visibility(page, mini, false)).count(), 0);
    }
    assert!(check_visibility(Processes, false, false));
    assert!(!check_visibility(Processes, false, true));
}

#[derive(Default)]
struct GlassBatch(bool);

impl GlassBatch {
    fn request(&mut self) -> bool {
        !std::mem::replace(&mut self.0, true)
    }
}

#[test]
fn rate_follows_device() {
    use pilune_core::msg::Set;
    let mut app = App::new(Config::default(), Default::default());
    app.control.rate_checks.push(pilune_core::control::RateCheck { monitor: 0, until: 15000, old: 60 });
    let mut effects = vec![Effect::Set(Set::KeepRate(1)), Effect::Set(Set::Rate(0, 120))];
    screens_changed(&mut app, &[Some(1), Some(0)], &mut effects, 100);
    assert_eq!(app.control.rate_checks[0].monitor, 1);
    assert_eq!(effects[0], Effect::Set(Set::KeepRate(0)));
    assert_eq!(effects[1], Effect::Set(Set::Rate(1, 120)));
    let fx = app.on(15000, Msg::Event(Event::Wake));
    assert!(fx.contains(&Effect::Set(Set::Rate(1, 60))));
    assert!(!fx.contains(&Effect::Set(Set::Rate(0, 60))));
}

#[test]
fn unplug_cancels_switch() {
    let mut app = App::new(Config::default(), Default::default());
    app.switch = Some(pilune_core::switch::Switch {
        monitor: 1, hover: None, show_at: 0, windows: vec![1, 2], picked: 1, filter: String::new(),
    });
    screens_changed(&mut app, &[Some(0), None], &mut Vec::new(), 100);
    assert!(app.switch.is_none());
    let fx = app.on(101, Msg::Do(0, Action::Hot(Hot::Commit)));
    assert!(!fx.iter().any(|e| matches!(e, Effect::Activate(_))));
}

#[test]
fn set_glass_blur_updates_ui_and_clears_frame_cache() {
    use pilune_core::look::Material;
    let ui = Ui::new().expect("Ui::new");
    let mut cfg = Config::default();
    cfg.appearance.material = Material::FrostedGlass;
    cfg.appearance.glass = true;
    cfg.appearance.glass_blur = 60;
    apply_look_ui(&ui, &cfg);

    let mut app = App::new(cfg, Default::default());
    let mut cached_frames = 3usize;

    // Bấm đổi thanh Độ mờ: core sửa thẳng `app.config.appearance.glass_opacity` trước khi ghi file.
    let _ = app.on(
        100,
        Msg::Do(0, Action::Settings(settings::Do::SetGlass { blur: Some(10), opacity: None, tint: None })),
    );
    assert_eq!(app.config.appearance.glass_blur, 10);

    // Sau đợt xử lý tin, Ui phải nhận sigma mới và xoá bộ nhớ đệm khung.
    let changed = sync_glass_blur_after_batch(&ui, &app.config, || cached_frames = 0);
    assert!(changed, "đổi Độ mờ phải cập nhật Ui");
    assert_eq!(cached_frames, 0, "đổi Độ mờ phải xoá bộ nhớ đệm khung để vẽ lại lớp kính");
    assert!(
        !ui.set_glass_blur(glass_blur_sigma(&app.config)),
        "Ui phải đang giữ đúng sigma của mức 10"
    );

    // Khi Event::Config đọc lại từ đĩa với cùng mức 10 thì không xoá khung thừa.
    cached_frames = 3;
    let echoed = app.config.clone();
    let _ = app.on(120, Msg::Event(Event::Config(Box::new(echoed))));
    assert!(!sync_glass_blur_after_batch(&ui, &app.config, || cached_frames = 0));
    assert_eq!(cached_frames, 3);

    // Đặt lại mặc định (60) cũng phải cập nhật lại ngay.
    let _ = app.on(140, Msg::Do(0, Action::Settings(settings::Do::ResetGlass)));
    assert!(sync_glass_blur_after_batch(&ui, &app.config, || cached_frames = 0));
    assert_eq!(cached_frames, 0);
}

#[test]
fn perf_glass() {
    let mut batch = GlassBatch::default();
    assert_eq!((0..20).filter(|_| batch.request()).count(), 1);
}

#[cfg(test)]
mod chat_tests {
    use super::keys_want;
    #[test]
    fn shortcuts() {
        let mut c = pilune_core::config::Config::default();
        assert!(keys_want(&c, false).chat.is_none());
        c.chat.enabled = true;
        assert_eq!(keys_want(&c, false).chat, pilune_core::snap::parse_shortcut("Alt+C"));
        c.chat.shortcut.clear();
        assert!(keys_want(&c, false).chat.is_none());
    }
}

mod prompt;
