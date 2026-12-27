// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! What a copied text is, for the clipboard list: a link, a colour, a path, code. Looks at the beginning only, so the
//! size of the clipboard does not matter.

use crate::lex::head;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Link, Email,
    /// Red, green, blue, opacity.
    Colour([u8; 4]),
    Number, Path, Code, Plain,
}

const LOOK: usize = 16 * 1024;

pub fn kind(text: &str) -> Kind {
    let s = head(text, LOOK).trim();
    let whole = text.len() <= LOOK;
    if s.is_empty() { return Kind::Plain; }
    let one_line = !s.contains(['\n', '\r']);
    if whole && one_line {
        if let Some(c) = colour(s) { return Kind::Colour(c); }
        if email(s) { return Kind::Email; }
        if link(s) { return Kind::Link; }
        if number(s) { return Kind::Number; }
    }
    if whole && s.lines().all(|l| l.trim().is_empty() || path(l.trim())) { return Kind::Path; }
    if code(s) { Kind::Code } else { Kind::Plain }
}

/// One line of at most `max` characters: gaps of any size become a space, "…" stands for what is left out.
pub fn preview(text: &str, max: usize) -> String {
    let mut out = String::new();
    let mut n = 0;
    let mut gap = false;
    // Far more than any preview shows, and an end for a text of nothing but spaces.
    for c in head(text, LOOK.max(max.saturating_mul(8))).chars() {
        if c.is_whitespace() || c.is_control() { gap = true; continue; }
        let space = gap && n > 0;
        if n + space as usize + 1 > max {
            if max == 0 { return String::new(); }
            while n + 1 > max { out.pop(); n -= 1; }
            out.truncate(out.trim_end().len());
            out.push('…');
            return out;
        }
        if space { out.push(' '); n += 1; }
        out.push(c);
        n += 1;
        gap = false;
    }
    out
}

fn link(s: &str) -> bool {
    if s.contains(char::is_whitespace) || s.len() > 8000 { return false; }
    let lower = s.to_ascii_lowercase();
    for scheme in ["https://", "http://", "ftp://", "mailto:", "tel:", "ms-settings:", "steam://", "spotify:", "magnet:?"] { if let Some(rest) = lower.strip_prefix(scheme) { return !rest.is_empty(); } }
    let host = lower.split(['/', '?', '#']).next().unwrap_or("");
    let host = host.split(':').next().unwrap_or("");
    let labels: Vec<&str> = host.split('.').collect();
    let fine = labels.len() >= 2 && labels.iter().all(|l| !l.is_empty() && l.len() < 64 && !l.starts_with('-') && l.chars().all(|c| c.is_alphanumeric() || c == '-')) && labels[0].chars().any(char::is_alphabetic);
    // Without a scheme only endings that are not also those of files: "notes.md", "main.rs", "photo.zip" stay names.
    const ENDS: [&str; 36] = ["com", "org", "net", "edu", "gov", "io", "dev", "app", "tr", "de", "uk", "fr", "it", "es", "nl", "eu", "us", "ca", "au", "jp", "ru", "ch", "at", "be", "se", "no", "dk", "fi", "gr", "az", "tv", "me", "gg", "ai", "info", "xyz"];
    fine && (labels[0] == "www" && labels.len() > 2 || ENDS.contains(labels.last().unwrap_or(&"")))
}

fn email(s: &str) -> bool {
    let s = s.strip_prefix("mailto:").unwrap_or(s);
    let Some((name, host)) = s.split_once('@') else { return false };
    let good = |p: &str, more: &str| !p.is_empty() && !p.starts_with('.') && !p.ends_with('.') && !p.contains("..") && p.chars().all(|c| c.is_alphanumeric() || more.contains(c));
    s.len() <= 254 && good(name, "._%+-'") && good(host, ".-") && host.rsplit_once('.').is_some_and(|(_, end)| end.len() >= 2 && end.chars().all(char::is_alphabetic))
}

