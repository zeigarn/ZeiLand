// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Animated GIFs: every frame laid over the ones before as its rules say, at the size it will be shown.
use std::path::Path;

use windows::{Win32::{Graphics::Imaging::*, System::Com::StructuredStorage::PropVariantToUInt32}, core::{HSTRING, Interface, PCWSTR, Result, w}};
use zei_core::Pixels;

/// The pictures and how long each stands, in milliseconds. `w` by `h` is filled, what does not fit is cut off evenly.
/// Of long ones every second (third, …) picture is left out, so that no more than `most` remain. Any thread; slow.
pub fn frames(path: &Path, w: u32, h: u32, most: usize) -> Result<Vec<(Pixels, u32)>> {
    unsafe {
        let wic = crate::image::wic()?;
        let decoder = wic.CreateDecoderFromFilename(&HSTRING::from(path), None, windows::Win32::Foundation::GENERIC_READ, WICDecodeMetadataCacheOnDemand)?;
        let number = |r: &Result<IWICMetadataQueryReader>, name: PCWSTR| r.as_ref().ok().and_then(|r| { let mut v = Default::default(); r.GetMetadataByName(name, &mut v).ok()?; PropVariantToUInt32(&v).ok() });
        let all = decoder.GetMetadataQueryReader();
        let first = decoder.GetFrame(0)?;
        let (mut fw, mut fh) = (0, 0);
        first.GetSize(&mut fw, &mut fh)?;
        let (cw, ch) = (number(&all, w!("/logscrdesc/Width")).unwrap_or(fw).clamp(1, 4096), number(&all, w!("/logscrdesc/Height")).unwrap_or(fh).clamp(1, 4096));
        let count = decoder.GetFrameCount()? as usize;
        let step = count.div_ceil(most.max(1)).max(1);
        let mut canvas = Pixels::new(cw, ch);
        let mut out: Vec<(Pixels, u32)> = vec![];
        for i in 0..count {
            // A frame that is broken off at the end of the file ends the show there.
            let Ok(frame) = decoder.GetFrame(i as u32) else { break };
            let about = frame.GetMetadataQueryReader();
            let n = |name| number(&about, name).unwrap_or(0);
            let (left, top, rule) = (n(w!("/imgdesc/Left")), n(w!("/imgdesc/Top")), n(w!("/grctlext/Disposal")));
            // Browsers show the ones that say "no time at all" at ten a second.
            let ms = match n(w!("/grctlext/Delay")) { 0 | 1 => 100, d => (d * 10).min(10_000) };
            let Ok(px) = crate::image::read(&wic, frame.cast()?, 0) else { break };
            let before = (rule == 3).then(|| canvas.clone());
            for y in 0..px.h.min(ch.saturating_sub(top)) { for x in 0..px.w.min(cw.saturating_sub(left)) { let p = px.at(x, y); if p[3] > 127 { canvas.set(x + left, y + top, p); } } }
            if i % step == 0 { out.push((cover(&canvas, w, h), ms)); } else if let Some(last) = out.last_mut() { last.1 += ms; }
            match rule {
                2 => for y in top..(top + px.h).min(ch) { for x in left..(left + px.w).min(cw) { canvas.set(x, y, [0; 4]); } },
                3 => if let Some(b) = before { canvas = b; },
                _ => {}
            }
        }
        Ok(out)
    }
}

/// Fills `w` by `h` from the middle; every point is the average of those it stands for.
fn cover(p: &Pixels, w: u32, h: u32) -> Pixels {
    let k = (p.w as f32 / w as f32).min(p.h as f32 / h as f32);
    let (x0, y0) = ((p.w as f32 - w as f32 * k) / 2.0, (p.h as f32 - h as f32 * k) / 2.0);
    let mut out = Pixels::new(w, h);
    for y in 0..h { for x in 0..w {
        let span = |o: f32, i: u32, most: u32| { let a = (o + i as f32 * k) as u32; let b = (o + (i + 1) as f32 * k).ceil() as u32; (a.min(most - 1), b.clamp(a.min(most - 1) + 1, most)) };
        let ((ax, bx), (ay, by)) = (span(x0, x, p.w), span(y0, y, p.h));
        let (mut sum, mut n) = ([0u32; 4], 0);
        for sy in ay..by { for sx in ax..bx { let c = p.at(sx, sy); for j in 0..4 { sum[j] += c[j] as u32; } n += 1; } }
        out.set(x, y, sum.map(|s| (s / n) as u8));
    } }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plays_by_the_rules() {
        // Two by two: a red picture, then one green point in the corner that is taken away again, then a blue one.
        let mut g: Vec<u8> = b"GIF89a\x02\0\x02\0\xF1\0\0".to_vec();
        g.extend([255, 0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0]);
        let mut frame = |x: u8, w: u8, rule: u8, delay: u8, data: &[u8]| {
            g.extend([0x21, 0xF9, 4, rule << 2, delay, 0, 0, 0, 0x2C, x, 0, 0, 0, w, 0, w, 0, 0, 2, data.len() as u8]);
            g.extend(data);
            g.push(0);
        };
        frame(0, 2, 1, 5, &[0x04, 0x00, 0x05]); // clear 0 0 0 0 end
        frame(1, 1, 3, 0, &[0x4C, 0x01]); // clear 1 end
        frame(0, 1, 1, 20, &[0x54, 0x01]); // clear 2 end
        g.push(0x3B);
        let file = std::env::temp_dir().join(format!("zeiland-test-{}.gif", std::process::id()));
        std::fs::write(&file, &g).unwrap();
        let f = frames(&file, 2, 2, 10).unwrap();
        let few = frames(&file, 1, 1, 2).unwrap();
        std::fs::remove_file(&file).unwrap();
        assert_eq!(f.iter().map(|f| f.1).collect::<Vec<_>>(), [50, 100, 200]);
        let (red, green, blue) = ([0, 0, 255, 255], [0, 255, 0, 255], [255, 0, 0, 255]);
        assert_eq!((f[0].0.at(0, 0), f[0].0.at(1, 1)), (red, red));
        assert_eq!((f[1].0.at(1, 0), f[1].0.at(0, 0)), (green, red));
        assert_eq!((f[2].0.at(0, 0), f[2].0.at(1, 0)), (blue, red));
        assert_eq!(few.iter().map(|f| f.1).collect::<Vec<_>>(), [150, 200]);
    }
}
