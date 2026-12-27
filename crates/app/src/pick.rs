// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Windows' own windows to choose a file. Each runs on a thread of its own; `done` gets the file, or nothing if the
//! user thought better of it.
use std::path::PathBuf;

use windows::{Win32::{System::Com::*, UI::Shell::{Common::COMDLG_FILTERSPEC, *}}, core::{GUID, HSTRING, Interface, PCWSTR}};

/// One to read. `kind` is the ending, without the dot.
pub fn open(title: &str, kind: &'static str, done: impl FnOnce(Option<PathBuf>) + Send + 'static) { ask(title, kind, None, done); }
pub fn open_picture(title: &str, done: impl FnOnce(Option<PathBuf>) + Send + 'static) { ask(title, "jpg;*.jpeg;*.png;*.webp;*.bmp;*.gif;*.heic;*.avif", None, done); }
pub fn folder(title: &str, done: impl FnOnce(Option<PathBuf>) + Send + 'static) { ask(title, "", None, done); }
/// A place for a new one, with a name to begin with.
pub fn save(title: &str, kind: &'static str, name: String, done: impl FnOnce(Option<PathBuf>) + Send + 'static) { ask(title, kind, Some(name), done); }

fn ask(title: &str, kind: &'static str, save: Option<String>, done: impl FnOnce(Option<PathBuf>) + Send + 'static) {
    if crate::host::on_stage() { return done(None); }
    let title = HSTRING::from(title);
    zei_shell::util::worker("choose a file", move || {
        let ask = || -> windows::core::Result<PathBuf> { unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).ok()?;
            let which: GUID = if save.is_some() { FileSaveDialog } else { FileOpenDialog };
            let d: IFileDialog = if save.is_some() { CoCreateInstance::<_, IFileSaveDialog>(&which, None, CLSCTX_INPROC_SERVER)?.cast()? } else { CoCreateInstance::<_, IFileOpenDialog>(&which, None, CLSCTX_INPROC_SERVER)?.cast()? };
            let (name, pattern) = (HSTRING::from(kind.to_uppercase()), HSTRING::from(format!("*.{kind}")));
            if !kind.is_empty() { d.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: PCWSTR(name.as_ptr()), pszSpec: PCWSTR(pattern.as_ptr()) }])?; }
            d.SetTitle(&title)?;
            if let Some(name) = &save { d.SetFileName(&HSTRING::from(name))?; d.SetDefaultExtension(&HSTRING::from(kind))?; }
            d.SetOptions(d.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_DONTADDTORECENT | if kind.is_empty() { FOS_PICKFOLDERS } else if save.is_some() { FOS_OVERWRITEPROMPT } else { FOS_FILEMUSTEXIST })?;
            d.Show(None)?;
            let name = d.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
            let path = name.to_string().unwrap_or_default();
            CoTaskMemFree(Some(name.0 as _));
            Ok(path.into())
        } };
        done(ask().ok());
    });
}
