//! Bảng chính bung ra từ viên pill và các trang con.

use pilune_core::{t, tf};
use pilune_core::color::{BAD, BLACK, Color, MUTED, TILE, WHITE};
use pilune_core::data::{
    Agent, AgentState, Media, MediaKey, Notice, Quota, QuotaKind, QuotaState, QuotaWindow,
    Rect, ShelfItem, Timer, TimerKind, Todo, Tool,
};
use pilune_core::fmt;
use pilune_core::layout::{Cell, Do, Grid, Layout, place};
use pilune_core::msg::{Action, Card, Page, Place};
use pilune_core::settings;
use pilune_core::widget::{self, WidgetId, days, intern, online, time};
use pilune_ui::node::{
    Align, Fill, Gesture, Key, Kind, Len, Motion, Node, Shape, TextStyle, col, icon, pic, row, shape,
    space, stack, surface, text,
};

use super::{Cx, coding, ellipsis, single_line, tool_badge, tool_logo};

pub const PANEL_W: f32 = 438.0;
/// Trang lời đầy đủ, gồm cả hàng chấm trang.
const LYRICS_H: f32 = 548.0;
pub const PANEL_RAD: f32 = 30.0;
pub(super) const HOME_HEADER_H: f32 = 74.0;
const SUB_HEADER_H: f32 = 62.0;
pub(super) const TILE_H: f32 = 69.0;
const SCREEN_MARGIN_H: f32 = 56.0;

/// Dựng bảng chính rộng 438 px cho trang `page`.
pub fn panel(cx: &Cx, page: Page) -> Node<Action> {
    let max_h = max_panel_h(cx);
    let content = match page {
        Page::Image => {
            use pilune_core::snap::Preset::*;
            let rows=[(Send,t!("Nhẹ để gửi · JPEG 1280","Share · JPEG 1280")),(Large,t!("Rộng 1920","Width 1920")),(Small,t!("Rộng 1280","Width 1280")),(Jpeg,t!("Đổi sang JPEG","Convert to JPEG")),(Png,t!("Đổi sang PNG","Convert to PNG"))]
                .into_iter().map(|(p,label)|row([icon("f-image",17.),text(label,14.,500)]).gap(10.).h(Len::Px(40.)).pad(10.,0.,10.,0.).radius(10.).hover(WHITE.alpha(0.1)).button(label,Action::Resize(p))).collect();
            sub_page("resize",sub_header(t!("Thu nhỏ ảnh","Resize image"),None),rows,4.,max_h)
        }
        Page::Lyrics => super::lyrics(cx, PANEL_W, max_h),
        Page::Home => page_home(cx, max_h),
        Page::Agents => page_agents(cx, max_h),
        Page::Quota => page_quota(cx, max_h),
        Page::Timer => page_timer(cx, TimerKind::Timer, max_h),
        Page::Focus => page_timer(cx, TimerKind::Focus, max_h),
        Page::Todos => page_todos(cx, max_h),
        Page::Notices => page_notices(cx, max_h),
        Page::Reply(id) => reply(cx,id,max_h),
        Page::Project => coding::project(cx, max_h),
        Page::Ports => coding::ports(cx, max_h),
        Page::Sites => coding::sites(cx, max_h),
        Page::Sweep => sweep(cx,max_h),
        Page::Clips => coding::clips(cx, max_h),
        Page::Code => coding::code(cx, max_h),
        Page::Hooks => coding::hooks(cx, max_h),
        Page::Shelf => page_shelf(cx, max_h),
        Page::Layouts => page_layouts(cx, max_h),
        Page::Sort => super::sort::page_sort(cx, max_h),
    };
    wrap_panel(cx, page, content, max_h)
}

fn max_panel_h(cx: &Cx) -> f32 {
    let logical_h = cx
        .app
        .monitors
        .get(cx.monitor)
        .map(|m| {
            let scale = if m.scale > 0.0 && m.scale.is_finite() { m.scale } else { 1.0 };
            (m.rect.h as f32 / scale).max(0.0)
        })
        .unwrap_or(1080.0);
    // Thanh nằm ở mép kia thì bảng dừng lại trước khi chạm nó.
    let margin = if cx.apart() { SCREEN_MARGIN_H + 48.0 } else { SCREEN_MARGIN_H };
    (logical_h - margin).clamp(160.0, logical_h.max(160.0))
}

fn page_slug(page: Page) -> &'static str {
    match page {
        Page::Image => "resize",
        Page::Lyrics => "lyrics",
        Page::Home => "home",
        Page::Agents => "agents",
        Page::Quota => "quota",
        Page::Timer => "timer",
        Page::Focus => "focus",
        Page::Todos => "todos",
        Page::Notices => "notices",
        Page::Reply(_) => "reply",
        Page::Project => "project",
        Page::Ports => "ports",
        Page::Sites => "sites",
        Page::Sweep => "sweep",
        Page::Clips => "clips",
        Page::Code => "code",
        Page::Hooks => "hooks",
        Page::Shelf => "shelf",
        Page::Layouts => "layouts",
        Page::Sort => "sort",
    }
}

/// Lớp nền, hình nền mờ (`backdrop`) và lớp phủ tối của bảng chính, dùng chung cho bảng thật và pill giả lập.
pub(super) fn panel_layers(cx: &Cx, scale: f32) -> Vec<Node<Action>> {
    let notch = cx.notch();
    let theme = cx.theme();
    let mut layers = Vec::with_capacity(3);
    let base = Node::new(Kind::Space).w(Len::Fill(1.0)).h(Len::Fill(1.0));
    layers.push(if notch {
        base.bg(theme.surface.notch)
    } else {
        base.fill(Fill::Down(vec![(0.0, theme.top), (210.0 * scale, theme.surface.bottom)]))
    });

    if theme.surface.panel_backdrop
        && let Some(bg) = &theme.backdrop
    {
        layers.push(
            Node::new(Kind::Space)
                .w(Len::Fill(1.0))
                .h(Len::Fill(1.0))
                .fill(Fill::Pic(bg.clone())),
        );
        let scrim_col = if theme.surface.rich_scrim { theme.deep } else { BLACK };
        let scrim = if notch {
            // Phía dính mép phải đen hẳn để liền với viền máy.
            let (top, bottom) = if cx.below() { (0.62, 1.0) } else { (1.0, 0.94) };
            Fill::Fade(vec![
                (0.0, scrim_col.alpha(top)),
                (0.24, scrim_col.alpha(0.25)),
                (0.55, scrim_col.alpha(0.20)),
                (1.0, scrim_col.alpha(bottom)),
            ])
        } else {
            Fill::Fade(vec![
                (0.0, scrim_col.alpha(0.62)),
                (0.22, scrim_col.alpha(0.18)),
                (0.55, scrim_col.alpha(0.20)),
                (1.0, scrim_col.alpha(0.94)),
            ])
        };
        layers.push(
            Node::new(Kind::Space)
                .w(Len::Fill(1.0))
                .h(Len::Fill(1.0))
                .fill(scrim),
        );
    }
    layers
}

/// Bọc phần ruột bảng bằng nền, góc bo và mũ phẳng phía dính mép (nếu dáng Notch).
pub(super) fn panel_shell(
    cx: &Cx,
    content: Node<Action>,
    w: f32,
    max_h: f32,
    scale: f32,
    draw_bg: bool,
) -> Node<Action> {
    panel_shell_with(cx, content, None, w, max_h, scale, draw_bg)
}

fn panel_shell_with(
    cx: &Cx,
    content: Node<Action>,
    extra_bg: Option<Node<Action>>,
    w: f32,
    max_h: f32,
    scale: f32,
    draw_bg: bool,
) -> Node<Action> {
    let rad = PANEL_RAD * scale;
    let mut layers = if draw_bg { panel_layers(cx, scale) } else { Vec::with_capacity(2) };
    if let Some(bg) = extra_bg {
        layers.push(bg);
    }
    layers.push(content);
    let rounded = stack(layers).w(Len::Px(w)).max_h(max_h).radius(rad);
    if cx.notch() {
        // Nền vuông phía dính mép, hai góc còn lại bo theo bán kính bảng.
        let cap = Node::new(Kind::Space).w(Len::Fill(1.0)).h(Len::Px(rad)).bg(cx.theme().surface.notch);
        let edge = if cx.below() { Align::End } else { Align::Start };
        let cap = row([cap]).w(Len::Fill(1.0)).h(Len::Fill(1.0)).align(edge);
        stack([cap, rounded]).w(Len::Px(w)).max_h(max_h)
    } else {
        rounded
    }
}

fn full_art(cx: &Cx) -> bool {
    (cx.app.lyrics_open() || cx.app.page_index() == 0 || cx.app.tile_page("music") == Some(cx.app.page_index()))
        && cx.app.config.music.album_background == pilune_core::config::AlbumBackground::WholePanel
        && (cx.app.current_cover().is_some() || cx.art.is_some())
}

/// Độ đậm lớp phủ ở đầu, giữa và cuối bảng. Bìa tối thì phủ nhẹ để thấy ảnh, bìa sáng thì đủ đậm để chữ trắng luôn đọc
/// được: chỗ sáng nhất của mỗi đoạn sau khi phủ không quá `LIMIT`.
fn cover_scrim(pic: &pilune_core::data::Pic) -> [f32; 3] {
    const LIMIT: f32 = 92.0;
    let b = &pic.0;
    let rows = (b.h as usize).max(1);
    let band = |from: usize, to: usize, least: f32| {
        let mut count = [0u32; 256];
        let row = b.w as usize * 4;
        let px = b.px.get(rows * from / 10 * row..rows * to / 10 * row).unwrap_or_default();
        for p in px.as_chunks::<4>().0 {
            count[((u32::from(p[2]) * 54 + u32::from(p[1]) * 183 + u32::from(p[0]) * 19) >> 8) as usize] += 1;
        }
        // Bỏ qua 2% sáng nhất: vài đốm nhỏ không làm khó đọc cả dòng chữ.
        let mut left = (px.len() / 4 / 50) as u32;
        let brightest = (0..256).rev().find(|&v| {
            let over = count[v] > left;
            left = left.saturating_sub(count[v]);
            over
        });
        (1.0 - LIMIT / brightest.unwrap_or(0).max(1) as f32).max(least)
    };
    [band(0, 4, 0.26), band(3, 7, 0.40), band(6, 10, 0.58)]
}

/// Lớp phủ trang lời: thấy trọn bìa, chỉ tối thêm khi bìa sáng. Câu hát cỡ lớn và đậm nên cần ít tương phản hơn dòng
/// chữ nhỏ ở đầu trang. Bìa động có khung sáng hơn ảnh tĩnh nên mức tối thiểu cao hơn một chút.
fn lyric_scrim(cover: [f32; 3], moving: bool, h: f32) -> Vec<(f32, Color)> {
    let least = if moving { 0.26 } else { 0.18 };
    let top = cover[0].max(least + 0.10);
    // `cover` giữ chỗ sáng nhất dưới 92; câu hát cần dưới 115 để chữ trắng đạt 4,5:1.
    let verse = (1. - (1. - cover[1].max(cover[2])) * 115. / 92.).max(least);
    vec![(0., BLACK.alpha(top)), (130. / h, BLACK.alpha(top)), (190. / h, BLACK.alpha(verse)), (1., BLACK.alpha(verse))]
}

#[derive(Clone)]
struct CoverBackdrop {
    image: pilune_core::data::Pic,
    deep: Color,
    scrim: [f32; 3],
}

fn blurred_cover(pic: &pilune_core::data::Pic) -> CoverBackdrop {
    use pilune_core::data::Bitmap;
    use std::sync::{Arc, Weak};
    thread_local! {
        static LAST: std::cell::RefCell<Option<(Weak<Bitmap>, CoverBackdrop)>> = const { std::cell::RefCell::new(None) };
    }
    LAST.with_borrow_mut(|last| {
        if let Some((source, blurred)) = last && source.as_ptr() == Arc::as_ptr(&pic.0) {
            return blurred.clone();
        }
        // Ảnh nhỏ phóng to thì vỡ hạt nên làm mềm. Đủ nét thì dùng thẳng.
        let image = if pic.0.w.min(pic.0.h) < 300 { pilune_ui::surface::album_backdrop(pic) } else { pic.clone() };
        let blurred = CoverBackdrop {
            deep: pilune_core::color::theme(&pic.0, None).deep,
            scrim: cover_scrim(&image),
            image,
        };
        *last = Some((Arc::downgrade(&pic.0), blurred.clone()));
        blurred
    })
}

