//! Cửa sổ Cài đặt. Cột trái là các trang, bên phải là từng nhóm dòng. Mọi công tắc ghi thẳng vào file cấu hình.

use pilune_core::tf;
use pilune_core::color::{BAD, BLACK, Color, MUTED, TILE, WARN, WHITE, mix_color};
use pilune_core::config::{
    CoverQuality, Edge, FontWeight, FullscreenBar, Magnify, MotionFeel, MotionSpeed, OpenBy,
    Shape as BarShape, SnapTool, UiSize, Value, WeekStart,
};
use pilune_core::data::{GlassBlock, Rect, Tool, WallTab, WallsState};
use pilune_core::look::{self, CATALOG_FILTERS, CATALOG_PREFIX, CUSTOM_PREFIX, Corners, Material, PRESETS, WALLPAPER_ID};
use pilune_core::msg::{Action, Sys};
use pilune_core::settings::{self, Do, LEFT_END, RIGHT_END, Settings, Side, Slot, Tab, ThemeColorSlot};
use pilune_core::update::Update;
use pilune_core::widget::time::city_now;
use pilune_core::widget::{ALL, Group, Plugin, PluginState, WidgetId, find, zones};
use pilune_ui::node::{
    Align, Fill, Gesture, Key, Kind, Len, Live, Motion, Node, Shape, TextStyle, col, icon, pic, row, shape, space, stack, text,
};

use super::cards::{blank, switch, title};
use super::{Cluster, Cx, ellipsis, library, small_button, tool_badge, tool_logo};

// Khi dựng chỉ mục, giữ cả tên còn lại mà không đổi ngôn ngữ của luồng khác.
type Aliases = std::collections::HashMap<&'static str, &'static str>;
thread_local! {
    static INDEX: std::cell::RefCell<Option<Aliases>> = const { std::cell::RefCell::new(None) };
}

macro_rules! t {
    ($vi:literal, $en:literal $(,)?) => {{
        let label = pilune_core::t!($vi, $en);
        INDEX.with_borrow_mut(|index| {
            if let Some(index) = index {
                index.insert(label, if pilune_core::lang::english() { $vi } else { $en });
            }
        });
        label
    }};
}

mod mail;
use pilune_core::settings::mail::Step as MailStep;

/// Cỡ cửa sổ mặc định, chưa nhân tỉ lệ hiển thị.
pub const SIZE: (f32, f32) = (900.0, 640.0);
const SIDE_W: f32 = 216.0;
const PAD: f32 = 26.0;
const HEAD_H: f32 = 60.0;
/// Bề rộng phần nội dung bên phải.
const W: f32 = SIZE.0 - SIDE_W - PAD * 2.0;

/// Cỡ cửa sổ Cài đặt vừa vặn màn hình hiện tại (khi DPI cao kèm cỡ Rất lớn thì hạ chiều cao để không tràn).
pub fn window_size(cx: &Cx) -> (f32, f32) {
    let max_h = (cx.screen_h() - 56.0).max(400.0);
    (SIZE.0, SIZE.1.min(max_h))
}

/// Tỉ lệ riêng cho cửa sổ Cài đặt để toàn bộ khung (kể cả nút Đóng) nằm gọn trong vùng khả dụng.
pub fn window_scale(room: Rect, base_scale: f32, size: (f32, f32)) -> f32 {
    let base = if base_scale.is_finite() && base_scale > 0.0 { base_scale } else { 1.0 };
    let max_w = (room.w as f32 - 16.0).max(1.0);
    let max_h = (room.h as f32 - 16.0).max(1.0);
    let fit_w = if size.0 > 0.0 { max_w / size.0 } else { base };
    let fit_h = if size.1 > 0.0 { max_h / size.1 } else { base };
    base.min(fit_w).min(fit_h).max(0.25)
}

/// Vị trí (pixel thật) và tỉ lệ riêng của cửa sổ Cài đặt đặt giữa vùng khả dụng.
pub fn window_placement(room: Rect, base_scale: f32, size: (f32, f32)) -> (i32, i32, f32) {
    let scale = window_scale(room, base_scale, size);
    let w_px = (size.0 * scale).ceil() as i32;
    let h_px = (size.1 * scale).ceil() as i32;
    let x = room.x + (room.w - w_px).max(0) / 2;
    let y = room.y + (room.h - h_px).max(0) / 2;
    (x, y, scale)
}
const HOVER: Color = WHITE.alpha(0.07);
const CHIP: Color = WHITE.alpha(0.12);
const CHIP_HOVER: Color = WHITE.alpha(0.18);

type N = Node<Action>;

fn act(what: Do) -> Action {
    Action::Settings(what)
}

fn put(section: &str, key: &str, value: Value) -> Action {
    act(Do::Put(section.into(), key.into(), value))
}

fn choose(section: &str, key: &str, value: &str) -> Action {
    put(section, key, Value::Text(value.into()))
}

pub fn settings(cx: &Cx, s: &Settings) -> N {
    let (win_w, win_h) = window_size(cx);
    let theme = cx.theme();
    let searching = !s.find.trim().is_empty();
    let changes = if searching || s.mail.step != MailStep::List || s.catalog_open {
        Vec::new()
    } else {
        pilune_core::config::page::changed(s.tab, &cx.app.config)
    };
    let motion = if s.back { Motion::PageBack } else { Motion::PageForward };
    let page = if searching {
        "search".to_string()
    } else {
        match s.plugin {
            Some(id) => format!("{:?}/{id}", s.tab),
            // Đổi nhóm trong kho thì danh sách mới bắt đầu lại từ đầu.
            None if s.tab == Tab::Bar && !s.arrange => "Bar/style".into(),
            None if s.tab == Tab::Bar && !s.query.trim().is_empty() => "Bar/tìm".into(),
            None if s.tab == Tab::Bar => format!("Bar/{}", s.group.map_or("", Group::name)),
            None if s.tab == Tab::Clock && s.mail.step != MailStep::List => format!("Clock/{:?}", s.mail.step),
            None if s.tab == Tab::Pill => {
                if s.arrange { "Pill/tiles".into() } else { "Pill/style".into() }
            }
            None if s.tab == Tab::Look && s.catalog_open => "Look/catalog".into(),
            None if s.tab == Tab::Walls => format!("Walls/{:?}", s.wall),
            None => format!("{:?}", s.tab),
        }
    };
    let main: Vec<N> = if !searching && s.tab == Tab::Pill && s.arrange {
        vec![pill_editor(cx, s, win_h - HEAD_H).key(Key::at("settings-page", page), motion)]
    } else if !searching && s.tab == Tab::Look && s.catalog_open {
        vec![theme_catalog_page(cx, s, win_h - HEAD_H).key(Key::at("settings-page", page), motion)]
    } else if !searching && s.tab == Tab::Sort {
        vec![super::sort::settings_page(cx, s, win_h - HEAD_H).key(Key::at("settings-page", page), motion)]
    } else {
        // Mô hình của thanh đứng yên ở trên, nên thêm bớt gì trong kho bên dưới cũng thấy ngay.
        let (model, model_h) = match s.tab {
            Tab::Bar if !searching && s.arrange => {
                let (store, h) = store_head(s);
                (Some(col([model(cx, s), store])), MODEL_H + h)
            }
            Tab::Apps if !searching => {
                // Thanh ở dưới thì ô app cao hơn hẳn để icon nở lên trên, tràn khỏi ô xem trước này.
                let demo = Cx { apps_cap: Some(8), preview_width: Some(W), pointer: None, below: false, ..*cx };
                let apps = super::cluster(&demo, super::Cluster::Apps).inert();
                (Some(row([apps]).center().size(win_w - SIDE_W, 66.)), 66.)
            }
            Tab::Clock if !searching && s.mail.step == MailStep::List => {
                let date = ellipsis(cx.app.bar_date(), 13., 500).color(MUTED).max_w(160.);
                let time = text(cx.app.bar_time(), 14., 600).color(WHITE);
                let clock = if cx.app.config.clock.two_lines { col([time, date]).center() }
                    else { row([date, time]).gap(8.).center() };
                let sample = row([icon("f-wifi-1", 14.), clock]).gap(10.).center()
                    .size(W, 52.).radius(16.).bg(cx.theme().surface.notch);
                (Some(row([sample]).pad(PAD, 0., PAD, 10.)), 62.)
            }
            _ => (None, 0.0),
        };
        let mut rows = if searching { search_results(cx, &s.find) } else { body(cx, s) };
        if !changes.is_empty() {
            mark_changes(&mut rows, &changes, theme.accent);
        }
        let highlighted = !searching
            && s.highlight.as_deref().is_some_and(|target| apply_highlight(&mut rows, target, theme.accent));
        // Lớp riêng từng nhóm để Composition chỉ vẽ trước một khung nhìn khi cuộn.
        if !searching && matches!(s.tab, Tab::Bar | Tab::Look | Tab::Walls) {
            let prefix = format!("settings-group/{page}/{}", s.advanced);
            for (i, row) in rows.iter_mut().enumerate() {
                if row.key.is_none() {
                    row.key = Some(Key::at(&prefix, i));
                    row.motion = Motion::Jump;
                }
            }
        }
        let body = col(rows)
            .pad(PAD, 8.0, PAD, PAD)
            .w(Len::Px(win_w - SIDE_W))
            .h(Len::Px(win_h - HEAD_H - model_h))
            .scroll()
            .key(Key::at("settings-page", page), motion);
        // Cuộn tới dòng vừa nhảy từ ô tìm, hoặc danh sách thành phố đang mở ở cuối trang.
        let body = if highlighted {
            body.reveal(Key::of("settings-highlight"), s.turn, false)
        } else if !searching && s.tab == Tab::Clock && s.mail.reveal_list {
            body.reveal(Key::of("mail-accounts"), s.turn, false)
        } else if !searching && s.editing == Some(Slot::Zone) {
            body.reveal(Key::of("zone-pick"), s.turn, false)
        } else {
            body
        };
        model.into_iter().chain([body]).collect()
    };
    let page: Vec<N> = std::iter::once(head(cx, s, !changes.is_empty())).chain(main).collect();
    row([side(s, win_h), col(page).w(Len::Px(win_w - SIDE_W)).h(Len::Px(win_h))])
        .align(Align::Start)
        .size(win_w, win_h)
        .fill(Fill::Down(vec![(0.0, theme.top), (300.0, theme.surface.window_bottom)]))
}

fn tab_icon(t: Tab) -> &'static str {
    match t {
        Tab::Hello => "k-w-sunrise",
        Tab::Bar => "k-apps-list",
        Tab::Look => "k-paint-brush",
        Tab::Walls => "k-image",
        Tab::Pill => "k-clock-alarm",
        Tab::Music => "k-headphones",
        Tab::Alerts => "f-alert",
        Tab::Plugins => "k-puzzle-piece",
        Tab::Apps => "k-apps",
        Tab::Start => "i-windows11",
        Tab::Ai => "k-bot-sparkle",
        Tab::Clock => "k-calendar",
        Tab::Memory => "k-ram",
        Tab::Sort => "k-document-text",
        Tab::Privacy => "k-shield-checkmark",
        Tab::About => "k-lightbulb",
    }
}

fn parent(tab: Tab) -> Option<Tab> {
    match tab {
        Tab::Plugins => Some(Tab::Bar),
        Tab::Sort => Some(Tab::Memory),
        Tab::Ai => Some(Tab::Apps),
        _ => None,
    }
}

fn link(tab: Tab) -> N {
    row([icon(tab_icon(tab), 18.), words(tab.name(), tab.about()), icon("f-chevron-right", 15.)])
        .gap(12.).align(Align::Center).size(W, 54.).pad(14., 0., 14., 0.).radius(12.).bg(TILE).hover(HOVER)
        .button(tab.name(), act(Do::Open(tab)))
}

fn side(s: &Settings, win_h: f32) -> N {
    const H: f32 = 35.0;
    const TITLE_H: f32 = 48.0;
    const FIND_H: f32 = 44.0;
    let searching = !s.find.trim().is_empty();
    let sections = [
        ("", &[Tab::Hello][..]),
        (t!("Giao diện", "Appearance"), &[Tab::Bar, Tab::Pill, Tab::Look, Tab::Walls][..]),
        (t!("Hằng ngày", "Everyday"), &[Tab::Apps, Tab::Music, Tab::Alerts, Tab::Clock, Tab::Start][..]),
        (t!("Hệ thống", "System"), &[Tab::Memory, Tab::Privacy, Tab::About][..]),
    ];
    let mut tabs = Vec::new();
    let mut need_h = 0.;
    let mut top = 0.;
    for (label, pages) in sections {
        if !label.is_empty() {
            tabs.push(row([title(label)]).pad(11., 0., 0., 0.).h(Len::Px(26.)));
            need_h += 26.;
        }
        for &t in pages {
            let active = !searching && t == parent(s.tab).unwrap_or(s.tab);
            if active {
                top = need_h;
            }
            tabs.push(row([icon(tab_icon(t), 19.), text(t.name(), 14., if active { 600 } else { 500 })])
                .gap(10.).pad(11., 0., 8., 0.).size(SIDE_W - 24., H)
                .radius(10.).hover(HOVER).button(t.name(), act(Do::Open(t))));
            need_h += H;
        }
    }
    let mark = blank(Len::Px(SIDE_W - 24.), H)
        .bg(WHITE.alpha(if searching { 0. } else { 0.13 }))
        .radius(10.).key(Key::of("settings-tab"), Motion::Stretch);
    let find_input = Node::new(Kind::Input {
        hint: t!("Tìm cài đặt", "Find settings").into(),
        style: TextStyle::new(13.5, 500),
        make: |t| act(Do::Find(t)),
        live: Some(Live { value: s.find.clone(), turn: s.turn, typed: |t| act(Do::Find(t)), nav: |_| None }),
        secret: false,
    })
    .grow()
    .key(Key::of("settings-find"), Motion::Slide);
    // Giữ bàn phím ở biểu mẫu thư, tránh gõ mật khẩu vào ô tìm cài đặt.
    let find_input = if s.mail.step == MailStep::List { find_input } else { find_input.inert() };
    let find_box = row([icon("f-search", 14.0).color(MUTED), find_input])
        .gap(7.0)
        .align(Align::Center)
        .w(Len::Px(SIDE_W - 24.0))
        .h(Len::Px(34.0))
        .pad(10.0, 0.0, 10.0, 0.0)
        .bg(BLACK.alpha(0.35))
        .radius(10.0);
    let tabs_h = (win_h - TITLE_H - FIND_H - 6.).max(H);
    let nav = stack([row([mark]).pad(0.0, top, 0.0, 0.0), col(tabs)]);
    let nav = if need_h > tabs_h {
        col([nav]).w(Len::Px(SIDE_W - 24.0)).h(Len::Px(tabs_h)).scroll().key(Key::of("settings-side"), Motion::Slide)
            .reveal(Key::of("settings-tab"), s.turn, false)
    } else {
        col([nav, blank(Len::Px(1.0), (tabs_h - need_h).max(4.0))])
    };
    col([
        row([text(t!("Cài đặt", "Settings"), 16.0, 600)]).h(Len::Px(TITLE_H)).pad(11.0, 0.0, 0.0, 0.0),
        row([find_box]).h(Len::Px(FIND_H)).align(Align::Start),
        nav,
    ])
    .pad(12.0, 0.0, 12.0, 0.0)
    .w(Len::Px(SIDE_W))
    .h(Len::Px(win_h))
    .bg(BLACK.alpha(0.22))
}

fn head(cx: &Cx, s: &Settings, changed: bool) -> N {
    let round = |name: &'static str, label: &str, a: Action| {
        row([icon(name, 14.0)]).size(28.0, 28.0).center().radius(14.0).bg(CHIP).hover(CHIP_HOVER).button(label, a)
    };
    let mut kids = vec![];
    let name = if !s.find.trim().is_empty() {
        t!("Tìm cài đặt", "Find settings").to_string()
    } else if s.tab == Tab::Look && s.catalog_open {
        kids.push(round("f-chevron-left", t!("Quay lại", "Back"), act(Do::CatalogOpen(false))));
        t!("Kho chủ đề", "Theme gallery").to_string()
    } else {
        match s.plugin {
            Some(id) => {
                kids.push(round("f-chevron-left", t!("Quay lại", "Back"), act(Do::Plugin(None))));
                cx.app.cluster_name(id).to_string()
            }
            None => {
                if let Some(tab) = parent(s.tab) {
                    kids.push(round("f-chevron-left", tab.name(), act(Do::Open(tab))));
                }
                s.tab.name().to_string()
            }
        }
    };
    let mut title = vec![ellipsis(name, 20.0, 600)];
    if s.find.trim().is_empty() && !s.catalog_open && s.plugin.is_none() {
        title.push(ellipsis(s.tab.about(), 13.0, 500).color(MUTED));
    }
    kids.push(col(title).grow());
    if s.find.trim().is_empty() && matches!(s.tab, Tab::Bar | Tab::Pill) {
        let arrange = if s.tab == Tab::Bar { t!("Tiện ích", "Widgets") } else { t!("Sắp xếp ô", "Arrange tiles") };
        kids.push(segments(
            cx,
            t!("Phần của trang", "Page section"),
            &[
                (t!("Kiểu dáng", "Style"), !s.arrange, act(Do::Arrange(false))),
                (arrange, s.arrange, act(Do::Arrange(true))),
            ],
        ));
    }
    if s.find.trim().is_empty() && s.mail.step == MailStep::List && !s.catalog_open {
        if s.page_undo.is_some() {
            kids.push(button(t!("Hoàn tác", "Undo reset"), act(Do::UndoPage)));
        } else if changed {
            kids.push(button(t!("Đặt lại mục này", "Reset this page"), act(Do::ResetPage))
                .tip(t!("Chỉ đặt lại tuỳ chọn trên trang này. Có thể hoàn tác trước khi rời trang.", "Reset this page’s preferences. Undo before leaving this page.")));
        }
    }
    kids.push(round("f-subtract", t!("Thu nhỏ", "Minimize"), act(Do::Minimize)));
    kids.push(round("f-dismiss", t!("Đóng", "Close"), act(Do::Close)));
    row(kids).gap(10.0).h(Len::Px(HEAD_H)).pad(PAD, 0.0, 16.0, 0.0).w(Len::Px(SIZE.0 - SIDE_W))
}

struct SettingHit {
    tab: Tab,
    name: String,
    sub: String,
    group: String,
}

/// Lấy `(tên, mô tả phụ)` của một dòng cài đặt ngay trong cây giao diện của từng trang.
fn row_title(n: &N) -> Option<(&str, &str)> {
    let Kind::Row(kids) = &n.kind else { return None };
    if let Some(label) = n.label.as_deref()
        && n.on.iter().any(|(_, action)| matches!(action,
            Action::Settings(Do::Reset(Some(false)) | Do::Edit(Some(Slot::Calendar | Slot::Append(..)))) ))
    {
        return Some((label, ""));
    }
    if !n.on.is_empty() || kids.len() < 2 {
        return None;
    }
    if let Kind::Text(title, st) = &kids[0].kind
        && (st.size - 14.0).abs() < 0.1
        && st.weight == 600
    {
        return Some((title.as_str(), ""));
    }
    for kid in kids.iter().take(2) {
        if let Kind::Col(wk) = &kid.kind
            && let Some(Kind::Text(title, st)) = wk.first().map(|c| &c.kind)
            && (st.size - 14.0).abs() < 0.1
            && st.weight == 600
        {
            let sub = wk
                .get(1)
                .and_then(|c| match &c.kind {
                    Kind::Text(s, _) => Some(s.as_str()),
                    _ => None,
                })
                .unwrap_or("");
            return Some((title.as_str(), sub));
        }
    }
    None
}

fn collect_rows(tab: Tab, nodes: &[N], group_name: &str, out: &mut Vec<SettingHit>) {
    for n in nodes {
        if let Some((name, sub)) = row_title(n) {
            if !out.iter().any(|h| h.tab == tab && h.name == name) {
                // Dòng phím tắt thì tìm được cả theo tổ hợp phím.
                let keys = match &n.kind {
                    Kind::Row(kids) => kids.iter().find(|k| k.on.is_empty() && k.label.is_some()).and_then(|k| k.label.clone()),
                    _ => None,
                };
                let sub = keys.map_or(sub.to_string(), |k| format!("{k} · {sub}"));
                out.push(SettingHit { tab, name: name.into(), sub, group: group_name.into() });
            }
            continue;
        }
        match &n.kind {
            Kind::Col(kids) => {
                let next_group = kids
                    .first()
                    .and_then(|c| match &c.kind {
                        Kind::Text(t, st) if (st.size - 12.0).abs() < 0.2 && st.weight == 600 => Some(t.as_str()),
                        _ => None,
                    })
                    .unwrap_or(group_name);
                collect_rows(tab, kids, next_group, out);
            }
            Kind::Row(kids) | Kind::Stack(kids) => collect_rows(tab, kids, group_name, out),
            _ => {}
        }
    }
}

fn build_index(cx: &Cx) -> Vec<SettingHit> {
    let mut out = Vec::new();
    for tab in Tab::ALL {
        let probe = Settings { tab, advanced: true, ..Settings::default() };
        let nodes = body(cx, &probe);
        collect_rows(tab, &nodes, "", &mut out);
        if parent(tab).is_some() || matches!(tab, Tab::Walls | Tab::About) {
            out.push(SettingHit { tab, name: tab.name().into(), sub: String::new(), group: String::new() });
        }
        if tab == Tab::Look && !out.iter().any(|h| h.tab == Tab::Look && h.name == t!("Kính mờ", "Frosted glass")) {
            out.push(SettingHit {
                tab: Tab::Look,
                name: t!("Kính mờ", "Frosted glass").into(),
                sub: t!("Làm mờ nền phía sau thanh, pill, bảng, thẻ và Start", "Blur behind the bar, pill, panels, cards and Start").into(),
                group: t!("Chất liệu nền", "Background").into(),
            });
        }
    }
    out
}

fn ranked_hits(cx: &Cx, query: &str) -> Vec<SettingHit> {
    let q = query.trim();
    let bare = pilune_core::search::bare(q);
    if q.is_empty() {
        return vec![];
    }
    INDEX.set(Some(Aliases::new()));
    let rows = build_index(cx);
    let aliases = INDEX.take().unwrap_or_default();
    let alias = |s: &str| aliases.get(s).copied().unwrap_or("");
    let mut scored: Vec<(f32, SettingHit)> = rows
        .into_iter()
        .filter_map(|h| {
            let about = format!("{} {} {} {}", h.sub, h.group, h.tab.name(), if h.name == h.tab.name() { h.tab.about() } else { "" });
            let sub = h.sub.split_once(" · ").map_or(h.sub.as_str(), |(_, sub)| sub);
            let other = format!("{} {}", alias(sub), alias(&h.group));
            let synonym = match bare.as_str() {
                "to chu" | "chu to" | "bigger text" | "font size" => t!("Cỡ giao diện", "UI size"),
                "tat nhac" | "tat loi" | "turn off music" => t!("Lời bài hát", "Lyrics"),
                "an thanh" | "hide bar" => t!("Tự ẩn thanh", "Auto-hide bar"),
                "google lich" | "lich google" | "google calendar" => t!("Nối thêm lịch", "Add calendar"),
                "chan thong bao" | "chan app" | "mute app" => t!("Chặn ứng dụng", "Mute app"),
                "tai tho" | "man hinh khuyet" | "dynamic island" => t!("Dáng của pill", "Pill shape"),
                q if q.contains("notch") => t!("Dáng của pill", "Pill shape"),
                "thong bao" | "notifications" => t!("Chỉ hiện thông báo trên pill", "Notifications on the pill only"),
                _ => "",
            };
            if h.name == synonym {
                return Some((f32::MAX, h));
            }
            let score = settings::fits(q, &h.name, &about)
                .into_iter()
                .chain(settings::fits(q, alias(&h.name), &other))
                .max_by(f32::total_cmp)?;
            Some((score, h))
        })
        .collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    scored.into_iter().map(|(_, h)| h).collect()
}

/// Danh sách `(trang, tên dòng)` khớp với `query`, trích trực tiếp từ các hàm dựng trang.
pub fn search_index_hits(cx: &Cx, query: &str) -> Vec<(Tab, String)> {
    ranked_hits(cx, query).into_iter().map(|h| (h.tab, h.name)).collect()
}

fn search_results(cx: &Cx, query: &str) -> Vec<N> {
    let hits = ranked_hits(cx, query);
    if hits.is_empty() {
        return vec![note(t!("Thử từ ngắn hơn như “màu”, “nhạc” hoặc “ẩn thanh”.", "Try a shorter term like “color”, “music” or “hide bar”."))];
    }
    let rows: Vec<N> = hits
        .into_iter()
        .map(|h| {
            let page_tag = row([text(h.tab.name(), 12.0, 600).color(MUTED)])
                .h(Len::Px(26.0))
                .pad(10.0, 0.0, 10.0, 0.0)
                .center()
                .radius(8.0)
                .bg(WHITE.alpha(0.08));
            let height = if h.sub.is_empty() { 44.0 } else { 54.0 };
            let label = format!("{} ({})", h.name, h.tab.name());
            line(vec![words(&h.name, &h.sub), page_tag])
                .h(Len::Px(height))
                .radius(11.0)
                .hover(HOVER)
                .button(label, act(if h.name == h.tab.name() {
                    Do::Open(h.tab)
                } else {
                    Do::Jump { tab: h.tab, row: h.name }
                }))
        })
        .collect();
    vec![group("", rows)]
}

