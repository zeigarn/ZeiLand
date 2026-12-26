use std::{path::PathBuf, rc::Rc, time::{Duration, Instant}};

use windows::{
    Win32::{System::Com::*, UI::{HiDpi::*, WindowsAndMessaging::*}},
    core::Result,
};
use zei_core::{Settings, *};
use zei_gfx::{Backdrop, Gpu, decode};
use zei_shell::{Apps, apps, screens, wallpaper, windows as wins};

use crate::{cx::{Action, Cx, Event, Room, ScreenState, View}, dock::Dock, host::{self, Kind, Mail, Raw, Window}, ui::Ui};

struct Slot { window: Window, view: Box<dyn View>, screen: usize }

pub struct Program {
    cx: Cx,
    slots: Vec<Slot>,
    mail: Mail<Event>,
    settings_file: PathBuf,
    refresh_at: Option<Instant>,
    save_at: Option<Instant>,
    quit: bool,
    end_at: Option<Instant>,
    script: Option<crate::script::Script>,
}

pub fn run(args: &[String]) -> Result<()> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
    }
    host::register()?;
    let trying = args.iter().any(|a| a == "--try");
    let data = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("ZeiLand");
    let real = data.join("settings.json");
    // Trying it out reads the real choices but never writes them.
    let (settings, settings_file) = if trying {
        let own = data.join("try").join("settings.json");
        (Settings::load(if own.exists() { &own } else { &real }), own)
    } else { (Settings::load(&real), real) };

    let gpu = Gpu::new(true)?;
    let mail = Mail::new()?;
    let cx = Cx::new(gpu, settings, trying, mail.wake(), mail.post());
    let mut p = Program { cx, slots: vec![], mail, settings_file, refresh_at: None, save_at: None, quit: false, end_at: None, script: None };
    if let Some(s) = args.iter().find_map(|a| a.strip_prefix("--do=")) { p.script = Some(crate::script::Script::new(s)); }
    if let Some(s) = args.iter().find_map(|a| a.strip_prefix("--seconds=")).and_then(|s| s.parse().ok()) { p.end_at = Some(Instant::now() + Duration::from_secs(s)); }

    let _watch = wins::watch();
    p.make_screens()?;
    let post = p.mail.post();
    zei_shell::util::worker("programs", move || post(Event::Apps(apps::load())));
    p.cx.windows.refresh(&p.cx.apps);
    p.run_loop();
    let _ = p.cx.settings.save(&p.settings_file);
    Ok(())
}

impl Program {
    /// One set of windows for each screen. Called again when screens come, go or change.
    fn make_screens(&mut self) -> Result<()> {
        self.slots.clear();
        self.cx.screens.clear();
        for (i, info) in screens::all().into_iter().enumerate() {
            let wall = Rc::new(Backdrop::new(&self.cx.gpu, info.area.w as u32, info.area.h as u32)?);
            wall.paint(|p| p.fill(rect(0.0, 0.0, 1e5, 1e5), rgb(0x1C1C22)))?;
            let post = self.mail.post();
            let screen = info.clone();
            zei_shell::util::worker("wallpaper", move || {
                let Ok(w) = wallpaper::read(&screen) else { return };
                // Nothing behind glass needs more points than the screen has.
                let picture = w.picture.as_ref().and_then(|f| decode(f, (screen.area.w.max(screen.area.h) * 1.5) as u32).ok());
                post(Event::Wallpaper(screen.device, w, picture));
            });
            if i == 0 || self.cx.settings.dock_all_screens {
                let h = ((self.cx.settings.dock_size * 2.6 + 90.0) * info.scale).round();
                let bottom = if self.cx.trying { info.work.bottom() } else { info.area.bottom() };
                let area = rect(info.area.x, bottom - h, info.area.w, h);
                let window = Window::new(&self.cx.gpu, "ZeiLand Dock", area, info.scale, Kind::Passive, true)?;
                self.slots.push(Slot { window, view: Box::new(Dock::default()), screen: i });
            }
            self.cx.screens.push(ScreenState { info, wall, bright_top: false });
        }
        for s in &mut self.slots { s.window.show(); }
        Ok(())
    }

    fn redraw(&mut self) { for s in &mut self.slots { s.window.dirty = true; } }

