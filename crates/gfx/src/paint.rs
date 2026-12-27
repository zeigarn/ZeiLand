// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
use std::marker::PhantomData;

use windows::{
    Win32::Graphics::{Direct2D::{Common::*, *}, DirectWrite::{DWRITE_HIT_TEST_METRICS, DWRITE_TEXT_METRICS}},
    core::Result,
};
use windows_numerics::{Matrix3x2, Vector2};
use zei_core::{Color, Rect, Vec2, rect, vec2};

use crate::{Align, Face, Glass, Gpu, Image, TextStyle};

pub(crate) struct Layer { pub glass: Vec<Glass>, pub list: Option<ID2D1CommandList> }

#[derive(Clone, Copy)]
struct State { scale: f32, dx: f32, dy: f32, alpha: f32 }

/// A clip in effect, with the scaling it was made in: a piece of glass in between interrupts the drawing, and then all
/// of them are set again.
#[derive(Clone, Copy)]
struct Clip { r: Rect, round: Option<f32>, state: State }

/// Draws in design units. Glass goes under everything drawn after it and over everything drawn before.
pub struct Painter<'a> {
    gpu: Gpu,
    layers: Vec<Layer>,
    list: Option<ID2D1CommandList>,
    drawn: bool,
    state: State,
    stack: Vec<State>,
    clips: Vec<Clip>,
    _frame: PhantomData<&'a ()>,
}

fn d2d_rect(r: Rect) -> D2D_RECT_F { D2D_RECT_F { left: r.x, top: r.y, right: r.right(), bottom: r.bottom() } }

