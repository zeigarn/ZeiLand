// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! The picture a program gives with a notification, mostly of the person who wrote. Windows' own interface leaves it
//! out, but it stands in the list Windows keeps on this computer. Of that list only the notifications already shown are
//! looked up, and of those only the address of the picture; nothing is ever fetched from the network for it.
use std::{ffi::{CString, c_char, c_int, c_void}, path::PathBuf, sync::OnceLock};

use windows::{Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW}, core::{PCSTR, s, w}};
use zei_core::Pixels;

const MOST: u32 = 112;

pub fn picture(id: u32, app_id: &str) -> Option<Pixels> {
    let path = place(&image(&payload(&list()?, id)?)?, app_id)?;
    // A picture of a face is small; whatever is larger is something else.
    if std::fs::metadata(&path).ok()?.len() > 8 << 20 { return None; }
    Some(crate::picture::decode(&std::fs::read(path).ok()?, MOST).ok()?.0)
}

fn list() -> Option<PathBuf> { Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"Microsoft\Windows\Notifications\wpndatabase.db")).filter(|p| p.is_file()) }

/// The address of the picture that stands for the sender.
fn image(xml: &str) -> Option<String> {
    xml.split("<image").skip(1).find_map(|t| {
        let tag = t.split('>').next()?;
        if !attribute(tag, "placement")?.eq_ignore_ascii_case("appLogoOverride") { return None; }
        attribute(tag, "src").filter(|s| !s.is_empty())
    })
}
fn attribute(tag: &str, name: &str) -> Option<String> {
    let mut rest = tag;
    while let Some(i) = rest.find(name) {
        let (before, after) = (rest[..i].chars().next_back(), rest[i + name.len()..].trim_start());
        rest = &rest[i + name.len()..];
        if before.is_some_and(|c| !c.is_whitespace()) { continue; }
        let Some(v) = after.strip_prefix('=').map(str::trim_start) else { continue };
        let q = v.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        let v = v[1..].split(q).next()?;
        return Some(v.replace("&quot;", "\"").replace("&apos;", "'").replace("&#39;", "'").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&"));
    }
    None
}

/// The file behind it. Pictures of the web are left where they are.
fn place(src: &str, app_id: &str) -> Option<PathBuf> {
    let plain = |s: &str| -> String {
        let (b, mut out, mut i) = (s.as_bytes(), vec![], 0);
        while i < b.len() { match s.get(i + 1..i + 3).filter(|_| b[i] == b'%').and_then(|h| u8::from_str_radix(h, 16).ok()) { Some(c) => { out.push(c); i += 3; } None => { out.push(b[i]); i += 1; } } }
        String::from_utf8_lossy(&out).replace('/', "\\")
    };
    let lower = src.to_ascii_lowercase();
    if let Some(rest) = lower.strip_prefix("file:").map(|r| &src[src.len() - r.len()..]) { return local(PathBuf::from(plain(rest.trim_start_matches('/')))); }
    if lower.starts_with("ms-appdata:") {
        let rest = plain(src["ms-appdata:".len()..].trim_start_matches('/'));
        let (kind, rest) = rest.split_once('\\')?;
        let kind = match kind.to_ascii_lowercase().as_str() { "local" => "LocalState", "temp" => "TempState", "roaming" => "RoamingState", _ => return None };
        let family = app_id.split('!').next().filter(|f| f.contains('_') && !f.contains(['\\', '/']))?;
        if rest.split('\\').any(|p| p == "..") { return None; }
        return local(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Packages").join(family).join(kind).join(rest));
    }
    if src.as_bytes().get(1) == Some(&b':') { return local(PathBuf::from(src.replace('/', "\\"))); }
    None
}
/// On a drive of this computer: a share would be asked over the network.
fn local(p: PathBuf) -> Option<PathBuf> { let s = p.to_string_lossy(); let b = s.as_bytes(); (b.len() > 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\').then_some(()).map(|_| p.clone()) }

// ---- The list ----

type Handle = *mut c_void;
struct Sqlite {
    open: unsafe extern "system" fn(*const c_char, *mut Handle, c_int, *const c_char) -> c_int,
    close: unsafe extern "system" fn(Handle) -> c_int,
    wait: unsafe extern "system" fn(Handle, c_int) -> c_int,
    prepare: unsafe extern "system" fn(Handle, *const c_char, c_int, *mut Handle, *mut *const c_char) -> c_int,
    bind: unsafe extern "system" fn(Handle, c_int, i64) -> c_int,
    step: unsafe extern "system" fn(Handle) -> c_int,
    blob: unsafe extern "system" fn(Handle, c_int) -> *const u8,
    bytes: unsafe extern "system" fn(Handle, c_int) -> c_int,
    end: unsafe extern "system" fn(Handle) -> c_int,
}

/// Windows brings its own.
fn sqlite() -> Option<&'static Sqlite> {
    static S: OnceLock<Option<Sqlite>> = OnceLock::new();
    S.get_or_init(|| unsafe {
        let m = LoadLibraryExW(w!("winsqlite3.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        let f = |n: PCSTR| GetProcAddress(m, n);
        macro_rules! get { ($n:literal) => { std::mem::transmute(f(s!($n))?) } }
        Some(Sqlite { open: get!("sqlite3_open_v2"), close: get!("sqlite3_close_v2"), wait: get!("sqlite3_busy_timeout"), prepare: get!("sqlite3_prepare_v2"), bind: get!("sqlite3_bind_int64"), step: get!("sqlite3_step"),
            blob: get!("sqlite3_column_blob"), bytes: get!("sqlite3_column_bytes"), end: get!("sqlite3_finalize") })
    }).as_ref()
}

fn payload(list: &std::path::Path, id: u32) -> Option<String> {
    const READ_ONLY: c_int = 1;
    const ROW: c_int = 100;
    let q = sqlite()?;
    let path = CString::new(list.to_string_lossy().as_bytes()).ok()?;
    unsafe {
        let mut db = std::ptr::null_mut();
        let ok = (q.open)(path.as_ptr(), &mut db, READ_ONLY, std::ptr::null()) == 0;
        let mut found = None;
        if ok {
            (q.wait)(db, 200);
            let mut ask = std::ptr::null_mut();
            if (q.prepare)(db, c"SELECT Payload FROM Notification WHERE Id = ?1".as_ptr(), -1, &mut ask, std::ptr::null_mut()) == 0 {
                (q.bind)(ask, 1, id as i64);
                if (q.step)(ask) == ROW {
                    let (p, n) = ((q.blob)(ask, 0), (q.bytes)(ask, 0));
                    if !p.is_null() && n > 0 { found = Some(text(std::slice::from_raw_parts(p, n as usize))); }
                }
            }
            if !ask.is_null() { (q.end)(ask); }
        }
        if !db.is_null() { (q.close)(db); }
        found
    }
}
fn text(b: &[u8]) -> String {
    if b.get(1) == Some(&0) { String::from_utf16_lossy(&b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect::<Vec<_>>()) } else { String::from_utf8_lossy(b).into_owned() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        let xml = r#"<toast><visual><binding template="ToastGeneric"><text>Hi &lt;image</text><image placement='hero' src='C:\a.png'/><image id="1" hint-crop="circle" src="C:\Users\a&amp;b\Temp\1.png" placement="appLogoOverride" /></binding></visual></toast>"#;
        assert_eq!(image(xml).as_deref(), Some(r"C:\Users\a&b\Temp\1.png"));
        assert!(image("<toast><image src='a.png'/></toast>").is_none() && image("").is_none());
        let at = |s: &str| place(s, "Whats.App_x1!App").map(|p| p.to_string_lossy().into_owned());
        assert_eq!(at("file:///C:/a%20b/ş.png").as_deref(), Some(r"C:\a b\ş.png"));
        assert_eq!(at(r"C:/x/1.png").as_deref(), Some(r"C:\x\1.png"));
        assert!(at("ms-appdata:///local/p/1.jpg").unwrap().ends_with(r"\Packages\Whats.App_x1\LocalState\p\1.jpg"));
        for no in ["https://a.b/1.png", "ms-appx:///a.png", r"\\server\a.png", "file://server/a.png", "ms-appdata:///local/../../x.png", ""] { assert!(at(no).is_none(), "{no}"); }
    }

    /// With the real list; says only numbers.
    #[test]
    #[ignore]
    fn of_this_pc() {
        let l = list().unwrap();
        let t = std::time::Instant::now();
        let (mut there, mut with, mut read) = (0, 0, 0);
        let mut kinds = std::collections::BTreeMap::<String, u32>::new();
        for id in 1..6000u32 { if let Some(x) = payload(&l, id) { there += 1; if let Some(i) = image(&x) { with += 1; *kinds.entry(i.split_once(":").map_or("other", |k| k.0).to_lowercase()).or_default() += 1; if place(&i, "a_b!c").is_some_and(|p| p.is_file()) { read += 1; } } } if t.elapsed().as_secs() > 20 { break; } }
        println!("{kinds:?} {there} in the list, {with} with a picture of the sender, {read} of them files, in {:?}", t.elapsed());
    }
}
