// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Taking a program off the PC, with its own remover: the entry in the registry that belongs to it, the Store's way for
//! its packages, Steam's for its games.
use std::path::Path;

use ::windows::{
    Management::Deployment::PackageManager,
    Win32::{Foundation::*, System::Registry::*},
    core::{HSTRING, PCWSTR, PWSTR, w},
};

use crate::apps::{self, App};

struct Entry { name: String, command: String, place: String, icon: String }

fn entries() -> Vec<Entry> {
    let mut all = vec![];
    for (root, path) in [(HKEY_CURRENT_USER, w!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall")), (HKEY_LOCAL_MACHINE, w!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall")), (HKEY_LOCAL_MACHINE, w!(r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"))] {
        unsafe {
            let mut key = HKEY::default();
            if RegOpenKeyExW(root, path, None, KEY_READ, &mut key).is_err() { continue; }
            for i in 0.. {
                let mut name = [0u16; 256];
                let mut n = name.len() as u32;
                if RegEnumKeyExW(key, i, Some(PWSTR(name.as_mut_ptr())), &mut n, None, None, None, None).is_err() { break; }
                let read = |value: PCWSTR| {
                    let mut b = [0u16; 2048];
                    let mut n = size_of_val(&b) as u32;
                    RegGetValueW(key, PCWSTR(name.as_ptr()), value, RRF_RT_REG_SZ, None, Some(b.as_mut_ptr().cast()), Some(&mut n)).ok().ok()?;
                    Some(String::from_utf16_lossy(&b[..(n as usize / 2).saturating_sub(1)]))
                };
                let Some(command) = read(w!("UninstallString")).filter(|c| !c.trim().is_empty()) else { continue };
                all.push(Entry { name: read(w!("DisplayName")).unwrap_or_default(), command, place: read(w!("InstallLocation")).unwrap_or_default(), icon: read(w!("DisplayIcon")).unwrap_or_default() });
            }
            let _ = RegCloseKey(key);
        }
    }
    all
}

fn clean(path: &str) -> String { path.trim().trim_matches('"').trim_end_matches('\\').replace('/', "\\").to_lowercase() }

/// The entry of a program: its icon is the program itself, or it lies in the entry's folder, or beside the remover, or
/// it has the same name. The surest sign first.
fn belongs<'a>(all: &'a [Entry], name: &str, target: Option<&Path>) -> Option<&'a Entry> {
    let name = name.to_lowercase();
    let called = |e: &Entry| { let n = e.name.to_lowercase(); !n.is_empty() && (n == name || n.starts_with(&format!("{name} ")) || name.starts_with(&format!("{n} "))) };
    if let Some(t) = target {
        let t = clean(&t.to_string_lossy());
        let inside = |folder: &str| folder.matches('\\').count() >= 2 && t.starts_with(&format!("{folder}\\"));
        if let Some(e) = all.iter().find(|e| clean(e.icon.split(',').next().unwrap_or_default()) == t) { return Some(e); }
        let here: Vec<&Entry> = all.iter().filter(|e| inside(&clean(&e.place)) || Path::new(&split(&e.command).0).parent().is_some_and(|p| { let p = clean(&p.to_string_lossy()); !p.contains("\\windows\\") && inside(&p) })).collect();
        if let Some(e) = here.iter().find(|e| called(e)).or(here.first().filter(|_| here.len() == 1)) { return Some(e); }
    }
    all.iter().find(|e| called(e))
}

/// The program and what is handed to it.
fn split(command: &str) -> (String, String) {
    let c = command.trim();
    if let Some(rest) = c.strip_prefix('"') { let (p, a) = rest.split_once('"').unwrap_or((rest, "")); return (p.into(), a.trim().into()); }
    // Without quotes it ends with its ".exe", spaces or not.
    let end = c.to_lowercase().find(".exe").map_or_else(|| c.find(' ').unwrap_or(c.len()), |i| i + 4);
    (c[..end].into(), c[end..].trim().into())
}

/// Starts the removal; the program's own remover asks and tells the rest. `failed` when there is no way we know of.
pub fn start(app: App, elevated: bool, failed: impl FnOnce() + Send + 'static) {
    crate::util::worker("remove", move || {
        if let Some(game) = app.id.strip_prefix("steam://rungameid/") { return apps::open(&format!("steam://uninstall/{game}"), elevated); }
        let done = if let Some((family, _)) = app.id.split_once('!') { !apps::starts_nothing() && package(family).is_ok() }
        else { belongs(&entries(), &app.name, app.target.as_deref()).map(|e| split(&e.command)).map(|(p, a)| apps::start(&p, &a, elevated)).is_some() };
        if !done { failed(); }
    });
}

fn package(family: &str) -> ::windows::core::Result<()> {
    let store = PackageManager::new()?;
    // An empty name stands for the user who is signed in.
    let mut found = false;
    for p in store.FindPackagesByUserSecurityIdPackageFamilyName(&HSTRING::new(), &HSTRING::from(family))? {
        store.RemovePackageAsync(&p.Id()?.FullName()?)?.join()?;
        found = true;
    }
    if found { Ok(()) } else { Err(ERROR_NOT_FOUND.to_hresult().into()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_remover_of_a_program() {
        let e = |name: &str, command: &str, place: &str, icon: &str| Entry { name: name.into(), command: command.into(), place: place.into(), icon: icon.into() };
        let all = [
            e("Brave", r#""C:\Program Files\Brave\Application\147\Installer\setup.exe" --uninstall --system-level"#, r"C:\Program Files\Brave\Application", r"C:\Program Files\Brave\Application\brave.exe,0"),
            e("7-Zip 25.01 (x64)", r#""C:\Program Files\7-Zip\Uninstall.exe""#, r"C:\Program Files\7-Zip\", r"C:\Program Files\7-Zip\7zFM.exe"),
            e("Some Runtime", r"MsiExec.exe /X{AB-CD}", "", ""), e("Notes 2", r"C:\Tools\My Notes\unins000.exe /SILENT", "", ""),
        ];
        let find = |n: &str, t: &str| belongs(&all, n, Some(Path::new(t))).map(|e| e.name.as_str());
        assert_eq!(find("Brave", r"C:\Program Files\Brave\Application\brave.exe"), Some("Brave"));
        assert_eq!(find("7-Zip File Manager", r"C:\Program Files\7-Zip\7zFM.exe"), Some("7-Zip 25.01 (x64)"));
        assert_eq!(find("My Notes", r"C:\Tools\My Notes\notes.exe"), Some("Notes 2"));
        assert_eq!(find("Something", r"C:\Program Files\Else\else.exe"), None, "a common folder is no sign");
        assert_eq!(split(&all[3].command), (r"C:\Tools\My Notes\unins000.exe".into(), "/SILENT".into()));
        assert_eq!(split(&all[2].command), ("MsiExec.exe".into(), "/X{AB-CD}".into()));
    }

    #[test]
    fn reads_the_real_list() { assert!(entries().len() > 5); }
}