/// Tô sáng dòng cài đặt vừa nhảy tới từ kết quả tìm và gắn khoá để khung cuộn tự cuộn tới nó.
fn apply_highlight(nodes: &mut [N], target: &str, accent: Color) -> bool {
    let alias = if target == t!("Kính mờ", "Frosted glass") { Some(t!("Chất liệu nền", "Background")) } else { None };
    for n in nodes {
        if row_title(n).is_some_and(|(name, _)| name == target || alias == Some(name)) {
            n.fill = Some(Fill::Color(accent.alpha(0.24)));
            n.radius = n.radius.max(12.0);
            n.key = Some(Key::of("settings-highlight"));
            n.motion = Motion::Slide;
            return true;
        }
        match &mut n.kind {
            Kind::Row(k) | Kind::Col(k) | Kind::Stack(k) => {
                if apply_highlight(k, target, accent) {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

fn mark_changes(nodes: &mut [N], changes: &[pilune_core::config::page::Field], accent: Color) {
    fn changed(n: &N, changes: &[pilune_core::config::page::Field]) -> bool {
        n.on.iter().any(|(_, action)| match action {
            Action::Settings(Do::Put(section, key, _) | Do::Edit(Some(Slot::Text(section, key)))) => {
                changes.contains(&(section.as_str(), key.as_str()))
            }
            _ => false,
        }) || [("bar-size", "height", "icon_size"), ("bar-style", "gap", "shadow")]
            .iter().any(|(id, a, b)| {
                n.key == Some(Key::at(id, true)) && changes.contains(&("bar", a))
                    || n.key == Some(Key::at(id, false)) && changes.contains(&("bar", b))
            }) || match &n.kind {
                Kind::Row(kids) | Kind::Col(kids) | Kind::Stack(kids) => kids.iter().any(|k| changed(k, changes)),
                _ => false,
            }
    }
    for node in nodes {
        if row_title(node).is_some() && changed(node, changes) {
            if let Kind::Row(kids) = &mut node.kind {
                kids.insert(0, blank(Len::Px(6.), 6.).radius(3.).bg(accent)
                    .tip(t!("Đã thay đổi", "Changed from default")));
            }
        } else if let Kind::Row(kids) | Kind::Col(kids) | Kind::Stack(kids) = &mut node.kind {
            mark_changes(kids, changes, accent);
        }
    }
}

fn advanced(s: &Settings, rows: &mut Vec<N>, extra: impl FnOnce() -> Vec<N>) {
    let name = t!("Nâng cao", "Advanced");
    rows.push(row([icon(if s.advanced { "f-chevron-down" } else { "f-chevron-right" }, 14.), text(name, 14., 600)])
        .gap(10.).pad(14., 0., 14., 0.).size(W, 40.).radius(10.).bg(CHIP).hover(CHIP_HOVER)
        .button(name, act(Do::Advanced)));
    if s.advanced {
        rows.push(blank(Len::Px(1.), 16.));
        rows.extend(extra());
    }
}

fn body(cx: &Cx, s: &Settings) -> Vec<N> {
    match s.tab {
        Tab::Hello => hello(cx, s),
        Tab::Bar if s.arrange => bar(cx, s),
        Tab::Bar => bar_style(cx, s),
        Tab::Look => look(cx, s),
        Tab::Walls => walls(cx, s),
        Tab::Pill => pill(cx),
        Tab::Music => music(cx),
        Tab::Alerts => alerts(cx, s),
        Tab::Plugins => match s.plugin.and_then(|id| cx.app.widgets.plugins.iter().find(|p| p.id == id)) {
            Some(p) => plugin(cx, s, p),
            None => plugins(cx),
        },
        Tab::Apps => apps(cx, s),
        Tab::Start => start(cx, s),
        Tab::Ai => ai(cx, s),
        Tab::Clock => clock(cx, s),
        Tab::Memory => memory(cx, s),
        Tab::Sort => vec![],
        Tab::Privacy => privacy(cx),
        Tab::About => about(cx, s),
    }
}

// ---- Mảnh dùng chung ----

/// Một nhóm dòng trong cùng một ô bo góc, có tên ở trên.
fn group(name: &str, rows: Vec<N>) -> N {
    let boxed = col(rows).pad(0.0, 5.0, 0.0, 5.0).bg(TILE).radius(15.0).w(Len::Px(W));
    let mut kids = vec![];
    if !name.is_empty() {
        kids.push(title(name).pad(4.0, 0.0, 0.0, 8.0));
    }
    kids.push(boxed);
    col(kids).pad(0.0, 0.0, 0.0, 20.0)
}

fn note(s: impl Into<String>) -> N {
    let style = TextStyle { lines: 6, line: 1.4, ..TextStyle::new(13.0, 500) };
    Node::new(Kind::Text(s.into(), style)).color(MUTED).w(Len::Px(W - 8.0)).pad(4.0, 0.0, 4.0, 0.0)
}

fn words(name: &str, sub: &str) -> N {
    let mut kids = vec![ellipsis(name, 14.0, 600)];
    if !sub.is_empty() {
        kids.push(ellipsis(sub, 13.0, 500).color(MUTED));
    }
    col(kids).grow()
}

fn line(kids: Vec<N>) -> N {
    row(kids).gap(12.0).pad(15.0, 7.0, 13.0, 7.0).w(Len::Px(W))
}

fn setting(name: &str, sub: &str, right: N) -> N {
    let h = if sub.is_empty() { 44.0 } else { 54.0 };
    line(vec![words(name, sub), right]).h(Len::Px(h))
}

/// Một công tắc quyền quản trị, hiện ở những trang có việc cần nó.
fn admin_switch(cx: &Cx) -> N {
    let on = cx.app.config.permissions.admin;
    if on && cx.app.admin_keys_failed {
        // Bật lại khi đang bật là cài đè bản mới, Windows chỉ hỏi một lần.
        return setting(
            t!("Quyền quản trị", "Administrator rights"),
            t!("Trợ thủ chưa chạy được hoặc đã cũ", "The helper is outdated or did not start"),
            button(t!("Cập nhật", "Update"), put("permissions", "admin", Value::Bool(true))),
        );
    }
    toggle(
        cx,
        t!("Quyền quản trị", "Administrator rights"),
        t!(
            "Dùng phím tắt trong game, đóng app quản trị, dọn RAM sâu. Windows hỏi một lần",
            "Shortcuts in elevated games, closing elevated apps, deep RAM cleanup. Windows asks once",
        ),
        on,
        "permissions",
        "admin",
    )
}

fn onoff(cx: &Cx, name: &str, on: bool, a: Action) -> N {
    row([switch(cx, &format!("settings/{name}"), on)]).center().size(46.0, 30.0).button(name, a)
}

fn monitor_options(cx: &Cx, s: &Settings) -> Option<N> {
    use pilune_core::config::NoticeScreen;
    let monitors = &cx.app.monitors;
    if monitors.len() < 2 { return None; }
    let b = &cx.app.config.bar;
    let i = s.display.min(monitors.len() - 1);
    let mut rows = vec![toggle(cx, t!("Hiện trên màn hình phụ", "Show on other displays"), "", b.other_screens, "bar", "other_screens")];
    let left = monitors.iter().map(|m| m.rect.x).min()?;
    let top = monitors.iter().map(|m| m.rect.y).min()?;
    let width = (monitors.iter().map(|m| m.rect.x + m.rect.w).max()? - left).max(1) as f32;
    let height = (monitors.iter().map(|m| m.rect.y + m.rect.h).max()? - top).max(1) as f32;
    let k = (100. / height).min((W - 48.) / width).min(0.06);
    let mut screens = vec![];
    for (j, m) in monitors.iter().enumerate() {
        let r = m.rect;
        let tile = row([text((j + 1).to_string(), 14., 600)]).center()
            .size((r.w as f32 * k - 4.).max(1.), (r.h as f32 * k - 4.).max(1.))
            .radius(7.).bg(if i == j { cx.theme().accent.alpha(0.6) } else { CHIP })
            .hover(HOVER).button(tf!("Màn hình {}", "Display {}", j + 1), act(Do::Display(j)));
        screens.push(row([tile]).pad((r.x - left) as f32 * k, (r.y - top) as f32 * k, 0., 0.));
    }
    rows.push(row([stack(screens).size(width * k, height * k)]).center().size(W, height * k + 16.));
    let toggle_item = |key: &str, items: &[String], suffix: &str| {
        let old = format!("{}{suffix}", i + 1);
        let stable = cx.app.monitor_key(i);
        let id = if stable.is_empty() { old.clone() } else { format!("{stable}{suffix}") };
        let mut next = items.to_vec();
        next.retain(|v| *v != id && *v != old);
        let on = next.len() == items.len();
        if on { next.push(id); }
        (on, put("bar", key, Value::List(next)))
    };
    let (on, change) = toggle_item("hidden_screens", &b.hidden_screens, "");
    // Luôn còn ít nhất một thanh, nên màn hình cuối cùng có thanh thì hiện Bật và không tắt được.
    let last = cx.app.has_bar(i) && !(0..monitors.len()).any(|j| j != i && cx.app.has_bar(j));
    let title = tf!("Màn hình {} có thanh", "Bar on display {}", i + 1);
    if i == 0 || b.other_screens {
        let note = if last { t!("Cần ít nhất một màn hình có thanh", "Keep the bar on at least one display") } else { "" };
        let change = if last && on { put("bar", "hidden_screens", Value::List(b.hidden_screens.clone())) } else { change };
        rows.push(setting(&title, note, onoff(cx, &title, on || last, change)));
    }
    if cx.app.has_bar(i) {
        let mut chips = vec![];
        for id in b.left.iter().chain(&b.right) {
            if matches!(id.as_str(), "apps" | "status") { continue; }
            let label = cx.app.cluster_name(id);
            let (on, action) = toggle_item("hidden_clusters", &b.hidden_clusters, &format!(":{id}"));
            chips.push(row([cluster_icon(cx, id, 16.), ellipsis(label, 13., 500).grow()])
                .size((W - 44.) / 3., 32.).gap(7.).pad(9., 0., 9., 0.).radius(9.)
                .bg(if on { cx.theme().accent.alpha(0.28) } else { CHIP }).hover(HOVER).button(label, action));
        }
        for line in chips.chunks(3) {
            rows.push(row(line.to_vec()).gap(7.).pad(15., 3., 15., 3.));
        }
    }
    let mode = |name, value, key| (name, b.notices_on == value, choose("bar", "notices_on", key));
    rows.push(toggle(cx, t!("Chỉ hiện app có cửa sổ ở màn hình này", "Only show apps on this display"), "", b.apps_per_screen, "bar", "apps_per_screen"));
    rows.push(setting(t!("Thông báo", "Notifications"), "", segments(cx, t!("Thông báo", "Notifications"), &[
        mode(t!("Tất cả", "All"), NoticeScreen::All, "all"),
        mode(t!("Chính", "Main"), NoticeScreen::Main, "main"),
        mode(t!("Đang dùng", "In use"), NoticeScreen::Active, "active"),
    ])));
    Some(group(t!("Nhiều màn hình", "Multiple displays"), rows))
}
fn toggle(cx: &Cx, name: &str, sub: &str, on: bool, section: &str, key: &str) -> N {
    setting(name, sub, onoff(cx, name, on, put(section, key, Value::Bool(!on))))
}

/// Tổ hợp phím vẽ như phím thật. Nhãn để ô tìm cài đặt tìm được theo tên phím.
fn caps(keys: &[&str]) -> N {
    let cap = |k: &&str| {
        // Phím một chữ thì vuông như phím thật.
        let cap = row([text(*k, 12.0, 600)]).h(Len::Px(24.0));
        let cap = if k.chars().count() == 1 { cap.w(Len::Px(24.0)) } else { cap.pad(8.0, 0.0, 8.0, 0.0) };
        cap.center()
            .radius(7.0)
            .fill(Fill::Fade(vec![(0.0, WHITE.alpha(0.18)), (1.0, WHITE.alpha(0.10))]))
    };
    let mut n = row(keys.iter().map(cap).collect::<Vec<_>>()).gap(4.0);
    n.label = Some(keys.join("+"));
    n
}

fn key_row(cx: &Cx, keys: &[&str], name: &str, sub: &str, on: bool, section: &str, key: &str) -> N {
    let flip = onoff(cx, name, on, put(section, key, Value::Bool(!on)));
    line(vec![words(name, sub), caps(keys).opacity(if on { 1.0 } else { 0.45 }), flip]).h(Len::Px(54.0))
}

/// Chọn một trong vài lựa chọn. Nền của mục đang chọn trượt tới mục mới.
fn segments(cx: &Cx, name: &str, options: &[(&str, bool, Action)]) -> N {
    const H: f32 = 30.0;
    let wide = options
        .iter()
        .map(|o| pilune_ui::layout(cx.ink, &text::<Action>(o.0, 13.0, 600), 400.0, 40.0).rect.w)
        .fold(0.0, f32::max)
        .ceil()
        + 24.0;
    let at = options.iter().position(|o| o.1);
    let mark = at.map(|i| {
        let mark = blank(Len::Px(wide), H - 4.0).bg(WHITE.alpha(0.22)).radius(8.0).key(Key::at("segment", name), Motion::Stretch);
        row([mark]).pad(2.0 + i as f32 * wide, 2.0, 0.0, 0.0)
    });
    let cells = options.iter().map(|(label, on, a)| {
        row([text(*label, 13.0, 600).color(if *on { WHITE } else { MUTED })])
            .size(wide, H)
            .center()
            .radius(8.0)
            .button(format!("{name}: {label}"), a.clone())
    });
    let cells = row(cells.collect::<Vec<_>>()).pad(2.0, 0.0, 2.0, 0.0);
    stack(mark.into_iter().chain([cells]).collect::<Vec<_>>())
        .bg(WHITE.alpha(0.08))
        .radius(10.0)
        .size(wide * options.len() as f32 + 4.0, H)
}

fn button(label: &str, a: Action) -> N {
    small_button(label, a)
}

/// Ô gõ đang mở, kèm nút Lưu (hoặc nhãn tuỳ chọn như "Tiếp").
fn typing(cx: &Cx, s: &Settings, hint: &str, secret: bool) -> N {
    typing_with(cx, s, hint, secret, t!("Lưu", "Save"))
}

fn typing_with(cx: &Cx, s: &Settings, hint: &str, secret: bool, save_label: &str) -> N {
    let field = Node::new(Kind::Input {
        hint: hint.into(),
        style: TextStyle::new(14.0, 500),
        make: |t| act(Do::Typed(t)),
        live: Some(Live { value: s.text.clone(), turn: s.turn, typed: |t| act(Do::Typing(t)), nav: |_| None }),
        secret,
    })
    .grow()
    .key(Key::of("settings-field"), Motion::Slide);
    let field = row([field]).h(Len::Px(34.0)).pad(11.0, 0.0, 11.0, 0.0).bg(BLACK.alpha(0.35)).radius(10.0).grow();
    let save = row([text(save_label, 13.0, 600).color(BLACK)])
        .h(Len::Px(30.0))
        .pad(13.0, 0.0, 13.0, 0.0)
        .center()
        .bg(cx.theme().accent)
        .hover(WHITE.alpha(0.15))
        .radius(9.0)
        .button(save_label, act(Do::Save));
    line(vec![field, save, button(t!("Thôi", "Cancel"), act(Do::Edit(None)))]).gap(8.0).h(Len::Px(50.0))
}

/// Dòng có chữ sửa được: bấm Sửa thì chính dòng đó thành ô gõ.
fn editable(cx: &Cx, s: &Settings, name: &str, value: &str, hint: &str, slot: Slot) -> N {
    if s.editing.as_ref() == Some(&slot) {
        return typing(cx, s, hint, false);
    }
    let shown = if value.is_empty() { hint } else { value };
    setting(name, shown, button(t!("Sửa", "Edit"), act(Do::Edit(Some(slot)))))
}

/// Danh sách có nút bỏ từng dòng và một dòng để thêm.
fn list(cx: &Cx, s: &Settings, items: &[(String, String, Action)], add: &str, hint: &str, slot: Slot) -> Vec<N> {
    let mut rows: Vec<N> = items
        .iter()
        .map(|(name, sub, remove)| {
            let drop = row([icon("f-dismiss", 12.0).color(MUTED)])
                .size(30.0, 30.0)
                .center()
                .radius(9.0)
                .hover(CHIP)
                .button(tf!("Bỏ {name}", "Remove {name}"), remove.clone());
            setting(name, sub, drop)
        })
        .collect();
    if s.editing.as_ref() == Some(&slot) {
        rows.push(typing(cx, s, hint, false));
    } else {
        let plus = row([icon("f-add", 14.0), text(add, 13.0, 600)]).gap(8.0);
        rows.push(
            row([plus])
                .h(Len::Px(40.0))
                .pad(15.0, 0.0, 15.0, 0.0)
                .w(Len::Px(W))
                .radius(10.0)
                .hover(HOVER)
                .button(add, act(Do::Edit(Some(slot)))),
        );
    }
    rows
}

/// Danh sách chữ nằm thẳng trong file cấu hình.
fn plain_list(cx: &Cx, s: &Settings, items: &[String], section: &str, key: &str, add: &str, hint: &str) -> Vec<N> {
    let rows: Vec<_> = items
        .iter()
        .map(|x| (x.clone(), String::new(), act(Do::Remove(section.into(), key.into(), x.clone()))))
        .collect();
    list(cx, s, &rows, add, hint, Slot::Append(section.into(), key.into()))
}

fn cluster_icon(cx: &Cx, id: &str, size: f32) -> N {
    if id == settings::STATUS_ID {
        return icon("f-wifi-1", size);
    }
    super::widget::badge(cx, id, size)
}

// ---- Bắt đầu ----

fn hello_tool_name(t: Tool) -> &'static str {
    match t {
        Tool::Claude => "Claude Code",
        Tool::Codex => "Codex",
        Tool::Antigravity => "Antigravity",
        Tool::OpenCode => "OpenCode",
        Tool::Other => t!("Công cụ khác", "Other tools"),
    }
}

/// Ô nơi xem thời tiết, dùng chung cho trang Bắt đầu và trang Lịch và thời tiết.
fn weather_rows(cx: &Cx, s: &Settings) -> Vec<N> {
    let c = &cx.app.config;
    let st = &cx.app.widgets.online;
    let mut rows = vec![];
    if s.editing == Some(Slot::City) {
        rows.push(typing(cx, s, t!("Gõ tên thành phố, ví dụ Hà Nội", "Enter a city, e.g. Hanoi"), false));
    } else if c.weather.place.is_empty() {
        rows.push(setting(
            t!("Nơi xem thời tiết", "Weather location"),
            t!("Nhập thành phố một lần cho thời tiết, không khí và giờ mặt trời", "Choose a city once for weather, air quality and sunrise"),
            button(t!("Chọn", "Choose"), act(Do::Edit(Some(Slot::City)))),
        ));
    } else {
        rows.push(setting(
            t!("Nơi xem thời tiết", "Weather location"),
            &c.weather.place,
            row([
                button(t!("Chọn lại", "Change"), act(Do::Edit(Some(Slot::City)))),
                button(t!("Xoá", "Delete"), choose("weather", "place", "")),
            ])
            .gap(8.0),
        ));
    }
    if st.city_searching {
        rows.push(line(vec![text(t!("Đang tìm thành phố…", "Finding cities…"), 13.0, 500).color(MUTED)]).h(Len::Px(36.0)));
    } else if let Some(err) = &st.city_err {
        rows.push(line(vec![ellipsis(tf!("Không tìm được: {err}", "Search failed: {err}"), 13.0, 500).color(WARN)]).h(Len::Px(36.0)));
    } else if !st.city_hits.is_empty() {
        for (i, h) in st.city_hits.iter().enumerate() {
            let sub = match (h.region.is_empty() || h.region == h.name, h.country.is_empty()) {
                (false, false) => format!("{}, {}", h.region, h.country),
                (false, true) => h.region.clone(),
                (true, false) => h.country.clone(),
                (true, true) => format!("{:.2}, {:.2}", h.lat, h.lon),
            };
            rows.push(setting(
                &h.name,
                &sub,
                button(
                    t!("Chọn", "Choose"),
                    Action::Widget(pilune_core::widget::Do::Online(
                        pilune_core::widget::online::Do::CityPick(i),
                    )),
                ),
            ));
        }
    } else if st.city_searched {
        rows.push(line(vec![text(t!("Không tìm thấy nơi nào khớp.", "No places found."), 13.0, 500).color(MUTED)]).h(Len::Px(36.0)));
    }
    rows
}

fn hello(cx: &Cx, s: &Settings) -> Vec<N> {
    let app = cx.app;
    let c = &app.config;
    let edge = |name, e: Edge, key| (name, c.bar.position == e, choose("bar", "position", key));
    let shape = |name, v: BarShape, key| (name, c.pill.shape == v, choose("pill", "shape", key));

    let mut tools: Vec<Tool> = vec![];
    for q in &app.quotas {
        if !tools.contains(&q.tool) {
            tools.push(q.tool);
        }
    }
    let ai_sub = if tools.is_empty() {
        t!("Chưa thấy công cụ AI nào trên máy", "No AI tools found").to_string()
    } else {
        let names: Vec<&str> = tools.iter().map(|&t| hello_tool_name(t)).collect();
        tf!("Đã thấy {}", "{} found", names.join(", "))
    };
    let ai_right = if tools.is_empty() {
        button(t!("AI và GitHub", "AI and GitHub"), act(Do::Open(Tab::Ai)))
    } else {
        row(tools.iter().map(|&t| tool_logo(t, 18.0)).collect::<Vec<_>>()).gap(8.0)
    };

    let mut quick = vec![
        setting(
            t!("Vị trí thanh", "Bar position"),
            "",
            segments(cx, t!("Vị trí", "Position"), &[edge(t!("Trên", "Top"), Edge::Top, "top"), edge(t!("Dưới", "Bottom"), Edge::Bottom, "bottom")]),
        ),
        setting(
            t!("Dáng của pill", "Pill shape"),
            t!("Notch dính liền mép màn hình như MacBook", "Attach the notch to the screen edge like a MacBook"),
            segments(cx, t!("Dáng", "Shape"), &[shape(t!("Nổi", "Floating"), BarShape::Floating, "floating"), shape("Notch", BarShape::Notch, "notch")]),
        ),
        setting(
            t!("Chạy cùng Windows", "Start with Windows"),
            "",
            onoff(cx, t!("Chạy cùng Windows", "Start with Windows"), app.autostart, Action::Autostart(!app.autostart)),
        ),
    ];
    quick.extend(weather_rows(cx, s));
    quick.push(setting(t!("Công cụ AI", "AI tools"), &ai_sub, ai_right));

    let tips = [
        (t!("Trỏ vào pill", "Hover over the pill"), t!("Mở bảng chính với nhạc, hẹn giờ, lịch và thông báo", "Open the panel for music, timers, calendar and alerts")),
        (t!("Phím Win", "Win key"), t!("Mở Start để tìm app, dự án và file", "Open Start to find apps, projects and files")),
        ("Alt+Tab", t!("Chuyển nhanh cửa sổ, có hình xem trước và gõ để lọc", "Switch windows with previews and type to filter")),
        (t!("Bấm phải vào pill", "Right-click the pill"), t!("Chỉnh pill và notch, mở Cài đặt hoặc hiện taskbar của Windows", "Edit the pill and notch, open settings or show the Windows taskbar")),
    ]
    .map(|(title, sub)| line(vec![words(title, sub)]).h(Len::Px(48.0)))
    .into();

    let done = row([text(t!("Xong", "Done"), 14.0, 600).color(BLACK)])
        .h(Len::Px(36.0))
        .pad(24.0, 0.0, 24.0, 0.0)
        .center()
        .bg(cx.theme().accent)
        .hover(WHITE.alpha(0.15))
        .radius(10.0)
        .button(t!("Xong", "Done"), act(Do::Close));

    let mut out = vec![
        screen_map(cx),
        title(t!("Bạn muốn chỉnh gì?", "What do you want to change?")).pad(4.0, 0.0, 0.0, 8.0),
        tiles(vec![
            goal("k-clock-alarm", t!("Dáng pill hoặc notch", "Pill or notch shape"), t!("Nổi, dính mép, vị trí", "Floating, attached, position"), Do::Open(Tab::Pill)),
            goal("k-puzzle-piece", t!("Thêm, bớt tiện ích", "Add or remove widgets"), t!("Kéo thả trên thanh", "Drag them on the bar"), Do::Widgets),
            goal("k-apps-list", t!("Kích cỡ và tự ẩn thanh", "Bar size and hiding"), t!("Chiều cao, trên hoặc dưới", "Height, top or bottom"), Do::Open(Tab::Bar)),
            goal("k-paint-brush", t!("Màu, chủ đề, cỡ chữ", "Colors, theme, text size"), t!("Cả ngôn ngữ và chuyển động", "Language and motion too"), Do::Open(Tab::Look)),
            goal("f-alert", t!("Thông báo trên pill", "Alerts on the pill"), t!("Thời gian hiện, chặn app", "Duration, muted apps"), Do::Open(Tab::Alerts)),
            goal("i-windows11", t!("Phím tắt", "Shortcuts"), t!("Phím Win, Alt+Tab, chụp ảnh", "Win key, Alt+Tab, screenshots"), Do::Open(Tab::Start)),
        ]),
        group(t!("Chỉnh nhanh", "Quick settings"), quick),
        group(t!("Bốn thao tác hay dùng", "Four quick actions"), tips),
    ];
    if s.hello {
        out.push(row([done]).w(Len::Px(W)).justify(Align::End));
    }
    out
}

/// Một việc hay chỉnh ở trang Tổng quan, bấm là tới đúng chỗ.
fn goal(image: &'static str, name: &str, sub: &str, to: Do) -> N {
    row([icon(image, 22.0), words(name, sub), icon("f-chevron-right", 14.0).color(MUTED)])
        .gap(12.0)
        .align(Align::Center)
        .size((W - GAP) * 0.5, 58.0)
        .pad(14.0, 0.0, 12.0, 0.0)
        .radius(14.0)
        .bg(TILE)
        .hover(HOVER)
        .button(name, act(to))
}

/// Màn hình thu nhỏ theo đúng cấu hình đang dùng: bấm vào phần nào thì tới trang chỉnh phần đó.
fn screen_map(cx: &Cx) -> N {
    const H: f32 = 172.0;
    const BAR: f32 = 36.0;
    let theme = cx.theme();
    let pill_cx = cx.for_pill();
    let floating = cx.app.config.pill.shape == BarShape::Floating;
    let at = |n: N, below: bool| row([n]).size(W, H).justify(Align::Center).align(if below { Align::End } else { Align::Start });
    let part = |image: &'static str, label: &str, tip: &str, to: Do| {
        row([icon(image, 16.0), text(label, 13.0, 600)])
            .gap(7.0)
            .center()
            .h(Len::Px(BAR))
            .pad(12.0, 0.0, 12.0, 0.0)
            .radius(BAR * 0.5)
            .hover(CHIP_HOVER)
            .button(tip, act(to))
    };
    let island = |kids: Vec<N>| {
        let n = row(kids).h(Len::Px(BAR)).radius(BAR * 0.5);
        if floating { n.fill(Fill::Fade(vec![(0.0, theme.top), (1.0, theme.deep)])) } else { n }
    };
    let wall = match &theme.backdrop {
        Some(p) => Fill::Pic(p.clone()),
        None => Fill::Down(vec![(0.0, theme.top), (H, theme.deep)]),
    };
    let left = island(vec![
        part("i-windows11", "Start", t!("Chỉnh Start và phím tắt", "Edit Start and shortcuts"), Do::Open(Tab::Start)),
        part("k-apps", t!("Ứng dụng", "Apps"), t!("Chỉnh ứng dụng trên thanh", "Edit apps on the bar"), Do::Open(Tab::Apps)),
    ]);
    let right = island(vec![
        part("k-puzzle-piece", t!("Tiện ích", "Widgets"), t!("Chỉnh tiện ích trên thanh", "Edit widgets on the bar"), Do::Widgets),
        part("k-calendar", t!("Giờ", "Clock"), t!("Chỉnh đồng hồ và lịch", "Edit the clock and calendar"), Do::Open(Tab::Clock)),
    ]);
    let edge = if floating { 10.0 } else { 0.0 };
    let ends = row([left, space(), right]).align(Align::Center).size(W, BAR + edge * 2.0).pad(edge, 0.0, edge, 0.0);
    let ends = if floating {
        ends
    } else {
        ends.fill(match &theme.strip {
            Some(p) => Fill::Pic(p[usize::from(cx.below())].clone()),
            None => Fill::Color(BLACK.alpha(0.55)),
        })
    };
    let name = if floating { "Pill" } else { "Notch" };
    let pill = part("k-clock-alarm", name, t!("Chỉnh pill và notch", "Edit the pill and notch"), Do::Open(Tab::Pill)).w(Len::Px(116.0));
    let pill = if floating {
        row([pill.bg(theme.deep)]).pad(0.0, edge, 0.0, edge)
    } else {
        let square = if pill_cx.below() { Align::End } else { Align::Start };
        let cap = row([blank(Len::Px(116.0), 14.0).bg(BLACK)]).size(116.0, BAR).align(square);
        stack([cap, pill.bg(BLACK).radius(13.0)])
    };
    let middle = row([part("k-image", t!("Hình nền", "Wallpaper"), t!("Đổi hình nền", "Change the wallpaper"), Do::Open(Tab::Walls)).bg(BLACK.alpha(0.45))]).size(W, H).center();
    let map = stack([blank(Len::Px(W), H).fill(wall), middle, at(ends, cx.below()), at(pill, pill_cx.below())]);
    col([map.size(W, H).radius(16.0)]).pad(0.0, 0.0, 0.0, 18.0)
}

// ---- Thanh ----

const MODEL_H: f32 = 148.0;
const GAP: f32 = 10.0;

/// Mô hình thu nhỏ của thanh thật: kéo để đổi chỗ, kéo ra ngoài để bỏ, bấm để chọn.
fn model(cx: &Cx, s: &Settings) -> N {
    const PILL: f32 = 58.0;
    const STATUS: f32 = 74.0;
    let (left, right) = cx.app.bar_order();
    let walls = left.contains(&"wallpaper");
    let left: Vec<WidgetId> = left.into_iter().filter(|id| *id != "wallpaper").collect();
    // Đang kéo ra ngoài thì vẫn tính chỗ của nó, để các ô khác không phình ra.
    let out = usize::from(cx.app.sorting.as_ref().is_some_and(|x| x.away));
    let count = (left.len() + right.len() + out + usize::from(walls)).max(1) as f32;
    let cell = ((W - 20.0 - PILL - STATUS) / count).clamp(30.0, 84.0);
    let missing = missing(cx, &left, &right);

    let chip = |id: WidgetId| {
        let name = cx.app.cluster_name(id).to_string();
        let on = s.picked == Some(id);
        let carried = cx.app.sorting.as_ref().is_some_and(|x| x.id == id);
        let hidden = missing.iter().any(|m| m.0 == id);
        let icon_size = if id == "apps" { cx.app.bar_icon().min(28.) } else { 20. };
        let mut kids = vec![cluster_icon(cx, id, icon_size)];
        if cell >= 52.0 {
            kids.push(ellipsis(&name, 11.0, 500).color(if on { WHITE } else { MUTED }).max_w(cell - 6.0));
        }
        let n = col(kids)
            .gap(5.0)
            .center()
            .size(cell - 4.0, if cell >= 52.0 { 54.0 + (cx.app.bar_height() - 34.) * 0.5 } else { 36.0 })
            .radius(12.0)
            .hover(HOVER)
            .opacity(if carried { 0.3 } else if hidden { 0.45 } else { 1.0 })
            .button(&name, act(Do::Pick(if on { None } else { Some(id) })))
            .key(Key::at("order", id), Motion::Slide);
        let n = if on { n.bg(cx.theme().accent.alpha(0.24)) } else { n.bg(WHITE.alpha(0.07)) };
        if cell >= 52.0 { n } else { n.tip(name) }
    };
    let drag = |id: WidgetId| {
        chip(id).sort(settings::code(id), Some(|id, step| act(Do::Sort { id, step, bar: false })))
    };

    let label = s.wheel_preview.filter(|_| cx.app.config.bar.wheel)
        .map_or_else(|| "Pill".to_string(), |v| format!("{v}%"));
    let pill = row([text(label, 12.0, 600).color(MUTED)]).size(PILL - 8.0, 30.0).center().radius(15.0).bg(BLACK.alpha(0.55)).hover(CHIP_HOVER)
        .button(Tab::Pill.name(), act(Do::Open(Tab::Pill))).tip(Tab::Pill.name());
    let status_in_corner = cx.app.side_of(settings::STATUS_ID).is_none();
    let time = format!("{:02}:{:02}", cx.app.clock.hour, cx.app.clock.minute);
    let corner_slot = if status_in_corner {
        let on = s.picked == Some(settings::STATUS_ID);
        let carried = cx.app.sorting.as_ref().is_some_and(|x| x.id == settings::STATUS_ID);
        let n = row([icon("f-wifi-1", 14.0).color(if on { WHITE } else { MUTED }), text(time, 12.0, 600).color(if on { WHITE } else { MUTED })])
            .gap(6.0)
            .size(STATUS - 4.0, 54.0)
            .center()
            .radius(12.0)
            .hover(HOVER)
            .opacity(if carried { 0.3 } else { 1.0 })
            .button(t!("Trạng thái", "Status"), act(Do::Pick(if on { None } else { Some(settings::STATUS_ID) })))
            .key(Key::at("order", settings::STATUS_ID), Motion::Slide)
            .sort(settings::code(settings::STATUS_ID), Some(|id, step| act(Do::Sort { id, step, bar: false })));
        if on { n.bg(cx.theme().accent.alpha(0.24)) } else { n.bg(WHITE.alpha(0.07)) }
    } else {
        row([text(t!("Góc phải", "Right corner"), 11.0, 500).color(MUTED)])
            .size(STATUS - 4.0, 54.0)
            .center()
            .radius(12.0)
            .bg(WHITE.alpha(0.04))
            .sort(RIGHT_END, None)
    };
    let mut kids: Vec<N> = vec![];
    kids.extend(walls.then(|| chip("wallpaper")));
    kids.push(blank(Len::Fill(1.0), 1.0));
    if left.is_empty() {
        kids.push(row([text(t!("Kéo vào đây", "Drop here"), 12.0, 500).color(MUTED)]).size(92.0, 54.0).center().sort(LEFT_END, None));
    }
    kids.extend(left.iter().map(|&id| drag(id)));
    kids.push(row([pill]).size(PILL, 54.0).center());
    kids.extend(right.iter().map(|&id| drag(id)));
    kids.push(blank(Len::Fill(1.0), 1.0));
    kids.push(corner_slot);
    let strip = row(kids).gap(0.0).align(Align::Center).size(W, 74.0).pad(10.0, 0.0, 6.0, 0.0).radius(18.0).bg(TILE);
    let strip = if cx.app.config.bar.wheel {
        strip.wheel(|n| act(Do::PreviewWheel(n)))
    } else { strip };
    col([strip, about_picked(cx, s, &missing)]).pad(PAD, 2.0, PAD, 0.0).w(Len::Px(SIZE.0 - SIDE_W)).h(Len::Px(MODEL_H))
}

/// Các cụm có trong hàng mà thanh không hiện, kèm lý do.
fn missing(cx: &Cx, left: &[WidgetId], right: &[WidgetId]) -> Vec<(WidgetId, &'static str)> {
    let shown = super::bar(cx, cx.screen_w(), pilune_ui::layout(cx.ink, &super::pill(cx), cx.screen_w(), 100.0).rect.w);
    left.iter()
        .chain(right)
        .map(|&id| (id, Cluster::of(id)))
        .filter(|(_, c)| !shown.iter().any(|x| x.0 == *c))
        .map(|(id, c)| (id, if c.shows(cx) { t!("đang ẩn vì thanh hết chỗ", "hidden because the bar is full") } else { t!("chưa có gì để hiện", "nothing to show yet") }))
        .collect()
}

/// Dòng dưới mô hình: việc làm được với cụm đang chọn, cụm nào đang ẩn, hoặc cách dùng.
fn about_picked(cx: &Cx, s: &Settings, missing: &[(WidgetId, &'static str)]) -> N {
    let base = |kids: Vec<N>| row(kids).gap(8.0).align(Align::Center).h(Len::Px(52.0)).pad(4.0, 0.0, 0.0, 0.0).w(Len::Px(W));
    let picked_side = s.picked.and_then(|id| {
        if id == settings::STATUS_ID {
            Some((id, cx.app.side_of(id)))
        } else {
            cx.app.side_of(id).map(|side| (id, Some(side)))
        }
    });
    let Some((id, side)) = picked_side else {
        let full: Vec<&str> =
            missing.iter().filter(|m| Cluster::of(m.0).shows(cx)).map(|m| cx.app.cluster_name(m.0)).collect();
        let who = if full.len() > 2 { tf!("{} cụm mờ ở trên", "{} dimmed clusters above", full.len()) } else { full.join(t!(" và ", " and ")) };
        return base(vec![if full.is_empty() {
            ellipsis(t!("Kéo để đổi chỗ, kéo ra ngoài để bỏ. Kéo ngay trên thanh thật cũng được.", "Drag to move, drag out to remove. You can also drag on the bar."), 13.0, 500).color(MUTED)
        } else {
            ellipsis(tf!("Thanh hết chỗ nên đang ẩn {who}. Bỏ bớt, hoặc kéo lại gần pill.", "Bar full. Remove some items or move {who} closer to the pill."), 13.0, 500).color(WARN)
        }]);
    };
    let why = missing.iter().find(|m| m.0 == id).map(|m| m.1);
    let place = match side {
        Some(Side::Left) => t!("bên trái pill", "left of pill"),
        Some(Side::Right) => t!("bên phải pill", "right of pill"),
        None => t!("góc phải mặc định", "default right corner"),
    };
    let mut kids = vec![col([
        ellipsis(cx.app.cluster_name(id), 14.0, 600),
        ellipsis(why.unwrap_or(place), 13.0, 500).color(if why.is_some() { WARN } else { MUTED }),
    ])
    .grow()];
    let parts = cx.app.bar_parts(id);
    kids.extend((parts.len() > 1).then(|| {
        let chips = parts.into_iter().map(|(part, on)| {
            let name = super::cards::part_name(part);
            let n = row([text(name, 13.0, 600).color(if on { WHITE } else { MUTED })])
                .h(Len::Px(28.0))
                .pad(11.0, 0.0, 11.0, 0.0)
                .center()
                .radius(9.0)
                .hover(HOVER);
            let n = if on { n.bg(cx.theme().accent.alpha(0.3)) } else { n };
            let label = if on { tf!("Ẩn {name} trên thanh", "Hide {name} on bar") } else { tf!("Hiện {name} trên thanh", "Show {name} on bar") };
            n.button(label, act(Do::Part(id, part)))
        });
        row(chips.collect::<Vec<_>>()).gap(2.0).pad(2.0, 0.0, 2.0, 0.0).h(Len::Px(32.0)).align(Align::Center).radius(11.0).bg(WHITE.alpha(0.07))
    }));
    if id == settings::STATUS_ID {
        match side {
            Some(Side::Left) => {
                kids.push(button(t!("Sang bên phải", "Move right"), act(Do::Place(id, Some(Side::Right)))));
                kids.push(button(t!("Về góc phải", "Back to right corner"), act(Do::Place(id, None))));
            }
            Some(Side::Right) => {
                kids.push(button(t!("Sang bên trái", "Move left"), act(Do::Place(id, Some(Side::Left)))));
                kids.push(button(t!("Về góc phải", "Back to right corner"), act(Do::Place(id, None))));
            }
            None => {
                kids.push(button(t!("Sang bên trái", "Move left"), act(Do::Place(id, Some(Side::Left)))));
                kids.push(button(t!("Sang bên phải", "Move right"), act(Do::Place(id, Some(Side::Right)))));
            }
        }
    } else {
        if id != "wallpaper"
            && let Some(side) = side
        {
            let (name, to) = if side == Side::Left { (t!("Sang bên phải", "Move right"), Side::Right) } else { (t!("Sang bên trái", "Move left"), Side::Left) };
            kids.push(button(name, act(Do::Place(id, Some(to)))));
        }
        kids.push(button(t!("Bỏ khỏi thanh", "Remove from bar"), act(Do::Place(id, None))));
    }
    base(kids)
}

/// Tên kho, ô tìm và các nhóm. Đứng yên dưới mô hình của thanh, chỉ danh sách bên dưới cuộn. Trả về cả chiều cao.
fn store_head(s: &Settings) -> (N, f32) {
    let field = Node::new(Kind::Input {
        hint: t!("Tìm tiện ích", "Find widgets").into(),
        style: TextStyle::new(14.0, 500),
        make: |t| act(Do::Query(t)),
        live: Some(Live { value: s.query.clone(), turn: s.turn, typed: |t| act(Do::Query(t)), nav: |_| None }),
        secret: false,
    })
    .grow()
    .key(Key::of("settings-search"), Motion::Slide);
    let field = row([icon("f-search", 15.0).color(MUTED), field])
        .gap(8.0)
        .align(Align::Center)
        .size(236.0, 34.0)
        .pad(11.0, 0.0, 11.0, 0.0)
        .bg(BLACK.alpha(0.35))
        .radius(10.0);
    let mut kids = vec![row([text(t!("Kho tiện ích", "Widget gallery"), 16.0, 600).grow(), field]).align(Align::Center).size(W, 40.0).pad(4.0, 0.0, 0.0, 0.0)];
    let mut h = 40.0 + 10.0;
    if s.query.trim().is_empty() {
        let chip = |label: &str, g: Option<Group>| {
            let on = s.group == g;
            let n = row([text(label, 13.0, 600).color(if on { WHITE } else { MUTED })])
                .h(Len::Px(30.0))
                .pad(12.0, 0.0, 12.0, 0.0)
                .center()
                .radius(15.0)
                .hover(HOVER)
                .key(Key::at("group", label), Motion::Stretch);
            (if on { n.bg(WHITE.alpha(0.16)) } else { n }).button(label, act(Do::Group(g)))
        };
        let mut chips = vec![chip(t!("Tất cả", "All"), None)];
        chips.extend(Group::ALL.map(|g| chip(g.name(), Some(g))));
        kids.push(row(chips).gap(4.0).pad(0.0, 6.0, 0.0, 0.0).h(Len::Px(36.0)));
        h += 36.0;
    }
    (col(kids).pad(PAD, 0.0, PAD, 0.0).w(Len::Px(SIZE.0 - SIDE_W)).h(Len::Px(h)), h)
}

fn bar(cx: &Cx, s: &Settings) -> Vec<N> {
    let side = roomier(cx);
    let in_pill = |id| cx.app.tile_page(id).is_some();
    let mut out = vec![];
    if s.query.trim().is_empty() {
        let held = ALL.iter().filter(|i| in_pill(i.id) && s.group.is_none_or(|g| g == i.group)).count();
        if held > 0 {
            let words = text(tf!("{held} tiện ích đã nằm sẵn trong pill nên không lặp lại ở đây.", "{held} widgets already in the pill are hidden here."), 13.0, 500).color(MUTED).grow();
            out.push(
                row([words, button(t!("Tuỳ chỉnh pill", "Customize pill"), act(Do::Tiles(None)))])
                    .gap(12.0)
                    .align(Align::Center)
                    .size(W, 46.0)
                    .pad(14.0, 0.0, 8.0, 0.0)
                    .radius(13.0)
                    .bg(WHITE.alpha(0.04)),
            );
            out.push(blank(Len::Px(1.0), 14.0));
        }
        let mut remaining = if s.group.is_none() && !s.advanced { 4 } else { usize::MAX };
        for g in Group::ALL.into_iter().filter(|g| s.group.is_none_or(|x| x == *g)) {
            let list: Vec<N> = ALL
                .iter()
                .filter(|i| i.group == g && !in_pill(i.id))
                .take(remaining)
                .map(|i| tile(cx, side, i.id, i.name, i.about))
                .collect();
            if !list.is_empty() {
                remaining -= list.len();
                out.push(title(g.name()).pad(4.0, 0.0, 0.0, 8.0));
                out.push(tiles(list));
            }
        }
        if s.group.is_none() {
            let name = if s.advanced { t!("Thu gọn", "Show fewer") } else { t!("Xem tất cả tiện ích", "Show all widgets") };
            out.push(button(name, act(Do::Advanced)));
            out.push(blank(Len::Px(1.), 12.));
        }
        let plus = row([icon("f-plug-connected", 15.0), text(t!("Xem thêm plugin", "More plugins"), 13.0, 600)]).gap(8.0);
        out.push(plus.h(Len::Px(34.0)).pad(13.0, 0.0, 13.0, 0.0).align(Align::Center).radius(10.0).bg(CHIP).hover(HOVER).button(t!("Xem thêm plugin", "More plugins"), act(Do::Open(Tab::Plugins))));
        return out;
    }
    let plugins = cx.app.widgets.plugins.iter().filter(|p| settings::fits(&s.query, &p.name, &p.about).is_some());
    let mut found: Vec<N> = settings::search(&s.query).into_iter().map(|i| tile(cx, side, i.id, i.name, i.about)).collect();
    found.extend(plugins.map(|p| tile(cx, side, p.id, &p.name, &p.about)));
    out.push(blank(Len::Px(1.0), 8.0));
    out.push(if found.is_empty() { note(t!("Không có tiện ích nào như vậy.", "No widgets found.")) } else { tiles(found) });
    out
}

/// Các ô xếp hai cột.
fn tiles(list: Vec<N>) -> N {
    let mut rows = vec![];
    let mut list = list.into_iter().peekable();
    while list.peek().is_some() {
        rows.push(row(list.by_ref().take(2).collect::<Vec<_>>()).gap(GAP));
    }
    col(rows).gap(GAP).pad(0.0, 0.0, 0.0, 20.0)
}

/// Một tiện ích trong kho: bấm là đặt lên thanh hoặc bỏ xuống. Thứ đã ở trong pill thì dẫn sang trang Pill.
fn tile(cx: &Cx, side: Side, id: WidgetId, name: &str, about: &str) -> N {
    let on = cx.app.side_of(id).is_some();
    let in_pill = !on && cx.app.tile_page(id).is_some();
    let plugin = cx.app.widgets.plugins.iter().find(|p| p.id == id);
    let about = if in_pill { t!("Đang ở trong pill", "In pill") } else { plugin.map(plugin_level).unwrap_or(about) };
    let accent = cx.theme().accent;
    let image = if on { "f-checkmark" } else if in_pill { "f-chevron-right" } else { "f-add" };
    let mark = row([icon(image, 13.0).color(if on { BLACK } else { WHITE })])
        .size(24.0, 24.0)
        .center()
        .radius(12.0)
        .bg(if on { accent } else { CHIP });
    let style = TextStyle { lines: 2, line: 1.3, ..TextStyle::new(12.5, 500) };
    let words = col([ellipsis(name, 14.0, 600), Node::new(Kind::Text(about.into(), style)).color(MUTED)]).gap(1.0).grow();
    // Plugin còn thiếu khoá thì mở trang của nó để điền trước.
    let setup = plugin.is_some_and(|p| p.state == PluginState::NeedsSetup);
    let click = match (on, setup) {
        (true, _) => Do::Place(id, None),
        _ if in_pill => Do::Tiles(Some(id)),
        (false, true) => Do::Plugin(Some(id)),
        (false, false) => Do::Place(id, Some(side)),
    };
    let label = if on {
        tf!("Bỏ {name} khỏi thanh", "Remove {name} from bar")
    } else if in_pill {
        tf!("{name} trong pill", "{name} in pill")
    } else {
        tf!("Đặt {name} lên thanh", "Add {name} to bar")
    };
    row([cluster_icon(cx, id, 25.0), words, mark])
        .gap(12.0)
        .align(Align::Center)
        .size((W - GAP) * 0.5, 72.0)
        .pad(14.0, 0.0, 12.0, 0.0)
        .radius(15.0)
        .bg(if on { accent.alpha(0.15) } else { TILE })
        .hover(HOVER)
        .button(label, act(click))
}

/// Bên còn nhiều chỗ trống hơn, để tiện ích mới thêm không bị ẩn ngay. Phải đo cả thanh nên mỗi trang chỉ hỏi một lần.
fn roomier(cx: &Cx) -> Side {
    let w = cx.screen_w();
    let status_in_corner = cx.app.side_of(settings::STATUS_ID).is_none();
    let shown = super::bar(cx, w, pilune_ui::layout(cx.ink, &super::pill(cx), w, 100.0).rect.w);
    let inner = || shown.iter().filter(|x| x.0 != Cluster::Walls && (!status_in_corner || x.0 != Cluster::Status));
    let left = inner().map(|x| x.1.x).fold(w * 0.5, f32::min);
    let end = if status_in_corner {
        shown.iter().find(|x| x.0 == Cluster::Status).map_or(w, |x| x.1.x)
    } else {
        w
    };
    let right = end - inner().map(|x| x.1.x + x.1.w).fold(w * 0.5, f32::max);
    if left > right { Side::Left } else { Side::Right }
}

// ---- Giao diện ----

/// Đã bật kính mờ mà Windows chưa cho hiện: nói vì sao và mở đúng trang để bật.
fn glass_help(why: GlassBlock) -> N {
    let open = |page| button(t!("Mở cài đặt Windows", "Windows settings"), Action::Sys(page));
    let (name, sub, right) = match why {
        GlassBlock::Unsupported => (
            t!("Windows này không hỗ trợ kính mờ.", "Frosted glass is unavailable."),
            t!("Pilune đang dùng Theo hình nền.", "Pilune uses wallpaper colors."),
            row([]),
        ),
        GlassBlock::Transparency => (
            t!("Windows đang tắt hiệu ứng trong suốt", "Windows transparency is off"),
            t!("Bật Transparency effects, kính mờ sẽ chạy ngay", "Enable transparency effects for frosted glass"),
            open(Sys::SettingsColors),
        ),
        GlassBlock::Saver => (
            t!("Windows đang tiết kiệm pin", "Battery saver is on"),
            t!("Cắm sạc hoặc tắt tiết kiệm pin, kính mờ sẽ chạy lại", "Plug in or disable battery saver to restore frosted glass"),
            open(Sys::SettingsPower),
        ),
        GlassBlock::Remote => (
            t!("Đang dùng máy qua Remote Desktop", "Remote Desktop active"),
            t!("Kính mờ tự chạy lại khi bạn ngồi ở chính máy này", "Frosted glass resumes when you return to this PC"),
            row([]),
        ),
    };
    let words = col([ellipsis(name, 14.0, 600).color(WARN), ellipsis(sub, 13.0, 500).color(MUTED)]).align(Align::Start).grow();
    line(vec![words, right]).h(Len::Px(54.0))
}

fn fmt_count(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().enumerate() {
        let rem = s.len() - i;
        if i > 0 && rem.is_multiple_of(3) {
            out.push(if pilune_core::lang::english() { ',' } else { '.' });
        }
        out.push(ch);
    }
    out
}

/// Chiều cao thẻ trong Kho chủ đề: đủ cho hình xem trước, tên và tác giả.
const CATALOG_CARD_H: f32 = 104.0;

/// Một thẻ xem trước chủ đề dạng thanh Pilune thu nhỏ: chỉ vài `Node` tô màu, không ảnh, không cửa sổ phụ.
#[allow(clippy::too_many_arguments)]
fn theme_card(
    cx: &Cx,
    id: String,
    name: &str,
    author: Option<&str>,
    top: Color,
    deep: Color,
    accent: Color,
    is_wallpaper: bool,
    active: bool,
    card_w: f32,
) -> N {
    let (top, deep, accent) = if is_wallpaper {
        (top, deep, accent)
    } else {
        let (t, _) = look::clamp_bg(top);
        let (d, _) = look::clamp_bg(deep);
        (t, d, look::clamp_accent(accent, t, d))
    };
    let preview_w = (card_w - 14.0).max(80.0);
    let preview_h = 52.0;
    let canvas_fill = if is_wallpaper {
        match &cx.theme().backdrop {
            Some(p) => Fill::Pic(p.clone()),
            None => Fill::Down(vec![(0.0, mix_color(top, WHITE, 0.08)), (preview_h, deep)]),
        }
    } else {
        Fill::Down(vec![
            (0.0, mix_color(deep, Color::rgb(0x3a3f4b), 0.34)),
            (preview_h, mix_color(deep, Color::rgb(0x1f222a), 0.28)),
        ])
    };
    let dot = |sz: f32, col: Color| blank(Len::Px(sz), sz).bg(col).radius(sz * 0.5);
    let island_fill = Fill::Fade(vec![(0.0, top), (1.0, deep)]);
    let left_island = row([dot(4.5, WHITE.alpha(0.85)), dot(4.5, WHITE.alpha(0.5))])
        .gap(3.5)
        .h(Len::Px(12.0))
        .pad(5.0, 0.0, 5.0, 0.0)
        .center()
        .fill(island_fill.clone())
        .radius(6.0);
    let mini_pill = row([
        dot(5.0, accent),
        blank(Len::Px(22.0), 2.5).bg(WHITE.alpha(0.82)).radius(1.25),
    ])
    .gap(4.0)
    .size(48.0, 12.0)
    .center()
    .fill(Fill::Down(vec![(0.0, top), (12.0, deep)]))
    .radius(6.0);
    let right_island = row([dot(4.5, WHITE.alpha(0.7)), dot(4.5, WHITE.alpha(0.85))])
        .gap(3.5)
        .h(Len::Px(12.0))
        .pad(5.0, 0.0, 5.0, 0.0)
        .center()
        .fill(island_fill)
        .radius(6.0);
    let bar_strip = row([left_island, mini_pill, right_island]).gap(4.0).justify(Align::Center).w(Len::Px(preview_w));
    let mini_card = row([
        blank(Len::Px(24.0), 6.0).bg(WHITE.alpha(0.14)).radius(3.0),
        space(),
        blank(Len::Px(18.0), 4.0).bg(accent).radius(2.0),
    ])
    .size(preview_w - 22.0, 16.0)
    .pad(6.0, 0.0, 6.0, 0.0)
    .fill(Fill::Down(vec![(0.0, top), (16.0, deep)]))
    .radius(6.0);
    let preview = stack([
        blank(Len::Px(preview_w), preview_h).fill(canvas_fill).radius(9.0),
        col([bar_strip, row([mini_card]).justify(Align::Center).w(Len::Px(preview_w))])
            .gap(6.0)
            .pad(0.0, 8.0, 0.0, 0.0)
            .w(Len::Px(preview_w)),
    ])
    .size(preview_w, preview_h)
    .radius(9.0);

    let mut label_kids = vec![ellipsis(name, 12.5, 600).color(if active { WHITE } else { WHITE.alpha(0.88) })];
    if let Some(a) = author {
        label_kids.push(ellipsis(a, 11.0, 500).color(MUTED));
    }
    let card_h = if author.is_some() { CATALOG_CARD_H } else { 88.0 };
    let body = col([preview, col(label_kids).gap(1.0).pad(2.0, 0.0, 2.0, 0.0)])
        .gap(5.0)
        .size(card_w, card_h)
        .pad(7.0, 7.0, 7.0, 5.0)
        .bg(if active { accent.alpha(0.14) } else { WHITE.alpha(0.05) })
        .radius(12.0);
    let card = if active {
        let ring = shape(
            Shape::Edge { width: 1.75, value: 1.0, color: accent },
            Len::Px(card_w),
            Len::Px(card_h),
        )
        .radius(12.0);
        stack([body, ring]).size(card_w, card_h).radius(12.0)
    } else {
        body
    };
    card.hover(HOVER).button(tf!("Chủ đề {name}", "{name} theme"), act(Do::PickTheme(id)))
}

fn blank_icon(action: pilune_core::config::BlankAction) -> &'static str {
    use pilune_core::config::BlankAction::*;
    match action {
        None => "f-subtract",
        Desktop => "f-desktop",
        TaskManager => "f-desktop-pulse",
        Mute => "f-speaker-mute",
        Screenshot => "f-screenshot",
        Start => "f-grid",
        HideBar => "f-eye-off",
    }
}

fn push_blank_choice(
    cx: &Cx,
    s: &Settings,
    name: &str,
    middle: bool,
    value: pilune_core::config::BlankAction,
    rows: &mut Vec<N>,
) {
    use pilune_core::config::BlankAction;
    let open = s.blank_menu == Some(middle);
    let accent = cx.theme().accent;
    let trigger = row([
        icon(blank_icon(value), 14.0).color(if value == BlankAction::None { MUTED } else { WHITE }),
        text(value.name(), 13.0, 600),
        icon(if open { "f-chevron-up" } else { "f-chevron-down" }, 13.0).color(MUTED),
    ])
    .gap(8.0)
    .h(Len::Px(32.0))
    .pad(12.0, 0.0, 10.0, 0.0)
    .center()
    .bg(CHIP)
    .hover(CHIP_HOVER)
    .radius(10.0)
    .button(format!("{name}: {}", value.name()), act(Do::ToggleBlankMenu(middle)));

    rows.push(line(vec![words(name, ""), trigger]).h(Len::Px(46.0)));

    if open {
        let items: Vec<N> = BlankAction::ALL
            .into_iter()
            .map(|a| {
                let on = value == a;
                let mut kids = vec![
                    row([icon(blank_icon(a), 15.0).color(if on { accent } else { MUTED })])
                        .size(20.0, 20.0)
                        .center(),
                    ellipsis(a.name(), 13.5, 600).color(if on { WHITE } else { WHITE.alpha(0.9) }).grow(),
                ];
                if on {
                    kids.push(icon("f-checkmark", 15.0).color(accent));
                }
                row(kids)
                    .gap(10.0)
                    .h(Len::Px(38.0))
                    .pad(12.0, 0.0, 12.0, 0.0)
                    .radius(10.0)
                    .bg(if on { WHITE.alpha(0.10) } else { WHITE.alpha(0.0) })
                    .hover(HOVER)
                    .button(format!("{name}: {}", a.name()), act(Do::SetBlank(middle, a)))
            })
            .collect();
        rows.push(col(items).gap(2.0).pad(12.0, 4.0, 12.0, 8.0).w(Len::Px(W)));
    }
}

fn style_slider(cx: &Cx, gap: bool) -> N {
    let value = cx.app.bar_style(gap);
    let (name, max, unit) = if gap { (t!("Khoảng hở tới mép", "Edge gap"), 24., " px") } else { (t!("Độ đậm bóng", "Shadow"), 100., "%") };
    let bar = track(f32::from(value) / max, cx.theme().accent)
        .drag(u64::from(gap), 10., |slot, f| {
            act(Do::BarStyle(slot == 1, (f * if slot == 1 { 24. } else { 100. }).round() as u8))
        })
        .on(Gesture::DragEnd, act(Do::FinishSize))
        .key(Key::at("bar-style", gap), Motion::Slide);
    let num = row([text(format!("{value}{unit}"), 12.5, 600).color(MUTED)]).w(Len::Px(46.)).justify(Align::End);
    setting(name, "", row([bar, num]).gap(6.).align(Align::Center))
}

fn size_slider(cx: &Cx, height: bool, name: &str, min: u8, max: u8) -> N {
    let value = cx.app.bar_size(height);
    let fraction = f32::from(value - min) / f32::from(max - min);
    let bar = track(fraction, cx.theme().accent)
        .drag(u64::from(height), 10., |slot, f| {
            let (min, range) = if slot == 1 { (30, 20.) } else { (16, 16.) };
            act(Do::BarSize(slot == 1, min + (f * range).round() as u8))
        })
        .on(Gesture::DragEnd, act(Do::FinishSize))
        .key(Key::at("bar-size", height), Motion::Slide);
    let num = row([text(format!("{value} px"), 12.5, 600).color(MUTED)]).w(Len::Px(46.)).justify(Align::End);
    setting(name, "", row([bar, num]).gap(6.).align(Align::Center))
}

fn track(fraction: f32, accent: Color) -> N {
    const TRACK_W: f32 = 188.0;
    let at = 10.0 + (TRACK_W - 20.0) * fraction;
    stack([
        row([blank(Len::Px(TRACK_W), 6.0).bg(WHITE.alpha(0.18)).radius(3.0)]).pad(0.0, 11.0, 0.0, 0.0),
        row([blank(Len::Px(at), 6.0).bg(accent).radius(3.0)]).pad(0.0, 11.0, 0.0, 0.0),
        row([blank(Len::Px(16.0), 16.0).bg(WHITE).radius(8.0)]).pad(at - 8.0, 6.0, 0.0, 0.0),
    ])
    .size(TRACK_W, 28.0)
}

fn glass_slider(name: &str, value: u8, slot: u64, accent: Color) -> N {
    let clamped = value.min(100);
    let bar = track(f32::from(clamped) / 100., accent)
    .drag(slot, 10.0, |slot, f| {
        let v = (f * 100.0).round().clamp(0.0, 100.0) as u8;
        match slot {
            0 => act(Do::SetGlass { blur: Some(v), opacity: None, tint: None }),
            1 => act(Do::SetGlass { blur: None, opacity: Some(v), tint: None }),
            _ => act(Do::SetGlass { blur: None, opacity: None, tint: Some(v) }),
        }
    });
    let mut bar = bar;
    bar.label = Some(name.into());
    let num = row([text(format!("{clamped}%"), 12.5, 600).color(MUTED)]).w(Len::Px(38.0)).justify(Align::End);
    row([bar, num]).gap(6.0).align(Align::Center)
}

/// Nhóm "Chủ đề" ở đầu trang Giao diện: lưới 4 cột 16 bộ có sẵn + nút Hoàn tác 10 giây + nút mở Kho chủ đề.
fn theme_presets_group(cx: &Cx) -> N {
    let cur = cx.app.config.appearance.theme.as_str();
    let cur = if cur.is_empty() { WALLPAPER_ID } else { cur };
    let live = cx.theme();
    let raw = cx.app.raw_theme(cx.monitor).unwrap_or(live);
    const INNER_PAD: f32 = 12.0;
    const CARD_GAP: f32 = 8.0;
    let card_w = ((W - 2.0 * INNER_PAD - 3.0 * CARD_GAP) / 4.0).floor();

    let cards: Vec<N> = PRESETS
        .iter()
        .map(|p| {
            let is_wall = p.id == WALLPAPER_ID;
            let (top, deep, accent) = if is_wall {
                (raw.top, raw.deep, raw.accent)
            } else {
                (
                    p.top.unwrap_or(raw.top),
                    p.deep.unwrap_or(raw.deep),
                    p.accent.unwrap_or(raw.accent),
                )
            };
            theme_card(cx, p.id.into(), p.name, None, top, deep, accent, is_wall, cur == p.id, card_w)
        })
        .collect();
    let grid_rows: Vec<N> = cards.chunks(4).map(|r| row(r.to_vec()).gap(CARD_GAP)).collect();
    let grid = col(grid_rows).gap(CARD_GAP).pad(INNER_PAD, 8.0, INNER_PAD, 8.0);

    let active_in_catalog = cur.strip_prefix(CATALOG_PREFIX).and_then(look::find_catalog);
    let total_str = fmt_count(look::catalog_count());
    let catalog_sub = match &active_in_catalog {
        Some(e) => tf!("Đang dùng: {} ({})", "In use: {} ({})", e.name, e.author),
        None => t!("Catppuccin, Nord, Dracula, Tokyo Night và nhiều bộ khác, có sẵn trong máy", "Catppuccin, Nord, Dracula, Tokyo Night and more, all built in").into(),
    };
    let more = tf!("Xem thêm {total_str} chủ đề", "Browse {total_str} themes");
    let open_catalog = row([
        words(&more, &catalog_sub),
        icon("f-chevron-right", 14.0).color(MUTED),
    ])
    .gap(10.0)
    .h(Len::Px(54.0))
    .pad(15.0, 0.0, 15.0, 0.0)
    .w(Len::Px(W))
    .radius(12.0)
    .hover(HOVER)
    .button(more.as_str(), act(Do::CatalogOpen(true)));

    let mut head_kids = vec![title(t!("Chủ đề", "Theme")).grow()];
    if cx.app.theme_undo.is_some() {
        head_kids.push(
            row([icon("f-arrow-clockwise", 13.0), text(t!("Hoàn tác", "Undo"), 12.5, 600)])
                .gap(6.0)
                .h(Len::Px(28.0))
                .pad(11.0, 0.0, 11.0, 0.0)
                .center()
                .bg(cx.theme().accent.alpha(0.24))
                .hover(cx.theme().accent.alpha(0.34))
                .radius(9.0)
                .button(t!("Hoàn tác chủ đề", "Undo theme"), act(Do::UndoTheme)),
        );
    }
    let header = row(head_kids).align(Align::Center).pad(4.0, 0.0, 0.0, 8.0).w(Len::Px(W));
    let boxed = col([grid, open_catalog]).pad(0.0, 4.0, 0.0, 6.0).bg(TILE).radius(15.0).w(Len::Px(W));
    col([header, boxed]).pad(0.0, 0.0, 0.0, 20.0)
}

/// Nhóm "Chất liệu nền" (độc lập với chủ đề).
fn material_group(cx: &Cx, s: &Settings) -> N {
    let mat = cx.app.material();
    let g = &cx.app.config.appearance;
    let accent = cx.theme().accent;

    let trigger = row([
        text(mat.name(), 13.0, 600),
        icon(if s.material_menu { "f-chevron-up" } else { "f-chevron-down" }, 13.0).color(MUTED),
    ])
    .gap(8.0)
    .h(Len::Px(32.0))
    .pad(12.0, 0.0, 10.0, 0.0)
    .center()
    .bg(CHIP)
    .hover(CHIP_HOVER)
    .radius(10.0)
    .button(tf!("Chất liệu nền: {}", "Background: {}", mat.name()), act(Do::ToggleMaterialMenu));

    let mut rows = vec![line(vec![
        row([icon("f-layer", 18.0).color(MUTED)]).size(24.0, 24.0).center(),
        words(t!("Chất liệu nền", "Background"), mat.about()),
        trigger,
    ])
    .h(Len::Px(56.0))];

    if s.material_menu {
        let items: Vec<N> = Material::VISIBLE
            .into_iter()
            .map(|m| {
                let on = mat == m;
                let mut kids = vec![
                    col([
                        ellipsis(m.name(), 13.5, 600).color(if on { WHITE } else { WHITE.alpha(0.9) }),
                        ellipsis(m.about(), 12.0, 500).color(MUTED),
                    ])
                    .grow(),
                ];
                if on {
                    kids.push(icon("f-checkmark", 15.0).color(accent));
                }
                row(kids)
                    .gap(10.0)
                    .h(Len::Px(46.0))
                    .pad(12.0, 0.0, 12.0, 0.0)
                    .radius(10.0)
                    .bg(if on { WHITE.alpha(0.10) } else { WHITE.alpha(0.0) })
                    .hover(HOVER)
                    .button(tf!("Chọn chất liệu {}", "Select {}", m.name()), act(Do::SetMaterial(m)))
            })
            .collect();
        rows.push(
            col(items)
                .gap(2.0)
                .pad(12.0, 4.0, 12.0, 8.0)
                .w(Len::Px(W)),
        );
    }

    if matches!(mat, Material::FrostedGlass | Material::LiquidGlass) {
        rows.extend(cx.app.glass_block.map(glass_help));
        rows.push(
            line(vec![
                row([icon("f-sparkle", 16.0).color(accent)]).size(22.0, 22.0).center(),
                words(t!("Tuỳ chỉnh kính mờ", "Adjust frosted glass"), t!("Thay đổi hiển thị ngay trên thanh, bảng, thẻ và Start", "Preview live on the bar, panels, cards and Start")),
                button(t!("Về mặc định", "Reset"), act(Do::ResetGlass)),
            ])
            .h(Len::Px(52.0)),
        );
        rows.push(setting(t!("Độ mờ", "Blur"), t!("Mức làm mờ hình phía sau lớp kính", "Blur the image behind the glass"), glass_slider(t!("Độ mờ", "Blur"), g.glass_blur, 0, accent)));
        rows.push(setting(
            t!("Độ phủ màu", "Opacity"),
            t!("Độ đậm lớp nền tối giúp chữ trắng luôn đọc rõ", "Darken the background for readable white text"),
            glass_slider(t!("Độ phủ màu", "Opacity"), g.glass_tint, 1, accent),
        ));
        rows.push(setting(
            t!("Độ đậm màu", "Tint"),
            t!("Độ rực sắc màu chủ đề pha lên lớp kính", "Theme color intensity on glass"),
            glass_slider(t!("Độ đậm màu", "Tint"), g.glass_saturation, 2, accent),
        ));
    }
    group(t!("Chất liệu nền", "Background"), rows)
}

/// Dòng chỉnh một màu (nền trên / nền dưới): ô màu thật, mã hex, nút Sửa và nút lấy màu trên màn hình.
fn bg_color_row(cx: &Cx, s: &Settings, name: &str, key: &str, raw_hex: &str, live: Color, slot_kind: ThemeColorSlot) -> N {
    let slot = Slot::Text("appearance".into(), key.into());
    if s.editing.as_ref() == Some(&slot) {
        return typing(cx, s, t!("Ví dụ #1a202c (để trống là theo chủ đề)", "E.g. #1a202c (blank for theme color)"), false);
    }
    let shown = if raw_hex.trim().is_empty() {
        tf!("{} (theo chủ đề)", "{} (theme)", look::hex_string(live))
    } else {
        raw_hex.trim().to_lowercase()
    };
    let swatch = stack([
        blank(Len::Px(26.0), 26.0).bg(live).radius(7.0),
        shape(Shape::Edge { width: 1.0, value: 1.0, color: WHITE.alpha(0.24) }, Len::Px(26.0), Len::Px(26.0)).radius(7.0),
    ])
    .size(26.0, 26.0);
    let drop = row([icon("f-eyedropper", 14.0)])
        .size(30.0, 28.0)
        .center()
        .bg(CHIP)
        .hover(CHIP_HOVER)
        .radius(9.0)
        .button(tf!("Lấy {name} trên màn hình", "Pick {name} on screen"), act(Do::PickThemeColor(slot_kind)))
        .tip(t!("Lấy màu trên màn hình", "Pick screen color"));
    let right = row([swatch, button(t!("Sửa", "Edit"), act(Do::Edit(Some(slot)))), drop]).gap(8.0);
    setting(name, &shown, right)
}

/// Nhóm "Chỉnh thêm": màu nhấn, màu nền trên và dưới, bo góc, viền mảnh.
fn tweak_group(cx: &Cx, s: &Settings) -> N {
    let colors = [
        (t!("Xanh dương", "Blue"), "#8ab4ff"),
        (t!("Xanh ngọc", "Teal"), "#5fd3c4"),
        (t!("Xanh lá", "Green"), "#8fd98a"),
        (t!("Vàng", "Yellow"), "#f2cf63"),
        (t!("Cam", "Orange"), "#f0a36b"),
        (t!("Hồng", "Pink"), "#f191b2"),
        (t!("Tím", "Purple"), "#b9a0f5"),
    ];
    let c = &cx.app.config;
    let g = &c.appearance;
    let theme = cx.theme();
    let now = c.color.accent.to_lowercase();
    let dot = |name: &str, fill: Fill, on: bool, value: &str| {
        let inside = Node::new(Kind::Space).size(22.0, 22.0).fill(fill).radius(11.0);
        let ring = row([inside]).size(30.0, 30.0).center().radius(15.0);
        let ring = if on { ring.bg(WHITE.alpha(0.55)) } else { ring.hover(CHIP) };
        ring.button(name, choose("color", "accent", value))
    };
    let own = [theme.accent, theme.accent_light];
    let mut dots = vec![dot(t!("Theo chủ đề", "Use theme"), Fill::Down(vec![(0.0, own[1]), (22.0, own[0])]), now.is_empty(), "")];
    dots.extend(colors.map(|(name, hex)| {
        let col = pilune_core::color::hex(hex).unwrap_or(WHITE);
        dot(name, Fill::Color(col), now == hex, hex)
    }));
    dots.push(
        row([icon("f-eyedropper", 14.0)])
            .size(30.0, 30.0)
            .center()
            .bg(CHIP)
            .hover(CHIP_HOVER)
            .radius(15.0)
            .button(t!("Lấy màu nhấn trên màn hình", "Pick screen accent"), act(Do::PickThemeColor(ThemeColorSlot::Accent)))
            .tip(t!("Lấy màu nhấn trên màn hình", "Pick screen accent")),
    );
    let accent_name = if now.is_empty() {
        t!("Theo chủ đề", "Use theme").to_string()
    } else {
        colors.iter().find(|x| x.1 == now).map_or(now.clone(), |x| x.0.to_string())
    };
    let corner = |c: Corners| (c.name(), g.corners == c, act(Do::SetCorners(c)));

    let mut rows = vec![
        setting(t!("Màu nhấn", "Accent"), &accent_name, row(dots).gap(3.0)),
        editable(cx, s, t!("Mã màu nhấn riêng", "Custom accent"), &c.color.accent, t!("Ví dụ #ff8800", "E.g. #ff8800"), Slot::Text("color".into(), "accent".into())),
        bg_color_row(cx, s, t!("Màu nền trên", "Top color"), "background_top", &g.background_top, theme.top, ThemeColorSlot::Top),
        bg_color_row(cx, s, t!("Màu nền dưới", "Bottom color"), "background_bottom", &g.background_bottom, theme.deep, ThemeColorSlot::Deep),
    ];
    if !g.background_top.trim().is_empty() || !g.background_bottom.trim().is_empty() {
        rows.push(setting(t!("Màu nền đã chỉnh riêng", "Custom background"), t!("Trả nền trên và dưới về đúng màu của chủ đề", "Restore both theme background colors"), button(t!("Đặt lại nền", "Reset colors"), act(Do::ResetThemeColors))));
    }
    if theme.surface.darkened {
        rows.push(
            line(vec![
                icon("f-info", 15.0).color(WARN),
                ellipsis(t!("Đã làm tối bớt để đọc được chữ", "Darkened for contrast"), 13.0, 600).color(WARN),
            ])
            .h(Len::Px(34.0)),
        );
    }
    rows.push(setting(
        t!("Bo góc", "Corners"),
        t!("Đổi độ cong khung; hình tròn và viên thuốc luôn giữ tròn", "Adjust corners. Circles and pills stay rounded"),
        segments(cx, t!("Bo góc", "Corners"), &[corner(Corners::Square), corner(Corners::Medium), corner(Corners::Round)]),
    ));
    rows.push(setting(
        t!("Viền mảnh", "Outline"),
        t!("Kẻ viền 1 px quanh thanh, pill, bảng, thẻ và menu", "Add a 1 px border to bars, pills, panels, cards and menus"),
        onoff(cx, t!("Viền mảnh", "Outline"), g.thin_border, act(Do::SetThinBorder(!g.thin_border))),
    ));
    group(t!("Chỉnh thêm", "More options"), rows)
}

/// Nhóm "Chủ đề của tôi": lưu, áp dụng, đổi tên, nhân bản và xoá (bấm hai lần).
fn my_themes_group(cx: &Cx, s: &Settings) -> N {
    let cur = cx.app.config.appearance.theme.as_str();
    let accent = cx.theme().accent;
    let mut rows = vec![];
    if s.editing == Some(Slot::ThemeSaveName) {
        rows.push(typing_with(cx, s, t!("Tên chủ đề của bạn", "Theme name"), false, t!("Lưu", "Save")));
    } else {
        rows.push(setting(
            t!("Lưu chủ đề hiện tại", "Save current theme"),
            t!("Giữ lại bộ màu đang dùng để chọn lại sau", "Keep these colors for later"),
            button(t!("Lưu thành chủ đề", "Save as theme"), act(Do::Edit(Some(Slot::ThemeSaveName)))),
        ));
    }
    for t in &cx.app.custom_themes {
        if s.editing == Some(Slot::ThemeRename(t.id.clone())) {
            rows.push(typing_with(cx, s, t!("Tên mới cho chủ đề", "New theme name"), false, t!("Đổi tên", "Rename")));
            continue;
        }
        let full_id = format!("{CUSTOM_PREFIX}{}", t.id);
        let active = cur == full_id;
        let top = t.top.unwrap_or(cx.theme().top);
        let deep = t.deep.unwrap_or(cx.theme().deep);
        let ac = t.accent.unwrap_or(accent);
        let swatches = row([
            blank(Len::Px(14.0), 14.0).bg(deep).radius(4.0),
            blank(Len::Px(14.0), 14.0).bg(top).radius(4.0),
            blank(Len::Px(14.0), 14.0).bg(ac).radius(7.0),
        ])
        .gap(3.0)
        .pad(4.0, 4.0, 4.0, 4.0)
        .bg(BLACK.alpha(0.32))
        .radius(7.0);
        let confirm_del = s.delete_theme_confirm.as_ref().is_some_and(|(id, _)| id == &t.id);
        let del_btn = if confirm_del {
            row([text(t!("Bấm nữa để xoá", "Press again to delete"), 12.5, 600).color(BAD)])
                .h(Len::Px(28.0))
                .pad(10.0, 0.0, 10.0, 0.0)
                .center()
                .bg(BAD.alpha(0.20))
                .hover(BAD.alpha(0.28))
                .radius(9.0)
                .button(tf!("Xác nhận xoá {}", "Confirm delete {}", t.name), act(Do::DeleteTheme(t.id.clone())))
        } else {
            button(t!("Xoá", "Delete"), act(Do::DeleteTheme(t.id.clone())))
        };
        let sub = if active { t!("Đang dùng", "In use") } else { t.corners.name() };
        let apply = row([swatches, words(&t.name, sub)])
            .gap(10.0)
            .grow()
            .h(Len::Px(42.0))
            .pad(6.0, 0.0, 6.0, 0.0)
            .radius(10.0)
            .bg(if active { accent.alpha(0.16) } else { WHITE.alpha(0.0) })
            .hover(HOVER)
            .button(tf!("Dùng chủ đề {}", "Use {} theme", t.name), act(Do::PickTheme(full_id)));
        rows.push(
            line(vec![
                apply,
                button(t!("Đổi tên", "Rename"), act(Do::Edit(Some(Slot::ThemeRename(t.id.clone()))))),
                button(t!("Nhân bản", "Duplicate"), act(Do::DuplicateTheme(t.id.clone()))),
                del_btn,
            ])
            .gap(6.0)
            .h(Len::Px(54.0)),
        );
    }
    group(t!("Chủ đề của tôi", "My themes"), rows)
}

/// Nhóm "Chia sẻ": chép mã `pilune-1:…` hoặc dán mã của người khác.
fn share_group(cx: &Cx, s: &Settings) -> N {
    let mut rows = vec![setting(
        t!("Chia sẻ chủ đề", "Share theme"),
        t!("Mã ngắn pilune-1:… chỉ chứa màu và số", "pilune-1:… only stores colors and numbers"),
        row([
            button(t!("Chép mã", "Copy code"), act(Do::CopyThemeCode)),
            button(t!("Dán mã", "Paste code"), act(Do::PasteThemeCode)),
            button(t!("Nhập mã", "Enter code"), act(Do::Edit(Some(Slot::ThemePasteCode)))),
        ])
        .gap(6.0),
    )];
    if s.editing == Some(Slot::ThemePasteCode) {
        rows.push(typing_with(cx, s, t!("Dán mã pilune-1:… rồi bấm Áp dụng", "Paste pilune-1:… and click Apply"), false, t!("Áp dụng", "Apply")));
    }
    if let Some((msg, is_err)) = &s.share_note {
        let style = TextStyle { lines: 3, line: 1.35, ..TextStyle::new(12.5, 600) };
        rows.push(
            line(vec![
                Node::new(Kind::Text(msg.clone(), style)).color(if *is_err { WARN } else { MUTED }).grow(),
            ])
            .h(Len::Px(36.0)),
        );
    }
    group(t!("Chia sẻ", "Share"), rows)
}

/// Trang "Kho chủ đề" ảo hoá: chỉ dựng các hàng đang thấy trong khung nhìn, cuộn mượt qua 1.300+ bộ.
fn theme_catalog_page(cx: &Cx, s: &Settings, avail_h: f32) -> N {
    const CARD_H: f32 = CATALOG_CARD_H;
    const ROW_GAP: f32 = 8.0;
    const SCROLLBAR_W: f32 = 10.0;
    const GRID_GAP: f32 = 8.0;

    let accent = cx.theme().accent;
    let total = s.catalog.as_ref().map_or(0, Vec::len);
    let shown = s.catalog_hits.len();
    let cur = cx.app.config.appearance.theme.as_str();

    let search_input = Node::new(Kind::Input {
        hint: t!("Tìm theo tên chủ đề hoặc tác giả…", "Find a theme or author…").into(),
        style: TextStyle::new(14.0, 500),
        make: |t| act(Do::CatalogQuery(t)),
        live: Some(Live {
            value: s.catalog_query.clone(),
            turn: s.turn,
            typed: |t| act(Do::CatalogQuery(t)),
            nav: |_| None,
        }),
        secret: false,
    })
    .grow()
    .key(Key::of("catalog-search"), Motion::Slide);
    let mut search_kids = vec![icon("f-search", 15.0).color(MUTED), search_input];
    if !s.catalog_query.is_empty() {
        search_kids.push(
            row([icon("f-dismiss", 12.0).color(MUTED)])
                .size(28.0, 28.0)
                .center()
                .radius(8.0)
                .hover(HOVER)
                .button(t!("Xoá tìm kiếm", "Clear search"), act(Do::CatalogQuery(String::new()))),
        );
    }
    let search_box = row(search_kids)
        .gap(8.0)
        .h(Len::Px(36.0))
        .pad(11.0, 0.0, 5.0, 0.0)
        .bg(BLACK.alpha(0.35))
        .radius(10.0)
        .grow();
    let count_lbl = text(format!("{}/{}", fmt_count(shown), fmt_count(total)), 12.5, 600).color(MUTED);
    let top_row = row([search_box, count_lbl]).gap(10.0).h(Len::Px(38.0)).w(Len::Px(W));

    // Hàng lọc nhanh chia 2 hàng gọn gàng để không tràn bề rộng W.
    let filter_chip = |label: &str, q: &str| {
        let on = s.catalog_query.eq_ignore_ascii_case(q) || (q.is_empty() && s.catalog_query.trim().is_empty());
        row([text(label, 12.0, 600).color(if on { WHITE } else { MUTED })])
            .h(Len::Px(28.0))
            .pad(10.0, 0.0, 10.0, 0.0)
            .center()
            .radius(14.0)
            .bg(if on { accent.alpha(0.28) } else { WHITE.alpha(0.08) })
            .hover(HOVER)
            .button(tf!("Lọc {label}", "Filter {label}"), act(Do::CatalogQuery(q.into())))
    };
    let mut r1 = vec![filter_chip(t!("Tất cả", "All"), "")];
    r1.extend(CATALOG_FILTERS[..6].iter().map(|&f| filter_chip(f, f)));
    let r2: Vec<N> = CATALOG_FILTERS[6..].iter().map(|&f| filter_chip(f, f)).collect();
    let filters = col([row(r1).gap(5.0), row(r2).gap(5.0)]).gap(5.0).w(Len::Px(W));

    let grid_h = (avail_h - 38.0 - 66.0 - 24.0).max(200.0);
    let vis_rows = ((grid_h + ROW_GAP) / (CARD_H + ROW_GAP)).floor().max(2.0) as usize;
    let total_rows = shown.div_ceil(3);
    let start_row = s.catalog_scroll.min(total_rows.saturating_sub(vis_rows));
    let end_row = (start_row + vis_rows).min(total_rows);
    let grid_w = W - SCROLLBAR_W - 8.0;
    let card_w = ((grid_w - 2.0 * GRID_GAP) / 3.0).floor();

    let grid_body = if let Some(list) = &s.catalog {
        if shown == 0 {
            row([text(t!("Không tìm thấy chủ đề nào khớp.", "No matching themes."), 13.5, 500).color(MUTED)])
                .size(grid_w, grid_h)
                .center()
        } else {
            let mut rows_ui = Vec::with_capacity(end_row - start_row);
            for r in start_row..end_row {
                let mut cells = Vec::with_capacity(3);
                for c in 0..3 {
                    let pos = r * 3 + c;
                    if let Some(&idx) = s.catalog_hits.get(pos)
                        && let Some(e) = list.get(idx)
                    {
                        let full_id = format!("{CATALOG_PREFIX}{}", e.id);
                        cells.push(theme_card(
                            cx,
                            full_id.clone(),
                            &e.name,
                            Some(&e.author),
                            e.top,
                            e.deep,
                            e.accent,
                            false,
                            cur == full_id,
                            card_w,
                        ));
                    }
                }
                rows_ui.push(row(cells).gap(GRID_GAP).align(Align::Start));
            }
            col(rows_ui).gap(ROW_GAP).size(grid_w, grid_h)
        }
    } else {
        row([text(t!("Đang tải kho chủ đề…", "Loading themes…"), 13.5, 500).color(MUTED)]).size(grid_w, grid_h).center()
    };

    // Thanh cuộn ảo bên phải: kéo hoặc bấm để nhảy nhanh qua 400+ hàng.
    let thumb_h = if total_rows <= vis_rows {
        grid_h
    } else {
        ((vis_rows as f32 / total_rows as f32) * grid_h).clamp(28.0, grid_h)
    };
    let max_scroll = total_rows.saturating_sub(vis_rows);
    let thumb_y = if max_scroll == 0 {
        0.0
    } else {
        (start_row as f32 / max_scroll as f32) * (grid_h - thumb_h)
    };
    let scrollbar = stack([
        blank(Len::Px(6.0), grid_h).bg(WHITE.alpha(0.08)).radius(3.0),
        col([blank(Len::Px(6.0), thumb_h).bg(WHITE.alpha(0.32)).radius(3.0)]).pad(0.0, thumb_y, 0.0, 0.0),
    ])
    .size(SCROLLBAR_W, grid_h)
    .align(Align::Center);
    let body_row = row([grid_body, scrollbar])
        .gap(8.0)
        .size(W, grid_h)
        .wheel(|delta| act(Do::CatalogScroll(delta * 2)));

    col([top_row, filters, body_row])
        .gap(10.0)
        .pad(PAD, 4.0, PAD, 14.0)
        .size(SIZE.0 - SIDE_W, avail_h)
}

/// Trang Thanh, phần "Kiểu dáng": mọi thứ của thanh trừ tiện ích nằm trên nó.
fn bar_style(cx: &Cx, s: &Settings) -> Vec<N> {
    use pilune_core::config::AutoHide;
    let c = &cx.app.config;
    let bar = &c.bar;
    let edge = |name, e: Edge, key| (name, c.bar.position == e, choose("bar", "position", key));
    let fs_mode = |name, m: FullscreenBar, key| (name, c.bar.fullscreen == m, choose("bar", "fullscreen", key));
    let hide_mode = |label, value, key| (label, bar.auto_hide == value, choose("bar", "auto_hide", key));
    let slide_speed = |label, v| (label, bar.slide == v, put("bar", "slide", Value::Int(i64::from(v))));
    let show_delay = |label, v| (label, bar.reveal_delay == v, put("bar", "reveal_delay", Value::Int(v as i64)));
    let icon_gap = |label, v: u8| (label, bar.icon_gap == v, put("bar", "icon_gap", Value::Int(i64::from(v))));
    let status_icons = settings::STATUS_ICONS
        .into_iter()
        .map(|(id, name)| setting(name, "", onoff(cx, name, bar.shows(id), act(Do::StatusIcon(id)))))
        .collect();
    vec![
        group(
            t!("Vị trí và kích cỡ", "Position and size"),
            vec![
                setting(
                    t!("Vị trí thanh", "Bar position"),
                    "",
                    segments(cx, t!("Vị trí", "Position"), &[edge(t!("Ở trên", "Top"), Edge::Top, "top"), edge(t!("Ở dưới", "Bottom"), Edge::Bottom, "bottom")]),
                ),
                size_slider(cx, true, t!("Chiều cao thanh", "Bar height"), 30, 50),
                size_slider(cx, false, t!("Cỡ biểu tượng ứng dụng", "App icon size"), 16, 32),
                setting(
                    t!("Khoảng cách biểu tượng", "Icon spacing"),
                    "",
                    segments(cx, t!("Khoảng cách", "Spacing"), &[icon_gap(t!("Sát", "Tight"), 4), icon_gap(t!("Vừa", "Normal"), 9), icon_gap(t!("Rộng", "Wide"), 16)]),
                ),
            ],
        ),
        group(
            t!("Tự ẩn", "Auto-hide"),
            vec![
                setting(
                    t!("Tự ẩn thanh", "Auto-hide bar"),
                    t!("Xét riêng từng màn hình", "Per display"),
                    segments(
                        cx,
                        t!("Tự ẩn", "Auto-hide"),
                        &[
                            hide_mode(t!("Không", "Off"), AutoHide::Never, "never"),
                            hide_mode(t!("Luôn", "Always"), AutoHide::Always, "always"),
                            hide_mode(t!("Phóng to", "Maximized"), AutoHide::Maximized, "maximized"),
                            hide_mode(t!("Chạm thanh", "Overlap"), AutoHide::Touching, "touching"),
                        ],
                    ),
                ),
                setting(
                    t!("Khi app toàn màn hình", "Fullscreen apps"),
                    t!("Chạm mép 0,3 giây để trượt thanh ra, không cướp chuột của game", "Touch the edge for 0.3 s to reveal the bar without taking game input"),
                    segments(
                        cx,
                        t!("Toàn màn hình", "Fullscreen"),
                        &[fs_mode(t!("Ẩn", "Hide"), FullscreenBar::Hidden, "hidden"), fs_mode(t!("Chạm mép", "Edge"), FullscreenBar::EdgeTouch, "edge_touch")],
                    ),
                ),
            ],
        ),
        {
            let mut mouse_rows = vec![toggle(
                cx,
                t!("Lăn chuột chỉnh âm lượng", "Scroll for volume"),
                t!("Trên app đang phát, chỉ chỉnh app đó. Ctrl chỉnh độ sáng, Shift đổi 1%.", "Scroll over a playing app for its volume. Ctrl for brightness, Shift for 1% steps."),
                bar.wheel,
                "bar",
                "wheel",
            )];
            push_blank_choice(cx, s, t!("Bấm đôi vào chỗ trống", "Double-click empty space"), false, bar.double_click, &mut mouse_rows);
            push_blank_choice(cx, s, t!("Bấm giữa vào chỗ trống", "Middle-click empty space"), true, bar.middle_click, &mut mouse_rows);
            mouse_rows.push(toggle(cx, t!("Góc phải hiện desktop", "Right corner shows desktop"), t!("Bấm lần nữa để trả lại cửa sổ", "Press again to restore windows"), bar.desktop_corner, "bar", "desktop_corner"));
            group(t!("Chuột trên thanh", "Bar mouse actions"), mouse_rows)
        },
        group(t!("Biểu tượng trạng thái", "Status icons"), status_icons),
        monitor_options(cx, s).unwrap_or_else(|| row([])),
        group(t!("Khoảng cách và tốc độ", "Spacing and speed"), vec![
                style_slider(cx, true),
                style_slider(cx, false),
                setting(
                    t!("Tốc độ trượt", "Slide speed"),
                    "",
                    segments(
                        cx,
                        t!("Trượt", "Slide"),
                        &[
                            slide_speed(t!("Tức thì", "Instant"), 0),
                            slide_speed(t!("Nhanh", "Fast"), 60),
                            slide_speed(t!("Vừa", "Medium"), 100),
                            slide_speed(t!("Chậm", "Slow"), 150),
                        ],
                    ),
                ),
                setting(
                    t!("Chờ trước khi hiện", "Show delay"),
                    "",
                    segments(
                        cx,
                        t!("Chờ", "Delay"),
                        &[
                            show_delay("0 ms", 0),
                            show_delay("100 ms", 100),
                            show_delay("200 ms", 200),
                            show_delay("500 ms", 500),
                        ],
                    ),
                ),
            ],
        ),
        group(t!("Chỉnh thêm", "More options"), [Tab::Apps, Tab::Clock, Tab::Look].map(|tab| link(tab).bg(WHITE.alpha(0.))).into()),
    ]
}

fn look(cx: &Cx, s: &Settings) -> Vec<N> {
    let c = &cx.app.config;
    let g = &c.appearance;
    let size = |name, v: UiSize, key| (name, g.size == v, choose("appearance", "size", key));
    let weight = |name, v: FontWeight, key| (name, g.font_weight == v, choose("appearance", "font_weight", key));
    let feel = |name, v: MotionFeel, key| (name, g.motion == v, choose("appearance", "motion", key));
    let speed = |name, v: MotionSpeed, key| (name, g.motion_speed == v, choose("appearance", "motion_speed", key));
    let expanded = s.motion_pulse_until.is_some();
    let (pw, ph, prad) = if expanded { (168.0, 22.0, 11.0) } else { (60.0, 16.0, 8.0) };
    let demo_pill = Node::new(Kind::Space)
        .size(pw, ph)
        .bg(cx.theme().accent)
        .radius(prad)
        .key(Key::of("motion-preview-pill"), Motion::Stretch);
    let demo_box = row([demo_pill])
        .size(210.0, 36.0)
        .center()
        .bg(BLACK.alpha(0.35))
        .hover(WHITE.alpha(0.06))
        .radius(12.0)
        .button(t!("Xem thử chuyển động", "Preview motion"), act(Do::PreviewMotion));
    use pilune_core::config::Language;
    let language = |label, value, key| (label, c.appearance.language == value, choose("appearance", "language", key));
    let mut rows = vec![
        theme_presets_group(cx),
        group("", vec![toggle(
            cx, t!("Đổi màu theo ứng dụng", "Match active app"), t!("Thanh lấy màu từ icon của app đang mở", "Use the active app icon color for the bar"),
            cx.app.config.color.follow_app, "color", "follow_app",
        )]),
        group(
            t!("Cỡ và chữ", "Size and text"),
            vec![
                {
                    let main = setting(
                        t!("Ngôn ngữ", "Language"),
                        t!("Theo Windows thì chọn theo danh sách ngôn ngữ của máy", "Windows follows your PC's language list"),
                        segments(cx, "ngon-ngu", &[
                            language("Windows", Language::Auto, "auto"),
                            language("Tiếng Việt", Language::Vi, "vi"),
                            language("English", Language::En, "en"),
                        ]),
                    );
                    let extra = pilune_core::lang::LANGUAGES;
                    if extra.is_empty() {
                        main
                    } else {
                        let rows = extra.iter().enumerate().map(|(i, &(code, name))| {
                            let option = language(name, Language::Other(i as u8 + 2), code);
                            setting("", "", segments(cx, code, &[option]))
                        });
                        col(std::iter::once(main).chain(rows).collect::<Vec<_>>())
                    }
                },
                setting(
                    t!("Cỡ giao diện", "UI size"),
                    t!("Đổi cỡ thanh, bảng, thẻ và vùng làm việc", "Resize the bar and panels"),
                    segments(
                        cx,
                        t!("Cỡ", "Size"),
                        &[
                            size(t!("Nhỏ", "Small"), UiSize::Small, "small"),
                            size(t!("Vừa", "Medium"), UiSize::Medium, "medium"),
                            size(t!("Lớn", "Large"), UiSize::Large, "large"),
                            size(t!("Rất lớn", "Extra large"), UiSize::ExtraLarge, "extra_large"),
                        ],
                    ),
                ),
                setting(
                    t!("Độ đậm chữ", "Text weight"),
                    "",
                    segments(
                        cx,
                        t!("Chữ", "Text"),
                        &[
                            weight(t!("Mảnh", "Light"), FontWeight::Light, "light"),
                            weight(t!("Thường", "Regular"), FontWeight::Regular, "regular"),
                            weight(t!("Đậm", "Bold"), FontWeight::Bold, "bold"),
                        ],
                    ),
                ),
            ],
        ),
    ];
    advanced(s, &mut rows, || vec![
        material_group(cx, s),
        tweak_group(cx, s),
        my_themes_group(cx, s),
        share_group(cx, s),
        group(
            t!("Chuyển động", "Motion"),
            vec![
                setting(
                    t!("Kiểu chuyển động", "Motion style"),
                    t!("Nảy theo lò xo, hoặc Êm không vượt quá đích", "Bounce like a spring or stop smoothly at the target"),
                    segments(
                        cx,
                        t!("Chuyển động", "Motion"),
                        &[feel(t!("Nảy", "Bounce"), MotionFeel::Bouncy, "bouncy"), feel(t!("Êm", "Smooth"), MotionFeel::Smooth, "smooth")],
                    ),
                ),
                setting(
                    t!("Tốc độ", "Speed"),
                    "",
                    segments(
                        cx,
                        t!("Tốc độ", "Speed"),
                        &[
                            speed(t!("Chậm", "Slow"), MotionSpeed::Slow, "slow"),
                            speed(t!("Vừa", "Medium"), MotionSpeed::Normal, "normal"),
                            speed(t!("Nhanh", "Fast"), MotionSpeed::Fast, "fast"),
                        ],
                    ),
                ),
                setting(t!("Xem thử", "Preview"), t!("Bấm để chạy lại", "Click to replay"), demo_box),
            ],
        ),
        note(t!("Hiệu ứng động theo cài đặt của Windows: Trợ năng, Hiệu ứng hình ảnh, Hiệu ứng hoạt hình.", "Follows Windows Settings > Accessibility > Visual effects > Animation effects.")),
    ]);
    rows
}

/// Trang Hình nền: chọn màn hình nhận ảnh ở trên, kho ảnh ở dưới.
fn walls(cx: &Cx, s: &Settings) -> Vec<N> {
    vec![wall_screens(cx, s), wall_store(cx, s)]
}

/// Các màn hình xếp đúng như ngoài bàn. Bấm vào màn hình nào thì ảnh chọn bên dưới chỉ đặt cho màn hình đó.
fn wall_screens(cx: &Cx, s: &Settings) -> N {
    let monitors = &cx.app.monitors;
    let many = monitors.len() > 1;
    let on = s.wall_on.filter(|&i| many && i < monitors.len());
    let left = monitors.iter().map(|m| m.rect.x).min().unwrap_or(0);
    let top = monitors.iter().map(|m| m.rect.y).min().unwrap_or(0);
    let width = (monitors.iter().map(|m| m.rect.x + m.rect.w).max().unwrap_or(1) - left).max(1) as f32;
    let height = (monitors.iter().map(|m| m.rect.y + m.rect.h).max().unwrap_or(1) - top).max(1) as f32;
    let k = (150.0 / height).min((W - 30.0) / width);
    let screens: Vec<N> = monitors.iter().enumerate().map(|(i, m)| {
        let r = m.rect;
        let (w, h) = ((r.w as f32 * k - 10.0).max(28.0), (r.h as f32 * k - 10.0).max(28.0));
        let picture = match cx.app.themes.get(i).and_then(|t| t.thumb.as_ref()) {
            Some(p) => pic(p, w, h).radius(10.0),
            None => blank(Len::Px(w), h).bg(CHIP).radius(10.0),
        };
        let mut layers = vec![picture];
        if many {
            let number = row([text((i + 1).to_string(), 13.0, 600).color(WHITE)]).center().size(24.0, 24.0).bg(BLACK.alpha(0.55)).radius(12.0);
            layers.push(row([number]).pad(6.0, 6.0, 0.0, 0.0));
        }
        let ring = if many && on.is_none_or(|o| o == i) { cx.theme().accent } else { WHITE.alpha(0.0) };
        let mut tile = row([stack(layers).size(w, h).radius(10.0)]).center().size(w + 6.0, h + 6.0).bg(ring).radius(13.0);
        if many {
            let next = if on == Some(i) { None } else { Some(i) };
            tile = tile.button(tf!("Chọn màn hình {}", "Select display {}", i + 1), act(Do::WallOn(next)));
        }
        row([tile]).pad((r.x - left) as f32 * k + 2.0, (r.y - top) as f32 * k + 2.0, 0.0, 0.0)
    }).collect();
    let name = match on {
        Some(i) => tf!("Đổi cho màn hình {}", "Changing display {}", i + 1),
        None if many => t!("Đổi cho mọi màn hình", "Changing all displays").into(),
        None => t!("Ảnh trên máy", "Your own picture").into(),
    };
    let sub = if many {
        t!("Bấm vào một màn hình để đổi riêng, bấm lại để chọn tất cả", "Click a display to change only it, click again for all")
    } else {
        t!("Chọn một ảnh, hoặc lấy từ kho bên dưới", "Choose a file, or pick from the gallery below")
    };
    group("", vec![
        row([stack(screens).size(width * k, height * k)]).center().size(W, height * k + 16.0),
        setting(&name, sub, row([
            button(t!("Trả ảnh cũ", "Restore"), wall(Action::WallUndo)),
            button(t!("Chọn file", "Choose file"), wall(Action::WallPick)),
        ]).gap(8.0)),
    ])
}

fn wall(what: Action) -> Action {
    act(Do::Wall(Box::new(what)))
}

/// Kho ảnh, bốn nhóm giống thẻ hình nền trên thanh.
fn wall_store(cx: &Cx, s: &Settings) -> N {
    const GAP: f32 = 12.0;
    const CELL: f32 = (W - 30.0 - 2.0 * GAP) / 3.0;
    let tab = |name, tab| (name, s.wall == tab, act(Do::WallTab(tab)));
    let tabs = segments(cx, "wall-tab", &[
        tab(t!("Tranh", "Art"), WallTab::Art),
        tab(t!("Phong cảnh", "Nature"), WallTab::Nature),
        tab(t!("Tối giản", "Minimal"), WallTab::Minimal),
        tab(t!("Của tôi", "Mine"), WallTab::Mine),
    ]);
    let mut kids = vec![];
    let data = cx.app.coding.walls.as_ref().filter(|w| w.ask == s.wall_ask());
    let list = data.map_or(&[][..], |w| w.list.as_slice());
    let message = match data.map_or(WallsState::Loading, |w| w.state) {
        WallsState::Offline => Some(t!("Kiểm tra mạng hoặc chọn ảnh trên máy.", "Check your connection or choose a local picture.")),
        WallsState::Empty => Some(t!("Chưa có ảnh. Chọn thư mục khác bên dưới.", "No pictures here. Choose another folder below.")),
        _ => None,
    };
    if let Some(m) = message {
        kids.push(row([text(m, 13.0, 500).color(MUTED)]).center().size(W - 30.0, 120.0));
    } else {
        // Màn hình đang chọn dùng ảnh nào thì ảnh đó có vòng màu nhấn.
        let current = data.and_then(|w| w.current.get(s.wall_on.unwrap_or(0))?.as_deref());
        let busy = data.and_then(|w| w.busy.as_deref());
        let cells: Vec<N> = if list.is_empty() {
            kids.push(note(t!("Đang tải ảnh… Bạn cũng có thể chọn ảnh trên máy.", "Loading pictures… You can also choose a local file.")));
            (0..6).map(|_| library::wall_placeholder(CELL)).collect()
        } else {
            list.iter().map(|w| {
                let id = Some(w.id.as_str());
                library::wall_cell(cx, w, current == id, busy == id, CELL, wall(Action::WallSet(w.id.clone())))
            }).collect()
        };
        kids.push(col(cells.chunks(3).map(|r| row(r.to_vec()).gap(GAP).align(Align::Start)).collect::<Vec<_>>()).gap(GAP));
    }
    let mut out = vec![row([tabs]).pad(15.0, 9.0, 15.0, 12.0), col(kids).gap(GAP).pad(15.0, 0.0, 15.0, 10.0)];
    match s.wall {
        WallTab::Mine => out.push(editable(
            cx,
            s,
            t!("Thư mục ảnh của tôi", "My pictures folder"),
            &cx.app.config.wallpaper.folder,
            t!("Thư mục Ảnh của Windows", "Windows Pictures"),
            Slot::Text("wallpaper".into(), "folder".into()),
        )),
        tab => out.push(setting(library::wall_source(cx, tab).as_str(), "", button(t!("Đổi ngẫu nhiên", "Shuffle"), wall(Action::WallRandom)))),
    }
    group(t!("Kho hình nền", "Gallery"), out)
}

/// Hai dáng của thanh, mỗi dáng là một màn hình thu nhỏ có thanh nằm đúng mép đang chọn. Bấm vào hình để chọn.
fn shapes(cx: &Cx) -> N {
    const SIDE: f32 = 15.0;
    const WIDE: f32 = (W - 2.0 * SIDE - 12.0) * 0.5;
    let tile = |name: &str, sub: &str, value: BarShape, key: &str| {
        let on = cx.app.config.pill.shape == value;
        let ring = if on { cx.theme().accent } else { WHITE.alpha(0.0) };
        let screen = row([tiny_screen(cx, value, WIDE - 6.0)]).pad(3.0, 3.0, 3.0, 3.0).bg(ring).radius(13.0);
        let name_color = if on { WHITE } else { MUTED };
        let words = col([
            row([text(name, 13.5, 600).color(name_color)]).justify(Align::Center).w(Len::Px(WIDE)),
            row([text(sub, 12.0, 500).color(MUTED)]).justify(Align::Center).w(Len::Px(WIDE)),
        ])
        .gap(1.0);
        col([screen, words]).gap(6.0).w(Len::Px(WIDE)).radius(13.0).button(tf!("Dáng {name}", "{name} shape"), choose("pill", "shape", key))
    };
    let tiles = row([
        tile(t!("Nổi", "Floating"), t!("Viên thuốc rời khỏi mép", "Float away from edge"), BarShape::Floating, "floating"),
        tile("Notch", t!("Dính liền mép như MacBook", "Attach like a MacBook"), BarShape::Notch, "notch"),
    ]);
    col([setting(t!("Dáng của pill", "Pill shape"), "", row([])), tiles.gap(12.0).pad(SIDE, 0.0, SIDE, 10.0)])
}

fn tiny_screen(cx: &Cx, shape: BarShape, w: f32) -> N {
    const H: f32 = 86.0;
    const PILL: f32 = 62.0;
    let theme = cx.theme();
    let (below, apart, pill_cx) = (cx.below(), cx.apart(), cx.for_pill());
    let align = |below: bool| if below { Align::End } else { Align::Start };
    let edge = align(pill_cx.below());
    let place_at = |n: N, below: bool| row([n]).size(w, H).justify(Align::Center).align(align(below));
    let place = |n: N| place_at(n, below);
    let blank = |w: f32, h: f32| Node::new(Kind::Space).size(w, h);
    let wall = match &theme.backdrop {
        Some(p) => Fill::Pic(p.clone()),
        None => Fill::Down(vec![(0.0, theme.top), (H, theme.deep)]),
    };
    let dots = |n: usize| row((0..n).map(|_| blank(5.0, 5.0).bg(WHITE.alpha(0.8)).radius(2.5)).collect::<Vec<_>>()).gap(4.0);
    let label = || blank(28.0, 3.0).bg(WHITE.alpha(0.8)).radius(1.5);
    let mut layers = vec![blank(w, H).fill(wall)];
    if shape == BarShape::Floating {
        let island = |w: f32, n: usize| {
            row([dots(n)]).size(w, 13.0).center().fill(Fill::Fade(vec![(0.0, theme.top), (1.0, theme.deep)])).radius(6.5)
        };
        let pill = row([label()]).size(PILL, 13.0).center().bg(theme.deep).radius(6.5);
        if apart {
            layers.push(place(row([island(38.0, 3), island(54.0, 5)]).gap(6.0).pad(0.0, 7.0, 0.0, 7.0)));
            layers.push(place_at(row([pill]).pad(0.0, 7.0, 0.0, 7.0), pill_cx.below()));
        } else {
            let line = row([island(38.0, 3), pill, island(54.0, 5)]).gap(6.0);
            // Cụm bên phải rộng hơn, bù lại để pill vẫn ở giữa.
            layers.push(place(line.pad(16.0, 7.0, 0.0, 7.0)));
        }
    } else {
        let strip = match &theme.strip {
            Some(p) => Fill::Pic(p[usize::from(below)].clone()),
            None => Fill::Color(BLACK.alpha(0.55)),
        };
        let ends = row([row([dots(3)]).pad(10.0, 0.0, 0.0, 0.0), space(), row([dots(5)]).pad(0.0, 0.0, 10.0, 0.0)]);
        layers.push(place(ends.size(w, 13.0).fill(strip)));
        let body = blank(PILL, 16.0).bg(BLACK).radius(6.0);
        let cap = row([blank(PILL, 6.0).bg(BLACK)]).size(PILL, 16.0).align(edge);
        let (left, right) = super::shoulders(&pill_cx);
        let tab = stack([body, cap, row([label()]).size(PILL, 16.0).center()]);
        layers.push(place_at(row([left.size(4.0, 4.0), tab, right.size(4.0, 4.0)]).align(edge), pill_cx.below()));
    }
    stack(layers).size(w, H).radius(10.0)
}

// ---- Pill ----

const PREVIEW_W: f32 = 289.0;
const PILL_COL_GAP: f32 = 20.0;
const SPARE_W: f32 = W - PREVIEW_W - PILL_COL_GAP;
const PREVIEW_SCALE: f32 = PREVIEW_W / super::panel::PANEL_W;
const PREVIEW_TILE_RAD: f32 = 17.0 * PREVIEW_SCALE;
/// Nửa đường qua khe giữa pill giả lập và cột kho để kéo trong kho không tự nhảy vào pill.
const PREVIEW_AWAY: f32 = 22.0;
const SPARE_GAP: f32 = 8.0;
const SPARE_CELL: (f32, f32) = ((SPARE_W - SPARE_GAP) * 0.5, 36.0);
const SPARE_HEAD_H: f32 = 26.0;
const ABOUT_TILE_H: f32 = 52.0;

/// Câu nói khi nào một ô đang chưa có dữ liệu sẽ tự hiện trong pill.
fn tile_when(id: WidgetId) -> &'static str {
    match id {
        "music" => t!("tự hiện khi có nhạc đang phát", "appears during playback"),
        "weather" => t!("tự hiện khi đã chọn nơi xem ở trang Lịch và thời tiết", "appears after setting a location in Calendar and weather"),
        "agent" => t!("tự hiện khi có công cụ báo trạng thái agent", "appears when tools report agent status"),
        "project" => t!("tự hiện khi thấy repo bạn đang làm", "appears for active repos"),
        "quota" => t!("tự hiện khi đọc được hạn mức", "appears when usage is available"),
        "dev_ports" => t!("tự hiện khi có server đang chạy trên máy", "appears for local servers"),
        "clipboard" => t!("tự hiện khi bạn vừa chép gì đó", "appears after copying"),
        "shelf" => t!("tự hiện khi có file trên kệ", "appears for files on the shelf"),
        "file_sort" => t!("tự hiện khi có file chờ xếp", "appears for files to sort"),
        "layouts" => t!("tự hiện khi mở từ hai cửa sổ", "appears with two or more windows"),
        "coding_time" => t!("tự hiện khi tuần này có viết code", "appears after coding this week"),
        "server" => t!("tự hiện khi có địa chỉ đang theo dõi", "appears for monitored addresses"),
        "timer" | "focus" => t!("nhường chỗ cho đồng hồ đang chạy", "yields to the active timer"),
        _ => t!("chưa có gì để hiện", "nothing to show yet"),
    }
}

/// Ô mờ cho mục đang chưa có gì để hiện trong pill giả lập (vẽ ở cỡ bảng thật rồi mới thu nhỏ).
fn empty_preview_tile(cx: &Cx, id: WidgetId) -> N {
    let lb = row([
        cluster_icon(cx, id, 15.0),
        ellipsis(cx.app.cluster_name(id), 14.0, 600).color(MUTED),
    ])
    .gap(7.0)
    .h(Len::Px(17.5));
    let hint_style = TextStyle { lines: 2, line: 1.15, ..TextStyle::new(12.0, 500) };
    let hint = Node::new(Kind::Text(tile_when(id).into(), hint_style)).color(MUTED);
    col([lb, hint])
        .h(Len::Px(super::panel::TILE_H))
        .pad(14.0, 9.0, 14.0, 7.0)
        .gap(3.0)
        .bg(WHITE.alpha(0.05))
        .radius(17.0)
        .opacity(0.72)
}

/// Một ô bên trong pill giả lập: không bấm như thật, bấm để chọn, kéo để đổi chỗ hoặc bỏ.
fn preview_tile(cx: &Cx, s: &Settings, id: WidgetId, full: bool) -> N {
    let name = cx.app.cluster_name(id);
    let accent = cx.theme().accent;
    let picked = s.picked == Some(id);
    let carried = cx.app.tile_sorting.as_ref().is_some_and(|x| x.id == id);
    let raw = if super::panel::tile_span(cx, id).is_some() {
        super::panel::tile_body(cx, id, full)
    } else {
        empty_preview_tile(cx, id)
    };
    // Khử hết cử chỉ và khoá bên trong trước khi bọc khoá riêng của ô, tránh trùng khoá trong cửa sổ Cài đặt.
    let mut inner = raw.inert().shrink(PREVIEW_SCALE).w(Len::Fill(1.0));
    let card = if carried {
        let tint = Node::new(Kind::Space)
            .w(Len::Fill(1.0))
            .h(Len::Fill(1.0))
            .bg(accent.alpha(0.16))
            .radius(PREVIEW_TILE_RAD);
        let border = shape(
            Shape::Edge { width: 1.5, value: 1.0, color: accent },
            Len::Fill(1.0),
            Len::Fill(1.0),
        )
        .radius(PREVIEW_TILE_RAD);
        stack([tint, inner.opacity(0.35), border]).radius(PREVIEW_TILE_RAD)
    } else if picked {
        let border = shape(
            Shape::Edge { width: 1.5, value: 1.0, color: accent },
            Len::Fill(1.0),
            Len::Fill(1.0),
        )
        .radius(PREVIEW_TILE_RAD);
        stack([inner, border]).radius(PREVIEW_TILE_RAD)
    } else {
        if inner.radius <= 0.0 {
            inner = inner.radius(PREVIEW_TILE_RAD);
        }
        inner
    };
    card.hover(WHITE.alpha(0.08))
        .button(name, act(Do::Pick(if picked { None } else { Some(id) })))
        .tip(name)
        .sort_in(super::panel::TILES, settings::code(id), Some(|id, step| act(Do::TileSort { id, step })))
        .sort_away(PREVIEW_AWAY)
        .key(Key::at("tile", id), Motion::Slide)
}

/// Cột trái: pill thật thu còn 0,66 lần, đầu pill đứng yên, các ô cuộn bên trong như bảng thật.
fn pill_preview(cx: &Cx, s: &Settings, col_h: f32) -> N {
    let pill_cx = cx.for_pill();
    let ids = cx.app.tiles();
    let header_h = super::panel::home_header_h(cx) * PREVIEW_SCALE;
    let header = super::panel::home_header(&pill_cx)
        .inert()
        .shrink(PREVIEW_SCALE)
        .key(Key::of("pill-preview-head"), Motion::Slide);
    let grid = if cx.app.extra_page().is_some_and(|p| p.id == "lyrics") {
        col([row([text(t!("Lời bài hát", "Lyrics"), 13.0, 500).color(MUTED)]).center().h(Len::Px(72.0))])
    } else if ids.is_empty() {
        let empty = stack([
            row([text(t!("Kéo một mục vào đây", "Drop an item here"), 12.5, 500).color(MUTED)])
                .w(Len::Fill(1.0))
                .h(Len::Px(72.0))
                .center()
                .bg(WHITE.alpha(0.05))
                .radius(PREVIEW_TILE_RAD),
            shape(
                Shape::Edge { width: 1.0, value: 1.0, color: WHITE.alpha(0.16) },
                Len::Fill(1.0),
                Len::Fill(1.0),
            )
            .radius(PREVIEW_TILE_RAD),
        ])
        .h(Len::Px(72.0))
        .radius(PREVIEW_TILE_RAD)
        .sort_in(super::panel::TILES, 0, None);
        col([empty])
    } else {
        let items = ids.iter().map(|&id| {
            let full = super::panel::tile_span(&pill_cx, id).unwrap_or(matches!(id, "music" | "weather" | "agent"));
            (id, full)
        });
        super::panel::pack_tiles(items, 10.0 * PREVIEW_SCALE, |id, full| preview_tile(&pill_cx, s, id, full))
    };
    let pad_x = 18.0 * PREVIEW_SCALE;
    let pad_b = 14.0 * PREVIEW_SCALE;
    let mut body = grid
        .pad(pad_x, 0.0, pad_x, pad_b)
        .w(Len::Px(PREVIEW_W))
        .max_h((col_h - header_h).max(0.0))
        .scroll()
        .key(Key::of("pill-preview-scroll"), Motion::Slide);
    if let Some((id, turn)) = s.pill_reveal.filter(|(id, _)| ids.contains(id)) {
        body = body.reveal(Key::at("tile", id), turn, false);
    }
    let content = col([header, body]).w(Len::Px(PREVIEW_W));
    let shell = super::panel::panel_shell(&pill_cx, content, PREVIEW_W, col_h, PREVIEW_SCALE, true);
    col([shell]).w(Len::Px(PREVIEW_W)).h(Len::Px(col_h))
}

/// Một ô mục trong cột kho bên phải: kéo vào pill để đặt đúng chỗ, bấm để thêm vào cuối.
fn spare_cell(cx: &Cx, id: WidgetId) -> N {
    let name = cx.app.cluster_name(id);
    let label = tf!("Thêm {name} vào pill", "Add {name} to pill");
    row([
        cluster_icon(cx, id, 17.0),
        ellipsis(name, 13.0, 600).grow(),
        icon("f-add", 12.0).color(MUTED),
    ])
    .gap(8.0)
    .align(Align::Center)
    .size(SPARE_CELL.0, SPARE_CELL.1)
    .pad(11.0, 0.0, 10.0, 0.0)
    .radius(11.0)
    .bg(WHITE.alpha(0.05))
    .hover(HOVER)
    .button(label.clone(), act(Do::Tile(id, true)))
    .tip(label)
    .sort_in(super::panel::TILES, settings::code(id), Some(|id, step| act(Do::TileSort { id, step })))
    .sort_source()
    .sort_away(PREVIEW_AWAY)
}

/// Cột phải: các mục chưa có trong pill xếp 2 cột và nút Thêm từ plugin, tự cuộn riêng.
fn pill_spare(cx: &Cx, col_h: f32) -> N {
    let extra = row([icon("f-plug-connected", 15.0), text(t!("Thêm từ plugin", "Add plugin"), 13.0, 600)])
        .gap(8.0)
        .size(SPARE_CELL.0, SPARE_CELL.1)
        .center()
        .radius(11.0)
        .bg(CHIP)
        .hover(HOVER)
        .button(t!("Thêm từ plugin", "Add plugin"), act(Do::Open(Tab::Plugins)));
    let spare = cx.app.spare_tiles().into_iter();
    let mut rows = vec![];
    let mut items = spare.map(|id| spare_cell(cx, id)).chain([extra]).peekable();
    while items.peek().is_some() {
        rows.push(row(items.by_ref().take(2).collect::<Vec<_>>()).gap(SPARE_GAP));
    }
    let grid = col(rows)
        .gap(SPARE_GAP)
        .pad(0.0, 0.0, 0.0, 6.0)
        .w(Len::Px(SPARE_W))
        .h(Len::Px((col_h - SPARE_HEAD_H).max(0.0)))
        .scroll()
        .key(Key::of("pill-spare-scroll"), Motion::Slide);
    let head = row([title(t!("Chưa có trong pill", "Outside pill"))])
        .h(Len::Px(SPARE_HEAD_H))
        .pad(2.0, 2.0, 0.0, 6.0)
        .align(Align::Start);
    col([head, grid]).w(Len::Px(SPARE_W)).h(Len::Px(col_h))
}

fn page_strip(cx: &Cx, s: &Settings) -> N {
    let page = cx.app.page_index();
    let pages = &cx.app.config.pill.pages;
    let line = |kids| row(kids).align(Align::Center).gap(6.0).size(W, 44.0);
    if s.delete_page {
        return line(vec![
            ellipsis(t!("Xoá trang và trả các ô về kho?", "Delete this page and return its tiles?"), 14.0, 500).grow(),
            button(t!("Huỷ", "Cancel"), act(Do::PillPage(page))),
            button(t!("Xoá trang", "Delete page"), act(Do::DeletePage(true))),
        ]);
    }
    if s.editing == Some(Slot::PageName) {
        return typing(cx, s, t!("Tên trang", "Page name"), false).h(Len::Px(44.0));
    }
    let mut kids = vec![];
    for i in 0..=pages.len() {
        let active = page == i;
        let label = super::panel::page_title(cx, i);
        let mut tab = row([text((i + 1).to_string(), 13.0, 650).color(if active { BLACK } else { WHITE })])
            .size(30.0, 30.0).center().radius(10.0).bg(if active { cx.theme().accent } else { CHIP })
            .hover(HOVER).button(label.clone(), act(Do::PillPage(i))).tip(label);
        if i == 0 || pages[i - 1].id.is_empty() {
            tab = tab.sort_in(super::panel::TILES, pilune_core::tiles::page_slot(i), None);
        }
        kids.push(tab);
    }
    if pages.len() + 1 < pilune_core::config::MAX_PAGES {
        kids.push(button(t!("+ Thêm trang", "+ Add page"), act(Do::AddPage(false))));
        if !pages.iter().any(|p| p.id == "lyrics") {
            kids.push(button(t!("+ Lời bài hát", "+ Lyrics"), act(Do::AddPage(true))));
        }
    }
    kids.push(space().grow());
    kids.push(button(t!("Đổi tên", "Rename"), act(Do::Edit(Some(Slot::PageName)))));
    if page != 0 {
        kids.push(button(t!("Xoá", "Delete"), act(Do::DeletePage(false))));
    }
    line(kids)
}

/// Trang "Sắp xếp ô": trái là pill giả lập, phải là các mục chưa thêm, dưới là thông tin ô đang chọn.
fn pill_editor(cx: &Cx, s: &Settings, avail_h: f32) -> N {
    const TOP_PAD: f32 = 2.0;
    const BOT_PAD: f32 = 8.0;
    const FOOT_GAP: f32 = 8.0;
    let col_h = (avail_h - TOP_PAD - BOT_PAD - FOOT_GAP * 2.0 - ABOUT_TILE_H - 44.0).max(120.0);
    let ids = cx.app.tiles();
    let lyrics = cx.app.extra_page().is_some_and(|p| p.id == "lyrics");
    let right = if lyrics { space().grow() } else { pill_spare(cx, col_h) };
    let cols = row([pill_preview(cx, s, col_h), right])
        .gap(PILL_COL_GAP)
        .align(Align::Start)
        .size(W, col_h);
    let about = about_tile(cx, s.picked.filter(|id| ids.contains(id)));
    col([page_strip(cx, s), cols, if lyrics { space() } else { about }])
        .gap(FOOT_GAP)
        .pad(PAD, TOP_PAD, PAD, BOT_PAD)
        .size(SIZE.0 - SIDE_W, avail_h)
}

/// Dòng dưới cùng: việc làm được với ô đang chọn, hoặc hướng dẫn kéo thả.
fn about_tile(cx: &Cx, picked: Option<WidgetId>) -> N {
    let base = |kids: Vec<N>| row(kids).gap(8.0).align(Align::Center).h(Len::Px(ABOUT_TILE_H)).pad(4.0, 0.0, 0.0, 0.0).w(Len::Px(W));
    let Some(id) = picked else {
        let how = t!("Kéo ô lên số trang để chuyển, kéo ra ngoài để bỏ.", "Drag to a page number to move a tile, or outside to remove it.");
        return base(vec![ellipsis(how, 13.0, 500).color(MUTED)]);
    };
    let shows = super::panel::tile_span(cx, id).is_some();
    let on_bar = cx.app.side_of(id).is_some();
    let why = if shows && on_bar {
        t!("đang hiện trong pill và trên thanh", "on pill and bar")
    } else if shows {
        t!("đang hiện trong pill", "in pill")
    } else {
        tile_when(id)
    };
    let mut kids = vec![col([ellipsis(cx.app.cluster_name(id), 14.0, 600), ellipsis(why, 13.0, 500).color(MUTED)]).grow()];
    if !pilune_core::widget::PILL_ONLY.iter().any(|i| i.id == id) {
        let (name, side) = if on_bar { (t!("Bỏ khỏi thanh", "Remove from bar"), None) } else { (t!("Hiện trên thanh", "Show on bar"), Some(roomier(cx))) };
        kids.push(button(name, act(Do::Place(id, side))));
    }
    kids.push(button(t!("Bỏ khỏi pill", "Remove from pill"), act(Do::Tile(id, false))));
    base(kids)
}

fn pill(cx: &Cx) -> Vec<N> {
    let c = &cx.app.config;
    // Chọn đúng mép của thanh thì để pill đi theo thanh, lần sau dời thanh nó cũng dời theo.
    let stay = |name, v: bool| (name, c.pill.reserve_space == v, put("pill", "reserve_space", Value::Bool(v)));
    let after = |name, v: u8| (name, c.pill.hide_after == v, put("pill", "hide_after", Value::Int(i64::from(v))));
    let mut hiding = vec![];
    if cx.apart() {
        hiding.push(setting(
            t!("Khi pill nằm khác mép với thanh", "Pill on opposite edge"),
            if c.pill.reserve_space {
                t!("Có chỗ riêng, cửa sổ phóng to không bị che", "Reserve space, keep maximized windows clear")
            } else {
                t!("Đè lên ứng dụng rồi thu vào mép, chạm mép để hiện lại", "Overlay apps and hide at the edge. Touch to show")
            },
            segments(cx, t!("Khi pill nằm riêng", "Separate pill"), &[stay(t!("Tự ẩn", "Auto-hide"), false), stay(t!("Luôn hiện", "Always show"), true)]),
        ));
    }
    if c.pill_hides() {
        let times = [after(t!("3 giây", "3 s"), 3), after(t!("5 giây", "5 s"), 5), after(t!("10 giây", "10 s"), 10)];
        hiding.push(toggle(
            cx,
            t!("Luôn hiện khi đang phát nhạc", "Keep visible while music plays"),
            t!("Pill chỉ thu vào mép khi nhạc dừng", "Hide only when music stops"),
            c.pill.stay_for_music,
            "pill",
            "stay_for_music",
        ));
        hiding.push(setting(t!("Có tin mới thì hiện trong", "Show new alerts for"), t!("Rồi pill tự thu vào mép", "Then hide the pill"), segments(cx, t!("Tự ẩn sau", "Hide after"), &times)));
    }
    hiding.push(toggle(
        cx,
        t!("Thu pill thành icon", "Shrink pill to an icon"),
        t!("Chỉ còn một hình tròn, bấm vào để mở bảng", "Just a round icon, click to open the panel"),
        c.pill.icon_only,
        "pill",
        "icon_only",
    ));
    hiding.push(toggle(
        cx,
        t!("Thanh nhạc dọc ở mép trái", "Vertical music bar on the left"),
        t!("Ảnh bìa và nút điều khiển, rê chuột vào bìa để xem tên bài", "Cover and controls, hover the cover for the title"),
        c.pill.side_music,
        "pill",
        "side_music",
    ));
    let pill_edge = |name, below: bool| {
        let key = if below == c.bar_below() { "bar" } else if below { "bottom" } else { "top" };
        (name, c.pill_below() == below, choose("pill", "edge", key))
    };
    let open = |name, v: OpenBy, key| (name, c.pill.open_by == v, choose("pill", "open_by", key));
    let mut style = vec![
        shapes(cx),
        setting(
            t!("Vị trí pill", "Pill position"),
            if cx.apart() { t!("Đứng riêng, lời bài hát có chỗ rộng hơn", "Separate for more lyric space") } else { t!("Nằm giữa thanh", "Center on bar") },
            segments(cx, t!("Vị trí pill", "Pill position"), &[pill_edge(t!("Ở trên", "Top"), false), pill_edge(t!("Ở dưới", "Bottom"), true)]),
        ),
    ];
    style.extend(hiding);
    vec![
        group("", style),
        group(
            t!("Khi dùng", "Use"),
            vec![
                setting(
                    t!("Mở bảng chính khi", "Open panel on"),
                    "",
                    segments(cx, t!("Mở bảng", "Open panel"), &[open(t!("Trỏ chuột", "Hover"), OpenBy::Hover, "hover"), open(t!("Bấm", "Click"), OpenBy::Click, "click")]),
                ),
                toggle(
                    cx,
                    t!("Kho tạm", "Clipboard"),
                    t!("Nhớ 30 thứ vừa chép trong RAM, mục ghim lưu mã hoá trên máy này", "Keep 30 copies in RAM. Encrypt pinned items on this PC"),
                    c.clipboard.enabled,
                    "clipboard",
                    "enabled",
                ),
            ],
        ),
        group(t!("Chỉnh thêm", "More options"), [Tab::Look, Tab::Music, Tab::Alerts].map(|tab| link(tab).bg(WHITE.alpha(0.))).into()),
    ]
}

fn music(cx: &Cx) -> Vec<N> {
    let c = &cx.app.config;
    let background = |label: &'static str, mode, key: &str| {
        (label, c.music.album_background == mode, put("music", "album_background", Value::Text(key.into())))
    };
    use pilune_core::config::AlbumBackground::{WholePanel, AroundTile, Off};
    let quality = |label: &'static str, q: CoverQuality| {
        (label, c.music.cover_quality == q, put("music", "cover_quality", Value::Text(q.key().into())))
    };
    vec![
        group(
            t!("Nhạc", "Music"),
            vec![
                toggle(cx, t!("Lời bài hát", "Lyrics"), t!("Hiện lời theo nhạc trên pill. Tìm lời qua LRCLIB.", "Show synced lyrics on the pill using LRCLIB."), c.music.lyrics, "music", "lyrics"),
                toggle(
                    cx,
                    t!("Bìa album động", "Animated art"),
                    t!("Hiện bìa chuyển động từ Apple Music trong ô Nhạc", "Show Apple Music animations in the music tile"),
                    c.music.motion_cover,
                    "music",
                    "motion_cover",
                ),
                setting(
                    t!("Bìa album làm nền", "Album background"),
                    "",
                    segments(cx, t!("Bìa album làm nền", "Album background"), &[
                        background(t!("Tắt", "Off"), Off, "off"),
                        background(t!("Quanh ô nhạc", "Music tile"), AroundTile, "around_tile"),
                        background(t!("Cả bảng", "Panel"), WholePanel, "whole_panel"),
                    ]),
                ),
                setting(
                    t!("Độ nét", "Quality"),
                    t!("Cỡ bìa động tải từ Apple", "Apple artwork size"),
                    segments(
                        cx,
                        t!("Độ nét", "Quality"),
                        &[
                            quality(t!("Tiết kiệm 360", "Low 360"), CoverQuality::Saver),
                            quality(t!("Vừa 486", "Mid 486"), CoverQuality::Medium),
                            quality(t!("Nét 768", "High 768"), CoverQuality::Sharp),
                        ],
                    ),
                ),
            ],
        ),
    ]
}

fn alerts(cx: &Cx, s: &Settings) -> Vec<N> {
    let c = &cx.app.config;
    let secs = c.pill.notice_seconds.clamp(3, 15);
    let step = |label: &str, name: &str, enabled: bool, next: u8| {
        let mut btn = row([text(label, 15.0, 600).color(if enabled { WHITE } else { MUTED })])
            .size(30.0, 30.0)
            .center()
            .bg(WHITE.alpha(if enabled { 0.12 } else { 0.05 }))
            .radius(8.0);
        if enabled {
            btn = btn.hover(WHITE.alpha(0.18)).button(name, put("pill", "notice_seconds", Value::Int(i64::from(next))));
        }
        btn
    };
    let duration = row([
        step("−", t!("Giảm thời gian hiện tin", "Show alerts for less time"), secs > 3, secs.saturating_sub(1)),
        row([text(tf!("{secs} giây", "{secs}s"), 13.5, 600)]).w(Len::Px(56.0)).center(),
        step("+", t!("Tăng thời gian hiện tin", "Show alerts for longer"), secs < 15, (secs + 1).min(15)),
    ])
    .gap(4.0);
    vec![
        group(
            t!("Thông báo", "Notifications"),
            vec![toggle(
                cx,
                t!("Chỉ hiện thông báo trên pill", "Notifications on the pill only"),
                t!("Ẩn banner ở góc màn hình của Windows, vẫn có tiếng báo", "Hides the Windows corner banner and keeps the sound"),
                c.pill.hide_banners,
                "pill",
                "hide_banners",
            ),
                setting(t!("Thời gian hiện tin trên pill", "Pill alert duration"), t!("Từ 3 tới 15 giây", "3 to 15 seconds"), duration),
            ],
        ),
        group(
            t!("Ứng dụng không báo tin", "Muted apps"),
            plain_list(cx, s, &c.pill.ignored_apps, "pill", "ignored_apps", t!("Chặn ứng dụng", "Mute app"), t!("Tên ứng dụng, ví dụ Zalo", "App name, e.g. Zalo")),
        ),
        group(
            t!("Tải xuống", "Download"),
            vec![
                toggle(
                    cx,
                    t!("Báo tải file trên pill", "Downloads on pill"),
                    t!("Hiện tiến độ khi trình duyệt đang tải và lúc tải xong", "Show browser download progress and completion"),
                    c.pill.download_notices,
                    "pill",
                    "download_notices",
                ),
                editable(
                    cx,
                    s,
                    t!("Thư mục lưu file tải bằng Pilune", "Pilune download folder"),
                    &c.downloads.folder,
                    t!("Mặc định: thư mục Tải xuống của Windows", "Default: Windows Downloads"),
                    Slot::Text("downloads".into(), "folder".into()),
                ),
                toggle(
                    cx,
                    t!("Tải qua hyperdownload", "Use hyperdownload"),
                    t!("Khi hyperdownload đang chạy. Tắt thì Pilune tự tải", "Use hyperdownload when running. Otherwise use Pilune"),
                    c.downloads.use_hyperdownload,
                    "downloads",
                    "use_hyperdownload",
                ),
            ],
        ),
    ]
}

/// Công tắc đặt một cụm lên thanh. Muốn nó nằm đâu thì kéo ở thanh hoặc ở trang Thanh và tiện ích.
fn placed(cx: &Cx, side: Side, id: WidgetId) -> N {
    let on = cx.app.side_of(id).is_some();
    let next = if on { None } else { Some(side) };
    onoff(cx, cx.app.cluster_name(id), on, act(Do::Place(id, next)))
}

// ---- Plugin ----

fn reach(p: &Plugin) -> String {
    match (p.command.is_empty(), p.hosts.is_empty()) {
        (false, _) => tf!("Chạy lệnh {}", "Run {}", p.command),
        (_, false) => tf!("Gửi tới {}", "Send to {}", p.hosts.join(", ")),
        _ => String::new(),
    }
}

fn plugin_level(p: &Plugin) -> &'static str {
    if p.login.is_some() {
        t!("Đăng nhập", "Sign in")
    } else if p.fields.iter().any(|f| f.secret) {
        t!("Cần khoá", "Key required")
    } else if p.state == PluginState::NeedsSetup {
        t!("Nhập tên", "Enter name")
    } else {
        t!("Dùng ngay", "Ready to use")
    }
}

