use std::path::Path;

use windows::{
    Win32::{
        Foundation::{E_INVALIDARG, GENERIC_WRITE},
        Graphics::{Direct2D::{Common::*, *}, Direct3D11::*, Dxgi::Common::*, Imaging::*},
        System::Com::*,
    },
    core::{HSTRING, Interface, Result},
};

use crate::Gpu;

/// Premultiplied BGRA, rows top to bottom. Can be made on any thread and handed over.
#[derive(Clone, Default)]
pub struct Pixels { pub w: u32, pub h: u32, pub data: Vec<u8> }

impl Pixels {
    pub fn new(w: u32, h: u32) -> Pixels { Pixels { w, h, data: vec![0; (w * h * 4) as usize] } }
    pub fn at(&self, x: u32, y: u32) -> [u8; 4] { let i = ((y * self.w + x) * 4) as usize; self.data[i..i + 4].try_into().unwrap() }

    /// The average of the coloured parts, for tints taken from a cover or an icon.
    pub fn accent(&self) -> zei_core::Color {
        let (mut sum, mut weight) = ([0f32; 3], 0f32);
        let step = (self.w * self.h / 4096).max(1) as usize;
        for p in self.data.as_chunks::<4>().0.iter().step_by(step) {
            let a = p[3] as f32 / 255.0;
            if a < 0.5 { continue; }
            let c = [p[2] as f32 / 255.0, p[1] as f32 / 255.0, p[0] as f32 / 255.0];
            let (max, min) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
            let w = (max - min) * (max - min) * 4.0 + 0.002;
            for i in 0..3 { sum[i] += c[i] * w; }
            weight += w;
        }
        if weight <= 0.0 { return zei_core::rgb(0x8E8E93); }
        zei_core::Color { r: sum[0] / weight, g: sum[1] / weight, b: sum[2] / weight, a: 1.0 }
    }
}

/// A picture on the card, for `Painter::image`.
#[derive(Clone)]
pub struct Image { pub(crate) bitmap: ID2D1Bitmap1, pub w: f32, pub h: f32 }

impl Gpu {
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

fn wic() -> Result<IWICImagingFactory> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
    }
}

fn read(wic: &IWICImagingFactory, source: IWICBitmapSource, max: u32) -> Result<Pixels> {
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
        read(&wic, decoder.GetFrame(0)?.cast()?, max)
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

pub fn save_png(px: &Pixels, path: &Path) -> Result<()> {
    unsafe {
        let wic = wic()?;
        let stream = wic.CreateStream()?;
        stream.InitializeFromFilename(&HSTRING::from(path), GENERIC_WRITE.0)?;
        let encoder = wic.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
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
