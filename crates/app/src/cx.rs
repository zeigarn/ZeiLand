//! What every part of the program shares: the card, the settings, what is known about windows and programs, and the
//! list of things to do that the parts write down for the program to carry out.
use std::{collections::{HashMap, HashSet}, path::PathBuf, rc::Rc, time::Instant};

use zei_core::{Pixels, Rect, Settings, settings::Look};
use zei_gfx::{Backdrop, Gpu, Image};
use zei_shell::{App, Apps, Screen, Windows, wallpaper::Wallpaper};

use crate::host::Wake;

/// What other threads tell us.
pub enum Event {
    Apps(Vec<App>),
    Icon(String, Option<Pixels>),
    Wallpaper(String, Wallpaper, Option<Pixels>),
}

/// What the parts ask the program to do. Carried out after the frame, when nothing is borrowed.
#[derive(Clone, Debug)]
pub enum Action {
    /// Starts a program by its id, or opens a file, folder or address.
    Open(String),
    OpenAsAdmin(PathBuf),
    Reveal(PathBuf),
    Activate(isize),
    Minimize(isize),
    Close(isize),
    Save,
    Quit,
}

pub struct ScreenState {
    pub info: Screen,
    pub wall: Rc<Backdrop>,
    /// The wallpaper is bright here: dark letters read better on it.
    pub bright_top: bool,
}

pub struct Cx {
    pub gpu: Gpu,
    pub settings: Settings,
    pub dark: bool,
    pub elevated: bool,
    /// Runs beside Windows' taskbar and changes nothing.
    pub trying: bool,
    pub screens: Vec<ScreenState>,
    pub apps: Apps,
    pub apps_ready: bool,
    pub windows: Windows,
    pub launching: HashMap<String, Instant>,
    pub actions: Vec<Action>,
    icons: HashMap<String, Option<Image>>,
    asked: HashSet<String>,
    icon_thread: std::sync::mpsc::Sender<(String, String, bool)>,
    pub wake: Wake,
}

impl Cx {
    pub fn new(gpu: Gpu, settings: Settings, trying: bool, wake: Wake, post: impl Fn(Event) + Send + Clone + 'static) -> Cx {
        let (icon_thread, wanted) = std::sync::mpsc::channel::<(String, String, bool)>();
        zei_shell::util::worker("icons", move || {
            while let Ok((key, source, tile)) = wanted.recv() { post(Event::Icon(key, crate::icons::load(&source, tile))); }
        });
        let mut cx = Cx {
            gpu, settings, dark: true, elevated: false, trying, screens: vec![], apps: Apps::default(), apps_ready: false, windows: Windows::default(),
            launching: HashMap::new(), actions: vec![], icons: HashMap::new(), asked: HashSet::new(), icon_thread, wake,
        };
        cx.pick_theme(false);
        cx
    }

    pub fn pick_theme(&mut self, windows_is_light: bool) {
        self.dark = match self.settings.look { Look::Dark => true, Look::Light => false, Look::System => !windows_is_light };
    }

    /// A program's icon by its id or "path:…"; None until it has been read, which then draws the frame again.
    pub fn icon(&mut self, app: &str) -> Option<Image> {
        let tile = self.settings.dock_tiles;
        let key = format!("{}{app}", if tile { "t:" } else { "p:" });
        if let Some(i) = self.icons.get(&key) { return i.clone(); }
        if self.asked.insert(key.clone()) {
            let source = match self.apps.by_id(app) {
                Some(a) => a.icon_of(),
                None => app.strip_prefix("path:").map(str::to_owned).unwrap_or_else(|| format!(r"shell:AppsFolder\{app}")),
            };
            let _ = self.icon_thread.send((key, source, tile));
        }
        None
    }
    pub fn got_icon(&mut self, key: String, px: Option<Pixels>) {
        let image = px.and_then(|p| self.gpu.image(&p).ok());
        self.icons.insert(key, image);
    }

    pub fn app_name(&self, app: &str) -> String {
        self.apps.by_id(app).map(|a| a.name.clone()).or_else(|| self.windows.names.get(app).cloned())
            .or_else(|| self.windows.of(app).next().map(|w| w.title.clone())).unwrap_or_default()
    }

    pub fn act(&mut self, a: Action) { self.actions.push(a); }

    pub fn launch(&mut self, app: &str) {
        self.launching.insert(app.to_owned(), Instant::now());
        *self.settings.launches.entry(app.to_owned()).or_default() += 1;
        let target = self.apps.by_id(app).map(|a| a.open_with()).unwrap_or_else(|| app.strip_prefix("path:").unwrap_or(app).to_owned());
        self.act(Action::Open(target));
        self.act(Action::Save);
    }

    pub fn screen_of(&self, handle: isize) -> usize { self.screens.iter().position(|s| s.info.handle == handle).unwrap_or(0) }
}

/// The size of a window in design units, for a view that is about to draw.
#[derive(Clone, Copy, Debug)]
pub struct Room { pub w: f32, pub h: f32, pub screen: usize }

/// A part of the program that has a window of its own.
pub trait View {
    /// Draws one frame. Returns the part (design units) that takes the pointer and is seen; None for all of it.
    fn draw(&mut self, ui: &mut crate::ui::Ui, cx: &mut Cx, room: Room) -> Option<Rect>;
}
