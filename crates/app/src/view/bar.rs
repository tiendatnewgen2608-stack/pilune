//! Dựng bốn cụm trên thanh (máy tính, hạn mức AI, ứng dụng, trạng thái) và tính chỗ cho từng cụm.

use pilune_core::{t, tf};
use std::sync::{Arc, OnceLock};

use pilune_core::app::{BarItem, Pill};
use pilune_core::color::{BLACK, MUTED, OK, WARN, WHITE};
use pilune_core::config::{Magnify, group_key};
use pilune_core::data::{AppEntry, Battery, Bitmap, Pic, Quota, QuotaKind, QuotaState, Rect, TrayClick, TrayIcon, TrayId};
use pilune_core::msg::{Action, Card, Menu, Place, Tab};
use pilune_core::settings::{self, Part};
use pilune_core::widget::{WidgetId, intern};
use pilune_ui::node::{Align, Fill, Gesture, Key, Kind, Len, Motion, Node, Shape, col, icon, pic, row, shape, stack, text};
use pilune_ui::{RectF, layout};

use super::pill::{LYRIC_ALONE_W, LYRIC_MAX_W, LYRIC_W};
use super::{Cx, digits, key_const, library, speaker_icon, tool_logo, widget, wifi_icon};

const FLOAT_H: f32 = 34.0;

const CLUSTER_GAP: f32 = 6.0;
/// Lề hai đầu của một cụm ở dáng Nổi.
const PAD_X: f32 = 11.0;
const APP_SLOT_W: f32 = 31.0;
const TRAY_ICON_MAX: f32 = 17.0;
/// Cụm app giữ được chừng này ô trước khi nhường chỗ cho các cụm khác cùng bên.
const MIN_APP_SLOTS: usize = 12;
/// Nhóm `Sort` riêng của từng icon app (khác nhóm 0 của các cụm trên thanh).
const APP_SORT_GROUP: u64 = 1;

/// Icon ngay dưới chuột to gấp bấy nhiêu lần.
const ZOOM: f32 = 1.65;
/// Icon cách chuột từ ba ô trở lên thì giữ cỡ thường.
const REACH: f32 = 3.0 * APP_SLOT_W;
/// Khe giữa các icon to nhất hẹp lại bấy nhiêu, để cụm không phình ra tới mức chạm vào pill.
const SQUEEZE: f32 = 6.0;
/// Hàng đứng yên khi icon phóng to, nên icon nở xuống dưới chứ không vượt mép trên của cụm.
const ZOOM_Y: f32 = 3.0;
/// Hàng icon nằm trong khung cao hơn cụm, đủ cho icon to nhất thò xuống.
pub const DOCK_H: f32 = 54.0;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Cluster {
    Machine,
    Quota,
    Apps,
    Status,
    Project,
    GitHub,
    /// Góc trái: ảnh thu nhỏ của hình nền.
    Walls,
    /// Tiện ích vẽ bằng mặt chung, có sẵn hoặc của plugin.
    Widget(WidgetId),
}

impl Cluster {
    /// Tên trong mục `[bar]` của file cấu hình.
    pub fn id(self) -> &'static str {
        match self {
            Cluster::Machine => "machine",
            Cluster::Quota => "quota",
            Cluster::Apps => "apps",
            Cluster::Status => "status",
            Cluster::Project => "project",
            Cluster::GitHub => "github",
            Cluster::Walls => "wallpaper",
            Cluster::Widget(id) => id,
        }
    }

    pub fn of(id: WidgetId) -> Self {
        const DRAWN: [Cluster; 7] = [
            Cluster::Machine,
            Cluster::Quota,
            Cluster::Apps,
            Cluster::Status,
            Cluster::Project,
            Cluster::GitHub,
            Cluster::Walls,
        ];
        DRAWN.into_iter().find(|c| c.id() == id).unwrap_or(Cluster::Widget(id))
    }

    /// Có gì để hiện.
    pub(super) fn shows(self, cx: &Cx) -> bool {
        if !cx.app.cluster_enabled(cx.monitor, self.id()) {
            return false;
        }
        match self {
            Cluster::Quota => !visible_quotas(cx).is_empty(),
            Cluster::Project => cx.app.coding.project.is_some(),
            Cluster::GitHub => cx.app.coding.github.is_some() || !cx.app.coding.commits.days.is_empty(),
            Cluster::Walls => cx.theme().thumb.is_some(),
            Cluster::Widget(id) => widget::has(cx, id),
            Cluster::Machine | Cluster::Apps | Cluster::Status => true,
        }
    }
}

/// Khoá của nút mũi tên mở khay ẩn, để tầng cửa sổ biết vị trí thả thẻ khay.
pub const ARROW: Key = key_const("tray-arrow");

/// Khoá của một icon đã ghim trên thanh, để tầng cửa sổ biết vị trí báo cho app.
pub fn tray_key(id: TrayId) -> Key {
    Key::at("tray", id)
}

/// Dải mờ cao 32 px phủ suốt mép màn hình khi thanh ở dáng Notch.
pub fn notch_bar(cx: &Cx, screen_w: f32) -> Node<Action> {
    let theme = cx.theme();
    let fill = match &theme.strip {
        Some(p) => Fill::Pic(p[usize::from(cx.below())].clone()),
        None => Fill::Color(theme.surface.notch_strip),
    };
    Node::new(Kind::Space).size(screen_w, bar_h(cx)).fill(fill).wheel(bar_wheel)
}

pub(crate) fn bar_wheel(steps: i32) -> Action {
    wheel(None, steps)
}

fn wheel(id: Option<String>, steps: i32) -> Action {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_SHIFT};
    // SAFETY: Đọc trạng thái phím trong luồng xử lý sự kiện chuột.
    unsafe {
        Action::BarWheel(id, steps, GetKeyState(i32::from(VK_CONTROL.0)) < 0, GetKeyState(i32::from(VK_SHIFT.0)) < 0)
    }
}

/// Dựng cây giao diện của một cụm trên thanh. Cầm vào đâu cũng kéo được cả cụm; riêng hình nền đứng yên ở góc trái.
pub fn cluster(cx: &Cx, c: Cluster) -> Node<Action> {
    let n = body(cx, c).wheel(bar_wheel);
    match c {
        Cluster::Walls => n.on(Gesture::Right, Action::Open(Place::Menu(Menu::Cluster(c.id())))),
        _ => movable(n, c.id()).on(Gesture::Right, Action::Open(Place::Menu(Menu::Cluster(c.id())))),
    }
}

/// Cho kéo `n` như cụm `id` trên thanh.
pub fn movable(n: Node<Action>, id: WidgetId) -> Node<Action> {
    n.sort(settings::code(id), Some(|id, step| Action::Settings(settings::Do::Sort { id, step, bar: true })))
}

fn body(cx: &Cx, c: Cluster) -> Node<Action> {
    match c {
        Cluster::Machine => cluster_machine(cx),
        Cluster::Quota => cluster_quota(cx),
        Cluster::Apps => cluster_apps(cx),
        Cluster::Status => cluster_status(cx),
        Cluster::Project => island(cx, library::project_cluster(cx), PAD_X, 7.0),
        Cluster::GitHub => island(cx, library::github_cluster(cx), PAD_X, 7.0),
        Cluster::Walls => island(cx, library::walls_cluster(cx), 4.0, 4.0),
        Cluster::Widget(id) => island(cx, widget::cluster(cx, id).unwrap_or_else(|| row([])), PAD_X, 7.0),
    }
}

/// Bề rộng cụm app lúc đứng yên với `visible` ô app trong tổng `total` app.
fn apps_width(cx: &Cx, pad: f32, total: usize, visible: usize) -> f32 {
    let slots = 1 + visible + usize::from(visible < total);
    2.0 * pad + slots as f32 * slot_width(cx)
}

