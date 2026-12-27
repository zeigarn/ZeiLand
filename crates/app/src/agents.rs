// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Claude Code tells us two things if the user wants it: how much of the plan is used (through its status line) and that
//! it is done or has a question (through its hooks). Both are lines in its settings.json, put there and taken out by a
//! click; everything else in the file stays as it is, and a copy of it is kept from before the first change.
use std::path::PathBuf;

use zei_core::Value;

const OURS: &str = "ZeiLand.exe";
const EVENTS: [&str; 2] = ["Stop", "Notification"];

pub fn folder() -> PathBuf { std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join(".claude")) }
fn file() -> PathBuf { folder().join("settings.json") }

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct State { /** Claude Code is there at all. */ pub there: bool, pub limits: bool, pub words: bool }

pub fn state() -> State {
    let there = folder().is_dir();
    let v = std::fs::read_to_string(file()).ok().and_then(|t| t.parse::<Value>().ok()).unwrap_or_default();
    State { there, limits: has_status(&v), words: has_hooks(&v) }
}

/// True if it is as wanted now.
pub fn set(limits: Option<bool>, words: Option<bool>) -> bool {
    let program = std::env::current_exe().unwrap_or_default().to_string_lossy().replace('\\', "/");
    let path = file();
    let old = std::fs::read_to_string(&path).unwrap_or_default();
    let Some(new) = change(&old, &program, limits, words) else { return false };
    if new == old { return true; }
    // The first copy is the one without us; it is not written over.
    let copy = path.with_file_name("settings.before-zeiland.json");
    if !old.is_empty() && !copy.exists() && std::fs::write(&copy, &old).is_err() { return false; }
    zei_core::write_own(&path, &new).is_ok()
}

/// None: the file cannot be understood, so it is left alone.
fn change(old: &str, program: &str, limits: Option<bool>, words: Option<bool>) -> Option<String> {
    let mut v: Value = if old.trim().is_empty() { Value::Object(Default::default()) } else { old.trim_start_matches('\u{feff}').parse().ok()? };
    v.as_object()?;
    if let Some(on) = limits { if on != has_status(&v) { if on { add_status(&mut v, program); } else { drop_status(&mut v); } } }
    if let Some(on) = words { if on != has_hooks(&v) { if on { add_hooks(&mut v, program)?; } else { drop_hooks(&mut v); } } }
    Some(v.pretty())
}

trait Pretty { fn pretty(&self) -> String; }
impl Pretty for Value { fn pretty(&self) -> String { format!("{self:#}\n") } }

