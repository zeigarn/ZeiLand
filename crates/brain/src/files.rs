// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! What is in a file, for a quick look: its text whatever it is written in, and the names in an archive.
use std::io::{Read, Seek, SeekFrom};

/// The text of a file's beginning, or None if it is no text. `cut`: there is more than these bytes.
pub fn text(bytes: &[u8], cut: bool) -> Option<String> {
    let wide = |b: &[u8], f: fn([u8; 2]) -> u16| String::from_utf16_lossy(&b.chunks_exact(2).map(|c| f([c[0], c[1]])).collect::<Vec<_>>());
    match bytes {
        [0xEF, 0xBB, 0xBF, rest @ ..] => return Some(String::from_utf8_lossy(rest).into_owned()),
        [0xFF, 0xFE, rest @ ..] => return Some(wide(rest, u16::from_le_bytes)),
        [0xFE, 0xFF, rest @ ..] => return Some(wide(rest, u16::from_be_bytes)),
        _ => {}
    }
    // Zeros and control characters stand in no text.
    let odd = bytes.iter().take(8192).filter(|b| **b < 9 || (14..32).contains(*b) && **b != 27).count();
    if odd * 200 > bytes.len().min(8192) || bytes.iter().take(8192).any(|b| *b == 0) { return None; }
    match std::str::from_utf8(bytes) {
        Ok(s) => Some(s.to_owned()),
        // A letter cut in two at the end is no fault.
        Err(e) if cut && e.valid_up_to() + 4 > bytes.len() => Some(String::from_utf8_lossy(&bytes[..e.valid_up_to()]).into_owned()),
        Err(_) => Some(bytes.iter().map(|b| turkish(*b)).collect()),
    }
}

/// Old files are written in Windows' Turkish code page (1254).
fn turkish(b: u8) -> char {
    const LOW: [char; 32] = ['€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8D}', '\u{8E}', '\u{8F}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9D}', '\u{9E}', 'Ÿ'];
    match b { 0x80..=0x9F => LOW[(b - 0x80) as usize], 0xD0 => 'Ğ', 0xDD => 'İ', 0xDE => 'Ş', 0xF0 => 'ğ', 0xFD => 'ı', 0xFE => 'ş', b => b as char }
}

/// Lines no longer than `columns`, broken between words where there are any; at most `most` of them.
pub fn wrapped(text: &str, columns: usize, most: usize) -> Vec<String> {
    let mut out = vec![];
    for line in text.lines() {
        let mut chars: Vec<char> = vec![];
        for c in line.chars().take(20_000) { if c == '\t' { let n = 4 - chars.len() % 4; chars.extend(std::iter::repeat_n(' ', n)); } else if !c.is_control() { chars.push(c); } }
        let mut rest = chars.as_slice();
        loop {
            if out.len() >= most { return out; }
            if rest.len() <= columns { out.push(rest.iter().collect()); break; }
            let at = rest[..columns].iter().rposition(|c| *c == ' ').filter(|p| *p > columns / 2).map_or(columns, |p| p + 1);
            out.push(rest[..at].iter().collect());
            rest = &rest[at..];
        }
    }
    out
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry { pub name: String, pub size: u64, pub folder: bool }

/// The names in a ZIP archive (also .docx, .jar and their like), at most `most`, and how many there are. Only its
/// table of contents is read, nothing is unpacked.
pub fn zip(file: &mut (impl Read + Seek), most: usize) -> Option<(Vec<Entry>, usize)> {
    let end = file.seek(SeekFrom::End(0)).ok()?;
    let mut tail = vec![0; end.min(65_557) as usize];
    file.seek(SeekFrom::Start(end - tail.len() as u64)).ok()?;
    file.read_exact(&mut tail).ok()?;
    let at = tail.windows(4).rposition(|w| w == b"PK\x05\x06")?;
    let head = tail.get(at..at + 22)?;
    let short = |b: &[u8], i: usize| u16::from_le_bytes([b[i], b[i + 1]]) as usize;
    let long = |b: &[u8], i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]) as u64;
    let (count, size, start) = (short(head, 10), long(head, 12), long(head, 16));
    if start + size > end || size > 64 << 20 { return None; }
    let mut list = vec![0; size as usize];
    file.seek(SeekFrom::Start(start)).ok()?;
    file.read_exact(&mut list).ok()?;
    let (mut out, mut b) = (vec![], list.as_slice());
    while out.len() < most && b.len() >= 46 && b.starts_with(b"PK\x01\x02") {
        let (name, extra, note) = (short(b, 28), short(b, 30), short(b, 32));
        let Some(raw) = b.get(46..46 + name) else { break };
        let name = std::str::from_utf8(raw).map_or_else(|_| raw.iter().map(|b| turkish(*b)).collect(), str::to_owned);
        out.push(Entry { folder: name.ends_with(['/', '\\']), size: long(b, 24), name: name.trim_end_matches(['/', '\\']).to_owned() });
        let Some(next) = b.get(46 + raw.len() + extra + note..) else { break };
        b = next;
    }
    Some((out, count))
}

