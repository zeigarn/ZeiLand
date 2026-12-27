// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
use std::{cell::RefCell, rc::Rc};

use windows::{
    Win32::{
        Foundation::{HANDLE, HMODULE, WAIT_OBJECT_0},
        Graphics::{
            Direct2D::{Common::*, *},
            Direct3D::*,
            Direct3D11::*,
            DirectComposition::*,
            DirectWrite::*,
            Dxgi::*,
        },
        System::{Com::*, Threading::*},
    },
    core::{Interface, Result},
};

use crate::{font::Fonts, glass::GlassPipeline};

/// Everything the drawing shares. Cheap to clone; lives on one thread.
#[derive(Clone)]
pub struct Gpu(pub(crate) Rc<Inner>);

pub(crate) struct Inner {
    pub d3d: ID3D11Device,
    pub ctx: ID3D11DeviceContext,
    pub dxgi: IDXGIDevice,
    pub factory: IDXGIFactory2,
    pub d2d_factory: ID2D1Factory1,
    pub d2d: ID2D1DeviceContext,
    pub comp: Option<IDCompositionDesktopDevice>,
    /// Drawn by the processor, for want of a card.
    pub soft: bool,
    pub fonts: RefCell<Fonts>,
    pub glass: GlassPipeline,
    pub brush: ID2D1SolidColorBrush,
    pub round_caps: ID2D1StrokeStyle,
}

impl Gpu {
    /// `on_screen` is false for pictures drawn into files, which need no compositor.
    pub fn new(on_screen: bool) -> Result<Gpu> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let (d3d, ctx) = create_device()?;
            let dxgi: IDXGIDevice = d3d.cast()?;
            let factory: IDXGIFactory2 = dxgi.GetAdapter()?.GetParent()?;
            // The queue is shared by all our windows, and the loop goes with the clock of the screen, one frame each: with
            // room for only one, the second window that moves would wait for the first one's picture.
            if let Ok(all) = dxgi.cast::<IDXGIDevice1>() { let _ = all.SetMaximumFrameLatency(8); }
            // Our few small pictures go before a game's big ones; it does not notice, and a panel over it opens at once.
            let _ = dxgi.SetGPUThreadPriority(5);

            let d2d_factory: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let d2d = d2d_factory.CreateDevice(&dxgi)?.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            d2d.SetUnitMode(D2D1_UNIT_MODE_PIXELS);
            d2d.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            d2d.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);

            let write: IDWriteFactory6 = DWriteCreateFactory(DWRITE_FACTORY_TYPE_ISOLATED)?;
            let comp = if on_screen { Some(DCompositionCreateDevice2(&dxgi)?) } else { None };
            let soft = dxgi.GetAdapter()?.cast::<IDXGIAdapter1>()?.GetDesc1().is_ok_and(|d| d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0);
            let brush = d2d.CreateSolidColorBrush(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 1.0 }, None)?;
            let round_caps = d2d_factory.CreateStrokeStyle(&D2D1_STROKE_STYLE_PROPERTIES1 {
                startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, dashCap: D2D1_CAP_STYLE_ROUND,
                lineJoin: D2D1_LINE_JOIN_ROUND, miterLimit: 4.0, ..Default::default()
            }, None)?.cast()?;
            let glass = GlassPipeline::new(&d3d)?;
            Ok(Gpu(Rc::new(Inner {
                fonts: RefCell::new(Fonts::new(write)?), d3d, ctx, dxgi, factory, d2d_factory, d2d, comp, soft, glass, brush, round_caps,
            })))
        }
    }

    /// What draws: the name of the card, and whether the processor stands in for it.
    pub fn name(&self) -> (String, bool) {
        let name = unsafe { self.0.dxgi.GetAdapter().and_then(|a| a.GetDesc()) }.map(|d| { let n = d.Description.iter().position(|c| *c == 0).unwrap_or(d.Description.len()); String::from_utf16_lossy(&d.Description[..n]) });
        (name.unwrap_or_default(), self.0.soft)
    }

    /// The device went away (driver update, card reset): everything has to be made anew.
    pub fn is_lost(&self) -> bool { unsafe { self.0.d3d.GetDeviceRemovedReason().is_err() || self.0.soft && !self.0.factory.IsCurrent().as_bool() } }

    /// Calls `then` from another thread the moment that happens, even while nothing is drawn.
    pub fn when_lost(&self, then: impl FnOnce() + Send + 'static) {
        unsafe {
            let (Ok(d), Ok(gone)) = (self.0.d3d.cast::<ID3D11Device4>(), CreateEventW(None, true, false, None)) else { return };
            if d.RegisterDeviceRemovedEvent(gone).is_err() { return; }
            let gone = gone.0 as usize;
            let _ = std::thread::Builder::new().name("card".into()).stack_size(64 << 10).spawn(move || { if WaitForSingleObject(HANDLE(gone as _), INFINITE) == WAIT_OBJECT_0 { then(); } });
        }
    }

    pub fn commit(&self) -> Result<()> {
        match &self.0.comp { Some(c) => unsafe { c.Commit() }, None => Ok(()) }
    }

    /// Lets go of caches and unused video memory; called when nothing is on screen (a game is in front).
    pub fn trim(&self) {
        unsafe {
            self.0.fonts.borrow_mut().clear_cache();
            if let Ok(d) = self.0.d2d.GetDevice() { d.ClearResources(0); }
            self.0.ctx.ClearState();
            self.0.ctx.Flush();
            if let Ok(d) = self.0.dxgi.cast::<IDXGIDevice3>() { d.Trim(); }
        }
    }
}

fn create_device() -> Result<(ID3D11Device, ID3D11DeviceContext)> {
    let levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0];
    let mut last = Ok(());
    // WARP, Windows' own software drawing, when there is no usable card (a virtual machine, a broken driver).
    for kind in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP].into_iter().skip(std::env::var_os("ZEILAND_SOFTWARE").is_some() as usize) {
        let (mut device, mut context) = (None, None);
        last = unsafe {
            // The driver's own helper threads are for games; without them it takes 30 MB less and starts sooner.
            D3D11CreateDevice(None, kind, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS, Some(&levels), D3D11_SDK_VERSION,
                Some(&mut device), None, Some(&mut context))
        };
        if let (Ok(()), Some(d), Some(c)) = (&last, device, context) { return Ok((d, c)); }
    }
    last?;
    Err(windows::core::Error::from_hresult(windows::Win32::Foundation::E_FAIL))
}
