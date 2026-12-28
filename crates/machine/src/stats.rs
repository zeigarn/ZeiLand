// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! What the PC is busy with, once a second, but only between `begin` and `end`: while nobody looks at the numbers
//! nothing is measured. None of it needs administrator rights except the CPU temperature.
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, mpsc},
    time::{Duration, Instant},
};

use windows::{
    Wdk::Graphics::Direct3D::*,
    Win32::{
        Foundation::FILETIME,
        NetworkManagement::{IpHelper::*, Ndis::IfOperStatusUp},
        Storage::FileSystem::GetDiskFreeSpaceExW,
        System::{Performance::*, SystemInformation::*, Threading::GetSystemTimes},
    },
    core::{HSTRING, Owned, w},
};
use zei_core::Sink;

use crate::{cpu_temp::{Reading, Thermometer}, os};

/// Shares are 0..1. What was left out, or can't be read here, is none.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stats {
    pub cpu: f32,
    pub cpu_temperature: Option<Reading>,
    pub memory: Memory,
    pub gpu: Option<f32>,
    pub gpu_temperature: Option<f32>,
    pub network: Option<Traffic>,
    pub disk: Option<Space>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Memory { pub used: u64, pub total: u64 }

impl Memory {
    pub fn share(&self) -> f32 { if self.total == 0 { 0.0 } else { (self.used as f64 / self.total as f64) as f32 } }
    pub fn used_gb(&self) -> f32 { (self.used as f64 / (1u64 << 30) as f64) as f32 }
}

/// Bytes per second.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Traffic { pub down: u64, pub up: u64 }

/// The system drive, in bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Space { pub free: u64, pub total: u64 }

/// What to measure besides CPU and memory, which cost nothing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Parts { pub gpu: bool, pub cpu_temperature: bool, pub network: bool, pub disk: bool }

impl Parts { pub const ALL: Parts = Parts { gpu: true, cpu_temperature: true, network: true, disk: true }; }

/// The first reading comes this soon after `begin`, right after the panel has opened; then one every second.
const FIRST: Duration = Duration::from_millis(400);
const EVERY: Duration = Duration::from_secs(1);

pub struct Sampler { tell: mpsc::Sender<bool>, parts: Arc<Mutex<Parts>> }

impl Sampler {
    /// Measures nothing yet. A reading that was under way when `end` is called may still arrive.
    pub fn new(parts: Parts, sink: Sink<Stats>) -> Sampler {
        let (tell, told) = mpsc::channel();
        let parts = Arc::new(Mutex::new(parts));
        let wanted = parts.clone();
        os::spawn("stats", move || run(told, &wanted, sink));
        Sampler { tell, parts }
    }

    /// Counts from the next reading on.
    pub fn set_parts(&self, parts: Parts) { *self.parts.lock().unwrap() = parts; }
    pub fn begin(&self) { let _ = self.tell.send(true); }
    pub fn end(&self) { let _ = self.tell.send(false); }
}

