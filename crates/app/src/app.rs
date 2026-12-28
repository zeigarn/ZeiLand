// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
use std::{collections::HashMap, path::PathBuf, rc::Rc, time::{Duration, Instant}};

use windows::{
    Win32::{System::Com::*, UI::{HiDpi::*, WindowsAndMessaging::*}},
    core::Result,
};
use zei_core::{motion::{Feel, Spring}, *};
use zei_gfx::{Backdrop, Gpu, ScreenCapture, Surface, decode, icon};
use zei_machine::idle::{Idle, Watch};
use zei_shell::{Apps, apps, keys::{self, Key, Keys, Wanted}, screens, taskbar, tray::Tray, wallpaper, windows as wins};

use crate::{
    agenda, aod::{self, Aod}, bar::{self, Bar}, centre::Centre, clipboard::Shelf, control::Control, cx::{Action, At, Cx, Event, Panel, Room, ScreenState, View}, dock::Dock, host::{self, Kind, Mail, Raw, Window}, island::{self, Island}, launcher::Launcher, guide::Guide, overview::Overview, combos, pin::{self, Pin}, shot::{For, Shot, Taken}, notify::{self, Icon}, settings_ui::SettingsView, start, welcome::Welcome,
    menu::MenuView, preview::PreviewView, switcher::{Switch, Switcher}, tip::Tip, ui::{Pointer, Ui},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Role { Dock, Bar, Island, Tip, Aod, Corner(usize), Pin, Offer, /** On the desktop, by its number. */ Card(u32), Panel(Panel) }

/// Glass over the live screen is drawn again when something under it changes, but not because of its own last picture.
#[derive(Default)]
struct Calm { /** Only what lies behind the glass has changed. */ ground: bool, /** Pictures in a row that could not be drawn. */ failed: u32, /** When it was drawn last. */ drew: Option<Instant>, /** One look more, in case something else changed just then. */ late: Option<Instant>, /** That look was the last picture. */ looked: bool, /** Where in its window the glass is, if not everywhere. */ glass: Option<Rect> }

/// How far the blur of a glass reaches beyond it.
const REACH: f32 = 64.0;
/// How soon after a drawing Windows may report that very drawing as a change.
const ECHO: Duration = Duration::from_millis(34);

impl Calm {
    /// Where a change shows in its glass.
    fn around(&self, area: Rect, scale: f32) -> Rect { self.glass.unwrap_or(area).inset(-REACH * scale) }
    /// Whether these changes (on the desktop) are a reason to draw this window again.
    fn moved_by(&mut self, changed: &[Rect], area: Rect, scale: f32) -> bool {
        let glass = self.around(area, scale);
        let near: Vec<&Rect> = changed.iter().filter(|r| r.intersects(&glass)).collect();
        let fresh = self.drew.is_some_and(|t| t.elapsed() < ECHO);
        let own = |r: &&Rect| fresh && r.x >= area.x && r.y >= area.y && r.right() <= area.right() && r.bottom() <= area.bottom();
        if near.iter().any(|r| !own(r)) { (self.late, self.looked) = (None, false); return true; }
        if !near.is_empty() && !self.looked { self.late.get_or_insert_with(|| Instant::now() + Duration::from_millis(200)); }
        false
    }
}

/// Bar or dock over something that fills the screen, as on a Mac: away, and back while the pointer is at their edge.
#[derive(Clone, Copy, Default)]
struct Edge { out: bool, since: Option<Instant> }

impl Edge {
    /// `touch`: the pointer is at the very edge. `stay`: it is on what came out, or something of that is open.
    /// True when it comes out or goes away now.
    fn feel(&mut self, touch: bool, stay: bool, wait: Duration, now: Instant) -> bool {
        if if self.out { stay } else { !touch } { self.since = None; return false; }
        if now - *self.since.get_or_insert(now) < wait { return false; }
        *self = Edge { out: !self.out, since: None };
        true
    }
}

struct Slot {
    role: Role,
    window: Window,
    view: Box<dyn View>,
    screen: usize,
    /// How far it is open; bars always are, but for a full screen.
    open: Spring,
    strip: Option<taskbar::Strip>,
    /// When it wants to be drawn again though nothing happened (a clock, a blinking cursor).
    again: Option<Instant>,
    /// Closed, and given up then: what is not used gives its memory back.
    closed: Option<Instant>,
    calm: Calm,
    /// What was behind it when it opened, for as long as it is open (see `show_in_recordings`).
    ground: Option<Rc<Backdrop>>,
}

/// Files dragged out of Explorer. Windows brings them to a program that takes them, but not to one that runs as
/// administrator, and then says nothing: so we look ourselves where they are let go of.
struct Haul { /** The window they come from. */ from: isize, files: Vec<std::path::PathBuf>, next: Instant, /** Which of our windows they are over, and where. */ over: Option<(isize, Vec2)>, /** Let go of over it. */ gone: Option<Instant> }

/// A corner of the screen: nothing to see, but the pointer is felt there.
struct Corner;
impl View for Corner { fn live(&self, _: &Cx) -> bool { false } fn draw(&mut self, _: &mut Ui, _: &mut Cx, _: Room) -> Option<Rect> { None } }

/// The live picture of a screen, while some glass shows it.
struct Seeing { capture: ScreenCapture, picture: Rc<Backdrop>, ready: bool, since: Instant, last_used: Instant, /** Where on the screen changes are asked for. */ watched: Vec<Rect> }

/// A picture of the screen on its way: first our own windows have to be seen on it.
struct Shooting { what: For, screen: usize, start: Instant, capture: Option<(ScreenCapture, Rc<Backdrop>)> }

pub struct Program {
    cx: Cx,
    slots: Vec<Slot>,
    seeing: HashMap<usize, Seeing>,
    /// The screens there is no live picture of, since then.
    blind: HashMap<usize, Instant>,
    mail: Mail<Event>,
    settings_file: PathBuf,
    refresh_at: Option<Instant>,
    save_at: Option<Instant>,
    rebuild_at: Option<Instant>,
    /// The taskbar's place could not be taken: when to try again.
    stand_at: Option<Instant>,
    quit: bool,
    end_at: Option<Instant>,
    script: Option<crate::script::Script>,
    idle: Option<Idle>,
    /// The screen a game or film fills, and all screens where something does.
    full: Option<isize>, filled: Vec<isize>, /** The window that fills the one in use; it shows pages or films and is no game. */ by: isize, calm: bool, /** The cards lie over the desktop, which is in front. */ lifted: bool,
    /// When to see whether something else is chosen in Explorer.
    look_at: Option<Instant>,
    /// The window dragged with the Windows key.
    dragged: isize,
    /// What the combinations the hook watches for do, in its order.
    table: Vec<&'static str>,
    /// The Windows key is held since then; it was last pressed alone then.
    held: Option<Instant>, tapped: Option<Instant>,
    /// Bar and dock of each screen while something fills it, and when to look for the pointer again.
    edges: Vec<[Edge; 2]>, edges_at: Option<Instant>,
    /// When to see whether Windows keeps our strips free, and how often it did not.
    strips_at: Option<Instant>, forgotten: u32,
    /// The corner the pointer is in, since when, and whether it has done its work.
    corner: Option<(usize, Instant)>, cornered: Option<usize>,
    shooting: Option<Shooting>,
    /// The message by which Windows tells that a program calls for attention.
    flash: u32,
    keys: Option<Keys>,
    tray: Option<Tray>,
    taken: Option<taskbar::Taken>,
    moves: Option<(u32, wins::Watch)>,
    /// The game in front has a guard against cheats: all keys are its own, whatever the settings say. And of each program
    /// with a window whether it is a game.
    guarded: bool, asked: Option<(u32, Instant, u8)>, ask_at: Option<Instant>, games: std::collections::HashMap<PathBuf, bool>,
    /// A hidden window for what Windows tells everyone.
    ear: isize,
    data: PathBuf,
    /// Whether this version was noted as one that runs.
    noted: bool,
    /// It was said that nothing can be saved.
    warned: bool,
    /// Our icon in Windows' own taskbar.
    icon: Option<Icon>,
    end_on_input: Option<(Idle, Instant)>,
    /// Now would be a bad moment to be replaced by a newer version.
    busy: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// The always-on display that any input ends is shown since then.
    aod_since: Option<Instant>,
    started: Instant, lost: bool,
    /// Keys were pressed whose hotkey has not come yet.
    keys_at: Option<Instant>,
    /// Windows is taking a picture of the screen since then: for once we may be seen on it.
    pictured: Option<Instant>,
    /// Files on their way out of Explorer.
    haul: Option<Haul>,
    /// Explorer does not keep our strips free; we do it ourselves.
    own_room: bool,
    /// When the calendar, the timers and the like were last looked after.
    cared: Instant,
    drawn: Vec<Role>,
    regrounded: u32,
    /// For tests: a film behind every glass, drawn as it is now or, to compare, with everything on it.
    film: Option<(Instant, bool)>,
    carried: Option<zei_shell::drag::Carried>,
    /// When the list of programs was last read, and when we last made sure to be the taskbar others find.
    listed: Instant, in_front: Instant,
}

pub fn run(args: &[String]) -> Result<()> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
    }
    zei_devices::keep_com();
    host::register()?;
    // `--real`: the same play, but on the real screen, beside what is there.
    let stage = args.iter().any(|a| a.starts_with("--do=")) && !args.iter().any(|a| a == "--real");
    host::STAGE.store(stage, std::sync::atomic::Ordering::Relaxed);
    if stage && let Some(s) = args.iter().find_map(|a| a.strip_prefix("--screen=")) { screens::pretend(s); }
    let trying = stage || args.iter().any(|a| a == "--try" || a == "--real");
    if trying { zei_shell::apps::start_nothing(); }
    // Beside the normal desktop, for a look, any number may run.
    let _only = if trying { None } else { match start::only(args) { Some(o) => Some(o), None => return Ok(()) } };
    let base = start::data();
    // Trying it out reads the real choices but never writes them.
    let data = if trying { base.join("try") } else { base.clone() };
    let settings_file = data.join("settings.json");
    let settings = if args.iter().any(|a| a == "--fresh") { Settings::default() } else if !trying || settings_file.exists() { Settings::load(&settings_file) } else { std::fs::read_to_string(base.join("settings.json")).map(|t| Settings::parse(&t)).unwrap_or_default() };
    crate::set_english(match settings.language.as_deref() { Some(l) => l == "en", None => !windows_speaks_turkish() });

    if args.iter().any(|a| a == "--en") { crate::set_english(true); }

    if !trying && start::elevate(args, &settings) { return Ok(()); }

    host::SEEN.store(args.iter().any(|a| a == "--seen"), std::sync::atomic::Ordering::Relaxed);

    let gpu = Gpu::new(true)?;
    let mail = Mail::new()?;
    let post = mail.post();
    gpu.when_lost(move || post(Event::Lost));
    let cx = Cx::new(gpu, settings, trying, data.clone(), mail.post());
    let mut p = Program {
        cx, slots: vec![], seeing: HashMap::new(), blind: HashMap::new(), mail, settings_file, refresh_at: None, save_at: None, rebuild_at: None, stand_at: None, quit: false, end_at: None, script: None, idle: None,
        full: None, filled: vec![], by: 0, calm: false, edges: vec![], edges_at: None, strips_at: None, forgotten: 0, lifted: false, dragged: 0, look_at: None, table: vec![], held: None, tapped: None, corner: None, cornered: None, shooting: None, flash: 0, keys: None, tray: None, taken: None, moves: None, guarded: false, asked: None, ask_at: None, games: Default::default(), ear: 0, data, noted: false, warned: false, icon: None, end_on_input: None, busy: Default::default(), aod_since: None, started: Instant::now(), lost: false, keys_at: None, pictured: None, haul: None, own_room: false, cared: Instant::now(), drawn: vec![], regrounded: 0, film: None, carried: None, listed: Instant::now(), in_front: Instant::now(),
    };
    if let Some(s) = args.iter().find_map(|a| a.strip_prefix("--do=")) { p.script = Some(crate::script::Script::new(s)); }
    if let Some(s) = args.iter().find_map(|a| a.strip_prefix("--seconds=")).and_then(|s| s.parse().ok()) { p.end_at = Some(Instant::now() + Duration::from_secs(s)); }
    TRACE.store(args.iter().any(|a| a == "--trace"), std::sync::atomic::Ordering::Relaxed);
    if args.iter().any(|a| a == "--light") { p.cx.dark = false; }

    let ear = host::listener()?;
    p.ear = ear;
    let s = p.cx.settings.clone();
    p.cx.services.attach(ear, &s);
    crate::services::bring_timer(&mut p.cx);
    let _watch = wins::watch();
    if !stage { p.flash = wins::hear_flashes(ear); host::hear_sessions(ear); }
    if !trying {
        if p.cx.settings.shell { p.take_over(); } else { p.icon = Some(Icon::show(ear)); }
        let busy = p.busy.clone();
        let automatic = p.cx.settings.auto_update;
        p.cx.services.watch_updates(automatic, move || !busy.load(std::sync::atomic::Ordering::Relaxed));
        p.greet();
    }
    if p.cx.agenda.damaged { p.cx.island.tell(island::Notice::long("file", island::Face::Glyph(zei_gfx::icon::WARNING_CIRCLE, crate::widgets::ORANGE), crate::tr("Görevler okunamadı", "The tasks could not be read")).sub(crate::tr("Eski dosya agenda.json.bad adıyla duruyor", "The old file is kept as agenda.json.bad")).seconds(12.0)); }
    // For a test of the real thing with nobody at the PC: takes the taskbar's place until somebody touches the PC.
    if trying && !stage && args.iter().any(|a| a == "--stand-in") { if !args.iter().any(|a| a == "--stay") { p.end_on_input = Some((Idle::new(), Instant::now())); } p.take_over(); }
    // Only the keys, beside whatever stands there: for tests with real presses.
    if trying && !stage && args.iter().any(|a| a == "--hook") { keys::try_out(); p.watch_keys(); }
    if let Err(e) = p.make_screens() {
        // With nothing to show there is no point in going on; a part that is missing is made a moment later.
        if p.slots.is_empty() { return Err(e); }
        start::jot(&format!("screens: {e}"));
        p.rebuild_at = Some(Instant::now() + Duration::from_secs(1));
    }
    // A sheet that is open from the start, for tests on the real screen.
    if trying && !stage && let Some(name) = args.iter().find_map(|a| a.strip_prefix("--open=")) { p.open_by_name(name); }
    p.list_programs();
    if !stage { p.cx.windows.refresh(&p.cx.apps); }
    p.run_loop();
    if args.iter().any(|a| a == "--stand-in") { eprintln!("icons of other programs: {}, programs: {}, windows: {}", p.cx.tray.len(), p.cx.apps.list.len(), p.cx.windows.list.len()); }
    if !stage { p.cx.settings.save_later(&p.settings_file); }
    zei_core::written();
    // The setup looks at this before it trusts a new version.
    if stage && UNDRAWN.load(std::sync::atomic::Ordering::Relaxed) { return Err(windows::core::Error::from_hresult(windows::Win32::Foundation::E_FAIL)); }
    Ok(())
}

