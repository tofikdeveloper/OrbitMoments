// End-to-end check of a running QA instance (ORBIT_MOMENTS_CDP=9471, fixture data dir, ffplay test window as target).
// Screenshots come from the WebView only (CDP), never the desktop.
const path = require("path");
const fs = require("fs");
const { execFileSync } = require("child_process");
const { chromium } = require(process.env.PLAYWRIGHT_CORE || "playwright-core");

const PORT = process.env.CDP || "9471";
const DATA = process.env.QA_DATA;
const CLIPS = process.env.QA_CLIPS;
const OUT = process.env.QA_OUT || path.join(__dirname, "..", "work", "qa");
const PS = path.join(__dirname, "win.ps1");
fs.mkdirSync(OUT, { recursive: true });

const results = [];
const check = (name, ok, detail = "") => { results.push({ name, ok: !!ok, detail }); console.log(`${ok ? "PASS" : "FAIL"}  ${name}${detail ? "  — " + detail : ""}`); };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const ps = (...args) => execFileSync("powershell", ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", PS, ...args.map(String)], { encoding: "utf8" }).trim();
const probe = (file) => {
  const out = execFileSync("ffprobe", ["-v", "error", "-show_entries", "stream=codec_type,codec_name,codec_tag_string,width,height:stream_tags=title,handler_name:format=duration", "-of", "json", file], { encoding: "utf8" });
  return JSON.parse(out);
};
// peak level (dB) of one audio stream, e.g. "0:a:2"
const peakDb = (file, map) => {
  const r = require("child_process").spawnSync("ffmpeg", ["-hide_banner", "-i", file, "-map", map, "-af", "volumedetect", "-f", "null", "-"], { encoding: "utf8" });
  const m = /max_volume: (-?[\d.]+|-inf) dB/.exec(r.stderr || "");
  return m ? (m[1] === "-inf" ? -999 : Number(m[1])) : null;
};
async function waitFor(fn, ms, label) {
  const end = Date.now() + ms;
  while (Date.now() < end) {
    try { const v = await fn(); if (v) return v; } catch {}
    await sleep(300);
  }
  throw new Error(`timeout: ${label}`);
}
async function page() {
  const browser = await waitFor(() => chromium.connectOverCDP(`http://127.0.0.1:${PORT}`), 20000, "cdp");
  const p = await waitFor(() => browser.contexts()[0]?.pages().find((x) => x.url().startsWith("https://moments.app/")), 15000, "page");
  await p.waitForFunction(() => window.__momentsTest && window.__momentsTest.state.settings, null, { timeout: 15000 });
  return { browser, p };
}
const state = (p) => p.evaluate(() => JSON.parse(JSON.stringify(window.__momentsTest.state)));
const clipFiles = () => fs.readdirSync(CLIPS).filter((f) => f.endsWith(".mp4"));
const pngFiles = () => fs.readdirSync(CLIPS).filter((f) => f.endsWith(".png"));
// change settings the way the UI does (whole object through saveSettings) and keep the page state in sync
const setSettings = (p, patch) => p.evaluate(async (patch) => {
  const t = window.__momentsTest;
  const r = await t.call("saveSettings", { settings: { ...t.state.settings, ...patch } });
  t.state.settings = r.settings; t.state.status = r.status;
  return r.settings;
}, patch);
async function freshClip(p, label, minBuffered = 6) {
  await waitFor(async () => { const s = (await state(p)).status; return s.running && !s.starting && s.bufferedSeconds >= minBuffered; }, 60000, `${label}: buffer`);
  const before = new Set(clipFiles());
  await p.evaluate(() => window.__momentsTest.call("saveClip"));
  const name = await waitFor(() => clipFiles().find((f) => !before.has(f)), 40000, `${label}: clip`);
  await waitFor(async () => (await state(p)).clips.some((c) => c.name === name), 10000, `${label}: library`);
  await sleep(500);
  return name;
}
async function playsInViewer(p, name) {
  await p.evaluate((n) => { const t = window.__momentsTest; t.openClip(t.state.clips.find((c) => c.name === n)); }, name);
  const ok = await p.waitForFunction(() => { const v = document.querySelector("#video"); return v.readyState >= 2 && v.videoWidth > 0; }, null, { timeout: 15000 }).then(() => true).catch(() => false);
  const detail = await p.evaluate(() => { const v = document.querySelector("#video"); return `readyState=${v.readyState} ${v.videoWidth}x${v.videoHeight}${v.error ? " error " + v.error.code : ""}`; });
  return { ok, detail };
}

(async () => {
  let { browser, p } = await page();
  await p.setViewportSize({ width: 1280, height: 800 }).catch(() => {});
  check("UI loaded", true, (await state(p)).lang);

  // 1. buffer running and filling
  const st = await waitFor(async () => { const s = (await state(p)).status; return s.running && s.bufferedSeconds >= 10 && s; }, 40000, "buffer");
  check("replay buffer running", st.running, `${st.encoder} ${st.width}x${st.height}, buffered ${st.bufferedSeconds.toFixed(1)} s`);
  await p.screenshot({ path: path.join(OUT, "01-library-empty.png") });

  // 2. global hotkey saves a clip (whatever hotkey the app registered; default or its fallback)
  const hk = (await state(p)).settings.saveHotkey;
  check("save hotkey registered", st.hotkeyOk.save, hk);
  const parts = hk.split("+");
  const key = parts.pop();
  const mods = (parts.includes("Alt") ? 1 : 0) | (parts.includes("Ctrl") ? 2 : 0) | (parts.includes("Shift") ? 4 : 0);
  const vk = /^F\d+$/.test(key) ? 0x6f + Number(key.slice(1)) : key.charCodeAt(0);
  const before = clipFiles().length;
  ps("hotkey", mods, vk);
  await waitFor(async () => clipFiles().length > before && (await state(p)).clips.length > before, 30000, "clip after hotkey");
  const s2 = await state(p);
  const clip = s2.clips[0];
  const info = probe(path.join(CLIPS, clip.name));
  const v = info.streams.find((x) => x.codec_type === "video");
  const a = info.streams.find((x) => x.codec_type === "audio");
  const dur = Number(info.format.duration);
  check(`hotkey ${hk} saved an MP4`, true, clip.name);
  check("clip is playable H.264 with ~buffer length", v && v.codec_name === "h264" && dur > 9 && dur < 18, `${v && v.codec_name} ${v && v.width}x${v && v.height}, ${dur.toFixed(2)} s`);
  check("clip has audio track", a && a.codec_name === "aac", a ? a.codec_name : "none");
  check("game/window name detected", !!clip.game, clip.game);
  const thumbOk = await p.evaluate((t) => new Promise((res) => { const i = new Image(); i.onload = () => res(i.naturalWidth >= 320); i.onerror = () => res(false); i.src = `https://thumbs.moments/${t}`; }), clip.thumb).catch(() => false);
  check("thumbnail generated and served", clip.thumb && thumbOk, clip.thumb);
  await sleep(600);
  await p.screenshot({ path: path.join(OUT, "02-library-clip.png") });

  // 2a. it behaves like an app: no browser right-click menu outside text fields
  const menu = await p.evaluate(() => {
    const ev = (el) => { const e = new MouseEvent("contextmenu", { bubbles: true, cancelable: true }); el.dispatchEvent(e); return e.defaultPrevented; };
    return { grid: ev(document.querySelector(".clip")), search: ev(document.querySelector("#search")) };
  });
  check("no browser context menu (text fields keep theirs)", menu.grid && !menu.search, JSON.stringify(menu));

  // 2b. hover preview: a muted video starts playing inside the thumbnail
  await p.hover(".clip .thumb");
  const prev = await p.waitForFunction(() => { const v = document.querySelector(".clip .thumb video.on"); return v && !v.paused && v.currentTime > 0.2 && { muted: v.muted, t: v.currentTime }; }, null, { timeout: 8000 }).then((h) => h.jsonValue()).catch(() => null);
  check("hover preview plays the clip in the thumbnail", prev && prev.muted, prev ? `t=${prev.t.toFixed(2)} muted` : "no video");
  await p.mouse.move(5, 5);
  await sleep(300);
  check("preview stops when the cursor leaves", await p.evaluate(() => !document.querySelector(".clip .thumb video")));

  // 3. play in the viewer
  await p.click(".clip");
  await p.waitForFunction(() => document.querySelector("#video").readyState >= 2, null, { timeout: 15000 });
  await p.click("#bigPlay");
  await sleep(1500);
  const playing = await p.evaluate(() => { const v = document.querySelector("#video"); return { t: v.currentTime, paused: v.paused, w: v.videoWidth }; });
  check("clip plays in the app", playing.t > 0.5 && playing.w > 0, `t=${playing.t.toFixed(2)} width=${playing.w}`);
  await p.evaluate(() => { const v = document.querySelector("#video"); v.pause(); v.currentTime = 2; });
  await sleep(300);
  await p.keyboard.press("i");
  await p.evaluate(() => { document.querySelector("#video").currentTime = 7; });
  await sleep(300);
  await p.keyboard.press("o");
  await sleep(300);
  await p.screenshot({ path: path.join(OUT, "03-viewer-trim.png") });

  // 4. trim -> new clip of ~5 s
  const n0 = clipFiles().length;
  await p.click("#trimSave");
  await waitFor(() => clipFiles().length > n0, 60000, "trimmed clip");
  await sleep(800);
  const trimmed = clipFiles().find((f) => f.includes("(trim)"));
  const tdur = Number(probe(path.join(CLIPS, trimmed)).format.duration);
  check("trim saves a new clip with the selected range", Math.abs(tdur - 5) < 0.6, `${trimmed}: ${tdur.toFixed(2)} s`);

  // 5. rename + favourite
  await p.fill("#clipTitle", "QA renamed clip");
  await p.keyboard.press("Enter");
  await waitFor(() => clipFiles().includes("QA renamed clip.mp4"), 10000, "rename");
  check("rename renames the file", clipFiles().includes("QA renamed clip.mp4"));
  await p.click("#favBtn");
  await sleep(400);
  const lib = JSON.parse(fs.readFileSync(path.join(DATA, "library.json"), "utf8"));
  check("favourite is stored", lib["QA renamed clip.mp4"] && lib["QA renamed clip.mp4"].favorite === true);
  await p.click("#copyBtn");
  await sleep(400);
  const clip1 = execFileSync("powershell", ["-NoProfile", "-Command", "Add-Type -AssemblyName System.Windows.Forms; [System.Windows.Forms.Clipboard]::GetFileDropList() -join ';'"], { encoding: "utf8" }).trim();
  check("copy puts the file on the clipboard", clip1.endsWith("QA renamed clip.mp4"), clip1);

  // 6. delete -> Recycle Bin
  await p.click("#deleteBtn");
  await p.click("#modalOk");
  await waitFor(() => !clipFiles().includes("QA renamed clip.mp4"), 10000, "delete");
  check("delete moves the clip away (Recycle Bin)", !clipFiles().includes("QA renamed clip.mp4"));
  await sleep(400);

  // 7. manual recording via the sidebar button
  const n1 = clipFiles().length;
  await p.click("#recordBtn");
  await sleep(5500);
  await p.screenshot({ path: path.join(OUT, "04-recording.png") });
  await p.click("#recordBtn");
  await waitFor(() => clipFiles().length > n1, 30000, "recording clip");
  await sleep(800);
  const s7 = await state(p);
  const rec = s7.clips[0];
  const rdur = Number(probe(path.join(CLIPS, rec.name)).format.duration);
  check("manual recording start/stop saves a clip", rdur >= 5 && rdur < 10, `${rec.name}: ${rdur.toFixed(2)} s`);

  // 7b. screenshot hotkey -> PNG of the window at native size
  const shk = (await state(p)).settings.screenshotHotkey;
  check("screenshot hotkey registered", (await state(p)).status.hotkeyOk.shot, shk);
  {
    const sp = shk.split("+"); const sk = sp.pop();
    const smods = (sp.includes("Alt") ? 1 : 0) | (sp.includes("Ctrl") ? 2 : 0) | (sp.includes("Shift") ? 4 : 0);
    const svk = /^F\d+$/.test(sk) ? 0x6f + Number(sk.slice(1)) : sk.charCodeAt(0);
    const pb = pngFiles().length;
    ps("hotkey", smods, svk);
    const png = await waitFor(() => pngFiles().length > pb && pngFiles()[0], 20000, "png");
    await sleep(300);
    const pi = probe(path.join(CLIPS, png)).streams[0];
    check(`hotkey ${shk} saves a PNG screenshot`, pi.codec_name === "png" && pi.width >= 600, `${png}: ${pi.width}x${pi.height}`);
    await waitFor(async () => (await state(p)).clips.some((c) => c.name === png && c.kind === "image"), 10000, "png in library");
    await p.click('.nav button[data-page="library"]');
    await p.click('#libraryTabs button[data-tab="shots"]');
    await sleep(400);
    check("screenshots tab lists the PNG", await p.evaluate(() => document.querySelectorAll(".clip").length === 1 && !!document.querySelector(".clip .badge")));
    await p.click(".clip");
    const still = await p.waitForFunction(() => { const i = document.querySelector("#still"); return !i.hidden && i.naturalWidth > 0 && i.naturalWidth; }, null, { timeout: 8000 }).then((h) => h.jsonValue()).catch(() => 0);
    check("PNG opens in the viewer", still >= 600 && await p.evaluate(() => document.querySelector("#trimCard").hidden), `${still}px`);
    await p.click("#backBtn");
    await p.click('#libraryTabs button[data-tab="all"]');
  }

  // 7c. tags, search by tag, collections, sorting
  {
    const lib0 = (await state(p)).clips.filter((c) => c.kind !== "image");
    const target = lib0[lib0.length - 1].name;
    await p.evaluate((n) => { const t = window.__momentsTest; t.openClip(t.state.clips.find((c) => c.name === n)); }, target);
    await p.fill("#tagInput", "clutch");
    await p.keyboard.press("Enter");
    await sleep(300);
    await p.fill("#tagInput", "qa");
    await p.keyboard.press("Enter");
    await sleep(500);
    const libj = JSON.parse(fs.readFileSync(path.join(DATA, "library.json"), "utf8"));
    check("tags are stored with the clip", JSON.stringify((libj[target] || {}).tags) === JSON.stringify(["clutch", "qa"]), JSON.stringify((libj[target] || {}).tags));
    await p.click("#collectBtn");
    await p.click('#collectPop button[data-new="1"]');
    await p.fill("#modalInput", "QA highlights");
    await p.click("#modalOk");
    await sleep(600);
    const colsRaw = JSON.parse(fs.readFileSync(path.join(DATA, "collections.json"), "utf8"));
    const cols = Array.isArray(colsRaw) ? colsRaw : colsRaw.collections || [];
    const col = cols.find((c) => c.name === "QA highlights");
    check("clip added to a new collection", col && col.clips.includes(target), JSON.stringify(colsRaw));
    await p.click("#backBtn");
    await p.fill("#search", "#clutch");
    await sleep(300);
    const found = await p.evaluate(() => [...document.querySelectorAll(".clip")].map((e) => e.dataset.name));
    check("search finds clips by tag", found.length === 1 && found[0] === target, found.join(", "));
    await p.fill("#search", "");
    await p.click('#libraryTabs button[data-tab="c:QA highlights"]');
    await sleep(300);
    const inCol = await p.evaluate(() => [...document.querySelectorAll(".clip")].map((e) => e.dataset.name));
    check("collection tab shows only its clips", inCol.length === 1 && inCol[0] === target);
    await p.screenshot({ path: path.join(OUT, "08-collection.png") });
    await p.click('#libraryTabs button[data-tab="all"]');
    await p.selectOption("#sortSelect", "long");
    await sleep(300);
    const lens = await p.evaluate(() => { const t = window.__momentsTest.state; return [...document.querySelectorAll(".clip")].map((e) => t.clips.find((c) => c.name === e.dataset.name).duration); });
    check("sort by length (longest first)", lens.every((d, i) => i === 0 || lens[i - 1] >= d), lens.map((d) => d.toFixed(1)).join(" ≥ "));
    await p.selectOption("#sortSelect", "game");
    await sleep(300);
    check("sort by game shows group headers", await p.evaluate(() => document.querySelectorAll(".group-head").length >= 1));
    await p.selectOption("#sortSelect", "new");
  }

  // 7d. microphone + separate tracks: Mix / Game / Microphone, then remix after recording
  {
    await setSettings(p, { microphone: true, separateTracks: true });
    await waitFor(async () => { const s = (await state(p)).status; return s.running && s.tracks === 3; }, 30000, "split tracks");
    const name = await freshClip(p, "split", 8);
    const f = path.join(CLIPS, name);
    const info = probe(f);
    const aud = info.streams.filter((x) => x.codec_type === "audio");
    const titles = aud.map((x) => (x.tags || {}).handler_name || (x.tags || {}).title || "?");
    check("microphone on: clip has 3 audio tracks", aud.length === 3, titles.join(" / "));
    check("tracks are named Mix / Game / Microphone", titles.join("/") === "Mix/Game/Microphone");
    const micDb = peakDb(f, "0:a:2");
    const gameDb = peakDb(f, "0:a:1");
    // a muted or very quiet microphone gives about -91 dB; the track itself must be there and decodable
    check("microphone track decodes", micDb !== null, `mic peak ${micDb} dB${micDb !== null && micDb <= -90 ? " (silent: mic muted or room quiet)" : ""}, game peak ${gameDb} dB`);
    await p.evaluate((n) => { const t = window.__momentsTest; t.openClip(t.state.clips.find((c) => c.name === n)); }, name);
    check("mix card shown for clips with separate tracks", await p.evaluate(() => !document.querySelector("#mixCard").hidden));
    await p.fill("#mixMic", "0");
    await p.dispatchEvent("#mixMic", "input");
    await p.screenshot({ path: path.join(OUT, "09-viewer-mix.png") });
    const n0 = new Set(clipFiles());
    await p.click("#mixSave");
    const mixed = await waitFor(() => clipFiles().find((x) => !n0.has(x) && x.includes("(mix)")), 60000, "mix export");
    await sleep(800);
    const mf = path.join(CLIPS, mixed);
    const mixDb = peakDb(mf, "0:a:0");
    const ma = probe(mf).streams.filter((x) => x.codec_type === "audio").length;
    check("export with mic at 0 % keeps 3 tracks and rebuilds the mix", ma === 3 && mixDb !== null, `${mixed}: mix peak ${mixDb} dB (game ${gameDb} dB)`);
    // remove the clips that contain microphone audio; nobody listens to them
    await p.click("#backBtn").catch(() => {});
    for (const x of [name, mixed]) await p.evaluate((n) => window.__momentsTest.call("delete", { name: n }), x);
    await setSettings(p, { microphone: false });
  }

  // 7e. codecs: HEVC and AV1 buffers produce clips that play in the app
  for (const codec of ["hevc", "av1"]) {
    await setSettings(p, { codec });
    await waitFor(async () => { const s = (await state(p)).status; return s.running && s.codec === codec; }, 30000, `${codec} buffer`);
    const name = await freshClip(p, codec, 8);
    const pr = probe(path.join(CLIPS, name));
    const v = pr.streams.find((x) => x.codec_type === "video");
    const dur = Number(pr.format.duration);
    check(`${codec.toUpperCase()} buffer saves a ${codec} MP4`, v && v.codec_name === codec && dur > 6, `${v && v.codec_name} tag=${v && v.codec_tag_string} ${dur.toFixed(2)} s`);
    const play = await playsInViewer(p, name);
    const decodable = await p.evaluate((c) => document.createElement("video").canPlayType(`video/mp4; codecs="${c === "hevc" ? "hvc1.1.6.L93.B0" : "av01.0.08M.08"}"`) !== "", codec);
    if (decodable) check(`${codec.toUpperCase()} clip plays in the app`, play.ok, play.detail);
    else {
      const note = await p.evaluate(() => !document.querySelector("#playerNote").hidden);
      check(`${codec.toUpperCase()}: WebView2 can't decode it here, the viewer says so`, note, play.detail);
    }
    await p.click("#backBtn");
  }
  await setSettings(p, { codec: "h264" });

  // 7f. game profile for the test window: other FPS and buffer length while it is in front
  {
    await p.click('.nav button[data-page="games"]');
    await sleep(800);
    await p.selectOption("#profileWindow", "ffplay.exe");
    await p.click("#addProfile");
    await sleep(300);
    await p.selectOption('.profile select[data-f="fps"]', "30");
    await p.selectOption('.profile select[data-f="bufferSeconds"]', "30");
    await p.fill('.profile input[data-f="name"]', "QA Test Game");
    await p.dispatchEvent('.profile input[data-f="name"]', "change");
    await sleep(800);
    const sv = JSON.parse(fs.readFileSync(path.join(DATA, "settings.json"), "utf8"));
    const prof = (sv.profiles || [])[0] || {};
    check("profile saved", prof.exe === "ffplay.exe" && prof.fps === 30 && prof.bufferSeconds === 30 && prof.name === "QA Test Game", JSON.stringify(prof));
    let focused = false;
    for (let i = 0; i < 4 && !focused; i++) { if (i) await sleep(1500); focused = ps("focus") === "focused"; }
    check("test window brought to the front", focused, focused ? "" : "Windows kept another window in front; profile checks skipped");
    if (focused) {
    // detection looks at the foreground window, so keep the test window in front while waiting
    let lastFocus = Date.now();
    const gs = await waitFor(async () => {
      if (Date.now() - lastFocus > 3000) { ps("focus"); lastFocus = Date.now(); }
      const s = (await state(p)).status; return s.game && s.game.exe === "ffplay.exe" && s.running && s.fps === 30 && s.bufferSeconds === 30 && s;
    }, 45000, "profile applied");
    check("game detected and its profile applied", true, `${gs.game.name}: ${gs.fps} fps, ${gs.bufferSeconds} s`);
    await p.screenshot({ path: path.join(OUT, "10-games.png") });
    const name = await freshClip(p, "profile", 20);
    const pd = probe(path.join(CLIPS, name));
    const clipRow = (await state(p)).clips.find((c) => c.name === name);
    check("profile clip: longer buffer, game name from the profile", Number(pd.format.duration) > 19 && clipRow.game === "QA Test Game", `${Number(pd.format.duration).toFixed(1)} s, game=${clipRow.game}`);
    // games mode: the buffer only runs while a game is detected
    await p.click('.seg[data-k="bufferMode"] button[data-v="games"]');
    await sleep(1500);
    check("games mode keeps the buffer while the game runs", (await state(p)).status.running);
    await p.click('.profile [data-remove="0"]');
    await sleep(1000);
    await p.click('.nav button[data-page="library"]');
    const t0 = Date.now();
    await waitFor(async () => !(await state(p)).status.running, 60000, "games mode pause");
    check("games mode pauses once no game is detected", true, `${((Date.now() - t0) / 1000).toFixed(0)} s`);
    await setSettings(p, { bufferMode: "always" });
    await p.evaluate(async () => { const t = window.__momentsTest; if (!t.state.status.wantBuffer) t.state.status = await t.call("toggleBuffer"); });
    await waitFor(async () => (await state(p)).status.running, 30000, "buffer back");
    await p.click('.nav button[data-page="games"]');
    await sleep(600);
    const statRows = await p.evaluate(() => [...document.querySelectorAll("#gameStats .game-row.link .name")].map((e) => e.textContent));
    check("statistics list clips per game", statRows.includes("QA Test Game"), statRows.join(", "));
    await p.click('#gameStats .game-row.link[data-game="QA Test Game"]');
    await sleep(400);
    check("clicking a game filters the library", await p.evaluate(() => document.querySelector("#gameFilter").value === "QA Test Game" && document.querySelectorAll(".clip").length === 1));
    await p.evaluate(() => { const g = document.querySelector("#gameFilter"); g.value = ""; g.dispatchEvent(new Event("change")); });
    } else {
      await p.click('.profile [data-remove="0"]');
      await sleep(800);
    }
  }

  // 7g. the game window closes and opens again: the buffer finds the new window by itself
  {
    execFileSync("taskkill", ["/FI", "WINDOWTITLE eq OrbitMomentsTestWindow", "/F"]);
    await waitFor(async () => !(await state(p)).status.running, 20000, "buffer stops with the window");
    const { spawn } = require("child_process");
    spawn("ffplay", ["-loglevel", "quiet", "-window_title", "OrbitMomentsTestWindow", "-x", "640", "-y", "360", "-f", "lavfi", "-i", "testsrc2=s=640x360:r=60", "-an"], { detached: true, stdio: "ignore" }).unref();
    const t0 = Date.now();
    await waitFor(async () => { const s = (await state(p)).status; return s.running && s.bufferedSeconds > 2; }, 40000, "buffer back on the new window");
    check("buffer follows a game window that was closed and reopened", true, `${((Date.now() - t0) / 1000).toFixed(1)} s`);
  }

  // 8. settings persistence through the UI
  await p.click('.nav button[data-page="capture"]');
  await sleep(500);
  await p.screenshot({ path: path.join(OUT, "05-capture-settings.png") });
  await p.selectOption('select[data-k="bufferSeconds"]', "30");
  await p.click('.nav button[data-page="general"]');
  await p.click('.theme-options[data-k="theme"] button[data-v="light"]');
  await sleep(1200);
  const saved = JSON.parse(fs.readFileSync(path.join(DATA, "settings.json"), "utf8"));
  check("settings saved to disk", saved.bufferSeconds === 30 && saved.theme === "light", `bufferSeconds=${saved.bufferSeconds} theme=${saved.theme}`);
  await p.screenshot({ path: path.join(OUT, "06-general-light.png") });
  await p.click('.nav button[data-page="library"]');
  await sleep(400);
  await p.screenshot({ path: path.join(OUT, "07-library-light.png") });

  // start with Windows (QA value name)
  await p.click('.nav button[data-page="general"]');
  await p.click('[data-k="startWithWindows"]');
  await sleep(1000);
  const reg = () => { try { return execFileSync("reg", ["query", "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run", "/v", "OrbitMomentsQA"], { encoding: "utf8" }); } catch { return ""; } };
  check("start with Windows writes the Run entry", reg().includes("--tray"));
  await p.click('[data-k="startWithWindows"]');
  await sleep(1000);
  check("turning it off removes the entry", reg() === "");

  // 9. tray: pause / resume / save via menu commands
  let trayOut = "";
  // hr=0: visible in the taskbar; hr=1 (S_FALSE): registered but in the overflow flyout (new exe paths start there)
  const trayOk = () => /hr=[01]$/.test(trayOut);
  for (let i = 0; i < 6 && !trayOk(); i++) { if (i) await sleep(700); trayOut = ps("tray"); }
  check("tray icon registered", trayOk(), trayOut);
  ps("command", 102);
  await waitFor(async () => !(await state(p)).status.running, 10000, "pause");
  check("tray: pause buffer", true);
  ps("command", 102);
  await waitFor(async () => { const s = (await state(p)).status; return s.running && s.bufferedSeconds > 6; }, 30000, "resume");
  check("tray: resume buffer", true);
  const n2 = clipFiles().length;
  ps("command", 101);
  await waitFor(() => clipFiles().length > n2, 30000, "tray save");
  check("tray: save clip", true);

  // 10. close to tray drops the WebView, tray Open brings it back
  await browser.close().catch(() => {});
  ps("command", 0); // no-op
  const pid = Number(process.env.QA_PID || 0);
  console.log("closing window to tray…");
  execFileSync("powershell", ["-NoProfile", "-Command", "Add-Type -Name U -Namespace W -MemberDefinition '[DllImport(\"user32.dll\", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowW(string c, string t); [DllImport(\"user32.dll\")] public static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);'; $h=[W.U]::FindWindowW([NullString]::Value, 'Orbit Moments'); [W.U]::PostMessageW($h, 0x10, [IntPtr]::Zero, [IntPtr]::Zero)"]);
  await sleep(4000);
  const pages = await fetch(`http://127.0.0.1:${PORT}/json`).then((r) => r.json()).catch(() => []);
  check("closing the window releases WebView2", pages.length === 0, `${pages.length} pages`);
  fs.writeFileSync(path.join(OUT, "closed.flag"), "1");
  ps("command", 100);
  ({ browser, p } = await page());
  const reopened = await state(p);
  check("tray: open restores the window with saved settings", reopened.settings.bufferSeconds === 30 && reopened.settings.theme === "light");
  await browser.close().catch(() => {});

  // 11. single instance: a second launch exits and asks the first to show itself
  if (process.env.QA_EXE) {
    const { spawnSync } = require("child_process");
    const t0 = Date.now();
    const r = spawnSync(process.env.QA_EXE, [], { env: process.env, timeout: 15000 });
    check("second launch exits (single instance)", r.status === 0 && Date.now() - t0 < 10000, `${Date.now() - t0} ms`);
  }

  fs.writeFileSync(path.join(OUT, "results.json"), JSON.stringify(results, null, 2));
  const failed = results.filter((r) => !r.ok).length;
  console.log(`\n${results.length - failed}/${results.length} passed`);
  process.exit(failed ? 1 : 0);
})().catch((e) => {
  console.error(e);
  fs.writeFileSync(path.join(OUT, "results.json"), JSON.stringify([...results, { name: "crash", ok: false, detail: String(e) }], null, 2));
  process.exit(2);
});
