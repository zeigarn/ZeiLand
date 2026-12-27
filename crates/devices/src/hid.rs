// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Finding and opening HID devices (SetupAPI + hid.dll).
use std::{
    fs::{File, OpenOptions},
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
};

use windows::{
    Win32::{
        Devices::HumanInterfaceDevice::*,
        Foundation::{ERROR_IO_INCOMPLETE, ERROR_IO_PENDING, HANDLE, WIN32_ERROR},
        Storage::FileSystem::{FILE_FLAG_OVERLAPPED, ReadFile, WriteFile},
        System::IO::{CancelIoEx, GetOverlappedResult, GetOverlappedResultEx, OVERLAPPED},
    },
    core::Result,
};

use crate::sys::{Signal, interfaces, text};

/// One HID collection (a top-level usage of a device's interface), as Windows lists it.
#[derive(Clone, Debug, Default)]
pub struct Interface {
    pub path: String,
    /// The path up to the collection: collections of the same interface share it.
    pub group: String,
    pub vendor: u16,
    pub product: u16,
    pub page: u16,
    pub usage: u16,
    pub input: usize,
    pub output: usize,
    /// The ID that starts an output report of this collection (0 if it has none).
    pub output_id: u8,
    pub name: String,
}

/// The present HID collections of the given vendors, each described by its own report descriptor.
pub fn enumerate(vendors: &[u16]) -> Vec<Interface> {
    // The vendor is in the path; only those are opened.
    interfaces(&GUID_DEVINTERFACE_HID).into_iter().filter_map(|(path, _)| {
        let (vendor, product) = ids(&path)?;
        if !vendors.contains(&vendor) { return None; }
        describe(path, vendor, product)
    }).collect()
}

/// Vendor and product from "...vid_046d&pid_c54d...".
fn ids(path: &str) -> Option<(u16, u16)> {
    let path = path.to_ascii_lowercase();
    let at = path.find("vid_")? + 4;
    let vendor = u16::from_str_radix(path.get(at..at + 4)?, 16).ok()?;
    let rest = path.get(at + 4..)?.strip_prefix("&pid_")?;
    Some((vendor, u16::from_str_radix(rest.get(..4)?, 16).ok()?))
}

fn group(path: &str) -> String {
    let path = path.to_ascii_lowercase();
    match path.find("&col") { Some(at) => path[..at].into(), None => path }
}

fn describe(path: String, vendor: u16, product: u16) -> Option<Interface> {
    // No access needed for the descriptor and the strings, even for keyboards and mice Windows holds on to.
    let file = OpenOptions::new().access_mode(0).open(&path).ok()?;
    let handle = HANDLE(file.as_raw_handle());
    unsafe {
        let mut data = PHIDP_PREPARSED_DATA::default();
        if !HidD_GetPreparsedData(handle, &mut data) { return None; }
        let mut caps = HIDP_CAPS::default();
        let known = HidP_GetCaps(data, &mut caps) == HIDP_STATUS_SUCCESS;
        let output_id = output_id(data);
        HidD_FreePreparsedData(data);
        if !known { return None; }
        let mut name = [0u16; 128];
        let named = HidD_GetProductString(handle, name.as_mut_ptr().cast(), size_of_val(&name) as u32);
        Some(Interface {
            group: group(&path), path, vendor, product, page: caps.UsagePage, usage: caps.Usage,
            input: caps.InputReportByteLength as usize, output: caps.OutputReportByteLength as usize, output_id,
            name: if named { text(&name) } else { String::new() },
        })
    }
}

unsafe fn output_id(data: PHIDP_PREPARSED_DATA) -> u8 {
    unsafe {
        let (mut values, mut count) = ([HIDP_VALUE_CAPS::default(); 16], 16);
        if HidP_GetValueCaps(HidP_Output, values.as_mut_ptr(), &mut count, data) == HIDP_STATUS_SUCCESS && count > 0 { return values[0].ReportID; }
        let (mut buttons, mut count) = ([HIDP_BUTTON_CAPS::default(); 16], 16);
        if HidP_GetButtonCaps(HidP_Output, buttons.as_mut_ptr(), &mut count, data) == HIDP_STATUS_SUCCESS && count > 0 { return buttons[0].ReportID; }
        0
    }
}

