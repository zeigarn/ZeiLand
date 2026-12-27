// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Finds the login code in the text of a notification, so it can be offered for copying: "Doğrulama kodunuz: 482913",
//! "G-482913 is your Google verification code". A wrong one is worse than none, so a number needs the right words near it.

use crate::lex::{Token, cut, head};

/// Words that announce a code by themselves (as the beginning of a word), and how surely.
const STRONG: [(&str, i32); 24] = [("kodu", 4), ("kodun", 4), ("kod", 4), ("code", 4), ("codes", 3), ("passcode", 5), ("otp", 5), ("sifre", 4), ("sifreniz", 5), ("parola", 4), ("password", 3), ("pin", 4), ("dogrulama", 3), ("onay", 3),
    ("verification", 3), ("verify", 3), ("authentication", 3), ("security", 1), ("guvenlik", 1), ("token", 3), ("2fa", 4), ("giris", 1), ("login", 2), ("signin", 2)];
/// "posta kodu", "promo code": codes that open nothing.
const OTHER_CODES: [&str; 33] = ["posta", "alan", "hata", "indirim", "kupon", "promosyon", "kampanya", "hediye", "urun", "musteri", "ulke", "kaynak", "barkod", "zip", "postal", "area", "error", "promo", "promotional", "discount", "coupon", "gift", "voucher",
    "product", "country", "source", "exit", "status", "qr", "bar", "referans", "referral", "reference"];
/// Numbers that belong to something else say so right before themselves.
const BEFORE: [&str; 38] = ["siparis", "order", "takip", "tracking", "fatura", "invoice", "kargo", "shipment", "basvuru", "ticket", "talep", "case", "islem", "transaction", "abone", "subscriber", "musteri", "customer", "hesap", "account", "ref", "referans", "reference", "mersis",
    "ret", "iptal", "sms", "telefon", "phone", "tel", "call", "ara", "sonu", "ending", "ends", "poliçe", "police", "flight"];
const NUMBER_WORDS: [&str; 10] = ["no", "nolu", "numarasi", "numarali", "numaraniz", "number", "num", "id", "#", "nr"];
const AFTER: [&str; 39] = ["tl", "try", "lira", "₺", "$", "€", "£", "usd", "eur", "euro", "dolar", "dollars", "puan", "points", "adet", "tane", "kisi", "people", "kg", "gr", "gb", "mb", "km", "m", "dk", "dakika", "minutes", "min", "saniye", "seconds", "gun", "days", "saat", "hours", "yil", "years",
    "numarali", "nolu", "yazip"];
const MONTHS: [&str; 24] = ["ocak", "subat", "mart", "nisan", "mayis", "haziran", "temmuz", "agustos", "eylul", "ekim", "kasim", "aralik", "january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"];

/// The digits to type, without the dash or gap they were written with. "G-482913" gives "482913": the G is already there
/// in Google's field.
pub fn login_code(text: &str) -> Option<String> {
    let mut t = cut(head(text, 4000));
    t.truncate(800);
    let words: Vec<(usize, i32)> = (0..t.len()).filter_map(|i| Some((i, announces(&t, i)?))).collect();
    if words.is_empty() { return None; }
    let mut best: Option<(i32, usize, String)> = None;
    let mut i = 0;
    while i < t.len() {
        let Some((end, digits, sure)) = candidate(&t, i) else { i += 1; continue };
        if let Some(score) = judge(&t, i, end, &digits, &words) && best.as_ref().is_none_or(|b| score + sure > b.0) { best = Some((score + sure, i, digits)); }
        i = end;
    }
    best.filter(|b| b.0 >= 5).map(|b| b.2)
}

fn is(t: &[Token], i: usize, list: &[&str]) -> bool { t.get(i).is_some_and(|k| k.any(list)) }

/// How strongly the word at `i` says that a code is near.
fn announces(t: &[Token], i: usize) -> Option<i32> {
    let w = &t[i];
    if w.is("2") && t.get(i + 1).is_some_and(|k| k.glued && k.is("fa")) { return Some(4); }
    if !w.word() { return None; }
    if w.is("one") && (is(t, i + 1, &["time"]) || is(t, i + 1, &["-"]) && is(t, i + 2, &["time"])) || w.is("tek") && is(t, i + 1, &["kullanimlik"]) { return Some(4); }
    if w.is("sign") && is(t, i + 1, &["in"]) { return Some(2); }
    // "kodunuz", "kodunuzu", "şifreniz", "şifrenizi", "code's"
    let strength = STRONG.iter().filter(|(s, _)| w.is(s) || s.len() >= 3 && ["", "unuz", "unuzu", "nuz", "nuzu", "un", "unu", "nu", "u", "niz", "nizi", "n", "ni", "si", "yi", "i", "s"].iter().any(|e| w.text.strip_prefix(s) == Some(e))).map(|(_, n)| *n).max()?;
    let coded = w.text.starts_with("kod") || w.text.starts_with("code");
    if coded && i > 0 && (t[i - 1].any(&OTHER_CODES) || i > 1 && t[i - 1].is("-") && t[i - 2].any(&OTHER_CODES)) { return None; }
    // "kodlama", "code review" and the like have no number near them; nothing more to do for those.
    Some(strength)
}

