use std::sync::{Arc, atomic::{AtomicBool, Ordering}};

use windows::{
    Foundation::TypedEventHandler,
    Graphics::{Capture::*, DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat}, SizeInt32},
    Win32::{
        Graphics::{Direct3D11::*, Gdi::HMONITOR},
        System::WinRT::{Direct3D11::*, Graphics::Capture::IGraphicsCaptureItemInterop},
    },
    core::{Interface, Result},
};

use crate::{Backdrop, Gpu};

/// The live picture of one screen without our own panels, for glass over moving windows. Runs only while such
/// glass is on screen.
pub struct ScreenCapture {
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    size: SizeInt32,
    fresh: Arc<AtomicBool>,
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
            let _ = session.SetIsBorderRequired(false);
            // Behind blurred glass sixty pictures a second are plenty.
            let _ = session.SetMinUpdateInterval(windows::Foundation::TimeSpan { Duration: 160_000 });
            let fresh = Arc::new(AtomicBool::new(false));
            let flag = fresh.clone();
            pool.FrameArrived(&TypedEventHandler::new(move |_, _| {
                flag.store(true, Ordering::Release);
                wake();
                Ok(())
            }))?;
            session.StartCapture()?;
            Ok(ScreenCapture { pool, session, size, fresh })
        }
    }

    /// Puts the newest picture, if there is one, into the backdrop.
    pub fn update(&self, backdrop: &Backdrop) -> bool {
        if !self.fresh.swap(false, Ordering::AcqRel) || (self.size.Width as u32, self.size.Height as u32) != (backdrop.w, backdrop.h) { return false; }
        let mut last = None;
        while let Ok(frame) = self.pool.TryGetNextFrame() { last = Some(frame); }
        let Some(frame) = last else { return false };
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
