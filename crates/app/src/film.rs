// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Plays a film or a sound file inside one of our own windows, with the player Windows brings along.
use std::{path::Path, sync::{Arc, atomic::{AtomicBool, Ordering::Relaxed}}, time::Duration};

use windows::{
    Foundation::{TimeSpan, TypedEventHandler},
    Graphics::DirectX::Direct3D11::IDirect3DSurface,
    Media::{Core::MediaSource, Playback::{MediaPlaybackState, MediaPlayer}},
    Storage::StorageFile,
    core::{HSTRING, Result},
};
use zei_gfx::{Gpu, Image};

/// Opened, on whatever thread that was; `Film` shows it on ours.
pub struct Reel { player: MediaPlayer, fresh: Arc<AtomicBool> }
pub struct Film { reel: Reel, picture: Option<(Image, IDirect3DSurface)> }

impl Reel {
    /// Starts to play at once. Blocks while the file is opened: on a worker. `wake` comes with every new picture.
    pub fn open(path: &Path, wake: impl Fn() + Send + Sync + 'static) -> Result<Reel> {
        let player = MediaPlayer::new()?;
        // Otherwise it would show up among the players, on our own island too.
        player.CommandManager()?.SetIsEnabled(false)?;
        player.SetIsVideoFrameServerEnabled(true)?;
        player.SetIsLoopingEnabled(true)?;
        let fresh = Arc::new(AtomicBool::new(false));
        let (seen, wake) = (fresh.clone(), Arc::new(wake));
        let again = wake.clone();
        player.VideoFrameAvailable(&TypedEventHandler::new(move |_, _| { if !seen.swap(true, Relaxed) { wake(); } Ok(()) }))?;
        player.MediaOpened(&TypedEventHandler::new(move |_, _| { again(); Ok(()) }))?;
        player.SetSource(&MediaSource::CreateFromStorageFile(&StorageFile::GetFileFromPathAsync(&HSTRING::from(path))?.join()?)?)?;
        player.Play()?;
        Ok(Reel { player, fresh })
    }
}

impl Film {
    pub fn new(reel: Reel) -> Film { Film { reel, picture: None } }

    /// The picture that stands now; None for sound alone, or before the first one.
    pub fn picture(&mut self, gpu: &Gpu) -> Option<Image> {
        if self.reel.fresh.swap(false, Relaxed) && let Some((w, h)) = self.size() {
            if self.picture.as_ref().is_none_or(|p| (p.0.w, p.0.h) != (w as f32, h as f32)) { self.picture = gpu.film(w, h).ok(); }
            if let Some((_, surface)) = &self.picture { let _ = self.reel.player.CopyFrameToVideoSurface(surface); }
        }
        self.picture.as_ref().map(|p| p.0.clone())
    }
    pub fn size(&self) -> Option<(u32, u32)> { let s = self.reel.player.PlaybackSession().ok()?; Some((s.NaturalVideoWidth().ok()?, s.NaturalVideoHeight().ok()?)).filter(|s| s.0 > 0 && s.1 > 0) }

    pub fn playing(&self) -> bool { self.reel.player.PlaybackSession().and_then(|s| s.PlaybackState()).is_ok_and(|s| s == MediaPlaybackState::Playing) }
    pub fn toggle(&self) { let _ = if self.playing() { self.reel.player.Pause() } else { self.reel.player.Play() }; }
    /// Where it is, and how long it is.
    pub fn position(&self) -> Option<(Duration, Duration)> {
        let s = self.reel.player.PlaybackSession().ok()?;
        let time = |t: TimeSpan| Duration::from_nanos(t.Duration.max(0) as u64 * 100);
        Some((time(s.Position().ok()?), time(s.NaturalDuration().ok()?))).filter(|t| !t.1.is_zero())
    }
    /// 0 the beginning … 1 the end.
    pub fn seek(&self, to: f32) {
        if let (Some((_, all)), Ok(s)) = (self.position(), self.reel.player.PlaybackSession()) { let _ = s.SetPosition(TimeSpan { Duration: (all.as_nanos() as f64 / 100.0 * to.clamp(0.0, 0.999) as f64) as i64 }); }
    }
}

impl Drop for Reel { fn drop(&mut self) { let _ = self.player.Pause(); let _ = self.player.Close(); } }
