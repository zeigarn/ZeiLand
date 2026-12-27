// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! A laptop's own panel: Windows sets its backlight through WMI (root\wmi, WmiMonitorBrightness).
use windows::{
    Win32::{
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoSetProxyBlanket, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE},
            Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE},
            Variant::VARIANT,
            Wmi::*,
        },
    },
    core::{BSTR, Error, HSTRING, PCWSTR, Result},
};

pub struct Panels { wmi: IWbemServices }

impl Panels {
    pub fn open() -> Result<Panels> {
        unsafe {
            let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)?;
            let none = BSTR::new();
            let wmi = locator.ConnectServer(&BSTR::from(r"ROOT\WMI"), &none, &none, &none, WBEM_FLAG_CONNECT_USE_MAX_WAIT.0, &none, None)?;
            CoSetProxyBlanket(&wmi, RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE, PCWSTR::null(), RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE, None, EOAC_NONE)?;
            Ok(Panels { wmi })
        }
    }

    fn all(&self, class: &str) -> Result<Vec<IWbemClassObject>> {
        unsafe {
            let query = format!("SELECT * FROM {class}");
            let found = self.wmi.ExecQuery(&BSTR::from("WQL"), &BSTR::from(query), WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY, None)?;
            let mut list = Vec::new();
            loop {
                let (mut one, mut n) = ([None], 0);
                found.Next(5000, &mut one, &mut n).ok()?;
                match one[0].take() { Some(o) if n > 0 => list.push(o), _ => return Ok(list) }
            }
        }
    }

    /// Each panel's instance name ("DISPLAY\LEN40A0\4&...&UID265988_0") and percent.
    pub fn read(&self) -> Result<Vec<(String, u8)>> {
        self.all("WmiMonitorBrightness")?.iter().map(|o| {
            Ok((BSTR::try_from(&get(o, "InstanceName")?)?.to_string(), i32::try_from(&get(o, "CurrentBrightness")?)?.clamp(0, 100) as u8))
        }).collect()
    }

    pub fn set(&self, instance: &str, percent: u8) -> Result<()> {
        for o in self.all("WmiMonitorBrightnessMethods")? {
            if BSTR::try_from(&get(&o, "InstanceName")?)? != instance { continue; }
            let path = BSTR::try_from(&get(&o, "__PATH")?)?;
            return unsafe { self.wmi.ExecMethod(&path, &BSTR::from("WmiSetBrightness"), WBEM_GENERIC_FLAG_TYPE(0), None, &self.request(percent)?, None, None) };
        }
        Err(Error::empty()) // gone since it was read
    }

    /// The method's parameters: at once (no fading time), to this percent.
    fn request(&self, percent: u8) -> Result<IWbemClassObject> {
        unsafe {
            let mut class = None;
            self.wmi.GetObject(&BSTR::from("WmiMonitorBrightnessMethods"), WBEM_GENERIC_FLAG_TYPE(0), None, Some(&mut class), None)?;
            let (mut takes, mut gives) = (None, None);
            class.ok_or_else(Error::empty)?.GetMethod(&HSTRING::from("WmiSetBrightness"), 0, &mut takes, &mut gives)?;
            let request = takes.ok_or_else(Error::empty)?.SpawnInstance(0)?;
            request.Put(&HSTRING::from("Timeout"), 0, &VARIANT::from(0i32), 0)?;
            request.Put(&HSTRING::from("Brightness"), 0, &VARIANT::from(percent), 0)?;
            Ok(request)
        }
    }
}

fn get(o: &IWbemClassObject, name: &str) -> Result<VARIANT> {
    let mut value = VARIANT::default();
    unsafe { o.Get(&HSTRING::from(name), 0, &mut value, None, None)? };
    Ok(value)
}

/// The instance of the panel with this device path ("\\?\DISPLAY#LEN40A0#4&...&UID265988#{...}").
pub fn is_same(instance: &str, path: &str) -> bool {
    let mut parts = path.trim_start_matches(r"\\?\").split('#');
    let id: Vec<&str> = parts.by_ref().take(3).collect();
    id.len() == 3 && instance.to_ascii_lowercase().starts_with(&id.join(r"\").to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};

    #[test]
    fn names() {
        let path = r"\\?\DISPLAY#LEN40A0#4&2b3c&0&UID265988#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";
        assert!(is_same(r"DISPLAY\LEN40A0\4&2b3c&0&UID265988_0", path));
        assert!(!is_same(r"DISPLAY\DEL40A0\4&2b3c&0&UID265988_0", path));
        assert!(!is_same("anything", ""));
    }

    #[test]
    fn asks_wmi_the_right_way() {
        // Read-only, and as far as a PC without a panel gets: the same way of reading, on a class every monitor has,
        // and a request the method's own definition accepts.
        crate::sys::keep_com();
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let panels = Panels::open().unwrap();
        for monitor in panels.all("WmiMonitorID").unwrap_or_default() { assert!(!BSTR::try_from(&get(&monitor, "InstanceName").unwrap()).unwrap().is_empty()); }
        let request = panels.request(40).unwrap();
        assert_eq!(i32::try_from(&get(&request, "Brightness").unwrap()).unwrap(), 40);
        let _ = panels.read();
    }
}
