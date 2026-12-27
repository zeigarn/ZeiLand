// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! The pages of a PDF as pictures, with the reader Windows brings along.
use std::path::Path;

use windows::{
    Data::Pdf::{PdfDocument, PdfPageRenderOptions},
    Storage::{StorageFile, Streams::{DataReader, InMemoryRandomAccessStream}},
    core::{HSTRING, Result},
};

/// Blocks while it reads; for a thread of its own.
pub struct Pdf(PdfDocument);

impl Pdf {
    pub fn open(path: &Path) -> Result<Pdf> {
        let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path))?.join()?;
        Ok(Pdf(PdfDocument::LoadFromFileAsync(&file)?.join()?))
    }
    pub fn pages(&self) -> u32 { self.0.PageCount().unwrap_or(0) }
    /// Width and height of a page.
    pub fn shape(&self, i: u32) -> Option<(f32, f32)> { let s = self.0.GetPage(i).ok()?.Size().ok()?; (s.Width > 0.0 && s.Height > 0.0).then_some((s.Width, s.Height)) }
    /// A page as a picture file, this many pixels wide.
    pub fn page(&self, i: u32, width: u32) -> Result<Vec<u8>> {
        let (page, how, out) = (self.0.GetPage(i)?, PdfPageRenderOptions::new()?, InMemoryRandomAccessStream::new()?);
        how.SetDestinationWidth(width)?;
        page.RenderWithOptionsToStreamAsync(&out, &how)?.join()?;
        let n = out.Size()? as u32;
        let reader = DataReader::CreateDataReader(&out.GetInputStreamAt(0)?)?;
        reader.LoadAsync(n)?.join()?;
        let mut bytes = vec![0; n as usize];
        reader.ReadBytes(&mut bytes)?;
        Ok(bytes)
    }
}
