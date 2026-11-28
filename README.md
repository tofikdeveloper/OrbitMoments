# Orbit Moments

Local game clipping for Windows, from the Orbit family. A replay buffer keeps the last N seconds of your game; one hotkey saves them as an MP4 clip. Everything stays on your PC: there's no account and no cloud.

> [!WARNING]
> **Beta.** Orbit Moments is still in development. Features, settings, the look and the file formats may change a lot before the first stable release, and things can break. There are no downloads yet: no installer or release is published, so for now you can only build it from source.

## Screenshots

| | |
|---|---|
| ![Clip library](screenshots/Orbit-Moments-0.2-01-library.png) | ![Hover preview](screenshots/Orbit-Moments-0.2-02-hover-preview.png) |
| Clip library, grouped by day | Muted preview on hover |
| ![Viewer](screenshots/Orbit-Moments-0.2-03-viewer.png) | ![Games](screenshots/Orbit-Moments-0.2-04-games.png) |
| Viewer with trim, tags and tracks | Games, stats and profiles |
| ![Capture settings](screenshots/Orbit-Moments-0.2-05-capture.png) | ![Codec settings](screenshots/Orbit-Moments-0.2-06-capture-codec.png) |
| Capture source | Codec, encoder and quality |
| ![Audio](screenshots/Orbit-Moments-0.2-07-audio.png) | ![General](screenshots/Orbit-Moments-0.2-08-general.png) |
| Audio devices and tracks | General settings |
| ![Library, light theme](screenshots/Orbit-Moments-0.2-09-library-light.png) | ![Games, light theme](screenshots/Orbit-Moments-0.2-10-games-light.png) |
| Light theme | Light theme |

The UI follows the system language; these screenshots are in Polish.

## Features

- **Replay buffer.** Captures a whole screen or a chosen monitor (DXGI Desktop Duplication) or one game window (Windows.Graphics.Capture, found by its .exe name). It encodes H.264, HEVC or AV1 on the GPU (NVENC, AMF or Quick Sync, detected per codec) or on the CPU (x264, x265, SVT-AV1). The buffer is a ring of 2-second segments on disk, so RAM use stays flat whatever the buffer length.
- **GPU scaling.** When a lower resolution is set, window capture scales on the GPU inside Windows.Graphics.Capture. Monitors scale on the GPU on Windows 11; Windows 10 would draw a yellow capture border, so there it scales on the CPU.
- **Audio.** Game/system audio (WASAPI loopback) from the default or a chosen output, plus an optional microphone, each with its own volume and a live level meter. The default device is followed when Windows switches it. With **separate tracks** on, clips carry three AAC tracks (Mix, Game, Microphone), so the balance can be changed after recording. An audio offset (±300 ms) corrects A/V sync if needed.
- **Games.** Games are detected from Steam, Epic, Riot, GOG, Ubisoft, EA and Xbox folders and from anything running full screen. Per-game profiles change the buffer length, FPS, resolution and source while that game runs. The buffer can run always or only while a game runs.
- **Hotkeys.** Save clip (default `Alt+F10`), start/stop recording (`Alt+F9`) and screenshot (`Alt+F11`, one PNG frame at native size). If another app owns a default, for example the NVIDIA overlay, Orbit Moments falls back to a `Ctrl+Alt` variant and shows the key it actually uses.
- **Toast.** A small Orbit-style card appears in the corner when a clip is saved. It doesn't take focus, and an optional chime plays with it.
- **Manual recording.** Start/stop from the app, the tray or the hotkey.
- **Clip library.** A grid with thumbnails that play a muted preview on hover. Search by title, game or #tag; filter by game; sort by date, length, size or game. Favourites, screenshots and your own collections each get a tab. You can play clips, trim them frame-accurately, remix the game and microphone tracks, tag them, rename, delete to the Recycle Bin, show them in the folder or copy the file to the clipboard.
- **Statistics.** Clip count, space and total length, and a per-game breakdown that filters the library on click.
- **Settings.** Buffer length, resolution (never upscales), FPS, quality preset or custom bitrate, codec, encoder, source, cursor, audio devices and volumes, hotkeys, save folder, and a storage limit with auto-cleanup (oldest first, favourites kept). General: start with Windows, start minimized, close-to-tray, language (system, English or Polish), theme (system, light or dark), toast and sound.
- **Gamer-style look.** Dark by default (light is available), an icon rail, a top bar with search, the live buffer status and a big Save clip button, and a clip feed of large thumbnails grouped by day. Settings keep the Orbit family's cards and switches in Orbit Moments red.
- **Tray.** Open, save clip, record, screenshot, pause buffer and quit. The app runs as a single instance: a second launch brings the first window forward.
- **Light when idle.** Closing the window destroys WebView2. In the tray the app uses about 11 MB with the buffer paused. With the buffer running there's also one ffmpeg process.

## Build

Needs Rust (MSVC) and `ffmpeg.exe` (on PATH while developing, or next to the exe under `ffmpeg\`).

```powershell
cargo test            # unit tests (pure logic)
cargo build --release # target\release\OrbitMoments.exe
```

To rebuild the icons from `assets\icon.svg`, run `cargo run --example make_icon`.

To build the installer (Inno Setup 7), run `installer\build.ps1`. It bundles `ffmpeg.exe` and its license. `-QaBuild` produces a copy with its own AppId for testing.

## Tests

- `cargo test` runs the unit tests for settings and profiles, hotkeys, the ffmpeg pipeline arguments (codecs, sources, audio tracks), segment planning, naming, the library and collections, game detection, the audio mixer and i18n.
- `qa/av-sync.cjs` measures A/V sync with a flashing, beeping test window. See `qa/README.md`.
- `qa/run-e2e.sh [exe]` runs the end-to-end check through WebView2 CDP. See `qa/README.md`.

## Data

- Settings, library metadata, thumbnails and the buffer are in `%APPDATA%\Orbit Moments`.
- Clips are saved to `%USERPROFILE%\Videos\Orbit Moments` by default.

## License

MIT. ffmpeg is a separate GPL program. See `THIRD-PARTY-NOTICES.txt`.
