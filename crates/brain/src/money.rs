// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Money: "100 usd to try" read into a question; the answer comes from a table of rates somebody else fetched.

use crate::calc::{Answer, number, tidy, trimmed};
use crate::lex::{Token, cut};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// An amount in one currency and the one it is wanted in, as ISO codes.
#[derive(Clone, PartialEq, Debug)]
pub struct Exchange { pub amount: f64, pub from: &'static str, pub to: &'static str }

/// How many units of each currency one unit of `base` buys. Reads the answers of frankfurter.dev, exchangerate.host and
/// open.er-api.com as they are.
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct Rates {
    #[serde(alias = "base_code", alias = "source")]
    pub base: String,
    #[serde(default, alias = "time_last_update_utc")]
    pub date: String,
    #[serde(alias = "conversion_rates")]
    pub rates: BTreeMap<String, f64>,
}

/// Code and names without marks.
const MONEY: &[(&str, &str)] = &[
    ("TRY", "tl|try|₺|lira|turk lirasi|turkish lira|turkish liras"),
    ("USD", "usd|$|dolar|dollar|dollars|amerikan dolari|us dollar|us dollars|abd dolari|buck|bucks"),
    ("EUR", "eur|€|euro|euros|avro"),
    ("GBP", "gbp|£|sterlin|ingiliz sterlini|sterling|british pound|british pounds|pound sterling|quid"),
    ("JPY", "jpy|¥|yen|japon yeni"),
    ("CHF", "chf|isvicre frangi|swiss franc|swiss francs|frank|franc|francs"),
    ("CNY", "cny|rmb|yuan|renminbi"),
    ("RUB", "rub|₽|ruble|rubles|rouble|roubles"),
    ("AZN", "azn|₼|manat|azerbaycan manati"),
    ("AUD", "aud|avustralya dolari|australian dollar|australian dollars"),
    ("CAD", "cad|kanada dolari|canadian dollar|canadian dollars"),
    ("NZD", "nzd|yeni zelanda dolari|new zealand dollar|new zealand dollars"),
    ("HKD", "hkd|hong kong dolari|hong kong dollar|hong kong dollars"),
    ("SGD", "sgd|singapur dolari|singapore dollar|singapore dollars"),
    ("SEK", "sek|isvec kronu|swedish krona|swedish kronor"),
    ("NOK", "nok|norvec kronu|norwegian krone|norwegian kroner"),
    ("DKK", "dkk|danimarka kronu|danish krone|danish kroner"),
    ("ISK", "isk|izlanda kronu|icelandic krona"),
    ("PLN", "pln|zloti|zloty|zlotys"),
    ("CZK", "czk|cek korunasi|czech koruna|czech crown|czech crowns"),
    ("HUF", "huf|forint|forints"),
    ("RON", "ron|rumen leyi|romanian leu|romanian lei"),
    ("BGN", "bgn|bulgar levasi|leva|lev|bulgarian lev|bulgarian leva"),
    ("UAH", "uah|₴|grivna|hryvnia|hryvnias"),
    ("GEL", "gel|₾|gurcu larisi|georgian lari|lari"),
    ("INR", "inr|₹|rupi|hint rupisi|rupee|rupees|indian rupee|indian rupees"),
    ("KRW", "krw|₩|guney kore wonu|south korean won|korean won"),
    ("BRL", "brl|brezilya reali|brazilian real|reais"),
    ("MXN", "mxn|meksika pesosu|mexican peso|mexican pesos"),
    ("ZAR", "zar|guney afrika randi|south african rand|rand"),
    ("AED", "aed|dirhem|dirham|dirhams|bae dirhemi"),
    ("SAR", "sar|suudi riyali|riyal|riyals|saudi riyal"),
    ("QAR", "qar|katar riyali|qatari riyal"),
    ("KWD", "kwd|kuveyt dinari|kuwaiti dinar"),
    ("ILS", "ils|₪|sekel|shekel|shekels"),
    ("EGP", "egp|misir lirasi|egyptian pound|egyptian pounds"),
    ("THB", "thb|฿|baht"),
    ("IDR", "idr|endonezya rupiahi|rupiah"),
    ("MYR", "myr|ringgit"),
    ("PHP", "php|filipin pesosu|philippine peso|philippine pesos"),
];