fn home_art_aura(cx: &Cx) -> Option<Node<Action>> {
    use pilune_core::config::AlbumBackground;
    let cover = cx.app.current_backdrop();
    if cx.app.config.music.album_background == AlbumBackground::Off {
        return None;
    }
    let full = full_art(cx);
    let fill = |n: Node<Action>| n.w(Len::Fill(1.0)).h(Len::Fill(1.0));
    if full {
        // Chỉ nền đặc theo chiều cao bảng. Khung ngoài cắt phần ảnh thừa ở dưới.
        let backdrop = cover.map(blurred_cover);
        let deep = backdrop.as_ref().map_or(cx.theme().deep, |b| b.deep);
        let mut layers = vec![fill(space()).bg(deep).key(Key::of("home-base"), Motion::Jump)];
        let h = if cx.art.is_some_and(|a| a.portrait) {
            PANEL_W * 4. / 3.
        } else if cx.app.lyrics_open() {
            // Trang lời không có ô nào ở dưới: bìa phủ hết bảng, cắt đều hai bên.
            LYRICS_H
        } else {
            PANEL_W
        };
        let mut scrim = [0.60, 0.68, 0.84];
        if let Some(bg) = backdrop {
            scrim = bg.scrim;
            let bg = bg.image;
            let key = Key::at("home-still", std::sync::Arc::as_ptr(&bg.0) as usize);
            // Mép bìa vuông vẫn phải tan vào nền khi video dọc đang mờ dần vào.
            // Cả hai nút vẽ một lần lên cùng mặt ảnh, không thêm lớp hay mặt nạ GPU.
            let whole = cx.app.lyrics_open();
            let mut still = vec![fill(space()).fill(Fill::Pic(bg))];
            if !whole {
                still.push(fill(space()).fill(Fill::Fade(vec![(0.82, deep.alpha(0.)), (0.98, deep)])));
            }
            let still = stack(still);
            let motion = if cx.app.animated_art_allowed() {
                Motion::Cover { playing: cx.art.is_none() && cx.app.media.as_ref().is_some_and(|m| m.playing) }
            } else {
                Motion::Slide
            };
            layers.push(still.size(PANEL_W, if whole { LYRICS_H } else { PANEL_W }).key(key, motion));
        }
        if let Some(art) = cx.art {
            layers.push(surface(art.clone(), PANEL_W, h).key(Key::at("home-video", art.id), Motion::Slide));
        }
        let stops = if cx.app.lyrics_open() {
            lyric_scrim(scrim, cx.art.is_some(), h)
        } else {
            let middle = if cx.art.is_some() { 0.46 } else { (scrim[1] - 0.12).max(0.28) };
            // Mốc 150 DIP nằm ngay dưới thanh tua. Tan hết trước mép cuối, kể cả khi trôi nhẹ.
            vec![
                (0., BLACK.alpha(scrim[0].max(if cx.art.is_some() { 0.60 } else { 0. }))),
                (150. / h, BLACK.alpha(scrim[0].max(scrim[1]).max(if cx.art.is_some() { 0.60 } else { 0. }))),
                (0.44, BLACK.alpha(middle)),
                (0.62, deep.alpha(scrim[2])),
                (0.97, deep),
                (1., deep),
            ]
        };
        layers.push(space().size(PANEL_W, h).fill(Fill::Fade(stops)).key(Key::of("home-scrim"), Motion::PageBackdrop));
        return Some(fill(stack(layers)));
    }
    // Chỉ bật quầng cố định đầu bảng khi ô Nhạc đứng đầu danh sách ô đang hiện.
    let first = cx.app.tiles().into_iter().find(|id| tile_span(cx, id).is_some());
    if !cx.app.lyrics_open() && first != Some("music") {
        return None;
    }
    const OVERFLOW: f32 = 32.0;
    let glow_top = (if cx.app.lyrics_open() { HOME_HEADER_H } else { home_header_h(cx) } - OVERFLOW).max(0.0);
    let glow_h = 71.0 + OVERFLOW * 2.0;
    // Bìa động và ảnh mờ khác loại lớp vẽ nên phải khác khoá, không thì lớp cũ bị giữ lại.
    let (bg, key) = if let Some(art) = cx.art {
        (surface(
            pilune_ui::Surface::backdrop(art.id, art.brush.clone()).with_preview(art.preview.clone()),
            PANEL_W,
            glow_h,
        ), Key::at("media-art-bg", art.id))
    } else {
        (space().fill(Fill::Pic(blurred_cover(cover?).image)).opacity(0.20), Key::of("media-art-still"))
    };
    let bg = bg.w(Len::Fill(1.0)).h(Len::Px(glow_h)).key(key, Motion::PageBackdrop);
    Some(
        col([Node::new(Kind::Space).size(1.0, glow_top), bg])
            .w(Len::Fill(1.0))
            .h(Len::Fill(1.0)),
    )
}

fn wrap_panel(cx: &Cx, page: Page, content: Node<Action>, max_h: f32) -> Node<Action> {
    let page_motion = if page == Page::Home {
        Motion::PageBack
    } else {
        Motion::PageForward
    };
    let page_node = content
        .w(Len::Px(PANEL_W))
        .key(Key::at("panel-page", page_slug(page)), page_motion);
    let aura = if matches!(page, Page::Home | Page::Lyrics) { home_art_aura(cx) } else { None };
    let root = panel_shell_with(cx, page_node, aura, PANEL_W, max_h, 1.0, !cx.glass())
        .key(Key::of("panel"), Motion::Slide);
    if page == Page::Clips && cx.app.coding.clip_ui.preview.is_some() {
        root.on_keys(|n| Some(Action::Clip(pilune_core::coding::ClipDo::Nav(n))))
    } else {
        root
    }
}

/// Tách từng chữ số có `TextStyle` riêng thành nút có khoá `Motion::Roll`.
fn digits_styled(prefix: &str, s: &str, style: TextStyle, color: Color) -> Node<Action> {
    let chars: Vec<char> = s.chars().collect();
    let len = chars.len();
    let nodes: Vec<Node<Action>> = chars
        .into_iter()
        .enumerate()
        .map(|(i, ch)| {
            let n = Node::new(Kind::Text(ch.to_string(), style)).color(color);
            if ch.is_ascii_digit() {
                // Đánh chỉ số từ phải sang trái để hàng đơn vị giữ khoá khi số tăng/giảm chữ số.
                n.key(Key::at(prefix, len - 1 - i), Motion::Roll)
            } else {
                n
            }
        })
        .collect();
    row(nodes).gap(0.0)
}

fn fmt_mmss(secs: u32) -> String {
    format!("{}:{:02}", secs / 60, secs % 60)
}

// ---- Trang chủ ----

pub(super) fn home_header_h(cx: &Cx) -> f32 {
    if cx.app.page_index() == 0 { HOME_HEADER_H } else { 54.0 }
}

pub(super) fn page_title(cx: &Cx, i: usize) -> String {
    let pill = &cx.app.config.pill;
    let p = i.checked_sub(1).and_then(|n| pill.pages.get(n));
    let name = p.map_or(&pill.name, |p| &p.name);
    if !name.trim().is_empty() {
        single_line(name)
    } else if p.is_some_and(|p| p.id == "lyrics") {
        t!("Lời bài hát", "Lyrics").into()
    } else if i == 0 {
        t!("Trang chính", "Home").into()
    } else {
        tf!("Trang {}", "Page {}", i + 1)
    }
}

fn page_home(cx: &Cx, max_h: f32) -> Node<Action> {
    let page = cx.app.page_index();
    let count = cx.app.config.pill.pages.len() + 1;
    let footer = if count > 1 { 38.0 } else { 0.0 };
    let lyrics = cx.app.extra_page().is_some_and(|p| p.id == "lyrics");
    let mut kids = if lyrics { vec![super::lyrics(cx, PANEL_W, max_h - footer)] } else {
        let body = home_grid(cx)
            .pad(18.0, 0.0, 18.0, if count > 1 { 3.0 } else { 14.0 })
            .max_h((max_h - home_header_h(cx) - footer).max(0.0))
            .scroll()
            .key(Key::at("home-scroll", page), Motion::Slide);
        vec![home_header(cx), body]
    };
    if count > 1 {
        let dots = (0..count).map(|i| {
            let active = page == i;
            let dot = space().size(if active { 18.0 } else { 6.0 }, 6.0).radius(3.0)
                .bg(WHITE.alpha(if active { 0.94 } else { 0.38 }));
            let name = page_title(cx, i);
            let n = i + 1;
            row([dot]).size(28.0, 28.0).center().radius(14.0).hover(WHITE.alpha(0.08))
                .button(tf!("{name}, trang {n} trên {count}", "{name}, page {n} of {count}"), Action::Settings(settings::Do::PillPage(i)))
        }).collect::<Vec<_>>();
        kids.push(row([space().grow(), row(dots), space().grow(), add_tile()])
            .pad(46.0, 0.0, 18.0, 7.0).h(Len::Px(footer)).align(Align::Center));
    }
    col(kids).w(Len::Px(PANEL_W))
}

fn add_tile() -> Node<Action> {
    row([icon("f-add", 16.0).color(MUTED)]).size(28.0, 28.0).center()
        .radius(14.0).hover(WHITE.alpha(0.10))
        .button(t!("Sắp xếp ô", "Arrange tiles"), Action::Settings(settings::Do::Tiles(None)))
}

fn home_weather(cx: &Cx) -> Node<Action> {
    let open = Action::Open(Place::Card(Card::Widget(intern("weather"))));
    let Some(w) = online::home_weather(cx.app) else {
        let city = cx.app.config.weather.place.trim();
        let sub = if cx.app.widgets.online.weather_err.is_some() {
            t!("Không đọc được thời tiết", "Weather unavailable")
        } else {
            t!("Đang đọc thời tiết…", "Loading weather…")
        };
        let info = col([
            ellipsis(city, 16.0, 600).color(WHITE),
            ellipsis(sub, 13.0, 500).color(MUTED),
        ])
        .gap(2.0)
        .grow();
        return row([icon("k-w-partly-cloudy-day", 36.0), info])
            .gap(12.0)
            .pad(14.0, 12.0, 14.0, 12.0)
            .bg(TILE)
            .hover(WHITE.alpha(0.13))
            .radius(17.0)
            .button(t!("Thời tiết", "Weather"), open);
    };

    let temp_style = TextStyle {
        font: Default::default(),
        size: 26.0,
        weight: 700,
        spacing: -0.26,
        line: 1.15,
        lines: 1,
    };
    let info = col([
        Node::new(Kind::Text(w.temp, temp_style)).color(WHITE),
        ellipsis(w.condition, 13.0, 500).color(WHITE.alpha(0.85)),
        ellipsis(&w.city, 12.0, 500).color(MUTED),
    ])
    .gap(1.0)
    .grow();
    let left = row([icon(w.icon, 42.0), info]).gap(12.0).grow();

    let hours: Vec<Node<Action>> = w
        .next_hours
        .iter()
        .map(|(h, ic, temp)| {
            col([
                text(h, 12.0, 500).color(MUTED),
                icon(ic, 20.0),
                text(temp, 13.0, 600).color(WHITE),
            ])
            .align(Align::Center)
            .gap(4.0)
            .w(Len::Px(34.0))
        })
        .collect();
    let right = row(hours).gap(4.0);

    row([left, right])
        .gap(10.0)
        .pad(14.0, 12.0, 14.0, 12.0)
        .bg(TILE)
        .hover(WHITE.alpha(0.13))
        .radius(17.0)
        .button(t!("Thời tiết", "Weather"), open)
}

fn make_home_add(s: String) -> Action {
    Action::Widget(widget::Do::Time(time::Do::HomeAdd(s)))
}

