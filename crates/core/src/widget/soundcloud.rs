//! Ô SoundCloud: mở nhanh, tìm bài và giữ vài link playlist. Phát nhạc vẫn là việc của trình duyệt.

use super::{Bit, Block, Button, Do as WidgetDo, End, Face, Field, Line, Tone};
use crate::app::App;
use crate::msg::{Action, Effect};

pub const MAX_LINKS: usize = 20;
const MAX_CHARS: usize = 300;

#[derive(Clone, Debug, PartialEq)]
pub enum Do {
    /// Link SoundCloud thì lưu lại, chữ thường thì tìm.
    Enter(String),
    Remove(usize),
}

fn link(raw: &str) -> Option<String> {
    let text = raw.trim();
    let rest = text.strip_prefix("https://").unwrap_or(text);
    let rest = rest.strip_prefix("www.").or_else(|| rest.strip_prefix("m.")).unwrap_or(rest);
    let ours = rest.starts_with("soundcloud.com/") || rest.starts_with("on.soundcloud.com/");
    (ours && !text.contains(char::is_whitespace) && text.len() <= MAX_CHARS).then(|| format!("https://{rest}"))
}

/// Tên đọc được từ link: phần cuối, gạch nối thành dấu cách.
fn name(url: &str) -> String {
    let path = url.split(['?', '#']).next().unwrap_or(url).trim_end_matches('/');
    path.rsplit('/').next().unwrap_or(path).replace(['-', '_'], " ")
}

pub(crate) fn act(app: &mut App, what: Do, fx: &mut Vec<Effect>) {
    let links = &mut app.saved.widgets.soundcloud;
    match what {
        Do::Enter(raw) => {
            if let Some(url) = link(&raw) {
                links.retain(|l| *l != url);
                links.insert(0, url);
                links.truncate(MAX_LINKS);
            } else {
                let query: String = raw.trim().chars().take(MAX_CHARS).collect();
                if !query.is_empty() {
                    let url = crate::search::web_url("https://soundcloud.com/search?q={}", &query);
                    fx.push(Effect::OpenUrl(url));
                }
                return;
            }
        }
        Do::Remove(i) if i < links.len() => {
            links.remove(i);
        }
        Do::Remove(_) => return,
    }
    fx.push(Effect::Save(Box::new(app.saved.clone())));
}

fn enter(s: String) -> Action {
    Action::Widget(WidgetDo::SoundCloud(Do::Enter(s)))
}

/// `None` là tiện ích này không thuộc file này.
pub fn face(app: &App, id: &str) -> Option<Face> {
    if id != "soundcloud" {
        return None;
    }
    let open = |label: &str, path: &str| Button::new(label, Action::Url(format!("https://soundcloud.com{path}")));
    let mut card = vec![
        Block::Buttons(vec![
            open(crate::t!("Mở SoundCloud", "Open SoundCloud"), "/discover"),
            open(crate::t!("Đã thích", "Likes"), "/you/likes"),
            open(crate::t!("Playlist", "Playlists"), "/you/sets"),
        ]),
        Block::Field(Field {
            hint: crate::t!("Tên bài để tìm, hoặc dán link để lưu", "Search, or paste a link to keep it").into(),
            make: enter,
        }),
    ];
    let links = &app.saved.widgets.soundcloud;
    if !links.is_empty() {
        let lines = links.iter().enumerate().map(|(i, url)| {
            Line::new(name(url), "")
                .action(Action::Url(url.clone()))
                .end(End::Remove(Action::Widget(WidgetDo::SoundCloud(Do::Remove(i)))))
        });
        card.push(Block::Lines(lines.collect()));
    }
    Some(Face { chip: vec![Bit::Text("SoundCloud".into(), Tone::Plain)], card })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::data::Saved;
    use crate::msg::Msg;

    #[test]
    fn keeps_links_and_searches_words() {
        let mut app = App::new(Config::default(), Saved::default());
        let mut run = |text: &str| app.on(1, Msg::Do(0, enter(text.into())));
        run("www.soundcloud.com/abc/sets/nhac-hoc-bai?si=1");
        let fx = run("lofi chill");
        assert!(fx.iter().any(|f| matches!(f, Effect::OpenUrl(u) if u.starts_with("https://soundcloud.com/search?q=lofi"))));
        assert_eq!(app.saved.widgets.soundcloud.len(), 1);
        assert_eq!(name(&app.saved.widgets.soundcloud[0]), "nhac hoc bai");
        assert_eq!(link("https://evil.com/soundcloud.com/x"), None);
        let open = Action::Url("https://soundcloud.com/you/likes".into());
        let fx = app.on(2, Msg::Do(0, open));
        assert!(fx.contains(&Effect::OpenUrl("https://soundcloud.com/you/likes".into())));
    }
}
