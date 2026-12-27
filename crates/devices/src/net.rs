// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! The cable: whether it is plugged in and leads to the internet. Windows tells when either changes.
#![allow(non_upper_case_globals)] // Windows' names, in patterns
use std::ffi::c_void;

use windows::{
    Win32::{
        Foundation::{HANDLE, NO_ERROR},
        NetworkManagement::{IpHelper::*, Ndis::*},
        Networking::{
            NetworkListManager::{INetworkConnection, INetworkListManager, NetworkListManager},
            WinSock::*,
        },
        System::Com::{CLSCTX_ALL, CoCreateInstance},
    },
    core::GUID,
};

use crate::sys::text;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Wired {
    /// As Windows calls it: "Ethernet".
    pub name: String,
    /// The hardware's name.
    pub adapter: String,
    /// A cable with something at its other end.
    pub connected: bool,
    pub internet: bool,
}

/// The network socket in use, or else the first one; None if the PC has none.
pub fn wired() -> Option<Wired> {
    let mut table = std::ptr::null_mut();
    if unsafe { GetIfTable2(&mut table) } != NO_ERROR { return None; }
    let rows = unsafe { std::slice::from_raw_parts((&raw const (*table).Table).cast::<MIB_IF_ROW2>(), (*table).NumEntries as usize) };
    let found = rows.iter().filter(|r| is_socket(r)).map(|r| Wired {
        name: text(&r.Alias), adapter: text(&r.Description),
        connected: r.OperStatus == IfOperStatusUp && r.MediaConnectState == MediaConnectStateConnected,
        internet: internet(r.InterfaceIndex),
    }).max_by_key(|w| (w.connected, w.internet, std::cmp::Reverse(w.name.clone())));
    unsafe { FreeMibTable(table.cast()) };
    found
}

/// A real Ethernet adapter: not a virtual one (Hyper-V, a VPN), nor one of the filters Windows lists on top of each.
fn is_socket(r: &MIB_IF_ROW2) -> bool {
    const ETHERNET: u32 = 6;
    const HARDWARE: u8 = 1;
    const FILTER: u8 = 2;
    r.Type == ETHERNET && r.InterfaceAndOperStatusFlags._bitfield & (HARDWARE | FILTER) == HARDWARE
        && matches!(r.PhysicalMediumType, NdisPhysicalMedium802_3 | NdisPhysicalMediumUnspecified)
}

fn internet(index: u32) -> bool {
    let mut hint = NL_NETWORK_CONNECTIVITY_HINT::default();
    unsafe { GetNetworkConnectivityHintForInterface(index, &mut hint) == NO_ERROR && hint.ConnectivityLevel == NetworkConnectivityLevelHintInternetAccess }
}

/// The name of the network an adapter is on, from the network list, which asks for no location consent. (For Wi-Fi it
/// is the network's own, unless somebody renamed it in Windows.)
pub fn network_name(adapter: GUID) -> Option<String> {
    unsafe {
        let list: INetworkListManager = CoCreateInstance(&NetworkListManager, None, CLSCTX_ALL).ok()?;
        let connections = list.GetNetworkConnections().ok()?;
        loop {
            let mut one: [Option<INetworkConnection>; 1] = [None];
            connections.Next(&mut one, None).ok()?;
            let connection = one[0].take()?;
            if connection.GetAdapterId().ok()? == adapter { return Some(connection.GetNetwork().ok()?.GetName().ok()?.to_string()); }
        }
    }
}

type Call = Box<dyn Fn() + Send + Sync>;

/// Calls back, from threads of Windows, when an adapter connects or disconnects or the internet comes or goes.
pub struct Watch { handles: Vec<HANDLE>, _call: Box<Call> }
unsafe impl Send for Watch {}

impl Watch {
    pub fn start(call: impl Fn() + Send + Sync + 'static) -> Watch {
        unsafe extern "system" fn adapter(context: *const c_void, _: *const MIB_IPINTERFACE_ROW, _: MIB_NOTIFICATION_TYPE) { unsafe { (*context.cast::<Call>())() } }
        unsafe extern "system" fn internet(context: *const c_void, _: NL_NETWORK_CONNECTIVITY_HINT) { unsafe { (*context.cast::<Call>())() } }
        let call: Box<Call> = Box::new(Box::new(call));
        let context = Some((&raw const *call).cast::<c_void>());
        let (mut a, mut b) = (HANDLE::default(), HANDLE::default());
        let mut handles = Vec::new();
        unsafe {
            if NotifyIpInterfaceChange(AF_UNSPEC, Some(adapter), context, false, &mut a) == NO_ERROR { handles.push(a); }
            if NotifyNetworkConnectivityHintChange(Some(internet), context, false, &mut b) == NO_ERROR { handles.push(b); }
        }
        Watch { handles, _call: call }
    }
}

// Waits for a call that is under way, so the closure is free afterwards.
impl Drop for Watch { fn drop(&mut self) { for h in &self.handles { let _ = unsafe { CancelMibChangeNotify2(*h) }; } } }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sockets() {
        let row = |kind, flags, medium| MIB_IF_ROW2 { Type: kind, InterfaceAndOperStatusFlags: MIB_IF_ROW2_0 { _bitfield: flags }, PhysicalMediumType: medium, ..Default::default() };
        assert!(is_socket(&row(6, 0b101, NdisPhysicalMedium802_3)));
        assert!(!is_socket(&row(6, 0b10, NdisPhysicalMedium802_3))); // a filter on it
        assert!(!is_socket(&row(6, 0, NdisPhysicalMediumUnspecified))); // Hyper-V
        assert!(!is_socket(&row(6, 1, NDIS_PHYSICAL_MEDIUM(10)))); // Bluetooth
        assert!(!is_socket(&row(71, 1, NDIS_PHYSICAL_MEDIUM(9)))); // Wi-Fi
    }
}
