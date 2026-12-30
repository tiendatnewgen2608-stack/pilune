//! Nguồn tin tức RSS 2.0 và Atom với bộ tách XML gọn nhẹ tự viết.

use pilune_core::{t, tf};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use pilune_core::config::Config;
use pilune_core::data::Unix;
use pilune_core::msg::{Emit, Event};
use pilune_core::widget::online::{self, NewsItem, NewsReport, news::is_web_url};
use pilune_core::widget::{Data, time};

use super::weather::{BusyGuard, Retry, load_json, save_json, unix_now};
use super::{Ctx, Source};
use crate::http;
use crate::worker::{self, PollHandle};

const INTERVAL_SECS: Unix = 15 * 60;
const TIMEOUT: Duration = Duration::from_secs(15);
const LIMIT: usize = 2 * 1024 * 1024;
const MAX_FEEDS: usize = 20;

struct Inner {
    urls: Vec<String>,
    cached: Option<NewsReport>,
    retry: Retry,
    dirty: bool,
}

struct Shared {
    inner: Mutex<Inner>,
    busy: Arc<AtomicBool>,
    dead: AtomicBool,
    cache_path: PathBuf,
    emit: Emit,
}

pub struct News {
    shared: Arc<Shared>,
    _poll: PollHandle,
}

impl Drop for News {
    fn drop(&mut self) {
        self.shared.dead.store(true, Ordering::Release);
    }
}

impl News {
    pub fn start(ctx: &Ctx) -> Self {
        let cache_path = ctx.local.join("news.json");
        let urls = ctx.config.news.sources.clone();
        let mut cached = None;
        let mut last_ok = 0;

        if !urls.is_empty()
            && let Some(c) = load_json::<NewsReport>(&cache_path)
            && !c.items.is_empty()
        {
            last_ok = c.read_at;
            (ctx.emit)(Event::Widget(Data::Online(online::Data::News(Some(c.clone()), None))));
            cached = Some(c);
        }

        let shared = Arc::new(Shared {
            inner: Mutex::new(Inner { urls, cached, retry: Retry::new(INTERVAL_SECS, last_ok), dirty: false }),
            busy: Arc::new(AtomicBool::new(false)),
            dead: AtomicBool::new(false),
            cache_path,
            emit: ctx.emit.clone(),
        });

        let s = shared.clone();
        let poll = ctx.worker.every(15, move || {
            if s.dead.load(Ordering::Acquire) {
                return;
            }
            let due = {
                let st = s.inner.lock().unwrap();
                !st.urls.is_empty() && (st.dirty || st.retry.due(unix_now()))
            };
            if due {
                fetch_aside(&s);
            }
        });
        Self { shared, _poll: poll }
    }
}

impl Source for News {
    fn config(&mut self, config: &Config) {
        let next = &config.news.sources;
        let should_fetch = {
            let mut st = self.shared.inner.lock().unwrap();
            if st.urls == *next {
                return;
            }
            st.urls = next.clone();
            if next.is_empty() {
                st.cached = None;
                st.dirty = false;
                st.retry.reset();
                drop(st);
                (self.shared.emit)(Event::Widget(Data::Online(online::Data::News(None, None))));
                return;
            }
            st.dirty = true;
            st.retry.reset();
            true
        };
        if should_fetch {
            fetch_aside(&self.shared);
        }
    }
}

