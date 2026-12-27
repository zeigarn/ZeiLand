// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! The pages of Windows Settings, so they can be found from the search field by the words people use for them.

use zei_core::text::{folded, score};

pub struct Page {
    /// "ms-settings:display"
    pub uri: &'static str,
    pub tr: &'static str,
    pub en: &'static str,
    /// Other words for it in both languages, split by commas.
    pub words: &'static str,
    /// Name of one of our icons (crates/gfx/src/icons.rs).
    pub icon: &'static str,
}

const fn p(uri: &'static str, tr: &'static str, en: &'static str, words: &'static str, icon: &'static str) -> Page { Page { uri, tr, en, words, icon } }

/// Addresses from Microsoft's list ("Launch Windows Settings", November 2026) that Windows 11 still opens.
pub static PAGES: &[Page] = &[
    // System
    p("ms-settings:", "Ayarlar", "Settings", "windows ayarları, denetim, windows settings, control panel, preferences", "GEAR_SIX"),
    p("ms-settings:display", "Ekran", "Display", "çözünürlük, parlaklık, ölçek, monitör, ikinci ekran, yenileme hızı, hertz, resolution, brightness, scale, monitor, refresh rate, second screen, rotate", "MONITOR"),
    p("ms-settings:nightlight", "Gece ışığı", "Night light", "mavi ışık, sarı ekran, göz, blue light, warm screen", "MOON"),
    p("ms-settings:display-advancedgraphics", "Grafik ayarları", "Graphics settings", "ekran kartı, gpu, performans, video card, graphics card, hardware acceleration, vrr", "GRAPHICS_CARD"),
    p("ms-settings:sound", "Ses", "Sound", "hoparlör, kulaklık, mikrofon, ses çıkışı, ses seviyesi, speaker, headphones, audio, volume, output, input", "SPEAKER_HIGH"),
    p("ms-settings:apps-volume", "Ses karıştırıcı", "Volume mixer", "uygulama sesi, app volume, mixer", "SLIDERS_HORIZONTAL"),
    p("ms-settings:sound-devices", "Ses cihazları", "All sound devices", "hoparlör, mikrofon, speakers, microphones, audio devices", "HEADPHONES"),
    p("ms-settings:notifications", "Bildirimler", "Notifications", "rahatsız etme, uyarılar, do not disturb, alerts, banners", "BELL"),
    p("ms-settings:quiethours", "Odaklanma", "Focus", "odak yardımı, rahatsız etme, focus assist, do not disturb, quiet hours", "MOON_STARS"),
    p("ms-settings:powersleep", "Güç ve uyku", "Power & sleep", "uyku, ekran kapanma, güç modu, sleep, screen off, power mode, hibernate", "POWER"),
    p("ms-settings:batterysaver", "Pil tasarrufu", "Battery saver", "pil, şarj, enerji tasarrufu, battery, energy saver, charge", "BATTERY_CHARGING"),
    p("ms-settings:energyrecommendations", "Enerji önerileri", "Energy recommendations", "tasarruf, karbon, carbon, save energy", "LEAF"),
    p("ms-settings:storagesense", "Depolama", "Storage", "disk alanı, yer aç, temizlik, disk space, free up space, cleanup", "HARD_DRIVE"),
    p("ms-settings:storagepolicies", "Depolama Algılayıcısı", "Storage Sense", "otomatik temizlik, geri dönüşüm kutusu, automatic cleanup, recycle bin", "BROOM"),
    p("ms-settings:storagerecommendations", "Temizleme önerileri", "Cleanup recommendations", "geçici dosyalar, büyük dosyalar, temporary files, large files, unused apps", "BROOM"),
    p("ms-settings:disksandvolumes", "Diskler ve birimler", "Disks & volumes", "bölüm, biçimlendir, sürücü harfi, partition, format, drive letter, ssd", "HARD_DRIVES"),
    p("ms-settings:savelocations", "Yeni içeriğin kaydedildiği yer", "Where new content is saved", "kayıt yeri, varsayılan klasör, save location, default folder", "FLOPPY_DISK"),
    p("ms-settings:crossdevice", "Yakın paylaşım", "Nearby sharing", "cihazlar arası, paylaş, share across devices, send files", "PAPER_PLANE_TILT"),
    p("ms-settings:multitasking", "Çoklu görevler", "Multitasking", "pencere yaslama, sanal masaüstü, alt tab, snap windows, virtual desktops", "SQUARES_FOUR"),
    p("ms-settings:activation", "Etkinleştirme", "Activation", "ürün anahtarı, lisans, product key, licence, license", "KEY"),
    p("ms-settings:troubleshoot", "Sorun gider", "Troubleshoot", "sorun giderici, düzelt, troubleshooter, fix problems, repair", "WRENCH"),
    p("ms-settings:recovery", "Kurtarma", "Recovery", "sıfırla, bilgisayarı sıfırla, gelişmiş başlangıç, reset this pc, advanced startup, go back", "ARROW_COUNTER_CLOCKWISE"),
    p("ms-settings:project", "Bu bilgisayara yansıtma", "Projecting to this PC", "kablosuz ekran, miracast, wireless display, cast", "SCREENCAST"),
    p("ms-settings:remotedesktop", "Uzak Masaüstü", "Remote Desktop", "uzaktan bağlan, rdp, remote connection", "DESKTOP"),
    p("ms-settings:clipboard", "Pano", "Clipboard", "kopyala yapıştır, pano geçmişi, copy paste, clipboard history", "CLIPBOARD"),
    p("ms-settings:optionalfeatures", "İsteğe bağlı özellikler", "Optional features", "özellik ekle, add a feature, openssh, wsl", "PLUS_CIRCLE"),
    p("ms-settings:developers", "Geliştiriciler için", "For developers", "geliştirici modu, terminal, sudo, developer mode", "COMMAND"),
    p("ms-settings:about", "Hakkında", "About", "bilgisayar adı, sistem bilgisi, işlemci, ram, windows sürümü, pc name, rename, system info, processor, windows version, specs", "INFO"),
    // Bluetooth and devices
    p("ms-settings:bluetooth", "Bluetooth", "Bluetooth", "kablosuz cihaz, eşleştir, bağlı cihazlar, pair, wireless device, connected devices", "BLUETOOTH"),
    p("ms-settings:printers", "Yazıcılar ve tarayıcılar", "Printers & scanners", "yazdır, printer, print, scan", "FILE_TEXT"),
    p("ms-settings:mobile-devices", "Mobil cihazlar", "Mobile devices", "telefon bağlantısı, android, iphone, phone link, your phone", "DEVICE_MOBILE"),
    p("ms-settings:camera", "Kameralar", "Cameras", "web kamerası, webcam", "CAMERA"),
    p("ms-settings:mousetouchpad", "Fare", "Mouse", "imleç hızı, kaydırma, sol tuş, pointer speed, scroll, mouse button", "MOUSE"),
    p("ms-settings:devices-touchpad", "Dokunmatik yüzey", "Touchpad", "dokunmatik fare, hareketler, trackpad, gestures", "HAND_TAP"),
    p("ms-settings:devices-touch", "Dokunma", "Touch", "dokunmatik ekran, touch screen, gestures", "HAND_TAP"),
    p("ms-settings:pen", "Kalem ve Windows Ink", "Pen & Windows Ink", "stylus, el yazısı, handwriting", "PENCIL_SIMPLE"),
    p("ms-settings:autoplay", "Otomatik Kullan", "AutoPlay", "usb takınca, bellek kartı, memory card, removable drive", "PLAY"),
    p("ms-settings:usb", "USB", "USB", "usb bildirimleri, usb notifications, ports", "USB"),
    // Network
    p("ms-settings:network-status", "Ağ ve İnternet", "Network & internet", "bağlantı, veri kullanımı, connection, data usage, online", "GLOBE"),
    p("ms-settings:network-wifi", "Wi-Fi", "Wi-Fi", "wifi, kablosuz ağ, internet, wireless network, wlan", "WIFI_HIGH"),
    p("ms-settings:network-wifisettings", "Bilinen ağları yönet", "Manage known networks", "wifi şifresi, kayıtlı ağlar, saved networks, forget network, wifi password", "WIFI_MEDIUM"),
    p("ms-settings:network-ethernet", "Ethernet", "Ethernet", "kablolu ağ, ip adresi, dns, wired network, ip address, lan", "NETWORK"),
    p("ms-settings:network-vpn", "VPN", "VPN", "sanal özel ağ, virtual private network", "SHIELD"),
    p("ms-settings:network-mobilehotspot", "Mobil etkin nokta", "Mobile hotspot", "internet paylaş, hotspot, share internet, tethering", "WIFI_HIGH"),
    p("ms-settings:network-airplanemode", "Uçak modu", "Airplane mode", "uçuş modu, flight mode, wireless off", "PAPER_PLANE_TILT"),
    p("ms-settings:network-proxy", "Ara sunucu", "Proxy", "proxy, vekil sunucu, proxy server", "NETWORK"),
    p("ms-settings:network-dialup", "Çevirmeli bağlantı", "Dial-up", "pppoe, modem, dial up", "PHONE"),
    p("ms-settings:network-advancedsettings", "Gelişmiş ağ ayarları", "Advanced network settings", "ağ bağdaştırıcıları, ağı sıfırla, network adapters, network reset", "SLIDERS"),
    // Personalization
    p("ms-settings:personalization", "Kişiselleştirme", "Personalization", "görünüm, appearance, customize, personalisation", "PALETTE"),
    p("ms-settings:personalization-background", "Arka plan", "Background", "duvar kağıdı, masaüstü resmi, wallpaper, desktop picture, slideshow", "IMAGE"),
    p("ms-settings:personalization-colors", "Renkler", "Colors", "koyu mod, karanlık tema, vurgu rengi, saydamlık, dark mode, light mode, accent color, transparency, colours", "PALETTE"),
    p("ms-settings:themes", "Temalar", "Themes", "tema, masaüstü simgeleri, imleç, theme, desktop icons", "PALETTE"),
    p("ms-settings:personalization-lighting", "Dinamik Aydınlatma", "Dynamic Lighting", "rgb, klavye ışığı, keyboard light, led", "LIGHTBULB"),
    p("ms-settings:lockscreen", "Kilit ekranı", "Lock screen", "ekran koruyucu, kilit resmi, screen saver, screen timeout", "LOCK_SIMPLE"),
    p("ms-settings:personalization-textinput", "Metin girişi", "Text input", "dokunmatik klavye, emoji paneli, touch keyboard, emoji panel", "KEYBOARD"),
    p("ms-settings:personalization-start", "Başlat menüsü", "Start menu", "başlangıç menüsü, önerilenler, start, recommended", "WINDOWS_LOGO"),
    p("ms-settings:taskbar", "Görev çubuğu", "Taskbar", "sistem tepsisi, simgeler, gizle, system tray, hide taskbar, widgets", "ROWS"),
    p("ms-settings:fonts", "Yazı tipleri", "Fonts", "font, yazı tipi yükle, install font, typeface", "TEXT_AA"),
    p("ms-settings:deviceusage", "Cihaz kullanımı", "Device usage", "kullanım amacı, oyun, okul, gaming, school, business", "LAPTOP"),
    // Apps
    p("ms-settings:appsfeatures", "Yüklü uygulamalar", "Installed apps", "program kaldır, uygulama sil, uninstall, remove program, apps and features", "STACK"),
    p("ms-settings:defaultapps", "Varsayılan uygulamalar", "Default apps", "varsayılan tarayıcı, dosya türü, default browser, file type, open with", "CHECK_CIRCLE"),
    p("ms-settings:startupapps", "Başlangıç uygulamaları", "Startup apps", "açılışta çalışan, otomatik başlat, run at startup, autostart, boot", "ROCKET_LAUNCH"),
    p("ms-settings:appsforwebsites", "Web siteleri için uygulamalar", "Apps for websites", "bağlantıları uygulamada aç, open links in app", "BROWSER"),
    p("ms-settings:videoplayback", "Video oynatma", "Video playback", "hdr, film, movies, streaming", "MONITOR_PLAY"),
    // Accounts
    p("ms-settings:yourinfo", "Bilgileriniz", "Your info", "profil resmi, hesap, microsoft hesabı, profile picture, account, microsoft account", "USER_CIRCLE"),
    p("ms-settings:signinoptions", "Oturum açma seçenekleri", "Sign-in options", "parola değiştir, pin, parmak izi, yüz tanıma, change password, windows hello, fingerprint, face, login", "KEY"),
    p("ms-settings:emailandaccounts", "E-posta ve hesaplar", "Email & accounts", "hesap ekle, mail, add account", "ENVELOPE_SIMPLE"),
    p("ms-settings:family-group", "Aile", "Family", "ebeveyn denetimi, çocuk, parental control, child, screen time", "HOUSE"),
    p("ms-settings:otherusers", "Diğer kullanıcılar", "Other users", "kullanıcı ekle, yerel hesap, add user, local account, guest", "USER"),
    p("ms-settings:sync", "Windows Yedekleme", "Windows Backup", "ayarları eşitle, yedek, onedrive, sync settings, back up", "CLOUD"),
    p("ms-settings:workplace", "İş veya okul erişimi", "Access work or school", "etki alanı, kurumsal, domain, organisation, organization", "PRESENTATION_CHART"),
    // Time and language
    p("ms-settings:dateandtime", "Tarih ve saat", "Date & time", "saat dilimi, saati ayarla, time zone, set clock, sync time", "CLOCK"),
    p("ms-settings:regionlanguage", "Dil ve bölge", "Language & region", "dil ekle, klavye düzeni, add language, keyboard layout, display language", "TRANSLATE"),
    p("ms-settings:regionformatting", "Bölge biçimi", "Regional format", "tarih biçimi, para birimi, date format, currency, first day of week", "GLOBE_SIMPLE"),
    p("ms-settings:typing", "Yazma", "Typing", "otomatik düzeltme, yazım, önerileri, autocorrect, spelling, suggestions", "KEYBOARD"),
    p("ms-settings:speech", "Konuşma", "Speech", "ses tanıma, metin okuma sesi, speech recognition, voice, text to speech", "MICROPHONE"),
    // Games
    p("ms-settings:gaming-gamebar", "Game Bar", "Game Bar", "oyun çubuğu, xbox, controller, kol", "GAME_CONTROLLER"),
    p("ms-settings:gaming-gamedvr", "Yakalamalar", "Captures", "ekran kaydı, oyun kaydı, screen recording, record game, clips", "VIDEO_CAMERA"),
    p("ms-settings:gaming-gamemode", "Oyun Modu", "Game Mode", "fps, performans, performance", "GAUGE"),
    // Accessibility
    p("ms-settings:easeofaccess-display", "Metin boyutu", "Text size", "yazıları büyüt, erişilebilirlik, bigger text, accessibility", "TEXT_AA"),
    p("ms-settings:easeofaccess-visualeffects", "Görsel efektler", "Visual effects", "animasyonları kapat, saydamlık, kaydırma çubuğu, animations, transparency, scrollbars", "SPARKLE"),
    p("ms-settings:easeofaccess-mousepointer", "Fare işaretçisi ve dokunma", "Mouse pointer & touch", "imleç boyutu, imleç rengi, cursor size, cursor color, pointer", "MOUSE"),
    p("ms-settings:easeofaccess-cursor", "Metin imleci", "Text cursor", "imleç kalınlığı, caret, cursor thickness", "TEXT_T"),
    p("ms-settings:easeofaccess-magnifier", "Büyüteç", "Magnifier", "yakınlaştır, zoom", "MAGNIFYING_GLASS"),
    p("ms-settings:easeofaccess-colorfilter", "Renk filtreleri", "Color filters", "renk körlüğü, gri tonlama, color blind, grayscale, colour filters", "EYEDROPPER"),
    p("ms-settings:easeofaccess-highcontrast", "Karşıtlık temaları", "Contrast themes", "yüksek karşıtlık, high contrast", "CIRCLE_HALF"),
    p("ms-settings:easeofaccess-narrator", "Ekran Okuyucusu", "Narrator", "sesli okuma, screen reader, read aloud", "CHAT_CIRCLE"),
    p("ms-settings:easeofaccess-audio", "Erişilebilirlik: Ses", "Accessibility: Audio", "mono ses, mono audio, flash screen", "SPEAKER_LOW"),
    p("ms-settings:easeofaccess-closedcaptioning", "Altyazılar", "Captions", "canlı altyazı, live captions, subtitles", "CHAT_CIRCLE"),
    p("ms-settings:easeofaccess-speechrecognition", "Sesle erişim", "Voice access", "sesli yazma, dikte, voice typing, dictation", "MICROPHONE"),
    p("ms-settings:easeofaccess-keyboard", "Klavye erişilebilirliği", "Accessibility: Keyboard", "yapışkan tuşlar, ekran klavyesi, print screen, sticky keys, on-screen keyboard, filter keys", "KEYBOARD"),
    p("ms-settings:easeofaccess-mouse", "Fare tuşları", "Mouse keys", "sayısal tuş takımı, numeric keypad", "NUMPAD"),
    // Privacy and security
    p("ms-settings:privacy", "Gizlilik ve güvenlik", "Privacy & security", "izinler, permissions, reklam kimliği, advertising id", "SHIELD_CHECK"),
    p("ms-settings:windowsdefender", "Windows Güvenliği", "Windows Security", "virüs, antivirüs, güvenlik duvarı, virus, antivirus, defender, firewall, malware", "SHIELD_CHECK"),
    p("ms-settings:findmydevice", "Cihazımı bul", "Find my device", "kayıp, çalıntı, lost, stolen", "LAPTOP"),
    p("ms-settings:deviceencryption", "Cihaz şifrelemesi", "Device encryption", "bitlocker, şifrele, encrypt", "LOCK"),
    p("ms-settings:privacy-location", "Konum izinleri", "Location permissions", "konum, gps, location services", "PUSH_PIN"),
    p("ms-settings:privacy-webcam", "Kamera izinleri", "Camera permissions", "kamera erişimi, camera access, webcam privacy", "CAMERA"),
    p("ms-settings:privacy-microphone", "Mikrofon izinleri", "Microphone permissions", "mikrofon erişimi, microphone access", "MICROPHONE"),
    p("ms-settings:privacy-notifications", "Bildirim izinleri", "Notification access", "bildirim erişimi, notification permissions", "NOTIFICATION"),
    p("ms-settings:privacy-feedback", "Tanılama ve geri bildirim", "Diagnostics & feedback", "telemetri, telemetry, diagnostic data", "GAUGE"),
    p("ms-settings:privacy-activityhistory", "Etkinlik geçmişi", "Activity history", "geçmişi temizle, clear history, timeline", "CLOCK_COUNTDOWN"),
    p("ms-settings:search", "Windows'ta arama", "Searching Windows", "dizin oluşturma, arama ayarları, indexing, search settings", "MAGNIFYING_GLASS"),
    p("ms-settings:search-permissions", "Arama izinleri", "Search permissions", "güvenli arama, arama geçmişi, safesearch, search history", "MAGNIFYING_GLASS"),
    // Update
    p("ms-settings:windowsupdate", "Windows Update", "Windows Update", "güncelleme, güncelleştirme, güncellemeleri denetle, updates, check for updates", "ARROWS_CLOCKWISE"),
    p("ms-settings:windowsupdate-history", "Güncelleştirme geçmişi", "Update history", "güncelleme kaldır, uninstall update, installed updates", "ARROW_COUNTER_CLOCKWISE"),
    p("ms-settings:windowsupdate-optionalupdates", "İsteğe bağlı güncelleştirmeler", "Optional updates", "sürücü güncelleme, driver updates", "DOWNLOAD_SIMPLE"),
    p("ms-settings:windowsupdate-options", "Gelişmiş güncelleştirme seçenekleri", "Advanced update options", "etkin saatler, yeniden başlatma, active hours, restart", "SLIDERS"),
    p("ms-settings:delivery-optimization", "Teslim iyileştirme", "Delivery Optimization", "indirme hızı, bant genişliği, download speed, bandwidth", "TRAY_ARROW_DOWN"),
    p("ms-settings:windowsinsider", "Windows Insider Programı", "Windows Insider Program", "beta, önizleme, preview builds, dev channel, canary", "ROCKET_LAUNCH"),
];

impl Page {
    pub fn title(&self, turkish: bool) -> &'static str { if turkish { self.tr } else { self.en } }

    /// How well `query` finds this page, on the scale of `zei_core::text::score`: its own title first, the title in the
    /// other language next, then the other words.
    fn score(&self, query: &str, turkish: bool) -> Option<f32> {
        let (own, other) = if turkish { (self.tr, self.en) } else { (self.en, self.tr) };
        let words = self.words.split(", ").filter_map(|w| score(query, w)).reduce(f32::max);
        [score(query, own), score(query, other).map(|s| s * 0.9), words.map(|s| s * 0.75)].into_iter().flatten().reduce(f32::max)
    }
}

/// The pages that fit, best first. "ayarlar", "ses ayarları" and "sound settings" find what "ses" and "sound" find.
pub fn find(query: &str, turkish: bool, max: usize) -> Vec<(f32, &'static Page)> {
    if query.len() > 200 { return vec![]; }
    let q = folded(query.trim());
    let bare = ["ayarlari", "ayarlar", "ayari", "ayar", "settings", "setting"].iter().find_map(|w| q.strip_suffix(w)).map_or(q.as_str(), str::trim_end);
    let q = if bare.is_empty() { q.as_str() } else { bare };
    // One letter would find half of the list.
    if q.chars().count() < 2 { return vec![]; }
    let mut out: Vec<(f32, &Page)> = PAGES.iter().filter_map(|p| Some((p.score(q, turkish)?, p))).collect();
    out.sort_by(|a, b| b.0.total_cmp(&a.0));
    out.truncate(max);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_is_whole() {
        let icons = include_str!("../../gfx/src/icons.rs");
        let mut uris = std::collections::HashSet::new();
        for p in PAGES {
            assert!(uris.insert(p.uri) && p.uri.starts_with("ms-settings:") && p.uri.bytes().all(|b| b.is_ascii_lowercase() || b"-:".contains(&b)), "{}", p.uri);
            assert!(icons.contains(&format!("pub const {}: char", p.icon)), "{} has no icon {}", p.uri, p.icon);
            assert!(!p.tr.is_empty() && !p.en.is_empty() && p.words.split(',').skip(1).all(|w| w.starts_with(' ') && w.len() > 2), "{}", p.uri);
            assert!(find(p.tr, true, 3).iter().any(|f| f.1.uri == p.uri) && find(p.en, false, 3).iter().any(|f| f.1.uri == p.uri), "{} is not found by its name", p.uri);
        }
        assert!((90..=120).contains(&PAGES.len()), "{}", PAGES.len());
    }

    #[test]
    fn found_by_the_words_people_use() {
        for (q, uri) in [("wifi", "network-wifi"), ("ses", "sound"), ("ses ayarları", "sound"), ("parlaklik", "display"), ("çözünürlük", "display"), ("dark mode", "personalization-colors"), ("koyu mod", "personalization-colors"), ("duvar kağıdı", "personalization-background"),
            ("güncelleme", "windowsupdate"), ("uninstall", "appsfeatures"), ("program kaldır", "appsfeatures"), ("bluetooth", "bluetooth"), ("startup", "startupapps"), ("saat dilimi", "dateandtime"), ("mouse", "mousetouchpad"), ("hotspot", "network-mobilehotspot"),
            ("pil", "batterysaver"), ("yazıcı", "printers"), ("firewall", "windowsdefender"), ("sound settings", "sound"), ("ayarlar", ""), ("vpn", "network-vpn"), ("fare", "mousetouchpad"), ("taskbar", "taskbar"), ("gece isigi", "nightlight")] {
            for turkish in [true, false] { assert_eq!(find(q, turkish, 1).first().map(|f| f.1.uri), Some(format!("ms-settings:{uri}").as_str()), "{q} {turkish}"); }
        }
        assert!(find("", true, 5).is_empty() && find("s", true, 5).is_empty() && find("qwxz", true, 5).is_empty());
        assert_eq!(find("ekran", true, 3).len(), 3);
    }
}