/// Digits at `i` that have the shape of a code: "482913", "482 913", "482-913", "G-482913". The end, the digits, and how
/// much the shape alone speaks for it.
fn candidate(t: &[Token], i: usize) -> Option<(usize, String, i32)> {
    let k = &t[i];
    if k.word() {
        // "G-482913", "FB-48291", but not "TR-2026".
        if k.raw.len() > 3 || !k.raw.bytes().all(|b| b.is_ascii_uppercase()) || i > 0 && k.glued && !is(t, i - 1, &["(", "\"", "'", ":"]) { return None; }
        let d = t.get(i + 2).filter(|d| d.digits() && d.glued && (5..=8).contains(&d.raw.len()))?;
        if !t[i + 1].is("-") || !t[i + 1].glued || touches(t, i + 3) { return None; }
        return Some((i + 3, d.raw.into(), if k.raw == "G" { 4 } else { 2 }));
    }
    if !k.digits() { return None; }
    // The whole run of digits and their signs is taken together, so half a telephone number is never looked at.
    let mut end = i + 1;
    let mut groups = vec![k.raw];
    loop {
        if t.get(end).is_some_and(Token::digits) && !t[end].glued && t[end].start == t[end - 1].end + 1 && groups.len() < 12 { groups.push(t[end].raw); end += 1; }
        else if t.get(end).is_some_and(|s| s.glued && s.any(&["-", ".", ",", "/", ":"])) && t.get(end + 1).is_some_and(|d| d.glued && d.digits()) { groups.push(t[end].raw); groups.push(t[end + 1].raw); end += 2; }
        else { break; }
    }
    let joined = |s: &str| (end, s.to_string());
    let (end, digits, sure) = match groups[..] {
        [one] if (4..=8).contains(&one.len()) => { let (e, d) = joined(one); (e, d, if one.len() == 6 { 1 } else { 0 }) }
        [a, b] | [a, "-" | "–", b] if a.len() == b.len() && matches!(a.len(), 3 | 4) && !(year(a) && year(b)) => (end, format!("{a}{b}"), 0),
        // Passed over as one piece.
        _ => return Some((end, String::new(), 0)),
    };
    if i > 0 && k.glued && !is(t, i - 1, &["(", "[", ":", "\"", "'", ">", "=", "*", "<"]) || touches(t, end) { return Some((end, String::new(), 0)); }
    Some((end, digits, sure))
}

fn year(s: &str) -> bool { s.len() == 4 && (s.starts_with("19") || s.starts_with("20")) }

/// A letter or sign that makes the number a part of something longer.
fn touches(t: &[Token], end: usize) -> bool {
    t.get(end).is_some_and(|k| k.glued && (k.word() || k.any(&["%", "$", "€", "₺", "£", "/", "-", "_", "@", "°"])) || k.glued && k.is("*") && is(t, end + 1, &["*"]))
}

