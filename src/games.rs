//! Game detection: is the foreground app a game? Used for clip names, per-game profiles and the
//! "only while a game runs" buffer mode.
use crate::settings::Settings;

/// Folders game launchers install into (matched case-insensitively against the exe path).
const LAUNCHER_DIRS: [&str; 12] = [
    "\\steamapps\\common\\",
    "\\epic games\\",
    "\\riot games\\",
    "\\gog galaxy\\games\\",
    "\\gog games\\",
    "\\ubisoft game launcher\\games\\",
    "\\ea games\\",
    "\\origin games\\",
    "\\xboxgames\\",
    "\\battle.net\\games\\",
    "\\rockstar games\\",
    "\\itch\\apps\\",
];

/// Apps that often run full screen but aren't games.
const NOT_GAMES: [&str; 30] = [
    "explorer.exe", "orbitmoments.exe", "orbit.exe", "chrome.exe", "msedge.exe", "firefox.exe", "opera.exe", "brave.exe",
    "vivaldi.exe", "iexplore.exe", "vlc.exe", "mpv.exe", "mpc-hc64.exe", "mpc-hc.exe", "potplayermini64.exe", "wmplayer.exe",
    "video.ui.exe", "microsoft.media.player.exe", "applicationframehost.exe", "textinputhost.exe", "searchhost.exe",
    "shellexperiencehost.exe", "startmenuexperiencehost.exe", "lockapp.exe", "powerpnt.exe", "teams.exe", "zoom.exe",
    "discord.exe", "obs64.exe", "steamwebhelper.exe",
];

/// Launchers themselves live in launcher folders but aren't games.
const LAUNCHERS: [&str; 8] = [
    "steam.exe", "epicgameslauncher.exe", "riotclientservices.exe", "riotclientux.exe", "galaxyclient.exe", "upc.exe", "eadesktop.exe", "battle.net.exe",
];

#[derive(Clone, Debug, PartialEq)]
pub struct Game {
    pub exe: String,
    pub name: String,
    pub hwnd: u64,
    /// Only counted as a game because the user has a profile for it.
    pub via_profile: bool,
}

/// Decide whether an app is a game from its exe path, full-screen state and the user's profiles.
pub fn is_game(path: &str, fullscreen: bool, profiled: bool) -> bool {
    let exe = path.rsplit(['\\', '/']).next().unwrap_or(path).to_ascii_lowercase();
    if profiled {
        return true;
    }
    if exe.is_empty() || NOT_GAMES.contains(&exe.as_str()) || LAUNCHERS.contains(&exe.as_str()) {
        return false;
    }
    let lower = path.to_ascii_lowercase();
    if lower.starts_with("c:\\windows\\") {
        return false;
    }
    fullscreen || LAUNCHER_DIRS.iter().any(|d| lower.contains(d))
}

/// The foreground game, if any.
pub fn detect(settings: &Settings) -> Option<Game> {
    let fg = crate::native::foreground_window()?;
    let profile = settings.profile(&fg.exe);
    if !is_game(&fg.path, fg.fullscreen, profile.is_some()) {
        return None;
    }
    let name = profile.map(|p| p.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| crate::native::app_name_for_path(&fg.path));
    let via_profile = !is_game(&fg.path, fg.fullscreen, false);
    Some(Game { exe: fg.exe, name, hwnd: fg.hwnd, via_profile })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_games() {
        assert!(is_game("D:\\SteamLibrary\\steamapps\\common\\Rocket League\\Binaries\\Win64\\RocketLeague.exe", false, false));
        assert!(is_game("C:\\Program Files\\Epic Games\\Fortnite\\FortniteClient-Win64-Shipping.exe", false, false));
        assert!(is_game("C:\\Games\\Indie\\game.exe", true, false));
        assert!(is_game("C:\\Tools\\ffplay.exe", false, true));
    }

    #[test]
    fn ignores_non_games() {
        assert!(!is_game("C:\\Games\\Indie\\game.exe", false, false));
        assert!(!is_game("C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe", true, false));
        assert!(!is_game("C:\\Windows\\explorer.exe", true, false));
        assert!(!is_game("C:\\Windows\\System32\\something.exe", true, false));
        assert!(!is_game("C:\\Program Files (x86)\\Steam\\steamapps\\common\\..\\..\\steam.exe", true, false));
        assert!(!is_game("", true, false));
    }
}