/// Số ô app tối đa vừa trong bề rộng `room` (chừa ô logo Windows và nút "…" nếu chưa hiện hết).
fn fit_apps(cx: &Cx, pad: f32, total: usize, room: f32) -> usize {
    if room + 0.01 >= apps_width(cx, pad, total, total) {
        return total;
    }
    let slots = ((room + 0.01 - 2.0 * pad) / slot_width(cx)).floor().max(0.0) as usize;
    slots.saturating_sub(2).min(total)
}

/// Tính số ô app được hiện trên thanh từ chỗ còn lại. Cụm app giữ được 12 ô (và mọi app ghim)
/// thì mới xét tới cụm khác; thiếu chỗ thì app chưa ghim ngoài 12 ô vào nút "…" trước rồi mới ẩn cụm khác.
pub fn apps_limit(cx: &Cx, screen_w: f32, pill_w: f32) -> usize {
    app_space(cx, screen_w, pill_w).0
}

fn app_space(cx: &Cx, screen_w: f32, pill_w: f32) -> (usize, f32) {
    // Pill nhạc hẹp lại theo tên bài, nhưng đổi bài không được làm số icon app nhảy theo.
    let pill_w = if matches!(cx.app.pill, Pill::Media(_)) { pill_w.max(LYRIC_W) } else { pill_w };
    let apps_list = cx.app.slots_on(cx.monitor);
    let total = apps_list.len();
    if total == 0 { return (0, 0.); }
    let fit = |room: f32| {
        let cap = fit_apps(cx, apps_pad(cx), total, room);
        let leftover = room - apps_width(cx, apps_pad(cx), total, total);
        (cap, leftover.max(0.))
    };
    let notch = cx.notch();
    let bar_h = bar_h(cx);
    let edge = if notch { 8.0 } else { 14.0 };
    let pill_gap = if notch { 13.0 } else { 14.0 };
    let pad = apps_pad(cx);
    if cx.apart() {
        let still = Cx { pointer: None, apps_cap: None, ..*cx };
        let (left, right) = sides(&still);
        let (from, to) = span(&still, screen_w, &left, &right);
        let others = left.iter().chain(&right).filter(|&&c| c != Cluster::Apps);
        let least = apps_width(cx, pad, total, apps_kept(cx, &apps_list));
        let mut used = 0.0;
        for &c in others {
            let need = CLUSTER_GAP + measure_still(&still, c, screen_w, bar_h);
            if least + used + need <= to - from + 0.01 {
                used += need;
            }
        }
        return fit((to - from - used).max(0.0));
    }
    let pill_span = pill_w.ceil();
    let pill_left = (screen_w - pill_span) * 0.5;
    let pill_right = pill_left + pill_span;

    let still = Cx { pointer: None, apps_cap: None, ..*cx };
    let side = |list: &[String]| -> Vec<Cluster> {
        list.iter().map(|id| Cluster::of(intern(id))).filter(|c| c.shows(&still)).collect()
    };
    let (left_side, right_side) = (side(&cx.app.config.bar.left), side(&cx.app.config.bar.right));
    let status_in_corner = !left_side.contains(&Cluster::Status) && !right_side.contains(&Cluster::Status);

    let (rem, after): (f32, Vec<Cluster>) = if let Some(pos) = right_side.iter().position(|&c| c == Cluster::Apps) {
        let side_room = if status_in_corner {
            let sw = measure_still(&still, Cluster::Status, screen_w, bar_h);
            let sx = (screen_w - edge - sw).max(pill_right + pill_gap);
            (sx - (pill_right + pill_gap) - CLUSTER_GAP).max(0.0)
        } else {
            ((screen_w - edge) - (pill_right + pill_gap)).max(0.0)
        };
        let before: f32 = right_side[..pos]
            .iter()
            .map(|&c| measure_still(&still, c, screen_w, bar_h) + CLUSTER_GAP)
            .sum();
        ((side_room - before).max(0.0), right_side[pos + 1..].to_vec())
    } else if left_side.contains(&Cluster::Apps) {
        let side_room = ((pill_left - pill_gap) - edge).max(0.0);
        let has_walls = left_side.contains(&Cluster::Walls);
        let inner: Vec<Cluster> = left_side.into_iter().rev().filter(|&c| c != Cluster::Walls).collect();
        let pos = inner.iter().position(|&c| c == Cluster::Apps).unwrap_or(0);
        let before: f32 = inner[..pos]
            .iter()
            .map(|&c| measure_still(&still, c, screen_w, bar_h) + CLUSTER_GAP)
            .sum();
        let mut after = inner[pos + 1..].to_vec();
        if has_walls {
            after.push(Cluster::Walls);
        }
        ((side_room - before).max(0.0), after)
    } else {
        return (MIN_APP_SLOTS.min(total), 0.);
    };

    let guaranteed_w = apps_width(cx, pad, total, apps_kept(cx, &apps_list));

    let mut after_used = 0.0;
    for c in after {
        let need = CLUSTER_GAP + measure_still(&still, c, screen_w, bar_h);
        if guaranteed_w + after_used + need <= rem + 0.01 {
            after_used += need;
        } else {
            break;
        }
    }
    fit((rem - after_used).max(0.0))
}

