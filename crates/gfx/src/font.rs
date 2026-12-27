// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
use std::collections::HashMap;

use windows::{
    Win32::Graphics::DirectWrite::*,
    core::{HSTRING, Interface, PCWSTR, Result},
};
use zei_core::{CREAM, Color};

/// ZEIGARN's own letters: Light for large figures, Bold for titles, Text for everything one reads.
/// Their licence does not let a changed ZeiLand take them along: without the files it is built with Inter alone.
mod own { include!(concat!(env!("OUT_DIR"), "/own.rs")); }
pub const OWN_LETTERS: bool = !own::FONTS.is_empty();
static INTER: &[u8] = include_bytes!("../../../assets/fonts/InterVariable.ttf");
static ICONS_REGULAR: &[u8] = include_bytes!("../../../assets/fonts/Phosphor.ttf");
static ICONS_BOLD: &[u8] = include_bytes!("../../../assets/fonts/Phosphor-Bold.ttf");
static ICONS_FILL: &[u8] = include_bytes!("../../../assets/fonts/Phosphor-Fill.ttf");

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Face { Text, /** Large figures and titles. */ Own, Icon, IconBold, IconFill, Mono }

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Align { Left, Center, Right }

/// How a text looks. Sizes are in design units (96 per inch); the painter scales them.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct TextStyle {
    pub size: f32,
    pub weight: u16,
    pub color: Color,
    pub align: Align,
    pub face: Face,
    /// Every digit equally wide, for clocks and counters that must not wobble.
    pub tabular: bool,
    /// More than one line; then the text starts at the top instead of being centred.
    pub lines: u8,
}

impl TextStyle {
    pub const fn new(size: f32, weight: u16) -> TextStyle {
        TextStyle { size, weight, color: CREAM, align: Align::Left, face: Face::Text, tabular: false, lines: 1 }
    }
    pub const fn color(self, color: Color) -> Self { TextStyle { color, ..self } }
    pub const fn center(self) -> Self { TextStyle { align: Align::Center, ..self } }
    pub const fn right(self) -> Self { TextStyle { align: Align::Right, ..self } }
    pub const fn tabular(self) -> Self { TextStyle { tabular: true, ..self } }
    pub const fn lines(self, lines: u8) -> Self { TextStyle { lines, ..self } }
    pub const fn face(self, face: Face) -> Self { TextStyle { face, ..self } }
    pub const fn own(self) -> Self { self.face(Face::Own) }
}

#[derive(PartialEq, Eq, Hash, Clone)]
struct FormatKey { face: Face, size: u32, weight: u16, align: Align, tabular: bool, lines: u8 }

#[derive(PartialEq, Eq, Hash)]
struct LayoutKey { text: String, format: FormatKey, w: i32, h: i32 }

struct Cached { layout: IDWriteTextLayout, used: u64 }

pub(crate) struct Fonts {
    write: IDWriteFactory6,
    ours: Vec<(HSTRING, IDWriteFontCollection2)>,
    system: IDWriteFontCollection2,
    formats: HashMap<FormatKey, IDWriteTextFormat3>,
    layouts: HashMap<LayoutKey, Cached>,
    ellipsis: HashMap<FormatKey, IDWriteInlineObject>,
    tabular: IDWriteTypography,
    clock: u64,
    /// The user wants one plain face for everything.
    plain: bool,
}

/// How a face is set: its place among ours, the size it needs to look as large as asked, and where its capitals end
/// (all in parts of the size).
struct Cut { font: usize, size: f32, cap: f32 }

/// Where a sign asks to be drawn as a picture (U+FE0F after it, or several joined to one): start and length. Our own
/// font has a plain heart too, and would be asked first.
fn pictures(text: &[u16]) -> Vec<(u32, u32)> {
    const PICTURE: u16 = 0xFE0F;
    const JOINED: u16 = 0x200D;
    let mut out = vec![];
    let mut i = 0;
    while i < text.len() {
        let one = |i: usize| if (0xD800..0xDC00).contains(&text[i]) && i + 1 < text.len() { 2 } else { 1 };
        let start = i;
        i += one(i);
        let mut picture = false;
        while i < text.len() {
            match text[i] {
                PICTURE | 0x20E3 => { picture = true; i += 1; }
                JOINED if i + 1 < text.len() => { picture = true; i += 1; i += one(i); }
                // The tones of skin.
                0xD83C if i + 1 < text.len() && (0xDFFB..=0xDFFF).contains(&text[i + 1]) => i += 2,
                _ => break,
            }
        }
        if picture { out.push((start as u32, (i - start) as u32)); }
    }
    out
}