/// Some picture could not be drawn.
static UNDRAWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// So often in a row, a quarter of a second apart, before the processor draws instead of the card.
const HOPELESS: u32 = 40;

/// The name of the program in front, small and without its ending.
fn in_front() -> String {
    let pid = zei_shell::util::window_process(unsafe { GetForegroundWindow() });
    zei_shell::util::process_path(pid).and_then(|p| p.file_stem().map(|n| n.to_string_lossy().to_lowercase())).unwrap_or_default()
}

/// Only copies of our own making are taken away.
pub fn drop_gif(folder: &std::path::Path, file: &str) { let f = std::path::Path::new(file); if f.parent() == Some(folder) { let _ = std::fs::remove_file(f); } }

pub fn windows_speaks_turkish() -> bool { unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() & 0x3FF == 0x1F } }

/// The first makes the processor draw instead of the card; the second says that we chose so ourselves.
pub const SOFT: &str = "ZEILAND_SOFTWARE";
pub const FELL_BACK: &str = "ZEILAND_FELL_BACK";

/// With `--trace`: says which step took long, to find what makes the program stutter.
static TRACE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
struct Step(&'static str, Instant);
fn step(name: &'static str) -> Step { Step(name, Instant::now()) }
impl Drop for Step { fn drop(&mut self) { let ms = self.1.elapsed().as_millis(); if ms >= 12 && TRACE.load(std::sync::atomic::Ordering::Relaxed) { eprintln!("{:>5} ms  {}", ms, self.0); } } }

/// How long the Windows key is held before it shows what the keys do; how soon a second press has to follow the first;
/// how long the pointer rests in a corner; and after how long a closed sheet is given up.
const HELD: Duration = Duration::from_millis(850);
const TWICE: Duration = Duration::from_millis(420);
const CORNER: Duration = Duration::from_millis(130);
const UNUSED: Duration = Duration::from_secs(150);
/// How long Windows has to bring us dropped files itself.
const LET_GO: Duration = Duration::from_millis(260);

impl Slot {
    /// Bar, dock and island come from their edge and go there.
    fn slide(&mut self, on: bool) {
        if on && !self.window.visible { self.open.jump(0.0); self.window.show(); }
        if !on && !self.window.visible { return; }
        self.open.feel = Feel::new(0.32, 1.0);
        self.open.target = on as u8 as f32;
        self.window.dirty = true;
    }
}

impl Program {
    // ---- Taking the taskbar's place ----

    /// The first time: the welcome. After an update: a word that it is done.
    fn greet(&mut self) {
        let now = env!("CARGO_PKG_VERSION").to_owned();
        let before = self.cx.settings.last_run_version.replace(now.clone());
        if !self.cx.settings.welcome_shown || before.as_ref().is_some_and(|b| b.starts_with("0.")) && now.starts_with("1.") { self.cx.show_welcome = true; }
        else if before.is_some_and(|b| b != now) {
            use crate::island::{Face, Notice};
            self.cx.island.tell(Notice::short("update", Face::Glyph(zei_gfx::icon::CHECK_CIRCLE, crate::widgets::GREEN), format!("ZeiLand {now}")).sub(crate::tr("güncellendi", "installed")).seconds(3.5));
        }
        self.cx.save();
    }

    /// The settings say whether we stand in for the taskbar; makes it so.
    fn stand(&mut self) {
        if self.cx.trying || self.cx.settings.shell == self.taken.is_some() { return; }
        if self.cx.settings.shell { self.take_over(); }
        else {
            // First the strips of the screen and our stand-in for the tray, then the taskbar itself comes back.
            self.slots.retain(|s| matches!(s.role, Role::Panel(_) | Role::Pin));
            (self.keys, self.tray, self.taken, self.own_room) = (None, None, None, false);
            self.cx.services.keys_are_watched(false);
            self.cx.tray.clear();
            taskbar::announce();
            self.icon = Some(Icon::show(self.ear));
        }
    }

    fn take_over(&mut self) {
        let program = std::env::current_exe().unwrap_or_default();
        match taskbar::take(&self.data.join("taskbar.txt"), &program) {
            Ok(t) => self.taken = Some(t),
            Err(e) => {
                start::jot(&format!("the taskbar stays: {e}"));
                // Said once; tried again now and then, for what stood in the way may be gone.
                if self.icon.is_none() {
                    self.icon = Some(Icon::show(self.ear));
                    self.cx.island.tell(island::Notice::long("file", island::Face::Glyph(zei_gfx::icon::WARNING_CIRCLE, crate::widgets::ORANGE), crate::tr("Görev çubuğunun yeri alınamadı", "The taskbar's place could not be taken"))
                        .sub(crate::tr("Windows ya da virüs programı engelledi, birazdan yeniden denenecek", "Windows or an antivirus stood in the way; it is tried again in a while")).seconds(10.0));
                }
                self.stand_at = Some(Instant::now() + Duration::from_secs(60));
                return;
            }
        }
        self.icon = None;
        self.tray = Tray::start().ok();
        self.watch_keys();
    }

    fn watch_keys(&mut self) {
        let post = self.mail.post();
        let keys = Keys::start(std::sync::Arc::new(move |k| post(Event::Keys(k))));
        keys.attach(self.ear);
        self.keys = Some(keys);
        self.set_keys();
    }

    /// In a game every key belongs to the game, and in one with a guard against cheats nothing of ours may listen.
    fn set_keys(&mut self) {
        let Some(k) = &self.keys else { return };
        let s = &self.cx.settings;
        let mut all = combos::table(&self.cx);
        if !s.clipboard { all.retain(|c| c.1 != "clipboard"); }
        self.table = all.iter().map(|c| c.1).collect();
        let game = self.full.is_some() && !self.calm || self.guarded;
        let wanted = if game && s.keys_in_games && !self.guarded { Wanted { start: s.take_win_key, switch: s.take_alt_tab, combos: all.into_iter().map(|c| c.0).collect(), ..Wanted::default() } } else if game { Wanted::default() } else {
            // Without our own sign for it the volume keys stay with Windows, which has one.
            Wanted { start: s.take_win_key, switch: s.take_alt_tab, numbers: s.take_win_numbers, volume: s.take_volume_keys && s.show_volume, drag: s.win_drag, look: s.quick_look, combos: all.into_iter().map(|c| c.0).collect() }
        };
        let any = wanted != Wanted::default();
        k.set(wanted);
        self.cx.services.keys_are_watched(any || game);
    }

    fn list_programs(&mut self) {
        self.listed = Instant::now();
        let post = self.mail.post();
        zei_shell::util::worker("programs", move || post(Event::Apps(apps::load())));
    }

    /// The card or the compositor started anew and with it went everything we drew on. A fresh copy takes our place:
    /// surer than making every single thing again.
    fn renew(&mut self) { self.replace(false) }
    /// `soft`: the card is there but does not draw. The next copy lets the processor do it, until the card changes.
    fn replace(&mut self, soft: bool) {
        if soft && (std::env::var_os(SOFT).is_some() || host::on_stage()) { return; }
        self.lost = true;
        // Not over and over while a driver is being installed.
        let wait = Duration::from_secs(12).saturating_sub(self.started.elapsed());
        if !wait.is_zero() { self.rebuild_at = Some(Instant::now() + wait); return; }
        if self.quit || host::on_stage() { return; }
        crate::usage::save(&mut self.cx);
        if !self.cx.trying { self.cx.settings.save_later(&self.settings_file); zei_core::written(); }
        let args = std::env::args().skip(1).filter(|a| a != "--after-crash" && a != "--lose");
        let Ok(program) = std::env::current_exe() else { return };
        let mut next = std::process::Command::new(program);
        next.args(args).arg("--after-crash");
        if soft { next.env(SOFT, "1").env(FELL_BACK, "1"); } else if std::env::var_os(FELL_BACK).is_some() { next.env_remove(SOFT).env_remove(FELL_BACK); }
        self.quit = next.spawn().is_ok();
    }

    /// The bars, made anew. What goes wrong is tried again.
    fn screens_anew(&mut self) {
        if self.lost || self.cx.gpu.is_lost() { return self.renew(); }
        if let Err(e) = self.make_screens() {
            start::jot(&format!("screens: {e}"));
            self.rebuild_at = Some(Instant::now() + Duration::from_secs(1));
        }
    }

    // ---- Windows of ours ----

    /// One set of bars for each screen. Called again when screens come, go or change.
    fn make_screens(&mut self) -> Result<()> {
        // Open panels stay (the settings change what is being rebuilt), but not across a change of screens.
        let same = screens::all().iter().map(|s| (s.handle, s.area)).eq(self.cx.screens.iter().map(|s| (s.info.handle, s.info.area)));
        let panels: Vec<Slot> = std::mem::take(&mut self.slots).into_iter().filter(|s| same && matches!(s.role, Role::Panel(_) | Role::Pin)).collect();
        if !same { self.cx.open.clear(); }
        // The always-on display goes too, and with it the wish to keep the screen on.
        if self.aod_since.take().is_some() || self.slots.iter().any(|s| s.role == Role::Aod) { host::keep_screen_on(host::Awake::Display, false); }
        self.seeing.clear();
        self.blind.clear();
        self.cx.screens.clear();
        // One part that cannot be made does not take the others with it.
        let mut wrong: Option<windows::core::Error> = None;
        self.cx.standing = self.taken.is_some();
        for (i, info) in screens::all().into_iter().enumerate() {
            let wall = Rc::new(Backdrop::new(&self.cx.gpu, info.area.w as u32, info.area.h as u32)?);
            wall.paint(|p| p.fill(rect(0.0, 0.0, 1e5, 1e5), rgb(0x1C1C22)))?;
            let (k, standing) = (info.scale, self.taken.is_some());
            let add = |slots: &mut Vec<Slot>, role: Role, name: &str, area: Rect, view: Box<dyn View>, strip: Option<(bool, f32)>| -> Result<()> {
                let window = Window::new(&self.cx.gpu, name, area, k, Kind::Passive, true)?;
                if matches!(role, Role::Dock | Role::Bar) { window.take_files(); }
                let strip = strip.filter(|_| standing).map(|(top, h)| {
                    let mut s = taskbar::Strip::new(window.hwnd, top);
                    s.reserve(info.area, (h * k).round());
                    s
                });
                slots.push(Slot { role, window, view, screen: i, open: Spring::at(1.0), strip: strip, again: None, closed: None, calm: Calm::default(), ground: None });
                Ok(())
            };
            let s = &self.cx.settings;
            if self.cx.has_bar() && (i == 0 || s.bar_all_screens) {
                let area = rect(info.area.x, info.area.y, info.area.w, ((bar::HEIGHT + 14.0) * k).round());
                let strip = (self.cx.bar_hides() == settings::Hide::Never).then_some((true, bar::HEIGHT));
                add(&mut self.slots, Role::Bar, "ZeiLand Bar", area, Box::new(Bar::default()), strip).unwrap_or_else(|e| wrong = Some(e));
            }
            if self.cx.has_bars() && (i == 0 || s.dock_all_screens) {
                let h = ((s.dock_size * 2.6 + 90.0) * k).round();
                let bottom = if self.cx.trying && !standing && !host::on_stage() { info.work.bottom() } else { info.area.bottom() };
                let strip = (self.cx.dock_hides() == settings::Hide::Never).then_some((false, s.dock_size * 1.34 + 12.0));
                add(&mut self.slots, Role::Dock, "ZeiLand Dock", rect(info.area.x, bottom - h, info.area.w, h), Box::new(Dock::default()), strip).unwrap_or_else(|e| wrong = Some(e));
            }
            // The corners feel the pointer; a point of the screen that would do nothing gets no window.
            for (c, what) in s.corners.iter().enumerate().filter(|c| !c.1.is_empty()) {
                let _ = what;
                let (x, y) = (if c % 2 == 0 { info.area.x } else { info.area.right() - 2.0 }, if c < 2 { info.area.y } else { info.area.bottom() - 2.0 });
                add(&mut self.slots, Role::Corner(c), "ZeiLand Corner", rect(x, y, 2.0, 2.0), Box::new(Corner), None).unwrap_or_else(|e| wrong = Some(e));
            }
            let full = self.cx.settings.hide_in_fullscreen && self.filled.contains(&info.handle);
            self.cx.screens.push(ScreenState { info, wall, small: None, bright_top: false, covered: false, hidden: false, full, bar_out: false, dock_out: false });
        }
        if let Some((screen, area)) = self.island_place() {
            let k = self.cx.screens[screen].info.scale;
            match Window::new(&self.cx.gpu, "ZeiLand Island", area, k, Kind::Passive, true) {
                Ok(window) => {
                    window.take_files();
                    self.slots.push(Slot { role: Role::Island, window, view: Box::new(Island::default()), screen, open: Spring::at(1.0), strip: None, again: None, closed: None, calm: Calm::default(), ground: None });
                }
                Err(e) => wrong = Some(e),
            }
        }
        self.read_wallpapers();
        // A game that just changed the screen keeps it for itself.
        for s in &mut self.slots { if !self.cx.screens.get(s.screen).is_some_and(|c| c.full) { s.window.show(); } }
        self.edges = vec![Default::default(); self.cx.screens.len()];
        // Asked for just now: whether we got it shows in a moment.
        (self.strips_at, self.forgotten) = (Some(Instant::now() + Duration::from_millis(700)), 1);
        // Laid over the bar, or they would never feel anything.
        for s in &self.slots { if matches!(s.role, Role::Corner(_)) && s.window.visible { s.window.to_top(); } }
        self.refresh_at.get_or_insert(Instant::now() + Duration::from_millis(100));
        for s in panels { s.window.to_top(); self.slots.push(s); }
        self.lay_cards();
        wrong.map_or(Ok(()), Err)
    }

    /// The cards of the settings, each where it belongs; what is no longer among them goes.
    fn lay_cards(&mut self) {
        let cards = if self.cx.settings.show_cards { self.cx.settings.cards.clone() } else { vec![] };
        self.slots.retain(|s| !matches!(s.role, Role::Card(n) if !cards.iter().any(|c| c.id == n && c.screen as usize == s.screen)));
        for c in cards {
            let Some(info) = self.cx.screens.get(c.screen as usize).map(|s| s.info.clone()) else { continue };
            let area = crate::cards::area(&c, info.area, info.scale);
            if let Some(s) = self.slots.iter_mut().find(|s| s.role == Role::Card(c.id)) { s.window.place(area); s.window.dirty = true; continue; }
            // A note is written on; the others leave the keyboard where it is.
            let kind = if c.kind == settings::CardKind::Note { Kind::Active } else { Kind::Passive };
            let Ok(mut window) = Window::new(&self.cx.gpu, "ZeiLand Card", area, info.scale, kind, false) else { continue };
            window.lie_low();
            if !self.filled.contains(&info.handle) { window.show(); }
            self.slots.push(Slot { role: Role::Card(c.id), window, view: Box::new(crate::cards::CardView::new(c.id)), screen: c.screen as usize, open: Spring::at(1.0), strip: None, again: None, closed: None, calm: Calm::default(), ground: None });
        }
    }

    /// The desktop was called to the front, or something else is there again.
    fn lift_cards(&mut self) {
        let cards: Vec<&Slot> = self.slots.iter().filter(|s| matches!(s.role, Role::Card(_)) && s.window.visible).collect();
        if cards.is_empty() || host::on_stage() { return; }
        if self.lifted { if !wins::on_desktop() && !cards.iter().any(|s| host::has_keys(s.window.hwnd)) { for s in &cards { s.window.lift(false); } self.lifted = false; } }
        else if cards.iter().any(|s| wins::desktop_over(s.window.area.center())) { for s in &cards { s.window.lift(true); } self.lifted = true; }
    }

    /// The screen the island is on and where its window stands there.
    fn island_place(&self) -> Option<(usize, Rect)> {
        let s = &self.cx.settings;
        let (i, x) = self.cx.island_home()?;
        let info = &self.cx.screens[i].info;
        let (w, h) = ((island::WIDE * s.island_scale * info.scale).round(), (island::TALL * s.island_scale * info.scale).round());
        // Near an edge the island is not in the middle of its window, or what it opens would lie beyond the edge.
        let x = if w >= info.area.w { info.area.cx() } else { x.clamp(info.area.x + w / 2.0, info.area.right() - w / 2.0) };
        Some((i, rect((x - w / 2.0).round(), info.area.y, w, h)))
    }

    /// Shows the always-on display when it is time and puts it away again. Says when to look next.
    fn watch_aod(&mut self) -> Option<Instant> {
        let s = self.cx.settings.clone();
        let asked = std::mem::take(&mut self.cx.show_aod);
        let shown = self.slots.iter().find(|s| s.role == Role::Aod).map(|_| ());
        let soon = |ms: u64| Some(Instant::now() + Duration::from_millis(ms));
        if shown.is_some() {
            let by_input = self.aod_since.is_some();
            let touched = self.aod_since.is_some_and(|t| !host::on_stage() && self.idle.as_ref().is_some_and(|i| i.since_input() + Duration::from_millis(500) < t.elapsed()));
            let done = if by_input { touched } else { !s.aod_enabled || s.aod_trigger != settings::AodTrigger::Always || self.full.is_some() };
            if done {
                self.slots.retain(|s| s.role != Role::Aod);
                self.aod_since = None;
                host::keep_screen_on(host::Awake::Display, false);
                if let Some(i) = &self.idle { i.watch(if s.aod_enabled { Watch::Loosely } else { Watch::Off }); }
                return soon(1000);
            }
            return if by_input { soon(250) } else { None };
        }
        if asked { self.show_aod(true); return soon(250); }
        if !s.aod_enabled || host::on_stage() { self.idle = None; return None; }
        match s.aod_trigger {
            settings::AodTrigger::Always => { if self.full.is_none() { self.show_aod(false); } None }
            settings::AodTrigger::Idle => {
                let idle = self.idle.get_or_insert_with(|| { let i = Idle::new(); i.watch(Watch::Loosely); i });
                let (wait, since) = (Duration::from_secs(s.aod_idle_minutes as u64 * 60), idle.since_input());
                if since < wait { return Some(Instant::now() + (wait - since) + Duration::from_millis(200)); }
                // A film being watched is not idling; a game left alone is, unless it holds the screen for itself.
                if self.full.is_some() && (self.film() || wins::holds_the_screen()) { return soon(60_000); }
                self.show_aod(true);
                soon(250)
            }
        }
    }

    /// The program in front is a browser.
    fn pages(&self) -> bool { aod::PAGES.contains(&in_front().as_str()) }

    /// The program that fills the screen plays a video.
    fn film(&self) -> bool {
        let (h, name) = (unsafe { GetForegroundWindow() }, in_front());
        aod::FILM.contains(&name.as_str()) || self.cx.services.players.iter().any(|p| p.playing && (p.app.to_lowercase().trim_end_matches(".exe") == name || self.cx.windows.get(h.0 as isize).is_some_and(|w| w.app.eq_ignore_ascii_case(&p.app))))
    }

    fn show_aod(&mut self, by_input: bool) {
        let wanted = self.cx.settings.aod_screen.clone();
        let own = self.island_place().map_or(0, |p| p.0);
        let all: Vec<usize> = (0..self.cx.screens.len()).filter(|i| match wanted.as_deref() { Some("*") => true, Some(d) if self.cx.screens.iter().any(|s| s.info.device == d) => self.cx.screens[*i].info.device == d, _ => *i == own }).collect();
        for i in all {
            let info = self.cx.screens[i].info.clone();
            let Ok(window) = Window::new(&self.cx.gpu, "ZeiLand Always On", info.area, info.scale, Kind::Passive, true) else { continue };
            self.slots.push(Slot { role: Role::Aod, window, view: Box::new(Aod::new(by_input)), screen: i, open: Spring::at(1.0), strip: None, again: None, closed: None, calm: Calm::default(), ground: None });
            self.slots.last_mut().unwrap().window.show();
        }
        self.aod_since = by_input.then(Instant::now);
        let idle = self.idle.get_or_insert_with(Idle::new);
        idle.watch(if by_input { Watch::Closely } else { Watch::Off });
        host::keep_screen_on(host::Awake::Display, true);
    }

    fn read_wallpapers(&self) {
        for s in &self.cx.screens {
            let (post, screen) = (self.mail.post(), s.info.clone());
            zei_shell::util::worker("wallpaper", move || {
                // Right after signing in Windows may not know it yet.
                let mut found = wallpaper::read(&screen);
                for _ in 0..8 { if found.is_ok() { break; } std::thread::sleep(Duration::from_secs(2)); found = wallpaper::read(&screen); }
                let Ok(mut w) = found else { return };
                // The stage may be given another picture, for the pictures we show to others.
                if host::on_stage() && let Some(f) = std::env::args().find_map(|a| a.strip_prefix("--wall=").map(PathBuf::from)) { w.picture = Some(f); }
                // Nothing behind glass needs more points than the screen has.
                let side = (screen.area.w.max(screen.area.h) * 1.5) as u32;
                // A kind of picture that only Windows itself can read: it keeps a copy that everybody can.
                let picture = w.picture.as_ref().and_then(|f| decode(f, side).ok().or_else(|| decode(&wallpaper::copy().filter(|_| screen.primary)?, side).ok()));
                let lead = if screen.primary { picture.as_ref().and_then(Pixels::lead) } else { None };
                post(Event::Wallpaper(screen.device, w, picture, lead));
            });
        }
    }

    fn view_of(panel: Panel) -> (Box<dyn View>, Kind) {
        match panel {
            Panel::Menu => (Box::new(MenuView::default()), Kind::Active),
            Panel::Preview => (Box::new(PreviewView::default()), Kind::Passive),
            Panel::Switcher => (Box::new(Switcher::default()), Kind::Passive),
            Panel::Launcher => (Box::new(Launcher::default()), Kind::Active),
            Panel::Control => (Box::new(Control::default()), Kind::Active),
            Panel::Settings => (Box::new(SettingsView::default()), Kind::Active),
            Panel::Clipboard => (Box::new(Shelf::default()), Kind::Active),
            Panel::Welcome => (Box::new(Welcome::default()), Kind::Active),
            Panel::Centre => (Box::new(Centre::default()), Kind::Active),
            Panel::Overview => (Box::new(Overview::default()), Kind::Active),
            Panel::Guide => (Box::new(Guide::default()), Kind::Passive),
            Panel::Look => (Box::new(crate::look::LookView::default()), Kind::Passive),
            Panel::Shot => (Box::new(Shot::default()), Kind::Active),
        }
    }

    fn panel(&self, panel: Panel) -> Option<usize> { self.slots.iter().position(|s| s.role == Role::Panel(panel)) }

    fn show(&mut self, panel: Panel, at: At) -> Result<()> {
        let Some(screen) = self.cx.screens.get(at.screen).map(|s| s.info.clone()) else { return Ok(()) };
        // One large panel at a time; menus and previews come on top of what is there.
        if !matches!(panel, Panel::Menu | Panel::Preview | Panel::Guide) {
            for p in self.cx.open.clone() { if p != panel { self.hide(p); } }
        }
        let _s = step(" show");
        let new = self.panel(panel).is_none();
        if new {
            let (view, kind) = Self::view_of(panel);
            let window = Window::new(&self.cx.gpu, "ZeiLand", rect(screen.area.x, screen.area.y, 16.0, 16.0), screen.scale, kind, true)?;
            window.hide_from_capture(true);
            let feel = if panel == Panel::Overview { Feel::new(0.36, 1.0) } else if panel == Panel::Shot { Feel::new(0.14, 1.0) } else { Feel::new(0.24, 0.9) };
            let open = Spring { feel, ..Spring::at(0.0) };
            self.slots.push(Slot { role: Role::Panel(panel), window, view, screen: at.screen, open, strip: None, again: None, closed: None, calm: Calm::default(), ground: None });
        }
        let i = self.panel(panel).unwrap();
        let slot = &mut self.slots[i];
        if !slot.window.visible || slot.screen != at.screen { slot.ground = None; if self.pictured.is_none() { slot.window.hide_from_capture(true); } }
        slot.screen = at.screen;
        slot.window.scale = screen.scale;
        let area = slot.view.area(&mut self.cx, &screen, at);
        if area.is_empty() { return Ok(()); }
        slot.window.place(area);
        slot.open.target = 1.0;
        slot.closed = None;
        slot.window.dirty = true;
        if !self.cx.open.insert(panel) { return Ok(()); }
        slot.view.opened(&mut self.cx);
        if slot.open.value < 0.02 { slot.window.ui.reset_motion(); }
        slot.window.show();
        if matches!(Self::kind(panel), Kind::Active) {
            let front = unsafe { GetForegroundWindow().0 as isize };
            if !self.slots.iter().any(|s| s.window.hwnd == front) { self.cx.before = front; }
            self.slots[i].window.take_focus();
        }
        // The dock, the bar and the island stay in reach over it.
        if panel == Panel::Overview && !host::on_stage() { for s in &self.slots { if s.window.visible && matches!(s.role, Role::Dock | Role::Bar | Role::Island | Role::Corner(_)) { s.window.to_top(); } } }
        self.redraw();
        Ok(())
    }

    fn kind(panel: Panel) -> Kind { if matches!(panel, Panel::Preview | Panel::Switcher | Panel::Guide | Panel::Look) { Kind::Passive } else { Kind::Active } }

    fn hide(&mut self, panel: Panel) {
        if !self.cx.open.remove(&panel) { return; }
        if panel == Panel::Look { keys::looking(false); self.cx.look.stamp += 1; }
        // A key it was still waiting for belongs to whatever comes next.
        if panel == Panel::Settings { keys::record(false); }
        if panel == Panel::Preview { self.cx.preview = None; self.cx.preview_held = false; }
        if panel == Panel::Shot { self.cx.shot = None; if let Some(i) = self.panel(panel) { self.slots[i].open.jump(0.0); } }
        let Some(i) = self.panel(panel) else { return };
        self.slots[i].open.target = 0.0;
        self.slots[i].window.dirty = true;
        // The keyboard goes back to where it was, unless the user already went somewhere else.
        if Self::kind(panel) == Kind::Active {
            let front = unsafe { GetForegroundWindow().0 as isize };
            if self.slots[i].window.hwnd == front {
                let next = self.slots.iter().find(|s| matches!(s.role, Role::Panel(p) if self.cx.open.contains(&p) && Self::kind(p) == Kind::Active)).map_or(self.cx.before, |s| s.window.hwnd);
                unsafe { let _ = SetForegroundWindow(windows::Win32::Foundation::HWND(next as _)); }
            }
        }
        self.redraw();
    }

    fn redraw(&mut self) { for s in &mut self.slots { s.window.dirty = true; } }

    // ---- The loop ----

    fn run_loop(&mut self) {
        while host::pump() && !self.quit {
            if let Some(s) = &mut self.script {
                let windows: Vec<_> = self.slots.iter().filter(|s| s.window.visible && s.role != Role::Tip).map(|s| (s.window.hwnd, s.window.area, s.window.touched())).collect();
                if s.step(&windows) { break; }
            }
            { let _s = step("input"); while let Some(raw) = host::next() { self.raw(raw); } }
            { let _s = step("news"); while let Some(e) = self.mail.take() { self.event(e); } }
            { let _s = step("windows"); for (event, h) in wins::events() { self.window_event(event, h); } self.tick(); }
            if self.end_at.is_some_and(|t| t <= Instant::now()) { if std::env::args().any(|a| a == "--lose") { self.renew(); } break; }
            if self.end_on_input.as_ref().is_some_and(|(i, t)| i.since_input() + Duration::from_millis(300) < t.elapsed()) { break; }

            let moving = { let _s = step("draw"); self.draw() } | self.carry();
            for (area, file) in self.script.as_mut().map(|s| std::mem::take(&mut s.shots)).unwrap_or_default() { self.shoot(area, &file); }
            for name in self.script.as_mut().map(|s| std::mem::take(&mut s.opens)).unwrap_or_default() { self.open_by_name(&name); }
            { let _s = step("actions"); for a in std::mem::take(&mut self.cx.actions) { self.act(a); } self.tip(); }
            if TRACE.load(std::sync::atomic::Ordering::Relaxed) { self.count_rounds(); }
            if moving && self.cared.elapsed().as_millis() < 500 { host::wait_for_picture(); continue; }
            self.cared = Instant::now();
            // A card under a window that hides it is drawn when that goes: until then there is nothing to do for it.
            let waits = |s: &Slot| matches!(s.role, Role::Card(_)) && self.cx.screens.get(s.screen).is_some_and(|x| x.hidden);
            if !moving && self.slots.iter().any(|s| s.window.visible && s.window.dirty && !waits(s)) || !self.cx.actions.is_empty() { continue; }
            let again = self.slots.iter().filter(|s| s.window.visible).flat_map(|s| [s.again, s.calm.late]).flatten().min();
            let _s = step("waiting for nothing");
            let (ends, rings, aod) = (self.cx.services.tick(), crate::services::watch_timer(&mut self.cx), self.watch_aod());
            if !self.cx.trying && !self.noted && self.started.elapsed().as_secs() >= 60 { self.noted = true; start::runs_well(&self.data); }
            // Once is enough: it would come with every change.
            if zei_core::unkept() && !std::mem::replace(&mut self.warned, true) {
                start::jot("a file could not be written");
                self.cx.island.tell(island::Notice::long("file", island::Face::Glyph(zei_gfx::icon::WARNING_CIRCLE, crate::widgets::ORANGE), crate::tr("Değişiklikler kaydedilemedi", "Changes could not be saved")).sub(crate::tr("Disk dolu ya da ZeiLand klasörü korumalı olabilir", "The disk may be full, or ZeiLand's folder protected")).seconds(10.0));
            }
            let kept = crate::keep::tick(&mut self.cx);
            let planned = crate::services::watch_plan(&mut self.cx).into_iter().chain(crate::walls::tick(&mut self.cx)).chain(crate::usage::tick(&mut self.cx)).chain(crate::usage::rest(&mut self.cx)).min();
            let scenes = crate::scenes::tick(&mut self.cx);
            let (asks, bells) = if host::on_stage() { (None, None) } else { (self.cx.agenda.tick(), agenda::ring(&mut self.cx)) };
            if std::mem::take(&mut self.cx.show_welcome) { let at = self.cx.middle_of(0); self.act(Action::Show(Panel::Welcome, at)); }
            let look = self.end_on_input.as_ref().map(|_| Instant::now() + Duration::from_millis(200));
            let corner = self.corner.map(|c| c.1 + CORNER);
            let closed = self.slots.iter().filter_map(|s| s.closed).min();
            let next = [look, self.ask_at, self.haul.as_ref().map(|h| h.next), self.film.map(|f| f.0), self.stand_at, self.look_at, self.shooting.as_ref().map(|s| s.start.max(Instant::now()) + Duration::from_millis(if s.capture.is_some() { 8 } else { 50 })), self.keys_at, self.held.map(|t| t + HELD), corner, closed, self.pictured.map(|t| t.max(Instant::now()) + Duration::from_millis(500)), self.refresh_at, self.strips_at.filter(|_| self.forgotten > 0), self.save_at, self.rebuild_at, self.end_at, again, ends, rings, scenes, kept, planned, asks, bells, aod, self.cx.again, self.script.as_ref().map(|s| s.next),
                self.seeing.values().map(|s| s.last_used + Duration::from_millis(1500)).min()].into_iter().flatten().min();
            drop(_s);
            if moving { host::wait_for_picture(); continue; }
            // Heard while something else was being done: nothing would wake us for it.
            if wins::heard() { continue; }
            // While something fills the screen the pointer is looked for now and then, and nothing else is done for that.
            loop {
                let woken = self.mail.sleep([next, self.edges_at].into_iter().flatten().min());
                if woken || next.is_some_and(|t| t <= Instant::now()) || !self.far_from_edges() { break; }
            }
        }
    }

    /// For the stage: opens what a key or another program would.
    /// With `--trace`: how often the loop went round in the last second, and what was drawn in it.
    fn count_rounds(&mut self) {
        thread_local!(static N: std::cell::Cell<(u32, Option<Instant>)> = const { std::cell::Cell::new((0, None)) });
        let (n, since) = N.get();
        let since = since.unwrap_or_else(Instant::now);
        if since.elapsed().as_millis() < 1000 { return N.set((n + 1, Some(since))); }
        let mut drawn: Vec<(Role, u32)> = vec![];
        for r in self.drawn.drain(..) { match drawn.iter_mut().find(|d| d.0 == r) { Some(d) => d.1 += 1, None => drawn.push((r, 1)) } }
        eprintln!("{n:>5} rounds in a second; drawn: {drawn:?}; only the ground: {}", std::mem::take(&mut self.regrounded));
        N.set((0, None));
    }

    fn open_by_name(&mut self, name: &str) {
        let at = self.cx.middle_of(0);
        match name {
            "settings" => self.act(Action::Show(Panel::Settings, at)), "clipboard" => self.act(Action::Show(Panel::Clipboard, at)), "launcher" => self.act(Action::Show(Panel::Launcher, at)), "centre" => self.act(Action::Show(Panel::Centre, at)),
            // A place offered at a point of the screen, as if a window were dragged there; "place:-" ends it.
            p if p.starts_with("look:") => self.cx.look_into(Some(p[5..].replace('/', "\\").into())),
            p if p.starts_with("place:") => {
                let n: Vec<f32> = p[6..].split(',').filter_map(|n| n.parse().ok()).collect();
                let work = self.cx.screens[0].info.work;
                self.offer(n.get(1).and_then(|y| zei_shell::drag::zone(work, vec2(n[0], *y), n.len() > 2)));
            }
            "switcher" => { self.cx.switch = Switch::begin(&self.cx); self.act(Action::Show(Panel::Switcher, at)); }
            g if g.ends_with(".gif") => { self.cx.settings.gif_path = Some(g.to_owned()); self.redraw(); }
            "said" => { crate::said::heard(&mut self.cx, crate::said::Said { title: crate::tr("Claude bitirdi · Dükkân", "Claude is done · Shop").into(), text: crate::tr("Bütün testler geçti, sayfa hazır.", "All tests pass, the page is ready.").into(), kind: "done".into(), through: vec![] }); self.redraw(); }
            // Something fills the screen, and does so no longer.
            "spent" => { self.cx.services.plans = crate::plans::pretend_spent(); self.redraw(); }
            "one-plan" => { self.cx.services.plans = crate::plans::pretend_one(); self.redraw(); }
            // "beside:limits": a widget next to the notifications.
            b if b.starts_with("beside:") => { if let Some(k) = crate::cards::BESIDE.iter().find(|k| format!("{k:?}").to_lowercase().starts_with(&b[7..])) { crate::cards::put_beside(&mut self.cx.settings, *k, true); } self.redraw(); }
            "full" => { self.filled = vec![self.cx.screens[0].info.handle]; self.make_way(false); }
            "unfull" => { self.filled.clear(); self.make_way(false); }
            "win" => { keys::pretend(Key::Start); self.keys_pressed(); }
            "overview" | "guide" | "app-windows" | "screenshot" | "read-text" | "colour" | "control" | "work" | "game" | "evening" => { crate::services::command(&mut self.cx, name); self.redraw(); }
            // A file dragged over what is under the pointer, and let go of there.
            b if b.starts_with("bring:") => {
                let p = host::pointer();
                let over = self.slots.iter().find(|s| matches!(s.role, Role::Dock | Role::Bar | Role::Island) && s.window.holds(p)).map(|s| (s.window.hwnd, vec2(p.x - s.window.area.x, p.y - s.window.area.y)));
                self.haul = Some(Haul { from: 0, files: vec![b[6..].replace('/', "\\").into()], next: Instant::now() + UNUSED, over, gone: None });
                self.show_haul(over);
            }
            "let-go" => if let Some(h) = &mut self.haul { (h.gone, h.next) = (Some(Instant::now()), Instant::now()); },
            "film" | "film:whole" => self.film = Some((Instant::now(), name != "film")),
            "report" => eprintln!("{}", start::report(&self.cx)),
            "shelf" => { for f in [r"C:\Windows\win.ini", r"C:\Windows\notepad.exe", r"C:\Zeigarn\tools\samples\look-test\Manzara.jpg"] { self.cx.settings.shelf.push(f.into()); } self.redraw(); }
            "code" => { crate::shelf::code(&mut self.cx, "https://github.com/zeigarn/ZeiLand"); self.redraw(); }
            c if c.starts_with("copied:") => { let item = zei_content::Item::made_up(99, std::time::SystemTime::now(), "", false, zei_content::Kind::Text { text: c[7..].into(), styled: false }); crate::shelf::copied(&mut self.cx, &item); self.redraw(); }
            // One value of the settings: "set:Accent=Picture", "set:BarSpeed=true".
            c if c.starts_with("set:") => if let Some((k, v)) = c[4..].split_once('=') && let Ok(zei_core::Value::Object(mut all)) = self.cx.settings.text().parse() {
                all.insert(k.into(), v.parse().unwrap_or_else(|_| v.into()));
                let old = std::mem::replace(&mut self.cx.settings, zei_core::Settings::parse(&zei_core::Value::Object(all).to_string()));
                self.cx.changed(&old);
                self.redraw();
            }
            c if c.starts_with("do:") => { crate::services::command(&mut self.cx, &c[3..]); self.redraw(); }
            // The program whose window is the drawer, by a part of its id.
            d if d.starts_with("drawer:") => self.cx.settings.drawer = self.cx.windows.list.iter().find(|w| w.app.to_lowercase().contains(&d[7..])).map(|w| w.app.clone()),
            "list" => for w in &self.cx.windows.list { println!("{} | {} | {}", w.hwnd, w.app, w.title); },
            "last" => { crate::keep::pretend_last_time(&mut self.cx); self.redraw(); }
            c if c.starts_with("card:") => {
                let (name, large) = c[5..].split_once(':').unwrap_or((&c[5..], ""));
                if let Some(k) = crate::cards::KINDS.iter().find(|k| k.4.to_lowercase().starts_with(name)) { crate::cards::add(&mut self.cx, k.0); }
                let size = match large { "small" => Some(settings::CardSize::Small), "wide" => Some(settings::CardSize::Wide), "large" => Some(settings::CardSize::Large), _ => None };
                if let (Some(s), Some(n)) = (size, self.cx.settings.cards.last().map(|c| c.id)) { crate::cards::resize(&mut self.cx, n, s); }
            }
            "cards" => crate::settings_ui::open_at(&mut self.cx, crate::settings_ui::Page::Cards),
            "usage" => crate::settings_ui::open_at(&mut self.cx, crate::settings_ui::Page::Usage),
            "limits" => { self.cx.control_page = crate::control::Page::Limits; let at = self.cx.corner_of(0); self.act(Action::Toggle(Panel::Control, at)); }
            "windows" => crate::settings_ui::open_at(&mut self.cx, crate::settings_ui::Page::Windows),
            "day" => crate::settings_ui::open_at(&mut self.cx, crate::settings_ui::Page::Day), "keys" => crate::settings_ui::open_at(&mut self.cx, crate::settings_ui::Page::Keys), "scenes" => crate::settings_ui::open_at(&mut self.cx, crate::settings_ui::Page::Scenes),
            "aod" => self.cx.show_aod = true, "welcome" => self.cx.show_welcome = true, "light" => { self.cx.dark = false; self.redraw(); }
            // The overview with one program's windows only: for tests on the real screen.
            p if p.starts_with("all:") => if let Some(w) = self.cx.windows.list.iter().find(|w| w.app.to_lowercase().contains(&p[4..])) {
                self.cx.overview_app = Some(w.app.clone());
                self.act(Action::Show(Panel::Overview, at));
            },
            // The windows of a program, by a part of its id, over the middle of the dock.
            p if p.starts_with("peek:") => if let Some(app) = self.cx.windows.list.iter().find(|w| w.app.to_lowercase().contains(&p[5..])).map(|w| w.app.clone()) {
                let i = &self.cx.screens[0].info; let at = At { screen: 0, x: i.area.cx(), y: i.work.bottom() - 90.0 * i.scale };
                self.cx.preview = Some((app, at)); self.act(Action::Show(Panel::Preview, at));
            },
            other => { crate::script::pretend_notice(&mut self.cx, other); self.redraw(); }
        }
    }

    fn tick(&mut self) {
        let now = Instant::now();
        let busy = self.full.is_some() || !self.cx.open.is_empty() || self.cx.island.open || self.cx.island.notice.is_some() || self.cx.services.timer.is_some();
        self.busy.store(busy, std::sync::atomic::Ordering::Relaxed);
        if self.ask_at.is_some_and(|t| t <= now) { self.look_for_games(); }
        if self.refresh_at.is_some_and(|t| t <= now) {
            self.refresh_at = None;
            if !host::on_stage() {
                let changed = { let _s = step(" list of windows"); self.cx.windows.refresh(&self.cx.apps) };
                let _s = step(" looking around");
                self.look_around();
                crate::keep::seen(&mut self.cx);
                if changed { self.redraw(); }
            }
        }
        self.watch_edges(now);
        self.watch_haul(now);
        self.mind_strips(now);
        if self.keys_at.is_some_and(|t| t <= now) { self.keys_pressed(); }
        if self.look_at.is_some_and(|t| t <= now) { self.look_at = None; if self.cx.open.contains(&Panel::Look) { self.cx.look_into(None); } }
        if self.held.is_some_and(|t| t.elapsed() >= HELD) {
            self.held = None;
            if self.cx.settings.hold_win && self.full.is_none() && (keys::win_down() || host::on_stage()) && !self.cx.open.contains(&Panel::Guide) { keys::use_up(); let at = self.cx.middle_of(self.cx.screen_in_use()); self.act(Action::Show(Panel::Guide, at)); }
        }
        self.expose();
        if let Some((c, t)) = self.corner && t.elapsed() >= CORNER {
            self.corner = None;
            let what = self.cx.settings.corners.get(c).cloned().unwrap_or_default();
            // Something being dragged is on its way elsewhere.
            if self.full.is_none() && !host::pressed() { crate::services::command(&mut self.cx, &what); }
        }
        // Big sheets that nobody has opened for a while give their memory back; the search stays, it has to be quick.
        self.slots.retain(|s| s.closed.is_none_or(|t| t > now));
        if self.pictured.is_some_and(|t| t.elapsed().as_millis() > 1200) && !wins::picks_on_screen(unsafe { GetForegroundWindow() }) {
            self.pictured = None;
            for s in &self.slots { if matches!(s.role, Role::Panel(_) | Role::Tip) && !self.cx.settings.show_in_recordings { s.window.hide_from_capture(true); } }
            self.redraw();
        }
        if self.cx.again.is_some_and(|t| t <= now) { self.cx.again = None; self.redraw(); }
        for s in &mut self.slots {
            if s.again.is_some_and(|t| t <= now) { s.again = None; s.window.dirty = true; }
            if s.calm.late.is_some_and(|t| t <= now) { (s.calm.late, s.calm.looked) = (None, true); s.calm.ground = true; }
        }
        if let Some((t, whole)) = self.film && t <= now {
            self.film = Some((now + Duration::from_millis(16), whole));
            for s in self.slots.iter_mut().filter(|s| s.window.visible && s.window.surface.keep) { if whole { s.window.dirty = true } else { s.calm.ground = true } }
        }
        if self.stand_at.is_some_and(|t| t <= now) {
            self.stand_at = None;
            if self.cx.settings.shell && self.taken.is_none() { self.take_over(); if self.taken.is_some() { self.rebuild_at = Some(now); } }
        }
        if self.rebuild_at.is_some_and(|t| t <= now) { self.rebuild_at = None; let _s = step(" rebuild"); self.stand(); self.screens_anew(); }
        if self.save_at.is_some_and(|t| t <= now) { self.save_at = None; self.cx.settings.save_later(&self.settings_file); }
        self.seeing.retain(|_, s| s.last_used.elapsed().as_millis() < 1500);
        let _s = step(" tray");
        if let Some(t) = &self.tray {
            if t.set_place(self.cx.tray_place) && TRACE.load(std::sync::atomic::Ordering::Relaxed) { eprintln!("icons at {:?}", self.cx.tray_place); }
            if self.in_front.elapsed().as_millis() > 1000 { self.in_front = Instant::now(); t.stay_in_front(); }
        }
        if let Some(icons) = self.tray.as_ref().and_then(|t| t.take()) { self.cx.tray = icons; self.redraw(); }
    }

    /// A game counts from when it fills the screen until it ends, also while the user looks at something else.
    fn see_game(&mut self, full: bool) {
        let pid = zei_shell::util::window_process(unsafe { GetForegroundWindow() });
        let new = match &self.cx.scenes.game {
            Some((id, path)) if *id == pid || zei_shell::util::process_path(*id).as_ref() == Some(path) => return,
            _ if full => zei_shell::util::process_path(pid).filter(|p| zei_machine::games::is_game(p)).map(|p| (pid, p)),
            _ => None,
        };
        if new != self.cx.scenes.game { self.cx.scenes.game = new; crate::scenes::look(&mut self.cx, true); }
    }

    /// What the windows on screen mean for us: is something full-screen, does something lie over the dock.
    fn look_around(&mut self) {
        // A sheet of ours over it changes nothing: what fills the screen does so still.
        let front = wins::full_screen().or_else(|| wins::still_full(self.by));
        self.by = front.map_or(0, |f| f.1);
        let full = front.map(|f| f.0);
        // Windows does not say when such a window comes to the front at last (a game that was not let there when it started).
        if full.is_none() && wins::covered() { self.refresh_at.get_or_insert(Instant::now() + Duration::from_millis(400)); }
        self.see_game(full.is_some());
        let mut filled = if self.cx.screens.len() > 1 { wins::filled_elsewhere() } else { vec![] };
        filled.extend(full);
        if full != self.full || filled != self.filled {
            if TRACE.load(std::sync::atomic::Ordering::Relaxed) { eprintln!("full: {full:?}, filled: {filled:?}, by {}", self.by); }
            (self.full, self.filled) = (full, filled);
            self.cx.full = full.is_some();
            let game = full.is_some() && self.gaming();
            self.calm = full.is_some() && !game && (self.film() || self.pages());
            self.set_keys();
            if full.is_some() { for p in self.cx.open.clone() { self.hide(p); } }
            self.make_way(game);
            if full.is_some() { self.seeing.clear(); self.cx.gpu.trim(); crate::services::hush(&mut self.cx); }
        }
        self.look_for_games();
        let size = self.cx.settings.dock_size;
        for (i, s) in self.cx.screens.iter_mut().enumerate() {
            let Some(dock) = self.slots.iter().find(|x| x.role == Role::Dock && x.screen == i) else { continue };
            let a = dock.window.area;
            let bed = rect(a.x + a.w * 0.2, a.bottom() - size * 1.34 * s.info.scale, a.w * 0.6, size * 1.2 * s.info.scale);
            let covered = dock.window.visible && self.cx.windows.list.iter().any(|w| !w.minimized && w.screen == s.info.handle && wins::seen_rect(w.hwnd).intersects(&bed));
            if covered != s.covered { s.covered = covered; }
        }
        self.lift_cards();
        if self.slots.iter().any(|s| matches!(s.role, Role::Card(_))) {
            for s in &mut self.cx.screens {
                let hidden = !self.lifted && wins::hides(&self.cx.windows.list, s.info.handle, zei_shell::places::free_area_of(s.info.handle));
                if s.hidden && !hidden { self.cx.again = Some(Instant::now()); }
                s.hidden = hidden;
            }
        }
        // Without a strip of its own at the top the island may make room for the window under it.
        let front = self.cx.windows.active;
        let topped = self.cx.windows.get(front).filter(|w| !w.minimized).and_then(|w| { let r = wins::seen_rect(w.hwnd); self.cx.screens.iter().position(|s| s.info.handle == w.screen && r.y <= s.info.area.y + 8.0 * s.info.scale && r.w > s.info.area.w * 0.5) });
        if std::mem::replace(&mut self.cx.topped, topped) != topped { self.redraw(); }
        // Also one that no taskbar would show: many a game and player fills the screen with such a window.
        let pid = wins::in_front().or_else(|| self.cx.windows.get(self.cx.windows.active).map(|w| w.pid)).unwrap_or(0);
        if pid != 0 && self.moves.as_ref().is_none_or(|m| m.0 != pid) {
            self.moves = Some((pid, wins::watch_moves(pid)));
            // It may have grown over the whole screen before we listened to its moves.
            self.refresh_at.get_or_insert(Instant::now() + Duration::from_millis(250));
        }
    }

    /// Whether a game runs, in front or not, in full screen or in a window; and whether the one in front has a guard.
    fn look_for_games(&mut self) {
        if host::on_stage() { return; }
        for w in &self.cx.windows.list {
            if let Some(p) = &w.program && !self.games.contains_key(p) { self.games.insert(p.clone(), zei_machine::games::is_game(p)); }
        }
        let named = |p: &std::path::Path| p.file_stem().is_some_and(|n| zei_machine::games::guarded(&n.to_string_lossy()));
        let is_game = |p: &PathBuf| self.games.get(p) == Some(&true) || named(p);
        // What fills the screen and is neither page nor film may be a game nobody knows.
        let playing = self.full.is_some() && !self.calm || self.cx.scenes.game.is_some() || self.cx.windows.list.iter().any(|w| w.program.as_ref().is_some_and(is_game));
        let pid = zei_shell::util::window_process(unsafe { GetForegroundWindow() });
        let front = self.cx.scenes.game.as_ref().filter(|g| g.0 == pid).map(|g| &g.1).or_else(|| self.cx.windows.list.iter().find(|w| w.pid == pid).and_then(|w| w.program.as_ref()).filter(|p| is_game(p)));
        let mut again = false;
        let guarded = front.is_some_and(|p| named(p) || {
            // One nobody here has heard of: its guard starts beside it, maybe a little later. Asked for the first minute.
            let (at, times) = self.asked.filter(|a| a.0 == pid).map_or((None, 0), |a| (Some(a.1), a.2));
            let due = at.is_none_or(|t| t.elapsed().as_millis() >= 4900);
            let yes = if due && times < 12 { self.asked = Some((pid, Instant::now(), times + 1)); zei_machine::games::guard_runs() } else { at.is_some() && self.guarded };
            again = !yes && times < 11;
            yes
        });
        // One is there but not in front: Windows may not say when it gets there, so it is looked after.
        let behind = front.is_none() && self.cx.windows.list.iter().any(|w| w.program.as_ref().is_some_and(is_game));
        self.ask_at = (again || behind).then(|| Instant::now() + Duration::from_secs(if behind { 1 } else { 5 }));
        let changed = self.cx.services.beside_a_game(playing, &self.cx.settings) | (guarded != self.guarded);
        if std::mem::replace(&mut self.guarded, guarded) != guarded { self.set_keys(); }
        // A window the pointer goes through is what cheats draw with: none of ours is left beside a game, not even unseen.
        if changed { self.cx.tip = None; self.slots.retain(|s| !matches!(s.role, Role::Tip | Role::Offer)); }
        if changed && TRACE.load(std::sync::atomic::Ordering::Relaxed) { eprintln!("a game runs: {playing}, in front with a guard: {guarded}"); }
    }

    /// What fills the screen is a game: nothing of ours comes up over it.
    fn gaming(&self) -> bool { wins::holds_the_screen() || self.cx.scenes.game.as_ref().is_some_and(|g| g.0 == zei_shell::util::window_process(windows::Win32::Foundation::HWND(self.by as _))) }

    /// The screens something fills are left to it, the others are ours. For a game at once, else bar and dock slide away.
    fn make_way(&mut self, game: bool) {
        let mut any = false;
        for (s, e) in self.cx.screens.iter_mut().zip(&mut self.edges) {
            s.full = self.cx.settings.hide_in_fullscreen && self.filled.contains(&s.info.handle);
            if !s.full || game { (s.bar_out, s.dock_out, *e) = (false, false, Default::default()); }
            any |= s.full;
        }
        self.edges_at = (any && !game).then(Instant::now);
        for s in &mut self.slots {
            let Some(c) = self.cx.screens.get(s.screen) else { continue };
            let away = match s.role { Role::Bar | Role::Island => c.full && !c.bar_out, Role::Dock => c.full && !c.dock_out, Role::Corner(_) | Role::Card(_) => c.full, _ => continue };
            match s.role {
                Role::Corner(_) | Role::Card(_) => if away { s.window.hide() } else { s.window.show() },
                _ if away && game => { s.open.jump(0.0); s.window.hide(); }
                _ => s.slide(!away),
            }
        }
    }

    /// Nothing for `watch_edges` to do now: then it is time again a moment later.
    fn far_from_edges(&mut self) -> bool {
        if self.edges_at.is_none() || self.edges.iter().flatten().any(|e| e.out || e.since.is_some()) { return false; }
        let p = host::pointer();
        if self.cx.screens.iter().any(|c| c.full && c.info.area.contains(p) && (p.y < c.info.area.y + 1.0 || p.y >= c.info.area.bottom() - 1.0)) { return false; }
        self.edges_at = Some(Instant::now() + Duration::from_millis(110));
        true
    }

    /// While something fills a screen: the pointer at its upper edge brings the bar, at its lower edge the dock.
    fn watch_edges(&mut self, now: Instant) {
        if self.edges_at.is_none_or(|t| t > now) { return; }
        let (p, held, open) = (host::pointer(), host::pressed(), !self.cx.open.is_empty());
        let (mut near, mut moved) = (false, false);
        for i in 0..self.cx.screens.len() {
            let c = &self.cx.screens[i];
            if !c.full { continue; }
            let (a, k) = (c.info.area, c.info.scale);
            let here = a.contains(p);
            for side in 0..2 {
                let out = self.edges[i][side].out;
                let deep = if side == 0 { bar::HEIGHT + 12.0 } else { self.cx.settings.dock_size * (1.34 + self.cx.settings.dock_magnify) + 24.0 } * k;
                let from = if side == 0 { p.y - a.y } else { a.bottom() - 1.0 - p.y };
                // Not while something is dragged there, and never when what is there keeps the pointer for itself.
                let touch = !out && here && from < 1.0 && !held && (host::on_stage() || wins::pointer_is_free() && !self.gaming());
                let stay = out && (here && from < deep || held || open || side == 0 && self.cx.island.open);
                near |= touch || out;
                let wait = Duration::from_millis(if out { 420 } else if side == 0 { 90 } else { 200 });
                if self.edges[i][side].feel(touch, stay, wait, now) {
                    let c = &mut self.cx.screens[i];
                    if side == 0 { c.bar_out = !out; } else { c.dock_out = !out; c.covered = true; }
                    moved = true;
                }
            }
        }
        if moved { self.make_way(false); }
        self.edges_at = Some(now + Duration::from_millis(if near { 50 } else { 110 }));
    }

    /// Windows once in a while forgets what we keep free at the edges, and then the bar lies over the windows: looked
    /// after now and then, and asked for again.
    fn mind_strips(&mut self, now: Instant) {
        if self.taken.is_none() { self.strips_at = None; return; }
        if self.strips_at.is_none_or(|t| t > now) { return; }
        let mut kept = true;
        for c in &mut self.cx.screens { c.info.work = zei_shell::places::free_area_of(c.info.handle); }
        for s in &mut self.slots { if let (Some(strip), Some(c)) = (&mut s.strip, self.cx.screens.get(s.screen)) { kept &= strip.keep(c.info.work); } }
        self.forgotten = if kept { 0 } else { self.forgotten + 1 };
        // Asked again and again, and still nothing though it is there: then without Explorer. If that sets it anew later, asking once is enough.
        if !kept && self.forgotten >= if self.own_room { 2 } else { 5 } && taskbar::main_bar().is_some() && let Some(taken) = &self.taken {
            if !std::mem::replace(&mut self.own_room, true) { start::jot(&format!("no room at the edges, made by ourselves; same user as Explorer: {:?}", taskbar::same_user())); }
            for (i, c) in self.cx.screens.iter().enumerate() {
                let free = self.slots.iter().filter(|s| s.screen == i).filter_map(|s| s.strip.as_ref()).fold(c.info.area, |r, s| s.leaves(r));
                taken.make_room(free);
            }
        }
        self.strips_at = Some(now + Duration::from_secs(if kept { 15 } else if self.forgotten < 8 { 1 } else { 60 }));
    }

    /// Draws every window that needs it. True while something moves.
    fn draw(&mut self) -> bool {
        let mut moving = false;
        for i in 0..self.slots.len() {
            let seen = self.cx.settings.show_in_recordings;
            let live = {
                let s = &self.slots[i];
                if !s.window.visible || !s.window.dirty && !s.calm.ground { continue; }
                // Nobody can see it: it is drawn when the window over it goes.
                if matches!(s.role, Role::Card(_)) && self.cx.screens.get(s.screen).is_some_and(|x| x.hidden) { continue; }
                !matches!(s.role, Role::Bar | Role::Island | Role::Aod | Role::Corner(_) | Role::Pin | Role::Offer | Role::Card(_)) && !(seen && matches!(s.role, Role::Dock | Role::Tip)) && s.view.live(&self.cx)
            };
            let screen = self.slots[i].screen;
            let Some(info) = self.cx.screens.get(screen).map(|s| (s.wall.clone(), s.info.clone())) else { continue };
            let (mut behind, info) = info;
            if self.slots[i].role == Role::Panel(Panel::Shot) && let Some(t) = &self.cx.shot { behind = t.backdrop.clone(); }
            if seen {
                // One picture, taken before it is there itself, for as long as it is open: so it may be in every other
                // program's pictures, and costs nothing while something moves behind it.
                if live {
                    if self.slots[i].ground.is_none() {
                        let picture = match self.see(screen) { Some(Some(p)) => p, Some(None) => { moving = true; continue; } None => behind.clone() };
                        self.seeing.remove(&screen);
                        self.slots[i].ground = Some(picture);
                    }
                    if let Some(g) = &self.slots[i].ground { behind = g.clone(); }
                }
                self.slots[i].window.hide_from_capture(false);
            } else if live {
                if self.pictured.is_none() { self.slots[i].window.hide_from_capture(true); }
                self.slots[i].ground = None;
                match self.see(screen) {
                    Some(Some(picture)) => behind = picture,
                    // The first picture is on its way; opening a moment later beats a jump in the glass.
                    Some(None) => { moving = true; continue; }
                    None => {}
                }
            } else if self.slots[i].role == Role::Dock { self.slots[i].window.hide_from_capture(false); }

            let s = &mut self.slots[i];
            let ground = std::mem::take(&mut s.calm.ground);
            // Nothing on the glass has changed: the same picture again over the new ground, a small part of the work.
            if ground && live && !s.window.dirty {
                let _s = step(" ground");
                let (w, at) = (&mut s.window, info.area);
                if let Ok(true) = w.surface.again(&behind, (w.area.x - at.x, w.area.y - at.y)) {
                    s.calm.drew = Some(Instant::now());
                    if TRACE.load(std::sync::atomic::Ordering::Relaxed) { self.regrounded += 1; }
                    continue;
                }
            }
            s.window.dirty = false;
            s.window.surface.keep = live && !seen;
            if TRACE.load(std::sync::atomic::Ordering::Relaxed) { self.drawn.push(s.role); }
            let dt = host::frame_time(&mut s.window.last, info.hz) * self.cx.settings.speed;
            if !self.cx.settings.animations { s.open.snap(); }
            let opening = s.open.step(dt);
            if s.open.target == 0.0 && s.open.value < 0.015 {
                s.open.jump(0.0);
                s.window.hide();
                s.ground = None;
                // Live pictures of windows cost something as long as they exist.
                s.closed = match s.role { Role::Panel(Panel::Overview | Panel::Switcher | Panel::Shot | Panel::Look) => Some(Instant::now()), Role::Panel(p) if p != Panel::Launcher => Some(Instant::now() + UNUSED), _ => None };
                continue;
            }
            let kept = self.cx.again.take();
            let _s = step(match s.role { Role::Dock => " dock", Role::Bar => " bar", Role::Island => " island", Role::Tip => " tip", Role::Aod => " aod", Role::Corner(_) => " corner", Role::Pin => " pin", Role::Offer => " offer", Role::Card(_) => " card", Role::Panel(_) => " panel" });
            let (region, again) = Self::paint(&mut self.cx, s, None, &behind, info.area, dt);
            s.again = std::mem::replace(&mut self.cx.again, kept);
            let scale = s.window.scale;
            s.window.take_only(self.cx.touch.take().map(|r| r.times(scale)));
            let w = &mut s.window;
            w.set_region(region.map(|r| r.times(scale)));
            s.calm.glass = region.map(|r| r.times(scale).offset(w.area.x, w.area.y));
            s.calm.drew = Some(Instant::now());
            if again || opening { w.dirty = true; moving = true; s.calm.looked = false; } else { w.last = None; }
        }
        for (screen, seeing) in &mut self.seeing {
            let Some(at) = self.cx.screens.get(*screen).map(|s| s.info.area) else { continue };
            let places: Vec<Rect> = self.slots.iter().filter(|s| s.screen == *screen && s.window.visible && s.window.surface.keep)
                .map(|s| s.calm.around(s.window.area, s.window.scale).offset(-at.x, -at.y)).collect();
            if places != seeing.watched { seeing.capture.watch(places.clone()); seeing.watched = places; }
        }
        moving
    }

    /// One frame of one view, into its window or into another surface (for a picture of it).
    fn paint(cx: &mut Cx, s: &mut Slot, other: Option<&mut Surface>, behind: &Backdrop, screen: Rect, dt: f32) -> (Option<Rect>, bool) {
        let (scale, area, hwnd, dark, still) = (s.window.scale, s.window.area, s.window.hwnd, cx.dark, !cx.settings.animations);
        let room = Room { w: area.w / scale, h: area.h / scale, screen: s.screen, area, scale, open: s.open.value, hwnd };
        let (mut again, mut region) = (false, None);
        cx.drawing = (s.screen, area);
        // Words that another view has put there are none of ours, however new they are.
        let old = cx.tip.is_some() && cx.tip_from == hwnd && s.role != Role::Tip;
        cx.tip_new = false;
        let (view, state) = (&mut s.view, &mut s.window.ui);
        let surface = other.unwrap_or(&mut s.window.surface);
        state.listen = crate::speak::listening();
        let drawn = surface.frame(scale, Some(behind), (area.x - screen.x, area.y - screen.y), |p| {
            let mut ui = Ui::new(p, state, dt, dark, still);
            ui.fade(room.open);
            region = view.draw(&mut ui, cx, room);
            again = ui.finish();
        });
        let ui = &mut s.window.ui;
        if ui.listen {
            let (places, focus) = (std::mem::take(&mut ui.spoken), ui.focused());
            crate::speak::publish(hwnd, places.into_iter().map(|p| crate::speak::Place { r: p.r.offset(area.x, area.y), ..p }).collect(), focus);
        }
        match drawn {
            Ok(()) => s.calm.failed = 0,
            Err(e) => {
                s.calm.failed += 1;
                UNDRAWN.store(true, std::sync::atomic::Ordering::Relaxed);
                if s.calm.failed == 1 || s.calm.failed == HOPELESS { start::jot(&format!("frame of {:?}: {e}", s.role)); }
                if cx.gpu.is_lost() { cx.act(Action::Renew); } else if s.calm.failed == HOPELESS { cx.act(Action::Soften); } else { cx.redraw_in(250); }
            }
        }
        // What it explained is no longer under the pointer.
        if std::mem::take(&mut cx.tip_new) { cx.tip_from = hwnd; } else if old { cx.tip = None; }
        (region, again)
    }

    /// A picture of our windows over the wallpaper, with nothing of what is really open.
    fn shoot(&mut self, area: Rect, file: &str) {
        let Some((wall, screen)) = self.cx.screens.first().map(|x| (x.wall.clone(), x.info.area)) else { return };
        let Ok(mut picture) = wall.pixels() else { return };
        for s in &mut self.slots {
            if !s.window.visible { continue; }
            let Ok(mut surface) = Surface::offscreen(&self.cx.gpu, s.window.area.w as u32, s.window.area.h as u32) else { continue };
            Self::paint(&mut self.cx, s, Some(&mut surface), &wall, screen, 0.001);
            if let Ok(px) = surface.pixels() { crate::script::lay(&mut picture, &px, s.window.area); }
        }
        crate::script::save(&picture, area, file);
    }

    // ---- A picture of the screen to choose from ----

    fn shoot_screen(&mut self, what: For) {
        if self.cx.open.contains(&Panel::Shot) { return self.hide(Panel::Shot); }
        if self.shooting.is_some() || self.full.is_some() && wins::holds_the_screen() { return; }
        let p = host::pointer();
        let screen = if host::on_stage() { 0 } else { self.cx.screens.iter().position(|s| s.info.area.contains(p)).unwrap_or(0) };
        // Our own windows are left out of pictures for the sake of the glass; this one is for the user.
        for s in &self.slots { s.window.hide_from_capture(false); }
        self.pictured = Some(Instant::now());
        self.shooting = Some(Shooting { what, screen, start: Instant::now(), capture: None });
    }

    /// Takes the picture as soon as there is one, and opens it.
    fn expose(&mut self) {
        let Some(s) = &mut self.shooting else { return };
        let Some(info) = self.cx.screens.get(s.screen).map(|x| x.info.clone()) else { self.shooting = None; return };
        if host::on_stage() {
            let wall = self.cx.screens[s.screen].wall.clone();
            return self.exposed(wall, vec![rect(300.0, 300.0, 900.0, 600.0), rect(900.0, 500.0, 1100.0, 700.0)]);
        }
        // Two pictures of the compositor later they can be seen.
        if s.capture.is_none() && s.start.elapsed().as_millis() >= 40 {
            let post = self.mail.post();
            let picture = Backdrop::new(&self.cx.gpu, info.area.w as u32, info.area.h as u32);
            let capture = ScreenCapture::start(&self.cx.gpu, info.handle, move || post(Event::Seen));
            match (picture, capture) { (Ok(p), Ok(c)) => s.capture = Some((c, Rc::new(p))), _ => { self.shooting = None; return } }
        }
        if let Some((c, p)) = &s.capture && c.update(p) {
            let windows = wins::seen().into_iter().map(|r| r.offset(-info.area.x, -info.area.y)).filter(|r| r.intersects(&rect(0.0, 0.0, info.area.w, info.area.h))).collect();
            let p = p.clone();
            return self.exposed(p, windows);
        }
        if self.shooting.as_ref().is_some_and(|s| s.start.elapsed().as_secs() >= 2) { self.shooting = None; }
    }

    fn exposed(&mut self, backdrop: Rc<Backdrop>, windows: Vec<Rect>) {
        let Some(s) = self.shooting.take() else { return };
        let Ok(mut px) = backdrop.pixels() else { return };
        for p in px.data.as_chunks_mut::<4>().0 { p[3] = 255; }
        let Ok(image) = self.cx.gpu.image(&px) else { return };
        self.cx.shot = Some(Rc::new(Taken { px, image, backdrop, screen: s.screen, what: s.what, windows }));
        let at = self.cx.middle_of(s.screen);
        let _ = self.show(Panel::Shot, at);
    }

    /// The live picture of a screen: Some(None) while the first one is awaited, None when there is none to be had.
    fn see(&mut self, screen: usize) -> Option<Option<Rc<Backdrop>>> {
        if host::on_stage() { return None; }
        if !self.seeing.contains_key(&screen) {
            let info = &self.cx.screens.get(screen)?.info;
            // Where Windows gives no picture of the screen, or only with a frame around it (Windows 10), there is none; not
            // asked for again with every frame.
            if self.blind.get(&screen).is_some_and(|t| t.elapsed().as_secs() < 60) { return None; }
            let post = self.mail.post();
            let made = ScreenCapture::start(&self.cx.gpu, info.handle, move || post(Event::Seen)).ok().filter(|c| !c.framed)
                .and_then(|c| Some((c, Rc::new(Backdrop::new(&self.cx.gpu, info.area.w as u32, info.area.h as u32).ok()?))));
            let Some((capture, picture)) = made else { self.blind.insert(screen, Instant::now()); return None };
            self.seeing.insert(screen, Seeing { capture, picture, ready: false, since: Instant::now(), last_used: Instant::now(), watched: vec![] });
        }
        let s = self.seeing.get_mut(&screen)?;
        s.last_used = Instant::now();
        // While we may be seen, the glass keeps what it had: it would see itself.
        if (self.pictured.is_none() || !s.ready) && s.capture.update(&s.picture) { s.ready = true; }
        if s.ready { Some(Some(s.picture.clone())) } else if s.since.elapsed().as_millis() < 120 { Some(None) } else { None }
    }

    /// Shows or hides the words under the pointer.
    fn tip(&mut self) {
        let due = self.cx.tip.as_ref().is_some_and(|t| t.2.elapsed().as_millis() >= 500) && self.cx.open.iter().all(|p| *p != Panel::Menu);
        let at = self.slots.iter().position(|s| s.role == Role::Tip);
        if !due { if let Some(i) = at { self.slots[i].window.hide(); } return; }
        let screen = self.cx.tip.as_ref().map_or(0, |t| t.1.screen);
        if self.guarded { return; }
        let Some(area) = Tip::area(&self.cx, screen) else { return };
        let i = match at {
            Some(i) => i,
            None => {
                let Ok(window) = Window::new(&self.cx.gpu, "ZeiLand Tip", area, self.cx.screens[screen].info.scale, Kind::Ghost, true) else { return };
                window.hide_from_capture(true);
                self.slots.push(Slot { role: Role::Tip, window, view: Box::new(Tip), screen, open: Spring::at(1.0), strip: None, again: None, closed: None, calm: Calm::default(), ground: None });
                self.slots.len() - 1
            }
        };
        let w = &mut self.slots[i].window;
        if w.area != area { w.place(area); w.dirty = true; }
        w.show();
    }

    /// True while a window is being carried.
    fn carry(&mut self) -> bool {
        let Some(c) = &mut self.carried else { return false };
        let (at, held, escape) = zei_shell::drag::pointer_now();
        let zone = c.go(at);
        if let Some(z) = zone { self.offer(z); }
        if held && !escape { return true; }
        let Some(c) = self.carried.take() else { return false };
        let window = c.window();
        if escape { c.back(); } else { c.end(); }
        self.offer(None);
        self.dragged = 0;
        wins::activate(window);
        false
    }

    /// Shows where a dragged window would go; its sheet lies right under that window.
    fn offer(&mut self, zone: Option<zei_shell::drag::Zone>) {
        self.cx.offered = zone.map(|z| z.area);
        let at = self.slots.iter().position(|s| s.role == Role::Offer);
        if let Some(area) = self.cx.offered {
            let Some(screen) = self.cx.screens.iter().position(|s| s.info.area.contains(area.center())) else { return };
            let (work, scale) = (self.cx.screens[screen].info.area, self.cx.screens[screen].info.scale);
            let i = match at.filter(|i| self.slots[*i].screen == screen) {
                Some(i) => i,
                None => {
                    self.slots.retain(|s| s.role != Role::Offer);
                    let Ok(window) = Window::new(&self.cx.gpu, "ZeiLand Place", work, scale, Kind::Ghost, false) else { return };
                    self.slots.push(Slot { role: Role::Offer, window, view: Box::new(crate::offer::Offer::default()), screen, open: Spring::at(1.0), strip: None, again: None, closed: None, calm: Calm::default(), ground: None });
                    self.slots.len() - 1
                }
            };
            let w = &mut self.slots[i].window;
            w.show();
            w.under(self.dragged);
        }
        for s in self.slots.iter_mut().filter(|s| s.role == Role::Offer) { s.window.dirty = true; }
    }

    // ---- What comes in ----

    fn raw(&mut self, raw: Raw) {
        let find = |slots: &Vec<Slot>, h: isize| slots.iter().position(|s| s.window.hwnd == h);
        match raw {
            Raw::Pointer(h, p) => if let Some(i) = find(&self.slots, h) {
                if let Role::Corner(c) = self.slots[i].role { self.corner = match p { Pointer::Move(_) => self.corner.or(Some((c, Instant::now()))).filter(|_| self.cornered != Some(c)), _ => None }; self.cornered = if matches!(p, Pointer::Leave) { None } else { Some(c) }; return; }
                if self.slots[i].window.ui.pointer(p) { self.slots[i].window.dirty = true; }
                if matches!(p, Pointer::Leave) { self.cx.tip = None; self.cx.preview_held &= self.slots[i].role != Role::Panel(Panel::Preview); self.redraw(); }
                if matches!(p, Pointer::Down(..)) { self.cx.tip = None; }
            },
            Raw::Key(h, k) => if let Some(i) = find(&self.slots, h) {
                // Once the keyboard walks from place to place its keys belong to that; before, the view is asked first.
                let walks = self.slots[i].window.ui.walks();
                let used = walks && self.slots[i].window.ui.walk(k) || self.slots[i].view.key(k, &mut self.cx) || !walks && k.code == 0x09 && self.slots[i].window.ui.walk(k);
                if !used && k.code == 0x1B && let Role::Panel(p) = self.slots[i].role { self.hide(p); }
                if let Some(s) = self.slots.get_mut(i) { s.window.dirty = true; }
            },
            Raw::Char(h, c) => if let Some(i) = find(&self.slots, h).filter(|i| !(matches!(c, ' ' | '\r' | '\t') && self.slots[*i].window.ui.walks())) { self.slots[i].view.typed(c, &mut self.cx); self.slots[i].window.dirty = true; },
            Raw::Files(h, p) => { self.no_haul(); let files = host::dropped(); if let Some(i) = find(&self.slots, h) && !files.is_empty() { let k = self.slots[i].window.scale; self.slots[i].view.files(vec2(p.x / k, p.y / k), files, &mut self.cx); self.redraw(); } }
            Raw::Focus(h, on) if find(&self.slots, h).is_some_and(|i| matches!(self.slots[i].role, Role::Card(_))) => { let _ = on; if let Some(i) = find(&self.slots, h) { self.slots[i].window.dirty = true; } }
            Raw::Focus(h, false) => if let Some(i) = find(&self.slots, h) && let Role::Panel(p) = self.slots[i].role && Self::kind(p) == Kind::Active {
                // Gone to another window of ours (a menu over a panel) is not gone away.
                let front = unsafe { GetForegroundWindow().0 as isize };
                if wins::picks_on_screen(unsafe { GetForegroundWindow() }) { return; }
                if find(&self.slots, front).is_none() { keys::record(false); for p in self.cx.open.clone() { if Self::kind(p) == Kind::Active && !self.panel(p).is_some_and(|i| self.slots[i].view.stays()) { self.hide(p); } } }
                else if p == Panel::Menu && front != h { self.hide(p); }
            },
            Raw::Other(h, crate::speak::DO, id, value) => if let Some(i) = find(&self.slots, h) {
                let w = &mut self.slots[i].window;
                if id != 0 { w.ui.press(id as u64, (value > 0).then(|| (value - 1) as f32 / 1000.0)); }
                w.dirty = true;
            },
            Raw::Said(s) => { crate::said::heard(&mut self.cx, s); self.redraw(); }
            Raw::Other(_, WM_HOTKEY, id, _) if id as i32 == crate::services::MIC_KEY => self.cx.services.toggle_mic(),
            Raw::Other(_, WM_HOTKEY, id, _) if Keys::is_ours(id) => self.keys_pressed(),
            Raw::Other(h, m, w, l) if h == self.ear => self.heard(m, w, l),
            // Another screen than that of our ear was enlarged. (Also told to a window that only moved to such a screen.)
            Raw::Other(_, WM_DPICHANGED, ..) if !host::on_stage() && screens::all().iter().any(|s| self.cx.screens.iter().any(|c| c.info.handle == s.handle && c.info.scale != s.scale)) => self.rebuild_at = Some(Instant::now() + Duration::from_millis(250)),
            _ => {}
        }
    }

    fn heard(&mut self, m: u32, w: usize, l: isize) {
        match m {
            WM_CLOSE => self.quit = true,
            m if m == start::show_message() => crate::services::open_settings(&mut self.cx),
            notify::MESSAGE => match l as u32 & 0xFFFF {
                WM_LBUTTONUP => crate::services::open_settings(&mut self.cx),
                WM_RBUTTONUP => { let p = host::pointer(); let screen = self.cx.screens.iter().position(|s| s.info.area.contains(p)).unwrap_or(0); island::menu(&mut self.cx, At { screen, x: p.x, y: p.y }, true); }
                _ => {}
            },
            WM_ENDSESSION if w != 0 => { crate::usage::save(&mut self.cx); self.cx.settings.save_later(&self.settings_file); zei_core::written(); self.quit = true; }
            m if m == self.flash && m != 0 => if wins::flashes(w) && l != self.cx.windows.active && self.cx.windows.get(l).is_some() { self.cx.windows.flashing.insert(l); self.redraw(); },
            // Back from a sleep or from the lock screen: keys may have been let go of unseen, and the hook may be gone.
            WM_WTSSESSION_CHANGE if w as u32 == WTS_SESSION_UNLOCK => self.awake(),
            WM_POWERBROADCAST if w as u32 == PBT_APMRESUMEAUTOMATIC => self.awake(),
            WM_DISPLAYCHANGE | WM_DPICHANGED => self.screens_anew(),
            WM_DWMCOMPOSITIONCHANGED => self.renew(),
            WM_DWMCOLORIZATIONCOLORCHANGED => { let light = self.cx.services.look.is_some_and(|l| !l.dark_system); self.cx.pick_theme(light); self.redraw(); }
            WM_SETTINGCHANGE if w == SPI_SETDESKWALLPAPER.0 as usize => self.read_wallpapers(),
            m if m == host::taskbar_created() => {
                // Explorer started anew: its taskbar is back, and it has forgotten the strips we reserved.
                if let Some(i) = &self.icon { i.add(); }
                if let Some(t) = &mut self.taken { t.again(); self.screens_anew(); }
            }
            _ => {}
        }
    }

    fn awake(&mut self) {
        if let Some(k) = &self.keys { k.again(); }
        self.held = None;
        self.refresh_at.get_or_insert(Instant::now() + Duration::from_millis(200));
        self.redraw();
    }

    fn keys_pressed(&mut self) {
        self.keys_at = None;
        for k in keys::pending() { self.key(k); }
    }

    fn key(&mut self, k: Key) {
            let screen = self.cx.screen_in_use();
            let at = self.cx.middle_of(screen);
            match k {
                Key::Start => {
                    // Twice in a row it shows all windows; in the overview it leads back.
                    let twice = self.cx.settings.double_win && self.tapped.replace(Instant::now()).is_some_and(|t| t.elapsed() < TWICE);
                    if self.cx.open.contains(&Panel::Overview) { self.tapped = None; self.act(Action::Hide(Panel::Overview)); }
                    else if twice { self.tapped = None; crate::services::command(&mut self.cx, "overview"); }
                    else { self.act(Action::Toggle(Panel::Launcher, at)); }
                }
                Key::Held(on) => { self.held = on.then(Instant::now); if !on { self.act(Action::Hide(Panel::Guide)); } }
                Key::Taken(h) => { self.dragged = h; wins::activate(h); }
                Key::Zone(z) => self.offer(z),
                Key::Look | Key::LookEnd if self.cx.open.contains(&Panel::Look) => self.act(Action::Hide(Panel::Look)),
                Key::Look => self.cx.look_into(None),
                Key::Lock(code) => self.cx.services.lock_key(code),
                Key::LookEnd => keys::looking(false),
                // Explorer gets the key after us: a moment later it has chosen.
                Key::LookAgain => self.look_at = Some(Instant::now() + Duration::from_millis(70)),
                Key::Combo(i) => if let Some(what) = self.table.get(i as usize) { crate::services::command(&mut self.cx, what); },
                Key::Recorded(c) => { self.cx.recorded = Some(c); self.redraw(); }
                Key::Louder | Key::Softer => { let step = self.cx.settings.wheel_step_percent as f32 / 100.0; self.cx.services.nudge(if k == Key::Louder { step } else { -step }); }
                Key::Mute => self.cx.services.toggle_sound(),
                Key::Number { n, shift } => {
                    let app = self.cx.settings.dock_pins.as_ref().and_then(|p| p.get(n as usize - 1)).cloned();
                    if let Some(app) = app {
                        let open: Vec<isize> = self.cx.windows.of(&app).map(|w| w.hwnd).collect();
                        match open.as_slice() {
                            [one, ..] if !shift => self.act(if open.len() == 1 && *one == self.cx.windows.active { Action::Minimize(*one) } else {
                                let recent = self.cx.windows.recent.iter().rfind(|h| open.contains(h)).copied().unwrap_or(*one);
                                Action::Activate(recent)
                            }),
                            _ => self.cx.launch(&app),
                        }
                    }
                }
                Key::Switch { back } => {
                    if !self.cx.open.contains(&Panel::Switcher) {
                        if !host::on_stage() { self.cx.windows.refresh(&self.cx.apps); }
                        self.cx.switch = Switch::begin(&self.cx);
                        if self.cx.switch.list.is_empty() { return; }
                        // Nothing in front (the desktop): the first window is the one to go to.
                        if self.cx.switch.list.first() == Some(&self.cx.windows.active) || back { self.cx.switch.step(back); }
                        let _ = self.show(Panel::Switcher, at);
                    } else { self.cx.switch.step(back); }
                    if let Some(i) = self.panel(Panel::Switcher) { self.slots[i].window.dirty = true; }
                }
                Key::SwitchEnd => if self.cx.open.contains(&Panel::Switcher) {
                    let to = self.cx.switch.list.get(self.cx.switch.chosen).copied();
                    self.hide(Panel::Switcher);
                    if let Some(h) = to { wins::activate(h); }
                },
                Key::SwitchCancel => self.hide(Panel::Switcher),
                Key::Picture => { self.pictured = Some(Instant::now()); for s in &self.slots { s.window.hide_from_capture(false); } }
            }
    }

    fn no_haul(&mut self) { if self.haul.take().is_some() { self.show_haul(None); } }

    /// Tells the window under the dragged files where they are, as the pointer would.
    fn show_haul(&mut self, over: Option<(isize, Vec2)>) {
        let files = self.haul.as_ref().map(|h| h.files.clone()).unwrap_or_default();
        self.cx.brought = over.map(|_| files);
        for s in self.slots.iter_mut().filter(|s| matches!(s.role, Role::Dock | Role::Bar | Role::Island)) {
            let p = match over { Some((h, p)) if h == s.window.hwnd => Pointer::Move(p), _ => Pointer::Leave };
            if (matches!(p, Pointer::Move(_)) || s.window.ui.inside) && s.window.ui.pointer(p) { s.window.dirty = true; }
        }
    }

    /// While files are dragged about: are they over something of ours, and are they let go of there?
    fn watch_haul(&mut self, now: Instant) {
        let Some(d) = self.haul.as_mut().filter(|d| d.next <= now) else { return };
        if let Some(t) = d.gone {
            // Windows brings them itself where it may; it had its time.
            if now < t + LET_GO { d.next = t + LET_GO; return; }
            let (files, over) = (std::mem::take(&mut d.files), d.over);
            self.no_haul();
            if let Some((h, p)) = over && !files.is_empty() && let Some(s) = self.slots.iter_mut().find(|s| s.window.hwnd == h) {
                let k = s.window.scale;
                s.view.files(vec2(p.x / k, p.y / k), files, &mut self.cx);
                self.redraw();
            }
            return;
        }
        d.next = now + Duration::from_millis(16);
        if host::pressed() {
            let p = host::pointer();
            let over = self.slots.iter().find(|s| matches!(s.role, Role::Dock | Role::Bar | Role::Island) && s.window.holds(p)).map(|s| (s.window.hwnd, vec2(p.x - s.window.area.x, p.y - s.window.area.y)));
            if over.is_some() || d.over.is_some() { d.over = over; self.show_haul(over); } else { d.next = now + Duration::from_millis(40); }
        } else if d.over.is_some() {
            d.gone = Some(now);
            // Not known yet what they are: asked once more, now that nothing is dragged.
            if d.files.is_empty() { let (from, post) = (d.from, self.mail.post()); zei_shell::util::worker("dragged", move || post(Event::Dragged(zei_shell::explorer::chosen_in(from)))); }
        } else { self.no_haul(); }
    }

    fn window_event(&mut self, event: u32, h: isize) {
        if host::on_stage() { return; }
        if event == EVENT_SYSTEM_CAPTURESTART || event == EVENT_SYSTEM_CAPTUREEND || event == EVENT_OBJECT_SHOW && zei_shell::explorer::is_drag(h) {
            // Ended with the button still held: called off.
            if event == EVENT_SYSTEM_CAPTUREEND { if self.haul.as_ref().is_some_and(|d| d.gone.is_none()) && host::pressed() && zei_shell::explorer::is_drag(h) { self.no_haul(); } }
            else if self.haul.is_none() && host::pressed() && zei_shell::explorer::is_drag(h) && let Some(from) = zei_shell::explorer::in_front() {
                self.haul = Some(Haul { from, files: vec![], next: Instant::now(), over: None, gone: None });
                let post = self.mail.post();
                zei_shell::util::worker("dragged", move || post(Event::Dragged(zei_shell::explorer::chosen_in(from))));
            }
            return;
        }
        if event == EVENT_SYSTEM_FOREGROUND { self.cx.windows.focus(h); self.redraw(); }
        if event == EVENT_OBJECT_SHOW && let Some(t) = &self.taken && taskbar::bars().contains(&h) { t.keep_hidden(); }
        // Programs open and close windows in bursts; one look after it is enough.
        self.refresh_at.get_or_insert(Instant::now() + Duration::from_millis(40));
    }

    fn event(&mut self, e: Event) {
        match e {
            Event::Seen => {
                for (screen, seeing) in &self.seeing {
                    let Some(at) = self.cx.screens.get(*screen).map(|s| s.info.area) else { continue };
                    let changed: Vec<Rect> = seeing.capture.changed().into_iter().map(|r| r.offset(at.x, at.y)).collect();
                    for s in self.slots.iter_mut().filter(|s| s.screen == *screen && s.window.visible && s.window.surface.keep && s.view.live(&self.cx)) {
                        if s.calm.moved_by(&changed, s.window.area, s.window.scale) { s.calm.ground = true; }
                    }
                }
                return;
            }
            Event::Dragged(files) => { if let Some(h) = &mut self.haul { h.files = files; h.next = Instant::now(); } return; }
            Event::Keys(Some(k)) => { self.key(k); return; }
            Event::Keys(None) => if keys::at_once() { self.keys_pressed() } else { self.keys_at = Some(Instant::now() + Duration::from_millis(45)); return; },
            Event::Gif(file, frames) => if self.cx.gif.0.as_ref() == Some(&file) {
                // Only what is really no GIF is given up; a drive may just not be there yet.
                if frames.is_empty() && std::fs::File::open(&file).is_ok() { self.cx.settings.gif_path = None; self.cx.save(); self.cx.island.tell(island::Notice::long("gif", island::Face::Glyph(zei_gfx::icon::WARNING_CIRCLE, crate::widgets::ORANGE), crate::tr("Bu GIF okunamadı", "This GIF could not be read"))); }
                self.cx.gif.1 = frames.iter().filter_map(|(p, ms)| Some((self.cx.gpu.image(p).ok()?, *ms))).collect();
            },
            Event::Look(stamp, found) => {
                if stamp != self.cx.look.stamp { return; }
                let open = self.cx.open.contains(&Panel::Look);
                let about = matches!(found, crate::look::Found::About { .. });
                // The same file as before, only the arrows were pressed: nothing to begin anew.
                let gpu = self.cx.gpu.clone();
                if !self.cx.look.heard(&gpu, found) { self.act(Action::Hide(Panel::Look)); return; }
                if about && !open { keys::looking(true); let at = self.cx.middle_of(self.cx.screen_in_use()); self.act(Action::Show(Panel::Look, at)); }
                if let Some(i) = self.panel(Panel::Look) { self.slots[i].window.dirty = true; }
                return;
            }
            Event::CardPhoto(number, file) => { if let Some(c) = self.cx.settings.cards.iter_mut().find(|c| c.id == number) { c.text = file; self.cx.save(); self.redraw(); } }
            Event::Jumps(app, jumps) => {
                let news = self.cx.jumps.insert(app.clone(), jumps.clone()) != Some(jumps);
                let Some((_, front, at, up)) = self.cx.menu_app.clone().filter(|m| news && m.0 == app && self.cx.open.contains(&Panel::Menu)) else { return };
                crate::bar::app_menu(&mut self.cx, &app, front, at, up);
            }
            Event::Kept(ok) => {
                let title = if ok { crate::tr("Ayarlar kaydedildi", "Settings saved") } else { crate::tr("Kaydedilemedi", "Could not be saved") };
                self.cx.island.tell(island::Notice::short("settings", island::Face::Glyph(if ok { icon::CHECK_CIRCLE } else { icon::WARNING_CIRCLE }, if ok { crate::widgets::GREEN } else { crate::widgets::ORANGE }), title));
                self.redraw();
            }
            Event::Brought(None) => { self.cx.island.tell(island::Notice::long("settings", island::Face::Glyph(icon::WARNING_CIRCLE, crate::widgets::ORANGE), crate::tr("Bu dosya bir ZeiLand yedeği değil", "This file is not a copy of ZeiLand's settings"))); self.redraw(); }
            Event::Brought(Some(s)) => {
                let old = std::mem::replace(&mut self.cx.settings, *s);
                // How it stands on this PC is not the copy's business.
                let s = &mut self.cx.settings;
                (s.shell, s.last_run_version, s.welcome_shown, s.scene_memory) = (old.shell, old.last_run_version.clone(), true, old.scene_memory.clone());
                self.cx.changed(&old);
                self.redraw();
            }
            Event::Picked(file) => if let Some(file) = file {
                // A copy of our own, so that the original can be moved or deleted.
                let folder = self.data.join("gif");
                let copy = folder.join(format!("{}.gif", agenda::now().iso().replace([':', '-', 'T'], "")));
                if std::fs::create_dir_all(&folder).and_then(|_| std::fs::copy(&file, &copy)).is_ok() {
                    let old = self.cx.settings.gif_path.replace(copy.to_string_lossy().into_owned());
                    if let Some(o) = old { drop_gif(&folder, &o); }
                    self.cx.save();
                }
            },
            Event::Replaced => self.quit = true,
            Event::Lost => { self.renew(); return; }
            Event::Starts(on) => self.cx.autostart = Some(on),
            Event::Agenda(n) => { self.cx.services.found_new(); self.cx.agenda.heard(n); }
            Event::Services(n) => if !crate::services::heard(&mut self.cx, n) { return; },
            Event::Apps(list) => {
                self.cx.apps = Apps::new(list);
                self.cx.ask_icons_again();
                self.cx.apps_ready = true;
                self.cx.windows.forget_names();
                if self.cx.settings.dock_pins.is_none() {
                    self.cx.settings.dock_pins = Some(apps::windows_pins(&self.cx.apps));
                    self.cx.save();
                }
                if let Some(p) = std::env::args().find_map(|a| a.strip_prefix("--pins=").map(str::to_owned)).filter(|_| host::on_stage()) { self.cx.settings.dock_pins = Some(p.split(',').map(str::to_owned).collect()); }
                if host::on_stage() { crate::script::pretend_windows(&mut self.cx); } else { self.cx.windows.refresh(&self.cx.apps); self.look_around(); }
            }
            Event::Icon(key, px) => self.cx.got_icon(key, px),
            Event::Wallpaper(device, w, picture, lead) => {
                let all = self.cx.screens.iter().fold(Rect::ZERO, |r, s| r.union(&s.info.area));
                if let Some(s) = self.cx.screens.iter_mut().find(|s| s.info.device == device) {
                    if let Some(px) = &picture {
                        let _ = s.wall.set_image(px, wallpaper::place(w.fit, px.w as f32, px.h as f32, s.info.area, all), w.color);
                    } else { let _ = s.wall.paint(|p| p.fill(rect(0.0, 0.0, 1e5, 1e5), w.color)); }
                    s.small = s.wall.small().ok().and_then(|p| self.cx.gpu.image(&p).ok());
                    s.bright_top = s.wall.average(rect(0.0, 0.0, 1.0, 0.03)).is_ok_and(|c| c.luminance() > 0.62);
                    if s.info.primary { self.cx.lead = lead; self.cx.pick_theme_again(); }
                }
            }
        }
        self.redraw();
    }

    fn act(&mut self, a: Action) {
        match a {
            // On the stage nothing of the real desktop is touched.
            Action::Activate(h) | Action::Minimize(h) if host::on_stage() => if TRACE.load(std::sync::atomic::Ordering::Relaxed) { eprintln!("a window would come to the front or go: {h}"); },
            Action::Open(_) | Action::OpenAsAdmin(_) | Action::Reveal(_) | Action::Maximize(_) | Action::Close(_) | Action::Carry(_) if host::on_stage() => {}
            Action::Open(target) => apps::open(&target, self.cx.elevated),
            Action::OpenAsAdmin(p) => apps::open_as_admin(&p),
            Action::Reveal(p) => apps::reveal(&p),
            Action::Activate(h) => wins::activate(h),
            Action::Carry(h) => {
                self.carried = zei_shell::drag::Carried::take(h, zei_shell::drag::pointer_now().0);
                self.dragged = h;
                wins::activate(h);
            }
            Action::Minimize(h) => wins::minimize(h),
            Action::Maximize(h) => wins::toggle_maximized(h),
            Action::Close(h) => wins::close(h),
            Action::Show(p, at) => { let _ = self.show(p, at); }
            Action::Toggle(p, at) => if self.cx.open.contains(&p) { self.hide(p); } else {
                let _ = self.show(p, at);
                // Something may have been installed since.
                if p == Panel::Launcher && !host::on_stage() && self.cx.apps_ready && self.listed.elapsed().as_secs() > 120 { self.list_programs(); }
            },
            Action::Hide(p) => self.hide(p),
            Action::Shoot(what) => self.shoot_screen(what),
            Action::Pin(image, area) => {
                let i = self.cx.screens.iter().position(|s| s.info.area.contains(area.center())).unwrap_or(0);
                let Some(info) = self.cx.screens.get(i).map(|s| s.info.clone()) else { return };
                let area = area.inset(-pin::SIDE * info.scale);
                let area = rect(area.x.round(), area.y.round(), area.w.round(), area.h.round());
                if let Ok(window) = Window::new(&self.cx.gpu, "ZeiLand Pin", area, info.scale, Kind::Passive, true) {
                    self.slots.push(Slot { role: Role::Pin, window, view: Box::new(Pin::new(image)), screen: i, open: Spring::at(1.0), strip: None, again: None, closed: None, calm: Calm::default(), ground: None });
                    self.slots.last_mut().unwrap().window.show();
                }
            }
            Action::Cards => self.lay_cards(),
            Action::EndOffer => if self.cx.offered.is_none() { self.slots.retain(|s| s.role != Role::Offer); },
            Action::PlacePin(h, to) => match to {
                Some(area) => if let Some(s) = self.slots.iter_mut().find(|s| s.window.hwnd == h) { s.window.place(area); s.window.dirty = true; },
                None => self.slots.retain(|s| s.window.hwnd != h),
            },
            Action::HideAll => for p in self.cx.open.clone() { self.hide(p); },
            Action::Save => {
                self.save_at = Some(Instant::now() + Duration::from_millis(500));
                let s = self.cx.settings.clone();
                self.cx.services.apply(&s);
                self.set_keys();
                if !host::on_stage() { self.cx.agenda.apply(&s); }
            }
            Action::MoveIsland => {
                let p = host::pointer();
                let Some(i) = self.cx.screens.iter().position(|s| s.info.area.contains(p)) else { return };
                let info = &self.cx.screens[i].info;
                let x = ((p.x - info.area.x) / info.area.w).clamp(0.0, 1.0);
                self.cx.settings.island_position = if (x - 0.5).abs() < 0.02 { 0.5 } else { x };
                self.cx.settings.island_monitor = (i > 0).then(|| info.device.clone());
                let place = self.island_place();
                if let (Some((screen, area)), Some(s)) = (place, self.slots.iter_mut().find(|s| s.role == Role::Island)) { s.screen = screen; s.window.scale = self.cx.screens[screen].info.scale; s.window.place(area); s.window.dirty = true; }
            }
            Action::Renew => self.renew(),
            Action::Soften => self.replace(true),
            Action::Rebuild => self.rebuild_at = Some(Instant::now() + Duration::from_millis(250)),
            Action::Elevate => if !self.cx.trying {
                self.cx.settings.save_later(&self.settings_file);
                zei_core::written();
                let post = self.mail.post();
                zei_machine::elevation::restart_elevated(move |ok| if ok { post(Event::Replaced) });
            },
            Action::Quit => self.quit = true,
            Action::Do(f) => { f(&mut self.cx); self.redraw(); }
        }
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_comes_to_the_pointer_and_goes_after_it() {
        let (mut e, t, ms) = (Edge::default(), Instant::now(), Duration::from_millis);
        let mut at = |touch, stay, n: u64| { e.feel(touch, stay, ms(90), t + ms(n)); e.out };
        // Only crossing the edge does nothing, resting there does.
        assert!(!at(true, false, 0) && !at(false, false, 50) && !at(true, false, 100) && at(true, false, 200));
        // Stays under the pointer, goes when it has left for a while.
        assert!(at(false, true, 900) && at(false, false, 950) && at(false, true, 1000) && at(false, false, 1050) && !at(false, false, 1200));
    }

    #[test]
    fn glass_is_not_moved_by_itself() {
        let (area, mut c) = (rect(1000.0, 200.0, 400.0, 400.0), Calm::default());
        // Far away: nothing. Under it or close by: again.
        assert!(!c.moved_by(&[rect(0.0, 0.0, 500.0, 900.0)], area, 1.0) && c.late.is_none());
        assert!(c.moved_by(&[rect(1100.0, 300.0, 20.0, 20.0)], area, 1.0));
        assert!(c.moved_by(&[rect(940.0, 300.0, 20.0, 20.0)], area, 1.0));
        // Just drawn: what lies within it may be its own picture. One more look later, but only one.
        c.drew = Some(Instant::now());
        assert!(!c.moved_by(&[area], area, 1.0) && c.late.is_some());
        (c.late, c.looked, c.drew) = (None, true, Some(Instant::now()));
        assert!(!c.moved_by(&[area], area, 1.0) && c.late.is_none());
        assert!(c.moved_by(&[area, rect(900.0, 300.0, 200.0, 20.0)], area, 1.0) && !c.looked);
        // A wide window with a little glass in its middle cares only for that.
        c = Calm { glass: Some(rect(1150.0, 350.0, 100.0, 100.0)), ..Calm::default() };
        assert!(!c.moved_by(&[rect(1000.0, 200.0, 50.0, 400.0)], area, 1.0) && c.moved_by(&[rect(1200.0, 200.0, 50.0, 400.0)], area, 1.0));
    }
}
