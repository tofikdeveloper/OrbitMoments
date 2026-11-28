//! Persistent settings (settings.json in the data directory) and their validation.
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Encoder {
    Auto,
    Nvenc,
    Amf,
    Qsv,
    X264,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash, Default)]
#[serde(rename_all = "lowercase")]
pub enum Codec {
    #[default]
    H264,
    Hevc,
    Av1,
}

impl Codec {
    pub const ALL: [Codec; 3] = [Codec::H264, Codec::Hevc, Codec::Av1];
    /// Bitrate factor relative to H.264 for about the same quality.
    pub fn efficiency(self) -> f64 {
        match self {
            Codec::H264 => 1.0,
            Codec::Hevc => 0.7,
            Codec::Av1 => 0.6,
        }
    }
}

/// Per-game overrides. `None` keeps the global value.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct GameProfile {
    /// Executable name, e.g. "RocketLeague.exe".
    pub exe: String,
    /// Display name used for clips (empty = from the exe).
    pub name: String,
    pub buffer_seconds: Option<u32>,
    pub fps: Option<u32>,
    pub resolution: Option<u32>,
    /// "default" | "window" (the game's own window) | "screen" | "monitor:N"
    pub source: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum Target {
    /// Primary monitor (DXGI output 0).
    Screen,
    /// A specific DXGI output index.
    Monitor { index: u32 },
    /// A game/app window, found by its executable name each time the buffer starts.
    Window { exe: String },
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    // capture
    pub buffer_seconds: u32,
    /// 0 = native resolution, otherwise output height (720/1080/1440/2160).
    pub resolution: u32,
    pub fps: u32,
    /// "low" | "medium" | "high" | "custom"
    pub quality: String,
    pub bitrate_kbps: u32,
    pub encoder: Encoder,
    pub codec: Codec,
    /// Scale on the GPU when the source is bigger than the output (windows always; monitors on Windows 11).
    pub gpu_scaling: bool,
    pub target: Target,
    pub capture_cursor: bool,
    pub system_audio: bool,
    pub system_volume: u32,
    /// Output (render) endpoint to record; empty = follow the Windows default device.
    pub system_device: String,
    pub microphone: bool,
    /// Empty = default communications/console capture device.
    pub microphone_device: String,
    pub microphone_volume: u32,
    /// Store game and microphone as extra audio tracks (track 1 stays the mix).
    pub separate_tracks: bool,
    /// Shift audio against video (positive = audio later).
    pub audio_offset_ms: i32,
    pub save_hotkey: String,
    pub record_hotkey: String,
    pub screenshot_hotkey: String,
    pub save_folder: String,
    /// 0 = unlimited.
    pub storage_limit_gb: u32,
    pub buffer_on_start: bool,
    /// "always" | "games" (run the buffer only while a game is running)
    pub buffer_mode: String,
    /// Recognise games (launcher folders, full-screen apps, profiles) for naming and profiles.
    pub detect_games: bool,
    pub profiles: Vec<GameProfile>,
    // general
    pub start_with_windows: bool,
    pub start_minimized: bool,
    pub minimize_to_tray: bool,
    /// "system" | "en" | "pl"
    pub language: String,
    /// "system" | "light" | "dark"
    pub theme: String,
    pub notifications: bool,
    pub sound: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            buffer_seconds: 60,
            resolution: 1080,
            fps: 60,
            quality: "high".into(),
            bitrate_kbps: 20_000,
            encoder: Encoder::Auto,
            codec: Codec::H264,
            gpu_scaling: true,
            target: Target::Screen,
            capture_cursor: true,
            system_audio: true,
            system_volume: 100,
            system_device: String::new(),
            microphone: false,
            microphone_device: String::new(),
            microphone_volume: 100,
            separate_tracks: true,
            audio_offset_ms: 0,
            save_hotkey: "Alt+F10".into(),
            record_hotkey: "Alt+F9".into(),
            screenshot_hotkey: "Alt+F11".into(),
            save_folder: String::new(),
            storage_limit_gb: 50,
            buffer_on_start: true,
            buffer_mode: "always".into(),
            detect_games: true,
            profiles: Vec::new(),
            start_with_windows: false,
            start_minimized: false,
            minimize_to_tray: true,
            language: "system".into(),
            theme: "dark".into(),
            notifications: true,
            sound: true,
        }
    }
}

