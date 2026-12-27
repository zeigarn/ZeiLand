// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! The always-on display: a large clock on a black screen, with what is playing, a running timer and the lights.
use std::time::Instant;

use zei_audio::PlayerCommand;
use zei_core::*;
use zei_gfx::{Face, TextStyle, icon};

use crate::{cx::{Cx, Room, View}, time, tr, ui::{Ui, id}, widgets::*};

pub struct Aod { pub born: Instant, pub ends_by_input: bool, last: Option<Instant> }
impl Aod { pub fn new(ends_by_input: bool) -> Aod { Aod { born: Instant::now(), ends_by_input, last: None } } }

/// Full-screen, these show a film without telling Windows.
/// Programs that show pages: they are no game however much of the screen they fill.
pub const PAGES: [&str; 14] = ["brave", "chrome", "msedge", "firefox", "opera", "vivaldi", "arc", "zen", "librewolf", "waterfox", "chromium", "thorium", "floorp", "palemoon"];
pub const FILM: [&str; 14] = ["vlc", "mpc-hc", "mpc-hc64", "mpc-be", "mpc-be64", "potplayer", "potplayer64", "potplayermini", "potplayermini64", "mpv", "kmplayer", "gom", "smplayer", "wmplayer"];

impl View for Aod {
    fn live(&self, _: &Cx) -> bool { false }

    fn draw(&mut self, ui: &mut Ui, cx: &mut Cx, room: Room) -> Option<Rect> {
        let now = time::now();
        cx.redraw_in(now.ms_to_next(false));
        let come = ui.spring_from(id("come"), 0.0, 1.0, motion::Feel::new(0.9, 1.0));
        ui.fill(room.all(), BLACK.alpha(come));
        let t = ui.touch(id("screen"), room.all());
        if t.click {
            // Shown always, it is put away with a double click.
            if self.last.replace(Instant::now()).is_some_and(|l| l.elapsed().as_millis() < 500) && !self.ends_by_input { cx.settings.aod_enabled = false; cx.save(); }
        }
        ui.fade(come);
        // A few pixels aside every minute, so that nothing burns in.
        let step = (now.hour * 60 + now.minute) as f32;
        ui.translate((step * 7.0) % 48.0 - 24.0, (step * 5.0) % 30.0 - 15.0);
        let set = cx.settings.clone();
        let k = (room.h / 1080.0).clamp(0.6, 1.6);
        let mid = room.w / 2.0;
        let mut y = room.h * 0.30;
        let ink = CREAM.alpha(0.86);
        let soft = CREAM.alpha(0.5);
        if set.aod_clock { ui.rolling(id("aod clock"), &now.clock(false), rect(0.0, y, room.w, 220.0 * k), &TextStyle::new(210.0 * k, 300).own().tabular().center().color(ink)); y += 224.0 * k; }
        if set.aod_date { ui.text(&now.date_long(), rect(0.0, y, room.w, 36.0 * k), &TextStyle::new(24.0 * k, 500).center().color(soft)); y += 72.0 * k; }
        if set.aod_timer && let Some(t) = cx.services.timer {
            ui.icon(icon::TIMER, vec2(mid - 54.0 * k, y + 20.0 * k), 28.0 * k, ORANGE.fade(0.9), Face::IconFill);
            ui.text(&t.text(), rect(mid - 30.0 * k, y, 200.0, 40.0 * k), &TextStyle::new(29.0 * k, 700).own().tabular().color(ORANGE.fade(0.9)));
            if !t.paused { cx.redraw_in(1000); }
            y += 66.0 * k;
        }
        if set.aod_media && let Some(p) = cx.services.player.clone() {
            let w = ui.measure(&p.title, &TextStyle::new(19.0 * k, 620)).x.max(ui.measure(&p.artist, &TextStyle::new(15.0 * k, 480)).x).min(380.0 * k);
            let (art, all) = (68.0 * k, 68.0 * k + 18.0 * k + w + 64.0 * k);
            let x = mid - all / 2.0;
            if let Some((img, _)) = crate::island::cover(cx, &p) { ui.image_cover(&img, rect(x, y, art, art), 0.8, 15.0 * k); } else { ui.round(rect(x, y, art, art), 15.0 * k, CREAM.alpha(0.1)); }
            ui.text(&p.title, rect(x + art + 18.0 * k, y + 10.0 * k, w + 4.0, 24.0 * k), &TextStyle::new(19.0 * k, 620).color(ink));
            ui.text(&p.artist, rect(x + art + 18.0 * k, y + 36.0 * k, w + 4.0, 20.0 * k), &TextStyle::new(15.0 * k, 480).color(soft));
            let dark = std::mem::replace(&mut ui.dark, true);
            if plain_button(ui, id("play"), vec2(x + all - 22.0 * k, y + art / 2.0), 32.0 * k, if p.playing { icon::PAUSE } else { icon::PLAY }, Face::IconFill).click { cx.services.play(PlayerCommand::PlayPause); }
            ui.dark = dark;
            y += art + 34.0 * k;
        }
        let mut signs: Vec<(char, String, Color)> = vec![];
        let p = cx.services.power;
        if set.aod_battery && p.battery { signs.push((if p.mains { icon::BATTERY_CHARGING } else { icon::LIGHTNING }, format!("%{}", p.percent), if p.mains { GREEN } else if p.percent <= 20 { RED } else { soft })); }
        if set.aod_privacy {
            if !cx.services.privacy.microphone.is_empty() { signs.push((icon::MICROPHONE, String::new(), ORANGE)); }
            if !cx.services.privacy.camera.is_empty() { signs.push((icon::VIDEO_CAMERA, String::new(), GREEN)); }
        }
        let mut x = mid - signs.len() as f32 * 40.0 * k + 40.0 * k;
        for (g, text, c) in signs {
            ui.icon(g, vec2(x - if text.is_empty() { 0.0 } else { 18.0 * k }, y + 14.0 * k), 24.0 * k, c.fade(0.9), Face::IconFill);
            if !text.is_empty() { ui.text(&text, rect(x, y, 70.0 * k, 28.0 * k), &TextStyle::new(17.0 * k, 560).color(c)); }
            x += 80.0 * k;
        }
        // How to leave, for the first few seconds.
        let since = self.born.elapsed().as_secs_f32();
        if since < 5.0 {
            ui.fade((5.0 - since).min(1.0));
            ui.text(if self.ends_by_input { tr("Fareyi oynatınca kapanır", "Move the mouse to close") } else { tr("Kapatmak için çift tıkla", "Double-click to close") }, rect(0.0, room.h - 90.0 * k, room.w, 24.0), &TextStyle::new(14.0 * k, 480).center().color(CREAM.alpha(0.4)));
            cx.redraw_in(if since < 4.0 { ((4.0 - since) * 1000.0) as u64 } else { 40 });
        }
        None
    }
}