fn fetch_aside(shared: &Arc<Shared>) {
    if shared.busy.swap(true, Ordering::AcqRel) {
        return;
    }
    let s = shared.clone();
    worker::aside(move || {
        let _guard = BusyGuard(s.busy.clone());
        for _ in 0..3 {
            if s.dead.load(Ordering::Acquire) {
                return;
            }
            let (urls, prev) = {
                let mut st = s.inner.lock().unwrap();
                if st.urls.is_empty() {
                    st.dirty = false;
                    return;
                }
                st.dirty = false;
                (st.urls.clone(), st.cached.clone())
            };

            let mut lists = Vec::new();
            let mut ok_count = 0usize;
            let mut last_err = None;
            for url in urls.iter().take(MAX_FEEDS) {
                if s.dead.load(Ordering::Acquire) {
                    return;
                }
                if !is_web_url(url) {
                    continue;
                }
                match http::get(url, LIMIT, TIMEOUT) {
                    Ok(reply) if (200..=299).contains(&reply.status) => {
                        let fallback = http::parse_url(url).map(|u| u.host).unwrap_or_else(|_| url.clone());
                        let text = String::from_utf8_lossy(&reply.body);
                        lists.push(parse_feed(&text, &fallback));
                        ok_count += 1;
                    }
                    Ok(reply) => last_err = Some(tf!("mã HTTP {}", "HTTP {}", reply.status)),
                    Err(e) => last_err = Some(e.to_string()),
                }
            }

            if s.dead.load(Ordering::Acquire) {
                return;
            }
            let (report, err) = if ok_count > 0 {
                let rep = NewsReport { read_at: unix_now(), stale: false, items: merge_items(lists) };
                save_json(&s.cache_path, &rep);
                (Some(rep), None)
            } else if let Some(mut old) = prev {
                old.stale = true;
                (Some(old), None)
            } else {
                (None, Some(last_err.unwrap_or_else(|| t!("không có nguồn hợp lệ", "No valid feeds").into())))
            };

            let again = {
                let mut st = s.inner.lock().unwrap();
                if st.urls == urls {
                    let now = unix_now();
                    if ok_count > 0 {
                        st.retry.ok(now);
                    } else {
                        st.retry.fail(now);
                    }
                    if let Some(ref rep) = report {
                        st.cached = Some(rep.clone());
                    }
                    let dirty = st.dirty;
                    drop(st);
                    (s.emit)(Event::Widget(Data::Online(online::Data::News(report, err))));
                    dirty
                } else {
                    true
                }
            };
            if !again {
                break;
            }
        }
    });
}

// ---- Tách XML cho RSS 2.0 và Atom ----

struct Cursor<'a> {
    src: &'a str,
    pos: usize,
}

enum Token<'a> {
    Open { name: &'a str, attrs: &'a str, empty: bool },
    Close(&'a str),
    Cdata(&'a str),
    Text(&'a str),
}

impl<'a> Cursor<'a> {
    fn new(src: &'a str) -> Self {
        Self { src: src.strip_prefix('\u{feff}').unwrap_or(src), pos: 0 }
    }

    fn rest(&self) -> &'a str {
        &self.src[self.pos..]
    }

    fn next_token(&mut self) -> Option<Token<'a>> {
        loop {
            let rest = self.rest();
            if rest.is_empty() {
                return None;
            }
            if !rest.starts_with('<') {
                let end = rest.find('<').unwrap_or(rest.len());
                self.pos += end;
                return Some(Token::Text(&rest[..end]));
            }
            if let Some(after) = rest.strip_prefix("<![CDATA[") {
                if let Some(end) = after.find("]]>") {
                    let data = &after[..end];
                    self.pos += 9 + end + 3;
                    return Some(Token::Cdata(data));
                }
                self.pos = self.src.len();
                return Some(Token::Cdata(after));
            }
            if rest.starts_with("<!--") {
                self.pos += rest.find("-->").map_or(rest.len(), |i| i + 3);
                continue;
            }
            if rest.starts_with("<?") {
                self.pos += rest.find("?>").map_or(rest.len(), |i| i + 2);
                continue;
            }
            if rest.starts_with("<!") {
                self.pos += rest.find('>').map_or(rest.len(), |i| i + 1);
                continue;
            }
            let Some(gt) = find_tag_end(rest) else {
                self.pos = self.src.len();
                return Some(Token::Text(rest));
            };
            let inside = rest[1..gt].trim();
            self.pos += gt + 1;
            if let Some(name) = inside.strip_prefix('/') {
                let name = name.split_whitespace().next().unwrap_or("");
                return Some(Token::Close(name));
            }
            let (inside, empty) = match inside.strip_suffix('/') {
                Some(s) => (s.trim_end(), true),
                None => (inside, false),
            };
            let (name, attrs) = match inside.find(|c: char| c.is_ascii_whitespace()) {
                Some(i) => (&inside[..i], inside[i..].trim()),
                None => (inside, ""),
            };
            return Some(Token::Open { name, attrs, empty });
        }
    }

    /// Đọc hết chữ bên trong một thẻ tới thẻ đóng tương ứng, giữ chữ trong thẻ con và CDATA.
    fn read_text(&mut self, tag: &str, is_html: bool) -> String {
        let mut out = String::new();
        let mut depth = 0usize;
        while let Some(tok) = self.next_token() {
            match tok {
                Token::Close(name) if name.eq_ignore_ascii_case(tag) => {
                    if depth == 0 {
                        break;
                    }
                    depth -= 1;
                }
                Token::Open { name, empty: false, .. } if name.eq_ignore_ascii_case(tag) => {
                    depth += 1;
                }
                Token::Cdata(s) => out.push_str(s),
                Token::Text(s) => out.push_str(&decode_entities(s)),
                Token::Open { .. } | Token::Close(_) => {}
            }
        }
        let cleaned = if is_html { strip_html_tags(&out) } else { out };
        collapse_ws(&cleaned)
    }

    fn skip_element(&mut self, tag: &str) {
        let mut depth = 0usize;
        while let Some(tok) = self.next_token() {
            match tok {
                Token::Close(name) if name.eq_ignore_ascii_case(tag) => {
                    if depth == 0 {
                        break;
                    }
                    depth -= 1;
                }
                Token::Open { name, empty: false, .. } if name.eq_ignore_ascii_case(tag) => {
                    depth += 1;
                }
                _ => {}
            }
        }
    }
}

