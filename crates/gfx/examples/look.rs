// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! A picture of the glass over a wallpaper: cargo run -p zei-gfx --example look -- wallpaper.png out.png [dark|light]
use std::{path::Path, time::Instant};
use zei_core::*;
use zei_gfx::*;

fn main() -> Result<()> {
    let a: Vec<String> = std::env::args().collect();
    let dark = a.get(3).is_none_or(|t| t == "dark");
    let ink = if dark { WHITE } else { rgb(0x101014) };
    let gpu = Gpu::new(false)?;
    let (w, h) = (2560u32, 1440u32);
    let wall = decode(Path::new(&a[1]), 0)?;
    let k = (w as f32 / wall.w as f32).max(h as f32 / wall.h as f32);
    let place = Rect::centered(vec2(w as f32 / 2.0, h as f32 / 2.0), wall.w as f32 * k, wall.h as f32 * k);
    let back = Backdrop::new(&gpu, w, h)?;
    back.set_image(&wall, place, BLACK)?;
    let picture = gpu.image(&back.pixels()?)?;
    let mut s = Surface::offscreen(&gpu, w, h)?;
    let start = Instant::now();
    s.frame(1.0, Some(&back), (0.0, 0.0), |p| {
        p.image(&picture, rect(0.0, 0.0, w as f32, h as f32), 1.0, 0.0);
        let dock = rect(780.0, 1340.0, 1000.0, 84.0);
        p.glass(&Glass::bar(Shape::new(dock, 28.0), dark));
        for i in 0..13 {
            let r = rect(796.0 + i as f32 * 75.0, 1352.0, 60.0, 60.0);
            p.squircle_gradient(r, 14.0, Color::from_hsv(i as f32 / 13.0, 0.55, 1.0), Color::from_hsv(i as f32 / 13.0, 0.85, 0.85));
            p.icon([icon::FOLDER, icon::GLOBE, icon::MUSIC_NOTE, icon::GEAR, icon::CAMERA, icon::BELL, icon::MOON][i % 7], r.center(), 34.0, WHITE, Face::IconFill);
        }
        let cc = rect(2140.0, 60.0, 380.0, 560.0);
        p.glass(&Glass::panel(Shape::new(cc, 34.0), dark));
        for (i, (g, n)) in [(icon::WIFI_HIGH, "Wi-Fi"), (icon::BLUETOOTH, "Bluetooth"), (icon::MOON, "Odak"), (icon::SPEAKER_HIGH, "Ses")].iter().enumerate() {
            let r = rect(2156.0 + (i % 2) as f32 * 178.0, 76.0 + (i / 2) as f32 * 78.0, 170.0, 70.0);
            p.glass(&Glass::tile(Shape::new(r, 24.0), dark));
            p.circle(vec2(r.x + 36.0, r.cy()), 20.0, rgb(0x0A84FF));
            p.icon(*g, vec2(r.x + 36.0, r.cy()), 21.0, WHITE, Face::IconBold);
            p.text(n, rect(r.x + 66.0, r.y + 15.0, 96.0, 20.0), &TextStyle::new(14.0, 600).color(ink));
            p.text("Açık", rect(r.x + 66.0, r.y + 35.0, 96.0, 18.0), &TextStyle::new(12.0, 450).color(ink.alpha(0.6)));
        }
        // Clear drops, two of them melting together.
        let drops = Glass::bar(Shape::capsule(rect(1180.0, 640.0, 120.0, 120.0)), dark).with(Shape::capsule(rect(1310.0, 640.0, 220.0, 120.0))).blend(46.0).tint(CLEAR).blur(0.0);
        p.glass(&drops);
        p.glass(&Glass::bar(Shape::new(rect(780.0, 560.0, 340.0, 240.0), 60.0), dark).tint(CLEAR).blur(0.3));
        p.text("Liquid Glass", rect(780.0, 560.0, 340.0, 240.0), &TextStyle::new(34.0, 700).center().color(ink));
        p.text("20:52", rect(1180.0, 200.0, 420.0, 150.0), &TextStyle::new(120.0, 700).center().tabular());
    })?;
    save_png(&s.pixels()?, Path::new(&a[2]))?;
    println!("drawn in {:?}", start.elapsed());
    Ok(())
}
