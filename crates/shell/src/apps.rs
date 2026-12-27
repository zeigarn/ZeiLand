// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
use std::{collections::HashMap, fs, path::{Path, PathBuf}};

use ::windows::{
    Win32::{

        Storage::{EnhancedStorage::*, FileSystem::*},
        System::{Com::*, Registry::*, Variant::VARIANT},
        UI::Shell::*,
    },
    core::{BSTR, HSTRING, Interface, PCWSTR, Result, w},
};

use crate::util::{known_folder, take};

/// A program that can be started: from the Start menu's "all apps", or a game from a library that keeps its own list.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct App {
    /// What Windows groups and starts it by ("Brave", "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"), or a game's address.
    pub id: String,
    pub name: String,
    /// The program behind it, when it is a plain one.
    pub target: Option<PathBuf>,
    pub game: bool,
}

impl App {
    /// What to hand to the shell to start it.
    pub fn open_with(&self) -> String { if self.id.contains("://") { self.id.clone() } else { format!(r"shell:AppsFolder\{}", self.id) } }
    /// What to ask the shell for its icon.
    pub fn icon_of(&self) -> String {
        match &self.target { Some(t) if self.game => t.to_string_lossy().into_owned(), _ => self.open_with() }
    }
}

/// All of them, findable by id or by program file.
#[derive(Default)]
pub struct Apps { pub list: Vec<App>, ids: HashMap<String, usize>, targets: HashMap<String, usize> }

fn key(s: &str) -> String { s.to_lowercase() }

impl Apps {
    pub fn new(mut list: Vec<App>) -> Apps {
        list.sort_by_cached_key(|a| zei_core::text::sort_key(&a.name));
        let mut apps = Apps { ids: HashMap::new(), targets: HashMap::new(), list };
        for (i, a) in apps.list.iter().enumerate() {
            apps.ids.entry(key(&a.id)).or_insert(i);
            if let Some(t) = &a.target {
                // Several entries can start one program with different arguments; the shortest name is the program itself.
                let slot = apps.targets.entry(key(&t.to_string_lossy())).or_insert(i);
                if apps.list[*slot].name.len() > a.name.len() { *slot = i; }
            }
        }
        apps
    }
    pub fn by_id(&self, id: &str) -> Option<&App> { self.ids.get(&key(id)).map(|i| &self.list[*i]) }
    pub fn by_path(&self, path: &Path) -> Option<&App> { self.targets.get(&key(&path.to_string_lossy())).map(|i| &self.list[*i]) }
}

/// Reads the list from Windows and the game libraries. Takes a moment: on a worker.
pub fn load() -> Vec<App> {
    let mut list = installed().unwrap_or_default();
    for game in steam().into_iter().chain(epic()) {
        if !list.iter().any(|a| a.name == game.name) { list.push(game); }
    }
    list
}

fn installed() -> Result<Vec<App>> {
    unsafe {
        let folder: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
        let items: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
        let mut list: Vec<App> = vec![];
        loop {
            let mut batch = [const { None }; 32];
            let mut n = 0;
            let _ = items.Next(&mut batch, Some(&mut n));
            if n == 0 { break; }
            for item in batch.into_iter().flatten() {
                let name = item.GetDisplayName(SIGDN_NORMALDISPLAY).map(|p| take(p)).unwrap_or_default();
                let id = item.GetDisplayName(SIGDN_PARENTRELATIVEPARSING).map(|p| take(p)).unwrap_or_default();
                if name.is_empty() || id.is_empty() || id.contains("://") { continue; }
                let target = item.cast::<IShellItem2>().ok()
                    .and_then(|i| i.GetString(&PKEY_Link_TargetParsingPath).ok()).map(|p| PathBuf::from(take(p))).filter(|p| p.extension().is_some());
                // Manuals, web links and removers sit among the programs in the Start menu.
                let ending = target.as_ref().and_then(|t| t.extension()).map(|e| e.to_string_lossy().to_lowercase());
                if ending.is_some_and(|e| ["url", "txt", "html", "htm", "chm", "pdf", "rtf", "ini"].contains(&e.as_str())) { continue; }
                let small = name.to_lowercase();
                if small.starts_with("uninstall") || small.ends_with("uninstall") || small.starts_with("kaldır") || small.ends_with("kaldır") { continue; }
                if list.iter().any(|a| a.id == id) { continue; }
                list.push(App { id, name, target, game: false });
            }
        }
        Ok(list)
    }
}