impl Painter<'_> {
    pub(crate) fn new(gpu: &Gpu, scale: f32) -> Result<Painter<'static>> {
        let mut p = Painter {
            gpu: gpu.clone(), layers: vec![], list: None, drawn: false, state: State { scale, dx: 0.0, dy: 0.0, alpha: 1.0 },
            stack: vec![], clips: vec![], _frame: PhantomData,
        };
        p.open()?;
        Ok(p)
    }

    fn open(&mut self) -> Result<()> {
        unsafe {
            let d = &self.gpu.0.d2d;
            let list = d.CreateCommandList()?;
            d.SetTarget(&list);
            d.BeginDraw();
            self.list = Some(list);
        }
        self.drawn = false;
        for c in self.clips.clone() { self.set_clip(&c); }
        self.apply();
        Ok(())
    }

    fn close(&mut self) -> Result<()> {
        unsafe {
            let d = &self.gpu.0.d2d;
            for c in self.clips.iter().rev() { if c.round.is_some() { d.PopLayer(); } else { d.PopAxisAlignedClip(); } }
            let result = d.EndDraw(None, None);
            d.SetTarget(None);
            result?;
            if let Some(list) = self.list.take() {
                list.Close()?;
                if self.drawn {
                    match self.layers.last_mut() {
                        Some(l) if l.list.is_none() => l.list = Some(list),
                        _ => self.layers.push(Layer { glass: vec![], list: Some(list) }),
                    }
                }
            }
        }
        Ok(())
    }

    pub(crate) fn finish(mut self) -> Result<Vec<Layer>> {
        debug_assert!(self.clips.is_empty());
        self.close()?;
        Ok(std::mem::take(&mut self.layers))
    }

    fn apply(&self) {
        let s = self.state;
        unsafe { self.gpu.0.d2d.SetTransform(&Matrix3x2 { M11: s.scale, M12: 0.0, M21: 0.0, M22: s.scale, M31: s.dx, M32: s.dy }) };
    }

    fn brush(&mut self, c: Color) -> ID2D1SolidColorBrush {
        self.drawn = true;
        let b = self.gpu.0.brush.clone();
        unsafe { b.SetColor(&D2D1_COLOR_F { r: c.r, g: c.g, b: c.b, a: c.a * self.state.alpha }) };
        b
    }

    pub fn gpu(&self) -> &Gpu { &self.gpu }
    /// Pixels per design unit, with every scaling in effect.
    pub fn scale(&self) -> f32 { self.state.scale }
    pub fn alpha(&self) -> f32 { self.state.alpha }
    pub fn to_px(&self, r: Rect) -> Rect { r.times(self.state.scale).offset(self.state.dx, self.state.dy) }
    pub fn from_px(&self, p: Vec2) -> Vec2 { vec2((p.x - self.state.dx) / self.state.scale, (p.y - self.state.dy) / self.state.scale) }

    // ---- Groups ----

    pub fn save(&mut self) { self.stack.push(self.state); }
    pub fn restore(&mut self) { if let Some(s) = self.stack.pop() { self.state = s; self.apply(); } }
    pub fn translate(&mut self, dx: f32, dy: f32) {
        self.state.dx += dx * self.state.scale;
        self.state.dy += dy * self.state.scale;
        self.apply();
    }
    /// Scales about a point.
    pub fn zoom(&mut self, about: Vec2, k: f32) {
        self.translate(about.x * (1.0 - k), about.y * (1.0 - k));
        self.state.scale *= k;
        self.apply();
    }
    /// Everything from here on (until `restore`) is drawn larger, from the point that is the origin now.
    pub fn enlarge(&mut self, k: f32) { self.state.scale *= k; self.apply(); }
    /// Whatever was faded so far: from here on (until `restore`) nothing is.
    pub fn unfaded(&mut self) { self.state.alpha = 1.0; }
    pub fn fade(&mut self, k: f32) { self.state.alpha *= k.clamp(0.0, 1.0); }

    pub fn clip(&mut self, r: Rect) {
        let c = Clip { r, round: None, state: self.state };
        self.set_clip(&c);
        self.clips.push(c);
    }
    pub fn unclip(&mut self) { if self.clips.pop().is_some() { unsafe { self.gpu.0.d2d.PopAxisAlignedClip() }; } }
    fn set_clip(&self, c: &Clip) {
        let s = c.state;
        unsafe { self.gpu.0.d2d.SetTransform(&Matrix3x2 { M11: s.scale, M12: 0.0, M21: 0.0, M22: s.scale, M31: s.dx, M32: s.dy }) };
        match c.round {
            None => unsafe { self.gpu.0.d2d.PushAxisAlignedClip(&d2d_rect(c.r), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE) },
            Some(radius) => self.clip_layer(c.r, radius),
        }
    }
    /// Clips to rounded corners; dearer than `clip`, for scrolling lists and pictures inside panels.
    pub fn clip_round(&mut self, r: Rect, radius: f32) {
        let c = Clip { r, round: Some(radius), state: self.state };
        self.set_clip(&c);
        self.clips.push(c);
    }
    fn clip_layer(&self, r: Rect, radius: f32) {
        unsafe {
            let mask = self.gpu.0.d2d_factory.CreateRoundedRectangleGeometry(&rounded(r, radius)).ok().and_then(|g| windows::core::Interface::cast::<ID2D1Geometry>(&g).ok());
            let params = D2D1_LAYER_PARAMETERS1 {
                contentBounds: d2d_rect(r), geometricMask: std::mem::ManuallyDrop::new(mask), maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: Matrix3x2::identity(), opacity: 1.0, opacityBrush: std::mem::ManuallyDrop::new(None), layerOptions: D2D1_LAYER_OPTIONS1_NONE,
            };
            self.gpu.0.d2d.PushLayer(&params, None);
            drop(std::mem::ManuallyDrop::into_inner(params.geometricMask));
        }
    }
    pub fn unclip_round(&mut self) { if self.clips.pop().is_some() { unsafe { self.gpu.0.d2d.PopLayer() }; } }

    // ---- Glass ----

    /// Drawn by itself, between what was drawn before and after. Clips cut it too, though without their round corners.
    pub fn glass(&mut self, g: &Glass) {
        if self.drawn {
            if self.close().is_err() || self.open().is_err() { return; }
        }
        let s = self.state;
        let mut g = g.clone();
        for c in &self.clips { let r = c.r.times(c.state.scale).offset(c.state.dx, c.state.dy); g.clip = Some(g.clip.map_or(r, |o| o.intersect(&r))); }
        g.opacity *= s.alpha;
        if g.opacity <= 0.002 { return; }
        for shape in &mut g.shapes {
            shape.rect = shape.rect.times(s.scale).offset(s.dx, s.dy);
            shape.radius *= s.scale;
        }
        for v in [&mut g.blend, &mut g.bezel, &mut g.thickness, &mut g.rim_width, &mut g.shadow_soft, &mut g.shadow_down] { *v *= s.scale; }
        g.blur += s.scale.max(0.2).log2();
        if let Some((at, radius, _)) = &mut g.glow { *at = vec2(at.x * s.scale + s.dx, at.y * s.scale + s.dy); *radius *= s.scale; }
        match self.layers.last_mut() {
            Some(l) if l.list.is_none() => l.glass.push(g),
            _ => self.layers.push(Layer { glass: vec![g], list: None }),
        }
    }

    // ---- Shapes ----

    pub fn fill(&mut self, r: Rect, c: Color) {
        let b = self.brush(c);
        unsafe { self.gpu.0.d2d.FillRectangle(&d2d_rect(r), &b) };
    }
    pub fn round(&mut self, r: Rect, radius: f32, c: Color) {
        let b = self.brush(c);
        unsafe { self.gpu.0.d2d.FillRoundedRectangle(&rounded(r, radius), &b) };
    }
    pub fn round_line(&mut self, r: Rect, radius: f32, width: f32, c: Color) {
        let b = self.brush(c);
        unsafe { self.gpu.0.d2d.DrawRoundedRectangle(&rounded(r.inset(width / 2.0), radius - width / 2.0), &b, width, None) };
    }
    pub fn circle(&mut self, at: Vec2, radius: f32, c: Color) {
        let b = self.brush(c);
        unsafe { self.gpu.0.d2d.FillEllipse(&D2D1_ELLIPSE { point: v(at), radiusX: radius, radiusY: radius }, &b) };
    }
    pub fn ring(&mut self, at: Vec2, radius: f32, width: f32, c: Color) {
        let b = self.brush(c);
        unsafe { self.gpu.0.d2d.DrawEllipse(&D2D1_ELLIPSE { point: v(at), radiusX: radius, radiusY: radius }, &b, width, None) };
    }
    pub fn line(&mut self, a: Vec2, z: Vec2, width: f32, c: Color) {
        let b = self.brush(c);
        unsafe { self.gpu.0.d2d.DrawLine(v(a), v(z), &b, width, &self.gpu.0.round_caps) };
    }
    /// Part of a ring, clockwise from the top; `from` and `to` are turns (0..1).
    pub fn arc(&mut self, at: Vec2, radius: f32, width: f32, from: f32, to: f32, c: Color) {
        let sweep = (to - from).clamp(0.0, 1.0);
        if sweep >= 0.9995 { return self.ring(at, radius, width, c); }
        if sweep <= 0.0005 { return; }
        let point = |t: f32| { let (s, k) = (t * std::f32::consts::TAU).sin_cos(); vec2(at.x + s * radius, at.y - k * radius) };
        let _ = self.path(&[Seg::Move(point(from)), Seg::Arc(point(to), radius, sweep > 0.5)], false, Some(width), c);
    }
    /// The colours of a light at `at` that ends at `reach`; every distance on the way there has its colour.
    fn light(&mut self, at: Vec2, reach: f32, colours: &[(f32, Color)]) -> Option<ID2D1RadialGradientBrush> {
        self.drawn = true;
        let a = self.state.alpha;
        let stops: Vec<D2D1_GRADIENT_STOP> = colours.iter().map(|(position, c)| D2D1_GRADIENT_STOP { position: *position, color: D2D1_COLOR_F { r: c.r, g: c.g, b: c.b, a: c.a * a } }).collect();
        unsafe {
            let d = self.gpu.0.d2d.clone();
            let stops = windows::core::Interface::cast::<ID2D1RenderTarget>(&d).and_then(|t| t.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)).ok()?;
            d.CreateRadialGradientBrush(&D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES { center: v(at), gradientOriginOffset: Vector2 { X: 0.0, Y: 0.0 }, radiusX: reach, radiusY: reach }, None, &stops).ok()
        }
    }
    /// A soft light on a tile.
    pub fn glow(&mut self, at: Vec2, reach: f32, c: Color, tile: Rect, radius: f32) {
        let fall: Vec<(f32, Color)> = (0..=8).map(|i| { let k = i as f32 / 8.0; (k, c.fade((1.0 - k) * (1.0 - k) * (1.0 + 2.0 * k))) }).collect();
        let Some(brush) = self.light(at, reach, &fall) else { return };
        if let Ok(g) = self.geometry(&squircle(tile, radius), true, true) { unsafe { self.gpu.0.d2d.FillGeometry(&g, &brush, None) } }
    }
    /// A piece of a ring as `arc` draws it: `near` beside a light at `lamp`, and `c` from `reach` on.
    #[allow(clippy::too_many_arguments)]
    pub fn arc_lit(&mut self, at: Vec2, radius: f32, width: f32, from: f32, to: f32, c: Color, near: Color, lamp: Vec2, reach: f32) {
        let sweep = (to - from).clamp(0.0, 0.9995);
        if sweep <= 0.0005 { return; }
        let point = |t: f32| { let (s, k) = (t * std::f32::consts::TAU).sin_cos(); vec2(at.x + s * radius, at.y - k * radius) };
        let fall: Vec<(f32, Color)> = (0..=6).map(|i| { let k = i as f32 / 6.0; (k, near.mix(c, k * k * (3.0 - 2.0 * k))) }).collect();
        let Some(brush) = self.light(lamp, reach, &fall) else { return };
        let segments = [Seg::Move(point(from)), Seg::Arc(point(to), radius, sweep > 0.5)];
        if let Ok(g) = self.geometry(&segments, false, false) { unsafe { self.gpu.0.d2d.DrawGeometry(&g, &brush, width, &self.gpu.0.round_caps) } }
    }

    /// A path of lines and curves, filled or drawn as a line of the given width.
    pub fn path(&mut self, segments: &[Seg], closed: bool, line: Option<f32>, c: Color) -> Result<()> {
        let g = self.geometry(segments, closed, line.is_none())?;
        let b = self.brush(c);
        unsafe {
            match line {
                Some(w) => self.gpu.0.d2d.DrawGeometry(&g, &b, w, &self.gpu.0.round_caps),
                None => self.gpu.0.d2d.FillGeometry(&g, &b, None),
            }
        }
        Ok(())
    }
    /// The continuous-corner shape Apple's icons and panels have.
    pub fn squircle(&mut self, r: Rect, radius: f32, c: Color) { let _ = self.path(&squircle(r, radius), true, None, c); }

    /// Top to bottom.
    pub fn gradient(&mut self, r: Rect, radius: f32, top: Color, bottom: Color) {
        self.gradient_shape(r, top, bottom, None, radius);
    }
    pub fn squircle_gradient(&mut self, r: Rect, radius: f32, top: Color, bottom: Color) {
        self.gradient_shape(r, top, bottom, Some(squircle(r, radius)), radius);
    }
    fn gradient_shape(&mut self, r: Rect, top: Color, bottom: Color, shape: Option<Vec<Seg>>, radius: f32) {
        self.drawn = true;
        let stop = |position: f32, c: Color, a: f32| D2D1_GRADIENT_STOP { position, color: D2D1_COLOR_F { r: c.r, g: c.g, b: c.b, a: c.a * a } };
        let a = self.state.alpha;
        unsafe {
            let d = self.gpu.0.d2d.clone();
            let Ok(stops) = windows::core::Interface::cast::<ID2D1RenderTarget>(&d).and_then(|t| t.CreateGradientStopCollection(
                &[stop(0.0, top, a), stop(1.0, bottom, a)], D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)) else { return };
            let Ok(brush) = d.CreateLinearGradientBrush(&D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: Vector2 { X: r.x, Y: r.y }, endPoint: Vector2 { X: r.x, Y: r.bottom() },
            }, None, &stops) else { return };
            match shape {
                None => d.FillRoundedRectangle(&rounded(r, radius), &brush),
                Some(path) => if let Ok(g) = self.geometry(&path, true, true) { d.FillGeometry(&g, &brush, None) },
            }
        }
    }
    fn geometry(&self, segments: &[Seg], closed: bool, filled: bool) -> Result<ID2D1PathGeometry> {
        unsafe {
            let g = self.gpu.0.d2d_factory.CreatePathGeometry()?;
            let sink = g.Open()?;
            let mut open = false;
            let end = if closed { D2D1_FIGURE_END_CLOSED } else { D2D1_FIGURE_END_OPEN };
            for s in segments {
                match *s {
                    Seg::Move(p) => {
                        if open { sink.EndFigure(end); }
                        sink.BeginFigure(v(p), if filled { D2D1_FIGURE_BEGIN_FILLED } else { D2D1_FIGURE_BEGIN_HOLLOW });
                        open = true;
                    }
                    Seg::Line(p) => sink.AddLine(v(p)),
                    Seg::Curve(a, b, p) => sink.AddBezier(&D2D1_BEZIER_SEGMENT { point1: v(a), point2: v(b), point3: v(p) }),
                    Seg::Arc(p, r, large) => sink.AddArc(&D2D1_ARC_SEGMENT {
                        point: v(p), size: D2D_SIZE_F { width: r, height: r }, rotationAngle: 0.0, sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                        arcSize: if large { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL },
                    }),
                }
            }
            if open { sink.EndFigure(end); }
            sink.Close()?;
            Ok(windows::core::Interface::cast(&g)?)
        }
    }

    // ---- Pictures ----

    pub fn image(&mut self, img: &Image, r: Rect, opacity: f32, radius: f32) {
        self.image_part(img, r, rect(0.0, 0.0, img.w, img.h), opacity, radius);
    }
    /// Fills `r` and cuts off what does not fit.
    pub fn image_cover(&mut self, img: &Image, r: Rect, opacity: f32, radius: f32) {
        let k = (r.w / img.w).max(r.h / img.h).max(1e-6);
        let (w, h) = (r.w / k, r.h / k);
        self.image_part(img, r, rect((img.w - w) / 2.0, (img.h - h) / 2.0, w, h), opacity, radius);
    }
    fn image_part(&mut self, img: &Image, r: Rect, part: Rect, opacity: f32, radius: f32) {
        self.drawn = true;
        let a = opacity * self.state.alpha;
        unsafe {
            let d = self.gpu.0.d2d.clone();
            if radius <= 0.0 {
                d.DrawBitmap(&img.bitmap, Some(&d2d_rect(r)), a, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, Some(&d2d_rect(part)), None);
                return;
            }
            let (kx, ky) = (r.w / part.w, r.h / part.h);
            let transform = Matrix3x2 { M11: kx, M12: 0.0, M21: 0.0, M22: ky, M31: r.x - part.x * kx, M32: r.y - part.y * ky };
            let Ok(brush) = d.CreateBitmapBrush(&img.bitmap, Some(&D2D1_BITMAP_BRUSH_PROPERTIES1 {
                extendModeX: D2D1_EXTEND_MODE_CLAMP, extendModeY: D2D1_EXTEND_MODE_CLAMP, interpolationMode: D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
            }), Some(&D2D1_BRUSH_PROPERTIES { opacity: a, transform })) else { return };
            if let Ok(g) = self.geometry(&squircle(r, radius), true, true) { d.FillGeometry(&g, &brush, None); }
        }
    }

    // ---- Text ----

    /// Centred vertically in `r`, cut with "…" when it is too long; several lines start at the top.
    pub fn text(&mut self, text: &str, r: Rect, style: &TextStyle) {
        if text.is_empty() || r.w <= 0.0 { return; }
        let layout = self.gpu.0.fonts.borrow_mut().layout(text, style, r.w, r.h);
        let Ok(layout) = layout else { return };
        let b = self.brush(style.color);
        unsafe { self.gpu.0.d2d.DrawTextLayout(Vector2 { X: r.x, Y: r.y }, &layout, &b, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT) };
    }

    pub fn measure(&self, text: &str, style: &TextStyle) -> Vec2 { self.gpu.measure(text, style, 4000.0) }

    pub fn icon(&mut self, icon: char, at: Vec2, size: f32, c: Color, face: Face) {
        let style = TextStyle { size, weight: 400, color: c, align: Align::Center, face, tabular: false, lines: 1 };
        let mut s = [0; 4];
        self.text(icon.encode_utf8(&mut s), Rect::centered(at, size * 2.0, size * 2.0), &style);
    }
}