fn plugin_state(p: &Plugin) -> Option<(String, Color)> {
    match &p.state {
        PluginState::NeedsSetup => Some((t!("Cần điền thông tin", "Setup required").into(), WARN)),
        PluginState::Failed(why) => Some((why.clone(), WARN)),
        PluginState::Off | PluginState::Loading | PluginState::Ok(_) => None,
    }
}

fn plugins(cx: &Cx) -> Vec<N> {
    let side = roomier(cx);
    let list = &cx.app.widgets.plugins;
    let line_of = |p: &Plugin| {
        let sub = plugin_state(p).filter(|_| matches!(p.state, PluginState::Failed(_)));
        let words = col([
            ellipsis(&p.name, 14.0, 600),
            ellipsis(sub.as_ref().map_or(p.about.as_str(), |s| &s.0), 13.0, 500).color(sub.as_ref().map_or(MUTED, |s| s.1)),
        ])
        .grow();
        let open = row([cluster_icon(cx, p.id, 27.0), words, text(plugin_level(p), 12.5, 600).color(MUTED)])
            .gap(12.0)
            .h(Len::Px(46.0))
            .pad(8.0, 0.0, 8.0, 0.0)
            .grow()
            .radius(10.0)
            .hover(HOVER)
            .button(&p.name, act(Do::Plugin(Some(p.id))));
        row([open, placed(cx, side, p.id)]).gap(10.0).pad(7.0, 0.0, 13.0, 0.0).h(Len::Px(56.0)).w(Len::Px(W))
    };
    let mine: Vec<N> = list.iter().filter(|p| !p.bundled).map(line_of).collect();
    let mut out = vec![];
    if mine.is_empty() {
        out.push(note(t!("Chưa có plugin riêng. Thêm vào thư mục bên dưới rồi chọn Đọc lại.", "No custom plugins yet. Add one to the folder below and select Reload.")));
        out.push(blank(Len::Px(1.0), 12.0));
    }
    out.push(
        row([button(t!("Mở thư mục plugin", "Open plugins folder"), act(Do::PluginFolder)), button(t!("Đọc lại", "Reload"), act(Do::PluginReload))])
            .gap(8.0)
            .pad(0.0, 0.0, 0.0, 20.0),
    );
    if !mine.is_empty() {
        out.push(group(t!("Của bạn", "Yours"), mine));
    }
    let mut groups: Vec<&str> = vec![];
    for p in list.iter().filter(|p| p.bundled) {
        if !groups.contains(&p.group.as_str()) {
            groups.push(&p.group);
        }
    }
    // Pilune dành cho việc coding, nên nhóm đó đứng đầu.
    groups.sort_by_key(|g| *g != Group::Code.name());
    for g in groups {
        out.push(group(g, list.iter().filter(|p| p.bundled && p.group == g).map(line_of).collect()));
    }
    out
}

