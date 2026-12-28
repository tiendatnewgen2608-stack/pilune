//! Các thẻ mở ra từ thanh, và menu chuột phải.

use pilune_core::{t, tf};
use pilune_core::color::{BAD, BLACK, Color, MUTED, TILE, TILE2, WARN, WHITE};
use pilune_core::data::{
    Amount, AppEntry, Cleaned, Clock, Detail, Gpu, Quota, QuotaKind, QuotaSource, QuotaState, QuotaWindow, Rect,
    Tokens, Tool, TopApp, TrayClick, TrayIcon, Unix, Zone,
};
use pilune_core::app::{BarItem, CleanState};
use pilune_core::fmt;
use pilune_core::msg::{Action, Card, Menu, Nav, Place, Sys, Tab, Verb};
use pilune_core::widget::Glyph;
use pilune_core::settings::{self, Part, Side};
use pilune_ui::layout;
use pilune_ui::node::{
    Align, Fill, Gesture, Key, Kind, Len, Live, Motion, Node, Shape, col, icon, pic, row, shape, space, stack, text, TextStyle,
};

use super::{Cx, digits, ellipsis, library, tool_badge};

/// Cụm trên thanh kết thúc ở 44 px, thẻ cách cụm 8 px và cách mép dưới màn hình 14 px.
const CARD_TOP: f32 = 52.0;
const EDGE: f32 = 14.0;
const HOVER: Color = WHITE.alpha(0.07);
const GB: f64 = (1u64 << 30) as f64;
const WEEK: Unix = 7 * 86_400;
const FIVE_HOURS: Unix = 5 * 3_600;

pub fn card(cx: &Cx, c: &Card) -> Node<Action> {
    match c {
        Card::Machine(Tab::Clean) => clean(cx),
        Card::Machine(tab) => machine(cx, *tab),
        Card::Quota => {
            let mut kids = vec![title(t!("Hạn mức AI", "AI usage")).pad(0.0, 0.0, 0.0, 12.0)];
            kids.extend(quotas(cx));
            sheet(cx, 380.0, [15.0, 13.0, 15.0, 15.0], kids)
        }
        Card::Tray => tray(cx),
        Card::Windows(id) => windows(cx, id),
        Card::Group(idx) => group_card(cx, *idx),
        Card::Control(page) => super::control(cx, *page),
        Card::Project => sheet(cx, 380.0, [15.0, 13.0, 15.0, 15.0], library::project(cx)),
        Card::GitHub => sheet(cx, 380.0, [15.0, 13.0, 15.0, 15.0], library::github(cx)),
        Card::Walls(tab) => sheet(cx, 380.0, [15.0, 13.0, 15.0, 15.0], library::walls(cx, *tab)),
        Card::Widget(id) => sheet(cx, 380.0, [15.0, 13.0, 15.0, 15.0], super::widget::card(cx, id)),
    }
}

/// Khung chung của thẻ. Cao hơn màn hình thì phần trong cuộn được.
fn sheet(cx: &Cx, w: f32, pad: [f32; 4], kids: Vec<Node<Action>>) -> Node<Action> {
    let screen = cx.app.monitors.get(cx.monitor).map_or(1080.0, |m| m.rect.h as f32 / m.scale);
    let room = screen - CARD_TOP - EDGE - pad[1] - pad[3];
    let mut body = col(kids);
    if layout(cx.ink, &body, w - pad[0] - pad[2], f32::INFINITY).rect.h > room {
        body = body.max_h(room).key(Key::of("card-scroll"), Motion::Slide).scroll();
    }
    col([body])
        .w(Len::Px(w))
        .pad(pad[0], pad[1], pad[2], pad[3])
        .fill(Fill::Down(vec![(0.0, cx.theme().top), (190.0, cx.theme().surface.bottom)]))
        .radius(22.0)
}

pub(super) fn title(s: &str) -> Node<Action> {
    ellipsis(s, 13.0, 600).color(MUTED)
}

pub(super) fn heading(s: impl Into<String>) -> Node<Action> {
    row([text(s, 13.0, 600).color(MUTED)]).pad(0.0, 16.0, 0.0, 7.0)
}

pub(super) fn note(s: impl Into<String>) -> Node<Action> {
    text(s, 13.0, 500).color(MUTED)
}

pub(super) fn blank(w: Len, h: f32) -> Node<Action> {
    Node::new(Kind::Space).w(w).h(Len::Px(h))
}

pub(super) fn meter(cx: &Cx, value: f32, key: Key, w: Len) -> Node<Action> {
    shape(Shape::Bar { value, color: cx.theme().accent, track: WHITE.alpha(0.12) }, w, Len::Px(6.0))
        .key(key, Motion::Value)
}

fn page_motion(cx: &Cx) -> Motion {
    if cx.app.back { Motion::PageBack } else { Motion::PageForward }
}

/// Số thập phân kiểu Việt Nam, bỏ ",0".
fn decimal(v: f64) -> String {
    let s = format!("{v:.1}");
    s.strip_suffix(".0").map_or_else(|| s.replace('.', t!(",", ".")), str::to_string)
}

fn gigabytes(bytes: u64) -> String {
    format!("{:.1}", bytes as f64 / GB).replace('.', t!(",", "."))
}

// ---- Máy tính ----

fn machine(cx: &Cx, tab: Tab) -> Node<Action> {
    let body = match tab {
        Tab::Cpu => cpu(cx),
        Tab::Gpu => gpu(cx),
        Tab::Procs => super::procs::body(cx),
        _ => ram(cx),
    };
    sheet(
        cx,
        380.0,
        [15.0, 13.0, 15.0, 15.0],
        vec![
            title(t!("Máy tính", "PC")).pad(0.0, 0.0, 0.0, 12.0),
            tiles(cx, tab),
            body.key(Key::at("pc", tab as u8), page_motion(cx)),
        ],
    )
}

fn tiles(cx: &Cx, open: Tab) -> Node<Action> {
    const H: f32 = 83.25;
    let s = cx.app.sample;
    let degrees = |t: Option<u8>| t.map(|t| format!("{t}°")).unwrap_or_default();
    let (mut cpu_temp, mut gpu_temp) = (None, None);
    match &cx.app.detail {
        Some(Detail::Cpu { temp, .. }) => cpu_temp = *temp,
        Some(Detail::Gpu { gpus, .. }) => gpu_temp = gpus.iter().filter_map(|g| g.temp).max(),
        _ => {}
    }
    let mut metrics = vec![(Tab::Cpu, "CPU", s.cpu, degrees(cpu_temp), &cx.app.cpu_history)];
    if let Some(g) = s.gpu {
        metrics.push((Tab::Gpu, "GPU", g, degrees(gpu_temp), &cx.app.gpu_history));
    }
    metrics.push((Tab::Ram, "RAM", s.ram.percent(), format!("{} GB", gigabytes(s.ram.used)), &cx.app.ram_history));

    let total = metrics.len() + 1;
    let gap = if total >= 4 { 6.0 } else { 8.0 };
    let pad_x = if total >= 4 { 8.0 } else { 11.0 };
    let extra_sz = if total >= 4 { 11.5 } else { 13.0 };
    let w = (350.0 - gap * (total as f32 - 1.0)) / total as f32;
    let at = if open == Tab::Procs {
        metrics.len() as f32
    } else {
        metrics.iter().position(|t| t.0 == open).unwrap_or(0) as f32
    };
    let marker = blank(Len::Px(w), H)
        .bg(WHITE.alpha(0.12))
        .radius(15.0)
        .key(Key::of("pc-on"), Motion::Stretch);

    let mut tiles: Vec<Node<Action>> = metrics
        .into_iter()
        .map(|(tab, name, percent, extra, history)| {
            // CPU và GPU thường thấp: kéo trục theo đỉnh gần đây để còn thấy nhịp lên xuống.
            let top = if tab == Tab::Ram {
                100.0
            } else {
                history.iter().copied().max().unwrap_or(0).max(14) as f32 * 1.1
            };
            col([
                row([text(name, 13.0, 600), space(), ellipsis(extra, extra_sz, 500)]).color(MUTED),
                row([digits(name, &format!("{percent}%"), 19.0, 600, WHITE)]).pad(0.0, 1.0, 0.0, 4.0),
                line(cx, history.iter().copied(), top, 20.0, false),
            ])
            .size(w, H)
            .pad(pad_x, 9.0, pad_x, 8.0)
            .bg(TILE2)
            .hover(HOVER)
            .radius(15.0)
            .key(Key::at("pc-tile", name), Motion::Slide)
            .button(name, Action::Open(Place::Card(Card::Machine(tab))))
        })
        .collect();

    let procs_mid = if cx.app.procs.loaded {
        row([digits("procs", &cx.app.procs.total_count.to_string(), 19.0, 600, WHITE)])
            .pad(0.0, 1.0, 0.0, 4.0)
    } else {
        row([icon("f-apps-list", 20.0).color(WHITE)]).pad(0.0, 4.0, 0.0, 5.0)
    };
    let procs_sub = if cx.app.procs.loaded { t!("đang chạy", "running") } else { t!("Xem", "View") };
    tiles.push(
        col([
            row([ellipsis(t!("Tiến trình", "Processes"), 12.5, 600)]).color(MUTED),
            procs_mid,
            row([text(procs_sub, 12.0, 500).color(MUTED)]),
        ])
        .size(w, H)
        .pad(pad_x, 9.0, pad_x, 8.0)
        .bg(TILE2)
        .hover(HOVER)
        .radius(15.0)
        .key(Key::at("pc-tile", "Tiến trình"), Motion::Slide)
        .button(t!("Tiến trình", "Processes"), Action::Open(Place::Card(Card::Machine(Tab::Procs)))),
    );

    stack([row([marker]).pad(at * (w + gap), 0.0, 0.0, 0.0), row(tiles).gap(gap)]).h(Len::Px(H))
}