fn judge(t: &[Token], i: usize, end: usize, digits: &str, words: &[(usize, i32)]) -> Option<i32> {
    if digits.is_empty() { return None; }
    if is(t, end, &AFTER) || is(t, end, &["ile"]) && is(t, end + 1, &["biten"]) || t.get(end).is_some_and(|k| k.is("'")) && is(t, end + 1, &["ye", "ya", "e", "a", "te", "ta", "de", "da"]) { return None; }
    if i > 0 && t[i - 1].any(&["$", "€", "£", "₺", "+", "usd", "eur", "tl", "try"]) || i > 1 && t[i - 1].any(&["*", "x", "•", "…"]) { return None; }
    if is(t, end, &MONTHS) || i > 0 && t[i - 1].any(&MONTHS) || i > 1 && t[i - 1].is(",") && t[i - 2].digits() { return None; }
    // "Sipariş no: 482913", "ending in 4829", "order #482913"
    let mut b = i;
    let mut numbered = false;
    while b > 0 && i - b < 4 && t[b - 1].any(&[":", "-", ".", "in", "with", "is", "the", "=", "icin", "yaz", "to"]) | t[b - 1].any(&NUMBER_WORDS) { b -= 1; numbered |= t[b].any(&NUMBER_WORDS); }
    if b > 0 && BEFORE.iter().any(|w| t[b - 1].text == *w || w.len() > 4 && t[b - 1].text.starts_with(w)) { return None; }
    // The nearest announcing word in the same sentence decides; before the number it counts more than after it.
    let ends = |j: usize| t[j].any(&[".", "!", "?", ";"]) && t.get(j + 1).is_none_or(|n| !n.glued);
    let near = words.iter().filter_map(|&(w, strength)| {
        let (a, z) = if w < i { (w + 1, i) } else if w >= end { (end, w) } else { return None };
        let gap = (z - a) as i32;
        let stops = (a..z).filter(|j| ends(*j)).count() as i32;
        if gap > 25 { return None; }
        let direct = w < i && t[a..z].iter().all(|k| k.any(&[":", "-", "is", "=", "olan", "\"", "'", "(", "*", "su", "dir"]));
        Some(strength + if direct { 6 } else if w < i { 3 } else { 4 } - gap / 4 - stops * 2)
    }).max()?;
    let mut score = near - numbered as i32 * 3;
    // A year needs the word right before it: "kod: 2026" is one, "2026 şifre yenileme" is not.
    if year(digits) && !(i > 0 && t[i - 1].any(&[":", "is", "="])) { score -= 6; }
    Some(score)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_codes() {
        for (text, want) in [
            ("Doğrulama kodunuz: 482913", "482913"), ("482913 doğrulama kodunuzdur. Kimseyle paylaşmayın.", "482913"), ("G-482913 is your Google verification code.", "482913"), ("Google doğrulama kodunuz: G-482913", "482913"),
            ("Your WhatsApp code: 482-913\nYou can also tap on this link to verify your phone: v.whatsapp.com/482913", "482913"), ("WhatsApp kodun: 482-913", "482913"), ("Your Apple ID Code is: 482913. Don't share it with anyone.", "482913"),
            ("Tek kullanımlık şifreniz 4829. Şifrenizi kimseyle paylaşmayınız. Mersis No: 0123456789012345 B001", "4829"), ("1.250,00 TL tutarındaki işleminiz için onay kodu: 482913. Kart sonu 1234", "482913"),
            ("Use 482 913 to verify your Instagram account.", "482913"), ("Your verification code is 48291307", "48291307"), ("<#> 482913 is your OTP for login. Valid for 10 minutes.", "482913"), ("Steam Guard: login code 48291", "48291"),
            ("FB-48291 is your Facebook confirmation code", "48291"), ("Giriş kodunuz 482913. Bu kod 5 dakika geçerlidir.", "482913"), ("e-Devlet giriş şifreniz: 482913", "482913"), ("PIN: 2026", "2026"), ("Your security code is (482913)", "482913"),
            ("26.12.2026 14:05 tarihli işlem için 3D Secure şifreniz: 482913", "482913"), ("Şifre:482913", "482913"), ("Your one-time password is 482913", "482913"), ("DOĞRULAMA KODU: 482913", "482913"),
            ("Sipariş no 99887766. Doğrulama kodunuz 482913", "482913"), ("Enter code 482913 to sign in. Need help? Call 0850 222 33 44", "482913"), ("Trendyol: Onay kodunuz 482913", "482913"), ("482913 ile giriş yapabilirsiniz. Bu şifreyi paylaşmayın.", "482913"), ("Doğrulama kodu 482913 ile hesabınızı onaylayın", "482913"),
            ("Discord doğrulama kodun: 482913", "482913"), ("482913 numaralı kodu girin", ""), ("Your Uber code: 4829. Reply STOP to unsubscribe", "4829"), ("[TikTok] 482913 is your verification code, valid for 5 minutes", "482913"),
            ("Microsoft account security code: 482913", "482913"), ("Telegram code: 48291. You can also tap on this link: https://t.me/login/48291", "48291"), ("Kullanıcı adı: 48291307 Şifre: 4829", "4829"),
        ] { assert_eq!(login_code(text).unwrap_or_default(), want, "{text}"); }
    }

    #[test]
    fn takes_nothing_else() {
        for text in ["", "482913", "Siparişiniz kargoya verildi. Takip no: 48291307", "Sipariş numaranız 482913. Kargo kodu için uygulamaya girin.", "Your order #482913 has shipped", "Toplantı 2026 yılında", "2026 şifre yenileme politikası",
            "Kod adı 47", "Posta kodu 34710 olarak güncellendi", "Your zip code 90210", "Hata kodu 1603", "Error code 0x80070005", "İndirim kodu 2026 ile yüzde 20", "Promo code 20262026", "Use promo code: 123456", "Bakiyeniz 4829 TL. Şifrenizi paylaşmayın.",
            "Şifreniz değiştirildi. Bilgi: 0850 222 33 44", "Your password was changed at 14:35 on 12/05/2026", "Call +90 532 123 45 67 for your code", "Kartınız **** 4829 ile giriş yapıldı, şifrenizi değiştirin", "Card ending in 4829 was used, verify now",
            "SMS almamak için RET yazıp 4829'a gönderin. Şifre istemeyiz.", "B001 kodlu mesaj", "Code review at 1500 hours", "3 yeni mesaj", "12345678901 T.C. kimlik doğrulama", "Verify your account: https://x.com/a", "code 12", "Meeting code of conduct 2025-2026"] {
            assert_eq!(login_code(text), None, "{text}");
        }
    }
}
