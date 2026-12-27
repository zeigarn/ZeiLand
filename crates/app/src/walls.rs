// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Wallpapers: ZEIGARN's own two, by day and by night, and the user's folder: the next one by key, another one every day,
//! a glance at all of them.
use std::{path::{Path, PathBuf}, sync::Arc, time::{Duration, Instant}};

use zei_core::settings::OwnWall;
use zei_gfx::icon;

use crate::{cx::Cx, island::{Face, Notice}, services::News, tr, widgets::RED};

const KINDS: [&str; 7] = ["jpg", "jpeg", "png", "webp", "bmp", "heic", "avif"];

/// The pictures of a folder by name, those of its folders after them. Slow: not for the drawing thread.
pub fn list(folder: &Path) -> Vec<PathBuf> {
    let (mut all, mut open) = (vec![], vec![(folder.to_owned(), 0)]);
    while let Some((f, depth)) = open.pop() {
        let mut here = vec![];
        for e in std::fs::read_dir(f).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() { if depth < 2 { open.push((p, depth + 1)); } }
            else if p.extension().is_some_and(|x| KINDS.contains(&x.to_string_lossy().to_lowercase().as_str())) { here.push(p); }
        }
        here.sort_by_key(|p| p.to_string_lossy().to_lowercase());
        all.extend(here);
        if all.len() > 600 { break; }
    }
    all.truncate(600);
    all
}

/// The one after `now`; the first if `now` is not among them.
fn after<'a>(all: &'a [PathBuf], now: Option<&Path>) -> Option<&'a PathBuf> {
    let at = now.and_then(|n| all.iter().position(|p| p.to_string_lossy().eq_ignore_ascii_case(&n.to_string_lossy())));
    all.get(at.map_or(0, |i| (i + 1) % all.len()))
}

/// Reads the folder for the settings; the answer comes as news.
pub fn want(cx: &mut Cx) {
    let Some(f) = cx.settings.wall_folder.clone() else { return };
    if cx.services.walls.0 == f { return; }
    cx.services.walls = (f.clone(), Arc::new([]));
    let post = cx.services.mail();
    zei_shell::util::worker("wallpapers", move || { let all = list(Path::new(&f)); post(News::Walls(f, all.into())); });
}

/// The next picture on every screen, each its own. Without a folder the user is asked for one.
pub fn next(cx: &mut Cx) {
    let Some(folder) = cx.settings.wall_folder.clone() else { return choose(cx, true) };
    if crate::host::on_stage() { return; }
    let (screens, post) = (cx.screens.iter().map(|s| s.info.clone()).collect::<Vec<_>>(), cx.services.mail());
    zei_shell::util::worker("wallpaper", move || {
        let all = list(Path::new(&folder));
        let mut now = None;
        for s in &screens {
            now = after(&all, now.as_deref().or(zei_shell::wallpaper::read(s).ok().and_then(|w| w.picture).as_deref())).cloned();
            match &now { Some(p) => if let Err(e) = zei_shell::wallpaper::set(s, p) { eprintln!("wallpaper: {e}"); }, None => return post(News::Walls(folder, Arc::new([]))) }
        }
    });
}

/// This one, on the screen in use.
pub fn show(cx: &Cx, picture: PathBuf) {
    let Some(s) = cx.screens.get(cx.screen_in_use()).map(|s| s.info.clone()).filter(|_| !crate::host::on_stage()) else { return };
    zei_shell::util::worker("wallpaper", move || if let Err(e) = zei_shell::wallpaper::set(&s, &picture) { eprintln!("wallpaper: {e}"); });
}

pub fn choose(cx: &Cx, then_next: bool) {
    if crate::host::on_stage() { return; }
    let post = cx.services.mail();
    crate::pick::folder(tr("Duvar kâğıtlarının klasörü", "Folder of wallpapers"), move |f| if let Some(f) = f { post(News::WallFolder(f, then_next)); });
}