/// Đường 60 giây gần nhất. Chưa đủ 60 giây thì đường nằm ở phía bên phải.
fn line(cx: &Cx, history: impl ExactSizeIterator<Item = u8>, top: f32, h: f32, filled: bool) -> Node<Action> {
    const POINTS: f32 = 29.0;
    let accent = cx.theme().accent;
    let have = (history.len().max(1) - 1) as f32;
    let points: Vec<f32> = history.map(|v| f32::from(v) / top).collect();
    let line = shape(
        Shape::Line { points, width: 2.0, color: accent, area: filled.then(|| accent.alpha(0.2)) },
        Len::Fill(have.clamp(0.01, POINTS)),
        Len::Px(h),
    );
    let line = if filled { line.radius(12.0) } else { line };
    if have >= POINTS {
        return row([line]);
    }
    row([blank(Len::Fill(POINTS - have), h), line])
}

fn cpu(cx: &Cx) -> Node<Action> {
    let (cores, mhz, top): (&[u8], u32, &[TopApp]) = match &cx.app.detail {
        Some(Detail::Cpu { cores, mhz, top, .. }) => (cores, *mhz, top),
        _ => (&[], 0, &[]),
    };
    let grid = [19.0, 38.0, 57.0].map(|y| {
        row([blank(Len::Fill(1.0), 1.0).bg(WHITE.alpha(0.07))]).pad(0.0, y, 0.0, 0.0).grow()
    });
    let mut plot = vec![blank(Len::Fill(1.0), 76.0).bg(WHITE.alpha(0.04)).radius(12.0)];
    plot.extend(grid);
    plot.push(line(cx, cx.app.cpu_history.iter().copied(), 100.0, 76.0, true).grow());

    let accent = cx.theme().accent;
    let round: f32 = if cores.len() > 32 { 2.0 } else { 4.0 };
    // Mức bận là lớp riêng nên trượt tới số mới, không nhảy.
    let bars = cores.iter().enumerate().map(|(i, &busy)| {
        let h = 34.0 * f32::from(busy.min(100)) / 100.0;
        let level = blank(Len::Fill(1.0), h).bg(accent).radius(round.min(h * 0.5)).key(Key::at("pc-core", i), Motion::Stretch);
        stack([
            blank(Len::Fill(1.0), 34.0).bg(WHITE.alpha(0.1)).radius(round),
            row([level]).pad(0.0, 34.0 - h, 0.0, 0.0).w(Len::Fill(1.0)),
        ])
        .w(Len::Fill(1.0))
        .h(Len::Px(34.0))
    });
    let threads = match (cores.len(), mhz) {
        (0, _) => t!("Từng luồng", "Per thread").to_string(),
        (n, 0) => tf!("{n} luồng", "{n} threads"),
        (n, mhz) => tf!("{n} luồng, {} GHz", "{n} threads, {} GHz", decimal(f64::from(mhz) / 1000.0)),
    };
    col([
        stack(plot).size(350.0, 76.0),
        row([text(t!("60 giây trước", "60 seconds ago"), 12.0, 500), space(), text(t!("bây giờ", "now"), 12.0, 500)])
            .color(MUTED)
            .pad(0.0, 5.0, 0.0, 0.0),
        heading(threads),
        row(bars.collect::<Vec<_>>())
            .h(Len::Px(34.0))
            .gap(if cores.len() > 16 { 2.0 } else { 4.0 })
            .key(Key::of("pc-cores"), Motion::Slide),
        heading(t!("Dùng nhiều nhất", "Top users")),
        busiest(cx, top, 4),
    ])
    .pad(0.0, 14.0, 0.0, 0.0)
}

/// Luôn đủ `n` dòng để thẻ không đổi chiều cao khi số liệu tới.
fn busiest(cx: &Cx, top: &[TopApp], n: usize) -> Node<Action> {
    let amount = |a: Amount| match a {
        Amount::Percent(p) => f64::from(p),
        Amount::Bytes(b) => b as f64,
    };
    let most = top.first().map_or(1.0, |t| amount(t.amount)).max(f64::MIN_POSITIVE);
    let rows = (0..n).map(|i| {
        let Some(app) = top.get(i) else {
            return blank(Len::Fill(1.0), 28.0);
        };
        let image = match &app.icon {
            Some(Glyph::Pic(p)) => pic(p, 19.0, 19.0),
            Some(g) => super::widget::glyph(cx, g, 19.0),
            None => blank(Len::Px(19.0), 19.0),
        };
        let value = match app.amount {
            Amount::Percent(p) => format!("{}%", decimal(f64::from(p))),
            Amount::Bytes(b) => fmt::bytes(b),
        };
        row([
            image,
            ellipsis(&app.name, 14.0, 500).grow(),
            text(value, 14.0, 600),
            meter(cx, (amount(app.amount) / most) as f32, Key::at("pc-top", i), Len::Px(56.0)),
        ])
        .h(Len::Px(28.0))
        .gap(10.0)
    });
    col(rows.collect::<Vec<_>>())
}

fn gpu(cx: &Cx) -> Node<Action> {
    let (gpus, top): (&[Gpu], &[TopApp]) = match &cx.app.detail {
        Some(Detail::Gpu { gpus, top }) => (gpus, top),
        _ => (&[], &[]),
    };
    let mut kids: Vec<Node<Action>> = if gpus.is_empty() {
        vec![blank(Len::Fill(1.0), 113.75).bg(TILE).radius(18.0)]
    } else {
        gpus.iter().enumerate().map(|(i, g)| gpu_box(cx, i, g)).collect()
    };
    let boxes = col(std::mem::take(&mut kids)).gap(10.0);
    col([boxes, heading(t!("Dùng nhiều nhất", "Top users")), busiest(cx, top, 3)]).pad(0.0, 10.0, 0.0, 0.0)
}

fn gpu_box(cx: &Cx, i: usize, g: &Gpu) -> Node<Action> {
    let monitors = &cx.app.monitors;
    let mut places: Vec<String> = g
        .monitors
        .iter()
        .map(|&m| {
            let name = match m {
                0 if monitors.len() < 2 => t!("Màn hình", "Display").to_string(),
                0 => t!("Màn chính", "Main display").to_string(),
                1 if monitors.len() == 2 => t!("Màn phụ", "Other display").to_string(),
                _ => tf!("Màn {}", "Display {}", m + 1),
            };
            monitors.get(m).map_or(name.clone(), |info| format!("{name}, {} Hz", info.hz))
        })
        .collect();
    if places.is_empty() {
        places.push(t!("Không nối màn hình", "No display connected").into());
    }
    let Some(busy) = g.percent else {
        return col([
            row([ellipsis(&g.name, 14.0, 600)]),
            note(tf!("{}, đang ngủ", "{}, asleep", places.join("; "))).pad(0.0, 2.0, 0.0, 0.0),
        ])
        .pad(13.0, 12.0, 13.0, 12.0)
        .bg(TILE)
        .radius(18.0);
    };
    let gauge = |name: &str, value: f32, label: String| {
        row([
            text(name, 13.0, 500).color(MUTED).w(Len::Px(50.0)),
            meter(cx, value, Key::at("gpu", format!("{i}/{name}")), Len::Fill(1.0)),
            text(label, 13.0, 600).w(Len::Px(72.0)).justify(Align::End),
        ])
        .h(Len::Px(23.0))
        .gap(10.0)
    };
    let mut kids = vec![
        row([
            ellipsis(&g.name, 14.0, 600).grow(),
            text(g.temp.map(|t| format!("{t}°")).unwrap_or_default(), 13.0, 600).color(MUTED),
        ]),
        note(places.join("; ")).pad(0.0, 2.0, 0.0, 8.0),
        gauge(t!("Xử lý", "Compute"), f32::from(busy) / 100.0, format!("{busy}%")),
    ];
    if g.mem_total > 0 {
        let part = |b: u64| decimal(b as f64 / GB);
        kids.push(gauge(
            t!("Bộ nhớ", "Memory"),
            g.mem_used as f32 / g.mem_total as f32,
            format!("{} / {} GB", part(g.mem_used), part(g.mem_total)),
        ));
    }
    col(kids).pad(13.0, 12.0, 13.0, 12.0).bg(TILE).radius(18.0)
}

fn ram(cx: &Cx) -> Node<Action> {
    let r = cx.app.sample.ram;
    let accent = cx.theme().accent;
    let on_black = |c: Color, a: f32| {
        let mix = |v: u8| (f32::from(v) * a) as u8;
        Color { r: mix(c.r), g: mix(c.g), b: mix(c.b), a: 1.0 }
    };
    let standby = on_black(accent, 0.4);
    let free = on_black(WHITE, 0.2);

    let segment = |bytes: u64, color: Color| {
        blank(Len::Fill((bytes as f32 / r.total.max(1) as f32).max(0.002)), 12.0).bg(color)
    };
    let legend = |name: &str, color: Color, value: String| {
        row([
            blank(Len::Px(8.0), 8.0).bg(color).radius(3.0),
            note(name),
            text(value, 13.0, 600),
        ])
        .gap(6.0)
    };
    // Phần để sẵn chỉ đo được khi tiến trình đo đã trả lời.
    let known = |b: u64| if r.cached == 0 { "…".to_string() } else { gigabytes(b) };

    let top: &[TopApp] = match &cx.app.detail {
        Some(Detail::Ram { top }) => top,
        _ => &[],
    };
    col([
        row([
            segment(r.used, accent),
            segment(r.cached, standby),
            segment(r.free, free),
        ])
        .size(350.0, 12.0)
        .gap(2.0)
        .radius(6.0)
        .key(Key::of("ram-parts"), Motion::Slide),
        row([
            legend(t!("Đang dùng", "In use"), accent, gigabytes(r.used)),
            legend(t!("Để sẵn", "Standby"), standby, known(r.cached)),
            legend(t!("Trống", "Free"), free, format!("{} GB", known(r.free))),
        ])
        .gap(15.0)
        .pad(0.0, 9.0, 0.0, 0.0),
        heading(t!("Dùng nhiều nhất", "Top users")),
        busiest(cx, top, 4),
        row([
            clean_button(cx, true).grow(),
            row([text(t!("Chọn vùng dọn", "Choose areas"), 14.0, 600), icon("f-chevron-right", 13.0).color(MUTED)])
                .h(Len::Px(36.0))
                .gap(6.0)
                .center()
                .bg(WHITE.alpha(0.12))
                .hover(HOVER)
                .radius(12.0)
                .button(t!("Chọn vùng dọn", "Choose areas"), Action::Open(Place::Card(Card::Machine(Tab::Clean))))
                .grow(),
        ])
        .gap(8.0)
        .pad(0.0, 14.0, 0.0, 0.0),
        note(last_clean(cx)).pad(0.0, 13.0, 0.0, 0.0),
    ])
    .pad(0.0, 15.0, 0.0, 0.0)
}