fn home_today(cx: &Cx) -> Node<Action> {
    let names = cx.app.config.calendar.week_start.names();
    let accent = cx.theme().accent;
    let c = &cx.app.clock;
    let open_cal = Action::Open(Place::Card(Card::Widget(intern("calendar"))));

    let expand = row([icon("f-arrow-maximize", 14.0).color(MUTED)])
        .size(28.0, 28.0)
        .center()
        .radius(8.0)
        .hover(WHITE.alpha(0.12))
        .button(t!("Mở thẻ Lịch", "Open calendar"), open_cal.clone());

    let head = row([
        icon("k-calendar", 15.0),
        text(t!("Hôm nay", "Today"), 14.0, 600).color(MUTED),
        space(),
        expand,
    ])
    .gap(7.0)
    .h(Len::Px(28.0));

    let mut kids = vec![head];

    if c.year > 0 && c.month > 0 && c.day > 0 {
        let today_dn = time::day_number(c.year, c.month, c.day);
        let (monday_dn, picked) = days::home_week_picked(cx.app);
        let events = days::merged_events(cx.app);
        let mut day_cols = Vec::with_capacity(7);
        for i in 0..7i64 {
            let dn = monday_dn + i;
            let (y, m, d) = time::date_of(dn);
            let is_today = dn == today_dn;
            let is_picked = (y, m, d) == picked;
            let n_dots = events.iter().filter(|e| days::event_on_day(e, dn)).take(3).count();

            let wd = text(names[i as usize], 12.0, if is_today || is_picked { 600 } else { 500 })
                .color(if is_today || is_picked { WHITE } else { MUTED });

            let circle = if is_today {
                row([text(d.to_string(), 14.0, 700).color(BLACK)])
                    .size(30.0, 30.0)
                    .center()
                    .bg(accent)
                    .radius(15.0)
            } else if is_picked {
                row([text(d.to_string(), 14.0, 600).color(WHITE)])
                    .size(30.0, 30.0)
                    .center()
                    .bg(WHITE.alpha(0.18))
                    .radius(15.0)
            } else {
                row([text(d.to_string(), 14.0, 600).color(WHITE)]).size(30.0, 30.0).center()
            };

            let dots = if n_dots > 0 {
                let dot_color = if is_today || is_picked { accent } else { WHITE.alpha(0.55) };
                let list: Vec<Node<Action>> = (0..n_dots)
                    .map(|_| Node::new(Kind::Space).size(4.0, 4.0).bg(dot_color).radius(2.0))
                    .collect();
                row(list).gap(3.0).h(Len::Px(5.0)).center()
            } else {
                Node::new(Kind::Space).size(4.0, 5.0)
            };

            day_cols.push(
                col([wd, circle].into_iter().chain(super::billing::marks(cx, dn, WHITE)).chain([dots]).collect::<Vec<_>>())
                    .align(Align::Center)
                    .gap(4.0)
                    .pad(0.0, 4.0, 0.0, 4.0)
                    .radius(12.0)
                    .hover(WHITE.alpha(0.08))
                    .grow()
                    .button(
                        t!(format!("{}, {d}/{m}", names[i as usize]), format!("{}, {} {d}", names[i as usize], super::month(m))),
                        Action::Widget(widget::Do::Time(time::Do::HomePickDay(y, m, d))),
                    ),
            );
        }
        kids.push(row(day_cols).gap(2.0).align(Align::Start));

        let picked_dn = time::day_number(picked.0, picked.1, picked.2);
        let list = days::events_on_day(&events, picked_dn);
        let renewals = super::billing::details(cx, picked_dn);
        let empty = renewals.is_empty();
        kids.extend(renewals);
        if list.is_empty() && empty {
            kids.push(row([text(t!("Không có sự kiện", "No events"), 13.0, 500).color(MUTED)]).pad(4.0, 0.0, 4.0, 0.0));
        } else {
            let mut rows_ev = Vec::with_capacity(list.len().min(3));
            for ev in list.iter().take(3) {
                let time_str = if ev.all_day {
                    t!("Cả ngày", "All day").to_string()
                } else {
                    format!("{:02}:{:02}", ev.start_hm.0, ev.start_hm.1)
                };
                let mut ev_kids = vec![
                    ellipsis(time_str, 13.0, 500).color(MUTED).w(Len::Px(54.0)),
                    ellipsis(&ev.title, 14.0, 600).color(WHITE).grow(),
                ];
                if let Some(url)=&ev.meeting {
                    let label=t!("Tham gia","Join");
                    ev_kids.push(text(label,13.,600).color(cx.theme().accent_light).h(Len::Px(28.)).button(label,Action::Url(url.clone())));
                }
                if let Some(id) = ev.own_id {
                    ev_kids.push(
                        row([icon("f-dismiss", 12.0).color(MUTED)])
                            .size(28.0, 28.0)
                            .radius(8.0)
                            .hover(WHITE.alpha(0.14))
                            .center()
                            .button(
                                tf!("Xoá {}", "Delete {}", ev.title),
                                Action::Widget(widget::Do::Time(time::Do::EventRemove(id))),
                            ),
                    );
                }
                rows_ev.push(
                    row(ev_kids)
                        .h(Len::Px(38.0))
                        .pad(12.0, 0.0, 8.0, 0.0)
                        .gap(8.0)
                        .bg(WHITE.alpha(0.06))
                        .radius(11.0),
                );
            }
            kids.push(col(rows_ev).gap(6.0));
            if list.len() > 3 {
                let extra = list.len() - 3;
                kids.push(
                    row([text(tf!("còn {extra} nữa", "{extra} more"), 13.0, 500).color(MUTED)])
                        .h(Len::Px(28.0))
                        .pad(4.0, 0.0, 8.0, 0.0)
                        .radius(8.0)
                        .hover(WHITE.alpha(0.08))
                        .button(t!("Xem thêm trong Lịch", "See calendar"), open_cal),
                );
            }
        }
    }

    let field = Node::new(Kind::Input {
        hint: t!("Thêm: khám răng 15h, hoặc một việc", "Add: dentist at 15:00, or a task").into(),
        style: TextStyle::new(14.0, 500),
        make: make_home_add,
        live: None,
        secret: false,
    })
    .color(MUTED)
    .grow()
    .h(Len::Px(36.0))
    .pad(12.0, 0.0, 12.0, 0.0)
    .align(Align::Center)
    .key(Key::of("home-today-input"), Motion::Slide);
    kids.push(row([field]).h(Len::Px(36.0)).bg(WHITE.alpha(0.07)).radius(11.0));

    col(kids)
        .gap(10.0)
        .pad(14.0, 10.0, 14.0, 14.0)
        .bg(TILE)
        .radius(17.0)
}

pub(super) fn home_header(cx: &Cx) -> Node<Action> {
    let c = &cx.app.clock;
    if cx.app.page_index() > 0 {
        return row([
            ellipsis(page_title(cx, cx.app.page_index()), 19.0, 650).color(WHITE).grow(),
            text(format!("{:02}:{:02}", c.hour, c.minute), 17.0, 600).color(MUTED),
        ]).align(Align::Center).pad(20.0, 0.0, 20.0, 0.0).gap(12.0)
            .size(PANEL_W, home_header_h(cx));
    }
    let base_greet = fmt::greeting(c.hour);
    let trimmed_name = single_line(cx.app.name.trim());
    let greet = if !cx.app.page_name().is_empty() {
        single_line(cx.app.page_name())
    } else if trimmed_name.is_empty() {
        base_greet.to_string()
    } else {
        format!("{base_greet}, {trimmed_name}")
    };

    let greet_style = TextStyle {
        font: Default::default(),
        size: 20.0,
        weight: 650,
        spacing: -0.24,
        line: 1.2,
        lines: 1,
    };
    let left = col([
        Node::new(Kind::Text(greet, greet_style)).color(WHITE),
        ellipsis(fmt::date(c), 14.0, 500).color(MUTED),
    ])
    .gap(2.0)
    .grow();

    let clock_style = TextStyle {
        font: Default::default(),
        size: 27.0,
        weight: 700,
        spacing: -0.27,
        line: 1.25,
        lines: 1,
    };
    let clock = digits_styled(
        "home-clock",
        &format!("{:02}:{:02}", c.hour, c.minute),
        clock_style,
        WHITE,
    );

    let mut kids = vec![left];
    if cx.app.config.pill.pages.is_empty() {
        kids.push(add_tile());
    }
    kids.push(clock);
    row(kids)
        .w(Len::Px(PANEL_W))
        .h(Len::Px(HOME_HEADER_H))
        .pad(20.0, 0.0, 20.0, 0.0)
        .gap(10.0)
}

pub(super) fn home_media(cx: &Cx, media: &Media, lyrics: bool) -> Node<Action> {
    let cover_base = match cx.app.current_cover() {
        Some(p) => pic(p, 65.0, 65.0).radius(14.0),
        None => Node::new(Kind::Space).size(65.0, 65.0).bg(TILE).radius(14.0),
    };
    // Giữ nguyên lớp ảnh dưới video trong suốt 300 ms chuyển cảnh.
    let mut layers = vec![cover_base];
    if let Some(art) = cx.art {
        let anim = surface(
            pilune_ui::Surface::cover(art.id, art.brush.clone()).with_preview(art.preview.clone()),
            65.0,
            65.0,
        )
        .radius(14.0)
        .key(Key::at("media-art-cover", art.id), Motion::Slide);
        layers.push(anim);
    }
    let cover = stack(layers).size(65.0, 65.0);

    let mut info_kids = vec![
        ellipsis(&media.title, 16.0, 600).color(WHITE),
        ellipsis(&media.artist, 14.0, 500).color(MUTED),
    ];

    if media.length > 0 {
        let elapsed = pilune_core::lyrics::media_position(media, cx.app.now);
        let frac = elapsed as f32 / media.length as f32;
        let remaining = lyrics.then(|| {
            if media.playing && super::lyrics::animating(cx) && !cx.app.seeking() {
                (media.length - elapsed).min(u32::MAX as u64) as u32
            } else { 0 }
        });
        let seek_bar = seek_bar(cx, media, frac, remaining);

        let seek = row([
            text(fmt_mmss((elapsed / 1_000) as u32), 13.0, 500).color(MUTED),
            seek_bar,
            text(fmt_mmss((media.length / 1_000) as u32), 13.0, 500).color(MUTED),
        ])
        .w(Len::Px(174.0))
        .gap(8.0);
        // Hàng cao 28 px cho dễ bấm. Phần thừa thò xuống dưới, chữ và thanh vẫn đứng đúng chỗ của hàng cao 16,25 px.
        info_kids.push(seek.h(Len::Px(SEEK_H + 1.125)).pad(0.0, 1.125, 0.0, 0.0));
    }

    let mut info = col(info_kids).w(Len::Px(174.0)).gap(0.0);
    if media.length > 0 {
        info = info.h(Len::Px(60.75));
    }

    let prev = media_ctl_btn("f-rewind", t!("Bài trước", "Previous"), MediaKey::Prev, media.can_prev);
    let toggle = media_ctl_btn(
        if media.playing { "f-pause" } else { "f-play" },
        if media.playing { t!("Tạm dừng", "Pause") } else { t!("Phát", "Play") },
        MediaKey::Toggle,
        true,
    );
    let next = media_ctl_btn("f-fast-forward", t!("Bài sau", "Next"), MediaKey::Next, media.can_next);
    let controls = row([prev, toggle, next]).gap(7.0);

    let cover = if lyrics { cover } else {
        let button = super::icon_button("f-mic", 15., t!("Lời bài hát", "Lyrics"), Action::Open(Place::Panel(Page::Lyrics)))
            .radius(14.).bg(BLACK.alpha(0.72)).color(WHITE);
        let badge = row([button]).size(65., 65.).justify(Align::End).align(Align::End);
        stack([cover, badge]).size(65., 65.)
    };
    let left_group = row([cover, info]).gap(14.0);
    // `.now` cao 65 px + margin-bottom 16 px, trong đó 10 px là khoảng cách giữa các ô.
    row([left_group, space(), controls])
        .h(Len::Px(71.0))
        .gap(0.0)
        .pad(0.0, 0.0, 0.0, 6.0)
}

const SEEK_H: f32 = 28.0;

/// Thanh tua: bấm hay kéo tới đâu thì nhạc nhảy tới đó. Núm chỉ hiện khi chuột ở trên hoặc đang kéo.
pub(super) fn seek_bar(cx: &Cx, media: &Media, frac: f32, remaining: Option<u32>) -> Node<Action> {
    const KNOB: f32 = 11.0;
    let line = |n: Node<Action>| row([n]).h(Len::Px(SEEK_H)).align(Align::Center);
    // Đang kéo thì thanh bám sát chuột, còn lại thì chạy êm theo bài.
    let motion = match remaining {
        Some(ms) => Motion::Progress(ms),
        None if cx.app.seeking() => Motion::Jump,
        None => Motion::Value,
    };
    let fill = Shape::Bar { value: frac, color: WHITE, track: WHITE.alpha(0.28) };
    let key = if remaining.is_some() { "lyrics-seek" } else { "home-media-seek" };
    let bar = shape(fill, Len::Fill(1.0), Len::Px(5.0)).key(Key::of(key), motion);
    if !media.can_seek {
        return bar;
    }
    let mut layers = vec![line(bar)];
    if cx.app.seek_near || cx.app.seeking() {
        let part = |v: f32| Node::new(Kind::Space).w(Len::Fill(v.max(0.001))).h(Len::Px(1.0));
        let knob = Node::new(Kind::Space).size(KNOB, KNOB).bg(WHITE).radius(KNOB * 0.5);
        layers.push(line(row([part(frac), knob, part(1.0 - frac)]).w(Len::Fill(1.0)).align(Align::Center)));
    }
    let track = pilune_core::lyrics::track_key(media).map_or(0, |key| key.id());
    let mut n = stack(layers)
        .w(Len::Fill(1.0))
        .h(Len::Px(SEEK_H))
        .drag(track, KNOB * 0.5, |_, at| Action::Seek((at * 1_000.0).round() as u16))
        .on(Gesture::Enter, Action::SeekNear(true))
        .on(Gesture::Leave, Action::SeekNear(false));
    n.label = Some(t!("Tua bài hát", "Seek").into());
    n
}

pub(super) fn media_ctl_btn(
    ic: &'static str,
    label: &'static str,
    key: MediaKey,
    enabled: bool,
) -> Node<Action> {
    let base = row([icon(ic, 25.0).color(WHITE)])
        .size(36.0, 36.0)
        .radius(10.0)
        .center();
    if enabled {
        base.hover(WHITE.alpha(0.12)).button(label, Action::Media(key))
    } else {
        base.opacity(0.4)
    }
}

/// Ô này có gì để hiện không, và có chiếm trọn một hàng không.
pub(super) fn tile_span(cx: &Cx, id: WidgetId) -> Option<bool> {
    let app = cx.app;
    let half = |shows: bool| shows.then_some(false);
    let full = |shows: bool| shows.then_some(true);
    let timer = |kind: TimerKind, other: &str| match &app.saved.timer {
        Some(t) if t.kind == kind => Some(true),
        // Cái đang chạy chiếm chỗ của cả hai.
        Some(_) if app.tiles().contains(&other) => None,
        _ => Some(false),
    };
    match id {
        "music" => full(app.media.is_some()),
        "weather" => full(!app.config.weather.place.trim().is_empty()),
        "agent" => full(app.agents.is_some() || !app.coding.hooks.is_empty()),
        "calendar" | "subscriptions" => Some(true),
        "project" => half(app.coding.project.is_some()),
        // Chưa có gì khác về viết code thì hạn mức đứng riêng một hàng, đủ chỗ cho giờ làm mới.
        "quota" => (!app.quotas.is_empty()).then(|| !has_coding(cx)),
        "timer" => timer(TimerKind::Timer, "focus"),
        "focus" => timer(TimerKind::Focus, "timer"),
        "todos" | "notifications" | "machine" | "github" => Some(false),
        "dev_ports" => half(coding::has_ports(cx)),
        "clipboard" => half(coding::has_clips(cx)),
        "shelf" => half(!app.shelf.is_empty()),
        "file_sort" => half(app.sort.pending_total() > 0),
        "layouts" => half(has_layouts(cx)),
        "coding_time" => half(coding::has_code(cx)),
        "server" => half(!app.coding.sites.is_empty()),
        _ => half(app.face(id).is_some()),
    }
}