impl Settings {
    /// Clamp every field into a supported range so a hand-edited or stale file can't break capture.
    pub fn sanitized(mut self) -> Settings {
        self.buffer_seconds = self.buffer_seconds.clamp(10, 600);
        if ![0, 480, 720, 1080, 1440, 2160].contains(&self.resolution) {
            self.resolution = 1080;
        }
        if ![24, 30, 48, 60, 90, 120, 144].contains(&self.fps) {
            self.fps = 60;
        }
        if !["low", "medium", "high", "custom"].contains(&self.quality.as_str()) {
            self.quality = "high".into();
        }
        self.bitrate_kbps = self.bitrate_kbps.clamp(1_000, 150_000);
        self.system_volume = self.system_volume.min(200);
        self.microphone_volume = self.microphone_volume.min(200);
        self.audio_offset_ms = self.audio_offset_ms.clamp(-1000, 1000);
        if !["always", "games"].contains(&self.buffer_mode.as_str()) {
            self.buffer_mode = "always".into();
        }
        if !self.screenshot_hotkey.is_empty() && crate::hotkey::Hotkey::parse(&self.screenshot_hotkey).is_none() {
            self.screenshot_hotkey = Settings::default().screenshot_hotkey;
        }
        let mut seen = std::collections::HashSet::new();
        self.profiles.retain(|p| {
            let exe = p.exe.trim();
            !exe.is_empty() && !exe.contains(['/', '\\', ':']) && seen.insert(exe.to_ascii_lowercase())
        });
        for p in &mut self.profiles {
            p.exe = p.exe.trim().to_string();
            p.name = p.name.trim().chars().take(80).collect();
            p.buffer_seconds = p.buffer_seconds.map(|b| b.clamp(10, 600));
            p.fps = p.fps.filter(|f| [24, 30, 48, 60, 90, 120, 144].contains(f));
            p.resolution = p.resolution.filter(|r| [0, 480, 720, 1080, 1440, 2160].contains(r));
            let ok = ["default", "window", "screen"].contains(&p.source.as_str())
                || p.source.strip_prefix("monitor:").map(|n| n.parse::<u32>().is_ok()).unwrap_or(false);
            if !ok {
                p.source = "default".into();
            }
        }
        if crate::hotkey::Hotkey::parse(&self.save_hotkey).is_none() {
            self.save_hotkey = Settings::default().save_hotkey;
        }
        if !self.record_hotkey.is_empty() && crate::hotkey::Hotkey::parse(&self.record_hotkey).is_none() {
            self.record_hotkey = Settings::default().record_hotkey;
        }
        if !["system", "en", "pl"].contains(&self.language.as_str()) {
            self.language = "system".into();
        }
        if !["system", "light", "dark"].contains(&self.theme.as_str()) {
            self.theme = "system".into();
        }
        if let Target::Window { exe } = &self.target {
            if exe.trim().is_empty() || exe.contains(['/', '\\', ':']) {
                self.target = Target::Screen;
            }
        }
        self.storage_limit_gb = self.storage_limit_gb.min(10_000);
        self
    }

    /// Video bitrate actually used, derived from the quality preset, resolution and FPS.
    pub fn effective_bitrate_kbps(&self, out_height: u32) -> u32 {
        if self.quality == "custom" {
            return self.bitrate_kbps;
        }
        // base for 1080p60
        let base = match self.quality.as_str() {
            "low" => 8_000.0,
            "medium" => 14_000.0,
            _ => 24_000.0,
        };
        let pixels = (out_height.max(360) as f64 / 1080.0).powi(2);
        let motion = (self.fps as f64 / 60.0).sqrt();
        ((base * pixels * motion * self.codec.efficiency()) / 500.0).round() as u32 * 500
    }

    pub fn save_dir(&self) -> PathBuf {
        if !self.save_folder.trim().is_empty() {
            return PathBuf::from(self.save_folder.trim());
        }
        default_save_dir()
    }

    pub fn load(dir: &Path) -> Settings {
        let path = dir.join("settings.json");
        let Ok(text) = std::fs::read_to_string(&path) else { return Settings::default() };
        match serde_json::from_str::<Settings>(&text) {
            Ok(s) => s.sanitized(),
            Err(_) => {
                // keep the unreadable file for the user instead of silently overwriting it
                let _ = std::fs::copy(&path, dir.join("settings.json.bak"));
                Settings::default()
            }
        }
    }

    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        let tmp = dir.join("settings.json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self).unwrap())?;
        std::fs::rename(tmp, dir.join("settings.json"))
    }