fn registry_string(root: HKEY, path: PCWSTR, name: PCWSTR) -> Option<String> {
    unsafe {
        let mut b = [0u16; 1024];
        let mut n = size_of_val(&b) as u32;
        RegGetValueW(root, path, name, RRF_RT_REG_SZ, None, Some(b.as_mut_ptr().cast()), Some(&mut n)).ok().ok()?;
        Some(String::from_utf16_lossy(&b[..(n as usize / 2).saturating_sub(1)]))
    }
}

/// The value after a key in Valve's simple text format.
fn vdf<'a>(text: &'a str, name: &str) -> impl Iterator<Item = &'a str> {
    let name = format!("\"{name}\"");
    text.lines().filter_map(move |l| l.trim().strip_prefix(name.as_str())?.trim().strip_prefix('"')?.strip_suffix('"'))
}

fn steam() -> Vec<App> {
    let Some(root) = registry_string(HKEY_CURRENT_USER, w!(r"Software\Valve\Steam"), w!("SteamPath")) else { return vec![] };
    let libraries = fs::read_to_string(Path::new(&root).join("steamapps/libraryfolders.vdf")).unwrap_or_default();
    let mut games = vec![];
    for library in vdf(&libraries, "path") {
        let apps = PathBuf::from(library.replace(r"\\", r"\")).join("steamapps");
        for file in fs::read_dir(&apps).into_iter().flatten().flatten() {
            let path = file.path();
            if path.extension().is_none_or(|e| e != "acf") { continue; }
            let text = fs::read_to_string(&path).unwrap_or_default();
            let (Some(id), Some(name), Some(folder)) = (vdf(&text, "appid").next(), vdf(&text, "name").next(), vdf(&text, "installdir").next()) else { continue };
            if name.starts_with("Steamworks") || name.starts_with("Proton") || name.starts_with("Steam Linux") { continue; }
            games.push(App { id: format!("steam://rungameid/{id}"), name: name.into(), target: biggest_program(&apps.join("common").join(folder)), game: true });
        }
    }
    games
}

fn epic() -> Vec<App> {
    let Some(data) = std::env::var_os("ProgramData") else { return vec![] };
    let mut games = vec![];
    for file in fs::read_dir(PathBuf::from(data).join(r"Epic\EpicGamesLauncher\Data\Manifests")).into_iter().flatten().flatten() {
        let Ok(text) = fs::read_to_string(file.path()) else { continue };
        let Some(v) = zei_core::json(&text) else { continue };
        let s = |k: &str| v[k].as_str().unwrap_or_default().to_owned();
        if s("LaunchExecutable").is_empty() || s("AppName") != s("MainGameAppName") && !s("MainGameAppName").is_empty() { continue; }
        games.push(App {
            id: format!("com.epicgames.launcher://apps/{}?action=launch&silent=true", s("AppName")), name: s("DisplayName"),
            target: Some(PathBuf::from(s("InstallLocation")).join(s("LaunchExecutable"))), game: true,
        });
    }
    games
}

/// A game folder's main program, for its icon: the largest .exe near the top that is not a helper.
fn biggest_program(folder: &Path) -> Option<PathBuf> {
    let mut best: Option<(u64, PathBuf)> = None;
    let mut look = |dir: &Path| {
        for f in fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = f.path();
            let name = f.file_name().to_string_lossy().to_lowercase();
            if !name.ends_with(".exe") || ["crash", "unins", "redist", "setup", "launcherhelper", "anticheat"].iter().any(|w| name.contains(w)) { continue; }
            let size = f.metadata().map(|m| m.len()).unwrap_or(0);
            if best.as_ref().is_none_or(|b| size > b.0) { best = Some((size, path)); }
        }
    };
    look(folder);
    for sub in ["bin", "Binaries/Win64", "bin/win64", "game/bin/win64", "x64"] { look(&folder.join(sub)); }
    best.map(|b| b.1)
}

/// What a program calls itself ("Visual Studio Code"), else its file name.
pub fn program_name(path: &Path) -> String {
    let stem = || path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    unsafe {
        let file = HSTRING::from(path);
        let size = GetFileVersionInfoSizeW(&file, None);
        if size == 0 { return stem(); }
        let mut data = vec![0u8; size as usize];
        if GetFileVersionInfoW(&file, None, size, data.as_mut_ptr().cast()).is_err() { return stem(); }
        let (mut p, mut n) = (std::ptr::null_mut(), 0);
        if !VerQueryValueW(data.as_ptr().cast(), w!(r"\VarFileInfo\Translation"), &mut p, &mut n).as_bool() || n < 4 { return stem(); }
        let lang = *(p as *const [u16; 2]);
        let query = HSTRING::from(format!(r"\StringFileInfo\{:04x}{:04x}\FileDescription", lang[0], lang[1]));
        if !VerQueryValueW(data.as_ptr().cast(), &query, &mut p, &mut n).as_bool() || n < 2 { return stem(); }
        let text = String::from_utf16_lossy(std::slice::from_raw_parts(p as *const u16, n as usize - 1));
        let text = text.trim_end_matches('\0').trim();
        if text.is_empty() { stem() } else { text.to_owned() }
    }
}

/// A copy that is only being tried must never start a program: on the user's screen it would open for real.
static STARTS_NOTHING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn start_nothing() { STARTS_NOTHING.store(true, std::sync::atomic::Ordering::Relaxed); }
pub fn starts_nothing() -> bool { STARTS_NOTHING.load(std::sync::atomic::Ordering::Relaxed) }
fn only_said(target: &str) -> bool {
    let only = STARTS_NOTHING.load(std::sync::atomic::Ordering::Relaxed);
    if only { eprintln!("would start {target}"); }
    only
}

/// Opens anything as Explorer would. `elevated`: we run as administrator, and what we start should not; Explorer is
/// asked to open it, which it does as the signed-in user.
pub fn open(target: &str, elevated: bool) {
    if only_said(target) { return; }
    let target = target.to_owned();
    crate::util::worker("open", move || unsafe {
        if elevated {
            if as_user(&target, "").is_err() { let _ = std::process::Command::new("explorer.exe").arg(&target).spawn(); }
            return;
        }
        execute(&target, "");
    });
}

unsafe fn execute(target: &str, arguments: &str) {
    let (file, arguments) = (HSTRING::from(target), HSTRING::from(arguments));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32, fMask: SEE_MASK_FLAG_NO_UI | SEE_MASK_NOASYNC, lpFile: PCWSTR(file.as_ptr()), lpParameters: PCWSTR(arguments.as_ptr()),
        nShow: ::windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL.0, ..Default::default()
    };
    unsafe { let _ = ShellExecuteExW(&mut info); }
}

