// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! wlanapi, with its handles, lists and codes put away.
#![allow(non_upper_case_globals)] // Windows' names, in patterns
use std::ffi::c_void;

use windows::{
    Win32::{Foundation::*, NetworkManagement::WiFi::*},
    core::{GUID, HSTRING, PCWSTR},
};

use super::{Failure, Msg, profile};
use crate::{radio::Power, sys::text};

type Call = Box<dyn Fn(Msg) + Send + Sync>;

/// The connection to Windows' Wi-Fi service.
pub struct Wlan { handle: HANDLE, call: Box<Call> }
unsafe impl Send for Wlan {}

#[derive(Clone, Debug)]
pub struct Adapter { pub id: GUID, pub name: String, pub connected: bool }

/// A network in the air, with what is needed to join it.
#[derive(Clone, Debug, PartialEq)]
pub struct Seen {
    pub ssid: Vec<u8>, pub signal: u8, pub secured: bool, pub connected: bool, pub auth: DOT11_AUTH_ALGORITHM, pub cipher: DOT11_CIPHER_ALGORITHM,
    /// The name of its profile, if Windows knows it.
    pub profile: Option<String>,
}

/// Memory wlanapi gave out.
struct Given<T>(*mut T);
impl<T> Drop for Given<T> { fn drop(&mut self) { if !self.0.is_null() { unsafe { WlanFreeMemory(self.0.cast()) }; } } }

type Code<T> = Result<T, WIN32_ERROR>;

fn code(error: u32) -> Code<()> { if error == 0 { Ok(()) } else { Err(WIN32_ERROR(error)) } }

pub fn ssid(s: &DOT11_SSID) -> Vec<u8> { s.ucSSID[..(s.uSSIDLength as usize).min(32)].to_vec() }

impl Wlan {
    /// Fails when the service isn't running: it only is where there has been an adapter.
    pub fn open(call: impl Fn(Msg) + Send + Sync + 'static) -> Code<Wlan> {
        let mut handle = HANDLE::default();
        code(unsafe { WlanOpenHandle(2, None, &mut 0, &mut handle) })?;
        let wlan = Wlan { handle, call: Box::new(Box::new(call)) };
        wlan.listen(false)?;
        Ok(wlan)
    }

    /// The news of the radio and the signal (`all`) need the location consent, those of connections and scans don't.
    pub fn listen(&self, all: bool) -> Code<()> {
        let sources = if all { WLAN_NOTIFICATION_SOURCE_ACM | WLAN_NOTIFICATION_SOURCE_MSM } else { WLAN_NOTIFICATION_SOURCE_ACM };
        code(unsafe { WlanRegisterNotification(self.handle, sources, true, Some(noticed), Some((&raw const *self.call).cast()), None, None) })
    }

    pub fn adapters(&self) -> Code<Vec<Adapter>> {
        let mut list = Given(std::ptr::null_mut());
        code(unsafe { WlanEnumInterfaces(self.handle, None, &mut list.0) })?;
        let all = unsafe { std::slice::from_raw_parts((&raw const (*list.0).InterfaceInfo).cast::<WLAN_INTERFACE_INFO>(), (*list.0).dwNumberOfItems as usize) };
        Ok(all.iter().map(|i| Adapter { id: i.InterfaceGuid, name: text(&i.strInterfaceDescription), connected: i.isState == wlan_interface_state_connected }).collect())
    }

    fn query<T>(&self, adapter: GUID, what: WLAN_INTF_OPCODE) -> Code<Given<T>> {
        let (mut size, mut data) = (0, Given::<T>(std::ptr::null_mut()));
        code(unsafe { WlanQueryInterface(self.handle, &adapter, what, None, &mut size, (&raw mut data.0).cast(), None) })?;
        if (size as usize) < size_of::<T>() { return Err(ERROR_INVALID_DATA); }
        Ok(data)
    }

    /// The network it is on and the signal in percent. Needs the consent.
    pub fn current(&self, adapter: GUID) -> Code<(Vec<u8>, u8)> {
        let a = self.query::<WLAN_CONNECTION_ATTRIBUTES>(adapter, wlan_intf_opcode_current_connection)?;
        let a = unsafe { &(*a.0).wlanAssociationAttributes };
        Ok((ssid(&a.dot11Ssid), a.wlanSignalQuality.min(100) as u8))
    }

    pub fn power(&self, adapter: GUID) -> Code<Power> {
        let s = self.query::<WLAN_RADIO_STATE>(adapter, wlan_intf_opcode_radio_state)?;
        let s = unsafe { &*s.0 };
        let radios = &s.PhyRadioState[..(s.dwNumberOfPhys as usize).min(64)];
        Ok(if radios.iter().any(|r| r.dot11HardwareRadioState == dot11_radio_state_off) { Power::Blocked }
            else if radios.iter().any(|r| r.dot11SoftwareRadioState == dot11_radio_state_on) { Power::On }
            else { Power::Off })
    }