fn find_tag_end(s: &str) -> Option<usize> {
    let mut quote = None;
    for (i, b) in s.bytes().enumerate().skip(1) {
        match quote {
            Some(q) if b == q => quote = None,
            Some(_) => {}
            None if b == b'"' || b == b'\'' => quote = Some(b),
            None if b == b'>' => return Some(i),
            None => {}
        }
    }
    None
}

fn attr_value(attrs: &str, want: &str) -> Option<String> {
    let bytes = attrs.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'=' {
            i += 1;
        }
        let name = &attrs[start..i];
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'=' {
            continue;
        }
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let val = if bytes[i] == b'"' || bytes[i] == b'\'' {
            let q = bytes[i];
            i += 1;
            let vs = i;
            while i < bytes.len() && bytes[i] != q {
                i += 1;
            }
            let slice = &attrs[vs..i];
            if i < bytes.len() {
                i += 1;
            }
            slice
        } else {
            let vs = i;
            while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            &attrs[vs..i]
        };
        if name.eq_ignore_ascii_case(want) {
            return Some(decode_entities(val));
        }
    }
    None
}

fn strip_html_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(lt) = rest.find('<') {
        out.push_str(&rest[..lt]);
        let tail = &rest[lt + 1..];
        let looks_like_tag = tail.as_bytes().first().is_some_and(|b| b.is_ascii_alphabetic() || *b == b'/' || *b == b'!');
        if looks_like_tag && let Some(gt) = tail.find('>') {
            rest = &tail[gt + 1..];
            continue;
        }
        out.push('<');
        rest = tail;
    }
    out.push_str(rest);
    out
}

fn collapse_ws(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut space = false;
    for ch in s.chars() {
        if ch.is_whitespace() {
            if !out.is_empty() {
                space = true;
            }
        } else {
            if space {
                out.push(' ');
                space = false;
            }
            out.push(ch);
        }
    }
    out
}

/// Giải mã thực thể XML và các thực thể HTML thường gặp trong tiêu đề tin tức.
pub fn decode_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        if let Some(semi) = after.find(';')
            && semi > 0
            && semi <= 12
            && let Some(decoded) = decode_entity(&after[..semi])
        {
            out.push_str(&decoded);
            rest = &after[semi + 1..];
            continue;
        }
        out.push('&');
        rest = after;
    }
    out.push_str(rest);
    out
}

fn decode_entity(name: &str) -> Option<String> {
    if let Some(num) = name.strip_prefix('#') {
        let code = if let Some(hex) = num.strip_prefix('x').or_else(|| num.strip_prefix('X')) {
            u32::from_str_radix(hex, 16).ok()?
        } else {
            num.parse::<u32>().ok()?
        };
        if code == 0 {
            return None;
        }
        return char::from_u32(code).map(|c| c.to_string());
    }
    let mapped = match name {
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "apos" => "'",
        "nbsp" => " ",
        "ndash" => "–",
        "mdash" => "—",
        "lsquo" => "‘",
        "rsquo" => "’",
        "ldquo" => "“",
        "rdquo" => "”",
        "hellip" => "…",
        "copy" => "©",
        "reg" => "®",
        "trade" => "™",
        "euro" => "€",
        "pound" => "£",
        "yen" => "¥",
        "bull" => "•",
        "middot" => "·",
        "laquo" => "«",
        "raquo" => "»",
        _ => return None,
    };
    Some(mapped.into())
}

