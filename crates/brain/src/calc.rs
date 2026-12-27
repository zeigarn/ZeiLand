// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Sums typed into the search field: "12x3", "15% of 200", "200'ün %15'i", "kök 2", "5 mil kaç km". Stays silent for
//! everything that only looks like one: names, dates, telephone and version numbers.

use crate::lex::{Token, cut};
use crate::money;
use crate::units::{self, Unit};
pub use crate::money::{Exchange, Rates, exchange};
use std::f64::consts;

#[derive(Clone, PartialEq, Debug)]
pub struct Answer {
    /// For reading: decimal comma in Turkish, thin spaces between the thousands, with its unit.
    pub text: String,
    /// For copying: no spaces and no unit, the decimal sign of the language.
    pub plain: String,
    pub value: f64,
    /// What was understood, where that is not plain from the question.
    pub note: Option<String>,
}

/// None if the text is not a sum or has no answer.
pub fn calculate(text: &str, turkish: bool) -> Option<Answer> {
    if text.len() > 200 { return None; }
    let mut t = cut(text);
    trimmed(&mut t);
    if t.len() < 2 && !t.first()?.any(&["pi", "π"]) { return None; }
    if let Some(a) = convert(&t, turkish) { return Some(a); }
    if let Some((part, whole)) = share(&t, turkish) {
        let n = part.div(&whole)?.mul(&Num::whole(100));
        return Some(percent(&n, turkish)).filter(|a| a.value.is_finite());
    }
    if looks_like_something_else(&t) { return None; }
    if let Some(n) = hex(&t) { let (text, plain) = show(&Num::exact(n, 0), turkish)?; return Some(Answer { text, plain, value: n as f64, note: None }); }
    let money = money::without_money(&t);
    let (n, work, angle) = evaluate(money.as_ref().map_or(&t, |m| &m.0), turkish)?;
    if work == 0 { return None; }
    if let Some((_, code)) = money && !n.pct {
        let (text, plain) = tidy(n.v, 2, n.v.fract() != 0.0, turkish);
        return Some(Answer { text: format!("{text} {}", money::sign(code, turkish)), plain, value: n.v, note: None });
    }
    if n.pct { return Some(percent(&n.mul(&Num::whole(100)), turkish)); }
    let (text, plain) = show(&n, turkish)?;
    let note = angle.map(|rad| match (rad, turkish) { (true, true) => "radyan", (true, false) => "radians", (false, true) => "derece", (false, false) => "degrees" }.into());
    Some(Answer { text, plain, value: n.v, note })
}

/// Takes away what people write around a question: "what is", "kaç eder", "=", "?".
pub(crate) fn trimmed(t: &mut Vec<Token>) {
    while t.last().is_some_and(|k| k.any(&["?", "=", "eder", "yapar", "nedir", "kac", "cevir", "donustur", "hesapla", "var", "olarak", "cinsinden", "ne", "kadar", "kacdir", "kactir", "please"])) { t.pop(); }
    let lead = |t: &[Token]| {
        let is = |i: usize, s: &str| t.get(i).is_some_and(|k| k.is(s));
        if is(0, "=") || is(0, "hesapla") || is(0, "calculate") || is(0, "calc") || is(0, "convert") || is(0, "whats") { 1 }
        else if is(0, "what") && is(1, "is") { 2 }
        else if is(0, "what") && is(1, "'") && is(2, "s") || is(0, "how") && is(1, "much") && is(2, "is") { 3 } else { 0 }
    };
    loop { let n = lead(t); if n == 0 { break; } t.drain(..n); }
    if let Some(f) = t.first_mut() { f.glued = false; }
}

// ---- numbers ----

/// A number, with its exact decimal value as long as that fits: 0.1 + 0.2 is 0.3 and 20! has all its digits.
#[derive(Clone, Copy, Debug)]
struct Num { v: f64, d: Option<(i128, u32)>, pct: bool, pi: bool, rad: bool }

fn ten(n: u32) -> Option<i128> { 10i128.checked_pow(n) }

impl Num {
    fn float(v: f64) -> Num { Num { v, d: None, pct: false, pi: false, rad: false } }
    fn whole(n: i128) -> Num { Num::exact(n, 0) }
    /// `m / 10^e`
    fn exact(mut m: i128, mut e: u32) -> Num {
        while e > 0 && m % 10 == 0 { m /= 10; e -= 1; }
        // Through the text, because that rounds once and not twice.
        let v = if e == 0 { m as f64 } else { format!("{m}e-{e}").parse().unwrap_or(f64::NAN) };
        // The smallest whole number has no positive twin; without it here, turning a sign can never overflow.
        Num { d: (e <= 30 && m != i128::MIN).then_some((m, e)), ..Num::float(v) }
    }
    fn pi(self, o: &Num) -> Num { Num { pi: self.pi || o.pi, ..self } }
    fn neg(&self) -> Num { Num { v: -self.v, d: self.d.map(|(m, e)| (-m, e)), ..*self } }
    fn add(&self, o: &Num) -> Num {
        let exact = || { let ((a, x), (b, y)) = (self.d?, o.d?); let e = x.max(y); Some(Num::exact(a.checked_mul(ten(e - x)?)?.checked_add(b.checked_mul(ten(e - y)?)?)?, e)) };
        Num { pct: self.pct && o.pct, ..exact().unwrap_or_else(|| Num::float(self.v + o.v)) }.pi(self).pi(o)
    }
    fn mul(&self, o: &Num) -> Num {
        let exact = || { let ((a, x), (b, y)) = (self.d?, o.d?); Some(Num::exact(a.checked_mul(b)?, x + y)) };
        exact().unwrap_or_else(|| Num::float(self.v * o.v)).pi(self).pi(o)
    }
    fn div(&self, o: &Num) -> Option<Num> {
        if o.v == 0.0 { return None; }
        let exact = || {
            let ((a, x), (b, y)) = (self.d?, o.d?);
            // a/10^x : b/10^y; more zeros are given to `a` until it can be divided, or not at all.
            (0..=18).find_map(|k| { let n = a.checked_mul(ten(y + k)?)?; (n % b == 0).then(|| Num::exact(n / b, x + k)) })
        };
        Some(exact().unwrap_or_else(|| Num::float(self.v / o.v)).pi(self).pi(o))
    }
    fn pow(&self, o: &Num) -> Option<Num> {
        if let Some((n, 0)) = o.d && (0..=400).contains(&n) {
            let mut out = Num::whole(1);
            for _ in 0..n { out = out.mul(self); if out.d.is_none() { return Some(Num::float(self.v.powi(n as i32))); } }
            return Some(out);
        }
        if let Some((n, 0)) = o.d && (-400..0).contains(&n) { return Num::whole(1).div(&self.pow(&o.neg())?); }
        Some(Num::float(self.v.powf(o.v))).filter(|n| n.v.is_finite())
    }
}

