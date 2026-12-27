// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
use std::path::Path;

use windows::{
    Graphics::DirectX::Direct3D11::IDirect3DSurface,
    Win32::{
        Foundation::{E_INVALIDARG, GENERIC_WRITE},
        Graphics::{Direct2D::{Common::*, *}, Direct3D11::*, Dxgi::{Common::*, IDXGISurface}, Imaging::*},
        System::{Com::*, WinRT::Direct3D11::CreateDirect3D11SurfaceFromDXGISurface},
    },
    core::{HSTRING, Interface, Result, w},
};

use zei_core::Pixels;

use crate::Gpu;

/// A picture on the card, for `Painter::image`.
#[derive(Clone)]
pub struct Image { pub(crate) bitmap: ID2D1Bitmap1, pub w: f32, pub h: f32 }

impl Gpu {
    /// A picture somebody else draws into, as often as they like: a film.
    pub fn film(&self, w: u32, h: u32) -> Result<(Image, IDirect3DSurface)> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: w.max(1), Height: h.max(1), MipLevels: 1, ArraySize: 1, Format: DXGI_FORMAT_B8G8R8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT, BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32, ..Default::default()
        };
        unsafe {
            if let Ok(m) = self.0.ctx.cast::<ID3D11Multithread>() { let _ = m.SetMultithreadProtected(true); }
            let mut texture = None;
            self.0.d3d.CreateTexture2D(&desc, None, Some(&mut texture))?;
            let surface: IDXGISurface = texture.unwrap().cast()?;
            let props = D2D1_BITMAP_PROPERTIES1 { pixelFormat: D2D1_PIXEL_FORMAT { alphaMode: D2D1_ALPHA_MODE_IGNORE, ..BGRA }, dpiX: 96.0, dpiY: 96.0, ..Default::default() };
            let bitmap = self.0.d2d.CreateBitmapFromDxgiSurface(&surface, Some(&props))?;
            Ok((Image { bitmap, w: w as f32, h: h as f32 }, CreateDirect3D11SurfaceFromDXGISurface(&surface)?.cast()?))
        }
    }

    pub fn image(&self, px: &Pixels) -> Result<Image> {
        if px.w == 0 || px.h == 0 || px.data.len() < (px.w * px.h * 4) as usize { return Err(E_INVALIDARG.into()); }
        let props = D2D1_BITMAP_PROPERTIES1 { pixelFormat: BGRA, dpiX: 96.0, dpiY: 96.0, ..Default::default() };
        let bitmap = unsafe {
            self.0.d2d.CreateBitmap(D2D_SIZE_U { width: px.w, height: px.h }, Some(px.data.as_ptr().cast()), px.w * 4, &props)?
        };
        Ok(Image { bitmap, w: px.w as f32, h: px.h as f32 })
    }
}

pub(crate) const BGRA: D2D1_PIXEL_FORMAT = D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED };

pub(crate) fn wic() -> Result<IWICImagingFactory> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
    }
}

