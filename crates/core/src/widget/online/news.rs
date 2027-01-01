//! Tin tức từ RSS 2.0 và Atom.

use super::super::{Bit, Block, Face, Line, Tone};
use crate::app::App;
use crate::fmt;
use crate::msg::Action;

/// Chỉ cho phép mở địa chỉ `http` và `https` không chứa ký tự điều khiển.
pub fn is_web_url(url: &str) -> bool {
    if url.is_empty() || url.chars().any(char::is_control) {
        return false;
    }
    let Some((scheme, rest)) = url.split_once("://") else {
        return false;
    };
    !rest.is_empty() && (scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
}

pub fn face(app: &App) -> Face {
    if app.config.news.sources.is_empty() {
        return Face {
            chip: vec![Bit::Text(crate::t!("Chưa có nguồn", "No feeds").into(), Tone::Muted)],
            card: vec![Block::Note(crate::t!("Chưa có nguồn tin. Thêm địa chỉ RSS hoặc Atom trong Cài đặt.", "Add RSS or Atom feeds in Settings.").into())],
        };
    }
    let st = &app.widgets.online;
    let Some(rep) = &st.news else {
        if let Some(err) = &st.news_err {
            return Face {
                chip: vec![Bit::Text(crate::t!("Lỗi mạng", "Network error").into(), Tone::Warn)],
                card: vec![Block::Note(crate::tf!("Không đọc được tin tức ({err}).", "Could not load news ({err})"))],
            };
        }
        return Face {
            chip: vec![Bit::Text(crate::t!("Đang đọc", "Loading").into(), Tone::Muted)],
            card: vec![Block::Note(crate::t!("Đang tải tin mới…", "Loading news…").into())],
        };
    };

    if rep.items.is_empty() {
        return Face {
            chip: vec![],
            card: vec![Block::Note(crate::t!("Không có tin nào từ các nguồn đã chọn.", "No news from selected feeds").into())],
        };
    }

    // Không đặt tiêu đề lên thanh, nó làm ô tin rộng gấp mấy lần các ô khác.
    let chip = vec![];
    let now = app.unix();
    let lines = rep
        .items
        .iter()
        .take(8)
        .map(|it| {
            let sub = if it.published > 0 {
                format!("{} · {}", it.source, fmt::ago(it.published, now))
            } else {
                it.source.clone()
            };
            let mut l = Line::new(it.title.clone(), "").under(sub);
            if is_web_url(&it.url) {
                l = l.action(Action::Url(it.url.clone()));
            }
            l
        })
        .collect();

    let at = fmt::reset(&app.clock, rep.read_at);
    let note = if rep.stale {
        crate::tf!("Mất mạng · giữ tin đọc lúc {at}", "Offline · as of {at}")
    } else {
        crate::tf!("Đọc lúc {at}", "As of {at}")
    };

    Face { chip, card: vec![Block::Lines(lines), Block::Note(note)] }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::data::{Clock, Saved};
    use crate::msg::{Action, Event, Msg};
    use crate::widget::online::{self, NewsItem, NewsReport};
    use crate::widget::{Block, Data};

    #[test]
    fn only_http_and_https_urls_are_clickable() {
        assert!(is_web_url("https://example.com/a"));
        assert!(is_web_url("http://example.com/b"));
        assert!(is_web_url("HTTPS://EXAMPLE.COM/c"));
        assert!(!is_web_url("javascript:alert(1)"));
        assert!(!is_web_url("file:///C:/Windows/win.ini"));
        assert!(!is_web_url("ftp://example.com/a"));
        assert!(!is_web_url("https://"));
        assert!(!is_web_url("https://bad\nurl"));
    }

    #[test]
    fn news_card_limits_to_eight_items_and_filters_unsafe_links() {
        let mut app = App::new(Config::default(), Saved::default());
        app.clock = Clock { unix: 10_000, year: 2026, month: 12, day: 24, weekday: 3, hour: 14, minute: 5 };
        let mut items: Vec<NewsItem> = (0..10)
            .map(|i| NewsItem {
                title: format!("Tin số {i}"),
                url: if i == 1 { "javascript:alert(1)".into() } else { format!("https://tin.test/{i}") },
                source: "Hacker News".into(),
                published: 10_000 - i * 600,
            })
            .collect();
        items[0].title = "Tiêu đề mới nhất".into();
        let rep = NewsReport { read_at: 9_900, stale: false, items };
        app.on(1, Msg::Event(Event::Widget(Data::Online(online::Data::News(Some(rep), None)))));

        let f = face(&app);
        assert!(f.chip.is_empty());
        let Some(Block::Lines(lines)) = f.card.iter().find(|b| matches!(b, Block::Lines(_))) else {
            panic!("thiếu danh sách tin");
        };
        assert_eq!(lines.len(), 8);
        assert_eq!(lines[0].action, Some(Action::Url("https://tin.test/0".into())));
        assert_eq!(lines[1].action, None, "không được mở javascript:");
        assert!(lines[0].sub.contains("Hacker News"));
    }
}
