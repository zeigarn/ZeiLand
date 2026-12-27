// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! What every part of the program shares: the card, the settings, what is known about windows and programs, and the
//! list of things to do that the parts write down for the program to carry out.
use std::{collections::{HashMap, HashSet}, path::PathBuf, rc::Rc, time::{Duration, Instant}};

use zei_core::{Pixels, Rect, Settings, Vec2, pixels::Dress, settings::Look};
use zei_gfx::{Backdrop, Gpu, Image};
use zei_shell::{App, Apps, Screen, Windows, tray::TrayIcon, wallpaper::Wallpaper};

use crate::{host::KeyPress, menu::Menu};

/// What other threads tell us.
pub enum Event {
    Apps(Vec<App>),
    Icon(String, Option<Pixels>),
    /// With the colour it lives on.
    Wallpaper(String, Wallpaper, Option<Pixels>, Option<zei_core::Color>),
    /// The live picture of a screen has news.
    Seen,
    /// What is chosen in Explorer while it is being dragged.
    Dragged(Vec<PathBuf>),
    /// A key that can be done at once, or None: look at what is pending.
    Keys(Option<zei_shell::keys::Key>),
    Services(crate::services::News),
    Agenda(crate::agenda::News),
    /// The pictures of a GIF, by its file.
    Gif(String, Vec<(Pixels, u32)>),
    /// Whether we start with Windows.
    Starts(bool),
    /// Another copy of the program is taking our place.
    Replaced,
    /// The graphics card starts anew: nothing we made on it is left.
    Lost,
    /// The user chose a GIF, or none.
    Picked(Option<PathBuf>),
    /// About a file being looked at, and which look it belongs to.
    Look(u32, crate::look::Found),
    /// The copy of the settings was written, or not; another one was read.
    Kept(bool), Brought(Option<Box<Settings>>),
    /// The photo chosen for a card.
    CardPhoto(u32, String),
    /// What a program offers in its menu.
    Jumps(String, zei_shell::jumps::Jumps),
}

/// The place of the GIF in the player, in design units.
pub const GIF: (u32, u32) = (78, 46);

/// Windows that open over everything and close again.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Panel { Launcher, Control, Centre, Clipboard, Settings, Welcome, Switcher, Menu, Preview, Overview, Guide, Shot, Look }

/// Where a panel opens from, in pixels of the desktop.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct At { pub screen: usize, pub x: f32, pub y: f32 }

/// What the parts ask the program to do. Carried out after the frame, when nothing is borrowed.
pub enum Action {
    /// Starts a program by its id, or opens a file, folder or address.
    Open(String),
    OpenAsAdmin(PathBuf),
    Reveal(PathBuf),
    Activate(isize),
    Minimize(isize),
    Maximize(isize),
    Close(isize),
    Show(Panel, At),
    Toggle(Panel, At),
    Hide(Panel),
    HideAll,
    Save,
    /// Settings changed that the windows themselves depend on.
    Rebuild,
    /// A window follows the pointer until the button is let go: its picture was dragged out of the dock.
    Carry(isize),
    /// The island goes where the pointer is, along the top.
    MoveIsland,
    /** The card does not draw: a copy that does without it. */
    Soften,
    /// Starts again as administrator.
    Elevate,
    /// Starts again: the graphics card did.
    Renew,
    Quit,
    /// Takes a picture of the screen the pointer is on, for the user to choose from.
    Shoot(crate::shot::For),
    /// Keeps a picture on the screen, over everything else.
    Pin(Image, Rect),
    /// Moves or sizes such a picture's window; None closes it.
    PlacePin(isize, Option<Rect>),
    EndOffer,
    /// The cards on the desktop were changed or moved.
    Cards,
    Do(Box<dyn FnOnce(&mut Cx)>),
}

pub struct ScreenState {
    pub info: Screen,
    pub wall: Rc<Backdrop>,
    /// The same as a small picture, for the desktops in the overview.
    pub small: Option<Image>,
    /// The wallpaper is bright at the top: dark letters read better on the bar.
    pub bright_top: bool,
    /// A program's window lies over the dock's place.
    pub covered: bool,
    /// A window hides all of the desktop.
    pub hidden: bool,
    /// A window fills the screen and we are away for it; the bar or the dock came out over it all the same.
    pub full: bool, pub bar_out: bool, pub dock_out: bool,
}

