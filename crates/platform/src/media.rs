//! Đọc phiên nhạc hiện tại của Windows (SMTC) và điều khiển phát, dừng, chuyển bài.

use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use pilune_core::data::{Media, MediaKey, Ms, Pic};
use pilune_core::msg::{Emit, Event};
use windows::Foundation::TypedEventHandler;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as SessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as PlaybackStatus,
};
use windows::Media::MediaPlaybackType;
use windows::Storage::Streams::{DataReader, IRandomAccessStreamReference};
use windows::Win32::System::SystemInformation::{GetSystemTimeAsFileTime, GetTickCount64};
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};

/// Cửa sổ gộp các sự kiện nhạc tới dồn liên tiếp.
const COALESCE: Duration = Duration::from_millis(150);
/// Sai lệch vị trí tối thiểu để phát lại `Event::Media` khi nhạc đang phát.
const POSITION_DRIFT_MS: Ms = 300;
/// App nhạc cần chừng này để nhảy tới chỗ vừa tua rồi mới báo số mới.
const SETTLE_MS: Ms = 1_000;
/// Nhạc vừa tạm dừng vẫn giữ chỗ chừng này trước khi nhường cho video đang phát.
const PAUSE_HOLD_MS: Ms = 60_000;
/// Giới hạn dung lượng ảnh bìa tải vào RAM để tránh app gửi luồng quá lớn.
const MAX_COVER_BYTES: usize = 8 * 1024 * 1024;

enum Cmd {
    Signal(Signal),
    PressApp(String, MediaKey),
    Press(MediaKey),
    Seek(Ms),
    Stop,
}

#[derive(Clone, Copy)]
enum Signal {
    Session,
    Props,
    Playback,
    PlaybackOrTimeline,
}

pub struct MediaSource {
    tx: mpsc::Sender<Cmd>,
    thread: Option<thread::JoinHandle<()>>,
}

impl MediaSource {
    pub fn start(emit: Emit, decode: fn(&[u8], u32) -> Option<Pic>) -> Self {
        let (tx, rx) = mpsc::channel();
        let tx_bg = tx.clone();
        let handle = thread::Builder::new()
            .name("music".into())
            .spawn(move || run(tx_bg, rx, emit, decode))
            .ok();
        Self { tx, thread: handle }
    }

    pub fn press_app(&self, id: String, key: MediaKey) {
        let _ = self.tx.send(Cmd::PressApp(id, key));
    }

    pub fn press(&self, k: MediaKey) {
        let _ = self.tx.send(Cmd::Press(k));
    }

    /// Nhảy tới `at` mili giây tính từ đầu bài.
    pub fn seek(&self, at: Ms) {
        let _ = self.tx.send(Cmd::Seek(at));
    }
}

impl Drop for MediaSource {
    fn drop(&mut self) {
        let _ = self.tx.send(Cmd::Stop);
        if let Some(h) = self.thread.take() {
            let _ = h.join();
        }
    }
}

struct RoGuard;

impl RoGuard {
    fn init() -> Option<Self> {
        // SAFETY: Luồng nền mới chưa khởi tạo WinRT; `RoGuard` sẽ gọi `RoUninitialize` khi thoát.
        unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.ok()?;
        Some(Self)
    }
}

impl Drop for RoGuard {
    fn drop(&mut self) {
        // SAFETY: Gọi trên đúng luồng đã `RoInitialize`, sau khi mọi đối tượng WinRT đã thả.
        unsafe { RoUninitialize() };
    }
}

struct ManagerSub {
    manager: SessionManager,
    current_tok: Option<i64>,
    sessions_tok: Option<i64>,
}

impl Drop for ManagerSub {
    fn drop(&mut self) {
        if let Some(tok) = self.current_tok {
            let _ = self.manager.RemoveCurrentSessionChanged(tok);
        }
        if let Some(tok) = self.sessions_tok {
            let _ = self.manager.RemoveSessionsChanged(tok);
        }
    }
}

struct BoundSession {
    session: Session,
    media_tok: Option<i64>,
    playback_tok: Option<i64>,
    timeline_tok: Option<i64>,
}

impl BoundSession {
    fn bind(session: Session, tx: &mpsc::Sender<Cmd>) -> Self {
        let tx_m = tx.clone();
        let media_tok = session
            .MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| {
                let _ = tx_m.send(Cmd::Signal(Signal::Props));
                Ok(())
            }))
            .ok();
        let tx_p = tx.clone();
        let playback_tok = session
            .PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
                let _ = tx_p.send(Cmd::Signal(Signal::Playback));
                Ok(())
            }))
            .ok();
        let tx_t = tx.clone();
        let timeline_tok = session
            .TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| {
                let _ = tx_t.send(Cmd::Signal(Signal::PlaybackOrTimeline));
                Ok(())
            }))
            .ok();
        Self {
            session,
            media_tok,
            playback_tok,
            timeline_tok,
        }
    }
}

impl Drop for BoundSession {
    fn drop(&mut self) {
        if let Some(tok) = self.media_tok {
            let _ = self.session.RemoveMediaPropertiesChanged(tok);
        }
        if let Some(tok) = self.playback_tok {
            let _ = self.session.RemovePlaybackInfoChanged(tok);
        }
        if let Some(tok) = self.timeline_tok {
            let _ = self.session.RemoveTimelinePropertiesChanged(tok);
        }
    }
}

#[derive(Clone)]
struct CachedMeta {
    app_id: String,
    title: String,
    artist: String,
    album: String,
}

struct Dirty {
    session: bool,
    props: bool,
}