fn clean_button(cx: &Cx, short: bool) -> Node<Action> {
    let nothing = cx.app.config.ram.zones().is_empty();
    let label = match cx.app.cleaning {
        CleanState::Running => t!("Đang dọn", "Cleaning"),
        CleanState::JustDone => t!("Đã dọn xong", "Cleanup complete"),
        CleanState::Idle if short => t!("Dọn RAM", "Free up RAM"),
        CleanState::Idle => t!("Dọn ngay", "Clean now"),
    };
    let mut kids = vec![text(label, 14.0, 600)];
    if short {
        let name = if cx.app.cleaning == CleanState::JustDone { "f-checkmark" } else { "f-broom" };
        kids.insert(0, icon(name, 16.0));
    }
    let button = row(kids)
        .h(Len::Px(36.0))
        .gap(6.0)
        .center()
        .color(BLACK)
        .bg(cx.theme().accent)
        .radius(12.0)
        .key(Key::of("clean-go"), Motion::Slide);
    if nothing || cx.app.cleaning == CleanState::Running {
        return button.opacity(0.55);
    }
    button.hover(WHITE.alpha(0.15)).button(label, Action::Clean)
}

fn last_clean(cx: &Cx) -> String {
    let Some(Cleaned { at, freed, freed_after }) = cx.app.saved.cleaned else {
        return t!("Chưa dọn lần nào", "No cleanups yet").into();
    };
    let when = fmt::reset(&cx.app.clock, at);
    let Ok(freed @ 1..) = u64::try_from(freed) else {
        return tf!("Lần dọn lúc {when} không lấy lại được gì", "No memory freed at {when}");
    };
    // Hai số để so với nhau thì cùng đơn vị.
    let size = |b: u64| if freed as f64 >= GB { format!("{} GB", gigabytes(b)) } else { fmt::bytes(b) };
    let freed = size(freed);
    match freed_after {
        None => tf!("Lần dọn lúc {when} lấy lại {freed}", "Freed {freed} at {when}"),
        Some(left) => {
            let left = size(u64::try_from(left).unwrap_or(0));
            tf!("Lần dọn lúc {when} lấy lại {freed}, sau 60 giây còn {left}", "Freed {freed} at {when}, {left} after 60 s")
        }
    }
}

// ---- Chọn vùng dọn ----

/// Hai vùng có thể làm máy khựng nằm cuối danh sách.
pub(super) fn zones() -> [(Zone, &'static str, &'static str); 8] {
    [
        (Zone::AppMemory, t!("Bộ nhớ của app chạy nền", "Background app memory"), t!("Đẩy phần ít dùng ra ngoài", "Trim unused pages")),
        (Zone::FileCache, t!("Bộ đệm file của Windows", "Windows file cache"), t!("Nạp lại khi cần", "Reload as needed")),
        (Zone::PendingWrites, t!("File đang chờ ghi", "Pending writes"), t!("Ghi xuống ổ đĩa ngay", "Write to disk now")),
        (Zone::LowStandby, t!("Danh sách chờ, phần ít dùng", "Low-priority standby list"), t!("Windows cũng sẽ tự bỏ", "Windows also clears this")),
        (Zone::Registry, t!("Bộ đệm registry", "Registry cache"), ""),
        (Zone::Combine, t!("Gộp các trang trùng nhau", "Combine duplicate pages"), ""),
        (Zone::Standby, t!("Toàn bộ danh sách chờ", "Entire standby list"), t!("Có thể khựng khi mở lại app", "Apps may lag when reopened")),
        (Zone::Modified, t!("Danh sách đã sửa", "Modified list"), t!("Có thể khựng vì phải ghi đĩa", "Disk writes may cause lag")),
    ]
}

fn clean(cx: &Cx) -> Node<Action> {
    let accent = cx.theme().accent;
    let on = cx.app.config.ram.zones();
    let sizes = match &cx.app.detail {
        Some(Detail::Clean { sizes }) => *sizes,
        _ => [None; 8],
    };
    let mut kids = vec![
        row([
            row([icon("f-chevron-left", 16.0)])
                .size(28.0, 28.0)
                .center()
                .bg(WHITE.alpha(0.12))
                .hover(HOVER)
                .radius(14.0)
                .button(t!("Quay lại", "Back"), Action::Back),
            text(t!("Dọn RAM", "Free up RAM"), 16.0, 600),
        ])
        .gap(10.0)
        .pad(2.0, 2.0, 2.0, 12.0),
    ];
    kids.extend(zones().map(|(zone, name, about)| {
        let picked = on.contains(&zone);
        let mut check = row([]).size(22.0, 22.0).center().radius(7.0);
        check = if picked {
            Node { kind: Kind::Row(vec![icon("f-checkmark", 14.0).color(BLACK)]), ..check }.bg(accent)
        } else {
            check.bg(WHITE.alpha(0.14))
        };
        let mut words = vec![text(name, 14.0, 600)];
        if !about.is_empty() {
            words.push(text(about, 12.0, 500).color(if zone.may_stutter() { WARN } else { MUTED }));
        }
        let mut line = vec![check.key(Key::at("zone", zone as u8), Motion::Slide), col(words).grow()];
        if let Some(size) = sizes[zone as usize - 1] {
            line.push(note(fmt::bytes(size)));
        }
        row(line)
            .h(Len::Px(44.0))
            .gap(12.0)
            .pad(2.0, 0.0, 2.0, 0.0)
            .radius(10.0)
            .hover(HOVER)
            .button(name, Action::ZoneToggle(zone))
    }));

    let auto = cx.app.config.ram.auto;
    kids.push(
        row([
            row([
                col([
                    text(t!("Tự dọn khi RAM vượt 90%", "Auto-clean above 90% RAM"), 14.0, 600),
                    text(t!("Bỏ qua hai vùng có thể khựng", "Skip both areas that may cause lag"), 12.0, 500).color(MUTED),
                ])
                .grow(),
                switch(cx, "auto-clean", auto),
            ])
            .grow()
            .h(Len::Px(52.5))
            .pad(12.0, 0.0, 12.0, 0.0)
            .bg(TILE)
            .hover(HOVER)
            .radius(15.0)
            .button(t!("Tự dọn khi RAM vượt 90%", "Auto-clean above 90% RAM"), Action::AutoClean(!auto)),
        ])
        .pad(0.0, 10.0, 0.0, 14.0),
    );
    kids.push(clean_button(cx, false));
    kids.push(note(t!("Trừ vùng đầu tiên, các vùng khác cần quyền quản trị", "All but the first area need administrator rights")).pad(0.0, 13.0, 0.0, 0.0));
    let page = col(kids).key(Key::at("pc", Tab::Clean as u8), page_motion(cx));
    sheet(cx, 380.0, [15.0, 13.0, 15.0, 15.0], vec![page])
}

/// Công tắc. Núm trượt kiểu giãn rồi co.
pub(super) fn switch(cx: &Cx, name: &str, on: bool) -> Node<Action> {
    let track = blank(Len::Px(42.0), 25.0)
        .bg(if on { cx.theme().accent } else { WHITE.alpha(0.2) })
        .radius(13.0)
        .key(Key::at("switch", name), Motion::Stretch);
    let knob = blank(Len::Px(21.0), 21.0).bg(WHITE).radius(10.5).key(Key::at("knob", name), Motion::Stretch);
    stack([track, row([knob]).pad(if on { 19.0 } else { 2.0 }, 2.0, 0.0, 0.0)]).size(42.0, 25.0)
}

// ---- Hạn mức AI ----

pub(crate) fn tool_name(t: Tool) -> &'static str {
    match t {
        Tool::Claude => "Claude",
        Tool::Codex => "Codex",
        Tool::Antigravity => "Antigravity",
        Tool::OpenCode => "OpenCode",
        Tool::Other => t!("Công cụ khác", "Other tools"),
    }
}

/// Tên một phần của cụm để người dùng chọn hiện hay ẩn.
pub(crate) fn part_name(part: Part) -> &'static str {
    match part {
        Part::Machine(Tab::Gpu) => "GPU",
        Part::Machine(Tab::Ram) => "RAM",
        Part::Machine(_) => "CPU",
        Part::Quota(tool) => tool_name(tool),
    }
}

/// Các dòng hạn mức, dùng chung cho thẻ Hạn mức và trang Hạn mức trong bảng. Đã gồm khoảng cách, xếp dọc sát nhau.
pub fn quotas(cx: &Cx) -> Vec<Node<Action>> {
    let list = &cx.app.quotas;
    if list.is_empty() {
        let mut out = vec![note(t!("Chưa thấy công cụ AI nào trên máy", "No AI tools found"))];
        if let Some(tokens) = cx.app.coding.tokens {
            out.extend(token_block(cx, tokens));
        }
        return out;
    }
    let mut tools: Vec<Tool> = Vec::new();
    for q in list {
        if !tools.contains(&q.tool) {
            tools.push(q.tool);
        }
    }
    let mut out = Vec::new();
    for (i, tool) in tools.into_iter().enumerate() {
        let accounts: Vec<&Quota> = list.iter().filter(|q| q.tool == tool).collect();
        let block = match accounts.as_slice() {
            [one] => single(cx, one),
            many => several(cx, tool, many),
        };
        out.push(block.pad(0.0, if i == 0 { 0.0 } else { 19.0 }, 0.0, 0.0));
    }
    if let Some(tokens) = cx.app.coding.tokens {
        out.extend(token_block(cx, tokens));
    }
    out.push(note(quota_source(cx)).pad(0.0, 13.0, 0.0, 0.0));
    out
}