pub struct Cx {
    pub gpu: Gpu,
    pub settings: Settings,
    /// The colour the wallpaper of the main screen lives on.
    pub lead: Option<zei_core::Color>,
    pub usage: crate::usage::Counter,
    pub dark: bool,
    pub elevated: bool,
    /// Runs beside Windows' taskbar and changes nothing.
    pub trying: bool,
    /// We stand in for Windows' taskbar now.
    pub standing: bool,
    /// The window that had the keyboard before one of ours took it.
    pub before: isize,
    /// Where our files are kept.
    pub data: PathBuf,
    pub screens: Vec<ScreenState>,
    pub apps: Apps,
    pub apps_ready: bool,
    pub windows: Windows,
    pub launching: HashMap<String, Instant>,
    pub actions: Vec<Action>,
    pub open: HashSet<Panel>,
    pub menu: Option<Menu>,
    /// The program it is about, the window it is for, and where it opened: it is made anew when more is known.
    pub menu_app: Option<(String, Option<isize>, At, bool)>,
    /// What programs offer in their menus, as last read.
    pub jumps: HashMap<String, zei_shell::jumps::Jumps>,
    /// When a program was last in front: what it told before that is no news any more.
    visited: HashMap<String, std::time::SystemTime>,
    /// The program whose windows the preview shows, and the middle of its icon.
    pub preview: Option<(String, At)>,
    /// The preview has the pointer: it must not close.
    pub preview_held: bool,
    pub tray: Vec<TrayIcon>,
    /// Where they stand on the desktop.
    pub tray_place: Rect,
    /// A game or a film fills a screen; nothing of ours can be seen there.
    pub full: bool,
    pub switch: crate::switcher::Switch,
    /// The overview shows only the windows of this program.
    pub overview_app: Option<String>,
    /// The search opens with this in it.
    pub search_for: Option<String>,
    /// The picture of the screen that is being chosen from.
    pub shot: Option<Rc<crate::shot::Taken>>,
    /// The combination the settings asked for.
    pub recorded: Option<zei_shell::keys::Combo>,
    /// The words under the pointer, and since when it rests there.
    pub tip: Option<(String, At, Instant)>,
    /// The window it belongs to, and that it was asked for in this frame.
    pub tip_from: isize, pub tip_new: bool,
    pub services: crate::services::Services,
    pub agenda: crate::agenda::Agenda,
    pub scenes: crate::scenes::Scenes,
    pub look: crate::look::Looking,
    pub keep: crate::keep::Keep,
    /// Where a dragged window would fall into place, in pixels of the desktop.
    pub offered: Option<Rect>,
    /// The page the settings open on.
    pub settings_page: Option<crate::settings_ui::Page>,
    /// The program that page is about.
    pub settings_program: Option<String>,
    /// What the settings are to look for when they open.
    pub settings_find: Option<String>,
    pub island: crate::island::Live,
    /// The page the control centre opens on.
    pub control_page: crate::control::Page,
    pub show_aod: bool, pub show_welcome: bool,
    pub autostart: Option<bool>,
    /// The screen where the window in front reaches the top edge.
    pub topped: Option<usize>,
    /// The GIF beside the player: its file, and its pictures once they are read.
    pub gif: (Option<String>, Vec<(Image, u32)>),
    post: std::sync::Arc<dyn Fn(Event) + Send + Sync>,
    /// The window being drawn: its screen and where it stands.
    pub drawing: (usize, Rect),
    colors: HashMap<String, zei_core::Color>,
    icons: HashMap<String, Option<Image>>,
    asked: HashSet<String>,
    icon_thread: std::sync::mpsc::Sender<(String, String, Option<Dress>)>,
    /// How the icons of programs are dressed now.
    dress: Option<Dress>,
    /// When the next frame is due even if nothing happens (a clock, a blinking cursor).
    pub again: Option<Instant>,
    /// Said by a view while it is drawn: only here its window takes the pointer. The shadow around it belongs to what lies
    /// under it.
    pub touch: Option<Rect>,
    /// Files from elsewhere are being dragged over the dock, the bar or the island (nothing known of them yet: empty).
    pub brought: Option<Vec<PathBuf>>,
}

