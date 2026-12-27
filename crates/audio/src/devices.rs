// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Output and input devices, and switching the default one: what the Sound settings page does.

use windows::{
    Devices::Enumeration::{DeviceInformation, DeviceInformationCollection, DeviceInformationKind},
    Foundation::IPropertyValue,
    Win32::{
        Devices::FunctionDiscovery::{PKEY_Device_ContainerId, PKEY_Device_DeviceDesc, PKEY_Device_FriendlyName, PKEY_DeviceInterface_FriendlyName},
        Foundation::PROPERTYKEY,
        Media::Audio::*,
        System::{
            Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree, STGM_READ},
            Variant::{VT_CLSID, VT_LPWSTR, VT_UI4},
        },
        UI::Shell::PropertiesSystem::IPropertyStore,
    },
    core::{GUID, HSTRING, Interface, PCWSTR, PWSTR, Result, implement},
};
use windows_collections::IIterable;

use crate::worker::{Mail, Msg};

/// A sound device that is plugged in and on.
#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub id: String,
    /// The hardware, e.g. "CORSAIR VOID WIRELESS v2 Gaming Headset".
    pub name: String,
    /// The endpoint, e.g. "Headphones" or "Speakers".
    pub description: String,
    pub headphones: bool,
    pub default: bool,
    /// Known once the device connected or was the default output while we ran: that is when it is asked.
    pub bluetooth: bool,
    pub battery: Option<u8>,
    /// The physical device; its other endpoints (hands-free, microphone) have the same. Zero if unknown or built in.
    pub container: GUID,
}

/// The PC itself, as a device. Its sound chip is in there together with its Bluetooth radio, so asking what is in it
/// would make a Bluetooth headset of everything in the headphone jack.
const THIS_PC: GUID = GUID::from_u128(0x00000000_0000_0000_FFFF_FFFFFFFFFFFF);

/// Bluetooth or not, and its battery in percent if it reports one.
pub(crate) type Link = (bool, Option<u8>);

pub(crate) fn enumerator() -> Result<IMMDeviceEnumerator> { unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) } }

/// What "the default" means on each side: media for sound, calls and the mute shortcut for microphones.
pub(crate) fn role(flow: EDataFlow) -> ERole { if flow == eRender { eMultimedia } else { eConsole } }

/// The side an endpoint is on; the ids of outputs start with {0.0.0.
pub(crate) fn flow_of(id: &str) -> EDataFlow { if id.starts_with("{0.0.0.") { eRender } else { eCapture } }

pub(crate) fn active(from: &IMMDeviceEnumerator, flow: EDataFlow) -> Vec<IMMDevice> {
    unsafe {
        let Ok(all) = from.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE) else { return Vec::new() };
        (0..all.GetCount().unwrap_or(0)).filter_map(|i| all.Item(i).ok()).collect()
    }
}

pub(crate) fn list(from: &IMMDeviceEnumerator, flow: EDataFlow) -> Vec<Device> {
    let default = unsafe { from.GetDefaultAudioEndpoint(flow, role(flow)).and_then(|d| d.GetId()).map(take).ok() };
    let mut found: Vec<Device> = active(from, flow).iter().filter_map(|d| describe(d).ok()).collect();
    for d in &mut found { d.default = default.as_ref() == Some(&d.id); }
    found
}

/// An endpoint, connected or not.
pub(crate) fn find(from: &IMMDeviceEnumerator, id: &str) -> Result<Device> { unsafe { describe(&from.GetDevice(&HSTRING::from(id))?) } }

