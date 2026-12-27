// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Now playing (Spotify, browsers, video players) through the Global System Media Transport Controls.
//! Purely event driven: nothing runs until a player reports a change.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use windows::{
    Foundation::TypedEventHandler,
    Media::Control::{
        GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionMediaProperties as Properties,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    },
    Storage::Streams::{Buffer, DataReader, IRandomAccessStreamReference, InputStreamOptions},
    Win32::System::SystemInformation::GetSystemTimeAsFileTime,
    core::Result,
};

use crate::worker::{Mail, Msg};

/// 100 ns units, as Windows counts.
const SECOND: i64 = 10_000_000;
/// A cover larger than this is no cover.
const COVER_LIMIT: u64 = 16 << 20;

/// One app's "now playing". A browser has one for all its tabs.
#[derive(Clone, Debug, Default)]
pub struct Player {
    /// For `Audio::control`; stays the same as long as the player does.
    pub id: u32,
    /// The player's app id, e.g. "Spotify.exe", "MSEdge" or "Family!App"; `is_app` matches it to a process, and a
    /// window's own app id is compared with it directly (web apps).
    pub app: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    /// The picture file as the player gave it (JPEG, PNG, ...).
    pub cover: Option<Arc<[u8]>>,
    /// Another number whenever `cover` is another picture (or none).
    pub cover_generation: u32,
    pub playing: bool,
    /// Some browsers' sites and radio streams can't.
    pub can_seek: bool,
    pub can_next: bool,
    pub can_previous: bool,
    timeline: Option<Timeline>,
}

/// As last reported; players only do so when something changes.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Timeline { position: i64, duration: i64, updated: i64, rate: f64 }

impl Timeline {
    /// Where it is at `now`, carried on while playing.
    fn at(&self, now: i64, playing: bool) -> i64 {
        let since = now - self.updated;
        let run = if playing && since > 0 && since < 12 * 3600 * SECOND { (since as f64 * self.rate) as i64 } else { 0 };
        (self.position + run).clamp(0, self.duration)
    }
}

impl Player {
    /// The same at this place of a length: for pictures of a player that isn't there.
    pub fn at(self, position: Duration, length: Duration) -> Player {
        Player { timeline: Some(Timeline { position: to_ticks(position), duration: to_ticks(length), updated: now(), rate: 1.0 }), ..self }
    }

    /// There is something to show; players between two tracks, or just opened, have no title.
    pub fn has_media(&self) -> bool { !self.title.is_empty() }

    /// Where it is right now, and the length. None when the player doesn't tell.
    pub fn position(&self) -> Option<(Duration, Duration)> {
        self.timeline.map(|t| (ticks(t.at(now(), self.playing)), ticks(t.duration)))
    }
}

