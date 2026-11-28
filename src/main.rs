#![cfg_attr(not(test), windows_subsystem = "windows")]
//! Orbit Moments — local game clipping (replay buffer, clip library) for Windows.
mod assets;
mod audio;
mod capture;
mod games;
mod hotkey;
mod i18n;
mod library;
mod native;
mod pipeline;
mod settings;

use capture::Capture;
use library::Library;
use native::NativeEvent;
use serde_json::{Value, json};
use settings::{Settings, Target};
use capture::EncoderSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HWND;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::window::{Theme, Window, WindowId};
use wry::{WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows, WebViewExtWindows};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const ACCENT: (u8, u8, u8) = (239, 75, 81);

#[derive(Debug)]
enum UserEvent {
    Native(NativeEvent),
    Ipc(String),
    Tick,
    Encoders(EncoderSet),
    LibraryChanged,
    ClipDone { ok: bool, name: String, error: String, recording: bool },
    TrimDone(u64, Result<String, String>),
    ShotDone { ok: bool, name: String, error: String },
}

struct App {
    proxy: EventLoopProxy<UserEvent>,
    data_dir: PathBuf,
    settings: Settings,
    capture: Option<Capture>,
    library: Arc<Mutex<Library>>,
    msg_hwnd: HWND,
    window: Option<Window>,
    webview: Option<WebView>,
    context: Option<WebContext>,
    lang: &'static str,
    hotkey_ok: (bool, bool, bool),
    hotkeys_suspended: bool,
    want_buffer: bool,
    restart_at: Option<Instant>,
    failures: u32,
    saving: bool,
    started: bool,
    show_on_start: bool,
    last_tip: String,
    ffmpeg_missing: bool,
    /// The game being played (foreground game, kept while its window lives).
    game: Option<games::Game>,
    game_seen: Instant,
    /// Settings (with the game's profile applied) the running buffer was started with.
    active: Option<Settings>,
    /// "Only while a game runs" mode: the user paused the buffer for this game.
    user_paused: bool,
    ticks: u64,
}

fn send(proxy: &EventLoopProxy<UserEvent>, e: UserEvent) {
    let _ = proxy.send_event(e);
}

fn unregister(hwnd: HWND, id: i32) {
    let _ = unsafe { windows::Win32::UI::Input::KeyboardAndMouse::UnregisterHotKey(Some(hwnd), id) };
}

impl App {
    fn save_dir(&self) -> PathBuf {
        self.settings.save_dir()
    }

    fn running(&self) -> bool {
        self.capture.as_ref().map(|c| c.is_running()).unwrap_or(false)
    }

    fn recording(&self) -> bool {
        self.capture.as_ref().map(|c| c.recording.is_some()).unwrap_or(false)
    }