pub fn heard(cx: &mut Cx, folder: String, all: Arc<[PathBuf]>) {
    if all.is_empty() { cx.island.tell(Notice::long("walls", Face::Glyph(icon::IMAGE, RED), tr("Bu klasörde resim yok", "No pictures in this folder")).sub(folder.rsplit('\\').next().unwrap_or_default())); }
    cx.services.walls = (folder, all);
}

// ---- Our own ----

/// Whether it is the picture of the day that belongs on the screens now.
fn is_day(cx: &Cx) -> bool {
    match cx.settings.own_wall {
        OwnWall::Day => true,
        OwnWall::Sun => { let (rise, set) = crate::scenes::sun(cx).unwrap_or((7 * 60, 19 * 60)); let n = crate::time::now(); (rise..set).contains(&(n.hour * 60 + n.minute)) }
        _ => false,
    }
}
fn is_own(p: &Path) -> bool { p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("zeigarn-")) && p.parent().is_some_and(|f| f.ends_with("walls")) }

/// The user wants one of ours, or theirs back.
pub fn own(cx: &mut Cx, which: OwnWall) {
    cx.settings.own_wall = which;
    if which == OwnWall::None { back(cx) } else { put(cx, true); }
}

/// Draws the picture for each screen, if there is none yet, and hangs it up. `asked`: by the user, not by the clock.
fn put(cx: &mut Cx, asked: bool) {
    let day = is_day(cx);
    if cx.services.own_day.replace(day) == Some(day) && !asked || crate::host::on_stage() || cx.trying { return; }
    let (screens, post, folder) = (cx.screens.iter().map(|s| s.info.clone()).collect::<Vec<_>>(), cx.services.mail(), cx.data.join("walls"));
    zei_shell::util::worker("wallpaper", move || {
        let now: Vec<Option<PathBuf>> = screens.iter().map(|s| zei_shell::wallpaper::read(s).ok().and_then(|w| w.picture)).collect();
        let ours = now.iter().flatten().any(|p| is_own(p));
        // Changed somewhere else in the meantime: then that was a choice too.
        if !asked && !ours { return post(News::WallsBefore(None)); }
        let _ = std::fs::create_dir_all(&folder);
        if !ours {
            let kept = now.iter().enumerate().map(|(i, p)| {
                let Some(p) = p else { return String::new() };
                // Windows' own copy will hold our picture in a moment.
                if p.extension().is_some() { return p.to_string_lossy().into_owned(); }
                let copy = folder.join(format!("before-{i}.jpg"));
                if std::fs::copy(p, &copy).is_ok() { copy.to_string_lossy().into_owned() } else { String::new() }
            }).collect();
            post(News::WallsBefore(Some(kept)));
        }
        for (s, now) in screens.iter().zip(now) {
            let (w, h) = (s.area.w as u32, s.area.h as u32);
            let picture = folder.join(format!("zeigarn-{}-{w}x{h}.jpg", if day { "day" } else { "night" }));
            if !picture.is_file() {
                let new = picture.with_extension("new");
                if let Err(e) = zei_gfx::save_jpg(&zei_core::paper::wall(w, h, day), &new) { eprintln!("wallpaper: {e}"); continue; }
                if std::fs::rename(&new, &picture).is_err() { continue; }
            }
            if now.as_ref() != Some(&picture) && let Err(e) = zei_shell::wallpaper::set(s, &picture) { eprintln!("wallpaper: {e}"); }
        }
    });
}

fn back(cx: &mut Cx) {
    cx.services.own_day = None;
    let before = std::mem::take(&mut cx.settings.walls_before);
    if crate::host::on_stage() || cx.trying { return; }
    // It was one colour.
    if !before.is_empty() && before.iter().all(String::is_empty) { zei_shell::util::worker("wallpaper", zei_shell::wallpaper::none); return; }
    let screens = cx.screens.iter().map(|s| s.info.clone()).collect::<Vec<_>>();
    zei_shell::util::worker("wallpaper", move || for (i, s) in screens.iter().enumerate() {
        let Some(p) = before.get(i).or(before.first()).map(PathBuf::from).filter(|p| p.is_file()) else { continue };
        if let Err(e) = zei_shell::wallpaper::set(s, &p) { eprintln!("wallpaper: {e}"); }
    });
}

