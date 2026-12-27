// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
use windows::{
    Win32::{
        Foundation::HWND,
        Graphics::{
            Direct2D::{Common::*, *},
            Direct3D11::*,
            DirectComposition::*,
            Dxgi::{Common::*, *},
        },
    },
    core::{Interface, Result},
};

use crate::{Backdrop, Gpu, Painter, Pixels, image, paint::Layer};

/// Something to draw on: a window's picture, handed to the compositor with its transparency, or a plain one.
pub struct Surface {
    gpu: Gpu,
    pub w: u32,
    pub h: u32,
    kind: Kind,
    /// Its picture is wanted again over other ground (glass over the live screen): then it is kept.
    pub keep: bool,
    kept: Option<Kept>,
}

/// The last picture without the ground: what was drawn between the pieces of glass, and, once it is worth it, as pictures.
struct Kept { layers: Vec<Layer>, flat: Option<Vec<Option<Flat>>>, times: u32 }
struct Flat { bitmap: ID2D1Bitmap1, area: D2D_RECT_F }

enum Kind {
    Window { swap: IDXGISwapChain1, _target: IDCompositionTarget, _visual: IDCompositionVisual2 },
    Off { texture: ID3D11Texture2D },
}

/// What a frame was drawn with; kept by the caller only for its size.
pub type Frame<'a> = Painter<'a>;

