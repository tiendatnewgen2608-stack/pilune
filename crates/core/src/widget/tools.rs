//! Đồ nghề: đổi đơn vị, ghi chú, lấy màu, và các phép đổi chữ hay dùng khi viết code.

mod color;
mod dev;
mod hash;
mod units;

pub(crate) use hash::url_decode;

use serde::{Deserialize, Serialize};

use super::{Ask, Bit, Block, Do as WidgetDo, End, Face, Field, Line, Tone};
use crate::app::App;
use crate::color::Color;
use crate::data::Ms;
use crate::msg::{Action, Effect};
use crate::pill::FEEDBACK_MS;

pub const MAX_NOTES: usize = 100;
pub const MAX_NOTE_CHARS: usize = 2_000;

#[derive(Default)]
pub struct State {
    pub units: units::State,
    pub color_idx: usize,
    /// Đang chờ chọn ghi chú để sửa.
    pub picking: bool,
    /// Ghi chú đang sửa.
    pub editing: Option<usize>,
    pub dev: dev::State,
}

/// Phần lưu qua các lần chạy.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    pub notes: Vec<String>,
    /// Tối đa 8 màu gần nhất, dạng `0xRRGGBB`.
    pub colors: Vec<u32>,
}

/// Việc người dùng làm trong thẻ.
#[derive(Clone, Debug, PartialEq)]
pub enum Do {
    UnitInput(String),
    UnitSource(usize, usize),
    UnitCopy(usize, usize),
    NoteAdd(String),
    NoteCopy(usize),
    /// Thay nội dung ghi chú thứ `usize`.
    NoteUpdate(usize, String),
    NoteRemove(usize),
    /// Bật hoặc tắt chế độ sửa.
    NoteEditMode,
    NoteEdit(usize),
    NoteSubmit(String),
    PickColor,
    ColorSelect(usize),
    DevInput(String),
    NewUuid,
}

/// `None` là tiện ích này không thuộc file này.
pub fn face(app: &App, id: &str) -> Option<Face> {
    match id {
        "unit_converter" => Some(units::face(app)),
        "teleprompter" => Some(Face { chip: vec![], card: vec![Block::Buttons(vec![
            super::Button::new(crate::t!("Mở nhắc lời", "Open teleprompter"), Action::Prompt),
        ])] }),
        "notes" => Some(notes_face(app)),
        "color_picker" => Some(color::face(app)),
        "dev_tools" => Some(dev::face(app)),
        _ => None,
    }
}

pub(crate) fn act(app: &mut App, now: Ms, what: Do, fx: &mut Vec<Effect>) {
    match what {
        Do::UnitInput(raw) => units::set_input(app, &raw),
        Do::UnitSource(cat, unit) => units::pick_source(app, cat, unit),
        Do::UnitCopy(cat, unit) => {
            if let Some(text) = units::pick_target(app, cat, unit) {
                copy_and_say(app, now, text, crate::t!("Đã chép", "Copied").into(), fx);
            }
        }
        Do::NoteAdd(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return;
            }
            let note: String = trimmed.chars().take(MAX_NOTE_CHARS).collect();
            let notes = &mut app.saved.widgets.tools.notes;
            notes.insert(0, note);
            app.widgets.tools.editing = None;
            notes.truncate(MAX_NOTES);
            fx.push(Effect::Save(Box::new(app.saved.clone())));
        }
        Do::NoteUpdate(i, raw) => {
            let note: String = raw.trim().chars().take(MAX_NOTE_CHARS).collect();
            // Để trống thì giữ nguyên, muốn xoá đã có nút xoá.
            if let Some(old) = app.saved.widgets.tools.notes.get_mut(i).filter(|old| !note.is_empty() && **old != note) {
                *old = note;
                fx.push(Effect::Save(Box::new(app.saved.clone())));
            }
        }
        Do::NoteCopy(i) => {
            if let Some(text) = app.saved.widgets.tools.notes.get(i).cloned() {
                copy_and_say(app, now, text, crate::t!("Đã chép", "Copied").into(), fx);
            }
        }
        Do::NoteRemove(i) => {
            let notes = &mut app.saved.widgets.tools.notes;
            if i < notes.len() {
                notes.remove(i);
                app.widgets.tools.editing = None;
                fx.push(Effect::Save(Box::new(app.saved.clone())));
            }
        }
        Do::NoteEditMode => {
            let state = &mut app.widgets.tools;
            state.picking = !state.picking && state.editing.is_none();
            state.editing = None;
        }
        Do::NoteEdit(i) => {
            if i < app.saved.widgets.tools.notes.len() {
                app.widgets.tools.editing = Some(i);
                app.widgets.tools.picking = false;
            }
        }
        Do::NoteSubmit(raw) => {
            if let Some(i) = app.widgets.tools.editing.take() {
                act(app, now, Do::NoteUpdate(i, raw), fx);
            }
        }
        Do::PickColor => fx.push(Effect::Widget(Ask::PickColor)),
        Do::ColorSelect(i) => {
            if i < app.saved.widgets.tools.colors.len() {
                app.widgets.tools.color_idx = i;
            }
        }
        Do::DevInput(raw) => {
            let tab = app.tab("dev_tools").min(dev::TAB_COUNT - 1);
            app.widgets.tools.dev.inputs[tab] = raw;
        }
        Do::NewUuid => dev::generate_uuids(app),
    }
}