pub fn parse_feed(xml: &str, fallback_source: &str) -> Vec<NewsItem> {
    let mut cur = Cursor::new(xml);
    let mut is_atom = false;
    let mut source = String::new();
    let mut items = Vec::new();

    while let Some(tok) = cur.next_token() {
        let Token::Open { name, attrs, empty } = tok else { continue };
        if name.eq_ignore_ascii_case("feed") {
            is_atom = true;
            continue;
        }
        if empty {
            continue;
        }
        if name.eq_ignore_ascii_case("image") {
            cur.skip_element(name);
            continue;
        }
        if name.eq_ignore_ascii_case("title") && source.is_empty() {
            let is_html = attr_value(attrs, "type").is_some_and(|t| t.eq_ignore_ascii_case("html"));
            source = cur.read_text(name, is_html);
            continue;
        }
        if !is_atom && name.eq_ignore_ascii_case("item") {
            if let Some(it) = parse_rss_item(&mut cur) {
                items.push(it);
            }
        } else if is_atom && name.eq_ignore_ascii_case("entry")
            && let Some(it) = parse_atom_entry(&mut cur)
        {
            items.push(it);
        }
    }

    let source = if source.is_empty() { fallback_source.to_string() } else { source };
    for it in &mut items {
        it.source = source.clone();
    }
    items
}

fn parse_rss_item(cur: &mut Cursor<'_>) -> Option<NewsItem> {
    let mut title = String::new();
    let mut link = String::new();
    let mut guid = String::new();
    let mut published = 0;

    while let Some(tok) = cur.next_token() {
        match tok {
            Token::Close(name) if name.eq_ignore_ascii_case("item") => break,
            Token::Open { name, empty: false, .. } => {
                if name.eq_ignore_ascii_case("title") && title.is_empty() {
                    title = cur.read_text(name, false);
                } else if name.eq_ignore_ascii_case("link") && link.is_empty() {
                    link = cur.read_text(name, false);
                } else if name.eq_ignore_ascii_case("guid") && guid.is_empty() {
                    guid = cur.read_text(name, false);
                } else if (name.eq_ignore_ascii_case("pubDate") || name.eq_ignore_ascii_case("dc:date"))
                    && published == 0
                {
                    let raw = cur.read_text(name, false);
                    published = parse_date(&raw).unwrap_or(0);
                } else {
                    cur.skip_element(name);
                }
            }
            _ => {}
        }
    }

    if title.is_empty() {
        return None;
    }
    let url = if is_web_url(&link) {
        link
    } else if is_web_url(&guid) {
        guid
    } else {
        String::new()
    };
    Some(NewsItem { title, url, source: String::new(), published })
}

fn parse_atom_entry(cur: &mut Cursor<'_>) -> Option<NewsItem> {
    let mut title = String::new();
    let mut alt_link = String::new();
    let mut any_link = String::new();
    let mut published = 0;
    let mut updated = 0;

    while let Some(tok) = cur.next_token() {
        match tok {
            Token::Close(name) if name.eq_ignore_ascii_case("entry") => break,
            Token::Open { name, attrs, empty } => {
                if name.eq_ignore_ascii_case("link") {
                    if let Some(href) = attr_value(attrs, "href") {
                        let href = href.trim().to_string();
                        if is_web_url(&href) {
                            let rel = attr_value(attrs, "rel").unwrap_or_default();
                            if (rel.is_empty() || rel.eq_ignore_ascii_case("alternate")) && alt_link.is_empty() {
                                alt_link = href;
                            } else if any_link.is_empty() {
                                any_link = href;
                            }
                        }
                    }
                    if !empty {
                        cur.skip_element(name);
                    }
                } else if empty {
                    continue;
                } else if name.eq_ignore_ascii_case("title") && title.is_empty() {
                    let is_html = attr_value(attrs, "type").is_some_and(|t| t.eq_ignore_ascii_case("html"));
                    title = cur.read_text(name, is_html);
                } else if name.eq_ignore_ascii_case("published") && published == 0 {
                    published = parse_date(&cur.read_text(name, false)).unwrap_or(0);
                } else if name.eq_ignore_ascii_case("updated") && updated == 0 {
                    updated = parse_date(&cur.read_text(name, false)).unwrap_or(0);
                } else {
                    cur.skip_element(name);
                }
            }
            _ => {}
        }
    }

    if title.is_empty() {
        return None;
    }
    let url = if !alt_link.is_empty() { alt_link } else { any_link };
    let published = if published > 0 { published } else { updated };
    Some(NewsItem { title, url, source: String::new(), published })
}