fn plugin(cx: &Cx, s: &Settings, p: &Plugin) -> Vec<N> {
    use pilune_core::settings::Account;
    use pilune_core::widget::LoginState;
    let form = &s.plugin_form;
    let busy = form.checking.is_some();
    let primary = |label: &str, action| {
        row([text(label, 14.0, 600).color(BLACK)])
            .h(Len::Px(36.0)).pad(18.0, 0.0, 18.0, 0.0).center()
            .bg(cx.theme().accent).hover(WHITE.alpha(0.15)).radius(10.0).button(label, act(action))
    };
    let mut out = vec![];
    let mut hidden = None;
    let mut can_check = true;
    if let Some((key, state)) = &p.login {
        let action = |op| Do::Account(p.id, op);
        let mut rows = vec![];
        match state {
            LoginState::Local { tool, connected } => {
                let label = tf!("Dùng phiên {tool}", "Use {tool} session");
                if *connected {
                    rows.push(setting(&tf!("Đang dùng {tool}", "Using {tool}"), "",
                        button(t!("Ngắt kết nối", "Disconnect"), act(Do::Forget(p.id, key.clone())))));
                } else if !busy {
                    let toggle = if s.show_key { t!("Ẩn khoá API", "Hide API key") } else { t!("Dùng khoá API", "Use API key") };
                    rows.push(line(vec![primary(&label, Do::UseSession), button(toggle, act(Do::ToggleKey))]));
                    rows.push(line(vec![words(t!("Chỉ dùng khi bạn đã đăng nhập trên máy này", "Use only if already signed in on this PC"),
                        t!("Pilune sẽ kiểm tra trước khi kết nối.", "Pilune checks access before connecting."))]));
                }
                can_check = *connected || s.show_key || busy || form.result.is_some();
            }
            LoginState::Ready => {
                let label = tf!("Đăng nhập {}", "Sign in to {}", p.name);
                let toggle = if s.show_key { t!("Ẩn khoá API", "Hide API key") } else { t!("Dùng khoá API", "Use API key") };
                rows.push(line(vec![primary(&label, action(Account::Login)), button(toggle, act(Do::ToggleKey))]));
                if p.id == "openrouter" {
                    rows.push(line(vec![words(t!("Chọn hạn mức thấp nhất khi cấp khoá", "Choose the lowest spending limit"),
                        t!("Khoá có thể dùng số dư. Pilune chỉ đọc số dư.", "This key can spend credits. Pilune only checks the balance."))]));
                }
                can_check = s.show_key || p.fields.iter().any(|f| f.key == *key && !f.value.is_empty());
            }
            LoginState::Waiting => {
                rows.push(setting(t!("Chờ bạn đồng ý trên trình duyệt", "Waiting for browser approval"), "", button(t!("Thôi", "Cancel"), act(action(Account::Cancel)))));
                can_check = false;
            }
            LoginState::Connected => {
                rows.push(setting(t!("Đã đăng nhập", "Signed in"), "", button(t!("Đăng xuất", "Sign out"), act(action(Account::Logout)))));
                if p.id == "openrouter" {
                    rows.push(setting(t!("Đăng xuất chỉ xoá khoá trên máy này", "Signing out only removes the local key"), "",
                        button(t!("Quản lý khoá", "Manage keys"), Action::Url("https://openrouter.ai/settings/keys".into()))));
                }
            }
            LoginState::SigningOut => {
                rows.push(line(vec![words(t!("Đang đăng xuất", "Signing out"), "")]));
                can_check = false;
            }
        }
        if !s.show_key || !matches!(state, LoginState::Ready | LoginState::Local { connected: false, .. }) {
            hidden = Some(key);
        }
        if !rows.is_empty() && !busy { out.push(group("", rows)); }
    }
    let mut rows = vec![];
    if hidden.is_none() {
        for (i, step) in p.steps.iter().enumerate() {
            let style = TextStyle { lines: 4, line: 1.35, ..TextStyle::new(14.0, 500) };
            let mut parts = vec![
                row([text((i + 1).to_string(), 12.5, 600)]).size(24.0, 24.0).center().bg(CHIP).radius(12.0),
                Node::new(Kind::Text(step.text.clone(), style)).grow(),
            ];
            if let Some(url) = &step.link {
                let click = if p.key_page.as_ref() == Some(url) { act(Do::KeyPage) } else { Action::Url(url.clone()) };
                parts.push(button(t!("Mở trang", "Open page"), click));
            }
            rows.push(line(parts).align(Align::Center));
        }
        if p.steps.is_empty() {
            let mut links = vec![];
            if p.key_page.is_some() {
                links.push(button(t!("Lấy khoá", "Get key"), act(Do::KeyPage)));
            }
            if !p.help.is_empty() && p.key_page.as_ref() != Some(&p.help) {
                links.push(button(t!("Hướng dẫn", "Guide"), Action::Url(p.help.clone())));
            }
            if !links.is_empty() { rows.push(line(links)); }
        }
        if s.key_offer.is_some() {
            rows.push(setting(t!("Dùng khoá vừa chép?", "Use copied key?"), "", row([
                button(t!("Dùng", "Use"), act(Do::UseKey)), button(t!("Thôi", "Cancel"), act(Do::SkipKey)),
            ]).gap(8.0)));
        }
    }
    for f in p.fields.iter().filter(|f| hidden != Some(&f.key)) {
        let slot = if f.secret { Slot::Secret(p.id, f.key.clone()) } else { Slot::Text(format!("plugin.{}", p.id), f.key.clone()) };
        if s.editing.as_ref() == Some(&slot) {
            rows.push(line(vec![words(&f.name, &f.detail)]).pad(15.0, 7.0, 13.0, 0.0));
            rows.push(typing_with(cx, s, &f.hint, f.secret, t!("Xong", "Done")));
            continue;
        }
        let draft = form.draft.get(&f.key);
        let value = draft.unwrap_or(&f.value);
        let shown = match (f.secret, value.is_empty()) {
            (true, false) if draft.is_some() => "••••••••",
            (true, false) => t!("Đã lưu trong Windows", "Saved in Windows"),
            (_, true) => &f.hint,
            _ => value,
        };
        let mut field = row([ellipsis(shown, 13.5, 500).color(if value.is_empty() { MUTED } else { WHITE }).grow()])
            .pad(11.0, 0.0, 11.0, 0.0).size(232.0, 34.0).bg(BLACK.alpha(0.35)).radius(9.0);
        if !busy {
            field = field.hover(HOVER).button(&f.name, act(Do::Edit(Some(slot))));
        }
        let style = TextStyle { lines: 3, line: 1.3, ..TextStyle::new(12.5, 500) };
        let mut parts = vec![col([ellipsis(&f.name, 14.0, 600), Node::new(Kind::Text(f.detail.clone(), style)).color(MUTED)]).grow(), field];
        if f.secret && !f.value.is_empty() && !busy {
            parts.push(button(t!("Xoá", "Delete"), act(Do::Forget(p.id, f.key.clone()))));
        }
        rows.push(line(parts).align(Align::Center));
    }
    if can_check && !p.fields.is_empty() {
        let (msg, color) = match &form.result {
            _ if busy => (t!("Đang kiểm tra…", "Checking…").into(), MUTED),
            Some(Ok(data)) if data.is_empty() => (t!("Đã kiểm tra và lưu", "Checked and saved").into(), cx.theme().accent_light),
            Some(Ok(data)) => (tf!("Đã lưu · {data}", "Saved · {data}"), cx.theme().accent_light),
            Some(Err(why)) => (why.clone(), WARN),
            None => (t!("Tự lưu khi đọc được dữ liệu", "Saves after a successful check").into(), MUTED),
        };
        let mut parts = vec![];
        if !(busy || hidden.is_some() && matches!(p.login, Some((_, LoginState::Local { connected: false, .. })))) {
            parts.push(primary(t!("Kiểm tra", "Check"), Do::CheckPlugin));
        }
        let style = TextStyle { lines: 4, line: 1.35, ..TextStyle::new(13.0, 500) };
        parts.push(Node::new(Kind::Text(msg, style)).color(color).grow());
        rows.push(line(parts).align(Align::Center));
    }
    if let PluginState::Failed(why) = &p.state && form.result.is_none() && !busy {
        rows.push(line(vec![ellipsis(why, 13.0, 500).color(WARN).grow()]));
    }
    if !rows.is_empty() { out.push(group("", rows)); }
    let on = cx.app.tile_page(p.id).is_some();
    out.push(group("", vec![
        line(vec![cluster_icon(cx, p.id, 28.0), words(&p.about, &reach(p))]),
        setting(t!("Hiện trên thanh", "Show on bar"), "", placed(cx, roomier(cx), p.id)),
        setting(t!("Hiện trong pill", "Show in pill"), t!("Đọc dữ liệu khi bạn mở bảng", "Loads when you open the panel"), onoff(cx, t!("Hiện trong pill", "Show in pill"), on, act(Do::Tile(p.id, !on)))),
    ]));
    out
}

