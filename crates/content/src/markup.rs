// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! The plain text in what is copied with its looks: HTML as browsers put it on the clipboard, and RTF.
use windows::Win32::Globalization::{MULTI_BYTE_TO_WIDE_CHAR_FLAGS, MultiByteToWideChar};

/// The part of a clipboard's "HTML Format" that was selected, without the page around it. The header before it names
/// the places in bytes.
pub fn html_part(bytes: &[u8]) -> String {
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(400)]).into_owned();
    let place = |name: &str| head.split_once(name)?.1.split(['\r', '\n']).next()?.trim().parse::<usize>().ok();
    let between = |a: &str, b: &str| bytes.get(place(a)?..place(b)?);
    let part = between("StartFragment:", "EndFragment:").or_else(|| between("StartHTML:", "EndHTML:")).unwrap_or(bytes);
    String::from_utf8_lossy(part).trim_end_matches('\0').to_owned()
}

/// What one would read in a browser: lines where it breaks them, no tags, no scripts.
pub fn html_text(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    let mut pre = 0;
    while let Some(c) = rest.chars().next() {
        match c {
            '<' => {
                if let Some(after) = rest.strip_prefix("<!--") { rest = after.split_once("-->").map_or("", |s| s.1); continue; }
                let end = tag_end(rest);
                let tag = &rest[1..end];
                rest = rest.get(end + 1..).unwrap_or("");
                let (closing, tag) = match tag.strip_prefix('/') { Some(t) => (true, t), None => (false, tag) };
                let name = tag.split(|c: char| !c.is_ascii_alphanumeric()).next().unwrap_or("").to_ascii_lowercase();
                match name.as_str() {
                    "script" | "style" | "title" | "head" if !closing => {
                        let end = format!("</{name}");
                        let at = rest.as_bytes().windows(end.len()).position(|w| w.eq_ignore_ascii_case(end.as_bytes()));
                        rest = at.map_or("", |i| &rest[i..]);
                    }
                    "br" => out.push('\n'),
                    "td" | "th" if closing => out.push('\t'),
                    "li" if !closing => { fresh_line(&mut out); out.push_str("• "); }
                    "pre" => { fresh_line(&mut out); pre = if closing { 0 } else { 1 }; }
                    "p" | "div" | "tr" | "ul" | "ol" | "li" | "table" | "blockquote" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "section" | "article" => fresh_line(&mut out),
                    _ => {}
                }
            }
            '&' => {
                let (c, n) = entity(rest);
                out.push(c);
                rest = &rest[n..];
            }
            c => {
                rest = &rest[c.len_utf8()..];
                if pre > 0 || !c.is_whitespace() { out.push(c); }
                else if !out.is_empty() && !out.ends_with(char::is_whitespace) { out.push(' '); }
            }
        }
    }
    let lines: Vec<_> = out.lines().map(str::trim_end).collect();
    lines.join("\n").trim_matches('\n').to_owned()
}

/// Where a tag ends; a ">" in quotes is part of it.
fn tag_end(s: &str) -> usize {
    let mut quote = None;
    for (i, b) in s.bytes().enumerate() {
        match (quote, b) {
            (None, b'>') => return i,
            (None, b'"' | b'\'') => quote = Some(b),
            (Some(q), b) if q == b => quote = None,
            _ => {}
        }
    }
    s.len()
}

fn fresh_line(out: &mut String) {
    while out.ends_with(' ') { out.pop(); }
    if !out.is_empty() && !out.ends_with('\n') { out.push('\n'); }
}