    /// Does changing from `self` to `other` require restarting the capture pipeline?
    pub fn capture_changed(&self, other: &Settings) -> bool {
        self.buffer_seconds != other.buffer_seconds
            || self.resolution != other.resolution
            || self.fps != other.fps
            || self.quality != other.quality
            || self.bitrate_kbps != other.bitrate_kbps
            || self.encoder != other.encoder
            || self.codec != other.codec
            || self.gpu_scaling != other.gpu_scaling
            || self.target != other.target
            || self.capture_cursor != other.capture_cursor
            || self.system_audio != other.system_audio
            || self.microphone != other.microphone
            || self.microphone_device != other.microphone_device
            || self.system_device != other.system_device
            || self.separate_tracks != other.separate_tracks
            || self.audio_offset_ms != other.audio_offset_ms
    }

    pub fn profile(&self, exe: &str) -> Option<&GameProfile> {
        self.profiles.iter().find(|p| p.exe.eq_ignore_ascii_case(exe))
    }

    /// Settings with the game's profile applied (or a plain copy when there's none).
    pub fn for_game(&self, exe: Option<&str>) -> Settings {
        let mut s = self.clone();
        let Some(p) = exe.and_then(|e| self.profile(e)) else { return s };
        if let Some(b) = p.buffer_seconds {
            s.buffer_seconds = b;
        }
        if let Some(f) = p.fps {
            s.fps = f;
        }
        if let Some(r) = p.resolution {
            s.resolution = r;
        }
        match p.source.as_str() {
            "window" => s.target = Target::Window { exe: p.exe.clone() },
            "screen" => s.target = Target::Screen,
            other => {
                if let Some(i) = other.strip_prefix("monitor:").and_then(|n| n.parse().ok()) {
                    s.target = Target::Monitor { index: i };
                }
            }
        }
        s
    }

    pub fn resolved_language(&self, system_polish: bool) -> &'static str {
        match self.language.as_str() {
            "pl" => "pl",
            "en" => "en",
            _ if system_polish => "pl",
            _ => "en",
        }
    }
}

pub fn default_save_dir() -> PathBuf {
    let videos = std::env::var_os("USERPROFILE")
        .map(|p| PathBuf::from(p).join("Videos"))
        .unwrap_or_else(|| PathBuf::from("."));
    videos.join("Orbit Moments")
}

