// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Weather from Open-Meteo (open-meteo.com, no key, no account): the addresses to ask, and the answers read into plain
//! data. Coordinates leave this computer rounded to about a kilometre.

use crate::civil::{Date, LocalTime};
use serde::Deserialize;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sky { Clear, PartlyCloudy, Cloudy, Fog, Drizzle, FreezingRain, Rain, Snow, Showers, SnowShowers, Thunder, Hail, Unknown }

#[derive(Clone, PartialEq, Debug)]
pub struct Now { pub time: LocalTime, pub temperature: f32, pub feels_like: f32, pub humidity: f32, pub wind: f32, pub code: u8, pub day: bool }

#[derive(Clone, PartialEq, Debug)]
pub struct Hour { pub time: LocalTime, pub temperature: f32, /** Chance of rain in percent. */ pub rain: f32, pub code: u8, pub day: bool }

#[derive(Clone, PartialEq, Debug)]
pub struct Day { pub date: Date, pub min: f32, pub max: f32, pub rain: f32, pub code: u8, /** None where the sun does not rise. */ pub sunrise: Option<LocalTime>, pub sunset: Option<LocalTime> }

/// Times are those of the place, `offset` seconds east of Greenwich.
#[derive(Clone, PartialEq, Debug)]
pub struct Forecast { pub now: Now, /** Up to 24, from the current hour on. */ pub hours: Vec<Hour>, /** Up to 7, from today on. */ pub days: Vec<Day>, pub offset: i32, pub zone: String }

#[derive(Clone, PartialEq, Debug)]
pub struct Town { pub name: String, /** Province or state, may be empty. */ pub region: String, pub country: String, pub latitude: f64, pub longitude: f64, pub zone: String }

/// The kind of weather behind a WMO code (WW, table 4677, the part Open-Meteo uses).
pub fn sky(code: u8) -> Sky {
    match code {
        0 | 1 => Sky::Clear, 2 => Sky::PartlyCloudy, 3 => Sky::Cloudy, 45 | 48 => Sky::Fog, 51 | 53 | 55 => Sky::Drizzle, 56 | 57 | 66 | 67 => Sky::FreezingRain,
        61 | 63 | 65 => Sky::Rain, 71 | 73 | 75 | 77 => Sky::Snow, 80..=82 => Sky::Showers, 85 | 86 => Sky::SnowShowers, 95 => Sky::Thunder, 96 | 99 => Sky::Hail, _ => Sky::Unknown,
    }
}

/// "Parçalı bulutlu", "Light rain"
pub fn words(code: u8, turkish: bool) -> &'static str {
    let (tr, en) = match code {
        0 => ("Açık", "Clear"), 1 => ("Çoğunlukla açık", "Mostly clear"), 2 => ("Parçalı bulutlu", "Partly cloudy"), 3 => ("Kapalı", "Overcast"),
        45 => ("Sis", "Fog"), 48 => ("Kırağılı sis", "Rime fog"), 51 => ("Hafif çiseleme", "Light drizzle"), 53 => ("Çiseleme", "Drizzle"), 55 => ("Yoğun çiseleme", "Heavy drizzle"),
        56 => ("Dondurucu çiseleme", "Freezing drizzle"), 57 => ("Yoğun dondurucu çiseleme", "Heavy freezing drizzle"), 61 => ("Hafif yağmur", "Light rain"), 63 => ("Yağmur", "Rain"), 65 => ("Kuvvetli yağmur", "Heavy rain"),
        66 => ("Dondurucu yağmur", "Freezing rain"), 67 => ("Kuvvetli dondurucu yağmur", "Heavy freezing rain"), 71 => ("Hafif kar", "Light snow"), 73 => ("Kar", "Snow"), 75 => ("Yoğun kar", "Heavy snow"), 77 => ("Kar taneleri", "Snow grains"),
        80 => ("Hafif sağanak", "Light showers"), 81 => ("Sağanak", "Showers"), 82 => ("Şiddetli sağanak", "Violent showers"), 85 => ("Hafif kar sağanağı", "Light snow showers"), 86 => ("Yoğun kar sağanağı", "Heavy snow showers"),
        95 => ("Gök gürültülü fırtına", "Thunderstorm"), 96 => ("Dolulu fırtına", "Thunderstorm with hail"), 99 => ("Şiddetli dolulu fırtına", "Severe thunderstorm with hail"), _ => ("Bilinmiyor", "Unknown"),
    };
    if turkish { tr } else { en }
}