/// Màu vừa lấy trên màn hình.
pub(crate) fn color(app: &mut App, now: Ms, picked: Option<Color>, fx: &mut Vec<Effect>) {
    let Some(c) = picked else { return };
    let rgb = (u32::from(c.r) << 16) | (u32::from(c.g) << 8) | u32::from(c.b);
    let colors = &mut app.saved.widgets.tools.colors;
    colors.retain(|&old| old != rgb);
    colors.insert(0, rgb);
    colors.truncate(color::MAX_COLORS);
    app.widgets.tools.color_idx = 0;

    let hex = color::hex(c);
    fx.push(Effect::Save(Box::new(app.saved.clone())));
    copy_and_say(app, now, hex.clone(), crate::tf!("Đã chép {hex}", "Copied {hex}"), fx);
}

/// Xoá phần tạm trong RAM khi đóng thẻ `dev_tools`.
pub(crate) fn closed(app: &mut App) {
    let now = app.now;
    app.widgets.tools.dev.clear(now);
}

fn copy_and_say(app: &mut App, now: Ms, text: String, said: String, fx: &mut Vec<Effect>) {
    fx.push(Effect::Copy(text));
    app.state.pill.show_said(now, said, FEEDBACK_MS);
}

// ---- Ghi chú ----

fn note_add(s: String) -> Action {
    Action::Widget(WidgetDo::Tools(Do::NoteAdd(s)))
}

fn note_submit(s: String) -> Action {
    Action::Widget(WidgetDo::Tools(Do::NoteSubmit(s)))
}