fn text(s: impl Into<String>) -> Value { Value::String(s.into()) }
fn object(all: impl IntoIterator<Item = (&'static str, Value)>) -> Value { Value::Object(all.into_iter().map(|(k, v)| (k.to_owned(), v)).collect()) }

// ---- The status line ----

const LINE: &str = "--status-line";
fn status(v: &Value) -> Option<&str> { v["statusLine"]["command"].as_str() }
fn has_status(v: &Value) -> bool { status(v).is_some_and(|c| c.contains(OURS) && c.contains(LINE)) }

/// One that is there already goes on: it gets what we were given.
fn add_status(v: &mut Value, program: &str) {
    let ours = format!("\"{program}\" {LINE}");
    let old = status(v).map(str::to_owned).filter(|c| !c.trim().is_empty());
    let command = match old { Some(o) => format!("{ours} --pass | ({o})"), None => ours };
    if v["statusLine"].is_object() { v["statusLine"]["command"] = text(command); } else { v["statusLine"] = object([("type", text("command")), ("command", text(command))]); }
}
fn drop_status(v: &mut Value) {
    let old = status(v).and_then(|c| c.split_once("--pass | (")).and_then(|c| c.1.strip_suffix(')')).map(str::to_owned);
    match old { Some(o) => v["statusLine"]["command"] = text(o), None => if let Some(o) = v.as_object_mut() { o.shift_remove("statusLine"); } }
}

// ---- The hooks ----

fn is_ours(h: &Value) -> bool { h["command"].as_str().is_some_and(|c| c.ends_with(OURS)) && h["args"][0].as_str() == Some("--claude") }
fn groups<'a>(v: &'a Value, event: &str) -> &'a [Value] { v["hooks"][event].as_array().map_or(&[], Vec::as_slice) }
fn has_hooks(v: &Value) -> bool { EVENTS.iter().all(|e| groups(v, e).iter().any(|g| g["hooks"].as_array().is_some_and(|h| h.iter().any(is_ours)))) }

fn add_hooks(v: &mut Value, program: &str) -> Option<()> {
    drop_hooks(v);
    if v.get("hooks").is_none() { v["hooks"] = Value::Object(Default::default()); }
    let all = v["hooks"].as_object_mut()?;
    for e in EVENTS {
        // In the background: nothing of Claude's work waits for us.
        let hook = object([("type", text("command")), ("command", text(program)), ("args", Value::Array(vec![text("--claude")])), ("async", Value::Bool(true)), ("timeout", 10.into())]);
        all.entry(e).or_insert_with(|| Value::Array(vec![])).as_array_mut()?.push(object([("hooks", Value::Array(vec![hook]))]));
    }
    Some(())
}
fn drop_hooks(v: &mut Value) {
    let Some(all) = v.get_mut("hooks").and_then(Value::as_object_mut) else { return };
    for e in EVENTS {
        let Some(groups) = all.get_mut(e).and_then(Value::as_array_mut) else { continue };
        for g in groups.iter_mut() { if let Some(h) = g["hooks"].as_array_mut() && h.iter().any(is_ours) { h.retain(|h| !is_ours(h)); if h.is_empty() { *g = Value::Null; } } }
        groups.retain(|g| !g.is_null());
        if groups.is_empty() { all.shift_remove(e); }
    }
    if all.is_empty() && let Some(o) = v.as_object_mut() { o.shift_remove("hooks"); }
}

#[cfg(test)]
mod tests {
    use super::*;
    const P: &str = "C:/Program Files/ZEIGARN/ZeiLand/ZeiLand.exe";
    fn state(t: &str) -> (bool, bool) { let v: Value = t.parse().unwrap(); (has_status(&v), has_hooks(&v)) }

    #[test]
    fn there_and_back() {
        let old = "{\n  \"model\": \"opus\",\n  \"hooks\": {\n    \"Stop\": [\n      {\n        \"hooks\": [\n          {\n            \"type\": \"command\",\n            \"command\": \"beep\"\n          }\n        ]\n      }\n    ]\n  },\n  \"statusLine\": {\n    \"type\": \"command\",\n    \"command\": \"a.sh | b\",\n    \"padding\": 0\n  },\n  \"env\": {\n    \"A\": \"1\"\n  }\n}\n";
        let on = change(old, P, Some(true), Some(true)).unwrap();
        assert_eq!(state(&on), (true, true));
        assert!(on.contains("--status-line --pass | (a.sh | b)") && on.contains("beep") && on.find("model") < on.find("hooks"), "{on}");
        assert_eq!(change(&on, P, Some(true), Some(true)).unwrap(), on, "twice is once");
        assert_eq!(change(&on, P, Some(false), Some(false)).unwrap(), old);
        // One without the other.
        let half = change(&on, P, None, Some(false)).unwrap();
        assert_eq!(state(&half), (true, false));
    }

    #[test]
    fn from_nothing() {
        let on = change("", P, Some(true), Some(true)).unwrap();
        assert_eq!(state(&on), (true, true));
        assert_eq!(change(&on, P, Some(false), Some(false)).unwrap(), "{}\n");
        for bad in ["{ // mine\n}", "[1]", "{\"hooks\": 3}"] { assert!(change(bad, P, Some(true), Some(true)).is_none(), "{bad}"); }
    }
}