fn has_coding(cx: &Cx) -> bool {
    cx.app.coding.project.is_some()
        || coding::has_ports(cx)
        || coding::has_clips(cx)
        || coding::has_code(cx)
        || !cx.app.coding.sites.is_empty()
        || !cx.app.shelf.is_empty()
}

/// Ghép danh sách `(mục, trọn_hàng)` thành các hàng: hai ô nửa hàng đi thành đôi, ô lẻ đôi giãn ra hết hàng.
pub(super) fn pack_tiles<T>(
    items: impl IntoIterator<Item = (T, bool)>,
    gap: f32,
    mut build: impl FnMut(T, bool) -> Node<Action>,
) -> Node<Action> {
    let mut rows = Vec::new();
    let mut rest = items.into_iter().peekable();
    while let Some((id, full)) = rest.next() {
        rows.push(match rest.next_if(|next| !full && !next.1) {
            Some((right, _)) => row([build(id, false).grow(), build(right, false).grow()]).gap(gap),
            None => build(id, true),
        });
    }
    col(rows).gap(gap)
}

/// Các ô theo thứ tự người dùng xếp: hai ô nửa hàng đi thành đôi, ô lẻ đôi thì giãn ra hết hàng.
fn home_grid(cx: &Cx) -> Node<Action> {
    let shown: Vec<_> = cx.app.tiles().into_iter().filter_map(|id| Some((id, tile_span(cx, id)?))).collect();
    if shown.is_empty() {
        let edit = Action::Settings(settings::Do::Tiles(None));
        let val = row([ellipsis(t!("Bấm để chọn thứ muốn thấy ở đây", "Choose what to show here"), 16.0, 500).color(MUTED)]).h(Len::Px(20.0));
        return col([tile_frame("f-add", t!("Chưa có ô nào", "No tiles yet"), None, val, t!("Thêm ô vào pill", "Add pill tile"), edit)]);
    }
    pack_tiles(shown, 10.0, |id, full| tile(cx, id, full))
}

/// Nhóm kéo thả của các ô, để không lẫn với cụm và app trên thanh.
pub(super) const TILES: u64 = 2;

/// Nội dung thật của một ô đang có dữ liệu trong bảng chính (chưa gắn kéo thả, khoá hay menu phải).
pub(super) fn tile_body(cx: &Cx, id: WidgetId, full: bool) -> Node<Action> {
    let app = cx.app;
    match (id, &app.saved.timer) {
        ("music", _) => app.media.as_ref().map_or_else(space, |m| home_media(cx, m, false)),
        ("weather", _) => home_weather(cx),
        ("calendar", _) => home_today(cx),
        ("agent", _) => app.agents.as_ref().map_or_else(coding::tile_agent_setup, |a| tile_agents(a)),
        ("project", _) => app.coding.project.as_ref().map_or_else(space, coding::tile_project),
        ("quota", _) => tile_quota(cx, full),
        ("timer" | "focus", Some(t)) if full && tile_span(cx, id) == Some(true) => tile_running_timer(cx, t),
        ("teleprompter", _) => tile_frame("f-document",t!("Nhắc lời","Teleprompter"),None,row([ellipsis(t!("Mở kịch bản","Open scripts"),15.,500)]),t!("Nhắc lời","Teleprompter"),Action::Prompt),
        ("timer", _) => tile_timer_idle(),
        ("focus", _) => tile_focus_idle(),
        ("todos", _) => tile_todos(cx),
        ("notifications", _) => tile_notices(cx),
        ("dev_ports", _) => coding::tile_ports(cx),
        ("clipboard", _) => coding::tile_clips(cx),
        ("shelf", _) => tile_shelf(cx),
        ("layouts", _) => tile_layouts(cx),
        ("coding_time", _) => coding::tile_code(cx),
        ("server", _) => coding::tile_sites(cx),
        _ => tile_widget(cx, id),
    }
}

/// Một ô: kéo để đổi chỗ, kéo ra ngoài để bỏ, bấm phải để mở phần tuỳ chỉnh.
fn tile(cx: &Cx, id: WidgetId, full: bool) -> Node<Action> {
    let mut body = tile_body(cx, id, full);
    if full_art(cx) && body.fill.is_some() {
        body = body.bg(Color::rgb(0x20222a).alpha(0.46));
    }
    let carried = cx.app.tile_sorting.as_ref().is_some_and(|s| s.id == id);
    body.opacity(if carried { 0.3 } else { 1.0 })
        .sort_in(TILES, settings::code(id), Some(|id, step| Action::Settings(settings::Do::TileSort { id, step })))
        .on(Gesture::Right, Action::Settings(settings::Do::Tiles(Some(id))))
        .key(Key::at("tile", id), Motion::Slide)
}

/// Ô của một tiện ích hay plugin người dùng thêm vào: cùng nội dung với cụm của nó trên thanh.
fn tile_widget(cx: &Cx, id: WidgetId) -> Node<Action> {
    let val = match id {
        "machine" => {
            let s = cx.app.sample;
            let part = |name, v: u8| [text(name, 14.0, 500).color(MUTED), text(format!("{v}%"), 16.0, 600).color(WHITE)];
            let parts = [part("CPU", s.cpu), part("RAM", s.ram.percent().min(100))];
            row(parts.into_iter().flatten().collect::<Vec<_>>()).gap(7.0)
        }
        "github" => match cx.app.coding.days(&cx.app.clock).last() {
            Some(n) => row([ellipsis(tf!("{n} hôm nay", "{n} today"), 16.0, 600).color(WHITE)]),
            None => row([ellipsis(t!("Mở để xem", "Open to view"), 16.0, 500).color(MUTED)]),
        },
        _ => super::widget::chip_bits(cx, id),
    };
    let name = cx.app.cluster_name(id);
    let click = if cx.app.widgets.plugins.iter().any(|p| p.id == id && p.state == widget::PluginState::NeedsSetup) {
        Action::Settings(pilune_core::settings::Do::Plugin(Some(id)))
    } else {
        Action::Open(widget::place(id))
    };
    tile_box(super::widget::badge(cx, id, 16.0), name, None, val.h(Len::Px(20.0)), click)
}

pub(super) fn tile_frame(
    ic: &'static str,
    title: &'static str,
    right: Option<String>,
    val: Node<Action>,
    label: &'static str,
    action: Action,
) -> Node<Action> {
    let mut n = tile_box(icon(ic, 15.0).color(MUTED), title, right, val, action);
    n.label = Some(label.into());
    n
}

fn tile_box(ic: Node<Action>, title: &str, right: Option<String>, val: Node<Action>, action: Action) -> Node<Action> {
    let mut lb_kids = vec![ic, ellipsis(title, 14.0, 600).color(MUTED)];
    if let Some(r) = right {
        lb_kids.push(space());
        lb_kids.push(ellipsis(r, 14.0, 500).color(MUTED));
    }
    let lb = row(lb_kids).gap(7.0).h(Len::Px(17.5));
    col([lb, val])
        .h(Len::Px(TILE_H))
        .pad(14.0, 11.0, 14.0, 0.0)
        .gap(8.0)
        .bg(TILE)
        .hover(WHITE.alpha(0.13))
        .radius(17.0)
        .button(title, action)
}

fn tile_agents(agents: &[Agent]) -> Node<Action> {
    let waiting = agents
        .iter()
        .filter(|a| matches!(a.state, AgentState::WaitingCommand | AgentState::WaitingInput))
        .count();
    let running = agents.iter().filter(|a| a.state == AgentState::Running).count();

    let right = if waiting > 0 {
        Some(tf!("{waiting} chờ duyệt", "{waiting} pending"))
    } else if running > 0 {
        Some(tf!("{running} đang chạy", "{running} running"))
    } else if !agents.is_empty() {
        Some(tf!("{} vừa xong", "{} just finished", agents.len()))
    } else {
        None
    };

    let top = agents
        .iter()
        .find(|a| matches!(a.state, AgentState::WaitingCommand | AgentState::WaitingInput))
        .or_else(|| agents.iter().find(|a| a.state == AgentState::Running))
        .or_else(|| agents.first());

    let val = match top {
        Some(a) => {
            let mut kids = vec![
                tool_logo(a.tool, 16.0),
                ellipsis(&a.title, 16.0, 600).color(WHITE).grow(),
            ];
            if !a.project.is_empty() {
                kids.push(ellipsis(&a.project, 14.0, 500).color(MUTED).max_w(140.0));
            }
            row(kids).gap(7.0).h(Len::Px(20.0))
        }
        None => row([ellipsis(t!("Chưa có agent nào", "No agents yet"), 16.0, 500).color(MUTED)]).h(Len::Px(20.0)),
    };

    tile_frame("f-bot", "Agent", right, val, "Agent", Action::Open(Place::Panel(Page::Agents)))
}

fn pick_hot_quota(quotas: &[Quota]) -> Option<(&Quota, &QuotaWindow)> {
    quotas
        .iter()
        .filter(|q| q.state != QuotaState::NotSignedIn)
        .flat_map(|q| q.windows.iter().map(move |w| (q, w)))
        .max_by_key(|(_, w)| w.used)
}

fn tool_name(tool: Tool) -> &'static str {
    match tool {
        Tool::Claude => "Claude",
        Tool::Codex => "Codex",
        Tool::Antigravity => "Antigravity",
        Tool::OpenCode => "OpenCode",
        Tool::Other => "AI",
    }
}

fn window_name(kind: &QuotaKind) -> &str {
    match kind {
        QuotaKind::FiveHours => t!("5 giờ", "5h"),
        QuotaKind::Week => t!("Tuần", "Week"),
        QuotaKind::ClaudeGptFiveHours => t!("Claude và GPT 5 giờ", "Claude and GPT · 5h"),
        QuotaKind::ClaudeGptWeek => t!("Claude và GPT tuần", "Claude and GPT · week"),
        QuotaKind::Other(s) => s.as_str(),
    }
}

fn short_window_name(kind: &QuotaKind) -> &str {
    match kind {
        QuotaKind::FiveHours | QuotaKind::ClaudeGptFiveHours => t!("5 giờ", "5h"),
        QuotaKind::Week | QuotaKind::ClaudeGptWeek => t!("Tuần", "Week"),
        QuotaKind::Other(s) => s.as_str(),
    }
}

fn tile_quota(cx: &Cx, wide: bool) -> Node<Action> {
    let (right, val) = if let Some((q, w)) = pick_hot_quota(&cx.app.quotas) {
        let right = if wide {
            Some(format!("{}, {}", tool_name(q.tool), window_name(&w.kind)))
        } else {
            Some(short_window_name(&w.kind).into())
        };
        let mut kids = vec![
            tool_logo(q.tool, 16.0),
            ellipsis(tf!("Đã dùng {}%", "{}% used", w.used.min(100)), 16.0, 600)
                .color(WHITE)
                .grow(),
        ];
        if wide
            && let Some(at) = w.resets_at
        {
            kids.push(
                text(tf!("làm mới lúc {}", "resets at {}", fmt::reset(&cx.app.clock, at)), 14.0, 500)
                    .color(MUTED),
            );
        }
        (right, row(kids).gap(7.0).h(Len::Px(20.0)))
    } else {
        let first = &cx.app.quotas[0];
        let msg = match first.state {
            QuotaState::NotSignedIn => t!("Chưa đăng nhập", "Signed out"),
            _ => t!("Không đọc được", "Unavailable"),
        };
        (
            wide.then(|| tool_name(first.tool).into()),
            row([ellipsis(msg, 16.0, 500).color(MUTED).grow()]).h(Len::Px(20.0)),
        )
    };

    tile_frame(
        "f-data-usage",
        t!("Hạn mức AI", "AI usage"),
        right,
        val,
        t!("Hạn mức AI", "AI usage"),
        Action::Open(Place::Panel(Page::Quota)),
    )
}

fn tile_timer_idle() -> Node<Action> {
    let val = row([ellipsis(t!("Đặt một hẹn giờ", "Set a timer"), 16.0, 500).color(MUTED)]).h(Len::Px(20.0));
    tile_frame("f-timer", t!("Hẹn giờ", "Timer"), None, val, t!("Hẹn giờ", "Timer"), Action::Open(Place::Panel(Page::Timer)))
}

fn tile_focus_idle() -> Node<Action> {
    let val = row([ellipsis(t!("Bắt đầu một phiên", "Start a session"), 16.0, 500).color(MUTED)]).h(Len::Px(20.0));
    tile_frame(
        "f-weather-moon",
        t!("Tập trung", "Focus"),
        None,
        val,
        t!("Tập trung", "Focus"),
        Action::Open(Place::Panel(Page::Focus)),
    )
}