impl Gpu {
    /// One plain face for everything, or our own letters.
    pub fn plain_letters(&self, plain: bool) { self.0.fonts.borrow_mut().set_plain(plain); }
    /// Where the cursor stands before the letter `at` (counted as Windows counts, in UTF-16): its top and its height.
    pub fn caret(&self, text: &str, style: &TextStyle, width: f32, at: u32) -> (Vec2, f32) {
        let style = TextStyle { align: Align::Left, ..*style };
        // An empty text has a cursor all the same.
        let Ok(layout) = self.0.fonts.borrow_mut().layout(if text.is_empty() { " " } else { text }, &style, width, 4000.0) else { return (Vec2::ZERO, style.size) };
        let (mut x, mut y, mut m) = (0.0, 0.0, DWRITE_HIT_TEST_METRICS::default());
        unsafe { let _ = layout.HitTestTextPosition(at, false, &mut x, &mut y, &mut m); }
        (vec2(x, y), if m.height > 0.0 { m.height } else { style.size * 1.25 })
    }
    /// The letter at a point of the text, or the one after it on its right half.
    pub fn letter_at(&self, text: &str, style: &TextStyle, width: f32, p: Vec2) -> u32 {
        let style = TextStyle { align: Align::Left, ..*style };
        let Ok(layout) = self.0.fonts.borrow_mut().layout(text, &style, width, 4000.0) else { return 0 };
        let (mut after, mut inside, mut m) = (Default::default(), Default::default(), DWRITE_HIT_TEST_METRICS::default());
        unsafe { let _ = layout.HitTestPoint(p.x, p.y, &mut after, &mut inside, &mut m); }
        m.textPosition + if after.as_bool() { m.length } else { 0 }
    }