impl Cx {
    pub fn new(gpu: Gpu, settings: Settings, trying: bool, data: PathBuf, post: impl Fn(Event) + Send + Sync + Clone + 'static) -> Cx {
        let (icon_thread, wanted) = std::sync::mpsc::channel::<(String, String, Option<Dress>)>();
        let send = post.clone();
        zei_shell::util::worker("icons", move || {
            while let Ok((key, source, dress)) = wanted.recv() { send(Event::Icon(key, crate::icons::load(&source, dress))); }
        });
        let mut settings = settings;
        if crate::host::on_stage() { settings.weather_place.get_or_insert(zei_core::settings::Place { name: crate::tr("İstanbul", "Istanbul").into(), latitude: 41.0, longitude: 29.0 }); }
        let (mail, own) = (post.clone(), post.clone());
        let services = crate::services::Services::start(&settings, crate::host::on_stage(), data.clone(), move |n| post(Event::Services(n)));
        let mut agenda = crate::agenda::Agenda::new(&data, move |n| mail(Event::Agenda(n)));
        if crate::host::on_stage() { crate::script::pretend_agenda(&mut agenda); agenda.next = crate::script::pretend_next(); } else { agenda.apply(&settings); }
        let mut cx = Cx {
            gpu, settings, lead: None, usage: Default::default(), dark: true, elevated: zei_machine::elevation::is_elevated(), trying, standing: false, before: 0, data: data.clone(), screens: vec![], apps: Apps::default(), apps_ready: false, windows: Windows::default(),
            launching: HashMap::new(), actions: vec![], open: HashSet::new(), menu: None, menu_app: None, jumps: HashMap::new(), visited: HashMap::new(), preview: None, preview_held: false, tray: vec![], tray_place: Rect::ZERO, full: false, switch: Default::default(), overview_app: None, search_for: None, shot: None, recorded: None, tip: None, tip_from: 0, tip_new: false, services, agenda, scenes: Default::default(), look: Default::default(), keep: Default::default(), offered: None, settings_page: None, settings_program: None, settings_find: None, island: Default::default(), control_page: Default::default(), show_aod: false, show_welcome: false, autostart: None, topped: None, gif: (None, vec![]), post: std::sync::Arc::new(own), drawing: (0, Rect::ZERO), colors: HashMap::new(),
            icons: HashMap::new(), asked: HashSet::new(), icon_thread, dress: None, again: None, touch: None, brought: None,
        };
        cx.pick_theme(false);
        if crate::host::on_stage() { crate::script::pretend_used(&mut cx); }
        cx
    }

    pub fn pick_theme_again(&mut self) { let light = self.services.look.is_some_and(|l| !l.dark_system); self.pick_theme(light); }
    pub fn pick_theme(&mut self, windows_is_light: bool) {
        let own = match self.settings.accent {
            zei_core::settings::Accent::Windows => Some(zei_machine::appearance::look().accent),
            zei_core::settings::Accent::Picture => self.lead,
            a => crate::widgets::ACCENTS.iter().find(|x| x.0 == a).map(|x| zei_core::rgb(x.1)),
        };
        let accent = own.unwrap_or(zei_core::AMBER);
        crate::widgets::set_accent(accent);
        let dress = { use zei_core::settings::Dress as D; match self.settings.icon_dress { D::Own => Some(Dress::Own), D::White => Some(Dress::Light), D::One => Some(Dress::One(accent)), D::Plain => None } };
        if dress != self.dress { self.dress = dress; self.icons.retain(|k, _| !k.starts_with("t:")); self.asked.retain(|k| !k.starts_with("t:")); }
        self.gpu.plain_letters(self.settings.letters == zei_core::settings::Letters::Plain);
        self.dark = match self.settings.look { Look::Dark => true, Look::Light => false, Look::System => !windows_is_light };
    }

    /// Asks for another frame in `ms`.
    pub fn redraw_in(&mut self, ms: u64) {
        let t = Instant::now() + Duration::from_millis(ms);
        self.again = Some(self.again.map_or(t, |a| a.min(t)));
    }

