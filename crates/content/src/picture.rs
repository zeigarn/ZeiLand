// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Pictures from bytes and back: PNG and whatever else Windows can read, and the bare bitmaps of the clipboard.
use std::ptr::null;

use windows::{
    Win32::{
        Foundation::{E_FAIL, E_INVALIDARG},
        Graphics::Imaging::*,
        System::Com::*,
        UI::Shell::SHCreateMemStream,
    },
    core::{Interface, Result},
};
use zei_core::Pixels;

/// Larger is no picture anybody copies, only a broken or hostile header.
fn sane(w: u32, h: u32) -> bool { w > 0 && h > 0 && w as u64 * h as u64 <= 200_000_000 }

fn wic() -> Result<IWICImagingFactory> { unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) } }

/// Reads a picture from memory; the longer side becomes `max` at most (0: as it is). Also gives its real size.
pub fn decode(bytes: &[u8], max: u32) -> Result<(Pixels, (u32, u32))> {
    let stream = unsafe { SHCreateMemStream(Some(bytes)) }.ok_or(E_FAIL)?;
    decode_stream(&stream, max)
}

pub fn decode_stream(stream: &IStream, max: u32) -> Result<(Pixels, (u32, u32))> {
    unsafe {
        let wic = wic()?;
        let decoder = wic.CreateDecoderFromStream(stream, null(), WICDecodeMetadataCacheOnDemand)?;
        read(&wic, decoder.GetFrame(0)?.cast()?, max)
    }
}

/// A smaller copy, if it is larger than that.
pub fn shrink(px: &Pixels, max: u32) -> Result<Pixels> {
    if px.w.max(px.h) <= max { return Ok(px.clone()); }
    unsafe {
        let wic = wic()?;
        let bitmap = wic.CreateBitmapFromMemory(px.w, px.h, &GUID_WICPixelFormat32bppPBGRA, px.w * 4, &px.data)?;
        Ok(read(&wic, bitmap.cast()?, max)?.0)
    }
}