/// Has the desktop's own window, which belongs to the signed-in user, open it. (A command line for explorer.exe would
/// stumble over addresses with a question and could not carry arguments.)
unsafe fn as_user(target: &str, arguments: &str) -> Result<()> {
    unsafe {
        let _ = ::windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(::windows::Win32::UI::WindowsAndMessaging::ASFW_ANY);
        let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)?;
        let (desktop, nothing, mut h) = (VARIANT::from(CSIDL_DESKTOP as i32), VARIANT::default(), 0);
        let view = windows.FindWindowSW(&desktop, &nothing, SWC_DESKTOP, &mut h, SWFO_NEEDDISPATCH)?;
        let services: IServiceProvider = view.cast()?;
        let browser: IShellBrowser = services.QueryService(&SID_STopLevelBrowser)?;
        let folder: IDispatch = browser.QueryActiveShellView()?.GetItemObject(SVGIO_BACKGROUND)?;
        let shell: IShellDispatch2 = folder.cast::<IShellFolderViewDual>()?.Application()?.cast()?;
        shell.ShellExecute(&BSTR::from(target), &VARIANT::from(BSTR::from(arguments)), &nothing, &nothing, &VARIANT::from(::windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL.0))
    }
}

/// Starts a program with arguments.
pub fn start(target: &str, arguments: &str, elevated: bool) {
    if only_said(target) { return; }
    let (target, arguments) = (target.to_owned(), arguments.to_owned());
    crate::util::worker("start", move || unsafe { if !elevated || as_user(&target, &arguments).is_err() { execute(&target, &arguments); } });
}