pub fn merge_items(lists: Vec<Vec<NewsItem>>) -> Vec<NewsItem> {
    let mut seen = HashSet::new();
    let mut all = Vec::new();
    for list in lists {
        for item in list {
            let key = if item.url.is_empty() { item.title.clone() } else { item.url.clone() };
            if seen.insert(key) {
                all.push(item);
            }
        }
    }
    all.sort_by_key(|a| std::cmp::Reverse(a.published));
    // Lấy luân phiên từng báo (theo tên miền), để báo đăng dày không chiếm hết 8 chỗ.
    let mut taken: HashMap<String, usize> = HashMap::new();
    let mut turns: Vec<(usize, NewsItem)> = all
        .into_iter()
        .map(|item| {
            let outlet = http::parse_url(&item.url).map(|u| u.host).unwrap_or_else(|_| item.source.clone());
            let turn = taken.entry(outlet.trim_start_matches("www.").to_string()).or_default();
            *turn += 1;
            (*turn, item)
        })
        .collect();
    turns.sort_by_key(|(turn, _)| *turn);
    let mut picked: Vec<NewsItem> = turns.into_iter().take(8).map(|(_, item)| item).collect();
    picked.sort_by_key(|a| std::cmp::Reverse(a.published));
    picked
}

// ---- Đọc ngày RFC 2822 và ISO 8601 ----

pub fn parse_date(raw: &str) -> Option<Unix> {
    let s = raw.trim();
    parse_iso8601(s).or_else(|| parse_rfc2822(s))
}

fn parse_iso8601(s: &str) -> Option<Unix> {
    if !s.is_ascii() || s.len() < 10 || s.as_bytes()[4] != b'-' || s.as_bytes()[7] != b'-' {
        return None;
    }
    let y: i32 = s[0..4].parse().ok()?;
    let m: u8 = s[5..7].parse().ok()?;
    let d: u8 = s[8..10].parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let mut sec = time::day_number(y, m, d) * 86_400;
    let rest = s[10..].trim_start_matches(['T', 't', ' ']);
    if rest.is_empty() {
        return Some(sec);
    }
    if rest.len() < 5 || rest.as_bytes()[2] != b':' {
        return None;
    }
    let hh: i64 = rest[0..2].parse().ok()?;
    let mm: i64 = rest[3..5].parse().ok()?;
    let mut tail = &rest[5..];
    let mut ss = 0i64;
    if let Some(after) = tail.strip_prefix(':')
        && after.len() >= 2
    {
        ss = after[0..2].parse().ok()?;
        tail = &after[2..];
    }
    if let Some(after) = tail.strip_prefix('.') {
        let end = after.bytes().position(|b| !b.is_ascii_digit()).unwrap_or(after.len());
        tail = &after[end..];
    }
    let tz = parse_tz_offset(tail.trim()).unwrap_or(0);
    sec += hh * 3_600 + mm * 60 + ss - tz;
    Some(sec)
}

fn parse_rfc2822(s: &str) -> Option<Unix> {
    let s = s.split_once(',').map_or(s, |(_, r)| r).trim();
    let parts: Vec<&str> = s.split_whitespace().collect();
    if parts.len() < 4 {
        return None;
    }
    let d: u8 = parts[0].parse().ok()?;
    let m = month_num(parts[1])?;
    let mut y: i32 = parts[2].parse().ok()?;
    if y < 100 {
        y += if y < 70 { 2000 } else { 1900 };
    }
    let mut hms = parts[3].split(':');
    let hh: i64 = hms.next()?.parse().ok()?;
    let mm: i64 = hms.next()?.parse().ok()?;
    let ss: i64 = hms.next().and_then(|v| v.parse().ok()).unwrap_or(0);
    let tz = parts.get(4).and_then(|z| parse_tz_offset(z)).unwrap_or(0);
    Some(time::day_number(y, m, d) * 86_400 + hh * 3_600 + mm * 60 + ss - tz)
}

fn month_num(s: &str) -> Option<u8> {
    let low = s.get(..3)?.to_ascii_lowercase();
    match low.as_str() {
        "jan" => Some(1),
        "feb" => Some(2),
        "mar" => Some(3),
        "apr" => Some(4),
        "may" => Some(5),
        "jun" => Some(6),
        "jul" => Some(7),
        "aug" => Some(8),
        "sep" => Some(9),
        "oct" => Some(10),
        "nov" => Some(11),
        "dec" => Some(12),
        _ => None,
    }
}