    /// A program's icon by its id or "path:…"; None until it has been read, which then draws the frame again.
    pub fn icon(&mut self, app: &str) -> Option<Image> {
        let source = match self.apps.by_id(app) {
            Some(a) => a.icon_of(),
            None => app.strip_prefix("path:").map(str::to_owned).unwrap_or_else(|| format!(r"shell:AppsFolder\{app}")),
        };
        self.icon_from(app, source, self.dress)
    }
    /// A file's or folder's icon, as it is.
    pub fn file_icon(&mut self, path: &str) -> Option<Image> {
        // One icon for all files of a kind, except those that have their own.
        let kind = std::path::Path::new(path).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let key = if matches!(kind.as_str(), "" | "exe" | "lnk" | "ico" | "url" | "scr") { path.to_owned() } else { format!("*.{kind}") };
        self.icon_from(&key, path.to_owned(), None)
    }
    fn icon_from(&mut self, name: &str, source: String, dress: Option<Dress>) -> Option<Image> {
        let key = format!("{}{name}", if dress.is_some() { "t:" } else { "p:" });
        if let Some(i) = self.icons.get(&key) { return i.clone(); }
        if self.asked.insert(key.clone()) { let _ = self.icon_thread.send((key, source, dress)); }
        None
    }
    /// Those that could not be read, once the list of programs is there or has changed: it may say where they are.
    pub fn ask_icons_again(&mut self) {
        let failed: Vec<String> = self.icons.iter().filter(|(k, v)| v.is_none() && (k.starts_with("t:") || k.starts_with("p:"))).map(|(k, _)| k.clone()).collect();
        for k in failed { self.icons.remove(&k); self.asked.remove(&k); }
    }
    pub fn got_icon(&mut self, key: String, px: Option<Pixels>) {
        let image = px.and_then(|p| self.gpu.image(&p).ok());
        self.icons.insert(key, image);
    }

    /// Reads what a program offers in its menu; the answer comes as an event.
    pub fn ask_jumps(&self, app: &str) {
        let (app, post) = (app.to_owned(), self.post.clone());
        zei_shell::util::worker("jumps", move || { let j = if crate::host::on_stage() { crate::script::pretend_jumps() } else { zei_shell::jumps::of(&app, 6) }; post(Event::Jumps(app, j)); });
    }

    /// How many notifications of a program came since it was last in front.
    pub fn news_of(&mut self, app: &str, in_front: bool) -> usize {
        if in_front { self.visited.insert(app.to_lowercase(), std::time::SystemTime::now()); return 0; }
        if !self.settings.dock_badges || crate::keep::hushed(self, app) || self.services.notifications.is_empty() { return 0; }
        let since = self.visited.get(&app.to_lowercase());
        self.services.notifications.iter().filter(|n| n.app_id.eq_ignore_ascii_case(app) && since.is_none_or(|s| n.at > *s)).count()
    }