/// Opens files with one program, as when they are dropped on its icon.
pub fn open_with(app: &App, files: &[PathBuf], elevated: bool) {
    if only_said(&app.id) { return; }
    let (id, target, files) = (app.id.clone(), app.target.clone(), files.to_vec());
    crate::util::worker("open with", move || unsafe {
        let program = target.filter(|t| t.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")));
        match program {
            // Explorer opens folders and shows files where they are.
            Some(p) if p.file_name().is_some_and(|n| n.eq_ignore_ascii_case("explorer.exe")) => for f in files { if f.is_dir() { open(&f.to_string_lossy(), elevated); } else { reveal(&f); } },
            Some(p) => {
                let list: Vec<String> = files.iter().map(|f| format!("\"{}\"", f.display())).collect();
                let (p, list) = (p.to_string_lossy().into_owned(), list.join(" "));
                if !elevated || as_user(&p, &list).is_err() { execute(&p, &list); }
            }
            None => {
                let activate = || -> Result<()> {
                    let manager: IApplicationActivationManager = CoCreateInstance(&ApplicationActivationManager, None, CLSCTX_LOCAL_SERVER)?;
                    for f in &files {
                        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(f.as_path()), None)?;
                        let list: IShellItemArray = SHCreateShellItemArrayFromShellItem(&item)?;
                        manager.ActivateForFile(&HSTRING::from(&id), &list, w!("open"))?;
                    }
                    Ok(())
                };
                if activate().is_err() { for f in &files { open(&f.to_string_lossy(), elevated); } }
            }
        }
    });
}

/// Moves files to the recycle bin, the way Windows does it, with its own questions where it has some.
pub fn to_bin(files: &[PathBuf], owner: isize) {
    let files = files.to_vec();
    crate::util::worker("recycle", move || unsafe {
        let act = || -> Result<()> {
            let work: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER)?;
            work.SetOperationFlags(FOF_ALLOWUNDO | FOF_WANTNUKEWARNING | FOFX_RECYCLEONDELETE)?;
            if owner != 0 { let _ = work.SetOwnerWindow(crate::util::hwnd(owner)); }
            for f in &files { let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(f.as_path()), None)?; work.DeleteItem(&item, None)?; }
            work.PerformOperations()
        };
        let _ = act();
    });
}

/// Shows a file selected in its folder.
pub fn reveal(path: &Path) {
    if only_said(&path.to_string_lossy()) { return; }
    let path = path.to_owned();
    crate::util::worker("reveal", move || {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("explorer.exe").raw_arg(format!("/select,\"{}\"", path.display())).spawn();
    });
}

/// As administrator; Windows asks first.
pub fn open_as_admin(path: &Path) {
    if only_said(&path.to_string_lossy()) { return; }
    let file = HSTRING::from(path);
    crate::util::worker("admin", move || unsafe {
        let mut info = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32, lpVerb: w!("runas"), lpFile: PCWSTR(file.as_ptr()),
            nShow: ::windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL.0, ..Default::default()
        };
        let _ = ShellExecuteExW(&mut info);
    });
}