fn token_block(cx: &Cx, t: Tokens) -> [Node<Action>; 3] {
    let kv = |label: &str, value: String| {
        row([text(label, 14.0, 500).color(MUTED), space(), text(value, 14.0, 600)])
            .h(Len::Px(32.0))
            .gap(10.0)
    };
    [
        heading(token_heading(&cx.app.clock, t.from)),
        kv(t!("Đã dùng", "Used"), token_count(t.used)),
        kv(t!("Đọc từ bộ đệm", "Cached"), token_count(t.cached)),
    ]
}

pub(super) fn token_heading(c: &Clock, from: Unix) -> String {
    if from <= 0 || c.year == 0 {
        return t!("Token Claude hôm nay", "Claude tokens today").into();
    }
    let now_sec = i64::from(c.hour) * 3_600 + i64::from(c.minute) * 60 + c.unix.rem_euclid(60);
    let midnight = c.unix.saturating_sub(now_sec);
    let sec = from.saturating_sub(midnight).rem_euclid(86_400);
    let (hh, mm) = (sec / 3_600, (sec % 3_600) / 60);
    if hh == 0 && mm == 0 {
        t!("Token Claude hôm nay", "Claude tokens today").into()
    } else {
        tf!("Token Claude từ {hh}:{mm:02}", "Claude tokens since {hh}:{mm:02}")
    }
}

pub(super) fn token_count(n: u64) -> String {
    if n >= 999_950_000 {
        tf!("{} tỉ", "{}B", decimal(n as f64 / 1e9))
    } else if n >= 999_500 {
        tf!("{} triệu", "{}M", decimal(n as f64 / 1e6))
    } else if n >= 10_000 {
        tf!("{} nghìn", "{}K", (n + 500) / 1_000)
    } else if n >= 1_000 {
        tf!("{} nghìn", "{}K", decimal(n as f64 / 1e3))
    } else {
        n.to_string()
    }
}

fn quota_source(cx: &Cx) -> String {
    let fresh = || cx.app.quotas.iter().filter(|q| q.state == QuotaState::Ok);
    let Some(last) = fresh().map(|q| q.read_at).max() else {
        return t!("Chưa hỏi được công cụ nào", "No tools responding").into();
    };
    let at = fmt::reset(&cx.app.clock, last);
    if fresh().any(|q| fmt::reset(&cx.app.clock, q.read_at) != at) {
        return tf!("Số mới nhất lúc {at}", "Last update at {at}");
    }
    let mut names: Vec<&str> = Vec::new();
    for q in fresh() {
        let name = match (q.source, q.tool) {
            (QuotaSource::T3Code, _) => "T3 Code",
            (_, Tool::Claude) => "Claude Code",
            (_, tool) => tool_name(tool),
        };
        if !names.contains(&name) {
            names.push(name);
        }
    }
    let last = names.pop().unwrap_or_default();
    let who = if names.is_empty() { last.to_string() } else { tf!("{} và {last}", "{} and {last}", names.join(", ")) };
    tf!("{who} báo lúc {at}", "{who} reported at {at}")
}

fn window(q: &Quota, five: bool) -> Option<&QuotaWindow> {
    of_kind(q, if five { QuotaKind::FiveHours } else { QuotaKind::Week })
}

fn of_kind(q: &Quota, kind: QuotaKind) -> Option<&QuotaWindow> {
    q.windows.iter().find(|w| w.kind == kind)
}

/// Hạn mức riêng cho Claude và GPT trong Antigravity, trên một dòng.
fn claude_gpt(q: &Quota) -> Option<Node<Action>> {
    let used = two_windows(of_kind(q, QuotaKind::ClaudeGptFiveHours), of_kind(q, QuotaKind::ClaudeGptWeek));
    (!used.is_empty()).then(|| {
        row([
            text(t!("Claude và GPT", "Claude and GPT"), 13.0, 500).color(MUTED).grow(),
            text(used, 13.0, 500).color(MUTED),
        ])
        .h(Len::Px(20.0))
        .opacity(dim(q))
    })
}

/// Vì sao số này không phải số mới, hoặc không có số.
fn trouble(cx: &Cx, q: &Quota) -> Option<String> {
    let old = || tf!("số lúc {}", "as of {}", fmt::reset(&cx.app.clock, q.read_at));
    match (q.state, q.windows.is_empty()) {
        (QuotaState::NotSignedIn, _) => Some(t!("chưa đăng nhập", "signed out").into()),
        (QuotaState::Unreadable, true) => Some(t!("không đọc được", "unavailable").into()),
        (QuotaState::Unreadable, false) => Some(tf!("không đọc được, {}", "unavailable, {}", old())),
        (QuotaState::Stale, false) => Some(old()),
        (_, true) => Some(t!("chưa có số", "no data").into()),
        (QuotaState::Ok, false) => None,
    }
}

fn dim(q: &Quota) -> f32 {
    if q.state == QuotaState::Ok { 1.0 } else { 0.55 }
}

fn who(tool: Tool, plan: Option<&str>, right: Option<String>) -> Node<Action> {
    let mut kids = vec![tool_badge(tool, false), text(tool_name(tool), 16.0, 600)];
    if let Some(plan) = plan.filter(|p| !p.is_empty()) {
        kids.push(
            row([text(plan, 12.0, 600).color(WHITE.alpha(0.75))])
                .h(Len::Px(21.0))
                .pad(8.0, 0.0, 8.0, 0.0)
                .bg(WHITE.alpha(0.12))
                .radius(8.0),
        );
    }
    kids.push(space());
    if let Some(right) = right {
        kids.push(ellipsis(right, 14.0, 500).color(MUTED));
    }
    row(kids).h(Len::Px(27.0)).gap(9.0)
}

fn single(cx: &Cx, q: &Quota) -> Node<Action> {
    let plan = q.plan.as_deref();
    let trouble = trouble(cx, q);
    let now = cx.app.unix();
    let (Some(week), Some(five)) = (window(q, false), window(q, true)) else {
        let mut kids = vec![who(q.tool, plan, trouble.or_else(|| Some(brief(q))))];
        if q.state != QuotaState::NotSignedIn
            && let Some(week) = window(q, false)
            && let Some((rhythm, warn)) = week_rhythm(now, week)
        {
            kids.push(
                ellipsis(rhythm, 13.0, 500)
                    .color(if warn { WARN } else { MUTED })
                    .pad(3.0, 4.0, 0.0, 0.0)
                    .opacity(dim(q)),
            );
        }
        kids.extend(claude_gpt(q));
        return col(kids);
    };
    if q.state == QuotaState::NotSignedIn {
        return col([who(q.tool, plan, trouble)]);
    }
    let theme = cx.theme();
    let (used, used5) = (week.used.min(100), five.used.min(100));
    let left = 100 - used;
    let ring = |radius: f32, used: u8, color: Color, name: &str| {
        shape(
            Shape::Ring { radius, width: 8.0, value: f32::from(used) / 100.0, color, track: WHITE.alpha(0.18) },
            Len::Px(76.0),
            Len::Px(76.0),
        )
        .key(Key::at(name, q.tool as u8), Motion::Value)
    };
    let rings = stack([
        ring(33.5, used, theme.accent, "ai-week"),
        ring(22.8, used5, theme.accent_light, "ai-five"),
        col([
            text(left.to_string(), 16.0, 700),
            text(t!("còn", "left"), 10.0, 600).color(WHITE.alpha(0.62)),
        ])
        .align(Align::Center)
        .pad(0.0, 21.0, 0.0, 0.0)
        .w(Len::Px(76.0)),
    ])
    .size(76.0, 76.0);

    let line = |dot: Color, label: String, (right, warn): (String, bool), color: Color| {
        row([
            blank(Len::Px(7.0), 7.0).bg(dot).radius(3.5),
            text(label, 14.0, 600).color(color),
            space(),
            text(right, 13.0, 500).color(if warn { WARN } else { MUTED }),
        ])
        .gap(8.0)
    };
    let lines = col([
        line(theme.accent, tf!("Tuần {used}%", "Week {used}%"), (week_reset(cx, week), false), WHITE),
        line(theme.accent_light, tf!("5 giờ {used5}%", "5h {used5}%"), five_hours(now, five), WHITE),
        line(WHITE.alpha(0.22), tf!("Còn {left}%", "{left}% left"), week_pace(cx, week), MUTED),
    ])
    .gap(7.0)
    .grow();
    let mut kids = vec![
        who(q.tool, plan, trouble),
        row([rings, lines]).gap(17.0).pad(3.0, 12.0, 0.0, 0.0).opacity(dim(q)),
    ];
    if let Some((rhythm, warn)) = week_rhythm(now, week) {
        kids.push(
            ellipsis(rhythm, 13.0, 500)
                .color(if warn { WARN } else { MUTED })
                .pad(3.0, 8.0, 0.0, 0.0)
                .opacity(dim(q)),
        );
    }
    kids.extend(claude_gpt(q).map(|line| line.pad(3.0, 6.0, 0.0, 0.0).h(Len::Px(26.0))));
    col(kids)
}

fn week_reset(cx: &Cx, w: &QuotaWindow) -> String {
    w.resets_at.map_or_else(String::new, |at| tf!("làm mới {}", "resets {}", fmt::reset(&cx.app.clock, at)))
}

/// Mức dùng khi hết khoảng, nếu giữ nguyên tốc độ từ đầu khoảng tới giờ. `None` khi khoảng vừa bắt đầu.
fn projected(now: Unix, w: &QuotaWindow, length: Unix) -> Option<f64> {
    let passed = length - (w.resets_at? - now).clamp(0, length);
    (passed * 20 > length).then(|| f64::from(w.used) * length as f64 / passed as f64)
}