fn ticks(t: i64) -> Duration { Duration::from_nanos(t.max(0) as u64 * 100) }
fn to_ticks(d: Duration) -> i64 { (d.as_nanos() / 100).min(i64::MAX as u128) as i64 }
fn now() -> i64 {
    let t = unsafe { GetSystemTimeAsFileTime() };
    (t.dwHighDateTime as i64) << 32 | t.dwLowDateTime as i64
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PlayerCommand {
    PlayPause,
    Play,
    Pause,
    Next,
    Previous,
    /// To this far from the start.
    Seek(Duration),
    /// So many seconds ahead, or back when negative, within the track; quick repeats add up.
    SkipBy(f32),
}

struct Entry {
    session: Session,
    tokens: [i64; 3],
    player: Player,
    /// Answers to older questions are dropped.
    asked: u32,
    /// Where the last skip went, before the player has reported where it landed.
    skip: Option<(i64, Instant)>,
}

impl Drop for Entry {
    fn drop(&mut self) {
        let _ = self.session.RemoveMediaPropertiesChanged(self.tokens[0]);
        let _ = self.session.RemovePlaybackInfoChanged(self.tokens[1]);
        let _ = self.session.RemoveTimelinePropertiesChanged(self.tokens[2]);
    }
}

pub(crate) struct Media {
    mail: Mail,
    manager: Option<(Manager, [i64; 2])>,
    entries: Vec<Entry>,
    hidden: Vec<String>,
    shown: Option<u32>,
    last_id: u32,
}

impl Media {
    pub fn new(mail: Mail) -> Media { Media { mail, manager: None, entries: Vec::new(), hidden: Vec::new(), shown: None, last_id: 0 } }

    /// Without the media controls (N editions) nothing more happens here; the rest still works.
    pub fn request(&self) -> Result<()> {
        let mail = self.mail.clone();
        Manager::RequestAsync()?.when(move |m| if let Ok(m) = m { mail.post(Msg::MediaManager(m)) })
    }

    pub fn attach(&mut self, manager: Manager) {
        let (a, b) = (self.mail.clone(), self.mail.clone());
        let current = manager.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| { a.post(Msg::PlayersMoved); Ok(()) }));
        let all = manager.SessionsChanged(&TypedEventHandler::new(move |_, _| { b.post(Msg::PlayersMoved); Ok(()) }));
        self.manager = Some((manager, [current.unwrap_or(0), all.unwrap_or(0)]));
        self.list();
    }

    pub fn release(&mut self) {
        self.entries.clear();
        if let Some((manager, tokens)) = self.manager.take() {
            let _ = manager.RemoveCurrentSessionChanged(tokens[0]);
            let _ = manager.RemoveSessionsChanged(tokens[1]);
        }
    }

    pub fn players(&self) -> Vec<Arc<Player>> { self.entries.iter().map(|e| Arc::new(e.player.clone())).collect() }
    pub fn shown(&self) -> Option<&Player> { self.entries.iter().map(|e| &e.player).find(|p| Some(p.id) == self.shown) }
    pub fn hide(&mut self, apps: Vec<String>) { self.hidden = apps; self.choose(); }

    /// Players came or went, or Windows' current one is another.
    pub fn list(&mut self) {
        let Some((manager, _)) = &self.manager else { return };
        let Ok(sessions) = manager.GetSessions() else { return };
        let sessions: Vec<Session> = sessions.into_iter().collect();
        let mut old = std::mem::take(&mut self.entries);
        for session in &sessions {
            // The same object, or at least the same app: it keeps its id and what is known about it.
            let app = session.SourceAppUserModelId().map(|a| a.to_string_lossy()).unwrap_or_default();
            if let Some(at) = old.iter().position(|e| e.session == *session) { self.entries.push(old.remove(at)); continue; }
            let known = old.iter().position(|e| e.player.app == app && !sessions.contains(&e.session));
            let player = match known {
                Some(at) => old.remove(at).player.clone(),
                None => { self.last_id += 1; Player { id: self.last_id, app, ..Player::default() } }
            };
            let id = player.id;
            self.entries.push(Entry { tokens: self.listen(session, id), session: session.clone(), player, asked: 0, skip: None });
            self.read_playback(id);
            self.ask(id);
        }
        self.choose();
    }

    fn listen(&self, session: &Session, id: u32) -> [i64; 3] {
        let (a, b, c) = (self.mail.clone(), self.mail.clone(), self.mail.clone());
        [
            session.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| { a.post(Msg::PlayerTrack(id)); Ok(()) })).unwrap_or(0),
            session.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| { b.post(Msg::PlayerPlayback(id)); Ok(()) })).unwrap_or(0),
            session.TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| { c.post(Msg::PlayerTimeline(id)); Ok(()) })).unwrap_or(0),
        ]
    }

    /// True when another player is to be shown.
    fn choose(&mut self) -> bool {
        let system = self.manager.as_ref().and_then(|(m, _)| m.GetCurrentSession().ok()).and_then(|current| {
            let app = current.SourceAppUserModelId().map(|a| a.to_string_lossy()).unwrap_or_default();
            self.entries.iter().find(|e| e.session == current).or_else(|| self.entries.iter().find(|e| e.player.app == app)).map(|e| e.player.id)
        });
        let all: Vec<&Player> = self.entries.iter().map(|e| &e.player).collect();
        let next = pick(&all, system, &self.hidden, self.shown);
        std::mem::replace(&mut self.shown, next) != next
    }

    fn entry(&mut self, id: u32) -> Option<&mut Entry> { self.entries.iter_mut().find(|e| e.player.id == id) }

    /// True when it changed anything visible.
    pub fn read_playback(&mut self, id: u32) -> bool {
        let Some(e) = self.entry(id) else { return false };
        let p = &mut e.player;
        let before = (p.playing, p.can_seek, p.can_next, p.can_previous);
        let info = e.session.GetPlaybackInfo();
        let can = info.as_ref().ok().and_then(|i| i.Controls().ok());
        p.playing = info.and_then(|i| i.PlaybackStatus()).is_ok_and(|s| s == Status::Playing);
        p.can_seek = can.as_ref().is_some_and(|c| c.IsPlaybackPositionEnabled().unwrap_or(false));
        p.can_next = can.as_ref().is_some_and(|c| c.IsNextEnabled().unwrap_or(false));
        p.can_previous = can.as_ref().is_some_and(|c| c.IsPreviousEnabled().unwrap_or(false));
        let changed = before != (p.playing, p.can_seek, p.can_next, p.can_previous);
        // Starting, stopping and another speed all move the point the position is counted from.
        let jumped = self.read_timeline(id);
        // With a hidden player in the way, one that starts playing may be the better one to show.
        let switched = !self.hidden.is_empty() && self.choose();
        changed || jumped || switched
    }

    /// True for a jump, a new length, or a timeline that appeared or went: the regular reports change nothing visible.
    pub fn read_timeline(&mut self, id: u32) -> bool {
        let Some(e) = self.entry(id) else { return false };
        let rate = e.session.GetPlaybackInfo().and_then(|i| i.PlaybackRate()).and_then(|r| r.Value()).ok().filter(|r| *r > 0.0).unwrap_or(1.0);
        let read = || -> Result<Timeline> {
            let t = e.session.GetTimelineProperties()?;
            let start = t.StartTime()?.Duration;
            Ok(Timeline { position: t.Position()?.Duration - start, duration: t.EndTime()?.Duration - start, updated: t.LastUpdatedTime()?.UniversalTime, rate })
        };
        let next = read().ok().filter(|t| t.duration > 0);
        let before = std::mem::replace(&mut e.player.timeline, next);
        jumped(before, next, now(), e.player.playing)
    }

    /// Asks for title, artist and cover; `Msg::PlayerProperties` brings them.
    pub fn ask(&mut self, id: u32) {
        let mail = self.mail.clone();
        let Some(e) = self.entry(id) else { return };
        e.asked += 1;
        let asked = e.asked;
        let post = move |properties| mail.post(Msg::PlayerProperties { id, asked, properties });
        match e.session.TryGetMediaPropertiesAsync() {
            Ok(answer) => { let _ = answer.when(move |p| post(p.ok())); }
            Err(_) => post(None), // the player went away while we were asking
        }
    }

    pub fn note_properties(&mut self, id: u32, asked: u32, properties: Option<Properties>) -> bool {
        let mail = self.mail.clone();
        let Some(e) = self.entry(id).filter(|e| e.asked == asked) else { return false };
        let read = |f: fn(&Properties) -> Result<windows::core::HSTRING>| properties.as_ref().and_then(|p| f(p).ok()).map(|s| s.to_string_lossy()).unwrap_or_default();
        let (title, artist, album) = (read(Properties::Title), read(Properties::Artist), read(Properties::AlbumTitle));
        let p = &mut e.player;
        let another = title != p.title || artist != p.artist;
        // The old cover stays for the same track until the new one is there; for another it goes at once.
        if another && p.cover.take().is_some() { p.cover_generation += 1; }
        let changed = another || album != p.album;
        (p.title, p.artist, p.album) = (title, artist, album);
        if let Some(cover) = properties.and_then(|p| p.Thumbnail().ok()) {
            let _ = load(cover, move |bytes| mail.post(Msg::PlayerCover { id, asked, bytes }));
        }
        changed
    }

    pub fn note_cover(&mut self, id: u32, asked: u32, bytes: Vec<u8>) -> bool {
        let Some(e) = self.entry(id).filter(|e| e.asked == asked) else { return false };
        // Players report the same picture again and again; only another one is news.
        if bytes.is_empty() || e.player.cover.as_deref() == Some(&bytes[..]) { return false; }
        e.player.cover = Some(bytes.into());
        e.player.cover_generation += 1;
        true
    }

    /// True when it jumps: the new place is shown at once, the player confirms (or corrects) it later.
    pub fn command(&mut self, id: u32, command: PlayerCommand) -> bool {
        let Some(e) = self.entry(id) else { return false };
        let s = &e.session;
        // The answers don't matter: what really happened comes as an event.
        let target = match command {
            PlayerCommand::PlayPause => { let _ = s.TryTogglePlayPauseAsync(); return false }
            PlayerCommand::Play => { let _ = s.TryPlayAsync(); return false }
            PlayerCommand::Pause => { let _ = s.TryPauseAsync(); return false }
            PlayerCommand::Next => { let _ = s.TrySkipNextAsync(); return false }
            PlayerCommand::Previous => { let _ = s.TrySkipPreviousAsync(); return false }
            PlayerCommand::Seek(to) => to_ticks(to),
            PlayerCommand::SkipBy(seconds) => {
                let Some(t) = e.player.timeline else { return false };
                let last = e.skip.map(|(target, at)| (target, to_ticks(at.elapsed())));
                let to = skip_target(t.at(now(), e.player.playing), t.duration, last, e.player.playing, (seconds as f64 * SECOND as f64) as i64);
                e.skip = Some((to, Instant::now()));
                to
            }
        };
        let start = s.GetTimelineProperties().and_then(|t| t.StartTime()).map(|t| t.Duration).unwrap_or(0);
        if s.TryChangePlaybackPositionAsync(start + target).is_err() { return false; }
        let Some(t) = &mut e.player.timeline else { return false };
        (t.position, t.updated) = (target.clamp(0, t.duration), now());
        true
    }
}