/// Số ô không bao giờ phải nhường chỗ cho cụm khác: mọi app ghim và nhóm, ít nhất [`MIN_APP_SLOTS`].
fn apps_kept(cx: &Cx, items: &[BarItem<'_>]) -> usize {
    let pins = cx.app.config.apps.pinned.as_deref().unwrap_or(&[]);
    let pinned = items.iter().filter(|i| i.is_pinned(pins)).count();
    pinned.max(MIN_APP_SLOTS).min(items.len())
}

/// Các cụm có gì để hiện ở bên trái và bên phải pill, không kể hình nền.
fn sides(cx: &Cx) -> (Vec<Cluster>, Vec<Cluster>) {
    let side = |list: &[String]| -> Vec<Cluster> {
        let all = list.iter().map(|id| Cluster::of(intern(id)));
        all.filter(|c| *c != Cluster::Walls && c.shows(cx)).collect()
    };
    (side(&cx.app.config.bar.left), side(&cx.app.config.bar.right))
}

/// Khoảng trống giữa hình nền ở góc trái và cụm trạng thái ở góc phải, khi thanh không có pill.
fn span(cx: &Cx, screen_w: f32, left: &[Cluster], right: &[Cluster]) -> (f32, f32) {
    let edge = if cx.notch() { 8.0 } else { 14.0 };
    let walls = cx.app.config.bar.left.iter().any(|id| id == Cluster::Walls.id()) && Cluster::Walls.shows(cx);
    let corner = !left.contains(&Cluster::Status) && !right.contains(&Cluster::Status);
    let taken = |c, yes: bool| if yes { measure_still(cx, c, screen_w, bar_h(cx)) + CLUSTER_GAP } else { 0.0 };
    (edge + taken(Cluster::Walls, walls), screen_w - edge - taken(Cluster::Status, corner))
}

/// Thanh không có pill ở giữa: các cụm đứng liền nhau thành một hàng giữa màn hình, như Dock.
fn joined(cx: &Cx, screen_w: f32) -> Vec<(Cluster, RectF)> {
    let (y, h) = (cx.bar_gap(), bar_h(cx));
    let edge = if cx.notch() { 8.0 } else { 14.0 };
    let place = |c, x, w| (c, RectF { x, y, w, h });
    let width = |c: Cluster| layout(cx.ink, &cluster(cx, c), screen_w, h).rect.w;
    let (left, right) = sides(cx);
    let (from, to) = span(cx, screen_w, &left, &right);
    let mut out = Vec::with_capacity(left.len() + right.len() + 2);
    if from > edge {
        out.push(place(Cluster::Walls, edge, width(Cluster::Walls)));
    }
    let mut middle = left.len();
    let mut row: Vec<(Cluster, f32)> =
        left.into_iter().chain(right).map(|c| (c, measure_still(cx, c, screen_w, h))).collect();
    let total = |row: &[(Cluster, f32)]| row.iter().map(|c| c.1 + CLUSTER_GAP).sum::<f32>() - CLUSTER_GAP;
    // Không đủ chỗ thì bỏ dần từ ngoài cùng, bên đang rộng hơn bỏ trước. Hàng app và cụm trạng thái ở lại sau cùng.
    while row.len() > 1 && total(&row) > to - from + 0.01 {
        let stays = |c: &(Cluster, f32)| matches!(c.0, Cluster::Apps | Cluster::Status);
        let wider_left = total(&row[..middle]) >= total(&row[middle..]);
        let (first, last) = (row.iter().position(|c| !stays(c)), row.iter().rposition(|c| !stays(c)));
        let at = match (first, last) {
            (Some(a), Some(b)) => if wider_left && a < middle { a } else { b },
            _ => row.len() - 1,
        };
        row.remove(at);
        middle -= usize::from(at < middle);
    }
    let whole = total(&row);
    let mut x = ((screen_w - whole) * 0.5).clamp(from, (to - whole).max(from));
    for (c, w) in row {
        out.push(place(c, x, w));
        x += w + CLUSTER_GAP;
    }
    if !out.iter().any(|p| p.0 == Cluster::Status) {
        let w = width(Cluster::Status);
        out.push(place(Cluster::Status, screen_w - edge - w, w));
    }
    out
}

fn bar_pill_w(cx: &Cx) -> f32 {
    layout(cx.ink, &super::pill(cx), cx.screen_w(), 100.0).rect.w
}

/// Tính vị trí từng cụm trên thanh, tự bỏ cụm không đủ chỗ và không bao giờ để cụm chồng lên pill.
///
/// `pill_w` là bề rộng đo được của [`super::pill`]. Ở dáng Notch, `pill_w` đã gồm hai vai cong 9 px.
pub fn bar(cx: &Cx, screen_w: f32, pill_w: f32) -> Vec<(Cluster, RectF)> {
    let cap = cx.apps_cap.unwrap_or_else(|| apps_limit(cx, screen_w, pill_w));
    let cx = &Cx { apps_cap: Some(cap), ..*cx };
    // Cụm nào có mặt là do lúc icon đứng yên quyết định. Xét theo lúc phóng to thì hàng app vừa chạm chuột đã mất chỗ.
    let mut out = still(&Cx { pointer: None, ..*cx }, screen_w, pill_w);
    spread(cx, screen_w, &mut out, cx.pointer);
    out
}

fn spread(cx: &Cx, screen_w: f32, out: &mut [(Cluster, RectF)], pointer: Option<f32>) {
    let apps = out.iter().find(|p| p.0 == Cluster::Apps).map(|p| p.1);
    if let (Some(p), Some(apps)) = (pointer, apps) {
        // Hàng app nở ra hai phía quanh chuột, các cụm cùng bên dạt theo.
        let most = zoom_most(cx);
        let (before, after) = (push(cx, p, most), push(cx, apps.w - 2.0 * apps_pad(cx) - p, most));
        let moving = beside_apps(cx, screen_w, apps);
        for (c, r) in out.iter_mut().filter(|p| moving(p)) {
            r.x += if r.x > apps.x { after } else { -before };
            if *c == Cluster::Apps {
                r.w += before + after;
            }
        }
    }
}

/// Cụm nào dạt theo khi hàng app nở ra: cùng bên pill với nó và không nằm cố định ở góc.
fn beside_apps<'a>(cx: &'a Cx, screen_w: f32, apps: RectF) -> impl Fn(&(Cluster, RectF)) -> bool + 'a {
    let corner = cx.app.side_of(settings::STATUS_ID).is_none();
    let side = move |r: &RectF| cx.apart() || r.x > screen_w * 0.5;
    let same = side(&apps);
    move |(c, r)| *c != Cluster::Walls && (*c != Cluster::Status || !corner) && side(r) == same
}

/// Hàng app nở thêm được bao nhiêu về mỗi phía mà không chạm pill, cụm ở góc hay mép màn hình.
fn dock_room(cx: &Cx, screen_w: f32, pill_w: f32, places: &[(Cluster, RectF)], apps: RectF) -> f32 {
    let moving = beside_apps(cx, screen_w, apps);
    let group = || places.iter().filter(|p| moving(p)).map(|p| p.1);
    let first = group().map(|r| r.x).fold(apps.x, f32::min);
    let last = group().map(|r| r.x + r.w).fold(apps.x + apps.w, f32::max);
    let edge = if cx.notch() { 8.0 } else { 14.0 };
    let (mut from, mut to) = (edge, screen_w - edge);
    for (_, r) in places.iter().filter(|p| !moving(p)) {
        if r.x > last {
            to = to.min(r.x - CLUSTER_GAP);
        } else if r.x + r.w < first {
            from = from.max(r.x + r.w + CLUSTER_GAP);
        }
    }
    if !cx.apart() {
        // Phía pill chỉ cần chừa một khe hẹp, như khi hàng app đứng sát pill.
        let (left, right) = ((screen_w - pill_w.ceil()) * 0.5, (screen_w + pill_w.ceil()) * 0.5);
        if apps.x > screen_w * 0.5 { from = from.max(right + 0.5) } else { to = to.min(left - 0.5) }
    }
    (first - from).min(to - last).max(0.0)
}

/// Chỗ của từng cụm khi các icon đang ở cỡ thường.
fn still(cx: &Cx, screen_w: f32, pill_w: f32) -> Vec<(Cluster, RectF)> {
    if cx.apart() {
        return joined(cx, screen_w);
    }
    let notch = cx.notch();
    let bar_y = cx.bar_gap();
    let bar_h = bar_h(cx);
    let edge = if notch { 8.0 } else { 14.0 };
    // Ở dáng Notch, khoảng cách từ thân pill tới cụm là 22 px; trừ 9 px vai cong còn 13 px.
    let pill_gap = if notch { 13.0 } else { 14.0 };

    // Làm tròn lên để khớp `offsetWidth` nguyên của mockup và không để cụm chạm vào mép pill.
    let pill_span = pill_w.ceil();
    let pill_left = (screen_w - pill_span) * 0.5;
    let pill_right = pill_left + pill_span;

    let measure = |c: Cluster| -> f32 {
        let n = cluster(cx, c);
        layout(cx.ink, &n, screen_w, bar_h).rect.w
    };
    let side = |list: &[String]| -> Vec<Cluster> {
        list.iter().map(|id| Cluster::of(intern(id))).filter(|c| c.shows(cx)).collect()
    };
    let (left_side, right_side) = (side(&cx.app.config.bar.left), side(&cx.app.config.bar.right));
    let status_in_corner = !left_side.contains(&Cluster::Status) && !right_side.contains(&Cluster::Status);

    // Từ sát pill ra ngoài. Cụm nào không đủ chỗ thì nó và các cụm phía ngoài đều ẩn.
    let mut left = pill_left - pill_gap;
    let mut out = Vec::with_capacity(left_side.len() + right_side.len() + 1);
    for &c in left_side.iter().rev().filter(|&&c| c != Cluster::Walls) {
        let w = measure(c);
        let x = left - w;
        if x < edge - 0.01 {
            left = 0.0;
            break;
        }
        out.push((c, RectF { x, y: bar_y, w, h: bar_h }));
        left = x - CLUSTER_GAP;
    }
    // Hình nền luôn nằm ở góc, hết chỗ thì ẩn trước.
    if left_side.contains(&Cluster::Walls) {
        let w = measure(Cluster::Walls);
        if edge + w <= left + 0.01 {
            out.push((Cluster::Walls, RectF { x: edge, y: bar_y, w, h: bar_h }));
        }
    }
    // Trả về theo thứ tự từ trái sang phải.
    out.reverse();

    let sw = measure(Cluster::Status);
    let sx = (screen_w - edge - sw).max(pill_right + pill_gap);
    let status_w = sw.min((screen_w - sx).max(0.0));
    let right_limit = if status_in_corner { sx } else { screen_w - edge };
    let mut right = pill_right + pill_gap;
    for c in right_side {
        let w = measure(c);
        let pad_gap = if status_in_corner { CLUSTER_GAP } else { 0.0 };
        if right + w + pad_gap > right_limit + 0.01 {
            break;
        }
        out.push((c, RectF { x: right, y: bar_y, w, h: bar_h }));
        right += w + CLUSTER_GAP;
    }
    // Cụm trạng thái không bao giờ biến mất: mặc định hoặc khi hết chỗ ở vị trí đã kéo thì đặt ở góc phải.
    if !out.iter().any(|p| p.0 == Cluster::Status) {
        // Bỏ bớt cụm bên phải bị đè lên góc phải nếu màn hình quá hẹp.
        out.retain(|(c, r)| *c == Cluster::Status || r.x + r.w + CLUSTER_GAP <= sx + 0.01 || r.x < pill_left);
        out.push((Cluster::Status, RectF { x: sx, y: bar_y, w: status_w, h: bar_h }));
    }
    out
}

