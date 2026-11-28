# QA

The end-to-end check drives a real instance through WebView2's DevTools protocol. It never captures the desktop. The app is started with `ORBIT_MOMENTS_QA_WINDOW_ONLY=1`, which makes it refuse any capture target other than a window and any save folder other than a fixture folder. Screenshots come from the WebView (`work/qa/*.png`), and the toast is grabbed with `PrintWindow` on its own HWND (`qa/toast-shot.ps1`).

1. Open the test window that the fixture settings capture:

   ```powershell
   ffplay -window_title OrbitMomentsTestWindow -x 640 -y 360 -f lavfi -i testsrc2=s=640x360:r=60 -an
   ```

2. Build the app, then run the suite:

   ```powershell
   bash qa/run-e2e.sh target/release/OrbitMoments.exe
   ```

   The suite needs `playwright-core`. It uses `../orbit-rust/node_modules` unless `NODE_PATH` points elsewhere.

The suite covers:

- the buffer runs and the hotkey saves an MP4 (H.264 + AAC, about the buffer length) with the game name and a thumbnail
- playback in the app
- trim (5.0 s selection → 5.0 s file)
- rename, favourite, copy to clipboard and delete (to the Recycle Bin)
- a manual recording
- hover preview in the grid
- the screenshot hotkey (PNG at native size, Screenshots tab, viewer)
- tags, search by #tag, a new collection and its tab, sorting by length and by game
- microphone with separate tracks (Mix / Game / Microphone), a remix export with the mic at 0 %; both clips are deleted right after the check and nobody listens to them
- HEVC and AV1 buffers: the clip has the right codec and plays in the app
- a game profile for `ffplay.exe` (30 fps, 30 s buffer, own name): the test window is brought to the front, detected, and the profile applied; then "only while a game runs" pauses the buffer once the profile is removed
- per-game statistics and filtering the library from them
- the game window is closed and opened again: the buffer finds the new window by itself
- settings written to disk and kept after the window closes and reopens
- the "start with Windows" Run entry (using its own value name, `OrbitMomentsQA`)
- the tray icon and its commands (pause, resume, save, open, quit)
- closing to the tray frees WebView2
- single instance

Note: the delete steps move `QA renamed clip.mp4` and the two microphone clips from the fixture folder into the Windows Recycle Bin. The suite also brings the ffplay test window to the front once (`qa/win.ps1 focus`).

Live capture of a whole screen or a monitor is not part of the suite: QA instances refuse it on purpose, so that no test ever records the desktop. Those paths are covered by the argument unit tests only.

## A/V sync

Open a window that flashes white and beeps quietly at the same moment every 2 s, point a QA instance at it (window target `ffplay.exe`), then run `qa/av-sync.cjs`:

```powershell
ffplay -window_title OrbitMomentsSyncWindow -volume 8 -f lavfi -i "color=c=black:s=320x180:r=60,geq=lum='if(lt(mod(T\,2)\,0.1)\,235\,16)':cb=128:cr=128[out0];aevalsrc='if(lt(mod(t\,2)\,0.1)\,0.5*sin(2*PI*1000*t)\,0)':s=48000[out1]"
```

```powershell
$env:QA_CLIPS="<fixture clip folder>"; node qa/av-sync.cjs
```

It prints how far the sound lags (positive) or leads (negative) the picture, per flash and as a median.
