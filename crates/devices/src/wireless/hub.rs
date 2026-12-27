// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Every other brand, through BatteryHub (https://github.com/krisgfx9/Wireless-Device-Battery-Monitor, GPL-3.0): a
//! separate program shipped next to ZeiLand that knows about a hundred brands' receivers, and only asks them
//! questions too. "BatteryHub.exe --json" looks once, prints what it found and quits; it is run only when the
//! devices are asked anyway (the island opens, every ten minutes, a receiver plugged in), at low priority. Devices
//! spoken to directly are left out of its list (`is_copy`).
use std::{
    collections::HashSet,
    io::Read,
    os::windows::{io::AsRawHandle, process::CommandExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Arc,
};

use windows::Win32::{
    Foundation::{HANDLE, WAIT_OBJECT_0},
    System::Threading::{BELOW_NORMAL_PRIORITY_CLASS, CREATE_NO_WINDOW, WaitForMultipleObjects},
};

use super::{Device, Kind, Reporter, link::Order, names};
use crate::sys::Mail;

pub const PREFIX: &str = "batteryhub:";
const TIMEOUT_MS: u32 = 20_000;

/// The copy shipped next to the program, if there is one.
pub fn find() -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.parent()?.join("BatteryHub").join("BatteryHub.exe")).filter(|p| p.is_file())
}

/// BatteryHub's entry for a device that one of our own receivers already shows. The others come with their receiver's
/// USB ID ("1B1C:2A08").
pub fn is_copy<'a>(device: &Device, others: impl IntoIterator<Item = (&'a Device, &'a str)>) -> bool {
    let Some(key) = device.id.strip_prefix(PREFIX) else { return false };
    others.into_iter().any(|(own, usb)| {
        if own.id.starts_with(PREFIX) || own.kind != device.kind { return false; }
        // Some of its drivers have a name of their own for the device, but the receiver's ID in the key.
        !usb.is_empty() && key.to_ascii_uppercase().contains(usb) || if own.name.is_empty() {
            // The SONiX keyboard receivers don't name the keyboard; BatteryHub's drivers for them do.
            own.id.starts_with("sonix:") && ["sonix:", "aula:", "via:"].iter().any(|p| key.starts_with(p))
        } else { device.name.to_lowercase().contains(&own.name.to_lowercase()) }
    })
}

/// Looks whenever it is told to, until it is closed; `looked` after each look.
pub fn run(exe: &Path, mail: &Arc<Mail<Order>>, reporter: &Reporter, looked: impl Fn()) {
    let mut found = HashSet::new();
    let mut broken = false;
    loop {
        // Orders that came while it was looking are met by one more look at most.
        let mut look = false;
        while let Some(order) = mail.take() {
            match order { Order::Refresh => look = true, Order::Watch(_) => {}, Order::Close => return }
        }
        if !look { unsafe { WaitForMultipleObjects(&[mail.signal.raw()], false, u32::MAX) }; continue; }
        if !broken {
            match ask(exe, mail) {
                Ok(Some(devices)) => {
                    let now: HashSet<String> = devices.iter().map(|d| d.id.clone()).collect();
                    for device in devices { reporter.report(device); }
                    for gone in found.difference(&now) { reporter.remove(gone); }
                    found = now;
                }
                Ok(None) => {}
                Err(_) => broken = true, // blocked or missing: not tried again until the next start
            }
        }
        looked();
    }
}