const LOCALE: PCWSTR = windows::core::w!("");

impl Fonts {
    pub fn new(write: IDWriteFactory6) -> Result<Fonts> {
        unsafe {
            let loader = write.CreateInMemoryFontFileLoader()?;
            write.RegisterFontFileLoader(&loader)?;
            // One collection per font, asked for its own name: DirectWrite takes words like "Bold" out of family names.
            let mut ours = vec![];
            for data in [INTER, ICONS_REGULAR, ICONS_BOLD, ICONS_FILL].into_iter().chain(own::FONTS.iter().copied()) {
                let builder: IDWriteFontSetBuilder1 = write.cast::<IDWriteFactory5>()?.CreateFontSetBuilder()?;
                let file = loader.CreateInMemoryFontFileReference(&write, data.as_ptr().cast(), data.len() as u32, None)?;
                builder.AddFontFile(&file)?;
                let collection = write.CreateFontCollectionFromFontSet(&builder.CreateFontSet()?, DWRITE_FONT_FAMILY_MODEL_TYPOGRAPHIC)?;
                let names = collection.GetFontFamily(0)?.GetFamilyNames()?;
                let mut name = vec![0; names.GetStringLength(0)? as usize + 1];
                names.GetString(0, &mut name)?;
                ours.push((HSTRING::from_wide(&name[..name.len() - 1]), collection));
            }
            let system = write.GetSystemFontCollection(false, DWRITE_FONT_FAMILY_MODEL_TYPOGRAPHIC)?;
            let tabular = write.CreateTypography()?;
            tabular.AddFontFeature(DWRITE_FONT_FEATURE { nameTag: DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES, parameter: 1 })?;
            // What is on by default is off once features are listed: the colon that stands in the middle of a time.
            for tag in [DWRITE_FONT_FEATURE_TAG_CONTEXTUAL_ALTERNATES, DWRITE_FONT_FEATURE_TAG_KERNING] { tabular.AddFontFeature(DWRITE_FONT_FEATURE { nameTag: tag, parameter: 1 })?; }
            Ok(Fonts { write, ours, system, formats: HashMap::new(), layouts: HashMap::new(), ellipsis: HashMap::new(), tabular, clock: 0, plain: false })
        }
    }

    pub fn set_plain(&mut self, plain: bool) { if std::mem::replace(&mut self.plain, plain) != plain { self.clear_cache(); } }

    fn cut(&self, face: Face, weight: u16, size: f32) -> Option<Cut> {
        // Our heavy letters close up when they are small; the ones for reading take over.
        let face = if face == Face::Own && size < 20.0 { Face::Text } else { face };
        let plain = self.plain || !OWN_LETTERS;
        match face {
            Face::Text if !plain => Some(Cut { font: if weight < 540 { 6 } else { 7 }, size: 1.05, cap: 0.70 }),
            Face::Own if !plain => Some(Cut { font: if weight < 600 { 4 } else { 5 }, size: 1.04, cap: 0.70 }),
            _ => None,
        }
    }