    /// The picture of the GIF that stands now. Read only when it is first asked for.
    pub fn gif_now(&mut self) -> Option<Image> {
        let wanted = self.settings.gif_path.clone()?;
        if self.gif.0.as_ref() != Some(&wanted) {
            self.gif = (Some(wanted.clone()), vec![]);
            let post = self.post.clone();
            zei_shell::util::worker("gif", move || { let f = zei_gfx::gif::frames(std::path::Path::new(&wanted), GIF.0 * 2, GIF.1 * 2, 150).unwrap_or_default(); post(Event::Gif(wanted, f)); });
        }
        let all: u32 = self.gif.1.iter().map(|f| f.1).sum();
        if all == 0 { return None; }
        let mut at = (std::time::SystemTime::UNIX_EPOCH.elapsed().unwrap_or_default().as_millis() % all as u128) as u32;
        let (i, rest) = self.gif.1.iter().enumerate().find_map(|(i, f)| if at < f.1 { Some((i, f.1 - at)) } else { at -= f.1; None })?;
        if self.gif.1.len() > 1 { self.redraw_in(rest as u64 + 1); }
        Some(self.gif.1[i].0.clone())
    }
    /// Sets whether we start with Windows, if told to, and asks how it is now.
    pub fn ask_autostart(&self, set: Option<bool>) {
        if crate::host::on_stage() { return; }
        let post = self.post.clone();
        let ask = move |_| zei_machine::autostart::query(move |on| post(Event::Starts(on)));
        match set { Some(on) => zei_machine::autostart::set(on, ask), None => ask(true) }
    }
    pub fn pick_gif(&mut self) { let post = self.post.clone(); crate::pick::open(crate::tr("GIF seç", "Choose a GIF"), "gif", move |f| post(Event::Picked(f))); }
    /// Looks into the file chosen in Explorer, or into this one.
    pub fn look_into(&mut self, file: Option<PathBuf>) {
        self.look.stamp += 1;
        let (stamp, post) = (self.look.stamp, self.post.clone());
        crate::look::look(file, move |f| post(Event::Look(stamp, f)));
    }
    /// A copy of the settings where the user wants it.
    pub fn keep_settings(&mut self) {
        let text = self.settings.text();
        let (n, post) = (crate::time::now(), self.post.clone());
        let name = format!("ZeiLand {:04}-{:02}-{:02}.json", n.year, n.month, n.day);
        crate::pick::save(crate::tr("Ayarları yedekle", "Save the settings"), "json", name, move |f| if let Some(f) = f { post(Event::Kept(zei_core::write_own(&f, &text).is_ok())); });
    }
    pub fn bring_settings(&mut self) {
        let post = self.post.clone();
        crate::pick::open(crate::tr("Yedeği seç", "Choose the copy"), "json", move |f| if let Some(f) = f {
            // Any other file with that ending has none of these names.
            let text = std::fs::read_to_string(f).ok().filter(|t| t.len() < 4 << 20 && zei_core::json(t).is_some_and(|v| v.get("DockSize").is_some() && v.get("Scenes").or(v.get("Shell")).is_some()));
            post(Event::Brought(text.map(|t| Box::new(Settings::parse(&t)))));
        });
    }

    /// A picture kept by a name of the caller's; `make` is only called for a new name.
    pub fn picture(&mut self, name: &str, make: impl FnOnce() -> Option<Pixels>) -> Option<Image> {
        if let Some(i) = self.icons.get(name) { return i.clone(); }
        let image = make().and_then(|p| self.gpu.image(&p).ok());
        self.icons.insert(name.to_owned(), image.clone());
        image
    }
    pub fn poster(&self) -> std::sync::Arc<dyn Fn(Event) + Send + Sync> { self.post.clone() }
    /// A picture file, no larger than `most`; read on a thread of its own, so it comes a moment later.
    pub fn picture_file(&mut self, path: &str, most: u32) -> Option<Image> {
        let key = format!("photo:{most}:{path}");
        if let Some(i) = self.icons.get(&key) { return i.clone(); }
        if self.asked.insert(key.clone()) {
            let (post, path) = (self.post.clone(), path.to_owned());
            zei_shell::util::worker("photo", move || post(Event::Icon(key, std::fs::read(path).ok().and_then(|b| zei_gfx::decode_bytes(&b, most).ok()))));
        }
        None
    }
    pub fn has_picture(&self, name: &str) -> bool { self.icons.contains_key(name) }
    /// The same with the colour that stands out in it.
    pub fn picture_with_color(&mut self, name: &str, make: impl FnOnce() -> Option<Pixels>) -> Option<(Image, zei_core::Color)> {
        if !self.icons.contains_key(name) && let Some(p) = make() { self.colors.insert(name.to_owned(), p.accent()); let image = self.gpu.image(&p).ok(); self.icons.insert(name.to_owned(), image); }
        Some((self.icons.get(name).cloned().flatten()?, self.colors.get(name).copied()?))
    }
    /// The icon of a program that plays, by the name its player gives.
    pub fn player_icon(&mut self, player: &str) -> Option<Image> {
        let id = self.apps.by_id(player).or_else(|| self.apps.list.iter().find(|a| a.target.as_ref().and_then(|t| t.file_name()).is_some_and(|n| n.eq_ignore_ascii_case(player)))).map(|a| a.id.clone())?;
        self.icon(&id)
    }
    pub fn forget_pictures(&mut self, starting: &str) { self.icons.retain(|k, _| !k.starts_with(starting)); self.colors.retain(|k, _| !k.starts_with(starting)); }

