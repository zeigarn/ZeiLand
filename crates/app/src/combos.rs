// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Everything that can be done with a key, a corner of the screen or a word in the search: one list for all of them.
use zei_shell::keys::Combo;

use crate::{cx::Cx, tr};

pub struct Entry { pub id: &'static str, pub keys: &'static str, pub glyph: char, turkish: &'static str, english: &'static str, pub group: usize }
impl Entry { pub fn name(&self) -> &'static str { tr(self.turkish, self.english) } }

const fn e(id: &'static str, keys: &'static str, glyph: char, turkish: &'static str, english: &'static str, group: usize) -> Entry { Entry { id, keys, glyph, turkish, english, group } }

use zei_gfx::icon::*;
pub const ALL: &[Entry] = &[
    e("search", "Win+S", MAGNIFYING_GLASS, "Arama", "Search", 0),
    e("clipboard", "Win+V", CLIPBOARD_TEXT, "Pano", "Clipboard", 0),
    e("control", "Win+A", SLIDERS_HORIZONTAL, "Denetim merkezi", "Control centre", 0),
    e("centre", "Win+N", BELL, "Bildirimler ve takvim", "Notifications and calendar", 0),
    e("volumes", "Ctrl+Win+V", SPEAKER_HIGH, "Uygulamaların sesi", "Volume of each app", 0),
    e("tray", "Win+B", TRAY, "Arka plandaki programlar", "Programs in the background", 0),
    e("settings", "Shift+Win+I", GEAR_SIX, "ZeiLand ayarları", "ZeiLand settings", 0),
    e("guide", "Win+F1", KEYBOARD, "Bu liste", "This list", 0),
    e("overview", "Win+Tab", SQUARES_FOUR, "Bütün pencereler", "All windows", 1),
    e("app-windows", "Shift+Win+Tab", CARDS, "Bu uygulamanın pencereleri", "Windows of this app", 1),
    e("drawer", "Win+Backquote", ARROW_LINE_DOWN, "Çekmece", "Drawer", 1),
    e("arrange", "Shift+Win+A", LAYOUT, "Pencereleri yan yana diz", "Windows side by side", 1),
    e("reopen", "Shift+Win+Z", CLOCK_COUNTER_CLOCKWISE, "Son kapananı aç", "Open what was closed last", 1),
    e("screenshot", "PrintScreen", SELECTION, "Ekran görüntüsü", "Screenshot", 2),
    e("read-text", "Shift+Win+T", TEXT_T, "Ekrandaki metni kopyala", "Copy text from the screen", 2),
    e("colour", "Shift+Win+C", EYEDROPPER, "Ekrandan renk al", "Pick a colour from the screen", 2),
    e("symbols", "", SMILEY, "Emoji ve simgeler", "Emoji and symbols", 0),
    e("dark", "", CIRCLE_HALF, "Koyu / açık görünüm", "Dark / light mode", 2),
    e("night", "", SUN_HORIZON, "Gece ışığı", "Night light", 2),
    e("work", "", BRIEFCASE, "Çalışma modu", "Work scene", 2),
    e("game", "", GAME_CONTROLLER, "Oyun modu", "Game scene", 2),
    e("evening", "", MOON_STARS, "Akşam modu", "Evening scene", 2),
];

/// What Windows itself does with keys that stay its own, for the list that shows them all.
pub fn windows_own() -> [(&'static str, &'static str, usize); 12] {
    [("Win+E", tr("Dosyalar", "Files"), 0), ("Win+I", tr("Windows ayarları", "Windows settings"), 0), ("Win+R", tr("Çalıştır", "Run"), 0),
     ("Alt+Tab", tr("Pencere değiştir", "Switch windows"), 1), ("Win+←↑→↓", tr("Pencereyi yerleştir", "Snap the window"), 1), ("Win+Z", tr("Yerleşim seç", "Choose a layout"), 1), ("Win+D", tr("Masaüstünü göster", "Show the desktop"), 1), ("Ctrl+Win+← →", tr("Masaüstü değiştir", "Switch desktops"), 1),
     ("Win+.", tr("Emoji ve simgeler", "Emoji and symbols"), 2), ("Win+P", tr("Ekranı yansıt", "Project the screen"), 2), ("Win+L", tr("Kilitle", "Lock"), 2), ("Ctrl+Shift+Esc", tr("Görev yöneticisi", "Task manager"), 2)]
}
pub fn group(i: usize) -> &'static str { [tr("Aç", "Open"), tr("Pencereler", "Windows"), tr("Araçlar", "Tools")][i.min(2)] }

/// The combination in use for something; None when it has none.
pub fn of(cx: &Cx, id: &str) -> Option<Combo> {
    let text = match cx.settings.keys.get(id) { Some(k) => k.as_str(), None => ALL.iter().find(|e| e.id == id)?.keys };
    Combo::parse(text)
}

/// Every combination in use, and what it does.
pub fn table(cx: &Cx) -> Vec<(Combo, &'static str)> {
    let mut all: Vec<(Combo, &'static str)> = ALL.iter().filter_map(|e| Some((of(cx, e.id)?, e.id))).collect();
    // Windows has two ways to these; both lead here as long as ours has not been given away.
    for (keys, id) in [("Win+Q", "search"), ("Shift+Win+S", "screenshot")] {
        if let Some(c) = Combo::parse(keys) && of(cx, id).is_some() && !all.iter().any(|x| x.0 == c) { all.push((c, id)); }
    }
    all
}

/// The word for a key as it stands on the keyboard.
pub fn shown(name: &str) -> String {
    name.split('+').map(|k| match k {
        "Backquote" => "\"", "Period" => ".", "Comma" => ",", "Plus" => "+", "Minus" => "-", "Left" => "←", "Right" => "→", "Up" => "↑", "Down" => "↓",
        "Space" => tr("Boşluk", "Space"), k => k,
    }).collect::<Vec<_>>().join("+")
}