fn describe(device: &IMMDevice) -> Result<Device> {
    unsafe {
        let id = take(device.GetId()?);
        let store = device.OpenPropertyStore(STGM_READ)?;
        let endpoint = string(&store, &PKEY_Device_DeviceDesc);
        let name = string(&store, &PKEY_DeviceInterface_FriendlyName).or_else(|| string(&store, &PKEY_Device_FriendlyName))
            .or_else(|| endpoint.clone()).unwrap_or_else(|| id.clone());
        let form = store.GetValue(&PKEY_AudioEndpoint_FormFactor).ok().filter(|v| v.vt() == VT_UI4).map(|v| v.Anonymous.Anonymous.Anonymous.ulVal);
        let container = store.GetValue(&PKEY_Device_ContainerId).ok().filter(|v| v.vt() == VT_CLSID)
            .and_then(|v| v.Anonymous.Anonymous.Anonymous.puuid.as_ref().copied()).filter(|c| *c != THIS_PC).unwrap_or_default();
        let headphones = form.is_some_and(|f| f == Headphones.0 as u32 || f == Headset.0 as u32);
        Ok(Device { id, name, description: endpoint.unwrap_or_default(), headphones, default: false, bluetooth: false, battery: None, container })
    }
}

fn string(store: &IPropertyStore, key: &PROPERTYKEY) -> Option<String> {
    unsafe {
        let value = store.GetValue(key).ok()?;
        if value.vt() != VT_LPWSTR { return None; }
        value.Anonymous.Anonymous.Anonymous.pwszVal.to_string().ok()
    }
}

/// Takes over a string Windows allocated for us.
pub(crate) fn take(text: PWSTR) -> String {
    if text.is_null() { return String::new(); }
    unsafe {
        let copy = String::from_utf16_lossy(text.as_wide());
        CoTaskMemFree(Some(text.as_ptr().cast()));
        copy
    }
}

/// Undocumented but long stable (since Windows 7): what the Sound control panel uses to change the default device.
/// Only the last one is called; the slots before it just keep the order.
#[allow(non_snake_case)]
mod config {
    use super::*;
    use windows::core::{HRESULT, IUnknown, IUnknown_Vtbl, interface};

    #[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
    pub unsafe trait IPolicyConfig: IUnknown {
        unsafe fn GetMixFormat(&self) -> HRESULT;
        unsafe fn GetDeviceFormat(&self) -> HRESULT;
        unsafe fn ResetDeviceFormat(&self) -> HRESULT;
        unsafe fn SetDeviceFormat(&self) -> HRESULT;
        unsafe fn GetProcessingPeriod(&self) -> HRESULT;
        unsafe fn SetProcessingPeriod(&self) -> HRESULT;
        unsafe fn GetShareMode(&self) -> HRESULT;
        unsafe fn SetShareMode(&self) -> HRESULT;
        unsafe fn GetPropertyValue(&self) -> HRESULT;
        unsafe fn SetPropertyValue(&self) -> HRESULT;
        pub unsafe fn SetDefaultEndpoint(&self, id: PCWSTR, role: ERole) -> HRESULT;
    }
}
use config::IPolicyConfig;

fn policy() -> Result<IPolicyConfig> {
    const POLICY_CONFIG_CLIENT: GUID = GUID::from_u128(0x870AF99C_171D_4F9E_AF0D_E63DF40C2BC9);
    unsafe { CoCreateInstance(&POLICY_CONFIG_CLIENT, None, CLSCTX_ALL) }
}

/// Makes a device the default for everything: media, games, calls.
pub(crate) fn set_default(id: &str) -> Result<()> {
    let (policy, id) = (policy()?, HSTRING::from(id));
    // Every role is tried even if one is refused.
    [eConsole, eMultimedia, eCommunications].map(|role| unsafe { policy.SetDefaultEndpoint(PCWSTR(id.as_ptr()), role).ok() })
        .into_iter().collect()
}

/// Asks the physical device whether it is a Bluetooth one, and for its battery: hands-free headsets and speakers
/// report it, and Windows shows the same number in its Bluetooth settings. The answer comes as a message.
pub(crate) fn ask_link(container: GUID, reply: impl FnOnce(Link) + Send + 'static) -> Result<()> {
    let names = IIterable::<HSTRING>::from(vec![HSTRING::from(BATTERY)]);
    let filter = HSTRING::from(format!("System.Devices.ContainerId:=\"{{{container:?}}}\""));
    DeviceInformation::FindAllAsyncWithKindAqsFilterAndAdditionalProperties(&filter, &names, DeviceInformationKind::Device)?
        .when(move |found| reply(found.and_then(|f| read_link(&f)).unwrap_or_default()))
}