/// The system's current player, unless it's hidden: then another one, a playing one first. The one already shown is
/// kept where it is as good as any, so pausing it doesn't bring up a different one.
fn pick(all: &[&Player], system: Option<u32>, hidden: &[String], shown: Option<u32>) -> Option<u32> {
    let seen = |p: &&&Player| !hidden.iter().any(|h| h.eq_ignore_ascii_case(&p.app));
    if hidden.is_empty() || all.iter().filter(seen).any(|p| Some(p.id) == system) { return system; }
    let others: Vec<&&Player> = all.iter().filter(seen).collect();
    let best = |playing: bool| {
        let mut good = others.iter().filter(|p| p.playing || !playing);
        let first = good.clone().next();
        good.find(|p| Some(p.id) == shown).or(first).map(|p| p.id)
    };
    best(true).or_else(|| best(false))
}

/// Quick repeated clicks add up, before the player has reported where the last one landed.
fn skip_target(position: i64, duration: i64, last: Option<(i64, i64)>, playing: bool, offset: i64) -> i64 {
    let from = match last {
        Some((target, since)) if since < SECOND * 3 / 2 => target + if playing { since } else { 0 },
        _ => position,
    };
    (from + offset).clamp(0, duration)
}

fn jumped(before: Option<Timeline>, next: Option<Timeline>, now: i64, playing: bool) -> bool {
    match (before, next) {
        (Some(a), Some(b)) => a.duration != b.duration || (a.at(now, playing) - b.at(now, playing)).abs() > SECOND,
        (a, b) => a.is_some() != b.is_some(),
    }
}

