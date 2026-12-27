// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! The CPU's temperature. Windows has no way to read it without a driver, so this goes through PawnIO: its library
//! runs a small signed module (assets/pawnio) in the kernel that reads the processor's own registers. The registers
//! and the arithmetic are the ones LibreHardwareMonitor uses. It needs the driver and administrator mode.
use std::{arch::x86_64::__cpuid, ffi::c_void, path::PathBuf};

use windows::{
    Win32::{
        Foundation::{HANDLE, HLOCAL, HMODULE, LocalFree, WAIT_ABANDONED, WAIT_OBJECT_0},
        Security::{Authorization::*, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES},
        System::{LibraryLoader::*, Registry::HKEY_LOCAL_MACHINE, Threading::*},
    },
    core::{HRESULT, HSTRING, Owned, PCSTR, s, w},
};

use crate::{elevation, os::{self, reg}};

static AMD: &[u8] = include_bytes!("../assets/pawnio/AMDFamily17.bin");
static INTEL: &[u8] = include_bytes!("../assets/pawnio/IntelMSR.bin");

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reading {
    /// The PawnIO driver isn't installed.
    DriverMissing,
    /// The driver is there, but only administrators may use it.
    NeedsAdministrator,
    /// The processor or this version of the driver can't do it.
    Unsupported,
    /// The sensor is open but gave nothing sensible this time.
    Nothing,
    /// Degrees Celsius: Ryzen's Tctl/Tdie, Intel's package.
    Value(f32),
}

impl Reading {
    pub fn value(self) -> Option<f32> { if let Reading::Value(v) = self { Some(v) } else { None } }
}