fn run(told: mpsc::Receiver<bool>, parts: &Mutex<Parts>, sink: Sink<Stats>) {
    let mut meters = Meters::default();
    while let Ok(on) = told.recv() {
        if !on { continue; }
        meters.begin(*parts.lock().unwrap());
        let mut next = Instant::now() + FIRST;
        loop {
            match told.recv_timeout(next.saturating_duration_since(Instant::now())) {
                Ok(true) => continue,
                // Nobody looks any more: the driver is not held open for nothing.
                Ok(false) => { meters.thermometer.rest(); break }
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
            sink(meters.sample(*parts.lock().unwrap()));
            // From now, not from the last tick: after sleep there is nothing to catch up on.
            next = Instant::now() + EVERY;
        }
    }
}

#[derive(Default)]
struct Meters { cpu: CpuTimes, thermometer: Thermometer, gpu: Option<Option<Gpu>>, network: Counters }

impl Meters {
    /// Takes the counts the first sample is measured against.
    fn begin(&mut self, parts: Parts) {
        self.cpu = CpuTimes::now();
        if parts.network { self.network = Counters::now(); }
        if parts.gpu {
            // A new graphics driver, or a card that dropped out for a moment, is another adapter to Windows.
            self.gpu.take_if(|g| !g.as_ref().is_some_and(Gpu::alive));
            if let Some(gpu) = self.gpu() { gpu.collect(); }
        }
    }

    fn gpu(&mut self) -> Option<&mut Gpu> { self.gpu.get_or_insert_with(Gpu::open).as_mut() }

    fn sample(&mut self, parts: Parts) -> Stats {
        let cpu = CpuTimes::now();
        let before = std::mem::replace(&mut self.cpu, cpu);
        let network = parts.network.then(|| {
            let now = Counters::now();
            let before = std::mem::replace(&mut self.network, now);
            self.network.since(&before)
        });
        let gpu = if parts.gpu { self.gpu() } else { None };
        let (load, heat) = gpu.map_or((None, None), |g| (g.load(), g.temperature()));
        Stats {
            cpu: self.cpu.since(&before),
            cpu_temperature: if parts.cpu_temperature { Some(self.thermometer.read()) } else { self.thermometer.rest(); None },
            memory: memory(),
            gpu: load,
            gpu_temperature: heat,
            network: network.flatten(),
            disk: if parts.disk { system_drive() } else { None },
        }
    }
}

#[derive(Clone, Copy, Default)]
struct CpuTimes { idle: u64, total: u64 }

impl CpuTimes {
    fn now() -> CpuTimes {
        let (mut idle, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
        unsafe { let _ = GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)); }
        CpuTimes { idle: os::ticks(idle), total: os::ticks(kernel) + os::ticks(user) }
    }

    /// Kernel time includes idle time, so what is left of the total is work.
    fn since(&self, before: &CpuTimes) -> f32 {
        let total = self.total.saturating_sub(before.total);
        if total == 0 { return 0.0; }
        (1.0 - self.idle.saturating_sub(before.idle) as f64 / total as f64).clamp(0.0, 1.0) as f32
    }
}

/// Physical memory in use. Instant.
pub fn memory() -> Memory {
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    unsafe { let _ = GlobalMemoryStatusEx(&mut m); }
    Memory { used: m.ullTotalPhys.saturating_sub(m.ullAvailPhys), total: m.ullTotalPhys }
}

/// Room on the drive Windows is on, as Explorer shows it.
pub fn system_drive() -> Option<Space> {
    let mut windows = [0u16; 260];
    let mut space = Space::default();
    unsafe {
        if GetSystemWindowsDirectoryW(Some(&mut windows)) < 3 { return None; }
        GetDiskFreeSpaceExW(&HSTRING::from_wide(&windows[..3]), Some(&mut space.free), Some(&mut space.total), None).ok()?;
    }
    Some(space)
}

// ---- Network ----

/// What every network card has carried so far, by its id.
struct Counters { at: Instant, cards: HashMap<u64, (u64, u64)> }

impl Default for Counters { fn default() -> Counters { Counters { at: Instant::now(), cards: HashMap::new() } } }

impl Counters {
    fn now() -> Counters {
        let mut cards = HashMap::new();
        unsafe {
            let mut table = std::ptr::null_mut();
            if GetIfTable2(&mut table).is_ok() && !table.is_null() {
                let rows = std::slice::from_raw_parts((&raw const (*table).Table).cast::<MIB_IF_ROW2>(), (*table).NumEntries as usize);
                for row in rows {
                    // Real cards only (bit 0): the filters stacked on each (bit 1), VPNs and virtual switches count
                    // the same bytes again.
                    let real = row.InterfaceAndOperStatusFlags._bitfield & 0b11 == 0b01;
                    if real && row.OperStatus == IfOperStatusUp { cards.insert(row.InterfaceLuid.Value, (row.InOctets, row.OutOctets)); }
                }
                FreeMibTable(table.cast());
            }
        }
        Counters { at: Instant::now(), cards }
    }

    fn since(&self, before: &Counters) -> Option<Traffic> {
        let seconds = self.at.checked_duration_since(before.at)?.as_secs_f64();
        if seconds <= 0.0 { return None; }
        let (mut down, mut up) = (0u64, 0u64);
        for (id, (i, o)) in &self.cards {
            // A card that has just appeared brings its whole past along; it counts from the next reading on.
            if let Some((bi, bo)) = before.cards.get(id) { down += i.saturating_sub(*bi); up += o.saturating_sub(*bo); }
        }
        Some(Traffic { down: (down as f64 / seconds) as u64, up: (up as f64 / seconds) as u64 })
    }
}