    fn init(&mut self, event_loop: &ActiveEventLoop) {
        let proxy = Mutex::new(self.proxy.clone());
        self.msg_hwnd = native::create_message_window(Box::new(move |e| {
            if let Ok(p) = proxy.lock() {
                let _ = p.send_event(UserEvent::Native(e));
            }
        }));
        native::tray_add(self.msg_hwnd, i18n::t(self.lang, "tip-paused"));
        self.refresh_menu();
        self.apply_hotkeys();
        let _ = std::fs::create_dir_all(self.save_dir());
        // Watchdog/status tick once a second; negligible cost when idle.
        let p = self.proxy.clone();
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_millis(1000));
                if p.send_event(UserEvent::Tick).is_err() {
                    break;
                }
            }
        });
        if let Some(cap) = &self.capture {
            let ff = cap.ffmpeg.clone();
            let p = self.proxy.clone();
            std::thread::spawn(move || send(&p, UserEvent::Encoders(capture::detect_encoders(&ff))));
        }
        self.scan_library();
        if self.show_on_start {
            self.open_window(event_loop);
        }
    }

    fn apply_hotkeys(&mut self) {
        let slots = [native::HOTKEY_SAVE, native::HOTKEY_RECORD, native::HOTKEY_SHOT];
        if self.hotkeys_suspended {
            for id in slots {
                unregister(self.msg_hwnd, id);
            }
            return;
        }
        let defaults = Settings::default();
        let mut changed = false;
        let mut ok = [true; 3];
        for (i, id) in slots.into_iter().enumerate() {
            let (current, default, fallbacks): (&mut String, &str, &[&str]) = match i {
                0 => (&mut self.settings.save_hotkey, &defaults.save_hotkey, &hotkey::SAVE_FALLBACKS),
                1 => (&mut self.settings.record_hotkey, &defaults.record_hotkey, &hotkey::RECORD_FALLBACKS),
                _ => (&mut self.settings.screenshot_hotkey, &defaults.screenshot_hotkey, &hotkey::SHOT_FALLBACKS),
            };
            if current.is_empty() && i > 0 {
                unregister(self.msg_hwnd, id);
                continue;
            }
            let mut registered = native::register_hotkey(self.msg_hwnd, id, hotkey::Hotkey::parse(current));
            // The defaults collide with NVIDIA's overlay (Alt+F10 / Alt+F9) on many PCs: fall back once.
            if !registered && current.as_str() == default {
                for alt in fallbacks {
                    if native::register_hotkey(self.msg_hwnd, id, hotkey::Hotkey::parse(alt)) {
                        *current = alt.to_string();
                        registered = true;
                        changed = true;
                        break;
                    }
                }
            }
            ok[i] = registered;
        }
        if changed {
            let _ = self.settings.save(&self.data_dir);
        }
        self.hotkey_ok = (ok[0], ok[1], ok[2]);
    }

    fn refresh_menu(&mut self) {
        let l = self.lang;
        let running = self.running();
        let recording = self.recording();
        native::set_menu(vec![
            (native::CMD_OPEN, i18n::t(l, "open").into(), false, true),
            (0, String::new(), false, true),
            (native::CMD_SAVE, format!("{}\t{}", i18n::t(l, "save"), self.settings.save_hotkey), false, running),
            (native::CMD_RECORD, i18n::t(l, if recording { "record-stop" } else { "record-start" }).into(), false, self.capture.is_some()),
            (native::CMD_SHOT, format!("{}\t{}", i18n::t(l, "screenshot"), self.settings.screenshot_hotkey), false, self.capture.is_some()),
            (native::CMD_PAUSE, i18n::t(l, "pause").into(), !self.want_buffer, self.capture.is_some()),
            (0, String::new(), false, true),
            (native::CMD_QUIT, i18n::t(l, "quit").into(), false, true),
        ]);
        let tip = i18n::t(l, if recording { "tip-recording" } else if running { "tip-running" } else { "tip-paused" }).to_string();
        if tip != self.last_tip {
            native::tray_tooltip(self.msg_hwnd, &tip);
            self.last_tip = tip;
        }
    }

    fn theme(&self) -> Option<Theme> {
        match self.settings.theme.as_str() {
            "dark" => Some(Theme::Dark),
            "light" => Some(Theme::Light),
            _ => None,
        }
    }

    fn open_window(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(w) = &self.window {
            w.set_visible(true);
            w.set_minimized(false);
            w.focus_window();
            return;
        }
        use winit::platform::windows::{IconExtWindows, WindowAttributesExtWindows};
        let icon = winit::window::Icon::from_resource(1, None).ok();
        let attrs = Window::default_attributes()
            .with_title("Orbit Moments")
            .with_inner_size(LogicalSize::new(1200.0, 780.0))
            .with_min_inner_size(LogicalSize::new(860.0, 560.0))
            .with_window_icon(icon.clone())
            .with_taskbar_icon(icon)
            .with_theme(self.theme())
            .with_visible(false);
        let Ok(window) = event_loop.create_window(attrs) else { return };
        let dark = match self.settings.theme.as_str() {
            "dark" => true,
            "light" => false,
            _ => window.theme() == Some(Theme::Dark),
        };
        if self.context.is_none() {
            self.context = Some(WebContext::new(Some(self.data_dir.join("WebView2"))));
        }
        let p = self.proxy.clone();
        let mut builder = WebViewBuilder::new_with_web_context(self.context.as_mut().unwrap())
            .with_https_scheme(true)
            .with_custom_protocol("moments".into(), assets::response)
            .with_background_color(if dark { (14, 15, 19, 255) } else { (243, 244, 247, 255) })
            .with_initialization_script(format!(
                "(function(){{var f=function(){{var d=document.documentElement;if(d&&!d.dataset.theme){{d.dataset.theme={};d.lang={};}}}};f();document.addEventListener('readystatechange',f);}})();",
                json!(if dark { "dark" } else { "light" }),
                json!(self.lang)
            ))
            .with_devtools(cfg!(debug_assertions))
            .with_ipc_handler(move |req| {
                if req.body().len() < 1 << 20 {
                    send(&p, UserEvent::Ipc(req.body().clone()));
                }
            })
            .with_navigation_handler(|url| url.starts_with("https://moments.app/") || url.starts_with("moments://"))
            .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
            .with_url("moments://app/index.html");
        if let Ok(port) = std::env::var("ORBIT_MOMENTS_CDP") {
            builder = builder.with_additional_browser_args(format!("--remote-debugging-port={port}"));
        }
        let Ok(webview) = builder.build(&window) else { return };
        self.map_hosts(&webview);
        app_like(&webview);
        window.set_visible(true);
        self.window = Some(window);
        self.webview = Some(webview);
    }

    fn map_hosts(&self, webview: &WebView) {
        use webview2_com::Microsoft::Web::WebView2::Win32::*;
        use windows_core::Interface;
        let core = webview.webview();
        if let Ok(core3) = core.cast::<ICoreWebView2_3>() {
            let thumbs = self.library.lock().map(|l| l.thumbs.clone()).unwrap_or_default();
            let save = self.save_dir();
            unsafe {
                let _ = core3.ClearVirtualHostNameToFolderMapping(windows_core::w!("clips.moments"));
                let _ = core3.SetVirtualHostNameToFolderMapping(windows_core::w!("clips.moments"), &windows_core::HSTRING::from(save.as_os_str()), COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_ALLOW);
                let _ = core3.SetVirtualHostNameToFolderMapping(windows_core::w!("thumbs.moments"), &windows_core::HSTRING::from(thumbs.as_os_str()), COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_ALLOW);
            }
        }
    }

    /// Close the window and drop WebView2 entirely so the app idles light in the tray.
    fn close_window(&mut self) {
        self.webview = None;
        self.window = None;
    }

    fn quit(&mut self, event_loop: &ActiveEventLoop) {
        if self.recording() {
            self.stop_recording();
        }
        if let Some(cap) = self.capture.as_mut() {
            cap.stop();
        }
        native::tray_remove(self.msg_hwnd);
        self.close_window();
        event_loop.exit();
    }

    fn eval(&self, script: &str) {
        if let Some(w) = &self.webview {
            let _ = w.evaluate_script(script);
        }
    }

    fn reply(&self, id: u64, v: Value) {
        self.eval(&format!("window.__moments&&window.__moments.reply({id},{v})"));
    }

    fn push(&self, name: &str, data: Value) {
        if self.webview.is_some() {
            self.eval(&format!("window.__moments&&window.__moments.push({},{})", json!(name), data));
        }
    }

    fn status_json(&self) -> Value {
        let mut s = self.capture.as_ref().map(|c| serde_json::to_value(&c.status).unwrap()).unwrap_or(json!({"running": false, "paused": true}));
        s["wantBuffer"] = json!(self.want_buffer);
        s["ffmpegMissing"] = json!(self.ffmpeg_missing);
        s["saving"] = json!(self.saving);
        s["hotkeyOk"] = json!({"save": self.hotkey_ok.0, "record": self.hotkey_ok.1, "shot": self.hotkey_ok.2});
        let eff = self.active.clone().unwrap_or_else(|| self.effective());
        s["bufferSeconds"] = json!(eff.buffer_seconds);
        s["fps"] = json!(eff.fps);
        s["bufferMode"] = json!(self.settings.buffer_mode);
        s["game"] = match &self.game {
            Some(g) => json!({"exe": g.exe, "name": g.name, "profile": self.settings.profile(&g.exe).is_some()}),
            None => Value::Null,
        };
        s
    }

    /// Settings with the current game's profile applied.
    fn effective(&self) -> Settings {
        self.settings.for_game(self.game.as_ref().map(|g| g.exe.as_str()))
    }

    fn start_buffer(&mut self) {
        self.want_buffer = true;
        let eff = self.effective();
        if let Some(cap) = self.capture.as_mut() {
            match cap.start(&eff) {
                Ok(()) => self.restart_at = None,
                Err(_) => self.restart_at = Some(Instant::now() + Duration::from_secs(5)),
            }
        }
        self.active = Some(eff);
        self.refresh_menu();
        self.push("status", self.status_json());
    }

    fn pause_buffer(&mut self) {
        self.want_buffer = false;
        self.restart_at = None;
        if self.recording() {
            self.stop_recording();
        }
        if let Some(cap) = self.capture.as_mut() {
            cap.stop();
            cap.status.paused = true;
            cap.status.error.clear();
        }
        self.refresh_menu();
        self.push("status", self.status_json());
    }

    fn current_game(&self) -> String {
        if let Some(g) = &self.game {
            return g.name.clone();
        }
        match &self.effective().target {
            Target::Window { exe } => self.settings.profile(exe).map(|p| p.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| native::app_name_for_exe(exe)),
            _ => native::foreground_app(),
        }
    }

    fn notify(&self, title: &str, body: &str) {
        self.notify_with(title, body, native::Sound::Chime);
    }

    fn notify_with(&self, title: &str, body: &str, sound: native::Sound) {
        if self.settings.notifications {
            native::toast(title, body, ACCENT);
        }
        if self.settings.sound {
            native::play(sound);
        }
    }

    fn save_clip(&mut self) {
        let Some(cap) = self.capture.as_ref() else { return };
        if !cap.is_running() {
            self.notify(i18n::t(self.lang, "buffer-off"), i18n::t(self.lang, "buffer-off-body"));
            return;
        }
        if self.saving {
            return;
        }
        let game = self.current_game();
        let buffer_seconds = self.active.as_ref().map(|a| a.buffer_seconds).unwrap_or(self.settings.buffer_seconds);
        let files = match cap.snapshot(buffer_seconds) {
            Ok(f) => f,
            Err(_) => {
                self.notify(i18n::t(self.lang, "buffer-empty"), "");
                return;
            }
        };
        let seconds = (cap.status.buffered_seconds.round() as u32).clamp(1, buffer_seconds);
        self.saving = true;
        self.notify_with(i18n::t(self.lang, "clip-saved"), &format!("{game} · {seconds} s"), native::Sound::Flash);
        self.finish_clip(files, game, Some(buffer_seconds as f64), false);
    }

    fn finish_clip(&mut self, files: Vec<PathBuf>, game: String, keep_last: Option<f64>, recording: bool) {
        let Some(cap) = self.capture.as_ref() else { return };
        let ff = cap.ffmpeg.clone();
        let (codec, tracks) = cap.output_format();
        let dir = self.save_dir();
        let lib = self.library.clone();
        let limit = self.settings.storage_limit_gb;
        let p = self.proxy.clone();
        std::thread::spawn(move || {
            let _ = std::fs::create_dir_all(&dir);
            let base = pipeline::clip_base_name(&game, &local_stamp());
            let name = pipeline::unique_name(&base, |n| dir.join(n).exists());
            let part = dir.join(format!("{name}.part"));
            let result = capture::join_segments(&ff, &files, &part, keep_last, codec, tracks).and_then(|_| std::fs::rename(&part, dir.join(&name)).map_err(|e| e.to_string()));
            if let Some(d) = files.first().and_then(|f| f.parent()) {
                let _ = std::fs::remove_dir_all(d);
            }
            match result {
                Ok(()) => {
                    let file = dir.join(&name);
                    let mut m = library::ClipMeta { game: game.clone(), created: capture::unix_millis() as u64 / 1000, ..Default::default() };
                    if let Ok(md) = std::fs::metadata(&file) {
                        m.size = md.len();
                        m.mtime = md.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
                    }
                    if let Ok(mut l) = lib.lock() {
                        l.probe(&file, &name, &mut m, &ff);
                        l.clips.insert(name.clone(), m);
                        l.save();
                        l.cleanup(&dir, limit);
                    }
                    send(&p, UserEvent::ClipDone { ok: true, name, error: String::new(), recording });
                }
                Err(e) => {
                    let _ = std::fs::remove_file(&part);
                    send(&p, UserEvent::ClipDone { ok: false, name, error: e, recording });
                }
            }
        });
    }

    fn toggle_recording(&mut self) {
        if self.recording() {
            self.stop_recording();
            return;
        }
        let game = self.current_game();
        let eff = self.effective();
        let Some(cap) = self.capture.as_mut() else { return };
        let auto = !cap.is_running();
        if auto {
            if cap.start(&eff).is_err() {
                self.push("status", self.status_json());
                return;
            }
            self.active = Some(eff);
        }
        let Some(cap) = self.capture.as_mut() else { return };
        cap.start_recording(auto, game);
        self.notify(i18n::t(self.lang, "rec-started"), &self.settings.record_hotkey);
        self.refresh_menu();
        self.push("status", self.status_json());
    }

    fn stop_recording(&mut self) {
        let want = self.want_buffer;
        let Some(cap) = self.capture.as_mut() else { return };
        let Some((files, rec)) = cap.stop_recording() else { return };
        if rec.auto_started_buffer && !want {
            cap.stop();
            cap.status.paused = true;
        }
        let secs = rec.started.elapsed().as_secs();
        if files.is_empty() {
            let _ = std::fs::remove_dir_all(&rec.dir);
        } else {
            self.saving = true;
            self.notify_with(i18n::t(self.lang, "rec-saved"), &format!("{} · {}:{:02}", rec.game, secs / 60, secs % 60), native::Sound::Flash);
            self.finish_clip(files, rec.game.clone(), None, true);
        }
        self.refresh_menu();
        self.push("status", self.status_json());
    }

    fn screenshot(&mut self) {
        let Some(cap) = self.capture.as_ref() else { return };
        let eff = self.effective();
        let (source, _) = match capture::Capture::resolve_source(&eff) {
            Ok(s) => s,
            Err(e) => {
                native::toast(i18n::t(self.lang, "shot-failed"), &e, ACCENT);
                return;
            }
        };
        let ff = cap.ffmpeg.clone();
        let game = self.current_game();
        let cursor = eff.capture_cursor;
        let dir = self.save_dir();
        let lib = self.library.clone();
        let p = self.proxy.clone();
        std::thread::spawn(move || {
            let _ = std::fs::create_dir_all(&dir);
            let base = pipeline::clip_base_name(&game, &local_stamp());
            let name = pipeline::unique_name_ext(&base, "png", |n| dir.join(n).exists());
            let part = dir.join(format!("{name}.part"));
            let result = capture::screenshot(&ff, &source, cursor, &part).and_then(|_| std::fs::rename(&part, dir.join(&name)).map_err(|e| e.to_string()));
            match result {
                Ok(()) => {
                    let file = dir.join(&name);
                    let mut m = library::ClipMeta { game, created: capture::unix_millis() as u64 / 1000, ..Default::default() };
                    if let Ok(md) = std::fs::metadata(&file) {
                        m.size = md.len();
                        m.mtime = md.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
                    }
                    if let Ok(mut l) = lib.lock() {
                        l.probe(&file, &name, &mut m, &ff);
                        l.clips.insert(name.clone(), m);
                        l.save();
                    }
                    send(&p, UserEvent::ShotDone { ok: true, name, error: String::new() });
                }
                Err(e) => {
                    let _ = std::fs::remove_file(&part);
                    send(&p, UserEvent::ShotDone { ok: false, name, error: e });
                }
            }
        });
    }

    fn scan_library(&self) {
        let Some(cap) = self.capture.as_ref() else { return };
        let ff = cap.ffmpeg.clone();
        let lib = self.library.clone();
        let dir = self.save_dir();
        let p = self.proxy.clone();
        let limit = self.settings.storage_limit_gb;
        std::thread::spawn(move || {
            // probe outside the lock so the UI thread never waits on ffmpeg
            let mut copy = match lib.lock() {
                Ok(l) => Library { path: l.path.clone(), thumbs: l.thumbs.clone(), clips: l.clips.clone(), collections: l.collections.clone() },
                Err(_) => return,
            };
            copy.scan(&dir, &ff);
            if let Ok(mut l) = lib.lock() {
                let mut merged = copy.clips;
                for (name, m) in merged.iter_mut() {
                    if let Some(cur) = l.clips.get(name) {
                        m.favorite = cur.favorite;
                        m.tags = cur.tags.clone();
                        if !cur.game.is_empty() {
                            m.game = cur.game.clone();
                        }
                    }
                }
                // clips saved while we were scanning
                for (name, m) in l.clips.iter() {
                    if !merged.contains_key(name) && dir.join(name).exists() {
                        merged.insert(name.clone(), m.clone());
                    }
                }
                l.clips = merged;
                let names: Vec<String> = l.clips.keys().cloned().collect();
                for c in l.collections.iter_mut() {
                    c.clips.retain(|n| names.contains(n));
                }
                l.save();
                l.cleanup(&dir, limit);
            }
            send(&p, UserEvent::LibraryChanged);
        });
    }

    fn clips_json(&self) -> Value {
        self.library.lock().map(|l| l.json()).unwrap_or(json!([]))
    }

    fn info_json(&self) -> Value {
        let mons: Vec<Value> = native::monitors().into_iter().map(|m| json!({"index": m.index, "name": m.name, "width": m.width, "height": m.height, "primary": m.primary})).collect();
        let encoders = self.capture.as_ref().map(|c| json!(c.encoders)).unwrap_or(json!({}));
        let win11 = self.capture.as_ref().map(|c| c.win11).unwrap_or(false);
        let total = self.library.lock().map(|l| l.total_bytes()).unwrap_or(0);
        json!({
            "version": VERSION,
            "monitors": mons,
            "encoders": encoders,
            "saveDir": self.save_dir(),
            "totalBytes": total,
            "autostart": native::autostart_enabled(),
            "lang": self.lang,
            "win11": win11,
            "collections": self.library.lock().map(|l| l.collections_json()).unwrap_or(json!([])),
        })
    }

    fn apply_settings(&mut self, new: Settings) {
        let old = std::mem::replace(&mut self.settings, new);
        let _ = self.settings.save(&self.data_dir);
        if self.settings.start_with_windows != native::autostart_enabled() {
            native::set_autostart(self.settings.start_with_windows);
        }
        self.lang = self.settings.resolved_language(native::system_is_polish());
        self.apply_hotkeys();
        if old.save_dir() != self.save_dir() {
            let _ = std::fs::create_dir_all(self.save_dir());
            if let Some(w) = &self.webview {
                self.map_hosts(w);
            }
            if let Ok(mut l) = self.library.lock() {
                l.clips.clear();
            }
            self.scan_library();
        } else if old.storage_limit_gb != self.settings.storage_limit_gb && self.settings.storage_limit_gb > 0 {
            let dir = self.save_dir();
            if let Ok(mut l) = self.library.lock() {
                l.cleanup(&dir, self.settings.storage_limit_gb);
            }
        }
        if old.theme != self.settings.theme {
            if let Some(w) = &self.window {
                w.set_theme(self.theme());
            }
        }
        if self.settings.buffer_mode != old.buffer_mode {
            self.user_paused = false;
            if self.settings.buffer_mode == "games" && self.game.is_none() && self.want_buffer && !self.recording() {
                self.pause_buffer();
            }
        }
        let eff = self.effective();
        let was = self.active.clone().unwrap_or(old);
        if was.capture_changed(&eff) && !self.recording() && self.running() {
            if let Some(cap) = self.capture.as_mut() {
                cap.failed.clear();
            }
            self.start_buffer();
        }
        self.refresh_menu();
    }

    fn toggle_buffer(&mut self) {
        if self.want_buffer {
            self.user_paused = true;
            self.pause_buffer();
        } else {
            self.user_paused = false;
            self.start_buffer();
        }
    }

    fn clip_path(&self, args: &Value) -> Option<PathBuf> {
        let name = library::safe_name(args["name"].as_str()?)?;
        let p = self.save_dir().join(name);
        p.exists().then_some(p)
    }

    fn handle_ipc(&mut self, body: &str) {
        let Ok(msg) = serde_json::from_str::<Value>(body) else { return };
        let id = msg["id"].as_u64().unwrap_or(0);
        let args = &msg["args"];
        match msg["cmd"].as_str().unwrap_or("") {
            "init" => {
                let v = json!({"settings": self.settings, "status": self.status_json(), "clips": self.clips_json(), "info": self.info_json()});
                self.reply(id, v);
            }
            "status" => self.reply(id, self.status_json()),
            "info" => self.reply(id, self.info_json()),
            "clips" => {
                self.reply(id, self.clips_json());
                self.scan_library();
            }
            "saveSettings" => match serde_json::from_value::<Settings>(args["settings"].clone()) {
                Ok(s) => {
                    let mut s = s.sanitized();
                    if let Some(h) = hotkey::normalize(&s.save_hotkey) {
                        s.save_hotkey = h;
                    }
                    if let Some(h) = hotkey::normalize(&s.record_hotkey) {
                        s.record_hotkey = h;
                    }
                    self.apply_settings(s);
                    self.reply(id, json!({"ok": true, "settings": self.settings, "status": self.status_json(), "info": self.info_json()}));
                }
                Err(e) => self.reply(id, json!({"ok": false, "error": e.to_string()})),
            },
            "suspendHotkeys" => {
                self.hotkeys_suspended = args["value"].as_bool().unwrap_or(false);
                self.apply_hotkeys();
                self.reply(id, json!({"ok": true}));
            }
            "checkHotkey" => {
                let text = args["text"].as_str().unwrap_or("");
                self.reply(id, json!({"normalized": hotkey::normalize(text)}));
            }
            "saveClip" => {
                self.save_clip();
                self.reply(id, json!({"ok": true}));
            }
            "toggleBuffer" => {
                self.toggle_buffer();
                self.reply(id, self.status_json());
            }
            "screenshot" => {
                self.screenshot();
                self.reply(id, json!({"ok": true}));
            }
            "toggleRecording" => {
                self.toggle_recording();
                self.reply(id, self.status_json());
            }
            "rename" => {
                let result = (|| {
                    let from = self.clip_path(args)?;
                    let stem = pipeline::sanitize_file_stem(args["title"].as_str()?);
                    if stem.is_empty() {
                        return None;
                    }
                    let old = from.file_name()?.to_string_lossy().to_string();
                    let ext = if library::is_image_name(&old) { "png" } else { "mp4" };
                    let dir = self.save_dir();
                    let new = if format!("{stem}.{ext}").eq_ignore_ascii_case(&old) {
                        format!("{stem}.{ext}")
                    } else {
                        pipeline::unique_name_ext(&stem, ext, |n| dir.join(n).exists())
                    };
                    std::fs::rename(&from, dir.join(&new)).ok()?;
                    if let Ok(mut l) = self.library.lock() {
                        l.rename(&old, &new);
                    }
                    Some(new)
                })();
                self.reply(id, json!({"ok": result.is_some(), "name": result, "clips": self.clips_json()}));
            }
            "favorite" => {
                let name = args["name"].as_str().unwrap_or("").to_string();
                let value = args["value"].as_bool().unwrap_or(false);
                if let Ok(mut l) = self.library.lock() {
                    if let Some(m) = l.clips.get_mut(&name) {
                        m.favorite = value;
                    }
                    l.save();
                }
                self.reply(id, json!({"ok": true}));
            }
            "delete" => {
                let ok = self.clip_path(args).map(|p| native::recycle(&p)).unwrap_or(false);
                if ok {
                    if let Ok(mut l) = self.library.lock() {
                        l.remove(args["name"].as_str().unwrap_or(""));
                    }
                }
                self.reply(id, json!({"ok": ok, "clips": self.clips_json(), "collections": self.library.lock().map(|l| l.collections_json()).unwrap_or(json!([]))}));
            }
            "tags" => {
                let name = args["name"].as_str().unwrap_or("");
                let tags: Vec<String> = args["tags"].as_array().map(|a| a.iter().filter_map(|t| t.as_str().map(String::from)).collect()).unwrap_or_default();
                let r = self.library.lock().ok().and_then(|mut l| l.set_tags(name, &tags));
                self.reply(id, json!({"ok": r.is_some(), "tags": r}));
            }
            "collection" => {
                let action = args["action"].as_str().unwrap_or("");
                let name = args["collection"].as_str().unwrap_or("");
                let ok = match self.library.lock() {
                    Ok(mut l) => match action {
                        "create" => l.create_collection(name),
                        "delete" => {
                            l.delete_collection(name);
                            true
                        }
                        "rename" => l.rename_collection(name, args["to"].as_str().unwrap_or("")),
                        "add" | "remove" => l.set_in_collection(name, args["clip"].as_str().unwrap_or(""), action == "add"),
                        _ => false,
                    },
                    Err(_) => false,
                };
                self.reply(id, json!({"ok": ok, "collections": self.library.lock().map(|l| l.collections_json()).unwrap_or(json!([]))}));
            }
            "audioDevices" => {
                let outs: Vec<Value> = audio::outputs().into_iter().map(|(id, name)| json!({"id": id, "name": name})).collect();
                let mics: Vec<Value> = audio::microphones().into_iter().map(|(id, name)| json!({"id": id, "name": name})).collect();
                self.reply(id, json!({"outputs": outs, "inputs": mics}));
            }
            "reveal" => {
                if let Some(p) = self.clip_path(args) {
                    native::reveal(&p);
                }
                self.reply(id, json!({"ok": true}));
            }
            "copy" => {
                let hwnd = self.webview.as_ref().map(|w| w.hwnd()).unwrap_or(self.msg_hwnd);
                let ok = self.clip_path(args).map(|p| native::copy_file_to_clipboard(hwnd, &p)).unwrap_or(false);
                self.reply(id, json!({"ok": ok}));
            }
            "openFolder" => {
                let _ = std::fs::create_dir_all(self.save_dir());
                native::open_folder(&self.save_dir());
                self.reply(id, json!({"ok": true}));
            }
            "pickFolder" => {
                let owner = self.webview.as_ref().map(|w| w.hwnd()).unwrap_or(self.msg_hwnd);
                let picked = native::pick_folder(owner, &self.save_dir());
                self.reply(id, json!({"path": picked}));
            }
            "windows" => {
                let mut seen = std::collections::HashSet::new();
                let rows: Vec<Value> = native::windows_list()
                    .into_iter()
                    .filter(|w| seen.insert(w.exe.to_ascii_lowercase()))
                    .map(|w| json!({"exe": w.exe, "title": w.title, "width": w.width, "height": w.height}))
                    .collect();
                self.reply(id, json!(rows));
            }
            "mics" => {
                let rows: Vec<Value> = audio::microphones().into_iter().map(|(id, name)| json!({"id": id, "name": name})).collect();
                self.reply(id, json!(rows));
            }
            "trim" | "export" => self.export(id, args),
            "hide" => self.close_window(),
            "quit" => unsafe {
                use windows::Win32::Foundation::{LPARAM, WPARAM};
                let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(Some(self.msg_hwnd), windows::Win32::UI::WindowsAndMessaging::WM_COMMAND, WPARAM(native::CMD_QUIT as usize), LPARAM(0));
            },
            _ => self.reply(id, json!({"ok": false, "error": "unknown"})),
        }
    }

    fn export(&mut self, id: u64, args: &Value) {
        let Some(path) = self.clip_path(args).filter(|p| !library::is_image_name(&p.to_string_lossy())) else {
            self.reply(id, json!({"ok": false, "error": "bad-args"}));
            return;
        };
        let range = match (args["start"].as_f64(), args["end"].as_f64()) {
            (Some(start), Some(end)) => {
                if !(start >= 0.0 && end > start + 0.2) {
                    self.reply(id, json!({"ok": false, "error": "bad-range"}));
                    return;
                }
                Some((start, end))
            }
            _ => None,
        };
        let mix = match (args["game"].as_f64(), args["mic"].as_f64()) {
            (Some(g), Some(m)) => Some((g.clamp(0.0, 2.0) as f32, m.clamp(0.0, 2.0) as f32)),
            _ => None,
        };
        if range.is_none() && mix.is_none() {
            self.reply(id, json!({"ok": false, "error": "nothing-to-do"}));
            return;
        }
        let job = capture::ExportJob { range, mix };
        let suffix = if range.is_some() { "trim" } else { "mix" };
        let replace = args["replace"].as_bool().unwrap_or(false);
        let Some(cap) = self.capture.as_ref() else { return };
        let ff = cap.ffmpeg.clone();
        let enc = capture::pick_encoder(&self.settings.encoder, self.settings.codec, &cap.encoders, &cap.failed).0;
        let kbps = self.settings.effective_bitrate_kbps(1080).max(8000);
        let lib = self.library.clone();
        let dir = self.save_dir();
        let p = self.proxy.clone();
        std::thread::spawn(move || {
            let name = path.file_name().unwrap().to_string_lossy().to_string();
            let stem = name.trim_end_matches(".mp4").to_string();
            let new_name = pipeline::unique_name(&format!("{stem} ({suffix})"), |n| dir.join(n).exists());
            let part = dir.join(format!("{new_name}.part"));
            let r = capture::export(&ff, &path, &part, &job, &enc, kbps).and_then(|_| {
                let meta = lib.lock().ok().and_then(|l| l.clips.get(&name).cloned()).unwrap_or_default();
                let final_name = if replace {
                    if !native::recycle(&path) {
                        return Err("recycle-failed".to_string());
                    }
                    name.clone()
                } else {
                    new_name.clone()
                };
                std::fs::rename(&part, dir.join(&final_name)).map_err(|e| e.to_string())?;
                if let Ok(mut l) = lib.lock() {
                    let mut m = library::ClipMeta {
                        game: meta.game,
                        tags: meta.tags,
                        favorite: meta.favorite && replace,
                        created: if replace { meta.created } else { capture::unix_millis() as u64 / 1000 },
                        ..Default::default()
                    };
                    if let Ok(md) = std::fs::metadata(dir.join(&final_name)) {
                        m.size = md.len();
                        m.mtime = md.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
                    }
                    l.probe(&dir.join(&final_name), &final_name, &mut m, &ff);
                    l.clips.insert(final_name.clone(), m);
                    l.save();
                }
                Ok(final_name)
            });
            if r.is_err() {
                let _ = std::fs::remove_file(&part);
            }
            send(&p, UserEvent::TrimDone(id, r));
        });
    }

    /// Follow the foreground game: profiles, naming and the "only while a game runs" mode.
    fn track_game(&mut self) {
        let games_mode = self.settings.buffer_mode == "games";
        if !(self.settings.detect_games || games_mode || !self.settings.profiles.is_empty()) {
            self.game = None;
            return;
        }
        let before = self.game.as_ref().map(|g| g.exe.clone());
        if let Some(g) = games::detect(&self.settings) {
            self.game = Some(g);
            self.game_seen = Instant::now();
        } else if let Some(g) = &self.game {
            if g.via_profile && self.settings.profile(&g.exe).is_none() {
                // its profile was removed, so it no longer counts as a game
                self.game = None;
            } else if native::window_alive(g.hwnd) {
                self.game_seen = Instant::now();
            } else if self.game_seen.elapsed() >= Duration::from_secs(30) {
                // grace period: a clip can still be saved right after the game closes
                self.game = None;
            }
        }
        let now = self.game.as_ref().map(|g| g.exe.clone());
        if before != now {
            self.user_paused = false;
        }
        if self.capture.is_none() || self.recording() || self.saving {
            return;
        }
        if games_mode {
            if self.game.is_some() && !self.want_buffer && !self.user_paused {
                self.start_buffer();
                let name = self.game.as_ref().map(|g| g.name.clone()).unwrap_or_default();
                if self.settings.notifications {
                    native::toast(i18n::t(self.lang, "game-buffer"), &name, ACCENT);
                }
                return;
            }
            if self.game.is_none() && self.want_buffer {
                self.pause_buffer();
                self.user_paused = false;
                return;
            }
        }
        // a profile changes the capture settings: restart the buffer with them
        if self.running() {
            let eff = self.effective();
            if self.active.as_ref().map(|a| a.capture_changed(&eff)).unwrap_or(false) {
                self.start_buffer();
            }
        }
    }

    fn tick(&mut self) {
        self.ticks += 1;
        if self.ticks % 2 == 0 {
            self.track_game();
        }
        let mut died = false;
        if let Some(cap) = self.capture.as_mut() {
            if cap.check_exit().is_some() {
                died = true;
            }
        }
        let recording = self.recording();
        if let Some(cap) = self.capture.as_mut() {
            if !recording && cap.window_gone() {
                cap.stop();
                self.restart_at = Some(Instant::now() + Duration::from_secs(2));
            }
        }
        if died {
            self.failures += 1;
            let delay = (2u64 << self.failures.min(4)).min(30);
            self.restart_at = Some(Instant::now() + Duration::from_secs(delay));
            if self.recording() {
                self.stop_recording();
            }
        }
        let want = self.want_buffer;
        let eff = self.effective();
        let mut started = false;
        if let Some(cap) = self.capture.as_mut() {
            if want && !cap.is_running() {
                if let Some(at) = self.restart_at {
                    if Instant::now() >= at {
                        match cap.start(&eff) {
                            Ok(()) => {
                                self.restart_at = None;
                                started = true;
                            }
                            Err(_) => self.restart_at = Some(Instant::now() + Duration::from_secs(5)),
                        }
                    }
                }
            }
        }
        if started {
            self.active = Some(eff);
        }
        let buffer_seconds = self.active.as_ref().map(|a| a.buffer_seconds).unwrap_or(self.settings.buffer_seconds);
        if let Some(cap) = self.capture.as_mut() {
            cap.refresh_status(buffer_seconds);
            if cap.is_running() && cap.status.buffered_seconds >= 10.0 {
                self.failures = 0;
            }
        }
        self.refresh_menu();
        if self.webview.is_some() {
            self.push("status", self.status_json());
        }
    }
}