/// The longest name of a currency at `i`; Turkish endings may follow ("dolara", "TL'ye").
fn read(t: &[Token], i: usize) -> Option<(usize, &'static str)> {
    let find = |s: &str| MONEY.iter().find(|m| m.1.split('|').any(|n| n == s)).map(|m| m.0);
    let mut joined = String::new();
    let mut best = None;
    for j in i..t.len().min(i + 4) {
        if t[j].digits() { break; }
        if j > i && t[j - 1].word() && t[j].word() { joined.push(' '); }
        joined += &t[j].text;
        let found = find(&joined).or_else(|| if t[j].text.len() < 5 { None } else {
            ["ye", "ya", "yi", "yu", "si", "a", "e", "i", "u", "nin", "in", "un"].iter().filter_map(|e| joined.strip_suffix(e)).filter(|s| s.len() > 3).find_map(find)
        });
        if let Some(code) = found { best = Some((j + 1, code)); }
    }
    let (mut j, code) = best?;
    if t.get(j).is_some_and(|q| q.is("'") && q.glued) && t.get(j + 1).is_some_and(|e| e.glued && e.word() && e.text.len() <= 3) { j += 2; }
    if t.get(j).is_some_and(|n| n.glued && n.word()) { return None; }
    Some((j, code))
}

/// Takes the currency out of a sum of money ("1500 tl %20 indirim", "$5 + $3"). None if there is none, or more than one.
pub(crate) fn without_money<'a>(t: &[Token<'a>]) -> Option<(Vec<Token<'a>>, &'static str)> {
    let (mut out, mut code, mut i): (Vec<Token>, Option<&str>, usize) = (vec![], None, 0);
    while i < t.len() {
        let beside = out.last().is_some_and(Token::digits) || t.get(i + 1).is_some_and(|n| n.digits() && n.glued);
        let Some((e, found)) = (if beside { read(t, i) } else { None }) else { out.push(t[i].clone()); i += 1; continue };
        if code.is_some_and(|c| c != found) { return None; }
        code = Some(found);
        i = e;
    }
    Some((out, code?))
}