fn tile_running_timer(cx: &Cx, timer: &Timer) -> Node<Action> {
    let (ic, title, page) = match timer.kind {
        TimerKind::Timer => ("f-timer", t!("Hẹn giờ", "Timer"), Page::Timer),
        TimerKind::Focus => ("f-weather-moon", t!("Tập trung", "Focus"), Page::Focus),
    };
    let left = timer.ends_at.saturating_sub(cx.app.unix()).max(0) as u32;
    let val = digits_styled("home-timer", &fmt_mmss(left), TextStyle::new(16.0, 600), WHITE)
        .h(Len::Px(20.0));

    let base = tile_frame(ic, title, None, val, title, Action::Open(Place::Panel(page)))
        .w(Len::Fill(1.0));

    // Nút "Dừng" đặt lớp trên góc phải với vùng bấm cao 28 px, chữ vẫn khớp y = 324 của `.lb .r`.
    // Dùng ô Space hai bên thay `pad` để tránh lỗi mất 1 ULP khi `Row` một con chữ `Fit` có `pad`.
    let stop_btn = row([
        Node::new(Kind::Space).size(8.0, 1.0),
        text(t!("Dừng", "Stop"), 14.0, 500).color(MUTED),
        Node::new(Kind::Space).size(14.0, 1.0),
    ])
    .h(Len::Px(28.0))
    .center()
    .radius(9.0)
    .hover(WHITE.alpha(0.10))
    .button(t!("Dừng", "Stop"), Action::StopTimer);
    let stop_overlay = row([stop_btn])
        .w(Len::Fill(1.0))
        .h(Len::Px(TILE_H))
        .justify(Align::End)
        .align(Align::Start)
        .pad(0.0, 5.75, 0.0, 0.0);

    stack([base, stop_overlay]).h(Len::Px(TILE_H))
}

fn tile_todos(cx: &Cx) -> Node<Action> {
    let open: Vec<_> = cx.app.saved.todos.iter().filter(|t| !t.done).collect();
    let right = if open.is_empty() {
        None
    } else {
        Some(tf!("{} việc", "{} tasks", open.len()))
    };
    let val = match open.first() {
        Some(t) => row([ellipsis(&t.text, 16.0, 600).color(WHITE).grow()]).h(Len::Px(20.0)),
        None => row([ellipsis(t!("Chưa có việc nào", "No tasks yet"), 16.0, 500).color(MUTED).grow()]).h(Len::Px(20.0)),
    };
    tile_frame(
        "f-checkmark-circle",
        t!("Việc cần làm", "To-do"),
        right,
        val,
        t!("Việc cần làm", "To-do"),
        Action::Open(Place::Panel(Page::Todos)),
    )
}

fn unread(cx: &Cx) -> Option<String> {
    let n = cx.app.unread();
    (n > 0).then(|| tf!("{n} mới", "{n} new"))
}

fn tile_notices(cx: &Cx) -> Node<Action> {
    let right = unread(cx);
    let val = match cx.app.notices.first() {
        Some(n) => {
            let lead = if n.title.is_empty() { &n.app } else { &n.title };
            let body = single_line(&n.body);
            let line = if body.is_empty() {
                single_line(lead)
            } else {
                format!("{}: {body}", single_line(lead))
            };
            row([ellipsis(line, 16.0, 600).color(WHITE).grow()]).h(Len::Px(20.0))
        }
        None => {
            row([ellipsis(t!("Không có thông báo", "No notifications"), 16.0, 500).color(MUTED).grow()]).h(Len::Px(20.0))
        }
    };
    tile_frame(
        "f-alert",
        t!("Thông báo", "Notifications"),
        right,
        val,
        t!("Thông báo", "Notifications"),
        Action::Open(Place::Panel(Page::Notices)),
    )
}

// ---- Phần dùng chung cho trang con ----

pub(super) fn sub_header_with(title: &'static str, right: Option<Node<Action>>) -> Node<Action> {
    let back = row([icon("f-chevron-left", 16.0).color(WHITE)])
        .size(28.0, 28.0)
        .bg(WHITE.alpha(0.12))
        .hover(WHITE.alpha(0.18))
        .radius(14.0)
        .center()
        .button(t!("Quay lại", "Back"), Action::Back);

    let mut kids = vec![back, ellipsis(title, 16.0, 600).color(WHITE)];
    if let Some(r) = right {
        kids.push(space());
        kids.push(r);
    }
    row(kids)
        .w(Len::Px(PANEL_W))
        .h(Len::Px(SUB_HEADER_H))
        .pad(18.0, 0.0, 18.0, 0.0)
        .gap(10.0)
}

pub(super) fn sub_header(title: &'static str, right: Option<String>) -> Node<Action> {
    sub_header_with(title, right.map(|r| text(r, 14.0, 500).color(MUTED)))
}

pub(super) fn sub_page(
    slug: &'static str,
    header: Node<Action>,
    items: Vec<Node<Action>>,
    top_pad: f32,
    max_h: f32,
) -> Node<Action> {
    let body = col(items)
        .pad(18.0, top_pad, 18.0, 18.0)
        .max_h((max_h - SUB_HEADER_H).max(0.0))
        .scroll()
        .key(Key::at("panel-scroll", slug), Motion::Slide);
    col([header, body]).w(Len::Px(PANEL_W))
}

/// Trang có ô nhập: ô đứng yên dưới đáy, chỉ danh sách ở trên cuộn. `newest` là dòng vừa thêm, để cuộn tới nó.
fn page_with_input(
    slug: &'static str, header: Node<Action>, items: Vec<Node<Action>>, newest: Option<(Key, u32)>, input: Node<Action>, max_h: f32,
) -> Node<Action> {
    const FOOT_H: f32 = 72.0;
    let mut body = col(items)
        .pad(18.0, 2.0, 18.0, 0.0)
        .max_h((max_h - SUB_HEADER_H - FOOT_H).max(0.0))
        .scroll()
        .key(Key::at("panel-scroll", slug), Motion::Slide);
    if let Some((key, turn)) = newest {
        body = body.reveal(key, turn, false);
    }
    col([header, body, col([input]).h(Len::Px(FOOT_H)).pad(18.0, 10.0, 18.0, 18.0)]).w(Len::Px(PANEL_W))
}

pub(super) fn empty_state(msg: &'static str) -> Node<Action> {
    row([text(msg, 14.0, 500).color(MUTED)])
        .center()
        .pad(0.0, 20.0, 0.0, 20.0)
}

pub(super) fn short_ago(from: i64, now: i64) -> String {
    fmt::ago(from, now).trim_end_matches(t!(" trước", " ago")).to_string()
}

// ---- Trang Agent ----

fn page_agents(cx: &Cx, max_h: f32) -> Node<Action> {
    let header = if !cx.app.coding.hooks.is_empty() {
        let gear = row([icon("f-settings", 16.0).color(WHITE)])
            .size(28.0, 28.0)
            .bg(WHITE.alpha(0.12))
            .hover(WHITE.alpha(0.18))
            .radius(14.0)
            .center()
            .button(t!("Cài đặt báo trạng thái agent", "Agent status settings"), Action::Open(Place::Panel(Page::Hooks)));
        sub_header_with("Agent", Some(gear))
    } else {
        sub_header("Agent", Some(t!("từ T3 Code", "from T3 Code").into()))
    };
    let list = cx.app.agents.as_deref().unwrap_or(&[]);

    if list.is_empty() {
        return sub_page("agents", header, vec![empty_state(t!("Chưa có agent nào", "No agents yet"))], 2.0, max_h);
    }

    let waiting: Vec<&Agent> = list
        .iter()
        .filter(|a| matches!(a.state, AgentState::WaitingCommand | AgentState::WaitingInput))
        .collect();
    let running: Vec<&Agent> = list
        .iter()
        .filter(|a| a.state == AgentState::Running)
        .collect();
    let done: Vec<&Agent> = list
        .iter()
        .filter(|a| matches!(a.state, AgentState::Done | AgentState::Failed))
        .collect();

    let now = cx.app.unix();
    let mut items: Vec<Node<Action>> = Vec::new();

    for (i, a) in waiting.iter().enumerate() {
        if i > 0 {
            items.push(Node::new(Kind::Space).size(1.0, 12.0));
        }
        items.push(agent_waiting_block(cx, a));
    }

    if !running.is_empty() {
        if !items.is_empty() {
            items.push(Node::new(Kind::Space).size(1.0, 16.0));
        }
        items.push(text(t!("Đang chạy", "Running"), 13.0, 600).color(MUTED));
        items.push(Node::new(Kind::Space).size(1.0, 7.0));
        for a in running {
            items.push(agent_list_row(cx, a, short_ago(a.since, now)));
        }
    }

    if !done.is_empty() {
        if !items.is_empty() {
            items.push(Node::new(Kind::Space).size(1.0, 16.0));
        }
        items.push(text(t!("Vừa xong", "Just finished"), 13.0, 600).color(MUTED));
        items.push(Node::new(Kind::Space).size(1.0, 7.0));
        for a in done {
            items.push(agent_list_row(cx, a, fmt::ago(a.since, now)));
        }
    }

    sub_page("agents", header, items, 2.0, max_h)
}

fn agent_waiting_block(cx: &Cx, a: &Agent) -> Node<Action> {
    let reason = match a.state {
        AgentState::WaitingInput => t!("đang hỏi bạn", "needs input"),
        _ => t!("chờ bạn duyệt một lệnh", "needs command approval"),
    };
    let sub = if a.project.is_empty() {
        reason.to_string()
    } else {
        format!("{}, {reason}", single_line(&a.project))
    };

    let info = col([
        ellipsis(&a.title, 16.0, 600).color(WHITE),
        ellipsis(sub, 13.0, 500).color(MUTED),
    ])
    .gap(0.0)
    .grow();

    let mut children = vec![tool_badge(a.tool, true), info];
    children.extend(context(cx, a));
    let hero = row(children)
        .gap(11.0)
        .pad(0.0, 0.0, 0.0, 8.0)
        .button(&a.title, Action::AgentClick(a.id.clone()));

    // Phiên báo qua hook thì không có chỗ để mở.
    if !cx.app.config.t3code.enabled {
        return col([hero]).key(Key::at("agent", &a.id), Motion::Slide);
    }
    let cta = row([text(t!("Mở trong T3 Code", "Open in T3 Code"), 14.0, 600).color(BLACK)])
        .h(Len::Px(36.0))
        .bg(cx.theme().accent)
        .hover(cx.theme().accent_light)
        .radius(12.0)
        .center()
        .button(t!("Mở trong T3 Code", "Open in T3 Code"), Action::AgentClick(a.id.clone()));

    col([hero, Node::new(Kind::Space).size(1.0, 8.0), cta])
        .key(Key::at("agent", &a.id), Motion::Slide)
}

fn agent_list_row(cx: &Cx, a: &Agent, time_str: String) -> Node<Action> {
    let (sub_text, sub_col) = if a.state == AgentState::Failed {
        let s = if a.project.is_empty() {
            t!("Bị lỗi", "Failed").to_string()
        } else {
            tf!("{}, bị lỗi", "{}, failed", single_line(&a.project))
        };
        (s, BAD)
    } else {
        (single_line(&a.project), MUTED)
    };

    let info = col([
        ellipsis(&a.title, 14.0, 600).color(WHITE),
        ellipsis(sub_text, 13.0, 500).color(sub_col),
    ])
    .gap(0.0)
    .grow();

    let mut children = vec![tool_badge(a.tool, false), info];
    children.extend(context(cx, a));
    children.push(ellipsis(time_str, 13.0, 500).color(MUTED).max_w(110.0));
    row(children)
    .gap(11.0)
    .pad(0.0, 8.0, 0.0, 8.0)
    .radius(12.0)
    .hover(WHITE.alpha(0.08))
    .key(Key::at("agent", &a.id), Motion::Slide)
    .button(&a.title, Action::AgentClick(a.id.clone()))
}

// ---- Trang Hạn mức AI ----

fn page_quota(cx: &Cx, max_h: f32) -> Node<Action> {
    let header = sub_header(t!("Hạn mức AI", "AI usage"), None);
    let items = super::quotas(cx);
    sub_page("quota", header, items, 2.0, max_h)
}

// ---- Trang Hẹn giờ và Tập trung ----

fn parse_minutes(raw: &str) -> u32 {
    raw.trim()
        .parse::<u32>()
        .ok()
        .filter(|m| (1..=600).contains(m))
        .unwrap_or(0)
}

fn make_timer_minutes(s: String) -> Action {
    Action::StartTimer(TimerKind::Timer, parse_minutes(&s))
}

fn make_focus_minutes(s: String) -> Action {
    Action::StartTimer(TimerKind::Focus, parse_minutes(&s))
}

fn input_bar(ic: &'static str, hint: &'static str, make: fn(String) -> Action) -> Node<Action> {
    let field = Node::new(Kind::Input {
        hint: hint.into(),
        style: TextStyle::new(14.0, 500),
        make,
        live: None,
        secret: false,
    })
    .color(MUTED)
    .grow()
    .h(Len::Px(44.0))
    .align(Align::Center);

    row([icon(ic, 16.0).color(MUTED), field])
        .h(Len::Px(44.0))
        .pad(14.0, 0.0, 14.0, 0.0)
        .gap(10.0)
        .bg(TILE)
        .radius(14.0)
}

