// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Emoji and signs by their names in Turkish and English, from Unicode's own lists (`tools/symbols.py`).
use std::sync::OnceLock;

use zei_core::text::folded;

const LIST: &str = include_str!("../../../assets/symbols.txt");

#[derive(Debug)]
pub struct Symbol { pub text: &'static str, names: [&'static str; 2], /** Name and words without marks and case, Turkish and English. */ plain: [(String, String); 2] }

impl Symbol { pub fn name(&self, turkish: bool) -> &'static str { self.names[!turkish as usize] } }

/// All of them, in the order people know from their phones. Read at the first call, which takes some milliseconds.
pub fn all() -> &'static [Symbol] {
    static ALL: OnceLock<Vec<Symbol>> = OnceLock::new();
    ALL.get_or_init(|| LIST.lines().filter_map(|l| {
        let mut parts = l.split('\t');
        let text = parts.next()?;
        let mut one = || { let (name, words) = parts.next()?.split_once('|').map_or((None, ""), |(n, w)| (Some(n), w)); Some((name, words)) };
        let (tr, en) = (one()?, one()?);
        // A line without more words has only the name.
        let fields: Vec<&'static str> = l.split('\t').skip(1).map(|p| p.split('|').next().unwrap_or(p)).collect();
        let names = [tr.0.unwrap_or(fields[0]), en.0.unwrap_or(fields[1])];
        Some(Symbol { text, names, plain: [(folded(names[0]), folded(tr.1)), (folded(names[1]), folded(en.1))] })
    }).collect())
}

/// The best first. Both languages count, the user's own a little more.
pub fn find(query: &str, turkish: bool, most: usize) -> Vec<(f32, &'static Symbol)> {
    let q = folded(query.trim());
    let words: Vec<&str> = q.split_whitespace().collect();
    if words.is_empty() { return vec![]; }
    let starts = |text: &str, w: &str| text.split(|c: char| !c.is_alphanumeric()).any(|t| t.starts_with(w));
    let mut found: Vec<(f32, &Symbol)> = all().iter().filter_map(|s| {
        if s.text == query.trim() { return Some((200.0, s)); }
        let best = s.plain.iter().enumerate().map(|(i, (name, more))| {
            let near = 1.0 - (name.chars().count() as f32 / 120.0).min(0.5);
            let v = if *name == q { 130.0 } else if name.starts_with(&q) { 100.0 * near } else if words.iter().all(|w| starts(name, w)) { 80.0 * near }
                else if words.iter().all(|w| starts(name, w) || starts(more, w)) { 50.0 * near } else { 0.0 };
            if (i == 0) == turkish { v } else { v * 0.8 }
        }).fold(0.0, f32::max);
        (best > 0.0).then_some((best, s))
    }).collect();
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    found.truncate(most);
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn by_name_in_both_languages() {
        assert!(all().len() > 2000 && all().iter().all(|s| !s.name(true).is_empty() && !s.name(false).is_empty()));
        assert_eq!(find("kırmızı kalp", true, 1)[0].1.text, "❤️");
        assert_eq!(find("red heart", true, 1)[0].1.text, "❤️");
        assert!(find("bitcoin", true, 3).iter().any(|f| f.1.text == "₿"));
        assert!(find("gozyasi", true, 5).iter().any(|f| f.1.text == "😂"));
        assert!(find("xqzw", true, 5).is_empty() && find(" ", true, 5).is_empty());
    }
}
