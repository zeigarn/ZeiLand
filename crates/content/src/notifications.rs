// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Windows' notifications: the list in its notification centre, and the moment a new one pops up.
//!
//! Windows does not tell programs outside its store when one arrives. But every toast it shows uncloaks a window of the
//! shell's notification host: that is the moment to look at the list once. Nothing is polled, and toasts Windows holds
//! back (do not disturb, full screen) are not reported as new either; `refresh` finds them in the list.
use std::{
    cell::Cell,
    collections::{HashMap, HashSet, VecDeque},
    fmt,
    sync::{Arc, Mutex, mpsc::channel},
    time::{Duration, SystemTime},
};

use windows::{
    Foundation::Size,
    UI::Notifications::{
        KnownNotificationBindings, NotificationKinds, UserNotification,
        Management::{UserNotificationListener, UserNotificationListenerAccessStatus},
    },
    Win32::{
        Foundation::{HWND, LPARAM, RPC_E_TIMEOUT, WPARAM},
        System::{Com::IStream, WinRT::CreateStreamOverRandomAccessStream},
        UI::{Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent}, WindowsAndMessaging::*},
    },
    core::Result,
};
use zei_core::{Pixels, Sink};

use crate::{
    picture,
    sys::{Duty, OURS, Pump, class_name, from_filetime, lock, named, process_path, window_process},
};

/// One that is older when first seen was there before and went unnoticed.
const FRESH: Duration = Duration::from_secs(30);

/// What an operation of Windows comes to, within five seconds: its service may have died with the question.
macro_rules! answer {
    ($asked:expr) => {{
        let asked = $asked?;
        let (tx, rx) = channel();
        asked.when(move |_| { let _ = tx.send(()); })?;
        rx.recv_timeout(Duration::from_secs(5)).map_err(|_| RPC_E_TIMEOUT)?;
        asked.GetResults()?
    }};
}
const ICON: f32 = 64.0;
const REMEMBERED: usize = 1000;

#[derive(Clone, PartialEq)]
pub struct Notification {
    /// Windows' number for it, for `remove`.
    pub id: u32,
    /// The app that sent it, the way the taskbar knows it ("Brave", "5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App"), and
    /// its name. Empty if Windows does not say.
    pub app_id: String,
    pub app: String,
    /// Its first line, often who writes; then the others.
    pub title: String,
    pub body: Vec<String>,
    pub at: SystemTime,
    pub icon: Option<Arc<Pixels>>,
    /// Who sent it, when the program gives a picture.
    pub sender: Option<Arc<Pixels>>,
}

/// Says whose it is, not what it says: messages have no place in a log.
impl fmt::Debug for Notification {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result { write!(f, "Notification {{ {}, {:?}, {} lines }}", self.id, self.app_id, self.body.len() + 1) }
}

/// Whether Windows lets us read them (Settings, Privacy & security, Notifications).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Access {
    /// Not looked yet.
    #[default]
    Unknown,
    /// The user has not been asked: `request_access`.
    NotAsked,
    Allowed,
    Denied,
    /// This Windows has no list to give, or its service does not answer.
    Unavailable,
}

#[derive(Clone, Debug)]
pub enum NotificationEvent {
    /// Comes once at the start, and whenever it changes.
    Access(Access),
    /// A new one just popped up on the screen. The list has it already.
    Arrived(Arc<Notification>),
    /// The list is another.
    Changed,
}

pub struct Notifications { shared: Arc<Mutex<State>>, pump: Pump<Order> }

#[derive(Default)]
struct State {
    access: Access,
    list: Arc<[Arc<Notification>]>,
    /// What the user took away, by number and moment. Windows needs a while to forget one and sometimes does not, so
    /// what is in here never comes into the list again. The newest last.
    gone: VecDeque<(u32, SystemTime)>,
}

impl State {
    fn take_away(&mut self, which: impl Fn(&Notification) -> bool) -> Vec<u32> {
        let (away, left): (Vec<_>, Vec<_>) = self.list.iter().cloned().partition(|n| which(n));
        self.gone.extend(away.iter().map(|n| (n.id, n.at)));
        while self.gone.len() > REMEMBERED { self.gone.pop_front(); }
        self.list = left.into();
        away.iter().map(|n| n.id).collect()
    }
    fn is_gone(&self, id: u32, at: SystemTime) -> bool { self.gone.contains(&(id, at)) }
}

enum Order { Refresh, Request, Remove(Vec<u32>) }

impl Notifications {
    pub fn start(sink: Sink<NotificationEvent>) -> Notifications {
        let shared = Arc::new(Mutex::new(State::default()));
        let theirs = shared.clone();
        Notifications { shared, pump: Pump::start("notifications", move |window| Watcher::new(window, theirs, sink)) }
    }

