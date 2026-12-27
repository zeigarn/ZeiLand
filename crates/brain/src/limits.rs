// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! What is left of the limits of a plan: from the words of Claude Code and Codex, or from any file in our own form
//! {"name": "…", "at": 1700000000, "windows": [{"label": "…", "used": 40, "of": 100, "resets_at": …, "minutes": 300}]}.
use serde_json::{Value, json};

#[derive(Clone, Debug, PartialEq)]
pub struct Limit {
    /// Empty: known by its length.
    pub label: String,
    /// 0…1, and more for whoever went over it.
    pub used: f32,
    /// Unix seconds.
    pub resets: Option<i64>,
    pub minutes: Option<u32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Plan { pub name: String, pub limits: Vec<Limit>, /** When these numbers were true, in Unix seconds. */ pub at: i64 }

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pace { Lasts, /** Used up at this moment, if it goes on like this. */ Out(i64) }

impl Limit {
    pub fn left(&self, now: i64) -> f32 { if self.resets.is_some_and(|r| r <= now) { 1.0 } else { (1.0 - self.used).clamp(0.0, 1.0) } }

    /// Whether it lasts until it starts over. None while too little of it has gone by to say.
    pub fn pace(&self, at: i64, now: i64) -> Option<Pace> {
        let (end, long) = (self.resets.filter(|r| *r > now)?, self.minutes.filter(|m| *m > 0)? as i64 * 60);
        let gone = (at - (end - long)).clamp(0, long);
        if self.used >= 1.0 { return None; }
        if gone * 20 < long || self.used <= 0.0 { return (self.used < 0.05).then_some(Pace::Lasts); }
        let out = at + ((1.0 - self.used as f64) / (self.used as f64 / gone as f64)) as i64;
        Some(if out >= end { Pace::Lasts } else { Pace::Out(out.max(now)) })
    }
}

impl Plan {
    pub fn scarcest(&self, now: i64) -> Option<&Limit> { self.limits.iter().min_by(|a, b| a.left(now).total_cmp(&b.left(now))) }