pub fn driver_installed() -> bool { reg::exists(HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Services\PawnIO") }

/// What stands in the way, for the settings page; none when a reading can be expected. Cheap.
pub fn obstacle() -> Option<Reading> {
    if !driver_installed() { Some(Reading::DriverMissing) } else if !elevation::is_elevated() { Some(Reading::NeedsAdministrator) } else { None }
}

/// Reads the sensor, opening it first when that has become possible. Belongs to one worker thread: opening takes a
/// moment, and so can waiting for another monitoring program to finish its own reading.
#[derive(Default)]
pub struct Thermometer { sensor: Option<Sensor>, hopeless: bool, last: Option<f32> }

impl Thermometer {
    pub fn read(&mut self) -> Reading {
        if self.sensor.is_none() {
            if self.hopeless { return Reading::Unsupported; }
            if let Some(why) = obstacle() { return why; }
            self.sensor = Sensor::open();
            // Not tried again: it would fail the same way every second.
            self.hopeless = self.sensor.is_none();
        }
        let Some(sensor) = &self.sensor else { return Reading::Unsupported };
        match sensor.read() {
            Ok(value) => self.last = value.filter(|v| *v > 0.0),
            Err(Busy) => {} // the value from a second ago is still a good one
        }
        self.last.map_or(Reading::Nothing, Reading::Value)
    }
}

/// Another program is talking to the same registers.
struct Busy;

#[derive(Clone, Copy)]
enum Chip { Ryzen, Intel { package: bool, limit: u32 } }

struct Sensor { chip: Chip, module: Module, turn: Option<Turn> }

impl Sensor {
    fn open() -> Option<Sensor> {
        let id = __cpuid(0);
        let vendor = [id.ebx, id.edx, id.ecx].map(u32::to_le_bytes).concat();
        match &vendor[..] {
            b"AuthenticAMD" if (0x17..=0x1A).contains(&family(__cpuid(1).eax)) => {
                let sensor = Sensor { chip: Chip::Ryzen, module: Module::load(AMD)?, turn: Turn::new() };
                sensor.module.run(s!("ioctl_read_smn"), THM_TCON_CUR_TMP).map(|_| sensor)
            }
            b"GenuineIntel" => {
                let module = Module::load(INTEL)?;
                let limit = module.run(s!("ioctl_read_msr"), TEMPERATURE_TARGET).map_or(0, |v| (v >> 16) as u32 & 0xFF);
                // Before Sandy Bridge there was no sensor for the whole package, only one in each core.
                let package = id.eax >= 6 && __cpuid(6).eax & 0x40 != 0;
                Some(Sensor { chip: Chip::Intel { package, limit: if limit == 0 { 100 } else { limit } }, module, turn: None })
            }
            _ => None,
        }
    }

    fn read(&self) -> Result<Option<f32>, Busy> {
        match self.chip {
            Chip::Ryzen => {
                // The register is reached through an address/data pair every monitoring program shares.
                let _turn = match &self.turn { Some(turn) => Some(turn.take().ok_or(Busy)?), None => None };
                Ok(self.module.run(s!("ioctl_read_smn"), THM_TCON_CUR_TMP).map(|raw| ryzen(raw as u32)))
            }
            Chip::Intel { package, limit } => {
                let register = if package { PACKAGE_THERM_STATUS } else { THERM_STATUS };
                Ok(self.module.run(s!("ioctl_read_msr"), register).and_then(|raw| intel(raw as u32, limit)))
            }
        }
    }
}

const THM_TCON_CUR_TMP: u64 = 0x59800;
const THERM_STATUS: u64 = 0x19C;
const TEMPERATURE_TARGET: u64 = 0x1A2;
const PACKAGE_THERM_STATUS: u64 = 0x1B1;

fn family(signature: u32) -> u32 {
    let base = signature >> 8 & 0xF;
    if base == 0xF { base + (signature >> 20 & 0xFF) } else { base }
}

/// Bits 31..21 count eighths of a degree; two flags say that the scale starts at -49. A few of the first Ryzens add
/// 10 to 27 degrees to this value on purpose (Tctl), which is what ZeiLand has always shown for them.
fn ryzen(raw: u32) -> f32 {
    let shifted = raw & 0x80000 != 0 || raw & 0x30000 == 0x30000;
    (raw >> 21) as f32 * 0.125 - if shifted { 49.0 } else { 0.0 }
}

/// Degrees below the chip's limit in bits 22..16, when bit 31 says they are valid.
fn intel(raw: u32, limit: u32) -> Option<f32> { (raw & 0x8000_0000 != 0).then(|| limit as f32 - (raw >> 16 & 0x7F) as f32) }

type Open = unsafe extern "system" fn(*mut HANDLE) -> HRESULT;
type Load = unsafe extern "system" fn(HANDLE, *const u8, usize) -> HRESULT;
type Execute = unsafe extern "system" fn(HANDLE, PCSTR, *const u64, usize, *mut u64, usize, *mut usize) -> HRESULT;
type Close = unsafe extern "system" fn(HANDLE) -> HRESULT;

/// One of PawnIO's modules, loaded into the driver.
struct Module { handle: HANDLE, execute: Execute, close: Close, _library: Owned<HMODULE> }

impl Module {
    fn load(blob: &[u8]) -> Option<Module> {
        unsafe {
            let path = HSTRING::from(folder()?.join("PawnIOLib.dll").as_path());
            let flags = LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32;
            let library = Owned::new(LoadLibraryExW(&path, None, flags).ok()?);
            let open: Open = os::symbol(*library, s!("pawnio_open"))?;
            let load: Load = os::symbol(*library, s!("pawnio_load"))?;
            let execute: Execute = os::symbol(*library, s!("pawnio_execute"))?;
            let close: Close = os::symbol(*library, s!("pawnio_close"))?;
            let mut handle = HANDLE::default();
            open(&mut handle).ok().ok()?;
            let module = Module { handle, execute, close, _library: library };
            load(handle, blob.as_ptr(), blob.len()).ok().ok()?;
            Some(module)
        }
    }

    /// Calls one of the module's functions that take an address and give the value there.
    fn run(&self, name: PCSTR, address: u64) -> Option<u64> {
        let (mut value, mut count) = (0u64, 0usize);
        unsafe { (self.execute)(self.handle, name, &address, 1, &mut value, 1, &mut count).ok().ok()?; }
        (count == 1).then_some(value)
    }
}

impl Drop for Module { fn drop(&mut self) { unsafe { let _ = (self.close)(self.handle); } } }

/// Where the setup put the driver's library. The key can only be written by administrators, so it can be trusted.
fn folder() -> Option<PathBuf> {
    const KEY: &str = r"Microsoft\Windows\CurrentVersion\Uninstall\PawnIO";
    let listed = ["SOFTWARE", r"SOFTWARE\WOW6432Node"].iter()
        .find_map(|root| reg::string(HKEY_LOCAL_MACHINE, &format!(r"{root}\{KEY}"), "InstallLocation"))
        .filter(|path| !path.is_empty()).map(PathBuf::from);
    listed.or_else(|| Some(PathBuf::from(std::env::var_os("ProgramFiles")?).join("PawnIO")))
}

/// The lock monitoring programs agreed on for the PCI address/data registers.
struct Turn(Owned<HANDLE>);

impl Turn {
    /// None if there is no getting at it; then reading goes on without, as the others do.
    fn new() -> Option<Turn> {
        let name = w!(r"Global\Access_PCI");
        unsafe {
            // Open to everyone, or a program without administrator rights could never take part.
            let mut descriptor = PSECURITY_DESCRIPTOR::default();
            ConvertStringSecurityDescriptorToSecurityDescriptorW(w!("D:(A;;GA;;;WD)"), SDDL_REVISION_1, &mut descriptor, None).ok()?;
            let attributes = SECURITY_ATTRIBUTES {
                nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: descriptor.0, bInheritHandle: false.into(),
            };
            let made = CreateMutexExW(Some(&attributes), name, 0, SYNCHRONIZATION_SYNCHRONIZE.0 | MUTEX_MODIFY_STATE.0);
            LocalFree(Some(HLOCAL(descriptor.0)));
            made.or_else(|_| OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE | MUTEX_MODIFY_STATE, false, name)).ok().map(|m| Turn(Owned::new(m)))
        }
    }

    fn take(&self) -> Option<Taken<'_>> {
        let got = unsafe { WaitForSingleObject(*self.0, 50) };
        (got == WAIT_OBJECT_0 || got == WAIT_ABANDONED).then_some(Taken(self))
    }
}