fn page_timer(cx: &Cx, kind: TimerKind, max_h: f32) -> Node<Action> {
    let make_input: fn(String) -> Action = match kind {
        TimerKind::Timer => make_timer_minutes,
        TimerKind::Focus => make_focus_minutes,
    };
    let (slug, title, ic, presets, footer) = match kind {
        TimerKind::Timer => ("timer", t!("Hẹn giờ", "Timer"), "f-timer", [5u32, 10, 25], None),
        TimerKind::Focus => (
            "focus",
            t!("Tập trung", "Focus"),
            "f-weather-moon",
            [15u32, 25, 50],
            Some(t!("Chọn app và trang web cần chặn trong Cài đặt → Ứng dụng.", "Choose apps and websites to block in Settings → Apps.")),
        ),
    };

    let task = cx.app.focus.as_ref().and_then(|s| s.task.as_ref());
    let header = sub_header(title, None);

    if let Some(timer) = cx.app.saved.timer.as_ref().filter(|t| t.kind == kind) {
        let left = timer.ends_at.saturating_sub(cx.app.unix()).max(0) as u32;
        let frac = if timer.total > 0 {
            (left as f32 / timer.total as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let ring = shape(
            Shape::Ring {
                radius: 68.0,
                width: 9.0,
                value: frac,
                color: cx.theme().accent,
                track: WHITE.alpha(0.14),
            },
            Len::Px(148.0),
            Len::Px(148.0),
        )
        .key(Key::of("timer-ring"), Motion::Value);

        let big_style = TextStyle {
            font: Default::default(),
            size: 27.0,
            weight: 700,
            spacing: -0.27,
            line: 1.25,
            lines: 1,
        };
        let center_text = col([
            digits_styled("timer-big", &fmt_mmss(left), big_style, WHITE),
            text(tf!("xong lúc {}", "ends at {}", fmt::reset(&cx.app.clock, timer.ends_at)), 13.0, 500)
                .color(MUTED),
        ])
        .gap(2.0)
        .align(Align::Center);

        let dial = row([stack([ring, center_text]).size(148.0, 148.0).center()])
            .justify(Align::Center);

        let stop = row([text(t!("Dừng", "Stop"), 14.0, 600).color(WHITE)])
            .h(Len::Px(36.0))
            .bg(WHITE.alpha(0.12))
            .hover(WHITE.alpha(0.18))
            .radius(12.0)
            .center()
            .button(t!("Dừng", "Stop"), Action::StopTimer);

        let mut items = vec![dial, Node::new(Kind::Space).size(1.0, 16.0), stop];
        if kind == TimerKind::Focus {
            if let Some((_, name)) = task {
                items.insert(0, ellipsis(name, 15., 600).color(WHITE));
            }
            focus_stats(cx, &mut items);
        }
        return sub_page(
            slug,
            header,
            items,
            6.0,
            max_h,
        );
    }

    let preset_btns: Vec<Node<Action>> = presets
        .into_iter()
        .map(|m| {
            col([
                text(m.to_string(), 20.0, 650).color(WHITE),
                text(t!("phút", "min"), 13.0, 600).color(MUTED),
            ])
            .gap(0.0)
            .center()
            .h(Len::Px(TILE_H))
            .grow()
            .bg(TILE)
            .hover(WHITE.alpha(0.14))
            .radius(17.0)
            .button(tf!("{m} phút", "{m} min"), Action::StartTimer(kind, m))
        })
        .collect();

    let mut items = vec![
        row(preset_btns).gap(10.0),
        Node::new(Kind::Space).size(1.0, 10.0),
        input_bar(ic, t!("Số phút khác", "Custom minutes"), make_input),
    ];

    if let Some(note) = footer {
        let mut st = TextStyle::new(13.0, 500);
        st.lines = 2;
        focus_stats(cx, &mut items);
        items.push(Node::new(Kind::Space).size(1.0, 12.75));
        items.push(Node::new(Kind::Text(note.into(), st)).color(MUTED));
    }

    sub_page(slug, header, items, 2.0, max_h)
}

fn focus_stats(cx: &Cx, items: &mut Vec<Node<Action>>) {
    let f = cx.app.saved.focus.as_deref();
    if let Some(task) = &cx.app.focus_question {
        items.push(ellipsis(tf!("Đã xong “{}” chưa?", "Finished “{}”?", task.1), 14., 600).color(WHITE));
        items.push(
            row([
                super::small_button(t!("Xong rồi", "Done"), Action::FocusAnswer(true)),
                super::small_button(t!("Chưa", "Not yet"), Action::FocusAnswer(false)),
            ])
            .gap(8.),
        );
    }
    let on = f.is_some_and(|f| f.breaks);
    items.push(
        row([
            ellipsis(
                t!(
                    "Nghỉ 5 phút, sau 4 phiên nghỉ 15 phút",
                    "5 min break, 15 after 4 sessions"
                ),
                13.,
                500,
            )
            .grow()
            .color(WHITE),
            super::cards::switch(cx, "focus-break", on),
        ])
        .h(Len::Px(44.))
        .gap(8.)
        .button(t!("Tự nghỉ sau phiên", "Automatic breaks"), Action::FocusBreaks),
    );
    let clock = &cx.app.clock;
    let totals = f.map(|f| f.week(pilune_core::focus::day(clock))).unwrap_or_default();
    let week = std::array::from_fn(|i| {
        (
            (clock.weekday + i as u8 + 1) % 7,
            totals[i].min(u64::from(u32::MAX)) as u32,
        )
    });
    let today = coding::fmt_hm(week[6].1);
    let sum = coding::fmt_hm(totals.iter().sum::<u64>().min(u64::from(u32::MAX)) as u32);
    items.push(row([
        text(tf!("Hôm nay · {today}", "Today · {today}"), 14., 600)
            .color(WHITE)
            .grow(),
        text(tf!("7 ngày · {sum}", "7 days · {sum}"), 13., 500).color(MUTED),
    ]));
    items.push(coding::week_chart(cx, &week));

    // Mục tiêu ngày, chuỗi ngày và thời gian theo từng việc.
    let day = pilune_core::focus::day(clock);
    let goal = f.map_or(0, |f| f.goal_min);
    let goal_text = if goal == 0 {
        t!("Mục tiêu ngày: chưa đặt", "Daily goal: off").to_string()
    } else {
        let done = u64::from(week[6].1) * 100 / (u64::from(goal) * 60);
        let target = coding::fmt_hm(goal * 60);
        tf!("Mục tiêu {target} · đạt {done}%", "Goal {target} · {done}%")
    };
    let streak = f.map_or(0, |f| f.streak(day));
    items.push(
        row([
            text(goal_text, 14., 600).color(WHITE).grow(),
            text(tf!("Chuỗi {streak} ngày", "{streak}-day streak"), 13., 500).color(MUTED),
        ])
        .h(Len::Px(36.))
        .button(t!("Đổi mục tiêu ngày", "Change daily goal"), Action::FocusGoal),
    );
    for (task, seconds) in f.map(|f| f.by_task(day)).unwrap_or_default().into_iter().take(5) {
        let name = task.unwrap_or(t!("Không gắn việc", "No task"));
        let spent = coding::fmt_hm(seconds.min(u64::from(u32::MAX)) as u32);
        items.push(row([ellipsis(name, 13., 600).color(WHITE).grow(), text(spent, 13., 500).color(MUTED)]).h(Len::Px(24.)).gap(8.));
    }
}

// ---- Trang Việc cần làm ----

fn page_todos(cx: &Cx, max_h: f32) -> Node<Action> {
    let open = cx.app.saved.todos.iter().filter(|t| !t.done).count();
    let right = if open > 0 { Some(tf!("{open} việc", "{open} tasks")) } else { None };
    let header = sub_header(t!("Việc cần làm", "To-do"), right);

    let items: Vec<Node<Action>> = if cx.app.saved.todos.is_empty() {
        vec![empty_state(t!("Chưa có việc nào", "No tasks yet"))]
    } else {
        cx.app
            .saved
            .todos
            .iter()
            .map(|t| todo_row(cx, t))
            .collect()
    };

    let newest = cx.app.new_todo.map(|id| (Key::at("todo", id), id));
    page_with_input("todos", header, items, newest, input_bar("f-add", t!("Thêm việc", "Add task"), Action::TodoAdd), max_h)
}

fn todo_row(cx: &Cx, todo: &Todo) -> Node<Action> {
    let check = if todo.done {
        row([icon("f-checkmark", 13.0).color(BLACK)])
            .size(20.0, 20.0)
            .bg(cx.theme().accent)
            .radius(10.0)
            .center()
    } else {
        shape(
            Shape::Ring {
                radius: 9.0,
                width: 2.0,
                value: 0.0,
                color: WHITE.alpha(0.45),
                track: WHITE.alpha(0.45),
            },
            Len::Px(20.0),
            Len::Px(20.0),
        )
    };

    let label = if todo.done {
        let strike = Node::new(Kind::Space)
            .w(Len::Fill(1.0))
            .h(Len::Px(1.0))
            .bg(MUTED);
        let txt = ellipsis(&todo.text, 14.0, 500).color(MUTED);
        row([stack([txt, strike]).align(Align::Center)]).grow()
    } else {
        ellipsis(&todo.text, 14.0, 600).color(WHITE).grow()
    };

    let toggle = row([check, label])
        .h(Len::Px(44.0))
        .gap(12.0)
        .grow()
        .button(&todo.text, Action::TodoToggle(todo.id));

    let del = row([icon("f-dismiss", 14.0).color(MUTED)])
        .size(28.0, 28.0)
        .radius(8.0)
        .hover(WHITE.alpha(0.14))
        .center()
        .button(t!("Xoá việc", "Delete task"), Action::TodoRemove(todo.id));

    let focus = row([icon("f-weather-moon", 16.).color(cx.theme().accent_light)])
        .size(30., 30.)
        .center()
        .radius(8.)
        .hover(WHITE.alpha(0.14))
        .button(t!("Tập trung 25 phút", "Focus for 25 min"), Action::FocusTodo(todo.id));
    row([Some(toggle), (!todo.done).then_some(focus), Some(del)].into_iter().flatten().collect::<Vec<_>>())
        .h(Len::Px(44.0))
        .pad(12.0, 0.0, 8.0, 0.0)
        .gap(4.0)
        .radius(14.0)
        .hover(TILE)
        .key(Key::at("todo", todo.id), Motion::Slide)
}

// ---- Trang Thông báo ----

fn page_notices(cx: &Cx, max_h: f32) -> Node<Action> {
    let right = unread(cx).map(|n| {
        let read = super::small_button(t!("Đã đọc tất cả", "Mark all read"), Action::NoticesRead);
        row([text(n, 14.0, 500).color(MUTED), read]).gap(10.0)
    });
    let header = sub_header_with(t!("Thông báo", "Notifications"), right);

    if cx.app.notices.is_empty() {
        return sub_page("notices", header, vec![empty_state(t!("Không có thông báo", "No notifications"))], 2.0, max_h);
    }

    let now = cx.app.unix();
    let mut items: Vec<Node<Action>> = cx.app.notices.iter().map(|n| notice_row(cx, n, now)).collect();
    let clear = row([super::small_button(t!("Xoá tất cả", "Clear all"), Action::NoticesClear)]).justify(Align::Center);
    items.push(clear.w(Len::Fill(1.0)).pad(0.0, 10.0, 0.0, 0.0));

    sub_page("notices", header, items, 2.0, max_h)
}

/// Tin chưa đọc có chấm màu nhấn ở góc icon, tin đã đọc thì mờ đi.
fn notice_row(cx: &Cx, n: &Notice, now: i64) -> Node<Action> {
    let unread = cx.app.is_unread(n);
    let inner_pic = match &n.icon {
        Some(p) => pic(p, 25.0, 25.0),
        None => Node::new(Kind::Space).size(25.0, 25.0),
    };
    let icon_box = row([inner_pic])
        .size(38.0, 38.0)
        .bg(WHITE.alpha(0.12))
        .radius(11.0)
        .center();
    let dot = Node::new(Kind::Space).size(8.0, 8.0).bg(cx.theme().accent).radius(4.0);
    let icon_box = if unread {
        stack([icon_box, row([dot]).size(38.0, 38.0).justify(Align::End).align(Align::Start)])
    } else {
        icon_box.opacity(0.7)
    };

    let title = if n.title.is_empty() { &n.app } else { &n.title };
    let mut info_kids = vec![ellipsis(title, 14.0, 600).color(if unread { WHITE } else { WHITE.alpha(0.7) })];
    if !n.body.trim().is_empty() {
        info_kids.push(ellipsis(&n.body, 13.0, 500).color(MUTED));
    }
    let info = col(info_kids).gap(0.0).grow();

    let close = row([icon("f-dismiss", 11.0).color(MUTED)])
        .size(28.0, 28.0)
        .center()
        .radius(9.0)
        .hover(WHITE.alpha(0.14))
        .button(tf!("Đóng thông báo: {title}", "Dismiss: {title}"), Action::NoticeClose(n.id));
    let ago = ellipsis(short_ago(n.at, now), 13.0, 500).color(MUTED).max_w(110.0);
    let head = row([icon_box, info, row([ago, close]).gap(4.0)])
    .gap(11.0)
    .pad(0.0, 8.0, 0.0, 8.0)
    .radius(12.0)
    .hover(WHITE.alpha(0.08))
    .key(Key::at("notice", n.id), Motion::Slide)
    .button(title, Action::NoticeClick(n.id));
    if n.toast.buttons.is_empty() || matches!(cx.app.open, Some(pilune_core::app::Open { place: Place::Panel(Page::Reply(_)), .. })) {
        head
    } else {
        col([head, notice_buttons(cx, n)]).pad(0.,0.,0.,10.)
    }
}

fn notice_buttons(cx: &Cx, n: &Notice) -> Node<Action> {
    let mut rows = Vec::new();
    for (group,buttons) in n.toast.buttons.chunks(3).enumerate() {
        let mut kids = Vec::new();
        for (i,b) in buttons.iter().enumerate() {
            let color = match b.style.as_str() {
                "Success" => pilune_core::color::OK,
                "Critical" => BAD,
                _ => WHITE,
            };
            let label = if cx.app.sending == Some(n.id) { "…" }
                else if b.input.is_some() && !matches!(cx.app.open, Some(pilune_core::app::Open { place: Place::Panel(Page::Reply(_)), .. })) {
                    t!("Trả lời…","Reply…")
                } else { &b.label };
            kids.push(row([ellipsis(label,13.,600).color(color).max_w(118.)]).center().grow().h(Len::Px(35.)).radius(11.)
                .bg(color.alpha(0.12)).hover(color.alpha(0.21))
                .button(label, Action::NoticeButton(n.id,group*3+i)));
        }
        rows.push(row(kids).gap(6.));
    }
    col(rows).gap(6.)
}

fn reply(cx: &Cx, id: u32, max_h: f32) -> Node<Action> {
    let Some(n) = cx.app.notices.iter().find(|n| n.id==id) else { return empty_state(t!("Đã đóng","Dismissed")); };
    let mut items = vec![notice_row(cx,n,cx.app.unix())];
    for (i,field) in n.toast.inputs.iter().take(5).enumerate() {
        let value = cx.app.reply_values.get(i).unwrap_or(&field.initial);
        if !field.choices.is_empty() {
            let name = field.choices.iter().find(|(v,_)| v==value).map_or("",|(_,s)|s.as_str());
            items.push(row([ellipsis(&field.hint,13.,500).color(MUTED),ellipsis(name,14.,600).grow(),icon("f-chevron-right",14.)])
                .gap(8.).h(Len::Px(38.)).pad(12.,0.,12.,0.).bg(TILE).radius(12.)
                .button(name, Action::NoticeSelect(i)));
            continue;
        }
        let edit: [fn(String)->Action;5] = [
            |s| Action::NoticeEdit(0,s,false), |s| Action::NoticeEdit(1,s,false), |s| Action::NoticeEdit(2,s,false),
            |s| Action::NoticeEdit(3,s,false), |s| Action::NoticeEdit(4,s,false),
        ];
        let send: [fn(String)->Action;5] = [
            |s| Action::NoticeEdit(0,s,true), |s| Action::NoticeEdit(1,s,true), |s| Action::NoticeEdit(2,s,true),
            |s| Action::NoticeEdit(3,s,true), |s| Action::NoticeEdit(4,s,true),
        ];
        let hint = if field.hint.is_empty() { t!("Trả lời…","Reply…") } else { &field.hint };
        let input = Node::new(Kind::Input {
            hint: hint.into(), style: TextStyle::new(14.,500), make: send[i],
            live: Some(pilune_ui::node::Live { value:value.clone(), turn:id, typed:edit[i], nav: |_| None }), secret:false
        }).grow().color(MUTED).h(Len::Px(40.)).align(Align::Center).key(Key::at("reply-input",u64::from(id)*5+i as u64),Motion::Slide);
        items.push(row([input]).pad(12.,0.,12.,0.).bg(TILE).radius(12.));
    }
    items.push(notice_buttons(cx,n));
    col(items).gap(9.).pad(18.,8.,18.,18.).max_h(max_h).scroll().w(Len::Px(PANEL_W))
}

// ---- Ô và trang Kệ file ----

/// Có gì để xếp hoặc đã lưu gì rồi thì mới hiện ô này.
fn has_layouts(cx: &Cx) -> bool {
    !cx.app.saved.layouts.is_empty() || cx.app.windows_on(cx.monitor) >= 2
}

fn tile_layouts(cx: &Cx) -> Node<Action> {
    let saved = &cx.app.saved.layouts;
    let val = match saved.last() {
        Some(l) => ellipsis(&l.name, 16.0, 600).color(WHITE).grow(),
        None => ellipsis(t!("Xếp cửa sổ", "Arrange windows"), 16.0, 500).color(MUTED).grow(),
    };
    tile_frame(
        "f-layout-column-two-split-right",
        t!("Bố cục", "Layouts"),
        (saved.len() > 1).then(|| saved.len().to_string()),
        row([val]).h(Len::Px(20.0)),
        t!("Bố cục cửa sổ", "Window layouts"),
        Action::Open(Place::Panel(Page::Layouts)),
    )
}

fn page_layouts(cx: &Cx, max_h: f32) -> Node<Action> {
    let undo = cx.app.layout.undo.then(|| {
        row([text(t!("Hoàn tác", "Undo"), 14.0, 500).color(WHITE)])
            .h(Len::Px(28.0))
            .pad(10.0, 0.0, 10.0, 0.0)
            .center()
            .radius(9.0)
            .bg(WHITE.alpha(0.12))
            .hover(WHITE.alpha(0.18))
            .button(t!("Đưa cửa sổ về chỗ cũ", "Restore positions"), Action::Layout(Do::Undo))
    });
    let ready = cx.app.windows_on(cx.monitor) > 0;
    let grids = Grid::ALL.map(|g| {
        let tile = col([mini(g), ellipsis(g.name(), 12.0, 500).color(MUTED)])
            .grow()
            .h(Len::Px(86.0))
            .gap(9.0)
            .center()
            .align(Align::Center)
            .bg(TILE)
            .radius(14.0);
        if ready { tile.hover(WHITE.alpha(0.13)).button(g.name(), Action::Layout(Do::Grid(g))) } else { tile.opacity(0.45) }
    });

    let mut items = vec![row(grids).gap(8.0), Node::new(Kind::Space).size(1.0, 14.0)];
    items.extend(cx.app.saved.layouts.iter().map(|l| layout_row(cx, l)));
    let input = input_bar("f-add", t!("Đặt tên để nhớ chỗ các cửa sổ lúc này", "Name this layout to save window positions"), |s| Action::Layout(Do::Save(s)));
    page_with_input("layouts", sub_header_with(t!("Bố cục cửa sổ", "Window layouts"), undo), items, None, input, max_h)
}

/// Hình nhỏ của một kiểu xếp, tỉ lệ 16:10.
fn mini(grid: Grid) -> Node<Action> {
    const W: f32 = 54.0;
    const H: f32 = 34.0;
    let pane = |c: &Cell| {
        let r = place(*c, Rect { x: 0, y: 0, w: W as i32 + 4, h: H as i32 + 4 }, 2);
        row([Node::new(Kind::Space).size(r.w as f32, r.h as f32).bg(WHITE.alpha(if c[0] + c[1] == 0.0 { 0.85 } else { 0.35 })).radius(3.0)])
            .size(W, H)
            .pad(r.x as f32 - 2.0, r.y as f32 - 2.0, 0.0, 0.0)
            .align(Align::Start)
    };
    stack(grid.cells().iter().map(pane).collect::<Vec<_>>()).size(W, H)
}

fn layout_row(cx: &Cx, l: &Layout) -> Node<Action> {
    let mut icons: Vec<Node<Action>> = Vec::new();
    let mut seen: Vec<&str> = Vec::new();
    for seat in &l.seats {
        if seen.contains(&seat.app.as_str()) || seen.len() == 6 {
            continue;
        }
        seen.push(&seat.app);
        let id = cx.app.seat_app(seat);
        let entry = cx.app.apps.iter().find(|a| Some(a.id.as_str()) == id);
        icons.extend(entry.and_then(|a| a.icon.as_ref()).map(|p| pic(p, 20.0, 20.0)));
    }
    let main = row([ellipsis(&l.name, 14.0, 600).color(WHITE).grow(), row(icons).gap(5.0)])
        .h(Len::Px(44.0))
        .gap(12.0)
        .grow()
        .button(&l.name, Action::Layout(Do::Use(l.id)));
    let del = row([icon("f-dismiss", 14.0).color(MUTED)])
        .size(28.0, 28.0)
        .radius(8.0)
        .hover(WHITE.alpha(0.14))
        .center()
        .button(t!("Bỏ bố cục", "Remove layout"), Action::Layout(Do::Remove(l.id)));
    row([main, del])
        .h(Len::Px(44.0))
        .pad(12.0, 0.0, 8.0, 0.0)
        .gap(8.0)
        .radius(14.0)
        .hover(TILE)
        .key(Key::at("layout", l.id), Motion::Slide)
}

fn tile_shelf(cx: &Cx) -> Node<Action> {
    let items = &cx.app.shelf;
    let right = (!items.is_empty()).then(|| tf!("{} file", "{} files", items.len()));
    let val = match items.first() {
        Some(f) => row([ellipsis(&f.name, 16.0, 600).color(WHITE).grow()]).h(Len::Px(20.0)),
        None => row([ellipsis(t!("Chưa có file nào", "No files yet"), 16.0, 500).color(MUTED).grow()]).h(Len::Px(20.0)),
    };
    tile_frame(
        "f-folder",
        t!("Kệ file", "File shelf"),
        right,
        val,
        t!("Kệ file", "File shelf"),
        Action::Open(Place::Panel(Page::Shelf)),
    )
}

fn page_shelf(cx: &Cx, max_h: f32) -> Node<Action> {
    let list = &cx.app.shelf;
    let clear = (!list.is_empty()).then(|| {
        row([
            Node::new(Kind::Space).size(4.0, 1.0),
            text(t!("Bỏ hết", "Clear"), 14.0, 500).color(MUTED),
            Node::new(Kind::Space).size(4.0, 1.0),
        ])
        .h(Len::Px(28.0))
        .center()
        .radius(9.0)
        .hover(WHITE.alpha(0.10))
        .button(t!("Bỏ hết", "Clear"), Action::ShelfClear)
    });
    let header = sub_header_with(t!("Kệ file", "File shelf"), clear);

    if list.is_empty() {
        return sub_page(
            "shelf",
            header,
            vec![empty_state(t!("Kéo file thả vào pill để cất tạm ở đây", "Drop files on the pill to keep them here"))],
            2.0,
            max_h,
        );
    }

    let mut items: Vec<Node<Action>> = list.iter().map(shelf_row).collect();
    items.push(Node::new(Kind::Space).size(1.0, 12.0));
    let foot_style = TextStyle {
        font: Default::default(),
        size: 13.0,
        weight: 500,
        spacing: 0.0,
        line: 1.25,
        lines: 2,
    };
    items.push(
        Node::new(Kind::Text(
            t!("Chỉ nhớ đường dẫn, không chép file. Kéo dòng ra ngoài để thả vào app khác", "Only paths are saved. Drag a row into another app to share the file").into(),
            foot_style,
        ))
        .color(MUTED),
    );

    let page = sub_page("shelf", header, items, 2.0, max_h);
    let Some(path) = &cx.app.shelf_menu else { return page };
    let Some(file) = list.iter().find(|item| &item.path == path) else { return page };
    let entry = |ic: &'static str, label: &'static str, action| {
        row([icon(ic, 16.).color(MUTED), text(label, 13., 500)])
            .gap(10.).pad(10.,0.,10.,0.).h(Len::Px(32.)).radius(8.)
            .hover(WHITE.alpha(0.1)).button(label, action)
    };
    let mut actions = vec![
        entry("f-open",t!("Mở", "Open"),Action::ShelfOpen(path.clone())),
        entry("f-folder-open",t!("Mở vị trí file", "Open file location"),Action::ShelfReveal(path.clone())),
    ];
    if file.size.is_some() && path.rsplit_once('.').is_some_and(|(_,ext)|matches!(ext.to_ascii_lowercase().as_str(),"jpg"|"jpeg"|"png"|"bmp"|"webp"|"tif"|"tiff"|"heic")){
        actions.push(entry("f-image",t!("Thu nhỏ ảnh","Resize image"),Action::Image(pilune_core::snap::Source::File(path.clone()))));
    }
    if file.size.is_some() {
        actions.push(entry("f-layer",t!("Xếp theo luật", "Sort by rule"),Action::Sort(pilune_core::sort::Do::SortShelfFile(path.clone()))));
    }
    actions.push(entry("f-dismiss",t!("Bỏ khỏi kệ", "Remove"),Action::ShelfRemove(path.clone())));
    let menu = col(actions).pad(6.,6.,6.,6.).w(Len::Px(194.)).radius(12.).bg(cx.theme().surface.menu);
    let close = space().w(Len::Fill(1.)).h(Len::Fill(1.))
        .on(Gesture::Click,Action::ShelfMenu(None)).on(Gesture::Right,Action::ShelfMenu(None));
    stack([page, close.over(), row([menu]).pad(122., 28., 0., 0.).over()]).w(Len::Px(PANEL_W))
}

fn shelf_row(item: &ShelfItem) -> Node<Action> {
    let inner = match &item.icon {
        Some(p) => pic(p, 26.0, 26.0),
        None => icon("f-document", 18.0).color(MUTED),
    };
    let icon_box = row([inner])
        .size(36.0, 36.0)
        .bg(WHITE.alpha(0.10))
        .radius(10.0)
        .center();

    let sub = if !item.exists {
        if item.folder.is_empty() {
            t!("Không còn trên máy", "Missing").to_string()
        } else {
            tf!("Không còn · {}", "Missing · {}", item.folder)
        }
    } else if let Some(sz) = item.size {
        if item.folder.is_empty() {
            fmt::bytes(sz)
        } else {
            format!("{} · {}", fmt::bytes(sz), item.folder)
        }
    } else if item.folder.is_empty() {
        t!("Thư mục", "Folder").to_string()
    } else {
        tf!("Thư mục · {}", "Folder · {}", item.folder)
    };

    let info = col([
        ellipsis(&item.name, 14.0, 600).color(WHITE),
        ellipsis(sub, 13.0, 500).color(MUTED),
    ])
    .gap(1.0)
    .grow();

    let mut main = row([icon_box, info]).h(Len::Px(52.0)).gap(12.0).grow();
    if item.exists {
        main = main
            .button(&item.name, Action::ShelfOpen(item.path.clone()))
            .on(Gesture::Right, Action::ShelfMenu(Some(item.path.clone())))
            .drag_file(item.path.clone());
    } else {
        main = main.opacity(0.45);
    }

    let mut reveal = row([icon("f-folder-open", 15.0).color(MUTED)])
        .size(28.0, 28.0)
        .radius(8.0)
        .hover(WHITE.alpha(0.14))
        .center()
        .button(t!("Mở thư mục", "Open folder"), Action::ShelfReveal(item.path.clone()))
        .tip(t!("Mở thư mục", "Open folder"));
    if !item.exists {
        reveal = reveal.opacity(0.45);
    }

    let del = row([icon("f-dismiss", 14.0).color(MUTED)])
        .size(28.0, 28.0)
        .radius(8.0)
        .hover(WHITE.alpha(0.14))
        .center()
        .button(t!("Bỏ khỏi kệ", "Remove"), Action::ShelfRemove(item.path.clone()))
        .tip(t!("Bỏ khỏi kệ", "Remove"));

    row([main, reveal, del])
        .h(Len::Px(52.0))
        .pad(10.0, 0.0, 8.0, 0.0)
        .gap(4.0)
        .radius(14.0)
        .hover(TILE)
        .key(Key::at("shelf", &item.path), Motion::Slide)
}

fn context(cx: &Cx, a: &Agent) -> Option<Node<Action>> {
    let &(used, limit) = cx.app.contexts.get(&a.id)?;
    let tip = pilune_core::agents::token_label(used, limit);
    let Some(max) = limit.filter(|&n| n > 0) else {
        return Some(text(tip, 12.0, 500).color(MUTED));
    };
    let value = (used as f32 / max as f32).min(1.0);
    let color = if value >= 0.8 {
        pilune_core::color::WARN
    } else {
        cx.theme().accent
    };
    Some(
        row([
            shape(
                Shape::Ring {
                    radius: 8.0,
                    width: 2.5,
                    value,
                    color,
                    track: WHITE.alpha(0.15),
                },
                Len::Px(20.0),
                Len::Px(20.0),
            )
            .key(Key::at("agent-ring", &a.id), Motion::Value),
            text(format!("{:.0}%", value * 100.0), 12.0, 600).color(color),
        ])
        .gap(4.0)
        .h(Len::Px(28.0))
        .tip(tip),
    )
}

/// Icon của một chỗ dọn. App nào có icon thật thì không tới đây.
fn sweep_icon(name: &str, group: usize) -> &'static str {
    match name {
        "File tạm của bạn" | "File tạm Windows" | "Your temp files" | "Windows temp files" => "k-document-text",
        "Ảnh thu nhỏ" | "Thumbnails" => "k-image",
        "Cache shader" | "Shader cache" => "k-gpu",
        "Báo lỗi app" | "App error reports" => "k-receipt",
        "Thùng rác" | "Recycle bin" => "f-delete",
        "npm" | "Log npm" | "npm logs" => "i-npm",
        "pip" | "uv" => "i-python",
        "Cargo" => "m-rust",
        "Docker" => "i-docker",
        "VS Code" => "i-app-vscode",
        "Cursor" => "i-cursor",
        "Edge" => "i-app-edge",
        "Discord" => "i-app-discord",
        "Spotify" => "i-app-spotify",
        _ => ["f-window", "f-window", "f-code", "f-globe", "f-folder"][group.min(4)],
    }
}

fn sweep(cx: &Cx, max_h: f32) -> Node<Action> {
    use super::{icon_button, small_button};
    use pilune_core::{fmt::bytes, sweep::Do};
    let s = &cx.app.sweep;
    let c = &cx.app.config.cleanup;
    let act = Action::Sweep;
    let accent = cx.theme().accent;
    let check = |yes| {
        if yes {
            row([icon("f-checkmark", 13.).color(BLACK)])
                .size(17., 17.)
                .center()
                .radius(5.)
                .bg(accent)
        } else {
            space().size(17., 17.).radius(5.).bg(WHITE.alpha(0.15))
        }
    };
    let head = sub_header_with(
        t!("Dọn máy", "Clean up PC"),
        Some(if s.busy {
            small_button(t!("Dừng", "Stop"), act(Do::Stop))
        } else {
            small_button(t!("Quét lại", "Rescan"), act(Do::Scan))
        }),
    );
    let selected = || s.rows.iter().filter(|r| r.checked(c));
    let total = selected().map(|r| r.bytes).sum::<u64>();
    let mut list = vec![];
    for d in &cx.app.widgets.machine.drives {
        let take = selected().filter_map(|r| r.drives.get(&d.letter)).sum::<u64>();
        if d.system || take > 0 {
            let scale = 402. / d.total.max(1) as f32;
            let used = d.total.saturating_sub(d.free);
            let bar = row([
                space()
                    .size(used.saturating_sub(take) as f32 * scale, 7.)
                    .bg(WHITE.alpha(0.52)),
                space().size(take.min(used) as f32 * scale, 7.).bg(accent),
            ])
            .grow()
            .bg(WHITE.alpha(0.11))
            .radius(3.5);
            list.push(
                col([
                    bar,
                    text(
                        tf!("Ổ {} còn {} · chọn dọn {}", "{} free: {} · selected: {}",
                            d.letter.trim_end_matches(':'),
                            bytes(d.free),
                            bytes(take)
                        ),
                        13.,
                        500,
                    )
                    .color(MUTED),
                ])
                .gap(7.)
                .pad(0., 3., 0., 8.),
            )
        }
    }
    if let Some((freed, kept)) = s.result {
        list.push(text(tf!("Đã dọn {}", "Freed {}", bytes(freed)), 16., 600).color(accent));
        if kept > 0 {
            list.push(
                text(
                    tf!("Giữ lại {} do đang dùng hoặc đã thay đổi", "Kept {} in use or changed", bytes(kept)),
                    13.,
                    400,
                )
                .color(MUTED),
            )
        }
    } else if s.rows.is_empty() {
        list.push(empty_state(if s.busy {
            t!("Đang quét…", "Scanning…")
        } else if s.halted {
            t!("Đã dừng quét", "Scan stopped")
        } else {
            t!("Không có gì để dọn", "Nothing to clean")
        }))
    }
    if s.error {
        list.push(text(t!("Không quét được phần quản trị", "Admin scan failed"), 13., 500).color(BAD))
    }
    if s.bin_changed {
        list.push(text(t!("Thùng rác đã thay đổi sau khi quét, hãy quét lại", "Recycle bin changed since the scan. Scan again"), 13., 500).color(BAD))
    }
    for (g, title) in [
        "Windows",
        t!("Windows · Quản trị", "Windows · Admin"),
        t!("Lập trình", "Development"),
        t!("Trình duyệt và ứng dụng", "Browsers and apps"),
        t!("Dự án lâu không đụng", "Inactive projects"),
    ]
    .into_iter()
    .enumerate()
    {
        let rows: Vec<_> = s.rows.iter().filter(|r| r.group == g).collect();
        if rows.is_empty() {
            if g == 1 && !s.busy {
                list.push(
                    row([
                        text(t!("Phần cần quyền quản trị", "Requires administrator rights"), 13.5, 500).grow(),
                        small_button(t!("Quét", "Scan"), act(Do::Admin)),
                    ])
                    .align(Align::Center)
                    .pad(0., 8., 0., 8.),
                )
            }
            continue;
        }
        list.push(
            row([check(rows.iter().all(|r| r.checked(c))), text(title, 14., 600)])
                .gap(10.)
                .align(Align::Center)
                .h(Len::Px(36.))
                .button(title, act(Do::Group(g))),
        );
        for r in rows {
            let mut parts = vec![
                check(r.checked(c)),
                cx.app.start.apps.iter()
                    .find(|a| matches!(g,2|3) && a.name.eq_ignore_ascii_case(&r.name))
                    .and_then(|a| cx.app.start.icons.get(&a.id).or_else(||cx.app.apps.iter().find(|x|x.id==a.id)?.icon.as_ref()))
                    .map_or_else(|| icon(sweep_icon(&r.name, g), 18.).color(MUTED), |p| pic(p, 18., 18.)),
                col([
                    ellipsis(&r.name, 14., 500).grow(),
                    ellipsis(&r.note, 12., 400).grow().color(MUTED).tip(&r.note),
                ])
                .grow()
                .gap(2.),
            ];
            parts.push(if r.pending {
                text(t!("đang quét", "scanning"), 12., 400).color(MUTED)
            } else {
                text(bytes(r.bytes), 13., 500)
            });
            let mut cells = vec![
                row(parts)
                    .align(Align::Center)
                    .gap(10.)
                    .grow()
                    .h(Len::Px(46.))
                    .radius(8.)
                    .hover(WHITE.alpha(0.07))
                    .button(&r.name, act(Do::Toggle(r.id.clone()))),
            ];
            let expanded = s.details == r.id;
            // Hàng không có chi tiết vẫn chừa chỗ để cột dung lượng thẳng nhau.
            cells.push(if r.top.is_empty() {
                space().size(28., 28.)
            } else {
                row([icon(if expanded { "f-chevron-up" } else { "f-chevron-down" }, 13.).color(MUTED)])
                    .size(28., 28.)
                    .center()
                    .radius(8.)
                    .hover(WHITE.alpha(0.1))
                    .button(t!("Chi tiết", "Details"), act(Do::Details(r.id.clone())))
            });
            list.push(
                row(cells)
                    .align(Align::Center)
                    .key(Key::at("sweep", &r.id), Motion::Slide),
            );
            if expanded {
                for (n, p) in &r.top {
                    // Đuôi đường dẫn mới là phần phân biệt được, đường dẫn đủ nằm trong chú thích.
                    let mut tail: Vec<_> = p.rsplitn(4, '\\').take(3).collect();
                    tail.reverse();
                    list.push(
                        row([
                            ellipsis(tail.join(" › "), 12., 400).color(MUTED).grow().tip(p),
                            text(bytes(*n), 12., 500).color(MUTED),
                            icon_button("f-folder-open", 14., t!("Mở thư mục", "Open folder"), Action::FileOpen(p.clone())),
                        ])
                        .align(Align::Center)
                        .gap(8.)
                        .pad(55., 2., 0., 2.),
                    )
                }
            }
        }
    }
    let body = col(list)
        .gap(2.)
        .pad(18., 0., 18., 10.)
        .max_h((max_h - 126.).max(40.))
        .scroll()
        .key(Key::at("panel-scroll", "sweep"), Motion::Slide);
    let footer = if s.cleaning {
        col([
            text(tf!("Đang dọn {}", "Cleaning {}", s.progress), 14., 500),
            row([space().size(4.02 * s.fraction as f32, 5.).bg(accent)])
                .grow()
                .bg(TILE),
        ])
        .gap(7.)
    } else {
        let label = if s.busy {
            tf!("Đang quét, đã thấy {}", "Scanning, {} found", bytes(s.rows.iter().map(|r| r.bytes).sum::<u64>()))
        } else if s.until.is_some() {
            tf!("Bấm lần nữa để xoá hẳn {}", "Press again to permanently delete {}", bytes(total))
        } else {
            tf!("Dọn {}", "Clean {}", bytes(total))
        };
        let b = row([text(&label, 14., 600).color(if total > 0 && !s.busy { BLACK } else { MUTED })])
            .grow()
            .h(Len::Px(38.))
            .center()
            .radius(12.);
        if total > 0 && !s.busy {
            b.bg(accent).button(label, act(Do::Clean))
        } else {
            b.bg(TILE)
        }
    };
    let mut kids = vec![head, body];
    // Không còn gì để dọn thì không bày một nút chết "Dọn 0 B".
    kids.push(if s.rows.is_empty() && !s.busy {
        space().h(Len::Px(8.))
    } else {
        col([footer]).pad(18., 8., 18., 16.)
    });
    col(kids).w(Len::Px(PANEL_W))
}