/// The programs pinned to Windows' own taskbar, in their order, to start the dock with something familiar.
pub fn windows_pins(apps: &Apps) -> Vec<String> {
    let Ok(roaming) = known_folder(&FOLDERID_RoamingAppData) else { return vec![] };
    let folder = roaming.join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar");
    // The registry keeps the order in a list whose format is Windows' own; the names stand in it as plain text.
    let order: Vec<u16> = unsafe {
        let (path, name) = (w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Taskband"), w!("Favorites"));
        let mut n = 0;
        let _ = RegGetValueW(HKEY_CURRENT_USER, path, name, RRF_RT_REG_BINARY, None, None, Some(&mut n));
        let mut b = vec![0u8; n as usize];
        let _ = RegGetValueW(HKEY_CURRENT_USER, path, name, RRF_RT_REG_BINARY, None, Some(b.as_mut_ptr().cast()), Some(&mut n));
        // Either alignment: the text may start at an odd byte.
        (0..b.len().saturating_sub(1)).map(|i| u16::from_le_bytes([b[i], b[i + 1]])).collect()
    };
    let place = |text: &str| {
        let t: Vec<u16> = text.encode_utf16().collect();
        (0..order.len().saturating_sub(t.len() * 2)).find(|i| t.iter().enumerate().all(|(k, c)| order[i + k * 2] == *c))
    };
    let mut pins: Vec<(usize, String)> = vec![];
    for file in fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = file.path();
        if path.extension().is_none_or(|e| !e.eq_ignore_ascii_case("lnk")) { continue; }
        // Explorer's own pin points nowhere.
        let target = link_target(&path).unwrap_or_else(|| PathBuf::from(r"C:\Windows\explorer.exe"));
        let explorer = target.file_name().is_some_and(|n| n.eq_ignore_ascii_case("explorer.exe"));
        let id = apps.by_id(if explorer { "Microsoft.Windows.Explorer" } else { "" }).or_else(|| apps.by_path(&target)).or_else(|| apps.list.iter().find(|a| Some(a.name.as_str()) == path.file_stem().and_then(|s| s.to_str()))).map(|a| a.id.clone());
        let at = place(&file.file_name().to_string_lossy()).unwrap_or(usize::MAX);
        if let Some(id) = id { pins.push((at, id)); }
    }
    // Store programs are named by id only.
    for a in apps.list.iter().filter(|a| a.id.contains('!')) {
        if let Some(at) = place(&a.id) { pins.push((at, a.id.clone())); }
    }
    pins.sort();
    pins.dedup_by(|a, b| a.1 == b.1);
    pins.into_iter().map(|p| p.1).collect()
}

/// The program a link starts, unless the link says more than that (a web app of a browser, a game of a launcher).
pub fn plain_link(link: &Path) -> Option<PathBuf> {
    unsafe {
        let shell: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        shell.cast::<IPersistFile>().ok()?.Load(&HSTRING::from(link), STGM_READ).ok()?;
        let mut b = [0u16; 1024];
        if shell.GetArguments(&mut b).is_ok() && b[0] != 0 { return None; }
    }
    link_target(link)
}

pub fn link_target(link: &Path) -> Option<PathBuf> {
    unsafe {
        let shell: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        shell.cast::<IPersistFile>().ok()?.Load(&HSTRING::from(link), STGM_READ).ok()?;
        let mut b = [0u16; 1024];
        shell.GetPath(&mut b, std::ptr::null_mut(), 0).ok()?;
        let end = b.iter().position(|c| *c == 0)?;
        (end > 0).then(|| PathBuf::from(String::from_utf16_lossy(&b[..end])))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Starts a hidden console on the real desktop: `cargo test -p zei-shell -- --ignored`
    #[test]
    #[ignore]
    fn opens_as_the_signed_in_user() {
        let file = std::env::temp_dir().join(format!("zeiland as user {}.txt", std::process::id()));
        unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); as_user("powershell.exe", &format!("-NoProfile -WindowStyle Hidden -Command \"Set-Content -LiteralPath '{}' -Value 'a b?c=d'\"", file.display())).unwrap(); }
        let since = std::time::Instant::now();
        while !file.exists() && since.elapsed().as_secs() < 15 { std::thread::sleep(std::time::Duration::from_millis(100)); }
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert_eq!(fs::read_to_string(&file).unwrap().trim(), "a b?c=d");
        let _ = fs::remove_file(&file);
    }

    #[test]
    fn reads_valves_format() {
        let text = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"C:\\\\Steam\"\n\t}\n}";
        assert_eq!(vdf(text, "path").collect::<Vec<_>>(), [r"C:\\Steam"]);
    }

    #[test]
    fn finds_by_id_and_program() {
        let apps = Apps::new(vec![
            App { id: "X".into(), name: "Tool, safe mode".into(), target: Some(r"C:\a\tool.exe".into()), game: false },
            App { id: "Y".into(), name: "Tool".into(), target: Some(r"C:\A\Tool.exe".into()), game: false },
        ]);
        assert_eq!(apps.by_path(Path::new(r"c:\a\TOOL.exe")).unwrap().id, "Y");
        assert_eq!(apps.by_id("x").unwrap().name, "Tool, safe mode");
    }
}
