// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! What a program offers in its menu on the taskbar: its tasks ("New private window"), lists of its own, and the files
//! opened with it last. Windows keeps them in files named after the program's id; reading them asks nobody.
use std::path::PathBuf;

use ::windows::{
    Win32::{
        Storage::EnhancedStorage::*,
        System::Com::*,
        UI::Shell::{Common::IObjectArray, PropertiesSystem::*, *},
    },
    core::{HSTRING, Interface, Result},
};

use crate::util::{known_folder, take};

#[derive(Clone, Debug, PartialEq)]
pub struct Jump { pub title: String, pub target: String, pub arguments: String }

/// Its own tasks and lists, and the files.
pub type Jumps = (Vec<Jump>, Vec<Jump>);

/// First the tasks and lists of the program, then what was opened with it, each at most `most`.
pub fn of(app: &str, most: usize) -> Jumps { (own(app).unwrap_or_default().into_iter().take(most).collect(), recent(app, most).unwrap_or_default()) }

fn recent(app: &str, most: usize) -> Result<Vec<Jump>> {
    unsafe {
        let lists: IApplicationDocumentLists = CoCreateInstance(&ApplicationDocumentLists, None, CLSCTX_INPROC_SERVER)?;
        lists.SetAppID(&HSTRING::from(app))?;
        let list: IObjectArray = lists.GetList(ADLT_RECENT, most as u32)?;
        Ok((0..list.GetCount()?).filter_map(|i| {
            let item: IShellItem = list.GetAt(i).ok()?;
            let name = |how| item.GetDisplayName(how).map(take).ok();
            let target = name(SIGDN_FILESYSPATH)?;
            // What is gone is not offered; a server is not asked, it may be asleep.
            if !target.starts_with(r"\\") && !std::path::Path::new(&target).exists() { return None; }
            Some(Jump { title: name(SIGDN_NORMALDISPLAY)?, target, arguments: String::new() })
        }).collect())
    }
}

/// The name of the file a program's lists are in: a check sum of its id in capitals.
fn file_of(app: &str) -> String {
    let mut sum = !0u64;
    for b in app.to_uppercase().encode_utf16().flat_map(u16::to_le_bytes) {
        let mut v = (sum ^ b as u64) & 0xFF;
        for _ in 0..8 { v = if v & 1 != 0 { v >> 1 ^ 0x92C6_4265_D321_39A4 } else { v >> 1 }; }
        sum = sum >> 8 ^ v;
    }
    format!("{sum:x}.customDestinations-ms")
}

fn own(app: &str) -> Option<Vec<Jump>> {
    let file: PathBuf = known_folder(&FOLDERID_Recent).ok()?.join("CustomDestinations").join(file_of(app));
    if std::fs::metadata(&file).ok()?.len() > 4 << 20 { return None; }
    let bytes = std::fs::read(file).ok()?;
    let mut out: Vec<Jump> = vec![];
    // One shell link behind the other, each after the class it is read with.
    for at in links(&bytes) {
        if let Ok(Some(j)) = unsafe { link(&bytes[at..]) } && !out.contains(&j) { out.push(j); }
    }
    Some(out)
}

/// Where a shell link begins: the length of its head, then its class.
fn links(bytes: &[u8]) -> Vec<usize> {
    const HEAD: [u8; 20] = [0x4C, 0, 0, 0, 0x01, 0x14, 0x02, 0, 0, 0, 0, 0, 0xC0, 0, 0, 0, 0, 0, 0, 0x46];
    bytes.windows(HEAD.len()).enumerate().filter(|w| w.1 == HEAD).map(|w| w.0).take(64).collect()
}

unsafe fn link(bytes: &[u8]) -> Result<Option<Jump>> {
    unsafe {
        let stream = SHCreateMemStream(Some(bytes)).ok_or_else(::windows::core::Error::empty)?;
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.cast::<IPersistStream>()?.Load(&stream)?;
        let about: IPropertyStore = link.cast()?;
        if about.GetValue(&PKEY_AppUserModel_IsDestListSeparator).is_ok_and(|v| v.to_string() == "-1" || v.to_string() == "1") { return Ok(None); }
        let text = |f: &dyn Fn(&mut [u16]) -> Result<()>| { let mut b = vec![0u16; 2048]; f(&mut b).ok().map(|_| String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(0)])).unwrap_or_default() };
        let title = about.GetValue(&PKEY_Title).map(|v| v.to_string()).unwrap_or_default();
        let title = if title.starts_with('@') { let from = HSTRING::from(&title); text(&|b| SHLoadIndirectString(&from, b, None)) } else { title };
        let title = if title.is_empty() { text(&|b| link.GetDescription(b)) } else { title };
        let target = text(&|b| link.GetPath(b, std::ptr::null_mut(), 0));
        let arguments = text(&|b| link.GetArguments(b));
        Ok((!title.is_empty() && !target.is_empty()).then_some(Jump { title, target, arguments }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_of_a_list() {
        // Known from every Windows: Explorer's own.
        assert_eq!(file_of("Microsoft.Windows.Explorer"), "f01b4d95cf55d32a.customDestinations-ms");
        assert_eq!(links(&[0; 100]), Vec::<usize>::new());
    }

    /// Only counts, names nothing: `cargo test -p zei-shell -- --ignored --nocapture jumps`.
    #[test]
    #[ignore]
    fn lists_of_this_pc() {
        unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); }
        for a in crate::apps::load() {
            let t = std::time::Instant::now();
            let (own, recent) = of(&a.id, 8);
            if own.len() + recent.len() > 0 { println!("{}: {} of its own, {} files, {:?}", a.name, own.len(), recent.len(), t.elapsed()); }
        }
    }
}