/// "1.234,56", "-5", "%20", "1 500 TL" is not: with a word it is a text.
fn number(s: &str) -> bool {
    let s = s.trim_start_matches(['-', '+', '−', '%', '$', '€', '₺', '£']).trim_end_matches(['%', '$', '€', '₺', '£']).trim();
    if s.is_empty() || s.len() > 60 || !s.starts_with(|c: char| c.is_ascii_digit()) || !s.ends_with(|c: char| c.is_ascii_digit()) { return false; }
    let groups: Vec<&str> = s.split(['.', ',', ' ', '\u{a0}', '\u{202f}', '\u{2009}', '\'']).collect();
    if !groups.iter().all(|g| !g.is_empty() && g.bytes().all(|b| b.is_ascii_digit())) { return false; }
    let signs: Vec<char> = s.chars().filter(|c| !c.is_ascii_digit()).collect();
    match signs[..] {
        [] => true,
        [one] => matches!(one, '.' | ',') || groups[1].len() == 3 && groups[0].len() <= 3,
        // Thousands in threes, one other sign for the decimals: "1.2.3" and telephone numbers fall out here.
        [first, .., last] => {
            let decimal = last != first && matches!(last, '.' | ',') && signs.iter().filter(|c| **c == last).count() == 1;
            let whole = groups.len() - decimal as usize;
            groups[0].len() <= 3 && groups[1..whole].iter().all(|g| g.len() == 3) && signs[..whole - 1].iter().all(|c| *c == first)
        }
    }
}

fn path(s: &str) -> bool {
    let s = s.trim_matches('"').trim_matches('\'');
    if s.len() > 1000 || s.contains(['\n', '\t', '<', '>', '|', '*']) { return false; }
    let b = s.as_bytes();
    let drive = b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'\\' | b'/') && !s[2..].contains(':');
    let share = s.strip_prefix("\\\\").is_some_and(|r| r.split('\\').filter(|p| !p.is_empty()).count() >= 2);
    let variable = s.strip_prefix('%').and_then(|r| r.split_once('%')).is_some_and(|(v, r)| !v.is_empty() && v.chars().all(|c| c.is_alphanumeric() || "_()".contains(c)) && r.starts_with('\\'));
    let unix = ["/usr/", "/etc/", "/home/", "/var/", "/opt/", "/tmp/", "/mnt/", "/bin/", "/Users/", "/dev/", "~/"].iter().any(|p| s.starts_with(p)) && !s.contains(' ');
    drive || share || variable || unix || s.starts_with("file:///")
}

/// "#0a84ff", "#fff", "#0a84ffcc", "rgb(10, 132, 255)", "rgba(10 132 255 / 50%)", "hsl(211, 100%, 52%)"
pub fn colour(s: &str) -> Option<[u8; 4]> {
    let s = s.trim().trim_end_matches(';').trim_end();
    if s.len() > 60 || !s.is_ascii() { return None; }
    if let Some(h) = s.strip_prefix('#') {
        if !h.bytes().all(|b| b.is_ascii_hexdigit()) { return None; }
        let n = |a: usize, b: usize| u8::from_str_radix(&h[a..b], 16).ok();
        return match h.len() {
            3 | 4 => { let d = |i: usize| Some(n(i, i + 1)? * 17); Some([d(0)?, d(1)?, d(2)?, if h.len() == 4 { d(3)? } else { 255 }]) }
            6 | 8 => Some([n(0, 2)?, n(2, 4)?, n(4, 6)?, if h.len() == 8 { n(6, 8)? } else { 255 }]),
            _ => None,
        };
    }
    let lower = s.to_ascii_lowercase();
    let (name, rest) = lower.split_once('(')?;
    let inner = rest.strip_suffix(')')?;
    let parts: Vec<&str> = inner.split([',', '/', ' ']).filter(|p| !p.is_empty()).collect();
    if !matches!(parts.len(), 3 | 4) || inner.contains(['(', ')']) { return None; }
    let value = |p: &str, full: f64| -> Option<f64> {
        let (n, k) = match p.strip_suffix('%') { Some(n) => (n, full / 100.0), None => (p.strip_suffix("deg").unwrap_or(p), 1.0) };
        if !n.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'-' | b'+')) { return None; }
        n.parse::<f64>().ok().map(|v| v * k)
    };
    let byte = |v: f64| v.round().clamp(0.0, 255.0) as u8;
    let alpha = match parts.get(3) { Some(p) => byte(value(p, 1.0)? * 255.0), None => 255 };
    match name.trim() {
        "rgb" | "rgba" => Some([byte(value(parts[0], 255.0)?), byte(value(parts[1], 255.0)?), byte(value(parts[2], 255.0)?), alpha]),
        "hsl" | "hsla" => {
            if !parts[1].ends_with('%') || !parts[2].ends_with('%') { return None; }
            let (h, s, l) = (value(parts[0], 360.0)?.rem_euclid(360.0) / 30.0, value(parts[1], 1.0)?.clamp(0.0, 1.0), value(parts[2], 1.0)?.clamp(0.0, 1.0));
            let a = s * l.min(1.0 - l);
            let f = |n: f64| { let k = (n + h) % 12.0; byte((l - a * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)) * 255.0) };
            Some([f(0.0), f(8.0), f(4.0), alpha])
        }
        _ => None,
    }
}