struct Taken<'a>(&'a Turn);
impl Drop for Taken<'_> { fn drop(&mut self) { unsafe { let _ = ReleaseMutex(*self.0.0); } } }

const _: () = assert!(size_of::<*const c_void>() == 8, "PawnIO is 64-bit only");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arithmetic() {
        assert_eq!(ryzen(744 << 21 | 0x80000), 44.0);
        assert_eq!(ryzen(744 << 21 | 0x30000), 44.0);
        assert_eq!(ryzen(744 << 21 | 0x10000), 93.0);
        assert_eq!(intel(0x8000_0000 | 61 << 16, 100), Some(39.0));
        assert_eq!(intel(61 << 16, 100), None);
    }

    #[test]
    fn families() {
        assert_eq!(family(0x00B4_0F40), 0x1A); // Granite Ridge
        assert_eq!(family(0x0087_0F10), 0x17); // Matisse
        assert_eq!(family(0x000B_0671), 0x06); // Raptor Lake
    }

    /// Without administrator rights the driver can't be opened, but its library can be looked at.
    #[test]
    fn library_is_the_expected_one() {
        if !driver_installed() { return; }
        unsafe {
            let library = Owned::new(LoadLibraryExW(&HSTRING::from(folder().unwrap().join("PawnIOLib.dll").as_path()), None, LOAD_LIBRARY_SEARCH_SYSTEM32).unwrap());
            for name in [s!("pawnio_open"), s!("pawnio_load"), s!("pawnio_execute"), s!("pawnio_close")] {
                assert!(os::symbol::<usize>(*library, name).is_some());
            }
        }
        if !elevation::is_elevated() { assert_eq!(Thermometer::default().read(), Reading::NeedsAdministrator); }
    }

    #[test]
    fn modules_are_the_released_ones() {
        assert_eq!(crate::update::sha256(AMD).unwrap(), "dae74615761b78bdf064dfb3e136252ddcc6fc727d88f14738d0e5800d427a91");
        assert_eq!(crate::update::sha256(INTEL).unwrap(), "30a5a302283de1e080dfee99e686eca91d7e53e911095cb91a320fb961f1ce12");
    }
}
