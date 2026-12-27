// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
use windows::{
    Win32::Graphics::{Direct3D::*, Direct3D11::*},
    core::Result,
};
use zei_core::{BLACK, CREAM, Color, Rect, Vec2};

use crate::{Backdrop, Gpu};

pub const MAX_SHAPES: usize = 16;

/// One rounded shape of a piece of glass. `exponent` 2 gives circular corners (capsules, circles); about 2.6 the
/// softer, continuous ones for panels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape { pub rect: Rect, pub radius: f32, pub exponent: f32 }

impl Shape {
    pub fn new(rect: Rect, radius: f32) -> Shape {
        let half = rect.w.min(rect.h) / 2.0;
        if radius >= half - 0.5 { return Shape { rect, radius: half.max(0.0), exponent: 2.0 }; }
        // A superellipse corner reads smaller than a circular one of the same radius.
        Shape { rect, radius: (radius * 1.22).min(half), exponent: 2.6 }
    }
    pub fn capsule(rect: Rect) -> Shape { Shape { rect, radius: rect.w.min(rect.h) / 2.0, exponent: 2.0 } }
}

/// A piece of glass made of shapes that melt together when they come closer than `blend`.
#[derive(Clone, Debug)]
pub struct Glass {
    pub shapes: Vec<Shape>,
    pub blend: f32,
    pub tint: Color,
    pub saturation: f32,
    pub brightness: f32,
    /// 0 clear, 1 about 3 px, each step doubles.
    pub blur: f32,
    pub opacity: f32,
    pub bezel: f32,
    pub thickness: f32,
    pub dispersion: f32,
    pub rim: f32,
    pub rim_width: f32,
    pub shadow: f32,
    pub shadow_soft: f32,
    pub shadow_down: f32,
    pub inner: f32,
    pub glow: Option<(Vec2, f32, f32)>,
    /// How much further the tint goes where the ground behind is as bright as the glass is dark, or the other way.
    pub adapt: f32,
    /// Not glass at all: takes away what was drawn before, so that what lies under our window shows (live previews).
    pub cut: bool,
    /// Nothing of it shows outside, in pixels; the painter sets this from its clips.
    pub clip: Option<Rect>,
}