// ---- Ứng dụng ----

fn focus_rules(cx: &Cx, s: &Settings) -> N {
    let f = cx.app.saved.focus.as_deref();
    let sites = f.map_or(&[][..], |f| f.sites.as_slice());
    let apps = f.map_or(&[][..], |f| f.apps.as_slice());
    let mut rows = vec![note(t!(
        "Chỉ thu nhỏ cửa sổ trong phiên tập trung. Bạn có thể cho dùng lại 5 phút trên pill.",
        "Windows are only minimized during focus. Allow 5 minutes from the pill."
    )).pad(11., 5., 11., 2.)];
    let blocked: Vec<_> = sites
        .iter()
        .map(|site| (site.clone(), String::new(), Action::FocusSite(site.clone())))
        .collect();
    rows.extend(list(
        cx,
        s,
        &blocked,
        t!("Thêm trang web", "Add website"),
        t!("Tên miền, ví dụ facebook.com", "Domain, e.g. facebook.com"),
        Slot::FocusSite,
    ));
    if s.editing == Some(Slot::FocusSite) && !s.text.is_empty() && pilune_core::focus::domain(&s.text).is_none() {
        rows.push(note(t!(
            "Chỉ nhập tên miền, không kèm đường dẫn.",
            "Enter the domain without a path."
        )));
    }
    let suggestions: Vec<_> = ["facebook.com", "youtube.com", "tiktok.com"]
        .into_iter()
        .filter(|site| !sites.iter().any(|x| x == site))
        .map(|site| button(&format!("+ {site}"), Action::FocusSite(site.into())))
        .collect();
    if !suggestions.is_empty() {
        rows.push(line(suggestions));
    }
    let app_row = |id: &str, name: &str, label: &str| {
        let img = cx
            .app
            .app_icon(id)
            .map_or_else(|| blank(Len::Px(20.), 20.), |p| pic(p, 20., 20.));
        line(vec![
            img,
            words(name, ""),
            button(label, Action::FocusApp(id.into(), name.into())),
        ])
        .h(Len::Px(46.))
    };
    for (id, name) in apps {
        rows.push(app_row(id, name, t!("Bỏ", "Remove")));
    }
    if s.editing == Some(Slot::FocusApp) {
        rows.push(typing_with(
            cx,
            s,
            t!("Tìm app đang mở hoặc đã cài", "Find an open or installed app"),
            false,
            t!("Xong", "Done"),
        ));
        let query = s.text.to_lowercase();
        let mut seen = std::collections::HashSet::new();
        let open = cx
            .app
            .apps
            .iter()
            .filter(|a| !a.windows.is_empty())
            .map(|a| (&a.id, &a.name));
        let installed = cx.app.start.apps.iter().map(|a| (&a.id, &a.name));
        for (id, name) in open
            .chain(installed)
            .filter(|(id, name)| {
                !pilune_core::focus::protected(id)
                    && name.to_lowercase().contains(&query)
                    && !apps.iter().any(|a| a.0 == **id)
                    && seen.insert(*id)
            })
            .take(12)
        {
            rows.push(app_row(id, name, t!("Thêm", "Add")));
        }
    } else {
        rows.push(setting(
            t!("App đang mở hoặc đã cài", "Open or installed apps"),
            "",
            button(t!("Thêm app", "Add app"), act(Do::Edit(Some(Slot::FocusApp)))),
        ));
    }
    if cx.app.saved.focus.as_deref().is_some_and(|f| !f.history.is_empty()) {
        rows.push(setting(
            t!("Lịch sử tập trung", "Focus history"),
            t!("Lưu 90 ngày, chỉ trên máy này", "Kept for 90 days, only on this PC"),
            button(t!("Xoá", "Clear"), Action::ForgetFocus),
        ));
    }
    group(t!("Chặn khi tập trung", "Block during focus"), rows)
}