    pub fn text(&self) -> String {
        let windows: Vec<Value> = self.limits.iter().map(|l| {
            let mut w = json!({"label": l.label, "used": (l.used as f64 * 1000.0).round() / 10.0});
            if let Some(r) = l.resets { w["resets_at"] = r.into(); }
            if let Some(m) = l.minutes { w["minutes"] = m.into(); }
            w
        }).collect();
        json!({"name": self.name, "at": self.at, "windows": windows}).to_string()
    }
}

fn number(v: &Value) -> Option<f64> { v.as_f64().or_else(|| v.as_str()?.trim().parse().ok()).filter(|n| n.is_finite()) }

/// Unix seconds, or a date like 2026-12-27T10:00:00Z.
fn moment(v: &Value) -> Option<i64> {
    // Some count in thousandths.
    if let Some(n) = number(v) { return Some(if n > 1e11 { n / 1000.0 } else { n } as i64); }
    date(v.as_str()?)
}
pub(crate) fn date(s: &str) -> Option<i64> {
    let s = s.trim();
    let n = |a: usize, b: usize| s.get(a..b)?.parse::<i64>().ok();
    let (y, m, d) = (n(0, 4)?, n(5, 7)?, n(8, 10)?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) { return None; }
    // Days since 1970, the years beginning in March.
    let (y, m) = if m <= 2 { (y - 1, m + 9) } else { (y, m - 3) };
    let days = 365 * y + y.div_euclid(4) - y.div_euclid(100) + y.div_euclid(400) + (153 * m + 2) / 5 + d - 1 - 719_468;
    let (h, min, sec) = (n(11, 13).unwrap_or(0), n(14, 16).unwrap_or(0), n(17, 19).unwrap_or(0));
    let rest = s.get(16..).unwrap_or("");
    let off = rest.rfind(['+', '-']).and_then(|i| { let t: String = rest[i + 1..].chars().filter(char::is_ascii_digit).collect(); let k = if rest.as_bytes()[i] == b'-' { -1 } else { 1 }; Some(k * (t.get(..2)?.parse::<i64>().ok()? * 3600 + t.get(2..4).and_then(|m| m.parse::<i64>().ok()).unwrap_or(0) * 60)) }).unwrap_or(0);
    Some(days * 86_400 + h * 3600 + min * 60 + sec - off)
}

/// Our own form. `at` counts when the file does not say how old it is.
pub fn of_any(text: &str, at: i64) -> Option<Plan> {
    let v: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    let limits: Vec<Limit> = v["windows"].as_array()?.iter().take(12).filter_map(|w| {
        let used = number(&w["used"])? / number(&w["of"]).filter(|o| *o > 0.0).unwrap_or(100.0);
        Some(Limit { label: w["label"].as_str().unwrap_or_default().chars().take(40).collect(), used: used.clamp(0.0, 10.0) as f32, resets: moment(&w["resets_at"]), minutes: number(&w["minutes"]).filter(|m| *m > 0.0).map(|m| m as u32) })
    }).collect();
    if limits.is_empty() { return None; }
    Some(Plan { name: v["name"].as_str().map(|n| n.chars().take(40).collect()).filter(|n: &String| !n.is_empty())?, limits, at: moment(&v["at"]).unwrap_or(at) })
}

/// What Claude Code hands to its status line. Only subscribers have limits in it, after the first answer.
pub fn of_claude(text: &str, now: i64) -> Option<Plan> {
    let v: Value = serde_json::from_str(text).ok()?;
    let r = &v["rate_limits"];
    let limits: Vec<Limit> = [("five_hour", "", Some(300)), ("seven_day", "", Some(10_080)), ("spend_limit", "$", None)].into_iter().filter_map(|(k, label, minutes)| {
        Some(Limit { label: label.into(), used: (number(&r[k]["used_percentage"])? / 100.0) as f32, resets: moment(&r[k]["resets_at"]), minutes })
    }).collect();
    (!limits.is_empty()).then(|| Plan { name: "Claude".into(), limits, at: now })
}

/// `free`: no model had to answer, so it cost nothing.
#[derive(Debug)]
pub struct Usage { pub plan: Option<Plan>, pub free: bool }

/// What Claude Code answers to /usage, one thing on each line. The week of a single model counts once it is used.
pub fn of_usage(text: &str, now: i64) -> Usage {
    let mut u = Usage { plan: None, free: true };
    for v in text.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()) {
        if v["type"] == "result" && ["num_turns", "total_cost_usd"].iter().any(|k| number(&v[*k]).is_some_and(|n| n > 0.0)) { u.free = false; }
        let limits: Vec<Limit> = v["usage_report"]["rate_limits"]["limits"].as_array().into_iter().flatten().take(12).filter_map(|l| {
            let used = (number(&l["percent"])? / 100.0).clamp(0.0, 10.0) as f32;
            let (label, minutes) = match l["kind"].as_str()? {
                "session" => (String::new(), 300),
                "weekly_all" => (String::new(), 10_080),
                "weekly_scoped" if used > 0.0 => (l["scope"]["model"]["display_name"].as_str()?.chars().take(40).collect(), 10_080),
                _ => return None,
            };
            Some(Limit { label, used, resets: moment(&l["resets_at"]), minutes: Some(minutes) })
        }).collect();
        if !limits.is_empty() { u.plan = Some(Plan { name: "Claude".into(), limits, at: now }); }
    }
    u
}

