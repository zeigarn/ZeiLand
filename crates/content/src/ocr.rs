// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Reads the words in a picture, with the reader that Windows brings along. Nothing leaves the PC.
use windows::{
    Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap},
    Media::Ocr::OcrEngine,
    Storage::Streams::DataWriter,
    core::Result,
};
use zei_core::Pixels;

use crate::sys;

/// `done` gets the text, line by line, on a thread of its own; None when Windows has no reader for the user's languages.
pub fn read_text(px: Pixels, done: impl FnOnce(Option<String>) + Send + 'static) { sys::thread("words", move || done(read(&px).ok())); }

fn read(px: &Pixels) -> Result<String> {
    let engine = OcrEngine::TryCreateFromUserProfileLanguages()?;
    let most = OcrEngine::MaxImageDimension()?;
    // Letters on a screen are small for a reader made for photographs: twice as large it makes far fewer mistakes.
    let twice = (px.w.max(px.h) * 2 <= most.min(5200)).then(|| larger(px));
    let px = twice.as_ref().unwrap_or(px);
    let writer = DataWriter::new()?;
    writer.WriteBytes(&px.data)?;
    let bitmap = SoftwareBitmap::CreateCopyFromBuffer(&writer.DetachBuffer()?, BitmapPixelFormat::Bgra8, px.w as i32, px.h as i32)?;
    let found = engine.RecognizeAsync(&bitmap)?.join()?;
    let mut lines = vec![];
    for l in found.Lines()? { lines.push(l.Text()?.to_string()); }
    Ok(lines.join("\r\n"))
}

/// Twice the size, with soft steps in between.
fn larger(px: &Pixels) -> Pixels {
    let mut out = Pixels::new(px.w * 2, px.h * 2);
    for y in 0..out.h { for x in 0..out.w {
        let (x0, y0) = (x / 2, y / 2);
        let (x1, y1) = ((x0 + (x & 1)).min(px.w - 1), (y0 + (y & 1)).min(px.h - 1));
        let four = [px.at(x0, y0), px.at(x1, y0), px.at(x0, y1), px.at(x1, y1)];
        let mut p = [255u8; 4];
        for (c, v) in p.iter_mut().enumerate().take(3) { *v = (four.iter().map(|f| f[c] as u32).sum::<u32>() / 4) as u8; }
        out.set(x, y, p);
    } }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn twice_as_large() {
        let mut px = Pixels::new(2, 1);
        (px.set(0, 0, [0, 0, 0, 255]), px.set(1, 0, [200, 100, 50, 255]));
        let big = larger(&px);
        assert_eq!((big.w, big.h, big.at(0, 0), big.at(1, 0), big.at(3, 1)), (4, 2, [0, 0, 0, 255], [100, 50, 25, 255], [200, 100, 50, 255]));
    }
}