/// Pill rộng được tới đâu mà mọi cụm đang hiện vẫn đủ chỗ, kể cả lúc hàng app phóng to.
pub fn lyric_room(cx: &Cx, screen_w: f32) -> f32 {
    if cx.apart() {
        return LYRIC_ALONE_W.min((screen_w * 0.6).floor());
    }
    let status_in_corner = cx.app.side_of(settings::STATUS_ID).is_none();
    let spare = |places: &[(Cluster, RectF)]| {
        let find = |c| places.iter().find(|p| p.0 == c).map(|p| p.1);
        let rest = || {
            places
                .iter()
                .filter(|p| p.0 != Cluster::Walls && (!status_in_corner || p.0 != Cluster::Status))
                .map(|p| p.1)
        };
        let (middle, half) = (screen_w * 0.5, LYRIC_W * 0.5 + 14.0);
        let first = rest().map(|r| r.x).fold(middle - half, f32::min);
        let last = rest().map(|r| r.x + r.w).fold(middle + half, f32::max);
        let left = find(Cluster::Walls).map_or(14.0, |r| r.x + r.w + CLUSTER_GAP);
        let right = if status_in_corner {
            find(Cluster::Status).map_or(screen_w, |r| r.x) - CLUSTER_GAP
        } else {
            screen_w - 14.0
        };
        (first - left).min(right - last)
    };
    let calm = bar(&Cx { pointer: None, ..*cx }, screen_w, LYRIC_W);
    let mut free = spare(&calm);
    if let Some(&(_, apps)) = calm.iter().find(|p| p.0 == Cluster::Apps) {
        // Cùng hàng đứng yên, chỉ khác phần dạt theo vị trí chuột.
        let mut moved = calm.clone();
        for x in [0.0, apps.w * 0.5, apps.w] {
            moved.copy_from_slice(&calm);
            spread(cx, screen_w, &mut moved, Some(x));
            free = free.min(spare(&moved));
        }
    }
    (LYRIC_W + 2.0 * free.max(0.0)).floor().min(LYRIC_MAX_W)
}

/// Bề rộng của cụm khi chuột không ở trên hàng app.
fn measure_still(cx: &Cx, c: Cluster, screen_w: f32, bar_h: f32) -> f32 {
    let still = Cx { pointer: None, ..*cx };
    layout(cx.ink, &cluster(&still, c), screen_w, bar_h).rect.w
}

fn apps_pad(cx: &Cx) -> f32 {
    if cx.notch() { 2.5 } else { 6.5 }
}

/// Giá trị cho [`Cx::pointer`] khi pill rộng `pill_w`.
/// Kèm theo là độ phóng lớn nhất vừa với chỗ trống quanh hàng app.
pub fn dock_pointer(cx: &Cx, screen_w: f32, pill_w: f32) -> Option<(f32, f32)> {
    if cx.app.sorting.is_some() || cx.app.app_sorting.is_some() {
        return None;
    }
    let dock = cx.app.dock.filter(|d| d.monitor == cx.monitor)?;
    let x = dock.x? as f32;
    if cx.app.config.dock.magnify == Magnify::Off || cx.app.config.dock.labels {
        return None;
    }
    let places = bar(&Cx { pointer: None, ..*cx }, screen_w, pill_w);
    let apps = places.iter().find(|p| p.0 == Cluster::Apps)?.1;
    // Ngược lại của `push`: mỗi phía nở nhiều nhất `most * REACH / 2`.
    let most = dock_room(cx, screen_w, pill_w, &places, apps) / (REACH * 0.5);
    Some((x - apps.x - apps_pad(cx), 1.0 + (SQUEEZE + most * slot_width(cx)) / cx.app.bar_icon()))
}

/// Icon ngay dưới chuột to gấp bấy nhiêu lần.
fn zoom_most(cx: &Cx) -> f32 {
    let want = if cx.app.config.dock.magnify == Magnify::Medium { 1.0 + (ZOOM - 1.0) * 0.55 } else { ZOOM };
    want.min(cx.zoom)
}

/// Độ phóng của icon có tâm cách chuột `away`, như Dock của macOS.
fn icon_zoom(away: f32, most: f32) -> f32 {
    let t = away.clamp(-REACH, REACH) / REACH;
    1.0 + (most - 1.0) * (0.5 + 0.5 * (std::f32::consts::PI * t).cos())
}

/// Điểm cách chuột `away` thì dạt thêm ra xa bấy nhiêu. Đây là tổng phần nở thêm từ chuột tới đó, nên các ô luôn khít nhau.
fn push(cx: &Cx, away: f32, zoom: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    let t = away.clamp(-REACH, REACH);
    let most = (cx.app.bar_icon() * (zoom - 1.0) - SQUEEZE) / slot_width(cx);
    most * (t * 0.5 + REACH / TAU * (PI * t / REACH).sin())
}

fn island(cx: &Cx, content: Node<Action>, pad_x_float: f32, pad_x_notch: f32) -> Node<Action> {
    let notch = cx.notch();
    if notch {
        content.h(Len::Px(bar_h(cx))).pad(pad_x_notch, 0.0, pad_x_notch, 0.0)
    } else {
        let theme = cx.theme();
        let h = bar_h(cx);
        content
            .h(Len::Px(h))
            .pad(pad_x_float, 0.0, pad_x_float, 0.0)
            .fill(Fill::Fade(vec![(0.0, theme.top), (1.0, theme.deep)]))
            .radius(h * 0.5)
    }
}

/// Vạch đang chạy cách đáy cụm. Đáy là mép màn hình thì chừa ra một chút cho vạch khỏi bị nuốt vào viền máy.
fn indicator_pad(cx: &Cx) -> f32 {
    match (cx.notch(), cx.below()) {
        (true, false) => 0.0,
        (false, _) => 1.0,
        (true, true) => 1.5,
    }
}

fn slot_width(cx: &Cx) -> f32 {
    let gap = f32::from(cx.app.config.bar.icon_gap);
    (cx.app.bar_icon() + gap).max(19. + gap)
}

pub(crate) fn dock_height(cx: &Cx) -> f32 {
    (bar_h(cx) + (bar_h(cx) + cx.app.bar_icon()) * 0.5 * (ZOOM - 1.)).ceil().max(DOCK_H)
}

fn bar_h(cx: &Cx) -> f32 {
    cx.app.bar_height()
}

fn cluster_machine(cx: &Cx) -> Node<Action> {
    let s = cx.app.sample;
    let shown = cx.app.bar_parts("machine").into_iter().filter(|p| p.1);
    let items = shown.map(|(part, _)| {
        let (tab, name, image, value) = match part {
            Part::Machine(Tab::Gpu) => (Tab::Gpu, "GPU", "k-gpu", s.gpu.unwrap_or(0)),
            Part::Machine(Tab::Ram) => (Tab::Ram, "RAM", "k-ram", s.ram.percent().min(100)),
            _ => (Tab::Cpu, "CPU", "k-cpu", s.cpu),
        };
        row([icon(image, 17.0), percent(cx, &format!("bar-{name}"), value)])
            .h(Len::Px(bar_h(cx)))
            .gap(6.0)
            .button(name, Action::Toggle(Place::Card(Card::Machine(tab))))
    });
    island(cx, row(items.collect::<Vec<_>>()).gap(12.0), PAD_X, 7.0)
}

