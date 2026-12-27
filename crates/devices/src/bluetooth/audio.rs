// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Connecting and disconnecting a paired sound device: the driver behind its sound endpoints takes a "connect now"
//! and a "disconnect now" (KSPROPSETID_BtAudio, the one Windows' sound settings use too).
use windows::{
    Win32::{
        Devices::FunctionDiscovery::PKEY_Device_ContainerId,
        Media::{
            Audio::{DEVICE_STATE, DEVICE_STATEMASK_ALL, IDeviceTopology, IMMDevice, IMMDeviceEnumerator, IPart, MMDeviceEnumerator, eAll},
            KernelStreaming::{IKsControl, KSIDENTIFIER, KSIDENTIFIER_0, KSIDENTIFIER_0_0, KSPROPERTY_ONESHOT_DISCONNECT, KSPROPERTY_ONESHOT_RECONNECT, KSPROPERTY_TYPE_GET, KSPROPSETID_BtAudio},
        },
        System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, STGM_READ, StructuredStorage::PropVariantToGUID},
    },
    core::{Interface, PCWSTR, Result},
};

/// Asks every sound endpoint of the device with this container; true if one of them took it. Returns when the driver
/// does, which may take seconds; that it is connected then shows in its state.
pub fn switch(container: &str, on: bool) -> bool {
    let request = KSIDENTIFIER { Anonymous: KSIDENTIFIER_0 { Anonymous: KSIDENTIFIER_0_0 {
        Set: KSPROPSETID_BtAudio, Id: if on { KSPROPERTY_ONESHOT_RECONNECT } else { KSPROPERTY_ONESHOT_DISCONNECT }.0 as u32, Flags: KSPROPERTY_TYPE_GET,
    } } };
    let mut taken = false;
    for control in controls(container).unwrap_or_default() {
        taken |= unsafe { control.KsProperty(&request, size_of::<KSIDENTIFIER>() as u32, std::ptr::null_mut(), 0, &mut 0) }.is_ok();
    }
    taken
}

/// The drivers behind the sound endpoints of a device: one for music, one for calls.
fn controls(container: &str) -> Result<Vec<IKsControl>> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let sound: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        // While the device is off its endpoints are there, but unplugged.
        let all = sound.EnumAudioEndpoints(eAll, DEVICE_STATE(DEVICE_STATEMASK_ALL))?;
        let mut found = Vec::new();
        for i in 0..all.GetCount()? {
            let endpoint = all.Item(i)?;
            if container_of(&endpoint).is_ok_and(|c| c == container) && let Ok(control) = driver(&sound, &endpoint) { found.push(control); }
        }
        Ok(found)
    }
}

unsafe fn container_of(endpoint: &IMMDevice) -> Result<String> {
    unsafe {
        let value = endpoint.OpenPropertyStore(STGM_READ)?.GetValue(&PKEY_Device_ContainerId)?;
        Ok(format!("{{{:?}}}", PropVariantToGUID(&value)?).to_lowercase())
    }
}

/// From the endpoint over its connector to the device it is plugged into.
unsafe fn driver(sound: &IMMDeviceEnumerator, endpoint: &IMMDevice) -> Result<IKsControl> {
    unsafe {
        let part: IPart = endpoint.Activate::<IDeviceTopology>(CLSCTX_ALL, None)?.GetConnector(0)?.GetConnectedTo()?.cast()?;
        let id = part.GetTopologyObject()?.GetDeviceId()?;
        let device = sound.GetDevice(PCWSTR(id.0));
        windows::Win32::System::Com::CoTaskMemFree(Some(id.0.cast()));
        device?.Activate(CLSCTX_ALL, None)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn nobody_answers_for_a_stranger() { assert!(super::controls("{00000000-0000-0000-0000-000000000000}").unwrap().is_empty()); }
}