fn apps(cx: &Cx, s: &Settings) -> Vec<N> {
    let c = &cx.app.config;
    let zoom = |name, v: Magnify, key| (name, c.dock.magnify == v, choose("dock", "magnify", key));
    let app_row = |id: &str, action_label: &str, action: Action| {
        let img = match cx.app.app_icon(id) {
            Some(p) => pic(p, 20.0, 20.0),
            None => blank(Len::Px(20.0), 20.0),
        };
        line(vec![img, words(&cx.app.app_display_name(id), ""), button(action_label, action)]).h(Len::Px(46.0))
    };
    let mut out = vec![group(
        t!("Hàng app trên thanh", "Bar apps"),
        vec![
            setting(
                t!("Icon phóng to theo chuột", "Magnify icons on hover"),
                "",
                segments(
                    cx,
                    t!("Phóng to", "Maximized"),
                    &[zoom(t!("Lớn", "Large"), Magnify::Large, "large"), zoom(t!("Vừa", "Medium"), Magnify::Medium, "medium"), zoom(t!("Tắt", "Off"), Magnify::Off, "off")],
                ),
            ),
            toggle(cx, t!("Tên cạnh icon app đang mở", "Label open apps"), t!("Tự ẩn tên khi thiếu chỗ", "Hide labels if space is tight"), c.dock.labels, "dock", "labels"),
            toggle(cx, t!("Không gộp cửa sổ", "Separate windows"), t!("Mỗi cửa sổ một icon", "One icon per window"), c.dock.split_windows, "dock", "split_windows"),
            setting(t!("Bấm giữa trên icon", "Middle-click icon"), t!("Đóng cửa sổ dùng gần nhất nếu có nhiều", "Close the last active window"), segments(cx, t!("Bấm giữa", "Middle-click"), &[
                (t!("Mở thêm", "New"), !c.dock.middle_click_closes, put("dock", "middle_click_closes", Value::Bool(false))),
                (t!("Đóng", "Close"), c.dock.middle_click_closes, put("dock", "middle_click_closes", Value::Bool(true))),
            ])),
            toggle(cx, t!("Xem trước cửa sổ", "Window previews"), t!("Dừng chuột trên app đang mở", "Hover over a running app"), c.dock.previews, "dock", "previews"),
        ],
    )];
    out.insert(0, note(t!("Để ghim hoặc bỏ ghim, bấm phải vào biểu tượng ứng dụng trên thanh.", "Right-click an app on the bar to pin or unpin it.")).pad(4., 0., 4., 14.));
    out.push(link(Tab::Ai));
    out.push(blank(Len::Px(1.), 16.));
    out.push(focus_rules(cx, s));
    if !c.tray.hidden.is_empty() {
        let rows = c.tray.hidden.iter().map(|key| {
            setting(cx.app.tray_name(key), "", button(t!("Hiện lại", "Restore"), Action::TrayHide(key.clone(), false)))
        }).collect();
        out.push(group(t!("Biểu tượng đã ẩn khỏi khay", "Hidden tray icons"), rows));
    }
    if !c.apps.groups.is_empty() {
        for (idx, g) in c.apps.groups.iter().enumerate() {
            let heading = if g.name.trim().is_empty() {
                tf!("Nhóm {}", "Group {}", idx + 1)
            } else {
                tf!("Nhóm: {}", "Group: {}", g.name)
            };
            let mut rows: Vec<N> = g
                .apps
                .iter()
                .map(|id| {
                    let img = match cx.app.app_icon(id) {
                        Some(p) => pic(p, 20.0, 20.0),
                        None => blank(Len::Px(20.0), 20.0),
                    };
                    let sub = if cx.app.is_app_present(id) { "" } else { t!("Đã gỡ cài đặt", "Uninstalled") };
                    line(vec![
                        img,
                        words(&cx.app.app_display_name(id), sub),
                        button(t!("Bỏ ra", "Remove"), Action::GroupRemoveApp(idx, id.clone())),
                    ])
                    .h(Len::Px(if sub.is_empty() { 46.0 } else { 54.0 }))
                })
                .collect();
            rows.push(setting(
                t!("Tách nhóm", "Ungroup"),
                t!("Đưa các app trở lại hàng chính", "Return apps to main row"),
                button(t!("Tách nhóm", "Ungroup"), Action::GroupUngroup(idx)),
            ));
            out.push(group(&heading, rows));
        }
    }
    if !c.apps.hidden.is_empty() {
        let rows = c.apps.hidden.iter().map(|id| app_row(id, t!("Hiện lại", "Restore"), Action::AppHide(id.clone(), false))).collect();
        out.push(group(t!("App đang ẩn", "Hidden apps"), rows));
    }
    if !c.apps.icons.is_empty() {
        let rows = c.apps.icons.keys().map(|id| app_row(id, t!("Về icon gốc", "Reset icon"), Action::AppResetIcon(id.clone()))).collect();
        out.push(group(t!("App đã đổi icon", "Custom icons"), rows));
    }
    advanced(s, &mut out, || {
        let mut extra = vec![group(t!("Thời gian", "Time"), {
            let mut rows = vec![
                toggle(cx, t!("Đếm thời gian dùng máy", "Track PC use"), t!("Chỉ lưu tên app và số phút trên máy này", "Save only app names and minutes locally"), c.screen_time.enabled, "screen_time", "enabled"),
                toggle(cx, t!("Đếm thời gian code", "Track coding time"), t!("Chỉ tính app viết code và app bạn thêm", "Count editors and apps you add"), c.coding_time.enabled, "coding_time", "enabled"),
            ];
            rows.extend(plain_list(cx, s, &c.coding_time.apps, "coding_time", "apps", t!("Tính thêm app", "Add app"), t!("Tên app, ví dụ Figma", "App name, e.g. Figma")));
            rows
        })];
        extra.push(group(
            t!("Cổng dev hiện thêm", "More dev ports"),
            plain_list(cx, s, &c.dev_ports.extra, "dev_ports", "extra", t!("Thêm chương trình", "Add program"), t!("Tên file exe, ví dụ caddy.exe", "File name, e.g. caddy.exe")),
        ));
        extra
    });
    out
}