    pub fn access(&self) -> Access { lock(&self.shared).access }
    /// Has Windows ask the user, if it has not yet. The answer comes as `Access`.
    pub fn request_access(&self) { self.pump.send(Order::Request); }

    /// The newest first.
    pub fn list(&self) -> Arc<[Arc<Notification>]> { lock(&self.shared).list.clone() }
    /// Reads the list again. Before it is shown: nobody says when one is taken away elsewhere or comes in silence.
    pub fn refresh(&self) { self.pump.send(Order::Refresh); }

    /// Takes it out of Windows' notification centre, too. The list is without it at once.
    pub fn remove(&self, id: u32) { self.take_away(|n| n.id == id); }
    /// All that are in the list. One that comes at this moment has not been seen yet and stays.
    pub fn clear(&self) { self.take_away(|_| true); }
    fn take_away(&self, which: impl Fn(&Notification) -> bool) {
        let away = lock(&self.shared).take_away(which);
        if !away.is_empty() { self.pump.send(Order::Remove(away)); }
    }
}

// ---- On its thread -----------------------------------------------------------------------------

const POPPED_UP: u32 = OURS;

thread_local! { static WINDOW: Cell<HWND> = const { Cell::new(HWND(std::ptr::null_mut())) }; }

struct Watcher {
    shared: Arc<Mutex<State>>,
    sink: Sink<NotificationEvent>,
    hook: HWINEVENTHOOK,
    /// The ones that are not new any more.
    seen: HashSet<u32>,
    icons: HashMap<String, Option<Arc<Pixels>>>,
}

impl Watcher {
    fn new(window: HWND, shared: Arc<Mutex<State>>, sink: Sink<NotificationEvent>) -> Watcher {
        WINDOW.set(window);
        // The hook first: what comes while the list is read makes a message, which waits.
        let hook = unsafe { SetWinEventHook(EVENT_OBJECT_UNCLOAKED, EVENT_OBJECT_UNCLOAKED, None, Some(uncloaked), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS) };
        let mut w = Watcher { shared, sink, hook, seen: HashSet::new(), icons: HashMap::new() };
        w.read();
        w.seen = lock(&w.shared).list.iter().map(|n| n.id).collect();
        w
    }

    /// Reads Windows' list into ours. When that fails, ours stays as it is.
    fn read(&mut self) {
        let access = access();
        let list = match access {
            Access::Allowed => self.current().ok(),
            _ => Some(vec![]),
        };
        let (new_access, changed) = {
            let mut state = lock(&self.shared);
            // The user may have taken one away while the list was read.
            let list = list.map(|l| l.into_iter().filter(|n| !state.is_gone(n.id, n.at)).collect::<Vec<_>>());
            let new_access = std::mem::replace(&mut state.access, access) != access;
            let changed = list.as_ref().is_some_and(|l| *l.as_slice() != *state.list);
            if let Some(l) = list && changed { state.list = l.into(); }
            (new_access, changed)
        };
        if new_access { (self.sink)(NotificationEvent::Access(access)); }
        if changed { (self.sink)(NotificationEvent::Changed); }
    }

    fn current(&mut self) -> Result<Vec<Arc<Notification>>> {
        let all = answer!(UserNotificationListener::Current()?.GetNotificationsAsync(NotificationKinds::Toast));
        let known = lock(&self.shared).list.clone();
        let mut list = vec![];
        // One that cannot be read is left out, the others are there.
        for i in 0..all.Size()? {
            let Ok(n) = all.GetAt(i) else { continue };
            let Ok(id) = n.Id() else { continue };
            // An app may put new words under the old number, so only what is the same is taken over.
            let Some(new) = self.describe(id, &n) else { continue };
            // Taken away, and still there: Windows is told once more.
            if lock(&self.shared).is_gone(id, new.at) { let _ = UserNotificationListener::Current()?.RemoveNotification(id); continue; }
            list.push(known.iter().find(|k| ***k == new).cloned().unwrap_or_else(|| Arc::new(new)));
        }
        list.sort_by(|a, b| b.at.cmp(&a.at).then(b.id.cmp(&a.id)));
        Ok(list)
    }