/// None when it printed nothing useful, took too long, or was cut short by an order to close.
fn ask(exe: &Path, mail: &Mail<Order>) -> std::io::Result<Option<Vec<Device>>> {
    let mut child = Command::new(exe).arg("--json").current_dir(exe.parent().unwrap_or(Path::new(".")))
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW.0 | BELOW_NORMAL_PRIORITY_CLASS.0).spawn()?;
    let mut output = child.stdout.take().unwrap();
    // Read on the side: a full pipe would keep it from ending.
    let reader = std::thread::spawn(move || { let mut text = Vec::new(); let _ = output.read_to_end(&mut text); text });
    let process = HANDLE(child.as_raw_handle());
    let mut ended = unsafe { WaitForMultipleObjects(&[process, mail.signal.raw()], false, TIMEOUT_MS) };
    if ended.0 == WAIT_OBJECT_0.0 + 1 {
        // An order came. Only closing cuts the look short; the others are met afterwards.
        mail.signal.set();
        let patience = if mail.any(|o| matches!(o, Order::Close)) { 0 } else { TIMEOUT_MS };
        ended = unsafe { WaitForMultipleObjects(&[process], false, patience) };
    }
    let done = ended == WAIT_OBJECT_0;
    if !done { let _ = child.kill(); }
    let _ = child.wait();
    let text = reader.join().unwrap_or_default();
    Ok(if done { parse(&text) } else { None })
}

fn parse(json: &[u8]) -> Option<Vec<Device>> {
    let list: serde_json::Value = serde_json::from_slice(json.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(json)).ok()?;
    Some(list.as_array()?.iter().filter_map(|item| {
        let text = |name: &str| item[name].as_str().unwrap_or("");
        let flag = |name: &str| item[name].as_bool().unwrap_or(false);
        if text("key").is_empty() { return None; }
        Some(Device {
            id: format!("{PREFIX}{}", text("key")),
            name: names::without_receiver(text("name")),
            kind: match text("kind") { "mouse" => Kind::Mouse, "keyboard" => Kind::Keyboard, "headset" => Kind::Headset, _ => Kind::Other },
            connected: flag("connected"),
            battery: item["percent"].as_i64().filter(|p| (0..=100).contains(p)).map(|p| p as u8),
            charging: flag("charging"),
        })
    }).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(id: &str, name: &str, kind: Kind) -> Device { Device { id: id.into(), name: name.into(), kind, ..Default::default() } }

    #[test]
    fn output() {
        let json = br#"[{"key":"razer:1","name":"Razer Viper Receiver","kind":"mouse","connected":true,"percent":71,"charging":false},
            {"key":"x","percent":-1,"kind":"pen"},{"name":"no key"},{"key":7}]"#;
        let found = parse(json).unwrap();
        assert_eq!(found.len(), 2);
        assert_eq!(found[0], Device { id: "batteryhub:razer:1".into(), name: "Razer Viper".into(), kind: Kind::Mouse, connected: true, battery: Some(71), charging: false });
        assert_eq!((found[1].battery, found[1].kind, found[1].connected), (None, Kind::Other, false));
        assert!(parse(b"nothing found").is_none() && parse(b"{}").is_none() && parse(b"").is_none());
    }

    #[test]
    fn copies() {
        let (headset, keyboard) = (device("corsair:CORSAIR VOID", "CORSAIR VOID", Kind::Headset), device("sonix:05AC:024F", "", Kind::Keyboard));
        let own = [(&headset, "1B1C:2A08"), (&keyboard, "05AC:024F")];
        assert!(is_copy(&device("batteryhub:corsair:1", "Corsair Void Wireless", Kind::Headset), own));
        assert!(is_copy(&device("batteryhub:aula:1", "F75 Max", Kind::Keyboard), own));
        assert!(is_copy(&device("batteryhub:hsc:1b1c:2A08", "Corsair Wireless V2 Headset Device", Kind::Headset), own));
        assert!(!is_copy(&device("batteryhub:hsc:1B1C:0A51", "Corsair Wireless V2 Headset Device", Kind::Headset), own));
        assert!(!is_copy(&device("batteryhub:razer:1", "BlackWidow", Kind::Keyboard), own));
        assert!(!is_copy(&device("batteryhub:corsair:1", "Corsair Void Wireless", Kind::Mouse), own));
        assert!(!is_copy(&headset, own));
    }
}
