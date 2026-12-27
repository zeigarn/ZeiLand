// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Cuts typed text into words, digits and signs. Every parser here reads these tokens, never raw characters, so a short
//! name such as "sat" can only match a whole word.

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind { Word, Digits, Sign }

#[derive(Clone, Debug)]
pub struct Token<'a> {
    pub kind: Kind,
    pub raw: &'a str,
    /// Without marks and case; quotes and dashes of every shape are one and the same.
    pub text: String,
    pub start: usize,
    pub end: usize,
    /// No space before it.
    pub glued: bool,
}

impl Token<'_> {
    pub fn is(&self, s: &str) -> bool { self.text == s }
    pub fn any(&self, list: &[&str]) -> bool { list.contains(&self.text.as_str()) }
    pub fn digits(&self) -> bool { self.kind == Kind::Digits }
    pub fn word(&self) -> bool { self.kind == Kind::Word }
    /// The digits as a number, None for anything else and for numbers no date or time has.
    pub fn small(&self) -> Option<u32> { if self.digits() && self.raw.len() <= 6 { self.raw.parse().ok() } else { None } }
    pub fn capital(&self) -> bool { self.word() && self.raw.chars().next().is_some_and(char::is_uppercase) }
}

/// Marks that some programs write as a character of their own ("s" + cedilla).
fn mark(c: char) -> bool { ('\u{300}'..='\u{36f}').contains(&c) }

fn fold(c: char) -> char { match c { 'µ' | 'μ' => 'u', c => zei_core::text::fold(c) } }

pub fn plain(s: &str) -> String { s.chars().filter(|c| !mark(*c)).map(fold).collect() }

fn sign(c: char) -> char {
    match c {
        '’' | '‘' | '`' | '´' | '′' | 'ʼ' => '\'', '“' | '”' | '″' | '„' => '"',
        '–' | '—' | '−' | '‐' | '‑' | '‒' => '-', '٪' | '％' => '%', c => c,
    }
}

pub fn cut(s: &str) -> Vec<Token<'_>> {
    let mut out: Vec<Token> = Vec::new();
    let mut it = s.char_indices().peekable();
    let mut glued = false;
    while let Some((start, c)) = it.next() {
        // Characters nobody can see (joiners, direction marks) come along with text copied from web pages.
        if matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}') { continue; }
        if c.is_whitespace() || c.is_control() { glued = false; continue; }
        let kind = if c.is_ascii_digit() { Kind::Digits } else if c.is_alphabetic() { Kind::Word } else { Kind::Sign };
        let mut end = start + c.len_utf8();
        while kind != Kind::Sign && let Some(&(i, n)) = it.peek() {
            if !(if kind == Kind::Digits { n.is_ascii_digit() } else { n.is_alphabetic() || mark(n) }) { break; }
            end = i + n.len_utf8();
            it.next();
        }
        let raw = &s[start..end];
        out.push(Token { kind, raw, text: if kind == Kind::Sign { sign(c).to_string() } else { plain(raw) }, start, end, glued: glued && !out.is_empty() });
        glued = true;
    }
    out
}

/// The first `max` bytes, cut between characters.
pub fn head(s: &str, max: usize) -> &str { &s[..s.floor_char_boundary(max)] }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cuts_words_digits_and_signs() {
        let t = cut("Yarın 15:00’te Şişli, 3pm");
        let texts: Vec<&str> = t.iter().map(|t| t.text.as_str()).collect();
        assert_eq!(texts, ["yarin", "15", ":", "00", "'", "te", "sisli", ",", "3", "pm"]);
        assert!(t[2].glued && !t[1].glued && t[9].glued && t[6].capital());
        assert_eq!(cut("s\u{327}alı")[0].text, "sali");
        assert!(cut(" \u{200b}\u{feff} ").is_empty());
        assert_eq!(head("ağaç", 2), "a");
    }
}
