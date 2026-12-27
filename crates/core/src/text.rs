// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Comparing words the way a person types them.

/// Letters without their marks and case: "Şarkı" and "sarki" are the same word to someone typing in a hurry.
pub fn fold(c: char) -> char {
    match c {
        'ı' | 'İ' | 'I' | 'î' | 'í' | 'ì' | 'ï' | 'Î' => 'i', 'ş' | 'Ş' | 'ś' => 's', 'ğ' | 'Ğ' => 'g', 'ü' | 'Ü' | 'û' | 'ú' | 'ù' => 'u',
        'ö' | 'Ö' | 'ó' | 'ô' | 'ò' | 'ø' => 'o', 'ç' | 'Ç' | 'ć' | 'č' => 'c', 'â' | 'á' | 'à' | 'ä' | 'å' | 'Â' | 'Ä' | 'ą' => 'a',
        'é' | 'è' | 'ê' | 'ë' | 'ę' | 'É' => 'e', 'ñ' | 'ń' => 'n', 'ł' => 'l', 'ž' | 'ż' | 'ź' => 'z',
        c => c.to_lowercase().next().unwrap_or(c),
    }
}
pub fn folded(s: &str) -> String { s.chars().map(fold).collect() }

/// Orders names as a list for people: marks and case do not count.
pub fn sort_key(s: &str) -> String { folded(s.trim_start_matches(|c: char| !c.is_alphanumeric())) }

/// How well `query` finds `name`: None if it does not, else larger is better. The start of the name beats the start of a
/// word, that beats initials ("vsc"), those beat letters inside a word.
pub fn score(query: &str, name: &str) -> Option<f32> {
    let (q, n) = (folded(query.trim()), folded(name));
    if q.is_empty() { return None; }
    let near = 1.0 - (n.chars().count() as f32 / 200.0).min(0.5);
    if n == q { return Some(120.0); }
    if n.starts_with(&q) { return Some(100.0 * near); }
    let starts: Vec<usize> = n.char_indices().filter(|(i, c)| c.is_alphanumeric()
        && n[..*i].chars().next_back().is_none_or(|p| !p.is_alphanumeric())).map(|(i, _)| i).collect();
    if starts.iter().any(|i| n[*i..].starts_with(&q)) { return Some(80.0 * near); }
    // Every word typed starts some word of the name, in any order.
    let words: Vec<&str> = q.split_whitespace().collect();
    if words.len() > 1 && words.iter().all(|w| starts.iter().any(|i| n[*i..].starts_with(w))) { return Some(70.0 * near); }
    let initials: String = starts.iter().filter_map(|i| n[*i..].chars().next()).collect();
    if q.chars().count() > 1 && initials.starts_with(&q) { return Some(60.0 * near); }
    if q.chars().count() > 2 && n.contains(&q) { return Some(40.0 * near); }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_what_is_meant() {
        assert!(score("sark", "Şarkılar").unwrap() > score("lar", "Şarkılar").unwrap());
        assert!(score("vsc", "Visual Studio Code").is_some());
        assert!(score("code", "Visual Studio Code").unwrap() > score("vsc", "Visual Studio Code").unwrap());
        assert!(score("code visual", "Visual Studio Code").is_some());
        assert!(score("xyz", "Visual Studio Code").is_none());
        assert!(score("IS", "ışık").is_some());
    }
}