impl Surface {
    pub fn window(gpu: &Gpu, hwnd: isize, w: u32, h: u32) -> Result<Surface> {
        let (w, h) = (w.max(1), h.max(1));
        let comp = gpu.0.comp.as_ref().expect("a gpu made for the screen");
        unsafe {
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: w, Height: h, Format: DXGI_FORMAT_B8G8R8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT, BufferCount: 2, Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD, AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED, ..Default::default()
            };
            let swap = gpu.0.factory.CreateSwapChainForComposition(&gpu.0.d3d, &desc, None)?;
            let target = comp.CreateTargetForHwnd(HWND(hwnd as _), true)?;
            let visual = comp.CreateVisual()?;
            visual.SetContent(&swap)?;
            target.SetRoot(&visual)?;
            comp.Commit()?;
            Ok(Surface { gpu: gpu.clone(), w, h, kind: Kind::Window { swap, _target: target, _visual: visual }, keep: false, kept: None })
        }
    }

    pub fn offscreen(gpu: &Gpu, w: u32, h: u32) -> Result<Surface> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: w, Height: h, MipLevels: 1, ArraySize: 1, Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            ..Default::default()
        };
        let mut texture = None;
        unsafe { gpu.0.d3d.CreateTexture2D(&desc, None, Some(&mut texture))? };
        Ok(Surface { gpu: gpu.clone(), w, h, kind: Kind::Off { texture: texture.unwrap() }, keep: false, kept: None })
    }

    pub(crate) fn texture(&self) -> Option<&ID3D11Texture2D> {
        match &self.kind { Kind::Off { texture } => Some(texture), _ => None }
    }

    pub fn resize(&mut self, w: u32, h: u32) -> Result<()> {
        let (w, h) = (w.max(1), h.max(1));
        if (w, h) == (self.w, self.h) { return Ok(()); }
        self.kept = None;
        match &mut self.kind {
            Kind::Window { swap, .. } => unsafe {
                self.gpu.0.d2d.SetTarget(None);
                self.gpu.0.ctx.ClearState();
                self.gpu.0.ctx.Flush();
                swap.ResizeBuffers(0, w, h, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0))?;
            },
            Kind::Off { .. } => *self = Surface { keep: self.keep, ..Surface::offscreen(&self.gpu, w, h)? },
        }
        (self.w, self.h) = (w, h);
        Ok(())
    }

    /// Draws one picture and shows it. `scale` turns design units into pixels; `origin` is where the surface sits
    /// on the backdrop, in pixels.
    pub fn frame(&mut self, scale: f32, backdrop: Option<&Backdrop>, origin: (f32, f32), draw: impl FnOnce(&mut Painter)) -> Result<()> {
        let mut painter = Painter::new(&self.gpu, scale)?;
        draw(&mut painter);
        let layers = painter.finish()?;
        self.kept = None;
        self.show(&layers, None, backdrop, origin)?;
        if self.keep { self.kept = Some(Kept { layers, flat: None, times: 0 }); }
        Ok(())
    }

    /// The same picture once more, over ground that has changed: nothing of it is laid out or drawn anew. False: there is
    /// none to show again.
    pub fn again(&mut self, backdrop: &Backdrop, origin: (f32, f32)) -> Result<bool> {
        let Some(mut k) = self.kept.take() else { return Ok(false) };
        // Once is cheapest from the list of what was drawn. For a film behind the glass that list becomes a picture.
        if k.times == 1 { k.flat = self.flatten(&k.layers); }
        k.times = (k.times + 1).min(2);
        self.show(&k.layers, k.flat.as_deref(), Some(backdrop), origin)?;
        self.kept = Some(k);
        Ok(true)
    }

    #[cfg(test)]
    pub(crate) fn is_flat(&self) -> bool { self.kept.as_ref().is_some_and(|k| k.flat.is_some()) }

    /// Lets go of the kept picture and of everything shown in it.
    pub fn forget(&mut self) { self.kept = None; }

    /// None: not worth its memory, or not to be had.
    fn flatten(&self, layers: &[Layer]) -> Option<Vec<Option<Flat>>> {
        let g = &self.gpu.0;
        let mut room = 3 * self.w as i64 * self.h as i64;
        let mut all = vec![];
        for l in layers {
            let Some(list) = &l.list else { all.push(None); continue };
            unsafe {
                g.d2d.SetTransform(&windows_numerics::Matrix3x2::identity());
                let b = g.d2d.GetImageWorldBounds(list).ok()?;
                let (x, y) = (b.left.floor().max(0.0), b.top.floor().max(0.0));
                let (r, d) = (b.right.ceil().min(self.w as f32), b.bottom.ceil().min(self.h as f32));
                if r <= x || d <= y { all.push(None); continue; }
                let size = D2D_SIZE_U { width: (r - x) as u32, height: (d - y) as u32 };
                room -= size.width as i64 * size.height as i64;
                if room < 0 { return None; }
                let bitmap = g.d2d.CreateBitmap(size, None, 0, &D2D1_BITMAP_PROPERTIES1 { pixelFormat: image::BGRA, dpiX: 96.0, dpiY: 96.0, bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET, ..Default::default() }).ok()?;
                g.d2d.SetTarget(&bitmap);
                g.d2d.BeginDraw();
                g.d2d.Clear(None);
                g.d2d.SetTransform(&windows_numerics::Matrix3x2::translation(-x, -y));
                g.d2d.DrawImage(list, None, None, D2D1_INTERPOLATION_MODE_LINEAR, D2D1_COMPOSITE_MODE_SOURCE_OVER);
                let drawn = g.d2d.EndDraw(None, None);
                g.d2d.SetTarget(None);
                drawn.ok()?;
                all.push(Some(Flat { bitmap, area: D2D_RECT_F { left: x, top: y, right: r, bottom: d } }));
            }
        }
        Some(all)
    }

    fn show(&self, layers: &[Layer], flat: Option<&[Option<Flat>]>, backdrop: Option<&Backdrop>, origin: (f32, f32)) -> Result<()> {
        if let Some(b) = backdrop {
            let seen = layers.iter().flat_map(|l| &l.glass).fold(zei_core::Rect::ZERO, |r, g| r.union(&g.seen_through()));
            if !seen.is_empty() { b.ready(seen.offset(origin.0, origin.1)); }
        }
        let gpu = self.gpu.clone();
        let g = &gpu.0;
        let texture: ID3D11Texture2D = match &self.kind {
            Kind::Window { swap, .. } => unsafe { swap.GetBuffer(0)? },
            Kind::Off { texture } => texture.clone(),
        };
        unsafe {
            let mut view = None;
            g.d3d.CreateRenderTargetView(&texture, None, Some(&mut view))?;
            let view = view.unwrap();
            g.ctx.ClearRenderTargetView(&view, &[0.0; 4]);
            let bitmap = g.d2d.CreateBitmapFromDxgiSurface(&texture.cast::<IDXGISurface>()?, Some(&D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: image::BGRA, dpiX: 96.0, dpiY: 96.0,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW, ..Default::default()
            }))?;
            for (i, Layer { glass, list }) in layers.iter().enumerate() {
                if let Some(backdrop) = backdrop {
                    for piece in glass { g.glass.draw(&gpu, &view, (self.w, self.h), backdrop, origin, piece); }
                }
                if let Some(list) = list {
                    g.d2d.SetTarget(&bitmap);
                    g.d2d.BeginDraw();
                    g.d2d.SetTransform(&windows_numerics::Matrix3x2::identity());
                    match flat.map(|f| &f[i]) {
                        Some(Some(f)) => g.d2d.DrawBitmap(&f.bitmap, Some(&f.area), 1.0, D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None, None),
                        Some(None) => {}
                        None => g.d2d.DrawImage(list, None, None, D2D1_INTERPOLATION_MODE_LINEAR, D2D1_COMPOSITE_MODE_SOURCE_OVER),
                    }
                    let drawn = g.d2d.EndDraw(None, None);
                    g.d2d.SetTarget(None);
                    drawn?;
                }
            }
            g.ctx.OMSetRenderTargets(None, None);
            if let Kind::Window { swap, .. } = &self.kind { swap.Present(0, DXGI_PRESENT(0)).ok()?; }
        }
        Ok(())
    }

    pub fn pixels(&self) -> Result<Pixels> {
        match &self.kind {
            Kind::Off { texture } => image::read_back(&self.gpu, texture),
            Kind::Window { swap, .. } => image::read_back(&self.gpu, &unsafe { swap.GetBuffer::<ID3D11Texture2D>(0)? }),
        }
    }
}