fn entity(s: &str) -> (char, usize) {
    const NAMED: [(&str, char); 23] = [
        ("amp", '&'), ("lt", '<'), ("gt", '>'), ("quot", '"'), ("apos", '\''), ("nbsp", ' '), ("ndash", '–'), ("mdash", '—'), ("hellip", '…'),
        ("rsquo", '’'), ("lsquo", '‘'), ("rdquo", '”'), ("ldquo", '“'), ("bull", '•'), ("copy", '©'), ("euro", '€'),
        ("ccedil", 'ç'), ("Ccedil", 'Ç'), ("ouml", 'ö'), ("Ouml", 'Ö'), ("uuml", 'ü'), ("Uuml", 'Ü'), ("deg", '°'),
    ];
    let Some(end) = s.bytes().take(12).position(|b| b == b';') else { return ('&', 1) };
    let name = &s[1..end];
    let number = name.strip_prefix('#').and_then(|n| match n.strip_prefix(['x', 'X']) { Some(h) => u32::from_str_radix(h, 16).ok(), None => n.parse().ok() });
    let c = number.and_then(char::from_u32).or_else(|| NAMED.iter().find(|n| n.0 == name).map(|n| n.1));
    c.map_or(('&', 1), |c| (if c == '\u{a0}' { ' ' } else { c }, end + 1))
}

/// The text of an RTF document. Letters come as they are, as bytes of an old code page or as numbers; groups hold what
/// is not text, like the list of fonts.
pub fn rtf_text(rtf: &[u8]) -> String {
    #[derive(Clone, Copy)]
    struct Group { silent: bool, after_unicode: usize }
    let mut now = Group { silent: false, after_unicode: 1 };
    let (mut groups, mut out, mut old) = (vec![], String::new(), Vec::<u8>::new());
    let (mut page, mut skip, mut i) = (1252, 0, 0);
    let mut half = None;
    let flush = |old: &mut Vec<u8>, out: &mut String, page: u32| if !old.is_empty() { out.push_str(&from_page(old, page)); old.clear(); };
    while i < rtf.len() {
        let b = rtf[i];
        i += 1;
        match b {
            b'{' => { groups.push(now); skip = 0; }
            b'}' => { flush(&mut old, &mut out, page); if let Some(g) = groups.pop() { now = g; } skip = 0; }
            b'\r' | b'\n' | 0 => {}
            b'\\' => {
                let Some(&c) = rtf.get(i) else { break };
                if c == b'\'' {
                    let byte = rtf.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok());
                    i += 3;
                    if skip > 0 { skip -= 1; } else if let (Some(byte), false) = (byte, now.silent) { old.push(byte); }
                    continue;
                }
                if !c.is_ascii_alphabetic() {
                    i += 1;
                    if c == b'*' { now.silent = true; continue; }
                    if skip > 0 { skip -= 1; continue; }
                    if now.silent { continue; }
                    flush(&mut old, &mut out, page);
                    match c { b'~' => out.push(' '), b'_' => out.push('-'), b'\\' | b'{' | b'}' => out.push(c as char), b'\r' | b'\n' => out.push('\n'), _ => {} }
                    continue;
                }
                let start = i;
                while rtf.get(i).is_some_and(u8::is_ascii_alphabetic) { i += 1; }
                let word = &rtf[start..i];
                let start = i;
                if rtf.get(i) == Some(&b'-') { i += 1; }
                while rtf.get(i).is_some_and(u8::is_ascii_digit) { i += 1; }
                let number = std::str::from_utf8(&rtf[start..i]).ok().and_then(|n| n.parse::<i64>().ok());
                if rtf.get(i) == Some(&b' ') { i += 1; }
                match word {
                    b"fonttbl" | b"colortbl" | b"stylesheet" | b"info" | b"pict" | b"object" | b"header" | b"footer" | b"listtable" | b"generator" => now.silent = true,
                    b"ansicpg" => page = number.unwrap_or(1252) as u32,
                    b"uc" => now.after_unicode = number.unwrap_or(1).clamp(0, 16) as usize,
                    b"bin" => i = i.saturating_add(number.unwrap_or(0).max(0) as usize),
                    _ if now.silent => {}
                    b"u" => {
                        flush(&mut old, &mut out, page);
                        // Above 32767 it is written as a negative number, above 65535 as two halves.
                        let unit = number.unwrap_or(0) as u16;
                        match char::decode_utf16(half.take().into_iter().chain([unit])).next() {
                            Some(Ok(c)) => out.push(c),
                            _ if (0xD800..0xDC00).contains(&unit) => half = Some(unit),
                            _ => {}
                        }
                        skip = now.after_unicode;
                    }
                    b"par" | b"line" | b"sect" | b"page" | b"row" => { flush(&mut old, &mut out, page); out.push('\n'); }
                    b"tab" | b"cell" => { flush(&mut old, &mut out, page); out.push('\t'); }
                    b"emdash" => { flush(&mut old, &mut out, page); out.push('—'); }
                    b"endash" => { flush(&mut old, &mut out, page); out.push('–'); }
                    b"bullet" => { flush(&mut old, &mut out, page); out.push('•'); }
                    b"lquote" | b"rquote" => { flush(&mut old, &mut out, page); out.push(if word[0] == b'l' { '‘' } else { '’' }); }
                    b"ldblquote" | b"rdblquote" => { flush(&mut old, &mut out, page); out.push(if word[0] == b'l' { '“' } else { '”' }); }
                    _ => {}
                }
            }
            b => if skip > 0 { skip -= 1; } else if !now.silent { old.push(b); },
        }
    }
    flush(&mut old, &mut out, page);
    out.trim_end_matches('\n').to_owned()
}