// ---- GPU ----

/// The graphics card with the most memory of its own: not the small one inside the CPU, not a software one.
struct Gpu { adapter: Adapter, luid: Vec<u16>, query: Option<(Owned<PDH_HQUERY>, PDH_HCOUNTER)>, buffer: Vec<PDH_FMT_COUNTERVALUE_ITEM_W> }

struct Adapter(u32);
impl Drop for Adapter { fn drop(&mut self) { unsafe { let _ = D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER { hAdapter: self.0 }); } } }

impl Adapter {
    fn ask<T>(&self, kind: KMTQUERYADAPTERINFOTYPE, value: &mut T) -> bool {
        let mut query = D3DKMT_QUERYADAPTERINFO {
            hAdapter: self.0, Type: kind, pPrivateDriverData: (value as *mut T).cast(), PrivateDriverDataSize: size_of::<T>() as u32,
        };
        unsafe { D3DKMTQueryAdapterInfo(&mut query).is_ok() }
    }
}

impl Gpu {
    fn open() -> Option<Gpu> {
        let mut found = D3DKMT_ENUMADAPTERS2::default();
        let mut list;
        unsafe {
            if D3DKMTEnumAdapters2(&mut found).is_err() || found.NumAdapters == 0 { return None; }
            list = vec![D3DKMT_ADAPTERINFO::default(); found.NumAdapters as usize];
            found.pAdapters = list.as_mut_ptr();
            if D3DKMTEnumAdapters2(&mut found).is_err() { return None; }
        }
        list.truncate(found.NumAdapters as usize);
        // Every adapter comes opened; the ones not chosen are closed as they go out of scope.
        let mut best: Option<(u64, Adapter, String)> = None;
        for a in list {
            let (adapter, mut sizes) = (Adapter(a.hAdapter), D3DKMT_SEGMENTSIZEINFO::default());
            if !adapter.ask(KMTQAITYPE_GETSEGMENTSIZE, &mut sizes) || sizes.DedicatedVideoMemorySize == 0 { continue; }
            if best.as_ref().is_some_and(|b| b.0 >= sizes.DedicatedVideoMemorySize) { continue; }
            // How the performance counters name this adapter.
            let luid = format!("luid_0x{:08x}_0x{:08x}", a.AdapterLuid.HighPart as u32, a.AdapterLuid.LowPart);
            best = Some((sizes.DedicatedVideoMemorySize, adapter, luid));
        }
        let (_, adapter, luid) = best?;
        Some(Gpu { adapter, luid: luid.encode_utf16().collect(), query: Gpu::counter(), buffer: Vec::new() })
    }

    fn counter() -> Option<(Owned<PDH_HQUERY>, PDH_HCOUNTER)> {
        let (mut query, mut counter) = (PDH_HQUERY::default(), PDH_HCOUNTER::default());
        unsafe {
            if PdhOpenQueryW(None, 0, &mut query) != 0 { return None; }
            let query = Owned::new(query);
            // The English name works in every language of Windows.
            (PdhAddEnglishCounterW(*query, w!(r"\GPU Engine(*)\Utilization Percentage"), 0, &mut counter) == 0).then_some((query, counter))
        }
    }

    fn alive(&self) -> bool { self.adapter.ask(KMTQAITYPE_GETSEGMENTSIZE, &mut D3DKMT_SEGMENTSIZEINFO::default()) }

    fn collect(&self) -> bool { self.query.as_ref().is_some_and(|(query, _)| unsafe { PdhCollectQueryData(**query) == 0 }) }

