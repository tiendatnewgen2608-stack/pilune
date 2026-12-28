//! Việc coding: dự án, GitHub, cổng dev, Docker, server, kho tạm, thời gian code, và thẻ hình nền.

use std::collections::HashMap;

use crate::app::{App, Open};
use crate::clip_fix::{self, Fix};
use crate::clip_kind::{self, FILTERS, Filter};
use crate::data::*;
use crate::msg::{Action, Card, Effect, Event, Look, Nav, Page, Place};
use crate::pill::{ERROR_MS, FEEDBACK_MS, News};

const CONFIRM_MS: Ms = 3_000;
/// Thời gian cho phép hoàn tác sau khi xoá một mục kho tạm.
pub const CLIP_UNDO_MS: Ms = 5_000;
/// Số đoạn chữ tối đa được ghim.
pub const MAX_PINNED_CLIPS: usize = 50;
const ZOOM_STEPS: [u16; 4] = [100, 150, 200, 300];
/// Giờ được báo mỗi phút. Lâu hơn mức này mà không có tin nào thì máy vừa ngủ dậy, không tính vào thời gian code.
const SLEPT_MS: Ms = 90_000;
/// Số phút giữa hai lần ghi thời gian code ra file.
const SAVE_MINUTES: u8 = 5;
const CODE_DAYS: usize = 8;

/// Có trong mã app (chữ thường) thì là app viết code.
const CODE_APPS: [&str; 27] = [
    "visualstudiocode",
    "\\code.exe",
    "\\code - insiders.exe",
    "\\cursor.exe",
    "anysphere.cursor",
    "\\windsurf.exe",
    "\\zed.exe",
    "\\devenv.exe",
    "\\idea64.exe",
    "\\pycharm64.exe",
    "\\webstorm64.exe",
    "\\rustrover64.exe",
    "\\clion64.exe",
    "\\goland64.exe",
    "\\rider64.exe",
    "\\phpstorm64.exe",
    "\\studio64.exe",
    "\\sublime_text.exe",
    "\\nvim-qt.exe",
    "\\neovide.exe",
    "windowsterminal",
    "\\wezterm-gui.exe",
    "\\alacritty.exe",
    "\\githubdesktop.exe",
    "t3code",
    "t3 code",
    "antigravity",
];