    /// All radios of one card on again, past Windows' own switch: that one takes a card that is half on for one that is on.
    pub fn whole(&self, adapter: GUID) {
        let Ok(s) = self.query::<WLAN_RADIO_STATE>(adapter, wlan_intf_opcode_radio_state) else { return };
        let s = unsafe { &*s.0 };
        for r in &s.PhyRadioState[..(s.dwNumberOfPhys as usize).min(64)] {
            let on = WLAN_PHY_RADIO_STATE { dwPhyIndex: r.dwPhyIndex, dot11SoftwareRadioState: dot11_radio_state_on, ..Default::default() };
            unsafe { WlanSetInterface(self.handle, &adapter, wlan_intf_opcode_radio_state, size_of_val(&on) as u32, (&raw const on).cast(), None) };
        }
    }

    /// Needs the consent, as `scan` does.
    pub fn seen(&self, adapter: GUID) -> Code<Vec<Seen>> {
        let mut list = Given(std::ptr::null_mut());
        code(unsafe { WlanGetAvailableNetworkList(self.handle, &adapter, 0, None, &mut list.0) })?;
        let all = unsafe { std::slice::from_raw_parts((&raw const (*list.0).Network).cast::<WLAN_AVAILABLE_NETWORK>(), (*list.0).dwNumberOfItems as usize) };
        Ok(all.iter().map(|n| Seen {
            ssid: ssid(&n.dot11Ssid), signal: n.wlanSignalQuality.min(100) as u8, secured: n.bSecurityEnabled.as_bool(),
            connected: n.dwFlags & WLAN_AVAILABLE_NETWORK_CONNECTED != 0, auth: n.dot11DefaultAuthAlgorithm, cipher: n.dot11DefaultCipherAlgorithm,
            profile: (n.dwFlags & WLAN_AVAILABLE_NETWORK_HAS_PROFILE != 0).then(|| text(&n.strProfileName)),
        }).collect())
    }

    pub fn scan(&self, adapter: GUID) -> Code<()> { code(unsafe { WlanScan(self.handle, &adapter, None, None, None) }) }

    /// Starts joining a known network; a notification tells how it went.
    pub fn connect(&self, adapter: GUID, profile: &str, hidden: bool) -> Code<()> {
        let profile = HSTRING::from(profile);
        let request = WLAN_CONNECTION_PARAMETERS {
            wlanConnectionMode: wlan_connection_mode_profile, strProfile: PCWSTR(profile.as_ptr()), dot11BssType: dot11_BSS_type_infrastructure,
            dwFlags: if hidden { WLAN_CONNECTION_HIDDEN_NETWORK } else { 0 }, ..Default::default()
        };
        code(unsafe { WlanConnect(self.handle, &adapter, &request, None) })
    }

    pub fn disconnect(&self, adapter: GUID) -> Code<()> { code(unsafe { WlanDisconnect(self.handle, &adapter, None) }) }

    /// Saves a profile, for all users as Windows does, or for this one if only that is allowed.
    pub fn save(&self, adapter: GUID, xml: &str) -> Result<(), Failure> {
        let xml = HSTRING::from(xml);
        let mut reason = 0;
        let mut set = |flags| unsafe { WlanSetProfile(self.handle, &adapter, flags, &xml, PCWSTR::null(), true, None, &mut reason) };
        let mut done = set(0);
        if done == ERROR_ACCESS_DENIED.0 { done = set(WLAN_PROFILE_USER); }
        code(done).map_err(|e| if e == ERROR_BAD_PROFILE { why(reason) } else { refused(e) })
    }

    pub fn forget(&self, adapter: GUID, profile: &str) -> Code<()> { code(unsafe { WlanDeleteProfile(self.handle, &adapter, &HSTRING::from(profile), None) }) }

    /// The names of the known networks' profiles. Needs no consent.
    pub fn profiles(&self, adapter: GUID) -> Code<Vec<String>> {
        let mut list = Given(std::ptr::null_mut());
        code(unsafe { WlanGetProfileList(self.handle, &adapter, None, &mut list.0) })?;
        let all = unsafe { std::slice::from_raw_parts((&raw const (*list.0).ProfileInfo).cast::<WLAN_PROFILE_INFO>(), (*list.0).dwNumberOfItems as usize) };
        Ok(all.iter().map(|p| text(&p.strProfileName)).collect())
    }
}

impl Drop for Wlan {
    fn drop(&mut self) {
        unsafe {
            // Waits for a call that is under way, so the closure is free afterwards.
            WlanRegisterNotification(self.handle, WLAN_NOTIFICATION_SOURCE_NONE, true, None, None, None, None);
            WlanCloseHandle(self.handle, None);
        }
    }
}

