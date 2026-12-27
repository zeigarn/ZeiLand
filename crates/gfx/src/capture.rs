// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
use std::sync::{Arc, Mutex};

use windows::{
    Foundation::TypedEventHandler,
    Graphics::{Capture::*, DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat}, SizeInt32},
    Win32::{
        Graphics::{Direct3D11::*, Gdi::HMONITOR},
        System::WinRT::{Direct3D11::*, Graphics::Capture::IGraphicsCaptureItemInterop},
    },
    core::{Interface, Result},
};

use zei_core::{Rect, rect};

use crate::{Backdrop, Gpu};

/// The newest picture not looked at yet, and what has changed since somebody asked.
#[derive(Default)]
struct News { frame: Option<Direct3D11CaptureFrame>, changed: Vec<Rect>, /** What somebody looks at; None: all of it. */ watched: Option<Vec<Rect>> }

/// The live picture of one screen without our own panels, for glass over moving windows. Runs only while such
/// glass is on screen.
pub struct ScreenCapture {
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    size: SizeInt32,
    news: Arc<Mutex<News>>,
    /// Windows draws a coloured frame around the screen for as long as this lives (Windows 10 cannot do without).
    pub framed: bool,
}

impl ScreenCapture {
    pub fn start(gpu: &Gpu, monitor: isize, wake: impl Fn() + Send + Sync + 'static) -> Result<ScreenCapture> {
        unsafe {
            if let Ok(m) = gpu.0.ctx.cast::<ID3D11Multithread>() { let _ = m.SetMultithreadProtected(true); }
            let device: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&gpu.0.dxgi)?.cast()?;
            let interop = windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
            let item: GraphicsCaptureItem = interop.CreateForMonitor(HMONITOR(monitor as _))?;
            let size = item.Size()?;
            let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&device, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, size)?;
            let session = pool.CreateCaptureSession(&item)?;
            let _ = session.SetIsCursorCaptureEnabled(false);
            let framed = session.SetIsBorderRequired(false).is_err();
            // Behind blurred glass sixty pictures a second are plenty.
            let _ = session.SetMinUpdateInterval(windows::Foundation::TimeSpan { Duration: 160_000 });
            let news = Arc::new(Mutex::new(News::default()));
            let mine = news.clone();
            let all = rect(0.0, 0.0, size.Width as f32, size.Height as f32);
            pool.FrameArrived(&TypedEventHandler::new(move |pool: windows::core::Ref<Direct3D11CaptureFramePool>, _| {
                let Some(pool) = pool.as_ref() else { return Ok(()) };
                let mut n = mine.lock().unwrap_or_else(|e| e.into_inner());
                let mut news = false;
                while let Ok(f) = pool.TryGetNextFrame() {
                    // An older Windows does not say where; then it may be anywhere.
                    let changed: Vec<Rect> = match f.DirtyRegions() { Ok(r) => r.into_iter().map(|r| rect(r.X as f32, r.Y as f32, r.Width as f32, r.Height as f32)).collect(), Err(_) => vec![all] };
                    // A film far from any glass of ours wakes nobody.
                    if n.watched.as_ref().is_none_or(|w| changed.iter().any(|c| w.iter().any(|w| w.intersects(c)))) { news = true; n.changed.extend(changed); }
                    if n.changed.len() > 64 { n.changed = vec![all]; }
                    if let Some(old) = n.frame.replace(f) { let _ = old.Close(); }
                }
                drop(n);
                if news { wake(); }
                Ok(())
            }))?;
            session.StartCapture()?;
            Ok(ScreenCapture { pool, session, size, news, framed })
        }
    }

    /// Only changes in these places (in pixels of the screen) are told from now on.
    pub fn watch(&self, places: Vec<Rect>) { self.news.lock().unwrap_or_else(|e| e.into_inner()).watched = Some(places); }

    /// Where something has changed since the last time this was asked, in pixels of the screen.
    pub fn changed(&self) -> Vec<Rect> { std::mem::take(&mut self.news.lock().unwrap_or_else(|e| e.into_inner()).changed) }

    /// Puts the newest picture, if there is one, into the backdrop.
    pub fn update(&self, backdrop: &Backdrop) -> bool {
        if (self.size.Width as u32, self.size.Height as u32) != (backdrop.w, backdrop.h) { return false; }
        let Some(frame) = self.news.lock().unwrap_or_else(|e| e.into_inner()).frame.take() else { return false };
        let texture = frame.Surface().and_then(|s| s.cast::<IDirect3DDxgiInterfaceAccess>()).and_then(|a| unsafe { a.GetInterface::<ID3D11Texture2D>() });
        let Ok(texture) = texture else { return false };
        backdrop.set_texture(&texture);
        let _ = frame.Close();
        true
    }
}

impl Drop for ScreenCapture {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}
