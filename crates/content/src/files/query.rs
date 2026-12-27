// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! What was typed, as questions for the index and as a judgement of what comes back. Nothing here needs Windows.
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use zei_core::text::{fold, folded};

use super::{Hit, index::COLUMNS};

/// How many spellings of one search the index is asked for: 16 take it about 60 ms, 8 half of that.
const SPELLINGS: usize = 16;

pub struct Query {
    /// Folded, whole and in words: this is what names are compared with.
    whole: String,
    words: Vec<String>,
    /// Lower case with its marks.
    typed: String,
    /// The runs of letters and digits in it, folded: all that is ever put into a question for the index as a word, so
    /// no quote or operator gets there.
    runs: Vec<String>,
}

impl Query {
    pub fn new(typed: &str) -> Query {
        let typed: String = typed.trim().chars().take(100).collect();
        let whole = typed.split_whitespace().map(folded).collect::<Vec<_>>().join(" ");
        let runs = whole.split(|c: char| !c.is_alphanumeric()).filter(|r| !r.is_empty()).take(6).map(str::to_owned).collect();
        Query { words: whole.split(' ').filter(|w| !w.is_empty()).map(str::to_owned).collect(), typed: lower(&typed), whole, runs }
    }

    pub fn is_empty(&self) -> bool { self.words.is_empty() }

    /// Names in which words start like the ones typed, the latest first.
    pub fn by_words(&self, top: usize) -> Option<String> {
        self.contains("System.FileName").map(|c| ask(top, &format!("{c} ORDER BY System.DateModified DESC")))
    }

    /// Names that begin with it, for when there is too much of the above.
    pub fn by_start(&self, top: usize) -> Option<String> {
        let spelled = spellings(self.words.first()?, SPELLINGS / 2);
        let any: Vec<_> = spelled.iter().map(|s| format!("System.FileName LIKE '{}%'", like(s))).collect();
        Some(ask(top, &format!("({}) ORDER BY System.DateModified DESC", any.join(" OR "))))
    }

    /// Names with the words anywhere in them. The index has to read every name for that.
    pub fn by_letters(&self, top: usize) -> Option<String> {
        if self.whole.chars().count() < 3 { return None; }
        let all: Vec<_> = self.typed.split_whitespace().take(4).map(|w| {
            let (typed, plain) = (like(w), like(&folded(w)));
            if typed == plain { format!("System.FileName LIKE '%{typed}%'") }
            else { format!("(System.FileName LIKE '%{typed}%' OR System.FileName LIKE '%{plain}%')") }
        }).collect();
        Some(ask(top, &format!("{} ORDER BY System.DateModified DESC", all.join(" AND "))))
    }

    /// Files with the words in their text.
    pub fn by_content(&self, top: usize) -> Option<String> {
        if self.whole.chars().count() < 3 { return None; }
        self.contains("System.Search.Contents").map(|c| ask(top, &format!("{c} ORDER BY System.DateModified DESC")))
    }

    fn contains(&self, column: &str) -> Option<String> {
        if self.runs.is_empty() { return None; }
        let each = (SPELLINGS / self.runs.len()).max(2);
        let all: Vec<_> = self.runs.iter().map(|run| {
            let any: Vec<_> = spellings(run, each).iter().map(|s| format!("\"{s}*\"")).collect();
            format!("({})", any.join(" OR "))
        }).collect();
        Some(format!("CONTAINS({column}, '{}')", all.join(" AND ")))
    }

    /// How well a name answers: the start of the name, then of a word in it, then of its words in any order, then
    /// letters inside it. None if it does not.
    pub fn name_score(&self, name: &str) -> Option<f32> {
        let name = folded(name);
        let stem = name.rsplit_once('.').map_or(name.as_str(), |(s, _)| s);
        let starts = |w: &str| name.match_indices(w).any(|(i, _)| name[..i].chars().next_back().is_none_or(|c| !c.is_alphanumeric()));
        let kind = if name == self.whole || stem == self.whole { 115.0 }
            else if name.starts_with(&self.whole) { 100.0 }
            else if starts(&self.whole) { 80.0 }
            else if self.words.iter().all(|w| starts(w)) { 70.0 }
            else if name.contains(&self.whole) { 45.0 }
            else if self.words.iter().all(|w| name.contains(w.as_str())) { 35.0 }
            else { return None };
        Some(kind - (name.chars().count() as f32 / 12.0).min(8.0))
    }