    pub fn app_name(&self, app: &str) -> String {
        self.apps.by_id(app).map(|a| a.name.clone()).or_else(|| self.windows.names.get(app).cloned())
            
            .or_else(|| self.windows.of(app).next().map(|w| w.title.clone())).filter(|n| !n.trim().is_empty()).unwrap_or_else(|| name_in(app))
    }

    /// Says what the thing under the pointer is, if it stays there.
    pub fn tip(&mut self, text: &str, at: At) {
        let since = self.tip.take().filter(|t| t.0 == text).map_or_else(Instant::now, |t| t.2);
        self.tip = Some((text.to_owned(), at, since));
        self.tip_new = true;
        self.redraw_in(520);
    }

    pub fn act(&mut self, a: Action) { self.actions.push(a); }
    pub fn save(&mut self) { self.act(Action::Save); }
    /// The settings were `old` until just now: does what follows from the difference.
    pub fn changed(&mut self, old: &Settings) {
        let s = &self.settings;
        let shape = |s: &Settings| (s.dock_size, s.dock_all_screens, s.dock_hide, s.bar, s.bar_all_screens, s.bar_hide, s.island_scale, s.island_position, s.shell, s.corners.clone());
        let rebuild = shape(s) != shape(old);
        if self.settings.language != old.language { crate::set_english(match self.settings.language.as_deref() { Some(l) => l == "en", None => !crate::app::windows_speaks_turkish() }); }
        if self.settings.look != old.look || self.settings.accent != old.accent || self.settings.icon_dress != old.icon_dress || self.settings.letters != old.letters { self.pick_theme_again(); }
        if self.settings.scenes != old.scenes || self.settings.weather_place != old.weather_place { crate::scenes::changed(self); }
        if rebuild { self.act(Action::Rebuild); } else if (&self.settings.cards, self.settings.show_cards) != (&old.cards, old.show_cards) { self.act(Action::Cards); }
        self.save();
    }

    /// Bar and dock are there only in the taskbar's place: beside it the dock would lie under it, and the bar over the windows.
    /// Without them ZeiLand is the island alone.
    pub fn has_bars(&self) -> bool { self.standing || self.trying }
    pub fn has_bar(&self) -> bool { self.settings.bar && self.has_bars() }

    /// The screen the island is on, and where its middle stands there in pixels of the desktop.
    pub fn island_home(&self) -> Option<(usize, f32)> {
        let s = &self.settings;
        let i = s.island_monitor.as_ref().and_then(|m| self.screens.iter().position(|x| &x.info.device == m)).unwrap_or(0);
        let info = &self.screens.get(i)?.info;
        Some((i, info.area.x + zei_core::within(info.area.w * s.island_position, 120.0 * info.scale, info.area.w - 120.0 * info.scale)))
    }

    /// From where to where the island at rest covers the bar of a screen, in pixels of the desktop. As wide as it may
    /// become with what is there now, so that the signs beside it do not come and go with every song.
    pub fn island_span(&self, screen: usize) -> Option<(f32, f32)> {
        let (s, v) = (&self.settings, &self.services);
        let (_, x) = self.island_home().filter(|h| h.0 == screen)?;
        let busy = v.player.is_some() && s.show_media || v.timer.is_some() || v.privacy.call.is_some() && s.show_calls || !s.shelf.is_empty();
        let half = if busy { 152.0 } else { 50.0 } * s.island_scale * self.screens.get(screen)?.info.scale;
        Some((x - half, x + half))
    }

    /// How dock and bar keep out of the way, scenes included.
    pub fn dock_hides(&self) -> zei_core::settings::Hide { if crate::scenes::aside(self) { zei_core::settings::Hide::Always } else { self.settings.dock_hide } }
    pub fn bar_hides(&self) -> zei_core::settings::Hide { if crate::scenes::aside(self) { zei_core::settings::Hide::Always } else { self.settings.bar_hide } }

    pub fn launch(&mut self, app: &str) {
        self.launching.insert(app.to_owned(), Instant::now());
        *self.settings.launches.entry(app.to_owned()).or_default() += 1;
        let target = self.apps.by_id(app).map(|a| a.open_with()).unwrap_or_else(|| app.strip_prefix("path:").unwrap_or(app).to_owned());
        self.act(Action::Open(target));
        self.save();
    }