/// Thao tác trên trang Kho tạm.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClipDo {
    Query(String),
    ClearQuery,
    Filter(Filter),
    Nav(Nav),
    Pin(u32),
    Undo,
    Preview(u32),
    ClosePreview,
    Zoom(i8),
    Fix(Fix),
    FixReset,
    CopyResult,
    Paste { id: u32, plain: bool },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipUndo {
    pub line: String,
    pub until: Ms,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ClipPreview {
    pub id: u32,
    pub body: Option<ClipBody>,
    pub result: Option<(Fix, String)>,
    pub error: Option<String>,
    /// Mức phóng ảnh: 100, 150, 200, 300 (%).
    pub zoom: u16,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClipUi {
    pub query: String,
    pub query_turn: u32,
    pub filter: Filter,
    /// `Clip::id` của dòng đang chọn bằng bàn phím.
    pub selected: Option<u32>,
    /// Tăng khi đổi dòng chọn bằng bàn phím để danh sách cuộn tới dòng đó.
    pub scroll_turn: u32,
    pub undo: Option<ClipUndo>,
    pub preview: Option<ClipPreview>,
}

#[derive(Default)]
pub struct Coding {
    pub project: Option<Project>,
    pub github: Option<GitHub>,
    /// Số commit mỗi ngày của người dùng trong các dự án trên máy, cũ nhất trước, phần tử cuối là hôm nay.
    pub commits: crate::data::LocalCommits,
    pub ports: Vec<Port>,
    pub containers: Option<Vec<Container>>,
    pub sites: Vec<Site>,
    pub clips: Vec<Clip>,
    pub clip_ui: ClipUi,
    pub walls: Option<Walls>,
    pub tokens: Option<Tokens>,
    pub hooks: Vec<Hooked>,
    /// Cổng đã bấm tắt một lần kèm tiến trình giữ nó lúc đó, đang chờ bấm lần nữa.
    pub confirm: Option<(u16, u32)>,
    pub(crate) private: Private,
}

#[derive(Default)]
pub(crate) struct Private {
    confirm_until: Ms,
    pub(crate) look: Look,
    /// Kết quả CI đã biết của từng PR. `None` là chưa đọc lần nào, để lần đầu không báo tin cũ.
    ci: Option<HashMap<String, Ci>>,
    /// App viết code đang dùng, và mốc đã tính tới.
    code: Option<(String, Ms)>,
}

impl Coding {
    /// Số đóng góp mỗi ngày, phần tử cuối là hôm nay. GitHub bỏ qua kho riêng, nhánh phụ, và tính chậm tới một ngày,
    /// nên lấy số lớn hơn giữa GitHub và commit đếm được trên máy.
    pub fn days(&self, clock: &Clock) -> Vec<u32> {
        let today = day_number(clock);
        let hub = self.github.as_ref().map_or(&[][..], |g| &g.days);
        let local = &self.commits;
        let last = self.github.as_ref().and_then(|g| g.last_day);
        let at = |v: &[u32], end: Option<i64>, day| {
            let i = v.len() as i64 - 1 + (day - end.unwrap_or(today));
            v.get(i as usize).copied().unwrap_or(0)
        };
        // Qua nửa đêm, dữ liệu cũ vẫn nằm đúng ngày cho tới lần cập nhật tiếp theo.
        let n = hub.len().max(local.days.len());
        (0..n).rev().map(|back| {
            let day = today - back as i64;
            at(hub, last, day).max(at(&local.days, local.last_day, day))
        }).collect()
    }

    /// Danh sách kho tạm đang hiện theo bộ lọc và ô tìm hiện tại.
    pub fn shown_clips(&self) -> Vec<&Clip> {
        clip_kind::shown(&self.clips, self.clip_ui.filter, &self.clip_ui.query)
    }

    pub(crate) fn sync_clip_selection(&mut self) {
        let shown = clip_kind::shown(&self.clips, self.clip_ui.filter, &self.clip_ui.query);
        if self.clip_ui.selected.is_none_or(|id| !shown.iter().any(|c| c.id == id)) {
            // Mục ghim nằm trên cùng, nhưng mở ra rồi Enter thì phải dán thứ vừa chép.
            let first = shown.iter().find(|c| !c.pinned).or(shown.first()).map(|c| c.id);
            self.clip_ui.selected = first;
            self.clip_ui.scroll_turn = self.clip_ui.scroll_turn.wrapping_add(1);
        }
    }
}

/// Những gì cần đọc cho nơi đang mở và cho các cụm trên thanh.
fn look(open: Option<&Open>, ports: bool, project: bool, walls: Option<WallAsk>) -> Look {
    let none = Look { project, ports, containers: ports, walls, ..Look::default() };
    match open.map(|o| &o.place) {
        Some(Place::Panel(Page::Sweep)) => Look { project: true, ..none },
        Some(Place::Panel(Page::Project) | Place::Card(Card::Project)) => Look { project: true, changes: true, ..none },
        Some(Place::Panel(Page::Ports)) => Look { ports: true, containers: true, ..none },
        Some(Place::Panel(Page::Quota) | Place::Card(Card::Quota)) => Look { tokens: true, ..none },
        Some(Place::Card(Card::GitHub)) => Look { github: true, ..none },
        Some(Place::Card(Card::Walls(tab))) => Look { walls: Some((*tab).into()), ..none },
        _ => none,
    }
}

fn day_number(c: &Clock) -> i64 {
    crate::widget::time::day_number(c.year, c.month, c.day)
}

impl App {
    /// Bảy ngày gần nhất, hôm nay ở cuối: thứ trong tuần (0 là thứ hai) và số giây viết code.
    pub fn code_week(&self) -> [(u8, u32); 7] {
        let today = day_number(&self.clock);
        std::array::from_fn(|i| {
            let back = 6 - i as i64;
            let total = self.saved.code.iter().filter(|d| d.day == today - back).flat_map(|d| &d.apps).map(|a| a.1).sum();
            ((i64::from(self.clock.weekday) - back).rem_euclid(7) as u8, total)
        })
    }

    /// Thời gian code hôm nay của từng app, nhiều nhất đứng trước.
    pub fn code_today(&self) -> &[(String, u32)] {
        let today = day_number(&self.clock);
        self.saved.code.iter().find(|d| d.day == today).map_or(&[], |d| &d.apps)
    }

    /// Cộng thời gian từ lần trước cho app viết code đang dùng. Gọi trước khi xử lý mỗi tin.
    pub(crate) fn code_count(&mut self, now: Ms) {
        let Some((name, since)) = &mut self.coding.private.code else { return };
        let spent = now.saturating_sub(*since);
        if spent < 1_000 {
            return;
        }
        *since += spent / 1_000 * 1_000;
        if spent > SLEPT_MS {
            return;
        }
        let (name, secs, day) = (name.clone(), (spent / 1_000) as u32, day_number(&self.clock));
        let days = &mut self.saved.code;
        if days.last().is_none_or(|d| d.day < day) {
            days.push(CodeDay { day, apps: vec![] });
            let extra = days.len().saturating_sub(CODE_DAYS);
            days.drain(..extra);
        }
        let Some(today) = days.iter_mut().find(|d| d.day == day) else { return };
        match today.apps.iter_mut().find(|a| a.0 == name) {
            Some(a) => a.1 += secs,
            None => today.apps.push((name, secs)),
        }
        today.apps.sort_by_key(|a| std::cmp::Reverse(a.1));
        self.unsaved = true;
    }

    fn code_app(&self) -> Option<String> {
        let c = &self.config.coding_time;
        if !c.enabled || self.away || self.idle || self.clock.year == 0 {
            return None;
        }
        let app = self.apps.iter().find(|a| a.windows.iter().any(|w| w.active))?;
        let (id, name) = (app.id.to_lowercase(), app.name.to_lowercase());
        let extra = c.apps.iter().map(|a| a.to_lowercase()).any(|a| !a.is_empty() && (name == a || id.contains(&a)));
        (extra || CODE_APPS.iter().any(|a| id.contains(a))).then(|| app.name.clone())
    }

    /// Ghi thời gian code ra file nếu có phần chưa ghi.
    pub(crate) fn code_save(&mut self, fx: &mut Vec<Effect>) {
        if std::mem::take(&mut self.unsaved) {
            fx.push(Effect::Save(Box::new(self.saved.clone())));
        }
    }

    /// Gọi sau khi xử lý mỗi tin: đổi app đang tính giờ, và báo những nguồn cần đọc.
    pub(crate) fn coding_after(&mut self, now: Ms, fx: &mut Vec<Effect>) {
        let app = self.code_app();
        if self.coding.private.code.as_ref().map(|c| &c.0) != app.as_ref() {
            self.coding.private.code = app.map(|a| (a, now));
        }
        let look = if self.away {
            Look::default()
        } else {
            let ports = self.side_of("dev_ports").is_some() || self.tile_visible("dev_ports");
            let walls = self.settings.as_ref().filter(|s| s.tab == crate::settings::Tab::Walls && s.find.trim().is_empty());
            let mut look = look(self.open.as_ref(), ports, self.tile_visible("project"), walls.map(|s| s.wall_ask()));
            // Mục Giới thiệu cũng hiện số token nên phải đọc khi đang mở.
            look.tokens |= self.settings.as_ref().is_some_and(|s| s.tab == crate::settings::Tab::About);
            look
        };
        if look != self.coding.private.look {
            if look.walls != self.coding.private.look.walls {
                // Ảnh của nhóm trước không được nháy lên dưới tên nhóm mới, và thẻ đóng thì trả bộ nhớ.
                self.coding.walls = None;
            }
            self.coding.private.look = look;
            fx.push(Effect::Look(look));
        }
        if !matches!(self.open, Some(Open { place: Place::Panel(Page::Ports), .. })) {
            self.coding.confirm = None;
        }
        if matches!(self.open, Some(Open { place: Place::Panel(Page::Clips), .. })) {
            self.coding.sync_clip_selection();
        } else {
            let ui = &mut self.coding.clip_ui;
            ui.preview = None;
            ui.selected = None;
            ui.filter = Filter::All;
            if !ui.query.is_empty() {
                ui.query.clear();
                ui.query_turn = ui.query_turn.wrapping_add(1);
            }
        }
    }

    pub(crate) fn coding_tick(&mut self, now: Ms, fx: &mut Vec<Effect>) {
        if now >= self.coding.private.confirm_until {
            self.coding.confirm = None;
        }
        if self.coding.clip_ui.undo.as_ref().is_some_and(|u| now >= u.until) {
            self.coding.clip_ui.undo = None;
            fx.push(Effect::ClipCommitDrop);
        }
    }

    pub(crate) fn coding_wake(&self) -> Option<Ms> {
        let port = self.coding.confirm.map(|_| self.coding.private.confirm_until);
        let undo = self.coding.clip_ui.undo.as_ref().map(|u| u.until);
        match (port, undo) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    pub(crate) fn coding_clock(&mut self, fx: &mut Vec<Effect>) {
        if self.clock.minute.is_multiple_of(SAVE_MINUTES) {
            self.code_save(fx);
        }
    }

    pub(crate) fn coding_event(&mut self, now: Ms, ev: Event) {
        let focus = self.is_focus();
        let c = &mut self.coding;
        match ev {
            Event::Project(p) => c.project = p,
            Event::Commits(days) => c.commits = days,
            Event::GitHub(github) => {
                if let Some(g) = github.as_ref().filter(|g| g.state == GitHubState::Ok) {
                    let ci = g.mine.iter().map(|p| (p.url.clone(), p.ci)).collect();
                    if let Some(before) = c.private.ci.replace(ci) {
                        for p in &g.mine {
                            let was = before.get(&p.url);
                            // PR lần đầu thấy đã lỗi sẵn thì không phải tin mới.
                            if matches!(p.ci, Ci::Failed(_)) && was.is_some_and(|w| !matches!(w, Ci::Failed(_))) {
                                self.state.pill.push(now, News::Ci(p.clone()), focus);
                            }
                        }
                    }
                }
                c.github = github;
            }
            Event::Ports(ports) => {
                // Cổng vừa đổi chủ thì phải hỏi lại, không thì tắt nhầm tiến trình mới.
                c.confirm = c.confirm.filter(|&p| ports.iter().any(|x| (x.port, x.pid) == p));
                c.ports = ports;
            }
            Event::Containers(list) => c.containers = list,
            Event::Sites(sites) => {
                for s in sites.iter().filter(|s| s.down.is_some()) {
                    if c.sites.iter().any(|o| o.url == s.url && o.down.is_none()) {
                        self.state.pill.push(now, News::Site(s.clone()), focus);
                    }
                }
                c.sites = sites;
            }
            Event::Clips(clips) => {
                c.clips = clips;
                if c.clip_ui.preview.as_ref().is_some_and(|p| !c.clips.iter().any(|x| x.id == p.id)) {
                    c.clip_ui.preview = None;
                }
                c.sync_clip_selection();
            }
            Event::ClipBody(id, body) => {
                if let Some(p) = &mut c.clip_ui.preview
                    && p.id == id
                {
                    match body {
                        Some(b) => p.body = Some(b),
                        None => c.clip_ui.preview = None,
                    }
                }
            }
            // Trả lời tới muộn của nhóm đã đóng thì bỏ.
            Event::Walls(walls) if c.private.look.walls == Some(walls.ask) => c.walls = Some(walls),
            Event::Tokens(tokens) => c.tokens = tokens,
            Event::Hooks(hooks) => c.hooks = hooks,
            Event::Idle(idle) => self.idle = idle,
            Event::Say(text) => self.state.pill.show_said(now, text, ERROR_MS),
            _ => {}
        }
    }

    /// Đổi hình nền cho một màn hình, `None` là mọi màn hình.
    pub(crate) fn wall_do(&mut self, on: Option<MonitorId>, action: Action, fx: &mut Vec<Effect>) {
        let c = &mut self.coding;
        fx.push(match action {
            Action::WallSet(id) => {
                if let Some(w) = &mut c.walls {
                    w.busy = Some(id.clone());
                }
                Effect::WallSet(on, id)
            }
            Action::WallRandom => match c.private.look.walls {
                Some(ask) => Effect::WallRandom(on, ask.tab),
                None => return,
            },
            Action::WallUndo => Effect::WallUndo(on),
            Action::WallPick => Effect::WallPick(on),
            _ => return,
        });
    }

    pub(crate) fn coding_action(&mut self, now: Ms, mon: MonitorId, action: Action, fx: &mut Vec<Effect>) {
        let c = &mut self.coding;
        match action {
            Action::PortOpen(port) => fx.push(Effect::OpenUrl(format!("http://localhost:{port}"))),
            Action::PortKill(port) => {
                let Some(pid) = c.ports.iter().find(|p| p.port == port).map(|p| p.pid) else { return };
                if c.confirm == Some((port, pid)) {
                    c.confirm = None;
                    fx.push(Effect::KillPort(port, pid));
                } else {
                    c.confirm = Some((port, pid));
                    c.private.confirm_until = now + CONFIRM_MS;
                }
            }
            Action::ContainerRun(id, on) => fx.push(Effect::ContainerRun(id, on)),
            Action::Url(url) => fx.push(Effect::OpenUrl(url)),
            Action::Copy(text) => {
                fx.push(Effect::Copy(text));
                self.state.pill.show_said(now, crate::t!("Đã chép", "Copied").into(), crate::pill::FEEDBACK_MS);
            }
            Action::ClipCopy(id) => {
                fx.push(Effect::ClipCopy(id));
                self.state.pill.show_said(now, crate::t!("Đã chép", "Copied").into(), FEEDBACK_MS);
                self.set_open(None, fx);
            }
            Action::ClipDrop(id) => self.clip_drop(now, id, fx),
            Action::ClipClear => {
                c.clips.retain(|x| x.pinned);
                c.clip_ui.undo = None;
                if c.clip_ui.preview.as_ref().is_some_and(|p| !c.clips.iter().any(|x| x.id == p.id)) {
                    c.clip_ui.preview = None;
                }
                c.sync_clip_selection();
                fx.push(Effect::ClipClear);
            }
            Action::Clip(what) => self.clip_do(now, what, fx),
            Action::WallSet(_) | Action::WallRandom | Action::WallUndo | Action::WallPick => self.wall_do(Some(mon), action, fx),
            Action::Hook(tool, on) => {
                // Công tắc đổi ngay. Không ghi được thì nguồn gửi lại trạng thái thật.
                if let Some(h) = c.hooks.iter_mut().find(|h| h.tool == tool) {
                    h.on = on;
                }
                fx.push(Effect::Hook(tool, on));
            }
            Action::GitHubLogin => {
                self.set_open(None, fx);
                fx.push(Effect::GitHubLogin);
            }
            _ => {}
        }
    }

    fn clip_do(&mut self, now: Ms, what: ClipDo, fx: &mut Vec<Effect>) {
        match what {
            ClipDo::Query(q) => {
                self.coding.clip_ui.query = q;
                self.coding.sync_clip_selection();
            }
            ClipDo::ClearQuery => {
                self.coding.clip_ui.query.clear();
                self.coding.clip_ui.query_turn = self.coding.clip_ui.query_turn.wrapping_add(1);
                self.coding.sync_clip_selection();
            }
            ClipDo::Filter(filter) => {
                self.coding.clip_ui.filter = filter;
                self.coding.sync_clip_selection();
            }
            ClipDo::Nav(nav) => self.clip_nav(now, nav, fx),
            ClipDo::Pin(id) => self.clip_pin(now, id, fx),
            ClipDo::Undo => {
                if self.coding.clip_ui.undo.take().is_some() {
                    fx.push(Effect::ClipUndo);
                }
            }
            ClipDo::Preview(id) => self.clip_preview(id, fx),
            ClipDo::ClosePreview => {
                self.coding.clip_ui.preview = None;
            }
            ClipDo::Zoom(delta) => {
                if let Some(p) = &mut self.coding.clip_ui.preview {
                    if delta == 0 {
                        p.zoom = 100;
                    } else {
                        let idx = ZOOM_STEPS.iter().position(|&z| z == p.zoom).unwrap_or(0);
                        let next = if delta > 0 {
                            (idx + 1).min(ZOOM_STEPS.len() - 1)
                        } else {
                            idx.saturating_sub(1)
                        };
                        p.zoom = ZOOM_STEPS[next];
                    }
                }
            }
            ClipDo::Fix(fix) => {
                let Some(p) = &mut self.coding.clip_ui.preview else { return };
                match &p.body {
                    Some(ClipBody::Text { cut: true, .. }) => {
                        p.result = None;
                        p.error = Some(crate::t!("Bản gốc dài quá 200 KB nên chỉ xem trước, không biến đổi.", "Preview only. Source exceeds 200 KB.").into());
                    }
                    Some(ClipBody::Text { text, cut: false }) => match clip_fix::apply(fix, text) {
                        Ok(out) => {
                            p.result = Some((fix, out));
                            p.error = None;
                        }
                        Err(err) => {
                            p.result = None;
                            p.error = Some(err);
                        }
                    },
                    _ => {}
                }
            }
            ClipDo::FixReset => {
                if let Some(p) = &mut self.coding.clip_ui.preview {
                    p.result = None;
                    p.error = None;
                }
            }
            ClipDo::CopyResult => {
                let text = self.coding.clip_ui.preview.as_ref().and_then(|p| {
                    p.result.as_ref().map(|(_, s)| s.clone()).or_else(|| match p.body.as_ref()? {
                        ClipBody::Text { text, .. } => Some(text.clone()),
                        ClipBody::Files(paths) => Some(paths.clone()),
                        ClipBody::Image(_) => None,
                    })
                });
                if let Some(t) = text {
                    fx.push(Effect::Copy(t));
                    self.state.pill.show_said(now, crate::t!("Đã chép", "Copied").into(), FEEDBACK_MS);
                }
            }
            ClipDo::Paste { id, plain } => {
                self.set_open(None, fx);
                fx.push(Effect::ClipPaste { id, plain });
            }
        }
    }

    fn clip_nav(&mut self, now: Ms, nav: Nav, fx: &mut Vec<Effect>) {
        if let Some(preview_id) = self.coding.clip_ui.preview.as_ref().map(|p| p.id) {
            match nav {
                Nav::Space => self.coding.clip_ui.preview = None,
                Nav::Enter { shift, .. } => {
                    self.set_open(None, fx);
                    fx.push(Effect::ClipPaste { id: preview_id, plain: shift });
                }
                Nav::Pin => self.clip_pin(now, preview_id, fx),
                Nav::Delete => self.clip_drop(now, preview_id, fx),
                _ => {}
            }
            return;
        }
        let shown: Vec<u32> = self.coding.shown_clips().iter().map(|c| c.id).collect();
        let active = || {
            self.coding
                .clip_ui
                .selected
                .filter(|id| shown.contains(id))
                .or_else(|| shown.first().copied())
        };
        match nav {
            Nav::Up | Nav::Down => {
                if shown.is_empty() {
                    self.coding.clip_ui.selected = None;
                    return;
                }
                let cur = self.coding.clip_ui.selected.and_then(|id| shown.iter().position(|&x| x == id));
                let next = match (cur, nav) {
                    (Some(i), Nav::Down) => (i + 1) % shown.len(),
                    (Some(i), Nav::Up) => (i + shown.len() - 1) % shown.len(),
                    (None, Nav::Up) => shown.len() - 1,
                    _ => 0,
                };
                self.coding.clip_ui.selected = Some(shown[next]);
                self.coding.clip_ui.scroll_turn = self.coding.clip_ui.scroll_turn.wrapping_add(1);
            }
            Nav::Left | Nav::Right => {
                let cur = FILTERS.iter().position(|(f, _)| *f == self.coding.clip_ui.filter).unwrap_or(0);
                let next = if nav == Nav::Right {
                    (cur + 1) % FILTERS.len()
                } else {
                    (cur + FILTERS.len() - 1) % FILTERS.len()
                };
                self.coding.clip_ui.filter = FILTERS[next].0;
                self.coding.sync_clip_selection();
            }
            Nav::Enter { shift, .. } => {
                if let Some(id) = active() {
                    self.set_open(None, fx);
                    fx.push(Effect::ClipPaste { id, plain: shift });
                }
            }
            Nav::Digit(d) if (1..=9).contains(&d) && self.coding.clip_ui.query.is_empty() => {
                if let Some(&id) = shown.get((d - 1) as usize) {
                    self.set_open(None, fx);
                    fx.push(Effect::ClipPaste { id, plain: false });
                }
            }
            Nav::Pin => {
                if let Some(id) = active() {
                    self.clip_pin(now, id, fx);
                }
            }
            Nav::Delete => {
                if let Some(id) = active() {
                    self.clip_drop(now, id, fx);
                }
            }
            Nav::Space => {
                if let Some(id) = active() {
                    self.clip_preview(id, fx);
                }
            }
            Nav::Digit(_) => {}
        }
    }

    fn clip_pin(&mut self, now: Ms, id: u32, fx: &mut Vec<Effect>) {
        let Some(clip) = self.coding.clips.iter().find(|c| c.id == id) else { return };
        if matches!(clip.kind, ClipKind::Image(..) | ClipKind::Files(_)) {
            self.state.pill.show_said(now, crate::t!("Chỉ ghim được đoạn chữ", "Only text can be pinned").into(), FEEDBACK_MS);
            return;
        }
        if !clip.pinned && self.coding.clips.iter().filter(|c| c.pinned).count() >= MAX_PINNED_CLIPS {
            self.state.pill.show_said(now, crate::tf!("Tối đa {MAX_PINNED_CLIPS} mục ghim", "Pin up to {MAX_PINNED_CLIPS} items"), FEEDBACK_MS);
            return;
        }
        fx.push(Effect::ClipPin(id));
    }

    fn clip_drop(&mut self, now: Ms, id: u32, fx: &mut Vec<Effect>) {
        let Some(line) = self.coding.clips.iter().find(|c| c.id == id).map(|c| c.line.clone()) else { return };
        let shown: Vec<u32> = self.coding.shown_clips().iter().map(|c| c.id).collect();
        let next_sel = shown.iter().position(|&x| x == id).and_then(|pos| {
            shown.get(pos + 1).or_else(|| pos.checked_sub(1).and_then(|p| shown.get(p))).copied()
        });
        self.coding.clips.retain(|x| x.id != id);
        self.coding.clip_ui.selected = next_sel;
        if self.coding.clip_ui.preview.as_ref().is_some_and(|p| p.id == id) {
            self.coding.clip_ui.preview = None;
        }
        self.coding.clip_ui.undo = Some(ClipUndo { line, until: now.saturating_add(CLIP_UNDO_MS) });
        self.coding.sync_clip_selection();
        fx.push(Effect::ClipDrop(id));
    }

    fn clip_preview(&mut self, id: u32, fx: &mut Vec<Effect>) {
        if !self.coding.clips.iter().any(|c| c.id == id) {
            return;
        }
        self.coding.clip_ui.selected = Some(id);
        self.coding.clip_ui.preview = Some(ClipPreview { id, body: None, result: None, error: None, zoom: 100 });
        fx.push(Effect::ClipRead(id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Pill;
    use crate::config::Config;
    use crate::msg::{Hot, Msg};

    fn app() -> App {
        let mut app = App::new(Config::default(), Saved::default());
        app.on(0, Msg::Event(Event::Clock(clock(24, 10, 1))));
        app
    }

    fn clock(day: u8, hour: u8, minute: u8) -> Clock {
        let unix = i64::from(day) * 86_400 + i64::from(hour) * 3_600 + i64::from(minute) * 60;
        Clock { unix, year: 2026, month: 12, day, weekday: (day - 21) % 7, hour, minute }
    }

    fn using(id: &str, name: &str) -> Event {
        let window = AppWindow { id: 1, title: String::new(), monitor: 0, minimized: false, active: true, attention: false, used: 1 };
        Event::Apps(vec![AppEntry { id: id.into(), name: name.into(), icon: None, windows: vec![window] }])
    }

    fn pull(url: &str, ci: Ci) -> Pull {
        Pull {
            url: url.into(),
            repo: "api".into(),
            number: 1,
            title: "x".into(),
            branch: "b".into(),
            updated: 0,
            ci,
        }
    }

    fn github(mine: Vec<Pull>) -> Event {
        Event::GitHub(Some(GitHub { last_day: None, state: GitHubState::Ok, read_at: 0, reviews: vec![], mine, days: vec![] }))
    }

    fn site(url: &str, down: Option<Unix>) -> Site {
        Site { name: url.into(), url: url.into(), host: url.into(), history: vec![], down }
    }

    #[test]
    fn wallpaper_page_loads_pictures_only_while_it_is_open() {
        use crate::settings::{Do, Tab};
        let mut app = App::new(Config::default(), Saved::default());
        app.monitors = vec![MonitorInfo { rect: Rect { x: 0, y: 0, w: 1920, h: 1080 }, scale: 1.0, hz: 60 }; 2];
        let mut now = 0;
        let mut go = |what: Do| {
            now += 10;
            app.on(now, Msg::Do(0, Action::Settings(what)))
        };
        let asked = |fx: &[Effect]| fx.iter().rev().find_map(|e| match e { Effect::Look(l) => Some(l.walls), _ => None });
        assert_eq!(asked(&go(Do::Open(Tab::Walls))), Some(Some(WallAsk { tab: WallTab::Art, big: true })));
        assert_eq!(asked(&go(Do::WallTab(WallTab::Nature))), Some(Some(WallAsk { tab: WallTab::Nature, big: true })));

        let set = || Do::Wall(Box::new(Action::WallSet("art-1".into())));
        assert!(go(set()).contains(&Effect::WallSet(None, "art-1".into())));
        go(Do::WallOn(Some(1)));
        assert!(go(set()).contains(&Effect::WallSet(Some(1), "art-1".into())));
        assert_eq!(asked(&go(Do::Open(Tab::Look))), Some(None));
    }

    #[test]
    fn todays_count_uses_local_commits_when_github_lags() {
        let mut app = app();
        assert!(app.coding.days(&app.clock).is_empty());
        app.on(1, Msg::Event(Event::Commits(crate::data::LocalCommits { days: vec![0, 40], ..Default::default() })));
        assert_eq!(app.coding.days(&app.clock), [0, 40]);
        let hub = GitHub { last_day: None, state: GitHubState::Ok, read_at: 0, reviews: vec![], mine: vec![], days: vec![3, 7, 9, 0] };
        app.on(2, Msg::Event(Event::GitHub(Some(hub))));
        assert_eq!(app.coding.days(&app.clock), [3, 7, 9, 40]);
        let last = Some(crate::widget::time::day_number(2026, 12, 31));
        app.coding.github.as_mut().unwrap().last_day = last;
        app.coding.commits.last_day = last;
        let next = Clock { year: 2027, month: 1, day: 1, ..Clock::default() };
        assert_eq!(app.coding.days(&next), [7, 9, 40, 0]);
    }

    #[test]
    fn day_numbers() {
        let day = |year, month, day| day_number(&Clock { year, month, day, ..Clock::default() });
        assert_eq!((day(1970, 1, 1), day(2000, 3, 1), day(2026, 12, 24)), (0, 11_017, 20_811));
        assert_eq!(day(2024, 3, 1) - day(2024, 2, 28), 2);
    }

    #[test]
    fn only_code_apps_count_and_not_while_away_idle_or_asleep() {
        let mut app = app();
        app.on(1_000, Msg::Event(using("c:\\x\\code.exe", "Visual Studio Code")));
        app.on(31_000, Msg::Event(using("c:\\x\\chrome.exe", "Chrome")));
        assert_eq!(app.code_today(), [("Visual Studio Code".to_string(), 30)]);
        app.on(60_000, Msg::Event(using("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App", "Terminal")));
        app.on(100_000, Msg::Event(Event::Idle(true)));
        app.on(150_000, Msg::Event(Event::Idle(false)));
        app.on(160_000, Msg::Event(Event::Away(true)));
        app.on(200_000, Msg::Event(Event::Away(false)));
        // Máy ngủ một tiếng mà không báo khoá.
        app.on(3_800_000, Msg::Event(Event::Clock(clock(24, 11, 4))));
        app.on(3_810_000, Msg::Event(using("c:\\x\\chrome.exe", "Chrome")));
        assert_eq!(app.code_today(), [("Terminal".to_string(), 60), ("Visual Studio Code".to_string(), 30)]);
    }

    #[test]
    fn code_time_is_kept_by_day_and_saved_every_five_minutes() {
        let mut app = app();
        app.config.coding_time.apps = vec!["Blender".into()];
        app.saved.code = vec![CodeDay { day: 1, apps: vec![("Cũ".into(), 9)] }];
        app.on(0, Msg::Event(using("c:\\x\\blender.exe", "Blender")));
        assert!(!app.on(60_000, Msg::Event(Event::Clock(clock(24, 10, 2)))).iter().any(|f| matches!(f, Effect::Save(_))));
        assert!(app.on(120_000, Msg::Event(Event::Clock(clock(24, 10, 5)))).iter().any(|f| matches!(f, Effect::Save(_))));
        // Qua ngày thì sang cột mới, và chỉ giữ tám ngày.
        for (i, day) in (25..=31).enumerate() {
            app.on(180_000 + i as Ms * 60_000, Msg::Event(Event::Clock(clock(day, 0, 1))));
        }
        app.on(600_000, Msg::Event(Event::Clock(clock(31, 0, 2))));
        assert_eq!((app.saved.code.len(), app.saved.code[0].day), (8, 20_811));
        let week = app.code_week();
        assert_eq!(week[6].0, app.clock.weekday);
        assert_eq!(week[5].1, 60);
        app.config.coding_time.enabled = false;
        app.on(601_000, Msg::Event(Event::Wake));
        let before = app.saved.code.clone();
        app.on(640_000, Msg::Event(Event::Wake));
        assert_eq!(app.saved.code, before);
    }

    #[test]
    fn sources_are_read_only_where_they_show() {
        let mut app = app();
        app.config.pill.tiles.extend(["project", "dev_ports"].map(String::from));
        let mut go = |now, place| app.on(now, Msg::Do(0, Action::Open(place)));
        let home = go(10, Place::Panel(Page::Home));
        assert!(home.contains(&Effect::Look(Look { project: true, ports: true, containers: true, ..Look::default() })));
        let ports = go(20, Place::Panel(Page::Ports));
        assert!(ports.contains(&Effect::Look(Look { ports: true, containers: true, ..Look::default() })));
        let walls = go(30, Place::Card(Card::Walls(WallTab::Nature)));
        assert!(walls.contains(&Effect::Look(Look { walls: Some(WallTab::Nature.into()), ..Look::default() })));
        assert!(app.on(40, Msg::Event(Event::Away(true))).contains(&Effect::Look(Look::default())));
        assert!(app.on(50, Msg::Event(Event::Away(false))).iter().any(|f| matches!(f, Effect::Look(l) if l.walls.is_some())));
        assert!(app.on(60, Msg::Do(0, Action::Dismiss)).contains(&Effect::Look(Look::default())));
    }

    #[test]
    fn walls_of_another_tab_are_dropped() {
        let mut app = app();
        let walls = |tab| Walls { ask: WallAsk::from(tab), state: WallsState::Ok, list: vec![], current: vec![], busy: None, undo: false };
        app.on(10, Msg::Do(0, Action::Open(Place::Card(Card::Walls(WallTab::Art)))));
        app.on(20, Msg::Event(Event::Walls(walls(WallTab::Nature))));
        assert!(app.coding.walls.is_none());
        app.on(30, Msg::Event(Event::Walls(walls(WallTab::Art))));
        assert!(app.coding.walls.is_some());
        app.on(40, Msg::Do(0, Action::Dismiss));
        assert!(app.coding.walls.is_none());
    }

    #[test]
    fn a_test_that_breaks_is_news_only_once() {
        let mut app = app();
        // Lần đọc đầu và PR mới thấy lần đầu không phải tin.
        app.on(10, Msg::Event(github(vec![pull("a", Ci::Failed(1)), pull("b", Ci::Running)])));
        assert_eq!(app.pill, Pill::Date);
        app.on(20, Msg::Event(github(vec![pull("b", Ci::Failed(2)), pull("c", Ci::Failed(1))])));
        assert_eq!(app.pill, Pill::Ci(pull("b", Ci::Failed(2))));
        assert!(app.on(30, Msg::Do(0, Action::PillClick)).contains(&Effect::OpenUrl("b".into())));
        app.on(40, Msg::Event(github(vec![pull("b", Ci::Failed(3))])));
        assert_eq!(app.pill, Pill::Date);
    }

    #[test]
    fn a_server_going_down_is_news_and_opens_its_page() {
        let mut app = app();
        app.on(10, Msg::Event(Event::Sites(vec![site("a", Some(5)), site("b", None)])));
        assert_eq!(app.pill, Pill::Date);
        app.on(20, Msg::Event(Event::Sites(vec![site("a", Some(5)), site("b", Some(15))])));
        assert_eq!(app.pill, Pill::Site(site("b", Some(15))));
        app.on(30, Msg::Do(0, Action::PillClick));
        assert_eq!(app.open.as_ref().map(|o| o.place.clone()), Some(Place::Panel(Page::Sites)));
    }

    #[test]
    fn closing_a_port_needs_two_presses_within_3_seconds() {
        let mut app = app();
        let port = Port { port: 5173, pid: 9, logo: None, icon: None, name: "Vite".into(), place: "web".into(), web: true };
        app.on(0, Msg::Do(0, Action::Open(Place::Panel(Page::Ports))));
        app.on(0, Msg::Event(Event::Ports(vec![port.clone()])));
        let kill = |app: &mut App, now| app.on(now, Msg::Do(0, Action::PortKill(5173))).contains(&Effect::KillPort(5173, 9));
        assert!(!kill(&mut app, 10));
        assert_eq!(app.coding.confirm, Some((5173, 9)));
        app.on(3_010, Msg::Event(Event::Wake));
        assert_eq!(app.coding.confirm, None);
        assert!(!kill(&mut app, 4_000));
        assert!(kill(&mut app, 5_000));
        // Cổng đã tự đóng, hoặc rời trang, thì lần bấm trước không còn giá trị.
        assert!(!kill(&mut app, 6_000));
        app.on(6_100, Msg::Event(Event::Ports(vec![])));
        assert_eq!(app.coding.confirm, None);
        app.on(6_200, Msg::Event(Event::Ports(vec![port.clone()])));
        assert!(!kill(&mut app, 6_300));
        // Trong lúc chờ, tiến trình khác giành mất cổng: lần bấm thứ hai không được tắt nó.
        app.on(6_350, Msg::Event(Event::Ports(vec![Port { pid: 77, ..port }])));
        assert_eq!(app.coding.confirm, None);
        assert!(!app.on(6_380, Msg::Do(0, Action::PortKill(5173))).iter().any(|e| matches!(e, Effect::KillPort(..))));
        app.on(6_400, Msg::Do(0, Action::Back));
        assert_eq!(app.coding.confirm, None);
    }

    #[test]
    fn a_new_config_asks_the_open_place_to_be_read_again() {
        let mut app = app();
        let opened = app.on(0, Msg::Do(0, Action::Open(Place::Panel(Page::Ports))));
        let look = Effect::Look(Look { ports: true, containers: true, ..Look::default() });
        assert!(opened.contains(&look));
        // Đổi cấu hình thì nguồn được tạo lại, và nguồn mới chưa biết đang mở gì.
        assert!(app.on(10, Msg::Event(Event::Config(Box::new(app.config.clone())))).contains(&look));
        assert!(!app.on(20, Msg::Event(Event::Wake)).contains(&look));
    }

    fn sample_clips() -> Vec<Clip> {
        vec![
            Clip { id: 10, kind: ClipKind::Json, line: r#"{"a":1}"#.into(), thumb: None, at: 100, pinned: true },
            Clip { id: 11, kind: ClipKind::Link, line: "github.com/pilune".into(), thumb: None, at: 90, pinned: false },
            Clip { id: 12, kind: ClipKind::Image(800, 600), line: "Ảnh 800 × 600".into(), thumb: None, at: 80, pinned: false },
            Clip { id: 13, kind: ClipKind::Text, line: "Cảm ơn bạn".into(), thumb: None, at: 70, pinned: false },
        ]
    }

    #[test]
    fn clip_keyboard_nav_quick_paste_pin_delete_undo_and_preview() {
        let mut app = app();
        app.on(0, Msg::Event(Event::Clips(sample_clips())));
        app.on(10, Msg::Do(0, Action::Open(Place::Panel(Page::Clips))));
        assert_eq!(app.direct, None, "mở bằng chuột thì bấm vào mục chỉ chép");
        // Mở ra đứng sẵn ở mục vừa chép, không phải mục ghim nằm trên cùng.
        assert_eq!(app.coding.clip_ui.selected, Some(11));

        // Mũi tên xuống/lên đi qua danh sách.
        app.on(20, Msg::Do(0, Action::Clip(ClipDo::Nav(Nav::Down))));
        assert_eq!(app.coding.clip_ui.selected, Some(12));
        app.on(25, Msg::Do(0, Action::Clip(ClipDo::Nav(Nav::Up))));
        app.on(30, Msg::Do(0, Action::Clip(ClipDo::Nav(Nav::Up))));
        assert_eq!(app.coding.clip_ui.selected, Some(10));

        // Enter dán vào cửa sổ trước đó và đóng bảng; Shift+Enter dán chữ trơn.
        let fx = app.on(40, Msg::Do(0, Action::Clip(ClipDo::Nav(Nav::Enter { ctrl: false, shift: false }))));
        assert!(fx.contains(&Effect::ClipPaste { id: 10, plain: false }));
        assert!(app.open.is_none());

        // Win+V: Enter dán đúng thứ vừa chép, bấm chuột vào mục cũng dán.
        app.on(50, Msg::Do(0, Action::Hot(Hot::Clips)));
        assert_eq!(app.direct, Some(Page::Clips));
        let fx = app.on(60, Msg::Do(0, Action::Clip(ClipDo::Nav(Nav::Enter { ctrl: false, shift: true }))));
        assert!(fx.contains(&Effect::ClipPaste { id: 11, plain: true }));
        assert!(app.open.is_none() && app.direct.is_none());

        // Phím 1..9 dán nhanh khi ô tìm đang trống, không dán khi đang gõ tìm.
        app.on(70, Msg::Do(0, Action::Open(Place::Panel(Page::Clips))));
        app.on(75, Msg::Do(0, Action::Clip(ClipDo::Query("ban".into()))));
        let fx = app.on(80, Msg::Do(0, Action::Clip(ClipDo::Nav(Nav::Digit(1)))));
        assert!(!fx.iter().any(|e| matches!(e, Effect::ClipPaste { .. })));
        app.on(85, Msg::Do(0, Action::Clip(ClipDo::ClearQuery)));
        let fx = app.on(90, Msg::Do(0, Action::Clip(ClipDo::Nav(Nav::Digit(2)))));
        assert!(fx.contains(&Effect::ClipPaste { id: 11, plain: false }));

        // Ctrl+P ghim mục chữ, từ chối ảnh.
        app.on(100, Msg::Do(0, Action::Open(Place::Panel(Page::Clips))));
        let fx = app.on(110, Msg::Do(0, Action::Clip(ClipDo::Nav(Nav::Pin)))); // id 11 (Link)
        assert!(fx.contains(&Effect::ClipPin(11)));
        app.on(115, Msg::Do(0, Action::Clip(ClipDo::Nav(Nav::Down)))); // id 12 (Image)
        let fx = app.on(120, Msg::Do(0, Action::Clip(ClipDo::Nav(Nav::Pin))));
        assert!(!fx.iter().any(|e| matches!(e, Effect::ClipPin(_))));

        // Del xoá và mở hoàn tác 5 giây; bấm Hoàn tác gửi ClipUndo; để quá 5 giây gửi ClipCommitDrop.
        let fx = app.on(10_000, Msg::Do(0, Action::Clip(ClipDo::Nav(Nav::Delete))));
        assert!(fx.contains(&Effect::ClipDrop(12)));
        assert_eq!(app.coding.clip_ui.undo.as_ref().map(|u| u.until), Some(15_000));
        assert!(fx.contains(&Effect::Wake(Some(15_000))));
        let fx = app.on(12_000, Msg::Do(0, Action::Clip(ClipDo::Undo)));
        assert!(fx.contains(&Effect::ClipUndo));
        assert!(app.coding.clip_ui.undo.is_none());

        app.on(13_000, Msg::Do(0, Action::ClipDrop(13)));
        let fx = app.on(18_000, Msg::Event(Event::Wake));
        assert!(fx.contains(&Effect::ClipCommitDrop));
        assert!(app.coding.clip_ui.undo.is_none());

        // Xoá hết giữ lại mục đã ghim.
        app.on(18_100, Msg::Do(0, Action::ClipClear));
        assert_eq!(app.coding.clips.iter().map(|c| c.id).collect::<Vec<_>>(), [10]);
    }

    #[test]
    fn clip_preview_transforms_keep_original_on_error_and_handle_zoom_and_esc() {
        let mut app = app();
        app.on(0, Msg::Event(Event::Clips(sample_clips())));
        app.on(10, Msg::Do(0, Action::Open(Place::Panel(Page::Clips))));
        app.on(15, Msg::Do(0, Action::Clip(ClipDo::Nav(Nav::Up)))); // id 10 (JSON)

        // Dấu cách mở xem trước, gửi ClipRead.
        let fx = app.on(20, Msg::Do(0, Action::Clip(ClipDo::Nav(Nav::Space))));
        assert!(fx.contains(&Effect::ClipRead(10)));
        assert_eq!(app.coding.clip_ui.preview.as_ref().map(|p| p.id), Some(10));

        // Nhận nội dung JSON -> định dạng ra kết quả trước rồi mới chép.
        app.on(30, Msg::Event(Event::ClipBody(10, Some(ClipBody::Text { text: r#"{"a":1}"#.into(), cut: false }))));
        let fx = app.on(40, Msg::Do(0, Action::Clip(ClipDo::Fix(Fix::JsonPretty))));
        assert!(!fx.iter().any(|e| matches!(e, Effect::Copy(_))), "kết quả phải hiện trước, chưa tự chép");
        let p = app.coding.clip_ui.preview.as_ref().unwrap();
        assert_eq!(p.result.as_ref().map(|(_, s)| s.as_str()), Some("{\n  \"a\": 1\n}"));
        let fx = app.on(50, Msg::Do(0, Action::Clip(ClipDo::CopyResult)));
        assert!(fx.contains(&Effect::Copy("{\n  \"a\": 1\n}".into())));

        // Dữ liệu hỏng báo lỗi rõ và giữ nguyên bản gốc.
        app.on(60, Msg::Event(Event::ClipBody(10, Some(ClipBody::Text { text: "không phải json".into(), cut: false }))));
        app.on(70, Msg::Do(0, Action::Clip(ClipDo::Fix(Fix::JsonPretty))));
        let p = app.coding.clip_ui.preview.as_ref().unwrap();
        assert!(p.result.is_none() && p.error.as_ref().is_some_and(|e| e.contains("dòng 1")));
        assert_eq!(p.body, Some(ClipBody::Text { text: "không phải json".into(), cut: false }));

        // Bản gốc cắt ở 200 KB thì không cho biến đổi.
        app.on(80, Msg::Event(Event::ClipBody(10, Some(ClipBody::Text { text: "dài".into(), cut: true }))));
        app.on(90, Msg::Do(0, Action::Clip(ClipDo::Fix(Fix::Upper))));
        assert!(app.coding.clip_ui.preview.as_ref().unwrap().error.as_ref().is_some_and(|e| e.contains("200 KB")));

        // Phóng ảnh: 100 -> 150 -> 200 -> 300 -> 100.
        app.on(100, Msg::Do(0, Action::Clip(ClipDo::Zoom(1))));
        assert_eq!(app.coding.clip_ui.preview.as_ref().unwrap().zoom, 150);
        app.on(110, Msg::Do(0, Action::Clip(ClipDo::Zoom(1))));
        assert_eq!(app.coding.clip_ui.preview.as_ref().unwrap().zoom, 200);
        app.on(120, Msg::Do(0, Action::Clip(ClipDo::Zoom(0))));
        assert_eq!(app.coding.clip_ui.preview.as_ref().unwrap().zoom, 100);

        // Esc đóng xem trước nhưng vẫn ở lại trang Kho tạm.
        app.on(130, Msg::Do(0, Action::Back));
        assert!(app.coding.clip_ui.preview.is_none());
        assert_eq!(app.open.as_ref().map(|o| &o.place), Some(&Place::Panel(Page::Clips)));
        app.on(140, Msg::Do(0, Action::Back));
        assert_eq!(app.open.as_ref().map(|o| &o.place), Some(&Place::Panel(Page::Home)));
    }
}
