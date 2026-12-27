// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
use zei_core::*;
use zei_gfx::*;

fn plain(shape: Shape) -> Glass {
    Glass { tint: CLEAR, saturation: 1.0, brightness: 1.0, blur: 0.0, thickness: 0.0, dispersion: 0.0, rim: 0.0, shadow: 0.0, inner: 0.0, adapt: 0.0, ..Glass::bar(shape, true) }
}

/// Glass without any effect must show exactly what is behind it, wherever it stands.
#[test]
fn flat_glass_is_invisible() {
    let gpu = Gpu::new(false).unwrap();
    let back = Backdrop::new(&gpu, 640, 400).unwrap();
    back.paint(|p| {
        for i in 0..20 { for j in 0..13 {
            p.fill(rect(i as f32 * 32.0, j as f32 * 32.0, 32.0, 32.0), Color::from_hsv(i as f32 / 20.0, j as f32 / 13.0, 0.9));
        } }
    }).unwrap();
    let behind = back.pixels().unwrap();
    let mut s = Surface::offscreen(&gpu, 200, 120).unwrap();
    s.frame(1.0, Some(&back), (130.0, 90.0), |p| p.glass(&plain(Shape::new(rect(20.0, 10.0, 160.0, 100.0), 20.0)))).unwrap();
    let seen = s.pixels().unwrap();
    for (x, y) in [(100, 60), (40, 40), (170, 100), (60, 14)] {
        let (a, b) = (seen.at(x, y), behind.at(x + 130, y + 90));
        assert!(a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 2), "at {x},{y}: {a:?} instead of {b:?}");
    }
    assert_eq!(seen.at(2, 2), [0; 4]);
}

#[test]
fn icons_of_every_face_are_in_the_fonts() {
    let gpu = Gpu::new(false).unwrap();
    for face in [Face::Icon, Face::IconBold, Face::IconFill] {
        let draw = |c: char| {
            let mut s = Surface::offscreen(&gpu, 40, 40).unwrap();
            s.frame(1.0, None, (0.0, 0.0), |p| p.icon(c, vec2(20.0, 20.0), 30.0, WHITE, face)).unwrap();
            s.pixels().unwrap().data
        };
        // A glyph a font lacks is drawn as the same box, whatever it is.
        assert!(draw(icon::GEAR) != draw(icon::BELL), "{face:?}");
        assert!(draw(icon::GEAR).iter().any(|v| *v > 200), "{face:?}");
    }
}