    /// The name's answer with what else speaks for a file. A name that says nothing leaves its contents.
    pub fn score(&self, hit: &Hit, places: &Places, now: SystemTime) -> f32 {
        // Folders share their names with a hundred others.
        let folder = if hit.folder { -6.0 } else { 0.0 };
        self.name_score(&hit.name).unwrap_or(5.0) + recency(hit.modified, now) + places.weight(&hit.path) + folder
    }
}

fn ask(top: usize, condition: &str) -> String { format!("SELECT TOP {top} {COLUMNS} FROM SystemIndex WHERE SCOPE='file:' AND {condition}") }

/// Lower case for the index: it keeps every capital I as an "i", in Turkish too.
fn lower(s: &str) -> String { s.replace(['I', 'İ'], "i").to_lowercase() }

/// Text inside a LIKE pattern: it cannot end the string, and its wildcards are letters.
fn like(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 4);
    for c in s.chars() {
        match c {
            '\'' => out.push_str("''"),
            '%' | '_' | '[' => { out.push('['); out.push(c); out.push(']'); }
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// The index tells "ş" from "s", people in a hurry do not: every way a folded word may be written with Turkish letters.
/// When that is more than `most`, the word is cut short; what comes back too much is sorted out by `name_score`.
fn spellings(word: &str, most: usize) -> Vec<String> {
    let mut all = vec![String::new()];
    for c in word.chars() {
        let other = match c { 'c' => 'ç', 'g' => 'ğ', 'i' => 'ı', 'o' => 'ö', 's' => 'ş', 'u' => 'ü', _ => { for s in &mut all { s.push(c); } continue } };
        // No word starts with a soft g.
        if c == 'g' && all[0].is_empty() { all[0].push(c); continue; }
        if all.len() * 2 > most { break; }
        all = all.iter().flat_map(|s| [c, other].map(|c| format!("{s}{c}"))).collect();
    }
    debug_assert!(word.chars().all(|c| fold(c) == c));
    all
}

/// Something changed lately is more likely meant: 12 for just now, half after a week or two, little after a year.
fn recency(modified: Option<SystemTime>, now: SystemTime) -> f32 {
    let Some(at) = modified else { return 0.0 };
    let days = now.duration_since(at).unwrap_or(Duration::ZERO).as_secs_f32() / 86400.0;
    12.0 / (1.0 + days / 10.0)
}

/// Where people keep their own things.
pub struct Places { own: Vec<String>, home: String }

impl Places {
    pub fn new(own: &[PathBuf], home: &Path) -> Places {
        let key = |p: &Path| format!("{}\\", p.to_string_lossy().trim_end_matches('\\').to_lowercase());
        Places { own: own.iter().map(|p| key(p)).collect(), home: key(home) }
    }

    fn weight(&self, path: &Path) -> f32 {
        let path = path.to_string_lossy().to_lowercase();
        // What tools put there: thousands of files with ordinary names.
        const MACHINERY: [&str; 12] = ["\\node_modules\\", "\\.git\\", "\\target\\", "\\appdata\\", "\\__pycache__\\", "\\.venv\\", "\\venv\\",
            "\\site-packages\\", "\\obj\\", "\\.cargo\\", "\\.rustup\\", "\\.vs\\"];
        if MACHINERY.iter().any(|m| path.contains(m)) { return -24.0; }
        if self.own.iter().any(|o| path.starts_with(o.as_str())) { return 8.0; }
        if path.starts_with(&self.home) { return 3.0; }
        // "C:\Windows\…" without the drive.
        let inner = path.get(2..).unwrap_or_default();
        if ["\\windows\\", "\\program files", "\\programdata\\", "\\$"].iter().any(|s| inner.starts_with(s)) { return -20.0; }
        0.0
    }
}

/// The best `limit` of them. The same file may have come twice.
pub fn rank(found: &HashMap<PathBuf, Hit>, query: &Query, places: &Places, now: SystemTime, limit: usize) -> Vec<Hit> {
    let mut scored: Vec<(f32, &Hit)> = found.values().map(|h| (query.score(h, places, now), h)).collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.path.cmp(&b.1.path)));
    scored.into_iter().take(limit).map(|(_, h)| h.clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(path: &str, days: u64) -> Hit {
        Hit::new(PathBuf::from(path), Some(SystemTime::UNIX_EPOCH + Duration::from_secs(86400 * (10_000 - days))), 1, false)
    }
    fn now() -> SystemTime { SystemTime::UNIX_EPOCH + Duration::from_secs(86400 * 10_000) }
    fn places() -> Places { Places::new(&[PathBuf::from(r"C:\Users\a\Documents"), PathBuf::from(r"C:\Users\a\Desktop\")], Path::new(r"C:\Users\a")) }

    #[test]
    fn spells_turkish() {
        assert_eq!(spellings("sik", 16), ["sik", "sık", "şik", "şık"]);
        assert_eq!(spellings("gol", 16), ["gol", "göl"]);
        assert_eq!(spellings("susurluk", 16).len(), 16);
        assert!(spellings("susurluk", 16).iter().all(|s| s.chars().count() == 6), "cut before the letter that is too many");
        assert_eq!(spellings("abc", 1), ["ab"]);
    }

    #[test]
    fn nothing_typed_gets_out_of_its_quotes() {
        let q = Query::new(r#"a'b" OR 1=1 --;) x%_[y"#);
        let sql = q.by_words(5).unwrap();
        let inside = sql.split('\'').nth(3).unwrap(); // between the quotes of CONTAINS
        assert!(inside.chars().all(|c| c.is_alphanumeric() || " ()\"*".contains(c)), "{inside}");
        assert_eq!(sql.matches('\'').count(), 4);
        for sql in [q.by_letters(5).unwrap(), q.by_start(5).unwrap(), q.by_content(5).unwrap()] {
            // Inside a string, quotes come in pairs only.
            assert_eq!(sql.replace("''", "").matches('\'').count() % 2, 0, "{sql}");
        }
        assert_eq!(like("50%_[x]'\n"), "50[%][_][[]x]''");
        assert!(Query::new("%%%").by_words(5).is_none() && Query::new("%%%").by_letters(5).is_some());
        assert!(Query::new("  ").is_empty());
    }

    #[test]
    fn asks_in_lower_case() {
        assert!(Query::new("INDEX").by_letters(1).unwrap().contains("'%index%'"));
        assert!(Query::new("Çizgi").by_letters(1).unwrap().contains("'%çizgi%' OR System.FileName LIKE '%cizgi%'"));
        assert!(Query::new("ab").by_letters(1).is_none());
    }

    #[test]
    fn judges_names() {
        let q = |t: &str, n: &str| Query::new(t).name_score(n);
        assert!(q("rapor", "rapor.pdf") > q("rapor", "raporlar.pdf"));
        assert!(q("rapor", "raporlar.pdf") > q("rapor", "yeni rapor.pdf"));
        assert!(q("rapor", "yeni rapor.pdf") > q("rapor", "altrapor.pdf"));
        assert!(q("sarki", "Şarkı sözü.txt").is_some() && q("ŞARKI", "sarki.txt").is_some());
        assert!(q("2024 rapor", "rapor-2024.pdf") > q("por 24", "rapor-2024.pdf"));
        assert!(q("rapor.pdf", "rapor.pdf") > q("rapor.pdf", "eski rapor.pdf"));
        assert_eq!(q("xyz", "rapor.pdf"), None);
    }

    #[test]
    fn ranks() {
        let q = Query::new("rapor");
        let all = [
            hit(r"C:\Windows\rapor.txt", 0), hit(r"C:\Users\a\Documents\rapor.txt", 300), hit(r"C:\Users\a\Documents\rapor eski.txt", 900),
            hit(r"C:\Users\a\Documents\rapor yeni.txt", 1), hit(r"C:\Users\a\code\node_modules\rapor.txt", 0), hit(r"C:\Users\a\Desktop\notlar.txt", 0),
        ];
        let found = all.iter().map(|h| (h.path.clone(), h.clone())).collect();
        let order: Vec<_> = rank(&found, &q, &places(), now(), 5).into_iter().map(|h| h.path.to_string_lossy().into_owned()).collect();
        assert_eq!(order[0], r"C:\Users\a\Documents\rapor.txt");
        assert!(order.iter().position(|p| p.contains("yeni")) < order.iter().position(|p| p.contains("eski")), "{order:?}");
        assert!(order.iter().position(|p| p.contains("yeni")) < order.iter().position(|p| p.contains("Windows")), "{order:?}");
        assert_eq!(order.len(), 5, "the one with nothing but contents is last and left out");
    }

    #[test]
    fn lately() {
        assert!(recency(Some(now()), now()) > recency(Some(now() - Duration::from_secs(86400 * 30)), now()));
        assert_eq!(recency(None, now()), 0.0);
        assert!(recency(Some(now() + Duration::from_secs(99)), now()) <= 12.0);
    }
}
