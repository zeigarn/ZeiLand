// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! The user's choices, in the same file and under the same names as ever (%LOCALAPPDATA%\ZeiLand\settings.json), so
//! they carry over from the first ZeiLand. Names this version does not know are kept as they are.
use std::{io, path::Path};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Shortcut { pub kind: ShortcutKind, pub target: String, pub name: String }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ShortcutKind { App, File, Folder, Website }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum AodTrigger { #[default] Idle, Always }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Look { #[default] System, Dark, Light }

/// When a bar gets out of the way.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Hide { #[default] Never, Covered, Always }

/// Several switches turned at once: for work, for a game, for the evening.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Hash, Serialize, Deserialize)]
pub enum SceneKind { #[default] Work, Game, Evening }

/// What begins a scene and ends it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum When { #[default] Hand, Hours, /** From sunset to sunrise. */ Sun, /** While a game runs. */ Game }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Pace { #[default] Same, Save, Fast }

#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Scene {
    pub kind: SceneKind, pub when: When,
    /// Minutes after midnight.
    pub from: u32, pub to: u32, pub weekdays: bool,
    pub quiet: bool, pub night: bool, pub dark: bool, pub pace: Pace,
    /// Dock and menu bar step aside.
    pub aside: bool,
}

impl Scene {
    pub fn usual(kind: SceneKind) -> Scene {
        let s = Scene { kind, ..Scene::default() };
        match kind {
            SceneKind::Work => Scene { from: 9 * 60, to: 17 * 60, weekdays: true, quiet: true, ..s },
            SceneKind::Game => Scene { from: 20 * 60, to: 23 * 60, quiet: true, pace: Pace::Fast, ..s },
            SceneKind::Evening => Scene { from: 20 * 60, to: 7 * 60, night: true, dark: true, ..s },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum CardKind { #[default] Clock, Weather, Month, Tasks, System, Batteries, Player, Note, Photo, Search, Limits, ScreenTime, GitHub }
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum CardSize { #[default] Small, Wide, Large }

/// A card on the desktop. Its place is in design units from the upper left corner of its screen; `text` is what a
/// note says, or the file of a photo.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Card { pub id: u32, pub kind: CardKind, pub size: CardSize, pub screen: u32, pub x: i32, pub y: i32, pub text: String }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Accent { /** ZEIGARN's amber. */ #[default] Zeigarn, Blue, Purple, Pink, Red, Orange, Yellow, Green, Teal, Graphite, /** As Windows has it. */ Windows, /** Out of the wallpaper. */ Picture }

/// How the icons of programs look.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Dress { /** On a dark ground of their own colour. */ #[default] Own, /** On white plates. */ White, /** All in the accent colour. */ One, /** As Windows gives them. */ Plain }

/// Which of our own wallpapers is on the screens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum OwnWall { #[default] None, Night, Day, /** The day while the sun is up. */ Sun }

/// The letters of the program.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Letters { #[default] Zeigarn, Plain }

/// Where a program's new windows go.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Spot { #[default] Same, Left, Right, Middle, Whole }

/// What a program is to be like: when it opens, and while it is in front.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Program {
    pub place: Spot, pub top: bool,
    /// Its notices are neither shown nor counted.
    pub quiet: bool,
    pub no_night: bool, pub pace: Pace, /** The screen stays on. */ pub awake: bool,
    /// So many minutes a day; then it is said. 0: as long as it likes.
    pub minutes: u32,
}

/// A window as it stood: its program, its screen, and the part of the free area it took (0…1).
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct KeptWindow { pub app: String, pub title: String, pub screen: u32, pub part: [f32; 4], pub whole: bool, pub small: bool }

/// Windows that belong together. From the back to the front.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct WindowSet { pub name: String, pub windows: Vec<KeptWindow> }
impl WindowSet {
    pub fn text(&self) -> String { serde_json::to_string(self).unwrap_or_default() }
    pub fn load(path: &Path) -> WindowSet { std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default() }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Settings {
    // The island
    pub show_media: bool, pub animate_level_bars: bool, pub hidden_media_apps: Vec<String>, pub show_volume: bool, pub show_power: bool,
    /// Our windows are seen in calls, streams and recordings; their glass then keeps the picture of the moment they opened.
    pub show_in_recordings: bool,
    pub show_privacy_indicators: bool, pub show_clock: bool, pub show_stats: bool, pub show_cpu: bool, pub show_cpu_temperature: bool,
    pub show_gpu: bool, pub show_gpu_temperature: bool, pub show_ram: bool, pub show_bluetooth: bool, pub show_wireless_devices: bool,
    pub announce_wireless_connections: bool, pub hidden_wireless_devices: Vec<String>, pub show_screenshots: bool, pub show_downloads: bool,
    pub show_drives: bool, pub show_lock_keys: bool, pub show_calls: bool, pub show_notifications: bool,
    // Behaviour
    pub language: Option<String>, pub hide_in_fullscreen: bool, pub yield_to_top_windows: bool, pub wheel_controls_volume: bool,
    pub wheel_step_percent: u32, pub timer_sound: bool, pub hover_delay_ms: u32, pub mic_mute_hotkey: String,
    pub skip_seconds: u32, pub show_timer_button: bool, pub show_sound_button: bool, pub show_mic_button: bool,
    pub island_scale: f32, pub island_monitor: Option<String>, pub island_position: f32, pub gif_path: Option<String>,
    // Always on display
    pub aod_enabled: bool, pub aod_trigger: AodTrigger, pub aod_idle_minutes: u32, pub aod_screen: Option<String>, pub aod_clock: bool,
    pub aod_date: bool, pub aod_media: bool, pub aod_battery: bool, pub aod_timer: bool, pub aod_privacy: bool,
    pub shortcuts: Vec<Shortcut>,
    pub auto_update: bool, pub welcome_shown: bool, pub last_run_version: Option<String>,

    // The shell, since 1.0
    /// Stand in for Windows' taskbar, Start and Alt+Tab. Off until the user says yes.
    pub shell: bool,
    pub look: Look, pub accent: Accent, pub letters: Letters,
    /// 0 clear … 1 nearly solid.
    pub glass_strength: f32,
    // What is used up
    /// Limits of AI plans: those of Codex, those of files and addresses the user named, and a word when one runs low.
    pub plans_codex: bool, pub plans_from: Vec<String>, pub plans_warn: bool,
    /// Other programs may say something on the island.
    pub programs_speak: bool,
    /// The user's name there.
    pub github: String,
    /// Counts how long each program is in front.
    pub screen_time: bool,
    /// Minutes at the PC without a rest after which the island says so; 0 for never.
    pub break_after: u32,
    /// A folder of wallpapers, whether another one comes every day, and the day it last did.
    pub wall_folder: Option<String>, pub wall_daily: bool, pub wall_day: i64,
    /// Ours, and what was on each screen before it.
    pub own_wall: OwnWall, pub walls_before: Vec<String>,
    pub animations: bool,
    /// 1 normal; larger is faster.
    pub speed: f32,

    pub dock_size: f32, pub dock_magnify: f32, pub dock_hide: Hide, pub dock_pins: Option<Vec<String>>, pub dock_all_screens: bool,
    pub icon_dress: Dress, pub dock_badges: bool, pub dock_previews: bool, pub dock_bounce: bool, pub dock_downloads: bool, pub dock_bin: bool,
    /// The middle button closes a program's windows instead of opening another one.
    pub middle_closes: bool,
    /// Shown first in the list of programs, in this order.
    pub start_pins: Vec<String>,
    pub bar: bool, pub bar_all_screens: bool, pub bar_hide: Hide, pub bar_app_name: bool, pub bar_stats: bool, pub bar_weather: bool,
    pub bar_graphics: bool, pub bar_memory: bool, pub bar_disk: bool, pub bar_speed: bool, /** What begins next in the calendar. */ pub bar_next: bool, /** What is left of AI plans. */ pub bar_limits: bool, pub bar_github: bool, /** A strip in the corner that shows the desktop. */ pub bar_desktop: bool, /** The signs on the right in the user's order, from the clock inwards. */ pub bar_order: Vec<String>,
    pub bar_language: bool, pub bar_seconds: bool, pub bar_date: bool, pub bar_glass: bool, pub tray_pinned: Vec<String>,

    pub take_win_key: bool, pub take_alt_tab: bool, pub take_win_v: bool, pub take_win_a: bool, pub take_win_n: bool, pub take_win_numbers: bool,
    pub take_volume_keys: bool,
    /// Search, switching and our other keys work over a full-screen game too.
    pub keys_in_games: bool,
    /// With the Windows key held a window can be taken anywhere.
    pub win_drag: bool,
    /// Space shows what is in the file chosen in Explorer.
    pub quick_look: bool,
    /// Combinations the user changed, by what they do; empty: none.
    pub keys: std::collections::BTreeMap<String, String>,
    /// Pressed twice the Windows key shows all windows; held it shows what the keys do.
    pub double_win: bool, pub hold_win: bool,
    /// What the pointer does in each corner of the screen: upper left, upper right, lower left, lower right.
    pub corners: Vec<String>,
    /// One of each kind, in the order they are shown.
    pub scenes: Vec<Scene>,
    /// What a scene has turned, and how it stood before: "off>on". Kept over a restart so that it is put back.
    pub scene_memory: std::collections::BTreeMap<String, String>,
    /// By the program's id.
    pub programs: std::collections::BTreeMap<String, Program>,
    pub sets: Vec<WindowSet>,
    /// The program that slides in from the top; None: the terminal. How much of the screen it takes, and whether it
    /// goes by itself when another window is used.
    pub drawer: Option<String>, pub drawer_height: f32, pub drawer_leaves: bool,
    /// After a restart: asks whether to open what was open.
    pub reopen_last: bool,
    pub cards: Vec<Card>, pub show_cards: bool, /** Those beside the notifications, in their order; their place says nothing. */ pub centre_cards: Vec<Card>,
    pub search_files: bool, pub search_web: String,
    /// Emoji and signs used last, the newest first.
    pub symbols: Vec<String>,
    pub clipboard: bool, pub clipboard_keep: u32, pub clipboard_pictures: bool, /** Offers the next step for money, measures and dates that were copied. */ pub clipboard_hints: bool,
    /// Files that wait on the island.
    pub shelf: Vec<String>,
    pub weather_place: Option<Place>, pub calendars: Vec<String>,
    /// Minutes before something in the calendar begins; None: no word.
    pub remind_minutes: Option<u32>,
    /// How often each program was started from here, to sort what search finds.
    pub launches: std::collections::BTreeMap<String, u32>,

    #[serde(flatten)]
    pub other: Map<String, Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Place { pub name: String, pub latitude: f64, pub longitude: f64 }

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            show_media: true, animate_level_bars: true, hidden_media_apps: vec![], show_volume: true, show_power: true, show_in_recordings: true,
            show_privacy_indicators: true, show_clock: true, show_stats: true, show_cpu: true, show_cpu_temperature: true,
            show_gpu: true, show_gpu_temperature: true, show_ram: true, show_bluetooth: true, show_wireless_devices: true,
            announce_wireless_connections: true, hidden_wireless_devices: vec![], show_screenshots: true, show_downloads: true,
            show_drives: true, show_lock_keys: true, show_calls: true, show_notifications: false,
            language: None, hide_in_fullscreen: true, yield_to_top_windows: false, wheel_controls_volume: true,
            wheel_step_percent: 2, timer_sound: true, hover_delay_ms: 220, mic_mute_hotkey: "Ctrl+Alt+K".into(),
            skip_seconds: 10, show_timer_button: true, show_sound_button: true, show_mic_button: true,
            island_scale: 1.0, island_monitor: None, island_position: 0.5, gif_path: None,
            aod_enabled: false, aod_trigger: AodTrigger::Idle, aod_idle_minutes: 5, aod_screen: None, aod_clock: true,
            aod_date: true, aod_media: true, aod_battery: true, aod_timer: true, aod_privacy: true,
            shortcuts: vec![], auto_update: true, welcome_shown: false, last_run_version: None,

            shell: false, look: Look::System, accent: Accent::Zeigarn, letters: Letters::Zeigarn, glass_strength: 0.4, wall_folder: None, wall_daily: false, wall_day: 0, own_wall: OwnWall::None, walls_before: vec![],
            plans_codex: true, plans_from: vec![], plans_warn: true, programs_speak: true, github: String::new(), screen_time: false, break_after: 0, animations: true, speed: 1.0,
            dock_size: 52.0, dock_magnify: 0.45, dock_hide: Hide::Never, dock_pins: None, dock_all_screens: false,
            icon_dress: Dress::Own, dock_badges: true, dock_previews: true, dock_bounce: true, dock_downloads: true, dock_bin: true, middle_closes: false, start_pins: vec![],
            bar: true, bar_all_screens: true, bar_hide: Hide::Never, bar_app_name: true, bar_stats: false, bar_weather: true, bar_graphics: false, bar_memory: false, bar_disk: false, bar_speed: false, bar_next: true, bar_limits: true, bar_github: false, bar_desktop: true, bar_order: vec![],
            bar_language: true, bar_seconds: false, bar_date: true, bar_glass: false, tray_pinned: vec![],
            take_win_key: true, take_alt_tab: true, take_win_v: true, take_win_a: true, take_win_n: true, take_win_numbers: true,
            take_volume_keys: true, keys_in_games: false, win_drag: true, quick_look: true, keys: Default::default(), double_win: true, hold_win: true, corners: vec![String::new(); 4],
            scenes: [SceneKind::Work, SceneKind::Game, SceneKind::Evening].map(Scene::usual).to_vec(), scene_memory: Default::default(),
            programs: Default::default(), sets: vec![], drawer: None, drawer_height: 0.55, drawer_leaves: true, reopen_last: true, cards: vec![], show_cards: true, centre_cards: vec![],
            search_files: true, search_web: "https://www.google.com/search?q=".into(), symbols: vec![],
            clipboard: true, clipboard_keep: 200, clipboard_pictures: true, clipboard_hints: true, shelf: vec![], weather_place: None, calendars: vec![], remind_minutes: Some(10),
            launches: Default::default(), other: Map::new(),
        }
    }
}

impl Settings {
    /// Every value where it can work with it, whatever stands in the file.
    fn tidy(mut self) -> Settings {
        self.wheel_step_percent = self.wheel_step_percent.clamp(1, 10);
        self.hover_delay_ms = self.hover_delay_ms.min(1000);
        if ![0, 5, 10, 15, 30].contains(&self.skip_seconds) { self.skip_seconds = 10; }
        self.island_scale = if self.island_scale.is_finite() { self.island_scale.clamp(0.8, 1.5) } else { 1.0 };
        self.island_position = self.island_position.clamp(0.0, 1.0);
        self.aod_idle_minutes = self.aod_idle_minutes.clamp(1, 60);
        self.glass_strength = self.glass_strength.clamp(0.0, 1.0);
        self.speed = self.speed.clamp(0.5, 2.0);
        self.dock_size = self.dock_size.clamp(32.0, 96.0);
        self.dock_magnify = self.dock_magnify.clamp(0.0, 1.2);
        self.clipboard_keep = self.clipboard_keep.clamp(10, 1000);
        self.corners.resize(4, String::new());
        self.drawer_height = if self.drawer_height.is_finite() { self.drawer_height.clamp(0.25, 1.0) } else { 0.55 };
        self.programs.retain(|_, p| *p != Program::default());
        self.scenes = [SceneKind::Work, SceneKind::Game, SceneKind::Evening].into_iter().map(|k| self.scenes.iter().find(|s| s.kind == k).cloned().unwrap_or_else(|| Scene::usual(k))).collect();
        for s in &mut self.scenes { (s.from, s.to) = (s.from % 1440, s.to % 1440); }
        // Until 1.2 there was one question about icons, and blue was the colour nobody had chosen.
        if self.other.remove("DockTiles") == Some(Value::Bool(false)) { self.icon_dress = Dress::Plain; }
        if self.accent == Accent::Blue && self.last_run_version.as_deref().is_some_and(|v| v.starts_with("0.") || v.starts_with("1.0.") || v.starts_with("1.1.")) { self.accent = Accent::Zeigarn; }
        // Since 1.1 these are three among many.
        for (on, name) in [(&mut self.take_win_v, "clipboard"), (&mut self.take_win_a, "control"), (&mut self.take_win_n, "centre")] {
            if !std::mem::replace(on, true) { self.keys.entry(name.to_owned()).or_default(); }
        }
        self
    }

    pub fn wants_cpu_temperature(&self) -> bool { self.show_stats && self.show_cpu && self.show_cpu_temperature }

    /// A value of the wrong kind costs only itself, not the whole file.
    pub fn parse(text: &str) -> Settings {
        let Some(Value::Object(given)) = crate::json(text) else { return Settings::default() };
        if let Ok(s) = serde_json::from_value::<Settings>(Value::Object(given.clone())) { return s.tidy(); }
        let mut good = Map::new();
        for (k, v) in given {
            good.insert(k.clone(), v);
            if serde_json::from_value::<Settings>(Value::Object(good.clone())).is_err() { good.remove(&k); }
        }
        serde_json::from_value::<Settings>(Value::Object(good)).unwrap_or_default().tidy()
    }

    pub fn load(path: &Path) -> Settings { crate::read_own(path, |t| crate::json(t).is_some_and(|v| v.is_object())).0.map(|t| Settings::parse(&t)).unwrap_or_default() }

    /// As it stands in the file.
    pub fn text(&self) -> String { serde_json::to_string_pretty(self).unwrap_or_default() }
    pub fn save_later(&self, path: &Path) { if let Ok(t) = serde_json::to_string_pretty(self) { crate::write_later(path, t); } }
    pub fn save(&self, path: &Path) -> io::Result<()> { crate::write_own(path, &serde_json::to_string_pretty(self).map_err(io::Error::other)?) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_first_zeilands_file() {
        let s = Settings::parse(r#"{ "ShowMedia": false, "IslandScale": 1, "AodTrigger": "Always", "Shortcuts": [{"Kind":"App","Target":"X","Name":"Y"}], "MicMuteHotkey": "Ctrl\u002BAlt\u002BK", "Later": 5 }"#);
        assert!(!s.show_media && s.show_volume);
        assert_eq!((s.aod_trigger, s.shortcuts[0].kind, s.mic_mute_hotkey.as_str()), (AodTrigger::Always, ShortcutKind::App, "Ctrl+Alt+K"));
        assert!(serde_json::to_string(&s).unwrap().contains("\"Later\":5"), "unknown names stay");
    }

    #[test]
    fn a_broken_file_is_laid_aside() {
        let f = std::env::temp_dir().join(format!("zeiland settings {}", std::process::id())).join("settings.json");
        assert_eq!(Settings::load(&f), Settings::default());
        let mine = Settings { show_media: false, ..Settings::default() };
        mine.save(&f).unwrap();
        assert_eq!(Settings::load(&f), mine);
        let other = Settings { skip_seconds: 15, ..mine.clone() };
        (mine.save_later(&f), other.save_later(&f));
        crate::written();
        assert_eq!(Settings::load(&f), other);
        std::fs::write(&f, "\0\0\0\0").unwrap();
        assert_eq!(Settings::load(&f), Settings::default());
        assert!(!f.exists() && f.with_file_name("settings.json.bad").exists());
        std::fs::remove_dir_all(f.parent().unwrap()).unwrap();
    }

    #[test]
    fn one_bad_value_costs_only_itself() {
        let s = Settings::parse(r#"{ "ShowMedia": false, "DockSize": "big", "SkipSeconds": 7 }"#);
        assert_eq!((s.show_media, s.dock_size, s.skip_seconds), (false, 52.0, 10));
        assert_eq!(Settings::parse("not json"), Settings::default());
        let s = Settings::parse(r#"{ "TakeWinV": false, "Corners": ["overview"] }"#);
        assert_eq!(s.scenes.iter().map(|s| s.kind).collect::<Vec<_>>(), [SceneKind::Work, SceneKind::Game, SceneKind::Evening]);
        assert_eq!((s.keys.get("clipboard").map(String::as_str), s.take_win_v, s.corners.len()), (Some(""), true, 4));
    }
}