/// Số dưới 10 vẫn chiếm chỗ của hai chữ số, để cụm không xê dịch mỗi lần CPU lên xuống quanh 10%.
fn percent(cx: &Cx, prefix: &str, value: u8) -> Node<Action> {
    let of = |v: u8| digits(prefix, &format!("{v}%"), 14.5, 600, WHITE);
    if value > 9 {
        return of(value);
    }
    of(value).w(Len::Px(layout(cx.ink, &of(88), 200.0, FLOAT_H).rect.w))
}

fn visible_quotas<'a>(cx: &Cx<'a>) -> Vec<&'a Quota> {
    let shown: Vec<Part> = cx.app.bar_parts("quota").into_iter().filter(|p| p.1).map(|p| p.0).collect();
    cx.app.quotas.iter().filter(|q| shown.contains(&Part::Quota(q.tool))).collect()
}

/// Mỗi AI là logo nằm trong vòng của kỳ tuần, kèm số. Kỳ 5 giờ xem trong thẻ, ở đây chỉ đổi màu vòng khi sắp hết.
fn cluster_quota(cx: &Cx) -> Node<Action> {
    const NEARLY: u8 = 90;
    let items = visible_quotas(cx).into_iter().enumerate().map(|(idx, q)| {
        let find = |ok: fn(&QuotaKind) -> bool| q.windows.iter().find(|w| ok(&w.kind)).map(|w| w.used.min(100));
        // Thiếu kỳ nào thì vòng đó trống, không lấy số của kỳ khác hay nhóm khác thế vào.
        let week = find(|k| matches!(k, QuotaKind::Week)).or_else(|| find(|k| matches!(k, QuotaKind::Other(_))));
        let week = week.unwrap_or(0);
        let five = find(|k| matches!(k, QuotaKind::FiveHours)).unwrap_or(0);
        let ring = shape(
            Shape::Ring {
                radius: 9.6,
                width: 2.0,
                value: f32::from(week) / 100.0,
                color: if week.max(five) >= NEARLY { WARN } else { cx.theme().accent_light },
                track: WHITE.alpha(0.18),
            },
            Len::Px(22.0),
            Len::Px(22.0),
        )
        .key(Key::at("quota-w", idx), Motion::Value);
        let logo = row([tool_logo(q.tool, 12.0)]).size(22.0, 22.0).center();
        let number = digits(&format!("quota-d-{idx}"), &format!("{week}%"), 14.5, 600, WHITE);
        row([stack([ring, logo]).size(22.0, 22.0), number])
            .gap(6.0)
            .opacity(if q.state == QuotaState::Stale { 0.55 } else { 1.0 })
    });
    island(cx, row(items.collect::<Vec<_>>()).gap(12.0), PAD_X, 7.0)
        .button(t!("Hạn mức AI", "AI usage"), Action::Toggle(Place::Card(Card::Quota)))
}

/// Ô hiện trên thanh, và ô không đủ chỗ. Ưu tiên giữ app đã ghim và nhóm, cắt app chưa ghim ở cuối trước.
fn split_items<'a>(cx: &Cx<'a>) -> (Vec<BarItem<'a>>, Vec<BarItem<'a>>) {
    let all = cx.app.slots_on(cx.monitor);
    let cap = cx.apps_cap.unwrap_or_else(|| apps_limit(cx, cx.screen_w(), bar_pill_w(cx)));
    if all.len() <= cap {
        return (all, vec![]);
    }
    let pins = cx.app.config.apps.pinned.as_deref().unwrap_or(&[]);
    let pinned = |i: &BarItem<'_>| i.is_pinned(pins);
    let pinned_count = all.iter().filter(|i| pinned(i)).count();
    if pinned_count <= cap {
        let mut unpinned_room = cap - pinned_count;
        all.into_iter().partition(|i| {
            if pinned(i) {
                return true;
            }
            let fits = unpinned_room > 0;
            unpinned_room = unpinned_room.saturating_sub(1);
            fits
        })
    } else {
        let mut pinned_room = cap;
        all.into_iter().partition(|i| {
            if !pinned(i) {
                return false;
            }
            let fits = pinned_room > 0;
            pinned_room = pinned_room.saturating_sub(1);
            fits
        })
    }
}

/// App hoặc nhóm không đủ chỗ trên thanh, hiện trong thẻ "Ứng dụng khác".
pub(super) fn overflow<'a>(cx: &Cx<'a>) -> Vec<BarItem<'a>> {
    split_items(cx).1
}

/// Icon nhóm: ô bo góc với tối đa bốn icon thật thu nhỏ, app không có icon thì để trống.
pub(super) fn group_icon(apps: &[&AppEntry], size: f32) -> Node<Action> {
    let pad = 2.0;
    let gap = 2.0;
    let mini = ((size - 2.0 * pad - gap) * 0.5).floor().max(6.0);
    let cell = |app: Option<&&AppEntry>| match app.and_then(|a| a.icon.as_ref()) {
        Some(p) => pic(p, mini, mini),
        None => Node::new(Kind::Space).size(mini, mini),
    };
    let grid = if apps.len() <= 2 {
        row([cell(apps.first()), cell(apps.get(1))]).gap(gap)
    } else {
        col([
            row([cell(apps.first()), cell(apps.get(1))]).gap(gap),
            row([cell(apps.get(2)), cell(apps.get(3))]).gap(gap),
        ])
        .gap(gap)
    };
    let rad = if size >= 22.0 { 6.0 } else { 5.5 };
    row([grid]).size(size, size).center().bg(WHITE.alpha(0.14)).radius(rad)
}

fn amber_tile(cx: &Cx, key: Key, h: f32) -> Node<Action> {
    // 28×28 vừa gọn bên trong đường cong bo 17 px ở đầu/cuối cụm, kể cả trên nút "…".
    let tile = Node::new(Kind::Space)
        .size(28.0, (h - 6.0).max(24.0))
        .bg(WARN.alpha(0.24))
        .radius(8.0)
        .key(key, Motion::Slide);
    row([tile]).size(slot_width(cx), h).center()
}

/// Vòng sáng quanh icon đích khi đang kéo giữ đủ 400 ms để tạo hoặc thêm vào nhóm.
fn merge_ring(cx: &Cx, key: Key, h: f32) -> Node<Action> {
    let ring = shape(
        Shape::Edge { width: 1.75, value: 1.0, color: cx.theme().accent_light },
        Len::Px(28.0),
        Len::Px(27.0),
    )
    .bg(cx.theme().accent.alpha(0.18))
    .radius(8.0)
    .key(key, Motion::Slide);
    row([ring]).size(slot_width(cx), h).justify(Align::Center).align(Align::Start).pad(0.0, 2.5, 0.0, 0.0)
}