fn notes_face(app: &App) -> Face {
    let state = &app.widgets.tools;
    let notes = &app.saved.widgets.tools.notes;
    let chip = notes
        .first()
        .and_then(|n| n.lines().find(|l| !l.trim().is_empty()))
        .map(|first| vec![Bit::Text(first.trim().into(), Tone::Plain)])
        .unwrap_or_default();

    let editing = state.editing.and_then(|i| notes.get(i));
    let mut card = vec![Block::Field(match editing {
        Some(old) => Field {
            hint: crate::tf!("Nội dung mới cho: {old}", "New text for: {old}"),
            make: note_submit,
        },
        None => Field {
            hint: crate::t!("Ghi chú mới, nhấn Enter để lưu", "New note, press Enter to save").into(),
            make: note_add,
        },
    })];
    if notes.is_empty() {
        card.push(Block::Note(crate::t!("Chưa có ghi chú nào.", "No notes yet").into()));
    } else {
        let lines: Vec<Line> = notes
            .iter()
            .enumerate()
            .map(|(i, note)| {
                let mut parts = note.lines().map(str::trim).filter(|l| !l.is_empty());
                let head = parts.next().unwrap_or("");
                let second = parts.next().unwrap_or("");
                let mut l = Line::new(head, "")
                    .action(Action::Widget(WidgetDo::Tools(if state.picking { Do::NoteEdit(i) } else { Do::NoteCopy(i) })))
                    .end(End::Remove(Action::Widget(WidgetDo::Tools(Do::NoteRemove(i)))));
                if !second.is_empty() {
                    l = l.under(second);
                }
                l
            })
            .collect();
        card.push(Block::Lines(lines));
        let hint = if state.picking {
            crate::t!("Bấm vào ghi chú muốn sửa.", "Click the note to edit")
        } else {
            crate::t!("Bấm vào ghi chú để chép.", "Click a note to copy it")
        };
        card.push(Block::Note(hint.into()));
        let label = if state.picking || state.editing.is_some() {
            crate::t!("Thôi sửa", "Cancel editing")
        } else {
            crate::t!("Sửa ghi chú", "Edit a note")
        };
        card.push(Block::Buttons(vec![super::Button::new(label, Action::Widget(WidgetDo::Tools(Do::NoteEditMode)))]));
    }
    Face { chip, card }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Pill;
    use crate::config::Config;
    use crate::data::{Clock, Saved};
    use crate::msg::{Action, Card, Event, Msg, Place};
    use crate::widget::{Ask, Bit, Data, Do as WidgetDo, Glyph, Tone};

    fn mk_app() -> App {
        let mut app = App::new(Config::default(), Saved::default());
        app.on(
            0,
            Msg::Event(Event::Clock(Clock {
                unix: 1_798_095_900,
                year: 2026,
                month: 12,
                day: 24,
                weekday: 3,
                hour: 14,
                minute: 5,
            })),
        );
        app
    }

    #[test]
    fn notes_save_limit_copy_and_remove() {
        let mut app = mk_app();
        // Quá 2.000 ký tự bị cắt về 2.000 ký tự.
        let long = "á".repeat(2_500);
        let fx = app.on(10, Msg::Do(0, Action::Widget(WidgetDo::Tools(Do::NoteAdd(long)))));
        assert!(fx.iter().any(|e| matches!(e, Effect::Save(_))));
        assert_eq!(app.saved.widgets.tools.notes[0].chars().count(), 2_000);

        // Thêm 105 ghi chú: chỉ giữ tối đa 100, mới nhất ở đầu.
        for i in 0..105 {
            app.on(20 + i, Msg::Do(0, Action::Widget(WidgetDo::Tools(Do::NoteAdd(format!("Ghi chú {i}\nDòng 2"))))));
        }
        assert_eq!(app.saved.widgets.tools.notes.len(), 100);
        assert!(app.saved.widgets.tools.notes[0].starts_with("Ghi chú 104"));

        // Trên thanh chỉ hiện dòng đầu của ghi chú mới nhất.
        let f = app.face("notes").unwrap();
        assert_eq!(f.chip, vec![Bit::Text("Ghi chú 104".into(), Tone::Plain)]);

        // Bấm chép và xoá.
        let fx = app.on(200, Msg::Do(0, Action::Widget(WidgetDo::Tools(Do::NoteCopy(0)))));
        assert!(fx.contains(&Effect::Copy("Ghi chú 104\nDòng 2".into())));
        assert_eq!(app.pill, Pill::Said("Đã chép".into()));

        let fx = app.on(210, Msg::Do(0, Action::Widget(WidgetDo::Tools(Do::NoteRemove(0)))));
        assert!(fx.iter().any(|e| matches!(e, Effect::Save(_))));
        assert_eq!(app.saved.widgets.tools.notes.len(), 99);
        assert!(app.saved.widgets.tools.notes[0].starts_with("Ghi chú 103"));
    }

    #[test]
    fn a_note_can_be_updated_in_place() {
        let mut app = mk_app();
        let tool = |d| Msg::Do(0, Action::Widget(WidgetDo::Tools(d)));
        app.on(1, tool(Do::NoteAdd("một".into())));
        app.on(2, tool(Do::NoteAdd("hai".into())));
        let fx = app.on(3, tool(Do::NoteUpdate(1, "  một đã sửa ".into())));
        assert!(fx.iter().any(|e| matches!(e, Effect::Save(_))));
        assert_eq!(app.saved.widgets.tools.notes, ["hai", "một đã sửa"]);
        for bad in [Do::NoteUpdate(0, "   ".into()), Do::NoteUpdate(9, "x".into())] {
            assert!(app.on(4, tool(bad)).is_empty());
        }
        assert_eq!(app.saved.widgets.tools.notes, ["hai", "một đã sửa"]);
    }

    #[test]
    fn color_picker_copies_hex_notifies_pill_and_keeps_eight() {
        let mut app = mk_app();
        let fx = app.on(10, Msg::Do(0, Action::Widget(WidgetDo::Tools(Do::PickColor))));
        assert!(fx.contains(&Effect::Widget(Ask::PickColor)));

        for i in 0..10u32 {
            let c = Color::rgb(0x100000 + i);
            app.on(20 + u64::from(i), Msg::Event(Event::Widget(Data::Color(Some(c)))));
        }
        assert_eq!(app.saved.widgets.tools.colors.len(), 8);

        let blue = Color::rgb(0x4aa8ff);
        let fx = app.on(100, Msg::Event(Event::Widget(Data::Color(Some(blue)))));
        assert_eq!(app.saved.widgets.tools.colors[0], 0x4aa8ff);
        assert_eq!(app.saved.widgets.tools.colors.len(), 8);
        assert!(fx.contains(&Effect::Copy("#4aa8ff".into())));
        assert!(fx.iter().any(|e| matches!(e, Effect::Save(_))));
        assert_eq!(app.pill, Pill::Said("Đã chép #4aa8ff".into()));

        let f = app.face("color_picker").unwrap();
        assert_eq!(f.chip, vec![Bit::Glyph(Glyph::Swatch(blue)), Bit::Text("#4aa8ff".into(), Tone::Plain)]);

        // Huỷ lấy màu (None) không đổi gì.
        let before = app.saved.widgets.tools.colors.clone();
        let fx = app.on(120, Msg::Event(Event::Widget(Data::Color(None))));
        assert_eq!(app.saved.widgets.tools.colors, before);
        assert!(!fx.iter().any(|e| matches!(e, Effect::Copy(_))));
    }

    #[test]
    fn dev_tools_input_is_cleared_when_card_closes_and_not_saved() {
        let mut app = mk_app();
        app.on(10, Msg::Do(0, Action::Open(Place::Card(Card::Widget("dev_tools")))));
        let fx = app.on(20, Msg::Do(0, Action::Widget(WidgetDo::Tools(Do::DevInput(r#"{"a":1}"#.into())))));
        assert!(!fx.iter().any(|e| matches!(e, Effect::Save(_))));
        assert_eq!(app.widgets.tools.dev.inputs[0], r#"{"a":1}"#);

        // Đóng thẻ phải xoá sạch dữ liệu gõ trong RAM.
        app.on(30, Msg::Do(0, Action::Dismiss));
        assert!(app.widgets.tools.dev.inputs.iter().all(String::is_empty));
    }

    #[test]
    fn uuid_generates_valid_v4_and_v7_and_changes_on_new() {
        let mut app = mk_app();
        app.on(100, Msg::Do(0, Action::Widget(WidgetDo::Tools(Do::NewUuid))));
        let (v4_a, v7_a) = app.widgets.tools.dev.uuid_gen.clone().unwrap();
        app.on(200, Msg::Do(0, Action::Widget(WidgetDo::Tools(Do::NewUuid))));
        let (v4_b, v7_b) = app.widgets.tools.dev.uuid_gen.clone().unwrap();

        for (u, ver) in [(&v4_a, '4'), (&v4_b, '4'), (&v7_a, '7'), (&v7_b, '7')] {
            assert_eq!(u.len(), 36, "{u}");
            assert_eq!(u.chars().nth(14), Some(ver), "{u}");
            assert!(matches!(u.chars().nth(19), Some('8' | '9' | 'a' | 'b')), "{u}");
        }
        assert_ne!(v4_a, v4_b);
        assert_ne!(v7_a, v7_b);
        // Phần trên thanh của do_nghe chỉ có icon (chip trống).
        assert!(app.face("dev_tools").unwrap().chip.is_empty());
    }
}