/// Which of our icons (crates/gfx/src/icons.rs) shows it.
pub fn icon(code: u8, day: bool) -> &'static str {
    match sky(code) {
        Sky::Clear => if day { "SUN" } else { "MOON_STARS" }, Sky::PartlyCloudy => if day { "CLOUD_SUN" } else { "CLOUD_MOON" }, Sky::Cloudy | Sky::Unknown => "CLOUD", Sky::Fog => "CLOUD_FOG",
        Sky::Drizzle | Sky::Rain | Sky::Showers | Sky::FreezingRain => "CLOUD_RAIN", Sky::Snow | Sky::SnowShowers => "CLOUD_SNOW", Sky::Thunder | Sky::Hail => "CLOUD_LIGHTNING",
    }
}

// ---- asking ----

/// Two decimals are about a kilometre: enough for the weather, not enough for a house.
fn coordinate(v: f64, max: f64) -> String {
    let v = if v.is_finite() { (v.clamp(-max, max) * 100.0).round() / 100.0 } else { 0.0 };
    format!("{:.2}", if v == 0.0 { 0.0 } else { v })
}

/// `imperial` asks for Fahrenheit and miles per hour instead of Celsius and km/h.
pub fn forecast_url(latitude: f64, longitude: f64, imperial: bool) -> String {
    let units = if imperial { "&temperature_unit=fahrenheit&wind_speed_unit=mph" } else { "" };
    format!("https://api.open-meteo.com/v1/forecast?latitude={}&longitude={}&current=temperature_2m,apparent_temperature,relative_humidity_2m,wind_speed_10m,weather_code,is_day\
        &hourly=temperature_2m,precipitation_probability,weather_code,is_day&daily=weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max,sunrise,sunset\
        &timezone=auto&forecast_days=7&forecast_hours=24{units}", coordinate(latitude, 90.0), coordinate(longitude, 180.0))
}

pub fn town_url(name: &str, turkish: bool) -> String {
    let mut q = String::new();
    for b in name.trim().chars().take(100).collect::<String>().bytes() { if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { q.push(b as char); } else { q += &format!("%{b:02X}"); } }
    format!("https://geocoding-api.open-meteo.com/v1/search?name={q}&count=8&language={}&format=json", if turkish { "tr" } else { "en" })
}

// ---- reading ----

type List<T> = Vec<Option<T>>;