fn cluster_apps(cx: &Cx) -> Node<Action> {
    let h = bar_h(cx);
    let (visible, trimmed) = split_items(cx);
    let named = visible.iter().filter(|a| a.running() && !matches!(a, BarItem::Group { .. })).count();
    let label = if cx.app.config.dock.labels && named > 0 && trimmed.is_empty() {
        let free = app_space(cx, cx.screen_w(), bar_pill_w(cx)).1;
        let room = cx.preview_width.map_or(free, |width| {
            (width - apps_width(cx, apps_pad(cx), visible.len(), visible.len())).max(0.)
        });
        let extra = room / named as f32;
        if extra >= 52. { (extra - 8.).min(160.).floor() } else { 0. }
    } else { 0. };
    let most = zoom_most(cx);
    let sorting = label > 0. || cx.app.sorting.is_some() || cx.app.app_sorting.is_some();
    // Bề rộng ô thứ `i`, và độ phóng của icon trong ô.
    let size = |i: usize| {
        if sorting {
            return (slot_width(cx), None);
        }
        let x = i as f32 * slot_width(cx);
        let zooming = cx.app.dock.is_some_and(|d| d.monitor == cx.monitor);
        match cx.pointer {
            Some(p) => (
                slot_width(cx) + push(cx, x + slot_width(cx) - p, most) - push(cx, x - p, most),
                Some(icon_zoom(x + slot_width(cx) * 0.5 - p, most)),
            ),
            None => (slot_width(cx), zooming.then_some(1.0)),
        }
    };

    let start = dock_slot(None, row([icon("i-windows11", cx.app.bar_icon())]), Key::of("app-start"), vec![], h, size(0), cx)
        .button("Start", Action::StartButton)
        .on(Gesture::Right, Action::Open(Place::Menu(Menu::Windows)));

    let mut kids = Vec::with_capacity(visible.len() + 2);
    kids.push(start);
    for item in &visible {
        let slot_sz = size(kids.len());
        match item {
            BarItem::App(entry) => kids.push(app_slot(cx, entry, None, h, slot_sz, label)),
            BarItem::Window(entry, win) => kids.push(app_slot(cx, entry, Some(win), h, slot_sz, label)),
            BarItem::Group { index, name, apps } => kids.push(group_slot(cx, *index, name, apps, h, slot_sz)),
        }
    }
    if !trimmed.is_empty() {
        let more_attn = trimmed.iter().any(BarItem::attention);
        let dots = row([icon("f-more-horizontal", 18.0).color(if more_attn { WARN } else { MUTED })]);
        let more_bg = more_attn.then(|| amber_tile(cx, Key::of("app-more-attn"), h));
        let mut more_under = vec![];
        if more_attn {
            let ind = Node::new(Kind::Space)
                .size(15.0, 2.5)
                .bg(WARN)
                .radius(1.25)
                .key(Key::of("app-more-ind"), Motion::Stretch);
            let bottom_pad = indicator_pad(cx);
            more_under.push(row([ind]).justify(Align::Center).align(Align::End).pad(0.0, 0.0, 0.0, bottom_pad));
        }
        let more = dock_slot(more_bg, dots, Key::of("app-more"), more_under, h, size(kids.len()), cx)
            .button(t!("Ứng dụng khác", "More apps"), Action::Toggle(Place::Card(Card::Windows(String::new()))));
        kids.push(more);
    }

    // Mỗi ô rộng 31 px (icon 22 px + 4,5 px mỗi bên), nên lề ngang bớt 4,5 px để trùng khít mép mockup.
    let pad = apps_pad(cx);
    island(cx, row(kids).align(Align::Start), pad, pad)
}

/// Một ô trên Dock. Icon là lớp riêng, phóng to quanh hàng [`ZOOM_Y`]. `back` nằm sau icon (như nền ô hổ phách),
/// `under` nằm sát đáy ô và bị icon đẩy xuống.
fn dock_slot(
    back: Option<Node<Action>>,
    image: Node<Action>,
    key: Key,
    under: Vec<Node<Action>>,
    h: f32,
    (w, zoom): (f32, Option<f32>),
    cx: &Cx,
) -> Node<Action> {
    let below = cx.below();
    let mut image = image.size(slot_width(cx), h).center().key(key, Motion::Slide);
    if let Some(z) = zoom {
        image = image.zoom(z, if below { h - ZOOM_Y } else { ZOOM_Y });
    }
    if below {
        // Thanh ở dưới thì icon nở lên trên, nền ô và vạch báo đứng yên ở đáy.
        let mut layers = Vec::with_capacity(under.len() + 2);
        if let Some(bg) = back {
            layers.push(row([bg]).size(w, dock_height(cx)).justify(Align::Center).align(Align::End));
        }
        layers.push(row([image]).size(w, dock_height(cx)).justify(Align::Center).align(Align::End));
        layers.extend(under.into_iter().map(|n| n.size(w, dock_height(cx))));
        return stack(layers).size(w, dock_height(cx));
    }
    let bottom = (h - cx.app.bar_icon()) * 0.5 + cx.app.bar_icon();
    let slot_h = h + (bottom - ZOOM_Y) * (zoom.unwrap_or(1.0) - 1.0);
    let mut layers = Vec::with_capacity(under.len() + 2);
    if let Some(bg) = back {
        layers.push(row([bg]).size(w, slot_h).justify(Align::Center).align(Align::Start));
    }
    layers.push(row([image]).size(w, slot_h).justify(Align::Center).align(Align::Start));
    layers.extend(under.into_iter().map(|n| n.size(w, slot_h)));
    stack(layers).size(w, slot_h)
}

fn app_slot(cx: &Cx, entry: &AppEntry, window: Option<&pilune_core::data::AppWindow>, h: f32, size: (f32, Option<f32>), label: f32) -> Node<Action> {
    let slot_id = match window {
        Some(w) if entry.windows.first() != Some(w) => format!("{}:{}", entry.id, w.id),
        _ => entry.id.clone(),
    };
    let running = !entry.windows.is_empty();
    let active = window.map_or_else(|| entry.windows.iter().any(|w| w.active), |w| w.active);
    let attention = window.map_or_else(|| entry.windows.iter().any(|w| w.attention), |w| w.attention);
    let carried = cx.app.app_sorting.as_ref().is_some_and(|s| s.id == entry.id && s.monitor == cx.monitor);
    let merging = cx
        .app
        .app_sorting
        .as_ref()
        .is_some_and(|s| s.monitor == cx.monitor && s.merge_target.as_deref() == Some(entry.id.as_str()));

    let pic_node = match &entry.icon {
        Some(p) => pic(p, cx.app.bar_icon(), cx.app.bar_icon()),
        None => Node::new(Kind::Space).size(cx.app.bar_icon(), cx.app.bar_icon()),
    };
    let mut image = row([pic_node]).size(slot_width(cx), h).center();
    if carried {
        image = image.opacity(0.3);
    }
    let back = if merging {
        Some(merge_ring(cx, Key::at("app-ring", &slot_id), h))
    } else if attention {
        let tile = amber_tile(cx, Key::at("app-attn", &slot_id), h);
        Some(if carried { tile.opacity(0.3) } else { tile })
    } else {
        None
    };

    let mut under = vec![];
    if running {
        let (iw, col) = if attention {
            (15.0, WARN)
        } else if active {
            (15.0, WHITE)
        } else {
            (5.0, WHITE.alpha(0.55))
        };
        let mut ind = Node::new(Kind::Space)
            .size(iw, 2.5)
            .bg(col)
            .radius(1.25)
            .key(Key::at("app-ind", &slot_id), Motion::Stretch);
        if carried {
            ind = ind.opacity(0.3);
        }
        let bottom_pad = indicator_pad(cx);
        under.push(row([ind]).justify(Align::Center).align(Align::End).pad(0.0, 0.0, 0.0, bottom_pad));
    }

    let slot = dock_slot(back, image, Key::at("app", &slot_id), under, h, size, cx);
    let slot = if label > 0. && running {
        let title = super::ellipsis(&entry.name, 13., 500).color(WHITE).max_w(label);
        let title = row([title]).h(Len::Px(h)).pad(0., 0., 8., 0.).align(Align::Center);
        row([slot, title]).align(if cx.below() { Align::End } else { Align::Start })
    } else { slot };
    let click = window.map_or_else(|| Action::AppClick(entry.id.clone()), |w| Action::WindowClick(w.id));
    let middle = match window {
        Some(w) if cx.app.config.dock.middle_click_closes => Action::WindowClose(w.id),
        _ => Action::AppMiddle(entry.id.clone()),
    };
    let slot = slot
        .wheel_for(entry.id.clone(), |id, steps| wheel(Some(id), steps))
        .button(&entry.name, click)
        .on(Gesture::Middle, middle)
        .on(Gesture::Right, Action::Open(Place::Menu(Menu::App(entry.id.clone()))))
        .on(Gesture::Enter, Action::AppEnter(entry.id.clone()))
        .on(Gesture::Leave, Action::AppLeave)
        .sort_in(APP_SORT_GROUP, settings::code(&entry.id), Some(Action::AppSort))
        .sort_nest();
    // App đang mở thì hình xem trước đã có tên cửa sổ.
    if running { slot } else { slot.tip(&entry.name) }
}