    /// The size of a text; with several lines, wrapped at `width`.
    pub fn measure(&self, text: &str, style: &TextStyle, width: f32) -> Vec2 {
        if text.is_empty() { return Vec2::ZERO; }
        let style = TextStyle { align: Align::Left, ..*style };
        let Ok(layout) = self.0.fonts.borrow_mut().layout(text, &style, width, 4000.0) else { return Vec2::ZERO };
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe { let _ = layout.GetMetrics(&mut m); }
        vec2(m.widthIncludingTrailingWhitespace.ceil(), m.height)
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Seg { Move(Vec2), Line(Vec2), Curve(Vec2, Vec2, Vec2), Arc(Vec2, f32, bool) }

fn v(p: Vec2) -> Vector2 { Vector2 { X: p.x, Y: p.y } }

fn rounded(r: Rect, radius: f32) -> D2D1_ROUNDED_RECT {
    let k = radius.min(r.w / 2.0).min(r.h / 2.0).max(0.0);
    D2D1_ROUNDED_RECT { rect: d2d_rect(r), radiusX: k, radiusY: k }
}

/// Corners whose curvature starts gently: each is one long Bézier reaching further along the sides than an arc would.
fn squircle(r: Rect, radius: f32) -> Vec<Seg> {
    let k = (radius * 1.28).min(r.w / 2.0).min(r.h / 2.0).max(0.0);
    let c = k * 0.30; // how far the handles stay from the corner
    let (x0, y0, x1, y1) = (r.x, r.y, r.right(), r.bottom());
    vec![
        Seg::Move(vec2(x0 + k, y0)), Seg::Line(vec2(x1 - k, y0)), Seg::Curve(vec2(x1 - c, y0), vec2(x1, y0 + c), vec2(x1, y0 + k)),
        Seg::Line(vec2(x1, y1 - k)), Seg::Curve(vec2(x1, y1 - c), vec2(x1 - c, y1), vec2(x1 - k, y1)),
        Seg::Line(vec2(x0 + k, y1)), Seg::Curve(vec2(x0 + c, y1), vec2(x0, y1 - c), vec2(x0, y1 - k)),
        Seg::Line(vec2(x0, y0 + k)), Seg::Curve(vec2(x0, y0 + c), vec2(x0 + c, y0), vec2(x0 + k, y0)),
    ]
}