fn five_hours(now: Unix, w: &QuotaWindow) -> (String, bool) {
    let Some(at) = w.resets_at else {
        return (t!("chưa dùng", "unused").into(), false);
    };
    let reset = fmt::until(now, at);
    if w.used >= 100 {
        return (tf!("đã hết, làm mới sau {reset}", "limit reached, resets in {reset}"), true);
    }
    match projected(now, w, FIVE_HOURS) {
        Some(p) if p > 100.0 => {
            let passed = FIVE_HOURS - (at - now).clamp(0, FIVE_HOURS);
            let left = passed * i64::from(100 - w.used) / i64::from(w.used.max(1));
            (tf!("hết sau {}", "runs out in {}", fmt::until(0, left)), true)
        }
        _ => (tf!("làm mới sau {reset}", "resets in {reset}"), false),
    }
}

fn week_pace(cx: &Cx, w: &QuotaWindow) -> (String, bool) {
    let Some(at) = w.resets_at else {
        return (String::new(), false);
    };
    let reset = fmt::reset(&cx.app.clock, at);
    // Chỉ cần thứ: giờ làm mới đã ghi ở dòng đầu.
    let day = reset.split_once(' ').map_or(t!("hôm nay", "today"), |(_, day)| day);
    if w.used >= 100 {
        (tf!("hết tới {day}", "out until {day}"), true)
    } else if projected(cx.app.unix(), w, WEEK).is_some_and(|p| p > 100.0) {
        (tf!("có thể hết trước {day}", "may run out before {day}"), true)
    } else {
        (tf!("đủ dùng tới {day}", "enough until {day}"), false)
    }
}

/// Khoảng thời gian còn lại tới lúc hết hạn mức tuần, có cả ngày và giờ (ví dụ `"1 ngày 4 giờ"`).
fn fmt_pace_left(secs: i64) -> String {
    if secs <= 0 {
        return t!("0 phút", "0 min").into();
    }
    const DAY: i64 = 86_400;
    const HOUR: i64 = 3_600;
    if secs >= DAY {
        let total_hours = (secs + HOUR / 2) / HOUR;
        let days = total_hours / 24;
        let hours = total_hours % 24;
        if hours == 0 {
            tf!("{days} ngày", "{days}d")
        } else {
            tf!("{days} ngày {hours} giờ", "{days}d {hours}h")
        }
    } else {
        fmt::until(0, secs)
    }
}

/// Nhịp dùng hạn mức tuần: còn bao nhiêu % mỗi ngày, hoặc sẽ hết sau bao lâu nếu giữ nhịp hiện tại.
fn week_rhythm(now: Unix, w: &QuotaWindow) -> Option<(String, bool)> {
    let at = w.resets_at?;
    let remaining = at.saturating_sub(now);
    if w.used >= 100 || remaining <= 0 {
        return None;
    }
    if projected(now, w, WEEK).is_some_and(|p| p > 100.0) {
        let passed = WEEK - remaining.clamp(0, WEEK);
        let left_secs = passed * i64::from(100 - w.used) / i64::from(w.used.max(1));
        return Some((tf!("hết sau {} nếu giữ nhịp này", "runs out in {} at this rate", fmt_pace_left(left_secs)), true));
    }
    let left = 100 - w.used.min(100);
    let days = (remaining as f64 / 86_400.0).max(1.0);
    let per_day = (f64::from(left) / days).round() as u32;
    Some((tf!("còn khoảng {per_day}% mỗi ngày tới lúc đó", "about {per_day}% a day until then"), false))
}

/// Các khoảng của một tài khoản trên một dòng, ví dụ "5 giờ 82%, tuần 50%".
fn brief(q: &Quota) -> String {
    let s = two_windows(window(q, true), window(q, false));
    if s.is_empty()
        && let Some(w) = q.windows.first()
        && let QuotaKind::Other(name) = &w.kind
    {
        return format!("{name} {}%", w.used);
    }
    s
}

fn two_windows(five: Option<&QuotaWindow>, week: Option<&QuotaWindow>) -> String {
    match (five, week) {
        (Some(five), Some(week)) => tf!("5 giờ {}%, tuần {}%", "5h {}%, week {}%", five.used, week.used),
        (Some(five), None) => tf!("5 giờ {}%", "5h {}%", five.used),
        (None, Some(week)) => tf!("Tuần {}%", "Week {}%", week.used),
        (None, None) => String::new(),
    }
}

/// Một công cụ có nhiều tài khoản: mỗi tài khoản một dòng.
fn several(cx: &Cx, tool: Tool, accounts: &[&Quota]) -> Node<Action> {
    let theme = cx.theme();
    let mut kids = vec![who(tool, None, Some(tf!("{} tài khoản", "{} accounts", accounts.len()))).pad(0.0, 0.0, 0.0, 6.0)];
    for (i, q) in accounts.iter().enumerate() {
        let name = if q.account.is_empty() { tf!("Tài khoản {}", "Account {}", i + 1) } else { q.account.clone() };
        let ring = |radius, width, w: Option<&QuotaWindow>, color, name: &str| {
            shape(
                Shape::Ring {
                    radius,
                    width,
                    value: w.map_or(0.0, |w| f32::from(w.used.min(100)) / 100.0),
                    color,
                    track: WHITE.alpha(0.18),
                },
                Len::Px(18.0),
                Len::Px(18.0),
            )
            .key(Key::at(name, format!("{}/{i}", tool as u8)), Motion::Value)
        };
        let status = trouble(cx, q).unwrap_or_else(|| brief(q));
        kids.push(
            row([
                stack([
                    ring(7.6, 2.4, window(q, false), theme.accent_light, "ai-row-week"),
                    ring(3.9, 2.0, window(q, true), WHITE, "ai-row-five"),
                ])
                .size(18.0, 18.0),
                ellipsis(name, 14.0, 600).grow(),
                text(status, 13.0, 500).color(MUTED),
            ])
            .h(Len::Px(28.0))
            .gap(10.0)
            .pad(4.0, 0.0, 0.0, 0.0)
            .opacity(dim(q)),
        );
        // Thẳng lề với tên tài khoản ở dòng trên.
        kids.extend(claude_gpt(q).map(|line| line.pad(32.0, 0.0, 0.0, 0.0)));
    }
    col(kids)
}

// ---- Khay hệ thống ----

fn tray(cx: &Cx) -> Node<Action> {
    let hidden = &cx.app.tray_hidden;
    if hidden.is_empty() {
        return sheet(
            cx,
            236.0,
            [12.0, 24.0, 12.0, 24.0],
            vec![
                row([note(t!("Không có biểu tượng ẩn", "No hidden icons"))]).center(),
                row([text(t!("Kéo biểu tượng vào đây để ẩn", "Drag icons here to hide"), 12.0, 500).color(MUTED)]).center().pad(0.0, 5.0, 0.0, 0.0),
            ],
        )
        .on_nav(|k| Some(Action::TrayNav(k)))
        .accept(0, |id, _| Action::TrayDrop { id, pinned: false, before: None });
    }
    let rows = hidden.chunks(5).map(|line| row(line.iter().map(tray_cell).collect::<Vec<_>>()).gap(3.0));
    let grid = col(rows.collect::<Vec<_>>()).gap(3.0).align(Align::Start);
    let picked = cx.app.tray_picked.filter(|&i| i < hidden.len());
    let board = match picked {
        Some(i) => {
            let mark = blank(Len::Px(40.0), 40.0)
                .bg(WHITE.alpha(0.16))
                .radius(11.0)
                .key(Key::of("tray-picked"), Motion::Stretch);
            let at = row([mark]).pad((i % 5) as f32 * 43.0, (i / 5) as f32 * 43.0, 0.0, 0.0);
            stack([at, grid])
        }
        None => grid,
    };
    let over = cx.app.tray_over.and_then(|id| hidden.iter().find(|t| t.id == id));
    let about = over.or(picked.and_then(|i| hidden.get(i)));
    // Luôn chừa đủ hai dòng, để thẻ không đổi chiều cao khi chuột lướt qua các icon.
    let (words, color) = match about.map(|t| if t.tip.trim().is_empty() { t.app.trim() } else { t.tip.trim() }) {
        Some(tip) if !tip.is_empty() => (tip, WHITE),
        _ => (t!("Kéo lên thanh để luôn hiện", "Drag to the bar to keep visible"), MUTED),
    };
    let style = TextStyle { lines: 2, line: 1.3, ..TextStyle::new(12.0, 500) };
    let footer = Node::new(Kind::Text(words.replace('\r', ""), style)).color(color).max_w(212.0).center();
    sheet(
        cx,
        236.0,
        [12.0, 12.0, 12.0, 8.0],
        vec![
            board,
            row([footer]).h(Len::Px(38.0)).center().pad(0.0, 6.0, 0.0, 0.0),
        ],
    )
    .on_nav(|k| Some(Action::TrayNav(k)))
    // Thả icon của thanh vào chỗ trống trong thẻ thì icon thôi hiện trên thanh.
    .accept(0, |id, _| Action::TrayDrop { id, pinned: false, before: None })
}

fn tray_cell(t: &TrayIcon) -> Node<Action> {
    let none = Rect { x: 0, y: 0, w: 0, h: 0 };
    let click = |c| Action::TrayClick(t.id, c, none);
    row([super::tray_image(t, 20.0)])
        .size(40.0, 40.0)
        .center()
        .radius(11.0)
        .hover(WHITE.alpha(0.14))
        .key(super::tray_key(t.id), Motion::Slide)
        .button(&t.tip, click(TrayClick::Left))
        .on(Gesture::Right, click(TrayClick::Right))
        .on(Gesture::Middle, click(TrayClick::Middle))
        .on(Gesture::Double, click(TrayClick::Double))
        .on(Gesture::Enter, click(TrayClick::HoverIn))
        .on(Gesture::Leave, click(TrayClick::HoverOut))
        .carry(t.id)
        .accept(t.id, |id, slot| Action::TrayDrop { id, pinned: false, before: Some(slot) })
}

// ---- Cửa sổ của một app ----

