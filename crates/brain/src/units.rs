// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Units of measure with their names in both languages, and the line "5 mil kaç km" read into a sum.

use crate::lex::{Token, plain};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind { Length, Mass, Heat, Volume, Area, Speed, Time, Data, Rate, Energy, Power, Pressure, Angle }
use Kind::*;

/// `value * factor` is the amount in the base unit of its kind; temperatures add `shift` first.
pub struct Unit { pub kind: Kind, pub factor: f64, pub shift: f64, pub tr: &'static str, pub en: &'static str, to: &'static str, names: &'static str }

const fn u(kind: Kind, factor: f64, tr: &'static str, en: &'static str, to: &'static str, names: &'static str) -> Unit { Unit { kind, factor, shift: 0.0, tr, en, to, names } }
const fn heat(factor: f64, shift: f64, sign: &'static str, to: &'static str, names: &'static str) -> Unit { Unit { kind: Heat, factor, shift, tr: sign, en: sign, to, names } }

const FOOT: f64 = 0.3048;
const POUND: f64 = 0.453_592_37;
const KIB: f64 = 1024.0;

/// kind, size, sign in Turkish and English, what it becomes if nothing is asked for, names without marks (split by |).
pub static UNITS: &[Unit] = &[
    u(Length, 1e-9, "nm", "nm", "um", "nm|nanometre|nanometer|nanometers|nanometres"),
    u(Length, 1e-6, "µm", "µm", "mm", "um|mikron|mikrometre|micron|microns|micrometer|micrometers|micrometre|micrometres"),
    u(Length, 1e-3, "mm", "mm", "in", "mm|milimetre|milim|millimeter|millimeters|millimetre|millimetres"),
    u(Length, 0.01, "cm", "cm", "in", "cm|santim|santimetre|centimeter|centimeters|centimetre|centimetres"),
    u(Length, 0.1, "dm", "dm", "cm", "dm|desimetre|decimeter|decimeters|decimetre|decimetres"),
    u(Length, 1.0, "m", "m", "ft", "m|metre|meter|meters|metres|mt"),
    u(Length, 1000.0, "km", "km", "mi", "km|kilometre|kilometer|kilometers|kilometres|kms"),
    u(Length, 0.0254, "inç", "in", "cm", "in|inc|inch|inches|\"|parmak"),
    u(Length, FOOT, "ft", "ft", "m", "ft|feet|foot|fit|ayak|'"),
    u(Length, 0.9144, "yd", "yd", "m", "yd|yds|yard|yards|yarda"),
    u(Length, 1609.344, "mil", "mi", "km", "mil|mi|mile|miles"),
    u(Length, 1852.0, "deniz mili", "nmi", "km", "deniz mili|deniz mil|nmi|nautical mile|nautical miles"),
    u(Length, 9.460_730_472_580_8e15, "ışık yılı", "ly", "km", "isik yili|light year|light years|lightyear|lightyears|ly"),
    u(Length, 149_597_870_700.0, "AU", "AU", "km", "astronomik birim|astronomical unit|astronomical units|au"),

    u(Mass, 1e-9, "µg", "µg", "mg", "ug|mcg|mikrogram|microgram|micrograms"),
    u(Mass, 1e-6, "mg", "mg", "g", "mg|miligram|milligram|milligrams"),
    u(Mass, 1e-3, "g", "g", "oz", "g|gr|gram|grams|gramme|grammes"),
    u(Mass, 1.0, "kg", "kg", "lb", "kg|kilo|kilogram|kilograms|kilos|kgs"),
    u(Mass, 100.0, "kental", "q", "kg", "kental|quintal|quintals"),
    u(Mass, 1000.0, "ton", "t", "lb", "ton|tons|tonne|tonnes|t|metric ton|metric tons"),
    u(Mass, 907.184_74, "ABD tonu", "US ton", "kg", "abd tonu|us ton|us tons|short ton|short tons"),
    u(Mass, POUND, "lb", "lb", "kg", "lb|lbs|libre|pound|pounds|paund|pound mass"),
    u(Mass, POUND / 16.0, "ons", "oz", "g", "oz|ons|ounce|ounces"),
    u(Mass, POUND * 14.0, "stone", "st", "kg", "stone|stones|st"),
    u(Mass, 0.0002, "karat", "ct", "g", "karat|kirat|carat|carats|ct"),

    heat(1.0, 273.15, "°C", "°f", "°c|c|celsius|santigrat|selsius|derece c|derece celsius|derece santigrat|santigrat derece|degree celsius|degrees celsius|degrees c|celsius derece|centigrade"),
    heat(5.0 / 9.0, 459.67, "°F", "°c", "°f|f|fahrenheit|fahrenhayt|fahrenayt|fahrenhait|derece f|derece fahrenheit|derece fahrenhayt|degree fahrenheit|degrees fahrenheit|degrees f"),
    heat(1.0, 0.0, "K", "°c", "k|kelvin|kelvins"),

    u(Volume, 1e-3, "ml", "ml", "fl oz", "ml|mililitre|milliliter|milliliters|millilitre|millilitres|cc|cm3|santimetrekup|cubic centimeter|cubic centimeters"),
    u(Volume, 0.01, "cl", "cl", "ml", "cl|santilitre|centiliter|centiliters|centilitre|centilitres"),
    u(Volume, 0.1, "dl", "dl", "ml", "dl|desilitre|deciliter|deciliters|decilitre|decilitres"),
    u(Volume, 1.0, "L", "L", "gallon", "l|lt|litre|liter|liters|litres|dm3"),
    u(Volume, 1000.0, "m³", "m³", "l", "m3|metrekup|metre kup|cubic meter|cubic meters|cubic metre|cubic metres"),
    u(Volume, 28.316_846_592, "ft³", "ft³", "l", "ft3|cubic foot|cubic feet|cu ft"),
    u(Volume, 0.016_387_064, "inç³", "in³", "ml", "in3|cubic inch|cubic inches|cu in"),
    u(Volume, 3.785_411_784, "galon", "gal", "l", "galon|gallon|gallons|gal|us gallon|us gallons"),
    u(Volume, 4.546_09, "İngiliz galonu", "imp gal", "l", "ingiliz galonu|imperial gallon|imperial gallons|uk gallon|uk gallons"),
    u(Volume, 0.946_352_946, "quart", "qt", "l", "quart|quarts|qt"),
    u(Volume, 0.473_176_473, "pint", "pt", "ml", "pint|pints|pt"),
    u(Volume, 0.236_588_236_5, "cup", "cup", "ml", "cup|cups"),
    u(Volume, 0.029_573_529_562_5, "sıvı ons", "fl oz", "ml", "fl oz|sivi ons|fluid ounce|fluid ounces|floz"),
    u(Volume, 0.2, "su bardağı", "glass", "ml", "su bardagi|bardak|glass|glasses"),
    u(Volume, 0.1, "çay bardağı", "tea glass", "ml", "cay bardagi"),
    u(Volume, 0.015, "yemek kaşığı", "tbsp", "ml", "yemek kasigi|corba kasigi|tbsp|tablespoon|tablespoons"),
    u(Volume, 0.01, "tatlı kaşığı", "dessert spoon", "ml", "tatli kasigi|dessert spoon|dessert spoons"),
    u(Volume, 0.005, "çay kaşığı", "tsp", "ml", "cay kasigi|tsp|teaspoon|teaspoons"),
    u(Volume, 158.987_294_928, "varil", "bbl", "l", "varil|barrel|barrels|bbl"),

    u(Area, 1e-6, "mm²", "mm²", "cm2", "mm2|milimetrekare|square millimeter|square millimeters|square millimetres"),
    u(Area, 1e-4, "cm²", "cm²", "in2", "cm2|santimetrekare|square centimeter|square centimeters|square centimetres"),
    u(Area, 1.0, "m²", "m²", "ft2", "m2|metrekare|metre kare|square meter|square meters|square metre|square metres|sqm|sq m"),
    u(Area, 1e6, "km²", "km²", "mi2", "km2|kilometrekare|kilometre kare|square kilometer|square kilometers|square kilometre|square kilometres|sq km"),
    u(Area, 100.0, "ar", "a", "m2", "ar|ares"),
    u(Area, 1000.0, "dönüm", "decare", "m2", "donum|dekar|decare|decares|dunam|dunams"),
    u(Area, 10_000.0, "hektar", "ha", "acre", "hektar|ha|hectare|hectares"),
    u(Area, FOOT * FOOT, "ft²", "ft²", "m2", "ft2|sq ft|sqft|square foot|square feet|fit kare|ayak kare"),
    u(Area, 0.000_645_16, "inç²", "in²", "cm2", "in2|sq in|square inch|square inches|inc kare|inckare"),
    u(Area, 0.836_127_36, "yd²", "yd²", "m2", "yd2|sq yd|square yard|square yards|yarda kare"),
    u(Area, 2_589_988.110_336, "mil²", "mi²", "km2", "mi2|sq mi|square mile|square miles|mil kare|milkare"),
    u(Area, 4_046.856_422_4, "akre", "acre", "m2", "acre|acres|akre"),

    u(Speed, 1.0 / 3.6, "km/sa", "km/h", "mph", "km/h|km/sa|kmh|km/saat|kmsa|kph|kilometre/saat|kilometers per hour|kilometres per hour|saatte kilometre|kilometer per hour|km per hour"),
    u(Speed, 1.0, "m/sn", "m/s", "km/h", "m/s|m/sn|metre/saniye|meters per second|metres per second|meter per second|m per second"),
    u(Speed, 1000.0, "km/sn", "km/s", "km/h", "km/s|km/sn|kilometre/saniye|kilometers per second|kilometres per second"),
    u(Speed, 0.44704, "mil/sa", "mph", "km/h", "mph|mil/saat|mil/sa|mi/h|miles per hour|mile per hour"),
    u(Speed, 1852.0 / 3600.0, "knot", "kn", "km/h", "knot|knots|kn|kt|kts|deniz mili/saat"),
    u(Speed, FOOT, "ft/sn", "ft/s", "m/s", "ft/s|ft/sn|feet per second|foot per second"),

    u(Time, 1e-3, "ms", "ms", "s", "ms|milisaniye|millisecond|milliseconds"),
    u(Time, 1.0, "sn", "s", "min", "sn|s|saniye|sec|secs|second|seconds"),
    u(Time, 60.0, "dk", "min", "h", "dk|dak|dakika|min|mins|minute|minutes"),
    u(Time, 3600.0, "saat", "h", "min", "saat|sa|h|hr|hrs|hour|hours"),
    u(Time, 86_400.0, "gün", "days", "h", "gun|day|days"),
    u(Time, 604_800.0, "hafta", "weeks", "day", "hafta|week|weeks|wk|wks"),
    u(Time, 2_629_746.0, "ay", "months", "day", "ay|month|months"),
    u(Time, 31_556_952.0, "yıl", "years", "day", "yil|sene|year|years|yr|yrs"),

    u(Data, 0.125, "bit", "bit", "byte", "bit|bits"),
    u(Data, 1.0, "bayt", "B", "kb", "byte|bytes|bayt|b"),
    u(Data, 1e3, "KB", "KB", "mb", "kb|kilobyte|kilobytes|kilobayt"),
    u(Data, 1e6, "MB", "MB", "gb", "mb|megabyte|megabytes|megabayt|mega"),
    u(Data, 1e9, "GB", "GB", "mb", "gb|gigabyte|gigabytes|gigabayt|giga"),
    u(Data, 1e12, "TB", "TB", "gb", "tb|terabyte|terabytes|terabayt|tera"),
    u(Data, 1e15, "PB", "PB", "tb", "pb|petabyte|petabytes|petabayt"),
    u(Data, KIB, "KiB", "KiB", "byte", "kib|kibibyte|kibibytes|kibibayt"),
    u(Data, KIB * KIB, "MiB", "MiB", "mb", "mib|mebibyte|mebibytes|mebibayt"),
    u(Data, KIB * KIB * KIB, "GiB", "GiB", "gb", "gib|gibibyte|gibibytes|gibibayt"),
    u(Data, KIB * KIB * KIB * KIB, "TiB", "TiB", "tb", "tib|tebibyte|tebibytes|tebibayt"),
    u(Data, 125.0, "kbit", "kbit", "kb", "kbit|kilobit|kilobits"),
    u(Data, 125e3, "Mbit", "Mbit", "mb", "mbit|megabit|megabits"),
    u(Data, 125e6, "Gbit", "Gbit", "mb", "gbit|gigabit|gigabits"),

    u(Rate, 0.125, "bit/sn", "bit/s", "kb/s", "bps|bit/s|bit/sn"),
    u(Rate, 125.0, "kbit/sn", "kbit/s", "kb/s", "kbps|kbit/s|kbit/sn"),
    u(Rate, 125e3, "Mbit/sn", "Mbit/s", "mb/s", "mbps|mbit/s|mbit/sn|megabit/saniye|megabits per second|megabit per second"),
    u(Rate, 125e6, "Gbit/sn", "Gbit/s", "mb/s", "gbps|gbit/s|gbit/sn|gigabits per second|gigabit per second"),
    u(Rate, 1e3, "KB/sn", "KB/s", "mb/s", "kb/s|kb/sn"),
    u(Rate, 1e6, "MB/sn", "MB/s", "mbps", "mb/s|mb/sn|megabytes per second|megabyte per second"),
    u(Rate, 1e9, "GB/sn", "GB/s", "gbps", "gb/s|gb/sn|gigabytes per second|gigabyte per second"),

    u(Energy, 1.0, "J", "J", "cal", "j|joule|joules|jul"),
    u(Energy, 1e3, "kJ", "kJ", "kcal", "kj|kilojoule|kilojoules|kilojul"),
    u(Energy, 1e6, "MJ", "MJ", "kwh", "mj|megajoule|megajoules|megajul"),
    u(Energy, 4.184, "cal", "cal", "j", "cal"),
    u(Energy, 4184.0, "kcal", "kcal", "kj", "kcal|kilokalori|kalori|kilocalorie|kilocalories|calorie|calories"),
    u(Energy, 3600.0, "Wh", "Wh", "kj", "wh|watt saat|watt hour|watt hours|vatsaat"),
    u(Energy, 3.6e6, "kWh", "kWh", "mj", "kwh|kilowatt saat|kilovat saat|kilovatsaat|kilowatt hour|kilowatt hours"),
    u(Energy, 1_055.055_852_62, "BTU", "BTU", "kj", "btu|btus"),
    u(Energy, 1.602_176_634e-19, "eV", "eV", "j", "ev|elektronvolt|electronvolt|electronvolts"),

    u(Power, 1.0, "W", "W", "hp", "w|watt|watts|vat"),
    u(Power, 1e3, "kW", "kW", "hp", "kw|kilowatt|kilowatts|kilovat"),
    u(Power, 1e6, "MW", "MW", "kw", "mw|megawatt|megawatts|megavat"),
    u(Power, 735.498_75, "BG", "PS", "kw", "bg|ps|beygir|beygir gucu|metric horsepower"),
    u(Power, 745.699_871_582_270_2, "hp", "hp", "kw", "hp|horsepower"),

    u(Pressure, 1.0, "Pa", "Pa", "kpa", "pa|pascal|pascals|paskal"),
    u(Pressure, 100.0, "hPa", "hPa", "mmhg", "hpa|hektopaskal|hectopascal|hectopascals|mbar|milibar|millibar|millibars"),
    u(Pressure, 1e3, "kPa", "kPa", "psi", "kpa|kilopaskal|kilopascal|kilopascals"),
    u(Pressure, 1e6, "MPa", "MPa", "bar", "mpa|megapaskal|megapascal|megapascals"),
    u(Pressure, 1e5, "bar", "bar", "psi", "bar|bars"),
    u(Pressure, 101_325.0, "atm", "atm", "bar", "atm|atmosfer|atmosphere|atmospheres"),
    u(Pressure, 6_894.757_293_168_361, "psi", "psi", "bar", "psi"),
    u(Pressure, 133.322_387_415, "mmHg", "mmHg", "hpa", "mmhg|torr|mm hg"),

    u(Angle, 1.0, "°", "°", "rad", "derece|°|deg|degree|degrees"),
    u(Angle, 180.0 / std::f64::consts::PI, "rad", "rad", "deg", "rad|radyan|radian|radians"),
    u(Angle, 0.9, "grad", "gon", "deg", "grad|gradyan|gradian|gradians|gon"),
    u(Angle, 1.0 / 60.0, "yay dakikası", "arcmin", "deg", "yay dakikasi|arcmin|arcminute|arcminutes"),
    u(Angle, 1.0 / 3600.0, "yay saniyesi", "arcsec", "deg", "yay saniyesi|arcsec|arcsecond|arcseconds"),
    u(Angle, 360.0, "tur", "turns", "deg", "tur|turn|turns|revolution|revolutions"),
];

pub fn named(name: &str) -> Option<&'static Unit> { UNITS.iter().find(|u| u.names.split('|').any(|n| n == name)) }

impl Unit {
    pub fn target(&self) -> Option<&'static Unit> { named(self.to) }
    pub fn sign(&self, turkish: bool) -> &'static str { if turkish { self.tr } else { self.en } }
    pub fn to_base(&self, v: f64) -> f64 { (v + self.shift) * self.factor }
    pub fn of_base(&self, v: f64) -> f64 { v / self.factor - self.shift }
}

/// "km'ye", "mile", "saatte": what Turkish hangs on a word.
const ENDINGS: [&str; 27] = ["yi", "yu", "ye", "ya", "de", "da", "te", "ta", "den", "dan", "ten", "tan", "nin", "nun", "in", "un", "ler", "lar", "si", "lik", "luk", "i", "u", "e", "a", "ini", "ine"];

/// The longest unit that begins at `i`, and where it ends.
pub fn read(t: &[Token], i: usize) -> Option<(usize, &'static Unit)> {
    let mut joined = String::new();
    let mut best = None;
    for j in i..t.len().min(i + 4) {
        let k = &t[j];
        // "m²", "m^2" and "m2" are one name; so are "km / h" and "km/h".
        let piece = match k.text.as_str() { "²" => "2", "³" => "3", s => s };
        if k.is("^") { continue; }
        if (k.digits() || matches!(k.text.as_str(), "²" | "³")) && !(j > i && matches!(piece, "2" | "3") && (k.glued || t[j - 1].is("^"))) { break; }
        if j > i && k.word() && !k.glued && t[j - 1].word() { joined.push(' '); }
        joined += piece;
        if let Some(u) = named(&joined) { best = Some((j + 1, exact(&t[i], u))); }
        else if k.word() && k.text.len() > 3 {
            let whole = joined.as_str();
            if let Some(u) = ENDINGS.iter().filter_map(|e| whole.strip_suffix(e)).filter(|s| s.len() >= 3).find_map(named) { best = Some((j + 1, u)); }
        }
    }
    let (mut j, u) = best?;
    // A foot or inch sign belongs to a number, not to the ending of a word: "5'i".
    if u.kind == Length && t[i].is("'") && t.get(i + 1).is_some_and(|n| n.word() && n.glued) { return None; }
    if t.get(j).is_some_and(|q| q.is("'") && q.glued) && t.get(j + 1).is_some_and(|e| e.glued && ENDINGS.contains(&e.text.as_str())) { j += 2; }
    // "B12", "km5": a name with a number, not a unit.
    if t.get(j).is_some_and(|n| n.glued && !matches!(n.text.as_str(), "=" | "?" | "." | "," | "-" | ">" | "→" | ")") && !(n.digits() && t[i].is("'"))) { return None; }
    Some((j, u))
}

/// "Mb" is a bit, "MB" and a hasty "mb" are bytes; the same before "/s".
fn exact(t: &Token, u: &'static Unit) -> &'static Unit {
    if !matches!(u.kind, Data | Rate) || t.raw.len() != 2 || !t.raw.ends_with('b') || !t.raw.starts_with(|c: char| c.is_ascii_uppercase()) { return u; }
    named(&format!("{}it{}", plain(t.raw), if u.kind == Rate { "/s" } else { "" })).unwrap_or(u)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_holds_together() {
        let mut all: Vec<&str> = UNITS.iter().flat_map(|u| u.names.split('|')).collect();
        for n in &all { assert_eq!(*n, plain(n), "names are kept without marks"); }
        for u in UNITS {
            let to = u.target().unwrap_or_else(|| panic!("{} -> {}", u.en, u.to));
            assert!(to.kind == u.kind && !std::ptr::eq(to, u), "{}", u.en);
        }
        let n = all.len();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), n, "a name stands for two units");
    }
}