    pub fn screen_of(&self, handle: isize) -> usize { self.screens.iter().position(|s| s.info.handle == handle).unwrap_or(0) }
    /// The screen the user is working on: where the window in front is.
    pub fn screen_in_use(&self) -> usize { self.windows.get(self.windows.active).map_or(0, |w| self.screen_of(w.screen)) }
    /// Where the panels of the bar's right end open.
    pub fn corner_of(&self, screen: usize) -> At {
        self.screens.get(screen).map_or(self.middle_of(screen), |s| At { screen, x: s.info.area.right() - 10.0, y: s.info.area.y + crate::bar::HEIGHT * s.info.scale })
    }
    pub fn middle_of(&self, screen: usize) -> At {
        let a = self.screens.get(screen).map(|s| s.info.area).unwrap_or_default();
        At { screen, x: a.cx(), y: a.cy() }
    }
}

/// The window a view is about to draw in: its size in design units, where it stands in pixels, how far it is open.
#[derive(Clone, Copy, Debug)]
pub struct Room { pub w: f32, pub h: f32, pub screen: usize, pub area: Rect, pub scale: f32, pub open: f32, pub hwnd: isize }

impl Room {
    /// A point of the view in pixels of the desktop.
    pub fn desktop(&self, p: Vec2) -> At { At { screen: self.screen, x: self.area.x + p.x * self.scale, y: self.area.y + p.y * self.scale } }
    pub fn all(&self) -> Rect { zei_core::rect(0.0, 0.0, self.w, self.h) }
}

/// A part of the program that has a window of its own.
pub trait View {
    /// Draws one frame. Returns the part (design units) that takes the pointer and is seen; None for all of it.
    fn draw(&mut self, ui: &mut crate::ui::Ui, cx: &mut Cx, room: Room) -> Option<Rect>;
    /// For panels: where the window stands, in pixels of the desktop, when opened from `at`.
    fn area(&mut self, _cx: &mut Cx, screen: &Screen, _at: At) -> Rect { screen.area }
    fn opened(&mut self, _cx: &mut Cx) {}
    /// Not handled (false): Escape closes the panel.
    fn key(&mut self, _k: KeyPress, _cx: &mut Cx) -> bool { false }
    fn typed(&mut self, _c: char, _cx: &mut Cx) {}
    /// Files dropped at a point of the view.
    fn files(&mut self, _at: Vec2, _files: Vec<PathBuf>, _cx: &mut Cx) {}
    /// Its glass shows what is really behind it, not only the wallpaper.
    fn live(&self, _cx: &Cx) -> bool { true }
    /// Stays open when the user clicks somewhere else.
    fn stays(&self) -> bool { false }
}

/// A name for a program that is not there any more, out of what it was known by: "path:C:\…\Spotify.exe" or
/// "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify".
fn name_in(app: &str) -> String {
    let file = app.strip_prefix("path:").unwrap_or(app);
    let file = file.rsplit(['\\', '/']).next().unwrap_or(file);
    let short = file.len().checked_sub(4).filter(|n| file.is_char_boundary(*n) && file[*n..].eq_ignore_ascii_case(".exe")).map_or(file, |n| &file[..n]);
    // Of a package the part between the maker and the number.
    let package = if short.contains('!') { let p = short.split('_').next().unwrap_or(short); p.split_once('.').map_or(p, |x| x.1) }
        // "Microsoft.Windows.Explorer": what it is called stands last.
        else if file == app && short.matches('.').count() > 1 { short.rsplit('.').next().unwrap_or(short) } else { short };
    let mut c = package.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}

#[cfg(test)]
mod tests {
    #[test]
    fn names_of_the_gone() {
        for (id, name) in [(r"path:C:\Program Files\X\some game.exe", "Some game"), ("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify", "SpotifyMusic"), ("Chrome", "Chrome"), ("", ""), ("ı.exe", "I"), ("exe", "Exe"), ("Microsoft.Windows.Explorer", "Explorer"), (r"path:C:\X\a.b.c.exe", "A.b.c")] { assert_eq!(super::name_in(id), name); }
    }
}