    /// None if there is nothing in it to read.
    fn describe(&mut self, id: u32, n: &UserNotification) -> Option<Notification> {
        let visual = n.Notification().ok()?.Visual().ok()?;
        // Apps with the old kind of toasts have no generic part; their first one is as good.
        let part = KnownNotificationBindings::ToastGeneric().and_then(|kind| visual.GetBinding(&kind)).or_else(|_| visual.Bindings()?.GetAt(0)).ok()?;
        let texts = part.GetTextElements().ok()?;
        let mut lines = (0..texts.Size().ok()?).filter_map(|i| texts.GetAt(i).ok()?.Text().ok()).flat_map(|t| lines(&t.to_string_lossy()));
        let title = lines.next()?;
        let body = lines.collect();
        let app = n.AppInfo().ok();
        let app_id = app.as_ref().and_then(|a| a.AppUserModelId().ok()).map(|s| s.to_string_lossy()).unwrap_or_default();
        let shown = app.and_then(|a| a.DisplayInfo().ok());
        let name = shown.as_ref().and_then(|d| d.DisplayName().ok()).map(|s| s.to_string_lossy()).unwrap_or_default();
        let at = n.CreationTime().ok().and_then(|t| from_filetime(t.UniversalTime as u64)).unwrap_or_else(SystemTime::now);
        let icon = match self.icons.get(&app_id) {
            Some(icon) => icon.clone(),
            None => {
                let icon = shown.and_then(|d| logo(&d).ok()).map(Arc::new);
                self.icons.insert(app_id.clone(), icon.clone());
                icon
            }
        };
        // Looked for once, when it is new.
        // (Not in the `match` itself: the list would stay locked while the picture is read, and the drawing waits for it.)
        let known = lock(&self.shared).list.iter().find(|k| k.id == id && k.title == title && k.at == at).cloned();
        let sender = match known { Some(k) => k.sender.clone(), None => crate::people::picture(id, &app_id).map(Arc::new) };
        Some(Notification { id, app_id, app: name, title, body, at, icon, sender })
    }

    /// Tells about those that came since the last time one popped up.
    fn popped_up(&mut self) {
        self.read();
        let list = lock(&self.shared).list.clone();
        for new in arrived(&mut self.seen, &list, SystemTime::now()) { (self.sink)(NotificationEvent::Arrived(new)); }
    }
}

impl Duty for Watcher {
    type Order = Order;

    fn message(&mut self, message: u32, _: WPARAM, _: LPARAM) { if message == POPPED_UP { self.popped_up(); } }

    fn order(&mut self, order: Order) {
        let listener = UserNotificationListener::Current();
        match order {
            Order::Refresh => {}
            Order::Request => {
                // It may take the user minutes to answer; the thread has other things to do until then.
                let window = WINDOW.get().0 as isize;
                let asked = listener.and_then(|l| l.RequestAccessAsync()).and_then(|a| a.when(move |_| {
                    let _ = unsafe { PostMessageW(Some(crate::sys::hwnd(window)), POPPED_UP, WPARAM(0), LPARAM(0)) };
                }));
                if asked.is_ok() { return; }
            }
            Order::Remove(ids) => if let Ok(l) = listener { for id in ids { let _ = l.RemoveNotification(id); } }
        }
        self.read();
    }
}

impl Drop for Watcher { fn drop(&mut self) { if !self.hook.is_invalid() { let _ = unsafe { UnhookWinEvent(self.hook) }; } } }

unsafe extern "system" fn uncloaked(_: HWINEVENTHOOK, _: u32, h: HWND, object: i32, _: i32, _: u32, _: u32) {
    let toast = object == OBJID_WINDOW.0 && class_name(h) == "Windows.UI.Core.CoreWindow"
        && process_path(window_process(h)).is_some_and(|p| named(&p, "ShellExperienceHost"));
    if toast { let _ = unsafe { PostMessageW(Some(WINDOW.get()), POPPED_UP, WPARAM(0), LPARAM(0)) }; }
}

fn access() -> Access {
    match UserNotificationListener::Current().and_then(|l| l.GetAccessStatus()) {
        Ok(UserNotificationListenerAccessStatus::Allowed) => Access::Allowed,
        Ok(UserNotificationListenerAccessStatus::Denied) => Access::Denied,
        Ok(_) => Access::NotAsked,
        Err(_) => Access::Unavailable,
    }
}

/// The new ones, the oldest first. `seen` has all of `list` afterwards, and nothing that has gone.
fn arrived(seen: &mut HashSet<u32>, list: &[Arc<Notification>], now: SystemTime) -> Vec<Arc<Notification>> {
    let new = list.iter().rev().filter(|n| !seen.contains(&n.id) && now.duration_since(n.at).unwrap_or_default() < FRESH).cloned().collect();
    *seen = list.iter().map(|n| n.id).collect();
    new
}

fn lines(text: &str) -> Vec<String> { text.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_owned).collect() }