fn windows(cx: &Cx, id: &str) -> Node<Action> {
    if id.is_empty() {
        let rows = super::bar::overflow(cx)
            .into_iter()
            .map(|item| match item {
                BarItem::App(app) => more_app(app),
                BarItem::Window(app, w) => row([ellipsis(&app.name, 14., 600), ellipsis(&w.title, 13., 500).grow()])
                    .gap(8.).h(Len::Px(40.)).button(&w.title, Action::WindowClick(w.id))
                    .on(Gesture::Middle, Action::WindowClose(w.id)),
                BarItem::Group { index, name, apps } => more_group(index, name, &apps),
            })
            .collect();
        return list_card(cx, t!("Ứng dụng khác", "More apps"), rows);
    }
    let Some(app) = cx.app.apps.iter().find(|a| a.id == id) else {
        return list_card(cx, t!("Đã đóng hết cửa sổ", "All windows closed"), vec![]);
    };
    // Đủ chỗ thì cho xem hình từng cửa sổ, nhiều quá thì chỉ còn danh sách tên, như taskbar của Windows.
    let screen = cx.app.monitors.get(cx.monitor).map_or(1920.0, |m| m.rect.w as f32 / m.scale);
    if app.windows.len() as f32 * (SHOT_W + 2.0 * SHOT_PAD) + 40.0 <= screen {
        return previews(cx, app);
    }
    list_card(cx, &app.name, window_rows(app))
}

fn window_rows(app: &AppEntry) -> Vec<Node<Action>> {
    app.windows
        .iter()
        .map(|w| {
            let name = if w.title.is_empty() { &app.name } else { &w.title };
            let mut line = row([
                ellipsis(name, 14.0, 600).grow(),
                row([icon("f-dismiss", 14.0).color(MUTED)])
                    .size(28.0, 28.0)
                    .center()
                    .radius(9.0)
                    .hover(WHITE.alpha(0.14))
                    .button(tf!("Đóng {name}", "Close {name}"), Action::WindowClose(w.id)),
            ])
            .h(Len::Px(40.0))
            .gap(10.0)
            .pad(10.0, 0.0, 6.0, 0.0)
            .radius(12.0)
            .hover(HOVER)
            .key(Key::at("window", w.id), Motion::Slide)
            .button(name, Action::WindowClick(w.id));
            if w.active {
                line = line.bg(TILE);
            }
            line
        })
        .collect()
}

const SHOT_W: f32 = 220.0;
const SHOT_H: f32 = 136.0;
const SHOT_PAD: f32 = 7.0;
/// Nhóm `Sort` riêng của các app trong hàng nhóm đang bung, và ngưỡng kéo ra ngoài để bỏ khỏi nhóm.
const GROUP_APP_SORT_GROUP: u64 = 3;
const GROUP_APP_AWAY_PX: f32 = 20.0;

/// Các ô hình xem trước của mọi cửa sổ thuộc một app, xếp ngang.
fn preview_cells(cx: &Cx, app: &AppEntry) -> Vec<Node<Action>> {
    app.windows
        .iter()
        .map(|w| {
            let name = if w.title.trim().is_empty() { &app.name } else { &w.title };
            let image = match &app.icon {
                Some(p) => pic(p, 16.0, 16.0),
                None => blank(Len::Px(16.0), 16.0),
            };
            let head = row([
                image,
                ellipsis(name, 13.0, 600).color(if w.active { WHITE } else { MUTED }).grow(),
                row([icon("f-dismiss", 12.0).color(MUTED)])
                    .size(28.0, 28.0)
                    .center()
                    .radius(9.0)
                    .hover(WHITE.alpha(0.14))
                    .button(tf!("Đóng {name}", "Close {name}"), Action::WindowClose(w.id)),
            ])
            .h(Len::Px(28.0))
            .gap(8.0)
            .pad(3.0, 0.0, 0.0, 0.0);
            col([head, super::switch::shot(cx, app, w, SHOT_W, SHOT_H, 1.0)])
                .gap(5.0)
                .w(Len::Px(SHOT_W + 2.0 * SHOT_PAD))
                .pad(SHOT_PAD, 5.0, SHOT_PAD, SHOT_PAD)
                .radius(17.0)
                .hover(HOVER)
                .key(Key::at("window", w.id), Motion::Slide)
                .button(name, Action::WindowClick(w.id))
                .on(Gesture::Middle, Action::WindowClose(w.id))
        })
        .collect()
}

/// Hình xem trước của mọi cửa sổ thuộc một app, xếp ngang.
fn preview_body(cx: &Cx, app: &AppEntry) -> Node<Action> {
    use pilune_core::data::MediaKey;
    let mut children = vec![row(preview_cells(cx, app))];
    if let Some(playing) = cx.app.media_status(&app.id) {
        let control = |glyph, label, key| {
            row([icon(glyph, 15.)]).center().size(34., 28.).radius(9.).hover(HOVER)
                .button(label, Action::AppMedia(app.id.clone(), key))
        };
        children.push(row([
            control("f-rewind", t!("Bài trước", "Previous"), MediaKey::Prev),
            control(if playing { "f-pause" } else { "f-play" }, if playing { t!("Tạm dừng", "Pause") } else { t!("Phát", "Play") }, MediaKey::Toggle),
            control("f-fast-forward", t!("Bài sau", "Next"), MediaKey::Next),
        ]).gap(7.).center().h(Len::Px(32.)));
    }
    col(children)
}

fn previews(cx: &Cx, app: &AppEntry) -> Node<Action> {
    preview_body(cx, app)
        .pad(6.0, 5.0, 6.0, 6.0)
        .fill(Fill::Down(vec![(0.0, cx.theme().top), (190.0, cx.theme().surface.bottom)]))
        .radius(22.0)
}

/// Hàng app gọn bung ra ngay dưới icon nhóm; khi rê vào app đang mở thì hiện thêm hình xem trước cửa sổ.
fn group_card(cx: &Cx, idx: usize) -> Node<Action> {
    let apps = cx.app.group_apps(idx);
    if apps.is_empty() {
        return list_card(cx, t!("Nhóm trống", "Empty group"), vec![]);
    }
    let name = cx.app.config.apps.groups.get(idx).map_or("", |g| g.name.as_str());
    let preview_app = cx
        .app
        .group_preview
        .as_deref()
        .filter(|_| cx.app.config.dock.previews)
        .and_then(|id| apps.iter().copied().find(|a| a.id == id && !a.windows.is_empty()));

    let cells: Vec<Node<Action>> = apps
        .iter()
        .map(|entry| {
            let running = !entry.windows.is_empty();
            let active = entry.windows.iter().any(|w| w.active);
            let attention = entry.windows.iter().any(|w| w.attention);
            let selected = preview_app.is_some_and(|p| p.id == entry.id);
            let carried = cx.app.group_sorting.as_ref().filter(|s| s.group == idx && s.id == entry.id);

            let icon_node = match &entry.icon {
                Some(p) => pic(p, 24.0, 24.0),
                None => blank(Len::Px(24.0), 24.0),
            };
            let mut layers = vec![row([icon_node]).size(42.0, 42.0).center()];
            if running {
                let (iw, col) = if attention {
                    (14.0, WARN)
                } else if active {
                    (14.0, WHITE)
                } else {
                    (5.0, WHITE.alpha(0.55))
                };
                let ind = Node::new(Kind::Space)
                    .size(iw, 2.5)
                    .bg(col)
                    .radius(1.25)
                    .key(Key::at("group-app-ind", &entry.id), Motion::Stretch);
                layers.push(row([ind]).size(42.0, 42.0).justify(Align::Center).align(Align::End).pad(0.0, 0.0, 0.0, 2.0));
            }
            let mut cell = stack(layers)
                .size(42.0, 42.0)
                .radius(12.0)
                .hover(WHITE.alpha(0.11))
                .key(Key::at("group-app", &entry.id), Motion::Slide)
                .button(&entry.name, Action::AppClick(entry.id.clone()))
                .on(Gesture::Middle, Action::AppMiddle(entry.id.clone()))
                .on(Gesture::Right, Action::Open(Place::Menu(Menu::App(entry.id.clone()))))
                .on(Gesture::Enter, Action::GroupAppEnter(entry.id.clone()))
                .on(Gesture::Leave, Action::GroupAppLeave)
                .sort_in(GROUP_APP_SORT_GROUP, settings::code(&entry.id), Some(Action::GroupAppSort))
                .sort_away(GROUP_APP_AWAY_PX);
            if attention {
                cell = cell.bg(WARN.alpha(0.22));
            } else if selected {
                cell = cell.bg(WHITE.alpha(0.1));
            }
            if let Some(s) = carried {
                cell = cell.opacity(if s.away { 0.2 } else { 0.35 });
            }
            if running { cell } else { cell.tip(&entry.name) }
        })
        .collect();

    let mut strip_kids = Vec::new();
    if !name.is_empty() {
        strip_kids.push(row([ellipsis(name, 12.5, 600).color(MUTED)]).pad(6.0, 2.0, 6.0, 5.0));
    }
    strip_kids.push(row(cells).gap(4.0));
    let strip = col(strip_kids).align(Align::Center);

    let Some(app) = preview_app else {
        return strip
            .pad(7.0, 6.0, 7.0, 6.0)
            .fill(Fill::Down(vec![(0.0, cx.theme().top), (190.0, cx.theme().surface.bottom)]))
            .radius(18.0);
    };

    let screen = cx.app.monitors.get(cx.monitor).map_or(1920.0, |m| m.rect.w as f32 / m.scale);
    let preview_body = if app.windows.len() as f32 * (SHOT_W + 2.0 * SHOT_PAD) + 40.0 <= screen {
        preview_body(cx, app)
    } else {
        col(window_rows(app)).w(Len::Px(284.0))
    };
    let preview_section = preview_body
        .on(Gesture::Enter, Action::GroupPreviewEnter)
        .on(Gesture::Leave, Action::GroupPreviewLeave);
    let sep_w = (SHOT_W + 2.0 * SHOT_PAD - 16.0).max(120.0);
    let sep = row([blank(Len::Px(sep_w), 1.0).bg(WHITE.alpha(0.1))]).pad(0.0, 5.0, 0.0, 4.0);
    let parts = if cx.below() {
        vec![preview_section, sep, strip]
    } else {
        vec![strip, sep, preview_section]
    };
    col(parts)
        .align(Align::Center)
        .pad(7.0, 6.0, 7.0, 6.0)
        .fill(Fill::Down(vec![(0.0, cx.theme().top), (190.0, cx.theme().surface.bottom)]))
        .radius(22.0)
}