// ---- Start ----

fn terminal(cx: &Cx, s: &Settings) -> N {
    let t = &cx.app.config.terminal;
    let target = &cx.app.config.start.terminal;
    let shells = [("PowerShell", ""), ("cmd", "cmd"), ("Git Bash", "git-bash"), ("WSL", "wsl")]
        .into_iter()
        .filter(|(_, id)| matches!(*id, "" | "cmd") || cx.app.terminal_shells.as_ref().is_some_and(|list| list.iter().any(|v| v == id)))
        .map(|(name, id)| (name, t.shell == id, choose("terminal", "shell", id)))
        .collect::<Vec<_>>();
    let destinations = [("Windows", "windows"), (t!("Terminal của Pilune", "Pilune terminal"), "pilune")]
        .map(|(name, id)| (name, target == id, choose("start", "terminal", id)));
    let height = [("30%", 30), ("45%", 45), ("60%", 60), ("75%", 75)].map(|(name, v)| {
        (name, (t.height * 100.).round() as i32 == v, put("terminal", "height", Value::Number(v as f64 / 100.)))
    });
    let size = [("11", 11), ("13", 13), ("15", 15), ("17", 17)].map(|(name, v)| {
        (name, t.font_size == v, put("terminal", "font_size", Value::Int(i64::from(v))))
    });
    group("Terminal", vec![
        toggle(cx, t!("Terminal nhanh", "Quick terminal"), t!("Ẩn khung vẫn giữ lại phiên", "Keep session when hidden"), t.enabled, "terminal", "enabled"),
        toggle(cx, t!("Luôn mở bằng quyền quản trị", "Always open as administrator"), t!("Windows hỏi quyền cho từng tab", "Windows asks for each tab"), t.admin, "terminal", "admin"),
        setting(t!("Dự án và Start", "Projects and Start"), "", segments(cx, t!("Mở terminal", "Open terminal"), &destinations)),
        setting(t!("Trình dòng lệnh", "Shell"), "", segments(cx, t!("Vỏ terminal", "Terminal shell"), &shells)),
        setting(t!("Chiều cao", "Height"), "", segments(cx, t!("Chiều cao terminal", "Terminal height"), &height)),
        editable(cx, s, t!("Phông chữ", "Font"), &t.font, "Cascadia Mono", Slot::Text("terminal".into(), "font".into())),
        setting(t!("Cỡ chữ", "Font size"), "", segments(cx, t!("Cỡ chữ terminal", "Terminal font size"), &size)),
    ])
}

fn search_engines(cx: &Cx, s: &Settings) -> N {
    let c = &cx.app.config.start;
    use pilune_core::config::{engine, ENGINES};
    let mut engines = vec![];
    let select = |url: &str| if c.web_search == url {
        text(t!("Mặc định", "Default"), 13., 600).color(cx.theme().accent)
    } else { button(t!("Đặt mặc định", "Set default"), choose("start", "web_search", url)) };
    for (prefix, name, url) in ENGINES {
        engines.push(setting(&format!("{name}  !{prefix}"), "", select(url)));
    }
    for (i, line) in c.search_engines.iter().enumerate() {
        let slot = Slot::Engine(Some(i));
        if s.editing.as_ref() == Some(&slot) {
            engines.push(typing(cx, s, t!("vd Ví dụ https://example.org/?q={}", "ex Example https://example.org/?q={}"), false));
            continue;
        }
        let mut actions = vec![];
        let mut title = tf!("Công cụ {}", "{} engine", i + 1);
        if let Some((prefix, name, url)) = engine(line) {
            title = format!("{name}  !{prefix}");
            actions.push(select(url));
        }
        actions.push(button(t!("Sửa", "Edit"), act(Do::Edit(Some(slot)))));
        actions.push(button(t!("Xoá", "Delete"), act(Do::Remove("start".into(), "search_engines".into(), line.clone()))));
        engines.push(setting(&title, "", row(actions).gap(6.)));
    }
    engines.push(note(t!("Gõ !g rồi nhập từ khoá để tìm với Google. Khi thêm, nhập tiền tố riêng, tên và địa chỉ HTTPS chứa {}.", "Type !g and a query for Google. Add a unique prefix, name and HTTPS URL with {}.")).pad(15., 6., 15., 6.));
    engines.extend(list(cx, s, &[], t!("Thêm công cụ", "Add engine"), t!("vd Ví dụ https://example.org/?q={}", "ex Example https://example.org/?q={}"), Slot::Engine(None)));
    group(t!("Công cụ tìm kiếm", "Search engines"), engines)
}

fn start(cx: &Cx, s: &Settings) -> Vec<N> {
    let c = &cx.app.config.start;
    let k = &cx.app.config.keys;
    let ch = &cx.app.config.screenshot;
    let snap_tool = |name, v: SnapTool, key| (name, ch.tool == v, choose("screenshot", "tool", key));
    let hidden_rows: Vec<N> = if c.hidden.is_empty() {
        vec![line(vec![text(t!("Chưa ẩn app nào. Bấm phải vào app trong Start rồi chọn Ẩn khỏi Start.", "No hidden apps. Right-click an app in Start and choose Hide from Start."), 13.0, 500).color(MUTED)]).h(Len::Px(40.0))]
    } else {
        c.hidden.iter()
            .map(|id| {
                let known = cx.app.start.apps.iter().find(|a| a.id == *id);
                let name = known.map_or_else(
                    || {
                        std::path::Path::new(id)
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .filter(|s| !s.is_empty())
                            .unwrap_or(id)
                            .to_string()
                    },
                    |a| a.name.clone(),
                );
                let sub = if known.is_some() { "" } else { t!("Đã gỡ khỏi máy", "Removed") };
                setting(&name, sub, button(t!("Hiện lại", "Restore"), Action::StartHide(id.clone(), false)))
            })
            .collect()
    };
    let mut rows = vec![
        group("Terminal", vec![
        editable(cx, s, t!("Phím mở Terminal", "Terminal shortcut"), &cx.app.config.terminal.shortcut, t!("Win và một chữ cái", "Win and a letter"), Slot::Text("terminal".into(), "shortcut".into())),
        ]),
        group(
            t!("Phím tắt", "Shortcuts"),
            vec![
                key_row(cx, &["Win"], "Start", t!("Tắt thì mở Start của Windows", "Off opens Windows Start"), c.win_key, "start", "win_key"),
                toggle(
                    cx,
                    t!("Tắt phím Win khi chơi game", "Disable Win in games"),
                    t!("Chỉ chặn Win bấm riêng khi ứng dụng toàn màn hình", "Block Win alone in fullscreen apps"),
                    k.block_win_in_games,
                    "keys",
                    "block_win_in_games",
                ),
                key_row(cx, &["Win", "S"], t!("Tìm kiếm", "Search"), t!("Mở Start để gõ ngay, Win+Q cũng vậy", "Open Start ready to type, also with Win+Q"), k.win_s, "keys", "win_s"),
                key_row(
                    cx,
                    &["Win", "V"],
                    t!("Kho tạm", "Clipboard"),
                    if cx.app.config.clipboard.enabled { t!("Thay bảng clipboard của Windows", "Replace Windows clipboard history") } else { t!("Kho tạm đang tắt, bật ở trang Pill", "Clipboard off. Enable under Pill") },
                    k.win_v,
                    "keys",
                    "win_v",
                ),
                key_row(cx, &["Win", "N"], t!("Thông báo", "Notifications"), t!("Thay trung tâm thông báo của Windows", "Replace Windows notifications"), k.win_n, "keys", "win_n"),
                key_row(cx, &["Win", "A"], "Control Center", t!("Thay bảng cài đặt nhanh của Windows", "Replace Windows quick settings"), k.win_a, "keys", "win_a"),
                key_row(cx, &["Win", "B"], t!("Khay hệ thống", "System tray"), t!("Đi giữa các biểu tượng bằng mũi tên", "Use arrow keys to move between icons"), k.win_b, "keys", "win_b"),
                key_row(cx, &["Win", "X"], t!("Menu nhanh", "Quick menu"), t!("Công cụ hệ thống và nút nguồn", "System tools and power"), k.win_x, "keys", "win_x"),
                key_row(
                    cx,
                    &["Ctrl", "Shift", "Esc"],
                    t!("Trình quản lý tác vụ", "Task manager"),
                    t!("Tắt thì mở Task Manager của Windows", "Off opens Windows Task Manager"),
                    k.ctrl_shift_esc,
                    "keys",
                    "ctrl_shift_esc",
                ),
                key_row(cx, &["Alt", "Tab"], t!("Chuyển cửa sổ", "Switch windows"), t!("Có hình cửa sổ, gõ tên để lọc", "See previews and type to filter"), c.alt_tab, "start", "alt_tab"),
                line(vec![
                    words(t!("App trên thanh", "Bar apps"), t!("Thêm Shift thì mở cửa sổ mới", "Shift opens a new window")),
                    caps(&["Win", "1…9"]),
                    row([]).size(46.0, 30.0),
                ])
                .h(Len::Px(54.0)),
                toggle(cx, t!("Phím âm lượng hiện trên pill", "Volume keys on pill"), t!("Tắt thì Windows hiện ô âm lượng như cũ", "Off uses Windows volume controls"), k.volume, "keys", "volume"),
            ],
        ),
        group(
            "Start",
            vec![
                toggle(
                    cx,
                    t!("Chỉ hiện app đã ghim", "Pinned apps only"),
                    t!("Bỏ dự án và file gần đây ở trang chính Start", "Hide projects and recent files on Start home"),
                    c.pinned_only,
                    "start",
                    "pinned_only",
                ),

                editable(cx, s, t!("Trang tìm khác", "Other search URL"), &c.web_search, t!("Địa chỉ có {} thay cho từ khoá", "Use {} for the search term"), Slot::Text("start".into(), "web_search".into())),
            ],
        ),
    ];
    advanced(s, &mut rows, || vec![
        group(t!("Phím và cửa sổ", "Keys and windows"), vec![
                admin_switch(cx),
                setting(t!("Cửa sổ trong Alt+Tab", "Alt+Tab windows"), "", segments(cx, t!("Màn hình", "Display"), &[
                    (t!("Mọi màn hình", "All displays"), !c.alt_tab_this_screen, put("start", "alt_tab_this_screen", Value::Bool(false))),
                    (t!("Màn hình có chuột", "Pointer display"), c.alt_tab_this_screen, put("start", "alt_tab_this_screen", Value::Bool(true))),
                ])),
                setting(t!("Chờ trước khi hiện Alt+Tab", "Alt+Tab delay"), t!("Bấm nhanh vẫn đổi cửa sổ", "Quick taps still switch"), segments(cx, t!("Trễ Alt+Tab", "Delay"), &[
                    ("0 ms", c.alt_tab_delay == 0, put("start", "alt_tab_delay", Value::Int(0))),
                    ("100 ms", c.alt_tab_delay == 100, put("start", "alt_tab_delay", Value::Int(100))),
                    ("200 ms", c.alt_tab_delay == 200, put("start", "alt_tab_delay", Value::Int(200))),
                ])),
            ],
        ),
        terminal(cx, s),
        group(
            t!("Chụp màn hình", "Screenshots"),
            vec![
                setting(
                    t!("Công cụ chụp", "Capture tool"),
                    "",
                    segments(
                        cx,
                        t!("Công cụ chụp", "Capture tool"),
                        &[snap_tool("Pilune", SnapTool::Pilune, "pilune"), snap_tool("Windows", SnapTool::Windows, "windows")],
                    ),
                ),
                toggle(
                    cx,
                    t!("Phím Print Screen mở Pilune", "Print Screen opens Pilune"),
                    t!("Bật để phím Print Screen chụp trực tiếp bằng Pilune", "Capture directly with Pilune on Print Screen"),
                    ch.print_screen,
                    "screenshot",
                    "print_screen",
                ),
                toggle(cx,t!("Tự đặt tên ảnh theo nội dung","Name screenshots automatically"),t!("Đọc chữ trên máy. Tên file có thể chứa thông tin riêng tư.","Local OCR. Names may contain private text."),ch.auto_name,"screenshot","auto_name"),
                editable(
                    cx,
                    s,
                    t!("Phím tắt riêng", "Custom shortcut"),
                    &ch.shortcut,
                    t!("Ví dụ Ctrl+Shift+S, để trống là tắt", "E.g. Ctrl+Shift+S, blank for off"),
                    Slot::Text("screenshot".into(), "shortcut".into()),
                ),
                editable(
                    cx,
                    s,
                    t!("Thư mục lưu ảnh", "Save folder"),
                    &ch.folder,
                    t!("Mặc định: Ảnh\\Pilune", "Default: Pictures\\Pilune"),
                    Slot::Text("screenshot".into(), "folder".into()),
                ),
            ],
        ),
        search_engines(cx, s),
        group(t!("App đã ẩn", "Hidden apps"), hidden_rows),
        group(
            t!("Thư mục dự án", "Project folders"),
            plain_list(cx, s, &c.project_folders, "start", "project_folders", t!("Thêm thư mục", "Add folder"), t!("Đường dẫn thư mục chứa các repo", "Folder containing repos")),
        ),
        note(t!("Để trống thì Pilune tự tìm dự án từ lịch sử của VS Code và T3 Code.", "Leave blank to find projects from VS Code and T3 Code history.")),
    ]);
    rows
}

// ---- AI và GitHub ----

fn ai(cx: &Cx, s: &Settings) -> Vec<N> {
    let c = &cx.app.config;
    let mut out = vec![group(
        "",
        vec![
            toggle(cx, t!("Lấy số liệu AI từ T3 Code", "Get AI usage from T3 Code"), t!("Tắt thì hỏi thẳng Claude Code, Codex và Antigravity", "When off, query Claude Code, Codex and Antigravity directly"), c.t3code.enabled, "t3code", "enabled"),
            toggle(cx, "GitHub", t!("Cần lệnh gh đã đăng nhập", "Sign in with gh first"), c.github.enabled, "github", "enabled"),
        ],
    )];

    use pilune_core::config::{Api, Provider};
    let chat = &c.chat;
    let field = |name, value: &str, hint, key: &str| {
        editable(cx, s, name, value, hint, Slot::Text("chat".into(), key.into()))
    };
    let mut rows = vec![
        toggle(
            cx,
            t!("Trò chuyện", "Chat"),
            t!("Hội thoại chỉ nằm trong bộ nhớ Pilune và mất khi tắt ứng dụng.", "Chats stay in memory and disappear when Pilune exits."),
            chat.enabled,
            "chat",
            "enabled",
        ),
        field(t!("Phím tắt", "Shortcuts"), &chat.shortcut, t!("Để trống để tắt", "Blank for off"), "shortcut"),
        setting(
            t!("Nguồn", "Provider"),
            "",
            segments(
                cx,
                t!("Nguồn", "Provider"),
                &[
                    (
                        "Claude Code",
                        chat.provider == Provider::ClaudeCode,
                        choose("chat", "provider", "claude_code"),
                    ),
                    (
                        "Codex",
                        chat.provider == Provider::Codex,
                        choose("chat", "provider", "codex"),
                    ),
                    (
                        t!("Khoá API", "API key"),
                        chat.provider == Provider::ApiKey,
                        choose("chat", "provider", "api_key"),
                    ),
                ],
            ),
        ),
    ];
    if chat.provider == Provider::ApiKey {
        rows.push(setting(
            t!("Kiểu API", "API type"),
            "",
            segments(
                cx,
                t!("Kiểu API", "API type"),
                &[
                    ("OpenAI", chat.api == Api::Openai, choose("chat", "api", "openai")),
                    (
                        "Anthropic",
                        chat.api == Api::Anthropic,
                        choose("chat", "api", "anthropic"),
                    ),
                ],
            ),
        ));
        rows.push(field(
            t!("Địa chỉ", "URL"),
            &chat.address,
            t!("URL HTTPS đầy đủ, gồm cả đường dẫn", "Full HTTPS URL including path"),
            "address",
        ));
        rows.push(field("Model", &chat.model, t!("Tên model", "Model"), "model"));
        if !chat.address.is_empty() {
            let slot = Slot::Secret("chat", chat.address.clone());
            rows.push(if s.editing.as_ref() == Some(&slot) {
                typing(cx, s, t!("Khoá API", "API key"), true)
            } else {
                setting(
                    t!("Khoá API", "API key"),
                    t!("Lưu riêng theo địa chỉ trong Windows", "Saved by URL in Windows"),
                    row([
                        button(t!("Xoá", "Delete"), act(Do::Forget("chat", chat.address.clone()))),
                        button(t!("Nhập khoá", "Enter key"), act(Do::Edit(Some(slot)))),
                    ])
                    .gap(6.0),
                )
            });
        }
    }
    rows.push(note(
        t!("Khi gửi, nguồn AI nhận cả cuộc trò chuyện. Đổi cấu hình trò chuyện sẽ xoá cuộc hiện tại.", "Sending shares the full chat with the AI provider. Changing chat settings clears it."),
    ));
    out.push(group(t!("Hỏi AI", "Ask AI"), rows));
    let hooks = &cx.app.coding.hooks;
    if !hooks.is_empty() {
        let rows = hooks.iter().map(|h| {
            let name = super::cards::tool_name(h.tool);
            line(vec![tool_badge(h.tool, false), words(name, ""), onoff(cx, name, h.on, act(Do::Tool(h.tool, !h.on)))]).h(Len::Px(48.0))
        });
        out.push(group(t!("Báo khi agent xong hoặc chờ duyệt", "Agent done or needs approval"), rows.collect()));
    }
    let sites: Vec<_> =
        c.sites.server.iter().map(|x| (x.name.clone(), x.url.clone(), act(Do::RemoveSite(x.url.clone())))).collect();
    out.push(group(t!("Server cần theo dõi", "Servers to monitor"), list(cx, s, &sites, t!("Thêm server", "Add server"), t!("Tên rồi tới địa chỉ, ví dụ api https://…", "Name and URL, e.g. api https://…"), Slot::Site)));
    let mut rows = plain_list(cx, s, &c.quick_commands.commands, "quick_commands", "commands", t!("Thêm lệnh", "Add command"), t!("Tên = lệnh, ví dụ Chạy dev = wt -d {project} npm run dev", "Name = command, e.g. Dev = wt -d {project} npm run dev"));
    rows.push(note(t!("Lệnh hiện trong tiện ích Nút nhanh. {project} là thư mục của dự án đang mở.", "Commands appear in Quick actions. {project} is the open project folder.")));
    out.push(group(t!("Lệnh riêng", "Commands"), rows));
    out
}

// ---- Lịch và thời tiết ----

fn clock_options(cx: &Cx) -> N {
    use pilune_core::config::DateStyle;
    let c = &cx.app.config.clock;
    let style = |name, value, key| (name, c.date == value, choose("clock", "date", key));
    group(t!("Đồng hồ trên thanh", "Bar clock"), vec![
        toggle(cx, t!("Dùng 12 giờ", "12-hour"), t!("Hiện SA hoặc CH", "Show AM or PM"), c.twelve_hour, "clock", "twelve_hour"),
        toggle(cx, t!("Hiện giây", "Seconds"), "", c.seconds, "clock", "seconds"),
        toggle(cx, t!("Hiện thứ", "Weekday"), "", c.weekday, "clock", "weekday"),
        setting(t!("Cách viết ngày", "Date format"), "", segments(cx, t!("Ngày", "Date"), &[
            style(t!("26/12", "12/26"), DateStyle::Numeric, "numeric"), style(t!("26 thg 12", "Dec 26"), DateStyle::Text, "text"),
            style(t!("26/12/2026", "12/26/2026"), DateStyle::Year, "year"),
        ])),
        toggle(cx, t!("Hai dòng", "Two lines"), t!("Giờ ở trên, ngày ở dưới", "Time above date"), c.two_lines, "clock", "two_lines"),
    ])
}