/// Digits with their decimal and thousands signs. "1.500" is fifteen hundred in Turkish and one and a half in English;
/// "1,5" and "1.5" are one and a half in both. `spaced` lets "1 000 000" be one number.
fn literal(t: &[Token], i: usize, turkish: bool, spaced: bool) -> Option<(usize, Num)> {
    let glued = |j: usize| t.get(j).is_some_and(|k| k.glued);
    let digits = |j: usize| t.get(j).is_some_and(Token::digits);
    let (mut groups, mut signs, mut j): (Vec<&str>, Vec<&str>, usize) = (vec![], vec![], i);
    if digits(j) { groups.push(t[j].raw); j += 1; }
    else if t.get(j)?.is(".") && digits(j + 1) && glued(j + 1) { groups.push("0"); }
    else { return None; }
    loop {
        if t.get(j).is_some_and(|k| k.any(&[".", ","])) && (glued(j) || j == i) && digits(j + 1) && glued(j + 1) { signs.push(&t[j].text); groups.push(t[j + 1].raw); j += 2; }
        else if spaced && digits(j) && !glued(j) && t[j].raw.len() == 3 && t[j].start - t[j - 1].end <= 3 && groups[0].len() <= 3 && signs.iter().all(|s| *s == " ") { signs.push(" "); groups.push(t[j].raw); j += 1; }
        else { break; }
    }
    if groups[0].len() > 1 && groups[0].starts_with('0') { return None; }
    let last = signs.last().copied().unwrap_or(" ");
    let same = signs.iter().filter(|s| **s == last).count();
    let alone = same == 1 && groups.len() == 2 && groups[1].len() == 3 && groups[0].len() <= 3 && groups[0] != "0";
    // The last sign is the decimal one if it is the only one of its kind, unless it stands where thousands are cut.
    let decimal = last != " " && same == 1 && !(alone && last == if turkish { "." } else { "," });
    let whole = groups.len() - decimal as usize;
    let grouped = whole > 1;
    if grouped && (groups[0].len() > 3 || groups[1..whole].iter().any(|g| g.len() != 3) || signs[..whole - 1].iter().any(|s| *s != signs[0]) || decimal && signs[0] == last) { return None; }
    let text = groups.concat();
    if text.len() > 32 { return None; }
    let mut n = Num::exact(text.parse().ok()?, if decimal { groups[whole].len() as u32 } else { 0 });
    // "1e5", "2.5e-3"
    if t.get(j).is_some_and(|k| k.glued && k.is("e")) && glued(j + 1) {
        let sign = t[j + 1].any(&["-", "+"]) as usize;
        if digits(j + 1 + sign) && glued(j + 1 + sign) && !(glued(j + 2 + sign) && t[j + 2 + sign].word()) {
            let e = t[j + 1 + sign].small()?;
            if e > 300 { return None; }
            let k = if e <= 30 { Num::whole(ten(e)?) } else { Num::float(10f64.powi(e as i32)) };
            n = if t[j + 1].is("-") { n.div(&k)? } else { n.mul(&k) };
            j += 2 + sign;
        }
    }
    Some((j, n))
}

fn scale(t: Option<&Token>) -> Option<i128> {
    Some(match t?.text.as_str() { "bin" | "thousand" => 1000, "milyon" | "million" => 1_000_000, "milyar" | "billion" => 1_000_000_000, "trilyon" | "trillion" => 1_000_000_000_000, "k" if t?.glued && t?.raw == "k" => 1000, _ => return None })
}

/// A literal with "bin", "milyon", "million": "2 milyon 500 bin".
fn scaled(t: &[Token], i: usize, turkish: bool) -> Option<(usize, Num)> {
    let (mut j, mut n) = literal(t, i, turkish, true)?;
    let Some(mut size) = scale(t.get(j)) else { return Some((j, n)) };
    n = n.mul(&Num::whole(size));
    j += 1;
    while let Some((e, more)) = literal(t, j, turkish, true) {
        let next = scale(t.get(e)).unwrap_or(1);
        if next >= size || more.v * next as f64 >= size as f64 { break; }
        n = n.add(&more.mul(&Num::whole(next)));
        size = next;
        j = e + (next > 1) as usize;
        if next == 1 { break; }
    }
    Some((j, n))
}

pub(crate) fn number(t: &[Token], i: usize, turkish: bool) -> Option<(usize, f64)> { scaled(t, i, turkish).map(|(j, n)| (j, n.v)) }

/// "0xff", "0b1010"
fn hex(t: &[Token]) -> Option<i128> {
    if t[0].raw != "0" || t[1..].iter().any(|k| !k.glued) { return None; }
    let all: String = t[1..].iter().map(|k| k.raw).collect::<String>().to_ascii_lowercase();
    let (base, digits) = if let Some(d) = all.strip_prefix('x') { (16, d) } else { (2, all.strip_prefix('b')?) };
    if digits.len() > 80 { return None; }
    i128::from_str_radix(digits, base).ok().filter(|_| !digits.starts_with(['+', '-']))
}

// ---- writing ----

const THIN: char = '\u{202f}';

/// A plain decimal text ("-12345.67") the way the language writes it: for reading and for copying.
fn dress(s: &str, turkish: bool) -> (String, String) {
    let (minus, s) = s.strip_prefix('-').map_or(("", s), |r| ("-", r));
    let (whole, fraction) = s.split_once('.').map_or((s, ""), |(a, b)| (a, b));
    let point = if fraction.is_empty() { "" } else if turkish { "," } else { "." };
    let minus = if s.bytes().all(|b| matches!(b, b'0' | b'.')) { "" } else { minus };
    let mut grouped = String::new();
    // Four digits read well without a gap, and may be a year.
    for (i, c) in whole.chars().enumerate() { if i > 0 && whole.len() > 4 && (whole.len() - i).is_multiple_of(3) { grouped.push(THIN); } grouped.push(c); }
    (format!("{minus}{grouped}{point}{fraction}"), format!("{minus}{whole}{point}{fraction}"))
}

fn scientific(v: f64, turkish: bool) -> (String, String) {
    let s = format!("{v:.10e}");
    let (m, e) = s.split_once('e').unwrap_or((&s, "0"));
    let (text, plain) = dress(cut_zeros(m), turkish);
    let raised: String = e.chars().map(|c| match c { '-' => '⁻', '1' => '¹', '2' => '²', '3' => '³', c => char::from_u32('⁰' as u32 + c as u32 - '0' as u32).unwrap_or(c) }).collect();
    (format!("{text} × 10{raised}"), format!("{plain}e{e}"))
}

