// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! The Wi-Fi card itself. A driver may hang: it takes the order to switch the radio off, says that it is done, and stays
//! on (a FastConnect 7800 after six days). Stopped and started the way the device manager does it, it obeys again. That
//! takes administrator rights. Stopped it stays until Windows starts again and no longer, so nobody is left without
//! Wi-Fi should we not be there to start it.
use windows::{
    Win32::{
        Devices::DeviceAndDriverInstallation::*,
        Foundation::{E_ACCESSDENIED, E_FAIL},
        System::Registry::{HKEY, KEY_READ, REG_ROUTINE_FLAGS, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegCloseKey, RegGetValueW},
    },
    core::{Error, HSTRING, PCWSTR, Result, w},
};

/// Windows' class of network cards.
const NETWORK: &str = "{4d36e972-e325-11ce-bfc1-08002be10318}";
/// IANA's number for the kind of its connection.
const IEEE80211: u32 = 71;

#[derive(Clone, Debug, PartialEq)]
pub struct Card { node: u32, pub name: String, /** Stopped, by us or in the device manager. */ pub stopped: bool }

/// The real ones that are in the PC.
pub fn wifi() -> Vec<Card> {
    let (filter, flags) = (HSTRING::from(NETWORK), CM_GETIDLIST_FILTER_CLASS | CM_GETIDLIST_FILTER_PRESENT);
    let mut size = 0;
    if unsafe { CM_Get_Device_ID_List_SizeW(&mut size, &filter, flags) } != CR_SUCCESS { return vec![]; }
    let mut ids = vec![0u16; size as usize];
    if unsafe { CM_Get_Device_ID_ListW(&filter, &mut ids, flags) } != CR_SUCCESS { return vec![]; }
    ids.split(|c| *c == 0).filter(|i| !i.is_empty()).map(String::from_utf16_lossy).filter(|i| is_real(i)).filter_map(|i| look(&i)).collect()
}

/// Windows' own ones are made of software.
fn is_real(id: &str) -> bool { !["{", "ROOT\\", "SWD\\", "BTH\\", "VMBUS\\"].iter().any(|s| id.get(..s.len()).is_some_and(|i| i.eq_ignore_ascii_case(s))) }

fn look(id: &str) -> Option<Card> {
    let mut node = 0;
    if unsafe { CM_Locate_DevNodeW(&mut node, &HSTRING::from(id), CM_LOCATE_DEVNODE_NORMAL) } != CR_SUCCESS { return None; }
    let mut key = HKEY::default();
    if unsafe { CM_Open_DevNode_Key(node, KEY_READ.0, 0, RegDisposition_OpenExisting, &mut key, CM_REGISTRY_SOFTWARE) } != CR_SUCCESS { return None; }
    let (mut kind, mut name) = ([0u32; 1], [0u16; 256]);
    let read = |value: PCWSTR, form: REG_ROUTINE_FLAGS, to: *mut u8, mut n: u32| unsafe { RegGetValueW(key, None, value, form, None, Some(to.cast()), Some(&mut n)) }.is_ok();
    // Most drivers keep the number as a number, some as letters.
    let known = read(w!("*IfType"), RRF_RT_REG_DWORD, kind.as_mut_ptr().cast(), 4) || {
        let mut t = [0u16; 16];
        read(w!("*IfType"), RRF_RT_REG_SZ, t.as_mut_ptr().cast(), 32) && String::from_utf16_lossy(&t).trim_end_matches('\0').parse().map(|n| kind[0] = n).is_ok()
    };
    let named = read(w!("DriverDesc"), RRF_RT_REG_SZ, name.as_mut_ptr().cast(), 512);
    unsafe { let _ = RegCloseKey(key); }
    if !known || kind[0] != IEEE80211 { return None; }
    let name = if named { crate::sys::text(&name) } else { "Wi-Fi".into() };
    Some(Card { node, name, stopped: is_stopped(node) })
}

fn is_stopped(node: u32) -> bool {
    let (mut status, mut problem) = Default::default();
    let asked = unsafe { CM_Get_DevNode_Status(&mut status, &mut problem, node, 0) };
    asked == CR_SUCCESS && status.contains(DN_HAS_PROBLEM) && problem == CM_PROB_DISABLED
}

impl Card {
    /// Waits until it is done; some seconds.
    pub fn run(&self, on: bool) -> Result<()> {
        let said = unsafe { if on { CM_Enable_DevNode(self.node, 0) } else { CM_Disable_DevNode(self.node, CM_DISABLE_UI_NOT_OK) } };
        if said == CR_ACCESS_DENIED { return Err(Error::from_hresult(E_ACCESSDENIED)); }
        if said == CR_SUCCESS && is_stopped(self.node) != on { Ok(()) } else { Err(Error::from_hresult(E_FAIL)) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn made_of_software() {
        for id in [r"ROOT\KDNIC\0000", r"{5D624F94-8850-40C3-A3FA-A4FD2080BAF3}\VWIFIMP_WFD\5&1", r"swd\MSRRAS\MS_PPTPMINIPORT", r"BTH\MS_BTHPAN\6&1"] { assert!(!is_real(id), "{id}"); }
        for id in [r"PCI\VEN_17CB&DEV_1107\4&1", r"USB\VID_0BDA&PID_8812\1", "é"] { assert!(is_real(id), "{id}"); }
    }

    /// Stops nothing: without the rights Windows refuses, and with them it is not tried.
    #[test]
    #[ignore]
    fn of_this_pc() {
        let t = std::time::Instant::now();
        let all = wifi();
        println!("{:?} in {:?}", all, t.elapsed());
    }

    /// Stops the first card and starts it again. Needs the rights; takes the Wi-Fi away for some seconds.
    #[test]
    #[ignore]
    fn stops_and_starts() {
        let c = wifi().remove(0);
        for on in [false, true] {
            let t = std::time::Instant::now();
            let how = c.run(on);
            println!("on {on}: {how:?} after {:?}, now {:?}", t.elapsed(), wifi());
        }
    }
}
