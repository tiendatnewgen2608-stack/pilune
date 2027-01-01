//! Lộ trình học, chi tiêu trong tháng, lịch một tuần, thẻ từ vựng và nhật ký thói quen. Chỉ lưu trên máy.

use serde::{Deserialize, Serialize};

use super::time::{date_of, day_number, weekday_of};
use super::{Bit, Block, Button, Chart, Choice, Do as WidgetDo, End, Face, Field, Hero, Line, Tone, Track};
use crate::app::App;
use crate::msg::{Action, Effect};

pub const MAX_STEPS: usize = 100;
pub const MAX_SPENDS: usize = 2_000;
pub const MAX_PLANS: usize = 200;
const MAX_CHARS: usize = 200;
pub const MAX_WORDS: usize = 2_000;
pub const MAX_HABITS: usize = 12;
pub const MAX_ENTRIES: usize = 1_000;
/// Số ngày giữ lại dấu tích thói quen, đủ cho biểu đồ 12 tuần.
const HISTORY: i64 = 84;
/// Số ngày chờ sau mỗi lần nhớ đúng liên tiếp.
const GAPS: [i64; 5] = [1, 3, 7, 14, 30];

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Step {
    pub text: String,
    pub done: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Spend {
    /// Số ngày từ 1970-01-01.
    pub day: i64,
    pub amount: u64,
    pub note: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Plan {
    pub day: i64,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Habit {
    pub name: String,
    /// Những ngày đã làm.
    pub days: Vec<i64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Word {
    pub term: String,
    pub meaning: String,
    pub topic: String,
    /// Số lần nhớ đúng liên tiếp.
    pub level: u8,
    /// Ngày cần ôn lại.
    pub due: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    pub habits: Vec<Habit>,
    /// Nhật ký, mới nhất ở đầu.
    pub diary: Vec<Plan>,
    pub words: Vec<Word>,
    pub steps: Vec<Step>,
    pub spends: Vec<Spend>,
    /// Ngân sách mỗi tháng, 0 là chưa đặt.
    pub budget: u64,
    pub plans: Vec<Plan>,
}

#[derive(Default)]
pub struct State {
    /// Ngày đang chọn để thêm lịch, `None` là hôm nay.
    pub picked: Option<i64>,
    /// Thẻ từ đang lật xem nghĩa.
    pub flipped: bool,
    /// Chủ đề đang ôn, `None` là tất cả.
    pub topic: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Do {
    StepAdd(String),
    StepToggle(usize),
    StepClearDone,
    SpendAdd(String),
    SpendRemove(usize),
    Budget(String),
    DayPick(i64),
    PlanAdd(String),
    PlanRemove(usize),
    WordAdd(String),
    WordFlip,
    /// Đã nhớ hay chưa.
    WordMark(usize, bool),
    WordRemove(usize),
    WordTopic(Option<String>),
    HabitAdd(String),
    HabitToggle(usize),
    HabitRemove(usize),
    DiaryAdd(String),
    DiaryRemove(usize),
}

/// Đọc số tiền kiểu `45k`, `1,5tr`, `20.000`.
pub fn money(text: &str) -> Option<u64> {
    let text = text.trim().to_lowercase();
    let text = text.strip_suffix('đ').unwrap_or(&text);
    let (number, unit) = if let Some(n) = text.strip_suffix("tr") {
        (n, 1_000_000)
    } else if let Some(n) = text.strip_suffix('m') {
        (n, 1_000_000)
    } else if let Some(n) = text.strip_suffix('k') {
        (n, 1_000)
    } else {
        (text, 1)
    };
    let value = if unit == 1 {
        // Không có đơn vị: dấu chấm và phẩy là dấu ngăn hàng nghìn.
        number.replace(['.', ','], "").parse::<u64>().ok()?
    } else {
        let n: f64 = number.replace(',', ".").parse().ok()?;
        (n * f64::from(unit)).round() as u64
    };
    (1..=1_000_000_000_000).contains(&value).then_some(value)
}

fn show(amount: u64) -> String {
    let digits = amount.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(c);
    }
    out + " đ"
}

fn today(app: &App) -> i64 {
    day_number(app.clock.year.max(1970), app.clock.month.max(1), app.clock.day.max(1))
}

fn weekday_name(day: i64) -> &'static str {
    match weekday_of(day) {
        0 => crate::t!("T2", "Mon"),
        1 => crate::t!("T3", "Tue"),
        2 => crate::t!("T4", "Wed"),
        3 => crate::t!("T5", "Thu"),
        4 => crate::t!("T6", "Fri"),
        5 => crate::t!("T7", "Sat"),
        _ => crate::t!("CN", "Sun"),
    }
}

fn date_label(day: i64) -> String {
    let (_, m, d) = date_of(day);
    format!("{} {d}/{m}", weekday_name(day))
}

fn month_of(day: i64) -> (i32, u8) {
    let (y, m, _) = date_of(day);
    (y, m)
}

fn clean(raw: &str) -> String {
    raw.trim().chars().take(MAX_CHARS).collect()
}

pub(crate) fn act(app: &mut App, what: Do, fx: &mut Vec<Effect>) {
    let now = today(app);
    let kept = &mut app.saved.widgets.study;
    let changed = match what {
        Do::StepAdd(raw) => {
            let text = clean(&raw);
            let ok = !text.is_empty() && kept.steps.len() < MAX_STEPS;
            if ok {
                kept.steps.push(Step { text, done: false });
            }
            ok
        }
        Do::StepToggle(i) => kept.steps.get_mut(i).map(|s| s.done = !s.done).is_some(),
        Do::StepClearDone => {
            let before = kept.steps.len();
            kept.steps.retain(|s| !s.done);
            before != kept.steps.len()
        }
        Do::SpendAdd(raw) => {
            let raw = raw.trim();
            let (first, note) = raw.split_once(char::is_whitespace).unwrap_or((raw, ""));
            match money(first) {
                Some(amount) => {
                    kept.spends.insert(0, Spend { day: now, amount, note: clean(note) });
                    kept.spends.truncate(MAX_SPENDS);
                    true
                }
                None => false,
            }
        }
        Do::SpendRemove(i) => {
            let ok = i < kept.spends.len();
            if ok {
                kept.spends.remove(i);
            }
            ok
        }
        Do::Budget(raw) => {
            let value = if raw.trim() == "0" { Some(0) } else { money(&raw) };
            match value {
                Some(v) => {
                    kept.budget = v;
                    true
                }
                None => false,
            }
        }
        Do::DayPick(day) => {
            app.widgets.study.picked = Some(day);
            false
        }
        Do::PlanAdd(raw) => {
            let text = clean(&raw);
            let day = app.widgets.study.picked.unwrap_or(now);
            // Lịch của các tuần cũ không còn hiện nên bỏ luôn.
            kept.plans.retain(|p| p.day >= now - 31);
            let ok = !text.is_empty() && kept.plans.len() < MAX_PLANS;
            if ok {
                kept.plans.push(Plan { day, text });
                kept.plans.sort_by(|a, b| (a.day, &a.text).cmp(&(b.day, &b.text)));
            }
            ok
        }
        Do::WordAdd(raw) => match parse_word(&raw, now) {
            Some(word) if kept.words.len() < MAX_WORDS => {
                // Gõ lại từ đã có thì sửa nghĩa, không thêm bản thứ hai.
                kept.words.retain(|w| w.term.to_lowercase() != word.term.to_lowercase());
                kept.words.push(word);
                true
            }
            _ => false,
        },
        Do::WordFlip => {
            app.widgets.study.flipped = !app.widgets.study.flipped;
            false
        }
        Do::WordMark(i, known) => {
            app.widgets.study.flipped = false;
            let ok = i < kept.words.len();
            if ok {
                let mut word = kept.words.remove(i);
                word.due = if known { now + GAPS[usize::from(word.level).min(GAPS.len() - 1)] } else { now };
                word.level = if known { word.level.saturating_add(1) } else { 0 };
                // Đưa xuống cuối để từ chưa nhớ không hiện lại ngay.
                kept.words.push(word);
            }
            ok
        }
        Do::WordRemove(i) => {
            app.widgets.study.flipped = false;
            let ok = i < kept.words.len();
            if ok {
                kept.words.remove(i);
            }
            ok
        }
        Do::WordTopic(topic) => {
            app.widgets.study.topic = topic;
            app.widgets.study.flipped = false;
            false
        }
        Do::HabitAdd(raw) => {
            let name = clean(&raw);
            let ok = !name.is_empty() && kept.habits.len() < MAX_HABITS && kept.habits.iter().all(|h| h.name != name);
            if ok {
                kept.habits.push(Habit { name, days: Vec::new() });
            }
            ok
        }
        Do::HabitToggle(i) => kept
            .habits
            .get_mut(i)
            .map(|h| {
                h.days.retain(|&d| d > now - HISTORY);
                match h.days.iter().position(|&d| d == now) {
                    Some(at) => {
                        h.days.remove(at);
                    }
                    None => h.days.push(now),
                }
            })
            .is_some(),
        Do::HabitRemove(i) => {
            let ok = i < kept.habits.len();
            if ok {
                kept.habits.remove(i);
            }
            ok
        }
        Do::DiaryAdd(raw) => {
            let text = clean(&raw);
            let ok = !text.is_empty();
            if ok {
                kept.diary.insert(0, Plan { day: now, text });
                kept.diary.truncate(MAX_ENTRIES);
            }
            ok
        }
        Do::DiaryRemove(i) => {
            let ok = i < kept.diary.len();
            if ok {
                kept.diary.remove(i);
            }
            ok
        }
        Do::PlanRemove(i) => {
            let ok = i < kept.plans.len();
            if ok {
                kept.plans.remove(i);
            }
            ok
        }
    };
    if changed {
        fx.push(Effect::Save(Box::new(app.saved.clone())));
    }
}

/// `None` là tiện ích này không thuộc file này.
pub fn face(app: &App, id: &str) -> Option<Face> {
    match id {
        "roadmap" => Some(roadmap(app)),
        "expenses" => Some(expenses(app)),
        "week" => Some(week(app)),
        "vocab" => Some(vocab(app)),
        "journal" => Some(journal(app)),
        _ => None,
    }
}

fn action(what: Do) -> Action {
    Action::Widget(WidgetDo::Study(what))
}

fn step_add(s: String) -> Action {
    action(Do::StepAdd(s))
}
fn spend_add(s: String) -> Action {
    action(Do::SpendAdd(s))
}
fn budget_set(s: String) -> Action {
    action(Do::Budget(s))
}
fn plan_add(s: String) -> Action {
    action(Do::PlanAdd(s))
}

fn habit_add(s: String) -> Action {
    action(Do::HabitAdd(s))
}
fn diary_add(s: String) -> Action {
    action(Do::DiaryAdd(s))
}

fn journal(app: &App) -> Face {
    let now = today(app);
    let habits = &app.saved.widgets.study.habits;
    let done_on = |day: i64| habits.iter().filter(|h| h.days.contains(&day)).count();
    let chip = if habits.is_empty() { vec![] } else { vec![Bit::Number(format!("{}/{}", done_on(now), habits.len()))] };

    let mut card = Vec::new();
    if !habits.is_empty() {
        let lines = habits.iter().enumerate().map(|(i, h)| {
            let done = h.days.contains(&now);
            // Hôm nay chưa tích thì chuỗi tính đến hôm qua, chưa coi là đứt.
            let from = if done { now } else { now - 1 };
            let streak = (0..HISTORY).take_while(|&k| h.days.contains(&(from - k))).count();
            let sub = if streak > 1 { crate::tf!("{} ngày liền", "{} days in a row", streak) } else { String::new() };
            let mut line = Line::new(h.name.clone(), "").under(sub).end(End::Check(done, action(Do::HabitToggle(i))));
            line.dim = done;
            line
        });
        card.push(Block::Lines(lines.collect()));
        // 14 ngày gần nhất, cũ nhất trước.
        let days: Vec<i64> = (now - 13..=now).collect();
        card.push(Block::Section(crate::t!("Số việc xong, 14 ngày", "Done per day, 14 days").into()));
        card.push(Block::Chart(Chart {
            points: days.iter().map(|&d| done_on(d) as f32).collect(),
            bars: true,
            labels: days.iter().map(|&d| date_of(d).2.to_string()).collect(),
            picked: Some(days.len() - 1),
            actions: None,
        }));
        card.push(Block::Section(crate::t!("12 tuần", "12 weeks").into()));
        card.push(Block::Heat((now - HISTORY + 1..=now).map(|d| done_on(d) as u32).collect()));
    }
    card.push(Block::Field(Field {
        hint: crate::t!("Thêm thói quen, ví dụ: Đọc sách", "Add a habit, e.g. Read a book").into(),
        make: habit_add,
    }));

    card.push(Block::Section(crate::t!("Nhật ký", "Journal").into()));
    card.push(Block::Field(Field {
        hint: crate::t!("Hôm nay bạn đã làm gì?", "What did you do today?").into(),
        make: diary_add,
    }));
    let entries: Vec<Line> = app
        .saved
        .widgets
        .study
        .diary
        .iter()
        .enumerate()
        .take(10)
        .map(|(i, e)| Line::new(e.text.clone(), "").under(date_label(e.day)).end(End::Remove(action(Do::DiaryRemove(i)))))
        .collect();
    if !entries.is_empty() {
        card.push(Block::Lines(entries));
    }
    // Ô chọn xoá thói quen để riêng, vì ô tròn đã chiếm chỗ cuối dòng.
    if !habits.is_empty() {
        card.push(Block::Section(crate::t!("Bỏ thói quen", "Remove a habit").into()));
        card.push(Block::Lines(
            habits
                .iter()
                .enumerate()
                .map(|(i, h)| Line::new(h.name.clone(), "").end(End::Remove(action(Do::HabitRemove(i)))))
                .collect(),
        ));
    }
    Face { chip, card }
}

fn word_add(s: String) -> Action {
    action(Do::WordAdd(s))
}

/// Đọc `resilient = kiên cường #tính cách`; chủ đề không bắt buộc.
fn parse_word(raw: &str, today: i64) -> Option<Word> {
    let (term, rest) = raw.split_once(['=', ':'])?;
    let (meaning, topic) = rest.split_once('#').unwrap_or((rest, ""));
    let (term, meaning) = (clean(term), clean(meaning));
    (!term.is_empty() && !meaning.is_empty()).then(|| Word { term, meaning, topic: clean(topic), level: 0, due: today })
}

fn vocab(app: &App) -> Face {
    let now = today(app);
    let words = &app.saved.widgets.study.words;
    let due = words.iter().filter(|w| w.due <= now).count();
    let chip = if due == 0 { vec![] } else { vec![Bit::Number(due.to_string())] };
    let mut card = vec![Block::Field(Field {
        hint: crate::t!("từ = nghĩa #chủ đề, rồi Enter", "word = meaning #topic, then Enter").into(),
        make: word_add,
    })];

    let mut topics: Vec<&str> = words.iter().map(|w| w.topic.as_str()).filter(|t| !t.is_empty()).collect();
    topics.sort_unstable();
    topics.dedup();
    let topic = app.widgets.study.topic.as_deref().filter(|t| topics.contains(t));
    if !topics.is_empty() {
        let all = Choice { label: crate::t!("Tất cả", "All").into(), on: topic.is_none(), action: action(Do::WordTopic(None)) };
        let rest = topics.iter().map(|&t| Choice {
            label: t.into(),
            on: topic == Some(t),
            action: action(Do::WordTopic(Some(t.into()))),
        });
        card.push(Block::Choices(std::iter::once(all).chain(rest).collect()));
    }

    let mine = |w: &Word| topic.is_none_or(|t| w.topic == t);
    match words.iter().enumerate().find(|(_, w)| w.due <= now && mine(w)) {
        Some((i, w)) => {
            let flipped = app.widgets.study.flipped;
            let back = if flipped { w.meaning.clone() } else { crate::t!("Nhớ nghĩa chưa?", "Know it?").into() };
            card.push(Block::Hero(Hero::new(w.term.clone(), back)));
            card.push(Block::Buttons(if flipped {
                vec![
                    Button { label: crate::t!("Nhớ", "Got it").into(), action: action(Do::WordMark(i, true)), main: true },
                    Button { label: crate::t!("Quên", "Again").into(), action: action(Do::WordMark(i, false)), main: false },
                ]
            } else {
                vec![Button { label: crate::t!("Lật thẻ", "Flip").into(), action: action(Do::WordFlip), main: true }]
            }));
        }
        None => card.push(Block::Note(if words.is_empty() {
            crate::t!("Chưa có từ nào. Thêm từ đầu tiên ở ô trên.", "No words yet. Add one above.").into()
        } else {
            crate::t!("Hôm nay ôn xong rồi.", "All done for today.").into()
        })),
    }

    let lines: Vec<Line> = words
        .iter()
        .enumerate()
        .rev()
        .filter(|(_, w)| mine(w))
        .take(20)
        // Từ đang tới hạn thì giấu nghĩa, không thì lật thẻ vô ích.
        .map(|(i, w)| {
            let meaning = if w.due <= now { String::new() } else { w.meaning.clone() };
            Line::new(w.term.clone(), "").under(meaning).end(End::Remove(action(Do::WordRemove(i))))
        })
        .collect();
    if !lines.is_empty() {
        card.push(Block::Lines(lines));
    }
    Face { chip, card }
}

fn roadmap(app: &App) -> Face {
    let steps = &app.saved.widgets.study.steps;
    let done = steps.iter().filter(|s| s.done).count();
    let percent = (done * 100).checked_div(steps.len()).unwrap_or(0);
    let chip = if steps.is_empty() { vec![] } else { vec![Bit::Number(format!("{percent}%"))] };

    let mut card = vec![Block::Field(Field {
        hint: crate::t!("Bước mới, nhấn Enter để thêm", "New step, press Enter to add").into(),
        make: step_add,
    })];
    if steps.is_empty() {
        card.push(Block::Note(crate::t!("Chưa có bước nào.", "No steps yet").into()));
    } else {
        card.push(Block::Hero(Hero::new(
            format!("{percent}%"),
            crate::tf!("Xong {done} trên {} bước", "{done} of {} steps done", steps.len()),
        )));
        let lines = steps.iter().enumerate().map(|(i, s)| {
            let mut line = Line::new(s.text.clone(), "")
                .end(End::Check(s.done, action(Do::StepToggle(i))))
                .action(action(Do::StepToggle(i)));
            line.dim = s.done;
            line
        });
        card.push(Block::Lines(lines.collect()));
        if done > 0 {
            card.push(Block::Buttons(vec![Button::new(
                crate::t!("Xoá bước đã xong", "Clear finished steps"),
                action(Do::StepClearDone),
            )]));
        }
    }
    Face { chip, card }
}

fn expenses(app: &App) -> Face {
    let kept = &app.saved.widgets.study;
    let month = month_of(today(app));
    let mine: Vec<(usize, &Spend)> =
        kept.spends.iter().enumerate().filter(|(_, s)| month_of(s.day) == month).collect();
    let total: u64 = mine.iter().map(|(_, s)| s.amount).sum();
    let chip = if total == 0 { vec![] } else { vec![Bit::Number(show(total))] };

    let tab = app.tab("expenses").min(1);
    let pick = |label: &str, n: usize| Choice {
        label: label.into(),
        on: tab == n,
        action: Action::Widget(WidgetDo::Tab(super::intern("expenses"), n)),
    };
    let note = match kept.budget {
        0 => crate::t!("Đã chi tháng này", "Spent this month").to_string(),
        b if total > b => crate::tf!("Vượt ngân sách {}", "{} over budget", show(total - b)),
        b => crate::tf!("Còn lại {}", "{} left", show(b - total)),
    };
    let mut card = vec![
        Block::Hero(Hero::new(show(total), note)),
        Block::Choices(vec![pick(crate::t!("Khoản chi", "Expense"), 0), pick(crate::t!("Ngân sách", "Budget"), 1)]),
        Block::Field(if tab == 0 {
            Field { hint: crate::t!("45k ăn sáng, rồi Enter", "45k breakfast, then Enter").into(), make: spend_add }
        } else {
            Field { hint: crate::t!("Ngân sách tháng, ví dụ 4tr", "Monthly budget, e.g. 4tr").into(), make: budget_set }
        }),
    ];
    if kept.budget > 0 {
        let used = (total as f32 / kept.budget as f32).min(1.0);
        let mut line = Line::new(crate::t!("Ngân sách", "Budget"), show(kept.budget)).track(Track::Under(used));
        line.tone = if total > kept.budget { Tone::Bad } else { Tone::Plain };
        card.push(Block::Lines(vec![line]));
    }
    if !mine.is_empty() {
        let lines = mine.iter().take(20).map(|&(i, s)| {
            let title = if s.note.is_empty() { show(s.amount) } else { s.note.clone() };
            let value = if s.note.is_empty() { String::new() } else { show(s.amount) };
            Line::new(title, value).under(date_label(s.day)).end(End::Remove(action(Do::SpendRemove(i))))
        });
        card.push(Block::Lines(lines.collect()));
    }
    Face { chip, card }
}

fn week(app: &App) -> Face {
    let now = today(app);
    let monday = now - i64::from(weekday_of(now));
    let picked = app.widgets.study.picked.filter(|d| (monday..monday + 7).contains(d)).unwrap_or(now);
    let plans = &app.saved.widgets.study.plans;
    let left = plans.iter().filter(|p| p.day == now).count();
    let chip = if left == 0 { vec![] } else { vec![Bit::Number(left.to_string())] };

    let days = (monday..monday + 7).map(|d| Choice {
        label: weekday_name(d).into(),
        on: d == picked,
        action: action(Do::DayPick(d)),
    });
    let mut card = vec![
        Block::Choices(days.collect()),
        Block::Field(Field {
            hint: crate::tf!("Thêm vào {}", "Add to {}", date_label(picked)),
            make: plan_add,
        }),
    ];
    let lines: Vec<Line> = plans
        .iter()
        .enumerate()
        .filter(|(_, p)| (monday..monday + 7).contains(&p.day))
        .map(|(i, p)| {
            let line = Line::new(p.text.clone(), "")
                .under(date_label(p.day))
                .end(End::Remove(action(Do::PlanRemove(i))));
            if p.day == now { line.tone(Tone::Accent) } else { line }
        })
        .collect();
    card.push(if lines.is_empty() {
        Block::Note(crate::t!("Tuần này chưa có lịch.", "Nothing planned this week").into())
    } else {
        Block::Lines(lines)
    });
    Face { chip, card }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::data::{Clock, Saved};
    use crate::msg::{Event, Msg};

    fn app() -> App {
        let mut app = App::new(Config::default(), Saved::default());
        let clock = Clock { unix: 1_798_500_000, year: 2026, month: 12, day: 28, weekday: 0, hour: 19, minute: 0 };
        app.on(0, Msg::Event(Event::Clock(clock)));
        app
    }

    fn run(app: &mut App, what: Do) {
        app.on(1, Msg::Do(0, action(what)));
    }

    #[test]
    fn money_reads_common_forms() {
        assert_eq!(money("45k"), Some(45_000));
        assert_eq!(money("1,5tr"), Some(1_500_000));
        assert_eq!(money("20.000"), Some(20_000));
        assert_eq!(money("20000đ"), Some(20_000));
        for bad in ["", "abc", "0", "-5k", "k"] {
            assert_eq!(money(bad), None, "{bad}");
        }
    }

    #[test]
    fn words_are_reviewed_and_come_back_later() {
        let mut app = app();
        run(&mut app, Do::WordAdd("resilient = kiên cường #IELTS".into()));
        run(&mut app, Do::WordAdd("thiếu nghĩa".into()));
        assert_eq!(app.saved.widgets.study.words.len(), 1);
        assert_eq!(app.saved.widgets.study.words[0].topic, "IELTS");
        assert_eq!(app.face("vocab").unwrap().chip, vec![Bit::Number("1".into())]);

        run(&mut app, Do::WordFlip);
        run(&mut app, Do::WordMark(0, true));
        assert_eq!(app.saved.widgets.study.words[0].due, day_number(2026, 12, 29));
        assert_eq!(app.face("vocab").unwrap().chip, vec![]);
    }

    #[test]
    fn habits_are_ticked_per_day_and_diary_is_kept() {
        let mut app = app();
        run(&mut app, Do::HabitAdd("Đọc sách".into()));
        run(&mut app, Do::HabitAdd("Đọc sách".into()));
        run(&mut app, Do::HabitToggle(0));
        assert_eq!(app.face("journal").unwrap().chip, vec![Bit::Number("1/1".into())]);
        run(&mut app, Do::HabitToggle(0));
        assert_eq!(app.face("journal").unwrap().chip, vec![Bit::Number("0/1".into())]);
        run(&mut app, Do::DiaryAdd("Ôn CSDL".into()));
        assert_eq!(app.saved.widgets.study.diary[0].day, day_number(2026, 12, 28));
    }

    #[test]
    fn steps_spends_and_plans_are_kept() {
        let mut app = app();
        run(&mut app, Do::StepAdd(" SQL ".into()));
        run(&mut app, Do::StepAdd("Chuẩn hoá".into()));
        run(&mut app, Do::StepToggle(0));
        assert_eq!(app.face("roadmap").unwrap().chip, vec![Bit::Number("50%".into())]);
        run(&mut app, Do::StepClearDone);
        assert_eq!(app.saved.widgets.study.steps.len(), 1);

        run(&mut app, Do::SpendAdd("45k ăn sáng".into()));
        run(&mut app, Do::SpendAdd("abc".into()));
        assert_eq!(app.saved.widgets.study.spends.len(), 1);
        assert_eq!(app.face("expenses").unwrap().chip, vec![Bit::Number("45.000 đ".into())]);

        run(&mut app, Do::PlanAdd("Ôn thi".into()));
        assert_eq!(app.saved.widgets.study.plans[0].day, day_number(2026, 12, 28));
        assert_eq!(app.face("week").unwrap().chip, vec![Bit::Number("1".into())]);
    }
}