/// Reads the whole cover; the picture is decoded by whoever draws it.
fn load(cover: IRandomAccessStreamReference, done: impl FnOnce(Vec<u8>) + Send + 'static) -> Result<()> {
    cover.OpenReadAsync()?.when(move |stream| {
        let _ = stream.and_then(|stream| {
            // A stream may not know its size; reading stops at its end anyway.
            let size = match stream.Size()? { 0 => 4 << 20, n => n.min(COVER_LIMIT) } as u32;
            stream.ReadAsync(&Buffer::Create(size)?, size, InputStreamOptions::None)?.when(move |read| {
                let bytes = read.and_then(|b| {
                    let mut bytes = vec![0; b.Length()? as usize];
                    DataReader::FromBuffer(&b)?.ReadBytes(&mut bytes)?;
                    Ok(bytes)
                });
                done(bytes.unwrap_or_default());
            })
        });
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream, RandomAccessStreamReference};

    #[test]
    fn covers_are_read_whole() {
        let cover: Vec<u8> = (0..300_000u32).map(|i| (i * 7 % 251) as u8).collect();
        let stream = InMemoryRandomAccessStream::new().unwrap();
        let writer = DataWriter::CreateDataWriter(&stream).unwrap();
        writer.WriteBytes(&cover).unwrap();
        stream.WriteAsync(&writer.DetachBuffer().unwrap()).unwrap().join().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        load(RandomAccessStreamReference::CreateFromStream(&stream).unwrap().into(), move |bytes| { let _ = tx.send(bytes); }).unwrap();
        assert!(rx.recv_timeout(Duration::from_secs(5)).unwrap() == cover);
    }

    fn player(id: u32, app: &str, playing: bool) -> Player { Player { id, app: app.into(), playing, ..Player::default() } }

    #[test]
    fn which_player() {
        let (a, b, c) = (player(1, "Brave", false), player(2, "Spotify.exe", false), player(3, "MSEdge", true));
        let all = [&a, &b, &c];
        let hide = |apps: &[&str]| apps.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(pick(&all, Some(2), &[], None), Some(2));
        assert_eq!(pick(&all, None, &[], Some(1)), None);
        // Hiding another one changes nothing.
        assert_eq!(pick(&all, Some(2), &hide(&["brave"]), Some(2)), Some(2));
        // The current one is hidden: a playing one, or else the first.
        assert_eq!(pick(&all, Some(2), &hide(&["spotify.EXE"]), None), Some(3));
        assert_eq!(pick(&all, Some(2), &hide(&["Spotify.exe", "MSEdge"]), None), Some(1));
        assert_eq!(pick(&all, Some(2), &hide(&["Spotify.exe", "MSEdge", "Brave"]), Some(1)), None);
        // Just paused: it stays.
        let (b, c) = (player(2, "Spotify.exe", true), player(3, "MSEdge", false));
        assert_eq!(pick(&[&a, &b, &c], Some(2), &hide(&["Spotify.exe"]), Some(3)), Some(3));
    }

    #[test]
    fn position_runs_on() {
        let t = Timeline { position: 10 * SECOND, duration: 60 * SECOND, updated: 1000 * SECOND, rate: 1.0 };
        assert_eq!(t.at(1005 * SECOND, true), 15 * SECOND);
        assert_eq!(t.at(1005 * SECOND, false), 10 * SECOND);
        assert_eq!(t.at(1200 * SECOND, true), 60 * SECOND);
        assert_eq!(t.at(990 * SECOND, true), 10 * SECOND); // a clock set back
        assert_eq!(t.at((1000 + 13 * 3600) * SECOND, true), 10 * SECOND); // never really updated
        assert_eq!(Timeline { rate: 1.5, ..t }.at(1010 * SECOND, true), 25 * SECOND);
        assert_eq!(Timeline { position: -SECOND, ..t }.at(1000 * SECOND, true), 0);
    }

    #[test]
    fn clicks_add_up() {
        let s = SECOND;
        assert_eq!(skip_target(20 * s, 100 * s, None, true, 10 * s), 30 * s);
        // The player still says 20 when the second click comes, half a second later.
        assert_eq!(skip_target(20 * s, 100 * s, Some((30 * s, s / 2)), true, 10 * s), 40 * s + s / 2);
        assert_eq!(skip_target(20 * s, 100 * s, Some((30 * s, s / 2)), false, 10 * s), 40 * s);
        assert_eq!(skip_target(33 * s, 100 * s, Some((30 * s, 3 * s)), true, -10 * s), 23 * s);
        assert_eq!(skip_target(95 * s, 100 * s, None, true, 10 * s), 100 * s);
        assert_eq!(skip_target(5 * s, 100 * s, None, true, -10 * s), 0);
    }

    #[test]
    fn only_jumps_are_news() {
        let t = |position: i64, updated: i64| Some(Timeline { position: position * SECOND, duration: 200 * SECOND, updated: updated * SECOND, rate: 1.0 });
        assert!(!jumped(t(10, 100), t(20, 110), 110 * SECOND, true));
        assert!(jumped(t(10, 100), t(90, 110), 110 * SECOND, true));
        assert!(jumped(t(10, 100), t(20, 110), 110 * SECOND, false));
        assert!(jumped(None, t(0, 100), 100 * SECOND, true));
        assert!(!jumped(None, None, 0, true));
    }
}
