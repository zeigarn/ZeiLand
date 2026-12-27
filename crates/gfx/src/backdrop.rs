// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
use std::cell::{Cell, RefCell};

use windows::{
    Win32::Graphics::{Direct3D::*, Direct3D11::*, Dxgi::Common::*},
    core::Result,
};
use zei_core::{Color, Rect};

use crate::{Gpu, Image, Painter, Pixels, Surface};

const LEVELS: u32 = 7;

/// What lies behind the glass on one screen: the wallpaper, or the screen itself while something covers it.
/// Kept with its blurred levels, which are only made anew when the picture changes.
pub struct Backdrop {
    gpu: Gpu,
    pub w: u32,
    pub h: u32,
    texture: ID3D11Texture2D,
    all: ID3D11ShaderResourceView,
    mips: Vec<Mip>,
    spare: Vec<Mip>,
    /// Where the blurred levels belong to the picture as it is now. A film behind a small piece of glass is not worth
    /// blurring the whole screen sixty times a second.
    fresh: RefCell<Vec<Rect>>,
    begun: Cell<bool>,
}

struct Mip { srv: ID3D11ShaderResourceView, rtv: ID3D11RenderTargetView, w: u32, h: u32 }

fn chain(gpu: &Gpu, w: u32, h: u32, first: u32) -> Result<(ID3D11Texture2D, Vec<Mip>)> {
    let d = &gpu.0.d3d;
    let desc = D3D11_TEXTURE2D_DESC {
        Width: (w >> first).max(1), Height: (h >> first).max(1), MipLevels: LEVELS - first, ArraySize: 1, Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, Usage: D3D11_USAGE_DEFAULT,
        BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32, ..Default::default()
    };
    let mut texture = None;
    let mut mips = vec![];
    unsafe {
        d.CreateTexture2D(&desc, None, Some(&mut texture))?;
        let texture = texture.unwrap();
        for i in 0..desc.MipLevels {
            let (mut srv, mut rtv) = (None, None);
            d.CreateShaderResourceView(&texture, Some(&D3D11_SHADER_RESOURCE_VIEW_DESC {
                Format: desc.Format, ViewDimension: D3D11_SRV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 { Texture2D: D3D11_TEX2D_SRV { MostDetailedMip: i, MipLevels: 1 } },
            }), Some(&mut srv))?;
            d.CreateRenderTargetView(&texture, Some(&D3D11_RENDER_TARGET_VIEW_DESC {
                Format: desc.Format, ViewDimension: D3D11_RTV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_RENDER_TARGET_VIEW_DESC_0 { Texture2D: D3D11_TEX2D_RTV { MipSlice: i } },
            }), Some(&mut rtv))?;
            mips.push(Mip { srv: srv.unwrap(), rtv: rtv.unwrap(), w: (desc.Width >> i).max(1), h: (desc.Height >> i).max(1) });
        }
        Ok((texture, mips))
    }
}

impl Backdrop {
    pub fn new(gpu: &Gpu, w: u32, h: u32) -> Result<Backdrop> {
        let (texture, mips) = chain(gpu, w, h, 0)?;
        // The blur works back and forth between two pictures; the full-size level needs none.
        let (_, spare) = chain(gpu, w, h, 1)?;
        let mut all = None;
        unsafe { gpu.0.d3d.CreateShaderResourceView(&texture, None, Some(&mut all))? };
        Ok(Backdrop { gpu: gpu.clone(), w, h, texture, all: all.unwrap(), mips, spare, fresh: RefCell::default(), begun: Cell::new(false) })
    }

    fn all(&self) -> Rect { zei_core::rect(0.0, 0.0, self.w as f32, self.h as f32) }

    pub(crate) fn view(&self) -> &ID3D11ShaderResourceView { &self.all }
    pub(crate) fn levels(&self) -> u32 { LEVELS }

    /// Paints the picture (a wallpaper fitted to the screen, or anything for a test).
    pub fn paint(&self, draw: impl FnOnce(&mut Painter)) -> Result<()> {
        let mut s = Surface::offscreen(&self.gpu, self.w, self.h)?;
        s.frame(1.0, None, (0.0, 0.0), draw)?;
        unsafe { self.gpu.0.ctx.CopySubresourceRegion(&self.texture, 0, 0, 0, 0, s.texture().unwrap(), 0, None) };
        self.fresh.borrow_mut().clear();
        self.blur(self.all());
        Ok(())
    }

    pub fn set_image(&self, px: &Pixels, place: Rect, background: Color) -> Result<()> {
        let image: Image = self.gpu.image(px)?;
        let all = self.all();
        self.paint(|p| {
            p.fill(all, background);
            p.image(&image, place, 1.0, 0.0);
        })
    }

    /// Takes over a picture of the screen of the same size.
    pub(crate) fn set_texture(&self, source: &ID3D11Texture2D) {
        unsafe {
            let area = D3D11_BOX { left: 0, top: 0, front: 0, right: self.w, bottom: self.h, back: 1 };
            self.gpu.0.ctx.CopySubresourceRegion(&self.texture, 0, 0, 0, 0, source, 0, Some(&area));
        }
        self.fresh.borrow_mut().clear();
        // Once all of it, so that there is nowhere nothing.
        if !self.begun.get() { self.blur(self.all()); }
    }

    /// Before this part is looked through: its blurred levels, unless they are there.
    pub(crate) fn ready(&self, part: Rect) {
        let part = part.intersect(&self.all());
        if part.is_empty() || self.fresh.borrow().iter().any(|f| f.x <= part.x && f.y <= part.y && f.right() >= part.right() && f.bottom() >= part.bottom()) { return; }
        self.blur(part);
    }