fn parse_tz_offset(s: &str) -> Option<i64> {
    if s.is_empty() || s.eq_ignore_ascii_case("Z") || s.eq_ignore_ascii_case("GMT") || s.eq_ignore_ascii_case("UTC") || s.eq_ignore_ascii_case("UT") {
        return Some(0);
    }
    if let Some(sign) = s.bytes().next().filter(|&b| b == b'+' || b == b'-') {
        let rest = &s[1..];
        let (hh, mm): (i64, i64) = if let Some((h, m)) = rest.split_once(':') {
            (h.parse().ok()?, m.parse().ok()?)
        } else if rest.len() == 4 && rest.is_ascii() {
            (rest[0..2].parse().ok()?, rest[2..4].parse().ok()?)
        } else if rest.len() == 2 {
            (rest.parse().ok()?, 0)
        } else {
            return None;
        };
        let secs = hh * 3_600 + mm * 60;
        return Some(if sign == b'-' { -secs } else { secs });
    }
    let hours = match s.to_ascii_uppercase().as_str() {
        "ICT" => 7,
        "EDT" => -4,
        "EST" | "CDT" => -5,
        "CST" | "MDT" => -6,
        "MST" | "PDT" => -7,
        "PST" => -8,
        _ => return None,
    };
    Some(hours * 3_600)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn odd_letters_in_a_date_are_not_a_date() {
        for bad in ["2026-12-từ", "2026-12-25 12:giờ", "2026-12-25T10:00:00+aầ", "25 Dec 2026 10:00 +aầ", "từ"] {
            parse_date(bad);
        }
        assert_eq!(parse_date("2026-12-từ"), None);
        assert_eq!(parse_tz_offset("+aầ"), None);
    }

    #[test]
    fn decodes_xml_and_html_entities() {
        assert_eq!(decode_entities("A &amp; B &lt;3&gt; &quot;hi&quot; &apos;ok&apos;"), "A & B <3> \"hi\" 'ok'");
        assert_eq!(decode_entities("Rust&#8217;s &mdash; fast &nbsp;&#x1F980;"), "Rust’s — fast  🦀");
        assert_eq!(decode_entities("giữ nguyên &unknown; và 1 & 2"), "giữ nguyên &unknown; và 1 & 2");
    }

    #[test]
    fn parses_rfc2822_and_iso8601_dates() {
        let want = parse_date("2026-12-25T01:04:56Z").unwrap();
        assert_eq!(parse_date("Fri, 25 Dec 2026 01:04:56 +0000"), Some(want));
        assert_eq!(parse_date("Fri, 25 Dec 2026 01:04:56 GMT"), Some(want));
        assert_eq!(parse_date("2026-12-25T08:04:56+07:00"), Some(want));
        assert_eq!(parse_date("2026-12-24T20:04:56-05:00"), Some(want));
        assert_eq!(parse_date("không phải ngày"), None);
    }

    #[test]
    fn parses_rss_with_cdata_entities_nested_tags_and_filters_unsafe_url() {
        let rss = r#"<?xml version="1.0" encoding="UTF-8"?>
        <rss version="2.0" xmlns:dc="http://purl.org/dc/elements/1.1/">
            <channel>
                <title>Tin Công Nghệ &amp; Code</title>
                <link>https://news.example.com/</link>
                <!-- ghi chú bỏ qua -->
                <item>
                    <title><![CDATA[Meta's legal exposure & "ads"]]></title>
                    <link>https://news.example.com/1</link>
                    <pubDate>Fri, 25 Dec 2026 01:04:56 +0000</pubDate>
                </item>
                <item>
                    <title>Rust <em>1.90</em> &amp; <b>Cargo</b> mới</title>
                    <link>javascript:alert(1)</link>
                    <dc:date>2026-12-25T00:00:00Z</dc:date>
                </item>
            </channel>
        </rss>"#;
        let items = parse_feed(rss, "fallback");
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].source, "Tin Công Nghệ & Code");
        assert_eq!(items[0].title, "Meta's legal exposure & \"ads\"");
        assert_eq!(items[0].url, "https://news.example.com/1");
        assert!(items[0].published > 0);
        assert_eq!(items[1].title, "Rust 1.90 & Cargo mới");
        assert_eq!(items[1].url, "", "phải loại link không phải http/https");
    }

    #[test]
    fn parses_atom_and_merges_newest_eight_across_feeds() {
        let atom = r#"<?xml version="1.0" encoding="utf-8"?>
        <feed xmlns="http://www.w3.org/2005/Atom">
            <title>Nhật ký Rust</title>
            <entry>
                <title type="html">Bản vá &lt;code&gt;async&lt;/code&gt; &amp; nhanh hơn</title>
                <link rel="self" href="https://blog.example/self.xml"/>
                <link rel="alternate" href="https://blog.example/post?a=1&amp;b=2"/>
                <updated>2026-12-25T02:00:00Z</updated>
            </entry>
        </feed>"#;
        let atom_items = parse_feed(atom, "blog");
        assert_eq!(atom_items.len(), 1);
        assert_eq!(atom_items[0].source, "Nhật ký Rust");
        assert_eq!(atom_items[0].title, "Bản vá async & nhanh hơn");
        assert_eq!(atom_items[0].url, "https://blog.example/post?a=1&b=2");

        let older: Vec<NewsItem> = (0..10)
            .map(|i| NewsItem {
                title: format!("Cũ {i}"),
                url: format!("https://a.test/{i}"),
                source: "A".into(),
                published: 1_798_000_000 + i * 60,
            })
            .collect();
        let merged = merge_items(vec![older, atom_items]);
        assert_eq!(merged.len(), 8);
        assert_eq!(merged[0].title, "Bản vá async & nhanh hơn");
        assert!(merged.windows(2).all(|w| w[0].published >= w[1].published));
    }

    #[test]
    fn a_busy_outlet_does_not_crowd_out_the_others() {
        let item = |host: &str, i: i64, at: i64| NewsItem {
            title: format!("{host} {i}"),
            url: format!("https://{host}/{i}"),
            source: host.into(),
            published: at,
        };
        let busy = (0..10).map(|i| item("busy.test", i, 2_000 + i)).collect();
        let quiet = (0..3).map(|i| item("quiet.test", i, 1_000 + i)).collect();
        let merged = merge_items(vec![busy, quiet]);
        assert_eq!(merged.len(), 8);
        assert_eq!(merged.iter().filter(|n| n.source == "quiet.test").count(), 3);
    }

    #[test]
    fn fetches_local_rss_and_writes_cache() {
        use std::io::{Read, Write};
        use std::net::TcpListener;
        use std::sync::mpsc;
        use std::thread;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        thread::spawn(move || {
            if let Ok((mut s, _)) = listener.accept() {
                let mut buf = [0u8; 1024];
                let _ = s.read(&mut buf);
                let body = r#"<rss version="2.0"><channel><title>Thử nghiệm</title><item><title>Bài mới</title><link>https://tin.test/1</link><pubDate>Fri, 25 Dec 2026 01:00:00 +0000</pubDate></item></channel></rss>"#;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = s.write_all(resp.as_bytes());
            }
        });

        let dir = std::env::temp_dir().join(format!("pilune-news-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let cfg = Config {
            news: pilune_core::config::NewsConfig { sources: vec![format!("http://127.0.0.1:{port}/rss.xml")] },
            ..Default::default()
        };
        let (tx, rx) = mpsc::channel();
        let ctx = Ctx {
            worker: crate::worker::Worker::start(),
            emit: Arc::new(move |ev| {
                let _ = tx.send(ev);
            }),
            local: dir.clone(),
            config: cfg,
        };
        let news = News::start(&ctx);
        let ev = rx.recv_timeout(Duration::from_secs(4)).unwrap();
        assert!(matches!(ev, Event::Widget(Data::Online(online::Data::News(Some(r), None))) if r.items.len() == 1 && r.items[0].title == "Bài mới"));
        assert!(dir.join("news.json").exists());
        drop(news);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[ignore = "gọi mạng thật tới hnrss.org"]
    fn live_rss_smoke() {
        let reply = http::get("https://hnrss.org/frontpage", LIMIT, TIMEOUT).unwrap();
        assert_eq!(reply.status, 200);
        let items = merge_items(vec![parse_feed(&String::from_utf8_lossy(&reply.body), "hnrss.org")]);
        assert_eq!(items.len(), 8);
        assert!(items.iter().all(|i| !i.title.is_empty()));
    }
}