/// An open collection with a read always pending: it costs nothing while the device is quiet, and catches what the
/// device says by itself.
pub struct Channel { file: File, output: usize, pending: Box<OVERLAPPED>, pub ready: Signal, buffer: Vec<u8>, pub live: bool }
unsafe impl Send for Channel {}

impl Channel {
    pub fn open(hid: &Interface) -> Option<Channel> {
        let file = OpenOptions::new().read(true).write(true).share_mode(3).custom_flags(FILE_FLAG_OVERLAPPED.0).open(&hid.path).ok()?;
        Channel::on(file, hid.input, hid.output)
    }

    /// On a file opened for overlapped use, with the lengths of its reports.
    pub fn on(file: File, input: usize, output: usize) -> Option<Channel> {
        let mut channel = Channel { file, output, pending: Box::default(), ready: Signal::lasting(), buffer: vec![0; input.max(1)], live: true };
        channel.listen();
        channel.live.then_some(channel)
    }

    fn handle(&self) -> HANDLE { HANDLE(self.file.as_raw_handle()) }

    fn listen(&mut self) {
        *self.pending = OVERLAPPED { hEvent: self.ready.raw(), ..Default::default() };
        let begun = unsafe { ReadFile(self.handle(), Some(&mut self.buffer), None, Some(&mut *self.pending)) };
        self.live = begun.is_ok() || failed_with(&begun, ERROR_IO_PENDING);
    }

    /// The report `ready` announced; None (and no longer `live`) when the device is gone.
    pub fn take(&mut self) -> Option<Vec<u8>> {
        let mut read = 0;
        let done = unsafe { GetOverlappedResult(self.handle(), &*self.pending, &mut read, false) };
        if done.is_err() {
            self.live = failed_with(&done, ERROR_IO_INCOMPLETE);
            return None;
        }
        let report = self.buffer[..read as usize].to_vec();
        self.listen();
        Some(report)
    }

    /// Sends a report, padded to the collection's length. False when the device didn't take it.
    pub fn write(&self, report: &[u8]) -> bool {
        if self.output == 0 || !self.live { return false; }
        let mut padded = vec![0; self.output];
        let n = report.len().min(padded.len());
        padded[..n].copy_from_slice(&report[..n]);
        let done = Signal::lasting();
        let mut state = OVERLAPPED { hEvent: done.raw(), ..Default::default() };
        let mut written = 0;
        unsafe {
            let begun = WriteFile(self.handle(), Some(&padded), None, Some(&mut state));
            if begun.is_err() && !failed_with(&begun, ERROR_IO_PENDING) { return false; }
            if GetOverlappedResultEx(self.handle(), &state, &mut written, 1000, false).is_ok() { return true; }
            // Not taken in a second: withdrawn, and waited for, since the buffer is Windows' until then.
            let _ = CancelIoEx(self.handle(), Some(&state));
            let _ = GetOverlappedResult(self.handle(), &state, &mut written, true);
        }
        false
    }
}

impl Drop for Channel {
    fn drop(&mut self) {
        if !self.live { return; }
        let mut read = 0;
        unsafe {
            let _ = CancelIoEx(self.handle(), Some(&*self.pending));
            let _ = GetOverlappedResult(self.handle(), &*self.pending, &mut read, true);
        }
    }
}

fn failed_with(result: &Result<()>, error: WIN32_ERROR) -> bool { result.as_ref().is_err_and(|e| e.code() == error.to_hresult()) }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths() {
        let path = r"\\?\hid#VID_046D&PID_C54D&MI_02&Col02#b&1e778e7b&0&0001#{4d1e55b2-f16f-11cf-88cb-001111000030}";
        assert_eq!(ids(path), Some((0x046D, 0xC54D)));
        assert_eq!(group(path), r"\\?\hid#vid_046d&pid_c54d&mi_02");
        assert_eq!(ids(r"\\?\hid#{00001812-0000-1000-8000-00805f9b34fb}_dev_vid&02046d"), None);
        assert_eq!(ids(r"\\?\hid#vid_04"), None);
    }
}