fn read(wic: &IWICImagingFactory, mut source: IWICBitmapSource, max: u32) -> Result<(Pixels, (u32, u32))> {
    unsafe {
        let (mut w, mut h) = (0, 0);
        source.GetSize(&mut w, &mut h)?;
        if !sane(w, h) { return Err(E_INVALIDARG.into()); }
        let real = (w, h);
        // To premultiplied first: scaling would mix in the colours behind see-through parts.
        let converter = wic.CreateFormatConverter()?;
        converter.Initialize(&source, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        source = converter.cast()?;
        if max > 0 && w.max(h) > max {
            let k = max as f32 / w.max(h) as f32;
            (w, h) = (((w as f32 * k) as u32).max(1), ((h as f32 * k) as u32).max(1));
            let scaler = wic.CreateBitmapScaler()?;
            scaler.Initialize(&source, w, h, WICBitmapInterpolationModeFant)?;
            source = scaler.cast()?;
        }
        let mut data = vec![0; w as usize * h as usize * 4];
        source.CopyPixels(null(), w * 4, &mut data)?;
        Ok((Pixels { w, h, data }, real))
    }
}

pub fn encode_png(px: &Pixels) -> Result<Vec<u8>> {
    unsafe {
        let wic = wic()?;
        let stream = SHCreateMemStream(None).ok_or(E_FAIL)?;
        let encoder = wic.CreateEncoder(&GUID_ContainerFormatPng, null())?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        encoder.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
        let frame = frame.ok_or(E_FAIL)?;
        frame.Initialize(None)?;
        frame.SetSize(px.w, px.h)?;
        let bitmap = wic.CreateBitmapFromMemory(px.w, px.h, &GUID_WICPixelFormat32bppPBGRA, px.w * 4, &px.data)?;
        // Without anything see-through a quarter of the bytes says nothing; the encoder is faster without them, too.
        let mut format = if opaque(px) { GUID_WICPixelFormat24bppBGR } else { GUID_WICPixelFormat32bppBGRA };
        frame.SetPixelFormat(&mut format)?;
        frame.WriteSource(&bitmap, null())?;
        frame.Commit()?;
        encoder.Commit()?;
        let mut end = 0;
        stream.Seek(0, STREAM_SEEK_END, Some(&mut end))?;
        stream.Seek(0, STREAM_SEEK_SET, None)?;
        let mut out = vec![0u8; end as usize];
        let mut n = 0;
        stream.Read(out.as_mut_ptr().cast(), out.len() as u32, Some(&mut n)).ok()?;
        out.truncate(n as usize);
        Ok(out)
    }
}

fn opaque(px: &Pixels) -> bool { px.data.as_chunks::<4>().0.iter().all(|p| p[3] == 255) }

/// The part of the bytes that is the PNG: the clipboard hands out whole blocks of memory, with leftovers behind it.
pub fn png_part(bytes: &[u8]) -> Option<&[u8]> {
    let mut at = 8;
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") { return None; }
    loop {
        let head = bytes.get(at..at + 8)?;
        at = at.checked_add(12)?.checked_add(u32::from_be_bytes(head[..4].try_into().unwrap()) as usize)?;
        if &head[4..] == b"IEND" { return bytes.get(..at); }
    }
}

/// Reads a bitmap without a file around it (CF_DIB, CF_DIBV5), as programs of every age put them on the clipboard.
pub fn from_dib(dib: &[u8]) -> Option<Pixels> {
    let u16_at = |i: usize| Some(u16::from_le_bytes(dib.get(i..i + 2)?.try_into().unwrap()));
    let u32_at = |i: usize| Some(u32::from_le_bytes(dib.get(i..i + 4)?.try_into().unwrap()));
    let head = u32_at(0)? as usize;
    if head < 40 { return None; }
    let (w, h) = (u32_at(4)? as i32, u32_at(8)? as i32);
    let (bits, packing, used) = (u16_at(14)? as usize, u32_at(16)?, u32_at(32)? as usize);
    let (upside_down, h) = (h > 0, h.unsigned_abs());
    if w <= 0 || !sane(w as u32, h) || !matches!(bits, 1 | 4 | 8 | 16 | 24 | 32) { return None; }
    let w = w as u32;
    // 0: plain, 3: with masks for the colours; packed ones have not been seen on a clipboard for decades.
    let masks = match (packing, bits) {
        (0, 16) => [0x7C00, 0x3E0, 0x1F, 0],
        (0, _) => [0xFF0000, 0xFF00, 0xFF, if head >= 56 { u32_at(52)? } else { 0 }],
        (3 | 6, 16 | 32) => [u32_at(40)?, u32_at(44)?, u32_at(48)?, if head >= 56 || packing == 6 { u32_at(52)? } else { 0 }],
        _ => return None,
    };
    // Masks behind an old short header; a long one has them inside.
    let mut at = head + if head == 40 { match packing { 3 => 12, 6 => 16, _ => 0 } } else { 0 };
    let colours = if bits <= 8 { if used == 0 { 1 << bits } else { used.min(256) } } else { used.min(256) };
    let table = dib.get(at..at + colours * 4)?;
    at += colours * 4;
    let stride = (w as usize * bits).div_ceil(32) * 4;
    let rows = dib.get(at..)?;
    if rows.len() < stride * h as usize { return None; }

    let part = |v: u32, mask: u32| {
        if mask == 0 { return 0; }
        let most = mask >> mask.trailing_zeros();
        (((v & mask) >> mask.trailing_zeros()) as u64 * 255 / most as u64) as u8
    };
    let mut px = Pixels::new(w, h);
    let mut seen_alpha = false;
    for y in 0..h as usize {
        let row = &rows[stride * if upside_down { h as usize - 1 - y } else { y }..][..stride];
        let out = &mut px.data[y * w as usize * 4..][..w as usize * 4];
        for (x, p) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            *p = match bits {
                24 => [row[x * 3], row[x * 3 + 1], row[x * 3 + 2], 255],
                32 if masks[..3] == [0xFF0000, 0xFF00, 0xFF] => {
                    let v = &row[x * 4..x * 4 + 4];
                    [v[0], v[1], v[2], if masks[3] == 0xFF000000 { v[3] } else { 0 }]
                }
                16 | 32 => {
                    let v = if bits == 16 { u16::from_le_bytes([row[x * 2], row[x * 2 + 1]]) as u32 } else { u32::from_le_bytes(row[x * 4..x * 4 + 4].try_into().unwrap()) };
                    [part(v, masks[2]), part(v, masks[1]), part(v, masks[0]), part(v, masks[3])]
                }
                _ => {
                    let i = (row[x * bits / 8] >> (8 - bits - x * bits % 8)) as usize & ((1 << bits) - 1);
                    table.get(i * 4..i * 4 + 3).map_or([0, 0, 0, 255], |c| [c[0], c[1], c[2], 255])
                }
            };
            seen_alpha |= p[3] != 0;
        }
    }
    // A fourth byte that is zero everywhere was never meant as "see-through".
    for p in px.data.as_chunks_mut::<4>().0 {
        if !seen_alpha { p[3] = 255; }
        if p[3] != 255 { for c in 0..3 { p[c] = (p[c] as u32 * p[3] as u32 / 255) as u8; } }
    }
    Some(px)
}