/// Counts the signs of a program: how lines end, brackets, words that begin a line. Prose has few of them.
fn code(s: &str) -> bool {
    let lines: Vec<&str> = s.lines().map(str::trim_end).filter(|l| !l.trim().is_empty()).take(200).collect();
    let first = lines[0].trim_start();
    if first.starts_with("#!/") || first.starts_with("<?xml") || first.starts_with("<!DOCTYPE") || first.starts_with("```") { return true; }
    if s.starts_with(['{', '[']) && s.len() < LOOK && s.len() > 2 && serde_json::from_str::<serde::de::IgnoredAny>(s).is_ok() { return true; }
    if s.starts_with('<') && s.ends_with('>') && s.contains("</") { return true; }
    const OPENERS: [&str; 44] = ["fn ", "pub ", "let ", "const ", "var ", "import ", "from ", "def ", "class ", "#include", "using ", "namespace ", "function ", "return ", "if (", "for (", "while (", "else", "struct ", "enum ", "impl ", "package ", "func ", "public ",
        "private ", "static ", "void ", "int ", "async ", "await ", "SELECT ", "INSERT ", "UPDATE ", "CREATE ", "$ ", "sudo ", "git ", "npm ", "cargo ", "pip ", "docker ", "//", "/*", "@"];
    let mut points = 0;
    for l in &lines {
        let t = l.trim_start();
        let ends = t.ends_with([';', '{', '}']) || t.ends_with("=>") || t.ends_with("):") || t.ends_with("},") || t.ends_with("})") || t.ends_with(");");
        let opens = OPENERS.iter().any(|o| t.starts_with(o));
        let signs = ["()", "->", "=>", "::", "==", "!=", "&&", "||", " = ", "+=", "</", "/>", "[]", "${", ").", "--"].iter().filter(|p| t.contains(**p)).count();
        points += ends as usize * 2 + (opens && (ends || signs > 0 || t.contains(['(', '=', '"', '*']))) as usize * 2 + signs.min(2) + (opens && t.len() < 80 && !t.ends_with('.') && ["git ", "npm ", "cargo ", "sudo ", "pip ", "docker ", "#include"].iter().any(|c| t.starts_with(c))) as usize * 3;
    }
    if lines.len() == 1 { points >= 3 } else { points >= lines.len().max(3) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_them_apart() {
        for (text, want) in [
            ("https://github.com/x", Kind::Link), ("  http://localhost:8080/a?b=c \n", Kind::Link), ("www.example.com.tr", Kind::Link), ("github.com/rust-lang/rust", Kind::Link), ("example.com:8080", Kind::Link), ("spotify:track:1", Kind::Link),
            ("ali.veli@example.com", Kind::Email), ("a+b@mail.example.co.uk", Kind::Email), ("a@b", Kind::Plain), ("@kaan", Kind::Plain), ("a b@c.com", Kind::Plain),
            ("#0a84ff", Kind::Colour([10, 132, 255, 255])), ("#fff", Kind::Colour([255; 4])), ("#0A84FF80", Kind::Colour([10, 132, 255, 128])), ("rgb(10, 132, 255)", Kind::Colour([10, 132, 255, 255])), ("rgba(10 132 255 / 50%)", Kind::Colour([10, 132, 255, 128])),
            ("hsl(0, 100%, 50%)", Kind::Colour([255, 0, 0, 255])), ("hsl(120deg 100% 25%)", Kind::Colour([0, 128, 0, 255])), ("hsla(-120, 100%, 50%, 0.5)", Kind::Colour([0, 0, 255, 128])), ("#fffff", Kind::Plain), ("#kaan", Kind::Plain), ("rgb(1,2)", Kind::Plain),
            ("42", Kind::Number), ("-3,14", Kind::Number), ("1.234.567,89", Kind::Number), ("1,234.5", Kind::Number), ("12 500", Kind::Number), ("%20", Kind::Number), ("₺1.250,00", Kind::Number), ("1.2.3", Kind::Plain), ("0532 123 45 67", Kind::Plain), ("12 5", Kind::Plain), ("15:30", Kind::Plain),
            (r"C:\Users\a\a.txt", Kind::Path), ("\"C:\\Program Files\\x\"", Kind::Path), (r"\\server\share\x", Kind::Path), (r"%APPDATA%\ZeiLand", Kind::Path), ("/usr/bin/env", Kind::Path), ("~/notes", Kind::Path), ("C:\\a\r\nD:\\b\r\n", Kind::Path), ("file:///C:/a", Kind::Path), ("a/b", Kind::Plain),
            ("fn main() {\n    println!(\"hi\");\n}", Kind::Code), ("let x = foo(1);", Kind::Code), ("{\"a\": [1, 2]}", Kind::Code), ("<div>\n<b>x</b></div>", Kind::Code), ("git commit -m \"x\"", Kind::Code), ("npm install react", Kind::Code), ("git gud, they said.", Kind::Plain), ("def f(x):\n    return x + 1", Kind::Code), ("SELECT * FROM a WHERE b = 1;", Kind::Code),
            ("Merhaba dünya", Kind::Plain), ("Süt, ekmek; yumurta.\nSonra eve gel.", Kind::Plain), ("Let me know if you can come (or not).", Kind::Plain), ("From here on it gets hard.\nReturn at five.\nUsing it is fun.", Kind::Plain), ("notes.md", Kind::Plain), ("", Kind::Plain), ("   \n ", Kind::Plain),
        ] { assert_eq!(kind(text), want, "{text:?}"); }
        assert_eq!(kind(&"a".repeat(5_000_000)), Kind::Plain);
        assert_eq!(kind(&"1".repeat(5_000_000)), Kind::Plain);
    }

    #[test]
    fn one_line_of_it() {
        assert_eq!(preview("  a \r\n\t b  c ", 80), "a b c");
        assert_eq!(preview("merhaba dünya", 8), "merhaba…");
        assert_eq!(preview("merhaba dünya", 9), "merhaba…");
        assert_eq!(preview("merhaba dünya", 10), "merhaba d…");
        assert_eq!((preview("abc", 3), preview("abcd", 3), preview("ab", 1), preview("ab", 0)), ("abc".into(), "ab…".into(), "…".into(), String::new()));
        assert_eq!(preview("çok", 3), "çok");
        assert_eq!(preview(&" ".repeat(1_000_000), 20), "");
        assert_eq!(preview(&"x".repeat(1_000_000), 20).chars().count(), 20);
    }
}