fn cut_zeros(s: &str) -> &str { if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.') } else { s } }

/// With at most `places` decimals, or exactly so many if `fixed`.
pub(crate) fn tidy(v: f64, places: usize, fixed: bool, turkish: bool) -> (String, String) {
    if v.abs() >= 1e15 { return scientific(v, turkish); }
    let s = format!("{v:.places$}");
    dress(if fixed { &s } else { cut_zeros(&s) }, turkish)
}

/// Twelve digits, which hides that computers count in twos, or all of them where the value is exact.
fn show(n: &Num, turkish: bool) -> Option<(String, String)> {
    if !n.v.is_finite() || n.v.abs() > 1e300 { return None; }
    if let Some((m, e)) = n.d && e <= 12 && m.unsigned_abs() < 10u128.pow(21) {
        let s = format!("{:0>width$}", m.unsigned_abs(), width = e as usize + 1);
        let (a, b) = s.split_at(s.len() - e as usize);
        return Some(dress(format!("{}{a}.{b}", if m < 0 { "-" } else { "" }).trim_end_matches('.'), turkish));
    }
    if n.v == 0.0 { return Some(("0".into(), "0".into())); }
    let e = n.v.abs().log10().floor() as i32;
    if !(-6..15).contains(&e) { return Some(scientific(n.v, turkish)); }
    Some(tidy(n.v, (11 - e).max(0) as usize, false, turkish))
}

fn percent(n: &Num, turkish: bool) -> Answer {
    let (text, plain) = show(n, turkish).unwrap_or_default();
    let v = n.v / 100.0;
    Answer { text: if turkish { if n.v < 0.0 { format!("-%{}", text.trim_start_matches('-')) } else { format!("%{text}") } } else { format!("{text}%") }, plain, value: v, note: None }
}

// ---- reading ----

#[derive(Clone, Copy, PartialEq, Debug)]
enum F { Sqrt, Cbrt, Sin, Cos, Tan, Asin, Acos, Atan, Log, Log2, Ln, Exp, Abs, Round, Floor, Ceil, Square, Cube }

#[derive(Clone, Copy, Debug)]
enum T { Num(Num), Op(char), Open, Close, Pct, PrePct, Bang, Of, Whose, Off(f64), Func(F), Post(F), Const(f64), Deg, Rad }

impl T {
    fn is_value_end(&self) -> bool { matches!(self, T::Num(_) | T::Close | T::Const(_) | T::Pct | T::Bang | T::Post(_) | T::Deg | T::Rad) }
}

/// Words and signs into parts of a sum. One word it does not know makes the whole line something else.
fn parts(t: &[Token], turkish: bool) -> Option<Vec<T>> {
    let mut out: Vec<T> = Vec::new();
    let mut i = 0;
    while i < t.len() {
        let k = &t[i];
        let ended = out.last().is_some_and(T::is_value_end);
        let says = |words: &[&str]| words.iter().enumerate().all(|(n, w)| t.get(i + n).is_some_and(|k| k.is(w)));
        let value_next = |j: usize| t.get(j).is_some_and(|k| k.digits() || k.any(&["(", "["]) || k.is(".") && t.get(j + 1).is_some_and(|d| d.glued && d.digits()));
        if k.digits() || (k.is(".") && !ended) {
            if i > 0 && k.glued && t[i - 1].word() && !t[i - 1].any(&["x", "e", "log", "pi", "kok", "sqrt", "mod"]) { return None; }
            let (e, n) = scaled(t, i, turkish)?;
            out.push(T::Num(n));
            i = ending(t, e, &mut out);
            continue;
        }
        // "%15 i", "%20 kdv": words that say nothing new behind a percentage.
        let share = matches!(out[..], [.., T::PrePct, T::Num(_)] | [.., T::Pct]);
        if share && k.any(&["i", "u", "si", "su", "kdv", "vat", "tax", "tip", "bahsis"]) { i += 1; continue; }
        let mut used = 1;
        let item = match k.text.as_str() {
            "+" | "arti" | "plus" => T::Op('+'),
            "-" | "eksi" | "minus" => T::Op('-'),
            "*" if t.get(i + 1).is_some_and(|n| n.is("*") && n.glued) => { used = 2; T::Op('^') }
            "*" | "×" | "·" | "∙" | "⋅" | "x" | "carpi" | "kere" | "kez" | "defa" | "times" => T::Op('*'),
            "multiplied" if says(&["multiplied", "by"]) => { used = 2; T::Op('*') }
            "/" | "÷" | "∕" | "bolu" => T::Op('/'),
            "divided" if says(&["divided", "by"]) => { used = 2; T::Op('/') }
            "^" | "uzeri" | "ussu" => T::Op('^'),
            "to" if says(&["to", "the", "power", "of"]) => { used = 4; T::Op('^') }
            "to" if says(&["to", "the", "power"]) => { used = 3; T::Op('^') }
            "mod" => T::Op('m'),
            "(" | "[" => T::Open, ")" | "]" => T::Close,
            "!" | "faktoriyel" | "factorial" if ended => T::Bang,
            "%" => {
                let next = value_next(i + 1);
                let near = next && t[i + 1].glued;
                if !ended { if !next { return None; } T::PrePct } else if !next || k.glued && !near { T::Pct } else if !k.glued && near { T::PrePct } else { T::Op('m') }
            }
            "yuzde" => T::PrePct, "percent" | "pct" => T::Pct,
            "of" if !out.is_empty() => T::Of,
            "in" | "un" | "nin" | "nun" if ended => T::Whose,
            "off" | "indirim" | "indirimli" | "iskonto" | "discount" => T::Off(-1.0),
            "zam" | "zamli" | "artis" | "increase" | "markup" => T::Off(1.0),
            "pi" | "π" => T::Const(consts::PI),
            "e" if ended && k.glued || matches!(out.last(), Some(T::Op(_) | T::Func(_) | T::Open)) || t.get(i + 1).is_some_and(|n| n.any(&["^", "*"])) => T::Const(consts::E),
            "sqrt" | "kok" | "karekok" | "√" => T::Func(F::Sqrt),
            "square" if says(&["square", "root", "of"]) => { used = 3; T::Func(F::Sqrt) }
            "square" if says(&["square", "root"]) => { used = 2; T::Func(F::Sqrt) }
            "cube" if says(&["cube", "root", "of"]) => { used = 3; T::Func(F::Cbrt) }
            "cube" if says(&["cube", "root"]) => { used = 2; T::Func(F::Cbrt) }
            "kare" if says(&["kare", "kok"]) => { used = 2; T::Func(F::Sqrt) }
            "cbrt" | "kupkok" => T::Func(F::Cbrt),
            "sin" | "sinus" => T::Func(F::Sin), "cos" | "kosinus" => T::Func(F::Cos), "tan" | "tanjant" => T::Func(F::Tan),
            "asin" | "arcsin" => T::Func(F::Asin), "acos" | "arccos" => T::Func(F::Acos), "atan" | "arctan" => T::Func(F::Atan),
            "log" if t.get(i + 1).is_some_and(|d| d.glued && d.any(&["2", "10"])) && value_next(i + 2) => { used = 2; T::Func(if t[i + 1].is("2") { F::Log2 } else { F::Log }) }
            "log" => T::Func(F::Log), "ln" => T::Func(F::Ln), "exp" => T::Func(F::Exp), "abs" | "mutlak" => T::Func(F::Abs),
            "round" | "yuvarla" => T::Func(F::Round), "floor" => T::Func(F::Floor), "ceil" => T::Func(F::Ceil),
            "²" | "squared" | "kare" | "karesi" if ended || matches!(out.last(), Some(T::Whose)) => T::Post(F::Square),
            "³" | "cubed" | "kup" | "kupu" if ended || matches!(out.last(), Some(T::Whose)) => T::Post(F::Cube),
            "karekoku" | "koku" if matches!(out.last(), Some(T::Whose)) => T::Post(F::Sqrt),
            "kupkoku" if matches!(out.last(), Some(T::Whose)) => T::Post(F::Cbrt),
            "yarisi" if matches!(out.last(), Some(T::Whose)) => T::Num(Num { pct: true, ..Num::exact(5, 1) }),
            "ceyregi" if matches!(out.last(), Some(T::Whose)) => T::Num(Num { pct: true, ..Num::exact(25, 2) }),
            "half" if says(&["half", "of"]) => T::Num(Num { pct: true, ..Num::exact(5, 1) }),
            "quarter" if says(&["quarter", "of"]) => T::Num(Num { pct: true, ..Num::exact(25, 2) }),
            "°" | "derece" | "deg" | "degree" | "degrees" if ended => T::Deg,
            "rad" | "radyan" | "radian" | "radians" if ended => T::Rad,
            _ => return None,
        };
        // "x" in a name: "2x" of something glued behind it, "3xyz" never gets here.
        out.push(item);
        i += used;
        if matches!(item, T::Pct | T::Close | T::Const(_)) { i = ending(t, i, &mut out); }
    }
    Some(out)
}

/// The Turkish ending of a number: "200'ün" asks for a part of it, "15'i" says nothing. Returns where the next word begins.
fn ending(t: &[Token], i: usize, out: &mut Vec<T>) -> usize {
    let at = i + t.get(i).is_some_and(|k| k.is("'") && k.glued) as usize;
    let Some(w) = t.get(at).filter(|k| k.word() && k.glued) else { return i };
    if w.any(&["in", "un", "nin", "nun"]) { out.push(T::Whose); return at + 1; }
    if w.any(&["i", "u", "si", "su", "yi", "yu"]) { return at + 1; }
    i
}

/// The value, how many things were done to get it, and whether an angle was read as radians (true) or degrees.
fn evaluate(t: &[Token], turkish: bool) -> Option<(Num, u32, Option<bool>)> {
    if t.len() > 150 { return None; }
    let list = parts(t, turkish)?;
    let lone = matches!(list[..], [T::Const(_)]);
    let mut p = Parser { t: list, i: 0, depth: 0, work: lone as u32, angle: None };
    let n = p.sum()?;
    (p.i == p.t.len() && n.v.is_finite() && n.v.abs() < 1e300).then_some((n, p.work, p.angle))
}

struct Parser { t: Vec<T>, i: usize, depth: u32, work: u32, angle: Option<bool> }

impl Parser {
    fn peek(&self) -> Option<T> { self.t.get(self.i).copied() }

    fn sum(&mut self) -> Option<Num> {
        self.depth += 1;
        if self.depth > 40 { return None; }
        let mut a = self.product()?;
        while let Some(T::Op(op @ ('+' | '-'))) = self.peek() {
            self.i += 1;
            self.work += 1;
            let b = self.product()?;
            let b = if op == '-' { b.neg() } else { b };
            // "200 + 15%" means fifteen percent of the 200.
            a = if b.pct && !a.pct { a.mul(&Num { pct: false, ..Num::whole(1).add(&Num { pct: false, ..b }) }) } else { a.add(&b) };
        }
        self.depth -= 1;
        Some(a)
    }

    fn product(&mut self) -> Option<Num> {
        let mut a = self.signed()?;
        loop {
            match self.peek() {
                Some(T::Op(op @ ('*' | '/' | 'm'))) => {
                    self.i += 1;
                    self.work += 1;
                    let b = self.signed()?;
                    a = match op {
                        '*' => a.mul(&b), '/' => a.div(&b)?,
                        _ => { if b.v == 0.0 { return None; } match (a.d, b.d) { (Some((x, 0)), Some((y, 0))) => Num::whole(x.rem_euclid(y)), _ => Num::float(a.v.rem_euclid(b.v)) } }
                    };
                }
                // "15% of 200", "15% 200"
                Some(T::Of) if a.pct => { self.i += 1; self.work += 1; a = a.mul(&self.signed()?); }
                Some(T::Num(_)) if a.pct => { self.work += 1; a = a.mul(&self.signed()?); }
                // "20% off 1500", "%20 indirimli 1500"
                Some(T::Off(way)) if a.pct => {
                    self.i += 1;
                    self.work += 1;
                    if matches!(self.peek(), Some(T::Of)) { self.i += 1; }
                    a = self.signed()?.mul(&share_kept(&a, way));
                }
                // "200'ün %15'i", "5'in karesi"
                Some(T::Whose) => {
                    self.i += 1;
                    self.work += 1;
                    if let Some(T::Post(f)) = self.peek() { self.i += 1; a = self.apply(f, a)?; continue; }
                    let b = self.signed()?;
                    if !b.pct { return None; }
                    a = a.mul(&b);
                }
                // "1500 %20 indirim", "200 %15"
                Some(T::PrePct) => {
                    self.work += 1;
                    let b = self.signed()?;
                    if let Some(T::Off(way)) = self.peek() { self.i += 1; a = a.mul(&share_kept(&b, way)); } else { a = a.mul(&b); }
                }
                Some(T::Num(b)) if matches!(self.t.get(self.i + 1), Some(T::Pct)) && matches!(self.t.get(self.i + 2), Some(T::Off(_))) => {
                    let Some(T::Off(way)) = self.t.get(self.i + 2).copied() else { return None };
                    self.i += 3;
                    self.work += 1;
                    a = a.mul(&share_kept(&b.div(&Num::whole(100))?, way));
                }
                // "2(3+4)", "2pi", "3 sqrt 4"
                Some(T::Open | T::Const(_) | T::Func(_)) => { self.work += 1; a = a.mul(&self.power()?); }
                _ => return Some(a),
            }
        }
    }

    fn signed(&mut self) -> Option<Num> {
        let mut minus = false;
        // A chain of signs is read, not walked down, so it cannot use up the stack.
        while let Some(T::Op(op @ ('+' | '-'))) = self.peek() { minus ^= op == '-'; self.i += 1; }
        let n = self.power()?;
        Some(if minus { n.neg() } else { n })
    }

    fn power(&mut self) -> Option<Num> {
        let a = self.postfix()?;
        if !matches!(self.peek(), Some(T::Op('^'))) { return Some(a); }
        self.i += 1;
        self.work += 1;
        self.depth += 1;
        if self.depth > 40 { return None; }
        let b = self.signed()?;
        self.depth -= 1;
        a.pow(&b)
    }

    fn postfix(&mut self) -> Option<Num> {
        let mut a = self.atom()?;
        loop {
            match self.peek() {
                Some(T::Pct) if !a.pct => a = Num { pct: true, ..a.div(&Num::whole(100))? },
                Some(T::Bang) => {
                    let (n, 0) = a.d? else { return None };
                    if !(0..=170).contains(&n) { return None; }
                    a = (2..=n).fold(Num::whole(1), |p, k| p.mul(&Num::whole(k)));
                    self.work += 1;
                }
                Some(T::Post(f)) => { a = self.apply(f, a)?; self.work += 1; }
                Some(T::Deg) => {}
                Some(T::Rad) => a.rad = true,
                _ => return Some(a),
            }
            self.i += 1;
        }
    }

    fn atom(&mut self) -> Option<Num> {
        let t = self.peek()?;
        self.i += 1;
        match t {
            T::Num(n) => Some(n),
            T::Const(v) => Some(Num { pi: v == consts::PI, ..Num::float(v) }),
            T::Open => {
                let n = self.sum()?;
                let closed = matches!(self.peek(), Some(T::Close));
                // The last bracket may still be on its way.
                if !closed && self.i < self.t.len() { return None; }
                self.i += closed as usize;
                Some(n)
            }
            T::PrePct => {
                self.depth += 1;
                if self.depth > 40 { return None; }
                let n = self.postfix()?;
                self.depth -= 1;
                if n.pct { return None; }
                Some(Num { pct: true, ..n.div(&Num::whole(100))? })
            }
            T::Func(f) => {
                self.depth += 1;
                if self.depth > 40 { return None; }
                let mut n = self.signed()?;
                // "sin 2pi" is the sine of the two together.
                while let Some(T::Const(v)) = self.peek() { self.i += 1; n = n.mul(&Num { pi: v == consts::PI, ..Num::float(v) }); }
                self.depth -= 1;
                self.work += 1;
                self.apply(f, n)
            }
            _ => None,
        }
    }

    fn apply(&mut self, f: F, n: Num) -> Option<Num> {
        let v = n.v;
        // Without a word about it, "sin 30" is in degrees and "sin(pi/6)" in radians.
        let rad = n.rad || n.pi;
        let turn = if rad { v } else { v.to_radians() };
        // Sines of round angles are round; the last digit of the computer is not.
        let clean = |v: f64| Num::float((v * 1e15).round() / 1e15);
        let out = match f {
            F::Square => n.mul(&n), F::Cube => n.mul(&n).mul(&n),
            F::Sqrt | F::Cbrt => {
                let r = if f == F::Sqrt { v.sqrt() } else { v.cbrt() };
                let whole = Num::whole(r.round() as i128);
                let back = if f == F::Sqrt { whole.mul(&whole) } else { whole.mul(&whole).mul(&whole) };
                if r.abs() < 1e12 && back.v == v { whole } else { Num::float(r) }
            }
            F::Sin | F::Cos | F::Tan => {
                self.angle = Some(rad);
                if f == F::Tan { if turn.cos().abs() < 1e-15 { return None; } clean(turn.tan()) } else { clean(if f == F::Sin { turn.sin() } else { turn.cos() }) }
            }
            F::Asin | F::Acos | F::Atan => { self.angle = Some(false); clean(match f { F::Asin => v.asin(), F::Acos => v.acos(), _ => v.atan() }.to_degrees()) }
            F::Log => Num::float(v.log10()), F::Log2 => Num::float(v.log2()), F::Ln => Num::float(v.ln()), F::Exp => Num::float(v.exp()),
            F::Abs => if v < 0.0 { n.neg() } else { n },
            F::Round | F::Floor | F::Ceil => { let r = match f { F::Round => v.round(), F::Floor => v.floor(), _ => v.ceil() }; if r.abs() < 1e15 { Num::whole(r as i128) } else { n } }
        };
        out.v.is_finite().then_some(Num { pct: false, rad: false, ..out })
    }
}

/// What is left of one after a discount, or what it grows to: 20% off keeps 0.8.
fn share_kept(p: &Num, way: f64) -> Num { let p = Num { pct: false, ..*p }; Num::whole(1).add(&if way < 0.0 { p.neg() } else { p }) }

/// "30 200'ün yüzde kaçı", "30 is what percent of 200", "what % of 200 is 30": the part and the whole.
fn share(t: &[Token], turkish: bool) -> Option<(Num, Num)> {
    let word = |i: usize, list: &[&str]| t.get(i).is_some_and(|k| k.any(list));
    let sign = |i: usize| word(i, &["percent", "percentage", "%"]);
    if t.last()?.any(&["kaci", "kacidir"]) {
        let n = t.len();
        if !word(n - 2, &["yuzde", "%"]) { return None; }
        let (i, a) = literal(t, 0, turkish, false)?;
        let i = i + word(i, &[",", "sayisi"]) as usize;
        let (i, b) = literal(t, i, turkish, true)?;
        let mut whose = vec![];
        let e = ending(t, i, &mut whose) + word(i, &["in", "un", "nin", "nun"]) as usize;
        return (e.max(i + 1) == n - 2).then_some((a, b));
    }
    if word(0, &["what"]) && sign(1) && word(2, &["of"]) {
        let (i, b) = literal(t, 3, turkish, true)?;
        let (e, a) = literal(t, i + 1, turkish, true)?;
        return (word(i, &["is"]) && e == t.len()).then_some((a, b));
    }
    let (i, a) = literal(t, 0, turkish, true)?;
    let asked = word(i, &["is"]) && word(i + 1, &["what"]) || word(i, &["as"]) && word(i + 1, &["a"]);
    if !asked || !sign(i + 2) || !word(i + 3, &["of"]) { return None; }
    let (e, b) = literal(t, i + 4, turkish, true)?;
    (e == t.len()).then_some((a, b))
}

/// Dates, telephone numbers, spans of years and "24/7" are made of the same signs as sums.
fn looks_like_something_else(t: &[Token]) -> bool {
    let len = |i: usize| t.get(i).filter(|k| k.digits()).map_or(0, |k| k.raw.len());
    let year = |i: usize| len(i) == 4 && (t[i].raw.starts_with("19") || t[i].raw.starts_with("20"));
    let all_glued = t[1..].iter().all(|k| k.glued);
    let same = |s: &str| t.iter().skip(1).step_by(2).all(|k| k.is(s)) && t.iter().step_by(2).all(Token::digits);
    if all_glued && t.len() == 5 && (same("/") || same("-") || same(".")) {
        let small = |i: usize| (1..=2).contains(&len(i));
        if small(1 + 1) && (year(0) && small(4) || small(0) && (year(4) || len(4) == 2)) { return true; }
    }
    if all_glued && t.len() == 3 && same("-") && year(0) && (year(2) || len(2) == 2) { return true; }
    if all_glued && t.len() == 3 && same("/") && matches!((t[0].raw, t[2].raw), ("24", "7") | ("7", "24")) { return true; }
    // Telephone numbers: only digits, brackets and dashes, in groups that end like one.
    let total: usize = (0..t.len()).map(len).sum();
    if t.iter().all(|k| k.digits() || k.any(&["-", "(", ")", "+"])) {
        let groups: Vec<usize> = (0..t.len()).map(len).filter(|n| *n > 0).collect();
        let end = groups.len() >= 2 && groups[groups.len() - 2] == 3 && groups[groups.len() - 1] == 4;
        let dashes = t.iter().enumerate().filter(|(_, k)| k.is("-")).all(|(i, k)| k.glued && t.get(i + 1).is_some_and(|n| n.glued));
        if dashes && (end || total >= 10 && groups.len() > 2) && t.iter().any(|k| k.is("-")) { return true; }
        if t[0].any(&["+", "("]) && total >= 10 && t.iter().filter(|k| k.is("+")).count() < 2 { return true; }
    }
    false
}

// ---- units ----

struct Quantity { base: f64, unit: &'static Unit, said: String }

/// "5 mil", "5 ft 10 in", "(2+3) km", "yarım saat"
fn quantity(t: &[Token], i: usize, turkish: bool) -> Option<(usize, Quantity)> {
    let first = t.get(i)?;
    let bucuk = |j: usize| t.get(j).is_some_and(|k| k.is("bucuk"));
    let small = match first.text.as_str() {
        "bir" | "a" | "an" | "one" => Some(if bucuk(i + 1) { (i + 2, 1.5) } else { (i + 1, 1.0) }),
        "yarim" => Some((i + 1, 0.5)), "ceyrek" => Some((i + 1, 0.25)),
        "half" => Some((i + 1 + t.get(i + 1).is_some_and(|k| k.any(&["a", "an"])) as usize, 0.5)),
        _ => None,
    };
    let (e, unit, amount) = if let Some((e, n)) = small { let (_, u) = units::read(t, e)?; (e, u, n) } else {
        if !(first.digits() || first.any(&["-", "(", "."])) { return None; }
        (i + 1..t.len().min(i + 24)).find_map(|e| {
            let (_, u) = units::read(t, e)?;
            if e == i + 2 && bucuk(i + 1) { return Some((e, u, literal(t, i, turkish, true)?.1.v + 0.5)); }
            let (n, ..) = evaluate(&t[i..e - bucuk(e - 1) as usize], turkish)?;
            (!n.pct).then_some((e, u, n.v + if bucuk(e - 1) { 0.5 } else { 0.0 }))
        })?
    };
    let (mut j, _) = units::read(t, e)?;
    let sign = |u: &Unit| if u.sign(turkish).starts_with('°') && u.kind == units::Kind::Angle { u.sign(turkish).to_string() } else { format!(" {}", u.sign(turkish)) };
    let mut q = Quantity { base: unit.to_base(amount), unit, said: tidy(amount, 6, false, turkish).0 + &sign(unit) };
    // The smaller rest: "5 ft 10 in", "1 saat 30 dakika". Not with a word between, that begins a new thought.
    let mut last = unit;
    while unit.kind != units::Kind::Heat && let Some((e, n)) = literal(t, j, turkish, true) && let Some((k, u)) = units::read(t, e) && u.kind == unit.kind && u.factor < last.factor {
        q.base += u.to_base(n.v);
        q.said += &format!(" {}{}", tidy(n.v, 6, false, turkish).0, sign(u));
        (last, j) = (u, k);
    }
    Some((j, q))
}

fn convert(t: &[Token], turkish: bool) -> Option<Answer> {
    let is = |i: usize, list: &[&str]| t.get(i).is_some_and(|k| k.any(list));
    // "how many km in 5 miles", "kaç km 5 mil"
    let first = if is(0, &["kac"]) { 1 } else if is(0, &["how"]) && is(1, &["many", "much"]) { 2 } else { 0 };
    let (from, to) = if first > 0 {
        let (mut j, u) = units::read(t, first)?;
        while is(j, &["are", "is", "there", "in", "="]) { j += 1; }
        let (e, q) = quantity(t, j, turkish)?;
        if e != t.len() { return None; }
        (q, u)
    } else {
        let (mut j, q) = quantity(t, 0, turkish)?;
        if j == t.len() {
            // "a day", "yarım saat": the beginning of a sentence.
            if t[0].word() { return None; }
            // One glued letter is a name more often than a measure: "5g", "3k", "4h".
            let last = &t[j - 1];
            if last.word() && last.text.len() == 1 && (last.glued && !matches!(last.text.as_str(), "m" | "f") || !matches!(last.text.as_str(), "m" | "f" | "g" | "l" | "c")) && !t[j - 2].any(&["°", "/"]) { return None; }
            let mut to = q.unit.target()?;
            // "90 dk" is an hour and a half, "10 dk" is better in seconds than as a sixth of an hour.
            if q.unit.kind == units::Kind::Time && to.of_base(q.base).abs() < 1.0 { to = if q.unit.en == "min" { units::named("s")? } else { return None }; }
            (q, to)
        } else {
            while is(j, &["to", "in", "into", "as", "kac", "=", "?", "-", ">", "→", "how", "many", ":"]) { j += 1; }
            let (e, u) = units::read(t, j)?;
            if e != t.len() { return None; }
            (q, u)
        }
    };
    use units::Kind::*;
    let mut from = from;
    // "100 derece kaç fahrenhayt": a degree of heat, not of an angle.
    if from.unit.kind == Angle && from.unit.tr == "°" && to.kind == Heat {
        let u = units::named(if to.tr == "°C" { "°f" } else { "°c" })?;
        from = Quantity { base: u.to_base(from.base), unit: u, said: format!("{} {}", from.said.trim_end_matches('°'), u.tr) };
    }
    if from.unit.kind != to.kind || std::ptr::eq(from.unit, to) && !from.said.contains(' ') { return None; }
    if std::ptr::eq(from.unit, to) && t.iter().filter(|k| k.digits()).count() < 2 { return None; }
    if !from.base.is_finite() || to.kind == Heat && from.base < -1e-9 || to.kind != Heat && from.base.abs() > 1e60 { return None; }
    let value = to.of_base(from.base);
    let (number, plain) = measure(value, turkish);
    let text = if to.kind == Angle && to.tr == "°" { format!("{number}°") } else { format!("{number} {}", to.sign(turkish)) };
    let mut note = from.said.clone();
    let metric = !matches!(from.unit.en, "in" | "ft" | "yd" | "mi");
    if to.kind == Length && matches!(to.en, "in" | "ft") && metric && (0.3048..300.0).contains(&from.base) {
        let inches = (from.base / 0.0254 * 10.0).round() / 10.0;
        let feet = (inches / 12.0).floor();
        note += &format!(" = {feet} ft {} in", tidy(inches - feet * 12.0, 1, false, turkish).0);
    }
    // "KB" is a thousand; Windows writes the same letters and counts 1024.
    let decimal = |u: &Unit| matches!(u.en, "KB" | "MB" | "GB" | "TB" | "PB");
    if decimal(from.unit) && (decimal(to) || to.en == "B") {
        let size = |u: &Unit| 1024f64.powf((u.factor.log10() / 3.0).round());
        note += &format!(" · Windows: {} {}", measure(from.base / from.unit.factor * size(from.unit) / size(to), turkish).0, to.sign(turkish));
    }
    if from.unit.en == "km/s" && turkish && t.iter().any(|k| k.is("s")) { note += " (saniyede; saatte için km/sa)"; }
    Some(Answer { text, plain, value, note: Some(note) })
}

/// Six digits, or more where the result comes out short anyway: 154.324, but 1234.567.
fn measure(v: f64, turkish: bool) -> (String, String) {
    if v == 0.0 { return ("0".into(), "0".into()); }
    let e = v.abs().log10().floor() as i32;
    if !(-6..15).contains(&e) { return scientific(v, turkish); }
    let long = format!("{v:.*}", (9 - e).max(0) as usize);
    let places = cut_zeros(&long).split_once('.').map_or(0, |(_, f)| f.len());
    tidy(v, if places <= 4 { places } else { (5 - e).max(0) as usize }, false, turkish)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(text: &str, turkish: bool) -> String { calculate(text, turkish).map_or("-".into(), |a| a.text.replace(THIN, " ")) }
    fn check(turkish: bool, list: &[(&str, &str)]) {
        let wrong: Vec<String> = list.iter().filter_map(|(text, want)| { let got = ask(text, turkish); (got != *want).then(|| format!("{text}: got {got}, want {want}")) }).collect();
        assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
    }

    #[test]
    fn sums() {
        check(false, &[
            ("0.1+0.2", "0.3"), ("1.1*3", "3.3"), ("12x3", "36"), ("12 x 3", "36"), ("2+2*3", "8"), ("(2+2)*3", "12"), ("2^10", "1024"), ("2**10", "1024"), ("-3^2", "-9"), ("2^-2", "0.25"), ("2^3^2", "512"),
            ("10/4", "2.5"), ("1/3", "0.333333333333"), ("2/3", "0.666666666667"), ("10 % 3", "1"), ("10%3", "1"), ("10 mod 3", "1"), ("5!", "120"), ("20!", "2 432 902 008 176 640 000"), ("25!", "1.5511210043 × 10²⁵"),
            ("sqrt 2", "1.41421356237"), ("sqrt(16)", "4"), ("√9", "3"), ("sqrt(2)^2", "2"), ("cube root of 27", "3"), ("square root of 16", "4"), ("pi", "3.14159265359"), ("2pi", "6.28318530718"), ("2(3+4)", "14"), ("(1+2)(3+4)", "21"),
            ("e^2", "7.38905609893"), ("ln e", "1"), ("log 1000", "3"), ("log2 8", "3"), ("log10 100", "2"), ("abs(-5)", "5"), ("5 squared", "25"), ("5²", "25"), ("3³", "27"), ("2 to the power of 5", "32"),
            ("sin 30", "0.5"), ("cos 60", "0.5"), ("tan 45", "1"), ("sin(pi/6)", "0.5"), ("sin pi", "0"), ("sin 2pi", "0"), ("sin(1 rad)", "0.841470984808"), ("sin 30°", "0.5"), ("atan 1", "45"),
            ("1e3+1", "1001"), ("2.5e-3*2", "0.005"), ("1,234.5*2", "2469"), ("1,500*2", "3000"), ("1.500*2", "3"), ("1 000 000 / 4", "250 000"), ("12,345+1", "12 346"), ("2^64", "18 446 744 073 709 551 616"),
            ("100000*3", "300 000"), ("5 plus 3", "8"), ("7 times 6", "42"), ("10 divided by 4", "2.5"), ("what is 2+2?", "4"), ("2+2=", "4"), ("=5*5", "25"), ("3 million / 12", "250 000"), ("5k*3", "15 000"), ("(2+3", "5"),
            ("0xff", "255"), ("0b1010", "10"), (".5+.25", "0.75"), ("3-5", "-2"), ("3 - -5", "8"), ("5 × 4 ÷ 2", "10"), ("9–4", "5"), ("1/0", "-"), ("sqrt -1", "-"), ("1e-9*1", "0.000000001"), ("1e-20*3", "3 × 10⁻²⁰"), ("2 * 0", "0"), ("0*-5", "0"),
            ("999999999999*999999999999", "1 × 10²⁴"), ("round 2.6", "3"), ("-(-2)^127", "1.7014118346 × 10³⁸"), ("(-2)^127/-1", "1.7014118346 × 10³⁸"), ("(-2)^127 mod -1", "0"),
        ]);
        check(true, &[
            ("0,1+0,2", "0,3"), ("0.1+0.2", "0,3"), ("1.500*2", "3000"), ("1,500*2", "3"), ("1.234,56*2", "2469,12"), ("1.234.567+1", "1 234 568"), ("kök 2", "1,41421356237"), ("kok 16", "4"), ("kare kök 16", "4"), ("karekök 81", "9"),
            ("12 çarpı 3", "36"), ("10 bölü 4", "2,5"), ("5 artı 3", "8"), ("9 eksi 4", "5"), ("2 üzeri 8", "256"), ("3 kere 5", "15"), ("5'in karesi", "25"), ("16'nın karekökü", "4"), ("3'ün küpü", "27"), ("5 faktöriyel", "120"),
            ("2 milyon / 4", "500 000"), ("2 milyon 500 bin + 1", "2 500 001"), ("12*3 kaç eder", "36"), ("hesapla 5*5", "25"), ("12345,678+0", "12 345,678"),
        ]);
    }

    #[test]
    fn percents() {
        check(false, &[("15% of 200", "30"), ("200 + 15%", "230"), ("200 - 15%", "170"), ("200+15%", "230"), ("200 * 15%", "30"), ("100 + 10% + 5%", "115.5"), ("15 percent of 80", "12"), ("20% off 1500", "1200"), ("20% off of 1500", "1200"),
            ("30 is what percent of 200", "15%"), ("what % of 200 is 30", "15%"), ("30 as a percentage of 200", "15%"), ("10% + 5%", "15%"), ("half of 90", "45"), ("15%", "-"), ("100%", "-"), ("7.5% of 80", "6")]);
        check(true, &[("200'ün %15'i", "30"), ("200’ün %15’i", "30"), ("200 ün %15 i", "30"), ("1000 + %20 kdv", "1200"), ("200 + kdv", "-"), ("200ün %15i", "30"), ("200'ün yüzde 15'i", "30"), ("200 + %18", "236"), ("200 + yüzde 18", "236"), ("%15", "-"), ("1500 %20 indirim", "1200"),
            ("%20 indirimli 1500", "1200"), ("1500 %20 zam", "1800"), ("30 200'ün yüzde kaçı", "%15"), ("30, 200'ün yüzde kaçı?", "%15"), ("90'ın yarısı", "45"), ("1.250'nin %8'i", "100"), ("200 %15", "30"), ("1500 tl %20 indirim", "1200 TL"), ("50 TL + 20,5 TL", "70,50 TL"), ("$5*3", "15 USD"), ("50 tl + 20 usd", "-"), ("50 tl", "-"), ("5 200'ün %10'u", "520")]);
    }

    #[test]
    fn units_of_all_kinds() {
        check(true, &[("5 mil kaç km", "8,04672 km"), ("5 mil kac kilometre", "8,04672 km"), ("5 mil", "8,04672 km"), ("60 fps", "-"), ("70 kg", "154,324 lb"), ("100 f", "37,7778 °C"), ("100f", "37,7778 °C"), ("-40 c", "-40 °F"), ("36,6 derece kaç fahrenhayt", "97,88 °F"),
            ("180 cm kaç inç", "70,8661 inç"), ("1 saatte kaç dakika var", "60 dk"), ("bir günde kaç saat var", "24 saat"), ("yarım saat kaç dakika", "30 dk"), ("1,5 saat kaç dakika", "90 dk"), ("2 buçuk saat kaç dakika", "150 dk"),
            ("5 dönüm kaç metrekare", "5000 m²"), ("1 hektar kaç dönüm", "10 dönüm"), ("120 m2", "1291,67 ft²"), ("100 m² kaç ft²", "1076,39 ft²"), ("90 km/sa kaç mph", "55,9234 mil/sa"), ("10 m/s kaç km/h", "36 km/sa"),
            ("2 su bardağı kaç ml", "400 ml"), ("1 yemek kaşığı", "15 ml"), ("500 kcal kaç kJ", "2092 kJ"), ("100 beygir kaç kw", "73,5499 kW"), ("2,2 bar kaç psi", "31,9083 psi"), ("180 derece kaç radyan", "3,14159 rad"),
            ("5 km'yi mile çevir", "3,10686 mil"), ("10 kilo kaç gram", "10 000 g"), ("5 bin metre kaç km", "5 km"), ("1.500 m kaç km", "1,5 km"), ("kaç km 5 mil", "8,04672 km"), ("3 deniz mili kaç km", "5,556 km"), ("200 mbps", "25 MB/sn"), ("100 Mb/s", "12,5 MB/sn"), ("10 dk", "600 sn"), ("90 dk", "1,5 saat"), ("10 sn", "-")]);
        check(false, &[("5 miles in km", "8.04672 km"), ("5 miles to km", "8.04672 km"), ("70 kg to lb", "154.324 lb"), ("100 f", "37.7778 °C"), ("100 °F to °C", "37.7778 °C"), ("0 c to f", "32 °F"), ("300 K to C", "26.85 °C"), ("5 ft 10 in to cm", "177.8 cm"),
            ("5'10\" to cm", "177.8 cm"), ("6' in cm", "182.88 cm"), ("10 in to cm", "25.4 cm"), ("10 in in cm", "25.4 cm"), ("1 GB to MB", "1000 MB"), ("1 GiB to MiB", "1024 MiB"), ("1 GiB in bytes", "1 073 741 824 B"), ("100 Mb in MB", "12.5 MB"),
            ("8 bits to bytes", "1 B"), ("how many feet are in a mile", "5280 ft"), ("how many km in 5 miles", "8.04672 km"), ("2 cups to ml", "473.176 ml"), ("1 gallon", "3.78541 L"), ("60 mph to km/h", "96.5606 km/h"), ("1 acre to m2", "4046.86 m²"),
            ("1/2 mile in km", "0.804672 km"), ("(2+3) km to m", "5000 m"), ("90 min in hours", "1.5 h"), ("1 week in hours", "168 h"), ("1 kwh to joules", "3 600 000 J"), ("1 atm to hpa", "1013.25 hPa"), ("1 year to days", "365.2425 days"), ("3 square feet to m^2", "0.278709 m²"),
            ("1 light year in km", "9 460 730 472 581 km"), ("5 km to kg", "-"), ("5 km km", "-"), ("-300 c to f", "-"), ("0 kg to lb", "0 lb")]);
        assert_eq!(calculate("180 cm", false).unwrap().note.unwrap(), "180 cm = 5 ft 10.9 in");
        assert_eq!(calculate("1 gb kaç mb", true).unwrap().note.unwrap(), "1 GB · Windows: 1024 MB");
        assert_eq!(calculate("5 mil kaç km", true).unwrap().note.unwrap(), "5 mil");
        assert_eq!(calculate("sin 30", true).unwrap().note.unwrap(), "derece");
        assert_eq!(calculate("12345,5*2", true).unwrap().plain, "24691");
        assert_eq!(calculate("12345*2,1", true).unwrap().plain, "25924,5");
    }

    #[test]
    fn other_things_are_left_alone() {
        for text in ["", " ", "42", "-5", "+90 532 123 45 67", "0532 123 45 67", "0532-123-45-67", "555-1234", "212-555-1234", "(212) 555-1234", "+1 (212) 555-1234", "+905321234567", "12.05.2026", "12/05/2026", "2026-12-26", "26-12-2026", "15:00", "10:30-12:00",
            "1.2.3", "v1.2", "3.11.2", "192.168.1.1", "10.0.0.0/8", "2024-2025", "2026-12", "24/7", "7/24", "C++", "notepad++", "7-zip", "x-files", "F5", "mp3", "3ds max", "half-life 2", "max payne 3", "windows 11", "4k", "5g", "3d", "e-5", "e", "x", "x2", "2x", "12+",
            "*", "(", ")", "()", "%", "%%", "!", "5 +", "+ +", "1..2", "1,2,3", "a+b", "pi zero", "sqrt", "kök", "mile", "5 elma", "3 in 1", "2 pac", "7 up", "24", "8 mile road", "50 cent", "100 usd", "yüzde", "log", "9'da", "5'e", "ocak 5", "%5 kg", "007", "1 2",
            "kaç", "a day", "yarım saat", "bir hafta", "?", "=", "what is", "how many", "blink-182", "area 51", "B12", "2+2 elma", "5 5 5", "1.000.000", "5%%", "3 4!", "10 dkk", "99999999999999999999999999999999999999999999999 + 1", "9^9^9^9", "171!", "10^400", "2^(2^(2^20))"] {
            for turkish in [true, false] { assert_eq!(ask(text, turkish), "-", "{text}"); }
        }
        let deep = "(".repeat(190) + "1+1";
        assert_eq!((ask(&deep, true), ask(&"-".repeat(190), true), ask(&"5+".repeat(70), true)), ("-".into(), "-".into(), "-".into()));
        assert_eq!(ask(&("1+".repeat(60) + "1"), true), "61");
    }
}