/// The same the other way: what programs that know no PNG paste. The format it belongs in goes with it.
pub fn to_dib(px: &Pixels) -> (bool, Vec<u8>) {
    let v5 = !opaque(px);
    let head = if v5 { 124usize } else { 40 };
    let mut out = vec![0u8; head];
    let mut put = |i: usize, v: u32| out[i..i + 4].copy_from_slice(&v.to_le_bytes());
    put(0, head as u32);
    put(4, px.w);
    put(8, px.h);
    put(12, 1 | 32 << 16); // one plane, 32 bits
    put(20, px.w * px.h * 4);
    if v5 {
        put(16, 3);
        for (i, mask) in [0xFF0000, 0xFF00, 0xFF, 0xFF000000].into_iter().enumerate() { put(40 + i * 4, mask); }
        put(56, 0x73524742); // sRGB
        put(108, 4); // for looking at
    }
    out.reserve(px.data.len());
    for row in px.data.chunks_exact(px.w as usize * 4).rev() {
        for p in row.as_chunks::<4>().0 {
            let a = p[3] as u32;
            out.extend(if a == 0 || a == 255 { *p } else { [0, 1, 2, 3].map(|c| if c == 3 { p[3] } else { (p[c] as u32 * 255 / a).min(255) as u8 }) });
        }
    }
    (v5, out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sys::Com;

    fn picture(w: u32, h: u32, a: impl Fn(u32, u32) -> u8) -> Pixels {
        let mut px = Pixels::new(w, h);
        for y in 0..h { for x in 0..w {
            let a = a(x, y) as u32;
            px.set(x, y, [(x * 20 % 256 * a / 255) as u8, (y * 30 % 256 * a / 255) as u8, (77 * a / 255) as u8, a as u8]);
        } }
        px
    }
    fn head(w: i32, h: i32, bits: u16, packing: u32, used: u32) -> Vec<u8> {
        let mut d = vec![];
        d.extend(40u32.to_le_bytes()); d.extend(w.to_le_bytes()); d.extend(h.to_le_bytes()); d.extend(1u16.to_le_bytes()); d.extend(bits.to_le_bytes());
        for v in [packing, 0, 0, 0, used, 0] { d.extend(v.to_le_bytes()); }
        d
    }

    #[test]
    fn png_and_back() {
        let _com = Com::new(COINIT_MULTITHREADED);
        for a in [|_, _| 255u8, |x, _| if x < 3 { 0 } else { 255 }] {
            let px = picture(13, 7, a);
            let mut png = encode_png(&px).unwrap();
            let n = png.len();
            png.extend([0; 9]); // what the clipboard leaves behind it
            assert_eq!(png_part(&png).unwrap().len(), n);
            let (back, size) = decode(png_part(&png).unwrap(), 0).unwrap();
            assert!(back == px && size == (13, 7));
        }
        assert!(png_part(b"\x89PNG\r\n\x1a\n\xff\xff\xff\xffIHDR").is_none() && png_part(b"GIF").is_none());
        let (small, size) = decode(&encode_png(&picture(200, 100, |_, _| 255)).unwrap(), 50).unwrap();
        assert_eq!((small.w, small.h, size), (50, 25, (200, 100)));
        assert_eq!(shrink(&small, 10).unwrap().w, 10);
        assert!(decode(b"nothing", 0).is_err());
    }

    #[test]
    fn bitmaps_and_back() {
        let px = picture(5, 3, |_, _| 255);
        let (v5, dib) = to_dib(&px);
        assert!(!v5 && from_dib(&dib).unwrap() == px);
        let px = picture(5, 3, |x, _| if x == 2 { 0 } else { 255 });
        let (v5, dib) = to_dib(&px);
        assert!(v5 && from_dib(&dib).unwrap() == px);
    }

    #[test]
    fn bitmaps_of_every_age() {
        // One bit: white, black; the lower row comes first.
        let mut d = head(2, 2, 1, 0, 0);
        d.extend([0, 0, 0, 0, 255, 255, 255, 0]);
        d.extend([0b1000_0000, 0, 0, 0, 0b0100_0000, 0, 0, 0]);
        let p = from_dib(&d).unwrap();
        assert_eq!((p.at(0, 0), p.at(1, 0), p.at(0, 1)), ([0, 0, 0, 255], [255; 4], [255; 4]));
        // Four bits with a short palette.
        let mut d = head(3, -1, 4, 0, 2);
        d.extend([1, 2, 3, 0, 4, 5, 6, 0]);
        d.extend([0x10, 0x10, 0, 0]);
        let p = from_dib(&d).unwrap();
        assert_eq!((p.at(0, 0), p.at(1, 0), p.at(2, 0)), ([4, 5, 6, 255], [1, 2, 3, 255], [4, 5, 6, 255]));
        // 16 bits: 5-5-5 and 5-6-5.
        let mut d = head(1, -1, 16, 0, 0);
        d.extend([0xFF, 0x7F, 0, 0]);
        assert_eq!(from_dib(&d).unwrap().at(0, 0), [255; 4]);
        let mut d = head(1, -1, 16, 3, 0);
        for m in [0xF800u32, 0x7E0, 0x1F] { d.extend(m.to_le_bytes()); }
        d.extend([0xE0, 0x07, 0, 0]);
        assert_eq!(from_dib(&d).unwrap().at(0, 0), [0, 255, 0, 255]);
        // 24 bits, and 32 with a fourth byte nobody filled in.
        let mut d = head(1, 1, 24, 0, 0);
        d.extend([9, 8, 7, 0]);
        assert_eq!(from_dib(&d).unwrap().at(0, 0), [9, 8, 7, 255]);
        let mut d = head(1, 1, 32, 0, 0);
        d.extend([9, 8, 7, 0]);
        assert_eq!(from_dib(&d).unwrap().at(0, 0), [9, 8, 7, 255]);
    }

    #[test]
    fn broken_bitmaps() {
        for (w, h, bits, packing) in [(4, 4, 32, 0), (0, 1, 32, 0), (i32::MAX, i32::MAX, 32, 0), (1, i32::MIN, 24, 0), (1, 1, 7, 0), (1, 1, 8, 1)] {
            assert!(from_dib(&head(w, h, bits, packing, 0)).is_none());
        }
        assert!(from_dib(&[]).is_none() && from_dib(&[40, 0, 0, 0, 1]).is_none() && from_dib(&[0xFF; 60]).is_none());
        assert!(from_dib(&head(1, 1, 8, 0, u32::MAX)).is_none());
    }
}