pub(crate) fn read(wic: &IWICImagingFactory, source: IWICBitmapSource, max: u32) -> Result<Pixels> {
    unsafe {
        let (mut w, mut h) = (0, 0);
        source.GetSize(&mut w, &mut h)?;
        let mut source = source;
        if max > 0 && w.max(h) > max {
            let k = max as f32 / w.max(h) as f32;
            (w, h) = (((w as f32 * k) as u32).max(1), ((h as f32 * k) as u32).max(1));
            let scaler = wic.CreateBitmapScaler()?;
            scaler.Initialize(&source, w, h, WICBitmapInterpolationModeFant)?;
            source = scaler.cast()?;
        }
        let converter = wic.CreateFormatConverter()?;
        converter.Initialize(&source, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let mut px = Pixels::new(w, h);
        converter.CopyPixels(std::ptr::null(), w * 4, &mut px.data)?;
        Ok(px)
    }
}

/// Reads a picture file; `max` limits the longer side (0: as it is). Any thread.
pub fn decode(path: &Path, max: u32) -> Result<Pixels> {
    unsafe {
        let wic = wic()?;
        let decoder = wic.CreateDecoderFromFilename(&HSTRING::from(path), None, windows::Win32::Foundation::GENERIC_READ, WICDecodeMetadataCacheOnDemand)?;
        let frame = decoder.GetFrame(0)?;
        let turn = turned(&frame);
        // Turned after it has been made small: that is far less to turn.
        let px = read(&wic, frame.cast()?, max)?;
        let Some(turn) = turn else { return Ok(px) };
        let (bitmap, turner) = (wic.CreateBitmapFromMemory(px.w, px.h, &GUID_WICPixelFormat32bppPBGRA, px.w * 4, &px.data)?, wic.CreateBitmapFlipRotator()?);
        turner.Initialize(&bitmap, turn)?;
        read(&wic, turner.cast()?, 0)
    }
}

/// How a photograph has to be turned to stand upright; a camera writes down how it was held.
fn turned(frame: &IWICBitmapFrameDecode) -> Option<WICBitmapTransformOptions> {
    let value = unsafe {
        let about = frame.GetMetadataQueryReader().ok()?;
        let mut v = Default::default();
        [w!("/app1/ifd/{ushort=274}"), w!("/ifd/{ushort=274}")].into_iter().find_map(|q| { about.GetMetadataByName(q, &mut v).ok()?; u32::try_from(&v).ok() })?
    };
    Some(match value {
        2 => WICBitmapTransformFlipHorizontal, 3 => WICBitmapTransformRotate180, 4 => WICBitmapTransformFlipVertical,
        5 => WICBitmapTransformOptions(WICBitmapTransformRotate270.0 | WICBitmapTransformFlipHorizontal.0), 6 => WICBitmapTransformRotate90,
        7 => WICBitmapTransformOptions(WICBitmapTransformRotate90.0 | WICBitmapTransformFlipHorizontal.0), 8 => WICBitmapTransformRotate270,
        _ => return None,
    })
}

/// Width and height without reading the picture.
pub fn picture_size(path: &Path) -> Option<(u32, u32)> {
    unsafe {
        let decoder = wic().ok()?.CreateDecoderFromFilename(&HSTRING::from(path), None, windows::Win32::Foundation::GENERIC_READ, WICDecodeMetadataCacheOnDemand).ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let (mut w, mut h) = (0, 0);
        frame.GetSize(&mut w, &mut h).ok()?;
        Some(if turned(&frame).is_some_and(|t| t.0 & 1 != 0) { (h, w) } else { (w, h) })
    }
}

pub fn decode_bytes(bytes: &[u8], max: u32) -> Result<Pixels> {
    unsafe {
        let wic = wic()?;
        let stream = wic.CreateStream()?;
        stream.InitializeFromMemory(bytes)?;
        let decoder = wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?;
        read(&wic, decoder.GetFrame(0)?.cast()?, max)
    }
}

pub fn save_png(px: &Pixels, path: &Path) -> Result<()> { save(px, path, &GUID_ContainerFormatPng) }
/// For pictures without holes; much smaller.
pub fn save_jpg(px: &Pixels, path: &Path) -> Result<()> { save(px, path, &GUID_ContainerFormatJpeg) }
fn save(px: &Pixels, path: &Path, kind: &windows::core::GUID) -> Result<()> {
    unsafe {
        let wic = wic()?;
        let stream = wic.CreateStream()?;
        stream.InitializeFromFilename(&HSTRING::from(path), GENERIC_WRITE.0)?;
        let encoder = wic.CreateEncoder(kind, std::ptr::null())?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        encoder.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
        let frame = frame.unwrap();
        frame.Initialize(None)?;
        frame.SetSize(px.w, px.h)?;
        let bitmap = wic.CreateBitmapFromMemory(px.w, px.h, &GUID_WICPixelFormat32bppPBGRA, px.w * 4, &px.data)?;
        frame.WriteSource(&bitmap, std::ptr::null())?;
        frame.Commit()?;
        encoder.Commit()
    }
}

/// Copies a texture back from the card.
pub(crate) fn read_back(gpu: &Gpu, texture: &ID3D11Texture2D) -> Result<Pixels> {
    unsafe {
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        texture.GetDesc(&mut desc);
        let staging = D3D11_TEXTURE2D_DESC {
            Usage: D3D11_USAGE_STAGING, BindFlags: 0, CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32, MiscFlags: 0, MipLevels: 1, ..desc
        };
        let mut copy = None;
        gpu.0.d3d.CreateTexture2D(&staging, None, Some(&mut copy))?;
        let copy = copy.unwrap();
        gpu.0.ctx.CopySubresourceRegion(&copy, 0, 0, 0, 0, texture, 0, None);
        let mut map = D3D11_MAPPED_SUBRESOURCE::default();
        gpu.0.ctx.Map(&copy, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
        let mut px = Pixels::new(desc.Width, desc.Height);
        for (y, row) in px.data.chunks_exact_mut(desc.Width as usize * 4).enumerate() {
            row.copy_from_slice(std::slice::from_raw_parts(map.pData.cast::<u8>().add(y * map.RowPitch as usize), row.len()));
        }
        gpu.0.ctx.Unmap(&copy, 0);
        Ok(px)
    }
}

/// Copies one mip level back from the card.
pub(crate) fn read_back_mip(gpu: &Gpu, texture: &ID3D11Texture2D, mip: u32, w: u32, h: u32) -> Result<Pixels> {
    unsafe {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: w, Height: h, MipLevels: 1, ArraySize: 1, Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32, ..Default::default()
        };
        let mut one = None;
        gpu.0.d3d.CreateTexture2D(&desc, None, Some(&mut one))?;
        let one = one.unwrap();
        gpu.0.ctx.CopySubresourceRegion(&one, 0, 0, 0, 0, texture, mip, None);
        read_back(gpu, &one)
    }
}
