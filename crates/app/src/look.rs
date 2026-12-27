// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! A quick look into the file chosen in Explorer: a picture, the pages of a PDF, a film, a text, what a folder or an
//! archive holds. It never takes the keyboard, so the arrows go on choosing in Explorer and the look follows.
use std::{collections::HashMap, path::{Path, PathBuf}, sync::{Arc, mpsc}, time::{Duration, Instant, UNIX_EPOCH}};

use zei_brain::files;
use zei_core::{motion::Feel, *};
use zei_gfx::{Face, Image, TextStyle, icon};
use zei_shell::{Screen, util::shell_thumbnail};

use crate::{cx::{Action, At, Cx, Panel, Room, View}, film::{Film, Reel}, time, tr, ui::{Ui, id}, widgets::*};

const SIDE: f32 = 56.0;
const HEAD: f32 = 50.0;
/// Letters to a line of text.
const COLUMNS: usize = 104;
const MOST: usize = 4000;

/// What a worker found out about the file.
pub enum Found {
    Nothing,
    About { path: PathBuf, about: String, thumb: Option<Pixels>, others: usize },
    /// And how large it really is.
    Picture(Pixels), Words(Vec<String>), Names(Vec<files::Entry>, usize), Film(Reel), Pages(Vec<(f32, f32)>, mpsc::Sender<u32>), Page(u32, Option<Pixels>),
    /// More about it, in words.
    More(String),
}

enum What { Reading, Thing, Picture(Image), Words(Vec<String>), Names(Vec<files::Entry>, usize), Film(Film), Pages { shapes: Vec<(f32, f32)>, pages: HashMap<u32, Option<Image>>, ask: mpsc::Sender<u32> } }

pub struct Looked { pub path: PathBuf, name: String, about: String, more: String, thumb: Option<Image>, others: usize, what: What }

/// Which look the answers belong to: those to an older one come too late.
#[derive(Default)]
pub struct Looking { pub stamp: u32, pub now: Option<Looked>, pub since: Option<Instant> }

impl Looking {
    /// Takes in what was found. True if there is something to show.
    pub fn heard(&mut self, gpu: &zei_gfx::Gpu, found: Found) -> bool {
        match found {
            Found::Nothing => { self.now = None; return false; }
            Found::About { path, about, thumb, others } => {
                let name = path.file_name().map_or_else(|| path.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned());
                self.now = Some(Looked { path, name, about, more: String::new(), thumb: thumb.and_then(|p| gpu.image(&p).ok()), others, what: What::Reading });
            }
            other => if let Some(n) = &mut self.now { match other {
                Found::Picture(px) => { n.more = String::new(); n.what = gpu.image(&px).map_or(What::Thing, What::Picture); }
                Found::Words(w) => n.what = What::Words(w),
                Found::Names(list, all) => n.what = What::Names(list, all),
                Found::Film(f) => n.what = What::Film(Film::new(f)),
                Found::Pages(shapes, ask) => n.what = What::Pages { shapes, pages: HashMap::new(), ask },
                Found::Page(i, px) => if let What::Pages { pages, .. } = &mut n.what { pages.insert(i, px.and_then(|p| gpu.image(&p).ok())); },
                Found::More(s) => { n.more = s; if matches!(n.what, What::Reading) { n.what = What::Thing; } }
                Found::Nothing | Found::About { .. } => {}
            } },
        }
        true
    }
}

/// Looks at what is chosen in the window in front, or at `file`. Tells about it as it finds it.
pub fn look(file: Option<PathBuf>, post: impl Fn(Found) + Send + Sync + 'static) {
    let _ = std::thread::Builder::new().name("zei look".into()).spawn(move || {
        unsafe { let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED); }
        let chosen = match file { Some(f) => vec![f], None => zei_shell::explorer::chosen() };
        let Some(path) = chosen.first().cloned() else { return post(Found::Nothing) };
        let about = std::fs::metadata(&path).ok();
        let folder = about.as_ref().is_some_and(|a| a.is_dir());
        let mut words = vec![zei_shell::explorer::kind_name(&path)];
        if let Some(a) = &about {
            if !folder { words.push(files::bytes(a.len(), !crate::english())); }
            if let Some(d) = a.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).and_then(|t| time::date_of(t.as_secs())) { words.push(d); }
        }
        let size = zei_gfx::picture_size(&path);
        if let Some((w, h)) = size { words.insert(1, format!("{w} × {h}")); }
        words.retain(|w| !w.is_empty());
        post(Found::About { thumb: shell_thumbnail(&path.to_string_lossy(), 512), path: path.clone(), about: words.join("  ·  "), others: chosen.len() - 1 });
        inside(&path, folder, about.map_or(0, |a| a.len()), size.is_some(), Arc::new(post));
    });
}

