// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Downloads finishing in the Downloads folder. Browsers write a download under a temporary name (Chrome, Edge,
//! Brave, Opera, Vivaldi: ".crdownload"; Firefox: ".part") and give it its own name once it is complete: that rename
//! is the moment. Windows reports it (ReadDirectoryChangesW), so nothing is polled and nothing runs while nothing is
//! downloaded. Files saved there any other way (an app saving a document) are left alone.
use std::{
    fs::OpenOptions,
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    path::{Path, PathBuf},
    sync::Arc,
};

use windows::Win32::{
    Foundation::{HANDLE, WAIT_OBJECT_0},
    Storage::FileSystem::*,
    System::{
        Com::CoTaskMemFree,
        IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED},
        Threading::WaitForMultipleObjects,
    },
    UI::Shell::{FOLDERID_Downloads, KF_FLAG_DEFAULT, SHGetKnownFolderPath},
};
use zei_core::Sink;

use crate::sys::{Signal, thread};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finished { pub path: PathBuf, pub size: u64 }

/// Watches as long as it exists.
pub struct Downloads { stop: Arc<Signal> }

impl Downloads {
    pub fn start(sink: Sink<Finished>) -> Downloads {
        let stop = Arc::new(Signal::lasting());
        let s = stop.clone();
        thread("downloads", move || if let Some(folder) = folder() { watch(&folder, &s, &sink); });
        Downloads { stop }
    }
}

impl Drop for Downloads { fn drop(&mut self) { self.stop.set(); } }

/// The user's Downloads folder, wherever it has been moved.
pub fn folder() -> Option<PathBuf> {
    unsafe {
        let path = SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None).ok()?;
        let folder = path.to_string().ok();
        CoTaskMemFree(Some(path.0.cast()));
        folder.map(PathBuf::from)
    }
}

fn watch(folder: &Path, stop: &Signal, sink: &Sink<Finished>) {
    let shared = (FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE).0;
    let Ok(dir) = OpenOptions::new().access_mode(FILE_LIST_DIRECTORY.0).share_mode(shared)
        .custom_flags((FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED).0).open(folder) else { return };
    let handle = HANDLE(dir.as_raw_handle());
    let ready = Signal::lasting();
    let mut buffer = vec![0u32; 4096]; // u32s: the entries are aligned to them
    let mut old = None;
    loop {
        let mut state = OVERLAPPED { hEvent: ready.raw(), ..Default::default() };
        let mut length = 0;
        unsafe {
            let size = size_of_val(&buffer[..]) as u32;
            if ReadDirectoryChangesW(handle, buffer.as_mut_ptr().cast(), size, false, FILE_NOTIFY_CHANGE_FILE_NAME, None, Some(&mut state), None).is_err() { return; }
            let woke = WaitForMultipleObjects(&[stop.raw(), ready.raw()], false, u32::MAX);
            if woke == WAIT_OBJECT_0 { let _ = CancelIoEx(handle, Some(&state)); }
            let done = GetOverlappedResult(handle, &state, &mut length, true);
            if woke == WAIT_OBJECT_0 || done.is_err() { return; }
        }
        // Nothing in it when more happened at once than there is room for; that much is no download finishing.
        let bytes: Vec<u8> = buffer.iter().flat_map(|w| w.to_le_bytes()).take(length as usize).collect();
        for name in finished(&bytes, &mut old) {
            let path = folder.join(name);
            let size = path.metadata().map_or(0, |m| m.len());
            sink(Finished { path, size });
        }
    }
}

/// The names in a list of FILE_NOTIFY_INFORMATION that were given to a complete download. `old` keeps a name whose
/// new one comes in the next list.
fn finished(mut list: &[u8], old: &mut Option<String>) -> Vec<String> {
    let mut found = Vec::new();
    while let Some((head, rest)) = list.split_at_checked(12) {
        let field = |i: usize| u32::from_le_bytes(head[i..i + 4].try_into().unwrap());
        let Some(name) = rest.get(..field(8) as usize) else { break };
        let name = String::from_utf16_lossy(&name.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect::<Vec<_>>());
        match FILE_ACTION(field(4)) {
            FILE_ACTION_RENAMED_OLD_NAME => *old = Some(name),
            FILE_ACTION_RENAMED_NEW_NAME => if old.take().is_some_and(|o| partial(&o)) && !partial(&name) { found.push(name); },
            _ => {}
        }
        match list.get(field(0) as usize..) { Some(next) if field(0) > 0 => list = next, _ => break }
    }
    found
}

fn partial(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    [".crdownload", ".part", ".partial", ".opdownload"].iter().any(|e| name.ends_with(e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::mpsc::channel, time::Duration};

    fn list(items: &[(FILE_ACTION, &str)]) -> Vec<u8> {
        let mut out = Vec::new();
        for (i, (action, name)) in items.iter().enumerate() {
            let name: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
            let size = (12 + name.len()).next_multiple_of(4);
            let next = if i + 1 < items.len() { size as u32 } else { 0 };
            for field in [next, action.0, name.len() as u32] { out.extend(field.to_le_bytes()); }
            out.extend(name);
            out.resize(out.len().next_multiple_of(4), 0);
        }
        out
    }

    #[test]
    fn renames() {
        let (o, n) = (FILE_ACTION_RENAMED_OLD_NAME, FILE_ACTION_RENAMED_NEW_NAME);
        let mut old = None;
        let all = list(&[(FILE_ACTION_ADDED, "Unconfirmed 1.crdownload"), (o, "Unconfirmed 1.crdownload"), (n, "\u{131}\u{15f}.zip"), (o, "a.txt"), (n, "b.txt"),
            (o, "x.tmp.part"), (n, "x.partial"), (o, "Film.PART"), (n, "Film.mkv"), (n, "stray.zip")]);
        assert_eq!(finished(&all, &mut old), ["\u{131}\u{15f}.zip", "Film.mkv"]);
        assert!(finished(&list(&[(o, "y.crdownload")]), &mut old).is_empty());
        assert_eq!(finished(&list(&[(n, "y.iso")]), &mut old), ["y.iso"]);
        assert!(finished(&[], &mut old).is_empty() && finished(&[1, 2, 3], &mut old).is_empty());
    }

    #[test]
    fn a_real_folder() {
        let folder = std::env::temp_dir().join(format!("zei-devices-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (tx, rx) = channel();
        let stop = Arc::new(Signal::lasting());
        let (s, f) = (stop.clone(), folder.clone());
        let watcher = std::thread::spawn(move || watch(&f, &s, &(Arc::new(move |e| { let _ = tx.send(e); }) as Sink<Finished>)));
        std::thread::sleep(Duration::from_millis(200));
        for (from, to) in [("a.crdownload", "a.zip"), ("b.txt", "c.txt"), ("d.part", "d.mkv")] {
            std::fs::write(folder.join(from), b"12345").unwrap();
            std::fs::rename(folder.join(from), folder.join(to)).unwrap();
        }
        let found: Vec<_> = (0..2).map(|_| rx.recv_timeout(Duration::from_secs(3)).unwrap()).collect();
        assert_eq!(found, ["a.zip", "d.mkv"].map(|n| Finished { path: folder.join(n), size: 5 }));
        stop.set();
        watcher.join().unwrap();
        assert!(rx.try_recv().is_err());
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
