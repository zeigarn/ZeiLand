// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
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
        Ok(Backdrop { gpu: gpu.clone(), w, h, texture, all: all.unwrap(), mips, spare })
    }

    pub(crate) fn view(&self) -> &ID3D11ShaderResourceView { &self.all }
    pub(crate) fn levels(&self) -> u32 { LEVELS }

    /// Paints the picture (a wallpaper fitted to the screen, or anything for a test).
    pub fn paint(&self, draw: impl FnOnce(&mut Painter)) -> Result<()> {
        let mut s = Surface::offscreen(&self.gpu, self.w, self.h)?;
        s.frame(1.0, None, (0.0, 0.0), draw)?;
        unsafe { self.gpu.0.ctx.CopySubresourceRegion(&self.texture, 0, 0, 0, 0, s.texture().unwrap(), 0, None) };
        self.blur();
        Ok(())
    }

    pub fn set_image(&self, px: &Pixels, place: Rect, background: Color) -> Result<()> {
        let image: Image = self.gpu.image(px)?;
        let all = zei_core::rect(0.0, 0.0, self.w as f32, self.h as f32);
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
        self.blur();
    }

    fn blur(&self) {
        let (g, ctx) = (&self.gpu.0.glass, &self.gpu.0.ctx);
        for i in 1..self.mips.len() {
            let (from, to, spare) = (&self.mips[i - 1], &self.mips[i], &self.spare[i - 1]);
            let size = (to.w, to.h);
            g.down_pass(ctx, &from.srv, &to.rtv, size, (from.w, from.h));
            g.gauss_pass(ctx, &to.srv, &spare.rtv, size, [1.0, 0.0]);
            g.gauss_pass(ctx, &spare.srv, &to.rtv, size, [0.0, 1.0]);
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