    /// There is one counter for each process and engine ("pid_42_luid_..._phys_0_eng_3_engtype_3D"). Like Task Manager:
    /// each engine is added up over the processes, and the busiest engine is the answer.
    fn load(&mut self) -> Option<f32> {
        if !self.collect() { return None; }
        let counter = self.query.as_ref()?.1;
        let item = size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>();
        let mut count = 0u32;
        // Processes come and go between asking for the size and for the data, hence the headroom and the retries.
        let mut status = PDH_MORE_DATA;
        for _ in 0..3 {
            let mut size = (self.buffer.len() * item) as u32;
            let into = (size > 0).then_some(self.buffer.as_mut_ptr());
            status = unsafe { PdhGetFormattedCounterArrayW(counter, PDH_FMT(PDH_FMT_DOUBLE.0 | NOCAP100), &mut size, &mut count, into) };
            if status != PDH_MORE_DATA { break; }
            self.buffer.resize((size as usize / item + 1) * 5 / 4, Default::default());
        }
        if status != 0 { return None; }

        let mut engines: HashMap<&[u16], f64> = HashMap::new();
        for it in &self.buffer[..(count as usize).min(self.buffer.len())] {
            if it.FmtValue.CStatus > PDH_CSTATUS_NEW_DATA || it.szName.is_null() { continue; }
            // The names lie in the same buffer, behind the values.
            let name = unsafe { it.szName.as_wide() };
            if let Some(engine) = engine_of(name, &self.luid) { *engines.entry(engine).or_default() += unsafe { it.FmtValue.Anonymous.doubleValue }; }
        }
        Some((engines.into_values().fold(0.0, f64::max) / 100.0).clamp(0.0, 1.0) as f32)
    }

    fn temperature(&self) -> Option<f32> {
        let mut data = D3DKMT_ADAPTER_PERFDATA::default();
        (self.adapter.ask(KMTQAITYPE_ADAPTERPERFDATA, &mut data) && data.Temperature != 0).then(|| data.Temperature as f32 / 10.0)
    }
}

/// Lets a counter go over 100 (several engines working at once); not in the windows crate.
const NOCAP100: u32 = 0x8000;

/// The part of a counter's name that tells the engines of one card apart; none if it belongs to another card.
fn engine_of<'a>(name: &'a [u16], luid: &[u16]) -> Option<&'a [u16]> {
    let lower = |c: u16| if (b'A' as u16..=b'Z' as u16).contains(&c) { c + 32 } else { c };
    let at = name.windows(luid.len()).position(|w| w.iter().zip(luid).all(|(a, b)| lower(*a) == lower(*b)))?;
    let rest = &name[at + luid.len()..];
    rest.starts_with(&[b'_' as u16, b'p' as u16, b'h' as u16, b'y' as u16, b's' as u16, b'_' as u16]).then_some(rest)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wide(s: &str) -> Vec<u16> { s.encode_utf16().collect() }

    #[test]
    fn cpu_share() {
        let before = CpuTimes { idle: 100, total: 1000 };
        assert_eq!(CpuTimes { idle: 175, total: 1100 }.since(&before), 0.25);
        assert_eq!(before.since(&before), 0.0);
    }

    #[test]
    fn engines() {
        let luid = wide("luid_0x00000000_0x0000f2b7");
        let name = wide("pid_42_luid_0x00000000_0x0000F2B7_phys_0_eng_3_engtype_3D");
        assert_eq!(engine_of(&name, &luid).map(String::from_utf16_lossy).as_deref(), Some("_phys_0_eng_3_engtype_3D"));
        assert_eq!(engine_of(&wide("pid_42_luid_0x00000000_0x0000aaaa_phys_0_eng_3_engtype_3D"), &luid), None);
        assert_eq!(engine_of(&wide("short"), &luid), None);
    }

    #[test]
    fn traffic() {
        let at = Instant::now();
        let before = Counters { at, cards: [(1, (1000, 500)), (2, (9000, 0))].into() };
        let now = Counters { at: at + Duration::from_secs(2), cards: [(1, (3000, 700)), (2, (10, 0)), (3, (1 << 40, 1 << 40))].into() };
        // Card 2 was reset and card 3 is new: neither makes a jump.
        assert_eq!(now.since(&before), Some(Traffic { down: 1000, up: 100 }));
        assert_eq!(before.since(&before), None);
    }

    #[test]
    fn this_pc() {
        let (m, d) = (memory(), system_drive().unwrap());
        assert!(m.used > 0 && m.used < m.total && d.free < d.total);
    }
}
