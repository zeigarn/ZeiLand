// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! What was opened lately: Windows leaves a link to each such file in the Recent folder.
use std::{collections::HashSet, fs, path::{Path, PathBuf}, time::SystemTime};

use windows::{
    Win32::{
        Storage::FileSystem::GetDriveTypeW,
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile, STGM_READ},
        UI::Shell::{FOLDERID_Recent, IShellLinkW, ShellLink},
    },
    core::{HSTRING, Interface},
};

use super::Hit;
use crate::sys::{known_folder, text};

const DRIVE_REMOTE: u32 = 4;

/// The files opened last, the latest first; only those that are still there. Folders are left out, and so is what lies
/// on the network: a server that is off would be waited for.
pub fn recent(limit: usize) -> Vec<Hit> {
    let Some(folder) = known_folder(&FOLDERID_Recent) else { return vec![] };
    let mut links: Vec<(SystemTime, PathBuf)> = fs::read_dir(folder).into_iter().flatten().flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path()))).collect();
    links.sort_by(|a, b| b.cmp(a));
    let mut seen = HashSet::new();
    links.iter().filter_map(|(_, link)| {
        let path = target(link)?;
        if remote(&path) || !seen.insert(path.to_string_lossy().to_lowercase()) { return None; }
        let about = path.metadata().ok().filter(|m| m.is_file())?;
        Some(Hit::new(path, about.modified().ok(), about.len(), false))
    }).take(limit).collect()
}

fn remote(path: &Path) -> bool {
    let p = path.to_string_lossy();
    p.starts_with(r"\\") || p.get(..3).is_none_or(|root| unsafe { GetDriveTypeW(&HSTRING::from(root)) } == DRIVE_REMOTE)
}

/// Where a link leads, as it is written in it: nothing is searched for.
fn target(link: &Path) -> Option<PathBuf> {
    unsafe {
        let shell: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        shell.cast::<IPersistFile>().ok()?.Load(&HSTRING::from(link), STGM_READ).ok()?;
        let mut b = [0u16; 1024];
        shell.GetPath(&mut b, std::ptr::null_mut(), 0).ok()?;
        let path = text(&b);
        (!path.is_empty()).then(|| PathBuf::from(path))
    }
}