fn clock(cx: &Cx, s: &Settings) -> Vec<N> {
    if s.mail.step != MailStep::List {
        return mail::wizard(cx, s);
    }
    let c = &cx.app.config;
    let calendars: Vec<_> = c
        .calendar
        .sources
        .iter()
        .map(|name| (name.clone(), t!("Địa chỉ đã lưu trong Windows", "URL saved in Windows").to_string(), act(Do::RemoveCalendar(name.clone()))))
        .collect();
    let week_start = |name, v: WeekStart, key| (name, c.calendar.week_start == v, choose("calendar", "week_start", key));
    let mut rows = vec![
        toggle(cx,t!("Chuông nhắc họp","Meeting chime"),"",c.calendar.chime,"calendar","chime"),
        setting(t!("Nhắc trước (phút)","First reminder (min)"),"",segments(cx,t!("Nhắc sớm","First reminder"),&[(t!("Tắt","Off"),0),("5",5),("10",10),("15",15)].map(|(name,n)|(name,c.calendar.early_reminder==n,put("calendar","early_reminder",Value::Int(n.into())))))),
        setting(t!("Nhắc lần hai (phút)","Second reminder (min)"),"",segments(cx,t!("Nhắc lần hai","Second reminder"),&[(t!("Tắt","Off"),0),("1",1),("2",2),("3",3)].map(|(name,n)|(name,c.calendar.final_reminder==n,put("calendar","final_reminder",Value::Int(n.into())))))),
        toggle(cx, t!("Ngày âm lịch", "Lunar date"), "", c.calendar.lunar, "calendar", "lunar"),
        setting(
            t!("Đầu tuần", "Week starts"),
            t!("Áp cho lịch tháng, dải tuần và biểu đồ bảy ngày", "For month, week and seven-day charts"),
            segments(
                cx,
                t!("Đầu tuần", "Week starts"),
                &[week_start(t!("Thứ Hai", "Monday"), WeekStart::Monday, "monday"), week_start(t!("Chủ nhật", "Sunday"), WeekStart::Sunday, "sunday")],
            ),
        ),
    ];
    rows.extend(list(cx, s, &calendars, t!("Nối thêm lịch", "Add calendar"), t!("Tên rồi tới địa chỉ, ví dụ Việc https://….ics", "Name and URL, e.g. Work https://….ics"), Slot::Calendar));
    let mut out = vec![
        group(t!("Lịch", "Calendar"), rows),
        note(t!("Google Lịch: Cài đặt, chọn lịch, chép Địa chỉ bí mật ở định dạng iCal. Outlook: Cài đặt, Lịch dùng chung, Phát hành lịch, chép liên kết ICS.", "Google Calendar settings > calendar > copy secret iCal address. Outlook settings > Shared calendars > Publish > copy ICS link.")),
        blank(Len::Px(1.0), 20.0),
        clock_options(cx),
        mail::accounts(cx, s),
        note(mail::privacy_note()),
        blank(Len::Px(1.0), 20.0),
        group(t!("Thời tiết", "Weather"), weather_rows(cx, s)),
    ];
    advanced(s, &mut out, || vec![
        group("", vec![
            editable(cx, s, t!("Mẫu ngày riêng", "Custom date"), &c.clock.pattern, "%a %d/%m/%Y", Slot::Text("clock".into(), "pattern".into())),
            setting(t!("Gói đăng ký", "Subscriptions"), t!("Quản lý kỳ thanh toán và nhắc hạn", "Manage renewals and reminders"),
                button(t!("Mở", "Open"), Action::Open(pilune_core::widget::place("subscriptions")))),
        ]),
        group(t!("Giờ thế giới", "World clock"), world_rows(cx, s)),
        group(t!("Nguồn tin", "Feeds"), plain_list(cx, s, &c.news.sources, "news", "sources", t!("Thêm trang", "Add feed"), t!("Dán liên kết RSS hoặc Atom, ví dụ https://hnrss.org/frontpage", "Paste an RSS or Atom link, e.g. https://hnrss.org/frontpage"))),
    ]);
    out
}

/// Các thành phố đã chọn, và khi đang thêm thì danh sách nơi khớp với chữ đang gõ, bấm là thêm.
fn world_rows(cx: &Cx, s: &Settings) -> Vec<N> {
    let chosen = &cx.app.config.world_clock.places;
    let items: Vec<_> = chosen
        .iter()
        .map(|name| {
            let sub = match city_now(cx.app, name) {
                Some(((h, m), about)) => format!("{h:02}:{m:02} · {about}"),
                None => t!("Không rõ múi giờ, bỏ đi rồi chọn lại", "Unknown zone. Remove and reselect").into(),
            };
            (name.clone(), sub, act(Do::Remove("world_clock".into(), "places".into(), name.clone())))
        })
        .collect();
    let mut rows = list(cx, s, &items, t!("Thêm thành phố", "Add city"), t!("Tên thành phố hoặc nước, ví dụ Paris, Đức", "City or country, e.g. Paris, Germany"), Slot::Zone);
    if s.editing != Some(Slot::Zone) {
        return rows;
    }
    let mut pick: Vec<N> = rows.pop().into_iter().collect();
    let hits = zones::search(&s.text, chosen);
    if hits.is_empty() {
        pick.push(note(t!("Chưa có nơi này. Thử một thành phố lớn cùng múi giờ, hoặc tên nước.", "Not found. Try a large city in the same zone or a country.")).pad(15.0, 2.0, 15.0, 10.0));
    }
    pick.extend(hits.into_iter().map(|city| {
        let ((h, m), about) = city_now(cx.app, city.name).unwrap_or_default();
        let time = col([text(format!("{h:02}:{m:02}"), 14.0, 600), ellipsis(about, 13.0, 500).color(MUTED)]).align(Align::End);
        line(vec![words(zones::display_name(city.name), city.place), time])
            .h(Len::Px(52.0))
            .radius(10.0)
            .hover(HOVER)
            .button(tf!("Thêm {}", "Add {}", zones::display_name(city.name)), act(Do::Typed(city.name.into())))
    }));
    rows.push(col(pick).key(Key::of("zone-pick"), Motion::Slide));
    rows
}

// ---- Dọn RAM ----

fn memory(cx: &Cx, s: &Settings) -> Vec<N> {
    let c = &cx.app.config.ram;
    let zones = super::cards::zones().map(|(z, name, about)| {
        setting(name, about, onoff(cx, name, c.zones.contains(&(z as u8)), Action::ZoneToggle(z)))
    });
    let sweep = &cx.app.config.cleanup;
    let days = [("30", 30), ("60", 60), ("90", 90)].map(|(label, n)| {
        (label, sweep.project_days == n, put("cleanup", "project_days", Value::Int(n.into())))
    });
    let mut out = vec![
        link(Tab::Sort),
        blank(Len::Px(1.), 16.),
        group(
            t!("Dọn máy", "Clean up PC"),
            vec![
                setting(t!("Quét file rác", "Scan junk"), t!("Cache, file tạm, thư mục build cũ", "Cache, temp files, old builds"), button(t!("Mở Dọn máy", "Clean up PC"), pilune_core::sweep::open())),
                setting(t!("Dự án coi là lâu không đụng", "Inactive projects"), t!("Số ngày không có thay đổi nào trong git", "Days without Git changes"), segments(cx, t!("Ngày", "Date"), &days)),
            ],
        ),
        group(
            t!("Không dọn các thư mục này", "Exclude these folders"),
            plain_list(cx, s, &sweep.ignored, "cleanup", "ignored", t!("Thêm thư mục", "Add folder"), t!("Đường dẫn đầy đủ", "Full path")),
        ),
        group(
            t!("Dọn RAM", "Free up RAM"),
            vec![
                setting(t!("Tự dọn khi RAM vượt 90%", "Auto-clean above 90% RAM"), t!("Luôn bỏ qua hai vùng dễ làm khựng máy", "Always skip areas that may cause lag"), onoff(cx, t!("Tự dọn", "Auto-clean"), c.auto, Action::AutoClean(!c.auto))),
                admin_switch(cx),
                toggle(
                    cx,
                    t!("Cho phần Windows đã thay nằm im", "Pause replaced Windows tools"),
                    t!("Đặt chế độ tiết kiệm cho Start, Tìm kiếm và Widgets khi Pilune đang ẩn taskbar", "Use efficiency mode for Start, Search and Widgets while the taskbar is hidden"),
                    c.quiet_windows,
                    "ram",
                    "quiet_windows",
                ),
            ],
        ),
    ];
    advanced(s, &mut out, || vec![
        group(t!("Vùng dọn", "Areas"), zones.into()),
        group(
            t!("Không đụng tới các app này", "Exclude these apps"),
            plain_list(cx, s, &c.excluded, "ram", "excluded", t!("Thêm app", "Add app"), t!("Tên file exe, ví dụ obs64.exe", "File name, e.g. obs64.exe")),
        ),
    ]);
    out
}

// ---- Riêng tư ----

fn privacy(cx: &Cx) -> Vec<N> {
    let c = &cx.app.config;
    let mut rows: Vec<(String, String)> = vec![];
    let mut add = |on: bool, name: &str, what: &str| {
        if on {
            rows.push((name.into(), what.into()));
        }
    };
    add(
        c.chat.enabled,
        t!("Trò chuyện", "Chat"),
        t!("Gửi hội thoại tới nguồn đã chọn khi bạn bấm Gửi", "Send the chat to your provider on Send"),
    );
    add(
        true,
        t!("Hạn mức AI", "AI usage"),
        t!("Do chính Claude Code, Codex, Antigravity hoặc T3 Code hỏi hãng của nó", "Claude Code, Codex, Antigravity or T3 Code queries its provider"),
    );
    add(c.music.lyrics, t!("Lời bài hát", "Lyrics"), t!("lrclib.net: tên bài, ca sĩ và độ dài", "lrclib.net receives title, artist and length"));
    add(
        c.music.motion_cover,
        t!("Bìa album động", "Animated art"),
        t!("itunes.apple.com, music.apple.com: gửi tên ca sĩ, album và bài hát khi có album mới", "itunes.apple.com and music.apple.com get artist, album and song on album change"),
    );
    add(!c.sites.server.is_empty(), t!("Theo dõi server", "Monitor servers"), t!("Các địa chỉ bạn thêm, mỗi phút một lần", "Your URLs every minute"));
    add(!c.calendar.sources.is_empty(), t!("Lịch", "Calendar"), t!("Địa chỉ của từng lịch, 15 phút một lần", "Each calendar URL every 15 min"));
    let mut mail_hosts: Vec<String> = c
        .mail
        .accounts
        .iter()
        .filter_map(|e| match pilune_core::widget::mail::parse_box(e) {
            pilune_core::widget::mail::ParseBox::Ok(spec) => Some(match spec.host.as_str() {
                pilune_core::widget::mail::GOOGLE => "gmail.googleapis.com".into(),
                pilune_core::widget::mail::MICROSOFT => "graph.microsoft.com".into(),
                host if host.contains(':') => host.into(),
                host => format!("{host}:993"),
            }),
            _ => None,
        })
        .collect();
    mail_hosts.sort();
    mail_hosts.dedup();
    add(
        cx.app.side_of("mail").is_some() && !mail_hosts.is_empty(),
        t!("Thư", "Mail"),
        &tf!("{}, 5 phút một lần", "{} every 5 min", mail_hosts.join(", ")),
    );
    add(
        c.updates.auto && cx.app.update != Update::NotInstalled,
        t!("Tự cập nhật", "Automatic updates"),
        t!("github.com, mỗi ngày một lần, không gửi gì về bạn", "github.com once a day, nothing about you is sent"),
    );
    for id in cx.app.on_bar() {
        if let Some(i) = find(id).filter(|i| !i.net.is_empty()) {
            let off = i.id == "github" && !c.github.enabled || i.id == "calendar" || i.id == "server" || i.id == "mail";
            add(!off, i.name, i.net);
        }
        if let Some(p) = cx.app.widgets.plugins.iter().find(|p| p.id == id) {
            add(true, &p.name, &reach(p));
        }
    }
    vec![
        blank(Len::Px(1.), 16.),
        group(t!("Đặt lại từ đầu","Reset settings"),if let Some(keys)=cx.app.settings.as_ref().and_then(|s|s.reset){
            vec![
                note(t!("Pilune sẽ sao lưu cấu hình rồi đặt lại giao diện, phím tắt, bố cục và kết nối. Ghi chú, lịch sử, kịch bản và ảnh vẫn còn.","Pilune will back up settings and reset appearance, shortcuts, layout and connections. Notes, history, scripts and images stay.")),
                setting(t!("Xoá cả khoá đăng nhập Pilune","Delete Pilune credentials too"),t!("Gồm khoá API và địa chỉ lịch. Không thể hoàn tác.","Includes API keys and calendar URLs. This cannot be undone."),onoff(cx,t!("Xoá khoá","Delete credentials"),keys,act(Do::Reset(Some(!keys))))),
                row([button(t!("Huỷ","Cancel"),act(Do::Reset(None))),button(t!("Xác nhận đặt lại","Confirm reset"),act(Do::ConfirmReset))]).gap(10.)
            ]
        }else{vec![button(t!("Đặt lại từ đầu","Reset settings"),act(Do::Reset(Some(false))))]}),
        note(cx.app.settings.as_ref().and_then(|s|s.io_note.as_ref()).map_or("",|(msg,_)|msg.as_str())),
        note(t!("Pilune không có thống kê sử dụng và không gửi gì về cho người làm ra nó. Dưới đây là mọi nơi đang được hỏi, theo đúng những gì bạn đang bật.", "Pilune collects no usage statistics and sends nothing to its developers. These are all destinations for your current settings.")),
        blank(Len::Px(1.0), 14.0),
        group(t!("Đang gửi ra mạng", "Network activity"), rows.iter().map(|(a, b)| line(vec![words(a, b)]).h(Len::Px(52.0))).collect()),
        group(
            t!("Dữ liệu lưu trên máy", "Local data"),
            vec![setting(
                t!("Bộ nhớ đệm bìa động", "Animated art cache"),
                t!("Lưu tối đa 200 MB tại máy này, nhớ album không có bìa động trong 7 ngày", "Store up to 200 MB locally. Remember missing artwork for 7 days"),
                button(t!("Xoá bộ nhớ đệm", "Clear cache"), act(Do::ClearArtworkCache)),
            )],
        ),
        group(
            t!("Lịch sử tác vụ", "Task history"),
            vec![
                setting(
                    t!("Ghi lịch sử tác vụ", "Record task history"),
                    t!("Chỉ lưu tên app và số liệu CPU, RAM, ổ đĩa, GPU mỗi phút trên máy này (tối đa 30 ngày)", "App names and CPU, RAM, disk and GPU stats per minute, local for up to 30 days"),
                    onoff(
                        cx,
                        t!("Ghi lịch sử tác vụ", "Record task history"),
                        c.task_manager.history,
                        put("task_manager", "history", Value::Bool(!c.task_manager.history)),
                    ),
                ),
                setting(
                    t!("Xoá lịch sử tác vụ", "Clear task history"),
                    t!("Xoá toàn bộ dữ liệu lịch sử đã ghi trên máy này", "Delete all task history on this PC"),
                    button(t!("Xoá lịch sử", "Clear history"), Action::TaskMgr(pilune_core::taskmgr::Do::ClearHistory)),
                ),
            ],
        ),
        note(pilune_core::widget::mail::read_only_note()),
        note(t!("Thông báo, mã đăng nhập, kho tạm, tiêu đề thư và những gì gõ vào Đồ nghề chỉ nằm trong RAM. Khoá API, địa chỉ lịch và mật khẩu ứng dụng thư nằm trong Credential Manager của Windows.", "Notifications, sign-in codes, clipboard, mail subjects and Tools input stay in RAM. Windows Credential Manager stores API keys, calendar URLs and mail app passwords.")),
    ]
}

// ---- Giới thiệu ----

fn update_row(app: &pilune_core::app::App) -> N {
    let right = match &app.update {
        Update::Ready(_) => button(t!("Cập nhật ngay", "Update now"), Action::InstallUpdate),
        Update::NotInstalled => blank(Len::Px(1.0), 1.0),
        state if state.busy() => blank(Len::Px(1.0), 1.0),
        _ => button(t!("Tìm bản mới", "Check for updates"), Action::CheckUpdate),
    };
    setting(t!("Bản mới", "Updates"), &app.update.text(), right)
}

/// Token Claude Code đã dùng hôm nay trên máy này.
fn token_group(cx: &Cx) -> N {
    let count = |n: u64| text(super::cards::token_count(n), 14.0, 600);
    let rows = match cx.app.coding.tokens {
        Some(t) => {
            let title = super::cards::token_heading(&cx.app.clock, t.from);
            vec![
                setting(&title, t!("Đã dùng", "Used"), count(t.used)),
                setting(t!("Đọc từ bộ đệm", "Cached"), "", count(t.cached)),
            ]
        }
        None => vec![setting(
            t!("Token Claude hôm nay", "Claude tokens today"),
            t!("Chưa có dữ liệu. Chỉ đếm Claude Code chạy trên máy này", "No data yet. Only Claude Code on this PC is counted"),
            blank(Len::Px(1.0), 1.0),
        )],
    };
    group("", rows)
}

fn about(cx: &Cx, s: &Settings) -> Vec<N> {
    let app = cx.app;
    let mut transfer = vec![
        setting(
            t!("Xuất cấu hình", "Export settings"),
            t!("Lưu ra file .pilune, tự bỏ địa chỉ thư, đường dẫn riêng và không kèm khoá bí mật", "Save a .pilune file without email addresses, private paths or secrets"),
            button(t!("Xuất cấu hình", "Export settings"), act(Do::ExportConfig)),
        ),
        setting(
            t!("Nhập cấu hình", "Import settings"),
            t!("Kiểm tra trước, giữ bản cũ thành config.before-import.toml và áp dụng ngay", "Validate, back up to config.before-import.toml and apply immediately"),
            button(t!("Nhập cấu hình", "Import settings"), act(Do::ImportConfig)),
        ),
    ];
    if let Some((msg, is_err)) = &s.io_note {
        transfer.push(
            Node::new(Kind::Text(msg.clone(), TextStyle { lines: 5, line: 1.4, ..TextStyle::new(13.0, 500) }))
                .color(if *is_err { WARN } else { MUTED })
                .w(Len::Px(W - 30.0))
                .pad(15.0, 4.0, 15.0, 8.0),
        );
    }
    vec![
        group(
            "",
            vec![
                line(vec![words("Pilune", &tf!("Bản {}", "Version {}", env!("CARGO_PKG_VERSION"))), button(t!("Mã nguồn mở đã dùng", "Open source credits"), Action::OpenLicenses)]).h(Len::Px(58.0)),
                setting(
                    t!("Báo lỗi", "Bug report"),
                    s.diagnostics_note.unwrap_or(t!("Thông tin máy và mã lỗi. Không tự gửi.", "System details and error codes. Nothing is sent.")),
                    button(t!("Chép thông tin báo lỗi", "Copy bug report details"), act(Do::CopyDiagnostics)),
                ),
                update_row(app),
                toggle(cx, t!("Tự cập nhật", "Update automatically"), t!("Mỗi ngày hỏi GitHub một lần", "Asks GitHub once a day"), app.config.updates.auto, "updates", "auto"),
                setting(t!("Chạy cùng Windows", "Start with Windows"), t!("Mở ngay khi bạn đăng nhập", "Opens as soon as you sign in"), onoff(cx, t!("Chạy cùng Windows", "Start with Windows"), app.autostart, Action::Autostart(!app.autostart))),
                setting(
                    t!("Taskbar của Windows", "Windows taskbar"),
                    if app.taskbar_shown { t!("Đang hiện", "Visible") } else { t!("Đang ẩn, thoát Pilune thì tự hiện lại", "Hidden until Pilune exits") },
                    button(if app.taskbar_shown { t!("Ẩn đi", "Hide") } else { t!("Hiện lại", "Restore") }, Action::ShowTaskbar),
                ),
            ],
        ),
        token_group(cx),
        group(t!("Mang cấu hình sang máy khác", "Transfer settings"), transfer),
        group(
            "",
            vec![
                setting(t!("File cấu hình", "Config file"), t!("Mọi cài đặt ở đây đều nằm trong file này, sửa tay cũng được", "All settings live here. You can edit them manually"), button(t!("Mở", "Open"), Action::OpenConfig)),
                setting(t!("Thoát Pilune", "Exit Pilune"), t!("Taskbar của Windows trở lại ngay", "Restore Windows taskbar now"), button(t!("Thoát", "Exit"), Action::Quit)),
            ],
        ),
    ]
}

#[test]
fn diagnostics_button_requests_a_report_only_on_click() {
    use pilune_core::msg::{Effect, Msg};
    use pilune_ui::{Ink, layout, paint, save_png, sample_pic};
    fn count(node: &N) -> usize {
        let buttons = node.on.iter().filter(|(_, a)| *a == act(Do::CopyDiagnostics)).count();
        buttons + match &node.kind {
            Kind::Row(v) | Kind::Col(v) | Kind::Stack(v) => v.iter().map(count).sum(),
            _ => 0,
        }
    }
    let ink = Ink::new().unwrap();
    let mut app = pilune_core::sample::app(&|name| sample_pic(&ink, name));
    let requested = |e: &Effect| matches!(e, Effect::Settings(pilune_core::settings::Ask::CopyDiagnostics));
    assert!(!app.on(1, Msg::Do(0, act(Do::Open(Tab::About)))).iter().any(requested));
    let cx = Cx::new(&app, 0, &ink);
    let page = settings(&cx, app.settings.as_ref().unwrap());
    assert_eq!(count(&page), 1);
    if let Some(path) = std::env::var_os("PILUNE_DIAGNOSTICS_PNG") {
        let (w, h) = window_size(&cx);
        let laid = layout(&ink, &page, w, h);
        save_png(&paint(&ink, &page, &laid, 1.), std::path::Path::new(&path)).unwrap();
    }
    assert!(app.on(2, Msg::Do(0, act(Do::CopyDiagnostics))).iter().any(requested));
}

#[test]
fn monitor_choices_follow_device_and_hide_for_one_screen() {
    use pilune_core::{sample, data::MonitorInfo};
    use pilune_ui::{Ink, layout, paint, save_png, sample_pic};
    let ink = Ink::new().unwrap();
    let mut app = sample::app(&|name| sample_pic(&ink, name));
    app.monitor_keys = vec!["ma".into(), "mb".into(), "mc".into()];
    app.config.bar.hidden_screens = vec!["mb".into()];
    assert!(!app.bar_enabled(1));
    app.monitor_keys.swap(1, 2);
    assert!(!app.bar_enabled(2));
    assert!(app.bar_enabled(1));
    app.config.bar.hidden_screens.clear();
    app.monitors.clear();
    for (i, (x, y, w, h)) in [(0,0,1920,1080),(-1280,0,1280,1024),(400,-900,1600,900)].into_iter().enumerate() {
        app.monitors.push(MonitorInfo { rect: Rect { x,y,w,h }, scale: 1., hz: 60 });
        let cx = Cx::new(&app, 0, &ink);
        let s = Settings { display: i, tab: Tab::Look, ..Default::default() };
        let options = monitor_options(&cx, &s);
        assert_eq!(options.is_some(), i != 0);
        let node = options.unwrap_or_else(|| super::settings::settings(&cx, &s)).bg(cx.theme().deep);
        let laid = layout(&ink, &node, 900., 900.);
        if let Some(dir) = std::env::var_os("PILUNE_31") {
            let path = std::path::Path::new(&dir).join(format!("31c-screen-{}.png", i+1));
            save_png(&paint(&ink, &node, &laid, 1.), &path).unwrap();
        }
    }
}

#[test]
fn style_slider_and_search_at_both_edges() {
    use pilune_core::config::Edge;
    use pilune_ui::{Ink, layout, paint, save_png, sample_pic};
    let ink = Ink::new().unwrap();
    let mut app = pilune_core::sample::app(&|name| sample_pic(&ink, name));
    app.config.start.search_engines.push("vd Ví dụ https://example.org/?q={}".into());
    app.config.bar.gap = 18;
    app.config.bar.shadow = 35;
    for (edge, label) in [(Edge::Top, "top"), (Edge::Bottom, "bottom")] {
        app.config.bar.position = edge;
        let cx = Cx::new(&app, 0, &ink);
        let sliders = group("Kích thước và tự ẩn", vec![style_slider(&cx, true), style_slider(&cx, false)]);
        let node = col([search_engines(&cx, &Settings::default()), sliders]).gap(12.).bg(cx.theme().deep);
        let laid = layout(&ink, &node, W, 900.);
        assert!(laid.rect.h > 450.);
        if let Some(dir) = std::env::var_os("PILUNE_31") {
            for pct in [100, 150] {
                let path = std::path::Path::new(&dir).join(format!("08-09-{label}-{pct}.png"));
                save_png(&paint(&ink, &node, &laid, pct as f32 / 100.), &path).unwrap();
            }
        }
    }
}

#[test]
fn terminal_pictures() {
    use pilune_ui::{Ink, layout, paint, save_png, sample_pic};
    let Some(dir) = std::env::var_os("PILUNE_OUT") else { return };
    // Đổi ngôn ngữ trong tiến trình thử riêng để không ảnh hưởng bài khác.
    if std::env::var_os("PILUNE_TERM_PICTURES").is_none() {
        assert!(std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "view::settings::terminal_pictures"])
            .env("PILUNE_TERM_PICTURES", "1").status().unwrap().success());
        return;
    }
    let ink = Ink::new().unwrap();
    let mut app = pilune_core::sample::app(&|name| sample_pic(&ink, name));
    app.terminal_shells = Some(vec!["git-bash".into(), "wsl".into()]);
    for en in [false, true] {
        pilune_core::lang::set_english(en);
        let cx = Cx::new(&app, 0, &ink);
        let node = terminal(&cx, &Settings::default()).pad(20., 16., 20., 0.).bg(cx.theme().deep).color(WHITE);
        let laid = layout(&ink, &node, W + 40., 900.);
        let lang = if en { "en" } else { "vi" };
        save_png(&paint(&ink, &node, &laid, 1.), &std::path::Path::new(&dir).join(format!("settings-{lang}.png"))).unwrap();
        // Cuộn khung nội dung đến nhóm Terminal, giữ nguyên đầu trang và thanh bên.
        fn shift(node: &mut pilune_ui::Laid, dy: f32) {
            node.rect.y += dy;
            for child in &mut node.kids {
                shift(child, dy);
            }
        }
        let page = settings(&cx, &Settings { tab: Tab::Start, ..Default::default() });
        let (w, h) = window_size(&cx);
        let mut layout = layout(&ink, &page, w, h);
        let body = &mut layout.kids[1].kids[1];
        let dy = body.rect.y + 12. - body.kids[0].rect.y;
        for group in &mut body.kids {
            shift(group, dy);
        }
        let path = std::path::Path::new(&dir).join(format!("page-{lang}.png"));
        save_png(&paint(&ink, &page, &layout, 1.), &path).unwrap();
        super::term::tests::prompts_and_admin();
    }
}

#[test]
#[ignore = "Xuất ảnh từ dữ liệu mẫu"]
fn focus_pictures() {
    use pilune_core::{
        focus::{Record, day},
        msg::{Msg, Page},
    };
    use pilune_ui::{Ink, layout, paint, sample_pic, save_png};
    let dir = std::path::PathBuf::from(std::env::var_os("PILUNE_OUT").unwrap());
    std::fs::create_dir_all(&dir).unwrap();
    let ink = Ink::new().unwrap();
    for en in [false, true] {
        pilune_core::lang::set_english(en);
        let mut app = pilune_core::sample::app(&|name| sample_pic(&ink, name));
        app.saved.timer = None;
        let today = day(&app.clock);
        let f = app.saved.focus.get_or_insert_default();
        f.sites.push("example.org".into());
        f.breaks = true;
        for (i, m) in [50, 25, 65, 0, 30, 90, 45].into_iter().enumerate() {
            f.history.push(Record {
                start: 0,
                day: today - 6 + i as i64,
                seconds: m * 60,
                task: None,
                completed: true,
            });
        }
        let draw = |node: N, name: &str| {
            let l = layout(&ink, &node, 920., 1000.);
            let lang = if en { "en" } else { "vi" };
            save_png(&paint(&ink, &node, &l, 1.), &dir.join(format!("{name}-{lang}.png"))).unwrap();
        };
        let cx = Cx::new(&app, 0, &ink);
        draw(super::panel::panel(&cx, Page::Focus), "focus");
        draw(super::panel::panel(&cx, Page::Todos), "todos");
        if !en {
            for (page, name) in [(Page::Todos, "board-tasks"), (Page::Focus, "board-focus")] {
                let node = col([super::panel::panel(&cx, page)]).pad(24., 10., 24., 10.);
                let l = layout(&ink, &node, 486., 1000.);
                save_png(&paint(&ink, &node, &l, 1.), &dir.join(format!("{name}-focus.png"))).unwrap();
            }
        }
        draw(
            focus_rules(&cx, &Settings::default())
                .pad(20., 16., 20., 16.)
                .bg(cx.theme().deep)
                .color(WHITE),
            "rules",
        );
        let id = app.saved.todos[0].id;
        app.on(app.now, Msg::Do(0, Action::FocusTodo(id)));
        let cx = Cx::new(&app, 0, &ink);
        draw(super::panel::panel(&cx, Page::Focus), "running");
        draw(super::pill::pill_body(&cx), "pill");
        let session = app.focus.as_ref().unwrap();
        let probe = pilune_core::focus::Probe {
            window: 17,
            request: session.request,
            session: session.at,
        };
        app.on(
            app.now,
            Msg::Event(pilune_core::msg::Event::FocusBlocked(probe, "example.org".into())),
        );
        draw(super::pill::pill_body(&Cx::new(&app, 0, &ink)), "blocked");
        app.on(app.now + 1_500_000, Msg::Event(pilune_core::msg::Event::Wake));
        draw(super::pill::pill_body(&Cx::new(&app, 0, &ink)), "done");
    }
}