/// "2,4 MB"; the comma or point is the caller's language.
pub fn bytes(n: u64, comma: bool) -> String {
    let mut v = n as f64;
    let mut unit = "B";
    for u in ["KB", "MB", "GB", "TB"] { if v < 1000.0 { break; } v /= 1024.0; unit = u; }
    let s = if unit == "B" || v >= 100.0 { format!("{v:.0}") } else { format!("{v:.1}") };
    format!("{} {unit}", if comma { s.replace('.', ",") } else { s })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_any_writing() {
        assert_eq!(text("çığ".as_bytes(), false).as_deref(), Some("çığ"));
        assert_eq!(text(&[0xFF, 0xFE, 0x5F, 0x01], false).as_deref(), Some("ş"));
        assert_eq!(text(&[b'k', 0xFD, 0xFE], false).as_deref(), Some("kış"));
        assert_eq!(text(&"ab ğ".as_bytes()[..4], true).as_deref(), Some("ab "));
        assert_eq!(text(&[0x89, b'P', b'N', b'G', 0, 1, 2, 3], false), None);
    }

    #[test]
    fn breaks_lines_between_words() {
        assert_eq!(wrapped("one two three\n\nx", 8, 9), ["one two ", "three", "", "x"]);
        assert_eq!(wrapped("aaaaaaaaaa", 4, 9), ["aaaa", "aaaa", "aa"]);
        assert_eq!(wrapped("a\tb", 20, 9), ["a   b"]);
        assert_eq!(wrapped("a\nb\nc", 20, 2).len(), 2);
    }

    #[test]
    fn lists_an_archive() {
        // Two entries, no contents: only the table is looked at.
        let mut z = vec![0u8; 10];
        let start = z.len() as u32;
        for (name, size) in [("a/", 0u32), ("a/b.txt", 1234)] {
            let mut e = vec![0u8; 46];
            e[..4].copy_from_slice(b"PK\x01\x02");
            e[24..28].copy_from_slice(&size.to_le_bytes());
            e[28..30].copy_from_slice(&(name.len() as u16).to_le_bytes());
            z.extend(e); z.extend(name.as_bytes());
        }
        let size = z.len() as u32 - start;
        let mut e = vec![0u8; 22];
        e[..4].copy_from_slice(b"PK\x05\x06");
        e[10..12].copy_from_slice(&2u16.to_le_bytes());
        e[12..16].copy_from_slice(&size.to_le_bytes());
        e[16..20].copy_from_slice(&start.to_le_bytes());
        z.extend(e);
        let (all, n) = zip(&mut std::io::Cursor::new(z), 10).unwrap();
        assert_eq!((n, &all[0], &all[1]), (2, &Entry { name: "a".into(), size: 0, folder: true }, &Entry { name: "a/b.txt".into(), size: 1234, folder: false }));
        assert_eq!(zip(&mut std::io::Cursor::new(vec![1u8; 100]), 10), None);
    }

    #[test]
    fn sizes_in_words() { assert_eq!((bytes(532, true).as_str(), bytes(2_516_582, true).as_str(), bytes(1 << 30, false).as_str()), ("532 B", "2,4 MB", "1.0 GB")); }
}