/// "TL" is what lira are called in Turkish.
pub(crate) fn sign(code: &'static str, turkish: bool) -> &'static str { if turkish && code == "TRY" { "TL" } else { code } }

/// "100 usd to try", "100 dolar kaç tl", "$100", "20 bin tl dolara çevir". Without a second currency it becomes lira for a
/// Turkish user (lira becomes dollars), dollars otherwise (dollars become euros).
pub fn exchange(text: &str, turkish: bool) -> Option<Exchange> {
    if text.len() > 200 { return None; }
    let mut t = cut(text);
    trimmed(&mut t);
    // "how many euros is 100 usd", "kaç euro 100 dolar"
    let first = if t.first().is_some_and(|k| k.is("kac")) { 1 } else if t.len() > 2 && t[0].is("how") && t[1].any(&["many", "much"]) { 2 } else { 0 };
    let mut wanted = None;
    if first > 0 {
        let (j, code) = read(&t, first)?;
        let j = j + t.get(j).is_some_and(|k| k.any(&["is", "are", "in", "for"])) as usize;
        wanted = Some(code);
        t.drain(..j);
    }
    let (i, from, amount) = match read(&t, 0) {
        // "$100", "USD 100"; "try 100" is something to do.
        Some((j, code)) if t.get(j).is_some_and(Token::digits) && !t[0].raw.starts_with(char::is_lowercase) => { let (e, n) = number(&t, j, turkish)?; (e, code, n) }
        _ => { let (e, n) = number(&t, 0, turkish).or_else(|| t.first()?.any(&["bir", "one", "a", "1"]).then_some((1, 1.0)))?; let (j, code) = read(&t, e)?; (j, code, n) }
    };
    if !(amount.is_finite() && (0.0..1e15).contains(&amount)) { return None; }
    let rest = &t[i..];
    let lead = rest.iter().take_while(|k| k.any(&["to", "in", "into", "kac", "=", "?", "-", ">", "→", "as", "how", "many", "much"])).count();
    let to = match wanted {
        Some(code) if rest.is_empty() => code,
        Some(_) => return None,
        None if rest.is_empty() => if turkish && from != "TRY" { "TRY" } else if from != "USD" { "USD" } else { "EUR" },
        None => { let (e, code) = read(rest, lead)?; if e != rest.len() { return None; } code }
    };
    (from != to).then_some(Exchange { amount, from, to })
}

impl Rates {
    pub fn parse(json: &str) -> Option<Rates> {
        let mut r: Rates = serde_json::from_str(json).ok()?;
        r.rates.retain(|_, v| v.is_finite() && *v > 0.0);
        (!r.rates.is_empty()).then_some(r)
    }
    /// One unit of `base` in `code`.
    fn per_base(&self, code: &str) -> Option<f64> { if code == self.base { Some(1.0) } else { self.rates.get(code).copied().filter(|v| v.is_finite() && *v > 0.0) } }
    pub fn rate(&self, from: &str, to: &str) -> Option<f64> { Some(self.per_base(to)? / self.per_base(from)?) }
}

impl Exchange {
    /// None if the table does not know one of the two.
    pub fn answer(&self, rates: &Rates, turkish: bool) -> Option<Answer> {
        let rate = rates.rate(self.from, self.to)?;
        let value = self.amount * rate;
        if !value.is_finite() { return None; }
        // Cents for money, more for things that cost less than one.
        let places = |v: f64| if v.abs() >= 1.0 || v == 0.0 { 2 } else { (1 - v.abs().log10().floor() as i32).clamp(2, 10) as usize };
        let (text, plain) = tidy(value, places(value), true, turkish);
        let note = format!("1 {} = {} {}", sign(self.from, turkish), tidy(rate, places(rate).max(4), false, turkish).0, sign(self.to, turkish));
        Some(Answer { text: format!("{text} {}", sign(self.to, turkish)), plain, value, note: Some(note) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn questions() {
        for (text, amount, from, to) in [("100 usd to try", 100.0, "USD", "TRY"), ("100 dolar kaç tl", 100.0, "USD", "TRY"), ("100 dolar kaç lira eder", 100.0, "USD", "TRY"), ("$100", 100.0, "USD", "TRY"),
            ("$100 to eur", 100.0, "USD", "EUR"), ("100$", 100.0, "USD", "TRY"), ("20 bin tl dolara çevir", 20_000.0, "TRY", "USD"), ("1.250,50 € kaç TL?", 1250.5, "EUR", "TRY"), ("100 euro in dollars", 100.0, "EUR", "USD"),
            ("100 pound sterling", 100.0, "GBP", "TRY"), ("50 TL", 50.0, "TRY", "USD"), ("1 dolar", 1.0, "USD", "TRY"), ("bir euro kaç lira", 1.0, "EUR", "TRY"), ("how many euros is 100 usd", 100.0, "USD", "EUR"),
            ("5000 yen to euros", 5000.0, "JPY", "EUR"), ("100 TL'yi euroya", 100.0, "TRY", "EUR"), ("100 amerikan doları", 100.0, "USD", "TRY"), ("3 milyon won", 0.0, "", ""), ("100 swiss francs in usd", 100.0, "CHF", "USD")] {
            let want = (!from.is_empty()).then(|| Exchange { amount, from, to: MONEY.iter().find(|m| m.0 == to).unwrap().0 });
            assert_eq!(exchange(text, true), want, "{text}");
        }
        for text in ["", "usd", "try", "100", "100 kg", "try 100 times", "100 usd to kg", "dolar", "100 usd usd", "100 usd to", "euro 2024 final", "100 elma", "-5 usd"] { assert_eq!(exchange(text, true), None, "{text}"); }
        assert_eq!(exchange("100 usd", false).unwrap().to, "EUR");
        assert_eq!(exchange("100 eur", false).unwrap().to, "USD");
    }

    #[test]
    fn answers() {
        let rates = Rates::parse(r#"{"amount":1.0,"base":"EUR","date":"2026-12-24","rates":{"USD":1.18,"TRY":50.0,"JPY":180.0,"XXX":-1}}"#).unwrap();
        let ask = |text: &str, turkish: bool| exchange(text, turkish).unwrap().answer(&rates, turkish).map(|a| (a.text, a.note.unwrap()));
        assert_eq!(ask("100 usd to try", true), Some(("4237,29 TL".into(), "1 USD = 42,3729 TL".into())));
        assert_eq!(ask("1000 usd to try", false), Some(("42\u{202f}372.88 TRY".into(), "1 USD = 42.3729 TRY".into())));
        assert_eq!(ask("1 yen in euro", false), Some(("0.0056 EUR".into(), "1 JPY = 0.0056 EUR".into())));
        assert_eq!(ask("10 euro kaç lira", true).unwrap().0, "500,00 TL");
        assert_eq!(ask("10 zloti kaç lira", true), None);
        assert!(Rates::parse(r#"{"result":"success","base_code":"USD","rates":{"TRY":42.1}}"#).unwrap().rate("USD", "TRY").is_some());
        assert!(Rates::parse("{}").is_none() && Rates::parse("<html>").is_none() && Rates::parse(r#"{"base":"EUR","rates":{}}"#).is_none());
    }
}
