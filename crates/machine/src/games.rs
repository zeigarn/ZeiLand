// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Whether a program is a game: Windows keeps a list of those it has seen, and shops have folders of their own.
//! Only asked about the program that fills the screen; nothing is written down.
use std::path::Path;

use windows::Win32::System::Registry::HKEY_CURRENT_USER;

use crate::os::reg;

const LIST: &str = r"System\GameConfigStore\Children";

pub fn is_game(program: &Path) -> bool {
    let path = program.to_string_lossy().to_lowercase();
    in_a_shop(&path) || reg::subkeys(HKEY_CURRENT_USER, LIST).iter().any(|k| {
        reg::string(HKEY_CURRENT_USER, &format!(r"{LIST}\{k}"), "MatchedExeFullPath").is_some_and(|p| p.to_lowercase() == path)
    })
}

fn in_a_shop(path: &str) -> bool {
    [r"\steamapps\common\", r"\xboxgames\", r"\epic games\", r"\riot games\", r"\gog games\", r"\ea games\", r"\ubisoft game launcher\games\"].iter().any(|f| path.contains(f))
        && ![r"\launcher\", r"\wallpaper_engine\", r"\riot client\"].iter().any(|f| path.contains(f))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_a_games_folder() {
        assert!(in_a_shop(r"d:\steamapps\common\portal 2\portal2.exe"));
        assert!(!in_a_shop(r"d:\steamapps\common\wallpaper_engine\wallpaper64.exe"));
        assert!(!in_a_shop(r"c:\program files\epic games\launcher\portal\binaries\win64\epicgameslauncher.exe"));
        assert!(!is_game(Path::new(r"C:\Windows\explorer.exe")));
    }
}