fn from_page(bytes: &[u8], page: u32) -> String {
    if bytes.is_ascii() { return bytes.iter().map(|b| *b as char).collect(); }
    let mut wide = vec![0u16; bytes.len()];
    let n = unsafe { MultiByteToWideChar(page, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), bytes, Some(&mut wide)) };
    if n <= 0 { return String::from_utf8_lossy(bytes).into_owned(); }
    String::from_utf16_lossy(&wide[..n as usize])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_selected_part_of_a_page() {
        let body = "<html><body>\r\n<!--StartFragment--><b>ışık</b><!--EndFragment-->\r\n</body></html>";
        let head = |a: usize, b: usize, c: usize| format!("Version:0.9\r\nStartHTML:{a:010}\r\nEndHTML:{b:010}\r\nStartFragment:{c:010}\r\nEndFragment:{:010}\r\n", c + "<b>ışık</b>".len());
        let n = head(0, 0, 0).len();
        let start = n + body.find("<b>").unwrap();
        let all = head(n, n + body.len(), start) + body;
        assert_eq!(html_part(all.as_bytes()), "<b>ışık</b>");
        assert_eq!(html_part(b"<i>bare</i>"), "<i>bare</i>");
        assert_eq!(html_part(b"StartFragment:9\r\nEndFragment:99999999\r\n"), "StartFragment:9\r\nEndFragment:99999999\r\n");
    }

    #[test]
    fn html() {
        assert_eq!(html_text("<p>One  <b>two</b>\n three</p><p>four<br>five</p>"), "One two three\nfour\nfive");
        assert_eq!(html_text("<style>p{}</style><SCRIPT>if(a<b){}</Script>a &amp; b &lt;c&gt; &#305;&#x15F;&ccedil; &unknown; R&D"), "a & b <c> ışç &unknown; R&D");
        assert_eq!(html_text("<ul><li>a</li><li>b</li></ul>"), "• a\n• b");
        assert_eq!(html_text("<table><tr><td>1</td><td>2</td></tr><tr><td>3</td></tr></table>"), "1\t2\n3");
        assert_eq!(html_text("<pre>a\n  b</pre><a title=\"x>y\">c</a>"), "a\n  b\nc");
        assert_eq!(html_text("x<!-- a > b -->y <"), "xy");
        assert_eq!(html_text(""), "");
    }

    #[test]
    fn rtf() {
        let doc = br"{\rtf1\ansi\ansicpg1254\deff0{\fonttbl{\f0 Arial;}}{\*\generator x;}{\colortbl;\red1;}\f0\fs24 Il\'fd k \b s\u305?\'fe\b0\par a\tab b\{c\}\par}";
        assert_eq!(rtf_text(doc), "Ilı k sış\na\tb{c}");
        assert_eq!(rtf_text(br"{\rtf1\uc2\u8364 ab c\u-10179??\u-8704??}"), "€ c\u{1F600}");
        assert_eq!(rtf_text(br"{\rtf1 \bin3 xyzok}"), "ok");
        assert_eq!(rtf_text(b"\\"), "");
        assert_eq!(rtf_text(br"}}}{\rtf1 a}\'"), "a");
    }
}
