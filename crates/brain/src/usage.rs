// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! How long which program was in front, day by day.
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::civil::Date;

/// By day ("2026-12-27") and program, in seconds.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Usage { pub days: BTreeMap<String, BTreeMap<String, u32>> }

const KEPT: usize = 90;

impl Usage {
    pub fn load(text: &str) -> Option<Usage> { serde_json::from_str(text).ok() }
    pub fn text(&self) -> String { serde_json::to_string(self).unwrap_or_default() }

    pub fn add(&mut self, day: Date, program: &str, seconds: u32) {
        if seconds == 0 || program.is_empty() { return; }
        *self.days.entry(day.iso()).or_default().entry(program.to_owned()).or_default() += seconds;
        while self.days.len() > KEPT { self.days.pop_first(); }
    }
    pub fn total(&self, day: Date) -> u32 { self.days.get(&day.iso()).map_or(0, |d| d.values().sum()) }
    pub fn of(&self, day: Date, program: &str) -> u32 { self.days.get(&day.iso()).and_then(|d| d.get(program)).copied().unwrap_or(0) }

    /// From `first` to `last`, the longest first.
    pub fn programs(&self, first: Date, last: Date) -> Vec<(String, u32)> {
        let mut all: BTreeMap<&str, u32> = BTreeMap::new();
        for d in self.days.range(first.iso()..=last.iso()) { for (p, s) in d.1 { *all.entry(p).or_default() += s; } }
        let mut all: Vec<(String, u32)> = all.into_iter().map(|(p, s)| (p.to_owned(), s)).collect();
        all.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_and_programs() {
        let day = |n| Date::new(2026, 12, 1).unwrap().plus(n);
        let mut u = Usage::default();
        u.add(day(0), "Game", 600);
        u.add(day(1), "Brave", 100);
        u.add(day(1), "Game", 60);
        u.add(day(1), "Brave", 50);
        u.add(day(1), "", 50);
        assert_eq!((u.total(day(1)), u.of(day(1), "Brave"), u.total(day(5))), (210, 150, 0));
        assert_eq!(u.programs(day(0), day(1)), [("Game".to_owned(), 660), ("Brave".to_owned(), 150)]);
        assert_eq!(Usage::load(&u.text()).unwrap(), u);
        for n in 2..120 { u.add(day(n), "Brave", 1); }
        assert_eq!((u.days.len(), u.total(day(1)), u.total(day(119))), (KEPT, 0, 1));
        assert!(Usage::load("{").is_none());
    }
}