fn group_slot(cx: &Cx, index: usize, name: &str, apps: &[&AppEntry], h: f32, size: (f32, Option<f32>)) -> Node<Action> {
    let gkey = group_key(index);
    let running = apps.iter().any(|a| !a.windows.is_empty());
    let active = apps.iter().any(|a| a.windows.iter().any(|w| w.active));
    let attention = apps.iter().any(|a| a.windows.iter().any(|w| w.attention));
    let carried = cx.app.app_sorting.as_ref().is_some_and(|s| s.id == gkey && s.monitor == cx.monitor);
    let merging = cx
        .app
        .app_sorting
        .as_ref()
        .is_some_and(|s| s.monitor == cx.monitor && s.merge_target.as_deref() == Some(gkey.as_str()));

    let mut image = row([group_icon(apps, cx.app.bar_icon())]).size(slot_width(cx), h).center();
    if carried {
        image = image.opacity(0.3);
    }
    let back = if merging {
        Some(merge_ring(cx, Key::at("group-ring", index), h))
    } else if attention {
        let tile = amber_tile(cx, Key::at("group-attn", index), h);
        Some(if carried { tile.opacity(0.3) } else { tile })
    } else {
        None
    };

    let mut under = vec![];
    if running {
        let (iw, col) = if attention {
            (15.0, WARN)
        } else if active {
            (15.0, WHITE)
        } else {
            (5.0, WHITE.alpha(0.55))
        };
        let mut ind = Node::new(Kind::Space)
            .size(iw, 2.5)
            .bg(col)
            .radius(1.25)
            .key(Key::at("group-ind", index), Motion::Stretch);
        if carried {
            ind = ind.opacity(0.3);
        }
        let bottom_pad = indicator_pad(cx);
        under.push(row([ind]).justify(Align::Center).align(Align::End).pad(0.0, 0.0, 0.0, bottom_pad));
    }

    let label = if !name.is_empty() { name.to_string() } else { tf!("Nhóm ({} app)", "Group ({} apps)", apps.len()) };
    dock_slot(back, image, Key::at("group", index), under, h, size, cx)
        .button(label, Action::GroupClick(index))
        .on(Gesture::Right, Action::Open(Place::Menu(Menu::Group(index))))
        .on(Gesture::Enter, Action::GroupEnter(index))
        .on(Gesture::Leave, Action::AppLeave)
        .sort_in(APP_SORT_GROUP, settings::code(&gkey), Some(Action::AppSort))
}

fn cluster_status(cx: &Cx) -> Node<Action> {
    let h = bar_h(cx);
    let notch = cx.notch();
    let has_pins = !cx.app.tray_pinned.is_empty();
    // Ghim hết icon vẫn còn mũi tên: thẻ của nó là nơi kéo icon về để ẩn lại.
    let bar = &cx.app.config.bar;
    let has_arrow = bar.shows("tray") && (has_pins || !cx.app.tray_hidden.is_empty());
    let part = |node: Node<Action>, id| {
        // Mở rộng vùng bấm vào khoảng trống hai bên, giữ nguyên vị trí nét vẽ.
        let inset = match id {
            "wifi" | "sound" => 5.5,
            "input" => 2.,
            "battery_percent" => ((28. - layout(cx.ink, &node, 100., h).rect.w) / 2.).clamp(0., 6.),
            _ => 0.,
        };
        let node = match id {
            "wifi" | "sound" | "battery_percent" | "battery" => stack([row([]).size(28., 28.), node]).center(),
            "time" | "date" if !cx.app.config.clock.two_lines => row([node]).h(Len::Px(28.)).center(),
            _ => node,
        };
        let node = if node.on.iter().any(|(g, _)| *g == Gesture::Click) {
            node
        } else if matches!(id, "time" | "date") {
            // Bấm ngày giờ thì mở lịch, các phần còn lại mở bảng điều khiển.
            node.on(Gesture::Click, Action::Toggle(Place::Card(Card::Widget("calendar"))))
        } else {
            node.on(Gesture::Click, Action::StatusClick)
        };
        let node = node.on(Gesture::Right, Action::Open(Place::Menu(Menu::StatusIcon(id))));
        if inset > 0. { row([node]).pad(-inset, 0., -inset, 0.) } else { node }
    };

    let mut outer_kids = Vec::new();

    // Phần khay: mũi tên (28 px) và các icon ghim (28×28, gap 2).
    // Khi cả hai cùng hiện, `pins` chồng 2 px mép phải `trb` để khớp `margin-right:-7 + gap:8 + margin-left:-3`.
    match (has_arrow, has_pins) {
        (true, true) => {
            let arrow = part(tray_arrow(cx, h), "tray");
            let pins = row(cx.app.tray_pinned.iter().map(tray_pin_cell).collect::<Vec<_>>())
                .gap(2.0)
                .pad(26.0, 0.0, 0.0, 0.0);
            outer_kids.push(
                stack([arrow, pins])
                    .h(Len::Px(h))
                    .justify(Align::Start)
                    .align(Align::Center),
            );
        }
        (true, false) => {
            outer_kids.push(part(tray_arrow(cx, h), "tray"));
        }
        (false, true) => {
            let pins = row(cx.app.tray_pinned.iter().map(tray_pin_cell).collect::<Vec<_>>()).gap(2.0);
            outer_kids.push(pins);
        }
        (false, false) => {}
    }

    // Phần trạng thái hệ thống (bấm mở cài đặt nhanh, tách khỏi mũi tên và icon khay).
    let mut info_kids = Vec::new();

    if !cx.app.privacy.mic.is_empty() {
        let tip = tf!("{} đang dùng micro", "{} is using the mic", cx.app.privacy.mic.join(", "));
        info_kids.push(icon("f-mic", 16.0).color(WARN).tip(tip));
    }
    if !cx.app.privacy.camera.is_empty() {
        let tip = tf!("{} đang dùng camera", "{} is using the camera", cx.app.privacy.camera.join(", "));
        info_kids.push(icon("k-camera", 16.0).tip(tip));
    }

    if bar.shows("input") && let Some(kb) = &cx.app.keyboard {
        let badge = row([typing_badge(kb, kb == "VI")]).size(28., 28.).center()
            .button(t!("Đổi bàn phím", "Switch keyboard"), Action::NextKeyboard).tip(t!("Đổi bàn phím", "Switch keyboard"));
        info_kids.push(part(badge, "input"));
    }
    if bar.shows("wifi") { info_kids.push(part(icon(wifi_icon(cx.app.net), 17.).color(WHITE), "wifi")); }
    if bar.shows("sound") { info_kids.push(part(icon(speaker_icon(cx.app.volume), 17.).color(WHITE), "sound")); }
    if let Some(bat) = cx.app.battery {
        if bar.shows("battery_percent") {
            info_kids.push(part(digits("bar-bat", &bat.percent.min(100).to_string(), 14.5, 600, WHITE), "battery_percent"));
        }
        if bar.shows("battery") { info_kids.push(part(battery_widget(bat), "battery")); }
    }

    // Pill đang hiện ngày thì cụm trạng thái bỏ phần ngày để không lặp. Bảng chính đang mở cũng vậy,
    // nhờ thế còn chỗ cho các cụm dạt sang.
    let panel = cx.app.open.as_ref().is_some_and(|o| o.monitor == cx.monitor && matches!(o.place, Place::Panel(_)));
    let cfg = &cx.app.config.clock;
    let show_date = bar.shows("date") && (cfg.two_lines || !cfg.pattern.is_empty()
        || !bar.shows("time") || (!panel && !matches!(cx.app.pill, Pill::Date)));
    let color = if notch { WHITE.alpha(0.82) } else { MUTED };
    let date = |size| super::ellipsis(cx.app.bar_date(), size, 500).color(color).max_w(160.);
    let time = |size| {
        let label = cx.app.bar_time();
        if let Some((value, period)) = label.split_once(' ') {
            row([digits("bar-time", value, size, 600, WHITE), text(format!(" {period}"), size, 600).color(WHITE)]).gap(2.)
        } else {
            digits("bar-time", &label, size, 600, WHITE)
        }
    };
    if cfg.two_lines && show_date && bar.shows("time") {
        info_kids.push(col([part(time(12.5), "time"), part(date(11.), "date")]).center());
    } else {
        if show_date { info_kids.push(part(date(14.5), "date")); }
        if bar.shows("time") { info_kids.push(part(time(14.5), "time")); }
    }
    if info_kids.is_empty() { info_kids.push(row([icon("f-settings", 17.)]).size(28., 28.).center()); }

    // Khoảng cách từ phần khay sang phần trạng thái theo CSS `.trb` (`-7`) và `.pins` (`-3`).
    let info_pad_l = match (has_arrow, has_pins) {
        (_, true) => 5.0,
        (true, false) => 1.0,
        (false, false) => 0.0,
    };
    let info_pad_r = if notch { 7.0 } else { 13.0 };
    let status_btn = row(info_kids)
        .h(Len::Px(h))
        .gap(8.0)
        .pad(info_pad_l, 0.0, info_pad_r, 0.0)
        .button(t!("Trạng thái", "Status"), Action::StatusClick);
    outer_kids.push(status_btn);

    let pad_l = match (has_arrow, has_pins, notch) {
        (true, _, false) => 2.0,
        (true, _, true) => 0.0,
        (false, true, false) => 10.0,
        (false, true, true) => 4.0,
        (false, false, false) => 13.0,
        (false, false, true) => 7.0,
    };

    let mut root = row(outer_kids)
        .h(Len::Px(h))
        .gap(0.0)
        .pad(pad_l, 0.0, 0.0, 0.0)
        // Icon kéo từ thẻ khay, thả đâu trên cụm này cũng được ghim. Thả trúng một icon thì đứng trước icon đó.
        .accept(0, |id, _| Action::TrayDrop { id, pinned: true, before: None });
    if !notch {
        let theme = cx.theme();
        root = root
            .fill(Fill::Fade(vec![(0.0, theme.top), (1.0, theme.deep)]))
            .radius(h * 0.5);
    }
    root
}

