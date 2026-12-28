// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Whether a program is a game: Windows keeps a list of those it has seen, and shops have folders of their own.
//! Only asked about programs with a window; nothing is written down.
//!
//! Many of them come with a guard against cheats that looks at what else runs. Nothing here deceives one: while a game
//! runs, ZeiLand simply leaves alone what a guard may mistake for a cheat (the driver for the temperature, the keyboard).
use std::path::Path;

use windows::Win32::System::Registry::HKEY_CURRENT_USER;

use crate::{os::reg, processes};

const LIST: &str = r"System\GameConfigStore\Children";

pub fn is_game(program: &Path) -> bool {
    let path = program.to_string_lossy().to_lowercase();
    in_a_shop(&path) || reg::subkeys(HKEY_CURRENT_USER, LIST).iter().any(|k| {
        reg::string(HKEY_CURRENT_USER, &format!(r"{LIST}\{k}"), "MatchedExeFullPath").is_some_and(|p| p.to_lowercase() == path)
    })
}

/// The guards themselves, which run only beside a game, and games known to have one, wherever they lie. Without ".exe".
const GUARDED: &[&str] = &[
    "easyanticheat", "easyanticheat_eos", "beservice", "beservice_x64", "eaanticheat.gameservice", "eaanticheat.gameservicelauncher",
    // Vanguard's own, there from the start of the Riot client on.
    "vgc", "gamemon.des", "gamemon64.des", "sguard64", "sguardsvc64", "blackcipher", "blackcipher64",
    "bf6", "bf2042", "bfv", "fc25", "fc26", "fc27", "cod", "cs2", "csgo", "valorant-win64-shipping", "league of legends", "r5apex", "r5apex_dx12",
    "fortniteclient-win64-shipping", "tslgame", "escapefromtarkov", "rainbowsix", "rainbowsix_vulkan", "rainbowsix_dx11", "deltaforceclient-win64-shipping",
    "pioneergame", "discovery", "overwatch", "destiny2", "gta5", "gta5_enhanced", "rustclient", "dayz_x64", "huntgame", "marvel-win64-shipping",
    "deadbydaylight-win64-shipping", "eldenring", "starcitizen", "iracingsim64dx11", "genshinimpact", "starrail", "zenlesszonezero",
];

/// A game with a guard against cheats, or such a guard, by the name of its program without ".exe".
pub fn guarded(name: &str) -> bool {
    let name = name.to_lowercase();
    // Call of Duty puts the year before it: "cod25-cod".
    GUARDED.contains(&name.as_str()) || name.starts_with("cod") && name.ends_with("-cod")
}

/// The same for a program by its place; one nobody here has heard of counts while a guard runs. Opens nothing.
pub fn is_guarded(program: &Path) -> bool { program.file_stem().is_some_and(|n| guarded(&n.to_string_lossy())) || is_game(program) && guard_runs() }

/// Whether anything of that kind runs now. One question to Windows; no program is opened for it.
pub fn guard_runs() -> bool { processes::names().iter().any(|n| guarded(n)) }

fn in_a_shop(path: &str) -> bool {
    [r"\steamapps\common\", r"\xboxgames\", r"\epic games\", r"\riot games\", r"\gog games\", r"\ea games\", r"\ubisoft game launcher\games\"].iter().any(|f| path.contains(f))
        && ![r"\launcher\", r"\wallpaper_engine\", r"\riot client\"].iter().any(|f| path.contains(f))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_the_guarded() {
        for name in ["EasyAntiCheat_EOS", "BEService", "vgc", "bf6", "VALORANT-Win64-Shipping", "cod25-cod", "FortniteClient-Win64-Shipping"] { assert!(guarded(name), "{name}"); }
        // Shops, and what runs all day long.
        for name in ["explorer", "steam", "EpicGamesLauncher", "RiotClientServices", "vgtray", "codeium", "ZeiLand", "discord"] { assert!(!guarded(name), "{name}"); }
        assert!(GUARDED.iter().all(|n| *n == n.to_lowercase()));
    }

    #[test]
    fn knows_a_games_folder() {
        assert!(in_a_shop(r"d:\steamapps\common\portal 2\portal2.exe"));
        assert!(!in_a_shop(r"d:\steamapps\common\wallpaper_engine\wallpaper64.exe"));
        assert!(!in_a_shop(r"c:\program files\epic games\launcher\portal\binaries\win64\epicgameslauncher.exe"));
        assert!(!is_game(Path::new(r"C:\Windows\explorer.exe")));
    }
}