unsafe extern "system" fn noticed(data: *mut L2_NOTIFICATION_DATA, context: *mut c_void) {
    let (data, call) = unsafe { (&*data, &*context.cast::<Call>()) };
    let what = data.NotificationCode as i32;
    let has = |size| data.dwDataSize as usize >= size && !data.pData.is_null();
    let msg = match data.NotificationSource {
        WLAN_NOTIFICATION_SOURCE_ACM => match WLAN_NOTIFICATION_ACM(what) {
            wlan_notification_acm_scan_complete | wlan_notification_acm_scan_fail => Msg::Scanned,
            wlan_notification_acm_interface_arrival | wlan_notification_acm_interface_removal => Msg::Adapters,
            wlan_notification_acm_connection_complete if has(size_of::<WLAN_CONNECTION_NOTIFICATION_DATA>()) => {
                let c = unsafe { &*data.pData.cast::<WLAN_CONNECTION_NOTIFICATION_DATA>() };
                Msg::Joined { profile: text(&c.strProfileName), reason: c.wlanReasonCode }
            }
            wlan_notification_acm_connection_start | wlan_notification_acm_connection_complete | wlan_notification_acm_connection_attempt_fail
                | wlan_notification_acm_disconnected | wlan_notification_acm_scan_list_refresh | wlan_notification_acm_profile_change => Msg::Look,
            _ => return,
        },
        WLAN_NOTIFICATION_SOURCE_MSM => match WLAN_NOTIFICATION_MSM(what) {
            wlan_notification_msm_signal_quality_change if has(4) => Msg::Signal(data.InterfaceGuid, unsafe { *data.pData.cast::<u32>() }.min(100) as u8),
            wlan_notification_msm_radio_state_change => Msg::Look,
            _ => return,
        },
        _ => return,
    };
    call(msg);
}

/// What a refused call means to the user.
pub fn refused(e: WIN32_ERROR) -> Failure {
    match e { ERROR_ACCESS_DENIED => Failure::Denied, ERROR_NOT_FOUND => Failure::OutOfReach, e => Failure::Other(e.0) }
}

/// What a reason Windows gave for not connecting means to the user.
pub fn why(reason: u32) -> Failure {
    match reason {
        // A wrong password shows as a handshake that never ends; for WPA3 the network lets nobody in at all.
        WLAN_REASON_CODE_MSMSEC_CONNECT_BASE..=WLAN_REASON_CODE_MSMSEC_END | WLAN_REASON_CODE_KEY_MISMATCH | WLAN_REASON_CODE_SECURITY_FAILURE | WLAN_REASON_CODE_SECURITY_TIMEOUT
            | WLAN_REASON_CODE_MSMSEC_PROFILE_PSK_LENGTH | WLAN_REASON_CODE_MSMSEC_PROFILE_PASSPHRASE_CHAR | WLAN_REASON_CODE_MSMSEC_PROFILE_KEY_LENGTH
            | WLAN_REASON_CODE_MSMSEC_PROFILE_KEYMATERIAL_CHAR => Failure::WrongPassword,
        WLAN_REASON_CODE_NETWORK_NOT_AVAILABLE | WLAN_REASON_CODE_NO_VISIBLE_AP => Failure::OutOfReach,
        other => Failure::Other(other),
    }
}

/// The profile for a network that isn't known yet.
pub fn new_profile(name: &[u8], seen: Option<&Seen>, password: Option<&str>) -> String {
    // Not in the list: hidden, and as nearly every network is locked today.
    let (auth, cipher) = seen.map_or((DOT11_AUTH_ALGO_RSNA_PSK, DOT11_CIPHER_ALGO_CCMP), |s| (s.auth, s.cipher));
    profile::xml(name, auth, cipher, password, seen.is_none())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reasons() {
        assert_eq!(why(WLAN_REASON_CODE_MSMSEC_PSK_MISMATCH_SUSPECTED), Failure::WrongPassword);
        assert_eq!(why(WLAN_REASON_CODE_MSMSEC_KEY_START_TIMEOUT), Failure::WrongPassword);
        assert_eq!(why(WLAN_REASON_CODE_NETWORK_NOT_AVAILABLE), Failure::OutOfReach);
        assert_eq!(why(5), Failure::Other(5));
        assert_eq!(refused(ERROR_ACCESS_DENIED), Failure::Denied);
    }

    #[test]
    fn names_of_any_length() {
        let mut s = DOT11_SSID { uSSIDLength: 3, ..Default::default() };
        s.ucSSID[..4].copy_from_slice(b"abcd");
        assert_eq!(ssid(&s), b"abc");
        assert_eq!(ssid(&DOT11_SSID { uSSIDLength: 99, ..s }).len(), 32);
    }
}