fn run(
    tx: mpsc::Sender<Cmd>,
    rx: mpsc::Receiver<Cmd>,
    emit: Emit,
    decode: fn(&[u8], u32) -> Option<Pic>,
) {
    // Khai báo `_ro` trước để Rust thả hết đối tượng WinRT trước khi `RoUninitialize`.
    let Some(_ro) = RoGuard::init() else {
        return;
    };
    let Ok(op) = SessionManager::RequestAsync() else {
        return;
    };
    let Ok(manager) = op.join() else {
        return;
    };

    let tx_cur = tx.clone();
    let current_tok = manager
        .CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
            let _ = tx_cur.send(Cmd::Signal(Signal::Session));
            Ok(())
        }))
        .ok();
    let tx_ses = tx.clone();
    let sessions_tok = manager
        .SessionsChanged(&TypedEventHandler::new(move |_, _| {
            let _ = tx_ses.send(Cmd::Signal(Signal::Session));
            Ok(())
        }))
        .ok();
    let sub = ManagerSub {
        manager,
        current_tok,
        sessions_tok,
    };

    let mut bound: Option<BoundSession> = None;
    let mut meta: Option<CachedMeta> = None;
    let mut state = MediaState::default();
    let mut coal = Coalescer::default();
    let mut dirty = Dirty {
        session: true,
        props: true,
    };

    // Đọc trạng thái ban đầu ngay lúc khởi động.
    flush(
        &sub.manager,
        &mut bound,
        &mut meta,
        &mut state,
        &mut dirty,
        &tx,
        &emit,
        decode,
    );

    loop {
        let msg = match coal.remaining(Instant::now()) {
            Some(wait) => match rx.recv_timeout(wait) {
                Ok(cmd) => Some(cmd),
                Err(mpsc::RecvTimeoutError::Timeout) => None,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            },
            None => match rx.recv() {
                Ok(cmd) => Some(cmd),
                Err(_) => break,
            },
        };

        if let Some(cmd) = msg {
            match cmd {
                Cmd::Stop => break,
                Cmd::PressApp(id, key) => {
                    let mut found = None;
                    for (source, session) in app_sessions(&sub.manager) {
                        if !source.eq_ignore_ascii_case(&id) { continue; }
                        let playing = session.GetPlaybackInfo().and_then(|p| p.PlaybackStatus()) == Ok(PlaybackStatus::Playing);
                        found = Some(session);
                        if playing { break; }
                    }
                    if let Some(session) = found { press_session(&session, key); }
                    continue;
                }
                Cmd::Press(k) => {
                    if bound.is_none() {
                        sync_session(&sub.manager, &mut bound, &mut meta, &mut state.paused_since, &tx);
                    }
                    if let Some(b) = &bound {
                        press_session(&b.session, k);
                    }
                    continue;
                }
                Cmd::Seek(at) => {
                    if let Some(b) = &bound {
                        let start = b.session.GetTimelineProperties().and_then(|t| t.StartTime()).map_or(0, |t| t.duration);
                        let _ = b.session.TryChangePlaybackPositionAsync(start + at as i64 * 10_000);
                        state.seeked(at, now_tick_ms());
                    }
                }
                Cmd::Signal(sig) => {
                    match sig {
                        Signal::Session => {
                            dirty.session = true;
                            dirty.props = true;
                        }
                        Signal::Props => {
                            dirty.props = true;
                        }
                        Signal::Playback => state.refresh_apps = true,
                        Signal::PlaybackOrTimeline => {}
                    }
                    coal.mark(Instant::now());
                }
            }
        }

        if coal.take_if_due(Instant::now()) {
            // Nhạc đang dừng có thể vừa hết lượt giữ chỗ.
            state.refresh_apps |= state.paused_since.is_some();
            flush(
                &sub.manager,
                &mut bound,
                &mut meta,
                &mut state,
                &mut dirty,
                &tx,
                &emit,
                decode,
            );
        }
        // Hết lúc chờ app nhạc nhảy chỗ thì đọc lại một lần: nó từ chối thì thanh phải về đúng chỗ thật.
        match state.settling(now_tick_ms()) {
            Some(0) => state.settle = None,
            Some(left) => coal.at(Instant::now() + Duration::from_millis(left + 20)),
            None => {}
        }
        if let Some(left) = state.paused_since.and_then(|since| (since + PAUSE_HOLD_MS).checked_sub(now_tick_ms())) {
            coal.at(Instant::now() + Duration::from_millis(left + 20));
        }
    }
}

struct PlaybackWatch(Session, i64);

impl Drop for PlaybackWatch {
    fn drop(&mut self) {
        let _ = self.0.RemovePlaybackInfoChanged(self.1);
    }
}

fn app_sessions(manager: &SessionManager) -> Vec<(String, Session)> {
    let Ok(list) = manager.GetSessions() else { return vec![] };
    (0..list.Size().unwrap_or(0)).filter_map(|i| {
        let session = list.GetAt(i).ok()?;
        let source = session.SourceAppUserModelId().ok()?.to_string_lossy();
        (!source.is_empty()).then_some((source, session))
    }).collect()
}

fn press_session(session: &Session, key: MediaKey) {
    // Khởi chạy bất đồng bộ để không treo luồng nhận sự kiện nếu app nhạc đang đơ.
    let _ = match key {
        MediaKey::Prev => session.TrySkipPreviousAsync(),
        MediaKey::Toggle => session.TryTogglePlayPauseAsync(),
        MediaKey::Next => session.TrySkipNextAsync(),
    };
}

/// Trình duyệt báo mọi video là nhạc, nên chỉ tin phiên của nó khi có tên album.
/// Firefox và Zen dùng mã 16 chữ số hex thay cho tên.
fn is_web(app: &str) -> bool {
    let app = app.to_ascii_lowercase();
    [
        "chrome", "msedge", "microsoftedge", "firefox", "brave", "opera", "coccoc", "vivaldi", "zen", "thorium",
        "librewolf", "waterfox", "arc.", "facebook", "twitter", "tiktok", "instagram",
    ].iter().any(|name| app.contains(name))
        || app.len() == 16 && app.bytes().all(|b| b.is_ascii_hexdigit())
}

