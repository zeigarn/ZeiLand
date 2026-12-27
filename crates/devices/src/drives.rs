// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! USB sticks, USB disks and memory cards as they are plugged in or taken out. Windows tells every top-level window
//! when a drive letter comes or goes (WM_DEVICECHANGE with a volume), so nothing is polled. Network drives, drive
//! letters made with "subst" and disks built into the PC (a BitLocker drive unlocked, say) are left out.
use std::{
    fs::OpenOptions,
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    sync::{
        Arc, Mutex,
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    time::{Duration, Instant},
};

use windows::{
    Win32::{
        Devices::DeviceAndDriverInstallation::*,
        Foundation::HANDLE,
        Storage::FileSystem::*,
        System::{
            Diagnostics::Debug::{SEM_FAILCRITICALERRORS, SetThreadErrorMode},
            IO::DeviceIoControl,
            Ioctl::{GUID_DEVINTERFACE_DISK, IOCTL_STORAGE_GET_DEVICE_NUMBER, STORAGE_DEVICE_NUMBER},
        },
        UI::WindowsAndMessaging::*,
    },
    core::HSTRING,
};
use zei_core::Sink;

use crate::sys::{interfaces, lock, text, thread, until};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drive {
    /// "E:\"
    pub root: String,
    /// Its name; may be empty.
    pub label: String,
    pub free: u64,
    pub total: u64,
    /// False for a card reader, say: the card is just taken out.
    pub can_eject: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ejected {
    Done,
    /// An app has a file open on it: the drive stays.
    InUse,
    Failed,
}

#[derive(Clone, Debug)]
pub enum Event {
    Arrived(Drive),
    /// Taken out or ejected: its root.
    Removed(String),
    /// The answer to `eject`.
    Ejected(String, Ejected),
    /// The list, or a reading in it, changed.
    Changed,
}

enum Msg { Came(char), Gone(char), Refresh, Quit }

pub struct Drives { orders: Sender<Msg>, list: Arc<Mutex<Vec<Drive>>>, sink: Sink<Event> }

impl Drives {
    pub fn start(sink: Sink<Event>) -> Drives {
        let (orders, inbox) = channel();
        let list = Arc::new(Mutex::default());
        let (l, s) = (list.clone(), sink.clone());
        thread("drives", move || watch(&inbox, &l, &s));
        Drives { orders, list, sink }
    }

    /// Every message of a hidden top-level window.
    pub fn message(&self, msg: u32, wparam: usize, lparam: isize) {
        if msg != WM_DEVICECHANGE || lparam == 0 { return; }
        let came = match wparam as u32 { DBT_DEVICEARRIVAL => true, DBT_DEVICEREMOVECOMPLETE => false, _ => return };
        // The structure is only there during the message; every kind of it begins with this header.
        let volume = unsafe {
            if (*(lparam as *const DEV_BROADCAST_HDR)).dbch_devicetype != DBT_DEVTYP_VOLUME { return; }
            &*(lparam as *const DEV_BROADCAST_VOLUME)
        };
        if volume.dbcv_flags.0 & DBTF_NET.0 != 0 { return; }
        for letter in letters(volume.dbcv_unitmask) { let _ = self.orders.send(if came { Msg::Came(letter) } else { Msg::Gone(letter) }); }
    }

    /// The removable drives there are now.
    pub fn list(&self) -> Vec<Drive> { lock(&self.list).clone() }

    /// Reads the free space again (Windows doesn't tell when it changes).
    pub fn refresh(&self) { let _ = self.orders.send(Msg::Refresh); }

    /// Safely removes the drive, as the taskbar does; `Event::Ejected` has the answer.
    pub fn eject(&self, root: &str) {
        let (root, sink) = (root.to_string(), self.sink.clone());
        // Its own thread: Windows may take seconds to ask every program.
        thread("eject", move || { let answer = eject(&root); sink(Event::Ejected(root, answer)); });
    }
}

impl Drop for Drives { fn drop(&mut self) { let _ = self.orders.send(Msg::Quit); } }

fn letters(mask: u32) -> impl Iterator<Item = char> { (0..26).filter(move |i| mask & 1 << i != 0).map(|i| (b'A' + i) as char) }

fn watch(inbox: &Receiver<Msg>, list: &Mutex<Vec<Drive>>, sink: &Sink<Event>) {
    // An empty card reader must not raise "there is no disk in the drive".
    let _ = unsafe { SetThreadErrorMode(SEM_FAILCRITICALERRORS, None) };
    let read_all = || -> Vec<Drive> { letters(unsafe { GetLogicalDrives() }).filter_map(read).collect() };
    let put = |now: Vec<Drive>| {
        let news = { let mut list = lock(list); let news = *list != now; *list = now; news };
        if news { sink(Event::Changed); }
    };
    put(read_all());
    // Drives that came but couldn't be read yet: when to try again, and how often still.
    let mut pending: Vec<(Instant, char, u8)> = Vec::new();
    loop {
        match inbox.recv_timeout(until(pending.iter().map(|p| p.0).min())) {
            Ok(Msg::Came(letter)) => { pending.retain(|p| p.1 != letter); pending.push((Instant::now(), letter, 3)); }
            Ok(Msg::Gone(letter)) => {
                pending.retain(|p| p.1 != letter);
                let root = format!("{letter}:\\");
                let mut now = lock(list).clone();
                let many = now.len();
                now.retain(|d| d.root != root);
                if now.len() < many { put(now); sink(Event::Removed(root)); }
            }
            Ok(Msg::Refresh) => put(read_all()),
            Ok(Msg::Quit) | Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {}
        }
        for (at, letter, tries) in std::mem::take(&mut pending) {
            if at > Instant::now() { pending.push((at, letter, tries)); continue; }
            match read(letter) {
                Some(drive) => {
                    let mut now = lock(list).clone();
                    now.retain(|d| d.root != drive.root);
                    now.push(drive.clone());
                    now.sort_by(|a, b| a.root.cmp(&b.root));
                    put(now);
                    sink(Event::Arrived(drive));
                }
                // A freshly plugged drive can take a moment to be readable.
                None if tries > 1 => pending.push((Instant::now() + Duration::from_millis(700), letter, tries - 1)),
                None => {}
            }
        }
    }
}

const REMOVABLE: u32 = 2;
const FIXED: u32 = 3;

fn read(letter: char) -> Option<Drive> {
    let root = format!("{letter}:\\");
    let name = HSTRING::from(&root);
    unsafe {
        let kind = GetDriveTypeW(&name);
        if !matches!(kind, REMOVABLE | FIXED) || substituted(letter) { return None; }
        let can_eject = removable_device(letter).is_some();
        if kind == FIXED && !can_eject { return None; }
        let (mut label, mut free, mut total) = ([0u16; 261], 0, 0);
        GetVolumeInformationW(&name, Some(&mut label), None, None, None, None).ok()?;
        GetDiskFreeSpaceExW(&name, Some(&mut free), Some(&mut total), None).ok()?;
        Some(Drive { root, label: text(&label), free, total, can_eject })
    }
}

/// A letter made with "subst" points at a folder ("\??\C:\..."), not at a device.
fn substituted(letter: char) -> bool {
    let mut target = [0u16; 1024];
    unsafe { QueryDosDeviceW(&HSTRING::from(format!("{letter}:")), Some(&mut target)) > 0 && text(&target).starts_with(r"\??\") }
}

/// From the drive letter to its disk, then up to the device that can be removed (a USB stick, a USB disk), which is
/// asked to go, a few times: a first veto often clears.
fn eject(root: &str) -> Ejected {
    let Some(device) = root.chars().next().and_then(removable_device) else { return Ejected::Failed };
    for attempt in 0..3 {
        if attempt > 0 { std::thread::sleep(Duration::from_millis(400)); }
        // With room for the name of who refused, Windows shows no message of its own.
        let (mut veto, mut name) = (PNP_VETO_TYPE::default(), [0u16; 260]);
        let asked = unsafe { CM_Request_Device_EjectW(device, Some(&mut veto), Some(&mut name), 0) };
        if asked == CR_SUCCESS && veto == PNP_VetoTypeUnknown { return Ejected::Done; }
    }
    Ejected::InUse
}

/// The disk of this letter, or the nearest device above it that Windows can remove; None for a disk built into the PC.
fn removable_device(letter: char) -> Option<u32> {
    let volume = device_number(&format!(r"\\.\{letter}:"))?;
    let (_, mut node) = interfaces(&GUID_DEVINTERFACE_DISK).into_iter().find(|(path, _)| device_number(path) == Some(volume))?;
    for _ in 0..4 {
        let (mut status, mut problem) = Default::default();
        unsafe {
            if CM_Get_DevNode_Status(&mut status, &mut problem, node, 0) == CR_SUCCESS && status.0 & DN_REMOVABLE.0 != 0 { return Some(node); }
            let child = node;
            if CM_Get_Parent(&mut node, child, 0) != CR_SUCCESS { return None; }
        }
    }
    None
}

/// The storage device number of a volume or disk: its type and which disk it is.
fn device_number(path: &str) -> Option<(u32, u32)> {
    let file = OpenOptions::new().access_mode(0).open(path).ok()?;
    let mut number = STORAGE_DEVICE_NUMBER::default();
    unsafe {
        DeviceIoControl(HANDLE(file.as_raw_handle()), IOCTL_STORAGE_GET_DEVICE_NUMBER, None, 0, Some((&raw mut number).cast()),
            size_of::<STORAGE_DEVICE_NUMBER>() as u32, Some(&mut 0), None).ok()?;
    }
    Some((number.DeviceType, number.DeviceNumber))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mask() { assert_eq!(letters(1 << 4 | 1 << 25 | 1).collect::<String>(), "AEZ"); }

    #[test]
    fn messages() {
        let (orders, inbox) = channel();
        let drives = Drives { orders, list: Arc::default(), sink: Arc::new(|_| {}) };
        let volume = |kind, flags| DEV_BROADCAST_VOLUME { dbcv_size: size_of::<DEV_BROADCAST_VOLUME>() as u32, dbcv_devicetype: kind, dbcv_unitmask: 1 << 4 | 1 << 5, dbcv_flags: flags, ..Default::default() };
        let send = |msg, what: u32, v: &DEV_BROADCAST_VOLUME| drives.message(msg, what as usize, &raw const *v as isize);
        let usb = volume(DBT_DEVTYP_VOLUME.0, Default::default());
        send(WM_DEVICECHANGE, DBT_DEVICEARRIVAL, &usb);
        send(WM_DEVICECHANGE, DBT_DEVICEREMOVECOMPLETE, &usb);
        send(WM_DEVICECHANGE, DBT_DEVICEARRIVAL, &volume(DBT_DEVTYP_VOLUME.0, DBTF_NET)); // a network drive
        send(WM_DEVICECHANGE, DBT_DEVICEARRIVAL, &volume(DBT_DEVTYP_DEVICEINTERFACE.0, Default::default()));
        send(WM_DEVICECHANGE, 7, &usb); // DBT_DEVNODES_CHANGED
        send(WM_INPUT, DBT_DEVICEARRIVAL, &usb);
        drives.message(WM_DEVICECHANGE, DBT_DEVICEARRIVAL as usize, 0);
        let got: String = inbox.try_iter().map(|m| match m { Msg::Came(c) => format!("+{c}"), Msg::Gone(c) => format!("-{c}"), _ => "?".into() }).collect();
        assert_eq!(got, "+E+F-E-F");
    }

    #[test]
    fn disk_of_windows() {
        // Read-only: the system drive has a disk, and it can't be ejected.
        let letter = std::env::var("SystemDrive").unwrap().chars().next().unwrap();
        assert!(device_number(&format!(r"\\.\{letter}:")).is_some());
        assert!(!substituted(letter));
        assert_eq!(removable_device(letter), None);
        assert_eq!(read(letter), None);
    }
}