fn inside(path: &Path, folder: bool, bytes: u64, picture: bool, post: Arc<dyn Fn(Found) + Send + Sync>) {
    let kind = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if folder { return names(path, &*post); }
    if picture && let Ok(px) = zei_gfx::decode(path, 2600) { return post(Found::Picture(px)); }
    if matches!(kind.as_str(), "mp4" | "m4v" | "mov" | "mkv" | "webm" | "avi" | "wmv" | "mpg" | "mpeg" | "ts" | "m2ts" | "3gp" | "mp3" | "m4a" | "aac" | "wav" | "flac" | "ogg" | "opus" | "wma" | "aif" | "aiff") {
        let wake = post.clone();
        // An empty word is only a reason to draw again.
        return post(match Reel::open(path, move || wake(Found::More(String::new()))) { Ok(f) => Found::Film(f), Err(_) => Found::More(tr("Windows bu dosyayı oynatamıyor", "Windows cannot play this file").into()) });
    }
    if kind == "pdf" && let Ok(pdf) = zei_content::Pdf::open(path) {
        let shapes: Vec<_> = (0..pdf.pages().min(400)).filter_map(|i| pdf.shape(i)).collect();
        let (ask, asked) = mpsc::channel();
        post(Found::Pages(shapes, ask));
        // Pages are made while they are looked at; the end of the look ends this.
        for i in asked { post(Found::Page(i, pdf.page(i, 1500).ok().and_then(|b| zei_gfx::decode_bytes(&b, 0).ok()))); }
        return;
    }
    if matches!(kind.as_str(), "zip" | "jar" | "apk" | "cbz" | "epub" | "whl" | "vsix" | "nupkg") && let Ok(mut f) = std::fs::File::open(path) && let Some((list, all)) = files::zip(&mut f, MOST) { return post(Found::Names(list, all)); }
    // The beginning of a text says enough; what is no text is seen from its first bytes.
    const LOOK: u64 = 1 << 20;
    let mut head = vec![];
    if std::fs::File::open(path).and_then(|f| std::io::Read::read_to_end(&mut std::io::Read::take(f, LOOK), &mut head)).is_ok() && !head.is_empty() && let Some(t) = files::text(&head, bytes > LOOK) {
        return post(Found::Words(files::wrapped(&t, COLUMNS, MOST)));
    }
    post(Found::More(String::new()));
}

/// What a folder holds: its names at once, how large it is a little later.
fn names(path: &Path, post: &dyn Fn(Found)) {
    let mut list: Vec<files::Entry> = std::fs::read_dir(path).map(|d| d.flatten().take(MOST).filter_map(|e| { let m = e.metadata().ok()?; Some(files::Entry { name: e.file_name().to_string_lossy().into_owned(), size: m.len(), folder: m.is_dir() }) }).collect()).unwrap_or_default();
    list.sort_by_cached_key(|e| (!e.folder, zei_core::text::sort_key(&e.name)));
    let all = list.len();
    post(Found::Names(list, all));
    let (start, mut left) = (Instant::now(), vec![path.to_owned()]);
    let (mut size, mut count, mut whole) = (0u64, 0u64, true);
    while let Some(d) = left.pop() {
        if start.elapsed() > Duration::from_secs(4) { whole = false; break; }
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let Ok(m) = e.metadata() else { continue };
            // A link leads elsewhere, or round in circles.
            if m.is_dir() && !m.is_symlink() { left.push(e.path()); } else if m.is_file() { size += m.len(); count += 1; }
        }
    }
    let more = if whole { "" } else { tr("en az ", "at least ") };
    post(Found::More(format!("{more}{}  ·  {count} {}", files::bytes(size, !crate::english()), tr("dosya", "files"))));
}

#[derive(Default)]
pub struct LookView { content: f32, of: PathBuf }

impl View for LookView {
    fn area(&mut self, _: &mut Cx, screen: &Screen, _: At) -> Rect {
        let w = screen.work;
        let (width, height) = ((w.w * 0.84).round(), (w.h * 0.92).round());
        rect((w.cx() - width / 2.0).round(), (w.cy() - height / 2.0).round(), width, height)
    }