    fn blur(&self, part: Rect) {
        self.begun.set(true);
        self.fresh.borrow_mut().push(part);
        let (g, ctx) = (&self.gpu.0.glass, &self.gpu.0.ctx);
        for i in 1..self.mips.len() {
            let (from, to, spare) = (&self.mips[i - 1], &self.mips[i], &self.spare[i - 1]);
            let size = (to.w, to.h);
            // Further than the glass by what the blur reaches; the small levels cost nothing and are made whole.
            let k = (1u32 << i) as f32;
            let part = if i > 3 { zei_core::rect(0.0, 0.0, to.w as f32, to.h as f32) } else { part.inset(-(64.0 + 48.0 * k)).intersect(&self.all()).times(1.0 / k) };
            g.down_pass(ctx, &from.srv, &to.rtv, size, (from.w, from.h), part);
            g.gauss_pass(ctx, &to.srv, &spare.rtv, size, [1.0, 0.0], part);
            g.gauss_pass(ctx, &spare.srv, &to.rtv, size, [0.0, 1.0], part);
        }
    }

    /// The average colour under a part of the screen (0..1), to choose light or dark text for the menu bar.
    pub fn average(&self, area: Rect) -> Result<Color> {
        let level = &self.mips[5];
        let small = crate::image::read_back_mip(&self.gpu, &self.texture, 5, level.w, level.h)?;
        let (x0, x1) = ((area.x * small.w as f32) as u32, ((area.right() * small.w as f32).ceil() as u32).min(small.w));
        let (y0, y1) = ((area.y * small.h as f32) as u32, ((area.bottom() * small.h as f32).ceil() as u32).min(small.h));
        let (mut sum, mut n) = ([0u32; 3], 0u32);
        for y in y0..y1 { for x in x0..x1 { let p = small.at(x, y); for i in 0..3 { sum[i] += p[i] as u32; } n += 1; } }
        let n = n.max(1) as f32 * 255.0;
        Ok(Color { r: sum[2] as f32 / n, g: sum[1] as f32 / n, b: sum[0] as f32 / n, a: 1.0 })
    }

    /// A quarter as wide and high.
    pub fn small(&self) -> Result<Pixels> { let m = &self.mips[2]; crate::image::read_back_mip(&self.gpu, &self.texture, 2, m.w, m.h) }
    pub fn pixels(&self) -> Result<Pixels> { crate::image::read_back_mip(&self.gpu, &self.texture, 0, self.w, self.h) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Glass, Shape};
    use zei_core::{WHITE, rect};

    fn ground(gpu: &Gpu, turn: f32) -> Surface {
        let mut s = Surface::offscreen(gpu, 1600, 900).unwrap();
        s.frame(1.0, None, (0.0, 0.0), |p| for i in 0..25 { for j in 0..15 {
            p.fill(rect(i as f32 * 64.0, j as f32 * 64.0, 64.0, 64.0), Color::from_hsv((i as f32 / 25.0 + turn).fract(), j as f32 / 15.0, if (i + j) % 3 == 0 { 0.2 } else { 0.95 }));
        } }).unwrap();
        s
    }

    fn differs(a: &Pixels, b: &Pixels) -> u8 { a.data.iter().zip(&b.data).map(|(a, b)| a.abs_diff(*b)).max().unwrap() }

    /// A picture shown again over new ground is the one that would have been drawn, and only the ground near the glass
    /// has been blurred for it.
    #[test]
    fn again_is_the_same_as_anew() {
        let gpu = Gpu::new(false).unwrap();
        let (one, two) = (ground(&gpu, 0.0), ground(&gpu, 0.5));
        let (part, whole) = (Backdrop::new(&gpu, 1600, 900).unwrap(), Backdrop::new(&gpu, 1600, 900).unwrap());
        let at = (420.0, 610.0);
        let draw = |p: &mut Painter| {
            p.glass(&Glass::panel(Shape::new(rect(40.0, 40.0, 420.0, 160.0), 24.0), true));
            p.fill(rect(70.0, 60.0, 100.0, 50.0), WHITE.alpha(0.5));
            p.glass(&Glass::tile(Shape::new(rect(100.0, 80.0, 200.0, 80.0), 14.0), false));
            p.icon(crate::icon::GEAR, zei_core::vec2(200.0, 120.0), 40.0, WHITE, crate::Face::Icon);
        };
        let mut s = Surface::offscreen(&gpu, 500, 260).unwrap();
        s.keep = true;
        part.set_texture(one.texture().unwrap());
        assert!(!s.again(&part, at).unwrap());
        s.frame(1.0, Some(&part), at, draw).unwrap();
        for (n, g) in [&two, &one, &two, &one, &two].into_iter().enumerate() {
            part.set_texture(g.texture().unwrap());
            assert!(s.again(&part, at).unwrap());
            assert_eq!(s.is_flat(), n > 0);
            whole.begun.set(false);
            whole.set_texture(g.texture().unwrap());
            let mut anew = Surface::offscreen(&gpu, 500, 260).unwrap();
            anew.frame(1.0, Some(&whole), at, draw).unwrap();
            let d = differs(&s.pixels().unwrap(), &anew.pixels().unwrap());
            assert!(d <= 3, "picture {n} differs by {d}");
        }
        s.forget();
        assert!(!s.again(&part, at).unwrap());
    }
}
