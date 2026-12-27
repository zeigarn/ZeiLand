// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! The public page of what someone did on GitHub, day by day.
use crate::civil::Date;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Day { pub date: Date, /** 0…4, as GitHub colours it. */ pub level: u8, pub count: u32 }

pub fn address(name: &str) -> String { format!("https://github.com/users/{name}/contributions") }
/// Letters, numbers and single hyphens, 39 at most: anything else is no name and never becomes part of an address.
pub fn is_name(s: &str) -> bool { (1..=39).contains(&s.len()) && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') && !s.starts_with('-') && !s.ends_with('-') }

fn after<'a>(s: &'a str, key: &str) -> Option<&'a str> { let i = s.find(key)? + key.len(); s[i..].split('"').next() }

/// In order of time. Empty when this is no such page.
pub fn days(page: &str) -> Vec<Day> {
    // How many it were stands apart, in what shows under the pointer.
    let mut counts = std::collections::HashMap::new();
    for t in page.split("<tool-tip").skip(1) {
        let head = t.split('<').next().unwrap_or(t);
        let (Some(of), Some(words)) = (after(head, " for=\""), head.split_once('>').map(|w| w.1.trim())) else { continue };
        let n: String = words.chars().take_while(|c| c.is_ascii_digit() || *c == ',').filter(char::is_ascii_digit).collect();
        counts.insert(of, n.parse().unwrap_or(0));
    }
    let mut all: Vec<Day> = page.split("<td").skip(1).filter_map(|t| {
        let head = t.split('>').next()?;
        let date = Date::parse(after(head, "data-date=\"")?)?;
        Some(Day { date, level: after(head, "data-level=\"")?.parse().ok().filter(|l| *l <= 4)?, count: after(head, " id=\"").and_then(|i| counts.get(i)).copied().unwrap_or(0) })
    }).collect();
    all.sort_by_key(|d| d.date);
    all.dedup_by_key(|d| d.date);
    all
}

/// Days in a row up to today; a today that is still empty does not end it.
pub fn streak(days: &[Day], today: Date) -> usize {
    let mut n = 0;
    for d in days.iter().rev().skip_while(|d| d.date > today) {
        if d.count == 0 && d.level == 0 { if d.date == today { continue; } break; }
        n += 1;
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page() {
        let page = r#"<td tabindex="0" style="width: 10px" data-date="2026-12-26" id="contribution-day-component-0-1" data-level="2" class="x"></td>
<td data-date="2026-12-25" id="contribution-day-component-0-0" data-level="0"></td><td data-date="2026-12-27" id="c-2" data-level="0"></td><td class="label">Mon</td>
<tool-tip id="t" for="contribution-day-component-0-1" class="sr-only">1,204 contributions on December 26th.</tool-tip><tool-tip for="contribution-day-component-0-0">No contributions on December 25th.</tool-tip>"#;
        let d = days(page);
        let day = |n| Date::new(2026, 12, n).unwrap();
        assert_eq!(d, [Day { date: day(25), level: 0, count: 0 }, Day { date: day(26), level: 2, count: 1204 }, Day { date: day(27), level: 0, count: 0 }]);
        assert_eq!((streak(&d, day(27)), streak(&d, day(26)), streak(&d, day(25))), (1, 1, 0));
        assert!(days("<html>nothing").is_empty());
        assert!(is_name("zeigarn") && is_name("a-1") && !is_name("") && !is_name("a/b") && !is_name("-a") && !is_name("a b?x"));
    }
}
