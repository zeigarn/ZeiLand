// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Shows what each line of the input means to every parser: `echo "yarın 9'da" | cargo run --example ask [-- en]`

use zei_brain::{calc, codes, kinds, pages, when};

fn main() {
    let turkish = std::env::args().nth(1).as_deref() != Some("en");
    let now = when::LocalTime::parse("2026-12-26T14:00").unwrap();
    for line in std::io::stdin().lines().map_while(Result::ok) {
        println!("{line}");
        if let Some(a) = calc::calculate(&line, turkish) { println!("    = {}   ({})", a.text, a.note.unwrap_or_default()); }
        if let Some(e) = calc::exchange(&line, turkish) { println!("    money {e:?}"); }
        if let Some(d) = when::timer(&line) { println!("    timer {}", when::countdown(d.as_secs() as i64)); }
        if let Some(c) = codes::login_code(&line) { println!("    code {c}"); }
        if kinds::kind(&line) != kinds::Kind::Plain { println!("    {:?}", kinds::kind(&line)); }
        for (n, p) in pages::find(&line, turkish, 3) { println!("    settings {n:.0} {}", p.title(turkish)); }
        let e = when::quick_add(&line, now, turkish);
        if e.start.is_some() || e.minutes.is_some() || e.place.is_some() {
            println!("    [{}] {} {} {}", e.title, e.start.map_or("-".into(), |s| if e.all_day { s.date.words_year(turkish) } else { format!("{} {}", s.date.words_year(turkish), s.clock(turkish)) }),
                e.minutes.map_or(String::new(), |m| format!("{m} min")), e.place.map_or(String::new(), |p| format!("@ {p}")));
        }
    }
}