/// Data directory: %APPDATA%\Orbit Moments, or ORBIT_MOMENTS_DATA for tests.
pub fn data_dir() -> PathBuf {
    if let Some(custom) = std::env::var_os("ORBIT_MOMENTS_DATA") {
        return PathBuf::from(custom);
    }
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Orbit Moments")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_survive_round_trip() {
        let s = Settings::default();
        let json = serde_json::to_string(&s).unwrap();
        assert_eq!(serde_json::from_str::<Settings>(&json).unwrap(), s);
        assert_eq!(s.clone().sanitized(), s);
    }

    #[test]
    fn missing_fields_take_defaults() {
        let s: Settings = serde_json::from_str(r#"{"bufferSeconds":30,"theme":"dark"}"#).unwrap();
        assert_eq!(s.buffer_seconds, 30);
        assert_eq!(s.theme, "dark");
        assert_eq!(s.fps, 60);
        assert_eq!(s.save_hotkey, "Alt+F10");
    }

    #[test]
    fn sanitize_clamps_garbage() {
        let mut s = Settings::default();
        s.buffer_seconds = 5;
        s.fps = 75;
        s.resolution = 999;
        s.save_hotkey = "Banana+Q".into();
        s.language = "de".into();
        s.system_volume = 900;
        s.target = Target::Window { exe: "..\\evil.exe".into() };
        let s = s.sanitized();
        assert_eq!(s.buffer_seconds, 10);
        assert_eq!(s.fps, 60);
        assert_eq!(s.resolution, 1080);
        assert_eq!(s.save_hotkey, "Alt+F10");
        assert_eq!(s.language, "system");
        assert_eq!(s.system_volume, 200);
        assert_eq!(s.target, Target::Screen);
    }

    #[test]
    fn target_serializes_with_kind() {
        let t = Target::Window { exe: "game.exe".into() };
        assert_eq!(serde_json::to_string(&t).unwrap(), r#"{"kind":"window","exe":"game.exe"}"#);
        let m: Target = serde_json::from_str(r#"{"kind":"monitor","index":1}"#).unwrap();
        assert_eq!(m, Target::Monitor { index: 1 });
    }

    #[test]
    fn bitrate_scales_with_resolution_and_fps() {
        let mut s = Settings::default();
        assert_eq!(s.effective_bitrate_kbps(1080), 24_000);
        assert!(s.effective_bitrate_kbps(720) < s.effective_bitrate_kbps(1080));
        assert!(s.effective_bitrate_kbps(1440) > s.effective_bitrate_kbps(1080));
        s.fps = 30;
        assert!(s.effective_bitrate_kbps(1080) < 24_000);
        s.quality = "custom".into();
        s.bitrate_kbps = 12_345;
        assert_eq!(s.effective_bitrate_kbps(1080), 12_345);
    }

    #[test]
    fn capture_change_detection() {
        let a = Settings::default();
        let mut b = a.clone();
        b.theme = "dark".into();
        b.notifications = false;
        assert!(!a.capture_changed(&b));
        b.fps = 30;
        assert!(a.capture_changed(&b));
    }

    #[test]
    fn profiles_override_and_sanitize() {
        let mut s = Settings::default();
        s.profiles = vec![
            GameProfile { exe: "Game.exe".into(), name: "Game".into(), buffer_seconds: Some(30), fps: Some(144), resolution: None, source: "window".into() },
            GameProfile { exe: "game.EXE".into(), ..Default::default() },
            GameProfile { exe: "..\\x.exe".into(), ..Default::default() },
            GameProfile { exe: "Other.exe".into(), fps: Some(75), source: "monitor:1".into(), ..Default::default() },
        ];
        let s = s.sanitized();
        assert_eq!(s.profiles.len(), 2);
        let g = s.for_game(Some("GAME.exe"));
        assert_eq!((g.buffer_seconds, g.fps, g.resolution), (30, 144, 1080));
        assert_eq!(g.target, Target::Window { exe: "Game.exe".into() });
        let o = s.for_game(Some("Other.exe"));
        assert_eq!(o.fps, 60);
        assert_eq!(o.target, Target::Monitor { index: 1 });
        assert_eq!(s.for_game(None), s);
        assert_eq!(s.for_game(Some("unknown.exe")), s);
        assert!(s.capture_changed(&g));
    }

    #[test]
    fn codec_lowers_bitrate_and_new_fields_sanitize() {
        let mut s = Settings::default();
        let h264 = s.effective_bitrate_kbps(1080);
        let mut t = s.clone();
        t.codec = Codec::Hevc;
        assert!(t.effective_bitrate_kbps(1080) < h264);
        assert!(s.capture_changed(&t));
        assert_eq!(serde_json::to_string(&Codec::Av1).unwrap(), "\"av1\"");
        s.audio_offset_ms = 5000;
        s.buffer_mode = "sometimes".into();
        s.screenshot_hotkey = "Nope+X".into();
        let s = s.sanitized();
        assert_eq!(s.audio_offset_ms, 1000);
        assert_eq!(s.buffer_mode, "always");
        assert_eq!(s.screenshot_hotkey, "Alt+F11");
    }

    #[test]
    fn language_resolution() {
        let mut s = Settings::default();
        assert_eq!(s.resolved_language(true), "pl");
        assert_eq!(s.resolved_language(false), "en");
        s.language = "en".into();
        assert_eq!(s.resolved_language(true), "en");
    }

    #[test]
    fn corrupt_file_is_backed_up() {
        let dir = std::env::temp_dir().join(format!("om-settings-bad-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("settings.json"), "{not json").unwrap();
        assert_eq!(Settings::load(&dir), Settings::default());
        assert_eq!(std::fs::read_to_string(dir.join("settings.json.bak")).unwrap(), "{not json");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn save_and_load() {
        let dir = std::env::temp_dir().join(format!("om-settings-{}", std::process::id()));
        let mut s = Settings::default();
        s.buffer_seconds = 90;
        s.save(&dir).unwrap();
        assert_eq!(Settings::load(&dir).buffer_seconds, 90);
        let _ = std::fs::remove_dir_all(dir);
    }
}