#[derive(Deserialize)]
struct Raw { #[serde(default)] utc_offset_seconds: i32, #[serde(default)] timezone: String, current: RawNow, #[serde(default)] hourly: RawHours, #[serde(default)] daily: RawDays }
#[derive(Deserialize)]
struct RawNow { time: LocalTime, temperature_2m: f32, apparent_temperature: Option<f32>, relative_humidity_2m: Option<f32>, wind_speed_10m: Option<f32>, weather_code: Option<f32>, is_day: Option<f32> }
#[derive(Deserialize, Default)]
#[serde(default)]
struct RawHours { time: List<LocalTime>, temperature_2m: List<f32>, precipitation_probability: List<f32>, weather_code: List<f32>, is_day: List<f32> }
#[derive(Deserialize, Default)]
#[serde(default)]
struct RawDays { time: List<Date>, weather_code: List<f32>, temperature_2m_max: List<f32>, temperature_2m_min: List<f32>, precipitation_probability_max: List<f32>, sunrise: List<String>, sunset: List<String> }
#[derive(Deserialize)]
struct Refusal { reason: String }
#[derive(Deserialize)]
struct RawTowns { #[serde(default)] results: Vec<serde_json::Value> }
#[derive(Deserialize)]
struct RawTown { name: String, latitude: f64, longitude: f64, #[serde(default)] country: Option<String>, #[serde(default)] admin1: Option<String>, #[serde(default)] timezone: Option<String> }

/// 255 stands for a code that is missing.
fn code(v: Option<f32>) -> u8 { v.filter(|v| (0.0..=99.0).contains(v)).map_or(255, |v| v as u8) }

fn at<T: Clone>(list: &List<T>, i: usize) -> Option<T> { list.get(i).cloned().flatten() }

/// The error is the reason the service gave, or what is wrong with the text. Hours and days with holes are left out.
pub fn parse(json: &str) -> Result<Forecast, String> {
    if let Ok(r) = serde_json::from_str::<Refusal>(json) { return Err(r.reason); }
    let raw: Raw = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let c = raw.current;
    let now = Now { time: c.time, temperature: c.temperature_2m, feels_like: c.apparent_temperature.unwrap_or(c.temperature_2m), humidity: c.relative_humidity_2m.unwrap_or(0.0),
        wind: c.wind_speed_10m.unwrap_or(0.0), code: code(c.weather_code), day: c.is_day.is_none_or(|d| d > 0.5) };
    let h = &raw.hourly;
    let this_hour = LocalTime::new(now.time.date, now.time.hour(), 0);
    let hours = (0..h.time.len()).filter_map(|i| Some(Hour { time: at(&h.time, i)?, temperature: at(&h.temperature_2m, i)?, rain: at(&h.precipitation_probability, i).unwrap_or(0.0),
        code: code(at(&h.weather_code, i)), day: at(&h.is_day, i).is_none_or(|d| d > 0.5) })).filter(|h| h.time >= this_hour).take(24).collect();
    let d = &raw.daily;
    // Where the sun stays up or down the service writes the start of 1970.
    let sun = |list: &List<String>, i: usize| at(list, i).and_then(|s| LocalTime::parse(&s)).filter(|t| t.date.year() > 1970);
    let days = (0..d.time.len()).filter_map(|i| Some(Day { date: at(&d.time, i)?, min: at(&d.temperature_2m_min, i)?, max: at(&d.temperature_2m_max, i)?, rain: at(&d.precipitation_probability_max, i).unwrap_or(0.0),
        code: code(at(&d.weather_code, i)), sunrise: sun(&d.sunrise, i), sunset: sun(&d.sunset, i) })).filter(|d| d.date >= now.time.date).take(7).collect();
    Ok(Forecast { now, hours, days, offset: raw.utc_offset_seconds, zone: raw.timezone })
}

/// Places found by name, best first. No match is an empty list.
pub fn parse_towns(json: &str) -> Result<Vec<Town>, String> {
    if let Ok(r) = serde_json::from_str::<Refusal>(json) { return Err(r.reason); }
    let raw: RawTowns = serde_json::from_str(json).map_err(|e| e.to_string())?;
    Ok(raw.results.into_iter().filter_map(|v| serde_json::from_value::<RawTown>(v).ok()).take(20).map(|t| Town {
        region: t.admin1.filter(|r| *r != t.name).unwrap_or_default(), name: t.name, country: t.country.unwrap_or_default(), latitude: t.latitude, longitude: t.longitude, zone: t.timezone.unwrap_or_default(),
    }).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANSWER: &str = r#"{"latitude":41.0,"longitude":28.9375,"generationtime_ms":0.2,"utc_offset_seconds":10800,"timezone":"Europe/Istanbul","timezone_abbreviation":"GMT+3","elevation":39.0,
        "current_units":{"time":"iso8601","interval":"seconds","temperature_2m":"°C"},
        "current":{"time":"2026-12-26T14:15","interval":900,"temperature_2m":9.4,"apparent_temperature":6.8,"relative_humidity_2m":71,"wind_speed_10m":14.2,"weather_code":61,"is_day":1},
        "hourly":{"time":["2026-12-26T13:00","2026-12-26T14:00","2026-12-26T15:00","2026-12-26T16:00","2026-12-26T17:00"],"temperature_2m":[9.1,9.4,null,8.7,8.0],"precipitation_probability":[10,55,60,null,20],"weather_code":[3,61,61,2,0],"is_day":[1,1,1,1,0]},
        "daily":{"time":["2026-12-26","2026-12-27"],"weather_code":[61,3],"temperature_2m_max":[10.2,8.1],"temperature_2m_min":[5.5,4.0],"precipitation_probability_max":[60,5],"sunrise":["2026-12-26T08:26","1970-01-01T00:00"],"sunset":["2026-12-26T17:41","1970-01-01T00:00"]}}"#;

    #[test]
    fn reads_a_forecast() {
        let f = parse(ANSWER).unwrap();
        assert_eq!((f.now.temperature, f.now.feels_like, f.now.humidity, f.now.wind, f.now.code, f.now.day), (9.4, 6.8, 71.0, 14.2, 61, true));
        assert_eq!((f.offset, f.zone.as_str()), (10_800, "Europe/Istanbul"));
        // Two o'clock is still this hour, one o'clock is over, three has no temperature.
        assert_eq!(f.hours.iter().map(|h| (h.time.hour(), h.rain, h.day)).collect::<Vec<_>>(), [(14, 55.0, true), (16, 0.0, true), (17, 20.0, false)]);
        assert_eq!((f.days.len(), f.days[0].max, f.days[1].min), (2, 10.2, 4.0));
        assert_eq!((f.days[0].sunset.unwrap().clock(true), f.days[1].sunrise), ("17:41".into(), None));
        assert_eq!(parse(r#"{"error":true,"reason":"Latitude must be in range of -90 to 90"}"#), Err("Latitude must be in range of -90 to 90".into()));
        let bare = parse(r#"{"current":{"time":"2026-12-26T14:15","temperature_2m":1}}"#).unwrap();
        assert_eq!((bare.now.feels_like, bare.now.code, bare.hours.len()), (1.0, 255, 0));
        for bad in ["", "{}", "[]", "null", "<html>", r#"{"current":null}"#, r#"{"current":{"time":"x","temperature_2m":1}}"#] { assert!(parse(bad).is_err(), "{bad}"); }
        for end in (0..ANSWER.len()).filter(|e| ANSWER.is_char_boundary(*e)) { assert!(parse(&ANSWER[..end]).is_err()); }
    }

    #[test]
    fn finds_towns() {
        let json = r#"{"results":[{"id":745044,"name":"İstanbul","latitude":41.01384,"longitude":28.94966,"country_code":"TR","timezone":"Europe/Istanbul","country":"Türkiye","admin1":"İstanbul"},
            {"name":"Moda","latitude":40.9,"longitude":29.0,"admin1":"İstanbul"},{"name":"broken"}],"generationtime_ms":0.5}"#;
        let t = parse_towns(json).unwrap();
        assert_eq!(t.len(), 2);
        assert_eq!((t[0].name.as_str(), t[0].region.as_str(), t[0].country.as_str()), ("İstanbul", "", "Türkiye"));
        assert_eq!((t[1].region.as_str(), t[1].country.as_str()), ("İstanbul", ""));
        assert!(parse_towns(r#"{"generationtime_ms":0.5}"#).unwrap().is_empty() && parse_towns("nope").is_err());
    }

    #[test]
    fn asks_without_saying_where_exactly() {
        let u = forecast_url(41.013_84, -0.001, false);
        assert!(u.contains("latitude=41.01&longitude=0.00&") && !u.contains(' ') && !u.contains("fahrenheit"), "{u}");
        assert!(forecast_url(f64::NAN, 1e9, true).contains("latitude=0.00&longitude=180.00&") && forecast_url(0.0, 0.0, true).contains("mph"));
        assert!(town_url(" Şişli & co", true).contains("name=%C5%9Ei%C5%9Fli%20%26%20co&count=8&language=tr"));
    }

    #[test]
    fn every_code_has_words_and_an_icon() {
        for c in [0, 1, 2, 3, 45, 48, 51, 53, 55, 56, 57, 61, 63, 65, 66, 67, 71, 73, 75, 77, 80, 81, 82, 85, 86, 95, 96, 99] {
            assert!(sky(c) != Sky::Unknown && words(c, true) != "Bilinmiyor" && words(c, false) != "Unknown");
        }
        let known = include_str!("../../gfx/src/icons.rs");
        for c in 0..=255 { for day in [true, false] { assert!(known.contains(&format!("pub const {}: char", icon(c, day)))); } }
        assert_eq!((sky(255), words(4, false)), (Sky::Unknown, "Unknown"));
    }
}