impl Glass {
    /// The dock and other thin bars: clear, strongly bent at the edge.
    pub fn bar(shape: Shape, dark: bool) -> Glass {
        Glass {
            shapes: vec![shape], blend: 0.0,
            tint: if dark { zei_core::DUSK.alpha(0.30) } else { CREAM.alpha(0.34) },
            saturation: 1.45, brightness: if dark { 0.94 } else { 1.08 }, blur: 1.6, opacity: 1.0,
            bezel: 18.0, thickness: 26.0, dispersion: 0.10, rim: if dark { 0.62 } else { 0.85 }, rim_width: 1.5,
            shadow: 0.30, shadow_soft: 26.0, shadow_down: 7.0, inner: 0.05, adapt: 0.62, glow: None, cut: false, clip: None,
        }
    }
    /// Panels with text on them: softer behind, so everything stays easy to read.
    pub fn panel(shape: Shape, dark: bool) -> Glass {
        Glass {
            tint: if dark { zei_core::DUSK.alpha(0.46) } else { zei_core::rgb(0xFBF5E8).alpha(0.52) },
            blur: 3.2, bezel: 22.0, thickness: 34.0, adapt: 0.55, shadow: 0.36, shadow_soft: 44.0, shadow_down: 14.0, rim: if dark { 0.5 } else { 0.8 },
            ..Glass::bar(shape, dark)
        }
    }
    /// Small pieces lying on other glass or directly on the desktop: buttons, tiles.
    pub fn tile(shape: Shape, dark: bool) -> Glass {
        Glass {
            tint: if dark { zei_core::rgb(0x2A1C46).alpha(0.56) } else { zei_core::rgb(0xFFFBF2).alpha(0.64) },
            blur: 3.4, bezel: 10.0, thickness: 12.0, dispersion: 0.06, shadow: 0.14, shadow_soft: 12.0, shadow_down: 3.0,
            rim: if dark { 0.10 } else { 0.25 }, rim_width: 1.0, inner: 0.0, adapt: 0.45, ..Glass::bar(shape, dark)
        }
    }
    /// A little smaller than what is seen through it: nothing behind may show at the edges.
    pub fn hole(mut shape: Shape) -> Glass {
        (shape.rect, shape.radius) = (shape.rect.inset(1.0), (shape.radius - 1.0).max(0.0));
        Glass { cut: true, tint: BLACK, blur: 0.0, thickness: 0.0, dispersion: 0.0, rim: 0.0, shadow: 0.0, inner: 0.0, adapt: 0.0, ..Glass::bar(shape, true) }
    }
    /// Which part of the ground can show in it, bent light included.
    pub(crate) fn seen_through(&self) -> Rect { self.shapes.iter().fold(Rect::ZERO, |r, s| r.union(&s.rect)).inset(-(self.thickness + self.bezel + 8.0)) }
    pub fn with(mut self, shape: Shape) -> Glass { self.shapes.push(shape); self }
    pub fn blend(self, blend: f32) -> Glass { Glass { blend, ..self } }
    pub fn opacity(self, opacity: f32) -> Glass { Glass { opacity: self.opacity * opacity, ..self } }
    pub fn tint(self, tint: Color) -> Glass { Glass { tint, ..self } }
    pub fn no_shadow(self) -> Glass { Glass { shadow: 0.0, ..self } }
    pub fn blur(self, blur: f32) -> Glass { Glass { blur, ..self } }
    pub fn solid(self, color: Color) -> Glass { Glass { tint: color, ..self } }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct GlassBuffer {
    surface: [f32; 2], origin: [f32; 2],
    backdrop: [f32; 2], count: f32, blend: f32,
    bounds: [f32; 4], tint: [f32; 4], look: [f32; 4], lens: [f32; 4], rim: [f32; 4], shadow: [f32; 4], glow: [f32; 4], more: [f32; 4],
    shapes: [[f32; 4]; MAX_SHAPES * 2],
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct BlurBuffer { texel: [f32; 2], dir: [f32; 2], area: [f32; 4] }

pub(crate) struct GlassPipeline {
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    blur_vs: ID3D11VertexShader,
    down: ID3D11PixelShader,
    gauss: ID3D11PixelShader,
    buffer: ID3D11Buffer,
    blur_buffer: ID3D11Buffer,
    sampler: ID3D11SamplerState,
    over: ID3D11BlendState,
    cut: ID3D11BlendState,
    /// Draws only within a part of the picture.
    part: ID3D11RasterizerState,
}

macro_rules! shader { ($name:literal) => { include_bytes!(concat!(env!("OUT_DIR"), "/", $name, ".cso")) }; }

impl GlassPipeline {
    pub fn new(d: &ID3D11Device) -> Result<GlassPipeline> {
        unsafe {
            let vertex = |code: &[u8]| -> Result<ID3D11VertexShader> {
                let mut s = None; d.CreateVertexShader(code, None, Some(&mut s))?; Ok(s.unwrap())
            };
            let pixel = |code: &[u8]| -> Result<ID3D11PixelShader> {
                let mut s = None; d.CreatePixelShader(code, None, Some(&mut s))?; Ok(s.unwrap())
            };
            let buffer = |size: usize| -> Result<ID3D11Buffer> {
                let desc = D3D11_BUFFER_DESC { ByteWidth: size as u32, Usage: D3D11_USAGE_DEFAULT, BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32, ..Default::default() };
                let mut b = None; d.CreateBuffer(&desc, None, Some(&mut b))?; Ok(b.unwrap())
            };
            let mut sampler = None;
            d.CreateSamplerState(&D3D11_SAMPLER_DESC {
                Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR, AddressU: D3D11_TEXTURE_ADDRESS_MIRROR, AddressV: D3D11_TEXTURE_ADDRESS_MIRROR,
                AddressW: D3D11_TEXTURE_ADDRESS_CLAMP, MaxLOD: f32::MAX, ..Default::default()
            }, Some(&mut sampler))?;
            let mut blend = D3D11_BLEND_DESC::default();
            blend.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
                BlendEnable: true.into(), SrcBlend: D3D11_BLEND_ONE, DestBlend: D3D11_BLEND_INV_SRC_ALPHA, BlendOp: D3D11_BLEND_OP_ADD,
                SrcBlendAlpha: D3D11_BLEND_ONE, DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA, BlendOpAlpha: D3D11_BLEND_OP_ADD,
                RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
            };
            let mut over = None;
            d.CreateBlendState(&blend, Some(&mut over))?;
            let mut cut = None;
            blend.RenderTarget[0].SrcBlend = D3D11_BLEND_ZERO;
            blend.RenderTarget[0].SrcBlendAlpha = D3D11_BLEND_ZERO;
            d.CreateBlendState(&blend, Some(&mut cut))?;
            let mut part = None;
            d.CreateRasterizerState(&D3D11_RASTERIZER_DESC { FillMode: D3D11_FILL_SOLID, CullMode: D3D11_CULL_NONE, DepthClipEnable: true.into(), ScissorEnable: true.into(), ..Default::default() }, Some(&mut part))?;
            Ok(GlassPipeline {
                part: part.unwrap(),
                vs: vertex(shader!("glass_vs"))?, ps: pixel(shader!("glass_ps"))?,
                blur_vs: vertex(shader!("blur_vs"))?, down: pixel(shader!("blur_down"))?, gauss: pixel(shader!("blur_gauss"))?,
                buffer: buffer(size_of::<GlassBuffer>())?, blur_buffer: buffer(size_of::<BlurBuffer>())?,
                sampler: sampler.unwrap(), over: over.unwrap(), cut: cut.unwrap(),
            })
        }
    }

    fn bind(&self, ctx: &ID3D11DeviceContext, target: &ID3D11RenderTargetView, w: u32, h: u32) {
        unsafe {
            ctx.OMSetRenderTargets(Some(&[Some(target.clone())]), None);
            ctx.RSSetViewports(Some(&[D3D11_VIEWPORT { Width: w as f32, Height: h as f32, MaxDepth: 1.0, ..Default::default() }]));
            ctx.RSSetState(None);
            ctx.OMSetDepthStencilState(None, 0);
            ctx.IASetInputLayout(None);
            ctx.PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
        }
    }

    pub fn down_pass(&self, ctx: &ID3D11DeviceContext, src: &ID3D11ShaderResourceView, dst: &ID3D11RenderTargetView, size: (u32, u32), src_size: (u32, u32), part: Rect) {
        self.pass(ctx, &self.down, src, dst, size, part, BlurBuffer { texel: [1.0 / src_size.0 as f32, 1.0 / src_size.1 as f32], ..Default::default() });
    }
    pub fn gauss_pass(&self, ctx: &ID3D11DeviceContext, src: &ID3D11ShaderResourceView, dst: &ID3D11RenderTargetView, size: (u32, u32), dir: [f32; 2], part: Rect) {
        self.pass(ctx, &self.gauss, src, dst, size, part, BlurBuffer { texel: [1.0 / size.0 as f32, 1.0 / size.1 as f32], dir, ..Default::default() });
    }

    fn pass(&self, ctx: &ID3D11DeviceContext, ps: &ID3D11PixelShader, src: &ID3D11ShaderResourceView, dst: &ID3D11RenderTargetView, size: (u32, u32), part: Rect, b: BlurBuffer) {
        unsafe {
            ctx.PSSetShaderResources(0, Some(&[None]));
            self.bind(ctx, dst, size.0, size.1);
            ctx.RSSetState(&self.part);
            ctx.RSSetScissorRects(Some(&[windows::Win32::Foundation::RECT { left: part.x as i32, top: part.y as i32, right: part.right().ceil() as i32, bottom: part.bottom().ceil() as i32 }]));
            ctx.OMSetBlendState(None, None, u32::MAX);
            ctx.UpdateSubresource(&self.blur_buffer, 0, None, (&raw const b).cast(), 0, 0);
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            ctx.VSSetShader(&self.blur_vs, None);
            ctx.PSSetShader(ps, None);
            ctx.PSSetConstantBuffers(0, Some(&[Some(self.blur_buffer.clone())]));
            ctx.PSSetShaderResources(0, Some(&[Some(src.clone())]));
            ctx.Draw(3, 0);
            ctx.PSSetShaderResources(0, Some(&[None]));
        }
    }

    /// Draws one piece of glass; shapes and lengths are already in pixels.
    pub fn draw(&self, gpu: &Gpu, target: &ID3D11RenderTargetView, size: (u32, u32), backdrop: &Backdrop, origin: (f32, f32), g: &Glass) {
        let count = g.shapes.len().min(MAX_SHAPES);
        if count == 0 || g.opacity <= 0.002 { return; }
        let mut around = g.shapes[..count].iter().fold(Rect::ZERO, |r, s| r.union(&s.rect));
        if around.is_empty() { return; }
        around = around.inset(-(g.shadow_soft + 2.0 + g.blend));
        around.h += g.shadow_down.max(0.0);
        let mut around = around.intersect(&zei_core::rect(0.0, 0.0, size.0 as f32, size.1 as f32));
        if let Some(c) = &g.clip { around = around.intersect(c); }
        if around.is_empty() { return; }

        let mut shapes = [[0.0; 4]; MAX_SHAPES * 2];
        for (i, s) in g.shapes[..count].iter().enumerate() {
            shapes[i * 2] = [s.rect.cx(), s.rect.cy(), s.rect.w / 2.0, s.rect.h / 2.0];
            shapes[i * 2 + 1] = [s.radius.max(0.01), s.exponent, 0.0, 0.0];
        }
        let (glow, radius, strength) = g.glow.unwrap_or((Vec2::ZERO, 1.0, 0.0));
        let light = zei_core::vec2(-0.55, -0.835); // from the upper left
        let b = GlassBuffer {
            surface: [size.0 as f32, size.1 as f32], origin: [origin.0, origin.1],
            backdrop: [backdrop.w as f32, backdrop.h as f32], count: count as f32, blend: g.blend,
            bounds: [around.x, around.y, around.right(), around.bottom()],
            tint: [g.tint.r, g.tint.g, g.tint.b, g.tint.a],
            look: [g.saturation, g.brightness, g.blur.clamp(0.0, (backdrop.levels() - 1) as f32), g.opacity],
            lens: [g.bezel.max(0.5), g.thickness, g.dispersion, 1.0 / 1.5],
            rim: [g.rim, g.rim_width, light.x, light.y],
            shadow: [g.shadow, g.shadow_soft.max(0.5), g.shadow_down, g.inner],
            glow: [glow.x, glow.y, radius, strength],
            more: [g.adapt, (backdrop.levels() - 1) as f32, 0.0, 0.0],
            shapes,
        };
        let ctx = &gpu.0.ctx;
        unsafe {
            self.bind(ctx, target, size.0, size.1);
            ctx.OMSetBlendState(if g.cut { &self.cut } else { &self.over }, None, u32::MAX);
            ctx.UpdateSubresource(&self.buffer, 0, None, (&raw const b).cast(), 0, 0);
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            ctx.VSSetShader(&self.vs, None);
            ctx.PSSetShader(&self.ps, None);
            ctx.VSSetConstantBuffers(0, Some(&[Some(self.buffer.clone())]));
            ctx.PSSetConstantBuffers(0, Some(&[Some(self.buffer.clone())]));
            ctx.PSSetShaderResources(0, Some(&[Some(backdrop.view().clone())]));
            ctx.Draw(4, 0);
            ctx.PSSetShaderResources(0, Some(&[None]));
        }
    }
}
