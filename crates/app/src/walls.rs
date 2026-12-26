//! The user's own folder of wallpapers: the next one by key, another one every day, a glance at all of them.
use std::{path::{Path, PathBuf}, sync::Arc, time::{Duration, Instant}};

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

/// Another one each day. Says when to look again.
pub fn tick(cx: &mut Cx) -> Option<Instant> {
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
    fn windows_own_pictures() {
        let all = list(Path::new(r"C:\Windows\Web\Wallpaper"));
        assert!(all.iter().any(|p| p.ends_with("img0.jpg")) && all.iter().all(|p| p.extension().is_some_and(|e| e == "jpg")), "{all:?}");
    }
}