fn more_group(index: usize, name: &str, apps: &[&AppEntry]) -> Node<Action> {
    let label = if !name.is_empty() { name.to_string() } else { tf!("Nhóm {}", "Group {}", index + 1) };
    row([
        super::bar::group_icon(apps, 20.0),
        ellipsis(&label, 14.0, 600).grow(),
        note(tf!("{} app", "{} apps", apps.len())),
    ])
    .h(Len::Px(40.0))
    .gap(10.0)
    .pad(10.0, 0.0, 10.0, 0.0)
    .radius(12.0)
    .hover(HOVER)
    .key(Key::at("more-group", index), Motion::Slide)
    .button(label, Action::GroupClick(index))
    .on(Gesture::Right, Action::Open(Place::Menu(Menu::Group(index))))
}

fn more_app(app: &AppEntry) -> Node<Action> {
    let image = match &app.icon {
        Some(p) => pic(p, 19.0, 19.0),
        None => blank(Len::Px(19.0), 19.0),
    };
    let mut kids = vec![image, ellipsis(&app.name, 14.0, 600).grow()];
    if app.windows.len() > 1 {
        kids.push(note(tf!("{} cửa sổ", "{} windows", app.windows.len())));
    }
    row(kids)
        .h(Len::Px(40.0))
        .gap(10.0)
        .pad(10.0, 0.0, 10.0, 0.0)
        .radius(12.0)
        .hover(HOVER)
        .key(Key::at("more", &app.id), Motion::Slide)
        .button(&app.name, Action::AppClick(app.id.clone()))
        .on(Gesture::Right, Action::Open(Place::Menu(Menu::App(app.id.clone()))))
}

fn list_card(cx: &Cx, name: &str, rows: Vec<Node<Action>>) -> Node<Action> {
    let mut kids = vec![title(name).pad(8.0, 0.0, 8.0, 8.0)];
    kids.extend(rows);
    sheet(cx, 300.0, [9.0, 13.0, 9.0, 9.0], kids)
}

// ---- Menu ----