fn logo(of: &windows::ApplicationModel::AppDisplayInfo) -> Result<Pixels> {
    let stream = answer!(of.GetLogo(Size { Width: ICON, Height: ICON })?.OpenReadAsync());
    let stream: IStream = unsafe { CreateStreamOverRandomAccessStream(&stream)? };
    Ok(picture::decode_stream(&stream, ICON as u32 * 2)?.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(id: u32, second: u64) -> Arc<Notification> {
        Arc::new(Notification { id, app_id: "a".into(), app: "A".into(), title: "secret".into(), body: vec![], at: crate::sys::from_ms(second * 1000), icon: None, sender: None })
    }

    #[test]
    fn what_is_new() {
        let now = crate::sys::from_ms(100_000);
        let mut seen = HashSet::from([1, 9]);
        let list = [one(4, 99), one(3, 98), one(2, 10), one(1, 97)]; // 2 came long ago, unnoticed
        assert_eq!(arrived(&mut seen, &list, now).iter().map(|n| n.id).collect::<Vec<_>>(), [3, 4]);
        assert!(arrived(&mut seen, &list, now).is_empty());
        assert_eq!(seen, HashSet::from([1, 2, 3, 4]), "9 has gone");
        assert_eq!(arrived(&mut seen, &[one(5, 101)], now).len(), 1, "a clock a little ahead");
    }

    /// With silent ones of our own in the real list, which nobody sees pop up; says numbers only.
    #[test]
    #[ignore]
    fn removed_ones_stay_away() {
        use windows::{Data::Xml::Dom::XmlDocument, UI::Notifications::{ToastNotification, ToastNotificationManager}, core::{HSTRING, h}};
        const WHO: &str = r"{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\WindowsPowerShell\v1.0\powershell.exe";
        let show = |i: usize| {
            let x = XmlDocument::new().unwrap();
            x.LoadXml(&HSTRING::from(format!("<toast><visual><binding template='ToastGeneric'><text>ZeiLand trial {i}</text></binding></visual><audio silent='true'/></toast>"))).unwrap();
            let t = ToastNotification::CreateToastNotification(&x).unwrap();
            (t.SetTag(&HSTRING::from(format!("zl{i}"))).unwrap(), t.SetGroup(h!("zltrial")).unwrap(), t.SetSuppressPopup(true).unwrap());
            ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(WHO)).unwrap().Show(&t).unwrap();
        };
        let (tx, news) = channel();
        let tx = Mutex::new(tx);
        let all = Notifications::start(Arc::new(move |e| { let _ = lock(&tx).send(e); }));
        std::thread::sleep(Duration::from_millis(1500));
        let ours = |l: &[Arc<Notification>]| l.iter().filter(|n| n.title.starts_with("ZeiLand trial")).map(|n| n.id).collect::<Vec<_>>();
        for round in 0..5 {
            (0..6).for_each(show);
            std::thread::sleep(Duration::from_millis(500));
            all.refresh();
            std::thread::sleep(Duration::from_millis(500));
            while news.try_recv().is_ok() {}
            let mine = ours(&all.list());
            // As the user does it: one click after the other. What the screen shows is what is left, and all of the list at each word.
            let (mut screen, mut back) = (mine.clone(), 0);
            for (i, id) in mine.iter().enumerate() {
                all.remove(*id);
                screen.retain(|s| s != id);
                let end = std::time::Instant::now() + Duration::from_millis(if i % 2 == 0 { 60 } else { 250 });
                while let Ok(e) = news.recv_timeout(end.saturating_duration_since(std::time::Instant::now())) {
                    if matches!(e, NotificationEvent::Changed) { screen = ours(&all.list()); back += screen.iter().filter(|s| mine[..=i].contains(s)).count(); }
                }
            }
            println!("round {round}: {} sent, {back} times one came back, {} left on the screen, {} in our list", mine.len(), screen.len(), ours(&all.list()).len());
            assert!(mine.len() == 6 && back == 0 && screen.is_empty() && ours(&all.list()).is_empty());
        }
        let _ = ToastNotificationManager::History().and_then(|h| h.RemoveGroupWithId(h!("zltrial"), &HSTRING::from(WHO)));
    }

    #[test]
    fn what_was_taken_away() {
        let mut s = State { list: vec![one(3, 30), one(2, 20), one(1, 10)].into(), ..Default::default() };
        assert_eq!(s.take_away(|n| n.id == 2), [2]);
        assert_eq!(s.list.iter().map(|n| n.id).collect::<Vec<_>>(), [3, 1]);
        assert!(s.is_gone(2, one(2, 20).at) && !s.is_gone(1, one(1, 10).at));
        // The number is used again for a new one.
        assert!(!s.is_gone(2, one(2, 99).at));
        assert_eq!(s.take_away(|_| true), [3, 1]);
        assert!(s.list.is_empty() && s.take_away(|_| true).is_empty());
        s.list = (0..1500).map(|i| one(i, i as u64)).collect();
        s.take_away(|_| true);
        assert!(s.gone.len() == REMEMBERED && s.is_gone(1499, one(0, 1499).at));
    }

    #[test]
    fn words() {
        assert_eq!(lines(" a \r\n\n b"), ["a", "b"]);
        assert!(!format!("{:?}", one(1, 1)).contains("secret"));
    }
}