/// Chỉ về phía bảng khay sẽ mở ra: thanh ở dưới thì bảng nằm phía trên.
fn tray_arrow(cx: &Cx, h: f32) -> Node<Action> {
    row([icon(if cx.below() { "f-chevron-up" } else { "f-chevron-down" }, 14.0).color(MUTED)])
        .size(28.0, h)
        .center()
        .key(ARROW, Motion::Slide)
        .button(t!("Biểu tượng ẩn", "Hidden icons"), Action::Toggle(Place::Card(Card::Tray)))
}

/// Ngôn ngữ đang gõ, như ô bộ gõ trên thanh menu của macOS. Nền trắng là đang gõ tiếng Việt.
fn typing_badge(code: &str, vietnamese: bool) -> Node<Action> {
    let (back, ink) = if vietnamese { (WHITE.alpha(0.94), BLACK) } else { (WHITE.alpha(0.20), WHITE) };
    row([text(code, 11.5, 700).color(ink)]).size(24.0, 17.0).center().radius(5.0).bg(back)
}

fn tray_pin_cell(t: &TrayIcon) -> Node<Action> {
    let zero_rect = Rect { x: 0, y: 0, w: 0, h: 0 };
    let tip = t.tip.as_str();
    row([super::tray_image(t, TRAY_ICON_MAX)])
        .size(28.0, 28.0)
        .radius(8.0)
        .hover(WHITE.alpha(0.14))
        .center()
        .key(tray_key(t.id), Motion::Slide)
        .button(tip, Action::TrayClick(t.id, TrayClick::Left, zero_rect))
        .on(Gesture::Right, Action::TrayClick(t.id, TrayClick::Right, zero_rect))
        .on(Gesture::Middle, Action::TrayClick(t.id, TrayClick::Middle, zero_rect))
        .on(Gesture::Double, Action::TrayClick(t.id, TrayClick::Double, zero_rect))
        .on(Gesture::Enter, Action::TrayClick(t.id, TrayClick::HoverIn, zero_rect))
        .on(Gesture::Leave, Action::TrayClick(t.id, TrayClick::HoverOut, zero_rect))
        .carry(t.id)
        .accept(t.id, |carried, slot| Action::TrayDrop { id: carried, pinned: true, before: Some(slot) })
        .tip(tip)
}

fn battery_widget(bat: Battery) -> Node<Action> {
    let pct = f32::from(bat.percent.min(100)) / 100.0;
    let fill_w = (20.6 * pct).max(0.0);
    let fill_col = if bat.charging {
        OK
    } else if bat.percent < 20 {
        WARN
    } else {
        WHITE
    };
    let bar = Node::new(Kind::Space)
        .size(fill_w, 8.0)
        .bg(fill_col)
        .radius(2.0)
        .key(Key::of("bat-fill"), Motion::Value);
    let fill_layer = row([bar]).pad(2.7, 3.0, 0.0, 0.0);

    // Chiều cao chẵn 14 px để canh vào lưới pixel nguyên trên thanh 34/32 px, tránh mờ viền 1 px.
    // Rộng 31 px (thân 26 + đầu cực + 5 px chừa khoảng cách) để cộng gap 8 = 13 px khớp mockup.
    stack([pic(battery_shell_pic(), 29.0, 14.0), fill_layer]).size(31.0, 14.0)
}

fn battery_shell_pic() -> &'static Pic {
    static CACHE: OnceLock<Pic> = OnceLock::new();
    CACHE.get_or_init(build_battery_shell)
}

fn build_battery_shell() -> Pic {
    // Khớp `.bat` (26×13, bo 4,5 px, viền trắng 50%) đặt tại y = 1..14 trong khung 29×14 để viền khớp hàng pixel.
    const SCALE: u32 = 4;
    const W: u32 = 29 * SCALE;
    const H: u32 = 14 * SCALE;
    let mut px = vec![0u8; (W * H * 4) as usize];

    let sd_rrect = |x: f32, y: f32, x0: f32, y0: f32, rw: f32, rh: f32, r: f32| -> f32 {
        let cx = x0 + rw * 0.5;
        let cy = y0 + rh * 0.5;
        let qx = (x - cx).abs() - (rw * 0.5 - r);
        let qy = (y - cy).abs() - (rh * 0.5 - r);
        qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
    };

    for y in 0..H {
        let ly = (y as f32 + 0.5) / SCALE as f32;
        for x in 0..W {
            let lx = (x as f32 + 0.5) / SCALE as f32;
            let outer = sd_rrect(lx, ly, 0.0, 1.0, 26.0, 13.0, 4.5);
            let inner = sd_rrect(lx, ly, 1.0, 2.0, 24.0, 11.0, 3.5);
            let border_cov = ((0.5 - outer).clamp(0.0, 1.0) - (0.5 - inner).clamp(0.0, 1.0)).clamp(0.0, 1.0);

            // Đầu cực bên phải: x = 27.0..28.7, y = 5.0..9.0, bo góc phải 1.7.
            let nub_d = sd_rrect(lx, ly, 25.5, 5.0, 3.2, 4.0, 1.7);
            let nub_cov = if lx >= 27.0 { (0.5 - nub_d).clamp(0.0, 1.0) } else { 0.0 };

            let a = (border_cov.max(nub_cov) * 0.5).clamp(0.0, 1.0);
            let v = (a * 255.0).round() as u8;
            let i = ((y * W + x) * 4) as usize;
            // Trắng nhân sẵn alpha: B=G=R=A.
            px[i] = v;
            px[i + 1] = v;
            px[i + 2] = v;
            px[i + 3] = v;
        }
    }
    Pic(Arc::new(Bitmap { w: W, h: H, px }))
}
