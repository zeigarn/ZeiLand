// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! The to-do list and the calendar entries made here, kept as one readable JSON file. What a newer version or a person
//! wrote into that file and this one does not know is carried along and written back.

use crate::civil::{Date, LocalTime};
use crate::when::Entry;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

fn no(b: &bool) -> bool { !*b }

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Task {
    pub id: u64,
    pub title: String,
    #[serde(default, skip_serializing_if = "no")]
    pub done: bool,
    /// Midnight if `all_day`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due: Option<LocalTime>,
    #[serde(default, skip_serializing_if = "no")]
    pub all_day: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub done_at: Option<LocalTime>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Event {
    pub id: u64,
    pub title: String,
    /// Midnight of the first day if `all_day`.
    pub start: LocalTime,
    #[serde(default, skip_serializing_if = "no")]
    pub all_day: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minutes: Option<u32>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub place: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Event {
    /// All-day entries last until the midnight after their last day, others as long as they say or for no time at all.
    pub fn end(&self) -> LocalTime {
        let minutes = self.minutes.unwrap_or(0) as i64;
        if self.all_day { self.start.midnight().plus((minutes + 1439) / 1440 * 86_400).max(self.start.midnight().plus(86_400)) } else { self.start.plus(minutes * 60) }
    }
}

/// How the open tasks are listed. Done ones come last either way, the latest first.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Order {
    /// As the person arranged them.
    Hand,
    /// By date; those without one keep their arrangement behind the rest.
    Date,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Book {
    pub tasks: Vec<Task>,
    pub events: Vec<Event>,
    /// Entries of the file that could not be read, by the list they were in; they are saved again as they were.
    unread: [Vec<Value>; 2],
    extra: Map<String, Value>,
}

const VERSION: u64 = 1;
const LISTS: [&str; 2] = ["tasks", "events"];

/// Reads what can be read of one list and keeps the rest.
fn list<T: serde::de::DeserializeOwned>(all: &mut Map<String, Value>, key: &str, unread: &mut Vec<Value>) -> Result<Vec<T>, String> {
    let items = match all.remove(key) { None | Some(Value::Null) => return Ok(vec![]), Some(Value::Array(a)) => a, Some(_) => return Err(format!("\"{key}\" is not a list")) };
    Ok(items.into_iter().filter_map(|v| T::deserialize(&v).map_err(|_| unread.push(v)).ok()).collect())
}

impl Book {
    /// An empty text is a new book. An error means the file is damaged as a whole: it must be kept, not saved over.
    pub fn load(json: &str) -> Result<Book, String> {
        let json = json.trim_start_matches('\u{feff}').trim();
        if json.is_empty() { return Ok(Book::default()); }
        let mut all: Map<String, Value> = serde_json::from_str(json).map_err(|e| e.to_string())?;
        let mut unread = [vec![], vec![]];
        let tasks = list::<Task>(&mut all, LISTS[0], &mut unread[0])?;
        let events = list::<Event>(&mut all, LISTS[1], &mut unread[1])?;
        // Ours is written by `save`; that of a newer version stays with the rest of what is not known here.
        if all.get("version").and_then(Value::as_u64) == Some(VERSION) { all.remove("version"); }
        let mut book = Book { tasks, events, unread, extra: all };
        book.renumber();
        Ok(book)
    }

    pub fn save(&self) -> String {
        let mut all = Map::new();
        let mine = |v: Result<Value, serde_json::Error>, unread: &[Value]| {
            let mut a = match v { Ok(Value::Array(a)) => a, _ => vec![] };
            a.extend_from_slice(unread);
            Value::Array(a)
        };
        all.insert("version".into(), VERSION.into());
        all.insert(LISTS[0].into(), mine(serde_json::to_value(&self.tasks), &self.unread[0]));
        all.insert(LISTS[1].into(), mine(serde_json::to_value(&self.events), &self.unread[1]));
        for (k, v) in &self.extra { all.insert(k.clone(), v.clone()); }
        serde_json::to_string_pretty(&all).unwrap_or_default()
    }

    /// Numbers are never given twice; a file joined from two gets new ones where they clash.
    fn renumber(&mut self) {
        let mut seen = std::collections::HashSet::new();
        for id in self.tasks.iter_mut().map(|t| &mut t.id).chain(self.events.iter_mut().map(|e| &mut e.id)) { if *id == 0 || *id >= u64::MAX / 2 || !seen.insert(*id) { *id = 0; } }
        let mut next = seen.iter().max().copied().unwrap_or(0) + 1;
        for id in self.tasks.iter_mut().map(|t| &mut t.id).chain(self.events.iter_mut().map(|e| &mut e.id)) { if *id == 0 { *id = next; next += 1; } }
    }
    fn next_id(&self) -> u64 { self.tasks.iter().map(|t| t.id).chain(self.events.iter().map(|e| e.id)).max().unwrap_or(0) + 1 }

    // ---- tasks ----

    /// Adds to the end and returns the number. A line without a title is not a task.
    pub fn add(&mut self, title: &str, due: Option<LocalTime>, all_day: bool) -> Option<u64> {
        let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
        if title.is_empty() { return None; }
        let id = self.next_id();
        self.tasks.push(Task { id, title, due: due.map(|d| if all_day { d.midnight() } else { d }), all_day: all_day && due.is_some(), ..Task::default() });
        Some(id)
    }
    pub fn task(&self, id: u64) -> Option<&Task> { self.tasks.iter().find(|t| t.id == id) }
    pub fn task_mut(&mut self, id: u64) -> Option<&mut Task> { self.tasks.iter_mut().find(|t| t.id == id) }
    /// Turns done into open and back; says what it is now.
    pub fn toggle(&mut self, id: u64, now: LocalTime) -> Option<bool> {
        let t = self.task_mut(id)?;
        t.done = !t.done;
        t.done_at = t.done.then_some(now);
        Some(t.done)
    }
    /// The task that was taken out, so it can be put back.
    pub fn remove(&mut self, id: u64) -> Option<(usize, Task)> { let i = self.tasks.iter().position(|t| t.id == id)?; Some((i, self.tasks.remove(i))) }
    pub fn put_back(&mut self, at: usize, task: Task) { if self.task(task.id).is_none() { self.tasks.insert(at.min(self.tasks.len()), task); } }
    /// Puts one task before another, or at the end. False if one of them does not exist.
    pub fn move_before(&mut self, id: u64, before: Option<u64>) -> bool {
        if before == Some(id) || before.is_some_and(|b| self.task(b).is_none()) { return before == Some(id) && self.task(id).is_some(); }
        let Some((_, t)) = self.remove(id) else { return false };
        let at = before.and_then(|b| self.tasks.iter().position(|t| t.id == b)).unwrap_or(self.tasks.len());
        self.tasks.insert(at, t);
        true
    }
    /// Takes the done ones out and returns how many there were.
    pub fn clear_done(&mut self) -> usize { let n = self.tasks.len(); self.tasks.retain(|t| !t.done); n - self.tasks.len() }

    /// Open tasks whose time has come: the clock passed it, or it is for today or an earlier day.
    pub fn due(&self, now: LocalTime) -> Vec<&Task> {
        let mut out: Vec<&Task> = self.tasks.iter().filter(|t| !t.done && t.due.is_some_and(|d| if t.all_day { d.date <= now.date } else { d <= now })).collect();
        out.sort_by_key(|t| t.due);
        out
    }
    /// Open tasks with a time of day after `from` and up to `to`: what to ring for since the last look.
    pub fn ringing(&self, from: LocalTime, to: LocalTime) -> Vec<&Task> {
        self.tasks.iter().filter(|t| !t.done && !t.all_day && t.due.is_some_and(|d| d > from && d <= to)).collect()
    }
    pub fn listed(&self, order: Order) -> Vec<&Task> {
        let mut out: Vec<&Task> = self.tasks.iter().filter(|t| !t.done).collect();
        // On the same day the ones for the whole day come first: their time is midnight.
        if order == Order::Date { out.sort_by_key(|t| (t.due.is_none(), t.due)); }
        let open = out.len();
        out.extend(self.tasks.iter().filter(|t| t.done));
        out[open..].sort_by_key(|t| std::cmp::Reverse(t.done_at));
        out
    }

    // ---- calendar ----

    /// None without a title or a day.
    pub fn add_event(&mut self, e: &Entry) -> Option<u64> {
        let start = e.start?;
        if e.title.trim().is_empty() { return None; }
        let id = self.next_id();
        self.events.push(Event { id, title: e.title.trim().into(), start: if e.all_day { start.midnight() } else { start }, all_day: e.all_day, minutes: e.minutes, place: e.place.clone().unwrap_or_default(), extra: Map::new() });
        Some(id)
    }
    pub fn event_mut(&mut self, id: u64) -> Option<&mut Event> { self.events.iter_mut().find(|e| e.id == id) }
    pub fn remove_event(&mut self, id: u64) -> Option<Event> { let i = self.events.iter().position(|e| e.id == id)?; Some(self.events.remove(i)) }
    /// What touches the time from `from` up to `to`, day by day, all-day entries first.
    pub fn events_between(&self, from: LocalTime, to: LocalTime) -> Vec<&Event> {
        let mut out: Vec<&Event> = self.events.iter().filter(|e| e.start < to && (e.end() > from || e.start >= from)).collect();
        out.sort_by_key(|e| (e.start.date.max(from.date), !e.all_day, e.start));
        out
    }
    pub fn events_on(&self, day: Date) -> Vec<&Event> { let d = LocalTime::new(day, 0, 0); self.events_between(d, d.plus(86_400)) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::when::quick_add;

    fn t(s: &str) -> LocalTime { LocalTime::parse(s).unwrap() }
    fn titles(list: &[&Task]) -> String { list.iter().map(|t| t.title.as_str()).collect::<Vec<_>>().join(" ") }

    #[test]
    fn adds_moves_and_finishes() {
        let mut b = Book::default();
        let now = t("2026-12-26T14:00");
        let a = b.add(" süt \n al ", None, false).unwrap();
        let c = b.add("fatura", Some(t("2026-12-26T18:00")), true).unwrap();
        let d = b.add("ara", Some(t("2026-12-26T13:00")), false).unwrap();
        let e = b.add("rapor", Some(t("2026-12-28T10:00")), false).unwrap();
        assert_eq!(b.add("  ", None, false), None);
        assert_eq!((b.task(a).unwrap().title.as_str(), b.task(c).unwrap().due), ("süt al", Some(t("2026-12-26T00:00"))));
        assert_eq!(titles(&b.listed(Order::Hand)), "süt al fatura ara rapor");
        assert_eq!(titles(&b.listed(Order::Date)), "fatura ara rapor süt al");
        assert_eq!(titles(&b.due(now)), "fatura ara");
        assert_eq!((titles(&b.ringing(t("2026-12-26T12:59"), now)), b.ringing(t("2026-12-26T13:00"), now).len()), ("ara".into(), 0));
        assert!(b.move_before(e, Some(a)) && b.move_before(a, None) && b.move_before(c, Some(c)) && !b.move_before(99, None) && !b.move_before(a, Some(99)));
        assert_eq!(titles(&b.listed(Order::Hand)), "rapor fatura ara süt al");
        assert_eq!((b.toggle(e, now), b.toggle(d, now.plus(60)), b.toggle(99, now)), (Some(true), Some(true), None));
        assert_eq!(titles(&b.listed(Order::Hand)), "fatura süt al ara rapor");
        assert_eq!((b.toggle(e, now), b.task(e).unwrap().done_at), (Some(false), None));
        let (at, gone) = b.remove(c).unwrap();
        b.put_back(at, gone.clone());
        b.put_back(at, gone);
        assert_eq!((b.tasks.len(), b.clear_done(), b.tasks.len()), (4, 1, 3));
    }

    #[test]
    fn keeps_what_it_does_not_know() {
        let file = r#"{"version":3,"theme":{"a":[1,2]},"tasks":[{"id":7,"title":"x","colour":"red","due":"2026-12-26T15:00"},{"id":"broken"},{"id":7,"title":"twin"},42],"events":[{"id":9,"title":"y","start":"2026-12-27","all_day":true,"repeat":"weekly"},{"title":"no start","id":1}]}"#;
        let b = Book::load(file).unwrap();
        assert_eq!((b.tasks.len(), b.events.len()), (2, 1));
        assert_eq!((b.tasks[0].id, b.tasks[1].id), (7, 10));
        let saved: Value = serde_json::from_str(&b.save()).unwrap();
        assert_eq!((&saved["version"], &saved["theme"]["a"][1], &saved["tasks"][0]["colour"], &saved["events"][0]["repeat"]), (&3.into(), &2.into(), &"red".into(), &"weekly".into()));
        assert_eq!((saved["tasks"][2]["id"].as_str(), saved["tasks"][3].as_i64(), saved["events"][1]["title"].as_str()), (Some("broken"), Some(42), Some("no start")));
        assert_eq!(saved["tasks"][0]["due"], "2026-12-26T15:00");
        assert_eq!(Book::load(&b.save()).unwrap(), b);
        assert_eq!(Book::load(" ").unwrap(), Book::default());
        assert_eq!(Book::load("\u{feff}{}").unwrap(), Book::default());
        // Damaged files are said to be so; an empty book would be saved over them.
        for bad in ["{", "[]", "null", r#"{"tasks":5}"#, &file[..file.len() - 1]] { assert!(Book::load(bad).is_err(), "{bad}"); }
    }

    #[test]
    fn own_entries() {
        let mut b = Book::default();
        let now = t("2026-12-26T14:00");
        for line in ["yarın 15:00 dişçi 1 saat", "yarın tatil", "pazartesi 09:00 toplantı", "sadece bir iş", "yarın"] { b.add_event(&quick_add(line, now, true)); }
        assert_eq!(b.events.len(), 3);
        let day = Date::parse("2026-12-27").unwrap();
        assert_eq!(b.events_on(day).iter().map(|e| (e.title.as_str(), e.end().iso())).collect::<Vec<_>>(), [("tatil", "2026-12-28T00:00".to_string()), ("dişçi", "2026-12-27T16:00".into())]);
        assert!(b.events_between(t("2026-12-27T16:00"), t("2026-12-27T17:00")).iter().all(|e| e.all_day));
        let id = b.events[0].id;
        b.event_mut(id).unwrap().minutes = Some(30);
        assert_eq!((b.remove_event(id).map(|e| e.minutes), b.remove_event(id)), (Some(Some(30)), None));
    }
}