fn is_music(app: &str, video: bool, album: impl FnOnce() -> bool) -> bool {
    !video && (!is_web(app) || album())
}

#[derive(Clone, Copy, Default)]
struct Player {
    music: bool,
    playing: bool,
    /// Phiên Windows đang trỏ tới, thường là phiên vừa phát gần nhất.
    current: bool,
    bound: bool,
}

/// Video vừa mở không chiếm chỗ của nhạc đang phát. Không có nhạc thì theo Windows.
fn choose(players: &[Player], hold_paused: bool) -> Option<usize> {
    let find = |f: fn(&Player) -> bool| players.iter().position(f);
    find(|p| p.current && p.music && p.playing)
        .or_else(|| find(|p| p.bound && p.music && p.playing))
        .or_else(|| find(|p| p.music && p.playing))
        .or_else(|| find(|p| p.bound && p.music).filter(|_| hold_paused))
        .or_else(|| find(|p| p.current))
}

/// Phiên nên hiện trên pill. Chỉ hỏi thêm thông tin khi có từ hai phiên trở lên.
fn pick_session(manager: &SessionManager, bound: Option<&Session>, paused_since: &mut Option<Ms>) -> Option<Session> {
    let current = manager.GetCurrentSession().ok();
    let status = |s: &Session| s.GetPlaybackInfo().and_then(|p| p.PlaybackStatus());
    let list: Vec<_> = app_sessions(manager).into_iter().filter(|(_, s)| status(s) != Ok(PlaybackStatus::Closed)).collect();
    if list.len() < 2 {
        *paused_since = None;
        return list.into_iter().next().map(|(_, s)| s).or(current);
    }
    // Windows trả phiên hiện tại bằng một đối tượng khác với danh sách, nên so theo app.
    let app = current.as_ref().and_then(|s| s.SourceAppUserModelId().ok()).map(|s| s.to_string_lossy());
    let mut players: Vec<_> = list.iter().map(|(id, s)| {
        let video = s.GetPlaybackInfo().and_then(|p| p.PlaybackType()).and_then(|t| t.Value()) == Ok(MediaPlaybackType::Video);
        Player {
            music: is_music(id, video, || {
                s.TryGetMediaPropertiesAsync().and_then(|op| op.join()).and_then(|p| p.AlbumTitle()).is_ok_and(|a| !a.is_empty())
            }),
            // Giữa hai bài, app nhạc báo đang đổi chứ chưa phải dừng.
            playing: matches!(status(s), Ok(PlaybackStatus::Playing | PlaybackStatus::Changing)),
            current: false,
            bound: bound == Some(s),
        }
    }).collect();
    let same = |i: &usize| app.as_ref() == Some(&list[*i].0);
    if let Some(i) = (0..list.len()).filter(same).find(|&i| players[i].playing).or_else(|| (0..list.len()).find(same)) {
        players[i].current = true;
    }
    let now = now_tick_ms();
    let paused = players.iter().any(|p| p.bound && p.music && !p.playing);
    *paused_since = paused.then(|| paused_since.unwrap_or(now));
    let hold = paused_since.is_some_and(|since| now < since + PAUSE_HOLD_MS);
    choose(&players, hold).map(|i| list[i].1.clone()).or(current)
}

fn sync_session(
    manager: &SessionManager,
    bound: &mut Option<BoundSession>,
    meta: &mut Option<CachedMeta>,
    paused_since: &mut Option<Ms>,
    tx: &mpsc::Sender<Cmd>,
) -> bool {
    let has_any = manager
        .GetSessions()
        .ok()
        .is_none_or(|list| list.Size().unwrap_or(0) > 0);
    let next = if has_any {
        pick_session(manager, bound.as_ref().map(|b| &b.session), paused_since)
    } else {
        None
    };
    match (bound.as_ref(), next) {
        (Some(old), Some(new)) if old.session == new => false,
        (_, Some(new)) => {
            *bound = Some(BoundSession::bind(new, tx));
            *meta = None;
            true
        }
        (Some(_), None) => {
            *bound = None;
            *meta = None;
            true
        }
        (None, None) => false,
    }
}