    fn draw(&mut self, ui: &mut Ui, cx: &mut Cx, room: Room) -> Option<Rect> {
        let Some(mut look) = cx.look.now.take() else { return Some(Rect::ZERO) };
        let fresh = std::mem::replace(&mut self.of, look.path.clone()) != look.path;
        if fresh { self.content = 0.0; ui.s.scrolls.remove(&id("look")); }
        let most = vec2(room.w - SIDE * 2.0, room.h - SIDE * 2.0 - HEAD);
        let mono = TextStyle::new(12.5, 420).face(Face::Mono);
        let fit = |w: f32, h: f32| { let k = (most.x / w).min(most.y / h).min(1.0); vec2((w * k).max(420.0).min(most.x), (h * k).max(240.0).min(most.y)) };
        let want = match &look.what {
            What::Picture(p) => fit(p.w / room.scale, p.h / room.scale),
            What::Film(f) => match f.size() { Some((w, h)) => fit((w as f32).max(960.0), h as f32 * (w as f32).max(960.0) / w as f32), None => vec2(560.0, 300.0) },
            What::Words(lines) => vec2((ui.measure(&"0".repeat(COLUMNS), &mono).x + 60.0).min(most.x), within(lines.len() as f32 * 19.0 + 36.0, 200.0, most.y)),
            What::Names(list, _) => vec2(600.0, within(list.len() as f32 * 30.0 + 24.0, 140.0, most.y * 0.86)),
            What::Pages { .. } => vec2(900.0f32.min(most.x), most.y),
            What::Reading | What::Thing => vec2(560.0, 230.0),
        };
        let feel = Feel::new(0.3, 0.92);
        let (w, h) = (ui.spring(id("look w"), want.x, feel), ui.spring(id("look h"), want.y, feel));
        let all = Rect::centered(room.all().center(), w, h + HEAD);
        ui.zoom(all.center(), 0.94 + 0.06 * room.open);
        let mut g = panel_glass(ui, cx, all, 24.0);
        g.tint = g.tint.alpha((g.tint.a + 0.12).min(0.94));
        ui.glass(&g);
        ui.back(id("sheet"), all);

        // ---- Head ----
        let (ink, soft) = (ui.ink(), ui.soft());
        let head = rect(all.x, all.y, all.w, HEAD);
        ui.call(id("close"), crate::tr("Kapat", "Close"));
        if round_button(ui, id("close"), vec2(head.x + 25.0, head.cy()), 8.0, ' ', Face::IconBold, Some(RED)).click { cx.act(Action::Hide(Panel::Look)); }
        let open = tr("Aç", "Open");
        let bw = ui.measure(open, &TextStyle::new(13.0, 600)).x + 30.0;
        if text_button(ui, id("open"), rect(head.right() - bw - 14.0, head.cy() - 14.0, bw, 28.0), open, None).click { cx.act(Action::Hide(Panel::Look)); cx.act(Action::Open(look.path.to_string_lossy().into_owned())); }
        let title = if look.others > 0 { format!("{}  (+{})", look.name, look.others) } else { look.name.clone() };
        let words = rect(head.x + 46.0, head.y, head.w - bw - 74.0, head.h);
        ui.text(&title, rect(words.x, words.y + 7.0, words.w, 19.0), &TextStyle::new(13.5, 640).color(ink));
        let about = if look.more.is_empty() { look.about.clone() } else { format!("{}  ·  {}", look.about, look.more) };
        ui.text(&about, rect(words.x, words.y + 26.0, words.w, 16.0), &TextStyle::new(11.5, 480).color(soft));

        // ---- What is in it ----
        let body = rect(all.x, all.y + HEAD, all.w, all.h - HEAD);
        match &mut look.what {
            What::Reading | What::Thing => {
                if let Some(i) = &look.thumb { let k = (150.0 / i.h).min(150.0 / i.w); ui.image(i, Rect::centered(vec2(body.cx(), body.cy() - 6.0), i.w * k, i.h * k), 1.0, 4.0); }
                else { ui.icon(icon::FILE, vec2(body.cx(), body.cy() - 6.0), 90.0, soft, Face::IconFill); }
            }
            What::Picture(p) => {
                let r = body.inset_xy(10.0, 0.0);
                let r = rect(r.x, r.y, r.w, r.h - 10.0);
                let k = (r.w / p.w).min(r.h / p.h);
                ui.image(p, Rect::centered(r.center(), p.w * k, p.h * k), 1.0, 12.0);
            }
            What::Film(f) => {
                let bar = rect(body.x + 18.0, body.bottom() - 44.0, body.w - 36.0, 30.0);
                let r = rect(body.x + 10.0, body.y, body.w - 20.0, body.h - 54.0);
                match f.picture(&cx.gpu) {
                    Some(p) => { let k = (r.w / p.w).min(r.h / p.h); ui.image(&p, Rect::centered(r.center(), p.w * k, p.h * k), 1.0, 12.0); }
                    None => if let Some(i) = &look.thumb { let k = (r.h * 0.8 / i.h).min(r.w * 0.8 / i.w).min(1.0); ui.image(i, Rect::centered(r.center(), i.w * k, i.h * k), 1.0, 8.0); }
                }
                let playing = f.playing();
                if ui.touch(id("film"), r).click | round_button(ui, id("film play"), vec2(bar.x + 15.0, bar.cy()), 15.0, if playing { icon::PAUSE } else { icon::PLAY }, Face::IconFill, None).click { f.toggle(); }
                if let Some((now, whole)) = f.position() {
                    let clock = |d: Duration| { let s = d.as_secs(); if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) } };
                    let st = TextStyle::new(12.0, 560).tabular().color(soft);
                    ui.text(&clock(now), rect(bar.x + 40.0, bar.y, 58.0, bar.h), &st);
                    ui.text(&clock(whole), rect(bar.right() - 58.0, bar.y, 58.0, bar.h), &st.right());
                    let line = rect(bar.x + 100.0, bar.cy() - 9.0, bar.w - 170.0, 18.0);
                    let t = ui.touch(id("film line"), line);
                    let k = if t.held { ((ui.mouse().x - line.x) / line.w).clamp(0.0, 1.0) } else { now.as_secs_f32() / whole.as_secs_f32() };
                    if t.held || t.click { f.seek(k); }
                    let c = ui.fill_soft();
                    ui.round(rect(line.x, line.cy() - 2.5, line.w, 5.0), 2.5, c);
                    ui.round(rect(line.x, line.cy() - 2.5, line.w * k.min(1.0), 5.0), 2.5, ink.alpha(0.85));
                }
                if playing { cx.redraw_in(250); }
            }
            What::Words(lines) => {
                let view = rect(body.x + 8.0, body.y, body.w - 16.0, body.h - 10.0);
                let y = scroll_begin(ui, id("look"), view, self.content);
                let (first, n) = ((y / 19.0) as usize, (view.h / 19.0) as usize + 2);
                let st = mono.color(ink.alpha(0.92));
                for (i, l) in lines.iter().enumerate().skip(first).take(n) { ui.text(l, rect(view.x + 18.0, view.y + 6.0 + i as f32 * 19.0 - y, view.w, 19.0), &st); }
                self.content = lines.len() as f32 * 19.0 + 14.0;
                scroll_end(ui);
            }
            What::Names(list, all) => {
                let view = rect(body.x + 8.0, body.y, body.w - 16.0, body.h - 10.0);
                let y = scroll_begin(ui, id("look"), view, self.content);
                let (first, n) = ((y / 30.0) as usize, (view.h / 30.0) as usize + 2);
                if list.is_empty() { ui.text(tr("Boş", "Empty"), view, &TextStyle::new(13.0, 520).color(soft).center()); }
                for (i, e) in list.iter().enumerate().skip(first).take(n) {
                    let r = rect(view.x + 14.0, view.y + 4.0 + i as f32 * 30.0 - y, view.w - 28.0, 30.0);
                    ui.icon(if e.folder { icon::FOLDER } else { icon::FILE }, vec2(r.x + 10.0, r.cy()), 17.0, if e.folder { ui.mark() } else { soft }, Face::IconFill);
                    ui.text(&e.name, rect(r.x + 28.0, r.y, r.w - 120.0, r.h), &TextStyle::new(13.0, 500).color(ink));
                    if !e.folder { ui.text(&files::bytes(e.size, !crate::english()), rect(r.right() - 90.0, r.y, 90.0, r.h), &TextStyle::new(12.0, 480).tabular().color(soft).right()); }
                }
                let more = *all > list.len();
                if more { ui.text(&format!("+{}", *all - list.len()), rect(view.x, view.y + 4.0 + list.len() as f32 * 30.0 - y, view.w, 30.0), &TextStyle::new(12.0, 520).color(soft).center()); }
                self.content = (list.len() + more as usize) as f32 * 30.0 + 8.0;
                scroll_end(ui);
            }
            What::Pages { shapes, pages, ask } => {
                let view = rect(body.x + 8.0, body.y, body.w - 16.0, body.h - 10.0);
                let y = scroll_begin(ui, id("look"), view, self.content);
                let (width, mut top) = (view.w - 40.0, view.y + 4.0 - y);
                for (i, (w, h)) in shapes.iter().enumerate() {
                    let r = rect(view.x + 20.0, top, width, width * h / w);
                    top = r.bottom() + 14.0;
                    // A page before and after what is seen is made ready too.
                    if r.bottom() < view.y - view.h || r.y > view.bottom() + view.h { continue; }
                    match pages.get(&(i as u32)) {
                        Some(Some(p)) => ui.image(p, r, 1.0, 4.0),
                        Some(None) => ui.round(r, 4.0, WHITE.alpha(0.9)),
                        None => { ui.round(r, 4.0, WHITE.alpha(0.9)); pages.insert(i as u32, None); let _ = ask.send(i as u32); }
                    }
                }
                // Far pages are given back.
                if pages.len() > 24 { let at = (y / (self.content / shapes.len().max(1) as f32).max(1.0)) as i64; pages.retain(|i, _| (*i as i64 - at).abs() < 10); }
                self.content = top + y - view.y;
                scroll_end(ui);
            }
        }
        cx.look.now = Some(look);
        Some(all.inset(-30.0))
    }
}