    fn format(&mut self, key: &FormatKey) -> Result<IDWriteTextFormat3> {
        if let Some(f) = self.formats.get(key) { return Ok(f.clone()); }
        let size = key.size as f32 / 8.0;
        let axis = |tag: DWRITE_FONT_AXIS_TAG, value: f32| DWRITE_FONT_AXIS_VALUE { axisTag: tag, value };
        let weight = axis(DWRITE_FONT_AXIS_TAG_WEIGHT, key.weight as f32);
        // Inter's own "optical size": large text gets the tighter display letters.
        let text = [weight, axis(DWRITE_FONT_AXIS_TAG_OPTICAL_SIZE, size.clamp(14.0, 32.0))];
        let cut = self.cut(key.face, key.weight, size);
        let set = size * cut.as_ref().map_or(1.0, |c| c.size);
        let mono = (HSTRING::from("Cascadia Mono"), self.system.clone());
        let ((family, collection), axes): (&(HSTRING, IDWriteFontCollection2), &[DWRITE_FONT_AXIS_VALUE]) = match key.face {
            Face::Text | Face::Own => match &cut { Some(c) => (&self.ours[c.font], &[]), None => (&self.ours[0], &text) },
            Face::Icon => (&self.ours[1], &[]),
            Face::IconBold => (&self.ours[2], &[]),
            Face::IconFill => (&self.ours[3], &[]),
            Face::Mono => (&mono, &text[..1]),
        };
        unsafe {
            let f = self.write.CreateTextFormat(family, collection, axes, set, LOCALE)?;
            // Capitals stand in the middle of the line, whatever the font thinks of its own height.
            if let Some(c) = &cut { let line = size * 1.21; f.SetLineSpacing(&DWRITE_LINE_SPACING { method: DWRITE_LINE_SPACING_METHOD_UNIFORM, height: line, baseline: line / 2.0 + set * c.cap / 2.0, ..Default::default() })?; }
            f.SetTextAlignment(match key.align {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            })?;
            if key.lines <= 1 {
                f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            } else {
                f.SetWordWrapping(DWRITE_WORD_WRAPPING_EMERGENCY_BREAK)?;
            }
            self.formats.insert(key.clone(), f.clone());
            Ok(f)
        }
    }

    pub fn layout(&mut self, text: &str, style: &TextStyle, w: f32, h: f32) -> Result<IDWriteTextLayout> {
        let format = FormatKey {
            face: style.face, size: (style.size * 8.0).round() as u32, weight: style.weight, align: style.align,
            tabular: style.tabular, lines: style.lines,
        };
        let key = LayoutKey { text: text.to_owned(), format, w: (w * 4.0).round() as i32, h: (h * 4.0).round() as i32 };
        self.clock += 1;
        let clock = self.clock;
        if let Some(c) = self.layouts.get_mut(&key) { c.used = clock; return Ok(c.layout.clone()); }
        if self.layouts.len() > 700 {
            // Out goes everything not used by the last few hundred texts drawn.
            self.layouts.retain(|_, c| clock - c.used < 400);
        }
        unsafe {
            let format = self.format(&key.format)?;
            let wide: Vec<u16> = text.encode_utf16().collect();
            let layout = self.write.CreateTextLayout(&wide, &format, w.max(0.0), h.max(0.0))?;
            if key.format.tabular {
                layout.SetTypography(&self.tabular, DWRITE_TEXT_RANGE { startPosition: 0, length: wide.len() as u32 })?;
            }
            if matches!(key.format.face, Face::Text | Face::Own | Face::Mono) {
                for (at, n) in pictures(&wide) {
                    let range = DWRITE_TEXT_RANGE { startPosition: at, length: n };
                    layout.SetFontCollection(&self.system, range)?;
                    layout.SetFontFamilyName(windows::core::w!("Segoe UI Emoji"), range)?;
                }
                let dots = match self.ellipsis.get(&key.format) {
                    Some(d) => d.clone(),
                    None => {
                        let d = self.write.CreateEllipsisTrimmingSign(&format)?;
                        self.ellipsis.insert(key.format.clone(), d.clone());
                        d
                    }
                };
                let trim = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 };
                layout.SetTrimming(&trim, &dots)?;
            }
            self.layouts.insert(key, Cached { layout: layout.clone(), used: clock });
            Ok(layout)
        }
    }

    pub fn clear_cache(&mut self) { self.layouts.clear(); self.ellipsis.clear(); self.formats.clear(); }
}

#[cfg(test)]
mod tests {
    #[test]
    fn finds_the_signs_that_are_pictures() {
        let of = |s: &str| super::pictures(&s.encode_utf16().collect::<Vec<_>>());
        assert_eq!(of("a \u{2764}\u{FE0F} b"), [(2, 2)]);
        assert_eq!(of("\u{2764}\u{FE0F}\u{200D}\u{1F525}!"), [(0, 5)]);
        assert_eq!((of("1\u{FE0F}\u{20E3}"), of("\u{2764} \u{1F600}")), (vec![(0, 3)], vec![]));
    }
}