#[allow(clippy::too_many_arguments)]
fn flush(
    manager: &SessionManager,
    bound: &mut Option<BoundSession>,
    meta: &mut Option<CachedMeta>,
    state: &mut MediaState,
    dirty: &mut Dirty,
    tx: &mpsc::Sender<Cmd>,
    emit: &Emit,
    decode: fn(&[u8], u32) -> Option<Pic>,
) {
    let mut check_session = std::mem::replace(&mut dirty.session, false);
    let mut need_props = std::mem::replace(&mut dirty.props, false);

    if (check_session || state.refresh_apps) && sync_session(manager, bound, meta, &mut state.paused_since, tx) {
        (check_session, need_props) = (true, true);
    }
    if check_session || state.refresh_apps {
        state.refresh_apps = false;
        if check_session { state.other_players.clear(); }
        let mut apps = Vec::new();
        for (id, session) in app_sessions(manager) {
            if check_session && bound.as_ref().is_none_or(|b| b.session != session) {
                let sender = tx.clone();
                if let Ok(token) = session.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
                    let _ = sender.send(Cmd::Signal(Signal::Playback));
                    Ok(())
                })) {
                    state.other_players.push(PlaybackWatch(session.clone(), token));
                }
            }
            let Ok(status) = session.GetPlaybackInfo().and_then(|p| p.PlaybackStatus()) else { continue };
            if status != PlaybackStatus::Closed { apps.push((id, status == PlaybackStatus::Playing)); }
        }
        apps.sort_unstable_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)));
        apps.dedup_by(|a, b| a.0 == b.0);
        if apps != state.apps {
            state.apps.clone_from(&apps);
            emit(Event::MediaApps(apps));
        }
    }

    let now_tick = now_tick_ms();
    let now_ft = now_filetime();

    let Some(b) = bound.as_ref() else {
        if let Some(out) = state.apply(None, now_tick, now_ft, 65, || None, decode) {
            emit(Event::Media(out));
        }
        return;
    };

    let Ok(playback) = b.session.GetPlaybackInfo() else {
        // Phiên cũ có thể vừa tắt đột ngột; kiểm tra lại danh sách phiên của Windows.
        handle_dead_session(
            manager, bound, meta, state, tx, emit, decode, now_tick, now_ft,
        );
        return;
    };
    let Ok(status) = playback.PlaybackStatus() else {
        handle_dead_session(
            manager, bound, meta, state, tx, emit, decode, now_tick, now_ft,
        );
        return;
    };
    if status == PlaybackStatus::Closed {
        handle_dead_session(
            manager, bound, meta, state, tx, emit, decode, now_tick, now_ft,
        );
        return;
    }

    let playing = status == PlaybackStatus::Playing;
    let controls = playback.Controls().ok();
    let can_prev = controls
        .as_ref()
        .and_then(|c| c.IsPreviousEnabled().ok())
        .unwrap_or(false);
    let can_next = controls
        .as_ref()
        .and_then(|c| c.IsNextEnabled().ok())
        .unwrap_or(false);

    let can_seek = controls
        .as_ref()
        .and_then(|c| c.IsPlaybackPositionEnabled().ok())
        .unwrap_or(false);

    let (raw_pos_ms, last_updated_ft, length) = match b.session.GetTimelineProperties() {
        Ok(tl) => {
            let start = tl.StartTime().map(|t| t.duration).unwrap_or(0);
            let end = tl.EndTime().map(|t| t.duration).unwrap_or(0);
            let pos = tl.Position().map(|t| t.duration).unwrap_or(0);
            let updated = tl.LastUpdatedTime().map(|d| d.ticks()).unwrap_or(0);
            let len = if end > start {
                ((end - start) / 10_000) as Ms
            } else {
                0
            };
            let rel_pos = if pos > start {
                ((pos - start) / 10_000) as Ms
            } else {
                0
            };
            (rel_pos, updated, len)
        }
        Err(_) => (0, 0, 0),
    };

    let mut thumb: Option<IRandomAccessStreamReference> = None;
    if need_props || meta.is_none() {
        match b
            .session
            .TryGetMediaPropertiesAsync()
            .and_then(|op| op.join())
        {
            Ok(props) => {
                let app_id = b
                    .session
                    .SourceAppUserModelId()
                    .map(|s| s.to_string_lossy())
                    .unwrap_or_default();
                let title = props
                    .Title()
                    .map(|s| s.to_string_lossy())
                    .unwrap_or_default();
                let artist = props
                    .Artist()
                    .map(|s| s.to_string_lossy())
                    .unwrap_or_default();
                let album = props
                    .AlbumTitle()
                    .map(|s| s.to_string_lossy())
                    .unwrap_or_default();
                thumb = props.Thumbnail().ok();
                *meta = Some(CachedMeta {
                    app_id,
                    title,
                    artist,
                    album,
                });
            }
            Err(_) => {
                if manager.GetCurrentSession().is_err() {
                    handle_dead_session(
                        manager, bound, meta, state, tx, emit, decode, now_tick, now_ft,
                    );
                    return;
                }
            }
        }
    }

    let Some(m) = meta.as_ref() else {
        return;
    };

    if m.title.is_empty() && m.artist.is_empty() && !playing {
        if let Some(out) = state.apply(None, now_tick, now_ft, 65, || None, decode) {
            emit(Event::Media(out));
        }
        return;
    }

    let raw = RawMedia {
        app_id: m.app_id.clone(),
        title: m.title.clone(),
        artist: m.artist.clone(),
        album: m.album.clone(),
        playing,
        raw_pos_ms,
        last_updated_ft,
        length,
        can_prev,
        can_next,
        can_seek,
        has_cover: thumb.is_some(),
        refreshed: need_props,
    };
    let cover_px = if thumb.is_some() { max_cover_px() } else { 65 };
    if let Some(out) = state.apply(
        Some(raw),
        now_tick,
        now_ft,
        cover_px,
        || thumb.as_ref().and_then(read_stream_bytes),
        decode,
    ) {
        emit(Event::Media(out));
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_dead_session(
    manager: &SessionManager,
    bound: &mut Option<BoundSession>,
    meta: &mut Option<CachedMeta>,
    state: &mut MediaState,
    tx: &mpsc::Sender<Cmd>,
    emit: &Emit,
    decode: fn(&[u8], u32) -> Option<Pic>,
    now_tick: Ms,
    now_ft: i64,
) {
    let old = bound.as_ref().map(|b| b.session.clone());
    *bound = None;
    *meta = None;
    if let Ok(next) = manager.GetCurrentSession()
        && old.as_ref() != Some(&next)
        && next
            .GetPlaybackInfo()
            .and_then(|p| p.PlaybackStatus())
            .is_ok_and(|s| s != PlaybackStatus::Closed)
    {
        *bound = Some(BoundSession::bind(next, tx));
        let mut dirty = Dirty {
            session: false,
            props: true,
        };
        flush(manager, bound, meta, state, &mut dirty, tx, emit, decode);
        return;
    }
    if let Some(out) = state.apply(None, now_tick, now_ft, 65, || None, decode) {
        emit(Event::Media(out));
    }
}

fn read_stream_bytes(stream_ref: &IRandomAccessStreamReference) -> Option<Vec<u8>> {
    let stream = stream_ref.OpenReadAsync().ok()?.join().ok()?;
    let input = stream.GetInputStreamAt(0).ok()?;
    let reader = DataReader::CreateDataReader(&input).ok()?;
    let mut out = Vec::new();
    const CHUNK: u32 = 64 * 1024;
    loop {
        let loaded = reader.LoadAsync(CHUNK).ok()?.join().ok()?;
        if loaded == 0 {
            break;
        }
        let n = loaded as usize;
        if out.len().saturating_add(n) > MAX_COVER_BYTES {
            let _ = reader.Close();
            let _ = stream.Close();
            return None;
        }
        let start = out.len();
        out.resize(start + n, 0);
        if reader.ReadBytes(&mut out[start..]).is_err() {
            let _ = reader.Close();
            let _ = stream.Close();
            return None;
        }
    }
    let _ = reader.Close();
    let _ = stream.Close();
    (!out.is_empty()).then_some(out)
}

/// Cỡ ảnh bìa theo pixel thật: 65 px nhân tỉ lệ lớn nhất của các màn hình.
fn max_cover_px() -> u32 {
    let scale = crate::screens::screens()
        .ok()
        .into_iter()
        .flatten()
        .map(|s| s.info.scale)
        .fold(1.0_f32, f32::max);
    // Giữ ít nhất 2× cho ô bìa 65 px, WIC không phóng to ảnh gốc nhỏ.
    (65.0 * scale).ceil().max(130.0) as u32
}

fn now_tick_ms() -> Ms {
    // SAFETY: `GetTickCount64` không dùng con trỏ và an toàn trên mọi luồng.
    unsafe { GetTickCount64() }
}

fn now_filetime() -> i64 {
    // SAFETY: `GetSystemTimeAsFileTime` trả về `FILETIME` theo giá trị.
    let ft = unsafe { GetSystemTimeAsFileTime() };
    ((u64::from(ft.dwHighDateTime) << 32) | u64::from(ft.dwLowDateTime)) as i64
}

fn resolve_position(
    raw_pos_ms: Ms,
    last_updated_ft: i64,
    now_ft: i64,
    playing: bool,
    length: Ms,
) -> Ms {
    let mut pos = raw_pos_ms;
    if playing && last_updated_ft > 0 {
        let delta_ms = (i128::from(now_ft) - i128::from(last_updated_ft)) / 10_000;
        // Mốc hệ thống có thể đi trước đồng hồ vừa đọc. Không kéo lời lùi theo sai số này.
        let adjusted = i128::from(raw_pos_ms) + delta_ms.max(0);
        pos = adjusted.min(i128::from(Ms::MAX)) as Ms;
    }
    if length > 0 { pos.min(length) } else { pos }
}

fn expected_position(prev_pos: Ms, prev_at: Ms, now_tick: Ms, length: Ms) -> Ms {
    let pos = prev_pos.saturating_add(now_tick.saturating_sub(prev_at));
    if length > 0 { pos.min(length) } else { pos }
}

#[derive(Clone, Debug)]
struct RawMedia {
    app_id: String,
    title: String,
    artist: String,
    album: String,
    playing: bool,
    raw_pos_ms: Ms,
    last_updated_ft: i64,
    length: Ms,
    can_prev: bool,
    can_next: bool,
    can_seek: bool,
    has_cover: bool,
    /// Trình phát vừa báo đổi thông tin bài: bìa có thể đã khác.
    refreshed: bool,
}

#[derive(Default)]
struct MediaState {
    apps: Vec<(String, bool)>,
    refresh_apps: bool,
    other_players: Vec<PlaybackWatch>,
    emitted: Option<Media>,
    /// App, tên bài, ca sĩ, album. Album có thể đổi sau tên bài một nhịp.
    track_key: Option<(String, String, String, String)>,
    cover: Option<Pic>,
    backdrop: Option<Pic>,
    /// Vừa bảo app nhạc nhảy chỗ: trước lúc này thì số nó báo có thể còn là chỗ cũ.
    settle: Option<Ms>,
    /// Lúc bài đang hiện bị tạm dừng trong khi còn nguồn phát khác.
    paused_since: Option<Ms>,
}

impl MediaState {
    fn seeked(&mut self, at: Ms, now: Ms) {
        if let Some(m) = &mut self.emitted {
            (m.position, m.at) = (at, now);
            self.settle = Some(now + SETTLE_MS);
        }
    }

    /// Còn phải chờ bao lâu. `None` khi không chờ gì.
    fn settling(&self, now: Ms) -> Option<Ms> {
        self.settle.map(|at| at.saturating_sub(now))
    }

    fn apply(
        &mut self,
        raw: Option<RawMedia>,
        now_tick: Ms,
        now_ft: i64,
        cover_px: u32,
        fetch_cover: impl FnOnce() -> Option<Vec<u8>>,
        decode: fn(&[u8], u32) -> Option<Pic>,
    ) -> Option<Option<Media>> {
        let Some(r) = raw else {
            self.track_key = None;
            self.cover = None;
            self.backdrop = None;
            return self.emitted.take().map(|_| None);
        };

        let key = (r.app_id, r.title.clone(), r.artist.clone(), r.album.clone());
        let same_track = self.track_key.as_ref() == Some(&key);
        if !same_track {
            // Không có ca sĩ thì tên album chung chưa đủ để coi là cùng bìa.
            let same_album = !r.album.is_empty() && !r.artist.is_empty()
                && self.track_key.as_ref().is_some_and(|k| (&k.0, &k.2, &k.3) == (&key.0, &key.2, &key.3));
            self.track_key = Some(key);
            if !same_album {
                self.cover = None;
                self.backdrop = None;
            }
        }
        if r.has_cover && (self.cover.is_none() || (same_track && r.refreshed)) {
            // Cùng bài nhưng bìa tới trễ hơn tên bài, hoặc trình duyệt đưa logo trước rồi mới đưa bìa thật.
            let bytes = fetch_cover();
            if let Some(cover) = bytes.as_ref().and_then(|b| decode(b, cover_px)) {
                self.cover = Some(cover);
                // 548 là chiều cao trang lời, còn ô nhạc vẽ `cover_px` cho 65.
                self.backdrop = bytes.as_ref().and_then(|b| decode(b, (cover_px * 548).div_ceil(130)))
                    .filter(|p| p.0.w.min(p.0.h) > cover_px);
            }
        }

        let settling = same_track
            && self.emitted.as_ref().is_some_and(|p| p.length == r.length)
            && self.settling(now_tick).is_some_and(|left| left > 0);
        if !settling {
            self.settle = None;
        }
        let position = match &self.emitted {
            Some(p) if settling && p.playing => expected_position(p.position, p.at, now_tick, r.length),
            Some(p) if settling => p.position,
            _ => resolve_position(r.raw_pos_ms, r.last_updated_ft, now_ft, r.playing, r.length),
        };
        let video = is_web(self.track_key.as_ref().map_or("", |k| k.0.as_str())) && r.album.is_empty();
        let next = Media {
            title: r.title,
            artist: r.artist,
            album: r.album,
            cover: self.cover.clone(),
            backdrop: self.backdrop.clone(),
            playing: r.playing,
            position,
            at: now_tick,
            length: r.length,
            can_prev: r.can_prev,
            can_next: r.can_next,
            can_seek: r.can_seek,
            // Trình duyệt chỉ ghi tên album khi phát nhạc.
            video,
        };

        if let Some(prev) = &self.emitted {
            let same_meta = prev.title == next.title
                && prev.artist == next.artist
                && prev.album == next.album
                && prev.cover == next.cover
                && prev.playing == next.playing
                && prev.length == next.length
                && prev.can_prev == next.can_prev
                && prev.can_next == next.can_next
                && prev.can_seek == next.can_seek;
            if same_meta {
                if next.playing {
                    let expected = expected_position(prev.position, prev.at, now_tick, next.length);
                    if next.position.abs_diff(expected) < POSITION_DRIFT_MS {
                        return None;
                    }
                } else if next.position == prev.position {
                    return None;
                }
            }
        }

        self.emitted = Some(next.clone());
        Some(Some(next))
    }
}

#[derive(Default)]
struct Coalescer {
    deadline: Option<Instant>,
}

impl Coalescer {
    fn mark(&mut self, now: Instant) {
        self.at(now + COALESCE);
    }

    /// Có nhiều mốc thì giữ mốc sớm nhất.
    fn at(&mut self, t: Instant) {
        self.deadline = Some(self.deadline.map_or(t, |d| d.min(t)));
    }

    fn remaining(&self, now: Instant) -> Option<Duration> {
        self.deadline.map(|d| d.saturating_duration_since(now))
    }

    fn take_if_due(&mut self, now: Instant) -> bool {
        if self.deadline.is_some_and(|d| now >= d) {
            self.deadline = None;
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pilune_core::data::Bitmap;
    use pilune_core::msg::Event;
    use std::cell::Cell;
    use std::sync::{Arc, Mutex};

    thread_local! {
        static DECODE_COUNT: Cell<usize> = const { Cell::new(0) };
    }

    fn counting_decode(bytes: &[u8], px: u32) -> Option<Pic> {
        DECODE_COUNT.with(|c| c.set(c.get() + 1));
        if bytes.is_empty() {
            return None;
        }
        Some(Pic(Arc::new(Bitmap {
            w: px,
            h: px,
            px: vec![0; 4],
        })))
    }

    fn sample_raw(title: &str, pos_ms: Ms, last_updated_ft: i64, has_cover: bool) -> RawMedia {
        RawMedia {
            app_id: "ytm-rs".into(),
            title: title.into(),
            artist: "Nghệ sĩ".into(),
            album: String::new(),
            playing: true,
            raw_pos_ms: pos_ms,
            last_updated_ft,
            length: 180_000,
            can_prev: true,
            can_next: true,
            can_seek: true,
            has_cover,
            refreshed: false,
        }
    }

    #[test]
    fn a_video_does_not_take_the_pill_from_playing_music() {
        let p = |music, playing, current, bound| Player { music, playing, current, bound };
        // Mở video khi nhạc đang phát: Windows trỏ sang video, pill vẫn giữ nhạc.
        assert_eq!(choose(&[p(false, true, true, false), p(true, true, false, true)], false), Some(1));
        // Pilune vừa mở lên cũng tìm ra nhạc.
        assert_eq!(choose(&[p(false, true, true, false), p(true, true, false, false)], false), Some(1));
        // Vừa bấm dừng nhạc thì còn giữ một lúc để bấm phát lại, rồi mới nhường.
        let paused = [p(false, true, true, false), p(true, false, false, true)];
        assert_eq!(choose(&paused, true), Some(1));
        assert_eq!(choose(&paused, false), Some(0));
        // Mở app nhạc khác thì chuyển theo.
        assert_eq!(choose(&[p(true, true, true, false), p(true, true, false, true)], false), Some(0));
        // Chỉ có video thì vẫn hiện video.
        assert_eq!(choose(&[p(false, true, true, true)], false), Some(0));
        assert_eq!(choose(&[], true), None);

        assert!(is_music("Spotify.exe", false, || panic!("app nhạc không cần hỏi album")));
        assert!(!is_music("vlc.exe", true, || true));
        assert!(!is_music("MSEdge", false, || false));
        assert!(!is_music("308046B0AF4A39CB", false, || false));
        assert!(is_music("Chrome", false, || true));
    }

    #[test]
    fn old_positions_are_ignored_right_after_a_seek_and_trusted_again_later() {
        let mut st = MediaState::default();
        let ft = |ms: i64| 1_000_000_000 + ms * 10_000;
        let tell = |st: &mut MediaState, pos: Ms, now: Ms| {
            st.apply(Some(sample_raw("Bài", pos, ft(now as i64), false)), now, ft(now as i64), 65, || None, counting_decode)
                .map(|m| m.unwrap().position)
        };
        assert_eq!(tell(&mut st, 10_000, 0), Some(10_000));
        st.seeked(100_000, 1_000);
        assert_eq!(st.settling(1_400), Some(600));
        assert_eq!(tell(&mut st, 11_400, 1_400), None, "app nhạc còn báo chỗ cũ");
        assert_eq!(tell(&mut st, 101_200, 2_200), None, "đã tới đúng chỗ thì không cần báo lại");
        assert_eq!(st.settling(2_300), None);

        // App nhạc không nghe lời: hết lúc chờ thì thanh về chỗ thật.
        st.seeked(20_000, 3_000);
        assert_eq!(tell(&mut st, 102_200, 3_200), None);
        assert_eq!(tell(&mut st, 103_200, 4_200), Some(103_200));
    }

    #[test]
    fn coalesces_burst_within_150ms_into_one_media_event() {
        let mut coal = Coalescer::default();
        let mut state = MediaState::default();
        let events: Arc<Mutex<Vec<Option<Media>>>> = Arc::new(Mutex::new(Vec::new()));
        let emit_buf = events.clone();
        let emit: Emit = Arc::new(move |ev| {
            if let Event::Media(m) = ev {
                emit_buf.lock().unwrap().push(m);
            }
        });

        let t0 = Instant::now();
        let mut latest = None;
        for (ms, pos) in [(0, 1_000), (30, 1_030), (90, 1_090), (140, 1_140)] {
            let now = t0 + Duration::from_millis(ms);
            latest = Some(sample_raw("Bài A", pos, 100_000_000, false));
            coal.mark(now);
            if coal.take_if_due(now)
                && let Some(out) = state.apply(
                    latest.clone(),
                    10_000 + ms,
                    100_000_000,
                    65,
                    || None,
                    counting_decode,
                )
            {
                emit(Event::Media(out));
            }
        }
        assert!(
            events.lock().unwrap().is_empty(),
            "chưa hết 150 ms chưa được phát"
        );
        assert_eq!(
            coal.remaining(t0 + Duration::from_millis(140)),
            Some(Duration::from_millis(10))
        );

        let flush = t0 + Duration::from_millis(150);
        assert!(coal.take_if_due(flush));
        if let Some(out) = state.apply(latest, 10_150, 100_000_000, 65, || None, counting_decode) {
            emit(Event::Media(out));
        }

        let got = events.lock().unwrap();
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].as_ref().unwrap().title, "Bài A");
    }

    #[test]
    fn a_refreshed_track_fetches_its_cover_again() {
        let mut state = MediaState::default();
        let mut fetched = 0;
        for refreshed in [false, true, false] {
            let raw = RawMedia { refreshed, ..sample_raw("Bài", 0, 0, true) };
            state.apply(Some(raw), 0, 0, 65, || { fetched += 1; Some(vec![1]) }, counting_decode);
        }
        assert_eq!(fetched, 2);
    }

    #[test]
    fn cover_follows_an_album_that_changes_late_or_has_no_artist() {
        let mut st = MediaState::default();
        let mut fetched = 0;
        let mut tell = |title: &str, artist: &str, album: &str| {
            let raw = RawMedia { artist: artist.into(), album: album.into(), ..sample_raw(title, 0, 0, true) };
            st.apply(Some(raw), 0, 0, 65, || { fetched += 1; Some(vec![1]) }, counting_decode);
            fetched
        };
        assert_eq!(tell("Một", "A", "Cũ"), 1);
        // Tên bài đổi trước, album đổi sau một nhịp.
        assert_eq!(tell("Hai", "A", "Cũ"), 1);
        assert_eq!(tell("Hai", "A", "Mới"), 2);
        assert_eq!(tell("Ba", "", "Chung"), 3);
        assert_eq!(tell("Bốn", "", "Chung"), 4);
    }

    #[test]
    fn new_track_in_same_album_keeps_static_cover() {
        let mut state = MediaState::default();
        let track = |title| RawMedia {
            album: "Album".into(),
            ..sample_raw(title, 0, 0, true)
        };
        let a = state.apply(Some(track("A")), 1, 0, 130, || Some(vec![1]), counting_decode)
            .flatten().unwrap();
        let b = state.apply(Some(track("B")), 2, 0, 130, || panic!("đọc lại ảnh"), counting_decode)
            .flatten().unwrap();
        assert!(a.cover.is_some());
        assert_eq!(a.cover, b.cover);
        // Trình phát thường báo tên bài trước, bìa tới sau. Cùng album thì giữ bìa để khỏi nháy.
        let late = RawMedia { has_cover: false, ..track("C") };
        let c = state.apply(Some(late), 3, 0, 130, || None, counting_decode).flatten().unwrap();
        assert_eq!((a.cover, a.backdrop), (c.cover, c.backdrop));
    }

    #[test]
    fn position_change_same_track_does_not_redecode_cover() {
        DECODE_COUNT.with(|c| c.set(0));
        let mut state = MediaState::default();
        let ft = 133_000_000_000_000_000_i64;

        let first = state
            .apply(
                Some(sample_raw("Bài B", 10_000, ft, true)),
                5_000,
                ft,
                98,
                || Some(vec![1, 2, 3, 4]),
                counting_decode,
            )
            .flatten()
            .expect("phải phát bài mới");
        // Một bản nhỏ cho pill, một bản nét phủ cả bảng.
        assert_eq!(DECODE_COUNT.with(Cell::get), 2);
        let first_pic = first.cover.clone().expect("phải có bìa");

        // Tua sang 60 giây trên cùng bài: phải phát lại Media nhưng dùng lại Pic cũ, không giải mã lại.
        let second = state
            .apply(
                Some(sample_raw("Bài B", 60_000, ft + 10_000_000, true)),
                6_000,
                ft + 10_000_000,
                98,
                || panic!("không được tải lại bìa khi đã có cho cùng bài"),
                counting_decode,
            )
            .flatten()
            .expect("tua quá 1,5 giây phải phát lại Media");
        assert_eq!(DECODE_COUNT.with(Cell::get), 2);
        assert_eq!(second.cover, Some(first_pic));
        assert!(second.backdrop.is_some() && second.backdrop == first.backdrop);
    }

    #[test]
    #[ignore = "Đo lọc tiến độ bằng dữ liệu mẫu, không mở phiên nhạc"]
    fn perf_poll_timeline() {
        let mut state = MediaState::default();
        let mut t = 0;
        let mut progress = || {
            let ft = 133_000_000_000_000_000 + t as i64 * 10_000;
            let mut raw = sample_raw("Mẫu", t, ft, false);
            raw.length = 120_000_000;
            let result = state.apply(Some(raw), t, ft, 65, || None, counting_decode);
            t += 1000;
            result
        };
        assert!(progress().is_some());
        crate::worker::measure_poll("timeline", 60, 100_000, || assert!(progress().is_none()));
    }

    #[test]
    fn converts_last_updated_time_and_suppresses_normal_drift() {
        let mut state = MediaState::default();
        let ft0 = 133_000_000_000_000_000_i64;
        // Windows báo vị trí 10 s cách đây 2 s -> quy đổi sang mốc hiện tại phải là 12 s tại at = 50_000.
        let first = state
            .apply(
                Some(sample_raw("Bài C", 10_000, ft0 - 20_000_000, false)),
                50_000,
                ft0,
                65,
                || None,
                counting_decode,
            )
            .flatten()
            .expect("lần đầu phải phát");
        assert_eq!(first.position, 12_000);
        assert_eq!(first.at, 50_000);

        // 1 giây sau, vị trí trôi đúng theo thời gian (lệch 200 ms < 300 ms) -> không gửi lại Event::Media.
        let drift_small = state.apply(
            Some(sample_raw("Bài C", 13_200, ft0 + 10_000_000, false)),
            51_000,
            ft0 + 10_000_000,
            65,
            || None,
            counting_decode,
        );
        assert!(drift_small.is_none());

        // Tua ngắn cũng có thể sang câu khác.
        let short = state.apply(Some(sample_raw("Bài C", 13_600, ft0 + 10_000_000, false)),
            51_000, ft0 + 10_000_000, 65, || None, counting_decode).flatten().unwrap();
        assert_eq!(short.position, 13_600);
        assert_eq!(resolve_position(10_000, ft0 + 8_000_000, ft0, true, 60_000), 10_000);

        let jumped = state
            .apply(
                Some(sample_raw("Bài C", 45_000, ft0 + 20_000_000, false)),
                52_000,
                ft0 + 20_000_000,
                65,
                || None,
                counting_decode,
            )
            .flatten()
            .expect("lệch quá 1,5 giây phải phát");
        assert_eq!(jumped.position, 45_000);
        assert_eq!(jumped.at, 52_000);

        // Tạm dừng: vị trí giữ nguyên, không cộng thêm khoảng trôi từ LastUpdatedTime.
        let mut paused = sample_raw("Bài C", 45_000, ft0 - 50_000_000, false);
        paused.playing = false;
        let out_paused = state
            .apply(
                Some(paused),
                55_000,
                ft0 + 50_000_000,
                65,
                || None,
                counting_decode,
            )
            .flatten()
            .expect("đổi trạng thái dừng phải phát");
        assert_eq!(out_paused.position, 45_000);
    }

    #[test]
    fn late_cover_emits_title_first_then_reemits_with_cover() {
        let mut state = MediaState::default();
        let ft = 133_000_000_000_000_000_i64;

        let first = state
            .apply(
                Some(sample_raw("Bài D", 0, ft, false)),
                1_000,
                ft,
                65,
                || None,
                counting_decode,
            )
            .flatten()
            .expect("phải gửi tên bài trước");
        assert!(first.cover.is_none());

        let with_cover = state
            .apply(
                Some(sample_raw("Bài D", 400, ft + 4_000_000, true)),
                1_400,
                ft + 4_000_000,
                65,
                || Some(vec![9, 8, 7]),
                counting_decode,
            )
            .flatten()
            .expect("có bìa tới trễ phải gửi lại");
        assert!(with_cover.cover.is_some());
    }

    #[test]
    fn abrupt_close_emits_none_once() {
        let mut state = MediaState::default();
        let ft = 133_000_000_000_000_000_i64;

        assert!(
            state
                .apply(
                    Some(sample_raw("Bài E", 5_000, ft, false)),
                    2_000,
                    ft,
                    65,
                    || None,
                    counting_decode
                )
                .is_some()
        );
        assert_eq!(
            state.apply(None, 3_000, ft + 10_000_000, 65, || None, counting_decode),
            Some(None)
        );
        assert_eq!(
            state.apply(None, 4_000, ft + 20_000_000, 65, || None, counting_decode),
            None
        );
    }
}