pub fn menu(cx: &Cx, m: &Menu) -> Node<Action> {
    let item = |name: &str, image: Option<&'static str>, action: Action| {
        let image = match image {
            Some(i) => icon(i, 16.0).color(MUTED),
            None => blank(Len::Px(16.0), 16.0),
        };
        row([image, text(name, 14.0, 600)])
            .h(Len::Px(34.0))
            .gap(10.0)
            .pad(10.0, 0.0, 10.0, 0.0)
            .radius(10.0)
            .hover(WHITE.alpha(0.1))
            .button(name, action)
    };
    let toggle = |name: &str, on: bool, action: Action| {
        if on {
            return item(name, Some("f-checkmark"), action);
        }
        let dim = WHITE.alpha(0.45);
        row([icon("f-subtract", 16.0).color(dim), text(name, 14.0, 600).color(dim)])
            .h(Len::Px(34.0))
            .gap(10.0)
            .pad(10.0, 0.0, 10.0, 0.0)
            .radius(10.0)
            .hover(WHITE.alpha(0.1))
            .button(name, action)
    };
    let rule = || row([blank(Len::Fill(1.0), 1.0).bg(WHITE.alpha(0.1))]).pad(8.0, 5.0, 8.0, 5.0);
    let (kids, fixed_w) = match m {
        Menu::App(id) => {
            let entry = cx.app.apps.iter().find(|a| a.id == *id);
            let windows = entry.map_or(0, |a| a.windows.len());
            let pinned = cx.app.config.apps.pinned.iter().flatten().any(|p| p == id);
            let has_custom = cx.app.config.apps.icons.contains_key(id);
            let head_icon = match cx.app.app_icon(id) {
                Some(p) => pic(p, 20.0, 20.0),
                None => blank(Len::Px(20.0), 20.0),
            };
            let mut kids = vec![
                row([head_icon, ellipsis(cx.app.app_display_name(id), 14.0, 600).grow()])
                    .h(Len::Px(34.0))
                    .gap(10.0)
                    .pad(10.0, 0.0, 10.0, 0.0),
                rule(),
            ];
            if let Some(entry) = entry
                && !entry.windows.is_empty()
            {
                for w in entry.windows.iter().take(8) {
                    let title = if w.title.trim().is_empty() { &entry.name } else { &w.title };
                    let hung = cx.app.menu_hung.contains(&w.id);
                    let row_node = if hung {
                        row([
                            icon("f-warning", 15.0).color(WARN),
                            col([
                                ellipsis(title, 13.5, 500),
                                text(t!("Không trả lời", "Not responding"), 11.5, 600).color(WARN),
                            ])
                            .gap(1.0)
                            .grow(),
                        ])
                        .h(Len::Px(42.0))
                    } else {
                        row([
                            icon("f-window", 15.0).color(if w.active { WHITE } else { MUTED }),
                            ellipsis(title, 13.5, if w.active { 600 } else { 500 }).grow(),
                        ])
                        .h(Len::Px(32.0))
                    };
                    kids.push(
                        row_node
                            .gap(10.0)
                            .pad(10.0, 0.0, 10.0, 0.0)
                            .radius(10.0)
                            .hover(WHITE.alpha(0.1))
                            .key(Key::at("menu-win", w.id), Motion::Slide)
                            .button(title, Action::WindowClick(w.id)),
                    );
                }
                kids.push(rule());
            }
            let open = if windows == 0 { t!("Mở", "Open") } else { t!("Cửa sổ mới", "New window") };
            kids.push(item(open, Some("f-add"), Action::AppNew(id.clone())));
            kids.push(if pinned {
                item(t!("Bỏ ghim khỏi thanh", "Unpin from bar"), Some("f-pin-off"), Action::AppPin(id.clone(), false))
            } else {
                item(t!("Ghim vào thanh", "Pin to bar"), Some("f-pin"), Action::AppPin(id.clone(), true))
            });
            kids.push(item(t!("Ẩn khỏi thanh", "Hide from bar"), Some("f-eye"), Action::AppHide(id.clone(), true)));
            kids.push(item(t!("Đổi icon", "Change icon"), Some("f-image"), Action::AppPickIcon(id.clone())));
            if has_custom {
                kids.push(item(t!("Về icon gốc", "Reset icon"), Some("f-arrow-clockwise"), Action::AppResetIcon(id.clone())));
            }
            if windows > 0 {
                let close = if windows == 1 { t!("Đóng cửa sổ", "Close window") } else { t!("Đóng tất cả cửa sổ", "Close all windows") };
                kids.push(rule());
                kids.push(item(close, Some("f-dismiss"), Action::AppClose(id.clone())));
                if !cx.app.menu_no_kill && !pilune_core::app::is_protected_app_id(id) {
                    let confirming = cx.app.app_kill_confirm.as_deref() == Some(id.as_str());
                    let label = if confirming { t!("Bấm lần nữa để tắt", "Press again to quit") } else { t!("Buộc tắt", "Force quit") };
                    let mut kill = row([icon("f-error-circle", 16.0).color(BAD), text(label, 14.0, 600).color(BAD)])
                        .h(Len::Px(34.0))
                        .gap(10.0)
                        .pad(10.0, 0.0, 10.0, 0.0)
                        .radius(10.0)
                        .hover(BAD.alpha(0.14))
                        .key(Key::of("menu-kill"), Motion::Slide)
                        .button(label, Action::AppKill(id.clone()));
                    if confirming {
                        kill = kill.bg(BAD.alpha(0.18));
                    }
                    kids.push(kill);
                }
            }
            (kids, Some(272.0))
        }
        Menu::StartApp(id) => {
            let in_start = cx.app.start.pinned.contains(id);
            let on_bar = cx.app.config.apps.pinned.iter().flatten().any(|p| p == id);
            let pin = |on: bool| Some(if on { "f-pin-off" } else { "f-pin" });
            let start = if in_start { t!("Bỏ ghim khỏi Start", "Unpin from Start") } else { t!("Ghim vào Start", "Pin to Start") };
            let bar = if on_bar { t!("Bỏ ghim khỏi thanh", "Unpin from bar") } else { t!("Ghim vào thanh", "Pin to bar") };
            (
                vec![
                    item(t!("Mở", "Open"), Some("f-open"), Action::AppOpen(id.clone())),
                    item(t!("Mở bằng quyền quản trị", "Run as administrator"), Some("f-shield-checkmark"), Action::AppVerb(id.clone(), Verb::Admin)),
                    rule(),
                    item(start, pin(in_start), Action::StartPin(id.clone(), !in_start)),
                    item(bar, pin(on_bar), Action::AppPin(id.clone(), !on_bar)),
                    rule(),
                    item(t!("Mở vị trí file", "Open file location"), Some("f-folder-open"), Action::AppVerb(id.clone(), Verb::Location)),
                    item(t!("Ẩn khỏi Start", "Hide from Start"), Some("f-dismiss"), Action::StartHide(id.clone(), true)),
                    item(t!("Gỡ cài đặt", "Uninstall"), Some("f-delete"), Action::AppVerb(id.clone(), Verb::Uninstall)),
                ],
                None,
            )
        }
        Menu::Windows => {
            let go = |name: &str, image, what: Sys| item(name, image, Action::Sys(what));
            (
                vec![
                    go("Terminal", Some("f-window-console"), Sys::Terminal),
                    go(t!("Terminal (quyền quản trị)", "Terminal (admin)"), Some("f-shield-checkmark"), Sys::TerminalAdmin),
                    rule(),
                    go("File Explorer", Some("f-folder"), Sys::Explorer),
                    item(t!("Cài đặt Pilune", "Pilune settings"), Some("f-settings"), Action::Settings(settings::Do::Open(settings::Tab::Hello))),
                    go(t!("Trình quản lý tác vụ", "Task manager"), Some("f-pulse"), Sys::TaskManager),
                    go(t!("Quản lý ổ đĩa", "Disk management"), Some("f-hard-drive"), Sys::Disks),
                    go(t!("Quản lý thiết bị", "Device manager"), Some("f-developer-board"), Sys::Devices),
                ],
                None,
            )
        }
        Menu::StatusIcon(id) => (
            vec![
                item(t!("Ẩn khỏi thanh", "Hide from bar"), Some("f-dismiss"), Action::Settings(settings::Do::StatusIcon(id))),
                item(t!("Cài đặt thanh", "Bar settings"), Some("f-settings"), Action::Settings(settings::Do::Open(settings::Tab::Bar))),
            ],
            None,
        ),
        Menu::Cluster(id) => {
            let set = |what| Action::Settings(what);
            let mut kids = vec![];
            let parts = cx.app.bar_parts(id);
            if !parts.is_empty() {
                kids.push(row([text(t!("Hiện trên thanh", "Show on bar"), 12.5, 600).color(MUTED)]).h(Len::Px(26.0)).pad(10.0, 0.0, 10.0, 0.0));
                kids.extend(parts.into_iter().map(|(part, on)| {
                    toggle(part_name(part), on, set(settings::Do::Part(id, part)))
                }));
                kids.push(rule());
            }
            // Cụm trạng thái không bỏ khỏi thanh được: đang ở chỗ khác thì có dòng Về góc phải.
            if *id == settings::STATUS_ID {
                match cx.app.side_of(id) {
                    Some(side) => {
                        let (name, to) = match side {
                            Side::Left => (t!("Chuyển sang bên phải", "Move right"), Side::Right),
                            Side::Right => (t!("Chuyển sang bên trái", "Move left"), Side::Left),
                        };
                        kids.push(item(name, Some("f-arrow-swap"), set(settings::Do::Place(id, Some(to)))));
                        kids.push(item(t!("Về góc phải", "Back to right corner"), Some("f-arrow-right"), set(settings::Do::Place(id, None))));
                    }
                    None => {
                        kids.push(item(t!("Chuyển sang bên trái", "Move left"), Some("f-arrow-swap"), set(settings::Do::Place(id, Some(Side::Left)))));
                        kids.push(item(t!("Chuyển sang bên phải", "Move right"), Some("f-arrow-swap"), set(settings::Do::Place(id, Some(Side::Right)))));
                    }
                }
            } else {
                // Hình nền luôn nằm ở góc trái nên không đổi bên được.
                if let Some(side) = cx.app.side_of(id).filter(|_| *id != "wallpaper") {
                    let (name, to) = match side {
                        Side::Left => (t!("Chuyển sang bên phải", "Move right"), Side::Right),
                        Side::Right => (t!("Chuyển sang bên trái", "Move left"), Side::Left),
                    };
                    kids.push(item(name, Some("f-arrow-swap"), set(settings::Do::Place(id, Some(to)))));
                }
                kids.push(item(t!("Bỏ khỏi thanh", "Remove from bar"), Some("f-dismiss"), set(settings::Do::Place(id, None))));
                if cx.app.spare_tiles().contains(id) {
                    kids.push(item(t!("Hiện trong pill", "Show in pill"), Some("f-grid"), set(settings::Do::Tile(id, true))));
                }
            }
            kids.push(rule());
            if cx.app.widgets.plugins.iter().any(|p| p.id == *id) {
                kids.push(item(t!("Cài đặt plugin này", "Plugin settings"), Some("f-settings"), set(settings::Do::Plugin(Some(id)))));
            }
            kids.push(item(t!("Thêm tiện ích", "Add widget"), Some("f-add"), set(settings::Do::Widgets)));
            (kids, None)
        }
        Menu::Pill => {
            let auto = cx.app.autostart;
            (
                vec![
                    item(t!("Chỉnh Pill và Notch", "Edit pill and notch"), Some("f-options"), Action::Settings(settings::Do::Open(settings::Tab::Pill))),
                    item(t!("Cài đặt Pilune", "Pilune settings"), Some("f-settings"), Action::Settings(settings::Do::Open(settings::Tab::Hello))),
                    item(
                        if cx.app.taskbar_shown { t!("Ẩn taskbar Windows", "Hide Windows taskbar") } else { t!("Hiện taskbar Windows", "Show Windows taskbar") },
                        Some("f-desktop"),
                        Action::ShowTaskbar,
                    ),
                    toggle(t!("Chạy cùng Windows", "Start with Windows"), auto, Action::Autostart(!auto)),
                    rule(),
                    item(t!("Thoát Pilune", "Exit Pilune"), Some("f-power"), Action::Quit),
                ],
                None,
            )
        }
        Menu::Group(idx) => {
            let apps = cx.app.group_apps(*idx);
            let name = cx.app.config.apps.groups.get(*idx).map_or("", |g| g.name.as_str());
            let title_text = if !name.is_empty() { name.to_string() } else { tf!("Nhóm ({} app)", "Group ({} apps)", apps.len()) };
            let mut kids = vec![
                row([super::bar::group_icon(&apps, 20.0), ellipsis(&title_text, 14.0, 600).grow()])
                    .h(Len::Px(34.0))
                    .gap(10.0)
                    .pad(10.0, 0.0, 10.0, 0.0),
                rule(),
            ];
            if let Some((i, draft, turn)) = &cx.app.group_rename
                && *i == *idx
            {
                let field = Node::new(Kind::Input {
                    hint: t!("Tên nhóm", "Group name").into(),
                    style: TextStyle::new(13.5, 500),
                    make: |_| Action::GroupRenameSave,
                    live: Some(Live {
                        value: draft.clone(),
                        turn: *turn,
                        typed: Action::GroupRenameType,
                        nav: |n| matches!(n, Nav::Enter { .. }).then_some(Action::GroupRenameSave),
                    }),
                    secret: false,
                })
                .grow()
                .key(Key::at("group-rename", *idx), Motion::Slide);
                let box_field = row([field])
                    .h(Len::Px(32.0))
                    .pad(9.0, 0.0, 9.0, 0.0)
                    .bg(BLACK.alpha(0.35))
                    .radius(9.0)
                    .grow();
                let save = row([text(t!("Lưu", "Save"), 13.0, 600).color(BLACK)])
                    .h(Len::Px(32.0))
                    .pad(11.0, 0.0, 11.0, 0.0)
                    .center()
                    .bg(cx.theme().accent)
                    .hover(WHITE.alpha(0.15))
                    .radius(9.0)
                    .button(t!("Lưu tên nhóm", "Save group name"), Action::GroupRenameSave);
                kids.push(row([box_field, save]).gap(6.0).pad(6.0, 3.0, 6.0, 3.0));
            } else {
                kids.push(item(t!("Đổi tên", "Rename"), Some("f-text-t"), Action::GroupRenameStart(*idx)));
            }
            kids.push(item(t!("Mở tất cả", "Open all"), Some("f-open"), Action::GroupOpenAll(*idx)));
            kids.push(rule());
            kids.push(item(t!("Tách nhóm", "Ungroup"), Some("f-apps"), Action::GroupUngroup(*idx)));
            (kids, Some(244.0))
        }
        Menu::Tray(id) => {
            let found = cx.app.tray_pinned.iter().chain(&cx.app.tray_hidden).find(|t| t.id == *id);
            let Some(t) = found else {
                return col([row([text(t!("Không còn biểu tượng", "No icons left"), 13.0, 500).color(MUTED)]).pad(10.0, 6.0, 10.0, 6.0)])
                    .pad(6.0, 6.0, 6.0, 6.0)
                    .bg(cx.theme().surface.menu)
                    .radius(16.0);
            };
            let name = if !t.app.is_empty() {
                t.app.as_str()
            } else if !t.tip.is_empty() {
                t.tip.as_str()
            } else {
                t!("Ứng dụng", "Apps")
            };
            let mut kids = vec![
                row([ellipsis(name, 13.0, 600).color(MUTED).max_w(220.0)])
                    .h(Len::Px(26.0))
                    .pad(10.0, 0.0, 10.0, 0.0),
            ];
            if !t.key.is_empty() {
                kids.push(item(t!("Ẩn khỏi khay", "Hide from tray"), Some("f-eye-off"), Action::TrayHide(t.key.clone(), true)));
            }
            if t.can_kill {
                let sure = cx.app.tray_kill_confirm == Some(*id);
                let label = if sure { t!("Bấm lần nữa để tắt", "Press again to quit").to_string() } else { tf!("Tắt hẳn {name}", "Quit {name}") };
                let mut btn = row([
                    icon("f-dismiss", 16.0).color(BAD),
                    ellipsis(&label, 14.0, 600).color(BAD).max_w(220.0),
                ])
                .h(Len::Px(34.0))
                .gap(10.0)
                .pad(10.0, 0.0, 10.0, 0.0)
                .radius(10.0)
                .hover(BAD.alpha(0.14))
                .button(label, Action::TrayKill(*id));
                if sure {
                    btn = btn.bg(BAD.alpha(0.18));
                }
                kids.push(btn);
            }
            (kids, None)
        }
    };
    let top = match m {
        Menu::StartApp(_) => EDGE,
        Menu::App(_) | Menu::Group(_) => super::dock_height(cx) + cx.bar_gap(),
        _ => cx.app.bar_height() + 8. + cx.bar_gap(),
    };
    let room = (cx.screen_h() - top - EDGE - 12.0).max(80.0);
    let max_w = fixed_w.unwrap_or(440.0) - 12.0;
    let body = col(kids);
    let box_node = if layout(cx.ink, &body, max_w, f32::INFINITY).rect.h > room {
        col([body.max_h(room).key(Key::of("menu-scroll"), Motion::Slide).scroll()])
    } else {
        body
    }
    .pad(6.0, 6.0, 6.0, 6.0)
    .bg(cx.theme().surface.menu)
    .radius(16.0);
    match fixed_w {
        Some(w) => box_node.w(Len::Px(w)),
        None => box_node,
    }
}
