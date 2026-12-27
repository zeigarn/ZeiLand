// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! What Claude Code used, counted from what it writes down of its sessions on this computer. Of each answer only its
//! number, its time and how many tokens it took are looked at, never a word of what was said.
use std::collections::HashMap;

use serde_json::Value;

/// Kept a day longer than the week that is shown.
const KEPT: i64 = 8 * 86_400;

/// Every answer once: the same one stands in the file for each of its parts, and again in sessions that go on from it.
#[derive(Default, Debug, PartialEq)]
pub struct Spent { all: HashMap<u64, (u32, u32)> }

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sums { pub five_hours: u64, /** The last seven days, today at the end. */ pub days: [u64; 7], /** Answers of today. */ pub answers: u32 }
impl Sums { pub fn today(&self) -> u64 { self.days[6] } pub fn week(&self) -> u64 { self.days.iter().sum() } }

pub fn hash(s: &str) -> u64 { s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3)) }

/// The answer in one line of a session: its number, when it was, and its tokens. What was read again from Claude's
/// short memory does not count: it is most of all tokens and costs next to nothing.
pub fn of_line(line: &str) -> Option<(u64, i64, u32)> {
    // Most lines are no answers, and some of them are very long.
    if !line.contains("\"usage\":{") || !line.contains("\"assistant\"") { return None; }
    let v: Value = serde_json::from_str(line).ok()?;
    if v["type"] != "assistant" { return None; }
    let (m, at) = (&v["message"], time_of(&v)?);
    let n: u64 = ["input_tokens", "cache_creation_input_tokens", "output_tokens"].iter().filter_map(|k| m["usage"][*k].as_u64()).sum();
    (n > 0).then_some((hash(m["id"].as_str()?), at, n.min(u32::MAX as u64) as u32))
}
fn time_of(v: &Value) -> Option<i64> { crate::limits::date(v["timestamp"].as_str()?) }
/// When a line was written, whatever is in it.
pub fn moment_of(line: &str) -> Option<i64> {
    let at = line.find("\"timestamp\":\"")? + 13;
    crate::limits::date(line.get(at..at + 20)?)
}

impl Spent {
    /// True if it says something new: an answer grows while it is written down.
    pub fn add(&mut self, (id, at, n): (u64, i64, u32)) -> bool {
        let e = self.all.entry(id).or_insert((at.clamp(0, u32::MAX as i64) as u32, 0));
        let more = n > e.1;
        e.1 = e.1.max(n);
        more
    }
    pub fn forget_old(&mut self, now: i64) { self.all.retain(|_, a| a.0 as i64 > now - KEPT); }

    /// `offset`: how far the clock on the wall is ahead of the one of the world, in seconds.
    pub fn sums(&self, now: i64, offset: i64) -> Sums {
        let mut s = Sums::default();
        let today = (now + offset).div_euclid(86_400);
        for (at, n) in self.all.values() {
            let (at, n) = (*at as i64, *n as u64);
            if at > now - 5 * 3600 { s.five_hours += n; }
            let ago = today - (at + offset).div_euclid(86_400);
            if (0..7).contains(&ago) { s.days[6 - ago as usize] += n; }
            if ago == 0 { s.answers += 1; }
        }
        s
    }

    pub fn bytes(&self) -> Vec<u8> { self.all.iter().flat_map(|(k, (at, n))| k.to_le_bytes().into_iter().chain(at.to_le_bytes()).chain(n.to_le_bytes())).collect() }
    pub fn from_bytes(b: &[u8]) -> Spent {
        let four = |b: &[u8]| u32::from_le_bytes(b.try_into().unwrap_or_default());
        Spent { all: b.chunks_exact(16).map(|c| (u64::from_le_bytes(c[..8].try_into().unwrap_or_default()), (four(&c[8..12]), four(&c[12..])))).collect() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(id: &str, at: &str, out: u32) -> String {
        format!(r#"{{"parentUuid":null,"message":{{"id":"{id}","role":"assistant","content":[{{"type":"text","text":"x"}}],"usage":{{"input_tokens":2,"cache_creation_input_tokens":98,"cache_read_input_tokens":350459,"output_tokens":{out}}}}},"type":"assistant","timestamp":"{at}"}}"#)
    }

    #[test]
    fn an_answer_counts_once_and_whole() {
        let mut s = Spent::default();
        // The same answer in three parts, still growing, and copied into another session.
        for out in [1, 900, 900] { s.add(of_line(&line("a", "2026-12-27T10:00:00.123Z", out)).unwrap()); }
        assert!(!s.add(of_line(&line("a", "2026-12-27T10:00:00.123Z", 900)).unwrap()));
        assert!(s.add(of_line(&line("b", "2026-12-26T22:30:00Z", 100)).unwrap()));
        let now = crate::limits::date("2026-12-27T12:00:00Z").unwrap();
        // In Istanbul half past ten in the evening is the next day already.
        assert_eq!(s.sums(now, 3 * 3600), Sums { five_hours: 1000, days: [0, 0, 0, 0, 0, 0, 1200], answers: 2 });
        assert_eq!(s.sums(now, 0).days, [0, 0, 0, 0, 0, 200, 1000]);
        assert_eq!(Spent::from_bytes(&s.bytes()), s);
        s.forget_old(now + 9 * 86_400);
        assert_eq!(s, Spent::default());
    }

    #[test]
    fn other_lines_are_no_answers() {
        assert_eq!(of_line(r#"{"type":"user","message":{"content":"\"usage\":{ \"assistant\""},"timestamp":"2026-12-27T10:00:00Z"}"#), None);
        assert_eq!(of_line("{\"usage\":{ \"assistant\" broken"), None);
        assert_eq!(moment_of(r#"{"a":1,"timestamp":"2026-12-27T10:00:00.5Z"}"#), crate::limits::date("2026-12-27T10:00:00Z"));
        assert_eq!(moment_of("{}"), None);
    }
}