fn local_stamp() -> String {
    use windows::Win32::System::SystemInformation::GetLocalTime;
    let t = unsafe { GetLocalTime() };
    format!("{:04}-{:02}-{:02} {:02}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

impl ApplicationHandler<UserEvent> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        event_loop.set_control_flow(ControlFlow::Wait);
        if !self.started {
            self.started = true;
            self.init(event_loop);
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        if let WindowEvent::CloseRequested = event {
            if self.settings.minimize_to_tray {
                self.close_window();
            } else {
                self.quit(event_loop);
            }
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::Native(e) => match e {
                NativeEvent::Hotkey(native::HOTKEY_SAVE) => self.save_clip(),
                NativeEvent::Hotkey(native::HOTKEY_RECORD) => self.toggle_recording(),
                NativeEvent::Hotkey(native::HOTKEY_SHOT) => self.screenshot(),
                NativeEvent::Hotkey(_) => {}
                NativeEvent::TrayOpen | NativeEvent::ShowRequest => self.open_window(event_loop),
                NativeEvent::Command(cmd) => match cmd {
                    native::CMD_OPEN => self.open_window(event_loop),
                    native::CMD_SAVE => self.save_clip(),
                    native::CMD_RECORD => self.toggle_recording(),
                    native::CMD_SHOT => self.screenshot(),
                    native::CMD_PAUSE => self.toggle_buffer(),
                    native::CMD_QUIT => self.quit(event_loop),
                    _ => {}
                },
            },
            UserEvent::Ipc(body) => self.handle_ipc(&body),
            UserEvent::Tick => self.tick(),
            UserEvent::Encoders(list) => {
                // restart when the buffer started on the software fallback before detection finished
                let restart = self.capture.as_ref().map(|c| {
                    c.is_running() && capture::pick_encoder(&self.settings.encoder, self.settings.codec, &list, &c.failed) != capture::pick_encoder(&self.settings.encoder, self.settings.codec, &c.encoders, &c.failed)
                }).unwrap_or(false) && !self.recording();
                if let Some(cap) = self.capture.as_mut() {
                    cap.encoders = list;
                }
                if restart {
                    self.start_buffer();
                }
                self.push("info", self.info_json());
            }
            UserEvent::LibraryChanged => {
                self.push("clips", self.clips_json());
                self.push("info", self.info_json());
            }
            UserEvent::ClipDone { ok, name, error, recording } => {
                self.saving = false;
                if !ok {
                    native::toast(i18n::t(self.lang, "clip-failed"), &error, ACCENT);
                }
                self.push("clipSaved", json!({"ok": ok, "name": name, "error": error, "recording": recording}));
                self.push("clips", self.clips_json());
                self.push("info", self.info_json());
            }
            UserEvent::ShotDone { ok, name, error } => {
                if ok {
                    self.notify_with(i18n::t(self.lang, "shot-saved"), &name, native::Sound::Shutter);
                } else {
                    native::toast(i18n::t(self.lang, "shot-failed"), &error, ACCENT);
                }
                self.push("shotSaved", json!({"ok": ok, "name": name, "error": error}));
                self.push("clips", self.clips_json());
            }
            UserEvent::TrimDone(id, r) => {
                let v = match r {
                    Ok(name) => json!({"ok": true, "name": name, "clips": self.clips_json()}),
                    Err(e) => json!({"ok": false, "error": e}),
                };
                self.reply(id, v);
            }
        }
    }
}

fn main() {
    unsafe {
        let _ = windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(windows_core::w!("Orbit.Moments"));
    }
    let data_dir = settings::data_dir();
    let instance = std::env::var("ORBIT_MOMENTS_INSTANCE").unwrap_or_else(|_| "OrbitMoments.SingleInstance".into());
    if !native::single_instance(&instance) {
        return;
    }
    let _ = std::fs::create_dir_all(&data_dir);
    let mut settings = Settings::load(&data_dir);
    if !data_dir.join("settings.json").exists() {
        let _ = settings.save(&data_dir);
    }
    settings.start_with_windows = native::autostart_enabled();
    let tray_start = std::env::args().any(|a| a == "--tray");
    let ffmpeg = capture::find_ffmpeg();
    let lang = settings.resolved_language(native::system_is_polish());
    let library = Arc::new(Mutex::new(Library::load(&data_dir)));
    let event_loop = EventLoop::<UserEvent>::with_user_event().build().expect("event loop");
    let want_buffer = settings.buffer_on_start && ffmpeg.is_some() && settings.buffer_mode != "games";
    let mut app = App {
        proxy: event_loop.create_proxy(),
        capture: ffmpeg.clone().map(|f| Capture::new(f, &data_dir)),
        ffmpeg_missing: ffmpeg.is_none(),
        data_dir,
        library,
        msg_hwnd: HWND::default(),
        window: None,
        webview: None,
        context: None,
        lang,
        hotkey_ok: (true, true, true),
        hotkeys_suspended: false,
        want_buffer,
        restart_at: if want_buffer { Some(Instant::now()) } else { None },
        failures: 0,
        saving: false,
        started: false,
        show_on_start: !(tray_start || settings.start_minimized),
        last_tip: String::new(),
        game: None,
        game_seen: Instant::now(),
        active: None,
        user_paused: false,
        ticks: 0,
        settings,
    };
    let _ = event_loop.run_app(&mut app);
    if let Some(cap) = app.capture.as_mut() {
        cap.stop();
    }
}

/// Make WebView2 behave like an app rather than a browser: no status bar, no pinch/Ctrl+wheel zoom and,
/// in release builds, no browser shortcuts (Ctrl+R, Ctrl+P, F5, Alt+Left, F12, ...). The right-click
/// menu is handled in ui/app.js so text fields keep Cut/Copy/Paste.
fn app_like(webview: &WebView) {
    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    use windows_core::Interface;
    unsafe {
        let Ok(settings) = webview.webview().Settings() else { return };
        let _ = settings.SetIsStatusBarEnabled(false);
        let _ = settings.SetIsZoomControlEnabled(false);
        if !cfg!(debug_assertions) {
            if let Ok(s3) = settings.cast::<ICoreWebView2Settings3>() {
                let _ = s3.SetAreBrowserAcceleratorKeysEnabled(false);
            }
        }
        if let Ok(s5) = settings.cast::<ICoreWebView2Settings5>() {
            let _ = s5.SetIsPinchZoomEnabled(false);
        }
    }
}