/// The last word about the limits in what Codex wrote down of a session. A cut first line does no harm.
pub fn of_codex(text: &str) -> Option<Plan> {
    text.lines().rev().filter(|l| l.contains("\"rate_limits\":{")).find_map(|l| {
        let v: Value = serde_json::from_str(l).ok()?;
        let at = date(v["timestamp"].as_str()?)?;
        let r = &v["payload"]["rate_limits"];
        let limits: Vec<Limit> = ["primary", "secondary"].iter().filter_map(|k| {
            let w = &r[*k];
            Some(Limit { label: String::new(), used: (number(&w["used_percent"])? / 100.0) as f32, resets: moment(&w["resets_at"]).or_else(|| Some(at + number(&w["resets_in_seconds"])? as i64)), minutes: number(&w["window_minutes"]).map(|m| m as u32) })
        }).collect();
        (!limits.is_empty()).then(|| Plan { name: "Codex".into(), limits, at })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_claude_answers() {
        let said = |cost: &str, fable: u32| format!("{{\"type\":\"system\"}}\nnot json\n{{\"type\":\"assistant\",\"usage_report\":{{\"rate_limits\":{{\"limits\":[{{\"kind\":\"session\",\"percent\":7,\"resets_at\":\"2026-12-27T17:40:00+00:00\"}},{{\"kind\":\"weekly_all\",\"percent\":90,\"resets_at\":null}},{{\"kind\":\"weekly_scoped\",\"percent\":{fable},\"scope\":{{\"model\":{{\"display_name\":\"Fable\"}}}}}},{{\"kind\":\"new\",\"percent\":1}}]}}}}}}\n{{\"type\":\"result\",{cost}}}\n");
        let u = of_usage(&said("\"num_turns\":0,\"total_cost_usd\":0", 0), 5);
        let p = u.plan.unwrap();
        assert!(u.free && p.at == 5 && p.name == "Claude");
        assert_eq!(p.limits.iter().map(|l| (l.used, l.resets, l.minutes)).collect::<Vec<_>>(), [(0.07, Some(1_798_393_200), Some(300)), (0.9, None, Some(10_080))]);
        assert_eq!(of_any(&p.text(), 0).unwrap(), p);
        assert_eq!(of_usage(&said("\"num_turns\":0", 3), 5).plan.unwrap().limits[2].label, "Fable");
        // It went to a model instead.
        let u = of_usage("{\"type\":\"result\",\"num_turns\":1,\"total_cost_usd\":0.06,\"result\":\"…\"}", 5);
        assert!(!u.free && u.plan.is_none());
        assert!(of_usage("", 5).free);
    }

    #[test]
    fn moments() {
        assert_eq!(date("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(date("2026-12-27T01:40:00.123Z"), Some(1_798_335_600));
        assert_eq!(date("2026-12-27T04:40:00+03:00"), Some(1_798_335_600));
        assert_eq!(date("2024-02-29"), Some(1_709_164_800));
        assert_eq!((date("nonsense"), date("2024-13-01")), (None, None));
    }

    #[test]
    fn claude_and_codex() {
        let c = of_claude(r#"{"model":{"display_name":"Opus"},"rate_limits":{"five_hour":{"used_percentage":23.5,"resets_at":1738425600},"seven_day":{"used_percentage":41.2,"resets_at":1738857600}}}"#, 1_738_420_000).unwrap();
        assert_eq!((c.name.as_str(), c.limits.len(), c.limits[0].minutes, c.limits[1].resets), ("Claude", 2, Some(300), Some(1_738_857_600)));
        assert!((c.scarcest(1_738_420_000).unwrap().left(1_738_420_000) - 0.588).abs() < 1e-4);
        assert!(of_claude(r#"{"model":{}}"#, 0).is_none() && of_claude("", 0).is_none());
        let line = |t: &str, a: f32| format!(r#"{{"timestamp":"{t}","type":"event_msg","payload":{{"type":"token_count","rate_limits":{{"limit_id":"codex","primary":{{"used_percent":{a},"window_minutes":300,"resets_at":1798330360}},"secondary":null}}}}}}"#);
        let text = format!("t_count\",\"rate_limits\":{{\"x\n{}\n{}\n{{\"type\":\"other\"}}\n", line("2026-12-26T22:00:00Z", 3.0), line("2026-12-26T22:10:00Z", 8.0));
        let x = of_codex(&text).unwrap();
        assert_eq!((x.limits.len(), x.limits[0].used, x.at), (1, 0.08, 1_798_323_000));
        // Written again and read back it is the same.
        assert_eq!(of_any(&c.text(), 0).unwrap(), Plan { limits: c.limits.iter().map(|l| Limit { used: (l.used * 1000.0).round() / 1000.0, ..l.clone() }).collect(), ..c });
    }

    #[test]
    fn any_file() {
        let p = of_any(r#"{"name":"Mine","windows":[{"label":"Month","used":30,"of":120,"resets_at":"2026-12-31"},{"used":5}]}"#, 77).unwrap();
        assert_eq!((p.limits[0].used, p.limits[1].used, p.at), (0.25, 0.05, 77));
        for bad in ["", "[]", "{}", r#"{"name":"x","windows":[]}"#, r#"{"windows":[{"used":1}]}"#, r#"{"name":"x","windows":[{"used":"a"}]}"#] { assert!(of_any(bad, 0).is_none(), "{bad}"); }
    }

    #[test]
    fn whether_it_lasts() {
        let l = |used: f32| Limit { label: String::new(), used, resets: Some(100_000), minutes: Some(600) };
        // Ten hours from 64000 on; now is half of it.
        assert_eq!(l(0.4).pace(82_000, 82_000), Some(Pace::Lasts));
        assert!(matches!(l(0.8).pace(82_000, 82_000), Some(Pace::Out(t)) if (t - 86_500).abs() < 5));
        assert_eq!((l(0.3).pace(64_100, 64_100), l(0.01).pace(64_100, 64_100), l(1.0).pace(82_000, 82_000)), (None, Some(Pace::Lasts), None));
        // Over: it is full again.
        assert_eq!((l(0.9).left(100_001), l(0.9).pace(82_000, 100_001)), (1.0, None));
    }
}
