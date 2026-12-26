//! Windows' own window to choose a file.
use windows::{Win32::{System::Com::*, UI::Shell::{Common::COMDLG_FILTERSPEC, *}}, core::{HSTRING, w}};

/// Asks for a GIF. `done` gets the file, or nothing if the user thought better of it. On a thread of its own.
pub fn gif(title: &str, done: impl FnOnce(Option<std::path::PathBuf>) + Send + 'static) {
    let title = HSTRING::from(title);
    zei_shell::util::worker("choose a file", move || {
        let ask = || -> windows::core::Result<std::path::PathBuf> { unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).ok()?;
            let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            d.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: w!("GIF"), pszSpec: w!("*.gif") }])?;
            d.SetTitle(&title)?;
            d.SetOptions(d.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_FILEMUSTEXIST | FOS_DONTADDTORECENT)?;
            d.Show(None)?;
            let name = d.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
            let path = name.to_string().unwrap_or_default();
            CoTaskMemFree(Some(name.0 as _));
            Ok(path.into())
        } };
        done(ask().ok());
    });
}