    fn run_loop(&mut self) {
        while host::pump() && !self.quit {
            while let Some(raw) = host::next() { self.raw(raw); }
            while let Some(e) = self.mail.take() { self.event(e); }
            for (event, h) in wins::events() { self.window_event(event, h); }
            let now = Instant::now();
            if let Some(s) = &mut self.script {
                let windows: Vec<_> = self.slots.iter().filter(|s| s.window.visible).map(|s| (s.window.hwnd, s.window.area)).collect();
                if s.step(&windows) { break; }
            }
            if self.refresh_at.is_some_and(|t| t <= now) {
                self.refresh_at = None;
                if self.cx.windows.refresh(&self.cx.apps) { self.redraw(); }
            }
            if self.save_at.is_some_and(|t| t <= now) { self.save_at = None; let _ = self.cx.settings.save(&self.settings_file); }
            if self.end_at.is_some_and(|t| t <= now) { break; }

            let moving = self.draw();
            for a in std::mem::take(&mut self.cx.actions) { self.act(a); }
            if moving { host::wait_for_picture(); } else {
                let next = [self.refresh_at, self.save_at, self.end_at, self.script.as_ref().map(|s| s.next)].into_iter().flatten().min();
                if !self.slots.iter().any(|s| s.window.visible && s.window.dirty) { self.mail.sleep(next); }
            }
        }
    }

    /// Draws every window that needs it. True while something moves.
    fn draw(&mut self) -> bool {
        let mut moving = false;
        for s in &mut self.slots {
            if !s.window.visible || !s.window.dirty { continue; }
            s.window.dirty = false;
            let screen = &self.cx.screens[s.screen];
            let (wall, at, hz) = (screen.wall.clone(), screen.info.area, screen.info.hz);
            let w = &mut s.window;
            let dt = host::frame_time(&mut w.last, hz) * self.cx.settings.speed;
            let (scale, area) = (w.scale, w.area);
            let room = Room { w: area.w / scale, h: area.h / scale, screen: s.screen };
            let (dark, still) = (self.cx.dark, !self.cx.settings.animations);
            let (mut again, mut region) = (false, None);
            let (cx, view, state) = (&mut self.cx, &mut s.view, &mut w.ui);
            let drawn = w.surface.frame(scale, Some(&wall), (area.x - at.x, area.y - at.y), |p| {
                let mut ui = Ui::new(p, state, dt, dark, still);
                region = view.draw(&mut ui, cx, room);
                again = ui.finish();
            });
            if let Err(e) = drawn { eprintln!("frame: {e:?}"); }
            w.set_region(region.map(|r| r.times(scale)));
            if again { w.dirty = true; moving = true; } else { w.last = None; }
        }
        moving
    }

    fn raw(&mut self, raw: Raw) {
        let find = |slots: &mut Vec<Slot>, h: isize| slots.iter().position(|s| s.window.hwnd == h);
        match raw {
            Raw::Pointer(h, p) => if let Some(i) = find(&mut self.slots, h) { let w = &mut self.slots[i].window; if w.ui.pointer(p) { w.dirty = true; } },
            Raw::Other(_, WM_DISPLAYCHANGE | WM_DPICHANGED, ..) => { let _ = self.make_screens(); }
            _ => {}
        }
    }

    fn window_event(&mut self, event: u32, h: isize) {
        if event == EVENT_SYSTEM_FOREGROUND { self.cx.windows.focus(h); self.redraw(); }
        // Programs open and close windows in bursts; one look after it is enough.
        self.refresh_at.get_or_insert(Instant::now() + Duration::from_millis(40));
    }

    fn event(&mut self, e: Event) {
        match e {
            Event::Apps(list) => {
                self.cx.apps = Apps::new(list);
                self.cx.apps_ready = true;
                self.cx.windows.forget_names();
                if self.cx.settings.dock_pins.is_none() {
                    self.cx.settings.dock_pins = Some(apps::windows_pins(&self.cx.apps));
                    self.cx.act(Action::Save);
                }
                self.cx.windows.refresh(&self.cx.apps);
            }
            Event::Icon(key, px) => self.cx.got_icon(key, px),
            Event::Wallpaper(device, w, picture) => {
                let all = self.cx.screens.iter().fold(Rect::ZERO, |r, s| r.union(&s.info.area));
                if let Some(s) = self.cx.screens.iter_mut().find(|s| s.info.device == device) {
                    if let Some(px) = &picture {
                        let _ = s.wall.set_image(px, wallpaper::place(w.fit, px.w as f32, px.h as f32, s.info.area, all), w.color);
                    } else { let _ = s.wall.paint(|p| p.fill(rect(0.0, 0.0, 1e5, 1e5), w.color)); }
                    s.bright_top = s.wall.average(rect(0.0, 0.0, 1.0, 0.03)).is_ok_and(|c| c.luminance() > 0.62);
                }
            }
        }
        self.redraw();
    }

    fn act(&mut self, a: Action) {
        match a {
            Action::Open(target) => apps::open(&target, self.cx.elevated),
            Action::OpenAsAdmin(p) => apps::open_as_admin(&p),
            Action::Reveal(p) => apps::reveal(&p),
            Action::Activate(h) => wins::activate(h),
            Action::Minimize(h) => wins::minimize(h),
            Action::Close(h) => wins::close(h),
            Action::Save => self.save_at = Some(Instant::now() + Duration::from_millis(500)),
            Action::Quit => self.quit = true,
        }
    }
}