// DEVPKEY_Bluetooth_Battery: the percentage the device last reported.
const BATTERY: &str = "{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2";

fn read_link(parts: &DeviceInformationCollection) -> Result<Link> {
    let (mut bluetooth, mut battery) = (false, None);
    for i in 0..parts.Size()? {
        let part = parts.GetAt(i)?;
        bluetooth |= part.Id()?.to_string_lossy().get(..3).is_some_and(|s| s.eq_ignore_ascii_case("BTH"));
        let value = part.Properties()?.Lookup(&HSTRING::from(BATTERY)).and_then(|v| v.cast::<IPropertyValue>());
        if let Ok(percent) = value.and_then(|v| v.GetUInt8()) { battery = Some(percent.min(100)); }
    }
    Ok((bluetooth, battery))
}

/// Windows' reports about devices, on its own threads; they only leave a message.
#[implement(IMMNotificationClient)]
pub(crate) struct DeviceNews(pub Mail);

impl IMMNotificationClient_Impl for DeviceNews_Impl {
    fn OnDeviceStateChanged(&self, id: &PCWSTR, state: DEVICE_STATE) -> Result<()> {
        self.0.post(Msg::DeviceState { id: unsafe { id.to_string()? }, active: state == DEVICE_STATE_ACTIVE });
        Ok(())
    }
    fn OnDeviceAdded(&self, id: &PCWSTR) -> Result<()> { self.0.post(Msg::DeviceTouched(unsafe { id.to_string()? })); Ok(()) }
    fn OnDeviceRemoved(&self, id: &PCWSTR) -> Result<()> { self.OnDeviceStateChanged(id, DEVICE_STATE_NOTPRESENT) }
    fn OnDefaultDeviceChanged(&self, flow: EDataFlow, for_role: ERole, _: &PCWSTR) -> Result<()> {
        // One report per role; one is enough.
        if for_role == role(flow) { self.0.post(Msg::DefaultChanged(flow)); }
        Ok(())
    }
    fn OnPropertyValueChanged(&self, id: &PCWSTR, key: &PROPERTYKEY) -> Result<()> {
        // Renamed in the Sound settings. Most other properties are of no interest and change often.
        if [PKEY_Device_DeviceDesc, PKEY_DeviceInterface_FriendlyName, PKEY_Device_FriendlyName].contains(key) {
            self.0.post(Msg::DeviceTouched(unsafe { id.to_string()? }));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};

    #[test]
    fn sides() {
        assert!(flow_of("{0.0.0.00000000}.{1ed93bdb}") == eRender);
        assert!(flow_of("{0.0.1.00000000}.{1ed93bdb}") == eCapture);
    }

    /// Every sound device there is, connected or not, belongs to something Windows can tell about.
    #[test]
    fn devices_and_their_links() {
        unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
        let from = enumerator().unwrap();
        for flow in [eRender, eCapture] {
            let all = unsafe { from.EnumAudioEndpoints(flow, DEVICE_STATE(DEVICE_STATEMASK_ALL)).unwrap() };
            for i in 0..unsafe { all.GetCount().unwrap() } {
                let id = take(unsafe { all.Item(i).unwrap().GetId().unwrap() });
                assert!(flow_of(&id) == flow);
                let device = find(&from, &id).unwrap();
                if device.container == GUID::zeroed() { continue; }
                let (tx, rx) = std::sync::mpsc::channel();
                ask_link(device.container, move |link| { let _ = tx.send(link); }).unwrap();
                let (bluetooth, battery) = rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
                println!("{:<50} {:<30} bluetooth {bluetooth}, battery {battery:?}", device.name, device.description);
                assert!(!(bluetooth && device.name.starts_with("Realtek")), "the sound chip");
            }
        }
    }

    /// Only asks whether Windows still has the interface; changes nothing.
    #[test]
    fn the_switch_is_there() {
        unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
        policy().unwrap();
    }
}