/// Another one each day, ours by the sun. Says when to look again.
pub fn tick(cx: &mut Cx) -> Option<Instant> {
    let sun = (cx.settings.own_wall == OwnWall::Sun).then(|| { put(cx, false); Instant::now() + Duration::from_secs(300) });
    daily(cx).into_iter().chain(sun).min()
}
fn daily(cx: &mut Cx) -> Option<Instant> {
    if !cx.settings.wall_daily || cx.settings.wall_folder.is_none() || crate::host::on_stage() || cx.trying { return None; }
    let now = crate::agenda::now();
    let today = now.date.days() as i64;
    // The first day is the one it was turned on: the picture of now was the user's choice.
    if cx.settings.wall_day != today { let first = cx.settings.wall_day == 0; cx.settings.wall_day = today; cx.save(); if !first { next(cx); } }
    Some(Instant::now() + Duration::from_secs((86_400 - now.seconds().rem_euclid(86_400)).clamp(1, 3600) as u64))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_after_the_other() {
        let all: Vec<PathBuf> = ["C:/a/1.jpg", "C:/a/2.jpg", "C:/a/3.jpg"].map(PathBuf::from).to_vec();
        assert_eq!(after(&all, Some(Path::new("c:/A/2.JPG"))), Some(&all[2]));
        assert_eq!(after(&all, Some(&all[2])), Some(&all[0]));
        assert_eq!(after(&all, Some(Path::new("C:/b.png"))), Some(&all[0]));
        assert_eq!((after(&all, None), after(&[], None)), (Some(&all[0]), None));
    }

    #[test]
    fn knows_ours() {
        assert!(is_own(Path::new(r"C:\x\ZeiLand\walls\zeigarn-day-2560x1440.jpg")));
        assert!(!is_own(Path::new(r"C:\x\zeigarn-day-2560x1440.jpg")) && !is_own(Path::new(r"C:\x\walls\sea.jpg")));
    }

    /// Hangs ours up on the real desktop and the user's own back again, whatever happens in between.
    #[test]
    #[ignore = "changes the real wallpaper for two seconds"]
    fn there_and_back() {
        struct Back(Vec<(zei_shell::Screen, PathBuf)>);
        impl Drop for Back { fn drop(&mut self) { for (s, p) in &self.0 { zei_shell::wallpaper::set(s, p).unwrap(); } } }
        let own = |s: &zei_shell::Screen| zei_shell::wallpaper::read(s).unwrap();
        unsafe { let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED); }
        let folder = std::env::temp_dir().join("zeiland-test").join("walls");
        std::fs::create_dir_all(&folder).unwrap();
        let screens = zei_shell::screens::all();
        let before: Vec<_> = screens.iter().map(own).collect();
        assert!(before.iter().all(|w| w.picture.as_ref().is_some_and(|p| p.extension().is_some())), "nothing to put back");
        let back = Back(screens.iter().cloned().zip(before.iter().map(|w| w.picture.clone().unwrap())).collect());
        for day in [false, true] {
            for (i, s) in screens.iter().enumerate() {
                let p = folder.join(format!("zeigarn-{i}-{day}.jpg"));
                zei_gfx::save_jpg(&zei_core::paper::wall(s.area.w as u32, s.area.h as u32, day), &p).unwrap();
                zei_shell::wallpaper::set(s, &p).unwrap();
            }
            std::thread::sleep(Duration::from_millis(1000));
            assert!(screens.iter().all(|s| own(s).picture.is_some_and(|p| is_own(&p))));
        }
        drop(back);
        std::thread::sleep(Duration::from_millis(1000));
        assert!(screens.iter().map(own).eq(before));
        let _ = std::fs::remove_dir_all(folder.parent().unwrap());
    }

    #[test]
    fn windows_own_pictures() {
        let all = list(Path::new(r"C:\Windows\Web\Wallpaper"));
        assert!(all.iter().any(|p| p.ends_with("img0.jpg")) && all.iter().all(|p| p.extension().is_some_and(|e| e == "jpg")), "{all:?}");
    }
}
